//! Formulas — custom shade mixes sold on demand. First-class entity (ADR-011).
//!
//! Endpoints:
//!   - `cmd_list_formulas`     — list page with active/inactive filter, search
//!   - `cmd_get_formula`       — details by id
//!   - `cmd_create_formula`    — create with id_code (immutable), name?, with_base, price
//!   - `cmd_update_formula`    — edit name, with_base, price (id_code immutable)
//!   - `cmd_deactivate_formula` — soft-delete via is_active=0 (ADR-014)
//!   - `cmd_reactivate_formula` — restore an archived formula
//!   - `cmd_list_formula_sales_paged` — history sub-section of FormulaDetailsPage (ADR-016)

use rusqlite::params;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use crate::commands::auth::AppState;
use crate::db::list::{paged_query, sanitize_dir, sanitize_sort, ListPage, ListQuery};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::security::ipc_auth;
use crate::session::require_auth;

#[derive(Debug, Clone, Serialize)]
pub struct Formula {
    pub id: i64,
    pub id_code: String,
    pub name: Option<String>,
    pub with_base: bool,
    pub base_item_id: Option<i64>,
    pub base_item_name: Option<String>,
    pub retail_price_paise: i64,
    pub is_active: bool,
    pub created_at: i64,
    pub created_by_user_id: Option<i64>,
    pub sales_count: i64,
    pub last_sold_at: Option<i64>,
}

impl Formula {
    fn redact_history(&mut self) {
        self.sales_count = 0;
        self.last_sold_at = None;
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct FormulaFilter {
    /// `None` returns active + inactive. `Some(true)` = only active. `Some(false)` = only inactive.
    pub active: Option<bool>,
    /// LIKE on id_code (prefix) or name. Empty / missing = no text filter.
    pub query: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewFormula {
    pub id_code: String,
    pub name: Option<String>,
    pub with_base: bool,
    pub base_item_id: Option<i64>,
    pub retail_price_paise: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateFormula {
    pub id: i64,
    pub name: Option<String>,
    pub with_base: bool,
    pub base_item_id: Option<i64>,
    pub retail_price_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct FormulaSaleRow {
    pub sale_id: i64,
    pub sale_no: String,
    pub sale_date: String,
    pub sale_kind: String,
    pub customer_id: Option<i64>,
    pub customer_name: Option<String>,
    pub qty: f64,
    pub price: i64,
    pub line_total: f64,
    pub line_discount: i64,
    pub shade_note: Option<String>,
    pub sold_at: i64,
    /// The sale_items row: one sale can carry the same shade twice.
    pub line_id: i64,
}

// -----------------------------------------------------------------------------
// Validation helpers (pure).
// -----------------------------------------------------------------------------

fn validate_id_code(s: &str) -> AppResult<()> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Err(AppError::Validation("id_code is required".into()));
    }
    if trimmed.len() > 32 {
        return Err(AppError::Validation(
            "id_code must be 32 chars or fewer".into(),
        ));
    }
    Ok(())
}

fn validate_name(s: &str) -> AppResult<()> {
    if s.trim().is_empty() {
        return Err(AppError::Validation("name is required".into()));
    }
    if s.len() > 120 {
        return Err(AppError::Validation(
            "name must be 120 chars or fewer".into(),
        ));
    }
    Ok(())
}

fn validate_price(p: i64) -> AppResult<()> {
    if p < 0 {
        return Err(AppError::Validation(
            "retail_price_paise must be >= 0".into(),
        ));
    }
    Ok(())
}

// -----------------------------------------------------------------------------
// Reads.
// -----------------------------------------------------------------------------

/// Shared SELECT for `Formula` rows (column order must match `row_to_formula`).
///
/// `fs` aggregates every final sale line once instead of running two correlated
/// subqueries per output row, and exposing `sales_count` / `last_sold_at` as
/// plain result aliases is what lets ORDER BY reference them at all.
const FORMULA_SELECT: &str =
    "SELECT f.id, f.id_code, f.name, f.with_base, f.retail_price_paise, f.is_active, \
            f.created_at, f.created_by, \
            COALESCE(fs.sales_count, 0) AS sales_count, fs.last_sold_at AS last_sold_at, \
            f.base_item_id, COALESCE(b.name || ' · ' || bi.name, bi.name) AS base_item_name \
     FROM formulas f \
     LEFT JOIN items bi ON bi.id = f.base_item_id \
     LEFT JOIN brands b ON b.id = bi.brand_id \
     LEFT JOIN (SELECT si.formula_id, COUNT(*) AS sales_count, MAX(s.created_at) AS last_sold_at \
                FROM sale_items si JOIN sales s ON s.id = si.sale_id \
                WHERE s.status = 'final' GROUP BY si.formula_id) fs ON fs.formula_id = f.id";

fn row_to_formula(r: &rusqlite::Row<'_>) -> rusqlite::Result<Formula> {
    Ok(Formula {
        id: r.get(0)?,
        id_code: r.get(1)?,
        name: r.get(2)?,
        with_base: r.get::<_, i64>(3)? != 0,
        retail_price_paise: r.get(4)?,
        is_active: r.get::<_, i64>(5)? != 0,
        created_at: r.get::<_, i64>(6)?,
        created_by_user_id: r.get(7)?,
        sales_count: r.get(8)?,
        last_sold_at: r.get::<_, Option<i64>>(9)?,
        base_item_id: r.get(10)?,
        base_item_name: r.get(11)?,
    })
}

pub fn list(db: &Db, filter: FormulaFilter) -> AppResult<Vec<Formula>> {
    let mut sql = format!("{FORMULA_SELECT} WHERE 1=1");
    let mut bound: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
    if let Some(active) = filter.active {
        sql.push_str(&format!(" AND f.is_active = ?{}", bound.len() + 1));
        bound.push(Box::new(active as i64));
    }
    if let Some(q) = filter.query.as_deref() {
        let q = q.trim();
        if !q.is_empty() {
            sql.push_str(&format!(
                " AND (f.id_code LIKE ?{} || '%' OR f.name LIKE '%' || ?{} || '%')",
                bound.len() + 1,
                bound.len() + 1,
            ));
            bound.push(Box::new(q.to_string()));
        }
    }
    sql.push_str(" ORDER BY f.is_active DESC, f.id_code ASC");
    let dyn_args: Vec<&dyn rusqlite::ToSql> =
        bound.iter().map(|b| &**b as &dyn rusqlite::ToSql).collect();
    db.with_raw(|c| {
        let mut stmt = c.prepare(&sql)?;
        let rows = stmt.query_map(dyn_args.as_slice(), row_to_formula)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
}

pub fn get_by_id(db: &Db, id: i64) -> AppResult<Option<Formula>> {
    db.with_raw(|c| {
        let row = c
            .query_row(
                &format!("{FORMULA_SELECT} WHERE f.id = ?1"),
                params![id],
                row_to_formula,
            )
            .optional()?;
        Ok(row)
    })
}

/// History sub-section (ADR-016): one row per formula line on a final bill.
/// Filters: `formula_id` (required), `from_date` / `to_date` (`YYYY-MM-DD`);
/// `search` is `LIKE` on bill number or customer name.
pub fn list_sales(db: &Db, query: &ListQuery) -> AppResult<ListPage<FormulaSaleRow>> {
    let formula_id = query
        .filters
        .get("formula_id")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| AppError::Validation("formula_id is required".into()))?;
    let limit = query.limit.unwrap_or(25).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).max(0);
    let sort_field = sanitize_sort(
        query.sort_field.as_deref(),
        FORMULA_SALES_SORT_WHITELIST,
        "sold_at",
    );
    let sort_dir = sanitize_dir(query.sort_dir.as_deref());

    let sort_col = match sort_field.as_str() {
        "sale_no" => "s.no",
        "sale_date" => "s.date",
        "qty" => "si.qty",
        "price" => "si.price",
        "line_total" => "(si.qty * si.price - si.line_discount)",
        _ => "s.created_at",
    };

    db.with_raw(|c| {
        let mut wheres: Vec<String> = vec![
            "si.formula_id = ?".to_string(),
            "s.status = 'final'".to_string(),
        ];
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(formula_id)];

        if let Some(q) = query.search.as_ref().filter(|s| !s.is_empty()) {
            wheres.push("(s.no LIKE '%' || ? || '%' OR c.name LIKE '%' || ? || '%')".to_string());
            params.push(Box::new(q.clone()));
            params.push(Box::new(q.clone()));
        }
        if let Some(d) = query.filters.get("from_date").and_then(|v| v.as_str()) {
            wheres.push("s.date >= ?".to_string());
            params.push(Box::new(d.to_string()));
        }
        if let Some(d) = query.filters.get("to_date").and_then(|v| v.as_str()) {
            wheres.push("s.date <= ?".to_string());
            params.push(Box::new(d.to_string()));
        }

        let where_refs: Vec<&str> = wheres.iter().map(|s| s.as_str()).collect();
        let order_by =
            format!(" ORDER BY {sort_col} {sort_dir}, si.id {sort_dir} LIMIT ? OFFSET ?");
        params.push(Box::new(limit));
        params.push(Box::new(offset));

        let base_select = "SELECT s.id, s.no, s.date, s.status, s.customer_id, c.name, \
                    si.qty, si.price, (si.qty * si.price - si.line_discount) AS line_total, \
                    si.line_discount, si.shade_note, s.created_at, si.id \
             FROM sale_items si \
             JOIN sales s ON s.id = si.sale_id \
             LEFT JOIN customers c ON c.id = s.customer_id";
        let count_select = "SELECT COUNT(*) FROM sale_items si \
             JOIN sales s ON s.id = si.sale_id \
             LEFT JOIN customers c ON c.id = s.customer_id";

        let (rows, total) = paged_query(
            c,
            base_select,
            count_select,
            &where_refs,
            &order_by,
            &params,
            |r| {
                Ok(FormulaSaleRow {
                    sale_id: r.get(0)?,
                    sale_no: r.get(1)?,
                    sale_date: r.get(2)?,
                    sale_kind: r.get(3)?,
                    customer_id: r.get(4)?,
                    customer_name: r.get(5)?,
                    qty: r.get(6)?,
                    price: r.get(7)?,
                    line_total: r.get(8)?,
                    line_discount: r.get(9)?,
                    shade_note: r.get(10)?,
                    sold_at: r.get::<_, i64>(11)?,
                    line_id: r.get(12)?,
                })
            },
        )?;
        Ok(ListPage { rows, total })
    })
}

// -----------------------------------------------------------------------------
// Writes.
// -----------------------------------------------------------------------------

pub fn create(db: &Db, user_id: i64, new: NewFormula) -> AppResult<i64> {
    validate_id_code(&new.id_code)?;
    validate_price(new.retail_price_paise)?;
    if let Some(ref n) = new.name {
        validate_name(n)?;
    }
    let id_code = new.id_code.trim().to_string();
    let name = new.name.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let with_base = new.with_base as i64;
    // Validate: with_base requires base_item_id; without_base forces None.
    let base_item_id: Option<i64> = if new.with_base {
        Some(
            new.base_item_id
                .ok_or_else(|| AppError::Validation("with_base requires base_item_id".into()))?,
        )
    } else {
        None // force None when without base
    };
    db.with_conn_immediate(|c| -> Result<i64, AppError> {
        if let Some(_existing) = c
            .query_row(
                "SELECT id FROM formulas WHERE id_code = ?1",
                params![id_code],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
        {
            return Err(AppError::Conflict(format!(
                "formula id_code '{id_code}' already exists"
            )));
        }
        let id: i64 = c.query_row(
            "INSERT INTO formulas (id_code, name, with_base, base_item_id, retail_price_paise, created_by)\
             VALUES (?1, ?2, ?3, ?4, ?5, ?6) RETURNING id",
            params![id_code, name, with_base, base_item_id, new.retail_price_paise, user_id],
            |r| r.get(0),
        )?;
        Ok(id)
    })
}

pub fn update(db: &Db, _user_id: i64, upd: UpdateFormula) -> AppResult<()> {
    validate_price(upd.retail_price_paise)?;
    if let Some(ref n) = upd.name {
        validate_name(n)?;
    }
    let name = upd.name.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let with_base = upd.with_base as i64;
    let base_item_id: Option<i64> = if upd.with_base {
        Some(
            upd.base_item_id
                .ok_or_else(|| AppError::Validation("with_base requires base_item_id".into()))?,
        )
    } else {
        None
    };
    db.with_conn_immediate(|c| -> Result<(), AppError> {
        let changed = c.execute(
            "UPDATE formulas SET name = ?1, with_base = ?2, base_item_id = ?3, retail_price_paise = ?4\
             WHERE id = ?5 AND is_active = 1",
            params![name, with_base, base_item_id, upd.retail_price_paise, upd.id],
        )?;
        if changed == 0 {
            return Err(AppError::NotFound(format!(
                "formula {} not found or inactive",
                upd.id
            )));
        }
        Ok(())
    })
}

/// Soft-delete (ADR-014): flips `is_active` to 0. Hard delete is intentionally
/// not exposed — FK from `sale_items.formula_id` would orphan history.
pub fn deactivate(db: &Db, _user_id: i64, id: i64) -> AppResult<()> {
    db.with_conn_immediate(|c| -> Result<(), AppError> {
        let changed = c.execute(
            "UPDATE formulas SET is_active = 0 WHERE id = ?1 AND is_active = 1",
            params![id],
        )?;
        if changed == 0 {
            return Err(AppError::NotFound(format!(
                "formula {id} not found or already inactive"
            )));
        }
        Ok(())
    })
}

/// Undo [`deactivate`]: the formula shows in the sales search again.
pub fn reactivate(db: &Db, id: i64) -> AppResult<()> {
    db.with_conn_immediate(|c| -> Result<(), AppError> {
        let changed = c.execute(
            "UPDATE formulas SET is_active = 1 WHERE id = ?1 AND is_active = 0",
            params![id],
        )?;
        if changed == 0 {
            return Err(AppError::NotFound(format!(
                "formula {id} not found or already active"
            )));
        }
        Ok(())
    })
}

// -----------------------------------------------------------------------------
// Tauri command surface.
// -----------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_formulas(
    state: tauri::State<'_, AppState>,
    filter: Option<FormulaFilter>,
) -> AppResult<Vec<Formula>> {
    let user = require_auth("cmd_list_formulas", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let mut formulas = list(db, filter.unwrap_or_default())?;
    if !user.is_owner() {
        formulas.iter_mut().for_each(Formula::redact_history);
    }
    Ok(formulas)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_get_formula(state: tauri::State<'_, AppState>, id: i64) -> AppResult<Option<Formula>> {
    let user = require_auth("cmd_get_formula", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let mut formula = get_by_id(db, id)?;
    if let Some(row) = formula.as_mut().filter(|_| !user.is_owner()) {
        row.redact_history();
    }
    Ok(formula)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_create_formula(
    state: tauri::State<'_, AppState>,
    payload: NewFormula,
) -> AppResult<Formula> {
    ipc_auth::authorize_err("cmd_create_formula", state.inner())?;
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
    let id = create(db, user.id, payload)?;
    get_by_id(db, id)?.ok_or_else(|| AppError::Internal("formula not found after insert".into()))
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_update_formula(
    state: tauri::State<'_, AppState>,
    payload: UpdateFormula,
) -> AppResult<Formula> {
    ipc_auth::authorize_err("cmd_update_formula", state.inner())?;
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
    let formula_id = payload.id;
    update(db, user.id, payload)?;
    get_by_id(db, formula_id)?
        .ok_or_else(|| AppError::Internal("formula not found after update".into()))
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_deactivate_formula(state: tauri::State<'_, AppState>, id: i64) -> AppResult<()> {
    ipc_auth::authorize_err("cmd_deactivate_formula", state.inner())?;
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
    deactivate(db, user.id, id)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_reactivate_formula(state: tauri::State<'_, AppState>, id: i64) -> AppResult<()> {
    ipc_auth::authorize_err("cmd_reactivate_formula", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    reactivate(db, id)
}

const FORMULAS_SORT_WHITELIST: &[&str] = &[
    "id_code",
    "name",
    "is_active",
    "sales_count",
    "last_sold_at",
];

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_formulas_paged(
    state: tauri::State<'_, AppState>,
    query: ListQuery,
) -> AppResult<ListPage<Formula>> {
    let user = require_auth("cmd_list_formulas_paged", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let limit = query.limit.unwrap_or(25).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).max(0);
    let allowed_sort = if user.is_owner() {
        FORMULAS_SORT_WHITELIST
    } else {
        &["id_code", "name", "is_active"]
    };
    let sort_field = sanitize_sort(query.sort_field.as_deref(), allowed_sort, "id_code");
    let sort_dir = sanitize_dir(query.sort_dir.as_deref());

    db.with_raw(|c| {
        let mut wheres: Vec<String> = Vec::new();
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        if let Some(active) = query.filters.get("active").and_then(|v| v.as_bool()) {
            wheres.push("f.is_active = ?".to_string());
            params.push(Box::new(active as i64));
        }
        if let Some(q) = query.search.as_ref().filter(|s| !s.is_empty()) {
            wheres.push("(f.id_code LIKE ? || '%' OR f.name LIKE '%' || ? || '%')".to_string());
            params.push(Box::new(q.clone()));
            params.push(Box::new(q.clone()));
        }

        let where_refs: Vec<&str> = wheres.iter().map(|s| s.as_str()).collect();
        let order_by = if sort_field == "id_code" && sort_dir == "ASC" {
            " ORDER BY f.is_active DESC, f.id_code ASC LIMIT ? OFFSET ?".to_string()
        } else {
            // `sales_count` / `last_sold_at` are result aliases, not columns of
            // `formulas`; a table qualifier makes the statement fail to prepare.
            let sort_col = match sort_field.as_str() {
                "sales_count" | "last_sold_at" => sort_field.clone(),
                other => format!("f.{other}"),
            };
            format!(" ORDER BY {} {} LIMIT ? OFFSET ?", sort_col, sort_dir)
        };
        params.push(Box::new(limit));
        params.push(Box::new(offset));

        let count_select = "SELECT COUNT(*) FROM formulas f";

        let (mut rows, total) = paged_query(
            c,
            FORMULA_SELECT,
            count_select,
            &where_refs,
            &order_by,
            &params,
            row_to_formula,
        )?;
        if !user.is_owner() {
            rows.iter_mut().for_each(Formula::redact_history);
        }
        Ok(ListPage { rows, total })
    })
}

const FORMULA_SALES_SORT_WHITELIST: &[&str] = &[
    "sale_no",
    "sale_date",
    "qty",
    "price",
    "line_total",
    "sold_at",
];

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_formula_sales_paged(
    state: tauri::State<'_, AppState>,
    query: ListQuery,
) -> AppResult<ListPage<FormulaSaleRow>> {
    ipc_auth::authorize_err("cmd_list_formula_sales_paged", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    list_sales(db, &query)
}

#[derive(Debug, Serialize)]
pub struct FormulaMetrics {
    pub total: i64,
    pub active: i64,
    pub inactive: i64,
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_formula_metrics(state: tauri::State<'_, AppState>) -> AppResult<FormulaMetrics> {
    ipc_auth::authorize_err("cmd_formula_metrics", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    db.with_raw(|c| {
        let total: i64 = c.query_row("SELECT COUNT(*) FROM formulas", [], |r| r.get(0))?;
        let active: i64 = c.query_row(
            "SELECT COUNT(*) FROM formulas WHERE is_active = 1",
            [],
            |r| r.get(0),
        )?;
        let inactive: i64 = c.query_row(
            "SELECT COUNT(*) FROM formulas WHERE is_active = 0",
            [],
            |r| r.get(0),
        )?;
        Ok(FormulaMetrics {
            total,
            active,
            inactive,
        })
    })
}

// ---------------------------------------------------------------------------
// Tests.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use tauri::Manager;

    use crate::commands::sales;
    use crate::commands::sales::{CartLine, NewSale, PaymentSplit};

    fn open_db() -> Db {
        Db::open_in_memory().expect("in-memory db")
    }

    fn seed_user(db: &Db, id: i64, name: &str) {
        db.with_conn::<_, _, rusqlite::Error>(|c| {
            c.execute(
                "INSERT OR IGNORE INTO users (id, name, role, pin_salt, pin_verifier, pin_length, is_active, created_at, updated_at) \
                 VALUES (?1, ?2, 'owner', X'', X'', 6, 1, 0, 0)",
                rusqlite::params![id, name],
            )?;
            Ok(())
        })
        .expect("seed user");
    }

    fn seed_item(db: &Db, id: i64, sku: &str, name: &str) {
        db.with_conn::<_, _, rusqlite::Error>(|c| {
            c.execute(
                "INSERT OR IGNORE INTO units (id, code, label, dimension, is_active, created_at, updated_at) \
                 VALUES (1, 'pc', 'piece', 'count', 1, 0, 0)",
                [],
            )?;
            c.execute(
                "INSERT OR IGNORE INTO locations (id, name, is_default, is_active, created_at, updated_at) \
                 VALUES (1, 'Shop', 1, 1, 0, 0)",
                [],
            )?;
            c.execute(
                "INSERT INTO items (id, sku_code, name, unit_code, unit_label, unit, sell_unit, \
                                    retail_price_paise, cost_paise, primary_location_id, min_stock, is_active, \
                                    created_at, updated_at) \
                 VALUES (?1, ?2, ?3, 'pc', 'piece', 'pc', 'pcs', 100, 50, 1, 0, 1, 0, 0)",
                rusqlite::params![id, sku, name],
            )?;
            // Sales deduct stock (directly for item lines, via `base_item_id`
            // for with_base formula lines); without a balance they fail
            // InsufficientStock.
            c.execute(
                "INSERT INTO stock_balances (item_id, location_id, qty, last_movement_id, updated_at) \
                 VALUES (?1, 1, 100, NULL, 0)",
                rusqlite::params![id],
            )?;
            Ok(())
        })
        .expect("seed item");
    }

    fn new_formula(code: &str, price: i64, with_base: bool) -> NewFormula {
        NewFormula {
            id_code: code.into(),
            name: Some("Rose Beige".into()),
            with_base,
            // schema CHECK(with_base = 0 OR base_item_id IS NOT NULL): a
            // with-base formula must name the item whose stock it consumes.
            base_item_id: with_base.then_some(1),
            retail_price_paise: price,
        }
    }

    #[test]
    fn formula_catalog_hides_history_and_history_sort_from_non_owners() {
        let db = open_db();
        seed_user(&db, 1, "Owner");
        let sold = create(&db, 1, new_formula("A1", 100, false)).unwrap();
        create(&db, 1, new_formula("Z1", 200, false)).unwrap();
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT INTO sales (no, status, user_id, date, created_at)
                 VALUES ('INV-1', 'final', 1, '2026-06-21', 123);",
            )
            .unwrap();
            c.execute(
                "INSERT INTO sale_items (sale_id, kind, formula_id, qty, price, unit_type)
                 VALUES (1, 'formula', ?1, 1, 100, 'pcs')",
                [sold],
            )
            .unwrap();
        });
        let state = AppState::default();
        *state.db.lock().unwrap() = Some(db);
        let app = tauri::test::mock_builder()
            .manage(state)
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let state = app.state::<AppState>();
        let query = || ListQuery {
            sort_field: Some("sales_count".into()),
            sort_dir: Some("desc".into()),
            ..Default::default()
        };

        for role in ["cashier", "stocker", "owner"] {
            *state.session.lock().unwrap() = Some(crate::commands::auth::User {
                id: 1,
                name: "Test user".into(),
                role: role.into(),
                is_active: true,
            });
            let list =
                serde_json::to_value(cmd_list_formulas(state.clone(), None).unwrap()).unwrap();
            let detail =
                serde_json::to_value(cmd_get_formula(state.clone(), sold).unwrap()).unwrap();
            let page =
                serde_json::to_value(cmd_list_formulas_paged(state.clone(), query()).unwrap())
                    .unwrap();
            let expected = if role == "owner" {
                assert_eq!(page["rows"][0]["id_code"], "A1");
                (json!(1), json!(123))
            } else {
                assert_eq!(page["rows"][0]["id_code"], "Z1");
                (json!(0), Value::Null)
            };
            let paged_sold = page["rows"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"] == sold)
                .unwrap();
            for row in [&list[0], &detail, paged_sold] {
                assert_eq!(row["id_code"], "A1");
                assert_eq!(row["retail_price_paise"], 100);
                assert_eq!(row["sales_count"], expected.0);
                assert_eq!(row["last_sold_at"], expected.1);
            }
        }
    }

    #[test]
    fn create_persists_and_round_trips() {
        let db = open_db();
        seed_user(&db, 1, "Owner");
        seed_item(&db, 1, "SKU1", "Base");
        let id = create(&db, 1, new_formula("8827", 25000, true)).expect("create");
        let f = get_by_id(&db, id).expect("get").expect("row exists");
        assert_eq!(f.id_code, "8827");
        assert_eq!(f.name.as_deref(), Some("Rose Beige"));
        assert!(f.with_base);
        assert_eq!(f.retail_price_paise, 25000);
        assert!(f.is_active);
        assert_eq!(f.sales_count, 0);
        assert!(f.last_sold_at.is_none());
    }

    #[test]
    fn create_rejects_duplicate_id_code() {
        let db = open_db();
        seed_user(&db, 1, "Owner");
        create(&db, 1, new_formula("8827", 100, false)).expect("first create");
        let err = create(&db, 1, new_formula("8827", 200, false)).expect_err("dup");
        assert!(matches!(err, AppError::Conflict(_)), "got {err:?}");
    }

    #[test]
    fn create_rejects_empty_or_overlong_id_code() {
        let db = open_db();
        seed_user(&db, 1, "Owner");
        let long = "x".repeat(33);
        assert!(matches!(
            create(&db, 1, new_formula("", 0, false)),
            Err(AppError::Validation(_))
        ));
        assert!(matches!(
            create(&db, 1, new_formula(&long, 0, false)),
            Err(AppError::Validation(_))
        ));
    }

    #[test]
    fn create_rejects_negative_price() {
        let db = open_db();
        seed_user(&db, 1, "Owner");
        assert!(matches!(
            create(&db, 1, new_formula("8827", -1, false)),
            Err(AppError::Validation(_))
        ));
    }

    #[test]
    fn update_changes_fields_but_keeps_id_code() {
        let db = open_db();
        seed_user(&db, 1, "Owner");
        seed_item(&db, 1, "SKU1", "Base");
        let id = create(&db, 1, new_formula("8827", 100, false)).expect("create");
        update(
            &db,
            1,
            UpdateFormula {
                id,
                name: Some("Updated Name".into()),
                with_base: true,
                base_item_id: Some(1),
                retail_price_paise: 999,
            },
        )
        .expect("update");
        let f = get_by_id(&db, id).expect("get").expect("row exists");
        assert_eq!(f.id_code, "8827");
        assert_eq!(f.name.as_deref(), Some("Updated Name"));
        assert!(f.with_base);
        assert_eq!(f.retail_price_paise, 999);
    }

    #[test]
    fn update_on_inactive_returns_not_found() {
        let db = open_db();
        seed_user(&db, 1, "Owner");
        let id = create(&db, 1, new_formula("8827", 100, false)).expect("create");
        deactivate(&db, 1, id).expect("deactivate");
        let err = update(
            &db,
            1,
            UpdateFormula {
                id,
                name: None,
                with_base: false,
                base_item_id: None,
                retail_price_paise: 100,
            },
        )
        .expect_err("update on inactive");
        assert!(matches!(err, AppError::NotFound(_)));
    }

    #[test]
    fn deactivate_is_idempotent() {
        let db = open_db();
        seed_user(&db, 1, "Owner");
        let id = create(&db, 1, new_formula("8827", 100, false)).expect("create");
        deactivate(&db, 1, id).expect("first deactivate");
        let err = deactivate(&db, 1, id).expect_err("second deactivate");
        assert!(matches!(err, AppError::NotFound(_)));
        let f = get_by_id(&db, id).expect("get").expect("row");
        assert!(!f.is_active);
    }

    #[test]
    fn reactivate_restores_an_archived_formula_and_allows_edits() {
        let db = open_db();
        seed_user(&db, 1, "Owner");
        let id = create(&db, 1, new_formula("8827", 100, false)).expect("create");
        let err = reactivate(&db, id).expect_err("already active");
        assert!(matches!(err, AppError::NotFound(_)));
        deactivate(&db, 1, id).expect("deactivate");
        reactivate(&db, id).expect("reactivate");
        assert!(get_by_id(&db, id).expect("get").expect("row").is_active);
        update(
            &db,
            1,
            UpdateFormula {
                id,
                name: None,
                with_base: false,
                base_item_id: None,
                retail_price_paise: 150,
            },
        )
        .expect("update after reactivate");
        assert!(matches!(reactivate(&db, 9999), Err(AppError::NotFound(_))));
    }

    #[test]
    fn list_filter_active_and_query() {
        let db = open_db();
        seed_user(&db, 1, "Owner");
        seed_item(&db, 1, "SKU1", "Base");
        let a = create(&db, 1, new_formula("8827", 100, false)).expect("a");
        let b = create(&db, 1, new_formula("1293", 200, true)).expect("b");
        create(&db, 1, new_formula("R-204", 300, false)).expect("c");
        deactivate(&db, 1, b).expect("deactivate b");

        let all = list(&db, FormulaFilter::default()).expect("list all");
        assert_eq!(all.len(), 3);

        let active_only = list(
            &db,
            FormulaFilter {
                active: Some(true),
                query: None,
            },
        )
        .expect("active only");
        assert_eq!(active_only.len(), 2);
        assert!(active_only.iter().all(|f| f.is_active));

        let search_8827 = list(
            &db,
            FormulaFilter {
                active: None,
                query: Some("8827".into()),
            },
        )
        .expect("search 8827");
        assert_eq!(search_8827.len(), 1);
        assert_eq!(search_8827[0].id, a);

        let search_name = list(
            &db,
            FormulaFilter {
                active: None,
                query: Some("rose".into()),
            },
        )
        .expect("search by name");
        assert_eq!(
            search_name.len(),
            3,
            "all three formulas share the name 'Rose Beige'"
        );
    }

    fn sales_page(db: &Db, query: serde_json::Value) -> Vec<FormulaSaleRow> {
        list_sales(db, &serde_json::from_value(query).expect("query"))
            .expect("list sales")
            .rows
    }

    #[test]
    fn list_sales_returns_final_sales_only() {
        let db = open_db();
        seed_user(&db, 1, "Owner");
        seed_item(&db, 1, "SKU1", "Sample");
        let formula_id = create(&db, 1, new_formula("8827", 250, false)).expect("create");

        db.with_conn::<_, _, rusqlite::Error>(|c| {
            let qtn: i64 = c.query_row(
                "INSERT INTO sales (no, customer_id, date, status, subtotal, bill_discount, total, paid_amount, payment_modes_json, validity_days, user_id) \
                 VALUES ('QTN/2026-06-20/001', NULL, '2026-06-20', 'quotation', 250, 0, 250, 0, '[]', 7, 1) RETURNING id",
                [],
                |r| r.get(0),
            )?;
            c.execute(
                "INSERT INTO sale_items (sale_id, kind, item_id, formula_id, qty, price, unit_type, line_discount, shade_note, line_order) \
                 VALUES (?1, 'formula', NULL, ?2, 1, 250, 'pcs', 0, NULL, 0)",
                 rusqlite::params![qtn, formula_id],
            )?;
            let fin: i64 = c.query_row(
                "INSERT INTO sales (no, customer_id, date, status, subtotal, bill_discount, total, paid_amount, payment_modes_json, user_id) \
                 VALUES ('INV/2026-06-21/001', NULL, '2026-06-21', 'final', 250, 0, 250, 250, '[{\"mode\":\"cash\",\"amount\":250}]', 1) RETURNING id",
                [],
                |r| r.get(0),
            )?;
            c.execute(
                "INSERT INTO sale_items (sale_id, kind, item_id, formula_id, qty, price, unit_type, line_discount, shade_note, line_order) \
                 VALUES (?1, 'formula', NULL, ?2, 1, 250, 'pcs', 0, NULL, 0)",
                 rusqlite::params![fin, formula_id],
            )?;
            Ok(())
        })
        .expect("seed sales");

        let rows = sales_page(
            &db,
            serde_json::json!({"filters": {"formula_id": formula_id}}),
        );
        assert_eq!(
            rows.len(),
            1,
            "quotation must not appear in formula history"
        );
        assert_eq!(rows[0].sale_kind, "final");
        assert_eq!(rows[0].price, 250);
        assert!((rows[0].line_total - 250.0).abs() < f64::EPSILON);

        let from_2026_06_21 = sales_page(
            &db,
            serde_json::json!({"filters": {"formula_id": formula_id, "from_date": "2026-06-21"}}),
        );
        assert_eq!(from_2026_06_21.len(), 1);
        let from_2026_06_22 = sales_page(
            &db,
            serde_json::json!({"filters": {"formula_id": formula_id, "from_date": "2026-06-22"}}),
        );
        assert_eq!(from_2026_06_22.len(), 0);

        let f = get_by_id(&db, formula_id).expect("get").expect("row");
        assert_eq!(f.sales_count, 1);
        assert!(f.last_sold_at.is_some());
    }

    #[test]
    fn create_sale_return_rejects_formula_line() {
        use crate::commands::sales::{
            create_final_bill, create_sale_return, CreateSaleReturnLine, CreateSaleReturnPayload,
        };
        let db = open_db();
        seed_user(&db, 1, "Owner");
        seed_item(&db, 1, "SKU1", "Sample");
        let formula_id = create(&db, 1, new_formula("8827", 250, false)).expect("create");

        let sale_id = create_final_bill(
            &db,
            1,
            NewSale {
                customer_id: None,
                kind: "final".into(),
                date: Some("2026-06-21".into()),
                bill_discount: 0,
                paid_amount: 250,
                payment_modes: vec![PaymentSplit {
                    mode: "cash".into(),
                    amount: 250,
                }],
                validity_days: None,
                acknowledge_flag: false,
                lines: vec![CartLine {
                    kind: "formula".into(),
                    item_id: None,
                    formula_id: Some(formula_id),
                    display_name: None,
                    qty: 1.0,
                    price: 250,
                    unit_type: "pcs".into(),
                    line_discount: 0,
                    shade_note: None,
                }],
            },
        )
        .expect("create final");

        let sale_item_id: i64 = db
            .with_raw(|c| {
                c.query_row(
                    "SELECT id FROM sale_items WHERE sale_id = ?1",
                    rusqlite::params![sale_id],
                    |r| r.get(0),
                )
            })
            .expect("query");

        let err = create_sale_return(
            &db,
            1,
            CreateSaleReturnPayload {
                sale_id,
                date: None,
                customer_id: None,
                reason: None,
                payment_modes: vec![PaymentSplit {
                    mode: "cash".into(),
                    amount: 250,
                }],
                owner_pin: "".into(),
                lines: vec![CreateSaleReturnLine {
                    sale_item_id,
                    item_id: None,
                    qty: 1.0,
                    refund_paise: 250,
                    refund_line_paise: None,
                    shade_note: None,
                }],
            },
        )
        .expect_err("formula return rejected");
        let msg = format!("{err:?}");
        assert!(
            msg.contains("FormulaNotReturnable"),
            "expected FormulaNotReturnable variant, got {msg}"
        );
        // ADR-013 fixes the wire message the command must return.
        assert_eq!(err.to_string(), "formula lines are not returnable");
    }

    #[test]
    fn list_sales_keeps_two_lines_of_one_sale_apart() {
        let db = open_db();
        seed_user(&db, 1, "Owner");
        let formula_id = create(&db, 1, new_formula("8827", 250, false)).expect("create");
        db.with_conn::<_, _, rusqlite::Error>(|c| {
            let fin: i64 = c.query_row(
                "INSERT INTO sales (no, customer_id, date, status, subtotal, bill_discount, total, paid_amount, payment_modes_json, user_id) \
                 VALUES ('INV/2026-06-21/001', NULL, '2026-06-21', 'final', 500, 0, 500, 500, '[]', 1) RETURNING id",
                [],
                |r| r.get(0),
            )?;
            for order in 0..2 {
                c.execute(
                    "INSERT INTO sale_items (sale_id, kind, item_id, formula_id, qty, price, unit_type, line_discount, shade_note, line_order) \
                     VALUES (?1, 'formula', NULL, ?2, 1, 250, 'pcs', 0, NULL, ?3)",
                    rusqlite::params![fin, formula_id, order],
                )?;
            }
            Ok(())
        })
        .expect("seed sale");

        let rows = sales_page(
            &db,
            serde_json::json!({"filters": {"formula_id": formula_id}}),
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].sale_id, rows[1].sale_id);
        assert_ne!(rows[0].line_id, rows[1].line_id);
    }

    #[test]
    fn list_sales_ordered_newest_first() {
        let db = open_db();
        seed_user(&db, 1, "Owner");
        let formula_id = create(&db, 1, new_formula("8827", 100, false)).expect("create");

        db.with_conn::<_, _, rusqlite::Error>(|c| {
            for (i, date) in ["2026-06-18", "2026-06-19", "2026-06-20"].iter().enumerate() {
                let sale_id: i64 = c.query_row(
                    "INSERT INTO sales (no, customer_id, date, status, subtotal, bill_discount, total, paid_amount, payment_modes_json, user_id) \
                     VALUES (?1, NULL, ?2, 'final', 100, 0, 100, 100, '[{\"mode\":\"cash\",\"amount\":100}]', 1) \
                     RETURNING id",
                    rusqlite::params![format!("INV/2026-06-{}/{:03}", date, i + 1), *date],
                    |r| r.get(0),
                )?;
                c.execute(
                    "INSERT INTO sale_items (sale_id, kind, item_id, formula_id, qty, price, unit_type, line_discount, shade_note, line_order) \
                     VALUES (?1, 'formula', NULL, ?2, 1, 100, 'pcs', 0, NULL, 0)",
                     rusqlite::params![sale_id, formula_id],
                )?;
            }
            Ok(())
        })
        .expect("seed sales");

        let rows = sales_page(
            &db,
            serde_json::json!({"filters": {"formula_id": formula_id}}),
        );
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].sale_date, "2026-06-20");
        assert_eq!(rows[1].sale_date, "2026-06-19");
        assert_eq!(rows[2].sale_date, "2026-06-18");
    }

    #[test]
    fn list_sales_filters_by_invoice_query() {
        let db = open_db();
        seed_user(&db, 1, "Owner");
        let formula_id = create(&db, 1, new_formula("8827", 100, false)).expect("create");
        db.with_conn::<_, _, rusqlite::Error>(|c| {
            c.execute(
                "INSERT INTO customers (id, name, phone, opening_balance_paise, is_active, created_at, updated_at) \
                 VALUES (1, 'Acme Paints', '9999999999', 0, 1, 0, 0)",
                [],
            )?;
            let walkin: i64 = c.query_row(
                "INSERT INTO sales (no, customer_id, date, status, subtotal, bill_discount, total, paid_amount, payment_modes_json, user_id) \
                 VALUES ('INV/walkin', NULL, 1781827200000, 'final', 100, 0, 100, 100, '[{\"mode\":\"cash\",\"amount\":100}]', 1) \
                 RETURNING id",
                [],
                |r| r.get(0),
            )?;
            c.execute(
                "INSERT INTO sale_items (sale_id, kind, item_id, formula_id, qty, price, unit_type, line_discount, shade_note, line_order) \
                 VALUES (?1, 'formula', NULL, ?2, 1, 100, 'pcs', 0, NULL, 0)",
                 rusqlite::params![walkin, formula_id],
            )?;
            let acme: i64 = c.query_row(
                "INSERT INTO sales (no, customer_id, date, status, subtotal, bill_discount, total, paid_amount, payment_modes_json, user_id) \
                 VALUES ('INV/acme', 1, 1781913600000, 'final', 100, 0, 100, 100, '[{\"mode\":\"cash\",\"amount\":100}]', 1) \
                 RETURNING id",
                [],
                |r| r.get(0),
            )?;
            c.execute(
                "INSERT INTO sale_items (sale_id, kind, item_id, formula_id, qty, price, unit_type, line_discount, shade_note, line_order) \
                 VALUES (?1, 'formula', NULL, ?2, 1, 100, 'pcs', 0, NULL, 0)",
                 rusqlite::params![acme, formula_id],
            )?;
            Ok(())
        })
        .expect("seed sales");

        let rows = sales_page(
            &db,
            serde_json::json!({"search": "acme", "filters": {"formula_id": formula_id}}),
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].customer_name.as_deref(), Some("Acme Paints"));
    }

    #[test]
    fn polymorphic_sale_items_query_returns_formula_lines() {
        let db = open_db();
        seed_user(&db, 1, "Owner");
        seed_item(&db, 1, "SKU1", "Sample");
        let formula_id = create(&db, 1, new_formula("8827", 100, false)).expect("create");
        let sale_id = sales::create_final_bill(
            &db,
            1,
            NewSale {
                customer_id: None,
                kind: "final".into(),
                date: Some("2026-06-21".into()),
                bill_discount: 0,
                paid_amount: 200,
                payment_modes: vec![PaymentSplit {
                    mode: "cash".into(),
                    amount: 200,
                }],
                validity_days: None,
                acknowledge_flag: false,
                lines: vec![
                    CartLine {
                        kind: "item".into(),
                        item_id: Some(1),
                        formula_id: None,
                        display_name: None,
                        qty: 1.0,
                        price: 100,
                        unit_type: "pcs".into(),
                        line_discount: 0,
                        shade_note: None,
                    },
                    CartLine {
                        kind: "formula".into(),
                        item_id: None,
                        formula_id: Some(formula_id),
                        display_name: None,
                        qty: 1.0,
                        price: 100,
                        unit_type: "pcs".into(),
                        line_discount: 0,
                        shade_note: None,
                    },
                ],
            },
        )
        .expect("create mixed");

        let loaded = sales::get(&db, sale_id).expect("get").expect("sale");
        assert_eq!(loaded.items.len(), 2);
        let formula_line = loaded
            .items
            .iter()
            .find(|i| i.kind == "formula")
            .expect("formula line");
        assert_eq!(formula_line.formula_id, Some(formula_id));
        assert_eq!(formula_line.item_id, None);
        assert!(formula_line.display_name.contains("8827"));

        let item_line = loaded
            .items
            .iter()
            .find(|i| i.kind == "item")
            .expect("item line");
        assert_eq!(item_line.item_id, Some(1));
        assert_eq!(item_line.formula_id, None);
    }

    #[test]
    fn conversion_quotation_preserves_formula_lines() {
        let db = open_db();
        seed_user(&db, 1, "Owner");
        seed_item(&db, 1, "SKU1", "Sample");
        let formula_id = create(&db, 1, new_formula("8827", 250, true)).expect("create");

        let qtn_id = sales::create_quotation(
            &db,
            1,
            NewSale {
                customer_id: None,
                kind: "quotation".into(),
                date: Some("2026-06-20".into()),
                bill_discount: 0,
                paid_amount: 0,
                payment_modes: vec![],
                validity_days: Some(7),
                acknowledge_flag: false,
                lines: vec![
                    CartLine {
                        kind: "item".into(),
                        item_id: Some(1),
                        formula_id: None,
                        display_name: None,
                        qty: 2.0,
                        price: 100,
                        unit_type: "pcs".into(),
                        line_discount: 0,
                        shade_note: None,
                    },
                    CartLine {
                        kind: "formula".into(),
                        item_id: None,
                        formula_id: Some(formula_id),
                        display_name: None,
                        qty: 1.0,
                        price: 250,
                        unit_type: "pcs".into(),
                        line_discount: 0,
                        shade_note: None,
                    },
                ],
            },
        )
        .expect("create qtn");

        let final_id = sales::convert_quotation(
            &db,
            1,
            sales::ConvertQuotation {
                quotation_id: qtn_id,
                paid_amount: 450,
                payment_modes: vec![PaymentSplit {
                    mode: "cash".into(),
                    amount: 450,
                }],
                acknowledge_flag: false,
            },
        )
        .expect("convert");

        let final_sale = sales::get(&db, final_id).expect("get").expect("sale");
        assert_eq!(final_sale.items.len(), 2);
        assert!(final_sale.items.iter().any(|i| i.kind == "formula"));
        assert!(final_sale.items.iter().any(|i| i.kind == "item"));
    }

    #[test]
    fn deactivated_formula_excluded_from_default_list() {
        let db = open_db();
        seed_user(&db, 1, "Owner");
        let id = create(&db, 1, new_formula("8827", 100, false)).expect("create");
        deactivate(&db, 1, id).expect("deactivate");

        let visible_in_default = list(&db, FormulaFilter::default()).expect("default list");
        assert_eq!(visible_in_default.len(), 1);
        assert!(!visible_in_default[0].is_active);

        let visible_when_active_only = list(
            &db,
            FormulaFilter {
                active: Some(true),
                query: None,
            },
        )
        .expect("active only");
        assert_eq!(visible_when_active_only.len(), 0);
    }
}
