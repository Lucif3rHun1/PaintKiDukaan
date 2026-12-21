//! Owner-only catalogue CSV. Each line adds one variation; a failed line leaves
//! no changes. A CSV cannot update an existing variation.
//!
//! Identity: `group_id` (recommended for an existing group) or `name`/`group_name`
//! with optional `brand`. A new group has no axes. To add to an existing axis
//! group, supply `axis_values` (`axis_id:value_id` pairs separated by `;`) and
//! `variation_label`. A name match must identify exactly one active group.
//! A flat row with a matching group name and brand never creates a duplicate.
//! SKU and barcode are minted; any supplied SKU or barcode is rejected.
//!
//! Group fields: `category` (existing active name), `stock_unit`, `sell_unit`
//! (active unit codes), `price_basis` (`per_unit`, `sqft`, `metre`, `kg`),
//! `whole_units_only` (`true`/`false` or `1`/`0`). Existing group fields may
//! be omitted or must match. Flat defaults: `pc`, `per_unit`, no whole-unit
//! flag. Legacy `unit` can supply `sell_unit`; if both are present they must
//! agree. Legacy `units_per_pack` must be 1.
//! For a sheet, set `price_basis=sqft`, `sell_unit=pc` and supply all three
//! `dim_length`, `dim_width`, `dim_unit` (an active length code, e.g. `ft`).
//!
//! Variation fields: `retail_rate_milli`, `cost_rate_milli` (integer
//! milli-paise per stock basis), `promo_price` (rupees), `min_stock` (sell
//! units), `label_line1`, `label_line2`, `primary_location`, `sub_location`,
//! `position`. Legacy `retail_price`/`cost_price` mean rupees per unit and only
//! work on `per_unit` groups. Blank rates do not set an override.
//! `stock` is non-negative in `stock_qty_unit` (stock or sell code, default
//! sell unit). `opening_cost_rate_milli` values stock per sell unit; if omitted,
//! an explicitly supplied row cost is used when its conversion is exact.
//! Without either, stock is an
//! unknown-cost adjustment. Default location is the first active default, then
//! first active location. Header required; quote embedded commas and quotes.
//! Imports over the request limits fail before any row is written.

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use super::item_groups::{
    get_group, insert_variant, parse_basis, store_group, write, Dimensions, GroupData, ItemGroup,
    VariationData,
};
use super::purchases::post_opening_stock;
use super::units::{get_unit, Unit};
use crate::commands::_stock_movements::{insert_stock_movement, StockMovementKind};
use crate::commands::auth::AppState;
use crate::error::{AppError, AppResult};
use crate::session::{require_auth, require_role, Role, User};
use crate::units::pricing::{measure_milli, rounded_basis_qty, validate_qty, PriceBasis};

#[derive(Debug, Clone, Serialize)]
pub struct ImportResult {
    pub total_rows: usize,
    pub created: usize,
    pub skipped: usize,
    pub errors: Vec<ImportRowError>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportRowError {
    pub row: usize,
    pub message: String,
}

fn validation(message: impl Into<String>) -> AppError {
    AppError::Validation(message.into())
}

// Keep these limits in sync with the frontend spreadsheet parser.
const MAX_CSV_BYTES: usize = 10 * 1024 * 1024;
const MAX_CSV_RECORDS: usize = 10_000;
const MAX_CSV_COLUMNS: usize = 64;
const MAX_CSV_CELL_UNITS: usize = 32_767;
const MAX_CSV_TOTAL_UNITS: usize = 8 * 1024 * 1024;

type CsvFields = Result<Vec<String>, &'static str>;

fn count_csv_units(s: &str, cell: &mut usize, total: &mut usize) -> AppResult<()> {
    let units = s.encode_utf16().count();
    *cell = cell
        .checked_add(units)
        .filter(|&n| n <= MAX_CSV_CELL_UNITS)
        .ok_or_else(|| validation("CSV cell exceeds 32,767 UTF-16 code units"))?;
    *total = total
        .checked_add(units)
        .filter(|&n| n <= MAX_CSV_TOTAL_UNITS)
        .ok_or_else(|| validation("CSV cells exceed 8 Mi UTF-16 code units in total"))?;
    Ok(())
}

// shortcut: one physical line per record; upgrade when multiline cells are required.
fn parse_csv_line(mut line: &str, total: &mut usize) -> AppResult<CsvFields> {
    let mut fields = Vec::new();
    // Keep counting after syntax errors so malformed rows cannot bypass limits.
    let mut row_error = None;
    loop {
        if fields.len() == MAX_CSV_COLUMNS {
            return Err(validation("CSV record exceeds 64 columns"));
        }
        let mut units = 0;
        let unpadded = line.trim_start();
        let field = if let Some(mut rest) = unpadded.strip_prefix('"') {
            count_csv_units(&line[..line.len() - unpadded.len()], &mut units, total)?;
            let mut value = String::new();
            loop {
                let Some((text, tail)) = rest.split_once('"') else {
                    count_csv_units(rest, &mut units, total)?;
                    row_error.get_or_insert("Unclosed CSV quote");
                    line = "";
                    break;
                };
                count_csv_units(text, &mut units, total)?;
                value.push_str(text);
                if let Some(escaped) = tail.strip_prefix('"') {
                    count_csv_units("\"", &mut units, total)?;
                    value.push('"');
                    rest = escaped;
                } else {
                    let end = tail.find(',').unwrap_or(tail.len());
                    let suffix = &tail[..end];
                    count_csv_units(suffix, &mut units, total)?;
                    if !suffix.trim().is_empty() {
                        row_error.get_or_insert("Expected a comma after a quoted CSV field");
                    }
                    line = &tail[end..];
                    break;
                }
            }
            value.trim().to_owned()
        } else {
            let end = line.find(',').unwrap_or(line.len());
            let value = &line[..end];
            count_csv_units(value, &mut units, total)?;
            if value.contains('"') {
                row_error.get_or_insert("Unexpected CSV quote");
            }
            line = &line[end..];
            value.trim().to_owned()
        };
        if field.contains('\0') {
            row_error.get_or_insert("CSV fields cannot contain NUL");
        }
        fields.push(field);
        if let Some(rest) = line.strip_prefix(',') {
            line = rest;
        } else {
            return Ok(row_error.map_or(Ok(fields), Err));
        }
    }
}

fn header_map(headers: &[String]) -> AppResult<HashMap<&'static str, usize>> {
    let mut map = HashMap::new();
    for (i, header) in headers.iter().enumerate() {
        let normalized = header
            .split('(')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .replace(' ', "_");
        let key = match normalized.as_str() {
            "name" | "group_name" | "item_name" | "item" => "name",
            "group_id" => "group_id",
            "sku" | "sku_code" => "sku",
            "barcode" | "manufacturer_barcode" | "ean" | "upc" | "gtin" => "barcode",
            "brand" => "brand",
            "category" | "group" => "category",
            "stock_unit" => "stock_unit",
            "sell_unit" | "sell" => "sell_unit",
            "unit" | "unit_code" => "legacy_unit",
            "price_basis" => "price_basis",
            "whole_units_only" => "whole_units_only",
            "units_per_pack" | "pack_size" => "units_per_pack",
            "axis_values" => "axis_values",
            "variation_label" => "variation_label",
            "dim_length" => "dim_length",
            "dim_width" => "dim_width",
            "dim_unit" => "dim_unit",
            "retail_rate_milli" => "retail_rate_milli",
            "cost_rate_milli" => "cost_rate_milli",
            "opening_cost_rate_milli" => "opening_cost_rate_milli",
            "retail_price" | "retail" | "mrp" | "selling_price" | "price" => "retail_price",
            "cost_price" | "cost" | "purchase_price" | "buying_price" => "cost_price",
            "promo_price" | "promo" | "offer_price" => "promo_price",
            "min_stock" | "min_qty" | "reorder_level" | "minimum" => "min_stock",
            "label_line1" | "label1" => "label_line1",
            "label_line2" | "label2" => "label_line2",
            "primary_location" | "location" | "location_name" => "primary_location",
            "sub_location" | "sub" | "rack" => "sub_location",
            "position" | "pos" | "shelf" => "position",
            "stock" | "qty" | "quantity" | "stock_qty" | "current_stock" | "inventory" => "stock",
            "stock_qty_unit" => "stock_qty_unit",
            _ => return Err(validation(format!("Unknown CSV column {}", i + 1))),
        };
        if map.insert(key, i).is_some() {
            return Err(validation(format!("Duplicate CSV column: {key}")));
        }
    }
    if !map.contains_key("name") && !map.contains_key("group_id") {
        return Err(validation("CSV must include name or group_id"));
    }
    Ok(map)
}

struct ParsedImport {
    headers: HashMap<&'static str, usize>,
    rows: Vec<(usize, CsvFields)>,
}

fn parse_import(csv: &str) -> AppResult<ParsedImport> {
    if csv.len() > MAX_CSV_BYTES {
        return Err(validation("CSV exceeds 10 MiB"));
    }
    let mut lines = csv.lines().enumerate();
    let (_, header) = lines
        .next()
        .ok_or_else(|| validation("CSV has no headers"))?;
    let mut total = 0;
    let header =
        parse_csv_line(header.trim_start_matches('\u{feff}'), &mut total)?.map_err(validation)?;
    let headers = header_map(&header)?;
    let mut rows = Vec::new();
    for (count, (index, line)) in lines
        .filter(|(_, line)| !line.trim().is_empty())
        .enumerate()
    {
        if count >= MAX_CSV_RECORDS {
            return Err(validation("CSV exceeds 10,000 data records"));
        }
        let fields = parse_csv_line(line, &mut total)?;
        if matches!(&fields, Ok(cells) if cells.len() == headers.len() && cells.iter().all(|s| s.is_empty()))
        {
            continue;
        }
        rows.push((index + 1, fields));
    }
    if rows.is_empty() {
        return Err(validation("CSV has headers but no data rows"));
    }
    Ok(ParsedImport { headers, rows })
}

/// Parse a decimal rupee amount exactly; reject excess precision instead of
/// truncating the cell. A one-digit fraction denotes tenths of a rupee.
pub fn parse_paise(s: &str) -> Option<i64> {
    let s = s.trim().strip_suffix("/-").unwrap_or(s.trim()).trim();
    let s = ["₹", "Rs.", "Rs", "INR"]
        .iter()
        .find_map(|prefix| s.strip_prefix(*prefix))
        .unwrap_or(s)
        .trim();
    let (negative, s) = s.strip_prefix('-').map_or((false, s), |v| (true, v));
    let (whole, fraction) = s.split_once('.').unwrap_or((s, ""));
    if !valid_grouping(whole) || fraction.len() > 2 || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let whole: i64 = whole.replace(',', "").parse().ok()?;
    let fraction = match fraction.len() {
        0 => 0,
        1 => fraction.parse::<i64>().ok()? * 10,
        _ => fraction.parse().ok()?,
    };
    let amount = whole.checked_mul(100)?.checked_add(fraction)?;
    Some(if negative { -amount } else { amount })
}

fn valid_grouping(whole: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let Some((lead, rest)) = whole.split_once(',') else {
        return digits(whole);
    };
    let valid = |middle| {
        let mut tail = rest.split(',').peekable();
        while let Some(chunk) = tail.next() {
            let count = if tail.peek().is_none() { 3 } else { middle };
            if chunk.len() != count || !digits(chunk) {
                return false;
            }
        }
        true
    };
    lead.len() <= 3 && digits(lead) && (valid(3) || (lead.len() <= 2 && valid(2)))
}

pub const MAX_IMPORT_QTY: f64 = 1_000_000_000.0;

pub fn finite_qty(q: f64) -> bool {
    q.is_finite() && q.abs() <= MAX_IMPORT_QTY
}

pub fn parse_stock_cell(s: &str) -> Option<f64> {
    let s = s.trim();
    let unsigned = s.strip_prefix('-').unwrap_or(s);
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    if !valid_grouping(whole) || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let q: f64 = s.replace(',', "").parse().ok()?;
    finite_qty(q).then_some(q)
}

fn parse_catalogue_qty(s: &str) -> Option<f64> {
    if s.split_once('.')
        .is_some_and(|(_, frac)| frac.trim_end_matches('0').len() > 3)
    {
        return None;
    }
    parse_stock_cell(s)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_import_items_csv(
    state: tauri::State<'_, AppState>,
    csv_data: String,
) -> AppResult<ImportResult> {
    let user = require_auth("cmd_import_items_csv", state.inner())?;
    require_role(&user, &[Role::Owner])?;
    let parsed = parse_import(&csv_data)?;
    drop(csv_data);
    write(&state, |c| import_rows(c, &user, parsed)).map_err(|e| match e {
        AppError::Conflict(_) => AppError::Internal("Import database operation failed".into()),
        other => other,
    })
}

fn import_rows(c: &Connection, user: &User, parsed: ParsedImport) -> AppResult<ImportResult> {
    let ParsedImport { headers, rows } = parsed;
    let mut result = ImportResult {
        total_rows: rows.len(),
        created: 0,
        skipped: 0,
        errors: Vec::new(),
    };
    for (row, fields) in rows {
        c.execute_batch("SAVEPOINT import_row")?;
        let imported = fields.map_err(validation).and_then(|cells| {
            if cells.len() != headers.len() {
                return Err(validation("CSV row does not match the number of columns"));
            }
            import_row(
                c,
                user,
                &Row {
                    cells: &cells,
                    map: &headers,
                },
            )
        });
        match imported {
            Ok(()) => {
                c.execute_batch("RELEASE import_row")?;
                result.created += 1;
            }
            Err(error) => {
                c.execute_batch("ROLLBACK TO import_row; RELEASE import_row")?;
                let message = match error {
                    AppError::Validation(message) => message,
                    AppError::NotFound(message) if message != "row" => message,
                    // SQLite constraints and their trigger text also become Conflict.
                    AppError::Db(_) | AppError::Conflict(_) | AppError::NotFound(_) => {
                        "Database error while importing this row".into()
                    }
                    other => return Err(other),
                };
                result.skipped += 1;
                result.errors.push(ImportRowError { row, message });
            }
        }
    }
    Ok(result)
}

struct Row<'a> {
    cells: &'a [String],
    map: &'a HashMap<&'static str, usize>,
}

impl Row<'_> {
    fn get(&self, key: &str) -> Option<&str> {
        self.map
            .get(key)
            .map(|&i| self.cells[i].as_str())
            .filter(|s| !s.is_empty())
    }

    fn parse<T>(&self, key: &str, f: impl FnOnce(&str) -> Option<T>) -> AppResult<Option<T>> {
        self.get(key)
            .map(|value| f(value).ok_or_else(|| validation(format!("Invalid {key}"))))
            .transpose()
    }

    fn rate(&self, milli: &str, legacy: &str, basis: PriceBasis) -> AppResult<Option<i64>> {
        let rate = self.parse(milli, nonnegative_rate)?;
        let rupees = self.parse(legacy, |s| parse_paise(s).filter(|&n| n >= 0))?;
        match rupees {
            Some(_) if rate.is_some() || basis != PriceBasis::PerUnit => Err(validation(format!(
                "Use {milli} instead of {legacy} for a measured basis, and never supply both"
            ))),
            Some(amount) => amount
                .checked_mul(1000)
                .map(Some)
                .ok_or_else(|| validation(format!("{legacy} is out of range"))),
            None => Ok(rate),
        }
    }
}

fn positive_id(s: &str) -> Option<i64> {
    s.parse().ok().filter(|&id| id > 0)
}

fn nonnegative_rate(s: &str) -> Option<i64> {
    s.parse().ok().filter(|&n| n >= 0)
}

fn unit(c: &Connection, code: &str) -> AppResult<Unit> {
    let code = match code.to_ascii_lowercase().as_str() {
        "pcs" | "unit" => "pc",
        "mtr" => "m",
        _ => code,
    };
    let id = c
        .query_row(
            "SELECT id FROM units WHERE code=?1 COLLATE NOCASE AND is_active AND NOT is_purchase_packaging",
            [code],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| validation("Choose an active measurement or sell unit code"))?;
    get_unit(c, id)
}

fn resolve_group(c: &Connection, user: &User, row: &Row<'_>) -> AppResult<ItemGroup> {
    let raw_name = row.get("name");
    let name = raw_name.map(super::items::to_title_case);
    let brand_name = row.get("brand");
    let category = row
        .get("category")
        .map(|name| {
            c.query_row(
                "SELECT id FROM categories WHERE name=?1 AND is_active",
                [name],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .ok_or_else(|| validation("Choose an existing active category"))
        })
        .transpose()?;
    let stock = row.get("stock_unit").map(|s| unit(c, s)).transpose()?;
    let sell = row.get("sell_unit").map(|s| unit(c, s)).transpose()?;
    let legacy_unit = row.get("legacy_unit").map(|s| unit(c, s)).transpose()?;
    if matches!((&sell, &legacy_unit), (Some(a), Some(b)) if a.id != b.id) {
        return Err(validation("Legacy unit and sell_unit must agree"));
    }
    let sell = sell.or(legacy_unit);
    let basis = row.get("price_basis").map(parse_basis).transpose()?;
    let whole = row.parse("whole_units_only", |s| {
        match s.to_ascii_lowercase().as_str() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        }
    })?;
    let existing = if let Some(id) = row.parse("group_id", positive_id)? {
        let group = get_group(c, id)?;
        if let Some(brand) = brand_name {
            let matches: bool = c.query_row(
                "SELECT EXISTS(SELECT 1 FROM brands WHERE id=?1 AND name=?2 COLLATE NOCASE)",
                params![group.brand_id, brand],
                |r| r.get(0),
            )?;
            if !matches {
                return Err(validation("Brand does not match group_id"));
            }
        }
        Some(group)
    } else {
        let name = name
            .as_deref()
            .ok_or_else(|| validation("Missing group name or group_id"))?;
        let mut stmt = c.prepare_cached(
            "SELECT g.id FROM item_groups g LEFT JOIN brands b ON b.id=g.brand_id
             WHERE (g.name=?1 OR g.name=?2) AND b.name IS ?3 COLLATE NOCASE LIMIT 2",
        )?;
        let matches = stmt
            .query_map(params![name, raw_name, brand_name], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        match matches.as_slice() {
            [] => None,
            [id] => Some(get_group(c, *id)?),
            _ => {
                return Err(validation(
                    "Ambiguous brand and group name; specify group_id",
                ))
            }
        }
    };
    if let Some(group) = existing {
        if !group.is_active {
            return Err(validation("Item group is archived"));
        }
        if raw_name.is_some_and(|s| {
            !s.eq_ignore_ascii_case(&group.name)
                && !name
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(&group.name))
        }) || category.is_some_and(|id| Some(id) != group.category_id)
            || stock.is_some_and(|u| u.id != group.stock_unit_id)
            || sell.is_some_and(|u| u.id != group.sell_unit_id)
            || basis.is_some_and(|b| b.as_str() != group.price_basis)
            || whole.is_some_and(|w| w != group.whole_units_only)
        {
            return Err(validation("Group fields do not match the existing group"));
        }
        return Ok(group);
    }
    if row.get("axis_values").is_some() || row.get("variation_label").is_some() {
        return Err(validation(
            "Axis values and variation label require an existing group with axes",
        ));
    }
    let basis = basis.unwrap_or(PriceBasis::PerUnit);
    let sell = sell.or_else(|| {
        if basis == PriceBasis::PerUnit {
            stock.clone()
        } else {
            None
        }
    });
    let sell = match sell {
        Some(sell) => sell,
        None => unit(
            c,
            match basis {
                PriceBasis::PerUnit | PriceBasis::Sqft => "pc",
                PriceBasis::Metre => "m",
                PriceBasis::Kg => "kg",
            },
        )?,
    };
    let stock = match stock {
        Some(stock) => stock,
        None => match basis {
            PriceBasis::PerUnit => sell.clone(),
            PriceBasis::Sqft => unit(c, "sqft")?,
            PriceBasis::Metre => unit(c, "m")?,
            PriceBasis::Kg => unit(c, "kg")?,
        },
    };
    store_group(
        c,
        None,
        GroupData {
            name,
            brand_id: Some(resolve_brand(c, brand_name)?),
            category_id: Some(category),
            stock_unit_id: Some(stock.id),
            sell_unit_id: Some(sell.id),
            price_basis: Some(basis.as_str().into()),
            whole_units_only: whole,
            ..GroupData::default()
        },
        user,
    )
}

fn import_row(c: &Connection, user: &User, row: &Row<'_>) -> AppResult<()> {
    if row.get("sku").is_some() || row.get("barcode").is_some() {
        return Err(validation(
            "Leave SKU and barcode blank; the shop mints both",
        ));
    }
    if row
        .parse("units_per_pack", parse_stock_cell)?
        .is_some_and(|qty| qty != 1.0)
    {
        return Err(validation(
            "Pack size must be 1; configure purchase packaging separately",
        ));
    }
    let group = resolve_group(c, user, row)?;
    let basis = parse_basis(&group.price_basis)?;
    let pairs = row.parse("axis_values", |s| {
        s.split(';')
            .map(|pair| {
                let (axis, value) = pair.split_once(':')?;
                Some((positive_id(axis.trim())?, positive_id(value.trim())?))
            })
            .collect::<Option<Vec<_>>>()
    })?;
    if pairs.is_some() != row.get("variation_label").is_some() {
        return Err(validation(
            "Supply axis_values and variation_label together",
        ));
    }
    reject_duplicate_variation(c, group.id, pairs.as_deref())?;
    let parse_dimension = |s: &str| parse_stock_cell(s).filter(|&n| n > 0.0);
    let dimensions = match (
        row.parse("dim_length", parse_dimension)?,
        row.parse("dim_width", parse_dimension)?,
        row.get("dim_unit"),
    ) {
        (None, None, None) => None,
        (Some(length), Some(width), Some(code)) => Some(Dimensions {
            length,
            width,
            unit_id: unit(c, code)?.id,
        }),
        _ => {
            return Err(validation(
                "Supply dim_length, dim_width and dim_unit together",
            ))
        }
    };
    let sell = get_unit(c, group.sell_unit_id)?;
    let min = row
        .parse("min_stock", parse_catalogue_qty)?
        .unwrap_or_default();
    if min < 0.0 || !fits_precision(min, sell.quantity_precision) {
        return Err(validation(
            "min_stock exceeds sell unit precision or is negative",
        ));
    }
    let qty = row.parse("stock", parse_catalogue_qty)?.unwrap_or_default();
    if qty < 0.0 {
        return Err(validation("Initial stock cannot be negative"));
    }
    let opening = row.parse("opening_cost_rate_milli", nonnegative_rate)?;
    let cost = row.rate("cost_rate_milli", "cost_price", basis)?;
    if qty == 0.0 && (opening.is_some() || row.get("stock_qty_unit").is_some()) {
        return Err(validation(
            "Opening valuation and quantity unit require positive stock",
        ));
    }
    let primary = resolve_primary_location(c, row.get("primary_location"))?;
    let position = row.get("position");
    let sub = match row.get("sub_location") {
        None => None,
        Some(name) => resolve_sub_location(
            c,
            primary.ok_or_else(|| validation("Choose an active location"))?,
            Some(name),
            position,
        )?,
    };
    let id = insert_variant(
        c,
        &group,
        VariationData {
            variation_label: row.get("variation_label").map(str::to_owned),
            axis_values: pairs,
            dimensions: dimensions.map(Some),
            retail_rate_override_milli: row
                .rate("retail_rate_milli", "retail_price", basis)?
                .map(Some),
            cost_rate_override_milli: cost.map(Some),
            promo_price_paise: row
                .parse("promo_price", |s| parse_paise(s).filter(|&n| n >= 0))?
                .map(Some),
            label_line1: row.get("label_line1").map(|s| Some(s.into())),
            label_line2: row.get("label_line2").map(|s| Some(s.into())),
            primary_location_id: primary.map(Some),
            sub_location_id: sub.map(Some),
            position: position.map(|s| Some(s.into())),
            min_stock: Some(min),
            ..VariationData::default()
        },
        user,
    )?;
    if qty > 0.0 {
        let location =
            primary.ok_or_else(|| validation("Positive stock requires an active location"))?;
        let stock = get_unit(c, group.stock_unit_id)?;
        let entered = row.get("stock_qty_unit").map(|s| unit(c, s)).transpose()?;
        let entered = entered.as_ref().unwrap_or(&sell);
        let measure = c.query_row("SELECT measure FROM items WHERE id=?1", [id], |r| r.get(0))?;
        if entered.id != stock.id && entered.id != sell.id {
            return Err(validation(
                "Stock quantity unit must be the group stock or sell unit",
            ));
        }
        let opening = match (opening, cost, measure) {
            (Some(rate), _, _) | (None, Some(rate), None) => Some(rate),
            (None, Some(rate), Some(factor)) => {
                let scaled = i128::from(rate) * i128::from(measure_milli(factor)?);
                if scaled % 1000 != 0 {
                    return Err(validation("Specify opening_cost_rate_milli per sell unit; the basis cost does not convert exactly"));
                }
                Some(
                    i64::try_from(scaled / 1000)
                        .map_err(|_| validation("Opening cost is out of range"))?,
                )
            }
            (None, None, _) => None,
        };
        if opening.is_some() {
            post_opening_stock(c, user, id, location, qty, entered.id, opening)?;
        } else {
            let basis_qty = stock_quantity(qty, entered, &sell, &stock, &group, measure)?;
            insert_stock_movement(
                c,
                id,
                location,
                basis_qty,
                StockMovementKind::Adjustment,
                None,
                Some("CSV import: opening stock without known cost"),
                chrono::Utc::now().timestamp_millis(),
                user.id,
            )?;
        }
    }
    Ok(())
}

fn reject_duplicate_variation(
    c: &Connection,
    group_id: i64,
    pairs: Option<&[(i64, i64)]>,
) -> AppResult<()> {
    let Some(pairs) = pairs else {
        let exists: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM items WHERE group_id=?1 AND is_default_variation=1)",
            [group_id],
            |r| r.get(0),
        )?;
        return if exists {
            Err(validation(
                "Duplicate default variation: this group already has one",
            ))
        } else {
            Ok(())
        };
    };
    let selection = serde_json::to_string(pairs)
        .map_err(|_| AppError::Internal("Cannot encode the variation combination".into()))?;
    let existing: Option<String> = c
        .query_row(
            "SELECT variation_label FROM items WHERE group_id=?1 AND combination_key = (
             SELECT json_group_array(json(pair)) FROM (
                 SELECT p.value AS pair FROM json_each(?2) p
                 LEFT JOIN item_group_axes a ON a.id=json_extract(p.value,'$[0]') AND a.group_id=?1
                 ORDER BY a.position
             )
         )",
            params![group_id, selection],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(label) = existing {
        return Err(validation(format!(
            "Duplicate variation combination: {label}"
        )));
    }
    Ok(())
}

fn fits_precision(qty: f64, precision: i64) -> bool {
    let scale = if precision == 0 { 1.0 } else { 1000.0 };
    qty == (qty * scale).round() / scale
}

fn stock_quantity(
    qty: f64,
    entered: &Unit,
    sell: &Unit,
    stock: &Unit,
    group: &ItemGroup,
    measure: Option<f64>,
) -> AppResult<f64> {
    let basis = parse_basis(&group.price_basis)?;
    let whole = group.whole_units_only
        || basis == PriceBasis::PerUnit
        || (basis == PriceBasis::Sqft && sell.code == "pc");
    let scale = measure.unwrap_or(1.0);
    if !fits_precision(qty, entered.quantity_precision) {
        return Err(validation("Stock exceeds the entered unit's precision"));
    }
    let round3 = |n: f64| (n * 1000.0).round() / 1000.0;
    let (pieces, canonical) = if entered.id == sell.id {
        (qty, rounded_basis_qty(qty, scale))
    } else {
        let pieces = qty / scale;
        let pieces = if whole {
            pieces.round()
        } else {
            round3(pieces)
        };
        let canonical = rounded_basis_qty(pieces, scale);
        if (canonical - qty).abs() > 0.0005 {
            return Err(validation(
                "Stock quantity does not match the variation's conversion",
            ));
        }
        (pieces, canonical)
    };
    if !finite_qty(canonical)
        || !finite_qty(pieces)
        || !fits_precision(canonical, stock.quantity_precision)
    {
        return Err(validation(
            "Converted stock exceeds the stock unit's precision or range",
        ));
    }
    let precision = match sell.quantity_precision {
        0 => 0,
        3 => 3,
        _ => return Err(validation("Sell unit precision must be 0 or 3")),
    };
    validate_qty(basis, whole, pieces, canonical, measure, precision)?;
    Ok(canonical)
}

fn resolve_primary_location(c: &Connection, name: Option<&str>) -> AppResult<Option<i64>> {
    let id = c
        .query_row(
            "SELECT id FROM locations WHERE is_active AND (?1 IS NULL OR name=?1 COLLATE NOCASE)
         ORDER BY is_default DESC,id LIMIT 1",
            [name],
            |r| r.get(0),
        )
        .optional()?;
    if name.is_some() && id.is_none() {
        return Err(validation("Primary location does not exist or is inactive"));
    }
    Ok(id)
}

fn resolve_sub_location(
    c: &Connection,
    parent: i64,
    name: Option<&str>,
    position: Option<&str>,
) -> AppResult<Option<i64>> {
    let Some(name) = name else { return Ok(None) };
    let position = position.ok_or_else(|| validation("sub_location requires a position"))?;
    if let Some(id) = c.query_row(
        "SELECT id FROM sub_locations WHERE name=?1 COLLATE NOCASE AND location_id=?2 AND is_active",
        params![name, parent], |r| r.get(0),
    ).optional()? {
        return Ok(Some(id));
    }
    c.execute(
        "INSERT INTO sub_locations (location_id,name,position,created_at,updated_at)
         VALUES (?1,?2,?3,unixepoch()*1000,unixepoch()*1000)",
        params![parent, name, position],
    )?;
    Ok(Some(c.last_insert_rowid()))
}

fn resolve_brand(c: &Connection, name: Option<&str>) -> AppResult<Option<i64>> {
    let Some(name) = name else { return Ok(None) };
    if let Some((id, active)) = c
        .query_row(
            "SELECT id,is_active FROM brands WHERE name=?1 COLLATE NOCASE ORDER BY is_active DESC,id LIMIT 1",
            [name],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?)),
        )
        .optional()?
    {
        if !active {
            return Err(validation("Choose an active brand"));
        }
        return Ok(Some(id));
    }
    let prefix = super::items::make_name_abbreviation(name);
    if prefix.is_empty() {
        return Err(validation("Cannot derive a brand prefix"));
    }
    if c.query_row(
        "SELECT EXISTS(SELECT 1 FROM brands WHERE prefix=?1 COLLATE NOCASE AND is_active)",
        [&prefix],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(validation(
            "Derived brand prefix is already owned by another brand",
        ));
    }
    c.execute(
        "INSERT INTO brands (name,prefix,created_at,updated_at)
         VALUES (?1,?2,unixepoch()*1000,unixepoch()*1000)",
        params![name, prefix],
    )?;
    let id = c.last_insert_rowid();
    c.execute(
        "INSERT INTO brand_sequences (brand_id,prefix,next_seq,padding,updated_at)
         VALUES (?1,?2,1,4,unixepoch()*1000)",
        params![id, prefix],
    )?;
    Ok(Some(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use tauri::Manager;

    fn fixture() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.with_raw(|c| {
            c.execute_batch(
                "INSERT INTO users(id,name,role,pin_salt,pin_verifier,created_at,updated_at)
               VALUES (1,'Owner','owner',x'01',x'02',0,0),(2,'Cashier','cashier',x'01',x'02',0,0);
             INSERT INTO locations(id,name,is_default,created_at,updated_at)
               VALUES (1,'Overflow',0,0,0),(2,'MainShop',1,0,0);",
            )
        })
        .unwrap();
        db
    }

    fn owner() -> User {
        User {
            id: 1,
            name: "Owner".into(),
            role: Role::Owner,
        }
    }

    fn import(db: &Db, csv: &str) -> ImportResult {
        let parsed = parse_import(csv).unwrap();
        db.with_tx(|c| import_rows(c, &owner(), parsed)).unwrap()
    }

    #[test]
    fn csv_byte_and_record_limits_accept_exact_boundaries() {
        let mut csv = "name\nBrush\n".to_owned();
        csv.push_str(&" ".repeat(MAX_CSV_BYTES - csv.len()));
        assert_eq!(parse_import(&csv).unwrap().rows.len(), 1);
        csv.push(' ');
        assert!(
            matches!(parse_import(&csv), Err(AppError::Validation(message)) if message == "CSV exceeds 10 MiB")
        );

        let mut csv = "name,label_line1\nBrush,\n\n".to_owned();
        csv.push_str(&",\n".repeat(MAX_CSV_RECORDS - 2));
        csv.push_str("\"unclosed\n");
        let parsed = parse_import(&csv).unwrap();
        assert_eq!(parsed.rows.len(), 2);
        assert_eq!(
            parsed.rows[1],
            (MAX_CSV_RECORDS + 2, Err("Unclosed CSV quote"))
        );
        csv.push_str(",\n");
        assert!(
            matches!(parse_import(&csv), Err(AppError::Validation(message)) if message == "CSV exceeds 10,000 data records")
        );
    }

    #[test]
    fn csv_counts_columns_and_decoded_utf16_before_trimming() {
        let mut total = 0;
        let columns = ",".repeat(MAX_CSV_COLUMNS - 1);
        assert_eq!(
            parse_csv_line(&columns, &mut total).unwrap().unwrap().len(),
            MAX_CSV_COLUMNS
        );
        assert!(
            matches!(parse_import(&format!("name,{}\nBrush", columns)), Err(AppError::Validation(message)) if message == "CSV record exceeds 64 columns")
        );
        assert!(
            matches!(parse_import(&format!("name\nBrush\nbad\"quote,{}", columns)), Err(AppError::Validation(message)) if message == "CSV record exceeds 64 columns")
        );

        let cell = "😀".repeat((MAX_CSV_CELL_UNITS - 1) / 2);
        let mut csv = format!("name,label_line1\nBrush,\"{cell}\"\"\"");
        let parsed = parse_import(&csv).unwrap();
        assert_eq!(
            parsed.rows[0].1.as_ref().unwrap()[1].encode_utf16().count(),
            MAX_CSV_CELL_UNITS
        );
        csv.push(' ');
        assert!(
            matches!(parse_import(&csv), Err(AppError::Validation(message)) if message == "CSV cell exceeds 32,767 UTF-16 code units")
        );
        assert!(matches!(
            parse_import(&format!("name,label_line1\nBrush,\n\"{cell}😀\nRoller,")),
            Err(AppError::Validation(message)) if message == "CSV cell exceeds 32,767 UTF-16 code units"
        ));
    }

    #[test]
    fn csv_total_cell_budget_includes_header_and_invalid_rows() {
        let mut csv = "name\n".to_owned();
        let remaining = MAX_CSV_TOTAL_UNITS - "name".len();
        let row = "x".repeat(MAX_CSV_CELL_UNITS - 1) + "\"\n";
        csv.push_str(&row.repeat(remaining / MAX_CSV_CELL_UNITS));
        csv.push_str(&"x".repeat(remaining % MAX_CSV_CELL_UNITS));
        assert!(parse_import(&csv).is_ok());
        csv.push('x');
        assert!(
            matches!(parse_import(&csv), Err(AppError::Validation(message)) if message == "CSV cells exceed 8 Mi UTF-16 code units in total")
        );
    }

    #[test]
    fn csv_quote_bom_crlf_and_multiline_errors_keep_physical_row_numbers() {
        let parsed = parse_import(
            "\u{feff}name,label_line1\r\n\"Brush, \"\"wide\"\"\",Label\r\n\r\n\"Bad\r\nquote\",Label\r\nRoller,Tag\r\n",
        )
        .unwrap();
        assert_eq!(
            parsed.rows[0],
            (2, Ok(vec!["Brush, \"wide\"".into(), "Label".into()]))
        );
        assert_eq!(parsed.rows[1], (4, Err("Unclosed CSV quote")));
        assert_eq!(parsed.rows[2], (5, Err("Unexpected CSV quote")));
        assert_eq!(parsed.rows[3], (6, Ok(vec!["Roller".into(), "Tag".into()])));
    }

    #[test]
    fn over_limit_ipc_rejects_valid_prefix_before_any_write() {
        let app = tauri::test::mock_app();
        let state = AppState::default();
        *state.db.lock().unwrap() = Some(fixture());
        *state.session.lock().unwrap() = Some(super::super::auth::User {
            id: 1,
            name: "Owner".into(),
            role: "owner".into(),
            is_active: true,
        });
        app.manage(state);
        let total_changes = || {
            app.state::<AppState>()
                .db
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .with_raw(|c| {
                    c.query_row("SELECT total_changes()", [], |r| r.get::<_, i64>(0))
                        .unwrap()
                })
        };
        let before = total_changes();
        let csv = format!(
            "name,label_line1\nBrush,\n{}",
            ",\n".repeat(MAX_CSV_RECORDS)
        );
        assert!(
            matches!(cmd_import_items_csv(app.state(), csv), Err(AppError::Validation(message)) if message == "CSV exceeds 10,000 data records")
        );
        assert_eq!(total_changes(), before, "even rolled-back writes count");
    }

    #[test]
    fn location_lookup_and_sub_location_creation() {
        let db = fixture();
        db.with_tx(|c| {
            assert_eq!(resolve_primary_location(c, Some("overflow"))?, Some(1));
            assert_eq!(resolve_primary_location(c, None)?, Some(2));
            assert!(resolve_primary_location(c, Some("Unknown")).is_err());
            assert!(resolve_sub_location(c, 2, Some("Rack"), None).is_err());
            let id = resolve_sub_location(c, 2, Some("Rack"), Some("A1"))?;
            assert!(id.is_some());
            assert_eq!(resolve_sub_location(c, 2, Some("rack"), Some("A2"))?, id);
            assert_ne!(resolve_sub_location(c, 1, Some("Rack"), Some("A1"))?, id);
            Ok::<_, AppError>(())
        })
        .unwrap();
    }

    #[test]
    fn brand_resolution_reuses_active_brand_and_rejects_prefix_collision() {
        let db = fixture();
        db.with_tx(|c| {
            assert!(resolve_brand(c, Some("Berger Paints"))?.is_some());
            let id = resolve_brand(c, Some("Foo Bar"))?.unwrap();
            let prefix: String =
                c.query_row("SELECT prefix FROM brands WHERE id=?1", [id], |r| r.get(0))?;
            assert_eq!(prefix, "FOOB");
            assert_eq!(resolve_brand(c, Some("foo bar"))?, Some(id));
            assert!(resolve_brand(c, Some("Foo Box"))
                .unwrap_err()
                .to_string()
                .contains("already owned"));
            Ok::<_, AppError>(())
        })
        .unwrap();
    }

    #[test]
    fn money_and_stock_cells_reject_inexact_or_invalid_values() {
        assert_eq!(parse_paise("100.5–200"), None);
        assert_eq!(parse_paise("250.5°"), None);
        assert_eq!(parse_paise("12.9€5"), None);
        assert_eq!(parse_paise("250.50"), Some(25_050));
        assert_eq!(parse_paise("250.5"), Some(25_050));
        assert_eq!(parse_paise("0.001"), None);
        assert_eq!(parse_paise("12,34,567.10"), Some(123_456_710));
        assert_eq!(parse_paise("12,3"), None);
        assert_eq!(parse_stock_cell("1,250"), Some(1250.0));
        assert_eq!(parse_stock_cell(" 0 "), Some(0.0));
        assert_eq!(parse_stock_cell("-5"), Some(-5.0));
        assert_eq!(parse_stock_cell("inf"), None);
        assert_eq!(parse_stock_cell("abc"), None);
    }

    #[test]
    fn owner_only_command() {
        let db = fixture();
        let app = tauri::test::mock_app();
        let state = AppState::default();
        *state.db.lock().unwrap() = Some(db);
        app.manage(state);
        let state = app.state::<AppState>();
        let csv = "name\nBrush";
        assert!(matches!(
            cmd_import_items_csv(app.state(), csv.into()),
            Err(AppError::Unauthorized(_))
        ));
        for role in ["cashier", "stocker", "owner"] {
            *state.session.lock().unwrap() = Some(super::super::auth::User {
                id: if role == "owner" { 1 } else { 2 },
                name: role.into(),
                role: role.into(),
                is_active: true,
            });
            let result = cmd_import_items_csv(app.state(), csv.into());
            if role == "owner" {
                assert_eq!(result.unwrap().created, 1);
            } else {
                assert!(
                    matches!(result, Err(AppError::Unauthorized(ref msg)) if msg.contains("insufficient role"))
                );
            }
        }
    }

    #[test]
    fn row_savepoint_preserves_successes_and_classifies_known_and_unknown_stock() {
        let db = fixture();
        let result = import(
            &db,
            "\u{feff}name,unit,stock,cost_price,brand,sub_location,position,sku
\"Wide, \"\"soft\"\" brush\",pcs,2,,,,,

Scrap,pc,1.2,,Temporary Brand,Tmp Rack,A1,
Dry Brush,pc,2,0.5,,,,
Supplier stock,pc,1,,,,,FOREIGN-0123
\"Broken,pc,1,,,,
Short,pc
Wide Brush,pc,1.1234,,,,,",
        );
        assert_eq!(
            (result.total_rows, result.created, result.skipped),
            (7, 2, 5)
        );
        assert_eq!(
            result.errors.iter().map(|r| r.row).collect::<Vec<_>>(),
            [4, 6, 7, 8, 9],
        );
        db.with_raw(|c| {
            let mut stmt = c.prepare(
                "SELECT g.name,m.ref_kind,bu.code,sb.qty,i.retail_rate_override_milli,
                        i.cost_rate_override_milli,i.sku_code=i.barcode,sb.location_id
                 FROM items i JOIN item_groups g ON g.id=i.group_id
                 JOIN stock_balances sb ON sb.item_id=i.id JOIN stock_movements m ON m.id=sb.last_movement_id
                 JOIN units bu ON bu.id=m.basis_unit_id ORDER BY i.id",
            ).unwrap();
            let rows = stmt.query_map([], |r| Ok((
                r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, f64>(3)?,
                r.get::<_, Option<i64>>(4)?, r.get::<_, Option<i64>>(5)?, r.get::<_, bool>(6)?, r.get::<_, i64>(7)?,
            ))).unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap();
            assert_eq!(rows[0], ("Wide, \"soft\" Brush".into(), "adjustment".into(), "pc".into(), 2.0, None, None, true, 2));
            assert_eq!(rows[1], ("Dry Brush".into(), "purchase".into(), "pc".into(), 2.0, None, Some(50_000), true, 2));
            let known: (String, bool, i64) = c.query_row(
                "SELECT p.receipt_kind,pi.cost_known,pi.gross_paise
                 FROM purchases p JOIN purchase_items pi ON pi.purchase_id=p.id WHERE p.status='finalized'",
                [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            ).unwrap();
            assert_eq!(known, ("opening".into(), true, 100));
            assert_eq!(c.query_row("SELECT count(*) FROM item_groups", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
            assert_eq!(c.query_row("SELECT count(*) FROM brands WHERE name='Temporary Brand'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
            assert_eq!(c.query_row("SELECT count(*) FROM sub_locations", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        });
    }

    #[test]
    fn existing_axis_import_derives_32_sqft_and_rejects_duplicate_or_mismatched_stock() {
        let db = fixture();
        db.with_tx(|c| {
            let group = store_group(
                c,
                None,
                GroupData {
                    name: Some("Plywood".into()),
                    stock_unit_id: Some(unit(c, "sqft")?.id),
                    sell_unit_id: Some(unit(c, "pc")?.id),
                    price_basis: Some("sqft".into()),
                    whole_units_only: Some(true),
                    ..GroupData::default()
                },
                &owner(),
            )?;
            assert_eq!(group.id, 1);
            c.execute_batch(
                "INSERT INTO item_group_axes(id,group_id,position,name,created_at,updated_at)
                   VALUES (10,1,1,'Thickness',0,0),(11,1,2,'Size',0,0);
                 INSERT INTO item_group_axis_values(id,axis_id,value,created_at,updated_at)
                   VALUES (20,10,'18mm',0,0),(21,11,'8x4',0,0),(22,10,'12mm',0,0);",
            )?;
            Ok::<_, AppError>(())
        })
        .unwrap();
        let result = import(&db, "group_id,axis_values,variation_label,dim_length,dim_width,dim_unit,stock,stock_qty_unit,min_stock,retail_rate_milli
1,11:21;10:20,18mm 8x4,8,4,ft,2,pcs,1,2500000
1,10:20;11:21,Duplicate,8,4,ft,,,,
1,10:22;11:21,Bad conversion,8,4,ft,63,sqft,,
1,10:22;11:21,12mm 8x4,8,4,ft,32,sqft,,");
        assert_eq!((result.created, result.skipped), (2, 2));
        assert_eq!(result.errors[0].row, 3);
        assert_eq!(
            result.errors[0].message,
            "Duplicate variation combination: 18mm 8x4"
        );
        assert!(result.errors[1].message.contains("conversion"));
        db.with_raw(|c| {
            let row: (String, f64, f64, f64, i64, i64) = c.query_row(
                "SELECT i.combination_key,i.measure,sb.qty,i.min_stock,i.retail_price_paise,
                        (SELECT count(*) FROM item_variation_values WHERE item_id=i.id)
                 FROM items i JOIN stock_balances sb ON sb.item_id=i.id WHERE i.variation_label='18mm 8x4'",
                [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            ).unwrap();
            assert_eq!(row, ("[[10,20],[11,21]]".into(), 32.0, 64.0, 1.0, 80_000, 2));
        });
    }

    #[test]
    fn duplicate_default_and_sqlite_trigger_errors_are_safe_row_failures() {
        let db = fixture();
        assert_eq!(import(&db, "name\nBrush").created, 1);
        db.with_raw(|c| {
            c.execute_batch(
                "CREATE TRIGGER test_import_error BEFORE INSERT ON items
             WHEN (SELECT name FROM item_groups WHERE id=NEW.group_id)='Db Fail'
             BEGIN SELECT RAISE(ABORT,'private sqlite detail'); END;",
            )
        })
        .unwrap();
        let result = import(&db, "group_id,name\n1,\n,Brush\n,Db Fail\n,Roller");
        assert_eq!((result.created, result.skipped), (1, 3));
        assert_eq!(result.errors[0].row, 2);
        assert_eq!(
            result.errors[0].message,
            "Duplicate default variation: this group already has one"
        );
        assert_eq!(result.errors[1].row, 3);
        assert_eq!(
            result.errors[1].message,
            "Duplicate default variation: this group already has one"
        );
        assert_eq!(result.errors[2].row, 4);
        assert_eq!(
            result.errors[2].message,
            "Database error while importing this row"
        );
        let count = db
            .with_raw(|c| {
                c.query_row("SELECT count(*) FROM item_groups", [], |r| {
                    r.get::<_, i64>(0)
                })
            })
            .unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn rejects_ambiguous_group_and_bad_headers() {
        let db = fixture();
        assert_eq!(import(&db, "name\nBrush\nBrush").created, 1);
        db.with_raw(|c| c.execute(
            "INSERT INTO item_groups(name,stock_unit_id,sell_unit_id,price_basis,created_at,updated_at)
             SELECT name,stock_unit_id,sell_unit_id,price_basis,0,0 FROM item_groups WHERE id=1",
            [],
        )).unwrap();
        let row = import(&db, "name\nBrush");
        assert!(row.errors[0].message.contains("Ambiguous"));
        for header in [
            "name,group_name",
            "name,\"stock",
            "name,typo",
            "name,,stock",
        ] {
            let csv = format!("{header}\nTest,1");
            assert!(matches!(parse_import(&csv), Err(AppError::Validation(_))));
        }
    }
}
