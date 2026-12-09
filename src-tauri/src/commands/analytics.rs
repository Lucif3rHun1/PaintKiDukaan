//! Customer + category analytics (read-only, no migrations).
//!
//! R31–R36 (docs/measurement-pricing/REQUIREMENTS.md §4.7):
//! - R31: spend is net of returns under ONE rule — the `daily_sales` rule:
//!   a bill counts at its original value (`total` + its refunds) on the bill
//!   date; a return counts negative on the return date. Both shop-wide
//!   queries below use it, so they agree with `daily_sales` per period.
//! - R32: payments received stay separate from outstanding — the ranking
//!   carries `khata_received_paise` (all-time khata) next to the all-time
//!   `outstanding_paise` (`customers::OUTSTANDING_SQL`), never blended.
//! - R33: the two shop-wide queries are OWNER-gated (see COMMAND_ACL).
//! - R34/R35: `customer_history` is per-line (date, bill, item, shade, qty,
//!   rate) for ONE customer — any customer for a cashier, no shop-wide money.
//! - R36: stockers reach none of this: the two rankings are owner-only, the
//!   history is cashier+, and no cost column is ever selected.
//!
//! Stock alerts (`cmd_dead_stock`, `cmd_stock_health_summary`, alert feed)
//! and day-close summaries (`cmd_list_day_close*`) already exist and are
//! reused as-is — this module only fills the gaps: category mix and
//! per-customer spend/frequency/recency + per-line history.

use rusqlite::params;
use serde::Serialize;

use crate::commands::auth::AppState;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::security::ipc_auth;

// -----------------------------------------------------------------------------
// Errors.
// -----------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum AnalyticsError {
    #[error("db error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("{0}")]
    Other(#[from] anyhow::Error),
}

impl From<AnalyticsError> for AppError {
    fn from(error: AnalyticsError) -> Self {
        match error {
            AnalyticsError::Db(error) => AppError::Db(error),
            AnalyticsError::Other(error) => AppError::Internal(error.to_string()),
        }
    }
}

// -----------------------------------------------------------------------------
// Validation.
// -----------------------------------------------------------------------------

fn valid_date(s: &str) -> bool {
    if s.len() != 10 {
        return false;
    }
    let b = s.as_bytes();
    if b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    for (i, c) in b.iter().enumerate() {
        if i == 4 || i == 7 {
            continue;
        }
        if !c.is_ascii_digit() {
            return false;
        }
    }
    true
}

fn check_range(from: &str, to: &str) -> AppResult<()> {
    if !valid_date(from) || !valid_date(to) {
        return Err(AppError::Validation(
            "from_date/to_date must be YYYY-MM-DD".into(),
        ));
    }
    if from > to {
        return Err(AppError::Validation("from_date must be <= to_date".into()));
    }
    Ok(())
}

// -----------------------------------------------------------------------------
// 1. Shop-wide customer spend ranking (OWNER).
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct CustomerSpendRow {
    pub customer_id: Option<i64>,
    pub name: String,
    pub net_spend_paise: i64,
    pub bill_count: i64,
    /// Latest final-bill date in the range, if any.
    pub last_purchase_date: Option<String>,
    /// All-time balance via `customers::OUTSTANDING_SQL` (0 for walk-in).
    pub outstanding_paise: i64,
    /// All-time khata received (0 for walk-in). Separate from outstanding.
    pub khata_received_paise: i64,
}

pub fn customer_spend_ranking(
    db: &Db,
    from_date: &str,
    to_date: &str,
    limit: i64,
) -> AppResult<Vec<CustomerSpendRow>> {
    check_range(from_date, to_date)?;
    let limit = limit.clamp(1, 100);
    db.with_conn(|c| {
        let mut stmt = c.prepare(
            "SELECT x.customer_id, COALESCE(c.name, 'Walk-in') AS name,
                    CAST(COALESCE(SUM(x.value), 0) AS INTEGER) AS net_spend,
                    COALESCE(SUM(x.bills), 0) AS bills,
                    MAX(x.day) AS last_day,
                    COALESCE((SELECT SUM(p.amount_paise) FROM customer_payments p
                              WHERE p.customer_id = x.customer_id), 0) AS khata
             FROM (
                 SELECT s.customer_id AS customer_id, 1 AS bills,
                        s.total + COALESCE((SELECT SUM(sr.refund_total_paise) FROM sale_returns sr
                                            WHERE sr.sale_id = s.id), 0) AS value,
                        s.date AS day
                 FROM sales s
                 WHERE s.status = 'final' AND s.date BETWEEN ?1 AND ?2
                 UNION ALL
                 SELECT s.customer_id, 0, -sr.refund_total_paise, sr.date
                 FROM sale_returns sr
                 JOIN sales s ON s.id = sr.sale_id
                 WHERE s.status = 'final' AND sr.date BETWEEN ?1 AND ?2
             ) x
             LEFT JOIN customers c ON c.id = x.customer_id
             GROUP BY x.customer_id
             ORDER BY net_spend DESC, name
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![from_date, to_date, limit], |r| {
            Ok((
                r.get::<_, Option<i64>>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, i64>(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (customer_id, name, net_spend_paise, bill_count, last_purchase_date, khata) = r?;
            // All-time outstanding for a named customer; walk-in owes nothing.
            let outstanding_paise = match customer_id {
                Some(id) => c.query_row(
                    &format!(
                        "SELECT {} FROM customers c WHERE c.id = ?1",
                        crate::commands::customers::OUTSTANDING_SQL
                    ),
                    params![id],
                    |row| row.get(0),
                )?,
                None => 0,
            };
            out.push(CustomerSpendRow {
                customer_id,
                name,
                net_spend_paise,
                bill_count,
                last_purchase_date,
                outstanding_paise,
                khata_received_paise: khata,
            });
        }
        Ok(out)
    })
}

// -----------------------------------------------------------------------------
// 2. Shop-wide category mix (OWNER).
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct CategoryMixRow {
    pub category: String,
    pub total_qty: f64,
    pub total_value: i64,
}

pub fn category_mix(db: &Db, from_date: &str, to_date: &str) -> AppResult<Vec<CategoryMixRow>> {
    check_range(from_date, to_date)?;
    db.with_conn(|c| {
        // Same net-line rule as `sales_breakdown`: round(qty × price) less
        // the line discount, floored at zero; returns come off on the
        // return date. Formula/custom lines (item_id NULL) land in
        // '(uncategorised)' rather than vanishing. Unverified legacy return
        // amounts cannot be attributed to a category.
        let mut stmt = c.prepare(
            "SELECT COALESCE(NULLIF(i.category, ''), '(uncategorised)') AS category,
                    COALESCE(SUM(x.qty), 0) AS total_qty,
                    CAST(COALESCE(SUM(x.value), 0) AS INTEGER) AS total_value
             FROM (
                 SELECT si.item_id, si.qty,
                        MAX(0, CAST(ROUND(si.qty * si.price) AS INTEGER) - si.line_discount) AS value
                 FROM sale_items si
                 JOIN sales s ON s.id = si.sale_id
                 WHERE s.status = 'final' AND s.date BETWEEN ?1 AND ?2
                 UNION ALL
                  SELECT si.item_id, -rl.qty, -rl.refund_line_paise
                 FROM sale_return_lines rl
                 JOIN sale_returns sr ON sr.id = rl.sale_return_id
                 JOIN sales s ON s.id = sr.sale_id
                 JOIN sale_items si ON si.id = rl.sale_item_id
                 WHERE s.status = 'final' AND sr.date BETWEEN ?1 AND ?2
             ) x
             LEFT JOIN items i ON i.id = x.item_id
             GROUP BY category
             ORDER BY total_value DESC, category",
        )?;
        let rows = stmt.query_map(params![from_date, to_date], |r| {
            Ok(CategoryMixRow {
                category: r.get(0)?,
                total_qty: r.get(1)?,
                total_value: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
}

// -----------------------------------------------------------------------------
// 3. One customer's per-line history (CASHIER — any individual customer).
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct CustomerHistoryLine {
    pub date: String,
    pub sale_no: String,
    pub item_name: String,
    pub qty: f64,
    /// Rate actually charged, paise per unit.
    pub price_paise: i64,
    pub line_value_paise: i64,
    pub shade_note: Option<String>,
    pub unit_type: String,
}

pub fn customer_history(
    db: &Db,
    customer_id: i64,
    from_date: Option<&str>,
    to_date: Option<&str>,
    limit: i64,
) -> AppResult<Vec<CustomerHistoryLine>> {
    if let Some(f) = from_date {
        if !valid_date(f) {
            return Err(AppError::Validation("from_date must be YYYY-MM-DD".into()));
        }
    }
    if let Some(t) = to_date {
        if !valid_date(t) {
            return Err(AppError::Validation("to_date must be YYYY-MM-DD".into()));
        }
    }
    if let (Some(f), Some(t)) = (from_date, to_date) {
        if f > t {
            return Err(AppError::Validation("from_date must be <= to_date".into()));
        }
    }
    let limit = limit.clamp(1, 200);
    db.with_conn(|c| {
        let exists: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM customers WHERE id = ?1)",
            params![customer_id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(AppError::NotFound(format!("customer {customer_id}")));
        }
        // No cost_paise anywhere in this SELECT — rates only.
        let mut stmt = c.prepare(
            "SELECT s.date, s.no,
                    COALESCE(b.name || ' · ' || i.name, i.name,
                             f.name, 'Custom line') AS item_name,
                    si.qty, si.price,
                    MAX(0, CAST(ROUND(si.qty * si.price) AS INTEGER) - si.line_discount),
                    si.shade_note, si.unit_type
             FROM sale_items si
             JOIN sales s ON s.id = si.sale_id
             LEFT JOIN items i ON i.id = si.item_id
             LEFT JOIN brands b ON b.id = i.brand_id
             LEFT JOIN formulas f ON f.id = si.formula_id
             WHERE s.customer_id = ?1 AND s.status = 'final'
               AND (?2 IS NULL OR s.date >= ?2)
               AND (?3 IS NULL OR s.date <= ?3)
             ORDER BY s.date DESC, s.id DESC, si.id ASC
             LIMIT ?4",
        )?;
        let rows = stmt.query_map(params![customer_id, from_date, to_date, limit], |r| {
            Ok(CustomerHistoryLine {
                date: r.get(0)?,
                sale_no: r.get(1)?,
                item_name: r.get(2)?,
                qty: r.get(3)?,
                price_paise: r.get(4)?,
                line_value_paise: r.get(5)?,
                shade_note: r.get(6)?,
                unit_type: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
}

// -----------------------------------------------------------------------------
// Tauri command surface.
// -----------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_customer_spend_ranking(
    state: tauri::State<'_, AppState>,
    from_date: String,
    to_date: String,
    limit: Option<i64>,
) -> AppResult<Vec<CustomerSpendRow>> {
    ipc_auth::authorize_err("cmd_customer_spend_ranking", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    customer_spend_ranking(db, &from_date, &to_date, limit.unwrap_or(25))
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_category_mix(
    state: tauri::State<'_, AppState>,
    from_date: String,
    to_date: String,
) -> AppResult<Vec<CategoryMixRow>> {
    ipc_auth::authorize_err("cmd_category_mix", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    category_mix(db, &from_date, &to_date)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_customer_history(
    state: tauri::State<'_, AppState>,
    customer_id: i64,
    from_date: Option<String>,
    to_date: Option<String>,
    limit: Option<i64>,
) -> AppResult<Vec<CustomerHistoryLine>> {
    ipc_auth::authorize_err("cmd_customer_history", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    customer_history(
        db,
        customer_id,
        from_date.as_deref(),
        to_date.as_deref(),
        limit.unwrap_or(100),
    )
}

// -----------------------------------------------------------------------------
// Unit tests (fake fixtures in-memory; no real profile/Keychain).
// -----------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn seeded() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, is_active, created_at, updated_at)
                 VALUES ('Owner','owner',X'00',X'00',6,1,0,0)",
                [],
            )?;
            c.execute(
                "INSERT INTO brands (name, is_active, created_at, updated_at) VALUES ('Asian',1,0,0)",
                [],
            )?;
            // Two categories: Interior (item 1) and Exterior (item 2).
            c.execute(
                "INSERT INTO items (sku_code, barcode, name, brand_id, category, unit_code, unit_label,
                                    retail_price_paise, cost_paise, is_active, sell_unit, sell_unit_id,
                                    min_stock, created_at, updated_at)
                 VALUES ('SK1','b1','Red 4L',(SELECT id FROM brands LIMIT 1),'Interior','L','Liter',10000,5000,1,'pcs',NULL,0,0,0),
                        ('SK2','b2','Blue 4L',(SELECT id FROM brands LIMIT 1),'Exterior','L','Liter',15000,8000,1,'pcs',NULL,0,0,0)",
                [],
            )?;
            c.execute(
                "INSERT INTO customers (name, phone, opening_balance_paise, is_active, created_at, updated_at)
                 VALUES ('Asha','9000000001',100,1,0,0), ('Bilal','9000000002',0,1,0,0)",
                [],
            )?;
            c.execute(
                "INSERT INTO locations (name, zone, is_default, is_active, created_at, updated_at)
                 VALUES ('Main',NULL,1,1,0,0)",
                [],
            )?;
            // INV-1: Asha, 2026-03-10, 1 × 1000 (Interior), with a 200
            // dues-credited return already shrunk into total (800), as
            // `create_sale_return` writes it. INV-2: Bilal,
            // 2026-03-11, 1 × 1500 (Exterior). INV-3: Asha quotation (ignored).
            c.execute(
                "INSERT INTO sales (no, customer_id, status, user_id, subtotal, bill_discount, total,
                                    paid_amount, date, created_at, updated_at)
                 VALUES ('INV-1',1,'final',1,1000,0,800,800,'2026-03-10',10,10),
                        ('INV-2',2,'final',1,1500,0,1500,0,'2026-03-11',11,11),
                        ('QTN-9',1,'quotation',1,999,0,999,0,'2026-03-12',12,12)",
                [],
            )?;
            c.execute(
                "INSERT INTO sale_items (sale_id, kind, item_id, qty, price, unit_type, line_discount, shade_note)
                 VALUES (1,'item',1,1.0,1000,'pcs',0,'Shade-A'),
                        (2,'item',2,1.0,1500,'pcs',0,NULL),
                        (3,'item',1,1.0,999,'pcs',0,NULL)",
                [],
            )?;
            c.execute(
                "INSERT INTO sale_payments (sale_id, mode, amount_paise, created_at, created_by)
                 VALUES (1,'cash',800,10,1)",
                [],
            )?;
            // RET-1: 200 back on INV-1, on 2026-04-05, credited to dues.
            c.execute(
                "INSERT INTO sale_returns (no, sale_id, refund_total_paise, date, created_at, created_by)
                 VALUES ('RET-1',1,200,'2026-04-05',30,1)",
                [],
            )?;
            c.execute(
                "INSERT INTO sale_return_lines
                     (sale_return_id, sale_item_id, qty, refund_paise, refund_line_paise, created_at)
                 VALUES (1,1,0.2,999,200,30)",
                [],
            )?;
            c.execute(
                "INSERT INTO sale_return_payments (sale_return_id, mode, amount_paise, created_at, created_by)
                 VALUES (1,'balance',200,30,1)",
                [],
            )?;
            // Asha settles 300 khata on 2026-04-08.
            c.execute(
                "INSERT INTO customer_payments (customer_id, mode, amount_paise, created_at, created_by)
                 VALUES (1,'upi',300,80,1)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        db
    }

    #[test]
    fn spend_ranking_uses_bill_date_and_return_date() {
        let db = seeded();
        // March only: bills at original value (INV-1 restored to 1000).
        let march = customer_spend_ranking(&db, "2026-03-01", "2026-03-31", 10).unwrap();
        let asha = march.iter().find(|r| r.customer_id == Some(1)).unwrap();
        assert_eq!((asha.net_spend_paise, asha.bill_count), (1000, 1));
        assert_eq!(asha.last_purchase_date.as_deref(), Some("2026-03-10"));
        // Outstanding is all-time and split from khata: 100 + (1000-1000) - 300 = -200.
        assert_eq!(asha.outstanding_paise, -200);
        assert_eq!(asha.khata_received_paise, 300);
        // April only: just the return, negative on the return date.
        let april = customer_spend_ranking(&db, "2026-04-01", "2026-04-30", 10).unwrap();
        let asha_apr = april.iter().find(|r| r.customer_id == Some(1)).unwrap();
        assert_eq!((asha_apr.net_spend_paise, asha_apr.bill_count), (-200, 0));
        // Full range nets to 800 for Asha; Bilal stays 1500 on top.
        let all = customer_spend_ranking(&db, "2026-03-01", "2026-04-30", 10).unwrap();
        assert_eq!(all[0].customer_id, Some(2));
        assert_eq!(all[0].net_spend_paise, 1500);
        assert_eq!(all[1].net_spend_paise, 800);
    }

    #[test]
    fn category_mix_nets_returns_on_return_date() {
        let db = seeded();
        let march = category_mix(&db, "2026-03-01", "2026-03-31").unwrap();
        let interior = march.iter().find(|r| r.category == "Interior").unwrap();
        assert_eq!(interior.total_value, 1000);
        // April only: the Interior return lands here, not in March.
        let april = category_mix(&db, "2026-04-01", "2026-04-30").unwrap();
        let interior_apr = april.iter().find(|r| r.category == "Interior").unwrap();
        assert_eq!(interior_apr.total_value, -200);
        // Exterior untouched by the return.
        let all = category_mix(&db, "2026-03-01", "2026-04-30").unwrap();
        let exterior = all.iter().find(|r| r.category == "Exterior").unwrap();
        assert_eq!(exterior.total_value, 1500);
    }

    #[test]
    fn history_lists_one_customers_lines_with_shade_and_rate() {
        let db = seeded();
        let rows = customer_history(&db, 1, None, None, 10).unwrap();
        // Only Asha's final-bill line; the quotation line is excluded.
        assert_eq!(rows.len(), 1);
        let line = &rows[0];
        assert_eq!(line.sale_no, "INV-1");
        assert_eq!(line.date, "2026-03-10");
        assert!(line.item_name.contains("Red 4L"));
        assert_eq!(line.shade_note.as_deref(), Some("Shade-A"));
        assert_eq!(
            (line.qty, line.price_paise, line.line_value_paise),
            (1.0, 1000, 1000)
        );
        // No cost field on the struct: rates only (compile-time guarantee).
        let json = serde_json::to_string(line).unwrap();
        assert!(!json.contains("cost"));
        // Other customer unaffected; unknown customer is NotFound.
        assert_eq!(customer_history(&db, 2, None, None, 10).unwrap().len(), 1);
        assert!(matches!(
            customer_history(&db, 999, None, None, 10),
            Err(AppError::NotFound(_))
        ));
    }

    #[test]
    fn bad_dates_are_rejected() {
        let db = seeded();
        assert!(matches!(
            customer_spend_ranking(&db, "2026-13-01", "2026-03-31", 10),
            Err(AppError::Validation(_))
        ));
        assert!(matches!(
            customer_spend_ranking(&db, "2026-04-01", "2026-03-01", 10),
            Err(AppError::Validation(_))
        ));
        assert!(matches!(
            category_mix(&db, "not-a-date", "2026-03-31"),
            Err(AppError::Validation(_))
        ));
        assert!(matches!(
            customer_history(&db, 1, Some("2026-04-01"), Some("2026-03-01"), 10),
            Err(AppError::Validation(_))
        ));
    }
}
