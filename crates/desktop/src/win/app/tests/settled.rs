//! B03 and D10. Run the normal blocking UI pump between two boundary
//! observations. A single observer thread ends the interval via WM_QUIT.
//! No polling or app timer is added. Lock is an injected app event.
use super::*;
use crate::win::trace::observations;
use std::{io::Write, thread, time::Duration};
use windows_sys::Win32::System::Threading::*;

fn interval(app: &mut App, duration: Duration) -> Duration {
    let tid = unsafe { GetCurrentThreadId() };
    let start = Instant::now();
    let signal = thread::spawn(move || {
        thread::sleep(duration);
        assert_ne!(unsafe { PostThreadMessageW(tid, WM_QUIT, 0, 0) }, 0);
    });
    app.run().unwrap();
    let elapsed = start.elapsed();
    signal.join().unwrap();
    assert!(!app.exit && elapsed >= duration);
    elapsed
}

fn cpu() -> u64 {
    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    let ok = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    };
    assert_ne!(ok, 0);
    let ticks = |v: FILETIME| (u64::from(v.dwHighDateTime) << 32) | u64::from(v.dwLowDateTime);
    ticks(kernel) + ticks(user)
}

#[test]
#[ignore = "B03 and D10. Twelve controlled settled intervals on a disposable desktop"]
fn b03_d10_settled_states() {
    let out = PathBuf::from(crate::win::measurement_output("MIRELLE_SETTLED"));
    let seconds =
        std::env::var("MIRELLE_SETTLED_SECONDS").map_or(600, |s| s.parse::<u64>().unwrap());
    assert!((1..=600).contains(&seconds));
    let warm = seconds.div_ceil(10);
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let registered = dialogs::Registration::new(handles.pet).ok();
    let mut app = App::new(&handles, registered.is_some()).unwrap();
    fs::create_dir_all(&out).unwrap();
    let mut results = File::create_new(out.join("settled.csv")).unwrap();
    writeln!(
        results,
        "dpi,mode,detail,warm_s,requested_s,elapsed_ms,cpu_100ns,frames,paper,tasks,ticks,geometry"
    )
    .unwrap();
    for dpi in [96, 192] {
        app.pet.settings(dpi, false, true).unwrap();
        app.paper.restyle(dpi, true).unwrap();
        for (i, mode) in ["visible", "hidden", "locked"].into_iter().enumerate() {
            if mode == "hidden" {
                app.click(Id::Show);
            }
            if mode == "locked" {
                app.event(Event::Lock(true));
            }
            // Alternate baseline/treatment order across state and scale.
            let first = (i + usize::from(dpi == 192)) % 2 == 1;
            for detail in [first, !first] {
                app.log.set_detail(detail);
                assert_eq!(app.log.detailed(), detail);
                interval(&mut app, Duration::from_secs(warm));
                assert!(app.broker.is_some() && !app.occupied());
                assert_eq!(
                    unsafe { IsWindowVisible(handles.pet) } != 0,
                    mode == "visible"
                );
                assert_eq!(unsafe { IsWindowVisible(app.paper.hwnd) }, 0);
                observations::take();
                let initial = cpu();
                let dt = interval(&mut app, Duration::from_secs(seconds));
                let spent = cpu().checked_sub(initial).unwrap();
                let [frames, paper, tasks, ticks, geometry] = observations::take();
                writeln!(results, "{dpi},{mode},{},{warm},{seconds},{},{spent},{frames},{paper},{tasks},{ticks},{geometry}", u8::from(detail), dt.as_millis()).unwrap();
                results.flush().unwrap();
                println!("B03 {dpi} dpi {mode}, detail {detail} settled for {:?}", dt);
                assert_eq!(geometry, 0, "Display changed during trial");
                assert_eq!((frames, paper, tasks, ticks), (0, 0, 0, 0));
                assert!(!app.occupied());
            }
            if mode == "hidden" {
                app.click(Id::Show);
            }
            if mode == "locked" {
                app.event(Event::Lock(false));
            }
        }
    }
    app.click(Id::Quit);
    assert!(app.exit);
}
