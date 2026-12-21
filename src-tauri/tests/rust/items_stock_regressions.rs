//! items-stock — regression checks for two fixes in `commands/items.rs`.
//!
//! 1. `make_name_abbreviation` used to slice the name by BYTES. Any non-ASCII
//!    name panicked, and both callers (`mint_next_sku` inside `create_item`'s
//!    transaction, `preview_next_barcode` inside `with_raw`) hold the DB mutex,
//!    so the unwind poisoned `AppState.db` for the rest of the process.
//! 2. The paged low-stock filter compared `SUM(qty)` against the OUTER row's
//!    `min_stock`, which made the subquery correlated. The decorrelated form
//!    must still compare each item against its own threshold.

use std::collections::HashMap;

use crate::common::*;
use paintkiduakan_lib::commands::auth::{AppState, User as AuthUser};
use paintkiduakan_lib::commands::items;
use paintkiduakan_lib::db::list::ListQuery;
use tauri::Manager;

#[test]
fn make_name_abbreviation_never_splits_a_char() {
    // Each of these panicked on the byte-sliced version.
    assert_eq!(items::make_name_abbreviation("Ярко"), "ЯРК");
    assert_eq!(items::make_name_abbreviation("üü"), "ÜÜ");
    // U+0131 uppercases to a shorter-in-chars "I", so it also hit the
    // `&clean[..1]` padding branch.
    assert_eq!(items::make_name_abbreviation("ı"), "II");
    // 4-byte chars (bold text pasted from a messaging app) must not panic.
    assert!(!items::make_name_abbreviation("𝐀𝐬ian Paints").is_empty());

    // ASCII behaviour is unchanged — SKUs already minted must stay stable.
    assert_eq!(items::make_name_abbreviation("Asian Paints Apex"), "ASIP");
    assert_eq!(items::make_name_abbreviation("White Cement"), "WHIC");
    assert_eq!(items::make_name_abbreviation("Roller"), "ROL");
}

#[test]
fn list_paged_low_stock_compares_each_item_to_its_own_min_stock() {
    let fx = setup();
    // Red's threshold goes above its balance; blue's stays at the default 0.
    fx.db.with_raw(|c| {
        c.execute(
            "UPDATE items SET min_stock = ?1 WHERE id = ?2",
            rusqlite::params![PRELOADED_STOCK + 1.0, ITEM_RED_ID],
        )
        .expect("raise red min_stock");
    });

    let app = tauri::test::mock_app();
    app.manage(AppState {
        db: std::sync::Mutex::new(Some(fx.db)),
        session: std::sync::Mutex::new(Some(AuthUser {
            id: OWNER_ID,
            name: "Owner".into(),
            role: "owner".into(),
            is_active: true,
        })),
        ..AppState::default()
    });

    let mut q = ListQuery {
        search: None,
        sort_field: None,
        sort_dir: None,
        filters: HashMap::new(),
        limit: None,
        offset: None,
    };
    q.filters.insert(
        "stock_state".into(),
        serde_json::Value::String("low".into()),
    );

    let res = items::cmd_list_items_paged(app.state::<AppState>(), q).unwrap();
    let ids: Vec<i64> = res.rows.iter().map(|r| r.id).collect();
    assert_eq!(
        ids,
        vec![ITEM_RED_ID],
        "only the item below its own min_stock is low; blue must not match"
    );
    assert_eq!(res.total, 1, "the count query must use the same predicate");
}

#[test]
fn archived_variation_sells_through_but_cannot_receive_or_adjust_up() {
    use paintkiduakan_lib::commands::{drafts, item_groups, purchases, sales};
    use paintkiduakan_lib::error::AppError;

    let fx = setup();
    let resupply = receipt(
        None,
        LOCATION_ID,
        vec![inward_line(&fx.db, ITEM_RED_ID, 1.0, "pc")],
    );
    let app = app_with_db(fx.db, STOCKER_ID, "stocker");
    let state = app.state::<AppState>();
    let adjust = |qty, notes: Option<&str>| {
        purchases::cmd_adjust_stock(
            state.clone(),
            purchases::AdjustStockRequest {
                item_id: ITEM_RED_ID,
                location_id: LOCATION_ID,
                qty,
                notes: notes.map(str::to_owned),
            },
            request_id(),
        )
    };
    assert_app_error(adjust(-1.0, Some("count")), |e| {
        matches!(e, AppError::Unauthorized(_))
    });
    {
        let mut session = state.session.lock().unwrap();
        let user = session.as_mut().unwrap();
        user.id = OWNER_ID;
        user.role = "owner".into();
    }
    assert_app_error(adjust(-1.0, None), |e| matches!(e, AppError::Validation(_)));
    item_groups::archive_variation(state.clone(), ITEM_RED_ID).unwrap();
    let draft_id = save_purchase_draft(
        state.clone(),
        serde_json::json!({
            "kind": "opening", "vendorId": null, "locationId": LOCATION_ID, "billDate": TEST_DAY,
            "draftLines": [{ "itemId": ITEM_RED_ID, "groupId": null, "rowId": "red", "mode": "pieces", "qty": 1.0 }]
        }),
    );
    assert_app_error(
        purchases::cmd_create_inward(state.clone(), resupply, draft_id),
        |e| matches!(e, AppError::Validation(_)),
    );
    assert_eq!(
        drafts::cmd_get_draft(state.clone(), "purchase".into())
            .unwrap()
            .unwrap()
            .id,
        draft_id
    );
    assert_app_error(adjust(1.0, Some("count")), |e| {
        matches!(e, AppError::Conflict(_))
    });
    assert_eq!(adjust(-1.0, Some("count")).unwrap().new_qty, 99.0);
    let sale_id = sales::cmd_create_sale(
        state.clone(),
        final_sale(
            None,
            TEST_DAY,
            0,
            vec![],
            vec![item_line(ITEM_RED_ID, 1.0, 0)],
        ),
        request_id(),
    )
    .expect("owner may sell archived stock through at an explicit zero rate");
    let db = state.db.lock().unwrap().take().unwrap();
    assert_eq!(
        (
            sale_total(&db, sale_id),
            stock_qty(&db, ITEM_RED_ID, LOCATION_ID)
        ),
        (0, 98.0)
    );
}

#[test]
fn stock_adjustment_retry_returns_original_quantity_without_another_movement() {
    use paintkiduakan_lib::commands::purchases::{cmd_adjust_stock, AdjustStockRequest};
    use paintkiduakan_lib::error::AppError;

    let app = app_with_db(setup().db, OWNER_ID, "owner");
    let state = app.state::<AppState>();
    let adjust = |key: &str, qty| {
        cmd_adjust_stock(
            state.clone(),
            AdjustStockRequest {
                item_id: ITEM_RED_ID,
                location_id: LOCATION_ID,
                qty,
                notes: Some("count".into()),
            },
            key.into(),
        )
    };
    let key = request_id();
    assert_app_error(adjust("", -1.0), |e| matches!(e, AppError::Validation(_)));
    assert_eq!(adjust(&key, -1.0).unwrap().new_qty, 99.0);
    assert_app_error(adjust(&key, -2.0), |e| matches!(e, AppError::Conflict(_)));
    assert_eq!(adjust(&request_id(), -1.0).unwrap().new_qty, 98.0);
    assert_eq!(adjust(&key, -1.0).unwrap().new_qty, 99.0);
    let db = state.db.lock().unwrap().take().unwrap();
    assert_eq!(stock_qty(&db, ITEM_RED_ID, LOCATION_ID), 98.0);
}

#[test]
fn fractional_stock_adjustment_retry_preserves_exact_quantity_bits() {
    use paintkiduakan_lib::commands::purchases::{cmd_adjust_stock, AdjustStockRequest};

    let fx = setup();
    let item_id = seed_stock_item(&fx.db, "FRACTIONAL-RETRY", "kg", "kg");
    stock_in(&fx.db, item_id, LOCATION_ID, 0.001);
    let app = app_with_db(fx.db, OWNER_ID, "owner");
    let key = request_id();
    let adjust = || {
        cmd_adjust_stock(
            app.state(),
            AdjustStockRequest {
                item_id,
                location_id: LOCATION_ID,
                qty: 0.012,
                notes: Some("count".into()),
            },
            key.clone(),
        )
        .unwrap()
        .new_qty
    };
    // This sum can lose one bit when a receipt round-trips through JSON.
    let first = adjust();
    assert_eq!(first.to_bits(), (0.001_f64 + 0.012).to_bits());
    assert_eq!(adjust().to_bits(), first.to_bits());
    let db = app.state::<AppState>().db.lock().unwrap().take().unwrap();
    assert_eq!(
        stock_qty(&db, item_id, LOCATION_ID).to_bits(),
        first.to_bits()
    );
    let adjustments = db.with_raw(|c| {
        c.query_row(
            "SELECT COUNT(*) FROM stock_movements m JOIN stock_movement_kinds k ON k.id=m.kind_id
             WHERE m.item_id=?1 AND k.code='adjustment'",
            [item_id],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
    });
    assert_eq!(adjustments, 1);
}

// ============================================================================
// Multi-bin stock deduction (`sales::deduct_stock_for_line`)
// ============================================================================
//
// The availability check sums EVERY bin, but the deduction used to land as one
// movement on ONE bin. Item 7 with 6 units in bin A and 4 in bin B cleared a
// sale of 10 and then wrote -10 to A: A went to -4 while B kept a phantom 4.
// The item total stayed right — so revenue, COGS and the item-level stock
// figure were never wrong — but the per-location breakdown was corrupt, which
// is what makes `stock_balances.qty >= 0` unenforceable. A line must now draw
// from as many bins as it needs, one movement each.

use paintkiduakan_lib::commands::sales::{deduct_stock_for_line, SaleError, StockLineRef};
use paintkiduakan_lib::db::Db;

/// Dummy `sales.id` for the movements. `stock_movements.ref_id` carries no
/// foreign key (it is polymorphic over `ref_kind`), so these tests exercise the
/// deduction without standing up a whole bill.
const REF_SALE_ID: i64 = 9001;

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

/// A third item with NO seeded stock, so each test owns its bin layout
/// outright instead of unwinding the fixture's 100 units at location 1.
fn new_item(db: &Db, sku: &str) -> i64 {
    seed_stock_item(db, sku, "pc", "per_unit")
}

/// `(location_id, qty)` of every movement this sale wrote, in insertion order.
fn sale_movements(db: &Db, sale_id: i64) -> Vec<(i64, f64)> {
    db.with_raw(|c| {
        let mut stmt = c
            .prepare(
                "SELECT location_id, qty FROM stock_movements \
                 WHERE ref_kind = 'sale' AND ref_id = ?1 ORDER BY id",
            )
            .expect("prepare movements");
        let rows = stmt
            .query_map(rusqlite::params![sale_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?))
            })
            .expect("query movements");
        rows.map(|r| r.expect("movement row")).collect()
    })
}

/// Every `stock_balances` row for an item, ordered by bin.
fn balances(db: &Db, item_id: i64) -> Vec<(i64, f64)> {
    db.with_raw(|c| {
        let mut stmt = c
            .prepare("SELECT location_id, qty FROM stock_balances WHERE item_id = ?1 ORDER BY location_id")
            .expect("prepare balances");
        let rows = stmt
            .query_map(rusqlite::params![item_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?))
            })
            .expect("query balances");
        rows.map(|r| r.expect("balance row")).collect()
    })
}

fn sell(db: &Db, item_id: i64, qty: f64, fallback_location: i64) -> Result<(), SaleError> {
    db.with_tx(|tx| {
        deduct_stock_for_line(
            tx,
            StockLineRef {
                kind: "item",
                item_id: Some(item_id),
                formula_id: None,
                qty,
            },
            fallback_location,
            REF_SALE_ID,
            OWNER_ID,
        )
    })
}

#[test]
fn line_that_fits_one_bin_still_emits_exactly_one_movement() {
    // Regression guard for the common case: splitting must not change which
    // bin a coverable line is picked from, nor how many rows it writes.
    let fx = setup();
    let item = new_item(&fx.db, "SPLIT-1");
    let bin_a = new_location(&fx.db, "A");
    let bin_b = new_location(&fx.db, "B");
    let bin_c = new_location(&fx.db, "C");
    stock_in(&fx.db, item, bin_a, 6.0);
    stock_in(&fx.db, item, bin_b, 4.0);
    stock_in(&fx.db, item, bin_c, 20.0);
    // A and C can both serve a line of 5; the primary bin must break the tie,
    // even though C holds four times as much.
    fx.db.with_raw(|c| {
        c.execute(
            "UPDATE items SET primary_location_id = ?1 WHERE id = ?2",
            rusqlite::params![bin_a, item],
        )
        .expect("set primary bin");
    });

    sell(&fx.db, item, 5.0, LOCATION_ID).expect("5 of 30 must sell");

    assert_eq!(
        sale_movements(&fx.db, REF_SALE_ID),
        vec![(bin_a, -5.0)],
        "one bin covers the line: exactly one movement, on the primary bin"
    );
    assert_eq!(
        balances(&fx.db, item),
        vec![(bin_a, 1.0), (bin_b, 4.0), (bin_c, 20.0)]
    );
}

#[test]
fn line_spanning_two_bins_drains_the_first_and_leaves_none_negative() {
    // The exact shape of the defect: 6 in A, 4 in B, a sale of 10.
    let fx = setup();
    let item = new_item(&fx.db, "SPLIT-2");
    let bin_a = new_location(&fx.db, "A");
    let bin_b = new_location(&fx.db, "B");
    stock_in(&fx.db, item, bin_a, 6.0);
    stock_in(&fx.db, item, bin_b, 4.0);

    sell(&fx.db, item, 10.0, LOCATION_ID).expect("10 of 10 must sell");

    assert_eq!(
        sale_movements(&fx.db, REF_SALE_ID),
        vec![(bin_a, -6.0), (bin_b, -4.0)],
        "fullest bin drains first, the rest comes from the next bin"
    );
    let after = balances(&fx.db, item);
    assert_eq!(after, vec![(bin_a, 0.0), (bin_b, 0.0)]);
    assert!(
        after.iter().all(|(_, q)| *q >= 0.0),
        "no bin may go negative for a sale the shop can physically fulfil: {after:?}"
    );
}

#[test]
fn line_spanning_three_bins_splits_and_keeps_every_balance_non_negative() {
    let fx = setup();
    let item = new_item(&fx.db, "SPLIT-3");
    let bin_a = new_location(&fx.db, "A");
    let bin_b = new_location(&fx.db, "B");
    let bin_c = new_location(&fx.db, "C");
    stock_in(&fx.db, item, bin_a, 5.0);
    stock_in(&fx.db, item, bin_b, 3.0);
    stock_in(&fx.db, item, bin_c, 2.0);

    sell(&fx.db, item, 9.0, LOCATION_ID).expect("9 of 10 must sell");

    assert_eq!(
        sale_movements(&fx.db, REF_SALE_ID),
        vec![(bin_a, -5.0), (bin_b, -3.0), (bin_c, -1.0)],
        "bins drain largest-first until the line is satisfied"
    );
    let after = balances(&fx.db, item);
    assert_eq!(after, vec![(bin_a, 0.0), (bin_b, 0.0), (bin_c, 1.0)]);
    assert!(
        after.iter().all(|(_, q)| *q >= 0.0),
        "no bin may go negative: {after:?}"
    );
    let total: f64 = after.iter().map(|(_, q)| *q).sum();
    assert!(
        (total - 1.0).abs() < 1e-9,
        "10 in, 9 out, 1 left across all bins — got {total}"
    );
}

#[test]
fn genuinely_short_line_still_reports_insufficient_stock_and_writes_nothing() {
    let fx = setup();
    let item = new_item(&fx.db, "SPLIT-4");
    let bin_a = new_location(&fx.db, "A");
    let bin_b = new_location(&fx.db, "B");
    stock_in(&fx.db, item, bin_a, 6.0);
    stock_in(&fx.db, item, bin_b, 4.0);

    let err = sell(&fx.db, item, 12.0, LOCATION_ID).expect_err("12 of 10 must be refused");
    match err {
        SaleError::InsufficientStock {
            item_id,
            available,
            requested,
            ..
        } => {
            assert_eq!(item_id, item);
            assert!((available - 10.0).abs() < 1e-9, "available was {available}");
            assert!((requested - 12.0).abs() < 1e-9, "requested was {requested}");
        }
        other => panic!("splitting must not change the short-stock error: {other:?}"),
    }
    assert!(
        sale_movements(&fx.db, REF_SALE_ID).is_empty(),
        "a refused line writes no movements at all"
    );
    assert_eq!(balances(&fx.db, item), vec![(bin_a, 6.0), (bin_b, 4.0)]);
}

#[test]
fn fractional_bins_split_without_emitting_a_float_residue_movement() {
    // 0.2 + 0.1 is not 0.3 in binary. Draining by subtraction must not leave a
    // ~1e-17 remainder that becomes a third movement row.
    let fx = setup();
    let item = seed_stock_item(&fx.db, "SPLIT-5", "kg", "kg");
    let bin_a = new_location(&fx.db, "A");
    let bin_b = new_location(&fx.db, "B");
    stock_in(&fx.db, item, bin_a, 0.2);
    stock_in(&fx.db, item, bin_b, 0.1);

    sell(&fx.db, item, 0.3, LOCATION_ID).expect("0.3 of 0.3 must sell");

    let moves = sale_movements(&fx.db, REF_SALE_ID);
    assert_eq!(
        moves.len(),
        2,
        "two bins, two movements, no noise row: {moves:?}"
    );
    let drawn: f64 = moves.iter().map(|(_, q)| -*q).sum();
    assert!(
        (drawn - 0.3).abs() < 1e-9,
        "movements must sum to the line: {drawn}"
    );
    assert!(
        balances(&fx.db, item).iter().all(|(_, q)| q.abs() < 1e-9),
        "both bins end at zero"
    );
}

/// Deactivate the location `id`.
fn close_bin(db: &Db, id: i64) {
    db.with_raw(|c| {
        c.execute(
            "UPDATE locations SET is_active = 0 WHERE id = ?1",
            rusqlite::params![id],
        )
        .expect("deactivate bin");
    });
}

#[test]
fn a_line_drains_a_closed_bin_rather_than_driving_an_open_one_negative() {
    // Closing a location does not make the goods in it vanish: every stock
    // figure the shop sees sums that bin, and so does the availability check.
    // The picker must be able to reach it. Parking the line on the caller's
    // default bin instead — which this used to do — sent a bin holding nothing
    // to -10, exactly the state the `stock_movements_ai` guard now refuses, so
    // the sale failed outright.
    let fx = setup();
    let item = new_item(&fx.db, "SPLIT-6");
    let dead_bin = new_location(&fx.db, "Closed");
    stock_in(&fx.db, item, dead_bin, 10.0);
    close_bin(&fx.db, dead_bin);

    sell(&fx.db, item, 10.0, LOCATION_ID).expect("the goods are there; the sale must go through");

    assert_eq!(
        sale_movements(&fx.db, REF_SALE_ID),
        vec![(dead_bin, -10.0)],
        "the movement lands on the bin that actually held the goods"
    );
    assert_eq!(
        balances(&fx.db, item),
        vec![(dead_bin, 0.0)],
        "the closed bin drains to zero and no bin goes negative"
    );
}

#[test]
fn an_open_bin_is_picked_before_a_closed_one_holding_more() {
    // Reaching into a closed bin is a last resort, not a preference: holding
    // more must not let it outrank an open bin.
    let fx = setup();
    let item = new_item(&fx.db, "SPLIT-7");
    let open_bin = new_location(&fx.db, "Open");
    let dead_bin = new_location(&fx.db, "Closed");
    stock_in(&fx.db, item, open_bin, 4.0);
    stock_in(&fx.db, item, dead_bin, 20.0);
    close_bin(&fx.db, dead_bin);

    sell(&fx.db, item, 6.0, LOCATION_ID).expect("4 open + 20 closed covers a line of 6");

    assert_eq!(
        sale_movements(&fx.db, REF_SALE_ID),
        vec![(open_bin, -4.0), (dead_bin, -2.0)],
        "the open bin drains first; the closed one covers only the shortfall"
    );
    assert_eq!(
        balances(&fx.db, item),
        vec![(open_bin, 0.0), (dead_bin, 18.0)]
    );
}
