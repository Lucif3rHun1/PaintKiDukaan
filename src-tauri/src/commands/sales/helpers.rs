//! Shared sales types, cart math, row mappers, and stock helpers.
use super::snapshot::{snapshot_row, snapshot_select};
use crate::commands::_stock_movements::{insert_stock_movement, StockMovementKind};
use crate::commands::auth::AppState;
use crate::commands::customers;
use crate::error::AppError;
use crate::session::{require_auth, require_role, Role};
use chrono::{Local, NaiveDate};
use rusqlite::params;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

// -----------------------------------------------------------------------------
// Public types (Tauri command arguments / return values).
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct Sale {
    pub id: i64,
    pub no: String,
    pub customer_id: Option<i64>,
    pub customer_name: Option<String>,
    pub date: String,
    pub status: String, // "quotation" | "final" | "fbill" | "held"
    pub subtotal: i64,
    pub bill_discount: i64,
    pub total: i64,
    pub refund_total_paise: i64,
    pub net_total_paise: i64,
    /// Taken at the counter.
    pub paid_amount: i64,
    /// Counter + khata payments against the bill + its share of account credit
    /// (`customers::bill_paid_cte`); `paid_amount` for quotations and FBills.
    pub effective_paid: i64,
    pub payment_modes: Vec<PaymentSplit>,
    pub validity_days: Option<i64>,
    pub converted_from_id: Option<i64>,
    pub user_id: i64,
    pub created_at: i64,
    pub items: Vec<SaleItem>,
    // Detail only: filled by `final_sale::get`, None in lists.
    pub converted_from_no: Option<String>,
    /// The first sale converted from this one (quotation → bill, bill → FBill).
    pub converted_to_id: Option<i64>,
    pub converted_to_no: Option<String>,
    pub created_by_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SaleItem {
    pub id: i64,      // sale_items primary key (for returns FK)
    pub kind: String, // "item" | "formula"
    pub item_id: Option<i64>,
    pub formula_id: Option<i64>,
    pub display_name: String,
    pub sku_code: Option<String>,
    pub qty: f64,
    pub price: i64,
    pub unit_type: String, // sale-unit code recorded on the bill
    /// Current catalogue rules, separate from the unit recorded on the bill.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sell_unit_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub whole_units_only: Option<bool>,
    pub line_discount: i64,
    pub shade_note: Option<String>,
    pub line_order: i64,
    /// Aggregated qty already returned across all prior returns for this
    /// sale_item. Use `qty - returned_qty` for quantity headroom.
    #[serde(default)]
    pub returned_qty: f64,
    /// Original line value after both discounts, if known. Present only for final bills.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refund_net_paise: Option<i64>,
    /// Sum of prior exact line refunds. Omitted when the cap cannot be verified.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refunded_paise: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refund_cap_unknown: Option<bool>,
    #[serde(flatten)]
    pub snapshot: super::snapshot::LineSnapshot,
    pub returned_basis_qty: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentSplit {
    pub mode: String, // "cash" | "upi" | "card" | "bank" | "cheque"
    pub amount: i64,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct CartLine {
    pub kind: String, // "item" | "formula"
    pub item_id: Option<i64>,
    pub formula_id: Option<i64>,
    pub display_name: Option<String>,
    pub qty: f64,
    #[serde(default)]
    pub price: i64,
    pub unit_type: String,
    pub line_discount: i64,
    pub shade_note: Option<String>,
    pub entered_unit_id: Option<i64>,
    pub rate_milli_paise: Option<i64>,
    pub rate_basis: Option<String>,
    #[serde(default)]
    pub explicit_rate: bool,
    pub sale_item_id: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct NewSale {
    pub customer_id: Option<i64>,
    pub kind: String,         // "quotation" | "final"
    pub date: Option<String>, // ISO YYYY-MM-DD; default = today
    pub bill_discount: i64,
    pub paid_amount: i64,
    pub payment_modes: Vec<PaymentSplit>,
    pub validity_days: Option<i64>,
    pub acknowledge_flag: bool, // audit: cashier tapped "Proceed" past the banner
    pub lines: Vec<CartLine>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ConvertQuotation {
    pub quotation_id: i64,
    pub paid_amount: i64,
    pub payment_modes: Vec<PaymentSplit>,
    pub acknowledge_flag: bool,
}

// -----------------------------------------------------------------------------
// Errors (typed so the frontend can distinguish business-rule rejections from
// infrastructure failures).
// -----------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum SaleError {
    #[error("cart is empty")]
    EmptyCart,
    #[error("line {0}: qty must be > 0")]
    BadLineQty(usize),
    #[error("line {0}: use a known sale unit that matches the item")]
    BadLineUnit(i64),
    #[error("line {0}: qty must match the sale unit's precision")]
    BadLinePrecision(i64),
    #[error("line {0}: price must be >= 0")]
    BadLinePrice(usize),
    #[error("paid_amount must be >= 0")]
    NegativePaid,
    #[error("paid_amount ({paid}) exceeds total ({total})")]
    PaidExceedsTotal { paid: i64, total: i64 },
    #[error("walk-in customers must be paid in full (paid={paid}, total={total})")]
    WalkinMustPayFull { paid: i64, total: i64 },
    #[error("payment_modes sum ({got}) must equal paid_amount ({want})")]
    ModesSumMismatch { got: i64, want: i64 },
    #[error("flagged customer — must set acknowledge_flag=true")]
    MustAcknowledgeFlag,
    #[error("quotation not found: {0}")]
    QuotationNotFound(i64),
    #[error("held bill not found: {0}")]
    HeldNotFound(i64),
    #[error("only active owners and cashiers can finalize held bills")]
    InvalidHeldActor,
    #[error("only held bills can be resumed or discarded (sale {0} is {1})")]
    NotAHeldBill(i64, String),
    #[error("only quotations can be converted (sale {0} is {1})")]
    NotAQuotation(i64, String),
    #[error("quotation {quotation_id} was already converted to bill #{sale_id}")]
    AlreadyConverted { quotation_id: i64, sale_id: i64 },
    #[error("invalid kind: {0} (expected 'quotation', 'final', 'fbill', or 'held')")]
    InvalidKind(String),
    #[error("{0}")]
    PostingDay(#[source] AppError),
    #[error(transparent)]
    Input(#[from] AppError),
    #[error("insufficient stock for item '{item_name}' (id={item_id}): available {available}, need {requested}")]
    InsufficientStock {
        item_id: i64,
        item_name: String,
        available: f64,
        requested: f64,
    },
    #[error("db error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("{0}")]
    Other(#[from] anyhow::Error),
}

/// Only direct Rust callers omit the request ID. IPC always supplies one.
pub(super) fn run_sale_write<P: Serialize>(
    c: &rusqlite::Connection,
    request_id: Option<&str>,
    actor: i64,
    command: &'static str,
    payload: &P,
    write: impl FnOnce() -> Result<i64, SaleError>,
) -> Result<i64, SaleError> {
    match request_id {
        Some(id) => crate::commands::idempotency::run(c, id, actor, command, payload, write),
        None => write(),
    }
}

/// Map typed business-rule errors to user-facing AppError variants so the
/// toast renders a meaningful message instead of the generic
/// "An unexpected error occurred." string used by `Internal`.
impl From<SaleError> for AppError {
    fn from(e: SaleError) -> Self {
        match e {
            SaleError::EmptyCart
            | SaleError::BadLineQty(_)
            | SaleError::BadLineUnit(_)
            | SaleError::BadLinePrecision(_)
            | SaleError::BadLinePrice(_)
            | SaleError::NegativePaid
            | SaleError::PaidExceedsTotal { .. }
            | SaleError::WalkinMustPayFull { .. }
            | SaleError::ModesSumMismatch { .. }
            | SaleError::MustAcknowledgeFlag
            | SaleError::QuotationNotFound(_)
            | SaleError::HeldNotFound(_)
            | SaleError::NotAHeldBill(_, _)
            | SaleError::NotAQuotation(_, _)
            | SaleError::AlreadyConverted { .. }
            | SaleError::InvalidKind(_) => AppError::Validation(e.to_string()),
            SaleError::InvalidHeldActor => AppError::Forbidden(e.to_string()),
            SaleError::PostingDay(error) => error,
            SaleError::Input(error) => error,
            SaleError::InsufficientStock {
                item_name,
                available,
                requested,
                ..
            } => {
                let avail = available.max(0.0);
                AppError::Validation(format!(
                    "Not enough stock for '{item_name}'. Only {avail:.1} available, you need {requested:.1}."
                ))
            }
            SaleError::Db(_) | SaleError::Other(_) => {
                AppError::Internal("Could not save or load sale".into())
            }
        }
    }
}

// -----------------------------------------------------------------------------
// Cart math (pure; used by both create paths and the API surface).
// -----------------------------------------------------------------------------

/// Compute the subtotal from cart lines. Each line value = qty * price -
/// line_discount (all in paise, qty is f64 base units).
pub fn line_value(line: &CartLine) -> i64 {
    let raw = (line.qty * line.price as f64).round() as i64 - line.line_discount;
    raw.max(0)
}

pub fn cart_subtotal(lines: &[CartLine]) -> i64 {
    lines
        .iter()
        .fold(0i64, |acc, l| acc.saturating_add(line_value(l)))
}

pub fn cart_total(lines: &[CartLine], bill_discount: i64) -> i64 {
    (cart_subtotal(lines) - bill_discount).max(0)
}

/// Per-line preview values returned to the frontend. `line_value_paise` is the
/// GROSS line value (`round(qty × price)`); `line_subtotal_paise` is the NET
/// value after subtracting the line discount, floored at zero.
#[derive(Debug, Clone, Serialize)]
pub struct CartPreviewLine {
    pub line_value_paise: i64,
    pub line_subtotal_paise: i64,
    pub unknown_cost: bool,
    #[serde(flatten)]
    pub snapshot: super::snapshot::LineSnapshot,
}

/// Read-only quote of the same snapshots and totals saved by the write paths.
#[derive(Debug, Clone, Serialize)]
pub struct CartPreview {
    pub lines: Vec<CartPreviewLine>,
    pub cart_subtotal_paise: i64,
    pub cart_total_paise: i64,
    pub bill_discount_paise: i64,
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_preview_cart_total(
    state: tauri::State<'_, AppState>,
    lines: Vec<CartLine>,
    bill_discount: i64,
    customer_id: Option<i64>,
) -> crate::error::AppResult<CartPreview> {
    let user = require_auth("cmd_preview_cart_total", state.inner())?;
    require_role(&user, &[Role::Owner, Role::Cashier])?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    db.with_raw(|c| {
        super::snapshot::preview_cart(c, &lines, bill_discount, customer_id, user.is_owner())
    })
    .map_err(AppError::from)
}

/// Returns Err(index of first mode with amount <= 0).
/// Used by every sale-issuance and sale-edit code path to avoid
/// drift between them (a previous audit caught this inconsistency
/// between create_final_bill and create_sale_return). Mirrors here.
pub fn validate_payment_modes(modes: &[PaymentSplit]) -> Result<(), usize> {
    for (i, m) in modes.iter().enumerate() {
        if m.amount <= 0 {
            return Err(i);
        }
    }
    Ok(())
}

pub fn modes_sum(modes: &[PaymentSplit]) -> i64 {
    modes
        .iter()
        .fold(0i64, |acc, m| acc.saturating_add(m.amount))
}

/// Validate paid_amount against the credit rule. Returns Ok(()) or an error.
pub fn validate_paid(
    paid: i64,
    total: i64,
    customer: Option<&customers::Customer>,
) -> Result<(), SaleError> {
    if paid < 0 {
        return Err(SaleError::NegativePaid);
    }
    if paid > total {
        return Err(SaleError::PaidExceedsTotal { paid, total });
    }
    let has_customer = customer.is_some();
    if !has_customer && paid != total {
        return Err(SaleError::WalkinMustPayFull { paid, total });
    }
    Ok(())
}

pub(crate) fn load_items(c: &rusqlite::Connection, sale_id: i64) -> anyhow::Result<Vec<SaleItem>> {
    // Mirror pricing::catalogue's effective whole-unit rule without a lookup per line.
    let mut stmt = c.prepare(&format!(
        "SELECT si.id, si.kind, si.item_id, si.formula_id, COALESCE(si.display_name,''),
                i.sku_code, si.shade_note, si.line_order, sell.id,
                CASE WHEN sell.id IS NOT NULL THEN
                    g.whole_units_only OR g.price_basis = 'per_unit'
                    OR (g.price_basis = 'sqft' AND sell.code = 'pc')
                END, {}
         FROM sale_items si
         LEFT JOIN items i ON i.id = si.item_id
         LEFT JOIN item_groups g ON g.id = i.group_id
         LEFT JOIN units sell ON sell.id = g.sell_unit_id
         WHERE si.sale_id = ?1 AND si.line_order>=0
         ORDER BY si.line_order, si.id",
        snapshot_select("si"),
    ))?;
    let rows = stmt.query_map(params![sale_id], |r| {
        let snap = snapshot_row(r, 10)?;
        let price = snap
            .display_price()
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        Ok(SaleItem {
            id: r.get(0)?,
            kind: r.get(1)?,
            item_id: r.get(2)?,
            formula_id: r.get(3)?,
            display_name: r.get(4)?,
            sku_code: r.get(5)?,
            qty: snap.entered_qty,
            price,
            unit_type: snap.entered_unit_code.clone(),
            line_discount: snap.line_discount_paise,
            shade_note: r.get(6)?,
            line_order: r.get(7)?,
            sell_unit_id: r.get(8)?,
            whole_units_only: r.get(9)?,
            returned_qty: 0.0,
            refund_net_paise: None,
            refunded_paise: None,
            refund_cap_unknown: None,
            snapshot: snap,
            returned_basis_qty: 0.0,
        })
    })?;
    let mut items = rows.collect::<Result<Vec<_>, _>>()?;
    let refunds = super::return_sale::load_refund_lines(c, sale_id)?;
    for item in &mut items {
        if let Some(line) = refunds.get(&item.id) {
            item.returned_basis_qty = line.returned_qty;
            item.returned_qty = line.returned_qty * item.qty / item.snapshot.basis_qty;
            item.refund_net_paise = line.refund_net_paise;
            item.refunded_paise = line.refunded_paise;
            item.refund_cap_unknown = line.refunded_paise.is_none().then_some(true);
        }
    }
    Ok(items)
}

/// `SELECT {cols}` over sales `s` with its customer `c` and its `bill_paid` row
/// `bp` joined; append a WHERE.
pub(crate) fn select_sales(cols: &str) -> String {
    format!(
        "{}SELECT {cols} FROM sales s \
         LEFT JOIN customers c ON c.id = s.customer_id \
         LEFT JOIN bill_paid bp ON bp.sale_id = s.id",
        customers::bill_paid_cte()
    )
}

/// Sale header query, in the column order `row_to_sale_header` reads; append a
/// WHERE. Includes the customer name and the bill's `effective_paid`.
pub(crate) fn sale_header_select() -> String {
    select_sales(
        "s.id, s.no, s.customer_id, s.date, s.status, s.subtotal, s.bill_discount, \
         s.total, s.paid_amount, s.payment_modes_json, s.validity_days, \
         s.converted_from_id, s.user_id, s.created_at, \
         COALESCE(c.name, ''), COALESCE(bp.paid, s.paid_amount) AS effective_paid,
         s.total-COALESCE(bp.net_total,s.total)",
    )
}

pub(crate) fn row_to_sale_header(r: &rusqlite::Row<'_>) -> rusqlite::Result<Sale> {
    let modes_json: String = r.get(9)?;
    let modes: Vec<PaymentSplit> = serde_json::from_str(&modes_json).unwrap_or_default();
    let cname: String = r.get(14)?;
    Ok(Sale {
        id: r.get(0)?,
        no: r.get(1)?,
        customer_id: r.get(2)?,
        customer_name: if cname.is_empty() { None } else { Some(cname) },
        date: r.get(3)?,
        status: r.get(4)?,
        subtotal: r.get(5)?,
        bill_discount: r.get(6)?,
        total: r.get(7)?,
        refund_total_paise: r.get(16)?,
        net_total_paise: r.get::<_, i64>(7)? - r.get::<_, i64>(16)?,
        paid_amount: r.get(8)?,
        effective_paid: r.get(15)?,
        payment_modes: modes,
        validity_days: r.get(10)?,
        converted_from_id: r.get(11)?,
        user_id: r.get(12)?,
        created_at: r.get::<_, i64>(13)?,
        items: Vec::new(),
        converted_from_no: None,
        converted_to_id: None,
        converted_to_no: None,
        created_by_name: None,
    })
}

// -----------------------------------------------------------------------------
// helpers
// -----------------------------------------------------------------------------

pub(crate) fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

/// Interprets input as local date (midnight in runtime TZ).
/// For UTC semantics, call `Local::now()` directly.
pub(crate) fn date_to_ms(date: &str) -> i64 {
    NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .and_then(|t| t.and_local_timezone(Local).single())
        .map(|dt| dt.timestamp_millis())
        .unwrap_or_else(now_epoch_ms)
}

pub(crate) fn now_epoch_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

// -----------------------------------------------------------------------------
// Stock deduction (item line or formula base item).
// -----------------------------------------------------------------------------

pub struct StockLineRef<'a> {
    pub kind: &'a str,
    pub item_id: Option<i64>,
    pub formula_id: Option<i64>,
    pub qty: f64,
}

impl<'a> From<&'a CartLine> for StockLineRef<'a> {
    fn from(l: &'a CartLine) -> Self {
        Self {
            kind: l.kind.as_str(),
            item_id: l.item_id,
            formula_id: l.formula_id,
            qty: l.qty,
        }
    }
}

/// Smallest quantity treated as real stock. `stock_balances.qty` is REAL and
/// the pick planner drains bins by subtraction, so a line whose bins sum to it
/// only in decimal can leave binary residue (`0.3 - 0.1 - 0.2` is not exactly
/// zero). Residue under this is float noise, not goods: it must never become a
/// `stock_movements` row (the schema bans `qty = 0` but not `qty = 1e-16`) and
/// must never make the planner reach for another bin. Six orders of magnitude
/// below the smallest quantity this shop can physically sell.
const QTY_EPSILON: f64 = 1e-9;

pub(super) fn plan_sale_picks(
    c: &rusqlite::Connection,
    item_id: i64,
    requested: f64,
    piece: Option<f64>,
    item_name: &str,
    used: Option<&std::collections::HashMap<i64, f64>>,
) -> Result<Vec<(i64, f64)>, SaleError> {
    use super::pricing::qty_milli;
    let amount = qty_milli(requested).ok_or(SaleError::BadLinePrecision(item_id))?;
    let step = piece
        .map(qty_milli)
        .unwrap_or(Some(1))
        .filter(|q| *q > 0)
        .ok_or(SaleError::BadLinePrecision(item_id))?;
    let mut stmt = c.prepare_cached(
        "SELECT sb.location_id,sb.qty,l.is_active,(sb.location_id IS i.primary_location_id)
         FROM stock_balances sb JOIN locations l ON l.id=sb.location_id
         JOIN items i ON i.id=sb.item_id WHERE sb.item_id=?1 AND sb.qty>0",
    )?;
    let mut bins = stmt
        .query_map([item_id], |r| {
            let id = r.get::<_, i64>(0)?;
            let available =
                r.get::<_, f64>(1)? - used.and_then(|u| u.get(&id)).copied().unwrap_or(0.0);
            Ok((id, available, r.get::<_, bool>(2)?, r.get::<_, bool>(3)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    bins.sort_by(|a, b| {
        b.2.cmp(&a.2)
            .then_with(|| (b.1 >= requested).cmp(&(a.1 >= requested)))
            .then_with(|| b.3.cmp(&a.3))
            .then_with(|| b.1.total_cmp(&a.1))
            .then_with(|| a.0.cmp(&b.0))
    });
    let mut picks = Vec::new();
    let mut remaining = amount;
    for (location, available, _, _) in bins.into_iter().filter(|b| b.1 > QTY_EPSILON) {
        let canonical = (available * 1000.0).round() as i64;
        let mut take = remaining.min(canonical - canonical % step);
        if (take as f64 / 1000.0) > available && (take as f64 / 1000.0 - available) > QTY_EPSILON {
            take -= step;
        }
        if take > 0 {
            picks.push((location, (take as f64 / 1000.0).min(available)));
            remaining -= take;
            if remaining == 0 {
                return Ok(picks);
            }
        }
    }
    Err(SaleError::InsufficientStock {
        item_id,
        item_name: item_name.into(),
        available: (amount - remaining) as f64 / 1000.0,
        requested,
    })
}

/// Plan the bins a sale line of `requested` units is drawn from, in the shop's
/// picking preference: an open bin before a closed one, then a bin that can
/// serve the whole line, then the item's primary bin, then the fullest.
/// Returns `(location_id, qty_to_take)` pairs summing to `requested`.
///
/// The availability check and the movements must address the SAME stock, or
/// `stock_balances` drifts: the bin we always wrote to goes permanently
/// negative while the bin that actually held the goods keeps phantom stock,
/// and no physical count can reconcile either. When a single bin can serve the
/// line this returns exactly one pair — the common case, and the only case the
/// old single-bin picker got right. When the goods are spread across bins it
/// splits the line rather than driving the first bin negative.
///
/// A deactivated bin is drawn from only once every open one is exhausted.
/// Closing a location does not make the goods in it vanish — every stock
/// figure the shop sees sums that bin, and so does the availability check
/// below — so skipping it would let a line clear that check and then land on a
/// bin holding nothing, driving it negative.
///
fn deduct_item_stock(
    tx: &rusqlite::Connection,
    item_id: i64,
    requested: f64,
    _fallback_location: i64,
    sale_id: i64,
    user_id: i64,
) -> Result<(), SaleError> {
    let cat = super::pricing::catalogue(tx, item_id)?;
    let piece = cat.shape.whole.then_some(cat.shape.measure.unwrap_or(1.0));
    let now = now_epoch_ms();
    for (location, qty) in plan_sale_picks(tx, item_id, requested, piece, &cat.name, None)? {
        insert_stock_movement(
            tx,
            item_id,
            location,
            -qty,
            StockMovementKind::Sale,
            Some(sale_id),
            None,
            now,
            user_id,
        )?;
    }
    Ok(())
}

pub fn deduct_stock_for_line(
    tx: &rusqlite::Connection,
    line: StockLineRef<'_>,
    fallback_location: i64,
    sale_id: i64,
    user_id: i64,
) -> Result<(), SaleError> {
    if let Some(item_id) = line.item_id {
        deduct_item_stock(tx, item_id, line.qty, fallback_location, sale_id, user_id)?;
    } else if line.kind == "formula" {
        if let Some(fid) = line.formula_id {
            // `base_item_id` is NULL for every without-base formula. Reading it
            // as `i64` and leaning on `.optional()` only maps "no such row" to
            // None — a NULL in an existing row raised InvalidColumnType and
            // failed the whole sale. Read the column as nullable, then flatten.
            let base_item_id: Option<i64> = tx
                .query_row(
                    "SELECT base_item_id FROM formulas WHERE id = ?1",
                    params![fid],
                    |r| r.get::<_, Option<i64>>(0),
                )
                .optional()?
                .flatten();
            if let Some(base_id) = base_item_id {
                deduct_item_stock(tx, base_id, line.qty, fallback_location, sale_id, user_id)?;
            }
        }
    }
    Ok(())
}

#[test]
fn loaded_unit_rules_follow_catalogue_without_rewriting_snapshot() -> anyhow::Result<()> {
    use super::{pricing::catalogue, test_fixtures};

    crate::db::Db::open_in_memory()?.with_raw(|c| {
        c.execute_batch(
            "INSERT INTO users(name,role,pin_salt,pin_verifier,pin_length,created_at,updated_at)
             VALUES ('Test','cashier',X'00',X'00',6,0,0);
             INSERT INTO sales(no,status,user_id,subtotal,total,paid_amount)
             VALUES ('H-1','held',1,500,500,0);",
        )?;
        test_fixtures::fixture_line(c, 1)?;
        let custom = serde_json::to_value(&load_items(c, 1)?[0])?;
        assert!(custom.get("sell_unit_id").is_none());
        assert!(custom.get("whole_units_only").is_none());

        test_fixtures::item(c, 1, "SKU", "Sample", 500)?;
        c.execute("UPDATE sale_items SET item_id=1 WHERE sale_id=1", [])?;
        for (basis, code, whole) in [
            ("per_unit", "pc", false),
            ("sqft", "pc", false),
            ("sqft", "sqft", false),
            ("metre", "m", false),
            ("metre", "m", true),
        ] {
            c.execute(
                "UPDATE item_groups SET price_basis=?1, sell_unit_id=(SELECT id FROM units WHERE code=?2),
                 whole_units_only=?3 WHERE id=1",
                params![basis, code, whole],
            )?;
            c.execute(
                "UPDATE items SET measure=?1 WHERE id=1",
                [(basis != "per_unit").then_some(1.0)],
            )?;
            let shape = catalogue(c, 1)?.shape;
            let line = &load_items(c, 1)?[0];
            assert_eq!(line.sell_unit_id, Some(shape.sell.id));
            assert_eq!(line.whole_units_only, Some(shape.whole));
            assert_eq!(line.unit_type, "pc");
            assert_eq!(line.snapshot.measure, None);
        }
        Ok(())
    })
}
