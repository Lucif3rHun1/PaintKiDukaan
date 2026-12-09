//! FBill re-open / edit.
use super::helpers::*;
use crate::commands::auth::AppState;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::security::ipc_auth;
use rusqlite::params;
use rusqlite::OptionalExtension;
use serde::Deserialize;

/// Re-open and edit a fake bill. FBill is the only sale kind that allows
/// post-creation edit: replace the line items and recompute totals.
#[derive(Debug, Clone, Deserialize)]
pub struct EditFbillPayload {
    pub sale_id: i64,
    pub lines: Vec<CartLine>,
    pub bill_discount: i64,
    pub customer_id: Option<i64>,
    pub paid_amount: i64,
    pub payment_modes: Vec<PaymentSplit>,
}

pub fn edit_fbill(db: &Db, user_id: i64, payload: EditFbillPayload) -> Result<i64, SaleError> {
    edit_fbill_scoped(db, user_id, payload, false)
}

fn edit_fbill_scoped(
    db: &Db,
    user_id: i64,
    payload: EditFbillPayload,
    today_only: bool,
) -> Result<i64, SaleError> {
    if payload.lines.is_empty() {
        return Err(SaleError::EmptyCart);
    }
    for (i, l) in payload.lines.iter().enumerate() {
        if l.qty <= 0.0 || !l.qty.is_finite() {
            return Err(SaleError::BadLineQty(i));
        }
        if l.price < 0 {
            return Err(SaleError::BadLinePrice(i));
        }
        if l.line_discount < 0 {
            return Err(SaleError::Other(anyhow::anyhow!(
                "line {}: line_discount cannot be negative",
                i
            )));
        }
    }
    if payload.bill_discount < 0 {
        return Err(SaleError::Other(anyhow::anyhow!(
            "bill_discount cannot be negative"
        )));
    }
    if let Err(bad) = validate_payment_modes(&payload.payment_modes) {
        return Err(SaleError::Other(anyhow::anyhow!(
            "payment split {}: amount must be > 0",
            bad
        )));
    }
    let subtotal = cart_subtotal(&payload.lines);
    let total = cart_total(&payload.lines, payload.bill_discount);
    // An edit must satisfy the same money invariants as creation. Without
    // these, `sales.paid_amount` could exceed `total`, or disagree with the
    // `sale_payments` rows written below — permanently, and silently.
    let customer = match payload.customer_id {
        Some(id) => Some(
            db.with_raw(|c| crate::commands::customers::get_by_id(c, id))
                .map_err(|e| SaleError::Other(anyhow::anyhow!("{e}")))?
                .ok_or_else(|| SaleError::Other(anyhow::anyhow!("customer {} not found", id)))?,
        ),
        None => None,
    };
    validate_paid(payload.paid_amount, total, customer.as_ref())?;
    let paid_sum = modes_sum(&payload.payment_modes);
    if paid_sum != payload.paid_amount {
        return Err(SaleError::ModesSumMismatch {
            got: paid_sum,
            want: payload.paid_amount,
        });
    }

    let id = db.with_conn_immediate(|c| -> Result<i64, SaleError> {
        let now_epoch = chrono::Utc::now().timestamp_millis();
        let status: String = c
            .query_row(
                "SELECT status FROM sales WHERE id = ?1 AND (?2 IS NULL OR date = ?2)",
                params![payload.sale_id, today_only.then(today)],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(SaleError::Other(anyhow::anyhow!(
                "sale {} not found",
                payload.sale_id
            )))?;
        if status != "fbill" {
            return Err(SaleError::Other(anyhow::anyhow!(
                "only fbill sales can be re-opened (sale {} is status '{}')",
                payload.sale_id,
                status
            )));
        }
        validate_sale_units(c, SaleUnitLines::New(&payload.lines))?;
        let payment_json = serde_json::to_string(&payload.payment_modes).unwrap_or_else(|_| "[]".into());
        c.execute(
            "UPDATE sales SET subtotal = ?1, bill_discount = ?2, total = ?3, \
             customer_id = ?4, paid_amount = ?5, payment_modes_json = ?6, updated_by = ?7, \
             updated_at = ?8 \
             WHERE id = ?9",
            params![
                subtotal,
                payload.bill_discount,
                total,
                payload.customer_id,
                payload.paid_amount,
                payment_json,
                user_id,
                now_epoch,
                payload.sale_id
            ],
        )?;
        c.execute(
            "DELETE FROM sale_items WHERE sale_id = ?1",
            params![payload.sale_id],
        )?;
        c.execute(
            "DELETE FROM sale_payments WHERE sale_id = ?1",
            params![payload.sale_id],
        )?;
        for (i, l) in payload.lines.iter().enumerate() {
            c.execute(
                "INSERT INTO sale_items
                    (sale_id,kind,item_id,formula_id,display_name,qty,price,unit_type,line_discount,shade_note,line_order)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                params![
                    payload.sale_id,
                    l.kind,
                    l.item_id,
                    l.formula_id,
                    l.display_name,
                    l.qty,
                    l.price,
                    l.unit_type,
                    l.line_discount,
                    l.shade_note,
                    i as i64,
                ],
            )?;
        }
        for m in &payload.payment_modes {
            c.execute(
                "INSERT INTO sale_payments (sale_id, mode, amount_paise, created_at, created_by) \
                 VALUES (?1,?2,?3,?4,?5)",
                params![payload.sale_id, m.mode, m.amount, now_epoch, user_id],
            )?;
        }
        Ok(payload.sale_id)
    })?;
    Ok(id)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_edit_sale(
    state: tauri::State<'_, AppState>,
    payload: EditFbillPayload,
) -> AppResult<i64> {
    ipc_auth::authorize_err("cmd_edit_sale", state.inner())?;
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
    edit_fbill_scoped(db, user.id, payload, user.role != "owner").map_err(AppError::from)
}
