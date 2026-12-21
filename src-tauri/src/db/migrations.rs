/// Undo the entire v3 delta, not just the marker. The original v2 release
/// had two metadata columns; later v2 releases recorded app versions too.
#[cfg(test)]
pub(crate) fn legacy_v2_fixture(c: &rusqlite::Connection, version: i64) {
    c.execute_batch(
        "DROP TABLE IF EXISTS command_idempotency;
         UPDATE _schema_meta SET schema_id = 'schema_final/v2', applied_at = 1234,
            created_app_version = '0.0.1', last_compatible_app_version = '0.0.2';
         PRAGMA user_version = 2;",
    )
    .unwrap();
    match version {
        0 => c
            .execute_batch(
                "ALTER TABLE _schema_meta DROP COLUMN created_app_version;
                 ALTER TABLE _schema_meta DROP COLUMN last_compatible_app_version;
                 PRAGMA user_version = 0;",
            )
            .unwrap(),
        2 => (),
        _ => panic!("unsupported v2 fixture version {version}"),
    }
}

#[cfg(test)]
mod tests {
    use super::legacy_v2_fixture;
    use crate::db::{Db, APP_VERSION, SCHEMA_ID_CURRENT, SCHEMA_VERSION_CURRENT};
    use rusqlite::Connection;

    const TEST_DEK: [u8; 32] = [0x38; 32];

    fn version_metadata(c: &Connection) -> (i64, Option<String>, String) {
        let version = c
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        let (created, last) = c
            .query_row(
                "SELECT created_app_version, last_compatible_app_version FROM _schema_meta",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        (version, created, last)
    }

    #[test]
    fn app_version_changes_do_not_change_database_compatibility() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shop.db");
        let db = Db::create_new(&path, &TEST_DEK).unwrap();
        assert_eq!(
            db.with_raw(version_metadata),
            (
                SCHEMA_VERSION_CURRENT,
                Some(APP_VERSION.into()),
                APP_VERSION.into()
            )
        );
        db.with_raw(|c| c.execute(
            "UPDATE _schema_meta SET created_app_version = '0.0.1', last_compatible_app_version = '999.0.0'",
            [],
        )).unwrap();
        drop(db);

        let db = Db::open_existing(&path, &TEST_DEK).unwrap();
        assert_eq!(
            db.with_raw(version_metadata),
            (
                SCHEMA_VERSION_CURRENT,
                Some("0.0.1".into()),
                APP_VERSION.into()
            )
        );
        let read_only =
            Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        Db::apply_key_and_cipher(&read_only, &TEST_DEK).unwrap();
        let data_version = || -> i64 {
            read_only
                .pragma_query_value(None, "data_version", |r| r.get(0))
                .unwrap()
        };
        let before = data_version();
        assert!(Db::has_final_schema(&read_only).unwrap());
        assert!(Db::open_existing(&path, &TEST_DEK).is_ok());
        assert_eq!(
            data_version(),
            before,
            "same-version reopen must not write metadata"
        );
    }

    fn schema_columns(c: &Connection) -> Vec<(String, String, String, bool, i64)> {
        c.prepare(
            "SELECT s.name, c.name, c.type, c.\"notnull\", c.pk
             FROM sqlite_schema s JOIN pragma_table_info(s.name) c
             WHERE s.type = 'table' AND s.name NOT GLOB 'sqlite_*' ORDER BY s.name, c.cid",
        )
        .unwrap()
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
    }

    #[test]
    fn both_v2_markers_upgrade_to_fresh_v3_and_preserve_existing_data() {
        let fresh = Db::open_in_memory().unwrap().with_raw(schema_columns);
        for version in [0, 2] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("shop.db");
            let db = Db::create_new(&path, &TEST_DEK).unwrap();
            db.with_raw(|c| {
                legacy_v2_fixture(c, version);
                seed_catalogue(c);
                c.execute_batch(
                    "INSERT INTO customers (id, name) VALUES (42, 'Existing customer');
                     INSERT INTO stock_movements (item_id,location_id,kind_id,qty,basis_unit_id,created_at)
                       SELECT 1,1,k.id,7,u.id,0 FROM stock_movement_kinds k JOIN units u ON u.code='pc'
                       WHERE k.code='adjustment';",
                ).unwrap();
                let legacy: (String, i64, i64, bool) = c.query_row(
                    "SELECT schema_id, (SELECT user_version FROM pragma_user_version),
                            (SELECT count(*) FROM pragma_table_info('_schema_meta')),
                            EXISTS(SELECT 1 FROM sqlite_schema WHERE name='command_idempotency')
                     FROM _schema_meta",
                    [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                ).unwrap();
                assert_eq!(legacy, ("schema_final/v2".into(), version, if version == 0 { 2 } else { 4 }, false));
                assert!(Db::has_final_schema(c).unwrap());
            });
            drop(db);

            for _ in 0..2 {
                let db = Db::open_existing(&path, &TEST_DEK).unwrap();
                db.with_raw(|c| {
                    let created = (version == 2).then(|| "0.0.1".into());
                    assert_eq!(version_metadata(c), (3, created, APP_VERSION.into()));
                    assert!(Db::has_final_schema(c).unwrap());
                    assert_eq!(schema_columns(c), fresh);
                    let previous: (String, i64, String, f64, i64) = c.query_row(
                        "SELECT schema_id, applied_at, (SELECT name FROM customers WHERE id=42),
                                (SELECT qty FROM stock_balances WHERE item_id=1 AND location_id=1),
                                (SELECT count(*) FROM command_idempotency)
                         FROM _schema_meta",
                        [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                    ).unwrap();
                    assert_eq!(
                        previous,
                        (
                            "schema_final/v3".into(),
                            1234,
                            "Existing customer".into(),
                            7.0,
                            0
                        )
                    );
                    assert!(!c
                        .prepare("PRAGMA foreign_key_check")
                        .unwrap()
                        .exists([])
                        .unwrap());
                });
            }
        }
    }

    #[test]
    fn rejected_schema_versions_and_bad_metadata_preserve_encrypted_db_and_wal() {
        for (label, sql, key, reason) in [
            ("future", "PRAGMA user_version = 4;", TEST_DEK, Some("unsupported database schema")),
            ("future-id", "UPDATE _schema_meta SET schema_id='schema_final/v4'; PRAGMA user_version=4;",
                TEST_DEK, Some("unsupported database schema")),
            ("v3-wrong-version", "PRAGMA user_version=2;",
                TEST_DEK, Some("unsupported database schema")),
            ("v2-wrong-version", "PRAGMA user_version=3;",
                TEST_DEK, Some("unsupported database schema")),
            ("v2-malformed", "UPDATE _schema_meta SET last_compatible_app_version=NULL;",
                TEST_DEK, Some("unsupported database schema")),
            ("v2-extra-marker", "INSERT INTO _schema_meta SELECT 'schema_final/v1', applied_at, created_app_version, last_compatible_app_version FROM _schema_meta;",
                TEST_DEK, Some("unsupported database schema")),
            ("v2-collision", "CREATE TABLE command_idempotency(request_id TEXT PRIMARY KEY);",
                TEST_DEK, Some("unsupported database schema")),
            ("missing-receipts", "DROP TABLE command_idempotency;",
                TEST_DEK, Some("unsupported database schema")),
            ("malformed-receipts", "ALTER TABLE command_idempotency RENAME COLUMN payload_hash TO old_hash;",
                TEST_DEK, Some("unsupported database schema")),
            ("legacy-id", "UPDATE _schema_meta SET schema_id = 'schema_final/v1';",
                TEST_DEK, Some("unsupported database schema")),
            ("partial", "ALTER TABLE _schema_meta DROP COLUMN created_app_version; PRAGMA user_version = 0;",
                TEST_DEK, Some("unsupported database schema")),
            ("malformed", "UPDATE _schema_meta SET last_compatible_app_version = NULL;",
                TEST_DEK, Some("unsupported database schema")),
            ("missing-guard", "DROP TRIGGER sale_items_final_bi;",
                TEST_DEK, Some("unsupported database schema")),
            ("missing-source", "ALTER TABLE purchases RENAME COLUMN source_draft_id TO old_draft_id;",
                TEST_DEK, Some("unsupported database schema")),
            ("wrong-key", "", [0x15; 32], None),
            ("integrity", "PRAGMA ignore_check_constraints = ON;
                INSERT INTO settings (id, created_at, updated_at) VALUES (2, 0, 0);",
                TEST_DEK, Some("database integrity check failed")),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("shop.db");
            let wal = dir.path().join("shop.db-wal");
            drop(Db::create_new(&path, &TEST_DEK).unwrap());
            let raw = Connection::open(&path).unwrap();
            Db::apply_key_and_cipher(&raw, &TEST_DEK).unwrap();
            raw.set_db_config(rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true).unwrap();
            if label == "missing-guard" || label == "missing-source" {
                legacy_v2_fixture(&raw, 0);
            } else if label.starts_with("v2-") {
                legacy_v2_fixture(&raw, 2);
            }
            raw.execute_batch(sql).unwrap();
            raw.execute("INSERT INTO customers (name) VALUES ('Uncheckpointed customer')", []).unwrap();
            drop(raw);

            let before = std::fs::read(&path).unwrap();
            let wal_before = std::fs::read(&wal).unwrap();
            assert!(!before.starts_with(b"SQLite format 3\0") && !wal_before.is_empty());
            let err = Db::open_existing(&path, &key).unwrap_err();
            if let Some(reason) = reason {
                assert!(err.to_string().contains(reason), "{label}: {err}");
            }
            assert_eq!(std::fs::read(&path).unwrap(), before, "{label}: database changed");
            assert_eq!(std::fs::read(&wal).unwrap(), wal_before, "{label}: WAL changed");
        }
    }

    #[test]
    fn rejecting_an_unknown_database_does_not_recover_its_hot_rollback_journal() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("fixture.db");
        let path = dir.path().join("previous.db");
        let journal = dir.path().join("previous.db-journal");
        let raw = Connection::open(&source).unwrap();
        Db::apply_key_and_cipher(&raw, &TEST_DEK).unwrap();
        raw.execute_batch(
            "PRAGMA journal_mode = DELETE; PRAGMA cache_size = 1;
             CREATE TABLE _schema_meta (schema_id TEXT NOT NULL PRIMARY KEY, applied_at INTEGER NOT NULL);
             INSERT INTO _schema_meta VALUES ('schema_final/v1', 0);
             CREATE TABLE ledger(id INTEGER PRIMARY KEY, data BLOB);
             INSERT INTO ledger VALUES (1, zeroblob(1));
             BEGIN IMMEDIATE;
             WITH RECURSIVE n(i) AS (VALUES(2) UNION ALL SELECT i+1 FROM n WHERE i<50)
             INSERT INTO ledger SELECT i, zeroblob(4096) FROM n;",
        ).unwrap();
        // Copy the uncommitted file family without its process's write lock.
        std::fs::copy(&source, &path).unwrap();
        std::fs::copy(dir.path().join("fixture.db-journal"), &journal).unwrap();
        raw.execute_batch("ROLLBACK").unwrap();
        let before = std::fs::read(&path).unwrap();
        let journal_before = std::fs::read(&journal).unwrap();
        let err = Db::open_existing(&path, &TEST_DEK).unwrap_err();
        assert_eq!(
            err.sqlite_error().map(|err| err.extended_code),
            Some(rusqlite::ffi::SQLITE_READONLY_ROLLBACK),
            "{err}",
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert_eq!(std::fs::read(&journal).unwrap(), journal_before);
    }

    #[test]
    fn schema_loads_all_expected_tables() {
        Db::open_in_memory().unwrap().with_raw(|c| {
            assert!(Db::has_final_schema(c).unwrap());
            assert_eq!(SCHEMA_ID_CURRENT, "schema_final/v3");
            assert_eq!(SCHEMA_VERSION_CURRENT, 3);
            let actual = c
                .prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT GLOB 'sqlite_*'")
                .unwrap()
                .query_map([], |r| r.get::<_, String>(0))
                .unwrap()
                .collect::<rusqlite::Result<std::collections::BTreeSet<_>>>()
                .unwrap();
            let expected = [
                "_schema_meta", "alert_reads", "alert_roles", "alerts", "brand_sequences", "brands",
                "categories", "command_idempotency", "customer_payments", "customer_types", "customers", "daily_counters",
                "day_close", "devices", "drafts", "formulas", "item_group_axes",
                "item_group_axis_values", "item_group_template_axes", "item_group_templates",
                "item_groups", "item_purchase_packaging", "item_variation_values", "items",
                "kv_settings", "label_print_log", "locations", "lockouts", "printer_mappings",
                "printers", "purchase_header_history", "purchase_items", "purchases", "sale_items",
                "sale_payments", "sale_price_edits", "sale_return_lines", "sale_return_payments",
                "sale_returns", "sales", "sequences", "settings", "stock_balances",
                "stock_movement_kinds", "stock_movements", "sub_locations", "unit_presets", "units",
                "users", "vendor_inward_prefs", "vendor_payments", "vendors",
            ];
            assert_eq!(
                actual,
                expected.into_iter().map(str::to_owned).collect::<std::collections::BTreeSet<_>>()
            );
            assert!(!c.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
            let settings: (i64, i64) = c.query_row(
                "INSERT INTO settings (id, created_at, updated_at) VALUES (1, 0, 0)
                 RETURNING backup_interval_hours, backup_retention_count",
                [], |r| Ok((r.get(0)?, r.get(1)?)),
            ).unwrap();
            assert_eq!(settings, (6, 7));
            let ts: i64 = c.query_row(
                "INSERT INTO customers (name) VALUES ('Buyer') RETURNING created_at",
                [], |r| r.get(0),
            ).unwrap();
            assert!((1_704_067_200_000..4_102_444_800_000).contains(&ts));
        });
    }

    fn seed_catalogue(c: &Connection) {
        c.execute_batch(
            "INSERT INTO users (id, name, role, pin_salt, pin_verifier, created_at, updated_at)
               VALUES (1, 'Owner', 'owner', X'00', X'00', 0, 0);
             INSERT INTO locations (id, name, created_at, updated_at) VALUES (1, 'Shop', 0, 0);
             INSERT INTO vendors (id, name, created_at, updated_at) VALUES (1, 'Vendor', 0, 0);
             INSERT INTO item_groups (id, name, stock_unit_id, sell_unit_id, price_basis, created_at, updated_at)
               SELECT 1, 'Paint', id, id, 'per_unit', 0, 0 FROM units WHERE code = 'pc';
             INSERT INTO items (id, group_id, sku_code, variation_label, combination_key, is_default_variation,
                                is_unpriced, retail_price_paise, cost_paise, created_at, updated_at)
               VALUES (1, 1, 'P1', '', '[]', 1, 1, 0, 0, 0, 0);",
        ).unwrap();
    }

    mod command_receipts {
        use super::{Connection, Db, TEST_DEK};
        use crate::commands::idempotency::{lookup, run};
        use crate::error::{AppError, AppResult};
        use serde_json::json;

        const FIRST: &str = "acdc1234-1234-4abc-8def-000000000001";
        const SECOND: &str = "acdc1234-1234-4abc-8def-000000000002";
        const COMMAND: &str = "create_customer";
        type Receipt = (i64, String);

        fn seed_actors(c: &Connection) {
            c.execute_batch(
                "INSERT INTO users (id, name, role, pin_salt, pin_verifier, created_at, updated_at)
                   VALUES (1, 'Owner', 'owner', X'00', X'00', 0, 0),
                          (2, 'Cashier', 'cashier', X'00', X'00', 0, 0);",
            )
            .unwrap();
        }

        fn insert_customer(tx: &Connection) -> AppResult<Receipt> {
            tx.execute("INSERT INTO customers (name) VALUES ('Buyer')", [])?;
            Ok((tx.last_insert_rowid(), "Buyer".into()))
        }

        fn counts(db: &Db) -> (i64, i64) {
            db.with_raw(|c| {
                c.query_row(
                    "SELECT (SELECT count(*) FROM customers), (SELECT count(*) FROM command_idempotency)",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap()
            })
        }

        #[test]
        fn replay_survives_reopen_and_snapshot_but_a_new_key_writes_again() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("shop.db");
            let snapshot = dir.path().join("backup.db");
            let db = Db::create_new(&path, &TEST_DEK).unwrap();
            db.with_raw(|c| {
                super::legacy_v2_fixture(c, 2);
                seed_actors(c);
            });
            drop(db);
            let db = Db::open_existing(&path, &TEST_DEK).unwrap();
            let payload = json!({"name": "Buyer", "details": [{"city": "Pune", "rank": 1}]});
            let reordered = json!({"details": [{"rank": 1, "city": "Pune"}], "name": "Buyer"});
            let first = db
                .with_tx(|tx| {
                    run(tx, &FIRST.to_uppercase(), 1, COMMAND, &payload, || {
                        insert_customer(tx)
                    })
                })
                .unwrap();
            assert_eq!(first, (1, "Buyer".into()));
            db.with_raw(|c| {
                let stored: (String, String, i64) = c.query_row(
                    "SELECT request_id, typeof(payload_hash), length(payload_hash) FROM command_idempotency",
                    [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                ).unwrap();
                assert_eq!(stored, (FIRST.into(), "blob".into(), 32));
            });
            crate::backup::snapshot::snapshot_via_backup_api(&path, Some(&TEST_DEK), &snapshot)
                .unwrap();
            drop(db);

            for file in [&path, &snapshot] {
                let db = Db::open_existing(file, &TEST_DEK).unwrap();
                let replay = db
                    .with_tx(|tx| {
                        run::<Receipt, AppError>(tx, FIRST, 1, COMMAND, &reordered, || {
                            panic!("replayed write")
                        })
                    })
                    .unwrap();
                assert_eq!(replay, first);
                assert_eq!(counts(&db), (1, 1));
                let next = db
                    .with_tx(|tx| run(tx, SECOND, 1, COMMAND, &payload, || insert_customer(tx)))
                    .unwrap();
                assert_eq!(next, (2, "Buyer".into()));
                assert_eq!(counts(&db), (2, 2));
            }
        }

        #[test]
        fn reused_key_rejects_changed_payload_actor_or_command_without_replacing_receipt() {
            let db = Db::open_in_memory().unwrap();
            db.with_raw(seed_actors);
            let payload = json!({"name": "Buyer", "tags": [1, 2]});
            let changed = json!({"name": "Buyer", "tags": [2, 1]});
            let first = db
                .with_tx(|tx| run(tx, FIRST, 1, COMMAND, &payload, || insert_customer(tx)))
                .unwrap();
            for (actor, command, input) in [
                (1, COMMAND, &changed),
                (2, COMMAND, &payload),
                (1, "update_customer", &payload),
            ] {
                let result = db.with_tx(|tx| {
                    run::<Receipt, AppError>(tx, FIRST, actor, command, input, || {
                        panic!("conflicting write")
                    })
                });
                assert!(matches!(result, Err(AppError::Conflict(_))), "{result:?}");
            }
            let saved = db
                .with_raw(|c| lookup::<Receipt>(c, FIRST, 1, COMMAND, &payload))
                .unwrap();
            assert_eq!(saved, Some(first));
            assert_eq!(counts(&db), (1, 1));
        }

        #[test]
        fn invalid_uuid_and_non_write_transactions_never_invoke_the_write() {
            let db = Db::open_in_memory().unwrap();
            db.with_raw(seed_actors);
            let attempt = |tx: &Connection, key: &str| {
                run::<Receipt, AppError>(tx, key, 1, COMMAND, &"Buyer", || panic!("invalid write"))
            };
            for key in [
                "",
                "not-a-uuid",
                "00000000-0000-0000-0000-000000000000",
                "acdc123412344abc8def000000000001",
            ] {
                let result = db.with_tx(|tx| attempt(tx, key));
                assert!(
                    matches!(result, Err(AppError::Validation(_))),
                    "{key}: {result:?}"
                );
            }
            assert!(matches!(
                db.with_raw(|c| attempt(c, FIRST)),
                Err(AppError::Internal(_))
            ));
            let read_only = db.with_conn(|c| {
                assert!(lookup::<Receipt>(c, FIRST, 1, COMMAND, &"Buyer")?.is_none());
                attempt(c, FIRST)
            });
            assert!(matches!(read_only, Err(AppError::Internal(_))));
            assert_eq!(counts(&db), (0, 0));
        }

        #[test]
        fn rollback_discards_both_business_write_and_receipt_and_allows_retry() {
            let db = Db::open_in_memory().unwrap();
            db.with_raw(seed_actors);
            let save =
                |tx: &Connection| run(tx, FIRST, 1, COMMAND, &"Buyer", || insert_customer(tx));
            let aborted = db.with_tx(|tx| -> AppResult<()> {
                save(tx)?;
                assert!(lookup::<Receipt>(tx, FIRST, 1, COMMAND, &"Buyer")?.is_some());
                Err(AppError::Validation("abort transaction".into()))
            });
            assert!(matches!(aborted, Err(AppError::Validation(_))));
            assert_eq!(counts(&db), (0, 0));

            db.with_raw(|c| {
                c.execute_batch(
                    "CREATE TEMP TRIGGER refuse_receipt BEFORE INSERT ON command_idempotency
                     BEGIN SELECT RAISE(IGNORE); END;",
                )
            })
            .unwrap();
            assert!(matches!(db.with_tx(save), Err(AppError::Internal(_))));
            assert_eq!(counts(&db), (0, 0));
            db.with_raw(|c| c.execute_batch("DROP TRIGGER refuse_receipt"))
                .unwrap();
            assert_eq!(db.with_tx(save).unwrap(), (1, "Buyer".into()));
            assert_eq!(counts(&db), (1, 1));
        }
    }

    #[test]
    fn units_and_catalogue_enforce_one_basis_and_one_priced_axis() {
        Db::open_in_memory().unwrap().with_raw(|c| {
            seed_catalogue(c);
            let seeds: (i64, i64, f64) = c.query_row(
                "SELECT (SELECT count(*) FROM unit_presets), (SELECT count(*) FROM item_group_templates),
                        (SELECT factor_to_base FROM units WHERE code = 'sqm')",
                [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            ).unwrap();
            assert_eq!(seeds, (24, 3, 10.7639104));
            for bad in [
                "UPDATE units SET base_code = 'kg' WHERE code = 'cm'",
                "UPDATE units SET base_code = 'cm' WHERE code = 'mm'",
                "UPDATE units SET quantity_precision = 2 WHERE code = 'cm'",
                "UPDATE units SET factor_to_base = 1 WHERE code = 'box'",
                "UPDATE units SET factor_to_base = NULL WHERE code = 'mm'",
                "UPDATE units SET label = 'rename' WHERE code = 'm'",
                "INSERT INTO items (group_id, sku_code, variation_label, combination_key, retail_price_paise,
                   cost_paise, created_at, updated_at) VALUES (1, 'P2', '', '[]', 0, 0, 0, 0)",
                "INSERT INTO items (group_id, sku_code, variation_label, combination_key, is_default_variation,
                   retail_price_paise,cost_paise,created_at,updated_at) VALUES (1,'P2','','[[1,1]]',1,0,0,0,0)",
                "UPDATE items SET combination_key = '[ ]' WHERE id = 1",
                "UPDATE items SET measure = 1.2345 WHERE id = 1",
                "UPDATE item_groups SET retail_rate_milli = 1.5 WHERE id = 1",
            ] {
                assert!(c.execute(bad, []).is_err(), "accepted {bad}");
            }
            c.execute_batch(
                "INSERT INTO item_group_axes (id, group_id, position, name, created_at, updated_at)
                   VALUES (1,1,1,'Shade',0,0), (2,1,2,'Pack',0,0);
                 INSERT INTO item_group_axis_values (axis_id,value,retail_rate_milli,created_at,updated_at)
                   VALUES (1,'Green',0,0,0), (1,'Blue',1000,0,0), (2,'4 L',NULL,0,0);",
            ).unwrap();
            assert!(c.execute("UPDATE item_group_axis_values SET retail_rate_milli=1000 WHERE axis_id=2", []).is_err());
            assert!(c.execute(
                "INSERT INTO item_group_axis_values (axis_id,value,retail_rate_milli,created_at,updated_at)
                   VALUES (2,'1 L',1000,0,0)", [],
            ).is_err());
        });
    }

    #[test]
    fn schema_snapshots_allow_missing_cost_but_do_not_rewrite_history() {
        Db::open_in_memory().unwrap().with_raw(|c| {
            seed_catalogue(c);
            c.execute_batch(
                "INSERT INTO sales (id,no,status,user_id,subtotal,bill_discount,total) VALUES (1,'S1','held',1,1000,100,900);
                 INSERT INTO sale_items (id,sale_id,item_id,entered_qty,entered_unit_id,entered_unit_code,
                     entered_unit_label,basis_unit_id,basis_unit_code,basis_unit_label,basis_qty,piece_qty,
                     rate_milli_paise,rate_basis,rate_source,gross_paise,bill_discount_paise,net_paise)
                   SELECT 1,1,1,2,id,code,label,id,code,label,2,2,500000,'per_piece','counter_edit',1000,100,900
                     FROM units WHERE code='pc';
                 UPDATE sales SET status='final' WHERE id=1;
                 INSERT INTO sale_price_edits (sale_id,sale_item_id,item_id,piece_qty,basis_qty,
                     after_rate_milli,after_rate_basis,after_total_paise,edited_by,edited_at)
                   VALUES (1,1,1,2,2,500000,'per_piece',1000,1,0);
                 INSERT INTO sale_returns (id,sale_id,refund_total_paise,created_at) VALUES (1,1,450,1);
                 INSERT INTO sale_return_lines (sale_return_id,sale_item_id,entered_qty,entered_unit_id,
                     entered_unit_code,entered_unit_label,basis_unit_id,basis_unit_code,basis_unit_label,
                     basis_qty,piece_qty,rate_milli_paise,rate_basis,rate_source,gross_paise,bill_discount_paise,net_paise,
                     refund_total_paise,created_at)
                   SELECT 1,1,1,id,code,label,id,code,label,1,1,500000,'per_piece','counter_edit',500,50,450,450,1
                     FROM units WHERE code='pc';
                 UPDATE item_groups SET cost_rate_milli=200000, retail_rate_milli=900000 WHERE id=1;",
            ).unwrap();
            let sale: (bool, Option<i64>, i64) = c.query_row(
                "SELECT cost_known, cost_rate_milli, net_paise FROM sale_items WHERE id=1",
                [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            ).unwrap();
            assert_eq!(sale, (false, None, 900));
            for bad in [
                "UPDATE sale_items SET cost_known=1,cost_rate_milli=0,cost_basis='per_piece',cost_total_paise=0",
                "UPDATE sale_return_lines SET refund_total_paise=0",
                "UPDATE sale_price_edits SET after_rate_milli=0",
                "DELETE FROM sale_price_edits",
                "DELETE FROM sale_items",
                "INSERT OR REPLACE INTO sale_price_edits SELECT * FROM sale_price_edits",
                "INSERT INTO sale_return_lines (sale_return_id,sale_item_id,entered_qty,entered_unit_id,
                     entered_unit_code,entered_unit_label,basis_unit_id,basis_unit_code,basis_unit_label,
                     basis_qty,piece_qty,rate_milli_paise,rate_basis,rate_source,gross_paise,net_paise,
                     refund_total_paise,created_at)
                   SELECT 1,1,1,id,code,label,id,code,label,1,1,500000,'per_piece','counter_edit',500,500,451,1
                     FROM units WHERE code='pc'",
            ] {
                assert!(c.execute(bad, []).is_err(), "accepted {bad}");
            }
        });
    }

    #[test]
    fn final_sale_seal_rejects_reparent_unseal_and_snapshot_replacement() {
        Db::open_in_memory().unwrap().with_raw(|c| {
            seed_catalogue(c);
            c.execute_batch(
                "INSERT INTO sales (id,no,status,user_id,subtotal,bill_discount,total) VALUES
                   (1,'S1','held',1,110,10,105), (2,'S2','held',1,100,0,100),
                   (3,'F1','fbill',1,100,0,100), (4,'Q1','quotation',1,0,0,0);
                 INSERT INTO sale_items (id,sale_id,item_id,entered_qty,entered_unit_id,entered_unit_code,
                     entered_unit_label,basis_unit_id,basis_unit_code,basis_unit_label,basis_qty,piece_qty,
                     rate_milli_paise,rate_basis,rate_source,gross_paise,line_discount_paise,bill_discount_paise,tax_paise,net_paise)
                   SELECT 10,1,1,1,id,code,label,id,code,label,1,1,120000,'per_piece','counter_edit',120,10,10,5,105
                     FROM units WHERE code='pc'
                   UNION ALL
                   SELECT 20,2,1,1,id,code,label,id,code,label,1,1,200000,'per_piece','counter_edit',200,0,0,0,200
                     FROM units WHERE code='pc';",
            ).unwrap();
            let sale_line = "INSERT INTO sale_items (id,sale_id,item_id,entered_qty,entered_unit_id,entered_unit_code,
                entered_unit_label,basis_unit_id,basis_unit_code,basis_unit_label,basis_qty,piece_qty,
                rate_milli_paise,rate_basis,rate_source,gross_paise,net_paise)
                SELECT ?1,?2,1,1,id,code,label,id,code,label,1,1,100000,'per_piece','counter_edit',100,100
                  FROM units WHERE code='pc'";
            let rejects = |sql: &str, args: &[i64], expected: &str| {
                let err = c.execute(sql, rusqlite::params_from_iter(args)).unwrap_err();
                assert!(err.to_string().contains(expected), "{sql}: {err}");
            };
            rejects(
                "INSERT INTO sales (no,status,user_id) VALUES ('BAD','final',1)",
                &[], "write sale snapshots before finalizing",
            );
            for sale_id in [2, 4] {
                rejects("UPDATE sales SET status='final' WHERE id=?1", &[sale_id], "final sale totals must match");
            }
            c.execute("UPDATE sale_items SET net_paise=201 WHERE id=20", []).unwrap();
            rejects(
                "UPDATE sales SET status='final', subtotal=200, total=201 WHERE id=2",
                &[], "final sale totals must match",
            );
            c.execute("UPDATE sale_items SET net_paise=200 WHERE id=20", []).unwrap();
            c.execute("UPDATE sales SET status='final' WHERE id=1", []).unwrap();
            c.execute("UPDATE sales SET paid_amount=50 WHERE id=1", []).unwrap();

            rejects(sale_line, &[11, 1], "finished sale lines are immutable");
            for sql in [
                "UPDATE sale_items SET sale_id=1 WHERE id=20",
                "UPDATE sale_items SET sale_id=2 WHERE id=10",
                "UPDATE sale_items SET gross_paise=500, net_paise=500 WHERE id=10",
                "DELETE FROM sale_items WHERE id=10",
            ] {
                rejects(sql, &[], "finished sale lines are immutable");
            }
            let replace_line = sale_line.replacen("INSERT INTO", "INSERT OR REPLACE INTO", 1);
            rejects(&replace_line, &[10, 2], "finished sale lines are immutable");
            for sql in [
                "UPDATE sales SET status='held' WHERE id=1",
                "UPDATE sales SET status='fbill' WHERE id=1",
                "UPDATE sales SET total=500 WHERE id=1",
                "INSERT OR REPLACE INTO sales (id,no,status,user_id) VALUES (1,'S1','held',1)",
            ] {
                rejects(sql, &[], "finished sale header is immutable");
            }
            let sealed: (String, i64, i64, i64, i64) = c.query_row(
                "SELECT status, total, paid_amount, count(i.id), sum(i.net_paise)
                 FROM sales s JOIN sale_items i ON i.sale_id=s.id WHERE s.id=1 GROUP BY s.id",
                [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)),
            ).unwrap();
            assert_eq!(sealed, ("final".into(), 105, 50, 1, 105));

            // Provisional FBill replacement still works before recording a restrictive audit.
            c.execute(sale_line, [30, 3]).unwrap();
            c.execute("DELETE FROM sale_items WHERE id=30", []).unwrap();
            c.execute(sale_line, [31, 3]).unwrap();
            c.execute_batch(
                "INSERT INTO sale_price_edits (id,sale_id,sale_item_id,item_id,piece_qty,basis_qty,
                   after_rate_milli,after_rate_basis,after_total_paise,edited_by,edited_at)
                 VALUES (1,3,31,1,1,1,100000,'per_piece',100,1,0);",
            ).unwrap();
            rejects(
                "UPDATE sale_items SET sale_id=2 WHERE id=31",
                &[], "cannot change the identity of an audited sale line",
            );
            rejects(
                "UPDATE sale_price_edits SET sale_id=2,sale_item_id=20 WHERE id=1",
                &[], "sale_price_edits is append-only",
            );
            rejects(
                "INSERT OR REPLACE INTO sale_price_edits
                 SELECT id,2,20,item_id,piece_qty,basis_qty,measure,measure_unit_label,
                        before_rate_milli,before_rate_basis,after_rate_milli,after_rate_basis,
                        before_total_paise,after_total_paise,reference_sale_item_id,edited_by,edited_at
                 FROM sale_price_edits WHERE id=1",
                &[], "sale_price_edits is append-only",
            );
            assert!(!c.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
        });
    }

    #[test]
    fn receipt_completion_preserves_physical_snapshot_and_blocks_paid_void() {
        Db::open_in_memory().unwrap().with_raw(|c| {
            seed_catalogue(c);
            c.execute_batch(
                "INSERT INTO purchases (id,purchase_number,vendor_id,location_id,receipt_kind,received_at,created_at,updated_at)
                   VALUES (1,'P1',1,1,'purchase',0,0,0), (2,'P2',1,1,'free',0,0,0), (3,'P3',NULL,1,'opening',0,0,0);
                 INSERT INTO purchase_items (purchase_id,item_id,entered_qty,entered_unit_id,entered_unit_code,
                     entered_unit_label,basis_unit_id,basis_unit_code,basis_unit_label,basis_qty,piece_qty,created_at)
                   SELECT p.id,1,5,u.id,u.code,u.label,u.id,u.code,u.label,5,5,0
                     FROM purchases p JOIN units u ON u.code='pc';",
            ).unwrap();
            assert!(c.execute("UPDATE purchase_items SET entered_qty=6 WHERE purchase_id=1", []).is_err());
            assert!(c.execute("UPDATE purchases SET status='finalized', finalized_at=1,total_paise=1 WHERE id=1", []).is_err());
            assert!(c.execute("UPDATE purchases SET status='finalized', finalized_at=1 WHERE id=2", []).is_err());
            c.execute_batch(
                "UPDATE purchase_items SET cost_known=1, cost_rate_milli=200000, cost_basis='per_basis',
                     rate_source='vendor', gross_paise=1000,line_discount_paise=0,tax_paise=0,net_paise=1000 WHERE purchase_id=1;
                 UPDATE purchase_items SET cost_known=1, cost_rate_milli=0, cost_basis='per_basis',
                     rate_source='free', gross_paise=0,line_discount_paise=0,tax_paise=0,net_paise=0 WHERE purchase_id=2;
                 UPDATE purchases SET status='finalized', finalized_at=1,subtotal_paise=1000,total_paise=1000,paid_paise=1000 WHERE id=1;
                 UPDATE purchases SET status='finalized', finalized_at=1 WHERE id IN (2,3);
                 INSERT INTO vendor_payments (vendor_id,purchase_id,mode,amount_paise,created_at)
                   VALUES (1,1,'cash',1000,1);",
            ).unwrap();
            let costs: (Option<i64>, Option<i64>) = c.query_row(
                "SELECT (SELECT cost_rate_milli FROM purchase_items WHERE purchase_id=2),
                        (SELECT cost_rate_milli FROM purchase_items WHERE purchase_id=3)",
                [], |r| Ok((r.get(0)?, r.get(1)?)),
            ).unwrap();
            assert_eq!(costs, (Some(0), None));
            assert!(c.execute("UPDATE purchase_items SET cost_rate_milli=0 WHERE purchase_id=1", []).is_err());
            let void = "UPDATE purchases SET status='cancelled',voided_at=2,voided_by=1,void_reason='Wrong goods' WHERE id=1";
            assert!(c.execute(void, []).is_err());
            c.execute("UPDATE purchases SET paid_paise=0 WHERE id=1", []).unwrap();
            assert!(c.execute(void, []).is_err());
            c.execute("UPDATE vendor_payments SET reversed_at=2,reversed_by=1,reversal_reason='Refunded' WHERE purchase_id=1", []).unwrap();
            c.execute(void, []).unwrap();
        });
    }

    #[test]
    fn fresh_schema_preserves_stock_guards_day_close_and_alert_gc() {
        Db::open_in_memory().unwrap().with_raw(|c| {
            seed_catalogue(c);
            let movement = "INSERT INTO stock_movements (item_id,location_id,kind_id,qty,basis_unit_id,created_at)
                SELECT 1,1,k.id,?1,u.id,0 FROM stock_movement_kinds k JOIN units u ON u.code='pc' WHERE k.code='adjustment'";
            c.execute(movement, [1.0]).unwrap();
            assert!(c.execute(movement, [-2.0]).is_err());
            assert!(c.execute("UPDATE stock_movements SET qty=2", []).is_err());
            assert!(c.execute("DELETE FROM stock_movements", []).is_err());
            c.execute_batch(
                "INSERT INTO day_close (day,location_id,cash_sales_paise,closing_cash_paise,created_at,updated_at)
                   VALUES ('2026-01-01',1,-100,-100,0,0);
                 INSERT INTO alerts (id,kind,severity,title,created_at,resolved_at)
                   VALUES (1,'note','info','Resolved',0,1);
                 INSERT INTO alert_roles (alert_id, role) VALUES (1,'owner');
                 INSERT INTO alert_reads (alert_id, user_id, read_at) VALUES (1,1,0);
                 DELETE FROM alerts WHERE resolved_at IS NOT NULL;",
            ).unwrap();
            let result: (i64, i64, f64) = c.query_row(
                "SELECT (SELECT count(*) FROM alert_roles) + (SELECT count(*) FROM alert_reads),
                        (SELECT closing_cash_paise FROM day_close), (SELECT qty FROM stock_balances)",
                [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            ).unwrap();
            assert_eq!(result, (0, -100, 1.0));
        });
    }
}
