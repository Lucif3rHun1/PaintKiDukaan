//! Sale returns (RET/...).
use super::helpers::*;
use crate::commands::_stock_movements::{insert_stock_movement, StockMovementKind};
use crate::commands::auth::{AppState, User};
use crate::commands::items::legacy_qty_precision;
use crate::commands::sequences;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::security::ipc_auth;
use rusqlite::params;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::MutexGuard;

// -----------------------------------------------------------------------------
// Sale returns (RET/...) — owner-PIN-gated, atomic.
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct CreateSaleReturnPayload {
    pub sale_id: i64,
    pub customer_id: Option<i64>,
    pub date: Option<String>,
    pub reason: Option<String>,
    pub payment_modes: Vec<PaymentSplit>,
    pub owner_pin: String,
    pub lines: Vec<CreateSaleReturnLine>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateSaleReturnLine {
    pub sale_item_id: i64,
    pub item_id: Option<i64>,
    pub qty: f64,
    pub refund_paise: i64,
    /// Exact whole-line amount; otherwise derive it from the legacy unit rate.
    pub refund_line_paise: Option<i64>,
    pub shade_note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SaleReturn {
    pub id: i64,
    pub no: String,
    pub sale_id: i64,
    pub date: String,
    pub reason: Option<String>,
    pub refund_total: i64,
    pub payment_modes: Vec<PaymentSplit>,
    pub lines: Vec<SaleReturnLine>,
    pub created_at: i64,
    pub created_by: i64,
    pub created_by_name: Option<String>,
    pub sale_no: String,
    pub sale_date: String,
    pub customer_id: Option<i64>,
    pub customer_name: Option<String>,
    pub customer_phone: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SaleReturnLine {
    pub sale_item_id: i64,
    /// None for formula/custom lines, which have no catalogue item.
    pub item_id: Option<i64>,
    pub item_name: String,
    pub qty: f64,
    pub unit_type: String,
    /// Legacy per-unit rate. Use `refund_line_paise` for the actual amount, if known.
    pub refund_paise: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refund_line_paise: Option<i64>,
    pub shade_note: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ReturnError {
    #[error("return must contain at least one line")]
    EmptyLines,
    #[error("line {0}: qty must be > 0")]
    BadLineQty(usize),
    #[error("line {0}: refund amounts must be >= 0")]
    BadRefund(usize),
    #[error("line {0}: return quantity must use at most three decimal places")]
    BadQtyPrecision(usize),
    #[error(
        "line {0}: refund cap cannot be verified from the sale history; ask the owner to review"
    )]
    RefundCapUnknown(usize),
    #[error("refund or tender total is too large")]
    AmountOverflow,
    #[error("sale_item {1} does not belong to sale {2}")]
    SaleItemMismatch(usize, i64, i64),
    #[error(
        "line {line}: return qty {requested} + already-returned {already} exceeds sold {sold}"
    )]
    QtyExceedsSold {
        line: usize,
        requested: f64,
        already: f64,
        sold: f64,
    },
    #[error("payment_modes sum ({got}) must equal refund total ({want})")]
    ModesSumMismatch { got: i64, want: i64 },
    #[error("payment split {0}: amount must be > 0")]
    BadPaymentAmount(usize),
    #[error("refund total ({refund}) exceeds refundable amount ({paid})")]
    OverRefund { refund: i64, paid: i64 },
    #[error("returns must reference a final bill (sale_id and every sale_item_id must be > 0)")]
    StandaloneNotSupported,
    /// ADR-013. A formula line's `sale_items.item_id` is NULL, so a return
    /// refunds money and restocks nothing — the `with_base` base item that
    /// was deducted at sale time never comes back. Reject, don't restock.
    #[error("formula lines are not returnable")]
    FormulaNotReturnable,
    #[error(
        "line {line}: refund {refund} exceeds the {allowed} actually charged for this line after discount"
    )]
    RefundExceedsPrice {
        line: usize,
        refund: i64,
        allowed: i64,
    },
    #[error("line {line}: '{unit_type}' items must be returned in whole units (got {qty})")]
    FractionalQty {
        line: usize,
        qty: f64,
        unit_type: String,
    },
    #[error("sale {0} not found")]
    SaleNotFound(i64),
    #[error("sale {0} is not a final bill (status: {1})")]
    NotAFinalSale(i64, String),
    #[error(transparent)]
    PostingDay(AppError),
    #[error("db error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("{0}")]
    Other(#[from] anyhow::Error),
}

impl From<ReturnError> for AppError {
    fn from(e: ReturnError) -> Self {
        match e {
            ReturnError::EmptyLines
            | ReturnError::BadLineQty(_)
            | ReturnError::BadRefund(_)
            | ReturnError::BadQtyPrecision(_)
            | ReturnError::RefundCapUnknown(_)
            | ReturnError::AmountOverflow
            | ReturnError::SaleItemMismatch(..)
            | ReturnError::QtyExceedsSold { .. }
            | ReturnError::ModesSumMismatch { .. }
            | ReturnError::NotAFinalSale(..)
            | ReturnError::OverRefund { .. }
            | ReturnError::StandaloneNotSupported
            | ReturnError::FormulaNotReturnable
            | ReturnError::RefundExceedsPrice { .. }
            | ReturnError::FractionalQty { .. }
            | ReturnError::BadPaymentAmount(_) => AppError::Validation(e.to_string()),
            ReturnError::SaleNotFound(_) => AppError::NotFound("Sale not found".into()),
            ReturnError::PostingDay(inner) => inner,
            ReturnError::Db(inner) => AppError::from(inner),
            ReturnError::Other(inner) => AppError::Internal(inner.to_string()),
        }
    }
}

pub(super) struct RefundLine {
    item_id: Option<i64>,
    kind: String,
    sold_qty: f64,
    net_paise: i64,
    unit_type: String,
    precision: Option<i64>,
    pub(super) returned_qty: f64,
    pub(super) refund_net_paise: Option<i64>,
    pub(super) refunded_paise: Option<i64>,
}

fn qty_milli(qty: f64) -> Option<i64> {
    let milli = (qty * 1000.0).round();
    (milli >= 0.0 && milli < i64::MAX as f64 && (qty - milli / 1000.0).abs() <= QTY_EPSILON)
        .then_some(milli as i64)
}

/// Shared by the return validator and the invoice read used to preview returns.
pub(super) fn load_refund_lines(
    c: &rusqlite::Connection,
    sale_id: i64,
) -> rusqlite::Result<HashMap<i64, RefundLine>> {
    let mut stmt = c.prepare(
        "SELECT si.id, si.item_id, si.kind, si.qty, si.price, si.line_discount,
                COALESCE(stock_unit.code, si.unit_type),
                COALESCE(stock_unit.quantity_precision, line_unit.quantity_precision),
                s.bill_discount, COALESCE(SUM(rl.qty), 0.0),
                COALESCE(SUM(rl.refund_line_paise), 0),
                COUNT(rl.id) > COUNT(rl.refund_line_paise)
         FROM sales s JOIN sale_items si ON si.sale_id = s.id
         LEFT JOIN items i ON i.id = si.item_id
         LEFT JOIN sale_units stock_unit ON stock_unit.id = i.sell_unit_id
         LEFT JOIN sale_units line_unit ON line_unit.code = si.unit_type
         LEFT JOIN sale_return_lines rl ON rl.sale_item_id = si.id
         WHERE s.id = ?1 AND s.status = 'final'
         GROUP BY si.id ORDER BY si.line_order, si.id",
    )?;
    let rows = stmt
        .query_map([sale_id], |r| {
            let sold_qty = r.get::<_, f64>(3)?;
            let price = r.get::<_, i64>(4)?;
            let line_discount = r.get::<_, i64>(5)?;
            let returned_qty = r.get::<_, f64>(9)?;
            let refunded = r.get::<_, i64>(10)?;
            let unknown = r.get::<_, bool>(11)?
                || qty_milli(sold_qty).unwrap_or(0) <= 0
                || qty_milli(returned_qty).is_none();
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(8)?,
                RefundLine {
                    item_id: r.get(1)?,
                    kind: r.get(2)?,
                    sold_qty,
                    net_paise: ((sold_qty * price as f64).round() as i64)
                        .saturating_sub(line_discount)
                        .max(0),
                    unit_type: r.get(6)?,
                    precision: r.get(7)?,
                    returned_qty,
                    refund_net_paise: None,
                    refunded_paise: (!unknown).then_some(refunded),
                },
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let subtotal = rows
        .iter()
        .try_fold(0i64, |sum, (_, _, l)| sum.checked_add(l.net_paise))
        .map(i128::from);
    let mut running_net = 0i128;
    let mut allocated_discount = 0i128;
    Ok(rows
        .into_iter()
        .map(|(id, bill_discount, mut line)| {
            match subtotal {
                Some(0) => line.refund_net_paise = Some(0),
                Some(subtotal) => {
                    // Prefix differences allocate every discount paise, including on formula lines.
                    running_net += i128::from(line.net_paise);
                    let discount = i128::from(bill_discount).clamp(0, subtotal);
                    let through_line = discount * running_net / subtotal;
                    line.refund_net_paise =
                        Some(line.net_paise - (through_line - allocated_discount) as i64);
                    allocated_discount = through_line;
                }
                // Sale creation saturates the subtotal; it cannot tell us how much each line earned.
                None => line.refunded_paise = None,
            }
            (id, line)
        })
        .collect())
}

pub fn create_sale_return(
    db: &Db,
    user_id: i64,
    payload: CreateSaleReturnPayload,
) -> Result<i64, ReturnError> {
    if payload.lines.is_empty() {
        return Err(ReturnError::EmptyLines);
    }
    // B5: standalone returns (sale_id <= 0 / sale_item_id <= 0) skipped every
    // qty and price check while still incrementing stock, and their rows are
    // dangling FK references. Every return must come from a final bill.
    if payload.sale_id <= 0 {
        return Err(ReturnError::StandaloneNotSupported);
    }
    for (i, l) in payload.lines.iter().enumerate() {
        if l.qty <= 0.0 || !l.qty.is_finite() {
            return Err(ReturnError::BadLineQty(i));
        }
        if l.refund_paise < 0 || l.refund_line_paise.is_some_and(|amount| amount < 0) {
            return Err(ReturnError::BadRefund(i));
        }
        if l.sale_item_id <= 0 {
            return Err(ReturnError::StandaloneNotSupported);
        }
    }
    if let Err(i) = validate_payment_modes(&payload.payment_modes) {
        return Err(ReturnError::BadPaymentAmount(i));
    }
    let logical_date = payload.date.unwrap_or_else(today);

    let new_id = db.with_conn_immediate(|c| -> Result<i64, ReturnError> {
        crate::commands::day_close::ensure_posting_day_open(c, &logical_date)
            .map_err(ReturnError::PostingDay)?;
        // Validate the sale exists and is final.
        let row = c
            .query_row(
                "SELECT status, total, paid_amount FROM sales WHERE id = ?1",
                params![payload.sale_id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()?;
        let (status, sale_total, paid_amount) = match row {
            Some(s) => s,
            None => return Err(ReturnError::SaleNotFound(payload.sale_id)),
        };
        if status != "final" {
            return Err(ReturnError::NotAFinalSale(payload.sale_id, status));
        }

        let mut original = load_refund_lines(c, payload.sale_id)?;
        let mut validated = Vec::with_capacity(payload.lines.len());
        let mut refund_total = 0i64;
        for (i, l) in payload.lines.iter().enumerate() {
            let line = original
                .get_mut(&l.sale_item_id)
                .ok_or(ReturnError::SaleItemMismatch(
                    i,
                    l.sale_item_id,
                    payload.sale_id,
                ))?;
            if line.kind == "formula" {
                return Err(ReturnError::FormulaNotReturnable);
            }
            // Whole-unit SKUs cannot come back in halves: the restock movement
            // would leave a fraction in `stock_balances` that no physical
            // count can reconcile.
            let precision = line
                .precision
                .or_else(|| legacy_qty_precision(&line.unit_type))
                .unwrap_or(0);
            if precision != 3 && l.qty.fract() != 0.0 {
                return Err(ReturnError::FractionalQty {
                    line: i,
                    qty: l.qty,
                    unit_type: line.unit_type.clone(),
                });
            }
            if qty_milli(l.qty).unwrap_or(0) <= 0 {
                return Err(ReturnError::BadQtyPrecision(i));
            }
            let through_qty = line.returned_qty + l.qty;
            // kg/mtr quantities are binary floats: 0.1 + 0.2 lands a hair
            // above 0.3, which would refuse the last 0.2 of a 0.3 kg line.
            if through_qty > line.sold_qty + QTY_EPSILON {
                return Err(ReturnError::QtyExceedsSold {
                    line: i,
                    requested: l.qty,
                    already: line.returned_qty,
                    sold: line.sold_qty,
                });
            }

            let amount = match l.refund_line_paise {
                Some(amount) => amount,
                None => {
                    let rounded = (l.qty * l.refund_paise as f64).round();
                    if rounded >= i64::MAX as f64 {
                        return Err(ReturnError::AmountOverflow);
                    }
                    rounded as i64
                }
            };
            if amount > 0 {
                let (Some(net), Some(refunded), Some(through), Some(sold)) = (
                    line.refund_net_paise,
                    line.refunded_paise,
                    qty_milli(through_qty),
                    qty_milli(line.sold_qty),
                ) else {
                    return Err(ReturnError::RefundCapUnknown(i));
                };
                // Cap against all returned quantity and all paid money, including earlier
                // lines in this payload. The final quantity earns the whole remaining net.
                let earned =
                    (i128::from(net) * i128::from(through.min(sold)) / i128::from(sold)) as i64;
                let allowed = (earned - refunded).max(0);
                if amount > allowed {
                    return Err(ReturnError::RefundExceedsPrice {
                        line: i,
                        refund: amount,
                        allowed,
                    });
                }
                line.refunded_paise = Some(refunded + amount);
            }
            line.returned_qty = through_qty;
            refund_total = refund_total
                .checked_add(amount)
                .ok_or(ReturnError::AmountOverflow)?;
            validated.push((l, amount, line.item_id));
        }
        let modes_sum = payload
            .payment_modes
            .iter()
            .try_fold(0i64, |acc, m| acc.checked_add(m.amount))
            .ok_or(ReturnError::AmountOverflow)?;
        if modes_sum != refund_total {
            return Err(ReturnError::ModesSumMismatch {
                got: modes_sum,
                want: refund_total,
            });
        }

        // Partition tenders: only the cash-equivalent portion reduces the
        // sale's paid_amount. The `balance` share shrinks the sale's `total`
        // only — see the money model at the UPDATE below.
        let cash_share_paise: i64 = payload
            .payment_modes
            .iter()
            .filter(|m| m.mode != "balance")
            .map(|m| m.amount)
            .sum();
        // Cash can only be handed back out of cash actually received.
        if cash_share_paise > paid_amount {
            return Err(ReturnError::OverRefund {
                refund: cash_share_paise,
                paid: paid_amount,
            });
        }
        // B3: the whole refund (cash + balance) shrinks the sale, so it can
        // never exceed what is left of the sale's value. Without this the
        // balance share was unbounded and could zero out any customer's
        // arrears in one call.
        if refund_total > sale_total {
            return Err(ReturnError::OverRefund {
                refund: refund_total,
                paid: sale_total,
            });
        }

        let default_location: i64 = c
            .query_row(
                "SELECT id FROM locations WHERE is_active = 1 ORDER BY id LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| {
                ReturnError::Other(anyhow::anyhow!(
                    "No active location. Create one under Settings → Locations first."
                ))
            })?;
        let created_at = now_epoch_ms();
        let reason = payload.reason.clone();

        let no = sequences::mint_next_sale_no_with_conn(c, sequences::Kind::SaleRet)
            .map_err(ReturnError::Other)?;
        let return_id: i64 = c.query_row(
            "INSERT INTO sale_returns
                (no, sale_id, refund_total_paise, reason, date, created_at, created_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             RETURNING id",
            params![
                no,
                payload.sale_id,
                refund_total,
                reason,
                logical_date,
                created_at,
                user_id
            ],
            |r| r.get(0),
        )?;

        for (l, amount, item_id) in validated {
            c.execute(
                "INSERT INTO sale_return_lines
                    (sale_return_id, sale_item_id, qty, refund_paise, refund_line_paise, shade_note,
                     created_at, created_by)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    return_id,
                    l.sale_item_id,
                    l.qty,
                    l.refund_paise,
                    amount,
                    l.shade_note,
                    created_at,
                    user_id,
                ],
            )?;
            if let Some(item_id) = item_id {
                // Planned AFTER this return's header row exists, so a payload
                // with two lines of the same item sees its own earlier lines'
                // movements as already-restocked and does not double-book a bin.
                for (location_id, qty) in
                    plan_return_restocks(c, payload.sale_id, item_id, l.qty, default_location)?
                {
                    insert_stock_movement(
                        c,
                        item_id,
                        location_id,
                        qty,
                        StockMovementKind::Return,
                        Some(return_id),
                        None,
                        created_at,
                        user_id,
                    )?;
                }
            }
        }

        for m in &payload.payment_modes {
            c.execute(
                "INSERT INTO sale_return_payments
                    (sale_return_id, mode, amount_paise, reference, created_at, created_by)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    return_id,
                    m.mode,
                    m.amount,
                    Option::<String>::None,
                    created_at,
                    user_id,
                ],
            )?;
        }

        // MONEY MODEL (B1 + B2). Outstanding is DERIVED as
        //   opening + SUM(sales.total - sales.paid_amount) - SUM(customer_payments)
        // so a refund must shrink the SALE, not just its paid_amount:
        //
        //   total       -= refund_total       (cash share + balance share)
        //   paid_amount -= cash_share_paise   (only cash left the drawer)
        //
        // Checked against every case:
        //   (a) ₹1000 fully paid, ₹300 cash refund → 700/700, owes 0.        ✓
        //   (b) ₹1000 unpaid credit, ₹300 balance refund → 700/0, owes 700.  ✓
        //       (a cash refund here is rejected above: nothing was received)
        //   (c) ₹1000 paid ₹600, ₹300 cash refund → 700/300, owes 400.       ✓
        //   (d) refund larger than the balance / the sale → rejected above.  ✓
        //
        // `balance` deliberately writes NO customer_payments row: that table
        // CHECKs amount_paise > 0 and the ledger SUBTRACTS SUM(amount_paise),
        // so a positive row would clear the customer's arrears on top of
        // giving the goods back — the shop paying twice.
        c.execute(
            "UPDATE sales
             SET total = MAX(0, total - ?1),
                 paid_amount = MAX(0, paid_amount - ?2)
             WHERE id = ?3",
            params![refund_total, cash_share_paise, payload.sale_id],
        )?;

        Ok(return_id)
    })?;
    Ok(new_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sale_return_uses_custom_stock_unit_precision() {
        for (code, precision) in [("roll", 0), ("litre", 3)] {
            let db = Db::open_in_memory().unwrap();
            db.with_raw(|c| {
                c.execute(
                    "INSERT INTO sale_units (code, label, quantity_precision) VALUES (?1, ?1, ?2)",
                    params![code, precision],
                )
                .unwrap();
                let unit_id = c.last_insert_rowid();
                c.execute(
                    "INSERT INTO items (sku_code, name, unit_code, unit_label, sell_unit_id, retail_price_paise, cost_paise, created_at, updated_at)
                     VALUES ('SKU-1', 'Test item', 'pcs', 'Pieces', ?1, 100, 50, 0, 0)",
                    params![unit_id],
                )
                .unwrap();
                c.execute_batch(
                    "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at)
                     VALUES ('Owner', 'owner', X'00', X'00', 6, 0, 0);
                     INSERT INTO locations (name, is_active, created_at, updated_at)
                     VALUES ('Shop', 1, 0, 0);
                     INSERT INTO sales (no, status, date, subtotal, bill_discount, total, paid_amount, user_id)
                     VALUES ('INV-TEST', 'final', 1735689600000, 200, 0, 200, 200, 1);
                     INSERT INTO sale_items (sale_id, item_id, qty, price, unit_type)
                     VALUES (1, 1, 2, 100, 'pcs');",
                )
                .unwrap();
            });
            let result = create_sale_return(
                &db,
                1,
                CreateSaleReturnPayload {
                    sale_id: 1,
                    customer_id: None,
                    date: None,
                    reason: None,
                    payment_modes: vec![PaymentSplit {
                        mode: "cash".into(),
                        amount: 50,
                    }],
                    owner_pin: String::new(),
                    lines: vec![CreateSaleReturnLine {
                        sale_item_id: 1,
                        item_id: Some(1),
                        qty: 0.5,
                        refund_paise: 100,
                        refund_line_paise: None,
                        shade_note: None,
                    }],
                },
            );
            if precision == 0 {
                assert!(matches!(
                    result,
                    Err(ReturnError::FractionalQty { line: 0, unit_type, .. }) if unit_type == code
                ));
            } else {
                result.unwrap();
                let qty = db.with_raw(|c| {
                    c.query_row("SELECT qty FROM stock_movements", [], |r| {
                        r.get::<_, f64>(0)
                    })
                    .unwrap()
                });
                assert_eq!(qty, 0.5);
            }
        }
    }
}

/// Smallest quantity treated as real stock. Mirrors the sale side's
/// `helpers::QTY_EPSILON` (private there): splitting a restock across bins
/// leaves the same binary residue subtraction does, and `stock_movements`
/// bans `qty = 0` but not `qty = 1e-16`.
const QTY_EPSILON: f64 = 1e-9;

/// Plan the bins a returned line goes back into: the bins this SALE actually
/// took the item from, less whatever earlier returns against the same sale
/// already put back. Returns `(location_id, qty_to_add)` pairs summing to
/// `requested`.
///
/// Sale picking is per-ITEM and one line can drain several bins, so the old
/// single `LIMIT 1` location restocked goods into bins they were never in:
/// one bin grew phantom stock, the other stayed short, and the item total
/// stayed right so nothing alerted.
///
/// PARTIAL returns drain the largest outstanding sale movement first. Because
/// each plan subtracts what prior returns already restocked, repeated partials
/// compose: two returns of 5 against a sale of 10 put back exactly 10, and a
/// bin can never take back more than it gave out.
///
/// An empty plan — no sale movements for this item, i.e. a sale predating this
/// change or one written while stock tracking was off — falls through to
/// `fallback_location`, preserving the pre-existing behaviour rather than
/// failing the return.
///
/// ponytail: the pool is keyed on (sale_id, item_id) because `stock_movements`
/// carries no `sale_item_id`. One invoice holding both a tinting formula whose
/// base is item X and a plain line of X therefore shares one pool, so returning
/// the plain line can refill the bin the formula drew from instead of its own.
/// Formula lines are never returnable (ADR-013), so that share is permanent.
/// The item total stays correct either way; only the per-bin split is wrong.
/// Upgrade path: add `sale_item_id` to `stock_movements` and key the pool on it.
fn plan_return_restocks(
    c: &rusqlite::Connection,
    sale_id: i64,
    item_id: i64,
    requested: f64,
    fallback_location: i64,
) -> Result<Vec<(i64, f64)>, rusqlite::Error> {
    let mut stmt = c.prepare(
        "SELECT sm.location_id,
                -SUM(sm.qty),
                COALESCE((SELECT SUM(rm.qty) FROM stock_movements rm
                           WHERE rm.ref_kind = 'return'
                             AND rm.item_id = ?2
                             AND rm.location_id = sm.location_id
                             AND rm.ref_id IN
                                 (SELECT id FROM sale_returns WHERE sale_id = ?1)), 0.0)
           FROM stock_movements sm
          WHERE sm.ref_kind = 'sale' AND sm.ref_id = ?1 AND sm.item_id = ?2
          GROUP BY sm.location_id",
    )?;
    let mut bins: Vec<(i64, f64)> = stmt
        .query_map(params![sale_id, item_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, f64>(1)? - r.get::<_, f64>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    // Headroom under the epsilon is float residue, not goods.
    bins.retain(|(_, headroom)| *headroom > QTY_EPSILON);
    bins.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut picks: Vec<(i64, f64)> = Vec::new();
    let mut remaining = requested;
    for (location_id, headroom) in bins {
        if remaining <= QTY_EPSILON {
            break;
        }
        let put = remaining.min(headroom);
        if put <= QTY_EPSILON {
            continue;
        }
        picks.push((location_id, put));
        remaining -= put;
    }

    // Anything still unplaced. The qty cap above (`qty + already <= sold`)
    // keeps a return inside what the sale movements took, so this is either
    // binary residue or a sale with no movements for this item at all.
    if remaining > QTY_EPSILON {
        if picks.is_empty() {
            picks.push((fallback_location, remaining));
        } else {
            picks[0].1 += remaining;
        }
    }
    Ok(picks)
}

/// One header row per return, with its bill, customer and who recorded it.
/// Shared by the detail and the list; map rows with `return_header`.
pub(crate) const RETURN_SELECT: &str = "SELECT sr.id, COALESCE(sr.no, ''), sr.sale_id,
        COALESCE(sr.date, CAST(sr.created_at AS TEXT)), sr.reason, sr.refund_total_paise,
        sr.created_at, sr.created_by, u.name, s.no, s.date, s.customer_id, c.name, c.phone
     FROM sale_returns sr
     JOIN sales s ON s.id = sr.sale_id
     LEFT JOIN customers c ON c.id = s.customer_id
     LEFT JOIN users u ON u.id = sr.created_by";

/// Maps a `RETURN_SELECT` row; lines and tenders are left empty.
pub(crate) fn return_header(r: &rusqlite::Row) -> rusqlite::Result<SaleReturn> {
    Ok(SaleReturn {
        id: r.get(0)?,
        no: r.get(1)?,
        sale_id: r.get(2)?,
        date: r.get(3)?,
        reason: r.get(4)?,
        refund_total: r.get(5)?,
        payment_modes: Vec::new(),
        lines: Vec::new(),
        created_at: r.get(6)?,
        created_by: r.get(7)?,
        created_by_name: r.get(8)?,
        sale_no: r.get(9)?,
        sale_date: r.get(10)?,
        customer_id: r.get(11)?,
        customer_name: r.get(12)?,
        customer_phone: r.get(13)?,
    })
}

/// Fills each return's refund tenders with one query.
pub(crate) fn load_payment_modes(
    c: &rusqlite::Connection,
    returns: &mut [SaleReturn],
) -> AppResult<()> {
    if returns.is_empty() {
        return Ok(());
    }
    let ids: Vec<i64> = returns.iter().map(|r| r.id).collect();
    let mut stmt = c.prepare(&format!(
        "SELECT sale_return_id, mode, amount_paise FROM sale_return_payments
         WHERE sale_return_id IN ({}) ORDER BY id",
        vec!["?"; ids.len()].join(",")
    ))?;
    let rows = stmt.query_map(rusqlite::params_from_iter(&ids), |r| {
        Ok((
            r.get::<_, i64>(0)?,
            PaymentSplit {
                mode: r.get(1)?,
                amount: r.get(2)?,
            },
        ))
    })?;
    for row in rows {
        let (id, split) = row?;
        if let Some(ret) = returns.iter_mut().find(|r| r.id == id) {
            ret.payment_modes.push(split);
        }
    }
    Ok(())
}

fn load_lines(c: &rusqlite::Connection, ret: &mut SaleReturn) -> AppResult<()> {
    let mut stmt = c.prepare(
        "SELECT sil.sale_item_id, COALESCE(b.name || ' · ' || COALESCE(i.name, ''), COALESCE(i.name, '')),
                sil.qty, COALESCE(si.unit_type, 'pcs'), sil.refund_paise, sil.shade_note, si.item_id,
                sil.refund_line_paise
         FROM sale_return_lines sil
         LEFT JOIN sale_items si ON si.id = sil.sale_item_id
         LEFT JOIN items i ON i.id = si.item_id
         LEFT JOIN brands b ON b.id = i.brand_id
         WHERE sil.sale_return_id = ?1
         ORDER BY sil.id",
    )?;
    ret.lines = stmt
        .query_map(params![ret.id], |r| {
            Ok(SaleReturnLine {
                sale_item_id: r.get(0)?,
                item_name: r.get(1)?,
                qty: r.get(2)?,
                unit_type: r.get(3)?,
                refund_paise: r.get(4)?,
                shade_note: r.get(5)?,
                item_id: r.get(6)?,
                refund_line_paise: r.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(())
}

pub fn get_return(db: &Db, id: i64) -> AppResult<Option<SaleReturn>> {
    get_return_on_day(db, id, None)
}

fn get_return_on_day(db: &Db, id: i64, day: Option<&str>) -> AppResult<Option<SaleReturn>> {
    db.with_raw(|c| {
        let Some(mut ret) = c
            .query_row(
                &format!("{RETURN_SELECT} WHERE sr.id = ?1 AND (?2 IS NULL OR sr.date = ?2)"),
                params![id, day],
                return_header,
            )
            .optional()?
        else {
            return Ok(None);
        };
        load_lines(c, &mut ret)?;
        load_payment_modes(c, std::slice::from_mut(&mut ret))?;
        Ok(Some(ret))
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_create_sale_return(
    state: tauri::State<'_, AppState>,
    payload: CreateSaleReturnPayload,
) -> AppResult<i64> {
    create_sale_return_with_pin(
        state.inner(),
        payload,
        crate::commands::auth::verify_owner_pin,
    )
}

type ReturnContext<'a> = (MutexGuard<'a, Option<Db>>, MutexGuard<'a, Option<User>>);

fn lock_return_context(state: &AppState, generation: u64) -> AppResult<ReturnContext<'_>> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let session = state
        .session
        .lock()
        .map_err(|_| AppError::Internal("session lock poisoned".into()))?;
    if state.session_generation() != generation {
        return Err(AppError::Unauthorized(
            "session changed during sale return".into(),
        ));
    }
    Ok((db, session))
}

fn create_sale_return_with_pin(
    state: &AppState,
    mut payload: CreateSaleReturnPayload,
    verify_owner_pin: impl FnOnce(&AppState, &str) -> AppResult<()>,
) -> AppResult<i64> {
    const COMMAND: &str = "cmd_create_sale_return";
    let generation = state.session_generation();
    ipc_auth::authorize_err(COMMAND, state)?;
    let (db_guard, session) = lock_return_context(state, generation)?;
    let db = db_guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let user = session.as_ref().ok_or(AppError::NotUnlocked)?;
    // Owner PIN re-verification is only required for non-owner operators; the
    // owner has already authenticated at unlock time.
    if user.role == "owner" {
        return create_sale_return(db, user.id, payload).map_err(AppError::from);
    }
    let actor = user.clone();
    // The lockout path takes both guards to tear down the session.
    drop(session);
    drop(db_guard);
    verify_owner_pin(state, &payload.owner_pin)?;
    ipc_auth::authorize_err(COMMAND, state)?;

    let (db_guard, session) = lock_return_context(state, generation)?;
    let db = db_guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let user = session.as_ref().ok_or(AppError::NotUnlocked)?;
    if user.id != actor.id || user.name != actor.name || user.role != actor.role || !user.is_active
    {
        return Err(AppError::Unauthorized(
            "session changed during sale return".into(),
        ));
    }
    let day = today();
    if payload.date.as_deref().is_some_and(|date| date != day) {
        return Err(AppError::Forbidden(
            "cashier returns must be dated today".into(),
        ));
    }
    if payload.sale_id > 0
        && !db.with_raw(|c| {
            c.query_row(
                "SELECT EXISTS(SELECT 1 FROM sales WHERE id = ?1 AND date = ?2)",
                params![payload.sale_id, day],
                |r| r.get::<_, bool>(0),
            )
        })?
    {
        return Err(AppError::NotFound("Sale not found".into()));
    }
    payload.date = Some(day);
    create_sale_return(db, user.id, payload).map_err(AppError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_get_sale_return(
    state: tauri::State<'_, AppState>,
    id: i64,
) -> AppResult<Option<SaleReturn>> {
    let state = state.inner();
    let generation = state.session_generation();
    ipc_auth::authorize_err("cmd_get_sale_return", state)?;
    let (db, session) = lock_return_context(state, generation)?;
    let db = db.as_ref().ok_or(AppError::NotUnlocked)?;
    let user = session.as_ref().ok_or(AppError::NotUnlocked)?;
    let day = (user.role != "owner").then(today);
    get_return_on_day(db, id, day.as_deref())
}

#[cfg(test)]
mod session_tests {
    use super::*;
    use crate::commands::auth;
    use crate::crypto::kdf;
    use crate::db::keywrap::{self, KeywrapRow, PinRole};
    use std::sync::mpsc;
    use std::time::Duration;
    use tauri::Manager;
    use zeroize::Zeroizing;

    const OWNER_PIN: &str = "123456";
    const CASHIER_PIN: &str = "234567";
    const HISTORICAL_DAY: &str = "2000-01-01";

    fn cashier_with_keystore() -> (AppState, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db");
        let db = Db::open_in_memory().unwrap();
        let mut row = KeywrapRow {
            id: 1,
            role: PinRole::Real,
            pin_salt: vec![],
            pin_params: vec![],
            pin_wrapped_dek: vec![],
            pin_verifier: vec![],
            rec_salt: vec![],
            rec_params: vec![],
            rec_wrapped_dek: vec![],
            backup_salt: vec![],
            version: 1,
            created_at: 0,
            updated_at: 0,
        };
        keywrap::rewrap_pin(&mut row, db.dek(), OWNER_PIN).unwrap();
        auth::write_keywrap_to_keystore(&path, &row).unwrap();
        let salt = kdf::random_salt();
        let verifier =
            Zeroizing::new(kdf::derive_pin_kek(CASHIER_PIN, &salt, &kdf::KdfParams::PIN).unwrap());
        db.with_raw(|c| {
            c.execute(
                "INSERT INTO users (id, name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at)
                 VALUES (1, 'Cashier', 'cashier', ?1, ?2, 6, 0, 0)",
                params![&salt[..], &verifier[..]],
            )
            .unwrap();
            c.execute_batch(
                "INSERT INTO users (id, name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at)
                 VALUES (2, 'Owner', 'owner', X'00', X'00', 6, 0, 0);
                 INSERT INTO locations (name, is_active, created_at, updated_at)
                 VALUES ('Shop', 1, 0, 0);
                 INSERT INTO items (sku_code, name, unit_code, unit_label, sell_unit_id, retail_price_paise, cost_paise, created_at, updated_at)
                 SELECT 'SKU-1', 'Test item', 'pcs', 'Pieces', id, 100, 50, 0, 0 FROM sale_units WHERE code = 'pcs';",
            )
            .unwrap();
            c.execute(
                "INSERT INTO sales (id, no, date, status, user_id, subtotal, total, paid_amount)
                 VALUES (1, 'INV-TODAY', ?1, 'final', 1, 200, 200, 200),
                        (2, 'INV-OLD', ?2, 'final', 1, 200, 200, 200)",
                params![today(), HISTORICAL_DAY],
            )
            .unwrap();
            c.execute_batch(
                "INSERT INTO sale_items (id, sale_id, item_id, qty, price, unit_type)
                 VALUES (1, 1, 1, 2, 100, 'pcs'), (2, 2, 1, 2, 100, 'pcs');",
            )
            .unwrap();
        });
        let state = AppState::default();
        *state.db_path.lock().unwrap() = Some(path);
        *state.db.lock().unwrap() = Some(db);
        set_operator(&state, 1, "Cashier", "cashier");
        (state, dir)
    }

    fn set_operator(state: &AppState, id: i64, name: &str, role: &str) {
        let _db = state.db.lock().unwrap();
        state.replace_session(
            &mut state.session.lock().unwrap(),
            Some(User {
                id,
                name: name.into(),
                role: role.into(),
                is_active: true,
            }),
        );
    }

    fn return_payload(sale_id: i64, pin: &str) -> CreateSaleReturnPayload {
        CreateSaleReturnPayload {
            sale_id,
            customer_id: None,
            date: None,
            reason: None,
            payment_modes: vec![PaymentSplit {
                mode: "cash".into(),
                amount: 100,
            }],
            owner_pin: pin.into(),
            lines: vec![CreateSaleReturnLine {
                sale_item_id: sale_id,
                item_id: None,
                qty: 1.0,
                refund_paise: 100,
                refund_line_paise: None,
                shade_note: None,
            }],
        }
    }

    fn return_writes(state: &AppState) -> (i64, i64) {
        state.db.lock().unwrap().as_ref().unwrap().with_raw(|c| {
            c.query_row(
                "SELECT (SELECT COUNT(*) FROM sale_returns),
                        (SELECT COALESCE(SUM(last_serial), 0) FROM daily_counters WHERE prefix = 'RET')",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        })
    }

    fn run_bounded(test: impl FnOnce() + Send + 'static) {
        let (send, recv) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            test();
            send.send(()).unwrap();
        });
        match recv.recv_timeout(Duration::from_secs(15)) {
            Err(mpsc::RecvTimeoutError::Timeout) => panic!("sale return did not complete"),
            _ => worker.join().unwrap(),
        }
    }

    #[test]
    fn owner_pin_lockout_completes_and_tears_down_return_session() {
        run_bounded(|| {
            let (state, _dir) = cashier_with_keystore();
            let app = tauri::test::mock_app();
            app.manage(state);
            let state = app.state::<AppState>();
            let threshold = crate::commands::settings::failed_attempts_lockout(&state);
            *state.failed_attempts.lock().unwrap() = threshold - 1;
            let generation = state.session_generation();
            let result = cmd_create_sale_return(app.state(), return_payload(1, "654321"));
            let until = match result {
                Err(AppError::LockedOut { until }) => until,
                other => panic!("expected owner PIN lockout, got {other:?}"),
            };
            assert!(state.db.lock().unwrap().is_none());
            assert!(state.session.lock().unwrap().is_none());
            assert_eq!(state.session_generation(), generation + 1);
            let path = state.db_path.lock().unwrap().clone().unwrap();
            let row = auth::read_lockout_from_keystore(&path).unwrap();
            assert_eq!(row.failed_attempts, i64::from(threshold));
            assert_eq!(row.locked_until.unwrap() as u64 * 1000, until);
        });
    }

    #[test]
    fn owner_pin_approval_rejects_same_cashier_after_logout_and_login() {
        run_bounded(|| {
            let (state, _dir) = cashier_with_keystore();
            let app = tauri::test::mock_app();
            app.manage(state);
            let state = app.state::<AppState>();
            let generation = state.session_generation();
            let result =
                create_sale_return_with_pin(&state, return_payload(1, OWNER_PIN), |state, pin| {
                    auth::verify_owner_pin(state, pin)?;
                    auth::logout_for_switch(app.state())?;
                    assert_eq!(state.session_generation(), generation + 1);
                    let login =
                        auth::login_user(app.state(), "Cashier".into(), CASHIER_PIN.into())?;
                    let user = login.user.unwrap();
                    assert_eq!(
                        (
                            user.id,
                            user.name.as_str(),
                            user.role.as_str(),
                            user.is_active
                        ),
                        (1, "Cashier", "cashier", true)
                    );
                    assert_eq!(state.session_generation(), generation + 2);
                    Ok(())
                });
            assert!(matches!(result, Err(AppError::Unauthorized(message))
                if message == "session changed during sale return"));
            assert_eq!(return_writes(&state), (0, 0));
        });
    }

    #[test]
    fn cashier_return_submit_and_detail_are_limited_to_shop_today() {
        let (state, _dir) = cashier_with_keystore();
        let app = tauri::test::mock_app();
        app.manage(state);
        let state = app.state::<AppState>();
        assert!(matches!(
            cmd_create_sale_return(app.state(), return_payload(2, OWNER_PIN)),
            Err(AppError::NotFound(_))
        ));
        let mut backdated = return_payload(1, OWNER_PIN);
        backdated.date = Some(HISTORICAL_DAY.into());
        assert!(matches!(
            cmd_create_sale_return(app.state(), backdated),
            Err(AppError::Forbidden(_))
        ));
        assert_eq!(return_writes(&state), (0, 0));

        let own = cmd_create_sale_return(app.state(), return_payload(1, OWNER_PIN)).unwrap();
        let detail = cmd_get_sale_return(app.state(), own).unwrap().unwrap();
        assert_eq!(detail.date, today());
        assert_eq!(detail.created_by, 1);

        set_operator(&state, 2, "Owner", "owner");
        let next_day = cmd_create_sale_return(app.state(), return_payload(2, "")).unwrap();
        let mut backdated = return_payload(2, "");
        backdated.date = Some(HISTORICAL_DAY.into());
        let historical = cmd_create_sale_return(app.state(), backdated).unwrap();
        let detail = cmd_get_sale_return(app.state(), historical)
            .unwrap()
            .unwrap();
        assert_eq!(detail.date, HISTORICAL_DAY);
        assert_eq!(detail.created_by, 2);

        set_operator(&state, 1, "Cashier", "cashier");
        assert!(cmd_get_sale_return(app.state(), historical)
            .unwrap()
            .is_none());
        let detail = cmd_get_sale_return(app.state(), next_day).unwrap().unwrap();
        assert_eq!(detail.date, today());
        assert_eq!(detail.sale_date, HISTORICAL_DAY);
        assert_eq!(detail.refund_total, 100);
    }
}
