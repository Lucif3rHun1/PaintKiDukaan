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

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn hex_key(key: &[u8; 32]) -> String {
        key.iter().map(|b| format!("{:02x}", b)).collect()
    }

    fn open_keyed(path: &std::path::Path, key: &[u8; 32]) -> rusqlite::Result<Connection> {
        let conn = Connection::open(path)?;
        conn.execute_batch(&format!("PRAGMA key = \"x'{}'\";", hex_key(key)))?;
        conn.execute_batch("PRAGMA cipher_compatibility = 4; PRAGMA cipher_page_size = 4096;")?;
        Ok(conn)
    }

    /// A snapshot taken while the writer still holds the WAL open must carry
    /// every committed row, not just the ones already checkpointed into the
    /// main database file.
    #[test]
    fn snapshot_of_a_wal_writer_carries_the_committed_rows() {
        let dir = tempfile::tempdir().expect("tempdir");
        let src = dir.path().join("wal.db");
        let dest = dir.path().join("wal-snapshot.db");
        let key = [0x42u8; 32];

        let writer = open_keyed(&src, &key).expect("src keyed");
        writer
            .execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL;")
            .expect("wal mode");
        writer
            .execute_batch("CREATE TABLE loc (id INTEGER PRIMARY KEY, name TEXT, zone TEXT);")
            .expect("table");
        writer
            .execute_batch("INSERT INTO loc (name, zone) VALUES ('Shop', NULL);")
            .expect("first row");
        // Committed, but still only in the WAL: no checkpoint, writer open.
        writer
            .execute_batch("INSERT INTO loc (name, zone) VALUES ('Godown', 'North');")
            .expect("second row");

        snapshot_via_backup_api_with_keys(&src, Some(&key), &dest, Some(&key))
            .expect("snapshot completes");

        let snap = open_keyed(&dest, &key).expect("snapshot keyed");
        let rows: Vec<(String, Option<String>)> = snap
            .prepare("SELECT name, zone FROM loc ORDER BY id")
            .expect("prepare")
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .expect("query")
            .collect::<Result<Vec<_>, _>>()
            .expect("rows");
        assert_eq!(
            rows,
            vec![
                ("Shop".to_string(), None),
                ("Godown".to_string(), Some("North".to_string()))
            ],
            "the snapshot must carry every committed row, not just the checkpointed ones"
        );
    }
}
