mod common;
use common::*;
use mirelle_broker::Crop;
use mirelle_core::{Action, Approval, Code, Document, Format, state::Phase};
use std::{
    fs,
    path::{Path, PathBuf},
};

const PNG: &[u8] = include_bytes!("../../../tests/fixtures/reference/ramp.png");
const JPG: &[u8] = include_bytes!("../../../tests/fixtures/reference/arrow.jpg");
const TINY: &[u8] = include_bytes!("../../../tests/fixtures/reference/tiny.jpg");
const APPROVE: Approval = Approval {
    repeats: false,
    lossy: true,
};

fn image(lab: &Lab, name: &str, bytes: &[u8]) -> PathBuf {
    let p = lab.path(name);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, bytes).unwrap();
    p
}
fn check_images(a: &Path, b: &Path, jpeg: bool) {
    if std::env::var_os("MIRELLE_RENDER").is_none() {
        return;
    }
    // Independently decode the saved stream. Pillow's reader has no dependency
    // on the worker, the Rust PNG decoder, WIC or Oxipng.
    let script = r#"
import sys
from PIL import Image
with Image.open(sys.argv[1]) as src, Image.open(sys.argv[2]) as dst:
    src.load()
    dst.load()
    assert src.size == dst.size
    assert src.mode == dst.mode
    assert src.info['icc_profile'] == dst.info['icc_profile']
    if sys.argv[3]=='jpeg':
        assert src.info['exif']==dst.info['exif']
        assert src.getexif()[274] == dst.getexif()[274] == 6
        assert src.getexif().get_ifd(0x8825)==dst.getexif().get_ifd(0x8825)
        assert src.info['comment']==dst.info['comment']
        assert dst.getpixel((6,6))[0]>215
        assert dst.getpixel((245,6))[1]>210
        assert dst.getpixel((6,145))[2]>210
    else:
        assert src.tobytes()==dst.tobytes()
        assert src.getpixel((0,0)) == dst.getpixel((0,0)) == (42,93,0,0)
        assert src.text==dst.text
"#;
    assert!(
        std::process::Command::new(
            std::env::var_os("MIRELLE_PYTHON").unwrap_or_else(|| "python3".into())
        )
        .args(["-c", script])
        .arg(a)
        .arg(b)
        .arg(if jpeg { "jpeg" } else { "png" })
        .status()
        .unwrap()
        .success()
    );
}

#[test]
fn e06_approved_pair_crops_and_exact_reviewed_bytes() {
    let lab = Lab::new();
    let b = &lab.broker;
    let paths = [
        image(&lab, "temp/海.png", PNG),
        image(&lab, "temp/arrow.jpeg", JPG),
    ];
    let rows = lab.inspect(&paths);
    assert_eq!(
        rows[1].doc(),
        Document::Jpeg {
            width: 255,
            height: 151,
            orientation: 6
        }
    );
    let dir = lab.path("Mirelle copies");
    let action = Action::Images { quality: 85 };
    assert!(matches!(
        b.prepare(
            &b.job(1, true),
            &rows,
            &action,
            Approval::default(),
            &dir,
            |_| {}
        ),
        Err(Code::Lossy)
    ));
    let job = b.job(2, true);
    let mut review = b
        .prepare(&job, &rows, &action, APPROVE, &dir, |_| {})
        .unwrap();
    assert_eq!(review.count(), 2);
    assert_eq!(job.phase(), Phase::Comparing);
    assert!(!dir.exists());
    assert_eq!(review.publish(), Err(Code::Choice));
    let png = review
        .preview(0, Crop::fit(rows[0].doc(), 128).unwrap())
        .unwrap();
    let n = png.pixels.len() / 2;
    assert_eq!(png.pixels[..n], png.pixels[n..]);
    assert_eq!(png.pixels[..4], [246, 246, 246, 255]);
    let crop = Crop {
        x: 0,
        y: 0,
        width: 13,
        height: 19,
        out_width: 13,
        out_height: 19,
    };
    let jpeg = review.preview(1, crop).unwrap();
    assert_eq!(jpeg.pixels.len(), 13 * 19 * 8);
    for p in jpeg.pixels.as_chunks::<4>().0 {
        assert!(p[0] > 200 && p[2] < 60 && p[3] == 255);
    }
    assert!(
        review
            .preview(
                1,
                Crop {
                    x: u32::MAX,
                    ..crop
                }
            )
            .is_err()
    );
    let stage = staged(&lab.path("cache")).unwrap();
    let expected = review
        .comparisons()
        .iter()
        .map(|r| {
            assert!(!r.skipped);
            let data = fs::read(stage.join(&r.name)).unwrap();
            assert_eq!(data.len() as u64, r.after);
            data
        })
        .collect::<Vec<_>>();
    review.approve(&dir).unwrap();
    assert!(review.preview(1, crop).is_err());
    assert_eq!(review.publish().unwrap(), dir);
    assert_eq!(review.count(), 2);
    for (i, name) in ["海-optimized.png", "arrow-compressed.jpg"]
        .iter()
        .enumerate()
    {
        let p = dir.join(name);
        assert_eq!(fs::read(&p).unwrap(), expected[i]);
        check_images(&paths[i], &p, i == 1);
    }
    assert_eq!(fs::read(&paths[0]).unwrap(), PNG);
    assert_eq!(fs::read(&paths[1]).unwrap(), JPG);
}

#[test]
fn e07_mixed_supported_skipped_repeated_names_and_one_smaller() {
    let lab = Lab::new();
    let b = &lab.broker;
    let paths = [
        image(&lab, "a/ramp.png", PNG),
        image(&lab, "b/ramp.png", PNG),
        image(&lab, "tiny.jpg", TINY),
        image(&lab, "fake.png", JPG),
        lab.pdf("one.pdf", &[1]),
        lab.path("a"),
    ];
    let result = b.inspect(&b.job(1, false), &[], &paths, |_| {}).unwrap();
    assert_eq!(result.skipped.len(), 2);
    assert_eq!(result.accepted.len(), 4);
    assert_eq!(result.accepted[3].doc().format(), Format::Pdf);
    let rows = &result.accepted[..3];
    let out = lab.path("batch");
    let action = Action::Images { quality: 100 };
    let mut review = b
        .prepare(&b.job(2, true), rows, &action, APPROVE, &out, |_| {})
        .unwrap();
    assert_eq!(review.comparisons()[1].name, "ramp-optimized (2).png");
    assert!(review.comparisons()[2].skipped);
    assert_eq!(review.count(), 2);
    review.approve(&out).unwrap();
    review.publish().unwrap();
    assert_eq!(fs::read_dir(&out).unwrap().count(), 2);
    drop(review);
    let out = lab.path("one eligible");
    let mut review = b
        .prepare(&b.job(3, true), &rows[1..], &action, APPROVE, &out, |_| {})
        .unwrap();
    assert_eq!(review.count(), 1);
    assert!(review.is_directory());
    review.approve(&out).unwrap();
    review.publish().unwrap();
    assert!(out.join("ramp-optimized.png").is_file());
    assert!(!out.join("tiny-compressed.jpg").exists());
}

#[test]
fn i09_cancel_retry_no_savings_and_oversized_headers() {
    let lab = Lab::new();
    let b = &lab.broker;
    let path = image(&lab, "tiny.jpg", TINY);
    let rows = lab.inspect(&[path]);
    let dst = lab.path("copy.jpg");
    let mut review = b
        .prepare(
            &b.job(11, true),
            &rows,
            &Action::Images { quality: 100 },
            APPROVE,
            &dst,
            |_| {},
        )
        .unwrap();
    assert_eq!(review.count(), 0);
    assert_eq!(review.approve(&dst), Err(Code::NoSavings));
    assert_eq!(review.publish(), Err(Code::NoSavings));
    assert!(!dst.exists());
    assert!(review.job().cancel());
    drop(review);
    let mut large = PNG.to_vec();
    large[16..20].copy_from_slice(&20_000u32.to_be_bytes());
    let crc = crc32fast::hash(&large[12..29]);
    large[29..33].copy_from_slice(&crc.to_be_bytes());
    let result = b
        .inspect(
            &b.job(12, false),
            &[],
            &[image(&lab, "large.png", &large)],
            |_| {},
        )
        .unwrap();
    assert_eq!(result.skipped[0].1, Code::ImageLimit);
}

#[test]
fn f05_staged_substitution_is_never_published() {
    let lab = Lab::new();
    let b = &lab.broker;
    let rows = lab.inspect(&[image(&lab, "test.png", PNG)]);
    let dst = lab.path("new.png");
    let mut review = b
        .prepare(
            &b.job(4, true),
            &rows,
            &Action::Images { quality: 85 },
            Approval::default(),
            &dst,
            |_| {},
        )
        .unwrap();
    let stage = staged(&lab.path("cache")).unwrap();
    let mut bytes = fs::read(&stage).unwrap();
    bytes[13] ^= 1;
    let modified = fs::write(stage, bytes);
    review.approve(&dst).unwrap();
    if modified.is_ok() {
        assert_eq!(review.publish(), Err(Code::Invalid));
        assert!(!dst.exists());
    } else {
        assert!(matches!(modified, Err(ref e) if matches!(e.raw_os_error(),Some(32|5))));
        assert_eq!(review.publish(), Ok(dst));
    }
}
