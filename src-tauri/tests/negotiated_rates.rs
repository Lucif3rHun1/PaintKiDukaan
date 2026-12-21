#[path = "rust/common.rs"]
mod common;

use common::*;
use paintkiduakan_lib::commands::{auth::AppState, customers, item_groups, sales};
use serde_json::json;
use tauri::{Manager, State};

const A: Option<i64> = Some(CUSTOMER_ID);

fn counter() -> (tauri::App<tauri::test::MockRuntime>, i64, i64, i64) {
    let db = setup().db;
    let pc = db.with_raw(|c| unit_id(c, "pc"));
    let app = app_with_db(db, OWNER_ID, "owner");
    let state = app.state::<AppState>();
    let b = customers::create_customer_inline(
        state.clone(),
        customers::CreateCustomerInline {
            name: "Customer B".into(),
            phone: "9000000002".into(),
            customer_type_id: None,
        },
    )
    .unwrap();
    let group = item_groups::create_item_group(
        state.clone(),
        serde_json::from_value(json!({
            "name": "Enamel", "stock_unit_id": pc, "sell_unit_id": pc,
            "price_basis": "per_unit", "whole_units_only": true, "retail_rate_milli": 100_000
        }))
        .unwrap(),
        Some(serde_json::from_value(json!([{"name":"Colour","position":1}])).unwrap()),
        None,
    )
    .unwrap();
    let group = serde_json::to_value(group).unwrap();
    let axis = group["axes"][0]["id"].as_i64().unwrap();
    let [red, blue] = ["Crimson", "Navy"].map(|colour| {
        let value = item_groups::create_item_axis_value(
            state.clone(),
            axis,
            serde_json::from_value(json!({"value": colour})).unwrap(),
        )
        .unwrap();
        let item = item_groups::create_variation(
            state.clone(),
            group["id"].as_i64().unwrap(),
            serde_json::from_value(json!({
                "variation_label": colour, "axis_values": [[axis, value]],
                "primary_location_id": LOCATION_ID
            }))
            .unwrap(),
        )
        .unwrap();
        stock_in(
            state.db.lock().unwrap().as_ref().unwrap(),
            item.id,
            LOCATION_ID,
            20.0,
        );
        item.id
    });
    (app, red, blue, b.id)
}

fn automatic(item: i64, qty: f64) -> sales::CartLine {
    sales::CartLine {
        kind: "item".into(),
        item_id: Some(item),
        unit_type: "pc".into(),
        qty,
        ..Default::default()
    }
}

fn post(state: State<'_, AppState>, sale: sales::NewSale) -> sales::Sale {
    let id = sales::cmd_create_sale(state.clone(), sale, request_id()).unwrap();
    sales::cmd_get_sale(state, id).unwrap().unwrap()
}

#[test]
fn next_sale_uses_the_latest_agreed_rate_only_for_that_customer_and_variation() {
    let (app, red, blue, b) = counter();
    let sell = |line, paid| {
        post(
            app.state(),
            final_sale(A, TEST_DAY, paid, vec![pay("cash", paid)], vec![line]),
        )
    };
    let first = sell(item_line(red, 3.0, 98), 294);
    assert_eq!(first.total, 294);
    assert_eq!(first.items[0].snapshot.rate_milli_paise, 98_000);
    let resolve =
        |item, customer| sales::cmd_resolve_sale_line_rate(app.state(), item, customer).unwrap();
    let rate = resolve(red, A);
    assert_eq!(rate.catalogue_rate_milli, Some(100_000));
    assert_eq!(rate.rate_milli_paise, Some(98_000));
    assert_eq!(rate.rate_basis, "per_piece");
    assert_eq!(rate.reference_sale_item_id, Some(first.items[0].id));
    let next = sell(automatic(red, 3.0), 294);
    assert_eq!(next.total, 294);
    assert_eq!(next.items[0].snapshot.rate_basis, "per_piece");

    let lower = sell(item_line(red, 1.0, 95), 95);
    let rate = resolve(red, A);
    assert_eq!(rate.rate_milli_paise, Some(95_000));
    assert_eq!(rate.reference_sale_item_id, Some(lower.items[0].id));
    assert_eq!(sell(automatic(red, 2.0), 190).total, 190);
    for (item, customer) in [(red, Some(b)), (red, None), (blue, A)] {
        let rate = resolve(item, customer);
        assert_eq!(rate.rate_milli_paise, Some(100_000));
        assert_eq!(rate.rate_basis, "per_basis");
        assert_eq!(rate.reference_sale_item_id, None);
        let preview =
            sales::cmd_preview_cart_total(app.state(), vec![automatic(item, 3.0)], 0, customer)
                .unwrap();
        assert_eq!(preview.cart_total_paise, 300);
    }
}

#[test]
fn discounts_and_partial_refunds_do_not_reprice_history_and_full_returns_remove_it() {
    let (app, red, _, _) = counter();
    let earlier = post(
        app.state(),
        final_sale(
            A,
            TEST_DAY,
            98,
            vec![pay("cash", 98)],
            vec![item_line(red, 1.0, 98)],
        ),
    );
    let mut line = item_line(red, 3.0, 95);
    line.line_discount = 12;
    let mut sale = final_sale(A, TEST_DAY, 264, vec![pay("cash", 264)], vec![line]);
    sale.bill_discount = 9;
    let latest = post(app.state(), sale);
    assert_eq!(latest.total, 264);
    let preview = || {
        sales::cmd_preview_cart_total(app.state(), vec![automatic(red, 1.0)], 0, A)
            .unwrap()
            .cart_total_paise
    };
    let refund = |bill: &sales::Sale, qty, amount| {
        sales::cmd_create_sale_return(
            app.state(),
            sales::CreateSaleReturnPayload {
                sale_id: bill.id,
                customer_id: A,
                date: Some(TEST_DAY.into()),
                reason: None,
                owner_pin: String::new(),
                lines: vec![sales::CreateSaleReturnLine {
                    sale_item_id: bill.items[0].id,
                    qty,
                    refund_line_paise: Some(amount),
                    ..Default::default()
                }],
                payment_modes: vec![pay("cash", amount)],
            },
            request_id(),
        )
        .unwrap();
    };
    assert_eq!(preview(), 95);
    refund(&latest, 1.0, 60);
    assert_eq!(preview(), 95);
    refund(&latest, 2.0, 204);
    assert_eq!(preview(), 98);
    refund(&earlier, 1.0, 98);
    assert_eq!(preview(), 100);
}

#[test]
fn provisional_preview_keeps_the_snapshot_only_for_the_same_customer() {
    let (app, red, _, b) = counter();
    let negotiate = |customer, rate| {
        post(
            app.state(),
            final_sale(
                customer,
                TEST_DAY,
                0,
                vec![],
                vec![item_line(red, 1.0, rate)],
            ),
        )
    };
    negotiate(A, 98);
    let mut provisional = final_sale(A, TEST_DAY, 0, vec![], vec![automatic(red, 1.0)]);
    provisional.kind = "fbill".into();
    let saved = post(app.state(), provisional);
    assert_eq!(saved.total, 98);
    negotiate(A, 94);
    let preview = |customer, mut line: sales::CartLine| {
        line.sale_item_id = Some(saved.items[0].id);
        sales::cmd_preview_cart_total(app.state(), vec![line], 0, customer)
            .unwrap()
            .cart_total_paise
    };
    assert_eq!(preview(A, automatic(red, 1.0)), 98);
    assert_eq!(preview(None, automatic(red, 1.0)), 100);
    assert_eq!(preview(Some(b), automatic(red, 1.0)), 100);
    negotiate(Some(b), 96);
    assert_eq!(preview(Some(b), automatic(red, 1.0)), 96);
    assert_eq!(preview(Some(b), item_line(red, 1.0, 97)), 97);
}
