//! SQLite snapshot via the `rusqlite::Connection::backup` API.
//!
//! The live database is SQLCipher-encrypted. The snapshot destination must be
//! keyed with the same cipher settings, or the backup API refuses the copy
//! ("backup is not supported with encrypted databases").

use std::path::Path;

use rusqlite::backup::Backup;

use crate::backup::{BackupError, BackupResult};

fn apply_key(conn: &rusqlite::Connection, dek: &[u8; 32]) -> BackupResult<()> {
    // Plain `String`, scrubbed by hand (see `Db::apply_key_and_cipher` for
    // why the `x'...'` blob literal must be closed). `hex::encode` is the
    // only key-hex path.
    use zeroize::Zeroize as _;
    let mut hex_key = hex::encode(dek);
    let mut pragma = format!("PRAGMA key = \"x'{hex_key}'\";");
    conn.execute_batch(&pragma)?;
    hex_key.zeroize();
    conn.execute_batch(
        "PRAGMA cipher_compatibility = 4;\
         PRAGMA cipher_page_size = 4096;",
    )?;
    pragma.zeroize();
    Ok(())
}

/// Snapshot `src` to `dest` with independent keys on each side.
///
/// `src_dek` opens the source (keyed live DB); `dst_dek` keys the destination
/// before the backup API copies pages into it. Same-DEK (`Some(k)`, `Some(k)`)
/// is the backup path: the snapshot stays encrypted at rest. Split keys
/// (`src_dek != dst_dek`) is the future restore-rekey path: the source
/// artifact's pages are rewrapped to the local DEK on install.
/// `(None, None)` is the plaintext legacy path, kept for explicitly-marked
/// test fixtures only — production never opens the live DB unkeyed.
pub fn snapshot_via_backup_api_with_keys(
    src: &Path,
    src_dek: Option<&[u8; 32]>,
    dest: &Path,
    dst_dek: Option<&[u8; 32]>,
) -> BackupResult<()> {
    if !src.exists() {
        return Err(BackupError::Other(format!(
            "source DB not found: {}",
            src.display()
        )));
    }

    let src_conn = rusqlite::Connection::open(src)?;
    if let Some(dek) = src_dek {
        apply_key(&src_conn, dek)?;
    }

    let mut dst_conn = rusqlite::Connection::open(dest)?;
    if let Some(dek) = dst_dek {
        apply_key(&dst_conn, dek)?;
    }
    {
        let backup = Backup::new(&src_conn, &mut dst_conn)?;
        backup.run_to_completion(50, std::time::Duration::from_millis(50), None)?;
    }
    Ok(())
}

/// Snapshot the SQLite database at `src` to `dest` using the rusqlite backup
/// API. A provided `dek` opens the source keyed AND keys the destination with
/// the same DEK, so a keyed live database snapshots to an encrypted file.
pub fn snapshot_via_backup_api(
    src: &Path,
    dek: Option<&[u8; 32]>,
    dest: &Path,
) -> BackupResult<()> {
    snapshot_via_backup_api_with_keys(src, dek, dest, dek)
}
