//! Physical receipts post stock once. Owner completion adds immutable costing snapshots.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::_stock_movements::{insert_stock_movement, StockMovementKind};
use super::_util::nullable;
use super::auth::AppState;
use super::idempotency;
use super::item_groups::{parse_basis, refresh_prices};
use super::vendor_ledger::valid_vendor_payment_mode;
use crate::db::list::{paged_query, sanitize_dir, sanitize_sort, ListPage, ListQuery};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::session::{require_auth, require_role, Role, User};
use crate::units::pricing::{
    dims_match, effective_paise, measure_milli, price_line, rounded_basis_qty, validate_qty,
    PriceBasis, RateBasis, SAFE_MAX,
};

const MAX_QTY: f64 = 1_000_000_000.0;
pub(super) const MAX_PAISE: i64 = 100_000_000_000;
const MAX_LINES: usize = 500;
const PURCHASE_DAY: &str =
    "date(COALESCE(p.bill_date, p.created_at) / 1000.0, 'unixepoch', 'localtime')";

fn validation(message: impl Into<String>) -> AppError {
    AppError::Validation(message.into())
}

fn conflict(message: &str) -> AppError {
    AppError::Conflict(message.into())
}

pub(super) fn db_error(err: AppError) -> AppError {
    match &err {
        AppError::Db(_) => AppError::Internal("Inventory database operation failed".into()),
        AppError::Conflict(message) if message.contains("constraint failed") => {
            conflict("Inventory record conflicts with an existing record or reference")
        }
        _ => err,
    }
}

fn with_db<T>(state: &AppState, f: impl FnOnce(&Db) -> AppResult<T>) -> AppResult<T> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("Database lock poisoned".into()))?;
    f(guard.as_ref().ok_or(AppError::NotUnlocked)?).map_err(db_error)
}

pub(super) fn clean_text<'a>(
    text: Option<&'a str>,
    label: &str,
    max: usize,
) -> AppResult<Option<&'a str>> {
    let text = text.map(str::trim).filter(|s| !s.is_empty());
    if text.is_some_and(|s| s.len() > max || s.contains('\0')) {
        return Err(validation(format!("Invalid {label}")));
    }
    Ok(text)
}

pub(super) fn required_reason(value: &str) -> AppResult<&str> {
    clean_text(Some(value), "reason", 2000)?.ok_or_else(|| validation("A reason is required"))
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub(crate) fn ms_to_date(ms: i64) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms)
        .map(|dt| {
            dt.with_timezone(&chrono::Local)
                .format("%Y-%m-%d")
                .to_string()
        })
        .unwrap_or_default()
}

pub(super) fn parse_date(date: &str) -> AppResult<i64> {
    use chrono::TimeZone;
    let parsed = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .ok()
        .filter(|d| d.format("%Y-%m-%d").to_string() == date)
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .and_then(|d| chrono::Local.from_local_datetime(&d).earliest())
        .ok_or_else(|| validation("Date must be a valid YYYY-MM-DD"))?;
    Ok(parsed.timestamp_millis())
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptKind {
    Purchase,
    Free,
    Opening,
}

impl ReceiptKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Purchase => "purchase",
            Self::Free => "free",
            Self::Opening => "opening",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EntryMode {
    #[default]
    Pieces,
    Sqft,
    Dimensions,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VendorInwardPref {
    pub entry_mode: EntryMode,
    pub dim_unit_id: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReceiptDimensions {
    pub length: f64,
    pub width: f64,
    pub unit_id: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct InwardLine {
    pub item_id: i64,
    pub qty: f64,
    pub entered_unit_id: i64,
    pub dimensions: Option<ReceiptDimensions>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewPurchase {
    pub vendor_id: Option<i64>,
    pub location_id: i64,
    pub receipt_kind: ReceiptKind,
    pub date: Option<String>,
    pub notes: Option<String>,
    pub bill_number: Option<String>,
    pub vendor_preference: Option<VendorInwardPref>,
    pub lines: Vec<InwardLine>,
}

#[derive(Debug, Serialize)]
pub struct PurchaseCreated {
    pub id: i64,
    pub purchase_number: String,
}

#[derive(Debug, Serialize)]
pub struct Purchase {
    pub id: i64,
    pub purchase_number: String,
    pub vendor_id: Option<i64>,
    pub vendor_name: Option<String>,
    pub bill_number: Option<String>,
    pub date: String,
    pub status: String,
    pub receipt_kind: String,
    pub created_by_name: Option<String>,
    pub created_at: i64,
    pub location_id: i64,
    pub location_name: Option<String>,
    pub notes: Option<String>,
    pub line_count: i64,
    pub items: Vec<PurchaseItem>,
    #[serde(flatten)]
    pub economics: Option<PurchaseEconomics>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payments: Option<Vec<InwardPayment>>,
}

#[derive(Debug, Serialize)]
pub struct PurchaseEconomics {
    pub subtotal_paise: i64,
    pub discount_paise: i64,
    pub freight_paise: i64,
    pub tax_paise: i64,
    pub total: i64,
    pub paid_paise: i64,
    pub balance_paise: i64,
}

#[derive(Debug, Serialize)]
pub struct InwardPayment {
    pub id: i64,
    pub amount_paise: i64,
    pub mode: String,
    pub reference: Option<String>,
    pub created_at: i64,
    pub reversed_at: Option<i64>,
    pub reversed_by: Option<i64>,
    pub reversal_reason: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PurchaseItem {
    pub id: i64,
    pub item_id: i64,
    pub item_name: String,
    pub brand_id: Option<i64>,
    pub sku_code: String,
    pub unit: String,
    pub qty: f64,
    pub entered_qty: f64,
    pub entered_unit_id: i64,
    pub entered_unit_code: String,
    pub entered_unit_label: String,
    pub basis_qty: f64,
    pub basis_unit_id: i64,
    pub basis_unit_code: String,
    pub basis_unit_label: String,
    pub piece_qty: f64,
    pub measure: Option<f64>,
    pub measure_unit_label: Option<String>,
    #[serde(flatten)]
    pub cost: Option<PurchaseItemCost>,
}

#[derive(Debug, Serialize)]
pub struct PurchaseItemCost {
    pub cost_known: bool,
    pub cost_rate_milli: Option<i64>,
    pub cost_basis: Option<String>,
    pub rate_source: Option<String>,
    pub gross_paise: Option<i64>,
    pub line_discount_paise: Option<i64>,
    pub tax_paise: Option<i64>,
    pub line_total_paise: Option<i64>,
    pub unit_price_paise: Option<i64>,
}

const PURCHASE_SELECT: &str =
    "SELECT p.id,p.purchase_number,p.vendor_id,v.name,p.bill_number,p.bill_date,p.status,p.receipt_kind,
            u.name,p.created_at,p.location_id,l.name,p.notes,
            (SELECT COUNT(*) FROM purchase_items pi WHERE pi.purchase_id=p.id),
            p.finalized_at,p.subtotal_paise,p.discount_paise,p.freight_paise,p.tax_paise,
            p.total_paise,p.paid_paise,p.balance_paise
       FROM purchases p LEFT JOIN vendors v ON v.id=p.vendor_id
       LEFT JOIN users u ON u.id=p.created_by LEFT JOIN locations l ON l.id=p.location_id";

fn row_to_purchase(r: &Row<'_>, financial: bool) -> rusqlite::Result<Purchase> {
    let created_at = r.get(9)?;
    Ok(Purchase {
        id: r.get(0)?,
        purchase_number: r.get(1)?,
        vendor_id: r.get(2)?,
        vendor_name: r.get(3)?,
        bill_number: r.get(4)?,
        date: ms_to_date(r.get::<_, Option<i64>>(5)?.unwrap_or(created_at)),
        status: r.get(6)?,
        receipt_kind: r.get(7)?,
        created_by_name: r.get(8)?,
        created_at,
        location_id: r.get(10)?,
        location_name: r.get(11)?,
        notes: r.get(12)?,
        line_count: r.get(13)?,
        items: Vec::new(),
        economics: if financial && r.get::<_, Option<i64>>(14)?.is_some() {
            Some(PurchaseEconomics {
                subtotal_paise: r.get(15)?,
                discount_paise: r.get(16)?,
                freight_paise: r.get(17)?,
                tax_paise: r.get(18)?,
                total: r.get(19)?,
                paid_paise: r.get(20)?,
                balance_paise: r.get(21)?,
            })
        } else {
            None
        },
        payments: None,
    })
}

fn read_purchase(
    c: &Connection,
    id: i64,
    allowed_day: Option<&str>,
) -> AppResult<Option<Purchase>> {
    let financial = allowed_day.is_none();
    let Some(mut p) = c
        .query_row(
            &format!("{PURCHASE_SELECT} WHERE p.id=?1 AND (?2 IS NULL OR {PURCHASE_DAY}=?2)"),
            params![id, allowed_day],
            |r| row_to_purchase(r, financial),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let mut stmt = c.prepare(
        "SELECT pi.id,pi.item_id,
                CASE WHEN i.is_default_variation OR i.variation_label='' THEN g.name ELSE g.name||' · '||i.variation_label END,
                g.brand_id,i.sku_code,
                pi.entered_qty,pi.entered_unit_id,pi.entered_unit_code,pi.entered_unit_label,
                pi.basis_qty,pi.basis_unit_id,pi.basis_unit_code,pi.basis_unit_label,
                pi.piece_qty,pi.measure,pi.measure_unit_label,pi.cost_known,pi.cost_rate_milli,
                pi.cost_basis,pi.rate_source,pi.gross_paise,pi.line_discount_paise,pi.tax_paise,pi.net_paise
           FROM purchase_items pi JOIN items i ON i.id=pi.item_id JOIN item_groups g ON g.id=i.group_id
          WHERE pi.purchase_id=?1 ORDER BY pi.id",
    )?;
    let mut rows = stmt.query([id])?;
    while let Some(r) = rows.next()? {
        let measure = r.get(14)?;
        let cost = if financial {
            let rate: Option<i64> = r.get(17)?;
            let basis: Option<String> = r.get(18)?;
            Some(PurchaseItemCost {
                cost_known: r.get(16)?,
                cost_rate_milli: rate,
                cost_basis: basis.clone(),
                rate_source: r.get(19)?,
                gross_paise: r.get(20)?,
                line_discount_paise: r.get(21)?,
                tax_paise: r.get(22)?,
                line_total_paise: r.get(23)?,
                unit_price_paise: rate
                    .zip(basis.as_deref())
                    .map(|(rate, basis)| {
                        effective_paise(RateInputBasis::from_db(basis), rate, measure)
                    })
                    .transpose()?,
            })
        } else {
            None
        };
        p.items.push(PurchaseItem {
            id: r.get(0)?,
            item_id: r.get(1)?,
            item_name: r.get(2)?,
            brand_id: r.get(3)?,
            sku_code: r.get(4)?,
            unit: r.get(11)?,
            qty: r.get(9)?,
            entered_qty: r.get(5)?,
            entered_unit_id: r.get(6)?,
            entered_unit_code: r.get(7)?,
            entered_unit_label: r.get(8)?,
            basis_qty: r.get(9)?,
            basis_unit_id: r.get(10)?,
            basis_unit_code: r.get(11)?,
            basis_unit_label: r.get(12)?,
            piece_qty: r.get(13)?,
            measure,
            measure_unit_label: r.get(15)?,
            cost,
        });
    }
    if financial {
        let mut stmt = c.prepare(
            "SELECT id,amount_paise,mode,reference,created_at,reversed_at,reversed_by,reversal_reason
               FROM vendor_payments WHERE purchase_id=?1 ORDER BY id",
        )?;
        let payments = stmt.query_map([id], |r| {
            Ok(InwardPayment {
                id: r.get(0)?,
                amount_paise: r.get(1)?,
                mode: r.get(2)?,
                reference: r.get(3)?,
                created_at: r.get(4)?,
                reversed_at: r.get(5)?,
                reversed_by: r.get(6)?,
                reversal_reason: r.get(7)?,
            })
        })?;
        p.payments = Some(payments.collect::<rusqlite::Result<_>>()?);
    }
    Ok(Some(p))
}

pub fn get(db: &Db, id: i64) -> AppResult<Option<Purchase>> {
    db.with_conn(|c| read_purchase(c, id, None))
}

fn read_required(c: &Connection, id: i64) -> AppResult<Purchase> {
    read_purchase(c, id, None)?.ok_or_else(|| AppError::NotFound("Inward not found".into()))
}

fn active_location(c: &Connection, id: i64) -> AppResult<()> {
    if !c.query_row(
        "SELECT EXISTS(SELECT 1 FROM locations WHERE id=?1 AND is_active)",
        [id],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(validation("Choose an active stock location"));
    }
    Ok(())
}

fn reject_duplicate(
    c: &Connection,
    vendor: Option<i64>,
    bill: Option<&str>,
    except: Option<i64>,
    day: Option<&str>,
) -> AppResult<()> {
    if let (Some(vendor), Some(bill)) = (vendor, bill) {
        let existing = c.query_row(
            &format!("SELECT p.id,p.purchase_number,{PURCHASE_DAY} FROM purchases p
                       WHERE p.vendor_id=?1 AND p.bill_number=?2 COLLATE NOCASE AND p.status<>'cancelled'
                         AND (?3 IS NULL OR p.id<>?3) ORDER BY p.id LIMIT 1"),
            params![vendor,bill,except],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)),
        ).optional()?;
        if let Some((existing_id, purchase_number, existing_day)) = existing {
            return Err(if day.is_some() && day != existing_day.as_deref() {
                validation("This bill number is already recorded")
            } else {
                AppError::ConflictWith {
                    message: format!("This vendor's bill number is already on {purchase_number}"),
                    existing_id,
                }
            });
        }
    }
    Ok(())
}

fn grid(value: f64, precision: u8) -> bool {
    let scale = if precision == 0 { 1.0 } else { 1000.0 };
    value == (value * scale).round() / scale
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

struct PhysicalLine {
    piece_qty: f64,
    basis_qty: f64,
    measure: Option<f64>,
    entered_code: String,
    entered_label: String,
    basis_id: i64,
    basis_code: String,
    basis_label: String,
    piece_label: String,
}

fn validate_physical_lines(c: &Connection, lines: &[InwardLine]) -> AppResult<Vec<PhysicalLine>> {
    let mut seen = HashSet::with_capacity(lines.len());
    for l in lines {
        if !(0.0 < l.qty && l.qty <= MAX_QTY) {
            return Err(validation(
                "Receipt quantity must be positive and within range",
            ));
        }
        if !seen.insert(l.item_id) {
            return Err(validation("A variation may appear only once per receipt"));
        }
    }
    let inputs = serde_json::to_string(lines).map_err(|_| validation("Invalid receipt lines"))?;
    let mut stmt = c.prepare(
        "SELECT (i.is_active AND g.is_active),g.price_basis,g.whole_units_only,i.measure,
                i.dim_length,i.dim_width,stored_dim.factor_to_base,entered_dim.factor_to_base,
                stock.id,stock.code,stock.label,stock.quantity_precision,stock.dimension_class,
                sell.id,sell.code,sell.label,sell.quantity_precision,
                entered.code,entered.label,entered.quantity_precision,entered.dimension_class,
                entered.base_code,entered.factor_to_base,stock.base_code,stock.factor_to_base
           FROM json_each(?1) input
           LEFT JOIN items i ON i.id=json_extract(input.value,'$.item_id')
           LEFT JOIN item_groups g ON g.id=i.group_id
           LEFT JOIN units stock ON stock.id=g.stock_unit_id
           LEFT JOIN units sell ON sell.id=g.sell_unit_id
           LEFT JOIN units stored_dim ON stored_dim.id=i.dim_unit_id AND stored_dim.base_code='m'
           LEFT JOIN units entered ON entered.id=json_extract(input.value,'$.entered_unit_id')
                                  AND entered.is_active AND NOT entered.is_purchase_packaging
           LEFT JOIN units entered_dim ON entered_dim.id=json_extract(input.value,'$.dimensions.unit_id')
                                      AND entered_dim.is_active AND entered_dim.base_code='m'
          ORDER BY CAST(input.key AS INTEGER)",
    )?;
    let mut rows = stmt.query([inputs])?;
    let mut validated = Vec::with_capacity(lines.len());
    for (index, line) in lines.iter().enumerate() {
        let checked = (|| -> AppResult<PhysicalLine> {
            let r = rows
                .next()?
                .ok_or_else(|| AppError::Internal("Receipt input mismatch".into()))?;
            match r.get::<_, Option<bool>>(0)? {
                None => {
                    return Err(validation(
                        "Variation no longer exists; select another variation",
                    ))
                }
                Some(false) => {
                    return Err(validation(
                        "Archived groups or variations cannot receive stock",
                    ))
                }
                Some(true) => {}
            }
            let basis = parse_basis(&r.get::<_, String>(1)?)?;
            let measure: Option<f64> = r.get(3)?;
            let stock_id: i64 = r.get(8)?;
            let stock_precision: u8 = r.get(11)?;
            let sell_id: i64 = r.get(13)?;
            let sheet = basis == PriceBasis::Sqft && r.get::<_, String>(14)? == "pc";
            let whole = sheet || basis == PriceBasis::PerUnit || r.get::<_, bool>(2)?;
            let piece_precision: u8 = r.get(16)?;
            let entered_code = r
                .get::<_, Option<String>>(17)?
                .ok_or_else(|| validation("Choose an active measurement unit"))?;
            let entered_precision: u8 = r.get(19)?;
            if !grid(line.qty, entered_precision) {
                return Err(validation("Entered quantity exceeds the unit's precision"));
            }
            if let Some(d) = &line.dimensions {
                if !sheet || line.entered_unit_id != sell_id {
                    return Err(validation("Dimensions require a sheet count"));
                }
                let (Some(l), Some(w), Some(stored), Some(entered)) = (
                    r.get::<_, Option<f64>>(4)?,
                    r.get::<_, Option<f64>>(5)?,
                    r.get::<_, Option<f64>>(6)?,
                    r.get::<_, Option<f64>>(7)?,
                ) else {
                    return Err(validation("Choose a length unit and a sized variation"));
                };
                if !dims_match(
                    (l * stored * 1000.0, w * stored * 1000.0),
                    (d.length * entered * 1000.0, d.width * entered * 1000.0),
                )? {
                    return Err(validation(
                        "Vendor dimensions do not match the selected sheet",
                    ));
                }
            }
            let factor = measure.unwrap_or(1.0);
            let (pieces, quantity) = if line.entered_unit_id == sell_id {
                (line.qty, rounded_basis_qty(line.qty, factor))
            } else {
                let same_base =
                    r.get::<_, Option<String>>(21)? == r.get::<_, Option<String>>(23)?;
                if basis == PriceBasis::PerUnit
                    || !same_base
                    || r.get::<_, String>(20)? != r.get::<_, String>(12)?
                {
                    return Err(validation(
                        "Entered unit does not match the variation's stock basis",
                    ));
                }
                let entered_factor: f64 = r
                    .get::<_, Option<f64>>(22)?
                    .ok_or_else(|| validation("Unit has no measured conversion"))?;
                let stock_factor: f64 = r.get(24)?;
                let exact_qty = line.qty * entered_factor / stock_factor;
                let pcs = exact_qty / factor;
                let pieces = if whole { pcs.round() } else { round3(pcs) };
                let canonical = rounded_basis_qty(pieces, factor);
                if (canonical - exact_qty).abs() > 0.0005 {
                    return Err(validation("Vendor quantity does not match the selected variation; correct the bill before posting"));
                }
                (pieces, canonical)
            };
            let quantities_fit = (0.0..=MAX_QTY).contains(&quantity)
                && quantity > 0.0
                && pieces <= MAX_QTY
                && grid(quantity, stock_precision)
                && grid(pieces, piece_precision);
            if !quantities_fit {
                return Err(validation(
                    "Quantity cannot be stored at the variation's stock precision",
                ));
            }
            validate_qty(basis, whole, pieces, quantity, measure, piece_precision)?;
            Ok(PhysicalLine {
                piece_qty: pieces,
                basis_qty: quantity,
                measure,
                entered_code,
                entered_label: r.get(18)?,
                basis_id: stock_id,
                basis_code: r.get(9)?,
                basis_label: r.get(10)?,
                piece_label: r.get(15)?,
            })
        })();
        validated.push(checked.map_err(|err| match err {
            AppError::Validation(msg) => validation(format!("Line {}: {msg}", index + 1)),
            _ => err,
        })?);
    }
    Ok(validated)
}

fn save_vendor_pref(
    c: &Connection,
    vendor: Option<i64>,
    pref: VendorInwardPref,
    now: i64,
    actor: i64,
) -> AppResult<()> {
    let vendor = vendor
        .ok_or_else(|| validation("A vendor is required to remember an inward preference"))?;
    let mode = match (pref.entry_mode, pref.dim_unit_id) {
        (EntryMode::Pieces, None) => "pieces",
        (EntryMode::Sqft, None) => "sqft",
        (EntryMode::Dimensions, Some(unit_id)) => {
            let active_length: bool = c.query_row(
                "SELECT EXISTS(SELECT 1 FROM units WHERE id=?1 AND is_active AND base_code='m')",
                [unit_id],
                |r| r.get(0),
            )?;
            if !active_length {
                return Err(validation("Choose an active length unit for dimensions"));
            }
            "dimensions"
        }
        _ => return Err(validation("Only dimensions mode requires a length unit")),
    };
    c.execute(
        "INSERT INTO vendor_inward_prefs(vendor_id,entry_mode,dim_unit_id,updated_at,updated_by)
         VALUES (?1,?2,?3,?4,?5) ON CONFLICT(vendor_id) DO UPDATE SET entry_mode=excluded.entry_mode,
            dim_unit_id=excluded.dim_unit_id,updated_at=excluded.updated_at,updated_by=excluded.updated_by",
        params![vendor,mode,pref.dim_unit_id,now,actor],
    )?;
    Ok(())
}

pub fn create_inward(db: &Db, actor: i64, req: NewPurchase) -> AppResult<PurchaseCreated> {
    db.with_tx(|c| create_inward_tx(c, actor, req, false, None))
}

fn receive_purchase_draft(
    db: &Db,
    actor: &User,
    req: NewPurchase,
    draft_id: i64,
) -> AppResult<PurchaseCreated> {
    if draft_id <= 0 {
        return Err(validation("A saved purchase draft is required"));
    }
    db.with_tx(|c| {
        let unavailable = || conflict("This purchase draft is no longer available; check the inward records before starting another receipt");
        let posted = c.query_row(
            "SELECT id,purchase_number,created_by FROM purchases WHERE source_draft_id=?1",
            [draft_id],
            |r| Ok((PurchaseCreated { id: r.get(0)?, purchase_number: r.get(1)? }, r.get::<_, Option<i64>>(2)?)),
        ).optional()?;
        if let Some((receipt, created_by)) = posted {
            return if created_by == Some(actor.id) { Ok(receipt) } else { Err(unavailable()) };
        }
        if c.execute(
            "DELETE FROM drafts WHERE id=?1 AND user_id=?2 AND form_type='purchase'",
            params![draft_id, actor.id],
        )? != 1 {
            return Err(unavailable());
        }
        create_inward_tx(c, actor.id, req, !actor.is_owner(), Some(draft_id))
    })
}

fn create_inward_tx(
    c: &Connection,
    actor: i64,
    req: NewPurchase,
    today_only: bool,
    source_draft_id: Option<i64>,
) -> AppResult<PurchaseCreated> {
    if !(1..=MAX_LINES).contains(&req.lines.len()) {
        return Err(validation(format!(
            "A receipt requires 1 to {MAX_LINES} lines"
        )));
    }
    if req.receipt_kind == ReceiptKind::Purchase && req.vendor_id.is_none() {
        return Err(validation("A vendor is required for a purchase receipt"));
    }
    let local_day = today();
    let date = req.date.as_deref().unwrap_or(&local_day);
    let bill_date = parse_date(date)?;
    if date > local_day.as_str() {
        return Err(validation("Bill date cannot be in the future"));
    }
    if today_only && date != local_day {
        return Err(validation("Only owners can backdate receipts"));
    }
    let notes = clean_text(req.notes.as_deref(), "notes", 4000)?;
    let bill = clean_text(req.bill_number.as_deref(), "bill number", 250)?;
    active_location(c, req.location_id)?;
    if let Some(vendor) = req.vendor_id {
        if !c.query_row(
            "SELECT EXISTS(SELECT 1 FROM vendors WHERE id=?1 AND is_active)",
            [vendor],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(validation("Choose an active vendor"));
        }
    }
    reject_duplicate(
        c,
        req.vendor_id,
        bill,
        None,
        today_only.then_some(local_day.as_str()),
    )?;
    let physical = validate_physical_lines(c, &req.lines)?;
    let now = now_ms();
    if let Some(pref) = req.vendor_preference {
        save_vendor_pref(c, req.vendor_id, pref, now, actor)?;
    }
    let serial: i64 = c.query_row(
            "INSERT INTO daily_counters(prefix,date,last_serial) VALUES ('PINV','',1)
             ON CONFLICT(prefix,date) DO UPDATE SET last_serial=last_serial+1 RETURNING last_serial",
            [], |r| r.get(0),
        )?;
    let purchase_number = format!("PINV-{serial:04}");
    let id: i64 = c.query_row(
            "INSERT INTO purchases(purchase_number,vendor_id,location_id,receipt_kind,received_at,created_by,
                 updated_by,notes,bill_number,bill_date,created_at,updated_at,source_draft_id)
              VALUES (?1,?2,?3,?4,?5,?6,?6,?7,?8,?9,?5,?5,?10) RETURNING id",
             params![purchase_number,req.vendor_id,req.location_id,req.receipt_kind.as_str(),now,actor,notes,bill,bill_date,source_draft_id],
            |r| r.get(0),
        )?;
    let mut insert = c.prepare(
            "INSERT INTO purchase_items(purchase_id,item_id,entered_qty,entered_unit_id,entered_unit_code,
               entered_unit_label,basis_unit_id,basis_unit_code,basis_unit_label,basis_qty,piece_qty,
               measure,measure_unit_label,created_at,created_by)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
        )?;
    for (l, p) in req.lines.iter().zip(physical) {
        let measure_label = p
            .measure
            .map(|_| format!("{} / {}", p.basis_label, p.piece_label));
        insert.execute(params![
            id,
            l.item_id,
            l.qty,
            l.entered_unit_id,
            p.entered_code,
            p.entered_label,
            p.basis_id,
            p.basis_code,
            p.basis_label,
            p.basis_qty,
            p.piece_qty,
            p.measure,
            measure_label,
            now,
            actor
        ])?;
    }
    let posted = c.execute(
            "INSERT INTO stock_movements(item_id,location_id,kind_id,qty,basis_unit_id,ref_kind,ref_id,note,created_at,created_by)
             SELECT pi.item_id,?2,k.id,pi.basis_qty,pi.basis_unit_id,'purchase',?1,?3,?4,?5
             FROM purchase_items pi CROSS JOIN stock_movement_kinds k
             WHERE pi.purchase_id=?1 AND k.code='purchase' ORDER BY pi.id",
            params![id,req.location_id,notes,now,actor],
        )?;
    if posted != req.lines.len() {
        return Err(AppError::Internal(
            "Receipt stock posting did not reconcile".into(),
        ));
    }
    Ok(PurchaseCreated {
        id,
        purchase_number,
    })
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum RateInputBasis {
    PerPiece,
    PerBasis,
}

impl RateInputBasis {
    fn from_db(value: &str) -> RateBasis {
        if value == "per_piece" {
            RateBasis::PerPiece
        } else {
            RateBasis::PerBasis
        }
    }
    fn value(self) -> RateBasis {
        match self {
            Self::PerPiece => RateBasis::PerPiece,
            Self::PerBasis => RateBasis::PerBasis,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct EnteredRate {
    rate_milli: i64,
    rate_basis: RateInputBasis,
}

fn explicit_cost<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<EnteredRate>, D::Error> {
    Option::deserialize(d)
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct LineCost {
    line_id: i64,
    entered_qty: f64,
    #[serde(deserialize_with = "explicit_cost")]
    cost: Option<EnteredRate>,
    #[serde(default)]
    line_discount_paise: i64,
    mrp: Option<EnteredRate>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PaidNow {
    amount_paise: i64,
    mode: String,
    reference: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CompleteInward {
    purchase_id: i64,
    lines: Vec<LineCost>,
    #[serde(default)]
    discount_paise: i64,
    #[serde(default)]
    freight_paise: i64,
    #[serde(default)]
    tax_paise: i64,
    paid_now: Option<PaidNow>,
}

fn amount(value: i64) -> AppResult<i64> {
    if !(0..=MAX_PAISE).contains(&value) {
        return Err(validation("Amount is outside the allowed paise range"));
    }
    Ok(value)
}

fn basis_rate(rate: i64, mode: RateBasis, measure: Option<f64>) -> AppResult<i64> {
    effective_paise(mode, rate, measure)?;
    if mode == RateBasis::PerPiece {
        if let Some(m) = measure {
            let divisor = i128::from(measure_milli(m)?);
            let converted = (i128::from(rate) * 1000 + divisor / 2) / divisor;
            if converted > SAFE_MAX as i128 || (rate > 0 && converted == 0) {
                return Err(validation(
                    "Rate cannot be represented in milli-paise per basis unit",
                ));
            }
            return Ok(converted as i64);
        }
    }
    Ok(rate)
}

pub fn complete_inward(db: &Db, actor: i64, req: CompleteInward) -> AppResult<Purchase> {
    db.with_tx(|c| {
        let id = complete_inward_tx(c, actor, &req)?;
        read_required(c, id)
    })
}

fn complete_inward_tx(c: &Connection, actor: i64, req: &CompleteInward) -> AppResult<i64> {
    let id = req.purchase_id;
    let discount = amount(req.discount_paise)?;
    let freight = amount(req.freight_paise)?;
    let tax = amount(req.tax_paise)?;
    let paid = amount(req.paid_now.as_ref().map_or(0, |p| p.amount_paise))?;
    let mut submitted = HashMap::with_capacity(req.lines.len().min(MAX_LINES));
    if req.lines.len() > MAX_LINES
        || req
            .lines
            .iter()
            .any(|line| submitted.insert(line.line_id, line).is_some())
    {
        return Err(validation("Provide each received line once"));
    }
    let (status, kind, vendor, linked_payment): (String, String, Option<i64>, bool) = c.query_row(
            "SELECT status,receipt_kind,vendor_id,EXISTS(SELECT 1 FROM vendor_payments WHERE purchase_id=p.id)
               FROM purchases p WHERE id=?1", [id],
            |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
        )?;
    if status != "received" {
        return Err(conflict("Only a received inward may be completed"));
    }
    if linked_payment {
        return Err(conflict(
            "A received inward cannot already have linked payments",
        ));
    }
    let source = match kind.as_str() {
        "purchase" => "vendor",
        "free" => "free",
        _ => "opening",
    };
    if kind == "purchase" && vendor.is_none() {
        return Err(validation("A vendor is required to complete a purchase"));
    }
    if kind != "purchase" && (discount != 0 || freight != 0 || tax != 0 || req.paid_now.is_some()) {
        return Err(validation(
            "Free and opening receipts cannot carry bill economics or payments",
        ));
    }
    let payment = if let Some(p) = &req.paid_now {
        if paid == 0 || !valid_vendor_payment_mode(&p.mode) {
            return Err(validation(
                "Paid now needs a positive amount and a valid payment mode",
            ));
        }
        Some((
            p.mode.as_str(),
            clean_text(p.reference.as_deref(), "payment reference", 250)?,
        ))
    } else {
        None
    };
    let mut stmt = c.prepare(
            "SELECT id,item_id,entered_qty,piece_qty,basis_qty,measure FROM purchase_items WHERE purchase_id=?1 ORDER BY id",
        )?;
    let snapshots = stmt
        .query_map([id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, f64>(3)?,
                r.get::<_, f64>(4)?,
                r.get::<_, Option<f64>>(5)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let auto_free = kind == "free" && submitted.is_empty();
    if snapshots.is_empty() || (!auto_free && submitted.len() != snapshots.len()) {
        return Err(validation("Complete every received line exactly once"));
    }
    let mut update = c.prepare(
        "UPDATE purchase_items SET cost_known=1,cost_rate_milli=?2,cost_basis=?3,rate_source=?4,
                gross_paise=?5,line_discount_paise=?6,tax_paise=0,net_paise=?7 WHERE id=?1",
    )?;
    let mut catalogue = c.prepare(
        "UPDATE items SET cost_rate_override_milli=COALESCE(?2,cost_rate_override_milli),
                retail_rate_override_milli=COALESCE(?3,retail_rate_override_milli),
                is_unpriced=CASE WHEN ?3 IS NULL THEN is_unpriced ELSE 0 END WHERE id=?1",
    )?;
    let mut subtotal = 0;
    for (line_id, item_id, entered_qty, pieces, basis_qty, measure) in snapshots {
        let input = submitted.remove(&line_id);
        if !auto_free && !input.is_some_and(|l| l.entered_qty == entered_qty) {
            return Err(validation(
                "Costing line and quantity must match the physical receipt",
            ));
        }
        let line_discount = amount(input.map_or(0, |l| l.line_discount_paise))?;
        if kind != "purchase" && line_discount != 0 {
            return Err(validation("Only purchases can carry line discounts"));
        }
        let entered = input.and_then(|l| l.cost).or_else(|| {
            auto_free.then_some(EnteredRate {
                rate_milli: 0,
                rate_basis: RateInputBasis::PerBasis,
            })
        });
        let cost = if let Some(entered) = entered {
            let rate = entered.rate_milli;
            if (kind == "purchase" && rate <= 0) || (kind == "free" && rate != 0) {
                return Err(validation(
                    "Purchases require positive cost; free goods require true zero",
                ));
            }
            let mode = entered.rate_basis.value();
            let gross = amount(price_line(mode, pieces, basis_qty, rate)?)?;
            if line_discount > gross {
                return Err(validation("Line discount exceeds gross cost"));
            }
            let net = gross - line_discount;
            subtotal = amount(subtotal + net)?;
            update.execute(params![
                line_id,
                rate,
                mode.as_str(),
                source,
                gross,
                line_discount,
                net
            ])?;
            Some(basis_rate(rate, mode, measure)?)
        } else if kind == "opening" {
            None
        } else {
            return Err(validation("Enter a cost for every received line"));
        };
        let mrp = input
            .and_then(|l| l.mrp)
            .map(|r| basis_rate(r.rate_milli, r.rate_basis.value(), measure))
            .transpose()?;
        if cost.is_some() || mrp.is_some() {
            catalogue.execute(params![item_id, cost, mrp])?;
        }
    }
    if discount > subtotal {
        return Err(validation("Bill discount exceeds subtotal"));
    }
    let total = if kind == "purchase" {
        amount(subtotal - discount + freight + tax)?
    } else {
        0
    };
    if (kind == "purchase" && total == 0) || paid > total {
        return Err(validation(
            "Purchase total must be positive and paid amount cannot exceed it",
        ));
    }
    let now = now_ms();
    refresh_prices(
        c,
        "i.id IN (SELECT item_id FROM purchase_items WHERE purchase_id=?1)",
        id,
        actor,
    )?;
    // Two completions on shared variations can occur within one millisecond.
    let latest: Option<i64> = c.query_row(
            "SELECT MAX(p.finalized_at) FROM purchases p JOIN purchase_items pi ON pi.purchase_id=p.id
             WHERE p.status='finalized' AND pi.cost_known
               AND pi.item_id IN (SELECT item_id FROM purchase_items WHERE purchase_id=?1 AND cost_known)",
            [id], |r| r.get(0),
        )?;
    let finalized = latest.map_or(now, |at| now.max(at.saturating_add(1)));
    c.execute(
        "UPDATE purchases SET status='finalized',finalized_at=?11,updated_at=?2,updated_by=?3,
                subtotal_paise=?4,discount_paise=?5,freight_paise=?6,tax_paise=?7,
                total_paise=?8,paid_paise=?9,balance_paise=?10 WHERE id=?1",
        params![
            id,
            now,
            actor,
            subtotal,
            discount,
            freight,
            tax,
            total,
            paid,
            total - paid,
            finalized
        ],
    )?;
    if let Some((mode, reference)) = payment {
        c.execute(
                "INSERT INTO vendor_payments(vendor_id,purchase_id,mode,amount_paise,reference,created_at,created_by)
                 VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![vendor,id,mode,paid,reference,now,actor],
            )?;
    }
    Ok(id)
}

/// Post one opening receipt within the caller's import row transaction.
pub(super) fn post_opening_stock(
    conn: &Connection,
    actor: &User,
    item_id: i64,
    location_id: i64,
    entered_qty: f64,
    entered_unit_id: i64,
    cost_milli_per_sell_unit: Option<i64>,
) -> AppResult<i64> {
    require_role(actor, &[Role::Owner])?;
    if conn.is_autocommit() {
        return Err(AppError::Internal(
            "Opening receipt requires an active transaction".into(),
        ));
    }
    let receipt = create_inward_tx(
        conn,
        actor.id,
        NewPurchase {
            vendor_id: None,
            location_id,
            receipt_kind: ReceiptKind::Opening,
            date: None,
            notes: Some("Opening stock import".into()),
            bill_number: None,
            vendor_preference: None,
            lines: vec![InwardLine {
                item_id,
                qty: entered_qty,
                entered_unit_id,
                dimensions: None,
            }],
        },
        false,
        None,
    )?;
    let line_id = conn.query_row(
        "SELECT id FROM purchase_items WHERE purchase_id=?1",
        [receipt.id],
        |r| r.get(0),
    )?;
    complete_inward_tx(
        conn,
        actor.id,
        &CompleteInward {
            purchase_id: receipt.id,
            lines: vec![LineCost {
                line_id,
                entered_qty,
                cost: cost_milli_per_sell_unit.map(|rate_milli| EnteredRate {
                    rate_milli,
                    rate_basis: RateInputBasis::PerPiece,
                }),
                line_discount_paise: 0,
                mrp: None,
            }],
            discount_paise: 0,
            freight_paise: 0,
            tax_paise: 0,
            paid_now: None,
        },
    )
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct InwardHeaderUpdate {
    // Keep omitted fields distinct from explicit clears in the request fingerprint.
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Option::is_none"
    )]
    bill_number: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Option::is_none"
    )]
    date: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Option::is_none"
    )]
    notes: Option<Option<String>>,
}

#[cfg(test)]
fn update_inward_header(
    db: &Db,
    actor: i64,
    id: i64,
    patch: InwardHeaderUpdate,
) -> AppResult<Purchase> {
    db.with_tx(|c| {
        let id = update_inward_header_tx(c, actor, id, &patch)?;
        read_required(c, id)
    })
}

fn update_inward_header_tx(
    c: &Connection,
    actor: i64,
    id: i64,
    patch: &InwardHeaderUpdate,
) -> AppResult<i64> {
    let (status, vendor, old_bill, old_date, old_notes): (
        _,
        Option<i64>,
        Option<String>,
        Option<i64>,
        Option<String>,
    ) = c.query_row(
        "SELECT status,vendor_id,bill_number,bill_date,notes FROM purchases WHERE id=?1",
        [id],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
            ))
        },
    )?;
    if status == "cancelled" {
        return Err(conflict("Cancelled inwards cannot be amended"));
    }
    let bill = match &patch.bill_number {
        Some(value) => clean_text(value.as_deref(), "bill number", 250)?,
        None => old_bill.as_deref(),
    };
    let notes = match &patch.notes {
        Some(value) => clean_text(value.as_deref(), "notes", 4000)?,
        None => old_notes.as_deref(),
    };
    let date = match &patch.date {
        Some(Some(date)) => {
            let ms = parse_date(date)?;
            if date > &today() {
                return Err(validation("Bill date cannot be in the future"));
            }
            Some(ms)
        }
        Some(None) => None,
        None => old_date,
    };
    reject_duplicate(c, vendor, bill, Some(id), None)?;
    let now = now_ms();
    let old_day = old_date.map(ms_to_date);
    let new_day = date.map(ms_to_date);
    let mut changed = false;
    for (field, old, new) in [
        ("bill_number", old_bill.as_deref(), bill),
        ("bill_date", old_day.as_deref(), new_day.as_deref()),
        ("notes", old_notes.as_deref(), notes),
    ] {
        if old != new {
            c.execute("INSERT INTO purchase_header_history(purchase_id,field,old_value,new_value,edited_by,edited_at)
                           VALUES (?1,?2,?3,?4,?5,?6)",params![id,field,old,new,actor,now])?;
            changed = true;
        }
    }
    if changed {
        c.execute("UPDATE purchases SET bill_number=?2,bill_date=?3,notes=?4,updated_by=?5,updated_at=?6 WHERE id=?1",
                params![id,bill,date,notes,actor,now])?;
    }
    Ok(id)
}

const LATEST_COST: &str = "SELECT p.id,pi.cost_rate_milli,pi.cost_basis,pi.measure
       FROM purchase_items pi JOIN purchases p ON p.id=pi.purchase_id
      WHERE pi.item_id=?1 AND p.status='finalized' AND pi.cost_known
      ORDER BY p.finalized_at DESC,p.id DESC,pi.id DESC LIMIT 1";

type CostSnapshot = (i64, i64, String, Option<f64>);

fn latest_cost(c: &Connection, item_id: i64) -> AppResult<Option<CostSnapshot>> {
    Ok(c.query_row(LATEST_COST, [item_id], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
    })
    .optional()?)
}

pub fn last_cost_for_item(db: &Db, item_id: i64) -> AppResult<Option<i64>> {
    db.with_raw(|c| {
        latest_cost(c, item_id)?
            .map(|(_, rate, mode, measure)| {
                effective_paise(RateInputBasis::from_db(&mode), rate, measure)
            })
            .transpose()
    })
}

#[cfg(test)]
fn void_inward(db: &Db, actor: i64, id: i64, reason: &str) -> AppResult<()> {
    db.with_tx(|c| void_inward_tx(c, actor, id, reason))
}

fn void_inward_tx(c: &Connection, actor: i64, id: i64, reason: &str) -> AppResult<()> {
    let reason = required_reason(reason)?;
    let (status, paid, paid_rows, balance_ok, lines): (String, i64, bool, bool, i64) = c.query_row(
            "SELECT status,paid_paise,EXISTS(SELECT 1 FROM vendor_payments WHERE purchase_id=p.id AND reversed_at IS NULL),
                    balance_paise=total_paise-paid_paise,(SELECT COUNT(*) FROM purchase_items WHERE purchase_id=p.id)
             FROM purchases p WHERE id=?1", [id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)),
        )?;
    if status == "cancelled" {
        return Err(conflict("This inward is already cancelled"));
    }
    if paid != 0 || paid_rows {
        return Err(conflict(
            "Reverse all linked vendor payments before voiding",
        ));
    }
    if !balance_ok {
        return Err(conflict("Purchase payment totals do not reconcile"));
    }
    let lines = usize::try_from(lines)
        .map_err(|_| AppError::Internal("Invalid receipt line count".into()))?;
    let insufficient: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM purchase_items pi JOIN purchases p ON p.id=pi.purchase_id
                LEFT JOIN stock_balances sb ON sb.item_id=pi.item_id AND sb.location_id=p.location_id
                WHERE p.id=?1 GROUP BY pi.item_id,sb.qty HAVING COALESCE(sb.qty,0)-SUM(pi.basis_qty)<0)",
            [id], |r| r.get(0),
        )?;
    if insufficient {
        return Err(conflict(
            "Cannot void: stock at the receipt location is insufficient",
        ));
    }
    // Revert a matching current override only if this receipt supplied the latest finalized cost.
    let mut active_costs = c.prepare(
            "WITH known AS (
                SELECT pi.item_id,pi.purchase_id,pi.cost_rate_milli,pi.cost_basis,pi.measure,
                       ROW_NUMBER() OVER (PARTITION BY pi.item_id ORDER BY p.finalized_at DESC,p.id DESC,pi.id DESC) AS n
                  FROM purchase_items pi JOIN purchases p ON p.id=pi.purchase_id
                 WHERE p.status='finalized' AND pi.cost_known
                   AND pi.item_id IN (SELECT item_id FROM purchase_items WHERE purchase_id=?1 AND cost_known)
             )
             SELECT i.id,i.cost_rate_override_milli,k.cost_rate_milli,k.cost_basis,k.measure,
                    prior.cost_rate_milli,prior.cost_basis,prior.measure
               FROM known k JOIN items i ON i.id=k.item_id
               LEFT JOIN known prior ON prior.item_id=k.item_id AND prior.n=2
              WHERE k.n=1 AND k.purchase_id=?1",
        )?;
    let active_costs = active_costs
        .query_map([id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<f64>>(4)?,
                r.get::<_, Option<i64>>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<f64>>(7)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let now = now_ms();
    let reversed = c.execute(
            "INSERT INTO stock_movements(item_id,location_id,kind_id,qty,basis_unit_id,ref_kind,ref_id,note,created_at,created_by)
             SELECT pi.item_id,p.location_id,k.id,-pi.basis_qty,pi.basis_unit_id,'purchase',p.id,?2,?3,?4
               FROM purchase_items pi JOIN purchases p ON p.id=pi.purchase_id CROSS JOIN stock_movement_kinds k
              WHERE p.id=?1 AND k.code='adjustment' ORDER BY pi.id",
            params![id,reason,now,actor],
        )?;
    if reversed == 0 || reversed != lines {
        return Err(AppError::Internal(
            "Receipt stock reversal did not reconcile".into(),
        ));
    }
    c.execute(
        "UPDATE purchases SET status='cancelled',voided_at=?2,voided_by=?3,void_reason=?4,
                   updated_at=?2,updated_by=?3 WHERE id=?1",
        params![id, now, actor, reason],
    )?;
    for (item, current, rate, mode, measure, prior_rate, prior_mode, prior_measure) in active_costs
    {
        if current == Some(basis_rate(rate, RateInputBasis::from_db(&mode), measure)?) {
            let replacement = prior_rate
                .zip(prior_mode)
                .map(|(rate, mode)| basis_rate(rate, RateInputBasis::from_db(&mode), prior_measure))
                .transpose()?;
            c.execute(
                "UPDATE items SET cost_rate_override_milli=?2 WHERE id=?1",
                params![item, replacement],
            )?;
        }
    }
    refresh_prices(
        c,
        "i.id IN (SELECT item_id FROM purchase_items WHERE purchase_id=?1 AND cost_known)",
        id,
        actor,
    )?;
    Ok(())
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AdjustStockRequest {
    pub item_id: i64,
    pub qty: f64,
    pub location_id: i64,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdjustStockResult {
    pub new_qty: f64,
}

pub fn adjust_stock(db: &Db, actor: i64, req: AdjustStockRequest) -> AppResult<AdjustStockResult> {
    db.with_tx(|c| adjust_stock_tx(c, actor, &req))
}

fn adjust_stock_tx(
    c: &Connection,
    actor: i64,
    req: &AdjustStockRequest,
) -> AppResult<AdjustStockResult> {
    let note = required_reason(req.notes.as_deref().unwrap_or_default())?;
    if !(0.0 < req.qty.abs() && req.qty.abs() <= MAX_QTY) {
        return Err(validation("Invalid adjustment quantity"));
    }
    active_location(c, req.location_id)?;
    let (precision, active, current): (u8,bool,f64) = c.query_row(
            "SELECT u.quantity_precision,(i.is_active AND g.is_active),COALESCE(sb.qty,0)
               FROM items i JOIN item_groups g ON g.id=i.group_id JOIN units u ON u.id=g.stock_unit_id
               LEFT JOIN stock_balances sb ON sb.item_id=i.id AND sb.location_id=?2 WHERE i.id=?1",
            params![req.item_id,req.location_id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
        )?;
    if !grid(req.qty, precision) {
        return Err(validation("Adjustment exceeds the stock unit precision"));
    }
    if req.qty > 0.0 && !active {
        return Err(conflict("Archived stock cannot be increased"));
    }
    if current + req.qty < 0.0 {
        return Err(validation(format!(
            "Only {current} in stock at this location"
        )));
    }
    insert_stock_movement(
        c,
        req.item_id,
        req.location_id,
        req.qty,
        StockMovementKind::Adjustment,
        None,
        Some(note),
        now_ms(),
        actor,
    )?;
    let new_qty = c.query_row(
        "SELECT COALESCE(SUM(qty),0) FROM stock_balances WHERE item_id=?1",
        [req.item_id],
        |r| r.get(0),
    )?;
    Ok(AdjustStockResult { new_qty })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_create_inward(
    state: State<'_, AppState>,
    req: NewPurchase,
    draft_id: i64,
) -> AppResult<PurchaseCreated> {
    let user = require_auth("cmd_create_inward", state.inner())?;
    with_db(state.inner(), |db| {
        let session = state
            .session
            .lock()
            .map_err(|_| AppError::Internal("Session lock poisoned".into()))?;
        if !session.as_ref().is_some_and(|current| {
            current.is_active && current.id == user.id && current.role == user.role.as_db()
        }) {
            return Err(AppError::NotUnlocked);
        }
        receive_purchase_draft(db, &user, req, draft_id)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_complete_inward(
    state: State<'_, AppState>,
    req: CompleteInward,
    request_id: String,
) -> AppResult<Purchase> {
    let user = require_auth("cmd_complete_inward", state.inner())?;
    require_role(&user, &[Role::Owner])?;
    with_db(state.inner(), |db| {
        db.with_tx(|c| {
            let id =
                idempotency::run(c, &request_id, user.id, "cmd_complete_inward", &req, || {
                    complete_inward_tx(c, user.id, &req)
                })?;
            read_required(c, id)
        })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_update_inward_header(
    state: State<'_, AppState>,
    id: i64,
    patch: InwardHeaderUpdate,
    request_id: String,
) -> AppResult<Purchase> {
    let user = require_auth("cmd_update_inward_header", state.inner())?;
    require_role(&user, &[Role::Owner])?;
    with_db(state.inner(), |db| {
        db.with_tx(|c| {
            let id = idempotency::run(
                c,
                &request_id,
                user.id,
                "cmd_update_inward_header",
                &(id, &patch),
                || update_inward_header_tx(c, user.id, id, &patch),
            )?;
            read_required(c, id)
        })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_void_inward(
    state: State<'_, AppState>,
    id: i64,
    reason: String,
    request_id: String,
) -> AppResult<()> {
    let user = require_auth("cmd_void_inward", state.inner())?;
    require_role(&user, &[Role::Owner])?;
    with_db(state.inner(), |db| {
        db.with_tx(|c| {
            idempotency::run(
                c,
                &request_id,
                user.id,
                "cmd_void_inward",
                &(id, &reason),
                || void_inward_tx(c, user.id, id, &reason),
            )
        })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_last_cost(state: State<'_, AppState>, item_id: i64) -> AppResult<Option<i64>> {
    let user = require_auth("cmd_last_cost", state.inner())?;
    require_role(&user, &[Role::Owner])?;
    with_db(state.inner(), |db| last_cost_for_item(db, item_id))
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_get_vendor_inward_pref(
    state: State<'_, AppState>,
    vendor_id: i64,
) -> AppResult<VendorInwardPref> {
    require_auth("cmd_get_vendor_inward_pref", state.inner())?;
    with_db(state.inner(), |db| {
        db.with_raw(|c| {
        Ok(c.query_row(
            "SELECT p.entry_mode,p.dim_unit_id FROM vendor_inward_prefs p LEFT JOIN units u ON u.id=p.dim_unit_id
             WHERE p.vendor_id=?1 AND (p.dim_unit_id IS NULL OR u.is_active)",
            [vendor_id], |r| Ok(VendorInwardPref {
                entry_mode: match r.get::<_,String>(0)?.as_str() {
                    "sqft" => EntryMode::Sqft, "dimensions" => EntryMode::Dimensions, _ => EntryMode::Pieces,
                },
                dim_unit_id: r.get(1)?,
            }),
        ).optional()?.unwrap_or_default())
    })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_get_purchase(state: State<'_, AppState>, id: i64) -> AppResult<Option<Purchase>> {
    let user = require_auth("cmd_get_purchase", state.inner())?;
    let day = (!user.is_owner()).then(today);
    with_db(state.inner(), |db| {
        db.with_conn(|c| read_purchase(c, id, day.as_deref()))
    })
}

type SqlArgs = Vec<Box<dyn rusqlite::ToSql>>;

fn date_filters(
    from: Option<&str>,
    to: Option<&str>,
    day: Option<&str>,
    wheres: &mut Vec<String>,
    args: &mut SqlArgs,
) -> AppResult<()> {
    if let Some(day) = day {
        wheres.push(format!("{PURCHASE_DAY}=?"));
        args.push(Box::new(day.to_owned()));
    }
    for (date, upper) in [(from, false), (to, true)] {
        if let Some(date) = date.filter(|d| !d.is_empty()) {
            if upper {
                let next = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
                    .ok()
                    .and_then(|d| d.succ_opt())
                    .ok_or_else(|| validation("Invalid end date"))?;
                parse_date(date)?;
                args.push(Box::new(parse_date(&next.format("%Y-%m-%d").to_string())?));
                wheres.push("COALESCE(p.bill_date,p.created_at)<?".into());
            } else {
                args.push(Box::new(parse_date(date)?));
                wheres.push("COALESCE(p.bill_date,p.created_at)>=?".into());
            }
        }
    }
    Ok(())
}

fn list_paged(db: &Db, query: &ListQuery, day: Option<&str>) -> AppResult<ListPage<Purchase>> {
    let financial = day.is_none();
    let mut sorts = vec!["bill_date", "purchase_number", "bill_number", "created_at"];
    if financial {
        sorts.push("total_paise");
    }
    let sort = sanitize_sort(query.sort_field.as_deref(), &sorts, "bill_date");
    let sort_col = if sort == "bill_date" {
        "COALESCE(p.bill_date,p.created_at)".to_owned()
    } else {
        format!("p.{sort}")
    };
    let dir = sanitize_dir(query.sort_dir.as_deref());
    let order = format!(" ORDER BY {sort_col} {dir},p.id {dir} LIMIT ? OFFSET ?");
    db.with_raw(|c| {
        let mut wheres = Vec::new();
        let mut args: SqlArgs = Vec::new();
        if let Some(q) = query.search.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
            wheres.push("(p.purchase_number LIKE ? OR p.bill_number LIKE ? OR v.name LIKE ? OR p.notes LIKE ?)".into());
            for _ in 0..4 { args.push(Box::new(format!("%{q}%"))); }
        }
        if let Some(id) = query.filters.get("vendor_id").and_then(|v| v.as_i64()) {
            wheres.push("p.vendor_id=?".into());
            args.push(Box::new(id));
        }
        if let Some(status) = query.filters.get("status").and_then(|v| v.as_str()) {
            if !matches!(status,"received"|"finalized"|"cancelled") { return Err(validation("Invalid receipt status")); }
            wheres.push("p.status=?".into());
            args.push(Box::new(status.to_owned()));
        }
        date_filters(query.filters.get("from_date").and_then(|v| v.as_str()),
            query.filters.get("to_date").and_then(|v| v.as_str()),day,&mut wheres,&mut args)?;
        args.push(Box::new(query.limit.unwrap_or(25).clamp(1,100)));
        args.push(Box::new(query.offset.unwrap_or(0).max(0)));
        let wheres = wheres.iter().map(String::as_str).collect::<Vec<_>>();
        let (rows,total) = paged_query(c,PURCHASE_SELECT,
            "SELECT COUNT(*) FROM purchases p LEFT JOIN vendors v ON v.id=p.vendor_id",
            &wheres,&order,&args, |r| row_to_purchase(r,financial))?;
        Ok(ListPage { rows,total })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_purchases_paged(
    state: State<'_, AppState>,
    query: ListQuery,
) -> AppResult<ListPage<Purchase>> {
    let user = require_auth("cmd_list_purchases_paged", state.inner())?;
    let day = (!user.is_owner()).then(today);
    with_db(state.inner(), |db| list_paged(db, &query, day.as_deref()))
}

#[derive(Debug, Serialize)]
pub struct PurchasePeriodSummary {
    pub count: i64,
    pub total_paise: i64,
    pub avg_paise: i64,
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_purchase_period_summary(
    state: State<'_, AppState>,
    from_date: Option<String>,
    to_date: Option<String>,
) -> AppResult<PurchasePeriodSummary> {
    let user = require_auth("cmd_purchase_period_summary", state.inner())?;
    require_role(&user, &[Role::Owner])?;
    with_db(state.inner(), |db| {
        db.with_raw(|c| {
        let mut wheres = vec!["p.status='finalized' AND p.receipt_kind='purchase'".into()];
        let mut args = Vec::new();
        date_filters(from_date.as_deref(),to_date.as_deref(),None,&mut wheres,&mut args)?;
        let sql = format!("SELECT COUNT(*),COALESCE(SUM(total_paise),0),CAST(COALESCE(AVG(total_paise),0) AS INTEGER)
                           FROM purchases p WHERE {}",wheres.join(" AND "));
        let args: Vec<&dyn rusqlite::ToSql> = args.iter().map(|a| a.as_ref()).collect();
        Ok(c.query_row(&sql,args.as_slice(), |r| Ok(PurchasePeriodSummary {
            count: r.get(0)?,total_paise: r.get(1)?,avg_paise: r.get(2)?,
        }))?)
    })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_adjust_stock(
    state: State<'_, AppState>,
    req: AdjustStockRequest,
    request_id: String,
) -> AppResult<AdjustStockResult> {
    let user = require_auth("cmd_adjust_stock", state.inner())?;
    require_role(&user, &[Role::Owner])?;
    with_db(state.inner(), |db| {
        db.with_tx(|c| {
            // JSON float parsing can change a fractional stock sum by one bit on replay.
            let bits = idempotency::run(c, &request_id, user.id, "cmd_adjust_stock", &req, || {
                adjust_stock_tx(c, user.id, &req).map(|result| result.new_qty.to_bits())
            })?;
            let new_qty = f64::from_bits(bits);
            if !new_qty.is_finite() {
                return Err(AppError::Internal("Invalid stock balance".into()));
            }
            Ok(AdjustStockResult { new_qty })
        })
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::commands::vendor_ledger::{
        reverse_vendor_payment, vendor_ledger_impl, vendor_outstanding_impl,
    };
    use serde_json::{json, Value};
    use tauri::Manager;

    pub(in crate::commands) fn seeded_db() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.with_raw(|c| c.execute_batch(
            "INSERT INTO users(id,name,role,pin_salt,pin_verifier,pin_length,created_at,updated_at)
                VALUES (1,'Owner','owner',X'00',X'00',6,0,0),(2,'Stocker','stocker',X'00',X'00',6,0,0);
             INSERT INTO locations(id,name,is_active,created_at,updated_at) VALUES (1,'Shop',1,0,0),(2,'Retired',0,0,0);
             INSERT INTO vendors(id,name,phone,created_at,updated_at) VALUES (1,'Supplier','9876543210',0,0);
             INSERT INTO item_groups(id,name,stock_unit_id,sell_unit_id,price_basis,created_at,updated_at)
               SELECT 1,'Paint',pc.id,pc.id,'per_unit',0,0 FROM units pc WHERE pc.code='pc'
               UNION ALL SELECT 2,'Plywood',sqft.id,pc.id,'sqft',0,0
                 FROM units sqft CROSS JOIN units pc WHERE sqft.code='sqft' AND pc.code='pc'
               UNION ALL SELECT 3,'Length',m.id,m.id,'metre',0,0 FROM units m WHERE m.code='m'
               UNION ALL SELECT 4,'Mass',kg.id,kg.id,'kg',0,0 FROM units kg WHERE kg.code='kg';
             INSERT INTO items(id,group_id,sku_code,variation_label,combination_key,is_default_variation,
                  dim_length,dim_width,dim_unit_id,measure,retail_price_paise,cost_paise,created_at,updated_at)
               SELECT id,id,'SKU-'||id,'','[]',1,
                 CASE WHEN id=2 THEN 8 END,CASE WHEN id=2 THEN 4 END,
                 CASE WHEN id=2 THEN (SELECT id FROM units WHERE code='ft') END,
                 CASE id WHEN 2 THEN 32 WHEN 3 THEN 1 WHEN 4 THEN 1 END,0,0,0,0 FROM item_groups;"
        ).unwrap());
        db
    }

    fn unit(db: &Db, code: &str) -> i64 {
        db.with_raw(|c| c.query_row("SELECT id FROM units WHERE code=?1", [code], |r| r.get(0)))
            .unwrap()
    }

    fn saved_draft(db: &Db, actor: i64, form: &str) -> i64 {
        db.with_raw(|c| {
            c.query_row(
                "INSERT INTO drafts(user_id,form_type,data_json,created_at,updated_at)
                 VALUES (?1,?2,'{\"saved\":true}',1,1) RETURNING id",
                params![actor, form],
                |r| r.get(0),
            )
        })
        .unwrap()
    }
    fn line(db: &Db, item_id: i64, qty: f64, code: &str) -> InwardLine {
        InwardLine {
            item_id,
            qty,
            entered_unit_id: unit(db, code),
            dimensions: None,
        }
    }
    fn receipt(receipt_kind: ReceiptKind, lines: Vec<InwardLine>) -> NewPurchase {
        NewPurchase {
            vendor_id: Some(1),
            location_id: 1,
            receipt_kind,
            date: None,
            notes: None,
            bill_number: None,
            vendor_preference: None,
            lines,
        }
    }
    fn terms(p: &Purchase, rate: Option<i64>, mode: &str) -> CompleteInward {
        serde_json::from_value(json!({
            "purchase_id":p.id,
            "lines":p.items.iter().map(|l| json!({"line_id":l.id,"entered_qty":l.entered_qty,
                "cost":rate.map(|r| json!({"rate_milli":r,"rate_basis":mode}))})).collect::<Vec<_>>()
        })).unwrap()
    }
    pub(in crate::commands) fn priced_paint(
        db: &Db,
        vendor: i64,
        amount: i64,
        bill: Option<&str>,
        date: &str,
    ) -> i64 {
        let id = create_inward(
            db,
            1,
            NewPurchase {
                vendor_id: Some(vendor),
                date: Some(date.into()),
                bill_number: bill.map(str::to_owned),
                ..receipt(ReceiptKind::Purchase, vec![line(db, 1, 1.0, "pc")])
            },
        )
        .unwrap()
        .id;
        complete_inward(
            db,
            1,
            terms(
                &get(db, id).unwrap().unwrap(),
                Some(amount * 1000),
                "per_basis",
            ),
        )
        .unwrap();
        id
    }
    fn stock(db: &Db) -> (i64, f64, i64) {
        db.with_raw(|c| c.query_row(
            "SELECT (SELECT COUNT(*) FROM stock_movements),(SELECT COALESCE(SUM(qty),0) FROM stock_balances),
                    (SELECT COUNT(*) FROM purchases)",[],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
        )).unwrap()
    }

    #[test]
    fn inward_draft_replay_returns_committed_receipt_for_all_kinds() {
        let db = seeded_db();
        let actor = User {
            id: 2,
            name: "Stocker".into(),
            role: Role::Stocker,
        };
        for (index, kind) in [
            ReceiptKind::Purchase,
            ReceiptKind::Free,
            ReceiptKind::Opening,
        ]
        .into_iter()
        .enumerate()
        {
            let draft_id = saved_draft(&db, actor.id, "purchase");
            let mut req = receipt(kind, vec![line(&db, 1, 2.0, "pc")]);
            if kind != ReceiptKind::Purchase {
                req.vendor_id = None;
            }
            let first = receive_purchase_draft(&db, &actor, req.clone(), draft_id).unwrap();
            let exists = db
                .with_raw(|c| {
                    c.query_row(
                        "SELECT EXISTS(SELECT 1 FROM drafts WHERE id=?1)",
                        [draft_id],
                        |r| r.get::<_, bool>(0),
                    )
                })
                .unwrap();
            assert!(!exists);
            // The original response may have been lost. A changed retry must not post more stock.
            req.lines[0].qty = 99.0;
            req.location_id = -1;
            let replay = receive_purchase_draft(&db, &actor, req, draft_id).unwrap();
            assert_eq!(
                (replay.id, replay.purchase_number),
                (first.id, first.purchase_number)
            );
            let n = (index + 1) as i64;
            assert_eq!(stock(&db), (n, 2.0 * n as f64, n));
        }
    }

    #[test]
    fn inward_draft_ownership_checks_and_post_failure_restore_the_draft() {
        let db = seeded_db();
        let actor = User {
            id: 2,
            name: "Stocker".into(),
            role: Role::Stocker,
        };
        let owner = User {
            id: 1,
            name: "Owner".into(),
            role: Role::Owner,
        };
        let draft_id = saved_draft(&db, actor.id, "purchase");
        let wrong_form = saved_draft(&db, actor.id, "return");
        let req = receipt(ReceiptKind::Purchase, vec![line(&db, 1, 1.0, "pc")]);
        let missing = receive_purchase_draft(&db, &actor, req.clone(), 9999)
            .unwrap_err()
            .to_string();
        assert_eq!(
            receive_purchase_draft(&db, &owner, req.clone(), draft_id)
                .unwrap_err()
                .to_string(),
            missing
        );
        assert_eq!(
            receive_purchase_draft(&db, &actor, req.clone(), wrong_form)
                .unwrap_err()
                .to_string(),
            missing
        );
        assert!(matches!(
            receive_purchase_draft(&db, &actor, req.clone(), 0),
            Err(AppError::Validation(_))
        ));
        let mut invalid = req.clone();
        invalid.lines[0].qty = 1.5;
        assert!(matches!(
            receive_purchase_draft(&db, &actor, invalid, draft_id),
            Err(AppError::Validation(_))
        ));
        db.with_raw(|c| {
            c.execute_batch(
                "CREATE TEMP TRIGGER reject_receipt_move BEFORE INSERT ON stock_movements
             BEGIN SELECT RAISE(ABORT,'test stock posting failure'); END;",
            )
        })
        .unwrap();
        assert!(receive_purchase_draft(&db, &actor, req.clone(), draft_id).is_err());
        assert_eq!(stock(&db), (0, 0.0, 0));
        let after = db
            .with_raw(|c| {
                c.query_row(
                    "SELECT id,data_json FROM drafts WHERE user_id=?1 AND form_type='purchase'",
                    [actor.id],
                    |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
                )
            })
            .unwrap();
        assert_eq!(after, (draft_id, "{\"saved\":true}".into()));
        db.with_raw(|c| c.execute_batch("DROP TRIGGER reject_receipt_move"))
            .unwrap();
        let posted = receive_purchase_draft(&db, &actor, req.clone(), draft_id).unwrap();
        assert_eq!(posted.purchase_number, "PINV-0001");
        assert_eq!(
            receive_purchase_draft(&db, &owner, req, draft_id)
                .unwrap_err()
                .to_string(),
            missing
        );
        assert_eq!(stock(&db), (1, 1.0, 1));
    }

    #[test]
    fn inward_draft_catalogue_rejection_allows_corrected_retry_on_same_id() {
        let db = seeded_db();
        let draft_id = saved_draft(&db, 2, "purchase");
        db.with_raw(|c| c.execute("UPDATE items SET is_active=0 WHERE id=1", []))
            .unwrap();
        let corrected = receipt(ReceiptKind::Purchase, vec![line(&db, 2, 1.0, "pc")]);
        let state = AppState::default();
        *state.db.lock().unwrap() = Some(db);
        *state.session.lock().unwrap() = Some(crate::commands::auth::User {
            id: 2,
            name: "Stocker".into(),
            role: "stocker".into(),
            is_active: true,
        });
        let app = tauri::test::mock_builder()
            .manage(state)
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let state = app.state::<AppState>();
        for (item_id, message) in [
            (
                9999,
                "Line 1: Variation no longer exists; select another variation",
            ),
            (
                1,
                "Line 1: Archived groups or variations cannot receive stock",
            ),
        ] {
            let mut stale = corrected.clone();
            stale.lines[0].item_id = item_id;
            let rejected = cmd_create_inward(state.clone(), stale, draft_id).unwrap_err();
            let wire = serde_json::to_value(rejected).unwrap();
            assert_eq!(wire["code"], "validation");
            assert_eq!(wire["user_message"], message);
            let saved = super::super::drafts::cmd_get_draft(state.clone(), "purchase".into())
                .unwrap()
                .unwrap();
            assert_eq!(
                (saved.id, saved.data_json.as_str()),
                (draft_id, "{\"saved\":true}")
            );
            assert_eq!(
                stock(state.db.lock().unwrap().as_ref().unwrap()),
                (0, 0.0, 0)
            );
        }
        let posted = cmd_create_inward(state.clone(), corrected.clone(), draft_id).unwrap();
        assert!(
            super::super::drafts::cmd_get_draft(state.clone(), "purchase".into())
                .unwrap()
                .is_none()
        );
        {
            let guard = state.db.lock().unwrap();
            guard
                .as_ref()
                .unwrap()
                .with_raw(|c| c.execute("UPDATE items SET is_active=0 WHERE id=2", []))
                .unwrap();
        }
        let replay = cmd_create_inward(state.clone(), corrected, draft_id).unwrap();
        assert_eq!(
            (replay.id, replay.purchase_number),
            (posted.id, posted.purchase_number)
        );
        assert_eq!(
            stock(state.db.lock().unwrap().as_ref().unwrap()),
            (1, 32.0, 1)
        );
    }

    #[test]
    fn inward_lifecycle_posts_once_and_costs_immutable_quantity() {
        let db = seeded_db();
        let id = create_inward(
            &db,
            2,
            receipt(ReceiptKind::Purchase, vec![line(&db, 2, 64.0, "sqft")]),
        )
        .unwrap()
        .id;
        let physical = get(&db, id).unwrap().unwrap();
        assert_eq!(
            (physical.status.as_str(), physical.items[0].piece_qty),
            ("received", 2.0)
        );
        assert!(physical.economics.is_none());
        assert_eq!(vendor_outstanding_impl(&db, 1).unwrap().outstanding, 0);
        assert!(vendor_ledger_impl(&db, 1, None, None)
            .unwrap()
            .rows
            .is_empty());
        let mut mismatch = terms(&physical, Some(1235), "per_basis");
        mismatch.lines[0].entered_qty = 2.0;
        assert!(complete_inward(&db, 1, mismatch).is_err());
        let mut req = terms(&physical, Some(1235), "per_basis");
        req.lines[0].line_discount_paise = 3;
        req.lines[0].mrp = Some(EnteredRate {
            rate_milli: 224_000,
            rate_basis: RateInputBasis::PerPiece,
        });
        (req.discount_paise, req.freight_paise, req.tax_paise) = (5, 15, 2);
        let priced = complete_inward(&db, 1, req).unwrap();
        let e = priced.economics.unwrap();
        assert_eq!((e.subtotal_paise, e.total, e.balance_paise), (76, 88, 88));
        let cost = priced.items[0].cost.as_ref().unwrap();
        assert_eq!(
            (cost.gross_paise, cost.line_total_paise),
            (Some(79), Some(76))
        );
        assert!(complete_inward(&db, 1, terms(&physical, Some(1235), "per_basis")).is_err());
        assert_eq!(last_cost_for_item(&db, 2).unwrap(), Some(40));
        let caches: (i64,i64,i64,i64) = db.with_raw(|c| c.query_row(
            "SELECT cost_rate_override_milli,cost_paise,retail_rate_override_milli,retail_price_paise FROM items WHERE id=2",
            [],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
        )).unwrap();
        assert_eq!(caches, (1235, 40, 7000, 224));
        assert_eq!(vendor_outstanding_impl(&db, 1).unwrap().outstanding, 88);
        assert_eq!(stock(&db), (1, 64.0, 1));
    }

    #[test]
    fn inward_lifecycle_payment_insert_failure_rolls_back_cost_and_completion() {
        let db = seeded_db();
        let id = create_inward(
            &db,
            2,
            receipt(ReceiptKind::Purchase, vec![line(&db, 1, 1.0, "pc")]),
        )
        .unwrap()
        .id;
        let p = get(&db, id).unwrap().unwrap();
        let mut req = terms(&p, Some(20_000), "per_basis");
        req.paid_now = Some(PaidNow {
            amount_paise: 5,
            mode: "cash".into(),
            reference: None,
        });
        db.with_raw(|c| {
            c.execute_batch(
                "CREATE TEMP TRIGGER reject_payment BEFORE INSERT ON vendor_payments
             BEGIN SELECT RAISE(ABORT,'test payment write failure'); END;",
            )
        })
        .unwrap();
        assert!(complete_inward(&db, 1, req).is_err());
        let p = get(&db, id).unwrap().unwrap();
        assert_eq!(p.status, "received");
        assert!(p.payments.unwrap().is_empty());
        assert!(!p.items[0].cost.as_ref().unwrap().cost_known);
        let override_rate = db
            .with_raw(|c| {
                c.query_row(
                    "SELECT cost_rate_override_milli FROM items WHERE id=1",
                    [],
                    |r| r.get::<_, Option<i64>>(0),
                )
            })
            .unwrap();
        assert_eq!(override_rate, None);
        assert_eq!(stock(&db), (1, 1.0, 1));
    }

    #[test]
    fn inward_lifecycle_modes_and_mismatches() {
        let db = seeded_db();
        for bad in [
            line(&db, 2, 1610.0, "sqft"),
            line(&db, 2, 2.5, "pc"),
            line(&db, 1, 1.5, "pc"),
            line(&db, 3, 2.3755, "m"),
            line(&db, 3, 1.0, "kg"),
            line(&db, 1, f64::NAN, "pc"),
            line(&db, 1, f64::INFINITY, "pc"),
            line(&db, 1, MAX_QTY + 1.0, "pc"),
        ] {
            assert!(create_inward(
                &db,
                2,
                receipt(ReceiptKind::Purchase, vec![line(&db, 4, 1.0, "kg"), bad])
            )
            .is_err());
        }
        let mut d = line(&db, 2, 2.0, "pc");
        d.dimensions = Some(ReceiptDimensions {
            length: 48.0,
            width: 95.0,
            unit_id: unit(&db, "in"),
        });
        assert!(create_inward(&db, 2, receipt(ReceiptKind::Purchase, vec![d.clone()])).is_err());
        assert!(create_inward(
            &db,
            2,
            receipt(ReceiptKind::Purchase, vec![d.clone(), d.clone()])
        )
        .is_err());
        let mut retired = receipt(ReceiptKind::Free, vec![line(&db, 1, 1.0, "pc")]);
        retired.location_id = 2;
        assert!(create_inward(&db, 2, retired).is_err());
        db.with_raw(|c| c.execute("UPDATE item_groups SET is_active=0 WHERE id=1", []))
            .unwrap();
        assert!(create_inward(
            &db,
            2,
            receipt(ReceiptKind::Purchase, vec![line(&db, 1, 1.0, "pc")])
        )
        .is_err());
        assert_eq!(stock(&db), (0, 0.0, 0));
        d.dimensions.as_mut().unwrap().width = 96.0;
        let mut corrected = receipt(
            ReceiptKind::Purchase,
            vec![d, line(&db, 3, 2.375, "m"), line(&db, 4, 0.375, "kg")],
        );
        corrected.vendor_preference = Some(VendorInwardPref {
            entry_mode: EntryMode::Dimensions,
            dim_unit_id: Some(unit(&db, "in")),
        });
        let id = create_inward(&db, 2, corrected).unwrap().id;
        let p = get(&db, id).unwrap().unwrap();
        assert_eq!((p.items[0].entered_qty, p.items[0].basis_qty), (2.0, 64.0));
        let pref = db.with_raw(|c| c.query_row(
            "SELECT p.entry_mode,u.code FROM vendor_inward_prefs p JOIN units u ON u.id=p.dim_unit_id WHERE p.vendor_id=1",
            [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )).unwrap();
        assert_eq!(pref, ("dimensions".into(), "in".into()));
        assert_eq!(stock(&db), (3, 66.75, 1));
    }

    #[test]
    fn inward_lifecycle_free_and_opening_unknown_are_distinct() {
        let db = seeded_db();
        let draft = |kind| {
            create_inward(&db, 2, receipt(kind, vec![line(&db, 1, 2.0, "pc")]))
                .unwrap()
                .id
        };
        let p = get(&db, draft(ReceiptKind::Purchase)).unwrap().unwrap();
        assert!(complete_inward(&db, 1, terms(&p, Some(0), "per_piece")).is_err());
        complete_inward(&db, 1, terms(&p, Some(5000), "per_piece")).unwrap();
        let p = get(&db, draft(ReceiptKind::Opening)).unwrap().unwrap();
        assert!(serde_json::from_value::<CompleteInward>(json!({
            "purchase_id":p.id,"lines":[{"line_id":p.items[0].id,"entered_qty":2}],
        }))
        .is_err());
        let opening = complete_inward(&db, 1, terms(&p, None, "per_piece")).unwrap();
        assert!(!opening.items[0].cost.as_ref().unwrap().cost_known);
        assert_eq!(opening.economics.unwrap().total, 0);
        assert_eq!(last_cost_for_item(&db, 1).unwrap(), Some(5));
        let p = get(&db, draft(ReceiptKind::Free)).unwrap().unwrap();
        let mut paid = terms(&p, Some(0), "per_basis");
        paid.paid_now = Some(PaidNow {
            amount_paise: 1,
            mode: "cash".into(),
            reference: None,
        });
        assert!(complete_inward(&db, 1, paid).is_err());
        let mut free = terms(&p, Some(0), "per_basis");
        free.lines.clear();
        let free = complete_inward(&db, 1, free).unwrap();
        assert_eq!(
            free.items[0].cost.as_ref().unwrap().cost_rate_milli,
            Some(0)
        );
        assert_eq!(last_cost_for_item(&db, 1).unwrap(), Some(0));
        assert_eq!(
            vendor_ledger_impl(&db, 1, None, None).unwrap().rows.len(),
            1
        );
        assert_eq!(stock(&db), (3, 6.0, 3));
    }

    #[test]
    fn inward_lifecycle_import_opening_reuses_the_callers_transaction() {
        let db = seeded_db();
        let pc = unit(&db, "pc");
        let mut actor = User {
            id: 2,
            name: "Stocker".into(),
            role: Role::Stocker,
        };
        assert!(db
            .with_tx(|c| post_opening_stock(c, &actor, 1, 1, 1.0, pc, Some(0)))
            .is_err());
        actor = User {
            id: 1,
            name: "Owner".into(),
            role: Role::Owner,
        };
        assert!(db
            .with_raw(|c| post_opening_stock(c, &actor, 1, 1, 1.0, pc, None))
            .is_err());
        assert!(db
            .with_tx(|c| post_opening_stock(c, &actor, 1, 1, 1.0, pc, Some(-1)))
            .is_err());
        assert_eq!(stock(&db), (0, 0.0, 0));
        let unknown = db
            .with_tx(|c| post_opening_stock(c, &actor, 1, 1, 1.0, pc, None))
            .unwrap();
        let zero = db
            .with_tx(|c| post_opening_stock(c, &actor, 1, 1, 2.0, pc, Some(0)))
            .unwrap();
        let unknown = get(&db, unknown).unwrap().unwrap();
        let zero = get(&db, zero).unwrap().unwrap();
        assert_eq!(
            (&*unknown.status, &*zero.status),
            ("finalized", "finalized")
        );
        assert_eq!(
            unknown.items[0].cost.as_ref().unwrap().cost_rate_milli,
            None
        );
        assert_eq!(
            zero.items[0].cost.as_ref().unwrap().cost_rate_milli,
            Some(0)
        );
        assert_eq!(stock(&db), (2, 3.0, 2));
    }

    #[test]
    fn inward_lifecycle_paid_void_requires_explicit_reversal() {
        let db = seeded_db();
        let prior = priced_paint(&db, 1, 11, None, &today());
        let req = NewPurchase {
            bill_number: Some("B-1".into()),
            ..receipt(ReceiptKind::Purchase, vec![line(&db, 1, 2.0, "pc")])
        };
        let id = create_inward(&db, 2, req.clone()).unwrap().id;
        let p = get(&db, id).unwrap().unwrap();
        assert!(create_inward(
            &db,
            2,
            NewPurchase {
                vendor_id: None,
                ..req.clone()
            }
        )
        .is_err());
        let payment = |mode: &str| PaidNow {
            amount_paise: 10,
            mode: mode.into(),
            reference: Some(" UTR ".into()),
        };
        let mut invalid = terms(&p, Some(20_000), "per_piece");
        invalid.paid_now = Some(payment("balance"));
        assert!(complete_inward(&db, 1, invalid).is_err());
        let mut valid = terms(&p, Some(20_000), "per_piece");
        valid.paid_now = Some(payment("upi"));
        let paid = complete_inward(&db, 1, valid).unwrap();
        let payment = &paid.payments.unwrap()[0];
        let e = paid.economics.unwrap();
        assert_eq!((e.paid_paise, e.balance_paise), (10, 30));
        assert_eq!(payment.reference.as_deref(), Some("UTR"));
        let second_payment = db.with_tx(|c| -> AppResult<i64> {
            let payment_id = c.query_row(
                "INSERT INTO vendor_payments(vendor_id,purchase_id,mode,amount_paise,created_at,created_by)
                 VALUES (1,?1,'card',5,?2,1) RETURNING id",
                params![id,now_ms()], |r| r.get(0),
            )?;
            c.execute("UPDATE purchases SET paid_paise=15,balance_paise=25 WHERE id=?1", [id])?;
            Ok(payment_id)
        }).unwrap();
        assert!(void_inward(&db, 1, id, "paid").is_err());
        assert!(reverse_vendor_payment(&db, 1, payment.id, "  ").is_err());
        reverse_vendor_payment(&db, 1, payment.id, "Duplicate recording").unwrap();
        assert!(reverse_vendor_payment(&db, 1, payment.id, "Already reversed").is_err());
        assert!(void_inward(&db, 1, id, "Other payment still active").is_err());
        reverse_vendor_payment(&db, 1, second_payment, "Duplicate card record").unwrap();
        let reversed = get(&db, id).unwrap().unwrap();
        let e = reversed.economics.unwrap();
        assert_eq!((e.total, e.paid_paise, e.balance_paise), (40, 0, 40));
        assert_eq!(reversed.payments.unwrap()[0].reversed_by, Some(1));
        assert_eq!(vendor_outstanding_impl(&db, 1).unwrap().outstanding, 51);
        assert!(void_inward(&db, 1, id, " ").is_err());
        void_inward(&db, 1, id, "Wrong bill").unwrap();
        assert!(void_inward(&db, 1, id, "Again").is_err());
        assert_eq!(stock(&db), (3, 1.0, 2));
        assert_eq!(last_cost_for_item(&db, 1).unwrap(), Some(11));
        assert_eq!(get(&db, id).unwrap().unwrap().economics.unwrap().total, 40);
        let ledger = vendor_ledger_impl(&db, 1, None, None).unwrap();
        assert_eq!(
            (ledger.closing_balance_paise, ledger.rows[0].source_id),
            (11, prior)
        );
        assert!(create_inward(&db, 2, req).is_ok());
    }

    #[test]
    fn inward_lifecycle_header_history_and_atomic_failures() {
        let db = seeded_db();
        let mut req = receipt(
            ReceiptKind::Purchase,
            vec![line(&db, 1, 2.0, "pc"), line(&db, 2, 2.0, "pc")],
        );
        req.bill_number = Some("B-1".into());
        let id = create_inward(&db, 2, req.clone()).unwrap().id;
        req.bill_number = Some("b-1".into());
        assert!(
            matches!(create_inward(&db,2,req.clone()),Err(AppError::ConflictWith { existing_id,.. }) if existing_id==id)
        );
        req.bill_number = Some("B-2".into());
        let other = create_inward(&db, 2, req).unwrap().id;
        let edit = |v: Value| serde_json::from_value(v).unwrap();
        assert!(update_inward_header(
            &db,
            1,
            id,
            edit(json!({"bill_number":" B-2 ","notes":"no"}))
        )
        .is_err());
        update_inward_header(
            &db,
            1,
            id,
            edit(json!({"bill_number":"B-1","notes":"Checked vendor"})),
        )
        .unwrap();
        let history = db.with_raw(|c| c.query_row(
            "SELECT COUNT(*),field,new_value,edited_by FROM purchase_header_history WHERE purchase_id=?1", [id],
            |r| Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,i64>(3)?)),
        )).unwrap();
        assert_eq!(history, (1, "notes".into(), "Checked vendor".into(), 1));
        let p = get(&db, id).unwrap().unwrap();
        let mut invalid = terms(&p, Some(10_000), "per_piece");
        invalid.lines[1].line_discount_paise = 21;
        assert!(complete_inward(&db, 1, invalid).is_err());
        let pending = get(&db, id).unwrap().unwrap();
        assert_eq!(pending.status, "received");
        assert!(pending
            .items
            .iter()
            .all(|l| !l.cost.as_ref().unwrap().cost_known));
        assert_eq!(last_cost_for_item(&db, 1).unwrap(), None);
        complete_inward(&db, 1, terms(&pending, Some(10_000), "per_piece")).unwrap();
        let adjustment = |notes| AdjustStockRequest {
            item_id: 2,
            qty: -65.0,
            location_id: 1,
            notes,
        };
        assert!(adjust_stock(&db, 1, adjustment(None)).is_err());
        adjust_stock(&db, 1, adjustment(Some("Damaged and consumed".into()))).unwrap();
        let before = stock(&db);
        assert!(void_inward(&db, 1, id, "Cannot reverse consumed sheet").is_err());
        assert_eq!(stock(&db), before);
        assert_eq!(get(&db, id).unwrap().unwrap().status, "finalized");
        assert_eq!(vendor_outstanding_impl(&db, 1).unwrap().outstanding, 40);
        assert_eq!(
            get(&db, other).unwrap().unwrap().bill_number.as_deref(),
            Some("B-2")
        );
    }

    #[test]
    fn inward_lifecycle_stocker_receives_without_financial_access() {
        let db = seeded_db();
        let priced = priced_paint(&db, 1, 55, Some("KNOWN"), &today());
        let draft_id = saved_draft(&db, 2, "purchase");
        db.with_raw(|c| {
            c.execute(
                "INSERT INTO vendors(name,is_active,opening_balance_paise,created_at,updated_at)
             VALUES ('Supplier (retired)',0,999,0,0)",
                [],
            )
        })
        .unwrap();
        let payload = json!({"vendor_id":1,"location_id":1,"receipt_kind":"purchase",
                             "lines":[{"item_id":1,"qty":1,"entered_unit_id":unit(&db,"pc")}]});
        for key in [
            "cost_rate_milli",
            "paid_now",
            "retail_price_paise",
            "total_paise",
            "allow_duplicate_bill",
        ] {
            let mut fraud = payload.clone();
            fraud[key] = Value::Null;
            assert!(serde_json::from_value::<NewPurchase>(fraud).is_err());
            let mut fraud = payload.clone();
            fraud["lines"][0][key] = json!(0);
            assert!(serde_json::from_value::<NewPurchase>(fraud).is_err());
        }
        let state = AppState::default();
        *state.db.lock().unwrap() = Some(db);
        *state.session.lock().unwrap() = Some(crate::commands::auth::User {
            id: 2,
            name: "Stocker".into(),
            role: "stocker".into(),
            is_active: true,
        });
        let app = tauri::test::mock_builder()
            .manage(state)
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let state = app.state::<AppState>();
        let req: NewPurchase = serde_json::from_value(payload).unwrap();
        let new = cmd_create_inward(state.clone(), req.clone(), draft_id).unwrap();
        let mut changed = req.clone();
        changed.lines[0].qty = 99.0;
        let replay = cmd_create_inward(state.clone(), changed, draft_id).unwrap();
        assert_eq!(
            (replay.id, replay.purchase_number.as_str()),
            (new.id, new.purchase_number.as_str())
        );
        let p = cmd_get_purchase(state.clone(), priced).unwrap().unwrap();
        assert_eq!(p.status, "finalized");
        let wire = serde_json::to_value(p).unwrap();
        for key in [
            "total",
            "paid_paise",
            "balance_paise",
            "freight_paise",
            "tax_paise",
            "payments",
        ] {
            assert!(wire.get(key).is_none(), "{key} leaked");
        }
        for key in [
            "cost_known",
            "cost_rate_milli",
            "unit_price_paise",
            "line_total_paise",
        ] {
            assert!(wire["items"][0].get(key).is_none(), "{key} leaked");
        }
        let list = cmd_list_purchases_paged(
            state.clone(),
            ListQuery {
                sort_field: Some("total_paise".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(list.total, 2);
        assert!(list.rows.iter().all(|p| p.economics.is_none()));
        let p = cmd_get_purchase(state.clone(), new.id).unwrap().unwrap();
        assert!(cmd_complete_inward(
            state.clone(),
            terms(&p, Some(555), "per_piece"),
            uuid::Uuid::new_v4().to_string(),
        )
        .is_err());
        assert!(cmd_last_cost(state.clone(), 1).is_err());
        assert!(cmd_purchase_period_summary(state.clone(), None, None).is_err());
        assert!(cmd_adjust_stock(
            state.clone(),
            AdjustStockRequest {
                item_id: 1,
                qty: 1.0,
                location_id: 1,
                notes: Some("Reason".into())
            },
            uuid::Uuid::new_v4().to_string(),
        )
        .is_err());
        let vendors =
            super::super::vendors::cmd_list_inward_vendors(state.clone(), Some("supp".into()))
                .unwrap();
        assert_eq!(
            serde_json::to_value(vendors).unwrap(),
            json!([{"id":1,"name":"Supplier"}])
        );
        assert!(super::super::vendor_ledger::vendor_outstanding(state.clone(), 1).is_err());

        *state.session.lock().unwrap() = Some(crate::commands::auth::User {
            id: 1,
            name: "Owner".into(),
            role: "owner".into(),
            is_active: true,
        });
        assert!(matches!(
            cmd_create_inward(state.clone(), req.clone(), draft_id),
            Err(AppError::Conflict(_))
        ));
        *state.session.lock().unwrap() = None;
        assert!(cmd_create_inward(state, req, draft_id).is_err());
    }
}
