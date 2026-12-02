//! Shared sales types, cart math, row mappers, and stock helpers.
use crate::commands::_stock_movements::{insert_stock_movement, StockMovementKind};
use crate::commands::customers;
use crate::error::AppError;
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
    pub unit_type: String, // "pcs" | "mtr" | "kg"
    pub line_discount: i64,
    pub shade_note: Option<String>,
    pub line_order: i64,
    /// Aggregated qty already returned across all prior returns for this
    /// sale_item. Computed via LEFT JOIN to sale_return_lines. Defaults to 0
    /// when no returns exist. Use `qty - returned_qty` for refundable headroom.
    #[serde(default)]
    pub returned_qty: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentSplit {
    pub mode: String, // "cash" | "upi" | "card" | "bank" | "cheque"
    pub amount: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CartLine {
    pub kind: String, // "item" | "formula"
    pub item_id: Option<i64>,
    pub formula_id: Option<i64>,
    pub display_name: Option<String>,
    pub qty: f64, // BASE units (frontend already converted box → base)
    pub price: i64,
    pub unit_type: String,
    pub line_discount: i64,
    pub shade_note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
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

#[derive(Debug, Clone, Deserialize)]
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
    #[error("only held bills can be resumed or discarded (sale {0} is {1})")]
    NotAHeldBill(i64, String),
    #[error("only quotations can be converted (sale {0} is {1})")]
    NotAQuotation(i64, String),
    #[error("quotation {quotation_id} was already converted to bill #{sale_id}")]
    AlreadyConverted { quotation_id: i64, sale_id: i64 },
    #[error("invalid kind: {0} (expected 'quotation', 'final', 'fbill', or 'held')")]
    InvalidKind(String),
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

/// Map typed business-rule errors to user-facing AppError variants so the
/// toast renders a meaningful message instead of the generic
/// "An unexpected error occurred." string used by `Internal`.
impl From<SaleError> for AppError {
    fn from(e: SaleError) -> Self {
        match e {
            SaleError::EmptyCart
            | SaleError::BadLineQty(_)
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
            SaleError::Db(inner) => AppError::from(inner),
            SaleError::Other(inner) => AppError::Internal(inner.to_string()),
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
}

/// Authoritative cart totals computed by Rust's `line_value` / `cart_subtotal`
/// / `cart_total`. Used by the frontend for read-only previewing so the UI
/// cannot drift from the formulas Rust will apply when persisting the sale.
#[derive(Debug, Clone, Serialize)]
pub struct CartPreview {
    pub lines: Vec<CartPreviewLine>,
    pub cart_subtotal_paise: i64,
    pub cart_total_paise: i64,
    pub bill_discount_paise: i64,
}

/// Pure cart math exposed as a Tauri command so the frontend can render
/// authoritative totals without duplicating the formula. No DB access; safe
/// to call as often as the UI needs.
///
/// ACL note: commands.toml lists this as `cashier`, but the return type is a
/// bare `CartPreview`, leaving no channel to report a denial. It is pure
/// arithmetic over caller-supplied input with no DB or session access, so an
/// unauthorized caller learns nothing it did not already send.
#[tauri::command(rename_all = "snake_case")]
pub fn cmd_preview_cart_total(lines: Vec<CartLine>, bill_discount: i64) -> CartPreview {
    let preview_lines = lines
        .iter()
        .map(|l| CartPreviewLine {
            line_value_paise: (l.qty * l.price as f64).round() as i64,
            line_subtotal_paise: line_value(l),
        })
        .collect();
    let subtotal = cart_subtotal(&lines);
    CartPreview {
        lines: preview_lines,
        cart_subtotal_paise: subtotal,
        cart_total_paise: (subtotal - bill_discount).max(0),
        bill_discount_paise: bill_discount,
    }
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
    let mut stmt = c.prepare(
        "SELECT si.id, si.kind, si.item_id, si.formula_id,
                COALESCE(si.display_name, COALESCE(b.name || ' · ' || i.name, i.name), f.id_code, '') AS display_name,
                i.sku_code,
                si.qty, si.price, si.unit_type, si.line_discount,
                si.shade_note, si.line_order,
                COALESCE((SELECT SUM(srl.qty) FROM sale_return_lines srl
                          WHERE srl.sale_item_id = si.id), 0.0) AS returned_qty
         FROM sale_items si
         LEFT JOIN items i ON i.id = si.item_id
         LEFT JOIN brands b ON b.id = i.brand_id
         LEFT JOIN formulas f ON f.id = si.formula_id
         WHERE si.sale_id = ?1
         ORDER BY si.line_order",
    )?;
    let rows = stmt.query_map(params![sale_id], |r| {
        Ok(SaleItem {
            id: r.get(0)?,
            kind: r.get(1)?,
            item_id: r.get(2)?,
            formula_id: r.get(3)?,
            display_name: r.get(4)?,
            sku_code: r.get(5)?,
            qty: r.get(6)?,
            price: r.get(7)?,
            unit_type: r.get(8)?,
            line_discount: r.get(9)?,
            shade_note: r.get(10)?,
            line_order: r.get(11)?,
            returned_qty: r.get(12)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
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
         COALESCE(c.name, ''), COALESCE(bp.paid, s.paid_amount) AS effective_paid",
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
/// `fallback_location` carries the whole line when the item has no positive
/// balance anywhere, which the availability check already refuses; it stays as
/// the guard against indexing an empty plan.
fn plan_stock_picks(
    tx: &rusqlite::Connection,
    item_id: i64,
    requested: f64,
    fallback_location: i64,
) -> Result<Vec<(i64, f64)>, rusqlite::Error> {
    let mut stmt = tx.prepare(
        "SELECT sb.location_id, sb.qty
           FROM stock_balances sb
           JOIN locations l ON l.id = sb.location_id
          WHERE sb.item_id = ?1 AND sb.qty > 0
          ORDER BY l.is_active DESC,
                   (sb.qty >= ?2) DESC,
                   (sb.location_id = (SELECT primary_location_id FROM items WHERE id = ?1)) DESC,
                   sb.qty DESC",
    )?;
    let bins: Vec<(i64, f64)> = stmt
        .query_map(params![item_id, requested], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    // Bounded by the bin list, so it cannot spin: every iteration either takes
    // from one bin or skips it, and `remaining` never grows.
    let mut picks: Vec<(i64, f64)> = Vec::new();
    let mut remaining = requested;
    for (location_id, qty) in bins {
        if remaining <= QTY_EPSILON {
            break;
        }
        let take = remaining.min(qty);
        if take <= QTY_EPSILON {
            continue;
        }
        picks.push((location_id, take));
        remaining -= take;
    }

    // Anything still unplaced. Every bin holding a positive balance is a
    // candidate now, and the availability check sums no more than those, so a
    // line that clears the check is always coverable here and `remaining` can
    // only be binary residue. Park it on the preferred bin so the item total
    // stays honest if that ever stops holding.
    if remaining > QTY_EPSILON {
        if picks.is_empty() {
            picks.push((fallback_location, remaining));
        } else {
            picks[0].1 += remaining;
        }
    }
    Ok(picks)
}

/// Check availability for one item and write the deduction as one movement per
/// bin drawn from. Shared by the plain-item and formula-base-item paths.
fn deduct_item_stock(
    tx: &rusqlite::Connection,
    item_id: i64,
    requested: f64,
    fallback_location: i64,
    sale_id: i64,
    user_id: i64,
) -> Result<(), SaleError> {
    let available: f64 = tx
        .query_row(
            "SELECT COALESCE(SUM(qty), 0.0) FROM stock_balances WHERE item_id = ?1",
            params![item_id],
            |r| r.get(0),
        )
        .unwrap_or(0.0);
    if available < requested {
        let item_name: String = tx
            .query_row(
                "SELECT COALESCE(b.name || ' · ' || i.name, i.name) FROM items i LEFT JOIN brands b ON b.id = i.brand_id WHERE i.id = ?1",
                params![item_id], |r| r.get(0),
            )
            .unwrap_or_else(|_| "unknown".into());
        return Err(SaleError::InsufficientStock {
            item_id,
            item_name,
            available,
            requested,
        });
    }
    // One timestamp for the whole line: the split is a bookkeeping detail, not
    // several picks at different moments.
    let created_at = now_epoch_ms();
    for (location_id, qty) in plan_stock_picks(tx, item_id, requested, fallback_location)? {
        insert_stock_movement(
            tx,
            item_id,
            location_id,
            -qty,
            StockMovementKind::Sale,
            Some(sale_id),
            None,
            created_at,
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
