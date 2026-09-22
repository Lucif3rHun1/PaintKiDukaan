//! Tauri command surface for manual backup, restore and test-restore.
//!
//! These commands are thin wrappers around `crate::backup`. All heavy lifting
//! (PKB1 envelope, Argon2id KDF, AES-256-GCM chunking, rusqlite backup API,
//! atomic swap, SQLite quick_check) lives in the backup module.

use std::path::PathBuf;

use chrono::Utc;
use tauri::{Manager, State};
use tempfile::NamedTempFile;
use zeroize::{Zeroize, Zeroizing};

use crate::backup::{
    scheduler,
    atomic_swap, decrypt_and_verify, encrypt_snapshot, list_backup_targets, snapshot, BackupError,
    BackupMetadata, BackupTarget, TestRestoreResult,
};
use crate::commands::auth::AppState;
use crate::commands::recovery::wipe_existing_setup;
use crate::obs;
use crate::security::ipc_auth;

const PKB1_MAGIC: &[u8; 4] = b"PKB1";

/// Canonicalise a caller-supplied envelope path.
///
/// There is deliberately no directory allowlist. The owner picks the file
/// through `cmd_pick_backup_file`, and the backups that survive a dead machine
/// live on a USB stick, the Desktop or a synced folder — never in the app's own
/// `backups` directory, which is empty on the replacement PC. What makes a
/// restore safe is the PKB1 magic check plus AES-256-GCM authentication
/// against a key the caller must supply, not where the file sits.
fn canonicalize_and_validate_path(raw: &str) -> Result<PathBuf, String> {
    let canonical = dunce::canonicalize(PathBuf::from(raw))
        .map_err(|e| format!("path not found or inaccessible: {e}"))?;
    if !canonical.is_file() {
        return Err("backup path is not a file".into());
    }
    Ok(canonical)
}

fn validate_envelope_magic(path: &std::path::Path) -> Result<(), String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| format!("cannot read envelope: {e}"))?;
    let mut header = [0u8; 8];
    file.read_exact(&mut header)
        .map_err(|_| "envelope too small to contain header bytes".to_string())?;
    if &header[0..4] != PKB1_MAGIC {
        return Err("invalid envelope: bad magic bytes".into());
    }
    let version = u16::from_be_bytes([header[4], header[5]]);
    if version == 0 || version > 10 {
        return Err(format!("invalid envelope: unsupported version {version}"));
    }
    Ok(())
}

/// Summary of backup health returned by [`backup_status`].
#[derive(Clone, Debug, serde::Serialize)]
pub struct BackupStatus {
    /// Timestamp of the last successful backup, if any.
    pub last_backup_unix_ms: Option<i64>,
    /// Timestamp of the last successful test-restore, if any.
    pub last_test_restore_unix_ms: Option<i64>,
    /// Hours since the last backup (0.0 if never backed up).
    pub backup_age_hours: f64,
    /// Currently available backup targets.
    pub targets: Vec<BackupTarget>,
    /// Configured gap between automatic backups, in hours.
    pub interval_hours: i64,
    /// Number of envelopes retention keeps.
    pub retention_count: i64,
    /// True when no backup has ever run, or the last one is older than
    /// `interval_hours`. The scheduler cannot run while the app is locked or
    /// the recovery passphrase is not in memory, so this is how an overdue
    /// backup reaches the shop owner.
    pub is_due: bool,
    /// Whether the last backup this session was keyed with the recovery
    /// passphrase (`Some(true)` — portable, opens anywhere) or with the
    /// SQLCipher DEK fallback (`Some(false)` — machine-bound). `None` when
    /// no backup has run since the app started.
    pub last_backup_portable: Option<bool>,
}

/// Backup knobs read from the `settings` singleton row.
pub struct BackupSettings {
    pub interval_hours: i64,
    pub retention_count: i64,
    pub last_backup_unix_ms: Option<i64>,
}

/// Read the backup knobs from SQL. Falls back to defaults when the database
/// is locked (app not unlocked yet) so callers never have to handle that.
pub fn read_backup_settings(state: &AppState) -> BackupSettings {
    let mut cfg = BackupSettings {
        interval_hours: scheduler::DEFAULT_INTERVAL_HOURS,
        retention_count: scheduler::DEFAULT_RETENTION_COUNT,
        last_backup_unix_ms: None,
    };
    let Ok(guard) = state.db.lock() else {
        return cfg;
    };
    let Some(db) = guard.as_ref() else {
        return cfg;
    };
    let _ = db.with_conn(|c| {
        c.query_row(
            "SELECT backup_interval_hours, backup_retention_count, last_backup_unix_ms \
             FROM settings WHERE id = 1",
            [],
            |r| {
                Ok((
                    r.get::<_, Option<i64>>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                ))
            },
        )
        .map(|(interval, retention, last)| {
            if let Some(v) = interval.filter(|v| *v > 0) {
                cfg.interval_hours = v;
            }
            if let Some(v) = retention.filter(|v| *v > 0) {
                cfg.retention_count = v;
            }
            cfg.last_backup_unix_ms = last;
        })
    });
    cfg
}

/// Persist a successful backup timestamp to both the in-memory cache and the
/// `settings` row that the day-close backup gate reads.
pub fn record_backup(state: &AppState, created_at_unix_ms: i64) {
    if let Ok(mut g) = state.last_backup_unix_ms.lock() {
        *g = Some(created_at_unix_ms);
    }
    if let Ok(guard) = state.db.lock() {
        if let Some(db) = guard.as_ref() {
            let _ = db.with_conn(|c| {
                c.execute(
                    "UPDATE settings SET last_backup_unix_ms = ?1 WHERE id = 1",
                    [created_at_unix_ms],
                )
            });
        }
    }
}

impl From<BackupError> for String {
    fn from(e: BackupError) -> Self {
        format!("backup failed: {e}")
    }
}

fn err_str(e: BackupError) -> String {
    e.into()
}

/// List available backup targets.
#[tauri::command(rename_all = "snake_case")]
pub fn list_targets(state: State<'_, AppState>) -> Result<Vec<BackupTarget>, String> {
    if let Err(e) = ipc_auth::authorize_err("list_targets", state.inner()) {
        return Err(e.to_string());
    }
    list_backup_targets().map_err(err_str)
}

/// Core backup work — no `state.db` lock held, so it's safe to call from
/// inside other Tauri commands (e.g. `cmd_trigger_day_close` before the day
/// close INSERT).
pub(crate) fn do_backup<R: tauri::Runtime>(
    state: &AppState,
    app: &tauri::AppHandle<R>,
    passphrase_override: Option<String>,
) -> Result<BackupMetadata, String> {
    let mut keyed_with_passphrase = true;
    let mut passphrase = match passphrase_override
        .filter(|p| !p.is_empty())
        .map(Zeroizing::new)
    {
        Some(p) => p,
        None => {
            // Try in-memory recovery passphrase first (set during onboarding
            // or via Settings → System → Change recovery passphrase).
            let from_state = state
                .recovery_passphrase
                .lock()
                .map_err(|e| format!("backup failed: recovery-passphrase mutex poisoned: {e}"))?
                .clone();
            match from_state {
                Some(p) => p,
                None => {
                    keyed_with_passphrase = false;
                    // Fallback: the passphrase is an in-memory-only field that
                    // isn't persisted to disk. After an app restart it's None
                    // unless the user re-enters it. Use the DEK (available after
                    // unlock) so backup doesn't fail silently after restart.
                    let db_guard =
                        state.db.lock().map_err(|e| format!("lock poisoned: {e}"))?;
                    let db = db_guard
                        .as_ref()
                        .ok_or_else(|| "backup failed: database not unlocked".to_string())?;
                    let dek_hex: String =
                        db.dek().iter().map(|b| format!("{:02x}", b)).collect();
                    Zeroizing::new(dek_hex)
                }
            }
        }
    };

    let result = (|| -> Result<BackupMetadata, String> {
        let targets = list_backup_targets().map_err(err_str)?;
        let target = targets
            .into_iter()
            .find(|t| t.available)
            .ok_or_else(|| "backup failed: no available backup target".to_string())?;

        let live_db = resolve_live_db_path(app);
        if !live_db.exists() {
            return Err("backup failed: no live database to back up".into());
        }

        let target_dir = PathBuf::from(target.path);
        std::fs::create_dir_all(&target_dir).map_err(|e| err_str(BackupError::Io(e)))?;

        let timestamp = Utc::now().format("%Y%m%d-%H%M%S").to_string();
        let envelope_path = target_dir.join(format!("paintkiduakan-{timestamp}.pkb1"));

        // Snapshot into the OS temporary directory so a crash never leaves a
        // plaintext copy inside the backup target folder.
        let temp_snapshot = NamedTempFile::new().map_err(|e| err_str(BackupError::Io(e)))?;
        let temp_path = temp_snapshot.path().to_path_buf();

        // Read DEK from AppState.db so the snapshot is encrypted at the
        // SQLCipher level even when the recovery passphrase is missing.
        // Propagate lock errors (poisoned mutex = another thread panicked)
        // rather than silently degrading to a plaintext temp snapshot.
        let dek: Option<[u8; 32]> = {
            let guard = state
                .db
                .lock()
                .map_err(|e| format!("backup failed: db mutex poisoned: {e}"))?;
            let db = guard
                .as_ref()
                .ok_or_else(|| "backup failed: database not unlocked".to_string())?;
            Some(*db.dek())
        };
        snapshot::snapshot_via_backup_api(&live_db, dek.as_ref(), &temp_path).map_err(err_str)?;

        let metadata = encrypt_snapshot(&temp_path, &envelope_path, &passphrase).map_err(err_str)?;

        // Drop the tempfile handle so the OS removes the plaintext snapshot.
        drop(temp_snapshot);
        Ok(metadata)
    })();

    passphrase.zeroize();
    if result.is_ok() {
        if let Ok(mut g) = state.last_backup_portable.lock() {
            *g = Some(keyed_with_passphrase);
        }
    }
    result
}

/// Candidate envelope keys for a restore: what the caller just typed in the
/// restore dialog first, then the same two `do_backup` picks from — the
/// in-memory recovery passphrase, then the SQLCipher DEK hex it falls back to
/// when the passphrase is not in memory (which is every day-close backup after
/// an app restart).
///
/// The caller-supplied passphrase has to come first and has to exist at all:
/// `state.recovery_passphrase` is in-memory only and is `None` after every
/// restart, and on a replacement machine there is no DEK either, so it is the
/// only key a portable envelope can ever be opened with.
///
/// RESIDUAL RISK: a DEK-keyed envelope is machine-bound. The DEK only exists
/// on this machine, so such a backup will NOT open after a drive or machine
/// replacement — exactly the disaster backups exist for. Only a
/// passphrase-keyed backup is portable; `BackupStatus.last_backup_portable`
/// surfaces which kind the last backup was.
fn restore_key_candidates(state: &AppState, supplied: Option<String>) -> Vec<Zeroizing<String>> {
    let mut keys: Vec<Zeroizing<String>> = Vec::new();
    if let Some(p) = supplied.filter(|p| !p.is_empty()) {
        keys.push(Zeroizing::new(p));
    }
    if let Ok(g) = state.recovery_passphrase.lock() {
        if let Some(p) = g.clone() {
            keys.push(p);
        }
    }
    if let Ok(g) = state.db.lock() {
        if let Some(db) = g.as_ref() {
            keys.push(Zeroizing::new(
                db.dek().iter().map(|b| format!("{:02x}", b)).collect::<String>(),
            ));
        }
    }
    keys
}

/// Run `op` against each candidate key until one opens the envelope.
fn with_restore_keys<T>(
    state: &AppState,
    supplied: Option<String>,
    what: &str,
    mut op: impl FnMut(&str) -> Result<T, BackupError>,
) -> Result<T, String> {
    let keys = restore_key_candidates(state, supplied);
    let mut last: Option<BackupError> = None;
    for key in &keys {
        match op(key) {
            Ok(v) => return Ok(v),
            Err(e) => last = Some(e),
        }
    }
    Err(match last {
        Some(e) => err_str(e),
        None => format!("{what} failed: no recovery passphrase on file"),
    })
}

/// Create a new `.pkb1` backup of the live database.
#[tauri::command(rename_all = "snake_case")]
pub fn backup_now<R: tauri::Runtime>(
    state: State<'_, AppState>,
    app: tauri::AppHandle<R>,
    passphrase: Option<String>,
) -> Result<BackupMetadata, String> {
    if let Err(e) = ipc_auth::authorize_err("backup_now", state.inner()) {
        return Err(e.to_string());
    }
    let metadata = do_backup(state.inner(), &app, passphrase)?;
    record_backup(state.inner(), metadata.created_at_unix_ms);

    // Same retention sweep the scheduler runs, so manual backups can't grow
    // the folder without bound either.
    let cfg = read_backup_settings(state.inner());
    if let Some(dir) = std::path::Path::new(&metadata.envelope_path).parent() {
        if let Err(e) = scheduler::prune(dir, cfg.retention_count.max(1) as usize) {
            log::warn!("[backup] retention sweep failed: {e}");
        }
    }

    Ok(metadata)
}

/// Restore the live database from a `.pkb1` envelope.
#[tauri::command(rename_all = "snake_case")]
pub fn restore<R: tauri::Runtime>(
    state: State<'_, AppState>,
    app: tauri::AppHandle<R>,
    path: String,
    passphrase: Option<String>,
) -> Result<(), String> {
    if let Err(e) = ipc_auth::authorize_err("restore", state.inner()) {
        return Err(e.to_string());
    }
    let canonical = canonicalize_and_validate_path(&path)?;
    validate_envelope_magic(&canonical)?;

    let live_db = resolve_live_db_path(&app);

    let temp_plaintext = NamedTempFile::new().map_err(|e| err_str(BackupError::Io(e)))?;
    let temp_path = temp_plaintext.path().to_path_buf();

    with_restore_keys(state.inner(), passphrase, "restore", |key| {
        decrypt_and_verify(&canonical, key, &temp_path)
    })?;

    // AEAD only proves the envelope round-tripped intact; it says nothing
    // about whether the pages inside were healthy when the snapshot was taken.
    // Gate the swap the same way `test_restore` does, so a corrupt snapshot
    // never replaces a live database that was fine.
    {
        let conn = rusqlite::Connection::open(&temp_path).map_err(|e| err_str(e.into()))?;
        let quick_check: String = conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .map_err(|e| err_str(e.into()))?;
        if !quick_check.eq_ignore_ascii_case("ok") {
            return Err(format!(
                "restore failed: database quick_check reported: {quick_check}"
            ));
        }
    }

    atomic_swap(&live_db, &temp_path).map_err(err_str)?;

    drop(temp_plaintext);

    // ponytail: intentionally do NOT update last_backup_unix_ms here —
    // this is a restore, not a backup. Touching the timestamp would make
    // the "backup overdue" banner go green and unblock day-close gates
    // even though no new backup was created.

    Ok(())
}

/// Decrypt a `.pkb1` envelope directly into the first-launch target location.
///
/// This is the only route a backup has onto a replacement machine, so it runs
/// before any session can exist and is ACL'd `public`. The bootstrap-only
/// window is enforced by state instead: `app_bootstrap` calls it first launch
/// exactly when the live database file is absent, so once that file exists the
/// shop is set up and the owner-gated `restore` is the way back.
#[tauri::command(rename_all = "snake_case")]
pub fn restore_into_first_launch<R: tauri::Runtime>(
    state: State<'_, AppState>,
    app: tauri::AppHandle<R>,
    path: String,
    passphrase: Option<String>,
) -> Result<(), String> {
    if let Err(e) = ipc_auth::authorize_err("restore_into_first_launch", state.inner()) {
        return Err(e.to_string());
    }

    let target_db = app
        .path()
        .app_data_dir()
        .map(|d| d.join(obs!("paintkiduakan.db")))
        .unwrap_or_else(|_| PathBuf::from(obs!("paintkiduakan.db")));
    if target_db.exists() {
        return Err("restore failed: this app is already set up".into());
    }

    let canonical = canonicalize_and_validate_path(&path)?;
    validate_envelope_magic(&canonical)?;

    // Clears a keystore or sidecars left behind by a crashed setup attempt.
    wipe_existing_setup(&target_db).map_err(|e| e.to_string())?;

    let temp_plaintext = NamedTempFile::new().map_err(|e| err_str(BackupError::Io(e)))?;
    let temp_path = temp_plaintext.path().to_path_buf();

    // There is no open DB and no in-memory passphrase here, so the one the
    // owner just typed is the only key that can open the envelope.
    with_restore_keys(state.inner(), passphrase, "restore", |key| {
        decrypt_and_verify(&canonical, key, &temp_path)
    })?;

    if let Err(e) = std::fs::rename(&temp_path, &target_db) {
        log::warn!("rename failed ({e}), falling back to copy+remove");
        std::fs::copy(&temp_path, &target_db).map_err(|e| err_str(BackupError::Io(e)))?;
        std::fs::remove_file(&temp_path).map_err(|e| err_str(BackupError::Io(e)))?;
    }

    drop(temp_plaintext);

    Ok(())
}

/// Decrypt and verify a `.pkb1` envelope without modifying the live database.
#[tauri::command(rename_all = "snake_case")]
pub fn test_restore<R: tauri::Runtime>(
    state: State<'_, AppState>,
    _app: tauri::AppHandle<R>,
    path: String,
    passphrase: Option<String>,
) -> Result<TestRestoreResult, String> {
    if let Err(e) = ipc_auth::authorize_err("test_restore", state.inner()) {
        return Err(e.to_string());
    }
    let canonical = canonicalize_and_validate_path(&path)?;
    validate_envelope_magic(&canonical)?;

    let result = with_restore_keys(state.inner(), passphrase, "test-restore", |key| {
        crate::backup::test_restore(&canonical, key)
    })?;

    if result.ok {
        *state.last_test_restore_unix_ms.lock().map_err(|e| format!("lock poisoned: {e}"))? = Some(Utc::now().timestamp_millis());
    }

    Ok(result)
}

/// Return the current backup health status.
#[tauri::command(rename_all = "snake_case")]
pub fn backup_status(state: State<'_, AppState>) -> Result<BackupStatus, String> {
    ipc_auth::authorize_err("backup_status", state.inner())?;
    let now = Utc::now().timestamp_millis();
    let cfg = read_backup_settings(state.inner());
    // The in-memory cache is empty after a restart; `settings` survives it.
    let last_backup = (*state
        .last_backup_unix_ms
        .lock()
        .map_err(|e| format!("lock poisoned: {e}"))?)
    .or(cfg.last_backup_unix_ms);
    let last_test_restore = *state.last_test_restore_unix_ms.lock().map_err(|e| format!("lock poisoned: {e}"))?;

    let backup_age_hours = last_backup
        .map(|ts| ((now - ts) as f64) / 3_600_000.0)
        .unwrap_or(0.0)
        .max(0.0);

    let targets = list_backup_targets().map_err(err_str)?;

    Ok(BackupStatus {
        last_backup_unix_ms: last_backup,
        last_test_restore_unix_ms: last_test_restore,
        backup_age_hours,
        targets,
        interval_hours: cfg.interval_hours,
        retention_count: cfg.retention_count,
        is_due: scheduler::is_due(last_backup, now, cfg.interval_hours),
        last_backup_portable: *state
            .last_backup_portable
            .lock()
            .map_err(|e| format!("lock poisoned: {e}"))?,
    })
}

/// Resolve the filesystem path of the live SQLCipher database.
///
/// TODO(slice-A): Read `settings.db_path` from the persistent settings store
/// once Slice A exposes it. Until then the default data-local path is used.
fn resolve_live_db_path<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> PathBuf {
    app.path()
        .app_data_dir()
        .map(|d| d.join(obs!("paintkiduakan.db")))
        .unwrap_or_else(|_| PathBuf::from(obs!("paintkiduakan.db")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_error_to_string_contains_kind() {
        let e = BackupError::Integrity;
        let s: String = e.into();
        assert!(s.contains("integrity check failed"));
    }

    /// Regression: with no recovery passphrase in memory (every day-close
    /// backup after a restart) `do_backup` keys the envelope with the DEK
    /// hex. The restore paths must be able to open that envelope again.
    #[test]
    fn dek_keyed_envelope_reopens_without_passphrase() {
        let state = AppState::default();
        *state.db.lock().unwrap() = Some(crate::db::Db::open_in_memory().expect("db"));
        assert!(state.recovery_passphrase.lock().unwrap().is_none());

        let dek_hex: String = {
            let guard = state.db.lock().unwrap();
            guard
                .as_ref()
                .unwrap()
                .dek()
                .iter()
                .map(|b| format!("{:02x}", b))
                .collect()
        };

        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("snapshot.db");
        std::fs::write(&plain, b"SQLite format 3\0 plausible snapshot bytes").unwrap();
        let envelope = dir.path().join("backup.pkb1");
        encrypt_snapshot(&plain, &envelope, &dek_hex).expect("encrypt");

        let restored = dir.path().join("restored.db");
        with_restore_keys(&state, None, "restore", |key| {
            decrypt_and_verify(&envelope, key, &restored)
        })
        .expect("DEK-keyed envelope must reopen on the machine that wrote it");
        assert_eq!(
            std::fs::read(&restored).unwrap(),
            std::fs::read(&plain).unwrap()
        );
    }

    /// Regression: a backup keyed with a passphrase the owner typed must be
    /// openable by typing that same passphrase back on a machine that has
    /// neither the passphrase in memory nor the DEK — the disaster-recovery
    /// case the whole backup feature exists for.
    #[test]
    fn typed_passphrase_reopens_envelope_on_a_bare_machine() {
        let state = AppState::default();
        assert!(state.db.lock().unwrap().is_none());
        assert!(state.recovery_passphrase.lock().unwrap().is_none());

        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("snapshot.db");
        std::fs::write(&plain, b"SQLite format 3\0 plausible snapshot bytes").unwrap();
        let envelope = dir.path().join("backup.pkb1");
        encrypt_snapshot(&plain, &envelope, "paint-shop-2026-key").expect("encrypt");

        // No key candidates at all without the typed passphrase.
        let restored = dir.path().join("restored.db");
        assert!(with_restore_keys(&state, None, "restore", |key| {
            decrypt_and_verify(&envelope, key, &restored)
        })
        .is_err());

        with_restore_keys(&state, Some("paint-shop-2026-key".into()), "restore", |key| {
            decrypt_and_verify(&envelope, key, &restored)
        })
        .expect("the passphrase the owner typed must open the envelope");
        assert_eq!(
            std::fs::read(&restored).unwrap(),
            std::fs::read(&plain).unwrap()
        );

        // A wrong passphrase must still fail rather than fall through.
        assert!(with_restore_keys(&state, Some("wrong-passphrase".into()), "restore", |key| {
            decrypt_and_verify(&envelope, key, &restored)
        })
        .is_err());
    }

    #[test]
    fn validate_envelope_magic_rejects_non_magic_file() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), b"NOT_A_PKB1_FILE").unwrap();
        let result = validate_envelope_magic(tmp.path());
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("bad magic bytes"));
    }

    #[test]
    fn validate_envelope_magic_rejects_too_small() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), b"AB").unwrap();
        let result = validate_envelope_magic(tmp.path());
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("too small"));
    }

    #[test]
    fn validate_envelope_magic_accepts_valid_magic() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let mut data = vec![0u8; 64];
        data[..4].copy_from_slice(b"PKB1");
        data[4..6].copy_from_slice(&1u16.to_be_bytes());
        std::fs::write(tmp.path(), &data).unwrap();
        assert!(validate_envelope_magic(tmp.path()).is_ok());
    }
}

#[cfg(test)]
mod poc_tests {
    use tauri::Manager;

    fn plant_owner_session(state: &super::AppState) {
        use crate::commands::auth::User as AuthUser;
        *state.session.lock().unwrap() = Some(AuthUser {
            id: 1,
            name: "owner".into(),
            role: "owner".into(),
            is_active: true,
        });
    }

    #[test]
    fn test_restore_rejects_path_traversal() {
        let app = tauri::test::mock_builder()
            .manage(super::AppState::default())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("mock app should build");
        let state = app.state::<super::AppState>();
        plant_owner_session(&state);
        *state.recovery_passphrase.lock().unwrap() = Some("toy-passphrase".to_string().into());

        let err = super::test_restore(
            state.clone(),
            app.handle().clone(),
            "../../../etc/passwd".into(),
            None,
        )
        .unwrap_err();
        assert!(
            err.contains("path not found") || err.contains("bad magic bytes"),
            "traversal path should be rejected: {}",
            err
        );
    }

    #[test]
    fn test_restore_rejects_bad_magic() {
        let app = tauri::test::mock_builder()
            .manage(super::AppState::default())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("mock app should build");
        let state = app.state::<super::AppState>();
        plant_owner_session(&state);
        *state.recovery_passphrase.lock().unwrap() = Some("toy-passphrase".to_string().into());

        let dir = tempfile::tempdir().unwrap();
        let probe = dir.path().join("fake.pkb1");
        std::fs::write(&probe, b"NOT_PKB1_MAGIC_BYTES_HERE").unwrap();

        let err = super::test_restore(
            state.clone(),
            app.handle().clone(),
            probe.to_string_lossy().into_owned(),
            None,
        )
        .unwrap_err();
        assert!(
            err.contains("bad magic bytes") || err.contains("too small"),
            "bad magic should be rejected: {}",
            err
        );
    }

    #[test]
    fn test_restore_rejects_missing_path() {
        let app = tauri::test::mock_builder()
            .manage(super::AppState::default())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("mock app should build");
        let state = app.state::<super::AppState>();
        plant_owner_session(&state);
        *state.recovery_passphrase.lock().unwrap() = Some("toy-passphrase".to_string().into());

        let missing = std::env::temp_dir().join("missing-file.pkb1");
        let err = super::test_restore(
            state,
            app.handle().clone(),
            missing.to_string_lossy().into_owned(),
            None,
        )
        .unwrap_err();
        assert!(
            err.contains("path not found") || err.contains("not found"),
            "missing path should be rejected: {}",
            err
        );
    }
}
