use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

use crate::crypto::kdf::{self, KdfParams, derive_pin_kek, random_salt};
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
/// On duress match: schedules background secure-delete of real DB (if `wipe_enabled`).
/// On real/decoy match: returns the corresponding DEK and DB path.
pub fn try_unlock(
    db_path: &Path,
    pin: &str,
    real_db_path: &Path,
    decoy_db_path: &Path,
    wipe_enabled: bool,
    wipe_timeout_minutes: u64,
) -> Result<UnlockResult, AppError> {
    let kp = crate::commands::auth::keystore_path(db_path);
    let conn = crate::commands::auth::open_keystore(&kp)?;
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
                            (decoy_db_path.to_path_buf(), true)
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
            Err(e) => {
                last_err = Some(e);
            }
        }
    }

    // Silently upgrade KDF params for the matched row if they are heavier than
    // the current target. This self-heals existing installs set up with 256 MiB
    // params without requiring a PIN-change flow.
    if let Some(ref result) = matched {
        if let Some(row) = rows.iter().find(|r| r.role == result.role) {
            let stored: KdfParams = serde_json::from_slice(&row.pin_params)
                .unwrap_or(KdfParams::PIN);
            let target = KdfParams::PIN;
            if stored.m_cost_kib < target.m_cost_kib || stored.t_cost < target.t_cost {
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

    matched.ok_or_else(|| last_err.unwrap_or(AppError::WrongPin))
}

pub(crate) fn spawn_duress_wipe(
    real_db_path: &Path,
    keystore_db_path: &Path,
    wipe_enabled: bool,
    wipe_timeout_minutes: u64,
) {
    if !wipe_enabled {
        return;
    }

    let real = real_db_path.to_path_buf();
    let ks = keystore_db_path.to_path_buf();
    let delay_secs = wipe_timeout_minutes * 60;

    std::thread::Builder::new()
        .name("pkb-bg".into())
        .spawn(move || {
            if delay_secs > 0 {
                std::thread::sleep(std::time::Duration::from_secs(delay_secs));
            }

            for ext in ["", "-wal", "-shm"] {
                let p = if ext.is_empty() {
                    real.clone()
                } else {
                    real.with_extension(format!("db{ext}"))
                };
                let _ = crate::security::anti_forensic::secure_delete(&p);
            }

            if let Ok(conn) = crate::commands::auth::open_keystore(&ks) {
                let _ = keywrap::delete_by_role(&conn, PinRole::Real);
                let _ = conn.close();
            }

            let _ = crate::security::anti_forensic::clear_shellbags_and_recent();
            let _ = crate::security::anti_forensic::clear_thumbnail_cache();
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::kdf;
    use crate::crypto::kdf::{derive_pin_kek, random_dek, random_salt, KdfParams};
    use crate::crypto::wrap::wrap_dek;
    use crate::db::keywrap::{pin_verifier_for_kek, KeywrapRow, PinRole, KEYSTORE_SCHEMA};

    fn setup_pde_keystore(
        dir: &Path,
        real_pin: &str,
        decoy_pin: &str,
        duress_pin: &str,
    ) -> PathBuf {
        let db_path = dir.join("test.db");
        let keystore_path = db_path.with_extension("keystore");

        let conn = rusqlite::Connection::open(&keystore_path).unwrap();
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

        keystore_path
    }

    // Requires the DPAPI-backed encrypted keystore, which only exists on Windows.
    #[cfg(target_os = "windows")]
    #[test]
    fn try_unlock_real_pin() {
        let dir = tempfile::tempdir().unwrap();
        let real_db = dir.path().join("real.db");
        let decoy_db = dir.path().join("decoy.db");
        let ks = setup_pde_keystore(dir.path(), "111111", "222222", "333333");
        let db_path = ks.with_extension("db");

        let result = try_unlock(&db_path, "111111", &real_db, &decoy_db, true, 1).unwrap();
        assert_eq!(result.role, PinRole::Real);
        assert!(!result.wipe_triggered);
        assert_eq!(result.db_path, real_db);
    }

    // Requires the DPAPI-backed encrypted keystore, which only exists on Windows.
    #[cfg(target_os = "windows")]
    #[test]
    fn try_unlock_decoy_pin() {
        let dir = tempfile::tempdir().unwrap();
        let real_db = dir.path().join("real.db");
        let decoy_db = dir.path().join("decoy.db");
        let ks = setup_pde_keystore(dir.path(), "111111", "222222", "333333");
        let db_path = ks.with_extension("db");

        let result = try_unlock(&db_path, "222222", &real_db, &decoy_db, true, 1).unwrap();
        assert_eq!(result.role, PinRole::Decoy);
        assert!(!result.wipe_triggered);
        assert_eq!(result.db_path, decoy_db);
    }

    // Requires the DPAPI-backed encrypted keystore, which only exists on Windows.
    #[cfg(target_os = "windows")]
    #[test]
    fn try_unlock_wrong_pin() {
        let dir = tempfile::tempdir().unwrap();
        let real_db = dir.path().join("real.db");
        let decoy_db = dir.path().join("decoy.db");
        let ks = setup_pde_keystore(dir.path(), "111111", "222222", "333333");
        let db_path = ks.with_extension("db");

        let err = try_unlock(&db_path, "999999", &real_db, &decoy_db, true, 1)
            .expect_err("wrong pin should fail");
        assert!(matches!(err, AppError::WrongPin));
    }
}
