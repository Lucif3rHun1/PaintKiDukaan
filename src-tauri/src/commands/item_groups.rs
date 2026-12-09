//! Catalogue writes, structure validation, and the sole price-cache writer.
use super::_util::nullable;
use super::auth::AppState;
use super::items::{fetch_item_stripped, read_items, Item};
use super::units::{get_unit, is_preset_kind, Unit};
use crate::error::{AppError, AppResult};
use crate::session::{require_auth, Role, User};
use crate::units::pricing::{
    measure_from_dims, measure_milli, resolve_optional_cost_rate, resolve_optional_rate,
    PriceBasis, ResolvedRate,
};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use tauri::State;

fn safe_db_error(error: AppError) -> AppError {
    match error {
        AppError::Db(rusqlite::Error::SqliteFailure(e, _))
            if e.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            AppError::Conflict(
                "Catalogue entry conflicts with an existing record or reference".into(),
            )
        }
        AppError::Db(_) => AppError::Internal("Catalogue database operation failed".into()),
        other => other,
    }
}

pub(super) fn read<T>(
    state: &AppState,
    f: impl FnOnce(&Connection) -> AppResult<T>,
) -> AppResult<T> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("Database lock poisoned".into()))?;
    guard
        .as_ref()
        .ok_or(AppError::NotUnlocked)?
        .with_raw(f)
        .map_err(safe_db_error)
}

pub(super) fn write<T>(
    state: &AppState,
    f: impl FnOnce(&Connection) -> AppResult<T>,
) -> AppResult<T> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("Database lock poisoned".into()))?;
    guard
        .as_ref()
        .ok_or(AppError::NotUnlocked)?
        .with_tx(f)
        .map_err(safe_db_error)
}

pub(super) fn changed(n: usize, what: &str) -> AppResult<()> {
    if n == 0 {
        return Err(AppError::NotFound(format!("{what} not found")));
    }
    Ok(())
}

pub(super) fn text<'a>(s: &'a str, what: &str) -> AppResult<&'a str> {
    let s = s.trim();
    if s.is_empty() || s.contains('\0') {
        return Err(AppError::Validation(format!("{what} is required")));
    }
    Ok(s)
}

pub(super) fn price_fields(user: &User, present: bool) -> AppResult<()> {
    if present && !user.is_owner() {
        return Err(AppError::Forbidden(
            "Only owners may set catalogue prices or costs".into(),
        ));
    }
    Ok(())
}

type Extra = BTreeMap<String, serde_json::Value>;

fn check_extra(user: &User, extra: &Extra) -> AppResult<()> {
    price_fields(
        user,
        extra
            .keys()
            .any(|key| key.contains("price") || key.contains("cost") || key.contains("rate")),
    )?;
    if !extra.is_empty() {
        return Err(AppError::Validation("Unexpected catalogue field".into()));
    }
    Ok(())
}

pub(super) fn parse_basis(s: &str) -> AppResult<PriceBasis> {
    match s {
        "per_unit" => Ok(PriceBasis::PerUnit),
        "sqft" => Ok(PriceBasis::Sqft),
        "metre" => Ok(PriceBasis::Metre),
        "kg" => Ok(PriceBasis::Kg),
        _ => Err(AppError::Validation("Unknown price basis".into())),
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ItemGroup {
    pub id: i64,
    pub name: String,
    pub brand_id: Option<i64>,
    pub category_id: Option<i64>,
    pub stock_unit_id: i64,
    pub sell_unit_id: i64,
    pub price_basis: String,
    pub whole_units_only: bool,
    pub retail_rate_milli: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_rate_milli: Option<i64>,
    pub is_active: bool,
}

const GROUP_SELECT: &str = "SELECT id,name,brand_id,category_id,stock_unit_id,sell_unit_id,
    price_basis,whole_units_only,retail_rate_milli,cost_rate_milli,is_active FROM item_groups";

fn row_group(r: &Row<'_>) -> rusqlite::Result<ItemGroup> {
    Ok(ItemGroup {
        id: r.get(0)?,
        name: r.get(1)?,
        brand_id: r.get(2)?,
        category_id: r.get(3)?,
        stock_unit_id: r.get(4)?,
        sell_unit_id: r.get(5)?,
        price_basis: r.get(6)?,
        whole_units_only: r.get(7)?,
        retail_rate_milli: r.get(8)?,
        cost_rate_milli: r.get(9)?,
        is_active: r.get(10)?,
    })
}

pub(super) fn get_group(c: &Connection, id: i64) -> AppResult<ItemGroup> {
    c.query_row(&format!("{GROUP_SELECT} WHERE id=?1"), [id], row_group)
        .optional()?
        .ok_or_else(|| AppError::NotFound("Item group not found".into()))
}

#[derive(Debug, Default, Deserialize)]
pub struct GroupData {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub brand_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "nullable")]
    pub category_id: Option<Option<i64>>,
    pub stock_unit_id: Option<i64>,
    pub sell_unit_id: Option<i64>,
    pub price_basis: Option<String>,
    pub whole_units_only: Option<bool>,
    #[serde(default, deserialize_with = "nullable")]
    pub retail_rate_milli: Option<Option<i64>>,
    #[serde(default, deserialize_with = "nullable")]
    pub cost_rate_milli: Option<Option<i64>>,
    #[serde(flatten)]
    pub(super) extra: Extra,
}

fn valid_group_units(
    basis: PriceBasis,
    stock: &Unit,
    sell: &Unit,
    active_required: bool,
) -> AppResult<()> {
    let valid = match basis {
        PriceBasis::PerUnit => stock.id == sell.id,
        PriceBasis::Sqft => {
            stock.code == "sqft" && (sell.dimension_class == "area" || sell.code == "pc")
        }
        PriceBasis::Metre => stock.code == "m" && sell.dimension_class == "length",
        PriceBasis::Kg => stock.code == "kg" && sell.dimension_class == "mass",
    };
    if !valid
        || stock.is_purchase_packaging
        || !sell.is_sellable
        || (active_required && (!stock.is_active || !sell.is_active))
    {
        return Err(AppError::Validation(
            "Stock and sell units do not match the price basis".into(),
        ));
    }
    if basis != PriceBasis::PerUnit && sell.code != "pc" {
        sell_measure(sell)?;
    }
    Ok(())
}

const HAS_HISTORY: &str = "(
    EXISTS(SELECT 1 FROM stock_movements m WHERE m.item_id=i.id) OR
    EXISTS(SELECT 1 FROM purchase_items p WHERE p.item_id=i.id) OR
    EXISTS(SELECT 1 FROM sale_items s WHERE s.item_id=i.id) OR
    EXISTS(SELECT 1 FROM sale_items s JOIN formulas f ON f.id=s.formula_id WHERE f.with_base AND f.base_item_id=i.id)
)";

fn frozen(c: &Connection, group: bool, id: i64) -> AppResult<bool> {
    let key = if group { "i.group_id" } else { "i.id" };
    Ok(c.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM items i WHERE {key}=?1 AND {HAS_HISTORY})"),
        [id],
        |r| r.get(0),
    )?)
}

fn require_unfrozen(c: &Connection, group: bool, id: i64) -> AppResult<()> {
    if frozen(c, group, id)? {
        return Err(AppError::Conflict(
            "Used catalogue structure is frozen; archive and recreate it".into(),
        ));
    }
    Ok(())
}

fn rate_valid(rate: Option<i64>) -> AppResult<()> {
    // At quantity 1 the resolver also validates the allowed milli-paise range.
    resolve_optional_rate(PriceBasis::PerUnit, rate, None, None, None)?;
    Ok(())
}

fn reference(
    c: &Connection,
    previous: Option<i64>,
    next: Option<i64>,
    table: &str,
) -> AppResult<()> {
    if let Some(id) = next.filter(|id| Some(*id) != previous) {
        let exists: bool = c.query_row(
            &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE id=?1 AND is_active)"),
            [id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(AppError::Validation(
                "Choose an active brand or category".into(),
            ));
        }
    }
    Ok(())
}

pub(super) fn store_group(
    c: &Connection,
    current: Option<ItemGroup>,
    data: GroupData,
    user: &User,
) -> AppResult<ItemGroup> {
    check_extra(user, &data.extra)?;
    price_fields(
        user,
        data.retail_rate_milli.is_some() || data.cost_rate_milli.is_some(),
    )?;
    let required = || {
        AppError::Validation(
            "Group name, stock unit, sell unit and price basis are required".into(),
        )
    };
    let old = current.as_ref();
    let name = text(
        data.name
            .as_deref()
            .or_else(|| old.map(|g| g.name.as_str()))
            .ok_or_else(required)?,
        "Group name",
    )?;
    let brand = data
        .brand_id
        .unwrap_or_else(|| old.and_then(|g| g.brand_id));
    let category = data
        .category_id
        .unwrap_or_else(|| old.and_then(|g| g.category_id));
    reference(c, old.and_then(|g| g.brand_id), brand, "brands")?;
    reference(c, old.and_then(|g| g.category_id), category, "categories")?;
    let stock = data
        .stock_unit_id
        .or_else(|| old.map(|g| g.stock_unit_id))
        .ok_or_else(required)?;
    let sell = data
        .sell_unit_id
        .or_else(|| old.map(|g| g.sell_unit_id))
        .ok_or_else(required)?;
    let basis = parse_basis(
        data.price_basis
            .as_deref()
            .or_else(|| old.map(|g| g.price_basis.as_str()))
            .ok_or_else(required)?,
    )?;
    let whole = data
        .whole_units_only
        .unwrap_or_else(|| old.is_some_and(|g| g.whole_units_only));
    let shape_changed = old.is_some_and(|g| {
        g.stock_unit_id != stock || g.sell_unit_id != sell || g.price_basis != basis.as_str()
    });
    if let Some(g) = old.filter(|_| shape_changed) {
        require_unfrozen(c, true, g.id)?;
        if g.stock_unit_id != stock && c.query_row(
            "SELECT EXISTS(SELECT 1 FROM item_purchase_packaging p JOIN items i ON i.id=p.item_id WHERE i.group_id=?1)",
            [g.id], |r| r.get::<_, bool>(0)
        )? {
            return Err(AppError::Conflict("Stock unit cannot change while package quantities use it".into()));
        }
    }
    let (stock_unit, sell_unit) = (get_unit(c, stock)?, get_unit(c, sell)?);
    valid_group_units(
        basis,
        &stock_unit,
        &sell_unit,
        old.is_none() || shape_changed,
    )?;
    let retail = data
        .retail_rate_milli
        .unwrap_or_else(|| old.and_then(|g| g.retail_rate_milli));
    let cost = data
        .cost_rate_milli
        .unwrap_or_else(|| old.and_then(|g| g.cost_rate_milli));
    rate_valid(retail)?;
    rate_valid(cost)?;
    let id: i64 = c.query_row(
        "INSERT INTO item_groups (id,name,brand_id,category_id,stock_unit_id,sell_unit_id,price_basis,whole_units_only,
            retail_rate_milli,cost_rate_milli,created_at,updated_at,created_by,updated_by)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,unixepoch()*1000,unixepoch()*1000,?11,?11)
         ON CONFLICT(id) DO UPDATE SET name=excluded.name,brand_id=excluded.brand_id,category_id=excluded.category_id,
            stock_unit_id=excluded.stock_unit_id,sell_unit_id=excluded.sell_unit_id,price_basis=excluded.price_basis,
            whole_units_only=excluded.whole_units_only,retail_rate_milli=excluded.retail_rate_milli,
            cost_rate_milli=excluded.cost_rate_milli,updated_at=excluded.updated_at,updated_by=excluded.updated_by RETURNING id",
        params![old.map(|g| g.id),name,brand,category,stock,sell,basis.as_str(),whole,retail,cost,user.id],
        |r| r.get(0),
    )?;
    if shape_changed {
        let mut s =
            c.prepare("SELECT id,dim_length,dim_width,dim_unit_id FROM items WHERE group_id=?1")?;
        let rows = s
            .query_map([id], |r| Ok((r.get::<_, i64>(0)?, row_dimensions(r, 1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        for (item, dims) in rows {
            let measure = measurement(c, basis, &sell_unit, dims)?;
            c.execute(
                "UPDATE items SET measure=?2,updated_at=unixepoch()*1000,updated_by=?3 WHERE id=?1",
                params![item, measure, user.id],
            )?;
        }
    }
    if data.retail_rate_milli.flatten().is_some() {
        reprice_quick(c, "group_id=?1", id, user.id)?;
    }
    if shape_changed || data.retail_rate_milli.is_some() || data.cost_rate_milli.is_some() {
        refresh_prices(c, "i.group_id=?1", id, user.id)?;
    }
    get_group(c, id)
}

#[derive(Debug, Deserialize, Serialize, Clone, Copy, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Dimensions {
    pub length: f64,
    pub width: f64,
    pub unit_id: i64,
}

fn row_dimensions(r: &Row<'_>, first: usize) -> rusqlite::Result<Option<Dimensions>> {
    let Some(length) = r.get(first)? else {
        return Ok(None);
    };
    Ok(Some(Dimensions {
        length,
        width: r.get(first + 1)?,
        unit_id: r.get(first + 2)?,
    }))
}

fn measurement(
    c: &Connection,
    basis: PriceBasis,
    sell: &Unit,
    dims: Option<Dimensions>,
) -> AppResult<Option<f64>> {
    if basis == PriceBasis::Sqft && sell.code == "pc" {
        let d = dims.ok_or_else(|| AppError::Validation("Sheet dimensions are required".into()))?;
        let unit = get_unit(c, d.unit_id)?;
        let factor = unit
            .factor_to_base
            .filter(|_| unit.is_active && unit.base_code.as_deref() == Some("m"))
            .ok_or_else(|| {
                AppError::Validation("Choose an active length unit for sheet dimensions".into())
            })?;
        return Ok(Some(measure_from_dims(d.length, d.width, factor, factor)?));
    }
    if dims.is_some() {
        return Err(AppError::Validation(
            "Sheet dimensions require a square-foot basis sold by piece".into(),
        ));
    }
    if basis == PriceBasis::PerUnit {
        return Ok(None);
    }
    Ok(Some(sell_measure(sell)?))
}

fn sell_measure(sell: &Unit) -> AppResult<f64> {
    let factor = sell
        .factor_to_base
        .ok_or_else(|| AppError::Validation("Sell unit requires a basis conversion".into()))?;
    let rounded = measure_milli(factor)? as f64 / 1000.0;
    if (rounded - factor).abs() > 1e-9 {
        return Err(AppError::Validation(
            "Sell unit conversion requires more than three decimals".into(),
        ));
    }
    Ok(rounded)
}

#[derive(Debug, Default, Deserialize)]
pub struct VariationData {
    pub variation_label: Option<String>,
    pub axis_values: Option<Vec<(i64, i64)>>,
    #[serde(default, deserialize_with = "nullable")]
    pub dimensions: Option<Option<Dimensions>>,
    #[serde(default, deserialize_with = "nullable")]
    pub retail_rate_override_milli: Option<Option<i64>>,
    #[serde(default, deserialize_with = "nullable")]
    pub cost_rate_override_milli: Option<Option<i64>>,
    #[serde(default, deserialize_with = "nullable")]
    pub promo_price_paise: Option<Option<i64>>,
    #[serde(default, deserialize_with = "nullable")]
    pub label_line1: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    pub label_line2: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    pub primary_location_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "nullable")]
    pub sub_location_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "nullable")]
    pub position: Option<Option<String>>,
    pub min_stock: Option<f64>,
    #[serde(default)]
    pub quick_create: bool,
    #[serde(flatten)]
    pub(super) extra: Extra,
}

impl VariationData {
    fn check(&self, user: &User, creating: bool) -> AppResult<()> {
        check_extra(user, &self.extra)?;
        let priced = self.retail_rate_override_milli.is_some()
            || self.cost_rate_override_milli.is_some()
            || self.promo_price_paise.is_some();
        price_fields(user, priced)?;
        if self.quick_create && (!creating || priced) {
            return Err(AppError::Validation(
                "Quick create must be new and omit price and cost fields".into(),
            ));
        }
        rate_valid(self.retail_rate_override_milli.flatten())?;
        rate_valid(self.cost_rate_override_milli.flatten())?;
        if self.promo_price_paise.flatten().is_some_and(|n| n < 0) {
            return Err(AppError::Validation(
                "Promo price must be non-negative".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
pub struct AxisValue {
    id: i64,
    value: String,
    position: i64,
    retail_rate_milli: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct Axis {
    id: i64,
    position: i64,
    name: String,
    values: Vec<AxisValue>,
}

fn axes(c: &Connection, group_id: i64) -> AppResult<Vec<Axis>> {
    let mut s = c.prepare(
        "SELECT a.id,a.position,a.name,v.id,v.value,v.position,v.retail_rate_milli
         FROM item_group_axes a LEFT JOIN item_group_axis_values v ON v.axis_id=a.id
         WHERE a.group_id=?1 ORDER BY a.position,v.position,v.id",
    )?;
    let mut rows = s.query([group_id])?;
    let mut out: Vec<Axis> = Vec::new();
    while let Some(r) = rows.next()? {
        let id = r.get(0)?;
        if out.last().is_none_or(|a| a.id != id) {
            out.push(Axis {
                id,
                position: r.get(1)?,
                name: r.get(2)?,
                values: Vec::new(),
            });
        }
        if let (Some(axis), Some(value_id)) = (out.last_mut(), r.get::<_, Option<i64>>(3)?) {
            axis.values.push(AxisValue {
                id: value_id,
                value: r.get(4)?,
                position: r.get(5)?,
                retail_rate_milli: r.get(6)?,
            });
        }
    }
    Ok(out)
}

fn combination(axes: &[Axis], supplied: &[(i64, i64)]) -> AppResult<Vec<(i64, i64)>> {
    let selected: BTreeMap<_, _> = supplied.iter().copied().collect();
    if selected.len() == supplied.len() && selected.len() == axes.len() {
        if let Some(ordered) = axes
            .iter()
            .map(|a| {
                let value = *selected.get(&a.id)?;
                a.values
                    .iter()
                    .any(|v| v.id == value)
                    .then_some((a.id, value))
            })
            .collect::<Option<Vec<_>>>()
        {
            return Ok(ordered);
        }
    }
    Err(AppError::Validation(
        "Select exactly one value belonging to each axis of this group".into(),
    ))
}

fn combination_json(pairs: &[(i64, i64)]) -> AppResult<String> {
    serde_json::to_string(pairs)
        .map_err(|_| AppError::Internal("Cannot encode the variation combination".into()))
}

fn location(c: &Connection, primary: Option<i64>, sub: Option<i64>) -> AppResult<()> {
    let ok: bool = c.query_row(
        "SELECT (?1 IS NULL OR EXISTS(SELECT 1 FROM locations WHERE id=?1 AND is_active))
           AND (?2 IS NULL OR EXISTS(SELECT 1 FROM sub_locations WHERE id=?2 AND location_id=?1 AND is_active))",
        params![primary,sub], |r| r.get(0),
    )?;
    if !ok {
        return Err(AppError::Validation(
            "Choose an active location and a matching sub-location".into(),
        ));
    }
    Ok(())
}

fn min_stock(value: f64) -> AppResult<()> {
    if !value.is_finite() || value < 0.0 {
        return Err(AppError::Validation(
            "Minimum stock must be finite and non-negative".into(),
        ));
    }
    Ok(())
}

struct GroupWriter<'a> {
    group: &'a ItemGroup,
    axes: Vec<Axis>,
    basis: PriceBasis,
    sell: Unit,
    brand_prefix: Option<String>,
}

impl<'a> GroupWriter<'a> {
    fn new(c: &Connection, group: &'a ItemGroup) -> AppResult<Self> {
        if !group.is_active {
            return Err(AppError::Conflict("Item group is archived".into()));
        }
        let brand_prefix = c
            .query_row(
                "SELECT prefix FROM brands WHERE id=?1",
                [group.brand_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        Ok(Self {
            group,
            axes: axes(c, group.id)?,
            basis: parse_basis(&group.price_basis)?,
            sell: get_unit(c, group.sell_unit_id)?,
            brand_prefix,
        })
    }

    fn insert(&self, c: &Connection, d: VariationData, user: &User) -> AppResult<i64> {
        d.check(user, true)?;
        let pairs = combination(&self.axes, d.axis_values.as_deref().unwrap_or_default())?;
        let default = pairs.is_empty();
        let label = if default {
            ""
        } else {
            text(
                d.variation_label.as_deref().unwrap_or_default(),
                "Variation label",
            )?
        };
        let dims = d.dimensions.flatten();
        let measure = measurement(c, self.basis, &self.sell, dims)?;
        let primary = d.primary_location_id.flatten();
        let sub = d.sub_location_id.flatten();
        if primary.is_some() || sub.is_some() {
            location(c, primary, sub)?;
        }
        let min = d.min_stock.unwrap_or_default();
        min_stock(min)?;
        let sku = super::items::mint_next_sku(c, &self.group.name, self.brand_prefix.as_deref())?;
        c.execute(
            "INSERT INTO items (group_id,sku_code,barcode,variation_label,combination_key,is_default_variation,is_unpriced,
               dim_length,dim_width,dim_unit_id,measure,retail_rate_override_milli,cost_rate_override_milli,
               retail_price_paise,cost_paise,promo_price_paise,label_line1,label_line2,primary_location_id,sub_location_id,
               position,min_stock,barcode_format,created_at,updated_at,created_by,updated_by)
             VALUES (?1,?2,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,0,0,?13,?14,?15,?16,?17,
               ?18,?19,'CODE128',unixepoch()*1000,unixepoch()*1000,?20,?20)",
            params![self.group.id,sku,label,combination_json(&pairs)?,default,d.quick_create,dims.map(|v| v.length),
                dims.map(|v| v.width),dims.map(|v| v.unit_id),measure,d.retail_rate_override_milli.flatten(),
                d.cost_rate_override_milli.flatten(),d.promo_price_paise.flatten(),d.label_line1.flatten(),
                d.label_line2.flatten(),primary,sub,d.position.flatten(),min,user.id],
        )?;
        let id = c.last_insert_rowid();
        store_membership(c, id, &pairs)?;
        Ok(id)
    }
}

fn store_membership(c: &Connection, id: i64, pairs: &[(i64, i64)]) -> AppResult<()> {
    let mut s = c.prepare_cached(
        "INSERT INTO item_variation_values (item_id,axis_id,axis_value_id) VALUES (?1,?2,?3)",
    )?;
    for (axis, value) in pairs {
        s.execute(params![id, axis, value])?;
    }
    Ok(())
}

pub(super) fn insert_variant(
    c: &Connection,
    group: &ItemGroup,
    data: VariationData,
    user: &User,
) -> AppResult<i64> {
    let id = GroupWriter::new(c, group)?.insert(c, data, user)?;
    refresh_prices(c, "i.id=?1", id, user.id)?;
    Ok(id)
}

// Only one axis may carry rates; at most one selected value has a rate.
pub(super) const AXIS_RATE: &str = "(SELECT max(v.retail_rate_milli) FROM item_variation_values iv
    JOIN item_group_axis_values v ON v.id=iv.axis_value_id WHERE iv.item_id=i.id)";

pub(super) struct RateInputs {
    pub basis: PriceBasis,
    pub measure: Option<f64>,
    pub pending: bool,
    pub group_retail: Option<i64>,
    pub axis_retail: Option<i64>,
    pub retail_override: Option<i64>,
    pub group_cost: Option<i64>,
    pub cost_override: Option<i64>,
}

impl RateInputs {
    pub fn resolve(&self) -> AppResult<(Option<ResolvedRate>, Option<ResolvedRate>)> {
        let retail = resolve_optional_rate(
            self.basis,
            if self.pending {
                None
            } else {
                self.group_retail
            },
            if self.pending { None } else { self.axis_retail },
            if self.pending {
                None
            } else {
                self.retail_override
            },
            self.measure,
        )?;
        let cost = resolve_optional_cost_rate(
            self.basis,
            if self.pending { None } else { self.group_cost },
            self.cost_override,
            self.measure,
        )?;
        Ok((retail, cost))
    }
}

pub(super) fn refresh_prices(
    c: &Connection,
    predicate: &str,
    key: impl rusqlite::ToSql,
    actor: i64,
) -> AppResult<()> {
    let mut s = c.prepare(&format!(
        "SELECT i.id,g.price_basis,i.measure,i.is_unpriced,g.retail_rate_milli,{AXIS_RATE},
           i.retail_rate_override_milli,g.cost_rate_milli,i.cost_rate_override_milli
         FROM items i JOIN item_groups g ON g.id=i.group_id WHERE {predicate}"
    ))?;
    let mut rows = s.query([key])?;
    let mut update = c.prepare_cached(
        "UPDATE items SET retail_price_paise=?2,cost_paise=?3,updated_at=unixepoch()*1000,updated_by=?4 WHERE id=?1",
    )?;
    // Gather before writing: SQLite does not guarantee a cursor's results after mutating its source.
    let mut prices = Vec::new();
    while let Some(r) = rows.next()? {
        let (retail, cost) = RateInputs {
            basis: parse_basis(&r.get::<_, String>(1)?)?,
            measure: r.get(2)?,
            pending: r.get(3)?,
            group_retail: r.get(4)?,
            axis_retail: r.get(5)?,
            retail_override: r.get(6)?,
            group_cost: r.get(7)?,
            cost_override: r.get(8)?,
        }
        .resolve()?;
        prices.push((
            r.get::<_, i64>(0)?,
            retail.map_or(0, |v| v.effective_paise),
            cost.map_or(0, |v| v.effective_paise),
        ));
    }
    for (id, retail, cost) in prices {
        update.execute(params![id, retail, cost, actor])?;
    }
    Ok(())
}

fn reprice_quick(c: &Connection, predicate: &str, key: i64, actor: i64) -> AppResult<()> {
    c.execute(
        &format!("UPDATE items AS i SET is_unpriced=0,updated_at=unixepoch()*1000,updated_by=?2 WHERE is_unpriced AND ({predicate})"),
        params![key,actor],
    )?;
    Ok(())
}

pub(super) fn store_variation(
    c: &Connection,
    item: &Item,
    d: VariationData,
    user: &User,
) -> AppResult<()> {
    d.check(user, false)?;
    let dims = d.dimensions.unwrap_or(item.dimensions);
    let membership = if let Some(ref values) = d.axis_values {
        Some(combination(&axes(c, item.group_id)?, values)?)
    } else {
        None
    };
    let membership = membership.filter(|pairs| *pairs != item.axis_values);
    let measure = if dims != item.dimensions || membership.is_some() {
        require_unfrozen(c, false, item.id)?;
        if dims != item.dimensions {
            measurement(
                c,
                parse_basis(&item.rates.price_basis)?,
                &get_unit(
                    c,
                    item.sell_unit_id.ok_or_else(|| {
                        AppError::Internal("Variation is missing its sell unit".into())
                    })?,
                )?,
                dims,
            )?
        } else {
            item.rates.measure
        }
    } else {
        item.rates.measure
    };
    let primary = d.primary_location_id.unwrap_or(item.primary_location_id);
    let sub = d.sub_location_id.unwrap_or(item.sub_location_id);
    if (primary, sub) != (item.primary_location_id, item.sub_location_id) {
        location(c, primary, sub)?;
    }
    let min = d.min_stock.unwrap_or(item.min_stock);
    min_stock(min)?;
    let label = if item.is_default_variation {
        ""
    } else {
        text(
            d.variation_label
                .as_deref()
                .unwrap_or(&item.variation_label),
            "Variation label",
        )?
    };
    let (retail_before, cost_before) = c.query_row(
        "SELECT retail_rate_override_milli,cost_rate_override_milli FROM items WHERE id=?1",
        [item.id],
        |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<i64>>(1)?)),
    )?;
    let retail = d.retail_rate_override_milli.unwrap_or(retail_before);
    let cost = d.cost_rate_override_milli.unwrap_or(cost_before);
    let key = membership.as_deref().map(combination_json).transpose()?;
    c.execute(
        "UPDATE items SET variation_label=?2,combination_key=coalesce(?3,combination_key),
           dim_length=?4,dim_width=?5,dim_unit_id=?6,measure=?7,retail_rate_override_milli=?8,cost_rate_override_milli=?9,
           promo_price_paise=?10,label_line1=?11,label_line2=?12,primary_location_id=?13,sub_location_id=?14,
           position=?15,min_stock=?16,is_unpriced=(is_unpriced AND NOT ?17),updated_at=unixepoch()*1000,updated_by=?18 WHERE id=?1",
        params![item.id,label,key,dims.map(|v| v.length),dims.map(|v| v.width),dims.map(|v| v.unit_id),measure,
            retail,cost,d.promo_price_paise.unwrap_or(item.promo_price_paise),d.label_line1.unwrap_or_else(|| item.label_line1.clone()),
            d.label_line2.unwrap_or_else(|| item.label_line2.clone()),primary,sub,d.position.unwrap_or_else(|| item.position.clone()),
            min,d.retail_rate_override_milli.is_some(),user.id],
    )?;
    if let Some(pairs) = membership {
        c.execute(
            "DELETE FROM item_variation_values WHERE item_id=?1",
            [item.id],
        )?;
        store_membership(c, item.id, &pairs)?;
    }
    refresh_prices(c, "i.id=?1", item.id, user.id)
}

#[derive(Debug, Serialize)]
pub struct ItemGroupDetail {
    #[serde(flatten)]
    group: ItemGroup,
    axes: Vec<Axis>,
    variations: Vec<Item>,
}

fn detail(c: &Connection, mut group: ItemGroup, role: &Role) -> AppResult<ItemGroupDetail> {
    if *role != Role::Owner {
        group.cost_rate_milli = None;
    }
    let axes = axes(c, group.id)?;
    let variations = read_items(c, "WHERE i.group_id=?1 ORDER BY i.id", [group.id], role)?;
    Ok(ItemGroupDetail {
        group,
        axes,
        variations,
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_item_groups(
    state: State<'_, AppState>,
    include_inactive: Option<bool>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> AppResult<Vec<ItemGroup>> {
    let user = require_auth("list_item_groups", state.inner())?;
    read(&state, |c| {
        let mut stmt = c.prepare(&format!(
            "{GROUP_SELECT} WHERE (?1 OR is_active) ORDER BY name COLLATE NOCASE,id LIMIT ?2 OFFSET ?3"
        ))?;
        let rows = stmt.query_map(
            params![
                include_inactive.unwrap_or_default(),
                limit.unwrap_or(100).clamp(1, 500),
                offset.unwrap_or_default().max(0)
            ],
            row_group,
        )?;
        Ok(rows
            .map(|r| {
                let mut group = r?;
                if !user.is_owner() {
                    group.cost_rate_milli = None;
                }
                Ok(group)
            })
            .collect::<rusqlite::Result<_>>()?)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_item_group(state: State<'_, AppState>, id: i64) -> AppResult<ItemGroupDetail> {
    let user = require_auth("get_item_group", state.inner())?;
    read(&state, |c| detail(c, get_group(c, id)?, &user.role))
}

#[derive(Debug, Deserialize)]
pub struct AxisData {
    name: String,
    position: i64,
    #[serde(flatten)]
    extra: Extra,
}

fn insert_axis(c: &Connection, group_id: i64, d: AxisData, user: &User) -> AppResult<i64> {
    check_extra(user, &d.extra)?;
    let name = text(&d.name, "Axis name")?;
    if !(1..=3).contains(&d.position) {
        return Err(AppError::Validation(
            "Axis position must be between 1 and 3".into(),
        ));
    }
    c.execute(
        "INSERT INTO item_group_axes (group_id,position,name,created_at,updated_at,created_by,updated_by)
         VALUES (?1,?2,?3,unixepoch()*1000,unixepoch()*1000,?4,?4)",
        params![group_id,d.position,name,user.id],
    )?;
    Ok(c.last_insert_rowid())
}

#[tauri::command(rename_all = "snake_case")]
pub fn create_item_group(
    state: State<'_, AppState>,
    data: GroupData,
    axes: Option<Vec<AxisData>>,
    default_variation: Option<VariationData>,
) -> AppResult<ItemGroupDetail> {
    let user = require_auth("create_item_group", state.inner())?;
    if axes
        .as_ref()
        .is_some_and(|v| v.len() > 3 || (!v.is_empty() && default_variation.is_some()))
    {
        return Err(AppError::Validation(
            "Use at most three axes, or one default variation without axes".into(),
        ));
    }
    write(&state, |c| {
        let group = store_group(c, None, data, &user)?;
        match axes.filter(|v| !v.is_empty()) {
            None => {
                insert_variant(c, &group, default_variation.unwrap_or_default(), &user)?;
            }
            Some(axes) => {
                for axis in axes {
                    insert_axis(c, group.id, axis, &user)?;
                }
            }
        }
        detail(c, group, &user.role)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn update_item_group(
    state: State<'_, AppState>,
    id: i64,
    data: GroupData,
) -> AppResult<ItemGroupDetail> {
    let user = require_auth("update_item_group", state.inner())?;
    write(&state, |c| {
        let group = store_group(c, Some(get_group(c, id)?), data, &user)?;
        detail(c, group, &user.role)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn create_item_axis(
    state: State<'_, AppState>,
    group_id: i64,
    data: AxisData,
) -> AppResult<i64> {
    let user = require_auth("create_item_axis", state.inner())?;
    check_extra(&user, &data.extra)?;
    write(&state, |c| {
        let g = get_group(c, group_id)?;
        if !g.is_active
            || c.query_row(
                "SELECT EXISTS(SELECT 1 FROM items WHERE group_id=?1)",
                [group_id],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Err(AppError::Conflict(
                "Cannot add axes to archived groups or groups with variations; create a new group"
                    .into(),
            ));
        }
        insert_axis(c, group_id, data, &user)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn update_item_axis(state: State<'_, AppState>, id: i64, data: AxisData) -> AppResult<()> {
    let user = require_auth("update_item_axis", state.inner())?;
    check_extra(&user, &data.extra)?;
    let name = text(&data.name, "Axis name")?;
    if !(1..=3).contains(&data.position) {
        return Err(AppError::Validation(
            "Axis position must be between 1 and 3".into(),
        ));
    }
    write(&state, |c| {
        let (group_id, previous): (i64, i64) = c
            .query_row(
                "SELECT group_id,position FROM item_group_axes WHERE id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound("Axis not found".into()))?;
        changed(c.execute(
            "UPDATE item_group_axes SET name=?2,position=?3,updated_at=unixepoch()*1000,updated_by=?4 WHERE id=?1",
            params![id,name,data.position,user.id],
        )?, "Axis")?;
        if previous != data.position {
            c.execute(
                "UPDATE items AS i SET combination_key=(
                    SELECT json_group_array(json(pair)) FROM (
                        SELECT json_array(iv.axis_id,iv.axis_value_id) AS pair
                        FROM item_variation_values iv JOIN item_group_axes a ON a.id=iv.axis_id
                        WHERE iv.item_id=i.id ORDER BY a.position
                    )
                 ),updated_at=unixepoch()*1000,updated_by=?2 WHERE group_id=?1",
                params![group_id, user.id],
            )?;
        }
        Ok(())
    })
}

#[derive(Debug, Deserialize)]
pub struct AxisValueData {
    value: Option<String>,
    position: Option<i64>,
    #[serde(default, deserialize_with = "nullable")]
    retail_rate_milli: Option<Option<i64>>,
    #[serde(flatten)]
    extra: Extra,
}

fn check_axis_rate(c: &Connection, axis: i64, rate: Option<i64>) -> AppResult<()> {
    rate_valid(rate)?;
    if rate.is_some() && c.query_row(
        "SELECT EXISTS(SELECT 1 FROM item_group_axes a JOIN item_group_axis_values v ON v.axis_id=a.id
           WHERE a.group_id=(SELECT group_id FROM item_group_axes WHERE id=?1) AND a.id<>?1 AND v.retail_rate_milli IS NOT NULL)",
        [axis], |r| r.get::<_, bool>(0),
    )? {
        return Err(AppError::Conflict("Only one axis per group may carry retail rates".into()));
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn create_item_axis_value(
    state: State<'_, AppState>,
    axis_id: i64,
    data: AxisValueData,
) -> AppResult<i64> {
    let user = require_auth("create_item_axis_value", state.inner())?;
    check_extra(&user, &data.extra)?;
    price_fields(&user, data.retail_rate_milli.is_some())?;
    let value = text(data.value.as_deref().unwrap_or_default(), "Axis value")?;
    write(&state, |c| {
        let active = c.query_row(
            "SELECT g.is_active FROM item_group_axes a JOIN item_groups g ON g.id=a.group_id WHERE a.id=?1",
            [axis_id], |r| r.get::<_, bool>(0),
        ).optional()?.ok_or_else(|| AppError::NotFound("Axis not found".into()))?;
        if !active {
            return Err(AppError::Conflict("Item group is archived".into()));
        }
        let rate = data.retail_rate_milli.flatten();
        check_axis_rate(c, axis_id, rate)?;
        c.execute(
            "INSERT INTO item_group_axis_values (axis_id,value,position,retail_rate_milli,created_at,updated_at,created_by,updated_by)
             VALUES (?1,?2,?3,?4,unixepoch()*1000,unixepoch()*1000,?5,?5)",
            params![axis_id,value,data.position.unwrap_or_default(),rate,user.id],
        )?;
        Ok(c.last_insert_rowid())
    })
}

fn store_axis_value(c: &Connection, id: i64, data: AxisValueData, user: &User) -> AppResult<()> {
    check_extra(user, &data.extra)?;
    price_fields(user, data.retail_rate_milli.is_some())?;
    let value = data
        .value
        .as_deref()
        .map(|v| text(v, "Axis value"))
        .transpose()?;
    let (axis_id, old_rate) = c
        .query_row(
            "SELECT axis_id,retail_rate_milli FROM item_group_axis_values WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get::<_, Option<i64>>(1)?)),
        )
        .optional()?
        .ok_or_else(|| AppError::NotFound("Axis value not found".into()))?;
    let rate = data.retail_rate_milli.unwrap_or(old_rate);
    if data.retail_rate_milli.is_some() {
        check_axis_rate(c, axis_id, rate)?;
    }
    c.execute(
        "UPDATE item_group_axis_values SET value=coalesce(?2,value),position=coalesce(?3,position),
            retail_rate_milli=?4,updated_at=unixepoch()*1000,updated_by=?5 WHERE id=?1",
        params![id, value, data.position, rate, user.id],
    )?;
    if data.retail_rate_milli.is_some() {
        const MEMBERS: &str =
            "i.id IN (SELECT item_id FROM item_variation_values WHERE axis_value_id=?1)";
        if rate.is_some() {
            reprice_quick(c, MEMBERS, id, user.id)?;
        }
        refresh_prices(c, MEMBERS, id, user.id)?;
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn update_item_axis_value(
    state: State<'_, AppState>,
    id: i64,
    data: AxisValueData,
) -> AppResult<()> {
    let user = require_auth("update_item_axis_value", state.inner())?;
    write(&state, |c| store_axis_value(c, id, data, &user))
}

#[tauri::command(rename_all = "snake_case")]
pub fn create_variation(
    state: State<'_, AppState>,
    group_id: i64,
    data: VariationData,
) -> AppResult<Item> {
    let user = require_auth("create_variation", state.inner())?;
    data.check(&user, true)?;
    write(&state, |c| {
        let id = insert_variant(c, &get_group(c, group_id)?, data, &user)?;
        fetch_item_stripped(c, id, &user.role)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn create_variations_bulk(
    state: State<'_, AppState>,
    group_id: i64,
    variations: Vec<VariationData>,
) -> AppResult<Vec<Item>> {
    let user = require_auth("create_variations_bulk", state.inner())?;
    if variations.is_empty() || variations.len() > 200 {
        return Err(AppError::Validation(
            "Provide between 1 and 200 variations".into(),
        ));
    }
    for d in &variations {
        d.check(&user, true)?;
    }
    write(&state, |c| {
        let group = get_group(c, group_id)?;
        let writer = GroupWriter::new(c, &group)?;
        let ids = variations
            .into_iter()
            .map(|d| writer.insert(c, d, &user))
            .collect::<AppResult<Vec<_>>>()?;
        let ids = serde_json::to_string(&ids)
            .map_err(|_| AppError::Internal("Cannot encode variation IDs".into()))?;
        const ITEMS: &str = "i.id IN (SELECT value FROM json_each(?1))";
        refresh_prices(c, ITEMS, &ids, user.id)?;
        read_items(
            c,
            &format!("WHERE {ITEMS} ORDER BY i.id"),
            [ids],
            &user.role,
        )
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn update_variation(
    state: State<'_, AppState>,
    id: i64,
    data: VariationData,
) -> AppResult<Item> {
    let user = require_auth("update_variation", state.inner())?;
    data.check(&user, false)?;
    write(&state, |c| {
        let item = fetch_item_stripped(c, id, &user.role)?;
        store_variation(c, &item, data, &user)?;
        fetch_item_stripped(c, id, &user.role)
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PriceData {
    #[serde(default, deserialize_with = "nullable")]
    retail_rate_milli: Option<Option<i64>>,
    #[serde(default, deserialize_with = "nullable")]
    cost_rate_milli: Option<Option<i64>>,
}

#[tauri::command(rename_all = "snake_case")]
pub fn set_group_price(
    state: State<'_, AppState>,
    id: i64,
    data: PriceData,
) -> AppResult<ItemGroupDetail> {
    let user = require_auth("set_group_price", state.inner())?;
    write(&state, |c| {
        let group = store_group(
            c,
            Some(get_group(c, id)?),
            GroupData {
                retail_rate_milli: data.retail_rate_milli,
                cost_rate_milli: data.cost_rate_milli,
                ..Default::default()
            },
            &user,
        )?;
        detail(c, group, &user.role)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn set_axis_value_price(
    state: State<'_, AppState>,
    id: i64,
    retail_rate_milli: Option<i64>,
) -> AppResult<()> {
    let user = require_auth("set_axis_value_price", state.inner())?;
    write(&state, |c| {
        store_axis_value(
            c,
            id,
            AxisValueData {
                value: None,
                position: None,
                retail_rate_milli: Some(retail_rate_milli),
                extra: Extra::new(),
            },
            &user,
        )
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn set_variation_price(
    state: State<'_, AppState>,
    id: i64,
    data: PriceData,
) -> AppResult<Item> {
    let user = require_auth("set_variation_price", state.inner())?;
    write(&state, |c| {
        let item = fetch_item_stripped(c, id, &user.role)?;
        store_variation(
            c,
            &item,
            VariationData {
                retail_rate_override_milli: data.retail_rate_milli,
                cost_rate_override_milli: data.cost_rate_milli,
                ..Default::default()
            },
            &user,
        )?;
        fetch_item_stripped(c, id, &user.role)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn archive_item_group(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let user = require_auth("archive_item_group", state.inner())?;
    write(&state, |c| {
        changed(c.execute(
        "UPDATE item_groups SET is_active=0,updated_at=unixepoch()*1000,updated_by=?2 WHERE id=?1",
        params![id,user.id],
    )?, "Item group")
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn archive_variation(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let user = require_auth("archive_variation", state.inner())?;
    write(&state, |c| {
        changed(c.execute(
        "UPDATE items SET is_active=0,updated_at=unixepoch()*1000,updated_by=?2 WHERE id=?1",
        params![id,user.id],
    )?, "Variation")
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_needs_price(
    state: State<'_, AppState>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> AppResult<Vec<Item>> {
    let user = require_auth("cmd_list_needs_price", state.inner())?;
    read(&state, |c| {
        read_items(
        c,
        &format!("WHERE (i.is_unpriced OR coalesce(i.retail_rate_override_milli,{AXIS_RATE},g.retail_rate_milli) IS NULL)
         ORDER BY g.name COLLATE NOCASE,g.id,i.created_at,i.id LIMIT ?1 OFFSET ?2"),
        params![limit.unwrap_or(100).clamp(1,500),offset.unwrap_or_default().max(0)],
        &user.role,
    )
    })
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateAxis {
    position: i64,
    name: String,
    preset_kind: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateData {
    code: String,
    name: String,
    stock_unit_id: Option<i64>,
    sell_unit_id: Option<i64>,
    price_basis: String,
    #[serde(default)]
    whole_units_only: bool,
    rate_placement: String,
    axes: Vec<TemplateAxis>,
}

#[derive(Debug, Serialize)]
pub struct GroupTemplate {
    id: i64,
    #[serde(flatten)]
    data: TemplateData,
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_item_group_templates(state: State<'_, AppState>) -> AppResult<Vec<GroupTemplate>> {
    require_auth("list_item_group_templates", state.inner())?;
    read(&state, |c| {
        let mut s = c.prepare(
            "SELECT t.id,t.code,t.name,t.stock_unit_id,t.sell_unit_id,t.price_basis,t.whole_units_only,t.rate_placement,
              a.position,a.name,a.preset_kind FROM item_group_templates t
             LEFT JOIN item_group_template_axes a ON a.template_id=t.id ORDER BY t.name COLLATE NOCASE,t.id,a.position"
        )?;
        let mut rows = s.query([])?;
        let mut out: Vec<GroupTemplate> = Vec::new();
        while let Some(r) = rows.next()? {
            let id = r.get(0)?;
            if out.last().is_none_or(|t| t.id != id) {
                out.push(GroupTemplate {
                    id,
                    data: TemplateData {
                        code: r.get(1)?,
                        name: r.get(2)?,
                        stock_unit_id: r.get(3)?,
                        sell_unit_id: r.get(4)?,
                        price_basis: r.get(5)?,
                        whole_units_only: r.get(6)?,
                        rate_placement: r.get(7)?,
                        axes: Vec::new(),
                    },
                });
            }
            if let (Some(t), Some(position)) = (out.last_mut(), r.get::<_, Option<i64>>(8)?) {
                t.data.axes.push(TemplateAxis {
                    position,
                    name: r.get(9)?,
                    preset_kind: r.get(10)?,
                });
            }
        }
        Ok(out)
    })
}

fn store_template(c: &Connection, id: Option<i64>, d: TemplateData, actor: i64) -> AppResult<i64> {
    let code = text(&d.code, "Template code")?;
    let name = text(&d.name, "Template name")?;
    let basis = parse_basis(&d.price_basis)?;
    let stock = d.stock_unit_id.map(|id| get_unit(c, id)).transpose()?;
    let sell = d.sell_unit_id.map(|id| get_unit(c, id)).transpose()?;
    if let (Some(stock), Some(sell)) = (&stock, &sell) {
        valid_group_units(basis, stock, sell, true)?;
    } else if stock
        .as_ref()
        .is_some_and(|u| !u.is_active || u.is_purchase_packaging)
        || sell
            .as_ref()
            .is_some_and(|u| !u.is_active || !u.is_sellable)
    {
        return Err(AppError::Validation(
            "Template references an unsuitable unit".into(),
        ));
    }
    let positions: BTreeSet<_> = d.axes.iter().map(|a| a.position).collect();
    if !matches!(d.rate_placement.as_str(), "group" | "axis" | "variation")
        || (d.rate_placement == "axis" && d.axes.is_empty())
        || positions.len() != d.axes.len()
        || positions.iter().any(|p| !(1..=3).contains(p))
        || d.axes
            .iter()
            .any(|a| a.preset_kind.as_deref().is_some_and(|k| !is_preset_kind(k)))
    {
        return Err(AppError::Validation(
            "Invalid template axes, preset kind or rate placement".into(),
        ));
    }
    let id = if let Some(id) = id {
        changed(c.execute(
            "UPDATE item_group_templates SET code=?2,name=?3,stock_unit_id=?4,sell_unit_id=?5,price_basis=?6,
                whole_units_only=?7,rate_placement=?8,updated_at=unixepoch()*1000,updated_by=?9 WHERE id=?1",
            params![id,code,name,d.stock_unit_id,d.sell_unit_id,basis.as_str(),d.whole_units_only,d.rate_placement,actor],
        )?, "Template")?;
        c.execute(
            "DELETE FROM item_group_template_axes WHERE template_id=?1",
            [id],
        )?;
        id
    } else {
        c.execute(
            "INSERT INTO item_group_templates (code,name,stock_unit_id,sell_unit_id,price_basis,whole_units_only,
                rate_placement,created_at,updated_at,created_by,updated_by)
             VALUES (?1,?2,?3,?4,?5,?6,?7,unixepoch()*1000,unixepoch()*1000,?8,?8)",
            params![code,name,d.stock_unit_id,d.sell_unit_id,basis.as_str(),d.whole_units_only,d.rate_placement,actor],
        )?;
        c.last_insert_rowid()
    };
    for axis in d.axes {
        c.execute(
            "INSERT INTO item_group_template_axes (template_id,position,name,preset_kind) VALUES (?1,?2,?3,?4)",
            params![id,axis.position,text(&axis.name,"Axis name")?,axis.preset_kind],
        )?;
    }
    Ok(id)
}

#[tauri::command(rename_all = "snake_case")]
pub fn create_item_group_template(
    state: State<'_, AppState>,
    data: TemplateData,
) -> AppResult<i64> {
    let user = require_auth("create_item_group_template", state.inner())?;
    write(&state, |c| store_template(c, None, data, user.id))
}

#[tauri::command(rename_all = "snake_case")]
pub fn update_item_group_template(
    state: State<'_, AppState>,
    id: i64,
    data: TemplateData,
) -> AppResult<i64> {
    let user = require_auth("update_item_group_template", state.inner())?;
    write(&state, |c| store_template(c, Some(id), data, user.id))
}

#[tauri::command(rename_all = "snake_case")]
pub fn delete_item_group_template(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    require_auth("delete_item_group_template", state.inner())?;
    write(&state, |c| {
        changed(
            c.execute("DELETE FROM item_group_templates WHERE id=?1", [id])?,
            "Template",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{_stock_movements, items, sale_purchase_units, units};
    use serde::de::DeserializeOwned;
    use serde_json::{json, Value};
    use tauri::{test::MockRuntime, App, Manager};

    fn data<T: DeserializeOwned>(v: Value) -> T {
        serde_json::from_value(v).unwrap()
    }

    fn app() -> App<MockRuntime> {
        let db = crate::db::Db::open_in_memory().unwrap();
        db.with_raw(|c| c.execute_batch(
            "INSERT INTO users(id,name,role,pin_salt,pin_verifier,created_at,updated_at) VALUES
               (1,'Owner','owner',x'01',x'02',0,0),(2,'Cashier','cashier',x'01',x'02',0,0),
               (3,'Stocker','stocker',x'01',x'02',0,0);
             INSERT INTO locations(id,name,created_at,updated_at) VALUES (100,'Catalogue test location',0,0);",
        )).unwrap();
        let app = tauri::test::mock_app();
        let state = AppState::default();
        *state.db.lock().unwrap() = Some(db);
        app.manage(state);
        sign_in(&app, "owner");
        app
    }

    fn sign_in(app: &App<MockRuntime>, role: &str) {
        *app.state::<AppState>().session.lock().unwrap() = Some(super::super::auth::User {
            id: match role {
                "owner" => 1,
                "cashier" => 2,
                "stocker" => 3,
                _ => panic!("invalid fixture role"),
            },
            name: role.into(),
            role: role.into(),
            is_active: true,
        });
    }

    fn unit(app: &App<MockRuntime>, code: &str) -> i64 {
        read(&app.state::<AppState>(), |c| {
            Ok(c.query_row("SELECT id FROM units WHERE code=?1", [code], |r| r.get(0))?)
        })
        .unwrap()
    }

    fn sheet_group(app: &App<MockRuntime>) -> ItemGroupDetail {
        create_item_group(
            app.state(),
            data(json!({
                "name":"Plywood", "stock_unit_id":unit(app,"sqft"),"sell_unit_id":unit(app,"pc"),
                "price_basis":"sqft","whole_units_only":true
            })),
            Some(vec![
                data(json!({"name":"Thickness","position":1})),
                data(json!({"name":"Size","position":2})),
            ]),
            None,
        )
        .unwrap()
    }

    fn value(app: &App<MockRuntime>, axis: i64, name: &str) -> i64 {
        create_item_axis_value(app.state(), axis, data(json!({"value":name}))).unwrap()
    }

    fn sheet(app: &App<MockRuntime>, pairs: Vec<(i64, i64)>, quick: bool) -> VariationData {
        data(
            json!({"variation_label":"18mm · 8x4 ft","axis_values":pairs,
            "dimensions":{"length":8.0,"width":4.0,"unit_id":unit(app,"ft")},
            "primary_location_id":100, "quick_create":quick}),
        )
    }

    fn simple(app: &App<MockRuntime>) -> ItemGroupDetail {
        create_item_group(
            app.state(),data(json!({
                "name":"Paint","stock_unit_id":unit(app,"pc"),"sell_unit_id":unit(app,"pc"),"price_basis":"per_unit"
            })),None,None,
        ).unwrap()
    }

    #[track_caller]
    fn denied<T>(r: AppResult<T>) {
        assert!(matches!(r, Err(AppError::Forbidden(_))));
    }

    #[track_caller]
    fn acl_denied<T>(r: AppResult<T>) {
        assert!(matches!(r, Err(AppError::Unauthorized(_))));
    }

    #[test]
    fn catalogue_nonowners_cannot_price_even_zero_or_clear() {
        let app = app();
        let simple = simple(&app);
        let item = simple.variations[0].id;
        let group = sheet_group(&app);
        let first = group.axes[0].id;
        let axis_value = value(&app, first, "18mm");
        for role in ["cashier", "stocker"] {
            sign_in(&app, role);
            denied(create_item_group(
                app.state(),
                data(json!({"retail_rate_milli":0})),
                None,
                None,
            ));
            denied(update_item_group(
                app.state(),
                simple.group.id,
                data(json!({"cost_rate_milli":null})),
            ));
            denied(create_item_axis(
                app.state(),
                group.group.id,
                data(json!({"name":"Extra","position":3,"cost_rate_milli":0})),
            ));
            denied(update_item_axis(
                app.state(),
                first,
                data(json!({"name":"Thickness","position":1,"retail_rate_milli":null})),
            ));
            denied(create_item_axis_value(
                app.state(),
                first,
                data(json!({"value":"19mm","retail_rate_milli":0})),
            ));
            denied(update_item_axis_value(
                app.state(),
                axis_value,
                data(json!({"retail_rate_milli":null})),
            ));
            denied(create_variation(
                app.state(),
                group.group.id,
                data(json!({"promo_price_paise":null})),
            ));
            denied(create_variations_bulk(
                app.state(),
                group.group.id,
                vec![data(json!({"cost_rate_override_milli":0}))],
            ));
            denied(update_variation(
                app.state(),
                item,
                data(json!({"retail_rate_override_milli":0})),
            ));
            denied(items::update_item(
                app.state(),
                item,
                data(json!({"cost_paise":0})),
            ));
            acl_denied(set_group_price(
                app.state(),
                simple.group.id,
                data(json!({"retail_rate_milli":0})),
            ));
            acl_denied(set_axis_value_price(app.state(), axis_value, Some(0)));
            acl_denied(set_variation_price(
                app.state(),
                item,
                data(json!({"retail_rate_milli":null})),
            ));
            acl_denied(archive_item_group(app.state(), simple.group.id));
            acl_denied(archive_variation(app.state(), item));
            acl_denied(cmd_list_needs_price(app.state(), None, None));
            acl_denied(units::deactivate_unit(app.state(), unit(&app, "pc")));
            let new =
                create_item_axis_value(app.state(), first, data(json!({"value":role}))).unwrap();
            assert!(new > 0);
        }
    }

    #[test]
    fn catalogue_combinations_are_complete_canonical_and_bulk_is_atomic() {
        let app = app();
        let simple = simple(&app);
        assert!(simple.variations[0].is_default_variation);
        assert!(matches!(
            create_variation(app.state(), simple.group.id, VariationData::default()),
            Err(AppError::Conflict(_))
        ));
        let group = sheet_group(&app);
        let (a, b) = (group.axes[0].id, group.axes[1].id);
        let (v, w) = (value(&app, a, "18mm"), value(&app, b, "8x4"));
        let extra = value(&app, b, "8x3");
        let first = create_variation(
            app.state(),
            group.group.id,
            sheet(&app, vec![(b, w), (a, v)], false),
        )
        .unwrap();
        assert_eq!(first.axis_values, vec![(a, v), (b, w)]);
        assert_eq!(first.rates.measure, Some(32.0));
        assert_eq!(first.stock_unit_code, "sqft");
        assert_eq!(first.barcode.as_deref(), Some(first.sku_code.as_str()));
        assert!(matches!(
            create_variation(
                app.state(),
                group.group.id,
                sheet(&app, vec![(a, v)], false)
            ),
            Err(AppError::Validation(_))
        ));
        assert!(matches!(
            create_variation(
                app.state(),
                group.group.id,
                sheet(&app, vec![(a, w), (b, v)], false)
            ),
            Err(AppError::Validation(_))
        ));
        let seq = |app: &App<MockRuntime>| {
            read(&app.state::<AppState>(), |c| {
                Ok(
                    c.query_row("SELECT value FROM sequences WHERE name='sku'", [], |r| {
                        r.get::<_, i64>(0)
                    })?,
                )
            })
            .unwrap()
        };
        let before = seq(&app);
        let result = create_variations_bulk(
            app.state(),
            group.group.id,
            vec![
                sheet(&app, vec![(a, v), (b, extra)], false),
                sheet(&app, vec![(a, v), (b, w)], false),
            ],
        );
        assert!(matches!(result, Err(AppError::Conflict(_))));
        assert_eq!(seq(&app), before);
        assert_eq!(
            get_item_group(app.state(), group.group.id)
                .unwrap()
                .variations
                .len(),
            1
        );
        let bulk = create_variations_bulk(
            app.state(),
            group.group.id,
            vec![sheet(&app, vec![(a, v), (b, extra)], false)],
        )
        .unwrap();
        assert_eq!(bulk.len(), 1);
        assert_ne!(bulk[0].barcode, first.barcode);
        update_item_axis(
            app.state(),
            a,
            data(json!({"name":"Thickness","position":3})),
        )
        .unwrap();
        let reordered = items::get_item(app.state(), first.id).unwrap().unwrap();
        assert_eq!(reordered.axis_values, vec![(b, w), (a, v)]);
        assert!(matches!(
            create_variation(
                app.state(),
                group.group.id,
                sheet(&app, vec![(a, v), (b, w)], false)
            ),
            Err(AppError::Conflict(_))
        ));
        assert!(matches!(
            create_variations_bulk(
                app.state(),
                group.group.id,
                (0..201).map(|_| VariationData::default()).collect()
            ),
            Err(AppError::Validation(_))
        ));
    }

    #[test]
    fn catalogue_pricing_cache_propagates_and_redacts_costs() {
        let app = app();
        let group = sheet_group(&app);
        let (a, b) = (group.axes[0].id, group.axes[1].id);
        let (v, w) = (value(&app, a, "18mm"), value(&app, b, "8x4"));
        let extra = value(&app, b, "8x3");
        let one = create_variation(
            app.state(),
            group.group.id,
            sheet(&app, vec![(a, v), (b, w)], false),
        )
        .unwrap();
        assert!(!one.rates.has_catalogue_rate);
        assert_eq!(one.rates.cost_known, Some(false));
        assert_eq!(one.retail_price_paise, 0);
        set_group_price(
            app.state(),
            group.group.id,
            data(json!({"retail_rate_milli":6_000_500,"cost_rate_milli":2_000_000})),
        )
        .unwrap();
        let priced = items::get_item(app.state(), one.id).unwrap().unwrap();
        assert_eq!(priced.retail_price_paise, 192016);
        assert_eq!(priced.cost_paise, 64000);
        assert_eq!(priced.rates.rate_source.as_deref(), Some("group"));
        assert!(set_group_price(
            app.state(),
            group.group.id,
            data(json!({
                "retail_rate_milli": crate::units::pricing::SAFE_MAX as i64
            }))
        )
        .is_err());
        assert_eq!(
            items::get_item(app.state(), one.id)
                .unwrap()
                .unwrap()
                .retail_price_paise,
            192016
        );
        let quick = create_variation(
            app.state(),
            group.group.id,
            sheet(&app, vec![(a, v), (b, extra)], true),
        )
        .unwrap();
        assert!(quick.rates.is_unpriced && !quick.rates.has_catalogue_rate);
        assert_eq!(quick.rates.cost_known, Some(false));
        assert_eq!(
            cmd_list_needs_price(app.state(), None, None).unwrap()[0].id,
            quick.id
        );
        let quick =
            set_variation_price(app.state(), quick.id, data(json!({"cost_rate_milli":0}))).unwrap();
        assert!(quick.rates.is_unpriced && !quick.rates.has_catalogue_rate);
        assert_eq!(quick.rates.cost_rate_milli, Some(0));
        set_axis_value_price(app.state(), v, Some(0)).unwrap();
        assert!(matches!(
            set_axis_value_price(app.state(), w, Some(1)),
            Err(AppError::Conflict(_))
        ));
        for item in &get_item_group(app.state(), group.group.id)
            .unwrap()
            .variations
        {
            assert_eq!(item.retail_price_paise, 0);
            assert_eq!(item.rates.catalogue_rate_milli, Some(0));
            assert!(item.rates.has_catalogue_rate && !item.rates.is_unpriced);
            assert_eq!(item.rates.rate_source.as_deref(), Some("axis"));
        }
        let special = set_variation_price(
            app.state(),
            one.id,
            data(json!({"retail_rate_milli":8_000_000})),
        )
        .unwrap();
        assert_eq!(special.retail_price_paise, 256000);
        set_axis_value_price(app.state(), v, None).unwrap();
        let inherited =
            set_variation_price(app.state(), one.id, data(json!({"retail_rate_milli":null})))
                .unwrap();
        assert_eq!(inherited.retail_price_paise, 192016);
        assert_eq!(inherited.rates.rate_source.as_deref(), Some("group"));
        for role in ["cashier", "stocker"] {
            sign_in(&app, role);
            let d = get_item_group(app.state(), group.group.id).unwrap();
            assert_eq!(d.group.cost_rate_milli, None);
            for item in d.variations {
                let wire = serde_json::to_value(item).unwrap();
                assert_eq!(wire["cost_paise"], 0);
                for key in ["cost_known", "cost_rate_milli", "cost_rate_override_milli"] {
                    assert!(wire.get(key).is_none());
                }
            }
        }
    }

    #[test]
    fn catalogue_freezes_structure_on_movement_or_received_document() {
        let app = app();
        let group = sheet_group(&app);
        let (a, b) = (group.axes[0].id, group.axes[1].id);
        let (v, w) = (value(&app, a, "18mm"), value(&app, b, "8x4"));
        let other = value(&app, b, "8x3");
        let item = create_variation(
            app.state(),
            group.group.id,
            sheet(&app, vec![(a, v), (b, w)], false),
        )
        .unwrap();
        write(&app.state(), |c| {
            _stock_movements::insert_stock_movement(
                c,
                item.id,
                100,
                32.0,
                _stock_movements::StockMovementKind::Adjustment,
                None,
                Some("opening fixture"),
                0,
                1,
            )?;
            let basis: i64 = c.query_row(
                "SELECT basis_unit_id FROM stock_movements WHERE item_id=?1",
                [item.id],
                |r| r.get(0),
            )?;
            assert_eq!(basis, item.stock_unit_id);
            Ok(())
        })
        .unwrap();
        assert!(matches!(
            update_variation(
                app.state(),
                item.id,
                sheet(&app, vec![(a, v), (b, other)], false)
            ),
            Err(AppError::Conflict(_))
        ));
        let dim_change =
            data(json!({"dimensions":{"length":5,"width":5,"unit_id":unit(&app,"ft")}}));
        assert!(matches!(
            update_variation(app.state(), item.id, dim_change),
            Err(AppError::Conflict(_))
        ));
        assert!(matches!(
            update_item_group(
                app.state(),
                group.group.id,
                data(json!({
                    "stock_unit_id":unit(&app,"pc"),"price_basis":"per_unit"
                }))
            ),
            Err(AppError::Conflict(_))
        ));

        let doc = simple(&app);
        let other = doc.variations[0].id;
        write(&app.state(), |c| {
            c.execute("INSERT INTO purchases(id,purchase_number,location_id,receipt_kind,received_at,created_at,updated_at)
                       VALUES (100,'CATALOGUE-1',100,'opening',0,0,0)",[])?;
            c.execute("INSERT INTO purchase_items(purchase_id,item_id,entered_qty,entered_unit_id,entered_unit_code,
                       entered_unit_label,basis_unit_id,basis_unit_code,basis_unit_label,basis_qty,piece_qty,created_at)
                       SELECT 100,?1,1,id,code,label,id,code,label,1,1,0 FROM units WHERE code='pc'",[other])?;
            Ok(())
        }).unwrap();
        let m = unit(&app, "m");
        assert!(matches!(
            update_item_group(
                app.state(),
                doc.group.id,
                data(json!({
                    "stock_unit_id":m,"sell_unit_id":m,"price_basis":"metre"
                }))
            ),
            Err(AppError::Conflict(_))
        ));
    }

    #[test]
    fn catalogue_archive_stays_sellable_only_while_stock_remains() {
        let app = app();
        let group = simple(&app);
        let item = &group.variations[0];
        let movement = |qty| {
            write(&app.state(), |c| {
                Ok(_stock_movements::insert_stock_movement(
                    c,
                    item.id,
                    100,
                    qty,
                    _stock_movements::StockMovementKind::Adjustment,
                    None,
                    Some("test count"),
                    0,
                    1,
                )?)
            })
            .unwrap()
        };
        movement(1.0);
        archive_item_group(app.state(), group.group.id).unwrap();
        archive_variation(app.state(), item.id).unwrap();
        assert!(
            !items::get_item(app.state(), item.id)
                .unwrap()
                .unwrap()
                .is_active
        );
        assert!(items::lookup_item(app.state(), item.sku_code.clone())
            .unwrap()
            .is_some());
        assert_eq!(
            items::list_items(app.state(), items::ItemFilter::default())
                .unwrap()
                .len(),
            1
        );
        assert!(matches!(
            create_variation(app.state(), group.group.id, VariationData::default()),
            Err(AppError::Conflict(_))
        ));
        movement(-1.0);
        assert!(items::lookup_item(app.state(), item.sku_code.clone())
            .unwrap()
            .is_none());
        assert!(items::list_items(app.state(), items::ItemFilter::default())
            .unwrap()
            .is_empty());
    }

    #[test]
    fn catalogue_unified_units_packaging_presets_and_templates() {
        let app = app();
        let group = simple(&app);
        let item = group.variations[0].id;
        let unit_data = |base, factor| {
            data(json!({
                "code":"half-length","label":"Half length","dimension_class":"length","base_code":base,
                "factor_to_base":factor,"quantity_precision":3,"is_sellable":true,
            }))
        };
        assert!(matches!(
            units::create_unit(app.state(), unit_data("kg", 0.5)),
            Err(AppError::Validation(_))
        ));
        let half = units::create_unit(app.state(), unit_data("m", 0.5)).unwrap();
        assert_eq!(half.factor_to_base, Some(0.5));
        let template = || {
            data(json!({
                "code":"half","name":"Half lengths","stock_unit_id":unit(&app,"m"),"sell_unit_id":half.id,
                "price_basis":"metre","rate_placement":"group","axes":[]
            }))
        };
        let t = create_item_group_template(app.state(), template()).unwrap();
        assert!(matches!(
            units::update_unit(app.state(), half.id, unit_data("m", 0.75)),
            Err(AppError::Conflict(_))
        ));
        update_item_group_template(app.state(), t, template()).unwrap();
        delete_item_group_template(app.state(), t).unwrap();
        assert_eq!(
            units::update_unit(app.state(), half.id, unit_data("m", 0.75))
                .unwrap()
                .factor_to_base,
            Some(0.75)
        );
        let carton = unit(&app, "carton");
        let pc = unit(&app, "pc");
        assert!(sale_purchase_units::set_item_packaging(app.state(), item, pc, 10.0).is_err());
        assert!(sale_purchase_units::set_item_packaging(app.state(), item, carton, 10.5).is_err());
        sale_purchase_units::set_item_packaging(app.state(), item, carton, 10.0).unwrap();
        assert_eq!(
            sale_purchase_units::get_item_packaging(app.state(), item).unwrap()[0]
                .basis_qty_per_package,
            10.0
        );
        let preset = || {
            data(
                json!({"kind":"carton","code":"large-carton","label":"Large carton","dim_unit_id":carton}),
            )
        };
        let p = units::create_unit_preset(app.state(), preset()).unwrap();
        units::update_unit_preset(app.state(), p, preset()).unwrap();
        units::delete_unit_preset(app.state(), p).unwrap();
        units::deactivate_unit(app.state(), carton).unwrap();
        assert!(sale_purchase_units::set_item_packaging(app.state(), item, carton, 12.0).is_err());
    }

    #[test]
    fn catalogue_legacy_item_commands_wrap_default_variation_and_keep_projection() {
        let app = app();
        sign_in(&app, "cashier");
        let item = items::create_item(
            app.state(),
            data(json!({
                "name":"test brush","primary_location_id":100,"retail_price_paise":0,"cost_paise":0
            })),
        )
        .unwrap();
        assert_eq!(item.name, "Test Brush");
        assert!(item.is_default_variation && !item.rates.has_catalogue_rate);
        assert_eq!(item.rates.cost_known, None);
        let renamed = items::update_item(
            app.state(),
            item.id,
            data(json!({"name":"new brush","label_line1":"Label"})),
        )
        .unwrap();
        assert_eq!(renamed.name, "New Brush");
        assert_eq!(renamed.label_line1.as_deref(), Some("Label"));
        let page = items::cmd_list_items_paged(
            app.state(),
            data(json!({"search":"Brush","sort_field":"cost_paise"})),
        )
        .unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.rows[0].id, item.id);
    }
}
