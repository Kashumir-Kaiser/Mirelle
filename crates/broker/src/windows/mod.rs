//! Win32 filesystem and process primitives. All Win32 ownership is scoped here.
mod isolation;
mod permissions;
#[cfg(not(test))]
pub(crate) use isolation::launch;
pub(crate) use permissions::private_dir;

use crate::files::FileId;
use mirelle_core::{Code, PATH_UNITS, Result};
use std::{
    ffi::OsStr,
    fs::{File, Metadata, OpenOptions},
    io,
    mem::{offset_of, size_of},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, Prefix},
    ptr::{copy_nonoverlapping, null_mut},
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_CALL_NOT_IMPLEMENTED, ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED, GetLastError,
    },
    Storage::FileSystem::*,
    System::SystemServices::FILE_NAMED_STREAMS,
    System::WindowsProgramming::*,
};

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

fn os_error() -> Code {
    io::Error::last_os_error().into()
}

pub(crate) fn active_time() -> Option<u64> {
    let mut now = 0;
    // SAFETY: now is writable for the duration of this call.
    (unsafe { QueryUnbiasedInterruptTime(&mut now) } != 0).then_some(now)
}

pub(crate) fn valid_location(path: &Path) -> Result<()> {
    let mut iter = path.components();
    let Some(Component::Prefix(prefix)) = iter.next() else {
        return Err(Code::NotLocal);
    };
    let drive = match prefix.kind() {
        Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) if drive.is_ascii_alphabetic() => drive,
        _ => return Err(Code::NotLocal),
    };
    if !matches!(iter.next(), Some(Component::RootDir))
        || path.as_os_str().encode_wide().count() >= PATH_UNITS
        || path.as_os_str().encode_wide().any(|c| c == 0)
    {
        return Err(Code::NotLocal);
    }
    for part in iter {
        let Component::Normal(name) = part else {
            return Err(Code::NotLocal);
        };
        let s = name.to_str().ok_or(Code::NotLocal)?;
        if s.ends_with([' ', '.']) || s.chars().any(|c| c.is_control() || "<>:\"|?*".contains(c)) {
            return Err(Code::NotLocal);
        }
        let dev = s
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_uppercase();
        if matches!(
            dev.as_str(),
            "AUX" | "CON" | "NUL" | "PRN" | "CONIN$" | "CONOUT$" | "CLOCK$"
        ) || ["COM", "LPT"]
            .iter()
            .filter_map(|prefix| dev.strip_prefix(prefix))
            .any(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
        {
            return Err(Code::NotLocal);
        }
    }
    let root = [drive as u16, 58, 92, 0];
    let mut name = [0u16; 32];
    // SAFETY: root is a drive root. Reject remote drives before any file opens.
    unsafe {
        if !matches!(GetDriveTypeW(root.as_ptr()), DRIVE_FIXED | DRIVE_REMOVABLE)
            || GetVolumeInformationW(
                root.as_ptr(),
                null_mut(),
                0,
                null_mut(),
                null_mut(),
                null_mut(),
                name.as_mut_ptr(),
                name.len() as u32,
            ) == 0
            || !name.starts_with(&[78, 84, 70, 83, 0])
        {
            return Err(Code::NotLocal);
        }
    }
    Ok(())
}

pub(crate) fn invalid(md: &Metadata) -> bool {
    md.file_attributes()
        & (FILE_ATTRIBUTE_REPARSE_POINT
            | FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
            | FILE_ATTRIBUTE_DEVICE)
        != 0
}

pub(crate) fn open(path: &Path, directory: bool) -> Result<File> {
    let mut options = OpenOptions::new();
    if directory {
        options
            .access_mode(FILE_READ_ATTRIBUTES | READ_CONTROL)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS);
    } else {
        options
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_SEQUENTIAL_SCAN);
    }
    let file = options.open(path)?;
    // SAFETY: borrowed live file handle.
    if unsafe { GetFileType(file.as_raw_handle()) } != FILE_TYPE_DISK {
        return Err(Code::NotLocal);
    }
    Ok(file)
}

pub(crate) fn identity(file: &File) -> Result<FileId> {
    let mut info = FILE_ID_INFO::default();
    // SAFETY: the information class specifies this exact output layout.
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&mut info as *mut FILE_ID_INFO).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    } == 0
    {
        return Err(os_error());
    }
    Ok(FileId {
        volume: info.VolumeSerialNumber,
        index: u128::from_le_bytes(info.FileId.Identifier),
    })
}

fn stream_error(error: u32) -> Code {
    // A missing implementation tells us
    // nothing about alternate streams, even if the volume advertises NTFS.
    match error {
        ERROR_INVALID_FUNCTION | ERROR_NOT_SUPPORTED | ERROR_CALL_NOT_IMPLEMENTED => {
            Code::StreamCheck
        }
        _ => Code::Invalid,
    }
}

#[test]
fn stream_query_failure_never_accepts_an_unverified_file() {
    use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_MORE_DATA};
    for code in [
        ERROR_INVALID_FUNCTION,
        ERROR_NOT_SUPPORTED,
        ERROR_CALL_NOT_IMPLEMENTED,
    ] {
        assert_eq!(stream_error(code), Code::StreamCheck);
    }
    for code in [ERROR_ACCESS_DENIED, ERROR_MORE_DATA, 0, u32::MAX] {
        assert_eq!(stream_error(code), Code::Invalid);
    }
}

/// Candidates must be ordinary, single-link files with only the unnamed data stream.
fn single_file(file: &File) -> Result<()> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();

    // SAFETY: info is writable and the handle stays open.
    unsafe {
        if GetFileInformationByHandle(file.as_raw_handle(), &mut info) == 0
            || info.nNumberOfLinks != 1
            || info.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY)
                != 0
        {
            return Err(Code::Invalid);
        }
    }
    Ok(())
}
pub(crate) fn plain(file: &File) -> Result<()> {
    match inspect_streams(file) {
        Err(Code::StreamCheck) => verify_streamless_volume(file),
        result => result,
    }
}

fn inspect_streams(file: &File) -> Result<()> {
    single_file(file)?;
    let mut streams = [0u64; 64];
    // SAFETY: the stream buffer is aligned, bounded and outlives the returned view.
    unsafe {
        if GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileStreamInfo,
            streams.as_mut_ptr().cast(),
            size_of_val(&streams) as u32,
        ) == 0
        {
            return Err(stream_error(GetLastError()));
        }
        let stream = streams.as_ptr().cast::<FILE_STREAM_INFO>();
        let first = &*stream;
        // Address the variable-length tail through the complete allocation.
        // The SDK's one-element StreamName field only marks its start.
        let name = streams
            .as_ptr()
            .byte_add(offset_of!(FILE_STREAM_INFO, StreamName))
            .cast::<u16>();
        if first.NextEntryOffset != 0
            || first.StreamNameLength != 14
            || std::slice::from_raw_parts(name, 7) != [58, 58, 36, 68, 65, 84, 65]
        {
            return Err(Code::Invalid);
        }
    }
    Ok(())
}

pub(crate) fn free_space(path: &Path) -> Result<u64> {
    let mut free = 0;
    // SAFETY: output pointer and terminated path live for the call.
    if unsafe { GetDiskFreeSpaceExW(wide(path).as_ptr(), &mut free, null_mut(), null_mut()) } == 0 {
        return Err(os_error());
    }
    Ok(free)
}

/// A reader must share DELETE with the broker's single rename handle.
/// The rename handle itself denies other writers and renames.
pub(crate) fn reader(path: &Path) -> Result<File> {
    Ok(OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_SEQUENTIAL_SCAN)
        .open(path)?)
}
pub(crate) fn seal(path: &Path, dir: bool) -> Result<File> {
    let mask = if dir {
        FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY
    } else {
        FILE_GENERIC_READ
    };
    let file = OpenOptions::new()
        .access_mode(mask | DELETE | WRITE_DAC | READ_CONTROL)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let md = file.metadata()?;
    if invalid(&md) || md.is_dir() != dir {
        return Err(Code::Invalid);
    }
    if !dir {
        plain(&file)?;
    }
    Ok(file)
}
pub(crate) fn publish(
    src: &Path,
    dest: &Path,
    parent: &File,
    dir: bool,
    from: &File,
) -> Result<()> {
    valid_location(dest)?;
    let md = from.metadata()?;
    if invalid(&md) || md.is_dir() != dir || identity(from)?.volume != identity(parent)?.volume {
        return Err(Code::Destination);
    }
    if !dir {
        plain(from)?;
    }
    permissions::Destination::inherit(parent, dir)?.apply(from)?;
    if !dir {
        return rename_checked(dest, from);
    }
    // NTFS need not propagate a protected DACL to pre-existing files.
    // This is a flat, private staging folder. Derive each file's permissions
    // from its final parent and close every child before the atomic move.
    let children = |private: bool| -> Result<()> {
        for entry in std::fs::read_dir(src)? {
            let child = seal(&entry?.path(), false)?;
            if private {
                permissions::reset_private(&child)?;
            } else {
                permissions::Destination::inherit(from, false)?.apply(&child)?;
            }
        }
        Ok(())
    };
    if let Err(error) = children(false) {
        permissions::reset_private(from)?;
        children(true)?;
        return Err(error);
    }
    let result = rename_checked(dest, from);
    if result.is_err() {
        children(true)?;
    }
    result
}

// Only the broker creates this file. It never leaves the exclusive CREATE_NEW
// handle, including during the rename. Worker output still requires plain().
pub(crate) fn export_log(
    dir: &crate::files::Directory,
    staging: &Path,
    leaf: &str,
    bytes: &[u8],
) -> Result<()> {
    use std::io::Write;
    let mut file = OpenOptions::new()
        .access_mode(FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE | WRITE_DAC | READ_CONTROL)
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(staging)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    let (dest, parent) = dir.destination(leaf)?;
    valid_location(&dest)?;
    let md = file.metadata()?;
    if invalid(&md)
        || !md.is_file()
        || md.len() != bytes.len() as u64
        || identity(&file)?.volume != identity(parent)?.volume
    {
        return Err(Code::Destination);
    }
    match inspect_streams(&file) {
        Ok(()) => permissions::Destination::inherit(parent, false)?.apply(&file)?,
        Err(Code::StreamCheck) => {
            verify_streamless_volume(&file)?;
            // Some compatibility filesystems cannot construct an inherited
            // descriptor. Keep this explicit export private to its owner and SYSTEM.
            permissions::reset_private(&file)?;
        }
        Err(e) => return Err(e),
    }
    rename_checked(&dest, &file)
}

fn verify_streamless_volume(file: &File) -> Result<()> {
    // A failed enumeration alone proves nothing. Require a successful
    // capability query on this exact file, never a drive-letter guess.
    let mut flags = u32::MAX;
    // SAFETY: flags is writable. All unused output buffers have zero length.
    let ok = unsafe {
        GetVolumeInformationByHandleW(
            file.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            &mut flags,
            null_mut(),
            0,
        )
    };
    streamless_volume(ok != 0, flags)
}

fn streamless_volume(queried: bool, flags: u32) -> Result<()> {
    use windows_sys::Win32::System::SystemServices::FILE_PERSISTENT_ACLS;
    if queried && flags & (FILE_NAMED_STREAMS | FILE_PERSISTENT_ACLS) == FILE_PERSISTENT_ACLS {
        Ok(())
    } else {
        Err(Code::StreamCheck)
    }
}

#[test]
fn diagnostic_volume_needs_verified_absence_of_streams_and_persistent_acls() {
    use windows_sys::Win32::System::SystemServices::FILE_PERSISTENT_ACLS;
    for flags in [
        0,
        FILE_NAMED_STREAMS,
        FILE_PERSISTENT_ACLS | FILE_NAMED_STREAMS,
        u32::MAX,
    ] {
        assert_eq!(streamless_volume(true, flags), Err(Code::StreamCheck));
    }
    assert_eq!(
        streamless_volume(false, FILE_PERSISTENT_ACLS),
        Err(Code::StreamCheck)
    );
    assert_eq!(streamless_volume(true, FILE_PERSISTENT_ACLS), Ok(()));
}

fn rename_checked(dest: &Path, from: &File) -> Result<()> {
    let name = wide(dest);
    let data_len = (name.len() - 1) * 2;
    let size = offset_of!(FILE_RENAME_INFO, FileName) + data_len + 2;
    let mut buf = vec![0usize; size.div_ceil(size_of::<usize>())];
    let info = buf.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // SAFETY: allocated storage includes the flexible UTF-16 tail and terminator.
    // Zero initialization gives RootDirectory=NULL and ReplaceIfExists=FALSE.
    unsafe {
        (*info).FileNameLength = data_len as u32;
        let tail = info
            .byte_add(offset_of!(FILE_RENAME_INFO, FileName))
            .cast::<u16>();
        copy_nonoverlapping(name.as_ptr(), tail, name.len());
    }
    // SAFETY: source and parent remain pinned. No cross-volume fallback.
    let moved = unsafe {
        SetFileInformationByHandle(
            from.as_raw_handle(),
            FileRenameInfo,
            info.cast(),
            size as u32,
        )
    };
    if moved != 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    permissions::reset_private(from)?;
    if matches!(error.raw_os_error(), Some(80 | 183)) || dest.try_exists().unwrap_or(false) {
        Err(Code::NameTaken)
    } else {
        Err(error.into())
    }
}
