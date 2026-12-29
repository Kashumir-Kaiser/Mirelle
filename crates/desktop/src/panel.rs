//! Native controls receive stable numeric IDs. Document data never becomes an ID.
#![forbid(unsafe_code)]

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
#[repr(u16)]
pub enum Id {
    Choose = 101,
    Close,
    Back,
    Discard,
    Main,
    Pdf,
    Images,
    Sources,
    Details,
    Up,
    Down,
    Remove,
    Add,
    Merge,
    Compress,
    Split,
    Extract,
    Optimize,
    Cuts,
    Cut,
    AddCut,
    RemoveCut,
    Range,
    Quality,
    Slider,
    PdfLossy,
    Consent,
    Repeat,
    ResultNames,
    RemoveRepeat,
    Append,
    Replace,
    Keep,
    Retry,
    Refresh,
    Cancel,
    Open,
    Done,
    Change,
    Save,
    CompareList,
    ZoomIn,
    ZoomOut,
    Fit,
    Actual,
    Image,
    Skipped,
    Detail,
    Log,
    Export,
    Clear,
    Status,
    Destination,
    Quit,
    Return,
    Show,
    ToggleTop,
    ToggleMotion,
    Diagnostics,
    SelectBefore,
    SelectAfter,
    Context,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub id: Id,
    pub text: String,
    /// Optional sizing example. Never used as the visible or accessible name.
    pub reserve: Option<String>,
    pub enabled: bool,
    pub primary: bool,
}
pub fn btn(id: Id, label: impl Into<String>) -> Button {
    Button {
        id,
        text: label.into(),
        reserve: None,
        enabled: true,
        primary: false,
    }
}
impl Button {
    pub fn when(mut self, ok: bool) -> Self {
        self.enabled = ok;
        self
    }
    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Text,
    Muted,
    Accent,
    Alert,
    Heading,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    pub id: Id,
    pub label: String,
    /// Full text retained by the native list's accessible provider.
    pub items: Vec<String>,
    /// Only the drawn text may use middle ellipses.
    pub visual: Option<Vec<String>>,
    pub selected: usize,
    pub visible_rows: usize,
    pub reorder: bool,
}

impl List {
    pub fn shown(&self) -> &[String] {
        self.visual.as_deref().unwrap_or(&self.items)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Label(Tone, String),
    Buttons(Vec<Button>),
    List(List),
    Check(Id, String, bool),
    Input(Id, String, String, usize),
    ReadOnly(Id, String, String, usize),
    Slider(u8),
    Picture { text: String, single: Option<bool> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    pub title: String,
    pub section: String,
    pub lines: Vec<Line>,
    pub footer: Vec<Button>,
    pub focus: Id,
    pub wide: bool,
}
impl Panel {
    pub fn new(title: impl Into<String>, section: impl Into<String>, focus: Id) -> Self {
        Self {
            title: title.into(),
            section: section.into(),
            lines: vec![],
            footer: vec![],
            focus,
            wide: false,
        }
    }
    pub fn label(&mut self, tone: Tone, text: impl Into<String>) {
        self.lines.push(Line::Label(tone, text.into()));
    }
    pub fn buttons(&mut self, buttons: Vec<Button>) {
        self.lines.push(Line::Buttons(buttons));
    }
    pub fn check(&mut self, id: Id, text: impl Into<String>, on: bool) {
        self.lines.push(Line::Check(id, text.into(), on));
    }
    pub fn read(
        &mut self,
        id: Id,
        label: impl Into<String>,
        text: impl Into<String>,
        lines: usize,
    ) {
        self.lines
            .push(Line::ReadOnly(id, label.into(), text.into(), lines));
    }
    pub fn list(
        &mut self,
        id: Id,
        label: impl Into<String>,
        items: Vec<String>,
        selected: usize,
        visible_rows: usize,
    ) {
        self.lines.push(Line::List(List {
            id,
            label: label.into(),
            items,
            visual: None,
            selected,
            visible_rows,
            reorder: false,
        }));
    }
    pub fn alert(&mut self, text: impl Into<String>) {
        self.lines.insert(0, Line::Label(Tone::Alert, text.into()));
    }
}
