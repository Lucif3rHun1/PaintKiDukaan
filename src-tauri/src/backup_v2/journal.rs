//! Restore journal: crash-safe staged-generation transaction (PLAN §7).
//!
//! Filesystem only. No DB, no keystore, no global state. The command writer
//! supplies fenced handles (DB closed, writers fenced) and calls, in order:
//! [`prepare`] → verify staged keywrap (caller) → [`install`] →
//! [`mark_committed`]. Startup calls [`reconcile`] before any bootstrap.
//!
//! Layout (all paths derived from the live DB path, stable once assigned):
//! `<db>.restore-journal.json` (root journal), `<db>.restore-stage-<tag>/`
//! (0700, holds `staged.db` + optional `staged.keystore`, 0600),
//! `<db>.prev` / `<db>.prev.ks` (+ ext variants) (previous generation),
//! `<db>.quarantine/<tag>/` (0700, quarantined bytes 0600, never overwritten).
//!
//! Rules enforced here: journal persisted with file + dir fsync BEFORE any
//! live mutation; dir fsync after every rename; COMMITTED flag fsynced only
//! after installs; existing keeps the live keywrap untouched but still binds
//! and verifies it; rollback quarantines the NEW live family FIRST, then
//! restores verified PREV (DB **and** keystore), preserving both; corrupt /
//! torn / mismatched journals fail closed with all bytes preserved and never
//! fall through to normal bootstrap.
//!
//! ## Trust and TOCTOU limits (read before calling)
//!
//! * Paths from the journal file are **untrusted input**: every path is
//!   re-derived from `dest_db` + `generation` and compared for exact
//!   equality, must be absolute, must contain **no** `.` / `..` components
//!   and no NUL, must sit under one of the two canonical approved roots,
//!   and every existing ancestor must be a real directory (never a symlink).
//!   A missing final component is allowed only as a direct child of a
//!   validated parent. Checks are best-effort TOCTOU guards for a
//!   single-user desktop, not a guarantee against a privileged attacker.
//! * Symlink races on Unix are narrowed with `O_NOFOLLOW` opens (`libc`
//!   is already a dependency); the final component is still checked with
//!   `symlink_metadata` first. Windows reparse points (junctions) are
//!   **UNVERIFIED** by this module: the caller must ensure the approved
//!   roots themselves are not junctions.
//! * Existing OS file permissions apply; this module only ever tightens
//!   (0700 dirs, 0600 files on Unix) and never loosens.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Journal schema version.
pub const JOURNAL_VERSION: u32 = 1;
/// Fixed journal suffix appended to the live DB path.
pub const JOURNAL_SUFFIX: &str = ".restore-journal.json";
/// Fixed stage-dir suffix (plus `-<tag>`) appended to the live DB path.
pub const STAGE_SUFFIX: &str = ".restore-stage";
/// Fixed quarantine-dir suffix appended to the live DB path.
pub const QUARANTINE_SUFFIX: &str = ".quarantine";
/// Fixed previous-generation suffixes.
pub const PREV_DB_SUFFIX: &str = ".prev";
pub const PREV_KS_SUFFIX: &str = ".prev.ks";
/// Basenames inside the stage dir.
pub const STAGED_DB_NAME: &str = "staged.db";
pub const STAGED_KS_NAME: &str = "staged.keystore";

/// Restore mode. Existing keeps the live keywrap; fresh installs a new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestoreMode {
    Existing,
    Fresh,
}

/// Expected content of one file: sha256 over actual bytes + length.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HashRef {
    pub sha256_hex: String,
    pub len: u64,
}

/// Crash failpoints for tests. All off by default.
#[derive(Debug, Clone, Default)]
pub struct Fx {
    /// Fail before the journal/commit file fsync.
    pub fail_before_file_fsync: bool,
    /// Fail before any directory fsync.
    pub fail_before_dir_fsync: bool,
    /// Fail before the first live-mutating step of [`install`] /
    /// [`reconcile`] / [`prepare`]. Nothing is created or moved.
    pub fail_before_first_mutation: bool,
    /// Fail with [`JournalError::FailPoint`] right after the n-th rename
    /// (0-based) performed by this call.
    pub fail_after_rename_at: Option<usize>,
}

/// Local typed error. Display strings carry no paths, hashes, or internals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalError {
    Io,
    Corrupt,
    HashMismatch,
    PathRejected,
    FailPoint,
    Uncertain,
}

impl std::fmt::Display for JournalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            JournalError::Io => write!(f, "journal io error"),
            JournalError::Corrupt => write!(f, "journal corrupt or torn"),
            JournalError::HashMismatch => write!(f, "hash mismatch"),
            JournalError::PathRejected => write!(f, "journal path rejected"),
            JournalError::FailPoint => write!(f, "injected crash failpoint"),
            JournalError::Uncertain => write!(f, "uncertain state, preserved"),
        }
    }
}

impl From<std::io::Error> for JournalError {
    fn from(_: std::io::Error) -> Self {
        JournalError::Io
    }
}

/// What [`reconcile`] / [`install`] did.
///
/// `NoJournal` is the normal-boot signal: no journal file exists, so there
/// is no staged generation to recover. It is NOT a success receipt — the
/// command writer must never treat absence as proof of a verified install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// No journal file present: normal boot path, nothing to recover.
    NoJournal,
    /// [`install`] staged→live install done; caller must verify then commit.
    Installed,
    /// Journal prepared, live still matches the old manifest: owned stage
    /// discarded, live untouched.
    DiscardStage,
    /// Live missing, verified PREV restored (existing; fresh never restores
    /// a prev it never had).
    RestorePrev,
    /// Pre-commit existing with NEW live bytes: NEW family (DB, WAL, SHM,
    /// keystores) quarantined first, then verified PREV (DB and keystore)
    /// restored. Both preserved.
    RollbackQuarantineThenRestore,
    /// Fresh partial: missing keystore completed from valid stage (live DB
    /// snapshotted to an owned copy first).
    CompleteKeywrap,
    /// Fresh partial: missing DB completed from valid stage (live keystore
    /// snapshotted to an owned copy first).
    CompleteDb,
    /// Committed and live verifies (DB and keystore, per mode): roll
    /// forward, PREV kept.
    RollForwardKeepPrev,
    /// Live already at the expected (staged) hashes: no file moves needed.
    /// Uncommitted journals still require the writer to verify + commit.
    AlreadyDone,
    /// Fail closed: all bytes preserved, recoverable error, no bootstrap.
    FailClosed(JournalError),
}

/// The persisted root journal.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Journal {
    pub version: u32,
    pub mode: RestoreMode,
    pub generation: String,
    pub dest_db: PathBuf,
    pub dest_keystore: PathBuf,
    pub dest_keystore_ext: Option<PathBuf>,
    pub stage_dir: PathBuf,
    pub stage_db: PathBuf,
    pub stage_db_hash: HashRef,
    pub stage_keystore: Option<PathBuf>,
    pub stage_keystore_hash: Option<HashRef>,
    pub prev_db: PathBuf,
    pub prev_keystore: PathBuf,
    pub prev_keystore_ext: Option<PathBuf>,
    /// Old live manifest captured after close (None = file absent then).
    /// Fresh generations must have NO old data: all four are None.
    pub old_db: Option<HashRef>,
    pub old_keystore: Option<HashRef>,
    pub old_keystore_ext: Option<HashRef>,
    pub old_wal: Option<HashRef>,
    pub old_shm: Option<HashRef>,
    pub committed: bool,
}

/// Caller input for [`prepare`]. Stage files must already exist under one of
/// `roots`; every other derived path is assigned here and is stable after.
/// Fresh generations require absent destinations (no old data to preserve).
pub struct PrepareSpec {
    pub mode: RestoreMode,
    pub generation: String,
    pub dest_db: PathBuf,
    pub dest_keystore: PathBuf,
    pub dest_keystore_ext: Option<PathBuf>,
    pub roots: [PathBuf; 2],
    pub stage_db_src: PathBuf,
    pub stage_keystore_src: Option<PathBuf>,
}

// ─── hashing / fsync helpers ────────────────────────────────────────────────

pub fn hash_file(p: &Path) -> Result<HashRef, JournalError> {
    let mut f = open_nofollow(p)?;
    let mut h = Sha256::new();
    let mut len = 0u64;
    let mut buf = [0u8; 65536];
    loop {
        let n: usize = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        len += n as u64;
    }
    Ok(HashRef {
        sha256_hex: hex::encode(h.finalize()),
        len,
    })
}

fn hash_opt(p: &Path) -> Result<Option<HashRef>, JournalError> {
    match fs::symlink_metadata(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(JournalError::Io),
        Ok(md) => {
            if md.file_type().is_symlink() {
                return Err(JournalError::PathRejected);
            }
            if !md.is_file() {
                return Err(JournalError::PathRejected);
            }
            Ok(Some(hash_file(p)?))
        }
    }
}

fn fsync_file(f: &File, fx: &Fx) -> Result<(), JournalError> {
    if fx.fail_before_file_fsync {
        return Err(JournalError::FailPoint);
    }
    f.sync_all()?;
    Ok(())
}

fn fsync_dir(dir: &Path, fx: &Fx) -> Result<(), JournalError> {
    if fx.fail_before_dir_fsync {
        return Err(JournalError::FailPoint);
    }
    // Windows has no openable directory handle for fsync; the file fsyncs
    // already persist the data, so the dir sync is a best-effort no-op there.
    #[cfg(windows)]
    {
        let _ = dir;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let f = File::open(dir)?;
        f.sync_all()?;
        Ok(())
    }
}

/// `O_NOFOLLOW` open: the final component must not be a symlink. Parent-dir
/// swaps remain a best-effort TOCTOU race (see module docs); Windows has no
/// `O_NOFOLLOW`, so there the pre-check is `symlink_metadata` only and
/// reparse points are UNVERIFIED — the caller owns root integrity there.
fn open_nofollow(p: &Path) -> Result<File, JournalError> {
    if fs::symlink_metadata(p)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err(JournalError::PathRejected);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(p)
            .map_err(JournalError::from)
    }
    #[cfg(not(unix))]
    {
        File::open(p).map_err(JournalError::from)
    }
}

struct RenameCounter {
    n: usize,
    fx: Fx,
}

fn gate_first_mutation(fx: &Fx) -> Result<(), JournalError> {
    if fx.fail_before_first_mutation {
        return Err(JournalError::FailPoint);
    }
    Ok(())
}

/// Rename with dir fsync after. Destination must be absent (checked by the
/// caller via [`move_noclobber`]) — Unix rename would otherwise overwrite.
/// Windows rename never overwrites: callers that intentionally replace
/// (proven-old live install, journal re-persist) remove the destination
/// first here; `move_noclobber` never reaches this with a present dst.
fn rename_atomic(src: &Path, dst: &Path, c: &mut RenameCounter) -> Result<(), JournalError> {
    #[cfg(windows)]
    {
        if fs::symlink_metadata(dst).is_ok() {
            fs::remove_file(dst).map_err(JournalError::from)?;
        }
    }
    fs::rename(src, dst)?;
    if c.fx.fail_after_rename_at == Some(c.n) {
        c.n += 1;
        return Err(JournalError::FailPoint);
    }
    c.n += 1;
    let parent = dst.parent().ok_or(JournalError::PathRejected)?;
    fsync_dir(parent, &c.fx)?;
    Ok(())
}

/// Move that never overwrites: destination present (anything at all) is a
/// state conflict → [`JournalError::Uncertain`], both sides preserved.
/// Quarantined copies are tightened to 0600 afterwards (never inherit a
/// world-readable source mode).
fn move_noclobber(src: &Path, dst: &Path, c: &mut RenameCounter) -> Result<(), JournalError> {
    if fs::symlink_metadata(dst).is_ok() {
        return Err(JournalError::Uncertain);
    }
    rename_atomic(src, dst, c)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dst, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// Copy that never overwrites unknown bytes: destination present and equal
/// to `expected` is an idempotent skip; present and different is
/// [`JournalError::Uncertain`]. Streams through validated handles
/// (`O_NOFOLLOW` source, `create_new` 0600 destination), then fsyncs the
/// file and its parent dir.
fn copy_noclobber(src: &Path, dst: &Path, expected: &HashRef, fx: &Fx) -> Result<(), JournalError> {
    if let Some(cur) = hash_opt(dst)? {
        if &cur == expected {
            return Ok(());
        }
        return Err(JournalError::Uncertain);
    }
    let mut s = open_nofollow(src)?;
    #[cfg(unix)]
    let mut d = {
        use std::os::unix::fs::OpenOptionsExt;
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(dst)?
    };
    #[cfg(not(unix))]
    let mut d = OpenOptions::new().write(true).create_new(true).open(dst)?;
    let mut buf = [0u8; 65536];
    loop {
        let n: usize = s.read(&mut buf)?;
        if n == 0 {
            break;
        }
        d.write_all(&buf[..n])?;
    }
    fsync_file(&d, fx)?;
    drop(d);
    let got = hash_file(dst)?;
    if &got != expected {
        return Err(JournalError::Uncertain);
    }
    let parent = dst.parent().ok_or(JournalError::PathRejected)?;
    fsync_dir(parent, fx)?;
    Ok(())
}

// ─── path authority ─────────────────────────────────────────────────────────

/// First-8-hex tag of the generation UUID; part of the stage dir name so
/// each generation gets a `CREATE_NEW` stage (never an adopted directory).
fn gen_tag(generation: &str) -> Result<String, JournalError> {
    let u = uuid::Uuid::parse_str(generation).map_err(|_| JournalError::Corrupt)?;
    Ok(u.simple().to_string()[..8].to_owned())
}

/// Canonicalize both approved roots (they must exist). Lexical containment
/// below is sound only because `..` is rejected outright and every existing
/// component under the roots is verified non-symlink by [`confine`].
pub(crate) fn canonical_pair(roots: &[PathBuf; 2]) -> Result<[PathBuf; 2], JournalError> {
    for r in roots {
        if !r.is_absolute() || r.to_string_lossy().contains('\0') {
            return Err(JournalError::PathRejected);
        }
    }
    Ok([
        fs::canonicalize(&roots[0]).map_err(|_| JournalError::PathRejected)?,
        fs::canonicalize(&roots[1]).map_err(|_| JournalError::PathRejected)?,
    ])
}

/// Reject non-absolute paths, NUL bytes, and ANY `.` / `..` component.
/// No opportunistic `..` normalization: escapes are rejected, never folded.
pub(crate) fn reject_traversal(p: &Path) -> Result<(), JournalError> {
    if !p.is_absolute() {
        return Err(JournalError::PathRejected);
    }
    if p.to_string_lossy().contains('\0') {
        return Err(JournalError::PathRejected);
    }
    for c in p.components() {
        match c {
            Component::ParentDir | Component::CurDir => {
                return Err(JournalError::PathRejected);
            }
            _ => {}
        }
    }
    Ok(())
}

/// Confine a path under the given roots and return its canonical form.
/// Rules: absolute, no traversal, lexically below one of `roots`; every
/// existing component below the root must be a real directory (never a
/// symlink; intermediate non-dirs and exotic final types rejected); the
/// first missing component must be the final one — a missing final is
/// allowed only as a direct child of a validated parent. Ancestor symlinks
/// *above* the roots (e.g. `/tmp` → `/private/tmp`) are resolved by
/// canonicalization, never by normalization.
/// Best-effort TOCTOU guard, not a guarantee against a privileged attacker.
pub(crate) fn confine(p: &Path, roots: &[PathBuf; 2]) -> Result<PathBuf, JournalError> {
    reject_traversal(p)?;
    let o = roots
        .iter()
        .find(|r| p.starts_with(r))
        .ok_or(JournalError::PathRejected)?;
    let tail: Vec<std::ffi::OsString> = {
        let mut v = Vec::new();
        for c in p.components().skip(o.components().count()) {
            match c {
                Component::Normal(s) => v.push(s.to_os_string()),
                _ => return Err(JournalError::PathRejected),
            }
        }
        v
    };
    if tail.is_empty() {
        // p is exactly a root: accept only if it is an existing real dir
        // (never a symlink). Nothing is ever created at the roots.
        match fs::symlink_metadata(p) {
            Ok(md) if !md.file_type().is_symlink() && md.is_dir() => {
                return fs::canonicalize(p).map_err(|_| JournalError::PathRejected);
            }
            _ => return Err(JournalError::PathRejected),
        }
    }
    // Validate existing components; locate the deepest existing ancestor.
    let mut cur = o.clone();
    let mut present = 0usize;
    for (i, name) in tail.iter().enumerate() {
        cur.push(name);
        let is_last = i + 1 == tail.len();
        match fs::symlink_metadata(&cur) {
            Ok(md) => {
                if md.file_type().is_symlink() {
                    return Err(JournalError::PathRejected);
                }
                if !is_last && !md.is_dir() {
                    return Err(JournalError::PathRejected);
                }
                if is_last && !md.is_file() && !md.is_dir() {
                    return Err(JournalError::PathRejected);
                }
                present = i + 1;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if !is_last {
                    return Err(JournalError::PathRejected);
                }
                break;
            }
            Err(_) => return Err(JournalError::PathRejected),
        }
    }
    let mut base = o.clone();
    for name in &tail[..present] {
        base.push(name);
    }
    let mut out = fs::canonicalize(&base).map_err(|_| JournalError::PathRejected)?;
    for name in &tail[present..] {
        out.push(name);
    }
    Ok(out)
}

/// Like [`confine`], but additionally requires the canonical result to sit
/// under one of the canonical roots. Both sides are canonical and every
/// component between them was verified non-symlink, so containment is sound.
fn confine_under(
    p: &Path,
    roots: &[PathBuf; 2],
    canon: &[PathBuf; 2],
) -> Result<PathBuf, JournalError> {
    let out = confine(p, roots)?;
    if canon.iter().any(|r| out.starts_with(r)) {
        Ok(out)
    } else {
        Err(JournalError::PathRejected)
    }
}

/// Fixed journal path for a live DB: `<db>.restore-journal.json`.
pub fn journal_path_for(dest_db: &Path) -> PathBuf {
    let mut s = dest_db.as_os_str().to_owned();
    s.push(JOURNAL_SUFFIX);
    PathBuf::from(s)
}

fn push_suffix(p: &Path, suf: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(suf);
    PathBuf::from(s)
}

fn sidecar(db: &Path, suf: &str) -> PathBuf {
    push_suffix(db, suf)
}

fn stage_dir_for(dest_db: &Path, tag: &str) -> PathBuf {
    PathBuf::from(format!(
        "{}{STAGE_SUFFIX}-{tag}",
        dest_db.as_os_str().to_string_lossy()
    ))
}

fn quarantine_base_for(dest_db: &Path) -> PathBuf {
    push_suffix(dest_db, QUARANTINE_SUFFIX)
}

fn quarantine_gen_dir(j: &Journal) -> Result<PathBuf, JournalError> {
    Ok(quarantine_base_for(&j.dest_db).join(gen_tag(&j.generation)?))
}

/// Basename must be caller-plausible: non-empty and free of owned suffixes
/// so a journal can never relabel a sidecar/stage/quarantine path as live.
fn check_live_basename(name: &str) -> Result<(), JournalError> {
    if name.is_empty() {
        return Err(JournalError::PathRejected);
    }
    for suf in [
        JOURNAL_SUFFIX,
        STAGE_SUFFIX,
        QUARANTINE_SUFFIX,
        PREV_DB_SUFFIX,
        PREV_KS_SUFFIX,
        "-wal",
        "-shm",
        "-journal",
        ".tmp",
    ] {
        if name.ends_with(suf) {
            return Err(JournalError::PathRejected);
        }
    }
    Ok(())
}

/// Re-derive every journal path from `dest_db` + `generation` and require
/// exact equality, then confine every path under the canonical roots.
/// Keystore paths must live in the same directory as the DB and must not
/// collide with the DB name. `roots` are the caller-supplied originals,
/// `canon` their canonicalized form.
fn check_journal_paths(j: &Journal, canon: &[PathBuf; 2]) -> Result<(), JournalError> {
    let tag = gen_tag(&j.generation)?;
    // Exact re-derivation: nothing in the file is trusted for shape.
    if j.stage_dir != stage_dir_for(&j.dest_db, &tag) {
        return Err(JournalError::Corrupt);
    }
    if j.stage_db != j.stage_dir.join(STAGED_DB_NAME) {
        return Err(JournalError::Corrupt);
    }
    if j.prev_db != push_suffix(&j.dest_db, PREV_DB_SUFFIX) {
        return Err(JournalError::Corrupt);
    }
    if j.prev_keystore != push_suffix(&j.dest_keystore, PREV_KS_SUFFIX) {
        return Err(JournalError::Corrupt);
    }
    if let (Some(sk), _) = (&j.stage_keystore, &j.prev_keystore_ext) {
        if *sk != j.stage_dir.join(STAGED_KS_NAME) {
            return Err(JournalError::Corrupt);
        }
    }
    if let Some(px) = &j.prev_keystore_ext {
        let ext = j.dest_keystore_ext.as_ref().ok_or(JournalError::Corrupt)?;
        if *px != push_suffix(ext, PREV_KS_SUFFIX) {
            return Err(JournalError::Corrupt);
        }
    } else if j.dest_keystore_ext.is_none() {
        // consistent: no ext anywhere
    } else {
        return Err(JournalError::Corrupt);
    }
    // Confine the live paths and re-anchor the same-directory rule on the
    // canonical parent (confine also re-checks traversal).
    let dest_db = confine_under(&j.dest_db, canon, canon)?;
    let dest_ks = confine_under(&j.dest_keystore, canon, canon)?;
    let dest_parent = dest_db.parent().ok_or(JournalError::PathRejected)?;
    // Structural rules.
    for p in [&dest_db, &dest_ks] {
        if p.parent().ok_or(JournalError::PathRejected)? != dest_parent {
            return Err(JournalError::PathRejected);
        }
        let n = p
            .file_name()
            .ok_or(JournalError::PathRejected)?
            .to_string_lossy()
            .into_owned();
        check_live_basename(&n)?;
    }
    if dest_ks == dest_db {
        return Err(JournalError::PathRejected);
    }
    if let Some(ext) = &j.dest_keystore_ext {
        let ext = confine_under(ext, canon, canon)?;
        if ext.parent().ok_or(JournalError::PathRejected)? != dest_parent {
            return Err(JournalError::PathRejected);
        }
        if ext == dest_db || ext == dest_ks {
            return Err(JournalError::PathRejected);
        }
        let n = ext
            .file_name()
            .ok_or(JournalError::PathRejected)?
            .to_string_lossy()
            .into_owned();
        check_live_basename(&n)?;
    }
    for p in [&j.stage_dir, &j.stage_db, &j.prev_db, &j.prev_keystore] {
        confine_under(p, canon, canon)?;
    }
    if let Some(p) = &j.stage_keystore {
        confine_under(p, canon, canon)?;
    }
    if let Some(p) = &j.prev_keystore_ext {
        confine_under(p, canon, canon)?;
    }
    Ok(())
}

/// Quarantine dirs are derived at runtime: confine, create each missing
/// level 0700 (single-level creates only), re-confine after creation so a
/// swapped-in symlink can never be followed.
fn ensure_quarantine_gen(j: &Journal, canon: &[PathBuf; 2]) -> Result<PathBuf, JournalError> {
    let base = quarantine_base_for(&j.dest_db);
    confine_under(&base, canon, canon)?;
    ensure_dir_0700(&base)?;
    confine_under(&base, canon, canon)?;
    let gen = quarantine_gen_dir(j)?;
    confine_under(&gen, canon, canon)?;
    ensure_dir_0700(&gen)?;
    confine_under(&gen, canon, canon)?;
    Ok(gen)
}

fn ensure_dir_0700(dir: &Path) -> Result<(), JournalError> {
    match fs::symlink_metadata(dir) {
        Ok(md) => {
            if md.file_type().is_symlink() || !md.is_dir() {
                return Err(JournalError::PathRejected);
            }
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                fs::DirBuilder::new().mode(0o700).create(dir)?;
            }
            #[cfg(not(unix))]
            {
                fs::create_dir(dir)?;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
            }
            Ok(())
        }
        Err(_) => Err(JournalError::Io),
    }
}

// ─── prepare / install / commit / reconcile ─────────────────────────────────

/// Write the journal atomically (tmp + rename + file/dir fsync) BEFORE any
/// live mutation. Hashes bind actual stage bytes read here, not caller
/// claims. All derived paths are validated BEFORE anything is created or
/// copied; the stage dir is `CREATE_NEW` (an occupying path refuses).
pub fn prepare(mut spec: PrepareSpec, fx: &Fx) -> Result<Journal, JournalError> {
    gate_first_mutation(fx)?;
    uuid::Uuid::parse_str(&spec.generation).map_err(|_| JournalError::Corrupt)?;
    let canon = canonical_pair(&spec.roots)?;
    let tag = gen_tag(&spec.generation)?;
    // Canonicalize every caller path first: all later derivation, checks,
    // and stored journal paths use canonical form, so root-prefix symlinks
    // (e.g. /tmp) cannot desync lexical checks from reality.
    spec.dest_db = confine_under(&spec.dest_db, &spec.roots, &canon)?;
    spec.dest_keystore = confine_under(&spec.dest_keystore, &spec.roots, &canon)?;
    if let Some(ext) = &spec.dest_keystore_ext {
        let c = confine_under(ext, &spec.roots, &canon)?;
        spec.dest_keystore_ext = Some(c);
    }
    spec.stage_db_src = confine_under(&spec.stage_db_src, &spec.roots, &canon)?;
    if let Some(src) = &spec.stage_keystore_src {
        let c = confine_under(src, &spec.roots, &canon)?;
        spec.stage_keystore_src = Some(c);
    }
    // All stored and derived paths are canonical from here on: re-anchor
    // the root set so every later confine works in one string form.
    spec.roots = canon.clone();
    let dest_parent = spec
        .dest_db
        .parent()
        .ok_or(JournalError::PathRejected)?
        .to_path_buf();
    // Destinations share one directory; basenames are caller-plausible.
    for p in [&spec.dest_db, &spec.dest_keystore] {
        if p.parent().ok_or(JournalError::PathRejected)? != dest_parent {
            return Err(JournalError::PathRejected);
        }
        let n = p
            .file_name()
            .ok_or(JournalError::PathRejected)?
            .to_string_lossy()
            .into_owned();
        check_live_basename(&n)?;
    }
    if spec.dest_keystore == spec.dest_db {
        return Err(JournalError::PathRejected);
    }
    if let Some(ext) = &spec.dest_keystore_ext {
        if ext.parent().ok_or(JournalError::PathRejected)? != dest_parent {
            return Err(JournalError::PathRejected);
        }
    }
    // Stage sources must be existing regular files (symlinks already
    // rejected by confine).
    for p in [&spec.stage_db_src]
        .into_iter()
        .chain(spec.stage_keystore_src.as_ref())
    {
        if fs::symlink_metadata(p)
            .map(|m| !m.is_file())
            .unwrap_or(true)
        {
            return Err(JournalError::PathRejected);
        }
    }
    // Derive everything, then validate the derived shape before creating.
    // The stage dir is confined + created FIRST (CREATE_NEW) so the stage
    // files beneath it are always missing-direct-children when confined.
    let stage_dir = stage_dir_for(&spec.dest_db, &tag);
    confine_under(&stage_dir, &spec.roots, &canon)?;
    if fs::symlink_metadata(&stage_dir).is_ok() {
        // CREATE_NEW semantics: never adopt an existing directory.
        return Err(JournalError::Uncertain);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&stage_dir)?;
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&stage_dir, fs::Permissions::from_mode(0o700))?;
    }
    #[cfg(not(unix))]
    {
        fs::create_dir(&stage_dir)?;
    }
    let stage_db = stage_dir.join(STAGED_DB_NAME);
    let stage_ks = spec
        .stage_keystore_src
        .as_ref()
        .map(|_| stage_dir.join(STAGED_KS_NAME));
    confine_under(&stage_db, &spec.roots, &canon)?;
    if let Some(p) = &stage_ks {
        confine_under(p, &spec.roots, &canon)?;
    }
    // Fresh generations target absent paths: no old data may exist.
    if spec.mode == RestoreMode::Fresh {
        for p in [&spec.dest_db, &spec.dest_keystore]
            .into_iter()
            .chain(spec.dest_keystore_ext.as_ref())
        {
            if fs::symlink_metadata(p).is_ok() {
                return Err(JournalError::PathRejected);
            }
        }
    }
    // Stage dir already created (0700) above. Owned stage copies stream
    // through validated handles (create_new 0600).
    let stage_db_hash = stage_copy(&spec.stage_db_src, &stage_db, fx)?;
    let stage_keystore_hash = match (&spec.stage_keystore_src, &stage_ks) {
        (Some(src), Some(dst)) => Some(stage_copy(src, dst, fx)?),
        _ => None,
    };
    if spec.mode == RestoreMode::Fresh && stage_keystore_hash.is_none() {
        // Fresh needs a new keywrap staged (PLAN §7.1); the gate stays here
        // at prepare so install never proceeds without one.
        return Err(JournalError::Uncertain);
    }
    if spec.mode == RestoreMode::Existing && stage_keystore_hash.is_none() {
        // Existing restores verify the sealed local copy before COMMIT.
        return Err(JournalError::Uncertain);
    }
    // Capture the old live family AFTER close (caller fenced; WAL may
    // already be gone — absence is recorded, not an error).
    let old_db = hash_opt(&spec.dest_db)?;
    let old_keystore = hash_opt(&spec.dest_keystore)?;
    let old_keystore_ext = match &spec.dest_keystore_ext {
        Some(p) => hash_opt(p)?,
        None => None,
    };
    let old_wal = hash_opt(&sidecar(&spec.dest_db, "-wal"))?;
    let old_shm = hash_opt(&sidecar(&spec.dest_db, "-shm"))?;
    let j = Journal {
        version: JOURNAL_VERSION,
        mode: spec.mode,
        generation: spec.generation,
        dest_db: spec.dest_db.clone(),
        dest_keystore: spec.dest_keystore.clone(),
        dest_keystore_ext: spec.dest_keystore_ext.clone(),
        stage_dir: stage_dir.clone(),
        stage_db,
        stage_db_hash,
        stage_keystore: stage_ks,
        stage_keystore_hash,
        prev_db: push_suffix(&spec.dest_db, PREV_DB_SUFFIX),
        prev_keystore: push_suffix(&spec.dest_keystore, PREV_KS_SUFFIX),
        prev_keystore_ext: spec
            .dest_keystore_ext
            .as_ref()
            .map(|p| push_suffix(p, PREV_KS_SUFFIX)),
        old_db,
        old_keystore,
        old_keystore_ext,
        old_wal,
        old_shm,
        committed: false,
    };
    check_journal_paths(&j, &canon)?;
    persist_journal(&j, &canon, fx)?;
    // Stage files are caller-verified next (staged keywrap check); the
    // journal already binds their hashes so later swaps are detected.
    Ok(j)
}

/// Stream a stage source into a `create_new` 0600 destination, fsync the
/// file and the stage dir, and return the hash of the bytes written.
fn stage_copy(src: &Path, dst: &Path, fx: &Fx) -> Result<HashRef, JournalError> {
    let mut s = open_nofollow(src)?;
    #[cfg(unix)]
    let mut d = {
        use std::os::unix::fs::OpenOptionsExt;
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(dst)?
    };
    #[cfg(not(unix))]
    let mut d = OpenOptions::new().write(true).create_new(true).open(dst)?;
    let mut h = Sha256::new();
    let mut len = 0u64;
    let mut buf = [0u8; 65536];
    loop {
        let n: usize = s.read(&mut buf)?;
        if n == 0 {
            break;
        }
        d.write_all(&buf[..n])?;
        h.update(&buf[..n]);
        len += n as u64;
    }
    fsync_file(&d, fx)?;
    drop(d);
    let parent = dst.parent().ok_or(JournalError::PathRejected)?;
    fsync_dir(parent, fx)?;
    Ok(HashRef {
        sha256_hex: hex::encode(h.finalize()),
        len,
    })
}

fn persist_journal(j: &Journal, canon: &[PathBuf; 2], fx: &Fx) -> Result<(), JournalError> {
    let jp = journal_path_for(&j.dest_db);
    check_journal_paths(j, canon)?;
    confine_under(&jp, canon, canon)?;
    let bytes = serde_json::to_vec(j).map_err(|_| JournalError::Corrupt)?;
    let tmp = push_suffix(&jp, ".tmp");
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)?;
        f.write_all(&bytes)?;
        fsync_file(&f, fx)?;
    }
    let mut c = RenameCounter {
        n: 0,
        fx: Fx {
            fail_after_rename_at: fx.fail_after_rename_at,
            ..Default::default()
        },
    };
    rename_atomic(&tmp, &jp, &mut c)?;
    Ok(())
}

/// Load + validate the journal. Missing file maps to [`JournalError::Io`]
/// only for true I/O failures; a cleanly absent journal is reported by
/// [`reconcile`] as [`Outcome::NoJournal`] before load is attempted. Torn
/// JSON, unknown fields, bad generation, or any path outside the owned
/// family → [`JournalError`], never bootstrap.
pub fn load_journal(journal_path: &Path, roots: &[PathBuf]) -> Result<Journal, JournalError> {
    let canon = canonical_pair(&[roots[0].clone(), roots[1].clone()])?;
    let owned: [PathBuf; 2] = [roots[0].clone(), roots[1].clone()];
    // The caller may hand us the journal path in original or canonical
    // form (roots often contain symlinks like /tmp); accept either, then
    // work only in canonical form below.
    let journal_path = confine(journal_path, &owned).or_else(|_| confine(journal_path, &canon))?;
    let bytes = match fs::read(&journal_path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(JournalError::Uncertain);
        }
        Err(_) => return Err(JournalError::Io),
    };
    let j: Journal = serde_json::from_slice(&bytes).map_err(|_| JournalError::Corrupt)?;
    if j.version != JOURNAL_VERSION {
        return Err(JournalError::Corrupt);
    }
    uuid::Uuid::parse_str(&j.generation).map_err(|_| JournalError::Corrupt)?;
    if journal_path_for(&j.dest_db) != journal_path {
        return Err(JournalError::Corrupt);
    }
    check_journal_paths(&j, &canon)?;
    // Hashes in the journal must still match the stage bytes on disk. A
    // missing stage file is tolerated ONLY when the live destination
    // already carries those exact bytes (crash after stage→live move):
    // source-gone + dst-at-expected-hash is the idempotent-retry case.
    let live_db_h = hash_opt(&j.dest_db)?;
    if hash_opt(&j.stage_db)?.as_ref() != Some(&j.stage_db_hash)
        && (fs::symlink_metadata(&j.stage_db).is_ok()
            || live_db_h.as_ref() != Some(&j.stage_db_hash))
    {
        return Err(JournalError::HashMismatch);
    }
    let live_ks_h = hash_opt(&j.dest_keystore)?;
    match (&j.stage_keystore, &j.stage_keystore_hash) {
        (Some(p), Some(h)) => {
            if hash_opt(p)?.as_ref() != Some(h)
                && (fs::symlink_metadata(p).is_ok() || live_ks_h.as_ref() != Some(h))
            {
                return Err(JournalError::HashMismatch);
            }
        }
        (None, None) => {}
        _ => return Err(JournalError::Corrupt),
    }
    Ok(j)
}

fn live_matches(h: &Option<HashRef>, p: &Path) -> Result<bool, JournalError> {
    match (h, hash_opt(p)?) {
        (Some(a), Some(b)) => Ok(a == &b),
        (None, None) => Ok(true),
        _ => Ok(false),
    }
}

/// The ext fallback must track the old manifest exactly: present ⟺ old
/// present, with matching bytes. `None` ext with `None` old is the norm.
fn ext_matches_old(j: &Journal) -> Result<bool, JournalError> {
    match &j.dest_keystore_ext {
        Some(ext) => live_matches(&j.old_keystore_ext, ext),
        None => Ok(j.old_keystore_ext.is_none()),
    }
}

/// Move every present live-family member (DB, WAL, SHM, keystores) into the
/// per-generation quarantine dir. Unknown/new bytes are never overwritten
/// or removed; an occupied quarantine slot fails closed preserving both.
fn move_family_to_quarantine(
    j: &Journal,
    canon: &[PathBuf; 2],
    c: &mut RenameCounter,
) -> Result<(), JournalError> {
    let qgen = ensure_quarantine_gen(j, canon)?;
    let wal = sidecar(&j.dest_db, "-wal");
    let shm = sidecar(&j.dest_db, "-shm");
    let mut members = vec![&j.dest_db, &wal, &shm, &j.dest_keystore];
    if let Some(ext) = &j.dest_keystore_ext {
        members.push(ext);
    }
    for p in members {
        if fs::symlink_metadata(p).is_err() {
            continue;
        }
        confine_under(p, canon, canon)?;
        let name = p.file_name().ok_or(JournalError::PathRejected)?;
        move_noclobber(p, &qgen.join(name), c)?;
    }
    Ok(())
}

/// Verify prev copies against the old manifest, but only for peers that
/// actually need restoring (`need_*`). A needed peer requires prev present
/// with bytes equal to old; anything else (absent prev, mismatched bytes)
/// fails without touching live. Peers the live family already satisfies
/// are not gated on their prev slots.
fn verify_prev_needs(
    j: &Journal,
    need_db: bool,
    need_ks: bool,
    need_ext: bool,
) -> Result<(), JournalError> {
    for (prev, old, need) in [
        (&j.prev_db, &j.old_db, need_db),
        (&j.prev_keystore, &j.old_keystore, need_ks),
    ] {
        if !need {
            continue;
        }
        match (hash_opt(prev)?, old) {
            (Some(a), Some(b)) => {
                if &a != b {
                    return Err(JournalError::HashMismatch);
                }
            }
            _ => return Err(JournalError::Uncertain),
        }
    }
    if need_ext {
        match (&j.prev_keystore_ext, &j.old_keystore_ext) {
            (Some(prev), Some(old)) => match hash_opt(prev)? {
                Some(a) => {
                    if &a != old {
                        return Err(JournalError::HashMismatch);
                    }
                }
                None => return Err(JournalError::Uncertain),
            },
            _ => return Err(JournalError::Uncertain),
        }
    }
    Ok(())
}

fn restore_prev(j: &Journal, fx: &Fx) -> Result<(), JournalError> {
    // Caller guarantees prev hashes verified before calling.
    if let Some(old) = &j.old_db {
        copy_noclobber(&j.prev_db, &j.dest_db, old, fx)?;
    }
    if let Some(old) = &j.old_keystore {
        copy_noclobber(&j.prev_keystore, &j.dest_keystore, old, fx)?;
    }
    if let (Some(prev), Some(old)) = (&j.prev_keystore_ext, &j.old_keystore_ext) {
        let ext = j.dest_keystore_ext.as_ref().ok_or(JournalError::Corrupt)?;
        copy_noclobber(prev, ext, old, fx)?;
    }
    Ok(())
}

/// Snapshot a live peer into its prev slot (owned copy, never a delete).
/// Only bytes matching `expected` are copied; the slot must be absent or
/// already identical, never clobbered.
fn ensure_owned_copy(
    live: &Path,
    prev: &Path,
    expected: &HashRef,
    canon: &[PathBuf; 2],
    fx: &Fx,
) -> Result<(), JournalError> {
    confine_under(live, canon, canon)?;
    confine_under(prev, canon, canon)?;
    let cur = hash_opt(live)?;
    if cur.as_ref() != Some(expected) {
        return Err(JournalError::Uncertain);
    }
    copy_noclobber(live, prev, expected, fx)
}

/// Copy live → prev (preserving both), then install stage → live.
/// Existing never touches the live keywrap; fresh installs both files into
/// previously absent destinations.
/// Preconditions: existing requires live == old manifest; fresh requires
/// live absent-or-already-staged (never overwrite unknown bytes).
/// Pre-commit existing with staged bytes already live is NOT success — it
/// redirects to [`reconcile`] (rollback), deterministically.
pub fn install(journal_path: &Path, roots: &[PathBuf], fx: &Fx) -> Result<Outcome, JournalError> {
    gate_first_mutation(fx)?;
    let j = load_journal(journal_path, roots)?;
    if j.committed {
        return reconcile(journal_path, roots, fx);
    }
    let at_staged_db = live_matches(&Some(j.stage_db_hash.clone()), &j.dest_db)?;
    match j.mode {
        RestoreMode::Existing => {
            if at_staged_db {
                // Crash cut between install and COMMIT (or a manual stage
                // plant): pre-commit existing must roll back, never report
                // success. Same policy as reconcile, same function.
                return reconcile(journal_path, roots, fx);
            }
            if !live_matches(&j.old_db, &j.dest_db)?
                || !live_matches(&j.old_keystore, &j.dest_keystore)?
                || !ext_matches_old(&j)?
            {
                return Err(JournalError::Uncertain);
            }
            // Preserve the old generation first: copy (not rename) live →
            // prev, then verify the prev binds the old bytes.
            if let Some(old) = &j.old_db {
                copy_noclobber(&j.dest_db, &j.prev_db, old, fx)?;
            }
            if let Some(old) = &j.old_keystore {
                copy_noclobber(&j.dest_keystore, &j.prev_keystore, old, fx)?;
            }
            if let (Some(prev), Some(old)) = (&j.prev_keystore_ext, &j.old_keystore_ext) {
                let ext = j.dest_keystore_ext.as_ref().ok_or(JournalError::Corrupt)?;
                copy_noclobber(ext, prev, old, fx)?;
            }
            // Keywrap UNCHANGED by an existing restore — but the staged
            // sealed copy must exist and verify (PLAN §7.1/§7.4).
            if j.stage_keystore_hash.is_none() {
                return Err(JournalError::Uncertain);
            }
            // The only overwrite this module ever performs: live is proven
            // old above and its prev copy just verified.
            let mut c = RenameCounter {
                n: 0,
                fx: Fx {
                    fail_after_rename_at: fx.fail_after_rename_at,
                    ..Default::default()
                },
            };
            rename_atomic(&j.stage_db, &j.dest_db, &mut c)?;
            Ok(Outcome::Installed)
        }
        RestoreMode::Fresh => {
            let sk = j.stage_keystore.clone().ok_or(JournalError::Uncertain)?;
            if j.stage_keystore_hash.is_none() {
                return Err(JournalError::Uncertain);
            }
            // Fresh installs into absent destinations; already-staged is an
            // idempotent skip. Present-but-different is never overwritten.
            let db_done = live_matches(&Some(j.stage_db_hash.clone()), &j.dest_db)?;
            let ks_done = live_matches(
                &Some(j.stage_keystore_hash.clone().unwrap()),
                &j.dest_keystore,
            )?;
            if hash_opt(&j.dest_db)?.is_some() && !db_done {
                return Err(JournalError::Uncertain);
            }
            if hash_opt(&j.dest_keystore)?.is_some() && !ks_done {
                return Err(JournalError::Uncertain);
            }
            let mut c = RenameCounter {
                n: 0,
                fx: Fx {
                    fail_after_rename_at: fx.fail_after_rename_at,
                    ..Default::default()
                },
            };
            if !db_done {
                move_noclobber(&j.stage_db, &j.dest_db, &mut c)?;
            }
            if !ks_done {
                move_noclobber(&sk, &j.dest_keystore, &mut c)?;
            }
            Ok(Outcome::Installed)
        }
    }
}

/// COMMIT: fsynced `committed = true` written ONLY after the caller finished
/// all DB/keystore installs and verified them. Existing additionally binds
/// the UNCHANGED keywrap: live keystore must equal the old manifest AND the
/// staged sealed copy. After COMMIT, roll forward only.
pub fn mark_committed(
    journal_path: &Path,
    roots: &[PathBuf],
    fx: &Fx,
) -> Result<Journal, JournalError> {
    let mut j = load_journal(journal_path, roots)?;
    if !live_matches(&Some(j.stage_db_hash.clone()), &j.dest_db)? {
        return Err(JournalError::Uncertain);
    }
    match j.mode {
        RestoreMode::Existing => {
            if !live_matches(&j.old_keystore, &j.dest_keystore)? {
                return Err(JournalError::Uncertain);
            }
            if !ext_matches_old(&j)? {
                return Err(JournalError::Uncertain);
            }
            // The staged sealed copy must bind the same unchanged bytes.
            match (&j.stage_keystore_hash, &j.old_keystore) {
                (Some(staged), Some(old)) => {
                    if staged != old {
                        return Err(JournalError::Uncertain);
                    }
                }
                _ => return Err(JournalError::Uncertain),
            }
        }
        RestoreMode::Fresh => {
            if let Some(h) = &j.stage_keystore_hash {
                if !live_matches(&Some(h.clone()), &j.dest_keystore)? {
                    return Err(JournalError::Uncertain);
                }
            } else {
                return Err(JournalError::Uncertain);
            }
        }
    }
    j.committed = true;
    let canon = canonical_pair(&[roots[0].clone(), roots[1].clone()])?;
    persist_journal(&j, &canon, fx)?;
    Ok(j)
}

/// Startup reconciliation. Runs BEFORE any empty-proof/bootstrap. Presence +
/// expected-hash based, never phase-alone. See [`Outcome`]. Every mutation
/// phase below preserves unknown bytes (quarantine, never overwrite) and
/// maps state conflicts to [`Outcome::FailClosed`]; only hard I/O errors
/// propagate as `Err`.
pub fn reconcile(journal_path: &Path, roots: &[PathBuf], fx: &Fx) -> Result<Outcome, JournalError> {
    macro_rules! fc {
        ($e:expr) => {
            match $e {
                Ok(v) => v,
                Err(e) => return Ok(Outcome::FailClosed(e)),
            }
        };
    }
    if fs::symlink_metadata(journal_path).is_err() {
        return Ok(Outcome::NoJournal);
    }
    let j = match load_journal(journal_path, roots) {
        Err(e) => return Ok(Outcome::FailClosed(e)),
        Ok(j) => j,
    };
    let canon = match canonical_pair(&[roots[0].clone(), roots[1].clone()]) {
        Err(e) => return Ok(Outcome::FailClosed(e)),
        Ok(c) => c,
    };
    fc!(gate_first_mutation(fx));
    let live_db = fc!(hash_opt(&j.dest_db));
    let live_ks = fc!(hash_opt(&j.dest_keystore));
    let live_ext = match &j.dest_keystore_ext {
        Some(p) => fc!(hash_opt(p)),
        None => None,
    };
    let at_staged_db = live_db.as_ref() == Some(&j.stage_db_hash);
    let at_old_db = match (&j.old_db, &live_db) {
        (Some(a), Some(b)) => a == b,
        (None, None) => true,
        _ => false,
    };
    let ks_at_old = match (&j.old_keystore, &live_ks) {
        (Some(a), Some(b)) => a == b,
        (None, None) => true,
        _ => false,
    };
    let ext_at_old = match (&j.old_keystore_ext, &live_ext) {
        (Some(a), Some(b)) => a == b,
        (None, None) => true,
        _ => false,
    };
    // Source gone + destination at expected hash → already done, but ONLY
    // for committed journals (post-COMMIT installs) or fresh uncommitted
    // partials handled below. Pre-commit existing with staged bytes live is
    // NOT success — it must roll back, so it falls through deliberately.
    if at_staged_db && fs::symlink_metadata(&j.stage_db).is_err() && j.committed {
        return Ok(Outcome::RollForwardKeepPrev);
    }
    if j.committed {
        // Committed + installed bytes verified → roll forward, keep PREV.
        // Any mismatch after COMMIT is uncertain: preserve all, never roll
        // back silently.
        if !at_staged_db {
            return Ok(Outcome::FailClosed(JournalError::HashMismatch));
        }
        match j.mode {
            RestoreMode::Existing => {
                if !ks_at_old || !ext_at_old {
                    return Ok(Outcome::FailClosed(JournalError::HashMismatch));
                }
                match (&j.stage_keystore_hash, &j.old_keystore) {
                    (Some(staged), Some(old)) if staged == old => {}
                    _ => return Ok(Outcome::FailClosed(JournalError::HashMismatch)),
                }
            }
            RestoreMode::Fresh => {
                if let Some(h) = &j.stage_keystore_hash {
                    if fc!(live_matches(&Some(h.clone()), &j.dest_keystore)) {
                    } else {
                        return Ok(Outcome::FailClosed(JournalError::HashMismatch));
                    }
                } else {
                    return Ok(Outcome::FailClosed(JournalError::HashMismatch));
                }
            }
        }
        return Ok(Outcome::RollForwardKeepPrev);
    }
    // Uncommitted paths: live untouched (db + keystore + ext all at the old
    // manifest; fresh old manifests are all-None so absence counts) means
    // prepared-but-never-mutated → discard the owned stage only.
    if at_old_db && ks_at_old && ext_at_old {
        if fs::symlink_metadata(&j.stage_dir).is_ok() {
            fc!(fs::remove_dir_all(&j.stage_dir).map_err(JournalError::from));
            let parent = j.stage_dir.parent().ok_or(JournalError::PathRejected)?;
            fc!(confine_under(parent, &canon, &canon).map(|_| ()));
            fc!(fsync_dir(parent, fx));
        }
        return Ok(Outcome::DiscardStage);
    }
    match j.mode {
        RestoreMode::Existing => {
            // Unknown live keystore bytes (present, not old): quarantine the
            // whole family first even when the DB itself is still old.
            let ks_unknown = live_ks.is_some() && !ks_at_old;
            let ext_unknown = live_ext.is_some() && !ext_at_old;
            let db_new_or_staged = at_staged_db || (!at_old_db && live_db.is_some());
            if db_new_or_staged || ks_unknown || ext_unknown {
                // Rollback restores the whole family from prev (live is
                // quarantined away first), so every peer with an old
                // manifest needs a verified prev. Peers with no old data
                // (absent at prepare) restore nothing.
                fc!(verify_prev_needs(
                    &j,
                    j.old_db.is_some(),
                    j.old_keystore.is_some(),
                    j.old_keystore_ext.is_some()
                ));
                let mut c = RenameCounter {
                    n: 0,
                    fx: Fx {
                        fail_after_rename_at: fx.fail_after_rename_at,
                        ..Default::default()
                    },
                };
                fc!(move_family_to_quarantine(&j, &canon, &mut c));
                fc!(restore_prev(&j, fx));
                return Ok(Outcome::RollbackQuarantineThenRestore);
            }
            // Live MISSING (with a verified prev for the missing peers) →
            // restore prev. Peers already at old need no prev proof.
            let need_db = live_db.is_none() && j.old_db.is_some();
            let need_ks = live_ks.is_none() && j.old_keystore.is_some();
            let need_ext = live_ext.is_none() && j.old_keystore_ext.is_some();
            if need_db || need_ks || need_ext {
                fc!(verify_prev_needs(&j, need_db, need_ks, need_ext));
                fc!(restore_prev(&j, fx));
                return Ok(Outcome::RestorePrev);
            }
            // WAL/SHM-only split vs the old manifest with db+keystores at
            // old: existing pre-commit → quarantine the stale new-gen
            // sidecars, keep the verified live files.
            if at_old_db && ks_at_old && ext_at_old {
                for suf in ["-wal", "-shm"] {
                    let p = sidecar(&j.dest_db, suf);
                    let live = fc!(hash_opt(&p));
                    let old = if suf == "-wal" {
                        &j.old_wal
                    } else {
                        &j.old_shm
                    };
                    if live != *old && live.is_some() && old.is_none() {
                        let qgen = fc!(ensure_quarantine_gen(&j, &canon));
                        let name = match p.file_name() {
                            Some(n) => n,
                            None => return Ok(Outcome::FailClosed(JournalError::PathRejected)),
                        };
                        let mut c = RenameCounter {
                            n: 0,
                            fx: Fx {
                                fail_after_rename_at: fx.fail_after_rename_at,
                                ..Default::default()
                            },
                        };
                        fc!(move_noclobber(&p, &qgen.join(name), &mut c));
                    }
                }
                return Ok(Outcome::RollbackQuarantineThenRestore);
            }
            Ok(Outcome::FailClosed(JournalError::Uncertain))
        }
        RestoreMode::Fresh => {
            // Fresh partials roll FORWARD (new generation): complete the
            // missing peer from valid stage. The present peer is snapshotted
            // to an owned prev copy FIRST so a crash mid-completion never
            // loses the only copy. Present-but-unexpected bytes are never
            // overwritten → fail closed.
            let ks_at_staged = match (&j.stage_keystore_hash, &live_ks) {
                (Some(a), Some(b)) => a == b,
                (None, None) => true,
                _ => false,
            };
            if at_staged_db && !ks_at_staged {
                match (&j.stage_keystore, &j.stage_keystore_hash) {
                    (Some(sp), Some(_)) => {
                        if fs::symlink_metadata(sp).is_err() {
                            return Ok(Outcome::FailClosed(JournalError::Uncertain));
                        }
                        if live_ks.is_some() {
                            return Ok(Outcome::FailClosed(JournalError::Uncertain));
                        }
                        fc!(ensure_owned_copy(
                            &j.dest_db,
                            &j.prev_db,
                            &j.stage_db_hash,
                            &canon,
                            fx
                        ));
                        let mut c = RenameCounter {
                            n: 0,
                            fx: Fx {
                                fail_after_rename_at: fx.fail_after_rename_at,
                                ..Default::default()
                            },
                        };
                        fc!(move_noclobber(sp, &j.dest_keystore, &mut c));
                        let back = match load_journal(journal_path, roots) {
                            Err(e) => return Ok(Outcome::FailClosed(e)),
                            Ok(b) => b,
                        };
                        let h = match back.stage_keystore_hash {
                            Some(h) => h,
                            None => return Ok(Outcome::FailClosed(JournalError::Corrupt)),
                        };
                        if !fc!(live_matches(&Some(h), &back.dest_keystore)) {
                            return Ok(Outcome::FailClosed(JournalError::HashMismatch));
                        }
                        return Ok(Outcome::CompleteKeywrap);
                    }
                    _ => return Ok(Outcome::FailClosed(JournalError::Uncertain)),
                }
            }
            if ks_at_staged && !at_staged_db {
                if fs::symlink_metadata(&j.stage_db).is_err() {
                    // Stage DB gone but live key at staged: torn stage.
                    return Ok(Outcome::FailClosed(JournalError::Uncertain));
                }
                if live_db.is_some() {
                    // Unknown live DB bytes: never overwrite, never delete.
                    return Ok(Outcome::FailClosed(JournalError::Uncertain));
                }
                if let (Some(sk), Some(h)) = (&j.stage_keystore, &j.stage_keystore_hash) {
                    let _ = (sk, h);
                    fc!(ensure_owned_copy(
                        &j.dest_keystore,
                        &j.prev_keystore,
                        h,
                        &canon,
                        fx
                    ));
                }
                let mut c = RenameCounter {
                    n: 0,
                    fx: Fx {
                        fail_after_rename_at: fx.fail_after_rename_at,
                        ..Default::default()
                    },
                };
                fc!(move_noclobber(&j.stage_db, &j.dest_db, &mut c));
                return Ok(Outcome::CompleteDb);
            }
            if at_staged_db && ks_at_staged {
                return Ok(Outcome::AlreadyDone);
            }
            Ok(Outcome::FailClosed(JournalError::Uncertain))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    fn roots(base: &Path) -> [PathBuf; 2] {
        [base.join("a"), base.join("b")]
    }

    fn setup(base: &Path, mode: RestoreMode) -> (PrepareSpec, [PathBuf; 2]) {
        let r = roots(base);
        fs::create_dir_all(&r[0]).unwrap();
        fs::create_dir_all(&r[1]).unwrap();
        let live_db = r[0].join("live.db");
        let live_ks = r[0].join("live.ks");
        if mode == RestoreMode::Existing {
            // Existing generations have old data to preserve.
            fs::write(&live_db, b"old-db-bytes").unwrap();
            fs::write(&live_ks, b"old-ks-bytes").unwrap();
        }
        // Fresh generations must target absent paths (no old data).
        let stage_src = r[1].join("incoming.db");
        fs::write(&stage_src, b"new-db-bytes........").unwrap();
        let ks_src = if mode == RestoreMode::Fresh {
            let p = r[1].join("incoming.ks");
            fs::write(&p, b"new-ks-bytes........").unwrap();
            Some(p)
        } else {
            // Existing stages a sealed local copy for verification.
            let p = r[1].join("sealed.ks");
            fs::write(&p, b"old-ks-bytes").unwrap();
            Some(p)
        };
        let spec = PrepareSpec {
            mode,
            generation: "550e8400-e29b-41d4-a716-446655440000".into(),
            dest_db: live_db,
            dest_keystore: live_ks,
            dest_keystore_ext: None,
            roots: [r[0].clone(), r[1].clone()],
            stage_db_src: stage_src,
            stage_keystore_src: ks_src,
        };
        let rr = [r[0].clone(), r[1].clone()];
        (spec, rr)
    }

    fn jp(j: &Journal) -> PathBuf {
        journal_path_for(&j.dest_db)
    }

    fn qgen(j: &Journal) -> PathBuf {
        quarantine_base_for(&j.dest_db).join(gen_tag(&j.generation).unwrap())
    }

    #[test]
    fn prepare_persists_journal_with_real_hashes() {
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        let back = load_journal(&jp(&j), &r).unwrap();
        assert_eq!(back.stage_db_hash.len, b"new-db-bytes........".len() as u64);
        assert_eq!(back.old_db.unwrap().len, b"old-db-bytes".len() as u64);
        assert!(!back.committed);
        assert!(jp(&j).exists());
    }

    #[test]
    fn no_journal_is_explicit_not_success() {
        let t = tempfile::tempdir().unwrap();
        let r = roots(t.path());
        fs::create_dir_all(&r[0]).unwrap();
        fs::create_dir_all(&r[1]).unwrap();
        let missing = r[0].join("absent.db.restore-journal.json");
        assert_eq!(
            reconcile(&missing, &r, &Fx::default()).unwrap(),
            Outcome::NoJournal
        );
    }

    #[test]
    fn existing_untouched_discards_stage_only() {
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        let out = reconcile(&jp(&j), &r, &Fx::default()).unwrap();
        assert_eq!(out, Outcome::DiscardStage);
        assert_eq!(fs::read(&j.dest_db).unwrap(), b"old-db-bytes");
        assert!(!j.stage_dir.exists());
        assert!(jp(&j).exists()); // journal removal is the writer's job
    }

    #[test]
    fn existing_missing_live_restores_prev() {
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        // Simulate a committed-prev copy then live loss.
        fs::copy(&j.dest_db, &j.prev_db).unwrap();
        fs::remove_file(&j.dest_db).unwrap();
        let out = reconcile(&jp(&j), &r, &Fx::default()).unwrap();
        assert_eq!(out, Outcome::RestorePrev);
        assert_eq!(fs::read(&j.dest_db).unwrap(), b"old-db-bytes");
        assert!(j.prev_db.exists()); // prev kept, not auto-deleted
    }

    #[test]
    fn existing_new_live_quarantined_then_prev_restored() {
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        fs::copy(&j.dest_db, &j.prev_db).unwrap();
        fs::copy(&j.dest_keystore, &j.prev_keystore).unwrap();
        fs::write(&j.dest_db, b"attacker-new-bytes!").unwrap(); // unknown NEW live
        let out = reconcile(&jp(&j), &r, &Fx::default()).unwrap();
        assert_eq!(out, Outcome::RollbackQuarantineThenRestore);
        assert_eq!(fs::read(&j.dest_db).unwrap(), b"old-db-bytes");
        assert_eq!(fs::read(&j.dest_keystore).unwrap(), b"old-ks-bytes");
        assert_eq!(
            fs::read(qgen(&j).join("live.db")).unwrap(),
            b"attacker-new-bytes!"
        );
        assert!(j.prev_db.exists() && j.prev_keystore.exists()); // both preserved
    }

    #[test]
    fn existing_new_keystore_quarantined_db_and_key_restored() {
        // DB old, KEY new: the unknown keystore is quarantined, never paired
        // with the wrong DB; both old peers come back from verified prev.
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        fs::copy(&j.dest_db, &j.prev_db).unwrap();
        fs::copy(&j.dest_keystore, &j.prev_keystore).unwrap();
        fs::write(&j.dest_keystore, b"attacker-new-ks!!!").unwrap();
        let out = reconcile(&jp(&j), &r, &Fx::default()).unwrap();
        assert_eq!(out, Outcome::RollbackQuarantineThenRestore);
        assert_eq!(fs::read(&j.dest_db).unwrap(), b"old-db-bytes");
        assert_eq!(fs::read(&j.dest_keystore).unwrap(), b"old-ks-bytes");
        assert_eq!(
            fs::read(qgen(&j).join("live.ks")).unwrap(),
            b"attacker-new-ks!!!"
        );
        assert!(j.prev_keystore.exists());
    }

    #[test]
    fn existing_new_db_old_key_restored_together() {
        // DB new, KEY old: both quarantined/restored as a matched pair.
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        fs::copy(&j.dest_db, &j.prev_db).unwrap();
        fs::copy(&j.dest_keystore, &j.prev_keystore).unwrap();
        fs::write(&j.dest_db, b"new-db-unknown!!!!").unwrap();
        let out = reconcile(&jp(&j), &r, &Fx::default()).unwrap();
        assert_eq!(out, Outcome::RollbackQuarantineThenRestore);
        assert_eq!(fs::read(&j.dest_db).unwrap(), b"old-db-bytes");
        assert_eq!(fs::read(&j.dest_keystore).unwrap(), b"old-ks-bytes");
        assert_eq!(
            fs::read(qgen(&j).join("live.db")).unwrap(),
            b"new-db-unknown!!!!"
        );
        // Old keystore quarantined too (it rode along with the new DB).
        assert_eq!(fs::read(qgen(&j).join("live.ks")).unwrap(), b"old-ks-bytes");
    }

    #[test]
    fn existing_missing_keystore_restores_key_only() {
        // Split loss: DB at old, keystore gone → key comes back from prev.
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        fs::copy(&j.dest_keystore, &j.prev_keystore).unwrap();
        fs::remove_file(&j.dest_keystore).unwrap();
        let out = reconcile(&jp(&j), &r, &Fx::default()).unwrap();
        assert_eq!(out, Outcome::RestorePrev);
        assert_eq!(fs::read(&j.dest_db).unwrap(), b"old-db-bytes");
        assert_eq!(fs::read(&j.dest_keystore).unwrap(), b"old-ks-bytes");
    }

    #[test]
    fn unknown_live_never_overwritten_without_prev() {
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        fs::write(&j.dest_db, b"mystery-bytes-here").unwrap();
        let out = reconcile(&jp(&j), &r, &Fx::default()).unwrap();
        assert_eq!(out, Outcome::FailClosed(JournalError::Uncertain));
        assert_eq!(fs::read(&j.dest_db).unwrap(), b"mystery-bytes-here");
    }

    #[test]
    fn mismatched_keystore_blocks_commit_and_preserves_bytes() {
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        // Caller finished the DB install but the live keywrap drifted.
        fs::copy(&j.stage_db, &j.dest_db).unwrap();
        fs::write(&j.dest_keystore, b"drifted-ks-bytes!!").unwrap();
        let before_db = fs::read(&j.dest_db).unwrap();
        let before_ks = fs::read(&j.dest_keystore).unwrap();
        let err = mark_committed(&jp(&j), &r, &Fx::default()).unwrap_err();
        assert_eq!(err, JournalError::Uncertain);
        assert_eq!(fs::read(&j.dest_db).unwrap(), before_db);
        assert_eq!(fs::read(&j.dest_keystore).unwrap(), before_ks);
        assert!(!load_journal(&jp(&j), &r).unwrap().committed);
    }

    #[test]
    fn install_retry_after_crash_cut_rolls_back_via_reconcile() {
        // Crash between install's rename and COMMIT: a second install must
        // NOT report success — it redirects to reconcile (rollback).
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        let first = install(
            &jp(&j),
            &r,
            &Fx {
                fail_after_rename_at: Some(0),
                ..Default::default()
            },
        );
        assert_eq!(first.unwrap_err(), JournalError::FailPoint);
        assert_eq!(fs::read(&j.dest_db).unwrap(), b"new-db-bytes........");
        // Retry: pre-commit staged bytes live → rollback, never AlreadyDone.
        let retry = install(&jp(&j), &r, &Fx::default()).unwrap();
        assert_eq!(retry, Outcome::RollbackQuarantineThenRestore);
        assert_eq!(fs::read(&j.dest_db).unwrap(), b"old-db-bytes");
        assert_eq!(fs::read(&j.dest_keystore).unwrap(), b"old-ks-bytes");
        assert_eq!(
            fs::read(qgen(&j).join("live.db")).unwrap(),
            b"new-db-bytes........"
        );
        assert!(j.prev_db.exists() && j.prev_keystore.exists());
    }

    #[test]
    fn fresh_install_crash_cut_completes_forward_with_owned_copy() {
        // Real install (not a manual fs::rename) crashes after the DB move;
        // reconcile completes the keywrap and snapshots the owned copy.
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Fresh);
        let j = prepare(spec, &Fx::default()).unwrap();
        let cut = install(
            &jp(&j),
            &r,
            &Fx {
                fail_after_rename_at: Some(0),
                ..Default::default()
            },
        );
        assert_eq!(cut.unwrap_err(), JournalError::FailPoint);
        let out = reconcile(&jp(&j), &r, &Fx::default()).unwrap();
        assert_eq!(out, Outcome::CompleteKeywrap);
        assert_eq!(fs::read(&j.dest_db).unwrap(), b"new-db-bytes........");
        assert_eq!(fs::read(&j.dest_keystore).unwrap(), b"new-ks-bytes........");
        // The only copy mid-completion was snapshotted, not lost.
        assert_eq!(fs::read(&j.prev_db).unwrap(), b"new-db-bytes........");
        mark_committed(&jp(&j), &r, &Fx::default()).unwrap();
        assert_eq!(
            reconcile(&jp(&j), &r, &Fx::default()).unwrap(),
            Outcome::RollForwardKeepPrev
        );
    }

    #[test]
    fn fresh_unknown_live_bytes_fail_closed_never_overwritten() {
        // Fresh targets start empty; bytes appearing post-prepare with no
        // staged hash behind them are never installed over.
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Fresh);
        let j = prepare(spec, &Fx::default()).unwrap();
        fs::write(&j.dest_db, b"squatter-bytes!!!!").unwrap();
        let out = reconcile(&jp(&j), &r, &Fx::default()).unwrap();
        assert_eq!(out, Outcome::FailClosed(JournalError::Uncertain));
        assert_eq!(fs::read(&j.dest_db).unwrap(), b"squatter-bytes!!!!");
        assert!(!j.prev_db.exists()); // no invented old prev
    }

    #[test]
    fn fresh_prepare_refuses_existing_destinations() {
        let t = tempfile::tempdir().unwrap();
        let r = roots(t.path());
        fs::create_dir_all(&r[0]).unwrap();
        fs::create_dir_all(&r[1]).unwrap();
        let live_db = r[0].join("live.db");
        fs::write(&live_db, b"squatter").unwrap();
        let src = r[1].join("incoming.db");
        fs::write(&src, b"new").unwrap();
        let ks = r[1].join("incoming.ks");
        fs::write(&ks, b"newks").unwrap();
        let spec = PrepareSpec {
            mode: RestoreMode::Fresh,
            generation: "550e8400-e29b-41d4-a716-446655440000".into(),
            dest_db: live_db.clone(),
            dest_keystore: r[0].join("live.ks"),
            dest_keystore_ext: None,
            roots: [r[0].clone(), r[1].clone()],
            stage_db_src: src,
            stage_keystore_src: Some(ks),
        };
        assert_eq!(
            prepare(spec, &Fx::default()).unwrap_err(),
            JournalError::PathRejected
        );
        assert!(!live_db.with_extension("does-not-exist").exists());
    }

    #[test]
    fn committed_verified_rolls_forward_and_keeps_prev() {
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        fs::copy(&j.dest_db, &j.prev_db).unwrap();
        fs::copy(&j.dest_keystore, &j.prev_keystore).unwrap();
        fs::copy(&j.stage_db, &j.dest_db).unwrap(); // install done
        fs::remove_file(&j.stage_db).ok();
        mark_committed(&jp(&j), &r, &Fx::default()).unwrap();
        let out = reconcile(&jp(&j), &r, &Fx::default()).unwrap();
        assert_eq!(out, Outcome::RollForwardKeepPrev);
        assert_eq!(fs::read(&j.dest_db).unwrap(), b"new-db-bytes........");
        assert_eq!(fs::read(&j.dest_keystore).unwrap(), b"old-ks-bytes");
        assert!(j.prev_db.exists() && j.prev_keystore.exists()); // no prev auto-delete
        assert!(jp(&j).exists()); // no journal removal before verified gen
    }

    #[test]
    fn idempotent_retry_after_done_is_noop() {
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        fs::copy(&j.dest_db, &j.prev_db).unwrap();
        fs::copy(&j.dest_keystore, &j.prev_keystore).unwrap();
        fs::write(&j.dest_db, b"evil").unwrap();
        let o1 = reconcile(&jp(&j), &r, &Fx::default()).unwrap();
        assert_eq!(o1, Outcome::RollbackQuarantineThenRestore);
        let o2 = reconcile(&jp(&j), &r, &Fx::default()).unwrap();
        assert_eq!(o2, Outcome::DiscardStage); // live back at old → stage discard
        assert_eq!(fs::read(&j.dest_db).unwrap(), b"old-db-bytes");
    }

    #[test]
    fn corrupt_and_torn_journals_fail_closed() {
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        let live_before = fs::read(&j.dest_db).unwrap();
        fs::write(jp(&j), b"{not json").unwrap();
        assert_eq!(
            reconcile(&jp(&j), &r, &Fx::default()).unwrap(),
            Outcome::FailClosed(JournalError::Corrupt)
        );
        assert_eq!(fs::read(&j.dest_db).unwrap(), live_before);
        // Torn: valid prefix truncated mid-write.
        let good = serde_json::to_vec(&load_journal(&jp(&j), &r).unwrap_or_else(|_| {
            // reload from a fresh prepare to get valid bytes
            prepare(
                PrepareSpec {
                    mode: RestoreMode::Existing,
                    generation: "550e8400-e29b-41d4-a716-446655440001".into(),
                    dest_db: r[0].join("other.db"),
                    dest_keystore: r[0].join("other.ks"),
                    dest_keystore_ext: None,
                    roots: r.clone(),
                    stage_db_src: {
                        let p = r[1].join("incoming2.db");
                        fs::write(&p, b"new-db-bytes........").unwrap();
                        p
                    },
                    stage_keystore_src: {
                        let p = r[1].join("sealed2.ks");
                        fs::write(&p, b"old-ks-bytes").unwrap();
                        Some(p)
                    },
                },
                &Fx::default(),
            )
            .unwrap()
        }))
        .unwrap();
        fs::write(jp(&j), &good[..good.len() / 2]).unwrap();
        assert_eq!(
            reconcile(&jp(&j), &r, &Fx::default()).unwrap(),
            Outcome::FailClosed(JournalError::Corrupt)
        );
        assert_eq!(fs::read(&j.dest_db).unwrap(), live_before);
    }

    #[test]
    fn staged_hash_mismatch_fails_closed() {
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        fs::write(&j.stage_db, b"swapped-stage-bytes").unwrap(); // post-prepare swap
        assert_eq!(
            reconcile(&jp(&j), &r, &Fx::default()).unwrap(),
            Outcome::FailClosed(JournalError::HashMismatch)
        );
        assert_eq!(fs::read(&j.dest_db).unwrap(), b"old-db-bytes");
    }

    #[test]
    fn symlink_and_traversal_paths_rejected() {
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        // Symlink stage: prepare must refuse it outright.
        #[cfg(unix)]
        let link = r[1].join("link.db");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&j.stage_db, &link).unwrap();
        #[cfg(unix)]
        {
            let bad = PrepareSpec {
                mode: RestoreMode::Existing,
                generation: "550e8400-e29b-41d4-a716-446655440000".into(),
                dest_db: r[0].join("other.db"),
                dest_keystore: r[0].join("other.ks"),
                dest_keystore_ext: None,
                roots: r.clone(),
                stage_db_src: link,
                stage_keystore_src: None,
            };
            assert_eq!(
                prepare(bad, &Fx::default()).unwrap_err(),
                JournalError::PathRejected
            );
        }
        // Traversal: dest outside both roots.
        let bad = PrepareSpec {
            mode: RestoreMode::Existing,
            generation: "550e8400-e29b-41d4-a716-446655440000".into(),
            dest_db: PathBuf::from("/tmp/evil.db"),
            dest_keystore: PathBuf::from("/tmp/evil.ks"),
            dest_keystore_ext: None,
            roots: r.clone(),
            stage_db_src: j.stage_db.clone(),
            stage_keystore_src: None,
        };
        assert_eq!(
            prepare(bad, &Fx::default()).unwrap_err(),
            JournalError::PathRejected
        );
        // Tampered journal pointing at an unrelated absolute path: the
        // exact-derivation check fires first (the stored shape cannot
        // match), which is equally fail-closed — no live byte moves.
        let mut tampered: Journal = load_journal(&jp(&j), &r).unwrap();
        tampered.stage_db = PathBuf::from("/tmp/evil.db");
        let bytes = serde_json::to_vec(&tampered).unwrap();
        fs::write(jp(&j), bytes).unwrap();
        assert!(matches!(
            reconcile(&jp(&j), &r, &Fx::default()).unwrap(),
            Outcome::FailClosed(_)
        ));
        // Shape-consistent but off-roots keystore pair: derivation passes,
        // containment refuses. Restore the journal first (valid shape).
        let j2 = prepare(
            PrepareSpec {
                mode: RestoreMode::Existing,
                generation: "550e8400-e29b-41d4-a716-446655440001".into(),
                dest_db: r[0].join("other2.db"),
                dest_keystore: r[0].join("other2.ks"),
                dest_keystore_ext: None,
                roots: r.clone(),
                stage_db_src: {
                    let p = r[1].join("incoming3.db");
                    fs::write(&p, b"new-db-bytes........").unwrap();
                    p
                },
                stage_keystore_src: {
                    let p = r[1].join("sealed3.ks");
                    fs::write(&p, b"old-ks-bytes").unwrap();
                    Some(p)
                },
            },
            &Fx::default(),
        )
        .unwrap();
        let mut tampered2: Journal = load_journal(&jp(&j2), &r).unwrap();
        tampered2.dest_keystore = PathBuf::from("/tmp/evil.ks");
        tampered2.prev_keystore = PathBuf::from("/tmp/evil.ks.prev.ks");
        let bytes2 = serde_json::to_vec(&tampered2).unwrap();
        fs::write(jp(&j2), bytes2).unwrap();
        assert_eq!(
            reconcile(&jp(&j2), &r, &Fx::default()).unwrap(),
            Outcome::FailClosed(JournalError::PathRejected)
        );
    }

    #[test]
    fn root_dotdot_escape_rejected_before_io() {
        // Lexical `/root/../evil` starts_with the root but must be rejected
        // outright — never normalized, never touched on disk.
        let t = tempfile::tempdir().unwrap();
        let r = roots(t.path());
        fs::create_dir_all(&r[0]).unwrap();
        fs::create_dir_all(&r[1]).unwrap();
        let evil = r[0].join("../escape.db");
        let src = r[1].join("incoming.db");
        fs::write(&src, b"data").unwrap();
        let spec = PrepareSpec {
            mode: RestoreMode::Fresh,
            generation: "550e8400-e29b-41d4-a716-446655440000".into(),
            dest_db: evil,
            dest_keystore: r[0].join("escape.ks"),
            dest_keystore_ext: None,
            roots: [r[0].clone(), r[1].clone()],
            stage_db_src: src,
            stage_keystore_src: None,
        };
        assert_eq!(
            prepare(spec, &Fx::default()).unwrap_err(),
            JournalError::PathRejected
        );
        assert!(!t.path().join("escape.db").exists());
    }

    #[test]
    fn nested_parent_symlink_rejected() {
        // dest under a symlinked directory: the ancestor is not a real dir.
        let t = tempfile::tempdir().unwrap();
        let r = roots(t.path());
        fs::create_dir_all(&r[0]).unwrap();
        fs::create_dir_all(&r[1]).unwrap();
        let real = r[0].join("realdir");
        fs::create_dir_all(&real).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&real, r[0].join("linkdir")).unwrap();
        #[cfg(unix)]
        {
            let src = r[1].join("incoming.db");
            fs::write(&src, b"data").unwrap();
            let spec = PrepareSpec {
                mode: RestoreMode::Fresh,
                generation: "550e8400-e29b-41d4-a716-446655440000".into(),
                dest_db: r[0].join("linkdir/evil.db"),
                dest_keystore: r[0].join("escape.ks"),
                dest_keystore_ext: None,
                roots: [r[0].clone(), r[1].clone()],
                stage_db_src: src,
                stage_keystore_src: None,
            };
            assert_eq!(
                prepare(spec, &Fx::default()).unwrap_err(),
                JournalError::PathRejected
            );
        }
    }

    #[test]
    fn similar_prefix_root_names_rejected() {
        // `/t/a-backup/x.db` is not under root `/t/a`: starts_with on
        // components (not bytes) must decide.
        let t = tempfile::tempdir().unwrap();
        let r = roots(t.path());
        fs::create_dir_all(&r[0]).unwrap();
        fs::create_dir_all(&r[1]).unwrap();
        let sibling = t.path().join("a-backup");
        fs::create_dir_all(&sibling).unwrap();
        let src = r[1].join("incoming.db");
        fs::write(&src, b"data").unwrap();
        let spec = PrepareSpec {
            mode: RestoreMode::Fresh,
            generation: "550e8400-e29b-41d4-a716-446655440000".into(),
            dest_db: sibling.join("x.db"),
            dest_keystore: sibling.join("x.ks"),
            dest_keystore_ext: None,
            roots: [r[0].clone(), r[1].clone()],
            stage_db_src: src,
            stage_keystore_src: None,
        };
        assert_eq!(
            prepare(spec, &Fx::default()).unwrap_err(),
            JournalError::PathRejected
        );
    }

    #[test]
    fn nul_byte_paths_rejected() {
        let t = tempfile::tempdir().unwrap();
        let r = roots(t.path());
        fs::create_dir_all(&r[0]).unwrap();
        fs::create_dir_all(&r[1]).unwrap();
        let src = r[1].join("incoming.db");
        fs::write(&src, b"data").unwrap();
        let bad = PathBuf::from(format!("{}/\0evil.db", r[0].to_string_lossy()));
        let spec = PrepareSpec {
            mode: RestoreMode::Fresh,
            generation: "550e8400-e29b-41d4-a716-446655440000".into(),
            dest_db: bad,
            dest_keystore: r[0].join("x.ks"),
            dest_keystore_ext: None,
            roots: [r[0].clone(), r[1].clone()],
            stage_db_src: src,
            stage_keystore_src: None,
        };
        assert_eq!(
            prepare(spec, &Fx::default()).unwrap_err(),
            JournalError::PathRejected
        );
    }

    #[test]
    fn stage_dir_must_be_create_new() {
        // A planted stage dir (even empty) is never adopted.
        let t = tempfile::tempdir().unwrap();
        let (spec, _r) = setup(t.path(), RestoreMode::Existing);
        let tag = gen_tag(&spec.generation).unwrap();
        let planted = stage_dir_for(&spec.dest_db, &tag);
        fs::create_dir_all(&planted).unwrap();
        let sentinel = planted.join("planted.txt");
        fs::write(&sentinel, b"planted").unwrap();
        assert_eq!(
            prepare(spec, &Fx::default()).unwrap_err(),
            JournalError::Uncertain
        );
        assert_eq!(fs::read(&sentinel).unwrap(), b"planted");
    }

    #[test]
    fn quarantine_symlink_fails_closed_preserving_all() {
        // A symlinked quarantine base is refused; unknown live + occupied
        // plant both survive untouched.
        let t = tempfile::tempdir().unwrap();
        let (spec, _r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        fs::copy(&j.dest_db, &j.prev_db).unwrap();
        fs::copy(&j.dest_keystore, &j.prev_keystore).unwrap();
        fs::write(&j.dest_db, b"new-live-bytes!!!!").unwrap();
        #[cfg(unix)]
        {
            let target = _r[1].join("qtarget");
            fs::create_dir_all(&target).unwrap();
            std::os::unix::fs::symlink(&target, quarantine_base_for(&j.dest_db)).unwrap();
            let out = reconcile(&jp(&j), &_r, &Fx::default()).unwrap();
            assert_eq!(out, Outcome::FailClosed(JournalError::PathRejected));
            assert_eq!(fs::read(&j.dest_db).unwrap(), b"new-live-bytes!!!!");
            assert_eq!(fs::read(&j.prev_db).unwrap(), b"old-db-bytes");
        }
    }

    #[test]
    fn occupied_quarantine_slot_fails_closed_preserving_both() {
        // A foreign file already occupying the quarantine slot is never
        // overwritten; live unknown bytes are never removed either.
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        fs::copy(&j.dest_db, &j.prev_db).unwrap();
        fs::copy(&j.dest_keystore, &j.prev_keystore).unwrap();
        fs::write(&j.dest_db, b"new-live-bytes!!!!").unwrap();
        let qg = qgen(&j);
        fs::create_dir_all(&qg).unwrap();
        fs::write(qg.join("live.db"), b"occupied-foreign").unwrap();
        let out = reconcile(&jp(&j), &r, &Fx::default()).unwrap();
        assert_eq!(out, Outcome::FailClosed(JournalError::Uncertain));
        assert_eq!(fs::read(qg.join("live.db")).unwrap(), b"occupied-foreign");
        assert_eq!(fs::read(&j.dest_db).unwrap(), b"new-live-bytes!!!!");
        assert_eq!(fs::read(&j.prev_db).unwrap(), b"old-db-bytes");
    }

    #[test]
    fn fail_before_first_mutation_plants_nothing() {
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        let fx = Fx {
            fail_before_first_mutation: true,
            ..Default::default()
        };
        assert_eq!(
            install(&jp(&j), &r, &fx).unwrap_err(),
            JournalError::FailPoint
        );
        assert!(!j.prev_db.exists() && !j.prev_keystore.exists());
        assert_eq!(fs::read(&j.dest_db).unwrap(), b"old-db-bytes");
        assert_eq!(
            reconcile(&jp(&j), &r, &fx).unwrap(),
            Outcome::FailClosed(JournalError::FailPoint)
        );
        assert_eq!(fs::read(&j.dest_db).unwrap(), b"old-db-bytes");
    }

    #[cfg(unix)]
    #[test]
    fn stage_and_quarantine_modes_are_owner_only() {
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        assert_eq!(
            fs::metadata(&j.stage_dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(&j.stage_db).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::copy(&j.dest_db, &j.prev_db).unwrap();
        fs::copy(&j.dest_keystore, &j.prev_keystore).unwrap();
        fs::write(&j.dest_db, b"new-live-bytes!!!!").unwrap();
        assert_eq!(
            reconcile(&jp(&j), &r, &Fx::default()).unwrap(),
            Outcome::RollbackQuarantineThenRestore
        );
        let qg = qgen(&j);
        assert_eq!(
            fs::metadata(&qg).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(qg.join("live.db"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }

    #[test]
    fn crash_after_rename_still_meets_contract() {
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        fs::copy(&j.dest_db, &j.prev_db).unwrap();
        fs::copy(&j.dest_keystore, &j.prev_keystore).unwrap();
        fs::write(&j.dest_db, b"new-live-crash-test").unwrap();
        // Crash after the first quarantine rename, before restore.
        let fx = Fx {
            fail_after_rename_at: Some(0),
            ..Default::default()
        };
        let o1 =
            reconcile(&jp(&j), &r, &fx).unwrap_or(Outcome::FailClosed(JournalError::FailPoint));
        assert!(matches!(
            o1,
            Outcome::FailClosed(JournalError::FailPoint) | Outcome::RollbackQuarantineThenRestore
        ));
        // Restart clean: old fully restored (quarantine holds the new bytes)
        // or fail-closed — never unknown bytes at live, never silent loss.
        let o2 = reconcile(&jp(&j), &r, &Fx::default()).unwrap();
        assert!(matches!(
            o2,
            Outcome::RestorePrev | Outcome::RollbackQuarantineThenRestore | Outcome::DiscardStage
        ));
        let live = fs::read(&j.dest_db).unwrap();
        assert!(live == b"old-db-bytes" || live == b"new-live-crash-test");
        assert!(j.prev_db.exists());
    }

    #[test]
    fn dir_fsync_failure_preserves_all() {
        let t = tempfile::tempdir().unwrap();
        let (spec, r) = setup(t.path(), RestoreMode::Existing);
        let j = prepare(spec, &Fx::default()).unwrap();
        let fx = Fx {
            fail_before_dir_fsync: true,
            ..Default::default()
        };
        let out =
            reconcile(&jp(&j), &r, &fx).unwrap_or(Outcome::FailClosed(JournalError::FailPoint));
        assert!(matches!(out, Outcome::FailClosed(_)));
        assert_eq!(fs::read(&j.dest_db).unwrap(), b"old-db-bytes");
    }
}
