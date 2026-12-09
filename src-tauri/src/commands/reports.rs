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
/// on the return date, as Close Day does (`day_close.rs`). A `balance`
/// refund pays nothing out: it lowers the credit, not a mode.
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
             )
             SELECT day, SUM(bills), SUM(gross), SUM(discount), SUM(credit) FROM (
                 SELECT s.date AS day, 1 AS bills,
                        s.total AS gross,
                        s.bill_discount + COALESCE((SELECT SUM(MIN(si.gross_paise,si.line_discount_paise))
                          FROM sale_items si WHERE si.sale_id=s.id),0) AS discount,
                        s.total - COALESCE((SELECT SUM(sp.amount_paise) FROM sale_payments sp WHERE sp.sale_id=s.id),0) AS credit
                 FROM sales s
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
    pub group_id: i64,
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
    pub group_id: i64,
    pub group: String,
    pub unit: String,
    pub total_qty: f64,
    pub total_retail_value: i64,
    pub unknown_retail_items: i64,
    pub variations: Vec<StockVariationRow>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StockVariationRow {
    pub item_id: i64,
    pub sku_code: String,
    pub name: String,
    pub unit: String,
    pub total_qty: f64,
    pub total_retail_value: Option<i64>,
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
    let mut stmt = c.prepare(&format!(
        "SELECT g.id,g.name,u.code,i.id,i.sku_code,i.variation_label,SUM(sb.qty),
                CASE WHEN NOT i.is_unpriced THEN COALESCE(i.retail_rate_override_milli,{axis},g.retail_rate_milli) END
         FROM stock_balances sb JOIN items i ON i.id=sb.item_id JOIN item_groups g ON g.id=i.group_id
         JOIN units u ON u.id=g.stock_unit_id GROUP BY i.id ORDER BY g.name,g.id,i.variation_label,i.id",
        axis=super::item_groups::AXIS_RATE,
    ))?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, f64>(6)?,
            r.get::<_, Option<i64>>(7)?,
        ))
    })?;
    let mut groups: Vec<StockGroupRow> = Vec::new();
    for row in rows {
        let (id, name, unit, item_id, sku_code, variation, qty, rate) = row?;
        if groups.last().map(|g| g.group_id) != Some(id) {
            groups.push(StockGroupRow {
                group_id: id,
                group: name,
                unit: unit.clone(),
                total_qty: 0.0,
                total_retail_value: 0,
                unknown_retail_items: 0,
                variations: Vec::new(),
            });
        }
        let Some(group) = groups.last_mut() else {
            continue;
        };
        let value = rate.map(|r| (qty * r as f64 / 1000.0).round() as i64);
        group.total_qty += qty;
        group.total_retail_value += value.unwrap_or(0);
        group.unknown_retail_items += i64::from(value.is_none() && qty != 0.0);
        group.variations.push(StockVariationRow {
            item_id,
            sku_code,
            name: variation,
            unit,
            total_qty: qty,
            total_retail_value: value,
        });
    }
    Ok(groups)
}

pub fn stock_groups(db: &Db) -> Result<Vec<StockGroupRow>, ReportsError> {
    db.with_conn(stock_groups_query)
}

pub fn stock_report(db: &Db) -> Result<StockReport, ReportsError> {
    db.with_conn(|c| -> Result<StockReport, ReportsError> {
        let mut by_location: Vec<StockRow> = Vec::new();
        {
            let mut stmt = c.prepare(
                "SELECT sb.item_id, i.sku_code,
                        COALESCE(b.name || ' · ', '') || g.name || CASE WHEN i.is_default_variation THEN '' ELSE ' · ' || i.variation_label END,
                        sb.location_id, l.name, sb.qty,i.min_stock*COALESCE(i.measure,1),su.code,g.id
                 FROM stock_balances sb
                 JOIN items i ON i.id = sb.item_id
                 JOIN item_groups g ON g.id=i.group_id
                 LEFT JOIN brands b ON b.id = g.brand_id
                 JOIN locations l ON l.id = sb.location_id
                 JOIN units su ON su.id = g.stock_unit_id
                 ORDER BY 3, l.name",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(StockRow {
                    item_id: r.get(0)?,
                    group_id: r.get(8)?,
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
pub fn cmd_stock_group_summary(state: tauri::State<'_, AppState>) -> AppResult<Vec<StockGroupRow>> {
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
// These used to be computed in the browser from a 2000-bill sales list
// joined against `list_items()` / `list_customers()`, both row-capped: past a
// few thousand bills or 500 items the cards silently reported a fraction of the
// range and bucketed the rest as "Unbranded" / "Walk-in". Rolling up in SQL
// removes both caps and the 2001-query N+1 that fetching the bills required.
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct BrandSalesRow {
    pub brand: String,
    pub total_qty: Option<f64>,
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
    pub by_group: Vec<SalesGroupRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin: Option<SalesMargin>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SalesGroupRow {
    pub group_id: Option<i64>,
    pub group: String,
    pub unit: Option<String>,
    pub total_qty: Option<f64>,
    pub total_value: i64,
    pub variations: Vec<TopItemRow>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct SalesMargin {
    pub unknown_cost_lines: i64,
    pub unknown_cost_net_paise: i64,
    pub known_cost_paise: i64,
    pub known_cost_net_paise: i64,
}

pub(super) const SALE_LINE_EVENTS: &str = "WITH line_events AS (
    SELECT si.id line_id,si.item_id,si.basis_unit_id,si.basis_unit_code,
           si.basis_qty qty,si.net_paise value FROM sale_items si JOIN sales s ON s.id=si.sale_id
     WHERE s.status='final' AND s.date BETWEEN ?1 AND ?2
    UNION ALL
    SELECT si.id,si.item_id,rl.basis_unit_id,rl.basis_unit_code,-rl.basis_qty,-rl.refund_total_paise
      FROM sale_return_lines rl JOIN sale_returns sr ON sr.id=rl.sale_return_id
      JOIN sales s ON s.id=sr.sale_id JOIN sale_items si ON si.id=rl.sale_item_id
     WHERE s.status='final' AND sr.date BETWEEN ?1 AND ?2
)";

pub fn sales_breakdown(
    db: &Db,
    from_date: &str,
    to_date: &str,
) -> Result<SalesBreakdown, ReportsError> {
    sales_breakdown_for(db, from_date, to_date, false)
}

fn sales_breakdown_for(
    db: &Db,
    from_date: &str,
    to_date: &str,
    owner: bool,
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
            // Unverified legacy amounts cannot be attributed to a brand.
            let mut stmt = c.prepare(&format!(
                "{SALE_LINE_EVENTS}
                 SELECT COALESCE(NULLIF(b.name, ''), 'Unbranded') AS brand,
                        CASE WHEN COUNT(DISTINCT x.basis_unit_id)=1 THEN SUM(x.qty) END AS total_qty,
                        SUM(x.value) AS total_value
                 FROM line_events x
                 LEFT JOIN items i ON i.id = x.item_id
                 LEFT JOIN item_groups g ON g.id=i.group_id
                 LEFT JOIN brands b ON b.id = g.brand_id
                 GROUP BY b.id, brand
                 ORDER BY total_value DESC, brand",
            ))?;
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
            // Bills and returns contribute on their respective accounting dates.
            let mut stmt = c.prepare(
                "SELECT COALESCE(NULLIF(t.name, ''), 'Walk-in') AS type_name,
                        SUM(x.bills) AS bill_count,
                        CAST(COALESCE(SUM(x.value), 0) AS INTEGER) AS total_value
                 FROM (
                     SELECT s.customer_id, 1 AS bills, s.total AS value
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

        let by_group = sale_groups(c,from_date,to_date)?;
        let margin = owner.then(|| sales_margin(c,from_date,to_date)).transpose()?;
        Ok(SalesBreakdown {
            by_brand,
            by_customer_type,
            by_group,
            margin,
        })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_sales_breakdown(
    state: tauri::State<'_, AppState>,
    from_date: String,
    to_date: String,
) -> AppResult<SalesBreakdown> {
    let user = crate::session::require_auth("cmd_sales_breakdown", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(sales_breakdown_for(
        db,
        &from_date,
        &to_date,
        user.is_owner(),
    )?)
}

fn sale_groups(
    c: &rusqlite::Connection,
    from: &str,
    to: &str,
) -> Result<Vec<SalesGroupRow>, ReportsError> {
    let mut stmt=c.prepare(&format!("{SALE_LINE_EVENTS}
        SELECT g.id,COALESCE(g.name,'Non-inventory'),x.basis_unit_id,MIN(x.basis_unit_code),i.id,
               COALESCE(i.variation_label,''),SUM(x.qty),SUM(x.value)
        FROM line_events x LEFT JOIN items i ON i.id=x.item_id LEFT JOIN item_groups g ON g.id=i.group_id
        GROUP BY g.id,x.basis_unit_id,i.id ORDER BY g.name,g.id,x.basis_unit_id,i.variation_label,i.id"))?;
    let mut rows = stmt.query(params![from, to])?;
    let mut groups: Vec<SalesGroupRow> = Vec::new();
    let mut last_key = None;
    while let Some(r) = rows.next()? {
        let id = r.get::<_, Option<i64>>(0)?;
        let unit_id = r.get::<_, i64>(2)?;
        let key = (id, unit_id);
        if last_key != Some(key) {
            groups.push(SalesGroupRow {
                group_id: id,
                group: r.get(1)?,
                unit: Some(r.get(3)?),
                total_qty: Some(0.0),
                total_value: 0,
                variations: Vec::new(),
            });
            last_key = Some(key);
        }
        if let Some(g) = groups.last_mut() {
            let qty = r.get::<_, f64>(6)?;
            let val = r.get::<_, i64>(7)?;
            g.total_qty = g.total_qty.map(|q| q + qty);
            g.total_value += val;
            if let Some(item_id) = r.get(4)? {
                g.variations.push(TopItemRow {
                    item_id,
                    name: r.get(5)?,
                    total_qty: qty,
                    total_value: val,
                });
            }
        }
    }
    Ok(groups)
}

fn sales_margin(
    c: &rusqlite::Connection,
    from: &str,
    to: &str,
) -> Result<SalesMargin, ReportsError> {
    use crate::commands::sales::{pricing::qty_milli, return_sale::prorate};
    let mut stmt=c.prepare(&format!("{SALE_LINE_EVENTS},
       returned AS (
          SELECT rl.sale_item_id,rl.basis_qty,sr.date,
            COALESCE(SUM(CAST(round(rl.basis_qty*1000) AS INTEGER)) OVER
              (PARTITION BY rl.sale_item_id ORDER BY rl.id ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING),0) prior
          FROM sale_return_lines rl JOIN sale_returns sr ON sr.id=rl.sale_return_id
          WHERE EXISTS(SELECT 1 FROM line_events x WHERE x.line_id=rl.sale_item_id)
       )
       SELECT si.id,si.basis_qty,si.cost_total_paise,totals.net,
          CASE WHEN s.date BETWEEN ?1 AND ?2 THEN si.cost_total_paise ELSE 0 END,
          r.basis_qty,r.prior
       FROM (SELECT line_id,SUM(value) net FROM line_events GROUP BY line_id) totals
       JOIN sale_items si ON si.id=totals.line_id JOIN sales s ON s.id=si.sale_id
       LEFT JOIN returned r ON r.sale_item_id=si.id AND r.date BETWEEN ?1 AND ?2
       ORDER BY si.id"))?;
    let mut rows = stmt.query(params![from, to])?;
    let mut margin = SalesMargin::default();
    let mut seen = None;
    while let Some(r) = rows.next()? {
        let id = r.get::<_, i64>(0)?;
        let sold = qty_milli(r.get(1)?).unwrap_or(0);
        let cost = r.get::<_, Option<i64>>(2)?;
        if seen != Some(id) {
            let net = r.get::<_, i64>(3)?;
            if cost.is_some() && sold > 0 {
                margin.known_cost_net_paise += net;
                margin.known_cost_paise += r.get::<_, Option<i64>>(4)?.unwrap_or(0);
            } else {
                margin.unknown_cost_lines += 1;
                margin.unknown_cost_net_paise += net;
            }
            seen = Some(id);
        }
        if let (Some(cost), Some(qty), Some(prior)) = (
            cost,
            r.get::<_, Option<f64>>(5)?,
            r.get::<_, Option<i64>>(6)?,
        ) {
            let through = prior + qty_milli(qty).unwrap_or(0);
            margin.known_cost_paise -= prorate(cost, through, sold) - prorate(cost, prior, sold);
        }
    }
    Ok(margin)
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
            "SELECT date(COALESCE(bill_date,received_at)/1000, 'unixepoch', 'localtime') AS day,
                    COALESCE(SUM(total_paise), 0) AS total
             FROM purchases
             WHERE status='finalized' AND receipt_kind='purchase'
               AND COALESCE(bill_date,received_at) >= ?1 AND COALESCE(bill_date,received_at) < ?2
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
pub struct PhysicalReceiptRow {
    pub purchase_id: i64,
    pub purchase_number: String,
    pub group_id: i64,
    pub group_name: String,
    pub item_id: i64,
    pub variation_label: String,
    pub location_id: i64,
    pub location_name: String,
    pub basis_unit_id: i64,
    pub basis_unit_code: String,
    pub basis_unit_label: String,
    /// Positive for receipts, negative for reversal movements.
    pub basis_qty: f64,
    pub movement_kind: &'static str,
    pub created_at: i64,
}

pub fn physical_receipt_report(
    db: &Db,
    from: &str,
    to: &str,
) -> AppResult<Vec<PhysicalReceiptRow>> {
    let date = |s: &str| {
        chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
            .ok()
            .filter(|d| d.format("%Y-%m-%d").to_string() == s)
    };
    if !matches!((date(from),date(to)),(Some(a),Some(b)) if a<=b) {
        return Err(AppError::Validation(
            "Choose a valid report date range".into(),
        ));
    }
    db.with_raw(|c| {
        let result = (|| -> rusqlite::Result<Vec<_>> {
            let mut stmt=c.prepare(
                "WITH movements AS (
                     SELECT p.id purchase_id,p.location_id,pi.item_id,pi.basis_unit_id,pi.basis_unit_code,
                            pi.basis_unit_label,pi.basis_qty,0 reversed,p.received_at at
                       FROM purchase_items pi JOIN purchases p ON p.id=pi.purchase_id
                      WHERE p.received_at IS NOT NULL
                     UNION ALL
                     SELECT p.id,sm.location_id,sm.item_id,sm.basis_unit_id,pi.basis_unit_code,
                            pi.basis_unit_label,sm.qty,1,sm.created_at
                       FROM stock_movements sm JOIN purchases p ON p.id=sm.ref_id
                       JOIN purchase_items pi ON pi.purchase_id=p.id AND pi.item_id=sm.item_id
                      WHERE sm.ref_kind='purchase' AND sm.qty<0 AND p.status='cancelled'
                            AND sm.created_at=p.voided_at AND sm.basis_unit_id=pi.basis_unit_id
                )
                SELECT m.purchase_id,p.purchase_number,g.id,g.name,m.item_id,i.variation_label,m.location_id,l.name,
                       m.basis_unit_id,m.basis_unit_code,m.basis_unit_label,m.basis_qty,m.reversed,m.at
                  FROM movements m JOIN purchases p ON p.id=m.purchase_id JOIN locations l ON l.id=m.location_id
                  JOIN items i ON i.id=m.item_id JOIN item_groups g ON g.id=i.group_id
                 WHERE date(m.at/1000.0,'unixepoch','localtime') BETWEEN ?1 AND ?2
                 ORDER BY m.at,m.purchase_id,m.reversed,m.item_id",
            )?;
            let rows=stmt.query_map(params![from,to],|r| Ok(PhysicalReceiptRow{
                purchase_id:r.get(0)?,purchase_number:r.get(1)?,group_id:r.get(2)?,group_name:r.get(3)?,
                item_id:r.get(4)?,variation_label:r.get(5)?,location_id:r.get(6)?,location_name:r.get(7)?,
                basis_unit_id:r.get(8)?,basis_unit_code:r.get(9)?,basis_unit_label:r.get(10)?,basis_qty:r.get(11)?,
                movement_kind:if r.get::<_,bool>(12)? {"reversal"} else {"receipt"},created_at:r.get(13)?,
            }))?;
            rows.collect()
        })();
        result.map_err(|_|AppError::Internal("Could not load the physical receipt report".into()))
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_physical_receipt_report(
    state: tauri::State<'_, AppState>,
    from_date: String,
    to_date: String,
) -> AppResult<Vec<PhysicalReceiptRow>> {
    crate::session::require_auth("cmd_physical_receipt_report", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    physical_receipt_report(
        guard.as_ref().ok_or(AppError::NotUnlocked)?,
        &from_date,
        &to_date,
    )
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
        let mut stmt = c.prepare(&format!(
            "{SALE_LINE_EVENTS}
             SELECT i.id,COALESCE(b.name || ' · ', '') || g.name ||
                     CASE WHEN i.is_default_variation THEN '' ELSE ' · ' || i.variation_label END,
                    SUM(x.qty),SUM(x.value)
             FROM line_events x JOIN items i ON i.id=x.item_id JOIN item_groups g ON g.id=i.group_id
             LEFT JOIN brands b ON b.id=g.brand_id GROUP BY i.id
             ORDER BY SUM(x.value) DESC,i.id LIMIT ?3",
        ))?;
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
            "SELECT x.customer_id, COALESCE(c.name, 'Walk-in') AS name,
                    SUM(x.value) AS total_value,SUM(x.bills) AS bill_count
             FROM (SELECT customer_id,total value,1 bills FROM sales WHERE status='final' AND date BETWEEN ?1 AND ?2
                   UNION ALL SELECT s.customer_id,-r.refund_total_paise,0 FROM sale_returns r JOIN sales s ON s.id=r.sale_id
                        WHERE s.status='final' AND r.date BETWEEN ?1 AND ?2) x
             LEFT JOIN customers c ON c.id=x.customer_id
             GROUP BY x.customer_id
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
            "SELECT pi.item_id, COALESCE(b.name || ' · ', '') || g.name ||
                     CASE WHEN i.is_default_variation THEN '' ELSE ' · ' || i.variation_label END,
                    SUM(pi.basis_qty) AS total_qty, SUM(pi.net_paise) AS total_value
             FROM purchase_items pi
             JOIN purchases p ON p.id = pi.purchase_id
             JOIN items i ON i.id = pi.item_id
             JOIN item_groups g ON g.id=i.group_id
             LEFT JOIN brands b ON b.id = g.brand_id
             WHERE p.status='finalized' AND p.receipt_kind='purchase' AND pi.cost_known
               AND COALESCE(p.bill_date,p.received_at) >= ?1 AND COALESCE(p.bill_date,p.received_at) < ?2
             GROUP BY pi.item_id
             ORDER BY total_value DESC,pi.item_id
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
             WHERE p.status='finalized' AND p.receipt_kind='purchase'
               AND COALESCE(p.bill_date,p.received_at) >= ?1 AND COALESCE(p.bill_date,p.received_at) < ?2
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retail_value_paise: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unknown_retail_items: Option<i64>,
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
    stock_health_for(db, true)
}

fn stock_health_for(db: &Db, owner: bool) -> Result<StockHealthSummary, ReportsError> {
    let low = stock_low_sql("total_qty", "min_stock");
    let retail = if owner {
        format!("CASE WHEN NOT i.is_unpriced THEN COALESCE(i.retail_rate_override_milli,{},g.retail_rate_milli) END",
            super::item_groups::AXIS_RATE)
    } else {
        "NULL".into()
    };
    db.with_conn(|c| -> Result<StockHealthSummary, ReportsError> {
        let row = c.query_row(
            &format!("SELECT
                COUNT(*) AS total_active_items,
                COALESCE(SUM(CASE WHEN total_qty > 0 AND NOT {low} THEN 1 ELSE 0 END), 0) AS healthy_count,
                COALESCE(SUM(CASE WHEN {low} THEN 1 ELSE 0 END), 0) AS low_count,
                COALESCE(SUM(CASE WHEN total_qty = 0 THEN 1 ELSE 0 END), 0) AS zero_count,
                COALESCE(SUM(CASE WHEN total_qty < 0 THEN 1 ELSE 0 END), 0) AS negative_count,
                CASE WHEN ?1 THEN COALESCE(SUM(CAST(ROUND(total_qty * retail_milli / 1000.0) AS INTEGER)),0) END,
                CASE WHEN ?1 THEN COUNT(CASE WHEN retail_milli IS NULL AND total_qty<>0 THEN 1 END) END
             FROM (
                SELECT i.id, i.min_stock*COALESCE(i.measure,1) AS min_stock, {retail} AS retail_milli,
                       COALESCE(SUM(sb.qty), 0) AS total_qty
                FROM items i
                JOIN item_groups g ON g.id=i.group_id
                LEFT JOIN stock_balances sb ON sb.item_id = i.id
                WHERE i.is_active AND g.is_active
                GROUP BY i.id
             )"),
            [owner],
            |r| {
                Ok(StockHealthSummary {
                    total_active_items: r.get(0)?,
                    healthy_count: r.get(1)?,
                    low_count: r.get(2)?,
                    zero_count: r.get(3)?,
                    negative_count: r.get(4)?,
                    retail_value_paise: r.get(5)?,
                    unknown_retail_items: r.get(6)?,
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
    let user = crate::session::require_auth("cmd_stock_health_summary", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(stock_health_for(db, user.is_owner())?)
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
            "SELECT i.id,COALESCE(b.name || ' · ', '') || g.name ||
                     CASE WHEN i.is_default_variation THEN '' ELSE ' · ' || i.variation_label END,
                    COALESCE(SUM(sb.qty), 0) AS current_qty,
                    (SELECT MAX(sm.created_at) FROM stock_movements sm
                     WHERE sm.item_id = i.id AND sm.ref_kind = 'sale') AS last_sale_ms
             FROM items i
             JOIN item_groups g ON g.id=i.group_id
             LEFT JOIN brands b ON b.id = g.brand_id
             LEFT JOIN stock_balances sb ON sb.item_id = i.id
             WHERE i.is_active AND g.is_active AND i.created_at <= ?1
             GROUP BY i.id
             HAVING current_qty > 0 AND (last_sale_ms IS NULL OR last_sale_ms < ?1)
             ORDER BY 2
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
                 WHERE reversed_at IS NULL AND created_at >= ?1 AND created_at < ?2",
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

pub fn comparison_metrics(
    db: &Db,
    ref_date: &str,
) -> Result<ComparisonMetricsReport, ReportsError> {
    let (cur_total, cur_bills) = sum_sales(db, ref_date)?;
    let prev_date: String = db.with_conn(|c| -> Result<String, ReportsError> {
        c.query_row("SELECT date(?1, '-1 day')", params![ref_date], |r| r.get(0))
            .map_err(ReportsError::from)
    })?;
    let (prev_total, prev_bills) = sum_sales(db, &prev_date)?;

    fn delta(current: i64, previous: i64) -> ComparisonMetric {
        let change_pct = if previous == 0 {
            if current == 0 {
                0.0
            } else {
                100.0
            }
        } else {
            ((current as f64 - previous as f64) / previous as f64) * 100.0
        };
        ComparisonMetric {
            current,
            previous,
            change_pct: (change_pct * 10.0).round() / 10.0,
        }
    }

    let avg_cur = if cur_bills > 0 {
        (cur_total as f64 / cur_bills as f64) as i64
    } else {
        0
    };
    let avg_prev = if prev_bills > 0 {
        (prev_total as f64 / prev_bills as f64) as i64
    } else {
        0
    };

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
    pub unknown_cost_items: i64,
}

pub fn inventory_turnover(db: &Db) -> Result<InventoryTurnoverReport, ReportsError> {
    db.with_conn(|c| -> Result<InventoryTurnoverReport, ReportsError> {
        let (val,unknown): (i64,i64) = c.query_row(
            // No `qty > 0` filter: dropping negative rows inflates the value
            // exactly when the ledger is broken, and makes this disagree with
            // `stock_report.by_group`, which sums every row.
            "SELECT COALESCE(SUM(CAST(ROUND(qty * cost / 1000.0) AS INTEGER)),0),
                    COUNT(CASE WHEN qty<>0 AND cost IS NULL THEN 1 END)
             FROM (SELECT SUM(sb.qty) qty,COALESCE(i.cost_rate_override_milli,
                     CASE WHEN NOT i.is_unpriced THEN g.cost_rate_milli END) AS cost
                   FROM stock_balances sb JOIN items i ON sb.item_id=i.id JOIN item_groups g ON g.id=i.group_id
                   GROUP BY i.id)",
            [],
            |r| Ok((r.get(0)?,r.get(1)?)),
        )?;
        Ok(InventoryTurnoverReport {
            stock_value_paise: val,
            unknown_cost_items: unknown,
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
                    WHERE s2.customer_id = c.id AND bp.net_total > bp.paid)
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
pub fn cmd_receivable_aging(state: tauri::State<'_, AppState>) -> AppResult<ReceivableAgingReport> {
    ipc_auth::authorize_err("cmd_receivable_aging", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(receivable_aging(db)?)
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
            c.execute_batch(
                "INSERT INTO categories(name,created_at,updated_at) VALUES ('Interior',0,0);
                 INSERT INTO item_groups(name,brand_id,category_id,stock_unit_id,sell_unit_id,price_basis,created_at,updated_at)
                 SELECT 'Paint',(SELECT id FROM brands WHERE name='AsianPaints'),(SELECT id FROM categories WHERE name='Interior'),
                     id,id,'per_unit',0,0 FROM units WHERE code='pc';
                 INSERT INTO item_group_axes(group_id,name,position,created_at,updated_at) VALUES (1,'Shade',1,0,0);
                 INSERT INTO item_group_axis_values(axis_id,value,position,created_at,updated_at)
                     VALUES (1,'Red',1,0,0),(1,'Blue',2,0,0);
                 INSERT INTO items(group_id,sku_code,barcode,variation_label,combination_key,retail_rate_override_milli,
                     retail_price_paise,cost_rate_override_milli,cost_paise,min_stock,created_at,updated_at)
                 VALUES (1,'SK001','111','Red 4L','[[1,1]]',10000000,10000,5000000,5000,2,0,0),
                        (1,'SK002','222','Blue 4L','[[1,2]]',15000000,15000,8000000,8000,2,0,0);
                 INSERT INTO item_variation_values(item_id,axis_id,axis_value_id) VALUES (1,1,1),(2,1,2);",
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
            .map(|(mode, amount)| PaymentSplit {
                mode: (*mode).into(),
                amount: *amount,
            })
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
                    rate_milli_paise: Some(amt * 1000),
                    rate_basis: Some("per_basis".into()),
                    explicit_rate: true,
                    unit_type: "pc".into(),
                    line_discount: 0,
                    shade_note: None,
                    ..CartLine::default()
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
                c.query_row(
                    "SELECT id FROM sale_items WHERE sale_id = ?1",
                    params![sale_id],
                    |r| r.get(0),
                )
            })
            .expect("sale item");
        let customer_id: Option<i64> = db
            .with_conn(|c| {
                c.query_row(
                    "SELECT customer_id FROM sales WHERE id = ?1",
                    params![sale_id],
                    |r| r.get(0),
                )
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
                    refund_paise: 0,
                    refund_line_paise: Some(refund),
                    shade_note: None,
                    entered_unit_id: None,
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
        return_on(
            &db,
            credit_bill,
            "2026-06-21",
            800,
            &[("cash", 200), ("balance", 600)],
        );

        let report = daily_sales(&db, "2026-06-19", "2026-06-21").expect("report");
        for row in &report.rows {
            let modes: i64 = row.by_mode.iter().map(|m| m.amount).sum();
            assert_eq!(
                modes + row.credit_total,
                row.grand_total,
                "day {}",
                row.date
            );
            assert!(
                row.by_mode.iter().all(|m| m.mode != "balance"),
                "a dues refund is not a payment mode"
            );
        }
        let day = |d: &str| report.rows.iter().find(|r| r.date == d).expect("row");
        let d1 = day("2026-06-19");
        assert_eq!(
            (d1.bill_count, d1.grand_total, d1.credit_total),
            (2, 2700, 1500)
        );
        let d3 = day("2026-06-21");
        assert_eq!(
            (d3.bill_count, d3.grand_total, d3.credit_total),
            (0, -800, -600)
        );
        assert_eq!(
            report.rows.len(),
            2,
            "no row for a day with neither bills nor returns"
        );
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
                 VALUES ('INV-TEST-0001',2,'held',1,7500,0,7500,0,1736503200000,1736503200000)",
                [],
            )?;
            c.execute(
                "INSERT INTO customers (name, phone, opening_balance_paise, is_active, created_at, updated_at)
                 VALUES ('Heavy Mr D', '9999000004', 0, 1, 0, 0)",
                [],
            )?;
            c.execute(
                "INSERT INTO sales (no, customer_id, status, user_id, subtotal, bill_discount, total, paid_amount, created_at, updated_at)
                 VALUES ('INV-TEST-0002',4,'held',1,12000,0,12000,0,1736506800000,1736506800000)",
                [],
            )?;
            sales::test_fixtures::seal_fixture(c,1)?;
            sales::test_fixtures::seal_fixture(c,2)?;
            c.execute("UPDATE vendors SET phone = '9845012345' WHERE id = 1", [])?;
            Ok(())
        })
        .unwrap();
        crate::commands::purchases::tests::priced_paint(
            &db,
            1,
            5000,
            Some("Report outstanding"),
            "2026-06-19",
        );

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
        return_on(
            &db,
            credit_bill,
            "2026-06-20",
            800,
            &[("cash", 200), ("balance", 600)],
        );

        for (from, to) in [
            ("2026-06-19", "2026-06-19"),
            ("2026-06-20", "2026-06-20"),
            ("2026-06-19", "2026-06-20"),
        ] {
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
            let row = rep
                .by_brand
                .into_iter()
                .find(|b| b.brand == "AsianPaints")
                .expect("brand");
            (row.total_qty, row.total_value)
        };
        assert_eq!(brand("2026-06-19", "2026-06-19"), (Some(1.0), 2000));
        assert_eq!(brand("2026-06-20", "2026-06-20"), (Some(0.0), -300));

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
                 VALUES ('INV-BD-0001', 2, '2026-06-20', 'held', 1, 700, 0, 700, 700, 0, 0)",
                [],
            )?;
            let sale_id = c.last_insert_rowid();
            sales::test_fixtures::seal_fixture(c,sale_id)?;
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
        assert_eq!(asian.total_qty, Some(2.0));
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
            .find(|g| g.group == "Paint")
            .expect("Paint group");
        // 3 × ₹100.00 + 2.5 × ₹150.00
        assert_eq!(asian.total_retail_value, 3 * 10_000 + 37_500);
        assert_eq!(
            asian.variations.iter().map(|v| v.total_qty).sum::<f64>(),
            asian.total_qty
        );
        assert_eq!(
            asian
                .variations
                .iter()
                .filter_map(|v| v.total_retail_value)
                .sum::<i64>(),
            asian.total_retail_value
        );
    }

    #[test]
    fn measured_valuation_uses_basis_rate_not_sheet_cache() {
        let db = crate::commands::purchases::tests::seeded_db();
        db.with_raw(|c|c.execute_batch("UPDATE item_groups SET retail_rate_milli=6000000,cost_rate_milli=4000000 WHERE id=2;
            UPDATE items SET retail_price_paise=192000,cost_paise=128000,min_stock=2 WHERE id=2;
            INSERT INTO stock_balances(item_id,location_id,qty,updated_at) VALUES(2,1,64,0);")).unwrap();
        let stock = stock_report(&db).unwrap();
        let group = stock.by_group.iter().find(|g| g.group_id == 2).unwrap();
        assert_eq!(
            (
                group.unit.as_str(),
                group.total_qty,
                group.total_retail_value
            ),
            ("sqft", 64.0, 384_000)
        );
        assert_eq!(group.variations[0].total_retail_value, Some(384_000));
        assert_eq!(
            stock_health_summary(&db).unwrap().retail_value_paise,
            Some(384_000)
        );
        assert_eq!(
            stock_health_for(&db, false).unwrap().retail_value_paise,
            None
        );
        assert_eq!(inventory_turnover(&db).unwrap().stock_value_paise, 256_000);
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
                location_id: 1,
                receipt_kind: crate::commands::purchases::ReceiptKind::Purchase,
                date: Some("2026-06-18".into()),
                notes: None,
                bill_number: None,
                vendor_preference: None,
                lines: vec![crate::commands::purchases::InwardLine {
                    item_id: 1,
                    qty: 2.0,
                    entered_unit_id: db
                        .with_raw(|c| {
                            c.query_row("SELECT id FROM units WHERE code='pc'", [], |r| r.get(0))
                        })
                        .unwrap(),
                    dimensions: None,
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
        assert_eq!(item1.unit, "pc");
        assert!(rep.by_group.iter().any(|g| g.group == "Paint"));
    }

    #[test]
    fn cancelled_receipt_remains_physical_but_not_financial() {
        use crate::commands::purchases;
        let db = purchases::tests::seeded_db();
        let today = crate::commands::sales::today();
        let kept = purchases::tests::priced_paint(&db, 1, 70, Some("keep"), &today);
        let voided = purchases::tests::priced_paint(&db, 1, 90, Some("void"), &today);
        let now = crate::commands::sales::now_epoch_ms();
        db.with_conn_immediate(|c| {
            c.execute("INSERT INTO stock_movements(item_id,location_id,kind_id,qty,basis_unit_id,ref_kind,ref_id,created_at,created_by)
                SELECT 1,1,k.id,-1,u.id,'purchase',?1,?2,1
                FROM stock_movement_kinds k CROSS JOIN units u WHERE k.code='adjustment' AND u.code='pc'",
                params![voided,now])?;
            c.execute("UPDATE purchases SET status='cancelled',voided_at=?2,voided_by=1,void_reason='Void' WHERE id=?1",
                params![voided,now])?;
            Ok::<_,rusqlite::Error>(())
        }).unwrap();
        let rows = physical_receipt_report(&db, &today, &today).unwrap();
        assert_eq!(rows.iter().filter(|r| r.purchase_id == kept).count(), 1);
        assert_eq!(
            rows.iter()
                .filter(|r| r.purchase_id == voided)
                .map(|r| (r.movement_kind, r.basis_qty))
                .collect::<Vec<_>>(),
            vec![("receipt", 1.0), ("reversal", -1.0)]
        );
        assert_eq!(
            purchase_summary(&db, &today, &today).unwrap().grand_total,
            70
        );
        let top = top_items_purchased(&db, &today, &today, 10).unwrap();
        assert_eq!((top[0].total_qty, top[0].total_value), (1.0, 70));
    }

    #[test]
    fn stock_health_and_aging_are_zero_with_no_items() {
        // SUM over zero rows is NULL; both reports failed with
        // "Invalid column type Null" on a shop with no active items.
        let db = crate::db::Db::open_in_memory().expect("mem db");
        let h = stock_health_summary(&db).expect("health");
        assert_eq!(
            (h.total_active_items, h.healthy_count, h.retail_value_paise),
            (0, 0, Some(0))
        );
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
                     VALUES (?1, ?2, date('now', 'localtime', ?3), 'held', ?4, ?4, ?5, 1)",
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
            for id in 1..=4 { sales::test_fixtures::seal_fixture(c,id)?; }
            // C: opening balance only.
            c.execute("UPDATE customers SET opening_balance_paise = 5000 WHERE id = 3", [])?;
            Ok(())
        })
        .unwrap();
        let a = receivable_aging(&db).expect("aging");
        assert_eq!(
            (
                a.bucket_0_30,
                a.bucket_31_60,
                a.bucket_61_90,
                a.bucket_91_plus,
                a.bucket_opening
            ),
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
            .with_conn(|c| {
                c.query_row(
                    "SELECT MAX(created_at) FROM stock_movements WHERE ref_kind = 'sale'",
                    [],
                    |r| r.get(0),
                )
            })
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
        assert_eq!(
            stock_health_summary(&db).unwrap().retail_value_paise,
            Some(10_000 - 15_000)
        );
    }
}
