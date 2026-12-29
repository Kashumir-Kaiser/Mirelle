//! Measured layout in physical pixels. Fix the heading and action strip,
//! scroll the body, and wrap each action group at the actual font width.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Label(Tone),
    Button(bool),
    Check(bool),
    List(List, i32),
    Edit(usize),
    Read(usize),
    Slider(u8),
    Picture(Option<bool>),
}
impl Kind {
    pub(super) fn focusable(&self) -> bool {
        !matches!(self, Self::Label(_))
    }
    pub(super) fn font(&self) -> HFONT {
        let style = STYLE.get();
        match self {
            Self::Label(Tone::Heading) | Self::Button(true) => style.bold,
            _ => style.font,
        }
    }
}

#[derive(Clone)]
pub(super) struct Control {
    pub id: Option<Id>,
    pub kind: Kind,
    pub text: String,
    pub rect: RECT,
    pub enabled: bool,
    pub body: bool,
}
impl Control {
    pub(super) fn font(&self, dc: HDC) -> HFONT {
        if matches!(self.kind, Kind::Label(_))
            && let Some(font) = drawing::linked_font(dc, self.text.encode_utf16())
        {
            return font;
        }
        self.kind.font()
    }
    fn new(id: Id, kind: Kind, text: String) -> Self {
        Self {
            id: Some(id),
            kind,
            text,
            enabled: true,
            body: true,
            rect: RECT::default(),
        }
    }
}

struct Stack {
    dc: HDC,
    dpi: u32,
    width: i32,
    insets: i32,
    spacing: i32,
    row: i32,
    line: i32,
    y: i32,
    specs: Vec<Control>,
}
impl Stack {
    fn new(dc: HDC, dpi: u32, width: i32) -> Self {
        let mut style = STYLE.get();
        if style.line == 0 {
            style.line = measure(dc, style.font, "Ag", 0).1;
            style.row = dip(36, dpi).max(style.line + dip(12, dpi));
            STYLE.set(style);
        }
        let insets = dip(16, dpi).min(width / 6);
        Self {
            dc,
            dpi,
            width: (width - 2 * insets).max(1),
            insets,
            spacing: dip(8, dpi),
            row: style.row,
            line: style.line,
            y: 0,
            specs: vec![],
        }
    }
    fn push(&mut self, mut c: Control, height: i32) {
        c.rect = rect(self.insets, self.y, self.width, height);
        self.specs.push(c);
        self.y += height + self.spacing;
    }
    fn label(&mut self, tone: Tone, text: &str) {
        if text.is_empty() {
            return;
        }
        let c = Control {
            id: None,
            kind: Kind::Label(tone),
            text: text.into(),
            enabled: true,
            body: true,
            rect: RECT::default(),
        };
        let h = measure(self.dc, c.font(self.dc), text, self.width).1;
        // Reserve the validation area so an incomplete range doesn't move
        // the editor or the primary action underneath the next keystroke.
        let feedback = self.specs.last().is_some_and(|s| s.id == Some(Id::Range));
        let lines = if feedback { 3 } else { 1 };
        self.push(c, h.max(self.line * lines) + dip(1, self.dpi));
        if !feedback && (tone == Tone::Heading || tone == Tone::Muted) {
            self.y -= self.spacing / 3
        }
    }
    fn buttons(&mut self, buttons: &[Button], end: bool) {
        let padding = dip(18, self.dpi);
        let max = self.width;
        let mut widths = vec![];
        for b in buttons {
            let kind = Kind::Button(b.primary);
            let required = |text: &str| measure(self.dc, kind.font(), text, 0).0;
            let width = required(&b.text).max(b.reserve.as_deref().map_or(0, required));
            widths.push((width + padding).max(dip(56, self.dpi)).min(max));
        }
        let mut start = 0;
        while start < buttons.len() {
            let mut count = 1;
            let mut used = widths[start];
            while start + count < widths.len() && used + widths[start + count] + self.spacing <= max
            {
                used += widths[start + count] + self.spacing;
                count += 1;
            }
            let grow = if end { 0 } else { (max - used) / count as i32 };
            let mut x = self.insets + if end { max - used } else { 0 };
            let mut h = self.row;
            for i in start..start + count {
                let b = &buttons[i];
                let w = widths[i] + grow;
                let mut c = Control::new(b.id, Kind::Button(b.primary), b.text.clone());
                c.body = !end;
                c.enabled = b.enabled;
                let height =
                    |text: &str| measure(self.dc, c.kind.font(), text, (w - padding).max(1)).1;
                let need = height(&c.text).max(b.reserve.as_deref().map_or(0, height));
                h = h.max(need + dip(10, self.dpi));
                c.rect = rect(x, self.y, w, 0);
                self.specs.push(c);
                x += w + self.spacing;
            }
            for c in self.specs.iter_mut().rev().take(count) {
                c.rect.bottom = self.y + h;
            }
            self.y += h + self.spacing;
            start += count;
        }
    }
    fn line(&mut self, line: &Line, longest: i32) {
        match line {
            Line::Label(tone, text) => self.label(*tone, text),
            Line::Buttons(buttons) => self.buttons(buttons, false),
            Line::List(list) => {
                self.label(Tone::Heading, &list.label);
                let rows = list.visible_rows.min(list.items.len()).max(1) as i32;
                let scroll = if rows < list.items.len() as i32 {
                    metric(SM_CXVSCROLL, self.dpi)
                } else {
                    0
                };
                let extra = if longest + dip(16, self.dpi) + scroll > self.width {
                    metric(SM_CYHSCROLL, self.dpi)
                } else {
                    0
                };
                self.push(
                    Control::new(
                        list.id,
                        Kind::List(list.clone(), longest + dip(14, self.dpi)),
                        list.label.clone(),
                    ),
                    rows * self.row + dip(4, self.dpi) + extra,
                );
            }
            Line::Check(id, text, on) => {
                let h = measure(
                    self.dc,
                    STYLE.get().font,
                    text,
                    (self.width - dip(34, self.dpi)).max(1),
                )
                .1;
                self.push(
                    Control::new(*id, Kind::Check(*on), text.clone()),
                    self.row.max(h + dip(10, self.dpi)),
                );
            }
            Line::Input(id, label, value, limit) => {
                self.label(Tone::Heading, label);
                let height = if *id == Id::Range {
                    self.row.max(3 * self.line + dip(12, self.dpi))
                } else {
                    self.row
                };
                self.push(Control::new(*id, Kind::Edit(*limit), value.clone()), height);
            }
            Line::ReadOnly(id, label, text, lines) => {
                if *id != Id::Details {
                    self.label(Tone::Heading, label);
                }
                let height = if *lines == 1 {
                    self.line + dip(10, self.dpi)
                } else {
                    self.line * *lines as i32 + dip(10, self.dpi)
                };
                self.push(Control::new(*id, Kind::Read(*lines), text.clone()), height);
            }
            Line::Slider(value) => self.push(
                Control::new(Id::Slider, Kind::Slider(*value), "JPEG quality".into()),
                self.row,
            ),
            Line::Picture { text, single } => {
                self.push(
                    Control::new(Id::Image, Kind::Picture(*single), text.clone()),
                    dip(136, self.dpi) + self.line + dip(10, self.dpi),
                );
            }
        }
    }
}

pub(super) struct Layout {
    pub bounds: Bounds,
    pub specs: Vec<Control>,
    pub body: RECT,
    pub content: i32,
    pub tail: i32,
    pub title: i32,
}
// List rows are single-line, already formatted for display. Measure only
// the rendered strings, with the font selected once for the entire group.
fn list_width(dc: HDC, list: &List) -> i32 {
    let mut max = 0;
    let mut buffer = Vec::new();
    unsafe {
        let old = SelectObject(dc, STYLE.get().font);
        for text in list.shown() {
            buffer.clear();
            buffer.extend(text.encode_utf16());
            let mut size = SIZE::default();
            if let Some(width) = drawing::shape_text(dc, &buffer, None) {
                max = max.max(width);
            } else if GetTextExtentPoint32W(dc, buffer.as_ptr(), buffer.len() as i32, &mut size)
                != 0
            {
                max = max.max(size.cx);
            }
        }
        SelectObject(dc, old);
    }
    max
}

pub(super) fn measure(dc: HDC, font: HFONT, text: &str, width: i32) -> (i32, i32) {
    let mut rc = rect(0, 0, width, 0);
    let flags = DT_CALCRECT
        | DT_NOPREFIX
        | if width > 0 {
            DT_WORDBREAK | DT_EDITCONTROL
        } else {
            DT_SINGLELINE
        };
    unsafe {
        let old = SelectObject(dc, font);
        DrawTextW(dc, wide(text).as_ptr(), -1, &mut rc, flags);
        SelectObject(dc, old);
    }
    (rc.right - rc.left, rc.bottom - rc.top)
}

impl Layout {
    pub(super) fn new(p: &Panel, dpi: u32, dc: HDC, near_pet: bool, previous: &[Widget]) -> Self {
        let work = super::super::pet::work_area();
        let width = dip(if p.wide { 520 } else { 400 }, dpi).min(work.width);
        let limit = dip(520, dpi).min(work.height);
        let brand = measure(dc, STYLE.get().bold, "Mirelle", 0)
            .1
            .max(dip(20, dpi));
        let left = dip(16, dpi).min(width / 6);
        let title = measure(dc, STYLE.get().title, &p.title, (width - 2 * left).max(1)).1;
        let mut header = brand + title + dip(32, dpi);
        let mut footer = Stack::new(dc, dpi, width);
        footer.buttons(&p.footer, true);
        let mut footer_h = footer.y + dip(16, dpi);
        let mut stack = Stack::new(dc, dpi, width);
        // Reuse widths only for identical displayed rows. Restyling
        // destroys all widgets, so cached widths cannot cross DPI or font changes.
        let widths: Vec<_> = p
            .lines
            .iter()
            .map(|line| {
                let Line::List(list) = line else { return 0 };
                previous
                    .iter()
                    .find_map(|widget| match &widget.spec.kind {
                        Kind::List(old, extent)
                            if old.id == list.id && old.shown() == list.shown() =>
                        {
                            Some(*extent - dip(14, dpi))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| list_width(dc, list))
            })
            .collect();
        for (line, &longest) in p.lines.iter().zip(&widths) {
            stack.line(line, longest);
        }
        let fixed = header + footer_h + dip(10, dpi);
        let collapse = fixed + stack.row * 2 > limit;
        if collapse {
            // If accessibility scaling leaves no space for a body, actions
            // join the scrollable controls. Every choice remains reachable.
            header = header.min((limit - stack.row).max(0));
            footer_h = 0;
            footer.specs.clear();
            stack.buttons(&p.footer, false);
        }
        let scroll = stack.y + header + footer_h + dip(10, dpi) > limit;
        if scroll {
            stack = Stack::new(dc, dpi, width - metric(SM_CXVSCROLL, dpi));
            for (line, &longest) in p.lines.iter().zip(&widths) {
                stack.line(line, longest);
            }
            if collapse {
                stack.buttons(&p.footer, false);
            }
        }
        let height = (stack.y + header + footer_h + dip(10, dpi))
            .min(limit)
            .max(header + footer_h + 1)
            .min(work.height);
        let mut bounds = work.bubble(dpi, width, height);
        if !near_pet {
            bounds.x = work.x + (work.width - width - dip(12, dpi)).max(0);
            bounds.y = work.y + (work.height - height - dip(12, dpi)).max(0);
        }
        let tail = if near_pet && bounds.y + height <= work.pet(dpi).y && width >= dip(220, dpi) {
            dip(10, dpi)
        } else {
            0
        };
        let body = rect(0, header, width, (height - header - footer_h - tail).max(1));
        for c in &mut footer.specs {
            c.rect.top += body.bottom + dip(8, dpi);
            c.rect.bottom += body.bottom + dip(8, dpi);
        }
        stack.specs.extend(footer.specs);
        Self {
            bounds,
            specs: stack.specs,
            body,
            content: stack.y,
            tail,
            title,
        }
    }
}
