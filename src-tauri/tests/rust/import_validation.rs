//! Regression tests for the CSV importer's numeric input guards.
//!
//! Before these, `"inf".parse::<f64>()` yielded `f64::INFINITY`, which passed
//! the importer's `qty > 0.0 && !qty.is_nan()` check. The value then reached
//! `insert_stock_movement`, so `stock_balances.qty` became `Inf` — and every
//! later `available < requested` comparison against `Inf`/`NaN` is false, i.e.
//! stock checks silently stop working for that item forever.

use paintkiduakan_lib::commands::import::{finite_qty, parse_paise};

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
