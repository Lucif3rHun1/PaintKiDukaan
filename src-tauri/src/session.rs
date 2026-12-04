//! Role/User types + log rotation/scrubbing.
//!
//! Slice A owns the canonical session store (`AppState.session`). `current_user`
//! reads from there — no process-local dual store. `Role`/`User` here are
//! convenience DTOs for role gating in slice B/C internal functions; the
//! canonical `commands::auth::User` is what `AppState.session` holds.

use crate::commands::auth::AppState;
use crate::error::{AppError, AppResult};
use crate::obs;
use crate::security::ipc_auth;
pub use crate::security::roles::Role;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const MAX_LOG_SIZE_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub role: Role,
}

impl User {
    pub fn is_owner(&self) -> bool {
        self.role == Role::Owner
    }
    pub fn is_cashier(&self) -> bool {
        self.role == Role::Cashier
    }
    pub fn is_stocker(&self) -> bool {
        self.role == Role::Stocker
    }
}

/// Read the current user from canonical `AppState.session`.
/// Returns the slice-A `commands::auth::User` field shape converted into the
/// slice-B/C `User` DTO (Role enum instead of String).
pub fn current_user(state: &AppState) -> AppResult<User> {
    let guard = state
        .session
        .lock()
        .map_err(|e| AppError::Internal(format!("session lock poisoned: {e}")))?;
    let u = guard
        .as_ref()
        .ok_or_else(|| AppError::Unauthorized("no user signed in".into()))?;
    Ok(User {
        id: u.id,
        name: u.name.clone(),
        role: Role::from_db_fallible(&u.role),
    })
}

pub fn require_role(user: &User, allowed: &[Role]) -> AppResult<()> {
    if allowed.contains(&user.role) {
        Ok(())
    } else {
        Err(AppError::Forbidden(format!(
            "role {:?} not allowed (need one of {:?})",
            user.role, allowed
        )))
    }
}

/// Combines ACL authorization + session check. Returns authenticated User.
pub fn require_auth(cmd_name: &str, state: &AppState) -> AppResult<User> {
    ipc_auth::authorize_err(cmd_name, state)?;
    current_user(state)
}

fn log_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_default()
        .join(obs!("in.paintkiduakan.master"))
}

fn log_path() -> PathBuf {
    log_dir().join(crate::security::app_paths::log_name())
}

/// Rotate the encrypted log when it exceeds 10 MB. Keeps up to 3 generations
/// (`session.log.1` through `session.log.3`), dropping the oldest.
pub fn rotate_log() -> std::io::Result<()> {
    let path = log_path();
    let meta = match std::fs::metadata(&path) {
        Ok(m) => m,
        Err(_) => return Ok(()),
    };
    if meta.len() < MAX_LOG_SIZE_BYTES {
        return Ok(());
    }
    let mut log = crate::security::enc_log::open(&log_dir())
        .map_err(|e| std::io::Error::other(format!("encrypted log open: {e:?}")))?;
    log.rotate()
        .map_err(|e| std::io::Error::other(format!("encrypted log rotate: {e:?}")))
}

/// Scrub the current log file contents.
///
/// The log is encrypted at rest, so its contents are ciphertext on disk and
/// a lock no longer has to destroy them. Scrubbing is therefore a no-op
/// here: the owner's log history has to survive a lock, and the plaintext
/// never reached the disk in the first place. The wipe-everything path is
/// `anti_forensic`/`SecureLog::scrub`, not a lock.
pub fn scrub_now() -> std::io::Result<()> {
    Ok(())
}

/// Combined lock-event handler: scrub + rotate.
///
/// NOT WIRED: zero call sites. The only external entry into this module is
/// `security::anti_forensic`, which calls [`rotate_log`] alone. Until this is
/// called from the lock path, do not assume lock-time scrubbing happens.
pub fn on_lock_scrub_and_rotate() {
    if let Err(e) = scrub_now() {
        log::warn!("scrub_now failed: {e}");
    }
    if let Err(e) = rotate_log() {
        log::warn!("rotate_log failed: {e}");
    }
}

/// A single parsed log line returned to the frontend.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub timestamp: String,
    pub level: String,
    pub message: String,
}

/// Read the current session log and return the last `limit` lines (default 500).
///
/// The log is encrypted at rest; it is decrypted here for the owner only.
#[tauri::command(rename_all = "snake_case")]
pub fn cmd_read_session_logs(
    state: tauri::State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<LogEntry>, String> {
    let _user = require_auth("cmd_read_session_logs", state.inner()).map_err(|e| e.to_string())?;
    let max = limit.unwrap_or(500);
    let lines = crate::security::enc_log::read_entries(&log_dir(), Some(max))
        .map_err(|e| format!("cannot read log: {e:?}"))?;
    Ok(lines.iter().map(|l| parse_log_line(l)).collect())
}

/// Parse a log line. Handles two formats:
/// - Old: `2025-01-15T10:30:45.123Z [INFO] some message`
/// - New: `[2026-07-06][19:40:57][tauri_runtime_wry][DEBUG] web content process terminated`
///
/// The level is the first bracket naming a level; later tags in the message
/// (`[IPC:ERR]`, `[DB]`, `[cid:…]`) are message text. No level bracket → INFO.
fn parse_log_line(line: &str) -> LogEntry {
    const LEVELS: [&str; 5] = ["ERROR", "WARN", "INFO", "DEBUG", "TRACE"];
    let trimmed = line.trim();

    let mut pos = 0;
    while let Some(bs) = trimmed[pos..].find('[').map(|i| pos + i) {
        let Some(be) = trimmed[bs + 1..].find(']').map(|i| bs + 1 + i) else {
            break;
        };
        let tag = trimmed[bs + 1..be].trim();
        if LEVELS.iter().any(|l| l.eq_ignore_ascii_case(tag)) {
            return LogEntry {
                timestamp: extract_timestamp(&trimmed[..bs]),
                level: tag.to_ascii_uppercase(),
                message: trimmed[be + 1..].trim().to_string(),
            };
        }
        pos = be + 1;
    }

    LogEntry {
        timestamp: String::new(),
        level: "INFO".into(),
        message: trimmed.to_string(),
    }
}

/// Reconstruct a display timestamp from the text before the level bracket.
/// Old format: the prefix IS the timestamp (e.g. "2025-01-15T10:30:45Z").
/// New format: `[DATE][TIME][LOGGER]` — join the first two bracket contents.
fn extract_timestamp(prefix: &str) -> String {
    let p = prefix.trim();
    if p.is_empty() {
        return String::new();
    }
    // Old format: plain text before bracket
    if !p.starts_with('[') {
        return p.to_string();
    }
    // New format: collect bracket contents
    let mut parts: Vec<String> = Vec::new();
    let mut pos = 0;
    while pos < p.len() {
        if let Some(bs) = p[pos..].find('[') {
            let abs_bs = pos + bs;
            if let Some(be) = p[abs_bs + 1..].find(']') {
                parts.push(p[abs_bs + 1..abs_bs + 1 + be].trim().to_string());
                pos = abs_bs + 1 + be + 1;
            } else {
                break;
            }
        } else {
            break;
        }
    }
    // First two bracket contents are date and time
    if parts.len() >= 2 {
        format!("{} {}", parts[0], parts[1])
    } else if !parts.is_empty() {
        parts[0].clone()
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_role_passes_for_matching() {
        let u = User {
            id: 1,
            name: "x".into(),
            role: Role::Cashier,
        };
        assert!(require_role(&u, &[Role::Owner, Role::Cashier]).is_ok());
    }

    #[test]
    fn require_role_rejects_other() {
        let u = User {
            id: 1,
            name: "x".into(),
            role: Role::Stocker,
        };
        assert!(require_role(&u, &[Role::Owner]).is_err());
    }

    #[test]
    fn rotate_log_noop_when_small() {
        let result = rotate_log();
        assert!(result.is_ok());
    }

    #[test]
    fn scrub_now_noop_when_missing() {
        let result = scrub_now();
        assert!(result.is_ok());
    }

    #[test]
    fn parse_log_line_takes_the_leading_level_bracket() {
        let ipc = parse_log_line(
            r#"[2026-09-24][18:31:58][paintkiduakan_lib][ERROR] [cid:mufvcddn-8sx5uf-00db] [IPC:ERR] cmd=cmd_stock_health_summary cid=x {"code":"db"}"#,
        );
        assert_eq!(ipc.level, "ERROR");
        assert_eq!(ipc.timestamp, "2026-09-24 18:31:58");
        assert!(ipc.message.starts_with("[cid:mufvcddn-8sx5uf-00db] [IPC:ERR] cmd=cmd_stock_health_summary"));

        let db = parse_log_line(
            "[2026-09-24][18:31:58][paintkiduakan_lib::db][WARN] [DB] ROLLBACK cid=0b97 tables=47",
        );
        assert_eq!(db.level, "WARN");
        assert_eq!(db.message, "[DB] ROLLBACK cid=0b97 tables=47");

        let old = parse_log_line("2025-01-15T10:30:45Z [info] started");
        assert_eq!((old.timestamp.as_str(), old.level.as_str(), old.message.as_str()), ("2025-01-15T10:30:45Z", "INFO", "started"));

        assert_eq!(parse_log_line("no level [here]").level, "INFO");
    }
}
