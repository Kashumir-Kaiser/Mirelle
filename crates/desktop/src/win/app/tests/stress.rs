use super::*;
use std::io::Write;
use windows_sys::Win32::System::{ProcessStatus::*, Threading::*};

// Bracket the wall clock. The thread's accumulated kernel and user time
// excludes time when it is off CPU. It has a coarser resolution than QPC.
pub(super) fn ui_thread_ticks() -> u64 {
    let mut started = FILETIME::default();
    let mut ended = FILETIME::default();
    let mut system = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: the pseudo-handle names the current thread and each output
    // points to its own live FILETIME for the duration of the call.
    let ok = unsafe {
        GetThreadTimes(
            GetCurrentThread(),
            &mut started,
            &mut ended,
            &mut system,
            &mut user,
        )
    };
    assert_ne!(ok, 0);
    let ticks = |v: FILETIME| (u64::from(v.dwHighDateTime) << 32) | u64::from(v.dwLowDateTime);
    ticks(system) + ticks(user)
}

// Use one clock boundary for moving a row, replacement, typing, paste and undo.
// The two parts add up even for fractional microseconds. Formatting and
// writing the records are deliberately outside the measured interval.
pub(super) struct EditTime {
    pub control: u128,
    pub total: u128,
    cpu: u64,
    stages: [u128; 4],
    after_paint: [u128; 3],
    window_us: [u128; 2],
}
impl EditTime {
    pub(super) const DETAILS: &str = concat!(
        "thread_100ns,pre_layout_us,layout_us,widgets_us,paint_us,remaining_us,",
        "poll_us,message_us,event_us,overhead_us,begin_unix_us,end_unix_us"
    );
    pub(super) fn details(&self) -> String {
        let [pre, layout, widgets, paint] = self.stages;
        let rest = self.total - self.control - self.stages.iter().sum::<u128>();
        let [poll, message, event] = self.after_paint;
        // Includes the time to start and finish the measurement and the
        // fractional microseconds omitted from the individual intervals.
        let overhead = rest - poll - message - event;
        let [begin, end] = self.window_us;
        format!(
            "{},{pre},{layout},{widgets},{paint},{rest},{poll},{message},{event},{overhead},{begin},{end}",
            self.cpu
        )
    }
}

pub(super) fn measure_edit(app: &mut App, change: impl FnOnce(&App)) -> EditTime {
    use crate::win::trace::edits;
    // Bracket the monotonic timing from outside it. These test-only stamps
    // let an external sampler locate a pause without changing its score.
    let wall_us = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_micros()
    };
    let begin = wall_us();
    let started = ui_thread_ticks();
    let clock = Instant::now();
    change(app);
    let control = clock.elapsed().as_micros();
    edits::start();
    pump(app);
    let total = clock.elapsed().as_micros();
    let cpu = ui_thread_ticks().checked_sub(started).unwrap();
    let end = wall_us();
    let (stages, after_paint) = edits::finish();
    EditTime {
        control,
        total,
        cpu,
        stages,
        after_paint,
        window_us: [begin, end],
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct Sample {
    gdi: u32,
    user: u32,
    handles: u32,
    commit: usize,
    private_ws: usize,
}

fn counters() -> Sample {
    let mut handles = 0;
    let mut memory = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        ..Default::default()
    };
    // Query this process outside all input timings. Unavailable Wine values
    // remain zero and invalidate a native qualification.
    unsafe {
        let process = GetCurrentProcess();
        GetProcessHandleCount(process, &mut handles);
        K32GetProcessMemoryInfo(
            process,
            (&mut memory as *mut PROCESS_MEMORY_COUNTERS_EX2).cast(),
            memory.cb,
        );
        Sample {
            gdi: GetGuiResources(process, GR_GDIOBJECTS),
            user: GetGuiResources(process, GR_USEROBJECTS),
            handles,
            commit: memory.PrivateUsage,
            private_ws: memory.PrivateWorkingSetSize,
        }
    }
}

fn assert_selection(app: &App, expected: usize) {
    let sheet = app.draft.active();
    assert_eq!(sheet.selected, expected);
    assert_eq!(sheet.selected().unwrap().entry.row, 50);
    let list = control(app, Id::Sources);
    let mut line = [0u16; 1024];
    unsafe {
        assert_eq!(SendMessageW(list, LB_GETCOUNT, 0, 0), 100);
        assert_eq!(SendMessageW(list, LB_GETCURSEL, 0, 0), expected as isize);
        for index in [0, 48, 49, 99] {
            let len = SendMessageW(list, LB_GETTEXTLEN, index, 0);
            assert!(len > 0 && len < line.len() as isize);
            assert_eq!(
                SendMessageW(list, LB_GETTEXT, index, line.as_mut_ptr() as isize),
                len
            );
            let read = String::from_utf16(&line[..len as usize]).unwrap();
            assert!(read.contains(&format!("Chapter {:03}.pdf", sheet.items[index].entry.row)));
        }
    }
}

#[test]
#[ignore = "B05 and B07 on a disposable interactive desktop"]
fn b05_b07_cycles_and_input() {
    let dir = PathBuf::from(crate::win::measurement_output("MIRELLE_UI_STRESS"));
    let native = std::env::var_os("MIRELLE_UI_NATIVE").is_some();
    fs::create_dir_all(&dir).unwrap();
    let mut latency = [Vec::new(), Vec::new(), Vec::new()];
    let mut timing = File::create_new(dir.join("events.csv")).unwrap();
    let mut phases = File::create_new(dir.join("edit.csv")).unwrap();
    let mut resources = File::create_new(dir.join("resources.csv")).unwrap();
    writeln!(timing, "case,iteration,microseconds").unwrap();
    writeln!(
        phases,
        "case,iteration,control_us,dispatch_us,{}",
        EditTime::DETAILS
    )
    .unwrap();
    writeln!(resources, "cycles,gdi,user,handles,commit_bytes,private_ws").unwrap();
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    app.draft.accept(
        (1..=100)
            .map(|n| pdf(n, &format!("Chapter {n:03}.pdf"), 100))
            .collect(),
        false,
    );
    app.show(Some(Id::Sources));
    pump(&mut app);
    click(&mut app, Id::Merge);
    app.select(Id::Sources, 49);
    pump(&mut app);
    for i in 0..=100 {
        let (id, expected) = if i % 2 == 0 {
            (Id::Up, 48)
        } else {
            (Id::Down, 49)
        };
        let hwnd = control(&app, id);
        unsafe {
            SetFocus(hwnd);
        }
        pump(&mut app);
        let event = measure_edit(&mut app, |app| press_key(app, VK_RETURN));
        assert_selection(&app, expected);
        assert!(app.busy.is_none() && app.review.is_none());
        assert_eq!(unsafe { GetFocus() }, hwnd);
        if i > 0 {
            latency[0].push(event.total);
            writeln!(timing, "move,{i},{}", event.total).unwrap();
            writeln!(
                phases,
                "move,{i},{},{},{}",
                event.control,
                event.total - event.control,
                event.details()
            )
            .unwrap();
        }
    }
    app.draft.accept(vec![pdf(1, "book.pdf", 10000)], false);
    app.show(Some(Id::Sources));
    pump(&mut app);
    click(&mut app, Id::Extract);
    let edit = control(&app, Id::Range);
    unsafe {
        SetFocus(edit);
    }
    let good = (1..=1000)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let bad = format!("{good},");
    for i in 0..=100 {
        for (case, value, valid) in [("valid", &good, true), ("invalid", &bad, false)] {
            let value = wide(value);
            let event = measure_edit(&mut app, |_| {
                assert_ne!(unsafe { SetWindowTextW(edit, value.as_ptr()) }, 0);
            });
            assert_eq!(unsafe { GetFocus() }, edit);
            assert_eq!(
                unsafe { IsWindowEnabled(control(&app, Id::Main)) } != 0,
                valid
            );
            if i > 0 {
                latency[if valid { 1 } else { 2 }].push(event.total);
                writeln!(timing, "{case},{i},{}", event.total).unwrap();
                writeln!(
                    phases,
                    "{case},{i},{},{},{}",
                    event.control,
                    event.total - event.control,
                    event.details()
                )
                .unwrap();
            }
        }
    }
    app.draft.accept(vec![], false);
    app.restore();
    pump(&mut app);
    let mut start = Sample::default();
    for cycle in 1..=1050 {
        app.click(Id::Diagnostics);
        pump(&mut app);
        assert!(app.show_paper && app.diagnostics);
        app.click(Id::Close);
        pump(&mut app);
        assert!(!app.show_paper && !app.diagnostics);
        if cycle % 50 != 0 {
            continue;
        }
        let s = counters();
        if cycle == 50 {
            start = s;
        }
        writeln!(
            resources,
            "{},{},{},{},{},{}",
            cycle - 50,
            s.gdi,
            s.user,
            s.handles,
            s.commit,
            s.private_ws
        )
        .unwrap();
        if cycle == 1050 {
            println!("After warmup {start:?}. After 1000 cycles {s:?}.");
            if native {
                for sample in [start, s] {
                    assert!(
                        sample.gdi > 0
                            && sample.user > 0
                            && sample.handles > 0
                            && sample.private_ws > 0
                            && sample.commit > 0
                    );
                }
                assert!(
                    s.gdi <= start.gdi + 2
                        && s.user <= start.user + 2
                        && s.handles <= start.handles + 2
                );
                assert!(s.commit <= start.commit + (2 << 20));
            }
        }
    }
    for (case, mut times) in ["move", "valid", "invalid"].into_iter().zip(latency) {
        times.sort_unstable();
        assert_eq!(times.len(), 100);
        println!("B05 {case} p95 {} us, max {} us", times[94], times[99]);
        if native {
            assert!(
                times[94] <= 50_000 && times[99] <= 100_000,
                "B05 {case} exceeded"
            );
        }
    }
    app.click(Id::Quit);
    assert!(app.exit);
}

/// Additional B05 series. Drive the same EDIT and event loop with character
/// messages. Keep the cost of replacing a complete range in the other test.
#[test]
#[ignore = "B05 native character editing on a disposable interactive desktop"]
fn b05_keyboard_range_sizes() {
    use windows_sys::Win32::UI::Controls::{EM_GETSEL, EM_SCROLLCARET, EM_SETSEL};
    let dir = PathBuf::from(crate::win::measurement_output("MIRELLE_UI_KEYS"));
    let native = std::env::var_os("MIRELLE_UI_NATIVE").is_some();
    fs::create_dir_all(&dir).unwrap();
    let mut file = File::create_new(dir.join("keys.csv")).unwrap();
    writeln!(
        file,
        "spans,characters,key,iteration,control_us,dispatch_us,total_us,{}",
        EditTime::DETAILS
    )
    .unwrap();
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    app.draft.accept(vec![pdf(1, "book.pdf", 10000)], false);
    app.show(Some(Id::Sources));
    pump(&mut app);
    click(&mut app, Id::Extract);
    let edit = control(&app, Id::Range);
    let mut exceeded = false;
    unsafe {
        SetFocus(edit);
    }
    for spans in [1, 10, 100, 500, 1000] {
        let valid = (1..=spans)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let invalid = format!("{valid},");
        unsafe {
            assert_ne!(SetWindowTextW(edit, wide(&valid).as_ptr()), 0);
            let end = GetWindowTextLengthW(edit) as usize;
            assert!(end >= valid.len());
            SendMessageW(edit, EM_SETSEL, end, end as isize);
            SendMessageW(edit, EM_SCROLLCARET, 0, 0);
        }
        pump(&mut app);
        let mut measured = [Vec::new(), Vec::new()];
        for i in 0..=100 {
            for (k, (key, text, enabled)) in [(b',', &invalid, false), (8u8, &valid, true)]
                .into_iter()
                .enumerate()
            {
                // One printable character or Backspace at the current caret.
                let time = measure_edit(&mut app, |_| unsafe {
                    SendMessageW(edit, WM_CHAR, key as usize, 1);
                });
                assert_eq!(unsafe { GetFocus() }, edit);
                assert_eq!(&app.draft.active().extract, text);
                assert_eq!(
                    unsafe { IsWindowEnabled(control(&app, Id::Main)) } != 0,
                    enabled
                );
                let selection = unsafe { SendMessageW(edit, EM_GETSEL, 0, 0) } as usize;
                let end = unsafe { GetWindowTextLengthW(edit) } as usize;
                assert!(end >= text.len());
                assert_eq!((selection & 0xffff, selection >> 16), (end, end));
                assert!(app.busy.is_none() && app.review.is_none());
                if i != 0 {
                    let event = ["comma", "backspace"][k];
                    measured[k].push(time.total);
                    writeln!(
                        file,
                        "{spans},{},{event},{i},{},{},{},{}",
                        text.len(),
                        time.control,
                        time.total - time.control,
                        time.total,
                        time.details()
                    )
                    .unwrap();
                }
            }
        }
        for (operation, mut times) in ["comma", "backspace"].into_iter().zip(measured) {
            times.sort_unstable();
            assert_eq!(times.len(), 100);
            println!(
                "B05 {spans} spans, {operation} p95 {} us, max {} us",
                times[94], times[99]
            );
            exceeded |= times[94] > 50_000 || times[99] > 100_000;
        }
    }
    app.draft.accept(vec![], false);
    app.restore();
    pump(&mut app);
    app.click(Id::Quit);
    assert!(app.exit);
    assert!(!native || !exceeded, "B05 keyboard latency exceeded");
}
