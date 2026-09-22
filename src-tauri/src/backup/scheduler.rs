//! Scheduled local backups with retention.
//!
//! Local-only by design: the shop owner explicitly chose same-disk scheduled
//! backups over USB/cloud. There is no network code here and none is planned.
//!
//! # The passphrase constraint
//!
//! [`crate::commands::backup::do_backup`] falls back to the SQLCipher DEK when
//! `AppState.recovery_passphrase` is `None` (the in-memory-only field is `None`
//! after every app restart). That fallback keeps *manual* and *day-close*
//! backups working, but the resulting envelope can only be opened with the DEK
//! hex, which exists on this machine alone — so it is worthless in the disaster
//! backups exist for. An unattended backup nobody can restore off-machine is
//! worse than no backup, so the scheduler refuses to run without a real
//! passphrase in memory, warns once when it does, and lets the backup show as
//! overdue in the UI instead.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Default gap between automatic backups, in hours.
pub const DEFAULT_INTERVAL_HOURS: i64 = 6;

/// Default number of `.pkb1` envelopes kept in the backup directory.
pub const DEFAULT_RETENTION_COUNT: i64 = 7;

/// How often the background task wakes up to re-evaluate. Short relative to
/// the interval so a mid-session settings change takes effect quickly.
const TICK: Duration = Duration::from_secs(15 * 60);

/// Set once the "backups are paused" warning has been logged, so the
/// 15-minute tick does not repeat the same line every quarter hour. Cleared
/// again as soon as a backup runs, so a later pause is reported afresh.
static WARNED_NO_PASSPHRASE: AtomicBool = AtomicBool::new(false);

/// Why a scheduler tick did or did not take a backup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// No recovery passphrase in memory — cannot produce a restorable envelope.
    SkipNoPassphrase,
    /// Last backup is still within the configured interval.
    SkipNotDue,
    /// Take a backup now.
    Run,
}

/// Pure scheduling rule. `last_backup_unix_ms` is `None` when no backup has
/// ever completed, which always counts as due.
pub fn decide(
    passphrase_available: bool,
    last_backup_unix_ms: Option<i64>,
    now_unix_ms: i64,
    interval_hours: i64,
) -> Decision {
    if !passphrase_available {
        return Decision::SkipNoPassphrase;
    }
    if !is_due(last_backup_unix_ms, now_unix_ms, interval_hours) {
        return Decision::SkipNotDue;
    }
    Decision::Run
}

/// Whether a backup is overdue. Never-backed-up is always due.
pub fn is_due(last_backup_unix_ms: Option<i64>, now_unix_ms: i64, interval_hours: i64) -> bool {
    match last_backup_unix_ms {
        None => true,
        Some(ts) => now_unix_ms - ts >= interval_hours.max(1) * 3_600_000,
    }
}

/// File name this app gives its own envelopes: `paintkiduakan-YYYYMMDD-HHMMSS.pkb1`.
///
/// Retention deletes user data, so the match is exact-shape rather than a
/// loose `*.pkb1` glob: anything the user dropped into the backup folder by
/// hand (including envelopes restored from another machine) is left alone.
fn is_app_backup_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("paintkiduakan-") else {
        return false;
    };
    let Some(stamp) = rest.strip_suffix(".pkb1") else {
        return false;
    };
    stamp.len() == 15
        && stamp
            .bytes()
            .enumerate()
            .all(|(i, b)| if i == 8 { b == b'-' } else { b.is_ascii_digit() })
}

/// Delete all but the `keep` most recent app-generated backups in `dir`.
///
/// Only regular files whose name matches [`is_app_backup_name`] are considered
/// or removed. The timestamp is fixed-width and zero-padded, so lexicographic
/// order is chronological order. Returns the paths that were deleted.
pub fn prune(dir: &Path, keep: usize) -> std::io::Result<Vec<PathBuf>> {
    let mut names: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_app_backup_name(&name) {
            names.push(name);
        }
    }
    names.sort_unstable();

    let drop_count = names.len().saturating_sub(keep);
    let mut deleted = Vec::with_capacity(drop_count);
    for name in names.into_iter().take(drop_count) {
        let path = dir.join(&name);
        match std::fs::remove_file(&path) {
            Ok(()) => {
                log::info!("[backup] retention deleted {}", path.display());
                deleted.push(path);
            }
            Err(e) => log::warn!("[backup] retention could not delete {}: {e}", path.display()),
        }
    }
    Ok(deleted)
}

/// Spawn the background scheduler. Returns immediately; the first evaluation
/// happens one [`TICK`] later so app startup is never delayed.
pub fn start<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(TICK).await;
            tick(&app);
        }
    });
}

/// One evaluation. Cheap and a no-op unless a backup is actually due.
fn tick<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    use tauri::Manager;

    let state = app.state::<crate::commands::auth::AppState>();
    let state = state.inner();

    let passphrase_available = state
        .recovery_passphrase
        .lock()
        .map(|g| g.is_some())
        .unwrap_or(false);

    let cfg = crate::commands::backup::read_backup_settings(state);
    let now = chrono::Utc::now().timestamp_millis();

    match decide(
        passphrase_available,
        cfg.last_backup_unix_ms,
        now,
        cfg.interval_hours,
    ) {
        Decision::SkipNoPassphrase => {
            // Silence here is how a shop ends up six months later with one
            // envelope from the day it was set up: the passphrase is
            // in-memory only, so every restart pauses automatic backups.
            if !WARNED_NO_PASSPHRASE.swap(true, Ordering::Relaxed) {
                log::warn!(
                    "[backup] automatic backups paused: no recovery passphrase in memory. \
                     Re-enter it in Settings to resume."
                );
            }
            return;
        }
        Decision::SkipNotDue => return,
        Decision::Run => WARNED_NO_PASSPHRASE.store(false, Ordering::Relaxed),
    }

    match crate::commands::backup::do_backup(state, app, None) {
        Ok(metadata) => {
            crate::commands::backup::record_backup(state, metadata.created_at_unix_ms);
            log::info!("[backup] scheduled backup written to {}", metadata.envelope_path);
            if let Some(dir) = std::path::Path::new(&metadata.envelope_path).parent() {
                let keep = cfg.retention_count.max(1) as usize;
                if let Err(e) = prune(dir, keep) {
                    log::warn!("[backup] retention sweep failed: {e}");
                }
            }
        }
        Err(e) => log::warn!("[backup] scheduled backup failed: {e}"),
    }
}
