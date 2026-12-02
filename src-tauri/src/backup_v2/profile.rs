//! Profile inventory: metadata-only census of app-owned derived/legacy
//! families under BOTH approved roots (PLAN §6).
//!
//! Never deletes, never moves, never reads secrets: records path, kind,
//! length, and sha256 for each owned file found. Runs before any
//! empty-proof; journal recovery ordering is the caller's job.
//!
//! Owned families recognised (top level of each root, plus one level inside
//! the restore stage/quarantine dirs):
//! live DB + `-wal`/`-shm`/`-journal` sidecars, canonical `.keystore` and
//! opaque `<db>.<ks_ext>` sidecars, `<db>.restore-journal.json`, stage dir
//! children, prev/bak copies, quarantine children, legacy
//! `paintkiduakan.db*` + `*.keystore` names, the `pkb_cache_v2` decoy, and
//! `paintkiduakan-<uuid>.pkb2` generation archives (canonical lowercase
//! hyphenated UUID only). Anything else is ignored.
//!
//! Path rules mirror the journal: anchors must be absolute, NUL/`..`-free,
//! under a canonical approved root, with real-directory ancestors. Stage
//! and quarantine dirs that are symlinks are skipped, never followed.

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::journal::{canonical_pair, confine};

/// One inventoried file. Metadata only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub kind: EntryKind,
    pub len: u64,
    pub sha256_hex: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    LiveDb,
    DbWal,
    DbShm,
    DbSqliteJournal,
    Keystore,
    RestoreJournal,
    StageFile,
    PrevCopy,
    BakCopy,
    Quarantined,
    LegacyDb,
    LegacyKeystore,
    Decoy,
    Archive,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    Io,
    PathRejected,
}

impl std::fmt::Display for ProfileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProfileError::Io => write!(f, "profile io error"),
            ProfileError::PathRejected => write!(f, "profile path rejected"),
        }
    }
}

impl From<std::io::Error> for ProfileError {
    fn from(_: std::io::Error) -> Self {
        ProfileError::Io
    }
}

fn hash_of(p: &Path) -> Result<(u64, String), ProfileError> {
    use std::io::Read;
    let mut f = fs::File::open(p)?;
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
    Ok((len, hex::encode(h.finalize())))
}

/// A directory that exists, is not a symlink, and may be listed.
fn is_followable_dir(p: &Path) -> bool {
    fs::symlink_metadata(p)
        .map(|m| !m.file_type().is_symlink() && m.is_dir())
        .unwrap_or(false)
}

fn push(p: &mut Vec<Entry>, path: PathBuf, kind: EntryKind) -> Result<(), ProfileError> {
    let md = fs::symlink_metadata(&path)?;
    if md.file_type().is_symlink() || !md.is_file() {
        return Ok(()); // symlinks / dirs never inventoried as files
    }
    let (len, sha256_hex) = hash_of(&path)?;
    p.push(Entry {
        path,
        kind,
        len,
        sha256_hex,
    });
    Ok(())
}

fn is_canonical_generation(s: &str) -> bool {
    // Canonical lowercase hyphenated UUID only: rejects braced, URN, upper-
    // case, and non-hyphenated spellings the codec normalizes elsewhere.
    match uuid::Uuid::parse_str(s) {
        Ok(u) => u.hyphenated().to_string() == s,
        Err(_) => false,
    }
}

fn classify_top(name: &str) -> Option<EntryKind> {
    if name == "pkb_cache_v2" {
        return Some(EntryKind::Decoy);
    }
    if name.starts_with("paintkiduakan-") && name.ends_with(".pkb2") {
        let gen = name
            .strip_prefix("paintkiduakan-")
            .and_then(|s| s.strip_suffix(".pkb2"))
            .unwrap_or("");
        if is_canonical_generation(gen) {
            return Some(EntryKind::Archive);
        }
        return None;
    }
    if name == "paintkiduakan.db.keystore" || name == "paintkiduakan.keystore" {
        return Some(EntryKind::LegacyKeystore);
    }
    if name == "paintkiduakan.db" || name.starts_with("paintkiduakan.db.") {
        return Some(EntryKind::LegacyDb);
    }
    None
}

/// Enumerate owned families anchored at the known live DB + keystore paths,
/// plus root-wide legacy/decoy/archive sweeps. `roots` are the two approved
/// app-data roots; anything outside them is never touched.
pub fn inventory(
    roots: [&Path; 2],
    live_db: &Path,
    live_keystore: &Path,
    live_keystore_ext: Option<&Path>,
) -> Result<Vec<Entry>, ProfileError> {
    let mut check: Vec<&Path> = vec![live_db, live_keystore];
    if let Some(k) = live_keystore_ext {
        check.push(k);
    }
    // Anchors: confine under the caller's roots (traversal, symlink
    // ancestors), then require the canonical result under a canonical
    // root. Canonical form is used for all later FS work.
    let orig: [PathBuf; 2] = [roots[0].to_path_buf(), roots[1].to_path_buf()];
    let canon = canonical_pair(&orig).map_err(|_| ProfileError::PathRejected)?;
    for p in check {
        let c = confine(p, &orig).map_err(|_| ProfileError::PathRejected)?;
        if !canon.iter().any(|r| c.starts_with(r)) {
            return Err(ProfileError::PathRejected);
        }
    }
    let mut out = Vec::new();
    // Anchored live family (presence recorded; absence is not an error).
    let anchored: Vec<(&Path, EntryKind)> = {
        let mut v = vec![
            (live_db, EntryKind::LiveDb),
            (live_keystore, EntryKind::Keystore),
        ];
        if let Some(k) = live_keystore_ext {
            v.push((k, EntryKind::Keystore));
        }
        v
    };
    for (p, k) in anchored {
        if fs::symlink_metadata(p).is_ok() {
            push(&mut out, p.to_path_buf(), k)?;
        }
    }
    for (suf, kind) in [
        ("-wal", EntryKind::DbWal),
        ("-shm", EntryKind::DbShm),
        ("-journal", EntryKind::DbSqliteJournal),
    ] {
        let mut s = live_db.as_os_str().to_owned();
        s.push(suf);
        let p = PathBuf::from(s);
        if fs::symlink_metadata(&p).is_ok() {
            push(&mut out, p, kind)?;
        }
    }
    for (suf, kind) in [
        (".restore-journal.json", EntryKind::RestoreJournal),
        (".prev", EntryKind::PrevCopy),
        (".prev.ks", EntryKind::PrevCopy),
        (".bak", EntryKind::BakCopy),
        (".bak.ks", EntryKind::BakCopy),
    ] {
        let mut s = live_db.as_os_str().to_owned();
        s.push(suf);
        let p = PathBuf::from(s);
        if fs::symlink_metadata(&p).is_ok() {
            push(&mut out, p, kind)?;
        }
        let mut ks = live_keystore.as_os_str().to_owned();
        ks.push(suf);
        let kp = PathBuf::from(ks);
        if fs::symlink_metadata(&kp).is_ok() {
            push(&mut out, kp, kind)?;
        }
    }
    // Stage + quarantine contents. Stage dirs carry a per-generation tag
    // (`<db>.restore-stage-<tag>`), matched by exact prefix here; the
    // journal owns exact names. Quarantine holds per-generation subdirs —
    // both levels are listed. Symlinked dirs are skipped, never followed.
    let db_file = live_db
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stage_prefix = format!("{db_file}{}-", super::journal::STAGE_SUFFIX);
    let parent = live_db.parent().unwrap_or(Path::new("/")).to_path_buf();
    // Collect (directory, list-direct-children-as-entries) targets.
    let mut scan: Vec<(PathBuf, EntryKind)> = Vec::new();
    if let Ok(rd) = fs::read_dir(&parent) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.starts_with(&parent) {
                continue;
            }
            let n = match p.file_name() {
                Some(n) => n.to_string_lossy().into_owned(),
                None => continue,
            };
            if n.starts_with(&stage_prefix) {
                scan.push((p, EntryKind::StageFile));
            }
        }
    }
    {
        let mut s = live_db.as_os_str().to_owned();
        s.push(super::journal::QUARANTINE_SUFFIX);
        scan.push((PathBuf::from(s), EntryKind::Quarantined));
    }
    // Quarantine grandchildren: one level below the quarantine base.
    let mut gen_dirs: Vec<PathBuf> = Vec::new();
    for (dir, kind) in &scan {
        if *kind != EntryKind::Quarantined {
            continue;
        }
        if is_followable_dir(dir) {
            if let Ok(rd) = fs::read_dir(dir) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.starts_with(dir) && is_followable_dir(&p) {
                        gen_dirs.push(p);
                    }
                }
            }
        }
    }
    for g in gen_dirs {
        scan.push((g, EntryKind::Quarantined));
    }
    for (dir, kind) in scan {
        if !is_followable_dir(&dir) {
            continue;
        }
        if let Ok(rd) = fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                // Constrain: children must stay under the owned dir.
                if !p.starts_with(&dir) {
                    continue;
                }
                push(&mut out, p, kind)?;
            }
        }
    }
    // Root-wide sweep for legacy / decoy / generation archives only; never
    // a home-directory scan, never recursive, never deletes.
    for root in roots {
        let rd = match fs::read_dir(root) {
            Ok(rd) => rd,
            Err(_) => continue,
        };
        for e in rd.flatten() {
            let p = e.path();
            if !p.starts_with(root) {
                continue;
            }
            let name = match p.file_name() {
                Some(n) => n.to_string_lossy().into_owned(),
                None => continue,
            };
            if let Some(kind) = classify_top(&name) {
                if !out.iter().any(|en| en.path == p) {
                    push(&mut out, p, kind)?;
                }
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn anchor(t: &tempfile::TempDir) -> (PathBuf, PathBuf, [PathBuf; 2]) {
        let a = t.path().join("a");
        let b = t.path().join("b");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        (a.clone(), b.clone(), [a, b])
    }

    #[test]
    fn enumerates_both_roots_and_ignores_outside() {
        let t = tempfile::tempdir().unwrap();
        let (a, b, _) = anchor(&t);
        let live_db = a.join("live.db");
        let live_ks = a.join("live.ks");
        fs::write(&live_db, b"db").unwrap();
        fs::write(&live_ks, b"ks").unwrap();
        fs::write(a.join("live.db-wal"), b"wal").unwrap();
        // Decoy inside roots is found; identical name outside is untouched.
        fs::write(b.join("pkb_cache_v2"), b"decoy").unwrap();
        let outside = t.path().join("elsewhere");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("pkb_cache_v2"), b"decoy").unwrap();
        let gen = "550e8400-e29b-41d4-a716-446655440000";
        fs::write(b.join(format!("paintkiduakan-{gen}.pkb2")), b"arc").unwrap();
        fs::write(a.join("paintkiduakan.db"), b"legacy").unwrap();
        fs::write(a.join("paintkiduakan.db.keystore"), b"legacyks").unwrap();

        let roots = [&a as &Path, &b as &Path];
        let entries = inventory(roots, &live_db, &live_ks, None).unwrap();
        let kinds: Vec<EntryKind> = entries.iter().map(|e| e.kind).collect();
        assert!(kinds.contains(&EntryKind::LiveDb));
        assert!(kinds.contains(&EntryKind::Keystore));
        assert!(kinds.contains(&EntryKind::DbWal));
        assert!(kinds.contains(&EntryKind::Decoy));
        assert!(kinds.contains(&EntryKind::Archive));
        assert!(kinds.contains(&EntryKind::LegacyDb));
        assert!(kinds.contains(&EntryKind::LegacyKeystore));
        assert!(!entries.iter().any(|e| e.path.starts_with(&outside)));
        // Metadata-only: every file still on disk with real bytes hashed.
        for e in &entries {
            assert!(e.path.exists());
            assert!(e.len > 0);
            assert_eq!(e.sha256_hex.len(), 64);
        }
    }

    #[test]
    fn stage_prev_quarantine_and_journal_inventoried() {
        let t = tempfile::tempdir().unwrap();
        let (a, b, _) = anchor(&t);
        let live_db = a.join("live.db");
        let live_ks = a.join("live.ks");
        fs::write(&live_db, b"db").unwrap();
        fs::write(&live_ks, b"ks").unwrap();
        let mut s = live_db.as_os_str().to_owned();
        s.push(".restore-stage-550e8400");
        let stage = PathBuf::from(s);
        fs::create_dir_all(&stage).unwrap();
        fs::write(stage.join("staged.db"), b"staged").unwrap();
        let mut q = live_db.as_os_str().to_owned();
        q.push(".quarantine");
        let qdir = PathBuf::from(q);
        let qgen = qdir.join("550e8400");
        fs::create_dir_all(&qgen).unwrap();
        fs::write(qgen.join("live.db"), b"quarantined").unwrap();
        let mut pj = live_db.as_os_str().to_owned();
        pj.push(".restore-journal.json");
        fs::write(PathBuf::from(pj), b"{}").unwrap();
        let mut pv = live_db.as_os_str().to_owned();
        pv.push(".prev");
        fs::write(PathBuf::from(pv), b"prev").unwrap();

        let roots = [&a as &Path, &b as &Path];
        let entries = inventory(roots, &live_db, &live_ks, None).unwrap();
        let kinds: Vec<EntryKind> = entries.iter().map(|e| e.kind).collect();
        assert!(kinds.contains(&EntryKind::StageFile));
        assert!(kinds.contains(&EntryKind::Quarantined));
        assert!(kinds.contains(&EntryKind::RestoreJournal));
        assert!(kinds.contains(&EntryKind::PrevCopy));
    }

    #[test]
    fn non_generation_names_not_archives() {
        let t = tempfile::tempdir().unwrap();
        let (a, b, _) = anchor(&t);
        let live_db = a.join("live.db");
        let live_ks = a.join("live.ks");
        fs::write(&live_db, b"db").unwrap();
        fs::write(&live_ks, b"ks").unwrap();
        fs::write(b.join("paintkiduakan-notes.pkb2"), b"x").unwrap();
        fs::write(b.join("paintkiduakan-notauuid.pkb2"), b"x").unwrap();
        // Non-canonical spellings are not generation archives.
        fs::write(
            b.join("paintkiduakan-550E8400-E29B-41D4-A716-446655440000.pkb2"),
            b"x",
        )
        .unwrap();
        fs::write(
            b.join("paintkiduakan-{550e8400-e29b-41d4-a716-446655440000}.pkb2"),
            b"x",
        )
        .unwrap();
        let roots = [&a as &Path, &b as &Path];
        let entries = inventory(roots, &live_db, &live_ks, None).unwrap();
        assert!(!entries.iter().any(|e| e.kind == EntryKind::Archive));
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_stage_dir_skipped_never_followed() {
        let t = tempfile::tempdir().unwrap();
        let (a, b, _) = anchor(&t);
        let live_db = a.join("live.db");
        let live_ks = a.join("live.ks");
        fs::write(&live_db, b"db").unwrap();
        fs::write(&live_ks, b"ks").unwrap();
        let outside = t.path().join("stagesrc");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("staged.db"), b"lure").unwrap();
        let mut s = live_db.as_os_str().to_owned();
        s.push(".restore-stage-550e8400");
        std::os::unix::fs::symlink(&outside, PathBuf::from(s)).unwrap();
        let roots = [&a as &Path, &b as &Path];
        let entries = inventory(roots, &live_db, &live_ks, None).unwrap();
        assert!(!entries.iter().any(|e| e.kind == EntryKind::StageFile));
        assert!(!entries.iter().any(|e| e.path.starts_with(&outside)));
    }

    #[test]
    fn anchors_outside_roots_rejected() {
        let t = tempfile::tempdir().unwrap();
        let (a, b, _) = anchor(&t);
        let roots = [&a as &Path, &b as &Path];
        let err = inventory(
            roots,
            Path::new("/tmp/evil.db"),
            Path::new("/tmp/evil.ks"),
            None,
        )
        .unwrap_err();
        assert_eq!(err, ProfileError::PathRejected);
    }
}
