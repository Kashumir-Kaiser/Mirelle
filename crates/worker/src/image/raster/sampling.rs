//! Pixel equivalence and time comparison for the opaque preview path.
use super::*;
use std::{fs::File, io::Write, time::Instant};

fn surface(width: u32, height: u32, blue_first: bool) -> Raster {
    Raster {
        width,
        height,
        channels: 3,
        key: None,
        blue_first,
        bytes: (0..(width * height * 3))
            .map(|n| n.wrapping_mul(0x9e3779b9).rotate_left(n % 29) as u8)
            .collect(),
    }
}

#[test]
fn b13_exact_opaque_sampling() {
    for blue_first in [false, true] {
        for orientation in 1..=8 {
            for (w, h) in [(7, 1), (1, 11), (32, 17), (193, 215), (413, 97)] {
                let doc = Document::Jpeg {
                    width: w,
                    height: h,
                    orientation,
                };
                let (dw, dh) = doc.dimensions().unwrap();
                for (x, y) in [(0, 0), (dw / 4, dh / 2), (dw / 2, dh / 4)] {
                    for side in [1, 2, 3, 11, 17, 32, 53, 257, 1024] {
                        let width = (dw - x).min(dw * 3 / 4 + 1);
                        let height = (dh - y).min(dh * 3 / 4 + 1);
                        let crop = Crop {
                            x,
                            y,
                            width,
                            height,
                            out_width: side.min(width),
                            out_height: side.min(height),
                        };
                        let region = Region::jpeg(doc, crop).unwrap();
                        let r = surface(region.width, region.height, blue_first);
                        let mut expected = vec![17, 19];
                        let mut actual = expected.clone();
                        r.composite(crop, region, (w, h, orientation), &mut expected);
                        r.sample_region(doc, crop, region, &mut actual).unwrap();
                        assert_eq!(expected.len(), crop.length(doc).unwrap() / 2 + 2);
                        assert!(expected == actual, "mismatch {blue_first} {doc:?} {crop:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn b13_exact_box_rounding_and_keyed_alpha() {
    // A 0.5 tie between adjacent samples always rounds up. A keyed color
    // must instead use the exact same premultiplied path as RGBA.
    let doc = Document::Png {
        width: 2,
        height: 1,
    };
    let mut rgb = surface(2, 1, false);
    rgb.bytes = vec![0, 6, 254, 1, 7, 255];
    let mut pixels = Vec::new();
    let crop = Crop::fit(doc, 1).unwrap();
    rgb.sample(doc, crop, &mut pixels).unwrap();
    assert_eq!(pixels, [255, 7, 1, 255]);
    rgb.key = Some([0, 6, 254]);
    pixels.clear();
    rgb.sample(doc, crop, &mut pixels).unwrap();
    assert_eq!(pixels, [251, 127, 124, 255]);
    let rgba = Raster {
        width: 2,
        height: 1,
        channels: 4,
        key: None,
        blue_first: false,
        bytes: vec![0, 6, 254, 0, 1, 7, 255, 255],
    };
    let mut actual = Vec::new();
    rgba.sample(doc, crop, &mut actual).unwrap();
    assert_eq!(actual, pixels);
}

#[test]
fn b13_invalid_region_fails_before_appending() {
    let doc = Document::Jpeg {
        width: 17,
        height: 19,
        orientation: 6,
    };
    let crop = Crop {
        x: 2,
        y: 3,
        width: 9,
        height: 13,
        out_width: 5,
        out_height: 7,
    };
    let r = surface(12, 11, true);
    for region in [
        Region {
            x: 0,
            y: 0,
            width: 12,
            height: 11,
        },
        Region {
            x: 1,
            y: 1,
            width: 17,
            height: 19,
        },
        Region {
            x: u32::MAX,
            y: 0,
            width: 12,
            height: 11,
        },
    ] {
        let mut output = vec![7, 13];
        assert_eq!(
            r.sample_region(doc, crop, region, &mut output),
            Err(Code::Invalid)
        );
        assert_eq!(output, [7, 13]);
    }
}

#[test]
#[ignore = "B13 sampling benchmark. Run with scripts/qa/sampling.py"]
fn b13_paired_sampler() {
    let path = std::env::var_os("MIRELLE_SAMPLING_PAIRS")
        .filter(|v| !v.is_empty())
        .expect("set MIRELLE_SAMPLING_PAIRS before running this benchmark");
    let mut stream = File::create_new(path).unwrap();
    let mut seed = std::env::var("MIRELLE_SAMPLING_SEED")
        .unwrap()
        .parse::<u64>()
        .unwrap();
    writeln!(
        stream,
        "case,iteration,optimized_first,reference_ns,candidate_ns,bytes"
    )
    .unwrap();
    for (case, w, h, orientation, side, blue_first) in [
        ("fit", 4000, 3000, 1, 512, false),
        ("rotated", 4000, 3000, 6, 512, true),
        ("crop", 256, 256, 3, 256, true),
        ("wide", 1600, 1250, 1, 1024, false),
        ("zoom", 1024, 1024, 1, 1024, false),
        ("tall", 1024, 1024, 6, 1024, true),
    ] {
        let doc = Document::Jpeg {
            width: w,
            height: h,
            orientation,
        };
        let crop = Crop::fit(doc, side).unwrap();
        let region = Region::full(w, h);
        let r = surface(w, h, blue_first);
        let len = crop.length(doc).unwrap() / 2;
        let mut reference = Vec::with_capacity(len);
        let mut optimized = Vec::with_capacity(len);
        for i in 0..=30 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let first = seed >> 63 == 1;
            let mut durations = [0; 2];
            for candidate in [first, !first] {
                let now = Instant::now();
                if candidate {
                    r.opaque(crop, region, (w, h, orientation), &mut optimized);
                } else {
                    r.composite(crop, region, (w, h, orientation), &mut reference);
                }
                durations[candidate as usize] = now.elapsed().as_nanos();
            }
            assert!(reference == optimized && reference.len() == len);
            writeln!(
                stream,
                "{case},{i},{},{},{},{len}",
                u8::from(first),
                durations[0],
                durations[1]
            )
            .unwrap();
            reference.clear();
            optimized.clear();
        }
    }
    stream.flush().unwrap();
}
