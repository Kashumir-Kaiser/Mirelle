//! Exercise the real list subclass with client coordinates and mouse capture.
use super::*;

fn row(list: HWND, index: usize) -> RECT {
    let mut r = RECT::default();
    let ok = unsafe { SendMessageW(list, LB_GETITEMRECT, index, (&mut r as *mut RECT) as isize) };
    assert_ne!(ok, LB_ERR as isize);
    r
}

fn pointer(list: HWND, message: u32, y: i32) {
    let point = 8 | ((y as u16 as isize) << 16);
    let buttons = usize::from(message != WM_LBUTTONUP);
    unsafe { SendMessageW(list, message, buttons, point) };
}

fn grab(list: HWND, index: usize) {
    let r = row(list, index);
    pointer(list, WM_LBUTTONDOWN, (r.bottom + r.top) / 2);
    assert_eq!(unsafe { GetCapture() }, list);
}

fn release(app: &mut App, list: HWND, y: i32) {
    pointer(list, WM_MOUSEMOVE, y);
    pointer(list, WM_LBUTTONUP, y);
    assert_ne!(unsafe { GetCapture() }, list);
    pump(app);
}

fn selected(app: &App, index: usize, id: u64) {
    assert_eq!(app.draft.active().selected, index);
    assert_eq!(app.draft.active().selected().unwrap().entry.row, id);
    let list = control(app, Id::Sources);
    assert_eq!(
        unsafe { SendMessageW(list, LB_GETCURSEL, 0, 0) },
        index as isize
    );
}

#[test]
#[ignore = "UX04 requires a disposable interactive desktop"]
fn ux04_pointer_drag_escape_and_duplicate_approval() {
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    app.draft.accept(
        vec![
            pdf(1, "report.pdf", 6),
            pdf(2, "appendix.pdf", 2),
            pdf(3, "cover.pdf", 1),
        ],
        false,
    );
    app.show(Some(Id::Sources));
    pump(&mut app);
    click(&mut app, Id::Merge);
    let list = control(&app, Id::Sources);
    let top = row(list, 0).top + 1;
    let before = app.draft.revision;
    grab(list, 2);
    pointer(list, WM_MOUSEMOVE, top);
    key(&mut app, VK_ESCAPE);
    assert_ne!(unsafe { GetCapture() }, list);
    assert_eq!(app.draft.revision, before);
    assert!(app.show_paper && app.question.is_none());
    grab(list, 2);
    release(&mut app, list, top);
    selected(&app, 0, 3);
    for (n, pages) in [(1, 1), (2, 7), (8, 9)].into_iter().enumerate() {
        assert_eq!(app.draft.active().interval(n), Some(pages));
    }
    let mut duplicate = pdf(4, "cover.pdf", 1);
    duplicate.entry.source = 3;
    app.draft.accept(vec![duplicate], true);
    app.show(Some(Id::Sources));
    pump(&mut app);
    assert_eq!(unsafe { IsWindowEnabled(control(&app, Id::Main)) }, 0);
    click(&mut app, Id::Repeat);
    assert_ne!(unsafe { IsWindowEnabled(control(&app, Id::Main)) }, 0);
    let list = control(&app, Id::Sources);
    grab(list, 3);
    release(&mut app, list, row(list, 1).top + 1);
    selected(&app, 1, 4);
    assert_eq!(app.draft.active().items[0].entry.row, 3);
    assert_eq!(app.draft.active().interval(1), Some((2, 2)));
    assert_eq!(unsafe { IsWindowEnabled(control(&app, Id::Main)) }, 0);
    click(&mut app, Id::Repeat);
    assert_ne!(unsafe { IsWindowEnabled(control(&app, Id::Main)) }, 0);
}

#[test]
#[ignore = "UX04 requires a disposable interactive desktop"]
fn ux04_drag_scroll_uses_the_new_top_row() {
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    app.draft.accept(
        (1..=24)
            .map(|i| pdf(i, &format!("part {i}.pdf"), 1))
            .collect(),
        false,
    );
    app.show(Some(Id::Sources));
    pump(&mut app);
    click(&mut app, Id::Merge);
    let list = control(&app, Id::Sources);
    unsafe {
        SendMessageW(list, LB_SETTOPINDEX, 10, 0);
        assert_eq!(SendMessageW(list, LB_GETTOPINDEX, 0, 0), 10);
    }
    grab(list, 11);
    pointer(list, WM_MOUSEMOVE, -1);
    assert_eq!(unsafe { SendMessageW(list, LB_GETTOPINDEX, 0, 0) }, 9);
    pointer(list, WM_LBUTTONUP, -1);
    pump(&mut app);
    selected(&app, 9, 12);
    assert_eq!(app.draft.active().items[10].entry.row, 10);
    assert_eq!(app.draft.active().interval(9), Some((10, 10)));

    // Move the same occurrence past the visible bottom edge. A pointer
    // far outside the client may advance the viewport one row, but must
    // never put the row at the very end without showing the destination.
    let mut bounds = RECT::default();
    assert_ne!(unsafe { GetClientRect(list, &mut bounds) }, 0);
    let first = unsafe { SendMessageW(list, LB_GETTOPINDEX, 0, 0) } as usize;
    let height = row(list, first).bottom - row(list, first).top;
    let visible = ((bounds.bottom + height / 2) / height) as usize;
    assert!((2..=6).contains(&visible));
    grab(list, 9);
    pointer(list, WM_MOUSEMOVE, bounds.bottom + 900);
    let scrolled = unsafe { SendMessageW(list, LB_GETTOPINDEX, 0, 0) } as usize;
    assert_eq!(scrolled, first + 1);
    pointer(list, WM_LBUTTONUP, bounds.bottom + 900);
    pump(&mut app);
    selected(&app, scrolled + visible - 1, 12);
    let order: Vec<_> = app
        .draft
        .active()
        .items
        .iter()
        .map(|item| item.entry.row)
        .collect();
    let mut expected: Vec<_> = (1..=24).collect();
    expected.remove(11);
    expected.insert(scrolled + visible - 1, 12);
    assert_eq!(order, expected);
}

#[test]
#[ignore = "UX04 requires a disposable interactive desktop"]
fn ux04_keyboard_moves_keep_the_selected_occurrence() {
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    app.draft.accept(
        vec![
            pdf(1, "report.pdf", 6),
            pdf(2, "appendix.pdf", 2),
            pdf(3, "cover.pdf", 1),
        ],
        false,
    );
    app.show(Some(Id::Sources));
    pump(&mut app);
    click(&mut app, Id::Merge);
    let list = control(&app, Id::Sources);
    unsafe {
        SetFocus(list);
        SendMessageW(list, WM_KEYDOWN, VK_END as usize, 0);
        SendMessageW(list, WM_KEYUP, VK_END as usize, 0);
    }
    pump(&mut app);
    selected(&app, 2, 3);
    for _ in 0..16 {
        if app.paper.focused(Id::Up) {
            break;
        }
        key(&mut app, VK_TAB);
    }
    assert!(app.paper.focused(Id::Up));
    key(&mut app, VK_RETURN);
    selected(&app, 1, 3);
    assert!(app.paper.focused(Id::Up));
    key(&mut app, VK_RETURN);
    selected(&app, 0, 3);
    for (n, pages) in [(1, 1), (2, 7), (8, 9)].into_iter().enumerate() {
        assert_eq!(app.draft.active().interval(n), Some(pages));
    }
    assert!(!app.paper.focused(Id::Up));
    assert_ne!(unsafe { IsWindowEnabled(GetFocus()) }, 0);
}

fn band(h: HWND, y: i32, thickness: i32) -> Vec<u32> {
    let mut r = RECT::default();
    let mut colors = Vec::new();
    unsafe {
        assert_ne!(GetClientRect(h, &mut r), 0);
        assert!(y >= 0 && y + thickness <= r.bottom);
        let dc = GetDC(h);
        assert!(!dc.is_null());
        for line in y..y + thickness {
            for x in [2, r.right / 2, r.right - 3] {
                colors.push(GetPixel(dc, x, line));
            }
        }
        ReleaseDC(h, dc);
    }
    assert!(!colors.contains(&CLR_INVALID));
    colors
}

#[test]
#[ignore = "UX04 requires a disposable interactive desktop"]
fn ux04_insertion_line_and_cancellation_at_both_edges() {
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    app.draft.accept(
        (1..=24)
            .map(|i| pdf(i, &format!("part {i}.pdf"), 1))
            .collect(),
        false,
    );
    app.show(Some(Id::Sources));
    pump(&mut app);
    click(&mut app, Id::Merge);
    let revision = app.draft.revision;
    for dpi in [96, 120, 144, 168, 192] {
        app.paper.restyle(dpi, true).unwrap();
        app.refresh(Some(Id::Sources), true);
        pump(&mut app);
        let h = control(&app, Id::Sources);
        let mut r = RECT::default();
        assert_ne!(unsafe { GetClientRect(h, &mut r) }, 0);
        let thickness = ((3 * dpi + 48) / 96) as i32;
        let mut color = None;
        for down in [false, true] {
            unsafe {
                SendMessageW(h, LB_SETTOPINDEX, 10, 0);
            }
            grab(h, 11);
            pointer(h, WM_MOUSEMOVE, if down { r.bottom + 400 } else { -400 });
            let top = unsafe { SendMessageW(h, LB_GETTOPINDEX, 0, 0) } as usize;
            assert_eq!(top, if down { 11 } else { 9 });
            let height = row(h, top).bottom - row(h, top).top;
            let visible = ((r.bottom + height / 2) / height) as usize;
            let y = if down {
                row(h, top + visible).top.min(r.bottom - thickness)
            } else {
                0
            };
            let active = band(h, y, thickness);
            let mark = *color.get_or_insert(active[0]);
            assert!(
                active.iter().all(|&v| v == mark),
                "Incomplete mark at {dpi} DPI, down={down}: {active:?}"
            );
            unsafe {
                if down {
                    SetCapture(app.paper.hwnd);
                    assert_eq!(GetCapture(), app.paper.hwnd);
                    ReleaseCapture();
                } else {
                    SendMessageW(h, WM_CANCELMODE, 0, 0);
                }
                assert_ne!(GetCapture(), h);
                UpdateWindow(h);
            }
            assert_ne!(
                band(h, y, thickness),
                active,
                "Stale line after cancellation"
            );
            pump(&mut app);
            assert_eq!(app.draft.revision, revision);
        }
        grab(h, 11);
        pointer(h, WM_MOUSEMOVE, -1);
        app.paper.restyle(dpi, true).unwrap();
        assert_ne!(unsafe { GetCapture() }, h);
        app.refresh(Some(Id::Sources), true);
        pump(&mut app);
        assert_eq!(app.draft.revision, revision);
    }
}

#[test]
#[ignore = "UX04 requires a disposable interactive desktop"]
fn ux04_edit_during_drag_does_not_move_a_different_file() {
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    app.draft.accept(
        (1..=6)
            .map(|i| pdf(i, &format!("part {i}.pdf"), 1))
            .collect(),
        false,
    );
    app.show(Some(Id::Sources));
    pump(&mut app);
    click(&mut app, Id::Merge);
    app.select(Id::Sources, 0);
    let list = control(&app, Id::Sources);
    grab(list, 1);
    pointer(list, WM_MOUSEMOVE, row(list, 0).top + 1);
    // Delete acts on the current selection. Row indices are now stale.
    key(&mut app, VK_DELETE);
    let before = app.draft.revision;
    let order = |app: &App| {
        app.draft
            .active()
            .items
            .iter()
            .map(|item| item.entry.row)
            .collect::<Vec<_>>()
    };
    let expected = vec![2, 3, 4, 5, 6];
    assert_eq!(order(&app), expected);
    // Simulate a late button-up even if capture already ended.
    pointer(list, WM_LBUTTONUP, 1);
    pump(&mut app);
    assert_eq!(order(&app), expected);
    assert_eq!(app.draft.revision, before);
    assert_ne!(unsafe { GetCapture() }, list);
}
