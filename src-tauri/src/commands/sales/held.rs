//! Parked (held) bills: persist / list / resume / delete.
//!
//! A held bill is a `sales` row with `status = 'held'`. Parking never moves
//! stock and never records a tender — it is a parked cart, not money. The
//! resume path (`convert_held_to_final`) mints a real `INV` final bill with
//! the standard credit/stock rules and consumes the held row in the same
//! transaction, so a double resume cannot deduct stock twice.
use super::final_sale::{create_bill, post_final_bill};
use super::helpers::*;
use crate::commands::auth::AppState;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::security::ipc_auth;
use rusqlite::params;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

/// One row for the held-bills list. Mirrors `HeldBill` in `src/pos/types.ts`.
#[derive(Debug, Clone, Serialize)]
pub struct HeldBill {
    pub id: i64,
    pub no: String,
    pub customer_id: Option<i64>,
    pub customer_name: Option<String>,
    pub updated_at: i64,
    pub total: i64,
    pub line_count: i64,
}

/// Full cart for resuming a held bill. Mirrors `HeldBillDetail` in
/// `src/pos/types.ts`.
#[derive(Debug, Clone, Serialize)]
pub struct HeldBillDetail {
    pub id: i64,
    pub no: String,
    pub customer_id: Option<i64>,
    pub customer_name: Option<String>,
    pub created_at: i64,
    pub total: i64,
    pub payment_modes_json: String,
    pub bill_discount: i64,
    pub validity_days: Option<i64>,
    pub lines: Vec<SaleItem>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConvertHeld {
    pub held_id: i64,
    pub paid_amount: i64,
    pub payment_modes: Vec<PaymentSplit>,
    pub acknowledge_flag: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum ConvertHeldRequest {
    Edited { held_id: i64, sale: NewSale },
    Parked(ConvertHeld),
}

/// Park the cart as a held bill. No stock movement, no tender, no paid
/// validation beyond "held bills take no payment yet".
pub fn park_sale(db: &Db, user_id: i64, sale: NewSale) -> Result<i64, SaleError> {
    create_bill(db, user_id, &sale, "held", None)
}

pub fn list_held_bills(db: &Db) -> AppResult<Vec<HeldBill>> {
    db.with_raw(|c| {
        let mut stmt = c.prepare(
            "SELECT s.id, s.no, s.customer_id, COALESCE(c.name, ''),
                    s.updated_at, s.total, COUNT(si.id)
             FROM sales s
             LEFT JOIN customers c ON c.id = s.customer_id
             JOIN sale_items si ON si.sale_id = s.id AND si.line_order>=0
             WHERE s.status = 'held'
             GROUP BY s.id
             ORDER BY s.id DESC
             LIMIT 200",
        )?;
        let rows = stmt.query_map([], |r| {
            let cname: String = r.get(3)?;
            Ok(HeldBill {
                id: r.get(0)?,
                no: r.get(1)?,
                customer_id: r.get(2)?,
                customer_name: if cname.is_empty() { None } else { Some(cname) },
                updated_at: r.get(4)?,
                total: r.get(5)?,
                line_count: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
}

pub fn get_held_bill(db: &Db, id: i64) -> Result<Option<HeldBillDetail>, SaleError> {
    db.with_raw(|c| {
        let row = c
            .query_row(
                "SELECT s.id, s.no, s.customer_id, COALESCE(c.name, ''), s.date,
                        s.status, s.subtotal, s.bill_discount, s.total,
                        s.payment_modes_json, s.validity_days, s.user_id,
                        s.created_at
                 FROM sales s
                 LEFT JOIN customers c ON c.id = s.customer_id
                 WHERE s.id = ?1",
                params![id],
                |r| {
                    let cname: String = r.get(3)?;
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<i64>>(2)?,
                        cname,
                        r.get::<_, String>(5)?,
                        r.get::<_, i64>(7)?,
                        r.get::<_, String>(9)?,
                        r.get::<_, Option<i64>>(10)?,
                        r.get::<_, i64>(12)?,
                    ))
                },
            )
            .optional()?;
        let Some((
            hid,
            no,
            customer_id,
            cname,
            status,
            bill_discount,
            payment_modes_json,
            validity_days,
            created_at,
        )) = row
        else {
            return Ok(None);
        };
        if status != "held" {
            return Err(SaleError::NotAHeldBill(id, status));
        }
        let total: i64 =
            c.query_row("SELECT total FROM sales WHERE id = ?1", params![hid], |r| {
                r.get(0)
            })?;
        let items = load_items(c, hid).map_err(SaleError::Other)?;
        if items.is_empty() {
            return Ok(None);
        }
        Ok(Some(HeldBillDetail {
            id: hid,
            no,
            customer_id,
            customer_name: if cname.is_empty() { None } else { Some(cname) },
            created_at,
            total,
            payment_modes_json,
            bill_discount,
            validity_days,
            lines: items,
        }))
    })
}

/// Tender-only compatibility path for an unedited parked cart.
pub fn convert_held_to_final(db: &Db, user_id: i64, req: ConvertHeld) -> Result<i64, SaleError> {
    finalize_held(db, user_id, ConvertHeldRequest::Parked(req))
}

fn finalize_held(db: &Db, user_id: i64, req: ConvertHeldRequest) -> Result<i64, SaleError> {
    finalize_held_requested(db, user_id, &req, None)
}

fn finalize_held_requested(
    db: &Db,
    user_id: i64,
    req: &ConvertHeldRequest,
    request_id: Option<&str>,
) -> Result<i64, SaleError> {
    use super::snapshot::*;
    let held_id = match req {
        ConvertHeldRequest::Edited { held_id, .. } => *held_id,
        ConvertHeldRequest::Parked(req) => req.held_id,
    };
    db.with_conn_immediate(|c| {
        let owner = actor_is_owner(c, user_id)?;
        run_sale_write(c, request_id, user_id, "cmd_convert_held_to_final", req, || {
            let (status, customer_id, bill_discount): (String, Option<i64>, i64) = c.query_row(
                "SELECT status,customer_id,bill_discount FROM sales WHERE id=?1",
                [held_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            ).optional()?.ok_or(SaleError::HeldNotFound(held_id))?;
            if status != "held" {
                return Err(SaleError::NotAHeldBill(held_id, status));
            }
            let active: bool = c.query_row(
                "SELECT EXISTS(SELECT 1 FROM sale_items WHERE sale_id=?1 AND line_order>=0)",
                [held_id],
                |r| r.get(0),
            )?;
            if !active {
                return Err(SaleError::HeldNotFound(held_id));
            }
            let parked_sale;
            let sale = match req {
                ConvertHeldRequest::Edited { sale, .. } => {
                    if sale.kind != "final" {
                        return Err(SaleError::InvalidKind(sale.kind.clone()));
                    }
                    let (lines, subtotal) = prepare_lines(
                        c, &sale.lines, sale.customer_id, owner, Some(held_id), sale.bill_discount,
                    )?;
                    save_lines(c, held_id, user_id, &lines, true)?;
                    c.execute(
                        "UPDATE sales SET subtotal=?2,bill_discount=?3,total=?2-?3,customer_id=?4,updated_at=?5,updated_by=?6 WHERE id=?1",
                        params![held_id, subtotal, sale.bill_discount, sale.customer_id, now_epoch_ms(), user_id],
                    )?;
                    sale
                }
                ConvertHeldRequest::Parked(req) => {
                    parked_sale = NewSale {
                        customer_id,
                        kind: "final".into(),
                        date: None,
                        bill_discount,
                        paid_amount: req.paid_amount,
                        payment_modes: req.payment_modes.clone(),
                        validity_days: None,
                        acknowledge_flag: req.acknowledge_flag,
                        lines: Vec::new(),
                    };
                    &parked_sale
                }
            };
            let final_id = post_final_bill(c, user_id, sale, Some(held_id), owner)?;
            discard_held(c, held_id)?;
            Ok(final_id)
        })
    })
}

/// Delete a parked bill. Refuses non-held rows so a caller cannot void a real
/// bill through this path (reversals go through `create_sale_return`).
pub fn delete_held_bill(db: &Db, id: i64) -> Result<(), SaleError> {
    db.with_conn_immediate(|c| delete_held_bill_tx(c, id))
}

fn delete_held_bill_tx(c: &rusqlite::Connection, id: i64) -> Result<(), SaleError> {
    let status: Option<String> = c
        .query_row("SELECT status FROM sales WHERE id = ?1", params![id], |r| {
            r.get(0)
        })
        .optional()?;
    match status.as_deref() {
        None => return Err(SaleError::HeldNotFound(id)),
        Some("held") => {}
        Some(other) => return Err(SaleError::NotAHeldBill(id, other.to_string())),
    }
    discard_held(c, id)
}

fn discard_held(c: &rusqlite::Connection, id: i64) -> Result<(), SaleError> {
    c.execute(
        "DELETE FROM sale_items WHERE sale_id=?1 AND NOT EXISTS
        (SELECT 1 FROM sale_price_edits a WHERE a.sale_item_id=sale_items.id)",
        [id],
    )?;
    c.execute(
        "UPDATE sale_items SET line_order=-id WHERE sale_id=?1 AND line_order>=0",
        [id],
    )?;
    c.execute("DELETE FROM sales WHERE id=?1 AND NOT EXISTS(SELECT 1 FROM sale_price_edits WHERE sale_id=?1)", [id])?;
    Ok(())
}

// -----------------------------------------------------------------------------
// Tauri command surface.
// -----------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_park_sale(
    state: tauri::State<'_, AppState>,
    sale: NewSale,
    request_id: String,
) -> AppResult<i64> {
    ipc_auth::authorize_err("cmd_park_sale", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let session = state
        .session
        .lock()
        .map_err(|_| AppError::Internal("session lock poisoned".into()))?;
    let user = session.as_ref().ok_or(AppError::NotUnlocked)?;
    create_bill(db, user.id, &sale, "held", Some(&request_id)).map_err(AppError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_held_bills(state: tauri::State<'_, AppState>) -> AppResult<Vec<HeldBill>> {
    ipc_auth::authorize_err("cmd_list_held_bills", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    list_held_bills(db)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_get_held_bill(
    state: tauri::State<'_, AppState>,
    id: i64,
) -> AppResult<Option<HeldBillDetail>> {
    ipc_auth::authorize_err("cmd_get_held_bill", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    get_held_bill(db, id).map_err(AppError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_convert_held_to_final(
    state: tauri::State<'_, AppState>,
    req: ConvertHeldRequest,
    request_id: String,
) -> AppResult<i64> {
    ipc_auth::authorize_err("cmd_convert_held_to_final", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let session = state
        .session
        .lock()
        .map_err(|_| AppError::Internal("session lock poisoned".into()))?;
    let user = session.as_ref().ok_or(AppError::NotUnlocked)?;
    finalize_held_requested(db, user.id, &req, Some(&request_id)).map_err(|err| match err {
        SaleError::Db(ref e)
            if matches!(
                e.sqlite_error_code(),
                Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
            ) =>
        {
            AppError::Conflict("database is busy — please try again".into())
        }
        SaleError::Db(_) | SaleError::Other(_) => {
            AppError::Internal("could not finalize held bill".into())
        }
        err => AppError::from(err),
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_delete_held_bill(
    state: tauri::State<'_, AppState>,
    id: i64,
    request_id: String,
) -> AppResult<()> {
    let user = crate::session::require_auth("cmd_delete_held_bill", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    db.with_conn_immediate(|c| {
        super::snapshot::actor_is_owner(c, user.id)?;
        run_sale_write(
            c,
            Some(&request_id),
            user.id,
            "cmd_delete_held_bill",
            &id,
            || {
                delete_held_bill_tx(c, id)?;
                Ok(id)
            },
        )
    })
    .map(|_| ())
    .map_err(AppError::from)
}

#[cfg(test)]
mod tests {
    use super::super::create_quotation;
    use super::*;
    use tauri::Manager;

    fn seeded() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.with_raw(|c| {
            c.execute(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at) \
                 VALUES ('test', 'owner', X'00', X'00', 6, 0, 0)",
                [],
            )
            .unwrap();
            c.execute(
                "INSERT INTO locations (name, is_active, created_at, updated_at) \
                 VALUES ('Main Shop', 1, 0, 0)",
                [],
            )
            .unwrap();
            super::super::test_fixtures::item(c,1,"SK001","Test Item",10000).unwrap();
            c.execute(
                "INSERT INTO stock_balances (item_id, location_id, qty, updated_at) \
                 VALUES (1, 1, 100, 0)",
                [],
            )
            .unwrap();
        });
        db
    }

    fn cart() -> Vec<CartLine> {
        vec![CartLine {
            kind: "item".into(),
            item_id: Some(1),
            formula_id: None,
            display_name: Some("Test Item".into()),
            qty: 2.0,
            price: 10000,
            unit_type: "pc".into(),
            line_discount: 0,
            shade_note: None,
            ..CartLine::default()
        }]
    }

    fn held_sale() -> NewSale {
        NewSale {
            customer_id: None,
            kind: "held".into(),
            date: None,
            bill_discount: 0,
            paid_amount: 0,
            payment_modes: vec![],
            validity_days: None,
            acknowledge_flag: false,
            lines: cart(),
        }
    }

    fn stock(db: &Db) -> f64 {
        db.with_raw(|c| {
            c.query_row(
                "SELECT COALESCE(SUM(qty), 0.0) FROM stock_balances WHERE item_id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0.0)
        })
    }

    fn posting_counts(db: &Db) -> (i64, i64, i64, i64) {
        db.with_raw(|c| {
            c.query_row(
                "SELECT (SELECT COUNT(*) FROM sales WHERE status = 'final'),
                        (SELECT COUNT(*) FROM sale_payments),
                        (SELECT COUNT(*) FROM stock_movements),
                        (SELECT COALESCE(SUM(last_serial), 0) FROM daily_counters WHERE prefix = 'INV')",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap()
        })
    }

    fn edited_sale() -> NewSale {
        NewSale {
            kind: "final".into(),
            paid_amount: 20_000,
            payment_modes: vec![PaymentSplit {
                mode: "cash".into(),
                amount: 20_000,
            }],
            ..held_sale()
        }
    }

    #[test]
    fn edited_conversion_uses_current_cart_and_unit_precision() {
        let db = seeded();
        let held_id = park_sale(&db, 1, held_sale()).unwrap();
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, created_at, updated_at)
                 VALUES ('Next Shift', 'cashier', X'00', X'00', 0, 0);
                 INSERT INTO customers (name, phone, is_flagged) VALUES ('Buyer', '9000000000', 1);
                  INSERT INTO units(code,label,dimension_class,base_code,factor_to_base,quantity_precision,created_at,updated_at)
                    VALUES ('tin','Custom length','length','m',1,3,0,0);
                  INSERT INTO item_groups(id,name,stock_unit_id,sell_unit_id,price_basis,retail_rate_milli,created_at,updated_at)
                    SELECT 2,'Length',m.id,tin.id,'metre',10000000,0,0
                    FROM units m CROSS JOIN units tin WHERE m.code='m' AND tin.code='tin';
                  INSERT INTO items(id,group_id,sku_code,variation_label,combination_key,measure,retail_price_paise,cost_paise,created_at,updated_at)
                    VALUES(2,2,'LENGTH','','[]',1,10000,0,0,0);
                  INSERT INTO stock_balances(item_id,location_id,qty,updated_at) VALUES(2,1,100,0);",
            )
            .unwrap();
        });
        let state = AppState::default();
        *state.db.lock().unwrap() = Some(db);
        *state.session.lock().unwrap() = Some(crate::commands::auth::User {
            id: 2,
            name: "Next Shift".into(),
            role: "cashier".into(),
            is_active: true,
        });
        let app = tauri::test::mock_builder()
            .manage(state)
            .invoke_handler(tauri::generate_handler![cmd_convert_held_to_final])
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let post = |qty, acknowledge_flag, request_id: &str| {
            let args = serde_json::json!({ "request_id": request_id, "req": {
                "held_id": held_id,
                "sale": {
                    "kind": "final",
                    "customer_id": 1,
                    "paid_amount": 1000,
                    "payment_modes": [{ "mode": "upi", "amount": 1000 }],
                    "bill_discount": 100,
                    "acknowledge_flag": acknowledge_flag,
                    "lines": [{
                         "kind": "item", "item_id": 2, "qty": qty, "price": 10000,
                        "unit_type": "tin", "line_discount": 250,
                    }],
                },
            } });
            tauri::test::get_ipc_response(
                &webview,
                tauri::webview::InvokeRequest {
                    cmd: "cmd_convert_held_to_final".into(),
                    callback: tauri::ipc::CallbackFn(0),
                    error: tauri::ipc::CallbackFn(1),
                    url: if cfg!(windows) {
                        "http://tauri.localhost"
                    } else {
                        "tauri://localhost"
                    }
                    .parse()
                    .unwrap(),
                    body: tauri::ipc::InvokeBody::Json(args),
                    headers: Default::default(),
                    invoke_key: tauri::test::INVOKE_KEY.into(),
                },
            )
        };
        let rejects = |qty, ack, error: SaleError| {
            assert_eq!(
                post(qty, ack, &uuid::Uuid::new_v4().to_string()).unwrap_err()["message"],
                AppError::from(error).to_string()
            );
        };
        rejects(2.345, false, SaleError::MustAcknowledgeFlag);
        rejects(
            2.3456,
            true,
            super::super::pricing::invalid(
                "Quantity must be positive and match the entered unit's precision",
            ),
        );
        let request_id = uuid::Uuid::new_v4().to_string();
        let submit = || {
            post(2.345, true, &request_id)
                .unwrap()
                .deserialize::<i64>()
                .unwrap()
        };
        let id = submit();
        assert_eq!(submit(), id, "retry must recover the consumed held bill");
        rejects(2.345, true, SaleError::HeldNotFound(held_id));
        let state = app.state::<AppState>();
        let guard = state.db.lock().unwrap();
        let db = guard.as_ref().unwrap();
        let sale = super::super::get(db, id).unwrap().unwrap();
        assert_eq!(sale.status, "final");
        assert_eq!(sale.user_id, 2);
        assert_eq!(sale.customer_id, Some(1));
        assert_eq!(
            (sale.subtotal, sale.bill_discount, sale.total),
            (23_200, 100, 23_100)
        );
        assert_eq!(sale.effective_paid, 1000);
        assert_eq!(sale.items[0].qty, 2.345);
        assert_eq!(sale.items[0].unit_type, "tin");
        assert_eq!(sale.items[0].line_discount, 250);
        let qty = db
            .with_raw(|c| {
                c.query_row(
                    "SELECT SUM(qty) FROM stock_balances WHERE item_id=2",
                    [],
                    |r| r.get::<_, f64>(0),
                )
            })
            .unwrap();
        assert!((qty - 97.655).abs() < 1e-9);
        assert_eq!(stock(db), 100.0);
        assert!(get_held_bill(db, held_id).unwrap().is_none());
        assert_eq!(posting_counts(db), (1, 1, 1, 1));
    }

    #[test]
    fn edited_conversion_rejects_invalid_source_target_and_actor() {
        let db = seeded();
        let held_id = park_sale(&db, 1, held_sale()).unwrap();
        let quotation = NewSale {
            kind: "quotation".into(),
            ..held_sale()
        };
        let quote_id = create_quotation(&db, 1, quotation.clone()).unwrap();
        assert!(matches!(
            finalize_held(
                &db,
                1,
                ConvertHeldRequest::Edited {
                    held_id: quote_id,
                    sale: edited_sale()
                }
            ),
            Err(SaleError::NotAHeldBill(_, _))
        ));
        assert!(matches!(
            finalize_held(
                &db,
                1,
                ConvertHeldRequest::Edited {
                    held_id,
                    sale: quotation
                }
            ),
            Err(SaleError::InvalidKind(_))
        ));
        db.with_raw(|c| {
            c.execute("UPDATE users SET is_active = 0 WHERE id = 1", [])
                .unwrap()
        });
        assert!(matches!(
            finalize_held(
                &db,
                1,
                ConvertHeldRequest::Edited {
                    held_id,
                    sale: edited_sale()
                }
            ),
            Err(SaleError::InvalidHeldActor)
        ));
        assert!(get_held_bill(&db, held_id).unwrap().is_some());
        assert_eq!(stock(&db), 100.0);
        assert_eq!(posting_counts(&db), (0, 0, 0, 0));
    }

    #[test]
    fn edited_conversion_rolls_back_final_posting_if_source_cannot_be_consumed() {
        let db = seeded();
        let held_id = park_sale(&db, 1, held_sale()).unwrap();
        let req = |sale| ConvertHeldRequest::Edited { held_id, sale };
        let mut oversold = edited_sale();
        oversold.lines.push(CartLine {
            qty: 99.0,
            ..oversold.lines[0].clone()
        });
        oversold.paid_amount = 1_010_000;
        oversold.payment_modes[0].amount = oversold.paid_amount;
        assert!(matches!(
            finalize_held(&db, 1, req(oversold)),
            Err(SaleError::InsufficientStock { .. })
        ));
        assert_eq!(stock(&db), 100.0);
        assert_eq!(posting_counts(&db), (0, 0, 0, 0));

        db.with_raw(|c| {
            c.execute_batch(
                "CREATE TEMP TRIGGER refuse_consume BEFORE DELETE ON sales
                 WHEN OLD.status = 'held'
                 BEGIN SELECT RAISE(ABORT, 'refuse consumption'); END;",
            )
            .unwrap();
        });
        assert!(matches!(
            finalize_held(&db, 1, req(edited_sale())),
            Err(SaleError::Db(_))
        ));
        let held = get_held_bill(&db, held_id).unwrap().unwrap();
        assert_eq!(held.total, 20_000);
        assert_eq!(held.lines.len(), 1);
        assert_eq!(held.lines[0].qty, 2.0);
        assert_eq!(stock(&db), 100.0);
        assert_eq!(posting_counts(&db), (0, 0, 0, 0));
    }

    #[test]
    fn concurrent_edited_conversions_consume_once() {
        let db = seeded();
        let held_id = park_sale(&db, 1, held_sale()).unwrap();
        let start = std::sync::Barrier::new(2);
        let post = || {
            start.wait();
            finalize_held(
                &db,
                1,
                ConvertHeldRequest::Edited {
                    held_id,
                    sale: edited_sale(),
                },
            )
        };
        let (a, b) = std::thread::scope(|s| {
            let a = s.spawn(post);
            let b = s.spawn(post);
            (a.join().unwrap(), b.join().unwrap())
        });
        assert!(matches!(
            (a, b),
            (Ok(_), Err(SaleError::HeldNotFound(_))) | (Err(SaleError::HeldNotFound(_)), Ok(_))
        ));
        assert_eq!(stock(&db), 98.0);
        assert_eq!(posting_counts(&db), (1, 1, 1, 1));
    }

    #[test]
    fn legacy_payload_cannot_mask_a_malformed_edited_sale() {
        let mut req = serde_json::json!({
            "held_id": 1,
            "paid_amount": 100,
            "payment_modes": [{ "mode": "cash", "amount": 100 }],
            "acknowledge_flag": false,
        });
        assert!(matches!(
            serde_json::from_value::<ConvertHeldRequest>(req.clone()).unwrap(),
            ConvertHeldRequest::Parked(_)
        ));
        req["sale"] = serde_json::Value::Null;
        assert!(serde_json::from_value::<ConvertHeldRequest>(req).is_err());
    }

    #[test]
    fn park_persists_without_stock_or_tender() {
        let db = seeded();
        let id = park_sale(&db, 1, held_sale()).unwrap();
        let status: String = db.with_raw(|c| {
            c.query_row("SELECT status FROM sales WHERE id = ?1", params![id], |r| {
                r.get(0)
            })
            .unwrap()
        });
        assert_eq!(status, "held");
        let no: String = db.with_raw(|c| {
            c.query_row("SELECT no FROM sales WHERE id = ?1", params![id], |r| {
                r.get(0)
            })
            .unwrap()
        });
        assert!(
            no.starts_with("HLD/"),
            "held number must be HLD-prefixed, got {no}"
        );
        assert_eq!(stock(&db), 100.0, "parking must not move stock");
        let payments: i64 = db.with_raw(|c| {
            c.query_row(
                "SELECT COUNT(*) FROM sale_payments WHERE sale_id = ?1",
                params![id],
                |r| r.get(0),
            )
            .unwrap()
        });
        assert_eq!(payments, 0, "parking must not record a tender");
    }

    #[test]
    fn park_rejects_payment_and_empty_cart() {
        let db = seeded();
        let mut with_paid = held_sale();
        with_paid.paid_amount = 100;
        with_paid.payment_modes = vec![PaymentSplit {
            mode: "cash".into(),
            amount: 100,
        }];
        assert!(park_sale(&db, 1, with_paid).is_err());
        let mut empty = held_sale();
        empty.lines = vec![];
        assert!(matches!(
            park_sale(&db, 1, empty).unwrap_err(),
            SaleError::EmptyCart
        ));
        let mut wrong_kind = held_sale();
        wrong_kind.kind = "final".into();
        assert!(matches!(
            park_sale(&db, 1, wrong_kind).unwrap_err(),
            SaleError::InvalidKind(_)
        ));
        assert_eq!(stock(&db), 100.0);
    }

    #[test]
    fn list_shows_only_held() {
        let db = seeded();
        park_sale(&db, 1, held_sale()).unwrap();
        create_quotation(
            &db,
            1,
            NewSale {
                kind: "quotation".into(),
                paid_amount: 0,
                ..held_sale()
            },
        )
        .unwrap();
        let held = list_held_bills(&db).unwrap();
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].line_count, 1);
        assert_eq!(held[0].total, 20000);
    }

    #[test]
    fn get_returns_none_for_missing_and_errors_for_non_held() {
        let db = seeded();
        assert!(get_held_bill(&db, 999).unwrap().is_none());
        let qid = create_quotation(
            &db,
            1,
            NewSale {
                kind: "quotation".into(),
                paid_amount: 0,
                ..held_sale()
            },
        )
        .unwrap();
        assert!(matches!(
            get_held_bill(&db, qid).unwrap_err(),
            SaleError::NotAHeldBill(_, _)
        ));
    }

    #[test]
    fn convert_mints_final_deducts_stock_and_consumes_held() {
        let db = seeded();
        let hid = park_sale(&db, 1, held_sale()).unwrap();
        let new_id = convert_held_to_final(
            &db,
            1,
            ConvertHeld {
                held_id: hid,
                paid_amount: 20000,
                payment_modes: vec![PaymentSplit {
                    mode: "cash".into(),
                    amount: 20000,
                }],
                acknowledge_flag: false,
            },
        )
        .unwrap();
        assert_eq!(stock(&db), 98.0);
        let status: String = db.with_raw(|c| {
            c.query_row(
                "SELECT status FROM sales WHERE id = ?1",
                params![new_id],
                |r| r.get(0),
            )
            .unwrap()
        });
        assert_eq!(status, "final");
        // Held row consumed: resume and read paths both fail, stock untouched.
        assert!(matches!(
            convert_held_to_final(
                &db,
                1,
                ConvertHeld {
                    held_id: hid,
                    paid_amount: 20000,
                    payment_modes: vec![PaymentSplit {
                        mode: "cash".into(),
                        amount: 20000
                    }],
                    acknowledge_flag: false,
                },
            )
            .unwrap_err(),
            SaleError::HeldNotFound(_)
        ));
        assert!(get_held_bill(&db, hid).unwrap().is_none());
        assert!(list_held_bills(&db).unwrap().is_empty());
        assert_eq!(stock(&db), 98.0, "a refused resume must not deduct again");
    }

    #[test]
    fn delete_removes_held_and_rejects_live_bills() {
        let db = seeded();
        let hid = park_sale(&db, 1, held_sale()).unwrap();
        delete_held_bill(&db, hid).unwrap();
        assert!(list_held_bills(&db).unwrap().is_empty());
        assert!(matches!(
            delete_held_bill(&db, hid).unwrap_err(),
            SaleError::HeldNotFound(_)
        ));
        let qid = create_quotation(
            &db,
            1,
            NewSale {
                kind: "quotation".into(),
                paid_amount: 0,
                ..held_sale()
            },
        )
        .unwrap();
        assert!(matches!(
            delete_held_bill(&db, qid).unwrap_err(),
            SaleError::NotAHeldBill(_, _)
        ));
    }
}
