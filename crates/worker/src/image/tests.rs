use super::*;
use mirelle_wire::Crop;
use std::io::Write;

const RAMP: &[u8] = include_bytes!("../../../../tests/fixtures/reference/ramp.png");
const RGB: &[u8] = include_bytes!("../../../../tests/fixtures/reference/rgb.png");
const ARROW: &[u8] = include_bytes!("../../../../tests/fixtures/reference/arrow.jpg");
const SCANS: &[u8] = include_bytes!("../../../../tests/fixtures/reference/progressive.jpg");
const TINY: &[u8] = include_bytes!("../../../../tests/fixtures/reference/tiny.jpg");

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut v = (data.len() as u32).to_be_bytes().to_vec();
    v.extend_from_slice(kind);
    v.extend_from_slice(data);
    v.extend_from_slice(&crc32fast::hash(&v[4..]).to_be_bytes());
    v
}
fn extra(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    [&RAMP[..33], &png_chunk(kind, data), &RAMP[33..]].concat()
}
fn exif_pos(data: &[u8]) -> usize {
    data.windows(6).position(|x| x == b"Exif\0\0").unwrap() + 6
}
#[test]
fn i06_preserve_adam7_hidden_rgb_sbit_bkgd_icc_and_text() {
    for source in [RAMP, RGB] {
        let (doc, r) = lossless::decode(source).unwrap();
        let out = lossless::optimize(source, doc).unwrap();
        assert!(out.len() < source.len());
        lossless::validate(source, &out, doc).unwrap();
        let (after, s) = lossless::decode(&out).unwrap();
        assert_eq!(after, doc);
        assert_eq!(r, s);
        if r.channels == 4 {
            assert_eq!(&r.bytes[..4], &[42, 93, 0, 0]);
        }
        let mut view = vec![];
        s.sample(doc, Crop::fit(doc, 256).unwrap(), &mut view)
            .unwrap();
        if r.channels == 4 {
            assert_eq!(&view[..4], &[246, 246, 246, 255]);
        }
        let mut corrupt = out.clone();
        corrupt[41] ^= 1;
        assert!(lossless::validate(source, &corrupt, doc).is_err());
    }
}

#[test]
fn i06_rejects_changed_hidden_colors_despite_identical_visible_pixels() {
    fn image(red: u8) -> Vec<u8> {
        let mut bytes = vec![];
        {
            let mut enc = png::Encoder::new(&mut bytes, 1, 1);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header()
                .unwrap()
                .write_image_data(&[red, 192, 34, 0])
                .unwrap();
        }
        bytes
    }
    let a = image(7);
    let b = image(9);
    assert_eq!(
        lossless::validate(
            &a,
            &b,
            Document::Png {
                width: 1,
                height: 1
            }
        ),
        Err(Code::Invalid)
    );
}

#[test]
fn i08_refuse_apng_nonpreservable_metadata_adler_truncation_and_bombs() {
    for kind in [
        b"acTL", b"fcTL", b"iDOT", b"caBX", b"zzAZ", b"IDAT", b"IHDR",
    ] {
        assert!(
            lossless::decode(&extra(kind, &[0; 8])).is_err(),
            "accepted {kind:?}"
        );
    }
    for pos in [0, 1, 10, 33, 147, RAMP.len() - 1] {
        assert!(lossless::decode(&RAMP[..pos]).is_err());
    }
    let mut enc = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::fast());
    enc.write_all(&vec![b'x'; mirelle_core::METADATA_BYTES + 1])
        .unwrap();
    let payload = [b"test\0\0".as_slice(), &enc.finish().unwrap()].concat();
    assert_eq!(
        lossless::decode(&extra(b"zTXt", &payload)),
        Err(Code::Metadata)
    );
    let mut wrong = RAMP.to_vec();
    wrong[50] ^= 1;
    assert!(lossless::decode(&wrong).is_err());
    let mut altered = RAMP.to_vec();
    // Mutate zlib data inside IDAT, then recompute the chunk CRC.
    let pos = altered.windows(4).position(|w| w == b"IDAT").unwrap();
    altered[pos + 4] ^= 7;
    let crc = crc32fast::hash(&altered[pos..pos + 40]).to_be_bytes();
    altered[pos + 40..pos + 44].copy_from_slice(&crc);
    assert!(lossless::decode(&altered).is_err());
    for (depth, color) in [(16, 6), (8, 3), (8, 0), (8, 4)] {
        let mut data = RAMP[16..29].to_vec();
        data[8] = depth;
        data[9] = color;
        let bytes = [&RAMP[..8], &png_chunk(b"IHDR", &data), &RAMP[33..]].concat();
        assert_eq!(lossless::decode(&bytes), Err(Code::Unsupported));
    }
}
#[test]
fn i07_orientations_profiles_and_jpeg_quality() {
    for n in 1..=8 {
        let mut original = ARROW.to_vec();
        let at = exif_pos(&original) + 18;
        original[at] = n;
        let (doc, _) = jpeg::decode(&original).unwrap();
        assert_eq!(
            doc,
            Document::Jpeg {
                width: 255,
                height: 151,
                orientation: n
            }
        );
        let packed = jpeg::encode(&original, doc, 85).unwrap();
        assert!(packed.len() < original.len());
        jpeg::validate(&original, &packed, doc).unwrap();
        let mut changed = packed;
        let pos = exif_pos(&changed) + 18;
        changed[pos] = if n == 2 { 3 } else { 2 };
        assert!(jpeg::validate(&original, &changed, doc).is_err());
    }
    for source in [ARROW, SCANS, TINY] {
        let (doc, _) = jpeg::decode(source).unwrap();
        let mut sizes = vec![];
        for q in [1, 85, 100] {
            let out = jpeg::encode(source, doc, q).unwrap();
            jpeg::validate(source, &out, doc).unwrap();
            sizes.push(out.len());
        }
        assert!(sizes[0] < sizes[2], "quality ignored: {sizes:?}");
        for bad in [0, 101, 255] {
            assert_eq!(jpeg::encode(source, doc, bad), Err(Code::Quality));
        }
    }
}

#[test]
#[ignore = "100 separate encodes for qualification"]
fn i07_quality_sweep() {
    let (doc, _) = jpeg::decode(ARROW).unwrap();
    let mut prev = vec![];
    for q in 1..=100 {
        let candidate = jpeg::encode(ARROW, doc, q).unwrap();
        jpeg::validate(ARROW, &candidate, doc).unwrap();
        assert_ne!(prev, candidate, "same stream at adjacent qualities {q}");
        prev = candidate;
    }
}
#[test]
fn i08_rejects_bad_orientation_mpo_thumbnail_cmyk_and_trailing_image() {
    for bytes in [
        [ARROW, ARROW].concat(),
        ARROW[..ARROW.len() - 1].to_vec(),
        RAMP.to_vec(),
        vec![],
    ] {
        assert!(jpeg::decode(&bytes).is_err());
    }
    let pos = exif_pos(ARROW);
    for (i, v) in [(pos + 18, 9), (pos + 34, 10), (pos + 16, 30), (19, 1)] {
        let mut bytes = ARROW.to_vec();
        bytes[i] = v;
        assert!(jpeg::decode(&bytes).is_err(), "{i}");
    }
    let mut cmyk = ARROW.to_vec();
    let frame = cmyk.windows(2).position(|v| v == [255, 192]).unwrap();
    cmyk[frame + 9] = 4;
    assert!(jpeg::decode(&cmyk).is_err());
    let mpo = [
        &ARROW[..20],
        b"\xff\xe2\0\x06MPF\0".as_slice(),
        &ARROW[20..],
    ]
    .concat();
    assert_eq!(jpeg::decode(&mpo), Err(Code::Metadata));
}

#[test]
fn i07_jpeg_windows_match_full_decode_at_edges_and_center() {
    for orientation in 1..=8 {
        let mut original = ARROW.to_vec();
        let pos = exif_pos(&original) + 18;
        original[pos] = orientation;
        let (doc, _) = jpeg::decode(&original).unwrap();
        let encoded = jpeg::encode(&original, doc, 85).unwrap();
        let (w, h) = doc.dimensions().unwrap();
        for bytes in [&original, &encoded] {
            let (_, full) = jpeg::decode(bytes).unwrap();
            for (x, y, dx, dy, out_x, out_y) in [
                (0, 0, 1, 1, 1, 1),
                (w - 17, h - 24, 17, 24, 17, 24),
                (w / 2 - 20, h / 2 - 21, 45, 41, 45, 41),
                (w / 2 - 29, 5, 59, 73, 19, 23),
                (0, 0, w, h, 13, 12),
            ] {
                let c = Crop {
                    x,
                    y,
                    width: dx,
                    height: dy,
                    out_width: out_x,
                    out_height: out_y,
                };
                let mut expected = vec![];
                full.sample(doc, c, &mut expected).unwrap();
                let mut actual = vec![];
                jpeg::preview(bytes, doc, c, &mut actual).unwrap();
                assert_eq!(actual.len(), expected.len());
                assert!(
                    actual == expected,
                    "different pixels for orientation {orientation}, {c:?}"
                );
            }
        }
    }
}

#[test]
fn b13_twelve_megapixel_crop_bounds_only_the_selected_surface() {
    for orientation in 1..=8 {
        let doc = Document::Jpeg {
            width: 4000,
            height: 3000,
            orientation,
        };
        let c = Crop {
            x: 784,
            y: 903,
            width: 256,
            height: 256,
            out_width: 256,
            out_height: 256,
        };
        let r = raster::Region::jpeg(doc, c).unwrap();
        assert!((256..=352).contains(&r.width));
        assert!((256..=352).contains(&r.height));
        assert_eq!(r.x % 32, 0);
        assert!(r.x + r.width <= 4000 && r.y + r.height <= 3000);
        assert!(raster::Region::jpeg(doc, Crop { x: u32::MAX, ..c }).is_err());
    }
}

#[test]
#[ignore = "Paired full-image vs windowed decoding. Run via scripts/qa/paired.py on the 12 MP fixture."]
fn b13_paired_decoder() {
    use std::{fs, path::PathBuf, time::Instant};
    let folder = std::env::var_os("MIRELLE_PAIRED_ROOT")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .expect("set MIRELLE_PAIRED_ROOT before running this benchmark");
    let original = fs::read(folder.join("large.jpg")).unwrap();
    let (doc, raster) = jpeg::decode(&original).unwrap();
    let full_bytes = raster.bytes.len();
    drop(raster);
    assert_eq!(doc.dimensions(), Some((3000, 4000)));
    let copy = jpeg::encode(&original, doc, 85).unwrap();
    jpeg::validate(&original, &copy, doc).unwrap();
    let tests = fs::read_to_string(folder.join("order.txt")).unwrap();
    let mut out = fs::File::create_new(folder.join("paired.csv")).unwrap();
    writeln!(
        out,
        "iteration,x,y,first,full_us,window_us,full_surface_bytes,window_surface_bytes,pair_bytes,window_threads"
    )
    .unwrap();
    for (iteration, line) in tests.lines().enumerate() {
        let mut data = line.split_ascii_whitespace();
        let first = data.next().unwrap();
        let x = data.next().unwrap().parse().unwrap();
        let y = data.next().unwrap().parse().unwrap();
        assert!(data.next().is_none() && matches!(first, "full" | "window"));
        let crop = Crop {
            x,
            y,
            width: 256,
            height: 256,
            out_width: 256,
            out_height: 256,
        };
        let region = raster::Region::jpeg(doc, crop).unwrap();
        let bytes = region.width as usize * region.height as usize * 3;
        let mut full = Vec::new();
        let mut window = Vec::new();
        let mut times = [0; 2];
        let caller = std::thread::current().id();
        let other = std::sync::atomic::AtomicBool::new(false);
        use std::sync::atomic::Ordering::Relaxed;
        let methods = if first == "full" { [0usize, 1] } else { [1, 0] };
        for idx in methods {
            let start = Instant::now();
            if idx == 0 {
                for input in [&original, &copy] {
                    let (meta, r) = jpeg::decode(input).unwrap();
                    assert_eq!(meta, doc);
                    r.sample(meta, crop, &mut full).unwrap();
                }
            } else {
                window = preview::compose(doc, crop, [original.len(), copy.len()], |index| {
                    if index == 0 {
                        Ok(original.as_slice())
                    } else {
                        other.store(std::thread::current().id() != caller, Relaxed);
                        Ok(copy.as_slice())
                    }
                })
                .unwrap();
            }
            times[idx] = start.elapsed().as_micros();
        }
        assert_eq!(window.len(), 256 * 256 * 8);
        assert!(window == full, "Different samples in pair {iteration}");
        writeln!(
            out,
            "{iteration},{x},{y},{first},{},{},{full_bytes},{bytes},{},{}",
            times[0],
            times[1],
            window.len(),
            1 + u8::from(other.load(Relaxed))
        )
        .unwrap();
    }
}

#[test]
fn i06_i08_preserve_international_text_and_reject_partial_zlib() {
    fn pack(text: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::fast());
        encoder.write_all(text).unwrap();
        encoder.finish().unwrap()
    }
    let text = "Récit · 作品 · ملخص";
    let mut plain = b"Description\0\0\0fr\0Sujet\0".to_vec();
    plain.extend(text.as_bytes());
    let mut zipped = b"Description\0\x01\0fr\0Sujet\0".to_vec();
    zipped.extend(pack(text.as_bytes()));
    for bytes in [&plain, &zipped] {
        let input = extra(b"iTXt", bytes);
        let (doc, _) = lossless::decode(&input).unwrap();
        let optimized = lossless::optimize(&input, doc).unwrap();
        lossless::validate(&input, &optimized, doc).unwrap();
        assert!(optimized.windows(bytes.len()).any(|s| s == bytes));
        assert_eq!(
            lossless::validate(RAMP, &optimized, doc),
            Err(Code::Invalid)
        );
    }
    for value in [
        &b"Title\0\0\0en\0Name\0\xff"[..],
        b"\0\0\0en\0Title\0English",
        b"Title\0\0",
        b"Title\0\0\x02en\0Title\0Text",
        b"Title\0\0\0\xfe\0Title\0Text",
        b"Title\0\0\0fr\0\xfe\0Text",
        b"Title\0\0\0en\0Name",
    ] {
        assert_eq!(
            lossless::decode(&extra(b"iTXt", value)),
            Err(Code::Metadata)
        );
    }
    let packed = pack(b"Example text");
    let prefix = b"Author\0\0";
    for bad in [
        &packed[..packed.len() - 1],
        &packed[..packed.len() - 4],
        &packed[..4],
        &[],
        &[&packed[..], b"x"].concat(),
    ] {
        let payload = [prefix.as_slice(), bad].concat();
        assert_eq!(
            lossless::decode(&extra(b"zTXt", &payload)).err(),
            Some(Code::Metadata),
            "invalid zlib of length {}",
            bad.len()
        );
    }
}

#[test]
fn i06_i08_png_chunk_order_types_and_transparency() {
    let mut input = vec![];
    {
        let mut enc = png::Encoder::new(&mut input, 2, 1);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .unwrap()
            .write_image_data(&[1, 2, 3, 4, 5, 6])
            .unwrap();
    }
    let comment = png_chunk(b"tEXt", b"Author\0Test");
    let transparent = png_chunk(b"tRNS", &[0, 1, 0, 2, 0, 3]);
    let ok = [&input[..33], &transparent, &input[33..]].concat();
    let (doc, raw) = lossless::decode(&ok).unwrap();
    assert_eq!(raw.key, Some([1, 2, 3]));
    let mut preview = Vec::new();
    raw.sample(doc, Crop::fit(doc, 8).unwrap(), &mut preview)
        .unwrap();
    assert_eq!(&preview[..4], [246, 246, 246, 255]);
    assert_eq!(&preview[4..], [6, 5, 4, 255]);
    let end = input.len() - 12;
    for data in [
        [&input[..33], &transparent, &transparent, &input[33..]].concat(),
        [&input[..end], &transparent, &input[end..]].concat(),
        [
            &input[..end],
            &comment,
            &png_chunk(b"IDAT", &[]),
            &input[end..],
        ]
        .concat(),
        [&input[..8], &comment, &input[8..]].concat(),
        [&input[..33], &input[end..]].concat(),
        input[..end].to_vec(),
        input[..end + 1].to_vec(),
        extra(b"text", b"invalid reserved bit"),
        extra(b"tEXt", b"Field\0A\0B"),
        extra(b"i0Xt", b"reserved"),
        extra(b"gAMA", &[0; 4]),
        extra(b"sBIT", &[8, 8, 8, 9]),
        extra(b"pHYs", &[2; 9]),
    ] {
        assert!(
            lossless::decode(&data).is_err(),
            "unexpected PNG of {} bytes",
            data.len()
        );
    }
    let mut short = input.clone();
    short[33..37].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(lossless::decode(&short), Err(Code::Codec));
    assert_eq!(lossless::optimize(RAMP, doc), Err(Code::Changed));
    assert_eq!(lossless::optimize(&ok, doc).unwrap(), ok);
    // An unknown, ancillary, safe-to-copy chunk has a lower-case first
    // and final letter and an upper-case reserved bit. Preserve it intact.
    let safe = extra(b"teXt", b"private test data");
    let (doc, _) = lossless::decode(&safe).unwrap();
    let optimized = lossless::optimize(&safe, doc).unwrap();
    lossless::validate(&safe, &optimized, doc).unwrap();
}

#[test]
fn i07_i08_marker_order_profile_parts_and_transform_agreement() {
    fn segment(bytes: &[u8], code: u8, data: &[u8]) -> Vec<u8> {
        let n = u16::try_from(data.len() + 2).unwrap().to_be_bytes();
        [&bytes[..2], &[0xff, code], &n, data, &bytes[2..]].concat()
    }
    let header = ARROW.windows(2).position(|w| w == [255, 192]).unwrap();
    let profile = ARROW
        .windows(12)
        .position(|w| w == b"ICC_PROFILE\0")
        .unwrap();
    let sos = ARROW.windows(2).position(|w| w == [255, 218]).unwrap();
    for (offset, value, code) in [
        (header + 10, 42, Code::Unsupported),
        (header + 11, 0x05, Code::Codec),
        (header + 11, 0x30, Code::Codec),
        (sos + 4, 0, Code::Codec),
        (profile + 12, 2, Code::Metadata),
        (profile + 13, 2, Code::Metadata),
    ] {
        let mut changed = ARROW.to_vec();
        changed[offset] = value;
        assert_eq!(jpeg::decode(&changed).err(), Some(code), "field {offset}");
    }
    let mut bytes = ARROW.to_vec();
    bytes[header + 7..header + 9].fill(0);
    assert_eq!(jpeg::decode(&bytes).err(), Some(Code::ImageLimit));
    for data in [
        &b"\xff\xd8\xff\xe0\x00"[..],
        b"\xff\xd8\xff\xe0\0\x01",
        b"\xff\xd8\x01",
        b"\xff\xd8\xff\xe0\0\x10tiny",
        b"\xff\xd8",
        b"\xff\xd8\xff",
    ] {
        assert_eq!(jpeg::decode(data).err(), Some(Code::Codec));
    }
    let mut adobe = *b"Adobe\0d\0\0\0\0\0";
    let disagreement = segment(ARROW, 0xee, &adobe);
    assert_eq!(jpeg::decode(&disagreement).err(), Some(Code::Metadata));
    adobe[11] = 1;
    let declared = segment(ARROW, 0xee, &adobe);
    let reference = jpeg::decode(ARROW).unwrap();
    assert_eq!(jpeg::decode(&declared).unwrap(), reference);
    assert_eq!(
        jpeg::decode(&segment(&declared, 0xee, &adobe)).err(),
        Some(Code::Metadata)
    );
    assert_eq!(
        jpeg::decode(&segment(ARROW, 0xcd, b"")).err(),
        Some(Code::Unsupported)
    );
    let eoi = ARROW.len() - 2;
    let appended = [&ARROW[..eoi], &b"\xff\xfe\0\x04ok"[..], &ARROW[eoi..]].concat();
    assert_eq!(jpeg::decode(&appended).err(), Some(Code::Metadata));
    let long = [&ARROW[..2], &b"\xff\xfe\0\x02".repeat(8193), &ARROW[2..]].concat();
    assert_eq!(jpeg::decode(&long).err(), Some(Code::Limit));
    let mut many_comments = vec![];
    for _ in 0..17 {
        many_comments.extend_from_slice(&[255, 254, 255, 255]);
        many_comments.resize(many_comments.len() + 65533, b'X');
    }
    let over_limit = [&ARROW[..2], &many_comments, &ARROW[2..]].concat();
    assert_eq!(jpeg::decode(&over_limit).err(), Some(Code::Metadata));
}

#[test]
fn i07_i11_compare_only_the_approved_dimensions_and_profile() {
    let (doc, rgb) = jpeg::decode(ARROW).unwrap();
    let wrong = Document::Jpeg {
        width: 80,
        height: 80,
        orientation: 1,
    };
    let pdf = Document::Pdf {
        pages: 1,
        tagged: false,
    };
    assert_eq!(jpeg::encode(ARROW, wrong, 85), Err(Code::Changed));
    for bad in [0, 101, 255] {
        assert_eq!(jpeg::encode(ARROW, doc, bad), Err(Code::Quality));
        assert_eq!(jpeg::software_encode(&rgb, bad), Err(Code::Quality));
    }
    let mut unmodified = vec![42];
    let crop = Crop::fit(doc, 40).unwrap();
    assert_eq!(
        jpeg::preview(ARROW, pdf, crop, &mut unmodified),
        Err(Code::Protocol)
    );
    assert_eq!(
        jpeg::preview(ARROW, wrong, crop, &mut unmodified),
        Err(Code::Invalid)
    );
    assert_eq!(unmodified, [42]);
    let plain = jpeg::software_encode(&rgb, 85).unwrap();
    assert_eq!(jpeg::validate(ARROW, &plain, doc), Err(Code::Invalid));
    let mut copy = jpeg::encode(ARROW, doc, 85).unwrap();
    let profile = copy
        .windows(12)
        .position(|w| w == b"ICC_PROFILE\0")
        .unwrap();
    copy[profile + 14 + 4] ^= 1;
    assert_eq!(jpeg::validate(ARROW, &copy, doc), Err(Code::Invalid));
}

#[test]
fn f01_i11_empty_or_mismatched_codec_io_never_replaces_an_output() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("s0000.png");
    let output = temp.path().join("candidate.png");
    assert_eq!(read(&input), Err(Code::Access));
    let file = File::create_new(&input).unwrap();
    assert_eq!(read(&input), Err(Code::FileSize));
    file.set_len(FILE_BYTES + 1).unwrap();
    assert_eq!(read(&input), Err(Code::FileSize));
    assert_eq!(write(&output, &[]), Err(Code::Limit));
    assert!(!output.exists());
    write(&output, RAMP).unwrap();
    assert_eq!(write(&output, RGB), Err(Code::NameTaken));
    assert_eq!(read(&output).unwrap(), RAMP);
    assert_eq!(decode(RAMP, Format::Pdf).err(), Some(Code::Protocol));
}
