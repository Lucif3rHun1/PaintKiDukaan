//! Money-invariant regression tests for `sales::create_sale_return`.
//!
//! Returns reduce the net receivable without changing the sealed invoice total.

use crate::common::*;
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
            entered_unit_id: None,
            refund_paise,
            refund_line_paise: None,
            shade_note: None,
        }],
    }
}

fn exact_ret(sale_id: i64, lines: &[(i64, f64, i64)]) -> CreateSaleReturnPayload {
    let total = lines.iter().map(|line| line.2).sum();
    let modes = if total > 0 {
        vec![pay("cash", total)]
    } else {
        vec![]
    };
    let mut payload = ret_lines(
        sale_id,
        lines.iter().map(|&(id, qty, _)| (id, qty, 0)).collect(),
        modes,
    );
    for (line, &(_, _, amount)) in payload.lines.iter_mut().zip(lines) {
        line.refund_line_paise = Some(amount);
    }
    payload
}

fn refund_state(db: &Db, sale_id: i64) -> (i64, i64, i64, i64, i64) {
    db.with_raw(|c| {
        c.query_row(
            "SELECT total, paid_amount,
                    (SELECT COUNT(*) FROM sale_returns),
                    (SELECT COUNT(*) FROM sale_return_payments),
                    (SELECT COALESCE(SUM(last_serial), 0) FROM daily_counters WHERE prefix = 'RET')
             FROM sales WHERE id = ?1",
            [sale_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .unwrap()
    })
}

#[test]
fn bill_discount_caps_the_full_refund_and_mixed_tenders_reduce_only_cash_paid() {
    let fx = setup();
    let id = create_final_bill(
        &fx.db,
        CASHIER_ID,
        NewSale {
            bill_discount: 300,
            ..final_sale(
                Some(CUSTOMER_ID),
                TEST_DAY,
                500,
                vec![pay("cash", 500)],
                vec![item_line(ITEM_RED_ID, 3.0, 500)],
            )
        },
    )
    .unwrap();
    let item = &sales::get(&fx.db, id).unwrap().unwrap().items[0];
    assert_eq!(item.refund_net_paise, Some(1200));
    assert_eq!(item.refunded_paise, Some(0));
    let over = ret(id, item.id, 3.0, 500, vec![pay("balance", 1500)]);
    assert!(matches!(
        create_sale_return(&fx.db, OWNER_ID, over),
        Err(sales::ReturnError::RefundExceedsPrice {
            refund: 1500,
            allowed: 1200,
            ..
        })
    ));

    let mut exact = exact_ret(id, &[(item.id, 3.0, 1200)]);
    exact.payment_modes = vec![pay("cash", 500), pay("balance", 700)];
    let return_id = create_sale_return(&fx.db, OWNER_ID, exact).unwrap();
    let posted = sales::get_return(&fx.db, return_id).unwrap().unwrap();
    assert_eq!(posted.refund_total, 1200);
    assert_eq!(posted.lines[0].refund_line_paise, Some(1200));
    assert_eq!(refund_state(&fx.db, id), (1200, 0, 1, 2, 1));
    assert_eq!(sales::get(&fx.db, id).unwrap().unwrap().net_total_paise, 0);
    assert_eq!(customer_outstanding_in_db(&fx.db, CUSTOMER_ID), 0);
    assert_eq!(stock_qty(&fx.db, ITEM_RED_ID, LOCATION_ID), PRELOADED_STOCK);
}

#[test]
fn invoice_discount_residue_follows_line_order_including_formula_lines() {
    let fx = setup();
    let formula_id = fx.db.with_raw(|c| {
        c.execute(
            "INSERT INTO formulas (id_code,name,retail_price_paise) VALUES ('FORM-ALLOCATION','Tint',3)",
            [],
        )
        .unwrap();
        c.last_insert_rowid()
    });
    let mut item = item_line(ITEM_RED_ID, 1.0, 4);
    item.line_discount = 1;
    let formula = sales::CartLine {
        kind: "formula".into(),
        formula_id: Some(formula_id),
        qty: 1.0,
        unit_type: "pc".into(),
        ..Default::default()
    };
    let id = create_final_bill(
        &fx.db,
        CASHIER_ID,
        NewSale {
            bill_discount: 1,
            ..final_sale(
                None,
                TEST_DAY,
                8,
                vec![pay("cash", 8)],
                vec![item.clone(), item, formula],
            )
        },
    )
    .unwrap();
    let sale = sales::get(&fx.db, id).unwrap().unwrap();
    let caps: Vec<_> = sale
        .items
        .iter()
        .map(|line| (line.kind.as_str(), line.refund_net_paise))
        .collect();
    assert_eq!(
        caps,
        [("item", Some(3)), ("item", Some(3)), ("formula", Some(2))]
    );
    let payload = exact_ret(
        id,
        &[(sale.items[1].id, 1.0, 3), (sale.items[0].id, 1.0, 3)],
    );
    create_sale_return(&fx.db, OWNER_ID, payload).unwrap();
    assert_eq!(refund_state(&fx.db, id), (8, 2, 1, 1, 1));
    assert_eq!(sales::get(&fx.db, id).unwrap().unwrap().net_total_paise, 2);
}

#[test]
fn an_overflowing_invoice_is_rejected_instead_of_sealing_an_unverifiable_refund_cap() {
    let fx = setup();
    let maximum = i64::MAX;
    let res = create_final_bill(
        &fx.db,
        CASHIER_ID,
        NewSale {
            bill_discount: maximum - 100,
            ..final_sale(
                None,
                TEST_DAY,
                100,
                vec![pay("cash", 100)],
                vec![item_line(ITEM_RED_ID, 1.0, maximum); 3],
            )
        },
    );
    assert!(
        matches!(
            res,
            Err(sales::SaleError::Input(
                paintkiduakan_lib::error::AppError::Validation(_)
            ))
        ),
        "{res:?}"
    );
    assert_eq!(stock_qty(&fx.db, ITEM_RED_ID, LOCATION_ID), PRELOADED_STOCK);
    let counts = fx.db.with_raw(|c| {
        c.query_row(
            "SELECT (SELECT COUNT(*) FROM sales),(SELECT COUNT(*) FROM sale_returns)",
            [],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )
        .unwrap()
    });
    assert_eq!(counts, (0, 0));
}

fn residue_sale(db: &Db) -> (i64, i64) {
    let mut line = item_line(ITEM_RED_ID, 3.0, 1000);
    line.line_discount = 1;
    let id = create_final_bill(
        db,
        CASHIER_ID,
        final_sale(None, TEST_DAY, 2999, vec![pay("cash", 2999)], vec![line]),
    )
    .unwrap();
    (id, sale_item_ids(db, id)[0])
}

#[test]
fn refund_retry_does_not_repeat_tender_restock_or_return_number() {
    use paintkiduakan_lib::commands::auth::AppState;
    use paintkiduakan_lib::error::AppError;
    use tauri::Manager;

    let fx = setup();
    let (id, item) = residue_sale(&fx.db);
    let app = app_with_db(fx.db, OWNER_ID, "owner");
    let state = app.state::<AppState>();
    let refund = |key: &str, amount| {
        let payload = exact_ret(id, &[(item, 1.0, amount)]);
        sales::cmd_create_sale_return(state.clone(), payload, key.into())
    };
    let key = request_id();
    let first = refund(&key, 999).unwrap();
    assert_eq!(refund(&key, 999).unwrap(), first);
    assert_app_error(refund(&key, 1000), |e| matches!(e, AppError::Conflict(_)));
    assert_ne!(refund(&request_id(), 999).unwrap(), first);
    let db = state.db.lock().unwrap().take().unwrap();
    assert_eq!(refund_state(&db, id), (2999, 1001, 2, 2, 2));
    assert_eq!(
        stock_qty(&db, ITEM_RED_ID, LOCATION_ID),
        PRELOADED_STOCK - 1.0
    );
}

#[test]
fn whole_and_split_returns_pay_the_same_exact_2999_paise() {
    for parts in [&[(3.0, 2999)][..], &[(1.0, 999), (1.0, 1000), (1.0, 1000)]] {
        let fx = setup();
        let (id, item) = residue_sale(&fx.db);
        for &(qty, amount) in parts {
            let ret_id =
                create_sale_return(&fx.db, OWNER_ID, exact_ret(id, &[(item, qty, amount)]))
                    .unwrap();
            let posted = sales::get_return(&fx.db, ret_id).unwrap().unwrap();
            assert_eq!(posted.refund_total, amount);
        }
        let sale = sales::get(&fx.db, id).unwrap().unwrap();
        assert_eq!(
            (sale.total, sale.paid_amount, sale.net_total_paise),
            (2999, 0, 0)
        );
        assert_eq!(sale.items[0].refunded_paise, Some(2999));
        assert_eq!(sale.items[0].returned_qty, 3.0);
    }
}

#[test]
fn exact_caps_track_duplicate_lines_and_allow_only_earned_catch_up() {
    let fx = setup();
    let (id, item) = residue_sale(&fx.db);
    let too_much = exact_ret(id, &[(item, 1.0, 0), (item, 1.0, 2000)]);
    assert!(matches!(
        create_sale_return(&fx.db, OWNER_ID, too_much),
        Err(sales::ReturnError::RefundExceedsPrice {
            line: 1,
            allowed: 1999,
            ..
        })
    ));
    assert_eq!(refund_state(&fx.db, id), (2999, 2999, 0, 0, 0));
    let zero = create_sale_return(&fx.db, OWNER_ID, exact_ret(id, &[(item, 1.0, 0)])).unwrap();
    let zero = sales::get_return(&fx.db, zero).unwrap().unwrap();
    assert!(zero.payment_modes.is_empty());
    assert_eq!(zero.lines[0].refund_line_paise, Some(0));
    assert_eq!(
        stock_qty(&fx.db, ITEM_RED_ID, LOCATION_ID),
        PRELOADED_STOCK - 2.0
    );

    let too_much = exact_ret(id, &[(item, 1.0, 2000)]);
    assert!(matches!(
        create_sale_return(&fx.db, OWNER_ID, too_much),
        Err(sales::ReturnError::RefundExceedsPrice { allowed: 1999, .. })
    ));
    let valid = exact_ret(id, &[(item, 1.0, 1999), (item, 1.0, 1000)]);
    create_sale_return(&fx.db, OWNER_ID, valid).unwrap();
    assert_eq!(refund_state(&fx.db, id), (2999, 0, 2, 1, 2));
    assert!(matches!(
        create_sale_return(&fx.db, OWNER_ID, exact_ret(id, &[(item, 1.0, 0)])),
        Err(sales::ReturnError::QtyExceedsSold { .. })
    ));
    assert_eq!(stock_qty(&fx.db, ITEM_RED_ID, LOCATION_ID), PRELOADED_STOCK);
}

#[test]
fn exact_tender_mismatch_and_failed_payment_leave_return_transaction_untouched() {
    let fx = setup();
    let (id, item) = residue_sale(&fx.db);
    let mut mismatch = exact_ret(id, &[(item, 3.0, 2999)]);
    mismatch.payment_modes = vec![pay("cash", 2997)];
    assert!(matches!(
        create_sale_return(&fx.db, OWNER_ID, mismatch),
        Err(sales::ReturnError::ModesSumMismatch {
            got: 2997,
            want: 2999
        })
    ));
    fx.db.with_raw(|c| {
        c.execute_batch(
            "CREATE TRIGGER reject_return_tender BEFORE INSERT ON sale_return_payments
             BEGIN SELECT RAISE(ABORT, 'test tender failure'); END;",
        )
        .unwrap();
    });
    assert!(matches!(
        create_sale_return(&fx.db, OWNER_ID, exact_ret(id, &[(item, 3.0, 2999)])),
        Err(sales::ReturnError::Db(_))
    ));
    assert_eq!(refund_state(&fx.db, id), (2999, 2999, 0, 0, 0));
    assert_eq!(
        stock_qty(&fx.db, ITEM_RED_ID, LOCATION_ID),
        PRELOADED_STOCK - 3.0
    );
    assert_eq!(
        sales::get(&fx.db, id).unwrap().unwrap().items[0].returned_qty,
        0.0,
    );
}

#[test]
fn return_uses_its_event_day_for_the_closed_day_guard() {
    use paintkiduakan_lib::error::AppError;

    let fx = setup();
    let (id, item) = residue_sale(&fx.db);
    fx.db.with_raw(|c| {
        c.execute(
            "INSERT INTO day_close (day, location_id, created_at, updated_at) VALUES (?1, ?2, 0, 0)",
            rusqlite::params![TEST_DAY, LOCATION_ID],
        )
        .unwrap();
    });
    let mut payload = exact_ret(id, &[(item, 3.0, 2999)]);
    let err = create_sale_return(&fx.db, OWNER_ID, payload.clone()).unwrap_err();
    assert!(matches!(AppError::from(err), AppError::Conflict(_)));
    assert_eq!(refund_state(&fx.db, id), (2999, 2999, 0, 0, 0));
    assert_eq!(
        stock_qty(&fx.db, ITEM_RED_ID, LOCATION_ID),
        PRELOADED_STOCK - 3.0
    );

    let next_day = chrono::NaiveDate::parse_from_str(TEST_DAY, "%Y-%m-%d")
        .unwrap()
        .succ_opt()
        .unwrap()
        .to_string();
    payload.date = Some(next_day.clone());
    let ret_id = create_sale_return(&fx.db, OWNER_ID, payload).unwrap();
    assert_eq!(
        sales::get_return(&fx.db, ret_id).unwrap().unwrap().date,
        next_day
    );
    assert_eq!(refund_state(&fx.db, id), (2999, 0, 1, 1, 1));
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
    assert_eq!(sale_total(&fx.db, sale_id), 100_000);
    assert_eq!(
        sales::get(&fx.db, sale_id)
            .unwrap()
            .unwrap()
            .net_total_paise,
        70_000
    );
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
fn balance_refund_cannot_exceed_the_discounted_line() {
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
    assert!(matches!(
        res,
        Err(sales::ReturnError::RefundExceedsPrice { .. })
    ));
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
    let res = create_sale_return(
        &fx.db,
        OWNER_ID,
        ret(0, 0, 5.0, 10_000, vec![pay("cash", 50_000)]),
    );
    assert!(matches!(
        res,
        Err(sales::ReturnError::StandaloneNotSupported)
    ));
    assert_eq!(stock_qty(&fx.db, ITEM_RED_ID, LOCATION_ID), PRELOADED_STOCK);

    // A line without a source sale item is rejected the same way.
    let res = create_sale_return(
        &fx.db,
        OWNER_ID,
        ret(1, 0, 1.0, 10_000, vec![pay("cash", 10_000)]),
    );
    assert!(matches!(
        res,
        Err(sales::ReturnError::StandaloneNotSupported)
    ));
}

// ---------------------------------------------------------------------------
// Per-bin restock: a return must land where the goods left
// ---------------------------------------------------------------------------
//
// Sale picking is per-ITEM and one line can drain several bins, so the old
// "one unordered `LIMIT 1` location for the whole return" restocked goods into
// bins they were never in. The item total stayed right, so nothing alerted —
// the per-location counts just quietly stopped matching the shelves.
//
// Rule under test: reverse against the sale's OWN movements for that item,
// draining the largest outstanding one first, minus whatever earlier returns
// against the same sale already put back.

use paintkiduakan_lib::db::Db;

fn new_location(db: &Db, name: &str) -> i64 {
    db.with_raw(|c| {
        c.execute(
            "INSERT INTO locations (name, zone, is_default, is_active, created_at, updated_at) \
             VALUES (?1, NULL, 0, 1, 0, 0)",
            rusqlite::params![name],
        )
        .expect("insert location");
        c.last_insert_rowid()
    })
}

/// A fresh item with NO seeded stock, so each test owns its bin layout instead
/// of unwinding the fixture's 100 units at location 1.
fn new_item(db: &Db, sku: &str) -> i64 {
    seed_stock_item(db, sku, "pc", "per_unit")
}

/// `sale_items.id` for a sale, in line order — the FK a return line needs.
fn sale_item_ids(db: &Db, sale_id: i64) -> Vec<i64> {
    db.with_raw(|c| {
        let mut stmt = c
            .prepare("SELECT id FROM sale_items WHERE sale_id = ?1 ORDER BY line_order, id")
            .expect("prepare sale_items");
        let rows = stmt
            .query_map(rusqlite::params![sale_id], |r| r.get::<_, i64>(0))
            .expect("query sale_items");
        rows.map(|r| r.expect("sale_item row")).collect()
    })
}

/// Build a return payload over arbitrary (sale_item_id, qty, refund_paise)
/// lines. `ret` above only covers the single-line ITEM_RED case.
fn ret_lines(
    sale_id: i64,
    lines: Vec<(i64, f64, i64)>,
    modes: Vec<PaymentSplit>,
) -> CreateSaleReturnPayload {
    CreateSaleReturnPayload {
        sale_id,
        customer_id: None,
        date: Some(TEST_DAY.into()),
        reason: Some("bin regression".into()),
        payment_modes: modes,
        owner_pin: String::new(),
        lines: lines
            .into_iter()
            .map(|(sale_item_id, qty, refund_paise)| CreateSaleReturnLine {
                sale_item_id,
                item_id: None,
                qty,
                entered_unit_id: None,
                refund_paise,
                refund_line_paise: None,
                shade_note: None,
            })
            .collect(),
    }
}

/// The invariant the wrong-bin restock quietly broke, and that M-INLINE-044
/// turns into a hard abort on the next outward movement.
fn assert_no_negative_bins(db: &Db) {
    let worst: f64 = db.with_raw(|c| {
        c.query_row(
            "SELECT COALESCE(MIN(qty), 0.0) FROM stock_balances",
            [],
            |r| r.get(0),
        )
        .expect("min balance")
    });
    assert!(
        worst >= 0.0,
        "a bin went negative: min stock_balances.qty = {worst}"
    );
}

#[test]
fn two_items_sold_from_two_bins_are_each_returned_to_their_own_bin() {
    let fx = setup();
    let godown = new_location(&fx.db, "Godown");
    let x = new_item(&fx.db, "BIN-X");
    let y = new_item(&fx.db, "BIN-Y");
    stock_in(&fx.db, x, godown, 10.0);
    stock_in(&fx.db, y, LOCATION_ID, 10.0);

    // One invoice for both: X can only come from the Godown, Y only from the
    // Counter, so the sale writes movements at two different locations.
    let sale_id = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            TEST_DAY,
            200_000,
            vec![pay("cash", 200_000)],
            vec![item_line(x, 10.0, 10_000), item_line(y, 10.0, 10_000)],
        ),
    )
    .expect("two-item bill");
    assert_eq!(stock_qty(&fx.db, x, godown), 0.0);
    assert_eq!(stock_qty(&fx.db, y, LOCATION_ID), 0.0);

    let items = sale_item_ids(&fx.db, sale_id);
    create_sale_return(
        &fx.db,
        OWNER_ID,
        ret_lines(
            sale_id,
            vec![(items[0], 10.0, 10_000), (items[1], 10.0, 10_000)],
            vec![pay("cash", 200_000)],
        ),
    )
    .expect("full return");

    // Before the fix the unordered `LIMIT 1` sent BOTH items to one location:
    // that bin grew phantom stock of an item it never held, the other stayed
    // empty, and only the item totals looked right.
    assert_eq!(
        stock_qty(&fx.db, x, godown),
        10.0,
        "X must go back to the Godown"
    );
    assert_eq!(
        stock_qty(&fx.db, x, LOCATION_ID),
        0.0,
        "X was never at the Counter"
    );
    assert_eq!(
        stock_qty(&fx.db, y, LOCATION_ID),
        10.0,
        "Y must go back to the Counter"
    );
    assert_eq!(
        stock_qty(&fx.db, y, godown),
        0.0,
        "Y was never in the Godown"
    );
    assert_no_negative_bins(&fx.db);
}

#[test]
fn line_split_across_two_bins_is_fully_returned_to_both() {
    let fx = setup();
    let godown = new_location(&fx.db, "Godown");
    let z = new_item(&fx.db, "BIN-Z");
    stock_in(&fx.db, z, LOCATION_ID, 6.0);
    stock_in(&fx.db, z, godown, 4.0);

    // No single bin covers 10, so the sale drains both: -6 Counter, -4 Godown.
    let sale_id = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            TEST_DAY,
            100_000,
            vec![pay("cash", 100_000)],
            vec![item_line(z, 10.0, 10_000)],
        ),
    )
    .expect("split bill");
    assert_eq!(stock_qty(&fx.db, z, LOCATION_ID), 0.0);
    assert_eq!(stock_qty(&fx.db, z, godown), 0.0);

    let items = sale_item_ids(&fx.db, sale_id);
    create_sale_return(
        &fx.db,
        OWNER_ID,
        ret_lines(
            sale_id,
            vec![(items[0], 10.0, 10_000)],
            vec![pay("cash", 100_000)],
        ),
    )
    .expect("full return");

    assert_eq!(stock_qty(&fx.db, z, LOCATION_ID), 6.0);
    assert_eq!(stock_qty(&fx.db, z, godown), 4.0);
    assert_no_negative_bins(&fx.db);
}

#[test]
fn repeated_partial_returns_refill_each_bin_exactly_once() {
    let fx = setup();
    let godown = new_location(&fx.db, "Godown");
    let z = new_item(&fx.db, "BIN-P");
    stock_in(&fx.db, z, LOCATION_ID, 6.0);
    stock_in(&fx.db, z, godown, 4.0);

    let sale_id = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            TEST_DAY,
            100_000,
            vec![pay("cash", 100_000)],
            vec![item_line(z, 10.0, 10_000)],
        ),
    )
    .expect("split bill");
    let line = sale_item_ids(&fx.db, sale_id)[0];

    // First partial: largest outstanding sale movement first, so all 5 land on
    // the Counter (6 out) and none on the Godown (4 out).
    create_sale_return(
        &fx.db,
        OWNER_ID,
        ret_lines(
            sale_id,
            vec![(line, 5.0, 10_000)],
            vec![pay("cash", 50_000)],
        ),
    )
    .expect("first partial");
    assert_eq!(stock_qty(&fx.db, z, LOCATION_ID), 5.0);
    assert_eq!(stock_qty(&fx.db, z, godown), 0.0);

    // Second partial sees the headroom the first left (Counter 1, Godown 4),
    // so it must not restock the full 10 anywhere — together the two returns
    // put back exactly what left each bin.
    create_sale_return(
        &fx.db,
        OWNER_ID,
        ret_lines(
            sale_id,
            vec![(line, 5.0, 10_000)],
            vec![pay("cash", 50_000)],
        ),
    )
    .expect("second partial");
    assert_eq!(
        stock_qty(&fx.db, z, LOCATION_ID),
        6.0,
        "Counter back to pre-sale"
    );
    assert_eq!(stock_qty(&fx.db, z, godown), 4.0, "Godown back to pre-sale");
    assert_no_negative_bins(&fx.db);
}

#[test]
fn return_against_a_sale_with_no_stock_movements_leaves_all_bins_untouched() {
    let fx = setup();
    // Neither the default location nor the other stocked bin has provenance
    // for the sold units.
    let godown = new_location(&fx.db, "Godown");
    let orphan = new_item(&fx.db, "BIN-ORPHAN");
    stock_in(&fx.db, orphan, godown, 3.0);

    // Seal a bill with line snapshots but no movements, without deleting history.
    let sale_id = fx.db.with_raw(|c| {
        seed_sale_without_movements(
            c,
            "INV/NOSTOCK/1",
            final_sale(
                None,
                TEST_DAY,
                20_000,
                vec![pay("cash", 20_000)],
                vec![item_line(orphan, 2.0, 10_000)],
            ),
            0,
        )
    });
    let line = sale_item_ids(&fx.db, sale_id)[0];

    let result = create_sale_return(
        &fx.db,
        OWNER_ID,
        ret_lines(
            sale_id,
            vec![(line, 2.0, 10_000)],
            vec![pay("cash", 20_000)],
        ),
    );
    assert!(
        matches!(result, Err(sales::ReturnError::RefundCapUnknown(0))),
        "{result:?}"
    );
    assert_eq!(refund_state(&fx.db, sale_id), (20_000, 20_000, 0, 0, 0));
    assert_eq!(stock_qty(&fx.db, orphan, LOCATION_ID), 0.0);
    assert_eq!(
        stock_qty(&fx.db, orphan, godown),
        3.0,
        "the untouched bin stays put"
    );
    assert_no_negative_bins(&fx.db);
}

/// Two lines naming the same `sale_item_id` used to clear the qty cap
/// independently: each read `sale_return_lines` before anything was written,
/// so each saw nothing already returned. Together they refunded twice what the
/// line sold, and the restock plan pushed the bin past the headroom it is
/// documented never to exceed. The UI merges by item, but
/// `cmd_create_sale_return` is a cashier-level IPC command that takes the
/// payload as given.
#[test]
fn duplicate_lines_in_one_payload_cannot_return_the_same_units_twice() {
    let fx = setup();
    let d = new_item(&fx.db, "BIN-D");
    stock_in(&fx.db, d, LOCATION_ID, 10.0);

    let sale_id = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            TEST_DAY,
            100_000,
            vec![pay("cash", 100_000)],
            vec![item_line(d, 10.0, 10_000)],
        ),
    )
    .expect("final bill");
    assert_eq!(stock_qty(&fx.db, d, LOCATION_ID), 0.0);

    let line = sale_item_ids(&fx.db, sale_id)[0];
    // Both lines refund ₹50/unit, so the refund total is exactly the sale
    // total and every refund cap passes. The qty cap is the only guard that
    // can reject this payload.
    let res = create_sale_return(
        &fx.db,
        OWNER_ID,
        ret_lines(
            sale_id,
            vec![(line, 10.0, 5_000), (line, 10.0, 5_000)],
            vec![pay("cash", 100_000)],
        ),
    );

    let Err(err) = res else {
        panic!("duplicate lines must be rejected");
    };
    match err {
        sales::ReturnError::QtyExceedsSold {
            line: i,
            requested,
            already,
            sold,
        } => {
            assert_eq!(i, 1, "the second line is the one that exceeds");
            assert_eq!(requested, 10.0);
            assert_eq!(
                already, 10.0,
                "the first line's 10 units must be carried forward within the payload"
            );
            assert_eq!(sold, 10.0);
        }
        other => panic!("expected QtyExceedsSold, got {other:?}"),
    }

    // Rejected before any write: no phantom restock, no return row.
    assert_eq!(stock_qty(&fx.db, d, LOCATION_ID), 0.0);
    let return_rows: i64 = fx.db.with_raw(|c| {
        c.query_row("SELECT COUNT(*) FROM sale_returns", [], |r| {
            r.get::<_, i64>(0)
        })
        .expect("count returns")
    });
    assert_eq!(
        return_rows, 0,
        "a rejected payload must write no return row"
    );
    assert_no_negative_bins(&fx.db);
}
