//! Clock-rollback detection that survives a restart.
//!
//! The threat this guards against is a shop clock moved *backwards*: enough to
//! make an already-closed business day look open again, or to stretch a
//! wall-clock lockout window. That change happens while the app is not
//! running, so an in-process monotonic baseline cannot see it — by the time a
//! baseline exists, the clock has already been moved. The only thing that can
//! see it is a value persisted across restarts.
//!
//! So this module keeps exactly one number on disk beside the database: the
//! highest wall-clock second ever observed at unlock. If the clock is ever
//! behind that mark by more than [`TOLERANCE_SECS`], it moved backwards.
//!
//! Limits, stated plainly rather than implied:
//!
//! - A *forward* jump is undetectable without a trusted time source. Nothing
//!   here distinguishes "the shop was shut for three days" from "someone set
//!   the clock forward three days".
//! - The mark is a plaintext sibling file. Anyone who can delete it resets the
//!   guard. That is the same exposure the lockout sidecar already accepts:
//!   this catches a clock being changed, not a determined local attacker who
//!   already has the filesystem.

use std::path::{Path, PathBuf};

/// Backwards movement below this is normal (NTP correction, a slow RTC, a
/// clock set by hand to the nearest minute) and is not reported.
const TOLERANCE_SECS: i64 = 60;

/// The high-water mark lives beside the database file, sharing its opaque
/// stem. `a7f3c291d2e4.db` → `a7f3c291d2e4.tm`.
fn mark_path(db_path: &Path) -> PathBuf {
    db_path.with_extension("tm")
}

fn now_secs() -> i64 {
    // A clock set before 1970 fails `duration_since` and reads as 0, which is
    // behind every mark ever written — correctly reported as a rollback.
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Compare the wall clock against the highest value ever recorded for this
/// database, then record the new high-water mark.
///
/// Returns `Some(seconds_behind)` when the clock has moved backwards by more
/// than [`TOLERANCE_SECS`] since the last recorded observation, `None`
/// otherwise — including the very first call, when there is no mark to
/// compare against.
///
/// Cheap enough (one small read, one small write) to sit on the unlock path.
pub fn check_and_record(db_path: &Path) -> Option<i64> {
    check_at(db_path, now_secs())
}

fn check_at(db_path: &Path, now: i64) -> Option<i64> {
    let path = mark_path(db_path);
    match read_mark(&path) {
        // At or ahead of the mark: advance it.
        Some(mark) if mark <= now => {
            write_mark(&path, now);
            None
        }
        // Behind the mark. The mark is deliberately NOT lowered — lowering it
        // would launder the rollback and let every later check pass.
        Some(mark) if mark - now > TOLERANCE_SECS => Some(mark - now),
        Some(_) => None,
        // First observation for this database: nothing to compare against.
        None => {
            write_mark(&path, now);
            None
        }
    }
}

fn read_mark(path: &Path) -> Option<i64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn write_mark(path: &Path, secs: i64) {
    if let Err(e) = std::fs::write(path, secs.to_string()) {
        // Non-fatal: a missing mark degrades to "no rollback detected", never
        // to a refused unlock. The shop must always be able to open its books.
        log::warn!(
            "clock_guard: could not record time mark at {}: {e}",
            path.display()
        );
    }
}

// ─── Tests ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn db_in(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().join("a7f3c291d2e4.db")
    }

    #[test]
    fn first_observation_records_and_reports_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let db = db_in(&dir);
        assert_eq!(check_at(&db, 1_700_000_000), None);
        assert_eq!(read_mark(&mark_path(&db)), Some(1_700_000_000));
    }

    #[test]
    fn rollback_beyond_tolerance_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let db = db_in(&dir);
        check_at(&db, 1_700_000_000);
        // Clock moved back a full day.
        assert_eq!(check_at(&db, 1_700_000_000 - 86_400), Some(86_400));
    }

    #[test]
    fn small_backwards_drift_is_tolerated() {
        let dir = tempfile::tempdir().unwrap();
        let db = db_in(&dir);
        check_at(&db, 1_700_000_000);
        assert_eq!(check_at(&db, 1_700_000_000 - TOLERANCE_SECS), None);
    }

    #[test]
    fn forward_movement_advances_the_mark() {
        let dir = tempfile::tempdir().unwrap();
        let db = db_in(&dir);
        check_at(&db, 1_700_000_000);
        assert_eq!(check_at(&db, 1_700_086_400), None);
        assert_eq!(read_mark(&mark_path(&db)), Some(1_700_086_400));
    }

    #[test]
    fn a_rollback_is_not_laundered_by_checking_twice() {
        // The bug this guards: if a detected rollback lowered the mark, the
        // very next unlock would look clean and the shop would see one warning
        // for an indefinitely backdated clock.
        let dir = tempfile::tempdir().unwrap();
        let db = db_in(&dir);
        check_at(&db, 1_700_000_000);
        assert_eq!(check_at(&db, 1_700_000_000 - 86_400), Some(86_400));
        assert_eq!(check_at(&db, 1_700_000_000 - 86_400), Some(86_400));
        assert_eq!(read_mark(&mark_path(&db)), Some(1_700_000_000));
    }

    #[test]
    fn a_corrupt_mark_degrades_to_first_observation() {
        let dir = tempfile::tempdir().unwrap();
        let db = db_in(&dir);
        std::fs::write(mark_path(&db), "not a number").unwrap();
        assert_eq!(check_at(&db, 1_700_000_000), None);
        assert_eq!(read_mark(&mark_path(&db)), Some(1_700_000_000));
    }
}
