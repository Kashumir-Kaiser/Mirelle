//! Coordinates are always expressed in the orientation-corrected source image.
//! The worker samples once. At zoom > 100% the view magnifies the sampled pixels.
#![forbid(unsafe_code)]
use mirelle_broker::Crop;
use mirelle_core::{CROP, Code, Document, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Fit,
    Actual,
    Closer,
    Further,
    Pan(i32, i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Viewport {
    pub crop: Crop,
    pub scale: u32,
    pub width: u32,
    pub height: u32,
    pub fit: bool,
}
impl Viewport {
    pub fn new(doc: Document, width: u32, height: u32) -> Result<Self> {
        let (w, h) = doc.dimensions().ok_or(Code::Choice)?;
        doc.validate()?;
        let width = width.clamp(1, CROP);
        let height = height.clamp(1, CROP);
        let scale = (width * 10_000 / w)
            .min(height * 10_000 / h)
            .clamp(1, 10_000);
        let crop = Crop {
            x: 0,
            y: 0,
            width: w,
            height: h,
            out_width: (w * scale / 10_000).clamp(1, width),
            out_height: (h * scale / 10_000).clamp(1, height),
        };
        crop.length(doc)?;
        Ok(Self {
            crop,
            scale,
            width,
            height,
            fit: true,
        })
    }

    pub fn change(self, doc: Document, op: Change) -> Result<Self> {
        let fit = Self::new(doc, self.width, self.height)?;
        let (w, h) = (fit.crop.width, fit.crop.height);
        let step = |n: u32, i: i32| i.saturating_mul((n / 4).max(1) as i32);
        let (scale, dx, dy) = match op {
            Change::Fit => return Ok(fit),
            Change::Actual => (10_000, 0, 0),
            Change::Closer => ((self.scale * 2).min(80_000), 0, 0),
            Change::Further if self.scale / 2 <= fit.scale => return Ok(fit),
            Change::Further => (self.scale / 2, 0, 0),
            Change::Pan(x, y) => (
                self.scale,
                step(self.crop.width, x),
                step(self.crop.height, y),
            ),
        };
        if scale <= fit.scale && fit.scale == 10_000
            || scale < fit.scale
            || matches!(op, Change::Pan(..)) && self.fit
        {
            return Ok(fit);
        }
        let width = (self.width * 10_000 / scale).clamp(1, w);
        let height = (self.height * 10_000 / scale).clamp(1, h);
        let pos = |p: u32, old: u32, new: u32, limit: u32, d: i32| {
            (p as i64 + (old as i64 - new as i64) / 2 + d as i64).clamp(0, (limit - new) as i64)
                as u32
        };
        let crop = Crop {
            x: pos(self.crop.x, self.crop.width, width, w, dx),
            y: pos(self.crop.y, self.crop.height, height, h, dy),
            width,
            height,
            out_width: (width * scale / 10_000).clamp(1, width.min(self.width)),
            out_height: (height * scale / 10_000).clamp(1, height.min(self.height)),
        };
        crop.length(doc)?;
        Ok(Self {
            crop,
            scale,
            fit: false,
            ..self
        })
    }

    pub fn label(self) -> String {
        if self.fit {
            "Fit".into()
        } else {
            format!(
                "{:.1}% · {}, {}",
                self.scale as f64 / 100.,
                self.crop.x,
                self.crop.y
            )
        }
    }

    pub fn drawn(self) -> (i32, i32) {
        let scale = self.scale.max(10_000);
        let n = |d: u32| ((d * scale + 5_000) / 10_000).max(1) as i32;
        (n(self.crop.out_width), n(self.crop.out_height))
    }
}
