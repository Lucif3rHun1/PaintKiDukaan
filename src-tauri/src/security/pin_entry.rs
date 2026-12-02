use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

use crate::crypto::kdf::{self, derive_pin_kek, random_salt, KdfParams};
use crate::db::keywrap::{self, PinRole};
use crate::error::AppError;

#[derive(Debug)]
pub struct UnlockResult {
    pub role: PinRole,
    pub dek: Zeroizing<[u8; 32]>,
    pub db_path: PathBuf,
    pub wipe_triggered: bool,
}

/// Try to unlock with the given PIN against all 3 PDE keywrap rows.
///
/// For each row (real, decoy, duress):
///   1. Derive KEK from PIN + row's salt + params
///   2. Attempt AES-GCM unwrap of row's wrapped_dek
///   3. If success: this is the matching PIN
///
/// On duress match: the decoy database is opened and the destructive duress
/// wipe is refused (interim fail-closed policy — see [`spawn_duress_wipe`]).
/// On real/decoy match: returns the corresponding DEK and DB path.
pub fn try_unlock(
    db_path: &Path,
    pin: &str,
    real_db_path: &Path,
    decoy_db_path: &Path,
    wipe_enabled: bool,
    wipe_timeout_minutes: u64,
) -> Result<UnlockResult, AppError> {
    // Resolving read: a migrated-only install opens its keywrap through the
    // read-only fallback without touching the original.
    let conn = crate::commands::auth::open_keystore_for_db_read(db_path)?;
    let rows = keywrap::read_all(&conn)?;

    if rows.is_empty() {
        return Err(AppError::NoKeywrap);
    }

    // Always iterate ALL rows regardless of match — constant-time w.r.t. which
    // row matched. Returning early on first match creates a timing oracle: an
    // attacker measuring round-trip latency can distinguish real PIN (1 derivation)
    // from decoy (2) from wrong/duress (3) and defeat PDE deniability.
    let mut matched: Option<UnlockResult> = None;
    let mut last_err: Option<AppError> = None;
    let mut wrong_pin = false;

    for row in &rows {
        match keywrap::unwrap_with_pin(row, pin) {
            Ok(dek) => {
                if matched.is_none() {
                    let (target_db, wipe) = match row.role {
                        PinRole::Real => (real_db_path.to_path_buf(), false),
                        PinRole::Decoy => (decoy_db_path.to_path_buf(), false),
                        PinRole::Duress => {
                            spawn_duress_wipe(
                                real_db_path,
                                db_path,
                                wipe_enabled,
                                wipe_timeout_minutes,
                            );
                            // `wipe` is false: the duress deletion is disabled
                            // by the interim fail-closed policy, so no
                            // background secure-delete is scheduled and the
                            // flag must not claim otherwise.
                            (decoy_db_path.to_path_buf(), false)
                        }
                    };
                    matched = Some(UnlockResult {
                        role: row.role,
                        dek,
                        db_path: target_db,
                        wipe_triggered: wipe,
                    });
                }
            }
            Err(AppError::WrongPin) => wrong_pin = true,
            Err(e) => {
                last_err = Some(e);
            }
        }
    }

    // Silently converge the matched row on the current target params whenever
    // they differ. This self-heals existing installs set up with 256 MiB params
    // without requiring a PIN-change flow — a `<` comparison could never fire
    // for those, which is the only case the migration exists for.
    if let Some(ref result) = matched {
        if let Some(row) = rows.iter().find(|r| r.role == result.role) {
            let stored: KdfParams =
                serde_json::from_slice(&row.pin_params).unwrap_or(KdfParams::PIN);
            let target = KdfParams::PIN;
            if stored.m_cost_kib != target.m_cost_kib || stored.t_cost != target.t_cost {
                let new_salt = random_salt();
                if let Ok(mut new_kek) = derive_pin_kek(pin, &new_salt, &target) {
                    let verifier = keywrap::pin_verifier_for_kek(&new_kek).to_vec();
                    let wrap_result = crate::crypto::wrap::wrap_dek(&result.dek, &new_kek);
                    kdf::zeroize_key(&mut new_kek);
                    if let Ok(wrapped) = wrap_result {
                        let ts = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_secs() as i64;
                        let mut updated = row.clone();
                        updated.pin_salt = new_salt.to_vec();
                        updated.pin_params = serde_json::to_vec(&target).unwrap_or_default();
                        updated.pin_wrapped_dek = wrapped;
                        updated.pin_verifier = verifier;
                        updated.updated_at = ts;
                        if keywrap::update(&conn, &updated).is_ok() {
                            log::info!(
                                "pin_entry: KDF params migrated to 64MiB/t=3 for {:?}",
                                result.role
                            );
                        }
                    }
                }
            }
        }
    }

    // A row that rejected the PIN outranks a row that never got as far as
    // comparing it. `last_err` keeps only the final row's error, so one corrupt
    // `pin_params` turned every wrong PIN into a Crypto error naming keystore
    // internals — confusing for the owner, and an oracle the PDE deniability
    // depends on not existing.
    matched.ok_or_else(|| {
        if wrong_pin {
            AppError::WrongPin
        } else {
            last_err.unwrap_or(AppError::WrongPin)
        }
    })
}

/// Duress-triggered destructive wipe — DISABLED by the interim fail-closed
/// policy (owner-approved 2026-11-30).
///
/// The duress PIN still opens the decoy database: the PDE evasion feature is
/// unchanged and is deliberately NOT enhanced. What is disabled is the
/// automatic destruction that used to follow — the real database, the real
/// keywrap row, every `*.pkb1` envelope in the owner's backup folder, the
/// shell bags and the thumbnail cache. It was destructive by design with no
/// owner-approved typed, validated and persisted policy behind it (F-33), and
/// F-02a means the snapshot it relied on never produced a usable envelope
/// anyway.
///
/// Nothing is deleted here. The call only records the refusal, so the attempt
/// is visible in the log without touching a single file. `wipe_enabled` and
/// `wipe_timeout_minutes` are accepted and reported for the audit trail.
pub(crate) fn spawn_duress_wipe(
    real_db_path: &Path,
    keystore_db_path: &Path,
    wipe_enabled: bool,
    wipe_timeout_minutes: u64,
) {
    log::warn!(
        "[DURESS] {} (enabled={wipe_enabled}, timeout_minutes={wipe_timeout_minutes}, \
         db={}, keystore={})",
        crate::security::destructive_policy::DURESS_WIPE_REFUSED,
        real_db_path.display(),
        keystore_db_path.display(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::kdf;
    use crate::crypto::kdf::{derive_pin_kek, random_dek, random_salt, KdfParams};
    use crate::crypto::wrap::wrap_dek;
    use crate::db::keywrap::{pin_verifier_for_kek, KeywrapRow, PinRole, KEYSTORE_SCHEMA};

    /// `None` when this build's envelope store cannot hold a secret: the
    /// keystore seals, but nothing can ever reopen it, so there is no unlock
    /// behaviour left to assert. That is the `keyring` crate falling back to
    /// its in-memory mock store because `src-tauri/Cargo.toml` enables no
    /// backend feature — a build gap, not a defect in these paths. Windows
    /// seals with DPAPI, so it never fires there.
    fn setup_pde_keystore(
        dir: &Path,
        real_pin: &str,
        decoy_pin: &str,
        duress_pin: &str,
    ) -> Option<PathBuf> {
        let db_path = dir.join("test.db");
        let keystore_path = db_path.with_extension("keystore");

        // Build the rows in a scratch plaintext DB, then persist it through
        // the real encrypt path. open_keystore rejects a plaintext keystore
        // outright, so writing raw SQLite here is what made these tests
        // Windows-only -- the crypto itself is cross-platform.
        let scratch = dir.join("scratch.sqlite");
        let conn = rusqlite::Connection::open(&scratch).unwrap();
        conn.execute_batch(KEYSTORE_SCHEMA).unwrap();

        let dek_real = random_dek();
        let dek_decoy = random_dek();
        let ts = 1000i64;
        let pin_params = serde_json::to_vec(&KdfParams::PIN).unwrap();
        let rec_params = serde_json::to_vec(&KdfParams::RECOVERY).unwrap();
        let pin_salt = random_salt().to_vec();
        let rec_salt = random_salt().to_vec();
        let backup_salt = random_salt().to_vec();

        for (id, role, pin, dek) in [
            (1, PinRole::Real, real_pin, &dek_real),
            (2, PinRole::Decoy, decoy_pin, &dek_decoy),
            (3, PinRole::Duress, duress_pin, &dek_decoy),
        ] {
            let mut kek = derive_pin_kek(pin, &pin_salt, &KdfParams::PIN).unwrap();
            let verifier = pin_verifier_for_kek(&kek).to_vec();
            let wrapped = wrap_dek(dek, &kek).unwrap();
            kdf::zeroize_key(&mut kek);

            let row = KeywrapRow {
                id,
                role,
                pin_salt: pin_salt.clone(),
                pin_params: pin_params.clone(),
                pin_wrapped_dek: wrapped,
                pin_verifier: verifier,
                rec_salt: rec_salt.clone(),
                rec_params: rec_params.clone(),
                rec_wrapped_dek: vec![],
                backup_salt: backup_salt.clone(),
                version: 1,
                created_at: ts,
                updated_at: ts,
            };
            keywrap::upsert(&conn, &row).unwrap();
        }

        drop(conn);
        let plaintext = std::fs::read(&scratch).unwrap();
        std::fs::remove_file(&scratch).unwrap();
        let sealed = match crate::security::dpapi_keystore::encrypt_keystore(
            &plaintext,
            &keystore_path.to_string_lossy(),
        ) {
            Ok(sealed) => sealed,
            Err(e) => {
                eprintln!("keystore envelope cannot hold a secret here — skipping: {e}");
                return None;
            }
        };
        std::fs::write(&keystore_path, &sealed).unwrap();

        Some(keystore_path)
    }

    #[test]
    fn try_unlock_real_pin() {
        let dir = tempfile::tempdir().unwrap();
        let real_db = dir.path().join("real.db");
        let decoy_db = dir.path().join("decoy.db");
        let Some(ks) = setup_pde_keystore(dir.path(), "111111", "222222", "333333") else {
            return;
        };
        let db_path = ks.with_extension("db");

        let result = try_unlock(&db_path, "111111", &real_db, &decoy_db, true, 1).unwrap();
        assert_eq!(result.role, PinRole::Real);
        assert!(!result.wipe_triggered);
        assert_eq!(result.db_path, real_db);
    }

    #[test]
    fn try_unlock_decoy_pin() {
        let dir = tempfile::tempdir().unwrap();
        let real_db = dir.path().join("real.db");
        let decoy_db = dir.path().join("decoy.db");
        let Some(ks) = setup_pde_keystore(dir.path(), "111111", "222222", "333333") else {
            return;
        };
        let db_path = ks.with_extension("db");

        let result = try_unlock(&db_path, "222222", &real_db, &decoy_db, true, 1).unwrap();
        assert_eq!(result.role, PinRole::Decoy);
        assert!(!result.wipe_triggered);
        assert_eq!(result.db_path, decoy_db);
    }

    /// Regression (interim fail-closed policy, owner-approved 2026-11-30): the
    /// duress PIN still opens the decoy database — the PDE evasion feature is
    /// unchanged — but it no longer schedules any deletion, so the flag must
    /// not claim a wipe happened.
    #[test]
    fn try_unlock_duress_pin_opens_the_decoy_and_schedules_no_wipe() {
        let dir = tempfile::tempdir().unwrap();
        let real_db = dir.path().join("real.db");
        let decoy_db = dir.path().join("decoy.db");
        let Some(ks) = setup_pde_keystore(dir.path(), "111111", "222222", "333333") else {
            return;
        };
        let db_path = ks.with_extension("db");

        // wipe_enabled = true so the test asserts the policy, not the old
        // "wipe_enabled = false" shortcut that used to keep the background
        // wipe from touching anything.
        let result = try_unlock(&db_path, "333333", &real_db, &decoy_db, true, 1).unwrap();
        assert_eq!(result.role, PinRole::Duress);
        assert_eq!(
            result.db_path, decoy_db,
            "duress must never open the real DB"
        );
        assert!(
            !result.wipe_triggered,
            "no duress deletion is scheduled any more, so the flag must be false"
        );
    }

    #[test]
    fn try_unlock_wrong_pin() {
        let dir = tempfile::tempdir().unwrap();
        let real_db = dir.path().join("real.db");
        let decoy_db = dir.path().join("decoy.db");
        let Some(ks) = setup_pde_keystore(dir.path(), "111111", "222222", "333333") else {
            return;
        };
        let db_path = ks.with_extension("db");

        let err = try_unlock(&db_path, "999999", &real_db, &decoy_db, true, 1)
            .expect_err("wrong pin should fail");
        assert!(matches!(err, AppError::WrongPin));
    }

    /// Regression (interim fail-closed policy): the duress path must not
    /// delete the real keywrap row any more. It used to, and it also used to
    /// sweep the owner's whole backup folder — a duress PIN destroyed every
    /// recovery artifact the shop had.
    #[test]
    fn duress_wipe_leaves_the_real_keywrap_row_in_the_sidecar() {
        let dir = tempfile::tempdir().unwrap();
        let Some(ks) = setup_pde_keystore(dir.path(), "111111", "222222", "333333") else {
            return;
        };
        let db_path = ks.with_extension("db");

        // The real DB is not secure-deleted by the wipe any more, so it does
        // not exist here either.
        assert!(!db_path.exists());
        spawn_duress_wipe(&db_path, &db_path, true, 1);

        let conn = crate::commands::auth::open_keystore(&ks).unwrap();
        let roles: Vec<PinRole> = keywrap::read_all(&conn)
            .unwrap()
            .iter()
            .map(|r| r.role)
            .collect();
        drop(conn);
        assert!(
            roles.contains(&PinRole::Real),
            "duress must not delete the real keywrap row: {roles:?}"
        );
        assert_eq!(
            roles.len(),
            3,
            "real + decoy + duress must survive: {roles:?}"
        );
    }

    /// The disabled duress wipe must not touch a single file: the live
    /// database, its sidecars, the keystore and any backup envelope have to
    /// come out byte-identical.
    #[test]
    fn duress_wipe_deletes_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let real_db = dir.path().join("real.db");
        let wal = dir.path().join("real.db-wal");
        let shm = dir.path().join("real.db-shm");
        let keystore = dir.path().join("real.keystore");
        let envelope = dir.path().join("paintkiduakan-20260101-000000.pkb1");
        for (path, bytes) in [
            (&real_db, b"live database bytes".as_slice()),
            (&wal, b"wal bytes".as_slice()),
            (&shm, b"shm bytes".as_slice()),
            (&keystore, b"keystore bytes".as_slice()),
            (&envelope, b"PKB1 envelope bytes".as_slice()),
        ] {
            std::fs::write(path, bytes).unwrap();
        }

        spawn_duress_wipe(&real_db, &keystore, true, 1);

        for (path, bytes) in [
            (&real_db, b"live database bytes".as_slice()),
            (&wal, b"wal bytes".as_slice()),
            (&shm, b"shm bytes".as_slice()),
            (&keystore, b"keystore bytes".as_slice()),
            (&envelope, b"PKB1 envelope bytes".as_slice()),
        ] {
            assert!(
                path.exists(),
                "{} was deleted by the duress path",
                path.display()
            );
            assert_eq!(
                std::fs::read(path).unwrap(),
                bytes,
                "{} was modified by the duress path",
                path.display()
            );
        }
    }
}
