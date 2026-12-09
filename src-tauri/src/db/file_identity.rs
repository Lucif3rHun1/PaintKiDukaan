use super::Db;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FileIdentity {
    volume: u64,
    file: u128,
}

impl Db {
    pub(crate) fn file_identity(&self) -> Option<FileIdentity> {
        self.with_raw(identity)
    }
}

#[cfg(unix)]
fn identity(conn: &rusqlite::Connection) -> Option<FileIdentity> {
    use rusqlite::ffi;
    use std::os::unix::fs::MetadataExt;

    let path = conn.path().filter(|path| !path.is_empty())?;
    let stat = || {
        let meta = std::fs::metadata(path).ok()?;
        (meta.is_file() && meta.ino() != 0).then_some(FileIdentity {
            volume: meta.dev(),
            file: u128::from(meta.ino()),
        })
    };
    let before = stat()?;
    let mut moved: std::ffi::c_int = 1;
    // The Unix VFS checks its open SQLite file against the filename. Do not
    // accept a path stat alone: the name may now point at a replacement DB.
    let rc = unsafe {
        ffi::sqlite3_file_control(
            conn.handle(),
            c"main".as_ptr(),
            ffi::SQLITE_FCNTL_HAS_MOVED,
            (&mut moved as *mut std::ffi::c_int).cast(),
        )
    };
    (rc == ffi::SQLITE_OK && moved == 0 && stat() == Some(before)).then_some(before)
}

#[cfg(windows)]
fn identity(conn: &rusqlite::Connection) -> Option<FileIdentity> {
    use rusqlite::ffi;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        FileIdInfo, GetFileInformationByHandleEx, FILE_ID_INFO,
    };

    let mut handle = HANDLE::default();
    // SQLite owns the live handle. The connection remains locked for both calls.
    let rc = unsafe {
        ffi::sqlite3_file_control(
            conn.handle(),
            c"main".as_ptr(),
            ffi::SQLITE_FCNTL_WIN32_GET_HANDLE,
            (&mut handle as *mut HANDLE).cast(),
        )
    };
    if rc != ffi::SQLITE_OK || handle.is_invalid() {
        return None;
    }
    let mut info = FILE_ID_INFO::default();
    unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileIdInfo,
            (&mut info as *mut FILE_ID_INFO).cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        )
        .ok()?;
    }
    let file = u128::from_le_bytes(info.FileId.Identifier);
    (file != 0).then_some(FileIdentity {
        volume: info.VolumeSerialNumber,
        file,
    })
}

#[cfg(not(any(unix, windows)))]
fn identity(_: &rusqlite::Connection) -> Option<FileIdentity> {
    None
}

#[cfg(all(test, any(unix, windows)))]
mod tests {
    use super::*;

    #[test]
    fn continuity_tracks_opened_file_not_path_or_key() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("shop.db");
        let dek = [7; 32];
        let db = Db::create_new(&path, &dek).unwrap();
        let identity = db.file_identity().expect("created database file ID");
        drop(db);
        let db = Db::open_existing(&path, &dek).unwrap();
        assert_eq!(db.file_identity(), Some(identity));
        #[cfg(unix)]
        {
            std::fs::rename(&path, root.path().join("previous.db")).unwrap();
            assert!(db.file_identity().is_none());
        }
        drop(db);
        #[cfg(windows)]
        std::fs::rename(&path, root.path().join("previous.db")).unwrap();
        let db = Db::create_new(&path, &dek).unwrap();
        assert_ne!(
            db.file_identity().expect("replacement database file ID"),
            identity
        );
        assert!(Db::open_in_memory().unwrap().file_identity().is_none());
    }
}
