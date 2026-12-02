//! Canary reproduction for the backup snapshot / restore path (audit lane B).
//!
//! Exercises the real snapshot helpers the v2 creation path stages through:
//! `snapshot::snapshot_via_backup_api` -> `encrypt_snapshot` (v1 envelope)
//! -> `decrypt_and_verify` -> `PRAGMA quick_check` -> `atomic_swap`.
//!
//! Pinned: rusqlite 0.40.1, libsqlite3-sys 0.38.1 (bundled SQLCipher, SQLite 3.51.3).
//!
//! All databases live in a fresh temp dir. The only plaintext is a fake canary
//! string. Keys and passphrases are random or test-only. Nothing touches the
//! app's live database, keychain or session.
//!
//! These tests pin the OBSERVED behavior. A fix that changes it must update
//! the matching assertion, not delete the test.

use paintkiduakan_lib::backup::{atomic_swap, decrypt_and_verify, encrypt_snapshot, snapshot};
use rand_core::{OsRng, RngCore};
use rusqlite::Connection;
use std::path::Path;

const CANARY: &str = "PKD-CANARY-7f3a9c2e-do-not-leak";
const PASSPHRASE: &str = "canary-test-passphrase";
const WRONG_PASSPHRASE: &str = "canary-wrong-passphrase";

fn random_key() -> [u8; 32] {
    let mut k = [0u8; 32];
    OsRng.fill_bytes(&mut k);
    k
}

fn hex_key(key: &[u8; 32]) -> String {
    key.iter().map(|b| format!("{:02x}", b)).collect()
}

/// Open with the same SQLCipher settings as `Db::open`, keyed with `key`.
fn open_keyed(path: &Path, key: &[u8; 32]) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(&format!("PRAGMA key = \"x'{}'\";", hex_key(key)))?;
    conn.execute_batch("PRAGMA cipher_compatibility = 4; PRAGMA cipher_page_size = 4096;")?;
    Ok(conn)
}

fn seed_canary(conn: &Connection) {
    conn.execute_batch(&format!(
        "CREATE TABLE canary (v TEXT); INSERT INTO canary VALUES ('{CANARY}');"
    ))
    .expect("seed canary");
}

fn make_keyed_db(path: &Path, key: &[u8; 32]) {
    seed_canary(&open_keyed(path, key).expect("keyed open"));
}

fn make_plain_db(path: &Path) {
    seed_canary(&Connection::open(path).expect("plain open"));
}

fn has_plain_sqlite_header(path: &Path) -> bool {
    std::fs::read(path)
        .map(|b| b.starts_with(b"SQLite format 3\0"))
        .unwrap_or(false)
}

fn file_contains_canary(path: &Path) -> bool {
    let bytes = std::fs::read(path).expect("read file");
    bytes.windows(CANARY.len()).any(|w| w == CANARY.as_bytes())
}

/// True when the file opens with no key and the canary row reads back.
fn canary_readable_without_key(path: &Path) -> bool {
    Connection::open(path)
        .and_then(|c| c.query_row("SELECT v FROM canary", [], |r| r.get::<_, String>(0)))
        .map(|v| v == CANARY)
        .unwrap_or(false)
}

/// True when the file opens with `key` and the canary row reads back.
fn canary_readable_with_key(path: &Path, key: &[u8; 32]) -> bool {
    open_keyed(path, key)
        .and_then(|c| c.query_row("SELECT v FROM canary", [], |r| r.get::<_, String>(0)))
        .map(|v| v == CANARY)
        .unwrap_or(false)
}

/// Production combination: keyed live DB + DEK, as the v2 creation path stages.
///
/// The destination is keyed with the same DEK before the backup API runs, so
/// a keyed source snapshots to an ENCRYPTED file: keyed open passes
/// `quick_check`, unkeyed open fails, and no plaintext header or canary bytes
/// exist at rest. (Previously the destination was unkeyed and SQLCipher
/// rejected the mixed copy — the F-02a backup failure.)
#[test]
fn keyed_source_snapshot_stays_encrypted_with_same_dek() {
    let dir = tempfile::tempdir().expect("tempdir");
    let key = random_key();
    let src = dir.path().join("live.db");
    make_keyed_db(&src, &key);
    assert!(
        canary_readable_with_key(&src, &key),
        "control: source readable with correct key"
    );
    assert!(
        !canary_readable_without_key(&src),
        "control: source unreadable without key"
    );

    let dest = dir.path().join("snap.tmp");
    snapshot::snapshot_via_backup_api(&src, Some(&key), &dest).expect("keyed snapshot succeeds");

    assert!(
        canary_readable_with_key(&dest, &key),
        "dest opens with same DEK"
    );
    assert!(
        !canary_readable_without_key(&dest),
        "dest unreadable without key"
    );
    assert!(
        !has_plain_sqlite_header(&dest),
        "no plaintext SQLite header"
    );
    assert!(!file_contains_canary(&dest), "no plaintext canary bytes");
    let qc: String = open_keyed(&dest, &key)
        .and_then(|c| c.query_row("PRAGMA quick_check", [], |r| r.get(0)))
        .expect("keyed quick_check");
    assert_eq!(qc, "ok");
}

/// Independent destination key through the helper (future restore-rekey
/// path): the copy opens with the destination DEK, not the source DEK, and
/// no plaintext leaks at rest.
#[test]
fn snapshot_with_independent_dest_key_rekeys() {
    let dir = tempfile::tempdir().expect("tempdir");
    let src_key = random_key();
    let dst_key = random_key();
    let src = dir.path().join("live.db");
    make_keyed_db(&src, &src_key);
    let dest = dir.path().join("snap.tmp");

    snapshot::snapshot_via_backup_api_with_keys(&src, Some(&src_key), &dest, Some(&dst_key))
        .expect("split-key snapshot succeeds");

    assert!(
        canary_readable_with_key(&dest, &dst_key),
        "dest opens with dest DEK"
    );
    assert!(
        !canary_readable_with_key(&dest, &src_key),
        "source DEK does not open copy"
    );
    assert!(!canary_readable_without_key(&dest), "unkeyed open fails");
    assert!(
        !has_plain_sqlite_header(&dest),
        "no plaintext SQLite header"
    );
    assert!(!file_contains_canary(&dest), "no plaintext canary bytes");
}

/// Conditional path: an UNKEYED source with no DEK copies to a plaintext
/// destination that holds the canary in clear. Production never opens the
/// live DB unkeyed, so this path is not reached by backup creation. It is
/// recorded so a future unkeyed-live path is caught.
#[test]
fn plaintext_source_snapshot_leaves_canary_in_clear() {
    let dir = tempfile::tempdir().expect("tempdir");
    let src = dir.path().join("live.db");
    make_plain_db(&src);
    let dest = dir.path().join("snap.tmp");

    snapshot::snapshot_via_backup_api(&src, None, &dest).expect("plain copy succeeds");

    assert!(has_plain_sqlite_header(&dest));
    assert!(
        file_contains_canary(&dest),
        "plaintext temp holds canary in clear"
    );
}

/// Restore side, plaintext-bodied envelope: the envelope itself must not
/// contain the canary, a wrong passphrase must fail, and the right one must
/// restore a DB that opens WITHOUT the DEK (not SQLCipher-encrypted). The
/// `restore` command then swaps it in.
#[test]
fn plaintext_snapshot_envelope_restores_unkeyed_live_db() {
    let dir = tempfile::tempdir().expect("tempdir");
    let src = dir.path().join("src.db");
    make_plain_db(&src);
    let plain_snap = dir.path().join("snap.tmp");
    snapshot::snapshot_via_backup_api(&src, None, &plain_snap).expect("plain copy");

    let envelope = dir.path().join("backup.pkb1");
    encrypt_snapshot(&plain_snap, &envelope, PASSPHRASE).expect("encrypt");
    let env_bytes = std::fs::read(&envelope).expect("read envelope");
    assert!(
        !env_bytes
            .windows(CANARY.len())
            .any(|w| w == CANARY.as_bytes()),
        "envelope must not contain canary in clear"
    );

    let wrong_out = dir.path().join("wrong.db");
    assert!(
        decrypt_and_verify(&envelope, WRONG_PASSPHRASE, &wrong_out).is_err(),
        "wrong passphrase must fail"
    );

    let restored_tmp = dir.path().join("restored.tmp");
    decrypt_and_verify(&envelope, PASSPHRASE, &restored_tmp).expect("right passphrase");

    // Same unkeyed quick_check that `restore` runs.
    let qc: String = Connection::open(&restored_tmp)
        .and_then(|c| c.query_row("PRAGMA quick_check", [], |r| r.get(0)))
        .expect("unkeyed quick_check");
    assert_eq!(qc, "ok");

    let live = dir.path().join("live.db");
    make_keyed_db(&live, &random_key());
    atomic_swap(&live, &restored_tmp).expect("swap");

    assert!(
        canary_readable_without_key(&live),
        "restored live DB opens without any key"
    );
    assert!(
        has_plain_sqlite_header(&live),
        "restored live DB is plaintext SQLite"
    );
}

/// Restore gate, keyed-bodied envelope: if an encrypted DB file were ever
/// wrapped, the unkeyed quick_check in `restore` must reject it before the
/// swap, leaving the live DB in place.
#[test]
fn keyed_bodied_envelope_fails_quick_check_before_swap() {
    let dir = tempfile::tempdir().expect("tempdir");
    let key = random_key();
    let keyed_snap = dir.path().join("keyed.db");
    make_keyed_db(&keyed_snap, &key);

    let envelope = dir.path().join("backup.pkb1");
    encrypt_snapshot(&keyed_snap, &envelope, PASSPHRASE).expect("encrypt");

    let restored_tmp = dir.path().join("restored.tmp");
    decrypt_and_verify(&envelope, PASSPHRASE, &restored_tmp).expect("decrypt");

    let qc = Connection::open(&restored_tmp)
        .and_then(|c| c.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0)));
    let err = qc.expect_err("unkeyed quick_check must fail on keyed bytes");
    assert!(
        err.to_string().contains("file is not a database"),
        "unexpected error: {err}"
    );
    // Live DB is never swapped on this path: `restore` returns before atomic_swap.
    assert!(canary_readable_with_key(&keyed_snap, &key));
}

/// Post-swap state for a plaintext-bodied envelope: `restore` does no rekey,
/// reopen or further check after `atomic_swap`, so the unkeyed file stays at
/// the live path. The real production opener, `Db::open` with the DEK, must
/// then refuse it. It must not wipe it either (wipe runs only after a
/// successful key read, so the canary stays readable without a key).
#[test]
fn plaintext_restored_live_file_is_refused_by_db_open_and_not_wiped() {
    let dir = tempfile::tempdir().expect("tempdir");
    let src = dir.path().join("src.db");
    make_plain_db(&src);
    let plain_snap = dir.path().join("snap.tmp");
    snapshot::snapshot_via_backup_api(&src, None, &plain_snap).expect("plain copy");
    let envelope = dir.path().join("backup.pkb1");
    encrypt_snapshot(&plain_snap, &envelope, PASSPHRASE).expect("encrypt");

    let restored_tmp = dir.path().join("restored.tmp");
    decrypt_and_verify(&envelope, PASSPHRASE, &restored_tmp).expect("decrypt");
    let live = dir.path().join("live.db");
    make_keyed_db(&live, &random_key());
    atomic_swap(&live, &restored_tmp).expect("swap");

    let dek = random_key();
    assert!(
        paintkiduakan_lib::db::Db::open(&live, &dek).is_err(),
        "Db::open must refuse an unkeyed file"
    );
    assert!(
        canary_readable_without_key(&live),
        "refused file must not be wiped or rekeyed"
    );
}

/// Legit-shaped keyed envelope: a real `Db::open` database (full schema
/// marker) wrapped by `encrypt_snapshot`. `restore` gates on an UNKEYED
/// quick_check and rejects it, so this envelope never reaches the live path
/// through `restore`. The DEK opens the same bytes, so the envelope itself is
/// sound.
#[test]
fn keyed_envelope_is_rejected_by_restore_gate_but_opens_with_dek() {
    let dir = tempfile::tempdir().expect("tempdir");
    let key = random_key();
    let snap = dir.path().join("snap.db");
    drop(paintkiduakan_lib::db::Db::open(&snap, &key).expect("fresh keyed DB"));

    let envelope = dir.path().join("backup.pkb1");
    encrypt_snapshot(&snap, &envelope, PASSPHRASE).expect("encrypt");
    let tmp = dir.path().join("restored.tmp");
    decrypt_and_verify(&envelope, PASSPHRASE, &tmp).expect("decrypt");

    let gate = Connection::open(&tmp)
        .and_then(|c| c.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0)));
    assert!(gate.is_err(), "unkeyed restore gate rejects keyed bytes");

    let db = paintkiduakan_lib::db::Db::open(&tmp, &key);
    assert!(db.is_ok(), "same bytes open with the DEK");
}

/// `restore` and `backup` resolve the live path as `paintkiduakan.db`
/// (legacy name). On a migrated install that file is absent, so
/// `atomic_swap` fails before installing anything.
#[test]
fn atomic_swap_onto_absent_legacy_live_path_fails_without_install() {
    let dir = tempfile::tempdir().expect("tempdir");
    let new = dir.path().join("new.tmp");
    std::fs::write(&new, b"SQLite format 3\0").expect("write");
    let live = dir.path().join("paintkiduakan.db");
    assert!(atomic_swap(&live, &new).is_err());
    assert!(!live.exists());
    assert!(new.exists(), "candidate file left in place");
}

/// Plan-verification affordance (not a production path): can the pinned
/// rusqlite Backup API copy a KEYED source into a KEYED destination with the
/// same DEK? If yes, the destination is encrypted at rest, unkeyed open fails,
/// keyed open passes `quick_check`, and no plaintext canary bytes are written.
#[test]
fn keyed_source_to_keyed_dest_same_dek_backup_api() {
    let dir = tempfile::tempdir().expect("tempdir");
    let key = random_key();
    let src = dir.path().join("live.db");
    make_keyed_db(&src, &key);
    let dest = dir.path().join("keyed-dest.db");

    let src_conn = open_keyed(&src, &key).expect("src keyed");
    let mut dst_conn = open_keyed(&dest, &key).expect("dst keyed");
    {
        let backup = rusqlite::backup::Backup::new(&src_conn, &mut dst_conn)
            .expect("Backup::new keyed->keyed must be accepted");
        backup
            .run_to_completion(50, std::time::Duration::from_millis(50), None)
            .expect("keyed->keyed backup must complete");
    }
    drop(dst_conn);

    let qc: String = open_keyed(&dest, &key)
        .and_then(|c| c.query_row("PRAGMA quick_check", [], |r| r.get(0)))
        .expect("keyed quick_check");
    assert_eq!(qc, "ok");
    assert!(
        canary_readable_with_key(&dest, &key),
        "canary readable with same DEK"
    );
    assert!(
        !has_plain_sqlite_header(&dest),
        "no plaintext SQLite header"
    );
    assert!(!file_contains_canary(&dest), "no plaintext canary bytes");
    assert!(!canary_readable_without_key(&dest), "unkeyed open fails");
}

/// Optional second case: destination keyed with an INDEPENDENT key. Records
/// whether the backup is accepted and which key opens the result. Same-DEK
/// behavior is covered by the test above.
#[test]
fn keyed_source_to_keyed_dest_independent_key_backup_api() {
    let dir = tempfile::tempdir().expect("tempdir");
    let src_key = random_key();
    let dst_key = random_key();
    let src = dir.path().join("live.db");
    make_keyed_db(&src, &src_key);
    let dest = dir.path().join("indep-dest.db");

    let src_conn = open_keyed(&src, &src_key).expect("src keyed");
    let mut dst_conn = open_keyed(&dest, &dst_key).expect("dst keyed");
    let outcome = {
        let backup =
            rusqlite::backup::Backup::new(&src_conn, &mut dst_conn).expect("Backup::new accepted");
        backup.run_to_completion(50, std::time::Duration::from_millis(50), None)
    };
    drop(dst_conn);
    outcome.expect("independent-key backup must complete");

    assert!(
        canary_readable_with_key(&dest, &dst_key),
        "dest key opens copy"
    );
    assert!(
        !canary_readable_with_key(&dest, &src_key),
        "source key does not"
    );
    assert!(!file_contains_canary(&dest), "no plaintext canary bytes");
}

/// K1 production-shaped proof: real `Db::open` keyed source in WAL with
/// committed canary rows (not checkpointed), copied by the rusqlite Backup API
/// into a ZERO-BYTE existing `NamedTempFile` keyed with the same DEK and the same
/// cipher pragmas. Then envelope round trip. Shape only; production helper unchanged.
#[test]
fn k1_wal_source_to_zero_byte_keyed_tempfile_then_envelope_roundtrip() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dek = random_key();
    let src = dir.path().join("live.db");
    let db = paintkiduakan_lib::db::Db::open(&src, &dek).expect("real Db::open source");
    db.with_raw(|c| {
        c.execute_batch(&format!(
            "CREATE TABLE IF NOT EXISTS canary (v TEXT); INSERT INTO canary VALUES ('{CANARY}');"
        ))
        .expect("commit canary row");
    });
    let src_conn = open_keyed(&src, &dek).expect("second keyed conn to WAL source");

    let dest_tmp = tempfile::NamedTempFile::new().expect("zero-byte tempfile");
    assert_eq!(std::fs::metadata(dest_tmp.path()).unwrap().len(), 0);
    let mut dst = open_keyed(dest_tmp.path(), &dek).expect("keyed zero-byte dest");
    {
        let backup = rusqlite::backup::Backup::new(&src_conn, &mut dst)
            .expect("Backup::new keyed WAL -> keyed dest");
        backup
            .run_to_completion(50, std::time::Duration::from_millis(50), None)
            .expect("backup completes");
    }
    drop(dst);
    drop(src_conn);

    let dest = dest_tmp.path();
    assert!(!has_plain_sqlite_header(dest), "no plaintext header");
    assert!(!file_contains_canary(dest), "no canary bytes at rest");
    assert!(!canary_readable_without_key(dest), "unkeyed open fails");
    let qc: String = open_keyed(dest, &dek)
        .and_then(|c| c.query_row("PRAGMA quick_check", [], |r| r.get(0)))
        .expect("keyed quick_check");
    assert_eq!(qc, "ok");
    assert!(
        canary_readable_with_key(dest, &dek),
        "committed WAL row copied"
    );
    drop(db);
    assert!(
        paintkiduakan_lib::db::Db::open(dest, &dek).is_ok(),
        "durable Db::open with DEK"
    );

    // Envelope round trip with the public helpers.
    let env = dir.path().join("k1.pkb1");
    encrypt_snapshot(dest, &env, PASSPHRASE).expect("encrypt keyed body");
    let env_bytes = std::fs::read(&env).unwrap();
    assert!(
        !env_bytes
            .windows(CANARY.len())
            .any(|w| w == CANARY.as_bytes()),
        "envelope no canary"
    );
    let out = dir.path().join("k1-restored.db");
    decrypt_and_verify(&env, PASSPHRASE, &out).expect("decrypt");
    assert!(
        canary_readable_with_key(&out, &dek),
        "keyed body opens with DEK after decrypt"
    );
}
