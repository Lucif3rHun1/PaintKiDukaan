//! Database layer — SQLCipher connection management with zeroize-on-drop DEK.

mod file_identity;
pub mod keywrap;
pub mod list;
pub mod migrations;

pub(crate) use file_identity::FileIdentity;

/// The only application schema applied to a fresh database.
pub(crate) const SCHEMA_FINAL: &str = include_str!("schema_final.sql");

/// PKB2 schema registry. Only the two validated v2 shapes can upgrade to v3.
const SCHEMA_ID_V2: &str = "schema_final/v2";
pub const SCHEMA_ID_CURRENT: &str = "schema_final/v3";

/// On-disk compatibility number (`PRAGMA user_version`), not the app release.
const SCHEMA_VERSION_CURRENT: i64 = 3;
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

enum SchemaMetadata {
    OriginalV2,
    VersionedV2,
    Current(String),
}

/// A supported archive ID still requires a matching, validated database.
pub fn is_supported_schema_id(id: &str) -> bool {
    matches!(id, SCHEMA_ID_V2 | SCHEMA_ID_CURRENT)
}

/// Stable refusal when the file at `path` exists but carries no known schema
/// baseline. The database and any committed WAL pages are preserved.
/// Free of paths and SQL text: it crosses the IPC boundary inside
/// `AppError::Db`, whose user message is generic.
fn unknown_schema_error() -> rusqlite::Error {
    rusqlite::Error::InvalidParameterName(format!(
        "unknown or unsupported database schema; database left untouched. \
             Expected {SCHEMA_ID_CURRENT} or compatible {SCHEMA_ID_V2}. Use an app release that supports this database \
             or restore a compatible backup."
    ))
}

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{config::DbConfig, Connection, OpenFlags, Transaction, TransactionBehavior};
use zeroize::Zeroize;
use zeroize::Zeroizing;

/// A thin wrapper over an open SQLCipher connection.
///
/// The DEK is stored inside a `Zeroizing` container so it is scrubbed from
/// memory when the `Db` is dropped or when `lock()` replaces it with `None`.
/// Manual Debug impl — `Connection` doesn't implement Debug.
impl std::fmt::Debug for Db {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Db")
            .field("conn", &"<Mutex<Connection>>")
            .field("dek", &"[redacted; 32B]")
            .finish()
    }
}

pub struct Db {
    /// Locked with `unwrap_or_else(|e| e.into_inner())` everywhere: a panic
    /// inside a caller's closure leaves the transaction already committed or
    /// rolled back, so the `Connection` is usable — treating the poison as
    /// fatal would take the whole shop offline until the app is restarted.
    conn: Mutex<Connection>,
    /// Data Encryption Key (32 random bytes) — zeroized on drop.
    dek: Zeroizing<[u8; 32]>,
}

impl Db {
    /// Open a SQLCipher database at `path`, encrypted with `dek`.
    ///
    /// Legacy convenience: when the file does NOT exist it behaves like
    /// [`Db::create_new`]; when it exists it behaves like
    /// [`Db::open_existing`]. It NEVER wipes, overwrites, or re-keys an
    /// existing file — a non-empty database without the known schema baseline
    /// is refused with a stable error and left byte-identical.
    ///
    /// New production code should call the explicit pair instead: `create_new`
    /// on the first-launch path, `open_existing` everywhere else.
    ///
    /// PRAGMAs are applied in order:
    ///   1. `key`                — set the encryption key
    ///   2. `cipher_compatibility=4` — SQLCipher 4 compat
    ///   3. `cipher_page_size=4096`  — before any schema reads
    ///   4. Schema bootstrap: fresh (not-yet-existing) DBs apply the final
    ///      schema directly; existing DBs must carry the baseline marker or
    ///      they are refused — never wiped.
    ///   5. `journal_mode=WAL`
    ///   6. `busy_timeout=5000`
    ///   7. `foreign_keys=ON`
    pub fn open(path: &Path, dek: &[u8; 32]) -> Result<Self, rusqlite::Error> {
        if path
            .try_exists()
            .map_err(|_| rusqlite::Error::InvalidPath(path.to_path_buf()))?
        {
            Self::open_existing(path, dek)
        } else {
            Self::create_new(path, dek)
        }
    }

    /// Create a brand-new database at `path` and apply the schema.
    ///
    /// The explicit new-install path: first-launch setup and the decoy
    /// provisioner call this, and the future v2 staged restore will stage
    /// through it. It refuses when `path` already holds data — overwriting an
    /// existing database is never creation.
    pub fn create_new(path: &Path, dek: &[u8; 32]) -> Result<Self, rusqlite::Error> {
        if path.exists() && std::fs::metadata(path).map(|m| m.len()).unwrap_or(1) > 0 {
            return Err(rusqlite::Error::InvalidParameterName(
                "refusing to create a new database over an existing file".into(),
            ));
        }
        let conn = Connection::open(path)?;
        Self::apply_key_and_cipher(&conn, dek)?;
        Self::finish_new_database(&conn)?;
        Self::apply_runtime_pragmas(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            dek: Zeroizing::new(*dek),
        })
    }

    /// Open a pre-existing database at `path`.
    ///
    /// The strict opener every existing-install path uses — unlock, recovery
    /// unlock, and the future v2 staged restore. It refuses a missing or empty
    /// file (that is creation — see [`Db::create_new`]) and it refuses a
    /// non-empty file without the known schema baseline. Unknown restored
    /// bytes must NEVER be fed through the legacy convenience opener; they
    /// come here and fail closed.
    pub fn open_existing(path: &Path, dek: &[u8; 32]) -> Result<Self, rusqlite::Error> {
        if !path.exists() {
            return Err(rusqlite::Error::InvalidPath(path.to_path_buf()));
        }
        let sidecar_exists = |suffix| {
            let mut sidecar = path.as_os_str().to_owned();
            sidecar.push(suffix);
            Path::new(&sidecar)
                .try_exists()
                .map_err(|_| rusqlite::Error::InvalidPath(path.to_path_buf()))
        };
        if sidecar_exists("-journal")? {
            // An initial read on a writable handle could roll back a hot
            // journal before we have even checked the key and schema.
            let probe = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            Self::apply_key_and_cipher(&probe, dek)?;
            probe.query_row("SELECT count(*) FROM sqlite_schema", [], |r| {
                r.get::<_, i64>(0)
            })?;
        }
        let preserve_wal = sidecar_exists("-wal")?;
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        Self::apply_key_and_cipher(&conn, dek)?;
        // Keep a pre-existing WAL uncheckpointed on refusal, but let SQLite
        // remove its own transient sidecars when no WAL existed on entry.
        if preserve_wal {
            conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
        }
        Self::prepare_existing_database(&conn)?;
        if preserve_wal {
            conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, false)?;
        }
        Self::apply_runtime_pragmas(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            dek: Zeroizing::new(*dek),
        })
    }

    /// Apply the SQLCipher key and cipher settings. Reads nothing and writes
    /// nothing — safe to run before the schema decision.
    pub(crate) fn apply_key_and_cipher(
        conn: &Connection,
        dek: &[u8; 32],
    ) -> Result<(), rusqlite::Error> {
        // Both the hex and the PRAGMA text hold the full DEK; `Zeroizing`
        // scrubs them on drop so no copy is left in freed heap (and from
        // there in swap or a core dump). The `x'...'` blob literal MUST be
        // closed: without the trailing quote SQLCipher falls back to a
        // KDF-derived key instead of the raw DEK, and nothing encrypted with
        // the raw key will open again.
        let key_hex = Zeroizing::new(hex::encode(dek));
        let pragma = Zeroizing::new(format!("PRAGMA key = \"x'{}'\";", key_hex.as_str()));
        conn.execute_batch(pragma.as_str())?;

        // -- Cipher settings (BEFORE any schema reads) --------------------
        conn.execute_batch(
            "PRAGMA cipher_compatibility = 4;\
             PRAGMA cipher_page_size = 4096;",
        )?;
        Ok(())
    }

    /// Create the schema and its marker atomically, only in an empty database.
    fn finish_new_database(conn: &Connection) -> Result<(), rusqlite::Error> {
        conn.pragma_update(None, "foreign_keys", true)?;
        let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
        if !Self::is_fresh_database(&tx)? {
            return Err(rusqlite::Error::InvalidParameterName(
                "refusing to create a new database over an existing file".into(),
            ));
        }
        tx.execute_batch(SCHEMA_FINAL)?;
        tx.execute(
            "UPDATE _schema_meta SET created_app_version = ?1, last_compatible_app_version = ?1",
            [APP_VERSION],
        )?;
        tx.commit()
    }

    /// Performance / safety PRAGMAs (AFTER schema, outside txn).
    ///
    /// These run only once the database is known-good. A refused database
    /// never gets this far, so `journal_mode = WAL` can never conjure
    /// `-wal`/`-shm` siblings next to a file we just refused.
    fn apply_runtime_pragmas(conn: &Connection) -> Result<(), rusqlite::Error> {
        // `synchronous = FULL` (not NORMAL): in WAL mode NORMAL skips the
        // fsync at COMMIT, so a mains cut on an Indian shop floor loses every
        // bill committed since the last checkpoint. Same reason the keystore
        // runs FULL (commands/auth/keystore.rs).
        conn.execute_batch(
            "PRAGMA busy_timeout = 5000;\
              PRAGMA journal_mode = WAL;\
              PRAGMA foreign_keys = ON;\
              PRAGMA recursive_triggers = ON;\
              PRAGMA cache_size = -64000;\
              PRAGMA mmap_size = 268435456;\
              PRAGMA temp_store = MEMORY;\
              PRAGMA synchronous = FULL;\
              PRAGMA auto_vacuum = INCREMENTAL;\
              PRAGMA secure_delete = OFF;",
        )?;
        Ok(())
    }

    /// Return `true` when the database at `conn` has never been initialised.
    ///
    /// Check under the initialization write lock, after applying the key.
    fn is_fresh_database(conn: &Connection) -> Result<bool, rusqlite::Error> {
        conn.query_row(
            "SELECT NOT EXISTS (SELECT 1 FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*')",
            [],
            |r| r.get(0),
        )
    }

    /// Backup verification must never update the installed, hash-bound copy.
    pub(crate) fn has_final_schema(conn: &Connection) -> Result<bool, rusqlite::Error> {
        Ok(Self::read_schema_metadata(conn)?.is_some())
    }

    /// Use the same single CREATE statement for fresh installs and v2 upgrades.
    fn receipt_table_sql() -> rusqlite::Result<&'static str> {
        let start = SCHEMA_FINAL
            .find("CREATE TABLE command_idempotency (")
            .ok_or_else(unknown_schema_error)?;
        SCHEMA_FINAL[start..]
            .split_once(';')
            .map(|(sql, _)| sql)
            .ok_or_else(unknown_schema_error)
    }

    fn read_schema_metadata(conn: &Connection) -> rusqlite::Result<Option<SchemaMetadata>> {
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let (schema_id, columns) = match version {
            0 => (SCHEMA_ID_V2, 2),
            2 => (SCHEMA_ID_V2, 4),
            SCHEMA_VERSION_CURRENT => (SCHEMA_ID_CURRENT, 4),
            _ => return Ok(None),
        };
        let valid_meta: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE type='table' AND name='_schema_meta')
                AND NOT EXISTS (SELECT 1 FROM sqlite_schema WHERE type='trigger' AND tbl_name='_schema_meta')
                AND count(*) = ?1 AND count(CASE WHEN hidden=0 AND dflt_value IS NULL AND (
                    (cid=0 AND name='schema_id' AND type='TEXT' AND pk=1 AND \"notnull\"=1) OR
                    (cid=1 AND name='applied_at' AND type='INTEGER' AND pk=0 AND \"notnull\"=1) OR
                    (cid=2 AND name='created_app_version' AND type='TEXT' AND pk=0 AND \"notnull\"=0) OR
                    (cid=3 AND name='last_compatible_app_version' AND type='TEXT' AND pk=0 AND \"notnull\"=0)
                ) THEN 1 END) = ?1 FROM pragma_table_xinfo('_schema_meta')",
            [columns],
            |r| r.get(0),
        )?;
        if !valid_meta {
            return Ok(None);
        }
        let marked: bool = conn.query_row(
            "SELECT count(*) = 1 AND count(CASE WHEN schema_id COLLATE BINARY = ?1
               AND typeof(applied_at) = 'integer' AND applied_at >= 0 THEN 1 END) = 1 FROM _schema_meta",
            [schema_id],
            |r| r.get(0),
        )?;
        if !marked || !Self::has_v2_capabilities(conn)? {
            return Ok(None);
        }
        // A missing v3 receipt table must never be recreated: that loses replay
        // protection. V2 must not have a colliding table, view, index or trigger.
        let valid_receipts: bool = conn.query_row(
            "SELECT count(*) = ?1 AND count(CASE WHEN type='table'
                 AND replace(sql, char(13), '') = replace(?2, char(13), '') THEN 1 END) = ?1
             FROM sqlite_schema WHERE name='command_idempotency' COLLATE NOCASE
                OR tbl_name='command_idempotency' COLLATE NOCASE",
            rusqlite::params![
                version == SCHEMA_VERSION_CURRENT,
                Self::receipt_table_sql()?
            ],
            |r| r.get(0),
        )?;
        if !valid_receipts {
            return Ok(None);
        }
        if version == 0 {
            return Ok(Some(SchemaMetadata::OriginalV2));
        }

        let last: Option<String> = conn.query_row(
            "SELECT CASE WHEN
                (created_app_version IS NULL OR
                 (typeof(created_app_version) = 'text' AND length(created_app_version) BETWEEN 1 AND 256))
                AND typeof(last_compatible_app_version) = 'text'
                AND length(last_compatible_app_version) BETWEEN 1 AND 256
             THEN last_compatible_app_version END FROM _schema_meta",
            [],
            |r| r.get(0),
        )?;
        Ok(last.map(|last| {
            if version == SCHEMA_VERSION_CURRENT {
                SchemaMetadata::Current(last)
            } else {
                SchemaMetadata::VersionedV2
            }
        }))
    }

    /// Reject intermediate development shapes that reused the v2 marker.
    fn has_v2_capabilities(conn: &Connection) -> rusqlite::Result<bool> {
        conn.query_row(
            "WITH required_columns(table_name, column_name) AS (VALUES
                 ('users','pin_verifier'), ('settings','shop_name'), ('drafts','form_type'),
                 ('customers','opening_balance_paise'), ('vendors','opening_balance_paise'),
                 ('customer_payments','amount_paise'), ('vendor_payments','reversed_at'),
                 ('sales','paid_amount'), ('sale_payments','amount_paise'),
                 ('sale_returns','refund_total_paise'), ('sale_return_payments','amount_paise'),
                 ('day_close','reopened_at'), ('stock_balances','qty'),
                 ('units','dimension_class'), ('item_groups','stock_unit_id'), ('items','combination_key'),
                 ('stock_movements','basis_unit_id'), ('purchases','source_draft_id'),
                 ('purchases','receipt_kind'), ('purchase_items','cost_known'),
                 ('sale_items','rate_milli_paise'), ('sale_items','net_paise'),
                 ('sale_return_lines','refund_total_paise'), ('sale_price_edits','after_rate_milli')
             ), required_triggers(table_name, trigger_name) AS (VALUES
                 ('stock_movements','stock_movements_ai'), ('stock_movements','stock_movements_bu'),
                 ('stock_movements','stock_movements_bd'), ('purchase_items','purchase_items_physical_bu'),
                 ('purchase_items','purchase_items_completed_bu'), ('purchase_items','purchase_items_bd'),
                 ('sales','sales_finalize_bu'), ('sales','sales_final_bi'),
                 ('sales','sales_final_bu'), ('sales','sales_final_bd'),
                 ('sale_items','sale_items_final_bi'), ('sale_items','sale_items_final_bu'),
                 ('sale_items','sale_items_final_bd'), ('sale_return_lines','sale_return_lines_bu'),
                 ('sale_return_lines','sale_return_lines_bd'), ('sale_price_edits','sale_price_edits_bu'),
                 ('sale_price_edits','sale_price_edits_bd')
             )
             SELECT NOT EXISTS (
                 SELECT 1 FROM required_columns r WHERE NOT EXISTS (
                     SELECT 1 FROM sqlite_schema s JOIN pragma_table_info(s.name) c
                      WHERE s.type = 'table' AND s.name = r.table_name AND c.name = r.column_name
                        AND (c.name <> 'source_draft_id' OR (c.type = 'INTEGER' AND c.\"notnull\" = 0))
                 )
             ) AND NOT EXISTS (
                 SELECT 1 FROM required_triggers r WHERE NOT EXISTS (
                     SELECT 1 FROM sqlite_schema
                      WHERE type = 'trigger' AND tbl_name = r.table_name AND name = r.trigger_name
                 )
             ) AND EXISTS (
                 SELECT 1 FROM pragma_index_list('purchases') i WHERE i.\"unique\" = 1 AND i.partial = 0
                   AND (SELECT count(*) FROM pragma_index_info(i.name)) = 1
                   AND EXISTS (SELECT 1 FROM pragma_index_info(i.name) WHERE name = 'source_draft_id')
             )",
            [],
            |r| r.get(0),
        )
    }

    /// A backup must pass the same integrity checks as a database we can open.
    pub(crate) fn check_integrity(conn: &Connection) -> rusqlite::Result<()> {
        let integrity: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if integrity != "ok" || conn.prepare("PRAGMA foreign_key_check")?.exists([])? {
            return Err(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT),
                Some("database integrity check failed; database left untouched".into()),
            ));
        }
        Ok(())
    }

    fn prepare_existing_database(conn: &Connection) -> rusqlite::Result<()> {
        // Read and stamp on one snapshot. A concurrent writer must not let
        // a stale compatibility decision authorize the metadata write.
        let tx = Transaction::new_unchecked(conn, TransactionBehavior::Deferred)?;
        let meta = Self::read_schema_metadata(&tx)?.ok_or_else(unknown_schema_error)?;
        Self::check_integrity(&tx)?;
        if let SchemaMetadata::Current(last) = meta {
            if last != APP_VERSION {
                tx.execute(
                    "UPDATE _schema_meta SET last_compatible_app_version = ?1",
                    [APP_VERSION],
                )?;
            }
            return tx.commit();
        }
        if matches!(meta, SchemaMetadata::OriginalV2) {
            // The old v2 marker did not record the creating binary.
            tx.execute_batch(
                "ALTER TABLE _schema_meta ADD COLUMN created_app_version TEXT;
                 ALTER TABLE _schema_meta ADD COLUMN last_compatible_app_version TEXT;",
            )?;
        }
        tx.execute(Self::receipt_table_sql()?, [])?;
        tx.execute(
            "UPDATE _schema_meta SET schema_id = ?1, last_compatible_app_version = ?2",
            [SCHEMA_ID_CURRENT, APP_VERSION],
        )?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION_CURRENT)?;
        if !matches!(Self::read_schema_metadata(&tx)?, Some(SchemaMetadata::Current(last)) if last == APP_VERSION)
        {
            return Err(unknown_schema_error());
        }
        tx.commit()
    }

    /// Open an in-memory SQLCipher database for unit tests.
    /// Ponytail: no cfg gate — integration tests in src-tauri/tests/ are a
    /// separate crate where cfg(test) is never set. Method is never called
    /// from production code, so harmless to expose.
    ///
    /// This is the explicit-new in-memory initializer: an in-memory database
    /// is always empty, so it always takes the creation path. There is no
    /// wipe branch — there is nothing pre-existing to wipe.
    pub fn open_in_memory() -> Result<Self, rusqlite::Error> {
        let conn = Connection::open_in_memory()?;
        let dek = [0x42u8; 32];
        Self::apply_key_and_cipher(&conn, &dek)?;
        Self::finish_new_database(&conn)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;\
             PRAGMA busy_timeout = 5000;\
             PRAGMA foreign_keys = ON;",
        )?;
        Ok(Self {
            conn: Mutex::new(conn),
            dek: Zeroizing::new(dek),
        })
    }

    /// Count user-defined tables for transaction logging.
    fn user_table_count(conn: &Connection) -> Result<i64, rusqlite::Error> {
        conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master \
             WHERE type='table' AND name NOT LIKE 'sqlite_%'",
            [],
            |r| r.get(0),
        )
    }

    /// Run a closure inside a deferred transaction (`BEGIN … COMMIT`).
    pub fn with_conn<F, R, E>(&self, f: F) -> Result<R, E>
    where
        F: FnOnce(&Connection) -> Result<R, E>,
        E: From<rusqlite::Error>,
    {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let cid = crate::obs::correlation_id();
        let tables = Self::user_table_count(&conn).unwrap_or(-1);
        log::info!("[DB] BEGIN cid={cid} tables={tables}");
        conn.execute("BEGIN", []).map_err(E::from)?;
        match f(&conn) {
            Ok(val) => {
                // A failed COMMIT leaves the transaction open on this
                // process-wide connection — every later BEGIN would then fail
                // with "cannot start a transaction within a transaction".
                if let Err(e) = conn.execute("COMMIT", []) {
                    log::error!("[DB] COMMIT failed cid={cid}: {e}");
                    let _ = conn.execute("ROLLBACK", []);
                    return Err(E::from(e));
                }
                log::info!("[DB] COMMIT cid={cid} tables={tables}");
                Ok(val)
            }
            Err(e) => {
                if let Err(rb_err) = conn.execute("ROLLBACK", []) {
                    log::error!("[DB] ROLLBACK failed cid={cid}: {rb_err}");
                } else {
                    log::warn!("[DB] ROLLBACK cid={cid} tables={tables}");
                }
                Err(e)
            }
        }
    }

    /// Run a closure inside an immediate transaction (`BEGIN IMMEDIATE …`).
    pub fn with_conn_immediate<F, R, E>(&self, f: F) -> Result<R, E>
    where
        F: FnOnce(&Connection) -> Result<R, E>,
        E: From<rusqlite::Error>,
    {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let cid = crate::obs::correlation_id();
        let tables = Self::user_table_count(&conn).unwrap_or(-1);
        log::info!("[DB] BEGIN IMMEDIATE cid={cid} tables={tables}");
        conn.execute("BEGIN IMMEDIATE", []).map_err(E::from)?;
        match f(&conn) {
            Ok(val) => {
                if let Err(e) = conn.execute("COMMIT", []) {
                    log::error!("[DB] COMMIT (immediate) failed cid={cid}: {e}");
                    let _ = conn.execute("ROLLBACK", []);
                    return Err(E::from(e));
                }
                log::info!("[DB] COMMIT cid={cid} tables={tables}");
                Ok(val)
            }
            Err(e) => {
                if let Err(rb_err) = conn.execute("ROLLBACK", []) {
                    log::error!("[DB] ROLLBACK (immediate) failed cid={cid}: {rb_err}");
                } else {
                    log::warn!("[DB] ROLLBACK (immediate) cid={cid} tables={tables}");
                }
                Err(e)
            }
        }
    }

    /// Raw read access — gives the closure a `&Connection` without
    /// transaction wrapping. Slice-B compatibility alias.
    pub fn with_raw<F, R>(&self, f: F) -> R
    where
        F: FnOnce(&Connection) -> R,
    {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        f(&conn)
    }

    /// Write with `BEGIN IMMEDIATE`. Gives the closure a `&Connection`
    /// inside a transaction that is committed on `Ok` or rolled back on `Err`.
    /// Slice-B compatibility alias.
    pub fn with_tx<F, R, E>(&self, f: F) -> Result<R, E>
    where
        F: FnOnce(&Connection) -> Result<R, E>,
        E: From<rusqlite::Error>,
    {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let cid = crate::obs::correlation_id();
        let tables = Self::user_table_count(&conn).unwrap_or(-1);
        log::info!("[DB] BEGIN IMMEDIATE cid={cid} tables={tables}");
        conn.execute("BEGIN IMMEDIATE", [])?;
        match f(&conn) {
            Ok(val) => {
                if let Err(e) = conn.execute("COMMIT", []) {
                    log::error!("[DB] COMMIT (tx) failed cid={cid}: {e}");
                    let _ = conn.execute("ROLLBACK", []);
                    return Err(E::from(e));
                }
                log::info!("[DB] COMMIT cid={cid} tables={tables}");
                Ok(val)
            }
            Err(e) => {
                if let Err(rb_err) = conn.execute("ROLLBACK", []) {
                    log::error!("[DB] ROLLBACK (tx) failed cid={cid}: {rb_err}");
                } else {
                    log::warn!("[DB] ROLLBACK (tx) cid={cid} tables={tables}");
                }
                Err(e)
            }
        }
    }

    /// Return a reference to the DEK (still inside `Zeroizing` — caller
    /// receives `&[u8; 32]`).
    pub fn dek(&self) -> &[u8; 32] {
        &self.dek
    }

    /// Create a SQLCipher backup into `dest` via `VACUUM INTO`.
    ///
    /// Single quotes in the destination path are escaped.
    pub fn backup_to(&self, dest: &Path) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let escaped = dest.to_string_lossy().replace('\'', "''");
        conn.execute_batch(&format!("VACUUM INTO '{escaped}';"))
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        // AFT (zeroize crate) handles zeroize on its own Drop, but we are
        // explicit here for clarity.
        self.dek.zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    /// Reproduce `first_launch_setup`'s INSERT statements against production
    /// SQLCipher (raw-hex key + cipher_compatibility=4 + cipher_page_size=4096).
    ///
    /// If this fails, the failure message is the reason first-launch setup
    /// errors out on the wizard's final step.
    #[test]
    fn first_launch_setup_inserts_against_prod_cipher() {
        let db = Db::open_in_memory().expect("Db::open_in_memory should open with prod cipher");

        // Exact pattern from recovery.rs::first_launch_setup:
        db.with_conn::<_, _, rusqlite::Error>(|c| {
            c.execute(
                "INSERT OR IGNORE INTO users \
                 (name, role, pin_salt, pin_verifier, pin_length, is_active, created_at, updated_at) \
                 VALUES (?1, 'owner', ?2, ?3, 6, 1, 0, 0)",
                params!["Owner", &[0u8; 16][..], &[0u8; 32][..]],
            )?;
            c.execute(
                "INSERT OR REPLACE INTO settings (id, shop_name, address, phone, created_at, updated_at) \
                 VALUES (1, 'Test Shop', 'Test Address', 'Test Phone', 0, 0)",
                [],
            )?;
            c.execute(
                "INSERT INTO locations (name, zone, is_default, is_active, created_at, updated_at) \
                 VALUES ('Shop', NULL, 1, 1, 0, 0), ('Godown', NULL, 0, 1, 0, 0)",
                [],
            )?;

            // Verify we can read them back.
            let shop_name: String = c.query_row(
                "SELECT shop_name FROM settings WHERE id = 1",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(shop_name, "Test Shop");

            let owner: String = c.query_row(
                "SELECT name FROM users WHERE role = 'owner' AND is_active = 1",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(owner, "Owner");

            Ok(())
        })
        .expect("first_launch_setup INSERTs should succeed against prod cipher");
    }
    /// Fresh databases keep independent Close Day drafts per calendar day.
    #[test]
    fn drafts_accept_per_day_close_keys() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn::<_, _, rusqlite::Error>(|c| {
            c.execute(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, is_active, created_at, updated_at) \
                 VALUES ('Owner', 'owner', x'00', x'00', 6, 1, 0, 0)",
                [],
            )?;
            let insert = "INSERT INTO drafts (user_id, form_type, data_json, created_at, updated_at) VALUES (1, ?1, '{}', 0, 0)";
            c.execute(insert, ["day_close:2026-09-20"])?;
            assert!(c.execute(insert, ["bogus"]).is_err());

            c.execute(insert, ["day_close:2026-09-21"])?;
            assert!(c.execute(insert, ["day_close:2026-09-20"]).is_err());
            Ok(())
        })
        .unwrap();
    }

    /// Fail-closed core (B0, backup-recovery plan §5): a non-empty database
    /// without the known schema baseline is REFUSED, never wiped. Every byte
    /// — the file and its `-wal`/`-shm` siblings — survives, and no `.bak`,
    /// `.prev` or `.pre-wipe` file is created next to it.
    #[test]
    fn unknown_nonempty_schema_is_refused_and_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mystery.db");
        let dek = [0x11u8; 32];

        // A keyed database with real tables but no baseline marker: the shape
        // an unknown, foreign or corrupt install has.
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            let key_hex = hex::encode(dek);
            conn.execute_batch(&format!("PRAGMA key = \"x'{key_hex}'\";"))
                .unwrap();
            conn.execute_batch(
                "PRAGMA cipher_compatibility = 4;\
                 PRAGMA cipher_page_size = 4096;",
            )
            .unwrap();
            // Sanity: the key took — a wrong key must fail, the right key
            // must read.
            assert!(conn
                .query_row("SELECT count(*) FROM sqlite_master", [], |r| {
                    r.get::<_, i64>(0)
                })
                .is_ok());
            // The file itself must NOT be plaintext SQLite: if the key never
            // took, this fixture proves nothing.
            drop(conn);
            let head = std::fs::read(&path).unwrap();
            assert!(
                !head.starts_with(b"SQLite format 3\0"),
                "fixture must be SQLCipher-encrypted, not plaintext"
            );
            let conn = rusqlite::Connection::open(&path).unwrap();
            let key_hex = hex::encode(dek);
            conn.execute_batch(&format!("PRAGMA key = \"x'{key_hex}'\";"))
                .unwrap();
            conn.execute_batch(
                "PRAGMA cipher_compatibility = 4;\
                 PRAGMA cipher_page_size = 4096;",
            )
            .unwrap();
            conn.execute_batch(
                "CREATE TABLE ledger (id INTEGER PRIMARY KEY, note TEXT);\
                 INSERT INTO ledger (note) VALUES ('shop ledger 2019-2024');",
            )
            .unwrap();
            // Leave WAL siblings behind so the test proves they survive too.
            conn.execute_batch("PRAGMA journal_mode = WAL;").unwrap();
            conn.execute_batch("INSERT INTO ledger (note) VALUES ('uncheckpointed');")
                .unwrap();
        }
        let before: Vec<(std::path::PathBuf, Vec<u8>)> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| {
                let p = e.unwrap().path();
                (p.clone(), std::fs::read(&p).unwrap())
            })
            .collect();
        assert!(!before.is_empty());

        let err = Db::open(&path, &dek).expect_err("unknown schema must be refused");
        let msg = err.to_string();
        assert!(
            msg.contains("unknown or unsupported database schema"),
            "stable refusal, got: {msg}"
        );

        let after: Vec<(std::path::PathBuf, Vec<u8>)> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| {
                let p = e.unwrap().path();
                (p.clone(), std::fs::read(&p).unwrap())
            })
            .collect();
        assert_eq!(before, after, "every byte must survive the refusal");

        // Same verdict through the strict opener the staged restore will use.
        let err = Db::open_existing(&path, &dek).expect_err("open_existing must refuse too");
        assert!(
            err.to_string()
                .contains("unknown or unsupported database schema"),
            "got: {err}"
        );
        let again: Vec<(std::path::PathBuf, Vec<u8>)> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| {
                let p = e.unwrap().path();
                (p.clone(), std::fs::read(&p).unwrap())
            })
            .collect();
        assert_eq!(before, again);
    }

    #[test]
    fn schema_id_mismatch_is_refused_without_checkpointing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("previous.db");
        let wal = dir.path().join("previous.db-wal");
        let dek = [0x55; 32];
        {
            let conn = Connection::open(&path).unwrap();
            Db::apply_key_and_cipher(&conn, &dek).unwrap();
            conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)
                .unwrap();
            conn.execute_batch(
                "CREATE TABLE _schema_meta (schema_id TEXT NOT NULL PRIMARY KEY, applied_at INTEGER NOT NULL);
                 CREATE TABLE ledger (entry TEXT); PRAGMA journal_mode = WAL;
                 INSERT INTO _schema_meta VALUES ('schema_final/v1', 0);
                 INSERT INTO ledger VALUES ('keep this data');",
            ).unwrap();
        }
        let before = std::fs::read(&path).unwrap();
        let wal_before = std::fs::read(&wal).unwrap();
        assert!(!wal_before.is_empty());
        for open in [Db::open, Db::open_existing] {
            let err = open(&path, &dek).unwrap_err().to_string();
            assert!(
                err.contains(&format!("Expected {SCHEMA_ID_CURRENT}")),
                "{err}"
            );
            assert!(err.contains(SCHEMA_ID_V2), "{err}");
            assert!(err.contains("restore a compatible backup"), "{err}");
            assert_eq!(std::fs::read(&path).unwrap(), before);
            assert_eq!(std::fs::read(&wal).unwrap(), wal_before);
        }
    }

    /// A file that exists but holds no tables is not a new install: it is a
    /// torn creation or a placed file. Both openers fail closed on it.
    #[test]
    fn preexisting_empty_file_is_refused_not_initialized() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("empty.db");
        std::fs::write(&path, b"").unwrap();
        let dek = [0x22u8; 32];

        assert!(Db::open(&path, &dek).is_err());
        assert!(Db::open_existing(&path, &dek).is_err());
        assert_eq!(
            std::fs::read(&path).unwrap().len(),
            0,
            "the empty file must be left alone"
        );
    }

    /// The explicit creation path still works: absent file in, marked schema
    /// out. `open` on an absent path keeps its legacy creation behavior.
    #[test]
    fn create_new_and_open_on_absent_path_bootstrap_schema() {
        let dir = tempfile::tempdir().unwrap();
        let dek = [0x33u8; 32];

        let fresh = dir.path().join("fresh.db");
        Db::create_new(&fresh, &dek).expect("create_new on an absent path");
        assert!(Db::open_existing(&fresh, &dek).is_ok());
        assert!(Db::open(&fresh, &dek).is_ok());

        let legacy = dir.path().join("legacy-open.db");
        Db::open(&legacy, &dek).expect("open on an absent path still creates");
        assert!(Db::open_existing(&legacy, &dek).is_ok());
    }

    /// `create_new` never overwrites: a file with data in it is refused and
    /// preserved, even when the key is right.
    #[test]
    fn create_new_refuses_over_nonempty_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shop.db");
        let dek = [0x44u8; 32];
        Db::create_new(&path, &dek).expect("first creation");
        let before = std::fs::read(&path).unwrap();

        let err = Db::create_new(&path, &dek).expect_err("second creation must refuse");
        assert!(err.to_string().contains("refusing to create"), "got: {err}");
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
}
