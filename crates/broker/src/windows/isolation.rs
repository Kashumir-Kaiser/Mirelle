//! Windows 11 only. Fail closed on any missing capability of the platform.
//! No desktop fallback ever launches an unsandboxed worker.
use super::{permissions, wide};
use crate::job::{Budget, Clock};
use mirelle_core::{Code, JOB_MEMORY, Result};
use std::{
    fs::{self, File},
    io,
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Isolation::*, *},
    Storage::Packaging::Appx::GetCurrentPackageFamilyName,
    System::{JobObjects::*, Threading::*},
};

struct Container(PSID);
impl Container {
    #[cfg(test)]
    fn derive(root: &Path) -> Result<Self> {
        let nonce = root
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or(Code::Isolation)?;
        let name = wide(format!("Mirelle.Task.{nonce}"));
        let mut sid = null_mut();
        // SAFETY: derive an independent SID for the ACL assertions.
        if unsafe { DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut sid) } != 0
            || sid.is_null()
        {
            return Err(Code::Isolation);
        }
        Ok(Self(sid))
    }
}
impl Drop for Container {
    fn drop(&mut self) {
        // SAFETY: this SID is owned by us and no longer referenced by the process attributes.
        unsafe {
            FreeSid(self.0);
        }
    }
}

// Owning the SID alone does not provision the profile required by CreateProcessW.
struct Profile {
    name: Vec<u16>,
    sid: Container,
}
impl Profile {
    fn create(root: &Path) -> Result<Self> {
        use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
        // Wine exports aborting stubs for AppContainer. Never fall back to
        // running an untrusted file parser with the desktop user's token.
        unsafe {
            let module = GetModuleHandleW(wide("ntdll.dll").as_ptr());
            if !module.is_null()
                && GetProcAddress(module, c"wine_get_version".as_ptr().cast()).is_some()
            {
                return Err(Code::NoSandbox);
            }
        }
        let nonce = root
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(Code::Isolation)?;
        let name = wide(format!("Mirelle.Task.{nonce}"));
        let mut sid = null_mut();
        // SAFETY: terminated strings live through the call. Request zero
        // capabilities. Never adopt or delete an already existing profile.
        if unsafe {
            CreateAppContainerProfile(
                name.as_ptr(),
                name.as_ptr(),
                name.as_ptr(),
                null(),
                0,
                &mut sid,
            )
        } != 0
        {
            return Err(Code::Isolation);
        }
        if sid.is_null() {
            unsafe {
                DeleteAppContainerProfile(name.as_ptr());
            }
            return Err(Code::Isolation);
        }
        Ok(Self {
            name,
            sid: Container(sid),
        })
    }
    fn remove(&mut self) -> Result<()> {
        if !self.name.is_empty() {
            // SAFETY: only a successful creation can populate this name.
            if unsafe { DeleteAppContainerProfile(self.name.as_ptr()) } != 0 {
                return Err(Code::Cleanup);
            }
            self.name.clear();
        }
        Ok(())
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        let _ = self.remove();
    }
}

fn job_object() -> Result<OwnedHandle> {
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        | JOB_OBJECT_LIMIT_JOB_MEMORY
        | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
    info.BasicLimitInformation.ActiveProcessLimit = 2; // worker + one sequential qpdf
    info.JobMemoryLimit = JOB_MEMORY;
    // SAFETY: create a non-inheritable handle and configure it before process creation.
    unsafe {
        let handle = CreateJobObjectW(null(), null());
        if handle.is_null() {
            return Err(Code::Isolation);
        }
        let owned = OwnedHandle::from_raw_handle(handle);
        if SetInformationJobObject(
            handle,
            JobObjectExtendedLimitInformation,
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of_val(&info) as u32,
        ) == 0
        {
            return Err(Code::Isolation);
        }
        Ok(owned)
    }
}

struct Attributes(Vec<usize>);
impl Attributes {
    fn new() -> Result<Self> {
        let mut length = 0;
        // SAFETY: Windows specifies the required length in bytes. The storage
        // remains fixed until DeleteProcThreadAttributeList.
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), 2, 0, &mut length);
            if length == 0 || length > 65536 {
                return Err(Code::Isolation);
            }
            let mut data = vec![0usize; length.div_ceil(size_of::<usize>())];
            if InitializeProcThreadAttributeList(data.as_mut_ptr().cast(), 2, 0, &mut length) == 0 {
                return Err(Code::Isolation);
            }
            Ok(Self(data))
        }
    }
    fn ptr(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.0.as_mut_ptr().cast()
    }
}
impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: Windows initialized this exact list in new.
        unsafe {
            DeleteProcThreadAttributeList(self.ptr());
        }
    }
}

fn verify_token(process: HANDLE, job: HANDLE, sid: PSID) -> Result<()> {
    let handle = permissions::token(process)?;
    let mode = permissions::token_info(&handle, TokenIsAppContainer)?;
    let actual = permissions::token_info(&handle, TokenAppContainerSid)?;
    let caps = permissions::token_info(&handle, TokenCapabilities)?;
    let mut in_job = 0;
    // SAFETY: TokenAppContainerSid has the TOKEN_APPCONTAINER_INFORMATION
    // layout. Both SIDs are live through EqualSid. The first DWORD of
    // TokenCapabilities (TOKEN_GROUPS) is its element count.
    unsafe {
        let token = (*actual.as_ptr().cast::<TOKEN_APPCONTAINER_INFORMATION>()).TokenAppContainer;
        if mode[0] as u32 != 1
            || token.is_null()
            || EqualSid(token, sid) == 0
            || caps[0] as u32 != 0
            || IsProcessInJob(process, job, &mut in_job) == 0
            || in_job == 0
        {
            return Err(Code::Isolation);
        }
    }
    Ok(())
}

fn environment(cwd: &Path) -> Result<Vec<u16>> {
    // Windows constructs the lowbox environment from these profile roots.
    // Pass only known system paths, never the desktop's full environment.
    let required = |key| {
        std::env::var_os(key)
            .map(PathBuf::from)
            .filter(|v| v.is_absolute())
            .ok_or(Code::Isolation)
    };
    let mut block = Vec::new();
    for (key, val) in [
        ("APPDATA", required("APPDATA")?),
        ("LOCALAPPDATA", required("LOCALAPPDATA")?),
        ("SystemRoot", required("SystemRoot")?),
        ("TEMP", cwd.join("out")),
        ("TMP", cwd.join("out")),
        ("USERPROFILE", required("USERPROFILE")?),
    ] {
        block.extend(key.encode_utf16());
        block.push(61);
        block.extend(wide(val));
    }
    block.push(0);
    Ok(block)
}

fn start(exe: &Path, root: &Path, job: &OwnedHandle, sid: PSID) -> Result<OwnedHandle> {
    let exe_w = wide(exe);
    let cwd = wide(root);
    let env = environment(root)?;
    let mut line = vec![34];
    line.extend_from_slice(&exe_w[..exe_w.len() - 1]);
    line.extend([34, 0]);
    let handle = job.as_raw_handle();
    let caps = SECURITY_CAPABILITIES {
        AppContainerSid: sid,
        ..Default::default()
    };
    let mut list = Attributes::new()?;
    let mut si = STARTUPINFOEXW::default();
    si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    si.lpAttributeList = list.ptr();
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: Both attributes point to values that outlive the list. The empty
    // handle inheritance set excludes every original, destination and live lease.
    unsafe {
        if UpdateProcThreadAttribute(
            list.ptr(),
            0,
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
            (&caps as *const SECURITY_CAPABILITIES).cast(),
            size_of_val(&caps),
            null_mut(),
            null(),
        ) == 0
            || UpdateProcThreadAttribute(
                list.ptr(),
                0,
                PROC_THREAD_ATTRIBUTE_JOB_LIST as usize,
                (&handle as *const HANDLE).cast(),
                size_of_val(&handle),
                null_mut(),
                null(),
            ) == 0
        {
            return Err(Code::Isolation);
        }
        if CreateProcessW(
            exe_w.as_ptr(),
            line.as_mut_ptr(),
            null(),
            null(),
            0,
            EXTENDED_STARTUPINFO_PRESENT
                | CREATE_SUSPENDED
                | CREATE_NO_WINDOW
                | CREATE_UNICODE_ENVIRONMENT,
            env.as_ptr().cast(),
            cwd.as_ptr(),
            &si.StartupInfo,
            &mut info,
        ) == 0
        {
            return Err(Code::Isolation);
        }
        let process = OwnedHandle::from_raw_handle(info.hProcess);
        let _thread = OwnedHandle::from_raw_handle(info.hThread);
        verify_token(info.hProcess, handle, sid)?;
        if ResumeThread(info.hThread) == u32::MAX {
            return Err(Code::Isolation);
        }
        Ok(process)
    }
}

fn active(job: &OwnedHandle) -> Result<u32> {
    let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
    // SAFETY: the supplied accounting buffer has the requested size and class.
    if unsafe {
        QueryInformationJobObject(
            job.as_raw_handle(),
            JobObjectBasicAccountingInformation,
            (&mut info as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
            size_of_val(&info) as u32,
            null_mut(),
        )
    } == 0
    {
        return Err(Code::Isolation);
    }
    Ok(info.ActiveProcesses)
}

fn monitor(
    process: &OwnedHandle,
    cwd: &Path,
    budget: &Budget<'_>,
    limit: Duration,
    max_output: u64,
) -> Result<()> {
    let timer = Clock::start();
    let mut last_check = Duration::ZERO;
    loop {
        budget.check()?;
        let elapsed = timer.elapsed();
        if elapsed >= limit {
            return Err(Code::Timeout);
        }
        if elapsed.saturating_sub(last_check) >= Duration::from_millis(100) {
            let mut total = 0u64;
            for (n, entry) in fs::read_dir(cwd.join("out"))?.enumerate() {
                let md = entry?.metadata()?;
                total = total.saturating_add(md.len());
                if n >= 2 || !md.is_file() || super::invalid(&md) || total > max_output + 65540 {
                    return Err(Code::Limit);
                }
            }
            if super::free_space(cwd)? < mirelle_core::RESERVED_BYTES {
                return Err(Code::NoSpace);
            }
            last_check = elapsed;
        }
        // SAFETY: waits and exit-code retrieval borrow a live process handle.
        unsafe {
            match WaitForSingleObject(process.as_raw_handle(), 20) {
                WAIT_OBJECT_0 => {
                    let mut exit = 0;
                    let read = GetExitCodeProcess(process.as_raw_handle(), &mut exit);
                    #[cfg(test)]
                    eprintln!("test worker exit: {exit}");
                    return if read != 0 && exit == 0 {
                        Ok(())
                    } else {
                        Err(Code::Worker)
                    };
                }
                WAIT_TIMEOUT => {}
                _ => return Err(Code::Worker),
            }
        }
    }
}

fn run(
    exe: &Path,
    cwd: &Path,
    sid: PSID,
    budget: &Budget<'_>,
    limit: Duration,
    max_output: u64,
) -> Result<()> {
    let job = job_object()?;
    let result = start(exe, cwd, &job, sid)
        .and_then(|process| monitor(&process, cwd, budget, limit, max_output));
    // A process handle can signal before the job accounts for its exit.
    // Keep all grants scoped to the job until it is actually empty.
    let drain = Clock::start();
    while result.is_ok() && active(&job)? != 0 && drain.elapsed() < Duration::from_millis(100) {
        std::thread::sleep(Duration::from_millis(2));
    }
    if active(&job)? != 0 {
        // SAFETY: the job was created by this invocation and contains only its tree.
        unsafe {
            TerminateJobObject(job.as_raw_handle(), 1);
        }
        let now = Clock::start();
        while active(&job)? != 0 {
            if now.elapsed() >= Duration::from_secs(1) {
                return Err(Code::Isolation);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        if result.is_ok() {
            return Err(Code::Worker);
        }
    }
    #[cfg(feature = "lab-counters")]
    if result.is_ok() {
        crate::lab::finished(&job)?;
    }
    result
}

/// Packaged binaries are already readable from WindowsApps. For a portable
/// development run, avoid changing ACLs on the installation or user folders.
fn executable(exe: &Path, cwd: &Path) -> Result<(PathBuf, bool)> {
    let mut n = 0;
    // SAFETY: the documented length probe does not require an output buffer.
    if unsafe { GetCurrentPackageFamilyName(&mut n, null_mut()) } == ERROR_INSUFFICIENT_BUFFER {
        return Ok((exe.to_owned(), false));
    }
    let home = exe.parent().ok_or(Code::Worker)?;
    let tools = cwd.join("tools");
    fs::create_dir(&tools)?;
    let worker = exe.file_name().ok_or(Code::Worker)?;
    let binary = tools.join(worker);
    io::copy(&mut File::open(exe)?, &mut File::create_new(&binary)?)?;
    for name in [
        "qpdf.exe",
        "qpdf30.dll",
        "msvcp140.dll",
        "vcruntime140.dll",
        "vcruntime140_1.dll",
    ] {
        let source = home.join(name);
        if source.try_exists()? {
            io::copy(
                &mut File::open(source)?,
                &mut File::create_new(tools.join(name))?,
            )?;
        }
    }
    Ok((binary, true))
}

pub(crate) fn launch(
    exe: &Path,
    cwd: &Path,
    budget: &Budget<'_>,
    limit: Duration,
    max_output: u64,
) -> Result<()> {
    let (exe, with_tools) = executable(exe, cwd)?;
    let mut profile = Profile::create(cwd)?;
    let sid = profile.sid.0;
    let result = permissions::with_grant(cwd, sid, with_tools, || {
        run(&exe, cwd, sid, budget, limit, max_output)
    });
    profile.remove()?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Job;
    use mirelle_core::state::Ticket;
    use std::net::{Ipv4Addr, TcpListener, TcpStream};

    #[test]
    #[ignore = "Native Windows 11 ACL inheritance and failure cleanup"]
    fn i09_i10_grants_are_revoked_even_after_partial_setup_and_unwind() {
        let lab = tempfile::tempdir().unwrap();
        let root = lab.path().join("00000000000000000000000000000003");
        permissions::private_dir(&root).unwrap();
        let sid = Container::derive(&root).unwrap();
        let input = root.join("in");
        let file = input.join("inbox.bin");
        let tools = root.join("tools");
        let out = root.join("out");
        fs::create_dir(&input).unwrap();
        fs::create_dir(&tools).unwrap();
        fs::write(&file, b"sample").unwrap();
        // Omit out so the final grant fails after all preceding grants.
        let failed = permissions::with_grant(&root, sid.0, true, || {
            panic!("must not start work on a partial grant");
        });
        assert_eq!(failed, Err(Code::Isolation));
        for path in [&root, &input, &tools, &file] {
            assert!(!permissions::names_worker(path, sid.0).unwrap());
        }
        fs::create_dir(&out).unwrap();
        let has_grant = |expect| {
            for path in [&root, &input, &out, &tools, &file] {
                assert_eq!(permissions::names_worker(path, sid.0).unwrap(), expect);
            }
        };
        let result = permissions::with_grant(&root, sid.0, true, || {
            has_grant(true);
            Err(Code::Cancelled)
        });
        assert_eq!(result, Err(Code::Cancelled));
        has_grant(false);
        let unwind = std::panic::catch_unwind(|| {
            let _ =
                permissions::with_grant(&root, sid.0, true, || panic!("synthetic interruption"));
        });
        assert!(unwind.is_err());
        has_grant(false);
    }

    #[test]
    #[ignore = "Native Windows 11, scripts/qa/windows.ps1 builds the test-only child"]
    fn i09_i10_worker_and_child_use_different_grants_per_invocation() {
        let exe = PathBuf::from(
            std::env::var_os("MIRELLE_ISOLATION_PROBE").expect("Build isolation_probe"),
        );
        assert!(exe.is_absolute() && exe.is_file());
        let lab = tempfile::tempdir().unwrap();
        let private = lab.path().join("private");
        permissions::private_dir(&private).unwrap();
        let marker = private.join("marker");
        fs::write(&marker, b"unrelated private copy").unwrap();
        // A reachable, isolated, IPv4 loopback control on an OS-assigned
        // port. Bind only to this machine and exchange no payload bytes.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let endpoint = listener.local_addr().unwrap();
        let check_listener = || {
            let _control = TcpStream::connect_timeout(&endpoint, Duration::from_secs(2)).unwrap();
            listener.accept().unwrap();
        };
        check_listener();
        let mut prior = None;
        for i in 1..=2 {
            let id = format!("{i:032x}");
            let root = lab.path().join(id);
            permissions::private_dir(&root).unwrap();
            fs::create_dir(root.join("in")).unwrap();
            fs::create_dir(root.join("out")).unwrap();
            let inbox = root.join("in/permit");
            fs::write(&inbox, b"only this task").unwrap();
            fs::write(root.join("in/port"), endpoint.port().to_le_bytes()).unwrap();
            let container = Container::derive(&root).unwrap();
            let sid = permissions::sid_text(container.0).unwrap();
            assert_ne!(prior.as_ref(), Some(&sid));
            prior = Some(sid);
            let job = Job::new(
                Ticket {
                    job: i,
                    revision: 1,
                },
                false,
            );
            launch(&exe, &root, &job.measure(), Duration::from_secs(30), 1024).unwrap();
            for role in ["parent", "child"] {
                assert_eq!(
                    fs::read(root.join("out").join(role)).unwrap(),
                    b"restricted"
                );
            }
            assert_eq!(fs::read(&inbox).unwrap(), b"only this task");
            assert_eq!(fs::read(&marker).unwrap(), b"unrelated private copy");
            assert_eq!(fs::read_dir(root.join("out")).unwrap().count(), 2);
            for part in [
                "",
                "tools",
                "in",
                "in/permit",
                "out",
                "out/parent",
                "out/child",
            ] {
                assert!(!permissions::names_worker(&root.join(part), container.0).unwrap());
            }
        }
        listener.set_nonblocking(true).unwrap();
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        listener.set_nonblocking(false).unwrap();
        check_listener();
    }
}
