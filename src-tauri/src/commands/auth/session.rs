//! Auth slice — session orchestration.
//!
//! Exposes `current_session` (the spec-shaped `{ user, locked }` view),
//! `current_user` (the `AppHandle`-bound slice-A reader), and `verify_owner_pin`
//! (used by privileged operations like backdated returns).

use tauri::{AppHandle, Manager, State};

use crate::error::AppError;

use super::keystore::read_keywrap_from_keystore;
use super::lockout::{
    check_lockout, clear_lockout, read_deception_flag, record_pin_failure, validate_owner_pin,
};
use super::types::{AppState, Session, User};

/// Return the current session (spec-shaped: `{ user, locked }`).
///
/// ACL: `public` per commands.toml — intentionally unauthenticated; it reports
/// whether a session exists and never returns privileged data.
#[tauri::command(rename_all = "snake_case")]
pub fn current_session(state: State<AppState>) -> Result<Session, AppError> {
    super::lockout::build_session(&state)
}

/// Verify an owner PIN without unlocking or mutating session state.
/// Used by privileged operations (e.g., backdated sales returns) that need
/// an extra owner approval step.
pub fn verify_owner_pin(state: &AppState, pin: &str) -> Result<(), AppError> {
    let mut continuity = state.auth_before_replacement()?;
    validate_owner_pin(pin)?;

    let db_path = state
        .db_path
        .lock()
        .map_err(|_| AppError::Internal("lock poisoned".into()))?
        .clone()
        .ok_or(AppError::NoDb)?;

    // Deception mode: once tripped, no PIN can pass an owner check from
    // inside the app because the real owner must recover out-of-band.
    if read_deception_flag(&db_path)? {
        return Err(AppError::WrongPin);
    }

    // Lockout check: mirror the same policy as unlock() — CWE custom #9.
    // Without this, backdated-return flows allow unlimited brute-force.
    check_lockout(&db_path, state)?;

    let row = read_keywrap_from_keystore(&db_path)?;
    match keywrap::unwrap_with_pin(&row, pin) {
        Ok(_) => {
            // Success: reset failed attempts. (DEK from unwrap_with_pin not needed here)
            *state
                .failed_attempts
                .lock()
                .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))? = 0;
            clear_lockout(&db_path, state)?;
            Ok(())
        }
        Err(e) => record_pin_failure(&db_path, state, &mut continuity, e),
    }
}

/// Free function for cross-slice middleware (slice plan §1 contract):
/// `pub fn current_user(ctx: &AppHandle) -> Result<User>`.
///
/// Slice B/C/D call this from axum middleware/extractors to enforce role gates.
pub fn current_user(ctx: &AppHandle) -> Result<User, AppError> {
    let state = ctx.state::<AppState>();
    let session = state
        .session
        .lock()
        .map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?;
    session.clone().ok_or(AppError::NotUnlocked)
}

// Re-export keywrap so verify_owner_pin can use it via this module's import.
use crate::db::keywrap;
