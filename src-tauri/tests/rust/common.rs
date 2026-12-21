//! Shared fixtures for the sales / day_close / purchases integration tests.
//!
//! Tests run against a real SQLCipher database (`Db::open_in_memory()`) with
//! the production `schema_final` applied — same path the binary uses at first
//! launch. No mocks of the DB, no mocks of the `Db` wrapper, no mocks of the
//! command bodies. The database starts directly on the v2 schema.
//!
//! `setup()` returns a `Fixture` with:
//!   * one active owner user (id 1),
//!   * one active cashier user (id 2),
//!   * one active default location (id 1),
//!   * one customer (id 1) with zero opening balance,
//!   * one vendor (id 1) with zero opening balance,
//!   * two items (`Red`, `Blue`) each with 100 base units of stock
//!     pre-loaded via `purchases::create_inward`, and
//!   * a `paintkiduakan_lib::session::User` per role for command functions
//!     that take `&User` instead of `i64`.
//!
//! Test bodies call the underlying business functions the Tauri commands
//! delegate to (`sales::create_final_bill`, `day_close::trigger_day_close`,
//! `purchases::create_inward`, `customer_ledger::record_customer_payment_impl`,
//! `vendors::record_vendor_payment`). This exercises the same write path the
//! Tauri command body runs without standing up a Tauri runtime. See
//! `.omo/notepads/integration-tests/learnings.md` §2 for the production-code
//! friction this surfaces.

#![allow(dead_code)] // Per-test binaries only use a subset of helpers.

use paintkiduakan_lib::commands::auth::{AppState, User as AuthUser};
use paintkiduakan_lib::commands::day_close::NewDayClose;
use paintkiduakan_lib::commands::items::{self, NewItem};
use paintkiduakan_lib::commands::purchases::{
    self, CompleteInward, InwardLine, NewPurchase, Purchase, ReceiptKind,
};
use paintkiduakan_lib::commands::sales::{CartLine, NewSale, PaymentSplit};
use paintkiduakan_lib::commands::vendors::VendorPayment;
use paintkiduakan_lib::db::Db;
use paintkiduakan_lib::error::{AppError, AppResult};
use paintkiduakan_lib::session::{Role, User};
use rusqlite::{params, Connection};
use serde_json::json;
use tauri::Manager;

/// Stable test ids — the seed runs in a fixed order so tests can refer to
/// specific rows by id without a SELECT round-trip.
pub const OWNER_ID: i64 = 1;
pub const CASHIER_ID: i64 = 2;
pub const STOCKER_ID: i64 = 3;
pub const LOCATION_ID: i64 = 1;
pub const CUSTOMER_ID: i64 = 1;
pub const VENDOR_ID: i64 = 1;
pub const ITEM_RED_ID: i64 = 1;
pub const ITEM_BLUE_ID: i64 = 2;

/// The single closing day used by the day-close cross-command flow tests.
pub const TEST_DAY: &str = "2026-06-19";

/// All per-item stock is pre-loaded at 100 base units via a single inward.
pub const PRELOADED_STOCK: f64 = 100.0;

/// All money values in this fixture are paise (integer). 1 INR = 100 paise.
pub const RED_RETAIL: i64 = 10_000; // ₹100.00
pub const RED_COST: i64 = 5_000; // ₹50.00
pub const BLUE_RETAIL: i64 = 20_000; // ₹200.00
pub const BLUE_COST: i64 = 10_000; // ₹100.00

pub fn request_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Owned snapshot of the in-memory database plus the seed ids and session
/// users. Dropping the fixture drops the in-memory DB.
pub struct Fixture {
    pub db: Db,
    pub owner: User,
    pub cashier: User,
    pub stocker: User,
    pub customer_phone: &'static str,
    pub vendor_phone: Option<&'static str>,
}

/// Build a fresh in-memory database with the production schema and canonical fixture.
pub fn setup() -> Fixture {
    let db = Db::open_in_memory().expect("Db::open_in_memory should open with prod cipher");

    seed_users(&db);
    seed_location(&db);
    seed_customer(&db);
    seed_vendor(&db);
    let db = seed_items(db);
    seed_initial_stock(&db);

    let owner = User {
        id: OWNER_ID,
        name: "Owner".into(),
        role: Role::Owner,
    };
    let cashier = User {
        id: CASHIER_ID,
        name: "Cashier".into(),
        role: Role::Cashier,
    };
    let stocker = User {
        id: STOCKER_ID,
        name: "Stocker".into(),
        role: Role::Stocker,
    };

    Fixture {
        db,
        owner,
        cashier,
        stocker,
        customer_phone: "9876543210",
        vendor_phone: Some("9876501234"),
    }
}

fn seed_users(db: &Db) {
    db.with_raw(|c| {
        c.execute(
            "INSERT INTO users \
                (name, role, pin_salt, pin_verifier, pin_length, is_active, created_at, updated_at) \
             VALUES ('Owner','owner',   X'00',X'00',6,1,0,0)",
            [],
        )
        .expect("seed owner");
        c.execute(
            "INSERT INTO users \
                (name, role, pin_salt, pin_verifier, pin_length, is_active, created_at, updated_at) \
             VALUES ('Cashier','cashier',X'00',X'00',6,1,0,0)",
            [],
        )
        .expect("seed cashier");
        c.execute(
            "INSERT INTO users \
                (name, role, pin_salt, pin_verifier, pin_length, is_active, created_at, updated_at) \
             VALUES ('Stocker','stocker',X'00',X'00',6,1,0,0)",
            [],
        )
        .expect("seed stocker");
    });
}

fn seed_location(db: &Db) {
    db.with_raw(|c| {
        c.execute(
            "INSERT INTO locations \
                (name, zone, is_default, is_active, created_at, updated_at) \
             VALUES ('Shop',NULL,1,1,0,0)",
            [],
        )
        .expect("seed location");
    });
}

fn seed_customer(db: &Db) {
    // The production `create_customer` Tauri command body is inline (no
    // `create_customer_impl(db, &user, payload)` export). Replay the same
    // INSERT here so the row is byte-identical to what the command would
    // write.
    db.with_raw(|c| {
        c.execute(
            "INSERT INTO customers \
                (name, phone, customer_type_id, is_flagged, opening_balance_paise, notes, is_active, created_at, updated_at) \
             VALUES ('Walk-in Customer', '9876543210', NULL, 0, 0, NULL, 1, \
                     (CAST(strftime('%s','now') AS INTEGER) * 1000), \
                     (CAST(strftime('%s','now') AS INTEGER) * 1000))",
            [],
        )
        .expect("seed customer");
    });
    let id: i64 = db.with_raw(|c| {
        c.query_row(
            "SELECT id FROM customers WHERE phone = '9876543210'",
            [],
            |r| r.get(0),
        )
        .expect("customer id")
    });
    assert_eq!(id, CUSTOMER_ID, "customer id drift broke fixture");
}

fn seed_vendor(db: &Db) {
    // The production `create_vendor` is a `#[tauri::command]` whose body is
    // inline (no separate `create_vendor_impl(db, &user, payload)` export).
    // We replay the same INSERT here to keep the fixture honest: the row
    // produced must be byte-identical to what the Tauri command would write.
    let now = chrono::Utc::now().timestamp_millis();
    db.with_raw(|c| {
        c.execute(
            "INSERT INTO vendors \
                (name, phone, opening_balance_paise, notes, is_active, created_at, updated_at) \
             VALUES ('Acme Paints', '9876501234', 0, NULL, 1, ?1, ?1)",
            rusqlite::params![now],
        )
        .expect("seed vendor");
    });
    let id: i64 = db.with_raw(|c| {
        c.query_row(
            "SELECT id FROM vendors WHERE name = 'Acme Paints'",
            [],
            |r| r.get(0),
        )
        .expect("vendor id")
    });
    assert_eq!(id, VENDOR_ID, "vendor id drift broke fixture");
}

pub fn app_with_db(db: Db, id: i64, role: &str) -> tauri::App<tauri::test::MockRuntime> {
    let app = tauri::test::mock_app();
    app.manage(AppState {
        db: std::sync::Mutex::new(Some(db)),
        session: std::sync::Mutex::new(Some(AuthUser {
            id,
            name: role.into(),
            role: role.into(),
            is_active: true,
        })),
        ..AppState::default()
    });
    app
}

pub fn save_purchase_draft(state: tauri::State<'_, AppState>, data: serde_json::Value) -> i64 {
    use paintkiduakan_lib::commands::drafts::{cmd_save_draft, SaveDraftPayload};

    let draft = cmd_save_draft(
        state,
        SaveDraftPayload {
            form_type: "purchase".into(),
            data_json: data.to_string(),
        },
    )
    .expect("save actor's purchase draft");
    assert!(draft.id > 0);
    draft.id
}

fn seed_items(db: Db) -> Db {
    let app = app_with_db(db, OWNER_ID, "owner");
    let state = app.state::<AppState>();
    for (id, name, retail, cost) in [
        (ITEM_RED_ID, "Red", RED_RETAIL, RED_COST),
        (ITEM_BLUE_ID, "Blue", BLUE_RETAIL, BLUE_COST),
    ] {
        let payload: NewItem = serde_json::from_value(json!({
            "name": name,
            "primary_location_id": LOCATION_ID,
            "retail_price_paise": retail,
            "cost_paise": cost,
        }))
        .unwrap();
        let item = items::create_item(state.clone(), payload).expect("seed default variation");
        assert_eq!(item.id, id, "item id drift broke fixture");
    }
    let db = state.db.lock().unwrap().take().unwrap();
    db
}

pub fn unit_id(c: &Connection, code: &str) -> i64 {
    c.query_row("SELECT id FROM units WHERE code=?1", [code], |r| r.get(0))
        .expect("fixture unit must exist")
}

/// Seed an extra item for low-level bin fixtures that borrow an already open DB.
pub fn seed_stock_item(db: &Db, sku: &str, code: &str, basis: &str) -> i64 {
    db.with_raw(|c| {
        let unit = unit_id(c, code);
        c.execute(
            "INSERT INTO item_groups (name,stock_unit_id,sell_unit_id,price_basis,whole_units_only,
              retail_rate_milli,cost_rate_milli,created_at,updated_at)
             VALUES (?1,?2,?2,?3,?4,10000000,5000000,0,0)",
            params![sku, unit, basis, code == "pc"],
        )
        .unwrap();
        let group = c.last_insert_rowid();
        c.execute(
            "INSERT INTO items (group_id,sku_code,variation_label,combination_key,is_default_variation,measure,
                 retail_price_paise,cost_paise,created_at,updated_at)
             VALUES (?1,?2,'Default','[]',1,?3,10000,5000,0,0)",
            params![group, sku, (basis != "per_unit").then_some(1.0)],
        )
        .unwrap();
        c.last_insert_rowid()
    })
}

pub fn inward_line(db: &Db, item_id: i64, qty: f64, code: &str) -> InwardLine {
    InwardLine {
        item_id,
        qty,
        entered_unit_id: db.with_raw(|c| unit_id(c, code)),
        dimensions: None,
    }
}

pub fn receipt(vendor_id: Option<i64>, location_id: i64, lines: Vec<InwardLine>) -> NewPurchase {
    NewPurchase {
        vendor_id,
        location_id,
        receipt_kind: if vendor_id.is_some() {
            ReceiptKind::Purchase
        } else {
            ReceiptKind::Opening
        },
        date: Some(TEST_DAY.into()),
        notes: None,
        bill_number: None,
        vendor_preference: None,
        lines,
    }
}

pub fn stock_in(db: &Db, item_id: i64, location_id: i64, qty: f64) {
    let entered_unit_id = db.with_raw(|c| {
        c.query_row(
            "SELECT g.sell_unit_id FROM items i JOIN item_groups g ON g.id=i.group_id WHERE i.id=?1",
            [item_id],
            |r| r.get(0),
        )
        .expect("fixture sell unit")
    });
    purchases::create_inward(
        db,
        OWNER_ID,
        receipt(
            None,
            location_id,
            vec![InwardLine {
                item_id,
                qty,
                entered_unit_id,
                dimensions: None,
            }],
        ),
    )
    .expect("seed opening stock");
}

fn seed_initial_stock(db: &Db) {
    stock_in(db, ITEM_RED_ID, LOCATION_ID, PRELOADED_STOCK);
    stock_in(db, ITEM_BLUE_ID, LOCATION_ID, PRELOADED_STOCK);
}

pub fn costing(purchase: &Purchase, rates: &[Option<(i64, &str)>]) -> CompleteInward {
    assert_eq!(purchase.items.len(), rates.len());
    let lines: Vec<_> = purchase.items.iter().zip(rates).map(|(line, rate)| {
        json!({
            "line_id": line.id,
            "entered_qty": line.entered_qty,
            "cost": rate.map(|(rate_milli, rate_basis)| json!({ "rate_milli": rate_milli, "rate_basis": rate_basis })),
        })
    }).collect();
    serde_json::from_value(json!({ "purchase_id": purchase.id, "lines": lines })).unwrap()
}

pub fn complete_receipt(db: &Db, id: i64, rates: &[Option<(i64, &str)>]) -> AppResult<Purchase> {
    let received = purchases::get(db, id).unwrap().unwrap();
    purchases::complete_inward(db, OWNER_ID, costing(&received, rates))
}

pub fn seed_paid_receipt(db: &Db, qty: f64, price_paise: i64, date: &str) -> Purchase {
    let received = purchases::create_inward(
        db,
        OWNER_ID,
        NewPurchase {
            date: Some(date.into()),
            ..receipt(
                Some(VENDOR_ID),
                LOCATION_ID,
                vec![inward_line(db, ITEM_RED_ID, qty, "pc")],
            )
        },
    )
    .unwrap();
    complete_receipt(db, received.id, &[Some((price_paise * 1000, "per_piece"))]).unwrap()
}

// ---- Domain builders ------------------------------------------------------

/// Build a `CartLine` for an item. `qty` is base units; the production
/// conversion table (box→base, etc.) is the front-end's job.
pub fn item_line(item_id: i64, qty: f64, price_paise: i64) -> CartLine {
    CartLine {
        kind: "item".into(),
        item_id: Some(item_id),
        formula_id: None,
        display_name: None,
        qty,
        price: price_paise,
        rate_milli_paise: Some(price_paise.saturating_mul(1000)),
        rate_basis: Some("per_piece".into()),
        explicit_rate: true,
        unit_type: "pc".into(),
        line_discount: 0,
        shade_note: None,
        ..Default::default()
    }
}

/// Build a single-mode payment split.
pub fn pay(mode: &str, amount_paise: i64) -> PaymentSplit {
    PaymentSplit {
        mode: mode.into(),
        amount: amount_paise,
    }
}

/// Build a final-bill `NewSale` for the canonical walk-in case. Caller
/// controls `date`, `paid_amount`, and `payment_modes` so the same builder
/// powers both happy-path and validation tests.
pub fn final_sale(
    customer_id: Option<i64>,
    date: &str,
    paid_amount: i64,
    payment_modes: Vec<PaymentSplit>,
    lines: Vec<CartLine>,
) -> NewSale {
    NewSale {
        customer_id,
        kind: "final".into(),
        date: Some(date.into()),
        bill_discount: 0,
        paid_amount,
        payment_modes,
        validity_days: None,
        acknowledge_flag: false,
        lines,
    }
}

/// Seed one sealed line without stock movements for ledger-only and fallback tests.
pub fn seed_sale_without_movements(c: &Connection, no: &str, sale: NewSale, at: i64) -> i64 {
    let [line] = sale.lines.as_slice() else {
        panic!("fixture needs one line");
    };
    assert_eq!((line.line_discount, sale.bill_discount), (0, 0));
    let total = (line.qty * line.price as f64).round() as i64;
    let id = c.query_row(
        "INSERT INTO sales(no,status,customer_id,date,subtotal,total,paid_amount,user_id,created_at,updated_at)
         VALUES (?1,'quotation',?2,?3,?4,?4,?5,?6,?7,?7) RETURNING id",
        params![no, sale.customer_id, sale.date, total, sale.paid_amount, OWNER_ID, at],
        |r| r.get(0),
    )
    .unwrap();
    let unit = unit_id(c, &line.unit_type);
    c.execute(
        "INSERT INTO sale_items(sale_id,item_id,entered_qty,entered_unit_id,entered_unit_code,
           entered_unit_label,basis_unit_id,basis_unit_code,basis_unit_label,basis_qty,piece_qty,
           rate_milli_paise,rate_basis,rate_source,gross_paise,net_paise)
         SELECT ?1,?2,?3,id,code,label,id,code,label,?3,?3,?4,'per_piece','counter_edit',?5,?5
         FROM units WHERE id=?6",
        params![id, line.item_id, line.qty, line.price * 1000, total, unit],
    )
    .unwrap();
    c.execute("UPDATE sales SET status='final' WHERE id=?1", [id])
        .unwrap();
    id
}

/// Build a NewDayClose request.
pub fn close_day(date: &str, opening: i64, counted: i64) -> NewDayClose {
    NewDayClose {
        date: Some(date.into()),
        opening_cash: opening,
        cash_in: 0,
        cash_out: 0,
        counted_cash: counted,
        notes: None,
        backup_decision: "fresh".into(),
        backup_passphrase: None,
    }
}

/// Build a vendor payment payload.
pub fn vendor_payment(vendor_id: i64, amount: i64, mode: &str, date: &str) -> VendorPayment {
    VendorPayment {
        vendor_id,
        amount,
        mode: mode.into(),
        date: date.into(),
        notes: None,
        reference: None,
    }
}

// ---- Convenience accessors ------------------------------------------------

/// Read the current stock balance for `(item_id, location_id)`. Returns
/// 0.0 if the row does not exist.
pub fn stock_qty(db: &Db, item_id: i64, location_id: i64) -> f64 {
    db.with_raw(|c| {
        c.query_row(
            "SELECT COALESCE(SUM(qty), 0) FROM stock_balances WHERE item_id = ?1 AND location_id = ?2",
            rusqlite::params![item_id, location_id],
            |r| r.get(0),
        )
        .unwrap_or(0.0)
    })
}

/// Read the latest day_close row for a `(day, location_id)`. Returns
/// `None` if no close exists yet.
pub fn day_close_for(
    db: &Db,
    day: &str,
    location_id: i64,
) -> Option<paintkiduakan_lib::commands::day_close::DayClose> {
    use paintkiduakan_lib::commands::day_close::DayClose;
    db.with_raw(|c| {
        c.query_row(
            "SELECT id, day, location_id, user_id, opening_cash_paise, cash_sales_paise, \
                    card_sales_paise, upi_sales_paise, expenses_paise, closing_cash_paise, \
                    actual_cash_paise, variance_paise, note, created_at, updated_at, \
                    cash_in_paise, cash_out_paise \
             FROM day_close WHERE day = ?1 AND location_id = ?2 \
             ORDER BY user_id IS NULL DESC, id DESC LIMIT 1",
            rusqlite::params![day, location_id],
            |r| {
                Ok(DayClose {
                    id: r.get(0)?,
                    day: r.get(1)?,
                    location_id: r.get(2)?,
                    user_id: r.get::<_, Option<i64>>(3)?,
                    opening_cash_paise: r.get(4)?,
                    cash_sales_paise: r.get(5)?,
                    card_sales_paise: r.get(6)?,
                    upi_sales_paise: r.get(7)?,
                    expenses_paise: r.get(8)?,
                    closing_cash_paise: r.get(9)?,
                    actual_cash_paise: r.get(10)?,
                    variance_paise: r.get(11)?,
                    note: r.get(12)?,
                    created_at: r.get::<_, i64>(13)?,
                    updated_at: r.get::<_, i64>(14)?,
                    cash_in_paise: r.get(15)?,
                    cash_out_paise: r.get(16)?,
                })
            },
        )
        .ok()
    })
}

/// Read a sale row by id and project to the fields tests assert on.
pub fn sale_total(db: &Db, sale_id: i64) -> i64 {
    db.with_raw(|c| {
        c.query_row(
            "SELECT total FROM sales WHERE id = ?1",
            rusqlite::params![sale_id],
            |r| r.get(0),
        )
        .unwrap_or(0)
    })
}

pub fn sale_status(db: &Db, sale_id: i64) -> String {
    db.with_raw(|c| {
        c.query_row(
            "SELECT status FROM sales WHERE id = ?1",
            rusqlite::params![sale_id],
            |r| r.get(0),
        )
        .unwrap_or_default()
    })
}

pub fn sale_no(db: &Db, sale_id: i64) -> String {
    db.with_raw(|c| {
        c.query_row(
            "SELECT no FROM sales WHERE id = ?1",
            rusqlite::params![sale_id],
            |r| r.get(0),
        )
        .unwrap_or_default()
    })
}

/// Read the per-mode payment totals for a sale from `sale_payments` (the
/// source of truth for `cash_sales_for` and the day-close summary).
pub fn sale_payment_totals(db: &Db, sale_id: i64) -> Vec<(String, i64)> {
    db.with_raw(|c| {
        let mut stmt = c
            .prepare(
                "SELECT mode, amount_paise FROM sale_payments \
                 WHERE sale_id = ?1 ORDER BY id",
            )
            .expect("prepare sale_payments");
        let rows = stmt
            .query_map(rusqlite::params![sale_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .expect("query sale_payments");
        rows.filter_map(Result::ok).collect()
    })
}

pub fn purchase_total_in_db(db: &Db, purchase_id: i64) -> i64 {
    db.with_raw(|c| {
        c.query_row(
            "SELECT total_paise FROM purchases WHERE id = ?1",
            rusqlite::params![purchase_id],
            |r| r.get(0),
        )
        .unwrap_or(0)
    })
}

pub fn vendor_outstanding_in_db(db: &Db, vendor_id: i64) -> i64 {
    paintkiduakan_lib::commands::vendor_ledger::vendor_outstanding_impl(db, vendor_id)
        .map(|o| o.outstanding)
        .unwrap_or(0)
}

pub fn customer_outstanding_in_db(db: &Db, customer_id: i64) -> i64 {
    paintkiduakan_lib::commands::customer_ledger::customer_outstanding_impl(db, customer_id)
        .map(|o| o.outstanding)
        .unwrap_or(0)
}

// Re-export the AppError matcher to keep the call sites readable.
pub fn assert_app_error<T: std::fmt::Debug>(
    result: AppResult<T>,
    matcher: impl Fn(&AppError) -> bool,
) {
    match result {
        Ok(value) => panic!(
            "expected AppError, got Ok({value:?}) — test asserted on a happy path but the code returned success"
        ),
        Err(e) => assert!(
            matcher(&e),
            "AppError did not match expected predicate: {e:?} (code = {}, user_message = {})",
            e.code(),
            e.user_message()
        ),
    }
}

pub fn assert_app_error_msg<T: std::fmt::Debug>(result: AppResult<T>, expected_msg_substr: &str) {
    assert_app_error(result, |e| {
        e.to_string().contains(expected_msg_substr)
            || e.user_message().contains(expected_msg_substr)
    })
}

// ---- Vendor payments ------------------------------------------------------

/// Record a vendor payment, returning the new outstanding.
pub fn record_vendor_payment_impl(db: &Db, user: &User, payload: VendorPayment) -> AppResult<i64> {
    paintkiduakan_lib::commands::vendor_ledger::record_vendor_payment_impl(db, user, payload)
        .map(|o| o.outstanding)
}
