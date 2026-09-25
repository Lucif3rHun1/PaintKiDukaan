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

fn seed_minimum(db: &Db) {
    db.with_raw(|c| {
        c.execute(
            "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at) \
             VALUES ('test', 'owner', X'00', X'00', 6, 0, 0)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO locations (name, is_active, created_at, updated_at) VALUES ('Main', 1, 0, 0)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO customers (name, phone, opening_balance_paise, created_at, updated_at) \
             VALUES ('Cust', '999', 0, 0, 0)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO sales (id, no, status, date, subtotal, bill_discount, total, paid_amount, customer_id, user_id) \
             VALUES (1, 'INV-1', 'final', '2025-01-01', 100, 0, 100, 100, 1, 1)",
            [],
        )
        .unwrap();
    });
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
    let db = Db::open_in_memory().unwrap();
    seed_minimum(&db);
    seed_return_with_date(&db, 1, None, 1_700_000_000_000);
    seed_return_with_date(&db, 2, Some("2025-06-01"), 1_730_000_000_000);

    for id in [1, 2] {
        let ret = sales_mod::get_return(&db, id).expect("get_return must succeed for NULL-date rows");
        assert!(ret.is_some());
    }
}
