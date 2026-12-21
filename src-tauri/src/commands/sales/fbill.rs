//! Fake-bill create + convert-to-fbill.
use super::helpers::*;
use crate::commands::auth::AppState;
use crate::commands::sequences;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::security::ipc_auth;
use rusqlite::params;
use rusqlite::OptionalExtension;

/// Create a fake bill — identical to a final bill except NO stock deduction.
/// Supports payments, customer, all fields. Not returnable. Re-open editable
/// via `edit_fbill`. Status = "fbill".
pub fn create_fbill(db: &Db, user_id: i64, sale: NewSale) -> Result<i64, SaleError> {
    super::final_sale::create_bill(db, user_id, &sale, "fbill", None)
}

// ----- Convert to FBill -----

/// Convert an existing final (or fbill) sale into a new FBill. Creates a brand
/// new sale with `kind = 'fbill'`, copying customer, lines, totals, and
/// payments. The source sale is left untouched — no stock reversal.
pub fn convert_to_fbill(db: &Db, user_id: i64, source_id: i64) -> Result<i64, SaleError> {
    convert_to_fbill_scoped(db, user_id, source_id, false, None)
}

fn convert_to_fbill_scoped(
    db: &Db,
    user_id: i64,
    source_id: i64,
    today_only: bool,
    request_id: Option<&str>,
) -> Result<i64, SaleError> {
    db.with_conn_immediate(|c| {
        let date = today();
        let allowed_day = today_only.then_some(date.as_str());
        // Load source sale
        let (customer_id, subtotal, bill_discount, total, paid_amount, status, payment_json) = c
            .query_row(
                "SELECT customer_id, subtotal, bill_discount, total,
                  COALESCE((SELECT SUM(amount_paise) FROM sale_payments WHERE sale_id=sales.id),0),
                 status, payment_modes_json FROM sales WHERE id = ?1
                    AND (?2 IS NULL OR date = ?2)",
                params![source_id, allowed_day],
                |r| {
                    Ok((
                        r.get::<_, Option<i64>>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                    ))
                },
            )
            .optional()
            .map_err(SaleError::Db)?
            .ok_or(SaleError::Other(anyhow::anyhow!(
                "source sale {} not found",
                source_id
            )))?;

        if status != "final" && status != "fbill" {
            return Err(SaleError::Other(anyhow::anyhow!(
                "can only convert final or fbill sales (sale {} is '{}')",
                source_id,
                status
            )));
        }

        let owner = super::snapshot::actor_is_owner(c, user_id)?;
        if !owner && c.query_row(
            "SELECT EXISTS(SELECT 1 FROM sale_items WHERE sale_id=?1 AND line_order>=0 AND rate_milli_paise=0)",
            [source_id], |r|r.get::<_,bool>(0),
        )? {
            return Err(super::pricing::invalid("Only the owner may post a zero rate"));
        }
        run_sale_write(c, request_id, user_id, "cmd_convert_to_fbill", &source_id, || {
            let no = sequences::mint_next_sale_no_with_conn(c, sequences::Kind::SaleFbk)
                .map_err(SaleError::Other)?;
            // Create new fbill — copy all financials, no stock effect, no expiry.
            // converted_from_id links the copy back to its source (the only other
            // reader, quotation.rs, looks up quotation ids, never final/fbill ones).
            let new_id: i64 = c.query_row(
                "INSERT INTO sales
                    (no, customer_id, date, status, subtotal, bill_discount, total,
                     paid_amount, payment_modes_json, user_id, created_by, converted_from_id)
                 VALUES (?1,?2,?3,'fbill',?4,?5,?6,?7,?8,?9,?10,?11)
                 RETURNING id",
                params![
                    no,
                    customer_id,
                    date,
                    subtotal,
                    bill_discount,
                    total,
                    paid_amount,
                    payment_json,
                    user_id,
                    user_id,
                    source_id
                ],
                |r| r.get(0),
            )?;

            // Copy recorded unit codes unchanged; an FBill never moves stock.
            super::snapshot::copy_lines(c, source_id, new_id, user_id)?;

            // Copy payment splits from source
            c.execute(
                "INSERT INTO sale_payments (sale_id, mode, amount_paise, created_at)
                 SELECT ?1, sp.mode, sp.amount_paise, sp.created_at
                 FROM sale_payments sp WHERE sp.sale_id = ?2",
                params![new_id, source_id],
            )?;

            Ok(new_id)
        })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_convert_to_fbill(
    state: tauri::State<'_, AppState>,
    source_id: i64,
    request_id: String,
) -> AppResult<i64> {
    ipc_auth::authorize_err("cmd_convert_to_fbill", state.inner())?;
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
    convert_to_fbill_scoped(
        db,
        user.id,
        source_id,
        user.role != "owner",
        Some(&request_id),
    )
    .map_err(AppError::from)
}
