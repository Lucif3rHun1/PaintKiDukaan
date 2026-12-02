//! Scheduled-backup retention, scheduling decisions, and the staleness the
//! `backup_status` command reports.
//!
//! `backup_status` itself takes a `tauri::State`, which cannot be built outside
//! a Tauri runtime, so these tests drive the two pieces it is assembled from:
//! `read_backup_settings` (real SQL against the production schema) and
//! `scheduler::is_due` / the age formula.

use paintkiduakan_lib::backup::scheduler::{self, Decision};
use paintkiduakan_lib::commands::auth::AppState;
use paintkiduakan_lib::commands::backup::read_backup_settings;

const HOUR_MS: i64 = 3_600_000;

fn touch(dir: &std::path::Path, name: &str) {
    std::fs::write(dir.join(name), b"PKB1").expect("fixture file should write");
}

fn names(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

// -- Retention (.pkb2 only; v1 is never touched) -----------------------------

/// App-shaped archive name with a fresh UUID. Creation order is mtime order
/// (with a small sleep between fixtures so the filesystem agrees).
fn pkb2_name() -> String {
    format!("paintkiduakan-{}.pkb2", uuid::Uuid::new_v4())
}

fn touch_mtime_ordered(dir: &std::path::Path, count: usize) -> Vec<String> {
    let mut out = Vec::new();
    for _ in 0..count {
        let name = pkb2_name();
        touch(dir, &name);
        out.push(name);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    out
}

#[test]
fn retention_keeps_exactly_n_most_recent() {
    let dir = tempfile::tempdir().unwrap();
    let made = touch_mtime_ordered(dir.path(), 10);

    let deleted = scheduler::prune_pkb2(dir.path(), 7).unwrap();

    assert_eq!(
        deleted.len(),
        3,
        "10 backups minus keep=7 leaves 3 deletions"
    );
    let kept = names(dir.path());
    assert_eq!(kept.len(), 7, "exactly 7 envelopes survive: {kept:?}");
    for gone in &made[..3] {
        assert!(!kept.contains(gone), "oldest {gone} is removed");
    }
    for keep in &made[3..] {
        assert!(kept.contains(keep), "newest {keep} survives");
    }
}

#[test]
fn retention_is_a_noop_below_the_limit() {
    let dir = tempfile::tempdir().unwrap();
    touch_mtime_ordered(dir.path(), 2);

    assert!(scheduler::prune_pkb2(dir.path(), 7).unwrap().is_empty());
    assert_eq!(names(dir.path()).len(), 2);
}

#[test]
fn retention_deletes_only_this_apps_backup_files() {
    let dir = tempfile::tempdir().unwrap();
    // Foreign files that must survive even though retention is over budget —
    // including a legacy v1 archive, which is NEVER pruned.
    let foreign = [
        "paintkiduakan.db",
        "notes.txt",
        "backup.pkb2",
        "someone-elses-20260101-000000.pkb2",
        "paintkiduakan-monday.pkb2",
        "paintkiduakan-not-a-uuid.pkb2",
        "paintkiduakan-20260801-120000.pkb1",
        "paintkiduakan-20260801-120000.pkb1.bak",
    ];
    for f in foreign {
        touch(dir.path(), f);
    }
    touch_mtime_ordered(dir.path(), 3);

    let deleted = scheduler::prune_pkb2(dir.path(), 1).unwrap();

    assert_eq!(deleted.len(), 2, "only the 2 surplus app backups go");
    let kept = names(dir.path());
    for f in foreign {
        assert!(kept.contains(&f.to_string()), "`{f}` must not be deleted");
    }
    assert_eq!(kept.len(), foreign.len() + 1);
}

#[test]
fn retention_ignores_directories_named_like_backups() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join(format!("{}.pkb2", pkb2_name()))).unwrap();
    touch_mtime_ordered(dir.path(), 2);

    // keep=0 still keeps one generation; the directory is never counted.
    assert!(scheduler::prune_pkb2(dir.path(), 0).unwrap().len() == 1);
    assert_eq!(
        names(dir.path())
            .iter()
            .filter(|n| n.ends_with(".pkb2"))
            .count(),
        2,
        "the directory plus the surviving archive remain"
    );
}

// -- Scheduling decision --------------------------------------------------

#[test]
fn scheduler_is_a_noop_without_a_ram_credential() {
    let now = 1_800_000_000_000;
    // Overdue by a week, and never-backed-up: still skipped, because v2 has
    // no machine-bound fallback — a paused scheduler beats an unrestorable
    // envelope.
    for last in [None, Some(now - 168 * HOUR_MS)] {
        assert_eq!(
            scheduler::decide(false, last, now, 6),
            Decision::SkipNoPassphrase,
            "last={last:?} must not trigger an unattended backup"
        );
    }
}

#[test]
fn scheduler_runs_only_once_the_interval_has_elapsed() {
    let now = 1_800_000_000_000;
    assert_eq!(
        scheduler::decide(true, Some(now - 5 * HOUR_MS), now, 6),
        Decision::SkipNotDue
    );
    assert_eq!(
        scheduler::decide(true, Some(now - 6 * HOUR_MS), now, 6),
        Decision::Run
    );
    assert_eq!(scheduler::decide(true, None, now, 6), Decision::Run);
}

// -- Staleness reported by backup_status ----------------------------------

/// The fixture seeds no `settings` row; create one the way onboarding does,
/// leaving the backup knobs to their schema defaults.
fn seed_settings(db: &paintkiduakan_lib::db::Db) {
    db.with_conn(|c| {
        c.execute(
            "INSERT OR REPLACE INTO settings (id, shop_name, created_at, updated_at) \
             VALUES (1, 'Test', 0, 0)",
            [],
        )
    })
    .unwrap();
}

fn state_with(db: paintkiduakan_lib::db::Db) -> AppState {
    let state = AppState::default();
    *state.db.lock().unwrap() = Some(db);
    state
}

#[test]
fn backup_settings_default_to_six_hours_and_seven_copies() {
    let f = crate::common::setup();
    seed_settings(&f.db);
    let state = state_with(f.db);

    let cfg = read_backup_settings(&state);
    assert_eq!(cfg.interval_hours, 6);
    assert_eq!(cfg.retention_count, 7);
    assert_eq!(cfg.last_backup_unix_ms, None, "fresh shop has no backup");
    assert!(
        scheduler::is_due(
            cfg.last_backup_unix_ms,
            1_800_000_000_000,
            cfg.interval_hours
        ),
        "a shop that has never backed up is due"
    );
}

#[test]
fn backup_status_reports_a_stale_age_and_flags_it_due() {
    let f = crate::common::setup();
    seed_settings(&f.db);
    let now = 1_800_000_000_000i64;
    let thirty_hours_ago = now - 30 * HOUR_MS;
    f.db.with_conn(|c| {
        c.execute(
            "UPDATE settings SET last_backup_unix_ms = ?1 WHERE id = 1",
            [thirty_hours_ago],
        )
    })
    .unwrap();
    let state = state_with(f.db);

    let cfg = read_backup_settings(&state);
    assert_eq!(cfg.last_backup_unix_ms, Some(thirty_hours_ago));

    // Same arithmetic `backup_status` uses for `backup_age_hours`.
    let age_hours = ((now - cfg.last_backup_unix_ms.unwrap()) as f64) / 3_600_000.0;
    assert!((age_hours - 30.0).abs() < 1e-9, "age was {age_hours}");
    assert!(scheduler::is_due(
        cfg.last_backup_unix_ms,
        now,
        cfg.interval_hours
    ));
}

#[test]
fn backup_status_is_not_due_within_the_interval() {
    let f = crate::common::setup();
    seed_settings(&f.db);
    let now = 1_800_000_000_000i64;
    f.db.with_conn(|c| {
        c.execute(
            "UPDATE settings SET last_backup_unix_ms = ?1 WHERE id = 1",
            [now - 2 * HOUR_MS],
        )
    })
    .unwrap();
    let state = state_with(f.db);

    let cfg = read_backup_settings(&state);
    assert!(!scheduler::is_due(
        cfg.last_backup_unix_ms,
        now,
        cfg.interval_hours
    ));
}

#[test]
fn custom_interval_and_retention_are_read_from_settings() {
    let f = crate::common::setup();
    seed_settings(&f.db);
    f.db.with_conn(|c| {
        c.execute(
            "UPDATE settings SET backup_interval_hours = 12, backup_retention_count = 3 \
                 WHERE id = 1",
            [],
        )
    })
    .unwrap();
    let state = state_with(f.db);

    let cfg = read_backup_settings(&state);
    assert_eq!(cfg.interval_hours, 12);
    assert_eq!(cfg.retention_count, 3);
}

// -- Target list ----------------------------------------------------------

#[test]
fn target_list_exposes_the_scheduled_target() {
    let targets = paintkiduakan_lib::backup::list_backup_targets().unwrap();
    assert_eq!(
        targets.first().map(|t| t.id.as_str()),
        Some("local-default"),
        "creation writes to the first available target — order matters"
    );
    let scheduled = targets
        .iter()
        .find(|t| t.kind == "scheduled")
        .expect("scheduled target should be listed");
    assert!(scheduled.available);
    assert_eq!(scheduled.path, targets[0].path);
}
