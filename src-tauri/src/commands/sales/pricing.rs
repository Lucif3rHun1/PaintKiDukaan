use super::helpers::SaleError;
use crate::commands::auth::AppState;
use crate::commands::item_groups::{parse_basis, AXIS_RATE};
use crate::commands::units::{get_unit, Unit};
use crate::error::{AppError, AppResult};
use crate::session::{require_auth, require_role, Role};
use crate::units::pricing::{
    price_line, resolve_optional_rate, validate_qty, PriceBasis, RateBasis, RateSource, SAFE_MAX,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

pub(super) fn invalid(msg: impl Into<String>) -> SaleError {
    SaleError::Input(AppError::Validation(msg.into()))
}

pub(super) fn mode(value: &str) -> Result<RateBasis, SaleError> {
    match value {
        "per_basis" => Ok(RateBasis::PerBasis),
        "per_piece" => Ok(RateBasis::PerPiece),
        _ => Err(invalid("Choose a valid rate mode")),
    }
}

#[derive(Clone)]
pub(super) struct Rate {
    pub milli: i64,
    pub mode: RateBasis,
    pub source: String,
    pub reference: Option<i64>,
}

impl Rate {
    pub fn new(milli: i64, mode: RateBasis, source: RateSource) -> Self {
        Self {
            milli,
            mode,
            source: source.as_str().into(),
            reference: None,
        }
    }

    pub fn gross(&self, qty: &Quantity) -> Result<i64, SaleError> {
        price_line(self.mode, qty.pieces, qty.basis, self.milli).map_err(SaleError::Input)
    }
}

pub(super) struct Catalogue {
    pub name: String,
    pub shape: Shape,
    pub retail: Option<Rate>,
}

#[derive(Clone)]
pub(super) struct Shape {
    pub basis: PriceBasis,
    pub stock: Unit,
    pub sell: Unit,
    pub measure: Option<f64>,
    pub whole: bool,
}

pub(super) fn catalogue(c: &Connection, id: i64) -> Result<Catalogue, SaleError> {
    let (basis, stock, sell, measure, whole, pending, group, axis, variation, name) = c.query_row(
        &format!("SELECT g.price_basis,g.stock_unit_id,g.sell_unit_id,i.measure,g.whole_units_only,
                  i.is_unpriced,g.retail_rate_milli,{AXIS_RATE},i.retail_rate_override_milli,
                  COALESCE(b.name || ' · ', '') || g.name ||
                   CASE WHEN i.is_default_variation OR i.variation_label='' THEN '' ELSE ' · ' || i.variation_label END
                  FROM items i JOIN item_groups g ON g.id=i.group_id LEFT JOIN brands b ON b.id=g.brand_id
                  WHERE i.id=?1"),
        [id],
        |r| Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get::<_, bool>(4)?,
                r.get::<_, bool>(5)?, r.get::<_,Option<i64>>(6)?,r.get::<_,Option<i64>>(7)?,
                r.get::<_,Option<i64>>(8)?,r.get(9)?)),
    ).optional()?.ok_or_else(|| SaleError::Input(AppError::NotFound("Variation not found".into())))?;
    let basis = parse_basis(&basis).map_err(SaleError::Input)?;
    let stock = get_unit(c, stock).map_err(SaleError::Input)?;
    let sell = get_unit(c, sell).map_err(SaleError::Input)?;
    let whole =
        whole || basis == PriceBasis::PerUnit || (basis == PriceBasis::Sqft && sell.code == "pc");
    let retail = resolve_optional_rate(
        basis,
        group.filter(|_| !pending),
        axis.filter(|_| !pending),
        variation.filter(|_| !pending),
        measure,
    )
    .map_err(SaleError::Input)?
    .map(|r| Rate::new(r.rate_milli_paise, RateBasis::PerBasis, r.source));
    Ok(Catalogue {
        name,
        shape: Shape {
            basis,
            stock,
            sell,
            measure,
            whole,
        },
        retail,
    })
}

#[derive(Clone)]
pub(super) struct Quantity {
    pub entered: f64,
    pub basis: f64,
    pub pieces: f64,
}

pub(crate) fn qty_milli(qty: f64) -> Option<i64> {
    let milli = (qty * 1000.0).round();
    ((0.0..=SAFE_MAX).contains(&milli) && (qty - milli / 1000.0).abs() <= 1e-9)
        .then_some(milli as i64)
}

fn on_grid(qty: f64, precision: i64) -> bool {
    match precision {
        0 => qty.fract() == 0.0,
        3 => qty_milli(qty).is_some_and(|q| q > 0),
        _ => false,
    }
}

pub(super) fn quantity(
    entered: f64,
    unit: &Unit,
    shape: Option<&Shape>,
) -> Result<Quantity, SaleError> {
    if !(entered > 0.0 && entered <= SAFE_MAX / 1000.0 && on_grid(entered, unit.quantity_precision))
    {
        return Err(invalid(
            "Quantity must be positive and match the entered unit's precision",
        ));
    }
    let Some(shape) = shape else {
        return Ok(Quantity {
            entered,
            basis: entered,
            pieces: entered,
        });
    };
    let factor = shape.measure.unwrap_or(1.0);
    let round3 = |n: f64| (n * 1000.0).round() / 1000.0;
    let (pieces, basis) = if unit.id == shape.sell.id {
        (entered, round3(entered * factor))
    } else {
        if shape.basis == PriceBasis::PerUnit
            || unit.base_code != shape.stock.base_code
            || unit.dimension_class != shape.stock.dimension_class
        {
            return Err(invalid("Entered unit does not match the variation"));
        }
        let entered_factor = unit
            .factor_to_base
            .ok_or_else(|| invalid("Unit has no conversion"))?;
        let stock_factor = shape
            .stock
            .factor_to_base
            .ok_or_else(|| invalid("Stock unit has no conversion"))?;
        let exact = entered * entered_factor / stock_factor;
        let pieces = exact / factor;
        let pieces = if shape.whole {
            pieces.round()
        } else {
            round3(pieces)
        };
        let basis = round3(pieces * factor);
        if (basis - exact).abs() > 0.0005 {
            return Err(invalid(
                "Entered quantity does not match the variation's measurement",
            ));
        }
        (pieces, basis)
    };
    if !on_grid(basis, shape.stock.quantity_precision)
        || !on_grid(pieces, shape.sell.quantity_precision)
        || qty_milli(basis).unwrap_or(0) <= 0
    {
        return Err(invalid(
            "Quantity cannot be stored at the variation's stock precision",
        ));
    }
    validate_qty(
        shape.basis,
        shape.whole,
        pieces,
        basis,
        shape.measure,
        shape.sell.quantity_precision as u8,
    )
    .map_err(SaleError::Input)?;
    Ok(Quantity {
        entered,
        basis,
        pieces,
    })
}

pub(super) fn entered_unit(c: &Connection, id: Option<i64>, code: &str) -> Result<Unit, SaleError> {
    let id = match id {
        Some(id) => id,
        None => c
            .query_row("SELECT id FROM units WHERE code=?1", [code], |r| r.get(0))
            .optional()?
            .ok_or_else(|| invalid("Choose a known sale unit"))?,
    };
    let unit = get_unit(c, id).map_err(SaleError::Input)?;
    if !unit.is_active
        || !unit.is_sellable
        || unit.is_purchase_packaging
        || (!code.is_empty() && unit.code != code)
    {
        return Err(invalid(
            "Choose an active sale unit matching the entered unit",
        ));
    }
    Ok(unit)
}

pub(super) fn suggested(
    c: &Connection,
    item_id: i64,
    customer_id: Option<i64>,
    cat: &Catalogue,
) -> Result<Option<Rate>, SaleError> {
    let Some(customer) = customer_id else {
        return Ok(cat.retail.clone());
    };
    let mut stmt = c.prepare(
        "SELECT si.id,si.net_paise,si.basis_qty,rl.basis_qty,rl.refund_total_paise,
                rl.basis_unit_id=si.basis_unit_id AND rl.measure IS si.measure
         FROM sales s JOIN sale_items si ON si.sale_id=s.id
         LEFT JOIN sale_return_lines rl ON rl.sale_item_id=si.id
         WHERE s.customer_id=?1 AND si.item_id=?2 AND s.status='final' AND si.kind='item'
           AND si.basis_unit_id=?3 AND si.measure IS ?4 AND si.net_paise<=?5
           AND si.net_paise=max(0, si.gross_paise-si.line_discount_paise)-si.bill_discount_paise+si.tax_paise
         ORDER BY si.id,rl.id",
    )?;
    let mut rows = stmt.query(params![
        customer,
        item_id,
        cat.shape.stock.id,
        cat.shape.measure,
        SAFE_MAX as i64,
    ])?;
    let catalogue = cat.retail.as_ref().map(|r| i128::from(r.milli));
    let mut best: Option<(i128, i128, i64)> = None;
    let mut candidate: Option<(i64, i64, Option<i64>)> = None;
    let mut consider = |(id, net, remaining): (i64, i64, Option<i64>)| {
        let Some(remaining) = remaining.filter(|q| *q > 0 && net >= 0) else {
            return;
        };
        let (n, d) = (i128::from(net) * 1_000_000, i128::from(remaining));
        if catalogue.is_some_and(|rate| n <= rate * d)
            || best.is_some_and(|(bn, bd, _)| n * bd <= bn * d)
            || (n + d / 2) / d > SAFE_MAX as i128
        {
            return;
        }
        best = Some((n, d, id));
    };
    while let Some(row) = rows.next()? {
        let id = row.get(0)?;
        if candidate.is_some_and(|(prior, _, _)| prior != id) {
            if let Some(previous) = candidate.take() {
                consider(previous);
            }
        }
        if candidate.is_none() {
            candidate = Some((id, row.get(1)?, qty_milli(row.get(2)?)));
        }
        if let (Some((_, net, remaining)), Some(returned)) =
            (&mut candidate, row.get::<_, Option<f64>>(3)?)
        {
            let amount = row.get::<_, i64>(4)?;
            *remaining = remaining.zip(qty_milli(returned)).and_then(|(q, used)| {
                (used > 0 && used <= q && amount <= *net).then_some(q - used)
            });
            if row.get::<_, Option<bool>>(5)? != Some(true) {
                *remaining = None;
            }
            *net = net.saturating_sub(amount);
        }
    }
    if let Some(previous) = candidate {
        consider(previous);
    }
    Ok(best
        .map(|(n, d, id)| Rate {
            milli: ((n + d / 2) / d) as i64,
            mode: RateBasis::PerBasis,
            source: "counter_edit".into(),
            reference: Some(id),
        })
        .or_else(|| cat.retail.clone()))
}

#[derive(Serialize)]
pub struct SaleLineRate {
    pub has_catalogue_rate: bool,
    pub catalogue_rate_milli: Option<i64>,
    pub rate_milli_paise: Option<i64>,
    pub rate_basis: &'static str,
    pub rate_source: Option<String>,
    pub reference_sale_item_id: Option<i64>,
    pub basis_unit_id: i64,
    pub basis_unit_code: String,
    pub basis_unit_label: String,
    pub measure: Option<f64>,
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_resolve_sale_line_rate(
    state: tauri::State<'_, AppState>,
    item_id: i64,
    customer_id: Option<i64>,
) -> AppResult<SaleLineRate> {
    let user = require_auth("cmd_resolve_sale_line_rate", state.inner())?;
    require_role(&user, &[Role::Owner, Role::Cashier])?;
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?;
    let db = guard.as_ref().ok_or(AppError::NotUnlocked)?;
    db.with_raw(|c| {
        let cat = catalogue(c, item_id)?;
        let rate = suggested(c, item_id, customer_id, &cat)?;
        Ok::<_, SaleError>(SaleLineRate {
            has_catalogue_rate: cat.retail.is_some(),
            catalogue_rate_milli: cat.retail.map(|r| r.milli),
            rate_milli_paise: rate.as_ref().map(|r| r.milli),
            rate_basis: "per_basis",
            reference_sale_item_id: rate.as_ref().and_then(|r| r.reference),
            rate_source: rate.map(|r| r.source),
            basis_unit_id: cat.shape.stock.id,
            basis_unit_code: cat.shape.stock.code,
            basis_unit_label: cat.shape.stock.label,
            measure: cat.shape.measure,
        })
    })
    .map_err(AppError::from)
}
