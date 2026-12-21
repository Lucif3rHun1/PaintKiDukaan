//! Customer ledger reads + payments + Tauri command wrappers.
//!
//! Ledger rows: each final bill at its gross value, each return as its own
//! row, each khata payment. The pair (bill + its returns) nets to today's
//! `total - paid_amount`, so the closing balance equals
//! `customer_outstanding_impl`. FBills never appear (they carry no dues).

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::commands::auth::AppState;
use crate::commands::customers;
use crate::commands::day_close::ensure_posting_day_open;
use crate::commands::idempotency;
use crate::commands::purchases::{db_error, ms_to_date};
use crate::commands::sales::date_to_ms;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::security::ipc_auth;
use crate::session::{require_auth, require_role, Role};

/// One party-ledger line. `kind` is `sale` | `return` | `payment` for a
/// customer and `purchase` | `payment` for a vendor; `source_id` is the id of
/// the record behind it.
#[derive(Debug, Clone, Serialize)]
pub struct LedgerRow {
    pub kind: &'static str,
    pub source_id: i64,
    /// Local YYYY-MM-DD.
    pub date: String,
    pub ref_no: Option<String>,
    pub particulars: Option<String>,
    /// Comma-separated tender modes, `balance` (dues) excluded.
    pub mode: Option<String>,
    pub debit_paise: i64,
    pub credit_paise: i64,
    pub balance_paise: i64,
    /// Who recorded a payment row; `None` for bills and returns.
    pub recorded_by: Option<String>,
    #[serde(skip)]
    pub(crate) created_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CustomerLedger {
    pub customer_id: i64,
    /// Balance brought forward into the period (the customer's opening
    /// balance when the period is unbounded).
    pub opening_balance_paise: i64,
    pub closing_balance_paise: i64,
    pub rows: Vec<LedgerRow>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RecordCustomerPayment {
    pub customer_id: i64,
    pub amount: i64,
    pub mode: String,
    pub date: String,
    pub note: Option<String>,
    pub reference: Option<String>,
    /// Optional bill this payment is against: must be a final bill of the
    /// same customer.
    pub sale_id: Option<i64>,
}

// ---- Reads -----------------------------------------------------------------

/// Same day and time: the bill or inward first, then a return, then a payment.
fn kind_rank(kind: &str) -> u8 {
    match kind {
        "return" => 1,
        "payment" => 2,
        _ => 0,
    }
}

/// " · "-joined non-blank parts, or `None`.
pub(crate) fn particulars(parts: [Option<String>; 3]) -> Option<String> {
    let parts: Vec<String> = parts
        .into_iter()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// Sorts `rows` by date, then entry time, and runs the balance on from
/// `opening`. `from` / `to` are inclusive local YYYY-MM-DD bounds; `None` or
/// empty is unbounded. Rows before `from` fold into the brought-forward
/// balance. Returns (brought forward, closing, the rows in the period).
pub(crate) fn fold_period(
    opening: i64,
    mut rows: Vec<LedgerRow>,
    from: Option<&str>,
    to: Option<&str>,
) -> (i64, i64, Vec<LedgerRow>) {
    rows.sort_by(|a, b| {
        (&a.date, a.created_at, kind_rank(a.kind), a.source_id).cmp(&(
            &b.date,
            b.created_at,
            kind_rank(b.kind),
            b.source_id,
        ))
    });

    let from = from.filter(|d| !d.is_empty());
    let to = to.filter(|d| !d.is_empty());
    let mut balance = opening;
    let mut brought_forward = opening;
    let mut kept = Vec::new();
    for mut row in rows {
        if to.is_some_and(|t| row.date.as_str() > t) {
            break;
        }
        balance += row.debit_paise - row.credit_paise;
        row.balance_paise = balance;
        if from.is_some_and(|f| row.date.as_str() < f) {
            brought_forward = balance;
        } else {
            kept.push(row);
        }
    }
    (brought_forward, balance, kept)
}

/// `from` / `to` as for [`fold_period`].
pub fn customer_ledger_impl(
    db: &Db,
    customer_id: i64,
    from: Option<&str>,
    to: Option<&str>,
) -> AppResult<CustomerLedger> {
    db.with_raw(|c| {
        let opening: i64 = c.query_row(
            "SELECT opening_balance_paise FROM customers WHERE id = ?1",
            params![customer_id],
            |r| r.get(0),
        )?;
        let mut rows: Vec<LedgerRow> = Vec::new();

        // Restore the original tender on the bill date; cash refunds post on their own dates below.
        let mut stmt = c.prepare(
            "SELECT s.id, s.no, NULLIF(s.date, ''), s.created_at,
                    s.total,
                    s.paid_amount + COALESCE((SELECT SUM(p.amount_paise) FROM sale_return_payments p
                        JOIN sale_returns r ON r.id = p.sale_return_id
                        WHERE r.sale_id = s.id AND p.mode <> 'balance'), 0),
                    (SELECT GROUP_CONCAT(DISTINCT mode) FROM sale_payments WHERE sale_id = s.id AND mode <> 'balance'),
                    (SELECT COUNT(*) FROM sale_items WHERE sale_id = s.id)
             FROM sales s
             WHERE s.customer_id = ?1 AND s.status = 'final'",
        )?;
        let sales = stmt.query_map(params![customer_id], |r| {
            let created_at: i64 = r.get(3)?;
            let items: i64 = r.get(7)?;
            Ok(LedgerRow {
                kind: "sale",
                source_id: r.get(0)?,
                date: r.get::<_, Option<String>>(2)?.unwrap_or_else(|| ms_to_date(created_at)),
                ref_no: r.get(1)?,
                particulars: Some(format!("{items} item{}", if items == 1 { "" } else { "s" })),
                mode: r.get(6)?,
                debit_paise: r.get(4)?,
                credit_paise: r.get(5)?,
                balance_paise: 0,
                recorded_by: None,
                created_at,
            })
        })?;
        rows.extend(sales.collect::<Result<Vec<_>, _>>()?);

        // A return credits its full value; cash handed back is its debit.
        let mut stmt = c.prepare(
            "SELECT r.id, r.no, s.no, NULLIF(r.date, ''), r.created_at, r.refund_total_paise,
                    COALESCE((SELECT SUM(amount_paise) FROM sale_return_payments
                        WHERE sale_return_id = r.id AND mode <> 'balance'), 0),
                    (SELECT GROUP_CONCAT(DISTINCT mode) FROM sale_return_payments
                        WHERE sale_return_id = r.id AND mode <> 'balance')
             FROM sale_returns r JOIN sales s ON s.id = r.sale_id
             WHERE s.customer_id = ?1 AND s.status = 'final'",
        )?;
        let returns = stmt.query_map(params![customer_id], |r| {
            let created_at: i64 = r.get(4)?;
            let sale_no: String = r.get(2)?;
            Ok(LedgerRow {
                kind: "return",
                source_id: r.get(0)?,
                date: r.get::<_, Option<String>>(3)?.unwrap_or_else(|| ms_to_date(created_at)),
                ref_no: r.get(1)?,
                particulars: Some(format!("against {sale_no}")),
                mode: r.get(7)?,
                debit_paise: r.get(6)?,
                credit_paise: r.get(5)?,
                balance_paise: 0,
                recorded_by: None,
                created_at,
            })
        })?;
        rows.extend(returns.collect::<Result<Vec<_>, _>>()?);

        let mut stmt = c.prepare(
            "SELECT p.id, p.created_at, p.amount_paise, p.mode, p.reference, p.note, s.no, u.name
             FROM customer_payments p LEFT JOIN sales s ON s.id = p.sale_id
             LEFT JOIN users u ON u.id = p.created_by
             WHERE p.customer_id = ?1",
        )?;
        let payments = stmt.query_map(params![customer_id], |r| {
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
        Ok(CustomerLedger {
            customer_id,
            opening_balance_paise: brought_forward,
            closing_balance_paise: closing,
            rows,
        })
    })
}

// ---- Outstanding balance ---------------------------------------------------

/// All-time: opening + billed − counter − khata = outstanding. Deduct actual
/// refunds from original billed totals; counter receipts are already net of
/// cash handed back.
pub fn customer_outstanding_impl(db: &Db, id: i64) -> AppResult<customers::CustomerOutstanding> {
    db.with_raw(|c| compute_outstanding_tx(c, id))
}

fn compute_outstanding_tx(c: &Connection, id: i64) -> AppResult<customers::CustomerOutstanding> {
    let sql = format!(
        "SELECT c.opening_balance_paise, COALESCE(SUM({}), 0), COALESCE(SUM(s.paid_amount), 0)
         FROM customers c LEFT JOIN sales s ON s.customer_id = c.id AND s.status = 'final'
         WHERE c.id = ?1 GROUP BY c.id",
        customers::FINAL_NET_SQL,
    );
    let (opening, billed_total, received_counter): (i64, i64, i64) =
        c.query_row(&sql, params![id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    let received_khata: i64 = c.query_row(
        "SELECT COALESCE(SUM(amount_paise), 0) FROM customer_payments WHERE customer_id = ?1",
        params![id],
        |r| r.get(0),
    )?;
    let outstanding = i64::try_from(
        i128::from(opening) + i128::from(billed_total)
            - i128::from(received_counter)
            - i128::from(received_khata),
    )
    .map_err(|_| AppError::Validation("Customer balance is out of range".into()))?;
    Ok(customers::CustomerOutstanding {
        customer_id: id,
        opening_balance_paise: opening,
        billed_total,
        received_counter,
        received_khata,
        outstanding,
    })
}

// ---- Writes ----------------------------------------------------------------

pub fn record_customer_payment_impl(
    db: &Db,
    user: &crate::session::User,
    req: RecordCustomerPayment,
) -> AppResult<customers::CustomerOutstanding> {
    require_role(user, &[Role::Owner, Role::Cashier])?;
    db.with_conn_immediate(|c| record_customer_payment_tx(c, user.id, &req))
}

fn record_customer_payment_tx(
    c: &Connection,
    actor: i64,
    req: &RecordCustomerPayment,
) -> AppResult<customers::CustomerOutstanding> {
    if req.amount <= 0 {
        return Err(AppError::Validation("payment amount must be > 0".into()));
    }
    if req.mode.trim().is_empty() {
        return Err(AppError::Validation("payment mode is required".into()));
    }
    let reference = req
        .reference
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let customer_id = req.customer_id;

    ensure_posting_day_open(c, &req.date)?;
    // Use the same local clock sample for the day and its real-time stamp.
    let now = chrono::Local::now();
    let today = now.format("%Y-%m-%d").to_string();
    if req.date > today {
        return Err(AppError::Validation(
            "payment date cannot be in the future".into(),
        ));
    }
    let created_at = if req.date == today {
        now.timestamp_millis()
    } else {
        date_to_ms(&req.date)
    };
    if ms_to_date(created_at) != req.date {
        return Err(AppError::Validation(
            "payment date could not be resolved in the local time zone".into(),
        ));
    }
    let exists: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM customers WHERE id = ?1)",
        params![customer_id],
        |r| r.get(0),
    )?;
    if !exists {
        return Err(AppError::NotFound(format!("customer {}", customer_id)));
    }
    if let Some(sale_id) = req.sale_id {
        let ok: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM sales WHERE id = ?1 AND customer_id = ?2 AND status = 'final')",
            params![sale_id, customer_id],
            |r| r.get(0),
        )?;
        if !ok {
            return Err(AppError::Validation(
                "a payment can only be against a final bill of this customer".into(),
            ));
        }
    }
    c.execute(
        "INSERT INTO customer_payments (customer_id, sale_id, mode, amount_paise, reference, note, created_at, created_by)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            customer_id,
            req.sale_id,
            req.mode,
            req.amount,
            reference,
            req.note,
            created_at,
            actor,
        ],
    )?;
    compute_outstanding_tx(c, customer_id)
}

// ---- Tauri command wrappers ------------------------------------------------

fn visible_outstanding(
    mut balance: customers::CustomerOutstanding,
    role: Role,
) -> customers::CustomerOutstanding {
    if role != Role::Owner {
        // Zeroes preserve the numeric IPC fields; they are withheld totals, not real history.
        balance.opening_balance_paise = 0;
        balance.billed_total = 0;
        balance.received_counter = 0;
        balance.received_khata = 0;
    }
    balance
}

#[tauri::command(rename_all = "snake_case")]
pub fn customer_ledger(
    state: State<'_, AppState>,
    customer_id: i64,
    from_date: Option<String>,
    to_date: Option<String>,
) -> AppResult<CustomerLedger> {
    ipc_auth::authorize_err("customer_ledger", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    customer_ledger_impl(db, customer_id, from_date.as_deref(), to_date.as_deref())
}

#[tauri::command(rename_all = "snake_case")]
pub fn record_customer_payment(
    state: State<'_, AppState>,
    args: RecordCustomerPayment,
    request_id: String,
) -> AppResult<customers::CustomerOutstanding> {
    let user = require_auth("record_customer_payment", state.inner())?;
    require_role(&user, &[Role::Owner, Role::Cashier])?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let balance = db
        .with_conn_immediate(|c| {
            idempotency::run(
                c,
                &request_id,
                user.id,
                "record_customer_payment",
                &args,
                || record_customer_payment_tx(c, user.id, &args),
            )
        })
        .map_err(db_error)?;
    Ok(visible_outstanding(balance, user.role))
}

#[tauri::command(rename_all = "snake_case")]
pub fn customer_outstanding(
    state: State<'_, AppState>,
    id: i64,
) -> AppResult<customers::CustomerOutstanding> {
    let user = require_auth("customer_outstanding", state.inner())?;
    require_role(&user, &[Role::Owner, Role::Cashier])?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(visible_outstanding(
        customer_outstanding_impl(db, id)?,
        user.role,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::sales::{now_epoch_ms, today};
    use crate::db::Db;
    use crate::session::User;
    use serde_json::json;
    use tauri::Manager;

    #[test]
    fn customer_outstanding_wire_keeps_balance_without_cashier_history() {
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
        let read =
            || serde_json::to_value(customer_outstanding(state.clone(), 1).unwrap()).unwrap();
        let date = today();
        let pay = |amount, request_id: &str| {
            record_customer_payment(
                state.clone(),
                RecordCustomerPayment {
                    customer_id: 1,
                    amount,
                    mode: "cash".into(),
                    date: date.clone(),
                    note: None,
                    reference: None,
                    sale_id: None,
                },
                request_id.into(),
            )
            .map(|balance| serde_json::to_value(balance).unwrap())
        };
        let expected = |outstanding,
                        opening_balance_paise,
                        billed_total,
                        received_counter,
                        received_khata| {
            json!({
                "customer_id": 1, "outstanding": outstanding, "opening_balance_paise": opening_balance_paise,
                "billed_total": billed_total, "received_counter": received_counter, "received_khata": received_khata
            })
        };
        assert_eq!(read(), expected(550, 0, 0, 0, 0));
        let first = uuid::Uuid::new_v4().to_string();
        assert_eq!(pay(100, &first).unwrap(), expected(450, 0, 0, 0, 0));
        assert_eq!(pay(100, &first).unwrap(), expected(450, 0, 0, 0, 0));
        assert!(matches!(pay(101, &first), Err(AppError::Conflict(_))));
        state.session.lock().unwrap().as_mut().unwrap().role = "owner".into();
        assert_eq!(read(), expected(450, 100, 1130, 380, 400));
        let second = uuid::Uuid::new_v4().to_string();
        assert_eq!(
            pay(100, &second).unwrap(),
            expected(350, 100, 1130, 380, 500)
        );
        state.session.lock().unwrap().as_mut().unwrap().role = "cashier".into();
        assert_eq!(pay(100, &second).unwrap(), expected(350, 0, 0, 0, 0));
        assert_eq!(read(), expected(350, 0, 0, 0, 0));
    }

    fn owner() -> User {
        User {
            id: 1,
            name: "O".into(),
            role: Role::Owner,
        }
    }

    /// Customer 1 (opening 100), customer 2. Bills are inserted with explicit
    /// local dates; returns and payments mirror what return_sale / record
    /// payment write.
    fn seeded() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at) VALUES ('O', 'owner', X'00', X'00', 6, 0, 0);
                 INSERT INTO customers (name, phone, opening_balance_paise, created_at, updated_at) VALUES ('X', '9876543210', 100, 0, 0);
                 INSERT INTO customers (name, phone, opening_balance_paise, created_at, updated_at) VALUES ('Y', '9876543211', 0, 0, 0);
                 INSERT INTO sales (no, customer_id, status, user_id, subtotal, total, paid_amount, date, created_at, updated_at) VALUES
                   ('INV-1', 1, 'held', 1, 1000, 1000, 0, '2026-03-10', 10, 10),
                   ('INV-2', 1, 'held', 1, 500, 500, 500, '2026-04-02', 20, 20),
                   ('QTN-1', 1, 'quotation', 1, 999, 999, 0, '2026-04-03', 25, 25),
                   ('FB-1', 1, 'fbill', 1, 999, 999, 0, '2026-04-03', 26, 26),
                   ('INV-9', 2, 'held', 1, 700, 700, 0, '2026-04-03', 27, 27);
                 INSERT INTO sale_items (sale_id, entered_qty, entered_unit_id, entered_unit_code, entered_unit_label,
                    basis_unit_id, basis_unit_code, basis_unit_label, basis_qty, piece_qty,
                    rate_milli_paise, rate_basis, rate_source, gross_paise, net_paise)
                   SELECT s.id, s.total / 10, u.id, u.code, u.label, u.id, u.code, u.label,
                          s.total / 10, s.total / 10, 10000, 'per_piece', 'custom', s.total, s.total
                   FROM sales s CROSS JOIN units u WHERE s.status = 'held' AND u.code = 'pc';
                 UPDATE sales SET status = 'final' WHERE status = 'held';
                 -- INV-1: 1000 on credit, then a 200 dues-only return.
                 INSERT INTO sale_returns (no, sale_id, refund_total_paise, date, created_at, created_by) VALUES ('RET-1', 1, 200, '2026-04-05', 30, 1);
                 INSERT INTO sale_return_payments (sale_return_id, mode, amount_paise, created_at, created_by) VALUES (1, 'balance', 200, 30, 1);
                 -- INV-2: 500 cash, then two partial returns (100 cash; 20 cash and 50 credit).
                 INSERT INTO sale_payments (sale_id, mode, amount_paise, created_at, created_by) VALUES (2, 'cash', 500, 20, 1);
                 INSERT INTO sale_returns (no, sale_id, refund_total_paise, date, created_at, created_by) VALUES
                   ('RET-2', 2, 100, '2026-04-06', 40, 1), ('RET-3', 2, 70, '2026-04-09', 50, 1);
                 INSERT INTO sale_return_payments (sale_return_id, mode, amount_paise, created_at, created_by) VALUES
                   (2, 'cash', 100, 40, 1), (3, 'cash', 20, 50, 1), (3, 'balance', 50, 50, 1);
                 UPDATE sales SET paid_amount = paid_amount - 120 WHERE id = 2;",
            )
            .unwrap();
        });
        record_customer_payment_impl(
            &db,
            &owner(),
            RecordCustomerPayment {
                customer_id: 1,
                amount: 300,
                mode: "upi".into(),
                date: "2026-04-08".into(),
                note: Some("part".into()),
                reference: Some(" UTR42 ".into()),
                sale_id: Some(1),
            },
        )
        .unwrap();
        db
    }

    #[test]
    fn ledger_shows_gross_bills_and_return_rows_and_closes_on_outstanding() {
        let db = seeded();
        let ledger = customer_ledger_impl(&db, 1, None, None).unwrap();
        let summary: Vec<(&str, Option<&str>, i64, i64, i64)> = ledger
            .rows
            .iter()
            .map(|r| {
                (
                    r.kind,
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
                ("sale", Some("INV-1"), 1000, 0, 1100),
                ("sale", Some("INV-2"), 500, 500, 1100),
                ("return", Some("RET-1"), 0, 200, 900),
                ("return", Some("RET-2"), 100, 100, 900),
                ("payment", None, 0, 300, 600),
                ("return", Some("RET-3"), 20, 70, 550),
            ]
        );
        assert_eq!(ledger.opening_balance_paise, 100);
        assert_eq!(ledger.closing_balance_paise, 550);
        assert_eq!(customer_outstanding_impl(&db, 1).unwrap().outstanding, 550);

        let inv2 = &ledger.rows[1];
        assert_eq!(inv2.mode.as_deref(), Some("cash"));
        let ret1 = &ledger.rows[2];
        assert_eq!(ret1.mode, None, "a dues-only return has no tender");
        assert_eq!(ret1.particulars.as_deref(), Some("against INV-1"));
        let pay = &ledger.rows[4];
        assert_eq!(pay.date, "2026-04-08");
        assert_eq!(
            pay.particulars.as_deref(),
            Some("against INV-1 · UTR42 · part")
        );
        assert_eq!(pay.recorded_by.as_deref(), Some("O"));
        assert_eq!(ret1.recorded_by, None);
        assert_eq!(ledger.rows[5].date, "2026-04-09");
    }

    #[test]
    fn ledger_period_brings_balance_forward_and_stops_at_to() {
        let db = seeded();
        let ledger = customer_ledger_impl(&db, 1, Some("2026-04-01"), Some("2026-04-05")).unwrap();
        // INV-1 (10 Mar) folds into b/f; RET-2 and the payment fall after `to`.
        assert_eq!(ledger.opening_balance_paise, 1100);
        let refs: Vec<_> = ledger.rows.iter().map(|r| r.ref_no.as_deref()).collect();
        assert_eq!(refs, vec![Some("INV-2"), Some("RET-1")]);
        assert_eq!(ledger.closing_balance_paise, 900);

        let empty = customer_ledger_impl(&db, 1, Some("2027-01-01"), Some("2027-12-31")).unwrap();
        assert!(empty.rows.is_empty());
        assert_eq!(empty.opening_balance_paise, 550);
        assert_eq!(empty.closing_balance_paise, 550);
    }

    #[test]
    fn outstanding_splits_counter_and_khata() {
        let db = seeded();
        let out = customer_outstanding_impl(&db, 1).unwrap();
        assert_eq!(out.opening_balance_paise, 100);
        assert_eq!(out.billed_total, 1130);
        assert_eq!(out.received_counter, 380);
        assert_eq!(out.received_khata, 300);
        assert_eq!(out.outstanding, 550);
    }

    #[test]
    fn refunded_bill_payment_is_capped_and_excess_settles_oldest_due() {
        let db = seeded();
        let sql = format!(
            "{}SELECT s.total, s.paid_amount, bp.net_total, bp.paid
             FROM sales s JOIN bill_paid bp ON bp.sale_id = s.id
             WHERE s.customer_id = 1 ORDER BY s.id",
            customers::bill_paid_cte()
        );
        let bills = || {
            db.with_raw(|c| {
                let mut stmt = c.prepare(&sql).unwrap();
                let rows = stmt
                    .query_map([], |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, i64>(2)?,
                            r.get::<_, i64>(3)?,
                        ))
                    })
                    .unwrap();
                rows.collect::<Result<Vec<_>, _>>().unwrap()
            })
        };

        // INV-2 overage covers 50 of the opening balance; INV-1 has only its linked payment.
        assert_eq!(bills(), vec![(1000, 0, 800, 300), (500, 380, 330, 330)]);
        let out = record_customer_payment_impl(
            &db,
            &owner(),
            RecordCustomerPayment {
                customer_id: 1,
                amount: 100,
                mode: "cash".into(),
                date: "2026-04-10".into(),
                note: None,
                reference: None,
                sale_id: None,
            },
        )
        .unwrap();
        // The unlinked 100 settles the remaining opening 50, then 50 on INV-1.
        let bills = bills();
        assert_eq!(bills, vec![(1000, 0, 800, 350), (500, 380, 330, 330)]);
        assert_eq!(out.outstanding, 450);
        assert_eq!(
            bills
                .iter()
                .map(|&(_, _, net, paid)| net - paid)
                .sum::<i64>(),
            customer_ledger_impl(&db, 1, None, None)
                .unwrap()
                .closing_balance_paise
        );
    }

    #[test]
    fn payment_against_a_bill_must_be_this_customers_final_bill() {
        let db = seeded();
        let pay = |sale_id| {
            record_customer_payment_impl(
                &db,
                &owner(),
                RecordCustomerPayment {
                    customer_id: 1,
                    amount: 50,
                    mode: "cash".into(),
                    date: today(),
                    note: None,
                    reference: None,
                    sale_id: Some(sale_id),
                },
            )
        };
        // 3 = quotation, 4 = FBill, 5 = customer 2's bill.
        for bad in [3, 4, 5, 999] {
            assert!(
                matches!(pay(bad), Err(AppError::Validation(_))),
                "sale {bad}"
            );
        }
        let before = now_epoch_ms();
        pay(2).unwrap();
        let at: i64 = db.with_raw(|c| {
            c.query_row(
                "SELECT created_at FROM customer_payments ORDER BY id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap()
        });
        assert!(at >= before, "a payment dated today keeps the real time");
    }

    #[test]
    fn payment_cannot_be_dated_in_the_future() {
        let db = seeded();
        let tomorrow = (chrono::Local::now() + chrono::Duration::days(1))
            .format("%Y-%m-%d")
            .to_string();
        let res = record_customer_payment_impl(
            &db,
            &owner(),
            RecordCustomerPayment {
                customer_id: 1,
                amount: 50,
                mode: "cash".into(),
                date: tomorrow,
                note: None,
                reference: None,
                sale_id: None,
            },
        );
        assert!(matches!(res, Err(AppError::Validation(_))));
    }
}
