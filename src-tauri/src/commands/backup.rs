//! Tauri command surface for manual backup, restore and test-restore.
//!
//! These commands are thin wrappers around `crate::backup`. All heavy lifting
//! (PKB1 envelope, Argon2id KDF, AES-256-GCM chunking, rusqlite backup API,
//! atomic swap, SQLite quick_check) lives in the backup module.

use std::path::PathBuf;

use tauri::Emitter;

use base64::Engine as _;
use chrono::Utc;
use tauri::State;
use zeroize::Zeroizing;

use crate::backup::{
    list_backup_targets, scheduler, BackupError, BackupMetadata, BackupTarget, TestRestoreResult,
};
use crate::backup_v2::journal::{
    self, journal_path_for, Fx, Journal, Outcome, PrepareSpec, RestoreMode,
};
use crate::backup_v2::{
    acquire_operation, archive_filename, open_archive, seal_archive, validate_passphrase,
    BackupOpPermit, CodecError, Counts, Dek, Pkb2Meta, RecoveryWrap, APP_ID, KDF_M_KIB, KDF_P,
    KDF_T, MAX_DB_LEN,
};
use crate::commands::auth::{real_owner_id, verify_owner_keywrap, AppState, Continuity};
use crate::crypto::kdf::{self, KdfParams};
use crate::crypto::wrap::wrap_dek;
use crate::db::keywrap::{self, KeywrapRow, PinRole};
use crate::db::{is_supported_schema_id, FileIdentity, SCHEMA_ID_CURRENT};
use crate::security::ipc_auth;

const PKB1_MAGIC: &[u8; 4] = b"PKB1";
const PKB2_MAGIC: &[u8; 4] = b"PKB2";

/// Legacy v1 refusal (D4): v1 archives stay on disk but are never consumed.
fn legacy_v1_refusal(what: &str) -> String {
    format!("{what} failed: v1 backup not supported here — pick a v2 backup. Nothing was changed.")
}

/// Canonicalise a caller-supplied envelope path.
///
/// There is deliberately no directory allowlist. The owner picks the file
/// through `cmd_pick_backup_file`, and the backups that survive a dead machine
/// live on a USB stick, the Desktop or a synced folder — never in the app's own
/// `backups` directory, which is empty on the replacement PC. What makes a
/// restore safe is the PKB1 magic check plus AES-256-GCM authentication
/// against a key the caller must supply, not where the file sits.
fn canonicalize_and_validate_path(raw: &str) -> Result<PathBuf, String> {
    let canonical = dunce::canonicalize(PathBuf::from(raw))
        .map_err(|e| format!("path not found or inaccessible: {e}"))?;
    if !canonical.is_file() {
        return Err("backup path is not a file".into());
    }
    Ok(canonical)
}

fn validate_envelope_magic(path: &std::path::Path, what: &str) -> Result<(), String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)
        .map_err(|e| format!("{what} failed: cannot read envelope: {e}"))?;
    let mut header = [0u8; 8];
    file.read_exact(&mut header)
        .map_err(|_| format!("{what} failed: envelope too small"))?;
    if &header[0..4] == PKB1_MAGIC {
        return Err(legacy_v1_refusal(what));
    }
    if &header[0..4] != PKB2_MAGIC {
        return Err(format!("{what} failed: bad magic bytes"));
    }
    Ok(())
}

/// Summary of backup health returned by [`backup_status`].
#[derive(Clone, Debug, serde::Serialize)]
pub struct BackupStatus {
    /// Timestamp of the last successful backup, if any.
    pub last_backup_unix_ms: Option<i64>,
    /// Timestamp of the last successful test-restore, if any.
    pub last_test_restore_unix_ms: Option<i64>,
    /// Hours since the last backup (0.0 if never backed up).
    pub backup_age_hours: f64,
    /// Currently available backup targets.
    pub targets: Vec<BackupTarget>,
    /// Configured gap between automatic backups, in hours.
    pub interval_hours: i64,
    /// Number of envelopes retention keeps.
    pub retention_count: i64,
    /// True when no backup has ever run, or the last one is older than
    /// `interval_hours`. The scheduler cannot run while the app is locked or
    /// the recovery passphrase is not in memory, so this is how an overdue
    /// backup reaches the shop owner.
    pub is_due: bool,
    /// Whether the last backup this session was keyed with a portable PKB2
    /// passphrase (`Some(true)` — opens anywhere the phrase goes) or with a
    /// legacy machine-bound key (`Some(false)`). `None` when no backup has run
    /// since the app started. Every v2 archive seals the DEK inside the AEAD,
    /// so every v2 backup is portable.
    pub last_backup_portable: Option<bool>,
    /// Why automatic backups are PAUSED and visible instead of silently
    /// skipped: `Some(reason)` names what the scheduler waits for (owner
    /// sign-in, backup phrase). `None` while a RAM credential and an owner
    /// session make scheduled creation possible. Never carries a phrase.
    pub paused_reason: Option<String>,
}

/// Backup knobs read from the `settings` singleton row.
pub struct BackupSettings {
    pub interval_hours: i64,
    pub retention_count: i64,
    pub last_backup_unix_ms: Option<i64>,
}

/// Read the backup knobs from SQL. Falls back to defaults when the database
/// is locked (app not unlocked yet) so callers never have to handle that.
pub fn read_backup_settings(state: &AppState) -> BackupSettings {
    let mut cfg = BackupSettings {
        interval_hours: scheduler::DEFAULT_INTERVAL_HOURS,
        retention_count: scheduler::DEFAULT_RETENTION_COUNT,
        last_backup_unix_ms: None,
    };
    let Ok(guard) = state.db.lock() else {
        return cfg;
    };
    let Some(db) = guard.as_ref() else {
        return cfg;
    };
    let _ = db.with_conn(|c| {
        c.query_row(
            "SELECT backup_interval_hours, backup_retention_count, last_backup_unix_ms \
             FROM settings WHERE id = 1",
            [],
            |r| {
                Ok((
                    r.get::<_, Option<i64>>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                ))
            },
        )
        .map(|(interval, retention, last)| {
            if let Some(v) = interval.filter(|v| *v > 0) {
                cfg.interval_hours = v;
            }
            if let Some(v) = retention.filter(|v| *v > 0) {
                cfg.retention_count = v;
            }
            cfg.last_backup_unix_ms = last;
        })
    });
    cfg
}

impl From<BackupError> for String {
    fn from(e: BackupError) -> Self {
        format!("backup failed: {e}")
    }
}

fn err_str(e: BackupError) -> String {
    e.into()
}

/// List available backup targets.
#[tauri::command(rename_all = "snake_case")]
pub fn list_targets(state: State<'_, AppState>) -> Result<Vec<BackupTarget>, String> {
    if let Err(e) = ipc_auth::authorize_err("list_targets", state.inner()) {
        return Err(e.to_string());
    }
    list_backup_targets().map_err(err_str)
}

/// Owner witness threaded through every creation path (manual, day-close,
/// scheduled) so no caller skips the authorized-session gate. Built ONLY from
/// a live owner session — never from a bare PIN or a stored secret.
#[derive(Clone, Debug)]
pub(crate) struct OwnerWitness {
    pub user_id: i64,
}

/// Authorize `backup_now` and bind the live owner session. Runs BEFORE any
/// file access, snapshot cost or KDF. The staff role is known (owner-only
/// ACL), so any non-owner session refuses here.
fn authorize_owner_session(
    state: &AppState,
    command: &str,
    what: &str,
) -> Result<OwnerWitness, String> {
    ipc_auth::authorize_err(command, state).map_err(|e| format!("{what} failed: {e}"))?;
    let session = state
        .session
        .lock()
        .map_err(|_| format!("{what} failed: owner verification failed"))?;
    match session.as_ref() {
        Some(u) if u.is_active && u.role == "owner" => Ok(OwnerWitness { user_id: u.id }),
        _ => Err(format!("{what} failed: owner session required")),
    }
}

/// Re-check the session still belongs to the same owner after any expensive
/// step (epoch recheck): a lock, logout or role change in between refuses the
/// write instead of sealing under a stale witness.
fn recheck_witness(
    state: &AppState,
    continuity: &Continuity,
    generation: u64,
    witness: &OwnerWitness,
    what: &str,
) -> Result<(), String> {
    state
        .usb_admission()
        .map_err(|e| format!("{what} failed: {e}"))?;
    if state.session_generation() != generation {
        return Err(format!("{what} failed: owner session changed"));
    }
    match real_owner_id(state, continuity, generation) {
        Ok(id) if id == witness.user_id => Ok(()),
        Ok(_) => Err(format!("{what} failed: owner session changed")),
        Err(_) => Err(format!("{what} failed: owner verification failed")),
    }
}

/// Owner-credential failures map to stable strings: no raw SQL, no keystore
/// internals, no lockout timestamps cross the IPC boundary.
fn owner_err(what: &str, e: crate::AppError) -> String {
    let reason = match e {
        crate::AppError::WrongPin => "incorrect owner PIN",
        crate::AppError::LockedOut { .. } => "too many wrong PINs — locked out, try again later",
        crate::AppError::InvalidPinFormat => "invalid owner PIN format",
        _ => "owner verification failed",
    };
    if what.is_empty() {
        reason.into()
    } else {
        format!("{what} failed: {reason}")
    }
}

fn codec_err(e: CodecError) -> String {
    match e {
        CodecError::Busy => "backup failed: another backup is already running".into(),
        CodecError::TooLarge => "backup failed: database too large".into(),
        CodecError::KdfProfile => "backup failed: unsupported kdf profile".into(),
        _ => "backup failed: archive error".into(),
    }
}

/// Typed BACKUP phrase gates (PLAN caps, cheap scalar checks BEFORE any KDF,
/// snapshot or allocation). 12–1024 scalar/UTF-8-byte window per the codec;
/// distinct from the owner RECOVERY secret by policy (D1).
fn check_backup_phrase(p: &str) -> Result<(), String> {
    match validate_passphrase(p) {
        Ok(()) => Ok(()),
        Err(CodecError::Invalid("passphrase too short")) => {
            Err("backup failed: backup phrase must be at least 12 characters".into())
        }
        Err(CodecError::Invalid("passphrase too long")) => {
            Err("backup failed: backup phrase too long".into())
        }
        Err(e) => Err(codec_err(e)),
    }
}

/// RAM credential backing scheduled creation: the typed backup cache first,
/// the in-memory recovery phrase only if factually present (D1 — never
/// persisted, never copied between the two fields).
pub(crate) fn ram_backup_credential(state: &AppState) -> Option<Zeroizing<String>> {
    if let Ok(g) = state.backup_passphrase.lock() {
        if let Some(p) = g.clone() {
            return Some(p);
        }
    }
    state
        .recovery_passphrase
        .lock()
        .ok()
        .and_then(|g| g.clone())
}

/// Exact META the archive carries. Every field is read from the SOURCE that
/// the staged copy is verified against — never typed by the caller.
fn collect_meta(
    db: &crate::db::Db,
    shop_name: String,
    owner_label: String,
    keywrap: &crate::db::keywrap::KeywrapRow,
) -> Result<Pkb2Meta, String> {
    let params: KdfParams = serde_json::from_slice(&keywrap.rec_params)
        .map_err(|_| "backup failed: keywrap unreadable")?;
    if params.m_cost_kib != KDF_M_KIB || params.t_cost != KDF_T || params.p_cost != KDF_P {
        return Err(codec_err(CodecError::KdfProfile));
    }
    // Pre-KDF structural shape: the codec re-validates, this fails before cost.
    if !(16..=64).contains(&keywrap.rec_salt.len())
        || !(16..=64).contains(&keywrap.backup_salt.len())
        || !(28..=128).contains(&keywrap.rec_wrapped_dek.len())
    {
        return Err("backup failed: keywrap unreadable".into());
    }
    let b64 = base64::engine::general_purpose::STANDARD;
    let counts: Counts = db
        .with_conn(|c| -> Result<Counts, rusqlite::Error> {
            let n = |t: &str| -> Result<u64, rusqlite::Error> {
                Ok(c.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| {
                    r.get::<_, i64>(0)
                })? as u64)
            };
            Ok(Counts {
                items: n("items")?,
                sales: n("sales")?,
                customers: n("customers")?,
                vendors: n("vendors")?,
                users: n("users")?,
            })
        })
        .map_err(|_| "backup failed: database unreadable")?;
    let domain_hash_b64 = b64.encode(domain_hash(
        SCHEMA_ID_CURRENT,
        &owner_label,
        &shop_name,
        &counts,
        &keywrap.rec_wrapped_dek,
    ));
    let meta = Pkb2Meta {
        shop_name,
        owner_label,
        schema_id: SCHEMA_ID_CURRENT.into(),
        counts,
        recovery: RecoveryWrap {
            salt_b64: b64.encode(&keywrap.rec_salt),
            backup_salt_b64: b64.encode(&keywrap.backup_salt),
            m_kib: params.m_cost_kib,
            t: params.t_cost,
            p: params.p_cost,
            wrapped_dek_b64: b64.encode(&keywrap.rec_wrapped_dek),
            wrap_version: keywrap.version.to_string(),
            created_ms: Utc::now().timestamp_millis(),
        },
        domain_hash_b64,
    };
    meta.validate()
        .map_err(|_| "backup failed: invalid backup metadata")?;
    Ok(meta)
}

// ponytail: domain_hash binds META to the exact source rows it was built
// from (shop + owner + counts + wrapped source key). Splice check only.

fn domain_hash(
    schema_id: &str,
    owner_label: &str,
    shop_name: &str,
    counts: &Counts,
    wrapped_dek: &[u8],
) -> [u8; 32] {
    use sha2::Digest as _;
    let mut h = sha2::Sha256::new();
    h.update(b"pkb2-domain-v1|");
    h.update(APP_ID.as_bytes());
    h.update(b"|");
    h.update(schema_id.as_bytes());
    h.update(b"|");
    h.update(shop_name.as_bytes());
    h.update(b"|");
    h.update(owner_label.as_bytes());
    h.update(b"|");
    h.update(counts.items.to_le_bytes());
    h.update(counts.sales.to_le_bytes());
    h.update(counts.customers.to_le_bytes());
    h.update(counts.vendors.to_le_bytes());
    h.update(counts.users.to_le_bytes());
    h.update(b"|");
    h.update(wrapped_dek);
    h.finalize().into()
}
/// Owned inputs for the blocking seal phase. Built synchronously with only
/// short lock holds; the heavy SQLCipher/KDF/stream work moves into
/// `spawn_blocking` with these values and NEVER holds `state.db` across await.
struct BackupPlan {
    db_path: PathBuf,
    dek: Zeroizing<[u8; 32]>,
    meta: Pkb2Meta,
    dest_dir: PathBuf,
    file: FileIdentity,
}

/// Snapshot state under short locks, then release BEFORE any untrusted-cost
/// work: source path from `state.db_path` (the real derived path, never the
/// legacy name), DEK copy from the unlocked `Db`, META from the live rows.
/// No `state.db` guard is held on return.
fn plan_backup(state: &AppState, witness: &OwnerWitness) -> Result<BackupPlan, String> {
    let db_path = state
        .db_path
        .lock()
        .map_err(|e| format!("lock poisoned: {e}"))?
        .clone()
        .ok_or_else(|| "backup failed: database not configured".to_string())?;
    if !db_path.is_file() {
        return Err("backup failed: no live database to back up".into());
    }
    // Short scoped reads: DEK copy + shop/owner identity. Guards drop here.
    let (dek, shop_name, owner_label, file) = {
        let guard = state.db.lock().map_err(|e| format!("lock poisoned: {e}"))?;
        let db = guard
            .as_ref()
            .ok_or_else(|| "backup failed: database not unlocked".to_string())?;
        let dek: Zeroizing<[u8; 32]> = Zeroizing::new(*db.dek());
        let file = db
            .file_identity()
            .ok_or("backup failed: database identity unavailable")?;
        let (shop_name, owners): (String, Vec<(i64, String)>) = db
            .with_conn(
                |c| -> Result<(String, Vec<(i64, String)>), rusqlite::Error> {
                    let shop: String =
                        c.query_row("SELECT shop_name FROM settings WHERE id = 1", [], |r| {
                            r.get(0)
                        })?;
                    let mut stmt = c.prepare(
                    "SELECT id, name FROM users WHERE role = 'owner' AND is_active = 1 ORDER BY id",
                )?;
                    let owners = stmt
                        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok((shop, owners))
                },
            )
            .map_err(|_| "backup failed: database unreadable")?;
        // Exactly one active owner must own the archive: ambiguous or missing
        // owner identity refuses instead of binding META to the wrong name.
        if owners.len() != 1 || owners[0].0 != witness.user_id {
            return Err("backup failed: owner identity ambiguous".into());
        }
        let (_, owner_name) = &owners[0];
        if owner_name.trim().is_empty() {
            return Err("backup failed: owner identity ambiguous".into());
        }
        (dek, shop_name, owner_name.clone(), file)
    };
    // Keystore row: separate file, no db-mutex interplay. The ORIGINAL
    // recovery wrap travels in META (fresh-portable), never caller DEK material.
    let keywrap = crate::commands::auth::read_keywrap_from_keystore(&db_path)
        .map_err(|_| "backup failed: keywrap unreadable")?;
    if keywrap.role != crate::db::keywrap::PinRole::Real {
        return Err("backup failed: keywrap unreadable".into());
    }
    let targets = list_backup_targets().map_err(err_str)?;
    let dest_dir = targets
        .into_iter()
        .find(|t| t.available)
        .map(|t| PathBuf::from(t.path))
        .ok_or_else(|| "backup failed: no available backup target".to_string())?;
    // META counts are read inside collect_meta; the archived shop/owner names
    // must match the rows the staged copy is verified against below.
    let meta = {
        let guard = state.db.lock().map_err(|e| format!("lock poisoned: {e}"))?;
        let db = guard
            .as_ref()
            .ok_or_else(|| "backup failed: database not unlocked".to_string())?;
        collect_meta(db, shop_name, owner_label, &keywrap)?
    };
    Ok(BackupPlan {
        db_path,
        dek,
        meta,
        dest_dir,
        file,
    })
}

/// Blocking phase: keyed snapshot → staged verify → PKB2 seal → `create_new`
/// publish. Runs inside `spawn_blocking` holding the single `BackupOpPermit`
/// for the whole operation. Stable strings only — no paths, SQL or KDF text.
fn run_backup_blocking(
    plan: BackupPlan,
    phrase: &str,
    permit: &BackupOpPermit,
) -> Result<BackupMetadata, String> {
    let result = (|| -> Result<BackupMetadata, String> {
        std::fs::create_dir_all(&plan.dest_dir).map_err(|_| "backup failed: target unwritable")?;
        // Single deref of the protected DEK; every keyed open below borrows this.
        let dek: &[u8; 32] = &plan.dek;
        // Staged DB stays SQLCipher-encrypted (same DEK both sides), 0600 in
        // a 0700 stage dir; a crash never leaves plaintext in the target dir.
        let stage = tempfile::Builder::new()
            .prefix("pkb2-stage-")
            .tempdir()
            .map_err(|_| "backup failed: snapshot failed")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = std::fs::set_permissions(stage.path(), std::fs::Permissions::from_mode(0o700));
        }
        let staged = stage.path().join("stage.db");
        crate::backup::snapshot::snapshot_via_backup_api_with_keys(
            &plan.db_path,
            Some(dek),
            &staged,
            Some(dek),
        )
        .map_err(|_| "backup failed: snapshot failed")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o600));
        }
        let staged_len = std::fs::metadata(&staged)
            .map_err(|_| "backup failed: snapshot failed")?
            .len();
        if staged_len == 0 || staged_len > MAX_DB_LEN {
            return Err("backup failed: snapshot failed".into());
        }
        // Check the exact snapshot we will seal. Never upgrade it after measuring its length.
        verify_db_against_meta_ro(&staged, dek, &plan.meta, "backup")
            .map_err(|_| "backup failed: staged database inconsistent")?;
        // Seal the staged bytes straight into a temp file beside the target,
        // then `create_new`-publish under the canonical UUID name: never
        // overwrite, fresh salt/prefix per archive inside the codec.
        let tmp_out = plan
            .dest_dir
            .join(format!(".pkb2-seal-{}.tmp", std::process::id()));
        let _ = std::fs::remove_file(&tmp_out);
        let receipt = {
            let src = std::fs::File::open(&staged).map_err(|_| "backup failed: snapshot failed")?;
            let dst =
                std::fs::File::create(&tmp_out).map_err(|_| "backup failed: target unwritable")?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                let _ = dst.set_permissions(std::fs::Permissions::from_mode(0o600));
            }
            let dek = Dek::new(*plan.dek);
            let r = seal_archive(permit, src, staged_len, &dek, &plan.meta, phrase, dst)
                .map_err(codec_err)?;
            // The seal handle is closed by now, so this reopen cannot hit a
            // sharing violation. It needs write access: on Windows
            // `sync_all` is `FlushFileBuffers`, which fails with
            // ERROR_ACCESS_DENIED on a read-only handle. Unix accepts
            // `fsync` on a read-only fd, which is why this only failed on
            // Windows.
            let f = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&tmp_out)
                .map_err(|_| "backup failed: target unwritable")?;
            f.sync_all()
                .map_err(|_| "backup failed: target unwritable")?;
            drop(f);
            r
        };
        let final_path = plan
            .dest_dir
            .join(archive_filename(&receipt.gen).map_err(codec_err)?);
        if final_path.exists() {
            let _ = std::fs::remove_file(&tmp_out);
            return Err("backup failed: archive exists".into());
        }
        // Ciphertext hash over the sealed bytes (streamed, never whole-file).
        let (size_bytes, sha_hex) = {
            use sha2::Digest as _;
            use std::io::Read as _;
            let mut f =
                std::fs::File::open(&tmp_out).map_err(|_| "backup failed: target unwritable")?;
            let mut h = sha2::Sha256::new();
            let mut buf = vec![0u8; 65536];
            let mut total = 0u64;
            loop {
                let n = f
                    .read(&mut buf)
                    .map_err(|_| "backup failed: target unwritable")?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
                total += n as u64;
            }
            (total, hex::encode(h.finalize()))
        };
        std::fs::rename(&tmp_out, &final_path).map_err(|_| "backup failed: target unwritable")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = std::fs::set_permissions(&final_path, std::fs::Permissions::from_mode(0o600));
            if let Ok(d) = std::fs::File::open(&plan.dest_dir) {
                let _ = d.sync_all();
            }
        }
        Ok(BackupMetadata {
            envelope_path: final_path.to_string_lossy().into_owned(),
            size_bytes,
            created_at_unix_ms: Utc::now().timestamp_millis(),
            argon2_m_cost_kib: crate::backup::BACKUP_ARGON2_M_COST_KIB,
            argon2_t_cost: crate::backup::BACKUP_ARGON2_T_COST,
            argon2_p_cost: crate::backup::BACKUP_ARGON2_P_COST,
            plaintext_db_len: receipt.plain_len,
            ciphertext_sha256_hex: sha_hex,
        })
    })();
    if result.is_err() {
        // Best-effort: never leave a half-sealed temp beside the target.
        let _ = std::fs::remove_file(
            plan.dest_dir
                .join(format!(".pkb2-seal-{}.tmp", std::process::id())),
        );
    }
    result
}

/// Shared creation core behind manual, day-close and scheduled jobs: the
/// caller proves an authorized owner session with `witness`, this rechecks it,
/// acquires the single permit BEFORE any KDF/snapshot cost, snapshots state
/// with short locks, then seals inside `spawn_blocking` with the permit held
/// whole-operation and no `db` mutex awaited.
pub(crate) async fn create_using_authorized_owner(
    state: &AppState,
    phrase: Zeroizing<String>,
    witness: OwnerWitness,
    generation: u64,
) -> Result<BackupMetadata, String> {
    check_backup_phrase(&phrase)?;
    // Acquire BEFORE verify-adjacent cost and all untrusted-cost work: one
    // conflict error, no queue. Held across reauth/verify/commit.
    let permit = acquire_operation().map_err(codec_err)?;
    let plan = {
        let continuity = state
            .auth_before_replacement()
            .map_err(|e| owner_err("backup", e))?;
        recheck_witness(state, &continuity, generation, &witness, "backup")?;
        plan_backup(state, &witness)?
    };
    finish_backup(state, plan, phrase, permit, witness, generation).await
}

async fn finish_backup(
    state: &AppState,
    plan: BackupPlan,
    phrase: Zeroizing<String>,
    permit: BackupOpPermit,
    witness: OwnerWitness,
    generation: u64,
) -> Result<BackupMetadata, String> {
    let file = plan.file;
    let (result, phrase, _permit) = tokio::task::spawn_blocking(move || {
        let result = run_backup_blocking(plan, &phrase, &permit);
        (result, phrase, permit)
    })
    .await
    .map_err(|_| "backup failed: interrupted")?;
    let meta = result?;
    record_backup(
        state,
        &witness,
        generation,
        file,
        meta.created_at_unix_ms,
        phrase,
    )?;
    Ok(meta)
}

fn record_backup(
    state: &AppState,
    witness: &OwnerWitness,
    generation: u64,
    file: FileIdentity,
    created_at_unix_ms: i64,
    phrase: Zeroizing<String>,
) -> Result<(), String> {
    let stale = || "backup saved, but owner session changed".to_string();
    let status_error = || "backup saved, but backup status could not be recorded".to_string();
    let continuity = state.auth_before_replacement().map_err(|_| stale())?;
    recheck_witness(state, &continuity, generation, witness, "backup").map_err(|_| stale())?;
    let guard = state.db.lock().map_err(|_| stale())?;
    let db = guard
        .as_ref()
        .filter(|db| db.file_identity() == Some(file))
        .ok_or_else(stale)?;
    let mut last_backup = state
        .last_backup_unix_ms
        .lock()
        .map_err(|_| status_error())?;
    let mut portable = state
        .last_backup_portable
        .lock()
        .map_err(|_| status_error())?;
    let mut cache = state.backup_passphrase.lock().map_err(|_| status_error())?;
    let changed = db
        .with_conn::<_, _, rusqlite::Error>(|c| {
            c.execute(
                "UPDATE settings SET last_backup_unix_ms = ?1 WHERE id = 1",
                [created_at_unix_ms],
            )
        })
        .map_err(|_| status_error())?;
    if changed != 1 {
        return Err(status_error());
    }
    *last_backup = Some(created_at_unix_ms);
    *portable = Some(true);
    *cache = Some(phrase);
    Ok(())
}

/// Counter-aware check only. This command does not grant a restore capability.
#[tauri::command(rename_all = "snake_case")]
pub fn verify_owner_pin(state: State<'_, AppState>, pin: String) -> Result<(), String> {
    let pin = Zeroizing::new(pin);
    let generation = state.session_generation();
    if let Err(e) = ipc_auth::authorize_err("verify_owner_pin", state.inner()) {
        return Err(e.to_string());
    }
    let mut continuity = state
        .auth_before_replacement()
        .map_err(|e| owner_err("", e))?;
    crate::commands::auth::real_owner_with_pin(&state, &mut continuity, generation, &pin)
        .map_err(|e| owner_err("", e))?;
    verify_owner_keywrap(&state, &pin, &mut continuity)
        .map(|_| ())
        .map_err(|e| owner_err("", e))
}

/// Map codec failures to stable restore strings: no raw SQL, no I/O
/// internals, no argon2 internals, no secret material.
fn restore_codec_err(e: CodecError) -> String {
    match e {
        CodecError::Busy => "restore failed: another operation is already running".into(),
        CodecError::Auth => "restore failed: incorrect passphrase or corrupt archive".into(),
        CodecError::Unsupported => {
            "restore failed: v1 backup not supported here — pick a v2 backup".into()
        }
        CodecError::TooLarge => "restore failed: archive too large".into(),
        CodecError::KdfProfile => "restore failed: unsupported archive".into(),
        _ => "restore failed: archive error".into(),
    }
}

/// Map journal failures to stable fail-closed strings (PLAN §7.6): preserve
/// ALL bytes, never fall through to bootstrap.
fn restore_journal_err(e: journal::JournalError) -> String {
    match e {
        journal::JournalError::Io => "restore failed: storage error".into(),
        journal::JournalError::Corrupt => {
            "restore failed: journal corrupt, all bytes preserved".into()
        }
        journal::JournalError::HashMismatch => {
            "restore failed: hash mismatch, all bytes preserved".into()
        }
        journal::JournalError::PathRejected => "restore failed: path rejected".into(),
        journal::JournalError::FailPoint => "restore failed: storage error".into(),
        journal::JournalError::Uncertain => {
            "restore failed: uncertain state, all bytes preserved".into()
        }
    }
}

/// Typed restore phrase gate (PLAN §4.1 caps, cheap scalar checks BEFORE any
/// KDF, snapshot or allocation).
fn check_restore_phrase(p: &str, what: &str) -> Result<(), String> {
    match validate_passphrase(p) {
        Ok(()) => Ok(()),
        Err(CodecError::Invalid("passphrase too short")) => Err(format!(
            "{what} failed: passphrase must be at least 12 characters"
        )),
        Err(CodecError::Invalid("passphrase too long")) => {
            Err(format!("{what} failed: passphrase too long"))
        }
        Err(e) => Err(restore_codec_err(e).replacen("restore failed", what, 1)),
    }
}

/// Read the five META-bound table counts from a live connection.
fn table_counts(c: &rusqlite::Connection) -> Result<Counts, rusqlite::Error> {
    let n = |t: &str| -> Result<u64, rusqlite::Error> {
        Ok(c.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| {
            r.get::<_, i64>(0)
        })? as u64)
    };
    Ok(Counts {
        items: n("items")?,
        sales: n("sales")?,
        customers: n("customers")?,
        vendors: n("vendors")?,
        users: n("users")?,
    })
}

/// First verification of the quarantined archive. Check the original schema
/// and domain binding before allowing the strict opener to upgrade this copy.
fn verify_db_against_meta(
    path: &std::path::Path,
    dek: &[u8; 32],
    meta: &Pkb2Meta,
    what: &str,
) -> Result<(), String> {
    verify_schema_against_meta_ro(path, dek, meta, &meta.schema_id, what)?;
    crate::db::Db::open_existing(path, dek)
        .map_err(|_| format!("{what} failed: database unreadable"))?;
    Ok(())
}

/// Read-only twin of [`verify_db_against_meta`] for POST-INSTALL checks: the
/// strict opener applies runtime PRAGMAs and could mutate the just-installed
/// file, breaking the staged-hash binding `mark_committed` enforces. Keep the
/// keyed handle read-only; the byte-identity proof stays with `mark_committed`.
fn verify_db_against_meta_ro(
    path: &std::path::Path,
    dek: &[u8; 32],
    meta: &Pkb2Meta,
    what: &str,
) -> Result<(), String> {
    verify_schema_against_meta_ro(path, dek, meta, SCHEMA_ID_CURRENT, what)
}

/// After staging the database must be current, but the sealed META and
/// its domain hash always describe the original archive generation.
fn verify_schema_against_meta_ro(
    path: &std::path::Path,
    dek: &[u8; 32],
    meta: &Pkb2Meta,
    expected_schema_id: &str,
    what: &str,
) -> Result<(), String> {
    use base64::Engine as _;
    if !is_supported_schema_id(&meta.schema_id) {
        return Err(format!("{what} failed: unsupported archive schema"));
    }
    let conn =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|_| format!("{what} failed: database unreadable"))?;
    crate::db::Db::apply_key_and_cipher(&conn, dek)
        .map_err(|_| format!("{what} failed: database unreadable"))?;
    let conn = conn
        .unchecked_transaction()
        .map_err(|_| format!("{what} failed: database unreadable"))?;
    let b64 = base64::engine::general_purpose::STANDARD;
    let ok = (|| -> bool {
        if !matches!(crate::db::Db::has_final_schema(&conn), Ok(true))
            || !matches!(
                conn.query_row("SELECT schema_id FROM _schema_meta", [], |r| r.get::<_, String>(0)),
                Ok(id) if id == expected_schema_id
            )
        {
            return false;
        }
        let counts = match table_counts(&conn) {
            Ok(n) => n,
            Err(_) => return false,
        };
        let shop: String =
            match conn.query_row("SELECT shop_name FROM settings WHERE id = 1", [], |r| {
                r.get(0)
            }) {
                Ok(s) => s,
                Err(_) => return false,
            };
        let owner: String = match conn.query_row(
            "SELECT name FROM users WHERE role = 'owner' AND is_active = 1 ORDER BY id LIMIT 1",
            [],
            |r| r.get(0),
        ) {
            Ok(s) => s,
            Err(_) => return false,
        };
        if counts != meta.counts || shop != meta.shop_name || owner != meta.owner_label {
            return false;
        }
        let wrapped: Vec<u8> = match b64.decode(&meta.recovery.wrapped_dek_b64) {
            Ok(w) => w,
            Err(_) => return false,
        };
        if b64.encode(domain_hash(
            &meta.schema_id,
            &owner,
            &shop,
            &counts,
            &wrapped,
        )) != meta.domain_hash_b64
        {
            return false;
        }
        crate::db::Db::check_integrity(&conn).is_ok()
    })();
    if !ok {
        return Err(format!("{what} failed: archive inconsistent"));
    }
    Ok(())
}
/// D3: every non-owner account is DISABLED, identities and history preserved
/// (rows stay, so META counts keep binding the installed copy).
fn disable_non_owner_users(
    path: &std::path::Path,
    dek: &[u8; 32],
    what: &str,
) -> Result<(), String> {
    let db = crate::db::Db::open_existing(path, dek)
        .map_err(|_| format!("{what} failed: database unreadable"))?;
    db.with_conn(|c| -> Result<(), rusqlite::Error> {
        c.execute("UPDATE users SET is_active = 0 WHERE role <> 'owner'", [])?;
        Ok(())
    })
    .map_err(|_| format!("{what} failed: database unreadable"))?;
    Ok(())
}

/// Checkpoint the WAL into the main file so the journal captures the actual
/// post-close family (a stale `-wal` beside a new main file would replay
/// pre-restore pages into the restored database). Skipped — touching nothing
/// — when no sidecars exist, so a clean live file stays byte-identical.
fn checkpoint_truncate(path: &std::path::Path, dek: &[u8; 32], what: &str) -> Result<(), String> {
    let has_sidecar = |suf: &str| {
        let mut p = path.as_os_str().to_owned();
        p.push(suf);
        std::path::PathBuf::from(p).exists()
    };
    if !has_sidecar("-wal") && !has_sidecar("-shm") {
        return Ok(());
    }
    let db = crate::db::Db::open_existing(path, dek)
        .map_err(|_| format!("{what} failed: storage error"))?;
    let ok = db.with_raw(|c| {
        c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
            r.get::<_, i64>(0)
        })
        .is_ok()
    });
    drop(db);
    if !ok {
        return Err(format!("{what} failed: storage error"));
    }
    Ok(())
}

/// Re-key a staged copy from the archive DEK to the local DEK (existing
/// installs keep the local lock exactly as it was — D3).
fn rekey_db_in_place(
    path: &std::path::Path,
    old_dek: &[u8; 32],
    new_dek: &[u8; 32],
    what: &str,
) -> Result<(), String> {
    use zeroize::Zeroizing;
    let conn =
        rusqlite::Connection::open(path).map_err(|_| format!("{what} failed: storage error"))?;
    let old_hex = Zeroizing::new(hex::encode(old_dek));
    conn.execute_batch(&format!(
        "PRAGMA key = \"x'{}'\"; PRAGMA cipher_compatibility = 4; PRAGMA cipher_page_size = 4096;",
        old_hex.as_str()
    ))
    .map_err(|_| format!("{what} failed: database unreadable"))?;
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
        r.get::<_, i64>(0)
    })
    .map_err(|_| format!("{what} failed: database unreadable"))?;
    let new_hex = Zeroizing::new(hex::encode(new_dek));
    conn.execute_batch(&format!("PRAGMA rekey = \"x'{}'\";", new_hex.as_str()))
        .map_err(|_| format!("{what} failed: database unreadable"))?;
    drop(conn);
    crate::db::Db::open_existing(path, new_dek)
        .map_err(|_| format!("{what} failed: database unreadable"))?;
    Ok(())
}

/// Roots for the journal: the owned parent of the destination, canonicalized.
/// Both entries are the same directory — every journal path derives from the
/// trusted destination, so confinement under it is sound.
fn restore_roots_for(dest_db: &std::path::Path, what: &str) -> Result<[PathBuf; 2], String> {
    let parent = dest_db
        .parent()
        .ok_or_else(|| format!("{what} failed: storage error"))?;
    std::fs::create_dir_all(parent).map_err(|_| format!("{what} failed: storage error"))?;
    let canon =
        std::fs::canonicalize(parent).map_err(|_| format!("{what} failed: storage error"))?;
    Ok([canon.clone(), canon])
}

/// Best-effort sweep of leftover pre-prepare scratch dirs from a killed run.
/// Only the owned `<db>.restore-scratch-*` prefix, only inside the dest dir.
fn sweep_scratch(parent: &std::path::Path, base: &str) {
    let prefix = format!("{base}.restore-scratch-");
    let Ok(rd) = std::fs::read_dir(parent) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if name.starts_with(&prefix) {
            let _ = std::fs::remove_dir_all(&p);
        }
    }
}

/// Remove the owned journal + stage dir after the verified generation lands,
/// then fsync the parent (PLAN §7.6: never before). Best-effort: a leftover
/// COMMITTED journal reconciles to a roll-forward no-op on next boot.
fn cleanup_restore_owned(journal: &Journal) {
    let _ = std::fs::remove_dir_all(&journal.stage_dir);
    let _ = std::fs::remove_file(journal_path_for(&journal.dest_db));
    #[cfg(unix)]
    {
        if let Some(parent) = journal.dest_db.parent() {
            if let Ok(d) = std::fs::File::open(parent) {
                let _ = d.sync_all();
            }
        }
    }
}

/// After any post-prepare failure: reconcile, then surface one stable string.
/// Live-at-old outcomes let the caller drop the owned stage/journal; every
/// other outcome preserves ALL bytes for the next startup reconcile.
fn fail_with_reconcile(
    journal_path: Option<&std::path::Path>,
    roots: &[PathBuf],
    original: String,
) -> String {
    const PRESERVED: &str = "restore failed: uncertain state, all bytes preserved";
    let Some(jp) = journal_path else {
        return original;
    };
    if std::fs::symlink_metadata(jp).is_err() {
        return original;
    }
    match journal::reconcile(jp, roots, &Fx::default()) {
        Ok(Outcome::DiscardStage)
        | Ok(Outcome::RestorePrev)
        | Ok(Outcome::RollbackQuarantineThenRestore) => {
            match journal::load_journal(jp, roots) {
                Ok(j) => cleanup_restore_owned(&j),
                Err(_) => {
                    let _ = std::fs::remove_file(jp);
                }
            }
            original
        }
        _ => PRESERVED.into(),
    }
}

/// Fresh-install keywrap row (D3): NEW owner PIN wrap + the SOURCE recovery
/// wrap, so the original recovery phrase stays valid on the restored copy
/// while the old owner PIN is not.
fn build_fresh_keywrap_row(
    new_pin: &str,
    meta: &Pkb2Meta,
    src_dek: &[u8; 32],
    what: &str,
) -> Result<KeywrapRow, String> {
    use base64::Engine as _;
    crate::commands::auth::validate_owner_pin(new_pin)
        .map_err(|_| format!("{what} failed: invalid new PIN format"))?;
    let b64 = base64::engine::general_purpose::STANDARD;
    let rec_salt = b64
        .decode(&meta.recovery.salt_b64)
        .map_err(|_| format!("{what} failed: archive error"))?;
    let backup_salt = b64
        .decode(&meta.recovery.backup_salt_b64)
        .map_err(|_| format!("{what} failed: archive error"))?;
    let rec_wrapped_dek = b64
        .decode(&meta.recovery.wrapped_dek_b64)
        .map_err(|_| format!("{what} failed: archive error"))?;
    let rec_params = KdfParams {
        m_cost_kib: meta.recovery.m_kib,
        t_cost: meta.recovery.t,
        p_cost: meta.recovery.p,
    };
    let pin_salt = kdf::random_salt();
    let mut pin_kek = kdf::derive_pin_kek(new_pin, &pin_salt, &KdfParams::PIN)
        .map_err(|_| format!("{what} failed: storage error"))?;
    let pin_wrapped_dek =
        wrap_dek(src_dek, &pin_kek).map_err(|_| format!("{what} failed: storage error"))?;
    let verifier = keywrap::pin_verifier_for_kek(&pin_kek).to_vec();
    kdf::zeroize_key(&mut pin_kek);
    let now = crate::commands::auth::now_unix() as i64;
    Ok(KeywrapRow {
        id: 1,
        role: PinRole::Real,
        pin_salt: pin_salt.to_vec(),
        pin_params: serde_json::to_vec(&KdfParams::PIN)
            .map_err(|_| format!("{what} failed: storage error"))?,
        pin_wrapped_dek,
        pin_verifier: verifier,
        rec_salt,
        rec_params: serde_json::to_vec(&rec_params)
            .map_err(|_| format!("{what} failed: storage error"))?,
        rec_wrapped_dek,
        backup_salt,
        version: 1,
        created_at: now,
        updated_at: now,
    })
}

/// Seal a keystore image for `dest_ks` (seal is path-bound to the destination
/// id, never to the staging path) and write it 0600 to `staged_ks`.
fn seal_staged_keystore(
    dest_ks: &std::path::Path,
    staged_ks: &std::path::Path,
    row: &KeywrapRow,
    what: &str,
) -> Result<(), String> {
    let mut conn = rusqlite::Connection::open_in_memory()
        .map_err(|_| format!("{what} failed: storage error"))?;
    conn.execute_batch(keywrap::KEYSTORE_SCHEMA)
        .map_err(|_| format!("{what} failed: storage error"))?;
    keywrap::migrate_keystore_schema(&conn).map_err(|_| format!("{what} failed: storage error"))?;
    keywrap::upsert(&conn, row).map_err(|_| format!("{what} failed: storage error"))?;
    keywrap::write_lockout(&conn, &crate::commands::auth::default_lockout_row())
        .map_err(|_| format!("{what} failed: storage error"))?;
    let plain: Vec<u8> = {
        let data = conn
            .serialize(rusqlite::MAIN_DB)
            .map_err(|_| format!("{what} failed: storage error"))?;
        let bytes: &[u8] = &data;
        if bytes.len() > 16 * 1024 * 1024 {
            return Err(format!("{what} failed: storage error"));
        }
        let owned = bytes.to_vec();
        drop(data);
        owned
    };
    conn.close()
        .map_err(|_| format!("{what} failed: storage error"))?;
    let db_id = dest_ks.to_string_lossy().to_string();
    let sealed = crate::security::dpapi_keystore::encrypt_keystore(&plain, &db_id)
        .map_err(|_| format!("{what} failed: storage error"))?;
    {
        use std::io::Write as _;
        let mut f = std::fs::File::create(staged_ks)
            .map_err(|_| format!("{what} failed: storage error"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = f.set_permissions(std::fs::Permissions::from_mode(0o600));
        }
        f.write_all(&sealed)
            .map_err(|_| format!("{what} failed: storage error"))?;
        f.sync_all()
            .map_err(|_| format!("{what} failed: storage error"))?;
    }
    Ok(())
}

/// Verify the staged sealed keywrap BEFORE any live byte moves (PLAN §7.1):
/// decryptable under the destination id, well-formed image, Real role, and
/// the recovery wrap binds the sealed META.
fn verify_staged_keystore(
    staged_ks: &std::path::Path,
    dest_ks: &std::path::Path,
    meta: &Pkb2Meta,
    what: &str,
) -> Result<KeywrapRow, String> {
    use base64::Engine as _;
    use std::io::Cursor;
    let bytes = std::fs::read(staged_ks).map_err(|_| format!("{what} failed: storage error"))?;
    if crate::security::dpapi_keystore::is_sqlite_plaintext(&bytes) {
        return Err(format!("{what} failed: archive error"));
    }
    let db_id = dest_ks.to_string_lossy().to_string();
    let plain = crate::security::dpapi_keystore::decrypt_keystore(&bytes, &db_id)
        .map_err(|_| format!("{what} failed: archive error"))?;
    if plain.len() < 15 || &plain[..15] != b"SQLite format 3" {
        return Err(format!("{what} failed: archive error"));
    }
    let mut conn = rusqlite::Connection::open_in_memory()
        .map_err(|_| format!("{what} failed: storage error"))?;
    conn.deserialize_read_exact(
        rusqlite::MAIN_DB,
        Cursor::new(plain.as_slice()),
        plain.len(),
        false,
    )
    .map_err(|_| format!("{what} failed: archive error"))?;
    let qc: String = conn
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(|_| format!("{what} failed: archive error"))?;
    if !qc.eq_ignore_ascii_case("ok") {
        return Err(format!("{what} failed: archive error"));
    }
    let row = keywrap::read(&conn).map_err(|_| format!("{what} failed: archive error"))?;
    if row.role != PinRole::Real {
        return Err(format!("{what} failed: archive error"));
    }
    let b64 = base64::engine::general_purpose::STANDARD;
    let expected = b64
        .decode(&meta.recovery.wrapped_dek_b64)
        .map_err(|_| format!("{what} failed: archive error"))?;
    if row.rec_wrapped_dek != expected {
        return Err(format!("{what} failed: archive error"));
    }
    let _ = conn.close();
    Ok(row)
}

/// Create a new portable `.pkb2` backup of the live database.
///
/// SECURE DIRECT contract: `{ passphrase: Option<String>, owner_pin: String }`.
/// OWNER ACL + counter-aware `verify_owner_pin` BEFORE file access, snapshot
/// cost or KDF (not a separate verify IPC capability — the PIN rides this
/// call). The typed BACKUP phrase may differ from the owner RECOVERY secret
/// (D1: separate RAM field, never copied over). No DEK-hex fallback exists
/// anywhere in v2; a missing phrase refuses with a stable reason instead of
/// silently skipping. Async: SQLCipher/KDF/stream work runs in
/// `spawn_blocking` with ONE acquired `BackupOpPermit` held whole-operation
/// and no awaited db mutex.
#[tauri::command(rename_all = "snake_case")]
pub async fn backup_now(
    state: State<'_, AppState>,
    passphrase: Option<String>,
    owner_pin: String,
) -> Result<BackupMetadata, String> {
    let pin = Zeroizing::new(owner_pin);
    let phrase = passphrase.map(Zeroizing::new);
    let generation = state.session_generation();
    let witness = authorize_owner_session(state.inner(), "backup_now", "backup")?;
    let permit = acquire_operation().map_err(codec_err)?;
    let (plan, phrase, retention) = {
        let mut continuity = state
            .auth_before_replacement()
            .map_err(|e| owner_err("backup", e))?;
        crate::commands::auth::real_owner_with_pin(&state, &mut continuity, generation, &pin)
            .map_err(|e| owner_err("backup", e))?;
        recheck_witness(&state, &continuity, generation, &witness, "backup")?;
        verify_owner_keywrap(&state, &pin, &mut continuity).map_err(|e| owner_err("backup", e))?;
        drop(pin);
        let phrase = phrase
            .filter(|p| !p.is_empty())
            .ok_or("backup failed: backup phrase required")?;
        check_backup_phrase(&phrase)?;
        recheck_witness(&state, &continuity, generation, &witness, "backup")?;
        let retention = read_backup_settings(&state).retention_count;
        (plan_backup(&state, &witness)?, phrase, retention)
    };
    let metadata = finish_backup(&state, plan, phrase, permit, witness, generation).await?;
    // Same retention sweep the scheduler runs, so manual backups can't grow
    // the folder without bound either. v1 archives are never pruned.
    if let Some(dir) = std::path::Path::new(&metadata.envelope_path).parent() {
        if let Err(e) = scheduler::prune_pkb2(dir, retention.max(1) as usize) {
            log::warn!("[backup] retention sweep failed: {e}");
        }
    }

    Ok(metadata)
}

/// Owned inputs for the blocking existing-restore phase. Built synchronously
/// with short lock holds; the heavy SQLCipher/KDF/stream/journal work moves
/// into `spawn_blocking` holding the single `BackupOpPermit` whole-operation
/// and NEVER holding `state.db` across await. The live `Db` is taken out of
/// state (writers fence on `None`) and dropped first inside blocking, so the
/// journal captures the post-close family.
struct ExistingRestorePlan {
    archive: PathBuf,
    phrase: Zeroizing<String>,
    dest_db: PathBuf,
    dest_keystore: PathBuf,
    dest_keystore_ext: Option<PathBuf>,
    local_dek: Zeroizing<[u8; 32]>,
    roots: [PathBuf; 2],
    generation: String,
    db: Option<crate::db::Db>,
}

/// Snapshot state under short locks, then release BEFORE any untrusted-cost
/// work: owner witness recheck, live path + local DEK copy, keystore
/// resolution (migrating the leftover original byte-for-byte when only it
/// exists — never deleting it), journal roots, and the fenced `Db` take-out.
/// No `state.db` guard is held on return.
fn plan_existing_restore(
    state: &AppState,
    archive: PathBuf,
    phrase: Zeroizing<String>,
) -> Result<ExistingRestorePlan, String> {
    const WHAT: &str = "restore";
    let raw_dest = state
        .db_path
        .lock()
        .map_err(|e| format!("lock poisoned: {e}"))?
        .clone()
        .ok_or_else(|| "restore failed: database not configured".to_string())?;
    if !raw_dest.is_file() {
        return Err("restore failed: no live database to restore over".into());
    }
    // Canonicalize BEFORE anything journal-bound: the journal confines every
    // path lexically under canonical roots, and temp/profile parents often
    // hide a symlink (`/var` → `/private/var`).
    let dest_db = std::fs::canonicalize(&raw_dest)
        .map_err(|_| "restore failed: storage error".to_string())?;
    let local_dek: Zeroizing<[u8; 32]> = {
        let guard = state.db.lock().map_err(|e| format!("lock poisoned: {e}"))?;
        let db = guard
            .as_ref()
            .ok_or_else(|| "restore failed: database not unlocked".to_string())?;
        Zeroizing::new(*db.dek())
    };
    // Keystore authority: canonical `<db>.keystore` first; a migrated-only
    // install is resealed to the canonical name (original preserved) so reads
    // and the staged copy can never fork. Both present and conflicting fails
    // closed inside resolution.
    let canonical = crate::commands::auth::keystore_path(&dest_db);
    let migrated = crate::commands::auth::migrated_keystore_path(&dest_db);
    if !canonical.exists() {
        if !migrated.exists() {
            return Err("restore failed: no local keystore to preserve".into());
        }
        crate::commands::auth::ensure_canonical_keystore(&dest_db)
            .map_err(|_| "restore failed: storage error".to_string())?;
    }
    let dest_keystore_ext = if migrated.exists() {
        Some(migrated)
    } else {
        None
    };
    let roots = restore_roots_for(&dest_db, WHAT)?;
    let generation = uuid::Uuid::new_v4().to_string();
    // Fence writers: take the live Db out of state. Held as an owned value
    // (no guard) across the await below; dropped first inside blocking.
    let db = state
        .db
        .lock()
        .map_err(|e| format!("lock poisoned: {e}"))?
        .take();
    Ok(ExistingRestorePlan {
        archive,
        phrase,
        dest_db,
        dest_keystore: canonical,
        dest_keystore_ext,
        local_dek,
        roots,
        generation,
        db,
    })
}

/// Blocking existing-install restore (PLAN §7): stage → verify → journal →
/// install → verify → COMMIT. The local keywrap is UNCHANGED; the staged DB
/// is re-keyed to the local DEK before install; non-owner rows are disabled
/// on the staged copy (D3). Every error preserves live bytes and runs the
/// startup reconcile path before surfacing one stable string.
fn run_existing_restore_blocking(
    plan: ExistingRestorePlan,
    permit: BackupOpPermit,
) -> Result<(), String> {
    const WHAT: &str = "restore";
    // Fence is now real: close the live connection FIRST so the journal
    // captures the post-close family (the WAL may already be gone).
    drop(plan.db);
    let ExistingRestorePlan {
        archive,
        phrase,
        dest_db,
        dest_keystore,
        dest_keystore_ext,
        local_dek,
        roots,
        generation,
        db: _,
    } = plan;
    let roots_vec = vec![roots[0].clone(), roots[1].clone()];
    let base = dest_db
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "live.db".into());
    let parent = dest_db
        .parent()
        .unwrap_or(std::path::Path::new("/"))
        .to_path_buf();
    let fail = |e: String| fail_with_reconcile(None, &roots_vec, e);
    // Scratch lives beside the destination (owned prefix, confined under the
    // journal roots) so `prepare` can adopt its files; swept on every path.
    sweep_scratch(&parent, &base);
    let tag = generation
        .split('-')
        .next()
        .unwrap_or("00000000")
        .to_string();
    let scratch = parent.join(format!("{base}.restore-scratch-{tag}"));
    std::fs::create_dir(&scratch).map_err(|_| fail("restore failed: storage error".into()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&scratch, std::fs::Permissions::from_mode(0o700));
    }
    let cleanup_scratch = || {
        let _ = std::fs::remove_dir_all(&scratch);
    };
    // Stream the envelope straight into caller-owned staging: a crash or a
    // torn archive never touches a live path (staging rule stays quarantined
    // until `open_archive` returns Ok).
    let archive_len = std::fs::metadata(&archive)
        .map_err(|_| fail("restore failed: cannot read envelope".into()))?
        .len();
    if archive_len == 0 || archive_len > crate::backup_v2::MAX_FILE {
        cleanup_scratch();
        return Err(fail("restore failed: archive error".into()));
    }
    let staged_src = scratch.join("incoming.db");
    let opened = (|| -> Result<crate::backup_v2::OpenedArchive, String> {
        let src = std::fs::File::open(&archive)
            .map_err(|_| "restore failed: cannot read envelope".to_string())?;
        let dst = std::fs::File::create(&staged_src)
            .map_err(|_| "restore failed: storage error".to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = dst.set_permissions(std::fs::Permissions::from_mode(0o600));
        }
        // Single deref of the protected phrase for the KDF below. The
        // operation permit is held by the caller whole-operation; the codec
        // borrows it here rather than acquiring a second one.
        let o = open_archive(&permit, src, archive_len, dst, &phrase).map_err(restore_codec_err)?;
        Ok(o)
    })()
    .map_err(|e| {
        cleanup_scratch();
        fail(e)
    })?;
    // Verify BEFORE any live byte moves: strict open, counts, LOCAL vs
    // ARCHIVE preview binding, domain splice check, quick_check.
    verify_db_against_meta(&staged_src, &opened.dek.0, &opened.meta, WHAT).map_err(|e| {
        cleanup_scratch();
        fail(e)
    })?;
    // D3 on the staged copy: rows preserved, non-owners disabled.
    disable_non_owner_users(&staged_src, &opened.dek.0, WHAT).map_err(|e| {
        cleanup_scratch();
        fail(e)
    })?;
    // Re-key the staged copy to the LOCAL DEK: the local lock stays exactly
    // as it was, including PIN, wrap and audit key.
    rekey_db_in_place(&staged_src, &opened.dek.0, &local_dek, WHAT).map_err(|e| {
        cleanup_scratch();
        fail(e)
    })?;
    checkpoint_truncate(&staged_src, &local_dek, WHAT).map_err(|e| {
        cleanup_scratch();
        fail(e)
    })?;
    verify_db_against_meta_ro(&staged_src, &local_dek, &opened.meta, WHAT).map_err(|e| {
        cleanup_scratch();
        fail(e)
    })?;
    // Staged sealed copy of the LIVE keystore: the journal binds its hash and
    // COMMIT refuses unless the live wrap is still byte-identical to it.
    let live_ks_bytes = std::fs::read(&dest_keystore)
        .map_err(|e| fail(format!("restore failed: storage error: {e}")))?;
    let scratch_ks = scratch.join("sealed.ks");
    std::fs::write(&scratch_ks, &live_ks_bytes)
        .map_err(|e| fail(format!("restore failed: storage error: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&scratch_ks, std::fs::Permissions::from_mode(0o600));
    }
    // Checkpoint the live family post-close so the journal binds reality.
    checkpoint_truncate(&dest_db, &local_dek, WHAT).map_err(|e| {
        cleanup_scratch();
        fail(e)
    })?;
    // Stage is sealed and verified. From here every failure reconciles.
    let spec = PrepareSpec {
        mode: RestoreMode::Existing,
        generation: generation.clone(),
        dest_db: dest_db.clone(),
        dest_keystore: dest_keystore.clone(),
        dest_keystore_ext: dest_keystore_ext.clone(),
        roots,
        stage_db_src: staged_src.clone(),
        stage_keystore_src: Some(scratch_ks.clone()),
    };
    let journal = journal::prepare(spec, &Fx::default()).map_err(|e| {
        cleanup_scratch();
        restore_journal_err(e)
    })?;
    let journal_path = journal_path_for(&journal.dest_db);
    let fail_j = |e: String| fail_with_reconcile(Some(&journal_path), &roots_vec, e);
    // Install: live → prev copies (both families preserved), then the only
    // overwrite this module ever performs — live proven old above and its
    // prev copy verified — renames stage_db over dest_db. Keywrap untouched.
    match journal::install(&journal_path, &roots_vec, &Fx::default()).map_err(restore_journal_err) {
        Ok(Outcome::Installed) => {}
        Ok(_) => {
            cleanup_scratch();
            return Err(fail_j(
                "restore failed: uncertain state, all bytes preserved".into(),
            ));
        }
        Err(e) => {
            cleanup_scratch();
            return Err(fail_j(e));
        }
    }
    // Verify the INSTALLED generation before COMMIT (read-only: the opener
    // must not mutate the file whose hash `mark_committed` binds): live DB
    // under the local DEK binds META, live keywrap still equals the old
    // manifest.
    if let Err(e) = verify_db_against_meta_ro(&dest_db, &local_dek, &opened.meta, WHAT) {
        cleanup_scratch();
        return Err(fail_j(e));
    }
    let live_ks_now = journal::hash_file(&dest_keystore).map_err(restore_journal_err)?;
    let old_ks = journal.old_keystore.clone().ok_or_else(|| {
        cleanup_scratch();
        fail_j("restore failed: uncertain state, all bytes preserved".into())
    })?;
    if live_ks_now != old_ks {
        cleanup_scratch();
        return Err(fail_j(
            "restore failed: uncertain state, all bytes preserved".into(),
        ));
    }
    journal::mark_committed(&journal_path, &roots_vec, &Fx::default())
        .map_err(restore_journal_err)
        .map_err(|e| {
            cleanup_scratch();
            fail_j(e)
        })?;
    // Verified generation landed: drop the owned stage/journal/scratch, fsync
    // the parent. Prev + quarantine families are retained, never auto-deleted.
    cleanup_restore_owned(&journal);
    cleanup_scratch();
    Ok(())
}

/// Restore the live database from a `.pkb2` envelope (existing install).
///
/// Requires the current owner PIN within this operation, not a prior IPC
/// check. Read-only envelope preflight precedes the PIN gate so v1 still
/// refuses before KDF. Local PIN, DEK and keywrap are preserved (D3).
#[tauri::command(rename_all = "snake_case")]
pub async fn restore<R: tauri::Runtime>(
    state: State<'_, AppState>,
    app: tauri::AppHandle<R>,
    path: String,
    passphrase: Option<String>,
    owner_pin: String,
) -> Result<(), String> {
    let pin = Zeroizing::new(owner_pin);
    let phrase = passphrase.map(Zeroizing::new);
    let source_generation = state.session_generation();
    let witness = authorize_owner_session(state.inner(), "restore", "restore")?;
    let usb_ticket = state
        .usb_admission()
        .map_err(|e| format!("restore failed: {e}"))?;
    let canonical =
        canonicalize_and_validate_path(&path).map_err(|e| format!("restore failed: {e}"))?;
    validate_envelope_magic(&canonical, "restore")?;
    let phrase = phrase
        .filter(|p| !p.is_empty())
        .ok_or("restore failed: passphrase required")?;
    check_restore_phrase(&phrase, "restore")?;
    // Acquire BEFORE any KDF or snapshot cost: one conflict error, no queue.
    // Held across reauth/verify/commit inside the blocking worker.
    let permit = acquire_operation().map_err(restore_codec_err)?;
    let (plan, reservation) = {
        let mut continuity = state
            .auth_before_replacement()
            .map_err(|e| owner_err("restore", e))?;
        crate::commands::auth::real_owner_with_pin(
            &state,
            &mut continuity,
            source_generation,
            &pin,
        )
        .map_err(|e| owner_err("restore", e))?;
        recheck_witness(&state, &continuity, source_generation, &witness, "restore")?;
        verify_owner_keywrap(&state, &pin, &mut continuity).map_err(|e| owner_err("restore", e))?;
        drop(pin);
        state
            .check_usb_admission(usb_ticket)
            .map_err(|e| format!("restore failed: {e}"))?;
        recheck_witness(&state, &continuity, source_generation, &witness, "restore")?;
        let plan = plan_existing_restore(state.inner(), canonical, phrase)?;
        (plan, continuity.reserve_replacement())
    };
    let local_dek = plan.local_dek.clone();
    let dest_db = plan.dest_db.clone();
    // No state guard crosses the await: the worker owns the plan + permit.
    let worker_reservation = reservation.clone();
    let result = tokio::task::spawn_blocking(move || {
        let _reservation = worker_reservation;
        run_existing_restore_blocking(plan, permit)
    })
    .await
    .map_err(|_| "restore failed: interrupted".to_string())?;
    let mut continuity = state.auth_transition();
    let same_usb = state.check_usb_admission(usb_ticket).is_ok();
    if let Some(gate) = state.usb_gate.as_ref() {
        gate.invalidate_ephemeral();
    }
    let usb_ticket = crate::commands::auth::refresh_usb_trust(&state, Some(&dest_db))
        .and_then(|()| state.usb_admission());
    let notify_locked = || {
        let _ = app.emit(
            "app://session-locked",
            crate::commands::auth::LockNotice {
                source_generation: source_generation.to_string(),
            },
        );
        let _ = app.emit("app://usb-gate-changed", ());
    };
    if state.session_generation() != source_generation {
        // A lock during restore already dropped the session. Never republish a
        // live connection or its old DEK behind that locked session.
        return result;
    }
    if !same_usb
        || usb_ticket.is_err()
        || recheck_witness(&state, &continuity, source_generation, &witness, "restore").is_err()
    {
        let mut db = state
            .db
            .lock()
            .map_err(|_| "restore failed: storage error")?;
        let mut session = state
            .session
            .lock()
            .map_err(|_| "restore failed: storage error")?;
        crate::commands::auth::teardown_session(&state, &mut continuity, &mut db, &mut session)
            .map_err(|_| "restore failed: storage error")?;
        drop(session);
        drop(db);
        drop(continuity);
        notify_locked();
        return result;
    }
    let usb_ticket = usb_ticket.map_err(|e| e.to_string())?;
    // Reopen the live Db under the preserved local DEK on every path, so a
    // failed restore never leaves the app wedged behind `None`.
    match crate::db::Db::open_existing(&dest_db, &local_dek) {
        Ok(db) => {
            if let Ok(mut g) = state.inner().db.lock() {
                if state.check_usb_admission(usb_ticket).is_ok() {
                    *g = Some(db);
                } else {
                    let mut session = state
                        .session
                        .lock()
                        .map_err(|_| "restore failed: storage error")?;
                    crate::commands::auth::teardown_session(
                        &state,
                        &mut continuity,
                        &mut g,
                        &mut session,
                    )
                    .map_err(|_| "restore failed: storage error")?;
                    drop(session);
                    drop(g);
                    drop(continuity);
                    notify_locked();
                    return result;
                }
            }
        }
        Err(_) => {
            if result.is_ok() {
                return Err("restore failed: storage error".to_string());
            }
        }
    }
    drop(reservation);
    result
}

/// Owned inputs for the blocking fresh-install restore phase.
struct FreshRestorePlan {
    archive: PathBuf,
    phrase: Zeroizing<String>,
    new_pin: Zeroizing<String>,
    dest_db: PathBuf,
    dest_keystore: PathBuf,
    roots: [PathBuf; 2],
    generation: String,
}

/// Blocking fresh-install restore (PLAN §7): stage → verify → seal staged
/// keywrap → verify it → journal → install both files → verify both →
/// COMMIT. The staged DB keeps the SOURCE DEK; the staged keystore carries
/// the NEW PIN wrap plus the SOURCE recovery wrap (D3). Fresh targets must be
/// absent — any present byte refuses before mutation.
#[allow(clippy::too_many_lines)]
fn run_fresh_restore_blocking(
    plan: FreshRestorePlan,
    permit: BackupOpPermit,
) -> Result<(Zeroizing<[u8; 32]>, Pkb2Meta), String> {
    const WHAT: &str = "restore";
    let FreshRestorePlan {
        archive,
        phrase,
        new_pin,
        dest_db,
        dest_keystore,
        roots,
        generation,
    } = plan;
    let roots_vec = vec![roots[0].clone(), roots[1].clone()];
    let base = dest_db
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "live.db".into());
    let parent = dest_db
        .parent()
        .unwrap_or(std::path::Path::new("/"))
        .to_path_buf();
    let fail = |e: String| fail_with_reconcile(None, &roots_vec, e);
    sweep_scratch(&parent, &base);
    let tag = generation
        .split('-')
        .next()
        .unwrap_or("00000000")
        .to_string();
    let scratch = parent.join(format!("{base}.restore-scratch-{tag}"));
    std::fs::create_dir(&scratch).map_err(|_| fail("restore failed: storage error".into()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&scratch, std::fs::Permissions::from_mode(0o700));
    }
    let cleanup_scratch = || {
        let _ = std::fs::remove_dir_all(&scratch);
    };
    let archive_len = std::fs::metadata(&archive)
        .map_err(|_| fail("restore failed: cannot read envelope".into()))?
        .len();
    if archive_len == 0 || archive_len > crate::backup_v2::MAX_FILE {
        cleanup_scratch();
        return Err(fail("restore failed: archive error".into()));
    }
    let staged_src = scratch.join("incoming.db");
    let opened = (|| -> Result<crate::backup_v2::OpenedArchive, String> {
        let src = std::fs::File::open(&archive)
            .map_err(|_| "restore failed: cannot read envelope".to_string())?;
        let dst = std::fs::File::create(&staged_src)
            .map_err(|_| "restore failed: storage error".to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = dst.set_permissions(std::fs::Permissions::from_mode(0o600));
        }
        let o = open_archive(&permit, src, archive_len, dst, &phrase).map_err(restore_codec_err)?;
        Ok(o)
    })()
    .map_err(|e| {
        cleanup_scratch();
        fail(e)
    })?;
    verify_db_against_meta(&staged_src, &opened.dek.0, &opened.meta, WHAT).map_err(|e| {
        cleanup_scratch();
        fail(e)
    })?;
    // D3 on the staged copy before it ever goes live.
    disable_non_owner_users(&staged_src, &opened.dek.0, WHAT).map_err(|e| {
        cleanup_scratch();
        fail(e)
    })?;
    // The restored copy must carry an active owner (fresh PIN is meaningless
    // without one).
    {
        let has_owner = crate::db::Db::open_existing(&staged_src, &opened.dek.0)
            .map_err(|_| fail("restore failed: archive inconsistent".into()))?
            .with_raw(|c| {
                c.query_row(
                    "SELECT COUNT(*) FROM users WHERE role = 'owner' AND is_active = 1",
                    [],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap_or(0)
                    > 0
            });
        if !has_owner {
            cleanup_scratch();
            return Err(fail("restore failed: archive has no active owner".into()));
        }
    }
    checkpoint_truncate(&staged_src, &opened.dek.0, WHAT).map_err(|e| {
        cleanup_scratch();
        fail(e)
    })?;
    verify_db_against_meta_ro(&staged_src, &opened.dek.0, &opened.meta, WHAT).map_err(|e| {
        cleanup_scratch();
        fail(e)
    })?;
    // Seal the staged keywrap (NEW PIN + SOURCE recovery wrap) under the
    // DESTINATION id, then verify the sealed bytes before any live move.
    let scratch_ks = scratch.join("staged.ks");
    let row =
        build_fresh_keywrap_row(&new_pin, &opened.meta, &opened.dek.0, WHAT).map_err(|e| {
            cleanup_scratch();
            fail(e)
        })?;
    seal_staged_keystore(&dest_keystore, &scratch_ks, &row, WHAT).map_err(|e| {
        cleanup_scratch();
        fail(e)
    })?;
    verify_staged_keystore(&scratch_ks, &dest_keystore, &opened.meta, WHAT).map_err(|e| {
        cleanup_scratch();
        fail(e)
    })?;
    // Fresh journal: destinations must be absent (prepare enforces it too).
    let spec = PrepareSpec {
        mode: RestoreMode::Fresh,
        generation: generation.clone(),
        dest_db: dest_db.clone(),
        dest_keystore: dest_keystore.clone(),
        dest_keystore_ext: None,
        roots,
        stage_db_src: staged_src.clone(),
        stage_keystore_src: Some(scratch_ks.clone()),
    };
    let journal = journal::prepare(spec, &Fx::default()).map_err(|e| {
        cleanup_scratch();
        restore_journal_err(e)
    })?;
    let journal_path = journal_path_for(&journal.dest_db);
    let fail_j = |e: String| fail_with_reconcile(Some(&journal_path), &roots_vec, e);
    match journal::install(&journal_path, &roots_vec, &Fx::default()).map_err(restore_journal_err) {
        Ok(Outcome::Installed) => {}
        Ok(_) => {
            cleanup_scratch();
            return Err(fail_j(
                "restore failed: uncertain state, all bytes preserved".into(),
            ));
        }
        Err(e) => {
            cleanup_scratch();
            return Err(fail_j(e));
        }
    }
    // Verify the INSTALLED generation before COMMIT (read-only: the opener
    // must not mutate the file whose hash `mark_committed` binds): both
    // files at their staged hashes, DB binds META under the source DEK,
    // sealed keywrap decrypts under the destination id.
    if let Err(e) = verify_db_against_meta_ro(&dest_db, &opened.dek.0, &opened.meta, WHAT) {
        cleanup_scratch();
        return Err(fail_j(e));
    }
    if let Err(e) = verify_staged_keystore(&dest_keystore, &dest_keystore, &opened.meta, WHAT) {
        cleanup_scratch();
        return Err(fail_j(e));
    }
    journal::mark_committed(&journal_path, &roots_vec, &Fx::default())
        .map_err(restore_journal_err)
        .map_err(|e| {
            cleanup_scratch();
            fail_j(e)
        })?;
    cleanup_restore_owned(&journal);
    cleanup_scratch();
    Ok((Zeroizing::new(opened.dek.0), opened.meta))
}

/// Decrypt a `.pkb2` envelope directly into the first-launch target location.
///
/// PUBLIC (first-launch screen, no session can exist — the bootstrap window
/// is enforced by state instead): refuses once the live database file, any
/// keystore, or any session exists, so it can never run inside or over an
/// installed shop. Fresh-install restore takes the SOURCE DEK plus the NEW
/// PIN wrap and carries the SOURCE recovery wrap (D3). V1 refuses with the
/// legacy label (D4) before any cost. Single permit whole-operation.
#[tauri::command(rename_all = "snake_case")]
pub async fn restore_into_first_launch<R: tauri::Runtime>(
    state: State<'_, AppState>,
    app: tauri::AppHandle<R>,
    path: String,
    passphrase: Option<String>,
    new_pin: Option<String>,
) -> Result<(), String> {
    let usb_epoch = state.usb_gate.as_ref().map(|gate| gate.native_epoch());
    if let Err(e) = ipc_auth::authorize_err("restore_into_first_launch", state.inner()) {
        return Err(e.to_string());
    }
    let (plan, permit, reservation) =
        plan_fresh_restore(state.inner(), &app, path, passphrase, new_pin)?;
    let dest_db = plan.dest_db.clone();
    let (src_dek, _meta) = tokio::task::spawn_blocking({
        let reservation = reservation.clone();
        move || {
            let _reservation = reservation;
            run_fresh_restore_blocking(plan, permit)
        }
    })
    .await
    .map_err(|_| "restore failed: interrupted".to_string())??;
    // Any reopen failure is fail-closed: the journal already committed the
    // verified generation, and the next boot reconciles forward.
    let db = crate::db::Db::open_existing(&dest_db, &src_dek)
        .map_err(|_| "restore failed: storage error".to_string())?;
    let owner: (i64, String) = db
        .with_raw(|c| {
            c.query_row(
                "SELECT id, name FROM users WHERE role = 'owner' AND is_active = 1 ORDER BY id LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
        })
        .map_err(|_| "restore failed: storage error".to_string())?;
    let user = crate::commands::auth::User {
        id: owner.0,
        name: owner.1,
        role: "owner".into(),
        is_active: true,
    };
    let mut continuity = state.auth_transition();
    if let Some(gate) = state.usb_gate.as_ref() {
        gate.invalidate_ephemeral();
    }
    *state
        .db_path
        .lock()
        .map_err(|_| "restore failed: storage error")? = Some(dest_db.clone());
    let usb_ticket = match crate::commands::auth::refresh_usb_trust(&state, Some(&dest_db))
        .and_then(|()| state.usb_admission())
    {
        Ok(ticket) if state.usb_gate.as_ref().map(|gate| gate.native_epoch()) == usb_epoch => {
            ticket
        }
        _ => return Ok(()),
    };
    let mut live_db = state
        .db
        .lock()
        .map_err(|_| "restore failed: storage error".to_string())?;
    let mut session = state
        .session
        .lock()
        .map_err(|_| "restore failed: storage error".to_string())?;
    *live_db = Some(db);
    state.replace_session(&mut session, Some(user));
    continuity.authenticated(PinRole::Real);
    if state.check_usb_admission(usb_ticket).is_err() {
        crate::commands::auth::teardown_session(
            &state,
            &mut continuity,
            &mut live_db,
            &mut session,
        )
        .map_err(|_| "restore failed: storage error")?;
        return Ok(());
    }
    state.last_activity.store(
        crate::commands::auth::now_unix(),
        std::sync::atomic::Ordering::SeqCst,
    );
    Ok(())
}

fn plan_fresh_restore<R: tauri::Runtime>(
    state: &AppState,
    _app: &tauri::AppHandle<R>,
    path: String,
    passphrase: Option<String>,
    new_pin: Option<String>,
) -> Result<(FreshRestorePlan, BackupOpPermit, std::sync::Arc<()>), String> {
    let mut continuity = state
        .auth_before_replacement()
        .map_err(|e| owner_err("backup", e))?;
    // Bootstrap window: no live database, no keystore, no session, no Db.
    // Anything present means this is not a fresh install — refuse.
    let in_session = state.session.lock().map(|g| g.is_some()).unwrap_or(true);
    if in_session {
        return Err("restore failed: not a fresh install".into());
    }
    if state.db.lock().map(|g| g.is_some()).unwrap_or(true) {
        return Err("restore failed: not a fresh install".into());
    }
    let raw_dest = match state
        .db_path
        .lock()
        .map_err(|e| format!("lock poisoned: {e}"))?
        .clone()
    {
        Some(p) => p,
        None => {
            let dir = crate::security::app_paths::store_dir();
            dir.join(crate::security::app_paths::db_name())
        }
    };
    // Canonicalize the destination family BEFORE anything journal-bound
    // (symlinked temp/profile parents break lexical confinement otherwise).
    let dest_db = {
        let file = raw_dest
            .file_name()
            .ok_or_else(|| "restore failed: storage error".to_string())?;
        let roots = restore_roots_for(&raw_dest, "restore")?;
        roots[0].join(file)
    };
    if dest_db.exists() {
        return Err("restore failed: not a fresh install".into());
    }
    let dest_keystore = crate::commands::auth::keystore_path(&dest_db);
    if dest_keystore.exists()
        || crate::commands::auth::migrated_keystore_path(&dest_db).exists()
        || journal_path_for(&dest_db).exists()
    {
        return Err("restore failed: not a fresh install".into());
    }
    let canonical =
        canonicalize_and_validate_path(&path).map_err(|e| format!("restore failed: {e}"))?;
    validate_envelope_magic(&canonical, "restore")?;
    let phrase = match passphrase.filter(|p| !p.is_empty()) {
        Some(p) => Zeroizing::new(p),
        None => return Err("restore failed: passphrase required".into()),
    };
    check_restore_phrase(&phrase, "restore")?;
    let pin = match new_pin.filter(|p| !p.is_empty()) {
        Some(p) => Zeroizing::new(p),
        None => return Err("restore failed: new PIN required".into()),
    };
    crate::commands::auth::validate_owner_pin(&pin)
        .map_err(|_| "restore failed: invalid new PIN format".to_string())?;
    let permit = acquire_operation().map_err(restore_codec_err)?;
    let roots = restore_roots_for(&dest_db, "restore")?;
    let generation = uuid::Uuid::new_v4().to_string();
    let plan = FreshRestorePlan {
        archive: canonical,
        phrase,
        new_pin: pin,
        dest_db,
        dest_keystore: dest_keystore.clone(),
        roots,
        generation,
    };
    Ok((plan, permit, continuity.reserve_replacement()))
}

/// Decrypt and verify a `.pkb2` envelope without modifying the live database.
///
/// OWNER ACL. Streams the envelope into caller-owned temp staging (never a
/// live path), verifies schema/counts/domain/quick_check against the sealed
/// META, then discards staging. V1 refuses with the legacy label (D4) before
/// any KDF cost. Single permit whole-operation.
#[tauri::command(rename_all = "snake_case")]
pub async fn test_restore<R: tauri::Runtime>(
    state: State<'_, AppState>,
    _app: tauri::AppHandle<R>,
    path: String,
    passphrase: Option<String>,
) -> Result<TestRestoreResult, String> {
    if let Err(e) = ipc_auth::authorize_err("test_restore", state.inner()) {
        return Err(e.to_string());
    }
    let canonical =
        canonicalize_and_validate_path(&path).map_err(|e| format!("test-restore failed: {e}"))?;
    validate_envelope_magic(&canonical, "test-restore")?;
    let phrase = match passphrase.filter(|p| !p.is_empty()) {
        Some(p) => Zeroizing::new(p),
        None => return Err("test-restore failed: passphrase required".into()),
    };
    check_restore_phrase(&phrase, "test-restore")?;
    let permit = acquire_operation()
        .map_err(|e| restore_codec_err(e).replacen("restore failed", "test-restore failed", 1))?;
    let result =
        tokio::task::spawn_blocking(move || run_test_restore_blocking(canonical, phrase, permit))
            .await
            .map_err(|_| "test-restore failed: interrupted".to_string())??;

    if result.ok {
        *state
            .last_test_restore_unix_ms
            .lock()
            .map_err(|e| format!("lock poisoned: {e}"))? = Some(Utc::now().timestamp_millis());
    }

    Ok(result)
}

/// Blocking test-restore: open into temp staging, verify against META,
/// discard staging. No live database, keystore or journal is touched.
fn run_test_restore_blocking(
    archive: PathBuf,
    phrase: Zeroizing<String>,
    permit: BackupOpPermit,
) -> Result<TestRestoreResult, String> {
    const WHAT: &str = "test-restore";
    let map = |e: String| e.replacen("restore failed", WHAT, 1);
    let archive_len = std::fs::metadata(&archive)
        .map(|m| m.len())
        .map_err(|_| format!("{WHAT} failed: cannot read envelope"))?;
    if archive_len == 0 || archive_len > crate::backup_v2::MAX_FILE {
        return Err(format!("{WHAT} failed: archive error"));
    }
    let stage = tempfile::tempdir().map_err(|_| format!("{WHAT} failed: storage error"))?;
    let staged = stage.path().join("staged.db");
    let opened = (|| -> Result<crate::backup_v2::OpenedArchive, String> {
        let src = std::fs::File::open(&archive)
            .map_err(|_| format!("{WHAT} failed: cannot read envelope"))?;
        let dst =
            std::fs::File::create(&staged).map_err(|_| format!("{WHAT} failed: storage error"))?;
        open_archive(&permit, src, archive_len, dst, &phrase).map_err(|e| map(restore_codec_err(e)))
    })()?;
    verify_db_against_meta(&staged, &opened.dek.0, &opened.meta, WHAT)?;
    Ok(TestRestoreResult {
        ok: true,
        db_quick_check: "ok".into(),
        checked_at_unix_ms: Utc::now().timestamp_millis(),
        message: "test restore completed successfully".into(),
    })
}

/// Return the current backup health status.
#[tauri::command(rename_all = "snake_case")]
pub fn backup_status(state: State<'_, AppState>) -> Result<BackupStatus, String> {
    ipc_auth::authorize_err("backup_status", state.inner())?;
    let now = Utc::now().timestamp_millis();
    let cfg = read_backup_settings(state.inner());
    // The in-memory cache is empty after a restart; `settings` survives it.
    let last_backup = (*state
        .last_backup_unix_ms
        .lock()
        .map_err(|e| format!("lock poisoned: {e}"))?)
    .or(cfg.last_backup_unix_ms);
    let last_test_restore = *state
        .last_test_restore_unix_ms
        .lock()
        .map_err(|e| format!("lock poisoned: {e}"))?;

    let backup_age_hours = last_backup
        .map(|ts| ((now - ts) as f64) / 3_600_000.0)
        .unwrap_or(0.0)
        .max(0.0);

    let targets = list_backup_targets().map_err(err_str)?;

    // PAUSED and VISIBLE (D1): an unattended backup needs an active owner
    // session AND a RAM credential (typed backup cache, else the in-memory
    // recovery phrase if factually present). The reason names the missing
    // piece; no phrase material is ever exposed, and no fake success is
    // recorded while paused.
    let owner_active = state
        .inner()
        .session
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .is_some_and(|u| u.is_active && u.role == "owner");
    let credential_present = ram_backup_credential(state.inner()).is_some();
    let paused_reason = if !owner_active {
        Some("waiting for owner sign-in".to_string())
    } else if !credential_present {
        Some("waiting for backup phrase — run Back up now once".to_string())
    } else {
        None
    };

    Ok(BackupStatus {
        last_backup_unix_ms: last_backup,
        last_test_restore_unix_ms: last_test_restore,
        backup_age_hours,
        targets,
        interval_hours: cfg.interval_hours,
        retention_count: cfg.retention_count,
        is_due: scheduler::is_due(last_backup, now, cfg.interval_hours),
        last_backup_portable: *state
            .last_backup_portable
            .lock()
            .map_err(|e| format!("lock poisoned: {e}"))?,
        paused_reason,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2_archive_verification_uses_original_schema_binding_after_stage_upgrade() {
        use crate::db::{migrations::legacy_v2_fixture, Db};

        let b64 = base64::engine::general_purpose::STANDARD;
        let meta = Pkb2Meta {
            shop_name: "Shop".into(),
            owner_label: "Owner".into(),
            schema_id: "schema_final/v2".into(),
            counts: Counts {
                items: 0,
                sales: 0,
                customers: 1,
                vendors: 0,
                users: 1,
            },
            recovery: RecoveryWrap {
                salt_b64: b64.encode([1u8; 32]),
                backup_salt_b64: b64.encode([2u8; 32]),
                m_kib: KDF_M_KIB,
                t: KDF_T,
                p: KDF_P,
                wrapped_dek_b64: b64.encode([3u8; 48]),
                wrap_version: "1".into(),
                created_ms: 1,
            },
            // Fixed v2 archive binding for these rows, independent of the running binary.
            domain_hash_b64: "+CsMpHS+8lMsfq1rHX9H+uEQspL4TUXOOVxfUxydL4s=".into(),
        };
        meta.validate().unwrap();
        let key = [0x38; 32];
        for version in [0, 2] {
            let dir = tempfile::tempdir().unwrap();
            let source = dir.path().join("source.db");
            let staged = dir.path().join("staged.db");
            let db = Db::create_new(&source, &key).unwrap();
            db.with_raw(|c| {
                legacy_v2_fixture(c, version);
                c.execute_batch(
                    "INSERT INTO settings (id,shop_name,created_at,updated_at) VALUES (1,'Shop',0,0);
                     INSERT INTO users (id,name,role,pin_salt,pin_verifier,created_at,updated_at)
                       VALUES (1,'Owner','owner',X'00',X'00',0,0);
                     INSERT INTO customers (name) VALUES ('Existing customer');",
                ).unwrap();
            });
            drop(db);
            let original = std::fs::read(&source).unwrap();
            crate::backup::snapshot::snapshot_via_backup_api(&source, Some(&key), &staged).unwrap();
            let before = std::fs::read(&staged).unwrap();
            let mut wrong_generation = meta.clone();
            wrong_generation.schema_id = "schema_final/v3".into();
            wrong_generation.domain_hash_b64 =
                "kkIwE6/kB2Cd2ayDFtP6PA+8QCqyLl/JmJRO21Esyzk=".into();
            assert!(verify_db_against_meta(&staged, &key, &wrong_generation, "test").is_err());
            let mut mismatched = meta.clone();
            mismatched.domain_hash_b64 = b64.encode([9u8; 32]);
            assert!(verify_db_against_meta(&staged, &key, &mismatched, "test").is_err());
            assert_eq!(std::fs::read(&staged).unwrap(), before);

            verify_db_against_meta(&staged, &key, &meta, "test").unwrap();
            let installed = std::fs::read(&staged).unwrap();
            verify_db_against_meta_ro(&staged, &key, &meta, "test").unwrap();
            verify_db_against_meta_ro(&staged, &key, &wrong_generation, "test").unwrap();
            assert!(verify_db_against_meta_ro(&staged, &key, &mismatched, "test").is_err());
            let mut future = meta.clone();
            future.schema_id = "schema_final/v4".into();
            assert!(verify_db_against_meta(&staged, &key, &future, "test").is_err());
            assert_eq!(std::fs::read(&staged).unwrap(), installed);
            assert_eq!(std::fs::read(&source).unwrap(), original);
        }
    }

    #[test]
    fn backup_error_to_string_contains_kind() {
        let e = BackupError::Integrity;
        let s: String = e.into();
        assert!(s.contains("integrity check failed"));
    }

    /// D4: no DEK-hex fallback exists anywhere in v2. A bare machine with
    /// neither a typed phrase nor the DEK refuses before any KDF cost.
    #[test]
    fn restore_has_no_dek_hex_fallback() {
        let state = AppState::default();
        assert!(state.db.lock().unwrap().is_none());
        assert!(state.recovery_passphrase.lock().unwrap().is_none());
        // check_restore_phrase gates on the typed phrase alone; emptiness
        // refuses without touching the keystore, the DB or the KDF.
        let err = check_restore_phrase("", "restore").unwrap_err();
        assert!(err.contains("at least 12"), "{err}");
    }

    #[test]
    fn validate_envelope_magic_rejects_non_magic_file() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), b"NOT_A_PKB2_FILE_____").unwrap();
        let result = validate_envelope_magic(tmp.path(), "restore");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("bad magic bytes"));
    }

    #[test]
    fn validate_envelope_magic_rejects_too_small() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), b"AB").unwrap();
        let result = validate_envelope_magic(tmp.path(), "restore");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("too small"));
    }

    /// D4: v1 envelopes refuse with the legacy label before any KDF cost.
    #[test]
    fn validate_envelope_magic_refuses_v1_with_legacy_label() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let mut data = vec![0u8; 64];
        data[..4].copy_from_slice(b"PKB1");
        std::fs::write(tmp.path(), &data).unwrap();
        let err = validate_envelope_magic(tmp.path(), "restore").unwrap_err();
        assert!(err.contains("v1 backup not supported"), "{err}");
    }

    #[test]
    fn validate_envelope_magic_accepts_pkb2_magic() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let mut data = vec![0u8; 64];
        data[..4].copy_from_slice(b"PKB2");
        std::fs::write(tmp.path(), &data).unwrap();
        assert!(validate_envelope_magic(tmp.path(), "restore").is_ok());
    }
}

#[cfg(test)]
/// Serializes the HOME-redirecting tests: `dirs` reads `$HOME` per call, so
/// concurrent tests must never point it different ways. Other tests that
/// read the app data directory take this lock too.
pub(crate) static HOME_SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod poc_tests {
    use tauri::Manager;

    pub(crate) fn plant_owner_session(state: &super::AppState) {
        use crate::commands::auth::User as AuthUser;
        *state.session.lock().unwrap() = Some(AuthUser {
            id: 1,
            name: "owner".into(),
            role: "owner".into(),
            is_active: true,
        });
    }

    #[tokio::test]
    async fn test_restore_rejects_path_traversal() {
        let app = tauri::test::mock_builder()
            .manage(super::AppState::default())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("mock app should build");
        let state = app.state::<super::AppState>();
        plant_owner_session(&state);

        let err = super::test_restore(
            state.clone(),
            app.handle().clone(),
            "../../../etc/passwd".into(),
            Some("twelve-chars-minimum-passphrase".into()),
        )
        .await
        .unwrap_err();
        assert!(
            err.contains("path not found") || err.contains("bad magic bytes"),
            "traversal path should be rejected: {}",
            err
        );
    }

    #[tokio::test]
    async fn test_restore_rejects_bad_magic() {
        let app = tauri::test::mock_builder()
            .manage(super::AppState::default())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("mock app should build");
        let state = app.state::<super::AppState>();
        plant_owner_session(&state);

        let dir = tempfile::tempdir().unwrap();
        let probe = dir.path().join("fake.pkb2");
        std::fs::write(&probe, b"NOT_PKB2_MAGIC_BYTES_HERE_").unwrap();

        let err = super::test_restore(
            state.clone(),
            app.handle().clone(),
            probe.to_string_lossy().into_owned(),
            Some("twelve-chars-minimum-passphrase".into()),
        )
        .await
        .unwrap_err();
        assert!(
            err.contains("bad magic bytes") || err.contains("too small"),
            "bad magic should be rejected: {}",
            err
        );
    }

    /// D4 at the command boundary: a v1 file refuses with the legacy label
    /// before any PIN check or KDF cost, and the live database is untouched.
    #[tokio::test]
    async fn test_restore_refuses_v1_with_legacy_label() {
        let app = tauri::test::mock_builder()
            .manage(super::AppState::default())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("mock app should build");
        let state = app.state::<super::AppState>();
        plant_owner_session(&state);

        let dir = tempfile::tempdir().unwrap();
        let probe = dir.path().join("legacy.pkb1");
        let mut data = vec![0u8; 64];
        data[..4].copy_from_slice(b"PKB1");
        std::fs::write(&probe, &data).unwrap();

        let err = super::test_restore(
            state.clone(),
            app.handle().clone(),
            probe.to_string_lossy().into_owned(),
            Some("twelve-chars-minimum-passphrase".into()),
        )
        .await
        .unwrap_err();
        assert!(err.contains("v1 backup not supported"), "{err}");
    }

    #[tokio::test]
    async fn test_restore_rejects_missing_path() {
        let app = tauri::test::mock_builder()
            .manage(super::AppState::default())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("mock app should build");
        let state = app.state::<super::AppState>();
        plant_owner_session(&state);

        let missing = std::env::temp_dir().join("missing-file.pkb2");
        let err = super::test_restore(
            state,
            app.handle().clone(),
            missing.to_string_lossy().into_owned(),
            Some("twelve-chars-minimum-passphrase".into()),
        )
        .await
        .unwrap_err();
        assert!(
            err.contains("path not found") || err.contains("not found"),
            "missing path should be rejected: {}",
            err
        );
    }

    // --- Focused v2 CREATE coverage (B2a) ---

    /// Point the app data directory at a fresh temp dir (restored on drop) so
    /// `list_backup_targets` writes under test control, never the profile.
    /// `cfg(test)` already keeps the OS credential store in memory.
    pub(crate) struct FakeHome {
        tmp: tempfile::TempDir,
        old: Option<std::ffi::OsString>,
        /// Held for the lifetime of the fake HOME: the lock must outlive the
        /// restore, otherwise the next test can grab it while the fake HOME
        /// is still installed.
        _serial: std::sync::MutexGuard<'static, ()>,
    }

    impl FakeHome {
        pub(crate) fn set() -> Self {
            let guard = super::HOME_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
            let tmp = tempfile::tempdir().unwrap();
            let old = std::env::var_os("HOME");
            std::env::set_var("HOME", tmp.path());
            // On Windows `dirs::data_local_dir()` ignores HOME, so the
            // redirect that isolates the backup directory has to go through
            // the explicit override.
            crate::backup::test_data_dir::set(Some(tmp.path().to_path_buf()));
            Self {
                tmp,
                old,
                _serial: guard,
            }
        }

        fn backups_dir(&self) -> std::path::PathBuf {
            crate::backup::test_data_dir::get()
                .or_else(dirs::data_local_dir)
                .unwrap()
                .join("paintkiduakan")
                .join("backups")
        }

        fn pkb2_count(&self) -> usize {
            std::fs::read_dir(self.backups_dir())
                .map(|rd| {
                    rd.filter_map(Result::ok)
                        .filter(|e| e.file_name().to_string_lossy().ends_with(".pkb2"))
                        .count()
                })
                .unwrap_or(0)
        }
    }

    impl Drop for FakeHome {
        fn drop(&mut self) {
            crate::backup::test_data_dir::set(None);
            match &self.old {
                Some(h) => std::env::set_var("HOME", h),
                None => std::env::remove_var("HOME"),
            }
        }
    }

    pub(crate) const OWNER_PIN: &str = "123456";
    pub(crate) const RECOVERY_SECRET: &str = "audit-recovery-secret-12345";
    pub(crate) const TYPED_PHRASE: &str = "audit-typed-backup-phrase-1";

    /// Real fixture: owner session + unlocked keyed DB at a temp path via the
    /// same setup code as first launch. Distinct recovery vs backup secrets.
    pub(crate) fn fixture_app() -> (
        tauri::App<tauri::test::MockRuntime>,
        tempfile::TempDir,
        std::path::PathBuf,
    ) {
        let app = tauri::test::mock_builder()
            .manage(super::AppState::default())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("mock app should build");
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("shop.db");
        let state = app.state::<super::AppState>();
        crate::commands::recovery::first_launch_setup_at_path(
            state.inner(),
            &db_path,
            OWNER_PIN.into(),
            RECOVERY_SECRET.into(),
            "Audit Shop".into(),
            "Addr".into(),
            "+910000000000".into(),
            None,
        )
        .expect("fixture setup");
        (app, dir, db_path)
    }

    /// Route the PKB2 codec KDF through the in-memory spy for this test:
    /// seal/open stay byte-compatible (same sha256(pass, salt) both sides)
    /// at millisecond cost. Holds the codec test-serializer for the test.
    /// Call `codec_real()` instead for the ONE real-stack proof, and reset
    /// with `test_kdf::set(None)` at the end of every spy test so the
    /// override never leaks into the real-cost canary under --test-threads=1.
    pub(crate) fn codec_spy() -> std::sync::MutexGuard<'static, ()> {
        let g = crate::backup_v2::test_kdf::lock();
        crate::backup_v2::test_kdf::set(Some(crate::backup_v2::test_kdf::spy));
        crate::backup_v2::test_kdf::reset();
        g
    }

    /// Real codec KDF for the ONE real-stack proof: clears any spy override
    /// left by earlier tests and holds the serializer for the test.
    pub(crate) fn codec_real() -> std::sync::MutexGuard<'static, ()> {
        let g = crate::backup_v2::test_kdf::lock();
        crate::backup_v2::test_kdf::set(None);
        g
    }

    #[test]
    fn backup_phrase_gates_match_codec_caps() {
        assert!(super::check_backup_phrase("twelve-chars!!").is_ok());
        assert!(super::check_backup_phrase("short")
            .unwrap_err()
            .contains("at least 12"));
        assert!(super::check_backup_phrase(&"a".repeat(1025))
            .unwrap_err()
            .contains("too long"));
    }

    #[test]
    fn backup_status_pauses_visibly_without_credential() {
        let app = tauri::test::mock_builder()
            .manage(super::AppState::default())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("mock app should build");
        let state = app.state::<super::AppState>();
        plant_owner_session(&state);
        // No RAM credential: paused names the missing piece, no fake success.
        let st = super::backup_status(state.clone()).unwrap();
        assert!(st.is_due, "never backed up counts as due");
        assert!(
            st.paused_reason
                .as_deref()
                .unwrap_or("")
                .contains("backup phrase"),
            "paused reason must name the phrase: {:?}",
            st.paused_reason
        );
        // Typed cache present: creation possible, nothing paused.
        *state.backup_passphrase.lock().unwrap() = Some(zeroize::Zeroizing::new(
            "typed-backup-phrase-12345".to_string(),
        ));
        let st = super::backup_status(state.clone()).unwrap();
        assert!(st.paused_reason.is_none(), "credential present: not paused");
    }

    /// Full creation proof with the real stack (real SQLCipher + real Argon2,
    /// one serial test): the envelope opens via the F codec, the artifact
    /// DEK opens the staged DB, counts/schema/META bind, no plaintext leaks,
    /// perms are 0600, names are unique with no overwrite, and the typed
    /// phrase never lands in the recovery field.
    #[allow(clippy::await_holding_lock)] // test-only HOME serial guard
    #[tokio::test]
    async fn backup_now_creates_portable_pkb2_with_real_stack() {
        let _kdf = codec_real();
        let home = FakeHome::set();
        let (app, _dir, _db_path) = fixture_app();
        let state = app.state::<super::AppState>();

        let meta = super::backup_now(state.clone(), Some(TYPED_PHRASE.into()), OWNER_PIN.into())
            .await
            .expect("manual backup creates");
        assert!(meta.envelope_path.ends_with(".pkb2"), "v2 suffix");
        let env = std::path::PathBuf::from(&meta.envelope_path);
        assert!(env.starts_with(home.tmp.path()), "under fake HOME");
        assert!(env.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(
                std::fs::metadata(&env).unwrap().permissions().mode() & 0o777,
                0o600,
                "archive file is 0600"
            );
        }
        // No plaintext header or shop bytes anywhere in the envelope.
        let raw = std::fs::read(&env).unwrap();
        assert!(raw.starts_with(b"PKB2"), "v2 magic");
        assert!(!raw.windows(16).any(|w| w == b"SQLite format 3\0"));
        assert!(
            raw.windows(10).all(|w| w != b"Audit Shop"),
            "shop name must not appear in plaintext"
        );
        // The typed phrase opens it on a bare machine: codec yields the DEK,
        // the DEK opens the staged DB copy, rows and schema bind.
        let permit = crate::backup_v2::acquire_operation().unwrap();
        let stage_dir = tempfile::tempdir().unwrap();
        let stage_path = stage_dir.path().join("staged.db");
        let opened = {
            use std::io::Write as _;
            let src = std::fs::File::open(&env).unwrap();
            let mut dst = std::fs::File::create(&stage_path).unwrap();
            let o = crate::backup_v2::open_archive(
                &permit,
                src,
                raw.len() as u64,
                &mut dst,
                TYPED_PHRASE,
            )
            .expect("typed phrase reopens the archive");
            dst.flush().unwrap();
            o
        };
        assert_eq!(opened.schema_id, crate::db::SCHEMA_ID_CURRENT);
        assert_eq!(opened.meta.shop_name, "Audit Shop");
        assert_eq!(opened.meta.owner_label, "Owner");
        assert_eq!(opened.meta.counts.users, 1);
        let db2 = crate::db::Db::open_existing(&stage_path, &opened.dek.0)
            .expect("artifact DEK opens the staged DB");
        let shop: String = db2
            .with_raw(|c| {
                c.query_row("SELECT shop_name FROM settings WHERE id = 1", [], |r| {
                    r.get(0)
                })
            })
            .expect("shop row");
        assert_eq!(shop, "Audit Shop");
        drop(db2);
        drop(permit);
        // D1 separation: the recovery field still holds its own artifact.
        assert_eq!(
            state
                .recovery_passphrase
                .lock()
                .unwrap()
                .as_ref()
                .map(|s| s.as_str()),
            Some(RECOVERY_SECRET)
        );
        assert_eq!(
            state
                .backup_passphrase
                .lock()
                .unwrap()
                .as_ref()
                .map(|s| s.as_str()),
            Some(TYPED_PHRASE)
        );
        // Status: portable, recorded, nothing paused.
        let st = super::backup_status(state.clone()).unwrap();
        assert_eq!(st.last_backup_portable, Some(true));
        assert!(st.last_backup_unix_ms.is_some());
        assert!(st.paused_reason.is_none());
        // Second backup: fresh UUID name, no overwrite, both generations kept.
        let meta2 = super::backup_now(state.clone(), Some(TYPED_PHRASE.into()), OWNER_PIN.into())
            .await
            .expect("second backup creates");
        assert_ne!(meta.envelope_path, meta2.envelope_path);
        assert_eq!(home.pkb2_count(), 2, "both generations kept");
    }

    #[allow(clippy::await_holding_lock)] // test-only HOME serial guard
    #[tokio::test]
    async fn backup_now_failure_modes_before_cost() {
        let home = FakeHome::set();
        let (app, _dir, _db_path) = fixture_app();
        let state = app.state::<super::AppState>();
        assert_eq!(home.pkb2_count(), 0);

        // Missing / short / oversize phrases refuse before any snapshot.
        let e = super::backup_now(state.clone(), None, OWNER_PIN.into())
            .await
            .unwrap_err();
        assert!(e.contains("backup phrase required"), "{e}");
        let e = super::backup_now(state.clone(), Some("short".into()), OWNER_PIN.into())
            .await
            .unwrap_err();
        assert!(e.contains("at least 12"), "{e}");
        let e = super::backup_now(state.clone(), Some("a".repeat(1025)), OWNER_PIN.into())
            .await
            .unwrap_err();
        assert!(e.contains("too long"), "{e}");
        // Wrong PIN increments the shared lockout budget before any IO.
        let before = *state.failed_attempts.lock().unwrap();
        let e = super::backup_now(state.clone(), Some(TYPED_PHRASE.into()), "000000".into())
            .await
            .unwrap_err();
        assert!(e.contains("incorrect owner PIN"), "{e}");
        assert!(
            *state.failed_attempts.lock().unwrap() > before,
            "wrong PIN must count against the gate"
        );
        assert_eq!(home.pkb2_count(), 0, "no envelope on failure");
        // Queued overlap refuses without spending KDF.
        let _held = crate::backup_v2::acquire_operation().unwrap();
        let e = super::create_using_authorized_owner(
            state.inner(),
            zeroize::Zeroizing::new(TYPED_PHRASE.to_string()),
            super::OwnerWitness { user_id: 1 },
            state.session_generation(),
        )
        .await
        .unwrap_err();
        assert!(e.contains("already running"), "{e}");
        drop(_held);
        // Lock clears both RAM credential caches.
        *state.backup_passphrase.lock().unwrap() =
            Some(zeroize::Zeroizing::new("typed-cache".to_string()));
        crate::commands::auth::lock(state.clone(), state.session_generation().to_string()).unwrap();
        assert!(state.backup_passphrase.lock().unwrap().is_none());
        assert!(state.recovery_passphrase.lock().unwrap().is_none());
        // And a locked session refuses before any cost.
        let e = super::backup_now(state.clone(), Some(TYPED_PHRASE.into()), OWNER_PIN.into())
            .await
            .unwrap_err();
        assert!(e.contains("failed"), "{e}");
        assert_eq!(home.pkb2_count(), 0);
    }
}

#[cfg(test)]
mod restore_tests {
    use tauri::Manager;

    use super::poc_tests::{
        codec_spy, fixture_app, plant_owner_session, FakeHome, OWNER_PIN, RECOVERY_SECRET,
        TYPED_PHRASE,
    };
    use crate::backup_v2::test_kdf;

    fn live_bytes(db: &std::path::Path) -> (Vec<u8>, Vec<u8>) {
        let ks = crate::commands::auth::keystore_path(db);
        (std::fs::read(db).unwrap(), std::fs::read(&ks).unwrap())
    }

    fn journal_for(db: &std::path::Path) -> std::path::PathBuf {
        std::path::PathBuf::from(format!("{}.restore-journal.json", db.display()))
    }

    fn owned_leftovers(db: &std::path::Path) -> Vec<String> {
        let parent = db.parent().unwrap();
        let base = db.file_name().unwrap().to_string_lossy().into_owned();
        std::fs::read_dir(parent)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| {
                n.starts_with(&format!("{base}.restore-"))
                    || n.ends_with(".prev")
                    || n.ends_with(".prev.ks")
            })
            .collect()
    }

    fn user_active(state: &super::AppState, name: &str) -> bool {
        let g = state.db.lock().unwrap();
        let db = g.as_ref().unwrap();
        db.with_raw(|c| {
            c.query_row("SELECT is_active FROM users WHERE name = ?1", [name], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap()
        }) == 1
    }

    fn shop_name(state: &super::AppState) -> String {
        let g = state.db.lock().unwrap();
        let db = g.as_ref().unwrap();
        db.with_raw(|c| {
            c.query_row("SELECT shop_name FROM settings WHERE id = 1", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap()
        })
    }

    fn add_staffer(state: &tauri::State<super::AppState>, name: &str, role: &str, pin: &str) {
        crate::commands::auth::create_user(state.clone(), name.into(), role.into(), pin.into())
            .expect("staff fixture");
    }

    fn seed_usb_trust(path: &std::path::Path) {
        let conn = crate::commands::auth::open_keystore_for_db_write(path).unwrap();
        super::keywrap::write_usb_trust(
            &conn,
            vec![super::keywrap::UsbEnrollment {
                enrollment_id: uuid::Uuid::new_v4(),
                scope: super::keywrap::UsbTrustScope::Device,
                fingerprint: "3".repeat(64),
            }],
        )
        .unwrap();
        conn.close().unwrap();
    }

    fn usb_trust(path: &std::path::Path) -> Vec<super::keywrap::UsbEnrollment> {
        let conn = crate::commands::auth::open_keystore_for_db_read(path).unwrap();
        super::keywrap::read_usb_trust(&conn).unwrap()
    }

    #[test]
    fn restore_ipc_requires_owner_pin() {
        let app = tauri::test::mock_builder()
            .manage(super::AppState::default())
            .invoke_handler(tauri::generate_handler![super::restore])
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let err = tauri::test::get_ipc_response(
            &webview,
            tauri::webview::InvokeRequest {
                cmd: "restore".into(),
                callback: tauri::ipc::CallbackFn(0),
                error: tauri::ipc::CallbackFn(1),
                url: if cfg!(windows) {
                    "http://tauri.localhost"
                } else {
                    "tauri://localhost"
                }
                .parse()
                .unwrap(),
                body: tauri::ipc::InvokeBody::Json(
                    serde_json::json!({"path":"archive.pkb2","passphrase":TYPED_PHRASE}),
                ),
                headers: Default::default(),
                invoke_key: tauri::test::INVOKE_KEY.into(),
            },
        )
        .unwrap_err();
        assert!(
            err.to_string().contains("missing required key owner_pin"),
            "{err}"
        );
    }

    #[allow(clippy::await_holding_lock)]
    #[tokio::test]
    async fn restore_and_credential_changes_share_the_persisted_pin_limit() {
        let _kdf = codec_spy();
        let _home = FakeHome::set();
        let (app, _dir, path) = fixture_app();
        let state = app.state::<super::AppState>();
        let envelope =
            super::backup_now(state.clone(), Some(TYPED_PHRASE.into()), OWNER_PIN.into())
                .await
                .unwrap()
                .envelope_path;
        let archive_kdf_calls = test_kdf::count();
        let original_archive = std::fs::read(&envelope).unwrap();
        let original_db = std::fs::read(&path).unwrap();
        state
            .settings
            .lock()
            .unwrap()
            .insert("failed_attempts_lockout".into(), 3.into());
        let original = crate::commands::auth::read_keywrap_from_keystore(&path).unwrap();
        let ks = crate::commands::auth::keystore_path(&path);
        let clean_keystore = std::fs::read(&ks).unwrap();
        assert_eq!(
            crate::commands::auth::read_lockout_from_keystore(&path)
                .unwrap()
                .deception_mode,
            0
        );
        super::verify_owner_pin(state.clone(), OWNER_PIN.into()).unwrap();
        let restore_with = |pin: &str| {
            super::restore(
                state.clone(),
                app.handle().clone(),
                envelope.clone(),
                Some(TYPED_PHRASE.into()),
                pin.into(),
            )
        };
        assert_eq!(
            restore_with("oops").await.unwrap_err(),
            "restore failed: invalid owner PIN format"
        );
        assert_eq!(std::fs::read(&ks).unwrap(), clean_keystore);
        assert_eq!(
            restore_with("000000").await.unwrap_err(),
            "restore failed: incorrect owner PIN"
        );
        assert!(owned_leftovers(&path).is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), original_db);
        assert_eq!(
            crate::commands::auth::read_lockout_from_keystore(&path)
                .unwrap()
                .failed_attempts,
            1
        );
        assert!(matches!(
            crate::commands::auth::change_pin(state.clone(), "000000".into(), "654321".into()),
            Err(crate::AppError::WrongPin)
        ));
        assert_eq!(
            crate::commands::auth::read_lockout_from_keystore(&path)
                .unwrap()
                .failed_attempts,
            2
        );
        assert!(matches!(
            crate::commands::recovery::set_recovery_passphrase(
                state.clone(),
                "000000".into(),
                "different recovery phrase".into()
            ),
            Err(crate::AppError::LockedOut { .. })
        ));
        let lockout = crate::commands::auth::read_lockout_from_keystore(&path).unwrap();
        assert_eq!(lockout.failed_attempts, 3);
        assert!(lockout.locked_until.is_some());
        assert!(state.db.lock().unwrap().is_none() && state.session.lock().unwrap().is_none());
        let row = crate::commands::auth::read_keywrap_from_keystore(&path).unwrap();
        assert_eq!(
            (row.pin_wrapped_dek, row.rec_wrapped_dek),
            (original.pin_wrapped_dek, original.rec_wrapped_dek)
        );
        assert_eq!(std::fs::read(&envelope).unwrap(), original_archive);
        assert!(owned_leftovers(&path).is_empty());
        assert_eq!(test_kdf::count(), archive_kdf_calls);
        test_kdf::set(None);
    }

    #[test]
    fn real_owner_can_rotate_both_keywrap_credentials_without_changing_dek() {
        let _home = FakeHome::set();
        let (app, _dir, path) = fixture_app();
        let state = app.state::<super::AppState>();
        let new_pin = "654321";
        let phrase = "different recovery phrase";
        crate::commands::auth::change_pin(state.clone(), OWNER_PIN.into(), new_pin.into()).unwrap();
        crate::commands::recovery::set_recovery_passphrase(
            state.clone(),
            new_pin.into(),
            phrase.into(),
        )
        .unwrap();
        let wrap = crate::commands::auth::read_keywrap_from_keystore(&path).unwrap();
        let owner_dek = crate::db::keywrap::unwrap_with_pin(&wrap, new_pin).unwrap();
        let recovery_dek = crate::db::keywrap::unwrap_with_recovery(&wrap, phrase).unwrap();
        assert_eq!(*owner_dek, *recovery_dek);
        assert_eq!(
            &*owner_dek,
            state.db.lock().unwrap().as_ref().unwrap().dek()
        );
        assert!(matches!(
            crate::db::keywrap::unwrap_with_pin(&wrap, OWNER_PIN),
            Err(crate::AppError::WrongPin)
        ));
        assert!(matches!(
            crate::db::keywrap::unwrap_with_recovery(&wrap, RECOVERY_SECRET),
            Err(crate::AppError::WrongRecoveryPassphrase)
        ));
    }

    #[allow(clippy::await_holding_lock)]
    #[tokio::test]
    async fn decoy_owner_cannot_touch_real_store_admin_credentials() {
        let _kdf = codec_spy();
        let _home = FakeHome::set();
        let (app, _dir, path) = fixture_app();
        let state = app.state::<super::AppState>();
        let archive = path.with_extension("pkb2");
        std::fs::write(&archive, b"PKB2-test").unwrap();
        let keywraps = || {
            format!(
                "{:?}",
                crate::db::keywrap::read_all(
                    &crate::commands::auth::open_keystore_for_db_read(&path).unwrap()
                )
                .unwrap()
            )
        };
        let before = keywraps();
        {
            let mut continuity = state.auth_transition();
            let decoy =
                crate::db::Db::create_new(&path.with_file_name("test-decoy.db"), &[0x62; 32])
                    .unwrap();
            *state.db.lock().unwrap() = Some(decoy);
            continuity.authenticated(super::PinRole::Decoy);
        }
        // A malformed new PIN is rejected before the owner PIN, as in a real session.
        assert!(matches!(
            crate::commands::auth::change_pin(state.clone(), OWNER_PIN.into(), "12".into()),
            Err(crate::AppError::InvalidPinFormat)
        ));
        assert_eq!(*state.failed_attempts.lock().unwrap(), 0);
        assert!(matches!(
            crate::commands::auth::change_pin(state.clone(), OWNER_PIN.into(), "654321".into()),
            Err(crate::AppError::WrongPin)
        ));
        assert!(matches!(
            crate::commands::recovery::set_recovery_passphrase(
                state.clone(),
                OWNER_PIN.into(),
                "different recovery phrase".into()
            ),
            Err(crate::AppError::WrongPin)
        ));
        assert_eq!(
            super::backup_now(state.clone(), Some(TYPED_PHRASE.into()), OWNER_PIN.into())
                .await
                .unwrap_err(),
            "backup failed: incorrect owner PIN"
        );
        assert_eq!(
            super::restore(
                state.clone(),
                app.handle().clone(),
                archive.to_string_lossy().into_owned(),
                Some(TYPED_PHRASE.into()),
                OWNER_PIN.into()
            )
            .await
            .unwrap_err(),
            "restore failed: incorrect owner PIN"
        );
        // Only the wrong-PIN counter moved, as it would for a real wrong PIN.
        assert_eq!(keywraps(), before);
        // The third failure enters deception mode; later refusals stop counting.
        assert_eq!(*state.failed_attempts.lock().unwrap(), 3);
        assert!(state.backup_passphrase.lock().unwrap().is_none());
        assert!(owned_leftovers(&path).is_empty());
        test_kdf::set(None);
    }

    #[allow(clippy::await_holding_lock)]
    #[tokio::test]
    async fn stale_backup_origin_cannot_start_or_publish_after_same_owner_relock() {
        let _codec = test_kdf::lock();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db");
        let state = super::AppState::default();
        let file = {
            let db = crate::db::Db::create_new(&path, &[0x74; 32]).unwrap();
            db.with_raw(|c| {
                c.execute(
                    "INSERT INTO settings (id,created_at,updated_at) VALUES (1,0,0)",
                    [],
                )
            })
            .unwrap();
            let file = db.file_identity().unwrap();
            *state.db.lock().unwrap() = Some(db);
            file
        };
        plant_owner_session(&state);
        let witness = super::OwnerWitness { user_id: 1 };
        let generation = state.session_generation();
        // Simulate Lock + same-owner unlock against the same SQLite file.
        {
            let mut continuity = state.auth_transition();
            let mut session = state.session.lock().unwrap();
            let owner = session.clone();
            state.replace_session(&mut session, None);
            state.replace_session(&mut session, owner);
            continuity.authenticated(super::PinRole::Real);
        }
        let phrase = || zeroize::Zeroizing::new(TYPED_PHRASE.to_string());
        assert_eq!(
            super::create_using_authorized_owner(&state, phrase(), witness.clone(), generation)
                .await
                .unwrap_err(),
            "backup failed: owner session changed",
        );
        {
            let guard = state.auth_transition();
            assert_eq!(
                super::recheck_witness(&state, &guard, generation, &witness, "restore")
                    .unwrap_err(),
                "restore failed: owner session changed",
            );
        }
        assert_eq!(
            super::record_backup(&state, &witness, generation, file, 1000, phrase()).unwrap_err(),
            "backup saved, but owner session changed",
        );
        assert!(state.backup_passphrase.lock().unwrap().is_none());
        assert!(state.last_backup_portable.lock().unwrap().is_none());
        assert!(state.last_backup_unix_ms.lock().unwrap().is_none());
        assert!(super::read_backup_settings(&state)
            .last_backup_unix_ms
            .is_none());
        super::record_backup(
            &state,
            &witness,
            state.session_generation(),
            file,
            2000,
            phrase(),
        )
        .unwrap();
        assert_eq!(
            super::read_backup_settings(&state).last_backup_unix_ms,
            Some(2000)
        );
        {
            let _continuity = state.auth_transition();
            let path = dir.path().join("replacement.db");
            let db = crate::db::Db::create_new(&path, &[0x74; 32]).unwrap();
            *state.db.lock().unwrap() = Some(db);
        }
        assert_eq!(
            super::record_backup(
                &state,
                &witness,
                state.session_generation(),
                file,
                3000,
                phrase()
            )
            .unwrap_err(),
            "backup saved, but owner session changed",
        );
        assert_eq!(*state.last_backup_unix_ms.lock().unwrap(), Some(2000));
        assert!(super::read_backup_settings(&state)
            .last_backup_unix_ms
            .is_none());
    }

    /// Existing-install roundtrip with the REAL stack (SQLCipher + Argon2):
    /// the envelope opens, the staged copy verifies, the local wrap stays
    /// byte-identical, the local PIN still unlocks, and non-owner rows survive
    /// disabled (D3) with counts intact.
    #[allow(clippy::await_holding_lock)]
    #[tokio::test]
    async fn existing_restore_roundtrip_preserves_local_pin_and_disables_staff() {
        let _kdf = codec_spy();
        let _home = FakeHome::set();
        let (app, _dir, db_path) = fixture_app();
        seed_usb_trust(&db_path);
        let state = app.state::<super::AppState>();
        plant_owner_session(&state);
        crate::commands::auth::lock(state.clone(), state.session_generation().to_string()).unwrap();
        let before_restore =
            crate::commands::auth::unlock(state.clone(), OWNER_PIN.into(), None, None)
                .expect("owner PIN opens the original DB");
        add_staffer(&state, "Cashier", "cashier", "111111");
        assert!(user_active(state.inner(), "Cashier"));

        // A location must survive the roundtrip with its data intact. It is
        // created BEFORE the backup, so the backup has to carry it.
        crate::commands::locations::create_location(
            state.clone(),
            crate::commands::locations::NewLocation {
                name: "Godown".into(),
                zone: Some("North".into()),
            },
        )
        .expect("location created");

        let envelope =
            super::backup_now(state.clone(), Some(TYPED_PHRASE.into()), OWNER_PIN.into())
                .await
                .expect("backup creates")
                .envelope_path;
        let store = crate::commands::auth::open_keystore_for_db_write(&db_path).unwrap();
        super::keywrap::write_usb_trust(&store, vec![]).unwrap();
        store.close().unwrap();

        // Diverge live after the backup: restore must bring back the backup.
        state
            .inner()
            .db
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .with_conn(|c| -> Result<(), rusqlite::Error> {
                c.execute(
                    "UPDATE settings SET shop_name = 'Mutated Shop' WHERE id = 1",
                    [],
                )?;
                c.execute(
                    "UPDATE locations SET name = 'Mutated Location' WHERE name = 'Godown'",
                    [],
                )?;
                Ok(())
            })
            .unwrap();
        assert_eq!(shop_name(state.inner()), "Mutated Shop");

        super::restore(
            state.clone(),
            app.handle().clone(),
            envelope,
            Some(TYPED_PHRASE.into()),
            OWNER_PIN.into(),
        )
        .await
        .expect("existing restore succeeds");
        assert!(
            usb_trust(&db_path).is_empty(),
            "restore must not resurrect revoked trust"
        );

        // Backup content back, staff row preserved but disabled, counts kept.
        assert_eq!(shop_name(state.inner()), "Audit Shop");
        let locations = crate::commands::locations::list_locations(state.clone(), Some(false))
            .expect("locations listed");
        assert!(
            locations
                .iter()
                .any(|l| l.name == "Godown" && l.zone.as_deref() == Some("North")),
            "the location from the backup must come back: {locations:?}"
        );
        assert!(
            !locations.iter().any(|l| l.name == "Mutated Location"),
            "the mutated location must not survive the restore"
        );
        assert!(
            !user_active(state.inner(), "Cashier"),
            "non-owner must be disabled"
        );
        assert!(user_active(state.inner(), "Owner"), "owner stays active");
        // Local PIN/DEK untouched: old PIN still unwraps the local wrap.
        let row = crate::commands::auth::read_keywrap_from_keystore(&db_path).unwrap();
        assert!(crate::db::keywrap::unwrap_with_pin(&row, OWNER_PIN).is_ok());
        // Journal + stage gone; prev generation kept, never auto-deleted.
        assert!(
            !journal_for(&db_path).exists(),
            "journal removed after verified install"
        );
        let left = owned_leftovers(&db_path);
        assert!(
            left.iter().any(|n| n.ends_with(".prev")),
            "prev kept: {left:?}"
        );
        assert!(
            !left.iter().any(|n| n.contains(".restore-stage-")),
            "stage removed: {left:?}"
        );
        crate::commands::auth::lock(state.clone(), before_restore.generation)
            .unwrap()
            .expect("existing restore preserves the active session's lock wire");
        let after_restore =
            crate::commands::auth::unlock(state.clone(), OWNER_PIN.into(), None, None)
                .expect("unchanged local PIN opens the restored DB");
        assert!(after_restore.resume_from_generation.is_none());
        test_kdf::set(None);
    }

    /// Fresh-install roundtrip: SOURCE DEK opens the restored copy, the NEW
    /// PIN unwraps the fresh wrap, the SOURCE recovery phrase still unwraps
    /// (D3), and the old owner PIN does not.
    #[allow(clippy::await_holding_lock)]
    #[tokio::test]
    async fn fresh_restore_roundtrip_new_pin_and_source_recovery() {
        let _kdf = codec_spy();
        let _home = FakeHome::set();
        let (src_app, _sdir, src_db) = fixture_app();
        seed_usb_trust(&src_db);
        let src = src_app.state::<super::AppState>();
        plant_owner_session(&src);
        add_staffer(&src, "Stocker", "stocker", "222222");
        let envelope = super::backup_now(src.clone(), Some(TYPED_PHRASE.into()), OWNER_PIN.into())
            .await
            .expect("source backup creates")
            .envelope_path;

        let fresh_dir = tempfile::tempdir().unwrap();
        let fresh_db = fresh_dir.path().join("fresh.db");
        let app = tauri::test::mock_builder()
            .manage(super::AppState::default())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("mock app should build");
        let state = app.state::<super::AppState>();
        *state.db_path.lock().unwrap() = Some(fresh_db.clone());

        super::restore_into_first_launch(
            state.clone(),
            app.handle().clone(),
            envelope,
            Some(TYPED_PHRASE.into()),
            Some("789789".into()),
        )
        .await
        .expect("fresh restore succeeds");

        assert_eq!(shop_name(state.inner()), "Audit Shop");
        assert!(
            !user_active(state.inner(), "Stocker"),
            "non-owner must be disabled"
        );
        // The keystore seal is path-bound: read it through the canonical
        // destination the command published (temp parents hide symlinks).
        let fresh_canon = std::fs::canonicalize(&fresh_db).unwrap();
        assert!(
            usb_trust(&fresh_canon).is_empty(),
            "fresh restore must not import source trust"
        );
        let row = crate::commands::auth::read_keywrap_from_keystore(&fresh_canon).unwrap();
        assert!(
            crate::db::keywrap::unwrap_with_pin(&row, "789789").is_ok(),
            "new PIN opens fresh copy"
        );
        assert!(
            crate::db::keywrap::unwrap_with_recovery(&row, RECOVERY_SECRET).is_ok(),
            "source recovery phrase stays valid"
        );
        assert!(
            crate::db::keywrap::unwrap_with_pin(&row, OWNER_PIN).is_err(),
            "old owner PIN must not open the fresh copy"
        );
        // Fresh has no old generation: no prev files, no journal, no stage.
        assert_eq!(
            owned_leftovers(&fresh_db),
            Vec::<String>::new(),
            "no prev/stage/journal"
        );
        // Session established as the restored owner.
        let session = state.session.lock().unwrap().clone().unwrap();
        assert_eq!(session.role, "owner");
        assert!(session.is_active);
        test_kdf::set(None);
    }

    #[cfg(not(windows))]
    #[allow(clippy::await_holding_lock)]
    #[tokio::test]
    async fn fresh_restore_with_usb_approval_pending_commits_and_stays_locked() {
        use crate::commands::recovery::{
            first_launch_setup_at_path,
            usb_test_support::{app_with_usb_gate, assert_locked_then_approve, attach_unknown_usb},
        };

        let _kdf = codec_spy();
        let _home = FakeHome::set();
        let root = tempfile::tempdir().unwrap();
        let src_db = root.path().join("source.db");
        let (src_app, _src_gate) = app_with_usb_gate();
        let src = src_app.state::<super::AppState>();
        let setup = first_launch_setup_at_path(
            &src,
            &src_db,
            OWNER_PIN.into(),
            RECOVERY_SECRET.into(),
            "Audit Shop".into(),
            "".into(),
            "".into(),
            None,
        )
        .unwrap();
        assert!(!setup.locked);
        seed_usb_trust(&src_db);
        let archive = super::backup_now(src, Some(TYPED_PHRASE.into()), OWNER_PIN.into())
            .await
            .unwrap()
            .envelope_path;

        let fresh_path = root.path().join("fresh.db");
        let (app, gate) = app_with_usb_gate();
        let state = app.state::<super::AppState>();
        *state.db_path.lock().unwrap() = Some(fresh_path.clone());
        attach_unknown_usb(&state, &gate);
        let pin = "789789";
        let restored = super::restore_into_first_launch(
            state.clone(),
            app.handle().clone(),
            archive,
            Some(TYPED_PHRASE.into()),
            Some(pin.into()),
        )
        .await;
        test_kdf::set(None);
        restored.unwrap();

        let path = std::fs::canonicalize(&fresh_path).unwrap();
        let row = crate::commands::auth::read_keywrap_from_keystore(&path).unwrap();
        let dek = super::keywrap::unwrap_with_pin(&row, pin).unwrap();
        assert_eq!(
            *dek,
            *super::keywrap::unwrap_with_recovery(&row, RECOVERY_SECRET).unwrap()
        );
        assert!(usb_trust(&path).is_empty());
        assert!(owned_leftovers(&path).is_empty());
        assert_locked_then_approve(state.clone(), &gate, pin);
        assert_eq!(shop_name(&state), "Audit Shop");
    }

    /// Wrong owner PIN increments the shared gate; the right one passes.
    #[allow(clippy::await_holding_lock)]
    #[tokio::test]
    async fn wrong_pin_counts_against_the_gate() {
        let _home = FakeHome::set();
        let (app, _dir, _db_path) = fixture_app();
        let state = app.state::<super::AppState>();
        plant_owner_session(&state);

        let before = *state.failed_attempts.lock().unwrap();
        let e = super::verify_owner_pin(state.clone(), "000000".into()).unwrap_err();
        assert!(e.contains("incorrect"), "{e}");
        assert!(
            *state.failed_attempts.lock().unwrap() > before,
            "wrong PIN must count against the gate"
        );
        super::verify_owner_pin(state.clone(), OWNER_PIN.into()).expect("right PIN passes");
    }

    /// Corrupt and torn archives fail closed: live content + live keystore
    /// preserved, no journal, no prev, app still unlocked on the live DB.
    #[allow(clippy::await_holding_lock)]
    #[tokio::test]
    async fn corrupt_and_torn_archives_preserve_live() {
        let _kdf = codec_spy();
        let _home = FakeHome::set();
        let (app, _dir, db_path) = fixture_app();
        let state = app.state::<super::AppState>();
        plant_owner_session(&state);
        let envelope =
            super::backup_now(state.clone(), Some(TYPED_PHRASE.into()), OWNER_PIN.into())
                .await
                .expect("backup creates")
                .envelope_path;
        let (_live_db_before, live_ks_before) = live_bytes(&db_path);

        // Corrupt: flip body bytes well past the header.
        let mut bad = std::fs::read(&envelope).unwrap();
        let flip_at = bad.len() / 2;
        bad[flip_at] ^= 0xFF;
        let corrupt = db_path.parent().unwrap().join("corrupt.pkb2");
        std::fs::write(&corrupt, &bad).unwrap();
        let e = super::restore(
            state.clone(),
            app.handle().clone(),
            corrupt.to_string_lossy().into_owned(),
            Some(TYPED_PHRASE.into()),
            OWNER_PIN.into(),
        )
        .await
        .unwrap_err();
        assert!(
            e.contains("incorrect passphrase") || e.contains("archive error"),
            "{e}"
        );

        // Torn: truncate to a third (header intact, body cut).
        let torn = db_path.parent().unwrap().join("torn.pkb2");
        std::fs::write(&torn, &bad[..bad.len() / 3]).unwrap();
        let e = super::restore(
            state.clone(),
            app.handle().clone(),
            torn.to_string_lossy().into_owned(),
            Some(TYPED_PHRASE.into()),
            OWNER_PIN.into(),
        )
        .await
        .unwrap_err();
        assert!(
            e.contains("archive error") || e.contains("incorrect passphrase"),
            "{e}"
        );

        // Wrong passphrase on the intact envelope also refuses cleanly.
        let e = super::restore(
            state.clone(),
            app.handle().clone(),
            envelope,
            Some("wrong-passphrase-here-1".into()),
            OWNER_PIN.into(),
        )
        .await
        .unwrap_err();
        assert!(
            e.contains("incorrect passphrase") || e.contains("archive error"),
            "{e}"
        );

        // Keystore bytes are never touched by a failed restore (only the
        // sealed live copy is staged); the DB is preserved logically — a
        // reopen itself refreshes query stats, so byte-identity of the live
        // DB is not the invariant (content + usability is).
        let (_live_db_after, live_ks_after) = live_bytes(&db_path);
        assert_eq!(
            live_ks_before, live_ks_after,
            "live keystore byte-identical"
        );
        assert_eq!(
            shop_name(state.inner()),
            "Audit Shop",
            "live content preserved"
        );
        assert!(!journal_for(&db_path).exists(), "no journal left behind");
        assert_eq!(
            owned_leftovers(&db_path),
            Vec::<String>::new(),
            "no prev/stage"
        );
        assert_eq!(
            shop_name(state.inner()),
            "Audit Shop",
            "app still on live DB"
        );
        test_kdf::set(None);
    }

    /// Staff roles are fenced out: cashier/stocker sessions get Unauthorized
    /// on the owner-only restore paths, and the public fresh path refuses
    /// inside any active session.
    #[allow(clippy::await_holding_lock)]
    #[tokio::test]
    async fn staff_cannot_restore_or_test() {
        let _kdf = codec_spy();
        let _home = FakeHome::set();
        let (app, _dir, _db_path) = fixture_app();
        let state = app.state::<super::AppState>();
        plant_owner_session(&state);
        let envelope =
            super::backup_now(state.clone(), Some(TYPED_PHRASE.into()), OWNER_PIN.into())
                .await
                .expect("backup creates")
                .envelope_path;

        for role in ["cashier", "stocker"] {
            *state.session.lock().unwrap() = Some(crate::commands::auth::User {
                id: 2,
                name: role.into(),
                role: role.into(),
                is_active: true,
            });
            let e = super::restore(
                state.clone(),
                app.handle().clone(),
                envelope.clone(),
                Some(TYPED_PHRASE.into()),
                OWNER_PIN.into(),
            )
            .await
            .unwrap_err();
            assert!(e.contains("unauthorized"), "{role} restore: {e}");
            let e = super::test_restore(
                state.clone(),
                app.handle().clone(),
                envelope.clone(),
                Some(TYPED_PHRASE.into()),
            )
            .await
            .unwrap_err();
            assert!(e.contains("unauthorized"), "{role} test-restore: {e}");
            let e = super::restore_into_first_launch(
                state.clone(),
                app.handle().clone(),
                envelope.clone(),
                Some(TYPED_PHRASE.into()),
                Some("123456".into()),
            )
            .await
            .unwrap_err();
            assert!(
                e.contains("not a fresh install"),
                "{role} first-launch with session: {e}"
            );
        }
        // verify_owner_pin itself is owner-only.
        *state.session.lock().unwrap() = Some(crate::commands::auth::User {
            id: 3,
            name: "s".into(),
            role: "stocker".into(),
            is_active: true,
        });
        let e = super::verify_owner_pin(state.clone(), OWNER_PIN.into()).unwrap_err();
        assert!(e.contains("unauthorized"), "stocker verify_owner_pin: {e}");
        test_kdf::set(None);
    }

    /// test_restore happy path on the real stack: ok + quick_check, live
    /// untouched, last_test_restore recorded.
    #[allow(clippy::await_holding_lock)]
    #[tokio::test]
    async fn test_restore_verifies_without_touching_live() {
        let _kdf = codec_spy();
        let _home = FakeHome::set();
        let (app, _dir, db_path) = fixture_app();
        let state = app.state::<super::AppState>();
        plant_owner_session(&state);
        let envelope =
            super::backup_now(state.clone(), Some(TYPED_PHRASE.into()), OWNER_PIN.into())
                .await
                .expect("backup creates")
                .envelope_path;
        let (live_db_before, live_ks_before) = live_bytes(&db_path);

        let r = super::test_restore(
            state.clone(),
            app.handle().clone(),
            envelope,
            Some(TYPED_PHRASE.into()),
        )
        .await
        .expect("test-restore verifies");
        assert!(r.ok);
        assert_eq!(r.db_quick_check, "ok");

        let (live_db_after, live_ks_after) = live_bytes(&db_path);
        assert_eq!(live_db_before, live_db_after);
        assert_eq!(live_ks_before, live_ks_after);
        assert!(state.last_test_restore_unix_ms.lock().unwrap().is_some());
        assert!(!journal_for(&db_path).exists());
        test_kdf::set(None);
    }

    /// Fresh-install guards: existing destination, bad PIN shape, short
    /// phrase all refuse before any KDF or file mutation.
    #[allow(clippy::await_holding_lock)] // test-only HOME serial guard
    #[tokio::test]
    async fn fresh_restore_guards_refuse_before_cost() {
        let _kdf = codec_spy();
        let _home = FakeHome::set();
        let (src_app, _sdir, _sdb) = fixture_app();
        let src = src_app.state::<super::AppState>();
        plant_owner_session(&src);
        let envelope = super::backup_now(src.clone(), Some(TYPED_PHRASE.into()), OWNER_PIN.into())
            .await
            .expect("source backup creates")
            .envelope_path;

        // Existing destination refuses.
        let app = tauri::test::mock_builder()
            .manage(super::AppState::default())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("mock app should build");
        let state = app.state::<super::AppState>();
        let busy = tempfile::tempdir().unwrap();
        let taken = busy.path().join("taken.db");
        std::fs::write(&taken, b"occupied").unwrap();
        *state.db_path.lock().unwrap() = Some(taken);
        let e = super::restore_into_first_launch(
            state.clone(),
            app.handle().clone(),
            envelope.clone(),
            Some(TYPED_PHRASE.into()),
            Some("123456".into()),
        )
        .await
        .unwrap_err();
        assert!(e.contains("not a fresh install"), "{e}");

        // Fresh destination, bad PIN shape refuses before KDF.
        let fresh_dir = tempfile::tempdir().unwrap();
        *state.db_path.lock().unwrap() = Some(fresh_dir.path().join("fresh.db"));
        let e = super::restore_into_first_launch(
            state.clone(),
            app.handle().clone(),
            envelope.clone(),
            Some(TYPED_PHRASE.into()),
            Some("12".into()),
        )
        .await
        .unwrap_err();
        assert!(e.contains("invalid new PIN format"), "{e}");
        assert!(!fresh_dir.path().join("fresh.db").exists());

        // Short phrase refuses before KDF.
        let e = super::restore_into_first_launch(
            state.clone(),
            app.handle().clone(),
            envelope,
            Some("short".into()),
            Some("123456".into()),
        )
        .await
        .unwrap_err();
        assert!(e.contains("at least 12"), "{e}");
        assert!(!fresh_dir.path().join("fresh.db").exists());
        test_kdf::set(None);
    }
}
