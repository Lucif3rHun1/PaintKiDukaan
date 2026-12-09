//! Quotation create + convert-to-final.
use super::helpers::*;
use crate::commands::auth::AppState;
use crate::commands::sequences;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::security::ipc_auth;
use rusqlite::params;
use rusqlite::OptionalExtension;

/// Create a quotation (no stock movements, no paid validation).
pub fn create_quotation(db: &Db, user_id: i64, sale: NewSale) -> Result<i64, SaleError> {
    super::snapshot::create_provisional(db, user_id, sale, "quotation", sequences::Kind::SaleQtn)
}

/// Convert a quotation to a final bill. Creates new INV-no, inserts stock
/// movements, links back via converted_from_id.
pub fn convert_quotation(db: &Db, user_id: i64, req: ConvertQuotation) -> Result<i64, SaleError> {
    convert_quotation_scoped(db, user_id, req, false)
}

fn convert_quotation_scoped(
    db: &Db,
    user_id: i64,
    req: ConvertQuotation,
    today_only: bool,
) -> Result<i64, SaleError> {
    db.with_conn_immediate(|c| {
        let date = today();
        let source = req.quotation_id;
        let (customer_id,bill_discount,status): (Option<i64>,i64,String) = c.query_row(
            "SELECT customer_id,bill_discount,status FROM sales WHERE id=?1 AND (?2 IS NULL OR date=?2)",
            params![source,today_only.then_some(date.as_str())], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
        ).optional()?.ok_or(SaleError::QuotationNotFound(source))?;
        if status != "quotation" { return Err(SaleError::NotAQuotation(source,status)); }
        let existing: Option<(i64,String)> = c.query_row(
            "SELECT id,date FROM sales WHERE converted_from_id=?1 AND status='final' LIMIT 1", [source],
            |r|Ok((r.get(0)?,r.get(1)?)),
        ).optional()?;
        if let Some((sale_id,existing_day)) = existing {
            if today_only && existing_day!=date { return Err(SaleError::QuotationNotFound(source)); }
            return Err(SaleError::AlreadyConverted { quotation_id:source,sale_id });
        }
        super::final_sale::post_final_bill(c,user_id,NewSale {
            customer_id,kind:"final".into(),date:Some(date),bill_discount,paid_amount:req.paid_amount,
            payment_modes:req.payment_modes,validity_days:None,acknowledge_flag:req.acknowledge_flag,lines:Vec::new(),
        },Some(source))
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_convert_quotation(
    state: tauri::State<'_, AppState>,
    req: ConvertQuotation,
) -> AppResult<i64> {
    ipc_auth::authorize_err("cmd_convert_quotation", state.inner())?;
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
    convert_quotation_scoped(db, user.id, req, user.role != "owner").map_err(AppError::from)
}
