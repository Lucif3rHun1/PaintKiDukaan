//! PKB2 envelope header + metadata types (pure format, no I/O, no KDF).
//!
//! Wire: `PKB2` + u16BE header-len (<= 8192) + JSON header bytes (the AAD)
//! + chunked AES-256-GCM body.
//!
//! Plaintext container: `u8 count=3` +
//! three u64BE section lens, then DEK(32) + DB(<=32GiB) + META(<=1MiB).

use base64::Engine as _;
use serde::{Deserialize, Serialize};

use super::CodecError;

pub const MAGIC: &[u8; 4] = b"PKB2";
pub const FORMAT_STR: &str = "pkb2";
pub const VERSION: u32 = 3;
pub const APP_ID: &str = "in.paintkiduakan.master";
pub const MIN_READER: u32 = 3;
pub const MAX_HEADER_LEN: usize = 8192;

pub const CHUNK_PLAIN: usize = 65_536;
pub const SALT_LEN: usize = 16;
pub const PREFIX_LEN: usize = 4;
pub const DEK_LEN: usize = 32;
/// Artifact cap for the staged source DB (32 GiB). Enforced on the trusted
/// seal input length and post-AEAD on decrypted section lens — never as a
/// pre-auth gate on untrusted bytes (pre-auth covers only plain/cipher/file
/// caps + fixed KDF/chunk profile).
pub const MAX_DB_LEN: u64 = 34_359_738_368;
pub const MAX_META_LEN: u64 = 1_048_576;
pub const CONTAINER_PREFIX: usize = 25; // u8 count + 3 x u64BE lens

pub const MAX_PLAIN: u64 = 34_360_787_001;
pub const MAX_CHUNKS: u64 = 524_305;
pub const MAX_CIPHER: u64 = 34_369_175_881;
pub const MAX_FILE: u64 = 34_369_184_079;

pub const KDF_ALG: &str = "argon2id";
pub const KDF_M_KIB: u32 = 262_144;
pub const KDF_T: u32 = 3;
pub const KDF_P: u32 = 1;

/// Ciphertext length for a plaintext length under the fixed 64KiB chunking.
pub const fn cipher_len_for(plain_len: u64) -> u64 {
    let chunks = plain_len.div_ceil(CHUNK_PLAIN as u64);
    plain_len + 16 * chunks
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct KdfSpec {
    pub alg: String,
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
    pub salt_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AeadSpec {
    pub chunk_plain: u32,
    pub prefix_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Pkb2Header {
    pub format: String,
    pub version: u32,
    pub app_id: String,
    pub created_ms: i64,
    pub gen: String,
    pub min_reader: u32,
    pub schema_id: String,
    pub kdf: KdfSpec,
    pub aead: AeadSpec,
    pub payload_plain_len: u64,
    pub ciphertext_len: u64,
}

impl Pkb2Header {
    /// Strict structural validation. Still UNAUTHENTICATED until every
    /// body chunk passes AEAD — callers must not trust meta/DEK yet.
    pub fn validate(&self, header_len: usize) -> Result<(), CodecError> {
        if header_len > MAX_HEADER_LEN {
            return Err(CodecError::TooLarge);
        }
        if self.format != FORMAT_STR {
            return Err(CodecError::Invalid("bad format"));
        }
        if self.version != VERSION {
            return Err(CodecError::Unsupported);
        }
        if self.app_id != APP_ID {
            return Err(CodecError::Invalid("bad app id"));
        }
        if self.min_reader != MIN_READER {
            return Err(CodecError::Invalid("bad min reader"));
        }
        if self.schema_id.is_empty() || self.schema_id.len() > 128 {
            return Err(CodecError::Invalid("bad schema id"));
        }
        if uuid::Uuid::parse_str(&self.gen).is_err() {
            return Err(CodecError::Invalid("bad generation"));
        }
        if self.created_ms <= 0 {
            return Err(CodecError::Invalid("bad timestamp"));
        }
        if self.kdf.alg != KDF_ALG
            || self.kdf.m_kib != KDF_M_KIB
            || self.kdf.t != KDF_T
            || self.kdf.p != KDF_P
        {
            return Err(CodecError::KdfProfile);
        }
        let salt = base64::engine::general_purpose::STANDARD
            .decode(&self.kdf.salt_b64)
            .map_err(|_| CodecError::Invalid("bad kdf salt"))?;
        if salt.len() != SALT_LEN {
            return Err(CodecError::Invalid("bad kdf salt"));
        }
        if self.aead.chunk_plain as usize != CHUNK_PLAIN {
            return Err(CodecError::Invalid("bad chunk size"));
        }
        let prefix = base64::engine::general_purpose::STANDARD
            .decode(&self.aead.prefix_b64)
            .map_err(|_| CodecError::Invalid("bad nonce prefix"))?;
        if prefix.len() != PREFIX_LEN {
            return Err(CodecError::Invalid("bad nonce prefix"));
        }
        if self.payload_plain_len == 0 || self.payload_plain_len > MAX_PLAIN {
            return Err(CodecError::TooLarge);
        }
        if self.ciphertext_len != cipher_len_for(self.payload_plain_len) {
            return Err(CodecError::Invalid("bad ciphertext length"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Counts {
    pub items: u64,
    pub sales: u64,
    pub customers: u64,
    pub vendors: u64,
    pub users: u64,
}

/// Real recovery-wrap subset. Never carries PIN salt, PIN wrap or verifier.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RecoveryWrap {
    pub salt_b64: String,
    pub backup_salt_b64: String,
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
    pub wrapped_dek_b64: String,
    pub wrap_version: String,
    pub created_ms: i64,
}

/// Approved META body. `domain_hash_b64` is a splice check only
/// (META/DB mismatch detector), not an identity proof.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Pkb2Meta {
    pub shop_name: String,
    pub owner_label: String,
    pub schema_id: String,
    pub counts: Counts,
    pub recovery: RecoveryWrap,
    pub domain_hash_b64: String,
}

impl std::fmt::Debug for RecoveryWrap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RecoveryWrap(REDACTED)")
    }
}

impl std::fmt::Debug for Pkb2Meta {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Pkb2Meta(REDACTED)")
    }
}

impl Pkb2Meta {
    pub fn validate(&self) -> Result<(), CodecError> {
        if self.shop_name.chars().count() > 256 || self.owner_label.chars().count() > 256 {
            return Err(CodecError::Invalid("bad meta labels"));
        }
        if self.schema_id.is_empty() || self.schema_id.len() > 128 {
            return Err(CodecError::Invalid("bad meta schema"));
        }
        let r = &self.recovery;
        let salt = base64::engine::general_purpose::STANDARD
            .decode(&r.salt_b64)
            .map_err(|_| CodecError::Invalid("bad recovery salt"))?;
        if !(16..=64).contains(&salt.len()) {
            return Err(CodecError::Invalid("bad recovery salt"));
        }
        let bsalt = base64::engine::general_purpose::STANDARD
            .decode(&r.backup_salt_b64)
            .map_err(|_| CodecError::Invalid("bad backup salt"))?;
        if !(16..=64).contains(&bsalt.len()) {
            return Err(CodecError::Invalid("bad backup salt"));
        }
        if r.m_kib != KDF_M_KIB || r.t != KDF_T || r.p != KDF_P {
            return Err(CodecError::KdfProfile);
        }
        let wdek = base64::engine::general_purpose::STANDARD
            .decode(&r.wrapped_dek_b64)
            .map_err(|_| CodecError::Invalid("bad wrapped dek"))?;
        if !(28..=128).contains(&wdek.len()) {
            return Err(CodecError::Invalid("bad wrapped dek"));
        }
        if r.wrap_version.is_empty() || r.wrap_version.len() > 16 || r.created_ms <= 0 {
            return Err(CodecError::Invalid("bad wrap header"));
        }
        let dh = base64::engine::general_purpose::STANDARD
            .decode(&self.domain_hash_b64)
            .map_err(|_| CodecError::Invalid("bad domain hash"))?;
        if dh.len() != 32 {
            return Err(CodecError::Invalid("bad domain hash"));
        }
        Ok(())
    }

    pub fn to_json_bytes(&self) -> Result<Vec<u8>, CodecError> {
        self.validate()?;
        let v = serde_json::to_vec(self).map_err(|_| CodecError::Invalid("meta encode"))?;
        if v.len() as u64 > MAX_META_LEN {
            return Err(CodecError::TooLarge);
        }
        Ok(v)
    }

    pub fn from_json_bytes(b: &[u8]) -> Result<Self, CodecError> {
        if b.len() as u64 > MAX_META_LEN {
            return Err(CodecError::TooLarge);
        }
        let m: Self =
            serde_json::from_slice(b).map_err(|_| CodecError::Invalid("bad meta json"))?;
        m.validate()?;
        Ok(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good_meta() -> Pkb2Meta {
        use base64::Engine as _;
        let e = base64::engine::general_purpose::STANDARD;
        Pkb2Meta {
            shop_name: "Shop".into(),
            owner_label: "Owner".into(),
            schema_id: "s1".into(),
            counts: Counts {
                items: 1,
                sales: 2,
                customers: 3,
                vendors: 4,
                users: 5,
            },
            recovery: RecoveryWrap {
                salt_b64: e.encode([1u8; 16]),
                backup_salt_b64: e.encode([2u8; 32]),
                m_kib: KDF_M_KIB,
                t: KDF_T,
                p: KDF_P,
                wrapped_dek_b64: e.encode(vec![9u8; 60]),
                wrap_version: "1".into(),
                created_ms: 1,
            },
            domain_hash_b64: e.encode([3u8; 32]),
        }
    }

    #[test]
    fn caps_math_exact() {
        // Corrected family: 25 + 32 + 32GiB + 1MiB; chunks = ceil/65536.
        assert_eq!(MAX_PLAIN, 25 + 32 + 34_359_738_368 + 1_048_576);
        assert_eq!(MAX_PLAIN, 34_360_787_001);
        assert_eq!(524_304u64 * 65_536, 34_360_786_944);
        const _: () = assert!(MAX_PLAIN > 524_304u64 * 65_536);
        assert_eq!(MAX_PLAIN.div_ceil(65_536), 524_305);
        assert_eq!(MAX_CHUNKS, 524_305);
        assert_eq!(cipher_len_for(MAX_PLAIN), MAX_CIPHER);
        assert_eq!(MAX_CIPHER, MAX_PLAIN + 16 * 524_305);
        assert_eq!(MAX_CIPHER, 34_369_175_881);
        assert_eq!(6 + 8192 + MAX_CIPHER, MAX_FILE);
        assert_eq!(MAX_FILE, 34_369_184_079);
        assert_eq!(cipher_len_for(1), 1 + 16);
        assert_eq!(cipher_len_for(65_536), 65_536 + 16);
        assert_eq!(cipher_len_for(65_537), 65_537 + 32);
    }

    #[test]
    fn meta_roundtrip_and_pin_smuggle_rejected() {
        let m = good_meta();
        let b = m.to_json_bytes().unwrap();
        assert_eq!(Pkb2Meta::from_json_bytes(&b).unwrap(), m);
        let evil = serde_json::json!({
            "shop_name": "s", "owner_label": "o", "schema_id": "x",
            "counts": {"items":0,"sales":0,"customers":0,"vendors":0,"users":0},
            "recovery": {"salt_b64": m.recovery.salt_b64, "backup_salt_b64": m.recovery.backup_salt_b64,
                "m_kib": KDF_M_KIB, "t": KDF_T, "p": KDF_P,
                "wrapped_dek_b64": m.recovery.wrapped_dek_b64, "wrap_version": "1", "created_ms": 1},
            "domain_hash_b64": m.domain_hash_b64,
            "pin_salt_b64": "AAAA"
        });
        assert!(Pkb2Meta::from_json_bytes(&serde_json::to_vec(&evil).unwrap()).is_err());
    }

    #[test]
    fn meta_rejects_bad_wrap_profile_and_sizes() {
        let mut m = good_meta();
        m.recovery.m_kib = 524_288;
        assert!(matches!(m.validate(), Err(CodecError::KdfProfile)));
        let mut m2 = good_meta();
        m2.shop_name = "x".repeat(257);
        assert!(m2.validate().is_err());
    }

    fn good_header() -> Pkb2Header {
        use base64::Engine as _;
        let e = base64::engine::general_purpose::STANDARD;
        let plain = 25 + 32 + 16 + 100;
        Pkb2Header {
            format: FORMAT_STR.into(),
            version: VERSION,
            app_id: APP_ID.into(),
            created_ms: 42,
            gen: uuid::Uuid::new_v4().to_string(),
            min_reader: MIN_READER,
            schema_id: "s1".into(),
            kdf: KdfSpec {
                alg: KDF_ALG.into(),
                m_kib: KDF_M_KIB,
                t: KDF_T,
                p: KDF_P,
                salt_b64: e.encode([1u8; 16]),
            },
            aead: AeadSpec {
                chunk_plain: CHUNK_PLAIN as u32,
                prefix_b64: e.encode([2u8; 4]),
            },
            payload_plain_len: plain,
            ciphertext_len: cipher_len_for(plain),
        }
    }

    #[test]
    fn header_and_specs_reject_unknown_fields() {
        let h = good_header();
        h.validate(serde_json::to_vec(&h).unwrap().len()).unwrap();
        let mut top = serde_json::to_value(&h).unwrap();
        top["zzz_top"] = serde_json::json!(1);
        assert!(serde_json::from_value::<Pkb2Header>(top).is_err());
        let mut kdf = serde_json::to_value(&h).unwrap();
        kdf["kdf"]["zzz"] = serde_json::json!(1);
        assert!(serde_json::from_value::<Pkb2Header>(kdf).is_err());
        let mut aead = serde_json::to_value(&h).unwrap();
        aead["aead"]["zzz"] = serde_json::json!(1);
        assert!(serde_json::from_value::<Pkb2Header>(aead).is_err());
    }

    #[test]
    fn counts_rejects_unknown_fields() {
        let m = good_meta();
        let mut v = serde_json::to_value(&m).unwrap();
        v["counts"]["zzz"] = serde_json::json!(1);
        assert!(Pkb2Meta::from_json_bytes(&serde_json::to_vec(&v).unwrap()).is_err());
    }

    #[test]
    fn debug_redacts_secret_bearing_meta() {
        use base64::Engine as _;
        let e = base64::engine::general_purpose::STANDARD;
        let salt = e.encode([7u8; 32]);
        let bsalt = e.encode([8u8; 32]);
        let wdek = e.encode(vec![11u8; 60]);
        let dh = e.encode([13u8; 32]);
        let m = Pkb2Meta {
            shop_name: "SECRET-SHOP-ZZ9Q".into(),
            owner_label: "SECRET-OWNER-ZZ9Q".into(),
            schema_id: "s1".into(),
            counts: Counts {
                items: 1,
                sales: 2,
                customers: 3,
                vendors: 4,
                users: 5,
            },
            recovery: RecoveryWrap {
                salt_b64: salt.clone(),
                backup_salt_b64: bsalt.clone(),
                m_kib: KDF_M_KIB,
                t: KDF_T,
                p: KDF_P,
                wrapped_dek_b64: wdek.clone(),
                wrap_version: "1".into(),
                created_ms: 1,
            },
            domain_hash_b64: dh.clone(),
        };
        for s in [format!("{m:?}"), format!("{m:#?}")] {
            for secret in [
                "SECRET-SHOP-ZZ9Q",
                "SECRET-OWNER-ZZ9Q",
                &salt,
                &bsalt,
                &wdek,
                &dh,
            ] {
                assert!(!s.contains(secret), "debug leaked secret");
            }
            assert!(s.contains("Pkb2Meta(REDACTED)"), "missing redacted marker");
        }
        for s in [format!("{:?}", m.recovery), format!("{:#?}", m.recovery)] {
            for secret in [&salt, &bsalt, &wdek] {
                assert!(!s.contains(secret), "debug leaked secret");
            }
            assert!(
                s.contains("RecoveryWrap(REDACTED)"),
                "missing redacted marker"
            );
        }
        // Wire unaffected: serde round-trip still carries full values.
        let b = m.to_json_bytes().unwrap();
        assert_eq!(Pkb2Meta::from_json_bytes(&b).unwrap(), m);
        let v = serde_json::to_vec(&m).unwrap();
        let raw = String::from_utf8(v).unwrap();
        assert!(raw.contains("SECRET-SHOP-ZZ9Q"));
    }
}
