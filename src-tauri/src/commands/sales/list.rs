//! Paged lists, period summaries, payment stubs.
use super::helpers::*;
use super::return_sale::{load_payment_modes, return_header, SaleReturn, RETURN_SELECT};
use crate::commands::auth::AppState;
use crate::db::list::{paged_query, sanitize_dir, sanitize_sort, ListPage, ListQuery};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::session::require_auth;
use chrono::NaiveDate;
use serde::Serialize;

const SALES_SORT_WHITELIST: &[&str] = &[
    "date",
    "no",
    "total",
    "subtotal",
    "paid_amount",
    "customer_name",
    "created_at",
];

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_sales_paged(
    state: tauri::State<'_, AppState>,
    query: ListQuery,
) -> AppResult<ListPage<Sale>> {
    let user = require_auth("cmd_list_sales_paged", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let day = (!user.is_owner()).then(today);
    list_sales_paged(db, &query, day.as_deref())
}

fn list_sales_paged(
    db: &Db,
    query: &ListQuery,
    allowed_day: Option<&str>,
) -> AppResult<ListPage<Sale>> {
    let limit = query.limit.unwrap_or(25).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).max(0);
    let sort_field = sanitize_sort(query.sort_field.as_deref(), SALES_SORT_WHITELIST, "date");
    let sort_dir = sanitize_dir(query.sort_dir.as_deref());

    db.with_raw(|c| {
        let mut wheres: Vec<String> = vec![
            "(s.status<>'held' OR EXISTS(SELECT 1 FROM sale_items li WHERE li.sale_id=s.id AND li.line_order>=0))".into()
        ];
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        if let Some(day) = allowed_day {
            wheres.push("s.date = ?".to_string());
            params.push(Box::new(day.to_string()));
        }
        if let Some(q) = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty())
        {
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
            wheres.push("s.status = 'final' AND bp.net_total > bp.paid".to_string());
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

        let (mut rows, total) = paged_query(
            c,
            &base_select,
            &count_select,
            &where_refs,
            &order_by,
            &params,
            row_to_sale_header,
        )?;

        if allowed_day.is_some() {
            for sale in &mut rows {
                sale.converted_from_id = None;
            }
        }
        Ok(ListPage { rows, total })
    })
}

const SALE_RETURNS_SORT_WHITELIST: &[&str] = &["id", "no", "refund_total", "created_at"];

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_sale_returns_paged(
    state: tauri::State<'_, AppState>,
    query: ListQuery,
) -> AppResult<ListPage<SaleReturn>> {
    let user = require_auth("cmd_list_sale_returns_paged", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let day = (!user.is_owner()).then(today);
    list_sale_returns_paged(db, &query, day.as_deref())
}

fn list_sale_returns_paged(
    db: &Db,
    query: &ListQuery,
    allowed_day: Option<&str>,
) -> AppResult<ListPage<SaleReturn>> {
    let limit = query.limit.unwrap_or(25).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).max(0);
    let sort_field = sanitize_sort(
        query.sort_field.as_deref(),
        SALE_RETURNS_SORT_WHITELIST,
        "id",
    );
    let sort_dir = sanitize_dir(query.sort_dir.as_deref());

    let sort_col = match sort_field.as_str() {
        "no" => "sr.no",
        "refund_total" => "sr.refund_total_paise",
        "created_at" => "sr.created_at",
        _ => "sr.id",
    };

    db.with_raw(|c| {
        let mut wheres: Vec<String> = Vec::new();
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        if let Some(day) = allowed_day {
            wheres.push("sr.date = ?".to_string());
            params.push(Box::new(day.to_string()));
        }
        if let Some(cid) = query.filters.get("customer_id").and_then(|v| v.as_i64()) {
            wheres.push("s.customer_id = ?".to_string());
            params.push(Box::new(cid));
        }
        // One return always belongs to one bill (return_sale.rs rejects lines from another sale).
        if let Some(sid) = query.filters.get("sale_id").and_then(|v| v.as_i64()) {
            wheres.push("sr.sale_id = ?".to_string());
            params.push(Box::new(sid));
        }
        // Filter on the logical day, the same one day close counts a return under.
        if let Some(d) = query.filters.get("from_date").and_then(|v| v.as_str()) {
            if !d.is_empty() {
                wheres.push("sr.date >= ?".to_string());
                params.push(Box::new(d.to_string()));
            }
        }
        if let Some(d) = query.filters.get("to_date").and_then(|v| v.as_str()) {
            if !d.is_empty() {
                wheres.push("sr.date <= ?".to_string());
                params.push(Box::new(d.to_string()));
            }
        }
        if let Some(q) = query.search.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
            wheres.push(
                "(sr.no LIKE ? OR s.no LIKE ? OR c.name LIKE ? OR c.phone LIKE ? OR sr.reason LIKE ?)"
                    .to_string(),
            );
            let like = format!("%{q}%");
            for _ in 0..5 {
                params.push(Box::new(like.clone()));
            }
        }

        let where_refs: Vec<&str> = wheres.iter().map(|s| s.as_str()).collect();
        let order_by = format!(" ORDER BY {} {} LIMIT ? OFFSET ?", sort_col, sort_dir);
        params.push(Box::new(limit));
        params.push(Box::new(offset));

        let count_select = "SELECT COUNT(*) FROM sale_returns sr \
             JOIN sales s ON s.id = sr.sale_id \
             LEFT JOIN customers c ON c.id = s.customer_id";

        let (mut rows, total) =
            paged_query(c, RETURN_SELECT, count_select, &where_refs, &order_by, &params, return_header)?;
        // Tenders only; the detail page loads the lines.
        load_payment_modes(c, &mut rows)?;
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
    let user = require_auth("cmd_sales_period_summary", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let day = (!user.is_owner()).then(today);
    sales_period_summary(db, from_date, to_date, status, day.as_deref())
}

fn sales_period_summary(
    db: &Db,
    from_date: Option<String>,
    to_date: Option<String>,
    status: Option<String>,
    allowed_day: Option<&str>,
) -> AppResult<SalesPeriodSummary> {
    let status_filter = status.as_deref().unwrap_or("final");
    db.with_raw(|c| {
        let mut wheres: Vec<String> = vec!["status = ?".to_string()];
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(status_filter.to_string())];
        if let Some(day) = allowed_day {
            wheres.push("s.date = ?".to_string());
            params.push(Box::new(day.to_string()));
        }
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
            "COUNT(*), COALESCE(SUM(COALESCE(bp.net_total,s.total)), 0), CAST(COALESCE(AVG(COALESCE(bp.net_total,s.total)), 0) AS INTEGER), \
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
    let user = require_auth("cmd_sale_returns_period_summary", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let day = (!user.is_owner()).then(today);
    sale_returns_period_summary(db, from_date.as_deref(), to_date.as_deref(), day.as_deref())
}

/// Count and refund total of returns whose logical day falls in the period.
fn sale_returns_period_summary(
    db: &Db,
    from_date: Option<&str>,
    to_date: Option<&str>,
    allowed_day: Option<&str>,
) -> AppResult<SaleReturnsPeriodSummary> {
    let from = from_date.filter(|d| !d.is_empty());
    let to = to_date.filter(|d| !d.is_empty());
    db.with_raw(|c| {
        let (count, total_refund_paise) = c.query_row(
            "SELECT COUNT(*), COALESCE(SUM(refund_total_paise), 0) FROM sale_returns
             WHERE (?1 IS NULL OR date >= ?1) AND (?2 IS NULL OR date <= ?2)
               AND (?3 IS NULL OR date = ?3)",
            rusqlite::params![from, to, allowed_day],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(SaleReturnsPeriodSummary {
            count,
            total_refund_paise,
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

fn list_sale_payments(
    db: &Db,
    sale_id: i64,
    allowed_day: Option<&str>,
) -> AppResult<Vec<SalePayment>> {
    db.with_raw(|c| {
        let mut stmt = c.prepare(
            "SELECT p.id, p.mode, p.amount_paise, p.reference, p.note, p.created_at, u.name
             FROM customer_payments p LEFT JOIN users u ON u.id = p.created_by
             WHERE p.sale_id = ?1 AND (?2 IS NULL OR (
                 EXISTS (SELECT 1 FROM sales WHERE id = p.sale_id AND date = ?2)
                 AND date(p.created_at / 1000, 'unixepoch', 'localtime') = ?2
             ))
             ORDER BY p.created_at, p.id",
        )?;
        let rows = stmt.query_map(rusqlite::params![sale_id, allowed_day], |r| {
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
    let user = require_auth("cmd_list_sale_payments", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let day = (!user.is_owner()).then(today);
    list_sale_payments(db, sale_id, day.as_deref())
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
    use crate::commands::reports;
    use crate::commands::sales::final_sale;
    use crate::commands::sales::test_fixtures::{fixture_line, seal_fixture};
    use crate::commands::sales::{edit, fbill, quotation};
    use serde_json::{json, Value};
    use tauri::Manager;

    fn seeded() -> Db {
        seeded_with(|_| {})
    }

    fn seeded_with(setup: impl FnOnce(&rusqlite::Connection)) -> Db {
        let db = Db::open_in_memory().unwrap();
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at) VALUES ('O', 'owner', X'00', X'00', 6, 0, 0);
                 INSERT INTO customers (name, phone, created_at, updated_at) VALUES ('Sharma Hardware', '9876500001', 0, 0);
                 INSERT INTO customers (name, phone, created_at, updated_at) VALUES ('Rakesh Painter', '9123400002', 0, 0);
                 INSERT INTO sales (no, customer_id, status, user_id, subtotal, total, paid_amount) VALUES ('INV-1', 1, 'held', 1, 1000, 1000, 400);
                 INSERT INTO sales (no, customer_id, status, user_id, subtotal, total, paid_amount) VALUES ('INV-2', NULL, 'held', 1, 500, 500, 500);
                 INSERT INTO sales (no, customer_id, status, user_id, subtotal, total, paid_amount) VALUES ('QTN-1', 2, 'quotation', 1, 900, 900, 0);
                 INSERT INTO sales (no, customer_id, status, user_id, subtotal, total, paid_amount) VALUES ('INV-3', 2, 'held', 1, 700, 700, 700);",
            )
            .unwrap();
            setup(c);
            for id in [1,2,4] { seal_fixture(c,id).unwrap(); }
            fixture_line(c,3).unwrap();
        });
        db
    }

    fn nos(page: &ListPage<Sale>) -> Vec<&str> {
        let mut v: Vec<&str> = page.rows.iter().map(|s| s.no.as_str()).collect();
        v.sort_unstable();
        v
    }

    fn search(q: &str) -> ListQuery {
        ListQuery {
            search: Some(q.into()),
            ..Default::default()
        }
    }

    #[test]
    fn cashier_sale_mutations_do_not_copy_or_edit_historical_sources() {
        let db = seeded_with(|c| {
            c.execute_batch(
                "INSERT INTO locations (name, is_active, created_at, updated_at) VALUES ('Shop', 1, 0, 0);
                 UPDATE sales SET date = '2000-01-01';
                 INSERT INTO sales (no, status, user_id, date) VALUES ('FB-OLD', 'fbill', 1, '2000-01-01');",
            )
            .unwrap();
            c.execute(
                "INSERT INTO sales (no,status,user_id,date,subtotal,total) VALUES
                    ('QTN-TODAY','quotation',1,?1,100,100),('FB-TODAY','fbill',1,?1,100,100)",
                [today()],
            )
            .unwrap();
            fixture_line(c, 6).unwrap();
            fixture_line(c, 7).unwrap();
        });
        let state = AppState::default();
        *state.db.lock().unwrap() = Some(db);
        *state.session.lock().unwrap() = Some(crate::commands::auth::User {
            id: 1,
            name: "Test cashier".into(),
            role: "cashier".into(),
            is_active: true,
        });
        let app = tauri::test::mock_builder()
            .manage(state)
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let state = app.state::<AppState>();
        let request_id = || uuid::Uuid::new_v4().to_string();
        let fbill = |id| fbill::cmd_convert_to_fbill(state.clone(), id, request_id());
        let quote = |id| {
            quotation::cmd_convert_quotation(
                state.clone(),
                ConvertQuotation {
                    quotation_id: id,
                    paid_amount: if id == 6 { 100 } else { 0 },
                    payment_modes: if id == 6 {
                        vec![PaymentSplit {
                            mode: "cash".into(),
                            amount: 100,
                        }]
                    } else {
                        vec![]
                    },
                    acknowledge_flag: false,
                },
                request_id(),
            )
        };
        let edit = |id| {
            edit::cmd_edit_sale(
                state.clone(),
                edit::EditFbillPayload {
                    sale_id: id,
                    lines: vec![CartLine {
                        kind: "item".into(),
                        item_id: None,
                        formula_id: None,
                        display_name: Some("Custom".into()),
                        qty: 1.0,
                        price: 100,
                        unit_type: "pc".into(),
                        line_discount: 0,
                        shade_note: None,
                        rate_milli_paise: Some(100_000),
                        rate_basis: Some("per_piece".into()),
                        explicit_rate: true,
                        ..CartLine::default()
                    }],
                    bill_discount: 0,
                    customer_id: None,
                    paid_amount: 100,
                    payment_modes: vec![PaymentSplit {
                        mode: "cash".into(),
                        amount: 100,
                    }],
                },
                request_id(),
            )
        };
        for (result, message) in [
            (fbill(1), "internal: Could not save or load sale"),
            (quote(3), "validation: quotation not found: 3"),
            (edit(5), "validation: Bill not found"),
        ] {
            assert_eq!(result.unwrap_err().to_string(), message);
        }
        let count: i64 = state.db.lock().unwrap().as_ref().unwrap().with_raw(|c| {
            c.query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))
                .unwrap()
        });
        assert_eq!(count, 7);
        assert!(fbill(7).is_ok());
        assert!(quote(6).is_ok());
        assert_eq!(edit(7).unwrap(), 7);
        state.session.lock().unwrap().as_mut().unwrap().role = "owner".into();
        assert!(fbill(1).is_ok());
        assert!(quote(3).is_ok());
        assert_eq!(edit(5).unwrap(), 5);
    }

    #[test]
    fn cashier_transaction_ipc_only_reads_today() {
        let state = AppState::default();
        let today = today();
        let date = NaiveDate::parse_from_str(&today, "%Y-%m-%d").unwrap();
        let yesterday = date.pred_opt().unwrap().to_string();
        let tomorrow = date.succ_opt().unwrap().to_string();
        let db = seeded_with(|c| {
            for (no, day) in [
                ("INV-1", &yesterday),
                ("INV-2", &today),
                ("INV-3", &tomorrow),
                ("QTN-1", &yesterday),
            ] {
                c.execute(
                    "UPDATE sales SET date = ?1 WHERE no = ?2",
                    rusqlite::params![day, no],
                )
                .unwrap();
            }
            c.execute(
                "INSERT INTO sale_returns (sale_id, refund_total_paise, no, date, created_at, created_by)
                 VALUES (1, 80, 'RET-1', ?1, 0, 1), (1, 50, 'RET-2', ?2, 0, 1)",
                rusqlite::params![yesterday, today],
            )
            .unwrap();
            c.execute(
                "UPDATE sales SET customer_id = 1, converted_from_id = 3 WHERE id = 2",
                [],
            )
            .unwrap();
            c.execute(
                "INSERT INTO customer_payments (customer_id, sale_id, mode, amount_paise, created_at)
                 VALUES (1, 1, 'cash', 100, ?1), (1, 2, 'cash', 200, 0), (1, 2, 'cash', 300, ?1)",
                [now_epoch_ms()],
            )
            .unwrap();
        });
        *state.db.lock().unwrap() = Some(db);
        *state.session.lock().unwrap() = Some(crate::commands::auth::User {
            id: 1,
            name: "Test cashier".into(),
            role: "cashier".into(),
            is_active: true,
        });
        let app = tauri::test::mock_builder()
            .manage(state)
            .invoke_handler(tauri::generate_handler![
                cmd_list_sales_paged,
                cmd_sales_period_summary,
                cmd_list_sale_returns_paged,
                cmd_sale_returns_period_summary,
                cmd_list_sale_payments,
                final_sale::cmd_get_sale,
                final_sale::cmd_get_sale_by_invoice_number,
                reports::cmd_daily_sales,
                reports::cmd_sales_breakdown,
                reports::cmd_outstanding_report,
            ])
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let invoke = |cmd: &str, args| {
            tauri::test::get_ipc_response(
                &webview,
                tauri::webview::InvokeRequest {
                    cmd: cmd.into(),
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
            .map(|body| body.deserialize::<Value>().unwrap())
        };
        let read = |cmd, args| invoke(cmd, args).unwrap();
        let list = |query| read("cmd_list_sales_paged", json!({ "query": query }));

        let broad = json!({ "from_date": yesterday, "to_date": tomorrow });
        let old = json!({ "from_date": yesterday, "to_date": yesterday });
        for query in [
            json!({}),
            json!({ "filters": broad }),
            json!({ "filters": { "from_date": null, "to_date": 0 } }),
        ] {
            let page = list(query);
            assert_eq!(page["total"], 1);
            assert_eq!(page["rows"][0]["no"], "INV-2");
        }
        let history = json!({
            "search": "INV-1",
            "filters": old
        });
        assert_eq!(list(json!({ "search": "INV-1" }))["total"], 0);
        assert_eq!(list(history.clone())["total"], 0);
        let sale = |id| read("cmd_get_sale", json!({ "id": id }));
        let invoice = |no| read("cmd_get_sale_by_invoice_number", json!({ "no": no }));
        assert_eq!(sale(1), Value::Null);
        assert_eq!(sale(4), Value::Null);
        assert_eq!(invoice("INV-1"), Value::Null);
        for result in [sale(2), invoice("INV-2")] {
            assert_eq!(result["no"], "INV-2");
            assert_eq!(result["converted_from_id"], Value::Null);
        }
        let sales = |args| read("cmd_sales_period_summary", args);
        assert_eq!(sales(json!({}))["total_paise"], 500);
        assert_eq!(sales(broad.clone())["count"], 1);
        assert_eq!(sales(old.clone())["count"], 0);
        let returns = |query| read("cmd_list_sale_returns_paged", json!({ "query": query }));
        let page = returns(json!({ "filters": broad }));
        assert_eq!(page["total"], 1);
        assert_eq!(page["rows"][0]["no"], "RET-2");
        assert_eq!(returns(json!({ "filters": old }))["total"], 0);
        let refunds = |args| read("cmd_sale_returns_period_summary", args);
        assert_eq!(refunds(broad.clone())["total_refund_paise"], 50);
        assert_eq!(refunds(old.clone())["count"], 0);
        let payments = |id| read("cmd_list_sale_payments", json!({ "sale_id": id }));
        assert_eq!(payments(1), json!([]));
        let today_payments = payments(2);
        assert_eq!(today_payments.as_array().unwrap().len(), 1);
        assert_eq!(today_payments[0]["amount_paise"], 300);

        assert!(read("cmd_daily_sales", broad.clone())["bill_count"].is_number());
        assert!(read("cmd_sales_breakdown", broad.clone())
            .get("margin")
            .is_none());
        let error = invoke("cmd_outstanding_report", json!({})).unwrap_err();
        assert_eq!(error["code"], "unauthorized");

        let state = app.state::<AppState>();
        state.session.lock().unwrap().as_mut().unwrap().role = "owner".into();
        let page = list(history);
        assert_eq!(page["total"], 1);
        assert_eq!(page["rows"][0]["no"], "INV-1");
        assert_eq!(sale(1)["no"], "INV-1");
        assert_eq!(invoice("INV-1")["id"], 1);
        assert_eq!(sale(2)["converted_from_no"], "QTN-1");
        assert_eq!(invoice("INV-2")["converted_from_id"], 3);
        assert_eq!(sales(broad)["count"], 3);
        assert_eq!(returns(json!({ "filters": old }))["rows"][0]["no"], "RET-1");
        assert_eq!(refunds(old.clone())["total_refund_paise"], 80);
        assert_eq!(payments(1)[0]["amount_paise"], 100);
        assert_eq!(payments(2).as_array().unwrap().len(), 2);
        assert_eq!(read("cmd_daily_sales", old)["bill_count"], 1);
    }

    #[test]
    fn search_matches_bill_no_customer_name_and_phone() {
        let db = seeded();
        let by_name = list_sales_paged(&db, &search("sharma"), None).unwrap();
        assert_eq!((nos(&by_name), by_name.total), (vec!["INV-1"], 1));
        let by_phone = list_sales_paged(&db, &search("91234"), None).unwrap();
        assert_eq!(
            (nos(&by_phone), by_phone.total),
            (vec!["INV-3", "QTN-1"], 2)
        );
        let by_no = list_sales_paged(&db, &search(" inv-2 "), None).unwrap();
        assert_eq!((nos(&by_no), by_no.total), (vec!["INV-2"], 1));
    }

    #[test]
    fn unpaid_keeps_only_final_bills_with_a_balance() {
        let db = seeded();
        let mut query = ListQuery::default();
        query
            .filters
            .insert("unpaid".into(), serde_json::Value::Bool(true));
        let page = list_sales_paged(&db, &query, None).unwrap();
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
                   ('INV-A', 1, 'held', 1, 2000, 2000, 500, '2026-01-01'),
                   ('INV-B', 1, 'held', 1, 3000, 3000, 0, '2026-02-01'),
                   ('INV-C', 1, 'held', 1, 800, 800, 800, '2026-02-15'), -- paid 800, then 300 returned to the account
                   ('INV-D', 1, 'held', 1, 1500, 1500, 0, '2026-03-01'),
                   ('QTN-1', 1, 'quotation', 1, 900, 900, 0, '2026-03-02'),
                   ('INV-W', NULL, 'held', 1, 700, 700, 700, '2025-12-01'),
                   ('INV-R', 2, 'held', 1, 500, 500, 0, '2026-01-10');
                 INSERT INTO customer_payments (customer_id, sale_id, mode, amount_paise, created_at) VALUES
                   (1, 2, 'upi', 1000, 0), (1, NULL, 'cash', 2500, 0), (2, NULL, 'cash', 400, 0);",
            )
            .unwrap();
            for id in [1,2,3,4,6,7] { seal_fixture(c,id).unwrap(); }
            c.execute("INSERT INTO sale_returns(sale_id,no,date,refund_total_paise,created_at)
                VALUES(3,'RET-C','2026-02-20',300,0)",[]).unwrap();
        });
        let page = list_sales_paged(&db, &ListQuery::default(), None).unwrap();
        let sale = |no: &str| page.rows.iter().find(|s| s.no == no).unwrap();
        let balance = |no: &str| sale(no).net_total_paise - sale(no).effective_paid;

        // Sharma's credit of 2800 (2500 on account + 300 returned) clears the opening
        // 1000, then INV-A's 1500, then 300 of INV-B on top of its own 1000 payment.
        // INV-C counts as paid in full, not 800: its extra 300 is that credit.
        let paid = [
            "INV-A", "INV-B", "INV-C", "INV-D", "QTN-1", "INV-W", "INV-R",
        ]
        .map(|no| sale(no).effective_paid);
        assert_eq!(paid, [2000, 1300, 500, 0, 0, 700, 0]);

        // Σ bill balances + unpaid opening = the customer's outstanding.
        let outstanding = |id: i64| -> i64 {
            db.with_raw(|c| {
                c.query_row(
                    &format!(
                        "SELECT {} FROM customers c WHERE c.id = ?1",
                        crate::commands::customers::OUTSTANDING_SQL
                    ),
                    [id],
                    |r| r.get(0),
                )
                .unwrap()
            })
        };
        let sharma = ["INV-A", "INV-B", "INV-C", "INV-D"]
            .map(balance)
            .iter()
            .sum::<i64>();
        assert_eq!(outstanding(1), sharma);
        // Rakesh's 400 only reaches his 1000 opening, so 600 of it stays unpaid.
        assert_eq!(outstanding(2), 600 + balance("INV-R"));

        assert_eq!(
            crate::commands::sales::get(&db, 2)
                .unwrap()
                .unwrap()
                .effective_paid,
            1300
        );
        let mut query = ListQuery::default();
        query
            .filters
            .insert("unpaid".into(), serde_json::Value::Bool(true));
        let unpaid = list_sales_paged(&db, &query, None).unwrap();
        assert_eq!(
            (nos(&unpaid), unpaid.total),
            (vec!["INV-B", "INV-D", "INV-R"], 3)
        );

        // Sorting by paid and the period summary use the same effective paid.
        let by_paid = ListQuery {
            sort_field: Some("paid_amount".into()),
            sort_dir: Some("desc".into()),
            ..Default::default()
        };
        assert_eq!(
            list_sales_paged(&db, &by_paid, None).unwrap().rows[0].no,
            "INV-A"
        );
        let summary = sales_period_summary(&db, None, None, None, None).unwrap();
        assert_eq!(
            (summary.count, summary.paid_paise),
            (6, 2000 + 1300 + 500 + 700)
        );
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
        query
            .filters
            .insert("sale_id".into(), serde_json::Value::from(1));
        let page = list_sale_returns_paged(&db, &query, None).unwrap();
        let mut nos: Vec<&str> = page.rows.iter().map(|r| r.no.as_str()).collect();
        nos.sort_unstable();
        assert_eq!((nos, page.total), (vec!["RET-1", "RET-3"], 2));
    }

    #[test]
    fn returns_carry_bill_customer_and_tenders_and_filter_on_the_logical_day() {
        let db = seeded();
        db.with_raw(|c| {
            // created_at 0 (1970) on every row: only sr.date can place them in September.
            c.execute_batch(
                "INSERT INTO sale_returns (sale_id, refund_total_paise, no, date, reason, created_at, created_by) VALUES (1, 100, 'RET-1', '2026-09-24', 'wrong shade', 0, 1);
                 INSERT INTO sale_returns (sale_id, refund_total_paise, no, date, created_at, created_by) VALUES (4, 200, 'RET-2', '2026-09-24', 0, 1);
                 INSERT INTO sale_returns (sale_id, refund_total_paise, no, date, created_at, created_by) VALUES (2, 50, 'RET-3', '2026-09-25', 0, 1);
                 INSERT INTO sale_return_payments (sale_return_id, mode, amount_paise, created_at) VALUES (1, 'cash', 60, 0), (2, 'upi', 200, 0), (1, 'balance', 40, 0);",
            )
            .unwrap();
        });
        let ret_nos = |q: ListQuery| {
            let page = list_sale_returns_paged(&db, &q, None).unwrap();
            let mut v: Vec<String> = page.rows.into_iter().map(|r| r.no).collect();
            v.sort_unstable();
            (v, page.total)
        };
        let one = |no: &str| (vec![no.to_string()], 1);
        assert_eq!(ret_nos(search("sharma")), one("RET-1"));
        assert_eq!(ret_nos(search("91234")), one("RET-2"));
        assert_eq!(ret_nos(search(" inv-2 ")), one("RET-3"));
        assert_eq!(ret_nos(search("shade")), one("RET-1"));
        assert_eq!(ret_nos(search("ret-2")), one("RET-2"));

        let page = list_sale_returns_paged(&db, &search("RET-1"), None).unwrap();
        let r = &page.rows[0];
        assert_eq!(
            (
                r.sale_no.as_str(),
                r.customer_id,
                r.customer_name.as_deref(),
                r.customer_phone.as_deref(),
                r.created_by_name.as_deref()
            ),
            (
                "INV-1",
                Some(1),
                Some("Sharma Hardware"),
                Some("9876500001"),
                Some("O")
            )
        );
        let modes: Vec<(&str, i64)> = r
            .payment_modes
            .iter()
            .map(|p| (p.mode.as_str(), p.amount))
            .collect();
        assert_eq!(modes, vec![("cash", 60), ("balance", 40)]);
        let walk_in = list_sale_returns_paged(&db, &search("RET-3"), None).unwrap();
        assert_eq!(
            (
                walk_in.rows[0].customer_id,
                walk_in.rows[0].payment_modes.len()
            ),
            (None, 0)
        );

        let mut day = ListQuery::default();
        day.filters.insert("from_date".into(), "2026-09-25".into());
        day.filters.insert("to_date".into(), "2026-09-25".into());
        assert_eq!(ret_nos(day), one("RET-3"));

        let summary =
            sale_returns_period_summary(&db, Some("2026-09-24"), Some("2026-09-24"), None).unwrap();
        assert_eq!((summary.count, summary.total_refund_paise), (2, 300));
        let all = sale_returns_period_summary(&db, Some(""), None, None).unwrap();
        assert_eq!((all.count, all.total_refund_paise), (3, 350));
    }

    #[test]
    fn return_detail_has_bill_customer_recorder_and_line_units() {
        let db = seeded_with(|c| {
            c.execute("UPDATE sales SET date='2026-09-20' WHERE id=1", [])
                .unwrap();
            c.execute("INSERT INTO sale_items(sale_id,entered_qty,entered_unit_id,entered_unit_code,entered_unit_label,
                basis_unit_id,basis_unit_code,basis_unit_label,basis_qty,piece_qty,rate_milli_paise,rate_basis,rate_source,gross_paise,net_paise)
                SELECT 1,5,id,code,label,id,code,label,5,5,200000,'per_piece','custom',1000,1000 FROM units WHERE code='kg'",[]).unwrap();
        });
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT INTO sale_returns (sale_id, refund_total_paise, no, date, created_at, created_by) VALUES (1, 100, 'RET-1', '2026-09-24', 0, 1);
                 INSERT INTO sale_return_lines(sale_return_id,sale_item_id,entered_qty,entered_unit_id,entered_unit_code,entered_unit_label,
                    basis_unit_id,basis_unit_code,basis_unit_label,basis_qty,piece_qty,rate_milli_paise,rate_basis,rate_source,
                    gross_paise,net_paise,refund_total_paise,created_at)
                 SELECT 1,1,2.5,id,code,label,id,code,label,2.5,2.5,200000,'per_piece','custom',500,500,100,0
                 FROM units WHERE code='kg';
                 INSERT INTO sale_return_payments (sale_return_id, mode, amount_paise, created_at) VALUES (1, 'cash', 100, 0);",
            )
            .unwrap();
        });
        let ret = crate::commands::sales::get_return(&db, 1).unwrap().unwrap();
        assert_eq!(
            (
                ret.sale_no.as_str(),
                ret.sale_date.as_str(),
                ret.customer_name.as_deref(),
                ret.created_by_name.as_deref()
            ),
            ("INV-1", "2026-09-20", Some("Sharma Hardware"), Some("O"))
        );
        let l = &ret.lines[0];
        assert_eq!(
            (l.unit_type.as_str(), l.qty, l.refund_paise, l.item_id),
            ("kg", 2.5, 40, None)
        );
        assert_eq!(ret.payment_modes[0].amount, 100);
        assert!(crate::commands::sales::get_return(&db, 9)
            .unwrap()
            .is_none());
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
        let got: Vec<(String, i64, Option<String>)> = list_sale_payments(&db, 1, None)
            .unwrap()
            .into_iter()
            .map(|p| (p.mode, p.amount_paise, p.created_by_name))
            .collect();
        let by = Some("O".to_string());
        assert_eq!(
            got,
            vec![
                ("upi".to_string(), 300, by.clone()),
                ("cash".to_string(), 200, by)
            ]
        );
        assert!(list_sale_payments(&db, 3, None).unwrap().is_empty());
    }
}
