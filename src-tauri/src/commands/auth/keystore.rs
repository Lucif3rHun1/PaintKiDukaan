//! Auth slice — encrypted keystore sidecar.
//!
//! MEMORY-ONLY plaintext: the sidecar file on disk is always the OS-sealed
//! (DPAPI/keyring) envelope. Plaintext exists only in private heap buffers
//! (`Zeroizing<Vec<u8>>`) and inside a `Connection::open_in_memory` database
//! populated via `deserialize_read_exact` / published via `serialize` (the
//! `serialize` rusqlite feature — no new crate). No plaintext keystore file is
//! EVER created: not on open, not on seal, not on canonical migration, not on
//! crash. The legacy `pkb-ks-*` tempdir sweeper below only shreds leftovers
//! from pre-redesign runs; new code creates zero files matching it.
//!
//! Confidentiality limits (disclosed, not promised away):
//! - SQLite `FREEONCLOSE`/`sqlite3_free` frees the deserialized buffer WITHOUT
//!   zeroizing it — freed-heap residue is outside this module's reach. Our own
//!   `Zeroizing` buffers are wiped on every return path.
//! - `Connection::serialize` may hand back a shared (`NOCOPY`) view; we copy
//!   it into an owned `Zeroizing<Vec<u8>>` and drop the borrow BEFORE closing
//!   the connection (use-after-close / UAF otherwise).
//! - `deserialize_read_exact` failure paths can leave SQLite owning the malloc
//!   buffer (bounded by the 16 MiB plaintext cap — upstream behavior, not
//!   freed-hacked here).
//! - A live-RAM reader (root/admin, process dump) can read the open in-memory
//!   DB and heap buffers. That is NOT preventable from inside the process and
//!   is explicitly out of scope.
//! - The app DEK, SQLCipher page cache and JS strings in other layers are
//!   separate upstream residue outside this file.

use std::io::{Cursor, Read as _};
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::crypto::wrap;
use crate::db;
use crate::db::keywrap::{self, KeywrapRow};
use crate::error::AppError;
use crate::security::dpapi_keystore;
use sha2::Digest as _;
use zeroize::Zeroizing;

/// Plaintext (decrypted inner image) cap: refused, never truncated.
const PLAIN_MAX: usize = 16 * 1024 * 1024;
/// Sealed (on-disk envelope) cap: plaintext cap + envelope overhead bound.
const SEALED_MAX: u64 = (16 + 2) as u64 * 1024 * 1024;
/// Expected magic of the DECRYPTED inner image (valid SQLite container).
const SQLITE_MAGIC: &[u8] = b"SQLite format 3\x00";

pub(crate) fn keystore_path(db_path: &Path) -> PathBuf {
    let mut p = db_path.to_path_buf();
    p.set_extension("keystore");
    p
}

/// Migrated keystore name (`<db>.<ks_ext>`, opaque hash extension). Older
/// installs carry the keywrap here after `migrate_legacy_names`; the runtime
/// canonical name above is what new installs (and writers) use.
pub(crate) fn migrated_keystore_path(db_path: &Path) -> PathBuf {
    let mut p = db_path.to_path_buf();
    p.set_extension(crate::security::app_paths::ks_ext());
    p
}

/// Where the keystore for `db_path` should be read from.
///
/// - `Canonical`: the runtime `<db>.keystore` exists, or neither file exists
///   (first launch — opening creates it).
/// - `FallbackReadOnly`: only the migrated name exists. It is opened
///   read-only and never written back: the original is preserved byte-for-byte
///   and writers go through [`ensure_canonical_keystore`] instead.
#[derive(Debug)]
pub(crate) enum KeystoreResolution {
    Canonical(PathBuf),
    FallbackReadOnly(PathBuf),
}

/// Resolve which keystore file to read, without decrypting anything.
///
/// Both files existing with different bytes is AMBIGUOUS (sealed envelopes
/// are non-deterministic, so byte inequality cannot prove a content conflict
/// — and byte equality cannot be assumed either): fail closed with a stable
/// error and preserve both. Never deletes, moves, or overwrites.
pub(crate) fn resolve_keystore_path(db_path: &Path) -> Result<KeystoreResolution, AppError> {
    let canonical = keystore_path(db_path);
    let migrated = migrated_keystore_path(db_path);
    let canonical_exists = canonical.exists();
    let migrated_exists = migrated.exists();
    match (canonical_exists, migrated_exists) {
        (true, true) => {
            let a = read_bounded(&canonical, SEALED_MAX).map_err(|_| {
                AppError::Conflict(
                    "two keystores differ for this database; nothing was changed — recover manually"
                        .into(),
                )
            })?;
            let b = read_bounded(&migrated, SEALED_MAX).map_err(|_| {
                AppError::Conflict(
                    "two keystores differ for this database; nothing was changed — recover manually"
                        .into(),
                )
            })?;
            if a == b {
                return Ok(KeystoreResolution::Canonical(canonical));
            }
            // Possibly our own stale original: prove it via the migration
            // marker recorded at re-seal time. Anything else is a genuine
            // fork — fail closed and preserve both.
            if migration_proves_stale(&canonical, &b) {
                return Ok(KeystoreResolution::Canonical(canonical));
            }
            Err(AppError::Conflict(
                "two keystores differ for this database; nothing was changed — recover manually"
                    .into(),
            ))
        }
        (true, false) | (false, false) => Ok(KeystoreResolution::Canonical(canonical)),
        (false, true) => Ok(KeystoreResolution::FallbackReadOnly(migrated)),
    }
}

/// True when the canonical file carries a migration marker whose hash matches
/// the current migrated bytes: the leftover is then provably the known-stale
/// source, not a conflicting fork. Read-only throughout — the check itself
/// never seals anything back.
fn migration_proves_stale(canonical: &Path, migrated_bytes: &[u8]) -> bool {
    let conn = match open_keystore_read_only(canonical) {
        Ok(c) => c,
        Err(_) => return false,
    };
    let ok = match migration_provenance(&conn) {
        Some(hash) => hash == sha2::Sha256::digest(migrated_bytes).to_vec(),
        None => false,
    };
    drop(conn);
    ok
}

/// Ensure the canonical keystore exists, migrating the migrated original
/// WITHOUT touching or deleting it.
///
/// The fallback is read into memory (bounded), decrypted, validated
/// (SQLite inner magic + cap), and the full canonical image — schema + rows +
/// provenance marker — is built in a second in-memory connection, serialized
/// while that connection is alive, and sealed ONCE under the canonical
/// `db_id`. Only then is the new file published via a same-directory temp
/// file + fsync + no-clobber commit + directory fsync. A crash before the
/// commit leaves NO canonical file (a retry re-migrates from the untouched
/// original); a crash after leaves a complete sealed file with its marker. No
/// post-publish reopen/write exists, so a truncated canonical is
/// unrepresentable. A concurrent winner is never overwritten — publish fails
/// closed and preserves it. Zero plaintext files at every step; the migrated
/// source is never mutated.
pub(crate) fn ensure_canonical_keystore(db_path: &Path) -> Result<PathBuf, AppError> {
    let canonical = keystore_path(db_path);
    if canonical.exists() {
        return Ok(canonical);
    }
    let migrated = migrated_keystore_path(db_path);
    if !migrated.exists() {
        return Ok(canonical);
    }
    // Single read: THESE bytes are hashed AND decrypted. A second read here
    // would race a concurrent writer and could record provenance for bytes
    // that were never decrypted.
    let migrated_bytes = read_bounded(&migrated, SEALED_MAX)?;
    if dpapi_keystore::is_sqlite_plaintext(&migrated_bytes) {
        return Err(AppError::Crypto(
            "keystore is not encrypted — refusing to open. Restore from recovery.".into(),
        ));
    }
    let migrated_hash: Vec<u8> = sha2::Sha256::digest(&migrated_bytes).to_vec();
    let plaintext = Zeroizing::new(dpapi_keystore::decrypt_keystore(
        &migrated_bytes,
        &migrated.to_string_lossy(),
    )?);
    drop(migrated_bytes);
    check_plain_image(&plaintext)?;

    // Build the complete canonical image in memory — schema + rows +
    // provenance — then serialize it while the connection is still alive.
    let mut work = Connection::open_in_memory().map_err(AppError::Db)?;
    work.deserialize_read_exact(
        rusqlite::MAIN_DB,
        Cursor::new(plaintext.as_slice()),
        plaintext.len(),
        false,
    )
    .map_err(AppError::Db)?;
    drop(plaintext);
    quick_check(&work)?;
    work.execute_batch(db::keywrap::KEYSTORE_SCHEMA)
        .map_err(AppError::Db)?;
    db::keywrap::migrate_keystore_schema(&work).map_err(AppError::Db)?;
    work.execute_batch(
        "CREATE TABLE IF NOT EXISTS _provenance (id INTEGER PRIMARY KEY CHECK (id = 1), migrated_sha256 BLOB NOT NULL);",
    )
    .map_err(AppError::Db)?;
    work.execute(
        "INSERT OR REPLACE INTO _provenance (id, migrated_sha256) VALUES (1, ?1)",
        [migrated_hash],
    )
    .map_err(AppError::Db)?;
    #[cfg(test)]
    failpoint(FailStage::AfterScratchSeal)?;
    // Borrow the serialized view ONLY inside this block: copy it out, enforce
    // the cap, drop the borrow, and only then close the connection.
    let finished: Zeroizing<Vec<u8>> = {
        let data = work.serialize(rusqlite::MAIN_DB).map_err(AppError::Db)?;
        let bytes: &[u8] = &data;
        if bytes.len() > PLAIN_MAX {
            return Err(AppError::Crypto(
                "keystore image too large — refusing to seal".into(),
            ));
        }
        let owned = Zeroizing::new(bytes.to_vec());
        drop(data);
        owned
    };
    work.close().map_err(|(_, e)| AppError::Db(e))?;
    // Single seal, under the CANONICAL db_id (the seal is path-bound).
    let encrypted = dpapi_keystore::encrypt_keystore(&finished, &canonical.to_string_lossy())?;
    drop(finished);
    #[cfg(test)]
    failpoint(FailStage::BeforePublish)?;

    publish_no_clobber(&canonical, &encrypted, || Ok(()))?;
    Ok(canonical)
}

/// Atomically publish `bytes` at `canonical` WITHOUT overwriting an existing
/// file: `rename` alone would silently replace an unknown canonical on Unix,
/// so the temp file is committed with no-clobber semantics and a concurrent
/// winner (or any other pre-existing file) is preserved with a fail-closed
/// Conflict. The migrated original is never touched here.
fn publish_no_clobber(
    canonical: &Path,
    bytes: &[u8],
    before_publish: impl FnOnce() -> Result<(), AppError>,
) -> Result<(), AppError> {
    use std::io::Write as _;
    if canonical.exists() {
        return Err(AppError::Conflict(
            "two keystores differ for this database; nothing was changed — recover manually".into(),
        ));
    }
    let parent = canonical
        .parent()
        .ok_or_else(|| AppError::Internal("keystore path has no parent".into()))?;
    let mut tmp = tempfile::Builder::new()
        .prefix(".keystore-")
        .suffix(".tmp")
        .tempfile_in(parent)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o600))?;
    }
    tmp.write_all(bytes)?;
    tmp.flush()?;
    tmp.as_file().sync_all()?;
    #[cfg(test)]
    failpoint(FailStage::AfterTempWrite)?;
    before_publish()?;
    match tmp.persist_noclobber(canonical) {
        Ok(_) => {}
        Err(e) => {
            // Someone published first: keep their bytes, drop our sealed temp
            // (ciphertext only — no shred needed), fail closed.
            drop(e.file);
            return Err(AppError::Conflict(
                "two keystores differ for this database; nothing was changed — recover manually"
                    .into(),
            ));
        }
    }
    // Directory fsync so the new entry survives a power cut. Unix only:
    // Windows has no openable directory handle for this.
    #[cfg(unix)]
    {
        let dir = std::fs::File::open(parent)?;
        dir.sync_all()?;
    }
    Ok(())
}

/// Atomically replace a KNOWN canonical file: the on-disk bytes must still
/// hash to `expected_hash` (captured from the exact bytes opened). Serialize
/// compare and publish among this process's keystore writers. An external
/// writer can still race after the comparison. Uses same-dir temp + fsync +
/// rename-over + dir fsync
/// (Unix); the old file stays complete until the rename commits. Controller
/// power-loss atomicity cannot be guaranteed. Windows: `persist` rename-over
/// semantics are platform-dependent and UNVERIFIED here — a replace failure
/// surfaces as a typed error with the original preserved, never truncated.
fn publish_replace_known(
    canonical: &Path,
    expected_hash: &[u8],
    bytes: &[u8],
    before_publish: impl FnOnce() -> Result<(), AppError>,
) -> Result<(), AppError> {
    use std::io::Write as _;
    let parent = canonical
        .parent()
        .ok_or_else(|| AppError::Internal("keystore path has no parent".into()))?;
    let mut tmp = tempfile::Builder::new()
        .prefix(".keystore-")
        .suffix(".tmp")
        .tempfile_in(parent)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o600))?;
    }
    tmp.write_all(bytes)?;
    tmp.flush()?;
    tmp.as_file().sync_all()?;

    static PUBLISH: parking_lot::Mutex<()> = parking_lot::const_mutex(());
    let _publish = PUBLISH.lock();
    let conflict = || {
        AppError::Conflict(
            "keystore changed under this connection; nothing was changed — recover manually".into(),
        )
    };
    let current = read_bounded(canonical, SEALED_MAX).map_err(|_| conflict())?;
    if sha2::Sha256::digest(&current).to_vec() != expected_hash {
        return Err(conflict());
    }
    drop(current);

    before_publish()?;
    match tmp.persist(canonical) {
        Ok(_) => {}
        Err(e) => {
            // Preserve the original: report a typed error, never truncate.
            // (On Windows an existing target may refuse the replace; the temp
            // is dropped and the on-disk file is untouched.)
            drop(e.file);
            return Err(AppError::Internal(
                "keystore atomic replace failed; original preserved".into(),
            ));
        }
    }
    #[cfg(unix)]
    {
        let dir = std::fs::File::open(parent)?;
        dir.sync_all()?;
    }
    Ok(())
}

/// Test-only crash-fault injector for the migration window. Production code
/// never sets it; it carries no secrets and touches no credentials.
#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FailStage {
    AfterScratchSeal,
    AfterTempWrite,
    BeforePublish,
}

#[cfg(test)]
thread_local! {
    /// Armed crash fault for the next migration ON THIS THREAD. Thread
    /// local, so a test running the same migration on another thread cannot
    /// trip over an armed fault.
    static MIGRATE_FAIL: std::cell::Cell<Option<FailStage>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn failpoint(stage: FailStage) -> Result<(), AppError> {
    if MIGRATE_FAIL.with(|armed| armed.get()) == Some(stage) {
        return Err(AppError::Internal("keystore migrate failpoint".into()));
    }
    Ok(())
}

/// SHA-256 of the migrated file this canonical was proven to come from, if
/// the migration marker was recorded.
fn migration_provenance(conn: &rusqlite::Connection) -> Option<Vec<u8>> {
    conn.query_row(
        "SELECT migrated_sha256 FROM _provenance WHERE id = 1",
        [],
        |r| r.get(0),
    )
    .ok()
}

/// Prefix for the private tempdir holding a decrypted keystore, so a leftover
/// from a killed process is identifiable and sweepable.
const TEMP_DIR_PREFIX: &str = "pkb-ks-";

/// Secure-delete decrypted keystore tempfiles left behind by a previous run.
///
/// LEGACY cleanup only: pre-redesign runs decrypted the sidecar into
/// `<tmp>/pkb-ks-*/keystore.sqlite`, and `Drop` never runs on a hard kill.
/// New code creates ZERO files under this prefix — this sweep only shreds
/// leftovers from old binaries. Runs once per process.
fn sweep_stale_keystore_temps() {
    static SWEPT: std::sync::Once = std::sync::Once::new();
    SWEPT.call_once(|| {
        let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
            return;
        };
        let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(300);
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir()
                || !path
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with(TEMP_DIR_PREFIX))
            {
                continue;
            }
            let still_live = entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|m| m > cutoff);
            if still_live {
                continue;
            }
            let _ = crate::security::anti_forensic::secure_delete(&path.join("keystore.sqlite"));
            let _ = std::fs::remove_dir_all(&path);
        }
    });
}

/// Bounded read: metadata pre-cap plus a `take(cap + 1)` contents read so a
/// file grown between the metadata check and the read still fails closed
/// instead of reading unboundedly. Never an unbounded `fs::read` after a
/// metadata-only check.
fn read_bounded(path: &Path, cap: u64) -> Result<Vec<u8>, AppError> {
    let len = std::fs::metadata(path).map_err(AppError::from)?.len();
    if len > cap {
        return Err(AppError::Crypto(
            "keystore blob too large — refusing to open. Restore from recovery.".into(),
        ));
    }
    let f = std::fs::File::open(path).map_err(AppError::from)?;
    let mut buf = Vec::new();
    f.take(cap + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > cap {
        return Err(AppError::Crypto(
            "keystore blob too large — refusing to open. Restore from recovery.".into(),
        ));
    }
    Ok(buf)
}

/// Validate a DECRYPTED inner image before it ever reaches SQLite:
/// plaintext cap (refuse, never truncate) + `SQLite format 3\0` magic.
/// The OUTER sealed envelope carrying SQLite magic is refused earlier by the
/// caller (plaintext sidecar, CWE-345/20). This checks the INNER image so a
/// malformed decode (and its known bounded-failure leak surface) is avoided.
/// No metadata/owner fields leak into the error.
fn check_plain_image(plain: &[u8]) -> Result<(), AppError> {
    if plain.len() > PLAIN_MAX {
        return Err(AppError::Crypto(
            "keystore image too large — refusing to open".into(),
        ));
    }
    if plain.len() < SQLITE_MAGIC.len() || &plain[..SQLITE_MAGIC.len()] != SQLITE_MAGIC {
        return Err(AppError::Crypto(
            "keystore is not encrypted — refusing to open. Restore from recovery.".into(),
        ));
    }
    Ok(())
}

/// Read-only integrity gate before `ensure_schema` touches the image:
/// `quick_check` must return exactly `ok`, otherwise the image is rejected
/// and the on-disk original is preserved (we never seal back a bad image —
/// seal only runs on close of a successfully opened connection).
fn quick_check(conn: &Connection) -> Result<(), AppError> {
    let mut ok = false;
    let mut stmt = conn.prepare("PRAGMA quick_check").map_err(AppError::Db)?;
    let mut rows = stmt.query([]).map_err(AppError::Db)?;
    while let Some(row) = rows.next().map_err(AppError::Db)? {
        let s: String = row.get(0).map_err(AppError::Db)?;
        if s != "ok" {
            return Err(AppError::Crypto(
                "keystore is not encrypted — refusing to open. Restore from recovery.".into(),
            ));
        }
        ok = true;
    }
    if !ok {
        return Err(AppError::Crypto(
            "keystore is not encrypted — refusing to open. Restore from recovery.".into(),
        ));
    }
    Ok(())
}

/// Guard over a decrypted in-memory keystore.
///
/// On creation: reads the encrypted blob (bounded), decrypts via
/// [`dpapi_keystore::decrypt_keystore`] into a zeroized heap buffer, checks
/// the inner SQLite magic + caps, and deserializes into a
/// `Connection::open_in_memory` database. The keystore file MUST be encrypted
/// — plaintext legacy files are refused outright (CWE-345/20).
///
/// On [`close`](Self::close): serializes the live connection into an owned
/// zeroized buffer (borrow dropped BEFORE the connection closes), closes the
/// connection, encrypts under the canonical `db_id`, and atomically publishes.
/// Absent-at-open targets publish no-clobber; known targets replace only
/// when the on-disk bytes still match the hash captured at open time.
///
/// Dropping a staging connection discards it. Only `close` publishes.
pub(crate) struct KeystoreConn {
    conn: Option<Connection>,
    original_path: PathBuf,
    db_id: String,
    /// SHA-256 of the exact sealed bytes opened (`None` when the file was
    /// absent at open). Gates the close-time publish: no second-read races.
    expected_hash: Option<Vec<u8>>,
    /// Write-back permission. A connection opened on the read-only fallback
    /// must NEVER seal back into it: `seal` is a no-op.
    writable: bool,
}

impl KeystoreConn {
    /// Close the connection and re-encrypt the keystore to the original path.
    /// Callers on write paths must call this to publish.
    pub fn close(mut self) -> Result<(), AppError> {
        self.seal_live(|| Ok(()))
    }

    pub(crate) fn discard(self) {
        drop(self);
    }

    /// Serialize while the connection is alive, then close, encrypt, and
    /// atomically publish. Correct borrow order: the `serialize` view is
    /// copied out and dropped BEFORE `conn.close()` (use-after-close
    /// otherwise). SQLite frees its buffer on close WITHOUT zeroizing —
    /// documented RAM residue (see module docs).
    fn seal_live(
        &mut self,
        before_publish: impl FnOnce() -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        let Some(conn) = self.conn.as_mut() else {
            return Ok(());
        };
        if !self.writable {
            return Ok(());
        }
        let plain: Zeroizing<Vec<u8>> = {
            let data = conn.serialize(rusqlite::MAIN_DB).map_err(AppError::Db)?;
            let bytes: &[u8] = &data;
            if bytes.len() > PLAIN_MAX {
                return Err(AppError::Crypto(
                    "keystore image too large — refusing to seal".into(),
                ));
            }
            let owned = Zeroizing::new(bytes.to_vec());
            drop(data);
            owned
        };
        // Borrow is gone: now close the connection.
        if let Some(conn) = self.conn.take() {
            conn.close().map_err(|(_, e)| AppError::Db(e))?;
        }
        let encrypted = dpapi_keystore::encrypt_keystore(&plain, &self.db_id)?;
        drop(plain);
        self.publish(&encrypted, before_publish)
    }

    fn publish(
        &self,
        encrypted: &[u8],
        before_publish: impl FnOnce() -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        match &self.expected_hash {
            None => {
                // Opened absent: only publish when still absent (no-clobber).
                publish_no_clobber(&self.original_path, encrypted, before_publish)
            }
            Some(hash) => {
                publish_replace_known(&self.original_path, hash, encrypted, before_publish)
            }
        }
    }
}

impl std::ops::Deref for KeystoreConn {
    type Target = Connection;
    // Deref trait requires &Connection; can't return Result.
    // This panic is unreachable: callers only deref while KeystoreConn is alive.
    fn deref(&self) -> &Connection {
        self.conn
            .as_ref()
            .expect("keystore connection already closed")
    }
}

/// Open (or create) the keystore and ensure the keywrap table exists.
///
/// Reads the encrypted keystore blob (bounded), decrypts it into a zeroized
/// heap buffer, validates the inner SQLite magic + caps, and deserializes it
/// into an in-memory SQLite connection. On explicit close the image is
/// re-serialized, re-encrypted and atomically published — no plaintext file at
/// any step.
///
/// Plaintext legacy keystores are REFUSED outright (CWE-345/20: an attacker
/// who can write the sidecar file could otherwise pre-place a SQLite file
/// with a chosen `pin_verifier` and unlock the real DB). First-launch
/// installs always create an encrypted keystore, so existing plaintext
/// sidecars only appear on hand-edited installs — those must wipe + restore
/// from recovery.
pub(crate) fn open_keystore(path: &Path) -> Result<KeystoreConn, AppError> {
    open_keystore_inner(path, true)
}

/// Open the keystore read-only: never writes back to `path`, even on
/// [`KeystoreConn::close`] or `Drop`. Used for the migrated-name fallback so
/// a read can never mutate an unknown original. The private in-memory copy
/// still gets `ensure_schema` (hence `deserialize` with `read_only = false`)
/// — the `writable = false` gate is what blocks write-back, not the
/// deserialization flag.
pub(crate) fn open_keystore_read_only(path: &Path) -> Result<KeystoreConn, AppError> {
    open_keystore_inner(path, false)
}

fn open_keystore_inner(path: &Path, writable: bool) -> Result<KeystoreConn, AppError> {
    if writable {
        sweep_stale_keystore_temps();
    }
    let db_id = path.to_string_lossy().to_string();

    if !path.exists() {
        let conn = Connection::open_in_memory().map_err(AppError::Db)?;
        conn.execute_batch(db::keywrap::KEYSTORE_SCHEMA)
            .map_err(AppError::Db)?;
        db::keywrap::migrate_keystore_schema(&conn).map_err(AppError::Db)?;
        return Ok(KeystoreConn {
            conn: Some(conn),
            original_path: path.to_path_buf(),
            db_id,
            expected_hash: None,
            writable,
        });
    }

    let raw = read_bounded(path, SEALED_MAX)?;
    if dpapi_keystore::is_sqlite_plaintext(&raw) {
        return Err(AppError::Crypto(
            "keystore is not encrypted — refusing to open. Restore from recovery.".into(),
        ));
    }
    let expected_hash = sha2::Sha256::digest(&raw).to_vec();
    // Decrypted plaintext lives in a zeroized-on-drop heap buffer.
    let plaintext = Zeroizing::new(dpapi_keystore::decrypt_keystore(&raw, &db_id)?);
    drop(raw);
    check_plain_image(&plaintext)?;

    let mut conn = Connection::open_in_memory().map_err(AppError::Db)?;
    conn.deserialize_read_exact(
        rusqlite::MAIN_DB,
        Cursor::new(plaintext.as_slice()),
        plaintext.len(),
        false,
    )
    .map_err(AppError::Db)?;
    drop(plaintext);
    quick_check(&conn)?;
    conn.execute_batch(db::keywrap::KEYSTORE_SCHEMA)
        .map_err(AppError::Db)?;
    db::keywrap::migrate_keystore_schema(&conn).map_err(AppError::Db)?;

    Ok(KeystoreConn {
        conn: Some(conn),
        original_path: path.to_path_buf(),
        db_id,
        expected_hash: Some(expected_hash),
        writable,
    })
}

/// Open the keystore for a database read, resolving the canonical vs.
/// migrated fallback. Writes must use [`open_keystore_for_db_write`].
pub(crate) fn open_keystore_for_db_read(db_path: &Path) -> Result<KeystoreConn, AppError> {
    match resolve_keystore_path(db_path)? {
        KeystoreResolution::Canonical(p) | KeystoreResolution::FallbackReadOnly(p) => {
            open_keystore_read_only(&p)
        }
    }
}

/// Open the keystore for a database write. Always the canonical file: a
/// migrated-only install is copied over first (original preserved), so reads
/// and writes can never fork into two keystores.
pub(crate) fn open_keystore_for_db_write(db_path: &Path) -> Result<KeystoreConn, AppError> {
    let canonical = match resolve_keystore_path(db_path)? {
        KeystoreResolution::Canonical(path) => path,
        KeystoreResolution::FallbackReadOnly(_) => ensure_canonical_keystore(db_path)?,
    };
    open_keystore(&canonical)
}

/// The keystore file the USB trust store lives in, if there is one.
///
/// The canonical `<db>.keystore` is preferred; an install that only carries
/// the migrated `<db>.<ks_ext>` name resolves to that file instead. A
/// missing store is an error — a missing sidecar is not a valid empty USB
/// policy.
pub(crate) fn usb_store_path(db_path: &Path) -> Result<PathBuf, AppError> {
    match resolve_keystore_path(db_path)? {
        KeystoreResolution::Canonical(path) if path.is_file() => Ok(path),
        KeystoreResolution::Canonical(_) => Err(AppError::NoKeywrap),
        KeystoreResolution::FallbackReadOnly(path) => Ok(path),
    }
}

/// Open the authority for an existing installation. A missing sidecar is
/// not a valid empty USB policy.
pub(crate) fn open_usb_store(db_path: &Path) -> Result<KeystoreConn, AppError> {
    let resolved = resolve_keystore_path(db_path)?;
    let conn = match resolved {
        KeystoreResolution::Canonical(path) | KeystoreResolution::FallbackReadOnly(path) => {
            open_keystore_read_only(&path)?
        }
    };
    if conn.expected_hash.is_none() {
        return Err(AppError::NoKeywrap);
    }
    keywrap::read_by_role(&conn, keywrap::PinRole::Real)?;
    Ok(conn)
}

/// Prove the USB trust store the caller read is still the live one.
///
/// The live store is whichever file the resolver names: the canonical
/// `<db>.keystore`, or — for an install that only carries the migrated name —
/// the migrated `<db>.<ks_ext>` file. A migrated-only install must not be
/// turned into a permanent blocker: an approval without "remember" changes
/// nothing on disk, so it only has to prove it read the current bytes.
pub(crate) fn verify_usb_store_current(
    db_path: &Path,
    conn: &KeystoreConn,
) -> Result<(), AppError> {
    let path = match resolve_keystore_path(db_path)? {
        KeystoreResolution::Canonical(path) | KeystoreResolution::FallbackReadOnly(path) => path,
    };
    let current = sha2::Sha256::digest(read_bounded(&path, SEALED_MAX)?);
    if conn.original_path == path && conn.expected_hash.as_deref() == Some(&current[..]) {
        Ok(())
    } else {
        Err(AppError::UsbSnapshotStale)
    }
}

/// Seal the exact opened image after the caller authorizes against it.
/// A migrated-only installation publishes a no-clobber canonical copy and
/// retains the original envelope.
pub(crate) fn commit_usb_store(
    db_path: &Path,
    mut conn: KeystoreConn,
    entries: Vec<keywrap::UsbEnrollment>,
    before_seal: impl Fn() -> Result<(), AppError>,
) -> Result<(), AppError> {
    let conflict = || AppError::Conflict("USB trust store changed".into());
    let current = resolve_keystore_path(db_path)?;
    match current {
        KeystoreResolution::Canonical(path) if path == conn.original_path => {}
        KeystoreResolution::FallbackReadOnly(path) if path == conn.original_path => {
            let hash = conn.expected_hash.take().ok_or_else(conflict)?;
            if sha2::Sha256::digest(read_bounded(&path, SEALED_MAX)?).to_vec() != hash {
                return Err(conflict());
            }
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS _provenance (
                   id INTEGER PRIMARY KEY CHECK (id = 1), migrated_sha256 BLOB NOT NULL
                 );",
            )?;
            conn.execute(
                "INSERT OR REPLACE INTO _provenance (id, migrated_sha256) VALUES (1, ?1)",
                [hash],
            )?;
            conn.original_path = keystore_path(db_path);
            conn.db_id = conn.original_path.to_string_lossy().into_owned();
        }
        _ => return Err(conflict()),
    }
    keywrap::write_usb_trust(&conn, entries)?;
    before_seal()?;
    conn.writable = true;
    conn.seal_live(before_seal)
}

/// Read the singleton keywrap row from the keystore.
pub(crate) fn read_keywrap_from_keystore(db_path: &Path) -> Result<KeywrapRow, AppError> {
    let conn = open_keystore_for_db_read(db_path)?;
    keywrap::read(&conn)
}

pub(crate) fn write_keywrap_to_keystore(db_path: &Path, row: &KeywrapRow) -> Result<(), AppError> {
    let conn = open_keystore_for_db_write(db_path)?;
    keywrap::upsert(&conn, row)?;
    conn.close()
}

pub(crate) fn read_lockout_from_keystore(db_path: &Path) -> Result<keywrap::LockoutRow, AppError> {
    let conn = open_keystore_for_db_read(db_path)?;
    keywrap::read_lockout(&conn, 1).map_err(AppError::Db)
}

pub(crate) fn write_lockout_to_keystore(
    db_path: &Path,
    row: &keywrap::LockoutRow,
) -> Result<(), AppError> {
    let conn = open_keystore_for_db_write(db_path)?;
    keywrap::write_lockout(&conn, row).map_err(AppError::Db)?;
    conn.close()
}

pub(crate) fn clear_lockout_keystore(db_path: &Path) -> Result<(), AppError> {
    let conn = open_keystore_for_db_write(db_path)?;
    keywrap::clear_lockout(&conn, 1).map_err(AppError::Db)?;
    conn.close()
}

/// Clear PIN failures while preserving the configured policy and (unless
/// the real owner authenticated) the escalation ladder.
pub(super) fn clear_pin_failures_keystore(
    db_path: &Path,
    reset_escalation: bool,
) -> Result<(), AppError> {
    let conn = open_keystore_for_db_write(db_path)?;
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE lockouts SET failed_attempts = 0, locked_until = NULL, deception_mode = 0
         WHERE user_id = 1",
        [],
    )?;
    if reset_escalation {
        keywrap::reset_lockout_count(&tx, 1)?;
    }
    tx.commit()?;
    conn.close()
}

pub fn default_lockout_row() -> keywrap::LockoutRow {
    keywrap::LockoutRow {
        user_id: 1,
        failed_attempts: 0,
        locked_until: None,
        wipe_on_next_fail: false,
        action: "timeout".to_string(),
        base_minutes: 15,
        deception_mode: 0,
    }
}

/// Encrypt the keystore blob with the DEK (CWE-312, CWE-732).
/// Returns `nonce(12) || ciphertext || tag(16)`.
pub fn encrypt_keystore_blob(dek: &[u8; 32], plaintext: &[u8]) -> Result<Vec<u8>, AppError> {
    wrap::encrypt_blob(dek, plaintext)
        .map_err(|e| AppError::Crypto(format!("keystore encryption failed: {e}")))
}

/// Decrypt the keystore blob with the DEK.
pub fn decrypt_keystore_blob(dek: &[u8; 32], ciphertext: &[u8]) -> Result<Vec<u8>, AppError> {
    wrap::decrypt_blob(dek, ciphertext)
        .map_err(|e| AppError::Crypto(format!("keystore decryption failed: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usb_trust_is_optional_bounded_and_only_committed_explicitly() {
        use keywrap::{read_usb_trust, write_usb_trust, UsbEnrollment, UsbTrustScope};

        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("test.db");
        let ks = keystore_path(&db);
        let conn = open_keystore_for_db_write(&db).unwrap();
        keywrap::upsert(&conn, &dummy_row()).unwrap();
        conn.close().unwrap();
        assert!(read_usb_trust(&open_keystore_for_db_read(&db).unwrap())
            .unwrap()
            .is_empty());

        let original = std::fs::read(&ks).unwrap();
        let conn = open_keystore_for_db_write(&db).unwrap();
        let entry = UsbEnrollment {
            enrollment_id: uuid::Uuid::new_v4(),
            scope: UsbTrustScope::Device,
            fingerprint: "a".repeat(64),
        };
        assert!(write_usb_trust(&conn, vec![entry.clone(), entry.clone()]).is_err());
        assert!(write_usb_trust(&conn, vec![entry.clone(); 257]).is_err());
        write_usb_trust(&conn, vec![entry.clone()]).unwrap();
        drop(conn);
        assert_eq!(std::fs::read(&ks).unwrap(), original);
        let publish_checks = std::cell::Cell::new(0);
        let err = commit_usb_store(
            &db,
            open_usb_store(&db).unwrap(),
            vec![entry.clone()],
            || {
                publish_checks.set(publish_checks.get() + 1);
                if publish_checks.get() == 1 {
                    Ok(())
                } else {
                    Err(AppError::UsbSnapshotStale)
                }
            },
        )
        .unwrap_err();
        assert!(matches!(err, AppError::UsbSnapshotStale));
        assert_eq!(publish_checks.get(), 2);
        assert_eq!(std::fs::read(&ks).unwrap(), original);
        let conn = open_keystore_for_db_write(&db).unwrap();
        write_usb_trust(&conn, vec![entry.clone()]).unwrap();
        conn.close().unwrap();
        let conn = open_keystore_for_db_read(&db).unwrap();
        assert_eq!(read_usb_trust(&conn).unwrap(), vec![entry]);
    }

    #[test]
    fn malformed_usb_trust_is_not_empty_and_not_reset_by_a_read() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("test.db");
        let ks = keystore_path(&db);
        for invalid in [
            "{}".into(),
            r#"{"version":2,"enrollments":[]}"#.into(),
            r#"{"version":1,"enrollments":[],"typo":0}"#.into(),
            " ".repeat(65537),
        ] {
            let conn = open_keystore_for_db_write(&db).unwrap();
            keywrap::upsert(&conn, &dummy_row()).unwrap();
            conn.pragma_update(None, "ignore_check_constraints", true)
                .unwrap();
            conn.execute("INSERT OR REPLACE INTO usb_trust VALUES (1, ?1)", [invalid])
                .unwrap();
            conn.close().unwrap();
            let before = std::fs::read(&ks).unwrap();
            assert!(open_keystore_for_db_read(&db)
                .and_then(|conn| keywrap::read_usb_trust(&conn))
                .is_err());
            assert_eq!(std::fs::read(&ks).unwrap(), before);
        }
    }

    fn test_db(dir: &std::path::Path, name: &str) -> PathBuf {
        dir.join(name)
    }

    fn dummy_row() -> KeywrapRow {
        KeywrapRow {
            id: 1,
            role: keywrap::PinRole::Real,
            pin_salt: vec![1u8; 32],
            pin_params: b"{}".to_vec(),
            pin_wrapped_dek: vec![2u8; 48],
            pin_verifier: vec![3u8; 32],
            rec_salt: vec![4u8; 32],
            rec_params: b"{}".to_vec(),
            rec_wrapped_dek: vec![5u8; 48],
            backup_salt: vec![6u8; 32],
            version: 1,
            created_at: 1,
            updated_at: 1,
        }
    }

    /// Serializes the migration tests: they all drive the same migration
    /// window and the same on-disk sweep.
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Arms one crash fault for the next migration on this thread and
    /// disarms on drop, so a panicking test cannot leak the fault into the
    /// next test.
    struct FailArm;

    impl FailArm {
        fn arm(stage: FailStage) -> Self {
            MIGRATE_FAIL.with(|armed| armed.set(Some(stage)));
            Self
        }
    }

    impl Drop for FailArm {
        fn drop(&mut self) {
            MIGRATE_FAIL.with(|armed| armed.set(None));
        }
    }

    fn seed_fallback(db: &std::path::Path) -> Vec<u8> {
        let migrated = migrated_keystore_path(db);
        {
            let conn = open_keystore(&migrated).expect("seed fallback");
            keywrap::upsert(&conn, &dummy_row()).unwrap();
            conn.close().unwrap();
        }
        std::fs::read(&migrated).unwrap()
    }

    fn no_stray_temps(dir: &std::path::Path) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            assert!(
                !name.starts_with(".keystore-"),
                "stray publish temp left behind: {name}"
            );
        }
    }

    /// New code must never create plaintext `pkb-ks-*` tempdirs or stray
    /// `keystore.sqlite` files: snapshot the live-temp candidates before and
    /// after, and require zero NEW matches (a whole-TMP scan would false-fire
    /// on other writers' files, so only the delta counts).
    /// Serializes the tests that watch the temp dir: they all create
    /// `pkb-ks-*` dirs, so two of them running at once make each other look
    /// like a plaintext leak.
    static PLAINTEXT_WATCH: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn no_new_plaintext_temps_during(f: impl FnOnce()) {
        let _guard = PLAINTEXT_WATCH.lock().unwrap_or_else(|e| e.into_inner());
        fn snap() -> std::collections::HashSet<PathBuf> {
            std::fs::read_dir(std::env::temp_dir())
                .map(|it| {
                    it.flatten()
                        .map(|e| e.path())
                        .filter(|p| {
                            p.file_name()
                                .is_some_and(|n| n.to_string_lossy().starts_with(TEMP_DIR_PREFIX))
                        })
                        .collect()
                })
                .unwrap_or_default()
        }
        let before = snap();
        f();
        let after = snap();
        let fresh: Vec<_> = after.difference(&before).collect();
        assert!(fresh.is_empty(), "new plaintext temp created: {fresh:?}");
    }

    /// A migrated-only install must not become a permanent blocker: an
    /// approval without "remember" changes nothing on disk, so it only has
    /// to prove it read the current bytes of the live store.
    #[test]
    fn fallback_only_store_passes_the_no_remember_verification() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("shop.db");
        let sealed = seed_fallback(&db);
        assert!(!keystore_path(&db).exists());

        let conn = open_usb_store(&db).expect("migrated-only store opens");
        verify_usb_store_current(&db, &conn)
            .expect("the migrated name is the live store until it is re-sealed");
        drop(conn);

        // The read must not create the canonical file or touch the original.
        assert!(!keystore_path(&db).exists());
        assert_eq!(std::fs::read(migrated_keystore_path(&db)).unwrap(), sealed);
    }

    /// No store at all is still an error: a missing sidecar is not a valid
    /// empty USB policy.
    #[test]
    fn missing_store_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("shop.db");
        assert!(usb_store_path(&db).is_err());
        assert!(open_usb_store(&db).is_err());
    }

    /// Canonical present, migrated absent: the runtime path wins.
    #[test]
    fn resolution_prefers_canonical() {
        let dir = tempfile::tempdir().unwrap();
        let db = test_db(dir.path(), "shop.db");
        let canonical = keystore_path(&db);
        std::fs::write(&canonical, b"canonical-bytes").unwrap();

        match resolve_keystore_path(&db).expect("resolve") {
            KeystoreResolution::Canonical(p) => assert_eq!(p, canonical),
            KeystoreResolution::FallbackReadOnly(_) => panic!("must resolve canonical"),
        }
    }

    /// Only the migrated name present: read-only fallback, and the fallback
    /// file must survive the open untouched (no seal-back on read or drop).
    #[test]
    fn resolution_falls_back_readonly_without_touching_original() {
        let dir = tempfile::tempdir().unwrap();
        let db = test_db(dir.path(), "shop.db");
        let migrated = migrated_keystore_path(&db);
        // A genuinely sealed fallback: sealed under its own db_id, so the
        // read-only open can decrypt it.
        {
            let conn = open_keystore(&migrated).expect("seed fallback");
            keywrap::upsert(&conn, &dummy_row()).unwrap();
            conn.close().unwrap();
        }
        assert!(!keystore_path(&db).exists());

        match resolve_keystore_path(&db).expect("resolve") {
            KeystoreResolution::FallbackReadOnly(p) => assert_eq!(p, migrated),
            KeystoreResolution::Canonical(_) => panic!("must resolve fallback"),
        }

        let before = std::fs::read(&migrated).unwrap();
        {
            let conn = open_keystore_for_db_read(&db).expect("readonly open");
            let row = keywrap::read(&conn).expect("fallback decrypts");
            assert_eq!(row.id, 1);
            // Drop without close: even Drop must not seal back into the fallback.
        }
        assert_eq!(std::fs::read(&migrated).unwrap(), before);
        assert!(
            !keystore_path(&db).exists(),
            "a resolving read must not create a canonical file"
        );
    }

    /// Both present with identical bytes: canonical, no error.
    #[test]
    fn resolution_both_identical_prefers_canonical() {
        let dir = tempfile::tempdir().unwrap();
        let db = test_db(dir.path(), "shop.db");
        std::fs::write(keystore_path(&db), b"same-bytes").unwrap();
        std::fs::write(migrated_keystore_path(&db), b"same-bytes").unwrap();

        match resolve_keystore_path(&db).expect("resolve") {
            KeystoreResolution::Canonical(_) => {}
            KeystoreResolution::FallbackReadOnly(_) => panic!("must resolve canonical"),
        }
    }

    /// Both present with different bytes: FAIL CLOSED, preserve both, and the
    /// error carries no paths or secrets.
    #[test]
    fn resolution_both_conflicting_fails_closed_preserving_both() {
        let dir = tempfile::tempdir().unwrap();
        let db = test_db(dir.path(), "shop.db");
        std::fs::write(keystore_path(&db), b"canonical-bytes").unwrap();
        std::fs::write(migrated_keystore_path(&db), b"migrated-bytes").unwrap();

        let err = resolve_keystore_path(&db).expect_err("conflict must fail");
        match &err {
            AppError::Conflict(msg) => {
                assert!(!msg.contains("shop.db"), "no paths in refusal: {msg}");
                assert!(msg.contains("nothing was changed"), "stable reason: {msg}");
            }
            other => panic!("expected Conflict, got {other:?}"),
        }
        assert_eq!(
            std::fs::read(keystore_path(&db)).unwrap(),
            b"canonical-bytes"
        );
        assert_eq!(
            std::fs::read(migrated_keystore_path(&db)).unwrap(),
            b"migrated-bytes"
        );
    }

    /// Both present, both genuinely openable, different content, no marker:
    /// still fail closed. Provenance is the only thing that clears a
    /// byte-difference.
    #[test]
    fn resolution_both_openable_without_marker_fails_closed() {
        let dir = tempfile::tempdir().unwrap();
        let db = test_db(dir.path(), "shop.db");
        {
            let conn = open_keystore(&keystore_path(&db)).expect("seed canonical");
            keywrap::upsert(&conn, &dummy_row()).unwrap();
            conn.close().unwrap();
        }
        // A different sealed file under the migrated name, unrelated content.
        {
            let other = test_db(dir.path(), "other.db");
            let conn = open_keystore(&migrated_keystore_path(&other)).expect("seed other");
            let mut row = dummy_row();
            row.pin_salt = vec![8u8; 32];
            keywrap::upsert(&conn, &row).unwrap();
            conn.close().unwrap();
            let bytes = std::fs::read(migrated_keystore_path(&other)).unwrap();
            std::fs::write(migrated_keystore_path(&db), &bytes).unwrap();
        }

        let before_c = std::fs::read(keystore_path(&db)).unwrap();
        let before_m = std::fs::read(migrated_keystore_path(&db)).unwrap();
        assert_ne!(before_c, before_m);
        let err = resolve_keystore_path(&db).expect_err("unproven difference must fail");
        assert!(
            matches!(err, AppError::Conflict(_)),
            "expected Conflict, got {err:?}"
        );
        assert_eq!(std::fs::read(keystore_path(&db)).unwrap(), before_c);
        assert_eq!(
            std::fs::read(migrated_keystore_path(&db)).unwrap(),
            before_m
        );
    }

    /// A write with only the migrated file present re-seals it to the
    /// canonical name (original preserved byte-for-byte, never written) and
    /// writes there — rows written after the migration read back.
    #[test]
    fn writer_reseals_fallback_to_canonical_without_touching_original() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let db = test_db(dir.path(), "shop.db");
        let migrated = migrated_keystore_path(&db);
        // A genuinely sealed fallback under its own db_id.
        {
            let conn = open_keystore(&migrated).expect("seed fallback");
            keywrap::upsert(&conn, &dummy_row()).unwrap();
            conn.close().unwrap();
        }
        let sealed = std::fs::read(&migrated).unwrap();
        assert!(!keystore_path(&db).exists());

        let mut row2 = dummy_row();
        row2.pin_salt = vec![9u8; 32];
        no_new_plaintext_temps_during(|| {
            write_keywrap_to_keystore(&db, &row2).expect("write migrates");
        });
        assert!(keystore_path(&db).exists(), "canonical must be created");
        assert_eq!(
            std::fs::read(&migrated).unwrap(),
            sealed,
            "the migrated original must be byte-identical"
        );
        let row = read_keywrap_from_keystore(&db).expect("read back through canonical");
        assert_eq!(row.pin_salt, vec![9u8; 32]);
    }

    /// Fault before publish: no canonical file may exist (never partial) and
    /// the migrated source must be byte-identical.
    #[test]
    fn migrate_fail_before_publish_leaves_no_canonical() {
        let _arm = FailArm::arm(FailStage::BeforePublish);
        let dir = tempfile::tempdir().unwrap();
        let db = test_db(dir.path(), "shop.db");
        let sealed = seed_fallback(&db);

        let err = ensure_canonical_keystore(&db).expect_err("failpoint must fire");
        assert!(
            matches!(err, AppError::Internal(_)),
            "expected Internal failpoint, got {err:?}"
        );
        assert!(
            !keystore_path(&db).exists(),
            "a pre-publish crash must leave no canonical file"
        );
        assert_eq!(std::fs::read(migrated_keystore_path(&db)).unwrap(), sealed);
        no_stray_temps(dir.path());
    }

    /// Fault after the same-dir temp is written+fsynced but before commit:
    /// still no canonical file, source untouched, no stray temp retained.
    #[test]
    fn migrate_fail_after_temp_write_leaves_no_canonical() {
        let dir = tempfile::tempdir().unwrap();
        let db = test_db(dir.path(), "shop.db");
        let sealed = seed_fallback(&db);
        let _arm = FailArm::arm(FailStage::AfterTempWrite);

        ensure_canonical_keystore(&db).expect_err("failpoint must fire");
        assert!(
            !keystore_path(&db).exists(),
            "a pre-commit crash must leave no canonical file"
        );
        assert_eq!(std::fs::read(migrated_keystore_path(&db)).unwrap(), sealed);
        no_stray_temps(dir.path());
    }

    /// Fault after the scratch seal but before encryption/publish: same
    /// guarantee — absent canonical, untouched source.
    #[test]
    fn migrate_fail_after_scratch_seal_leaves_no_canonical() {
        let _arm = FailArm::arm(FailStage::AfterScratchSeal);
        let dir = tempfile::tempdir().unwrap();
        let db = test_db(dir.path(), "shop.db");
        let sealed = seed_fallback(&db);

        ensure_canonical_keystore(&db).expect_err("failpoint must fire");
        assert!(!keystore_path(&db).exists());
        assert_eq!(std::fs::read(migrated_keystore_path(&db)).unwrap(), sealed);
    }

    /// No-clobber commit: a pre-existing canonical file is never overwritten,
    /// even by a complete sealed payload — fail closed and preserve it.
    #[test]
    fn publish_never_overwrites_existing_canonical() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let db = test_db(dir.path(), "shop.db");
        let canonical = keystore_path(&db);
        std::fs::write(&canonical, b"winner-bytes").unwrap();

        let err =
            publish_no_clobber(&canonical, b"loser-bytes", || Ok(())).expect_err("must refuse");
        assert!(
            matches!(err, AppError::Conflict(_)),
            "expected Conflict, got {err:?}"
        );
        assert_eq!(std::fs::read(&canonical).unwrap(), b"winner-bytes");
    }

    /// Happy path publishes a COMPLETE canonical: it opens, decrypts, and
    /// carries provenance hashing the exact migrated bytes — so the leftover
    /// is provably stale, not a fork. A leftover same-dir temp is ignored.
    #[test]
    fn migrate_publishes_complete_canonical_with_exact_provenance() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let db = test_db(dir.path(), "shop.db");
        let sealed = seed_fallback(&db);
        std::fs::write(dir.path().join(".keystore-stray.tmp"), b"crash leftover").unwrap();

        let out = ensure_canonical_keystore(&db).expect("migrate");
        assert_eq!(out, keystore_path(&db));
        let row = read_keywrap_from_keystore(&db).expect("canonical opens and decrypts");
        assert_eq!(row.pin_salt, vec![1u8; 32]);

        let conn = open_keystore_read_only(&out).expect("reopen canonical");
        let hash = migration_provenance(&conn).expect("provenance marker must exist");
        assert_eq!(hash, sha2::Sha256::digest(&sealed).to_vec());
        drop(conn);

        // Provenance clears the byte-difference: the leftover resolves to the
        // canonical runtime file instead of a conflict.
        match resolve_keystore_path(&db).expect("proven stale source") {
            KeystoreResolution::Canonical(p) => assert_eq!(p, out),
            KeystoreResolution::FallbackReadOnly(_) => panic!("must resolve canonical"),
        }
    }

    /// Mutating even one byte of the migrated source after migration breaks
    /// the provenance proof: resolution fails closed instead of false-allowing.
    #[test]
    fn migrate_tampered_source_after_publish_fails_closed() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let db = test_db(dir.path(), "shop.db");
        seed_fallback(&db);
        let canonical = ensure_canonical_keystore(&db).expect("migrate");
        let before_c = std::fs::read(&canonical).unwrap();

        let migrated = migrated_keystore_path(&db);
        let mut tampered = std::fs::read(&migrated).unwrap();
        tampered[0] ^= 0x01;
        std::fs::write(&migrated, &tampered).unwrap();

        let err = resolve_keystore_path(&db).expect_err("tampered source must conflict");
        assert!(
            matches!(err, AppError::Conflict(_)),
            "expected Conflict, got {err:?}"
        );
        assert_eq!(std::fs::read(&canonical).unwrap(), before_c);
        assert_eq!(std::fs::read(&migrated).unwrap(), tampered);
    }

    /// Plaintext sidecars are refused without decrypting: hand-placed SQLite
    /// magic fails closed as Crypto, leaving the file byte-identical.
    #[test]
    fn open_keystore_refuses_plaintext_sidecar() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("shop.keystore");
        let mut bytes = b"SQLite format 3\x00".to_vec();
        bytes.extend([0u8; 100]);
        std::fs::write(&p, &bytes).unwrap();

        let err = match open_keystore(&p) {
            Ok(_) => panic!("plaintext must be refused"),
            Err(e) => e,
        };
        assert!(
            matches!(err, AppError::Crypto(_)),
            "expected Crypto, got {err:?}"
        );
        assert_eq!(std::fs::read(&p).unwrap(), bytes);
    }

    /// Seal error path with the wrapped buffer: closing over an unwritable
    /// target propagates the IO error instead of panicking.
    #[test]
    fn seal_error_to_missing_parent_propagates() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("no-such-dir").join("shop.keystore");
        let conn = open_keystore(&p).expect("fresh open stages in memory");
        let err = conn
            .close()
            .expect_err("seal must fail without a parent dir");
        assert!(matches!(err, AppError::Io(_)), "expected Io, got {err:?}");
    }

    /// Real in-memory serialize/deserialize round-trip against the compiled
    /// SQLCipher rusqlite — no mocks, no hand-built DB bytes.
    #[test]
    fn mem_serialize_deserialize_roundtrip_real() {
        let mut src = Connection::open_in_memory().unwrap();
        src.execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY, v BLOB NOT NULL);")
            .unwrap();
        src.execute("INSERT INTO t (v) VALUES (?1)", [vec![7u8; 64]])
            .unwrap();
        let image: Vec<u8> = {
            let data = src.serialize(rusqlite::MAIN_DB).unwrap();
            let owned = data.to_vec();
            drop(data);
            owned
        };
        assert!(image.len() > 100);
        assert_eq!(&image[..16], b"SQLite format 3\x00");

        let mut dst = Connection::open_in_memory().unwrap();
        dst.deserialize_read_exact(
            rusqlite::MAIN_DB,
            Cursor::new(image.as_slice()),
            image.len(),
            false,
        )
        .unwrap();
        let n: i64 = dst
            .query_row("SELECT COUNT(*) FROM t", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
        // Writable copy: the post-deserialize image accepts writes.
        dst.execute("DELETE FROM t", []).unwrap();
    }

    /// Open + mutate + close creates no plaintext tempdirs and no stray
    /// `keystore.sqlite` files anywhere near the DB dir.
    #[test]
    fn open_mutate_close_creates_no_plaintext_files() {
        let dir = tempfile::tempdir().unwrap();
        let db = test_db(dir.path(), "shop.db");
        let ks = keystore_path(&db);
        let before: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        no_new_plaintext_temps_during(|| {
            let conn = open_keystore(&ks).expect("fresh open");
            keywrap::upsert(&conn, &dummy_row()).unwrap();
            conn.close().unwrap();
        });
        let after: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(after.len(), before.len() + 1, "only the sealed file is new");
        assert!(
            after.iter().any(|n| n == ks.file_name().unwrap()),
            "sealed canonical must exist"
        );
        for entry in std::fs::read_dir(dir.path()).unwrap().flatten() {
            assert_ne!(entry.file_name().to_string_lossy(), "keystore.sqlite");
        }
        no_stray_temps(dir.path());
    }

    /// Old sealed fixture round-trips through the new memory path: an image
    /// sealed by the previous write path reopens, updates, and re-reads.
    #[test]
    fn compat_sealed_fixture_roundtrip_write_read() {
        let dir = tempfile::tempdir().unwrap();
        let db = test_db(dir.path(), "shop.db");
        {
            let conn = open_keystore(&keystore_path(&db)).expect("seed");
            keywrap::upsert(&conn, &dummy_row()).unwrap();
            conn.close().unwrap();
        }
        let sealed_v1 = std::fs::read(keystore_path(&db)).unwrap();
        assert!(!dpapi_keystore::is_sqlite_plaintext(&sealed_v1));

        let row = read_keywrap_from_keystore(&db).expect("compat read");
        assert_eq!(row.pin_salt, vec![1u8; 32]);
        let mut row2 = dummy_row();
        row2.pin_salt = vec![11u8; 32];
        write_keywrap_to_keystore(&db, &row2).expect("compat write");
        let row3 = read_keywrap_from_keystore(&db).expect("reread");
        assert_eq!(row3.pin_salt, vec![11u8; 32]);
    }

    /// Read-only fallback never reseals: mutating the in-memory copy then
    /// dropping still leaves the source byte-identical.
    #[test]
    fn readonly_mutated_copy_never_reseals_source() {
        let dir = tempfile::tempdir().unwrap();
        let db = test_db(dir.path(), "shop.db");
        let sealed = seed_fallback(&db);
        {
            let conn = open_keystore_read_only(&migrated_keystore_path(&db)).expect("ro open");
            conn.execute("CREATE TABLE scratch (id INTEGER)", [])
                .unwrap();
            conn.close().expect("ro close is a no-op");
        }
        assert_eq!(std::fs::read(migrated_keystore_path(&db)).unwrap(), sealed);
        {
            let conn = open_keystore_read_only(&migrated_keystore_path(&db)).expect("ro reopen");
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE name = 'scratch'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 0, "scratch write must not have persisted");
        }
    }

    /// Valid seal but corrupt inner image: refused, original preserved
    /// byte-for-byte, no paths or plaintext in the error.
    #[test]
    fn corrupt_inner_image_refused_preserving_original() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("shop.keystore");
        let fake = b"not a database at all, but long enough to pass length checks......".to_vec();
        let sealed =
            dpapi_keystore::encrypt_keystore(&fake, &p.to_string_lossy()).expect("seal fake");
        std::fs::write(&p, &sealed).unwrap();

        let err = match open_keystore(&p) {
            Ok(_) => panic!("corrupt inner must fail"),
            Err(e) => e,
        };
        assert!(
            matches!(err, AppError::Crypto(_) | AppError::Db(_)),
            "expected Crypto or Db, got {err:?}"
        );
        let msg = format!("{err}");
        assert!(!msg.contains("shop.keystore"), "no paths in refusal");
        assert_eq!(std::fs::read(&p).unwrap(), sealed);
    }

    /// Oversize sealed envelope refused before decrypt: single ~18 MiB
    /// allocation (kept to one test), original preserved.
    #[test]
    fn oversize_sealed_blob_refused_preserving_original() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("shop.keystore");
        let big = vec![0xA5u8; SEALED_MAX as usize + 1];
        std::fs::write(&p, &big).unwrap();

        let err = match open_keystore(&p) {
            Ok(_) => panic!("oversize must fail"),
            Err(e) => e,
        };
        assert!(
            matches!(err, AppError::Crypto(_)),
            "expected Crypto cap refusal, got {err:?}"
        );
        assert_eq!(std::fs::read(&p).unwrap().len(), big.len());
    }

    /// Concurrent-writer fence: bytes changed under the open connection fail
    /// closed on close and preserve the winner's bytes.
    #[test]
    fn concurrent_expected_hash_conflict_preserves_winner() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let db = test_db(dir.path(), "shop.db");
        let ks = keystore_path(&db);
        {
            let conn = open_keystore(&ks).expect("seed");
            keywrap::upsert(&conn, &dummy_row()).unwrap();
            conn.close().unwrap();
        }
        // Hold a connection open (captures the sealed hash)...
        let held = open_keystore(&ks).expect("held open");
        // ...while a concurrent writer publishes a different image.
        let mut row2 = dummy_row();
        row2.pin_salt = vec![12u8; 32];
        {
            let conn = open_keystore(&ks).expect("winner open");
            keywrap::upsert(&conn, &row2).unwrap();
            conn.close().unwrap();
        }
        let winner = std::fs::read(&ks).unwrap();
        // The stale holder's close must fail closed, preserving the winner.
        let err = held.close().expect_err("stale close must conflict");
        assert!(
            matches!(err, AppError::Conflict(_)),
            "expected Conflict, got {err:?}"
        );
        assert_eq!(std::fs::read(&ks).unwrap(), winner);
    }

    #[test]
    fn simultaneous_keystore_closes_cannot_both_publish() {
        let dir = tempfile::tempdir().unwrap();
        let ks = keystore_path(&test_db(dir.path(), "shop.db"));
        let init = open_keystore(&ks).unwrap();
        keywrap::upsert(&init, &dummy_row()).unwrap();
        init.close().unwrap();

        let a = open_keystore(&ks).unwrap();
        let b = open_keystore(&ks).unwrap();
        let mut row = dummy_row();
        row.pin_salt = vec![32; 32];
        keywrap::upsert(&a, &row).unwrap();
        row.pin_salt = vec![64; 32];
        keywrap::upsert(&b, &row).unwrap();

        let barrier = std::sync::Barrier::new(2);
        let (first, second) = std::thread::scope(|scope| {
            let barrier = &barrier;
            let first = scope.spawn(move || {
                barrier.wait();
                a.close()
            });
            let second = scope.spawn(move || {
                barrier.wait();
                b.close()
            });
            (first.join().unwrap(), second.join().unwrap())
        });
        let winner = match (first, second) {
            (Ok(()), Err(AppError::Conflict(_))) => 32,
            (Err(AppError::Conflict(_)), Ok(())) => 64,
            result => panic!("expected one winner and one stale conflict, got {result:?}"),
        };
        let current = keywrap::read(&open_keystore_read_only(&ks).unwrap()).unwrap();
        assert_eq!(current.pin_salt, vec![winner; 32]);
    }

    /// General atomic replace: mutate + close publishes bytes that reopen
    /// valid with the new row.
    #[test]
    fn general_seal_replace_reopens_valid() {
        let dir = tempfile::tempdir().unwrap();
        let ks = keystore_path(&test_db(dir.path(), "shop.db"));
        {
            let conn = open_keystore(&ks).expect("seed");
            keywrap::upsert(&conn, &dummy_row()).unwrap();
            conn.close().unwrap();
        }
        let before = std::fs::read(&ks).unwrap();
        no_new_plaintext_temps_during(|| {
            let conn = open_keystore(&ks).expect("reopen");
            let mut row = dummy_row();
            row.pin_salt = vec![13u8; 32];
            keywrap::upsert(&conn, &row).unwrap();
            conn.close().expect("replace seal");
        });
        let after = std::fs::read(&ks).unwrap();
        assert_ne!(before, after, "sealed bytes rotate (fresh nonce)");
        let row = read_keywrap_from_keystore(&test_db(dir.path(), "shop.db"))
            .expect("reopen after replace");
        assert_eq!(row.pin_salt, vec![13u8; 32]);
        no_stray_temps(dir.path());
    }

    /// Migration seals the ENTIRE image (schema + rows + provenance) in one
    /// shot: reopening the canonical finds the migrated row without any
    /// second write pass, and the migrated source is untouched.
    #[test]
    fn migration_single_seal_carries_rows_and_provenance() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let db = test_db(dir.path(), "shop.db");
        let sealed = seed_fallback(&db);
        let out = no_new_plaintext_temps_scope(|| ensure_canonical_keystore(&db).expect("migrate"));
        let conn = open_keystore_read_only(&out).expect("reopen");
        let row = keywrap::read(&conn).expect("migrated row present");
        assert_eq!(row.pin_salt, vec![1u8; 32]);
        assert!(
            migration_provenance(&conn).is_some(),
            "provenance sealed in the same image"
        );
        drop(conn);
        assert_eq!(std::fs::read(migrated_keystore_path(&db)).unwrap(), sealed);
    }

    #[allow(clippy::redundant_closure)]
    fn no_new_plaintext_temps_scope(f: impl FnOnce() -> PathBuf) -> PathBuf {
        let mut out: Option<PathBuf> = None;
        no_new_plaintext_temps_during(|| {
            out = Some(f());
        });
        out.unwrap()
    }
}
