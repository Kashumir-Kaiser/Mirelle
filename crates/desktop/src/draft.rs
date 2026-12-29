#![forbid(unsafe_code)]
use crate::panel::{Id, Line, List, Panel, Tone, btn};
use mirelle_broker::{Broker, Job, Progress, Review, Row};
use mirelle_core::{
    Action, Approval, Code, Document, Entry, Format, Plan, ROWS, Result, names, pages,
    plan::{Group, Groups, move_row},
    size,
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub struct Item {
    pub path: PathBuf,
    pub entry: Entry,
    pub bytes: u64,
    snapshot: Option<Row>,
}
impl From<Row> for Item {
    fn from(row: Row) -> Self {
        Self {
            path: row.path().into(),
            entry: row.entry(),
            bytes: row.bytes(),
            snapshot: Some(row),
        }
    }
}
impl Item {
    pub fn doc(&self) -> Document {
        self.entry.document
    }
    pub fn description(&self) -> String {
        match self.doc().dimensions() {
            Some((w, h)) => format!("{w} × {h} · {}", size(self.bytes)),
            None => format!(
                "{} · {}",
                pages_label(self.doc().page_count()),
                size(self.bytes)
            ),
        }
    }
    #[cfg(test)]
    pub(crate) fn fixture(path: &str, entry: Entry, bytes: u64) -> Self {
        Self {
            path: path.into(),
            entry,
            bytes,
            snapshot: None,
        }
    }
}

pub fn pages_label(n: u32) -> String {
    format!("{n} {}", if n == 1 { "page" } else { "pages" })
}
pub fn copies(n: usize) -> String {
    format!("{n} {}", if n == 1 { "copy" } else { "copies" })
}
pub fn files(n: usize) -> String {
    format!("{n} {}", if n == 1 { "file" } else { "files" })
}
pub fn isolated(text: &str) -> String {
    let safe = names::display(text);
    if safe.chars().any(|c| matches!(c as u32,0x0590..=0x08ff|0xfb1d..=0xfdff|0xfe70..=0xfefc|0x10800..=0x10fff|0x1e800..=0x1efff)){
        // Keep the trusted extension in the surrounding left-to-right
        // sentence. A right-to-left basename must never move the extension
        // across the stem, occurrence number, page count or range.
        if let Some((stem, extension)) = safe.rsplit_once('.')
            && matches!(extension.to_ascii_lowercase().as_str(), "pdf" | "png" | "jpg" | "jpeg")
        {
            format!("\u{2068}{stem}\u{2069}.{extension}")
        } else {
            format!("\u{2068}{safe}\u{2069}")
        }
    }else{safe}
}
pub fn path_display(path: &Path) -> String {
    isolated(&path.to_string_lossy())
}
pub fn leaf(path: &Path) -> String {
    isolated(&path.file_name().unwrap_or_default().to_string_lossy())
}
fn range(first: u32, last: u32) -> String {
    if first == last {
        last.to_string()
    } else {
        format!("{first}–{last}")
    }
}
pub fn short(text: &str, max: usize) -> String {
    let chars = text.chars().count();
    if chars <= max || max < 4 {
        return text.into();
    }
    let tail = (max / 2).min(14);
    format!(
        "{}…{}",
        text.chars().take(max - tail - 1).collect::<String>(),
        text.chars().skip(chars - tail).collect::<String>()
    )
}

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug)]
pub enum Mode {
    #[default]
    Choose,
    Merge,
    Compress,
    Split,
    Extract,
    Images,
}

pub struct Sheet {
    pub items: Vec<Item>,
    pub selected: usize,
    pub mode: Mode,
    pub cuts: Vec<u32>,
    pub selected_cut: usize,
    pub cut: String,
    pub extract: String,
    pub quality: String,
    pub pdf_lossy: bool,
    pub approval: Approval,
    pub name_index: usize,
}
impl Default for Sheet {
    fn default() -> Self {
        Self {
            items: vec![],
            selected: 0,
            mode: Mode::Choose,
            cuts: vec![],
            selected_cut: 0,
            cut: String::new(),
            extract: String::new(),
            quality: "85".into(),
            pdf_lossy: false,
            approval: Approval::default(),
            name_index: 0,
        }
    }
}
impl Sheet {
    pub fn snapshots(&self) -> Result<Vec<Row>> {
        self.items
            .iter()
            .map(|item| {
                let row = item.snapshot.as_ref().ok_or(Code::Choice)?;
                if row.entry() != item.entry || row.path() != item.path || row.bytes() != item.bytes
                {
                    return Err(Code::Changed);
                }
                Ok(row.clone())
            })
            .collect()
    }
    pub fn counts(&self) -> Groups {
        Groups::count(self.items.iter().map(Item::doc))
    }
    pub fn pages(&self) -> u32 {
        self.items.first().map_or(0, |i| i.doc().page_count())
    }
    pub fn selected(&self) -> Option<&Item> {
        self.items.get(self.selected)
    }
    pub fn current(&self) -> Result<Action> {
        match self.mode {
            Mode::Choose => Err(Code::Choice),
            Mode::Merge => Ok(Action::Merge),
            Mode::Split => Ok(Action::Split(self.cuts.clone())),
            Mode::Extract => Ok(Action::Extract(self.extract.clone())),
            Mode::Compress => Ok(Action::Compress {
                lossy: self.pdf_lossy,
            }),
            Mode::Images => {
                let quality = if self.counts().jpeg == 0 {
                    85
                } else {
                    self.quality
                        .parse::<u8>()
                        .ok()
                        .filter(|n| {
                            (1..=100).contains(n)
                                && self.quality.bytes().all(|b| b.is_ascii_digit())
                        })
                        .ok_or(Code::Quality)?
                };
                Ok(Action::Images { quality })
            }
        }
    }
    pub fn plan(&self) -> Result<Plan> {
        Plan::build(
            &self.items.iter().map(|item| item.entry).collect::<Vec<_>>(),
            &self.current()?,
        )
    }
    pub fn ready(&self) -> Result<(Plan, Action)> {
        let plan = self.plan()?;
        plan.check(self.approval)?;
        if self.mode == Mode::Split && !self.cut.trim().is_empty() {
            return Err(Code::Cut);
        }
        Ok((plan, self.current()?))
    }
    pub fn suggestion(&self, action: &Action, plan: &Plan) -> String {
        names::suggested(
            action,
            &self.items[0].path,
            plan.outputs[0].expected.format(),
            plan.outputs.len() > 1,
        )
    }
    pub fn invalidate(&mut self) {
        self.approval = Approval::default();
    }
    fn changed(&mut self) {
        self.invalidate();
        self.selected = self.selected.min(self.items.len().saturating_sub(1));
        self.name_index = 0;
        if self.items.is_empty()
            || matches!(self.mode, Mode::Split | Mode::Extract) && self.items.len() != 1
            || self.mode == Mode::Merge && self.items.len() < 2
        {
            self.mode = Mode::Choose;
        }
        self.cuts.clear();
        self.cut.clear();
        self.selected_cut = 0;
        self.extract.clear();
    }
    fn push(&mut self, i: Item) {
        self.items.push(i);
        self.changed();
    }
    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.invalidate();
    }
    pub fn move_to(&mut self, from: usize, to: usize) -> bool {
        if move_row(&mut self.items, from, to) {
            self.selected = to;
            self.invalidate();
            return true;
        }
        false
    }
    pub fn remove(&mut self, index: usize) {
        if index >= self.items.len() {
            return;
        }
        self.items.remove(index);
        self.selected = index;
        self.changed();
    }
    pub fn add_cut(&mut self) -> Result<()> {
        let page = pages::cut(&self.cut, self.pages(), &self.cuts)?;
        let index = self.cuts.partition_point(|n| *n < page);
        self.cuts.insert(index, page);
        self.selected_cut = index;
        self.cut.clear();
        self.invalidate();
        Ok(())
    }
    pub fn remove_cut(&mut self) {
        if self.selected_cut < self.cuts.len() {
            self.cuts.remove(self.selected_cut);
            self.selected_cut = self.selected_cut.min(self.cuts.len().saturating_sub(1));
            self.invalidate();
        }
    }
    pub fn first_repeat(&self) -> Option<(usize, usize)> {
        self.items.iter().enumerate().find_map(|(i, item)| {
            let id = item.entry.source;
            let n = self.items.iter().filter(|s| s.entry.source == id).count();
            (n > 1 && self.items[..i].iter().any(|s| s.entry.source == id)).then_some((i, n))
        })
    }
    pub fn interval(&self, index: usize) -> Option<(u32, u32)> {
        let count = self.items.get(index)?.doc().page_count();
        if count == 0 {
            return None;
        }
        let first = 1 + self.items[..index]
            .iter()
            .map(|i| i.doc().page_count())
            .sum::<u32>();
        Some((first, first + count - 1))
    }
    // Each filename is folded once per refresh. Find the longest shared
    // parent suffix in a single reverse pass, even for deep directory trees.
    fn source_names(&self) -> Vec<(String, String)> {
        let keys = self
            .items
            .iter()
            .map(|r| {
                r.path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase()
            })
            .collect::<Vec<_>>();
        let mut groups = BTreeMap::<&str, Vec<&Path>>::new();
        for (key, item) in keys.iter().zip(&self.items) {
            groups.entry(key).or_default().push(&item.path);
        }
        let mut counts = BTreeMap::<u64, usize>::new();
        self.items
            .iter()
            .zip(keys.iter())
            .map(|(item, key)| {
                let path = &item.path;
                let filename = path.file_name().unwrap_or_default().to_string_lossy();
                let parent = path.parent().unwrap_or(Path::new(""));
                let depth = groups[key.as_str()]
                    .iter()
                    .filter(|p| **p != path)
                    .map(|other| {
                        1 + other
                            .parent()
                            .unwrap_or(Path::new(""))
                            .components()
                            .rev()
                            .zip(parent.components().rev())
                            .take_while(|(a, b)| a == b)
                            .count()
                    })
                    .max()
                    .unwrap_or(0);
                let mut suffix = String::new();
                if depth > 0 {
                    let mut terms = parent
                        .components()
                        .rev()
                        .take(depth)
                        .map(|c| c.as_os_str().to_string_lossy())
                        .collect::<Vec<_>>();
                    terms.reverse();
                    let detail = terms.join("/");
                    if !detail.is_empty() {
                        suffix.push_str(&format!("  ·  {}", short(&names::display(&detail), 18)));
                    }
                }
                let occurrence = counts.entry(item.entry.source).or_default();
                *occurrence += 1;
                if *occurrence > 1 {
                    suffix.push_str(&format!("  ·  repeat {occurrence}"));
                }
                let visual = short(
                    &names::display(&filename),
                    if suffix.is_empty() { 22 } else { 15 },
                );
                let suffix = isolated(&suffix);
                (
                    format!("{}{suffix}", isolated(&filename)),
                    format!("{}{suffix}", isolated(&visual)),
                )
            })
            .collect()
    }

    pub fn row_name(&self, index: usize) -> String {
        self.source_names().swap_remove(index).0
    }
    pub fn announcement(&self) -> String {
        let Some(item) = self.selected() else {
            return String::new();
        };
        let mut s = format!(
            "{}, position {} of {}",
            leaf(&item.path),
            self.selected + 1,
            self.items.len()
        );
        if self.mode == Mode::Merge
            && let Some((a, b)) = self.interval(self.selected)
        {
            s.push_str(&format!(
                ", output {} {}",
                if a == b { "page" } else { "pages" },
                range(a, b)
            ));
        }
        s
    }
    fn source_list(&self, p: &mut Panel, total: usize) {
        let n = self.items.len();
        let merging = self.mode == Mode::Merge;
        let mut next = 1u32;
        let (rows, drawn): (Vec<_>, Vec<_>) = self
            .items
            .iter()
            .zip(self.source_names())
            .enumerate()
            .map(|(i, (r, (name, compact)))| {
                let details = if merging {
                    let first = next;
                    let pages = r.doc().page_count();
                    next += pages;
                    format!("{}  ·  → {}", pages_label(pages), range(first, next - 1))
                } else {
                    r.description()
                };
                let row = |s: &str| format!("{:02}    {s}    ·    {details}", i + 1);
                (row(&name), row(&compact))
            })
            .unzip();
        let visual = (rows != drawn).then_some(drawn);
        let label = if merging {
            "Files in order  ·  Input → output pages"
        } else {
            "Selected files"
        };
        p.lines.push(Line::List(List {
            id: Id::Sources,
            label: label.into(),
            items: rows,
            visual,
            selected: self.selected,
            visible_rows: if self.mode == Mode::Choose || merging {
                4
            } else {
                2
            },
            reorder: n > 1,
        }));
        if let Some(i) = self.selected() {
            p.read(Id::Details, "Full path", path_display(&i.path), 1);
        }
        let mut controls = vec![];
        if n > 1 {
            controls.push(btn(Id::Up, "Move up").when(self.selected > 0));
            controls.push(btn(Id::Down, "Move down").when(self.selected + 1 < n));
        }
        controls.push(btn(Id::Remove, "Remove"));
        controls.push(btn(Id::Add, "Add files…").when(total < ROWS));
        p.buttons(controls);
    }

    fn cut_settings(&self, p: &mut Panel) {
        let pages = self.pages();
        p.lines.push(Line::Input(
            Id::Cut,
            format!("Cut after page  ·  1–{}", pages.saturating_sub(1)),
            self.cut.clone(),
            4096,
        ));
        let can = pages::cut(&self.cut, pages, &self.cuts);
        p.buttons(vec![
            btn(Id::AddCut, "Add cut").when(can.is_ok()),
            btn(Id::RemoveCut, "Remove cut").when(self.selected_cut < self.cuts.len()),
        ]);
        if !self.cut.is_empty() {
            match can {
                Err(e) => p.label(Tone::Alert, e.message()),
                Ok(_) => p.label(
                    Tone::Muted,
                    "Add this cut or clear the field before continuing.",
                ),
            }
        }
        if let Ok(spans) = pages::split(&self.cuts, pages) {
            let mut rows = Vec::new();
            for (i, s) in spans.iter().enumerate() {
                rows.push(format!(
                    "part-{:03}.pdf    ·    {} {}{}",
                    i + 1,
                    if s.first == s.last { "page" } else { "pages" },
                    range(s.first, s.last),
                    if i < self.cuts.len() {
                        format!("    ·    cut after {}", s.last)
                    } else {
                        "    ·    end".into()
                    }
                ));
            }
            p.list(Id::Cuts, "New files in order", rows, self.selected_cut, 3);
        } else {
            p.label(
                Tone::Muted,
                "Add a cut to see the new PDFs and their page ranges.",
            );
        }
    }
    fn extraction(&self, p: &mut Panel) {
        p.lines.push(Line::Input(
            Id::Range,
            "Pages in the order you want".into(),
            self.extract.clone(),
            4096,
        ));
        if self.extract.is_empty() {
            p.label(
                Tone::Muted,
                format!("Enter pages 1–{}, for example 1, 3-5.", self.pages()),
            );
        } else {
            match pages::extract(&self.extract, self.pages()) {
                Err(e) => p.label(
                    Tone::Alert,
                    format!("Item {}. {}", e.token, e.code.message()),
                ),
                Ok(s) => p.label(
                    Tone::Accent,
                    format!(
                        "{}  ·  {}",
                        pages_label(s.total),
                        short(
                            &s.spans
                                .iter()
                                .map(|s| s.range())
                                .collect::<Vec<_>>()
                                .join(", "),
                            90
                        )
                    ),
                ),
            }
        }
        p.label(
            Tone::Alert,
            "Extracted files can retain hidden information. Never use extraction for redaction.",
        );
    }
    fn choices(&self, p: &mut Panel) {
        let g = self.counts();
        let tagged = self
            .items
            .iter()
            .any(|i| matches!(i.doc(), Document::Pdf { tagged: true, .. }));
        p.label(Tone::Heading, "What would you like to do?");
        let options = if g.pdf > 1 {
            vec![
                btn(Id::Merge, "Merge in order").primary().when(!tagged),
                btn(Id::Compress, "Compress separately"),
            ]
        } else if g.pdf == 1 {
            vec![
                btn(Id::Compress, "Compress").primary(),
                btn(Id::Split, "Split").when(!tagged && self.pages() > 1),
                btn(Id::Extract, "Extract pages").when(!tagged),
            ]
        } else {
            vec![
                btn(
                    Id::Optimize,
                    if g.images() > 1 {
                        "Optimize copies"
                    } else if g.png == 1 {
                        "Optimize PNG"
                    } else {
                        "Compress JPEG"
                    },
                )
                .primary(),
            ]
        };
        p.buttons(options);
        if tagged {
            p.label(Tone::Muted,"Only compression is available for tagged documents. It keeps the reading structure.");
        } else if g.pdf == 1 && self.pages() == 1 {
            p.label(Tone::Muted, "Splitting needs at least two pages.");
        }
    }
    fn settings(&self, p: &mut Panel) {
        if self.mode == Mode::Images {
            let g = self.counts();
            p.label(Tone::Alert, "Retained metadata may include location.");
            if g.png > 0 {
                p.label(Tone::Text,"PNG optimization preserves every pixel, including colors hidden by transparency.");
            }
            if g.jpeg > 0 {
                let q = self.quality.parse::<u8>().unwrap_or(85).clamp(1, 100);
                p.lines.push(Line::Input(
                    Id::Quality,
                    "JPEG quality  ·  1–100".into(),
                    self.quality.clone(),
                    3,
                ));
                p.lines.push(Line::Slider(q));
                p.check(
                    Id::Consent,
                    "I accept that JPEG re-encoding loses detail, even at 100.",
                    self.approval.lossy,
                );
            }
        } else {
            p.label(Tone::Text,"Structural compression cleans up streams without re-encoding photos. Some files may stay the same size.");
            p.check(
                Id::PdfLossy,
                "Smaller, lossy  ·  JPEG quality 75",
                self.pdf_lossy,
            );
            if self.pdf_lossy {
                p.check(
                    Id::Consent,
                    "I accept that embedded images may lose detail.",
                    self.approval.lossy,
                );
            }
        }
        if self.items.len() > 1
            && let Ok(action) = self.current()
        {
            let spec = self
                .items
                .iter()
                .map(|i| (i.path.as_path(), i.doc().format()))
                .collect::<Vec<_>>();
            if let Ok(names) = names::child_names(&action, &spec, spec.len()) {
                p.list(
                    Id::ResultNames,
                    "Proposed names in Mirelle copies",
                    names.iter().map(|s| isolated(s)).collect(),
                    self.name_index,
                    2,
                );
            }
        }
    }

    pub fn panel(&self, group: Group, all: Groups) -> Panel {
        use Mode::*;
        let n = self.items.len();
        let label = match group {
            Group::Pdf => {
                if n == 1 {
                    "PDF"
                } else {
                    "PDFs"
                }
            }
            Group::Images => {
                if n == 1 {
                    "image"
                } else {
                    "images"
                }
            }
        };
        let title = match self.mode {
            Choose => "Your files",
            Merge => "Which goes first?",
            Split => "Split into parts",
            Extract => "Extract pages",
            Compress => {
                if n == 1 {
                    "Compress PDF"
                } else {
                    "Compress separately"
                }
            }
            Images => {
                if n > 1 {
                    "Optimize copies"
                } else if all.png == 1 {
                    "Optimize PNG"
                } else {
                    "Compress JPEG"
                }
            }
        };
        let focus = match self.mode {
            Split => Id::Cut,
            Extract => Id::Range,
            Images if all.jpeg > 0 => Id::Quality,
            _ => Id::Sources,
        };
        let mut p = Panel::new(title, format!("{n} {label}"), focus);
        if all.mixed() {
            p.buttons(vec![
                btn(Id::Pdf, format!("PDFs ({})", all.pdf)).when(group != Group::Pdf),
                btn(Id::Images, format!("Images ({})", all.images())).when(group != Group::Images),
            ]);
        }
        if matches!(self.mode, Split | Extract) {
            if let Some(item) = self.items.first() {
                p.label(
                    Tone::Text,
                    format!("{}  ·  {}", leaf(&item.path), pages_label(self.pages())),
                );
            }
        } else {
            self.source_list(&mut p, all.pdf + all.images());
        }
        match self.mode {
            Choose => self.choices(&mut p),
            Merge => {}
            Split => self.cut_settings(&mut p),
            Extract => self.extraction(&mut p),
            Compress | Images => self.settings(&mut p),
        }
        if self.mode == Choose {
            if let Some((i, n)) = self.first_repeat() {
                p.label(
                    Tone::Alert,
                    format!(
                        "{} appears {n} times. Review repeats before you save.",
                        self.row_name(i)
                    ),
                );
            }
            p.footer = vec![btn(Id::Discard, "Cancel")];
            return p;
        }
        let plan = self.plan();
        if let Some((i, n)) = self.first_repeat() {
            p.check(
                Id::Repeat,
                format!("Keep all repeats. {} appears {n} times.", self.row_name(i)),
                self.approval.repeats,
            );
            p.buttons(vec![btn(Id::RemoveRepeat, "Remove repeat")]);
        } else if let Ok(plan) = &plan
            && let Some(page) = plan.repeated_page
        {
            p.check(
                Id::Repeat,
                format!("Include all repeated pages, including page {page}."),
                self.approval.repeats,
            );
        }
        if matches!(self.mode, Merge | Split | Extract) {
            p.label(
                Tone::Muted,
                "Bookmarks and document settings may be lost. Originals stay unchanged.",
            );
        }
        if let Ok(plan) = &plan {
            if let Ok(action) = self.current() {
                let name = self.suggestion(&action, plan);
                if matches!(action, Action::Split(_)) {
                    p.label(Tone::Text, format!("New folder  ·  {}", isolated(&name)));
                }
            }
        } else if let Err(e) = plan
            && !(self.mode == Split && e == Code::Cut
                || self.mode == Extract && matches!(e, Code::Range | Code::PageLimit | Code::Limit))
        {
            p.label(Tone::Alert, e.message());
        }
        let pages = plan.as_ref().map_or(0, |p| p.total_pages);
        let caption = match self.mode {
            Merge => format!("Merge {}", pages_label(pages)),
            Split if self.cuts.is_empty() => "Create PDFs".into(),
            Split => format!("Create {} PDFs", self.cuts.len() + 1),
            Extract if pages == 0 => "Extract pages".into(),
            Extract => format!("Extract {}", pages_label(pages)),
            _ => "Compare sizes…".into(),
        };
        let mut action = btn(Id::Main, caption).primary().when(self.ready().is_ok());
        if self.mode == Extract {
            // Keep all three targets still as the page count appears,
            // changes length or temporarily disappears during typing.
            action.reserve = Some(format!("Extract {}", pages_label(mirelle_core::PAGE_COUNT)));
        }
        p.footer = vec![btn(Id::Back, "Back"), btn(Id::Discard, "Cancel"), action];
        p
    }
}

/// Everything confirmed at the destination picker, frozen independently of
/// later UI changes. Only this request crosses from the STA to the broker.
pub struct Submission {
    broker: Broker,
    job: Job,
    rows: Vec<Row>,
    plan: Plan,
    action: Action,
    approval: Approval,
    target: PathBuf,
}
impl Submission {
    pub fn job(&self) -> Job {
        self.job.clone()
    }
    pub fn title(&self) -> String {
        match &self.action {
            Action::Merge => format!("Merging {}…", files(self.rows.len())),
            Action::Split(cuts) => format!("Creating {} PDFs…", cuts.len() + 1),
            Action::Extract(_) => "Extracting pages…".into(),
            _ => "Comparing sizes…".into(),
        }
    }
    pub fn initial_view(mut self, width: u32, height: u32) -> Self {
        if let [row] = self.rows.as_slice()
            && let Ok(view) = crate::viewport::Viewport::new(row.doc(), width, height)
        {
            self.job = self.job.with_first_fit(view.crop);
        }
        self
    }

    pub fn prepare(self, notify: impl FnMut(Progress)) -> Result<Review> {
        let review = self.broker.prepare(
            &self.job,
            &self.rows,
            &self.action,
            self.approval,
            &self.target,
            notify,
        )?;
        if review.plan() != &self.plan {
            self.job.cancel();
            return Err(Code::Changed);
        }
        Ok(review)
    }
}

pub struct Draft {
    pub pdf: Sheet,
    pub images: Sheet,
    pub group: Group,
    pub revision: u64,
}
impl Default for Draft {
    fn default() -> Self {
        Self {
            pdf: Sheet::default(),
            images: Sheet::default(),
            group: Group::Pdf,
            revision: 1,
        }
    }
}
impl Draft {
    pub fn confirm(&self, broker: &Broker, target: PathBuf) -> Result<Submission> {
        let sheet = self.active();
        let (plan, action) = sheet.ready()?;
        if action.group() != self.group {
            return Err(Code::Choice);
        }
        Ok(Submission {
            broker: broker.clone(),
            rows: sheet.snapshots()?,
            job: broker.job(self.revision, action.compares()),
            plan,
            action,
            approval: sheet.approval,
            target,
        })
    }
    pub fn active(&self) -> &Sheet {
        match self.group {
            Group::Pdf => &self.pdf,
            Group::Images => &self.images,
        }
    }
    pub fn edit(&mut self) -> &mut Sheet {
        match self.group {
            Group::Pdf => &mut self.pdf,
            Group::Images => &mut self.images,
        }
    }
    pub fn count(&self) -> usize {
        self.pdf.items.len() + self.images.items.len()
    }
    pub fn snapshots(&self) -> Result<Vec<Row>> {
        let mut r = self.pdf.snapshots()?;
        r.extend(self.images.snapshots()?);
        Ok(r)
    }
    pub fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1).max(1);
        if self.active().items.is_empty() {
            self.group = if self.pdf.items.is_empty() && !self.images.items.is_empty() {
                Group::Images
            } else {
                Group::Pdf
            }
        }
    }
    pub fn accept(&mut self, items: Vec<Item>, append: bool) {
        if !append {
            self.pdf = Sheet::default();
            self.images = Sheet::default();
            self.group = Group::Pdf;
        }
        for item in items {
            if item.doc().format() == Format::Pdf {
                self.pdf.push(item);
            } else {
                self.images.push(item);
            }
        }
        self.changed();
    }
    pub fn retire(&mut self) {
        *self.edit() = Sheet::default();
        self.changed();
    }
    pub fn panel(&self) -> Panel {
        let mut g = self.images.counts();
        g.pdf = self.pdf.items.len();
        self.active().panel(self.group, g)
    }
}
