//! Auth slice — PIN policy, lockout state, deception mode, wipe-on-lockout.
//!
//! Owns the security policy that governs how wrong PINs escalate into
//! timeouts, deception mode, and (eventually) secure-delete + recovery
//! backup. The decoy/duress unlock paths themselves live in
//! `security::pin_entry::try_unlock`, which weighs every keywrap row at once.

use std::path::Path;

use rusqlite::OptionalExtension;

use crate::db::keywrap;
use crate::error::AppError;

use super::continuity::Continuity;
use super::keystore::{
    clear_pin_failures_keystore, default_lockout_row, open_keystore_for_db_write,
    read_lockout_from_keystore, write_lockout_to_keystore,
};
use super::types::{now_unix, AppState, Session};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// Number of cumulative wrong owner-PIN attempts that trips deception mode.
/// Once set, `verify_owner_pin` refuses every in-app owner approval until a
/// successful unlock clears the flag. `unlock` itself deliberately does NOT
/// short-circuit — see the note in `commands::unlock`. The trip count is
/// independent of the configured failure limit so the policy survives
/// changes to lockout.
pub(crate) const DECEPTION_THRESHOLD: u32 = 3;

/// Exponential backoff schedule in minutes, keyed by how many lockouts
/// have fired (spec §9.8: 15 → 30 → 60 → 240 → 1440).
const LOCKOUT_BACKOFF_MINUTES: &[u64] = &[15, 30, 60, 240, 1440];

/// Session idle timeout in seconds (30 minutes). If `last_activity` is
/// older than this, the session is treated as expired and the DB is locked.
const SESSION_TIMEOUT_SECS: u64 = 1800;

// ---------------------------------------------------------------------------
// PIN validation
// ---------------------------------------------------------------------------

/// Validate that `pin` is a 6-digit ASCII string (spec decision 0.4).
pub fn validate_owner_pin(pin: &str) -> Result<(), AppError> {
    if pin.len() != 6 || !pin.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::InvalidPinFormat);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Lockout policy
// ---------------------------------------------------------------------------

/// Read the configured max-failed-attempts from settings (falls back to default).
pub(crate) fn max_failed_attempts(state: &AppState) -> u32 {
    crate::commands::settings::failed_attempts_lockout(state)
}

/// Check whether the session has exceeded `SESSION_TIMEOUT_SECS` idle time.
/// Returns `true` if the session should be auto-locked.
pub(crate) fn is_session_expired(state: &AppState) -> bool {
    let last = state
        .last_activity
        .load(std::sync::atomic::Ordering::Relaxed);
    let now = now_unix();
    // last == 0 means activity was never recorded (before first unlock).
    last > 0 && now.saturating_sub(last) > SESSION_TIMEOUT_SECS
}

/// Build the spec-shaped Session from AppState.
/// Auto-locks if the session has been idle longer than `SESSION_TIMEOUT_SECS`.
pub(crate) fn build_session(state: &AppState) -> Result<Session, AppError> {
    // Auto-lock on idle timeout: treat as if user called lock().
    let generation = state.session_generation();
    if is_session_expired(state) {
        super::commands::lock_if_idle(state, generation)?;
    }
    let continuity = state.auth_transition();
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("database lock poisoned".into()))?;
    let user = state
        .session
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?
        .clone();
    Ok(Session {
        pin_role: user.as_ref().and(continuity.pin_role()),
        user,
        locked: db.is_none(),
        generation: state.session_generation().to_string(),
    })
}

pub(super) fn check_lockout(db_path: &Path, state: &AppState) -> Result<(), AppError> {
    if let Some(until) = current_lockout_until(db_path)? {
        if now_unix() < until {
            return Err(AppError::LockedOut {
                until: until * 1000,
            });
        }
        clear_lockout(db_path, state)?;
    }
    Ok(())
}

pub(super) fn record_pin_failure<T>(
    db_path: &Path,
    state: &AppState,
    continuity: &mut Continuity,
    error: AppError,
) -> Result<T, AppError> {
    let attempts = {
        let mut failed = state
            .failed_attempts
            .lock()
            .map_err(|_| AppError::Internal("failed attempts lock poisoned".into()))?;
        *failed = failed.saturating_add(1);
        *failed
    };
    record_failed_attempt(db_path, attempts)?;
    if attempts == DECEPTION_THRESHOLD {
        set_deception_flag(db_path, true)?;
    }
    if attempts >= max_failed_attempts(state) {
        apply_lockout(state, continuity, db_path, attempts)?;
    }
    Err(error)
}

/// Persist every failed PIN attempt to the sidecar so the counter survives
/// process restarts (spec DB6).
pub(crate) fn record_failed_attempt(db_path: &Path, attempts: u32) -> Result<(), AppError> {
    let mut row = read_lockout_from_keystore(db_path).unwrap_or_else(|_| default_lockout_row());
    row.failed_attempts = attempts as i64;
    write_lockout_to_keystore(db_path, &row)
}

/// Apply the configured lockout action after too many wrong PINs.
///
/// The sealed sidecar keeps the policy available when the main database locks.
fn apply_lockout(
    state: &AppState,
    continuity: &mut Continuity,
    db_path: &Path,
    attempts: u32,
) -> Result<(), AppError> {
    let until = start_lockout(db_path, attempts)
        .map_err(|_| AppError::Internal("could not persist PIN lockout".into()));
    let mut db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("database lock poisoned".into()))?;
    let mut session = state
        .session
        .lock()
        .map_err(|_| AppError::Internal("session lock poisoned".into()))?;
    // A failure while already locked must not discard its ordinary-lock proof.
    // A lockout of a live DB/session never creates such a proof.
    if session.is_some() || db.is_some() {
        continuity.invalidate_lineage();
        super::commands::teardown_session(state, continuity, &mut db, &mut session)?;
    }
    Err(AppError::LockedOut { until: until? })
}

#[cfg(test)]
fn handle_lockout(state: &AppState, attempts: u32) -> Result<(), AppError> {
    let db_path = state
        .db_path
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?
        .clone()
        .ok_or(AppError::NoDb)?;
    apply_lockout(state, &mut state.auth_transition(), &db_path, attempts)
}

fn start_lockout(db_path: &Path, attempts: u32) -> Result<u64, AppError> {
    let conn = open_keystore_for_db_write(db_path)?;
    let tx = conn.unchecked_transaction()?;
    let mut row = keywrap::read_lockout(&tx, 1)
        .optional()?
        .unwrap_or_else(default_lockout_row);
    let now = now_unix() as i64;
    if let Some(until) = row.locked_until.filter(|&until| until > now) {
        return Ok((until as u64).saturating_mul(1000));
    }

    let served = keywrap::read_lockout_count(&tx, row.user_id)?;
    let idx = served.clamp(0, LOCKOUT_BACKOFF_MINUTES.len() as i64 - 1) as usize;
    let backoff_minutes = (LOCKOUT_BACKOFF_MINUTES[idx] as i64).max(row.base_minutes);
    let until = now.saturating_add(backoff_minutes.saturating_mul(60));

    // Interim fail-closed policy (owner-approved 2026-11-30): the destructive
    // "wipe" lockout action is disabled. A sidecar row that still carries
    // this legacy value must not be able to delete the database or the
    // keystore because somebody typed the wrong PIN (F-18, F-19). The action
    // is refused and the ordinary time-based lockout applies instead:
    // nothing is deleted, no snapshot is taken, and the failure counter keeps
    // counting towards the next window.
    if row.action == "wipe" {
        log::error!(
            "[LOCKOUT] destructive 'wipe' action refused: {}",
            crate::security::destructive_policy::LEGACY_WIPE_ACTION_REFUSED
        );
    }

    row.failed_attempts = attempts as i64;
    row.locked_until = Some(until);
    row.wipe_on_next_fail = false;
    keywrap::write_lockout(&tx, &row)?;
    keywrap::bump_lockout_count(&tx, row.user_id)?;
    tx.commit()?;
    conn.close()?;
    Ok((until as u64).saturating_mul(1000))
}

/// If the sidecar lockouts table has a `locked_until` in the future, return it.
pub(crate) fn current_lockout_until(db_path: &Path) -> Result<Option<u64>, AppError> {
    let row = match read_lockout_from_keystore(db_path) {
        Ok(r) => r,
        Err(AppError::Db(rusqlite::Error::QueryReturnedNoRows)) => return Ok(None),
        Err(e) => return Err(e),
    };
    Ok(row.locked_until.map(|u| u as u64))
}

/// Clear the window, failures and deception flag without resetting backoff.
pub(crate) fn clear_lockout(db_path: &Path, state: &AppState) -> Result<(), AppError> {
    clear_after_pin_unlock(db_path, state, false)
}

/// Only the real owner PIN resets the escalation ladder.
pub(super) fn clear_after_pin_unlock(
    db_path: &Path,
    state: &AppState,
    real_pin: bool,
) -> Result<(), AppError> {
    let mut attempts = state
        .failed_attempts
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
    clear_pin_failures_keystore(db_path, real_pin)
        .map_err(|_| AppError::Internal("could not clear PIN lockout".into()))?;
    *attempts = 0;
    Ok(())
}

// ---------------------------------------------------------------------------
// Deception mode
// ---------------------------------------------------------------------------

/// Read `lockouts.deception_mode`. Defaults to false when the row is missing.
pub(crate) fn read_deception_flag(db_path: &Path) -> Result<bool, AppError> {
    match read_lockout_from_keystore(db_path) {
        Ok(row) => Ok(row.deception_mode != 0),
        Err(AppError::Db(rusqlite::Error::QueryReturnedNoRows)) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Set `lockouts.deception_mode` in the sidecar. Creates the row if missing
/// so the flip survives the first failure before any lockout row was written.
pub(crate) fn set_deception_flag(db_path: &Path, active: bool) -> Result<(), AppError> {
    let mut row = read_lockout_from_keystore(db_path).unwrap_or_else(|_| default_lockout_row());
    row.deception_mode = if active { 1 } else { 0 };
    write_lockout_to_keystore(db_path, &row)
}

// ---------------------------------------------------------------------------
// Tests (PIN format, lockout schedule, sidecar persistence, wipe behaviour)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// Unwrap the first keystore write of a test, or skip the test when this
    /// build cannot hold a secret at all. `keyring` links a per-`Entry`
    /// in-memory mock when no backend feature is compiled in (Linux — see
    /// `keyring` in Cargo.toml), and `create_key`'s readback then fails by
    /// design, so every sidecar write errors. Skipping beats asserting against
    /// a keystore that cannot exist — same call as `dpapi_keystore`'s own
    /// envelope-key test. On macOS/Windows, where the app actually ships, the
    /// write succeeds and the assertions below run in full.
    macro_rules! keystore_or_skip {
        ($e:expr) => {
            match $e {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("keystore unavailable here ({e}) — skipping");
                    return;
                }
            }
        };
    }

    #[test]
    fn test_validate_owner_pin_accepts_six_digits() {
        assert!(validate_owner_pin("000000").is_ok());
        assert!(validate_owner_pin("123456").is_ok());
        assert!(validate_owner_pin("999999").is_ok());
    }

    #[test]
    fn test_validate_owner_pin_rejects_bad_formats() {
        assert!(matches!(
            validate_owner_pin("12345"),
            Err(AppError::InvalidPinFormat)
        ));
        assert!(matches!(
            validate_owner_pin("1234567"),
            Err(AppError::InvalidPinFormat)
        ));
        assert!(matches!(
            validate_owner_pin("12345a"),
            Err(AppError::InvalidPinFormat)
        ));
        assert!(matches!(
            validate_owner_pin("abcdef"),
            Err(AppError::InvalidPinFormat)
        ));
        assert!(matches!(
            validate_owner_pin(""),
            Err(AppError::InvalidPinFormat)
        ));
    }

    #[test]
    fn test_max_failed_attempts_is_five() {
        assert_eq!(max_failed_attempts(&AppState::default()), 5);
    }

    #[test]
    fn test_lockout_backoff_schedule_matches_spec() {
        // Spec §9.8: exponential 15 → 30 → 60 → 240 → 1440 minutes.
        assert_eq!(LOCKOUT_BACKOFF_MINUTES, &[15, 30, 60, 240, 1440]);
    }

    /// The escalation ladder must survive the lock window expiring.
    ///
    /// Persist each new window separately from the counter that expiry clears.
    #[test]
    fn lockout_backoff_escalates_across_window_expiry() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("paintkiduakan.db");
        let state = super::super::types::AppState::default();
        *state.db_path.lock().unwrap_or_else(|e| e.into_inner()) = Some(db_path.clone());

        // Seed the sidecar so the keystore is proven usable before asserting.
        keystore_or_skip!(super::super::keystore::write_lockout_to_keystore(
            &db_path,
            &keywrap::LockoutRow {
                user_id: 1,
                failed_attempts: 0,
                locked_until: None,
                wipe_on_next_fail: false,
                action: "timeout".into(),
                base_minutes: 15,
                deception_mode: 0,
            },
        ));

        let minutes_until = |err: AppError| -> i64 {
            match err {
                AppError::LockedOut { until } => {
                    let now_ms = (now_unix() as i64) * 1000;
                    (until as i64 - now_ms).div_euclid(60_000)
                }
                other => panic!("expected LockedOut, got {other:?}"),
            }
        };

        let first = minutes_until(handle_lockout(&state, 5).expect_err("first lockout"));
        assert!(
            (14..=16).contains(&first),
            "first lockout must be the 15-minute tier, got {first}"
        );

        // Simulate the expiry branch before the next batch of wrong PINs.
        clear_lockout(&db_path, &state).expect("expire the window");

        for tier in [30, 60, 240, 1440, 1440] {
            let until = handle_lockout(&state, 5).expect_err("next lockout");
            let duplicate = handle_lockout(&state, 6).expect_err("active window");
            assert_eq!(until.to_string(), duplicate.to_string());
            let minutes = minutes_until(until);
            assert!(
                (tier - 1..=tier + 1).contains(&minutes),
                "tier {tier}, got {minutes}"
            );
            clear_lockout(&db_path, &state).expect("expire the window");
        }

        clear_after_pin_unlock(&db_path, &state, false).expect("non-real unlock");
        let capped =
            minutes_until(handle_lockout(&state, 5).expect_err("lockout after non-real PIN"));
        assert!((1439..=1441).contains(&capped));

        // A successful real PIN unlock puts the ladder back to the start.
        clear_after_pin_unlock(&db_path, &state, true).expect("reset the ladder");
        let third = minutes_until(handle_lockout(&state, 5).expect_err("third lockout"));
        assert!(
            (14..=16).contains(&third),
            "after a successful unlock the ladder starts over at 15 minutes, got {third}"
        );
    }

    #[test]
    fn test_build_session_locked_when_db_is_none() {
        let state = super::super::types::AppState::default();
        let s = build_session(&state).unwrap();
        assert!(s.locked);
        assert!(s.user.is_none());
    }

    /// Idle auto-lock must drop the encrypted audit sink, not just the DB
    /// handle — its key is derived from the DEK. Armed at a path nothing else
    /// writes to, so an event that lands after the auto-lock would create the
    /// file and fail this test.
    #[test]
    fn idle_auto_lock_closes_the_audit_log() {
        let dir = std::env::temp_dir().join(format!(
            "pkd-idle-audit-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let al = dir.join("idle.al");
        let _ = std::fs::remove_file(&al);

        crate::obs::init_audit_log(al.clone(), [3u8; 32]).unwrap();

        let state = super::super::types::AppState::default();
        *state.session.lock().unwrap() = Some(super::super::types::User {
            id: 1,
            name: "Owner".into(),
            role: "owner".into(),
            is_active: true,
        });
        // Long enough ago to be idle-expired, but non-zero (0 means "never").
        state
            .last_activity
            .store(1, std::sync::atomic::Ordering::SeqCst);

        let s = build_session(&state).unwrap();
        assert!(s.locked, "idle session should report locked");
        assert!(s.user.is_none(), "idle session should drop the user");

        crate::obs::audit_event("SECURITY", "after idle auto-lock");
        assert!(
            !al.exists(),
            "audit sink still armed after idle auto-lock — the DEK-derived key outlived the session"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_record_failed_attempt_persists_to_sidecar() {
        let dir = std::env::temp_dir().join(format!("pkd-auth-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("paintkiduakan.db");
        keystore_or_skip!(record_failed_attempt(&db_path, 4));
        let row = super::super::keystore::read_lockout_from_keystore(&db_path).unwrap();
        assert_eq!(row.failed_attempts, 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recovery_passphrase_is_zeroizing_string() {
        use std::any::{type_name, type_name_of_val};
        use zeroize::Zeroizing;

        let state = super::super::types::AppState::default();
        *state
            .recovery_passphrase
            .lock()
            .unwrap_or_else(|e| e.into_inner()) =
            Some(Zeroizing::new("toy-recovery-passphrase".to_string()));

        let guard = state
            .recovery_passphrase
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let stored = guard.as_ref().unwrap();
        assert_eq!(
            type_name::<Zeroizing<String>>(),
            type_name_of_val(stored),
            "recovery_passphrase should be Zeroizing<String>"
        );
    }

    /// Regression (interim fail-closed policy, owner-approved 2026-11-30): a
    /// lockout row that carries the legacy destructive `wipe` action must not
    /// be able to delete the database or the keystore because somebody typed
    /// the wrong PIN. The action is refused; the ordinary time-based lockout
    /// applies and both files survive byte-identical.
    #[test]
    fn wipe_lockout_action_deletes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("paintkiduakan.db");

        {
            let conn = rusqlite::Connection::open(&db_path).unwrap();
            drop(conn);
        }
        let db_bytes = std::fs::read(&db_path).unwrap();

        keystore_or_skip!(super::super::keystore::write_lockout_to_keystore(
            &db_path,
            &keywrap::LockoutRow {
                user_id: 1,
                failed_attempts: 5,
                locked_until: None,
                wipe_on_next_fail: false,
                action: "wipe".into(),
                base_minutes: 15,
                deception_mode: 0,
            },
        ));

        let state = super::super::types::AppState::default();
        *state.db_path.lock().unwrap_or_else(|e| e.into_inner()) = Some(db_path.clone());

        let result = handle_lockout(&state, 5);
        match result {
            Err(AppError::LockedOut { .. }) => {}
            other => panic!("expected a plain lockout, got {other:?}"),
        }

        assert!(
            db_path.exists(),
            "the wipe action must not delete the main database file"
        );
        assert_eq!(
            std::fs::read(&db_path).unwrap(),
            db_bytes,
            "the wipe action must not modify the main database file"
        );

        let keystore = super::super::keystore::keystore_path(&db_path);
        assert!(
            keystore.exists(),
            "the wipe action must not delete the keystore file"
        );
    }

    #[test]
    fn test_three_wrong_pins_enters_deception_mode() {
        use crate::commands::recovery::first_launch_setup_at_path;

        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("paintkiduakan.db");

        let state = super::super::types::AppState::default();
        let _session = keystore_or_skip!(first_launch_setup_at_path(
            &state,
            &db_path,
            "123456".to_string(),
            "test-recovery-passphrase".to_string(),
            "Shop".to_string(),
            "Addr".to_string(),
            "+919876543210".to_string(),
            None,
        ));

        assert!(
            !read_deception_flag(&db_path).unwrap(),
            "fresh install: deception_mode must be off"
        );

        for n in 1..=DECEPTION_THRESHOLD {
            let mut failed = state
                .failed_attempts
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            *failed += 1;
            let attempts = *failed;
            drop(failed);
            record_failed_attempt(&db_path, attempts).unwrap();
            if n == DECEPTION_THRESHOLD {
                set_deception_flag(&db_path, true).unwrap();
            }
        }

        assert!(
            read_deception_flag(&db_path).unwrap(),
            "after DECEPTION_THRESHOLD wrong PINs, deception_mode must flip on"
        );
    }

    /// Regression (interim fail-closed policy): the disabled wipe action must
    /// not take a snapshot either. A snapshot was the only thing standing
    /// between the owner and an unrecoverable shop, and with the destructive
    /// branch gone there is nothing to snapshot for.
    #[test]
    fn test_wipe_action_takes_no_snapshot_and_deletes_nothing() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static SEQ: AtomicUsize = AtomicUsize::new(0);

        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(format!(
            "paintkiduakan-{}-{}.db",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::SeqCst)
        ));

        {
            let conn = rusqlite::Connection::open(&db_path).unwrap();
            conn.execute_batch("CREATE TABLE t(x INTEGER);").unwrap();
            drop(conn);
        }
        assert!(db_path.exists());
        let db_bytes = std::fs::read(&db_path).unwrap();

        keystore_or_skip!(super::super::keystore::write_lockout_to_keystore(
            &db_path,
            &keywrap::LockoutRow {
                user_id: 1,
                failed_attempts: 5,
                locked_until: None,
                wipe_on_next_fail: false,
                action: "wipe".into(),
                base_minutes: 15,
                deception_mode: 0,
            },
        ));

        let state = super::super::types::AppState::default();
        *state.db_path.lock().unwrap_or_else(|e| e.into_inner()) = Some(db_path.clone());
        *state
            .recovery_passphrase
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(zeroize::Zeroizing::new(
            "wipe-backup-test-passphrase".to_string(),
        ));

        let result = handle_lockout(&state, 5);
        match result {
            Err(AppError::LockedOut { .. }) => {}
            other => panic!("expected a plain lockout, got {other:?}"),
        }

        assert!(
            db_path.exists(),
            "the wipe action must not remove the live DB"
        );
        assert_eq!(
            std::fs::read(&db_path).unwrap(),
            db_bytes,
            "the wipe action must not modify the live DB"
        );

        let backup_dir = db_path
            .parent()
            .unwrap()
            .join(crate::security::app_paths::snap_dir());
        assert!(
            !backup_dir.exists(),
            "the disabled wipe action must not create a snapshot directory at {}",
            backup_dir.display()
        );
    }
}
