//! Migration round-trip: an old-schema database with real rows in it survives
//! `Db::open()`'s inline migration chain intact.
//!
//! The gap this closes: unit tests build their schema with `Db::open_in_memory`,
//! so a migration that silently drops or corrupts data on an *existing* shop
//! database has nothing standing in its way. Here we hand-build a database at a
//! pre-migration schema state, seed it, run the real chain, and check both the
//! data and the resulting shape.
//!
//! Coverage is partial and deliberately so. The aging below reaches back to
//! M-INLINE-024, which is the oldest migration that moves *money* (it renames
//! `vendors.credit_limit_paise` to `opening_balance_paise`). It does NOT cover
//! the table-rebuild migrations — M-INLINE-004 (sale_items), 015 (sales), 017
//! (drop legacy unit_id), 022 (day_close re-model) — each of which does
//! `CREATE TABLE x_new; INSERT INTO x_new SELECT ...; DROP TABLE x` and would
//! lose a column's data on a customer's machine if the SELECT list ever went
//! stale. Reproducing those shapes by hand is guesswork; the real fix is a
//! byte-frozen `.db` captured from the oldest schema still in the field,
//! checked into `src-tauri/tests/fixtures/` and opened the same way this test
//! opens its hand-built one.

use paintkiduakan_lib::db::Db;
use rusqlite::Connection;

const SCHEMA_FINAL: &str = include_str!("../../src/db/schema_final.sql");
const DEK: [u8; 32] = [0x37u8; 32];

/// Open the fixture file with the same cipher settings `Db::open` uses.
fn keyed(path: &std::path::Path) -> Connection {
    let c = Connection::open(path).expect("open fixture");
    c.execute_batch(&format!(
        "PRAGMA key = \"x'{}'\";\
         PRAGMA cipher_compatibility = 4;\
         PRAGMA cipher_page_size = 4096;",
        hex::encode(DEK)
    ))
    .expect("cipher pragmas");
    c
}

/// Build a database at an old schema state and seed it with real rows.
///
/// "Old" = before M-INLINE-024 (vendor balance column rename), M-INLINE-039
/// (TEXT timestamps) and M-INLINE-040 (scheduled backup knobs). The
/// `_schema_final_applied` marker is present, which is what
/// makes `Db::open` take the migrate path instead of the wipe-and-rebootstrap
/// path — exactly the situation of an already-installed shop.
fn build_old_schema_db(path: &std::path::Path) {
    let c = keyed(path);
    c.execute_batch(SCHEMA_FINAL).expect("schema_final");
    c.execute_batch("CREATE TABLE IF NOT EXISTS _schema_final_applied (dummy INTEGER)")
        .expect("marker");

    // -- Age the schema backwards -----------------------------------------
    // M-INLINE-040: settings had no backup knobs.
    c.execute_batch(
        "ALTER TABLE settings DROP COLUMN backup_interval_hours;\
         ALTER TABLE settings DROP COLUMN backup_retention_count;",
    )
    .expect("un-apply M-INLINE-040");
    // M-INLINE-039: sale_units timestamps were TEXT `datetime('now')` strings.
    c.execute_batch(
        "DROP TABLE sale_units;\
         CREATE TABLE sale_units (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           code TEXT NOT NULL UNIQUE,
           label TEXT NOT NULL,
           quantity_precision INTEGER NOT NULL DEFAULT 0,
           is_active INTEGER NOT NULL DEFAULT 1,
           created_at TEXT NOT NULL DEFAULT (datetime('now')),
           updated_at TEXT NOT NULL DEFAULT (datetime('now'))
         );",
    )
    .expect("un-apply M-INLINE-039");
    // M-INLINE-024: the vendor opening balance lived in `credit_limit_paise`.
    // SQLite rewrites the CHECK and the partial index along with the rename.
    c.execute_batch(
        "ALTER TABLE vendors RENAME COLUMN opening_balance_paise TO credit_limit_paise;",
    )
    .expect("un-apply M-INLINE-024");

    // -- Seed real rows ----------------------------------------------------
    c.execute_batch(
        "INSERT INTO users (id, name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at)
           VALUES (1,'Owner','owner',X'00',X'00',6,0,0);
         INSERT INTO locations (id, name, is_default, is_active, created_at, updated_at)
           VALUES (1,'Shop',1,1,0,0);
         INSERT INTO settings (id, shop_name, created_at, updated_at)
           VALUES (1,'Paint Ki Dukaan',0,0);
         INSERT INTO customers (id, name, phone, created_at, updated_at)
           VALUES (1,'Ramesh','9876543210',1700000000000,1700000000000);
         INSERT INTO vendors (id, name, phone, credit_limit_paise, is_active,
                              created_at, updated_at)
           VALUES (1,'Acme Paints','9876501234',5000000,1,0,0);
         INSERT INTO items (id, sku_code, barcode, name, unit_code, unit_label,
                            retail_price_paise, cost_paise, created_at, updated_at)
           VALUES (1,'SKU-1','111','Red Emulsion','pc','Piece',25000,15000,0,0);
         INSERT INTO sales (id, no, customer_id, date, status, subtotal, total,
                            paid_amount, payment_modes_json, user_id, created_at, updated_at)
           VALUES (1,'S-1',1,'2026-07-01','final',50000,50000,50000,
                   '[{\"mode\":\"cash\",\"amount_paise\":30000}]',1,1700000000000,1700000000000);
         INSERT INTO sale_items (id, sale_id, item_id, qty, price, created_at)
           VALUES (1,1,1,2.0,25000,1700000000000);
         INSERT INTO sale_payments (sale_id, mode, amount_paise, created_at) VALUES
           (1,'cash',30000,1700000000000),
           (1,'upi', 20000,1700000000000);
         INSERT INTO sale_units (code, label, quantity_precision, created_at, updated_at)
           VALUES ('pcs','Pcs',0,'2026-07-01 10:00:00','2026-07-01 10:00:00');",
    )
    .expect("seed");
}

fn col_exists(c: &Connection, table: &str, col: &str) -> bool {
    c.query_row(
        "SELECT COUNT(*) > 0 FROM pragma_table_info(?1) WHERE name = ?2",
        [table, col],
        |r| r.get(0),
    )
    .expect("pragma_table_info")
}

#[test]
fn old_schema_database_migrates_forward_without_losing_data() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("shop.db");
    build_old_schema_db(&path);

    // Run the real migration chain.
    let db = Db::open(&path, &DEK).expect("Db::open migrates the old database");

    db.with_raw(|c| {
        // -- Data survived intact -------------------------------------------
        let (name, phone): (String, String) = c
            .query_row("SELECT name, phone FROM customers WHERE id = 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .expect("customer survived");
        assert_eq!((name.as_str(), phone.as_str()), ("Ramesh", "9876543210"));

        // ₹50,000 of vendor opening balance crossed the column rename intact.
        let opening: i64 = c
            .query_row(
                "SELECT opening_balance_paise FROM vendors WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .expect("vendor balance survived M-INLINE-024");
        assert_eq!(opening, 5_000_000);

        let (sku, price): (String, i64) = c
            .query_row(
                "SELECT sku_code, retail_price_paise FROM items WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("item survived");
        assert_eq!((sku.as_str(), price), ("SKU-1", 25000));

        let (no, total, paid): (String, i64, i64) = c
            .query_row(
                "SELECT no, total, paid_amount FROM sales WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .expect("sale survived");
        assert_eq!((no.as_str(), total, paid), ("S-1", 50000, 50000));

        let (qty, line_price): (f64, i64) = c
            .query_row(
                "SELECT qty, price FROM sale_items WHERE sale_id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("sale line survived");
        assert_eq!((qty, line_price), (2.0, 25000));

        let (n_payments, sum): (i64, i64) = c
            .query_row(
                "SELECT COUNT(*), SUM(amount_paise) FROM sale_payments WHERE sale_id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("payments survived");
        assert_eq!((n_payments, sum), (2, 50000));

        let shop: String = c
            .query_row("SELECT shop_name FROM settings WHERE id = 1", [], |r| {
                r.get(0)
            })
            .expect("settings survived");
        assert_eq!(shop, "Paint Ki Dukaan");

        // -- Post-migration shape -------------------------------------------
        // M-INLINE-021 columns that `trigger_day_close` writes.
        assert!(col_exists(c, "day_close", "cash_in_paise"));
        assert!(col_exists(c, "day_close", "cash_out_paise"));

        // M-INLINE-040 re-added the backup knobs with their defaults.
        let (hours, keep): (i64, i64) = c
            .query_row(
                "SELECT backup_interval_hours, backup_retention_count FROM settings WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("backup knobs restored");
        assert_eq!((hours, keep), (6, 7));

        // M-INLINE-039 converted the TEXT timestamps, preserving the instant.
        let declared: String = c
            .query_row(
                "SELECT type FROM pragma_table_info('sale_units') WHERE name = 'created_at'",
                [],
                |r| r.get(0),
            )
            .expect("sale_units.created_at exists");
        assert_eq!(declared, "INTEGER");

        let (got, want): (i64, i64) = c
            .query_row(
                "SELECT (SELECT created_at FROM sale_units WHERE code = 'pcs'),
                        CAST(strftime('%s','2026-07-01 10:00:00') AS INTEGER) * 1000",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("converted timestamp reads as i64");
        assert_eq!(got, want);
    });

    // A fresh in-memory DB must end up with the same migrated shape.
    let mem = Db::open_in_memory().expect("in-memory db");
    mem.with_raw(|c| {
        assert!(col_exists(c, "day_close", "cash_in_paise"));
        assert!(col_exists(c, "day_close", "cash_out_paise"));
    });
}
