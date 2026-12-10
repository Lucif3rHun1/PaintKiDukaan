//! Bounded, handle-relative deletion of the two Windows app-data roots.

use std::{
    ffi::{OsStr, OsString},
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    mem::{offset_of, size_of},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
    },
    path::{Component, Path, PathBuf, Prefix},
    time::{Duration, Instant},
};

use windows::{
    core::{HRESULT, PWSTR},
    Wdk::{
        Foundation::OBJECT_ATTRIBUTES,
        Storage::FileSystem::{
            NtCreateFile, FILE_CREATE, FILE_DIRECTORY_FILE, FILE_NON_DIRECTORY_FILE, FILE_OPEN,
            FILE_OPEN_IF, FILE_OPEN_REPARSE_POINT, FILE_SYNCHRONOUS_IO_NONALERT,
            NTCREATEFILE_CREATE_DISPOSITION, NTCREATEFILE_CREATE_OPTIONS,
        },
    },
    Win32::{
        Foundation::{
            RtlNtStatusToDosError, BOOLEAN, ERROR_NO_MORE_FILES, HANDLE, STATUS_SUCCESS,
            UNICODE_STRING,
        },
        Storage::FileSystem::{
            FileAttributeTagInfo, FileDispositionInfo, FileIdBothDirectoryInfo,
            FileIdBothDirectoryRestartInfo, FileIdInfo, GetFileInformationByHandleEx,
            GetFinalPathNameByHandleW, SetFileInformationByHandle, DELETE, FILE_ACCESS_RIGHTS,
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_ATTRIBUTE_TAG_INFO, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_WRITE, FILE_ID_BOTH_DIR_INFO, FILE_ID_INFO,
            FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_READ_DATA, FILE_SHARE_READ,
            FILE_TRAVERSE, SYNCHRONIZE, VOLUME_NAME_GUID,
        },
        System::{
            Kernel::{OBJ_CASE_INSENSITIVE, OBJ_DONT_REPARSE},
            SystemServices::{IO_REPARSE_TAG_MOUNT_POINT, IO_REPARSE_TAG_SYMLINK},
            IO::IO_STATUS_BLOCK,
        },
    },
};

use crate::commands::updater::{WIPE_MARKER_CONTENT as CONSENT, WIPE_MARKER_FILENAME as MARKER};

const APP_ID: &str = "in.paintkiduakan.master";
const HEADLESS_FLAG: &str = "--pkb-uninstall-data";
const CHECKED_FLAG: &str = "--checked";
const MAX_DEPTH: usize = 64;
const MAX_NODES: usize = 16_384;
const MAX_METADATA_BYTES: usize = 8 * 1024 * 1024;
const MAX_TIME: Duration = Duration::from_secs(30);
const DIR_ACCESS: FILE_ACCESS_RIGHTS =
    FILE_ACCESS_RIGHTS(FILE_LIST_DIRECTORY.0 | FILE_READ_ATTRIBUTES.0 | FILE_TRAVERSE.0);

type FileId = (u64, [u8; 16]);

fn refuse() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "unsafe uninstall data path",
    )
}

fn limit() -> io::Error {
    io::Error::other("uninstall data safety limit exceeded")
}

struct Budget {
    start: Instant,
    nodes: usize,
    metadata_bytes: usize,
}

impl Budget {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            nodes: 0,
            metadata_bytes: 0,
        }
    }

    fn check_time(&self) -> io::Result<()> {
        // The deadline is observed between OS calls; it does not cancel synchronous I/O.
        if self.start.elapsed() >= MAX_TIME {
            return Err(limit());
        }
        Ok(())
    }

    fn account(&mut self, name_bytes: usize) -> io::Result<()> {
        self.nodes = self.nodes.checked_add(1).ok_or_else(limit)?;
        self.metadata_bytes = self
            .metadata_bytes
            .checked_add(name_bytes)
            .and_then(|n| n.checked_add(128))
            .ok_or_else(limit)?;
        if self.nodes > MAX_NODES || self.metadata_bytes > MAX_METADATA_BYTES {
            return Err(limit());
        }
        self.check_time()
    }
}

fn name_bytes(wide: &[u16]) -> io::Result<u16> {
    if wide.is_empty()
        || matches!(wide, [46] | [46, 46])
        || wide.iter().any(|&c| matches!(c, 0 | 47 | 58 | 92))
    {
        return Err(refuse());
    }
    wide.len()
        .checked_mul(size_of::<u16>())
        .and_then(|n| u16::try_from(n).ok())
        .ok_or_else(refuse)
}

fn relative(
    parent: &File,
    name: &[u16],
    access: FILE_ACCESS_RIGHTS,
    disposition: NTCREATEFILE_CREATE_DISPOSITION,
    options: NTCREATEFILE_CREATE_OPTIONS,
) -> io::Result<File> {
    let len = name_bytes(name)?;
    let unicode = UNICODE_STRING {
        Length: len,
        MaximumLength: len,
        Buffer: PWSTR(name.as_ptr().cast_mut()),
    };
    let attrs = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: HANDLE(parent.as_raw_handle()),
        ObjectName: &unicode,
        Attributes: (OBJ_CASE_INSENSITIVE | OBJ_DONT_REPARSE) as u32,
        ..Default::default()
    };
    let mut handle = HANDLE::default();
    let mut status_block = IO_STATUS_BLOCK::default();
    // SAFETY: the parent and counted UTF-16 name outlive the synchronous call.
    // RootDirectory binds lookup to that object. A reparse is never followed,
    // including if a previously inspected ancestor or directory changes attributes.
    let status = unsafe {
        NtCreateFile(
            &mut handle,
            access | SYNCHRONIZE,
            &attrs,
            &mut status_block,
            None,
            FILE_ATTRIBUTE_NORMAL,
            FILE_SHARE_READ,
            disposition,
            options | FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT,
            None,
            0,
        )
    };
    let file = if handle.is_invalid() {
        None
    } else {
        // SAFETY: NtCreateFile returned a new, owned handle; File closes it on every path.
        Some(unsafe { File::from_raw_handle(handle.0) })
    };
    if status != STATUS_SUCCESS {
        // SAFETY: every NTSTATUS is valid input for this conversion.
        let error = unsafe { RtlNtStatusToDosError(status) };
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    file.ok_or_else(refuse)
}

fn tag(file: &File) -> io::Result<FILE_ATTRIBUTE_TAG_INFO> {
    let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
    // SAFETY: the handle is live and the output buffer matches the information class.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileAttributeTagInfo,
            (&mut info as *mut FILE_ATTRIBUTE_TAG_INFO).cast(),
            size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    }
    .map_err(io::Error::other)?;
    Ok(info)
}

struct Directory {
    handle: File,
    id: FileId,
}

impl Directory {
    fn checked(handle: File) -> io::Result<Self> {
        let attrs = tag(&handle)?.FileAttributes;
        if attrs & FILE_ATTRIBUTE_DIRECTORY.0 == 0 || attrs & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(refuse());
        }
        let mut info = FILE_ID_INFO::default();
        // SAFETY: the handle is live and the output buffer matches the information class.
        unsafe {
            GetFileInformationByHandleEx(
                HANDLE(handle.as_raw_handle()),
                FileIdInfo,
                (&mut info as *mut FILE_ID_INFO).cast(),
                size_of::<FILE_ID_INFO>() as u32,
            )
        }
        .map_err(io::Error::other)?;
        Ok(Self {
            handle,
            id: (info.VolumeSerialNumber, info.FileId.Identifier),
        })
    }
}

fn bare_volume_path(path: &Path) -> bool {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return false;
    };
    let Prefix::Verbatim(volume) = prefix.kind() else {
        return false;
    };
    let guid = volume
        .to_str()
        .and_then(|s| s.strip_prefix("Volume{"))
        .and_then(|s| s.strip_suffix('}'));
    guid.is_some_and(|s| s.len() == 36 && uuid::Uuid::parse_str(s).is_ok())
        && parts.next() == Some(Component::RootDir)
        && parts.next().is_none()
}

fn open_volume(drive: OsString) -> io::Result<Directory> {
    let mut anchor = PathBuf::from(drive);
    anchor.push(r"\");
    // This is the only absolute open. Verify the opened object is a bare
    // volume, not a mapped drive or SUBST referring to a subdirectory.
    let file = OpenOptions::new()
        .access_mode(DIR_ACCESS.0)
        .share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(anchor)?;
    let volume = Directory::checked(file)?;
    let mut name = [0u16; 64];
    // FILE_NAME_NORMALIZED is zero, so VOLUME_NAME_GUID keeps normalized names.
    // SAFETY: the volume handle and writable buffer are live for the call.
    let len = unsafe {
        GetFinalPathNameByHandleW(
            HANDLE(volume.handle.as_raw_handle()),
            &mut name,
            VOLUME_NAME_GUID,
        )
    } as usize;
    if len == 0
        || len >= name.len()
        || !bare_volume_path(Path::new(&OsString::from_wide(&name[..len])))
    {
        return Err(refuse());
    }
    Ok(volume)
}

struct AppRoot {
    app_dir: Option<Directory>,
    ancestors: Vec<Directory>,
}

impl AppRoot {
    fn open(base: &Path, create: bool, budget: &mut Budget) -> io::Result<Self> {
        let mut parts = base.components();
        let Some(Component::Prefix(drive)) = parts.next() else {
            return Err(refuse());
        };
        if !matches!(drive.kind(), Prefix::Disk(_)) || parts.next() != Some(Component::RootDir) {
            return Err(refuse());
        }
        budget.account(0)?;
        let mut ancestors = vec![open_volume(drive.as_os_str().to_owned())?];
        for (index, part) in parts.enumerate() {
            if index >= MAX_DEPTH {
                return Err(limit());
            }
            let Component::Normal(name) = part else {
                return Err(refuse());
            };
            let wide: Vec<_> = name.encode_wide().collect();
            budget.account(name_bytes(&wide)? as usize)?;
            let parent = ancestors.last().ok_or_else(refuse)?;
            let child = relative(
                &parent.handle,
                &wide,
                DIR_ACCESS,
                FILE_OPEN,
                FILE_DIRECTORY_FILE,
            )?;
            ancestors.push(Directory::checked(child)?);
        }
        if ancestors.len() == 1 {
            return Err(refuse());
        }
        let parent = ancestors.last().ok_or_else(refuse)?;
        let name: Vec<_> = APP_ID.encode_utf16().collect();
        budget.account(name_bytes(&name)? as usize)?;
        let (access, disposition) = if create {
            (DIR_ACCESS, FILE_OPEN_IF)
        } else {
            (DIR_ACCESS | DELETE, FILE_OPEN)
        };
        let app_dir = match relative(
            &parent.handle,
            &name,
            access,
            disposition,
            FILE_DIRECTORY_FILE,
        ) {
            Ok(file) => Some(Directory::checked(file)?),
            Err(err) if !create && err.kind() == io::ErrorKind::NotFound => None,
            Err(err) => return Err(err),
        };
        Ok(Self { app_dir, ancestors })
    }

    fn has_consent(&self) -> io::Result<bool> {
        let Some(root) = &self.app_dir else {
            return Ok(false);
        };
        let name: Vec<_> = MARKER.encode_utf16().collect();
        let marker = match relative(
            &root.handle,
            &name,
            FILE_READ_DATA | FILE_READ_ATTRIBUTES,
            FILE_OPEN,
            FILE_NON_DIRECTORY_FILE,
        ) {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(err) => return Err(err),
        };
        if tag(&marker)?.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(refuse());
        }
        let mut prefix = [0u8; CONSENT.len()];
        marker.take(CONSENT.len() as u64).read_exact(&mut prefix)?;
        if prefix.as_slice() != CONSENT {
            return Err(refuse());
        }
        Ok(true)
    }
}

fn overlap(a: &AppRoot, b: &AppRoot) -> bool {
    a.ancestors.last().map(|dir| dir.id) == b.ancestors.last().map(|dir| dir.id)
        || a.app_dir.as_ref().is_some_and(|root| {
            b.app_dir
                .iter()
                .chain(&b.ancestors)
                .any(|dir| dir.id == root.id)
        })
        || b.app_dir
            .as_ref()
            .is_some_and(|root| a.ancestors.iter().any(|dir| dir.id == root.id))
}

fn children(dir: &File, budget: &mut Budget) -> io::Result<Vec<Vec<u16>>> {
    #[repr(align(8))]
    struct Buffer([u8; 16_384]);
    let mut buffer = Buffer([0; 16_384]);
    let mut class = FileIdBothDirectoryRestartInfo;
    let mut children = Vec::new();
    loop {
        budget.check_time()?;
        let bytes = &mut buffer.0;
        bytes.fill(0);
        // SAFETY: the directory handle and aligned writable buffer are live for the call.
        let result = unsafe {
            GetFileInformationByHandleEx(
                HANDLE(dir.as_raw_handle()),
                class,
                bytes.as_mut_ptr().cast(),
                bytes.len() as u32,
            )
        };
        match result {
            Ok(()) => {}
            Err(err) if err.code() == HRESULT::from_win32(ERROR_NO_MORE_FILES.0) => {
                return Ok(children);
            }
            Err(err) => return Err(io::Error::other(err)),
        }
        class = FileIdBothDirectoryInfo;
        let mut record: &[u8] = bytes;
        loop {
            let field = |pos: usize| -> io::Result<u32> {
                let bytes = record.get(pos..pos + 4).ok_or_else(refuse)?;
                Ok(u32::from_le_bytes(bytes.try_into().map_err(|_| refuse())?))
            };
            let next = field(offset_of!(FILE_ID_BOTH_DIR_INFO, NextEntryOffset))? as usize;
            let length = field(offset_of!(FILE_ID_BOTH_DIR_INFO, FileNameLength))? as usize;
            let start = offset_of!(FILE_ID_BOTH_DIR_INFO, FileName);
            let end = start.checked_add(length).ok_or_else(refuse)?;
            let record_len = if next == 0 { record.len() } else { next };
            if length == 0 || length % 2 != 0 || end > record_len || record_len > record.len() {
                return Err(refuse());
            }
            budget.account(length)?;
            let name: Vec<_> = record[start..end]
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect();
            if !matches!(name.as_slice(), [46] | [46, 46]) {
                name_bytes(&name)?;
                children.push(name);
            }
            if next == 0 {
                break;
            }
            record = &record[next..];
        }
    }
}

fn plan_children(
    dir: &File,
    depth: usize,
    budget: &mut Budget,
    postorder: &mut Vec<File>,
) -> io::Result<()> {
    if depth >= MAX_DEPTH {
        return Err(limit());
    }
    for name in children(dir, budget)? {
        budget.check_time()?;
        let child = relative(
            dir,
            &name,
            DIR_ACCESS | DELETE,
            FILE_OPEN,
            Default::default(),
        )?;
        let info = tag(&child)?;
        if info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            if !matches!(
                info.ReparseTag,
                IO_REPARSE_TAG_MOUNT_POINT | IO_REPARSE_TAG_SYMLINK
            ) {
                return Err(refuse());
            }
        } else if info.FileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0 {
            plan_children(&child, depth + 1, budget, postorder)?;
        }
        postorder.push(child);
    }
    Ok(())
}

fn mark_for_deletion(file: &File) -> io::Result<()> {
    let info = FILE_DISPOSITION_INFO {
        DeleteFile: BOOLEAN(1),
    };
    // SAFETY: this live handle has DELETE access; the input matches FileDispositionInfo.
    unsafe {
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileDispositionInfo,
            (&info as *const FILE_DISPOSITION_INFO).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    }
    .map_err(io::Error::other)
}

fn erase(roaming: &Path, local: &Path, checked: bool, budget: &mut Budget) -> io::Result<()> {
    let roaming = AppRoot::open(roaming, false, budget)?;
    let local = AppRoot::open(local, false, budget)?;
    if overlap(&roaming, &local) {
        return Err(refuse());
    }
    if !checked && !roaming.has_consent()? && !local.has_consent()? {
        return Ok(());
    }
    let roots = [roaming.app_dir.as_ref(), local.app_dir.as_ref()];
    let mut postorder = Vec::new();
    for root in roots.into_iter().flatten() {
        plan_children(&root.handle, 0, budget, &mut postorder)?;
    }
    // No delete happens before both plans pass. Dropping a marked child
    // removes that object so its held parent can be marked once empty.
    for child in postorder {
        budget.check_time()?;
        mark_for_deletion(&child)?;
    }
    for root in roots.into_iter().flatten() {
        budget.check_time()?;
        // A concurrent new child prevents removal. No path-based retry.
        mark_for_deletion(&root.handle)?;
    }
    Ok(())
}

pub(crate) fn write_marker(tauri_root: &Path) -> io::Result<()> {
    let roaming = dirs::data_dir().ok_or_else(refuse)?;
    if tauri_root != roaming.join(APP_ID) {
        return Err(refuse());
    }
    create_marker(&roaming)
}

fn create_marker(roaming: &Path) -> io::Result<()> {
    let root = AppRoot::open(roaming, true, &mut Budget::new())?;
    let dir = root.app_dir.as_ref().ok_or_else(refuse)?;
    let name: Vec<_> = MARKER.encode_utf16().collect();
    match relative(
        &dir.handle,
        &name,
        FILE_GENERIC_WRITE,
        FILE_CREATE,
        FILE_NON_DIRECTORY_FILE,
    ) {
        Ok(mut marker) => {
            marker.write_all(CONSENT)?;
            marker.sync_all()
        }
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists && root.has_consent()? => Ok(()),
        Err(err) => Err(err),
    }
}

pub(crate) fn run_if_requested() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(OsStr::new(HEADLESS_FLAG)) {
        return;
    }
    let exit_code = match (args.next(), args.next()) {
        (None, None) => run(false),
        // Explicit current-Windows-user consent, not proof of NSIS origin or a fresh app-owner PIN.
        (Some(arg), None) if arg == OsStr::new(CHECKED_FLAG) => run(true),
        _ => 2,
    };
    std::process::exit(exit_code);
}

fn run(checked: bool) -> i32 {
    match (dirs::data_dir(), dirs::data_local_dir()) {
        (Some(roaming), Some(local))
            if erase(&roaming, &local, checked, &mut Budget::new()).is_ok() =>
        {
            0
        }
        _ => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, process::Command};
    use windows::Win32::Foundation::ERROR_REPARSE_POINT_ENCOUNTERED;

    fn wipe(roaming: &Path, local: &Path, checked: bool) -> io::Result<()> {
        erase(roaming, local, checked, &mut Budget::new())
    }

    fn fixture_junction(link: &Path, target: &Path) {
        let result = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "$ErrorActionPreference = 'Stop'; \
                 Set-Location -LiteralPath $env:PKB_TEST_LINK_PARENT; \
                 New-Item -Path '.' -Name $env:PKB_TEST_LINK_NAME \
                   -ItemType Junction -Target $env:PKB_TEST_LINK_TARGET | Out-Null",
            ])
            .env("PKB_TEST_LINK_PARENT", link.parent().unwrap())
            .env("PKB_TEST_LINK_NAME", link.file_name().unwrap())
            .env("PKB_TEST_LINK_TARGET", target)
            .output()
            .expect("BLOCKED: could not start Windows PowerShell for the temp junction fixture");
        assert!(
            result.status.success(),
            "BLOCKED: could not create a junction in the temp fixture: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }

    #[test]
    fn uninstall_data_rejects_untrusted_names_and_non_volume_anchors() {
        let volume = r"\\?\Volume{11111111-1111-1111-1111-111111111111}\";
        assert!(bare_volume_path(Path::new(volume)));
        assert!(!bare_volume_path(Path::new(&format!("{volume}mapped"))));
        assert!(!bare_volume_path(Path::new(r"\\?\C:\")));
        for invalid in ["", ".", "..", "a/b", r"a\b", "a:b", "a\0b"] {
            assert!(name_bytes(&invalid.encode_utf16().collect::<Vec<_>>()).is_err());
        }
    }

    #[test]
    fn uninstall_data_bounds_reject_before_count_or_time_overrun() {
        let mut budget = Budget {
            metadata_bytes: MAX_METADATA_BYTES,
            ..Budget::new()
        };
        assert!(budget.account(1).is_err());
        let expired = Budget {
            start: Instant::now().checked_sub(MAX_TIME).unwrap(),
            ..Budget::new()
        };
        assert!(expired.check_time().is_err());
    }

    #[test]
    fn uninstall_data_keeps_backups_and_accepts_both_markers_and_checkbox() {
        let temp = tempfile::tempdir().unwrap();
        let roaming = temp.path().join("Roaming");
        let local = temp.path().join("Local");
        let backup = local.join("paintkiduakan").join("backups");
        for path in [
            roaming.join(APP_ID).join("nested"),
            local.join(APP_ID),
            backup.clone(),
        ] {
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join("sentinel"), b"fixture").unwrap();
        }
        wipe(&roaming, &local, false).unwrap();
        assert!(roaming.join(APP_ID).is_dir() && local.join(APP_ID).is_dir());
        create_marker(&roaming).unwrap();
        create_marker(&roaming).unwrap();
        assert_eq!(
            fs::read(roaming.join(APP_ID).join(MARKER)).unwrap(),
            CONSENT
        );
        wipe(&roaming, &local, false).unwrap();
        assert!(!roaming.join(APP_ID).exists() && !local.join(APP_ID).exists());
        assert!(backup.join("sentinel").is_file());

        fs::create_dir_all(local.join(APP_ID)).unwrap();
        fs::write(
            local.join(APP_ID).join(MARKER),
            b"pkb-wipe-on-uninstall=1\nreason=legacy\n",
        )
        .unwrap();
        wipe(&roaming, &local, false).unwrap();
        assert!(!local.join(APP_ID).exists());

        fs::create_dir_all(local.join(APP_ID)).unwrap();
        wipe(&roaming, &local, true).unwrap();
        assert!(!local.join(APP_ID).exists());
        assert!(backup.join("sentinel").is_file());
    }

    #[test]
    fn uninstall_data_overlap_bad_marker_and_second_tree_limit_delete_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let roaming = temp.path().join("Roaming");
        let overlapped = roaming.join(APP_ID).join("Local");
        fs::create_dir_all(overlapped.join(APP_ID)).unwrap();
        assert!(wipe(&roaming, &overlapped, true).is_err());
        assert!(overlapped.join(APP_ID).is_dir());

        let local = temp.path().join("Local");
        fs::create_dir_all(local.join(APP_ID)).unwrap();
        let marker = roaming.join(APP_ID).join(MARKER);
        fs::write(&marker, b"wrong consent\n").unwrap();
        assert!(wipe(&roaming, &local, false).is_err());
        assert!(marker.is_file() && local.join(APP_ID).is_dir());

        let mut probe = Budget::new();
        let roaming_root = AppRoot::open(&roaming, false, &mut probe).unwrap();
        let local_root = AppRoot::open(&local, false, &mut probe).unwrap();
        plan_children(
            &roaming_root.app_dir.as_ref().unwrap().handle,
            0,
            &mut probe,
            &mut Vec::new(),
        )
        .unwrap();
        let remaining = probe.nodes;
        drop((roaming_root, local_root));
        fs::write(local.join(APP_ID).join("sentinel"), b"fixture").unwrap();
        let mut limited = Budget {
            nodes: MAX_NODES - remaining,
            ..Budget::new()
        };
        assert!(erase(&roaming, &local, true, &mut limited).is_err());
        assert!(marker.is_file() && local.join(APP_ID).join("sentinel").is_file());
    }

    #[test]
    fn uninstall_data_retains_original_roots_and_refuses_nonempty_disposition() {
        let temp = tempfile::tempdir().unwrap();
        let roaming = temp.path().join("Roaming");
        let local = temp.path().join("Local");
        fs::create_dir_all(roaming.join(APP_ID)).unwrap();
        fs::create_dir_all(local.join(APP_ID)).unwrap();
        fs::write(roaming.join(APP_ID).join("sentinel"), b"fixture").unwrap();
        let mut budget = Budget::new();
        let a = AppRoot::open(&roaming, false, &mut budget).unwrap();
        let b = AppRoot::open(&local, false, &mut budget).unwrap();
        assert!(fs::rename(roaming.join(APP_ID), roaming.join("replace")).is_err());
        assert!(mark_for_deletion(&a.app_dir.as_ref().unwrap().handle).is_err());
        assert!(roaming.join(APP_ID).join("sentinel").is_file());
        assert!(fs::rename(local.join(APP_ID), local.join("replace")).is_err());
        drop((a, b));
        wipe(&roaming, &local, true).unwrap();
    }

    #[test]
    fn uninstall_data_junctions_never_delete_the_outside_canary() {
        let temp = tempfile::tempdir().unwrap();
        let roaming = temp.path().join("Roaming");
        let local = temp.path().join("Local");
        let outside = temp.path().join("OutsideRoots");
        for dir in [roaming.join(APP_ID), local.join(APP_ID), outside.clone()] {
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("sentinel"), b"fixture canary").unwrap();
        }
        let outside_canary = outside.join("sentinel");
        let local_canary = local.join(APP_ID).join("sentinel");
        let roaming_canary = roaming.join(APP_ID).join("sentinel");

        let root_probe = temp.path().join("RootProbe");
        fs::create_dir(&root_probe).unwrap();
        fixture_junction(&root_probe.join(APP_ID), &outside);
        assert!(wipe(&root_probe, &local, true).is_err());

        let ancestor_probe = temp.path().join("AncestorProbe");
        fixture_junction(&ancestor_probe, &roaming);
        assert!(wipe(&ancestor_probe, &local, true).is_err());
        for canary in [&outside_canary, &roaming_canary, &local_canary] {
            assert_eq!(fs::read(canary).unwrap().as_slice(), b"fixture canary");
        }

        let link = roaming.join(APP_ID).join("ChildJunction");
        fixture_junction(&link, &outside);
        assert_eq!(
            fs::read(link.join("sentinel")).unwrap().as_slice(),
            b"fixture canary"
        );
        let result = wipe(&roaming, &local, true);
        assert_eq!(
            fs::read(outside_canary).unwrap().as_slice(),
            b"fixture canary"
        );
        match result {
            Ok(()) => {
                assert!(!roaming.join(APP_ID).exists() && !local.join(APP_ID).exists());
            }
            Err(err) => {
                assert_eq!(
                    err.raw_os_error(),
                    Some(ERROR_REPARSE_POINT_ENCOUNTERED.0 as i32),
                    "unexpected junction failure: {err}"
                );
                for canary in [&roaming_canary, &local_canary, &link.join("sentinel")] {
                    assert_eq!(fs::read(canary).unwrap().as_slice(), b"fixture canary");
                }
            }
        }
    }
}
