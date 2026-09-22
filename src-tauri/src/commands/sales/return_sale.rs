//! Sale returns (RET/...).
use rusqlite::params;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use crate::commands::_stock_movements::{insert_stock_movement, StockMovementKind};
use crate::commands::auth::AppState;
use crate::commands::sequences;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::security::ipc_auth;
use super::helpers::*;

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
}

#[derive(Debug, Clone, Serialize)]
pub struct SaleReturnLine {
    pub sale_item_id: i64,
    pub item_name: String,
    pub qty: f64,
    pub refund_paise: i64,
    pub shade_note: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ReturnError {
    #[error("return must contain at least one line")]
    EmptyLines,
    #[error("line {0}: qty must be > 0")]
    BadLineQty(usize),
    #[error("line {0}: refund_paise must be >= 0")]
    BadRefund(usize),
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
    RefundExceedsPrice { line: usize, refund: i64, allowed: i64 },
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
            ReturnError::Db(inner) => AppError::from(inner),
            ReturnError::Other(inner) => AppError::Internal(inner.to_string()),
        }
    }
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
        if l.refund_paise < 0 {
            return Err(ReturnError::BadRefund(i));
        }
        if l.sale_item_id <= 0 {
            return Err(ReturnError::StandaloneNotSupported);
        }
    }
    if let Err(i) = validate_payment_modes(&payload.payment_modes) {
        return Err(ReturnError::BadPaymentAmount(i));
    }
    // ADR-013: every returned line must resolve to a kind='item' sale line.
    // Checked here, before the sequence is minted and before any stock or
    // money mutation.
    let has_formula_line = db.with_raw(|c| -> Result<bool, rusqlite::Error> {
        for l in &payload.lines {
            let kind: Option<String> = c
                .query_row(
                    "SELECT kind FROM sale_items WHERE id = ?1",
                    params![l.sale_item_id],
                    |r| r.get(0),
                )
                .optional()?;
            if kind.as_deref() == Some("formula") {
                return Ok(true);
            }
        }
        Ok(false)
    })?;
    if has_formula_line {
        return Err(ReturnError::FormulaNotReturnable);
    }

    // Mint return number BEFORE transaction to avoid reentrant mutex deadlock.
    let no = sequences::mint_next_sale_no(db, sequences::Kind::SaleRet)
        .map_err(ReturnError::Other)?;
    let logical_date = payload.date.unwrap_or_else(today);

    let new_id = db.with_conn_immediate(|c| -> Result<i64, ReturnError> {
        // Validate the sale exists and is final.
        let row = c
            .query_row(
                "SELECT status FROM sales WHERE id = ?1",
                params![payload.sale_id],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        let status = match row {
            Some(s) => s,
            None => return Err(ReturnError::SaleNotFound(payload.sale_id)),
        };
        if status != "final" {
            return Err(ReturnError::NotAFinalSale(payload.sale_id, status));
        }

        // Per-line validation: each sale_item_id must belong to the original
        // sale, requested qty must not exceed (sold - already_returned), and
        // the refund must not exceed the line's NET value after discount (B4).
        //
        // Qty already claimed by EARLIER lines of this same payload. Nothing
        // is written until validation passes, so the `sale_return_lines` query
        // below cannot see them.
        let mut claimed: std::collections::HashMap<i64, f64> = std::collections::HashMap::new();
        for (i, l) in payload.lines.iter().enumerate() {
            let (sale_id_of_item, sold_qty, price, line_discount, unit_type): (
                i64,
                f64,
                i64,
                i64,
                String,
            ) = c
                .query_row(
                    "SELECT sale_id, qty, price, line_discount, unit_type
                     FROM sale_items WHERE id = ?1",
                    params![l.sale_item_id],
                    |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, f64>(1)?,
                            r.get::<_, i64>(2)?,
                            r.get::<_, i64>(3)?,
                            r.get::<_, String>(4)?,
                        ))
                    },
                )
                .optional()?
                .ok_or(ReturnError::SaleItemMismatch(
                    i,
                    l.sale_item_id,
                    payload.sale_id,
                ))?;
            if sale_id_of_item != payload.sale_id {
                return Err(ReturnError::SaleItemMismatch(
                    i,
                    l.sale_item_id,
                    payload.sale_id,
                ));
            }
            // Whole-unit SKUs cannot come back in halves: the restock movement
            // would leave a fraction in `stock_balances` that no physical
            // count can reconcile. Only 'mtr'/'kg' are measured continuously —
            // same split `clampQty` applies on the sale side.
            if unit_type != "mtr" && unit_type != "kg" && l.qty.fract() != 0.0 {
                return Err(ReturnError::FractionalQty {
                    line: i,
                    qty: l.qty,
                    unit_type,
                });
            }
            // B4 (refund cap). `price` is the GROSS unit price and
            // `line_discount` is a whole-line amount, so what the customer
            // actually paid for this line is `round(qty × price) −
            // line_discount`. Capping against the gross price let a discounted
            // line refund more than ever reached the drawer, so cap against the
            // line's NET value, pro-rated by the share being returned.
            let net_line_value =
                ((sold_qty * price as f64).round() as i64 - line_discount).max(0);
            let refund_for_line = (l.qty * l.refund_paise as f64).round() as i64;
            let allowed = (net_line_value as f64 * (l.qty / sold_qty)).round() as i64;
            if refund_for_line > allowed {
                return Err(ReturnError::RefundExceedsPrice {
                    line: i,
                    refund: refund_for_line,
                    allowed,
                });
            }
            let returned_before: f64 = c.query_row(
                "SELECT COALESCE(SUM(qty), 0.0) FROM sale_return_lines
                     WHERE sale_item_id = ?1",
                params![l.sale_item_id],
                |r| r.get(0),
            )?;
            // Two lines naming the same sale_item_id used to pass this cap
            // independently, because each saw `returned_before` at its
            // pre-payload value. The pair then refunded more than the line
            // ever sold, and the restock plan pushed a bin past the headroom
            // it is documented never to exceed. The UI merges by item so it
            // cannot send duplicates, but `cmd_create_sale_return` is a
            // cashier-level IPC command and takes the payload as given.
            let already = returned_before + claimed.get(&l.sale_item_id).copied().unwrap_or(0.0);
            if l.qty + already > sold_qty {
                return Err(ReturnError::QtyExceedsSold {
                    line: i,
                    requested: l.qty,
                    already,
                    sold: sold_qty,
                });
            }
            *claimed.entry(l.sale_item_id).or_insert(0.0) += l.qty;
        }

        let refund_total: i64 = payload
            .lines
            .iter()
            .map(|l| (l.qty * l.refund_paise as f64).round() as i64)
            .fold(0i64, |acc, v| acc.saturating_add(v));
        let modes_sum: i64 = payload
            .payment_modes
            .iter()
            .fold(0i64, |acc, m| acc.saturating_add(m.amount));
        if modes_sum != refund_total {
            return Err(ReturnError::ModesSumMismatch {
                got: modes_sum,
                want: refund_total,
            });
        }

        // Partition tenders: only the cash-equivalent portion reduces the
        // sale's paid_amount. The `balance` share shrinks the sale's `total`
        // only — see the money model at the UPDATE below.
        let (cash_share_paise, _balance_share_paise): (i64, i64) = payload
            .payment_modes
            .iter()
            .fold((0i64, 0i64), |(cash, bal), m| {
                if m.mode == "balance" {
                    (cash, bal.saturating_add(m.amount))
                } else {
                    (cash.saturating_add(m.amount), bal)
                }
            });

        let (sale_total, paid_amount): (i64, i64) = c.query_row(
            "SELECT total, paid_amount FROM sales WHERE id = ?1",
            params![payload.sale_id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )?;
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

        for l in &payload.lines {
            c.execute(
                "INSERT INTO sale_return_lines
                    (sale_return_id, sale_item_id, qty, refund_paise, shade_note,
                     created_at, created_by)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    return_id,
                    l.sale_item_id,
                    l.qty,
                    l.refund_paise,
                    l.shade_note,
                    created_at,
                    user_id,
                ],
            )?;
            let resolved_item_id = sale_item_id_to_item_id(c, l.sale_item_id)?;
            if let Some(item_id) = resolved_item_id {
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

fn sale_item_id_to_item_id(
    c: &rusqlite::Connection,
    sale_item_id: i64,
) -> Result<Option<i64>, ReturnError> {
    Ok(c.query_row(
        "SELECT item_id FROM sale_items WHERE id = ?1",
        params![sale_item_id],
        |r| r.get::<_, Option<i64>>(0),
    )?)
}

pub(crate) fn row_to_sale_return(
    c: &rusqlite::Connection,
    header: &SaleReturnHeader,
) -> AppResult<SaleReturn> {
    let mut stmt = c.prepare(
        "SELECT sil.sale_item_id, COALESCE(b.name || ' · ' || COALESCE(i.name, ''), COALESCE(i.name, '')), sil.qty, sil.refund_paise, sil.shade_note
         FROM sale_return_lines sil
         LEFT JOIN items i ON i.id = (
             SELECT si.item_id FROM sale_items si WHERE si.id = sil.sale_item_id
         )
         LEFT JOIN brands b ON b.id = i.brand_id
         WHERE sil.sale_return_id = ?1
         ORDER BY sil.id",
    )?;
    let lines: Vec<SaleReturnLine> = stmt
        .query_map(params![header.id], |r| {
            Ok(SaleReturnLine {
                sale_item_id: r.get(0)?,
                item_name: r.get(1)?,
                qty: r.get(2)?,
                refund_paise: r.get(3)?,
                shade_note: r.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut stmt = c.prepare(
        "SELECT mode, amount_paise, COALESCE(reference, '') FROM sale_return_payments
         WHERE sale_return_id = ?1 ORDER BY id",
    )?;
    let payment_modes: Vec<PaymentSplit> = stmt
        .query_map(params![header.id], |r| {
            Ok(PaymentSplit {
                mode: r.get(0)?,
                amount: r.get(1)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(SaleReturn {
        id: header.id,
        no: header.no.clone(),
        sale_id: header.sale_id,
        date: header.date.clone(),
        reason: header.reason.clone(),
        refund_total: header.refund_total,
        payment_modes,
        lines,
        created_at: header.created_at,
        created_by: header.created_by,
    })
}

pub(crate) struct SaleReturnHeader {
    pub(crate) id: i64,
    pub(crate) no: String,
    pub(crate) sale_id: i64,
    pub(crate) date: String,
    pub(crate) reason: Option<String>,
    pub(crate) refund_total: i64,
    pub(crate) created_at: i64,
    pub(crate) created_by: i64,
}

fn fetch_return_header(c: &rusqlite::Connection, id: i64) -> AppResult<Option<SaleReturnHeader>> {
    let row = c
        .query_row(
            "SELECT id, COALESCE(no, ''), sale_id,
                    COALESCE(date, CAST(created_at AS TEXT)) AS date,
                    reason, refund_total_paise,
                    created_at, created_by
             FROM sale_returns WHERE id = ?1",
            params![id],
            |r| {
                Ok(SaleReturnHeader {
                    id: r.get(0)?,
                    no: r.get(1)?,
                    sale_id: r.get(2)?,
                    date: r.get(3)?,
                    reason: r.get(4)?,
                    refund_total: r.get(5)?,
                    created_at: r.get::<_, i64>(6)?,
                    created_by: r.get(7)?,
                })
            },
        )
        .optional()?;
    Ok(row)
}

pub fn get_return(db: &Db, id: i64) -> AppResult<Option<SaleReturn>> {
    db.with_raw(|c| {
        let header = match fetch_return_header(c, id)? {
            Some(h) => h,
            None => return Ok(None),
        };
        Ok(Some(row_to_sale_return(c, &header)?))
    })
}

pub fn list_returns(
    db: &Db,
    customer_id: Option<i64>,
    from_date: Option<&str>,
    to_date: Option<&str>,
    limit: i64,
) -> AppResult<Vec<SaleReturn>> {
    db.with_raw(|c| {
        let mut sql = String::from(
            "SELECT sr.id, COALESCE(sr.no, ''), sr.sale_id,
                    COALESCE(sr.date, CAST(sr.created_at AS TEXT)) AS date,
                    sr.reason, sr.refund_total_paise,
                    sr.created_at AS created_at, sr.created_by
             FROM sale_returns sr
             JOIN sales s ON s.id = sr.sale_id
             WHERE 1=1",
        );
        let mut bound: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if let Some(cid) = customer_id {
            sql.push_str(&format!(" AND s.customer_id = ?{}", bound.len() + 1));
            bound.push(Box::new(cid));
        }
        if let Some(d) = from_date {
            if !d.is_empty() {
                sql.push_str(&format!(" AND sr.created_at >= ?{}", bound.len() + 1));
                bound.push(Box::new(date_to_ms(d)));
            }
        }
        if let Some(d) = to_date {
            if !d.is_empty() {
                sql.push_str(&format!(
                    " AND sr.created_at < ?{}",
                    bound.len() + 1
                ));
                bound.push(Box::new(date_to_ms(d) + 86_400_000));
            }
        }
        sql.push_str(&format!(" ORDER BY sr.id DESC LIMIT ?{}", bound.len() + 1));
        bound.push(Box::new(limit));
        let dyn_args: Vec<&dyn rusqlite::ToSql> =
            bound.iter().map(|b| &**b as &dyn rusqlite::ToSql).collect();
        let mut stmt = c.prepare(&sql)?;
        let rows = stmt.query_map(dyn_args.as_slice(), |r| {
            Ok(SaleReturnHeader {
                id: r.get(0)?,
                no: r.get(1)?,
                sale_id: r.get(2)?,
                date: r.get(3)?,
                reason: r.get(4)?,
                refund_total: r.get(5)?,
                created_at: r.get::<_, i64>(6)?,
                created_by: r.get(7)?,
            })
        })?;
        let headers: Vec<SaleReturnHeader> = rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(AppError::from)?;
        let mut out = Vec::with_capacity(headers.len());
        for h in headers {
            out.push(row_to_sale_return(c, &h)?);
        }
        Ok(out)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_create_sale_return(
    state: tauri::State<'_, AppState>,
    payload: CreateSaleReturnPayload,
) -> AppResult<i64> {
    ipc_auth::authorize_err("cmd_create_sale_return", state.inner())?;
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
    // Owner PIN re-verification is only required for non-owner operators; the
    // owner has already authenticated at unlock time.
    if user.role != "owner" {
        crate::commands::auth::verify_owner_pin(state.inner(), &payload.owner_pin)?;
    }
    let user_id = user.id;
    create_sale_return(db, user_id, payload).map_err(AppError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_get_sale_return(
    state: tauri::State<'_, AppState>,
    id: i64,
) -> AppResult<Option<SaleReturn>> {
    ipc_auth::authorize_err("cmd_get_sale_return", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    get_return(db, id)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_sale_returns(
    state: tauri::State<'_, AppState>,
    customer_id: Option<i64>,
    from_date: Option<String>,
    to_date: Option<String>,
    limit: Option<i64>,
) -> AppResult<Vec<SaleReturn>> {
    ipc_auth::authorize_err("cmd_list_sale_returns", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    list_returns(
        db,
        customer_id,
        from_date.as_deref(),
        to_date.as_deref(),
        limit.unwrap_or(100).clamp(1, 500),
    )
}

