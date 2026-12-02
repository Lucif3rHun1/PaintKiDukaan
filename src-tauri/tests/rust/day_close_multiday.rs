//! Multi-day simulation: day-close chains, refunds across days, history.
//!
//! The production clock is faked by passing explicit `date` strings — no wall
//! time, no sleeps. Tests run against a real SQLCipher database with the
//! production schema (see `common.rs`).
//!
//! Covered: opening carry-forward over a 3-day chain, per-day double-close
//! rejection, future-date rejection, a day-2 cash refund attributed to day 2
//! only (not rewriting day 1), return history surviving day-close, and the
//! current backdated-sale behavior (pinned as an observed gap, not a fix).

use crate::common::*;
use paintkiduakan_lib::commands::day_close::{
    cash_sales_all_users_for, last_opening_shop, trigger_day_close_shop, DayCloseError,
};
use paintkiduakan_lib::commands::sales::{
    create_final_bill, create_sale_return, CreateSaleReturnLine, CreateSaleReturnPayload,
    PaymentSplit,
};

const D1: &str = TEST_DAY; // "2026-06-19"
const D2: &str = "2026-06-20";
const D3: &str = "2026-06-21";

/// `sale_items.id` for a sale, in line order — the FK a return line needs.
fn sale_item_ids(db: &paintkiduakan_lib::db::Db, sale_id: i64) -> Vec<i64> {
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

/// Cash sale of `amount_paise` on `day`: 1 unit of RED priced at the amount.
fn cash_sale(day: &str, amount_paise: i64) -> paintkiduakan_lib::commands::sales::NewSale {
    final_sale(
        None,
        day,
        amount_paise,
        vec![pay("cash", amount_paise)],
        vec![item_line(ITEM_RED_ID, 1.0, amount_paise)],
    )
}

fn close(
    day: &str,
    opening: i64,
    counted: i64,
) -> paintkiduakan_lib::commands::day_close::NewDayClose {
    close_day(day, opening, counted)
}

// ---- 3-day carry-forward chain ----------------------------------------------

/// Three simulated days: each close's counted cash becomes the next day's
/// opening prefill, and each row keeps its own day's takings.
#[test]
fn three_day_chain_carry_forward() {
    let fx = setup();

    // Day 1: ₹1000 cash in, drawer opened at ₹500 → counted ₹1500.
    let _ = create_final_bill(&fx.db, CASHIER_ID, cash_sale(D1, 1_000)).expect("D1 sale");
    trigger_day_close_shop(&fx.db, close(D1, 500, 1_500)).expect("D1 close");
    assert_eq!(last_opening_shop(&fx.db, D2).expect("prefill D2"), 1_500);

    // Day 2: ₹200 cash + ₹300 upi, opened at the D1 counted ₹1500.
    let _ = create_final_bill(&fx.db, CASHIER_ID, cash_sale(D2, 200)).expect("D2 cash sale");
    let _ = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            D2,
            300,
            vec![pay("upi", 300)],
            vec![item_line(ITEM_BLUE_ID, 1.0, 300)],
        ),
    )
    .expect("D2 upi sale");
    trigger_day_close_shop(&fx.db, close(D2, 1_500, 1_700)).expect("D2 close");

    let d2 = day_close_for(&fx.db, D2, LOCATION_ID).expect("D2 row");
    assert_eq!(d2.opening_cash_paise, 1_500);
    assert_eq!(d2.cash_sales_paise, 200);
    assert_eq!(d2.upi_sales_paise, 300);
    assert_eq!(d2.closing_cash_paise, 1_700);
    assert_eq!(d2.variance_paise, 0);

    // Day 3 prefill follows the chain; day 1 row is untouched by day 2.
    assert_eq!(last_opening_shop(&fx.db, D3).expect("prefill D3"), 1_700);
    let d1 = day_close_for(&fx.db, D1, LOCATION_ID).expect("D1 row");
    assert_eq!(d1.cash_sales_paise, 1_000);
    assert_eq!(d1.actual_cash_paise, 1_500);
}

#[test]
fn double_close_rejected_per_day_but_next_day_stays_open() {
    let fx = setup();
    trigger_day_close_shop(&fx.db, close(D1, 0, 0)).expect("D1 close");
    let res = trigger_day_close_shop(&fx.db, close(D1, 0, 0));
    assert!(matches!(res, Err(DayCloseError::AlreadyClosed { .. })));
    // The rejection is per-day: day 2 still closes.
    trigger_day_close_shop(&fx.db, close(D2, 0, 0)).expect("D2 close");
}

#[test]
fn future_day_close_rejected() {
    let fx = setup();
    let res = trigger_day_close_shop(&fx.db, close("2999-01-01", 0, 0));
    assert!(matches!(res, Err(DayCloseError::FutureDate { .. })));
}

// ---- Refunds across days ----------------------------------------------------

/// A day-2 cash refund against a day-1 sale leaves the day-1 close intact and
/// is attributed to day 2 only.
#[test]
fn day2_cash_refund_hits_day2_summary_only() {
    let fx = setup();
    // Day 1: ₹1000 cash sale (10 units @ ₹100), closed exactly.
    let sale_id = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            D1,
            1_000,
            vec![pay("cash", 1_000)],
            vec![item_line(ITEM_RED_ID, 10.0, 100)],
        ),
    )
    .expect("D1 sale");
    trigger_day_close_shop(&fx.db, close(D1, 0, 1_000)).expect("D1 close");

    // Day 2: hand back ₹300 cash for 3 units.
    let line = sale_item_ids(&fx.db, sale_id)[0];
    create_sale_return(
        &fx.db,
        OWNER_ID,
        CreateSaleReturnPayload {
            sale_id,
            customer_id: None,
            date: Some(D2.into()),
            reason: Some("day-2 refund".into()),
            payment_modes: vec![PaymentSplit {
                mode: "cash".into(),
                amount: 300,
            }],
            owner_pin: String::new(),
            lines: vec![CreateSaleReturnLine {
                sale_item_id: line,
                item_id: Some(ITEM_RED_ID),
                qty: 3.0,
                refund_paise: 100,
                shade_note: None,
            }],
        },
    )
    .expect("D2 return");

    // Day 1 is history: still ₹1000 in, no refund attributed.
    let d1 = cash_sales_all_users_for(&fx.db, D1).expect("D1 summary");
    assert_eq!(d1.cash_sales_paise, 1_000);
    assert_eq!(d1.cash_refunds_paise, 0);
    // Day 2 carries the refund: no sales, ₹300 handed back.
    let d2 = cash_sales_all_users_for(&fx.db, D2).expect("D2 summary");
    assert_eq!(d2.cash_from_sales_paise, 0);
    assert_eq!(d2.cash_refunds_paise, 300);
    assert_eq!(d2.cash_sales_paise, -300);

    // Day 2 closes against the day-1 counted drawer minus the refund.
    trigger_day_close_shop(&fx.db, close(D2, 1_000, 700)).expect("D2 close");
    let row = day_close_for(&fx.db, D2, LOCATION_ID).expect("D2 row");
    assert_eq!(row.cash_sales_paise, -300);
    assert_eq!(row.variance_paise, 0);
}

// ---- Return history preserved ------------------------------------------------

/// A return shrinks the sale but the paper trail (return row, lines, payments)
/// survives the day-close — the sale is never deleted or rewritten away.
#[test]
fn return_history_preserved_across_day_close() {
    let fx = setup();
    // Credit sale to the customer: ₹1000 owing.
    let sale_id = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            Some(CUSTOMER_ID),
            D1,
            0,
            vec![],
            vec![item_line(ITEM_RED_ID, 10.0, 100)],
        ),
    )
    .expect("credit sale");
    assert_eq!(customer_outstanding_in_db(&fx.db, CUSTOMER_ID), 1_000);

    // Balance refund of ₹300: receivable drops, no payment row is written.
    let line = sale_item_ids(&fx.db, sale_id)[0];
    create_sale_return(
        &fx.db,
        OWNER_ID,
        CreateSaleReturnPayload {
            sale_id,
            customer_id: Some(CUSTOMER_ID),
            date: Some(D1.into()),
            reason: Some("history check".into()),
            payment_modes: vec![PaymentSplit {
                mode: "balance".into(),
                amount: 300,
            }],
            owner_pin: String::new(),
            lines: vec![CreateSaleReturnLine {
                sale_item_id: line,
                item_id: Some(ITEM_RED_ID),
                qty: 3.0,
                refund_paise: 100,
                shade_note: None,
            }],
        },
    )
    .expect("return");

    trigger_day_close_shop(&fx.db, close(D1, 0, 0)).expect("D1 close");

    // After the close: sale shrunk, customer owes ₹700, stock restored, and
    // the return row plus its lines and payments are all still present.
    assert_eq!(sale_total(&fx.db, sale_id), 700);
    assert_eq!(customer_outstanding_in_db(&fx.db, CUSTOMER_ID), 700);
    // Stock math: 100 preloaded - 10 sold + 3 returned = 93.
    assert_eq!(stock_qty(&fx.db, ITEM_RED_ID, LOCATION_ID), 93.0);
    let (returns, lines, payments): (i64, i64, i64) = fx.db.with_raw(|c| {
        let r: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM sale_returns WHERE sale_id = ?1",
                rusqlite::params![sale_id],
                |r| r.get(0),
            )
            .expect("count returns");
        let l: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM sale_return_lines WHERE sale_return_id IN \
                 (SELECT id FROM sale_returns WHERE sale_id = ?1)",
                rusqlite::params![sale_id],
                |r| r.get(0),
            )
            .expect("count lines");
        let p: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM sale_return_payments WHERE sale_return_id IN \
                 (SELECT id FROM sale_returns WHERE sale_id = ?1)",
                rusqlite::params![sale_id],
                |r| r.get(0),
            )
            .expect("count payments");
        (r, l, p)
    });
    assert_eq!((returns, lines, payments), (1, 1, 1));
}

// ---- Observed gap: close does not lock the day -------------------------------

/// PINNED BEHAVIOR (gap for the writer lane): a sale backdated to an already-
/// closed day is accepted and appears in that day's summary while the close
/// row keeps its stale totals. Nothing here asserts this is correct — it pins
/// the current behavior so a future day-lock changes this test loudly.
#[test]
fn backdated_sale_after_close_leaves_stale_close_row() {
    let fx = setup();
    // Empty day closed exactly.
    trigger_day_close_shop(&fx.db, close(D1, 0, 0)).expect("D1 close");

    // A late-entered bill dated to the closed day is still accepted.
    let _ = create_final_bill(&fx.db, CASHIER_ID, cash_sale(D1, 500)).expect("late bill");

    // The live summary sees it; the close row does not.
    let summary = cash_sales_all_users_for(&fx.db, D1).expect("summary");
    assert_eq!(summary.cash_sales_paise, 500);
    let row = day_close_for(&fx.db, D1, LOCATION_ID).expect("close row");
    assert_eq!(
        row.cash_sales_paise, 0,
        "close row is stale once a backdated sale lands (known gap)"
    );
}
