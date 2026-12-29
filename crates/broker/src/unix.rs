//! Linux test adapter for disposable fixtures. Production desktop builds use windows.rs.
use super::{
    files::FileId,
    job::{Budget, Clock},
};
use mirelle_core::{Code, JOB_MEMORY, Result};
use std::{
    ffi::CString,
    fs::{self, File, OpenOptions},
    os::fd::AsRawFd,
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        process::CommandExt,
    },
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

pub fn identity(file: &File) -> Result<FileId> {
    let md = file.metadata()?;
    Ok(FileId {
        volume: md.dev(),
        index: md.ino() as u128,
    })
}
pub fn plain(file: &File) -> Result<()> {
    let md = file.metadata()?;
    if md.nlink() != 1 || !md.is_file() {
        return Err(Code::Invalid);
    }
    Ok(())
}
pub fn private_dir(path: &Path) -> Result<()> {
    Ok(fs::DirBuilder::new().mode(0o700).create(path)?)
}
pub fn open(path: &Path, directory: bool) -> Result<File> {
    let flags = libc::O_NOFOLLOW | libc::O_NONBLOCK | if directory { libc::O_DIRECTORY } else { 0 };
    Ok(OpenOptions::new()
        .read(true)
        .custom_flags(flags)
        .open(path)?)
}
pub fn valid_location(_path: &Path) -> Result<()> {
    Ok(())
}
pub fn invalid(md: &fs::Metadata) -> bool {
    md.is_symlink()
}
pub fn free_space(path: &Path) -> Result<u64> {
    let mut info = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    let path = CString::new(path.as_os_str().as_bytes()).map_err(|_| Code::Access)?;
    // SAFETY: statvfs receives valid storage and a NUL-terminated name.
    let info = unsafe {
        if libc::statvfs(path.as_ptr(), info.as_mut_ptr()) != 0 {
            return Err(Code::Access);
        }
        info.assume_init()
    };
    Ok(info.f_bavail.saturating_mul(info.f_frsize))
}
pub fn reader(path: &Path) -> Result<File> {
    open(path, false)
}
pub fn seal(path: &Path, directory: bool) -> Result<File> {
    open(path, directory)
}
pub fn publish(src: &Path, dest: &Path, parent: &File, dir: bool, guard: &File) -> Result<()> {
    if identity(&open(src, dir)?)? != identity(guard)? {
        return Err(Code::Invalid);
    }
    let from = CString::new(src.as_os_str().as_bytes()).map_err(|_| Code::BadName)?;
    let to = CString::new(dest.file_name().ok_or(Code::BadName)?.as_bytes())
        .map_err(|_| Code::BadName)?;
    // SAFETY: both paths are terminated and parent remains open across the syscall.
    let status = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            parent.as_raw_fd(),
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().into())
    }
}
pub fn launch(
    exe: &Path,
    cwd: &Path,
    budget: &Budget<'_>,
    limit: Duration,
    max_output: u64,
) -> Result<()> {
    let mut command = Command::new(exe);
    command
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default());
    // The QA toolchain may use an isolated set of shared libraries.
    if let Some(path) = std::env::var_os("LD_LIBRARY_PATH") {
        command.env("LD_LIBRARY_PATH", path);
    }
    // Only the Linux coverage build lets the instrumented child report
    // its execution to cargo-llvm-cov outside the disposable job folder.
    #[cfg(coverage)]
    if let Some(path) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", path);
    }
    // SAFETY: no allocation or shared state in the fork-to-exec interval.
    unsafe {
        command.pre_exec(move || {
            for (resource, size) in [
                (libc::RLIMIT_AS, JOB_MEMORY as u64),
                (libc::RLIMIT_FSIZE, max_output.max(65540)),
                (libc::RLIMIT_CORE, 0),
            ] {
                if libc::setrlimit(
                    resource,
                    &libc::rlimit {
                        rlim_cur: size,
                        rlim_max: size,
                    },
                ) != 0
                {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    let mut child = command.spawn().map_err(|_| Code::Worker)?;
    let start = Clock::start();
    let status = loop {
        if let Err(e) = budget.check() {
            break Err(e);
        }
        if start.elapsed() >= limit {
            break Err(Code::Timeout);
        }
        match child.try_wait() {
            Ok(Some(exit)) if exit.success() => break Ok(()),
            Ok(Some(_)) | Err(_) => break Err(Code::Worker),
            Ok(None) => std::thread::sleep(Duration::from_millis(4)),
        }
    };
    // SAFETY: the child was placed into its own group by process_group(0).
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    let _ = child.wait();
    status
}
