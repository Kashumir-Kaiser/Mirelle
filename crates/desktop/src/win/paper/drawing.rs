use super::*;
use crate::palette::{DARK, LIGHT};
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};

pub(super) fn rect(x: i32, y: i32, width: i32, height: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    }
}
const fn rgb(c: u32) -> COLORREF {
    (c & 255) << 16 | (c & 65280) | ((c >> 16) & 255)
}
fn fill(dc: HDC, r: RECT, color: COLORREF) {
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(dc, &r, brush);
        DeleteObject(brush);
    }
}
fn ink(dc: HDC, text: &str, font: HFONT, color: COLORREF, mut r: RECT, flags: u32) {
    unsafe {
        let prev = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, color);
        DrawTextW(dc, wide(text).as_ptr(), -1, &mut r, DT_NOPREFIX | flags);
        SelectObject(dc, prev);
    }
}
/// Use the system shaper and its linked fonts for complex filenames. Measure
/// and paint the same run so a fallback font cannot hide the page interval.
/// The short Latin path keeps the ordinary GDI row-update cost.
pub(super) fn shape_text(dc: HDC, text: &[u16], target: Option<RECT>) -> Option<i32> {
    if !text
        .iter()
        .any(|&n| n > 0x2ff && !matches!(n, 0x2013 | 0x2026 | 0x2192))
    {
        return None;
    }
    let mut width = 0;
    for segment in text
        .split(|n| matches!(*n, 0x2068 | 0x2069))
        .filter(|r| !r.is_empty())
    {
        let rect = target.map(|mut r| {
            r.left += width;
            r
        });
        let old =
            linked_font(dc, segment.iter().copied()).map(|face| unsafe { SelectObject(dc, face) });
        let result = shape_run(dc, segment, rect);
        if let Some(previous) = old {
            unsafe {
                SelectObject(dc, previous);
            }
        }
        width += result?;
    }
    Some(width)
}

fn shape_run(dc: HDC, text: &[u16], target: Option<RECT>) -> Option<i32> {
    use windows_sys::Win32::Globalization::*;
    let n = i32::try_from(text.len()).ok()?;
    let glyphs = n.checked_mul(2)?.checked_add(16)?;
    let mut run = null_mut();
    // SAFETY: text and the selected font remain live for this synchronous
    // operation. The analysis owns pSize. Release it after the last use.
    unsafe {
        if ScriptStringAnalyse(
            dc,
            text.as_ptr().cast(),
            n,
            glyphs,
            -1,
            SSA_GLYPHS | SSA_FALLBACK | SSA_LINK,
            0,
            null(),
            null(),
            null(),
            null(),
            null(),
            &mut run,
        ) < 0
            || run.is_null()
        {
            return None;
        }
        let result = ScriptString_pSize(run).as_ref().copied().and_then(|size| {
            if let Some(r) = target {
                let y = r.top + (r.bottom - r.top - size.cy) / 2;
                if ScriptStringOut(run, r.left, y, 0, null(), 0, 0, 0) < 0 {
                    return None;
                }
            }
            Some(size.cx)
        });
        ScriptStringFree(&mut run);
        result
    }
}
// Only request and retain an extra face when a user actually presents an
// East Asian filename. Do not load extra typefaces on shell startup.
pub(super) fn linked_font(dc: HDC, mut units: impl Iterator<Item = u16>) -> Option<HFONT> {
    if !units.any(|u| matches!(u, 0x3040..=0x9fff | 0xac00..=0xd7a3)) {
        return None;
    }
    let mut style = STYLE.get();
    if !style.cjk_checked && !dc.is_null() {
        let mut font = LOGFONTW::default();
        let bytes = size_of::<LOGFONTW>() as i32;
        if unsafe { GetObjectW(style.font, bytes, (&mut font as *mut LOGFONTW).cast()) } == bytes {
            style.cjk = cjk_font(dc, font);
        }
        style.cjk_checked = true;
        STYLE.set(style);
    }
    (!style.cjk.is_null()).then_some(style.cjk)
}

// Some Win32 environments do not install a font-link table. Ask GDI for
// the localized system family first and then try available pan-CJK faces.
fn cjk_font(dc: HDC, mut font: LOGFONTW) -> HFONT {
    font.lfCharSet = DEFAULT_CHARSET;
    font.lfWeight = 400;
    for name in [
        "",
        "Yu Gothic UI",
        "Microsoft YaHei UI",
        "Malgun Gothic",
        "Noto Sans CJK JP",
    ] {
        if !name.is_empty() {
            font.lfFaceName.fill(0);
            for (dest, val) in font.lfFaceName.iter_mut().zip(name.encode_utf16()) {
                *dest = val;
            }
        }
        unsafe {
            let test = CreateFontIndirectW(&font);
            if test.is_null() {
                continue;
            }
            let old = SelectObject(dc, test);
            let mut glyph = u16::MAX;
            let count = GetGlyphIndicesW(dc, w!("付"), 1, &mut glyph, GGI_MARK_NONEXISTING_GLYPHS);
            SelectObject(dc, old);
            if count == 1 && glyph != u16::MAX && glyph != 0 {
                return test;
            }
            DeleteObject(test);
        }
    }
    null_mut()
}
fn contrast() -> bool {
    let mut mode = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            mode.cbSize,
            (&mut mode as *mut HIGHCONTRASTW).cast(),
            0,
        ) != 0
            && mode.dwFlags & HCF_HIGHCONTRASTON != 0
    }
}
fn preference(key: *const u16, name: *const u16) -> Option<u32> {
    use windows_sys::Win32::System::Registry::*;
    let (mut n, mut bytes) = (0u32, 4u32);
    let s = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut n as *mut u32).cast(),
            &mut bytes,
        )
    };
    (s == 0 && bytes == 4).then_some(n)
}
#[derive(Clone, Copy, Default)]
pub(super) struct Style {
    pub font: HFONT,
    cjk: HFONT,
    cjk_checked: bool,
    pub bold: HFONT,
    pub title: HFONT,
    pub background: HBRUSH,
    pub paper: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub error: u32,
    pub border: u32,
    pub selected: u32,
    pub selected_text: u32,
    pub action: u32,
    pub action_down: u32,
    pub action_text: u32,
    pub inactive: u32,
    pub dpi: u32,
    pub contrast: bool,
    pub row: i32,
    pub line: i32,
}
impl Style {
    pub fn open(dpi: u32) -> Result<Self> {
        let mut metrics = NONCLIENTMETRICSW {
            cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
            ..Default::default()
        };
        let mut font = unsafe {
            if SystemParametersInfoForDpi(
                SPI_GETNONCLIENTMETRICS,
                metrics.cbSize,
                (&mut metrics as *mut NONCLIENTMETRICSW).cast(),
                0,
                dpi,
            ) != 0
            {
                metrics.lfMessageFont
            } else {
                LOGFONTW::default()
            }
        };
        let text_scale = preference(
            w!("Software\\Microsoft\\Accessibility"),
            w!("TextScaleFactor"),
        )
        .unwrap_or(100)
        .clamp(100, 225);
        font.lfHeight = -(font
            .lfHeight
            .abs()
            .max(dip(14, dpi) * text_scale as i32 / 100));
        font.lfWeight = 400;
        let body = unsafe { CreateFontIndirectW(&font) };
        font.lfWeight = 600;
        let bold = unsafe { CreateFontIndirectW(&font) };
        font.lfHeight = font.lfHeight * 10 / 7;
        let title = unsafe { CreateFontIndirectW(&font) };
        let hi = contrast();
        let dark = preference(
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
        ) == Some(0);
        let mut result = Self {
            font: body,
            bold,
            title,
            contrast: hi,
            dpi,
            ..Default::default()
        };
        // The first real layout measures this font with the panel DC.
        // A picker-only session needs no text layout or screen DC.
        result.row = dip(36, dpi);
        let sys = |index| unsafe { GetSysColor(index) };
        if hi {
            result.selected = sys(COLOR_HIGHLIGHT);
            result.selected_text = sys(COLOR_HIGHLIGHTTEXT);
            result.paper = sys(COLOR_WINDOW);
            result.text = sys(COLOR_WINDOWTEXT);
            result.muted = result.text;
            result.accent = result.text;
            result.error = result.text;
            result.border = result.text;
        } else {
            let p = if dark { DARK } else { LIGHT };
            let (selected, text) =
                p.selection(rgb(sys(COLOR_HIGHLIGHT)), rgb(sys(COLOR_HIGHLIGHTTEXT)));
            result.selected = rgb(selected);
            result.selected_text = rgb(text);
            result.paper = rgb(p.paper);
            result.text = rgb(p.text);
            result.muted = rgb(p.muted);
            result.accent = rgb(p.accent);
            result.error = rgb(p.alert);
            result.border = rgb(p.border);
            result.inactive = rgb(p.inactive);
            result.action = rgb(p.action);
            result.action_down = rgb(p.action_down);
            result.action_text = rgb(p.action_text);
        }
        result.background = unsafe { CreateSolidBrush(result.paper) };
        if [body, bold, title, result.background]
            .iter()
            .any(|obj| obj.is_null())
        {
            result.close();
            return Err(Code::Internal);
        }
        Ok(result)
    }
    pub fn close(self) {
        for h in [self.font, self.title, self.bold, self.background, self.cjk] {
            if !h.is_null() {
                unsafe {
                    DeleteObject(h);
                }
            }
        }
    }
    fn tone(self, t: Tone) -> u32 {
        match t {
            Tone::Muted => self.muted,
            Tone::Accent => self.accent,
            Tone::Alert => self.error,
            _ => self.text,
        }
    }
}

#[derive(Default, Clone)]
pub(super) struct Appearance {
    pub title: String,
    pub section: String,
    pub title_h: i32,
    pub footer_y: i32,
    pub icon: HICON,
    pub picture: Option<(Rc<Preview>, Viewport)>,
}
pub(super) fn color(dc: HDC, h: HWND) -> Option<isize> {
    let style = STYLE.get();
    let tone = match info(h)?.kind {
        Kind::Label(tone) => tone,
        Kind::Check(_) => Tone::Text,
        Kind::Read(_) => Tone::Muted,
        _ => return None,
    };
    unsafe {
        SetTextColor(dc, style.tone(tone));
        SetBkColor(dc, style.paper);
        SetBkMode(dc, TRANSPARENT as i32);
    }
    Some(style.background as isize)
}
pub(super) fn paint(h: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let s = STYLE.get();
    let dc = unsafe { BeginPaint(h, &mut ps) };
    unsafe {
        FillRect(dc, &ps.rcPaint, s.background);
    }
    if h == PAPER.get() {
        let v = APPEARANCE.with_borrow(Clone::clone);
        let mut r = RECT::default();
        unsafe {
            GetClientRect(h, &mut r);
        }
        let scale = |a| dip(a, s.dpi);
        let x = scale(16);
        let icon = scale(20);
        let top = scale(12);
        let brand = layout::measure(dc, s.bold, "Mirelle", 0).1.max(icon);
        unsafe {
            DrawIconEx(
                dc,
                x,
                top + (brand - icon) / 2,
                v.icon,
                icon,
                icon,
                0,
                null_mut(),
                DI_NORMAL,
            );
        }
        let mut band = rect(
            x + icon + scale(7),
            top,
            (r.right - 2 * x - icon - scale(7)).max(1),
            brand,
        );
        let label = if v.section.is_empty() {
            "Mirelle".into()
        } else {
            format!("Mirelle    /    {}", v.section)
        };
        ink(
            dc,
            &label,
            s.bold,
            s.muted,
            band,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        band = rect(x, top + brand + scale(8), r.right - 2 * x, v.title_h);
        ink(
            dc,
            &v.title,
            s.title,
            s.text,
            band,
            DT_LEFT | DT_WORDBREAK | DT_EDITCONTROL,
        );
        fill(dc, rect(x, v.footer_y, r.right - 2 * x, 1), s.border);
    }
    unsafe {
        EndPaint(h, &ps);
    }
}
fn button(item: &DRAWITEMSTRUCT, c: &Control, primary: bool, s: Style) {
    let dc = item.hDC;
    let r = item.rcItem;
    let pressed = item.itemState & ODS_SELECTED != 0;
    let enabled = item.itemState & ODS_DISABLED == 0;
    #[cfg(test)]
    if c.id == Some(Id::Main) {
        crate::win::trace::observations::action_paint(enabled == c.enabled);
    }
    let (fg, bg) = match (enabled, primary, pressed) {
        (false, _, _) => (s.muted, s.inactive),
        (_, true, true) => (s.action_text, s.action_down),
        (_, true, false) => (s.action_text, s.action),
        (_, false, true) => (s.selected_text, s.selected),
        _ => (s.text, s.paper),
    };
    fill(dc, r, s.paper);
    unsafe {
        let brush = CreateSolidBrush(bg);
        let border = CreatePen(PS_SOLID, 1, if primary && enabled { bg } else { s.border });
        let old = SelectObject(dc, brush);
        let pen = SelectObject(dc, border);
        let round = dip(10, s.dpi);
        RoundRect(dc, r.left, r.top, r.right, r.bottom, round, round);
        SelectObject(dc, old);
        SelectObject(dc, pen);
        DeleteObject(brush);
        DeleteObject(border);
    }
    let w = (r.right - r.left - dip(12, s.dpi)).max(1);
    let h = layout::measure(dc, c.kind.font(), &c.text, w).1;
    ink(
        dc,
        &c.text,
        c.kind.font(),
        fg,
        rect(
            r.left + dip(6, s.dpi),
            r.top + (r.bottom - r.top - h) / 2,
            w,
            h,
        ),
        DT_CENTER | DT_WORDBREAK | DT_EDITCONTROL,
    );
}
fn pair(item: &DRAWITEMSTRUCT, s: Style, single: Option<bool>) {
    let rc = item.rcItem;
    let dc = item.hDC;
    fill(dc, rc, s.paper);
    let pic = APPEARANCE.with_borrow(|p| p.picture.clone());
    let gap = dip(8, s.dpi);
    let width = if single.is_some() {
        rc.right
    } else {
        (rc.right - gap) / 2
    };
    let height = dip(136, s.dpi).min(rc.bottom);
    let top = rc.bottom - height;
    let Some((pixels, view)) = pic else {
        ink(
            dc,
            "Loading preview…",
            s.font,
            s.muted,
            rc,
            DT_CENTER | DT_SINGLELINE | DT_VCENTER,
        );
        return;
    };
    let (w, h) = view.drawn();
    let sw = pixels.crop.out_width as i32;
    let sh = pixels.crop.out_height as i32;
    let stride = sw as usize * sh as usize * 4;
    if pixels.pixels.len() != stride * 2 {
        return;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: sw,
            biHeight: -sh,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    for i in 0..2 {
        if single.is_some_and(|after| i != usize::from(after)) {
            continue;
        }
        let x = if single.is_some() {
            0
        } else {
            i as i32 * (width + gap)
        };
        ink(
            dc,
            if i == 0 { "Before" } else { "After" },
            s.bold,
            s.text,
            rect(x, 0, width, top),
            DT_CENTER | DT_SINGLELINE | DT_VCENTER,
        );
        let frame = rect(x, top, width, height);
        fill(dc, frame, rgb(0xe3dfd5));
        // The worker and broker independently check dimension products and
        // exact byte count before the two BGRA buffers can reach GDI.
        unsafe {
            let save = SaveDC(dc);
            IntersectClipRect(dc, x, top, x + width, rc.bottom);
            SetStretchBltMode(dc, COLORONCOLOR);
            StretchDIBits(
                dc,
                x + (width - w) / 2,
                top + (height - h) / 2,
                w,
                h,
                0,
                0,
                sw,
                sh,
                pixels.pixels[i * stride..].as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            RestoreDC(dc, save);
        }
    }
}
pub(super) fn owner_draw(item: &DRAWITEMSTRUCT) {
    if CONFIGURING_BUTTON.get() == item.hwndItem {
        return;
    }
    let s = STYLE.get();
    let Some(c) = info(item.hwndItem) else { return };
    let r = item.rcItem;
    let dc = item.hDC;
    match &c.kind {
        Kind::Button(primary) => button(item, &c, *primary, s),
        Kind::List(list, _) => {
            let selected = item.itemState & ODS_SELECTED != 0;
            let fg = if selected { s.selected_text } else { s.text };
            let bg = if selected { s.selected } else { s.paper };
            fill(dc, r, bg);
            if let Some(text) = list.shown().get(item.itemID as usize) {
                let mut line = r;
                line.left += dip(7, s.dpi);
                let utf16 = wide(text);
                unsafe {
                    let old = SelectObject(dc, s.font);
                    SetBkMode(dc, TRANSPARENT as i32);
                    SetTextColor(dc, fg);
                    if shape_text(dc, &utf16[..utf16.len() - 1], Some(line)).is_none() {
                        DrawTextW(
                            dc,
                            utf16.as_ptr(),
                            -1,
                            &mut line,
                            DT_NOPREFIX | DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP,
                        );
                    }
                    SelectObject(dc, old);
                }
            }
        }
        Kind::Picture(single) => pair(item, s, *single),
        _ => return,
    }
    if item.itemState & ODS_FOCUS != 0 {
        let mut focus = r;
        unsafe {
            InflateRect(&mut focus, -3, -3);
            DrawFocusRect(dc, &focus);
        }
    }
}

pub(super) fn shape(h: HWND, layout: &Layout, dpi: u32) {
    let Bounds { width, height, .. } = layout.bounds;
    let bottom = height - layout.tail;
    let radius = if STYLE.get().contrast {
        0
    } else {
        dip(22, dpi)
    };
    // On success SetWindowRgn transfers ownership to USER.
    unsafe {
        let region = CreateRoundRectRgn(0, 0, width + 1, bottom + 1, radius, radius);
        if layout.tail > 0 {
            let x = dip(121, dpi);
            let tail = CreatePolygonRgn(
                [
                    POINT {
                        x: x - dip(13, dpi),
                        y: bottom - 2,
                    },
                    POINT { x, y: height },
                    POINT {
                        x: x + dip(9, dpi),
                        y: bottom - 2,
                    },
                ]
                .as_ptr(),
                3,
                WINDING,
            );
            CombineRgn(region, region, tail, RGN_OR);
            DeleteObject(tail);
        }
        if SetWindowRgn(h, region, 1) == 0 {
            DeleteObject(region);
        }
    }
}
