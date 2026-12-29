//! Bounded JPEG detail for switching to 100% and making short pans.
//! Both endpoints derive the byte layout from the verified command.
use crate::Crop;
use mirelle_core::{Code, Document, Result};

// At most one unscaled area per review. Even two full 704 x 704 pairs
// occupy only 7,929,856 bytes. Each pair is two four-channel pictures.
const EDGE: u32 = 704;

impl Crop {
    /// Return an optional actual-size view at the center of a JPEG fit.
    /// The decoder already needs the entire raster for this operation.
    pub fn fit_detail(self, doc: Document) -> Result<Option<Self>> {
        self.length(doc)?;
        if !matches!(doc, Document::Jpeg { .. })
            || doc.dimensions() != Some((self.width, self.height))
            || self.width * self.height < 1_000_000
            || self.out_width.max(self.out_height) > 512
        {
            return Ok(None);
        }
        let edge = (3 * self.out_width.max(self.out_height)).clamp(384, EDGE);
        let width = edge.min(self.width);
        let height = edge.min(self.height);
        Ok(Some(Self {
            x: (self.width - width) / 2,
            y: (self.height - height) / 2,
            width,
            height,
            out_width: width,
            out_height: height,
        }))
    }

    /// Format v2 writes the requested view, optionally followed by the
    /// center detail, first for the source and then for the candidate.
    pub fn response_bytes(self, doc: Document) -> Result<usize> {
        let view = self.length(doc)?;
        let detail = self
            .fit_detail(doc)?
            .map_or(Ok(0), |area| area.length(doc))?;
        let bytes = view + detail;
        if bytes > 8 << 20 {
            return Err(Code::Limit);
        }
        Ok(bytes)
    }
}

// Private working storage for the selected JPEG only. The display response
// remains bounded independently. Never trust geometry supplied by a decoder.
pub const ROWS: &str = "in/rows.bin";
pub const BLOCK_ROWS: u32 = 32;

pub fn raster_bytes(doc: Document) -> Result<u64> {
    doc.validate()?;
    let Document::Jpeg { width, height, .. } = doc else {
        return Err(Code::Protocol);
    };
    let n = u64::from(width) * u64::from(height);
    if !(4_000_000..=16_000_000).contains(&n) || width.max(height) > 8192 {
        return Err(Code::Protocol);
    }
    Ok(n * 3)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Band {
    pub x: u32,
    pub width: u32,
    pub y: u32,
    pub rows: u32,
}
impl Band {
    pub fn bytes(self) -> u64 {
        u64::from(self.rows) * u64::from(self.width) * 3
    }
    pub fn new(doc: Document, crop: Crop) -> Result<Self> {
        raster_bytes(doc)?;
        crop.length(doc)?;
        let Document::Jpeg {
            width,
            height,
            orientation,
        } = doc
        else {
            return Err(Code::Protocol);
        };
        if crop.width.max(crop.height) > 704
            || crop.width != crop.out_width
            || crop.height != crop.out_height
        {
            return Err(Code::Protocol);
        }
        let (pos, count) = if orientation < 5 {
            (crop.y, crop.height)
        } else {
            (crop.x, crop.width)
        };
        let start = if matches!(orientation, 3 | 4 | 6 | 7) {
            height - pos - count
        } else {
            pos
        };
        let y = start / BLOCK_ROWS * BLOCK_ROWS;
        let end = (start + count).next_multiple_of(BLOCK_ROWS).min(height);
        let (column, span) = if orientation < 5 {
            (crop.x, crop.width)
        } else {
            (crop.y, crop.height)
        };
        let x = if matches!(orientation, 2 | 3 | 7 | 8) {
            width - column - span
        } else {
            column
        };
        Ok(Self {
            x,
            width: span,
            y,
            rows: end - y,
        })
    }
}

impl Crop {
    pub fn indexed_bytes(self, doc: Document) -> Result<u64> {
        if self.fit_detail(doc)?.is_none() {
            return Err(Code::Protocol);
        }
        Ok(self.response_bytes(doc)? as u64 + 2 * raster_bytes(doc)?)
    }
}
