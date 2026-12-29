//! Disposable Windows-only I09 lab child. Excluded from the application, worker
//! and both distributions. Only the test harness's loopback port is exercised.
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use std::{
        fs::{self, OpenOptions},
        io,
        mem::size_of,
        net::{Ipv4Addr, SocketAddr, TcpStream},
        os::windows::{
            io::{AsRawHandle, FromRawHandle, OwnedHandle},
            process::CommandExt,
        },
        process::Command,
        ptr::null_mut,
        time::Duration,
    };
    use windows_sys::Win32::{
        Security::*,
        System::{JobObjects::*, Threading::*},
    };
    // The sandbox has no inherited console. Preserve the failing assertion's
    // source line for the parent without forwarding paths or user data.
    std::panic::set_hook(Box::new(|info| {
        if let Some(place) = info.location() {
            std::process::exit(1000 + place.line() as i32);
        }
    }));
    let mut job = 0;
    let mut token = null_mut();
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    // SAFETY: pseudohandles are borrowed. The acquired query token is
    // released exactly once. The test requires the immediate job's policy.
    unsafe {
        let process = GetCurrentProcess();
        assert_ne!(IsProcessInJob(process, null_mut(), &mut job), 0);
        assert_ne!(job, 0);
        assert_ne!(
            QueryInformationJobObject(
                null_mut(),
                JobObjectExtendedLimitInformation,
                (&mut info as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of_val(&info) as u32,
                null_mut()
            ),
            0
        );
        assert_ne!(
            info.BasicLimitInformation.LimitFlags & JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            0
        );
        assert_eq!(info.BasicLimitInformation.ActiveProcessLimit, 2);
        assert_eq!(info.JobMemoryLimit, mirelle_core::JOB_MEMORY);
        assert_ne!(OpenProcessToken(process, TOKEN_QUERY, &mut token), 0);
        let token = OwnedHandle::from_raw_handle(token);
        let mut data = [0usize; 128];
        for (class, expected) in [(TokenIsAppContainer, 1u32), (TokenCapabilities, 0)] {
            let mut n = 0;
            assert_ne!(
                GetTokenInformation(
                    token.as_raw_handle(),
                    class,
                    data.as_mut_ptr().cast(),
                    size_of_val(&data) as u32,
                    &mut n
                ),
                0
            );
            assert!(n as usize >= size_of::<u32>());
            assert_eq!(data[0] as u32, expected);
        }
    }
    assert_eq!(fs::read("in/permit").unwrap(), b"only this task");
    let denied = |path: &str| {
        let error = OpenOptions::new().write(true).open(path).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    };
    denied("in/permit");
    denied("../private/marker");
    let port = u16::from_le_bytes(fs::read("in/port").unwrap().try_into().unwrap());
    let endpoint = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let blocked = TcpStream::connect_timeout(&endpoint, Duration::from_secs(2)).unwrap_err();
    assert!(matches!(
        blocked.kind(),
        io::ErrorKind::PermissionDenied | io::ErrorKind::TimedOut
    ));
    if std::env::current_dir()
        .unwrap()
        .ends_with("00000000000000000000000000000002")
    {
        for path in [
            "../00000000000000000000000000000001/in/permit",
            "../00000000000000000000000000000001/out/parent",
        ] {
            denied(path);
            assert_eq!(
                fs::read(path).unwrap_err().kind(),
                io::ErrorKind::PermissionDenied
            );
        }
    }
    assert_eq!(
        fs::read("../private/marker").unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("child")) {
        fs::write("out/child", b"restricted").unwrap();
    } else {
        let status = Command::new(std::env::current_exe().unwrap())
            .arg("child")
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .unwrap();
        assert!(status.success());
        fs::write("out/parent", b"restricted").unwrap();
    }
}
