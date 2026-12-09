//! Final bill create + sale reads + create dispatcher.
use super::fbill::create_fbill;
use super::helpers::*;
use super::quotation::create_quotation;
use crate::commands::auth::AppState;
use crate::commands::day_close::ensure_posting_day_open;
use crate::commands::{customers, sequences};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::security::ipc_auth;
use crate::session::require_auth;
use rusqlite::params;
use rusqlite::OptionalExtension;

/// Create a final bill: validates credit rules, writes sale+items+stock_movements
/// atomically. If anything fails the whole transaction rolls back.
pub fn create_final_bill(db: &Db, user_id: i64, sale: NewSale) -> Result<i64, SaleError> {
    db.with_conn_immediate(|c| post_final_bill(c, user_id, sale, None))
}

/// Post on the caller's write transaction. Only unedited parked carts pass a
/// source ID for historical unit-code validation.
pub(super) fn post_final_bill(
    c: &rusqlite::Connection,
    user_id: i64,
    sale: NewSale,
    parked_source: Option<i64>,
) -> Result<i64, SaleError> {
    if sale.kind != "final" {
        return Err(SaleError::InvalidKind(sale.kind));
    }
    if sale.lines.is_empty() {
        return Err(SaleError::EmptyCart);
    }
    for (i, l) in sale.lines.iter().enumerate() {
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
    if sale.bill_discount < 0 {
        return Err(SaleError::Other(anyhow::anyhow!(
            "bill_discount cannot be negative"
        )));
    }
    let total = cart_total(&sale.lines, sale.bill_discount);
    let customer = match sale.customer_id {
        Some(id) => Some(
            customers::get_by_id(c, id)
                .map_err(|e| SaleError::Other(anyhow::anyhow!("{e}")))?
                .ok_or_else(|| SaleError::Other(anyhow::anyhow!("customer {} not found", id)))?,
        ),
        None => None,
    };
    if let Some(ref c) = customer {
        if c.is_flagged && !sale.acknowledge_flag {
            return Err(SaleError::MustAcknowledgeFlag);
        }
    }
    validate_paid(sale.paid_amount, total, customer.as_ref())?;
    let paid_sum = modes_sum(&sale.payment_modes);
    if paid_sum != sale.paid_amount {
        return Err(SaleError::ModesSumMismatch {
            got: paid_sum,
            want: sale.paid_amount,
        });
    }
    if let Err(bad) = validate_payment_modes(&sale.payment_modes) {
        return Err(SaleError::Other(anyhow::anyhow!(
            "payment split {}: amount must be > 0",
            bad
        )));
    }
    let payment_json = serde_json::to_string(&sale.payment_modes).unwrap_or_else(|_| "[]".into());
    let date = sale.date.unwrap_or_else(today);

    ensure_posting_day_open(c, &date).map_err(SaleError::PostingDay)?;
    validate_sale_units(
        c,
        parked_source.map_or(SaleUnitLines::New(&sale.lines), SaleUnitLines::Finalizing),
    )?;
    // M3: mint sequence inside the transaction so a rollback doesn't waste a number.
    let no = sequences::mint_next_sale_no_with_conn(c, sequences::Kind::SaleInv)
        .map_err(SaleError::Other)?;
    let default_location: i64 = c.query_row(
        "SELECT id FROM locations WHERE is_active = 1 ORDER BY id LIMIT 1",
        [],
        |r| r.get(0),
    )?;
    let id: i64 = c.query_row(
        "INSERT INTO sales
            (no,customer_id,date,status,subtotal,bill_discount,total,
             paid_amount,payment_modes_json,user_id)
         VALUES (?1,?2,?3,'final',?4,?5,?6,?7,?8,?9)
         RETURNING id",
        params![
            no,
            sale.customer_id,
            date,
            cart_subtotal(&sale.lines),
            sale.bill_discount,
            total,
            sale.paid_amount,
            payment_json,
            user_id,
        ],
        |r| r.get(0),
    )?;
    for (i, l) in sale.lines.iter().enumerate() {
        c.execute(
            "INSERT INTO sale_items
                (sale_id,kind,item_id,formula_id,display_name,qty,price,unit_type,line_discount,shade_note,line_order)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                id,
                l.kind,
                l.item_id,
                l.formula_id,
                l.display_name,
                l.qty,
                l.price,
                l.unit_type,
                l.line_discount,
                l.shade_note,
                i as i64
            ],
        )?;
        deduct_stock_for_line(c, StockLineRef::from(l), default_location, id, user_id)?;
    }
    let now_epoch = chrono::Utc::now().timestamp_millis();
    for pm in &sale.payment_modes {
        c.execute(
            "INSERT INTO sale_payments (sale_id, mode, amount_paise, created_at, created_by) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, pm.mode, pm.amount, now_epoch, user_id],
        )?;
    }
    Ok(id)
}

// -----------------------------------------------------------------------------
// Reads.
// -----------------------------------------------------------------------------

pub fn get(db: &Db, id: i64) -> anyhow::Result<Option<Sale>> {
    get_scoped(db, id, None)
}

fn get_scoped(db: &Db, id: i64, allowed_day: Option<&str>) -> anyhow::Result<Option<Sale>> {
    db.with_conn(|c| {
        let sale = c
            .query_row(
                &format!(
                    "{} WHERE s.id = ?1 AND (?2 IS NULL OR s.date = ?2)",
                    sale_header_select()
                ),
                params![id, allowed_day],
                row_to_sale_header,
            )
            .optional()?;
        let sale = match sale {
            Some(s) => s,
            None => return Ok(None),
        };
        let items = load_items(c, sale.id)?;
        // Conversion links both ways, plus who rang it up (cashiers can't call list_users).
        let (converted_from_no, converted_to_id, converted_to_no, created_by_name): (
            Option<String>,
            Option<i64>,
            Option<String>,
            Option<String>,
        ) = c.query_row(
            "SELECT (SELECT no FROM sales WHERE id = s.converted_from_id
                         AND (?2 IS NULL OR date = ?2)), t.id, t.no,
                    (SELECT name FROM users WHERE id = s.user_id)
             FROM sales s
             LEFT JOIN sales t ON t.id = (SELECT MIN(id) FROM sales WHERE converted_from_id = s.id
                                              AND (?2 IS NULL OR date = ?2))
             WHERE s.id = ?1",
            params![sale.id, allowed_day],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        let converted_from_id = sale
            .converted_from_id
            .filter(|_| allowed_day.is_none() || converted_from_no.is_some());
        Ok(Some(Sale {
            items,
            converted_from_id,
            converted_from_no,
            converted_to_id,
            converted_to_no,
            created_by_name,
            ..sale
        }))
    })
}

/// Look up a sale by its human-readable number (`INV/...`, `QTN/...`).
/// Returns `None` when no row matches; same shape as `get`.
pub fn get_by_no(db: &Db, no: &str) -> anyhow::Result<Option<Sale>> {
    get_by_no_scoped(db, no, None)
}

fn get_by_no_scoped(db: &Db, no: &str, allowed_day: Option<&str>) -> anyhow::Result<Option<Sale>> {
    db.with_conn(|c| {
        let sale = c
            .query_row(
                &format!(
                    "{} WHERE s.no = ?1 AND (?2 IS NULL OR s.date = ?2)",
                    sale_header_select()
                ),
                params![no, allowed_day],
                row_to_sale_header,
            )
            .optional()?;
        let mut sale = match sale {
            Some(s) => s,
            None => return Ok(None),
        };
        if let (Some(source), Some(day)) = (sale.converted_from_id, allowed_day) {
            let visible: bool = c.query_row(
                "SELECT EXISTS(SELECT 1 FROM sales WHERE id = ?1 AND date = ?2)",
                params![source, day],
                |r| r.get(0),
            )?;
            if !visible {
                sale.converted_from_id = None;
            }
        }
        let items = load_items(c, sale.id)?;
        Ok(Some(Sale { items, ..sale }))
    })
}

// -----------------------------------------------------------------------------
// Tauri command surface.
// -----------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_create_sale(state: tauri::State<'_, AppState>, sale: NewSale) -> AppResult<i64> {
    ipc_auth::authorize_err("cmd_create_sale", state.inner())?;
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
    let user_id = user.id;
    match sale.kind.as_str() {
        "quotation" => create_quotation(db, user_id, sale).map_err(AppError::from),
        "final" => create_final_bill(db, user_id, sale).map_err(AppError::from),
        "fbill" => create_fbill(db, user_id, sale).map_err(AppError::from),
        k => Err(AppError::Validation(format!(
            "invalid kind: {} (expected 'quotation', 'final', 'fbill', or 'held')",
            k
        ))),
    }
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_get_sale(state: tauri::State<'_, AppState>, id: i64) -> AppResult<Option<Sale>> {
    let user = require_auth("cmd_get_sale", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let day = (!user.is_owner()).then(today);
    get_scoped(db, id, day.as_deref()).map_err(|_| AppError::Internal("could not load sale".into()))
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_get_sale_by_invoice_number(
    state: tauri::State<'_, AppState>,
    no: String,
) -> AppResult<Option<Sale>> {
    let user = require_auth("cmd_get_sale_by_invoice_number", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let day = (!user.is_owner()).then(today);
    get_by_no_scoped(db, &no, day.as_deref())
        .map_err(|_| AppError::Internal("could not load sale".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::sales::fbill::convert_to_fbill;

    #[test]
    fn get_links_conversions_both_ways_and_names_the_cashier() {
        let db = Db::open_in_memory().unwrap();
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at) VALUES ('Ramesh', 'cashier', X'00', X'00', 6, 0, 0);
                 INSERT INTO sales (no, status, user_id, subtotal, total, paid_amount) VALUES ('QTN-1', 'quotation', 1, 500, 500, 0);
                 INSERT INTO sales (no, status, user_id, subtotal, total, paid_amount, converted_from_id) VALUES ('INV-1', 'final', 1, 500, 500, 500, 1);",
            )
            .unwrap();
        });
        let fbill_id = convert_to_fbill(&db, 1, 2).unwrap();

        let quotation = get(&db, 1).unwrap().unwrap();
        assert_eq!(
            (
                quotation.converted_to_id,
                quotation.converted_to_no.as_deref()
            ),
            (Some(2), Some("INV-1"))
        );
        let bill = get(&db, 2).unwrap().unwrap();
        assert_eq!(bill.converted_from_no.as_deref(), Some("QTN-1"));
        assert_eq!(bill.converted_to_id, Some(fbill_id));
        assert_eq!(bill.created_by_name.as_deref(), Some("Ramesh"));
        let fbill = get(&db, fbill_id).unwrap().unwrap();
        assert_eq!(
            (
                fbill.converted_from_id,
                fbill.converted_from_no.as_deref(),
                fbill.converted_to_id
            ),
            (Some(2), Some("INV-1"), None)
        );
    }
}
