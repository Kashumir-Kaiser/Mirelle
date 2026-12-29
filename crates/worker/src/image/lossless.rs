//! Only the contiguous IDAT run may change. Keep every admitted ancillary
//! chunk byte-for-byte in its original position, even if a codec would strip
//! or rewrite it. A different process checks both chunks and raw samples.
use super::{
    Raster,
    metadata::{be32, exif, profile},
};
use flate2::bufread::ZlibDecoder;
use mirelle_core::{Code, Document, METADATA_BYTES, Result};
use std::{
    collections::BTreeSet,
    io::{Cursor, Read},
    ops::Range,
};

const HEADER: &[u8] = b"\x89PNG\r\n\x1a\n";
const LIMIT: usize = 132_000_000;
struct Container {
    doc: Document,
    idat: Range<usize>,
    channels: u32,
    key: Option<[u8; 3]>,
}
fn consume(budget: &mut usize, n: usize) -> Result<()> {
    *budget = budget.checked_sub(n).ok_or(Code::Metadata)?;
    Ok(())
}
fn inflate(data: &[u8], budget: &mut usize) -> Result<Vec<u8>> {
    let mut reader = ZlibDecoder::new(data);
    let mut out = Vec::new();
    (&mut reader)
        .take(*budget as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|_| Code::Metadata)?;
    consume(budget, out.len())?;
    if reader.total_in() != data.len() as u64 {
        return Err(Code::Metadata);
    }
    Ok(out)
}
fn field(data: &[u8]) -> Result<(&[u8], &[u8])> {
    let end = data.iter().position(|b| *b == 0).ok_or(Code::Metadata)?;
    Ok((&data[..end], &data[end + 1..]))
}
fn textual(kind: &[u8], data: &[u8], budget: &mut usize) -> Result<()> {
    let (keyword, rest) = field(data)?;
    if keyword.is_empty() || keyword.len() > 79 {
        return Err(Code::Metadata);
    }
    match kind {
        b"iCCP" | b"zTXt" => {
            let compressed = rest.strip_prefix(&[0]).ok_or(Code::Metadata)?;
            let payload = inflate(compressed, budget)?;
            if kind == b"iCCP" {
                profile(&payload)?;
            }
        }
        b"iTXt" => {
            if rest.len() < 4 || rest[1] != 0 || rest[0] > 1 {
                return Err(Code::Metadata);
            }
            let (lang, t) = field(&rest[2..])?;
            let (translated, contents) = field(t)?;
            if !lang.is_ascii() || std::str::from_utf8(translated).is_err() {
                return Err(Code::Metadata);
            }
            let expanded;
            let content = if rest[0] == 1 {
                expanded = inflate(contents, budget)?;
                &expanded[..]
            } else {
                contents
            };
            std::str::from_utf8(content).map_err(|_| Code::Metadata)?;
        }
        b"tEXt" if rest.contains(&0) => return Err(Code::Metadata),
        _ => {}
    }
    Ok(())
}

fn parse(bytes: &[u8]) -> Result<Container> {
    if !bytes.starts_with(HEADER) || bytes.len() < 45 {
        return Err(Code::Unsupported);
    }
    let mut at = 8;
    let mut desc = None;
    let mut channels = 0;
    let mut key = None;
    let mut idat = 0..0;
    let mut seen = BTreeSet::new();
    let mut budget = METADATA_BYTES;
    let mut chunks = 0;
    while at < bytes.len() {
        chunks += 1;
        if chunks > 65_536 {
            return Err(Code::Limit);
        }
        let rest = &bytes[at..];
        if rest.len() < 12 {
            return Err(Code::Codec);
        }
        let n = be32(rest)? as usize;
        if n > rest.len() - 12 {
            return Err(Code::Codec);
        }
        let kind: [u8; 4] = rest[4..8].try_into().unwrap();
        if !kind.iter().all(u8::is_ascii_alphabetic) || kind[2].is_ascii_lowercase() {
            return Err(Code::Unsupported);
        }
        let data = &rest[8..8 + n];
        if crc32fast::hash(&rest[4..8 + n]) != be32(&rest[8 + n..])? {
            return Err(Code::Codec);
        }
        let next = at + 12 + n;
        if at == 8 && &kind != b"IHDR" {
            return Err(Code::Codec);
        }
        let before = idat.is_empty();
        match &kind {
            b"IHDR" => {
                if at != 8
                    || n != 13
                    || data[8] != 8
                    || data[10] != 0
                    || data[11] != 0
                    || data[12] > 1
                {
                    return Err(Code::Unsupported);
                }
                channels = match data[9] {
                    2 => 3,
                    6 => 4,
                    _ => return Err(Code::Unsupported),
                };
                let doc = Document::Png {
                    width: be32(data)?,
                    height: be32(&data[4..])?,
                };
                doc.validate()?;
                desc = Some(doc);
            }
            b"IDAT" => {
                if before {
                    idat = at..next;
                } else if idat.end == at {
                    idat.end = next;
                } else {
                    return Err(Code::Codec);
                }
            }
            b"IEND" => {
                if before || n != 0 || next != bytes.len() {
                    return Err(Code::Codec);
                }
                return Ok(Container {
                    doc: desc.ok_or(Code::Codec)?,
                    idat,
                    channels,
                    key,
                });
            }
            b"acTL" | b"fcTL" | b"fdAT" | b"iDOT" | b"caBX" | b"CgBI" => {
                return Err(Code::Unsupported);
            }
            _ => {
                consume(&mut budget, n + 12)?;
                let multi = matches!(&kind, b"tEXt" | b"iTXt" | b"zTXt");
                if !multi && !seen.insert(kind) {
                    return Err(Code::Metadata);
                }
                if !before
                    && matches!(
                        &kind,
                        b"PLTE"
                            | b"tRNS"
                            | b"sBIT"
                            | b"bKGD"
                            | b"iCCP"
                            | b"gAMA"
                            | b"sRGB"
                            | b"cHRM"
                            | b"pHYs"
                    )
                {
                    return Err(Code::Metadata);
                }
                match &kind {
                    b"PLTE" if n > 0 && n <= 768 && n.is_multiple_of(3) => {}
                    b"tRNS"
                        if channels == 3 && n == 6 && data.iter().step_by(2).all(|b| *b == 0) =>
                    {
                        key = Some([data[1], data[3], data[5]]);
                    }
                    b"sBIT"
                        if n == channels as usize && data.iter().all(|b| (1..=8).contains(b)) => {}
                    b"bKGD" if n == 6 && data.iter().step_by(2).all(|b| *b == 0) => {}
                    b"pHYs" if n == 9 && data[8] <= 1 => {}
                    b"gAMA" if n == 4 && be32(data)? > 0 => {}
                    b"cHRM" if n == 32 => {}
                    b"tIME" if n == 7 => {}
                    b"sRGB" if n == 1 && data[0] <= 3 && !seen.contains(b"iCCP") => {}
                    b"iCCP" if !seen.contains(b"sRGB") => textual(&kind, data, &mut budget)?,
                    b"iTXt" | b"zTXt" | b"tEXt" => textual(&kind, data, &mut budget)?,
                    b"eXIf" if exif(data)? == 1 => {}
                    b"tRNS" | b"bKGD" | b"gAMA" | b"cHRM" | b"sBIT" | b"iCCP" | b"sRGB"
                    | b"pHYs" | b"tIME" | b"eXIf" => return Err(Code::Metadata),
                    _ if kind[0].is_ascii_lowercase() && kind[3].is_ascii_lowercase() => {}
                    _ => return Err(Code::Unsupported),
                }
            }
        }
        at = next;
    }
    Err(Code::Codec)
}

fn pixels(bytes: &[u8], container: &Container) -> Result<Raster> {
    let (width, height) = container.doc.dimensions().ok_or(Code::Invalid)?;
    let mut decoder =
        png::Decoder::new_with_limits(Cursor::new(bytes), png::Limits { bytes: LIMIT });
    decoder.ignore_checksums(false);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_ignore_text_chunk(true);
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder.read_info().map_err(|_| Code::Codec)?;
    let len = (width * height * container.channels) as usize;
    if reader.output_buffer_size() != Some(len) {
        return Err(Code::Invalid);
    }
    let mut out = vec![0; len];
    let info = reader.next_frame(&mut out).map_err(|_| Code::Codec)?;
    reader.finish().map_err(|_| Code::Codec)?;
    if (info.width, info.height) != (width, height) || info.buffer_size() != len {
        return Err(Code::Invalid);
    }
    let image = Raster {
        width,
        height,
        channels: container.channels,
        key: container.key,
        blue_first: false,
        bytes: out,
    };
    image.check()?;
    Ok(image)
}

pub(super) fn decode(bytes: &[u8]) -> Result<(Document, Raster)> {
    let p = parse(bytes)?;
    Ok((p.doc, pixels(bytes, &p)?))
}
pub(super) fn optimize(bytes: &[u8], expected: Document) -> Result<Vec<u8>> {
    let original = parse(bytes)?;
    if original.doc != expected {
        return Err(Code::Changed);
    }
    // Feed only the required image chunks to the optimizer. Preserve the
    // original color, interlace and all metadata outside the IDAT run.
    let minimal = [
        &bytes[..33],
        &bytes[original.idat.clone()],
        &bytes[bytes.len() - 12..],
    ]
    .concat();
    let mut opts = oxipng::Options::from_preset(0);
    opts.fix_errors = false;
    opts.interlace = None;
    opts.bit_depth_reduction = false;
    opts.grayscale_reduction = false;
    opts.palette_reduction = false;
    opts.color_type_reduction = false;
    opts.scale_16 = false;
    opts.optimize_alpha = false;
    opts.strip = oxipng::StripChunks::None;
    opts.max_decompressed_size = Some(LIMIT);
    let result = oxipng::optimize_from_memory(&minimal, &opts).map_err(|_| Code::Codec)?;
    drop(minimal);
    let packed = parse(&result)?;
    if packed.doc != expected || bytes[..33] != result[..33] {
        return Err(Code::Invalid);
    }
    if packed.idat.len() >= original.idat.len() {
        return Ok(bytes.to_vec());
    }
    Ok([
        &bytes[..original.idat.start],
        &result[packed.idat],
        &bytes[original.idat.end..],
    ]
    .concat())
}
pub(super) fn validate(original: &[u8], copy: &[u8], expected: Document) -> Result<()> {
    let before = parse(original)?;
    let after = parse(copy)?;
    if before.doc != expected
        || after.doc != expected
        || original[..before.idat.start] != copy[..after.idat.start]
        || original[before.idat.end..] != copy[after.idat.end..]
    {
        return Err(Code::Invalid);
    }
    if pixels(original, &before)? != pixels(copy, &after)? {
        return Err(Code::Invalid);
    }
    Ok(())
}
