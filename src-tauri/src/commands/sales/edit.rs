//! FBill re-open / edit.
use super::helpers::*;
use crate::commands::auth::AppState;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::security::ipc_auth;
use rusqlite::params;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

/// Re-open and edit a fake bill. FBill is the only sale kind that allows
/// post-creation edit: replace the line items and recompute totals.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EditFbillPayload {
    pub sale_id: i64,
    pub lines: Vec<CartLine>,
    pub bill_discount: i64,
    pub customer_id: Option<i64>,
    pub paid_amount: i64,
    pub payment_modes: Vec<PaymentSplit>,
}

pub fn edit_fbill(db: &Db, user_id: i64, payload: EditFbillPayload) -> Result<i64, SaleError> {
    edit_fbill_scoped(db, user_id, payload, false, None)
}

fn edit_fbill_scoped(
    db: &Db,
    user_id: i64,
    payload: EditFbillPayload,
    today_only: bool,
    request_id: Option<&str>,
) -> Result<i64, SaleError> {
    use super::snapshot::*;
    db.with_conn_immediate(|c| {
        let id = payload.sale_id;
        let owner = actor_is_owner(c, user_id)?;
        let status: String = c
            .query_row(
                "SELECT status FROM sales WHERE id=?1 AND (?2 IS NULL OR date=?2)",
                params![id, today_only.then(today)],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| super::pricing::invalid("Bill not found"))?;
        if status != "fbill" {
            return Err(super::pricing::invalid("Only an FBill can be edited"));
        }
        run_sale_write(c, request_id, user_id, "cmd_edit_sale", &payload, || {
            let sale = NewSale {
                customer_id: payload.customer_id,
                kind: status,
                date: None,
                bill_discount: payload.bill_discount,
                paid_amount: payload.paid_amount,
                payment_modes: payload.payment_modes.clone(),
                validity_days: None,
                acknowledge_flag: false,
                lines: Vec::new(),
            };
            let (lines, subtotal) = prepare_lines(
                c,
                &payload.lines,
                sale.customer_id,
                owner,
                Some(id),
                sale.bill_discount,
            )?;
            let total = subtotal - sale.bill_discount;
            posting_payment(c, &sale, total, false)?;
            let json = serde_json::to_string(&sale.payment_modes).map_err(anyhow::Error::from)?;
            c.execute(
                "UPDATE sales SET subtotal=?2,bill_discount=?3,total=?4,customer_id=?5,paid_amount=?6,
                 payment_modes_json=?7,updated_by=?8,updated_at=?9 WHERE id=?1",
                params![
                    id,
                    subtotal,
                    sale.bill_discount,
                    total,
                    sale.customer_id,
                    sale.paid_amount,
                    json,
                    user_id,
                    now_epoch_ms()
                ],
            )?;
            save_lines(c, id, user_id, &lines, true)?;
            c.execute("DELETE FROM sale_payments WHERE sale_id=?1", [id])?;
            write_payments(c, id, user_id, &sale.payment_modes)?;
            Ok(id)
        })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_edit_sale(
    state: tauri::State<'_, AppState>,
    payload: EditFbillPayload,
    request_id: String,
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
    edit_fbill_scoped(
        db,
        user.id,
        payload,
        user.role != "owner",
        Some(&request_id),
    )
    .map_err(AppError::from)
}
