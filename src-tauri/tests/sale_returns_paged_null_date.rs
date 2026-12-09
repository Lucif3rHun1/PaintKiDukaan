//! Regression: cmd_list_sale_returns_paged + sibling SELECTs in commands::sales
//! must not raise AppError::Db on rows where sale_returns.date IS NULL. The
//! previous SELECT used COALESCE(sr.date, sr.created_at), which yields INTEGER
//! when date is NULL; the mapper called r.get::<_, String>(3)? on that
//! column and rusqlite rejected it with InvalidColumnType. The AppError::Db
//! path then surfaced the user-facing
//! "Something went wrong with the local database." toast. Same problem for
//! sr.created_at (INTEGER) being read as String.
//!
//! get_return runs the same RETURN_SELECT and return_header mapper as
//! cmd_list_sale_returns_paged, against a NULL-date and a dated row.

use paintkiduakan_lib::commands::sales as sales_mod;
use paintkiduakan_lib::db::Db;

#[path = "rust/common.rs"]
mod common;
use common::*;

fn seed_minimum(db: &Db) {
    let id = sales_mod::create_final_bill(
        db,
        OWNER_ID,
        final_sale(
            Some(CUSTOMER_ID),
            "2025-01-01",
            100,
            vec![pay("cash", 100)],
            vec![item_line(ITEM_RED_ID, 1.0, 100)],
        ),
    )
    .unwrap();
    assert_eq!(id, 1);
}

fn seed_return_with_date(db: &Db, id: i64, date: Option<&str>, created_at: i64) {
    db.with_raw(|c| {
        c.execute(
            "INSERT INTO sale_returns (id, sale_id, refund_total_paise, reason, no, date, created_at, created_by) \
             VALUES (?1, 1, 100, NULL, 'R-1', ?2, ?3, 1)",
            rusqlite::params![id, date, created_at],
        )
        .unwrap();
    });
}

#[test]
fn get_return_handles_null_date_row() {
    let db = setup().db;
    seed_minimum(&db);
    seed_return_with_date(&db, 1, None, 1_700_000_000_000);
    seed_return_with_date(&db, 2, Some("2025-06-01"), 1_730_000_000_000);

    let fallback = sales_mod::get_return(&db, 1).unwrap().unwrap();
    let explicit = sales_mod::get_return(&db, 2).unwrap().unwrap();
    assert!(
        !fallback.date.is_empty(),
        "NULL-date return needs a formatted fallback"
    );
    assert_eq!(explicit.date, "2025-06-01");
}
