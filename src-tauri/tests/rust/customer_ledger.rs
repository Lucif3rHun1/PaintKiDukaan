//! Integration tests for the customer ledger commands (C3).
//!
//! Covers the Tauri commands in `customer_ledger.rs`: `customer_ledger`,
//! `customer_outstanding` and `record_customer_payment`. Tests drive the `_impl` functions directly
//! against a real SQLCipher in-memory DB (same production schema).

use crate::common::*;
use paintkiduakan_lib::commands::customer_ledger::{
    customer_ledger_impl, customer_outstanding_impl, record_customer_payment_impl,
    RecordCustomerPayment,
};
use paintkiduakan_lib::error::AppError;

// ============================================================================
// customer_ledger_impl — running-balance khata
// ============================================================================

#[test]
fn ledger_runs_oldest_first_and_closes_on_outstanding() {
    let f = setup();
    // One sale (debit), one payment (credit), another sale.
    create_sale_for_customer(&f, "INV-1", 1000, 0);
    record_payment(&f, CUSTOMER_ID, 300, "cash");
    create_sale_for_customer(&f, "INV-2", 500, 0);

    let ledger = customer_ledger_impl(&f.db, CUSTOMER_ID, None, None).unwrap();
    assert_eq!(ledger.opening_balance_paise, 0);
    let refs: Vec<_> = ledger.rows.iter().map(|r| r.ref_no.as_deref()).collect();
    // Same day as the bills, but backdated to that day's midnight, so it sorts first.
    assert_eq!(refs, vec![None, Some("INV-1"), Some("INV-2")]);
    assert_eq!(ledger.closing_balance_paise, 1200); // 1000 + 500 - 300
    assert_eq!(
        ledger.closing_balance_paise,
        customer_outstanding_impl(&f.db, CUSTOMER_ID)
            .unwrap()
            .outstanding
    );
}

// ============================================================================
// customer_outstanding_impl
// ============================================================================

#[test]
fn outstanding_with_opening_plus_sales_minus_payments() {
    let f = setup();
    // Opening is 0 (from fixture).
    create_sale_for_customer(&f, "INV-1", 2000, 500);
    record_payment(&f, CUSTOMER_ID, 300, "upi");

    let out = customer_outstanding_impl(&f.db, CUSTOMER_ID).unwrap();
    assert_eq!(out.opening_balance_paise, 0);
    assert_eq!(out.billed_total, 2000);
    assert_eq!(out.received_counter, 500); // paid_amount on the sale
    assert_eq!(out.received_khata, 300); // standalone payment
    assert_eq!(out.outstanding, 1200); // 0 + 2000 - 500 - 300
}

// ============================================================================
// record_customer_payment_impl
// ============================================================================

#[test]
fn record_payment_reduces_outstanding() {
    let f = setup();
    create_sale_for_customer(&f, "INV-1", 1000, 0);
    let out1 = customer_outstanding_impl(&f.db, CUSTOMER_ID).unwrap();
    assert_eq!(out1.outstanding, 1000);

    let out2 = record_customer_payment_impl(
        &f.db,
        &f.owner,
        RecordCustomerPayment {
            customer_id: CUSTOMER_ID,
            amount: 400,
            mode: "cash".into(),
            date: "2026-07-24".into(),
            note: None,
            reference: None,
            sale_id: None,
        },
    )
    .unwrap();
    assert_eq!(out2.received_khata, 400);
    assert_eq!(out2.outstanding, 600); // 1000 - 400
}

#[test]
fn record_payment_rejects_zero_amount() {
    let f = setup();
    let res = record_customer_payment_impl(
        &f.db,
        &f.owner,
        RecordCustomerPayment {
            customer_id: CUSTOMER_ID,
            amount: 0,
            mode: "cash".into(),
            date: "2026-07-24".into(),
            note: None,
            reference: None,
            sale_id: None,
        },
    );
    assert!(matches!(res, Err(AppError::Validation(_))));
}

#[test]
fn record_payment_rejects_empty_mode() {
    let f = setup();
    let res = record_customer_payment_impl(
        &f.db,
        &f.owner,
        RecordCustomerPayment {
            customer_id: CUSTOMER_ID,
            amount: 100,
            mode: "".into(),
            date: "2026-07-24".into(),
            note: None,
            reference: None,
            sale_id: None,
        },
    );
    assert!(matches!(res, Err(AppError::Validation(_))));
}

// ============================================================================
// Helpers (test-local, not in common.rs since these tests are new)
// ============================================================================

fn create_sale_for_customer(f: &Fixture, no: &str, total: i64, paid: i64) {
    // Each call stamps a later created_at than the last so the ledger's
    // newest-first ordering is deterministic; a fixed literal would tie.
    static TICK: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    let at = now_ms() + TICK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // Direct SQL insert — no CartLine needed for ledger tests.
    f.db.with_raw(|c| {
        c.execute(
            "INSERT INTO sales (no, customer_id, status, user_id, subtotal, bill_discount, total, paid_amount, date, created_at, updated_at) VALUES (?1, ?2, 'final', ?3, ?4, 0, ?4, ?5, '2026-07-24', ?6, ?6)",
            rusqlite::params![no, CUSTOMER_ID, OWNER_ID, total, paid, at],
        )
        .unwrap();
    });
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn record_payment(f: &Fixture, customer_id: i64, amount: i64, mode: &str) {
    record_customer_payment_impl(
        &f.db,
        &f.owner,
        RecordCustomerPayment {
            customer_id,
            amount,
            mode: mode.into(),
            date: "2026-07-24".into(),
            note: None,
            reference: None,
            sale_id: None,
        },
    )
    .unwrap();
}
