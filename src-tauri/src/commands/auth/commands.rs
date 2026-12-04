//! Auth slice — Tauri command handlers.
//!
//! Every `#[tauri::command]` function the frontend calls lives here. They are
//! thin orchestrators: validate inputs, call into `lockout`/`keystore`/`session`
//! for the security policy, mutate `AppState`, and return spec-shaped JSON.

use std::path::{Path, PathBuf};
use subtle::ConstantTimeEq;
use tauri::{AppHandle, Manager, State};

use crate::crypto::kdf::{self, random_salt};
use crate::db;
use crate::db::keywrap;
use crate::error::AppError;

use super::keystore::{
    read_keywrap_from_keystore, read_lockout_from_keystore, write_keywrap_to_keystore,
};
use super::lockout::{
    clear_lockout, current_lockout_until, handle_lockout, max_failed_attempts,
    record_failed_attempt, set_deception_flag, validate_owner_pin, DECEPTION_THRESHOLD,
};
use super::types::{now_unix, AppState, Bootstrap, Session, UnlockResult, User};

// ---------------------------------------------------------------------------
// Bootstrap / wipe
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Startup journal gate (PLAN §7.5)
// ---------------------------------------------------------------------------

/// Reconcile a pending restore journal BEFORE the empty-proof in
/// [`app_bootstrap`]. No journal file → proceed to normal classification.
/// Any settled outcome (discard, rollback, completion, roll-forward) leaves
/// live coherent → proceed. Torn/corrupt/hash-mismatch/uncertain → block
/// with a recoverable error; every byte preserved, never normal bootstrap.
pub(crate) fn reconcile_before_bootstrap(
    db_path: &Path,
    roots: &[PathBuf],
) -> Result<(), AppError> {
    use crate::backup_v2::journal::{journal_path_for, reconcile, Fx, Outcome};
    let jp = journal_path_for(db_path);
    if std::fs::symlink_metadata(&jp).is_err() {
        return Ok(());
    }
    match reconcile(&jp, roots, &Fx::default()) {
        Ok(Outcome::NoJournal) => Ok(()),
        Ok(Outcome::FailClosed(e)) => {
            log::error!("[BOOTSTRAP] restore journal fail-closed ({e}); all bytes preserved");
            Err(AppError::Internal(
                "startup blocked: an interrupted restore needs attention; nothing was changed"
                    .into(),
            ))
        }
        Ok(outcome) => {
            log::warn!(
                "[BOOTSTRAP] restore journal reconciled ({outcome:?}); continuing bootstrap"
            );
            Ok(())
        }
        Err(e) => {
            log::error!("[BOOTSTRAP] restore journal unreadable; all bytes preserved");
            Err(AppError::Internal(format!(
                "startup blocked: restore journal unreadable ({e}); nothing was changed"
            )))
        }
    }
}

/// Returns the current bootstrap state of the app.
///
/// ACL: `public` per commands.toml — intentionally unauthenticated (it is what
/// the frontend calls to decide whether to show setup, unlock, or the app).
///
/// The runtime parameter is generic so the command can be exercised against a
/// mock app in tests; the frontend contract is unchanged (no payload args).
#[tauri::command(rename_all = "snake_case")]
pub fn app_bootstrap<R: tauri::Runtime>(
    app: AppHandle<R>,
    state: State<AppState>,
) -> Result<Bootstrap, AppError> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| AppError::Io(std::io::Error::other(e.to_string())))?;
    let db_path = app_dir.join(crate::security::app_paths::db_name());

    // PLAN §7.5: reconcile a pending restore journal BEFORE the empty-proof.
    // A torn journal with no live DB must never read as "fresh install" —
    // torn/uncertain blocks with a recoverable error, bytes preserved.
    // Second root is the dirs authority (PLAN §6); missing/dup falls back
    // to the app dir so containment still checks against one real root.
    let second_root = dirs::data_local_dir()
        .map(|d| d.join(crate::obs!("in.paintkiduakan.master")))
        .filter(|p| p != &app_dir && p.exists())
        .unwrap_or_else(|| app_dir.clone());
    if let Err(e) = reconcile_before_bootstrap(&db_path, &[app_dir.clone(), second_root]) {
        // Still record the path so recovery/unlock flows can resolve files;
        // the error itself stops normal bootstrap.
        *state
            .db_path
            .lock()
            .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))? =
            Some(db_path.clone());
        return Err(e);
    }

    let db_exists = db_path.exists();

    // Source of truth for first-launch is the ENCRYPTED DB, not the keystore.
    // A database on disk means there IS an install: it is either locked or
    // unreadable, never "fresh".
    if !db_exists {
        return Ok(Bootstrap::FirstLaunch);
    }

    // DB exists. Verify the keystore holds a valid keywrap row.
    //
    // A database whose keywrap row cannot be read is reported as a keystore
    // error and NOTHING is deleted (F-01, interim fail-closed policy). The
    // old code had a branch that wiped the whole family here — database,
    // keystore, audit log and decoy — when the keystore had no keywrap row.
    // That branch was unreachable (`keywrap::read` maps "no rows" to
    // `AppError::NoKeywrap`, never to `Db(QueryReturnedNoRows)`), so the data
    // survived by accident rather than by design. It is removed instead of
    // kept: an unauthenticated, automatic delete of the shop's data is
    // exactly what the policy forbids. A setup that crashed half-way now
    // leaves the owner with their files and a keystore-error screen; clearing
    // them is a deliberate, manual act.
    //
    // ponytail: set db_path BEFORE keystore check so KeystoreError branch
    // still allows the "Try PIN Unlock" path to call unlock().
    *state
        .db_path
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))? = Some(db_path.clone());

    if let Err(e) = read_keywrap_from_keystore(&db_path) {
        log::warn!("[BOOTSTRAP] Keystore unreadable (data preserved): {e}");
        return Ok(Bootstrap::KeystoreError {
            reason: e.to_string(),
        });
    }

    // Load persisted lockout counter so it survives process restarts.
    match read_lockout_from_keystore(&db_path) {
        Ok(row) => {
            *state
                .failed_attempts
                .lock()
                .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))? =
                row.failed_attempts as u32;
        }
        Err(AppError::Db(rusqlite::Error::QueryReturnedNoRows)) => {}
        Err(e) => return Err(e),
    }

    let session = state
        .session
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
    match session.as_ref() {
        None => Ok(Bootstrap::Locked),
        Some(s) => Ok(Bootstrap::Unlocked {
            user_id: s.id,
            user: s.name.clone(),
            role: s.role.clone(),
        }),
    }
}

/// Explicit user-confirmed wipe called from the `keystore_error` recovery screen.
///
/// DISABLED by the interim fail-closed policy (owner-approved 2026-11-30).
///
/// The command used to delete the database, the keystore sidecar and the
/// audit log with no credential at all (F-01): its only guard was "no session
/// exists", which is exactly the state the lock screen and the keystore-error
/// screen are in, so any script running in the webview could reach it. Until
/// the reset requires a verified owner credential (PIN or recovery
/// passphrase) and is backed by a snapshot, the command refuses and deletes
/// nothing.
///
/// The command stays registered and its ACL row stays as it was, so the IPC
/// contract does not change — the caller gets a stable public error instead.
///
/// The runtime parameter is generic so the command can be exercised against a
/// mock app in tests; the frontend contract is unchanged (no payload args).
#[tauri::command(rename_all = "snake_case")]
pub fn wipe_and_reset<R: tauri::Runtime>(
    _app: AppHandle<R>,
    _state: State<AppState>,
) -> Result<(), AppError> {
    log::warn!(
        "[WIPE_AND_RESET] refused: {}",
        crate::security::destructive_policy::WIPE_RESET_UNAVAILABLE
    );
    Err(AppError::Forbidden(
        crate::security::destructive_policy::WIPE_RESET_UNAVAILABLE.into(),
    ))
}

// ---------------------------------------------------------------------------
// Unlock / lock
// ---------------------------------------------------------------------------

/// Unlock the database with the owner's PIN.
///
/// ACL note: commands.toml lists this as `owner`, but `unlock` is the command
/// that *creates* the session — calling `authorize` here would deny every
/// caller and brick login. The PIN check plus `lockout` is the enforcement.
#[tauri::command(rename_all = "snake_case")]
pub fn unlock(state: State<AppState>, pin: String) -> Result<UnlockResult, AppError> {
    let db_path = {
        let guard = state
            .db_path
            .lock()
            .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
        guard.clone().ok_or(AppError::NoDb)?
    };

    validate_owner_pin(&pin)?;

    if let Some(locked_until_unix) = current_lockout_until(&db_path)? {
        let now = now_unix();
        if now < locked_until_unix {
            return Err(AppError::LockedOut {
                until: locked_until_unix * 1000,
            });
        }
        clear_lockout(&db_path, &state)?;
    }

    // Deliberately NO deception short-circuit here. `try_unlock` below weighs
    // the real keywrap row alongside the decoy and duress rows, so the owner's
    // own PIN is always evaluated and `clear_lockout` on success clears the
    // flag. Routing straight into the decoy once the flag was set made three
    // mistyped PINs a one-way door: the real row was never tried again, the
    // failure counter never advanced, and no lockout could expire to reset it.
    // Interim fail-closed policy (owner-approved 2026-11-30): the automatic
    // duress wipe is disabled, so the persisted `security.wipe_on_duress` and
    // `security.wipe_timeout_minutes` settings gate nothing and are NOT read
    // here. F-33's display/persistence mismatch — the backend defaulting to
    // "on" while the UI shows "off", and the value reverting to "on" after a
    // restart — can therefore no longer arm a destructive path.
    let wipe_enabled = false;
    let wipe_timeout = 0u64;

    let decoy_db_path = crate::security::pde::decoy_db_path(&db_path);
    let result = crate::security::pin_entry::try_unlock(
        &db_path,
        &pin,
        &db_path,
        &decoy_db_path,
        wipe_enabled,
        wipe_timeout,
    );

    match result {
        Ok(unlock) => {
            let opened_path = if unlock.db_path.exists() {
                unlock.db_path.clone()
            } else {
                db_path.clone()
            };
            // Strict opener: unlock never creates, wipes, or re-keys.
            let db = db::Db::open_existing(&opened_path, &unlock.dek).map_err(AppError::Db)?;

            let user = db.with_conn(|conn| {
                let mut stmt = conn.prepare(
                    "SELECT id, name, role FROM users WHERE is_active = 1 ORDER BY id LIMIT 1",
                )?;
                stmt.query_row([], |r| {
                    Ok(User {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        role: r.get(2)?,
                        is_active: true,
                    })
                })
            })?;

            // Arm the encrypted, hash-chained audit sink. Before this, every
            // `obs::audit_event` call in the app wrote to the plain session log
            // and was dropped by the release log level — the sink had no call
            // site at all. Keyed off whichever database actually opened, so a
            // decoy session writes a decoy log and never touches the real one.
            //
            // A derived key rather than the DEK itself: one secret driving two
            // independent AEAD constructions (SQLCipher and this log) is a
            // reuse mistake worth three lines to avoid.
            let audit_key: [u8; 32] = {
                use sha2::Digest;
                let mut hasher = sha2::Sha256::new();
                hasher.update(b"pkb-audit-log-v1");
                hasher.update(db.dek());
                hasher.finalize().into()
            };
            if let Err(e) = crate::obs::init_audit_log(opened_path.with_extension("al"), audit_key)
            {
                log::warn!("[AUTH] audit log unavailable, events go to session log only: {e}");
            }

            *state
                .db
                .lock()
                .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))? = Some(db);
            crate::commands::settings::hydrate_settings_from_sql(
                state
                    .db
                    .lock()
                    .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?
                    .as_ref()
                    .ok_or(AppError::NotUnlocked)?,
                &state.settings,
            );
            *state
                .session
                .lock()
                .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))? =
                Some(user.clone());
            *state
                .failed_attempts
                .lock()
                .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))? = 0;
            clear_lockout(&db_path, &state)?;
            state
                .last_activity
                .store(now_unix(), std::sync::atomic::Ordering::SeqCst);

            // A clock moved backwards between runs can make an already-closed
            // business day look open again. An in-process baseline cannot see
            // that — the move happens while the app is down — so the guard
            // compares against a mark persisted beside the database. Run here,
            // after the audit sink is armed, so the finding lands in the
            // tamper-evident log rather than only in a warning nobody reads.
            // Detect and record, never refuse: a shop whose RTC battery died
            // must still be able to open its books.
            if let Some(behind) = crate::security::clock_guard::check_and_record(&db_path) {
                crate::obs::audit_event(
                    "SECURITY",
                    &format!(
                        "clock rollback: system time is {behind}s behind the highest \
                         value recorded at a previous unlock"
                    ),
                );
            }

            Ok(UnlockResult {
                user: Some(user),
                locked: false,
                pin_role: unlock.role,
                wipe_triggered: unlock.wipe_triggered,
            })
        }
        Err(e) => {
            let attempts = {
                let mut failed = state
                    .failed_attempts
                    .lock()
                    .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
                *failed += 1;
                *failed
            };

            record_failed_attempt(&db_path, attempts)?;

            if attempts == DECEPTION_THRESHOLD {
                set_deception_flag(&db_path, true)?;
            }

            if attempts >= max_failed_attempts(&state) {
                handle_lockout(&state, attempts)?;
            }

            Err(e)
        }
    }
}

/// Lock the database — drops the DEK (zeroized via Drop) and the cached
/// recovery passphrase (Zeroizing clears the bytes on reassignment).
#[tauri::command(rename_all = "snake_case")]
pub fn lock(state: State<AppState>) -> Result<(), AppError> {
    lock_app(state.inner())
}

/// The lock teardown.
///
/// Callable from outside a Tauri command, so the Windows session-lock
/// watcher can lock the app without the frontend asking for it.
pub fn lock_app(state: &AppState) -> Result<(), AppError> {
    // Ponytail: require active session to lock — prevents unauthenticated DoS
    {
        let guard = state
            .session
            .lock()
            .map_err(|_| AppError::Internal("session mutex poisoned".into()))?;
        guard
            .as_ref()
            .ok_or(AppError::Forbidden("no active session".into()))?;
    }
    if let Some(ref p) = *state
        .db_path
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?
    {
        let _ = set_deception_flag(p, false);
    }
    // The audit sink's key is derived from the DEK; it must not outlive the
    // unlocked session in memory. Flushes any buffered entries on the way out.
    crate::obs::close_audit_log();
    *state
        .db
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))? = None;
    *state
        .session
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))? = None;
    *state
        .recovery_passphrase
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))? = None;
    *state
        .backup_passphrase
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))? = None;
    Ok(())
}

/// Update the last-activity timestamp (called by frontend on user interaction).
#[tauri::command(rename_all = "snake_case")]
pub fn touch_activity(state: State<AppState>) -> Result<(), AppError> {
    // ACL: `stocker` per commands.toml. Without this an unauthenticated IPC
    // caller could keep an idle session alive forever, defeating the 30-minute
    // timeout. `authorize` also does the idle-expiry check itself.
    crate::security::ipc_auth::authorize("touch_activity", state.inner())?;
    state
        .last_activity
        .store(now_unix(), std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

/// Change the owner PIN (owner-only).
#[tauri::command(rename_all = "snake_case")]
pub fn change_pin(
    state: State<AppState>,
    old_pin: String,
    new_pin: String,
) -> Result<(), AppError> {
    let session = state
        .session
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
    let session_ref = session.as_ref().ok_or(AppError::NotUnlocked)?;
    if session_ref.role != "owner" {
        return Err(AppError::Unauthorized("owner role required".into()));
    }
    drop(session);

    // Defense-in-depth: validate new PIN format on the Rust side too.
    validate_owner_pin(&new_pin)?;

    let db_path = state
        .db_path
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?
        .clone()
        .ok_or(AppError::NoDb)?;
    let db = state
        .db
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
    let db = db.as_ref().ok_or(AppError::NotUnlocked)?;

    let dek = db.dek();

    // Read existing keywrap, verify old PIN.
    let mut row = read_keywrap_from_keystore(&db_path)?;
    let _ = keywrap::unwrap_with_pin(&row, &old_pin)?; // verify old PIN

    // Rewrap with new PIN.
    keywrap::rewrap_pin(&mut row, dek, &new_pin)?;

    // Persist updated keywrap.
    write_keywrap_to_keystore(&db_path, &row)?;

    Ok(())
}

// ---------------------------------------------------------------------------
// User management (owner-only)
// ---------------------------------------------------------------------------

/// Create a new cashier or stocker user. Owner-only.
#[tauri::command(rename_all = "snake_case")]
pub fn create_user(
    state: State<AppState>,
    name: String,
    role: String,
    pin: String,
) -> Result<User, AppError> {
    // Only the owner can create users.
    {
        let session = state
            .session
            .lock()
            .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
        let s = session.as_ref().ok_or(AppError::NotUnlocked)?;
        if s.role != "owner" {
            return Err(AppError::Unauthorized("owner role required".into()));
        }
    }

    // Validate role.
    if role != "cashier" && role != "stocker" {
        return Err(AppError::Crypto(
            "role must be 'cashier' or 'stocker'".into(),
        ));
    }

    // Validate PIN format (6 digits).
    validate_owner_pin(&pin)?;

    // Validate name is non-empty.
    if name.trim().is_empty() {
        return Err(AppError::Crypto("user name cannot be empty".into()));
    }

    let db = state
        .db
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
    let db = db.as_ref().ok_or(AppError::NotUnlocked)?;

    // Generate per-user PIN salt and verifier.
    let salt = random_salt();
    let params = kdf::KdfParams::PIN;
    let mut kek =
        kdf::derive_pin_kek(&pin, &salt, &params).map_err(|e| AppError::Crypto(e.to_string()))?;
    // Store the KEK as the verifier (the DB-level per-user auth checks
    // re-deriving this from input PIN against stored salt).
    let verifier: Vec<u8> = kek.to_vec();
    kdf::zeroize_key(&mut kek);

    let salt_bytes = salt.to_vec();

    let ts = (now_unix() as i64) * 1000;
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, 6, ?5, ?6)",
            rusqlite::params![name, role, &salt_bytes, &verifier, ts, ts],
        )
    })
    .map_err(AppError::Db)?;

    // Read back the inserted user to get the id.
    let user = db.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, name, role FROM users WHERE name = ?1 AND is_active = 1 LIMIT 1",
        )?;
        stmt.query_row(rusqlite::params![name], |r| {
            Ok(User {
                id: r.get(0)?,
                name: r.get(1)?,
                role: r.get(2)?,
                is_active: true,
            })
        })
    })?;

    Ok(user)
}

/// List all active users (owner-only).
#[tauri::command(rename_all = "snake_case")]
pub fn list_users(state: State<AppState>) -> Result<Vec<User>, AppError> {
    {
        let session = state
            .session
            .lock()
            .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
        let s = session.as_ref().ok_or(AppError::NotUnlocked)?;
        if s.role != "owner" {
            return Err(AppError::Unauthorized("owner role required".into()));
        }
    }

    let db = state
        .db
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
    let db = db.as_ref().ok_or(AppError::NotUnlocked)?;

    let users = db.with_conn(|conn| {
        let mut stmt =
            conn.prepare("SELECT id, name, role, is_active FROM users ORDER BY role, name")?;
        let rows = stmt.query_map([], |r| {
            Ok(User {
                id: r.get(0)?,
                name: r.get(1)?,
                role: r.get(2)?,
                is_active: r.get::<_, i64>(3)? != 0,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
    })?;

    Ok(users)
}

#[tauri::command(rename_all = "snake_case")]
pub fn logout_for_switch(state: State<AppState>) -> Result<Vec<User>, AppError> {
    {
        let session = state
            .session
            .lock()
            .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
        session.as_ref().ok_or(AppError::NotUnlocked)?;
    }

    let users = {
        let db = state
            .db
            .lock()
            .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
        let db = db.as_ref().ok_or(AppError::NotUnlocked)?;
        db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, name, role, is_active FROM users WHERE is_active = 1 ORDER BY role, name",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(User {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    role: r.get(2)?,
                    is_active: r.get::<_, i64>(3)? != 0,
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>()
        })?
    };

    *state
        .session
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))? = None;
    Ok(users)
}

/// Deactivate a user. Owner-only. Cannot deactivate yourself.
#[tauri::command(rename_all = "snake_case")]
pub fn delete_user(state: State<AppState>, user_id: i64) -> Result<(), AppError> {
    {
        let session = state
            .session
            .lock()
            .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
        let s = session.as_ref().ok_or(AppError::NotUnlocked)?;
        if s.role != "owner" {
            return Err(AppError::Unauthorized("owner role required".into()));
        }
        if s.id == user_id {
            return Err(AppError::Crypto(
                "cannot deactivate your own account".into(),
            ));
        }
    }

    let db = state
        .db
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
    let db = db.as_ref().ok_or(AppError::NotUnlocked)?;

    let affected = db
        .with_conn(|conn| {
            conn.execute(
                "UPDATE users SET is_active = 0 WHERE id = ?1 AND is_active = 1",
                rusqlite::params![user_id],
            )
        })
        .map_err(AppError::Db)?;

    if affected == 0 {
        return Err(AppError::Crypto("user not found".into()));
    }

    Ok(())
}

/// Non-owner login: authenticate a cashier or stocker by name + PIN.
///
/// Only works when the DB is already decrypted (owner must have unlocked first).
/// Returns a Session with the authenticated user.
/// Enforces the same lockout/backoff policy as owner unlock (CWE custom #9).
#[tauri::command(rename_all = "snake_case")]
pub fn login_user(state: State<AppState>, name: String, pin: String) -> Result<Session, AppError> {
    validate_owner_pin(&pin)?;

    // Check active lockout (same policy as owner unlock — CWE custom #9).
    let db_path = state
        .db_path
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?
        .clone()
        .ok_or(AppError::NoDb)?;

    // No deception check here either. It rejected every staff PIN, correct or
    // not, while the flag was up — and `clear_lockout` on the success path
    // below, the only thing that would have lowered it, sat past the early
    // return. The lockout gate is what rate-limits this door.
    if let Some(locked_until_unix) = current_lockout_until(&db_path)? {
        let now = now_unix();
        if now < locked_until_unix {
            return Err(AppError::LockedOut {
                until: locked_until_unix * 1000,
            });
        }
        clear_lockout(&db_path, &state)?;
    }

    let db = state
        .db
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
    let db = db.as_ref().ok_or(AppError::NotUnlocked)?;

    // Look up user by name.
    let user = db.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, name, role, pin_salt, pin_verifier \
             FROM users WHERE name = ?1 AND is_active = 1 LIMIT 1",
        )?;
        stmt.query_row(rusqlite::params![name], |r| {
            let id: i64 = r.get(0)?;
            let name: String = r.get(1)?;
            let role: String = r.get(2)?;
            let salt: Vec<u8> = r.get(3)?;
            let verifier: Vec<u8> = r.get(4)?;
            Ok((id, name, role, salt, verifier))
        })
    });

    let (id, name, role, salt, verifier) = match user {
        Ok(u) => u,
        Err(_) => {
            // CWE-208: equalize timing — run dummy KDF so username-not-found
            // takes the same time as a real login (~500ms Argon2id).
            let dummy_salt = kdf::random_salt();
            let params = kdf::KdfParams::PIN;
            let mut dummy_kek = kdf::derive_pin_kek(&pin, &dummy_salt, &params)
                .map_err(|e| AppError::Crypto(e.to_string()))?;
            kdf::zeroize_key(&mut dummy_kek);
            return Err(AppError::WrongPin);
        }
    };

    // Derive KEK from input PIN and compare against stored verifier.
    let params = kdf::KdfParams::PIN;
    let mut kek =
        kdf::derive_pin_kek(&pin, &salt, &params).map_err(|e| AppError::Crypto(e.to_string()))?;
    let derived_verifier = kek.to_vec();
    kdf::zeroize_key(&mut kek);

    // CWE-208: constant-time compare to prevent timing side-channel.
    if derived_verifier.ct_eq(&verifier).unwrap_u8() == 0 {
        // Record failed attempt and enforce lockout (CWE custom #9).
        let attempts = {
            let mut failed = state
                .failed_attempts
                .lock()
                .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
            *failed += 1;
            *failed
        };
        record_failed_attempt(&db_path, attempts)?;
        if attempts >= max_failed_attempts(&state) {
            handle_lockout(&state, attempts)?;
        }
        if attempts == DECEPTION_THRESHOLD {
            set_deception_flag(&db_path, true)?;
        }
        return Err(AppError::WrongPin);
    }

    let authenticated_user = User {
        id,
        name,
        role,
        is_active: true,
    };
    *state
        .session
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))? =
        Some(authenticated_user.clone());
    *state
        .failed_attempts
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))? = 0;
    clear_lockout(&db_path, &state)?;
    // `last_activity` is process-global, not per-session: without this stamp a
    // user-switch after a quiet spell inherits the previous user's stale
    // timestamp and `authorize` expires the brand-new session on its first
    // command.
    state
        .last_activity
        .store(now_unix(), std::sync::atomic::Ordering::SeqCst);

    Ok(Session {
        user: Some(authenticated_user),
        locked: false,
    })
}

#[cfg(test)]
mod tests {
    use super::super::lockout::read_deception_flag;
    use super::*;
    use crate::commands::recovery::first_launch_setup_at_path;
    use crate::db::keywrap::PinRole;
    use tauri::Manager;

    /// Blocker regression. `DECEPTION_THRESHOLD` (3) fires below the lockout
    /// threshold (5), so the flag was raised with no lockout window to expire,
    /// and every later unlock short-circuited into `unlock_into_decoy` — which
    /// only ever tried the decoy and duress rows and never advanced the failure
    /// counter. The real keywrap row was therefore never evaluated again and
    /// nothing could ever clear the flag: three mistyped PINs permanently
    /// locked the owner out of their own books, and on an install with no PDE
    /// rows at all every PIN, correct or not, returned WrongPin forever.
    #[test]
    fn a_correct_pin_still_unlocks_after_deception_mode_is_set() {
        let app = tauri::test::mock_builder()
            .manage(AppState::default())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("mock app should build");
        let state = app.state::<AppState>();

        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("pkb.db");
        if let Err(e) = first_launch_setup_at_path(
            state.inner(),
            &db_path,
            "123456".into(),
            "correct horse battery staple".into(),
            "Test Shop".into(),
            String::new(),
            String::new(),
            None,
        ) {
            // Sealing the keystore sidecar needs an OS keyring that hands the
            // secret back on readback. A headless CI box, a locked Keychain or
            // a build with no `keyring` backend feature has none — an
            // environment fact, not this regression. Same skip the
            // `security::dpapi_keystore` tests take.
            assert!(
                e.to_string().contains("keyring"),
                "first-launch setup should succeed: {e}"
            );
            eprintln!("keyring cannot hold a secret here — skipping");
            return;
        }

        // Back at the lock screen, three typos later.
        *state.session.lock().unwrap() = None;
        *state.db.lock().unwrap() = None;
        set_deception_flag(&db_path, true).unwrap();
        assert!(read_deception_flag(&db_path).unwrap(), "precondition");

        let result =
            unlock(state.clone(), "123456".into()).expect("the real PIN must still open the DB");
        assert_eq!(result.pin_role, PinRole::Real, "must open the real DB");
        assert!(!result.wipe_triggered);
        assert!(
            !read_deception_flag(&db_path).unwrap(),
            "a correct real PIN must clear the deception flag, not leave a one-way door"
        );
    }

    /// Regression (F-01): the bootstrap branch that wiped a database whose
    /// keystore held no keywrap row was unreachable, because an empty
    /// keystore reports `AppError::NoKeywrap` and never
    /// `Db(QueryReturnedNoRows)`. The branch is gone; this pins the error
    /// shape it used to match on so the two can never drift apart again —
    /// and it is why the data survived "by accident" until now.
    #[test]
    fn an_empty_keystore_reports_no_keywrap_not_a_missing_row() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("paintkiduakan.db");

        let err =
            read_keywrap_from_keystore(&db_path).expect_err("an empty keystore has no keywrap row");
        assert!(
            matches!(err, AppError::NoKeywrap),
            "an empty keystore must report NoKeywrap, got {err:?}"
        );
    }

    fn gate_roots(base: &std::path::Path) -> [PathBuf; 2] {
        let r0 = base.join("r0");
        let r1 = base.join("r1");
        std::fs::create_dir_all(&r0).unwrap();
        std::fs::create_dir_all(&r1).unwrap();
        [r0, r1]
    }

    /// PLAN §7.5 ordering: with no journal beside the DB the gate is a
    /// no-op — the empty-proof below still classifies a missing DB as
    /// first-launch and a present one as locked.
    #[test]
    fn startup_gate_no_journal_allows_normal_boot() {
        let t = tempfile::tempdir().unwrap();
        let roots = gate_roots(t.path());
        // DB absent + no journal → proceed (FirstLaunch path untouched).
        super::reconcile_before_bootstrap(&roots[0].join("live.db"), &roots).unwrap();
        // DB present + no journal → proceed.
        std::fs::write(roots[0].join("live.db"), b"shop-bytes").unwrap();
        super::reconcile_before_bootstrap(&roots[0].join("live.db"), &roots).unwrap();
    }

    /// Torn journal blocks bootstrap and preserves every live byte — never
    /// a silent fall-through to FirstLaunch, never a delete.
    #[test]
    fn startup_gate_torn_journal_blocks_and_preserves_live() {
        use crate::backup_v2::journal::journal_path_for;
        let t = tempfile::tempdir().unwrap();
        let roots = gate_roots(t.path());
        let db = roots[0].join("live.db");
        std::fs::write(&db, b"shop-bytes").unwrap();
        std::fs::write(journal_path_for(&db), b"{torn").unwrap();
        let err = super::reconcile_before_bootstrap(&db, &roots).unwrap_err();
        assert!(
            matches!(err, AppError::Internal(_)),
            "torn journal must block bootstrap with a recoverable error, got {err:?}"
        );
        assert_eq!(std::fs::read(&db).unwrap(), b"shop-bytes");
        assert!(
            journal_path_for(&db).exists(),
            "journal preserved for forensics"
        );
    }

    /// Prepared-but-untouched journal settles (owned stage discarded) and
    /// bootstrap continues with the live DB intact.
    #[test]
    fn startup_gate_prepared_untouched_settles_and_continues() {
        use crate::backup_v2::journal::{Fx, PrepareSpec, RestoreMode};
        let t = tempfile::tempdir().unwrap();
        let roots = gate_roots(t.path());
        let live_db = roots[0].join("live.db");
        let live_ks = roots[0].join("live.ks");
        std::fs::write(&live_db, b"old-db-bytes").unwrap();
        std::fs::write(&live_ks, b"old-ks-bytes").unwrap();
        let stage_src = roots[1].join("incoming.db");
        std::fs::write(&stage_src, b"new-db-bytes........").unwrap();
        let sealed_src = roots[1].join("sealed.ks");
        std::fs::write(&sealed_src, b"old-ks-bytes").unwrap();
        let j = crate::backup_v2::journal::prepare(
            PrepareSpec {
                mode: RestoreMode::Existing,
                generation: "550e8400-e29b-41d4-a716-446655440000".into(),
                dest_db: live_db.clone(),
                dest_keystore: live_ks.clone(),
                dest_keystore_ext: None,
                roots: [roots[0].clone(), roots[1].clone()],
                stage_db_src: stage_src,
                stage_keystore_src: Some(sealed_src),
            },
            &Fx::default(),
        )
        .unwrap();
        super::reconcile_before_bootstrap(&live_db, &roots).unwrap();
        assert_eq!(std::fs::read(&live_db).unwrap(), b"old-db-bytes");
        assert!(!j.stage_dir.exists(), "owned stage discarded");
    }
}
