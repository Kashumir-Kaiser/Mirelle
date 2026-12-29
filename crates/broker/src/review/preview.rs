//! Reuse opaque BGRA pixels for a nearby JPEG pan. No codec runs here.
//! The review owns one small detail pair. Switching rows, an error,
//! approval or closing the review discards it.
use super::{Preview, Review};
use crate::{files, job::Budget, process::Payload};
use mirelle_core::{Code, Document, Result, TOTAL_BYTES, state::Phase};
use mirelle_wire::{self as wire, Crop, Task};
use std::io::Read;

mod rows;
pub(super) use rows::eligible;

pub(super) struct Detail {
    rows: Option<rows::Rows>,
    row: usize,
    pair: Preview,
    first: Option<Preview>,
}

fn actual(c: Crop) -> bool {
    (c.width, c.height) == (c.out_width, c.out_height)
}

// On a miss, ask for a small margin around an actual-size window.
// Retain one quarter-window step in each direction, including diagonals.
fn with_margin(doc: Document, view: Crop) -> Result<Crop> {
    view.length(doc)?;
    if !matches!(doc, Document::Jpeg { .. }) || !actual(view) || view.width.max(view.height) > 512 {
        return Ok(view);
    }
    let (w, h) = doc.dimensions().ok_or(Code::Protocol)?;
    if w * h < 1_000_000 {
        return Ok(view);
    }
    let span = |pos: u32, size: u32, limit: u32| {
        let n = (size + 2 * size.div_ceil(4)).min(704).min(limit);
        (pos.saturating_sub((n - size) / 2).min(limit - n), n)
    };
    let (x, width) = span(view.x, view.width, w);
    let (y, height) = span(view.y, view.height, h);
    Ok(Crop {
        x,
        y,
        width,
        height,
        out_width: width,
        out_height: height,
    })
}

impl Detail {
    pub(super) fn indexed(
        receipt: crate::process::Receipt,
        doc: Document,
        crop: Crop,
        budget: &Budget<'_>,
    ) -> Result<Self> {
        let (view, mut tile) = rows::Rows::open(receipt, doc, crop, budget)?;
        tile.first = Some(view);
        Ok(tile)
    }

    pub(super) fn from_fit(file: impl Read, doc: Document, crop: Crop) -> Result<Self> {
        let (view, area) = read_pair(file, doc, crop)?;
        Ok(Self {
            row: 0,
            pair: area.ok_or(Code::Invalid)?,
            first: Some(view),
            rows: None,
        })
    }

    fn has_fit(&self, index: usize, view: Crop) -> bool {
        self.row == index && self.first.as_ref().is_some_and(|p| p.crop == view)
    }

    fn matches(&self, index: usize, view: Crop) -> bool {
        let area = self.pair.crop;
        self.row == index
            && actual(view)
            && actual(area)
            && view.x >= area.x
            && view.y >= area.y
            && view.x + view.width <= area.x + area.width
            && view.y + view.height <= area.y + area.height
    }

    fn extract(&self, index: usize, doc: Document, view: Crop) -> Result<Preview> {
        let len = view.length(doc)?;
        let area = self.pair.crop;
        if area.length(doc)? != self.pair.pixels.len()
            || !self.matches(index, view)
            || len + self.pair.pixels.len() > 8 << 20
        {
            return Err(Code::Invalid);
        }
        let stride = area.width as usize * 4;
        let x = (view.x - area.x) as usize * 4;
        let y = (view.y - area.y) as usize;
        let mut pixels = Vec::with_capacity(len);
        for half in self.pair.pixels.chunks_exact(self.pair.pixels.len() / 2) {
            for line in y..y + view.height as usize {
                let start = line * stride + x;
                pixels.extend_from_slice(&half[start..start + view.width as usize * 4]);
            }
        }
        Ok(Preview { crop: view, pixels })
    }
}

// Consume exactly two sides. Each consists of the visible view followed
// by any extra centered detail. Never allocate from a worker-supplied size.
fn read_pair(mut file: impl Read, doc: Document, view: Crop) -> Result<(Preview, Option<Preview>)> {
    let mut pair = Preview {
        crop: view,
        pixels: vec![0; view.length(doc)?],
    };
    let mut detail = if let Some(crop) = view.fit_detail(doc)? {
        Some(Preview {
            crop,
            pixels: vec![0; crop.length(doc)?],
        })
    } else {
        None
    };
    let mut half = |p: &mut Preview, side: usize| -> Result<()> {
        let n = p.pixels.len() / 2;
        file.read_exact(&mut p.pixels[n * side..n * (side + 1)])
            .map_err(|_| Code::Invalid)
    };
    for side in 0..2 {
        half(&mut pair, side)?;
        if let Some(d) = &mut detail {
            half(d, side)?;
        }
    }
    if file.read(&mut [0])? != 0 {
        return Err(Code::Invalid);
    }
    Ok((pair, detail))
}

fn recheck(payload: &[Payload<'_>], budget: &Budget<'_>) -> Result<()> {
    for source in payload {
        let guard = files::checked_file(source.source, TOTAL_BYTES)?;
        if files::copy_hash(&guard, None, source.size, budget)? != source.digest {
            return Err(Code::Invalid);
        }
    }
    budget.check()
}

impl Review {
    pub fn preview(&self, index: usize, crop: Crop) -> Result<Preview> {
        let mut stored = self.detail.lock().map_err(|_| Code::Invalid)?;
        let previous = stored.take().filter(|old| old.row == index);
        self.job.check()?;
        if self.job.phase() != Phase::Comparing {
            return Err(Code::Choice);
        }
        let row = self.originals.get(index).ok_or(Code::Choice)?;
        let file = self
            .files
            .get(index)
            .and_then(Option::as_ref)
            .ok_or(Code::NoSavings)?;
        let doc = row.doc();
        crop.length(doc)?;
        let payload = [
            row.payload(0),
            Payload {
                alias: wire::candidate(doc.format(), false),
                source: &file.path,
                size: file.fingerprint.bytes,
                digest: file.digest,
            },
        ];
        let budget = self.job.measure();
        let mut rows = None;
        if let Some(mut detail) = previous {
            if detail.has_fit(index, crop) || detail.matches(index, crop) {
                // A hit must provide the same snapshot and candidate guarantees
                // as the copy-and-hash step performed for a fresh worker.
                recheck(&payload, &budget)?;
                let result = match detail.first.take() {
                    Some(pair) if pair.crop == crop => pair,
                    _ => detail.extract(index, doc, crop)?,
                };
                budget.check()?;
                *stored = Some(detail);
                return Ok(result);
            }
            rows = detail.rows.take();
        }
        let request = with_margin(doc, crop)?;
        let size = request.response_bytes(doc)? as u64;
        let session = &self.broker.session;
        if eligible(&session.cache, doc, request, &payload) {
            drop(rows);
            let task = Task::IndexedFit {
                source: doc,
                crop: request,
                validate: None,
            };
            let receipt = session.invoke(&budget, task, &payload, request.indexed_bytes(doc)?)?;
            let (result, mut detail) = rows::Rows::open(receipt, doc, request, &budget)?;
            detail.row = index;
            budget.check()?;
            *stored = Some(detail);
            return Ok(result);
        }
        let receipt = if let Some(backing) = rows.as_ref()
            && wire::Band::new(doc, request).is_ok()
        {
            recheck(&payload, &budget)?;
            session.invoke_prepared(
                &budget,
                Task::BandPreview {
                    source: doc,
                    crop: request,
                },
                &[],
                size,
                |root| backing.stage(root, doc, request, &budget),
            )?
        } else {
            session.invoke(
                &budget,
                Task::Preview {
                    source: doc,
                    crop: request,
                },
                &payload,
                size,
            )?
        };
        let raw = files::checked_file(&receipt.folder.path.join(wire::PIXELS), size)?;
        let (pair, extra) = read_pair(raw, doc, request)?;
        let (result, keep) = if request == crop {
            (
                pair,
                extra.map(|pair| Detail {
                    row: index,
                    pair,
                    first: None,
                    rows,
                }),
            )
        } else {
            let tile = Detail {
                row: index,
                pair,
                first: None,
                rows,
            };
            (tile.extract(index, doc, crop)?, Some(tile))
        };
        budget.check()?;
        *stored = keep;
        Ok(result)
    }

    #[cfg(feature = "lab-counters")]
    /// Extra memory occupied by the current detail pair, excluding the visible view.
    pub fn detail_bytes(&self) -> usize {
        self.detail.lock().unwrap().as_ref().map_or(0, |d| {
            d.pair.pixels.len() + d.first.as_ref().map_or(0, |fit| fit.pixels.len())
        })
    }
}

#[cfg(test)]
#[path = "preview_tests.rs"]
mod tests;
