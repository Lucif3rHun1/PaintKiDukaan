//! Per-variation purchase packaging in the unified units registry.
use crate::commands::auth::AppState;
use crate::commands::item_groups::{read, write};
use crate::error::{AppError, AppResult};
use crate::session::require_auth;
use crate::units::pricing::measure_milli;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tauri::State;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ItemPurchasePackaging {
    pub id: i64,
    pub item_id: i64,
    pub purchase_unit_id: i64,
    pub qty_per_purchase_unit: f64,
    pub basis_qty_per_package: f64,
    pub purchase_unit_label: Option<String>,
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_item_packaging(
    state: State<'_, AppState>,
    item_id: i64,
) -> AppResult<Vec<ItemPurchasePackaging>> {
    require_auth("get_item_packaging", state.inner())?;
    read(&state, |c| {
        let mut s = c.prepare(
            "SELECT p.id,p.item_id,p.purchase_unit_id,p.basis_qty_per_package,u.label
             FROM item_purchase_packaging p JOIN units u ON u.id=p.purchase_unit_id
             WHERE p.item_id=?1 ORDER BY u.label,p.id",
        )?;
        let rows = s.query_map([item_id], |r| {
            Ok(ItemPurchasePackaging {
                id: r.get(0)?,
                item_id: r.get(1)?,
                purchase_unit_id: r.get(2)?,
                qty_per_purchase_unit: r.get(3)?,
                basis_qty_per_package: r.get(3)?,
                purchase_unit_label: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    })
}

fn store_packaging(c: &Connection, item_id: i64, purchase_unit_id: i64, qty: f64) -> AppResult<()> {
    let (precision, active): (i64, bool) = c
        .query_row(
            "SELECT u.quantity_precision,i.is_active AND g.is_active FROM items i
         JOIN item_groups g ON g.id=i.group_id JOIN units u ON u.id=g.stock_unit_id WHERE i.id=?1",
            [item_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| AppError::NotFound("Variation not found".into()))?;
    if !active {
        return Err(AppError::Conflict(
            "Archived variations cannot change packaging".into(),
        ));
    }
    let normalized = measure_milli(qty)? as f64 / 1000.0;
    if qty != normalized || (precision == 0 && qty.fract() != 0.0) {
        return Err(AppError::Validation(
            "Package quantity exceeds stock unit precision".into(),
        ));
    }
    let packaging: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM units WHERE id=?1 AND is_active AND is_purchase_packaging)",
        [purchase_unit_id],
        |r| r.get(0),
    )?;
    if !packaging {
        return Err(AppError::Validation(
            "An active purchase packaging unit is required".into(),
        ));
    }
    c.execute(
        "INSERT INTO item_purchase_packaging (item_id,purchase_unit_id,basis_qty_per_package,created_at,updated_at)
         VALUES (?1,?2,?3,unixepoch()*1000,unixepoch()*1000)
         ON CONFLICT(item_id,purchase_unit_id) DO UPDATE SET
           basis_qty_per_package=excluded.basis_qty_per_package,updated_at=excluded.updated_at",
        params![item_id,purchase_unit_id,qty],
    )?;
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn set_item_packaging(
    state: State<'_, AppState>,
    item_id: i64,
    purchase_unit_id: i64,
    qty: f64,
) -> AppResult<()> {
    require_auth("set_item_packaging", state.inner())?;
    write(&state, |c| {
        store_packaging(c, item_id, purchase_unit_id, qty)
    })
}
