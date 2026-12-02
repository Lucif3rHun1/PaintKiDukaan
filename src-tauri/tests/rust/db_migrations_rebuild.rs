//! Migration steps that used to brick `Db::open` on a real shop database, plus
//! the drops that have to stay survivable on one.
//!
//! `db_migration_roundtrip.rs` ages its fixture backwards on M-INLINE-039/040
//! only, so none of these states is reachable there.

use paintkiduakan_lib::db::Db;
use rusqlite::Connection;

const SCHEMA_FINAL: &str = include_str!("../../src/db/schema_final.sql");
const DEK: [u8; 32] = [0x51u8; 32];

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

/// A marker DB at the current schema, with the owner + shop rows every FK needs.
fn seeded(path: &std::path::Path) -> Connection {
    let c = keyed(path);
    c.execute_batch(SCHEMA_FINAL).expect("schema_final");
    c.execute_batch("CREATE TABLE IF NOT EXISTS _schema_final_applied (dummy INTEGER)")
        .expect("marker");
    c.execute_batch(
        "INSERT INTO users (id, name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at)
           VALUES (1,'Owner','owner',X'00',X'00',6,0,0);
         INSERT INTO locations (id, name, is_default, is_active, created_at, updated_at)
           VALUES (1,'Shop',1,1,0,0);",
    )
    .expect("seed");
    c
}

/// M-INLINE-027 rebuilt `day_close` positionally, into a DDL written from a
/// `schema_final.sql` that predated M-INLINE-021's two cash columns. Any shop
/// installed in the window where `day_close` already had them but the partial
/// unique indexes did not yet exist hit "table day_close_new has 17 columns but
/// 19 values were supplied" — out of `Db::open`, on every launch, forever.
#[test]
fn day_close_rebuild_keeps_the_cash_columns() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("shop.db");

    {
        let c = seeded(&path);
        // Age back into the window: cash columns present, indexes not.
        c.execute_batch(
            "DROP INDEX day_close_shop_uniq;\
             DROP INDEX day_close_user_uniq;",
        )
        .expect("un-apply M-INLINE-027");
        c.execute_batch(
            "INSERT INTO day_close (day, location_id, user_id, opening_cash_paise,
                                    cash_sales_paise, closing_cash_paise,
                                    created_at, updated_at,
                                    cash_in_paise, cash_out_paise)
               VALUES ('2026-07-10', 1, NULL, 50000, 120000, 167000, 1, 1, 9900, 4400);",
        )
        .expect("seed day_close");
    }

    let db = Db::open(&path, &DEK).expect("Db::open must survive the day_close rebuild");

    db.with_raw(|c| {
        let (cash_in, cash_out, closing): (i64, i64, i64) = c
            .query_row(
                "SELECT cash_in_paise, cash_out_paise, closing_cash_paise \
                 FROM day_close WHERE day = '2026-07-10'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .expect("day_close row survived");
        assert_eq!((cash_in, cash_out, closing), (9900, 4400, 167000));

        let indexes: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' \
                 AND name IN ('day_close_shop_uniq','day_close_user_uniq')",
                [],
                |r| r.get(0),
            )
            .expect("index count");
        assert_eq!(indexes, 2, "both partial unique indexes must exist");
    });
}

/// M-INLINE-047 dropped the `cash_sales_paise >= 0` / `closing_cash_paise >= 0`
/// CHECKs: a day whose cash refunds exceed its cash sales closes with a
/// negative net (B6), and the old CHECK aborted that close. The aged fixture
/// carries the pre-fix DDL plus one live row; after `Db::open` the row
/// survives and a negative-net close inserts.
#[test]
fn day_close_negative_net_survives_upgrade_and_inserts() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("shop.db");

    {
        let c = seeded(&path);
        // Age back to the pre-fix DDL: same 21 columns, both CHECKs re-added.
        c.execute_batch(
            "CREATE TABLE day_close_old (
               id                  INTEGER PRIMARY KEY AUTOINCREMENT,
               day                 TEXT    NOT NULL,
               location_id         INTEGER NOT NULL REFERENCES locations(id) ON DELETE NO ACTION,
               user_id             INTEGER REFERENCES users(id) ON DELETE NO ACTION,
               opening_cash_paise  INTEGER NOT NULL DEFAULT 0 CHECK(opening_cash_paise >= 0),
               cash_sales_paise    INTEGER NOT NULL DEFAULT 0 CHECK(cash_sales_paise >= 0),
               card_sales_paise    INTEGER NOT NULL DEFAULT 0 CHECK(card_sales_paise >= 0),
               upi_sales_paise     INTEGER NOT NULL DEFAULT 0 CHECK(upi_sales_paise >= 0),
               expenses_paise      INTEGER NOT NULL DEFAULT 0 CHECK(expenses_paise >= 0),
               closing_cash_paise  INTEGER NOT NULL DEFAULT 0 CHECK(closing_cash_paise >= 0),
               actual_cash_paise   INTEGER,
               variance_paise      INTEGER,
               note                TEXT,
               created_at          INTEGER NOT NULL,
               updated_at          INTEGER NOT NULL,
               created_by          INTEGER REFERENCES users(id) ON DELETE NO ACTION,
               updated_by          INTEGER REFERENCES users(id) ON DELETE NO ACTION,
               cash_in_paise       INTEGER NOT NULL DEFAULT 0,
               cash_out_paise      INTEGER NOT NULL DEFAULT 0,
               reopened_at         INTEGER,
               reopened_by         INTEGER REFERENCES users(id) ON DELETE NO ACTION
             );
             INSERT INTO day_close_old
                 (id, day, location_id, user_id, opening_cash_paise,
                  cash_sales_paise, card_sales_paise, upi_sales_paise,
                  expenses_paise, closing_cash_paise, actual_cash_paise,
                  variance_paise, note, created_at, updated_at,
                  created_by, updated_by, cash_in_paise, cash_out_paise,
                  reopened_at, reopened_by)
                 SELECT id, day, location_id, user_id, opening_cash_paise,
                        cash_sales_paise, card_sales_paise, upi_sales_paise,
                        expenses_paise, closing_cash_paise, actual_cash_paise,
                        variance_paise, note, created_at, updated_at,
                        created_by, updated_by, cash_in_paise, cash_out_paise,
                        reopened_at, reopened_by
                 FROM day_close;
             DROP TABLE day_close;
             ALTER TABLE day_close_old RENAME TO day_close;
             CREATE INDEX idx_day_close_location_day ON day_close(location_id, day DESC);
             CREATE INDEX idx_day_close_user_id ON day_close(user_id);
             CREATE UNIQUE INDEX day_close_shop_uniq ON day_close(day, location_id) WHERE user_id IS NULL AND reopened_at IS NULL;
             CREATE UNIQUE INDEX day_close_user_uniq ON day_close(day, location_id, user_id) WHERE user_id IS NOT NULL AND reopened_at IS NULL;
             CREATE INDEX idx_day_close_day ON day_close(day DESC);",
        )
        .expect("un-apply M-INLINE-047");
        c.execute_batch(
            "INSERT INTO day_close (day, location_id, user_id, opening_cash_paise,
                                    cash_sales_paise, closing_cash_paise,
                                    created_at, updated_at,
                                    cash_in_paise, cash_out_paise)
               VALUES ('2026-07-10', 1, NULL, 100000, 50000, 150000, 1, 1, 0, 0);",
        )
        .expect("seed day_close");
    }

    let db = Db::open(&path, &DEK).expect("Db::open must apply M-INLINE-047");

    db.with_raw(|c| {
        let ddl: String = c
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='table' AND name='day_close'",
                [],
                |r| r.get(0),
            )
            .expect("day_close ddl");
        assert!(
            !ddl.contains("CHECK(cash_sales_paise >= 0)"),
            "M-INLINE-047 must drop the old net-cash CHECK"
        );
        let closing: i64 = c
            .query_row(
                "SELECT closing_cash_paise FROM day_close WHERE day = '2026-07-10'",
                [],
                |r| r.get(0),
            )
            .expect("day_close row survived");
        assert_eq!(closing, 150000);
        // A refund-only day: negative net cash must now insert.
        c.execute(
            "INSERT INTO day_close (day, location_id, user_id, opening_cash_paise,
                                    cash_sales_paise, closing_cash_paise,
                                    created_at, updated_at,
                                    cash_in_paise, cash_out_paise)
             VALUES ('2026-07-11', 1, NULL, 100000, -30000, 70000, 2, 2, 0, 0)",
            [],
        )
        .expect("negative net-cash close must insert after upgrade");
    });
}

/// `alert_roles` / `alert_reads` held `ON DELETE NO ACTION`, so the retention
/// GC's `DELETE FROM alerts` raised FOREIGN KEY constraint failed and rolled
/// back the whole alert refresh it runs inside.
#[test]
fn resolved_alerts_can_be_garbage_collected() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("shop.db");

    {
        let c = seeded(&path);
        // Age back to the NO ACTION satellites.
        c.execute_batch(
            "DROP TABLE alert_roles;\
             DROP TABLE alert_reads;\
             CREATE TABLE alert_roles (\
               alert_id INTEGER NOT NULL REFERENCES alerts(id) ON DELETE NO ACTION,\
               role     TEXT    NOT NULL CHECK(role IN ('owner','cashier','stocker')),\
               PRIMARY KEY (alert_id, role));\
             CREATE TABLE alert_reads (\
               alert_id INTEGER NOT NULL REFERENCES alerts(id) ON DELETE NO ACTION,\
               user_id  INTEGER NOT NULL REFERENCES users(id) ON DELETE NO ACTION,\
               read_at  INTEGER NOT NULL,\
               PRIMARY KEY (alert_id, user_id));",
        )
        .expect("un-apply M-INLINE-041");
        c.execute_batch(
            "INSERT INTO alerts (id, kind, severity, title, resolved_at, created_at)
               VALUES (1,'low_stock','warning','Low stock',100,1),
                      (2,'low_stock','warning','Still open',NULL,1);
             INSERT INTO alert_roles VALUES (1,'owner'),(1,'cashier'),(2,'owner');
             INSERT INTO alert_reads VALUES (1,1,5);",
        )
        .expect("seed alerts");
    }

    let db = Db::open(&path, &DEK).expect("Db::open");

    db.with_raw(|c| {
        // What `cleanup_resolved_alerts` runs.
        c.execute(
            "DELETE FROM alerts WHERE resolved_at IS NOT NULL AND resolved_at < ?1",
            [99999i64],
        )
        .expect("retention GC must not hit a foreign key");

        let counts: (i64, i64, i64) = c
            .query_row(
                "SELECT (SELECT COUNT(*) FROM alerts), \
                        (SELECT COUNT(*) FROM alert_roles), \
                        (SELECT COUNT(*) FROM alert_reads)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .expect("counts");
        // The open alert and its one role row stay; the resolved alert's
        // satellites cascade away with it.
        assert_eq!(counts, (1, 1, 0));
    });
}

/// The four M-INLINE-022 tables exactly as that (now deleted) migration wrote
/// them, so the fixture reproduces a real pre-M-INLINE-043 install.
const DAY_CLOSE_V2_DDL: &str = "\
    CREATE TABLE cash_movement_categories (\
        id INTEGER PRIMARY KEY AUTOINCREMENT,\
        name TEXT UNIQUE NOT NULL,\
        kind TEXT NOT NULL CHECK (kind IN ('expense','cash_in','cash_out')),\
        active INTEGER NOT NULL DEFAULT 1,\
        created_at INTEGER NOT NULL\
    );\
    CREATE TABLE day_close_v2 (\
        id INTEGER PRIMARY KEY AUTOINCREMENT,\
        business_day TEXT NOT NULL,\
        location_id INTEGER NOT NULL,\
        status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','submitted','amended','voided')),\
        opened_by INTEGER NOT NULL,\
        opened_at INTEGER NOT NULL,\
        closed_by INTEGER,\
        closed_at INTEGER,\
        opening_cash_paise INTEGER NOT NULL,\
        closing_cash_paise INTEGER NOT NULL,\
        actual_cash_paise INTEGER NOT NULL,\
        variance_paise INTEGER NOT NULL,\
        note TEXT,\
        backup_id TEXT,\
        created_at INTEGER NOT NULL,\
        updated_at INTEGER NOT NULL,\
        UNIQUE (business_day, location_id)\
    );\
    CREATE INDEX idx_day_close_v2_business_day ON day_close_v2(business_day);\
    CREATE INDEX idx_day_close_v2_location_day ON day_close_v2(location_id, business_day DESC);\
    CREATE TABLE day_close_lines (\
        id INTEGER PRIMARY KEY AUTOINCREMENT,\
        day_close_id INTEGER NOT NULL REFERENCES day_close_v2(id) ON DELETE CASCADE,\
        kind TEXT NOT NULL CHECK (kind IN ('cash_in','cash_out','expense','held_bill','return','credit','stock_ack')),\
        category_id INTEGER REFERENCES cash_movement_categories(id),\
        amount_paise INTEGER NOT NULL,\
        reference_id INTEGER,\
        reference_type TEXT,\
        note TEXT,\
        created_by INTEGER NOT NULL,\
        created_at INTEGER NOT NULL\
    );\
    CREATE INDEX idx_day_close_lines_close ON day_close_lines(day_close_id);\
    CREATE INDEX idx_day_close_lines_kind ON day_close_lines(kind);\
    CREATE TABLE day_close_audit (\
        id INTEGER PRIMARY KEY AUTOINCREMENT,\
        day_close_id INTEGER NOT NULL REFERENCES day_close_v2(id) ON DELETE CASCADE,\
        action TEXT NOT NULL CHECK (action IN ('open','submit','amend','void','reopen')),\
        actor_user_id INTEGER NOT NULL,\
        payload_json TEXT,\
        created_at INTEGER NOT NULL\
    );\
    CREATE INDEX idx_day_close_audit_close ON day_close_audit(day_close_id);";

const DEAD_TABLES: [&str; 4] = [
    "day_close_lines",
    "day_close_audit",
    "day_close_v2",
    "cash_movement_categories",
];

fn dead_table_count(c: &Connection) -> i64 {
    c.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' \
         AND name IN ('day_close_v2','day_close_lines','day_close_audit','cash_movement_categories')",
        [],
        |r| r.get(0),
    )
    .expect("count dead tables")
}

/// M-INLINE-022 created four tables for a day-close v2 cutover that was then
/// abandoned — M-INLINE-042 put the re-open audit trail on `day_close` itself.
/// Nothing ever wrote a row, so M-INLINE-043 drops them. Children go first so
/// the FKs to `day_close_v2` / `cash_movement_categories` cannot fire, and the
/// day-close data that IS live must be untouched.
#[test]
fn abandoned_day_close_v2_tables_are_dropped() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("shop.db");

    {
        let c = seeded(&path);
        c.execute_batch(DAY_CLOSE_V2_DDL)
            .expect("re-apply M-INLINE-022");
        assert_eq!(dead_table_count(&c), 4, "fixture must start with all four");
        c.execute_batch(
            "INSERT INTO day_close (day, location_id, user_id, opening_cash_paise,
                                    cash_sales_paise, closing_cash_paise, created_at, updated_at)
               VALUES ('2026-08-01', 1, NULL, 10000, 25000, 35000, 1, 1);",
        )
        .expect("seed the live day_close");
    }

    let db = Db::open(&path, &DEK).expect("Db::open must survive the v2 drop");

    db.with_raw(|c| {
        assert_eq!(dead_table_count(c), 0, "all four must be gone");
        // The live table keeps its row.
        let closing: i64 = c
            .query_row(
                "SELECT closing_cash_paise FROM day_close WHERE day = '2026-08-01'",
                [],
                |r| r.get(0),
            )
            .expect("live day_close row survived");
        assert_eq!(closing, 35000);
    });

    // Re-running the whole chain on an already-dropped DB is a no-op.
    drop(db);
    let db = Db::open(&path, &DEK).expect("Db::open is idempotent");
    db.with_raw(|c| assert_eq!(dead_table_count(c), 0));
}

/// A DB missing some of the four (any partial state — an aborted earlier run,
/// or an install that predates part of M-INLINE-022) must still open: every
/// drop is `IF EXISTS`, and the children-first order holds no matter which
/// subset survives.
#[test]
fn dropping_the_v2_tables_tolerates_a_partial_install() {
    for missing in DEAD_TABLES {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("shop.db");

        {
            let c = seeded(&path);
            c.execute_batch(DAY_CLOSE_V2_DDL)
                .expect("re-apply M-INLINE-022");
            // `PRAGMA foreign_keys` is off on this raw handle, so a parent can
            // be removed while its (empty) children still point at it.
            c.execute_batch(&format!("DROP TABLE {missing};"))
                .expect("age into the partial state");
            assert_eq!(dead_table_count(&c), 3);
        }

        let db = Db::open(&path, &DEK)
            .unwrap_or_else(|e| panic!("Db::open must survive a DB without {missing}: {e}"));
        db.with_raw(|c| assert_eq!(dead_table_count(c), 0, "missing {missing}"));
    }
}

// ---------------------------------------------------------------------------
// M-INLINE-044 — the non-negative guard on `stock_balances.qty`.
// ---------------------------------------------------------------------------

/// The item the negative-balance fixtures move around.
const NEG_ITEM: i64 = 7;

/// `stock_movements_ai` exactly as every install before M-INLINE-044 runs it:
/// the balance upsert, and nothing stopping it from going below zero.
const STOCK_TRIGGER_PRE_GUARD: &str = "\
    DROP TRIGGER IF EXISTS stock_movements_ai;\
    CREATE TRIGGER stock_movements_ai \
    AFTER INSERT ON stock_movements \
    FOR EACH ROW \
    BEGIN \
      INSERT INTO stock_balances (item_id, location_id, qty, last_movement_id, updated_at) \
      VALUES (NEW.item_id, NEW.location_id, NEW.qty, NEW.id, NEW.created_at) \
      ON CONFLICT(item_id, location_id) DO UPDATE SET \
        qty = stock_balances.qty + excluded.qty, \
        last_movement_id = excluded.last_movement_id, \
        updated_at = excluded.updated_at; \
    END;";

/// An item to hang balances off. `seeded` already provides user 1 and location 1.
fn seed_neg_item(c: &Connection) {
    c.execute_batch(
        "INSERT INTO items (id, sku_code, name, unit_code, unit_label,
                            retail_price_paise, cost_paise, created_at, updated_at)
           VALUES (7, 'NEG-1', 'Shade Red', 'pc', 'Piece', 1000, 500, 0, 0);",
    )
    .expect("seed item");
}

/// Append a `stock_movements` row the way `insert_stock_movement` does, so the
/// balance is maintained by the production trigger and not written by hand.
fn movement(c: &Connection, qty: f64, kind: &str) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO stock_movements \
            (item_id, location_id, kind_id, qty, sale_unit_id, ref_kind, ref_id, note, created_at, created_by) \
         VALUES (?1, 1, (SELECT id FROM stock_movement_kinds WHERE code = ?2), ?3, \
                 (SELECT id FROM sale_units WHERE code = 'pcs'), ?2, NULL, NULL, 0, 1)",
        rusqlite::params![NEG_ITEM, kind, qty],
    )?;
    Ok(())
}

fn balance(c: &Connection) -> f64 {
    c.query_row(
        "SELECT qty FROM stock_balances WHERE item_id = ?1 AND location_id = 1",
        [NEG_ITEM],
        |r| r.get(0),
    )
    .expect("balance row")
}

fn movement_count(c: &Connection) -> i64 {
    c.query_row(
        "SELECT COUNT(*) FROM stock_movements WHERE item_id = ?1",
        [NEG_ITEM],
        |r| r.get(0),
    )
    .expect("movement count")
}

/// Build a fixture at the pre-M-INLINE-044 trigger holding a bin the old
/// single-bin sale code drove to -8: five units in, ten out of the same bin.
fn shop_with_a_negative_bin(path: &std::path::Path) {
    let c = seeded(path);
    c.execute_batch(STOCK_TRIGGER_PRE_GUARD)
        .expect("age back to the unguarded trigger");
    seed_neg_item(&c);
    movement(&c, 5.0, "purchase").expect("inward");
    movement(&c, -13.0, "sale").expect("the old trigger permitted the oversell");
    assert_eq!(balance(&c), -8.0, "fixture must start negative");
}

/// The reason the invariant is a trigger body and not `CHECK(qty >= 0)` on the
/// table: a shop that the old sale code already drove negative must still open.
/// A table constraint is installed by rebuilding `stock_balances`, which that
/// row fails — out of `Db::open`, on every launch, forever. And the row itself
/// is evidence of the old bug, so the migration must not clamp or delete it.
#[test]
fn a_shop_with_negative_balances_still_opens_and_keeps_them() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("shop.db");
    shop_with_a_negative_bin(&path);

    let db = Db::open(&path, &DEK).expect("Db::open must survive a negative balance");
    db.with_raw(|c| {
        assert_eq!(balance(c), -8.0, "the negative row must survive untouched");
        assert_eq!(movement_count(c), 2, "no corrective movement invented");
    });

    // Re-running the chain on an already-migrated DB is a no-op.
    drop(db);
    let db = Db::open(&path, &DEK).expect("Db::open is idempotent");
    db.with_raw(|c| assert_eq!(balance(c), -8.0));
}

/// What the guard does once installed: it blocks the write that would deepen
/// the hole, and only that. Inward movements stay legal on a negative bin so
/// the owner can receive goods into it and so climb back to zero.
#[test]
fn the_guard_blocks_deeper_negatives_but_never_an_inward_repair() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("shop.db");
    shop_with_a_negative_bin(&path);

    let db = Db::open(&path, &DEK).expect("Db::open");
    db.with_raw(|c| {
        // Receiving stock into the negative bin is how the shop repairs it.
        movement(c, 3.0, "purchase").expect("an inward movement is never blocked");
        assert_eq!(balance(c), -5.0);

        // Selling one more unit out of it is not.
        let err = movement(c, -1.0, "sale").expect_err("must be refused");
        assert!(
            err.to_string().contains("recount the item"),
            "expected the guard's message, got: {err}"
        );
        assert_eq!(balance(c), -5.0, "the refused movement changed nothing");
        assert_eq!(movement_count(c), 3, "and wrote no ledger row");

        // Draining a healthy bin to exactly zero stays legal — this is the
        // common sale, and it must not trip on the boundary.
        movement(c, 5.0, "purchase").expect("inward");
        assert_eq!(balance(c), 0.0);
    });
}
