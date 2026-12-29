//! A continuous pass through the same Draft, Submission and Review types
//! used by the Win32 controller. The native picker and OLE have separate tests.
mod common;
use common::Lab;
use mirelle_broker::Review;
use mirelle_core::{Code, diagnostics::Stage, plan::Group, state::Phase};
use mirelle_desktop::{
    draft::{Draft, Item, Mode},
    panel::Id,
    viewport::{Change, Viewport},
};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn load(lab: &Lab, draft: &mut Draft, inputs: &[PathBuf], add: bool) -> Vec<(PathBuf, Code)> {
    let kept = if add {
        draft.snapshots().unwrap()
    } else {
        vec![]
    };
    let seen = lab
        .broker
        .inspect(
            &lab.broker.job(draft.revision, false),
            &kept,
            inputs,
            |_| {},
        )
        .unwrap();
    draft.accept(seen.accepted.into_iter().map(Item::from).collect(), add);
    seen.skipped
}

fn submit(lab: &Lab, draft: &Draft, output: &Path) -> Review {
    let sheet = draft.active();
    let (expected, action) = sheet.ready().unwrap();
    let choice = draft.confirm(&lab.broker, output.to_owned()).unwrap();
    assert_eq!(choice.job().ticket().revision, draft.revision);
    assert_eq!(choice.job().compare(), action.compares());
    let progress = match action {
        mirelle_core::Action::Merge => "Merging 3 files…",
        mirelle_core::Action::Split(_) => "Creating 3 PDFs…",
        mirelle_core::Action::Extract(_) => "Extracting pages…",
        _ => "Comparing sizes…",
    };
    assert_eq!(choice.title(), progress);
    let review = choice.prepare(|_| {}).unwrap();
    assert_eq!(review.plan(), &expected);
    assert_eq!(review.destination(), output);
    assert!(!output.exists());
    review
}

fn save(review: &mut Review, approved: &Path) {
    if review.job().compare() {
        assert_eq!(review.publish(), Err(Code::Choice));
        assert!(!approved.exists());
        review.approve(approved).unwrap();
    }
    let (published, location) = review.publish_receipt(|| {}).unwrap();
    assert_eq!(review.job().phase(), Phase::Complete);
    assert_eq!(published, approved);
    let directory = if review.is_directory() {
        approved
    } else {
        approved.parent().unwrap()
    };
    assert_eq!(location.visit(Path::to_owned).unwrap(), directory);
    assert!(review.publish().is_err());
}

fn suggestion(draft: &Draft) -> String {
    let sheet = draft.active();
    let (plan, action) = sheet.ready().unwrap();
    sheet.suggestion(&action, &plan)
}

#[test]
fn e01_through_e07_one_packet_both_groups_and_nine_verified_results() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let fixtures = repo.join("tests/fixtures/reference");
    let lab = Lab::new();
    let mut draft = Draft::default();
    let results = lab.path("results");
    fs::create_dir(&results).unwrap();
    let inputs = [
        "appendix.pdf",
        "report.pdf",
        "cover.pdf",
        "arrow.jpg",
        "ramp.png",
        "tiny.jpg",
        "packet.pdf",
        "progressive.jpg",
        "rgb.png",
    ];
    for name in inputs {
        fs::copy(fixtures.join(name), lab.path(name)).unwrap();
    }
    let skipped = lab.path("unsupported.txt");
    fs::write(&skipped, "not selected").unwrap();
    let mut mixed = inputs[..6]
        .iter()
        .map(|name| lab.path(name))
        .collect::<Vec<_>>();
    mixed.insert(1, skipped.clone());
    let errors = load(&lab, &mut draft, &mixed, false);
    assert_eq!(errors, [(skipped, Code::Unsupported)]);
    assert_eq!(draft.group, Group::Pdf);
    assert_eq!(draft.count(), 6);
    draft.edit().set_mode(Mode::Merge);
    for (from, to) in [(2, 1), (1, 0), (1, 2)] {
        assert!(draft.edit().move_to(from, to));
        draft.changed();
    }
    let intervals: Vec<_> = (0..3)
        .map(|i| draft.active().interval(i).unwrap())
        .collect();
    assert_eq!(intervals, [(1, 1), (2, 7), (8, 9)]);
    assert!(
        draft
            .panel()
            .footer
            .iter()
            .any(|b| b.id == Id::Main && b.text == "Merge 9 pages" && b.enabled)
    );
    // An append can introduce a repeated source. It cannot silently use an old approval.
    let cover = lab.path("cover.pdf");
    assert!(load(&lab, &mut draft, &[cover], true).is_empty());
    let packet = results.join("packet.pdf");
    assert!(matches!(
        draft.confirm(&lab.broker, packet.clone()),
        Err(Code::Repeat)
    ));
    assert_eq!(draft.active().first_repeat(), Some((3, 2)));
    draft.edit().remove(3);
    draft.changed();
    assert_eq!(suggestion(&draft), "packet.pdf");
    save(&mut submit(&lab, &draft, &packet), &packet);
    draft.retire();
    assert_eq!(draft.group, Group::Images);
    assert_eq!(draft.count(), 3);

    draft.edit().set_mode(Mode::Images);
    let images = results.join("Mirelle copies");
    assert!(matches!(
        draft.confirm(&lab.broker, images.clone()),
        Err(Code::Lossy)
    ));
    draft.edit().approval.lossy = true;
    draft.changed();
    assert_eq!(suggestion(&draft), "Mirelle copies");
    {
        let mut review = submit(&lab, &draft, &images);
        assert_eq!(review.count(), 2);
        assert!(review.comparisons()[2].skipped);
        for index in [0, 1, 0] {
            let doc = draft.active().items[index].doc();
            let fit = Viewport::new(doc, 90, 85).unwrap();
            let actual = fit.change(doc, Change::Actual).unwrap();
            for view in [fit, actual, actual.change(doc, Change::Pan(1, 1)).unwrap()] {
                let pair = review.preview(index, view.crop).unwrap();
                assert_eq!(pair.crop, view.crop);
                assert_eq!(pair.pixels.len(), view.crop.length(doc).unwrap());
                let (before, after) = pair.pixels.split_at(pair.pixels.len() / 2);
                assert_eq!(before == after, index == 1);
            }
        }
        save(&mut review, &images);
    }
    draft.retire();
    assert_eq!(draft.count(), 0);

    // All remaining commands use the freshly merged packet as a new input.
    assert!(load(&lab, &mut draft, std::slice::from_ref(&packet), false).is_empty());
    let packet_bytes = fs::read(&packet).unwrap();
    draft.edit().set_mode(Mode::Split);
    for value in ["7", "1"] {
        draft.edit().cut = value.into();
        draft.edit().add_cut().unwrap();
        draft.changed();
    }
    assert_eq!(suggestion(&draft), "packet-parts");
    let parts = results.join("packet-parts");
    let request = draft.confirm(&lab.broker, parts.clone()).unwrap();
    let job = request.job();
    let cancelled = request.prepare(|progress| {
        if progress.stage == Stage::Worker && progress.index == 1 {
            assert!(job.cancel());
        }
    });
    assert!(matches!(cancelled, Err(Code::Cancelled)));
    assert!(!parts.exists());
    assert_eq!(draft.active().cuts, [1, 7]);
    save(&mut submit(&lab, &draft, &parts), &parts);

    draft.edit().set_mode(Mode::Extract);
    let selection = results.join("packet-extract.pdf");
    draft.edit().extract = "8-1".into();
    assert!(draft.confirm(&lab.broker, selection.clone()).is_err());
    draft.edit().extract = "1,8-9".into();
    draft.changed();
    assert_eq!(suggestion(&draft), "packet-extract.pdf");
    save(&mut submit(&lab, &draft, &selection), &selection);
    let repeat = results.join("repeat.pdf");
    draft.edit().extract = "8-9,1,8".into();
    draft.changed();
    assert!(matches!(
        draft.confirm(&lab.broker, repeat.clone()),
        Err(Code::Repeat)
    ));
    draft.edit().approval.repeats = true;
    save(&mut submit(&lab, &draft, &repeat), &repeat);

    draft.edit().set_mode(Mode::Compress);
    draft.changed();
    assert!(!draft.active().pdf_lossy && !draft.active().approval.repeats);
    let compressed = results.join("packet-compressed.pdf");
    assert_eq!(suggestion(&draft), "packet-compressed.pdf");
    let mut review = submit(&lab, &draft, &compressed);
    assert_eq!(review.count(), 1);
    save(&mut review, &compressed);
    drop(review);
    draft.retire();
    assert_eq!(draft.count(), 0);
    assert_eq!(fs::read(&packet).unwrap(), packet_bytes);
    for name in inputs {
        assert_eq!(
            fs::read(fixtures.join(name)).unwrap(),
            fs::read(lab.path(name)).unwrap()
        );
    }
    assert!(!lab.broker.cleanup_pending());
    if std::env::var_os("MIRELLE_RENDER").is_some() {
        let oracle = std::process::Command::new(
            std::env::var_os("MIRELLE_PYTHON").unwrap_or_else(|| "python3".into()),
        )
        .arg(repo.join("scripts/qa/verify_install.py"))
        .arg(&results)
        .output()
        .unwrap();
        assert!(
            oracle.status.success(),
            "{}",
            String::from_utf8_lossy(&oracle.stderr)
        );
        let report: serde_json::Value = serde_json::from_slice(&oracle.stdout).unwrap();
        assert_eq!(report.as_object().unwrap().len(), 9);
        println!("Nine saved results independently decoded, including every PDF page.");
    }
}

#[test]
fn f07_changed_display_cannot_confirm_an_unrelated_snapshot() {
    let lab = Lab::new();
    let mut draft = Draft::default();
    let files = [lab.pdf("one.pdf", &[1]), lab.pdf("two.pdf", &[2])];
    assert!(load(&lab, &mut draft, &files, false).is_empty());
    draft.edit().set_mode(Mode::Merge);
    let output = lab.path("result.pdf");
    let ready = draft.confirm(&lab.broker, output.clone()).unwrap();
    let a = &mut draft.edit().items[0];
    a.path = files[1].clone();
    assert!(matches!(
        draft.confirm(&lab.broker, output.clone()),
        Err(Code::Changed)
    ));
    draft.edit().items[0].path = files[0].clone();
    draft.edit().items[0].bytes += 1;
    assert!(matches!(
        draft.confirm(&lab.broker, output.clone()),
        Err(Code::Changed)
    ));
    draft.edit().items[0].bytes -= 1;
    draft.edit().items[0].entry.row += 100;
    assert!(matches!(
        draft.confirm(&lab.broker, output.clone()),
        Err(Code::Changed)
    ));
    assert!(!output.exists());
    assert!(ready.job().cancel());
    assert!(matches!(ready.prepare(|_| {}), Err(Code::Cancelled)));
    assert!(!output.exists());
}
