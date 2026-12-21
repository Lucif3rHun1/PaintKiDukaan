#[path = "rust/common.rs"]
mod common;

use common::*;
use paintkiduakan_lib::commands::{auth::AppState, item_groups, purchases, sales, units};
use paintkiduakan_lib::db::Db;
use serde_json::json;
use tauri::Manager;

// Thousandths of a 1500 mm cut: 12 mm, 13.5 mm (round up), 15 mm.
const CASES: [(f64, f64); 3] = [(0.008, 0.012), (0.009, 0.014), (0.010, 0.015)];

fn fractional_length_item() -> (Db, i64, i64) {
    let db = setup().db;
    let metre = db.with_raw(|c| unit_id(c, "m"));
    let app = app_with_db(db, OWNER_ID, "owner");
    let state = app.state::<AppState>();
    let cut = units::create_unit(
        state.clone(),
        serde_json::from_value(json!({
            "code": "cut", "label": "1.5 m cut", "dimension_class": "length",
            "base_code": "m", "factor_to_base": 1.5, "quantity_precision": 3,
            "is_sellable": true
        }))
        .unwrap(),
    )
    .unwrap();
    let group = item_groups::create_item_group(
        state.clone(),
        serde_json::from_value(json!({
            "name": "Trim", "stock_unit_id": metre, "sell_unit_id": cut.id,
            "price_basis": "metre", "whole_units_only": false
        }))
        .unwrap(),
        None,
        None,
    )
    .unwrap();
    let group = serde_json::to_value(group).unwrap();
    let item = &group["variations"][0];
    assert_eq!(item["measure"], 1.5);
    let db = state.db.lock().unwrap().take().unwrap();
    (db, item["id"].as_i64().unwrap(), cut.id)
}

#[test]
fn purchase_records_fractional_cuts_to_the_nearest_millimetre() {
    let (db, item, _) = fractional_length_item();
    for (qty, metres) in CASES {
        let line = inward_line(&db, item, qty, "cut");
        let request = receipt(Some(VENDOR_ID), LOCATION_ID, vec![line]);
        let id = purchases::create_inward(&db, OWNER_ID, request).unwrap().id;
        let purchase = purchases::get(&db, id).unwrap().unwrap();
        let saved = &purchase.items[0];
        assert_eq!(saved.entered_qty, qty);
        assert_eq!(saved.basis_unit_code, "m");
        assert_eq!(saved.basis_qty, metres, "purchased {qty} cuts");
    }
}

#[test]
fn sale_records_fractional_cuts_to_the_nearest_millimetre() {
    let (db, item, cut) = fractional_length_item();
    let stock = inward_line(&db, item, 1.0, "cut");
    purchases::create_inward(&db, OWNER_ID, receipt(None, LOCATION_ID, vec![stock])).unwrap();

    for (qty, metres) in CASES {
        // Price per cut so the payment cannot depend on the rounding under test.
        let mut line = item_line(item, qty, 1000);
        line.unit_type = "cut".into();
        line.entered_unit_id = Some(cut);
        let paid = (qty * 1000.0).round() as i64;
        let sale = final_sale(None, TEST_DAY, paid, vec![pay("cash", paid)], vec![line]);
        let id = sales::create_final_bill(&db, OWNER_ID, sale).unwrap();
        let bill = sales::get(&db, id).unwrap().unwrap();
        let saved = &bill.items[0].snapshot;
        assert_eq!(saved.entered_qty, qty);
        assert_eq!(saved.basis_unit_code, "m");
        assert_eq!(saved.basis_qty, metres, "sold {qty} cuts");
    }
}
