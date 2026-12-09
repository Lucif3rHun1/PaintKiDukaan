#[cfg(test)]
mod tests {
    use crate::db::{Db, APP_VERSION, SCHEMA_ID_CURRENT, SCHEMA_VERSION_CURRENT};
    use rusqlite::Connection;

    const TEST_DEK: [u8; 32] = [0x38; 32];
    const ORIGINAL_MARKER: &str = "ALTER TABLE _schema_meta DROP COLUMN created_app_version;
         ALTER TABLE _schema_meta DROP COLUMN last_compatible_app_version;
         PRAGMA user_version = 0;";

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

    #[test]
    fn current_v2_adopts_only_release_metadata_and_preserves_original_timestamp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("unversioned-v2.db");
        let db = Db::create_new(&path, &TEST_DEK).unwrap();
        db.with_raw(|c| {
            c.execute_batch(ORIGINAL_MARKER).unwrap();
            c.execute_batch(
                "UPDATE _schema_meta SET applied_at = 1234;
                 INSERT INTO customers (name) VALUES ('Existing customer');",
            )
            .unwrap();
            assert!(Db::has_final_schema(c).unwrap());
            assert_eq!(
                c.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                    .unwrap(),
                0
            );
        });
        drop(db);

        let db = Db::open_existing(&path, &TEST_DEK).unwrap();
        db.with_raw(|c| {
            assert_eq!(
                version_metadata(c),
                (SCHEMA_VERSION_CURRENT, None, APP_VERSION.into())
            );
            let previous: (i64, String) = c
                .query_row(
                    "SELECT applied_at, (SELECT name FROM customers) FROM _schema_meta",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(previous, (1234, "Existing customer".into()));
        });
    }

    #[test]
    fn rejected_schema_versions_and_bad_metadata_preserve_encrypted_db_and_wal() {
        for (label, sql, key, reason) in [
            ("future", "PRAGMA user_version = 3;", TEST_DEK, Some("unsupported database schema")),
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
                raw.execute_batch(ORIGINAL_MARKER).unwrap();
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
            assert_eq!(SCHEMA_ID_CURRENT, "schema_final/v2");
            let actual = c
                .prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT GLOB 'sqlite_*'")
                .unwrap()
                .query_map([], |r| r.get::<_, String>(0))
                .unwrap()
                .collect::<rusqlite::Result<std::collections::BTreeSet<_>>>()
                .unwrap();
            let expected = [
                "_schema_meta", "alert_reads", "alert_roles", "alerts", "brand_sequences", "brands",
                "categories", "customer_payments", "customer_types", "customers", "daily_counters",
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
