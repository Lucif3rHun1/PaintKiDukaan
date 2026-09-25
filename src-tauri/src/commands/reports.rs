//! Reports (owner only — enforced at the auth layer).
//!
//! Per master plan §7.5:
//! - Daily sales: range filter, count, by-mode totals, total discount, grand total.
//! - Stock: by location, low-stock threshold, brand/category group totals.
//! - Outstanding: customers with outstanding > 0 (no aging buckets in M1),
//!   and a vendor outstanding total.
//! - Per-item stock movements live in `item_ledger.rs`.

use rusqlite::params;
use serde::Serialize;

use crate::commands::auth::AppState;
use crate::commands::sales::date_to_ms;
use crate::db::list::{sanitize_dir, sanitize_sort, ListPage, ListQuery};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::security::ipc_auth;

// -----------------------------------------------------------------------------
// Daily sales report.
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct DailySalesRow {
    pub date: String,
    pub bill_count: i64,
    pub grand_total: i64,
    pub total_discount: i64,
    /// Left unpaid at the counter. `by_mode` + `credit_total` = `grand_total`.
    pub credit_total: i64,
    pub by_mode: Vec<ModeTotal>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModeTotal {
    pub mode: String,
    pub amount: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DailySalesReport {
    pub from_date: String,
    pub to_date: String,
    pub rows: Vec<DailySalesRow>,
    pub grand_total: i64,
    pub total_discount: i64,
    pub credit_total: i64,
    pub bill_count: i64,
}

/// Bills count on their bill date at their original value; a return counts
/// on the return date, as Close Day does (`day_close.rs`). `create_sale_return`
/// shrinks `sales.total` by the refund and `paid_amount` by its non-`balance`
/// share, so the original bill is the current one plus its refunds. A
/// `balance` refund pays nothing out: it lowers the credit, not a mode.
pub fn daily_sales(
    db: &Db,
    from_date: &str,
    to_date: &str,
) -> Result<DailySalesReport, ReportsError> {
    db.with_conn(|c| -> Result<DailySalesReport, ReportsError> {
        let mut stmt = c.prepare(
            "WITH r AS (
                 SELECT sr.sale_id, sr.date, sr.refund_total_paise AS refund,
                        COALESCE((SELECT SUM(srp.amount_paise) FROM sale_return_payments srp
                                  WHERE srp.sale_return_id = sr.id AND srp.mode = 'balance'), 0) AS to_dues
                 FROM sale_returns sr JOIN sales s ON s.id = sr.sale_id
                 WHERE s.status = 'final'
             ),
             per_sale AS (SELECT sale_id, SUM(refund) AS refund, SUM(to_dues) AS to_dues FROM r GROUP BY sale_id)
             SELECT day, SUM(bills), SUM(gross), SUM(discount), SUM(credit) FROM (
                 SELECT s.date AS day, 1 AS bills,
                        s.total + COALESCE(ps.refund, 0) AS gross,
                        s.bill_discount AS discount,
                        s.total - s.paid_amount + COALESCE(ps.to_dues, 0) AS credit
                 FROM sales s LEFT JOIN per_sale ps ON ps.sale_id = s.id
                 WHERE s.status = 'final' AND s.date BETWEEN ?1 AND ?2
                 UNION ALL
                 SELECT date, 0, -refund, 0, -to_dues FROM r WHERE date BETWEEN ?1 AND ?2
             )
             GROUP BY day ORDER BY day ASC",
        )?;
        let agg_rows = stmt.query_map(params![from_date, to_date], |r| {
            Ok(DailySalesRow {
                date: r.get(0)?,
                bill_count: r.get(1)?,
                grand_total: r.get(2)?,
                total_discount: r.get(3)?,
                credit_total: r.get(4)?,
                by_mode: Vec::new(),
            })
        })?;
        let mut by_date: std::collections::BTreeMap<String, DailySalesRow> =
            std::collections::BTreeMap::new();
        for r in agg_rows {
            let row = r?;
            by_date.insert(row.date.clone(), row);
        }

        let mut stmt2 = c.prepare(
            "SELECT day, mode, SUM(amt) FROM (
                 SELECT s.date AS day, sp.mode AS mode, sp.amount_paise AS amt
                 FROM sales s
                 JOIN sale_payments sp ON sp.sale_id = s.id
                 WHERE s.status = 'final' AND s.date BETWEEN ?1 AND ?2
                 UNION ALL
                 SELECT sr.date, srp.mode, -srp.amount_paise
                 FROM sale_returns sr
                 JOIN sales s ON s.id = sr.sale_id
                 JOIN sale_return_payments srp ON srp.sale_return_id = sr.id
                 WHERE s.status = 'final' AND srp.mode <> 'balance' AND sr.date BETWEEN ?1 AND ?2
             )
             GROUP BY day, mode ORDER BY day, mode",
        )?;
        let mode_rows = stmt2.query_map(params![from_date, to_date], |r| {
            Ok((
                r.get::<_, String>(0)?,
                ModeTotal { mode: r.get(1)?, amount: r.get(2)? },
            ))
        })?;
        for r in mode_rows {
            let (d, mode) = r?;
            if let Some(row) = by_date.get_mut(&d) {
                row.by_mode.push(mode);
            }
        }

        let rows: Vec<DailySalesRow> = by_date.into_values().collect();
        Ok(DailySalesReport {
            from_date: from_date.into(),
            to_date: to_date.into(),
            grand_total: rows.iter().map(|r| r.grand_total).sum(),
            total_discount: rows.iter().map(|r| r.total_discount).sum(),
            credit_total: rows.iter().map(|r| r.credit_total).sum(),
            bill_count: rows.iter().map(|r| r.bill_count).sum(),
            rows,
        })
    })
}

// -----------------------------------------------------------------------------
// Stock report.
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct StockRow {
    pub item_id: i64,
    pub sku_code: String,
    pub name: String,
    pub location_id: i64,
    pub location_name: String,
    pub qty: f64,
    /// The sell unit's code (`pcs` when unset), as stock movements resolve it.
    pub unit: String,
    pub reorder_level: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct StockGroupRow {
    pub group: String, // brand or category
    pub total_qty: f64,
    pub total_retail_value: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct StockReport {
    pub by_location: Vec<StockRow>,
    pub by_group: Vec<StockGroupRow>,
}

/// The brand/category rollup shared by `stock_report` and
/// `cmd_stock_group_summary`. ~50 rows; the dashboard wants only this, not the
/// per-(item, location) ledger `stock_report` also carries.
fn stock_groups_query(c: &rusqlite::Connection) -> Result<Vec<StockGroupRow>, ReportsError> {
    let mut stmt = c.prepare(
        "SELECT COALESCE(NULLIF(b.name, ''), NULLIF(i.category, ''), '(uncategorised)') AS grp,
                COALESCE(SUM(sb.qty), 0) AS qty,
                COALESCE(CAST(SUM(sb.qty * i.retail_price_paise) AS INTEGER), 0) AS value
         FROM stock_balances sb
         JOIN items i ON i.id = sb.item_id
         LEFT JOIN brands b ON b.id = i.brand_id
         GROUP BY grp ORDER BY grp",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(StockGroupRow {
            group: r.get(0)?,
            total_qty: r.get::<_, f64>(1)?,
            total_retail_value: r.get::<_, i64>(2)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub fn stock_groups(db: &Db) -> Result<Vec<StockGroupRow>, ReportsError> {
    db.with_conn(stock_groups_query)
}

pub fn stock_report(db: &Db) -> Result<StockReport, ReportsError> {
    db.with_conn(|c| -> Result<StockReport, ReportsError> {
        let mut by_location: Vec<StockRow> = Vec::new();
        {
            let mut stmt = c.prepare(
                "SELECT sb.item_id, i.sku_code, COALESCE(b.name || ' · ' || i.name, i.name), sb.location_id, l.name, sb.qty,
                        i.min_stock, COALESCE(su.code, 'pcs')
                 FROM stock_balances sb
                 JOIN items i ON i.id = sb.item_id
                 LEFT JOIN brands b ON b.id = i.brand_id
                 JOIN locations l ON l.id = sb.location_id
                 LEFT JOIN sale_units su ON su.id = i.sell_unit_id
                 ORDER BY COALESCE(b.name || ' · ' || i.name, i.name), l.name",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(StockRow {
                    item_id: r.get(0)?,
                    sku_code: r.get(1)?,
                    name: r.get(2)?,
                    location_id: r.get(3)?,
                    location_name: r.get(4)?,
                    qty: r.get(5)?,
                    reorder_level: r.get(6)?,
                    unit: r.get(7)?,
                })
            })?;
            for r in rows {
                let row = r?;
                if row.qty != 0.0 || row.reorder_level > 0.0 {
                    by_location.push(row);
                }
            }
        }
        let by_group = stock_groups_query(c)?;
        Ok(StockReport {
            by_location,
            by_group,
        })
    })
}

// -----------------------------------------------------------------------------
// Outstanding report (customers + vendor total).
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct CustomerOutstanding {
    pub customer_id: i64,
    pub name: String,
    pub phone: Option<String>,
    pub outstanding: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct VendorOutstanding {
    pub vendor_id: i64,
    pub name: String,
    pub phone: Option<String>,
    pub outstanding: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct OutstandingReport {
    pub customers: Vec<CustomerOutstanding>,
    pub customer_total: i64,
    pub vendors: Vec<VendorOutstanding>,
    pub vendor_total: i64,
}

pub fn outstanding_report(db: &Db) -> Result<OutstandingReport, ReportsError> {
    db.with_conn(|c| -> Result<OutstandingReport, ReportsError> {
        let mut customers: Vec<CustomerOutstanding> = Vec::new();
        let mut cust_total: i64 = 0;
        {
            let mut stmt = c.prepare(&format!(
                "SELECT id, name, phone, outstanding
                 FROM (SELECT c.id, c.name, c.phone, {} AS outstanding FROM customers c)
                 WHERE outstanding > 0
                 ORDER BY outstanding DESC, name",
                crate::commands::customers::OUTSTANDING_SQL
            ))?;
            let rows = stmt.query_map([], |r| {
                Ok(CustomerOutstanding {
                    customer_id: r.get(0)?,
                    name: r.get(1)?,
                    phone: r.get(2)?,
                    outstanding: r.get(3)?,
                })
            })?;
            for r in rows {
                let row = r?;
                cust_total += row.outstanding;
                customers.push(row);
            }
        }
        let mut vendors: Vec<VendorOutstanding> = Vec::new();
        let mut ven_total: i64 = 0;
        {
            let mut stmt = c.prepare(&format!(
                "SELECT id, name, phone, outstanding
                 FROM (SELECT v.id, v.name, v.phone, {} AS outstanding FROM vendors v)
                 WHERE outstanding > 0
                 ORDER BY outstanding DESC, name",
                crate::commands::vendors::OUTSTANDING_SQL
            ))?;
            let rows = stmt.query_map([], |r| {
                Ok(VendorOutstanding {
                    vendor_id: r.get(0)?,
                    name: r.get(1)?,
                    phone: r.get(2)?,
                    outstanding: r.get(3)?,
                })
            })?;
            for r in rows {
                let row = r?;
                ven_total += row.outstanding;
                vendors.push(row);
            }
        }
        Ok(OutstandingReport {
            customers,
            customer_total: cust_total,
            vendors,
            vendor_total: ven_total,
        })
    })
}

// -----------------------------------------------------------------------------
// Errors.
// -----------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum ReportsError {
    #[error("db error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("{0}")]
    Other(#[from] anyhow::Error),
}

impl From<ReportsError> for AppError {
    fn from(error: ReportsError) -> Self {
        match error {
            ReportsError::Db(error) => AppError::Db(error),
            ReportsError::Other(error) => AppError::Internal(error.to_string()),
        }
    }
}

// -----------------------------------------------------------------------------
// Tauri command surface.
// -----------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_daily_sales(
    state: tauri::State<'_, AppState>,
    from_date: String,
    to_date: String,
) -> AppResult<DailySalesReport> {
    ipc_auth::authorize_err("cmd_daily_sales", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(daily_sales(db, &from_date, &to_date)?)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_stock_report(state: tauri::State<'_, AppState>) -> AppResult<StockReport> {
    ipc_auth::authorize_err("cmd_stock_report", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(stock_report(db)?)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_stock_group_summary(
    state: tauri::State<'_, AppState>,
) -> AppResult<Vec<StockGroupRow>> {
    ipc_auth::authorize_err("cmd_stock_group_summary", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(stock_groups(db)?)
}

// -----------------------------------------------------------------------------
// Sales breakdown — brand and customer-type rollups for a date range.
//
// These used to be computed in the browser from `cmd_list_sales(from, to, 2000)`
// joined against `list_items()` / `list_customers()`, both row-capped: past a
// few thousand bills or 500 items the cards silently reported a fraction of the
// range and bucketed the rest as "Unbranded" / "Walk-in". Rolling up in SQL
// removes both caps and the 2001-query N+1 that fetching the bills required.
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct BrandSalesRow {
    pub brand: String,
    pub total_qty: f64,
    pub total_value: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CustomerTypeSalesRow {
    pub type_name: String,
    pub bill_count: i64,
    pub total_value: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SalesBreakdown {
    pub by_brand: Vec<BrandSalesRow>,
    pub by_customer_type: Vec<CustomerTypeSalesRow>,
}

pub fn sales_breakdown(
    db: &Db,
    from_date: &str,
    to_date: &str,
) -> Result<SalesBreakdown, ReportsError> {
    db.with_conn(|c| -> Result<SalesBreakdown, ReportsError> {
        let by_brand = {
            // Net line value, matching `sales::line_value` and `top_items_sold`:
            // round(qty × price) less the line discount, floored at zero.
            // `items` is LEFT JOINed so formula and custom lines (item_id NULL)
            // still land in "Unbranded" rather than vanishing from the total.
            // GROUP BY repeats the expression instead of naming the `brand`
            // alias: SQLite resolves a GROUP BY name against input columns
            // first, and `items.brand` (the denormalized, usually-NULL name
            // column) shadows the alias — collapsing every brand into one row.
            // A returned line comes off on the return date, as in `daily_sales`.
            let mut stmt = c.prepare(
                "SELECT COALESCE(NULLIF(b.name, ''), 'Unbranded') AS brand,
                        COALESCE(SUM(x.qty), 0) AS total_qty,
                        CAST(COALESCE(SUM(x.value), 0) AS INTEGER) AS total_value
                 FROM (
                     SELECT si.item_id, si.qty,
                            MAX(0, CAST(ROUND(si.qty * si.price) AS INTEGER) - si.line_discount) AS value
                     FROM sale_items si
                     JOIN sales s ON s.id = si.sale_id
                     WHERE s.status = 'final' AND s.date BETWEEN ?1 AND ?2
                     UNION ALL
                     SELECT si.item_id, -rl.qty, -rl.refund_paise
                     FROM sale_return_lines rl
                     JOIN sale_returns sr ON sr.id = rl.sale_return_id
                     JOIN sales s ON s.id = sr.sale_id
                     JOIN sale_items si ON si.id = rl.sale_item_id
                     WHERE s.status = 'final' AND sr.date BETWEEN ?1 AND ?2
                 ) x
                 LEFT JOIN items i ON i.id = x.item_id
                 LEFT JOIN brands b ON b.id = i.brand_id
                 GROUP BY COALESCE(NULLIF(b.name, ''), 'Unbranded')
                 ORDER BY total_value DESC, brand",
            )?;
            let rows = stmt.query_map(params![from_date, to_date], |r| {
                Ok(BrandSalesRow {
                    brand: r.get(0)?,
                    total_qty: r.get(1)?,
                    total_value: r.get(2)?,
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };

        let by_customer_type = {
            // The `daily_sales` rule, so the types add up to its net sales: a
            // bill at its original value (`create_sale_return` shrinks
            // `s.total` in place) on its date, a return on the return date.
            let mut stmt = c.prepare(
                "SELECT COALESCE(NULLIF(t.name, ''), 'Walk-in') AS type_name,
                        SUM(x.bills) AS bill_count,
                        CAST(COALESCE(SUM(x.value), 0) AS INTEGER) AS total_value
                 FROM (
                     SELECT s.customer_id, 1 AS bills,
                            s.total + COALESCE((SELECT SUM(sr.refund_total_paise) FROM sale_returns sr
                                                WHERE sr.sale_id = s.id), 0) AS value
                     FROM sales s
                     WHERE s.status = 'final' AND s.date BETWEEN ?1 AND ?2
                     UNION ALL
                     SELECT s.customer_id, 0, -sr.refund_total_paise
                     FROM sale_returns sr
                     JOIN sales s ON s.id = sr.sale_id
                     WHERE s.status = 'final' AND sr.date BETWEEN ?1 AND ?2
                 ) x
                 LEFT JOIN customers cu ON cu.id = x.customer_id
                 LEFT JOIN customer_types t ON t.id = cu.customer_type_id
                 GROUP BY type_name
                 ORDER BY total_value DESC, type_name",
            )?;
            let rows = stmt.query_map(params![from_date, to_date], |r| {
                Ok(CustomerTypeSalesRow {
                    type_name: r.get(0)?,
                    bill_count: r.get(1)?,
                    total_value: r.get(2)?,
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };

        Ok(SalesBreakdown {
            by_brand,
            by_customer_type,
        })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_sales_breakdown(
    state: tauri::State<'_, AppState>,
    from_date: String,
    to_date: String,
) -> AppResult<SalesBreakdown> {
    ipc_auth::authorize_err("cmd_sales_breakdown", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(sales_breakdown(db, &from_date, &to_date)?)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_outstanding_report(state: tauri::State<'_, AppState>) -> AppResult<OutstandingReport> {
    ipc_auth::authorize_err("cmd_outstanding_report", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(outstanding_report(db)?)
}

// -----------------------------------------------------------------------------
// Dashboard metrics (R20). 9 functions + 10 cmd_* wrappers (cmd_top_items_sold
// is reused for cmd_top_items_purchased on the wire via different name).
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct PurchaseDayRow {
    pub date: String,
    pub total: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PurchaseSummary {
    pub grand_total: i64,
    pub rows: Vec<PurchaseDayRow>,
}

pub fn purchase_summary(
    db: &Db,
    from_date: &str,
    to_date: &str,
) -> Result<PurchaseSummary, ReportsError> {
    db.with_conn(|c| -> Result<PurchaseSummary, ReportsError> {
        let from_ms = date_to_ms(from_date);
        let to_ms = date_to_ms(to_date).saturating_add(86_400_000);
        let mut stmt = c.prepare(
            "SELECT date(bill_date/1000, 'unixepoch', 'localtime') AS day,
                    COALESCE(SUM(total_paise), 0) AS total
             FROM purchases
             WHERE bill_date >= ?1 AND bill_date < ?2
             GROUP BY day ORDER BY day ASC",
        )?;
        let rows = stmt.query_map(params![from_ms, to_ms], |r| {
            Ok(PurchaseDayRow {
                date: r.get::<_, String>(0)?,
                total: r.get::<_, i64>(1)?,
            })
        })?;
        let mut out_rows = Vec::new();
        let mut grand_total: i64 = 0;
        for r in rows {
            let row = r?;
            grand_total += row.total;
            out_rows.push(row);
        }
        Ok(PurchaseSummary {
            grand_total,
            rows: out_rows,
        })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_purchase_summary(
    state: tauri::State<'_, AppState>,
    from_date: String,
    to_date: String,
) -> AppResult<PurchaseSummary> {
    ipc_auth::authorize_err("cmd_purchase_summary", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(purchase_summary(db, &from_date, &to_date)?)
}

#[derive(Debug, Clone, Serialize)]
pub struct ExpenseSummary {
    pub grand_total: i64,
}

pub fn expense_summary(
    db: &Db,
    from_date: &str,
    to_date: &str,
) -> Result<ExpenseSummary, ReportsError> {
    db.with_conn(|c| -> Result<ExpenseSummary, ReportsError> {
        let grand_total: i64 = c.query_row(
            // `expenses_paise` is bound to a literal 0 by both day_close
            // inserts; money paid out of the drawer lands in
            // `cash_out_paise` (day_close.rs "B2 fix"). Summing the dead
            // column reported every shop's expenses as zero. A reopened
            // close is superseded (its re-close is a new row), so skip it.
            "SELECT COALESCE(SUM(cash_out_paise), 0) FROM day_close
                 WHERE day BETWEEN ?1 AND ?2 AND reopened_at IS NULL",
            params![from_date, to_date],
            |r| r.get(0),
        )?;
        Ok(ExpenseSummary { grand_total })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_expense_summary(
    state: tauri::State<'_, AppState>,
    from_date: String,
    to_date: String,
) -> AppResult<ExpenseSummary> {
    ipc_auth::authorize_err("cmd_expense_summary", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(expense_summary(db, &from_date, &to_date)?)
}

#[derive(Debug, Clone, Serialize)]
pub struct TopItemRow {
    pub item_id: i64,
    pub name: String,
    pub total_qty: f64,
    pub total_value: i64,
}

pub fn top_items_sold(
    db: &Db,
    from_date: &str,
    to_date: &str,
    limit: i64,
) -> Result<Vec<TopItemRow>, ReportsError> {
    db.with_conn(|c| -> Result<Vec<TopItemRow>, ReportsError> {
        let mut stmt = c.prepare(
            // Net line value, matching `sales::line_value`: round(qty × price)
            // less the line discount, floored at zero. The gross form ranked
            // discounted lines by money that was never billed.
            "SELECT si.item_id, COALESCE(b.name || ' · ' || i.name, i.name), SUM(si.qty) AS total_qty,
                    CAST(SUM(MAX(0, CAST(ROUND(si.qty * si.price) AS INTEGER) - si.line_discount)) AS INTEGER) AS total_value
             FROM sale_items si
             JOIN sales s ON s.id = si.sale_id
             JOIN items i ON i.id = si.item_id
             LEFT JOIN brands b ON b.id = i.brand_id
             WHERE s.status = 'final'
               AND si.item_id IS NOT NULL
               AND date(s.date) BETWEEN ?1 AND ?2
             GROUP BY si.item_id
             ORDER BY total_qty DESC
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![from_date, to_date, limit], |r| {
            Ok(TopItemRow {
                item_id: r.get(0)?,
                name: r.get(1)?,
                total_qty: r.get(2)?,
                total_value: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_top_items_sold(
    state: tauri::State<'_, AppState>,
    from_date: String,
    to_date: String,
    limit: i64,
) -> AppResult<Vec<TopItemRow>> {
    ipc_auth::authorize_err("cmd_top_items_sold", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(top_items_sold(db, &from_date, &to_date, limit)?)
}

#[derive(Debug, Clone, Serialize)]
pub struct TopCustomerRow {
    pub customer_id: Option<i64>,
    pub name: String,
    pub total_value: i64,
    pub bill_count: i64,
}

pub fn top_customers(
    db: &Db,
    from_date: &str,
    to_date: &str,
    limit: i64,
) -> Result<Vec<TopCustomerRow>, ReportsError> {
    db.with_conn(|c| -> Result<Vec<TopCustomerRow>, ReportsError> {
        let mut stmt = c.prepare(
            "SELECT s.customer_id, COALESCE(c.name, 'Walk-in') AS name,
                    CAST(SUM(s.total) AS INTEGER) AS total_value, COUNT(*) AS bill_count
             FROM sales s
             LEFT JOIN customers c ON c.id = s.customer_id
             WHERE s.status = 'final' AND date(s.date) BETWEEN ?1 AND ?2
             GROUP BY s.customer_id
             ORDER BY total_value DESC
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![from_date, to_date, limit], |r| {
            Ok(TopCustomerRow {
                customer_id: r.get(0)?,
                name: r.get(1)?,
                total_value: r.get(2)?,
                bill_count: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_top_customers(
    state: tauri::State<'_, AppState>,
    from_date: String,
    to_date: String,
    limit: i64,
) -> AppResult<Vec<TopCustomerRow>> {
    ipc_auth::authorize_err("cmd_top_customers", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(top_customers(db, &from_date, &to_date, limit)?)
}

pub fn top_items_purchased(
    db: &Db,
    from_date: &str,
    to_date: &str,
    limit: i64,
) -> Result<Vec<TopItemRow>, ReportsError> {
    db.with_conn(|c| -> Result<Vec<TopItemRow>, ReportsError> {
        let from_ms = date_to_ms(from_date);
        let to_ms = date_to_ms(to_date).saturating_add(86_400_000);
        let mut stmt = c.prepare(
            "SELECT pi.item_id, COALESCE(b.name || ' · ' || i.name, i.name), SUM(pi.qty) AS total_qty,
                    CAST(SUM(pi.line_total_paise) AS INTEGER) AS total_value
             FROM purchase_items pi
             JOIN purchases p ON p.id = pi.purchase_id
             JOIN items i ON i.id = pi.item_id
             LEFT JOIN brands b ON b.id = i.brand_id
             WHERE p.bill_date >= ?1 AND p.bill_date < ?2
             GROUP BY pi.item_id
             ORDER BY total_qty DESC
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![from_ms, to_ms, limit], |r| {
            Ok(TopItemRow {
                item_id: r.get(0)?,
                name: r.get(1)?,
                total_qty: r.get(2)?,
                total_value: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_top_items_purchased(
    state: tauri::State<'_, AppState>,
    from_date: String,
    to_date: String,
    limit: i64,
) -> AppResult<Vec<TopItemRow>> {
    ipc_auth::authorize_err("cmd_top_items_purchased", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(top_items_purchased(db, &from_date, &to_date, limit)?)
}

#[derive(Debug, Clone, Serialize)]
pub struct TopVendorRow {
    pub vendor_id: Option<i64>,
    pub name: String,
    pub total_value: i64,
}

pub fn top_vendors(
    db: &Db,
    from_date: &str,
    to_date: &str,
    limit: i64,
) -> Result<Vec<TopVendorRow>, ReportsError> {
    db.with_conn(|c| -> Result<Vec<TopVendorRow>, ReportsError> {
        let from_ms = date_to_ms(from_date);
        let to_ms = date_to_ms(to_date).saturating_add(86_400_000);
        let mut stmt = c.prepare(
            "SELECT p.vendor_id, COALESCE(v.name, 'Unknown') AS name,
                    CAST(SUM(p.total_paise) AS INTEGER) AS total_value
             FROM purchases p
             LEFT JOIN vendors v ON v.id = p.vendor_id
             WHERE p.bill_date >= ?1 AND p.bill_date < ?2
             GROUP BY p.vendor_id
             ORDER BY total_value DESC
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![from_ms, to_ms, limit], |r| {
            Ok(TopVendorRow {
                vendor_id: r.get(0)?,
                name: r.get(1)?,
                total_value: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_top_vendors(
    state: tauri::State<'_, AppState>,
    from_date: String,
    to_date: String,
    limit: i64,
) -> AppResult<Vec<TopVendorRow>> {
    ipc_auth::authorize_err("cmd_top_vendors", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(top_vendors(db, &from_date, &to_date, limit)?)
}

#[derive(Debug, Clone, Serialize)]
pub struct StockHealthSummary {
    pub total_active_items: i64,
    pub healthy_count: i64,
    pub low_count: i64,
    pub zero_count: i64,
    pub negative_count: i64,
    pub retail_value_paise: i64,
}

/// The "low stock" bucket over a quantity and a min-stock SQL expression;
/// shared with the items list's `stock_state=low` filter so the counts match.
pub fn stock_low_sql(qty: &str, min: &str) -> String {
    format!("({qty} > 0 AND {min} > 0 AND {qty} <= {min})")
}

/// "Needs reordering": at or below the minimum, with a never-stocked item at 0.
/// One rule for the low-stock alerts, `list_items(low_stock_only)` (the
/// dashboard's reorder list) and the items list's `stock_state=reorder`.
pub fn stock_reorder_sql(qty: &str, min: &str) -> String {
    format!("({qty} <= {min})")
}

pub fn stock_health_summary(db: &Db) -> Result<StockHealthSummary, ReportsError> {
    let low = stock_low_sql("total_qty", "min_stock");
    db.with_conn(|c| -> Result<StockHealthSummary, ReportsError> {
        let row = c.query_row(
            &format!("SELECT
                COUNT(*) AS total_active_items,
                COALESCE(SUM(CASE WHEN total_qty > 0 AND NOT {low} THEN 1 ELSE 0 END), 0) AS healthy_count,
                COALESCE(SUM(CASE WHEN {low} THEN 1 ELSE 0 END), 0) AS low_count,
                COALESCE(SUM(CASE WHEN total_qty = 0 THEN 1 ELSE 0 END), 0) AS zero_count,
                COALESCE(SUM(CASE WHEN total_qty < 0 THEN 1 ELSE 0 END), 0) AS negative_count,
                -- Negative rows count too, so this matches the stock-by-group totals.
                CAST(COALESCE(SUM(total_qty * retail_price_paise), 0) AS INTEGER) AS retail_value_paise
             FROM (
                SELECT i.id, i.min_stock, i.retail_price_paise,
                       COALESCE(SUM(sb.qty), 0) AS total_qty
                FROM items i
                LEFT JOIN stock_balances sb ON sb.item_id = i.id
                WHERE i.is_active = 1
                GROUP BY i.id
             )"),
            [],
            |r| {
                Ok(StockHealthSummary {
                    total_active_items: r.get(0)?,
                    healthy_count: r.get(1)?,
                    low_count: r.get(2)?,
                    zero_count: r.get(3)?,
                    negative_count: r.get(4)?,
                    retail_value_paise: r.get(5)?,
                })
            },
        )?;
        Ok(row)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_stock_health_summary(
    state: tauri::State<'_, AppState>,
) -> AppResult<StockHealthSummary> {
    ipc_auth::authorize_err("cmd_stock_health_summary", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(stock_health_summary(db)?)
}

#[derive(Debug, Clone, Serialize)]
pub struct DeadStockRow {
    pub item_id: i64,
    pub name: String,
    pub current_qty: f64,
    pub last_sale_ms: Option<i64>,
}

/// Dead stock = items we have in stock (qty > 0) but haven't sold in `days_idle` days.
/// Tracks unsold inventory sitting idle, not shipment gaps.
pub fn dead_stock(db: &Db, days_idle: i64) -> Result<Vec<DeadStockRow>, ReportsError> {
    db.with_conn(|c| -> Result<Vec<DeadStockRow>, ReportsError> {
        let threshold_ms =
            chrono::Utc::now().timestamp_millis() - days_idle.saturating_mul(86_400_000);
        let mut stmt = c.prepare(
            // Last sale as a subquery: joining the movements would repeat each
            // stock_balances row once per sale and inflate SUM(sb.qty).
            "SELECT i.id, COALESCE(b.name || ' · ' || i.name, i.name), COALESCE(SUM(sb.qty), 0) AS current_qty,
                    (SELECT MAX(sm.created_at) FROM stock_movements sm
                     WHERE sm.item_id = i.id AND sm.ref_kind = 'sale') AS last_sale_ms
             FROM items i
             LEFT JOIN brands b ON b.id = i.brand_id
             LEFT JOIN stock_balances sb ON sb.item_id = i.id
             WHERE i.is_active = 1 AND i.created_at <= ?1
             GROUP BY i.id
             HAVING current_qty > 0 AND (last_sale_ms IS NULL OR last_sale_ms < ?1)
             ORDER BY COALESCE(b.name || ' · ' || i.name, i.name)
             LIMIT 50",
        )?;
        let rows = stmt.query_map(params![threshold_ms], |r| {
            Ok(DeadStockRow {
                item_id: r.get(0)?,
                name: r.get(1)?,
                current_qty: r.get(2)?,
                last_sale_ms: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_dead_stock(
    state: tauri::State<'_, AppState>,
    days_idle: i64,
) -> AppResult<Vec<DeadStockRow>> {
    ipc_auth::authorize_err("cmd_dead_stock", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(dead_stock(db, days_idle)?)
}

#[derive(Debug, Clone, Serialize)]
pub struct InventoryAgingReport {
    pub bucket_0_30: i64,
    pub bucket_31_60: i64,
    pub bucket_61_90: i64,
    pub bucket_91_plus: i64,
}

pub fn inventory_aging(db: &Db) -> Result<InventoryAgingReport, ReportsError> {
    db.with_conn(|c| -> Result<InventoryAgingReport, ReportsError> {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let t30 = now_ms - 30 * 86_400_000;
        let t60 = now_ms - 60 * 86_400_000;
        let t90 = now_ms - 90 * 86_400_000;
        let row = c.query_row(
            "SELECT
                COALESCE(SUM(CASE WHEN created_at >= ?1 THEN 1 ELSE 0 END), 0) AS b0,
                COALESCE(SUM(CASE WHEN created_at >= ?2 AND created_at < ?1 THEN 1 ELSE 0 END), 0) AS b30,
                COALESCE(SUM(CASE WHEN created_at >= ?3 AND created_at < ?2 THEN 1 ELSE 0 END), 0) AS b60,
                COALESCE(SUM(CASE WHEN created_at < ?3 THEN 1 ELSE 0 END), 0) AS b90
             FROM items
             WHERE is_active = 1",
            params![t30, t60, t90],
            |r| {
                Ok(InventoryAgingReport {
                    bucket_0_30: r.get(0)?,
                    bucket_31_60: r.get(1)?,
                    bucket_61_90: r.get(2)?,
                    bucket_91_plus: r.get(3)?,
                })
            },
        )?;
        Ok(row)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_inventory_aging(state: tauri::State<'_, AppState>) -> AppResult<InventoryAgingReport> {
    ipc_auth::authorize_err("cmd_inventory_aging", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(inventory_aging(db)?)
}

#[derive(Debug, Clone, Serialize)]
pub struct PaymentSummary {
    pub received_paise: i64,
    pub paid_paise: i64,
}

pub fn payment_summary(
    db: &Db,
    from_date: &str,
    to_date: &str,
) -> Result<PaymentSummary, ReportsError> {
    db.with_conn(|c| -> Result<PaymentSummary, ReportsError> {
        let from_ms = date_to_ms(from_date);
        let to_ms = date_to_ms(to_date).saturating_add(86_400_000);
        let received: i64 = c.query_row(
            "SELECT COALESCE(SUM(amount_paise), 0) FROM customer_payments
                 WHERE created_at >= ?1 AND created_at < ?2",
            params![from_ms, to_ms],
            |r| r.get(0),
        )?;
        let paid: i64 = c.query_row(
            "SELECT COALESCE(SUM(amount_paise), 0) FROM vendor_payments
                 WHERE created_at >= ?1 AND created_at < ?2",
            params![from_ms, to_ms],
            |r| r.get(0),
        )?;
        Ok(PaymentSummary {
            received_paise: received,
            paid_paise: paid,
        })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_payment_summary(
    state: tauri::State<'_, AppState>,
    from_date: String,
    to_date: String,
) -> AppResult<PaymentSummary> {
    ipc_auth::authorize_err("cmd_payment_summary", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(payment_summary(db, &from_date, &to_date)?)
}

// -----------------------------------------------------------------------------
// Comparison metrics — day-over-day, week-over-week, month-over-month.
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct ComparisonMetric {
    pub current: i64,
    pub previous: i64,
    pub change_pct: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ComparisonMetricsReport {
    pub sales: ComparisonMetric,
    pub bills: ComparisonMetric,
    pub avg_bill_value: ComparisonMetric,
}

/// One day's net sales and bill count, by the `daily_sales` rule (a return
/// counts on its own date), so the dashboard's badge compares the figure it
/// sits beside.
fn sum_sales(db: &Db, date: &str) -> Result<(i64, i64), ReportsError> {
    let day = daily_sales(db, date, date)?;
    Ok((day.grand_total, day.bill_count))
}

pub fn comparison_metrics(db: &Db, ref_date: &str) -> Result<ComparisonMetricsReport, ReportsError> {
    let (cur_total, cur_bills) = sum_sales(db, ref_date)?;
    let prev_date: String = db.with_conn(|c| -> Result<String, ReportsError> {
        c.query_row(
            "SELECT date(?1, '-1 day')",
            params![ref_date],
            |r| r.get(0),
        )
        .map_err(ReportsError::from)
    })?;
    let (prev_total, prev_bills) = sum_sales(db, &prev_date)?;

    fn delta(current: i64, previous: i64) -> ComparisonMetric {
        let change_pct = if previous == 0 {
            if current == 0 { 0.0 } else { 100.0 }
        } else {
            ((current as f64 - previous as f64) / previous as f64) * 100.0
        };
        ComparisonMetric {
            current,
            previous,
            change_pct: (change_pct * 10.0).round() / 10.0,
        }
    }

    let avg_cur = if cur_bills > 0 { (cur_total as f64 / cur_bills as f64) as i64 } else { 0 };
    let avg_prev = if prev_bills > 0 { (prev_total as f64 / prev_bills as f64) as i64 } else { 0 };

    Ok(ComparisonMetricsReport {
        sales: delta(cur_total, prev_total),
        bills: delta(cur_bills, prev_bills),
        avg_bill_value: delta(avg_cur, avg_prev),
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_comparison_metrics(
    state: tauri::State<'_, AppState>,
    ref_date: String,
) -> AppResult<ComparisonMetricsReport> {
    ipc_auth::authorize_err("cmd_comparison_metrics", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(comparison_metrics(db, &ref_date)?)
}

// -----------------------------------------------------------------------------
// Inventory turnover — current stock value (qty × cost) for dashboard ratio.
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct InventoryTurnoverReport {
    pub stock_value_paise: i64,
}

pub fn inventory_turnover(db: &Db) -> Result<InventoryTurnoverReport, ReportsError> {
    db.with_conn(|c| -> Result<InventoryTurnoverReport, ReportsError> {
        let val: i64 = c.query_row(
            // No `qty > 0` filter: dropping negative rows inflates the value
            // exactly when the ledger is broken, and makes this disagree with
            // `stock_report.by_group`, which sums every row.
            "SELECT CAST(COALESCE(SUM(sb.qty * i.cost_paise), 0) AS INTEGER)
             FROM stock_balances sb
             JOIN items i ON sb.item_id = i.id",
            [],
            |r| r.get(0),
        )?;
        Ok(InventoryTurnoverReport {
            stock_value_paise: val,
        })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_inventory_turnover(
    state: tauri::State<'_, AppState>,
) -> AppResult<InventoryTurnoverReport> {
    ipc_auth::authorize_err("cmd_inventory_turnover", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(inventory_turnover(db)?)
}

// -----------------------------------------------------------------------------
// Receivable aging — outstanding grouped by days since oldest unpaid sale.
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct ReceivableAgingReport {
    pub bucket_0_30: i64,
    pub bucket_31_60: i64,
    pub bucket_61_90: i64,
    pub bucket_91_plus: i64,
    /// Owed by customers with no unpaid bill: only their opening balance is left.
    pub bucket_opening: i64,
}

pub fn receivable_aging(db: &Db) -> Result<ReceivableAgingReport, ReportsError> {
    // Same balance as the customer list, aged by the oldest bill still unpaid
    // after payments and credit settle it (`bill_paid`). A customer who owes
    // only their opening balance has no such bill and goes in its own bucket.
    let sql = format!(
        "{cte}, customer_balances AS (
            SELECT {outstanding} AS outstanding,
                   (SELECT MIN(s2.date)
                    FROM sales s2 JOIN bill_paid bp ON bp.sale_id = s2.id
                    WHERE s2.customer_id = c.id AND s2.status = 'final' AND s2.total > bp.paid)
                       AS oldest_unpaid_date
            FROM customers c
        ),
        bucketed AS (
            SELECT outstanding,
                   CAST(julianday(date('now', 'localtime')) - julianday(oldest_unpaid_date) AS INTEGER) AS days_old
            FROM customer_balances
            WHERE outstanding > 0
        )
        SELECT
            COALESCE(SUM(CASE WHEN days_old <= 30 THEN outstanding ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN days_old > 30 AND days_old <= 60 THEN outstanding ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN days_old > 60 AND days_old <= 90 THEN outstanding ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN days_old > 90 THEN outstanding ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN days_old IS NULL THEN outstanding ELSE 0 END), 0)
        FROM bucketed",
        cte = crate::commands::customers::bill_paid_cte(),
        outstanding = crate::commands::customers::OUTSTANDING_SQL,
    );
    db.with_conn(|c| -> Result<ReceivableAgingReport, ReportsError> {
        let row = c.query_row(&sql, [], |r| {
            Ok(ReceivableAgingReport {
                bucket_0_30: r.get(0)?,
                bucket_31_60: r.get(1)?,
                bucket_61_90: r.get(2)?,
                bucket_91_plus: r.get(3)?,
                bucket_opening: r.get(4)?,
            })
        })?;
        Ok(row)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_receivable_aging(
    state: tauri::State<'_, AppState>,
) -> AppResult<ReceivableAgingReport> {
    ipc_auth::authorize_err("cmd_receivable_aging", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(receivable_aging(db)?)
}

#[derive(Debug, Serialize)]
pub struct SalesReportSubgroup {
    pub customer_id: Option<i64>,
    pub customer_name: Option<String>,
    pub total: i64,
    pub sale_count: i64,
}

const SALES_REPORT_SUBGROUPS_SORT_WHITELIST: &[&str] =
    &["sale_date", "total", "customer_name"];

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_sales_report_subgroups_paged(
    state: tauri::State<'_, AppState>,
    query: ListQuery,
) -> AppResult<ListPage<SalesReportSubgroup>> {
    ipc_auth::authorize_err("cmd_list_sales_report_subgroups_paged", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let limit = query.limit.unwrap_or(25).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).max(0);
    let sort_field = sanitize_sort(
        query.sort_field.as_deref(),
        SALES_REPORT_SUBGROUPS_SORT_WHITELIST,
        "sale_date",
    );
    let sort_dir = sanitize_dir(query.sort_dir.as_deref());

    let sort_col = match sort_field.as_str() {
        "customer_name" => "COALESCE(c.name, '')",
        "total" => "SUM(s.total)",
        _ => "MAX(s.date)",
    };

    db.with_raw(|c| {
        let mut wheres: Vec<String> = vec!["s.status = 'final'".to_string()];
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        if let Some(d) = query.filters.get("from_date").and_then(|v| v.as_str()) {
            wheres.push("s.date >= ?".to_string());
            params.push(Box::new(d.to_string()));
        }
        if let Some(d) = query.filters.get("to_date").and_then(|v| v.as_str()) {
            wheres.push("s.date <= ?".to_string());
            params.push(Box::new(d.to_string()));
        }
        if let Some(cid) = query.filters.get("customer_id").and_then(|v| v.as_i64()) {
            wheres.push("s.customer_id = ?".to_string());
            params.push(Box::new(cid));
        }

        let where_suffix = format!(" WHERE {}", wheres.join(" AND "));
        let group_by = " GROUP BY s.customer_id";

        let order_by = format!(
            " ORDER BY {} {} LIMIT ? OFFSET ?",
            sort_col, sort_dir
        );
        params.push(Box::new(limit));
        params.push(Box::new(offset));

        let count_sql = format!(
            "SELECT COUNT(*) FROM (SELECT 1 FROM sales s LEFT JOIN customers c ON c.id = s.customer_id{} {})",
            where_suffix, group_by
        );
        let total: i64 = c
            .query_row(
                &count_sql,
                rusqlite::params_from_iter(params[..params.len() - 2].iter().map(|b| b.as_ref())),
                |r| r.get(0),
            )
            .unwrap_or(0);

        let rows_sql = format!(
            "SELECT s.customer_id, COALESCE(c.name, ''), SUM(s.total), COUNT(*) \
             FROM sales s LEFT JOIN customers c ON c.id = s.customer_id{}{}{}",
            where_suffix, group_by, order_by
        );
        let mut stmt = c.prepare(&rows_sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(params.iter().map(|b| b.as_ref())), |r| {
            Ok(SalesReportSubgroup {
                customer_id: r.get(0)?,
                customer_name: r.get::<_, String>(1)?.into(),
                total: r.get(2)?,
                sale_count: r.get(3)?,
            })
        })?;
        let rows: Vec<SalesReportSubgroup> = rows.collect::<Result<Vec<_>, _>>()?;
        Ok(ListPage { rows, total })
    })
}

// -----------------------------------------------------------------------------
// Unit tests.
// -----------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::sales::{self, CartLine, NewSale, PaymentSplit};

    fn seed(db: &Db) {
        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, is_active, created_at, updated_at) VALUES ('Owner','owner',X'00',X'00',6,1,0,0)",
                [],
            )?;
            c.execute(
                "INSERT INTO brands (name, is_active, created_at, updated_at) VALUES ('AsianPaints',1,0,0)",
                [],
            )?;
            c.execute(
                "INSERT INTO items (sku_code, barcode, name, brand_id, category, unit_code, unit_label, units_per_pack, retail_price_paise, cost_paise, is_active, sell_unit, sell_unit_id, min_stock, created_at, updated_at)
                 VALUES ('SK001','111','Red 4L',(SELECT id FROM brands WHERE name='AsianPaints' LIMIT 1),'Interior','L','Liter',1,10000,5000,1,'pcs',NULL,2,0,0)",
                [],
            )?;
            c.execute(
                "INSERT INTO items (sku_code, barcode, name, brand_id, category, unit_code, unit_label, units_per_pack, retail_price_paise, cost_paise, is_active, sell_unit, sell_unit_id, min_stock, created_at, updated_at)
                 VALUES ('SK002','222','Blue 4L',(SELECT id FROM brands WHERE name='AsianPaints' LIMIT 1),'Interior','L','Liter',1,15000,8000,1,'pcs',NULL,2,0,0)",
                [],
            )?;
            c.execute(
                "INSERT INTO customers (name, phone, opening_balance_paise, is_active, created_at, updated_at)
                 VALUES ('Walk-in Mr A', '9999000001', 0, 1, 0, 0)",
                [],
            )?;
            c.execute(
                "INSERT INTO customers (name, phone, opening_balance_paise, is_active, created_at, updated_at)
                 VALUES ('Credit Mr B', '9999000002', 0, 1, 0, 0)",
                [],
            )?;
            c.execute(
                "INSERT INTO customers (name, phone, opening_balance_paise, is_active, created_at, updated_at)
                 VALUES ('Zero Mr C', '9999000003', 0, 1, 0, 0)",
                [],
            )?;
            c.execute(
                "INSERT INTO vendors (name, opening_balance_paise, is_active, created_at, updated_at) VALUES ('Acme Paints', 0, 1, 0, 0)",
                [],
            )?;
            c.execute(
                "INSERT INTO locations (name, zone, is_default, is_active, created_at, updated_at) VALUES ('Main',NULL,1,1,0,0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    }

    fn sell(db: &Db, date: &str, amt: i64, mode: &str) -> i64 {
        bill(db, date, None, amt, &[(mode, amt)])
    }

    fn splits(modes: &[(&str, i64)]) -> Vec<PaymentSplit> {
        modes
            .iter()
            .map(|(mode, amount)| PaymentSplit { mode: (*mode).into(), amount: *amount })
            .collect()
    }

    /// A one-line bill of `amt`, paid by `modes` (the rest on credit).
    fn bill(db: &Db, date: &str, customer_id: Option<i64>, amt: i64, modes: &[(&str, i64)]) -> i64 {
        sales::create_final_bill(
            db,
            1,
            NewSale {
                customer_id,
                kind: "final".into(),
                date: Some(date.into()),
                bill_discount: 0,
                paid_amount: modes.iter().map(|m| m.1).sum(),
                payment_modes: splits(modes),
                validity_days: None,
                acknowledge_flag: false,
                lines: vec![CartLine {
                    kind: "item".into(),
                    item_id: Some(1),
                    formula_id: None,
                    display_name: None,
                    qty: 1.0,
                    price: amt,
                    unit_type: "pcs".into(),
                    line_discount: 0,
                    shade_note: None,
                }],
            },
        )
        .expect("sale")
    }

    #[test]
    fn daily_sales_aggregates_correctly() {
        // E53, E54, E55.
        let db = crate::db::Db::open_in_memory().expect("mem db");
        seed(&db);
        // Sales deduct stock; without a balance every `sell` fails InsufficientStock.
        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT INTO stock_balances (item_id, location_id, qty, last_movement_id, updated_at)
                 VALUES (1, 1, 10, NULL, 0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        let _ = sell(&db, "2026-06-19", 100, "cash");
        let _ = sell(&db, "2026-06-19", 200, "upi");
        let _ = sell(&db, "2026-06-20", 50, "cash");

        let report = daily_sales(&db, "2026-06-19", "2026-06-20").expect("report");
        assert_eq!(report.bill_count, 3);
        assert_eq!(report.grand_total, 350);
        assert_eq!(report.rows.len(), 2);

        let d1 = report.rows.iter().find(|r| r.date == "2026-06-19").unwrap();
        assert_eq!(d1.bill_count, 2);
        assert_eq!(d1.grand_total, 300);
        let d1_cash = d1.by_mode.iter().find(|m| m.mode == "cash").unwrap().amount;
        let d1_upi = d1.by_mode.iter().find(|m| m.mode == "upi").unwrap().amount;
        assert_eq!(d1_cash, 100);
        assert_eq!(d1_upi, 200);
    }

    /// Returns `refund` of the bill's only line on `date`, refunded by `modes`.
    fn return_on(db: &Db, sale_id: i64, date: &str, refund: i64, modes: &[(&str, i64)]) {
        let sale_item_id: i64 = db
            .with_conn(|c| {
                c.query_row("SELECT id FROM sale_items WHERE sale_id = ?1", params![sale_id], |r| r.get(0))
            })
            .expect("sale item");
        let customer_id: Option<i64> = db
            .with_conn(|c| {
                c.query_row("SELECT customer_id FROM sales WHERE id = ?1", params![sale_id], |r| r.get(0))
            })
            .expect("sale");
        sales::create_sale_return(
            db,
            1,
            sales::CreateSaleReturnPayload {
                sale_id,
                customer_id,
                date: Some(date.into()),
                reason: None,
                payment_modes: splits(modes),
                owner_pin: String::new(),
                lines: vec![sales::CreateSaleReturnLine {
                    sale_item_id,
                    item_id: Some(1),
                    qty: 1.0,
                    refund_paise: refund,
                    shade_note: None,
                }],
            },
        )
        .expect("return");
    }

    #[test]
    fn daily_sales_modes_plus_credit_equal_the_day_total() {
        // B19 and Q4: a return counts on the return date, as Close Day does,
        // and every day reconciles: Σ by_mode + credit_total = grand_total.
        let db = crate::db::Db::open_in_memory().expect("mem db");
        seed(&db);
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO stock_balances (item_id, location_id, qty, last_movement_id, updated_at)
                 VALUES (1, 1, 10, NULL, 0)",
                [],
            )
        })
        .unwrap();
        let cash_bill = bill(&db, "2026-06-19", None, 1000, &[("cash", 1000)]);
        let credit_bill = bill(&db, "2026-06-19", Some(2), 2000, &[("upi", 500)]);
        // Same-day cash refund.
        return_on(&db, cash_bill, "2026-06-19", 300, &[("cash", 300)]);
        // Later return on the part-credit bill: 200 paid out, 600 off the dues.
        return_on(&db, credit_bill, "2026-06-21", 800, &[("cash", 200), ("balance", 600)]);

        let report = daily_sales(&db, "2026-06-19", "2026-06-21").expect("report");
        for row in &report.rows {
            let modes: i64 = row.by_mode.iter().map(|m| m.amount).sum();
            assert_eq!(modes + row.credit_total, row.grand_total, "day {}", row.date);
            assert!(row.by_mode.iter().all(|m| m.mode != "balance"), "a dues refund is not a payment mode");
        }
        let day = |d: &str| report.rows.iter().find(|r| r.date == d).expect("row");
        let d1 = day("2026-06-19");
        assert_eq!((d1.bill_count, d1.grand_total, d1.credit_total), (2, 2700, 1500));
        let d3 = day("2026-06-21");
        assert_eq!((d3.bill_count, d3.grand_total, d3.credit_total), (0, -800, -600));
        assert_eq!(report.rows.len(), 2, "no row for a day with neither bills nor returns");
        // Over the whole range the report equals the bills as they stand now.
        assert_eq!(report.grand_total, 700 + 1200);
        assert_eq!(report.credit_total, 900);

        // The bill's own day alone keeps its original value.
        let first = daily_sales(&db, "2026-06-19", "2026-06-19").expect("report");
        assert_eq!(first.grand_total, 2700);
    }

    #[test]
    fn outstanding_excludes_zero_and_sums() {
        // E56.
        let db = crate::db::Db::open_in_memory().expect("mem db");
        seed(&db);
        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT INTO sales (no, customer_id, status, user_id, subtotal, bill_discount, total, paid_amount, created_at, updated_at)
                 VALUES ('INV-TEST-0001',2,'final',1,7500,0,7500,0,1736503200000,1736503200000)",
                [],
            )?;
            c.execute(
                "INSERT INTO customers (name, phone, opening_balance_paise, is_active, created_at, updated_at)
                 VALUES ('Heavy Mr D', '9999000004', 0, 1, 0, 0)",
                [],
            )?;
            c.execute(
                "INSERT INTO sales (no, customer_id, status, user_id, subtotal, bill_discount, total, paid_amount, created_at, updated_at)
                 VALUES ('INV-TEST-0002',4,'final',1,12000,0,12000,0,1736506800000,1736506800000)",
                [],
            )?;
            c.execute(
                "INSERT INTO purchases (purchase_number, vendor_id, location_id, total_paise, created_by, created_at, updated_at)
                 VALUES ('PINV-0001',1,1,5000,1,0,0)",
                [],
            )?;
            c.execute("UPDATE vendors SET phone = '9845012345' WHERE id = 1", [])?;
            Ok(())
        })
        .unwrap();

        let rep = outstanding_report(&db).expect("report");
        // Walk-in (id=1) and Zero Mr C (id=3) excluded.
        assert_eq!(rep.customers.len(), 2);
        assert_eq!(rep.customer_total, 7500 + 12000);
        // Sorted DESC by outstanding.
        assert_eq!(rep.customers[0].customer_id, 4);
        assert_eq!(rep.customers[1].customer_id, 2);
        // Vendors.
        assert_eq!(rep.vendors.len(), 1);
        assert_eq!(rep.vendor_total, 5000);
        assert_eq!(rep.vendors[0].phone.as_deref(), Some("9845012345"));
    }

    #[test]
    fn inventory_turnover_handles_fractional_qty() {
        // Regression for cmd_inventory_turnover: stock_balances.qty is REAL
        // after migration N12 (paint measured in mtr/kg). The original query
        // CAST(qty AS REAL) * cost_paise produces a REAL sum and fails
        // InvalidColumnType when read into i64.
        let db = crate::db::Db::open_in_memory().expect("mem db");
        seed(&db);
        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT INTO stock_balances (item_id, location_id, qty, last_movement_id, updated_at)
                 VALUES (2, 1, 2.5, NULL, 0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();

        let report = inventory_turnover(&db).expect("inventory_turnover must accept REAL qty");
        assert_eq!(report.stock_value_paise, 20_000);
    }

    #[test]
    fn expense_summary_reads_the_column_day_close_actually_writes() {
        // Both day_close inserts bind a literal 0 to `expenses_paise` and put
        // drawer cash-out in `cash_out_paise`. Summing the dead column reported
        // every shop's expenses as zero, overstating profit by the whole amount.
        let db = crate::db::Db::open_in_memory().expect("mem db");
        seed(&db);
        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT INTO day_close
                    (day, location_id, user_id, opening_cash_paise, cash_sales_paise,
                     card_sales_paise, upi_sales_paise, expenses_paise, closing_cash_paise,
                     created_at, updated_at, cash_in_paise, cash_out_paise)
                 VALUES ('2026-06-19', 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 200000)",
                [],
            )?;
            c.execute(
                "INSERT INTO day_close
                    (day, location_id, user_id, opening_cash_paise, cash_sales_paise,
                     card_sales_paise, upi_sales_paise, expenses_paise, closing_cash_paise,
                     created_at, updated_at, cash_in_paise, cash_out_paise)
                 VALUES ('2026-06-20', 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 100000)",
                [],
            )?;
            // Outside the range — must not be counted.
            c.execute(
                "INSERT INTO day_close
                    (day, location_id, user_id, opening_cash_paise, cash_sales_paise,
                     card_sales_paise, upi_sales_paise, expenses_paise, closing_cash_paise,
                     created_at, updated_at, cash_in_paise, cash_out_paise)
                 VALUES ('2026-07-01', 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 999900)",
                [],
            )?;
            // 06-20 closed, reopened, then closed again: the reopened row is superseded.
            c.execute(
                "INSERT INTO day_close
                    (day, location_id, user_id, opening_cash_paise, cash_sales_paise,
                     card_sales_paise, upi_sales_paise, expenses_paise, closing_cash_paise,
                     created_at, updated_at, cash_in_paise, cash_out_paise, reopened_at)
                 VALUES ('2026-06-20', 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 100000, 1)",
                [],
            )?;
            Ok(())
        })
        .unwrap();

        let rep = expense_summary(&db, "2026-06-19", "2026-06-20").expect("summary");
        assert_eq!(
            rep.grand_total, 300_000,
            "must sum cash_out_paise of live closes only"
        );
    }

    #[test]
    fn dashboard_sums_report_db_errors_instead_of_zero() {
        // One table per db, so each query's error path is checked on its own.
        for table in ["customer_payments", "vendor_payments", "day_close"] {
            let db = crate::db::Db::open_in_memory().expect("mem db");
            db.with_conn(|c| c.execute_batch(&format!("DROP TABLE {table};")))
                .unwrap();
            let failed = if table == "day_close" {
                expense_summary(&db, "2026-06-19", "2026-06-20").is_err()
            } else {
                payment_summary(&db, "2026-06-19", "2026-06-20").is_err()
            };
            assert!(failed, "dropping {table} must surface an error");
        }
    }

    #[test]
    fn a_return_counts_on_its_own_date_across_the_sales_report() {
        // Q4: the customer-type and brand cards and the dashboard's
        // today-vs-yesterday badge follow `daily_sales`.
        let db = crate::db::Db::open_in_memory().expect("mem db");
        seed(&db);
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO stock_balances (item_id, location_id, qty, last_movement_id, updated_at)
                 VALUES (1, 1, 10, NULL, 0)",
                [],
            )
        })
        .unwrap();
        let credit_bill = bill(&db, "2026-06-19", Some(2), 2000, &[("upi", 500)]);
        let _ = sell(&db, "2026-06-20", 500, "cash");
        return_on(&db, credit_bill, "2026-06-20", 800, &[("cash", 200), ("balance", 600)]);

        for (from, to) in [("2026-06-19", "2026-06-19"), ("2026-06-20", "2026-06-20"), ("2026-06-19", "2026-06-20")] {
            let net = daily_sales(&db, from, to).expect("daily").grand_total;
            let by_type: i64 = sales_breakdown(&db, from, to)
                .expect("breakdown")
                .by_customer_type
                .iter()
                .map(|t| t.total_value)
                .sum();
            assert_eq!(by_type, net, "{from}..{to}");
        }
        let brand = |from, to| {
            let rep = sales_breakdown(&db, from, to).expect("breakdown");
            let row = rep.by_brand.into_iter().find(|b| b.brand == "AsianPaints").expect("brand");
            (row.total_qty, row.total_value)
        };
        assert_eq!(brand("2026-06-19", "2026-06-19"), (1.0, 2000));
        assert_eq!(brand("2026-06-20", "2026-06-20"), (0.0, -300));

        // Today 500 sold − 800 returned; yesterday the bill's original 2000.
        let cmp = comparison_metrics(&db, "2026-06-20").expect("comparison");
        assert_eq!((cmp.sales.current, cmp.sales.previous), (-300, 2000));
        assert_eq!((cmp.bills.current, cmp.bills.previous), (1, 1));
    }

    #[test]
    fn sales_breakdown_rolls_up_every_bill_in_range() {
        // Replaces a browser-side join of `list_sales(from, to, 2000)` against
        // a 500-row `list_items()`, which bucketed everything it could not look
        // up as "Unbranded" with no warning.
        let db = crate::db::Db::open_in_memory().expect("mem db");
        seed(&db);
        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT INTO stock_balances (item_id, location_id, qty, last_movement_id, updated_at)
                 VALUES (1, 1, 10, NULL, 0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        let _ = sell(&db, "2026-06-19", 1000, "cash");
        let _ = sell(&db, "2026-06-20", 2500, "cash");
        // Out of range — must not appear.
        let _ = sell(&db, "2026-07-01", 7700, "cash");

        // A custom line (item_id NULL) on a typed customer: it has no brand, so
        // it belongs in "Unbranded" rather than being dropped from the total.
        db.with_conn(|c| -> anyhow::Result<()> {
            // 'Contractor' is seeded by the schema and `name` is unique while
            // active, so look the seeded row up rather than inserting it again.
            c.execute(
                "UPDATE customers SET customer_type_id = (SELECT id FROM customer_types WHERE name = 'Contractor') WHERE id = 2",
                [],
            )?;
            c.execute(
                "INSERT INTO sales (no, customer_id, date, status, user_id, subtotal, bill_discount, total, paid_amount, created_at, updated_at)
                 VALUES ('INV-BD-0001', 2, '2026-06-20', 'final', 1, 700, 0, 700, 700, 0, 0)",
                [],
            )?;
            let sale_id = c.last_insert_rowid();
            c.execute(
                "INSERT INTO sale_items (sale_id, kind, item_id, qty, price, unit_type, line_discount, line_order, created_at)
                 VALUES (?1, 'item', NULL, 1, 700, 'pcs', 0, 0, 0)",
                params![sale_id],
            )?;
            Ok(())
        })
        .unwrap();

        let rep = sales_breakdown(&db, "2026-06-19", "2026-06-20").expect("breakdown");

        let asian = rep
            .by_brand
            .iter()
            .find(|r| r.brand == "AsianPaints")
            .expect("AsianPaints row");
        assert_eq!(asian.total_value, 3500);
        assert_eq!(asian.total_qty, 2.0);
        let unbranded = rep
            .by_brand
            .iter()
            .find(|r| r.brand == "Unbranded")
            .expect("Unbranded row");
        assert_eq!(unbranded.total_value, 700);

        let walkin = rep
            .by_customer_type
            .iter()
            .find(|r| r.type_name == "Walk-in")
            .expect("Walk-in row");
        assert_eq!(walkin.bill_count, 2);
        assert_eq!(walkin.total_value, 3500);
        let contractor = rep
            .by_customer_type
            .iter()
            .find(|r| r.type_name == "Contractor")
            .expect("Contractor row");
        assert_eq!(contractor.bill_count, 1);
        assert_eq!(contractor.total_value, 700);
    }

    #[test]
    fn stock_groups_matches_stock_report_by_group() {
        // `cmd_stock_group_summary` exists so the dashboard stops pulling the
        // whole per-(item, location) ledger for this ~50-row rollup; the two
        // must never drift apart.
        let db = crate::db::Db::open_in_memory().expect("mem db");
        seed(&db);
        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT INTO stock_balances (item_id, location_id, qty, last_movement_id, updated_at)
                 VALUES (1, 1, 3, NULL, 0)",
                [],
            )?;
            c.execute(
                "INSERT INTO stock_balances (item_id, location_id, qty, last_movement_id, updated_at)
                 VALUES (2, 1, 2.5, NULL, 0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();

        let groups = stock_groups(&db).expect("groups");
        let full = stock_report(&db).expect("report");
        assert_eq!(groups.len(), full.by_group.len());
        for (a, b) in groups.iter().zip(full.by_group.iter()) {
            assert_eq!(a.group, b.group);
            assert_eq!(a.total_qty, b.total_qty);
            assert_eq!(a.total_retail_value, b.total_retail_value);
        }
        let asian = groups
            .iter()
            .find(|g| g.group == "AsianPaints")
            .expect("AsianPaints group");
        // 3 × ₹100.00 + 2.5 × ₹150.00
        assert_eq!(asian.total_retail_value, 3 * 10_000 + 37_500);
    }

    #[test]
    fn stock_report_lists_low_stock() {
        let db = crate::db::Db::open_in_memory().expect("mem db");
        seed(&db);
        // Add an inbound and a sale so stock_balances has rows.
        crate::commands::purchases::create_inward(
            &db,
            1,
            crate::commands::purchases::NewPurchase {
                vendor_id: Some(1),
                date: Some("2026-06-18".into()),
                notes: None,
                bill_number: None,
                allow_duplicate_bill: false,
                lines: vec![crate::commands::purchases::InwardLine {
                    item_id: 1,
                    qty: 2.0,
                    unit_type: "pcs".into(),
                    unit_price_paise: 5000,
                    location_id: 1,
                    ..Default::default()
                }],
            },
        )
        .expect("inward");
        // Sell 1 → qty = 1 (reorder_level 2 → low).
        let _ = sell(&db, "2026-06-19", 10000, "cash");
        let rep = stock_report(&db).expect("report");
        let item1 = rep
            .by_location
            .iter()
            .find(|r| r.item_id == 1)
            .expect("item1 row");
        assert_eq!(item1.qty, 1.0);
        assert_eq!(item1.unit, "pcs", "no sell unit set falls back to pcs");
        // Group row exists with brand AsianPaints.
        assert!(rep.by_group.iter().any(|g| g.group == "AsianPaints"));
    }

    #[test]
    fn stock_health_and_aging_are_zero_with_no_items() {
        // SUM over zero rows is NULL; both reports failed with
        // "Invalid column type Null" on a shop with no active items.
        let db = crate::db::Db::open_in_memory().expect("mem db");
        let h = stock_health_summary(&db).expect("health");
        assert_eq!((h.total_active_items, h.healthy_count, h.retail_value_paise), (0, 0, 0));
        let a = inventory_aging(&db).expect("aging");
        assert_eq!((a.bucket_0_30, a.bucket_91_plus), (0, 0));
    }

    #[test]
    fn receivable_aging_uses_bill_paid_and_splits_opening() {
        let db = crate::db::Db::open_in_memory().expect("mem db");
        seed(&db);
        db.with_conn(|c| -> anyhow::Result<()> {
            let bill = |no: &str, cust: i64, days: i64, total: i64, paid: i64| {
                c.execute(
                    "INSERT INTO sales (no, customer_id, date, status, subtotal, total, paid_amount, user_id)
                     VALUES (?1, ?2, date('now', 'localtime', ?3), 'final', ?4, ?4, ?5, 1)",
                    params![no, cust, format!("-{days} days"), total, paid],
                )
            };
            // A: an on-account payment settles the old bill, so A ages by the recent one.
            bill("A1", 1, 100, 20_000, 0)?;
            bill("A2", 1, 5, 7_000, 0)?;
            c.execute(
                "INSERT INTO customer_payments (customer_id, mode, amount_paise, created_at) VALUES (1, 'cash', 20000, 0)",
                [],
            )?;
            // B: the whole balance ages by the oldest unpaid bill.
            bill("B1", 2, 100, 20_000, 0)?;
            bill("B2", 2, 10, 10_000, 4_000)?;
            // C: opening balance only.
            c.execute("UPDATE customers SET opening_balance_paise = 5000 WHERE id = 3", [])?;
            Ok(())
        })
        .unwrap();
        let a = receivable_aging(&db).expect("aging");
        assert_eq!(
            (a.bucket_0_30, a.bucket_31_60, a.bucket_61_90, a.bucket_91_plus, a.bucket_opening),
            (7_000, 0, 0, 26_000, 5_000)
        );
    }

    #[test]
    fn dead_stock_reports_last_sale_and_stock_value_counts_negative_rows() {
        let db = crate::db::Db::open_in_memory().expect("mem db");
        seed(&db);
        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT INTO stock_balances (item_id, location_id, qty, last_movement_id, updated_at) VALUES (1, 1, 3, NULL, 0)",
                [],
            )?;
            c.execute(
                "INSERT INTO stock_balances (item_id, location_id, qty, last_movement_id, updated_at) VALUES (2, 1, 2, NULL, 0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        let _ = sell(&db, "2026-06-19", 10000, "cash");
        let _ = sell(&db, "2026-06-19", 10000, "cash");
        // Sold just now: not dead yet.
        assert!(dead_stock(&db, 60).unwrap().iter().all(|r| r.item_id != 1));

        // Movements are append-only, so age them by moving the cutoff to now.
        let last_ms: i64 = db
            .with_conn(|c| c.query_row("SELECT MAX(created_at) FROM stock_movements WHERE ref_kind = 'sale'", [], |r| r.get(0)))
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let dead = dead_stock(&db, 0).unwrap();
        let red = dead.iter().find(|r| r.item_id == 1).expect("item 1 dead");
        // Two sales must not double the on-hand qty.
        assert_eq!((red.current_qty, red.last_sale_ms), (1.0, Some(last_ms)));
        let blue = dead.iter().find(|r| r.item_id == 2).expect("item 2 dead");
        assert_eq!(blue.last_sale_ms, None);

        db.with_conn(|c| c.execute("UPDATE stock_balances SET qty = -1 WHERE item_id = 2", []))
            .unwrap();
        // 1 × ₹100 − 1 × ₹150: negative stock lowers the value.
        assert_eq!(stock_health_summary(&db).unwrap().retail_value_paise, 10_000 - 15_000);
    }
}
