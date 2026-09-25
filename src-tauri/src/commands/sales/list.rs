//! Paged lists, period summaries, payment stubs.
use chrono::NaiveDate;
use serde::Serialize;
use crate::commands::auth::AppState;
use crate::db::Db;
use crate::db::list::{paged_query, sanitize_dir, sanitize_sort, ListPage, ListQuery};
use crate::error::{AppError, AppResult};
use crate::security::ipc_auth;
use super::helpers::*;
use super::return_sale::{SaleReturn, SaleReturnHeader};

const SALES_SORT_WHITELIST: &[&str] =
    &["date", "no", "total", "subtotal", "paid_amount", "customer_name", "created_at"];

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_sales_paged(
    state: tauri::State<'_, AppState>,
    query: ListQuery,
) -> AppResult<ListPage<Sale>> {
    ipc_auth::authorize_err("cmd_list_sales_paged", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    list_sales_paged(db, &query)
}

pub(crate) fn list_sales_paged(db: &Db, query: &ListQuery) -> AppResult<ListPage<Sale>> {
    let limit = query.limit.unwrap_or(25).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).max(0);
    let sort_field =
        sanitize_sort(query.sort_field.as_deref(), SALES_SORT_WHITELIST, "date");
    let sort_dir = sanitize_dir(query.sort_dir.as_deref());

    db.with_raw(|c| {
        let mut wheres: Vec<String> = Vec::new();
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        if let Some(q) = query.search.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
            let like = format!("%{}%", q);
            wheres.push("(s.no LIKE ? OR c.name LIKE ? OR c.phone LIKE ?)".to_string());
            for _ in 0..3 {
                params.push(Box::new(like.clone()));
            }
        }
        if let Some(s) = query.filters.get("status").and_then(|v| v.as_str()) {
            wheres.push("s.status = ?".to_string());
            params.push(Box::new(s.to_string()));
        }
        // Money still owed on a bill; FBills and quotations are outside the ledger.
        if query.filters.get("unpaid").and_then(|v| v.as_bool()) == Some(true) {
            wheres.push("s.status = 'final' AND s.total > bp.paid".to_string());
        }
        if let Some(cid) = query.filters.get("customer_id").and_then(|v| v.as_i64()) {
            wheres.push("s.customer_id = ?".to_string());
            params.push(Box::new(cid));
        }
        if let Some(d) = query.filters.get("from_date").and_then(|v| v.as_str()) {
            if !d.is_empty() {
                wheres.push("s.date >= ?".to_string());
                params.push(Box::new(d.to_string()));
            }
        }
        if let Some(d) = query.filters.get("to_date").and_then(|v| v.as_str()) {
            if !d.is_empty() {
                let upper = NaiveDate::parse_from_str(d, "%Y-%m-%d")
                    .ok()
                    .and_then(|nd| nd.succ_opt())
                    .map(|nd| nd.format("%Y-%m-%d").to_string())
                    .unwrap_or_else(|| d.to_string());
                wheres.push("s.date < ?".to_string());
                params.push(Box::new(upper));
            }
        }

        let sort_col = match sort_field.as_str() {
            "customer_name" => "COALESCE(c.name, '')".to_string(),
            "paid_amount" => "effective_paid".to_string(),
            other => format!("s.{}", other),
        };
        let where_refs: Vec<&str> = wheres.iter().map(|s| s.as_str()).collect();
        let order_by = format!(" ORDER BY {} {} LIMIT ? OFFSET ?", sort_col, sort_dir);
        params.push(Box::new(limit));
        params.push(Box::new(offset));

        let base_select = sale_header_select();
        let count_select = select_sales("COUNT(*)");

        let (rows, total) = paged_query(
            c,
            &base_select,
            &count_select,
            &where_refs,
            &order_by,
            &params,
            row_to_sale_header,
        )?;

        Ok(ListPage {
            rows,
            total,
        })
    })
}

const SALE_RETURNS_SORT_WHITELIST: &[&str] =
    &["id", "no", "refund_total", "date", "created_at"];

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_sale_returns_paged(
    state: tauri::State<'_, AppState>,
    query: ListQuery,
) -> AppResult<ListPage<SaleReturn>> {
    ipc_auth::authorize_err("cmd_list_sale_returns_paged", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    list_sale_returns_paged(db, &query)
}

pub(crate) fn list_sale_returns_paged(db: &Db, query: &ListQuery) -> AppResult<ListPage<SaleReturn>> {
    let limit = query.limit.unwrap_or(25).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).max(0);
    let sort_field =
        sanitize_sort(query.sort_field.as_deref(), SALE_RETURNS_SORT_WHITELIST, "id");
    let sort_dir = sanitize_dir(query.sort_dir.as_deref());

    let sort_col = match sort_field.as_str() {
        "no" => "sr.no",
        "refund_total" => "sr.refund_total_paise",
        "date" => "COALESCE(sr.date, sr.created_at)",
        "created_at" => "sr.created_at",
        _ => "sr.id",
    };

    db.with_raw(|c| {
        let mut wheres: Vec<String> = Vec::new();
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        if let Some(cid) = query.filters.get("customer_id").and_then(|v| v.as_i64()) {
            wheres.push("s.customer_id = ?".to_string());
            params.push(Box::new(cid));
        }
        // One return always belongs to one bill (return_sale.rs rejects lines from another sale).
        if let Some(sid) = query.filters.get("sale_id").and_then(|v| v.as_i64()) {
            wheres.push("sr.sale_id = ?".to_string());
            params.push(Box::new(sid));
        }
        if let Some(d) = query.filters.get("from_date").and_then(|v| v.as_str()) {
            if !d.is_empty() {
                wheres.push("sr.created_at >= ?".to_string());
                params.push(Box::new(date_to_ms(d)));
            }
        }
        if let Some(d) = query.filters.get("to_date").and_then(|v| v.as_str()) {
            if !d.is_empty() {
                wheres.push("sr.created_at < ?".to_string());
                params.push(Box::new(date_to_ms(d) + 86_400_000));
            }
        }

        let where_refs: Vec<&str> = wheres.iter().map(|s| s.as_str()).collect();
        let order_by = format!(" ORDER BY {} {} LIMIT ? OFFSET ?", sort_col, sort_dir);
        params.push(Box::new(limit));
        params.push(Box::new(offset));

        let base_select =
            "SELECT sr.id, COALESCE(sr.no, ''), sr.sale_id, \
                    COALESCE(sr.date, CAST(sr.created_at AS TEXT)) AS date, sr.reason, \
                    sr.refund_total_paise, \
                    sr.created_at AS created_at, sr.created_by \
             FROM sale_returns sr \
             JOIN sales s ON s.id = sr.sale_id";
        let count_select =
            "SELECT COUNT(*) FROM sale_returns sr \
             JOIN sales s ON s.id = sr.sale_id";

        let (headers, total) = paged_query(
            c,
            base_select,
            count_select,
            &where_refs,
            &order_by,
            &params,
            |r| {
                Ok(SaleReturnHeader {
                    id: r.get(0)?,
                    no: r.get(1)?,
                    sale_id: r.get(2)?,
                    date: r.get(3)?,
                    reason: r.get(4)?,
                    refund_total: r.get(5)?,
                    created_at: r.get::<_, i64>(6)?,
                    created_by: r.get(7)?,
                })
            },
        )?;

        // The list view renders date / no / reason / refund_total only (see
        // ReturnListPage's column defs), but hydrating each row cost two extra
        // prepares + executions — 201 statements for a 100-row page. Return
        // bare headers, exactly like cmd_list_purchases_paged; the detail page
        // still calls cmd_get_sale_return for the lines.
        let rows: Vec<SaleReturn> = headers
            .into_iter()
            .map(|h| SaleReturn {
                id: h.id,
                no: h.no,
                sale_id: h.sale_id,
                date: h.date,
                reason: h.reason,
                refund_total: h.refund_total,
                payment_modes: Vec::new(),
                lines: Vec::new(),
                created_at: h.created_at,
                created_by: h.created_by,
            })
            .collect();
        Ok(ListPage { rows, total })
    })
}

#[derive(Debug, Serialize)]
pub struct SalesPeriodSummary {
    pub count: i64,
    pub total_paise: i64,
    pub avg_paise: i64,
    pub paid_paise: i64,
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_sales_period_summary(
    state: tauri::State<'_, AppState>,
    from_date: Option<String>,
    to_date: Option<String>,
    status: Option<String>,
) -> AppResult<SalesPeriodSummary> {
    ipc_auth::authorize_err("cmd_sales_period_summary", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    sales_period_summary(db, from_date, to_date, status)
}

pub(crate) fn sales_period_summary(
    db: &Db,
    from_date: Option<String>,
    to_date: Option<String>,
    status: Option<String>,
) -> AppResult<SalesPeriodSummary> {
    let status_filter = status.as_deref().unwrap_or("final");
    db.with_raw(|c| {
        let mut wheres: Vec<String> = vec!["status = ?".to_string()];
        let mut params: Vec<Box<dyn rusqlite::ToSql>> =
            vec![Box::new(status_filter.to_string())];
        if let Some(d) = from_date.as_deref() {
            if !d.is_empty() {
                wheres.push("date >= ?".to_string());
                params.push(Box::new(d.to_string()));
            }
        }
        if let Some(d) = to_date.as_deref() {
            if !d.is_empty() {
                wheres.push("date <= ?".to_string());
                params.push(Box::new(d.to_string()));
            }
        }
        let where_suffix = format!(" WHERE {}", wheres.join(" AND "));
        // Paid is each bill's effective paid, so collected + credit match the list's columns.
        let sql = select_sales(
            "COUNT(*), COALESCE(SUM(s.total), 0), CAST(COALESCE(AVG(s.total), 0) AS INTEGER), \
             COALESCE(SUM(COALESCE(bp.paid, s.paid_amount)), 0)",
        ) + &where_suffix;
        let arg_refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|b| b.as_ref()).collect();
        let (count, total, avg, paid): (i64, i64, i64, i64) =
            c.query_row(&sql, arg_refs.as_slice(), |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?;
        Ok(SalesPeriodSummary {
            count,
            total_paise: total,
            avg_paise: avg,
            paid_paise: paid,
        })
    })
}

#[derive(Debug, Serialize)]
pub struct SaleReturnsPeriodSummary {
    pub count: i64,
    pub total_refund_paise: i64,
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_sale_returns_period_summary(
    state: tauri::State<'_, AppState>,
    from_date: Option<String>,
    to_date: Option<String>,
) -> AppResult<SaleReturnsPeriodSummary> {
    ipc_auth::authorize_err("cmd_sale_returns_period_summary", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    db.with_raw(|c| {
        let mut wheres: Vec<String> = Vec::new();
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if let Some(d) = from_date.as_deref() {
            if !d.is_empty() {
                wheres.push("created_at >= ?".to_string());
                params.push(Box::new(date_to_ms(d)));
            }
        }
        if let Some(d) = to_date.as_deref() {
            if !d.is_empty() {
                wheres.push("created_at < ?".to_string());
                params.push(Box::new(date_to_ms(d) + 86_400_000));
            }
        }
        let where_suffix = if wheres.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", wheres.join(" AND "))
        };
        let sql = format!(
            "SELECT COUNT(*), COALESCE(SUM(refund_total_paise), 0) FROM sale_returns{}",
            where_suffix
        );
        let arg_refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|b| b.as_ref()).collect();
        let (count, total_refund): (i64, i64) =
            c.query_row(&sql, arg_refs.as_slice(), |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        Ok(SaleReturnsPeriodSummary {
            count,
            total_refund_paise: total_refund,
        })
    })
}

/// A khata payment recorded against a bill. Counter tenders taken at billing
/// time are on the sale itself (`payment_modes`), not here.
#[derive(Debug, Serialize)]
pub struct SalePayment {
    pub id: i64,
    pub mode: String,
    pub amount_paise: i64,
    pub reference: Option<String>,
    pub note: Option<String>,
    pub created_at: i64,
    pub created_by_name: Option<String>,
}

pub(crate) fn list_sale_payments(db: &Db, sale_id: i64) -> AppResult<Vec<SalePayment>> {
    db.with_raw(|c| {
        let mut stmt = c.prepare(
            "SELECT p.id, p.mode, p.amount_paise, p.reference, p.note, p.created_at, u.name
             FROM customer_payments p LEFT JOIN users u ON u.id = p.created_by
             WHERE p.sale_id = ?1 ORDER BY p.created_at, p.id",
        )?;
        let rows = stmt.query_map([sale_id], |r| {
            Ok(SalePayment {
                id: r.get(0)?,
                mode: r.get(1)?,
                amount_paise: r.get(2)?,
                reference: r.get(3)?,
                note: r.get(4)?,
                created_at: r.get(5)?,
                created_by_name: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_sale_payments(
    state: tauri::State<'_, AppState>,
    sale_id: i64,
) -> AppResult<Vec<SalePayment>> {
    ipc_auth::authorize_err("cmd_list_sale_payments", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    list_sale_payments(db, sale_id)
}

// audit M56: `cmd_void_sale` was a registered, owner-gated IPC command whose
// body always returned `AppError::Internal("not implemented")`. A command the
// UI can offer and the backend always refuses is worse than no command, so it
// was removed outright — body, `commands.toml` ACL row and the `lib.rs`
// `invoke_handler!` registration. The real reversal path is
// `sales::create_sale_return` (linked, idempotent on quantity, owner PIN
// enforced by the command body); formula lines stay non-returnable by ADR-013.

#[cfg(test)]
mod tests {
    use super::*;

    fn seeded() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at) VALUES ('O', 'owner', X'00', X'00', 6, 0, 0);
                 INSERT INTO customers (name, phone, created_at, updated_at) VALUES ('Sharma Hardware', '9876500001', 0, 0);
                 INSERT INTO customers (name, phone, created_at, updated_at) VALUES ('Rakesh Painter', '9123400002', 0, 0);
                 INSERT INTO sales (no, customer_id, status, user_id, subtotal, total, paid_amount) VALUES ('INV-1', 1, 'final', 1, 1000, 1000, 400);
                 INSERT INTO sales (no, customer_id, status, user_id, subtotal, total, paid_amount) VALUES ('INV-2', NULL, 'final', 1, 500, 500, 500);
                 INSERT INTO sales (no, customer_id, status, user_id, subtotal, total, paid_amount) VALUES ('QTN-1', 2, 'quotation', 1, 900, 900, 0);
                 INSERT INTO sales (no, customer_id, status, user_id, subtotal, total, paid_amount) VALUES ('INV-3', 2, 'final', 1, 700, 700, 700);",
            )
            .unwrap();
        });
        db
    }

    fn nos(page: &ListPage<Sale>) -> Vec<&str> {
        let mut v: Vec<&str> = page.rows.iter().map(|s| s.no.as_str()).collect();
        v.sort_unstable();
        v
    }

    fn search(q: &str) -> ListQuery {
        ListQuery { search: Some(q.into()), ..Default::default() }
    }

    #[test]
    fn search_matches_bill_no_customer_name_and_phone() {
        let db = seeded();
        let by_name = list_sales_paged(&db, &search("sharma")).unwrap();
        assert_eq!((nos(&by_name), by_name.total), (vec!["INV-1"], 1));
        let by_phone = list_sales_paged(&db, &search("91234")).unwrap();
        assert_eq!((nos(&by_phone), by_phone.total), (vec!["INV-3", "QTN-1"], 2));
        let by_no = list_sales_paged(&db, &search(" inv-2 ")).unwrap();
        assert_eq!((nos(&by_no), by_no.total), (vec!["INV-2"], 1));
    }

    #[test]
    fn unpaid_keeps_only_final_bills_with_a_balance() {
        let db = seeded();
        let mut query = ListQuery::default();
        query.filters.insert("unpaid".into(), serde_json::Value::Bool(true));
        let page = list_sales_paged(&db, &query).unwrap();
        assert_eq!((nos(&page), page.total), (vec!["INV-1"], 1));
    }

    #[test]
    fn account_credit_settles_the_opening_balance_then_the_oldest_bills() {
        let db = Db::open_in_memory().unwrap();
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at) VALUES ('O', 'owner', X'00', X'00', 6, 0, 0);
                 INSERT INTO customers (name, phone, opening_balance_paise, created_at, updated_at) VALUES ('Sharma Hardware', '9876500001', 1000, 0, 0);
                 INSERT INTO customers (name, phone, opening_balance_paise, created_at, updated_at) VALUES ('Rakesh Painter', '9123400002', 1000, 0, 0);
                 INSERT INTO sales (no, customer_id, status, user_id, subtotal, total, paid_amount, date) VALUES
                   ('INV-A', 1, 'final', 1, 2000, 2000, 500, '2026-01-01'),
                   ('INV-B', 1, 'final', 1, 3000, 3000, 0, '2026-02-01'),
                   ('INV-C', 1, 'final', 1, 800, 500, 800, '2026-02-15'), -- paid 800, then 300 returned to the account
                   ('INV-D', 1, 'final', 1, 1500, 1500, 0, '2026-03-01'),
                   ('QTN-1', 1, 'quotation', 1, 900, 900, 0, '2026-03-02'),
                   ('INV-W', NULL, 'final', 1, 700, 700, 700, '2025-12-01'),
                   ('INV-R', 2, 'final', 1, 500, 500, 0, '2026-01-10');
                 INSERT INTO customer_payments (customer_id, sale_id, mode, amount_paise, created_at) VALUES
                   (1, 2, 'upi', 1000, 0), (1, NULL, 'cash', 2500, 0), (2, NULL, 'cash', 400, 0);",
            )
            .unwrap();
        });
        let page = list_sales_paged(&db, &ListQuery::default()).unwrap();
        let sale = |no: &str| page.rows.iter().find(|s| s.no == no).unwrap();
        let balance = |no: &str| sale(no).total - sale(no).effective_paid;

        // Sharma's credit of 2800 (2500 on account + 300 returned) clears the opening
        // 1000, then INV-A's 1500, then 300 of INV-B on top of its own 1000 payment.
        // INV-C counts as paid in full, not 800: its extra 300 is that credit.
        let paid = ["INV-A", "INV-B", "INV-C", "INV-D", "QTN-1", "INV-W", "INV-R"].map(|no| sale(no).effective_paid);
        assert_eq!(paid, [2000, 1300, 500, 0, 0, 700, 0]);

        // Σ bill balances + unpaid opening = the customer's outstanding.
        let outstanding = |id: i64| -> i64 {
            db.with_raw(|c| {
                c.query_row(&format!("SELECT {} FROM customers c WHERE c.id = ?1", crate::commands::customers::OUTSTANDING_SQL), [id], |r| r.get(0))
                    .unwrap()
            })
        };
        let sharma = ["INV-A", "INV-B", "INV-C", "INV-D"].map(balance).iter().sum::<i64>();
        assert_eq!(outstanding(1), sharma);
        // Rakesh's 400 only reaches his 1000 opening, so 600 of it stays unpaid.
        assert_eq!(outstanding(2), 600 + balance("INV-R"));

        assert_eq!(crate::commands::sales::get(&db, 2).unwrap().unwrap().effective_paid, 1300);
        let mut query = ListQuery::default();
        query.filters.insert("unpaid".into(), serde_json::Value::Bool(true));
        let unpaid = list_sales_paged(&db, &query).unwrap();
        assert_eq!((nos(&unpaid), unpaid.total), (vec!["INV-B", "INV-D", "INV-R"], 3));

        // Sorting by paid and the period summary use the same effective paid.
        let by_paid = ListQuery { sort_field: Some("paid_amount".into()), sort_dir: Some("desc".into()), ..Default::default() };
        assert_eq!(list_sales_paged(&db, &by_paid).unwrap().rows[0].no, "INV-A");
        let summary = sales_period_summary(&db, None, None, None).unwrap();
        assert_eq!((summary.count, summary.paid_paise), (6, 2000 + 1300 + 500 + 700));
    }

    #[test]
    fn returns_filter_by_sale_id() {
        let db = seeded();
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT INTO sale_returns (sale_id, refund_total_paise, no, date, created_at, created_by) VALUES (1, 100, 'RET-1', '2026-09-24', 0, 1);
                 INSERT INTO sale_returns (sale_id, refund_total_paise, no, date, created_at, created_by) VALUES (4, 200, 'RET-2', '2026-09-24', 0, 1);
                 INSERT INTO sale_returns (sale_id, refund_total_paise, no, date, created_at, created_by) VALUES (1, 50, 'RET-3', '2026-09-25', 0, 1);",
            )
            .unwrap();
        });
        let mut query = ListQuery::default();
        query.filters.insert("sale_id".into(), serde_json::Value::from(1));
        let page = list_sale_returns_paged(&db, &query).unwrap();
        let mut nos: Vec<&str> = page.rows.iter().map(|r| r.no.as_str()).collect();
        nos.sort_unstable();
        assert_eq!((nos, page.total), (vec!["RET-1", "RET-3"], 2));
    }

    #[test]
    fn sale_payments_lists_khata_payments_against_that_bill() {
        let db = seeded();
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT INTO customer_payments (customer_id, sale_id, mode, amount_paise, reference, created_at, created_by) VALUES (1, 1, 'upi', 300, 'UTR1', 5, 1);
                 INSERT INTO customer_payments (customer_id, sale_id, mode, amount_paise, created_at, created_by) VALUES (1, NULL, 'cash', 100, 6, 1);
                 INSERT INTO customer_payments (customer_id, sale_id, mode, amount_paise, created_at, created_by) VALUES (1, 1, 'cash', 200, 7, 1);",
            )
            .unwrap();
        });
        let got: Vec<(String, i64, Option<String>)> = list_sale_payments(&db, 1)
            .unwrap()
            .into_iter()
            .map(|p| (p.mode, p.amount_paise, p.created_by_name))
            .collect();
        let by = Some("O".to_string());
        assert_eq!(got, vec![("upi".to_string(), 300, by.clone()), ("cash".to_string(), 200, by)]);
        assert!(list_sale_payments(&db, 3).unwrap().is_empty());
    }
}
