//! Scheduled local backups with retention.
//!
//! Local-only by design: the shop owner explicitly chose same-disk scheduled
//! backups over USB/cloud. There is no network code here and none is planned.
//!
//! # The passphrase constraint (D1)
//!
//! An unattended backup seals a portable PKB2 archive, which needs a real
//! backup phrase in RAM: the typed backup cache first, the in-memory recovery
//! phrase only if factually present. Neither is ever persisted. When no owner
//! session or no RAM credential exists the scheduler stays PAUSED and VISIBLE
//! (`BackupStatus.paused_reason` names the missing piece) instead of failing
//! silently or sealing a machine-bound fallback — there is NO DEK fallback in
//! v2. Manual and day-close backups can't run either without the phrase.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use zeroize::Zeroizing;

use crate::commands::backup::{create_using_authorized_owner, ram_backup_credential, OwnerWitness};

/// Default gap between automatic backups, in hours.
pub const DEFAULT_INTERVAL_HOURS: i64 = 6;

/// Default number of `.pkb2` envelopes kept in the backup directory.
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
    /// No RAM backup credential (typed cache nor in-memory recovery phrase)
    /// — cannot seal a portable envelope, so paused instead of bypassed.
    SkipNoPassphrase,
    /// Last backup is still within the configured interval.
    SkipNotDue,
    /// Take a backup now.
    Run,
}

/// Pure scheduling rule. `last_backup_unix_ms` is `None` when no backup has
/// ever completed, which always counts as due.
pub fn decide(
    credential_available: bool,
    last_backup_unix_ms: Option<i64>,
    now_unix_ms: i64,
    interval_hours: i64,
) -> Decision {
    if !credential_available {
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

/// File name this app gives its own v2 envelopes:
/// `paintkiduakan-<uuid>.pkb2` (canonical hyphenated spelling, `create_new` —
/// never overwrite).
///
/// Retention deletes user data, so the match is exact-shape: a UUID that
/// parses, not a loose `*.pkb2` glob. Anything the user dropped into the
/// backup folder by hand (including envelopes restored from another machine
/// under a different name) is left alone. v1 `.pkb1` archives are ALWAYS
/// preserved — this never touches them.
fn is_app_archive_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("paintkiduakan-") else {
        return false;
    };
    let Some(gen) = rest.strip_suffix(".pkb2") else {
        return false;
    };
    uuid::Uuid::parse_str(gen).is_ok()
}

/// Delete all but the `keep` most recently modified app-generated `.pkb2`
/// archives in `dir`. Only regular files matching [`is_app_archive_name`]
/// are considered or removed. Returns the paths that were deleted.
pub fn prune_pkb2(dir: &Path, keep: usize) -> std::io::Result<Vec<PathBuf>> {
    let mut entries: Vec<(std::time::SystemTime, String)> = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_app_archive_name(&name) {
            continue;
        }
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        entries.push((mtime, name));
    }
    // Oldest first; the newest `keep` survive.
    entries.sort();
    let drop_count = entries.len().saturating_sub(keep.max(1));
    let mut deleted = Vec::with_capacity(drop_count);
    for (_, name) in entries.into_iter().take(drop_count) {
        let path = dir.join(&name);
        match std::fs::remove_file(&path) {
            Ok(()) => {
                log::info!("[backup] retention deleted {}", path.display());
                deleted.push(path);
            }
            Err(e) => log::warn!(
                "[backup] retention could not delete {}: {e}",
                path.display()
            ),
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
            tick(&app).await;
        }
    });
}

/// One evaluation. Cheap and a no-op unless a backup is actually due.
/// Scheduled creation needs an ACTIVE owner session plus a RAM backup
/// credential (typed cache, else the recovery phrase if factually present):
/// an explicit user-approved session is the unattended witness — no fresh
/// human PIN is demanded here (manual `backup_now` covers that). Otherwise
/// the tick stays PAUSED and VISIBLE via `backup_status`, never silent and
/// never a machine-bound fallback.
async fn tick<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    use tauri::Manager;

    let state = app.state::<crate::commands::auth::AppState>();
    let state = state.inner();

    let generation = state.session_generation();
    if crate::security::ipc_auth::authorize("backup_now", state).is_err() {
        // No active owner session (or idle-expired): paused, not failed.
        if !WARNED_NO_PASSPHRASE.swap(true, Ordering::Relaxed) {
            log::warn!("[backup] automatic backups paused: no active owner session.");
        }
        return;
    }
    let witness = match state
        .session
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .filter(|u| u.is_active && u.role == "owner")
    {
        Some(u) => OwnerWitness { user_id: u.id },
        None => {
            if !WARNED_NO_PASSPHRASE.swap(true, Ordering::Relaxed) {
                log::warn!("[backup] automatic backups paused: no active owner session.");
            }
            return;
        }
    };

    let phrase: Zeroizing<String> = match ram_backup_credential(state) {
        Some(p) => p,
        None => {
            // Silence here is how a shop ends up six months later with one
            // envelope from the day it was set up: the phrase is RAM-only,
            // so every restart pauses automatic backups until the owner runs
            // one manual backup (which caches the typed phrase).
            if !WARNED_NO_PASSPHRASE.swap(true, Ordering::Relaxed) {
                log::warn!(
                    "[backup] automatic backups paused: no backup phrase in memory. \
                     Run Back up now once to resume."
                );
            }
            return;
        }
    };

    let cfg = crate::commands::backup::read_backup_settings(state);
    let now = chrono::Utc::now().timestamp_millis();

    match decide(true, cfg.last_backup_unix_ms, now, cfg.interval_hours) {
        Decision::SkipNoPassphrase => return, // unreachable: credential proven above
        Decision::SkipNotDue => return,
        Decision::Run => WARNED_NO_PASSPHRASE.store(false, Ordering::Relaxed),
    }

    match create_using_authorized_owner(state, phrase, witness, generation).await {
        Ok(metadata) => {
            log::info!(
                "[backup] scheduled backup written to {}",
                metadata.envelope_path
            );
            if let Some(dir) = std::path::Path::new(&metadata.envelope_path).parent() {
                let keep = cfg.retention_count.max(1) as usize;
                if let Err(e) = prune_pkb2(dir, keep) {
                    log::warn!("[backup] retention sweep failed: {e}");
                }
            }
        }
        Err(e) => log::warn!("[backup] scheduled backup failed: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decide_pauses_without_credential_and_runs_when_due() {
        let now = 1_000_000i64;
        // No RAM credential: paused even when never backed up.
        assert_eq!(decide(false, None, now, 6), Decision::SkipNoPassphrase);
        assert_eq!(
            decide(false, Some(now - 99 * 3_600_000), now, 6),
            Decision::SkipNoPassphrase
        );
        // Credential present: overdue (never, stale) runs; fresh skips.
        assert_eq!(decide(true, None, now, 6), Decision::Run);
        assert_eq!(
            decide(true, Some(now - 7 * 3_600_000), now, 6),
            Decision::Run
        );
        assert_eq!(decide(true, Some(now), now, 6), Decision::SkipNotDue);
        assert_eq!(
            decide(true, Some(now - 3_600_000), now, 6),
            Decision::SkipNotDue
        );
    }

    #[test]
    fn archive_name_matches_only_canonical_uuid_pkb2() {
        let gen = uuid::Uuid::new_v4().to_string();
        assert!(is_app_archive_name(&format!("paintkiduakan-{gen}.pkb2")));
        for bad in [
            "paintkiduakan-20260101-120000.pkb1",
            "paintkiduakan-20260101-120000.pkb2",
            "paintkiduakan-not-a-uuid.pkb2",
            "paintkiduakan-.pkb2",
            "other.pkb2",
            "notes.txt",
        ] {
            assert!(!is_app_archive_name(bad), "{bad} must not match");
        }
    }

    #[test]
    fn prune_keeps_newest_pkb2_and_ignores_v1_and_strays() {
        let dir = tempfile::tempdir().unwrap();
        let mk = |name: &str| std::fs::write(dir.path().join(name), b"x").unwrap();
        let old = format!("paintkiduakan-{}.pkb2", uuid::Uuid::new_v4());
        mk(&old);
        std::thread::sleep(std::time::Duration::from_millis(30));
        let new = format!("paintkiduakan-{}.pkb2", uuid::Uuid::new_v4());
        mk(&new);
        mk("paintkiduakan-20260101-120000.pkb1");
        mk("paintkiduakan-not-a-uuid.pkb2");
        mk("notes.txt");

        let deleted = prune_pkb2(dir.path(), 1).unwrap();
        assert_eq!(deleted.len(), 1);
        assert_eq!(
            deleted[0].file_name().unwrap().to_string_lossy(),
            old,
            "only the oldest app archive goes"
        );
        assert!(dir.path().join(&new).exists(), "newest survives");
        assert!(
            dir.path()
                .join("paintkiduakan-20260101-120000.pkb1")
                .exists(),
            "v1 archives are never pruned"
        );
        assert!(dir.path().join("paintkiduakan-not-a-uuid.pkb2").exists());
        assert!(dir.path().join("notes.txt").exists());
    }
}
