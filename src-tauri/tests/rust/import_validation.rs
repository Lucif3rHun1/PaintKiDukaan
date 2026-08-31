//! Regression tests for the CSV importer's numeric input guards.
//!
//! Before these, `"inf".parse::<f64>()` yielded `f64::INFINITY`, which passed
//! the importer's `qty > 0.0 && !qty.is_nan()` check. The value then reached
//! `insert_stock_movement`, so `stock_balances.qty` became `Inf` — and every
//! later `available < requested` comparison against `Inf`/`NaN` is false, i.e.
//! stock checks silently stop working for that item forever.

use paintkiduakan_lib::commands::import::{finite_qty, parse_paise, parse_qty, MAX_IMPORT_QTY};

#[test]
fn non_finite_qty_cells_are_rejected() {
    for cell in ["inf", "Inf", "INF", "+inf", "-inf", "infinity", "NaN", "nan"] {
        assert_eq!(parse_qty(cell), None, "{cell:?} must not parse as a qty");
    }
}

#[test]
fn absurdly_large_qty_cells_are_rejected() {
    // 30 digits: parses to a finite f64 (~1e29) but is far past any real stock.
    assert_eq!(parse_qty("999999999999999999999999999999"), None);
    assert_eq!(parse_qty("1e30"), None);
    // The bound itself is inclusive; one order of magnitude past it is not.
    assert_eq!(parse_qty("1000000000"), Some(MAX_IMPORT_QTY));
    assert_eq!(parse_qty("10000000000"), None);
}

#[test]
fn ordinary_qty_cells_still_parse() {
    assert_eq!(parse_qty(" 12 "), Some(12.0));
    assert_eq!(parse_qty("1,250"), Some(1250.0));
    assert_eq!(parse_qty("2.5"), Some(2.5));
    // Non-positive is still a validation failure, as before.
    assert_eq!(parse_qty("0"), None);
    assert_eq!(parse_qty("-3"), None);
    assert_eq!(parse_qty("abc"), None);
}

#[test]
fn finite_qty_guards_the_stock_cell_which_may_be_zero_or_negative() {
    assert!(finite_qty(0.0));
    assert!(finite_qty(-5.0));
    assert!(!finite_qty(f64::INFINITY));
    assert!(!finite_qty(f64::NEG_INFINITY));
    assert!(!finite_qty(f64::NAN));
    assert!(!finite_qty(1e30));
}

#[test]
fn parse_paise_does_not_overflow_on_long_numeric_cells() {
    // 30 digits: does not even fit an i64.
    assert_eq!(parse_paise("999999999999999999999999999999"), None);
    // Fits i64 but `* 100` would wrap (release builds run overflow-checks=off).
    assert_eq!(parse_paise("9223372036854775807"), None);
    assert_eq!(parse_paise("92233720368547758.99"), None);
    // Ordinary amounts are untouched.
    assert_eq!(parse_paise("250.50"), Some(25_050));
    assert_eq!(parse_paise("₹1,250"), Some(125_000));
    assert_eq!(parse_paise("Rs. 500/-"), Some(50_000));
    assert_eq!(parse_paise("-12.25"), Some(-1_225));
}
