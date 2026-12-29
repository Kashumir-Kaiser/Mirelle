//! Compare the real 1,000-span field with a native EDIT in the same window.
//! Measure both complete operations. Never subtract baseline time from B05.
use super::super::stress::ui_thread_ticks;
use super::*;
use windows_sys::Win32::UI::Controls::*;

struct Plain {
    host: HWND,
    edit: HWND,
}
impl Drop for Plain {
    fn drop(&mut self) {
        // Destroying the container also destroys its child field.
        unsafe { DestroyWindow(self.host) };
    }
}

impl Plain {
    fn new(reference: HWND) -> Self {
        // A separate built-in parent receives all EDIT notifications. Keep
        // the size, styles, font, margins, wrapping and screen position equal.
        unsafe {
            let mut r = RECT::default();
            assert_ne!(GetWindowRect(reference, &mut r), 0);
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let parent = GetParent(reference);
            let mut p = POINT {
                x: r.left,
                y: r.top,
            };
            MapWindowPoints(null_mut(), parent, &mut p, 1);
            let host = CreateWindowExW(
                0,
                w!("STATIC"),
                null(),
                WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                p.x,
                p.y,
                w,
                h,
                parent,
                null_mut(),
                crate::win::module(),
                null(),
            );
            assert!(!host.is_null());
            let edit = CreateWindowExW(
                GetWindowLongW(reference, GWL_EXSTYLE) as u32,
                w!("EDIT"),
                null(),
                GetWindowLongW(reference, GWL_STYLE) as u32,
                0,
                0,
                w,
                h,
                host,
                null_mut(),
                crate::win::module(),
                null(),
            );
            assert!(!edit.is_null());
            let read = |msg| SendMessageW(reference, msg, 0, 0);
            SendMessageW(edit, WM_SETFONT, read(WM_GETFONT) as usize, 0);
            SendMessageW(edit, EM_SETLIMITTEXT, read(EM_GETLIMITTEXT) as usize, 0);
            SendMessageW(
                edit,
                EM_SETMARGINS,
                (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                read(EM_GETMARGINS),
            );
            SendMessageW(edit, EM_SETWORDBREAKPROC, 0, read(EM_GETWORDBREAKPROC));
            for msg in [
                WM_GETFONT,
                EM_GETLIMITTEXT,
                EM_GETMARGINS,
                EM_GETWORDBREAKPROC,
            ] {
                assert_eq!(SendMessageW(edit, msg, 0, 0), read(msg));
            }
            let mut actual = RECT::default();
            assert_ne!(GetWindowRect(edit, &mut actual), 0);
            assert_eq!(
                [actual.left, actual.top, actual.right, actual.bottom],
                [r.left, r.top, r.right, r.bottom]
            );
            Self { host, edit }
        }
    }
    fn prepare(&self, app: &mut App, real: HWND, plain: bool) -> HWND {
        unsafe {
            ShowWindow(self.host, SW_HIDE);
            SetFocus(real);
            set(app, real, ORIGINAL, true);
            let h = if plain {
                assert_ne!(
                    SetWindowPos(
                        self.host,
                        HWND_TOP,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOACTIVATE
                    ),
                    0
                );
                SetFocus(self.edit);
                assert_ne!(SetWindowTextW(self.edit, wide(ORIGINAL).as_ptr()), 0);
                self.edit
            } else {
                real
            };
            SendMessageW(h, EM_SETSEL, 0, -1);
            pump(app);
            assert_ne!(IsWindowVisible(h), 0);
            assert_eq!(GetFocus(), h);
            assert_eq!(selected(h), ORIGINAL);
            h
        }
    }
}

const ORIGINAL: &str = "8-9,1";

// Counterbalance which field goes first. The audit repeats this permutation.
fn order(mut seed: u64) -> [bool; 101] {
    let mut order = std::array::from_fn(|i| i % 2 == 0);
    for i in (2..=100).rev() {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        order.swap(i, 1 + (seed >> 32) as usize % i);
    }
    order
}

#[test]
#[ignore = "B05. Paired field comparison on a disposable desktop"]
fn b05_standalone_field() {
    let folder = PathBuf::from(crate::win::measurement_output("MIRELLE_FIELD_PAIR"));
    assert_eq!(
        std::env::var("MIRELLE_DISPOSABLE_DESKTOP").as_deref(),
        Ok("1")
    );
    let session: u64 = folder
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((1..=3).contains(&session));
    fs::create_dir_all(&folder).unwrap();
    let mut out = File::create_new(folder.join("fields.csv")).unwrap();
    writeln!(out,"iteration,operation,rank,field,control_us,settled_us,thread_100ns,lines,units,begin_unix_us,end_unix_us").unwrap();
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    let real = begin(&mut app);
    pump(&mut app);
    let standalone = Plain::new(real);
    let good = list(1000);
    let logical = wide(&good);
    let visible = crate::range_field::display(&logical[..logical.len() - 1]);
    let expected = &visible[..visible.len() - 1];
    copy_one_line(&app, &good);
    let mut line_count = None;
    let now = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_micros()
    };
    for (action, operation) in ["replace", "paste"].into_iter().enumerate() {
        let paste = action == 1;
        for (i, first) in order(41 + session * 2 + action as u64)
            .into_iter()
            .enumerate()
        {
            for (rank, plain) in [first, !first].into_iter().enumerate() {
                let h = standalone.prepare(&mut app, real, plain);
                let field = if plain { "plain" } else { "app" };
                let payload = if plain { &visible } else { &logical };
                let begin = now();
                let ticks = ui_thread_ticks();
                let start = Instant::now();
                // The plain EDIT gets the exact preformatted UTF-16 the
                // application passes to Windows, without clipboard access.
                unsafe {
                    if !paste {
                        assert_ne!(SetWindowTextW(h, payload.as_ptr()), 0);
                    } else if plain {
                        SendMessageW(h, EM_REPLACESEL, 1, payload.as_ptr() as isize);
                    } else {
                        SendMessageW(h, WM_PASTE, 0, 0);
                    }
                }
                let call = start.elapsed().as_micros();
                pump(&mut app);
                let total = start.elapsed().as_micros();
                let cpu = ui_thread_ticks().checked_sub(ticks).unwrap();
                let end = now();
                assert_eq!(physical(h), expected);
                let lines = unsafe { SendMessageW(h, EM_GETLINECOUNT, 0, 0) };
                assert!(lines > 1);
                assert_eq!(*line_count.get_or_insert(lines), lines);
                assert_eq!(
                    app.draft.active().extract,
                    if plain { ORIGINAL } else { &good }
                );
                assert_eq!(unsafe { GetFocus() }, h);
                assert_ne!(unsafe { IsWindowEnabled(control(&app, Id::Main)) }, 0);
                if paste {
                    unsafe {
                        assert_ne!(SendMessageW(h, EM_CANUNDO, 0, 0), 0);
                        SendMessageW(h, WM_UNDO, 0, 0);
                    }
                    pump(&mut app);
                    assert_eq!(String::from_utf16(&physical(h)).unwrap(), ORIGINAL);
                    assert_eq!(app.draft.active().extract, ORIGINAL);
                }
                writeln!(
                    out,
                    "{i},{operation},{rank},{field},{call},{total},{cpu},{lines},{},{begin},{end}",
                    expected.len()
                )
                .unwrap();
            }
        }
    }
    drop(standalone);
    app.draft.accept(vec![], false);
    app.click(Id::Quit);
    assert!(app.exit);
}
