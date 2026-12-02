//! Exact rational arithmetic for measurement-based pricing.
//!
//! [`Rat`] is an immutable reduced rational number `num/den` over `i128`.
//!
//! Invariants of every value that can exist:
//!   * `den > 0` — the sign always lives in the numerator;
//!   * `gcd(|num|, den) == 1` — canonical form, unique per value;
//!   * `|num| <= Rat::MAX_ABS` and `den <= Rat::MAX_ABS` (10^15).
//!
//! The bound is checked **after** reduction, so `Rat::new(10^16, 10)` is the
//! legal value `10^15 / 1` while `Rat::new(10^15 + 1, 1)` is rejected.
//!
//! Parsing is lexical only: a plain decimal numeral of at most 12 significant
//! digits and at most 9 fractional digits. No exponent, no `NaN`/`inf`, no
//! `f64` anywhere — a value that cannot be held exactly is rejected, never
//! rounded.
//!
//! Money is paise-denominated: [`Rat::round_to_paise`] rounds a paise-valued
//! rational to whole paise, half away from zero, and refuses a result outside
//! `±Rat::MAX_PAISE` (10^11 paise).
//!
//! Comparison never multiplies: it uses the continued-fraction
//! (division/remainder) algorithm, so no cross product can overflow.
//!
//! No serde derives — `i128` is not JSON-safe. [`Rat::to_string_parts`] hands
//! out numerator and denominator as strings for a future wire DTO.

use std::cmp::Ordering;
use std::fmt;

/// Why a decimal string could not be read as an exact rational.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    /// The input held no characters at all.
    Empty,
    /// The input is not a plain decimal numeral.
    Malformed,
    /// More than [`Rat::MAX_SIGNIFICANT_DIGITS`] significant digits.
    TooManySignificantDigits,
    /// More than [`Rat::MAX_FRACTION_DIGITS`] digits after the decimal point.
    TooManyFractionDigits,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            ParseError::Empty => "empty decimal string",
            ParseError::Malformed => "malformed decimal string",
            ParseError::TooManySignificantDigits => "too many significant digits",
            ParseError::TooManyFractionDigits => "too many fractional digits",
        };
        f.write_str(message)
    }
}

impl std::error::Error for ParseError {}

/// Why an exact rational operation could not produce a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RatError {
    /// A zero denominator was supplied, or a division by zero was attempted.
    ZeroDenominator,
    /// The decimal string could not be read.
    Parse(ParseError),
    /// An intermediate value did not fit in `i128`.
    Overflow,
    /// A reduced value (or a rounded amount) left the permitted range.
    Range,
}

impl fmt::Display for RatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RatError::ZeroDenominator => f.write_str("zero denominator"),
            RatError::Parse(inner) => write!(f, "parse error: {inner}"),
            RatError::Overflow => f.write_str("intermediate overflow"),
            RatError::Range => f.write_str("value out of range"),
        }
    }
}

impl std::error::Error for RatError {}

/// An exact rational number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rat {
    num: i128,
    den: i128,
}

impl Rat {
    /// Largest magnitude allowed for a reduced numerator or denominator.
    pub const MAX_ABS: i128 = 1_000_000_000_000_000;
    /// Largest amount of paise a rounded money value may reach.
    pub const MAX_PAISE: i64 = 100_000_000_000;
    /// Largest number of significant digits a decimal string may carry.
    pub const MAX_SIGNIFICANT_DIGITS: usize = 12;
    /// Largest number of fractional digits a decimal string may carry.
    pub const MAX_FRACTION_DIGITS: usize = 9;

    /// Builds a canonical rational.
    ///
    /// The denominator must not be zero, `i128::MIN` is refused on either side
    /// (its absolute value does not exist in `i128`), common factors are
    /// cancelled first and only then is the magnitude bound applied.
    pub fn new(num: i128, den: i128) -> Result<Self, RatError> {
        if den == 0 {
            return Err(RatError::ZeroDenominator);
        }
        if num == i128::MIN || den == i128::MIN {
            return Err(RatError::Overflow);
        }
        let (num, den) = if den < 0 { (-num, -den) } else { (num, den) };
        if num == 0 {
            return Ok(Self { num: 0, den: 1 });
        }
        let common = gcd(num.unsigned_abs(), den.unsigned_abs()) as i128;
        let num = num / common;
        let den = den / common;
        if num.unsigned_abs() > Self::MAX_ABS as u128 || den as u128 > Self::MAX_ABS as u128 {
            return Err(RatError::Range);
        }
        Ok(Self { num, den })
    }

    /// Zero, in canonical form.
    pub const fn zero() -> Self {
        Self { num: 0, den: 1 }
    }

    /// One, in canonical form.
    pub const fn one() -> Self {
        Self { num: 1, den: 1 }
    }

    /// A whole amount of paise.
    pub fn from_paise(paise: i64) -> Result<Self, RatError> {
        Self::new(paise as i128, 1)
    }

    /// The numerator; negative when the value is negative.
    pub fn num(&self) -> i128 {
        self.num
    }

    /// The denominator; always positive.
    pub fn den(&self) -> i128 {
        self.den
    }

    /// Whether the value is exactly zero.
    pub fn is_zero(&self) -> bool {
        self.num == 0
    }

    /// Canonical `num/den` rendering.
    pub fn to_canonical_string(&self) -> String {
        format!("{}/{}", self.num, self.den)
    }

    /// Numerator and denominator as decimal strings, for a future wire DTO.
    pub fn to_string_parts(&self) -> (String, String) {
        (self.num.to_string(), self.den.to_string())
    }

    /// Sum, exactly.
    pub fn add(&self, other: &Rat) -> Result<Rat, RatError> {
        let common = gcd(self.den.unsigned_abs(), other.den.unsigned_abs()) as i128;
        let left = self.den / common;
        let right = other.den / common;
        let num = self
            .num
            .checked_mul(right)
            .and_then(|scaled| scaled.checked_add(other.num.checked_mul(left)?))
            .ok_or(RatError::Overflow)?;
        let den = common
            .checked_mul(left)
            .and_then(|scaled| scaled.checked_mul(right))
            .ok_or(RatError::Overflow)?;
        Rat::new(num, den)
    }

    /// Difference, exactly.
    pub fn sub(&self, other: &Rat) -> Result<Rat, RatError> {
        let common = gcd(self.den.unsigned_abs(), other.den.unsigned_abs()) as i128;
        let left = self.den / common;
        let right = other.den / common;
        let num = self
            .num
            .checked_mul(right)
            .and_then(|scaled| scaled.checked_sub(other.num.checked_mul(left)?))
            .ok_or(RatError::Overflow)?;
        let den = common
            .checked_mul(left)
            .and_then(|scaled| scaled.checked_mul(right))
            .ok_or(RatError::Overflow)?;
        Rat::new(num, den)
    }

    /// Product, exactly.
    pub fn mul(&self, other: &Rat) -> Result<Rat, RatError> {
        let cross_num = gcd(self.num.unsigned_abs(), other.den.unsigned_abs()) as i128;
        let cross_den = gcd(other.num.unsigned_abs(), self.den.unsigned_abs()) as i128;
        let num = (self.num / cross_num)
            .checked_mul(other.num / cross_den)
            .ok_or(RatError::Overflow)?;
        let den = (self.den / cross_den)
            .checked_mul(other.den / cross_num)
            .ok_or(RatError::Overflow)?;
        Rat::new(num, den)
    }

    /// Quotient, exactly. Dividing by zero is refused.
    pub fn div(&self, other: &Rat) -> Result<Rat, RatError> {
        if other.num == 0 {
            return Err(RatError::ZeroDenominator);
        }
        let cross_num = gcd(self.num.unsigned_abs(), other.num.unsigned_abs()) as i128;
        let cross_den = gcd(other.den.unsigned_abs(), self.den.unsigned_abs()) as i128;
        let num = (self.num / cross_num)
            .checked_mul(other.den / cross_den)
            .ok_or(RatError::Overflow)?;
        let den = (self.den / cross_den)
            .checked_mul(other.num / cross_num)
            .ok_or(RatError::Overflow)?;
        Rat::new(num, den)
    }

    /// Rounds a paise-valued rational to whole paise, half away from zero.
    ///
    /// Positive values round half up, negative values half away from zero
    /// (`-0.5` becomes `-1`), so the rounding is symmetric around zero. The
    /// result must fit `±Rat::MAX_PAISE`.
    pub fn round_to_paise(&self) -> Result<i64, RatError> {
        let quotient = self.num / self.den;
        let remainder = self.num % self.den;
        let rounded = if remainder.unsigned_abs() * 2 >= self.den as u128 {
            if self.num < 0 {
                quotient - 1
            } else {
                quotient + 1
            }
        } else {
            quotient
        };
        if rounded > Self::MAX_PAISE as i128 || rounded < -(Self::MAX_PAISE as i128) {
            return Err(RatError::Range);
        }
        Ok(rounded as i64)
    }

    /// Reads a plain decimal numeral.
    ///
    /// Policy: whitespace is trimmed from both ends; one optional leading `+`
    /// or `-` is accepted; the rest must be `digits` or `digits.digits` with
    /// at least one digit on each side of the point; at most 9 fractional
    /// digits; at most 12 significant digits, leading zeros excluded. Every
    /// other shape — exponent, `NaN`, `inf`, thousands separators, a second
    /// decimal point — is malformed. No currency factor is applied: `"10.50"`
    /// is 21/2, not 1050.
    pub fn parse_decimal(input: &str) -> Result<Self, RatError> {
        let trimmed = input.trim_matches(char::is_whitespace);
        if trimmed.is_empty() {
            return Err(RatError::Parse(ParseError::Empty));
        }
        let (negative, rest) = match trimmed.as_bytes()[0] {
            b'-' => (true, &trimmed[1..]),
            b'+' => (false, &trimmed[1..]),
            _ => (false, trimmed),
        };
        if rest.bytes().filter(|byte| *byte == b'.').count() > 1 {
            return Err(RatError::Parse(ParseError::Malformed));
        }
        let (int_part, frac_part) = match rest.split_once('.') {
            Some((int_part, frac_part)) => (int_part, frac_part),
            None => (rest, ""),
        };
        if int_part.is_empty() || (frac_part.is_empty() && rest.contains('.')) {
            return Err(RatError::Parse(ParseError::Malformed));
        }
        if !int_part.bytes().all(|byte| byte.is_ascii_digit())
            || !frac_part.bytes().all(|byte| byte.is_ascii_digit())
        {
            return Err(RatError::Parse(ParseError::Malformed));
        }
        if frac_part.len() > Self::MAX_FRACTION_DIGITS {
            return Err(RatError::Parse(ParseError::TooManyFractionDigits));
        }
        let significant = int_part.trim_start_matches('0').len() + frac_part.len();
        if significant > Self::MAX_SIGNIFICANT_DIGITS {
            return Err(RatError::Parse(ParseError::TooManySignificantDigits));
        }
        let stripped = int_part.trim_start_matches('0');
        let int_value: i128 = if stripped.is_empty() {
            0
        } else {
            match stripped.parse() {
                Ok(value) => value,
                Err(_) => return Err(RatError::Parse(ParseError::TooManySignificantDigits)),
            }
        };
        let frac_value: i128 = if frac_part.is_empty() {
            0
        } else {
            match frac_part.parse() {
                Ok(value) => value,
                Err(_) => return Err(RatError::Parse(ParseError::TooManyFractionDigits)),
            }
        };
        let scale = 10i128
            .checked_pow(frac_part.len() as u32)
            .ok_or(RatError::Overflow)?;
        let magnitude = int_value
            .checked_mul(scale)
            .and_then(|scaled| scaled.checked_add(frac_value))
            .ok_or(RatError::Overflow)?;
        let num = if negative { -magnitude } else { magnitude };
        Self::new(num, scale)
    }
}

impl PartialOrd for Rat {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Rat {
    /// Total order by value.
    ///
    /// Uses the continued-fraction (division/remainder) algorithm, so no cross
    /// product is ever formed and no comparison can overflow. The Euclidean
    /// remainder strictly shrinks the denominators, so it terminates.
    fn cmp(&self, other: &Self) -> Ordering {
        let sign_self = self.num.signum() as i8;
        let sign_other = other.num.signum() as i8;
        if sign_self != sign_other {
            return sign_self.cmp(&sign_other);
        }
        let magnitude = cmp_magnitude(
            self.num.unsigned_abs(),
            self.den.unsigned_abs(),
            other.num.unsigned_abs(),
            other.den.unsigned_abs(),
        );
        if sign_self < 0 {
            magnitude.reverse()
        } else {
            magnitude
        }
    }
}

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let rest = a % b;
        a = b;
        b = rest;
    }
    a
}

/// Compares `a/b` with `c/d` for non-negative `a`, `c` and positive `b`, `d`.
///
/// The continued-fraction algorithm: equal integer parts are peeled off and the
/// fractional parts are compared through their reciprocals, which reverses the
/// order, so the comparison never multiplies.
fn cmp_magnitude(mut a: u128, mut b: u128, mut c: u128, mut d: u128) -> Ordering {
    let mut invert = false;
    loop {
        let (quotient_self, remainder_self) = (a / b, a % b);
        let (quotient_other, remainder_other) = (c / d, c % d);
        if quotient_self != quotient_other {
            let ordering = quotient_self.cmp(&quotient_other);
            return if invert { ordering.reverse() } else { ordering };
        }
        if remainder_self == 0 && remainder_other == 0 {
            return Ordering::Equal;
        }
        if remainder_self == 0 {
            let ordering = Ordering::Less;
            return if invert { ordering.reverse() } else { ordering };
        }
        if remainder_other == 0 {
            let ordering = Ordering::Greater;
            return if invert { ordering.reverse() } else { ordering };
        }
        a = b;
        b = remainder_self;
        c = d;
        d = remainder_other;
        invert = !invert;
    }
}

#[cfg(test)]
mod tests {
    use super::{ParseError, Rat, RatError};
    use std::cmp::Ordering;

    // Exact conversion factors, expressed as reduced rationals.
    // 1 inch = 0.0254 m ; 1 foot = 0.3048 m ; 1 sqft = 0.09290304 m^2
    const INCH_M: (i128, i128) = (127, 5000);
    const FOOT_M: (i128, i128) = (381, 1250);
    const SQFT_M2: (i128, i128) = (145161, 1562500);

    fn rat(num: i128, den: i128) -> Rat {
        Rat::new(num, den).expect("legal rat")
    }

    fn gcd(mut a: u128, mut b: u128) -> u128 {
        while b != 0 {
            let t = a % b;
            a = b;
            b = t;
        }
        a
    }

    fn assert_canonical(r: &Rat) {
        assert!(r.den() > 0, "denominator must be positive: {r:?}");
        assert!(
            r.num().unsigned_abs() <= Rat::MAX_ABS as u128,
            "numerator out of bound: {r:?}"
        );
        assert!(
            r.den() as u128 <= Rat::MAX_ABS as u128,
            "denominator out of bound: {r:?}"
        );
        assert_eq!(
            gcd(r.num().unsigned_abs(), r.den() as u128),
            1,
            "not reduced: {r:?}"
        );
    }

    // ---------------------------------------------------------------- goldens

    #[test]
    fn exact_unit_factors_stay_canonical() {
        for (num, den) in [INCH_M, FOOT_M, SQFT_M2] {
            let r = rat(num, den);
            assert_eq!(r.num(), num);
            assert_eq!(r.den(), den);
            assert_canonical(&r);
        }
    }

    #[test]
    fn twelve_inches_by_twelve_inches_is_exactly_one_sqft() {
        let inch = rat(INCH_M.0, INCH_M.1);
        let sqft = rat(SQFT_M2.0, SQFT_M2.1);
        let side = inch.mul(&rat(12, 1)).expect("12in");
        assert_eq!(side.num(), FOOT_M.0);
        assert_eq!(side.den(), FOOT_M.1);
        let area_m2 = side.mul(&side).expect("area");
        assert_eq!(area_m2, sqft);
        assert_eq!(area_m2.div(&sqft).expect("ratio").num(), 1);
    }

    #[test]
    fn thirteen_by_seven_inches_is_ninety_one_over_144_sqft() {
        let inch = rat(INCH_M.0, INCH_M.1);
        let sqft = rat(SQFT_M2.0, SQFT_M2.1);
        let w = inch.mul(&rat(13, 1)).expect("13in");
        let h = inch.mul(&rat(7, 1)).expect("7in");
        let area_sqft = w.mul(&h).expect("area").div(&sqft).expect("ratio");
        assert_eq!(area_sqft.num(), 91);
        assert_eq!(area_sqft.den(), 144);
    }

    #[test]
    fn thirteen_by_seven_chain_matches_acceptance_numbers() {
        let area_sqft = rat(91, 144);
        let qty = area_sqft.mul(&rat(100, 1)).expect("x100");
        assert_eq!(qty.num(), 2275);
        assert_eq!(qty.den(), 36);
        let total = qty.mul(&rat(1050, 1)).expect("x1050");
        assert_eq!(total.num(), 398125);
        assert_eq!(total.den(), 6);
        assert_eq!(total.round_to_paise().expect("paise"), 66354);
    }

    #[test]
    fn rate_from_total_and_back_to_total_is_exact() {
        let total_paise = rat(105000, 1);
        let rate = total_paise.div(&rat(100, 1)).expect("rate");
        assert_eq!(rate.num(), 1050);
        assert_eq!(rate.den(), 1);
        let back = rate.mul(&rat(200, 1)).expect("total");
        assert_eq!(back.num(), 210000);
        assert_eq!(back.den(), 1);
        assert_eq!(back.round_to_paise().expect("paise"), 210000);
    }

    #[test]
    fn derived_rate_keeps_its_third_and_recombines_exactly() {
        let total_paise = rat(100000, 1);
        let rate = total_paise.div(&rat(3, 1)).expect("rate");
        assert_eq!(rate.num(), 100000);
        assert_eq!(rate.den(), 3);
        let back = rate.mul(&rat(3, 1)).expect("total");
        assert_eq!(back.num(), 100000);
        assert_eq!(back.den(), 1);
        assert_eq!(back.round_to_paise().expect("paise"), 100000);
    }

    #[test]
    fn derived_rate_with_near_equal_denominator_is_accepted() {
        let r = Rat::new(1000000000, 999999999).expect("accepted");
        assert_eq!(r.num(), 1000000000);
        assert_eq!(r.den(), 999999999);
        assert_canonical(&r);
    }

    // ----------------------------------------------------------------- bounds

    #[test]
    fn bound_applies_after_cancellation() {
        assert_eq!(
            rat(1_000_000_000_000_000, 1_000_000_000_000_000),
            Rat::one()
        );
        assert_eq!(
            rat(2_000_000_000_000_000, 2_000_000_000_000_000),
            Rat::one()
        );
        let edge = rat(10_000_000_000_000_000, 10);
        assert_eq!(edge.num(), 1_000_000_000_000_000);
        assert_eq!(edge.den(), 1);
        assert_eq!(Rat::new(10_000_000_000_000_001, 10), Err(RatError::Range));
        assert_eq!(Rat::new(1, 10_000_000_000_000_001), Err(RatError::Range));
        assert_eq!(Rat::new(10_000_000_000_000_001, 1), Err(RatError::Range));
    }

    #[test]
    fn zero_denominator_and_i128_min_are_rejected() {
        assert_eq!(Rat::new(1, 0), Err(RatError::ZeroDenominator));
        assert_eq!(Rat::new(0, 0), Err(RatError::ZeroDenominator));
        assert_eq!(Rat::new(i128::MIN, 1), Err(RatError::Overflow));
        assert_eq!(Rat::new(1, i128::MIN), Err(RatError::Overflow));
        assert_eq!(Rat::new(i128::MIN, i128::MIN), Err(RatError::Overflow));
        assert_eq!(rat(1, 2).div(&Rat::zero()), Err(RatError::ZeroDenominator));
    }

    #[test]
    fn negative_denominator_is_normalised() {
        let r = rat(3, -6);
        assert_eq!(r.num(), -1);
        assert_eq!(r.den(), 2);
        assert_eq!(r, rat(-1, 2));
    }

    // ------------------------------------------------------------------ money

    #[test]
    fn money_rounds_half_away_from_zero() {
        assert_eq!(rat(1, 2).round_to_paise().expect("paise"), 1);
        assert_eq!(rat(3, 2).round_to_paise().expect("paise"), 2);
        assert_eq!(rat(-1, 2).round_to_paise().expect("paise"), -1);
        assert_eq!(rat(-3, 2).round_to_paise().expect("paise"), -2);
        assert_eq!(rat(1, 3).round_to_paise().expect("paise"), 0);
        assert_eq!(rat(-1, 3).round_to_paise().expect("paise"), 0);
        assert_eq!(rat(0, 1).round_to_paise().expect("paise"), 0);
    }

    #[test]
    fn money_result_is_bounded() {
        assert_eq!(
            rat(100_000_000_000, 1).round_to_paise().expect("paise"),
            100_000_000_000
        );
        assert_eq!(
            rat(100_000_000_001, 1).round_to_paise(),
            Err(RatError::Range)
        );
        assert_eq!(
            rat(-100_000_000_001, 1).round_to_paise(),
            Err(RatError::Range)
        );
    }

    // ------------------------------------------------------------------ parse

    #[test]
    fn parse_accepts_plain_decimals() {
        let a = Rat::parse_decimal("12.50").expect("parse");
        assert_eq!(a.num(), 25);
        assert_eq!(a.den(), 2);
        assert_eq!(Rat::parse_decimal("12").expect("parse").num(), 12);
        let b = Rat::parse_decimal("0.5").expect("parse");
        assert_eq!(b.num(), 1);
        assert_eq!(b.den(), 2);
        let c = Rat::parse_decimal("-3.25").expect("parse");
        assert_eq!(c.num(), -13);
        assert_eq!(c.den(), 4);
        assert_eq!(Rat::parse_decimal("+7").expect("parse").num(), 7);
        let d = Rat::parse_decimal("  8.125  ").expect("parse");
        assert_eq!(d.num(), 65);
        assert_eq!(d.den(), 8);
    }

    #[test]
    fn parse_rejects_empty_and_malformed_input() {
        assert_eq!(
            Rat::parse_decimal(""),
            Err(RatError::Parse(ParseError::Empty))
        );
        assert_eq!(
            Rat::parse_decimal("   "),
            Err(RatError::Parse(ParseError::Empty))
        );
        for bad in [
            "abc", "1.2.3", "1e5", "1E5", "NaN", "nan", "inf", "-inf", "1.", ".5", "1 000", "--1",
            "+-1", "1,000", "0x10", "1/2", "12%",
        ] {
            assert_eq!(
                Rat::parse_decimal(bad),
                Err(RatError::Parse(ParseError::Malformed)),
                "input {bad:?} must be rejected as malformed"
            );
        }
    }

    #[test]
    fn parse_enforces_digit_limits() {
        assert!(Rat::parse_decimal("123456789012").is_ok());
        assert_eq!(
            Rat::parse_decimal("1234567890123"),
            Err(RatError::Parse(ParseError::TooManySignificantDigits))
        );
        assert!(Rat::parse_decimal("1.123456789").is_ok());
        assert_eq!(
            Rat::parse_decimal("1.1234567890"),
            Err(RatError::Parse(ParseError::TooManyFractionDigits))
        );
        assert_eq!(
            Rat::parse_decimal("0.123456789012"),
            Err(RatError::Parse(ParseError::TooManyFractionDigits))
        );
        // Beyond 2^53: rejected, never silently rounded through f64.
        assert_eq!(
            Rat::parse_decimal("9007199254740993"),
            Err(RatError::Parse(ParseError::TooManySignificantDigits))
        );
    }

    #[test]
    fn parse_does_not_round_through_f64() {
        let a = Rat::parse_decimal("0.1").expect("parse");
        let b = Rat::parse_decimal("0.2").expect("parse");
        let c = Rat::parse_decimal("0.3").expect("parse");
        assert_eq!(a.num(), 1);
        assert_eq!(a.den(), 10);
        assert_eq!(a.add(&b).expect("sum"), c);
    }

    #[test]
    fn parse_zero_normalises() {
        for s in ["0", "-0", "0.000", "0.0"] {
            let r = Rat::parse_decimal(s).expect("parse");
            assert_eq!(r.num(), 0);
            assert_eq!(r.den(), 1);
            assert!(r.is_zero());
        }
    }

    // ------------------------------------------------------------- comparison

    #[test]
    fn ordering_is_exact() {
        let third = rat(1, 3);
        let half = rat(1, 2);
        let two_thirds = rat(2, 3);
        assert!(third < half);
        assert!(half < two_thirds);
        assert!(two_thirds > half);
        assert_eq!(third.cmp(&half), Ordering::Less);
        assert_eq!(half.cmp(&third), Ordering::Greater);
        assert_eq!(half.cmp(&rat(2, 4)), Ordering::Equal);
        assert_eq!(half.cmp(&half), Ordering::Equal);
        assert!(rat(-1, 2) < rat(0, 1));
        assert!(rat(0, 1) < rat(1, 2));
        assert!(rat(-1, 2) < rat(-1, 3));
        assert!(rat(-1, 3) > rat(-1, 2));
    }

    #[test]
    fn ordering_holds_near_the_bound() {
        let a = rat(999_999_999_999_999, 999_999_999_999_998);
        let b = rat(999_999_999_999_999, 999_999_999_999_997);
        let c = rat(999_999_999_999_998, 999_999_999_999_999);
        assert!(a < b);
        assert!(a > c);
        assert_eq!(a.cmp(&b), Ordering::Less);
    }

    #[test]
    fn canonical_string_and_wire_parts() {
        let r = rat(91, 144);
        assert_eq!(r.to_canonical_string(), "91/144");
        assert_eq!(r.to_string_parts(), ("91".to_string(), "144".to_string()));
        assert_eq!(rat(5, 1).to_canonical_string(), "5/1");
    }

    // -------------------------------------------------------------- properties

    fn lcg(state: &mut u64) -> u64 {
        *state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        *state >> 33
    }

    fn samples(seed: u64, count: usize) -> Vec<Rat> {
        let mut state = seed;
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            let n = (lcg(&mut state) % 2001) as i128 - 1000;
            let d = (lcg(&mut state) % 997) as i128 + 1;
            out.push(rat(n, d));
        }
        out
    }

    #[test]
    fn property_algebra_and_canonical_form_hold() {
        let set = samples(0x5eed_1234_9abc_def0, 64);
        for a in &set {
            for b in &set {
                let sum = a.add(b).expect("sum");
                let diff = a.sub(b).expect("diff");
                let prod = a.mul(b).expect("prod");
                assert_canonical(&sum);
                assert_canonical(&diff);
                assert_canonical(&prod);
                assert_eq!(a.add(b).expect("sum"), b.add(a).expect("sum"));
                assert_eq!(a.mul(b).expect("prod"), b.mul(a).expect("prod"));
                assert_eq!(a.sub(b).expect("diff").add(b).expect("sum"), *a);
                assert_eq!(a.mul(&Rat::one()).expect("prod"), *a);
                assert_eq!(a.add(&Rat::zero()).expect("sum"), *a);
                if !a.is_zero() {
                    assert_eq!(a.div(a).expect("div"), Rat::one());
                }
            }
        }
    }

    #[test]
    fn property_ordering_matches_cross_product_oracle() {
        let set = samples(0x1234_5678_9abc_def0, 64);
        for a in &set {
            for b in &set {
                let expected = (a.num() * b.den()).cmp(&(b.num() * a.den()));
                assert_eq!(a.cmp(b), expected);
                assert_eq!(a.cmp(b), b.cmp(a).reverse());
                assert_eq!(a == b, expected == Ordering::Equal);
            }
        }
    }

    #[test]
    fn property_money_rounding_matches_oracle() {
        let set = samples(0x0bad_c0de_dead_beef, 500);
        for r in &set {
            let got = r.round_to_paise().expect("paise");
            let expected = if r.num() >= 0 {
                (2 * r.num() + r.den()) / (2 * r.den())
            } else {
                -((2 * -r.num() + r.den()) / (2 * r.den()))
            };
            assert_eq!(got, expected as i64, "num {} den {}", r.num(), r.den());
        }
    }
}
