mod common;
use common::*;
use mirelle_core::{Action, Approval, Code, diagnostics::Stage, state::Phase};
use std::fs;

#[test]
fn e01_nine_page_merge_and_e02_no_replacement() {
    let lab = Lab::new();
    let paths = [
        lab.pdf("@appendix.pdf", &[8, 9]),
        lab.pdf("-report – 海.pdf", &[2, 3, 4, 5, 6, 7]),
        lab.pdf("cover.pdf", &[1]),
    ];
    let originals = paths
        .iter()
        .map(fs::read)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let mut rows = lab.inspect(&paths);
    mirelle_core::plan::move_row(&mut rows, 2, 0);
    mirelle_core::plan::move_row(&mut rows, 1, 2);
    let broker = &lab.broker;
    let job = broker.job(2, false);
    let name = lab.path("packet.pdf");
    let mut review = broker
        .prepare(
            &job,
            &rows,
            &Action::Merge,
            Approval::default(),
            &name,
            |_| {},
        )
        .unwrap();
    assert_eq!(review.plan().total_pages, 9);
    assert!(!name.exists());
    fs::write(&name, "existing").unwrap();
    assert_eq!(review.publish(), Err(Code::NameTaken));
    assert_eq!(fs::read(&name).unwrap(), b"existing");
    let next = review.next_available().unwrap();
    assert_eq!(next, lab.path("packet (2).pdf"));
    assert_eq!(review.publish(), Err(Code::Choice));
    review.approve(&next).unwrap();
    fs::write(&next, "second sentinel").unwrap();
    assert_eq!(review.publish(), Err(Code::NameTaken));
    assert_eq!(fs::read(&next).unwrap(), b"second sentinel");
    let next = review.next_available().unwrap();
    assert_eq!(next, lab.path("packet (3).pdf"));
    review.approve(&next).unwrap();
    assert_eq!(review.publish().unwrap(), next);
    assert_eq!(job.phase(), Phase::Complete);
    assert!(!job.cancel());
    assert!(review.publish().is_err());
    order(&next, &[1, 2, 3, 4, 5, 6, 7, 8, 9]);
    for (p, data) in paths.iter().zip(originals) {
        assert_eq!(fs::read(p).unwrap(), data);
    }
}

#[test]
fn i03_permutations_repeats_and_aliases() {
    let lab = Lab::new();
    let docs = [
        lab.pdf("a/same.pdf", &[1]),
        lab.pdf("b/same.pdf", &[2, 3]),
        lab.pdf("c.pdf", &[4]),
    ];
    let src = lab.inspect(&[
        docs[0].clone(),
        docs[1].clone(),
        docs[2].clone(),
        docs[1].clone(),
    ]);
    assert_eq!(src[1].entry().source, src[3].entry().source);
    assert_ne!(src[1].entry().row, src[3].entry().row);
    let broker = &lab.broker;
    for (i, indices) in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ]
    .iter()
    .enumerate()
    {
        let rows = indices.map(|j| src[j].clone());
        let mut review = broker
            .prepare(
                &broker.job(1, false),
                &rows,
                &Action::Merge,
                Approval::default(),
                &lab.path(&format!("m{i}.pdf")),
                |_| {},
            )
            .unwrap();
        let path = review.publish().unwrap();
        let expected = indices
            .iter()
            .flat_map(|&j| [&[1][..], &[2, 3], &[4]][j].iter().copied())
            .collect::<Vec<_>>();
        order(&path, &expected);
    }
    let rows = [1, 0, 3, 2].map(|j| src[j].clone());
    let out = lab.path("approved.pdf");
    assert!(matches!(
        broker.prepare(
            &broker.job(1, false),
            &rows,
            &Action::Merge,
            Approval::default(),
            &out,
            |_| {}
        ),
        Err(Code::Repeat)
    ));
    let mut review = broker
        .prepare(
            &broker.job(2, false),
            &rows,
            &Action::Merge,
            Approval {
                repeats: true,
                lossy: false,
            },
            &out,
            |_| {},
        )
        .unwrap();
    order(&review.publish().unwrap(), &[2, 3, 1, 2, 3, 4]);
}

#[test]
fn e03_split_and_e04_ordered_extract() {
    let lab = Lab::new();
    let input = lab.pdf("nine.pdf", &[1, 2, 3, 4, 5, 6, 7, 8, 9]);
    let rows = lab.inspect(&[input]);
    let broker = &lab.broker;
    let output = lab.path("parts");
    let mut review = broker
        .prepare(
            &broker.job(1, false),
            &rows,
            &Action::Split(vec![7, 1]),
            Approval::default(),
            &output,
            |_| {},
        )
        .unwrap();
    assert!(!output.exists());
    review.publish().unwrap();
    assert_eq!(fs::read_dir(&output).unwrap().count(), 3);
    for (i, pages) in [&[1][..], &[2, 3, 4, 5, 6, 7], &[8, 9]]
        .into_iter()
        .enumerate()
    {
        order(&output.join(format!("part-{:03}.pdf", i + 1)), pages);
    }
    drop(review);
    let mut extract = broker
        .prepare(
            &broker.job(2, false),
            &rows,
            &Action::Extract("8-9, 1, 8".into()),
            Approval {
                repeats: true,
                lossy: false,
            },
            &lab.path("extract.pdf"),
            |_| {},
        )
        .unwrap();
    order(&extract.publish().unwrap(), &[8, 9, 1, 8]);
}

#[test]
fn e05_smaller_copy_only_after_review() {
    let lab = Lab::new();
    let input = lab.pdf("packet.pdf", &(1..=30).collect::<Vec<_>>());
    let rows = lab.inspect(std::slice::from_ref(&input));
    let output = lab.path("small.pdf");
    let mut review = lab
        .broker
        .prepare(
            &lab.broker.job(1, true),
            &rows,
            &Action::Compress { lossy: false },
            Approval::default(),
            &output,
            |_| {},
        )
        .unwrap();
    assert_eq!(review.count(), 1);
    assert_eq!(review.publish(), Err(Code::Choice));
    assert!(!output.exists());
    review.approve(&output).unwrap();
    review.publish().unwrap();
    assert!(fs::metadata(&output).unwrap().len() < fs::metadata(input).unwrap().len());
    order(&output, &(1..=30).collect::<Vec<_>>());
}

#[test]
fn f04_f06_cancel_between_parts_and_changed_source() {
    let lab = Lab::new();
    let input = lab.pdf("sample.pdf", &[1, 2, 3]);
    let rows = lab.inspect(std::slice::from_ref(&input));
    let out = lab.path("parts");
    let job = lab.broker.job(1, false);
    let split = Action::Split(vec![1, 2]);
    let result = lab
        .broker
        .prepare(&job, &rows, &split, Approval::default(), &out, |p| {
            if p.stage == Stage::Worker && p.index == 1 {
                assert!(job.cancel());
            }
        });
    assert!(matches!(result, Err(Code::Cancelled)));
    assert!(!out.exists());
    let mut review = lab
        .broker
        .prepare(
            &lab.broker.job(2, false),
            &rows,
            &split,
            Approval::default(),
            &out,
            |_| {},
        )
        .unwrap();
    write_pdf(&input, &[3, 2, 1], "");
    assert_eq!(review.publish(), Err(Code::Changed));
    assert!(!out.exists());
}

#[test]
fn i08_refusals_and_unsupported_items() {
    let lab = Lab::new();
    let signed = lab.path("signed.pdf");
    write_pdf(
        &signed,
        &[1],
        "/Perms << /DocMDP << /Type /Sig /ByteRange [0 10 15 10] >> >>",
    );
    let action = lab.path("action.pdf");
    write_pdf(
        &action,
        &[1],
        "/OpenAction << /S /JavaScript /JS (synthetic) >>",
    );
    let bad = lab.path("bad.pdf");
    fs::write(&bad, b"not a PDF").unwrap();
    let other = lab.pdf("ok.pdf", &[1]);
    let results = lab
        .broker
        .inspect(
            &lab.broker.job(1, false),
            &[],
            &[signed, action, bad, other],
            |_| {},
        )
        .unwrap();
    assert_eq!(results.accepted.len(), 1);
    assert_eq!(
        results.skipped.iter().map(|i| i.1).collect::<Vec<_>>(),
        [Code::Protected, Code::Complex, Code::Unsupported]
    );
}

#[test]
fn i08_encrypted_incremental_tagged_warning_and_malformed_pdfs() {
    use std::fmt::Write;
    let lab = Lab::new();
    let original = lab.pdf("plain.pdf", &[1, 2]);
    let encrypted = lab.path("protected.pdf");
    let encrypted_empty = lab.path("empty-password.pdf");
    for (destination, password) in [(&encrypted, "fixture"), (&encrypted_empty, "")] {
        let result = std::process::Command::new("qpdf")
            .args(["--encrypt", password, "owner-for-testing", "256", "--"])
            .arg(&original)
            .arg(destination)
            .output()
            .unwrap();
        assert!(result.status.success());
    }
    let plain = fs::read_to_string(&original).unwrap();
    let prev = plain
        .split("startxref\n")
        .nth(1)
        .unwrap()
        .lines()
        .next()
        .unwrap();
    let extra = lab.path("revision.pdf");
    let mut incremental = plain.clone();
    let index = incremental.len();
    incremental.push_str("8 0 obj\n<< /Producer (Synthetic test) >>\nendobj\n");
    let start = incremental.len();
    write!(incremental,"xref\n8 1\n{index:010} 00000 n \ntrailer\n<< /Size 9 /Root 1 0 R /Info 8 0 R /Prev {prev} >>\nstartxref\n{start}\n%%EOF\n").unwrap();
    fs::write(&extra, incremental).unwrap();
    let warning = lab.path("warning.pdf");
    fs::write(
        &warning,
        plain.replace(&format!("startxref\n{prev}"), "startxref\n15"),
    )
    .unwrap();
    let malformed = lab.path("short.pdf");
    fs::write(&malformed, b"%PDF-1.4\nmissing document\n").unwrap();
    let tagged = lab.path("reading-order.pdf");
    write_pdf(&tagged, &[3, 4], "/MarkInfo << /Marked true >>");
    let tagged_rows = lab.inspect(std::slice::from_ref(&tagged));
    let target = lab.path("no.pdf");
    assert!(matches!(
        lab.broker.prepare(
            &lab.broker.job(1, false),
            &tagged_rows,
            &Action::Extract("2".into()),
            Approval::default(),
            &target,
            |_| {}
        ),
        Err(Code::Tagged)
    ));
    assert!(!target.exists());
    let form = lab.path("fields.pdf");
    write_pdf(&form, &[1], "/AcroForm << /Fields [] >>");
    let paths = [
        encrypted,
        encrypted_empty,
        extra,
        warning,
        malformed,
        form,
        tagged,
        original,
    ];
    let before = paths.each_ref().map(|p| fs::read(p).unwrap());
    let result = lab
        .broker
        .inspect(&lab.broker.job(1, false), &[], &paths, |_| {})
        .unwrap();
    assert_eq!(result.accepted.len(), 2);
    assert_eq!(
        result.skipped.iter().map(|v| v.1).collect::<Vec<_>>(),
        [
            Code::Protected,
            Code::Protected,
            Code::Complex,
            Code::PdfWarning,
            Code::Codec,
            Code::Complex
        ]
    );
    assert_eq!(before, paths.each_ref().map(|p| fs::read(p).unwrap()));
    assert!(!lab.broker.cleanup_pending());
}

#[test]
fn i02_missing_empty_directory_wrong_extension_and_byte_limit() {
    let lab = Lab::new();
    let valid = lab.pdf("plain.pdf", &[3]);
    let empty = lab.path("empty.pdf");
    fs::File::create_new(&empty).unwrap();
    let folder = lab.path("documents.pdf");
    fs::create_dir(&folder).unwrap();
    let large = lab.path("above limit.pdf");
    fs::File::create_new(&large)
        .unwrap()
        .set_len(mirelle_core::FILE_BYTES + 1)
        .unwrap();
    let disguised = lab.path("image.png");
    fs::copy(&valid, &disguised).unwrap();
    let choices = [
        lab.path("missing.pdf"),
        empty,
        folder,
        large,
        disguised,
        valid,
    ];
    let inspected = lab
        .broker
        .inspect(&lab.broker.job(1, false), &[], &choices, |_| {})
        .unwrap();
    assert_eq!(inspected.accepted.len(), 1);
    assert_eq!(
        inspected.skipped.iter().map(|v| v.1).collect::<Vec<_>>(),
        [
            Code::Access,
            Code::Unsupported,
            Code::NotLocal,
            Code::FileSize,
            Code::Unsupported
        ]
    );
}

#[cfg(windows)]
#[test]
fn i02_windows_file_open_for_writing_is_busy_then_recovers() {
    use std::{io::Write, os::windows::fs::OpenOptionsExt};
    let lab = Lab::new();
    let path = lab.pdf("locked.pdf", &[1]);
    let mut guard = fs::OpenOptions::new()
        .write(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    guard.flush().unwrap();
    let r = lab
        .broker
        .inspect(
            &lab.broker.job(1, false),
            &[],
            std::slice::from_ref(&path),
            |_| {},
        )
        .unwrap();
    assert_eq!(r.skipped, [(path.clone(), Code::Busy)]);
    drop(guard);
    assert_eq!(lab.inspect(&[path]).len(), 1);
}
