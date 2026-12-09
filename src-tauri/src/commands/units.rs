use crate::commands::auth::AppState;
use crate::commands::item_groups::{changed, read, text, write};
use crate::error::{AppError, AppResult};
use crate::session::require_auth;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use tauri::State;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Unit {
    pub id: i64,
    pub code: String,
    pub label: String,
    pub dimension: String,
    pub dimension_class: String,
    pub base_code: Option<String>,
    pub factor_to_base: Option<f64>,
    pub quantity_precision: i64,
    pub is_sellable: bool,
    pub is_purchase_packaging: bool,
    pub is_preset: bool,
    pub is_active: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

const UNIT_SELECT: &str = "SELECT id,code,label,dimension_class,base_code,factor_to_base,
    quantity_precision,is_sellable,is_purchase_packaging,is_preset,is_active,created_at,updated_at FROM units";

fn row_unit(r: &Row<'_>) -> rusqlite::Result<Unit> {
    Ok(Unit {
        id: r.get(0)?,
        code: r.get(1)?,
        label: r.get(2)?,
        dimension: r.get(3)?,
        dimension_class: r.get(3)?,
        base_code: r.get(4)?,
        factor_to_base: r.get(5)?,
        quantity_precision: r.get(6)?,
        is_sellable: r.get(7)?,
        is_purchase_packaging: r.get(8)?,
        is_preset: r.get(9)?,
        is_active: r.get(10)?,
        created_at: r.get(11)?,
        updated_at: r.get(12)?,
    })
}

pub(super) fn get_unit(c: &Connection, id: i64) -> AppResult<Unit> {
    c.query_row(&format!("{UNIT_SELECT} WHERE id=?1"), [id], row_unit)
        .optional()?
        .ok_or_else(|| AppError::NotFound("Unit not found".into()))
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_units(state: State<'_, AppState>, include_inactive: bool) -> AppResult<Vec<Unit>> {
    require_auth("list_units", state.inner())?;
    read(&state, |c| {
        let mut s = c.prepare(&format!(
            "{UNIT_SELECT} WHERE (?1 OR is_active) ORDER BY code"
        ))?;
        let rows = s.query_map([include_inactive], row_unit)?;
        Ok(rows.collect::<Result<_, _>>()?)
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnitData {
    pub code: String,
    pub label: String,
    pub dimension_class: String,
    pub base_code: Option<String>,
    pub factor_to_base: Option<f64>,
    pub quantity_precision: i64,
    pub is_sellable: bool,
    #[serde(default)]
    pub is_purchase_packaging: bool,
    pub is_active: Option<bool>,
}

fn validate_unit(c: &Connection, d: &UnitData, require_active_base: bool) -> AppResult<()> {
    let canonical = match d.dimension_class.as_str() {
        "length" => "m",
        "area" => "sqft",
        "volume" => "L",
        "mass" => "kg",
        "count" => "pc",
        _ => return Err(AppError::Validation("Invalid unit dimension class".into())),
    };
    if !matches!(d.quantity_precision, 0 | 3) {
        return Err(AppError::Validation("Unit precision must be 0 or 3".into()));
    }
    if d.is_purchase_packaging {
        if d.dimension_class != "count"
            || d.base_code.is_some()
            || d.factor_to_base.is_some()
            || d.is_sellable
            || d.quantity_precision != 0
        {
            return Err(AppError::Validation(
                "Packaging must be an integer count with no base, factor or sell flag".into(),
            ));
        }
        return Ok(());
    }
    let valid_base: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM units WHERE code=?1 AND base_code=code
          AND dimension_class=?2 AND (is_active OR NOT ?3))",
        params![d.base_code, d.dimension_class, require_active_base],
        |r| r.get(0),
    )?;
    if d.base_code.as_deref() != Some(canonical)
        || !valid_base
        || !d.factor_to_base.is_some_and(|v| v.is_finite() && v > 0.0)
        || (d.code == canonical && d.factor_to_base != Some(1.0))
    {
        return Err(AppError::Validation(
            "Unit requires its dimension's base and a positive finite factor".into(),
        ));
    }
    Ok(())
}

fn unit_used(c: &Connection, u: &Unit) -> AppResult<bool> {
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM units WHERE base_code=?2 AND id<>?1)
             OR EXISTS(SELECT 1 FROM item_groups WHERE stock_unit_id=?1 OR sell_unit_id=?1)
             OR EXISTS(SELECT 1 FROM items WHERE dim_unit_id=?1)
             OR EXISTS(SELECT 1 FROM item_purchase_packaging WHERE purchase_unit_id=?1)
             OR EXISTS(SELECT 1 FROM item_group_templates WHERE stock_unit_id=?1 OR sell_unit_id=?1)
             OR EXISTS(SELECT 1 FROM unit_presets WHERE dim_unit_id=?1)
             OR EXISTS(SELECT 1 FROM vendor_inward_prefs WHERE dim_unit_id=?1)
             OR EXISTS(SELECT 1 FROM stock_movements WHERE basis_unit_id=?1)
             OR EXISTS(SELECT 1 FROM purchase_items WHERE entered_unit_id=?1 OR basis_unit_id=?1)
             OR EXISTS(SELECT 1 FROM sale_items WHERE entered_unit_id=?1 OR basis_unit_id=?1)
             OR EXISTS(SELECT 1 FROM sale_return_lines WHERE entered_unit_id=?1 OR basis_unit_id=?1)",
        params![u.id, u.code],
        |r| r.get(0),
    )?)
}

fn store_unit(c: &Connection, id: Option<i64>, mut d: UnitData, actor: i64) -> AppResult<Unit> {
    d.code = text(&d.code, "Unit code")?.into();
    d.label = text(&d.label, "Unit label")?.into();
    let current = id.map(|id| get_unit(c, id)).transpose()?;
    let active = d
        .is_active
        .unwrap_or_else(|| current.as_ref().is_none_or(|u| u.is_active));
    let shape_changed = current.as_ref().is_some_and(|u| {
        d.code != u.code
            || d.dimension_class != u.dimension_class
            || d.base_code != u.base_code
            || d.factor_to_base != u.factor_to_base
            || d.quantity_precision != u.quantity_precision
            || d.is_sellable != u.is_sellable
            || d.is_purchase_packaging != u.is_purchase_packaging
    });
    if let Some(u) = &current {
        if (u.is_preset && (shape_changed || d.label != u.label))
            || (shape_changed && unit_used(c, u)?)
        {
            return Err(AppError::Conflict(
                "Preset or referenced unit cannot change its definition".into(),
            ));
        }
    }
    validate_unit(c, &d, current.is_none() || shape_changed)?;
    let id = c.query_row(
        "INSERT INTO units (id,code,label,dimension_class,base_code,factor_to_base,
            quantity_precision,is_sellable,is_purchase_packaging,is_active,created_at,updated_at,created_by,updated_by)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,unixepoch()*1000,unixepoch()*1000,?11,?11)
         ON CONFLICT(id) DO UPDATE SET code=excluded.code,label=excluded.label,dimension_class=excluded.dimension_class,
            base_code=excluded.base_code,factor_to_base=excluded.factor_to_base,quantity_precision=excluded.quantity_precision,
            is_sellable=excluded.is_sellable,is_purchase_packaging=excluded.is_purchase_packaging,is_active=excluded.is_active,
            updated_at=excluded.updated_at,updated_by=excluded.updated_by
         RETURNING id",
        params![id,d.code,d.label,d.dimension_class,d.base_code,d.factor_to_base,d.quantity_precision,
            d.is_sellable,d.is_purchase_packaging,active,actor],
        |r| r.get(0),
    )?;
    get_unit(c, id)
}

#[tauri::command(rename_all = "snake_case")]
pub fn create_unit(state: State<'_, AppState>, data: UnitData) -> AppResult<Unit> {
    let user = require_auth("create_unit", state.inner())?;
    write(&state, |c| store_unit(c, None, data, user.id))
}

#[tauri::command(rename_all = "snake_case")]
pub fn update_unit(state: State<'_, AppState>, id: i64, data: UnitData) -> AppResult<Unit> {
    let user = require_auth("update_unit", state.inner())?;
    write(&state, |c| store_unit(c, Some(id), data, user.id))
}

#[tauri::command(rename_all = "snake_case")]
pub fn deactivate_unit(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let user = require_auth("deactivate_unit", state.inner())?;
    write(&state, |c| {
        changed(c.execute(
            "UPDATE units SET is_active=0,updated_at=unixepoch()*1000,updated_by=?2 WHERE id=?1",
            params![id, user.id],
        )?, "Unit")
    })
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct UnitPresetData {
    pub kind: String,
    pub code: String,
    pub label: String,
    pub dim_length: Option<f64>,
    pub dim_width: Option<f64>,
    pub dim_unit_id: Option<i64>,
    pub value: Option<f64>,
    #[serde(default)]
    pub sort_order: i64,
    pub is_active: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct UnitPreset {
    id: i64,
    #[serde(flatten)]
    data: UnitPresetData,
}

pub(super) fn is_preset_kind(kind: &str) -> bool {
    matches!(kind, "sheet_size" | "thickness" | "paint_pack" | "carton")
}

fn list_presets(c: &Connection, include_inactive: bool) -> AppResult<Vec<UnitPreset>> {
    let mut s = c.prepare(
        "SELECT id,kind,code,label,dim_length,dim_width,dim_unit_id,value,sort_order,is_active
         FROM unit_presets WHERE (?1 OR is_active) ORDER BY kind,sort_order,id",
    )?;
    let rows = s.query_map([include_inactive], |r| {
        Ok(UnitPreset {
            id: r.get(0)?,
            data: UnitPresetData {
                kind: r.get(1)?,
                code: r.get(2)?,
                label: r.get(3)?,
                dim_length: r.get(4)?,
                dim_width: r.get(5)?,
                dim_unit_id: r.get(6)?,
                value: r.get(7)?,
                sort_order: r.get(8)?,
                is_active: Some(r.get(9)?),
            },
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn store_preset(c: &Connection, id: Option<i64>, d: UnitPresetData, actor: i64) -> AppResult<i64> {
    let code = text(&d.code, "Preset code")?;
    let label = text(&d.label, "Preset label")?;
    let unit = get_unit(
        c,
        d.dim_unit_id
            .ok_or_else(|| AppError::Validation("Preset unit is required".into()))?,
    )?;
    let positive = |n: Option<f64>| n.is_some_and(|n| n.is_finite() && n > 0.0);
    let no_dims = d.dim_length.is_none() && d.dim_width.is_none();
    let valid = match d.kind.as_str() {
        "sheet_size" => {
            unit.dimension_class == "length"
                && positive(d.dim_length)
                && positive(d.dim_width)
                && d.value.is_none()
        }
        "thickness" | "paint_pack" => {
            unit.dimension_class
                == if d.kind == "thickness" {
                    "length"
                } else {
                    "volume"
                }
                && no_dims
                && positive(d.value)
        }
        "carton" => unit.is_purchase_packaging && no_dims && d.value.is_none(),
        _ => false,
    };
    if !valid || !unit.is_active {
        return Err(AppError::Validation(
            "Preset unit or values do not match its kind".into(),
        ));
    }
    let active = match id {
        Some(id) => c
            .query_row(
                "SELECT is_active FROM unit_presets WHERE id=?1",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound("Unit preset not found".into()))?,
        None => true,
    };
    Ok(c.query_row(
        "INSERT INTO unit_presets (id,kind,code,label,dim_length,dim_width,dim_unit_id,value,sort_order,
            is_active,created_at,updated_at,created_by,updated_by)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,unixepoch()*1000,unixepoch()*1000,?11,?11)
         ON CONFLICT(id) DO UPDATE SET kind=excluded.kind,code=excluded.code,label=excluded.label,
            dim_length=excluded.dim_length,dim_width=excluded.dim_width,dim_unit_id=excluded.dim_unit_id,
            value=excluded.value,sort_order=excluded.sort_order,is_active=excluded.is_active,
            updated_at=excluded.updated_at,updated_by=excluded.updated_by RETURNING id",
        params![id,d.kind,code,label,d.dim_length,d.dim_width,unit.id,d.value,d.sort_order,
            d.is_active.unwrap_or(active),actor],
        |r| r.get(0),
    )?)
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_unit_presets(
    state: State<'_, AppState>,
    include_inactive: bool,
) -> AppResult<Vec<UnitPreset>> {
    require_auth("list_unit_presets", state.inner())?;
    read(&state, |c| list_presets(c, include_inactive))
}

#[tauri::command(rename_all = "snake_case")]
pub fn create_unit_preset(state: State<'_, AppState>, data: UnitPresetData) -> AppResult<i64> {
    let user = require_auth("create_unit_preset", state.inner())?;
    write(&state, |c| store_preset(c, None, data, user.id))
}

#[tauri::command(rename_all = "snake_case")]
pub fn update_unit_preset(
    state: State<'_, AppState>,
    id: i64,
    data: UnitPresetData,
) -> AppResult<i64> {
    let user = require_auth("update_unit_preset", state.inner())?;
    write(&state, |c| store_preset(c, Some(id), data, user.id))
}

#[tauri::command(rename_all = "snake_case")]
pub fn delete_unit_preset(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    require_auth("delete_unit_preset", state.inner())?;
    write(&state, |c| {
        changed(
            c.execute("DELETE FROM unit_presets WHERE id=?1", [id])?,
            "Unit preset",
        )
    })
}
