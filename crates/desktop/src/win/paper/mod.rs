mod drawing;
mod input;
mod layout;
mod ranges;

use super::{Event, PAPER_CLASS, emit, module, point, register, set_top, wide};
use crate::{
    panel::{Button, Id, Line, List, Panel, Tone},
    viewport::{Change, Viewport},
};
use drawing::{Appearance, Style, rect};
use layout::{Control, Kind, Layout};
use mirelle_broker::Preview;
use mirelle_core::{
    Code, Result,
    motion::{Bounds, dip},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ptr::{null, null_mut},
    rc::Rc,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{
            Controls::*,
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

thread_local! {
    static UPDATING:Cell<bool>=const{Cell::new(false)};
    static CONFIGURING_BUTTON:Cell<HWND>=const{Cell::new(null_mut())};
    static PAPER:Cell<HWND>=const{Cell::new(null_mut())};
    static STYLE:Cell<Style>=Cell::new(Style::default());
    static APPEARANCE:RefCell<Appearance>=RefCell::new(Appearance::default());
    static BY_HANDLE:RefCell<HashMap<usize,Rc<Control>>>=RefCell::new(HashMap::new());
}
fn info(h: HWND) -> Option<Rc<Control>> {
    BY_HANDLE.with_borrow(|m| m.get(&(h as usize)).cloned())
}
fn metric(which: i32, dpi: u32) -> i32 {
    unsafe { GetSystemMetricsForDpi(which, dpi) }
}
fn move_to(h: HWND, r: RECT, dy: i32) {
    unsafe {
        SetWindowPos(
            h,
            null_mut(),
            r.left,
            r.top + dy,
            r.right - r.left,
            r.bottom - r.top,
            // The viewport can reveal parts of a formerly clipped child.
            // Its previous rectangle may have held a different sibling.
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW | SWP_NOCOPYBITS,
        );
    }
}
struct Widget {
    h: HWND,
    spec: Rc<Control>,
}
impl Drop for Widget {
    fn drop(&mut self) {
        BY_HANDLE.with_borrow_mut(|m| m.remove(&(self.h as usize)));
        unsafe {
            DestroyWindow(self.h);
        }
    }
}

fn create(parent: HWND, s: &Control) -> Result<HWND> {
    let mut ex = 0;
    let (class, style) = match &s.kind {
        Kind::Label(_) => (w!("STATIC"), 0x80), // SS_NOPREFIX
        Kind::Button(_) => (
            w!("BUTTON"),
            if STYLE.get().contrast {
                BS_PUSHBUTTON | BS_MULTILINE
            } else {
                BS_OWNERDRAW
            },
        ),
        Kind::Check(_) => (w!("BUTTON"), BS_AUTOCHECKBOX | BS_MULTILINE),
        Kind::List(..) => {
            ex = WS_EX_CLIENTEDGE;
            (
                w!("LISTBOX"),
                LBS_NOTIFY
                    | LBS_NOINTEGRALHEIGHT
                    | LBS_HASSTRINGS
                    | LBS_OWNERDRAWFIXED
                    | ((WS_VSCROLL | WS_HSCROLL) as i32),
            )
        }
        Kind::Edit(_) => {
            ex = WS_EX_CLIENTEDGE;
            let style = if s.id == Some(Id::Range) {
                ES_MULTILINE | ES_AUTOVSCROLL | WS_VSCROLL as i32
            } else {
                ES_AUTOHSCROLL
            };
            (w!("EDIT"), style)
        }
        Kind::Read(lines) => {
            let mode = if *lines == 1 {
                ES_AUTOHSCROLL
            } else {
                ES_MULTILINE | ES_AUTOVSCROLL | WS_VSCROLL as i32
            };
            (w!("EDIT"), ES_READONLY | mode)
        }
        Kind::Slider(_) => (TRACKBAR_CLASSW, TBS_AUTOTICKS as i32),
        Kind::Picture(_) => (w!("BUTTON"), BS_OWNERDRAW),
    };
    let flags = WS_CHILD | style as u32 | if s.kind.focusable() { WS_TABSTOP } else { 0 };
    let id = s.id.map_or(0, |id| id as usize);
    let range = s.id == Some(Id::Range);
    let label = if range { vec![0] } else { wide(&s.text) };
    let h = unsafe {
        CreateWindowExW(
            ex,
            class,
            label.as_ptr(),
            flags,
            0,
            0,
            if range {
                (s.rect.right - s.rect.left).max(1)
            } else {
                1
            },
            if range {
                (s.rect.bottom - s.rect.top).max(1)
            } else {
                1
            },
            parent,
            id as HMENU,
            module(),
            null(),
        )
    };
    if h.is_null() {
        return Err(Code::Internal);
    }
    if s.kind.focusable() && !input::attach(h) {
        unsafe { DestroyWindow(h) };
        return Err(Code::Internal);
    }
    Ok(h)
}
// The backing strings are also the screen-reader names. Replace only the
// changed interval, preserving the scroll anchor and unaffected native rows.
fn update_rows(h: HWND, before: &[String], after: &[String]) -> Result<()> {
    let first = before.iter().zip(after).take_while(|(a, b)| a == b).count();
    let same = before[first..]
        .iter()
        .rev()
        .zip(after[first..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    unsafe {
        for i in (first..before.len() - same).rev() {
            if SendMessageW(h, LB_DELETESTRING, i, 0) < 0 {
                return Err(Code::Internal);
            }
        }
        for (i, name) in after[first..after.len() - same].iter().enumerate() {
            if SendMessageW(h, LB_INSERTSTRING, first + i, wide(name).as_ptr() as isize) < 0 {
                return Err(Code::Internal);
            }
        }
    }
    Ok(())
}
fn configure(h: HWND, c: &Control, old: Option<&Control>) -> Result<()> {
    let style = STYLE.get();
    // Layout already resolved any linked font on the actual screen DC.
    let font = c.font(null_mut());
    // Render changes in place so incoming keystrokes, focus and selection
    // stay on the same HWND while ranges and validation messages update.
    unsafe {
        if old.is_none_or(|o| o.font(null_mut()) != font) {
            SendMessageW(h, WM_SETFONT, font as usize, 0);
        }
        if old.is_some_and(|o| o.text != c.text) && !matches!(c.kind, Kind::List(..)) {
            let current = if matches!(c.kind, Kind::Edit(_)) {
                ranges::text(h, c.id)
            } else {
                String::new()
            };
            if (current != c.text || !matches!(c.kind, Kind::Edit(_)))
                && SetWindowTextW(h, wide(&c.text).as_ptr()) == 0
            {
                return Err(Code::Internal);
            }
        }
        if old.is_none_or(|o| o.enabled != c.enabled) {
            EnableWindow(h, i32::from(c.enabled));
        }
        match &c.kind {
            Kind::List(list, extent) => {
                let prior = old.and_then(|o| match &o.kind {
                    Kind::List(l, _) => Some(l.items.as_slice()),
                    _ => None,
                });
                let updating = prior.is_some();
                let changed = prior != Some(list.items.as_slice());
                if changed {
                    let top = SendMessageW(h, LB_GETTOPINDEX, 0, 0).max(0);
                    if updating {
                        SendMessageW(h, WM_SETREDRAW, 0, 0);
                    }
                    let result = update_rows(h, prior.unwrap_or_default(), &list.items);
                    if !updating {
                        SendMessageW(h, LB_SETITEMHEIGHT, 0, style.row as isize);
                    }
                    SendMessageW(h, LB_SETHORIZONTALEXTENT, *extent as usize, 0);
                    SendMessageW(h, LB_SETTOPINDEX, top as usize, 0);
                    if updating {
                        SendMessageW(h, WM_SETREDRAW, 1, 0);
                    }
                    result?;
                }
                if changed || SendMessageW(h, LB_GETCURSEL, 0, 0) != list.selected as isize {
                    SendMessageW(h, LB_SETCURSEL, list.selected, 0);
                }
            }
            Kind::Check(on) => {
                SendMessageW(h, BM_SETCHECK, usize::from(*on), 0);
            }
            Kind::Edit(limit) if old.is_none_or(|o| o.kind != c.kind) => {
                if c.id == Some(Id::Range) {
                    ranges::configure(h);
                    if !c.text.is_empty() && SetWindowTextW(h, wide(&c.text).as_ptr()) == 0 {
                        return Err(Code::Internal);
                    }
                } else {
                    SendMessageW(h, EM_SETLIMITTEXT, *limit + 1, 0);
                }
                let gap = dip(6, style.dpi);
                SendMessageW(
                    h,
                    EM_SETMARGINS,
                    (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                    (gap | (gap << 16)) as isize,
                );
            }
            Kind::Slider(n) => {
                if old.is_none() {
                    SendMessageW(h, TBM_SETRANGEMIN, 0, 1);
                    SendMessageW(h, TBM_SETRANGEMAX, 0, 100);
                    SendMessageW(h, TBM_SETTICFREQ, 10, 0);
                }
                SendMessageW(h, TBM_SETPOS, 1, *n as isize);
            }
            _ => {}
        }
    }
    Ok(())
}
fn same_rect(a: RECT, b: RECT) -> bool {
    a.left == b.left && a.top == b.top && a.right == b.right && a.bottom == b.bottom
}

pub(super) struct Paper {
    pub hwnd: HWND,
    body: HWND,
    icon: HICON,
    dpi: u32,
    widgets: Vec<Widget>,
    height: i32,
    content: i32,
    offset: i32,
    target: Option<Id>,
    visible: bool,
    top: bool,
    placement: Option<(Bounds, i32, RECT)>,
}

impl Paper {
    pub fn open(icon: HICON, dpi: u32, top: bool) -> Result<Self> {
        register(PAPER_CLASS, Some(input::paper_proc), icon, IDC_ARROW)?;
        let style = Style::open(dpi)?;
        STYLE.set(style);
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_CONTROLPARENT,
                PAPER_CLASS,
                w!("Mirelle"),
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                module(),
                null(),
            )
        };
        if hwnd.is_null() {
            style.close();
            return Err(Code::Internal);
        }
        PAPER.set(hwnd);
        let body = unsafe {
            CreateWindowExW(
                WS_EX_CONTROLPARENT,
                PAPER_CLASS,
                null(),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_VSCROLL,
                0,
                0,
                1,
                1,
                hwnd,
                null_mut(),
                module(),
                null(),
            )
        };
        if body.is_null() {
            unsafe {
                DestroyWindow(hwnd);
            }
            style.close();
            return Err(Code::Internal);
        }
        Ok(Self {
            hwnd,
            body,
            icon,
            dpi,
            widgets: vec![],
            height: 1,
            content: 0,
            offset: 0,
            target: None,
            visible: false,
            top,
            placement: None,
        })
    }
    pub fn restyle(&mut self, dpi: u32, top: bool) -> Result<()> {
        self.top = top;
        self.placement = None;
        set_top(self.hwnd, top);
        let style = Style::open(dpi)?;
        self.widgets.clear();
        self.dpi = dpi;
        let previous = STYLE.replace(style);
        previous.close();
        Ok(())
    }
    /// A file dialog can leave the paper enabled but with no focused child.
    /// Wine's X11 driver can hand activation to its tray on dismissal. Never
    /// take focus from an unrelated application the user has switched to.
    pub fn after_dialog(&mut self, reader: HWND) {
        if !self.visible {
            return;
        }
        let foreground = unsafe { GetForegroundWindow() };
        if foreground.is_null()
            || foreground == self.hwnd
            || foreground == reader
            || (super::wine_x11()
                && foreground == unsafe { FindWindowW(w!("Shell_TrayWnd"), null()) })
        {
            self.activate();
        }
    }
    fn activate(&mut self) {
        if !self.visible {
            return;
        }
        unsafe {
            SetForegroundWindow(self.hwnd);
        }
        self.focus(self.target);
    }
    pub fn hide(&mut self) {
        if self.visible {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        self.visible = false;
        // Avoid retaining names and previews in hidden HWNDs after dismissal.
        UPDATING.set(true);
        self.widgets.clear();
        UPDATING.set(false);
        APPEARANCE.replace(Appearance::default());
    }
    pub fn narrow(&self) -> bool {
        super::pet::work_area().width < dip(420, self.dpi)
    }
    pub fn preview_size(&self, narrow: bool) -> (u32, u32) {
        let max = super::pet::work_area().width.min(dip(520, self.dpi));
        let w = (max - dip(42, self.dpi) - metric(SM_CXVSCROLL, self.dpi)).max(2);
        (
            (if narrow { w } else { w / 2 }) as u32,
            dip(136, self.dpi) as u32,
        )
    }
    pub fn active(&self) -> bool {
        unsafe { GetForegroundWindow() == self.hwnd }
    }
    pub fn focused(&self, id: Id) -> bool {
        self.find(id).is_some_and(|w| w.h == unsafe { GetFocus() })
    }
    pub fn key(&self, msg: &MSG) -> bool {
        self.visible && self.active() && input::key(self, msg)
    }
    pub fn mark_error(&self, id: Id, start: usize, end: usize) {
        if let Some(widget) = self.find(id) {
            let (start, end) = if id == Id::Range {
                let text = ranges::units(widget.h);
                (
                    crate::range_field::offset(&text, start),
                    crate::range_field::offset(&text, end),
                )
            } else {
                (start, end)
            };
            unsafe {
                SetFocus(widget.h);
                SendMessageW(widget.h, EM_SETSEL, start, end as isize);
                SendMessageW(widget.h, EM_SCROLLCARET, 0, 0);
            }
        }
    }
    pub fn draw(
        &mut self,
        panel: Panel,
        near_pet: bool,
        picture: Option<(Rc<Preview>, Viewport)>,
        focus: Option<Id>,
        activate: bool,
    ) -> Result<()> {
        #[cfg(test)]
        use super::trace::edits::{Step, done};
        #[cfg(test)]
        done(Step::Dispatch);
        let dc = unsafe { GetDC(self.hwnd) };
        if dc.is_null() {
            return Err(Code::Internal);
        }
        let layout = Layout::new(&panel, self.dpi, dc, near_pet, &self.widgets);
        unsafe {
            ReleaseDC(self.hwnd, dc);
        }
        #[cfg(test)]
        done(Step::Layout);
        let prior = (self.height, self.content, self.offset);
        let active = self.active();
        let previous = info(unsafe { GetFocus() }).and_then(|c| c.id);
        let request = focus.or(previous).or(self.target).unwrap_or(panel.focus);
        if focus.is_some() {
            self.offset = 0;
        }
        self.height = layout.body.bottom - layout.body.top;
        self.content = layout.content;
        self.offset = self.offset.clamp(0, (self.content - self.height).max(0));
        let v = Appearance {
            title: panel.title.clone(),
            section: panel.section,
            footer_y: layout.body.bottom,
            title_h: layout.title,
            icon: self.icon,
            picture,
        };
        let old = APPEARANCE.replace(v);
        let moved = self.placement.is_none_or(|(b, t, r)| {
            b != layout.bounds || t != layout.tail || !same_rect(r, layout.body)
        });
        let header = old.title != panel.title
            || APPEARANCE.with_borrow(|a| old.section != a.section || old.title_h != a.title_h);
        self.placement = Some((layout.bounds, layout.tail, layout.body));
        UPDATING.set(true);
        unsafe {
            if old.title != panel.title {
                SetWindowTextW(
                    self.hwnd,
                    wide(&format!("Mirelle · {}", panel.title)).as_ptr(),
                );
            }
            if moved {
                let b = layout.bounds;
                SetWindowPos(
                    self.hwnd,
                    if self.top {
                        HWND_TOPMOST
                    } else {
                        HWND_NOTOPMOST
                    },
                    b.x,
                    b.y,
                    b.width,
                    b.height,
                    SWP_NOACTIVATE,
                );
                drawing::shape(self.hwnd, &layout, self.dpi);
                move_to(self.body, layout.body, 0);
            }
            if moved || prior != (self.height, self.content, self.offset) {
                self.scrollbar();
            }
        }
        let result = self.widgets(layout.specs, prior.2);
        UPDATING.set(false);
        result?;
        self.target = Some(if self.find(request).is_some() {
            request
        } else if self.find(panel.focus).is_some() {
            panel.focus
        } else {
            Id::Sources
        });
        if !self.visible {
            self.visible = true;
            unsafe {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
        if activate {
            self.activate()
        } else if active {
            self.focus(self.target)
        }
        #[cfg(test)]
        done(Step::Widgets);
        unsafe {
            RedrawWindow(
                self.hwnd,
                null(),
                null_mut(),
                RDW_ALLCHILDREN
                    | RDW_UPDATENOW
                    | if moved || header || prior.2 != self.offset {
                        RDW_INVALIDATE | RDW_ERASE
                    } else {
                        0
                    },
            );
        }
        #[cfg(test)]
        done(Step::Paint);
        super::trace::mark(super::trace::Mark::Paper);
        Ok(())
    }
    fn widgets(&mut self, specs: Vec<Control>, previous_offset: i32) -> Result<()> {
        let mut old = std::mem::take(&mut self.widgets);
        for spec in specs {
            let parent = if spec.body { self.body } else { self.hwnd };
            let existing = old.iter().position(|w| {
                w.spec.id == spec.id
                    && w.spec.body == spec.body
                    && std::mem::discriminant(&w.spec.kind) == std::mem::discriminant(&spec.kind)
            });
            let rc = Rc::new(spec);
            let mut widget = if let Some(i) = existing {
                old.remove(i)
            } else {
                Widget {
                    h: create(parent, &rc)?,
                    spec: rc.clone(),
                }
            };
            let h = widget.h;
            BY_HANDLE.with_borrow_mut(|m| m.insert(h as usize, rc.clone()));
            let previous = existing.map(|_| widget.spec.as_ref());
            let moved = previous.is_none_or(|o| {
                !same_rect(o.rect, rc.rect) || (rc.body && previous_offset != self.offset)
            });
            if previous
                .is_none_or(|o| o.kind != rc.kind || o.text != rc.text || o.enabled != rc.enabled)
                || matches!(rc.kind, Kind::Picture(_))
            {
                if previous.is_some() && matches!(rc.kind, Kind::Button(_)) && !STYLE.get().contrast
                {
                    // WM_SETTEXT and WM_ENABLE can each call WM_DRAWITEM
                    // synchronously. Update the real HWND normally, keeping
                    // its visibility, focus, and accessible name intact.
                    // Defer only our paint of this button until both values
                    // are current. The invalidation below covers it in full.
                    let prior = CONFIGURING_BUTTON.replace(h);
                    let result = configure(h, &rc, previous);
                    CONFIGURING_BUTTON.set(prior);
                    result?;
                } else {
                    configure(h, &rc, previous)?;
                }
                // EDIT repaints its changed text itself. Forcing another
                // erase would reshape the entire range on every keystroke.
                if !matches!(rc.kind, Kind::Edit(_)) {
                    unsafe {
                        InvalidateRect(h, null(), 1);
                    }
                }
            }
            if moved {
                move_to(h, rc.rect, if rc.body { -self.offset } else { 0 });
            }
            widget.spec = rc;
            self.widgets.push(widget);
        }
        Ok(())
    }
    fn find(&self, id: Id) -> Option<&Widget> {
        self.widgets
            .iter()
            .find(|w| w.spec.id == Some(id) && w.spec.enabled)
    }
    fn tab(&self, reverse: bool) {
        let mut stops = self
            .widgets
            .iter()
            .filter(|w| w.spec.enabled && w.spec.kind.focusable())
            .collect::<Vec<_>>();
        if reverse {
            stops.reverse();
        }
        let focus = unsafe { GetFocus() };
        if !stops.is_empty() {
            let i = stops
                .iter()
                .position(|w| w.h == focus)
                .map_or(0, |i| (i + 1) % stops.len());
            unsafe {
                SetFocus(stops[i].h);
            }
        }
    }
    fn focus(&mut self, id: Option<Id>) {
        if let Some(w) = id.and_then(|id| self.find(id)).or_else(|| {
            self.widgets
                .iter()
                .find(|w| w.spec.kind.focusable() && w.spec.enabled)
        }) {
            let h = w.h;
            let id = w.spec.id;
            if unsafe { GetFocus() } != h {
                unsafe {
                    SetFocus(h);
                }
            }
            if let Some(id) = id {
                self.reveal(id);
            }
        }
    }
    pub fn reveal(&mut self, id: Id) {
        self.target = Some(id);
        let Some(w) = self.find(id) else { return };
        if !w.spec.body {
            return;
        }
        let r = w.spec.rect;
        if r.top < self.offset {
            self.scroll(r.top - self.offset)
        } else if r.bottom > self.offset + self.height {
            self.scroll(r.bottom - self.offset - self.height)
        }
    }
    fn scrollbar(&self) {
        let info = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
            nMin: 0,
            nMax: (self.content - 1).max(0),
            nPage: self.height.max(1) as u32,
            nPos: self.offset,
            nTrackPos: 0,
        };
        unsafe {
            SetScrollInfo(self.body, SB_VERT, &info, 1);
        }
    }
    pub fn scroll(&mut self, d: i32) {
        let offset = (self.offset + d).clamp(0, (self.content - self.height).max(0));
        if self.offset == offset {
            return;
        }
        self.offset = offset;
        self.scrollbar();
        for widget in &self.widgets {
            if widget.spec.body {
                move_to(widget.h, widget.spec.rect, -offset);
            }
        }
        unsafe {
            // WS_CLIPCHILDREN excludes the native controls from their
            // parent's update region. Invalidate every moved control too.
            RedrawWindow(
                self.body,
                null(),
                null_mut(),
                RDW_ALLCHILDREN | RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW,
            );
        }
    }
}
impl Drop for Paper {
    fn drop(&mut self) {
        UPDATING.set(true);
        self.widgets.clear();
        unsafe {
            DestroyWindow(self.hwnd);
        }
        APPEARANCE.replace(Appearance::default());
        PAPER.set(null_mut());
        STYLE.take().close();
        UPDATING.set(false);
    }
}

#[cfg(test)]
impl Paper {
    pub(super) fn verify_controls(&mut self) {
        let (bounds, _, body) = self.placement.unwrap();
        let space = super::pet::work_area();
        assert!(bounds.x >= space.x && bounds.y >= space.y);
        assert!(bounds.x + bounds.width <= space.x + space.width);
        assert!(bounds.y + bounds.height <= space.y + space.height);
        let mut ids = Vec::new();
        let mut targets = Vec::new();
        for (i, w) in self.widgets.iter().enumerate() {
            let r = w.spec.rect;
            assert!(r.left >= 0 && r.top >= 0 && r.right > r.left && r.bottom > r.top);
            assert!(r.right <= bounds.width);
            if w.spec.body {
                assert!(r.bottom <= self.content);
            } else {
                assert!(r.top >= body.bottom && r.bottom <= bounds.height);
            }
            for other in &self.widgets[..i] {
                if w.spec.body == other.spec.body {
                    let q = other.spec.rect;
                    assert!(
                        r.left >= q.right
                            || q.left >= r.right
                            || r.top >= q.bottom
                            || q.top >= r.bottom,
                        "Overlapping controls"
                    );
                }
            }
            if let Some(id) = w.spec.id {
                assert!(!ids.contains(&id), "Duplicate {id:?}");
                ids.push(id);
                if w.spec.kind.focusable() && w.spec.enabled {
                    targets.push((id, w.h));
                }
            }
        }
        assert!(!targets.is_empty());
        self.focus(Some(targets[0].0));
        for (id, h) in targets
            .iter()
            .copied()
            .skip(1)
            .chain(targets.first().copied())
        {
            self.tab(false);
            assert_eq!(unsafe { GetFocus() }, h, "Tab order at {id:?}");
            self.reveal(id);
            let w = self.find(id).unwrap();
            if w.spec.body {
                let r = w.spec.rect;
                assert!(r.bottom > self.offset && r.top < self.offset + self.height);
                if r.bottom - r.top <= self.height {
                    assert!(r.top >= self.offset && r.bottom <= self.offset + self.height);
                }
            }
        }
        self.tab(true);
        assert_eq!(unsafe { GetFocus() }, targets.last().unwrap().1);
    }
}
