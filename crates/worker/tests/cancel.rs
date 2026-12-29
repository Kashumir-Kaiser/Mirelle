//! Cancellation acknowledgements measured in the broker, separate from the
//! Windows screen-present and physical-input runs. Synthetic inputs only.
mod common;
use common::*;
use mirelle_core::{Action, Approval, Code, diagnostics::Stage, state::Phase};
use std::{
    fs,
    time::{Duration, Instant},
};

#[test]
#[ignore = "B14 real worker cancellation schedule, 10 offsets per stage"]
fn b14_cancel_at_40_boundaries_then_merge() {
    let lab = Lab::new();
    let b = &lab.broker;
    let inputs = (1..=10)
        .map(|i| lab.pdf(&format!("item {i}.pdf"), &[i]))
        .collect::<Vec<_>>();
    let originals = inputs
        .iter()
        .map(fs::read)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let packet = lab.pdf("packet.pdf", &(1..=11).collect::<Vec<_>>());
    let rows = lab.inspect(&[packet]);
    let target = lab.path("cancelled");
    let split = Action::Split((1..=10).collect());
    let retry = lab.inspect(&inputs[..2]);
    let mut samples = vec![];
    for stage in [
        Stage::Inspect,
        Stage::Worker,
        Stage::Validate,
        Stage::Publish,
    ] {
        for offset in 0..10 {
            let job = b.job(1, false);
            let mut at = None;
            let mut stop = || {
                let start = Instant::now();
                assert!(job.cancel());
                at = Some((start, start.elapsed()));
            };
            if stage == Stage::Inspect {
                let result = b.inspect(&job, &[], &inputs, |p| {
                    if p.index == offset {
                        stop();
                    }
                });
                assert_eq!(result.err(), Some(Code::Cancelled));
            } else if stage == Stage::Publish {
                // Vary the number of completely staged files at the final boundary.
                let n = offset as u32 + 1;
                let config = Action::Split((1..=n).collect());
                let mut review = b
                    .prepare(&job, &rows, &config, Approval::default(), &target, |_| {})
                    .unwrap();
                stop();
                assert_eq!(review.publish(), Err(Code::Cancelled));
            } else {
                let result = b.prepare(&job, &rows, &split, Approval::default(), &target, |p| {
                    if p.stage == stage && p.index == offset {
                        stop();
                    }
                });
                assert_eq!(result.err(), Some(Code::Cancelled));
            }
            let (start, ack) = at.unwrap();
            let elapsed = start.elapsed();
            assert!(elapsed < Duration::from_secs(2));
            assert_eq!(job.phase(), Phase::Cancelled);
            assert!(!target.exists());
            assert!(!b.cleanup_pending());
            let good = lab.path("again.pdf");
            let mut review = b
                .prepare(
                    &b.job(2, false),
                    &retry,
                    &Action::Merge,
                    Approval::default(),
                    &good,
                    |_| {},
                )
                .unwrap();
            order(&review.publish().unwrap(), &[1, 2]);
            drop(review);
            fs::remove_file(&good).unwrap();
            for (p, data) in inputs.iter().zip(&originals) {
                assert_eq!(&fs::read(p).unwrap(), data);
            }
            samples.push((stage, offset, ack, elapsed));
        }
    }
    println!("stage,offset,ack_us,complete_us");
    for (stage, index, ack, t) in samples {
        println!("{stage:?},{index},{},{}", ack.as_micros(), t.as_micros());
    }
}
