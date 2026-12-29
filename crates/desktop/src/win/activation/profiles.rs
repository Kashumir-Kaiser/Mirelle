//! B01/B16. All measurements come from an external client. Every window and
//! module observation is scoped to the test process we just started.
use super::*;
use std::os::windows::io::AsRawHandle;
use windows_sys::Win32::System::ProcessStatus::{K32EnumProcessModules, K32GetModuleBaseNameW};

const BUILDS: [&str; 5] = ["bare", "still", "release-plain", "release", "release-small"];

fn modules(client: &Client) -> (usize, bool) {
    let handle = client.0.as_raw_handle();
    let mut ids: [HMODULE; 512] = [null_mut(); 512];
    let bytes = size_of_val(&ids) as u32;
    let mut needed = 0;
    let mut wic = false;
    let mut shell = false;
    // SAFETY: all handles refer to our own live test child. We retain
    // aggregate counts and category flags only, never module paths.
    unsafe {
        assert_ne!(
            K32EnumProcessModules(handle, ids.as_mut_ptr(), bytes, &mut needed),
            0
        );
        assert!(needed > 0 && needed <= bytes);
        let count = needed as usize / size_of::<HMODULE>();
        for id in &ids[..count] {
            let mut text = [0u16; 512];
            let n = K32GetModuleBaseNameW(handle, *id, text.as_mut_ptr(), text.len() as u32);
            assert!(n > 0 && n < text.len() as u32);
            let name = String::from_utf16_lossy(&text[..n as usize]).to_ascii_lowercase();
            assert!(!name.starts_with("qpdf") && name != "mirelle-worker.exe");
            if name == "mirelle.exe" {
                shell = true;
            }
            if name == "windowscodecs.dll" {
                wic = true;
            }
        }
        assert!(shell, "Missing process image");
        (count, wic)
    }
}

fn launch(home: &Path, profile: &str, iteration: usize, rank: usize, log: &mut File) {
    let exe = home.join(profile).join("Mirelle.exe");
    assert!(exe.is_file());
    assert!(
        unsafe { FindWindowW(PET_CLASS, null()) }.is_null(),
        "Close Mirelle before measuring"
    );
    let start = Instant::now();
    let mut client = Client::spawn(&exe);
    let spawned = start.elapsed().as_micros();
    let reader = client.wait_for("responsive surface", |pid| {
        let h = unsafe { FindWindowW(PET_CLASS, null()) };
        let mut r = RECT::default();
        (owns(h, pid)
            && responds(h)
            && unsafe { GetWindowRect(h, &mut r) != 0 }
            && r.right - r.left > 1
            && r.bottom - r.top > 1)
            .then_some(h)
    });
    let visible = start.elapsed().as_micros();
    let mut tray = false;
    let mut ready = String::new();
    let mut action = String::new();
    let mut dismissal = String::new();
    let mut route = "none";
    if profile != "bare" {
        tray = icon_located(reader);
        if std::env::var_os("MIRELLE_UI_NATIVE").is_some() {
            assert!(tray, "Verify the notification icon on the real desktop");
        }
        let activation = start.elapsed().as_micros();
        if iteration.is_multiple_of(2) {
            route = "tray-event";
            post(reader, client.0.id(), TRAY, (1 << 16) | 1025);
        } else {
            route = "reader";
            post(reader, client.0.id(), WM_LBUTTONUP, 0);
        }
        let picker = client.wait_for("responsive picker", |pid| {
            let h = unsafe { FindWindowW(null(), w!("Choose local PDFs, PNGs or JPEGs")) };
            (owns(h, pid) && responds(h)).then_some(h)
        });
        ready = start.elapsed().as_micros().to_string();
        let close = Instant::now();
        client.dismiss(picker, reader);
        dismissal = close.elapsed().as_micros().to_string();
        action = activation.to_string();
    }
    let (count, wic) = modules(&client);
    let trial = format!(
        "profile {profile} iteration={iteration} rank={rank} {route} visible={visible} picker={ready}"
    );
    post(reader, client.0.id(), WM_CLOSE, 0);
    let quit = client.finish(&trial);
    writeln!(
        log,
        "{iteration},{rank},{profile},{route},{visible},{ready},{},{count},{},{quit},{spawned},{action},{dismissal}",
        u8::from(tray),
        u8::from(wic)
    )
    .unwrap();
}

#[test]
#[ignore = "Requires the dedicated controls and all three portable build profiles"]
fn b01_b16_launch_comparison() {
    let home = PathBuf::from(crate::win::measurement_output("MIRELLE_PROFILE_SET"));
    let trial = std::env::var("MIRELLE_PROFILE_TRIAL")
        .unwrap()
        .parse::<u64>()
        .unwrap();
    assert!(home.is_absolute() && (1..=3).contains(&trial));
    let mut result = File::create_new(home.join(format!("profiles-{trial}.csv"))).unwrap();
    writeln!(
        result,
        "iteration,rank,build,route,window_us,picker_us,tray,modules,wic,quit_us,spawn_us,activate_us,dismiss_us"
    )
    .unwrap();
    let mut state = 40 + trial;
    for i in 0..=50 {
        let mut order = BUILDS;
        for j in (1..order.len()).rev() {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            order.swap(j, ((state >> 32) % (j as u64 + 1)) as usize);
        }
        for (rank, build) in order.into_iter().enumerate() {
            launch(&home, build, i, rank, &mut result);
        }
    }
}
