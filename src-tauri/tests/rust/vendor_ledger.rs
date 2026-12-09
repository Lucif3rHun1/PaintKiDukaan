//! Integration tests for vendor ledger commands (C3).
//!
//! Covers `vendor_outstanding_impl` and `record_vendor_payment` flow.

use crate::common::*;
use paintkiduakan_lib::commands::vendor_ledger::vendor_outstanding_impl;

#[test]
fn vendor_outstanding_with_purchases_and_payments() {
    let f = setup();
    seed_paid_receipt(&f.db, 1.0, 8000, TEST_DAY);
    record_vendor_payment_impl(
        &f.db,
        &f.owner,
        vendor_payment(VENDOR_ID, 3000, "bank", TEST_DAY),
    )
    .unwrap();
    let out = vendor_outstanding_impl(&f.db, VENDOR_ID).unwrap();
    assert_eq!(out.opening_balance, 0);
    assert_eq!(out.total_purchases, 8000);
    assert_eq!(out.total_payments, 3000);
    assert_eq!(out.outstanding, 5000);
}

#[test]
fn vendor_outstanding_no_activity() {
    let f = setup();
    let out = vendor_outstanding_impl(&f.db, VENDOR_ID).unwrap();
    assert_eq!(out.outstanding, 0);
}

/// Guard for the above: the fixture vendor and both inline tests of
/// `compute_outstanding_tx` seed `opening_balance_paise = 0`, so dropping the
/// opening balance from the production formula used to leave every test in the
/// repo green while under-reporting a migrated vendor's dues everywhere.
#[test]
fn vendor_payment_outstanding_includes_opening_balance() {
    let f = setup();
    let opening: i64 = 5_000_000;
    f.db.with_raw(|c| {
        c.execute(
            "UPDATE vendors SET opening_balance_paise = ?1 WHERE id = ?2",
            rusqlite::params![opening, VENDOR_ID],
        )
        .expect("seed opening balance");
    });

    let paid: i64 = 200_000;
    let outstanding = record_vendor_payment_impl(
        &f.db,
        &f.owner,
        vendor_payment(VENDOR_ID, paid, "cash", TEST_DAY),
    )
    .expect("payment should record");

    assert_eq!(outstanding, opening - paid);
    assert_eq!(vendor_outstanding_in_db(&f.db, VENDOR_ID), outstanding);
}
