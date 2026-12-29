//! Drive the actual EDIT. Never use a personal clipboard for synthetic tests.
mod pair;

use super::*;
use std::io::Write;
use windows_sys::Win32::UI::Controls::{
    EM_CANUNDO, EM_GETLINECOUNT, EM_GETSEL, EM_REPLACESEL, EM_SETSEL,
};

fn list(n: usize) -> String {
    (1..=n).map(|p| p.to_string()).collect::<Vec<_>>().join(",")
}

fn begin(app: &mut App) -> HWND {
    app.draft.accept(vec![pdf(1, "Pages.pdf", 10000)], false);
    app.show(Some(Id::Sources));
    pump(app);
    click(app, Id::Extract);
    let h = control(app, Id::Range);
    unsafe { SetFocus(h) };
    h
}

fn set(app: &mut App, h: HWND, s: &str, valid: bool) {
    assert_ne!(unsafe { SetWindowTextW(h, wide(s).as_ptr()) }, 0);
    pump(app);
    assert_eq!(unsafe { GetFocus() }, h);
    assert_eq!(control(app, Id::Range), h);
    assert_eq!(
        unsafe { IsWindowEnabled(control(app, Id::Main)) } != 0,
        valid
    );
    if valid {
        assert_eq!(&app.draft.active().extract, s);
    }
}

fn physical(h: HWND) -> Vec<u16> {
    let n = unsafe { GetWindowTextLengthW(h) };
    assert!((0..=crate::range_field::CAP as i32).contains(&n));
    let mut s = vec![0; n as usize + 1];
    assert_eq!(unsafe { GetWindowTextW(h, s.as_mut_ptr(), n + 1) }, n);
    s.pop();
    s
}

fn selected(h: HWND) -> String {
    let r = unsafe { SendMessageW(h, EM_GETSEL, 0, 0) } as usize;
    String::from_utf16(&physical(h)[r & 0xffff..r >> 16]).unwrap()
}

#[test]
#[ignore = "B05 and UX06. Stable editing targets on an interactive test desktop"]
fn b05_extraction_keeps_footer_targets_still() {
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    begin(&mut app);
    let targets = |app: &App| {
        [Id::Range, Id::Back, Id::Discard, Id::Main].map(|id| {
            let mut bounds = RECT::default();
            let handle = control(app, id);
            assert_ne!(unsafe { GetWindowRect(handle, &mut bounds) }, 0);
            (
                handle,
                [bounds.left, bounds.top, bounds.right, bounds.bottom],
            )
        })
    };
    for dpi in [96, 120, 144, 168, 192, 96] {
        app.paper.restyle(dpi, true).unwrap();
        app.refresh(Some(Id::Range), true);
        pump(&mut app);
        let edit = control(&app, Id::Range);
        set(&mut app, edit, "1", true);
        let initial = targets(&app);
        for (input, expected) in [
            ("1,", "Extract pages"),
            ("1-10", "Extract 10 pages"),
            ("1-1000", "Extract 1000 pages"),
            ("1-10000", "Extract 10000 pages"),
            ("", "Extract pages"),
            ("1", "Extract 1 page"),
        ] {
            set(&mut app, edit, input, expected != "Extract pages");
            assert_eq!(targets(&app), initial, "{dpi} DPI, {input}");
            let action = control(&app, Id::Main);
            assert_eq!(String::from_utf16(&physical(action)).unwrap(), expected);
        }
    }
    app.draft.accept(vec![], false);
    app.click(Id::Quit);
    assert!(app.exit);
}

#[test]
#[ignore = "B05. Check the settled action against a clean repaint on a test desktop"]
fn b05_extraction_action_paint_matches_approval() {
    use crate::win::trace::observations::action_paints;
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    begin(&mut app);
    app.paper.restyle(96, true).unwrap();
    app.refresh(Some(Id::Range), true);
    pump(&mut app);
    let edit = control(&app, Id::Range);
    set(&mut app, edit, "1", true);
    let action = control(&app, Id::Main);
    let pixels = |app: &App| {
        let mut bounds = RECT::default();
        let mut at = POINT::default();
        unsafe {
            assert_ne!(GetClientRect(action, &mut bounds), 0);
            assert_ne!(ClientToScreen(action, &mut at), 0);
            assert_ne!(ScreenToClient(app.paper.hwnd, &mut at), 0);
        }
        let (view, data) = frame(app);
        assert!(at.x >= 0 && at.x + bounds.right <= view.right);
        assert!(at.y >= 0 && at.y + bounds.bottom <= view.bottom);
        let mut out = vec![];
        for y in at.y..at.y + bounds.bottom {
            let start = ((y * view.right + at.x) * 4) as usize;
            out.extend_from_slice(&data[start..start + 4 * bounds.right as usize]);
        }
        out
    };
    let mut draws = 0;
    let mut stale = 0;
    let mut previous = pixels(&app);
    for input in ["1,", "1", "1-10", "1-", "1-10000", "", "1"] {
        action_paints();
        set(&mut app, edit, input, !matches!(input, "" | "1," | "1-"));
        let (n, mismatch) = action_paints();
        draws += n;
        stale += mismatch;
        let actual = pixels(&app);
        assert!(previous != actual, "The action did not change");
        unsafe {
            assert_ne!(
                RedrawWindow(
                    action,
                    null(),
                    null_mut(),
                    RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW
                ),
                0
            );
        }
        let clean = pixels(&app);
        let different = actual.iter().zip(&clean).filter(|(a, b)| a != b).count();
        assert_eq!(different, 0, "Stale action pixels after an edit");
        previous = actual;
    }
    println!("B05 seven updates, {draws} action paints, {stale} enabled-state mismatches");
    assert_eq!(stale, 0);
    app.draft.accept(vec![], false);
    app.click(Id::Quit);
    assert!(app.exit);
}

#[test]
#[ignore = "UX06. Native soft continuations, invalid fields, selection and recovery"]
fn ux06_wrapped_ranges_preserve_error_offsets_and_cannot_merge_digits() {
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    let h = begin(&mut app);
    let good = list(1000);
    set(&mut app, h, &good, true);
    assert!(unsafe { SendMessageW(h, EM_GETLINECOUNT, 0, 0) } > 5);
    for (n, invalid) in [(1, "0"), (36, "abc"), (513, "7-6"), (1000, "20000")] {
        let data = (1..=1000)
            .map(|i| {
                if i == n {
                    invalid.into()
                } else {
                    i.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(",");
        set(&mut app, h, &data, false);
        assert_eq!(app.draft.active().extract, data);
        key(&mut app, VK_RETURN);
        assert_eq!(selected(h), invalid);
        if n == 513 {
            capture(&app, "05b-range");
        }
        unsafe {
            SendMessageW(h, EM_REPLACESEL, 1, wide(&n.to_string()).as_ptr() as isize);
        }
        pump(&mut app);
        assert_eq!(app.draft.active().extract, good);
        assert_ne!(unsafe { IsWindowEnabled(control(&app, Id::Main)) }, 0);
    }
    let visual = physical(h);
    if let Some(pos) = visual.windows(4).position(|p| p == [44, 13, 13, 10]) {
        // Delete just the comma. The resulting bare break must not be
        // ignored: joining e.g. "14" and "15" would silently request 1415.
        unsafe {
            SendMessageW(h, EM_SETSEL, pos, (pos + 1) as isize);
            SendMessageW(h, WM_CLEAR, 0, 0);
        }
        pump(&mut app);
        assert_eq!(unsafe { IsWindowEnabled(control(&app, Id::Main)) }, 0);
        unsafe { SendMessageW(h, WM_UNDO, 0, 0) };
        pump(&mut app);
        assert_eq!(app.draft.active().extract, good);
        unsafe {
            SendMessageW(h, EM_SETSEL, pos + 1, (pos + 1) as isize);
            SendMessageW(h, WM_CHAR, b'0' as usize, 1);
        }
        pump(&mut app);
        let mut expected = good.clone();
        expected.insert(pos + 1, '0');
        assert_eq!(app.draft.active().extract, expected);
    }
    for s in ["1,\n2", "1,\r\n2", "11\r\r\n12", "1,,2", "2,", "1-2,０"] {
        set(&mut app, h, s, false);
    }
    let full = format!("{good:<4096}");
    set(&mut app, h, &full, true);
    set(&mut app, h, &format!("{full} "), false);
    set(&mut app, h, &format!("{full}{}", " ".repeat(9000)), false);
    set(&mut app, h, &good, true);
    click(&mut app, Id::Back);
    click(&mut app, Id::Extract);
    assert_eq!(app.draft.active().extract, good);
    assert_ne!(unsafe { IsWindowEnabled(control(&app, Id::Main)) }, 0);
    assert!(app.busy.is_none() && app.review.is_none());
}

// Use a native, independent EDIT as the source. This exercises the system
// clipboard protocol and the Paste handler for a real one-line page string.
fn copy_one_line(app: &App, value: &str) {
    unsafe {
        let h = CreateWindowExW(
            0,
            w!("EDIT"),
            wide(value).as_ptr(),
            WS_CHILD | ES_AUTOHSCROLL as u32,
            0,
            0,
            300,
            40,
            app.paper.hwnd,
            null_mut(),
            super::super::super::module(),
            null(),
        );
        assert!(!h.is_null());
        SendMessageW(h, EM_SETSEL, 0, -1);
        SendMessageW(h, WM_COPY, 0, 0);
        assert_ne!(DestroyWindow(h), 0);
    }
}

#[test]
#[ignore = "B05. Requires a dedicated throwaway desktop and clipboard"]
fn b05_private_clipboard_paste_undo_and_approval() {
    let folder = PathBuf::from(crate::win::measurement_output("MIRELLE_PASTE_TEST"));
    fs::create_dir_all(&folder).unwrap();
    let mut output = File::create_new(folder.join("paste.csv")).unwrap();
    use super::stress::{EditTime, measure_edit};
    let undo_fields = EditTime::DETAILS.replace(',', ",undo_");
    writeln!(
        output,
        "iteration,spans,paste_us,settled_us,undo_us,{},undo_control_us,undo_{undo_fields}",
        EditTime::DETAILS
    )
    .unwrap();
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    let h = begin(&mut app);
    let original = "8-9,1";
    let good = list(1000);
    copy_one_line(&app, &good);
    for i in 0..=100 {
        set(&mut app, h, original, true);
        unsafe { SendMessageW(h, EM_SETSEL, 0, -1) };
        let paste = measure_edit(&mut app, |_| unsafe {
            SendMessageW(h, WM_PASTE, 0, 0);
        });
        assert_eq!(app.draft.active().extract, good);
        assert_eq!(unsafe { GetFocus() }, h);
        assert_ne!(unsafe { IsWindowEnabled(control(&app, Id::Main)) }, 0);
        assert_ne!(unsafe { SendMessageW(h, EM_CANUNDO, 0, 0) }, 0);
        assert!(selected(h).is_empty());
        let end = physical(h).len();
        assert_eq!(
            unsafe { SendMessageW(h, EM_GETSEL, 0, 0) } as usize,
            end | (end << 16)
        );
        let undo = measure_edit(&mut app, |_| unsafe {
            SendMessageW(h, WM_UNDO, 0, 0);
        });
        assert_eq!(app.draft.active().extract, original);
        assert_eq!(unsafe { GetFocus() }, h);
        writeln!(
            output,
            "{i},1000,{},{},{},{},{},{}",
            paste.control,
            paste.total,
            undo.total,
            paste.details(),
            undo.control,
            undo.details()
        )
        .unwrap();
    }
    set(&mut app, h, &good, true);
    unsafe {
        SendMessageW(h, EM_SETSEL, 0, -1);
        SendMessageW(h, WM_COPY, 0, 0);
    }
    set(&mut app, h, original, true);
    unsafe {
        SendMessageW(h, EM_SETSEL, 0, -1);
        SendMessageW(h, WM_PASTE, 0, 0);
    }
    pump(&mut app);
    assert_eq!(app.draft.active().extract, good);
    // The keyboard Paste command goes through the same native field. The
    // control retains the selected occurrence across one Undo.
    set(&mut app, h, original, true);
    unsafe {
        SendMessageW(h, EM_SETSEL, 0, -1);
        SendMessageW(h, WM_CHAR, 22, 1);
    }
    pump(&mut app);
    assert_eq!(app.draft.active().extract, good);
    unsafe { SendMessageW(h, WM_UNDO, 0, 0) };
    pump(&mut app);
    assert_eq!(app.draft.active().extract, original);
    for input in [
        format!("{good},"),
        format!("{good:<4097}"),
        format!("{good:<8192}"),
    ] {
        copy_one_line(&app, &input);
        unsafe {
            SendMessageW(h, EM_SETSEL, 0, -1);
            SendMessageW(h, WM_PASTE, 0, 0);
        }
        pump(&mut app);
        assert_eq!(unsafe { IsWindowEnabled(control(&app, Id::Main)) }, 0);
        assert!(app.busy.is_none() && app.review.is_none());
    }
}
