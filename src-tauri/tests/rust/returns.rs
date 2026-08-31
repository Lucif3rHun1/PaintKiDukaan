//! Money-invariant regression tests for `sales::create_sale_return`.
//!
//! Outstanding is DERIVED (`opening + SUM(sales.total - sales.paid_amount)
//! - SUM(customer_payments)`), so a refund must shrink the SALE — see the
//! money model comment in `commands/sales/return_sale.rs`.

mod common;

use common::*;
use paintkiduakan_lib::commands::sales::{
    self, create_final_bill, create_sale_return, CreateSaleReturnLine, CreateSaleReturnPayload,
    NewSale, PaymentSplit,
};

/// Build a return payload against one sale line.
fn ret(
    sale_id: i64,
    sale_item_id: i64,
    qty: f64,
    refund_paise: i64,
    modes: Vec<PaymentSplit>,
) -> CreateSaleReturnPayload {
    CreateSaleReturnPayload {
        sale_id,
        customer_id: None,
        date: Some(TEST_DAY.into()),
        reason: Some("regression".into()),
        payment_modes: modes,
        owner_pin: String::new(),
        lines: vec![CreateSaleReturnLine {
            sale_item_id,
            item_id: Some(ITEM_RED_ID),
            qty,
            refund_paise,
            shade_note: None,
        }],
    }
}

// ---- B1 -------------------------------------------------------------------

#[test]
fn refund_on_fully_paid_sale_leaves_zero_outstanding() {
    let fx = setup();
    // ₹1000 (100_000 paise) sale to a customer, paid in full in cash.
    let sale_id = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            Some(CUSTOMER_ID),
            TEST_DAY,
            100_000,
            vec![pay("cash", 100_000)],
            vec![item_line(ITEM_RED_ID, 10.0, 10_000)],
        ),
    )
    .expect("final bill");
    assert_eq!(customer_outstanding_in_db(&fx.db, CUSTOMER_ID), 0);

    // Return ₹300 of goods with a ₹300 cash refund.
    create_sale_return(
        &fx.db,
        OWNER_ID,
        ret(sale_id, 1, 3.0, 10_000, vec![pay("cash", 30_000)]),
    )
    .expect("return");

    // Before the fix `total` stayed at 100_000 while `paid_amount` dropped to
    // 70_000, leaving the customer owing ₹300 for goods they handed back.
    assert_eq!(
        customer_outstanding_in_db(&fx.db, CUSTOMER_ID),
        0,
        "a fully-paid sale refunded in cash must leave nothing outstanding"
    );
    assert_eq!(sale_total(&fx.db, sale_id), 70_000);
    assert_eq!(stock_qty(&fx.db, ITEM_RED_ID, LOCATION_ID), 93.0);
}

// ---- B2 -------------------------------------------------------------------

#[test]
fn balance_refund_reduces_receivable_instead_of_crediting_customer() {
    let fx = setup();
    // ₹1000 credit sale: nothing paid.
    let sale_id = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            Some(CUSTOMER_ID),
            TEST_DAY,
            0,
            vec![],
            vec![item_line(ITEM_RED_ID, 10.0, 10_000)],
        ),
    )
    .expect("credit sale");
    assert_eq!(customer_outstanding_in_db(&fx.db, CUSTOMER_ID), 100_000);

    // Return ₹300 of goods against the running balance.
    create_sale_return(
        &fx.db,
        OWNER_ID,
        ret(sale_id, 1, 3.0, 10_000, vec![pay("balance", 30_000)]),
    )
    .expect("return");

    // Before the fix a POSITIVE customer_payments row was written, and the
    // ledger SUBTRACTS those — the customer owed 70_000 AND kept a 30_000
    // credit, i.e. the shop paid twice.
    assert_eq!(customer_outstanding_in_db(&fx.db, CUSTOMER_ID), 70_000);
    let payment_rows: i64 = fx.db.with_raw(|c| {
        c.query_row(
            "SELECT COUNT(*) FROM customer_payments WHERE customer_id = ?1",
            rusqlite::params![CUSTOMER_ID],
            |r| r.get(0),
        )
        .unwrap()
    });
    assert_eq!(payment_rows, 0, "a refund must not look like a payment");
}

// ---- B3 -------------------------------------------------------------------

#[test]
fn balance_refund_cannot_exceed_the_sale_total() {
    let fx = setup();
    // 2 units @ ₹100 less a ₹50 bill discount = ₹150 receivable, unpaid.
    let sale_id = create_final_bill(
        &fx.db,
        CASHIER_ID,
        NewSale {
            bill_discount: 5_000,
            ..final_sale(
                Some(CUSTOMER_ID),
                TEST_DAY,
                0,
                vec![],
                vec![item_line(ITEM_RED_ID, 2.0, 10_000)],
            )
        },
    )
    .expect("discounted credit sale");
    assert_eq!(sale_total(&fx.db, sale_id), 15_000);

    // Returning both units at list price refunds ₹200 against a ₹150 sale.
    // The cash cap never applied here (paid_amount is 0), so before the fix
    // this one call wiped ₹50 off the customer's unrelated arrears.
    let res = create_sale_return(
        &fx.db,
        OWNER_ID,
        ret(sale_id, 1, 2.0, 10_000, vec![pay("balance", 20_000)]),
    );
    assert!(matches!(res, Err(sales::ReturnError::OverRefund { .. })));
    assert_eq!(customer_outstanding_in_db(&fx.db, CUSTOMER_ID), 15_000);
}

// ---- B4 -------------------------------------------------------------------

#[test]
fn refund_above_the_price_charged_is_rejected() {
    let fx = setup();
    let sale_id = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            TEST_DAY,
            10_000,
            vec![pay("cash", 10_000)],
            vec![item_line(ITEM_RED_ID, 1.0, 10_000)],
        ),
    )
    .expect("final bill");

    // One unit sold at ₹100, refunded at ₹100.01.
    let res = create_sale_return(
        &fx.db,
        OWNER_ID,
        ret(sale_id, 1, 1.0, 10_001, vec![pay("cash", 10_001)]),
    );
    assert!(matches!(
        res,
        Err(sales::ReturnError::RefundExceedsPrice { .. })
    ));
    assert_eq!(stock_qty(&fx.db, ITEM_RED_ID, LOCATION_ID), 99.0);
}

// ---- B5 -------------------------------------------------------------------

#[test]
fn standalone_return_is_rejected_and_mints_no_stock() {
    let fx = setup();
    // sale_id <= 0 skipped the sale-exists check, the qty cap and the refund
    // cap while still writing a `return` stock movement.
    let res = create_sale_return(&fx.db, OWNER_ID, ret(0, 0, 5.0, 10_000, vec![pay("cash", 50_000)]));
    assert!(matches!(
        res,
        Err(sales::ReturnError::StandaloneNotSupported)
    ));
    assert_eq!(stock_qty(&fx.db, ITEM_RED_ID, LOCATION_ID), PRELOADED_STOCK);

    // A line without a source sale item is rejected the same way.
    let res = create_sale_return(&fx.db, OWNER_ID, ret(1, 0, 1.0, 10_000, vec![pay("cash", 10_000)]));
    assert!(matches!(
        res,
        Err(sales::ReturnError::StandaloneNotSupported)
    ));
}
