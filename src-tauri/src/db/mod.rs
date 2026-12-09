//! Database layer — SQLCipher connection management with zeroize-on-drop DEK.

pub mod keywrap;
pub mod list;
pub mod migrations;
mod file_identity;

pub(crate) use file_identity::FileIdentity;

/// Canonical final schema for a fresh database — the only schema the binary
/// embeds, and the one every install actually has. It *replaced* the older
/// `schema.sql` + migrations 001–009 chain rather than absorbing it: several
/// columns were renamed on the way (`sale_number`→`no`, `total_paise`→`total`,
/// `paid_paise`→`paid_amount`) and `sales.status` changed values entirely.
/// Those superseded files (`schema.sql`, `schema_v{1,2,4}.sql`) have been
/// deleted — they are in git history and `docs/schema-archive/legacy/` — so
/// this is now the one file that claims to be the schema.
/// A schema change belongs here plus an `M-INLINE-NNN` catch-up in
/// [`Db::run_inline_migrations`].
pub(crate) const SCHEMA_FINAL: &str = include_str!("schema_final.sql");

/// Identity of the one schema this binary knows how to open.
///
/// This is the seed of the PKB2 `schema_id` registry (`docs/backup-recovery/PLAN.md`
/// §2): future schema generations register here as additional known IDs.
/// Today exactly one ID is known. A database that does not carry the current
/// baseline marker is NOT guessed, migrated, or wiped — [`Db::open`] and
/// [`Db::open_existing`] refuse it with a stable error and leave every byte
/// in place.
pub const SCHEMA_ID_CURRENT: &str = "schema_final/v1";

/// Return `true` for a schema ID this binary knows how to open.
///
/// Only [`SCHEMA_ID_CURRENT`] today. A future generation adds its ID here
/// when its migrations land — never by inferring an unknown file.
pub fn is_supported_schema_id(id: &str) -> bool {
    id == SCHEMA_ID_CURRENT
}

/// Stable refusal when the file at `path` exists but carries no known schema
/// baseline. The database — and its `-wal`/`-shm` siblings — are left
/// untouched. Free of paths and SQL text: it crosses the IPC boundary inside
/// `AppError::Db`, whose user message is generic.
fn unknown_schema_error() -> rusqlite::Error {
    rusqlite::Error::InvalidParameterName(
        "unknown or unsupported database schema; database left untouched".into(),
    )
}

use std::path::Path;
use std::sync::Mutex;

use rusqlite::Connection;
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
        let existed = path.exists();
        let conn = Connection::open(path)?;

        Self::apply_key_and_cipher(&conn, dek)?;

        if Self::is_fresh_database(&conn)? {
            if !existed {
                // The file did not exist before this call created it: there is
                // no data to destroy, so schema-apply here is creation.
                Self::finish_new_database(&conn)?;
            } else {
                // A file that exists but holds no tables is a torn creation or
                // a placed file — not a new install. Fail closed; the file is
                // left exactly as it was.
                return Err(rusqlite::Error::InvalidParameterName(
                    "database file exists but holds no schema; refusing to initialize — \
                     move it aside or delete it explicitly, then set up again"
                        .into(),
                ));
            }
        } else if !Self::has_final_schema(&conn)? {
            // Non-empty database without the known baseline: unknown, foreign,
            // or corrupt. Refuse with a stable error. Every byte stays —
            // including `-wal`/`-shm` — and nothing is copied aside either.
            return Err(unknown_schema_error());
        } else {
            Self::finish_known_database(&conn)?;
        }

        Self::apply_runtime_pragmas(&conn)?;

        Ok(Self {
            conn: Mutex::new(conn),
            dek: Zeroizing::new(*dek),
        })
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
        // A concurrent creator may have won the race between the check and the
        // open: only an empty database may be initialized here.
        if !Self::is_fresh_database(&conn)? {
            return Err(rusqlite::Error::InvalidParameterName(
                "refusing to create a new database over an existing file".into(),
            ));
        }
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
        let conn = Connection::open(path)?;
        Self::apply_key_and_cipher(&conn, dek)?;
        if Self::is_fresh_database(&conn)? {
            return Err(rusqlite::Error::InvalidParameterName(
                "database file holds no schema; refusing to initialize an existing path — \
                 create it explicitly instead"
                    .into(),
            ));
        }
        if !Self::has_final_schema(&conn)? {
            return Err(unknown_schema_error());
        }
        Self::finish_known_database(&conn)?;
        Self::apply_runtime_pragmas(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            dek: Zeroizing::new(*dek),
        })
    }

    /// Apply the SQLCipher key and cipher settings. Reads nothing and writes
    /// nothing — safe to run before the schema decision.
    fn apply_key_and_cipher(conn: &Connection, dek: &[u8; 32]) -> Result<(), rusqlite::Error> {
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

    /// Bootstrap a proven-empty database: final schema, baseline marker,
    /// inline migrations, integrity check.
    fn finish_new_database(conn: &Connection) -> Result<(), rusqlite::Error> {
        conn.execute_batch(SCHEMA_FINAL)?;
        Self::finish_known_database(conn)
    }

    /// Bring a database that carries the known baseline marker up to date:
    /// marker table, integrity check, inline migrations.
    fn finish_known_database(conn: &Connection) -> Result<(), rusqlite::Error> {
        // Marker table so tooling can recognise a schema_final-bootstrapped DB.
        conn.execute_batch("CREATE TABLE IF NOT EXISTS _schema_final_applied (dummy INTEGER)")?;
        conn.execute_batch("ANALYZE;")?;

        Self::run_inline_migrations(conn)?;
        Ok(())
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
              PRAGMA cache_size = -64000;\
              PRAGMA mmap_size = 268435456;\
              PRAGMA temp_store = MEMORY;\
              PRAGMA synchronous = FULL;\
              PRAGMA auto_vacuum = INCREMENTAL;\
              PRAGMA secure_delete = OFF;",
        )?;
        Ok(())
    }

    /// Apply every inline (`M-INLINE-NNN`) migration to `conn`.
    ///
    /// Shared by [`Db::open`] and [`Db::open_in_memory`] so tests run against
    /// the same schema a real installation has. Every migration is idempotent.
    ///
    /// A table rebuild here MUST name its columns on both sides of the copy.
    /// `INSERT INTO t_new SELECT * FROM t` reads the live table, which an
    /// earlier migration in this same chain may already have widened — the
    /// count then mismatches, `Db::open` returns Err, and the shop's app never
    /// opens its database again.
    fn run_inline_migrations(conn: &Connection) -> rusqlite::Result<()> {
        // The older sale_items rebuilds copy live IDs but not deleted IDs.
        let original_sale_items_seq: Option<i64> = conn.query_row(
            "SELECT max(seq) FROM sqlite_sequence WHERE name = 'sale_items'",
            [],
            |r| r.get(0),
        )?;

        // -- Inline migrations for marker-DBs --------------------------------
        // Marker-DBs keep their old column constraints, so targeted ALTERs
        // bring them forward. Each migration must be idempotent (safe to
        // re-run on already-migrated DBs).
        //
        // M-INLINE-001: make purchases.vendor_id nullable so opening-stock
        // entries can omit a vendor.
        {
            let notnull: i64 = conn
                .query_row(
                    "SELECT NOT NULL as notnull FROM pragma_table_info('purchases') WHERE name='vendor_id'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            if notnull == 1 {
                conn.execute_batch("ALTER TABLE purchases ALTER COLUMN vendor_id DROP NOT NULL")?;
            }
        }

        // M-INLINE-002: relax printer_mappings CHECK constraint to allow
        // label printers without explicit dimensions (per-item stock size
        // is authoritative).
        {
            let has_strict: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM sqlite_schema WHERE name = 'printer_mappings' AND sql NOT LIKE '%label_width_mm IS NULL AND label_height_mm IS NULL AND paper_size IS NULL%'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if has_strict {
                conn.execute_batch(
                    "CREATE TABLE printer_mappings_new (\
                       id INTEGER PRIMARY KEY AUTOINCREMENT,\
                       printer_id INTEGER NOT NULL UNIQUE REFERENCES printers(id) ON DELETE CASCADE,\
                       label_width_mm INTEGER,\
                       label_height_mm INTEGER,\
                       paper_size TEXT \
                         CHECK(paper_size IN ('thermal-58mm','thermal-80mm','A4','A5') OR paper_size IS NULL),\
                       created_at INTEGER NOT NULL,\
                       updated_at INTEGER NOT NULL,\
                       CHECK (\
                         (label_width_mm IS NOT NULL AND label_height_mm IS NOT NULL AND paper_size IS NULL) OR\
                         (paper_size IS NOT NULL AND label_width_mm IS NULL AND label_height_mm IS NULL) OR\
                         (label_width_mm IS NULL AND label_height_mm IS NULL AND paper_size IS NULL)\
                       )\
                     );\
                     INSERT INTO printer_mappings_new \
                         (id, printer_id, label_width_mm, label_height_mm, paper_size, created_at, updated_at)\
                       SELECT id, printer_id, label_width_mm, label_height_mm, paper_size, created_at, updated_at \
                       FROM printer_mappings;\
                     DROP TABLE IF EXISTS printer_mappings;\
                     ALTER TABLE printer_mappings_new RENAME TO printer_mappings;",
                )?;
            }
        }

        // M-INLINE-003: add `formulas` table for custom shade mixes (ADR-011).
        // CREATE TABLE IF NOT EXISTS is a no-op when the table already exists.
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS formulas (\
               id                  INTEGER PRIMARY KEY AUTOINCREMENT,\
               id_code             TEXT    NOT NULL UNIQUE,\
               name                TEXT,\
               with_base           INTEGER NOT NULL DEFAULT 0 CHECK(with_base IN (0,1)),\
               base_item_id        INTEGER REFERENCES items(id) ON DELETE SET NULL,\
               retail_price_paise  INTEGER NOT NULL CHECK(retail_price_paise >= 0),\
               is_active           INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),\
               created_at          TEXT    NOT NULL DEFAULT (datetime('now','localtime')),\
               created_by          INTEGER REFERENCES users(id) ON DELETE NO ACTION\
             );\
             CREATE INDEX IF NOT EXISTS idx_formulas_id_code ON formulas(id_code);\
             CREATE INDEX IF NOT EXISTS idx_formulas_is_active ON formulas(is_active);",
        )?;

        // M-INLINE-004: rebuild `sale_items` to make item_id nullable and add
        // `kind` / `formula_id` / polymorphic CHECK (ADR-011). Idempotent —
        // skipped when the new `kind` column is already present.
        {
            let has_kind: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM pragma_table_info('sale_items') WHERE name = 'kind'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !has_kind {
                // Determine recovery state — a previous failed migration may have
                // left the tables in any combination of renamed/partial states.
                let table_exists = |name: &str| -> bool {
                    conn.query_row(
                        &format!(
                            "SELECT COUNT(*) > 0 FROM sqlite_master \
                             WHERE type='table' AND name='{name}'"
                        ),
                        [],
                        |r| r.get::<_, bool>(0),
                    )
                    .unwrap_or(false)
                };

                let sale_items_exists = table_exists("sale_items");
                let sale_items_old_exists = table_exists("sale_items_old");

                // Clean up any leftover partial new table from a previous failed run.
                conn.execute_batch("DROP TABLE IF EXISTS sale_items_new;")?;

                // Rename the current live table to _old (skip if already done by a
                // previous failed run that stalled after the rename).
                if sale_items_exists {
                    conn.execute_batch("ALTER TABLE sale_items RENAME TO sale_items_old;")?;
                }
                // At this point sale_items_old exists (either was already there or
                // we just renamed it). If neither existed, we'll create an empty table.

                // Create the new table with the correct final schema.
                conn.execute_batch(
                    "CREATE TABLE sale_items_new (\
                       id            INTEGER PRIMARY KEY AUTOINCREMENT,\
                       sale_id       INTEGER NOT NULL REFERENCES sales(id) ON DELETE NO ACTION,\
                       kind          TEXT    NOT NULL DEFAULT 'item' CHECK(kind IN ('item','formula')),\
                       item_id       INTEGER REFERENCES items(id) ON DELETE NO ACTION,\
                       formula_id    INTEGER REFERENCES formulas(id) ON DELETE NO ACTION,\
                       qty           REAL NOT NULL CHECK(qty > 0),\
                       price         INTEGER NOT NULL CHECK(price >= 0),\
                        unit_type     TEXT    NOT NULL DEFAULT 'pcs' CHECK(unit_type IN ('pcs','mtr','kg')),\
                        line_discount INTEGER NOT NULL DEFAULT 0,\
                        shade_note    TEXT,\
                        line_order    INTEGER NOT NULL DEFAULT 0,\
                        created_at    TEXT    NOT NULL DEFAULT (datetime('now','localtime')),\
                        created_by    INTEGER REFERENCES users(id) ON DELETE NO ACTION,\
                        CHECK ((item_id IS NOT NULL AND formula_id IS NULL)\
                            OR (item_id IS NULL     AND formula_id IS NOT NULL))\
                      );",
                )?;

                // Copy data if a source table exists (either the original or the
                // one left by a previous failed migration attempt).
                if sale_items_exists || sale_items_old_exists {
                    // Defensively check which columns exist — early/dev builds used
                    // different names (unit_price_paise, unit_id, etc.).
                    let col_exists = |name: &str| -> bool {
                        conn.query_row(
                            &format!(
                                "SELECT COUNT(*) > 0 FROM pragma_table_info('sale_items_old') \
                                 WHERE name = '{name}'"
                            ),
                            [],
                            |r| r.get::<_, bool>(0),
                        )
                        .unwrap_or(false)
                    };

                    let has_sale_id = col_exists("sale_id");
                    let has_item_id = col_exists("item_id");
                    let has_price = col_exists("price");
                    let has_unit_type = col_exists("unit_type");
                    let has_discount = col_exists("line_discount");
                    let has_shade = col_exists("shade_note");
                    let has_order = col_exists("line_order");
                    let has_created_at = col_exists("created_at");
                    let has_created_by = col_exists("created_by");

                    if has_sale_id && has_item_id && has_price && has_unit_type {
                        let discount_expr = if has_discount { "line_discount" } else { "0" };
                        let shade_expr = if has_shade { "shade_note" } else { "NULL" };
                        let order_expr = if has_order { "line_order" } else { "0" };
                        let created_at_expr = if has_created_at {
                            "created_at"
                        } else {
                            "datetime('now','localtime')"
                        };
                        let created_by_expr = if has_created_by { "created_by" } else { "NULL" };

                        conn.execute_batch(&format!(
                            "INSERT INTO sale_items_new \
                               (sale_id, kind, item_id, formula_id, qty, price, unit_type, \
                                line_discount, shade_note, line_order, created_at, created_by) \
                             SELECT sale_id, 'item', item_id, NULL, qty, price, unit_type, \
                                    {discount_expr}, {shade_expr}, {order_expr}, \
                                    {created_at_expr}, {created_by_expr} \
                             FROM sale_items_old;"
                        ))?;
                    } else {
                        log::warn!(
                            "db: M-INLINE-004 skipped data copy — \
                             sale_items_old has incompatible schema \
                             (sale_id={has_sale_id}, item_id={has_item_id}, \
                              price={has_price}, unit_type={has_unit_type})"
                        );
                    }

                    conn.execute_batch("DROP TABLE IF EXISTS sale_items_old;")?;
                }

                conn.execute_batch(
                    "ALTER TABLE sale_items_new RENAME TO sale_items;\
                     CREATE INDEX IF NOT EXISTS idx_sale_items_formula_id ON sale_items(formula_id);",
                )?;
            }
        }

        // M-INLINE-005: add `base_item_id` column to `formulas` table so formulas
        // with_base=1 can link to an inventory item for automatic stock deduction.
        {
            let has_base_item: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM pragma_table_info('formulas') WHERE name = 'base_item_id'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !has_base_item {
                conn.execute_batch(
                    "ALTER TABLE formulas ADD COLUMN base_item_id INTEGER REFERENCES items(id) ON DELETE SET NULL;",
                )?;
            }
        }

        // M-INLINE-006: drafts table for autosave
        {
            let has_drafts = conn
                .prepare("PRAGMA table_info(drafts)")
                .and_then(|mut p| {
                    let mut rows = p.query([])?;
                    Ok(rows.next()?.is_some())
                })
                .unwrap_or(false);
            if !has_drafts {
                conn.execute_batch(
                    "CREATE TABLE IF NOT EXISTS drafts (
                id         INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE NO ACTION,
                form_type  TEXT    NOT NULL CHECK(form_type IN ('sale','purchase','return')),
                data_json  TEXT    NOT NULL DEFAULT '{}',
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                UNIQUE(user_id, form_type)
            );",
                )?;
            }
        }

        // M-INLINE-007: add print config columns to label_print_log
        {
            let columns: Vec<String> = conn
                .prepare("SELECT name FROM pragma_table_info('label_print_log')")?
                .query_map([], |r| r.get::<_, String>(0))?
                .filter_map(Result::ok)
                .collect();
            let mut batch = String::new();
            if !columns.contains(&"tspl_config".to_string()) {
                batch.push_str("ALTER TABLE label_print_log ADD COLUMN tspl_config TEXT;");
            }
            if !columns.contains(&"printer".to_string()) {
                batch.push_str("ALTER TABLE label_print_log ADD COLUMN printer TEXT;");
            }
            if !columns.contains(&"label_size".to_string()) {
                batch.push_str("ALTER TABLE label_print_log ADD COLUMN label_size TEXT;");
            }
            if !columns.contains(&"labels_per_row".to_string()) {
                batch.push_str("ALTER TABLE label_print_log ADD COLUMN labels_per_row INTEGER;");
            }
            if !batch.is_empty() {
                conn.execute_batch(&batch)?;
            }
        }

        // M-INLINE-008: add sell_unit_id and min_stock columns to items table
        {
            let has_sell_unit_id: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM pragma_table_info('items') WHERE name = 'sell_unit_id'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !has_sell_unit_id {
                conn.execute_batch(
                    "ALTER TABLE items ADD COLUMN sell_unit_id INTEGER REFERENCES sale_units(id) ON DELETE NO ACTION;",
                )?;
            }
            let has_min_stock: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM pragma_table_info('items') WHERE name = 'min_stock'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !has_min_stock {
                conn.execute_batch(
                    "ALTER TABLE items ADD COLUMN min_stock REAL NOT NULL DEFAULT 0;",
                )?;
            }
        }

        // M-INLINE-009: create sale_units, purchase_units, item_purchase_packaging
        // tables for the 3-unit system. Idempotent — skipped when tables already exist.
        {
            let has_sale_units: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='sale_units'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !has_sale_units {
                conn.execute_batch(
                    "CREATE TABLE sale_units (
                        id INTEGER PRIMARY KEY AUTOINCREMENT,
                        code TEXT NOT NULL UNIQUE,
                        label TEXT NOT NULL,
                        quantity_precision INTEGER NOT NULL DEFAULT 0,
                        is_active INTEGER NOT NULL DEFAULT 1,
                        created_at TEXT NOT NULL DEFAULT (datetime('now')),
                        updated_at TEXT NOT NULL DEFAULT (datetime('now'))
                     );
                     INSERT INTO sale_units (code, label, quantity_precision) VALUES
                        ('pcs', 'Pcs', 0),
                        ('mtr', 'Metre', 3),
                        ('kg', 'Kg', 3);",
                )?;
            }
        }
        {
            let has_purchase_units: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='purchase_units'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !has_purchase_units {
                conn.execute_batch(
                    "CREATE TABLE purchase_units (
                        id INTEGER PRIMARY KEY AUTOINCREMENT,
                        label TEXT NOT NULL UNIQUE,
                        is_active INTEGER NOT NULL DEFAULT 1,
                        created_at TEXT NOT NULL DEFAULT (datetime('now')),
                        updated_at TEXT NOT NULL DEFAULT (datetime('now'))
                     );
                     INSERT INTO purchase_units (label) VALUES
                        ('Carton'), ('Roll'), ('Sack'), ('Piece'), ('Box'), ('Bundle');",
                )?;
            }
        }
        {
            let has_ipp: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='item_purchase_packaging'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !has_ipp {
                conn.execute_batch(
                    "CREATE TABLE item_purchase_packaging (
                        id INTEGER PRIMARY KEY AUTOINCREMENT,
                        item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
                        purchase_unit_id INTEGER NOT NULL REFERENCES purchase_units(id),
                        qty_per_purchase_unit REAL NOT NULL DEFAULT 1.0,
                        created_at TEXT NOT NULL DEFAULT (datetime('now')),
                        updated_at TEXT NOT NULL DEFAULT (datetime('now')),
                        UNIQUE(item_id, purchase_unit_id)
                     );",
                )?;
            }
        }

        // M-INLINE-010: add `date` column to `sale_returns` for user-provided
        // logical return date (YYYY-MM-DD). Fresh DBs get it from schema_final.
        {
            let has_date: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM pragma_table_info('sale_returns') WHERE name = 'date'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !has_date {
                conn.execute_batch("ALTER TABLE sale_returns ADD COLUMN date TEXT;")?;
            }
            // Backfill from the epoch-ms `created_at`. Unconditional because
            // the original ALTER shipped without it: rows added before this
            // line existed still carry NULL, which renders as "—" in the list
            // and sorts INTEGER-before-TEXT against real 'YYYY-MM-DD' dates.
            conn.execute_batch(
                "UPDATE sale_returns \
                 SET date = date(created_at / 1000, 'unixepoch', 'localtime') \
                 WHERE date IS NULL;",
            )?;
        }

        // M-INLINE-011: add `shade_note` column to `sale_return_lines` so
        // return lines can carry the shade/formula note from the original sale.
        {
            let has_shade_note: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM pragma_table_info('sale_return_lines') WHERE name = 'shade_note'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !has_shade_note {
                conn.execute_batch("ALTER TABLE sale_return_lines ADD COLUMN shade_note TEXT;")?;
            }
        }

        // M-INLINE-012: add `notes` column to `vendors` so vendor notes
        // can be persisted instead of always returning None.
        {
            let has_notes: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM pragma_table_info('vendors') WHERE name = 'notes'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !has_notes {
                conn.execute_batch("ALTER TABLE vendors ADD COLUMN notes TEXT;")?;
            }
        }

        // M-INLINE-013: canonicalize min_stock, drop min_qty column.
        // backfill min_stock from min_qty where min_stock was still 0.
        {
            let has_min_qty: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM pragma_table_info('items') WHERE name = 'min_qty'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if has_min_qty {
                conn.execute_batch(
                    "UPDATE items SET min_stock = CAST(min_qty AS REAL) \
                     WHERE min_stock = 0 AND min_qty > 0; \
                     ALTER TABLE items DROP COLUMN min_qty;",
                )?;
            }
        }

        // M-INLINE-014: add `gstin` column to `settings` so GSTIN persists across restarts.
        {
            let has_gstin: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM pragma_table_info('settings') WHERE name = 'gstin'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !has_gstin {
                conn.execute_batch("ALTER TABLE settings ADD COLUMN gstin TEXT;")?;
            }
        }

        // M-INLINE-015: Recreate sales table to add 'fbill' to the CHECK constraint.
        // SQLite has no ALTER TABLE ... ALTER CONSTRAINT, so we must recreate the
        // table with the updated CHECK. Indexes are auto-dropped with the old table
        // and recreated below.
        {
            let has_fbill_clause: bool = conn
                .query_row(
                    "SELECT sql FROM sqlite_master WHERE type='table' AND name='sales'",
                    [],
                    |r| r.get::<_, String>(0),
                )
                .unwrap_or_default()
                .contains("'fbill'");
            if !has_fbill_clause {
                conn.execute_batch("DROP TABLE IF EXISTS sales_new;")?;
                conn.execute_batch(
                    "PRAGMA foreign_keys = OFF;
                     CREATE TABLE sales_new (
                        id                 INTEGER PRIMARY KEY AUTOINCREMENT,
                        no                 TEXT    NOT NULL UNIQUE,
                        customer_id        INTEGER REFERENCES customers(id) ON DELETE NO ACTION,
                        date               TEXT    NOT NULL DEFAULT '',
                        status             TEXT    NOT NULL DEFAULT 'quotation'
                                             CHECK(status IN ('quotation','final','fbill','held')),
                        subtotal           INTEGER NOT NULL DEFAULT 0,
                        bill_discount      INTEGER NOT NULL DEFAULT 0,
                        total              INTEGER NOT NULL DEFAULT 0,
                        paid_amount        INTEGER NOT NULL DEFAULT 0,
                        payment_modes_json TEXT    NOT NULL DEFAULT '[]',
                        validity_days      INTEGER,
                        converted_from_id  INTEGER REFERENCES sales(id) ON DELETE NO ACTION,
                        user_id            INTEGER NOT NULL REFERENCES users(id) ON DELETE NO ACTION,
                        created_at         TEXT    NOT NULL DEFAULT (datetime('now','localtime')),
                        updated_at         TEXT    NOT NULL DEFAULT (datetime('now','localtime')),
                        created_by         INTEGER REFERENCES users(id) ON DELETE NO ACTION,
                        updated_by         INTEGER REFERENCES users(id) ON DELETE NO ACTION
                     );
                     INSERT INTO sales_new
                         (id, no, customer_id, date, status, subtotal, bill_discount,
                          total, paid_amount, payment_modes_json, validity_days,
                          converted_from_id, user_id, created_at, updated_at,
                          created_by, updated_by)
                         SELECT id, no, customer_id, date, status, subtotal, bill_discount,
                                total, paid_amount, payment_modes_json, validity_days,
                                converted_from_id, user_id, created_at, updated_at,
                                created_by, updated_by
                         FROM sales;
                     DROP TABLE IF EXISTS sales;
                     ALTER TABLE sales_new RENAME TO sales;
                     CREATE INDEX IF NOT EXISTS idx_sales_user_created ON sales(user_id, created_at DESC);
                     CREATE INDEX IF NOT EXISTS idx_sales_customer_created ON sales(customer_id, created_at DESC) WHERE customer_id IS NOT NULL;
                     CREATE INDEX IF NOT EXISTS idx_sales_status ON sales(status);
                     CREATE INDEX IF NOT EXISTS idx_sales_kind_created ON sales(status, created_at DESC);
                     PRAGMA foreign_keys = ON;",
                )?;
            }
        }

        // M-INLINE-019: Recreate sales table to add 'held' to the CHECK
        // constraint (parked bills). Same recreate pattern as M-INLINE-015.
        // Rollback limit: SQLite cannot drop a CHECK value in place, so a
        // downgrade keeps accepting 'held' rows until the table is rebuilt
        // again; deletes still work, so no stranded data.
        {
            let has_held_clause: bool = conn
                .query_row(
                    "SELECT sql FROM sqlite_master WHERE type='table' AND name='sales'",
                    [],
                    |r| r.get::<_, String>(0),
                )
                .unwrap_or_default()
                .contains("'held'");
            if !has_held_clause {
                conn.execute_batch("DROP TABLE IF EXISTS sales_new;")?;
                conn.execute_batch(
                    "PRAGMA foreign_keys = OFF;
                     CREATE TABLE sales_new (
                        id                 INTEGER PRIMARY KEY AUTOINCREMENT,
                        no                 TEXT    NOT NULL UNIQUE,
                        customer_id        INTEGER REFERENCES customers(id) ON DELETE NO ACTION,
                        date               TEXT    NOT NULL DEFAULT '',
                        status             TEXT    NOT NULL DEFAULT 'quotation'
                                             CHECK(status IN ('quotation','final','fbill','held')),
                        subtotal           INTEGER NOT NULL DEFAULT 0,
                        bill_discount      INTEGER NOT NULL DEFAULT 0,
                        total              INTEGER NOT NULL DEFAULT 0,
                        paid_amount        INTEGER NOT NULL DEFAULT 0,
                        payment_modes_json TEXT    NOT NULL DEFAULT '[]',
                        validity_days      INTEGER,
                        converted_from_id  INTEGER REFERENCES sales(id) ON DELETE NO ACTION,
                        user_id            INTEGER NOT NULL REFERENCES users(id) ON DELETE NO ACTION,
                        created_at         TEXT    NOT NULL DEFAULT (datetime('now','localtime')),
                        updated_at         TEXT    NOT NULL DEFAULT (datetime('now','localtime')),
                        created_by         INTEGER REFERENCES users(id) ON DELETE NO ACTION,
                        updated_by         INTEGER REFERENCES users(id) ON DELETE NO ACTION
                     );
                     INSERT INTO sales_new
                         (id, no, customer_id, date, status, subtotal, bill_discount,
                          total, paid_amount, payment_modes_json, validity_days,
                          converted_from_id, user_id, created_at, updated_at,
                          created_by, updated_by)
                         SELECT id, no, customer_id, date, status, subtotal, bill_discount,
                                total, paid_amount, payment_modes_json, validity_days,
                                converted_from_id, user_id, created_at, updated_at,
                                created_by, updated_by
                         FROM sales;
                     DROP TABLE IF EXISTS sales;
                     ALTER TABLE sales_new RENAME TO sales;
                     CREATE INDEX IF NOT EXISTS idx_sales_user_created ON sales(user_id, created_at DESC);
                     CREATE INDEX IF NOT EXISTS idx_sales_customer_created ON sales(customer_id, created_at DESC) WHERE customer_id IS NOT NULL;
                     CREATE INDEX IF NOT EXISTS idx_sales_status ON sales(status);
                     CREATE INDEX IF NOT EXISTS idx_sales_kind_created ON sales(status, created_at DESC);
                     PRAGMA foreign_keys = ON;",
                )?;
            }
        }

        // M-INLINE-016: Add display_name column to sale_items if missing.
        {
            let has_display_name: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM pragma_table_info('sale_items') WHERE name = 'display_name'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !has_display_name {
                conn.execute_batch("ALTER TABLE sale_items ADD COLUMN display_name TEXT;")?;
            }
        }

        // M-INLINE-018: Remove CHECK constraint from sale_items that blocks custom fbill lines.
        // The old CHECK required exactly one of (item_id, formula_id) to be set, but
        // custom fbill lines may have both null. SQLite cannot ALTER CONSTRAINT, so we
        // recreate the table without it.
        {
            let has_old_check: bool = conn
                .query_row(
                    "SELECT sql FROM sqlite_master WHERE type='table' AND name='sale_items'",
                    [],
                    |r| r.get::<_, String>(0),
                )
                .unwrap_or_default()
                .contains("item_id IS NOT NULL AND formula_id IS NULL");
            if has_old_check {
                conn.execute_batch(
                    "PRAGMA foreign_keys = OFF;
                     CREATE TABLE sale_items_new (
                         id            INTEGER PRIMARY KEY AUTOINCREMENT,
                         sale_id       INTEGER NOT NULL REFERENCES sales(id) ON DELETE NO ACTION,
                         kind          TEXT    NOT NULL DEFAULT 'item' CHECK(kind IN ('item','formula')),
                         item_id       INTEGER REFERENCES items(id) ON DELETE NO ACTION,
                         formula_id    INTEGER REFERENCES formulas(id) ON DELETE NO ACTION,
                         qty           REAL NOT NULL CHECK(qty > 0),
                         price         INTEGER NOT NULL CHECK(price >= 0),
                         unit_type     TEXT    NOT NULL DEFAULT 'pcs' CHECK(unit_type IN ('pcs','mtr','kg')),
                         line_discount INTEGER NOT NULL DEFAULT 0,
                         shade_note    TEXT,
                         line_order    INTEGER NOT NULL DEFAULT 0,
                         created_at    TEXT    NOT NULL DEFAULT (datetime('now','localtime')),
                         created_by    INTEGER REFERENCES users(id) ON DELETE NO ACTION,
                         display_name  TEXT
                     );
                     INSERT INTO sale_items_new
                         SELECT id, sale_id, kind, item_id, formula_id, qty, price,
                                unit_type, line_discount, shade_note, line_order,
                                created_at, created_by, display_name
                         FROM sale_items;
                     DROP TABLE IF EXISTS sale_items;
                     ALTER TABLE sale_items_new RENAME TO sale_items;
                     CREATE INDEX IF NOT EXISTS idx_sale_items_sale_id ON sale_items(sale_id);
                     CREATE INDEX IF NOT EXISTS idx_sale_items_item_id ON sale_items(item_id);
                     CREATE INDEX IF NOT EXISTS idx_sale_items_formula_id ON sale_items(formula_id);
                     PRAGMA foreign_keys = ON;",
                )?;
            }
        }

        // M-INLINE-017: Drop legacy unit_id from items, stock_movements, purchase_items.
        // Each step is independently idempotent to survive partial prior runs.
        //
        // BUGFIX: The BEFORE UPDATE trigger on stock_movements must be dropped
        // BEFORE the backfill UPDATE runs, and recreated AFTER. Previously the
        // trigger was created inside the `!has_col` block; on a re-run where
        // sale_unit_id already existed the block was skipped, but the trigger
        // from the prior run still fired on the UPDATE → abort → unit_id
        // never dropped → "NOT NULL constraint failed: items.unit_id".
        {
            fn has_col(conn: &Connection, table: &str, col: &str) -> bool {
                conn.query_row(
                    &format!(
                        "SELECT COUNT(*) > 0 FROM pragma_table_info('{}') WHERE name = '{}'",
                        table, col
                    ),
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false)
            }

            // --- stock_movements (independently idempotent) ---
            if has_col(conn, "stock_movements", "unit_id") {
                conn.execute_batch("DROP TRIGGER IF EXISTS stock_movements_bu;")?;
                if !has_col(conn, "stock_movements", "sale_unit_id") {
                    conn.execute_batch(
                        "ALTER TABLE stock_movements ADD COLUMN sale_unit_id INTEGER REFERENCES sale_units(id);",
                    )?;
                }
                conn.execute_batch(
                    "UPDATE stock_movements SET sale_unit_id = \
                     (SELECT sell_unit_id FROM items WHERE id = stock_movements.item_id) \
                     WHERE sale_unit_id IS NULL;",
                )?;
                conn.execute_batch("ALTER TABLE stock_movements DROP COLUMN unit_id;")?;
                conn.execute_batch(
                    "CREATE TRIGGER IF NOT EXISTS stock_movements_bu \
                     BEFORE UPDATE ON stock_movements \
                     BEGIN \
                       SELECT RAISE(ABORT, 'stock_movements is append-only; insert a corrective movement instead'); \
                     END;",
                )?;
            }

            // --- purchase_items (independently idempotent) ---
            if has_col(conn, "purchase_items", "unit_id") {
                if !has_col(conn, "purchase_items", "sale_unit_id") {
                    conn.execute_batch(
                        "ALTER TABLE purchase_items ADD COLUMN sale_unit_id INTEGER REFERENCES sale_units(id);",
                    )?;
                }
                conn.execute_batch(
                    "UPDATE purchase_items SET sale_unit_id = \
                     (SELECT sell_unit_id FROM items WHERE id = purchase_items.item_id) \
                     WHERE sale_unit_id IS NULL;",
                )?;
                conn.execute_batch("ALTER TABLE purchase_items DROP COLUMN unit_id;")?;
            }

            // --- items (last, independently idempotent) ---
            if has_col(conn, "items", "unit_id") {
                conn.execute_batch("ALTER TABLE items DROP COLUMN unit_id;")?;
            }
        }

        // M-INLINE-020: Rename default sale unit code from "unit" to "pcs" (guard: runs once).
        // Atomic — both the simple UPDATE and the sale_items table recreation must succeed or
        // roll back together, otherwise we'd leave a half-renamed schema behind.
        // When both codes exist, "unit" is a custom unit, not the legacy default.
        {
            let needs_unit_rename: bool = conn
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM sale_units WHERE code = 'unit'
                      OR EXISTS (SELECT 1 FROM sale_items WHERE unit_type = 'unit')
                      OR EXISTS (SELECT 1 FROM items WHERE sell_unit = 'unit'))
                     AND NOT (
                         EXISTS (SELECT 1 FROM sale_units WHERE code = 'unit')
                         AND EXISTS (SELECT 1 FROM sale_units WHERE code = 'pcs')
                     )",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if needs_unit_rename {
                // `PRAGMA foreign_keys` is a no-op inside a transaction, so it
                // must be set before BEGIN — the rebuild below drops
                // `sale_items`, which `sale_return_lines` references.
                conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
                conn.execute_batch("BEGIN")?;
                let result: Result<(), rusqlite::Error> = (|| {
                    conn.execute_batch(
                        "UPDATE sale_units SET code = 'pcs', label = 'Pcs' WHERE code = 'unit';
                         UPDATE items SET sell_unit = 'pcs' WHERE sell_unit = 'unit';",
                    )?;
                    // Recreate sale_items with updated CHECK constraint
                    conn.execute_batch(
                        "CREATE TABLE sale_items_new (
                                     id            INTEGER PRIMARY KEY AUTOINCREMENT,
                                     sale_id       INTEGER NOT NULL REFERENCES sales(id) ON DELETE NO ACTION,
                                     kind          TEXT    NOT NULL DEFAULT 'item' CHECK(kind IN ('item','formula')),
                                     item_id       INTEGER REFERENCES items(id) ON DELETE NO ACTION,
                                     formula_id    INTEGER REFERENCES formulas(id) ON DELETE NO ACTION,
                                     qty           REAL NOT NULL CHECK(qty > 0),
                                     price         INTEGER NOT NULL CHECK(price >= 0),
                                     unit_type     TEXT    NOT NULL DEFAULT 'pcs' CHECK(unit_type IN ('pcs','mtr','kg')),
                                     line_discount INTEGER NOT NULL DEFAULT 0,
                                     shade_note    TEXT,
                                     line_order    INTEGER NOT NULL DEFAULT 0,
                                     created_at    TEXT    NOT NULL DEFAULT (datetime('now','localtime')),
                                     created_by    INTEGER REFERENCES users(id) ON DELETE NO ACTION,
                                     display_name  TEXT
                                 );
                                 INSERT INTO sale_items_new
                                     SELECT id, sale_id, kind, item_id, formula_id, qty, price,
                                            CASE WHEN unit_type = 'unit' THEN 'pcs' ELSE unit_type END,
                                            line_discount, shade_note, line_order, created_at, created_by, display_name
                                     FROM sale_items;
                                 DROP TABLE IF EXISTS sale_items;
                                 ALTER TABLE sale_items_new RENAME TO sale_items;
                                 CREATE INDEX IF NOT EXISTS idx_sale_items_sale_id ON sale_items(sale_id);
                                 CREATE INDEX IF NOT EXISTS idx_sale_items_item_id ON sale_items(item_id);
                                 CREATE INDEX IF NOT EXISTS idx_sale_items_formula_id ON sale_items(formula_id);",
                    )?;
                    Ok(())
                })();
                match result {
                    Ok(()) => conn.execute_batch("COMMIT")?,
                    Err(e) => {
                        // Best-effort rollback; surface the original error either way.
                        let _ = conn.execute_batch("ROLLBACK");
                        let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
                        return Err(e);
                    }
                }
                conn.execute_batch("PRAGMA foreign_keys = ON;")?;
            }
        }

        // M-INLINE-021: Add cash_in_paise and cash_out_paise columns to day_close.
        // Fixes B2 (cash_out bound to expenses_paise) and B3 (cash_in never stored).
        {
            let has_cash_in: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM pragma_table_info('day_close') WHERE name = 'cash_in_paise'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !has_cash_in {
                conn.execute_batch(
                    "ALTER TABLE day_close ADD COLUMN cash_in_paise INTEGER NOT NULL DEFAULT 0;",
                )?;
            }
            let has_cash_out: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM pragma_table_info('day_close') WHERE name = 'cash_out_paise'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !has_cash_out {
                conn.execute_batch(
                    "ALTER TABLE day_close ADD COLUMN cash_out_paise INTEGER NOT NULL DEFAULT 0;",
                )?;
            }
        }

        // M-INLINE-023: Relax drafts CHECK constraint to accept sale-final/fbill/quotation.
        // SalesPage uses useAutosave(`sale-${kind}`, ...) sending form_type values like
        // "sale-final", "sale-fbill", "sale-quotation" which the old CHECK rejected.
        {
            let current_check: String = conn
                .query_row(
                    "SELECT sql FROM sqlite_master WHERE type='table' AND name='drafts'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or_default();
            if current_check.contains("'sale','purchase','return')") {
                conn.execute_batch(
                    "CREATE TABLE drafts_new (
                        id         INTEGER PRIMARY KEY AUTOINCREMENT,
                        user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE NO ACTION,
                        form_type  TEXT    NOT NULL CHECK(form_type IN ('sale','sale-final','sale-fbill','sale-quotation','purchase','return')),
                        data_json  TEXT    NOT NULL DEFAULT '{}',
                        created_at INTEGER NOT NULL,
                        updated_at INTEGER NOT NULL,
                        UNIQUE(user_id, form_type)
                    );
                    INSERT INTO drafts_new
                        (id, user_id, form_type, data_json, created_at, updated_at)
                        SELECT id, user_id, form_type, data_json, created_at, updated_at
                        FROM drafts;
                    DROP TABLE IF EXISTS drafts;
                    ALTER TABLE drafts_new RENAME TO drafts;
                    CREATE INDEX IF NOT EXISTS idx_drafts_user ON drafts(user_id);",
                )?;
            }
        }

        // M-INLINE-024: Rename vendors.credit_limit_paise -> opening_balance_paise.
        // Column stores vendor opening balance, not credit limit.
        {
            let has_old: bool = conn
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('vendors') WHERE name = 'credit_limit_paise'",
                    [],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap_or(0)
                > 0;
            if has_old {
                conn.execute_batch(
                    "ALTER TABLE vendors RENAME COLUMN credit_limit_paise TO opening_balance_paise;",
                )?;
            }
        }

        // M-INLINE-025: Indexes for unified list display system (PR-1).
        // All filters/sorts/searches on the 12 list endpoints must use indexes.
        {
            // `idx_sales_date` originally carried `WHERE status != 'cancelled'`.
            // 'cancelled' is not a legal `sales.status`, so the predicate
            // excludes nothing — but SQLite cannot prove it for a query that
            // never repeats the literal, so every date-ranged sales query
            // full-scanned instead. Drop the stale one; the batch below
            // recreates it unpartitioned.
            let stale_sales_date: bool = conn
                .query_row(
                    "SELECT sql FROM sqlite_master WHERE type='index' AND name='idx_sales_date'",
                    [],
                    |r| r.get::<_, String>(0),
                )
                .map(|s| s.contains("'cancelled'"))
                .unwrap_or(false);
            if stale_sales_date {
                conn.execute_batch("DROP INDEX IF EXISTS idx_sales_date;")?;
            }
            conn.execute_batch(
                "\
                CREATE INDEX IF NOT EXISTS idx_items_category ON items(category) WHERE is_active = 1;\
                CREATE INDEX IF NOT EXISTS idx_items_retail_price ON items(retail_price_paise) WHERE is_active = 1;\
                CREATE INDEX IF NOT EXISTS idx_items_cost_price ON items(cost_paise) WHERE is_active = 1;\
                CREATE INDEX IF NOT EXISTS idx_items_created_at ON items(created_at DESC) WHERE is_active = 1;\
                CREATE INDEX IF NOT EXISTS idx_sales_date ON sales(date DESC);\
                CREATE INDEX IF NOT EXISTS idx_sales_total ON sales(total DESC) WHERE status = 'final';\
                CREATE INDEX IF NOT EXISTS idx_sale_returns_date ON sale_returns(date DESC) WHERE date IS NOT NULL;\
                CREATE INDEX IF NOT EXISTS idx_sale_returns_refund ON sale_returns(refund_total_paise DESC);\
                CREATE INDEX IF NOT EXISTS idx_purchases_bill_date ON purchases(bill_date DESC) WHERE is_active = 1;\
                CREATE INDEX IF NOT EXISTS idx_purchases_bill_number ON purchases(bill_number) WHERE is_active = 1 AND bill_number IS NOT NULL;\
                CREATE INDEX IF NOT EXISTS idx_purchases_total ON purchases(total_paise DESC) WHERE is_active = 1;\
                CREATE INDEX IF NOT EXISTS idx_customers_type ON customers(customer_type_id) WHERE is_active = 1;\
                CREATE INDEX IF NOT EXISTS idx_customers_flagged ON customers(is_flagged, name) WHERE is_active = 1;\
                CREATE INDEX IF NOT EXISTS idx_customers_balance ON customers(opening_balance_paise DESC) WHERE is_active = 1;\
                CREATE INDEX IF NOT EXISTS idx_customers_created ON customers(created_at DESC) WHERE is_active = 1;\
                CREATE INDEX IF NOT EXISTS idx_vendors_balance ON vendors(opening_balance_paise DESC) WHERE is_active = 1;\
                CREATE INDEX IF NOT EXISTS idx_vendors_created ON vendors(created_at DESC) WHERE is_active = 1;\
                CREATE INDEX IF NOT EXISTS idx_brands_prefix ON brands(prefix) WHERE is_active = 1 AND prefix IS NOT NULL;\
                CREATE INDEX IF NOT EXISTS idx_brands_created ON brands(created_at DESC) WHERE is_active = 1;\
                CREATE INDEX IF NOT EXISTS idx_formulas_name ON formulas(name) WHERE is_active = 1;\
                CREATE INDEX IF NOT EXISTS idx_day_close_day ON day_close(day DESC);",
            )?;
        }

        // M-INLINE-027: Day-close runtime mode per active cashier count
        // (audit-3 A2). Drops the table-level UNIQUE(day, location_id) and
        // makes `user_id` nullable so partial unique indexes can carry the
        // uniqueness invariant: `day_close_shop_uniq` for the shop-level
        // mode (user_id IS NULL) and `day_close_user_uniq` for the
        // per-cashier mode (user_id IS NOT NULL). Both indexes can coexist;
        // new closes are always shop mode (one drawer); per-cashier rows are
        // history.
        {
            let has_shop_uniq: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM sqlite_master \
                     WHERE type='index' AND name='day_close_shop_uniq'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !has_shop_uniq {
                conn.execute_batch(
                    "DROP TABLE IF EXISTS day_close_new;
                     CREATE TABLE day_close_new (
                       id                  INTEGER PRIMARY KEY AUTOINCREMENT,
                       day                 TEXT    NOT NULL,
                       location_id         INTEGER NOT NULL REFERENCES locations(id) ON DELETE NO ACTION,
                       user_id             INTEGER REFERENCES users(id) ON DELETE NO ACTION,
                       opening_cash_paise  INTEGER NOT NULL DEFAULT 0,
                       cash_sales_paise    INTEGER NOT NULL DEFAULT 0,
                       card_sales_paise    INTEGER NOT NULL DEFAULT 0,
                       upi_sales_paise     INTEGER NOT NULL DEFAULT 0,
                       expenses_paise      INTEGER NOT NULL DEFAULT 0,
                       closing_cash_paise  INTEGER NOT NULL DEFAULT 0,
                       actual_cash_paise   INTEGER,
                       variance_paise      INTEGER,
                       note                TEXT,
                       created_at          INTEGER NOT NULL,
                       updated_at          INTEGER NOT NULL,
                       created_by          INTEGER REFERENCES users(id) ON DELETE NO ACTION,
                       updated_by          INTEGER REFERENCES users(id) ON DELETE NO ACTION,
                       cash_in_paise       INTEGER NOT NULL DEFAULT 0,
                       cash_out_paise      INTEGER NOT NULL DEFAULT 0
                     );
                     INSERT INTO day_close_new
                         (id, day, location_id, user_id, opening_cash_paise,
                          cash_sales_paise, card_sales_paise, upi_sales_paise,
                          expenses_paise, closing_cash_paise, actual_cash_paise,
                          variance_paise, note, created_at, updated_at,
                          created_by, updated_by, cash_in_paise, cash_out_paise)
                         SELECT id, day, location_id, user_id, opening_cash_paise,
                                cash_sales_paise, card_sales_paise, upi_sales_paise,
                                expenses_paise, closing_cash_paise, actual_cash_paise,
                                variance_paise, note, created_at, updated_at,
                                created_by, updated_by, cash_in_paise, cash_out_paise
                         FROM day_close;
                     DROP TABLE IF EXISTS day_close;
                     ALTER TABLE day_close_new RENAME TO day_close;
                     CREATE INDEX IF NOT EXISTS idx_day_close_location_day ON day_close(location_id, day DESC);
                     CREATE INDEX IF NOT EXISTS idx_day_close_user_id ON day_close(user_id);
                     CREATE UNIQUE INDEX IF NOT EXISTS day_close_shop_uniq ON day_close(day, location_id) WHERE user_id IS NULL;
                     CREATE UNIQUE INDEX IF NOT EXISTS day_close_user_uniq ON day_close(day, location_id, user_id) WHERE user_id IS NOT NULL;",
                )?;
            }
        }

        // M-INLINE-026: COLLATE NOCASE on name indexes & UNIQUE constraints.
        // ASCII-only by default; non-ASCII names remain case-sensitive. No ICU.
        {
            // --- Drop & recreate name indexes with COLLATE NOCASE ---------------
            let index_pairs: &[(&str, &str)] = &[
                ("idx_users_is_active_name",       "CREATE INDEX IF NOT EXISTS idx_users_is_active_name ON users(is_active, name COLLATE NOCASE)"),
                ("idx_devices_is_active_name",     "CREATE INDEX IF NOT EXISTS idx_devices_is_active_name ON devices(is_active, name COLLATE NOCASE)"),
                ("idx_locations_is_active_name",   "CREATE INDEX IF NOT EXISTS idx_locations_is_active_name ON locations(is_active, name COLLATE NOCASE)"),
                ("idx_customers_is_active_name",   "CREATE INDEX IF NOT EXISTS idx_customers_is_active_name ON customers(is_active, name COLLATE NOCASE)"),
                ("idx_vendors_is_active_name",     "CREATE INDEX IF NOT EXISTS idx_vendors_is_active_name ON vendors(is_active, name COLLATE NOCASE)"),
                ("idx_items_is_active_name",       "CREATE INDEX IF NOT EXISTS idx_items_is_active_name ON items(is_active, name COLLATE NOCASE)"),
                ("idx_customers_flagged",          "CREATE INDEX IF NOT EXISTS idx_customers_flagged ON customers(is_flagged, name COLLATE NOCASE) WHERE is_active = 1"),
                ("idx_formulas_name",              "CREATE INDEX IF NOT EXISTS idx_formulas_name ON formulas(name COLLATE NOCASE) WHERE is_active = 1"),
            ];
            for (idx_name, create_sql) in index_pairs {
                let already_nocase: bool = conn
                    .query_row(
                        "SELECT sql FROM sqlite_master WHERE type='index' AND name=?1",
                        [idx_name],
                        |r| r.get::<_, String>(0),
                    )
                    .map(|s| s.contains("COLLATE NOCASE"))
                    .unwrap_or(false);
                if !already_nocase {
                    conn.execute_batch(&format!("DROP INDEX IF EXISTS {idx_name}; {create_sql};"))?;
                }
            }

            // --- Rebuild tables whose UNIQUE constraint needs COLLATE NOCASE ----
            // SQLite cannot ALTER a column's collation, so recreate the table.

            // brands: UNIQUE is a partial index `uniq_brands_active_name`
            {
                let already_nocase: bool = conn
                    .query_row(
                        "SELECT sql FROM sqlite_master WHERE type='index' AND name='uniq_brands_active_name'",
                        [],
                        |r| r.get::<_, String>(0),
                    )
                    .map(|s| s.contains("COLLATE NOCASE"))
                    .unwrap_or(false);
                if !already_nocase {
                    conn.execute_batch(
                        "PRAGMA foreign_keys = OFF;\
                         DROP TABLE IF EXISTS brands_new;\
                         CREATE TABLE brands_new (\
                             id INTEGER PRIMARY KEY AUTOINCREMENT,\
                             name TEXT NOT NULL COLLATE NOCASE,\
                             prefix TEXT,\
                             is_active INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),\
                             created_at INTEGER NOT NULL,\
                             updated_at INTEGER NOT NULL,\
                             created_by INTEGER REFERENCES users(id) ON DELETE NO ACTION,\
                             updated_by INTEGER REFERENCES users(id) ON DELETE NO ACTION\
                         );\
                         INSERT INTO brands_new \
                             SELECT id, name, prefix, is_active, created_at, updated_at, created_by, updated_by \
                             FROM brands;\
                         DROP TABLE IF EXISTS brands;\
                         ALTER TABLE brands_new RENAME TO brands;\
                         CREATE UNIQUE INDEX uniq_brands_active_name ON brands(name COLLATE NOCASE) WHERE is_active = 1;\
                         CREATE INDEX IF NOT EXISTS idx_brands_prefix ON brands(prefix) WHERE is_active = 1 AND prefix IS NOT NULL;\
                         CREATE INDEX IF NOT EXISTS idx_brands_created ON brands(created_at DESC) WHERE is_active = 1;\
                         PRAGMA foreign_keys = ON;",
                    )?;
                }
            }

            // customer_types: UNIQUE is a partial index `uniq_customer_types_active_name`
            {
                let already_nocase: bool = conn
                    .query_row(
                        "SELECT sql FROM sqlite_master WHERE type='index' AND name='uniq_customer_types_active_name'",
                        [],
                        |r| r.get::<_, String>(0),
                    )
                    .map(|s| s.contains("COLLATE NOCASE"))
                    .unwrap_or(false);
                if !already_nocase {
                    conn.execute_batch(
                        "PRAGMA foreign_keys = OFF;\
                         DROP TABLE IF EXISTS customer_types_new;\
                         CREATE TABLE customer_types_new (\
                             id INTEGER PRIMARY KEY AUTOINCREMENT,\
                             name TEXT NOT NULL COLLATE NOCASE,\
                             is_active INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),\
                             created_at INTEGER NOT NULL,\
                             updated_at INTEGER NOT NULL,\
                             created_by INTEGER REFERENCES users(id) ON DELETE NO ACTION,\
                             updated_by INTEGER REFERENCES users(id) ON DELETE NO ACTION\
                         );\
                         INSERT INTO customer_types_new \
                             SELECT id, name, is_active, created_at, updated_at, created_by, updated_by \
                             FROM customer_types;\
                         DROP TABLE IF EXISTS customer_types;\
                         ALTER TABLE customer_types_new RENAME TO customer_types;\
                         CREATE UNIQUE INDEX uniq_customer_types_active_name ON customer_types(name COLLATE NOCASE) WHERE is_active = 1;\
                         PRAGMA foreign_keys = ON;",
                    )?;
                }
            }

            // categories: UNIQUE is an inline column constraint
            {
                let already_nocase: bool = conn
                    .query_row(
                        "SELECT sql FROM sqlite_master WHERE type='table' AND name='categories'",
                        [],
                        |r| r.get::<_, String>(0),
                    )
                    .map(|s| s.contains("COLLATE NOCASE"))
                    .unwrap_or(false);
                if !already_nocase {
                    conn.execute_batch(
                        "PRAGMA foreign_keys = OFF;\
                         DROP TABLE IF EXISTS categories_new;\
                         CREATE TABLE categories_new (\
                             id INTEGER PRIMARY KEY AUTOINCREMENT,\
                             name TEXT NOT NULL COLLATE NOCASE UNIQUE,\
                             is_active INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),\
                             created_at INTEGER NOT NULL,\
                             updated_at INTEGER NOT NULL\
                         );\
                         INSERT INTO categories_new \
                             SELECT id, name, is_active, created_at, updated_at \
                             FROM categories;\
                         DROP TABLE IF EXISTS categories;\
                         ALTER TABLE categories_new RENAME TO categories;\
                         PRAGMA foreign_keys = ON;",
                    )?;
                }
            }

            // sub_locations: UNIQUE is a composite column constraint (location_id, name)
            {
                let already_nocase: bool = conn
                    .query_row(
                        "SELECT sql FROM sqlite_master WHERE type='table' AND name='sub_locations'",
                        [],
                        |r| r.get::<_, String>(0),
                    )
                    .map(|s| s.contains("COLLATE NOCASE"))
                    .unwrap_or(false);
                if !already_nocase {
                    conn.execute_batch(
                        "PRAGMA foreign_keys = OFF;\
                         DROP TABLE IF EXISTS sub_locations_new;\
                         CREATE TABLE sub_locations_new (\
                             id INTEGER PRIMARY KEY AUTOINCREMENT,\
                             location_id INTEGER NOT NULL REFERENCES locations(id) ON DELETE NO ACTION,\
                             name TEXT NOT NULL COLLATE NOCASE,\
                             position TEXT,\
                             is_active INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),\
                             created_at INTEGER NOT NULL,\
                             updated_at INTEGER NOT NULL,\
                             created_by INTEGER REFERENCES users(id) ON DELETE NO ACTION,\
                             updated_by INTEGER REFERENCES users(id) ON DELETE NO ACTION,\
                             UNIQUE(location_id, name COLLATE NOCASE)\
                         );\
                         INSERT INTO sub_locations_new \
                             SELECT id, location_id, name, position, is_active, created_at, updated_at, created_by, updated_by \
                             FROM sub_locations;\
                         DROP TABLE IF EXISTS sub_locations;\
                         ALTER TABLE sub_locations_new RENAME TO sub_locations;\
                         CREATE INDEX IF NOT EXISTS idx_sub_locations_location_active ON sub_locations(location_id) WHERE is_active = 1;\
                         PRAGMA foreign_keys = ON;",
                    )?;
                }
            }

            // devices: UNIQUE is an inline column constraint
            {
                let already_nocase: bool = conn
                    .query_row(
                        "SELECT sql FROM sqlite_master WHERE type='table' AND name='devices'",
                        [],
                        |r| r.get::<_, String>(0),
                    )
                    .map(|s| s.contains("COLLATE NOCASE"))
                    .unwrap_or(false);
                if !already_nocase {
                    conn.execute_batch(
                        "PRAGMA foreign_keys = OFF;\
                         DROP TABLE IF EXISTS devices_new;\
                         CREATE TABLE devices_new (\
                             id INTEGER PRIMARY KEY AUTOINCREMENT,\
                             name TEXT NOT NULL COLLATE NOCASE UNIQUE,\
                             last_seen_at INTEGER,\
                             is_active INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),\
                             created_at INTEGER NOT NULL,\
                             updated_at INTEGER NOT NULL,\
                             created_by INTEGER REFERENCES users(id) ON DELETE NO ACTION,\
                             updated_by INTEGER REFERENCES users(id) ON DELETE NO ACTION\
                         );\
                         INSERT INTO devices_new \
                             SELECT id, name, last_seen_at, is_active, created_at, updated_at, created_by, updated_by \
                             FROM devices;\
                         DROP TABLE IF EXISTS devices;\
                         ALTER TABLE devices_new RENAME TO devices;\
                         CREATE INDEX IF NOT EXISTS idx_devices_is_active_name ON devices(is_active, name COLLATE NOCASE);\
                         PRAGMA foreign_keys = ON;",
                    )?;
                }
            }
        }

        // M-INLINE-039: TEXT -> INTEGER epoch-ms timestamp columns.
        Self::migrate_text_timestamps_to_ms(conn)?;

        // M-INLINE-040: scheduled-backup knobs on `settings`.
        for (col, ddl) in [
            (
                "backup_interval_hours",
                "ALTER TABLE settings ADD COLUMN backup_interval_hours INTEGER NOT NULL DEFAULT 6;",
            ),
            (
                "backup_retention_count",
                "ALTER TABLE settings ADD COLUMN backup_retention_count INTEGER NOT NULL DEFAULT 7;",
            ),
        ] {
            let exists: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM pragma_table_info('settings') WHERE name = ?1",
                    [col],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !exists {
                conn.execute_batch(ddl)?;
            }
        }

        // M-INLINE-041: alert satellites must cascade with their parent alert.
        // With `ON DELETE NO ACTION` the retention GC in
        // `cleanup_resolved_alerts` raises FOREIGN KEY constraint failed, and
        // because it runs last inside `cmd_refresh_alerts`'s transaction it
        // rolls back the whole refresh — the alert panel stops updating for
        // good once the first resolved alert ages past the cutoff.
        for (table, cols, ddl, index_sql) in [
            (
                "alert_roles",
                "alert_id, role",
                "alert_id INTEGER NOT NULL REFERENCES alerts(id) ON DELETE CASCADE,\
                 role     TEXT    NOT NULL CHECK(role IN ('owner','cashier','stocker')),\
                 PRIMARY KEY (alert_id, role)",
                "CREATE INDEX IF NOT EXISTS idx_alert_roles_role ON alert_roles(role);",
            ),
            (
                "alert_reads",
                "alert_id, user_id, read_at",
                "alert_id INTEGER NOT NULL REFERENCES alerts(id) ON DELETE CASCADE,\
                 user_id  INTEGER NOT NULL REFERENCES users(id) ON DELETE NO ACTION,\
                 read_at  INTEGER NOT NULL,\
                 PRIMARY KEY (alert_id, user_id)",
                "CREATE INDEX IF NOT EXISTS idx_alert_reads_user ON alert_reads(user_id);",
            ),
        ] {
            let cascades: bool = conn
                .query_row(
                    "SELECT sql FROM sqlite_master WHERE type='table' AND name=?1",
                    [table],
                    |r| r.get::<_, String>(0),
                )
                .map(|s| s.contains("ON DELETE CASCADE"))
                // Missing table (or unreadable DDL) — nothing to rebuild.
                .unwrap_or(true);
            if !cascades {
                // Orphans first: the copy enforces the new FK, and one stale
                // row would abort `Db::open` on every launch from here on.
                conn.execute_batch(&format!(
                    "DELETE FROM {table} WHERE alert_id NOT IN (SELECT id FROM alerts);\
                     DROP TABLE IF EXISTS {table}_new;\
                     CREATE TABLE {table}_new ({ddl});\
                     INSERT INTO {table}_new ({cols}) SELECT {cols} FROM {table};\
                     DROP TABLE {table};\
                     ALTER TABLE {table}_new RENAME TO {table};\
                     {index_sql}"
                ))?;
            }
        }

        // M-INLINE-042: soft re-open for `day_close`.
        //
        // `admin_reopen` used to DELETE the row, taking the counted cash and
        // the variance that justified the re-open with it. It now stamps
        // `reopened_at`/`reopened_by` instead, and every "is this day closed?"
        // query skips stamped rows. The two partial unique indexes have to
        // skip them too, or the re-close collides with the row it supersedes.
        //
        // Append-only: two nullable ADD COLUMNs plus an index swap. No table
        // rebuild, so nothing here can mismatch a column count and brick
        // `Db::open`.
        for (col, ddl) in [
            ("reopened_at", "ALTER TABLE day_close ADD COLUMN reopened_at INTEGER;"),
            (
                "reopened_by",
                "ALTER TABLE day_close ADD COLUMN reopened_by INTEGER REFERENCES users(id) ON DELETE NO ACTION;",
            ),
        ] {
            let exists: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM pragma_table_info('day_close') WHERE name = ?1",
                    [col],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !exists {
                conn.execute_batch(ddl)?;
            }
        }
        for (idx, ddl) in [
            (
                "day_close_shop_uniq",
                "CREATE UNIQUE INDEX day_close_shop_uniq ON day_close(day, location_id) \
                 WHERE user_id IS NULL AND reopened_at IS NULL;",
            ),
            (
                "day_close_user_uniq",
                "CREATE UNIQUE INDEX day_close_user_uniq ON day_close(day, location_id, user_id) \
                 WHERE user_id IS NOT NULL AND reopened_at IS NULL;",
            ),
        ] {
            // Missing index (or unreadable DDL) reads as "" — also not
            // containing `reopened_at`, so the CREATE below installs it.
            let current: String = conn
                .query_row(
                    "SELECT COALESCE(sql, '') FROM sqlite_master WHERE type='index' AND name = ?1",
                    [idx],
                    |r| r.get(0),
                )
                .unwrap_or_default();
            if !current.contains("reopened_at") {
                conn.execute_batch(&format!("DROP INDEX IF EXISTS {idx}; {ddl}"))?;
            }
        }

        // M-INLINE-043: drop the abandoned day-close v2 tables.
        //
        // M-INLINE-022 created `cash_movement_categories`, `day_close_v2`,
        // `day_close_lines` and `day_close_audit` as empty placeholders for a
        // cutover that never happened: no shipped version ever wrote a row
        // (`git log --all -S "INSERT INTO day_close_v2"` and its three siblings
        // are empty, and `schema_final.sql` never created them), and
        // M-INLINE-042 settled the re-open audit trail on `day_close` itself.
        // Its CREATE block is gone, so fresh installs never grow them.
        //
        // Safe on every existing install: the tables are provably empty, so no
        // data is lost, and children are dropped before parents so the two FKs
        // (`day_close_lines`/`day_close_audit` -> `day_close_v2`,
        // `day_close_lines` -> `cash_movement_categories`) cannot fire.
        // `IF EXISTS` throughout, so a DB in any partial state — or one that
        // has already run this — drops what is there and ignores the rest.
        conn.execute_batch(
            "DROP TABLE IF EXISTS day_close_lines;\
             DROP TABLE IF EXISTS day_close_audit;\
             DROP TABLE IF EXISTS day_close_v2;\
             DROP TABLE IF EXISTS cash_movement_categories;",
        )?;

        // M-INLINE-045: an inward line remembers the package it was received
        // in (e.g. 2 Cartons of 12), so the detail page can show it. Nullable:
        // older lines and lines received loose have none.
        for (col, ty) in [
            ("purchase_unit_id", "INTEGER REFERENCES purchase_units(id)"),
            ("qty_per_purchase_unit", "REAL"),
        ] {
            let has: bool = conn.query_row(
                "SELECT COUNT(*) > 0 FROM pragma_table_info('purchase_items') WHERE name = ?1",
                [col],
                |r| r.get(0),
            )?;
            if !has {
                conn.execute_batch(&format!(
                    "ALTER TABLE purchase_items ADD COLUMN {col} {ty};"
                ))?;
            }
        }

        // M-INLINE-046: drafts accept 'day_close:YYYY-MM-DD', one Close Day draft
        // per day so a half-done back-fill is never overwritten by another day's
        // count. The old CHECK rejected every Close Day autosave. Explicit column
        // list, never SELECT * (see 6878bdf).
        let drafts_sql: String = conn.query_row(
            "SELECT sql FROM sqlite_master WHERE type='table' AND name='drafts'",
            [],
            |r| r.get(0),
        )?;
        if !drafts_sql.contains("'day_close:*'") {
            conn.execute_batch(
                "CREATE TABLE drafts_new (
                    id         INTEGER PRIMARY KEY AUTOINCREMENT,
                    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE NO ACTION,
                    form_type  TEXT    NOT NULL CHECK(form_type IN ('sale','sale-final','sale-fbill','sale-quotation','purchase','return') OR form_type GLOB 'day_close:*'),
                    data_json  TEXT    NOT NULL DEFAULT '{}',
                    created_at INTEGER NOT NULL,
                    updated_at INTEGER NOT NULL,
                    UNIQUE(user_id, form_type)
                );
                INSERT INTO drafts_new (id, user_id, form_type, data_json, created_at, updated_at)
                    SELECT id, user_id, form_type, data_json, created_at, updated_at FROM drafts;
                DROP TABLE drafts;
                ALTER TABLE drafts_new RENAME TO drafts;
                CREATE INDEX IF NOT EXISTS idx_drafts_user ON drafts(user_id);",
            )?;
        }

        // M-INLINE-047: let `day_close` store a negative net cash day.
        //
        // A cash refund is attributed to the return day (B6), so a day with
        // refunds and no sales has net cash < 0, and the closing formula
        // (opening + net + in - out) can go negative with it. The old
        // CHECKs (`cash_sales_paise >= 0`, `closing_cash_paise >= 0`) aborted
        // that day's close with a constraint violation. The design axioms in
        // `schema_final.sql` put sign enforcement in the app layer, and the
        // app layer deliberately produces these negatives, so the CHECKs go.
        // Kept: opening/cash_in/cash_out are operator inputs validated by
        // `trigger_day_close_shop`, and card/upi/expenses are never reduced
        // by a refund (only mode='cash' returns touch the net).
        //
        // Guarded rebuild: only DBs bootstrapped from the pre-fix schema (or
        // upgraded installs that never ran M-INLINE-027, whose rebuild
        // already dropped every CHECK) carry the old CHECK. Explicit column
        // list, never SELECT * (see 6878bdf). Indexes recreated to match
        // `schema_final.sql` §I1 plus the §N18 day index.
        {
            let day_close_sql: String = conn
                .query_row(
                    "SELECT COALESCE(sql, '') FROM sqlite_master WHERE type='table' AND name='day_close'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or_default();
            if day_close_sql.contains("CHECK(cash_sales_paise >= 0)") {
                conn.execute_batch(
                    "PRAGMA foreign_keys = OFF;
                     CREATE TABLE day_close_new (
                       id                  INTEGER PRIMARY KEY AUTOINCREMENT,
                       day                 TEXT    NOT NULL,
                       location_id         INTEGER NOT NULL REFERENCES locations(id) ON DELETE NO ACTION,
                       user_id             INTEGER REFERENCES users(id) ON DELETE NO ACTION,
                       opening_cash_paise  INTEGER NOT NULL DEFAULT 0 CHECK(opening_cash_paise >= 0),
                       cash_sales_paise    INTEGER NOT NULL DEFAULT 0,
                       card_sales_paise    INTEGER NOT NULL DEFAULT 0 CHECK(card_sales_paise >= 0),
                       upi_sales_paise     INTEGER NOT NULL DEFAULT 0 CHECK(upi_sales_paise >= 0),
                       expenses_paise      INTEGER NOT NULL DEFAULT 0 CHECK(expenses_paise >= 0),
                       closing_cash_paise  INTEGER NOT NULL DEFAULT 0,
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
                     INSERT INTO day_close_new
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
                     ALTER TABLE day_close_new RENAME TO day_close;
                     CREATE INDEX IF NOT EXISTS idx_day_close_location_day ON day_close(location_id, day DESC);
                     CREATE INDEX IF NOT EXISTS idx_day_close_user_id ON day_close(user_id);
                     CREATE UNIQUE INDEX IF NOT EXISTS day_close_shop_uniq ON day_close(day, location_id) WHERE user_id IS NULL AND reopened_at IS NULL;
                     CREATE UNIQUE INDEX IF NOT EXISTS day_close_user_uniq ON day_close(day, location_id, user_id) WHERE user_id IS NOT NULL AND reopened_at IS NULL;
                     CREATE INDEX IF NOT EXISTS idx_day_close_day ON day_close(day DESC);
                     PRAGMA foreign_keys = ON;",
                )?;
            }
        }

        // M-INLINE-048: strip one legacy surrounding-quote layer from
        // the shop-identity TEXT columns (shop_name, address, phone,
        // gstin). Rows were quoted by double-encoded writes (a
        // JSON-stringified value stored literally). Unconditional and
        // idempotent: clean rows compare equal and are never rewritten.
        // Rollback limit: un-strip is impossible — the quotes are gone.
        // Harmless, since surrounding quotes are never intentional here.
        crate::commands::settings::strip_legacy_quotes_from_settings(conn)?;

        // M-INLINE-049: generic key/value settings table.
        //
        // Settings without a dedicated column in the `settings` singleton row
        // (scanner tuning, label print configs) used to live only in RAM and
        // were gone after a restart. `kv_settings` gives them a home: the key
        // is the setting name, the value is the JSON encoding of the stored
        // value, so the exact type (string, number, bool, object) survives.
        //
        // `CREATE TABLE IF NOT EXISTS` — idempotent, and a no-op on a fresh
        // database that already got the table from `schema_final.sql`.
        // Rollback limit: the table can be dropped and the rows lost, but
        // nothing else reads it, so no other data depends on it.
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS kv_settings (
               setting_key TEXT PRIMARY KEY,
               value       TEXT NOT NULL,
               updated_at  INTEGER NOT NULL
             );",
        )?;

        Self::allow_catalog_sale_units(conn, original_sale_items_seq)?;
        Self::add_exact_return_amounts(conn)?;

        // M-INLINE-044: `stock_balances.qty` must never be driven below zero.
        //
        // `stock_movements_ai` is the only production writer of
        // `stock_balances`, so the invariant belongs in its body rather than in
        // a `CHECK` on the table. Installing a table constraint means rebuilding
        // `stock_balances`, and a shop whose old single-bin sale code already
        // drove a bin negative would fail that rebuild here, inside `Db::open`,
        // on every launch, forever. Swapping a trigger is pure DDL: it touches
        // no rows, so it cannot fail on data. A shop carrying historical
        // negative rows still opens, and those rows are left exactly as they
        // are — they are evidence of the old bug, not something to clamp away.
        //
        // The guard fires only on an outward movement that leaves the bin below
        // zero, so inward movements are never blocked and the owner can still
        // receive goods into — and so repair — an already-negative bin.
        // `RAISE(ABORT)` rolls back the offending statement (the movement row
        // and the trigger's own upsert) and returns SQLITE_CONSTRAINT, which
        // propagates out of the enclosing `with_tx` / `with_conn_immediate` and
        // rolls that transaction back: the write fails, the database does not
        // drift.
        //
        // Unconditional DROP + CREATE — idempotent, and it re-installs the
        // guard on any DB where an earlier migration recreated the trigger, so
        // this must stay LAST in the chain. Body kept byte-identical to the two
        // copies in `schema_final.sql` (E4 and the N12 rebuild).
        conn.execute_batch(
            "DROP TRIGGER IF EXISTS stock_movements_ai; \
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
               SELECT RAISE(ABORT, 'stock would go negative at this location - recount the item before recording this movement') \
                WHERE NEW.qty < 0 \
                  AND (SELECT qty FROM stock_balances \
                        WHERE item_id = NEW.item_id AND location_id = NEW.location_id) < 0; \
             END;",
        )?;

        Ok(())
    }

    /// M-INLINE-051: preserve exact line amounts without rewriting historic totals.
    /// Unreconciled legacy lines stay NULL and need owner review before any further payout.
    /// An older binary ignores the new column; do not downgrade after posting exact refunds.
    fn add_exact_return_amounts(conn: &Connection) -> rusqlite::Result<()> {
        let present: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('sale_return_lines')
                           WHERE name = 'refund_line_paise')",
            [],
            |r| r.get(0),
        )?;
        if present {
            return Ok(());
        }
        let tx =
            rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "ALTER TABLE sale_return_lines ADD COLUMN refund_line_paise
             INTEGER CHECK(refund_line_paise >= 0)",
            [],
        )?;
        {
            let mut legacy = tx.prepare(
                "SELECT rl.id, sr.id, sr.refund_total_paise, rl.qty, rl.refund_paise
                 FROM sale_return_lines rl JOIN sale_returns sr ON sr.id = rl.sale_return_id
                 ORDER BY sr.id, rl.id",
            )?;
            let lines = legacy
                .query_map([], |r| {
                    let qty = r.get::<_, f64>(3)?;
                    let rate = r.get::<_, i64>(4)?;
                    let rounded = (qty * rate as f64).round();
                    let amount =
                        (qty.is_finite() && qty > 0.0 && rate >= 0 && rounded < i64::MAX as f64)
                            .then_some(rounded as i64);
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        amount,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut update =
                tx.prepare("UPDATE sale_return_lines SET refund_line_paise = ?1 WHERE id = ?2")?;
            for doc in lines.chunk_by(|a, b| a.1 == b.1) {
                // Trust the old rate formula only when it reconciles to the recorded payout/credit.
                if doc
                    .iter()
                    .try_fold(0i64, |sum, row| sum.checked_add(row.3?))
                    == Some(doc[0].2)
                {
                    for &(id, _, _, amount) in doc {
                        update.execute(rusqlite::params![amount, id])?;
                    }
                }
            }
        }
        tx.commit()
    }

    /// M-INLINE-050: unit codes on receipts are snapshots, not a fixed allowlist.
    fn allow_catalog_sale_units(
        conn: &Connection,
        original_seq: Option<i64>,
    ) -> rusqlite::Result<()> {
        const OLD_CHECK: &str = " CHECK(unit_type IN ('pcs','mtr','kg'))";
        const COLUMNS: &str = "id, sale_id, kind, item_id, formula_id, display_name, qty, price, \
                               unit_type, line_discount, shade_note, line_order, created_at, created_by";
        let ddl: String = conn.query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'sale_items'",
            [],
            |row| row.get(0),
        )?;
        if !ddl.contains(OLD_CHECK) {
            return Ok(());
        }
        // Historical timestamp rebuilds omitted this check. Keep it where installed.
        let discount_check = if ddl.contains("CHECK(line_discount >= 0)") {
            " CHECK(line_discount >= 0)"
        } else {
            ""
        };

        // Drop the original without renaming it first, so return FKs still target sale_items.
        conn.pragma_update(None, "foreign_keys", false)?;
        let result = (|| {
            let tx = rusqlite::Transaction::new_unchecked(
                conn,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let live_seq: Option<i64> = tx.query_row(
                "SELECT max(seq) FROM sqlite_sequence WHERE name = 'sale_items'",
                [],
                |r| r.get(0),
            )?;
            tx.execute_batch(&format!(
                "CREATE TABLE sale_items_m050 (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     sale_id INTEGER NOT NULL REFERENCES sales(id) ON DELETE NO ACTION,
                     kind TEXT NOT NULL DEFAULT 'item' CHECK(kind IN ('item','formula')),
                     item_id INTEGER REFERENCES items(id) ON DELETE NO ACTION,
                     formula_id INTEGER REFERENCES formulas(id) ON DELETE NO ACTION,
                     display_name TEXT,
                     qty REAL NOT NULL CHECK(qty > 0),
                     price INTEGER NOT NULL CHECK(price >= 0),
                     unit_type TEXT NOT NULL DEFAULT 'pcs',
                     line_discount INTEGER NOT NULL DEFAULT 0{discount_check},
                     shade_note TEXT,
                     line_order INTEGER NOT NULL DEFAULT 0,
                     created_at INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER) * 1000),
                     created_by INTEGER REFERENCES users(id) ON DELETE NO ACTION
                 );
                 INSERT INTO sale_items_m050 ({COLUMNS}) SELECT {COLUMNS} FROM sale_items;
                 DROP TABLE sale_items;
                 ALTER TABLE sale_items_m050 RENAME TO sale_items;
                 CREATE INDEX idx_sale_items_sale_id ON sale_items(sale_id);
                 CREATE INDEX idx_sale_items_item_id ON sale_items(item_id);
                 CREATE INDEX idx_sale_items_formula_id ON sale_items(formula_id);"
            ))?;
            if let Some(seq) = original_seq.max(live_seq) {
                let changed = tx.execute(
                    "UPDATE sqlite_sequence SET seq = max(seq, ?1) WHERE name = 'sale_items'",
                    [seq],
                )?;
                if changed == 0 {
                    tx.execute(
                        "INSERT INTO sqlite_sequence(name, seq) VALUES ('sale_items', ?1)",
                        [seq],
                    )?;
                }
            }
            if tx.prepare("PRAGMA foreign_key_check")?.exists([])? {
                return Err(rusqlite::Error::SqliteFailure(
                    rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY),
                    Some("Foreign key check failed during sale unit migration".into()),
                ));
            }
            tx.commit()
        })();
        conn.pragma_update(None, "foreign_keys", true)?;
        result
    }

    /// Return `true` when the database at `conn` has never been initialised.
    ///
    /// "Fresh" means: neither `_rusqlite_migrations` nor any user table
    /// exists.  This is safe to call after the SQLCipher key + cipher
    /// PRAGMAs have been applied.
    fn is_fresh_database(conn: &Connection) -> Result<bool, rusqlite::Error> {
        // Check if the rusqlite_migration tracking table exists.
        let has_migrations: bool = conn.query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master \
             WHERE type='table' AND name='_rusqlite_migrations'",
            [],
            |r| r.get(0),
        )?;
        if has_migrations {
            return Ok(false);
        }

        // No migration table — check for any user table.
        let has_user_tables: bool = conn.query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master \
             WHERE type='table' \
               AND name NOT LIKE 'sqlite_%' \
               AND name != '_rusqlite_migrations'",
            [],
            |r| r.get(0),
        )?;
        Ok(!has_user_tables)
    }

    /// Return `true` when the database was bootstrapped with `schema_final.sql`
    /// (indicated by the `_schema_final_applied` marker table). Such databases
    /// take the normal open path. A database without the marker is never
    /// wiped, migrated, or guessed — it is refused with a stable error.
    fn has_final_schema(conn: &Connection) -> Result<bool, rusqlite::Error> {
        conn.query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master \
             WHERE type='table' AND name='_schema_final_applied'",
            [],
            |r| r.get(0),
        )
    }

    /// M-INLINE-039: convert the legacy `TEXT` timestamp columns to `INTEGER`
    /// epoch-ms. Commit b130465 flipped these 12 columns to INTEGER in
    /// `schema_final.sql` and switched every Rust consumer to
    /// `r.get::<_, i64>(..)`, but shipped no conversion for databases created
    /// before that, so those still hit `InvalidColumnType` at runtime.
    ///
    /// Idempotent: each table's timestamp columns are probed via
    /// `pragma_table_info` and the table is skipped when they already declare
    /// INTEGER — fresh, fully-migrated and half-migrated databases all
    /// converge. Each rebuild runs inside a `SAVEPOINT` so a crash between the
    /// `DROP` and the `RENAME` cannot lose the table.
    ///
    /// ponytail: stored text is read as UTC — plain `strftime('%s', col)`, no
    /// `'localtime'` modifier. Rows written before 7dcebea in `customers` /
    /// `formulas` / `sales` / `sale_items` used `datetime('now','localtime')`
    /// and are indistinguishable per-row from the UTC ones written after, so
    /// their converted `created_at` can be off by the local UTC offset. That is
    /// display-only drift: day-close and every report group by the separate
    /// logical `sales.date` / `day_close.day` column, never by these
    /// `created_at` values (verified in commands/reports.rs and
    /// commands/day_close.rs). Unparseable or NULL text collapses to 0 (epoch)
    /// because the target column is `NOT NULL`.
    pub fn migrate_text_timestamps_to_ms(conn: &Connection) -> Result<(), rusqlite::Error> {
        const MS: &str = "INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER) * 1000)";
        // (table, timestamp columns, full column list, CREATE body).
        // The column list is named on BOTH sides of the copy because the live
        // column *order* differs between schema_final and the M-INLINE-018/020
        // rebuilds (display_name moved) — `SELECT *` would silently misalign.
        let tables: &[(&str, &[&str], &[&str], String)] = &[
            (
                "customers",
                &["created_at", "updated_at"],
                &["id", "name", "phone", "customer_type_id", "is_flagged",
                  "opening_balance_paise", "notes", "is_active", "created_at",
                  "updated_at", "created_by", "updated_by"],
                format!(
                    "id INTEGER PRIMARY KEY AUTOINCREMENT,\
                     name TEXT NOT NULL,\
                     phone TEXT,\
                     customer_type_id INTEGER REFERENCES customer_types(id) ON DELETE NO ACTION,\
                     is_flagged INTEGER NOT NULL DEFAULT 0 CHECK(is_flagged IN (0,1)),\
                     opening_balance_paise INTEGER NOT NULL DEFAULT 0 CHECK(opening_balance_paise >= 0),\
                     notes TEXT,\
                     is_active INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),\
                     created_at {MS},\
                     updated_at {MS},\
                     created_by INTEGER REFERENCES users(id) ON DELETE NO ACTION,\
                     updated_by INTEGER REFERENCES users(id) ON DELETE NO ACTION"
                ),
            ),
            (
                "formulas",
                &["created_at"],
                &["id", "id_code", "name", "with_base", "base_item_id",
                  "retail_price_paise", "is_active", "created_at", "created_by"],
                format!(
                    "id INTEGER PRIMARY KEY AUTOINCREMENT,\
                     id_code TEXT NOT NULL UNIQUE,\
                     name TEXT,\
                     with_base INTEGER NOT NULL DEFAULT 0 CHECK(with_base IN (0,1)),\
                     base_item_id INTEGER REFERENCES items(id) ON DELETE SET NULL,\
                     retail_price_paise INTEGER NOT NULL CHECK(retail_price_paise >= 0),\
                     is_active INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),\
                     created_at {MS},\
                     created_by INTEGER REFERENCES users(id) ON DELETE NO ACTION"
                ),
            ),
            (
                "sales",
                &["created_at", "updated_at"],
                &["id", "no", "customer_id", "date", "status", "subtotal",
                  "bill_discount", "total", "paid_amount", "payment_modes_json",
                  "validity_days", "converted_from_id", "user_id", "created_at",
                  "updated_at", "created_by", "updated_by"],
                format!(
                    "id INTEGER PRIMARY KEY AUTOINCREMENT,\
                     no TEXT NOT NULL UNIQUE,\
                     customer_id INTEGER REFERENCES customers(id) ON DELETE NO ACTION,\
                     date TEXT NOT NULL DEFAULT '',\
                     status TEXT NOT NULL DEFAULT 'quotation' CHECK(status IN ('quotation','final','fbill','held')),\
                     subtotal INTEGER NOT NULL DEFAULT 0,\
                     bill_discount INTEGER NOT NULL DEFAULT 0,\
                     total INTEGER NOT NULL DEFAULT 0,\
                     paid_amount INTEGER NOT NULL DEFAULT 0,\
                     payment_modes_json TEXT NOT NULL DEFAULT '[]',\
                     validity_days INTEGER,\
                     converted_from_id INTEGER REFERENCES sales(id) ON DELETE NO ACTION,\
                     user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE NO ACTION,\
                     created_at {MS},\
                     updated_at {MS},\
                     created_by INTEGER REFERENCES users(id) ON DELETE NO ACTION,\
                     updated_by INTEGER REFERENCES users(id) ON DELETE NO ACTION"
                ),
            ),
            (
                "sale_items",
                &["created_at"],
                &["id", "sale_id", "kind", "item_id", "formula_id", "display_name",
                  "qty", "price", "unit_type", "line_discount", "shade_note",
                  "line_order", "created_at", "created_by"],
                format!(
                    "id INTEGER PRIMARY KEY AUTOINCREMENT,\
                     sale_id INTEGER NOT NULL REFERENCES sales(id) ON DELETE NO ACTION,\
                     kind TEXT NOT NULL DEFAULT 'item' CHECK(kind IN ('item','formula')),\
                     item_id INTEGER REFERENCES items(id) ON DELETE NO ACTION,\
                     formula_id INTEGER REFERENCES formulas(id) ON DELETE NO ACTION,\
                     display_name TEXT,\
                     qty REAL NOT NULL CHECK(qty > 0),\
                     price INTEGER NOT NULL CHECK(price >= 0),\
                     unit_type TEXT NOT NULL DEFAULT 'pcs' CHECK(unit_type IN ('pcs','mtr','kg')),\
                     line_discount INTEGER NOT NULL DEFAULT 0,\
                     shade_note TEXT,\
                     line_order INTEGER NOT NULL DEFAULT 0,\
                     created_at {MS},\
                     created_by INTEGER REFERENCES users(id) ON DELETE NO ACTION"
                ),
            ),
            (
                "sale_units",
                &["created_at", "updated_at"],
                &["id", "code", "label", "quantity_precision", "is_active",
                  "created_at", "updated_at"],
                format!(
                    "id INTEGER PRIMARY KEY AUTOINCREMENT,\
                     code TEXT NOT NULL UNIQUE,\
                     label TEXT NOT NULL,\
                     quantity_precision INTEGER NOT NULL DEFAULT 0,\
                     is_active INTEGER NOT NULL DEFAULT 1,\
                     created_at {MS},\
                     updated_at {MS}"
                ),
            ),
            (
                "purchase_units",
                &["created_at", "updated_at"],
                &["id", "label", "is_active", "created_at", "updated_at"],
                format!(
                    "id INTEGER PRIMARY KEY AUTOINCREMENT,\
                     label TEXT NOT NULL UNIQUE,\
                     is_active INTEGER NOT NULL DEFAULT 1,\
                     created_at {MS},\
                     updated_at {MS}"
                ),
            ),
            (
                "item_purchase_packaging",
                &["created_at", "updated_at"],
                &["id", "item_id", "purchase_unit_id", "qty_per_purchase_unit",
                  "created_at", "updated_at"],
                format!(
                    "id INTEGER PRIMARY KEY AUTOINCREMENT,\
                     item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,\
                     purchase_unit_id INTEGER NOT NULL REFERENCES purchase_units(id),\
                     qty_per_purchase_unit REAL NOT NULL DEFAULT 1.0,\
                     created_at {MS},\
                     updated_at {MS},\
                     UNIQUE(item_id, purchase_unit_id)"
                ),
            ),
        ];

        for (table, ts_cols, cols, ddl) in tables {
            // Idempotency probe: nothing to do when the table is absent or its
            // timestamp columns are already INTEGER.
            let stale: bool = conn
                .query_row(
                    &format!(
                        "SELECT COUNT(*) > 0 FROM pragma_table_info('{table}') \
                         WHERE name IN ('created_at','updated_at') AND UPPER(type) <> 'INTEGER'"
                    ),
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !stale {
                continue;
            }

            // The copy list is hardcoded, so a column added to this table by a
            // later migration would be silently dropped here. Refuse instead.
            let live: Vec<String> = {
                let mut stmt =
                    conn.prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))?;
                let v = stmt
                    .query_map([], |r| r.get(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                v
            };
            if let Some(missing) = live.iter().find(|c| !cols.contains(&c.as_str())) {
                return Err(rusqlite::Error::InvalidParameterName(format!(
                    "M-039: {table}.{missing} is not in the copy list;                      add it before this migration can run"
                )));
            }

            // `DROP TABLE` takes the table's indexes with it — snapshot them.
            let indexes: Vec<String> = {
                let mut stmt = conn.prepare(
                    "SELECT sql FROM sqlite_master \
                     WHERE type='index' AND tbl_name=?1 AND sql IS NOT NULL",
                )?;
                let v = stmt
                    .query_map([*table], |r| r.get(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                v
            };

            let select = cols
                .iter()
                .map(|c| {
                    if ts_cols.contains(c) {
                        // Already-numeric values pass straight through (a
                        // half-migrated table, or ms stored as text); datetime
                        // text becomes epoch-ms; NULL / garbage collapses to 0
                        // because the target column is NOT NULL. The typeof
                        // guard matters: `strftime('%s', 0)` reads 0 as a
                        // Julian day and would return -210866760000.
                        format!(
                            "CASE WHEN typeof({c}) IN ('integer','real') THEN CAST({c} AS INTEGER) \
                             ELSE COALESCE(CAST(strftime('%s', {c}) AS INTEGER) * 1000, \
                                           CAST({c} AS INTEGER), 0) END"
                        )
                    } else {
                        (*c).to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            let collist = cols.join(", ");

            // `PRAGMA foreign_keys` is a no-op inside a transaction, so it must
            // be set before the SAVEPOINT opens one.
            conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
            conn.execute_batch("SAVEPOINT m039;")?;
            let rebuilt = (|| -> Result<(), rusqlite::Error> {
                conn.execute_batch(&format!(
                    "DROP TABLE IF EXISTS {table}_m039;\
                     CREATE TABLE {table}_m039 ({ddl});\
                     INSERT INTO {table}_m039 ({collist}) SELECT {select} FROM {table};\
                     DROP TABLE {table};\
                     ALTER TABLE {table}_m039 RENAME TO {table};"
                ))?;
                for sql in &indexes {
                    conn.execute_batch(&format!("{sql};"))?;
                }
                Ok(())
            })();
            match rebuilt {
                Ok(()) => conn.execute_batch("RELEASE m039;")?,
                Err(e) => {
                    let _ = conn.execute_batch("ROLLBACK TO m039; RELEASE m039;");
                    let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
                    return Err(e);
                }
            }
            conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        }
        Ok(())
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
        debug_assert!(Self::is_fresh_database(&conn)?);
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
    /// `migrations::tests::test_migrations_idempotent` uses
    /// `PRAGMA key = 'test'` (string mode) and never exercises prod cipher.
    /// This test fills that gap. If it fails, the failure message is the
    /// real reason `first_launch_setup` errors out on the wizard's final step.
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
    /// M-INLINE-046: Close Day drafts are keyed per day, on a fresh DB and on
    /// one that still has the old drafts CHECK; existing drafts survive.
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

            c.execute_batch(
                "DROP TABLE drafts;
                 CREATE TABLE drafts (
                   id INTEGER PRIMARY KEY AUTOINCREMENT,
                   user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE NO ACTION,
                   form_type TEXT NOT NULL CHECK(form_type IN ('sale','sale-final','sale-fbill','sale-quotation','purchase','return')),
                   data_json TEXT NOT NULL DEFAULT '{}',
                   created_at INTEGER NOT NULL,
                   updated_at INTEGER NOT NULL,
                   UNIQUE(user_id, form_type)
                 );
                 INSERT INTO drafts (user_id, form_type, data_json, created_at, updated_at) VALUES (1, 'sale', '{\"a\":1}', 0, 0);",
            )?;
            assert!(c.execute(insert, ["day_close:2026-09-21"]).is_err());
            Db::run_inline_migrations(c)?;
            c.execute(insert, ["day_close:2026-09-21"])?;
            let kept: String = c.query_row("SELECT data_json FROM drafts WHERE form_type = 'sale'", [], |r| r.get(0))?;
            assert_eq!(kept, "{\"a\":1}");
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
