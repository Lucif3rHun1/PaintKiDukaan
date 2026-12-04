//! Argon2id key derivation for the PKB1 backup envelope.

use argon2::{Algorithm, Argon2, Params, Version};
use zeroize::Zeroize;

use crate::backup::{
    BackupError, BackupResult, BACKUP_ARGON2_M_COST_KIB, BACKUP_ARGON2_P_COST, BACKUP_ARGON2_T_COST,
};

/// Test-only low-cost profile (8 MiB / t=1 / p=1). `derive_backup_key_with_params`
/// remaps the exact production envelope profile onto it under `cfg(test)` so
/// PKB1 round-trip tests run in milliseconds; production builds never see it.
/// The real 256 MiB profile is proven by `real_cost_backup_kdf_proof` below.
#[cfg(test)]
pub const TEST_M_COST_KIB: u32 = 8 * 1024;
#[cfg(test)]
pub const TEST_T_COST: u32 = 1;
#[cfg(test)]
pub const TEST_P_COST: u32 = 1;

/// `#[cfg(test)]` only: exact production envelope triple maps to TEST,
/// everything else (corrupt/crafted headers) passes through so the range
/// checks keep testing the real validator.
#[cfg(test)]
fn effective_test_cost(m_cost_kib: u32, t_cost: u32, p_cost: u32) -> (u32, u32, u32) {
    if (m_cost_kib, t_cost, p_cost)
        == (
            BACKUP_ARGON2_M_COST_KIB,
            BACKUP_ARGON2_T_COST,
            BACKUP_ARGON2_P_COST,
        )
    {
        (TEST_M_COST_KIB, TEST_T_COST, TEST_P_COST)
    } else {
        (m_cost_kib, t_cost, p_cost)
    }
}

pub fn derive_backup_key(passphrase: &str, salt: &[u8; 16]) -> BackupResult<[u8; 32]> {
    derive_backup_key_with_params(
        passphrase,
        salt,
        BACKUP_ARGON2_M_COST_KIB,
        BACKUP_ARGON2_T_COST,
        BACKUP_ARGON2_P_COST,
    )
}

/// On the restore path the cost parameters come verbatim out of a
/// user-supplied `.pkb1` header, so an out-of-range value means a corrupt or
/// crafted envelope — report it instead of panicking during the one operation
/// that must degrade gracefully.
pub fn derive_backup_key_with_params(
    passphrase: &str,
    salt: &[u8; 16],
    m_cost_kib: u32,
    t_cost: u32,
    p_cost: u32,
) -> BackupResult<[u8; 32]> {
    // Test builds remap the production envelope profile onto TEST (above);
    // production restores hash with the header's params verbatim.
    #[cfg(test)]
    let (m_cost_kib, t_cost, p_cost) = effective_test_cost(m_cost_kib, t_cost, p_cost);
    let params = Params::new(m_cost_kib, t_cost, p_cost, Some(32))
        .map_err(|e| BackupError::Argon2(format!("invalid envelope parameters: {e}")))?;

    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut okm = [0u8; 32];

    if let Err(e) = argon2.hash_password_into(passphrase.as_bytes(), salt, &mut okm) {
        // Zeroise before bailing out so a partial derivation never lingers.
        okm.zeroize();
        return Err(BackupError::Argon2(e.to_string()));
    }

    let key = okm;
    okm.zeroize();
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derive_is_deterministic() {
        let salt = [7u8; 16];
        let k1 = derive_backup_key("correct horse battery staple", &salt).unwrap();
        let k2 = derive_backup_key("correct horse battery staple", &salt).unwrap();
        assert_eq!(k1, k2);
    }

    #[test]
    fn different_salts_differ() {
        let salt1 = [7u8; 16];
        let salt2 = [8u8; 16];
        let k1 = derive_backup_key("correct horse battery staple", &salt1).unwrap();
        let k2 = derive_backup_key("correct horse battery staple", &salt2).unwrap();
        assert_ne!(k1, k2);
    }

    /// Regression: a `.pkb1` whose m_cost field was zeroed by truncation or
    /// bit-rot used to panic inside `Params::new` instead of surfacing as a
    /// restore error.
    #[test]
    fn out_of_range_envelope_params_error_instead_of_panicking() {
        let salt = [7u8; 16];
        assert!(derive_backup_key_with_params("pw", &salt, 0, 3, 1).is_err());
        assert!(derive_backup_key_with_params("pw", &salt, 8, 3, 4).is_err());
    }

    /// Real-cost proof (PKB1 envelope path, 256 MiB / t=3): builds Argon2
    /// directly against the production constants, bypassing the low-cost
    /// test mapping. The ONLY test that pays the production PKB1 price.
    #[test]
    fn real_cost_backup_kdf_proof() {
        let params = Params::new(
            BACKUP_ARGON2_M_COST_KIB,
            BACKUP_ARGON2_T_COST,
            BACKUP_ARGON2_P_COST,
            Some(32),
        )
        .unwrap();
        let a2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
        let salt = [3u8; 16];
        let mut out = [0u8; 32];
        a2.hash_password_into(b"correct horse battery staple", &salt, &mut out)
            .unwrap();
        assert_ne!(out, [0u8; 32]);
    }
}
