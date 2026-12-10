//! Encrypted application log.
//!
//! The app log used to be a plaintext file written by `tauri-plugin-log`.
//! Anyone with file access could read it and it survived the session, so
//! shop names, amounts and PIN events sat on disk in the clear. This module
//! writes the same records into the encrypted, hash-chained log
//! ([`super::secure_log`]) and keeps the key wrapped with DPAPI, so the file
//! on disk is ciphertext and only the account that wrote it can read it
//! back. The Logs screen decrypts on demand and is owner-only.

use std::fs::{self, File, Metadata as FileMetadata};
use std::io::{BufRead, BufReader, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use log::{Level, LevelFilter, Log, Metadata, Record};
use zeroize::Zeroizing;

use crate::crypto::wrap::{decrypt_blob, encrypt_blob};
use crate::error::AppError;

use super::secure_log::{rotation_path, SecureLog, MAX_ROTATIONS};

/// Name of the wrapped key file, next to the log itself.
const KEY_FILE: &str = "log.key";

/// DPAPI/keyring identity for the log key. Distinct from the keystore's
/// identity so the two keys cannot be confused.
const LOG_KEY_ID: &str = "log";

/// Path of the wrapped log key.
pub fn key_path(app_data: &Path) -> PathBuf {
    app_data.join(KEY_FILE)
}

/// Path of the encrypted log.
pub fn log_path(app_data: &Path) -> PathBuf {
    app_data.join(crate::security::app_paths::log_name())
}

/// Load the log key, creating and wrapping a fresh one on first run.
///
/// The key is stored wrapped: DPAPI user scope on Windows, the OS keyring
/// elsewhere. Either way the raw key never touches disk, and only the
/// account that owns it can unwrap it.
pub fn load_or_create_key(app_data: &Path) -> Result<[u8; 32], AppError> {
    load_key(app_data, false)
}

fn load_key(app_data: &Path, require_existing: bool) -> Result<[u8; 32], AppError> {
    let path = key_path(app_data);
    match fs::read(&path) {
        Ok(wrapped) => {
            let plain = Zeroizing::new(super::dpapi_keystore::decrypt_keystore(
                &wrapped, LOG_KEY_ID,
            )?);
            return plain
                .as_slice()
                .try_into()
                .map_err(|_| AppError::Crypto("log key has the wrong length".into()));
        }
        Err(e) if e.kind() == ErrorKind::NotFound && !require_existing => {}
        Err(e) => return Err(AppError::Internal(format!("log key read: {e}"))),
    }

    let mut key = Zeroizing::new([0u8; 32]);
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, key.as_mut());
    let wrapped = super::dpapi_keystore::encrypt_keystore(key.as_ref(), LOG_KEY_ID)?;
    fs::create_dir_all(app_data).map_err(log_io)?;
    publish_private_file(&path, &wrapped)?;
    Ok(*key)
}

/// Open the encrypted log for writing.
pub fn open(app_data: &Path) -> Result<SecureLog, AppError> {
    let path = log_path(app_data);
    let key = load_key(app_data, regular_file(&path)?.is_some_and(|m| m.len() != 0))?;
    SecureLog::new(path, key)
}

/// Decrypt the log and return its entries as display lines.
pub fn read_entries(app_data: &Path, limit: Option<usize>) -> Result<Vec<String>, AppError> {
    if regular_file(&log_path(app_data))?.is_none_or(|m| m.len() == 0) {
        return Ok(Vec::new());
    }
    let log = open(app_data)?;
    log.read_entries(limit)
}

const MAX_LEGACY_BYTES: u64 = 10 * 1024 * 1024;

enum ExistingLog {
    Empty,
    Legacy(Zeroizing<Vec<u8>>),
    EncryptedOrUnknown,
}

fn log_io(e: std::io::Error) -> AppError {
    AppError::Internal(format!("log I/O: {e}"))
}

fn regular_file(path: &Path) -> Result<Option<FileMetadata>, AppError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(Some(metadata)),
        Ok(_) => Err(AppError::Internal("log path is not a regular file".into())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(log_io(e)),
    }
}

fn legacy_line(line: &str) -> bool {
    let level_and_message = if let Some(rest) = line.strip_prefix('[') {
        // Former tauri-plugin-log desktop format: [date][time][target][LEVEL] message.
        let Some((date, rest)) = rest.split_once("][") else {
            return false;
        };
        let Some((time, rest)) = rest.split_once("][") else {
            return false;
        };
        let Some((target, rest)) = rest.split_once("][") else {
            return false;
        };
        if chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_err()
            || chrono::NaiveTime::parse_from_str(time, "%H:%M:%S").is_err()
            || target.is_empty()
        {
            return false;
        }
        rest
    } else {
        // Older format: RFC3339 [LEVEL] message.
        let Some((timestamp, rest)) = line.split_once(" [") else {
            return false;
        };
        if chrono::DateTime::parse_from_rfc3339(timestamp).is_err() {
            return false;
        }
        rest
    };
    level_and_message
        .split_once("] ")
        .is_some_and(|(level, _)| matches!(level, "ERROR" | "WARN" | "INFO" | "DEBUG" | "TRACE"))
}

fn inspect(path: &Path) -> Result<ExistingLog, AppError> {
    let Some(metadata) = regular_file(path)? else {
        return Ok(ExistingLog::Empty);
    };
    if metadata.len() == 0 {
        return Ok(ExistingLog::Empty);
    }
    // shortcut: bound the legacy buffer; oversized/nonmatching input is preserved
    // and must validate as encrypted. Add a streaming legacy archive if needed.
    if metadata.len() <= MAX_LEGACY_BYTES {
        let mut file = BufReader::new(File::open(path).map_err(log_io)?);
        if matches!(
            file.fill_buf().map_err(log_io)?.first().copied(),
            Some(b'[' | b'0'..=b'9')
        ) {
            let mut bytes = Zeroizing::new(Vec::new());
            file.take(MAX_LEGACY_BYTES + 1)
                .read_to_end(&mut bytes)
                .map_err(log_io)?;
            if !bytes.is_empty()
                && bytes.len() as u64 <= MAX_LEGACY_BYTES
                && std::str::from_utf8(&bytes).is_ok_and(|text| text.lines().all(legacy_line))
            {
                return Ok(ExistingLog::Legacy(bytes));
            }
        }
    }
    Ok(ExistingLog::EncryptedOrUnknown)
}

fn archive_path(path: &Path) -> PathBuf {
    let mut archive = path.as_os_str().to_os_string();
    archive.push(".legacy.enc");
    archive.into()
}

fn quarantine(path: &Path, bytes: &[u8], key: &[u8; 32]) -> Result<(), AppError> {
    let archive = archive_path(path);
    let parent = path
        .parent()
        .ok_or_else(|| AppError::Internal("log parent missing".into()))?;
    if regular_file(&archive)?.is_none() {
        let sealed = encrypt_blob(key, bytes)
            .map_err(|_| AppError::Crypto("cannot encrypt legacy log".into()))?;
        publish_private_file(&archive, &sealed)?;
    }
    // Recover safely if the last startup published the archive but did not unlink the source.
    let mut sealed = Vec::new();
    File::open(&archive)
        .map_err(log_io)?
        .take(bytes.len() as u64 + 29)
        .read_to_end(&mut sealed)
        .map_err(log_io)?;
    let recovered = Zeroizing::new(
        decrypt_blob(key, &sealed)
            .map_err(|_| AppError::Crypto("legacy log archive conflict".into()))?,
    );
    if recovered.as_slice() != bytes {
        return Err(AppError::Conflict(
            "legacy log archive contains different bytes".into(),
        ));
    }
    if cfg!(unix) {
        File::open(parent)
            .and_then(|dir| dir.sync_all())
            .map_err(log_io)?;
    }
    let mut source = Zeroizing::new(Vec::new());
    File::open(path)
        .map_err(log_io)?
        .take(bytes.len() as u64 + 1)
        .read_to_end(&mut source)
        .map_err(log_io)?;
    if source.as_slice() != bytes {
        return Err(AppError::Conflict(
            "legacy log changed during quarantine".into(),
        ));
    }
    fs::remove_file(path).map_err(log_io)
}

fn publish_private_file(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    let parent = path
        .parent()
        .ok_or_else(|| AppError::Internal("log parent missing".into()))?;
    // Owner-only (0600) on Unix; inherits the app data directory ACL on Windows.
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(log_io)?;
    temp.write_all(bytes).map_err(log_io)?;
    temp.as_file().sync_all().map_err(log_io)?;
    persist_noclobber(temp, path)?;
    #[cfg(unix)]
    File::open(parent)
        .and_then(|dir| dir.sync_all())
        .map_err(log_io)?;
    Ok(())
}

#[cfg(not(windows))]
fn persist_noclobber(temp: tempfile::NamedTempFile, path: &Path) -> Result<(), AppError> {
    temp.persist_noclobber(path).map_err(|e| log_io(e.error))?;
    Ok(())
}

#[cfg(windows)]
fn persist_noclobber(temp: tempfile::NamedTempFile, path: &Path) -> Result<(), AppError> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};

    let temp = temp.into_temp_path();
    let from: Vec<u16> = temp.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // No replace flag: publishing must never overwrite an existing file.
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|e| AppError::Internal(format!("encrypted log file publish: {e}")))
}

fn open_writer(
    app_data: &Path,
    key: impl FnOnce(bool) -> Result<[u8; 32], AppError>,
) -> Result<SecureLog, AppError> {
    let active = log_path(app_data);
    let old = app_data.join(crate::obs!("session.log"));
    let mut files = Vec::new();
    let mut has_encrypted = false;
    let mut archive = None;
    for base in [&active, &old] {
        for index in 0..=MAX_ROTATIONS {
            let path = if index == 0 {
                base.to_path_buf()
            } else {
                rotation_path(base, index)
            };
            let format = inspect(&path)?;
            has_encrypted |= matches!(format, ExistingLog::EncryptedOrUnknown);
            let archive_candidate = archive_path(&path);
            if regular_file(&archive_candidate)?.is_some() {
                archive = Some(archive_candidate);
            }
            files.push((path, format));
        }
    }

    let key = Zeroizing::new(key(has_encrypted || archive.is_some())?);
    if let Some(archive) = archive.filter(|_| !has_encrypted) {
        // An archive may be the only evidence of the original key after quarantine.
        let mut sealed = Vec::new();
        File::open(archive)
            .map_err(log_io)?
            .take(MAX_LEGACY_BYTES + 29)
            .read_to_end(&mut sealed)
            .map_err(log_io)?;
        let _plain =
            Zeroizing::new(decrypt_blob(&key, &sealed).map_err(|_| {
                AppError::Crypto("legacy log archive key cannot be verified".into())
            })?);
    }
    for (path, format) in &files {
        if matches!(format, ExistingLog::EncryptedOrUnknown) {
            let invalid =
                || AppError::Crypto("existing log format or key cannot be verified".into());
            let log = SecureLog::new(path, *key).map_err(|_| invalid())?;
            if !log.verify_chain()? {
                return Err(invalid());
            }
            if path == &active {
                // A torn final line cannot safely be extended in place.
                let mut file = File::open(path).map_err(log_io)?;
                file.seek(SeekFrom::End(-1)).map_err(log_io)?;
                let mut last = [0];
                file.read_exact(&mut last).map_err(log_io)?;
                if last != [b'\n'] {
                    return Err(invalid());
                }
            }
        }
    }
    for (path, format) in files {
        if let ExistingLog::Legacy(bytes) = format {
            quarantine(&path, &bytes, &key)?;
        }
    }
    SecureLog::new(active, *key)
}

/// The app's log sink writes records only to the encrypted log.
struct EncryptedLogger {
    inner: Mutex<Option<SecureLog>>,
}

impl EncryptedLogger {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<SecureLog>> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn rotate_if_needed(&self, limit: u64) -> Result<(), AppError> {
        if let Some(log) = self.lock().as_mut() {
            log.rotate_if_needed(limit)?;
        }
        Ok(())
    }
}

static LOGGER: EncryptedLogger = EncryptedLogger {
    inner: Mutex::new(None),
};

pub(crate) fn rotate_if_needed(limit: u64) -> Result<(), AppError> {
    LOGGER.rotate_if_needed(limit)
}

impl Log for EncryptedLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let message = record.args().to_string();
        let result = self
            .lock()
            .as_mut()
            .map(|log| log.append(record.level().as_str(), &message));
        if matches!(result, Some(Err(_))) {
            eprintln!("PKB_ENCLOG_APPEND_FAILED");
        }
    }

    fn flush(&self) {
        if let Some(log) = self.lock().as_mut() {
            if log.flush().is_err() {
                eprintln!("PKB_ENCLOG_FLUSH_FAILED");
            }
        }
    }
}

/// Install the encrypted logger as the global `log` target.
///
/// The sink owns the active chain; readback opens the persisted file separately.
pub fn install(app_data: &Path) {
    if log::set_logger(&LOGGER).is_err() {
        return;
    }
    match open_writer(app_data, |require_existing| {
        load_key(app_data, require_existing)
    }) {
        Ok(log) => {
            *LOGGER.lock() = Some(log);
            log::set_max_level(level_filter());
        }
        Err(_) => {
            // The app still has to start if the log cannot be opened.
            eprintln!("PKB_ENCLOG_UNAVAILABLE");
        }
    }
}

/// The level filter the app runs with: trace in debug builds, warn in
/// release. Mirrors the old `tauri-plugin-log` configuration.
pub fn level_filter() -> LevelFilter {
    if cfg!(debug_assertions) {
        LevelFilter::Trace
    } else {
        LevelFilter::Warn
    }
}

/// Modules that stay at WARN even in a debug build, so a chatty dependency
/// cannot flood the encrypted log. Mirrors the old plugin configuration.
pub fn level_for(target: &str) -> Option<LevelFilter> {
    const WARN_MODULES: [&str; 5] = [
        "keyring",
        "tao",
        "paintkiduakan_lib::security::mitigation_policy",
        "paintkiduakan_lib::security::priv_strip",
        "paintkiduakan_lib::security::anti_dump",
    ];
    if WARN_MODULES.contains(&target) {
        Some(LevelFilter::Warn)
    } else {
        None
    }
}

/// Whether a record from `target` passes the filter.
pub fn passes(target: &str, level: Level) -> bool {
    level <= level_for(target).unwrap_or_else(level_filter)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [0x42; 32];
    const CANARY: &str = "synthetic encrypted session canary";
    const LEGACY: &[u8] = b"[2025-01-15][10:30:45][pkb][WARN] synthetic legacy canary\r\n";

    #[test]
    fn restart_rotation_and_shutdown_preserve_ciphertext() {
        let dir = tempfile::tempdir().unwrap();
        let path = log_path(dir.path());
        let mut log = open_writer(dir.path(), |require_key| {
            assert!(!require_key);
            Ok(KEY)
        })
        .unwrap();
        for _ in 0..MAX_ROTATIONS {
            log.append("INFO", CANARY).unwrap();
            log.rotate().unwrap();
        }
        log.append("INFO", CANARY).unwrap();
        log.flush().unwrap();
        drop(log);

        let family: Vec<_> = std::iter::once(path.clone())
            .chain((1..=MAX_ROTATIONS).map(|i| rotation_path(&path, i)))
            .map(|path| {
                let bytes = fs::read(&path).unwrap();
                assert!(!bytes.windows(CANARY.len()).any(|w| w == CANARY.as_bytes()));
                (path, bytes)
            })
            .collect();
        let active = open_writer(dir.path(), |require_key| {
            assert!(require_key);
            Ok(KEY)
        })
        .unwrap();
        for (path, bytes) in &family {
            assert!(fs::read(path).unwrap() == *bytes);
        }
        let logger = EncryptedLogger {
            inner: Mutex::new(Some(active)),
        };
        logger
            .lock()
            .as_mut()
            .unwrap()
            .append("INFO", "pre-rotate tail")
            .unwrap();
        logger.rotate_if_needed(1).unwrap();

        let rolled = SecureLog::new(rotation_path(&path, 1), KEY).unwrap();
        assert!(rolled.verify_chain().unwrap());
        let entries = rolled.read_entries(None).unwrap();
        assert!(entries[0].ends_with(CANARY));
        assert!(entries[1].ends_with("pre-rotate tail"));
        for i in 2..=MAX_ROTATIONS {
            assert!(fs::read(rotation_path(&path, i)).unwrap() == family[i - 1].1);
        }

        logger
            .lock()
            .as_mut()
            .unwrap()
            .append("INFO", "shutdown tail")
            .unwrap();
        assert!(!path.exists());
        logger.flush();
        let reopened = open_writer(dir.path(), |_| Ok(KEY)).unwrap();
        assert!(reopened.verify_chain().unwrap());
        assert!(reopened.read_entries(None).unwrap()[0].ends_with("shutdown tail"));
    }

    #[test]
    fn legacy_quarantine_is_exact_encrypted_and_no_clobber() {
        let dir = tempfile::tempdir().unwrap();
        let path = log_path(dir.path());
        let old_rotation = dir.path().join("session.log.1");
        let old_bytes = b"2025-01-15T10:30:45Z [INFO] synthetic old-format rotation\n";
        fs::write(&path, LEGACY).unwrap();
        fs::write(&old_rotation, old_bytes).unwrap();
        open_writer(dir.path(), |require_key| {
            assert!(!require_key);
            Ok(KEY)
        })
        .unwrap();
        for (source, bytes) in [(&path, LEGACY), (&old_rotation, old_bytes.as_slice())] {
            assert!(!source.exists());
            let archive = archive_path(source);
            let cipher = fs::read(&archive).unwrap();
            assert!(!cipher.windows(bytes.len()).any(|w| w == bytes));
            assert!(decrypt_blob(&KEY, &cipher).unwrap() == bytes);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                assert_eq!(
                    fs::metadata(archive).unwrap().permissions().mode() & 0o777,
                    0o600
                );
            }
        }

        let archive = archive_path(&path);
        let cipher = fs::read(&archive).unwrap();
        assert!(open_writer(dir.path(), |_| Ok([0x43; 32])).is_err());
        assert!(fs::read(&archive).unwrap() == cipher);
        fs::write(&path, LEGACY).unwrap(); // interrupted after publishing the archive
        open_writer(dir.path(), |require_key| {
            assert!(require_key);
            Ok(KEY)
        })
        .unwrap();
        assert!(!path.exists());
        fs::write(&path, old_bytes).unwrap();
        assert!(open_writer(dir.path(), |_| Ok(KEY)).is_err());
        assert!(fs::read(&path).unwrap() == old_bytes.as_slice());
        assert!(fs::read(&archive).unwrap() == cipher);
    }

    #[test]
    fn unknown_mixed_or_wrong_key_preserves_existing_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = log_path(dir.path());
        let mut log = open_writer(dir.path(), |_| Ok(KEY)).unwrap();
        log.append("INFO", CANARY).unwrap();
        log.flush().unwrap();
        let encrypted = fs::read(&path).unwrap();
        assert!(open_writer(dir.path(), |require_key| {
            assert!(require_key);
            Err(AppError::Crypto("synthetic missing key".into()))
        })
        .is_err());
        assert!(open_writer(dir.path(), |_| Ok([0x43; 32])).is_err());
        assert!(fs::read(&path).unwrap() == encrypted);

        for bytes in [
            b"unknown log bytes\n".to_vec(),
            [LEGACY, &encrypted].concat(),
        ] {
            fs::write(&path, &bytes).unwrap();
            assert!(open_writer(dir.path(), |_| Ok(KEY)).is_err());
            assert!(fs::read(&path).unwrap() == bytes);
            assert!(!archive_path(&path).exists());
        }
    }
}
