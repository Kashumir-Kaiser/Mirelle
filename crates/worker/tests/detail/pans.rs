//! B13. Exercise the real broker and worker on one large photo and
//! nineteen distinct smaller photos. Only the qualification driver calls this.
use super::{Lab, Review, at, scene};
use crate::common::staged;
use mirelle_broker::{Crop, Job, Preview};
use mirelle_core::{Action, Approval, Document};
use std::{fs, io::Write, path::PathBuf, time::Instant};

fn observe(
    review: &Review,
    job: &Job,
    row: usize,
    crop: Crop,
    expected_calls: u32,
) -> (Preview, u128, usize) {
    let calls = job.worker_requests();
    let started = Instant::now();
    let pair = review.preview(row, crop).unwrap();
    let us = started.elapsed().as_micros();
    assert_eq!(job.worker_requests() - calls, expected_calls);
    let live = pair.pixels.len() + review.detail_bytes();
    assert_eq!(pair.crop, crop);
    assert!(live <= 8 << 20);
    (pair, us, live)
}

fn overlap(front: &Preview, displaced: &Preview) {
    // Both pictures must agree across all 192 shared columns and all rows.
    let (left, right) = if front.crop.x < displaced.crop.x {
        (front, displaced)
    } else {
        (displaced, front)
    };
    assert_eq!(right.crop.x - left.crop.x, 64);
    assert_eq!(right.crop.y, left.crop.y);
    for pair in [left, right] {
        assert_eq!(pair.pixels.len(), 256 * 256 * 8);
    }
    for (a, b) in left
        .pixels
        .as_chunks::<1024>()
        .0
        .iter()
        .zip(right.pixels.as_chunks::<1024>().0)
    {
        assert!(a[256..] == b[..768], "Different shared pixels in the pan");
    }
}

#[test]
#[ignore = "Use scripts/qa/pans.py with the generated 12 MP corpus"]
fn b13_twenty_rows() {
    let root = PathBuf::from(
        std::env::var_os("MIRELLE_PAN_ROOT")
            .filter(|s| !s.is_empty())
            .expect("set MIRELLE_PAN_ROOT"),
    );
    let quality: u8 = fs::read_to_string(root.join("quality.txt"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(matches!(quality, 75 | 85 | 90));
    let lab = Lab::new();
    let mut inputs = vec![lab.path("photo-00.jpg")];
    fs::copy(root.join("large.jpg"), &inputs[0]).unwrap();
    for n in 1..20u32 {
        let name = lab.path(&format!("photo-{n:02}.jpg"));
        fs::write(&name, scene(879 + n)).unwrap();
        inputs.push(name);
    }
    let rows = lab.inspect(&inputs);
    assert_eq!(rows.len(), 20);
    assert_eq!(
        rows[0].doc(),
        Document::Jpeg {
            width: 4000,
            height: 3000,
            orientation: 6
        }
    );
    let job = lab.broker.job(2, true);
    let destination = lab.path("copies");
    let start = Instant::now();
    let mut review = lab
        .broker
        .prepare(
            &job,
            &rows,
            &Action::Images { quality },
            Approval {
                lossy: true,
                repeats: false,
            },
            &destination,
            |_| {},
        )
        .unwrap();
    let prepare = start.elapsed().as_micros();
    assert_eq!(review.count(), 20);
    let mut log = fs::File::create_new(root.join("rows.csv")).unwrap();
    writeln!(
        log,
        "order,row,width,height,fit_us,actual_us,fit_live,actual_live,fit_calls,actual_calls"
    )
    .unwrap();
    for (order, index) in (0..20).chain(std::iter::once(0)).enumerate() {
        let doc = rows[index].doc();
        let (w, h) = doc.dimensions().unwrap();
        let crop = Crop::fit(doc, 256).unwrap();
        let (preview, fit_us, fit_live) = observe(&review, &job, index, crop, 1);
        assert_eq!(preview.pixels.len(), crop.length(doc).unwrap());
        drop(preview);
        let center = at((w - 256) / 2, (h - 256) / 2, 256);
        let (zoomed, actual_us, actual_live) = observe(&review, &job, index, center, 0);
        assert_eq!(zoomed.pixels.len(), 256 * 256 * 8);
        writeln!(
            log,
            "{order},{index},{w},{h},{fit_us},{actual_us},{fit_live},{actual_live},1,0"
        )
        .unwrap();
    }
    let mut trial = fs::File::create_new(root.join("pans.csv")).unwrap();
    writeln!(
        trial,
        "round,x,y,relative_x,jump_us,pan_us,return_us,peak_live,jump_calls,pan_calls,return_calls"
    )
    .unwrap();
    // Buffer these counters separately. Counter reads, file I/O and
    // comparison of the overlapping pixels are outside the preview timer.
    let mut counters = Vec::new();
    writeln!(
        counters,
        "round,x,y,step,elapsed_us,parent_cpu_100ns,worker_cpu_100ns,jobs,processes,peak_commit,read_bytes,written_bytes"
    )
    .unwrap();
    // The two central positions are never consecutive. Every jump must
    // require a new worker. Each pan and the return must reuse its area.
    for turn in 0..=30 {
        for (x, y) in [
            (0u32, 0),
            (1372, 1872),
            (2744, 3744),
            (1301, 1999),
            (5, 3721),
            (2719, 19),
        ] {
            let dx = if x < 1372 { 64i32 } else { -64 };
            let first = at(x, y, 256);
            let next = at(x.saturating_add_signed(dx), y, 256);
            let mut measured = |step: u32, view| {
                let calls = u32::from(step == 0);
                let meter = mirelle_broker::lab::Meter::start().unwrap();
                let observation = observe(&review, &job, 0, view, calls);
                let usage = meter.stop().unwrap();
                let parent = usage.parent_cpu_100ns;
                let worker = usage.worker_cpu_100ns;
                let elapsed = observation.1;
                assert_eq!(usage.on_windows.is_some(), cfg!(windows) && calls != 0);
                if calls == 0 {
                    assert_eq!(worker, 0);
                }
                write!(
                    counters,
                    "{turn},{x},{y},{step},{elapsed},{parent},{worker},"
                )
                .unwrap();
                if let Some(data) = usage.on_windows {
                    assert_eq!(data.jobs, calls);
                    writeln!(
                        counters,
                        "{},{},{},{},{}",
                        data.jobs,
                        data.processes,
                        data.peak_commit,
                        data.read_bytes,
                        data.written_bytes,
                    )
                    .unwrap();
                } else {
                    // No Job Object for a hit or on the Linux adapter.
                    writeln!(counters, "-1,-1,-1,-1,-1").unwrap();
                }
                observation
            };
            let (a, miss, max1) = measured(0, first);
            let (b, hit, max2) = measured(1, next);
            overlap(&a, &b);
            drop(b);
            let (again, back, max3) = measured(2, first);
            assert!(a.pixels == again.pixels, "Different pixels on return");
            let peak = max1.max(max2).max(max3);
            writeln!(
                trial,
                "{turn},{x},{y},{dx},{miss},{hit},{back},{peak},1,0,0"
            )
            .unwrap();
        }
    }
    fs::File::create_new(root.join("counters.csv"))
        .unwrap()
        .write_all(&counters)
        .unwrap();
    // The worker never receives this destination. Check all outputs against
    // the approved candidates in the same review after the final pan.
    assert!(!destination.exists());
    let private = staged(&lab.path("cache")).unwrap();
    let expected = review
        .comparisons()
        .iter()
        .map(|c| {
            assert!(!c.skipped && c.after < c.before);
            (c.name.clone(), fs::read(private.join(&c.name)).unwrap())
        })
        .collect::<Vec<_>>();
    review.approve(&destination).unwrap();
    assert_eq!(review.detail_bytes(), 0);
    let dir = review.publish().unwrap();
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 20);
    for (name, bytes) in expected {
        assert!(
            bytes == fs::read(dir.join(name)).unwrap(),
            "Different saved JPEG"
        );
    }
    let mut done = fs::File::create_new(root.join("complete.csv")).unwrap();
    writeln!(
        done,
        "quality,prepare_us,verified,overlap_checks,return_checks"
    )
    .unwrap();
    writeln!(done, "{quality},{prepare},20,186,186").unwrap();
}
