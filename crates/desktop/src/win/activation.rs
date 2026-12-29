//! External launch and picker probe. Run only on a disposable desktop.
//! The probe never passes data files or changes the user's security settings.
#[cfg(feature = "lab-baselines")]
mod profiles;
use super::*;
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;

struct Client(Child);
impl Client {
    fn spawn(exe: &Path) -> Self {
        Self(
            Command::new(exe)
                .current_dir(exe.parent().unwrap())
                .spawn()
                .unwrap(),
        )
    }
    fn wait_for<T>(&mut self, what: &str, mut probe: impl FnMut(u32) -> Option<T>) -> T {
        let t = Instant::now();
        loop {
            if let Some(r) = probe(self.0.id()) {
                return r;
            }
            assert!(self.0.try_wait().unwrap().is_none(), "Exited before {what}");
            if t.elapsed() >= Duration::from_secs(20) {
                self.report_windows();
                panic!("Timeout waiting for {what}");
            }
            thread::sleep(Duration::from_millis(2));
        }
    }
    // Query only our synthetic child, after the deadline. No window
    // captions, paths or process identifiers go into the timing log.
    fn report_windows(&self) {
        for (role, class, title) in [
            ("reader", PET_CLASS, null()),
            ("paper", PAPER_CLASS, null()),
            ("picker", null(), w!("Choose local PDFs, PNGs or JPEGs")),
        ] {
            let h = unsafe { FindWindowW(class, title) };
            if owns(h, self.0.id()) {
                let visible = unsafe { IsWindowVisible(h) } != 0;
                let enabled = unsafe { IsWindowEnabled(h) } != 0;
                eprintln!(
                    "Timeout {role} visible={visible} enabled={enabled} responds={}",
                    responds(h)
                );
            } else {
                eprintln!("Timeout {role} absent");
            }
        }
    }

    fn dismiss(&mut self, picker: HWND, reader: HWND) {
        post(picker, self.0.id(), WM_CLOSE, 0);
        self.wait_for("picker dismissal", |pid| {
            // The common dialog can disappear before its owner is enabled.
            // A WM_NULL reply alone is possible inside a nested modal pump.
            (!owns(picker, pid)
                && owns(reader, pid)
                && unsafe { IsWindowEnabled(reader) } != 0
                && responds(reader))
            .then_some(())
        });
    }

    fn finish(&mut self, trial: &str) -> u128 {
        let t = Instant::now();
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                let elapsed = t.elapsed().as_micros();
                assert!(status.success(), "{trial} exit status {status}");
                assert!(elapsed < 10_000_000, "{trial} late exit after {elapsed} us");
                return elapsed;
            }
            if t.elapsed() >= Duration::from_secs(10) {
                self.report_windows();
                panic!("{trial} quit timeout");
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        if let Ok(None) = self.0.try_wait() {
            // Only our own synthetic test child can reach the failure path.
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn owns(window: HWND, pid: u32) -> bool {
    let mut id = 0;
    !window.is_null() && unsafe { GetWindowThreadProcessId(window, &mut id) != 0 } && id == pid
}

fn responds(window: HWND) -> bool {
    let mut result = 0;
    unsafe {
        IsWindowVisible(window) != 0
            && SendMessageTimeoutW(
                window,
                WM_NULL,
                0,
                0,
                SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                500,
                &mut result,
            ) != 0
    }
}

fn post(window: HWND, pid: u32, message: u32, data: isize) {
    assert!(owns(window, pid));
    assert_ne!(unsafe { PostMessageW(window, message, 0, data) }, 0);
}

fn icon_located(reader: HWND) -> bool {
    let id = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: reader,
        uID: 1,
        ..Default::default()
    };
    let mut r = RECT::default();
    unsafe { Shell_NotifyIconGetRect(&id, &mut r) == 0 && r.right > r.left && r.bottom > r.top }
}

#[test]
#[ignore = "B01 post-build launches with a real file dialog, on a clean test desktop"]
fn b01_warm_launch_and_picker() {
    let folder = PathBuf::from(crate::win::measurement_output("MIRELLE_STARTUP"));
    let exe = PathBuf::from(std::env::var_os("MIRELLE_STARTUP_EXE").unwrap());
    assert!(exe.is_absolute() && exe.is_file() && exe.ends_with("Mirelle.exe"));
    let native = std::env::var_os("MIRELLE_UI_NATIVE").is_some();
    fs::create_dir_all(&folder).unwrap();
    let mut log = File::create_new(folder.join("launches.csv")).unwrap();
    writeln!(
        log,
        "iteration,route,reader_us,picker_us,tray_rect,quit_us,spawn_us,activate_us,dismiss_us"
    )
    .unwrap();
    let mut times = Vec::new();
    for i in 0..=50 {
        assert!(
            unsafe { FindWindowW(PET_CLASS, null()) }.is_null(),
            "Close Mirelle first"
        );
        let start = Instant::now();
        let mut client = Client::spawn(&exe);
        let spawned = start.elapsed().as_micros();
        let reader = client.wait_for("visible reader", |pid| {
            let h = unsafe { FindWindowW(PET_CLASS, null()) };
            let mut bounds = RECT::default();
            (owns(h, pid)
                && responds(h)
                && unsafe { GetWindowRect(h, &mut bounds) != 0 }
                && bounds.right - bounds.left > 1
                && bounds.bottom - bounds.top > 1)
                .then_some(h)
        });
        let visible = start.elapsed().as_micros();
        let tray = icon_located(reader);
        let activation = start.elapsed().as_micros();
        let route = if i == 0 {
            let mut extra = Client::spawn(&exe);
            extra.finish("second instance");
            "second-instance"
        } else if i % 2 == 1 {
            post(reader, client.0.id(), WM_LBUTTONUP, 0);
            "reader"
        } else {
            // The public tray notification route. This does not click Explorer.
            post(reader, client.0.id(), TRAY, (1 << 16) | 1025);
            "tray-event"
        };
        let picker = client.wait_for("responsive picker", |pid| {
            let h = unsafe { FindWindowW(null(), w!("Choose local PDFs, PNGs or JPEGs")) };
            (owns(h, pid) && responds(h)).then_some(h)
        });
        let ready = start.elapsed().as_micros();
        if i > 0 {
            times.push(ready);
        }
        let close = Instant::now();
        client.dismiss(picker, reader);
        let dismissal = close.elapsed().as_micros();
        assert_eq!(unsafe { FindWindowW(PET_CLASS, null()) }, reader);
        assert!(unsafe { FindWindowExW(null_mut(), reader, PET_CLASS, null()) }.is_null());
        let trial = format!("startup {i} {route} visible={visible} picker={ready}");
        post(reader, client.0.id(), WM_CLOSE, 0);
        let quit = client.finish(&trial);
        writeln!(
            log,
            "{i},{route},{visible},{ready},{},{quit},{spawned},{activation},{dismissal}",
            u8::from(tray)
        )
        .unwrap();
        if native {
            assert!(tray, "No notification area rectangle. Inspect Explorer.");
        }
    }
    times.sort_unstable();
    println!("B01 warm p95 {} us, max {} us", times[47], times[49]);
    if native {
        assert!(times[47] <= 500_000, "B01 warm p95 exceeded");
    }
}
