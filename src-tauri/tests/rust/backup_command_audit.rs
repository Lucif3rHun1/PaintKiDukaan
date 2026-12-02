//! Command-level audit reproduction for `backup_now`, `restore` and
//! `restore_into_first_launch` (audit lane B).
//!
//! MIXED FILE, read the labels:
//! - AUDIT PINS still reproduce a defect that is NOT fixed yet: the backup
//!   creation path (`backup_now` — F-02a). Those assertions must flip when
//!   the backup fix lands; they must not be deleted to hide the defect.
//! - REGRESSION tests assert the behaviour the shipped build must keep. The
//!   `restore` / `restore_into_first_launch` assertions were converted from
//!   audit pins when the interim fail-closed policy (owner-approved
//!   2026-11-30) disabled the v1 restore paths; see
//!   `destructive_policy.rs` for the matching policy tests.
//!
//! Affordance: `tauri::test::mock_builder` + `mock_context` with
//! `Context::config_mut()` setting the production identifier
//! `in.paintkiduakan.master`, so `app.path().app_data_dir()` matches the
//! shipped layout. No real window, dialog, keyring or bridge is used.
//! `app_bootstrap` is NOT called: it reads the OS keystore when a DB exists.
//!
//! ISOLATION (mandatory): every test resolves paths from `HOME`
//! (`dirs::data_local_dir`). The runner must point `HOME` at a fresh temp dir
//! under `std::env::temp_dir()`; each test refuses to run otherwise. Tests are
//! `#[ignore]` so the default suite never touches a profile. Run with:
//!
//! ```text
//! H=$(mktemp -d "$TMPDIR/pkb-audit-home.XXXX")
//! HOME="$H" cargo test --test rust backup_command_audit -- --ignored --test-threads=1
//! ```
//!
//! Fake payload only: canary text and random or test-literal keys/passphrases.

use paintkiduakan_lib::backup::{encrypt_snapshot, snapshot};
use paintkiduakan_lib::backup_v2::{acquire_operation, open_archive};
use paintkiduakan_lib::commands::auth::{AppState, User};
use paintkiduakan_lib::commands::backup::{
    backup_now, backup_status, restore, restore_into_first_launch,
};
use paintkiduakan_lib::commands::recovery::first_launch_setup;
use paintkiduakan_lib::db::Db;
use paintkiduakan_lib::security::app_paths::{db_name, migrate_legacy_names};
use rand_core::{OsRng, RngCore};
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime};
use tauri::{App, Manager};

const CANARY: &str = "PKD-CANARY-audit-command-7f3a9c2e";
const PASS: &str = "audit-test-passphrase";
const WRONG: &str = "audit-wrong-passphrase";
const OWNER_PIN: &str = "123456";
const RECOVERY_SECRET: &str = "audit-recovery-secret-12345";
const TYPED_PHRASE: &str = "audit-typed-backup-phrase-1";
const LEGACY_DB: &str = "paintkiduakan.db";

fn random_key() -> [u8; 32] {
    let mut k = [0u8; 32];
    OsRng.fill_bytes(&mut k);
    k
}

/// Build a mock app with production identifier and an owner session, after
/// proving HOME is an isolated temp dir and wiping any previous app data.
fn isolated_app() -> (App<MockRuntime>, PathBuf) {
    let home = PathBuf::from(std::env::var_os("HOME").expect("HOME must be set"));
    let temp = std::env::temp_dir();
    assert!(
        home.canonicalize()
            .unwrap()
            .starts_with(temp.canonicalize().unwrap()),
        "HOME ({}) must be an isolated dir under temp_dir ({}); see file header",
        home.display(),
        temp.display()
    );

    let mut ctx = mock_context(noop_assets());
    ctx.config_mut().identifier = "in.paintkiduakan.master".into();
    let app = mock_builder()
        .manage(AppState::default())
        .build(ctx)
        .expect("mock app should build");

    let app_data = app.path().app_data_dir().expect("app_data_dir");
    assert!(app_data.starts_with(&home), "app data must live under HOME");
    let _ = std::fs::remove_dir_all(&app_data);
    let _ = std::fs::remove_dir_all(home.join("Library/Application Support/paintkiduakan"));
    std::fs::create_dir_all(&app_data).expect("create app data");

    let state = app.state::<AppState>();
    *state.session.lock().unwrap() = Some(User {
        id: 1,
        name: "owner".into(),
        role: "owner".into(),
        is_active: true,
    });
    state.last_activity.store(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs(),
        Ordering::Relaxed,
    );
    (app, app_data)
}

fn backups_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap()
        .join("paintkiduakan")
        .join("backups")
}

fn envelope_count() -> usize {
    std::fs::read_dir(backups_dir())
        .map(|rd| {
            rd.filter_map(Result::ok)
                .filter(|e| e.file_name().to_string_lossy().ends_with(".pkb1"))
                .count()
        })
        .unwrap_or(0)
}

fn envelope_count_pkb2() -> usize {
    std::fs::read_dir(backups_dir())
        .map(|rd| {
            rd.filter_map(Result::ok)
                .filter(|e| e.file_name().to_string_lossy().ends_with(".pkb2"))
                .count()
        })
        .unwrap_or(0)
}

fn has_plain_header(path: &Path) -> bool {
    std::fs::read(path)
        .map(|b| b.starts_with(b"SQLite format 3\0"))
        .unwrap_or(false)
}

fn canary_readable_without_key(path: &Path) -> bool {
    Connection::open(path)
        .and_then(|c| c.query_row("SELECT v FROM canary", [], |r| r.get::<_, String>(0)))
        .map(|v| v == CANARY)
        .unwrap_or(false)
}

/// Unkeyed SQLite file with canary, as the plaintext snapshot helper would make.
fn plain_db(path: &Path) {
    Connection::open(path)
        .unwrap()
        .execute_batch(&format!(
            "CREATE TABLE canary (v TEXT); INSERT INTO canary VALUES ('{CANARY}');"
        ))
        .unwrap();
}

/// Envelope over a plaintext body, built with the pub helpers only.
fn plain_envelope(dir: &Path) -> PathBuf {
    let src = dir.join("plain-src.db");
    plain_db(&src);
    let snap = dir.join("plain-snap.tmp");
    snapshot::snapshot_via_backup_api(&src, None, &snap).expect("plain copy");
    let env = dir.join("plain.pkb1");
    encrypt_snapshot(&snap, &env, PASS).expect("encrypt plain");
    env
}

/// Envelope over a real keyed `Db::open` database (full schema marker).
fn keyed_envelope(dir: &Path, dek: &[u8; 32]) -> PathBuf {
    let snap = dir.join("keyed-snap.db");
    drop(Db::create_new(&snap, dek).expect("fresh keyed DB"));
    let env = dir.join("keyed.pkb1");
    encrypt_snapshot(&snap, &env, PASS).expect("encrypt keyed");
    env
}

fn tmp_dir() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir")
}

#[test]
#[ignore = "isolated HOME required; see file header"]
fn precondition_derived_name_differs_from_legacy_name() {
    let _ = isolated_app();
    assert_ne!(db_name(), LEGACY_DB, "derived name is what Db::open opens");
}

/// First-launch fixture or graceful skip: integration tests link the lib
/// WITHOUT `cfg(test)`, so the OS credential store is real. Under an
/// isolated HOME on macOS there is no default keychain and the fixture
/// cannot hold a secret — skipping beats asserting against a keystore that
/// cannot exist (same call as `dpapi_keystore`'s own tests and the
/// `keystore_or_skip!` uses in `lockout.rs`). Ubuntu CI has a keyring and
/// runs these in full.
macro_rules! fixture_or_skip {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(e) => {
                let msg = e.to_string();
                if msg.contains("keyring") || msg.contains("secure storage") {
                    eprintln!("keystore unavailable here ({msg}) — skipping");
                    return;
                }
                panic!("fixture failed: {msg}");
            }
        }
    };
}

/// CONVERTED (were audit pins): with the derived live DB set up through the
/// real first-launch path, `backup_now` seals a portable PKB2 archive under
/// the new `{passphrase, owner_pin}` secure-direct contract — owner ACL +
/// counter-aware `verify_owner_pin` before any file access or KDF, no
/// DEK-hex fallback, `create_new` UUID name, no overwrite.
#[tokio::test]
#[ignore = "isolated HOME required; see file header"]
async fn backup_now_creates_portable_pkb2_for_derived_live_db() {
    let (app, app_data) = isolated_app();
    // `isolated_app` plants a session; setup mints the owner so clear it.
    *app.state::<AppState>().session.lock().unwrap() = None;
    fixture_or_skip!(first_launch_setup(
        app.state(),
        app.handle().clone(),
        OWNER_PIN.into(),
        RECOVERY_SECRET.into(),
        "Audit Shop".into(),
        "Addr".into(),
        "+910000000000".into(),
        None,
        None,
        None,
        None,
    ));
    assert!(app_data.join(db_name()).is_file(), "derived live DB exists");

    let meta = backup_now(app.state(), Some(TYPED_PHRASE.into()), OWNER_PIN.into())
        .await
        .expect("manual backup creates");
    assert!(meta.envelope_path.ends_with(".pkb2"), "v2 suffix");
    let env = std::path::PathBuf::from(&meta.envelope_path);
    assert!(env.is_file(), "archive written");
    // Second backup: fresh UUID name, no overwrite, both kept.
    let meta2 = backup_now(app.state(), Some(TYPED_PHRASE.into()), OWNER_PIN.into())
        .await
        .expect("second backup creates");
    assert_ne!(meta.envelope_path, meta2.envelope_path);
    assert_eq!(envelope_count_pkb2(), 2, "both generations kept");

    // The typed phrase reopens the archive on a bare machine: codec yields
    // the DEK and the DEK opens the staged DB with the fixture rows.
    let raw = std::fs::read(&env).unwrap();
    assert!(raw.starts_with(b"PKB2"));
    assert!(!raw.windows(10).any(|w| w == b"Audit Shop"));
    let permit = acquire_operation().unwrap();
    let dir = tmp_dir();
    let staged = dir.path().join("staged.db");
    let opened = {
        let src = std::fs::File::open(&env).unwrap();
        let mut dst = std::fs::File::create(&staged).unwrap();
        let o = open_archive(&permit, src, raw.len() as u64, &mut dst, TYPED_PHRASE)
            .expect("typed phrase reopens");
        use std::io::Write as _;
        dst.flush().unwrap();
        o
    };
    drop(permit);
    assert_eq!(opened.meta.shop_name, "Audit Shop");
    assert_eq!(opened.meta.owner_label, "Owner");
    Db::open_existing(&staged, &opened.dek.0).expect("artifact DEK opens staged DB");
    // D1: typed backup phrase never lands in the recovery field.
    let state = app.state::<AppState>();
    assert_eq!(
        state
            .recovery_passphrase
            .lock()
            .unwrap()
            .as_ref()
            .map(|s| s.as_str()),
        Some(RECOVERY_SECRET)
    );
    let st = backup_status(app.state()).expect("status");
    assert_eq!(st.last_backup_portable, Some(true));
    assert!(st.paused_reason.is_none());
}

/// Wrong owner PIN refuses before any IO and counts against the lockout
/// budget; missing/short/oversize phrases refuse before any snapshot.
#[tokio::test]
#[ignore = "isolated HOME required; see file header"]
async fn backup_now_refuses_bad_pin_and_bad_phrase() {
    let (app, _app_data) = isolated_app();
    *app.state::<AppState>().session.lock().unwrap() = None;
    fixture_or_skip!(first_launch_setup(
        app.state(),
        app.handle().clone(),
        OWNER_PIN.into(),
        RECOVERY_SECRET.into(),
        "Audit Shop".into(),
        "Addr".into(),
        "+910000000000".into(),
        None,
        None,
        None,
        None,
    ));
    let before = envelope_count_pkb2();

    let e = backup_now(app.state(), Some(TYPED_PHRASE.into()), "000000".into())
        .await
        .unwrap_err();
    assert!(e.contains("incorrect owner PIN"), "{e}");
    assert!(
        *app.state::<AppState>().failed_attempts.lock().unwrap() > 0,
        "wrong PIN must count against the gate"
    );
    for (phrase, want) in [
        (None, "backup phrase required"),
        (Some("short".to_string()), "at least 12"),
        (Some("a".repeat(1025)), "too long"),
    ] {
        let e = backup_now(app.state(), phrase, OWNER_PIN.into())
            .await
            .unwrap_err();
        assert!(e.contains(want), "{e}");
    }
    assert_eq!(envelope_count_pkb2(), before, "no envelope on refusal");
}

/// REGRESSION (was an audit pin): with the derived live DB present and no
/// legacy file, `restore` used to decrypt, pass the unkeyed quick_check and
/// then fail at the swap with a raw "No such file" error. The interim
/// fail-closed policy disables the v1 restore, so the command refuses with a
/// stable public error before it resolves anything. The derived DB stays
/// keyed and nothing is installed.
#[tokio::test]
#[ignore = "isolated HOME required; see file header"]
async fn restore_refuses_instead_of_failing_at_the_swap() {
    let (app, app_data) = isolated_app();
    let dek = random_key();
    drop(Db::create_new(&app_data.join(db_name()), &dek).expect("derived live DB"));
    let dir = tmp_dir();
    let env = plain_envelope(dir.path());

    let err = restore(
        app.state(),
        app.handle().clone(),
        env.to_string_lossy().into_owned(),
        Some(PASS.into()),
    )
    .await
    .expect_err("restore must refuse");
    assert_eq!(
        err,
        format!(
            "restore failed: {}",
            paintkiduakan_lib::security::destructive_policy::RESTORE_UNAVAILABLE
        )
    );
    assert!(
        !has_plain_header(&app_data.join(db_name())),
        "derived DB untouched"
    );
    assert!(!app_data.join(LEGACY_DB).exists(), "nothing installed");
}

/// REGRESSION (was an audit pin): a plaintext-bodied envelope used to swap an
/// UNKEYED file into the live (legacy) path and return Ok, with no post-swap
/// reopen or rekey. The interim fail-closed policy disables the v1 restore:
/// the command refuses and the live database keeps its bytes.
#[tokio::test]
#[ignore = "isolated HOME required; see file header"]
async fn restore_refuses_instead_of_installing_an_unkeyed_file() {
    let (app, app_data) = isolated_app();
    let dek = random_key();
    let legacy = app_data.join(LEGACY_DB);
    drop(Db::create_new(&legacy, &dek).expect("legacy live DB"));
    let live_bytes = std::fs::read(&legacy).unwrap();
    let dir = tmp_dir();
    let env = plain_envelope(dir.path());

    let err = restore(
        app.state(),
        app.handle().clone(),
        env.to_string_lossy().into_owned(),
        Some(PASS.into()),
    )
    .await
    .expect_err("restore must refuse");
    assert_eq!(
        err,
        format!(
            "restore failed: {}",
            paintkiduakan_lib::security::destructive_policy::RESTORE_UNAVAILABLE
        )
    );

    assert!(
        !has_plain_header(&legacy),
        "no unkeyed SQLite at the live path"
    );
    assert!(
        !canary_readable_without_key(&legacy),
        "the plaintext body must never become readable at the live path"
    );
    assert_eq!(
        std::fs::read(&legacy).unwrap(),
        live_bytes,
        "the live database must be byte-identical"
    );
    assert!(
        Db::open(&legacy, &dek).is_ok(),
        "the live DB still opens with the DEK"
    );
    let prev_count = std::fs::read_dir(&app_data)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with("paintkiduakan.") && n.ends_with(".prev")
        })
        .count();
    assert_eq!(
        prev_count, 0,
        "a refused restore must not write a .prev file"
    );
}

/// REGRESSION (was an audit pin): a legit keyed envelope used to fail the
/// unkeyed quick_check gate and the raw rusqlite text reached the caller.
/// The interim fail-closed policy disables the v1 restore: the command refuses
/// with a stable public error, the live file is untouched and no raw SQL
/// text is exposed.
#[tokio::test]
#[ignore = "isolated HOME required; see file header"]
async fn restore_refuses_a_keyed_envelope_with_a_stable_public_error() {
    let (app, app_data) = isolated_app();
    let dek = random_key();
    let legacy = app_data.join(LEGACY_DB);
    drop(Db::create_new(&legacy, &dek).expect("legacy live DB"));
    let dir = tmp_dir();
    let env = keyed_envelope(dir.path(), &dek);

    let err = restore(
        app.state(),
        app.handle().clone(),
        env.to_string_lossy().into_owned(),
        Some(PASS.into()),
    )
    .await
    .expect_err("restore must refuse");
    assert_eq!(
        err,
        format!(
            "restore failed: {}",
            paintkiduakan_lib::security::destructive_policy::RESTORE_UNAVAILABLE
        )
    );
    assert!(
        !err.contains("rusqlite") && !err.contains("file is not a database"),
        "no raw SQL text may reach the caller: {err}"
    );
    assert!(!has_plain_header(&legacy), "live file not swapped");
    assert!(
        Db::open(&legacy, &dek).is_ok(),
        "live DB still opens with DEK"
    );
}

/// Wrong passphrase: the refusal is the same stable public error and the live
/// file stays untouched.
#[tokio::test]
#[ignore = "isolated HOME required; see file header"]
async fn restore_with_wrong_passphrase_is_refused_and_keeps_live() {
    let (app, app_data) = isolated_app();
    let dek = random_key();
    let legacy = app_data.join(LEGACY_DB);
    drop(Db::create_new(&legacy, &dek).expect("legacy live DB"));
    let dir = tmp_dir();
    let env = plain_envelope(dir.path());

    let err = restore(
        app.state(),
        app.handle().clone(),
        env.to_string_lossy().into_owned(),
        Some(WRONG.into()),
    )
    .await
    .expect_err("wrong passphrase");
    assert_eq!(
        err,
        format!(
            "restore failed: {}",
            paintkiduakan_lib::security::destructive_policy::RESTORE_UNAVAILABLE
        )
    );
    assert!(!has_plain_header(&legacy), "live file untouched");
}

/// REGRESSION (was an audit pin): `restore_into_first_launch` used to refuse
/// only when the LEGACY path existed, and with the derived live DB present it
/// still wrote a second database at the legacy name. The interim fail-closed
/// policy disables the v1 restore entirely: no second DB, no derived DB
/// change.
#[tokio::test]
#[ignore = "isolated HOME required; see file header"]
async fn first_launch_restore_refuses_instead_of_writing_a_second_db() {
    let (app, app_data) = isolated_app();
    let dek = random_key();
    drop(Db::create_new(&app_data.join(db_name()), &dek).expect("derived live DB"));
    let dir = tmp_dir();
    let env = plain_envelope(dir.path());

    let err = restore_into_first_launch(
        app.state(),
        app.handle().clone(),
        env.to_string_lossy().into_owned(),
        Some(PASS.into()),
        None,
    )
    .await
    .expect_err("the first-launch restore must refuse");
    assert_eq!(
        err,
        format!(
            "restore failed: {}",
            paintkiduakan_lib::security::destructive_policy::RESTORE_UNAVAILABLE
        )
    );

    assert!(
        !app_data.join(LEGACY_DB).exists(),
        "no second database at the legacy name"
    );
    assert!(
        !has_plain_header(&app_data.join(db_name())),
        "derived DB untouched"
    );
}

/// REGRESSION (was an audit pin): a keyed envelope via the first-launch path
/// used to install at the legacy name and migrate into the derived name. The
/// interim fail-closed policy disables the v1 restore: nothing is installed
/// and no migration happens.
#[tokio::test]
#[ignore = "isolated HOME required; see file header"]
async fn first_launch_restore_refuses_instead_of_installing_a_keyed_envelope() {
    let (app, app_data) = isolated_app();
    let dek = random_key();
    let dir = tmp_dir();
    let env = keyed_envelope(dir.path(), &dek);

    let err = restore_into_first_launch(
        app.state(),
        app.handle().clone(),
        env.to_string_lossy().into_owned(),
        Some(PASS.into()),
        None,
    )
    .await
    .expect_err("the first-launch restore must refuse");
    assert_eq!(
        err,
        format!(
            "restore failed: {}",
            paintkiduakan_lib::security::destructive_policy::RESTORE_UNAVAILABLE
        )
    );
    assert!(!app_data.join(LEGACY_DB).exists(), "nothing installed");

    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    migrate_legacy_names(&app_data, &log_dir);
    assert!(
        !app_data.join(db_name()).exists(),
        "no database was installed under the derived name"
    );
}

/// REGRESSION (was an audit pin): a plaintext envelope via first-launch used to
/// land as an unkeyed file that `Db::open` refuses. The interim fail-closed
/// policy disables the v1 restore: nothing lands at all.
#[tokio::test]
#[ignore = "isolated HOME required; see file header"]
async fn first_launch_restore_refuses_instead_of_persisting_an_unkeyed_file() {
    let (app, app_data) = isolated_app();
    let dir = tmp_dir();
    let env = plain_envelope(dir.path());

    let err = restore_into_first_launch(
        app.state(),
        app.handle().clone(),
        env.to_string_lossy().into_owned(),
        Some(PASS.into()),
        None,
    )
    .await
    .expect_err("the first-launch restore must refuse");
    assert_eq!(
        err,
        format!(
            "restore failed: {}",
            paintkiduakan_lib::security::destructive_policy::RESTORE_UNAVAILABLE
        )
    );

    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    migrate_legacy_names(&app_data, &log_dir);

    let derived = app_data.join(db_name());
    assert!(
        !derived.exists(),
        "no unkeyed file at the derived live name"
    );
    assert!(
        !app_data.join(LEGACY_DB).exists(),
        "nothing at the legacy name"
    );
}
