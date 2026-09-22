use std::path::Path;

use rusqlite::params;
use serde::Serialize;
use tauri::State;

use crate::commands::auth::AppState;
use crate::crypto::kdf::{self, random_dek, random_salt, KdfParams};
use crate::crypto::wrap::wrap_dek;
use crate::db;
use crate::db::keywrap::{self, KeywrapRow, PinRole};
use crate::error::AppError;
use crate::obs;
use crate::security::ipc_auth;
use crate::security::pde_seed::seed_decoy_data;

/// Provision a decoy DB with plausible fake data and set up decoy + duress
/// keywrap rows. Both decoy and duress share the same DEK_decoy so a single
/// decoy DB serves both unlock paths.
///
/// Called from frontend wizard (Track F handles UI).
/// Reject a PIN that already unwraps a different keywrap role.
///
/// `try_unlock` reads rows `ORDER BY id` (1=real, 2=decoy, 3=duress) and takes
/// the FIRST match. So a duress PIN equal to the real PIN never reaches the
/// duress branch: real matches first, the real database opens, and the wipe is
/// never spawned. The owner believes they have a duress PIN and, under
/// coercion, hands over the real data. The same collision between decoy and
/// real silently removes deniability.
///
/// Nothing downstream can detect this, so it has to be refused where the PIN
/// is stored. Cost is one Argon2 derivation per other row, on a rare admin
/// action only.
fn reject_pin_collision(
    conn: &rusqlite::Connection,
    candidate_pin: &str,
    own_role: PinRole,
) -> Result<(), AppError> {
    for row in keywrap::read_all(conn)? {
        if row.role == own_role {
            continue;
        }
        if keywrap::unwrap_with_pin(&row, candidate_pin).is_ok() {
            return Err(AppError::Validation(
                "that PIN is already used by another unlock mode; pick a different one".into(),
            ));
        }
    }
    Ok(())
}

/// Secure-delete a decoy database and its SQLite siblings.
///
/// Plain `remove_file` left the decoy's blocks intact in free space, and a
/// carved SQLCipher file sitting exactly where the decoy lived is itself
/// evidence that a decoy scheme was configured. The `-wal`/`-shm` siblings hold
/// the same pages and were ignored entirely.
fn remove_decoy_files(decoy_db_path: &Path) -> Result<(), AppError> {
    for p in [
        decoy_db_path.to_path_buf(),
        decoy_db_path.with_extension("db-wal"),
        decoy_db_path.with_extension("db-shm"),
    ] {
        crate::security::anti_forensic::secure_delete(&p)?;
    }
    Ok(())
}

pub fn provision_decoy_db_impl(
    db_path: &Path,
    decoy_pin: &str,
    duress_pin: &str,
    fake_shop_name: &str,
) -> Result<(), AppError> {
    if decoy_pin == duress_pin {
        return Err(AppError::Validation(
            "the decoy and duress PINs must be different".into(),
        ));
    }
    let decoy_db_path = decoy_db_path(db_path);
    let keystore_path = db_path.with_extension("keystore");

    let conn = crate::commands::auth::open_keystore(&keystore_path)?;

    // Both PINs are validated before anything touches the filesystem. Rejecting
    // after the decoy DB was created left an orphan SQLCipher file keyed to a
    // DEK that was then discarded; every retry reopened that file with a fresh
    // DEK, failed the freshness check, and PDE became unprovisionable for good.
    reject_pin_collision(&conn, decoy_pin, PinRole::Decoy)?;
    reject_pin_collision(&conn, duress_pin, PinRole::Duress)?;

    let dek_decoy = random_dek();

    // Clear a decoy left by a half-finished attempt: it is keyed to a DEK that
    // no longer exists, so a retry must not try to reopen it.
    remove_decoy_files(&decoy_db_path)?;

    {
        let decoy_db = db::Db::open(&decoy_db_path, &dek_decoy)
            .map_err(|e| AppError::Crypto(format!("decoy DB open: {e}")))?;

        decoy_db.with_conn(|conn: &rusqlite::Connection| {
            let now = (crate::commands::auth::now_unix() as i64) * 1000;
            conn.execute(
                "INSERT INTO users (name, role, pin_salt, pin_verifier, pin_length, created_at, updated_at) \
                 VALUES (?1, 'owner', ?2, ?3, 6, ?4, ?4)",
                params![fake_shop_name, &[0u8; 32] as &[u8], &[0u8; 32] as &[u8], now],
            )?;
            conn.execute("INSERT INTO settings (id, shop_name, address, phone, created_at, updated_at) VALUES (1, ?1, '', '', ?2, ?2)",
                params![fake_shop_name, now],
            )?;
            conn.execute("INSERT INTO locations (name, is_active, created_at, updated_at) VALUES ('Main Shop', 1, ?1, ?1)",
                params![now],
            )?;
            conn.execute(
                "INSERT INTO items (sku_code, name, unit_code, unit_label, retail_price_paise, cost_paise, primary_location_id, created_at, updated_at) \
                 VALUES ('SP001', 'Sample Paint 1L', 'L', 'Litre', 50000, 35000, 1, ?1, ?1)",
                params![now],
            )?;
            conn.execute(
                "INSERT INTO items (sku_code, name, unit_code, unit_label, retail_price_paise, cost_paise, primary_location_id, created_at, updated_at) \
                 VALUES ('PR004', 'Primer 4L', 'L', 'Litre', 120000, 80000, 1, ?1, ?1)",
                params![now],
            )?;
            seed_decoy_data(conn, fake_shop_name, now)?;
            Ok::<_, rusqlite::Error>(())
        })?;
    }

    let ts = crate::commands::auth::now_unix() as i64;
    let pin_params_json = serde_json::to_vec(&KdfParams::PIN)
        .map_err(|e| AppError::Crypto(format!("pin_params: {e}")))?;
    let rec_params_json = serde_json::to_vec(&KdfParams::RECOVERY)
        .map_err(|e| AppError::Crypto(format!("rec_params: {e}")))?;

    for (id, role, pin) in [
        (2, PinRole::Decoy, decoy_pin),
        (3, PinRole::Duress, duress_pin),
    ] {
        let pin_salt = random_salt();
        let rec_salt = random_salt();
        let backup_salt = random_salt();

        let mut pin_kek = kdf::derive_pin_kek(pin, &pin_salt, &KdfParams::PIN)
            .map_err(|e| AppError::Crypto(e.to_string()))?;
        let pin_wrapped_dek =
            wrap_dek(&dek_decoy, &pin_kek).map_err(|e| AppError::Crypto(e.to_string()))?;
        let verifier = keywrap::pin_verifier_for_kek(&pin_kek).to_vec();
        kdf::zeroize_key(&mut pin_kek);

        let mut rec_kek = kdf::derive_pin_kek("", &rec_salt, &KdfParams::RECOVERY)
            .map_err(|e| AppError::Crypto(e.to_string()))?;
        let rec_wrapped_dek =
            wrap_dek(&dek_decoy, &rec_kek).map_err(|e| AppError::Crypto(e.to_string()))?;
        kdf::zeroize_key(&mut rec_kek);

        let row = KeywrapRow {
            id,
            role,
            pin_salt: pin_salt.to_vec(),
            pin_params: pin_params_json.clone(),
            pin_wrapped_dek,
            pin_verifier: verifier,
            rec_salt: rec_salt.to_vec(),
            rec_params: rec_params_json.clone(),
            rec_wrapped_dek,
            backup_salt: backup_salt.to_vec(),
            version: 1,
            created_at: ts,
            updated_at: ts,
        };
        keywrap::upsert(&conn, &row).map_err(AppError::Db)?;
    }

    conn.close()?;
    Ok(())
}

/// Migrate a single-keywrap (pre-PDE) installation to PDE by generating
/// decoy + duress rows with random PINs. The user should set their own
/// decoy/duress PINs via settings after upgrade.
pub fn migrate_single_to_pde(db_path: &Path) -> Result<(), AppError> {
    let keystore_path = db_path.with_extension("keystore");
    let conn = crate::commands::auth::open_keystore(&keystore_path)?;

    let existing = keywrap::read_all(&conn)?;
    if existing
        .iter()
        .any(|r| r.role == PinRole::Decoy || r.role == PinRole::Duress)
    {
        return Ok(());
    }

    let dek_decoy = random_dek();
    let ts = crate::commands::auth::now_unix() as i64;
    let pin_params_json = serde_json::to_vec(&KdfParams::PIN)
        .map_err(|e| AppError::Crypto(format!("pin_params: {e}")))?;
    let rec_params_json = serde_json::to_vec(&KdfParams::RECOVERY)
        .map_err(|e| AppError::Crypto(format!("rec_params: {e}")))?;

    for (id, role) in [(2, PinRole::Decoy), (3, PinRole::Duress)] {
        let random_pin = format!("{:06}", rand::random::<u32>() % 1_000_000);
        let pin_salt = random_salt();
        let rec_salt = random_salt();
        let backup_salt = random_salt();

        let mut pin_kek = kdf::derive_pin_kek(&random_pin, &pin_salt, &KdfParams::PIN)
            .map_err(|e| AppError::Crypto(e.to_string()))?;
        let pin_wrapped_dek =
            wrap_dek(&dek_decoy, &pin_kek).map_err(|e| AppError::Crypto(e.to_string()))?;
        let verifier = keywrap::pin_verifier_for_kek(&pin_kek).to_vec();
        kdf::zeroize_key(&mut pin_kek);

        let mut rec_kek = kdf::derive_pin_kek("", &rec_salt, &KdfParams::RECOVERY)
            .map_err(|e| AppError::Crypto(e.to_string()))?;
        let rec_wrapped_dek =
            wrap_dek(&dek_decoy, &rec_kek).map_err(|e| AppError::Crypto(e.to_string()))?;
        kdf::zeroize_key(&mut rec_kek);

        let row = KeywrapRow {
            id,
            role,
            pin_salt: pin_salt.to_vec(),
            pin_params: pin_params_json.clone(),
            pin_wrapped_dek,
            pin_verifier: verifier,
            rec_salt: rec_salt.to_vec(),
            rec_params: rec_params_json.clone(),
            rec_wrapped_dek,
            backup_salt: backup_salt.to_vec(),
            version: 1,
            created_at: ts,
            updated_at: ts,
        };
        keywrap::upsert(&conn, &row).map_err(AppError::Db)?;
    }

    conn.close()?;
    Ok(())
}

/// Remove PDE keywrap rows (decoy + duress) and delete the decoy DB file.
#[tauri::command]
pub async fn disable_pde(state: State<'_, AppState>) -> Result<(), AppError> {
    ipc_auth::authorize("disable_pde", state.inner())?;
    let db_path = state.db_path.lock().map_err(|e| AppError::Internal(format!("lock poisoned: {e}")))?.clone().ok_or(AppError::NoDb)?;
    let keystore_path = db_path.with_extension("keystore");
    let conn = crate::commands::auth::open_keystore(&keystore_path)?;
    keywrap::delete_by_role(&conn, PinRole::Decoy)?;
    keywrap::delete_by_role(&conn, PinRole::Duress)?;
    conn.close()?;
    // Propagate: the keywrap rows are already gone, so a decoy file that
    // outlives them is a keyless SQLCipher database nothing will ever mention
    // again. The caller has to learn about it.
    remove_decoy_files(&decoy_db_path(&db_path))
}

/// Compute the decoy DB path next to the real DB.
pub fn decoy_db_path(real_db_path: &Path) -> std::path::PathBuf {
    real_db_path
        .parent()
        .unwrap_or(std::path::Path::new("."))
        .join(obs!("pkb_cache_v2.db"))
}

// ---------------------------------------------------------------------------
// Tauri commands
// ---------------------------------------------------------------------------

/// PDE status returned to the frontend.
#[derive(Serialize)]
pub struct PdeStatus {
    pub enabled: bool,
    pub has_decoy: bool,
    pub has_duress: bool,
}

/// Get the current PDE status by checking if decoy/duress keywrap rows exist
/// in the keystore sidecar.
#[tauri::command(rename_all = "snake_case")]
pub fn get_pde_status(state: State<'_, AppState>) -> Result<PdeStatus, AppError> {
    ipc_auth::authorize("get_pde_status", state.inner())?;
    let db_path = state
        .db_path
        .lock()
        .unwrap()
        .clone()
        .ok_or(AppError::NoDb)?;
    let keystore_path = db_path.with_extension("keystore");
    let conn = crate::commands::auth::open_keystore(&keystore_path)?;
    let rows = keywrap::read_all(&conn)?;

    let has_decoy = rows.iter().any(|r| r.role == PinRole::Decoy);
    let has_duress = rows.iter().any(|r| r.role == PinRole::Duress);

    Ok(PdeStatus {
        enabled: has_decoy && has_duress,
        has_decoy,
        has_duress,
    })
}

/// Provision a decoy database with plausible fake data (Tauri command wrapper).
#[tauri::command(rename_all = "snake_case")]
pub fn provision_decoy_db(
    state: State<'_, AppState>,
    decoy_pin: String,
    duress_pin: String,
    fake_shop_name: String,
) -> Result<(), AppError> {
    ipc_auth::authorize("provision_decoy_db", state.inner())?;
    let db_path = state
        .db_path
        .lock()
        .unwrap()
        .clone()
        .ok_or(AppError::NoDb)?;
    provision_decoy_db_impl(&db_path, &decoy_pin, &duress_pin, &fake_shop_name)
}

/// Change the decoy PIN. The owner must authenticate with their real PIN.
/// The decoy DEK is recovered via the recovery path (empty passphrase) and
/// re-wrapped with the new decoy PIN.
#[tauri::command(rename_all = "snake_case")]
pub fn change_decoy_pin(
    state: State<'_, AppState>,
    current_real_pin: String,
    new_decoy_pin: String,
) -> Result<(), AppError> {
    ipc_auth::authorize("change_decoy_pin", state.inner())?;
    let db_path = state
        .db_path
        .lock()
        .unwrap()
        .clone()
        .ok_or(AppError::NoDb)?;
    let keystore_path = db_path.with_extension("keystore");
    let conn = crate::commands::auth::open_keystore(&keystore_path)?;

    let real_row = keywrap::read_by_role(&conn, PinRole::Real)?;
    let _ = keywrap::unwrap_with_pin(&real_row, &current_real_pin)?;

    let mut decoy_row = keywrap::read_by_role(&conn, PinRole::Decoy)?;
    let dek_decoy = keywrap::unwrap_with_recovery(&decoy_row, "")?;

    reject_pin_collision(&conn, &new_decoy_pin, PinRole::Decoy)?;
    keywrap::rewrap_pin(&mut decoy_row, &dek_decoy, &new_decoy_pin)?;
    keywrap::upsert(&conn, &decoy_row)?;
    conn.close()?;

    Ok(())
}

/// Change the duress PIN. The owner must authenticate with their real PIN.
/// The duress DEK is recovered via the recovery path (empty passphrase) and
/// re-wrapped with the new duress PIN.
#[tauri::command(rename_all = "snake_case")]
pub fn change_duress_pin(
    state: State<'_, AppState>,
    current_real_pin: String,
    new_duress_pin: String,
) -> Result<(), AppError> {
    ipc_auth::authorize("change_duress_pin", state.inner())?;
    let db_path = state
        .db_path
        .lock()
        .unwrap()
        .clone()
        .ok_or(AppError::NoDb)?;
    let keystore_path = db_path.with_extension("keystore");
    let conn = crate::commands::auth::open_keystore(&keystore_path)?;

    let real_row = keywrap::read_by_role(&conn, PinRole::Real)?;
    let _ = keywrap::unwrap_with_pin(&real_row, &current_real_pin)?;

    let mut duress_row = keywrap::read_by_role(&conn, PinRole::Duress)?;
    let dek_duress = keywrap::unwrap_with_recovery(&duress_row, "")?;

    reject_pin_collision(&conn, &new_duress_pin, PinRole::Duress)?;
    keywrap::rewrap_pin(&mut duress_row, &dek_duress, &new_duress_pin)?;
    keywrap::upsert(&conn, &duress_row)?;
    conn.close()?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::keywrap::KEYSTORE_SCHEMA;

    /// `open_keystore` refuses a plaintext sidecar, so the fixture builds the
    /// rows in a scratch DB and seals it. This is what made these tests look
    /// Windows-only: the DPAPI layer has a working non-Windows implementation,
    /// it was the fixture that was wrong.
    ///
    /// `false` when this build's envelope store cannot hold a secret, so there
    /// is nothing left to provision against: the `keyring` crate falls back to
    /// its in-memory mock store because `src-tauri/Cargo.toml` enables no
    /// backend feature, and `create_key` refuses to seal under a key it can
    /// never read back rather than losing the keystore. A build gap, not a
    /// defect in these paths. Windows seals with DPAPI, so it never fires on
    /// the shipping target.
    fn seal_keystore(scratch: &Path, keystore: &Path) -> bool {
        let plaintext = std::fs::read(scratch).unwrap();
        let sealed = match crate::security::dpapi_keystore::encrypt_keystore(
            &plaintext,
            &keystore.to_string_lossy(),
        ) {
            Ok(sealed) => sealed,
            Err(e) => {
                eprintln!("keystore envelope cannot hold a secret here — skipping: {e}");
                return false;
            }
        };
        std::fs::write(keystore, sealed).unwrap();
        std::fs::remove_file(scratch).unwrap();
        true
    }


    #[test]
    fn decoy_db_path_is_sibling() {
        let real = std::path::PathBuf::from("/data/paintkiduakan.db");
        let decoy = decoy_db_path(&real);
        assert_eq!(
            decoy,
            std::path::PathBuf::from("/data/pkb_cache_v2.db")
        );
    }

    /// Regression: the seed looked up a sale unit code that schema_final
    /// has never seeded, so provisioning failed at its first query.
    #[test]
    fn provision_decoy_db_creates_rows() {
        let dir = tempfile::tempdir().unwrap();
        let real_db = dir.path().join("paintkiduakan.db");
        let keystore = real_db.with_extension("keystore");

        let scratch = dir.path().join("scratch.sqlite");
        let conn = rusqlite::Connection::open(&scratch).unwrap();
        conn.execute_batch(KEYSTORE_SCHEMA).unwrap();

        let dek_real = random_dek();
        let pin_salt = random_salt().to_vec();
        let rec_salt = random_salt().to_vec();
        let backup_salt = random_salt().to_vec();
        let pin_params = serde_json::to_vec(&KdfParams::PIN).unwrap();
        let rec_params = serde_json::to_vec(&KdfParams::RECOVERY).unwrap();

        let mut pin_kek = kdf::derive_pin_kek("123456", &pin_salt, &KdfParams::PIN).unwrap();
        let verifier = keywrap::pin_verifier_for_kek(&pin_kek).to_vec();
        let pin_wrapped = wrap_dek(&dek_real, &pin_kek).unwrap();
        kdf::zeroize_key(&mut pin_kek);

        let row = KeywrapRow {
            id: 1,
            role: PinRole::Real,
            pin_salt: pin_salt.clone(),
            pin_params: pin_params.clone(),
            pin_wrapped_dek: pin_wrapped,
            pin_verifier: verifier,
            rec_salt: rec_salt.clone(),
            rec_params: rec_params.clone(),
            rec_wrapped_dek: vec![],
            backup_salt: backup_salt.clone(),
            version: 1,
            created_at: 1000,
            updated_at: 1000,
        };
        keywrap::upsert(&conn, &row).unwrap();
        drop(conn);
        if !seal_keystore(&scratch, &keystore) {
            return;
        }

        provision_decoy_db_impl(&real_db, "222222", "333333", "Fake Shop").unwrap();

        let conn = crate::commands::auth::open_keystore(&keystore).unwrap();
        let all = keywrap::read_all(&conn).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].role, PinRole::Real);
        assert_eq!(all[1].role, PinRole::Decoy);
        assert_eq!(all[2].role, PinRole::Duress);

        let decoy_path = decoy_db_path(&real_db);
        assert!(decoy_path.exists(), "decoy DB file must exist");
    }

    #[test]
    fn migrate_single_to_pde_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let real_db = dir.path().join("paintkiduakan.db");
        let keystore = real_db.with_extension("keystore");

        let scratch = dir.path().join("scratch.sqlite");
        let conn = rusqlite::Connection::open(&scratch).unwrap();
        conn.execute_batch(KEYSTORE_SCHEMA).unwrap();

        let dek = random_dek();
        let pin_salt = random_salt().to_vec();
        let pin_params = serde_json::to_vec(&KdfParams::PIN).unwrap();
        let mut pin_kek = kdf::derive_pin_kek("123456", &pin_salt, &KdfParams::PIN).unwrap();
        let verifier = keywrap::pin_verifier_for_kek(&pin_kek).to_vec();
        let wrapped = wrap_dek(&dek, &pin_kek).unwrap();
        kdf::zeroize_key(&mut pin_kek);

        let row = KeywrapRow {
            id: 1,
            role: PinRole::Real,
            pin_salt,
            pin_params,
            pin_wrapped_dek: wrapped,
            pin_verifier: verifier,
            rec_salt: vec![],
            rec_params: vec![],
            rec_wrapped_dek: vec![],
            backup_salt: vec![],
            version: 1,
            created_at: 1000,
            updated_at: 1000,
        };
        keywrap::upsert(&conn, &row).unwrap();
        drop(conn);
        if !seal_keystore(&scratch, &keystore) {
            return;
        }

        migrate_single_to_pde(&real_db).unwrap();
        migrate_single_to_pde(&real_db).unwrap();

        let conn = crate::commands::auth::open_keystore(&keystore).unwrap();
        let all = keywrap::read_all(&conn).unwrap();
        assert_eq!(all.len(), 3);
    }
}

/// Collision-guard tests. These run on every platform: `reject_pin_collision`
/// takes a plain `rusqlite::Connection`, so unlike the `try_unlock` tests it
/// does not need the Windows-only DPAPI keystore.
#[cfg(test)]
mod collision_tests {
    use super::*;
    use crate::crypto::kdf::derive_pin_kek;
    use crate::db::keywrap::{pin_verifier_for_kek, KEYSTORE_SCHEMA};

    /// Keystore with the three PDE roles, each wrapped under its own PIN.
    fn keystore(real: &str, decoy: &str, duress: &str) -> rusqlite::Connection {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(KEYSTORE_SCHEMA).unwrap();

        let dek_real = random_dek();
        let dek_decoy = random_dek();
        let pin_params = serde_json::to_vec(&KdfParams::PIN).unwrap();
        let rec_params = serde_json::to_vec(&KdfParams::RECOVERY).unwrap();

        for (id, role, pin, dek) in [
            (1, PinRole::Real, real, &dek_real),
            (2, PinRole::Decoy, decoy, &dek_decoy),
            (3, PinRole::Duress, duress, &dek_decoy),
        ] {
            let pin_salt = random_salt();
            let mut kek = derive_pin_kek(pin, &pin_salt, &KdfParams::PIN).unwrap();
            let verifier = pin_verifier_for_kek(&kek).to_vec();
            let wrapped = wrap_dek(dek, &kek).unwrap();
            kdf::zeroize_key(&mut kek);

            keywrap::upsert(
                &conn,
                &KeywrapRow {
                    id,
                    role,
                    pin_salt: pin_salt.to_vec(),
                    pin_params: pin_params.clone(),
                    pin_wrapped_dek: wrapped,
                    pin_verifier: verifier,
                    rec_salt: random_salt().to_vec(),
                    rec_params: rec_params.clone(),
                    rec_wrapped_dek: vec![],
                    backup_salt: random_salt().to_vec(),
                    version: 1,
                    created_at: 1000,
                    updated_at: 1000,
                },
            )
            .unwrap();
        }
        conn
    }

    #[test]
    fn a_duress_pin_equal_to_the_real_pin_is_refused() {
        // try_unlock reads ORDER BY id and takes the first match, so this
        // collision would let the real database open with no wipe -- duress
        // failing open, silently, which is the whole feature inverted.
        let conn = keystore("111111", "222222", "333333");
        let err = reject_pin_collision(&conn, "111111", PinRole::Duress).unwrap_err();
        assert!(matches!(err, AppError::Validation(_)), "got {err:?}");
    }

    #[test]
    fn a_decoy_pin_equal_to_the_real_pin_is_refused() {
        let conn = keystore("111111", "222222", "333333");
        let err = reject_pin_collision(&conn, "111111", PinRole::Decoy).unwrap_err();
        assert!(matches!(err, AppError::Validation(_)), "got {err:?}");
    }

    #[test]
    fn a_duress_pin_equal_to_the_decoy_pin_is_refused() {
        let conn = keystore("111111", "222222", "333333");
        let err = reject_pin_collision(&conn, "222222", PinRole::Duress).unwrap_err();
        assert!(matches!(err, AppError::Validation(_)), "got {err:?}");
    }

    #[test]
    fn a_distinct_pin_is_accepted() {
        let conn = keystore("111111", "222222", "333333");
        reject_pin_collision(&conn, "444444", PinRole::Duress).unwrap();
    }

    #[test]
    fn re_setting_a_role_to_its_own_current_pin_is_allowed() {
        // The row being rewritten is skipped, so an owner re-entering the same
        // duress PIN is a no-op rather than an error.
        let conn = keystore("111111", "222222", "333333");
        reject_pin_collision(&conn, "333333", PinRole::Duress).unwrap();
    }
}
