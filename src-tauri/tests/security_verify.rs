//! Tester-owned end-to-end verification (safe host subset).
//!
//! Every test here is keyring-free and profile-free: tempdirs under
//! `std::env::temp_dir()` only, fake canary bytes only, no `HOME` mutation,
//! no OS Keychain/Keyring, no app-data writes. Heavy keystore paths
//! (decoy/duress unlock, lockout escalation persistence, restore roundtrips
//! through commands) are covered by the existing lib pins
//! (`pin_entry`, `lockout`, `commands::backup::{poc_tests,restore_tests}`)
//! and the isolated-HOME integration suites (`destructive_policy`,
//! `backup_command_audit`), which this host does NOT run (real Keychain).
//!
//! Cases pinned here (previously missing at a safe level):
//! - `wipe_and_reset` refuses with the stable public reason whether or not a
//!   session exists, and touches no file.
//! - A `Db::create_new` file is encrypted at rest (no SQLite magic), opens
//!   with the right DEK, refuses a wrong DEK.
//! - A PKB2 envelope hides plaintext/canary/DEK bytes, reopens with the right
//!   phrase, and fails closed on wrong phrase, tampered chunk, truncation.
//!
//! Wall time per test is printed via `eprintln!` (cheap `Instant` measure).

use base64::Engine as _;
use paintkiduakan_lib::backup_v2::{
    acquire_operation, open_archive, seal_archive, validate_passphrase, Dek,
};
use paintkiduakan_lib::commands::auth::{wipe_and_reset, AppState, User};
use paintkiduakan_lib::db::Db;
use std::time::Instant;
use tauri::Manager;

const CANARY: &str = "PKD-CANARY-security-verify-9f2c";
const PHRASE: &str = "verify-test-phrase-12345";
const WRONG_PHRASE: &str = "wrong-test-phrase-67890";

/// Under `test-kdf-cost`, route the PKB2 codec through its in-memory spy so
/// this host-safe suite seals/opens at millisecond cost; without the feature
/// the same assertions pay the real 256 MiB profile. No-op there, so this
/// file compiles and passes either way.
#[cfg(feature = "test-kdf-cost")]
fn codec_fast() {
    use paintkiduakan_lib::backup_v2::test_kdf;
    test_kdf::set(Some(test_kdf::spy));
}
#[cfg(not(feature = "test-kdf-cost"))]
fn codec_fast() {}

fn test_meta(tag: &str) -> paintkiduakan_lib::backup_v2::Pkb2Meta {
    use paintkiduakan_lib::backup_v2::{Counts, Pkb2Meta, RecoveryWrap};
    let e = base64::engine::general_purpose::STANDARD;
    Pkb2Meta {
        shop_name: format!("Verify Shop {tag}"),
        owner_label: "Owner".into(),
        schema_id: paintkiduakan_lib::db::SCHEMA_ID_CURRENT.into(),
        counts: Counts {
            items: 1,
            sales: 0,
            customers: 0,
            vendors: 0,
            users: 1,
        },
        recovery: RecoveryWrap {
            salt_b64: e.encode([1u8; 32]),
            backup_salt_b64: e.encode([2u8; 32]),
            m_kib: paintkiduakan_lib::backup_v2::KDF_M_KIB,
            t: paintkiduakan_lib::backup_v2::KDF_T,
            p: paintkiduakan_lib::backup_v2::KDF_P,
            wrapped_dek_b64: e.encode([3u8; 48]),
            wrap_version: "1".into(),
            created_ms: 1,
        },
        domain_hash_b64: e.encode([9u8; 32]),
    }
}

/// wipe_and_reset must refuse (fail-closed) with no session and with a
/// session, and must not touch any file either way.
#[test]
fn wipe_and_reset_refuses_and_preserves_bytes() {
    let t0 = Instant::now();
    let app = tauri::test::mock_builder()
        .manage(AppState::default())
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("mock app should build");
    let state = app.state::<AppState>();

    // Fixture files live in a tempdir only to prove "touches no file".
    let dir = tempfile::tempdir().unwrap();
    let paths =
        ["shop.db", "shop.keystore", "shop.al", "pkb_cache_v2.db"].map(|n| dir.path().join(n));
    for p in &paths {
        std::fs::write(p, CANARY.as_bytes()).unwrap();
    }
    let expected = paintkiduakan_lib::security::destructive_policy::WIPE_RESET_UNAVAILABLE;

    // No session (lock screen / keystore-error / webview state).
    *state.session.lock().unwrap() = None;
    let err = wipe_and_reset(app.handle().clone(), state.clone())
        .expect_err("reset must refuse without session");
    assert!(
        matches!(err, paintkiduakan_lib::error::AppError::Forbidden(ref m) if m == expected),
        "stable public reason, got {err:?}"
    );

    // With an owner session: still refuses with the same reason.
    *state.session.lock().unwrap() = Some(User {
        id: 1,
        name: "owner".into(),
        role: "owner".into(),
        is_active: true,
    });
    let err = wipe_and_reset(app.handle().clone(), state.clone())
        .expect_err("reset must refuse with session");
    assert!(
        matches!(err, paintkiduakan_lib::error::AppError::Forbidden(ref m) if m == expected),
        "stable public reason, got {err:?}"
    );

    for p in &paths {
        assert_eq!(
            std::fs::read(p).unwrap(),
            CANARY.as_bytes(),
            "{} must survive byte-identical",
            p.display()
        );
    }
    eprintln!(
        "[timing] wipe_and_reset_refuses_and_preserves_bytes {:?}",
        t0.elapsed()
    );
}

/// SQLCipher file at rest must not carry the plaintext SQLite magic; the
/// right DEK reopens it, a wrong DEK refuses.
#[test]
fn db_file_is_encrypted_at_rest() {
    let t0 = Instant::now();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shop.db");
    let dek = [0x5Au8; 32];
    drop(Db::create_new(&path, &dek).expect("create_new"));
    let raw = std::fs::read(&path).unwrap();
    assert!(!raw.is_empty());
    assert!(
        !raw.starts_with(b"SQLite format 3\0"),
        "live DB file must not be plaintext SQLite"
    );
    assert!(Db::open_existing(&path, &dek).is_ok(), "right DEK opens");
    assert!(
        Db::open_existing(&path, &[0xA5u8; 32]).is_err(),
        "wrong DEK must refuse"
    );
    // Plain SQLite with the same name WOULD carry the magic: proves the
    // assertion above is not vacuous.
    let plain = dir.path().join("plain.db");
    rusqlite::Connection::open(&plain)
        .unwrap()
        .execute_batch("CREATE TABLE t(x);")
        .unwrap();
    assert!(std::fs::read(&plain)
        .unwrap()
        .starts_with(b"SQLite format 3\0"));
    eprintln!("[timing] db_file_is_encrypted_at_rest {:?}", t0.elapsed());
}

/// Envelope hides plaintext/canary/DEK bytes; wrong phrase, tampered chunk
/// and truncation all fail closed; the right phrase round-trips.
#[test]
fn envelope_hides_plaintext_and_fails_closed() {
    let t0 = Instant::now();
    codec_fast();
    assert!(validate_passphrase(PHRASE).is_ok());
    let dek = Dek::new([0x77u8; 32]);
    // Payload carries the shapes an attacker would hunt for.
    let mut payload = CANARY.as_bytes().to_vec();
    payload.extend_from_slice(b"SQLite format 3\0");
    payload.extend_from_slice(&[0x77u8; 32]); // DEK bytes
    payload.extend_from_slice(b"Audit Shop");

    let permit = acquire_operation().expect("single op permit");
    let mut file = Vec::new();
    let receipt = seal_archive(
        &permit,
        &payload[..],
        payload.len() as u64,
        &dek,
        &test_meta("v"),
        PHRASE,
        &mut file,
    )
    .expect("seal");
    assert!(file.starts_with(b"PKB2"), "v2 magic");
    assert!(
        !file.windows(CANARY.len()).any(|w| w == CANARY.as_bytes()),
        "canary must not appear in plaintext"
    );
    assert!(
        !file.windows(16).any(|w| w == b"SQLite format 3\0"),
        "no plaintext SQLite header in artifact"
    );
    assert!(
        !file.windows(32).any(|w| w == [0x77u8; 32]),
        "no raw DEK bytes in artifact"
    );

    // Right phrase round-trips the exact bytes + DEK.
    let mut staged = Vec::new();
    let opened = open_archive(&permit, &file[..], file.len() as u64, &mut staged, PHRASE)
        .expect("right phrase opens");
    assert_eq!(staged, payload);
    assert_eq!(opened.dek.0, [0x77u8; 32]);
    assert_eq!(opened.gen, receipt.gen);
    drop(permit);

    // Wrong phrase, tampered chunk, truncation: all fail closed.
    let permit = acquire_operation().expect("permit");
    assert!(
        open_archive(
            &permit,
            &file[..],
            file.len() as u64,
            &mut Vec::new(),
            WRONG_PHRASE
        )
        .is_err(),
        "wrong phrase must fail"
    );
    let mut bad = file.clone();
    let flip_at = bad.len() / 2;
    bad[flip_at] ^= 0xFF;
    assert!(
        open_archive(
            &permit,
            &bad[..],
            file.len() as u64,
            &mut Vec::new(),
            PHRASE
        )
        .is_err(),
        "tampered chunk must fail"
    );
    assert!(
        open_archive(
            &permit,
            &file[..file.len() / 3],
            file.len() as u64,
            &mut Vec::new(),
            PHRASE
        )
        .is_err(),
        "truncation must fail"
    );
    drop(permit);
    eprintln!(
        "[timing] envelope_hides_plaintext_and_fails_closed {:?}",
        t0.elapsed()
    );
}
