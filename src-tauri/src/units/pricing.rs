//! Milli-paise pricing resolver and measurement arithmetic.
//!
//! Pure arithmetic: no database, no commands, no schema, no dependency
//! beyond the standard library. Money leaves this module as whole paise
//! (`i64`); the only fractional unit is milli-paise (1/1000 paise) for rates,
//! and `f64` for quantities and measures.
//!
//! Contract (`docs/INVENTORY_REDESIGN.md` §5.2–§5.3, §6.4, §8.2):
//!   * one rate unit — milli-paise — on every basis;
//!   * one rounding, at the line boundary, half away from zero;
//!   * whole and three-decimal quantities use a scaled integer money product
//!     where representable, so binary conversion cannot move decimal ties;
//!   * resolution order: variation → axis → group (cost: variation → group);
//!   * `PerUnit` carries no measure; a measured basis needs a positive measure;
//!   * every intermediate and every result stays inside the safe-integer
//!     range (`|value| <= 2^53`), so a paise figure survives the JSON
//!     round-trip to the frontend without precision loss.
//!
//! Nothing here chooses a price policy: no floor, no gross/net split, no
//! completed-history rule. Those are owner decisions, not arithmetic.

use std::cmp::Ordering;

use crate::error::{AppError, AppResult};

/// Largest magnitude an intermediate or a result may carry: `2^53`, the
/// exact-integer range of an `f64`.
pub const SAFE_MAX: f64 = 9_007_199_254_740_992.0;

/// Square feet in one square metre. The registry factor, truncated
/// (`docs/INVENTORY_REDESIGN.md` §4.2); the error is 1.7e-8 relative, far
/// below the 0.5 mm dimension tolerance.
pub const SQFT_PER_SQM: f64 = 10.763_910_4;

/// Dimension-match tolerance per side, in millimetres (D14).
pub const DIM_TOLERANCE_MM: f64 = 0.5;

/// Half a milli of the basis unit — the tolerance of the whole-unit check
/// against a measure stored to 3 decimals (R6, §8.2).
const MEASURE_EPS: f64 = 0.0005;

/// Tolerance, in scaled units, for the `quantity_precision` check.
const PRECISION_EPS: f64 = 1e-6;

/// What a group's rate is *per*.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PriceBasis {
    /// One sell unit — a can, a piece. No measure.
    PerUnit,
    /// One square foot.
    Sqft,
    /// One metre.
    Metre,
    /// One kilogram.
    Kg,
}

impl PriceBasis {
    /// The registry's stored form.
    pub fn as_str(self) -> &'static str {
        match self {
            PriceBasis::PerUnit => "per_unit",
            PriceBasis::Sqft => "sqft",
            PriceBasis::Metre => "metre",
            PriceBasis::Kg => "kg",
        }
    }
}

/// The form a line's rate is stored in — the authoritative mode on a snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateBasis {
    /// The rate is per sell unit. It never multiplies an area.
    PerPiece,
    /// The rate is per basis unit (square foot, metre, kilogram, piece).
    PerBasis,
}

impl RateBasis {
    /// The snapshot's stored form.
    pub fn as_str(self) -> &'static str {
        match self {
            RateBasis::PerPiece => "per_piece",
            RateBasis::PerBasis => "per_basis",
        }
    }
}

/// Where a rate came from. A line never defaults to `Group` to hide its
/// origin: a counter edit, a formula and a genuinely custom line each carry
/// their own source (D30, §5.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateSource {
    /// The variation's own rate override.
    Variation,
    /// An axis value's rate (retail only — cost is never on an axis).
    Axis,
    /// The group default.
    Group,
    /// The cashier edited the price at the counter.
    CounterEdit,
    /// Derived from a shade formula.
    Formula,
    /// Genuinely custom — neither catalogue nor counter.
    Custom,
}

impl RateSource {
    /// The snapshot's stored form.
    pub fn as_str(self) -> &'static str {
        match self {
            RateSource::Variation => "variation",
            RateSource::Axis => "axis",
            RateSource::Group => "group",
            RateSource::CounterEdit => "counter_edit",
            RateSource::Formula => "formula",
            RateSource::Custom => "custom",
        }
    }
}

/// A resolved catalogue rate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedRate {
    /// The winning rate, milli-paise per basis unit.
    pub rate_milli_paise: i64,
    /// Basis units in one sell unit (square feet per sheet). `None` for a
    /// per-unit basis.
    pub measure: Option<f64>,
    /// Price of one sell unit, in paise. Display and cache only — a line
    /// total is never computed from this rounded number.
    pub effective_paise: i64,
    /// Where the rate came from.
    pub source: RateSource,
}

/// Resolves the catalogue rate for a variation.
///
/// Retail order: variation override → axis value → group default (D7).
/// The axis step is retail only; [`resolve_cost_rate`] skips it.
///
/// `measure` is `None` for a per-unit basis and a positive finite measure for
/// a measured basis (`Sqft`, `Metre`, `Kg`). Use [`resolve_optional_rate`] for
/// a nullable group rate; missing and explicit zero are not interchangeable.
pub fn resolve_rate(
    basis: PriceBasis,
    group_rate_milli: i64,
    axis_rate_milli: Option<i64>,
    variation_rate_milli: Option<i64>,
    measure: Option<f64>,
) -> AppResult<ResolvedRate> {
    resolve_optional_rate(
        basis,
        Some(group_rate_milli),
        axis_rate_milli,
        variation_rate_milli,
        measure,
    )?
    .ok_or_else(|| validation("retail rate is missing"))
}

/// Resolves a catalogue price when the group default may be missing.
/// A missing group default does not suppress an axis or variation rate.
pub fn resolve_optional_rate(
    basis: PriceBasis,
    group_rate_milli: Option<i64>,
    axis_rate_milli: Option<i64>,
    variation_rate_milli: Option<i64>,
    measure: Option<f64>,
) -> AppResult<Option<ResolvedRate>> {
    validate_measure_for_basis(basis, measure)?;
    [
        (variation_rate_milli, RateSource::Variation),
        (axis_rate_milli, RateSource::Axis),
        (group_rate_milli, RateSource::Group),
    ]
    .into_iter()
    .find_map(|(rate, source)| rate.map(|rate| resolved_rate(rate, measure, source)))
    .transpose()
}

/// Resolves the cost rate for a variation.
///
/// Cost is never on an axis, so the axis step is skipped: variation override
/// → group default (D7). Use [`resolve_optional_cost_rate`] for unknown cost.
pub fn resolve_cost_rate(
    basis: PriceBasis,
    group_cost_milli: i64,
    variation_cost_milli: Option<i64>,
    measure: Option<f64>,
) -> AppResult<ResolvedRate> {
    resolve_optional_cost_rate(basis, Some(group_cost_milli), variation_cost_milli, measure)?
        .ok_or_else(|| validation("cost rate is missing"))
}

/// Resolves cost while keeping unknown cost distinct from an explicit zero.
pub fn resolve_optional_cost_rate(
    basis: PriceBasis,
    group_cost_milli: Option<i64>,
    variation_cost_milli: Option<i64>,
    measure: Option<f64>,
) -> AppResult<Option<ResolvedRate>> {
    validate_measure_for_basis(basis, measure)?;
    if let Some(rate) = variation_cost_milli {
        return resolved_rate(rate, measure, RateSource::Variation).map(Some);
    }
    group_cost_milli
        .map(|rate| resolved_rate(rate, measure, RateSource::Group))
        .transpose()
}

/// Price of one sell unit, in paise.
///
/// `PerPiece` never multiplies the measure: a per-sheet rate must not
/// multiply the area again (§5.2). `PerBasis` multiplies the measure when
/// one is present; without a measure the basis unit *is* the sell unit
/// (a count unit), so the rate stands alone.
pub fn effective_paise(
    mode: RateBasis,
    rate_milli_paise: i64,
    measure: Option<f64>,
) -> AppResult<i64> {
    let measure = finite_positive(measure.unwrap_or(1.0), "measure")?;
    let qty = match mode {
        RateBasis::PerPiece => 1.0,
        RateBasis::PerBasis => measure,
    };
    price_paise(qty, rate_milli_paise, "rate × measure")
}

/// Line total in paise, rounded **once**, at the line boundary (§5.3).
///
/// `PerBasis` multiplies the basis quantity, `PerPiece` the piece quantity.
/// Both quantities must be valid, but only the mode's quantity affects money.
pub fn price_line(
    mode: RateBasis,
    piece_qty: f64,
    basis_qty: f64,
    rate_milli_paise: i64,
) -> AppResult<i64> {
    finite_positive(piece_qty, "piece quantity")?;
    finite_positive(basis_qty, "basis quantity")?;

    let qty = match mode {
        RateBasis::PerPiece => piece_qty,
        RateBasis::PerBasis => basis_qty,
    };
    price_paise(qty, rate_milli_paise, "quantity × rate")
}

/// Validates a line quantity against its basis (§5.2, §8.2).
///
/// * `PerUnit` — a whole count, no measure; the basis quantity is the piece
///   count.
/// * a measured basis with `whole_units_only` — a whole piece count, and the
///   basis quantity is `pieces × measure`; a basis quantity that is not a
///   whole multiple of the measure is refused (D17).
/// * a measured basis without `whole_units_only` — a fractional quantity at
///   the entered unit's `quantity_precision` (0 or 3).
///
/// The derived quantity in a measured basis uses three decimals, regardless
/// of the entered unit's precision.
pub fn validate_qty(
    basis: PriceBasis,
    whole_units_only: bool,
    piece_qty: f64,
    basis_qty: f64,
    measure: Option<f64>,
    quantity_precision: u8,
) -> AppResult<()> {
    if quantity_precision != 0 && quantity_precision != 3 {
        return Err(validation("quantity precision must be 0 or 3"));
    }

    finite_positive(piece_qty, "piece quantity")?;
    finite_positive(basis_qty, "basis quantity")?;
    validate_measure_for_basis(basis, measure)?;

    let measure = measure.unwrap_or(1.0);
    if whole_units_only || basis == PriceBasis::PerUnit {
        if piece_qty.fract() != 0.0 {
            return Err(validation("quantity must be a whole count"));
        }
    } else if !has_precision(piece_qty, quantity_precision) {
        return Err(validation("quantity exceeds the unit's precision"));
    }

    if basis != PriceBasis::PerUnit && !has_precision(basis_qty, 3) {
        return Err(validation("basis quantity exceeds three decimal places"));
    }
    let expected_basis = mul_checked(piece_qty, measure, "pieces × measure")?;
    if measure == 1.0 {
        if basis_qty != expected_basis {
            return Err(validation("basis quantity must equal the entered quantity"));
        }
    } else if !within_measure_tolerance(piece_qty, measure, basis_qty, expected_basis) {
        return Err(validation("basis quantity must equal pieces × measure"));
    }
    Ok(())
}

/// Square feet per sheet, from an entered length and width (D14).
///
/// `length_to_base` and `width_to_base` are the registry's factors to the
/// length base — metres — so each side may carry its own unit. The area is
/// converted to square feet and rounded to 3 decimals.
///
/// This computes a measure for a **new** variation only. A matched
/// variation keeps its stored measure (§6.4).
pub fn measure_from_dims(
    length: f64,
    width: f64,
    length_to_base: f64,
    width_to_base: f64,
) -> AppResult<f64> {
    finite_positive(length, "length")?;
    finite_positive(width, "width")?;
    finite_positive(length_to_base, "length factor")?;
    finite_positive(width_to_base, "width factor")?;

    let length_m = mul_checked(length, length_to_base, "length")?;
    let width_m = mul_checked(width, width_to_base, "width")?;
    let area_m2 = mul_checked(length_m, width_m, "area")?;
    let sqft = mul_checked(area_m2, SQFT_PER_SQM, "area in square feet")?;

    Ok(measure_milli(sqft)? as f64 / 1000.0)
}

/// Whether two sheet sizes are the same sheet (D14).
///
/// Both tuples are `(length_mm, width_mm)` — the caller converts with the
/// registry's factors. The comparison is orientation-insensitive (8x4 matches
/// 4x8) and allows 0.5 mm per side.
pub fn dims_match(a: (f64, f64), b: (f64, f64)) -> AppResult<bool> {
    for (length, width, what) in [(a.0, a.1, "first"), (b.0, b.1, "second")] {
        finite_positive(length, &format!("{what} length"))?;
        finite_positive(width, &format!("{what} width"))?;
    }

    let a_sides = sorted_sides(a);
    let b_sides = sorted_sides(b);

    Ok(sides_match(a_sides.0, b_sides.0) && sides_match(a_sides.1, b_sides.1))
}

/// A candidate rate, compared on a common per-basis scale.
///
/// This is arithmetic only. It does not decide which rate a line should
/// carry — no gross/net split, no completed-history rule — those are owner
/// decisions that are still open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateRef {
    /// The form the rate is stored in.
    pub mode: RateBasis,
    /// The rate, milli-paise.
    pub rate_milli_paise: i64,
    /// Basis units in one piece, in thousandths. `None` means a count unit:
    /// one piece is one basis unit (factor 1).
    ///
    /// Present ⇔ measured basis. The caller fills it for a measured item in
    /// either mode, so a measured rate is not compared with a count rate.
    pub measure_milli: Option<i64>,
}

/// Converts a measure (basis units in one piece) into thousandths of a basis
/// unit.
pub fn measure_milli(measure: f64) -> AppResult<i64> {
    finite_positive(measure, "measure")?;
    let rounded = mul_checked(measure, 1000.0, "measure in thousandths")?.round();
    if rounded < 1.0 {
        return Err(validation("measure is smaller than one thousandth"));
    }
    Ok(rounded as i64)
}

/// Compares two rates on a common per-basis scale, exactly.
///
/// A per-piece rate is converted with the measure; a per-basis rate stands
/// alone. The cross product is computed in `i128`, so no rounding and no
/// overflow of the comparison happens.
///
/// A reference with no measure is a count unit with a factor of one.
/// Count and measured references cannot be compared. For two measured
/// references, the caller must ensure both use the same basis unit.
pub fn cmp_rate_per_basis(a: &RateRef, b: &RateRef) -> AppResult<Ordering> {
    if a.measure_milli.is_some() != b.measure_milli.is_some() {
        return Err(validation(
            "cannot compare a measured rate with a count rate",
        ));
    }

    let (a_num, a_den) = per_basis_fraction(a)?;
    let (b_num, b_den) = per_basis_fraction(b)?;

    // Each factor is at most 2^53, except the numerator's extra factor of 1000.
    Ok((a_num * b_den).cmp(&(b_num * a_den)))
}

/// Picks the reference with the highest per-basis rate.
///
/// Returns `None` for an empty slice. Ties keep the first entry.
pub fn pick_reference_rate(refs: &[RateRef]) -> AppResult<Option<RateRef>> {
    let mut best: Option<RateRef> = None;

    for candidate in refs {
        best = match best {
            None => {
                per_basis_fraction(candidate)?;
                Some(*candidate)
            }
            Some(current) => {
                if cmp_rate_per_basis(candidate, &current)? == Ordering::Greater {
                    Some(*candidate)
                } else {
                    Some(current)
                }
            }
        };
    }

    Ok(best)
}

// ---------------------------------------------------------------------------
// Internals.

fn validation(message: impl Into<String>) -> AppError {
    AppError::Validation(message.into())
}

fn resolved_rate(
    rate_milli_paise: i64,
    measure: Option<f64>,
    source: RateSource,
) -> AppResult<ResolvedRate> {
    Ok(ResolvedRate {
        rate_milli_paise,
        measure,
        effective_paise: effective_paise(RateBasis::PerBasis, rate_milli_paise, measure)?,
        source,
    })
}

fn finite_positive(value: f64, what: &str) -> AppResult<f64> {
    if !value.is_finite() {
        return Err(validation(format!("{what} must be a finite number")));
    }
    if value <= 0.0 {
        return Err(validation(format!("{what} must be greater than zero")));
    }
    if value > SAFE_MAX {
        return Err(validation(format!("{what} is out of range")));
    }
    Ok(value)
}

/// A rate must be a non-negative whole number of milli-paise inside the
/// safe-integer range.
fn checked_rate(rate_milli_paise: i64) -> AppResult<()> {
    if rate_milli_paise < 0 {
        return Err(validation("rate must not be negative"));
    }
    // Compared as an integer: an `f64` cast would round 2^53 + 1 back onto
    // 2^53 and let the out-of-range rate through.
    if rate_milli_paise > SAFE_MAX as i64 {
        return Err(validation("rate is out of range"));
    }
    Ok(())
}

// Recognize the decimal grid without snapping finer inputs to it.
fn fixed_qty(qty: f64) -> Option<(i128, i128)> {
    if qty.fract() == 0.0 {
        return Some((qty as i128, 1));
    }
    let scaled = (qty * 1000.0).round();
    if (1.0..=SAFE_MAX).contains(&scaled) && scaled / 1000.0 == qty {
        return Some((scaled as i128, 1000));
    }
    None
}

fn product_micros(pieces: f64, measure: f64) -> Option<i128> {
    if !(0.0..=SAFE_MAX).contains(&pieces) || !(0.0..=SAFE_MAX).contains(&measure) {
        return None;
    }
    let (p, ps) = fixed_qty(pieces)?;
    let (m, ms) = fixed_qty(measure)?;
    // Even SAFE_MAX² × 10⁶ fits in i128.
    Some(p * m * (1_000_000 / (ps * ms)))
}

pub(crate) fn rounded_basis_qty(pieces: f64, measure: f64) -> f64 {
    match product_micros(pieces, measure) {
        Some(micros) => ((micros + 500) / 1000) as f64 / 1000.0,
        None => (pieces * measure * 1000.0).round() / 1000.0,
    }
}

fn price_paise(qty: f64, rate: i64, what: &str) -> AppResult<i64> {
    checked_rate(rate)?;
    if let Some((qty, scale)) = fixed_qty(qty) {
        let milli = qty
            .checked_mul(i128::from(rate))
            .filter(|product| *product <= SAFE_MAX as i128 * scale)
            .ok_or_else(|| validation(format!("{what} is out of range")))?;
        // Round exact half ties once, without a floating-point epsilon.
        let divisor = scale * 1000;
        return i64::try_from((milli + divisor / 2) / divisor)
            .map_err(|_| validation("amount is out of range"));
    }
    paise_from_milli(mul_checked(qty, rate as f64, what)?)
}

fn within_measure_tolerance(pieces: f64, measure: f64, basis: f64, expected: f64) -> bool {
    if ulp(expected) > MEASURE_EPS {
        return (basis - expected).abs() <= MEASURE_EPS;
    }
    if let Some(micros) = product_micros(pieces, measure) {
        if let Some((qty, scale)) = fixed_qty(basis) {
            return (qty * (1_000_000 / scale) - micros).abs() <= 500;
        }
        if micros % 500 == 0 {
            let half_millis = micros / 500;
            // Form the inclusive decimal bounds before converting to f64.
            if half_millis < SAFE_MAX as i128 {
                let lower = (half_millis - 1) as f64 / 2000.0;
                let upper = (half_millis + 1) as f64 / 2000.0;
                return (lower..=upper).contains(&basis);
            }
        }
    }
    (expected - MEASURE_EPS..=expected + MEASURE_EPS).contains(&basis)
}

/// A product that stays inside the safe-integer range.
fn mul_checked(a: f64, b: f64, what: &str) -> AppResult<f64> {
    let product = a * b;
    if !product.is_finite() {
        return Err(validation(format!("{what} is not a finite number")));
    }
    if product.abs() > SAFE_MAX
        || (product.abs() == SAFE_MAX && a.abs().mul_add(b.abs(), -SAFE_MAX) > 0.0)
    {
        return Err(validation(format!("{what} is out of range")));
    }
    Ok(product)
}

/// Milli-paise to whole paise, rounded once, half away from zero.
fn paise_from_milli(milli: f64) -> AppResult<i64> {
    let paise = (milli / 1000.0).round();
    if !paise.is_finite() || paise.abs() > SAFE_MAX {
        return Err(validation("amount is out of range"));
    }
    Ok(paise as i64)
}

fn validate_measure_for_basis(basis: PriceBasis, measure: Option<f64>) -> AppResult<()> {
    match basis {
        PriceBasis::PerUnit => {
            if measure.is_some() {
                return Err(validation("per-unit basis carries no measure"));
            }
            Ok(())
        }
        PriceBasis::Sqft | PriceBasis::Metre | PriceBasis::Kg => {
            let m = measure.ok_or_else(|| validation("measured basis requires a measure"))?;
            finite_positive(m, "measure")?;
            Ok(())
        }
    }
}

/// Whether a quantity fits the unit's `quantity_precision` (0 or 3 decimals).
fn has_precision(value: f64, precision: u8) -> bool {
    if value.fract() == 0.0 {
        return true;
    }
    if precision == 0 {
        return false;
    }
    let scaled = value * 1000.0;
    let nearest = scaled.round();
    scaled <= SAFE_MAX && nearest >= 1.0 && (scaled - nearest).abs() <= PRECISION_EPS
}

/// Sides of a rectangle, short side first — orientation-insensitive.
fn sorted_sides(dims: (f64, f64)) -> (f64, f64) {
    if dims.0 <= dims.1 {
        (dims.0, dims.1)
    } else {
        (dims.1, dims.0)
    }
}

fn sides_match(a: f64, b: f64) -> bool {
    let difference = (a - b).abs();
    if difference <= DIM_TOLERANCE_MM {
        return true;
    }
    // One conversion ULP at the threshold, capped below a measurable excess.
    let threshold = a.min(b) + DIM_TOLERANCE_MM;
    difference - DIM_TOLERANCE_MM <= ulp(threshold).min(1e-9)
}

fn ulp(value: f64) -> f64 {
    f64::from_bits(value.to_bits() + 1) - value
}

/// A rate per basis unit as an exact fraction of milli-paise.
fn per_basis_fraction(r: &RateRef) -> AppResult<(i128, i128)> {
    if !(0..=SAFE_MAX as i64).contains(&r.rate_milli_paise) {
        return Err(validation("reference rate is out of range"));
    }
    let measure = r.measure_milli.unwrap_or(1000);
    if !(1..=SAFE_MAX as i64).contains(&measure) {
        return Err(validation("reference measure is out of range"));
    }
    let rate = i128::from(r.rate_milli_paise);
    Ok(match r.mode {
        RateBasis::PerBasis => (rate, 1),
        RateBasis::PerPiece => (rate * 1000, i128::from(measure)),
    })
}

// ---------------------------------------------------------------------------
// Tests.

#[cfg(test)]
mod tests {
    use super::*;

    // -- the binding table (docs/INVENTORY_REDESIGN.md §5.3) -----------------

    #[test]
    fn binding_row_square_foot_group_rate() {
        let resolved = resolve_rate(PriceBasis::Sqft, 6_000_000, None, None, Some(32.0))
            .expect("group rate resolves");
        assert_eq!(resolved.rate_milli_paise, 6_000_000);
        assert_eq!(resolved.source, RateSource::Group);
        assert_eq!(resolved.measure, Some(32.0));
        assert_eq!(resolved.effective_paise, 192_000);
        assert_eq!(
            price_line(RateBasis::PerBasis, 2.0, 64.0, 6_000_000).expect("line"),
            384_000
        );
    }

    #[test]
    fn binding_row_square_foot_axis_rate() {
        let resolved = resolve_rate(
            PriceBasis::Sqft,
            6_000_000,
            Some(7_500_000),
            None,
            Some(32.0),
        )
        .expect("axis rate resolves");
        assert_eq!(resolved.rate_milli_paise, 7_500_000);
        assert_eq!(resolved.source, RateSource::Axis);
        assert_eq!(resolved.effective_paise, 240_000);
        assert_eq!(
            price_line(RateBasis::PerBasis, 1.0, 32.0, 7_500_000).expect("line"),
            240_000
        );
    }

    #[test]
    fn binding_row_sub_paise_rate_rounds_once() {
        let resolved =
            resolve_rate(PriceBasis::Sqft, 1_235, None, None, Some(32.0)).expect("rate resolves");
        assert_eq!(resolved.rate_milli_paise, 1_235);
        assert_eq!(resolved.effective_paise, 40);
        assert_eq!(
            price_line(RateBasis::PerBasis, 1.0, 32.0, 1_235).expect("line"),
            40
        );
    }

    #[test]
    fn binding_row_per_piece_edit_never_multiplies_area_again() {
        assert_eq!(
            effective_paise(RateBasis::PerPiece, 192_000_000, Some(32.0)).expect("effective"),
            192_000
        );
        assert_eq!(
            price_line(RateBasis::PerPiece, 2.0, 64.0, 192_000_000).expect("line"),
            384_000
        );
        // The basis quantity is not read in per-piece mode: 64 sqft and 2
        // sheets give the same total, and the basis quantity never leaks in.
        assert_eq!(
            price_line(RateBasis::PerPiece, 2.0, 999_999.0, 192_000_000).expect("line"),
            384_000
        );
    }

    #[test]
    fn binding_row_per_unit() {
        let resolved =
            resolve_rate(PriceBasis::PerUnit, 85_000_000, None, None, None).expect("rate resolves");
        assert_eq!(resolved.rate_milli_paise, 85_000_000);
        assert_eq!(resolved.source, RateSource::Group);
        assert_eq!(resolved.measure, None);
        assert_eq!(resolved.effective_paise, 85_000);
        assert_eq!(
            price_line(RateBasis::PerBasis, 3.0, 3.0, 85_000_000).expect("line"),
            255_000
        );
    }

    // -- resolution order ----------------------------------------------------

    #[test]
    fn variation_rate_beats_axis_and_group() {
        let resolved = resolve_rate(
            PriceBasis::Sqft,
            6_000_000,
            Some(7_500_000),
            Some(9_000_000),
            Some(32.0),
        )
        .expect("rate resolves");
        assert_eq!(resolved.rate_milli_paise, 9_000_000);
        assert_eq!(resolved.source, RateSource::Variation);
    }

    #[test]
    fn explicit_zero_variation_rate_is_a_rate_not_an_absence() {
        let resolved =
            resolve_rate(PriceBasis::PerUnit, 85_000_000, None, Some(0), None).expect("resolves");
        assert_eq!(resolved.rate_milli_paise, 0);
        assert_eq!(resolved.source, RateSource::Variation);
        assert_eq!(resolved.effective_paise, 0);
    }

    #[test]
    fn cost_rate_skips_the_axis_step() {
        let resolved = resolve_cost_rate(PriceBasis::Sqft, 6_000_000, Some(7_000_000), Some(32.0))
            .expect("cost");
        assert_eq!(resolved.rate_milli_paise, 7_000_000);
        assert_eq!(resolved.source, RateSource::Variation);
        assert_eq!(resolved.effective_paise, 224_000);

        let group = resolve_cost_rate(PriceBasis::Sqft, 6_000_000, None, Some(32.0)).expect("cost");
        assert_eq!(group.rate_milli_paise, 6_000_000);
        assert_eq!(group.source, RateSource::Group);
        assert_eq!(group.effective_paise, 192_000);
    }

    #[test]
    fn missing_rates_do_not_mask_overrides_or_become_zero() {
        assert_eq!(
            resolve_optional_rate(PriceBasis::PerUnit, None, None, None, None).unwrap(),
            None
        );
        let axis = resolve_optional_rate(PriceBasis::Sqft, None, Some(1_235), None, Some(32.0))
            .unwrap()
            .unwrap();
        assert_eq!((axis.source, axis.effective_paise), (RateSource::Axis, 40));
        assert_eq!(
            resolve_optional_cost_rate(PriceBasis::PerUnit, None, None, None).unwrap(),
            None
        );
        let free = resolve_optional_cost_rate(PriceBasis::PerUnit, None, Some(0), None)
            .unwrap()
            .unwrap();
        assert_eq!(
            (free.source, free.effective_paise),
            (RateSource::Variation, 0)
        );
    }

    // -- rounding ------------------------------------------------------------

    #[test]
    fn half_ties_round_away_from_zero() {
        // 0.5 paise → 1 paise.
        assert_eq!(
            price_line(RateBasis::PerBasis, 1.0, 1.0, 500).expect("line"),
            1
        );
        // 1.5 paise → 2 paise.
        assert_eq!(
            price_line(RateBasis::PerBasis, 1.0, 1.0, 1_500).expect("line"),
            2
        );
        // 2.5 paise → 3 paise.
        assert_eq!(
            price_line(RateBasis::PerBasis, 1.0, 1.0, 2_500).expect("line"),
            3
        );
        // 39.52 paise → 40 paise.
        assert_eq!(
            price_line(RateBasis::PerBasis, 1.0, 32.0, 1_235).expect("line"),
            40
        );
        // 0.25 paise → 0 paise.
        assert_eq!(
            price_line(RateBasis::PerBasis, 1.0, 1.0, 250).expect("line"),
            0
        );
        assert_eq!(paise_from_milli(-500.0).expect("signed tie"), -1);
    }

    #[test]
    fn decimal_quantity_does_not_move_a_half_tie() {
        assert_eq!(
            price_line(RateBasis::PerBasis, 1.0, 1.001, 500_000).unwrap(),
            501
        );
        assert_eq!(
            price_line(RateBasis::PerPiece, 1.001, 1.0, 500_000).unwrap(),
            501
        );
        assert_eq!(
            effective_paise(RateBasis::PerBasis, 500_000, Some(1.001)).unwrap(),
            501
        );
        assert_eq!(
            price_line(RateBasis::PerBasis, 1.0, 1.0006, 500_000).unwrap(),
            500
        );
    }

    #[test]
    fn effective_paise_rounds_once_too() {
        assert_eq!(
            effective_paise(RateBasis::PerBasis, 1_235, Some(32.0)).expect("effective"),
            40
        );
        // Reusing the rounded per-sheet cache would give 80 instead of 79.
        assert_eq!(
            price_line(RateBasis::PerBasis, 2.0, 64.0, 1_235).expect("line"),
            79
        );
    }

    // -- bounds --------------------------------------------------------------

    #[test]
    fn overflowing_product_is_rejected_not_clamped() {
        let err = price_line(RateBasis::PerBasis, 1e9, 1e9, 1_000_000_000).expect_err("overflow");
        assert!(matches!(err, AppError::Validation(_)), "{err:?}");

        let err = price_line(RateBasis::PerBasis, 1.0, 1.0, i64::MAX).expect_err("overflow");
        assert!(matches!(err, AppError::Validation(_)), "{err:?}");

        let err = effective_paise(RateBasis::PerBasis, i64::MAX, Some(32.0)).expect_err("overflow");
        assert!(matches!(err, AppError::Validation(_)), "{err:?}");
    }

    #[test]
    fn a_rate_outside_the_safe_range_is_rejected() {
        assert_eq!(
            price_line(RateBasis::PerBasis, 1.0, 1.0, SAFE_MAX as i64).expect("boundary"),
            9_007_199_254_741
        );
        let err =
            price_line(RateBasis::PerBasis, 1.0, 1.0, 9_007_199_254_740_993).expect_err("range");
        assert!(matches!(err, AppError::Validation(_)), "{err:?}");
        assert!(price_line(RateBasis::PerPiece, SAFE_MAX * 2.0, 1.0, 0).is_err());
        assert!(validate_qty(PriceBasis::Sqft, true, SAFE_MAX, SAFE_MAX, Some(2.0), 0).is_err());
    }

    #[test]
    fn exact_product_one_above_safe_range_is_not_rounded_into_range() {
        assert!(matches!(
            price_line(RateBasis::PerPiece, 3.0, 3.0, 3_002_399_751_580_331),
            Err(AppError::Validation(_))
        ));
        assert!(price_line(
            RateBasis::PerPiece,
            1.0 + f64::EPSILON,
            1.0,
            SAFE_MAX as i64 - 1
        )
        .is_err());
    }

    #[test]
    fn a_negative_rate_is_rejected() {
        let err = price_line(RateBasis::PerBasis, 1.0, 1.0, -1).expect_err("negative");
        assert!(matches!(err, AppError::Validation(_)), "{err:?}");
    }

    #[test]
    fn a_non_finite_quantity_is_rejected() {
        let err = price_line(RateBasis::PerBasis, f64::NAN, 1.0, 1_000).expect_err("nan");
        assert!(matches!(err, AppError::Validation(_)), "{err:?}");
        let err = price_line(RateBasis::PerPiece, f64::INFINITY, 1.0, 1_000).expect_err("inf");
        assert!(matches!(err, AppError::Validation(_)), "{err:?}");
        let err = price_line(RateBasis::PerBasis, 0.0, 0.0, 1_000).expect_err("zero");
        assert!(matches!(err, AppError::Validation(_)), "{err:?}");
    }

    // -- measure validation --------------------------------------------------

    #[test]
    fn invalid_measure_is_rejected() {
        assert!(resolve_rate(PriceBasis::Sqft, 1_000, None, None, None).is_err());
        assert!(resolve_rate(PriceBasis::Sqft, 1_000, None, None, Some(0.0)).is_err());
        assert!(resolve_rate(PriceBasis::Sqft, 1_000, None, None, Some(-32.0)).is_err());
        assert!(resolve_rate(PriceBasis::Sqft, 1_000, None, None, Some(f64::NAN)).is_err());
        assert!(resolve_rate(PriceBasis::Sqft, 1_000, None, None, Some(f64::INFINITY)).is_err());
        // A per-unit basis carries no measure.
        assert!(resolve_rate(PriceBasis::PerUnit, 1_000, None, None, Some(1.0)).is_err());
        assert!(resolve_rate(PriceBasis::Metre, 1_000, None, None, None).is_err());
        assert!(resolve_rate(PriceBasis::Kg, 1_000, None, None, None).is_err());
    }

    #[test]
    fn cost_measure_must_match_basis() {
        assert_eq!(
            resolve_cost_rate(PriceBasis::PerUnit, 6_000_000, None, None)
                .unwrap()
                .effective_paise,
            6_000
        );
        assert!(resolve_cost_rate(PriceBasis::Sqft, 6_000_000, None, None).is_err());
        assert!(resolve_optional_cost_rate(PriceBasis::Sqft, Some(6_000_000), None, None).is_err());
        assert!(resolve_optional_cost_rate(PriceBasis::PerUnit, None, Some(0), Some(1.0)).is_err());
    }

    // -- quantity validation -------------------------------------------------

    #[test]
    fn per_unit_quantity_is_a_whole_count() {
        assert!(validate_qty(PriceBasis::PerUnit, true, 3.0, 3.0, None, 0).is_ok());
        assert!(validate_qty(PriceBasis::PerUnit, true, 1.5, 1.5, None, 0).is_err());
        assert!(validate_qty(PriceBasis::PerUnit, true, 3.0, 4.0, None, 0).is_err());
        assert!(validate_qty(PriceBasis::PerUnit, true, 3.0, 3.0, Some(1.0), 0).is_err());
        assert!(validate_qty(PriceBasis::PerUnit, true, 0.0, 0.0, None, 0).is_err());
        assert!(validate_qty(PriceBasis::PerUnit, false, 1e-10, 1e-10, None, 3).is_err());
    }

    #[test]
    fn whole_sheet_quantity_keeps_the_basis_relation() {
        // Two 32.000 sqft sheets.
        assert!(validate_qty(PriceBasis::Sqft, true, 2.0, 64.0, Some(32.0), 0).is_ok());
        // A fractional sheet count is refused.
        assert!(validate_qty(PriceBasis::Sqft, true, 1.5, 48.0, Some(32.0), 0).is_err());
        // A basis quantity that is not pieces × measure is refused.
        assert!(validate_qty(PriceBasis::Sqft, true, 2.0, 65.0, Some(32.0), 0).is_err());
        // 1 610 sqft is not a whole multiple of 32.000 sqft (D17).
        assert!(validate_qty(PriceBasis::Sqft, true, 50.0, 1_610.0, Some(32.0), 0).is_err());
        // A measured basis needs a measure.
        assert!(validate_qty(PriceBasis::Sqft, true, 2.0, 64.0, None, 0).is_err());
        assert!(validate_qty(PriceBasis::Sqft, true, 2.0, 64.0004, Some(32.0), 0).is_err());
        assert!(validate_qty(PriceBasis::Sqft, true, 2.0, 64.0005, Some(32.0), 0).is_err());
        assert!(validate_qty(PriceBasis::Sqft, true, 2.0, 64.001, Some(32.0), 0).is_err());
    }

    #[test]
    fn direct_metre_quantity_is_fractional_at_the_units_precision() {
        // A cut of 2.375 m, measured 1 (one metre per metre).
        assert!(validate_qty(PriceBasis::Metre, false, 2.375, 2.375, Some(1.0), 3).is_ok());
        // Precision 0 refuses a fraction.
        assert!(validate_qty(PriceBasis::Metre, false, 2.375, 2.375, Some(1.0), 0).is_err());
        // Four decimals are beyond the unit's precision.
        assert!(validate_qty(PriceBasis::Metre, false, 2.3755, 2.3755, Some(1.0), 3).is_err());
        // The basis quantity still has to follow the measure.
        assert!(validate_qty(PriceBasis::Metre, false, 2.375, 3.0, Some(1.0), 3).is_err());
        // Only precision 0 or 3 exists.
        assert!(validate_qty(PriceBasis::Kg, false, 1.0, 1.0, Some(1.0), 1).is_err());
        assert!(validate_qty(PriceBasis::Kg, false, 1.0, 1.0, Some(1.0), 2).is_err());
        assert!(validate_qty(PriceBasis::Kg, false, 2.375, 2.375, Some(1.0), 3).is_ok());
        assert!(validate_qty(PriceBasis::Kg, false, 2.0, 2.0, Some(1.0), 0).is_ok());
        assert!(validate_qty(PriceBasis::Metre, false, 2.0, 2.0, None, 3).is_err());
    }

    #[test]
    fn converted_quantity_keeps_entered_and_basis_precision_separate() {
        assert!(validate_qty(PriceBasis::Kg, false, 375.0, 0.375, Some(0.001), 3).is_ok());
        assert!(validate_qty(PriceBasis::Kg, false, 375.0, 0.375, Some(0.001), 0).is_ok());
        assert!(validate_qty(PriceBasis::Metre, false, 2.5, 0.762, Some(0.3048), 3).is_ok());
        assert!(validate_qty(PriceBasis::Metre, false, 2.5, 0.762, Some(0.3048), 0).is_err());
        assert!(validate_qty(PriceBasis::Metre, false, 2.5, 0.7621, Some(0.3048), 3).is_err());
    }

    #[test]
    fn measure_relation_is_inclusive_at_half_a_milli() {
        assert!(within_measure_tolerance(2.0, 32.0, 64.0005, 64.0));
        assert!(within_measure_tolerance(2.0, 32.0, 63.9995, 64.0));
        let outside = f64::from_bits(64.0005_f64.to_bits() + 1);
        assert!(!within_measure_tolerance(2.0, 32.0, outside, 64.0));
        // Converted length hits the tolerance with a canonical three-decimal basis quantity.
        assert!(validate_qty(PriceBasis::Metre, false, 128_001.0, 64.0, Some(0.0005), 0).is_ok());
        assert!(validate_qty(PriceBasis::Metre, false, 128_002.0, 64.0, Some(0.0005), 0).is_err());
    }

    // -- dimensions ----------------------------------------------------------

    #[test]
    fn measure_from_ninety_six_by_forty_eight_inches_is_thirty_two() {
        let measure = measure_from_dims(96.0, 48.0, 0.0254, 0.0254).expect("measure");
        assert_eq!(measure, 32.0);
    }

    #[test]
    fn measure_from_eight_by_four_feet_is_thirty_two() {
        let measure = measure_from_dims(8.0, 4.0, 0.3048, 0.3048).expect("measure");
        assert_eq!(measure, 32.0);
    }

    #[test]
    fn measure_from_dims_rejects_absurd_input() {
        assert!(measure_from_dims(0.0, 4.0, 0.3048, 0.3048).is_err());
        assert!(measure_from_dims(8.0, 4.0, 0.0, 0.3048).is_err());
        assert!(measure_from_dims(f64::NAN, 4.0, 0.3048, 0.3048).is_err());
        assert!(measure_from_dims(8.0, 4.0, 1e12, 1e12).is_err());
        assert!(measure_from_dims(1e6, 1e6, 1.0, 1.0).is_err());
    }

    #[test]
    fn dims_match_honours_tolerance_and_orientation() {
        // 8 ft = 2438.4 mm, 4 ft = 1219.2 mm.
        assert!(dims_match((2438.4, 1219.2), (2438.0, 1219.0)).expect("match"));
        // Orientation-insensitive: 4x8 is the same sheet.
        assert!(dims_match((2438.4, 1219.2), (1219.2, 2438.4)).expect("match"));
        // Exactly at tolerance on both sides.
        assert!(dims_match((2438.4, 1219.2), (2438.9, 1218.7)).expect("match"));
        // Outside the tolerance.
        assert!(!dims_match((2438.4, 1219.2), (2439.0, 1219.0)).expect("no match"));
        assert!(!dims_match((2438.4, 1219.2), (2438.4, 1210.0)).expect("no match"));
        // A different sheet.
        assert!(!dims_match((2438.4, 1219.2), (1828.8, 1219.2)).expect("no match"));
        assert!(dims_match((0.0, 1219.2), (2438.4, 1219.2)).is_err());
    }

    #[test]
    fn dimension_conversion_does_not_move_the_inclusive_threshold() {
        let feet_mm = 4.125 * 0.3048 * 1000.0;
        let entered_mm = 1256.8 * 0.001 * 1000.0;
        assert!(dims_match((feet_mm, 600.0), (600.0, entered_mm)).unwrap());
        let outside = f64::from_bits(feet_mm.to_bits() + 1);
        assert!(!dims_match((outside, 600.0), (600.0, entered_mm)).unwrap());
        assert!(!dims_match((1e15, 600.0), (600.0, 1e15 + 0.625)).unwrap());
    }

    // -- reference comparison ------------------------------------------------

    #[test]
    fn measure_milli_converts_thousandths() {
        assert_eq!(measure_milli(32.0).expect("milli"), 32_000);
        assert_eq!(measure_milli(32.4).expect("milli"), 32_400);
        assert!(measure_milli(0.0).is_err());
        assert!(measure_milli(-1.0).is_err());
        assert!(measure_milli(0.000_1).is_err());
    }

    #[test]
    fn per_piece_and_per_basis_rates_compare_equal_on_one_basis() {
        // ₹1 920.00 per 32.000 sqft sheet is ₹60.00 per sqft.
        let per_piece = RateRef {
            mode: RateBasis::PerPiece,
            rate_milli_paise: 192_000_000,
            measure_milli: Some(32_000),
        };
        let per_basis = RateRef {
            mode: RateBasis::PerBasis,
            rate_milli_paise: 6_000_000,
            measure_milli: Some(32_000),
        };
        assert_eq!(
            cmp_rate_per_basis(&per_piece, &per_basis).expect("cmp"),
            Ordering::Equal
        );
        let higher = RateRef {
            rate_milli_paise: per_piece.rate_milli_paise + 1,
            ..per_piece
        };
        assert_eq!(
            cmp_rate_per_basis(&higher, &per_basis).expect("cmp"),
            Ordering::Greater
        );
    }

    #[test]
    fn a_count_rate_has_a_measure_of_one() {
        let per_piece = RateRef {
            mode: RateBasis::PerPiece,
            rate_milli_paise: 85_000_000,
            measure_milli: None,
        };
        let per_basis = RateRef {
            mode: RateBasis::PerBasis,
            rate_milli_paise: 85_000_000,
            measure_milli: None,
        };
        assert_eq!(
            cmp_rate_per_basis(&per_piece, &per_basis).expect("cmp"),
            Ordering::Equal
        );
    }

    #[test]
    fn mixed_units_are_refused() {
        let measured = RateRef {
            mode: RateBasis::PerPiece,
            rate_milli_paise: 192_000_000,
            measure_milli: Some(32_000),
        };
        let count = RateRef {
            mode: RateBasis::PerBasis,
            rate_milli_paise: 85_000_000,
            measure_milli: None,
        };
        assert!(cmp_rate_per_basis(&measured, &count).is_err());
        assert!(pick_reference_rate(&[measured, count]).is_err());
    }

    #[test]
    fn pick_reference_rate_takes_the_highest() {
        let refs = [
            RateRef {
                mode: RateBasis::PerBasis,
                rate_milli_paise: 6_000_000,
                measure_milli: Some(32_000),
            },
            RateRef {
                mode: RateBasis::PerPiece,
                rate_milli_paise: 192_000_000,
                measure_milli: Some(32_000),
            },
            RateRef {
                mode: RateBasis::PerBasis,
                rate_milli_paise: 7_500_000,
                measure_milli: Some(32_000),
            },
        ];
        let picked = pick_reference_rate(&refs).expect("pick").expect("some");
        assert_eq!(picked.rate_milli_paise, 7_500_000);
        assert_eq!(pick_reference_rate(&refs[..2]).expect("tie"), Some(refs[0]));
        assert!(pick_reference_rate(&[]).expect("pick").is_none());
    }

    #[test]
    fn invalid_reference_is_rejected_even_as_the_only_candidate() {
        let invalid = RateRef {
            mode: RateBasis::PerBasis,
            rate_milli_paise: 0,
            measure_milli: Some(0),
        };
        assert!(pick_reference_rate(&[invalid]).is_err());
        assert!(pick_reference_rate(&[RateRef {
            measure_milli: None,
            rate_milli_paise: SAFE_MAX as i64 + 1,
            ..invalid
        }])
        .is_err());
    }
}
