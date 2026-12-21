#[path = "rust/common.rs"]
mod common;

use common::{app_with_db, setup, ITEM_RED_ID, OWNER_ID};
use paintkiduakan_lib::commands::{auth::AppState, brands, categories};
use paintkiduakan_lib::error::AppError;
use tauri::Manager;

fn shop() -> tauri::App<tauri::test::MockRuntime> {
    let db = setup().db;
    db.with_raw(|c| {
        c.execute_batch(
            "INSERT INTO brands (id, name, created_at, updated_at)
             VALUES (101, 'Used brand', 0, 0), (102, 'Unused brand', 0, 0);
             INSERT INTO categories (id, name, created_at, updated_at)
             VALUES (201, 'Used category', 0, 0), (202, 'Unused category', 0, 0);",
        )
        .unwrap();
        let linked = c
            .execute(
                "UPDATE item_groups SET brand_id = 101, category_id = 201
                 WHERE id = (SELECT group_id FROM items WHERE id = ?1)",
                [ITEM_RED_ID],
            )
            .unwrap();
        assert_eq!(linked, 1);
    });
    app_with_db(db, OWNER_ID, "owner")
}

fn status(state: &AppState, table: &str, id: i64) -> (bool, i64) {
    state.db.lock().unwrap().as_ref().unwrap().with_raw(|c| {
        c.query_row(
            &format!("SELECT is_active, updated_at FROM {table} WHERE id = ?1"),
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    })
}

#[test]
fn unused_brand_can_be_deactivated() {
    let app = shop();
    let state = app.state::<AppState>();
    brands::deactivate_brand(state.clone(), 102).unwrap();
    assert!(!status(&state, "brands", 102).0);
}

#[test]
fn brand_referenced_by_item_group_stays_active() {
    let app = shop();
    let state = app.state::<AppState>();
    let err = brands::deactivate_brand(state.clone(), 101).unwrap_err();
    assert!(matches!(err, AppError::Conflict(_)), "{err:?}");
    assert_eq!(status(&state, "brands", 101), (true, 0));
}

#[test]
fn unused_category_can_be_deactivated() {
    let app = shop();
    let state = app.state::<AppState>();
    categories::deactivate_category(state.clone(), 202).unwrap();
    assert!(!status(&state, "categories", 202).0);
}

#[test]
fn category_referenced_by_item_group_stays_active() {
    let app = shop();
    let state = app.state::<AppState>();
    let err = categories::deactivate_category(state.clone(), 201).unwrap_err();
    assert!(matches!(err, AppError::Conflict(_)), "{err:?}");
    assert_eq!(status(&state, "categories", 201), (true, 0));
}
