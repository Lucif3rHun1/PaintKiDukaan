//! Command-level regression tests for the interim fail-closed destructive
//! policy (owner-approved 2026-11-30).
//!
//! Covered findings: F-01 (`wipe_and_reset` deletes the database with no
//! credential), F-02b/F-02c and F-32 (the v1 restore paths).
//!
//! These are REGRESSION tests, not audit pins: every assertion below is the
//! behaviour the shipped build must keep. The former defect assertions live
//! in `backup_command_audit.rs`, where the affected pins were converted.
//!
//! Affordance: `tauri::test::mock_builder` + `mock_context` with
//! `Context::config_mut()` setting the production identifier
//! `in.paintkiduakan.master`, so `app.path().app_data_dir()` matches the
//! shipped layout. No real window, dialog or bridge is used.
//!
//! OS CREDENTIAL STORE (read before running this anywhere but CI): the two
//! bootstrap pins below call `app_bootstrap` → `open_keystore`, which reaches
//! the real OS credential store: the first seals the empty sidecar it creates
//! (`KeystoreConn::drop` → `seal` → `encrypt_keystore` → a real macOS
//! Keychain item), the second reads the unreadable sidecar and fails inside
//! `open_keystore`. An integration binary links this crate WITHOUT
//! `cfg(test)`, so the process-local sealer that
//! `security::dpapi_keystore` compiles in under `cfg(test)` is NOT in effect
//! and the real backend runs (the Windows build seals the same envelope with
//! per-user DPAPI instead). HOME isolates the FILES only — it does not
//! isolate the OS credential store. Run this suite only where that store is
//! disposable: CI's ubuntu runner, where `keyring` 3.x ships no backend
//! feature and falls back to its in-memory mock. Never against a developer's
//! macOS/Windows login Keychain.
//!
//! ISOLATION (mandatory): every test resolves paths from `HOME`
//! (`dirs::data_local_dir`). The runner must point `HOME` at a fresh temp dir
//! under `std::env::temp_dir()`; each test refuses to run otherwise. Tests are
//! `#[ignore]` so the default suite never touches a profile; CI runs them in
//! the isolated-HOME step (`cargo test --lib --test rust -- --ignored
//! --test-threads=1`). Run by hand only on a mock-backend host (see the
//! credential-store note above):
//!
//! ```text
//! H=$(mktemp -d "$TMPDIR/pkb-policy-home.XXXX")
//! HOME="$H" cargo test --test rust destructive_policy -- --ignored --test-threads=1
//! ```
//!
//! Fake payload only: canary text and test-literal keys/passphrases.

use paintkiduakan_lib::backup::{encrypt_snapshot, snapshot};
use paintkiduakan_lib::commands::auth::{app_bootstrap, AppState, Bootstrap, User};
use paintkiduakan_lib::commands::backup::{restore, restore_into_first_launch};
use paintkiduakan_lib::security::app_paths::db_name;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime};
use tauri::{App, Manager};

const CANARY: &str = "PKD-CANARY-destructive-policy-9c1d4e70";
const PASS: &str = "policy-test-passphrase";

/// Build a mock app with the production identifier and an owner session,
/// after proving HOME is an isolated temp dir.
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

/// The exact file family `wipe_existing_setup` used to delete: the live
/// database, its WAL/SHM siblings, the keystore sidecar, the audit log and
/// the fixed-name decoy database.
fn wipe_family(db_path: &Path) -> Vec<PathBuf> {
    vec![
        db_path.to_path_buf(),
        db_path.with_extension("db-wal"),
        db_path.with_extension("db-shm"),
        db_path.with_extension("keystore"),
        db_path.with_extension("al"),
        db_path.parent().unwrap_or(db_path).join("pkb_cache_v2.db"),
    ]
}

fn write_fixtures(paths: &[PathBuf], body: &[u8]) {
    for path in paths {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create fixture dir");
        }
        std::fs::write(path, body).expect("write fixture");
    }
}

fn assert_unchanged(paths: &[PathBuf], body: &[u8], what: &str) {
    for path in paths {
        assert!(
            path.exists(),
            "{what} deleted {} — it must not touch any file",
            path.display()
        );
        assert_eq!(
            std::fs::read(path).unwrap(),
            body,
            "{what} modified {} — it must not touch any file",
            path.display()
        );
    }
}

/// A real `.pkb1` envelope over a plaintext SQLite body, keyed with the test
/// passphrase. The restore commands must refuse before they ever open it —
/// the old v1 path would have decrypted this envelope and swapped it over the
/// live database.
fn real_envelope(dir: &Path) -> PathBuf {
    let src = dir.join("plain-src.db");
    rusqlite::Connection::open(&src)
        .unwrap()
        .execute_batch(&format!(
            "CREATE TABLE canary (v TEXT); INSERT INTO canary VALUES ('{CANARY}');"
        ))
        .unwrap();
    let snap = dir.join("plain-snap.tmp");
    snapshot::snapshot_via_backup_api(&src, None, &snap).expect("plain copy");
    let env = dir.join("plain.pkb1");
    encrypt_snapshot(&snap, &env, PASS).expect("encrypt plain");
    env
}

/// F-01 regression: the in-app reset must refuse and must not delete the
/// database, the keystore, the audit log or the decoy database — in the
/// locked state (no session), which is the state the keystore-error screen
/// and any webview script reach it in, and in the unlocked state.
#[test]
#[ignore = "isolated HOME required; see file header"]
fn wipe_and_reset_refuses_and_deletes_nothing() {
    let (app, app_data) = isolated_app();
    let db_path = app_data.join(db_name());
    let family = wipe_family(&db_path);
    write_fixtures(&family, CANARY.as_bytes());

    let expected = paintkiduakan_lib::security::destructive_policy::WIPE_RESET_UNAVAILABLE;

    // Locked shop: no session. This is the F-01 precondition — the old code
    // deleted the whole family from here.
    *app.state::<AppState>().session.lock().unwrap() = None;
    let err = paintkiduakan_lib::commands::auth::wipe_and_reset(
        app.handle().clone(),
        app.state::<AppState>().clone(),
    )
    .expect_err("the destructive reset must refuse");
    match err {
        paintkiduakan_lib::error::AppError::Forbidden(msg) => {
            assert_eq!(
                msg, expected,
                "the refusal must carry the stable public reason"
            );
        }
        other => panic!("expected a Forbidden refusal, got {other:?}"),
    }
    assert_unchanged(&family, CANARY.as_bytes(), "wipe_and_reset");

    // Unlocked shop: a session exists. The old code refused this case too,
    // but with a different ("active session") reason that said nothing about
    // the reset being disabled.
    *app.state::<AppState>().session.lock().unwrap() = Some(User {
        id: 1,
        name: "owner".into(),
        role: "owner".into(),
        is_active: true,
    });
    let err = paintkiduakan_lib::commands::auth::wipe_and_reset(
        app.handle().clone(),
        app.state::<AppState>().clone(),
    )
    .expect_err("the destructive reset must refuse");
    match err {
        paintkiduakan_lib::error::AppError::Forbidden(msg) => {
            assert_eq!(msg, expected, "the refusal reason must be stable");
        }
        other => panic!("expected a Forbidden refusal, got {other:?}"),
    }
    assert_unchanged(&family, CANARY.as_bytes(), "wipe_and_reset");
}

/// F-02b/F-02c regression: the owner-gated restore must refuse before it
/// resolves the envelope, decrypts anything or swaps a file over the live
/// database.
#[tokio::test]
#[ignore = "isolated HOME required; see file header"]
async fn restore_refuses_before_touching_any_file() {
    let (app, app_data) = isolated_app();
    let dir = tempfile::tempdir().unwrap();
    let env = real_envelope(dir.path());

    // The live database and its family must survive byte-identical.
    let legacy = app_data.join("paintkiduakan.db");
    let family = wipe_family(&legacy);
    write_fixtures(&family, CANARY.as_bytes());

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
        ),
        "the refusal must be the stable public error"
    );
    assert!(
        !err.contains("rusqlite") && !err.contains("sqlcipher") && !err.contains("io:"),
        "the refusal must not leak raw SQL or io text: {err}"
    );

    assert_unchanged(&family, CANARY.as_bytes(), "restore");
    assert!(env.exists(), "restore must not rewrite the envelope");
}

/// F-32 regression: the public first-launch restore used to wipe the legacy
/// database family and the decoy database BEFORE it decrypted anything, so a
/// wrong passphrase still destroyed files. It must refuse before any file
/// operation.
///
/// The legacy database file itself is absent here — that is the state the
/// first-launch screen runs in, and the state the old guard accepted.
#[tokio::test]
#[ignore = "isolated HOME required; see file header"]
async fn first_launch_restore_refuses_before_any_wipe() {
    let (app, app_data) = isolated_app();
    let dir = tempfile::tempdir().unwrap();
    let env = real_envelope(dir.path());

    let legacy = app_data.join("paintkiduakan.db");
    let family = wipe_family(&legacy);
    // Sidecars and the decoy database only: the live database file stays
    // absent, exactly like a machine that has never been set up.
    write_fixtures(&family[1..], CANARY.as_bytes());
    assert!(!legacy.exists(), "precondition: no live database file");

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
        ),
        "the refusal must be the stable public error"
    );

    assert_unchanged(&family[1..], CANARY.as_bytes(), "first-launch restore");
    assert!(
        !legacy.exists(),
        "the first-launch restore must not install a database"
    );
    assert!(
        env.exists(),
        "the first-launch restore must not rewrite the envelope"
    );
}

/// F-01 regression (bootstrap, NoKeywrap path): a database whose keystore
/// holds no keywrap row must be reported as a keystore error, never as a
/// fresh install — and the database, the audit log and the keystore must
/// survive byte-identical.
///
/// This is the state the removed bootstrap branch used to "repair" by wiping
/// the whole family. The branch was unreachable (`keywrap::read` maps "no
/// rows" to `AppError::NoKeywrap`), so the files survived by accident; this
/// test locks the behaviour down on purpose.
#[test]
#[ignore = "isolated HOME required; see file header"]
fn bootstrap_reports_keystore_error_and_preserves_the_database() {
    let (app, app_data) = isolated_app();
    let db_path = app_data.join(db_name());
    let audit = db_path.with_extension("al");
    let keystore = db_path.with_extension("keystore");

    // A database and an audit log, but no keywrap row: a half-finished setup
    // or a lost keystore leaves exactly this behind.
    std::fs::write(&db_path, CANARY.as_bytes()).expect("write db");
    std::fs::write(&audit, CANARY.as_bytes()).expect("write audit log");
    let db_bytes = std::fs::read(&db_path).unwrap();
    let audit_bytes = std::fs::read(&audit).unwrap();

    let boot = app_bootstrap(app.handle().clone(), app.state::<AppState>().clone())
        .expect("bootstrap must answer");

    match boot {
        Bootstrap::KeystoreError { .. } => {}
        Bootstrap::FirstLaunch => panic!("bootstrap must not report a fresh install"),
        Bootstrap::Locked => panic!("bootstrap must not report a locked install"),
        Bootstrap::Unlocked { .. } => panic!("bootstrap must not report an unlocked session"),
    }

    assert_eq!(
        std::fs::read(&db_path).unwrap(),
        db_bytes,
        "the bootstrap must not touch the database"
    );
    assert_eq!(
        std::fs::read(&audit).unwrap(),
        audit_bytes,
        "the bootstrap must not touch the audit log"
    );
    // The keystore did not exist before. Reading it may create an empty one
    // (that is how the sidecar is opened), but it must never be a leftover
    // that carries a keywrap row the owner could open by accident — and it
    // must never be a plaintext SQLite file.
    if keystore.exists() {
        let raw = std::fs::read(&keystore).unwrap();
        assert!(
            !raw.starts_with(b"SQLite format 3\0"),
            "the keystore must stay encrypted"
        );
    }
}

/// F-01 regression (bootstrap, unreadable keystore): when the keystore cannot
/// be decrypted the bootstrap must not touch the database, the audit log or
/// the keystore file itself. The decrypt fails before the sidecar is opened,
/// so the file must come out byte-identical.
#[test]
#[ignore = "isolated HOME required; see file header"]
fn bootstrap_keystore_error_preserves_an_unreadable_keystore_file() {
    let (app, app_data) = isolated_app();
    let db_path = app_data.join(db_name());
    let audit = db_path.with_extension("al");
    let keystore = db_path.with_extension("keystore");

    std::fs::write(&db_path, CANARY.as_bytes()).expect("write db");
    std::fs::write(&audit, CANARY.as_bytes()).expect("write audit log");
    std::fs::write(&keystore, b"not-a-keystore-envelope").expect("write keystore");
    let db_bytes = std::fs::read(&db_path).unwrap();
    let audit_bytes = std::fs::read(&audit).unwrap();
    let keystore_bytes = std::fs::read(&keystore).unwrap();

    let boot = app_bootstrap(app.handle().clone(), app.state::<AppState>().clone())
        .expect("bootstrap must answer");

    match boot {
        Bootstrap::KeystoreError { .. } => {}
        Bootstrap::FirstLaunch => panic!("bootstrap must not report a fresh install"),
        Bootstrap::Locked => panic!("bootstrap must not report a locked install"),
        Bootstrap::Unlocked { .. } => panic!("bootstrap must not report an unlocked session"),
    }

    assert_eq!(
        std::fs::read(&db_path).unwrap(),
        db_bytes,
        "the bootstrap must not touch the database"
    );
    assert_eq!(
        std::fs::read(&audit).unwrap(),
        audit_bytes,
        "the bootstrap must not touch the audit log"
    );
    assert_eq!(
        std::fs::read(&keystore).unwrap(),
        keystore_bytes,
        "the bootstrap must not touch the keystore file"
    );
}
