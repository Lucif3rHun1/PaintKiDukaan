//! PKB2 pure byte codec (lane F). No commands, DB, keystore, journal, FS.
//!
//! B wires this after F: hold [`acquire_operation`] across
//! reauth/verify/commit, stream the staged DB through [`seal_archive`] /
//! [`open_archive`], `create_new` the [`archive_filename`] target itself.
//! Partial DB output lands ONLY in caller-owned staging the caller
//! quarantines or discards — never a live path. META/DEK return only
//! after EVERY chunk passes AEAD.

pub mod format;
pub mod journal;
pub mod profile;

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine as _;
use rand::{rngs::OsRng, RngCore};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

pub use format::{
    cipher_len_for, AeadSpec, Counts, KdfSpec, Pkb2Header, Pkb2Meta, RecoveryWrap, APP_ID,
    CHUNK_PLAIN, CONTAINER_PREFIX, DEK_LEN, KDF_M_KIB, KDF_P, KDF_T, MAGIC, MAX_CHUNKS, MAX_CIPHER,
    MAX_DB_LEN, MAX_FILE, MAX_HEADER_LEN, MAX_META_LEN, MAX_PLAIN, MIN_READER, PREFIX_LEN,
    SALT_LEN, VERSION,
};

/// Stable typed errors. No raw SQL/IO/argon text, no secrets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecError {
    BadMagic,
    Unsupported,
    Invalid(&'static str),
    TooLarge,
    KdfProfile,
    Auth,
    Truncated,
    Trailing,
    Io,
    Busy,
}

impl std::fmt::Display for CodecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CodecError::BadMagic => write!(f, "bad magic"),
            CodecError::Unsupported => write!(f, "unsupported envelope"),
            CodecError::Invalid(_) => write!(f, "invalid envelope"),
            CodecError::TooLarge => write!(f, "envelope too large"),
            CodecError::KdfProfile => write!(f, "unsupported kdf profile"),
            CodecError::Auth => write!(f, "authentication failed"),
            CodecError::Truncated => write!(f, "truncated envelope"),
            CodecError::Trailing => write!(f, "trailing bytes"),
            CodecError::Io => write!(f, "io error"),
            CodecError::Busy => write!(f, "operation in progress"),
        }
    }
}

impl From<std::io::Error> for CodecError {
    fn from(_: std::io::Error) -> Self {
        CodecError::Io
    }
}

/// 32-byte archive DEK. Redacted debug, zeroized on drop.
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct Dek(pub [u8; DEK_LEN]);

impl Dek {
    pub fn new(b: [u8; DEK_LEN]) -> Self {
        Self(b)
    }
    pub fn random() -> Self {
        let mut b = [0u8; DEK_LEN];
        OsRng.fill_bytes(&mut b);
        Self(b)
    }
}

impl std::fmt::Debug for Dek {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Dek(REDACTED)")
    }
}

/// Stack secret wiped on Drop: covers every success/error return that held
/// key material. The returned `Dek` is always a separate owned copy made
/// just before `Ok`, so scrubbing the scratch never touches caller state.
#[derive(Zeroize, ZeroizeOnDrop)]
struct SealScratch {
    framing: [u8; 25],
    pt: [u8; CHUNK_PLAIN],
}

/// Open-side scratch: routed-but-unconsumed plaintext plus the partially
/// assembled DEK. Dropped (wiped) on every return; the returned `Dek` is a
/// copy taken at the end.
#[derive(Zeroize, ZeroizeOnDrop)]
struct OpenScratch {
    framing: [u8; 25],
    dek_buf: [u8; DEK_LEN],
    tail: Vec<u8>,
}

static OP_IN_USE: AtomicBool = AtomicBool::new(false);

/// RAII single-operation permit. Exactly one holder crate-wide; drop frees.
/// Codec never auto-acquires: every public entry takes `&BackupOpPermit`,
/// so B holding the permit across reauth/verify/commit cannot double-acquire.
pub struct BackupOpPermit {
    _t: (),
}

impl Drop for BackupOpPermit {
    fn drop(&mut self) {
        OP_IN_USE.store(false, Ordering::SeqCst);
    }
}

/// Acquire before any untrusted-cost work. One conflict error, no queue.
pub fn acquire_operation() -> Result<BackupOpPermit, CodecError> {
    OP_IN_USE
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .map(|_| BackupOpPermit { _t: () })
        .map_err(|_| CodecError::Busy)
}

/// Max passphrase input accepted before KDF, in UTF-8 bytes. Checked first
/// (O(1) `len`) so unbounded input never reaches Argon2. A 12-char minimum
/// needs at most 48 bytes, so this cap never rejects a minimal valid phrase.
pub const MAX_PASSPHRASE_BYTES: usize = 1024;

/// Minimum 12 Unicode scalar chars (backend/U owns messaging). Byte cap is
/// checked first to bound the O(n) char walk and keep huge input out of KDF.
pub fn validate_passphrase(p: &str) -> Result<(), CodecError> {
    if p.len() > MAX_PASSPHRASE_BYTES {
        return Err(CodecError::Invalid("passphrase too long"));
    }
    if p.chars().count() < 12 {
        return Err(CodecError::Invalid("passphrase too short"));
    }
    Ok(())
}

fn build_nonce(prefix: &[u8; PREFIX_LEN], idx: u64) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[..4].copy_from_slice(prefix);
    n[4..12].copy_from_slice(&idx.to_be_bytes());
    n
}

#[cfg(any(test, feature = "test-kdf-cost"))]
pub mod test_kdf {
    use std::sync::{Mutex, OnceLock};
    type KdfFn = fn(&str, &[u8]) -> [u8; 32];
    pub static OVERRIDE: Mutex<Option<KdfFn>> = Mutex::new(None);
    static CALLS: Mutex<usize> = Mutex::new(0);
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    /// Global test serializer: every test holding the OP permit takes this.
    /// Poison-tolerant (test-only): a failed test must not cascade.
    pub fn lock() -> std::sync::MutexGuard<'static, ()> {
        LOCK.get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }
    /// Honours the spy override only when debug assertions hold, so a
    /// release build with the feature accidentally enabled still runs the
    /// real 256 MiB KDF. Production code never calls `set`, so the default
    /// (None) is the real path.
    pub fn opt() -> Option<KdfFn> {
        if !cfg!(debug_assertions) {
            return None;
        }
        *OVERRIDE.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn set(o: Option<KdfFn>) {
        *OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()) = o;
    }
    pub fn count() -> usize {
        *CALLS.lock().unwrap()
    }
    pub fn reset() {
        *CALLS.lock().unwrap() = 0;
    }
    pub fn spy(p: &str, s: &[u8]) -> [u8; 32] {
        *CALLS.lock().unwrap() += 1;
        let mut o = [0u8; 32];
        let h = sha2_sum(p.as_bytes(), s);
        o.copy_from_slice(&h);
        o
    }
    fn sha2_sum(a: &[u8], b: &[u8]) -> [u8; 32] {
        use sha2::Digest;
        let mut h = sha2::Sha256::new();
        h.update(a);
        h.update(b);
        h.finalize().into()
    }
}

fn derive_key(passphrase: &str, salt: &[u8]) -> Result<[u8; DEK_LEN], CodecError> {
    // Unit tests and `test-kdf-cost` integration tests may route through the
    // in-memory spy; every other build hashes at production cost.
    #[cfg(any(test, feature = "test-kdf-cost"))]
    if let Some(f) = test_kdf::opt() {
        return Ok(f(passphrase, salt));
    }
    let params =
        Params::new(KDF_M_KIB, KDF_T, KDF_P, Some(32)).map_err(|_| CodecError::KdfProfile)?;
    let a2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = [0u8; DEK_LEN];
    a2.hash_password_into(passphrase.as_bytes(), salt, &mut out)
        .map_err(|_| {
            out.zeroize();
            CodecError::KdfProfile
        })?;
    Ok(out)
}

/// Pure filename for a generation. Parses then re-emits the canonical
/// lowercase hyphenated spelling, so braced/URN/upper-case inputs map to one
/// deterministic name and raw input bytes never reach a path.
pub fn archive_filename(gen: &str) -> Result<String, CodecError> {
    let id = uuid::Uuid::parse_str(gen).map_err(|_| CodecError::Invalid("bad generation"))?;
    Ok(format!("paintkiduakan-{}.pkb2", id.hyphenated()))
}

pub struct SealReceipt {
    pub gen: String,
    pub header_len: usize,
    pub plain_len: u64,
    pub cipher_len: u64,
    pub file_len: u64,
}

pub struct OpenedArchive {
    pub dek: Dek,
    pub meta: Pkb2Meta,
    pub db_len: u64,
    pub gen: String,
    pub schema_id: String,
}

fn read_exact_n<R: Read>(r: &mut R, n: usize) -> Result<Vec<u8>, CodecError> {
    let mut b = vec![0u8; n];
    r.read_exact(&mut b).map_err(|e| {
        if e.kind() == std::io::ErrorKind::UnexpectedEof {
            CodecError::Truncated
        } else {
            CodecError::Io
        }
    })?;
    Ok(b)
}

/// Seal: stream DB (`db_len` known bytes) + DEK + typed meta into `dst`.
/// Peak RAM ~64KiB plaintext chunk; never buffers the DB.
#[allow(clippy::too_many_arguments)]
pub fn seal_archive<R: Read, W: Write>(
    _permit: &BackupOpPermit,
    mut db_src: R,
    db_len: u64,
    dek: &Dek,
    meta: &Pkb2Meta,
    passphrase: &str,
    mut dst: W,
) -> Result<SealReceipt, CodecError> {
    validate_passphrase(passphrase)?;
    if db_len > MAX_DB_LEN {
        return Err(CodecError::TooLarge);
    }
    // Wrapped-DEK + owner/shop plaintext JSON; Zeroizing wipes on every exit.
    let meta_bytes = Zeroizing::new(meta.to_json_bytes()?);
    let meta_len = meta_bytes.len() as u64;
    let plain_len = CONTAINER_PREFIX as u64 + DEK_LEN as u64 + db_len + meta_len;
    if plain_len > MAX_PLAIN {
        return Err(CodecError::TooLarge);
    }
    let chunks = plain_len.div_ceil(CHUNK_PLAIN as u64);
    if chunks > MAX_CHUNKS {
        return Err(CodecError::TooLarge);
    }
    let cipher_len = cipher_len_for(plain_len);

    let mut salt = [0u8; SALT_LEN];
    let mut prefix = [0u8; PREFIX_LEN];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut prefix);
    let gen = uuid::Uuid::new_v4().to_string();
    let now_ms = chrono::Utc::now().timestamp_millis();
    if now_ms <= 0 {
        return Err(CodecError::Invalid("bad timestamp"));
    }
    let header = Pkb2Header {
        format: super::backup_v2::format::FORMAT_STR.into(),
        version: VERSION,
        app_id: APP_ID.into(),
        created_ms: now_ms,
        gen: gen.clone(),
        min_reader: MIN_READER,
        schema_id: meta.schema_id.clone(),
        kdf: KdfSpec {
            alg: super::backup_v2::format::KDF_ALG.into(),
            m_kib: KDF_M_KIB,
            t: KDF_T,
            p: KDF_P,
            salt_b64: base64::Engine::encode(&base64::engine::general_purpose::STANDARD, salt),
        },
        aead: AeadSpec {
            chunk_plain: CHUNK_PLAIN as u32,
            prefix_b64: base64::Engine::encode(&base64::engine::general_purpose::STANDARD, prefix),
        },
        payload_plain_len: plain_len,
        ciphertext_len: cipher_len,
    };
    let header_bytes =
        serde_json::to_vec(&header).map_err(|_| CodecError::Invalid("header encode"))?;
    if header_bytes.len() > MAX_HEADER_LEN {
        return Err(CodecError::TooLarge);
    }
    header.validate(header_bytes.len())?;
    let total_file = 6 + header_bytes.len() as u64 + cipher_len;
    if total_file > MAX_FILE {
        return Err(CodecError::TooLarge);
    }

    // Raw KEK exists only for cipher construction; the cipher keeps its own
    // copy until drop. Wipe ours at once so every later return is clean.
    let mut key = derive_key(passphrase, &salt)?;
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key));
    key.zeroize();

    dst.write_all(MAGIC)?;
    dst.write_all(&(header_bytes.len() as u16).to_be_bytes())?;
    dst.write_all(&header_bytes)?;

    // Plaintext container streamed in 64KiB units: 25-byte framing, DEK, DB, META.
    // Scratch (incl. transient DEK bytes) wipes itself on every return.
    let mut scratch = SealScratch {
        framing: [0u8; 25],
        pt: [0u8; CHUNK_PLAIN],
    };
    scratch.framing[0] = 3;
    scratch.framing[1..9].copy_from_slice(&(DEK_LEN as u64).to_be_bytes());
    scratch.framing[9..17].copy_from_slice(&db_len.to_be_bytes());
    scratch.framing[17..25].copy_from_slice(&meta_len.to_be_bytes());

    let mut stage: u8 = 0; // 0 framing, 1 dek, 2 db, 3 meta, 4 done
    let mut f_off = 0usize;
    let mut dek_off = 0usize;
    let mut db_left = db_len;
    let mut meta_off = 0usize;
    let mut idx: u64 = 0;
    let mut db_eof_ok = db_len == 0;
    loop {
        let mut n = 0usize;
        while n < CHUNK_PLAIN && stage < 4 {
            match stage {
                0 => {
                    let take = (25 - f_off).min(CHUNK_PLAIN - n);
                    scratch.pt[n..n + take].copy_from_slice(&scratch.framing[f_off..f_off + take]);
                    f_off += take;
                    n += take;
                    if f_off == 25 {
                        stage = 1;
                    }
                }
                1 => {
                    let take = (DEK_LEN - dek_off).min(CHUNK_PLAIN - n);
                    scratch.pt[n..n + take].copy_from_slice(&dek.0[dek_off..dek_off + take]);
                    dek_off += take;
                    n += take;
                    if dek_off == DEK_LEN {
                        stage = 2;
                    }
                }
                2 => {
                    if db_left == 0 {
                        // Verify db_src has no extra bytes beyond db_len.
                        let mut one = [0u8; 1];
                        match db_src.read(&mut one) {
                            Ok(0) => {}
                            _ => return Err(CodecError::Invalid("db length mismatch")),
                        }
                        db_eof_ok = true;
                        stage = 3;
                    } else {
                        let want = (db_left as usize).min(CHUNK_PLAIN - n);
                        let got = db_src.read(&mut scratch.pt[n..n + want])?;
                        if got == 0 {
                            return Err(CodecError::Truncated);
                        }
                        n += got;
                        db_left -= got as u64;
                    }
                }
                _ => {
                    let take = (meta_bytes.len() - meta_off).min(CHUNK_PLAIN - n);
                    scratch.pt[n..n + take]
                        .copy_from_slice(&meta_bytes.as_slice()[meta_off..meta_off + take]);
                    meta_off += take;
                    n += take;
                    if meta_off == meta_bytes.len() {
                        stage = 4;
                    }
                }
            }
        }
        if n == 0 {
            break;
        }
        let nb = build_nonce(&prefix, idx);
        #[allow(deprecated)]
        let ct = cipher
            .encrypt(
                Nonce::from_slice(&nb),
                Payload {
                    msg: &scratch.pt[..n],
                    aad: &header_bytes,
                },
            )
            .map_err(|_| CodecError::Auth)?;
        dst.write_all(&ct)?;
        idx += 1;
        if stage == 4 {
            break;
        }
    }
    if !db_eof_ok || stage != 4 || idx != chunks {
        return Err(CodecError::Invalid("framing"));
    }
    // Cipher keeps key material until drop; release it before returning.
    drop(cipher);
    Ok(SealReceipt {
        gen,
        header_len: header_bytes.len(),
        plain_len,
        cipher_len,
        file_len: total_file,
    })
}

/// Open: pre-KDF structural caps first, then stream-decrypt each chunk
/// (AAD = raw header) into caller staging. META/DEK return only when whole
/// payload verifies. Fails if `src` IO drops or lengths mismatch.
pub fn open_archive<R: Read, W: Write>(
    _permit: &BackupOpPermit,
    mut src: R,
    src_len: u64,
    mut db_staging: W,
    passphrase: &str,
) -> Result<OpenedArchive, CodecError> {
    validate_passphrase(passphrase)?;
    let magic = read_exact_n(&mut src, 4)?;
    if magic == b"PKB1" {
        return Err(CodecError::Unsupported);
    }
    if magic.as_slice() != MAGIC {
        return Err(CodecError::BadMagic);
    }
    let hl = read_exact_n(&mut src, 2)?;
    let header_len = u16::from_be_bytes([hl[0], hl[1]]) as usize;
    if header_len == 0 || header_len > MAX_HEADER_LEN {
        return Err(CodecError::TooLarge);
    }
    let header_bytes = read_exact_n(&mut src, header_len)?;
    let header: Pkb2Header = serde_json::from_slice(&header_bytes)
        .map_err(|_| CodecError::Invalid("bad header json"))?;
    header.validate(header_len)?;
    let expect_file = 6 + header_len as u64 + header.ciphertext_len;
    if expect_file != src_len || expect_file > MAX_FILE {
        return Err(CodecError::Invalid("bad file length"));
    }
    let n_chunks = header.payload_plain_len.div_ceil(CHUNK_PLAIN as u64);
    if n_chunks == 0 || n_chunks > MAX_CHUNKS {
        return Err(CodecError::TooLarge);
    }

    let salt = base64::engine::general_purpose::STANDARD
        .decode(&header.kdf.salt_b64)
        .map_err(|_| CodecError::Invalid("bad kdf salt"))?;
    let prefix_raw = base64::engine::general_purpose::STANDARD
        .decode(&header.aead.prefix_b64)
        .map_err(|_| CodecError::Invalid("bad nonce prefix"))?;
    let mut prefix = [0u8; PREFIX_LEN];
    prefix.copy_from_slice(&prefix_raw);
    // Raw KEK exists only for cipher construction; the cipher keeps its own
    // copy until drop. Wipe ours at once so every later return is clean.
    let mut key = derive_key(passphrase, &salt)?;
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key));
    key.zeroize();

    // Incremental framer: 25-byte prefix -> lens -> DEK(32) -> DB -> META.
    // Scratch (routed plaintext + partial DEK) wipes itself on every return.
    let mut scratch = OpenScratch {
        framing: [0u8; 25],
        dek_buf: [0u8; DEK_LEN],
        tail: Vec::new(),
    };
    let mut lens: Option<(u64, u64, u64)> = None;
    let mut dek_got = 0usize;
    // Assembled META plaintext (wrapped DEK + owner/shop data); wiped on drop.
    let mut meta_buf: Zeroizing<Vec<u8>> = Zeroizing::new(Vec::new());
    let mut meta_cap = 0usize;
    let mut db_left = 0u64;
    let mut pt_total = 0u64;
    let mut ct_total = 0u64;
    // unrouted plaintext (< 25+32 window) lives in scratch.tail

    for idx in 0..n_chunks {
        let last = idx + 1 == n_chunks;
        let pt_len = if last {
            let r = header.payload_plain_len % CHUNK_PLAIN as u64;
            if r == 0 {
                CHUNK_PLAIN as u64
            } else {
                r
            }
        } else {
            CHUNK_PLAIN as u64
        };
        let ct_want = (pt_len + 16) as usize;
        let ct = read_exact_n(&mut src, ct_want)?;
        ct_total += ct_want as u64;
        let nb = build_nonce(&prefix, idx);
        #[allow(deprecated)]
        let mut pt = cipher
            .decrypt(
                Nonce::from_slice(&nb),
                Payload {
                    msg: ct.as_slice(),
                    aad: header_bytes.as_slice(),
                },
            )
            .map_err(|_| CodecError::Auth)?;
        if pt.len() as u64 != pt_len {
            pt.zeroize();
            return Err(CodecError::Auth);
        }
        scratch.tail.extend_from_slice(&pt);
        pt_total += pt.len() as u64;
        pt.zeroize();
        // Route buffered plaintext in order.
        loop {
            if lens.is_none() {
                if scratch.tail.len() < 25 {
                    break;
                }
                scratch.framing.copy_from_slice(&scratch.tail[..25]);
                // Copy out: `drain` below mutably borrows tail.
                let f = scratch.framing;
                if f[0] != 3 {
                    return Err(CodecError::Invalid("bad section count"));
                }
                let d = u64::from_be_bytes([f[1], f[2], f[3], f[4], f[5], f[6], f[7], f[8]]);
                let b = u64::from_be_bytes([f[9], f[10], f[11], f[12], f[13], f[14], f[15], f[16]]);
                let m =
                    u64::from_be_bytes([f[17], f[18], f[19], f[20], f[21], f[22], f[23], f[24]]);
                // Post-AEAD component caps: DB artifact cap + META cap.
                if d as usize != DEK_LEN || b > MAX_DB_LEN || m > MAX_META_LEN {
                    return Err(CodecError::Invalid("bad section lengths"));
                }
                if CONTAINER_PREFIX as u64 + d + b + m != header.payload_plain_len {
                    return Err(CodecError::Invalid("framing sum"));
                }
                lens = Some((d, b, m));
                meta_cap = m as usize;
                db_left = b;
                meta_buf.reserve(meta_cap.min(1 << 20));
                scratch.tail.drain(..25);
            } else if let Some((_, b, m)) = lens {
                let _ = (b, m);
                if dek_got < DEK_LEN {
                    let take = (DEK_LEN - dek_got).min(scratch.tail.len());
                    if take == 0 {
                        break;
                    }
                    scratch.dek_buf[dek_got..dek_got + take].copy_from_slice(&scratch.tail[..take]);
                    dek_got += take;
                    scratch.tail.drain(..take);
                } else if db_left > 0 {
                    if scratch.tail.is_empty() {
                        break;
                    }
                    let take = (db_left as usize).min(scratch.tail.len());
                    db_staging.write_all(&scratch.tail[..take])?;
                    scratch.tail.drain(..take);
                    db_left -= take as u64;
                } else if meta_buf.len() < meta_cap {
                    let take = (meta_cap - meta_buf.len()).min(scratch.tail.len());
                    if take == 0 {
                        break;
                    }
                    meta_buf.extend_from_slice(&scratch.tail[..take]);
                    scratch.tail.drain(..take);
                } else {
                    break;
                }
            }
            if scratch.tail.is_empty() {
                break;
            }
        }
    }
    if !scratch.tail.is_empty() || pt_total != header.payload_plain_len {
        return Err(CodecError::Invalid("framing"));
    }
    let (_, _, m) = lens.ok_or(CodecError::Invalid("framing"))?;
    if dek_got != DEK_LEN || db_left != 0 || meta_buf.len() != m as usize {
        return Err(CodecError::Invalid("framing"));
    }
    if ct_total != header.ciphertext_len {
        return Err(CodecError::Invalid("bad ciphertext length"));
    }
    // No trailing bytes.
    let mut one = [0u8; 1];
    match src.read(&mut one) {
        Ok(0) => {}
        Ok(_) => return Err(CodecError::Trailing),
        Err(e) => return Err(CodecError::from(e)),
    }
    // Flush staging write errors here (secret buffers already RAM-only).
    db_staging.flush()?;
    let meta = Pkb2Meta::from_json_bytes(meta_buf.as_slice())?;
    if meta.schema_id != header.schema_id {
        return Err(CodecError::Invalid("schema mismatch"));
    }
    let db_len =
        header.payload_plain_len - CONTAINER_PREFIX as u64 - DEK_LEN as u64 - meta_buf.len() as u64;
    // Cipher keeps key material until drop; release it before returning.
    drop(cipher);
    // Copy out: `scratch` (incl. the source bytes) wipes itself on drop.
    // The returned Dek is a separate owned value the caller can use.
    let dek = Dek::new(scratch.dek_buf);
    Ok(OpenedArchive {
        dek,
        meta,
        db_len,
        gen: header.gen.clone(),
        schema_id: header.schema_id.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[allow(unused_imports)]
    use base64::Engine as _;

    fn test_meta(tag: &str) -> Pkb2Meta {
        let e = base64::engine::general_purpose::STANDARD;
        Pkb2Meta {
            shop_name: format!("shop-{tag}"),
            owner_label: "owner".into(),
            schema_id: "schema-final".into(),
            counts: Counts {
                items: 7,
                sales: 8,
                customers: 9,
                vendors: 10,
                users: 11,
            },
            recovery: RecoveryWrap {
                salt_b64: e.encode([11u8; 16]),
                backup_salt_b64: e.encode([12u8; 32]),
                m_kib: KDF_M_KIB,
                t: KDF_T,
                p: KDF_P,
                wrapped_dek_b64: e.encode(vec![5u8; 60]),
                wrap_version: "1".into(),
                created_ms: 42,
            },
            domain_hash_b64: e.encode([13u8; 32]),
        }
    }

    fn with_spy() -> (BackupOpPermit, std::sync::MutexGuard<'static, ()>) {
        let g = test_kdf::lock();
        test_kdf::set(Some(test_kdf::spy));
        test_kdf::reset();
        let p = acquire_operation().unwrap();
        (p, g)
    }

    #[test]
    fn golden_framing_prefix_layout() {
        let (p, _g) = with_spy();
        let db = [0xABu8; 100];
        let dek = Dek::new([7u8; 32]);
        let mut out = Vec::new();
        seal_archive(
            &p,
            &db[..],
            db.len() as u64,
            &dek,
            &test_meta("g"),
            "twelve-chars-min!",
            &mut out,
        )
        .unwrap();
        // Single-chunk file: first ct chunk spans the whole plaintext.
        let hl = u16::from_be_bytes([out[4], out[5]]) as usize;
        let hb: Pkb2Header = serde_json::from_slice(&out[6..6 + hl]).unwrap();
        let c0 = hb.payload_plain_len as usize + 16;
        let body = &out[6 + hl..];
        let salt = base64::engine::general_purpose::STANDARD
            .decode(&hb.kdf.salt_b64)
            .unwrap();
        let key = test_kdf::spy("twelve-chars-min!", &salt);
        let prefix: [u8; 4] = base64::engine::general_purpose::STANDARD
            .decode(&hb.aead.prefix_b64)
            .unwrap()
            .try_into()
            .unwrap();
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key));
        let nb = build_nonce(&prefix, 0);
        #[allow(deprecated)]
        let pt = cipher
            .decrypt(
                Nonce::from_slice(&nb),
                Payload {
                    msg: &body[..c0],
                    aad: &out[6..6 + hl],
                },
            )
            .unwrap();
        assert_eq!(pt[0], 3u8);
        assert_eq!(
            u64::from_be_bytes([pt[1], pt[2], pt[3], pt[4], pt[5], pt[6], pt[7], pt[8]]),
            32
        );
        assert_eq!(
            u64::from_be_bytes([pt[9], pt[10], pt[11], pt[12], pt[13], pt[14], pt[15], pt[16]]),
            100
        );
        let meta_len = u64::from_be_bytes([
            pt[17], pt[18], pt[19], pt[20], pt[21], pt[22], pt[23], pt[24],
        ]) as usize;
        assert_eq!(pt[25..57], [7u8; 32]);
        assert_eq!(&pt[57..57 + 100], &[0xABu8; 100]);
        assert_eq!(
            25 + 32 + 100 + meta_len as usize,
            hb.payload_plain_len as usize
        );
        drop(p);
        test_kdf::set(None);
    }

    #[test]
    fn roundtrip_opaque_db_meta_dek() {
        let (p, _g) = with_spy();
        let db: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let dek = Dek::new([0x5Au8; 32]);
        let meta = test_meta("rt");
        let mut file = Vec::new();
        let r = seal_archive(
            &p,
            &db[..],
            db.len() as u64,
            &dek,
            &meta,
            "a-very-long-phrase-123",
            &mut file,
        )
        .unwrap();
        let mut staging = Vec::new();
        let o = open_archive(
            &p,
            &file[..],
            file.len() as u64,
            &mut staging,
            "a-very-long-phrase-123",
        )
        .unwrap();
        assert_eq!(staging, db);
        assert_eq!(o.dek.0, [0x5Au8; 32]);
        assert_eq!(o.meta, meta);
        assert_eq!(o.db_len, db.len() as u64);
        assert_eq!(o.gen, r.gen);
        drop(p);
        test_kdf::set(None);
    }

    #[test]
    fn rejects_tamper_truncate_extra_reorder_v1() {
        let (p, _g) = with_spy();
        let db = vec![1u8; 70_000];
        let mut file = Vec::new();
        seal_archive(
            &p,
            &db[..],
            db.len() as u64,
            &Dek::new([1u8; 32]),
            &test_meta("t"),
            "a-very-long-phrase-123",
            &mut file,
        )
        .unwrap();
        let n = file.len() as u64;
        // Header tamper.
        let mut bad = file.clone();
        bad[10] ^= 0xFF;
        assert!(open_archive(&p, &bad[..], n, &mut Vec::new(), "a-very-long-phrase-123").is_err());
        // Ciphertext tamper.
        let mut bad2 = file.clone();
        let l = bad2.len();
        bad2[l - 5] ^= 0x01;
        assert!(open_archive(&p, &bad2[..], n, &mut Vec::new(), "a-very-long-phrase-123").is_err());
        // Truncate.
        assert!(open_archive(
            &p,
            &file[..file.len() - 10],
            n,
            &mut Vec::new(),
            "a-very-long-phrase-123"
        )
        .is_err());
        // Extra byte.
        let mut extra = file.clone();
        extra.push(0);
        assert!(open_archive(
            &p,
            &extra[..],
            n + 1,
            &mut Vec::new(),
            "a-very-long-phrase-123"
        )
        .is_err());
        // Chunk reorder (two-chunk file: swap ct chunks).
        {
            let hl = u16::from_be_bytes([file[4], file[5]]) as usize;
            let hb: Pkb2Header = serde_json::from_slice(&file[6..6 + hl]).unwrap();
            assert!(hb.ciphertext_len > 65_552);
            let off = 6 + hl;
            let c0 = 65_536 + 16;
            let mut sw = Vec::new();
            sw.extend_from_slice(&file[..off]);
            sw.extend_from_slice(&file[off + c0..]);
            sw.extend_from_slice(&file[off..off + c0]);
            assert_eq!(sw.len() as u64, n);
            assert!(
                open_archive(&p, &sw[..], n, &mut Vec::new(), "a-very-long-phrase-123").is_err()
            );
        }
        // v1 refused without decryption.
        let mut v1 = b"PKB1".to_vec();
        v1.extend_from_slice(&[0u8; 64]);
        assert!(matches!(
            open_archive(
                &p,
                &v1[..],
                v1.len() as u64,
                &mut Vec::new(),
                "a-very-long-phrase-123"
            ),
            Err(CodecError::Unsupported)
        ));
        drop(p);
        test_kdf::set(None);
    }

    #[test]
    fn u64_framing_boundaries_and_prefix() {
        assert_eq!(CONTAINER_PREFIX, 25);
        // u64 lens cover the full 32 GiB artifact range (u32 would top out at 4 GiB).
        let big: u64 = u32::MAX as u64 + 1;
        assert!(big <= MAX_DB_LEN);
        assert_eq!(u64::from_be_bytes(big.to_be_bytes()), big);
        // MAX_PLAIN boundary: exactly at cap seals structurally (small-DB path
        // proves the arithmetic; the full 32 GiB is never allocated in tests).
        assert_eq!(MAX_PLAIN.div_ceil(CHUNK_PLAIN as u64), MAX_CHUNKS);
        assert_eq!(cipher_len_for(MAX_PLAIN), MAX_CIPHER);
    }

    #[test]
    fn version2_header_rejected() {
        use base64::Engine as _;
        let e = base64::engine::general_purpose::STANDARD;
        let h = Pkb2Header {
            format: format::FORMAT_STR.into(),
            version: 2,
            app_id: APP_ID.into(),
            created_ms: 42,
            gen: uuid::Uuid::new_v4().to_string(),
            min_reader: 2,
            schema_id: "s1".into(),
            kdf: KdfSpec {
                alg: format::KDF_ALG.into(),
                m_kib: KDF_M_KIB,
                t: KDF_T,
                p: KDF_P,
                salt_b64: e.encode([1u8; 16]),
            },
            aead: AeadSpec {
                chunk_plain: CHUNK_PLAIN as u32,
                prefix_b64: e.encode([2u8; 4]),
            },
            payload_plain_len: 25 + 32 + 16 + 100,
            ciphertext_len: cipher_len_for(25 + 32 + 16 + 100),
        };
        assert_eq!(
            h.validate(serde_json::to_vec(&h).unwrap().len()),
            Err(CodecError::Unsupported)
        );
    }

    #[test]
    fn preauth_rejects_before_kdf() {
        let (p, _g) = with_spy();
        let db = [0u8; 16];
        let mut file = Vec::new();
        seal_archive(
            &p,
            &db[..],
            16,
            &Dek::new([0u8; 32]),
            &test_meta("k"),
            "a-very-long-phrase-123",
            &mut file,
        )
        .unwrap();
        let n = file.len() as u64;
        test_kdf::reset();
        // Wrong file length claim.
        assert!(open_archive(
            &p,
            &file[..],
            n + 7,
            &mut Vec::new(),
            "a-very-long-phrase-123"
        )
        .is_err());
        assert_eq!(test_kdf::count(), 0);
        // Wrong KDF profile in header (re-sign not needed: header tamper -> auth OR profile;
        // craft fresh header with bad profile instead).
        let hl = u16::from_be_bytes([file[4], file[5]]) as usize;
        let mut hb: Pkb2Header = serde_json::from_slice(&file[6..6 + hl]).unwrap();
        hb.kdf.m_kib = 524_288;
        assert_eq!(hb.validate(hl), Err(CodecError::KdfProfile));
        assert_eq!(test_kdf::count(), 0);
        drop(p);
        test_kdf::set(None);
    }

    #[test]
    fn salt_prefix_gen_unique_old_archive_unaffected() {
        let (p, _g) = with_spy();
        let db = vec![9u8; 32];
        let mut f1 = Vec::new();
        let mut f2 = Vec::new();
        let r1 = seal_archive(
            &p,
            &db[..],
            32,
            &Dek::new([1u8; 32]),
            &test_meta("u"),
            "a-very-long-phrase-123",
            &mut f1,
        )
        .unwrap();
        let r2 = seal_archive(
            &p,
            &db[..],
            32,
            &Dek::new([1u8; 32]),
            &test_meta("u"),
            "a-very-long-phrase-123",
            &mut f2,
        )
        .unwrap();
        assert_ne!(r1.gen, r2.gen);
        assert_ne!(f1, f2);
        // Old archive still opens after newer seals exist.
        let mut s = Vec::new();
        let o = open_archive(
            &p,
            &f1[..],
            f1.len() as u64,
            &mut s,
            "a-very-long-phrase-123",
        )
        .unwrap();
        assert_eq!(s, db);
        assert_eq!(o.gen, r1.gen);
        drop(p);
        test_kdf::set(None);
    }

    #[test]
    fn streaming_peak_bounded() {
        struct Peak {
            max: usize,
            total: usize,
        }
        struct MW<'a> {
            p: &'a mut Peak,
        }
        impl Write for MW<'_> {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.p.max = self.p.max.max(b.len());
                self.p.total += b.len();
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let (p, _g) = with_spy();
        let db: Vec<u8> = (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let mut peak = Peak { max: 0, total: 0 };
        {
            let mut w = MW { p: &mut peak };
            seal_archive(
                &p,
                &db[..],
                db.len() as u64,
                &Dek::new([3u8; 32]),
                &test_meta("s"),
                "a-very-long-phrase-123",
                &mut w,
            )
            .unwrap();
        }
        assert!(
            peak.max <= 65_536 + 16,
            "max write {} exceeds one chunk",
            peak.max
        );
        assert!(peak.total < 300_000);
        drop(p);
        test_kdf::set(None);
    }

    #[test]
    fn permit_single_conflict_release() {
        let _g = test_kdf::lock();
        test_kdf::set(Some(test_kdf::spy));
        let a = acquire_operation().unwrap();
        assert_eq!(acquire_operation().err(), Some(CodecError::Busy));
        drop(a);
        let _b = acquire_operation().unwrap();
        test_kdf::set(None);
    }

    #[test]
    fn real_kdf_roundtrip_small() {
        let _g = test_kdf::lock();
        test_kdf::set(None);
        let p = acquire_operation().unwrap();
        let db = vec![0xCDu8; 1024];
        let mut file = Vec::new();
        let r = seal_archive(
            &p,
            &db[..],
            1024,
            &Dek::new([0x11u8; 32]),
            &test_meta("real"),
            "real-kdf-phrase-12345",
            &mut file,
        )
        .unwrap();
        let mut s = Vec::new();
        let o = open_archive(
            &p,
            &file[..],
            file.len() as u64,
            &mut s,
            "real-kdf-phrase-12345",
        )
        .unwrap();
        assert_eq!(s, db);
        assert_eq!(o.gen, r.gen);
        assert_eq!(
            archive_filename(&r.gen).unwrap(),
            format!("paintkiduakan-{}.pkb2", r.gen)
        );
        drop(p);
    }

    #[test]
    fn passphrase_byte_cap_hits_before_kdf() {
        let (p, _g) = with_spy();
        // 1025 bytes: over cap regardless of char count; KDF must not run.
        let big = "a".repeat(1025);
        assert_eq!(
            validate_passphrase(&big),
            Err(CodecError::Invalid("passphrase too long"))
        );
        test_kdf::reset();
        let db = [0u8; 16];
        assert!(seal_archive(
            &p,
            &db[..],
            16,
            &Dek::new([0u8; 32]),
            &test_meta("cap"),
            &big,
            &mut Vec::new(),
        )
        .is_err());
        assert_eq!(test_kdf::count(), 0);
        assert!(open_archive(&p, &db[..], 16, &mut Vec::new(), &big).is_err());
        assert_eq!(test_kdf::count(), 0);
        // Boundary + Unicode compat: 12 multi-byte chars pass min, 1024
        // bytes pass cap, 11 chars still fail min.
        assert!(validate_passphrase(&"é".repeat(12)).is_ok());
        assert!(validate_passphrase(&"a".repeat(1024)).is_ok());
        assert_eq!(
            validate_passphrase(&"a".repeat(11)),
            Err(CodecError::Invalid("passphrase too short"))
        );
        drop(p);
        test_kdf::set(None);
    }

    #[test]
    fn archive_filename_canonicalizes_spellings() {
        let canon = "550e8400-e29b-41d4-a716-446655440000";
        let want = format!("paintkiduakan-{canon}.pkb2");
        for spell in [
            canon,
            "550E8400-E29B-41D4-A716-446655440000",
            "{550e8400-e29b-41d4-a716-446655440000}",
            "urn:uuid:550e8400-e29b-41d4-a716-446655440000",
            "550e8400e29b41d4a716446655440000",
        ] {
            assert_eq!(archive_filename(spell).unwrap(), want);
        }
        for bad in ["", "not-a-uuid", "../../etc", "550e8400-e29b-41d4-a716"] {
            assert!(archive_filename(bad).is_err());
        }
    }
}
