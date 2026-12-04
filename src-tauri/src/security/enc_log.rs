//! Encrypted application log.
//!
//! The app log used to be a plaintext file written by `tauri-plugin-log`.
//! Anyone with file access could read it and it survived the session, so
//! shop names, amounts and PIN events sat on disk in the clear. This module
//! writes the same records into the encrypted, hash-chained log
//! ([`super::secure_log`]) and keeps the key wrapped with DPAPI, so the file
//! on disk is ciphertext and only the account that wrote it can read it
//! back. The Logs screen decrypts on demand and is owner-only.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use log::{Level, LevelFilter, Log, Metadata, Record};

use crate::error::AppError;

use super::secure_log::SecureLog;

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
    let path = key_path(app_data);
    if path.exists() {
        let wrapped = std::fs::read(&path)
            .map_err(|e| AppError::Internal(format!("log key read: {e}")))?;
        let plain = super::dpapi_keystore::decrypt_keystore(&wrapped, LOG_KEY_ID)?;
        if plain.len() != 32 {
            return Err(AppError::Crypto("log key has the wrong length".into()));
        }
        let mut key = [0u8; 32];
        key.copy_from_slice(&plain);
        return Ok(key);
    }

    let mut key = [0u8; 32];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut key);
    let wrapped = super::dpapi_keystore::encrypt_keystore(&key, LOG_KEY_ID)?;
    std::fs::create_dir_all(app_data)
        .map_err(|e| AppError::Internal(format!("log key dir: {e}")))?;
    std::fs::write(&path, &wrapped)
        .map_err(|e| AppError::Internal(format!("log key write: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(key)
}

/// Open the encrypted log for writing.
pub fn open(app_data: &Path) -> Result<SecureLog, AppError> {
    let key = load_or_create_key(app_data)?;
    SecureLog::new(log_path(app_data), key)
}

/// Decrypt the log and return its entries as display lines.
pub fn read_entries(app_data: &Path, limit: Option<usize>) -> Result<Vec<String>, AppError> {
    let log = open(app_data)?;
    log.read_entries(limit)
}

/// The app's log sink: every record goes into the encrypted log, and to
/// stdout so a console run still shows what is happening.
struct EncryptedLogger {
    inner: Mutex<Option<SecureLog>>,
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
        // stdout keeps a console run useful; the file copy is encrypted.
        println!("[{}] [{}] {message}", now_millis(), record.level());
        let mut guard = match self.inner.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        if let Some(log) = guard.as_mut() {
            if let Err(e) = log.append(record.level().as_str(), &message) {
                // A failing append must not take the app down; the error is
                // already visible on stdout.
                eprintln!("encrypted log append failed: {e}");
            }
        }
    }

    fn flush(&self) {
        let mut guard = match self.inner.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        if let Some(log) = guard.as_mut() {
            let _ = log.flush();
        }
    }
}

/// Install the encrypted logger as the global `log` target.
///
/// The log is read back through [`read_entries`], which opens the file
/// fresh, so nothing has to be kept alive here.
pub fn install(app_data: &Path) {
    let logger = match open(app_data) {
        Ok(log) => EncryptedLogger {
            inner: Mutex::new(Some(log)),
        },
        Err(e) => {
            // The app still has to start if the log cannot be opened.
            eprintln!("encrypted log unavailable: {e}");
            EncryptedLogger {
                inner: Mutex::new(None),
            }
        }
    };
    let boxed: Box<dyn Log> = Box::new(logger);
    if log::set_boxed_logger(boxed).is_ok() {
        log::set_max_level(level_filter());
    }
}

/// Milliseconds since the epoch, for the log line timestamp.
fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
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
