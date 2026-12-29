use super::*;
#[cfg(feature = "lab-baselines")]
use std::{fs, hint::black_box, path::PathBuf, time::Instant};

// Baseline from the full raster sheets. It never reads the strip dictionary.
fn reference(src: &[u8], dim: usize, out: &mut [u8]) {
    if dim == SIDE {
        out.copy_from_slice(src);
        return;
    }
    let positions = (0..dim)
        .map(|i| {
            let v = (((i * 2 + 1) * SIDE * 128 / dim).saturating_sub(128)).min((SIDE - 1) * 256);
            (v >> 8, ((v >> 8) + 1).min(SIDE - 1), (v & 255) as u32)
        })
        .collect::<Vec<_>>();
    for (y, &(sy, ny, dy)) in positions.iter().enumerate() {
        for (x, &(sx, nx, dx)) in positions.iter().enumerate() {
            for k in 0..4 {
                let row = |j: usize| {
                    src[(j * SIDE + sx) * 4 + k] as u32 * (256 - dx)
                        + src[(j * SIDE + nx) * 4 + k] as u32 * dx
                };
                out[(y * dim + x) * 4 + k] =
                    ((row(sy) * (256 - dy) + row(ny) * dy + 32768) >> 16) as u8;
            }
        }
    }
}

#[test]
fn refuses_invalid_assets_sizes_and_indices() {
    assert!(Scale::new(0).is_none());
    assert!(Scale::new(1536).is_some());
    assert!(Scale::new(1537).is_none());
    assert!(Scale::new(usize::MAX).is_none());
    let scale = Scale::new(192).unwrap();
    let valid = Atlas {
        strips: &[42; STRIP],
        index: &[0; MAP_FRAME],
    };
    let mut out = vec![0; 192 * 192 * 4];
    assert!(scale.draw(valid, usize::MAX, &mut out).is_none());
    assert!(scale.draw(valid, 1, &mut out).is_none());
    assert!(scale.draw(valid, 0, &mut out[1..]).is_none());
    for art in [
        Atlas {
            index: &valid.index[2..],
            ..valid
        },
        Atlas {
            index: &valid.index[1..],
            ..valid
        },
        Atlas {
            strips: &valid.strips[1..],
            ..valid
        },
        Atlas {
            strips: &[],
            ..valid
        },
        Atlas {
            index: &[0xff; MAP_FRAME],
            ..valid
        },
    ] {
        assert!(scale.draw(art, 0, &mut out).is_none());
    }
    scale.draw(valid, 0, &mut out).unwrap();
    assert!(out.iter().all(|b| *b == 42));
}

#[test]
fn rejects_bad_regions_without_touching_retained_pixels() {
    let atlas = Atlas {
        strips: &[0; STRIP],
        index: &[0; MAP_FRAME],
    };
    for side in [1, 32, SIDE, SIDE + 1] {
        let scale = Scale::new(side).unwrap();
        let mut dst = vec![0x5a; side * side * 4];
        let n = side as i32;
        for rect in [
            [-1, 0, n, n],
            [0, i32::MIN, n, n],
            [0, 0, -1, n],
            [0, 0, n, -1],
            [n, 0, n, n],
            [0, n, n, n],
            [1, 0, 0, n],
            [0, 1, n, 0],
            [0, 0, n + 1, n],
            [0, 0, n, i32::MAX],
        ] {
            assert!(scale.draw_region(atlas, 0, &mut dst, rect).is_none());
        }
        let rect = [0, 0, 1, 1];
        assert!(scale.draw_region(atlas, 1, &mut dst, rect).is_none());
        assert!(scale.draw_region(atlas, 0, &mut dst[1..], rect).is_none());
        assert!(dst.iter().all(|&c| c == 0x5a));
    }
}

#[test]
fn draws_only_requested_pixels_with_full_surface_stride() {
    // Vary both the strip and the position inside it. A one-pixel shift
    // or scaling a cropped image as if it were a new surface must fail.
    let strips = (0..STRIP * 256)
        .map(|i| ((i * 37 + (i >> 7)) & 255) as u8)
        .collect::<Vec<_>>();
    let index = (0..MAP_FRAME / 2)
        .flat_map(|i| ((i % 256) as u16).to_le_bytes())
        .collect::<Vec<_>>();
    let atlas = Atlas {
        strips: &strips,
        index: &index,
    };
    for side in [1, 31, 32, 33, 191, 384, 385, 1536] {
        let scale = Scale::new(side).unwrap();
        let mut full = vec![0; 4 * side * side];
        scale.draw(atlas, 0, &mut full).unwrap();
        let n = side as i32;
        for [l, t, r, b] in [
            [0, 0, 1, 1],
            [n - 1, n - 1, n, n],
            [0, n / 2, n, n / 2 + 1],
            [n / 2, 0, n / 2 + 1, n],
            [31.min(n - 1), n / 4, 68.min(n), n - n / 4],
        ] {
            let mut actual = vec![0xcd; full.len() + 2];
            let mut expected = actual.clone();
            for y in t as usize..b as usize {
                let first = (y * side + l as usize) * 4;
                let end = (y * side + r as usize) * 4;
                expected[first + 1..end + 1].copy_from_slice(&full[first..end]);
            }
            scale
                .draw_region(atlas, 0, &mut actual[1..=full.len()], [l, t, r, b])
                .unwrap();
            assert!(expected == actual, "bad region {l},{t} to {r},{b} at {n}");
        }
    }
}

#[test]
fn changes_include_bilinear_neighbours_and_edge_strips() {
    let mut strips = [0; STRIP * 3];
    strips[STRIP] = 255;
    strips[3 * STRIP - 2] = 255;
    let mut index = vec![0; MAP_FRAME * 5];
    index[MAP_FRAME] = 1;
    index[3 * MAP_FRAME - 2] = 2;
    index[3 * MAP_FRAME + 173 * MAP_ROW + 12] = 1;
    // An invalid strip cannot be used to narrow an update.
    index[4 * MAP_FRAME] = 3;
    let atlas = Atlas {
        strips: &strips,
        index: &index,
    };
    let s = Scale::new(SIDE).unwrap();
    assert_eq!(s.changed_rect(atlas, 0, 1), Some([0, 0, 1, 1]));
    assert_eq!(s.changed_rect(atlas, 2, 0), Some([383, 383, 384, 384]));
    assert_eq!(s.changed_rect(atlas, 1, 2), Some([0, 0, 384, 384]));
    assert_eq!(s.changed_rect(atlas, 3, 3), None);
    assert_eq!(s.changed_rect(atlas, 0, 4), None);
    assert_eq!(s.changed_rect(atlas, 3, usize::MAX), None);
    for dim in [1, 17, 191, 192, 301, 384, 385, 768, 1536] {
        let scale = Scale::new(dim).unwrap();
        let mut actual = vec![0; 4 * dim * dim];
        for n in 1..=3 {
            let bounds = scale.changed_rect(atlas, 0, n);
            assert_eq!(bounds, scale.changed_rect(atlas, n, 0));
            scale.draw(atlas, n, &mut actual).unwrap();
            for (i, p) in actual.as_chunks::<4>().0.iter().enumerate() {
                if *p != [0; 4] {
                    let [l, t, r, b] = bounds.unwrap();
                    assert!((l..r).contains(&((i % dim) as i32)));
                    assert!((t..b).contains(&((i / dim) as i32)));
                }
            }
        }
    }
}

#[test]
fn nonsequential_frames_are_exact_at_strip_boundaries() {
    let strips = (0..STRIP * 257)
        .map(|i| ((i * 31 + (i >> 7)) % 256) as u8)
        .collect::<Vec<_>>();
    let ids = (0..MAP_FRAME)
        .map(|i| ((i * 131) % 257) as u16)
        .collect::<Vec<_>>();
    let index = ids.iter().flat_map(|i| i.to_le_bytes()).collect::<Vec<_>>();
    let expanded = ids
        .iter()
        .flat_map(|&i| {
            let start = i as usize * STRIP;
            strips[start..start + STRIP].iter().copied()
        })
        .collect::<Vec<_>>();
    let atlas = Atlas {
        strips: &strips,
        index: &index,
    };
    for dim in [1, 17, 192, 301, 384, 391] {
        let scale = Scale::new(dim).unwrap();
        let mut actual = vec![0xcc; dim * dim * 4 + 2];
        let mut expected = vec![0; dim * dim * 4];
        for n in [1, 0, 1] {
            let raw = &expanded[n * ROW * SIDE..][..ROW * SIDE];
            reference(raw, dim, &mut expected);
            scale
                .draw(atlas, n, &mut actual[1..=expected.len()])
                .unwrap();
            assert!(
                actual[1..=expected.len()] == expected,
                "bad frame {n} at {dim}"
            );
            assert_eq!((actual[0], actual.last().copied()), (0xcc, Some(0xcc)));
        }
    }
}

#[test]
fn b06_retained_update_after_a_skipped_drawing() {
    // The middle drawing changes a strip that remains changed in the last
    // one. If the middle drawing expires before presentation, a 1 -> 2
    // update would leave that strip stale on the actual display.
    let mut strips = [10, 20, 30, 255].repeat(32);
    strips.extend([110, 220, 130, 255].repeat(32));
    let mut index = vec![0; 3 * MAP_FRAME];
    for n in [1, 2] {
        index[n * MAP_FRAME + 191 * MAP_ROW + 5 * 2] = 1;
    }
    index[2 * MAP_FRAME + 192 * MAP_ROW + 8 * 2] = 1;
    let atlas = Atlas {
        strips: &strips,
        index: &index,
    };
    let scale = Scale::new(17).unwrap();
    let mut retained = [0xcd; 17 * 17 * 4 + 2];
    let mut expected = retained;
    let interior = 1..retained.len() - 1;
    scale
        .draw(atlas, 0, &mut retained[interior.clone()])
        .unwrap();
    scale
        .draw(atlas, 2, &mut expected[interior.clone()])
        .unwrap();
    // At (8,8) the filter averages the four samples around (191.5,191.5).
    // One of the four changed. At (11,8), two of the four changed.
    for (x, bgra) in [(8, [35, 70, 55, 255]), (11, [60, 120, 80, 255])] {
        let start = 1 + (8 * 17 + x) * 4;
        assert_eq!(expected[start..start + 4], bgra);
    }
    let mut stale = retained;
    for (from, dest) in [(1, &mut stale), (0, &mut retained)] {
        let rect = scale.changed_rect(atlas, from, 2).unwrap();
        scale
            .draw_region(atlas, 2, &mut dest[interior.clone()], rect)
            .unwrap();
    }
    assert_ne!(stale, expected);
    assert_eq!(retained, expected);
}

// Xlib's PutSubImage splits large writes even when BIG-REQUESTS is
// available. The private Xvfb server's core limit is 65,535 4-byte words,
// including the 24-byte PutImage header. A row of 32-bit BGRA needs no
// further padding. Avoid splitting even an interrupted gesture across
// writes on the copied path. Check every DPI from 100% through 250%.
#[cfg(feature = "lab-baselines")]
fn check_transfer_size(atlas: Atlas<'_>) {
    const MAX: i32 = 4 * u16::MAX as i32;
    const HEADER: i32 = 24;
    let mut largest = 0;
    let mut count = 0;
    for dpi in 96..=240 {
        let scale = Scale::new(2 * dpi).unwrap();
        for from in 0..19 {
            for to in 0..19 {
                if from == to || matches!((from, to), (0, 17) | (17, 0)) {
                    continue;
                }
                let [l, t, r, b] = scale
                    .changed_rect(atlas, from, to)
                    .expect("different drawings must have an update rectangle");
                let bytes = (r - l) * (b - t) * 4 + HEADER;
                assert!(
                    (HEADER + 4..=MAX).contains(&bytes),
                    "split X11 update from {from} to {to} at {dpi} DPI, {bytes} bytes"
                );
                largest = largest.max(bytes);
                count += 1;
            }
        }
    }
    assert_eq!(count, 145 * 340);
    println!("{count} one-request transfers checked, largest {largest} of {MAX} bytes");
}

// Run these two through scripts/qa/art.py. A GUI-only test run has no
// raster cache and must not count either benchmark as a passing test.
#[cfg(feature = "lab-baselines")]
#[test]
#[ignore = "All 19 real rasters and the optional B16 paired rendering benchmark"]
fn all_drawings_match_at_every_scale() {
    use std::io::Write;
    let folder = PathBuf::from(
        std::env::var_os("MIRELLE_ATLAS_CACHE")
            .expect("set MIRELLE_ATLAS_CACHE to the raster cache"),
    );
    let raw = ["read", "look", "turn", "work", "saved", "attention"]
        .into_iter()
        .flat_map(|name| fs::read(folder.join(format!("{name}.bgra"))).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(raw.len(), 19 * SIDE * ROW);
    let strips = fs::read(folder.join("strips.bin")).unwrap();
    let map = fs::read(folder.join("index.bin")).unwrap();
    assert_eq!(map.len(), 19 * MAP_FRAME);
    let atlas = Atlas {
        strips: &strips,
        index: &map,
    };
    let frames = raw.as_chunks::<{ ROW * SIDE }>().0;
    let mut pixels = 0;
    let mut pairs = 0;
    for dpi in 96..=240 {
        let dim = 2 * dpi;
        let scale = Scale::new(dim).unwrap();
        let mut expected = vec![0; dim * dim * 4];
        let mut actual = vec![0xaa; dim * dim * 4];
        let mut still = vec![0; dim * dim * 4];
        scale.draw(atlas, 0, &mut still).unwrap();
        let mut drawings = vec![vec![]; 19];
        for n in (0..19).rev() {
            reference(&frames[n], dim, &mut expected);
            scale.draw(atlas, n, &mut actual).unwrap();
            assert!(expected == actual, "frame {n} differs at side {dim}");
            assert!(
                actual
                    .iter()
                    .skip(3)
                    .step_by(4)
                    .eq(still.iter().skip(3).step_by(4)),
                "frame {n} altered the scaled silhouette at side {dim}"
            );
            pixels += dim * dim;
            drawings[n] = actual.clone();
        }
        // Apply just the submitted rectangle to any preceding drawing.
        // This also covers stalls, new gestures and mid-clip cancellation.
        for (i, previous) in drawings.iter().enumerate() {
            for (j, next) in drawings.iter().enumerate() {
                actual.copy_from_slice(previous);
                if let Some([l, t, r, b]) = scale.changed_rect(atlas, i, j) {
                    assert!(l >= 0 && t >= 0 && l < r && t < b);
                    assert!(r <= dim as i32 && b <= dim as i32);
                    scale
                        .draw_region(atlas, j, &mut actual, [l, t, r, b])
                        .unwrap();
                }
                assert!(actual == *next, "stale pixels from {i} to {j} at {dim}");
                pairs += 1;
            }
        }
    }
    assert_eq!(pixels, 330_335_520);
    assert_eq!(pairs, 145 * 19 * 19);
    println!("All 19 frames exact at 145 scales, {pixels} BGRA pixels");
    println!("All {pairs} arbitrary prior and current frame pairs reconstruct exactly");
    check_transfer_size(atlas);
    let Some(path) = std::env::var_os("MIRELLE_ATLAS_BENCH") else {
        return;
    };
    let mut out = fs::File::create_new(path).unwrap();
    writeln!(out, "side,iteration,frame,first,full_ns,strips_ns").unwrap();
    let mut seed =
        std::env::var("MIRELLE_ATLAS_SEED").map_or(41, |seed| seed.parse::<u64>().unwrap());
    for side in [192, 240, 288, 336, 384] {
        let scale = Scale::new(side).unwrap();
        let mut expected = vec![0; side * side * 4];
        let mut actual = vec![0; side * side * 4];
        for iteration in 0..=30 {
            for (n, frame) in frames.iter().enumerate() {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let first = (seed >> 63) as usize;
                let mut times = [0u128; 2];
                for mode in [first, first ^ 1] {
                    let start = Instant::now();
                    if mode == 0 {
                        reference(black_box(frame), side, black_box(&mut expected));
                    } else {
                        scale
                            .draw(black_box(atlas), n, black_box(&mut actual))
                            .unwrap();
                    }
                    times[mode] = start.elapsed().as_nanos();
                }
                assert!(expected == actual);
                writeln!(
                    out,
                    "{side},{iteration},{n},{first},{},{}",
                    times[0], times[1]
                )
                .unwrap();
            }
        }
    }
}

#[cfg(feature = "lab-baselines")]
#[test]
#[ignore = "Compare full and retained rendering with real drawings"]
fn retained_surface_cost() {
    use std::io::Write;
    let file = std::env::var_os("MIRELLE_REGION_BENCH").expect("set the region benchmark CSV path");
    let folder = PathBuf::from(std::env::var_os("MIRELLE_ATLAS_CACHE").unwrap());
    let mut out = fs::File::create_new(file).unwrap();
    let strips = fs::read(folder.join("strips.bin")).unwrap();
    let map = fs::read(folder.join("index.bin")).unwrap();
    let atlas = Atlas {
        strips: &strips,
        index: &map,
    };
    let changes = [
        0usize, 1, 2, 0, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 0,
    ];
    let mut random =
        std::env::var("MIRELLE_ATLAS_SEED").map_or(41, |seed| seed.parse::<u64>().unwrap());
    writeln!(
        out,
        "side,iteration,from,to,pixels,full_first,full_ns,region_ns"
    )
    .unwrap();
    for side in [192, 240, 288, 336, 384, 480] {
        let s = Scale::new(side).unwrap();
        let mut full = vec![0; side * side * 4];
        s.draw(atlas, 0, &mut full).unwrap();
        let mut partial = full.clone();
        for iteration in 0..=30 {
            for pair in changes.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
                let large_first = random >> 63 == 0;
                let mut times = [0u128; 2];
                let mut count = 0;
                for entire in [large_first, !large_first] {
                    let start = Instant::now();
                    let rect = s.changed_rect(black_box(atlas), a, b).unwrap();
                    if entire {
                        s.draw(black_box(atlas), b, black_box(&mut full)).unwrap();
                    } else {
                        s.draw_region(black_box(atlas), b, black_box(&mut partial), rect)
                            .unwrap();
                    }
                    black_box(rect);
                    times[usize::from(!entire)] = start.elapsed().as_nanos();
                    count = (rect[2] - rect[0]) * (rect[3] - rect[1]);
                }
                assert!(full == partial, "side {side} {a} to {b}");
                writeln!(
                    out,
                    "{side},{iteration},{a},{b},{count},{large_first},{},{}",
                    times[0], times[1]
                )
                .unwrap();
            }
        }
    }
}
