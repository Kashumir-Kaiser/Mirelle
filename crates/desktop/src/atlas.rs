//! Exact, random-access artwork. Shared by the asset builder and the reader.
//! The map names a 32-pixel strip for each position, in raster order. No
//! previous frame, runtime image parser or full-size intermediate is needed.
#![forbid(unsafe_code)]

pub const SIDE: usize = 384;
pub const STRIP: usize = 32 * 4;
const ROW: usize = SIDE * 4;
const MAP_ROW: usize = (ROW / STRIP) * 2;
const MAP_FRAME: usize = SIDE * MAP_ROW;
const _: () = assert!(ROW.is_multiple_of(STRIP));

#[derive(Clone, Copy)]
pub struct Atlas<'a> {
    pub strips: &'a [u8],
    pub index: &'a [u8],
}

struct Frame<'a> {
    strips: &'a [[u8; STRIP]],
    rows: &'a [[u8; MAP_ROW]],
}

impl<'a> Atlas<'a> {
    fn frame(self, number: usize) -> Option<Frame<'a>> {
        let (strips, tail) = self.strips.as_chunks::<STRIP>();
        if !tail.is_empty() || !self.index.len().is_multiple_of(MAP_FRAME) {
            return None;
        }
        let map = self.index.as_chunks::<MAP_FRAME>().0.get(number)?;
        Some(Frame {
            strips,
            rows: map.as_chunks::<MAP_ROW>().0,
        })
    }
}

impl Frame<'_> {
    fn row(&self, y: usize, dst: &mut [u8; ROW]) -> Option<()> {
        let indices = self.rows.get(y)?.as_chunks::<2>().0;
        for (block, &id) in dst.as_chunks_mut::<STRIP>().0.iter_mut().zip(indices) {
            *block = *self.strips.get(u16::from_le_bytes(id) as usize)?;
        }
        Some(())
    }
}

#[derive(Clone, Copy)]
struct Axis {
    left: usize,
    right: usize,
    weight: u32,
}

impl Axis {
    // Pixel centers, clamped at both edges. A common 8-bit fraction on each
    // axis preserves the original round-to-nearest rule on premultiplied data.
    fn at(i: usize, side: usize) -> Self {
        let value = (((2 * i + 1) * SIDE * 128 / side).saturating_sub(128)).min((SIDE - 1) * 256);
        let left = value >> 8;
        Self {
            left,
            right: (left + 1).min(SIDE - 1),
            weight: (value & 255) as u32,
        }
    }

    fn blend(self, row: &[u8; ROW], k: usize) -> u32 {
        row[self.left * 4 + k] as u32 * (256 - self.weight)
            + row[self.right * 4 + k] as u32 * self.weight
    }
}

/// Coordinates are computed once per DIB, including across unrelated clips.
pub struct Scale {
    side: usize,
    axis: Box<[Axis]>,
}

impl Scale {
    pub fn side(&self) -> usize {
        self.side
    }

    pub fn new(side: usize) -> Option<Self> {
        if !(1..=1536).contains(&side) {
            return None;
        }
        let axis = if side == SIDE {
            Box::default()
        } else {
            (0..side).map(|i| Axis::at(i, side)).collect()
        };
        Some(Self { side, axis })
    }

    /// Return the half-open destination rectangle that can differ between
    /// these two drawings. Compare only the index and changed strips.
    /// Callers must use a full update without a previously presented frame.
    pub fn changed_rect(&self, atlas: Atlas<'_>, from: usize, to: usize) -> Option<[i32; 4]> {
        let before = atlas.frame(from)?;
        let after = atlas.frame(to)?;
        let (mut left, mut top, mut right, mut bottom) = (SIDE, SIDE, 0, 0);
        for (y, (a, b)) in before.rows.iter().zip(after.rows).enumerate() {
            if a == b {
                continue;
            }
            let ids = a.as_chunks::<2>().0.iter().zip(b.as_chunks::<2>().0);
            for (block, (&first, &last)) in ids.enumerate() {
                if first == last {
                    continue;
                }
                let pixels = |id| {
                    let strip = atlas
                        .strips
                        .as_chunks::<STRIP>()
                        .0
                        .get(u16::from_le_bytes(id) as usize)?;
                    Some(strip.as_chunks::<4>().0)
                };
                for (n, (a, b)) in pixels(first)?.iter().zip(pixels(last)?).enumerate() {
                    if a != b {
                        let x = block * (STRIP / 4) + n;
                        left = left.min(x);
                        right = right.max(x + 1);
                        top = top.min(y);
                        bottom = y + 1;
                    }
                }
            }
        }
        if left >= right {
            return None;
        }
        // Inverse of draw's mapping. Include both source neighbours even
        // at a half-pixel boundary, so bilinear edges cannot go stale.
        let project = |start, end| {
            if self.side == SIDE {
                return (start, end);
            }
            (
                self.axis.partition_point(|p| p.right < start),
                self.axis.partition_point(|p| p.left < end),
            )
        };
        let (left, right) = project(left, right);
        let (top, bottom) = project(top, bottom);
        (left < right && top < bottom).then_some([
            left as i32,
            top as i32,
            right as i32,
            bottom as i32,
        ])
    }

    pub fn draw(&self, atlas: Atlas<'_>, number: usize, out: &mut [u8]) -> Option<()> {
        let edge = self.side() as i32;
        self.draw_region(atlas, number, out, [0, 0, edge, edge])
    }

    /// Update just the dependent pixels in a retained, top-down BGRA bitmap.
    /// Coordinates use the full bitmap stride and the full-scale pixel centres.
    pub fn draw_region(
        &self,
        atlas: Atlas<'_>,
        number: usize,
        out: &mut [u8],
        rect: [i32; 4],
    ) -> Option<()> {
        let frame = atlas.frame(number)?;
        let [left, top, right, bottom] = rect.map(|n| n as usize);
        if left >= right
            || top >= bottom
            || right > self.side
            || bottom > self.side
            || out.len() != self.side() * self.side() * 4
        {
            return None;
        }
        let mut upper = [0; ROW];
        if self.side == SIDE {
            let rows = out.as_chunks_mut::<ROW>().0;
            let span = left * 4..right * 4;
            for (n, row) in rows[top..bottom].iter_mut().enumerate() {
                if span.len() == ROW {
                    frame.row(top + n, row)?;
                } else {
                    frame.row(top + n, &mut upper)?;
                    row[span.clone()].copy_from_slice(&upper[span.clone()]);
                }
            }
            return Some(());
        }
        let mut lower = [0; ROW];
        let stride = self.side * 4;
        let rows = out[top * stride..bottom * stride].chunks_exact_mut(stride);
        for (row, y) in rows.zip(&self.axis[top..bottom]) {
            frame.row(y.left, &mut upper)?;
            frame.row(y.right, &mut lower)?;
            let span = &mut row[left * 4..right * 4];
            for (pixel, x) in span
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(&self.axis[left..right])
            {
                for (k, value) in pixel.iter_mut().enumerate() {
                    let a = x.blend(&upper, k);
                    let b = x.blend(&lower, k);
                    *value = ((a * (256 - y.weight) + b * y.weight + 32768) >> 16) as u8;
                }
            }
        }
        Some(())
    }
}

#[cfg(test)]
#[path = "atlas_tests.rs"]
mod tests;
