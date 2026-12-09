//! Regression suite for: balance tender in returns + SaleItem.returned_qty
//! plus mixed cash/balance tender decomposition.

use paintkiduakan_lib::commands::sales as sales_mod;
use paintkiduakan_lib::db::Db;

#[path = "rust/common.rs"]
mod common;
use common::*;

fn seed_customer(db: &Db, id: i64, phone: &str) {
    db.with_raw(|c| {
        c.execute(
            "INSERT INTO customers (id, name, phone, opening_balance_paise, created_at, updated_at) \
             VALUES (?1, ?2, ?3, 0, 0, 0)",
            rusqlite::params![id, format!("Customer {id}"), phone],
        ).unwrap();
    });
}

fn seed_final_sale(db: &Db, customer_id: Option<i64>) {
    let id = sales_mod::create_final_bill(
        db,
        OWNER_ID,
        final_sale(
            customer_id,
            TEST_DAY,
            1000,
            vec![pay("cash", 1000)],
            vec![item_line(ITEM_RED_ID, 10.0, 100)],
        ),
    )
    .unwrap();
    assert_eq!(id, 1);
}

#[test]
fn sale_return_balance_tender_does_not_decrement_paid_amount() {
    // Refund paid entirely via balance tender — sale.paid_amount must NOT change
    // because no cash flowed; the return ledger carries the balance adjustment.
    let db = setup().db;
    seed_customer(&db, 10, "phone-paid-no-decrement");
    seed_final_sale(&db, Some(10)); // fully paid

    let payload = sales_mod::CreateSaleReturnPayload {
        sale_id: 1,
        customer_id: Some(10),
        date: None,
        reason: Some("balance refund".into()),
        payment_modes: vec![sales_mod::PaymentSplit {
            mode: "balance".into(),
            amount: 300,
        }],
        owner_pin: String::new(),
        lines: vec![sales_mod::CreateSaleReturnLine {
            sale_item_id: 1,
            item_id: Some(1),
            qty: 3.0,
            entered_unit_id: None,
            refund_paise: 100,
            refund_line_paise: None,
            shade_note: None,
        }],
    };
    let _ = sales_mod::create_sale_return(&db, 1, payload).unwrap();

    let paid_after: i64 = db.with_raw(|c| {
        c.query_row("SELECT paid_amount FROM sales WHERE id = 1", [], |r| {
            r.get(0)
        })
        .unwrap()
    });
    assert_eq!(
        paid_after, 1000,
        "balance tender must not decrement paid_amount"
    );
}

#[test]
fn sale_return_balance_tender_shrinks_net_total_not_customer_payments() {
    let db = setup().db;
    seed_customer(&db, 11, "phone-balance-writes");
    seed_final_sale(&db, Some(11));

    let payload = sales_mod::CreateSaleReturnPayload {
        sale_id: 1,
        customer_id: Some(11),
        date: None,
        reason: Some("balance refund".into()),
        payment_modes: vec![sales_mod::PaymentSplit {
            mode: "balance".into(),
            amount: 300,
        }],
        owner_pin: String::new(),
        lines: vec![sales_mod::CreateSaleReturnLine {
            sale_item_id: 1,
            item_id: Some(1),
            qty: 3.0,
            entered_unit_id: None,
            refund_paise: 100,
            refund_line_paise: None,
            shade_note: None,
        }],
    };
    let _ = sales_mod::create_sale_return(&db, 1, payload).unwrap();

    // B2: customer_payments is SUBTRACTED from outstanding, so a positive row
    // here would clear the customer's arrears on top of taking the goods back.
    // The balance share reduces the net total without rewriting the invoice.
    let (cnt, total): (i64, i64) = db.with_raw(|c| {
        let cnt: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM customer_payments WHERE customer_id = 11",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let total: i64 = c
            .query_row("SELECT total FROM sales WHERE id = 1", [], |r| r.get(0))
            .unwrap();
        (cnt, total)
    });
    assert_eq!(
        cnt, 0,
        "a refund must never write a positive customer_payments row"
    );
    assert_eq!(
        total, 1000,
        "balance refund does not rewrite the original invoice"
    );
    assert_eq!(
        sales_mod::get(&db, 1).unwrap().unwrap().net_total_paise,
        700
    );
}

#[test]
fn sale_return_mixed_cash_and_balance_only_decrements_paid_by_cash_share() {
    let db = setup().db;
    seed_customer(&db, 12, "phone-mixed-cash-balance");
    seed_final_sale(&db, Some(12)); // fully paid

    // Refund 300 (200 cash back, 100 balance). Sale.paid_amount should drop by 200 only.
    let payload = sales_mod::CreateSaleReturnPayload {
        sale_id: 1,
        customer_id: Some(12),
        date: None,
        reason: Some("split refund".into()),
        payment_modes: vec![
            sales_mod::PaymentSplit {
                mode: "cash".into(),
                amount: 200,
            },
            sales_mod::PaymentSplit {
                mode: "balance".into(),
                amount: 100,
            },
        ],
        owner_pin: String::new(),
        lines: vec![sales_mod::CreateSaleReturnLine {
            sale_item_id: 1,
            item_id: Some(1),
            qty: 3.0,
            entered_unit_id: None,
            refund_paise: 100,
            refund_line_paise: None,
            shade_note: None,
        }],
    };
    let _ = sales_mod::create_sale_return(&db, 1, payload).unwrap();

    let paid_after: i64 = db.with_raw(|c| {
        c.query_row("SELECT paid_amount FROM sales WHERE id = 1", [], |r| {
            r.get(0)
        })
        .unwrap()
    });
    assert_eq!(paid_after, 800, "paid_amount drops by the cash share only");

    let total_after: i64 = db.with_raw(|c| {
        c.query_row("SELECT total FROM sales WHERE id = 1", [], |r| r.get(0))
            .unwrap()
    });
    assert_eq!(
        total_after, 1000,
        "the original invoice total stays immutable"
    );
    assert_eq!(
        sales_mod::get(&db, 1).unwrap().unwrap().net_total_paise,
        700
    );
}

#[test]
fn sale_item_returned_qty_reflects_aggregate_across_returns() {
    let db = setup().db;
    seed_final_sale(&db, None);

    // No returns yet — returned_qty should be 0 for the item.
    let initial = sales_mod::get(&db, 1).unwrap().unwrap();
    assert_eq!(initial.items[0].returned_qty, 0.0);

    // Return 4 units.
    let payload = sales_mod::CreateSaleReturnPayload {
        sale_id: 1,
        customer_id: None,
        date: None,
        reason: None,
        payment_modes: vec![sales_mod::PaymentSplit {
            mode: "cash".into(),
            amount: 400,
        }],
        owner_pin: String::new(),
        lines: vec![sales_mod::CreateSaleReturnLine {
            sale_item_id: 1,
            item_id: Some(1),
            qty: 4.0,
            entered_unit_id: None,
            refund_paise: 100,
            refund_line_paise: None,
            shade_note: None,
        }],
    };
    sales_mod::create_sale_return(&db, 1, payload).unwrap();

    let after = sales_mod::get(&db, 1).unwrap().unwrap();
    assert_eq!(after.items[0].returned_qty, 4.0);
}

#[test]
fn sale_return_takes_back_the_rest_of_a_partly_returned_kg_line() {
    // 0.1 + 0.2 is 0.30000000000000004 in f64: the last 0.2 kg of a 0.3 kg
    // line must still come back, and nothing past it.
    let db = setup().db;
    let item = seed_stock_item(&db, "RETURN-KG", "kg", "kg");
    stock_in(&db, item, LOCATION_ID, 0.3);
    let line = sales_mod::CartLine {
        unit_type: "kg".into(),
        ..item_line(item, 0.3, 10_000)
    };
    let sale_id = sales_mod::create_final_bill(
        &db,
        OWNER_ID,
        final_sale(None, TEST_DAY, 3000, vec![pay("cash", 3000)], vec![line]),
    )
    .unwrap();
    let line_id = sales_mod::get(&db, sale_id).unwrap().unwrap().items[0].id;
    let ret = |qty: f64| {
        let refund = (qty * 10000.0).round() as i64;
        sales_mod::create_sale_return(
            &db,
            1,
            sales_mod::CreateSaleReturnPayload {
                sale_id,
                customer_id: None,
                date: None,
                reason: None,
                payment_modes: vec![sales_mod::PaymentSplit {
                    mode: "cash".into(),
                    amount: refund,
                }],
                owner_pin: String::new(),
                lines: vec![sales_mod::CreateSaleReturnLine {
                    sale_item_id: line_id,
                    item_id: Some(item),
                    qty,
                    entered_unit_id: None,
                    refund_paise: 10000,
                    refund_line_paise: None,
                    shade_note: None,
                }],
            },
        )
    };
    ret(0.1).expect("first 0.1 kg");
    ret(0.2).expect("the remaining 0.2 kg");
    assert!(
        matches!(
            ret(0.001),
            Err(sales_mod::ReturnError::QtyExceedsSold { .. })
        ),
        "nothing is left to return"
    );
}
