//! Argon2id key derivation for the PKB1 backup envelope.

use argon2::{Algorithm, Argon2, Params, Version};
use zeroize::Zeroize;

use crate::backup::{
    BackupError, BackupResult, BACKUP_ARGON2_M_COST_KIB, BACKUP_ARGON2_P_COST,
    BACKUP_ARGON2_T_COST,
};

pub fn derive_backup_key(passphrase: &str, salt: &[u8; 16]) -> BackupResult<[u8; 32]> {
    derive_backup_key_with_params(passphrase, salt, BACKUP_ARGON2_M_COST_KIB, BACKUP_ARGON2_T_COST, BACKUP_ARGON2_P_COST)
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
}
