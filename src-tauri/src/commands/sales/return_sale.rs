//! Sale returns (RET/...).
use super::helpers::*;
use super::pricing::{catalogue, qty_milli, quantity_with_basis};
use super::snapshot::{
    snapshot_row, snapshot_select, stock_line_key, LineSnapshot, SNAPSHOT_COLUMNS,
};
use crate::commands::_stock_movements::{insert_stock_movement, StockMovementKind};
use crate::commands::auth::{AppState, User};
use crate::commands::sequences;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::security::ipc_auth;
use crate::units::pricing::rounded_basis_qty;
use rusqlite::params;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::MutexGuard;

// -----------------------------------------------------------------------------
// Sale returns (RET/...) — owner-PIN-gated, atomic.
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CreateSaleReturnPayload {
    pub sale_id: i64,
    pub customer_id: Option<i64>,
    pub date: Option<String>,
    pub reason: Option<String>,
    pub payment_modes: Vec<PaymentSplit>,
    #[serde(skip_serializing)]
    pub owner_pin: String,
    pub lines: Vec<CreateSaleReturnLine>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct CreateSaleReturnLine {
    pub sale_item_id: i64,
    pub item_id: Option<i64>,
    pub qty: f64,
    pub entered_unit_id: Option<i64>,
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
    #[serde(flatten)]
    pub snapshot: LineSnapshot,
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
    PostingDay(#[from] AppError),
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
            ReturnError::Db(_) | ReturnError::Other(_) => {
                AppError::Internal("Could not save or load return".into())
            }
        }
    }
}

pub(super) struct RefundLine {
    item_id: Option<i64>,
    kind: String,
    snap: LineSnapshot,
    pub(super) returned_qty: f64,
    pub(super) refund_net_paise: Option<i64>,
    pub(super) refunded_paise: Option<i64>,
}

/// Shared by the return validator and the invoice read used to preview returns.
pub(super) fn load_refund_lines(
    c: &rusqlite::Connection,
    sale_id: i64,
) -> rusqlite::Result<HashMap<i64, RefundLine>> {
    let mut stmt=c.prepare(&format!("SELECT si.id,si.item_id,si.kind,{},
      COALESCE((SELECT SUM(CAST(round(rl.basis_qty*1000) AS INTEGER)) FROM sale_return_lines rl WHERE rl.sale_item_id=si.id),0),
      COALESCE((SELECT SUM(rl.refund_total_paise) FROM sale_return_lines rl WHERE rl.sale_item_id=si.id),0),
      NOT EXISTS(SELECT 1 FROM sale_return_lines rl WHERE rl.sale_item_id=si.id AND
        (rl.measure IS NOT si.measure OR rl.basis_unit_id<>si.basis_unit_id OR rl.basis_qty<>round(rl.basis_qty,3)))
      FROM sale_items si JOIN sales s ON s.id=si.sale_id WHERE s.id=?1 AND s.status='final' ORDER BY si.line_order,si.id",
      snapshot_select("si")))?;
    let rows = stmt.query_map([sale_id], |r| {
        let snap = snapshot_row(r, 3)?;
        let returned_milli = r.get::<_, i64>(21)?;
        let refunded = r.get::<_, i64>(22)?;
        let verifiable = r.get::<_, bool>(23)?
            && qty_milli(snap.basis_qty).is_some_and(|q| q > 0 && returned_milli <= q)
            && refunded <= snap.net_paise;
        Ok((
            r.get(0)?,
            RefundLine {
                item_id: r.get(1)?,
                kind: r.get(2)?,
                returned_qty: returned_milli as f64 / 1000.0,
                refund_net_paise: verifiable.then_some(snap.net_paise),
                refunded_paise: verifiable.then_some(refunded),
                snap,
            },
        ))
    })?;
    rows.collect()
}

pub fn create_sale_return(
    db: &Db,
    user_id: i64,
    payload: CreateSaleReturnPayload,
) -> Result<i64, ReturnError> {
    create_sale_return_scoped(db, user_id, &payload, None, None)
}

fn validate_return(payload: &CreateSaleReturnPayload) -> Result<(), ReturnError> {
    if payload.lines.is_empty() {
        return Err(ReturnError::EmptyLines);
    }
    if payload.sale_id <= 0 {
        return Err(ReturnError::StandaloneNotSupported);
    }
    for (i, l) in payload.lines.iter().enumerate() {
        if l.sale_item_id <= 0 {
            return Err(ReturnError::StandaloneNotSupported);
        }
        if l.qty <= 0.0 || !l.qty.is_finite() {
            return Err(ReturnError::BadLineQty(i));
        }
        if l.refund_paise < 0 || l.refund_line_paise.is_some_and(|p| p < 0) {
            return Err(ReturnError::BadRefund(i));
        }
    }
    if let Err(i) = validate_payment_modes(&payload.payment_modes) {
        return Err(ReturnError::BadPaymentAmount(i));
    }
    Ok(())
}

fn create_sale_return_scoped(
    db: &Db,
    user_id: i64,
    payload: &CreateSaleReturnPayload,
    request_id: Option<&str>,
    cashier_day: Option<&str>,
) -> Result<i64, ReturnError> {
    let write = |c: &rusqlite::Connection| {
        validate_return(payload)?;
        let logical_date = cashier_day
            .or(payload.date.as_deref())
            .map(str::to_owned)
            .unwrap_or_else(today);
        crate::commands::day_close::ensure_posting_day_open(c, &logical_date)
            .map_err(ReturnError::PostingDay)?;
        let (status,sale_total,paid,customer): (String,i64,i64,Option<i64>)=c.query_row(
            "SELECT status,total-COALESCE((SELECT SUM(refund_total_paise) FROM sale_returns r WHERE r.sale_id=sales.id),0),paid_amount,customer_id FROM sales WHERE id=?1",
            [payload.sale_id], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
        ).optional()?.ok_or(ReturnError::SaleNotFound(payload.sale_id))?;
        if status != "final" {
            return Err(ReturnError::NotAFinalSale(payload.sale_id, status));
        }
        if payload.customer_id.is_some() && payload.customer_id != customer {
            return Err(ReturnError::StandaloneNotSupported);
        }
        let mut original = load_refund_lines(c, payload.sale_id)?;
        let mut refund_total = 0_i64;
        let mut validated = Vec::with_capacity(payload.lines.len());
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
            if l.item_id.is_some() && l.item_id != line.item_id {
                return Err(ReturnError::SaleItemMismatch(
                    i,
                    l.sale_item_id,
                    payload.sale_id,
                ));
            }
            let s = &line.snap;
            let unit_id = l.entered_unit_id.unwrap_or(s.entered_unit_id);
            let unit = if unit_id == s.entered_unit_id || unit_id == s.basis_unit_id {
                crate::commands::units::get_unit(c, unit_id).map_err(ReturnError::PostingDay)?
            } else {
                super::pricing::entered_unit(c, Some(unit_id), "")
                    .map_err(|e| ReturnError::PostingDay(e.into()))?
            };
            let cat = line
                .item_id
                .map(|id| catalogue(c, id))
                .transpose()
                .map_err(|e| ReturnError::PostingDay(e.into()))?;
            let shape = cat.as_ref().map(|c| &c.shape);
            if shape.is_some_and(|shape| {
                shape.stock.id != s.basis_unit_id || shape.measure != s.measure
            }) || (shape.is_none() && unit_id != s.entered_unit_id)
            {
                return Err(ReturnError::RefundCapUnknown(i));
            }
            let qty = quantity_with_basis(l.qty, &unit, shape, |pieces, factor| {
                // Undo exactly the original stock movement on a full legacy return.
                if line.returned_qty == 0.0
                    && unit_id == s.entered_unit_id
                    && l.qty == s.entered_qty
                    && pieces == s.piece_qty
                    && s.measure == Some(factor)
                    && (pieces * factor * 1000.0).round() / 1000.0 == s.basis_qty
                {
                    s.basis_qty
                } else {
                    rounded_basis_qty(pieces, factor)
                }
            })
            .map_err(|_| {
                if shape.is_some_and(|sh| sh.whole) {
                    ReturnError::FractionalQty {
                        line: i,
                        qty: l.qty,
                        unit_type: unit.code.clone(),
                    }
                } else {
                    ReturnError::BadQtyPrecision(i)
                }
            })?;
            let sold = qty_milli(s.basis_qty)
                .filter(|q| *q > 0)
                .ok_or(ReturnError::RefundCapUnknown(i))?;
            let prior = qty_milli(line.returned_qty).ok_or(ReturnError::RefundCapUnknown(i))?;
            let through = prior + qty_milli(qty.basis).ok_or(ReturnError::BadQtyPrecision(i))?;
            if through > sold {
                return Err(ReturnError::QtyExceedsSold {
                    line: i,
                    requested: qty.basis,
                    already: line.returned_qty,
                    sold: s.basis_qty,
                });
            }
            let amount = match l.refund_line_paise {
                Some(n) => n,
                None => crate::units::pricing::price_line(
                    crate::units::pricing::RateBasis::PerPiece,
                    l.qty,
                    l.qty,
                    l.refund_paise
                        .checked_mul(1000)
                        .ok_or(ReturnError::AmountOverflow)?,
                )
                .map_err(|_| ReturnError::AmountOverflow)?,
            };
            let net = line
                .refund_net_paise
                .ok_or(ReturnError::RefundCapUnknown(i))?;
            let refunded = line
                .refunded_paise
                .ok_or(ReturnError::RefundCapUnknown(i))?;
            let allowed = (prorate(net, through, sold) - refunded).max(0);
            if amount > allowed {
                return Err(ReturnError::RefundExceedsPrice {
                    line: i,
                    refund: amount,
                    allowed,
                });
            }
            line.refunded_paise = Some(refunded + amount);
            line.returned_qty = through as f64 / 1000.0;
            refund_total = refund_total
                .checked_add(amount)
                .ok_or(ReturnError::AmountOverflow)?;
            let delta = |money| prorate(money, through, sold) - prorate(money, prior, sold);
            let (code, label) = if unit_id == s.entered_unit_id {
                (s.entered_unit_code.clone(), s.entered_unit_label.clone())
            } else if unit_id == s.basis_unit_id {
                (s.basis_unit_code.clone(), s.basis_unit_label.clone())
            } else {
                (unit.code, unit.label)
            };
            let snap = LineSnapshot {
                entered_qty: qty.entered,
                entered_unit_id: unit_id,
                entered_unit_code: code,
                entered_unit_label: label,
                basis_qty: qty.basis,
                piece_qty: qty.pieces,
                gross_paise: delta(s.gross_paise),
                line_discount_paise: delta(s.line_discount_paise),
                bill_discount_paise: delta(s.bill_discount_paise),
                net_paise: allowed,
                ..s.clone()
            };
            validated.push((l, amount, line.item_id, snap));
        }
        let sum = payload
            .payment_modes
            .iter()
            .try_fold(0_i64, |n, m| n.checked_add(m.amount))
            .ok_or(ReturnError::AmountOverflow)?;
        if sum != refund_total {
            return Err(ReturnError::ModesSumMismatch {
                got: sum,
                want: refund_total,
            });
        }
        let cash = payload
            .payment_modes
            .iter()
            .filter(|m| m.mode != "balance")
            .map(|m| m.amount)
            .sum::<i64>();
        if cash > paid {
            return Err(ReturnError::OverRefund { refund: cash, paid });
        }
        if refund_total > sale_total {
            return Err(ReturnError::OverRefund {
                refund: refund_total,
                paid: sale_total,
            });
        }
        let now = now_epoch_ms();
        let no = sequences::mint_next_sale_no_with_conn(c, sequences::Kind::SaleRet)?;
        let id: i64=c.query_row("INSERT INTO sale_returns(no,sale_id,refund_total_paise,reason,date,created_at,created_by)
           VALUES (?1,?2,?3,?4,?5,?6,?7) RETURNING id",
           params![no,payload.sale_id,refund_total,payload.reason,logical_date,now,user_id],|r|r.get(0))?;
        let mut insert=c.prepare(&format!("INSERT INTO sale_return_lines
            (sale_return_id,sale_item_id,refund_total_paise,shade_note,created_at,created_by,{SNAPSHOT_COLUMNS})
            VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24)"))?;
        for (l, amount, item, s) in validated {
            insert.execute(params![
                id,
                l.sale_item_id,
                amount,
                l.shade_note,
                now,
                user_id,
                s.entered_qty,
                s.entered_unit_id,
                s.entered_unit_code,
                s.entered_unit_label,
                s.basis_unit_id,
                s.basis_unit_code,
                s.basis_unit_label,
                s.basis_qty,
                s.piece_qty,
                s.measure,
                s.measure_unit_label,
                s.rate_milli_paise,
                s.rate_basis,
                s.rate_source,
                s.gross_paise,
                s.line_discount_paise,
                s.bill_discount_paise,
                s.net_paise
            ])?;
            if let Some(item) = item {
                let note = stock_line_key(l.sale_item_id);
                for (location, qty) in
                    plan_return_restocks(c, payload.sale_id, item, s.basis_qty, &note)?
                {
                    insert_stock_movement(
                        c,
                        item,
                        location,
                        qty,
                        StockMovementKind::Return,
                        Some(id),
                        Some(&note),
                        now,
                        user_id,
                    )?;
                }
            }
        }
        for m in &payload.payment_modes {
            c.execute("INSERT INTO sale_return_payments (sale_return_id,mode,amount_paise,created_at,created_by) VALUES (?1,?2,?3,?4,?5)",params![id,m.mode,m.amount,now,user_id])?;
        }
        // The original invoice stays fixed; counter cash remaining still backs later refunds.
        c.execute(
            "UPDATE sales SET paid_amount=paid_amount-?1 WHERE id=?2",
            params![cash, payload.sale_id],
        )?;
        Ok(id)
    };
    db.with_conn_immediate(|c| {
        let Some(id) = request_id else {
            return write(c);
        };
        let owner = super::snapshot::actor_is_owner(c, user_id).map_err(AppError::from)?;
        if let Some(day) = cashier_day {
            if payload.sale_id > 0
                && !c.query_row(
                    "SELECT EXISTS(SELECT 1 FROM sales WHERE id = ?1 AND date = ?2)",
                    params![payload.sale_id, day],
                    |r| r.get::<_, bool>(0),
                )?
            {
                return Err(ReturnError::SaleNotFound(payload.sale_id));
            }
        } else if !owner {
            return Err(AppError::Forbidden("Owner approval required".into()).into());
        }
        crate::commands::idempotency::run(c, id, user_id, "cmd_create_sale_return", payload, || {
            write(c)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sale_return_uses_custom_stock_unit_precision() {
        for (item, code, stock, measure) in
            [(1, "pc", "pc", None), (3, "half_m", "m", Some(0.5_f64))]
        {
            let db = crate::commands::purchases::tests::seeded_db();
            db.with_raw(|c| {
                c.execute_batch("INSERT INTO units(code,label,dimension_class,base_code,factor_to_base,quantity_precision,created_at,updated_at) VALUES ('half_m','Half metre','length','m',0.5,3,0,0);").unwrap();
                if let Some(measure)=measure {
                    c.execute("UPDATE item_groups SET sell_unit_id=(SELECT id FROM units WHERE code=?2) WHERE id=?1",params![item,code]).unwrap();
                    c.execute("UPDATE items SET measure=?2 WHERE id=?1",params![item,measure]).unwrap();
                }
                insert_stock_movement(c,item,1,10.0,StockMovementKind::Adjustment,None,Some("opening count"),0,1).unwrap();
            });
            let id = super::super::create_final_bill(
                &db,
                1,
                NewSale {
                    customer_id: None,
                    kind: "final".into(),
                    date: None,
                    bill_discount: 0,
                    paid_amount: 200,
                    payment_modes: vec![PaymentSplit {
                        mode: "cash".into(),
                        amount: 200,
                    }],
                    validity_days: None,
                    acknowledge_flag: false,
                    lines: vec![CartLine {
                        kind: "item".into(),
                        item_id: Some(item),
                        qty: 2.0,
                        unit_type: code.into(),
                        explicit_rate: true,
                        rate_milli_paise: Some(100_000),
                        rate_basis: Some("per_piece".into()),
                        ..Default::default()
                    }],
                },
            )
            .unwrap();
            let invoice = super::super::get(&db, id).unwrap().unwrap();
            let result = create_sale_return(
                &db,
                1,
                CreateSaleReturnPayload {
                    sale_id: id,
                    customer_id: None,
                    date: None,
                    reason: None,
                    owner_pin: String::new(),
                    payment_modes: vec![PaymentSplit {
                        mode: "cash".into(),
                        amount: 50,
                    }],
                    lines: vec![CreateSaleReturnLine {
                        sale_item_id: invoice.items[0].id,
                        item_id: Some(item),
                        qty: 0.5,
                        refund_line_paise: Some(50),
                        ..Default::default()
                    }],
                },
            );
            if code == "pc" {
                assert!(matches!(
                    result,
                    Err(ReturnError::FractionalQty { line: 0, .. })
                ));
            } else {
                let ret = get_return(&db, result.unwrap()).unwrap().unwrap();
                assert_eq!(
                    (
                        ret.refund_total,
                        ret.lines[0].snapshot.basis_qty,
                        ret.lines[0].unit_type.as_str()
                    ),
                    (50, 0.25, code)
                );
                let invoice = super::super::get(&db, id).unwrap().unwrap();
                assert_eq!(
                    (
                        invoice.total,
                        invoice.refund_total_paise,
                        invoice.net_total_paise
                    ),
                    (200, 50, 150)
                );
                let (qty,basis):(f64,String)=db.with_raw(|c|c.query_row("SELECT sm.qty,u.code FROM stock_movements sm JOIN units u ON u.id=sm.basis_unit_id WHERE sm.ref_kind='return'",[],|r|Ok((r.get(0)?,r.get(1)?)))).unwrap();
                assert_eq!((qty, basis.as_str()), (0.25, stock));
            }
        }
    }
}

pub(crate) fn prorate(total: i64, through: i64, whole: i64) -> i64 {
    if whole == 0 {
        return 0;
    }
    (i128::from(total) * i128::from(through) / i128::from(whole)) as i64
}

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
/// Keep repeated variations and formula base items in separate pools using
/// the original sale-line key. Refuse stock returns without matching picks.
fn plan_return_restocks(
    c: &rusqlite::Connection,
    sale_id: i64,
    item_id: i64,
    requested: f64,
    note: &str,
) -> Result<Vec<(i64, f64)>, ReturnError> {
    let mut stmt=c.prepare("WITH picked AS (
      SELECT location_id,-SUM(CAST(round(qty*1000) AS INTEGER)) qty FROM stock_movements
      WHERE ref_kind='sale' AND ref_id=?1 AND item_id=?2 AND note=?3 GROUP BY location_id
    ), restored AS (
      SELECT rm.location_id,SUM(CAST(round(rm.qty*1000) AS INTEGER)) qty FROM stock_movements rm
      JOIN sale_returns r ON r.id=rm.ref_id WHERE rm.ref_kind='return' AND r.sale_id=?1 AND rm.item_id=?2 AND rm.note=?3
      GROUP BY rm.location_id
    ) SELECT p.location_id,p.qty-COALESCE(r.qty,0) headroom FROM picked p
        LEFT JOIN restored r ON r.location_id=p.location_id WHERE headroom>0 ORDER BY headroom DESC,p.location_id")?;
    let mut rows = stmt.query(params![sale_id, item_id, note])?;
    let mut remaining = qty_milli(requested).ok_or(ReturnError::RefundCapUnknown(0))?;
    let mut picks = Vec::new();
    while let Some(r) = rows.next()? {
        let qty = remaining.min(r.get(1)?);
        picks.push((r.get(0)?, qty as f64 / 1000.0));
        remaining -= qty;
        if remaining == 0 {
            return Ok(picks);
        }
    }
    Err(ReturnError::RefundCapUnknown(0))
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
    let mut stmt=c.prepare(&format!("SELECT rl.sale_item_id,si.item_id,COALESCE(si.display_name,''),rl.refund_total_paise,rl.shade_note,
       {} FROM sale_return_lines rl JOIN sale_items si ON si.id=rl.sale_item_id WHERE rl.sale_return_id=?1 ORDER BY rl.id",
        snapshot_select("rl")))?;
    ret.lines = stmt
        .query_map([ret.id], |r| {
            let snap = snapshot_row(r, 5)?;
            let refund = r.get::<_, i64>(3)?;
            Ok(SaleReturnLine {
                sale_item_id: r.get(0)?,
                item_id: r.get(1)?,
                item_name: r.get(2)?,
                qty: snap.entered_qty,
                unit_type: snap.entered_unit_code.clone(),
                refund_paise: (refund as f64 / snap.entered_qty).round() as i64,
                refund_line_paise: Some(refund),
                shade_note: r.get(4)?,
                snapshot: snap,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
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
    request_id: String,
) -> AppResult<i64> {
    create_sale_return_with_pin(
        state.inner(),
        payload,
        crate::commands::auth::verify_owner_pin,
        &request_id,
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
    payload: CreateSaleReturnPayload,
    verify_owner_pin: impl FnOnce(&AppState, &str) -> AppResult<()>,
    request_id: &str,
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
        return create_sale_return_scoped(db, user.id, &payload, Some(request_id), None)
            .map_err(AppError::from);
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
    create_sale_return_scoped(db, user.id, &payload, Some(request_id), Some(&day))
        .map_err(AppError::from)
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
                 VALUES ('Shop', 1, 0, 0);",
            )
            .unwrap();
            super::super::test_fixtures::item(c,1,"SKU-1","Test item",100).unwrap();
            c.execute("INSERT INTO stock_balances(item_id,location_id,qty,updated_at) VALUES(1,1,10,0)",[]).unwrap();
        });
        for date in [today(), HISTORICAL_DAY.into()] {
            super::super::create_final_bill(
                &db,
                1,
                NewSale {
                    customer_id: None,
                    kind: "final".into(),
                    date: Some(date),
                    bill_discount: 0,
                    paid_amount: 200,
                    payment_modes: vec![PaymentSplit {
                        mode: "cash".into(),
                        amount: 200,
                    }],
                    validity_days: None,
                    acknowledge_flag: false,
                    lines: vec![CartLine {
                        kind: "item".into(),
                        item_id: Some(1),
                        qty: 2.0,
                        unit_type: "pc".into(),
                        ..Default::default()
                    }],
                },
            )
            .unwrap();
        }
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
                entered_unit_id: None,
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
            let result = cmd_create_sale_return(
                app.state(),
                return_payload(1, "654321"),
                uuid::Uuid::new_v4().to_string(),
            );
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
            let result = create_sale_return_with_pin(
                &state,
                return_payload(1, OWNER_PIN),
                |state, pin| {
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
                },
                &uuid::Uuid::new_v4().to_string(),
            );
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
        let request_id = || uuid::Uuid::new_v4().to_string();
        assert!(matches!(
            cmd_create_sale_return(app.state(), return_payload(2, OWNER_PIN), request_id()),
            Err(AppError::NotFound(_))
        ));
        let mut backdated = return_payload(1, OWNER_PIN);
        backdated.date = Some(HISTORICAL_DAY.into());
        assert!(matches!(
            cmd_create_sale_return(app.state(), backdated, request_id()),
            Err(AppError::Forbidden(_))
        ));
        assert_eq!(return_writes(&state), (0, 0));

        let own = cmd_create_sale_return(app.state(), return_payload(1, OWNER_PIN), request_id())
            .unwrap();
        let detail = cmd_get_sale_return(app.state(), own).unwrap().unwrap();
        assert_eq!(detail.date, today());
        assert_eq!(detail.created_by, 1);

        set_operator(&state, 2, "Owner", "owner");
        let next_day =
            cmd_create_sale_return(app.state(), return_payload(2, ""), request_id()).unwrap();
        let mut backdated = return_payload(2, "");
        backdated.date = Some(HISTORICAL_DAY.into());
        let historical = cmd_create_sale_return(app.state(), backdated, request_id()).unwrap();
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
