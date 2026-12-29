use super::*;
const TBM_GETPOS: u32 = WM_USER;

#[derive(Clone, Copy)]
struct Drag {
    h: HWND,
    from: usize,
    start: POINT,
    mark: Option<usize>,
}
thread_local! {static DRAG:Cell<Option<Drag>>=const{Cell::new(None)};}

pub(super) fn abort_drag() -> bool {
    if let Some(d) = DRAG.take() {
        unsafe {
            if GetCapture() == d.h {
                ReleaseCapture();
            }
            InvalidateRect(d.h, null(), 0);
        }
        return true;
    }
    false
}

fn paint_mark(h: HWND, index: usize) {
    unsafe {
        let last = SendMessageW(h, LB_GETCOUNT, 0, 0).max(0) as usize;
        if last == 0 {
            return;
        }
        let mut item = RECT::default();
        let i = index.min(last - 1);
        if SendMessageW(h, LB_GETITEMRECT, i, (&mut item as *mut RECT) as isize) == LB_ERR as isize
        {
            return;
        }
        let mut client = RECT::default();
        if GetClientRect(h, &mut client) == 0 || client.bottom <= 0 {
            return;
        }
        // The slot following the last visible row can be just outside the
        // client area. Keep the whole line visible, including at high DPI.
        let height = dip(3, STYLE.get().dpi).clamp(1, client.bottom);
        let edge = if index == last { item.bottom } else { item.top };
        let y = edge.clamp(0, client.bottom - height);
        let dc = GetDC(h);
        let bar = rect(0, y, client.right, height);
        let brush = CreateSolidBrush(STYLE.get().error);
        FillRect(dc, &bar, brush);
        DeleteObject(brush);
        ReleaseDC(h, dc);
    }
}

unsafe extern "system" fn subclass(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    // The captured indices belong to the rows present at button-down.
    // A keyboard edit can replace those rows in the same HWND before
    // button-up, even turning off reorder on the surviving list.
    if DRAG.get().is_some_and(|d| d.h == h)
        && (matches!(
            m,
            WM_NCDESTROY
                | WM_CAPTURECHANGED
                | WM_CANCELMODE
                | WM_KILLFOCUS
                | LB_RESETCONTENT
                | LB_ADDSTRING
                | LB_INSERTSTRING
                | LB_DELETESTRING
        ) || (m == WM_ENABLE && w == 0))
    {
        abort_drag();
    }
    if m == WM_NCDESTROY {
        unsafe {
            RemoveWindowSubclass(h, Some(subclass), 1);
        }
    }
    if matches!(m, WM_SETTEXT | WM_PASTE | WM_CHAR)
        && info(h).is_some_and(|c| c.id == Some(Id::Range))
        && let Some(result) = unsafe { ranges::message(h, m, w, l) }
    {
        return result;
    }
    if m == WM_SETFOCUS
        && !UPDATING.get()
        && let Some(id) = info(h).and_then(|c| c.id)
    {
        emit(Event::Focus(id));
    }
    if info(h).is_some_and(|c| matches!(&c.kind,Kind::List(list, _) if list.reorder)) {
        match m {
            WM_LBUTTONDOWN => {
                let pos = unsafe { SendMessageW(h, LB_ITEMFROMPOINT, 0, l) };
                if pos >> 16 == 0 {
                    let index = (pos & 65535) as usize;
                    unsafe {
                        SetFocus(h);
                        SetCapture(h);
                        if GetCapture() != h {
                            return 0;
                        }
                    }
                    DRAG.set(Some(Drag {
                        h,
                        from: index,
                        start: point(l as usize),
                        mark: None,
                    }));
                    return 0;
                }
            }
            WM_MOUSEMOVE if DRAG.get().is_some_and(|d| d.h == h) => {
                let Some(mut d) = DRAG.get() else { return 0 };
                let pt = point(l as usize);
                if d.mark.is_none() && (pt.y - d.start.y).abs() < dip(4, STYLE.get().dpi) {
                    return 0;
                }
                let mut rc = RECT::default();
                unsafe {
                    GetClientRect(h, &mut rc);
                }
                let count = unsafe { SendMessageW(h, LB_GETCOUNT, 0, 0) }.max(0) as usize;
                let mut top = unsafe { SendMessageW(h, LB_GETTOPINDEX, 0, 0) }.max(0) as usize;
                let prior = top;
                if pt.y < 0 || pt.y >= rc.bottom {
                    let next = if pt.y < 0 {
                        top.saturating_sub(1)
                    } else {
                        (top + 1).min(count.saturating_sub(1))
                    };
                    unsafe {
                        SendMessageW(h, LB_SETTOPINDEX, next, 0);
                        // Windows can clamp the request near the end.
                        top = SendMessageW(h, LB_GETTOPINDEX, 0, 0).max(0) as usize;
                    }
                }
                // Captured pointer coordinates can be far outside the list.
                // The destination must match the line in the new viewport.
                let row = STYLE.get().row.max(1);
                let y = pt.y.clamp(0, rc.bottom.max(0));
                let index = (top + ((y + row / 2) / row) as usize).min(count);
                if d.mark != Some(index) || top != prior {
                    d.mark = Some(index);
                    DRAG.set(Some(d));
                    unsafe {
                        InvalidateRect(h, null(), 0);
                        UpdateWindow(h);
                    }
                }
                return 0;
            }
            WM_LBUTTONUP if DRAG.get().is_some_and(|d| d.h == h) => {
                if let Some(d) = DRAG.take() {
                    unsafe {
                        ReleaseCapture();
                        InvalidateRect(h, null(), 0);
                    }
                    let to = d
                        .mark
                        .map_or(d.from, |slot| if slot > d.from { slot - 1 } else { slot });
                    if to != d.from {
                        emit(Event::Reorder(d.from, to));
                    } else {
                        emit(Event::Select(Id::Sources, d.from));
                    }
                }
                return 0;
            }
            WM_PAINT if DRAG.get().is_some_and(|d| d.h == h) => {
                let result = unsafe { DefSubclassProc(h, m, w, l) };
                if let Some(at) = DRAG.get().and_then(|d| d.mark) {
                    paint_mark(h, at)
                }
                return result;
            }
            _ => {}
        }
    }
    unsafe { DefSubclassProc(h, m, w, l) }
}

pub(super) fn attach(h: HWND) -> bool {
    unsafe { SetWindowSubclass(h, Some(subclass), 1, 0) != 0 }
}

fn command(h: HWND, notification: u32) {
    if UPDATING.get() {
        return;
    }
    let Some(c) = info(h) else { return };
    let Some(id) = c.id else { return };
    match &c.kind {
        Kind::Button(_) | Kind::Check(_) | Kind::Picture(_) if notification == BN_CLICKED => {
            emit(Event::Click(id));
        }
        Kind::List(..) if notification == LBN_SELCHANGE => {
            let index = unsafe { SendMessageW(h, LB_GETCURSEL, 0, 0) };
            if index >= 0 {
                emit(Event::Select(id, index as usize))
            }
        }
        Kind::Edit(_) if notification == EN_CHANGE => {
            emit(Event::Input(id, ranges::text(h, Some(id))));
        }
        _ => {}
    }
}

pub(super) unsafe extern "system" fn paper_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_COMMAND => {
            command(l as HWND, (w >> 16) as u32);
            return 0;
        }
        WM_HSCROLL
            if l != 0
                && !UPDATING.get()
                && info(l as HWND).is_some_and(|c| c.id == Some(Id::Slider)) =>
        {
            let n = unsafe { SendMessageW(l as HWND, TBM_GETPOS, 0, 0) };
            emit(Event::Input(Id::Slider, n.clamp(1, 100).to_string()));
            return 0;
        }
        WM_VSCROLL if l == 0 => {
            let mut s = SCROLLINFO {
                cbSize: size_of::<SCROLLINFO>() as u32,
                fMask: SIF_ALL,
                ..Default::default()
            };
            unsafe {
                GetScrollInfo(h, SB_VERT, &mut s);
            }
            let line = STYLE.get().row;
            let d = match (w & 65535) as i32 {
                SB_LINEUP => -line,
                SB_LINEDOWN => line,
                SB_PAGEUP => -(s.nPage as i32),
                SB_PAGEDOWN => s.nPage as i32,
                SB_THUMBTRACK | SB_THUMBPOSITION => s.nTrackPos - s.nPos,
                SB_TOP => -s.nPos,
                SB_BOTTOM => s.nMax - s.nPos,
                _ => 0,
            };
            if d != 0 {
                emit(Event::Scroll(d));
            }
            return 0;
        }
        WM_MOUSEWHEEL => {
            let dir = (w >> 16) as i16 as i32;
            if dir != 0 {
                emit(Event::Scroll(-dir.signum() * STYLE.get().row * 2));
            }
            return 0;
        }
        WM_CLOSE => {
            emit(Event::Escape);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            drawing::paint(h);
            return 0;
        }
        WM_DRAWITEM if l != 0 => {
            // DRAWITEMSTRUCT and MEASUREITEMSTRUCT are borrowed only for the
            // synchronous system message. They are not queued as pointers.
            drawing::owner_draw(unsafe { &*(l as *const DRAWITEMSTRUCT) });
            return 1;
        }
        WM_MEASUREITEM if l != 0 => {
            unsafe {
                (*(l as *mut MEASUREITEMSTRUCT)).itemHeight = STYLE.get().row as u32;
            }
            return 1;
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            if let Some(brush) = drawing::color(w as HDC, l as HWND) {
                return brush;
            }
        }
        _ => {}
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

pub(super) fn key(p: &Paper, msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN {
        return false;
    }
    let key = msg.wParam as u16;
    if key == VK_ESCAPE {
        if !abort_drag() {
            emit(Event::Escape);
        }
        return true;
    }
    let focused = unsafe { GetFocus() };
    let control = info(focused);
    if key == VK_TAB {
        let reverse = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
        p.tab(reverse);
        return true;
    }
    let Some(c) = control else { return false };
    if key == VK_RETURN {
        if msg.lParam & (1 << 30) != 0 {
            return true;
        }
        match c.kind {
            Kind::Button(_) | Kind::Check(_) | Kind::Picture(_) => unsafe {
                SendMessageW(focused, BM_CLICK, 0, 0);
            },
            Kind::Edit(_) if c.id == Some(Id::Cut) => emit(Event::Click(Id::AddCut)),
            Kind::Edit(_) => emit(Event::Click(c.id.unwrap())),
            _ => {}
        }
        return true;
    }
    if c.id == Some(Id::Image) {
        let z = match key {
            VK_LEFT => Change::Pan(-1, 0),
            VK_RIGHT => Change::Pan(1, 0),
            VK_UP => Change::Pan(0, -1),
            VK_DOWN => Change::Pan(0, 1),
            VK_ADD | VK_OEM_PLUS => Change::Closer,
            VK_SUBTRACT | VK_OEM_MINUS => Change::Further,
            _ => return false,
        };
        emit(Event::Zoom(z));
        return true;
    }
    if key == VK_DELETE && matches!(c.id, Some(Id::Sources | Id::Cuts)) {
        emit(Event::Click(if c.id == Some(Id::Sources) {
            Id::Remove
        } else {
            Id::RemoveCut
        }));
        return true;
    }
    false
}
