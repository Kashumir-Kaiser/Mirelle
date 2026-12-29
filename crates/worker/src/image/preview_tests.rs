use super::*;
use std::sync::Mutex;

fn detail() -> Crop {
    Crop {
        x: 8,
        y: 4,
        width: 256,
        height: 256,
        out_width: 256,
        out_height: 256,
    }
}

fn jpeg(width: u32, height: u32) -> Document {
    Document::Jpeg {
        width,
        height,
        orientation: 6,
    }
}

#[test]
fn b13_overlap_is_limited_to_bounded_jpeg_previews() {
    let doc = jpeg(4000, 3000);
    let sizes = [16 << 20; 2];
    let crop = detail();
    let large = Crop {
        width: 512,
        height: 512,
        out_width: 512,
        out_height: 512,
        ..crop
    };
    for c in [
        large,
        crop,
        Crop {
            width: 704,
            height: 704,
            out_width: 704,
            out_height: 704,
            ..large
        },
    ] {
        assert!(can_overlap(doc, c, sizes, 2));
        assert!(can_overlap(jpeg(4000, 4000), c, sizes, 8));
        assert!(can_overlap(jpeg(1000, 1000), c, sizes, 4));
        assert!(!can_overlap(doc, c, sizes, 1));
        assert!(!can_overlap(jpeg(1000, 999), c, sizes, 2));
        assert!(!can_overlap(jpeg(4000, 4001), c, sizes, 2));
        let png = Document::Png {
            width: 4000,
            height: 3000,
        };
        assert!(!can_overlap(png, c, sizes, 2));
        for i in 0..2 {
            let mut bigger = sizes;
            bigger[i] += 1;
            assert!(!can_overlap(doc, c, bigger, 2));
        }
    }
    assert!(can_overlap(doc, Crop::fit(doc, 256).unwrap(), sizes, 2));
    assert!(!can_overlap(doc, Crop::fit(doc, 256).unwrap(), sizes, 1));
    assert!(can_overlap(doc, Crop::fit(doc, 512).unwrap(), sizes, 2));
    let square = jpeg(4000, 4000);
    assert!(!can_overlap(
        square,
        Crop::fit(square, 512).unwrap(),
        sizes,
        2
    ));
    for c in [
        Crop::fit(doc, 1024).unwrap(),
        Crop {
            width: 705,
            out_width: 705,
            ..large
        },
        Crop {
            height: 705,
            out_height: 705,
            ..large
        },
        Crop {
            out_width: 255,
            ..crop
        },
        Crop {
            out_height: 255,
            ..crop
        },
    ] {
        assert!(!can_overlap(doc, c, sizes, 2));
    }
}

#[test]
fn b13_each_side_is_rendered_once_in_the_requested_order() {
    for together in [false, true] {
        let callers = Mutex::new([None, None]);
        let p = pair(8, together, |index, out| {
            let mut seen = callers.lock().unwrap();
            assert!(seen[index].replace(thread::current().id()).is_none());
            out.extend_from_slice(if index == 0 { b"LEFT" } else { b"NEXT" });
            Ok(())
        })
        .unwrap();
        assert_eq!(p, b"LEFTNEXT");
        let ids = callers.into_inner().unwrap();
        assert_eq!(ids[0], Some(thread::current().id()));
        assert_eq!(ids[0] != ids[1], together);
    }
}

#[test]
fn b13_short_long_or_failed_side_never_returns_a_preview() {
    for together in [true, false] {
        for side in [0, 1] {
            for error in [Code::Invalid, Code::Codec, Code::FileSize] {
                let result = pair(8, together, |i, p| {
                    if i == side {
                        return Err(error);
                    }
                    p.extend_from_slice(b"good");
                    Ok(())
                });
                assert_eq!(result, Err(error));
            }
            for length in [0, 3, 5] {
                let result = pair(8, together, |i, p| {
                    p.extend_from_slice(&[0; 5][..if i == side { length } else { 4 }]);
                    Ok(())
                });
                assert_eq!(result, Err(Code::Invalid));
            }
        }
    }
}

#[test]
fn b13_comparison_joins_the_second_decoder_even_after_a_failure() {
    let result = pair(8, true, |i, _| {
        if i == 0 {
            Err(Code::Invalid)
        } else {
            Err(Code::Codec)
        }
    });
    assert_eq!(result, Err(Code::Invalid));
    let panicked = pair(8, true, |i, p| {
        if i == 1 {
            panic!("synthetic decoder failure");
        }
        p.extend_from_slice(b"good");
        Ok(())
    });
    assert_eq!(panicked, Err(Code::Worker));
}

#[test]
fn b13_staged_size_cannot_change_between_open_and_decode() {
    let dir = tempfile::tempdir().unwrap();
    let name = dir.path().join("preview.bin");
    std::fs::write(&name, []).unwrap();
    assert!(matches!(Staged::open(&name), Err(Code::FileSize)));
    for change in [b"x".as_slice(), b"xyz"] {
        std::fs::write(&name, b"xy").unwrap();
        let file = Staged::open(&name).unwrap();
        std::fs::write(&name, change).unwrap();
        assert_eq!(file.read(), Err(Code::Invalid));
    }
}

#[test]
fn b13_parallel_bytes_agree_with_serial_jpeg_decoding() {
    let first = include_bytes!("../../../../tests/fixtures/reference/arrow.jpg");
    let (image, _) = jpeg::decode(first).unwrap();
    let second = jpeg::encode(first, image, 75).unwrap();
    let crop = Crop::fit(image, 256).unwrap();
    let n = crop.length(image).unwrap();
    let render = |i: usize, p: &mut Vec<u8>| {
        jpeg::preview(if i == 0 { first } else { &second }, image, crop, p)
    };
    let serial = pair(n, false, render).unwrap();
    let concurrent = pair(n, true, render).unwrap();
    assert_eq!(concurrent.len(), n);
    assert!(concurrent == serial);
}

#[test]
fn b13_bands_match_full_decoding_on_all_orientations_and_short_last_block() {
    use super::super::Raster;
    let (width, height) = (2001u32, 2003u32);
    let bytes: Vec<_> = (0..width * height * 3)
        .map(|i| i.wrapping_mul(391) as u8)
        .collect();
    let mut raster = Raster {
        width,
        height,
        channels: 3,
        blue_first: cfg!(windows),
        key: None,
        bytes,
    };
    for orientation in 1..=8 {
        let doc = Document::Jpeg {
            width,
            height,
            orientation,
        };
        let (w, h) = doc.dimensions().unwrap();
        for (x, y) in [(0, 0), (w - 53, h - 21), (847, 1020)] {
            let crop = Crop {
                x,
                y,
                width: 53,
                height: 21,
                out_width: 53,
                out_height: 21,
            };
            let rows = wire::Band::new(doc, crop).unwrap();
            let a = (rows.y * width * 3) as usize;
            let b = a + (rows.rows * width * 3) as usize;
            let pack = |bytes: &[u8]| -> Vec<u8> {
                bytes
                    .chunks_exact(width as usize * 3)
                    .flat_map(|row| {
                        row[rows.x as usize * 3..(rows.x + rows.width) as usize * 3]
                            .iter()
                            .copied()
                    })
                    .collect()
            };
            let mut data = pack(&raster.bytes[a..b]);
            let mut expected = vec![];
            raster.sample(doc, crop, &mut expected).unwrap();
            for v in &mut raster.bytes[a..b] {
                *v ^= 0x63;
            }
            data.extend(pack(&raster.bytes[a..b]));
            raster.sample(doc, crop, &mut expected).unwrap();
            assert_eq!(band(doc, crop, &data[..]).unwrap(), expected);
            assert!(band(doc, crop, &data[..data.len() - 1]).is_err());
            data.push(1);
            assert!(band(doc, crop, &data[..]).is_err());
        }
    }
}
