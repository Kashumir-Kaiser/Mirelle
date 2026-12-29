//! A fresh worker verifies the reference pair, then a real review moves
//! over the same pixels. Different rows have the same dimensions.
mod common;
#[cfg(feature = "lab-counters")]
#[path = "detail/pans.rs"]
mod pans;
use common::{Lab, staged};
use mirelle_broker::{Crop, Review};
use mirelle_core::{Action, Approval, Code};
use std::fs;

fn scene(seed: u32) -> Vec<u8> {
    let mut state = seed;
    let mut rgb = Vec::with_capacity(1024 * 1024 * 3);
    for n in 0..1024 * 1024u32 {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        rgb.extend_from_slice(&[(state >> 24) as u8, (n >> 10) as u8, n as u8]);
    }
    let mut compressed = vec![];
    jpeg_encoder::Encoder::new(&mut compressed, 98)
        .encode(&rgb, 1024, 1024, jpeg_encoder::ColorType::Rgb)
        .unwrap();
    compressed
}

fn at(x: u32, y: u32, edge: u32) -> Crop {
    Crop {
        x,
        y,
        width: edge,
        height: edge,
        out_width: edge,
        out_height: edge,
    }
}

fn images(lab: &Lab) -> Review {
    let files = [lab.path("one.jpg"), lab.path("two.jpg")];
    for (file, seed) in files.iter().zip([71, 392]) {
        fs::write(file, scene(seed)).unwrap();
    }
    let rows = lab.inspect(&files);
    let job = lab.broker.job(3, true);
    let review = lab
        .broker
        .prepare(
            &job,
            &rows,
            &Action::Images { quality: 75 },
            Approval {
                lossy: true,
                repeats: false,
            },
            &lab.path("copies"),
            |_| {},
        )
        .unwrap();
    assert_eq!(review.count(), 2);
    review
}

fn check(view: &[u8], full: &[u8], crop: Crop) {
    let side = 1024 * 1024 * 4;
    let row = crop.width as usize * 4;
    assert_eq!(full.len(), side * 2);
    assert_eq!(view.len(), 2 * row * crop.height as usize);
    for (sub, entire) in view
        .chunks_exact(view.len() / 2)
        .zip(full.chunks_exact(side))
    {
        for (offset, line) in sub.chunks_exact(row).enumerate() {
            let start = ((crop.y as usize + offset) * 1024 + crop.x as usize) * 4;
            assert!(
                line == &entire[start..start + row],
                "Different pixels in line {offset} at ({},{})",
                crop.x,
                crop.y
            );
        }
    }
}

#[test]
fn e06_fit_actual_size_pans_switch_and_approval_keep_both_views_in_order() {
    let lab = Lab::new();
    let mut review = images(&lab);
    let full = [0, 1].map(|index| review.preview(index, at(0, 0, 1024)).unwrap().pixels);
    assert_ne!(&full[0][..64], &full[1][..64]);
    let fit = Crop {
        out_width: 230,
        out_height: 230,
        ..at(0, 0, 1024)
    };
    review.preview(0, fit).unwrap();
    #[cfg(feature = "lab-counters")]
    assert_eq!(review.detail_bytes(), 690 * 690 * 8);
    for (index, x, y) in [
        (0, 384, 384),
        (0, 448, 320),
        (0, 0, 0),
        (0, 64, 64),
        (1, 64, 64),
        (1, 768, 768),
        (1, 704, 704),
        (0, 704, 704),
        (0, 31, 729),
        (0, 752, 5),
    ] {
        let view = at(x, y, 256);
        let preview = review.preview(index, view).unwrap();
        assert_eq!(view, preview.crop);
        check(&preview.pixels, &full[index], view);
        #[cfg(feature = "lab-counters")]
        assert!(review.detail_bytes() + preview.pixels.len() <= 8 << 20);
    }
    let staged = staged(&lab.path("cache")).unwrap();
    let expected = review
        .comparisons()
        .iter()
        .map(|row| (row.name.clone(), fs::read(staged.join(&row.name)).unwrap()))
        .collect::<Vec<_>>();
    review.approve(&lab.path("copies")).unwrap();
    #[cfg(feature = "lab-counters")]
    assert_eq!(review.detail_bytes(), 0);
    assert!(matches!(review.preview(0, fit), Err(Code::Choice)));
    let final_dir = review.publish().unwrap();
    for (name, bytes) in expected {
        assert!(fs::read(final_dir.join(name)).unwrap() == bytes);
    }
}

#[test]
fn e06_cancellation_stops_a_cached_request() {
    let lab = Lab::new();
    let review = images(&lab);
    let crop = at(128, 128, 256);
    review.preview(1, crop).unwrap();
    assert!(review.job().cancel());
    assert!(matches!(review.preview(1, crop), Err(Code::Cancelled)));
    #[cfg(feature = "lab-counters")]
    assert_eq!(review.detail_bytes(), 0);
    assert!(!lab.path("copies").exists());
}

#[test]
fn i11_cache_hit_checks_for_an_equal_length_edit_before_showing_any_pixels() {
    let lab = Lab::new();
    let review = images(&lab);
    let crop = at(220, 220, 256);
    review.preview(0, crop).unwrap();
    let file = staged(&lab.path("cache"))
        .unwrap()
        .join(&review.comparisons()[0].name);
    let mut edited = fs::read(&file).unwrap();
    let n = edited.len();
    edited[n / 2] ^= 1;
    #[cfg(windows)]
    assert!(fs::write(&file, edited).is_err());
    #[cfg(not(windows))]
    {
        fs::write(&file, edited).unwrap();
        assert!(matches!(
            review.preview(0, at(284, 220, 256)),
            Err(Code::Invalid)
        ));
        #[cfg(feature = "lab-counters")]
        assert_eq!(review.detail_bytes(), 0);
    }
    assert!(!lab.path("copies").exists());
}

fn first_fit(lab: &Lab, view: Crop) -> Review {
    let file = lab.path("single.jpg");
    fs::write(&file, scene(879)).unwrap();
    let rows = lab.inspect(&[file]);
    let job = lab.broker.job(3, true).with_first_fit(view);
    let review = lab
        .broker
        .prepare(
            &job,
            &rows,
            &Action::Images { quality: 85 },
            Approval {
                lossy: true,
                repeats: false,
            },
            &lab.path("result.jpg"),
            |_| {},
        )
        .unwrap();
    assert_eq!(review.count(), 1);
    #[cfg(feature = "lab-counters")]
    assert_eq!(job.worker_requests(), 2);
    review
}

fn fit(size: u32) -> Crop {
    Crop {
        out_width: size,
        out_height: size,
        ..at(0, 0, 1024)
    }
}

#[test]
fn e06_validator_fit_equals_new_independent_preview_including_both_centers() {
    let lab = Lab::new();
    let view = fit(256);
    let mut review = first_fit(&lab, view);
    #[cfg(feature = "lab-counters")]
    assert_eq!(review.detail_bytes(), (256 * 256 + 704 * 704) * 8);
    let expected = fs::read(staged(&lab.path("cache")).unwrap()).unwrap();
    let first = review.preview(0, view).unwrap();
    #[cfg(feature = "lab-counters")]
    assert_eq!(review.detail_bytes(), 704 * 704 * 8);
    let center = review.preview(0, at(384, 384, 256)).unwrap();
    #[cfg(feature = "lab-counters")]
    assert_eq!(review.job().worker_requests(), 2);
    let second = review.preview(0, view).unwrap();
    assert!(first.pixels == second.pixels);
    let full = review.preview(0, at(0, 0, 1024)).unwrap();
    check(&center.pixels, &full.pixels, center.crop);
    #[cfg(feature = "lab-counters")]
    assert_eq!(review.job().worker_requests(), 4);
    review.approve(&lab.path("result.jpg")).unwrap();
    assert!(fs::read(review.publish().unwrap()).unwrap() == expected);
}

#[test]
fn e06_resize_discards_pending_view_and_cancellation_discards_both() {
    let lab = Lab::new();
    let review = first_fit(&lab, fit(256));
    let different = fit(187);
    let fresh = review.preview(0, different).unwrap();
    assert_eq!(fresh.crop, different);
    assert_eq!(fresh.pixels.len(), 187 * 187 * 8);
    #[cfg(feature = "lab-counters")]
    assert_eq!(review.job().worker_requests(), 3);
    assert!(review.job().cancel());
    assert!(matches!(review.preview(0, different), Err(Code::Cancelled)));
    #[cfg(feature = "lab-counters")]
    assert_eq!(review.detail_bytes(), 0);
    assert!(!lab.path("result.jpg").exists());
}

#[test]
fn i11_validator_view_rechecks_the_exact_staged_bytes_before_display() {
    let lab = Lab::new();
    let view = fit(256);
    let review = first_fit(&lab, view);
    let staged = staged(&lab.path("cache")).unwrap();
    let mut bytes = fs::read(&staged).unwrap();
    let offset = bytes.len() / 2;
    bytes[offset] ^= 1;
    #[cfg(windows)]
    {
        assert!(fs::write(&staged, &bytes).is_err());
        assert!(review.preview(0, view).is_ok());
    }
    #[cfg(not(windows))]
    {
        fs::write(&staged, bytes).unwrap();
        assert!(matches!(review.preview(0, view), Err(Code::Invalid)));
        #[cfg(feature = "lab-counters")]
        assert_eq!(review.detail_bytes(), 0);
    }
    assert!(!lab.path("result.jpg").exists());
}

#[test]
fn e06_partial_fit_hint_cannot_downgrade_file_validation() {
    let lab = Lab::new();
    let review = first_fit(&lab, at(96, 96, 256));
    #[cfg(feature = "lab-counters")]
    assert_eq!(review.detail_bytes(), 0);
    assert!(review.preview(0, fit(256)).is_ok());
    #[cfg(feature = "lab-counters")]
    assert_eq!(review.job().worker_requests(), 3);
}

#[test]
fn e06_desktop_first_view_reaches_the_verified_pair_before_the_first_pan() {
    use mirelle_desktop::{
        draft::{Draft, Item, Mode},
        viewport::{Change, Viewport},
    };

    let lab = Lab::new();
    let input = lab.path("source.jpg");
    fs::write(&input, scene(819)).unwrap();
    let mut draft = Draft::default();
    draft.accept(
        lab.inspect(std::slice::from_ref(&input))
            .into_iter()
            .map(Item::from)
            .collect(),
        false,
    );
    draft.edit().set_mode(Mode::Images);
    let output = lab.path("result.jpg");
    assert!(matches!(
        draft.confirm(&lab.broker, output.clone()),
        Err(Code::Lossy)
    ));
    draft.edit().approval.lossy = true;
    draft.changed();
    let doc = draft.active().items[0].doc();
    // Unequal panel sides catch swapped dimensions and rounding differences
    // between the early view and the first request from the review window.
    let (width, height) = (224, 256);
    let fit = Viewport::new(doc, width, height).unwrap();
    let center = fit.change(doc, Change::Actual).unwrap();
    let pan = center.change(doc, Change::Pan(1, 1)).unwrap();
    assert_ne!(center.crop, pan.crop);
    let request = draft
        .confirm(&lab.broker, output.clone())
        .unwrap()
        .initial_view(width, height);
    let ticket = request.job().ticket();
    let original = fs::read(&input).unwrap();
    let mut review = request.prepare(|_| {}).unwrap();
    assert_eq!(review.job().ticket(), ticket);
    assert_eq!(review.count(), 1);
    assert!(!output.exists());
    #[cfg(feature = "lab-counters")]
    assert_eq!(review.detail_bytes(), fit.crop.response_bytes(doc).unwrap());
    let first = review.preview(0, fit.crop).unwrap();
    assert_eq!(first.crop, fit.crop);
    assert_eq!(first.pixels.len(), fit.crop.length(doc).unwrap());
    let middle = review.preview(0, center.crop).unwrap();
    let moved = review.preview(0, pan.crop).unwrap();
    #[cfg(feature = "lab-counters")]
    assert_eq!(review.job().worker_requests(), 2);
    let full = review.preview(0, at(0, 0, 1024)).unwrap();
    check(&middle.pixels, &full.pixels, center.crop);
    check(&moved.pixels, &full.pixels, pan.crop);
    let independent = review.preview(0, fit.crop).unwrap();
    assert!(independent.pixels == first.pixels);
    #[cfg(feature = "lab-counters")]
    assert_eq!(review.job().worker_requests(), 4);
    assert!(!output.exists());
    let approved = fs::read(staged(&lab.path("cache")).unwrap()).unwrap();
    review.approve(&output).unwrap();
    assert_eq!(review.publish().unwrap(), output);
    assert!(fs::read(&output).unwrap() == approved);
    assert!(fs::read(&input).unwrap() == original);
}

// Verify an indexed fit against a new independent regional decode of the
// same staged pair. Alter the private scratch file without changing its
// length or timestamp. The next jump must discard the entire backing.
#[test]
fn b13_indexed_jumps_match_regions_and_reject_modified_rows() {
    use std::io::{Read, Seek, SeekFrom, Write};
    let lab = Lab::new();
    let source = lab.path("large.jpg");
    let mut jpg = Vec::new();
    let data: Vec<_> = (0..2048u32 * 2048 * 3)
        .map(|n| (n.wrapping_mul(0x7169395) >> 24) as u8)
        .collect();
    jpeg_encoder::Encoder::new(&mut jpg, 98)
        .encode(&data, 2048, 2048, jpeg_encoder::ColorType::Rgb)
        .unwrap();
    fs::write(&source, jpg).unwrap();
    let rows = lab.inspect(&[source]);
    let doc = rows[0].doc();
    let fit = Crop::fit(doc, 256).unwrap();
    let job = lab.broker.job(5, true).with_first_fit(fit);
    let review = lab
        .broker
        .prepare(
            &job,
            &rows,
            &Action::Images { quality: 75 },
            Approval {
                lossy: true,
                repeats: false,
            },
            &lab.path("out.jpg"),
            |_| {},
        )
        .unwrap();
    let scratch = || {
        let mut pending = vec![lab.path("cache")];
        while let Some(folder) = pending.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else if path.ends_with("pair.bgra") {
                    return Some(path);
                }
            }
        }
        None
    };
    let file = scratch().expect("private fit storage");
    assert_eq!(
        fs::metadata(&file).unwrap().len(),
        fit.indexed_bytes(doc).unwrap()
    );
    review.preview(0, fit).unwrap();
    let corner = at(1792, 1792, 256);
    let expected = review.preview(0, corner).unwrap().pixels;
    let mut handle = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&file)
        .unwrap();
    let time = handle.metadata().unwrap().modified().unwrap();
    let off = fit.response_bytes(doc).unwrap() as u64;
    handle.seek(SeekFrom::Start(off)).unwrap();
    let mut byte = [0];
    handle.read_exact(&mut byte).unwrap();
    handle.seek(SeekFrom::Start(off)).unwrap();
    handle.write_all(&[byte[0] ^ 1]).unwrap();
    handle.set_modified(time).unwrap();
    drop(handle);
    assert!(matches!(
        review.preview(0, at(0, 0, 256)),
        Err(Code::Invalid)
    ));
    assert!(!file.exists());
    assert_eq!(review.preview(0, corner).unwrap().pixels, expected);
    review.preview(0, fit).unwrap();
    assert!(scratch().is_some());
    drop(review);
    assert!(scratch().is_none());
}
