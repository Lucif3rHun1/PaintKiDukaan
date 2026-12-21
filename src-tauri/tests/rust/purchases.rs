//! Integration tests against the production v2 receipt and vendor ledger paths.

use crate::common::*;
use paintkiduakan_lib::commands::auth::AppState;
use paintkiduakan_lib::commands::item_ledger;
use paintkiduakan_lib::commands::purchases::{self, create_inward, InwardLine};
use paintkiduakan_lib::error::AppError;
use tauri::Manager;

#[test]
fn create_inward_with_vendor_inserts_purchase_lines_and_stock_movements() {
    let fx = setup();
    let res = create_inward(
        &fx.db,
        STOCKER_ID,
        receipt(
            Some(VENDOR_ID),
            LOCATION_ID,
            vec![
                inward_line(&fx.db, ITEM_RED_ID, 10.0, "pc"),
                inward_line(&fx.db, ITEM_BLUE_ID, 5.0, "pc"),
            ],
        ),
    )
    .expect("physical receipt");

    let received = purchases::get(&fx.db, res.id).unwrap().unwrap();
    assert_eq!(received.status, "received");
    assert!(received.economics.is_none());
    assert!(!received.items[0].cost.as_ref().unwrap().cost_known);
    assert_eq!(vendor_outstanding_in_db(&fx.db, VENDOR_ID), 0);
    assert_eq!(stock_qty(&fx.db, ITEM_RED_ID, LOCATION_ID), 110.0);
    assert_eq!(stock_qty(&fx.db, ITEM_BLUE_ID, LOCATION_ID), 105.0);

    let purchase = complete_receipt(
        &fx.db,
        res.id,
        &[
            Some((RED_COST * 1000, "per_piece")),
            Some((BLUE_COST * 1000, "per_basis")),
        ],
    )
    .expect("complete receipt");
    let total = 10 * RED_COST + 5 * BLUE_COST;
    assert_eq!(purchase.status, "finalized");
    assert_eq!(purchase.economics.as_ref().unwrap().total, total);
    assert_eq!(purchase.vendor_id, Some(VENDOR_ID));
    assert_eq!(purchase.items.len(), 2);
    assert_eq!(
        purchase.items[0].cost.as_ref().unwrap().unit_price_paise,
        Some(RED_COST)
    );
    assert_eq!(vendor_outstanding_in_db(&fx.db, VENDOR_ID), total);
    assert_eq!(stock_qty(&fx.db, ITEM_RED_ID, LOCATION_ID), 110.0);
    assert_eq!(stock_qty(&fx.db, ITEM_BLUE_ID, LOCATION_ID), 105.0);

    let moves = item_ledger::item_ledger(&fx.db, ITEM_RED_ID, None, true, 50, 0)
        .expect("moves")
        .rows;
    let purchase_moves: Vec<_> = moves.iter().filter(|m| m.kind == "purchase").collect();
    assert_eq!(purchase_moves.len(), 2, "only one movement per receipt");
    assert_eq!(purchase_moves.iter().map(|m| m.qty).sum::<f64>(), 110.0);
}

#[test]
fn create_inward_with_null_vendor_succeeds_for_opening_stock() {
    let fx = setup();
    let res = create_inward(
        &fx.db,
        OWNER_ID,
        receipt(
            None,
            LOCATION_ID,
            vec![inward_line(&fx.db, ITEM_RED_ID, 3.0, "pc")],
        ),
    )
    .expect("create inward with no vendor");
    let purchase = complete_receipt(&fx.db, res.id, &[None]).expect("complete stock only");
    assert_eq!(purchase.vendor_id, None);
    assert_eq!(purchase.vendor_name, None);
    assert_eq!(purchase.economics.as_ref().unwrap().total, 0);
    assert!(!purchase.items[0].cost.as_ref().unwrap().cost_known);
    assert_eq!(stock_qty(&fx.db, ITEM_RED_ID, LOCATION_ID), 103.0);
}

#[test]
fn create_inward_atomic_rolls_back_on_unknown_item() {
    let fx = setup();
    let count = || {
        fx.db.with_raw(|c| {
            c.query_row("SELECT COUNT(*) FROM purchases", [], |r| r.get::<_, i64>(0))
                .unwrap()
        })
    };
    let before = count();
    let res = create_inward(
        &fx.db,
        OWNER_ID,
        receipt(
            Some(VENDOR_ID),
            LOCATION_ID,
            vec![
                inward_line(&fx.db, ITEM_RED_ID, 1.0, "pc"),
                inward_line(&fx.db, 9_999_999, 1.0, "pc"),
            ],
        ),
    );
    assert_app_error(res, |e| matches!(e, AppError::Validation(_)));
    assert_eq!(count(), before);
    assert_eq!(stock_qty(&fx.db, ITEM_RED_ID, LOCATION_ID), PRELOADED_STOCK);
}

#[test]
fn create_inward_rejects_empty_lines() {
    let fx = setup();
    let res = create_inward(&fx.db, OWNER_ID, receipt(None, LOCATION_ID, vec![]));
    assert_app_error_msg(res, "A receipt requires 1 to");
}

#[test]
fn create_inward_rejects_zero_qty() {
    let fx = setup();
    let res = create_inward(
        &fx.db,
        OWNER_ID,
        receipt(
            None,
            LOCATION_ID,
            vec![inward_line(&fx.db, ITEM_RED_ID, 0.0, "pc")],
        ),
    );
    assert_app_error_msg(res, "Receipt quantity must be positive");
}

#[test]
fn create_inward_rejects_negative_qty() {
    let fx = setup();
    let res = create_inward(
        &fx.db,
        OWNER_ID,
        receipt(
            None,
            LOCATION_ID,
            vec![inward_line(&fx.db, ITEM_RED_ID, -1.0, "pc")],
        ),
    );
    assert_app_error_msg(res, "Receipt quantity must be positive");
}

#[test]
fn create_inward_rejects_unknown_unit_type() {
    let fx = setup();
    let line = InwardLine {
        entered_unit_id: 9_999_999,
        ..inward_line(&fx.db, ITEM_RED_ID, 1.0, "pc")
    };
    let res = create_inward(&fx.db, OWNER_ID, receipt(None, LOCATION_ID, vec![line]));
    assert_app_error_msg(res, "Choose an active measurement unit");
}

#[test]
fn complete_inward_rejects_negative_unit_price() {
    let fx = setup();
    let received = create_inward(
        &fx.db,
        OWNER_ID,
        receipt(
            Some(VENDOR_ID),
            LOCATION_ID,
            vec![inward_line(&fx.db, ITEM_RED_ID, 1.0, "pc")],
        ),
    )
    .unwrap();
    assert_app_error_msg(
        complete_receipt(&fx.db, received.id, &[Some((-100_000, "per_piece"))]),
        "Purchases require positive cost",
    );
    assert_eq!(
        purchases::get(&fx.db, received.id).unwrap().unwrap().status,
        "received"
    );
    assert_eq!(
        stock_qty(&fx.db, ITEM_RED_ID, LOCATION_ID),
        PRELOADED_STOCK + 1.0
    );
    assert_eq!(vendor_outstanding_in_db(&fx.db, VENDOR_ID), 0);
}

#[test]
fn create_inward_rejects_unknown_location() {
    let fx = setup();
    let res = create_inward(
        &fx.db,
        OWNER_ID,
        receipt(
            None,
            9_999_999,
            vec![inward_line(&fx.db, ITEM_RED_ID, 1.0, "pc")],
        ),
    );
    assert_app_error_msg(res, "Choose an active stock location");
}

#[test]
fn record_vendor_payment_reduces_outstanding_in_paise() {
    let fx = setup();
    seed_paid_receipt(&fx.db, 20.0, RED_COST, TEST_DAY);
    assert_eq!(vendor_outstanding_in_db(&fx.db, VENDOR_ID), 100_000);

    let outstanding_after = record_vendor_payment_impl(
        &fx.db,
        &fx.owner,
        vendor_payment(VENDOR_ID, 30_000, "upi", TEST_DAY),
    )
    .expect("record vendor payment");
    assert_eq!(outstanding_after, 70_000);
    assert_eq!(vendor_outstanding_in_db(&fx.db, VENDOR_ID), 70_000);
}

#[test]
fn record_vendor_payment_rejects_zero_amount() {
    let fx = setup();
    let res = record_vendor_payment_impl(
        &fx.db,
        &fx.owner,
        vendor_payment(VENDOR_ID, 0, "cash", TEST_DAY),
    );
    assert_app_error_msg(res, "Payment amount is out of range");
}

#[test]
fn record_vendor_payment_rejects_empty_mode() {
    let fx = setup();
    let res = record_vendor_payment_impl(
        &fx.db,
        &fx.owner,
        vendor_payment(VENDOR_ID, 100, "   ", TEST_DAY),
    );
    assert_app_error_msg(res, "Choose a valid vendor payment mode");
}

#[test]
fn record_vendor_payment_rejects_unknown_vendor() {
    let fx = setup();
    let res = record_vendor_payment_impl(
        &fx.db,
        &fx.owner,
        vendor_payment(9_999_999, 100, "cash", TEST_DAY),
    );
    assert_app_error_msg(res, "vendor 9999999");
}

#[test]
fn record_vendor_payment_is_owner_only() {
    use paintkiduakan_lib::commands::vendor_ledger::record_vendor_payment;

    let fx = setup();
    seed_paid_receipt(&fx.db, 1.0, RED_COST, TEST_DAY);
    let app = app_with_db(fx.db, STOCKER_ID, "stocker");
    let state = app.state::<AppState>();
    let payment = || {
        record_vendor_payment(
            state.clone(),
            vendor_payment(VENDOR_ID, 100, "cash", TEST_DAY),
            request_id(),
        )
    };
    assert_app_error(payment(), |e| matches!(e, AppError::Unauthorized(_)));
    {
        let mut session = state.session.lock().unwrap();
        let user = session.as_mut().unwrap();
        user.id = CASHIER_ID;
        user.role = "cashier".into();
    }
    assert_app_error(payment(), |e| matches!(e, AppError::Unauthorized(_)));
    {
        let mut session = state.session.lock().unwrap();
        let user = session.as_mut().unwrap();
        user.id = OWNER_ID;
        user.role = "owner".into();
    }
    payment().expect("owner can record vendor payment");
}

#[test]
fn last_cost_for_item_returns_most_recent_inward_unit_price() {
    let fx = setup();
    seed_paid_receipt(&fx.db, 1.0, 4_000, "2026-05-01");
    assert_eq!(
        purchases::last_cost_for_item(&fx.db, ITEM_RED_ID).unwrap(),
        Some(4_000)
    );
    seed_paid_receipt(&fx.db, 1.0, 4_500, "2026-06-01");
    assert_eq!(
        purchases::last_cost_for_item(&fx.db, ITEM_RED_ID).unwrap(),
        Some(4_500)
    );
}

#[test]
fn last_cost_for_unknown_item_returns_none() {
    let fx = setup();
    let v = purchases::last_cost_for_item(&fx.db, 9_999_999).expect("query");
    assert!(v.is_none());
}

#[test]
fn plywood_receipt_costing_counter_rates_and_partial_return_share_canonical_quantities() {
    use paintkiduakan_lib::commands::{drafts, item_groups, items, sales};
    use serde_json::json;

    let fx = setup();
    let (pc, sqft, ft) = fx
        .db
        .with_raw(|c| (unit_id(c, "pc"), unit_id(c, "sqft"), unit_id(c, "ft")));
    let app = app_with_db(fx.db, OWNER_ID, "owner");
    let state = app.state::<AppState>();
    let as_role = |id, role: &str| {
        let mut session = state.session.lock().unwrap();
        let user = session.as_mut().unwrap();
        user.id = id;
        user.role = role.into();
    };
    let sheet = |name, width| {
        let group = item_groups::create_item_group(
            state.clone(),
            serde_json::from_value(json!({
                "name": name, "stock_unit_id": sqft, "sell_unit_id": pc,
                "price_basis": "sqft", "whole_units_only": true, "retail_rate_milli": 200_000
            }))
            .unwrap(),
            None,
            Some(
                serde_json::from_value(json!({
                    "dimensions": { "length": 8.0, "width": width, "unit_id": ft },
                    "primary_location_id": LOCATION_ID
                }))
                .unwrap(),
            ),
        )
        .unwrap();
        serde_json::to_value(group).unwrap()["variations"][0]["id"]
            .as_i64()
            .unwrap()
    };
    let large = sheet("Plywood 8 x 4", 4.0);
    let narrow = sheet("Plywood 8 x 3", 3.0);
    let physical = |area: f64| purchases::NewPurchase {
        date: None,
        ..receipt(
            Some(VENDOR_ID),
            LOCATION_ID,
            vec![
                InwardLine {
                    item_id: large,
                    qty: 2.0,
                    entered_unit_id: pc,
                    dimensions: Some(purchases::ReceiptDimensions {
                        length: 8.0,
                        width: 4.0,
                        unit_id: ft,
                    }),
                },
                InwardLine {
                    item_id: narrow,
                    qty: area,
                    entered_unit_id: sqft,
                    dimensions: None,
                },
            ],
        )
    };
    as_role(STOCKER_ID, "stocker");
    let save_draft = |area| {
        save_purchase_draft(
            state.clone(),
            json!({
                "kind": "purchase", "vendorId": VENDOR_ID, "locationId": LOCATION_ID,
                "draftLines": [
                    { "itemId": large, "groupId": null, "rowId": "large", "mode": "dimensions", "qty": 2.0,
                      "dimensions": { "length": 8.0, "width": 4.0, "unit_id": ft } },
                    { "itemId": narrow, "groupId": null, "rowId": "narrow", "mode": "sqft", "qty": area }
                ]
            }),
        )
    };
    let draft_id = save_draft(47.0);
    assert_app_error_msg(
        purchases::cmd_create_inward(state.clone(), physical(47.0), draft_id),
        "does not match",
    );
    let retained = drafts::cmd_get_draft(state.clone(), "purchase".into())
        .unwrap()
        .unwrap();
    assert_eq!((retained.id, retained.user_id), (draft_id, STOCKER_ID));
    let saved: serde_json::Value = serde_json::from_str(&retained.data_json).unwrap();
    assert_eq!(saved["draftLines"][1]["qty"], 47.0);
    assert_eq!(save_draft(48.0), draft_id);
    let received = purchases::cmd_create_inward(state.clone(), physical(48.0), draft_id).unwrap();
    assert!(drafts::cmd_get_draft(state.clone(), "purchase".into())
        .unwrap()
        .is_none());
    let replay = purchases::cmd_create_inward(state.clone(), physical(48.0), draft_id).unwrap();
    assert_eq!(replay.id, received.id);
    let stocker_view = purchases::cmd_get_purchase(state.clone(), received.id)
        .unwrap()
        .unwrap();
    assert_eq!(
        stocker_view
            .items
            .iter()
            .map(|line| (
                line.entered_unit_code.as_str(),
                line.piece_qty,
                line.basis_qty
            ))
            .collect::<Vec<_>>(),
        [("pc", 2.0, 64.0), ("sqft", 2.0, 48.0)]
    );
    let cost_request = || {
        costing(
            &stocker_view,
            &[Some((1_600_000, "per_piece")), Some((60_000, "per_basis"))],
        )
    };
    assert_app_error(
        purchases::cmd_complete_inward(state.clone(), cost_request(), request_id()),
        |e| matches!(e, AppError::Unauthorized(_)),
    );

    as_role(OWNER_ID, "owner");
    let cost_id = request_id();
    let complete =
        || purchases::cmd_complete_inward(state.clone(), cost_request(), cost_id.clone()).unwrap();
    let completed = complete();
    assert_eq!(complete().id, completed.id);
    assert_eq!(completed.economics.as_ref().unwrap().total, 6080);
    assert_eq!(completed.economics.as_ref().unwrap().balance_paise, 6080);
    assert_eq!(
        completed.items[0].cost.as_ref().unwrap().gross_paise,
        Some(3200)
    );
    assert_eq!(
        completed.items[1].cost.as_ref().unwrap().gross_paise,
        Some(2880)
    );
    assert_app_error(
        purchases::cmd_complete_inward(state.clone(), cost_request(), request_id()),
        |e| matches!(e, AppError::Conflict(_)),
    );
    {
        let guard = state.db.lock().unwrap();
        let db = guard.as_ref().unwrap();
        assert_eq!(stock_qty(db, large, LOCATION_ID), 64.0);
        assert_eq!(stock_qty(db, narrow, LOCATION_ID), 48.0);
        assert_eq!(vendor_outstanding_in_db(db, VENDOR_ID), 6080);
    }

    as_role(CASHIER_ID, "cashier");
    let cashier_view = purchases::cmd_get_purchase(state.clone(), received.id)
        .unwrap()
        .unwrap();
    let view = serde_json::to_value(cashier_view).unwrap();
    for key in ["total", "paid_paise", "balance_paise", "payments"] {
        assert!(view.get(key).is_none(), "cashier receipt leaked {key}");
    }
    for line in view["items"].as_array().unwrap() {
        for key in [
            "cost_known",
            "cost_rate_milli",
            "cost_basis",
            "unit_price_paise",
            "gross_paise",
        ] {
            assert!(line.get(key).is_none(), "cashier receipt leaked {key}");
        }
    }
    let catalogue_patch = || serde_json::from_value(json!({ "retail_rate_milli": 1_000 })).unwrap();
    assert_app_error(
        item_groups::set_variation_price(state.clone(), large, catalogue_patch()),
        |e| matches!(e, AppError::Unauthorized(_)),
    );
    let redacted =
        serde_json::to_value(items::get_item(state.clone(), large).unwrap().unwrap()).unwrap();
    assert_eq!(redacted["cost_paise"], 0);
    assert!(redacted.get("cost_known").is_none() && redacted.get("cost_rate_milli").is_none());

    let entered = |item, qty, code: &str, unit, rate, mode: &str| sales::CartLine {
        unit_type: code.into(),
        entered_unit_id: Some(unit),
        rate_milli_paise: Some(rate),
        rate_basis: Some(mode.into()),
        ..item_line(item, qty, 0)
    };
    let date = chrono::Local::now().format("%Y-%m-%d").to_string();
    let sale = |lines| final_sale(Some(CUSTOMER_ID), &date, 0, vec![], lines);
    assert_app_error_msg(
        sales::cmd_create_sale(
            state.clone(),
            sale(vec![entered(large, 1.0, "pc", pc, 0, "per_piece")]),
            request_id(),
        ),
        "zero rate",
    );
    let sale_id = sales::cmd_create_sale(
        state.clone(),
        sale(vec![
            entered(large, 2.0, "pc", pc, 8_000_000, "per_piece"),
            entered(narrow, 24.0, "sqft", sqft, 250_000, "per_basis"),
        ]),
        request_id(),
    )
    .unwrap();
    let invoice = sales::cmd_get_sale(state.clone(), sale_id)
        .unwrap()
        .unwrap();
    assert_eq!(invoice.total, 22_000);
    assert_eq!(
        (
            invoice.items[0].snapshot.basis_qty,
            invoice.items[0].snapshot.gross_paise
        ),
        (64.0, 16_000)
    );
    assert_eq!(
        (
            invoice.items[1].snapshot.piece_qty,
            invoice.items[1].snapshot.gross_paise
        ),
        (1.0, 6000)
    );
    assert_app_error(
        sales::cmd_list_price_edits(state.clone(), sale_id).map(|_| ()),
        |e| matches!(e, AppError::Unauthorized(_)),
    );
    as_role(OWNER_ID, "owner");
    let edits = sales::cmd_list_price_edits(state.clone(), sale_id).unwrap();
    assert_eq!(
        edits
            .iter()
            .map(|edit| (
                edit.edited_by,
                edit.after_rate_basis.as_str(),
                edit.after_total_paise
            ))
            .collect::<Vec<_>>(),
        [
            (CASHIER_ID, "per_piece", 16_000),
            (CASHIER_ID, "per_basis", 6000)
        ]
    );
    let repriced =
        item_groups::set_variation_price(state.clone(), large, catalogue_patch()).unwrap();
    assert_eq!(repriced.rates.catalogue_rate_milli, Some(1000));
    assert_app_error(
        item_groups::update_variation(
            state.clone(),
            large,
            serde_json::from_value(json!({
                "dimensions": { "length": 8.0, "width": 5.0, "unit_id": ft }
            }))
            .unwrap(),
        ),
        |e| matches!(e, AppError::Conflict(_)),
    );
    let historical = sales::cmd_get_sale(state.clone(), sale_id)
        .unwrap()
        .unwrap();
    assert_eq!(historical.items[0].snapshot.rate_milli_paise, 8_000_000);
    let historical_receipt = purchases::cmd_get_purchase(state.clone(), received.id)
        .unwrap()
        .unwrap();
    assert_eq!(historical_receipt.items[0].measure, Some(32.0));
    assert_eq!(
        historical_receipt.items[0]
            .cost
            .as_ref()
            .unwrap()
            .gross_paise,
        Some(3200)
    );

    let db = state.db.lock().unwrap().take().unwrap();
    let cost_snapshot = |line_id| {
        db.with_raw(|c| {
            c.query_row(
                "SELECT cost_known,cost_total_paise FROM sale_items WHERE id=?1",
                [line_id],
                |r| Ok((r.get::<_, bool>(0)?, r.get::<_, Option<i64>>(1)?)),
            )
            .unwrap()
        })
    };
    assert_eq!(cost_snapshot(invoice.items[0].id), (true, Some(3200)));
    assert_eq!(cost_snapshot(invoice.items[1].id), (true, Some(1440)));
    let due = || customer_outstanding_in_db(&db, CUSTOMER_ID);
    assert_eq!(due(), 22_000);

    let refund = |amount| sales::CreateSaleReturnPayload {
        sale_id,
        customer_id: Some(CUSTOMER_ID),
        date: Some(date.clone()),
        reason: Some("one sheet returned".into()),
        payment_modes: vec![pay("balance", amount)],
        owner_pin: String::new(),
        lines: vec![sales::CreateSaleReturnLine {
            sale_item_id: invoice.items[0].id,
            item_id: Some(large),
            qty: 32.0,
            entered_unit_id: Some(sqft),
            refund_line_paise: Some(amount),
            ..Default::default()
        }],
    };
    assert!(matches!(
        sales::create_sale_return(&db, OWNER_ID, refund(8001)),
        Err(sales::ReturnError::RefundExceedsPrice { allowed: 8000, .. })
    ));
    assert_eq!(stock_qty(&db, large, LOCATION_ID), 0.0);
    assert_eq!(due(), 22_000);
    let return_id = sales::create_sale_return(&db, OWNER_ID, refund(8000)).unwrap();
    let returned = sales::get_return(&db, return_id).unwrap().unwrap();
    assert_eq!(
        (
            returned.lines[0].snapshot.basis_qty,
            returned.lines[0].snapshot.piece_qty
        ),
        (32.0, 1.0)
    );
    assert_eq!(stock_qty(&db, large, LOCATION_ID), 32.0);
    assert_eq!(stock_qty(&db, narrow, LOCATION_ID), 24.0);
    assert_eq!(due(), 14_000);
    assert_eq!(sale_total(&db, sale_id), 22_000);
    assert_eq!(cost_snapshot(invoice.items[0].id), (true, Some(3200)));
}
