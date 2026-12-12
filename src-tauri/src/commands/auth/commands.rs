//! Auth slice — Tauri command handlers.
//!
//! Every `#[tauri::command]` function the frontend calls lives here. They are
//! thin orchestrators: validate inputs, call into `lockout`/`keystore`/`session`
//! for the security policy, mutate `AppState`, and return spec-shaped JSON.

use std::path::{Path, PathBuf};
use subtle::ConstantTimeEq;
use tauri::{AppHandle, State};
use zeroize::Zeroizing;

use crate::crypto::kdf::{self, random_salt};
use crate::db;
use crate::db::keywrap;
use crate::error::AppError;

use super::continuity::Continuity;
use super::keystore::{
    read_keywrap_from_keystore, read_lockout_from_keystore, write_keywrap_to_keystore,
};
use super::lockout::{
    check_lockout, clear_after_pin_unlock, clear_lockout, is_session_expired, record_pin_failure,
    set_deception_flag, validate_owner_pin,
};
use super::session::{authorize_usb_unlock, refresh_usb_trust, UsbApproval};
use super::types::{now_unix, AppState, Bootstrap, LockNotice, Session, UnlockResult, User};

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
    _app: AppHandle<R>,
    state: State<AppState>,
) -> Result<Bootstrap, AppError> {
    let mut continuity = state.auth_before_replacement()?;
    // The shop store lives in the resolved app-data directory. Tauri's
    // `app_data_dir()` is the roaming directory on Windows and does not hold
    // the shop files — the legacy-name migration and the log directory both
    // resolve through `app_paths`.
    let app_dir = crate::security::app_paths::store_dir();
    let db_path = app_dir.join(crate::security::app_paths::db_name());

    // PLAN §7.5: reconcile a pending restore journal BEFORE the empty-proof.
    // A torn journal with no live DB must never read as "fresh install" —
    // torn/uncertain blocks with a recoverable error, bytes preserved.
    // Second root is the dirs authority (PLAN §6); missing/dup falls back
    // to the app dir so containment still checks against one real root.
    let second_root = crate::security::app_paths::roaming_data_dir();
    let second_root = if second_root != app_dir && second_root.exists() {
        second_root
    } else {
        app_dir.clone()
    };
    if std::fs::symlink_metadata(crate::backup_v2::journal::journal_path_for(&db_path)).is_ok() {
        continuity.replace_database();
        if let Some(gate) = state.usb_gate.as_ref() {
            gate.invalidate_ephemeral();
        }
    }
    if let Err(e) = reconcile_before_bootstrap(&db_path, &[app_dir.clone(), second_root]) {
        // Still record the path so recovery/unlock flows can resolve files;
        // the error itself stops normal bootstrap.
        *state
            .db_path
            .lock()
            .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))? =
            Some(db_path.clone());
        if let Some(gate) = state.usb_gate.as_ref() {
            gate.set_durable_trust(Err(crate::security::usb_gate::UsbGateFault::Keystore));
        }
        return Err(e);
    }

    let db_exists = db_path.exists();

    // Source of truth for first-launch is the ENCRYPTED DB, not the keystore.
    // A database on disk means there IS an install: it is either locked or
    // unreadable, never "fresh".
    if !db_exists {
        refresh_usb_trust(&state, None)?;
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
        let _ = refresh_usb_trust(&state, Some(&db_path));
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

    let usb_ticket =
        match refresh_usb_trust(&state, Some(&db_path)).and_then(|()| state.usb_admission()) {
            Ok(ticket) => ticket,
            Err(_) => return Ok(Bootstrap::Locked),
        };
    let session = state
        .session
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
    if state.check_usb_admission(usb_ticket).is_err() {
        return Ok(Bootstrap::Locked);
    }
    match session.as_ref() {
        None => Ok(Bootstrap::Locked),
        Some(s) => Ok(Bootstrap::Unlocked {
            user_id: s.id,
            user: s.name.clone(),
            role: s.role.clone(),
            generation: state.session_generation().to_string(),
            pin_role: continuity.pin_role().ok_or(AppError::NotUnlocked)?,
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
pub fn unlock(
    state: State<AppState>,
    pin: String,
    staff_pin: Option<String>,
    usb_approval: Option<UsbApproval>,
) -> Result<UnlockResult, AppError> {
    let pin = Zeroizing::new(pin);
    let staff_pin = staff_pin.map(Zeroizing::new);
    let mut continuity = state.auth_before_replacement()?;
    if state
        .session
        .lock()
        .map_err(|_| AppError::Internal("session lock poisoned".into()))?
        .is_some()
    {
        return Err(AppError::Conflict("App is already unlocked".into()));
    }
    let db_path = {
        let guard = state
            .db_path
            .lock()
            .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
        guard.clone().ok_or(AppError::NoDb)?
    };

    let (usb_ticket, approved_session) = authorize_usb_unlock(
        &state,
        &db_path,
        &pin,
        staff_pin.as_ref().map(|pin| pin.as_str()),
        usb_approval,
        &mut continuity,
    )?;
    validate_owner_pin(&pin)?;
    if let Some(pin) = staff_pin.as_ref() {
        validate_owner_pin(pin)?;
    }
    if approved_session.is_none() {
        check_lockout(&db_path, &state)?;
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
    let (db, user, resume_from_generation, pin_role, opened_path, wipe_triggered) =
        if let Some((db, user, resume)) = approved_session {
            (
                db,
                user,
                resume,
                keywrap::PinRole::Real,
                db_path.clone(),
                false,
            )
        } else {
            let result = crate::security::pin_entry::try_unlock(
                &db_path,
                &pin,
                &db_path,
                &decoy_db_path,
                wipe_enabled,
                wipe_timeout,
            );
            state.check_usb_admission(usb_ticket)?;
            let unlock = match result {
                Ok(unlock) => unlock,
                Err(error) => return record_pin_failure(&db_path, &state, &mut continuity, error),
            };
            let opened_path = if unlock.db_path.exists() {
                unlock.db_path.clone()
            } else {
                db_path.clone()
            };
            // Strict opener: unlock never creates, wipes, or re-keys.
            let db = db::Db::open_existing(&opened_path, &unlock.dek).map_err(AppError::Db)?;
            let identity = prepare_unlock_user(
                &db,
                &continuity,
                unlock.role,
                staff_pin.as_ref().map(|pin| pin.as_str()),
            );
            state.check_usb_admission(usb_ticket)?;
            let (user, resume) = match identity {
                Ok(identity) => identity,
                Err(AppError::WrongPin) => {
                    return record_pin_failure(
                        &db_path,
                        &state,
                        &mut continuity,
                        AppError::WrongPin,
                    );
                }
                Err(err) => return Err(err),
            };
            (
                db,
                user,
                resume,
                unlock.role,
                opened_path,
                unlock.wipe_triggered,
            )
        };
    {
        state.check_usb_admission(usb_ticket)?;
        let mut db_guard = state
            .db
            .lock()
            .map_err(|_| AppError::Internal("database lock poisoned".into()))?;
        let mut session = state
            .session
            .lock()
            .map_err(|_| AppError::Internal("session lock poisoned".into()))?;
        clear_after_pin_unlock(
            &db_path,
            &state,
            staff_pin.is_none() && pin_role == keywrap::PinRole::Real,
        )?;
        crate::commands::settings::hydrate_session_settings(&db, &state)?;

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
        if let Err(e) = crate::obs::init_audit_log(opened_path.with_extension("al"), audit_key) {
            log::warn!("[AUTH] audit log unavailable, events go to session log only: {e}");
        }

        if let Err(error) = state.check_usb_admission(usb_ticket) {
            teardown_session(&state, &mut continuity, &mut db_guard, &mut session)?;
            return Err(error);
        }
        state
            .last_activity
            .store(now_unix(), std::sync::atomic::Ordering::SeqCst);
        *db_guard = Some(db);
        state.replace_session(&mut session, Some(user.clone()));
        continuity.authenticated(pin_role);
        let generation = state.session_generation().to_string();
        if let Err(error) = state.check_usb_admission(usb_ticket) {
            teardown_session(&state, &mut continuity, &mut db_guard, &mut session)?;
            return Err(error);
        }
        drop(session);
        drop(db_guard);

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

        state.check_usb_admission(usb_ticket)?;
        Ok(UnlockResult {
            user: Some(user),
            locked: false,
            pin_role,
            wipe_triggered,
            generation,
            resume_from_generation,
        })
    }
}

pub(super) fn prepare_unlock_user(
    db: &db::Db,
    continuity: &Continuity,
    pin_role: keywrap::PinRole,
    staff_pin: Option<&str>,
) -> Result<(User, Option<String>), AppError> {
    let candidate = continuity.matching_candidate(db.file_identity(), pin_role);
    let user = if let Some(pin) = staff_pin {
        // The DB stays local until the exact previous staff account verifies.
        let id_role = candidate
            .filter(|candidate| matches!(candidate.role.as_str(), "cashier" | "stocker"))
            .map(|candidate| UserLookup::IdRole(candidate.user_id, candidate.role.as_str()));
        verify_user_pin(db, id_role, pin)?
    } else {
        db.with_raw(|conn| conn.query_row(
            "SELECT id, name, role FROM users WHERE role = 'owner' AND is_active = 1 ORDER BY id LIMIT 1",
            [],
            |r| Ok(User { id: r.get(0)?, name: r.get(1)?, role: r.get(2)?, is_active: true }),
        ))
        .map_err(|_| AppError::Internal("Could not read active owner".into()))?
    };
    let resume = candidate.and_then(|candidate| candidate.resume(&user));
    Ok((user, resume))
}

/// Lock the database — drops the DEK (zeroized via Drop) and the cached
/// recovery passphrase (Zeroizing clears the bytes on reassignment).
/// A retry can confirm the same teardown only while that session is still locked.
#[tauri::command(rename_all = "snake_case")]
pub fn lock(
    state: State<AppState>,
    source_generation: String,
) -> Result<Option<LockNotice>, AppError> {
    let generation = source_generation
        .parse::<u64>()
        .ok()
        .filter(|generation| generation.to_string() == source_generation)
        .ok_or_else(|| AppError::Validation("Invalid session generation".into()))?;
    lock_generation(state.inner(), generation, LockKind::Request)
}

#[derive(PartialEq, Eq)]
enum LockKind {
    Request,
    #[cfg(test)]
    Native,
    Idle,
}

/// The lock teardown.
///
/// Callable from outside a Tauri command, so the Windows session-lock
/// watcher can lock the app without the frontend asking for it.
#[cfg(test)]
pub(crate) fn lock_app(state: &AppState, generation: u64) -> Result<Option<LockNotice>, AppError> {
    lock_generation(state, generation, LockKind::Native)
}

pub(crate) fn lock_if_idle(
    state: &AppState,
    generation: u64,
) -> Result<Option<LockNotice>, AppError> {
    lock_generation(state, generation, LockKind::Idle)
}

/// Native callbacks fence admission immediately, then the worker tears down
/// whichever session holds credentials. Never read or reset deception here.
pub(crate) fn lock_for_usb(state: &AppState) -> Result<Option<LockNotice>, AppError> {
    let mut continuity = state.auth_transition();
    let mut db = state.db.lock().map_err(|_| AppError::UsbUnavailable)?;
    let mut session = state.session.lock().map_err(|_| AppError::UsbUnavailable)?;
    if db.is_none() && session.is_none() {
        return Ok(None);
    }
    let source_generation = state.session_generation();
    if let Some(user) = session.as_ref() {
        continuity.record_lock(
            source_generation,
            user,
            db.as_ref().and_then(db::Db::file_identity),
        );
    } else {
        continuity.invalidate_lineage();
    }
    teardown_session(state, &mut continuity, &mut db, &mut session)?;
    continuity.acknowledge_lock(source_generation);
    Ok(Some(LockNotice {
        source_generation: source_generation.to_string(),
    }))
}

fn lock_generation(
    state: &AppState,
    generation: u64,
    kind: LockKind,
) -> Result<Option<LockNotice>, AppError> {
    let mut continuity = state.auth_transition();
    let mut db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("database lock poisoned".into()))?;
    let mut session = state
        .session
        .lock()
        .map_err(|_| AppError::Internal("session lock poisoned".into()))?;
    let notice = || LockNotice {
        source_generation: generation.to_string(),
    };
    let Some(user) = session.as_ref() else {
        return Ok((kind == LockKind::Request
            && db.is_none()
            && continuity.acknowledged_lock(generation))
        .then(notice));
    };
    if state.session_generation() != generation
        || (kind == LockKind::Idle && !is_session_expired(state))
    {
        return Ok(None);
    }
    if state.usb_admission().is_ok() && !continuity.replacing_database() {
        if let Some(ref p) = *state
            .db_path
            .lock()
            .map_err(|_| AppError::Internal("database path lock poisoned".into()))?
        {
            let _ = set_deception_flag(p, false);
        }
    }
    continuity.record_lock(
        generation,
        user,
        db.as_ref().and_then(db::Db::file_identity),
    );
    if let Err(error) = teardown_session(state, &mut continuity, &mut db, &mut session) {
        continuity.invalidate_lineage();
        return Err(error);
    }
    continuity.acknowledge_lock(generation);
    Ok(Some(notice()))
}

pub(crate) fn teardown_session(
    state: &AppState,
    continuity: &mut Continuity,
    db: &mut Option<db::Db>,
    session: &mut std::sync::MutexGuard<'_, Option<User>>,
) -> Result<(), AppError> {
    // The audit sink's key is derived from the DEK; it must not outlive the
    // unlocked session in memory. Flushes any buffered entries on the way out.
    crate::obs::close_audit_log();
    *db = None;
    state.replace_session(session, None);
    continuity.close_database();
    crate::commands::settings::clear_settings(state);
    let clear = |secret: &std::sync::Mutex<Option<Zeroizing<String>>>| match secret.lock() {
        Ok(mut guard) => {
            *guard = None;
            Ok(())
        }
        Err(mut poisoned) => {
            **poisoned.get_mut() = None;
            Err(AppError::Internal("passphrase lock poisoned".into()))
        }
    };
    let recovery = clear(&state.recovery_passphrase);
    recovery.and(clear(&state.backup_passphrase))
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
    let old_pin = Zeroizing::new(old_pin);
    let new_pin = Zeroizing::new(new_pin);
    let generation = state.session_generation();
    crate::security::ipc_auth::authorize("change_pin", state.inner())?;
    let mut continuity = state.auth_before_replacement()?;
    super::session::real_owner_id(&state, &continuity, generation)?;

    validate_owner_pin(&new_pin)?;
    let mut verified = super::session::verify_owner_keywrap(&state, &old_pin, &mut continuity)?;
    drop(old_pin);
    keywrap::rewrap_pin(&mut verified.row, &verified.dek, &new_pin)?;
    write_keywrap_to_keystore(&verified.db_path, &verified.row)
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
    // Staff sign-in looks up `name = ?1 AND is_active = 1`, so a second active
    // account with the exact same name could never sign in.
    let inserted = db
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at) \
                 SELECT ?1, ?2, ?3, ?4, 6, ?5, ?6 \
                 WHERE NOT EXISTS (SELECT 1 FROM users WHERE name = ?1 AND is_active = 1)",
                rusqlite::params![name, role, &salt_bytes, &verifier, ts, ts],
            )
        })
        .map_err(AppError::Db)?;
    if inserted == 0 {
        return Err(AppError::Conflict(
            "Another active account already uses this sign-in name".into(),
        ));
    }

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
    let mut continuity = state.auth_before_replacement()?;
    let db_guard = state
        .db
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
    let db = db_guard.as_ref().ok_or(AppError::NotUnlocked)?;
    let mut session = state
        .session
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
    session.as_ref().ok_or(AppError::NotUnlocked)?;

    let users = db.with_conn(|conn| {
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
    })?;

    state.replace_session(&mut session, None);
    continuity.invalidate_lineage();
    // Keep the DB open for staff authentication, but hydrate only after login.
    crate::commands::settings::clear_settings(&state);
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

/// Replace a staff PIN and reactivate the same historical account.
#[tauri::command(rename_all = "snake_case")]
pub fn cmd_reset_staff_pin(
    state: State<AppState>,
    user_id: i64,
    new_pin: String,
    owner_pin: String,
) -> Result<User, AppError> {
    let new_pin = Zeroizing::new(new_pin);
    let owner_pin = Zeroizing::new(owner_pin);
    let generation = state.session_generation();
    let usb_ticket = state.usb_admission()?;
    crate::security::ipc_auth::authorize("cmd_reset_staff_pin", &state)?;
    let mut continuity = state.auth_before_replacement()?;
    let actor = match super::session::real_owner_id(&state, &continuity, generation) {
        Ok(actor) => actor,
        Err(refused) => {
            // Decoy/duress: fail like a wrong owner PIN would — same format
            // checks, same PIN-KDF cost — so the refusal is not a timing tell.
            if matches!(
                continuity.pin_role(),
                Some(keywrap::PinRole::Decoy | keywrap::PinRole::Duress)
            ) {
                validate_owner_pin(&new_pin)?;
                validate_owner_pin(&owner_pin)?;
                if let Ok(mut burn) =
                    kdf::derive_pin_kek(&owner_pin, &random_salt(), &kdf::KdfParams::PIN)
                {
                    kdf::zeroize_key(&mut burn);
                }
            }
            return Err(refused);
        }
    };
    state.check_usb_admission(usb_ticket)?;
    validate_owner_pin(&new_pin)?;

    // Failed owner verification can tear down the session; no DB or session
    // mutex is held at this point.
    let verified = super::session::verify_owner_keywrap(&state, &owner_pin, &mut continuity)
        .map_err(|error| match error {
            AppError::Db(_) | AppError::Crypto(_) | AppError::Io(_) | AppError::Internal(_) => {
                AppError::Internal("Could not verify owner credentials".into())
            }
            error => error,
        })?;
    drop(owner_pin);
    let salt = random_salt();
    let verifier = Zeroizing::new(
        kdf::derive_pin_kek(&new_pin, &salt, &kdf::KdfParams::PIN)
            .map_err(|_| AppError::Crypto("Could not reset staff PIN".into()))?,
    );
    drop(new_pin);

    let db_guard = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("database lock poisoned".into()))?;
    let db = db_guard.as_ref().ok_or(AppError::NotUnlocked)?;
    if !bool::from(db.dek().ct_eq(&*verified.dek)) {
        return Err(AppError::Unauthorized("owner verification failed".into()));
    }
    let user = write_staff_pin(db, user_id, actor, &salt, verifier.as_slice(), || {
        if super::session::real_owner_id(&state, &continuity, generation)? != actor {
            return Err(AppError::Unauthorized("owner verification failed".into()));
        }
        state.check_usb_admission(usb_ticket)
    })
    .map_err(|error| match error {
        AppError::Db(_) => AppError::Internal("Could not reset staff PIN".into()),
        error => error,
    })?;
    drop(db_guard);
    crate::obs::audit_event(
        "SECURITY",
        &format!("staff_pin_reset actor_id={actor} user_id={user_id}"),
    );
    Ok(user)
}

fn write_staff_pin(
    db: &db::Db,
    user_id: i64,
    actor: i64,
    salt: &[u8],
    verifier: &[u8],
    before_commit: impl FnOnce() -> Result<(), AppError>,
) -> Result<User, AppError> {
    use rusqlite::OptionalExtension;

    db.with_tx(|tx| {
        let owner_active: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1 AND role = 'owner' AND is_active = 1)",
            [actor],
            |r| r.get(0),
        )?;
        if !owner_active {
            return Err(AppError::Unauthorized("owner verification failed".into()));
        }
        let (name, role): (String, String) = tx
            .query_row(
                "SELECT name, role FROM users WHERE id = ?1",
                [user_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound("Staff account not found".into()))?;
        if !matches!(role.as_str(), "cashier" | "stocker") {
            return Err(AppError::Forbidden("Only staff PINs can be reset".into()));
        }
        // Staff sign-in compares the stored name with `name = ?1` across active users.
        let duplicate_active: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM users WHERE name = ?1 AND is_active = 1 AND id <> ?2)",
            rusqlite::params![name, user_id],
            |r| r.get(0),
        )?;
        if duplicate_active {
            return Err(AppError::Conflict(
                "Resolve the active account with the same sign-in name before resetting this PIN"
                    .into(),
            ));
        }
        tx.execute(
            "UPDATE users SET pin_salt = ?1, pin_verifier = ?2, pin_length = 6, \
                 is_active = 1, updated_at = ?3 WHERE id = ?4",
            rusqlite::params![salt, verifier, (now_unix() as i64) * 1000, user_id],
        )?;
        before_commit()?;
        Ok(User {
            id: user_id,
            name,
            role,
            is_active: true,
        })
    })
}

/// Non-owner login: authenticate a cashier or stocker by name + PIN.
///
/// Only works when the DB is already decrypted (owner must have unlocked first).
/// Returns a Session with the authenticated user.
/// Enforces the same lockout/backoff policy as owner unlock (CWE custom #9).
#[tauri::command(rename_all = "snake_case")]
pub fn login_user(state: State<AppState>, name: String, pin: String) -> Result<Session, AppError> {
    let pin = Zeroizing::new(pin);
    let usb_ticket = state.usb_admission()?;
    let mut continuity = state.auth_before_replacement()?;
    state.check_usb_admission(usb_ticket)?;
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
    check_lockout(&db_path, &state)?;

    let mut db_guard = state
        .db
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
    let db = db_guard.as_ref().ok_or(AppError::NotUnlocked)?;

    let authenticated_user = match verify_user_pin(db, Some(UserLookup::Name(&name)), &pin) {
        Ok(user) => user,
        Err(AppError::WrongPin) => {
            drop(db_guard);
            return record_pin_failure(&db_path, &state, &mut continuity, AppError::WrongPin);
        }
        Err(err) => return Err(err),
    };
    let mut session = state
        .session
        .lock()
        .map_err(|_| AppError::Internal("session lock poisoned".into()))?;
    clear_lockout(&db_path, &state)?;
    crate::commands::settings::hydrate_session_settings(db, &state)?;
    state.check_usb_admission(usb_ticket)?;
    // `last_activity` is process-global, not per-session: without this stamp a
    // user-switch after a quiet spell inherits the previous user's stale
    // timestamp and `authorize` expires the brand-new session on its first
    // command.
    state
        .last_activity
        .store(now_unix(), std::sync::atomic::Ordering::SeqCst);
    state.replace_session(&mut session, Some(authenticated_user.clone()));
    let pin_role = continuity.pin_role();
    if let Some(pin_role) = pin_role {
        continuity.authenticated(pin_role);
    } else {
        continuity.invalidate_lineage();
    }

    if let Err(error) = state.check_usb_admission(usb_ticket) {
        teardown_session(&state, &mut continuity, &mut db_guard, &mut session)?;
        return Err(error);
    }
    Ok(Session {
        user: Some(authenticated_user),
        locked: false,
        generation: state.session_generation().to_string(),
        pin_role,
    })
}

enum UserLookup<'a> {
    Name(&'a str),
    IdRole(i64, &'a str),
}

fn verify_user_pin(
    db: &db::Db,
    lookup: Option<UserLookup<'_>>,
    pin: &str,
) -> Result<User, AppError> {
    use rusqlite::OptionalExtension;

    let row = db
        .with_raw(|conn| {
            let read = |r: &rusqlite::Row<'_>| {
                Ok((
                    User {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        role: r.get(2)?,
                        is_active: true,
                    },
                    r.get::<_, Vec<u8>>(3)?,
                    Zeroizing::new(r.get::<_, Vec<u8>>(4)?),
                ))
            };
            match lookup {
                Some(UserLookup::Name(name)) => conn
                    .query_row(
                        "SELECT id, name, role, pin_salt, pin_verifier FROM users \
                         WHERE name = ?1 AND is_active = 1 LIMIT 1",
                        [name],
                        read,
                    )
                    .optional(),
                Some(UserLookup::IdRole(id, role)) => conn
                    .query_row(
                        "SELECT id, name, role, pin_salt, pin_verifier FROM users \
                         WHERE id = ?1 AND role = ?2 AND is_active = 1",
                        rusqlite::params![id, role],
                        read,
                    )
                    .optional(),
                None => Ok(None),
            }
        })
        .map_err(|_| AppError::Internal("Could not read user credentials".into()))?;
    // Run the KDF even when no account matches; do not expose which check failed.
    let dummy_salt = kdf::random_salt();
    let salt = row
        .as_ref()
        .map_or(dummy_salt.as_slice(), |r| r.1.as_slice());
    let derived = Zeroizing::new(
        kdf::derive_pin_kek(pin, salt, &kdf::KdfParams::PIN)
            .map_err(|_| AppError::Crypto("Could not verify PIN".into()))?,
    );
    match row {
        Some((user, _, verifier))
            if derived.as_slice().ct_eq(verifier.as_slice()).unwrap_u8() == 1 =>
        {
            Ok(user)
        }
        _ => Err(AppError::WrongPin),
    }
}

#[cfg(test)]
mod tests {
    use super::super::lockout::read_deception_flag;
    use super::*;
    use crate::commands::recovery::first_launch_setup_at_path;
    use crate::db::keywrap::PinRole;
    use tauri::Manager;

    #[cfg(not(windows))]
    mod staff_pin_reset {
        use super::*;

        const OWNER_PIN: &str = "123456";
        const OLD_PIN: &str = "654321";
        const NEW_PIN: &str = "678901";

        fn shop() -> (tauri::App<tauri::test::MockRuntime>, tempfile::TempDir) {
            let app = tauri::test::mock_app();
            app.manage(AppState::default());
            let root = tempfile::tempdir().unwrap();
            first_launch_setup_at_path(
                app.state::<AppState>().inner(),
                &root.path().join("shop.db"),
                OWNER_PIN.into(),
                "synthetic staff recovery phrase".into(),
                "Test shop".into(),
                String::new(),
                String::new(),
                None,
            )
            .unwrap();
            (app, root)
        }

        fn staff_snapshot(state: &AppState, id: i64) -> (Vec<u8>, Vec<u8>, bool) {
            let guard = state.db.lock().unwrap();
            guard.as_ref().unwrap().with_raw(|conn| {
                conn.query_row(
                    "SELECT pin_salt, pin_verifier, is_active FROM users WHERE id = ?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap()
            })
        }

        #[test]
        fn restored_inactive_cashier_reactivates_in_place_and_keeps_history() {
            let (app, _dir) = shop();
            let state = app.state::<AppState>();
            let staff = create_user(
                state.clone(),
                "Cashier".into(),
                "cashier".into(),
                OLD_PIN.into(),
            )
            .unwrap();
            {
                let guard = state.db.lock().unwrap();
                guard.as_ref().unwrap().with_tx(|tx| {
                    tx.execute(
                        "INSERT INTO locations (name, created_at, updated_at, created_by) VALUES ('Historical location', 1, 1, ?1)",
                        [staff.id],
                    )?;
                    // Build the same post-restore row state without opening an archive or using platform storage.
                    tx.execute("UPDATE users SET is_active = 0 WHERE role <> 'owner'", [])
                }).unwrap();
            }
            assert!(!staff_snapshot(&state, staff.id).2);
            let user =
                cmd_reset_staff_pin(state.clone(), staff.id, NEW_PIN.into(), OWNER_PIN.into())
                    .unwrap();
            assert_eq!(
                serde_json::to_value(user).unwrap(),
                serde_json::json!({
                    "id": staff.id, "name": "Cashier", "role": "cashier", "is_active": true,
                })
            );
            {
                let guard = state.db.lock().unwrap();
                let db = guard.as_ref().unwrap();
                assert!(matches!(
                    verify_user_pin(db, Some(UserLookup::Name("Cashier")), OLD_PIN),
                    Err(AppError::WrongPin)
                ));
                let history = db
                    .with_raw(|tx| {
                        tx.query_row(
                    "SELECT u.id, u.name FROM locations l JOIN users u ON u.id = l.created_by \
                     WHERE l.name = 'Historical location'",
                    [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
                )
                    })
                    .unwrap();
                assert_eq!(history, (staff.id, "Cashier".into()));
            }
            logout_for_switch(state.clone()).unwrap();
            let session = login_user(state, "Cashier".into(), NEW_PIN.into()).unwrap();
            assert_eq!(session.user.unwrap().id, staff.id);
        }

        #[test]
        fn active_stocker_pin_resets_and_invalid_targets_are_rejected() {
            let (app, _dir) = shop();
            let state = app.state::<AppState>();
            let staff = create_user(
                state.clone(),
                "Stocker".into(),
                "stocker".into(),
                OLD_PIN.into(),
            )
            .unwrap();
            let original = staff_snapshot(&state, staff.id);
            let owner = staff_snapshot(&state, 1);
            assert!(matches!(
                cmd_reset_staff_pin(state.clone(), 1, NEW_PIN.into(), OWNER_PIN.into()),
                Err(AppError::Forbidden(_))
            ));
            assert!(matches!(
                cmd_reset_staff_pin(state.clone(), i64::MAX, NEW_PIN.into(), OWNER_PIN.into()),
                Err(AppError::NotFound(_))
            ));
            assert!(matches!(
                cmd_reset_staff_pin(state.clone(), staff.id, "bad".into(), OWNER_PIN.into()),
                Err(AppError::InvalidPinFormat)
            ));
            assert_eq!(staff_snapshot(&state, staff.id), original);
            assert_eq!(staff_snapshot(&state, 1), owner);

            let user =
                cmd_reset_staff_pin(state.clone(), staff.id, NEW_PIN.into(), OWNER_PIN.into())
                    .unwrap();
            assert_eq!(
                (user.id, user.role.as_str(), user.is_active),
                (staff.id, "stocker", true)
            );
            let guard = state.db.lock().unwrap();
            let db = guard.as_ref().unwrap();
            assert!(matches!(
                verify_user_pin(db, Some(UserLookup::Name("Stocker")), OLD_PIN),
                Err(AppError::WrongPin)
            ));
            assert_eq!(
                verify_user_pin(db, Some(UserLookup::Name("Stocker")), NEW_PIN)
                    .unwrap()
                    .id,
                staff.id
            );
        }

        #[test]
        fn create_user_refuses_a_duplicate_active_login_name() {
            let (app, _dir) = shop();
            let state = app.state::<AppState>();
            let first = create_user(
                state.clone(),
                "Ravi".into(),
                "cashier".into(),
                OLD_PIN.into(),
            )
            .unwrap();
            let before = staff_snapshot(&state, first.id);
            assert!(matches!(
                create_user(
                    state.clone(),
                    "Ravi".into(),
                    "stocker".into(),
                    NEW_PIN.into()
                ),
                Err(AppError::Conflict(_))
            ));
            assert_eq!(staff_snapshot(&state, first.id), before);
            // Same rules as the reset path: case-sensitive, and inactive accounts don't count.
            create_user(
                state.clone(),
                "ravi".into(),
                "cashier".into(),
                NEW_PIN.into(),
            )
            .unwrap();
            delete_user(state.clone(), first.id).unwrap();
            let again = create_user(
                state.clone(),
                "Ravi".into(),
                "stocker".into(),
                NEW_PIN.into(),
            )
            .unwrap();
            assert_ne!(again.id, first.id);
        }

        #[test]
        fn duplicate_active_login_name_refuses_reset_without_mutating_either_account() {
            let (app, _dir) = shop();
            let state = app.state::<AppState>();
            let historical = create_user(
                state.clone(),
                "Shared name".into(),
                "cashier".into(),
                OLD_PIN.into(),
            )
            .unwrap();
            delete_user(state.clone(), historical.id).unwrap();
            let active = create_user(
                state.clone(),
                "Shared name".into(),
                "stocker".into(),
                "654322".into(),
            )
            .unwrap();
            let old = staff_snapshot(&state, historical.id);
            let current = staff_snapshot(&state, active.id);
            let reset =
                |id| cmd_reset_staff_pin(state.clone(), id, NEW_PIN.into(), OWNER_PIN.into());
            assert!(matches!(reset(historical.id), Err(AppError::Conflict(_))));
            assert_eq!(staff_snapshot(&state, historical.id), old);
            assert_eq!(staff_snapshot(&state, active.id), current);

            {
                let guard = state.db.lock().unwrap();
                guard
                    .as_ref()
                    .unwrap()
                    .with_raw(|conn| {
                        conn.execute(
                            "UPDATE users SET name = 'shared name' WHERE id = ?1",
                            [active.id],
                        )
                    })
                    .unwrap();
            }
            assert!(
                reset(historical.id).unwrap().is_active,
                "existing login is case-sensitive"
            );
        }

        #[test]
        fn wrong_owner_pin_uses_persisted_budget_and_non_real_or_staff_sessions_are_denied() {
            let (app, dir) = shop();
            let state = app.state::<AppState>();
            let staff = create_user(
                state.clone(),
                "Cashier".into(),
                "cashier".into(),
                OLD_PIN.into(),
            )
            .unwrap();
            delete_user(state.clone(), staff.id).unwrap();
            let before = staff_snapshot(&state, staff.id);
            let path = dir.path().join("shop.db");
            let reset = |pin: &str| {
                cmd_reset_staff_pin(state.clone(), staff.id, NEW_PIN.into(), pin.into())
            };
            assert!(matches!(reset("999999"), Err(AppError::WrongPin)));
            assert_eq!(
                read_lockout_from_keystore(&path).unwrap().failed_attempts,
                1
            );
            for role in [PinRole::Decoy, PinRole::Duress] {
                state.auth_transition().authenticated(role);
                assert!(matches!(reset(OWNER_PIN), Err(AppError::Unauthorized(_))));
            }
            {
                let mut continuity = state.auth_transition();
                state.replace_session(&mut state.session.lock().unwrap(), Some(staff.clone()));
                continuity.authenticated(PinRole::Real);
            }
            assert!(matches!(reset(OWNER_PIN), Err(AppError::Unauthorized(_))));
            assert_eq!(
                read_lockout_from_keystore(&path).unwrap().failed_attempts,
                1
            );
            assert_eq!(staff_snapshot(&state, staff.id), before);
        }

        #[test]
        fn stale_generation_at_commit_rolls_back_pin_and_activation() {
            let (app, _dir) = shop();
            let state = app.state::<AppState>();
            let staff = create_user(
                state.clone(),
                "Cashier".into(),
                "cashier".into(),
                OLD_PIN.into(),
            )
            .unwrap();
            delete_user(state.clone(), staff.id).unwrap();
            let before = staff_snapshot(&state, staff.id);
            let generation = state.session_generation();
            let continuity = state.auth_before_replacement().unwrap();
            let actor =
                super::super::super::session::real_owner_id(&state, &continuity, generation)
                    .unwrap();
            let result = {
                let guard = state.db.lock().unwrap();
                write_staff_pin(
                    guard.as_ref().unwrap(),
                    staff.id,
                    actor,
                    &[1; 32],
                    &[2; 32],
                    || {
                        state
                            .session_generation
                            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        super::super::super::session::real_owner_id(&state, &continuity, generation)
                            .map(|_| ())
                    },
                )
            };
            assert!(matches!(result, Err(AppError::Unauthorized(_))));
            assert_eq!(staff_snapshot(&state, staff.id), before);
        }
    }

    fn continuity_shop() -> Option<(tauri::App<tauri::test::MockRuntime>, tempfile::TempDir)> {
        let app = tauri::test::mock_app();
        app.manage(AppState::default());
        let root = tempfile::tempdir().unwrap();
        if let Err(e) = first_launch_setup_at_path(
            app.state::<AppState>().inner(),
            &root.path().join("pkb.db"),
            "123456".into(),
            "correct horse battery staple".into(),
            "Continuity Test Shop".into(),
            String::new(),
            String::new(),
            None,
        ) {
            assert!(e.to_string().contains("keyring"), "first-launch setup: {e}");
            eprintln!("keyring cannot hold a secret here — skipping");
            return None;
        }
        Some((app, root))
    }

    #[test]
    fn continuity_owner_survives_wrong_pin_backoff_and_repeated_lock() {
        let Some((app, root)) = continuity_shop() else {
            return;
        };
        let state = app.state::<AppState>();
        let generation = state.session_generation();
        let source = generation.to_string();
        let wrong = (generation + 1).to_string();
        assert!(lock(state.clone(), wrong.clone()).unwrap().is_none());
        let locked = lock_app(state.inner(), generation).unwrap().unwrap();
        assert_eq!(locked.source_generation, source);
        assert!(state.db.lock().unwrap().is_none());
        assert!(state.recovery_passphrase.lock().unwrap().is_none());
        assert!(lock_app(state.inner(), generation).unwrap().is_none());
        assert!(lock(state.clone(), wrong).unwrap().is_none());
        for _ in 0..2 {
            assert_eq!(
                lock(state.clone(), source.clone())
                    .unwrap()
                    .unwrap()
                    .source_generation,
                source
            );
        }

        let path = root.path().join("pkb.db");
        for _ in 1..5 {
            assert!(matches!(
                unlock(state.clone(), "654321".into(), None, None),
                Err(AppError::WrongPin)
            ));
        }
        assert!(matches!(
            unlock(state.clone(), "654321".into(), None, None),
            Err(AppError::LockedOut { .. })
        ));
        assert!(matches!(
            unlock(state.clone(), "123456".into(), None, None),
            Err(AppError::LockedOut { .. })
        ));
        let mut row = read_lockout_from_keystore(&path).unwrap();
        row.locked_until = Some(now_unix() as i64 - 1);
        crate::commands::auth::write_lockout_to_keystore(&path, &row).unwrap();

        let resumed = unlock(state.clone(), "123456".into(), None, None).unwrap();
        assert_eq!(
            resumed.resume_from_generation.as_deref(),
            Some(source.as_str())
        );
        assert_ne!(resumed.generation, source);
        assert!(lock(state.clone(), source).unwrap().is_none());
        assert!(state.db.lock().unwrap().is_some());
        assert!(state.session.lock().unwrap().is_some());
    }

    #[test]
    fn continuity_failed_teardown_never_acknowledges_and_wipes_both_secrets() {
        let app = tauri::test::mock_app();
        app.manage(AppState::default());
        let state = app.state::<AppState>();
        *state.db.lock().unwrap() = Some(db::Db::open_in_memory().unwrap());
        *state.session.lock().unwrap() = Some(User {
            id: 1,
            name: "Owner".into(),
            role: "owner".into(),
            is_active: true,
        });
        *state.backup_passphrase.lock().unwrap() = Some(Zeroizing::new("test".into()));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut recovery = state.recovery_passphrase.lock().unwrap();
            *recovery = Some(Zeroizing::new("test".into()));
            panic!("poison recovery passphrase guard");
        }));

        let source = state.session_generation().to_string();
        assert!(lock(state.clone(), source.clone()).is_err());
        assert!(lock(state.clone(), source).unwrap().is_none());
        assert!(state.db.lock().unwrap().is_none());
        assert!(state.session.lock().unwrap().is_none());
        assert!(state.backup_passphrase.lock().unwrap().is_none());
        assert!(state
            .recovery_passphrase
            .lock()
            .unwrap_err()
            .into_inner()
            .is_none());
    }

    #[test]
    fn continuity_staff_requires_exact_account_and_never_publishes_owner() {
        let Some((app, root)) = continuity_shop() else {
            return;
        };
        let state = app.state::<AppState>();
        let cashier = create_user(
            state.clone(),
            "Cashier".into(),
            "cashier".into(),
            "223456".into(),
        )
        .unwrap();
        create_user(
            state.clone(),
            "Other".into(),
            "cashier".into(),
            "323456".into(),
        )
        .unwrap();
        logout_for_switch(state.clone()).unwrap();
        let logged_in = login_user(state.clone(), "Cashier".into(), "223456".into()).unwrap();
        let dek = Zeroizing::new(*state.db.lock().unwrap().as_ref().unwrap().dek());
        lock(state.clone(), logged_in.generation.clone()).unwrap();
        let locked_generation = state.session_generation();

        // Valid DB PIN and another staff PIN cannot clear the first attempt.
        for attempts in 1..=2 {
            assert!(matches!(
                unlock(state.clone(), "123456".into(), Some("323456".into()), None),
                Err(AppError::WrongPin)
            ));
            assert_eq!(state.session_generation(), locked_generation);
            assert!(state.session.lock().unwrap().is_none());
            assert!(state.db.lock().unwrap().is_none());
            assert_eq!(*state.failed_attempts.lock().unwrap(), attempts);
        }
        let resumed = unlock(state.clone(), "123456".into(), Some("223456".into()), None).unwrap();
        assert_eq!(
            resumed.resume_from_generation.as_deref(),
            Some(logged_in.generation.as_str())
        );
        assert_eq!(resumed.user.unwrap().id, cashier.id);
        assert_eq!(state.session_generation(), locked_generation + 1);
        assert_eq!(*state.failed_attempts.lock().unwrap(), 0);

        lock(state.clone(), resumed.generation).unwrap();
        let db = db::Db::open_existing(&root.path().join("pkb.db"), &dek).unwrap();
        db.with_raw(|c| {
            c.execute(
                "UPDATE users SET role = 'stocker' WHERE id = ?1",
                [cashier.id],
            )
        })
        .unwrap();
        drop(db);
        assert!(matches!(
            unlock(state.clone(), "123456".into(), Some("223456".into()), None),
            Err(AppError::WrongPin)
        ));
        assert!(state.session.lock().unwrap().is_none());
        let owner = unlock(state.clone(), "123456".into(), None, None).unwrap();
        assert_eq!(owner.user.unwrap().role, "owner");
        assert!(owner.resume_from_generation.is_none());
    }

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
        lock_app(state.inner(), state.session_generation()).unwrap();
        let sidecar = super::super::keystore::open_keystore_for_db_write(&db_path).unwrap();
        keywrap::bump_lockout_count(&sidecar, 1).unwrap();
        sidecar.close().unwrap();
        set_deception_flag(&db_path, true).unwrap();
        assert!(read_deception_flag(&db_path).unwrap(), "precondition");

        let result = unlock(state.clone(), "123456".into(), None, None)
            .expect("the real PIN must still open the DB");
        assert_eq!(result.pin_role, PinRole::Real, "must open the real DB");
        assert!(!result.wipe_triggered);
        assert!(
            !read_deception_flag(&db_path).unwrap(),
            "a correct real PIN must clear the deception flag, not leave a one-way door"
        );
        let sidecar = super::super::keystore::open_keystore_for_db_read(&db_path).unwrap();
        assert_eq!(keywrap::read_lockout_count(&sidecar, 1).unwrap(), 0);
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
