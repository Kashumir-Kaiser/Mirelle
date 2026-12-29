//! Slower end-to-end checks for the file engine. Run with --ignored.
mod common;
use common::*;
use mirelle_core::{Action, Approval, Code};
use std::process::Command;

#[test]
#[ignore = "I04. Requires qpdf, Python 3 and PyMuPDF. Produces 1,279 disposable parts."]
fn i04_all_nine_page_splits() {
    let lab = Lab::new();
    let original = lab.pdf("nine.pdf", &(1..=9).collect::<Vec<_>>());
    let rows = lab.inspect(std::slice::from_ref(&original));
    let mut parts = 0;
    for mask in 0..256 {
        let cuts: Vec<_> = (1..9)
            .rev()
            .filter(|n| mask & (1 << (n - 1)) != 0)
            .collect();
        let output = lab.path(&format!("split-{mask}"));
        let review = lab.broker.prepare(
            &lab.broker.job(mask, false),
            &rows,
            &Action::Split(cuts.clone()),
            Approval::default(),
            &output,
            |_| {},
        );
        if mask == 0 {
            assert!(matches!(review, Err(Code::Cut)));
            assert!(!output.exists());
            continue;
        }
        let mut review = review.unwrap();
        assert_eq!(review.count(), cuts.len() + 1);
        assert!(!output.exists());
        assert_eq!(review.publish().unwrap(), output);
        parts += review.count();
    }
    assert_eq!(parts, 1279);
    for (index, pages) in ["08 - 9, 1,8", "4-4", "1-3,3-5"].iter().enumerate() {
        let output = lab.path(&format!("extract-{index}.pdf"));
        let mut review = lab
            .broker
            .prepare(
                &lab.broker.job(257 + index as u64, false),
                &rows,
                &Action::Extract((*pages).into()),
                Approval {
                    repeats: index != 1,
                    lossy: false,
                },
                &output,
                |_| {},
            )
            .unwrap();
        assert_eq!(review.publish().unwrap(), output);
    }
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/splits.py");
    let python = std::env::var_os("MIRELLE_PYTHON").unwrap_or_else(|| "python3".into());
    assert!(
        Command::new(python)
            .arg(script)
            .arg(original)
            .status()
            .unwrap()
            .success()
    );
}
