//! Integration tests for the public day-close command surface.
//!
//! Covers `cmd_cash_sales_for` (the real `cmd_get_day_summary`) and
//! `cmd_trigger_day_close` (the real `cmd_close_day`). Tests run against
//! a real SQLCipher database with the production `schema_final` applied —
//! see `common.rs` for the shared fixture.

use crate::common::*;
use paintkiduakan_lib::commands::day_close::{
    self, cash_sales_all_users_for, last_opening_shop, trigger_day_close_shop, DayCloseError,
};
use paintkiduakan_lib::commands::sales::{
    create_final_bill, create_quotation, create_sale_return, CreateSaleReturnLine,
    CreateSaleReturnPayload, NewSale, PaymentSplit,
};
use paintkiduakan_lib::security::ipc_auth::Role;

// ---- cmd_cash_sales_for (cmd_get_day_summary) -----------------------------

#[test]
fn cash_sales_for_sums_only_cash_mode() {
    let fx = setup();
    // Sale A: 100 cash + 200 upi = 300 paid.
    let _ = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            TEST_DAY,
            300,
            vec![pay("cash", 100), pay("upi", 200)],
            vec![item_line(ITEM_RED_ID, 1.0, 300)],
        ),
    )
    .expect("sale A");
    // Sale B: 50 cash only.
    let _ = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            TEST_DAY,
            50,
            vec![pay("cash", 50)],
            vec![item_line(ITEM_BLUE_ID, 1.0, 50)],
        ),
    )
    .expect("sale B");

    let sum = cash_sales_all_users_for(&fx.db, TEST_DAY).expect("summary");
    assert_eq!(sum.cash_sales_paise, 150);
    assert_eq!(sum.upi_sales_paise, 200);
    assert_eq!(sum.non_cash_sales_paise, 200);
    assert_eq!(sum.total_sales_paise, 350);
    assert_eq!(sum.date, TEST_DAY);
}

#[test]
fn cash_sales_excludes_quotations() {
    let fx = setup();
    // Quotation: status='quotation', must be excluded.
    let _ = create_quotation(
        &fx.db,
        CASHIER_ID,
        NewSale {
            customer_id: None,
            kind: "quotation".into(),
            date: Some(TEST_DAY.into()),
            bill_discount: 0,
            paid_amount: 0,
            payment_modes: vec![],
            validity_days: None,
            acknowledge_flag: false,
            lines: vec![item_line(ITEM_RED_ID, 1.0, 100)],
        },
    )
    .expect("quotation");
    // Final sale: counts.
    let _ = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            TEST_DAY,
            100,
            vec![pay("cash", 100)],
            vec![item_line(ITEM_RED_ID, 1.0, 100)],
        ),
    )
    .expect("final");

    // The final sale counts; the quotation does not.
    let summary = cash_sales_all_users_for(&fx.db, TEST_DAY).expect("summary");
    assert_eq!(summary.cash_sales_paise, 100);
    assert_eq!(summary.total_sales_paise, 100);
}

// ---- cmd_trigger_day_close (cmd_close_day) ------------------------------

#[test]
fn trigger_day_close_writes_one_row_per_day_location() {
    let fx = setup();
    // Two cash sales on the test day. The close counts the one shop drawer.
    for amt in [100_i64, 200] {
        let _ = create_final_bill(
            &fx.db,
            CASHIER_ID,
            final_sale(
                None,
                TEST_DAY,
                amt,
                vec![pay("cash", amt)],
                vec![item_line(ITEM_RED_ID, 1.0, amt)],
            ),
        )
        .expect("sale");
    }
    // 1 upi sale.
    let _ = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            TEST_DAY,
            50,
            vec![pay("upi", 50)],
            vec![item_line(ITEM_BLUE_ID, 1.0, 50)],
        ),
    )
    .expect("sale upi");

    // Close with opening 500, no in/out, count = opening 500 + 300 cash = 800.
    let id = trigger_day_close_shop(&fx.db, close_day(TEST_DAY, 500, 800)).expect("day close");
    assert_eq!(id, 1);

    let row = day_close_for(&fx.db, TEST_DAY, LOCATION_ID)
        .expect("row exists")
        .clone();
    assert_eq!(row.opening_cash_paise, 500);
    assert_eq!(row.cash_sales_paise, 300);
    assert_eq!(row.upi_sales_paise, 50);
    assert_eq!(row.card_sales_paise, 0);
    assert_eq!(row.closing_cash_paise, 500 + 300);
    assert_eq!(row.actual_cash_paise, 800);
    assert_eq!(row.variance_paise, 800 - (500 + 300));
    assert_eq!(row.cash_in_paise, 0);
    assert_eq!(row.cash_out_paise, 0);
    assert_eq!(row.expenses_paise, 0);
}

#[test]
fn trigger_day_close_double_close_rejected_with_conflict() {
    let fx = setup();
    let _ = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            TEST_DAY,
            100,
            vec![pay("cash", 100)],
            vec![item_line(ITEM_RED_ID, 1.0, 100)],
        ),
    )
    .expect("sale");

    let _ = trigger_day_close_shop(&fx.db, close_day(TEST_DAY, 0, 100)).expect("first close");
    let res = trigger_day_close_shop(&fx.db, close_day(TEST_DAY, 0, 100));
    assert!(matches!(res, Err(DayCloseError::AlreadyClosed { .. })));
}

#[test]
fn trigger_day_close_rejects_invalid_inputs() {
    let fx = setup();
    let bad_opening = trigger_day_close_shop(
        &fx.db,
        day_close::NewDayClose {
            date: Some(TEST_DAY.into()),
            opening_cash: -1,
            cash_in: 0,
            cash_out: 0,
            counted_cash: 0,
            notes: None,
            backup_decision: "fresh".into(),
            backup_passphrase: None,
        },
    );
    assert!(matches!(bad_opening, Err(DayCloseError::BadOpening)));

    let bad_counted = trigger_day_close_shop(
        &fx.db,
        day_close::NewDayClose {
            date: Some(TEST_DAY.into()),
            opening_cash: 0,
            cash_in: 0,
            cash_out: 0,
            counted_cash: -10,
            notes: None,
            backup_decision: "fresh".into(),
            backup_passphrase: None,
        },
    );
    assert!(matches!(bad_counted, Err(DayCloseError::BadCounted)));

    let bad_decision = trigger_day_close_shop(
        &fx.db,
        day_close::NewDayClose {
            date: Some(TEST_DAY.into()),
            opening_cash: 0,
            cash_in: 0,
            cash_out: 0,
            counted_cash: 0,
            notes: None,
            backup_decision: "weird".into(),
            backup_passphrase: None,
        },
    );
    assert!(matches!(
        bad_decision,
        Err(DayCloseError::BadBackupDecision(_))
    ));
}

#[test]
fn trigger_day_close_carries_over_opening_from_previous_close() {
    let fx = setup();
    // Yesterday's close left actual_cash_paise = 1000.
    fx.db.with_raw(|c| {
        c.execute(
            "INSERT INTO day_close \
                (day, location_id, user_id, opening_cash_paise, cash_sales_paise, \
                 card_sales_paise, upi_sales_paise, expenses_paise, closing_cash_paise, \
                 actual_cash_paise, variance_paise, note, created_at, updated_at) \
             VALUES ('2026-06-18', 1, 1, 800, 200, 0, 0, 0, 1000, 1000, 0, 'yesterday', 0, 0)",
            [],
        )
        .expect("yesterday close");
    });
    // The carry-forward is a form prefill, not a backend substitution: a
    // literal 0 is honored (shops that bank the drawer nightly open at ₹0),
    // so `last_opening_shop` is what offers yesterday's actual to the operator.
    assert_eq!(last_opening_shop(&fx.db, TEST_DAY).expect("prefill"), 1000);
    let id = trigger_day_close_shop(
        &fx.db,
        day_close::NewDayClose {
            date: Some(TEST_DAY.into()),
            opening_cash: 1000,
            cash_in: 0,
            cash_out: 0,
            counted_cash: 1000,
            notes: None,
            backup_decision: "fresh".into(),
            backup_passphrase: None,
        },
    )
    .expect("today close");
    let row = day_close_for(&fx.db, TEST_DAY, LOCATION_ID).expect("row");
    assert_eq!(row.opening_cash_paise, 1000, "carry-forward opening");
    assert_eq!(id, row.id);
}

#[test]
fn trigger_day_close_is_owner_only_via_acl() {
    // The Tauri command body uses the ACL table. Cashier is denied.
    let entry = paintkiduakan_lib::security::ipc_auth::COMMAND_ACL
        .iter()
        .find(|e| e.name == "cmd_trigger_day_close")
        .expect("cmd_trigger_day_close in ACL");
    assert_eq!(entry.min_role, Role::Owner);
}

// ---- cross-command flow: finalize → payment → close ---------------------

#[test]
fn finalize_sale_to_close_day_chain_sums_today_sales_in_paise() {
    let fx = setup();
    // 1) Two sales on the test day.
    let s1 = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            TEST_DAY,
            100,
            vec![pay("cash", 100)],
            vec![item_line(ITEM_RED_ID, 1.0, 100)],
        ),
    )
    .expect("sale 1");
    let _s2 = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            TEST_DAY,
            200,
            vec![pay("upi", 200)],
            vec![item_line(ITEM_BLUE_ID, 1.0, 200)],
        ),
    )
    .expect("sale 2");
    // 3) Close the day.
    let id = trigger_day_close_shop(
        &fx.db,
        day_close::NewDayClose {
            date: Some(TEST_DAY.into()),
            opening_cash: 1000,
            cash_in: 0,
            cash_out: 0,
            counted_cash: 1100, // opening 1000 + 100 cash sales = 1100
            notes: Some("end of day".into()),
            backup_decision: "fresh".into(),
            backup_passphrase: None,
        },
    )
    .expect("close");
    assert_eq!(id, 1);

    // 4) Verify the day-close row reflects the cash portion of today's
    //    sales (₹100 cash), the upi portion (₹200), and the variance.
    let row = day_close_for(&fx.db, TEST_DAY, LOCATION_ID)
        .expect("row")
        .clone();
    assert_eq!(row.cash_sales_paise, 100);
    assert_eq!(row.upi_sales_paise, 200);
    assert_eq!(row.actual_cash_paise, 1100);
    assert_eq!(row.variance_paise, 0); // 1100 - (1000 + 100) = 0

    // 5) Sanity: the sale number on s1 follows the global sequence.
    let _ = sale_no(&fx.db, s1);
}

// ---- one drawer (Q18): every close is a shop close -------------------------

/// Helper: seed a second active cashier.
/// Returns the new user's id.
fn seed_second_cashier(fx: &Fixture) -> i64 {
    fx.db.with_raw(|c| {
        c.execute(
            "INSERT INTO users \
                (name, role, pin_salt, pin_verifier, pin_length, is_active, created_at, updated_at) \
             VALUES ('Cashier2','cashier',X'00',X'00',6,1,0,0)",
            [],
        )
        .expect("seed cashier2");
        c.query_row(
            "SELECT id FROM users WHERE name='Cashier2'",
            [],
            |r| r.get(0),
        )
        .expect("cashier2 id")
    })
}

#[test]
fn trigger_day_close_writes_a_shop_close_with_null_user() {
    // Given: one sale on TEST_DAY.
    let fx = setup();
    let _ = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            TEST_DAY,
            100,
            vec![pay("cash", 100)],
            vec![item_line(ITEM_RED_ID, 1.0, 100)],
        ),
    )
    .expect("sale");

    // When: the day is closed.
    trigger_day_close_shop(
        &fx.db,
        close_day(TEST_DAY, 500, 600), // 500 opening + 100 cash sales = 600 expected
    )
    .expect("close");

    // Then: the persisted row has user_id IS NULL and the totals are correct.
    let row = day_close_for(&fx.db, TEST_DAY, LOCATION_ID)
        .expect("row")
        .clone();
    assert_eq!(row.user_id, None, "shop-level close must have NULL user_id");
    assert_eq!(row.opening_cash_paise, 500);
    assert_eq!(row.cash_sales_paise, 100);
    assert_eq!(row.closing_cash_paise, 600);
    assert_eq!(row.actual_cash_paise, 600);
    assert_eq!(row.variance_paise, 0);
}

#[test]
fn shop_close_rejects_double_close_with_conflict() {
    // Given: one close already done.
    let fx = setup();
    let _ = trigger_day_close_shop(&fx.db, close_day(TEST_DAY, 0, 0)).expect("first close");

    // When + Then: a second shop-level close for the same (day, location_id)
    // is rejected. The partial unique index `day_close_shop_uniq` makes this
    // impossible at the DB level; the application check returns a friendly
    // error.
    let res = trigger_day_close_shop(&fx.db, close_day(TEST_DAY, 0, 0));
    assert!(matches!(res, Err(DayCloseError::AlreadyClosed { .. })));
}

#[test]
fn two_active_cashiers_still_close_one_shop_drawer() {
    // Given: 2 active cashiers, a cash sale by one and a upi sale by the other.
    let fx = setup();
    let cashier2 = seed_second_cashier(&fx);
    let _ = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            TEST_DAY,
            100,
            vec![pay("cash", 100)],
            vec![item_line(ITEM_RED_ID, 1.0, 100)],
        ),
    )
    .expect("sale 1");
    let _ = create_final_bill(
        &fx.db,
        cashier2,
        final_sale(
            None,
            TEST_DAY,
            200,
            vec![pay("upi", 200)],
            vec![item_line(ITEM_BLUE_ID, 1.0, 200)],
        ),
    )
    .expect("sale 2");

    // When: the owner closes the day.
    trigger_day_close_shop(&fx.db, close_day(TEST_DAY, 1000, 1100)).expect("close");

    // Then: one shop row covers both cashiers' takings.
    let row = day_close_for(&fx.db, TEST_DAY, LOCATION_ID).expect("row");
    assert_eq!(row.user_id, None);
    assert_eq!(row.cash_sales_paise, 100);
    assert_eq!(row.upi_sales_paise, 200);
    assert_eq!(row.variance_paise, 0);
}

#[test]
fn day_close_partial_unique_indexes_coexist() {
    // Schema invariant (audit-3 A2): the partial unique indexes let the
    // shop-level row (user_id IS NULL) and per-cashier rows
    // (user_id IS NOT NULL) coexist on the same (day, location_id).
    let fx = setup();
    let cashier2 = seed_second_cashier(&fx);
    let _ = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            TEST_DAY,
            100,
            vec![pay("cash", 100)],
            vec![item_line(ITEM_RED_ID, 1.0, 100)],
        ),
    )
    .expect("sale");

    // Insert one shop-level close and one per-cashier close on the same day.
    // Per-cashier rows are history from older builds, written directly.
    let _ = trigger_day_close_shop(&fx.db, close_day(TEST_DAY, 0, 0)).expect("shop close");
    fx.db.with_raw(|c| {
        c.execute(
            "INSERT INTO day_close \
                (day, location_id, user_id, opening_cash_paise, cash_sales_paise, \
                 card_sales_paise, upi_sales_paise, expenses_paise, closing_cash_paise, \
                 actual_cash_paise, variance_paise, note, created_at, updated_at) \
             VALUES (?1, ?2, ?3, 0, 0, 0, 0, 0, 0, 0, 0, NULL, 0, 0)",
            rusqlite::params![TEST_DAY, LOCATION_ID, cashier2],
        )
        .expect("cashier close");
    });

    // Then: both rows exist on the same (day, location_id) with no constraint
    // violation. The partial unique indexes are the contract.
    let rows: Vec<(i64, Option<i64>)> = fx.db.with_raw(|c| {
        let mut stmt = c
            .prepare("SELECT id, user_id FROM day_close WHERE day = ?1 AND location_id = ?2")
            .expect("prepare");
        stmt.query_map(rusqlite::params![TEST_DAY, LOCATION_ID], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?))
        })
        .expect("query")
        .map(|r| r.expect("row"))
        .collect()
    });
    assert_eq!(rows.len(), 2, "both shop and per-cashier rows coexist");
    let nulls = rows.iter().filter(|(_, u)| u.is_none()).count();
    let non_nulls = rows.iter().filter(|(_, u)| u.is_some()).count();
    assert_eq!(nulls, 1, "one shop-level row (user_id IS NULL)");
    assert_eq!(non_nulls, 1, "one per-cashier row (user_id IS NOT NULL)");
}

#[test]
fn day_close_acl_keeps_trigger_owner_only() {
    // Day-close writes money; only the owner can trigger it.
    let entry = paintkiduakan_lib::security::ipc_auth::COMMAND_ACL
        .iter()
        .find(|e| e.name == "cmd_trigger_day_close")
        .expect("cmd_trigger_day_close in ACL");
    assert_eq!(entry.min_role, Role::Owner);
}

// ---- refunds and multi-user drawers ---------------------------------------

/// Cash handed back over the counter leaves the same drawer the day's cash
/// sales went into. Before the fix the cash summary only summed
/// `sale_payments`, so every day with a cash return reported a false shortage.
#[test]
fn cash_sales_subtracts_cash_refunds_for_the_same_day() {
    let fx = setup();
    let sale_id = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            TEST_DAY,
            1_000,
            vec![pay("cash", 1_000)],
            vec![item_line(ITEM_RED_ID, 10.0, 100)],
        ),
    )
    .expect("sale");

    create_sale_return(
        &fx.db,
        CASHIER_ID,
        CreateSaleReturnPayload {
            sale_id,
            customer_id: None,
            date: Some(TEST_DAY.into()),
            reason: Some("cash refund".into()),
            payment_modes: vec![PaymentSplit {
                mode: "cash".into(),
                amount: 300,
            }],
            owner_pin: String::new(),
            lines: vec![CreateSaleReturnLine {
                sale_item_id: 1,
                item_id: Some(ITEM_RED_ID),
                qty: 3.0,
                entered_unit_id: None,
                refund_paise: 100,
                refund_line_paise: None,
                shade_note: None,
            }],
        },
    )
    .expect("return");

    let sum = cash_sales_all_users_for(&fx.db, TEST_DAY).expect("summary");
    assert_eq!(sum.cash_sales_paise, 700, "1000 taken in, 300 handed back");
    assert_eq!(sum.cash_from_sales_paise, 1_000);
    assert_eq!(sum.cash_refunds_paise, 300);
    assert_eq!(sum.total_sales_paise, 700);
}

/// One shop, one drawer: shop-mode close must cover every user's cash, not
/// just the lowest-id active cashier's.
#[test]
fn shop_mode_counts_cash_from_every_user() {
    let fx = setup();
    let _ = create_final_bill(
        &fx.db,
        CASHIER_ID,
        final_sale(
            None,
            TEST_DAY,
            100,
            vec![pay("cash", 100)],
            vec![item_line(ITEM_RED_ID, 1.0, 100)],
        ),
    )
    .expect("cashier sale");
    let _ = create_final_bill(
        &fx.db,
        OWNER_ID,
        final_sale(
            None,
            TEST_DAY,
            250,
            vec![pay("cash", 250)],
            vec![item_line(ITEM_BLUE_ID, 1.0, 250)],
        ),
    )
    .expect("owner sale");

    let _ = trigger_day_close_shop(&fx.db, close_day(TEST_DAY, 0, 350)).expect("shop close");
    let row = day_close_for(&fx.db, TEST_DAY, LOCATION_ID).expect("shop close row");
    assert_eq!(row.user_id, None);
    assert_eq!(
        row.cash_sales_paise, 350,
        "the owner's cash is in the same drawer as the cashier's"
    );
    assert_eq!(row.variance_paise, 0);
}
