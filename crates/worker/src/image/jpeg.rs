//! Parse the JPEG marker envelope before WIC. RGB and YCbCr only, no
//! embedded thumbnails or multiple pictures. Preserve supported metadata
//! separately from the entropy coder, including EXIF, ICC and comments.
use super::{
    Raster, backend,
    metadata::{exif, profile},
    raster::Region,
};
use mirelle_core::{Code, Document, METADATA_BYTES, Result};
use std::ops::Range;

struct Jpeg<'a> {
    doc: Document,
    // Ordered APP0 JFIF, APP1 EXIF, APP2 ICC and COM marker bytes.
    kept: Vec<&'a [u8]>,
    // Marker ranges to replace on an encoded stream.
    remove: Vec<Range<usize>>,
    sampling: [u8; 3],
}
fn u16be(pair: &[u8]) -> usize {
    u16::from_be_bytes([pair[0], pair[1]]) as usize
}
fn parse(bytes: &[u8]) -> Result<Jpeg<'_>> {
    if !bytes.starts_with(&[255, 216]) {
        return Err(Code::Unsupported);
    }
    let mut at = 2usize;
    let mut meta = 0;
    let mut kept = vec![];
    let mut remove = vec![];
    let mut dimensions = None;
    let mut jfif = false;
    let mut orientation = None;
    let mut profile_parts: Vec<&[u8]> = vec![];
    let mut expected_parts = None;
    let mut adobe = None;
    let mut scan = false;
    let mut scans = 0;
    let mut segments = 0;
    let mut samples = [0u8; 3];
    let mut rgb = false;
    while at < bytes.len() {
        if scan {
            // Entropy-coded 0xff bytes are escaped. Restart markers do not
            // start a new image. Progressive frames may have multiple scans.
            let start = memchr::memchr(255, &bytes[at..]).ok_or(Code::Codec)?;
            at += start;
        }
        let start = at;
        if bytes[at] != 255 {
            return Err(Code::Codec);
        }
        while bytes.get(at) == Some(&255) {
            at += 1;
        }
        let marker = *bytes.get(at).ok_or(Code::Codec)?;
        at += 1;
        if scan && matches!(marker, 0x00 | 0xd0..=0xd7) {
            continue;
        }
        scan = false;
        segments += 1;
        if segments > 8192 {
            return Err(Code::Limit);
        }
        if marker == 0xd9 {
            if at != bytes.len() || scans == 0 {
                return Err(Code::Unsupported);
            }
            let (width, height) = dimensions.ok_or(Code::Codec)?;
            if expected_parts.is_some_and(|n| profile_parts.len() != n) {
                return Err(Code::Metadata);
            }
            if !profile_parts.is_empty() {
                profile(profile_parts.concat().as_slice())?;
            }
            if (rgb && (jfif || adobe == Some(1))) || (!rgb && adobe == Some(0)) {
                return Err(Code::Metadata);
            }
            let doc = Document::Jpeg {
                width,
                height,
                orientation: orientation.unwrap_or(1),
            };
            doc.validate()?;
            return Ok(Jpeg {
                doc,
                kept,
                remove,
                sampling: samples,
            });
        }
        let rest = &bytes[at..];
        if rest.len() < 2 {
            return Err(Code::Codec);
        }
        let n = u16be(rest);
        if n < 2 || n > rest.len() {
            return Err(Code::Codec);
        }
        let data = &rest[2..n];
        at += n;
        match marker {
            0xc0..=0xc2 => {
                if dimensions.is_some() || data.len() != 15 || data[0] != 8 || data[5] != 3 {
                    return Err(Code::Unsupported);
                }
                let width = u16be(&data[3..]) as u32;
                let height = u16be(&data[1..]) as u32;
                if !mirelle_core::valid_dimensions(width, height) {
                    return Err(Code::ImageLimit);
                }
                let components = [data[6], data[9], data[12]];
                rgb = components == *b"RGB";
                if !rgb && components != [1, 2, 3] && components != [0, 1, 2] {
                    return Err(Code::Unsupported);
                }
                samples = [data[7], data[10], data[13]];
                if samples
                    .iter()
                    .any(|v| !(1..=4).contains(&(v >> 4)) || !(1..=4).contains(&(v & 15)))
                {
                    return Err(Code::Codec);
                }
                dimensions = Some((width, height));
            }
            0xda => {
                if dimensions.is_none()
                    || data.len() < 6
                    || !(1..=3).contains(&data[0])
                    || data.len() != 4 + 2 * data[0] as usize
                {
                    return Err(Code::Codec);
                }
                scans += 1;
                if scans > 128 {
                    return Err(Code::Limit);
                }
                scan = true;
            }
            0xc4 | 0xdb | 0xdd => {}
            0xe0..=0xef | 0xfe => {
                if scans != 0 {
                    return Err(Code::Metadata);
                }
                meta += at - start;
                if meta > METADATA_BYTES {
                    return Err(Code::Metadata);
                }
                match marker {
                    0xe0 if !jfif
                        && data.starts_with(b"JFIF\0")
                        && data.len() == 14
                        && data[12..] == [0, 0]
                        && data[7] <= 2 =>
                    {
                        jfif = true;
                    }
                    0xe1 if orientation.is_none() && data.starts_with(b"Exif\0\0") => {
                        orientation = Some(exif(&data[6..])?);
                    }
                    0xe2 if data.len() > 14 && data.starts_with(b"ICC_PROFILE\0") => {
                        let (i, count) = (data[12] as usize, data[13] as usize);
                        if i != profile_parts.len() + 1
                            || i > count
                            || expected_parts.is_some_and(|n| n != count)
                        {
                            return Err(Code::Metadata);
                        }
                        expected_parts = Some(count);
                        profile_parts.push(&data[14..]);
                    }
                    0xee if adobe.is_none()
                        && data.len() == 12
                        && data.starts_with(b"Adobe")
                        && data[11] <= 1 =>
                    {
                        // The transform describes the encoded color space, not
                        // EXIF. Let the new stream declare its own transform.
                        adobe = Some(data[11]);
                        continue;
                    }
                    0xfe => {}
                    _ => return Err(Code::Metadata),
                }
                kept.push(&bytes[start..at]);
                remove.push(start..at);
            }
            _ => return Err(Code::Unsupported),
        }
    }
    Err(Code::Codec)
}

fn decode_rgb(bytes: &[u8], doc: Document) -> Result<Raster> {
    let Document::Jpeg { width, height, .. } = doc else {
        return Err(Code::Protocol);
    };
    let rgb = backend::decode(bytes, width, height, Region::full(width, height))?;
    rgb.check()?;
    if (rgb.width, rgb.height) != (width, height) || rgb.channels != 3 {
        return Err(Code::Invalid);
    }
    Ok(rgb)
}
pub(super) fn decode(bytes: &[u8]) -> Result<(Document, Raster)> {
    let jpeg = parse(bytes)?;
    Ok((jpeg.doc, decode_rgb(bytes, jpeg.doc)?))
}

pub(super) fn preview(
    bytes: &[u8],
    expected: Document,
    crop: mirelle_wire::Crop,
    buffer: &mut Vec<u8>,
) -> Result<()> {
    render(bytes, expected, crop, buffer).map(drop)
}

pub(super) fn render(
    bytes: &[u8],
    expected: Document,
    crop: mirelle_wire::Crop,
    buffer: &mut Vec<u8>,
) -> Result<Raster> {
    let Document::Jpeg { width, height, .. } = expected else {
        return Err(Code::Protocol);
    };
    if parse(bytes)?.doc != expected {
        return Err(Code::Invalid);
    }
    let region = Region::jpeg(expected, crop)?;
    // A fit is a full decode. The independently reopened candidate
    // has the same dimension and channel checks as a validation alone.
    let raster = if region == Region::full(width, height) {
        decode_rgb(bytes, expected)?
    } else {
        backend::decode(bytes, width, height, region)?
    };
    raster.sample_region(expected, crop, region, buffer)?;
    if let Some(window) = crop.fit_detail(expected)? {
        raster.sample_region(expected, window, region, buffer)?;
    }
    Ok(raster)
}

pub(super) fn encode(bytes: &[u8], expected: Document, quality: u8) -> Result<Vec<u8>> {
    if !(1..=100).contains(&quality) {
        return Err(Code::Quality);
    }
    let original = parse(bytes)?;
    if original.doc != expected {
        return Err(Code::Changed);
    }
    let rgb = decode_rgb(bytes, expected)?;
    let packed = backend::encode(&rgb, quality)?;
    drop(rgb);
    let coded = parse(&packed)?;
    let mut out =
        Vec::with_capacity(packed.len() + original.kept.iter().map(|s| s.len()).sum::<usize>());
    out.extend_from_slice(&packed[..2]);
    for segment in original.kept {
        out.extend_from_slice(segment);
    }
    let mut at = 2;
    for span in coded.remove {
        out.extend_from_slice(&packed[at..span.start]);
        at = span.end;
    }
    out.extend_from_slice(&packed[at..]);
    Ok(out)
}
pub(super) fn validate(original: &[u8], copy: &[u8], expected: Document) -> Result<()> {
    validate_metadata(original, copy, expected)?;
    decode_rgb(copy, expected)?;
    Ok(())
}

pub(super) fn validate_metadata(original: &[u8], copy: &[u8], expected: Document) -> Result<()> {
    let before = parse(original)?;
    let after = parse(copy)?;
    if before.doc != expected
        || after.doc != expected
        || before.kept != after.kept
        || after.sampling != [0x22, 0x11, 0x11]
    {
        return Err(Code::Invalid);
    }
    Ok(())
}

/// Deterministic 4:2:0 encoder also used in the portable verification lane.
/// Operates only on an already checked, decoded surface inside the worker.
pub(super) fn software_encode(r: &Raster, quality: u8) -> Result<Vec<u8>> {
    use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
    r.check()?;
    if r.channels != 3 || !(1..=100).contains(&quality) {
        return Err(Code::Quality);
    }
    let mut out = vec![];
    let mut encoder = Encoder::new(&mut out, quality);
    encoder.set_sampling_factor(SamplingFactor::F_2_2);
    let color = if r.blue_first {
        ColorType::Bgr
    } else {
        ColorType::Rgb
    };
    encoder
        .encode(&r.bytes, r.width as u16, r.height as u16, color)
        .map_err(|_| Code::Codec)?;
    Ok(out)
}

#[cfg(windows)]
pub(super) fn quantization(bytes: &[u8]) -> Result<Vec<u8>> {
    if !bytes.starts_with(&[255, 216]) {
        return Err(Code::Codec);
    }
    let mut rest = &bytes[2..];
    let mut tables = vec![];
    while rest.len() >= 4 && rest[0] == 255 {
        let n = u16be(&rest[2..]);
        if n < 2 || n > rest.len() - 2 {
            return Err(Code::Codec);
        }
        if rest[1] == 0xda {
            break;
        }
        if rest[1] == 0xdb {
            tables.extend_from_slice(&rest[4..2 + n]);
        }
        rest = &rest[n + 2..];
    }
    if tables.is_empty() {
        return Err(Code::Codec);
    }
    Ok(tables)
}
