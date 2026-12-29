//! Keep the approved left/right order when decoding a pair of JPEG crops.
use super::{Staged, decode, jpeg};
use mirelle_core::{Code, Document, Format, Result};
use mirelle_wire::{self as wire, Crop};
use std::thread;

// A decoder may need a full image internally even for a small window.
// Limit both compressed inputs, the source dimensions and each request.
// Include the extra half-pair while the two sides are being joined.
// PNG and larger documents continue to use one decoder at a time.
fn can_overlap(doc: Document, crop: Crop, sizes: [usize; 2], cpus: usize) -> bool {
    let Document::Jpeg { width, height, .. } = doc else {
        return false;
    };
    let area = u64::from(width) * u64::from(height);
    let Ok(n) = crop.response_bytes(doc) else {
        return false;
    };
    let actual = crop.width <= 704
        && crop.height <= 704
        && (crop.width, crop.height) == (crop.out_width, crop.out_height);
    cpus > 1
        && n + n / 2 <= 8 << 20
        && (actual || crop.fit_detail(doc).is_ok_and(|d| d.is_some()))
        && (1_000_000..=16_000_000).contains(&area)
        && sizes.into_iter().all(|n| n <= 16 << 20)
}

fn pair(
    len: usize,
    together: bool,
    render: impl Fn(usize, &mut Vec<u8>) -> Result<()> + Sync,
) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(len);
    let half = len / 2;
    let first = |pixels: &mut Vec<u8>| {
        render(0, pixels)?;
        if pixels.len() != half {
            return Err(Code::Invalid);
        }
        Ok(())
    };
    let serial = |pixels: &mut Vec<u8>| {
        first(pixels)?;
        render(1, pixels)
    };
    if together {
        thread::scope(|scope| {
            // Separate readers, codec instances and per-thread COM apartments.
            // The right side never writes into the left side's vector.
            let next = thread::Builder::new().spawn_scoped(scope, || {
                let mut right = Vec::with_capacity(half);
                render(1, &mut right)?;
                Ok::<_, Code>(right)
            });
            // A refused thread creation has started no work. The normal
            // single-thread path is safe. Never retry a failed decode.
            let Ok(next) = next else {
                return serial(&mut out);
            };
            let left = first(&mut out);
            let right = next.join().map_err(|_| Code::Worker)?;
            left?;
            let right = right?;
            if right.len() != half {
                return Err(Code::Invalid);
            }
            out.extend_from_slice(&right);
            Ok(())
        })?;
    } else {
        serial(&mut out)?;
    }
    if out.len() != len {
        return Err(Code::Invalid);
    }
    Ok(out)
}

pub(super) fn pixels(doc: Document, crop: Crop) -> Result<Vec<u8>> {
    let format = doc.format();
    let files = [
        Staged::open(wire::input(0, format))?,
        Staged::open(wire::candidate(format, false))?,
    ];
    compose(doc, crop, [files[0].size, files[1].size], |i| {
        files[i].read()
    })
}

pub(super) fn compose<T: AsRef<[u8]>>(
    doc: Document,
    crop: Crop,
    sizes: [usize; 2],
    read: impl Fn(usize) -> Result<T> + Sync,
) -> Result<Vec<u8>> {
    let len = crop.response_bytes(doc)?;
    let format = doc.format();
    let together = can_overlap(
        doc,
        crop,
        sizes,
        thread::available_parallelism().map_or(1, usize::from),
    );
    pair(len, together, |index, buffer| {
        let bytes = read(index)?;
        let bytes = bytes.as_ref();
        if format == Format::Jpeg {
            return jpeg::preview(bytes, doc, crop, buffer);
        }
        let (image, raster) = decode(bytes, format)?;
        if image != doc {
            return Err(Code::Invalid);
        }
        raster.sample(image, crop, buffer)
    })
}
#[cfg(test)]
#[path = "preview_tests.rs"]
mod tests;

// Only a full validated fit can populate the private working file. The
// normal display pair stays at offset zero. Write decoder rows straight
// from each worker-owned raster without retaining another decoded pair.
pub(super) fn indexed(doc: Document, crop: Crop, inputs: [Vec<u8>; 2]) -> Result<()> {
    use std::{
        fs::File,
        io::{Seek, SeekFrom, Write},
        sync::Mutex,
    };
    let total = crop.indexed_bytes(doc)?;
    let len = crop.response_bytes(doc)?;
    let stride = wire::raster_bytes(doc)?;
    let file = Mutex::new(File::create_new(wire::PIXELS)?);
    let together = can_overlap(
        doc,
        crop,
        [inputs[0].len(), inputs[1].len()],
        thread::available_parallelism().map_or(1, usize::from),
    );
    let pixels = pair(len, together, |index, buffer| {
        let raster = jpeg::render(&inputs[index], doc, crop, buffer)?;
        if raster.bytes.len() as u64 != stride || raster.blue_first != cfg!(windows) {
            return Err(Code::Invalid);
        }
        let mut dst = file.lock().map_err(|_| Code::Worker)?;
        dst.seek(SeekFrom::Start(len as u64 + index as u64 * stride))?;
        dst.write_all(&raster.bytes)?;
        Ok(())
    })?;
    let mut dst = file.into_inner().map_err(|_| Code::Worker)?;
    dst.rewind()?;
    dst.write_all(&pixels)?;
    dst.flush()?;
    if dst.metadata()?.len() != total {
        return Err(Code::Invalid);
    }
    Ok(())
}

pub(super) fn band(doc: Document, crop: Crop, mut input: impl std::io::Read) -> Result<Vec<u8>> {
    use super::{Raster, raster::Region};
    let band = wire::Band::new(doc, crop)?;
    let len = crop.length(doc)?;
    let mut pair = Vec::with_capacity(len);
    let mut raster = Raster {
        width: band.width,
        height: band.rows,
        channels: 3,
        blue_first: cfg!(windows),
        key: None,
        bytes: vec![0; band.bytes() as usize],
    };
    let region = Region {
        x: band.x,
        y: band.y,
        width: band.width,
        height: band.rows,
    };
    for _ in 0..2 {
        input
            .read_exact(&mut raster.bytes)
            .map_err(|_| Code::Invalid)?;
        raster.sample_region(doc, crop, region, &mut pair)?;
    }
    if pair.len() != len || input.read(&mut [0])? != 0 {
        return Err(Code::Invalid);
    }
    Ok(pair)
}
