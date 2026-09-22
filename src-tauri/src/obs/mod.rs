//! Observability module — structured runtime logging across the Rust/TypeScript boundary.
//!
//! Provides:
//! - Correlation ID generation and propagation via thread-local storage.
//! - The encrypted, hash-chained audit sink that `audit_event` writes security
//!   events to. It is armed at unlock (see `commands::auth::unlock`) and
//!   closed again at lock, because its key is derived from the DEK.
//! - A frontend log sink that tags messages with their correlation ID.

use std::cell::RefCell;

use parking_lot::Mutex;

use crate::error::AppError;

// ─── Correlation IDs ──────────────────────────────────────────────────────

thread_local! {
    /// The correlation ID for the current command invocation on this thread.
    static CORRELATION_ID: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Generate a new 32-char hex correlation ID (16 random bytes).
pub fn new_correlation_id() -> String {
    let mut bytes = [0u8; 16];
    // Use the rand crate (already a dependency) for thread-local RNG.
    rand::Rng::fill(&mut rand::thread_rng(), &mut bytes);
    hex::encode(bytes)
}

/// Set the correlation ID for the current thread (used by frontend propagation).
pub fn set_correlation_id(id: Option<String>) {
    CORRELATION_ID.with(|cell| {
        *cell.borrow_mut() = id;
    });
}

/// Get the current correlation ID, or generate one on the fly.
pub fn correlation_id() -> String {
    CORRELATION_ID.with(|cell| cell.borrow().clone().unwrap_or_else(new_correlation_id))
}

/// Clear the correlation ID after a command finishes.
pub fn clear_correlation_id() {
    CORRELATION_ID.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

// ─── SecureLog audit integration ──────────────────────────────────────────

/// Global SecureLog instance for security audit events. Armed by
/// `init_audit_log` at unlock, cleared by `close_audit_log` at lock.
static AUDIT_LOG: Mutex<Option<super::security::secure_log::SecureLog>> =
    Mutex::new(None);

/// Point the audit sink at `path`, keyed with `key`. Called from the unlock
/// path once the DEK is available.
///
/// Replacing rather than refusing is deliberate: the sink follows whichever
/// database is currently open, so a lock/unlock cycle — or an unlock into the
/// decoy — re-points it instead of leaving events going to the previous one.
/// Any buffered entries of the outgoing log are flushed first.
///
/// `SecureLog::new` extends an existing chain when the file is already there,
/// so repeat calls against the same path do not break hash-chain continuity.
pub fn init_audit_log(path: std::path::PathBuf, key: [u8; 32]) -> Result<(), AppError> {
    // Built before taking the lock so a failure leaves the existing sink alone.
    let log = super::security::secure_log::SecureLog::new(path, key)?;
    let mut guard = AUDIT_LOG.lock();
    if let Some(previous) = guard.as_mut() {
        if let Err(e) = previous.flush() {
            log::error!("[OBS] flushing the outgoing audit log failed: {e}");
        }
    }
    *guard = Some(log);
    Ok(())
}

/// Flush and drop the audit sink. Called at lock: its key is derived from the
/// DEK, so it must not outlive the unlocked session in memory.
pub fn close_audit_log() {
    let mut guard = AUDIT_LOG.lock();
    if let Some(mut log) = guard.take() {
        if let Err(e) = log.flush() {
            log::error!("[OBS] audit flush on close failed: {e}");
        }
    }
}

/// Record a security audit event.
///
/// The event is written to the encrypted, hash-chained SecureLog.
/// The correlation ID is included in the message for cross-boundary tracing.
///
/// # Coverage
///
/// The encrypted sink exists only while the database is unlocked, because its
/// key comes from the DEK. Events raised before unlock reach the plain session
/// log only. Current callers — a clock-rollback warning and a day-close
/// re-open — all run inside an unlocked session and do persist.
///
/// Not yet routed here, and worth adding when each is next touched: PIN
/// changes, recovery-passphrase operations, user creation/deletion, decoy
/// provisioning, and lockout triggers.
pub fn audit_event(level: &str, event: &str) {
    let cid = correlation_id();
    let msg = format!("[{level}] cid={cid} {event}");

    // Log to the standard logger too (goes to session.log).
    match level {
        "SECURITY" | "AUDIT" => log::warn!("{}", msg),
        "ERROR" => log::error!("{}", msg),
        _ => log::info!("{}", msg),
    }

    // Write to the encrypted audit log if the session is unlocked. Flushed per
    // event rather than per `FLUSH_INTERVAL`: these are rare, and a crash must
    // not swallow the tail of a tamper-evident record.
    let mut guard = AUDIT_LOG.lock();
    if let Some(ref mut log) = *guard {
        if let Err(e) = log.append(level, &msg) {
            log::error!("[OBS] audit_event append failed: {e}");
        } else if let Err(e) = log.flush() {
            log::error!("[OBS] audit_event flush failed: {e}");
        }
    }
}

/// Flush the audit log to disk (call before exit or on a timer).
pub fn flush_audit_log() {
    let mut guard = AUDIT_LOG.lock();
    if let Some(ref mut log) = *guard {
        if let Err(e) = log.flush() {
            log::error!("[OBS] audit flush failed: {e}");
        }
    }
}

/// Verify the audit log chain integrity (for health checks).
pub fn verify_audit_chain() -> Result<bool, AppError> {
    let guard = AUDIT_LOG.lock();
    match guard.as_ref() {
        Some(log) => log.verify_chain(),
        None => Ok(true), // No log = trivially valid.
    }
}

// ─── Frontend log forwarding ──────────────────────────────────────────────

/// Process a frontend log message, attaching the correlation ID if present.
///
/// This replaces the raw `log_frontend` call to add correlation context.
pub fn frontend_log(level: &str, message: &str, cid: Option<&str>) -> Result<(), String> {
    if message.is_empty() {
        return Err("empty message rejected".into());
    }
    if !crate::ALLOWED_LOG_LEVELS.contains(&level) {
        return Err(format!("invalid log level: {level}"));
    }
    let sanitized: String = message
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .take(crate::MAX_LOG_MSG_LEN)
        .collect();
    if sanitized.is_empty() {
        return Err("message contained only control characters".into());
    }

    let with_cid = match cid {
        Some(id) => format!("[cid:{id}] {sanitized}"),
        None => sanitized,
    };

    match level {
        "error" => log::error!("{}", with_cid),
        "warn" => log::warn!("{}", with_cid),
        "info" => log::info!("{}", with_cid),
        "debug" => log::debug!("{}", with_cid),
        "trace" => log::trace!("{}", with_cid),
        _ => unreachable!(),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn correlation_id_is_32_hex_chars() {
        let cid = new_correlation_id();
        assert_eq!(cid.len(), 32, "correlation ID should be 32 hex chars");
        assert!(
            cid.chars().all(|c| c.is_ascii_hexdigit()),
            "correlation ID should be hex"
        );
    }

    #[test]
    fn set_and_get_correlation_id() {
        set_correlation_id(Some("test-cid-123".into()));
        assert_eq!(correlation_id(), "test-cid-123");
        clear_correlation_id();
        // After clear, correlation_id() generates a new one.
        let new_cid = correlation_id();
        assert_ne!(new_cid, "test-cid-123");
    }
}
