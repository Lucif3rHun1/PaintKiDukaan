//! Parked (held) bills: persist / list / resume / delete.
//!
//! A held bill is a `sales` row with `status = 'held'`. Parking never moves
//! stock and never records a tender — it is a parked cart, not money. The
//! resume path (`convert_held_to_final`) mints a real `INV` final bill with
//! the standard credit/stock rules and consumes the held row in the same
//! transaction, so a double resume cannot deduct stock twice.
use super::helpers::*;
use crate::commands::auth::AppState;
use crate::commands::{customers, sequences};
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

#[derive(Debug, Clone, Deserialize)]
pub struct ConvertHeld {
    pub held_id: i64,
    pub paid_amount: i64,
    pub payment_modes: Vec<PaymentSplit>,
    pub acknowledge_flag: bool,
}

fn validate_cart_lines(lines: &[CartLine]) -> Result<(), SaleError> {
    if lines.is_empty() {
        return Err(SaleError::EmptyCart);
    }
    for (i, l) in lines.iter().enumerate() {
        if l.qty <= 0.0 || !l.qty.is_finite() {
            return Err(SaleError::BadLineQty(i));
        }
        if l.price < 0 {
            return Err(SaleError::BadLinePrice(i));
        }
        if l.line_discount < 0 {
            return Err(SaleError::Other(anyhow::anyhow!(
                "line {}: line_discount cannot be negative",
                i
            )));
        }
    }
    Ok(())
}

/// Park the cart as a held bill. No stock movement, no tender, no paid
/// validation beyond "held bills take no payment yet".
pub fn park_sale(db: &Db, user_id: i64, sale: NewSale) -> Result<i64, SaleError> {
    if sale.kind != "held" {
        return Err(SaleError::InvalidKind(sale.kind));
    }
    validate_cart_lines(&sale.lines)?;
    if sale.bill_discount < 0 {
        return Err(SaleError::Other(anyhow::anyhow!(
            "bill_discount cannot be negative"
        )));
    }
    // The counter takes no money for a parked bill; the tender lands when the
    // bill is resumed to final.
    if sale.paid_amount != 0 || !sale.payment_modes.is_empty() {
        return Err(SaleError::Other(anyhow::anyhow!(
            "held bills take no payment: park with paid_amount 0 and no payment modes"
        )));
    }
    let total = cart_total(&sale.lines, sale.bill_discount);
    let no =
        sequences::mint_next_sale_no(db, sequences::Kind::SaleHld).map_err(SaleError::Other)?;
    let date = sale.date.unwrap_or_else(today);
    let now = now_epoch_ms();

    let id = db.with_conn_immediate(|c| -> Result<i64, SaleError> {
        let id: i64 = c.query_row(
            "INSERT INTO sales
                (no,customer_id,date,status,subtotal,bill_discount,total,
                 paid_amount,payment_modes_json,validity_days,user_id,created_at,updated_at)
             VALUES (?1,?2,?3,'held',?4,?5,?6,0,'[]',?7,?8,?9,?9)
             RETURNING id",
            params![
                no,
                sale.customer_id,
                date,
                cart_subtotal(&sale.lines),
                sale.bill_discount,
                total,
                sale.validity_days.unwrap_or(7).max(1),
                user_id,
                now,
            ],
            |r| r.get(0),
        )?;
        for (i, l) in sale.lines.iter().enumerate() {
            c.execute(
                "INSERT INTO sale_items
                    (sale_id,kind,item_id,formula_id,display_name,qty,price,unit_type,line_discount,shade_note,line_order)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                params![
                    id,
                    l.kind,
                    l.item_id,
                    l.formula_id,
                    l.display_name,
                    l.qty,
                    l.price,
                    l.unit_type,
                    l.line_discount,
                    l.shade_note,
                    i as i64,
                ],
            )?;
        }
        Ok(id)
    })?;
    Ok(id)
}

pub fn list_held_bills(db: &Db) -> AppResult<Vec<HeldBill>> {
    db.with_raw(|c| {
        let mut stmt = c.prepare(
            "SELECT s.id, s.no, s.customer_id, COALESCE(c.name, ''),
                    s.updated_at, s.total, COUNT(si.id)
             FROM sales s
             LEFT JOIN customers c ON c.id = s.customer_id
             LEFT JOIN sale_items si ON si.sale_id = s.id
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

/// Resume a held bill to a final bill: same money/stock rules as converting a
/// quotation, then the held row (and its lines) is deleted in the same
/// transaction. A second resume finds no held row and fails without touching
/// stock.
pub fn convert_held_to_final(db: &Db, user_id: i64, req: ConvertHeld) -> Result<i64, SaleError> {
    let date = today();
    db.with_conn_immediate(|c| -> Result<i64, SaleError> {
        // M3: mint sequence inside the transaction so a rollback doesn't waste a number.
        let no = sequences::mint_next_sale_no_with_conn(c, sequences::Kind::SaleInv)
            .map_err(SaleError::Other)?;
        let default_location: i64 = c.query_row(
            "SELECT id FROM locations WHERE is_active = 1 ORDER BY id LIMIT 1",
            [],
            |r| r.get(0),
        )?;
        let row = c
            .query_row(
                "SELECT id,customer_id,subtotal,bill_discount,total,status
                 FROM sales WHERE id = ?1",
                params![req.held_id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Option<i64>>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, String>(5)?,
                    ))
                },
            )
            .optional()
            .map_err(SaleError::Db)?;
        let (hid, cust, subtotal, bill_disc, total, status) = match row {
            Some(v) => v,
            None => return Err(SaleError::HeldNotFound(req.held_id)),
        };
        if status != "held" {
            return Err(SaleError::NotAHeldBill(hid, status));
        }
        let customer = match cust {
            Some(id) => Some(
                customers::get_by_id(c, id)
                    .map_err(|e| SaleError::Other(anyhow::anyhow!("{e}")))?
                    .ok_or_else(|| {
                        SaleError::Other(anyhow::anyhow!("customer {} not found", id))
                    })?,
            ),
            None => None,
        };
        if let Some(c) = customer.as_ref() {
            if c.is_flagged && !req.acknowledge_flag {
                return Err(SaleError::MustAcknowledgeFlag);
            }
        }
        validate_paid(req.paid_amount, total, customer.as_ref())?;
        let paid_sum = modes_sum(&req.payment_modes);
        if paid_sum != req.paid_amount {
            return Err(SaleError::ModesSumMismatch {
                got: paid_sum,
                want: req.paid_amount,
            });
        }
        if let Err(bad) = validate_payment_modes(&req.payment_modes) {
            return Err(SaleError::Other(anyhow::anyhow!(
                "payment split {}: amount must be > 0",
                bad
            )));
        }
        let payment_json =
            serde_json::to_string(&req.payment_modes).unwrap_or_else(|_| "[]".into());
        let new_id: i64 = c.query_row(
            "INSERT INTO sales
                (no,customer_id,date,status,subtotal,bill_discount,total,
                 paid_amount,payment_modes_json,user_id)
             VALUES (?1,?2,?3,'final',?4,?5,?6,?7,?8,?9)
             RETURNING id",
            params![
                no,
                cust,
                date,
                subtotal,
                bill_disc,
                total,
                req.paid_amount,
                payment_json,
                user_id,
            ],
            |r| r.get(0),
        )?;
        let now_epoch = now_epoch_ms();
        for pm in &req.payment_modes {
            c.execute(
                "INSERT INTO sale_payments (sale_id, mode, amount_paise, created_at, created_by) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![new_id, pm.mode, pm.amount, now_epoch, user_id],
            )?;
        }
        let mut stmt = c.prepare(
            "SELECT kind,item_id,formula_id,display_name,qty,price,unit_type,line_discount,shade_note,line_order
             FROM sale_items WHERE sale_id = ?1 ORDER BY line_order",
        )?;
        let mut rows = stmt.query(params![hid])?;
        while let Some(r) = rows.next()? {
            let kind: String = r.get(0)?;
            let item_id: Option<i64> = r.get(1)?;
            let formula_id: Option<i64> = r.get(2)?;
            let display_name: Option<String> = r.get(3)?;
            let qty: f64 = r.get(4)?;
            let price: i64 = r.get(5)?;
            let unit_type: String = r.get(6)?;
            let line_discount: i64 = r.get(7)?;
            let shade_note: Option<String> = r.get(8)?;
            let line_order: i64 = r.get(9)?;
            c.execute(
                "INSERT INTO sale_items
                    (sale_id,kind,item_id,formula_id,display_name,qty,price,unit_type,line_discount,shade_note,line_order)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                params![
                    new_id,
                    kind,
                    item_id,
                    formula_id,
                    display_name,
                    qty,
                    price,
                    unit_type,
                    line_discount,
                    shade_note,
                    line_order
                ],
            )?;
            deduct_stock_for_line(c, StockLineRef { kind: kind.as_str(), item_id, formula_id, qty }, default_location, new_id, user_id)?;
        }
        drop(rows);
        drop(stmt);
        // Consume the parked bill: a resume that already ran leaves no row, so
        // a retry fails with HeldNotFound instead of minting a second bill.
        c.execute("DELETE FROM sale_items WHERE sale_id = ?1", params![hid])?;
        c.execute("DELETE FROM sales WHERE id = ?1", params![hid])?;
        Ok(new_id)
    })
}

/// Delete a parked bill. Refuses non-held rows so a caller cannot void a real
/// bill through this path (reversals go through `create_sale_return`).
pub fn delete_held_bill(db: &Db, id: i64) -> Result<(), SaleError> {
    db.with_conn_immediate(|c| -> Result<(), SaleError> {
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
        c.execute("DELETE FROM sale_items WHERE sale_id = ?1", params![id])?;
        c.execute("DELETE FROM sales WHERE id = ?1", params![id])?;
        Ok(())
    })
}

// -----------------------------------------------------------------------------
// Tauri command surface.
// -----------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_park_sale(state: tauri::State<'_, AppState>, sale: NewSale) -> AppResult<i64> {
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
    park_sale(db, user.id, sale).map_err(AppError::from)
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
    req: ConvertHeld,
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
    convert_held_to_final(db, user.id, req).map_err(AppError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_delete_held_bill(state: tauri::State<'_, AppState>, id: i64) -> AppResult<()> {
    ipc_auth::authorize_err("cmd_delete_held_bill", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    delete_held_bill(db, id).map_err(AppError::from)
}

#[cfg(test)]
mod tests {
    use super::super::create_quotation;
    use super::*;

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
            c.execute(
                "INSERT INTO items (sku_code, name, unit_code, unit_label, retail_price_paise, cost_paise, created_at, updated_at) \
                 VALUES ('SK001', 'Test Item', 'L', 'Liter', 10000, 5000, 0, 0)",
                [],
            )
            .unwrap();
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
            unit_type: "pcs".into(),
            line_discount: 0,
            shade_note: None,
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
