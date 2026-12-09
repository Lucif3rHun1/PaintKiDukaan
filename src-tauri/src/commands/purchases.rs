//! Inward (purchase) commands.
//!
//! Per master plan §7.2. All writes happen in BEGIN IMMEDIATE so the purchase
//! row, purchase_items rows, and the corresponding stock_movements land
//! atomically (E25–E30).
//!
//! Box/unit conversion: a line may come in as `unit_type="box"` with a qty in
//! boxes; we multiply by `items.units_per_box` to derive the base qty stored
//! in `stock_movements.qty` (E26). Frontend converts for display; backend
//! performs a defensive check that base qty matches the line as recorded in
//! purchase_items (purchase_items stores base units as well).
//!
//! Sticky cost (E25 / §7.2 step 4): when a line item is added to a new
//! purchase, the frontend reuses the last-entered cost for that item. This
//! command exposes `last_cost_for_item` so the UI can prefetch it.
//!
//! Unknown barcode inline create (E29 / §8.5): if the operator scans a code
//! that doesn't exist, the frontend must call `find_item_by_barcode` first.
//! If absent, the operator fills a small "new item" form and we get a new
//! `item_id` (Slice B owns items CRUD; for Slice C we accept the new id via
//! `create_inward` and trust it points to a freshly-created item).

use rusqlite::params;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use crate::commands::_stock_movements::{insert_stock_movement, StockMovementKind};
use crate::commands::auth::AppState;
use crate::commands::items::legacy_qty_precision;
use crate::commands::sales::date_to_ms;
use crate::db::list::{paged_query, sanitize_dir, sanitize_sort, ListPage, ListQuery};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::session::{require_auth, require_role, Role};

// -----------------------------------------------------------------------------
// Public types.
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct Purchase {
    pub id: i64,
    pub purchase_number: String,
    pub vendor_id: Option<i64>,
    pub vendor_name: Option<String>,
    pub bill_number: Option<String>,
    /// Bill date, or the entry date when the bill had none.
    pub date: String,
    pub total: i64,
    pub created_by_name: Option<String>,
    pub created_at: i64,
    pub location_name: Option<String>,
    pub notes: Option<String>,
    pub line_count: i64,
    /// Only `get` loads them; list rows carry `line_count` instead.
    pub items: Vec<PurchaseItem>,
}

impl Purchase {
    /// Zero the per-item purchase cost for anyone below owner. This is the same
    /// `purchase_items.unit_price_paise` column that `cmd_last_cost` gates to
    /// owner and that `Item::strip_sensitive_for_role` zeroes on every items
    /// path; without this a cashier recovers the whole cost sheet from history.
    /// The header `total` remains visible for cashiers' same-day inward records.
    fn strip_cost_for_role(&mut self, role: &Role) {
        if *role == Role::Owner {
            return;
        }
        for item in &mut self.items {
            item.unit_price_paise = 0;
            item.line_total_paise = 0;
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PurchaseItem {
    pub item_id: i64,
    pub item_name: String,
    pub brand_id: Option<i64>,
    pub sku_code: String,
    /// `sale_units.code` of the line.
    pub unit: String,
    pub qty: f64,
    pub unit_price_paise: i64,
    pub line_total_paise: i64,
    /// The package it was received in ("Box") and base units per package;
    /// NULL for lines received loose or saved before packages were kept.
    pub purchase_unit_label: Option<String>,
    pub qty_per_purchase_unit: Option<f64>,
}

const PURCHASE_SELECT: &str =
    "SELECT p.id, p.purchase_number, p.vendor_id, v.name, p.bill_number, p.bill_date, p.total_paise,
            u.name, p.created_at, l.name, p.notes,
            (SELECT COUNT(*) FROM purchase_items pi WHERE pi.purchase_id = p.id)
     FROM purchases p
     LEFT JOIN vendors v ON v.id = p.vendor_id
     LEFT JOIN users u ON u.id = p.created_by
      LEFT JOIN locations l ON l.id = p.location_id";
const PURCHASE_DAY: &str =
    "date(COALESCE(p.bill_date, p.created_at) / 1000.0, 'unixepoch', 'localtime')";

fn row_to_purchase(r: &rusqlite::Row<'_>) -> rusqlite::Result<Purchase> {
    let bill_date: Option<i64> = r.get(5)?;
    let created_at: i64 = r.get(8)?;
    Ok(Purchase {
        id: r.get(0)?,
        purchase_number: r.get(1)?,
        vendor_id: r.get(2)?,
        vendor_name: r.get(3)?,
        bill_number: r.get(4)?,
        date: bill_date
            .map(ms_to_date)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| ms_to_date(created_at)),
        total: r.get(6)?,
        created_by_name: r.get(7)?,
        created_at,
        location_name: r.get(9)?,
        notes: r.get(10)?,
        line_count: r.get(11)?,
        items: Vec::new(),
    })
}

/// Inward date range on the bill date, falling back to entry time when the
/// bill had no date. `to` is inclusive.
fn push_date_filters(
    from: Option<&str>,
    to: Option<&str>,
    allowed_day: Option<&str>,
    wheres: &mut Vec<String>,
    params: &mut Vec<Box<dyn rusqlite::ToSql>>,
) {
    if let Some(day) = allowed_day {
        wheres.push(format!("{PURCHASE_DAY} = ?"));
        params.push(Box::new(day.to_string()));
    }
    if let Some(d) = from.filter(|d| !d.is_empty()) {
        wheres.push("COALESCE(p.bill_date, p.created_at) >= ?".to_string());
        params.push(Box::new(date_to_ms(d)));
    }
    if let Some(d) = to.filter(|d| !d.is_empty()) {
        wheres.push("COALESCE(p.bill_date, p.created_at) < ?".to_string());
        params.push(Box::new(date_to_ms(d) + 86_400_000));
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct InwardLine {
    pub item_id: i64,
    pub qty: f64,
    pub unit_type: String, // sale_units.code
    pub unit_price_paise: i64,
    pub location_id: i64,
    #[serde(default)]
    pub purchase_unit_id: Option<i64>,
    #[serde(default)]
    pub qty_per_purchase_unit: Option<f64>,
    /// The item's new MRP, written to `items.retail_price_paise` with the
    /// inward. Omitted when the MRP is unchanged. Owner only, like `update_item`.
    #[serde(default)]
    pub retail_price_paise: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewPurchase {
    pub vendor_id: Option<i64>,
    pub date: Option<String>, // ISO YYYY-MM-DD; default today
    pub notes: Option<String>,
    /// The vendor's own invoice number.
    #[serde(default)]
    pub bill_number: Option<String>,
    /// Save even though this vendor's bill number is already on another inward.
    #[serde(default)]
    pub allow_duplicate_bill: bool,
    pub lines: Vec<InwardLine>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PurchaseCreated {
    pub id: i64,
    pub purchase_number: String,
}

// -----------------------------------------------------------------------------
// Errors.
// -----------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum PurchaseError {
    #[error("purchase must have at least one line")]
    EmptyLines,
    #[error("line {0}: qty must be > 0")]
    BadQty(usize),
    #[error("line {0}: unit_price_paise must be >= 0")]
    BadCost(usize),
    #[error("line {0}: unknown sale unit")]
    BadUnitType(usize),
    #[error("line {0}: quantity must be in whole units")]
    FractionalQty(usize),
    #[error("line {0}: item {1} not found")]
    ItemNotFound(usize, i64),
    #[error("line {0}: location {1} not found")]
    LocationNotFound(usize, i64),
    #[error("line {0}: qty_per_purchase_unit must be > 0")]
    BadUnitsPerBox(usize),
    #[error("line {0}: quantity or amount is too large")]
    LineTooLarge(usize),
    #[error("line {0}: MRP must be > 0")]
    BadRetail(usize),
    #[error("bill {bill_number} from this vendor is already on {purchase_number}")]
    DuplicateBill {
        purchase_id: i64,
        purchase_number: String,
        bill_number: String,
    },
    #[error("this bill number is already recorded")]
    DuplicateHistoricalBill,
    #[error("bill date cannot be in the future")]
    FutureBillDate,
    #[error("cashiers can only use today's bill date")]
    BillDateMustBeToday,
    #[error("only {current} in stock at this location")]
    NegativeStock { current: f64 },
    #[error("db error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("{0}")]
    Other(#[from] anyhow::Error),
}

// -----------------------------------------------------------------------------
// Pure helpers (also unit-tested).
// -----------------------------------------------------------------------------

/// Resolve a line's base qty.
/// With the 3-unit system, unit_type is always the base unit, so this is a passthrough.
pub fn base_qty(line_qty: f64, _unit_type: &str, _units_per_box: f64) -> f64 {
    line_qty
}

/// Ceilings for one inward line. A finite-but-absurd qty saturates the
/// `as i64` cast in `purchase_total` (poisoning vendor outstanding) and lands
/// verbatim in `stock_movements.qty`. The paise ceiling mirrors the ₹1B cap
/// the frontend money parser already enforces (src/lib/money.ts).
const MAX_LINE_QTY: f64 = 1_000_000_000.0;
const MAX_LINE_PAISE: f64 = 100_000_000_000.0;

/// Stock may only be booked into an active location: retired bins are hidden
/// from every picker, sales never deduct from them, and `adjust_stock` refuses
/// to touch them — so stock landed in one is stranded.
fn location_is_active(c: &rusqlite::Connection, id: i64) -> Result<bool, rusqlite::Error> {
    Ok(c.query_row(
        "SELECT is_active FROM locations WHERE id = ?1",
        params![id],
        |r| r.get::<_, bool>(0),
    )
    .optional()?
    .unwrap_or(false))
}

/// Compute total paise for a purchase = sum(qty * cost_price) for each line.
pub fn purchase_total(lines: &[InwardLine], _units_per_box: &[f64]) -> i64 {
    lines
        .iter()
        .map(|l| (l.qty * l.unit_price_paise as f64).round() as i64)
        .sum()
}

// -----------------------------------------------------------------------------
// Read paths.
// -----------------------------------------------------------------------------

/// Last cost entered for an item (most recent purchase_items row). Returns
/// None when the item has no purchase history.
pub fn last_cost_for_item(db: &Db, item_id: i64) -> Result<Option<i64>, PurchaseError> {
    db.with_conn(|c| -> Result<Option<i64>, PurchaseError> {
        let r = c.query_row(
            "SELECT unit_price_paise FROM purchase_items
             WHERE item_id = ?1
             ORDER BY purchase_id DESC LIMIT 1",
            params![item_id],
            |row| row.get::<_, i64>(0),
        );
        match r {
            Ok(v) => Ok(Some(v)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    })
}

pub fn get(db: &Db, id: i64) -> Result<Option<Purchase>, PurchaseError> {
    get_scoped(db, id, None)
}

fn get_scoped(
    db: &Db,
    id: i64,
    allowed_day: Option<&str>,
) -> Result<Option<Purchase>, PurchaseError> {
    db.with_conn(|c| -> Result<Option<Purchase>, PurchaseError> {
        let purchase = c
            .query_row(
                &format!(
                    "{PURCHASE_SELECT} WHERE p.id = ?1 AND (?2 IS NULL OR {PURCHASE_DAY} = ?2)"
                ),
                params![id, allowed_day],
                row_to_purchase,
            )
            .optional()?;
        let Some(mut p) = purchase else {
            return Ok(None);
        };
        p.items = load_items(c, p.id)?;
        Ok(Some(p))
    })
}

fn load_items(
    c: &rusqlite::Connection,
    purchase_id: i64,
) -> Result<Vec<PurchaseItem>, rusqlite::Error> {
    let mut stmt = c.prepare(
        "SELECT pi.item_id, i.name, i.brand_id, i.sku_code, COALESCE(su.code, 'pcs'), pi.qty,
                pi.unit_price_paise, pi.line_total_paise, pu.label, pi.qty_per_purchase_unit
         FROM purchase_items pi
         JOIN items i ON i.id = pi.item_id
         LEFT JOIN sale_units su ON su.id = pi.sale_unit_id
         LEFT JOIN purchase_units pu ON pu.id = pi.purchase_unit_id
         WHERE pi.purchase_id = ?1 ORDER BY pi.id",
    )?;
    let rows = stmt.query_map(params![purchase_id], |r| {
        Ok(PurchaseItem {
            item_id: r.get(0)?,
            item_name: r.get(1)?,
            brand_id: r.get(2)?,
            sku_code: r.get(3)?,
            unit: r.get(4)?,
            qty: r.get(5)?,
            unit_price_paise: r.get(6)?,
            line_total_paise: r.get(7)?,
            purchase_unit_label: r.get(8)?,
            qty_per_purchase_unit: r.get(9)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

// -----------------------------------------------------------------------------
// Create path.
// -----------------------------------------------------------------------------

pub fn create_inward(
    db: &Db,
    user_id: i64,
    req: NewPurchase,
) -> Result<PurchaseCreated, PurchaseError> {
    create_inward_scoped(db, user_id, req, false)
}

fn create_inward_scoped(
    db: &Db,
    user_id: i64,
    req: NewPurchase,
    today_only: bool,
) -> Result<PurchaseCreated, PurchaseError> {
    if req.lines.is_empty() {
        return Err(PurchaseError::EmptyLines);
    }
    for (i, l) in req.lines.iter().enumerate() {
        if l.qty <= 0.0 || !l.qty.is_finite() {
            return Err(PurchaseError::BadQty(i));
        }
        if l.unit_price_paise < 0 {
            return Err(PurchaseError::BadCost(i));
        }
        if l.qty > MAX_LINE_QTY || l.qty * l.unit_price_paise as f64 > MAX_LINE_PAISE {
            return Err(PurchaseError::LineTooLarge(i));
        }
        if l.qty_per_purchase_unit
            .is_some_and(|q| q <= 0.0 || !q.is_finite())
        {
            return Err(PurchaseError::BadUnitsPerBox(i));
        }
        if l.retail_price_paise.is_some_and(|mrp| mrp <= 0) {
            return Err(PurchaseError::BadRetail(i));
        }
    }
    let bill_number = req
        .bill_number
        .as_deref()
        .map(str::trim)
        .filter(|b| !b.is_empty())
        .map(str::to_owned);
    let local_day = today();
    let date_str = req.date.as_deref().unwrap_or(&local_day);
    // A later bill would count in the payable but fall outside a ledger ending today.
    if date_str > local_day.as_str() {
        return Err(PurchaseError::FutureBillDate);
    }
    if today_only && date_str != local_day {
        return Err(PurchaseError::BillDateMustBeToday);
    }
    let bill_date = date_to_ms(date_str);
    let vendor_id = req.vendor_id;
    let location_id = req.lines[0].location_id;

    let created = db.with_conn_immediate(|c| -> Result<PurchaseCreated, PurchaseError> {
        let mut upb_per_line = Vec::with_capacity(req.lines.len());
        let mut sale_unit_ids = Vec::with_capacity(req.lines.len());
        for (i, l) in req.lines.iter().enumerate() {
            let code = l.unit_type.trim().to_lowercase();
            let (upb, sale_unit_id, line_precision, stock_precision): (f64, Option<i64>, Option<i64>, Option<i64>) = c
                .query_row(
                    "SELECT i.units_per_pack, COALESCE(stock_unit.id, line_unit.id),
                            line_unit.quantity_precision, stock_unit.quantity_precision
                     FROM items i
                     LEFT JOIN sale_units stock_unit ON stock_unit.id = i.sell_unit_id
                     LEFT JOIN sale_units line_unit ON line_unit.code = ?2
                     WHERE i.id = ?1",
                    params![l.item_id, code],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?
                .ok_or(PurchaseError::ItemNotFound(i, l.item_id))?;
            let line_precision = line_precision.or_else(|| legacy_qty_precision(&code))
                .ok_or(PurchaseError::BadUnitType(i))?;
            if stock_precision.unwrap_or(line_precision) != 3 && l.qty.fract() != 0.0 {
                return Err(PurchaseError::FractionalQty(i));
            }
            upb_per_line.push(upb);
            sale_unit_ids.push(sale_unit_id);

            if !location_is_active(c, l.location_id)? {
                return Err(PurchaseError::LocationNotFound(i, l.location_id));
            }
        }
        if let (Some(vid), Some(bill), false) = (vendor_id, bill_number.as_deref(), req.allow_duplicate_bill) {
            let dup: Option<(i64, String, Option<String>)> = c
                .query_row(
                    &format!("SELECT id, purchase_number, {PURCHASE_DAY} FROM purchases p
                     WHERE vendor_id = ?1 AND lower(bill_number) = lower(?2) ORDER BY id LIMIT 1"),
                    params![vid, bill],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            if let Some((purchase_id, purchase_number, existing_day)) = dup {
                if today_only && existing_day.as_deref() != Some(today().as_str()) {
                    return Err(PurchaseError::DuplicateHistoricalBill);
                }
                return Err(PurchaseError::DuplicateBill { purchase_id, purchase_number, bill_number: bill.to_owned() });
            }
        }
        let total = purchase_total(&req.lines, &upb_per_line);
        // ponytail: atomic counter via daily_counters with empty date = global (non-daily) sequence
        let next_id: i64 = c.query_row(
            "INSERT INTO daily_counters(prefix, date, last_serial)
                 VALUES ('PINV', '', 1)
                 ON CONFLICT(prefix, date) DO UPDATE
                   SET last_serial = last_serial + 1
                 RETURNING last_serial",
            [],
            |r| r.get(0),
        )?;
        let purchase_number = format!("PINV-{next_id:04}");
        let pid: i64 = c.query_row(
            "INSERT INTO purchases (purchase_number, vendor_id, location_id, total_paise, created_by, notes, bill_number, bill_date, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) RETURNING id",
            params![purchase_number, vendor_id, location_id, total, user_id, req.notes, bill_number, bill_date, now_ms(), now_ms()],
            |r| r.get(0),
        )?;
        for (i, l) in req.lines.iter().enumerate() {
            let upb = upb_per_line[i];
            let base = base_qty(l.qty, &l.unit_type, upb);
            let line_total = (base * l.unit_price_paise as f64).round() as i64;
            c.execute(
                "INSERT INTO purchase_items (purchase_id, item_id, qty, sale_unit_id, unit_price_paise, line_discount_paise, line_total_paise, created_at, purchase_unit_id, qty_per_purchase_unit)
                 VALUES (?1, ?2, ?3, COALESCE(?4, (SELECT id FROM sale_units WHERE code = 'pcs')), ?5, 0, ?6, ?7, ?8, ?9)",
                 params![pid, l.item_id, base, sale_unit_ids[i], l.unit_price_paise, line_total, now_ms(), l.purchase_unit_id, l.qty_per_purchase_unit],
            )?;
            if let Some(mrp) = l.retail_price_paise {
                c.execute(
                    "UPDATE items SET retail_price_paise = ?1, updated_at = ?2 WHERE id = ?3",
                    params![mrp, now_ms(), l.item_id],
                )?;
            }
            insert_stock_movement(
                c,
                l.item_id,
                l.location_id,
                base,
                StockMovementKind::Purchase,
                Some(pid),
                req.notes.as_deref(),
                now_ms(),
                user_id,
            )?;
        }
        Ok(PurchaseCreated { id: pid, purchase_number })
    })?;
    Ok(created)
}

// -----------------------------------------------------------------------------
// Stock adjustment (add / reduce).
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct AdjustStockRequest {
    pub item_id: i64,
    pub qty: f64, // positive = add, negative = reduce
    pub location_id: i64,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdjustStockResult {
    pub new_qty: f64,
}

/// Insert a stock_movement with kind='adjustment'. Rejects if reduce would
/// make stock negative.
pub fn adjust_stock(
    db: &Db,
    user_id: i64,
    req: AdjustStockRequest,
) -> Result<AdjustStockResult, PurchaseError> {
    if req.qty == 0.0 || !req.qty.is_finite() {
        return Err(PurchaseError::BadQty(0));
    }
    let note = req.notes.unwrap_or_else(|| "stock adjustment".into());

    // All reads and writes happen in one transaction to prevent TOCTOU races.
    db.with_conn_immediate(|c| {
        if !location_is_active(c, req.location_id)? {
            return Err(PurchaseError::LocationNotFound(0, req.location_id));
        }
        if req.qty < 0.0 {
            let current: f64 = c.query_row(
                "SELECT COALESCE(SUM(qty), 0) FROM stock_balances WHERE item_id = ?1 AND location_id = ?2",
                params![req.item_id, req.location_id],
                |r| r.get(0),
            )?;
            if current + req.qty < 0.0 {
                return Err(PurchaseError::NegativeStock { current });
            }
        }
        insert_stock_movement(
            c,
            req.item_id,
            req.location_id,
            req.qty,
            StockMovementKind::Adjustment,
            None,
            Some(&note),
            now_ms(),
            user_id,
        )?;
        let new_qty: f64 = c.query_row(
            "SELECT COALESCE(sb.qty, 0) FROM items i \
             LEFT JOIN (SELECT item_id, SUM(qty) AS qty FROM stock_balances GROUP BY item_id) sb \
             ON sb.item_id = i.id WHERE i.id = ?1",
            params![req.item_id],
            |r| r.get(0),
        )?;
        Ok(AdjustStockResult { new_qty })
    })
}

// -----------------------------------------------------------------------------
// Date helpers.
// -----------------------------------------------------------------------------

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub(crate) fn ms_to_date(ms: i64) -> String {
    let secs = ms / 1000;
    let nsec = ((ms.rem_euclid(1_000)) as u32) * 1_000_000;
    chrono::DateTime::<chrono::Utc>::from_timestamp(secs, nsec)
        .map(|dt| {
            dt.with_timezone(&chrono::Local)
                .format("%Y-%m-%d")
                .to_string()
        })
        .unwrap_or_default()
}

// -----------------------------------------------------------------------------
// Tauri command surface.
// -----------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_create_inward(
    state: tauri::State<'_, AppState>,
    req: NewPurchase,
) -> AppResult<PurchaseCreated> {
    let user = require_auth("cmd_create_inward", state.inner())?;
    // Only the owner changes an MRP, the same rule as `update_item`.
    if req.lines.iter().any(|l| l.retail_price_paise.is_some()) {
        require_role(&user, &[Role::Owner])?;
    }
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    create_inward_scoped(db, user.id, req, !user.is_owner()).map_err(|e| {
        log::error!("cmd_create_inward failed: {e}");
        AppError::from(e)
    })
}

impl From<PurchaseError> for AppError {
    fn from(e: PurchaseError) -> Self {
        match e {
            PurchaseError::EmptyLines => {
                AppError::Validation("purchase must have at least one line".into())
            }
            PurchaseError::BadQty(i) => {
                AppError::Validation(format!("line {}: qty must be > 0", i + 1))
            }
            PurchaseError::BadCost(i) => {
                AppError::Validation(format!("line {}: cost must be >= 0", i + 1))
            }
            PurchaseError::BadUnitType(i) => {
                AppError::Validation(format!("line {}: unknown sale unit", i + 1))
            }
            PurchaseError::FractionalQty(i) => {
                AppError::Validation(format!("line {}: quantity must be in whole units", i + 1))
            }
            PurchaseError::ItemNotFound(i, id) => {
                AppError::NotFound(format!("item {id} on line {}", i + 1))
            }
            PurchaseError::LocationNotFound(i, id) => {
                AppError::NotFound(format!("location {id} on line {}", i + 1))
            }
            PurchaseError::BadUnitsPerBox(i) => {
                AppError::Validation(format!("line {}: units per package must be > 0", i + 1))
            }
            PurchaseError::LineTooLarge(i) => {
                AppError::Validation(format!("line {}: quantity or amount is too large", i + 1))
            }
            PurchaseError::BadRetail(i) => {
                AppError::Validation(format!("line {}: MRP must be > 0", i + 1))
            }
            PurchaseError::DuplicateBill {
                purchase_id,
                purchase_number,
                bill_number,
            } => AppError::ConflictWith {
                message: format!(
                    "Bill {bill_number} from this vendor is already on {purchase_number}"
                ),
                existing_id: purchase_id,
            },
            e @ PurchaseError::DuplicateHistoricalBill => AppError::Conflict(e.to_string()),
            e @ (PurchaseError::FutureBillDate | PurchaseError::BillDateMustBeToday) => {
                AppError::Validation(e.to_string())
            }
            e @ PurchaseError::NegativeStock { .. } => AppError::Validation(e.to_string()),
            PurchaseError::Db(err) => AppError::Db(err),
            PurchaseError::Other(err) => AppError::Internal(err.to_string()),
        }
    }
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_last_cost(state: tauri::State<'_, AppState>, item_id: i64) -> AppResult<Option<i64>> {
    crate::security::ipc_auth::authorize_err("cmd_last_cost", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    Ok(last_cost_for_item(db, item_id)?)
}

const PURCHASES_SORT_WHITELIST: &[&str] = &[
    "bill_date",
    "purchase_number",
    "bill_number",
    "total_paise",
    "created_at",
];

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_purchases_paged(
    state: tauri::State<'_, AppState>,
    query: ListQuery,
) -> AppResult<ListPage<Purchase>> {
    let user = require_auth("cmd_list_purchases_paged", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let day = (!user.is_owner()).then(today);
    list_paged(db, &query, day.as_deref())
}

fn list_paged(
    db: &Db,
    query: &ListQuery,
    allowed_day: Option<&str>,
) -> AppResult<ListPage<Purchase>> {
    let limit = query.limit.unwrap_or(25).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).max(0);
    let sort_field = sanitize_sort(
        query.sort_field.as_deref(),
        PURCHASES_SORT_WHITELIST,
        "bill_date",
    );
    let sort_dir = sanitize_dir(query.sort_dir.as_deref());

    db.with_raw(|c| {
        let mut wheres: Vec<String> = Vec::new();
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        if let Some(q) = query.search.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
            let like = format!("%{}%", q);
            wheres.push(
                "(p.purchase_number LIKE ? OR p.bill_number LIKE ? OR v.name LIKE ? OR p.notes LIKE ?)"
                    .to_string(),
            );
            for _ in 0..4 {
                params.push(Box::new(like.clone()));
            }
        }
        if let Some(vid) = query.filters.get("vendor_id").and_then(|v| v.as_i64()) {
            wheres.push("p.vendor_id = ?".to_string());
            params.push(Box::new(vid));
        }
        push_date_filters(
            query.filters.get("from_date").and_then(|v| v.as_str()),
            query.filters.get("to_date").and_then(|v| v.as_str()),
            allowed_day,
            &mut wheres,
            &mut params,
        );

        let sort_col = match sort_field.as_str() {
            "bill_date" => "COALESCE(p.bill_date, p.created_at)".to_string(),
            other => format!("p.{}", other),
        };
        let where_refs: Vec<&str> = wheres.iter().map(|s| s.as_str()).collect();
        let order_by = format!(" ORDER BY {} {}, p.id {} LIMIT ? OFFSET ?", sort_col, sort_dir, sort_dir);
        params.push(Box::new(limit));
        params.push(Box::new(offset));

        let count_select =
            "SELECT COUNT(*) FROM purchases p LEFT JOIN vendors v ON v.id = p.vendor_id";

        let (rows, total) = paged_query(
            c,
            PURCHASE_SELECT,
            count_select,
            &where_refs,
            &order_by,
            &params,
            row_to_purchase,
        )?;
        Ok(ListPage { rows, total })
    })
}

#[derive(Debug, Serialize)]
pub struct PurchasePeriodSummary {
    pub count: i64,
    pub total_paise: i64,
    pub avg_paise: i64,
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_purchase_period_summary(
    state: tauri::State<'_, AppState>,
    from_date: Option<String>,
    to_date: Option<String>,
) -> AppResult<PurchasePeriodSummary> {
    let user = require_auth("cmd_purchase_period_summary", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let day = (!user.is_owner()).then(today);
    db.with_raw(|c| {
        let mut wheres: Vec<String> = Vec::new();
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        push_date_filters(
            from_date.as_deref(),
            to_date.as_deref(),
            day.as_deref(),
            &mut wheres,
            &mut params,
        );
        let where_suffix = if wheres.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", wheres.join(" AND "))
        };
        let sql = format!(
            "SELECT COUNT(*), COALESCE(SUM(total_paise), 0), CAST(COALESCE(AVG(total_paise), 0) AS INTEGER) FROM purchases p{}",
            where_suffix
        );
        let arg_refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|b| b.as_ref()).collect();
        let (count, total, avg): (i64, i64, i64) =
            c.query_row(&sql, arg_refs.as_slice(), |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?;
        Ok(PurchasePeriodSummary {
            count,
            total_paise: total,
            avg_paise: avg,
        })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_get_purchase(state: tauri::State<'_, AppState>, id: i64) -> AppResult<Option<Purchase>> {
    let user = require_auth("cmd_get_purchase", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let day = (!user.is_owner()).then(today);
    let mut purchase = get_scoped(db, id, day.as_deref())?;
    if let Some(p) = purchase.as_mut() {
        p.strip_cost_for_role(&user.role);
    }
    Ok(purchase)
}

// -----------------------------------------------------------------------------
// Tauri command: adjust stock.
// -----------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_adjust_stock(
    state: tauri::State<'_, AppState>,
    req: AdjustStockRequest,
) -> AppResult<AdjustStockResult> {
    crate::security::ipc_auth::authorize_err("cmd_adjust_stock", state.inner())?;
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
    Ok(adjust_stock(db, user.id, req)?)
}

// -----------------------------------------------------------------------------
// Unit tests.
// -----------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use tauri::Manager;

    fn line(qty: f64, unit: &str, cost: i64) -> InwardLine {
        InwardLine {
            item_id: 1,
            qty,
            unit_type: unit.into(),
            unit_price_paise: cost,
            location_id: 1,
            ..Default::default()
        }
    }

    #[test]
    fn cashier_inward_history_is_scoped_and_duplicate_conflicts_hide_old_details() {
        let db = Db::open_in_memory().unwrap();
        let yesterday = chrono::Local::now()
            .date_naive()
            .pred_opt()
            .unwrap()
            .to_string();
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at) VALUES ('Test', 'cashier', X'00', X'00', 6, 0, 0);
                 INSERT INTO locations (name, is_default, is_active, created_at, updated_at) VALUES ('Shop', 1, 1, 0, 0);
                 INSERT INTO vendors (name, created_at, updated_at) VALUES ('Private vendor', 0, 0);
                 INSERT INTO items (sku_code, name, unit_code, unit_label, units_per_pack, retail_price_paise, cost_paise, is_active, created_at, updated_at)
                   VALUES ('SKU-1', 'Paint', 'pcs', 'Piece', 1, 1000, 0, 1, 0, 0);",
            )
            .unwrap();
            c.execute(
                "INSERT INTO purchases (purchase_number, vendor_id, location_id, total_paise, bill_number, bill_date, created_by, created_at, updated_at)
                 VALUES ('PRIVATE-INWARD', 1, 1, 100, 'DUP', ?1, 1, ?2, ?2),
                        ('NO-DATE', 1, 1, 300, NULL, NULL, 1, ?2, ?2)",
                params![date_to_ms(&yesterday), now_ms()],
            )
            .unwrap();
        });
        let state = AppState::default();
        *state.db.lock().unwrap() = Some(db);
        *state.session.lock().unwrap() = Some(crate::commands::auth::User {
            id: 1,
            name: "Test".into(),
            role: "cashier".into(),
            is_active: true,
        });
        let app = tauri::test::mock_builder()
            .manage(state)
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let state = app.state::<AppState>();
        let history = || {
            let query = ListQuery {
                filters: [
                    ("from_date".into(), json!(yesterday)),
                    ("to_date".into(), json!(yesterday)),
                ]
                .into_iter()
                .collect(),
                ..Default::default()
            };
            cmd_list_purchases_paged(state.clone(), query).unwrap()
        };
        let all = || cmd_list_purchases_paged(state.clone(), ListQuery::default()).unwrap();
        let summary = || cmd_purchase_period_summary(state.clone(), None, None).unwrap();
        let detail = |id| cmd_get_purchase(state.clone(), id).unwrap();
        let create = |bill: &str, date| {
            cmd_create_inward(
                state.clone(),
                NewPurchase {
                    vendor_id: Some(1),
                    date,
                    notes: None,
                    bill_number: Some(bill.into()),
                    allow_duplicate_bill: false,
                    lines: vec![line(1.0, "pcs", 200)],
                },
            )
        };
        let write_counts = || {
            let db = state.db.lock().unwrap();
            db.as_ref().unwrap().with_raw(|c| {
                c.query_row(
                    "SELECT (SELECT COUNT(*) FROM purchases),
                            (SELECT COUNT(*) FROM purchase_items),
                            (SELECT COUNT(*) FROM stock_movements),
                            (SELECT COUNT(*) FROM stock_balances),
                            (SELECT last_serial FROM daily_counters WHERE prefix = 'PINV' AND date = '')",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                )
            })
        };

        assert_eq!(all().rows[0].purchase_number, "NO-DATE");
        assert_eq!(history().total, 0);
        assert!(detail(1).is_none());
        assert_eq!(detail(2).unwrap().date, today());
        let expected: (i64, i64, i64, i64, Option<i64>) = (2, 0, 0, 0, None);
        assert_eq!(write_counts().unwrap(), expected);
        let rejected =
            serde_json::to_value(create("BACKDATE", Some(yesterday.clone())).unwrap_err()).unwrap();
        assert_eq!(rejected["code"], "validation");
        assert_eq!(
            rejected["user_message"],
            "cashiers can only use today's bill date"
        );
        assert_eq!(write_counts().unwrap(), expected);

        let duplicate = serde_json::to_value(create("DUP", Some(today())).unwrap_err()).unwrap();
        assert_eq!(duplicate["code"], "conflict");
        assert_eq!(
            duplicate["message"],
            "conflict: this bill number is already recorded"
        );
        assert_eq!(duplicate["existing_id"], Value::Null);
        let current = create("TODAY", Some(today())).unwrap();
        let saved = detail(current.id).unwrap();
        assert_eq!((saved.date, saved.total), (today(), 200));
        assert_eq!(saved.items[0].unit_price_paise, 0);
        assert!(matches!(
            create("TODAY", Some(today())),
            Err(AppError::ConflictWith { existing_id, .. }) if existing_id == current.id
        ));
        assert_eq!((all().total, summary().total_paise), (2, 500));
        assert_eq!(
            cmd_purchase_period_summary(
                state.clone(),
                Some(yesterday.clone()),
                Some(yesterday.clone())
            )
            .unwrap()
            .count,
            0
        );

        state.session.lock().unwrap().as_mut().unwrap().role = "owner".into();
        assert_eq!((all().total, summary().total_paise), (3, 600));
        assert_eq!(history().rows[0].purchase_number, "PRIVATE-INWARD");
        assert_eq!(detail(1).unwrap().total, 100);
        assert!(matches!(
            create("DUP", Some(today())),
            Err(AppError::ConflictWith { existing_id: 1, message }) if message.contains("PRIVATE-INWARD")
        ));
        let backdated = create("BACKDATE", Some(yesterday.clone())).unwrap();
        assert_eq!(detail(backdated.id).unwrap().date, yesterday);

        state.session.lock().unwrap().as_mut().unwrap().role = "cashier".into();
        assert!(detail(backdated.id).is_none());
        let defaulted = create("DEFAULT-DATE", None).unwrap();
        assert_eq!(detail(defaulted.id).unwrap().date, today());
    }

    #[test]
    fn base_qty_pcs_passes_through() {
        assert_eq!(base_qty(3.0, "pcs", 12.0), 3.0);
    }

    #[test]
    fn base_qty_box_passes_through() {
        assert_eq!(base_qty(2.0, "box", 12.0), 2.0);
    }

    #[test]
    fn base_qty_mtr_passes_through() {
        assert_eq!(base_qty(1.5, "mtr", 4.0), 1.5);
    }

    #[test]
    fn purchase_total_sums_qty_times_cost() {
        let lines = vec![line(3.0, "pcs", 100), line(2.0, "pcs", 100)];
        let upb = vec![12.0, 12.0];
        // 3 * 100 + 2 * 100 = 300 + 200 = 500 paise.
        assert_eq!(purchase_total(&lines, &upb), 500);
    }

    #[test]
    fn purchase_total_zero_lines() {
        assert_eq!(purchase_total(&[], &[]), 0);
    }

    #[test]
    fn create_inward_rejects_empty() {
        let db = crate::db::Db::open_in_memory().expect("mem db");

        let res = create_inward(
            &db,
            1,
            NewPurchase {
                vendor_id: None,
                date: None,
                notes: None,

                bill_number: None,
                allow_duplicate_bill: false,
                lines: vec![],
            },
        );
        assert!(matches!(res, Err(PurchaseError::EmptyLines)));
    }

    #[test]
    fn create_inward_rejects_a_future_bill_date() {
        let db = crate::db::Db::open_in_memory().expect("mem db");
        let tomorrow = (chrono::Local::now() + chrono::Duration::days(1))
            .format("%Y-%m-%d")
            .to_string();
        let res = create_inward(
            &db,
            1,
            NewPurchase {
                vendor_id: None,
                date: Some(tomorrow),
                notes: None,
                bill_number: None,
                allow_duplicate_bill: false,
                lines: vec![line(1.0, "pcs", 100)],
            },
        );
        assert!(matches!(res, Err(PurchaseError::FutureBillDate)));
    }

    #[test]
    fn create_inward_rejects_bad_qty() {
        let db = crate::db::Db::open_in_memory().expect("mem db");

        let res = create_inward(
            &db,
            1,
            NewPurchase {
                vendor_id: None,
                date: None,
                notes: None,

                bill_number: None,
                allow_duplicate_bill: false,
                lines: vec![InwardLine {
                    item_id: 1,
                    qty: 0.0,
                    unit_type: "pcs".into(),
                    unit_price_paise: 100,
                    location_id: 1,
                    ..Default::default()
                }],
            },
        );
        assert!(matches!(res, Err(PurchaseError::BadQty(0))));
    }

    #[test]
    fn create_inward_accepts_custom_unit_code() {
        let db = Db::open_in_memory().unwrap();
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT INTO sale_units (code, label, quantity_precision)
                 VALUES ('litre', 'Litre', 3), ('roll', 'Roll', 0);
                 INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at)
                 VALUES ('Owner', 'owner', X'00', X'00', 6, 0, 0);
                 INSERT INTO items (sku_code, name, unit_code, unit_label, sell_unit_id, retail_price_paise, cost_paise, created_at, updated_at)
                 SELECT code, label, code, label, id, 100, 50, 0, 0
                 FROM sale_units WHERE code IN ('litre', 'roll') ORDER BY id;
                 INSERT INTO locations (name, is_active, created_at, updated_at)
                 VALUES ('Shop', 1, 0, 0);",
            )
            .unwrap();
        });
        let mut req = NewPurchase {
            vendor_id: None,
            date: None,
            notes: None,
            bill_number: None,
            allow_duplicate_bill: false,
            lines: vec![line(1.5, "litre", 50)],
        };
        let created = create_inward(&db, 1, req.clone()).unwrap();
        let purchase = get(&db, created.id).unwrap().unwrap();
        assert_eq!(purchase.items[0].unit, "litre");
        assert_eq!(purchase.items[0].qty, 1.5);

        req.lines[0].item_id = 2;
        assert!(matches!(
            create_inward(&db, 1, req),
            Err(PurchaseError::FractionalQty(0))
        ));
    }

    #[test]
    fn create_inward_inserts_purchase_items_and_movements_atomically() {
        // E25 + E26 + E28: full atomic flow with sticky cost + box conversion.
        let db = crate::db::Db::open_in_memory().expect("mem db");

        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, is_active, created_at, updated_at) VALUES ('Owner','owner',X'00',X'00',6,1,0,0)",
                [],
            )?;
            c.execute(
                "INSERT INTO items (sku_code, barcode, name, unit_code, unit_label, units_per_pack, retail_price_paise, cost_paise, is_active, created_at, updated_at)
                 VALUES ('TEST-001','1234567890','Red Paint 4L','L','Liter',4,25000,18000,1,0,0)",
                [],
            )?;
            c.execute(
                "INSERT INTO locations (name, zone, is_default, is_active, created_at, updated_at) VALUES ('Main',NULL,1,1,0,0)",
                [],
            )?;
            c.execute(
                "INSERT INTO vendors (name, opening_balance_paise, is_active, created_at, updated_at) VALUES ('Vendor',0,1,0,0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();

        let _res = create_inward(
            &db,
            1,
            NewPurchase {
                vendor_id: Some(1),
                date: Some("2026-06-19".into()),
                notes: Some("opening stock".into()),
                bill_number: None,
                allow_duplicate_bill: false,
                lines: vec![InwardLine {
                    item_id: 1,
                    qty: 3.0,
                    unit_type: "pcs".into(),
                    unit_price_paise: 18000,
                    location_id: 1,
                    ..Default::default()
                }],
            },
        )
        .expect("inward should succeed");

        // Verify atomic state.
        let p = get(&db, 1).expect("query").expect("exists");
        assert_eq!(p.total, 3 * 18000);
        assert_eq!(p.items.len(), 1);
        assert_eq!(p.items[0].qty, 3.0);

        // Stock movement: +3 base units.
        let moves = crate::commands::item_ledger::item_ledger(&db, 1, None, true, 10, 0)
            .expect("moves")
            .rows;
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].qty, 3.0);
        assert_eq!(moves[0].kind, "purchase");
    }

    /// A non-finite qty must be rejected before it reaches the ledger — every
    /// sale path guards the same way.
    #[test]
    fn create_inward_rejects_non_finite_qty() {
        let db = crate::db::Db::open_in_memory().expect("mem db");
        for bad in [f64::INFINITY, f64::NAN] {
            let res = create_inward(
                &db,
                1,
                NewPurchase {
                    vendor_id: None,
                    date: None,
                    notes: None,
                    bill_number: None,
                    allow_duplicate_bill: false,
                    lines: vec![InwardLine {
                        item_id: 1,
                        qty: bad,
                        unit_type: "pcs".into(),
                        unit_price_paise: 100,
                        location_id: 1,
                        ..Default::default()
                    }],
                },
            );
            assert!(
                matches!(res, Err(PurchaseError::BadQty(0))),
                "qty {bad} accepted"
            );
        }
    }

    /// A finite-but-absurd qty saturates `(qty * price) as i64`, which would
    /// pin the vendor outstanding at i64::MAX and poison stock_balances.
    #[test]
    fn create_inward_rejects_saturating_line() {
        let db = crate::db::Db::open_in_memory().expect("mem db");
        let res = create_inward(
            &db,
            1,
            NewPurchase {
                vendor_id: None,
                date: None,
                notes: None,
                bill_number: None,
                allow_duplicate_bill: false,
                lines: vec![InwardLine {
                    item_id: 1,
                    qty: 1e308,
                    unit_type: "pcs".into(),
                    unit_price_paise: 10_000,
                    location_id: 1,
                    ..Default::default()
                }],
            },
        );
        assert!(matches!(res, Err(PurchaseError::LineTooLarge(0))));
    }

    /// Stock booked into a retired bin is stranded: no picker shows it and
    /// `adjust_stock` refuses to touch it. Both writers must agree.
    #[test]
    fn create_inward_rejects_inactive_location() {
        let db = crate::db::Db::open_in_memory().expect("mem db");

        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, is_active, created_at, updated_at) VALUES ('Owner','owner',X'00',X'00',6,1,0,0)",
                [],
            )?;
            c.execute(
                "INSERT INTO items (sku_code, barcode, name, unit_code, unit_label, units_per_pack, retail_price_paise, cost_paise, is_active, created_at, updated_at)
                 VALUES ('TEST-001','1234567890','Red Paint 4L','L','Liter',4,25000,18000,1,0,0)",
                [],
            )?;
            c.execute(
                "INSERT INTO locations (name, zone, is_default, is_active, created_at, updated_at) VALUES ('Old Godown',NULL,0,0,0,0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();

        let res = create_inward(
            &db,
            1,
            NewPurchase {
                vendor_id: None,
                date: None,
                notes: None,
                bill_number: None,
                allow_duplicate_bill: false,
                lines: vec![InwardLine {
                    item_id: 1,
                    qty: 5.0,
                    unit_type: "pcs".into(),
                    unit_price_paise: 18000,
                    location_id: 1,
                    ..Default::default()
                }],
            },
        );
        assert!(matches!(res, Err(PurchaseError::LocationNotFound(0, 1))));
    }

    /// Per-item purchase cost is owner-only; history must not hand it back.
    #[test]
    fn strip_cost_for_role_zeroes_cost_below_owner() {
        let p = Purchase {
            id: 1,
            purchase_number: "PINV-0001".into(),
            vendor_id: None,
            vendor_name: None,
            bill_number: None,
            date: "2026-06-19".into(),
            total: 54_000,
            created_by_name: None,
            created_at: 0,
            location_name: None,
            notes: None,
            line_count: 1,
            items: vec![PurchaseItem {
                item_id: 1,
                item_name: "Red Paint 4L".into(),
                brand_id: None,
                sku_code: "RED-1".into(),
                unit: "pcs".into(),
                qty: 3.0,
                unit_price_paise: 18_000,
                line_total_paise: 54_000,
                purchase_unit_label: None,
                qty_per_purchase_unit: None,
            }],
        };

        let mut owner = p.clone();
        owner.strip_cost_for_role(&Role::Owner);
        assert_eq!(owner.items[0].unit_price_paise, 18_000);
        assert_eq!(owner.items[0].line_total_paise, 54_000);

        for role in [Role::Cashier, Role::Stocker, Role::Public] {
            let mut lower = p.clone();
            lower.strip_cost_for_role(&role);
            assert_eq!(lower.items[0].unit_price_paise, 0, "{role:?} saw cost");
            assert_eq!(lower.items[0].line_total_paise, 0, "{role:?} saw line cost");
            // Header total stays: vendor outstanding already exposes it.
            assert_eq!(lower.total, 54_000);
        }
    }

    /// B5 + B12: the paged list searches number / vendor / notes, counts lines,
    /// and dates an inward without a bill date by its entry time; `get` carries
    /// the audit fields and survives a NULL creator.
    #[test]
    fn list_paged_and_get_carry_numbers_counts_and_audit_fields() {
        let db = crate::db::Db::open_in_memory().expect("mem db");
        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute_batch(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, is_active, created_at, updated_at) VALUES ('Ravi','owner',X'00',X'00',6,1,0,0);
                 INSERT INTO items (sku_code, name, unit_code, unit_label, units_per_pack, retail_price_paise, cost_paise, is_active, created_at, updated_at)
                   VALUES ('RED-1','Red Paint 4L','L','Liter',1,25000,18000,1,0,0), ('BLU-1','Blue Paint 1L','L','Liter',1,9000,6000,1,0,0);
                 INSERT INTO locations (name, zone, is_default, is_active, created_at, updated_at) VALUES ('Main',NULL,1,1,0,0);
                 INSERT INTO vendors (name, opening_balance_paise, is_active, created_at, updated_at) VALUES ('Asian Paints',0,1,0,0);",
            )?;
            Ok(())
        })
        .unwrap();
        let line = |item_id, qty, cost| InwardLine {
            item_id,
            qty,
            unit_type: "pcs".into(),
            unit_price_paise: cost,
            location_id: 1,
            ..Default::default()
        };
        let billed = create_inward(
            &db,
            1,
            NewPurchase {
                vendor_id: Some(1),
                date: Some("2026-06-19".into()),
                notes: None,
                bill_number: None,
                allow_duplicate_bill: false,
                lines: vec![line(1, 3.0, 18_000), line(2, 2.0, 6_000)],
            },
        )
        .unwrap();
        let opening = create_inward(
            &db,
            1,
            NewPurchase {
                vendor_id: None,
                date: None,
                notes: Some("opening stock".into()),
                bill_number: None,
                allow_duplicate_bill: false,
                lines: vec![line(1, 1.0, 18_000)],
            },
        )
        .unwrap();
        let entered = date_to_ms("2026-06-20") + 3_600_000;
        db.with_conn(|c| {
            c.execute(
                "UPDATE purchases SET bill_date = NULL, created_by = NULL, created_at = ?1 WHERE id = ?2",
                params![entered, opening.id],
            )
        })
        .unwrap();

        let ids = |search: &str, from: &str, to: &str| {
            let mut q = ListQuery {
                search: Some(search.into()),
                ..Default::default()
            };
            q.filters.insert("from_date".into(), from.into());
            q.filters.insert("to_date".into(), to.into());
            let page = list_paged(&db, &q, None).unwrap();
            assert_eq!(page.total as usize, page.rows.len());
            page.rows.iter().map(|p| p.id).collect::<Vec<_>>()
        };
        assert_eq!(
            ids("", "2026-06-19", "2026-06-20"),
            vec![opening.id, billed.id]
        );
        assert_eq!(ids("", "2026-06-20", "2026-06-20"), vec![opening.id]);
        assert_eq!(ids("asian", "2026-06-01", "2026-06-30"), vec![billed.id]);
        assert_eq!(ids("OPENING", "2026-06-01", "2026-06-30"), vec![opening.id]);

        let all = list_paged(&db, &ListQuery::default(), None).unwrap();
        let row = all.rows.iter().find(|p| p.id == billed.id).unwrap();
        assert!(
            row.purchase_number.starts_with("PINV-"),
            "{}",
            row.purchase_number
        );
        assert_eq!(row.line_count, 2);
        assert_eq!(
            ids(&row.purchase_number, "2026-06-01", "2026-06-30"),
            vec![billed.id]
        );

        let p = get(&db, billed.id).unwrap().unwrap();
        assert_eq!(p.created_by_name.as_deref(), Some("Ravi"));
        assert_eq!(p.location_name.as_deref(), Some("Main"));
        assert_eq!(
            (
                p.items[0].sku_code.as_str(),
                p.items[0].unit.as_str(),
                p.items[0].line_total_paise
            ),
            ("RED-1", "pcs", 54_000)
        );
        let o = get(&db, opening.id).unwrap().unwrap();
        assert_eq!((o.created_by_name, o.date.as_str()), (None, "2026-06-20"));
    }

    #[test]
    fn create_inward_records_bill_package_and_mrp_and_flags_a_repeat_bill() {
        let db = crate::db::Db::open_in_memory().expect("mem db");
        let pu: i64 = db
            .with_conn(|c| -> anyhow::Result<i64> {
                c.execute_batch(
                    "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, is_active, created_at, updated_at) VALUES ('Owner','owner',X'00',X'00',6,1,0,0);
                     INSERT INTO items (sku_code, name, unit_code, unit_label, units_per_pack, retail_price_paise, cost_paise, is_active, created_at, updated_at)
                       VALUES ('PUTTY-1','Wall Putty','kg','Kilogram',1,5000,0,1,0,0);
                     INSERT INTO locations (name, zone, is_default, is_active, created_at, updated_at) VALUES ('Main',NULL,1,1,0,0);
                     INSERT INTO vendors (name, opening_balance_paise, is_active, created_at, updated_at) VALUES ('Vendor',0,1,0,0);",
                )?;
                Ok(c.query_row("SELECT id FROM purchase_units ORDER BY id LIMIT 1", [], |r| r.get(0))?)
            })
            .unwrap();
        let req = |bill: &str, allow: bool| NewPurchase {
            vendor_id: Some(1),
            date: Some("2026-06-19".into()),
            notes: None,
            bill_number: Some(bill.into()),
            allow_duplicate_bill: allow,
            lines: vec![InwardLine {
                item_id: 1,
                qty: 50.0,
                unit_type: "kg".into(),
                unit_price_paise: 3000,
                location_id: 1,
                purchase_unit_id: Some(pu),
                qty_per_purchase_unit: Some(25.0),
                retail_price_paise: Some(6500),
            }],
        };

        let first = create_inward(&db, 1, req(" AP/2231 ", false)).unwrap();
        assert!(first.purchase_number.starts_with("PINV-"));
        let (bill, pkg, per, mrp): (Option<String>, Option<i64>, Option<f64>, i64) = db
            .with_conn(|c| {
                c.query_row(
                    "SELECT p.bill_number, pi.purchase_unit_id, pi.qty_per_purchase_unit, i.retail_price_paise
                     FROM purchases p JOIN purchase_items pi ON pi.purchase_id = p.id JOIN items i ON i.id = pi.item_id
                     WHERE p.id = ?1",
                    params![first.id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
            })
            .unwrap();
        assert_eq!(
            (bill.as_deref(), pkg, per, mrp),
            (Some("AP/2231"), Some(pu), Some(25.0), 6500)
        );
        let line = &get(&db, first.id).unwrap().unwrap().items[0];
        assert!(line.purchase_unit_label.is_some());
        assert_eq!(line.qty_per_purchase_unit, Some(25.0));

        // Same vendor bill again: refused with the earlier inward, nothing booked.
        match create_inward(&db, 1, req("ap/2231", false)) {
            Err(PurchaseError::DuplicateBill { purchase_id, .. }) => {
                assert_eq!(purchase_id, first.id)
            }
            other => panic!("expected DuplicateBill, got {other:?}"),
        }
        assert_eq!(get(&db, first.id).unwrap().unwrap().line_count, 1);
        let again = create_inward(&db, 1, req("AP/2231", true)).unwrap();
        assert_ne!(again.id, first.id);

        // A non-positive MRP is refused rather than written to the item.
        let mut bad = req("AP/9", false);
        bad.lines[0].retail_price_paise = Some(0);
        assert!(matches!(
            create_inward(&db, 1, bad),
            Err(PurchaseError::BadRetail(0))
        ));
    }

    #[test]
    fn last_cost_returns_none_for_unknown_item() {
        let db = crate::db::Db::open_in_memory().expect("mem db");
        let v = last_cost_for_item(&db, 999).expect("query");
        assert!(v.is_none());
    }

    /// `vendor_id` must be optional — opening stock for a new app often
    /// has no traceable vendor (legacy stock, mixed cash purchases).
    #[test]
    fn create_inward_accepts_null_vendor_for_opening_stock() {
        let db = crate::db::Db::open_in_memory().expect("mem db");

        db.with_conn(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, is_active, created_at, updated_at) VALUES ('Owner','owner',X'00',X'00',6,1,0,0)",
                [],
            )?;
            c.execute(
                "INSERT INTO items (sku_code, barcode, name, unit_code, unit_label, units_per_pack, retail_price_paise, cost_paise, is_active, created_at, updated_at)
                 VALUES ('TEST-001','1234567890','Red Paint 4L','L','Liter',4,25000,18000,1,0,0)",
                [],
            )?;
            c.execute(
                "INSERT INTO locations (name, zone, is_default, is_active, created_at, updated_at) VALUES ('Main',NULL,1,1,0,0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();

        let res = create_inward(
            &db,
            1,
            NewPurchase {
                vendor_id: None,
                date: Some("2026-06-19".into()),
                notes: Some("opening stock".into()),

                bill_number: None,
                allow_duplicate_bill: false,
                lines: vec![InwardLine {
                    item_id: 1,
                    qty: 5.0,
                    unit_type: "pcs".into(),
                    unit_price_paise: 18000,
                    location_id: 1,
                    ..Default::default()
                }],
            },
        )
        .expect("inward with null vendor should succeed (opening stock)");

        assert_eq!(res.id, 1);

        let p = get(&db, 1).expect("query").expect("exists");
        assert_eq!(p.vendor_id, None);
        assert_eq!(p.vendor_name, None);
        assert_eq!(p.total, 5 * 18000);
    }
}
