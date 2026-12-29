//! One length-delimited command and exactly one matching reply per process.
//! A private inbox and an independently checked outbox avoid ambient pipe handles.
#![forbid(unsafe_code)]
use mirelle_core::{Code, Document, Format, Recipe, Result, state::Ticket};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{Read, Write};
use std::path::PathBuf;

mod detail;
pub use detail::{BLOCK_ROWS, Band, ROWS, raster_bytes};

pub const VERSION: u16 = 2;
pub const CONTROL_MAX: usize = 64 * 1024;
pub const REQUEST: &str = "in/request.bin";
pub const RESPONSE: &str = "out/response.bin";
pub const PIXELS: &str = "out/pair.bgra";

pub fn input(slot: usize, format: Format) -> PathBuf {
    PathBuf::from("in").join(format!("s{slot:04}.{}", format.extension()))
}
pub fn candidate(format: Format, writing: bool) -> PathBuf {
    PathBuf::from(if writing { "out" } else { "in" })
        .join(format!("candidate.{}", format.extension()))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stamp {
    version: u16,
    job: u64,
    revision: u64,
    seq: u32,
}
impl Stamp {
    pub fn new(ticket: Ticket, seq: u32) -> Self {
        Self {
            version: VERSION,
            job: ticket.job,
            revision: ticket.revision,
            seq,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Crop {
    /// Region in orientation-corrected source pixels. The preview never upscales.
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub out_width: u32,
    pub out_height: u32,
}

impl Crop {
    pub fn fit(doc: Document, side: u32) -> Result<Self> {
        let (width, height) = doc.dimensions().ok_or(Code::Choice)?;
        doc.validate()?;
        if side == 0 || side > mirelle_core::CROP {
            return Err(Code::Limit);
        }
        let denom = width.max(height).max(side);
        Ok(Self {
            x: 0,
            y: 0,
            width,
            height,
            out_width: (width * side / denom).max(1),
            out_height: (height * side / denom).max(1),
        })
    }
    pub fn length(self, doc: Document) -> Result<usize> {
        let (width, height) = doc.dimensions().ok_or(Code::Protocol)?;
        doc.validate()?;
        if self.x.checked_add(self.width).is_none_or(|x| x > width)
            || self.y.checked_add(self.height).is_none_or(|y| y > height)
            || self.out_width > self.width.min(mirelle_core::CROP)
            || self.out_height > self.height.min(mirelle_core::CROP)
            || self.out_width == 0
            || self.out_height == 0
        {
            return Err(Code::Protocol);
        }
        Ok(self.out_width as usize * self.out_height as usize * 8)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub enum Task {
    Inspect(Format),
    Create {
        recipe: Recipe,
        sources: Vec<Document>,
    },
    Validate {
        recipe: Recipe,
        sources: Vec<Document>,
    },
    /// Validate a single JPEG and provide the first fit from the
    /// independently reopened originals and candidate.
    ValidateFit {
        recipe: Recipe,
        source: Document,
        crop: Crop,
    },
    IndexedFit {
        validate: Option<Recipe>,
        source: Document,
        crop: Crop,
    },
    BandPreview {
        source: Document,
        crop: Crop,
    },
    Preview {
        source: Document,
        crop: Crop,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub stamp: Stamp,
    pub task: Task,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Outcome {
    Inspected(Document),
    Created,
    Verified,
    Preview,
    Failed(Code),
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    pub stamp: Stamp,
    pub outcome: Outcome,
}

impl Command {
    pub fn verify(&self) -> Result<()> {
        if self.stamp.version != VERSION || self.stamp.job == 0 || self.stamp.seq == 0 {
            return Err(Code::Protocol);
        }
        match &self.task {
            Task::Inspect(_) => {}
            Task::Create { recipe, sources } | Task::Validate { recipe, sources } => {
                recipe.validate(sources)?;
            }
            Task::ValidateFit {
                recipe,
                source,
                crop,
            } => {
                if !matches!(recipe, Recipe::Jpeg { slot: 0, .. })
                    || recipe.validate(&[*source])? != *source
                    || crop.fit_detail(*source)?.is_none()
                {
                    return Err(Code::Protocol);
                }
                crop.response_bytes(*source)?;
            }
            Task::IndexedFit {
                validate,
                source,
                crop,
            } => {
                crop.indexed_bytes(*source)?;
                if let Some(recipe) = validate
                    && (!matches!(recipe, Recipe::Jpeg { slot: 0, .. })
                        || recipe.validate(&[*source])? != *source)
                {
                    return Err(Code::Protocol);
                }
            }
            Task::BandPreview { source, crop } => {
                Band::new(*source, *crop)?;
            }
            Task::Preview { source, crop } => {
                crop.response_bytes(*source)?;
            }
        }
        Ok(())
    }

    pub fn accept(&self, reply: Reply) -> Result<Outcome> {
        self.verify()?;
        if self.stamp != reply.stamp {
            return Err(Code::Protocol);
        }
        match (&self.task, reply.outcome) {
            (Task::Inspect(fmt), Outcome::Inspected(doc)) if *fmt == doc.format() => {
                doc.validate()?
            }
            (Task::Create { .. }, Outcome::Created)
            | (Task::Validate { .. } | Task::ValidateFit { .. }, Outcome::Verified)
            | (
                Task::IndexedFit {
                    validate: Some(_), ..
                },
                Outcome::Verified,
            )
            | (
                Task::IndexedFit { validate: None, .. }
                | Task::BandPreview { .. }
                | Task::Preview { .. },
                Outcome::Preview,
            ) => {}
            (
                _,
                Outcome::Failed(
                    code @ (Code::Unsupported
                    | Code::Metadata
                    | Code::Limit
                    | Code::FileSize
                    | Code::ImageLimit
                    | Code::PageLimit
                    | Code::Protected
                    | Code::Complex
                    | Code::Tagged
                    | Code::PdfWarning
                    | Code::Codec
                    | Code::Invalid
                    | Code::NoSpace
                    | Code::Protocol
                    | Code::Worker
                    | Code::Access
                    | Code::Timeout),
                ),
            ) => return Err(code),
            _ => return Err(Code::Protocol),
        }
        Ok(reply.outcome)
    }
}

pub fn encode<T: Serialize>(mut sink: impl Write, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec(value).map_err(|_| Code::Protocol)?;
    if bytes.len() > CONTROL_MAX {
        return Err(Code::Limit);
    }
    sink.write_all(&(bytes.len() as u32).to_le_bytes())?;
    sink.write_all(&bytes)?;
    Ok(())
}

pub fn decode<T: DeserializeOwned>(mut src: impl Read) -> Result<T> {
    let mut header = [0u8; 4];
    src.read_exact(&mut header).map_err(|_| Code::Protocol)?;
    let len = u32::from_le_bytes(header) as usize;
    if len == 0 || len > CONTROL_MAX {
        return Err(Code::Protocol);
    }
    let mut buf = vec![0; len];
    src.read_exact(&mut buf).map_err(|_| Code::Protocol)?;
    if src.read(&mut [0u8; 1]).map_err(|_| Code::Protocol)? != 0 {
        return Err(Code::Protocol);
    }
    serde_json::from_slice(&buf).map_err(|_| Code::Protocol)
}

#[cfg(test)]
mod tests;
