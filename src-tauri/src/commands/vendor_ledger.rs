//! Vendor ledger: what the shop owes each supplier, payments to them, and the
//! period ledger (inward bills and payments with a running balance).
//! Outstanding is `vendors::OUTSTANDING_SQL`:
//! `opening_balance + Σ(purchases) - Σ(payments)`.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use tauri::State;

use crate::commands::auth::AppState;
use crate::commands::customer_ledger::{fold_period, particulars, LedgerRow};
use crate::commands::idempotency;
use crate::commands::purchases::{
    clean_text, db_error, ms_to_date, parse_date, required_reason, MAX_PAISE,
};
use crate::commands::sales::{now_epoch_ms, today};
use crate::commands::vendors;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::session::{require_auth, require_role, Role, User};

// -----------------------------------------------------------------------------
// Outstanding balance (impl + Tauri command).
// -----------------------------------------------------------------------------

pub fn vendor_outstanding_impl(db: &Db, id: i64) -> AppResult<vendors::VendorOutstanding> {
    db.with_raw(|c| compute_outstanding_tx(c, id))
}

pub fn compute_outstanding_tx(
    tx: &rusqlite::Connection,
    id: i64,
) -> AppResult<vendors::VendorOutstanding> {
    let sql = format!(
        "SELECT v.opening_balance_paise,
                COALESCE((SELECT SUM(total_paise) FROM purchases WHERE vendor_id = v.id AND status='finalized' AND receipt_kind='purchase'), 0),
                COALESCE((SELECT SUM(amount_paise) FROM vendor_payments WHERE vendor_id = v.id AND reversed_at IS NULL), 0),
                {}
         FROM vendors v WHERE v.id = ?1",
        vendors::OUTSTANDING_SQL
    );
    tx.query_row(&sql, params![id], |r| {
        Ok(vendors::VendorOutstanding {
            vendor_id: id,
            opening_balance: r.get(0)?,
            total_purchases: r.get(1)?,
            total_payments: r.get(2)?,
            outstanding: r.get(3)?,
        })
    })
    .map_err(Into::into)
}

#[tauri::command(rename_all = "snake_case")]
pub fn vendor_outstanding(
    state: State<'_, AppState>,
    id: i64,
) -> AppResult<vendors::VendorOutstanding> {
    let user = require_auth("vendor_outstanding", state.inner())?;
    require_role(&user, &[Role::Owner])?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    vendor_outstanding_impl(db, id).map_err(db_error)
}

// -----------------------------------------------------------------------------
// Ledger.
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct VendorLedger {
    pub vendor_id: i64,
    /// Balance brought forward into the period (the vendor's opening balance
    /// when the period is unbounded).
    pub opening_balance_paise: i64,
    pub closing_balance_paise: i64,
    pub rows: Vec<LedgerRow>,
}

/// Each inward (debit, dated by the vendor's bill date) and each payment
/// (credit). `from` / `to` as for `customer_ledger::fold_period`.
pub fn vendor_ledger_impl(
    db: &Db,
    vendor_id: i64,
    from: Option<&str>,
    to: Option<&str>,
) -> AppResult<VendorLedger> {
    db.with_raw(|c| {
        let opening: i64 = c.query_row(
            "SELECT opening_balance_paise FROM vendors WHERE id = ?1",
            params![vendor_id],
            |r| r.get(0),
        )?;
        let mut rows: Vec<LedgerRow> = Vec::new();

        let mut stmt = c.prepare(
            "SELECT id, purchase_number, bill_date, created_at, total_paise, bill_number, notes
              FROM purchases WHERE vendor_id = ?1 AND status='finalized' AND receipt_kind='purchase'",
        )?;
        let purchases = stmt.query_map(params![vendor_id], |r| {
            let created_at: i64 = r.get(3)?;
            Ok(LedgerRow {
                kind: "purchase",
                source_id: r.get(0)?,
                date: ms_to_date(r.get::<_, Option<i64>>(2)?.unwrap_or(created_at)),
                ref_no: r.get(1)?,
                particulars: particulars([
                    r.get::<_, Option<String>>(5)?.map(|no| format!("Bill {no}")),
                    r.get(6)?,
                    None,
                ]),
                mode: None,
                debit_paise: r.get(4)?,
                credit_paise: 0,
                balance_paise: 0,
                recorded_by: None,
                created_at,
            })
        })?;
        rows.extend(purchases.collect::<Result<Vec<_>, _>>()?);

        let mut stmt = c.prepare(
            "SELECT vp.id, vp.created_at, vp.amount_paise, vp.mode, vp.reference, vp.note, pu.purchase_number, u.name
             FROM vendor_payments vp LEFT JOIN purchases pu ON pu.id = vp.purchase_id
             LEFT JOIN users u ON u.id = vp.created_by
              WHERE vp.vendor_id = ?1 AND vp.reversed_at IS NULL",
        )?;
        let payments = stmt.query_map(params![vendor_id], |r| {
            let created_at: i64 = r.get(1)?;
            Ok(LedgerRow {
                kind: "payment",
                source_id: r.get(0)?,
                date: ms_to_date(created_at),
                ref_no: None,
                particulars: particulars([
                    r.get::<_, Option<String>>(6)?.map(|no| format!("against {no}")),
                    r.get(4)?,
                    r.get(5)?,
                ]),
                mode: r.get(3)?,
                debit_paise: 0,
                credit_paise: r.get(2)?,
                balance_paise: 0,
                recorded_by: r.get(7)?,
                created_at,
            })
        })?;
        rows.extend(payments.collect::<Result<Vec<_>, _>>()?);

        let (brought_forward, closing, rows) = fold_period(opening, rows, from, to);
        Ok(VendorLedger {
            vendor_id,
            opening_balance_paise: brought_forward,
            closing_balance_paise: closing,
            rows,
        })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_vendor_ledger(
    state: State<'_, AppState>,
    vendor_id: i64,
    from_date: Option<String>,
    to_date: Option<String>,
) -> AppResult<VendorLedger> {
    let user = require_auth("cmd_vendor_ledger", state.inner())?;
    require_role(&user, &[Role::Owner])?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    vendor_ledger_impl(db, vendor_id, from_date.as_deref(), to_date.as_deref()).map_err(db_error)
}

// -----------------------------------------------------------------------------
// Payments.
// -----------------------------------------------------------------------------

pub(super) fn valid_vendor_payment_mode(mode: &str) -> bool {
    matches!(mode, "cash" | "upi" | "card" | "bank" | "cheque")
}

pub fn record_vendor_payment_impl(
    db: &Db,
    user: &User,
    payload: vendors::VendorPayment,
) -> AppResult<vendors::VendorOutstanding> {
    db.with_tx(|tx| record_vendor_payment_tx(tx, user.id, &payload))
}

fn record_vendor_payment_tx(
    tx: &Connection,
    actor: i64,
    payload: &vendors::VendorPayment,
) -> AppResult<vendors::VendorOutstanding> {
    if !(1..=MAX_PAISE).contains(&payload.amount) {
        return Err(AppError::Validation(
            "Payment amount is out of range".into(),
        ));
    }
    if !valid_vendor_payment_mode(&payload.mode) {
        return Err(AppError::Validation(
            "Choose a valid vendor payment mode".into(),
        ));
    }
    // As for customer payments: today keeps the real time so the payment
    // sorts after today's inward; a backdated one sits at local midnight.
    let date_ms = parse_date(&payload.date)?;
    let today = today();
    if payload.date > today {
        return Err(AppError::Validation(
            "payment date cannot be in the future".into(),
        ));
    }
    let created_at = if payload.date == today {
        now_epoch_ms()
    } else {
        date_ms
    };
    let reference = clean_text(payload.reference.as_deref(), "payment reference", 250)?;
    let notes = clean_text(payload.notes.as_deref(), "payment notes", 4000)?;
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM vendors WHERE id = ?1)",
        params![payload.vendor_id],
        |r| r.get(0),
    )?;
    if !exists {
        return Err(AppError::NotFound(format!("vendor {}", payload.vendor_id)));
    }
    tx.execute(
        "INSERT INTO vendor_payments (vendor_id, purchase_id, mode, amount_paise, reference, note, created_at, created_by) VALUES (?1, NULL, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            payload.vendor_id,
            payload.mode,
            payload.amount,
            reference,
            notes,
            created_at,
            actor,
        ],
    )?;
    compute_outstanding_tx(tx, payload.vendor_id)
}

#[tauri::command(rename_all = "snake_case")]
pub fn record_vendor_payment(
    state: State<'_, AppState>,
    payload: vendors::VendorPayment,
    request_id: String,
) -> AppResult<vendors::VendorOutstanding> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let user = require_auth("record_vendor_payment", state.inner())?;
    require_role(&user, &[Role::Owner])?;
    db.with_tx(|tx| {
        idempotency::run(
            tx,
            &request_id,
            user.id,
            "record_vendor_payment",
            &payload,
            || record_vendor_payment_tx(tx, user.id, &payload),
        )
    })
    .map_err(db_error)
}

#[cfg(test)]
pub(super) fn reverse_vendor_payment(
    db: &Db,
    actor: i64,
    payment_id: i64,
    reason: &str,
) -> AppResult<vendors::VendorOutstanding> {
    db.with_tx(|c| reverse_vendor_payment_tx(c, actor, payment_id, reason))
}

fn reverse_vendor_payment_tx(
    c: &Connection,
    actor: i64,
    payment_id: i64,
    reason: &str,
) -> AppResult<vendors::VendorOutstanding> {
    let reason = required_reason(reason)?;
    let (vendor, purchase, amount, reversed): (i64, Option<i64>, i64, Option<i64>) = c
        .query_row(
            "SELECT vendor_id,purchase_id,amount_paise,reversed_at FROM vendor_payments WHERE id=?1",
            [payment_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .ok_or_else(|| AppError::NotFound("Vendor payment not found".into()))?;
    if reversed.is_some() {
        return Err(AppError::Conflict(
            "Vendor payment is already reversed".into(),
        ));
    }
    let now = now_epoch_ms();
    if let Some(purchase) = purchase {
        let changed = c.execute(
            "UPDATE purchases SET paid_paise=paid_paise-?3,balance_paise=balance_paise+?3,
                 updated_at=?4,updated_by=?5
             WHERE id=?1 AND vendor_id=?2 AND status='finalized' AND receipt_kind='purchase'
               AND paid_paise>=?3 AND balance_paise=total_paise-paid_paise
               AND paid_paise=(SELECT COALESCE(SUM(amount_paise),0) FROM vendor_payments
                                WHERE purchase_id=?1 AND reversed_at IS NULL)",
            params![purchase, vendor, amount, now, actor],
        )?;
        if changed != 1 {
            return Err(AppError::Conflict(
                "Linked purchase payment totals do not reconcile".into(),
            ));
        }
    }
    c.execute(
        "UPDATE vendor_payments SET reversed_at=?2,reversed_by=?3,reversal_reason=?4
         WHERE id=?1 AND reversed_at IS NULL",
        params![payment_id, now, actor, reason],
    )?;
    compute_outstanding_tx(c, vendor)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_reverse_vendor_payment(
    state: State<'_, AppState>,
    payment_id: i64,
    reason: String,
    request_id: String,
) -> AppResult<vendors::VendorOutstanding> {
    let user = require_auth("cmd_reverse_vendor_payment", state.inner())?;
    require_role(&user, &[Role::Owner])?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("Database lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    db.with_tx(|c| {
        idempotency::run(
            c,
            &request_id,
            user.id,
            "cmd_reverse_vendor_payment",
            &(payment_id, &reason),
            || reverse_vendor_payment_tx(c, user.id, payment_id, &reason),
        )
    })
    .map_err(db_error)
}

// -----------------------------------------------------------------------------
// Tests.
// -----------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::purchases::tests::{priced_paint, seeded_db};
    use crate::db::Db;
    use serde_json::json;
    use tauri::Manager;

    #[test]
    fn vendor_outstanding_denies_cashier_and_keeps_owner_wire() {
        let state = AppState::default();
        *state.db.lock().unwrap() = Some(seeded());
        *state.session.lock().unwrap() = Some(crate::commands::auth::User {
            id: 1,
            name: "Test user".into(),
            role: "cashier".into(),
            is_active: true,
        });
        let app = tauri::test::mock_builder()
            .manage(state)
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let state = app.state::<AppState>();
        let read = || serde_json::to_value(vendor_outstanding(state.clone(), 1).unwrap()).unwrap();
        let expected = |outstanding, opening_balance, total_purchases, total_payments| {
            json!({
                "vendor_id": 1, "outstanding": outstanding, "opening_balance": opening_balance,
                "total_purchases": total_purchases, "total_payments": total_payments
            })
        };
        assert!(vendor_outstanding(state.clone(), 1).is_err());
        let date = today();
        let submit = |amount, request_id: &str| {
            record_vendor_payment(state.clone(), pay(1, amount, &date), request_id.into())
        };
        let request_id = uuid::Uuid::new_v4().to_string();
        assert!(submit(100, &request_id).is_err());
        state.session.lock().unwrap().as_mut().unwrap().role = "owner".into();
        assert_eq!(read(), expected(7000, 1000, 8000, 2000));
        let payment = submit(100, &request_id).unwrap();
        assert_eq!(
            serde_json::to_value(payment).unwrap(),
            expected(6900, 1000, 8000, 2100)
        );
        assert!(matches!(
            submit(101, &request_id),
            Err(AppError::Conflict(_))
        ));
        let second = uuid::Uuid::new_v4().to_string();
        assert_eq!(submit(100, &second).unwrap().outstanding, 6800);
        assert_eq!(submit(100, &request_id).unwrap().outstanding, 6900);
        assert_eq!(read(), expected(6800, 1000, 8000, 2200));
        state.session.lock().unwrap().as_mut().unwrap().role = "cashier".into();
        assert!(matches!(
            submit(100, &request_id),
            Err(AppError::Unauthorized(_))
        ));
    }

    #[test]
    fn compute_outstanding_with_payment() {
        let db = seeded_db();
        priced_paint(&db, 1, 5000, None, &today());
        record_vendor_payment_impl(&db, &owner(), pay(1, 2000, &today())).unwrap();
        let out = vendor_outstanding_impl(&db, 1).unwrap();
        assert_eq!(out.total_purchases, 5000);
        assert_eq!(out.total_payments, 2000);
        assert_eq!(out.outstanding, 3000);
    }

    #[test]
    fn compute_outstanding_tx_with_payment() {
        let db = Db::open_in_memory().unwrap();
        db.with_raw(|c| {
            c.execute("INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, is_active, created_at, updated_at) VALUES ('O', 'owner', X'00', X'00', 6, 1, 0, 0)", []).unwrap();
            c.execute("INSERT INTO vendors (name, opening_balance_paise, is_active, created_at, updated_at) VALUES ('V', 0, 1, 0, 0)", []).unwrap();
        });
        let out = db.with_tx(|tx| {
            tx.execute(
                "INSERT INTO vendor_payments (vendor_id, purchase_id, mode, amount_paise, reference, note, created_at, created_by) VALUES (1, NULL, 'cash', 100, NULL, NULL, 0, 1)",
                [],
            ).unwrap();
            compute_outstanding_tx(tx, 1)
        }).unwrap();
        assert_eq!(out.outstanding, -100);
    }

    fn owner() -> User {
        User {
            id: 1,
            name: "O".into(),
            role: Role::Owner,
        }
    }

    fn pay(vendor_id: i64, amount: i64, date: &str) -> vendors::VendorPayment {
        vendors::VendorPayment {
            vendor_id,
            amount,
            mode: "upi".into(),
            date: date.into(),
            notes: Some("part".into()),
            reference: Some(" UTR9 ".into()),
        }
    }

    /// Vendor 1 (opening 1000): PINV-1 5000 billed 2 Apr, a 2000 payment on
    /// 5 Apr, PINV-2 3000 billed 10 Apr. Vendor 2 owes
    /// nothing; vendor 3 is archived and owes 500.
    fn seeded() -> Db {
        let db = seeded_db();
        db.with_raw(|c| {
            c.execute_batch(
                "UPDATE vendors SET name='Asian',opening_balance_paise=1000 WHERE id=1;
                 INSERT INTO vendors(name,opening_balance_paise,is_active,created_at,updated_at)
                    VALUES ('Berger',0,1,0,0),('Old',500,0,0,0);",
            )
            .unwrap();
        });
        priced_paint(&db, 1, 5000, Some("B-7"), "2026-04-02");
        priced_paint(&db, 1, 3000, None, "2026-04-10");
        record_vendor_payment_impl(&db, &owner(), pay(1, 2000, "2026-04-05")).unwrap();
        db
    }

    #[test]
    fn ledger_runs_inward_and_payments_and_closes_on_payable() {
        let db = seeded();
        let ledger = vendor_ledger_impl(&db, 1, None, None).unwrap();
        let summary: Vec<_> = ledger
            .rows
            .iter()
            .map(|r| {
                (
                    r.kind,
                    r.date.as_str(),
                    r.ref_no.as_deref(),
                    r.debit_paise,
                    r.credit_paise,
                    r.balance_paise,
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                ("purchase", "2026-04-02", Some("PINV-0001"), 5000, 0, 6000),
                ("payment", "2026-04-05", None, 0, 2000, 4000),
                ("purchase", "2026-04-10", Some("PINV-0002"), 3000, 0, 7000),
            ]
        );
        assert_eq!(ledger.opening_balance_paise, 1000);
        assert_eq!(ledger.closing_balance_paise, 7000);
        assert_eq!(ledger.rows[0].particulars.as_deref(), Some("Bill B-7"));
        let payment = &ledger.rows[1];
        assert_eq!(payment.mode.as_deref(), Some("upi"));
        assert_eq!(payment.particulars.as_deref(), Some("UTR9 · part"));
        assert_eq!(payment.recorded_by.as_deref(), Some("Owner"));

        // The one payable: ledger closing = outstanding = the list's column.
        assert_eq!(vendor_outstanding_impl(&db, 1).unwrap().outstanding, 7000);
        let list = vendors::list_vendors_paged(&db, Default::default()).unwrap();
        let asian = list.rows.iter().find(|r| r.vendor.id == 1).unwrap();
        assert_eq!(asian.outstanding_paise, 7000);
    }

    #[test]
    fn ledger_period_brings_payable_forward_and_stops_at_to() {
        let db = seeded();
        let ledger = vendor_ledger_impl(&db, 1, Some("2026-04-03"), Some("2026-04-06")).unwrap();
        assert_eq!(ledger.opening_balance_paise, 6000);
        assert_eq!(ledger.rows.len(), 1);
        assert_eq!(ledger.rows[0].kind, "payment");
        assert_eq!(ledger.closing_balance_paise, 4000);
    }

    #[test]
    fn payment_rejects_a_future_date_and_keeps_todays_time() {
        let db = seeded();
        let tomorrow = (chrono::Local::now() + chrono::Duration::days(1))
            .format("%Y-%m-%d")
            .to_string();
        let err = record_vendor_payment_impl(&db, &owner(), pay(1, 100, &tomorrow)).unwrap_err();
        assert!(err.to_string().contains("future"), "{err}");

        let out = record_vendor_payment_impl(&db, &owner(), pay(1, 100, &today())).unwrap();
        assert_eq!(out.outstanding, 6900);
        let (created_at, reference): (i64, String) = db.with_raw(|c| {
            c.query_row(
                "SELECT created_at, reference FROM vendor_payments ORDER BY id DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        });
        assert!(
            created_at > parse_date(&today()).unwrap(),
            "today's payment keeps the time of day"
        );
        assert_eq!(reference, "UTR9");
        let ledger = vendor_ledger_impl(&db, 1, Some(&today()), None).unwrap();
        assert_eq!(ledger.rows.last().unwrap().balance_paise, 6900);
    }

    #[test]
    fn list_filters_and_sorts_by_payable_and_metrics_add_it_up() {
        let db = seeded();
        let mut q = crate::db::list::ListQuery {
            sort_field: Some("outstanding_paise".into()),
            sort_dir: Some("desc".into()),
            ..Default::default()
        };
        q.filters.insert("include_inactive".into(), true.into());
        let names: Vec<_> = vendors::list_vendors_paged(&db, q.clone())
            .unwrap()
            .rows
            .into_iter()
            .map(|r| (r.vendor.name, r.outstanding_paise))
            .collect();
        assert_eq!(
            names,
            vec![
                ("Asian".into(), 7000),
                ("Old".into(), 500),
                ("Berger".into(), 0)
            ]
        );

        q.filters.remove("include_inactive");
        q.filters.insert("has_balance".into(), true.into());
        let page = vendors::list_vendors_paged(&db, q).unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.rows[0].vendor.name, "Asian");

        let m = vendors::vendor_metrics(&db).unwrap();
        assert_eq!((m.total, m.active, m.inactive), (3, 2, 1));
        assert_eq!((m.payable_total, m.with_dues_count), (7000, 1));
    }
}
