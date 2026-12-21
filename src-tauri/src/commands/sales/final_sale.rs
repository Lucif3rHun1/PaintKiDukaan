//! Final bill create + sale reads + create dispatcher.
use super::helpers::*;
use super::snapshot::*;
use crate::commands::auth::AppState;
use crate::commands::day_close::ensure_posting_day_open;
use crate::commands::sequences;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::session::require_auth;
use rusqlite::params;
use rusqlite::OptionalExtension;

/// Create a final bill: validates credit rules, writes sale+items+stock_movements
/// atomically. If anything fails the whole transaction rolls back.
pub fn create_final_bill(db: &Db, user_id: i64, sale: NewSale) -> Result<i64, SaleError> {
    create_bill(db, user_id, &sale, "final", None)
}

pub(super) fn create_bill(
    db: &Db,
    user_id: i64,
    sale: &NewSale,
    kind: &str,
    request_id: Option<&str>,
) -> Result<i64, SaleError> {
    let command = if kind == "held" {
        "cmd_park_sale"
    } else {
        "cmd_create_sale"
    };
    db.with_conn_immediate(|c| {
        let owner = actor_is_owner(c, user_id)?;
        run_sale_write(c, request_id, user_id, command, sale, || {
            if sale.kind != kind {
                return Err(SaleError::InvalidKind(sale.kind.clone()));
            }
            let sequence = match kind {
                "final" => return post_final_bill(c, user_id, sale, None, owner),
                "quotation" => sequences::Kind::SaleQtn,
                "fbill" => sequences::Kind::SaleFbk,
                "held" => sequences::Kind::SaleHld,
                _ => return Err(SaleError::InvalidKind(sale.kind.clone())),
            };
            post_provisional(c, user_id, sale, owner, sequence)
        })
    })
}

/// Post on the caller's write transaction. Converted bills copy their saved prices.
pub(super) fn post_final_bill(
    c: &rusqlite::Connection,
    user_id: i64,
    sale: &NewSale,
    source: Option<i64>,
    owner: bool,
) -> Result<i64, SaleError> {
    if sale.kind != "final" {
        return Err(SaleError::InvalidKind(sale.kind.clone()));
    }
    let date = sale.date.clone().unwrap_or_else(today);
    ensure_posting_day_open(c, &date).map_err(SaleError::PostingDay)?;
    let (lines, subtotal) = match source {
        Some(id) => (
            Vec::new(),
            c.query_row("SELECT subtotal FROM sales WHERE id=?1", [id], |r| r.get(0))?,
        ),
        None => prepare_lines(
            c,
            &sale.lines,
            sale.customer_id,
            owner,
            None,
            sale.bill_discount,
        )?,
    };
    posting_payment(c, sale, subtotal - sale.bill_discount, true)?;
    let link = source.map(|id| c.query_row(
        "SELECT status='quotation' OR EXISTS(SELECT 1 FROM sale_price_edits WHERE sale_id=?1) FROM sales WHERE id=?1",
        [id], |r| r.get::<_,bool>(0),
    ).map(|keep| keep.then_some(id))).transpose()?.flatten();
    let id = insert_header(c, user_id, sale, subtotal, link, sequences::Kind::SaleInv)?;
    if let Some(source) = source {
        copy_lines(c, source, id, user_id)?;
    } else {
        save_lines(c, id, user_id, &lines, false)?;
    }
    write_payments(c, id, user_id, &sale.payment_modes)?;
    move_stock_and_cost(c, id, user_id, owner)?;
    c.execute("UPDATE sales SET status='final' WHERE id=?1", [id])?;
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
pub fn cmd_create_sale(
    state: tauri::State<'_, AppState>,
    sale: NewSale,
    request_id: String,
) -> AppResult<i64> {
    let user = require_auth("cmd_create_sale", state.inner())?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    if sale.kind == "held" {
        return Err(SaleError::InvalidKind(sale.kind).into());
    }
    create_bill(db, user.id, &sale, &sale.kind, Some(&request_id)).map_err(AppError::from)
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
                 INSERT INTO sales (no, status, user_id, subtotal, total, paid_amount, converted_from_id) VALUES ('INV-1', 'held', 1, 500, 500, 500, 1);",
            )
            .unwrap();
            super::super::test_fixtures::seal_fixture(c,2).unwrap();
            c.execute("INSERT INTO sale_payments(sale_id,mode,amount_paise,created_at) VALUES(2,'cash',500,0)",[]).unwrap();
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
