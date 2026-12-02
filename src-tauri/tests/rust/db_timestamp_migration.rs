//! M-INLINE-039 round-trip: legacy `TEXT` timestamp columns become `INTEGER`
//! epoch-ms.
//!
//! Commit b130465 flipped 12 timestamp columns to INTEGER in
//! `schema_final.sql` and switched the Rust readers to `r.get::<_, i64>(..)`,
//! but the conversion migration was never wired into the module tree — so any
//! database created before that commit still holds TEXT there and every read
//! fails with `InvalidColumnType`. `Db::migrate_text_timestamps_to_ms` is that
//! conversion; these tests drive it against hand-built old-schema databases.
//!
//! `sale_units` / `purchase_units` are used as the subjects because they are
//! the only affected tables with no foreign keys, so the fixture stays small.

use paintkiduakan_lib::db::Db;
use rusqlite::Connection;

/// `sale_units` / `purchase_units` exactly as M-INLINE-009 created them:
/// `TEXT NOT NULL DEFAULT (datetime('now'))`.
fn old_schema_db() -> Connection {
    let c = Connection::open_in_memory().expect("in-memory db");
    c.execute_batch(
        "CREATE TABLE sale_units (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           code TEXT NOT NULL UNIQUE,
           label TEXT NOT NULL,
           quantity_precision INTEGER NOT NULL DEFAULT 0,
           is_active INTEGER NOT NULL DEFAULT 1,
           created_at TEXT NOT NULL DEFAULT (datetime('now')),
           updated_at TEXT NOT NULL DEFAULT (datetime('now'))
         );
         CREATE INDEX idx_sale_units_created ON sale_units(created_at DESC);
         INSERT INTO sale_units (code, label, quantity_precision, created_at, updated_at) VALUES
           ('pcs', 'Pcs', 0, '2026-07-01 10:00:00', '2026-07-01 10:00:00'),
           ('mtr', 'Metre', 3, '2026-07-02 11:30:00', '2026-07-02 11:30:00'),
           ('kg',  'Kg',  3, 'not-a-timestamp',     'not-a-timestamp');

         CREATE TABLE purchase_units (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           label TEXT NOT NULL UNIQUE,
           is_active INTEGER NOT NULL DEFAULT 1,
           created_at TEXT NOT NULL DEFAULT (datetime('now')),
           updated_at TEXT NOT NULL DEFAULT (datetime('now'))
         );
         INSERT INTO purchase_units (label, created_at, updated_at)
           VALUES ('Carton', '2026-07-01 10:00:00', '2026-07-01 10:00:00');",
    )
    .expect("old schema");
    c
}

fn declared_type(c: &Connection, table: &str, col: &str) -> String {
    c.query_row(
        &format!("SELECT type FROM pragma_table_info('{table}') WHERE name = '{col}'"),
        [],
        |r| r.get(0),
    )
    .expect("column exists")
}

fn ms(c: &Connection, table: &str, key: &str, col: &str) -> i64 {
    let keycol = if table == "sale_units" {
        "code"
    } else {
        "label"
    };
    c.query_row(
        &format!("SELECT {col} FROM {table} WHERE {keycol} = ?1"),
        [key],
        |r| r.get::<_, i64>(0),
    )
    .expect("timestamp reads as i64")
}

#[test]
fn text_timestamps_become_integer_epoch_ms() {
    let c = old_schema_db();
    assert_eq!(declared_type(&c, "sale_units", "created_at"), "TEXT");

    Db::migrate_text_timestamps_to_ms(&c).expect("migration runs");

    // Declared type flipped — this is what makes `r.get::<_, i64>(..)` work.
    for (t, col) in [
        ("sale_units", "created_at"),
        ("sale_units", "updated_at"),
        ("purchase_units", "created_at"),
        ("purchase_units", "updated_at"),
    ] {
        assert_eq!(declared_type(&c, t, col), "INTEGER", "{t}.{col}");
    }

    // '2026-07-01 10:00:00' UTC == 1_782_900_000_000 ms.
    let pcs = ms(&c, "sale_units", "pcs", "created_at");
    assert_eq!(pcs, 1_782_900_000_000, "pcs created_at");
    // Ordering is preserved and the values are plausible epoch-ms.
    let mtr = ms(&c, "sale_units", "mtr", "created_at");
    assert!(mtr > pcs, "mtr {mtr} should be after pcs {pcs}");
    assert_eq!(mtr - pcs, 91_800_000, "1 day 1h30m apart");

    // Unparseable text has nowhere sane to go and the column is NOT NULL,
    // so it collapses to 0 (epoch) rather than blocking the migration.
    assert_eq!(ms(&c, "sale_units", "kg", "created_at"), 0);

    // Rows and non-timestamp columns survive the rebuild untouched.
    let (n, label): (i64, String) = c
        .query_row(
            "SELECT (SELECT COUNT(*) FROM sale_units), (SELECT label FROM sale_units WHERE code='mtr')",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(n, 3);
    assert_eq!(label, "Metre");

    // The index the DROP TABLE took with it is back.
    let idx: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master \
             WHERE type='index' AND name='idx_sale_units_created'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(idx, 1, "idx_sale_units_created must be recreated");
}

#[test]
fn rerunning_the_migration_is_a_no_op() {
    let c = old_schema_db();
    Db::migrate_text_timestamps_to_ms(&c).expect("first run");

    let schema_before: String = c
        .query_row(
            "SELECT group_concat(sql, ';') FROM sqlite_master ORDER BY name",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let pcs_before = ms(&c, "sale_units", "pcs", "created_at");

    Db::migrate_text_timestamps_to_ms(&c).expect("second run");
    Db::migrate_text_timestamps_to_ms(&c).expect("third run");

    let schema_after: String = c
        .query_row(
            "SELECT group_concat(sql, ';') FROM sqlite_master ORDER BY name",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(schema_before, schema_after, "schema must be untouched");
    assert_eq!(pcs_before, ms(&c, "sale_units", "pcs", "created_at"));
    // No scratch table left behind.
    let leftovers: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name LIKE '%\\_m039' ESCAPE '\\'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(leftovers, 0);
}

#[test]
fn half_migrated_database_converges() {
    // One column already INTEGER (a partially applied earlier attempt), the
    // other still TEXT. Both must end up INTEGER with their values intact.
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE sale_units (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           code TEXT NOT NULL UNIQUE,
           label TEXT NOT NULL,
           quantity_precision INTEGER NOT NULL DEFAULT 0,
           is_active INTEGER NOT NULL DEFAULT 1,
           created_at TEXT NOT NULL,
           updated_at INTEGER NOT NULL
         );
         INSERT INTO sale_units (code, label, created_at, updated_at)
           VALUES ('pcs', 'Pcs', '2026-07-01 10:00:00', 1782900000000);",
    )
    .unwrap();

    Db::migrate_text_timestamps_to_ms(&c).expect("migration runs");

    assert_eq!(declared_type(&c, "sale_units", "created_at"), "INTEGER");
    assert_eq!(declared_type(&c, "sale_units", "updated_at"), "INTEGER");
    assert_eq!(ms(&c, "sale_units", "pcs", "created_at"), 1_782_900_000_000);
    // The already-numeric column is carried across unchanged, not re-parsed.
    assert_eq!(ms(&c, "sale_units", "pcs", "updated_at"), 1_782_900_000_000);
}

/// A fresh production database is already INTEGER everywhere, so the migration
/// must not touch it — this is the path that runs on every single app launch.
#[test]
fn fresh_schema_final_database_is_untouched() {
    let db = Db::open_in_memory().expect("fresh db");
    db.with_raw(|c| {
        let before: String = c
            .query_row(
                "SELECT group_concat(sql, ';') FROM sqlite_master ORDER BY name",
                [],
                |r| r.get(0),
            )
            .unwrap();
        Db::migrate_text_timestamps_to_ms(c).expect("no-op on fresh schema");
        let after: String = c
            .query_row(
                "SELECT group_concat(sql, ';') FROM sqlite_master ORDER BY name",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(before, after);
    });
}
