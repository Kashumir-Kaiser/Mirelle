use mirelle_core::{Code, Document, Result, checked_buffer};
use mirelle_wire::Crop;

/// A checked rectangle in the stored (before EXIF orientation) raster.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

fn raw(x: u32, y: u32, width: u32, height: u32, orientation: u8) -> (u32, u32) {
    let w = width - 1;
    let h = height - 1;
    match orientation {
        2 => (w - x, y),
        3 => (w - x, h - y),
        4 => (x, h - y),
        5 => (y, x),
        6 => (y, h - x),
        7 => (w - y, h - x),
        8 => (w - y, x),
        _ => (x, y),
    }
}
impl Region {
    pub(super) fn full(width: u32, height: u32) -> Self {
        Self {
            x: 0,
            y: 0,
            width,
            height,
        }
    }

    fn contains(self, other: Self) -> bool {
        self.x <= other.x
            && self.y <= other.y
            && other
                .x
                .checked_add(other.width)
                .is_some_and(|right| self.x.checked_add(self.width).is_some_and(|r| right <= r))
            && other
                .y
                .checked_add(other.height)
                .is_some_and(|bottom| self.y.checked_add(self.height).is_some_and(|b| bottom <= b))
    }

    fn needed(doc: Document, crop: Crop) -> Result<(Self, u32, u32, u8)> {
        crop.length(doc)?;
        let (w, h, o) = match doc {
            Document::Jpeg {
                width,
                height,
                orientation,
            } => (width, height, orientation),
            Document::Png { width, height } => (width, height, 1),
            _ => return Err(Code::Invalid),
        };
        let (x0, y0) = raw(crop.x, crop.y, w, h, o);
        let (x1, y1) = raw(crop.x + crop.width - 1, crop.y + crop.height - 1, w, h, o);
        Ok((
            Self {
                x: x0.min(x1),
                y: y0.min(y1),
                width: x0.abs_diff(x1) + 1,
                height: y0.abs_diff(y1) + 1,
            },
            w,
            h,
            o,
        ))
    }

    /// Pad the JPEG window for chroma interpolation and align the left edge
    /// to a complete MCU. The final crop still uses the exact display pixels.
    pub(super) fn jpeg(doc: Document, crop: Crop) -> Result<Self> {
        let (r, w, h, _) = Self::needed(doc, crop)?;
        let x = r.x.saturating_sub(32) / 32 * 32;
        let y = r.y.saturating_sub(32) / 32 * 32;
        Ok(Self {
            x,
            y,
            width: (r.x + r.width + 32).next_multiple_of(32).min(w) - x,
            height: (r.y + r.height + 32).next_multiple_of(32).min(h) - y,
        })
    }
}
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Raster {
    pub width: u32,
    pub height: u32,
    pub channels: u32,
    // RGB or straight RGBA. Windows JPEG surfaces use BGR.
    pub blue_first: bool,
    pub key: Option<[u8; 3]>,
    pub bytes: Vec<u8>,
}
impl Raster {
    pub fn check(&self) -> Result<()> {
        if !matches!(self.channels, 3 | 4) {
            return Err(Code::Invalid);
        }
        let stride = self
            .width
            .checked_mul(self.channels)
            .ok_or(Code::ImageLimit)?;
        if checked_buffer(
            self.width,
            self.height,
            stride,
            self.channels,
            self.bytes.len(),
        )? != self.bytes.len()
        {
            return Err(Code::Invalid);
        }
        Ok(())
    }
    fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let index = ((y * self.width + x) * self.channels) as usize;
        let (a, b, c) = (
            self.bytes[index],
            self.bytes[index + 1],
            self.bytes[index + 2],
        );
        let alpha = if self.channels == 4 {
            self.bytes[index + 3]
        } else if self.key == Some([a, b, c]) {
            0
        } else {
            255
        };
        if self.blue_first {
            [a, b, c, alpha]
        } else {
            [c, b, a, alpha]
        }
    }
    /// Box sample in display coordinates. Accumulate premultiplied components
    /// for downscaling, then flatten over a fixed checker. The encoded and
    /// losslessly compared samples remain straight, including alpha-zero RGB.
    pub fn sample(&self, doc: Document, crop: Crop, output: &mut Vec<u8>) -> Result<()> {
        self.sample_region(doc, crop, Region::full(self.width, self.height), output)
    }

    pub fn sample_region(
        &self,
        doc: Document,
        crop: Crop,
        region: Region,
        output: &mut Vec<u8>,
    ) -> Result<()> {
        self.check()?;
        let (needed, w, h, orientation) = Region::needed(doc, crop)?;
        if (self.width, self.height) != (region.width, region.height)
            || !Region::full(w, h).contains(region)
            || !region.contains(needed)
        {
            return Err(Code::Invalid);
        }
        if self.channels == 3 && self.key.is_none() {
            self.opaque(crop, region, (w, h, orientation), output);
        } else {
            self.composite(crop, region, (w, h, orientation), output);
        }
        Ok(())
    }

    // Every EXIF transform maps a rectangle to an axis-aligned rectangle.
    // For an opaque RGB box we can sum contiguous rows in any order. Apply
    // orientation to two corners and channel order once to the resulting
    // average. With constant alpha 255 the 8-bit rounding is identical.
    fn opaque(
        &self,
        crop: Crop,
        region: Region,
        (w, h, orientation): (u32, u32, u8),
        output: &mut Vec<u8>,
    ) {
        if (crop.width, crop.height) == (crop.out_width, crop.out_height) {
            for y in crop.y..crop.y + crop.height {
                for x in crop.x..crop.x + crop.width {
                    let (px, py) = raw(x, y, w, h, orientation);
                    output.extend_from_slice(&self.pixel(px - region.x, py - region.y));
                }
            }
            return;
        }
        let stride = self.width as usize * 3;
        for oy in 0..crop.out_height {
            let y0 = crop.y + oy * crop.height / crop.out_height;
            let y1 = crop.y + (oy + 1) * crop.height / crop.out_height;
            for ox in 0..crop.out_width {
                let x0 = crop.x + ox * crop.width / crop.out_width;
                let x1 = crop.x + (ox + 1) * crop.width / crop.out_width;
                let (a, b) = raw(x0, y0, w, h, orientation);
                let (c, d) = raw(x1 - 1, y1 - 1, w, h, orientation);
                let left = (a.min(c) - region.x) as usize * 3;
                let right = (a.max(c) - region.x + 1) as usize * 3;
                let mut sums = [0u64; 3];
                for row in b.min(d)..=b.max(d) {
                    let offset = (row - region.y) as usize * stride;
                    let bytes = &self.bytes[offset + left..offset + right];
                    for pixel in bytes.as_chunks::<3>().0 {
                        for k in 0..3 {
                            sums[k] += u64::from(pixel[k]);
                        }
                    }
                }
                let count = u64::from((x1 - x0) * (y1 - y0));
                let mut color = sums.map(|sum| ((sum + count / 2) / count) as u8);
                if !self.blue_first {
                    color.swap(0, 2);
                }
                output.extend_from_slice(&color);
                output.push(255);
            }
        }
    }

    fn composite(
        &self,
        crop: Crop,
        region: Region,
        (w, h, orientation): (u32, u32, u8),
        output: &mut Vec<u8>,
    ) {
        for oy in 0..crop.out_height {
            let y0 = crop.y + oy * crop.height / crop.out_height;
            let y1 = crop.y + (oy + 1) * crop.height / crop.out_height;
            for ox in 0..crop.out_width {
                let x0 = crop.x + ox * crop.width / crop.out_width;
                let x1 = crop.x + (ox + 1) * crop.width / crop.out_width;
                let mut sum = [0u64; 3];
                let mut alpha = 0u64;
                for y in y0..y1 {
                    for x in x0..x1 {
                        let (px, py) = raw(x, y, w, h, orientation);
                        let rgba = self.pixel(px - region.x, py - region.y);
                        let a = rgba[3] as u64;
                        alpha += a;
                        for k in 0..3 {
                            sum[k] += a * rgba[k] as u64;
                        }
                    }
                }
                let total = 255 * ((x1 - x0) * (y1 - y0)) as u64;
                let background = if ((ox / 8) ^ (oy / 8)) & 1 == 0 {
                    246
                } else {
                    208
                };
                for channel in sum {
                    output
                        .push(((channel + (total - alpha) * background + total / 2) / total) as u8);
                }
                output.push(255);
            }
        }
    }
}

#[cfg(test)]
#[path = "raster_tests.rs"]
mod tests;

#[cfg(test)]
mod sampling;
