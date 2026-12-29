use crate::{
    Code, PAGE_COUNT, ROWS, Result, SPANS,
    pages::{self, Span},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Format {
    Pdf,
    Png,
    Jpeg,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Png => "png",
            Self::Jpeg => "jpg",
        }
    }

    pub fn from_extension(s: &str) -> Result<Self> {
        match s.to_ascii_lowercase().as_str() {
            "pdf" => Ok(Self::Pdf),
            "png" => Ok(Self::Png),
            "jpg" | "jpeg" | "jpe" => Ok(Self::Jpeg),
            _ => Err(Code::Unsupported),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub enum Document {
    Pdf {
        pages: u32,
        tagged: bool,
    },
    Png {
        width: u32,
        height: u32,
    },
    Jpeg {
        width: u32,
        height: u32,
        orientation: u8,
    },
}

impl Document {
    pub fn format(self) -> Format {
        match self {
            Self::Pdf { .. } => Format::Pdf,
            Self::Png { .. } => Format::Png,
            Self::Jpeg { .. } => Format::Jpeg,
        }
    }

    pub fn validate(self) -> Result<()> {
        match self {
            Self::Pdf { pages, .. } if !(1..=PAGE_COUNT).contains(&pages) => Err(Code::PageLimit),
            Self::Jpeg { orientation, .. } if !(1..=8).contains(&orientation) => {
                Err(Code::Metadata)
            }
            Self::Png { width, height } | Self::Jpeg { width, height, .. }
                if !crate::valid_dimensions(width, height) =>
            {
                Err(Code::ImageLimit)
            }
            _ => Ok(()),
        }
    }

    pub fn dimensions(self) -> Option<(u32, u32)> {
        match self {
            Self::Pdf { .. } => None,
            Self::Jpeg {
                width,
                height,
                orientation: 5..=8,
            } => Some((height, width)),
            Self::Png { width, height } | Self::Jpeg { width, height, .. } => Some((width, height)),
        }
    }
    pub fn page_count(self) -> u32 {
        if let Self::Pdf { pages, .. } = self {
            pages
        } else {
            0
        }
    }
}

/// Source identifies an immutable snapshot. Row identifies one occurrence of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub row: u64,
    pub source: u64,
    pub document: Document,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Pdf,
    Images,
}
impl Group {
    pub fn includes(self, doc: Document) -> bool {
        (self == Self::Pdf) == (doc.format() == Format::Pdf)
    }
}

#[derive(Default, Debug, Clone, Copy, Eq, PartialEq)]
pub struct Groups {
    pub pdf: usize,
    pub png: usize,
    pub jpeg: usize,
}

impl Groups {
    pub fn count(docs: impl IntoIterator<Item = Document>) -> Self {
        let mut groups = Self::default();
        for doc in docs {
            match doc {
                Document::Pdf { .. } => groups.pdf += 1,
                Document::Png { .. } => groups.png += 1,
                Document::Jpeg { .. } => groups.jpeg += 1,
            }
        }
        groups
    }
    pub fn images(self) -> usize {
        self.png + self.jpeg
    }
    pub fn mixed(self) -> bool {
        self.pdf > 0 && self.images() > 0
    }
    pub fn choices(self, group: Group) -> Vec<Action> {
        match group {
            Group::Pdf if self.pdf == 1 => vec![
                Action::Compress { lossy: false },
                Action::Split(vec![]),
                Action::Extract(String::new()),
            ],
            Group::Pdf if self.pdf > 1 => vec![Action::Merge, Action::Compress { lossy: false }],
            Group::Images if self.images() > 0 => vec![Action::Images { quality: 85 }],
            _ => vec![],
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Action {
    Merge,
    Split(Vec<u32>),
    Extract(String),
    Compress { lossy: bool },
    Images { quality: u8 },
}

impl Action {
    pub fn compares(&self) -> bool {
        matches!(self, Self::Compress { .. } | Self::Images { .. })
    }
    pub fn group(&self) -> Group {
        if matches!(self, Self::Images { .. }) {
            Group::Images
        } else {
            Group::Pdf
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub enum Recipe {
    Assemble(Vec<Span>),
    Compress { slot: u16, lossy: bool },
    Optimize { slot: u16 },
    Jpeg { slot: u16, quality: u8 },
}

impl Recipe {
    pub fn format(&self) -> Format {
        match self {
            Self::Assemble(_) | Self::Compress { .. } => Format::Pdf,
            Self::Optimize { .. } => Format::Png,
            Self::Jpeg { .. } => Format::Jpeg,
        }
    }

    /// Revalidate even a plan decoded at the other side of the process boundary.
    pub fn validate(&self, sources: &[Document]) -> Result<Document> {
        if sources.is_empty() || sources.len() > ROWS {
            return Err(Code::Limit);
        }
        let source = |slot: u16| -> Result<Document> {
            let doc = *sources.get(slot as usize).ok_or(Code::Choice)?;
            doc.validate()?;
            if doc.format() != self.format() {
                return Err(Code::Choice);
            }
            Ok(doc)
        };
        match self {
            Self::Assemble(spans) => {
                if spans.is_empty() || spans.len() > SPANS {
                    return Err(Code::Limit);
                }
                let mut total = 0;
                for &span in spans {
                    let doc = source(span.slot)?;
                    if matches!(doc, Document::Pdf { tagged: true, .. }) {
                        return Err(Code::Tagged);
                    }
                    if span.last > doc.page_count() {
                        return Err(Code::Range);
                    }
                    total += span.pages()?;
                    if total > PAGE_COUNT {
                        return Err(Code::PageLimit);
                    }
                }
                Ok(Document::Pdf {
                    pages: total,
                    tagged: false,
                })
            }
            Self::Jpeg { quality, .. } if !(1..=100).contains(quality) => Err(Code::Quality),
            Self::Compress { slot, .. } | Self::Optimize { slot } | Self::Jpeg { slot, .. } => {
                source(*slot)
            }
        }
    }

    pub fn slots(&self) -> Vec<usize> {
        match self {
            Self::Assemble(spans) => {
                let mut slots = spans.iter().map(|s| s.slot as usize).collect::<Vec<_>>();
                slots.sort_unstable();
                slots.dedup();
                slots
            }
            Self::Compress { slot, .. } | Self::Optimize { slot } | Self::Jpeg { slot, .. } => {
                vec![*slot as usize]
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Output {
    pub recipe: Recipe,
    pub expected: Document,
}

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq)]
pub struct Approval {
    pub repeats: bool,
    pub lossy: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Plan {
    pub outputs: Vec<Output>,
    pub total_pages: u32,
    pub repeated_source: bool,
    pub repeated_page: Option<u32>,
    pub lossy: bool,
}

impl Plan {
    pub fn requires_repeat(&self) -> bool {
        self.repeated_source || self.repeated_page.is_some()
    }

    pub fn check(&self, approval: Approval) -> Result<()> {
        if self.requires_repeat() && !approval.repeats {
            return Err(Code::Repeat);
        }
        if self.lossy && !approval.lossy {
            return Err(Code::Lossy);
        }
        Ok(())
    }

    pub fn build(rows: &[Entry], action: &Action) -> Result<Self> {
        if rows.is_empty() {
            return Err(Code::Choice);
        }
        if rows.len() > ROWS {
            return Err(Code::TooMany);
        }
        let mut repeated_source = false;
        let mut repeated_page = None;
        let mut lossy = false;
        let mut sources = Vec::with_capacity(rows.len());
        for (i, row) in rows.iter().enumerate() {
            row.document.validate()?;
            if !action.group().includes(row.document) {
                return Err(Code::Choice);
            }
            sources.push(row.document);
            for prev in &rows[..i] {
                if prev.row == row.row {
                    return Err(Code::Choice);
                }
                if prev.source == row.source {
                    if prev.document != row.document {
                        return Err(Code::Changed);
                    }
                    repeated_source = true;
                }
            }
        }
        let pages = rows[0].document.page_count();
        let recipes: Vec<Recipe> = match action {
            Action::Merge if rows.len() >= 2 => {
                let spans = rows
                    .iter()
                    .enumerate()
                    .map(|(i, row)| Span {
                        // Every row contributes its pages, even when one private
                        // worker alias can serve multiple occurrences.
                        slot: rows[..i]
                            .iter()
                            .position(|prior| prior.source == row.source)
                            .unwrap_or(i) as u16,
                        first: 1,
                        last: row.document.page_count(),
                    })
                    .collect();
                vec![Recipe::Assemble(spans)]
            }
            Action::Split(cuts) if rows.len() == 1 => pages::split(cuts, pages)?
                .into_iter()
                .map(|s| Recipe::Assemble(vec![s]))
                .collect(),
            Action::Extract(text) if rows.len() == 1 => {
                let sel = pages::extract(text, pages).map_err(|e| e.code)?;
                repeated_page = sel.repeated_page;
                vec![Recipe::Assemble(sel.spans)]
            }
            Action::Compress { lossy: opt } => {
                lossy = *opt;
                (0..rows.len() as u16)
                    .map(|slot| Recipe::Compress { slot, lossy })
                    .collect()
            }
            Action::Images { quality } => rows
                .iter()
                .enumerate()
                .map(|(i, row)| {
                    let slot = i as u16;
                    if row.document.format() == Format::Jpeg {
                        lossy = true;
                        Recipe::Jpeg {
                            slot,
                            quality: *quality,
                        }
                    } else {
                        Recipe::Optimize { slot }
                    }
                })
                .collect(),
            _ => return Err(Code::Choice),
        };
        let mut total_pages = 0;
        let mut outputs = Vec::with_capacity(recipes.len());
        for recipe in recipes {
            let expected = recipe.validate(&sources)?;
            total_pages += expected.page_count();
            if total_pages > PAGE_COUNT {
                return Err(Code::PageLimit);
            }
            outputs.push(Output { recipe, expected });
        }
        Ok(Self {
            outputs,
            total_pages,
            repeated_source,
            repeated_page,
            lossy,
        })
    }
}

pub fn move_row<T>(rows: &mut [T], from: usize, to: usize) -> bool {
    if from >= rows.len() || to >= rows.len() || from == to {
        return false;
    }
    // At most 99 adjacent swaps. Only the moved occurrence crosses another row.
    let mut at = from;
    while at != to {
        let next = if at < to { at + 1 } else { at - 1 };
        rows.swap(at, next);
        at = next;
    }
    true
}
