//! Items CRUD + role-aware lookup.
//!
//! `lookup_item` is the hot path for the POS barcode scanner: the server
//! returns different fields depending on the caller role. This is enforced
//! server-side so a malicious frontend cannot see cost_paise as a cashier.

use super::_util::nullable;
use super::auth::AppState;
use super::item_groups::{
    get_group, insert_variant, parse_basis, price_fields, read, store_group, store_variation,
    write, Dimensions, GroupData, RateInputs, VariationData, AXIS_RATE,
};
use super::units::get_unit;
use crate::db::list::{paged_query, sanitize_dir, sanitize_sort, ListPage, ListQuery};
use crate::error::{AppError, AppResult};
use crate::session::{require_auth, require_role, Role};
use rusqlite::{params, Connection, OptionalExtension, Params, Row, ToSql};
use serde::{Deserialize, Serialize};
use tauri::State;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Item {
    pub id: i64,
    pub sku_code: String,
    pub barcode: Option<String>,
    pub name: String,
    pub brand: Option<String>,
    pub category: Option<String>,
    pub unit_code: String,
    pub unit_label: String,
    pub unit: String,
    pub units_per_pack: Option<f64>,
    pub sell_unit: String,
    pub sell_unit_id: Option<i64>,
    pub retail_price_paise: i64,
    pub cost_paise: i64,
    pub promo_price_paise: Option<i64>,
    pub label_line1: Option<String>,
    pub label_line2: Option<String>,
    pub primary_location_id: Option<i64>,
    pub sub_location_id: Option<i64>,
    pub position: Option<String>,
    pub min_stock: f64,
    pub barcode_format: Option<String>,
    pub is_active: bool,
    pub current_qty: f64,
    pub created_at: i64,
    pub updated_at: i64,
    pub brand_id: Option<i64>,
    pub category_id: Option<i64>,
    pub group_id: i64,
    pub stock_unit_id: i64,
    pub stock_unit_code: String,
    pub variation_label: String,
    pub is_default_variation: bool,
    pub dimensions: Option<Dimensions>,
    pub axis_values: Vec<(i64, i64)>,
    #[serde(flatten)]
    pub rates: ItemRateView,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ItemRateView {
    pub price_basis: String,
    pub measure: Option<f64>,
    pub whole_units_only: bool,
    /// Quick-create pending flag. Not a sale prohibition. While pending,
    /// inherited retail/cost are suppressed; explicitly set cost stays known.
    pub is_unpriced: bool,
    /// False means enter a sale price; true includes an explicit zero.
    pub has_catalogue_rate: bool,
    pub catalogue_rate_milli: Option<i64>,
    pub rate_source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_known: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_rate_milli: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_rate_override_milli: Option<i64>,
}

impl Item {
    /// Keep the legacy numeric cost slot redacted to zero and omit new cost fields.
    pub fn strip_sensitive_for_role(&mut self, role: &Role) {
        if *role != Role::Owner {
            self.cost_paise = 0;
            self.rates.cost_known = None;
            self.rates.cost_rate_milli = None;
            self.rates.cost_rate_override_milli = None;
        }
    }
}

/// Minimal projection for the role-aware `lookup_item`.
///
/// - `Owner`: all fields, including cost_paise.
/// - `Cashier`: name, retail_price_paise, sell_unit, in_stock (aggregate across locations).
/// - `Stocker`: name, qty_per_loc (grouped), min_stock.
#[derive(Debug, Serialize, Clone)]
#[serde(tag = "scope", rename_all = "lowercase")]
pub enum ItemLookup {
    Owner(Box<Item>),
    Cashier {
        id: i64,
        sku_code: String,
        name: String,
        retail_price_paise: i64,
        sell_unit: String,
        unit: String,
        units_per_pack: Option<f64>,
        in_stock: f64,
    },
    Stocker {
        id: i64,
        sku_code: String,
        name: String,
        min_stock: f64,
        qty_per_loc: Vec<QtyPerLoc>,
    },
}

#[derive(Debug, Serialize, Clone)]
pub struct QtyPerLoc {
    pub location: String,
    pub qty: f64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ItemFilter {
    pub query: Option<String>,
    pub brand: Option<String>,
    pub category: Option<String>,
    pub low_stock_only: bool,
    pub include_inactive: bool,
    pub archived_only: bool,
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct NewItem {
    pub name: String,
    pub brand: Option<String>,
    pub brand_id: Option<i64>,
    pub category: Option<String>,
    pub unit: Option<String>,
    pub unit_code: Option<String>,
    pub unit_label: Option<String>,
    pub units_per_pack: Option<f64>,
    pub sell_unit: Option<String>,
    pub sell_unit_id: Option<i64>,
    pub retail_price_paise: i64,
    pub cost_paise: i64,
    pub promo_price_paise: Option<i64>,
    pub label_line1: Option<String>,
    pub label_line2: Option<String>,
    pub primary_location_id: i64,
    pub sub_location_id: Option<i64>,
    pub position: Option<String>,
    pub min_stock: Option<f64>,
    pub barcode_format: Option<String>,
    pub barcode: Option<String>,
}

/// Only the fields being changed. On the `Option<Option<_>>` fields `null`
/// clears the value and a missing key keeps it.
#[derive(Debug, Deserialize)]
pub struct ItemUpdate {
    pub name: Option<String>,
    pub brand: Option<String>,
    pub brand_id: Option<i64>,
    #[serde(default, deserialize_with = "nullable")]
    pub category: Option<Option<String>>,
    pub unit: Option<String>,
    pub unit_code: Option<String>,
    pub unit_label: Option<String>,
    pub units_per_pack: Option<f64>,
    pub sell_unit: Option<String>,
    pub sell_unit_id: Option<i64>,
    pub retail_price_paise: Option<i64>,
    pub cost_paise: Option<i64>,
    #[serde(default, deserialize_with = "nullable")]
    pub promo_price_paise: Option<Option<i64>>,
    #[serde(default, deserialize_with = "nullable")]
    pub label_line1: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    pub label_line2: Option<Option<String>>,
    pub primary_location_id: Option<i64>,
    #[serde(default, deserialize_with = "nullable")]
    pub sub_location_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "nullable")]
    pub position: Option<Option<String>>,
    pub min_stock: Option<f64>,
    pub barcode_format: Option<String>,
    pub barcode: Option<String>,
    pub is_active: Option<bool>,
}

/// Mint the next SKU inside the transaction so the sequence advances atomically.
///
/// With brand: `{BRAND_PREFIX}-{NAME_ABBR}-{SEQ:03}`; otherwise `{NAME_ABBR}-{SEQ:03}`.
pub(super) fn mint_next_sku(
    c: &Connection,
    item_name: &str,
    brand_prefix: Option<&str>,
) -> AppResult<String> {
    let n: i64 = c.query_row(
        "INSERT INTO sequences(name,value) VALUES ('sku',1)
         ON CONFLICT(name) DO UPDATE SET value=value+1 RETURNING value",
        [],
        |r| r.get(0),
    )?;
    let abbr = make_name_abbreviation(item_name);
    Ok(match brand_prefix {
        Some(prefix) => format!("{}-{abbr}-{n:03}", prefix.to_uppercase()),
        None => format!("{abbr}-{n:03}"),
    })
}

/// Extract a short uppercase abbreviation from an item name for SKU generation.
/// Takes the first meaningful word(s), up to 4 chars total.
/// Examples: "Asian Paints Apex" → "APA", "White Cement" → "WHI", "Roller 4 inch" → "ROL"
pub fn make_name_abbreviation(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let mut abbr = String::new();
    for word in &words {
        let clean: String = word.chars().filter(|c| c.is_alphabetic()).collect();
        if clean.is_empty() {
            continue;
        }
        if abbr.is_empty() {
            // First word: take up to 3 chars. Count/slice by chars, never bytes —
            // a non-ASCII name would otherwise split a char and panic inside the DB lock.
            abbr.extend(clean.chars().take(3).flat_map(char::to_uppercase));
        } else {
            // Subsequent words: take first char only
            if let Some(first) = clean.chars().next() {
                abbr.extend(first.to_uppercase());
                if abbr.chars().count() >= 4 {
                    break;
                }
            }
        }
    }
    // Pad with first char if too short
    if abbr.chars().count() < 2 {
        if let Some(first) = words
            .first()
            .and_then(|w| w.chars().find(|c| c.is_alphabetic()))
        {
            while abbr.chars().count() < 2 {
                abbr.extend(first.to_uppercase());
            }
        }
    }
    abbr
}

/// Title-case an item name and normalize unit abbreviations.
///
/// Handles number+unit adjacency ("1ltr" → "1 Ltr", "500ml" → "500 ml")
/// and normalizes unit casing ("Ml" → "ml", "LTR" → "Ltr").
/// Applied on create, update, and CSV import.
pub fn to_title_case(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return trimmed.to_string();
    }
    // Sorted longest-first so "inch" matches before "in", "sqft" before "ft", etc.
    const UNITS: &[&str] = &[
        "sqft", "sqm", "inch", "ltr", "pcs", "nos", "ml", "kg", "gm", "mm", "cm", "ft", "pc", "no",
        "in", "l", "g", "m",
    ];
    const UNIT_CASING: &[(&str, &str)] = &[
        ("sqft", "Sqft"),
        ("sqm", "Sqm"),
        ("inch", "Inch"),
        ("ltr", "Ltr"),
        ("pcs", "Pcs"),
        ("nos", "Nos"),
        ("ml", "ml"),
        ("kg", "Kg"),
        ("gm", "Gm"),
        ("mm", "mm"),
        ("cm", "cm"),
        ("ft", "Ft"),
        ("pc", "Pc"),
        ("no", "No"),
        ("in", "In"),
        ("l", "L"),
        ("g", "G"),
        ("m", "m"),
    ];

    fn title_word(s: &str) -> String {
        let lower = s.to_lowercase();
        let mut chars = lower.chars();
        match chars.next() {
            None => String::new(),
            Some(first) => {
                let upper: String = first.to_uppercase().collect();
                let rest: String = chars.collect();
                format!("{upper}{rest}")
            }
        }
    }

    fn normalize_unit(s: &str) -> String {
        let lower = s.to_lowercase();
        for &(lu, canonical) in UNIT_CASING {
            if lower == lu {
                return canonical.to_string();
            }
        }
        lower
    }

    fn is_known_unit(s: &str) -> bool {
        let lower = s.to_lowercase();
        UNITS.iter().any(|&u| lower == u)
    }

    let mut words = Vec::new();
    for token in trimmed.split_whitespace() {
        if is_known_unit(token) {
            words.push(normalize_unit(token));
            continue;
        }
        let split_at = token
            .char_indices()
            .find(|&(_, c)| !c.is_ascii_digit() && c != '.' && c != ',')
            .map(|(i, _)| i)
            .unwrap_or(token.len());
        if split_at > 0 && split_at < token.len() {
            let (number, rest) = token.split_at(split_at);
            if is_known_unit(rest) {
                words.push(number.to_string());
                words.push(normalize_unit(rest));
                continue;
            }
        }
        words.push(title_word(token));
    }
    words.join(" ")
}

fn legacy_units(c: &Connection, sell_id: Option<i64>) -> AppResult<(i64, i64, String)> {
    let sell = match sell_id {
        Some(id) => get_unit(c, id)?,
        None => get_unit(
            c,
            c.query_row("SELECT id FROM units WHERE code='pc'", [], |r| r.get(0))?,
        )?,
    };
    let (basis, base) = match sell.dimension_class.as_str() {
        "length" => ("metre", "m"),
        "mass" => ("kg", "kg"),
        "area" => ("sqft", "sqft"),
        _ => ("per_unit", sell.code.as_str()),
    };
    // The legacy API sends paise per sell unit and cannot edit a different basis.
    if sell.code != base {
        return Err(AppError::Validation(
            "Use the group editor for converted sell units".into(),
        ));
    }
    Ok((sell.id, sell.id, basis.into()))
}

fn named_id(c: &Connection, table: &str, name: Option<&str>) -> AppResult<Option<i64>> {
    let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) else {
        return Ok(None);
    };
    c.query_row(
        &format!("SELECT id FROM {table} WHERE name=?1 COLLATE NOCASE AND is_active"),
        [name],
        |r| r.get(0),
    )
    .optional()?
    .map(Some)
    .ok_or_else(|| AppError::Validation("Choose an existing brand or category".into()))
}

fn paise_to_milli(value: i64) -> AppResult<i64> {
    value.checked_mul(1000).filter(|n| *n >= 0).ok_or_else(|| {
        AppError::Validation("Price is negative or outside the supported range".into())
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn create_item(state: State<'_, AppState>, payload: NewItem) -> AppResult<Item> {
    let user = require_auth("create_item", state.inner())?;
    price_fields(
        &user,
        payload.retail_price_paise != 0
            || payload.cost_paise != 0
            || payload.promo_price_paise.is_some(),
    )?;
    write(&state, |c| {
        let (stock, sell, basis) = legacy_units(c, payload.sell_unit_id)?;
        let brand_id = match payload.brand_id {
            Some(id) => Some(id),
            None => named_id(c, "brands", payload.brand.as_deref())?,
        };
        let group = store_group(
            c,
            None,
            GroupData {
                name: Some(to_title_case(&payload.name)),
                brand_id: Some(brand_id),
                category_id: Some(named_id(c, "categories", payload.category.as_deref())?),
                stock_unit_id: Some(stock),
                sell_unit_id: Some(sell),
                price_basis: Some(basis),
                whole_units_only: Some(get_unit(c, sell)?.quantity_precision == 0),
                ..Default::default()
            },
            &user,
        )?;
        let id = insert_variant(
            c,
            &group,
            VariationData {
                retail_rate_override_milli: user
                    .is_owner()
                    .then(|| paise_to_milli(payload.retail_price_paise).map(Some))
                    .transpose()?,
                cost_rate_override_milli: user
                    .is_owner()
                    .then(|| paise_to_milli(payload.cost_paise).map(Some))
                    .transpose()?,
                promo_price_paise: payload.promo_price_paise.map(Some),
                label_line1: payload.label_line1.map(Some),
                label_line2: payload.label_line2.map(Some),
                primary_location_id: Some(Some(payload.primary_location_id)),
                sub_location_id: payload.sub_location_id.map(Some),
                position: payload.position.map(Some),
                min_stock: payload.min_stock,
                ..Default::default()
            },
            &user,
        )?;
        fetch_item_stripped(c, id, &user.role)
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn update_item(state: State<'_, AppState>, id: i64, patch: ItemUpdate) -> AppResult<Item> {
    let user = require_auth("update_item", state.inner())?;
    if matches!(
        &patch,
        ItemUpdate {
            name: None,
            brand: None,
            brand_id: None,
            category: None,
            unit: None,
            unit_code: None,
            unit_label: None,
            units_per_pack: None,
            sell_unit: None,
            sell_unit_id: None,
            retail_price_paise: None,
            cost_paise: None,
            promo_price_paise: None,
            label_line1: None,
            label_line2: None,
            primary_location_id: None,
            sub_location_id: None,
            position: None,
            min_stock: None,
            barcode_format: None,
            barcode: None,
            is_active: None,
        }
    ) {
        return Err(AppError::Validation("no fields to update".into()));
    }
    price_fields(
        &user,
        patch.retail_price_paise.is_some()
            || patch.cost_paise.is_some()
            || patch.promo_price_paise.is_some(),
    )?;
    if patch.is_active.is_some() {
        require_role(&user, &[Role::Owner])?;
    }
    write(&state, |c| {
        let item = fetch_item_stripped(c, id, &user.role)?;
        if patch
            .barcode
            .as_ref()
            .is_some_and(|v| Some(v) != item.barcode.as_ref())
        {
            return Err(AppError::Validation(
                "The shop barcode is minted and cannot be replaced".into(),
            ));
        }
        let change_unit = patch.sell_unit_id.filter(|v| Some(*v) != item.sell_unit_id);
        let group_fields = patch.brand_id.is_some()
            || patch.brand.is_some()
            || patch.category.is_some()
            || change_unit.is_some();
        if group_fields && !item.is_default_variation {
            return Err(AppError::Validation(
                "Edit shared variation fields on the group".into(),
            ));
        }
        if group_fields || (item.is_default_variation && patch.name.is_some()) {
            let units = change_unit
                .map(|id| legacy_units(c, Some(id)))
                .transpose()?;
            let brand = match (&patch.brand_id, &patch.brand) {
                (Some(id), _) => Some(Some(*id)),
                (None, Some(name)) => Some(named_id(c, "brands", Some(name))?),
                _ => None,
            };
            let category = patch
                .category
                .as_ref()
                .map(|name| named_id(c, "categories", name.as_deref()))
                .transpose()?;
            store_group(
                c,
                Some(get_group(c, item.group_id)?),
                GroupData {
                    name: patch.name.as_deref().map(to_title_case),
                    brand_id: brand,
                    category_id: category,
                    stock_unit_id: units.as_ref().map(|u| u.0),
                    sell_unit_id: units.as_ref().map(|u| u.1),
                    price_basis: units.map(|u| u.2),
                    whole_units_only: change_unit
                        .map(|id| get_unit(c, id).map(|u| u.quantity_precision == 0))
                        .transpose()?,
                    ..Default::default()
                },
                &user,
            )?;
        }
        let item = if group_fields {
            fetch_item_stripped(c, id, &user.role)?
        } else {
            item
        };
        if item.rates.measure.is_some_and(|m| m != 1.0)
            && (patch.retail_price_paise.is_some() || patch.cost_paise.is_some())
        {
            return Err(AppError::Validation(
                "Edit measured rates through catalogue pricing".into(),
            ));
        }
        store_variation(
            c,
            &item,
            VariationData {
                variation_label: if item.is_default_variation {
                    None
                } else {
                    patch.name
                },
                retail_rate_override_milli: patch
                    .retail_price_paise
                    .map(|v| paise_to_milli(v).map(Some))
                    .transpose()?,
                cost_rate_override_milli: patch
                    .cost_paise
                    .map(|v| paise_to_milli(v).map(Some))
                    .transpose()?,
                promo_price_paise: patch.promo_price_paise,
                label_line1: patch.label_line1,
                label_line2: patch.label_line2,
                primary_location_id: patch.primary_location_id.map(Some),
                sub_location_id: patch.sub_location_id,
                position: patch.position,
                min_stock: patch.min_stock,
                ..Default::default()
            },
            &user,
        )?;
        if let Some(active) = patch.is_active {
            c.execute(
                "UPDATE items SET is_active=?2,updated_at=unixepoch()*1000,updated_by=?3 WHERE id=?1",
                params![id,active,user.id],
            )?;
        }
        fetch_item_stripped(c, id, &user.role)
    })
}

const ACTIVE: &str = "(i.is_active AND g.is_active)";
const SELLABLE: &str = "(i.is_active AND g.is_active OR coalesce(sb.qty,0)>0)";
const QTY: &str = "coalesce(sb.qty,0)";
const REORDER_MIN: &str = "(i.min_stock * coalesce(i.measure,1))";
const NAME: &str = "(CASE WHEN i.is_default_variation OR i.variation_label='' THEN g.name ELSE g.name || ' · ' || i.variation_label END)";
const ITEM_FROM: &str = "FROM items i JOIN item_groups g ON g.id=i.group_id
    JOIN units u ON u.id=g.sell_unit_id JOIN units stock ON stock.id=g.stock_unit_id
    LEFT JOIN brands b ON b.id=g.brand_id LEFT JOIN categories cat ON cat.id=g.category_id
    LEFT JOIN (SELECT item_id,sum(qty) qty FROM stock_balances GROUP BY item_id) sb ON sb.item_id=i.id";

fn item_select() -> String {
    format!("SELECT i.id,i.sku_code,i.barcode,{NAME} AS name,b.name AS brand,cat.name AS category,
      u.code,u.label,g.sell_unit_id,i.retail_price_paise,i.cost_paise,i.promo_price_paise,i.label_line1,i.label_line2,
      i.primary_location_id,i.sub_location_id,i.position,i.min_stock,i.barcode_format,{ACTIVE} AS is_active,
      {QTY} AS current_qty,i.created_at,i.updated_at,g.brand_id,g.category_id,g.id,g.stock_unit_id,stock.code,
      i.variation_label,i.is_default_variation,i.dim_length,i.dim_width,i.dim_unit_id,i.combination_key,
      g.price_basis,i.measure,g.whole_units_only,i.is_unpriced,g.retail_rate_milli,{AXIS_RATE},
      i.retail_rate_override_milli,g.cost_rate_milli,i.cost_rate_override_milli {ITEM_FROM}")
}

fn bad_rate(e: AppError) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(34, rusqlite::types::Type::Text, Box::new(e))
}

fn row_to_item(r: &Row<'_>) -> rusqlite::Result<Item> {
    let code: String = r.get(6)?;
    let length = r.get::<_, Option<f64>>(30)?;
    let dimensions = length
        .map(|length| -> rusqlite::Result<Dimensions> {
            Ok(Dimensions {
                length,
                width: r.get(31)?,
                unit_id: r.get(32)?,
            })
        })
        .transpose()?;
    let axis_values = serde_json::from_str(&r.get::<_, String>(33)?).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(33, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let price_basis: String = r.get(34)?;
    let basis = parse_basis(&price_basis).map_err(bad_rate)?;
    let measure = r.get(35)?;
    let pending: bool = r.get(37)?;
    let cost_override = r.get(42)?;
    let (retail, cost) = RateInputs {
        basis,
        measure,
        pending,
        group_retail: r.get(38)?,
        axis_retail: r.get(39)?,
        retail_override: r.get(40)?,
        group_cost: r.get(41)?,
        cost_override,
    }
    .resolve()
    .map_err(bad_rate)?;
    Ok(Item {
        id: r.get(0)?,
        sku_code: r.get(1)?,
        barcode: r.get(2)?,
        name: r.get(3)?,
        brand: r.get(4)?,
        category: r.get(5)?,
        unit_code: code.clone(),
        unit_label: r.get(7)?,
        unit: code.clone(),
        units_per_pack: None,
        sell_unit: code,
        sell_unit_id: r.get(8)?,
        retail_price_paise: r.get(9)?,
        cost_paise: r.get(10)?,
        promo_price_paise: r.get(11)?,
        label_line1: r.get(12)?,
        label_line2: r.get(13)?,
        primary_location_id: r.get(14)?,
        sub_location_id: r.get(15)?,
        position: r.get(16)?,
        min_stock: r.get(17)?,
        barcode_format: r.get(18)?,
        is_active: r.get(19)?,
        current_qty: r.get(20)?,
        created_at: r.get(21)?,
        updated_at: r.get(22)?,
        brand_id: r.get(23)?,
        category_id: r.get(24)?,
        group_id: r.get(25)?,
        stock_unit_id: r.get(26)?,
        stock_unit_code: r.get(27)?,
        variation_label: r.get(28)?,
        is_default_variation: r.get(29)?,
        dimensions,
        axis_values,
        rates: ItemRateView {
            price_basis,
            measure,
            whole_units_only: r.get(36)?,
            is_unpriced: pending,
            has_catalogue_rate: retail.is_some(),
            catalogue_rate_milli: retail.map(|v| v.rate_milli_paise),
            rate_source: retail.map(|v| v.source.as_str().into()),
            cost_known: Some(cost.is_some()),
            cost_rate_milli: cost.map(|v| v.rate_milli_paise),
            cost_rate_override_milli: cost_override,
        },
    })
}

pub(super) fn read_items(
    c: &Connection,
    suffix: &str,
    params: impl Params,
    role: &Role,
) -> AppResult<Vec<Item>> {
    let mut s = c.prepare(&format!("{} {suffix}", item_select()))?;
    let rows = s.query_map(params, row_to_item)?;
    Ok(rows
        .map(|r| {
            let mut item = r?;
            item.strip_sensitive_for_role(role);
            Ok(item)
        })
        .collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn fetch_item_stripped(c: &Connection, id: i64, role: &Role) -> AppResult<Item> {
    read_items(c, "WHERE i.id=?1", [id], role)?
        .pop()
        .ok_or_else(|| AppError::NotFound("Variation not found".into()))
}

#[derive(Default)]
struct ItemWhere {
    clauses: Vec<String>,
    args: Vec<Box<dyn ToSql>>,
}

impl ItemWhere {
    fn active(&mut self, archived: bool, both: bool, sell_through: bool) {
        if archived {
            self.clauses.push(format!("NOT {ACTIVE}"));
        } else if !both {
            self.clauses
                .push(if sell_through { SELLABLE } else { ACTIVE }.into());
        }
    }

    fn search(&mut self, search: Option<&str>, brand: Option<&str>, category: Option<&str>) {
        if let Some(term) = search.filter(|s| !s.is_empty()) {
            let like = format!("%{term}%");
            self.clauses.push(format!(
                "({NAME} LIKE ? OR i.sku_code LIKE ? OR i.barcode LIKE ?)"
            ));
            for _ in 0..3 {
                self.args.push(Box::new(like.clone()));
            }
        }
        for (pred, value) in [("b.name = ?", brand), ("cat.name = ?", category)] {
            if let Some(value) = value {
                self.clauses.push(pred.into());
                self.args.push(Box::new(value.to_owned()));
            }
        }
    }
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_items(state: State<'_, AppState>, filter: ItemFilter) -> AppResult<Vec<Item>> {
    let user = require_auth("list_items", state.inner())?;
    let mut f = ItemWhere::default();
    f.active(filter.archived_only, filter.include_inactive, true);
    f.search(
        filter.query.as_deref(),
        filter.brand.as_deref(),
        filter.category.as_deref(),
    );
    if filter.low_stock_only {
        f.clauses.push(crate::commands::reports::stock_reorder_sql(
            QTY,
            REORDER_MIN,
        ));
    }
    let mut suffix = String::new();
    if !f.clauses.is_empty() {
        suffix = format!("WHERE {}", f.clauses.join(" AND "));
    }
    suffix.push_str(" ORDER BY name COLLATE NOCASE,i.id LIMIT ?");
    f.args
        .push(Box::new(filter.limit.unwrap_or(500).clamp(1, 500)));
    read(&state, |c| {
        read_items(
            c,
            &suffix,
            rusqlite::params_from_iter(f.args.iter().map(|b| b.as_ref())),
            &user.role,
        )
    })
}

const ITEMS_SORT_WHITELIST: &[&str] = &[
    "name",
    "sku_code",
    "barcode",
    "category",
    "brand",
    "retail_price_paise",
    "cost_paise",
    "current_qty",
    "min_stock",
    "created_at",
    "updated_at",
];

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_list_items_paged(
    state: State<'_, AppState>,
    query: ListQuery,
) -> AppResult<ListPage<Item>> {
    let user = require_auth("cmd_list_items_paged", state.inner())?;
    let mut f = ItemWhere::default();
    let filter_bool = |key| {
        query
            .filters
            .get(key)
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    };
    let filter_str = |key| query.filters.get(key).and_then(|v| v.as_str());
    f.active(
        filter_bool("archived_only"),
        filter_bool("include_inactive"),
        false,
    );
    f.search(
        query.search.as_deref(),
        filter_str("brand"),
        filter_str("category"),
    );
    match filter_str("stock_state") {
        Some("low") => f
            .clauses
            .push(crate::commands::reports::stock_low_sql(QTY, REORDER_MIN)),
        Some("out") => f.clauses.push(format!("{QTY}=0")),
        Some("negative") => f.clauses.push(format!("{QTY}<0")),
        Some("reorder") => f.clauses.push(crate::commands::reports::stock_reorder_sql(
            QTY,
            REORDER_MIN,
        )),
        _ => {}
    }
    let sort = sanitize_sort(query.sort_field.as_deref(), ITEMS_SORT_WHITELIST, "name");
    // Non-owners cannot sort by cost (C1 leak).
    let sort = if !user.is_owner() && sort == "cost_paise" {
        "name"
    } else {
        &sort
    };
    let sort_col = match sort {
        "name" => format!("{NAME} COLLATE NOCASE"),
        "brand" => "b.name COLLATE NOCASE".into(),
        "category" => "cat.name COLLATE NOCASE".into(),
        "current_qty" => QTY.into(),
        "sku_code" | "barcode" => format!("i.{sort} COLLATE NOCASE"),
        _ => format!("i.{sort}"),
    };
    let dir = sanitize_dir(query.sort_dir.as_deref());
    let order = format!(" ORDER BY {sort_col} {dir},i.id LIMIT ? OFFSET ?");
    f.args
        .push(Box::new(query.limit.unwrap_or(25).clamp(1, 100)));
    f.args
        .push(Box::new(query.offset.unwrap_or_default().max(0)));
    read(&state, |c| {
        let where_refs = f.clauses.iter().map(String::as_str).collect::<Vec<_>>();
        let (mut rows, total) = paged_query(
            c,
            &item_select(),
            &format!("SELECT count(*) {ITEM_FROM}"),
            &where_refs,
            &order,
            &f.args,
            row_to_item,
        )?;
        for item in &mut rows {
            item.strip_sensitive_for_role(&user.role);
        }
        Ok(ListPage { rows, total })
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_item(state: State<'_, AppState>, id: i64) -> AppResult<Option<Item>> {
    let user = require_auth("get_item", state.inner())?;
    read(&state, |c| {
        Ok(read_items(c, "WHERE i.id=?1", [id], &user.role)?.pop())
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn lookup_item(state: State<'_, AppState>, code: String) -> AppResult<Option<ItemLookup>> {
    let user = require_auth("lookup_item", state.inner())?;
    read(&state, |c| {
        let Some(item) = read_items(c, &format!(
            "WHERE (i.barcode=?1 OR i.sku_code=?1) AND {SELLABLE} ORDER BY i.barcode=?1 DESC,i.id LIMIT 1"
        ), [code], &user.role)?.pop() else { return Ok(None) };
        Ok(Some(match user.role {
            Role::Owner => ItemLookup::Owner(Box::new(item)),
            Role::Cashier => ItemLookup::Cashier {
                id: item.id,
                sku_code: item.sku_code,
                name: item.name,
                retail_price_paise: item.retail_price_paise,
                sell_unit: item.sell_unit,
                unit: item.unit,
                units_per_pack: item.units_per_pack,
                in_stock: item.current_qty,
            },
            Role::Stocker => {
                let mut s = c.prepare(
                    "SELECT l.name,sb.qty FROM stock_balances sb JOIN locations l ON l.id=sb.location_id
                     WHERE sb.item_id=?1 ORDER BY l.name"
                )?;
                let qty_per_loc = s
                    .query_map([item.id], |r| {
                        Ok(QtyPerLoc {
                            location: r.get(0)?,
                            qty: r.get(1)?,
                        })
                    })?
                    .collect::<rusqlite::Result<_>>()?;
                ItemLookup::Stocker {
                    id: item.id,
                    sku_code: item.sku_code,
                    name: item.name,
                    min_stock: item.min_stock,
                    qty_per_loc,
                }
            }
            Role::Public => {
                return Err(AppError::Unauthorized(
                    "Public role cannot lookup items".into(),
                ))
            }
        }))
    })
}

#[derive(Debug, Serialize)]
pub struct NormalizeResult {
    pub updated: i64,
}

/// Normalise the item names to title-case. Returns the count of rows changed.
#[tauri::command(rename_all = "snake_case")]
pub fn normalize_item_names(state: State<'_, AppState>) -> AppResult<NormalizeResult> {
    let user = require_auth("normalize_item_names", state.inner())?;
    write(&state, |c| {
        let mut updated = 0;
        for (table, field) in [("item_groups", "name"), ("items", "variation_label")] {
            let mut s = c.prepare(&format!(
                "SELECT id,{field} FROM {table} WHERE is_active AND {field}<>''"
            ))?;
            let rows = s
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut update = c.prepare(&format!(
                "UPDATE {table} SET {field}=?2,updated_at=unixepoch()*1000,updated_by=?3 WHERE id=?1"
            ))?;
            for (id, name) in rows {
                let normalized = to_title_case(&name);
                if normalized != name {
                    updated += update.execute(params![id, normalized, user.id])? as i64;
                }
            }
        }
        Ok(NormalizeResult { updated })
    })
}
