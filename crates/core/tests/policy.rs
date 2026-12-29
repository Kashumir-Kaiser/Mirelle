use mirelle_core::{
    motion::{Bounds, Player, Pose, dip},
    pages::{Span, cut, extract, split},
    plan::{Group, Groups},
    state::{Event, Gate, Phase, Ticket},
    *,
};
use std::path::Path;

fn pdf(pages: u32) -> Document {
    Document::Pdf {
        pages,
        tagged: false,
    }
}
fn entry(row: u64, doc: Document) -> Entry {
    Entry {
        row,
        source: row,
        document: doc,
    }
}
const PNG: Document = Document::Png {
    width: 400,
    height: 100,
};
const JPG: Document = Document::Jpeg {
    width: 101,
    height: 44,
    orientation: 6,
};

#[test]
fn u01_type_count_and_action_routing() {
    for (extension, fmt) in [
        ("JPEG", Format::Jpeg),
        ("jPe", Format::Jpeg),
        ("PnG", Format::Png),
        ("Pdf", Format::Pdf),
    ] {
        assert_eq!(Format::from_extension(extension), Ok(fmt));
        assert_eq!(Format::from_extension(fmt.extension()), Ok(fmt));
    }
    assert_eq!(Format::from_extension("apng"), Err(Code::Unsupported));
    let g = Groups::count([pdf(2), JPG, PNG]);
    assert!(g.mixed() && g.pdf == 1 && g.images() == 2);
    assert_eq!(
        g.choices(Group::Pdf),
        [
            Action::Compress { lossy: false },
            Action::Split(vec![]),
            Action::Extract(String::new())
        ]
    );
    assert_eq!(g.choices(Group::Images), [Action::Images { quality: 85 }]);
    assert_eq!(
        Groups::count([pdf(1), pdf(2)]).choices(Group::Pdf),
        [Action::Merge, Action::Compress { lossy: false }]
    );
    assert!(Groups::default().choices(Group::Pdf).is_empty());
    assert_eq!(JPG.dimensions(), Some((44, 101)));
    assert_eq!(PNG.dimensions(), Some((400, 100)));
    assert_eq!(pdf(3).dimensions(), None);
    assert_eq!(Action::Images { quality: 80 }.group(), Group::Images);
    assert!(Action::Compress { lossy: false }.compares());
    assert!(!Action::Merge.compares());
    assert_eq!(
        Plan::build(&[entry(1, pdf(1)), entry(2, PNG)], &Action::Merge),
        Err(Code::Choice)
    );
    assert_eq!(
        Plan::build(&[entry(1, pdf(1))], &Action::Merge),
        Err(Code::Choice)
    );
    assert_eq!(Plan::build(&[], &Action::Merge), Err(Code::Choice));
}

#[test]
fn u03_u04_occurrences_moves_and_repetition() {
    let mut rows = [entry(1, pdf(2)), entry(2, pdf(6)), entry(3, pdf(1))];
    for (from, to) in [(2, 1), (1, 0), (1, 2)] {
        assert!(plan::move_row(&mut rows, from, to));
    }
    let saved = rows;
    for (from, to) in [(2, 2), (0, usize::MAX), (3, 0)] {
        assert!(!plan::move_row(&mut rows, from, to));
        assert_eq!(rows, saved);
    }
    assert_eq!(rows.map(|r| r.row), [3, 2, 1]);
    let plan = Plan::build(&rows, &Action::Merge).unwrap();
    assert_eq!(plan.total_pages, 9);
    assert!(!plan.requires_repeat());
    assert_eq!(plan.outputs[0].recipe.slots(), [0, 1, 2]);
    let copy = Entry { row: 4, ..rows[0] };
    let repeated = Plan::build(&[rows[0], rows[1], copy], &Action::Merge).unwrap();
    assert_eq!(repeated.outputs[0].recipe.slots(), [0, 1]);
    assert_eq!(repeated.total_pages, 8);
    assert_eq!(repeated.check(Approval::default()), Err(Code::Repeat));
    assert!(
        repeated
            .check(Approval {
                repeats: true,
                lossy: false
            })
            .is_ok()
    );
    assert_eq!(
        Plan::build(&[rows[0], rows[0]], &Action::Merge),
        Err(Code::Choice)
    );
    assert_eq!(
        Plan::build(
            &[
                rows[0],
                Entry {
                    document: pdf(7),
                    ..copy
                }
            ],
            &Action::Merge
        ),
        Err(Code::Changed)
    );
}

#[test]
fn u05_u06_normalization_error_locations_and_no_implicit_duplicates() {
    for (text, expected, repeat) in [
        ("08 - 9, 1,8", vec![8, 9, 1, 8], Some(8)),
        ("4-4", vec![4], None),
        ("1-3,3-5", vec![1, 2, 3, 3, 4, 5], Some(3)),
    ] {
        let s = extract(text, 9).unwrap();
        assert_eq!(s.total, expected.len() as u32);
        assert_eq!(
            s.spans
                .iter()
                .flat_map(|s| s.first..=s.last)
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(s.repeated_page, repeat);
        let plan = Plan::build(&[entry(1, pdf(9))], &Action::Extract(text.into())).unwrap();
        assert_eq!(plan.requires_repeat(), repeat.is_some());
        assert_eq!(plan.outputs[0].expected, pdf(s.total));
    }
    for (text, index) in [
        ("", 1),
        ("0", 1),
        ("3-1", 1),
        ("10", 1),
        ("1,,2", 2),
        ("1,", 2),
        ("-1", 1),
        ("+2", 1),
        ("1 2", 1),
        ("z", 1),
        ("1, ４", 2),
        ("1,2,4294967296", 3),
        ("1--2", 1),
        ("3-4-5", 1),
        ("1–9", 1),
        ("1,\t2", 2),
        ("  ", 1),
        ("++2", 1),
    ] {
        let e = extract(text, 9).unwrap_err();
        assert_eq!(e.token, index);
        assert_eq!(e.code, Code::Range);
        assert_eq!(
            Plan::build(&[entry(1, pdf(9))], &Action::Extract(text.into())),
            Err(Code::Range)
        );
    }
    assert_eq!(extract("1", 0).unwrap_err().code, Code::Limit);
}

#[test]
fn u07_cut_after_page_and_complete_partitions() {
    assert_eq!(cut(" 01 ", 9, &[7]), Ok(1));
    for bad in ["1", "0", "9", "10", "-1", "1.5", "17", "3,4"] {
        assert_eq!(cut(bad, 9, &[1]), Err(Code::Cut));
    }
    let v = split(&[7, 1], 9).unwrap();
    assert_eq!(
        v.iter().map(|s| s.range()).collect::<Vec<_>>(),
        ["1", "2-7", "8-9"]
    );
    let p = Plan::build(&[entry(1, pdf(9))], &Action::Split(vec![7, 1])).unwrap();
    assert_eq!(
        p.outputs
            .iter()
            .map(|out| out.expected.page_count())
            .collect::<Vec<_>>(),
        [1, 6, 2]
    );
    for (cuts, n) in [
        (vec![1, 1], 9),
        (vec![0], 9),
        (vec![1], 1),
        (vec![9], 9),
        (vec![], 9),
    ] {
        assert_eq!(split(&cuts, n), Err(Code::Cut));
    }
    for mask in 1u32..256 {
        let cuts = (1..9)
            .filter(|i| mask & (1 << (i - 1)) != 0)
            .rev()
            .collect::<Vec<u32>>();
        let parts = split(&cuts, 9).unwrap();
        assert_eq!(parts.len(), cuts.len() + 1);
        assert_eq!(
            parts
                .iter()
                .flat_map(|s| s.first..=s.last)
                .collect::<Vec<_>>(),
            (1..=9).collect::<Vec<_>>()
        );
    }
}

#[test]
fn u08_u09_inclusive_limits_and_compact_recipes() {
    for n in [9999, 10_000] {
        let p = Plan::build(&[entry(1, pdf(n - 1)), entry(2, pdf(1))], &Action::Merge).unwrap();
        assert_eq!(p.total_pages, n);
        assert!(matches!(&p.outputs[0].recipe,Recipe::Assemble(s) if s.len()==2));
    }
    assert_eq!(
        Plan::build(&[entry(1, pdf(10_000)), entry(2, pdf(1))], &Action::Merge),
        Err(Code::PageLimit)
    );
    assert_eq!(
        Plan::build(
            &[entry(1, pdf(10_000)), entry(2, pdf(1))],
            &Action::Compress { lossy: false }
        ),
        Err(Code::PageLimit)
    );
    assert_eq!(
        extract("1-10000,1", 10000).unwrap_err().code,
        Code::PageLimit
    );
    assert_eq!(extract("1-9999,10", 10000).unwrap().total, 10_000);
    for n in 4095..=4097 {
        let text = format!("{}1", " ".repeat(n - 1));
        assert_eq!(extract(&text, 1).is_ok(), n <= 4096);
    }
    for n in 999..=1001 {
        let text = vec!["1"; n].join(",");
        assert_eq!(extract(&text, 1).is_ok(), n <= 1000);
    }
    for n in 98..=100 {
        let cuts = (1..=n).collect::<Vec<_>>();
        assert_eq!(split(&cuts, 101).is_ok(), n < 100);
        assert_eq!(cut("100", 101, &cuts).is_ok(), n < 99);
    }
    for n in 99..=101 {
        let rows = (0..n).map(|i| entry(i, pdf(1))).collect::<Vec<_>>();
        assert_eq!(Plan::build(&rows, &Action::Merge).is_ok(), n <= 100);
    }
    for d in [pdf(0), pdf(10_001), pdf(u32::MAX)] {
        assert_eq!(d.validate(), Err(Code::PageLimit));
    }
    for span in [
        Span {
            slot: 0,
            first: 0,
            last: 1,
        },
        Span {
            slot: 0,
            first: 2,
            last: 1,
        },
        Span {
            slot: 0,
            first: 1,
            last: u32::MAX,
        },
    ] {
        assert_eq!(span.pages(), Err(Code::Range));
    }
    assert!(Recipe::Assemble(vec![]).validate(&[pdf(1)]).is_err());
    assert!(
        Recipe::Assemble(vec![Span {
            slot: 0,
            first: 1,
            last: 3
        }])
        .validate(&[pdf(1)])
        .is_err()
    );
    assert_eq!(
        Recipe::Assemble(vec![Span {
            slot: 0,
            first: 1,
            last: 1
        }])
        .validate(&[Document::Pdf {
            pages: 1,
            tagged: true
        }]),
        Err(Code::Tagged)
    );
    assert!(
        Recipe::Compress {
            slot: 5,
            lossy: true
        }
        .validate(&[pdf(1)])
        .is_err()
    );
    assert!(Recipe::Optimize { slot: 0 }.validate(&[pdf(1)]).is_err());
    assert!(Recipe::Optimize { slot: 0 }.validate(&[]).is_err());
}

#[test]
fn u10_geometry_and_checked_arithmetic() {
    assert!(valid_dimensions(8000, 4000));
    assert!(valid_dimensions(16_384, 1));
    for (w, h) in [
        (0, 1),
        (1, 0),
        (16385, 1),
        (1, 16385),
        (8001, 4000),
        (u32::MAX, u32::MAX),
    ] {
        assert!(!valid_dimensions(w, h));
        assert_eq!(
            Document::Png {
                width: w,
                height: h
            }
            .validate(),
            Err(Code::ImageLimit)
        );
    }
    assert_eq!(checked_buffer(3, 3, 16, 4, 48), Ok(48));
    for (stride, bpp, available) in [
        (16, 4, 47),
        (11, 4, 48),
        (16, 0, 48),
        (20, 5, 64),
        (u32::MAX, 3, usize::MAX),
    ] {
        assert_eq!(
            checked_buffer(3, 3, stride, bpp, available),
            Err(Code::ImageLimit)
        );
    }
    assert_eq!(
        Document::Jpeg {
            width: 1,
            height: 1,
            orientation: 0
        }
        .validate(),
        Err(Code::Metadata)
    );
}
#[test]
fn u11_integer_comparison_and_display() {
    assert_eq!(savings(1000, 999), Ok(Some(1)));
    assert_eq!(savings(1000, 1000), Ok(None));
    assert_eq!(savings(1000, 1001), Ok(None));
    assert_eq!(savings(1000, 0), Err(Code::Invalid));
    assert_eq!(savings(0, 999), Err(Code::Invalid));
    assert!(saving_label(10000, 9999).contains("<0.1%"));
    assert!(saving_label(1000, 999).contains("0.1%"));
    assert!(saving_label(1, 2).contains("Skipped"));
    assert!(saving_label(1, 0).contains("Invalid"));
    assert_eq!(size(1023), "1023 B");
    assert_eq!(size(1024), "1.0 KiB");
    assert_eq!(size(1 << 20), "1.0 MiB");
}

#[test]
fn u12_approvals_do_not_cross_modes() {
    let rows = [entry(1, PNG), entry(2, JPG)];
    for q in [0, 1, 85, 100, 101, 255] {
        let a = Action::Images { quality: q };
        let r = Plan::build(&rows, &a);
        assert_eq!(r.is_ok(), (1..=100).contains(&q));
        if let Ok(p) = r {
            assert_eq!(p.check(Approval::default()), Err(Code::Lossy));
            assert_eq!(p.outputs[0].recipe, Recipe::Optimize { slot: 0 });
            assert_eq!(
                p.outputs[1].recipe,
                Recipe::Jpeg {
                    slot: 1,
                    quality: q
                }
            );
        }
        assert!(!Plan::build(&rows[..1], &a).unwrap().lossy);
    }
    for lossy in [true, false] {
        let p = Plan::build(&[entry(1, pdf(1))], &Action::Compress { lossy }).unwrap();
        assert_eq!(p.check(Approval::default()).is_ok(), !lossy);
    }
}

#[test]
fn u14_names_and_collisions() {
    use names::*;
    for bad in [
        "",
        "foo.",
        "foo ",
        "NUL",
        "lpt1.txt",
        "CONIN$",
        "CONOUT$",
        "CON.txt",
        "clock$.txt",
        "AUX .pdf",
        "com².pdf",
        "PRN.PDF",
        "com9.x",
        "x/y",
        "x\\y",
        ":",
        "q\t",
        "bad\u{202d}name",
        "<>",
        "*.pdf",
        "..",
    ] {
        assert_eq!(validate(bad, None), Err(Code::BadName), "{bad}");
    }
    for bad in ["a.png", ".pdf", " .pdf", "x.pdf.bin", "report"] {
        assert_eq!(validate(bad, Some(Format::Pdf)), Err(Code::BadName));
    }
    assert!(validate(&"a".repeat(255), None).is_ok());
    assert!(validate(&"a".repeat(256), None).is_err());
    assert_eq!(display("foo\u{202e}\n.pdf"), "foo[U+202E][U+000A].pdf");
    assert_eq!(numbered("a.tar.pdf", false, 3), "a.tar (3).pdf");
    assert_eq!(numbered("a.b", true, 2), "a.b (2)");
    let long = numbered(&format!("{}.pdf", "🌿".repeat(180)), false, 123);
    assert!(long.encode_utf16().count() <= 255 && long.ends_with(" (123).pdf"));
    let pdf = Path::new("A.b.pdf");
    let image = Path::new("海.JPEG");
    for (action, path, fmt, many, expected) in [
        (Action::Merge, pdf, Format::Pdf, false, "packet.pdf"),
        (
            Action::Extract("1".into()),
            pdf,
            Format::Pdf,
            false,
            "A.b-extract.pdf",
        ),
        (Action::Split(vec![1]), pdf, Format::Pdf, true, "A.b-parts"),
        (
            Action::Compress { lossy: false },
            pdf,
            Format::Pdf,
            false,
            "A.b-compressed.pdf",
        ),
        (
            Action::Images { quality: 85 },
            image,
            Format::Jpeg,
            false,
            "海-compressed.jpg",
        ),
        (
            Action::Images { quality: 85 },
            image,
            Format::Jpeg,
            true,
            "Mirelle copies",
        ),
        (
            Action::Images { quality: 85 },
            Path::new("bad\u{202e}.png"),
            Format::Png,
            false,
            "Mirelle-optimized.png",
        ),
    ] {
        assert_eq!(suggested(&action, path, fmt, many), expected);
    }
    let rows = [
        (Path::new("a.png"), Format::Png),
        (Path::new("A.png"), Format::Png),
        (Path::new("a.PNG"), Format::Png),
    ];
    assert_eq!(
        child_names(&Action::Images { quality: 80 }, &rows, 3).unwrap(),
        [
            "a-optimized.png",
            "A-optimized (2).png",
            "a-optimized (3).png"
        ]
    );
    assert!(child_names(&Action::Merge, &[], 0).is_err());
    assert_eq!(
        child_names(&Action::Split(vec![1]), &[], 2).unwrap(),
        ["part-001.pdf", "part-002.pdf"]
    );
}
#[test]
fn u17_late_events_and_irrevocable_commit() {
    let t = Ticket {
        job: 2,
        revision: 4,
    };
    let mut g = Gate::new(t, true);
    assert!(!g.apply(Ticket { revision: 3, ..t }, Event::Validated));
    assert!(!g.apply(Ticket { job: 1, ..t }, Event::Cancel));
    assert!(!g.apply(t, Event::Approve));
    for e in [
        Event::Validated,
        Event::Approve,
        Event::BeginSave,
        Event::Collision,
        Event::Approve,
        Event::BeginSave,
    ] {
        assert!(g.apply(t, e));
    }
    assert_eq!(g.phase(), Phase::Committing);
    assert!(!g.apply(t, Event::Cancel));
    assert!(g.apply(t, Event::Saved));
    assert!(!g.apply(t, Event::Saved));
    assert!(!g.apply(t, Event::Cancel));
    let mut fresh = Gate::new(t, false);
    assert!(fresh.apply(t, Event::Cancel));
    assert!(!fresh.apply(t, Event::Cancel));
    assert!(!fresh.apply(t, Event::Validated));
    assert!(!fresh.apply(t, Event::BeginSave));
}
#[test]
fn u18_work_area_and_a01_to_a06_no_idle_clock() {
    for dpi in [96, 120, 144, 168, 192, 288, 384] {
        for (width, height) in [(1920, 1024), (650, 500), (200, 160), (320, 720)] {
            let w = Bounds {
                x: -2000,
                y: -400,
                width,
                height,
            };
            let pet = w.pet(dpi);
            let paper = w.bubble(dpi, dip(520, dpi), dip(520, dpi));
            for b in [pet, paper] {
                assert!(
                    b.x >= w.x
                        && b.y >= w.y
                        && b.x + b.width <= w.x + w.width
                        && b.y + b.height <= w.y + w.height
                );
            }
            if width >= dip(204, dpi) && height >= dip(204, dpi) {
                assert_eq!(pet.x, w.x + dip(12, dpi));
                assert_eq!(pet.y + pet.height, w.y + height - dip(12, dpi));
            }
        }
    }
    let mut p = Player::default();
    for (pose, frames) in [
        (Pose::Read, 1),
        (Pose::Look, 2),
        (Pose::Turn, 6),
        (Pose::Work, 1),
        (Pose::Saved, 8),
        (Pose::Attention, 1),
    ] {
        assert_eq!(pose.frames(), frames);
        p.play(pose, 0, false);
        assert_eq!(p.timer(), None);
        assert_eq!(p.frame, pose.still());
        p.play(pose, 100, true);
        let id = p.timer();
        if frames == 1 {
            assert!(id.is_none());
            continue;
        }
        let id = id.unwrap();
        assert!(!p.tick(id, 199));
        for k in 1..frames {
            assert!(p.tick(id, 100 + 100 * u64::from(k)));
            assert_eq!(p.frame, (pose, k));
        }
        assert!(!p.tick(id, 100 + u64::from(frames) * 100));
        assert!(p.timer().is_none());
        assert_eq!(p.frame, pose.still());
    }
    p.play(Pose::Turn, 10, true);
    let stale = p.timer().unwrap();
    assert!(p.tick(stale, 360));
    assert_eq!(p.frame, (Pose::Turn, 3));
    p.play(Pose::Saved, 375, true);
    assert!(!p.tick(stale, 900));
    p.settle();
    assert_eq!(p.timer(), None);
    assert_eq!(p.frame, (Pose::Read, 0));
}

#[test]
fn b06_cover_boundary_skips_only_the_expired_drawing() {
    // In the copied sweep, Saved 39 went directly from drawing 10 to
    // drawing 12. A delayed first callback must not replay drawing 11.
    let mut player = Player::default();
    player.play(Pose::Saved, 0, true);
    let id = player.timer().unwrap();
    player.submitted(3);
    assert!(player.tick(id, 213));
    assert_eq!(player.drawing(), (Pose::Saved, 2));
    player.submitted(214);
    assert_eq!(player.next_timer(214), Some((id, 86)));
    assert!(!player.tick(id, 299));
    assert!(player.tick(id, 300));
    assert_eq!(player.drawing(), (Pose::Saved, 3));

    // In the additional five-scale repeat, Saved 23 showed drawing 11
    // at about 104 ms. The next update completed at 302.906 ms. Vary
    // delivery around the slot boundary separately from render duration.
    for (delivery, expected) in [(199, 1), (200, 2), (299, 2), (300, 3), (302, 3)] {
        let mut player = Player::default();
        player.play(Pose::Saved, 0, true);
        let id = player.timer().unwrap();
        player.submitted(2);
        assert!(player.tick(id, 103));
        player.submitted(104);
        assert_eq!(player.drawing(), (Pose::Saved, 1));
        assert_eq!(player.next_timer(104), Some((id, 96)));
        assert_eq!(player.tick(id, delivery), delivery >= 200);
        assert_eq!(player.drawing(), (Pose::Saved, expected));
        if delivery == 199 {
            assert_eq!(player.next_timer(delivery), Some((id, 1)));
            continue;
        }
        player.submitted(303);
        assert!(!player.tick(id, 337));
        assert_eq!(player.drawing(), (Pose::Saved, expected));
        assert_eq!(player.tick(id, 338), expected == 2);
        assert_eq!(player.drawing(), (Pose::Saved, 3));
        if expected == 2 {
            player.submitted(339);
        }
        assert_eq!(player.next_timer(339), Some((id, 61)));
        assert!(player.tick(id, 400));
        assert_eq!(player.drawing(), (Pose::Saved, 4));
    }
}

#[test]
fn b06_replay_late_callbacks_from_the_two_display_paths() {
    // Clock inputs from motion16-share and sweep16-copy. Renderer entry
    // rounds down and completion rounds up, just as in the window code.
    // A late callback draws the current image once. Repeating it cannot
    // insert an expired image or shorten the last drawing's hold.
    let replay = |pose: Pose, first: u64, steps: &[(u64, u64, u8)]| {
        let mut p = Player::default();
        p.play(pose, 0, true);
        let id = p.timer().unwrap();
        p.submitted(first);
        for &(start, end, frame) in steps {
            assert!(p.tick(id, start));
            assert_eq!(p.drawing(), (pose, frame));
            p.submitted(end);
            assert!(!p.tick(id, end));
            assert_eq!(p.drawing(), (pose, frame));
        }
        (p, id)
    };

    // Turn 12 at 100% and Turn 55 at 200% missed different deadlines.
    for (first, sequence) in [
        (
            4,
            [(101, 105, 1), (300, 303, 3), (402, 403, 4), (500, 501, 5)],
        ),
        (
            6,
            [(203, 238, 2), (343, 379, 3), (425, 436, 4), (502, 508, 5)],
        ),
    ] {
        let (p, _) = replay(Pose::Turn, first, &sequence);
        assert_eq!(p.timer(), None);
        assert_eq!(p.drawing(), Pose::Turn.still());
    }

    // Saved 31 at 175% spent over 100 ms in the drawing path. The
    // following callback came after the next slot had already ended.
    let (mut p, id) = replay(
        Pose::Saved,
        2,
        &[(101, 103, 1), (203, 229, 2), (334, 448, 3)],
    );
    assert_eq!(p.next_timer(448), Some((id, 35)));
    assert!(!p.tick(id, 482));
    assert!(p.tick(id, 511));
    assert_eq!(p.drawing(), (Pose::Saved, 5));
    p.submitted(525);
    assert_eq!(p.next_timer(525), Some((id, 75)));

    // Saved 68 at 175% missed drawing 11. Drawing 12 was already due.
    let (p, id) = replay(Pose::Saved, 4, &[(202, 208, 2)]);
    assert_eq!(p.next_timer(208), Some((id, 92)));

    // Saved 38 at 200%. Drawing 11 was ready at 102.512 ms, but the
    // display returned at 277.514 ms. Another delay ended at 465.144 ms.
    // Expired frames must not flash by in a catch-up burst. This clock
    // test is separate from the screen check, which requires all 37 pairs.
    let (mut p, id) = replay(Pose::Saved, 3, &[(102, 278, 1)]);
    assert_eq!(p.next_timer(278), Some((id, 35)));
    assert!(!p.tick(id, 299));
    assert!(p.tick(id, 333));
    assert_eq!(p.drawing(), (Pose::Saved, 3));
    p.submitted(466);
    assert_eq!(p.next_timer(466), Some((id, 35)));
    assert!(!p.tick(id, 500));
    for (begin, completed, frame) in [(502, 509, 5), (601, 604, 6)] {
        assert!(p.tick(id, begin));
        assert_eq!(p.drawing(), (Pose::Saved, frame));
        p.submitted(completed);
    }
    assert!(p.tick(id, 702));
    assert_eq!(p.drawing(), Pose::Read.still());
    p.submitted(704);
    assert!(!p.tick(id, 800));
    assert_eq!(p.timer(), None);

    // Saved 45 at 125% resumed after the duration of the whole clip.
    let (mut p, id) = replay(
        Pose::Saved,
        5,
        &[
            (100, 101, 1),
            (201, 208, 2),
            (300, 302, 3),
            (400, 402, 4),
            (502, 505, 5),
        ],
    );
    assert!(p.tick(id, 1034));
    assert_eq!(p.drawing(), (Pose::Read, 0));
    assert!(!p.tick(id, 1036));
    assert_eq!(p.timer(), None);
}

#[test]
fn b06_saved_125_percent_resumes_after_drawing_14_expired() {
    // fixed16-five, copied display, Saved 7. Both readers last saw 13 at
    // about 376 ms, then the next timer reached the renderer at 539.896 ms.
    // Sweep every possible phase of the millisecond application clock.
    for phase in 0..1_000u64 {
        let tick = |us: u64| (phase + us) / 1_000;
        let completed = |us: u64| (phase + us).div_ceil(1_000);
        let mut player = Player::default();
        player.play(Pose::Saved, 0, true);
        let id = player.timer().unwrap();

        // Establish drawing 13 before the pause. No callback occurred in
        // drawing 14's entire [400, 500) ms slot.
        assert!(player.tick(id, tick(300_439)));
        assert_eq!(player.drawing(), (Pose::Saved, 3));
        player.submitted(completed(301_096));
        assert!(!player.tick(id, tick(376_734)));
        assert!(player.tick(id, tick(539_896)));
        assert_eq!(player.drawing(), (Pose::Saved, 5));
        let end = completed(540_364);
        player.submitted(end);
        assert!(!player.tick(id, end));
        assert_eq!(player.next_timer(end), Some((id, (600 - end) as u32)));

        assert!(player.tick(id, tick(601_387)));
        assert_eq!(player.drawing(), (Pose::Saved, 6));
        player.submitted(completed(601_826));
        assert!(player.tick(id, tick(700_007)));
        assert_eq!(player.drawing(), Pose::Read.still());
        player.submitted(completed(700_350));
        assert!(!player.tick(id, 800));
        assert_eq!(player.timer(), None);
    }
}

#[test]
fn b06_saved_200_percent_after_a_blocked_callback_and_slow_submission() {
    // Saved 39 on the shared display. The first callback missed 11,
    // and the callback after the slow draw of 12 arrived after 13 expired.
    // This is a failed measurement. Replaying it checks the stall policy
    // independently of the screen test, which still requires both frames.
    for phase in 0..1_000u64 {
        let mut p = Player::default();
        p.play(Pose::Saved, 0, true);
        let id = p.timer().unwrap();
        p.submitted((phase + 4_063).div_ceil(1_000));

        // Without the callback delay there must be a full 11 to 12 pair.
        let mut on_time = p;
        for n in [1, 2] {
            assert!(on_time.tick(id, 100 * n));
            assert_eq!(on_time.drawing(), (Pose::Saved, n as u8));
            on_time.submitted(100 * n + 1);
        }

        assert!(p.tick(id, (phase + 245_650) / 1_000));
        assert_eq!(p.drawing(), (Pose::Saved, 2));
        let end = (phase + 363_286).div_ceil(1_000);
        p.submitted(end);
        assert_eq!(p.next_timer(end), Some((id, 35)));
        assert!(!p.tick(id, end + 34));
        for (begin, finish, frame) in [
            (400_714, 406_671, 4),
            (528_136, 601_500, 5),
            (645_671, 646_608, 6),
        ] {
            assert!(p.tick(id, (phase + begin) / 1_000));
            assert_eq!(p.drawing(), (Pose::Saved, frame));
            let completed = (phase + finish).div_ceil(1_000);
            p.submitted(completed);
            assert!(!p.tick(id, completed));
        }
        assert!(p.tick(id, 700));
        assert_eq!(p.drawing(), Pose::Read.still());
        p.submitted((phase + 703_607).div_ceil(1_000));
        assert!(!p.tick(id, 800));
        assert_eq!(p.timer(), None);

        p.play(Pose::Saved, 900, true);
        let next = p.timer().unwrap();
        assert_ne!(next, id);
        assert!(!p.tick(id, 1_000));
        assert!(p.tick(next, 1_000));
        assert_eq!(p.drawing(), (Pose::Saved, 1));
        assert!(p.tick(next, 1_100));
        assert_eq!(p.drawing(), (Pose::Saved, 2));
    }
}

#[test]
fn b06_saved_150_percent_returns_directly_to_read_after_two_expirations() {
    // fixed16-confirm, shared display, Saved 99. The callback following
    // drawing 14 reached the renderer after drawings 15 and 16 expired.
    for phase in 0..1_000u64 {
        let mut p = Player::default();
        p.play(Pose::Saved, 0, true);
        let id = p.timer().unwrap();
        p.submitted((phase + 2_109).div_ceil(1_000));
        for (begin, end, index) in [
            (100_262, 100_604, 1),
            (201_446, 201_886, 2),
            (300_685, 301_951, 3),
            (400_070, 400_441, 4),
        ] {
            assert!(p.tick(id, (phase + begin) / 1_000));
            assert_eq!(p.drawing(), (Pose::Saved, index));
            p.submitted((phase + end).div_ceil(1_000));
        }
        // Just before the final deadline, drawing 16 would still be due.
        let mut earlier = p;
        assert!(earlier.tick(id, 699));
        assert_eq!(earlier.drawing(), (Pose::Saved, 6));

        assert!(p.tick(id, (phase + 752_103) / 1_000));
        assert_eq!(p.drawing(), Pose::Read.still());
        let end = (phase + 757_106).div_ceil(1_000);
        p.submitted(end);
        assert_eq!(p.next_timer(end), Some((id, (800 - end) as u32)));
        // A queued or late message must never submit a duplicate hold.
        for now in [end, 799, 800, 801] {
            assert!(!p.tick(id, now));
            assert_eq!(p.drawing(), Pose::Read.still());
        }
        assert!(p.timer().is_none());
    }
}

#[test]
fn b06_delayed_submission_does_not_flash_or_restart_the_timeline() {
    let mut player = Player::default();
    player.play(Pose::Saved, 0, true);
    let id = player.timer().unwrap();
    assert_eq!(player.next_timer(0), Some((id, 100)));
    player.submitted(1);
    assert!(player.tick(id, 604));
    assert_eq!(player.frame, (Pose::Saved, 6));
    // A slow drawing call finishes after the next scheduled deadline.
    player.submitted(706);
    assert_eq!(player.next_timer(706), Some((id, 35)));
    for time in 706..741 {
        assert!(!player.tick(id, time));
        assert_eq!(player.drawing(), (Pose::Saved, 6));
    }
    assert!(player.tick(id, 741));
    assert_eq!(player.drawing(), (Pose::Read, 0));
    player.submitted(742);
    assert_eq!(player.next_timer(742), Some((id, 58)));
    assert!(!player.tick(id, 800));
    assert_eq!(player.next_timer(800), None);
}

#[test]
fn b06_guard_uses_the_last_completed_drawing_and_yields_to_interruptions() {
    let mut player = Player::default();
    player.play(Pose::Turn, 0, true);
    let id = player.timer().unwrap();
    player.submitted(1);
    assert!(!player.tick(id, 98));
    assert_eq!(player.next_timer(98), Some((id, 2)));
    assert!(player.tick(id, 100));
    player.submitted(211);
    assert!(!player.tick(id, 212));
    assert_eq!(player.next_timer(212), Some((id, 34)));
    assert!(player.tick(id, 246));
    assert_eq!(player.frame, (Pose::Turn, 2));
    player.submitted(250);
    assert_eq!(player.next_timer(250), Some((id, 50)));
    player.play(Pose::Work, 251, true);
    assert_eq!(player.drawing(), Pose::Work.still());
    assert_eq!(player.next_timer(251), None);
    assert!(!player.tick(id, 300));

    player.play(Pose::Turn, 300, true);
    let active = player.timer().unwrap();
    assert_ne!(id, active);
    player.submitted(303);
    assert!(player.tick(active, 650));
    assert_eq!(player.frame, (Pose::Turn, 3));
    player.submitted(652);
    assert_eq!(player.next_timer(652), Some((active, 48)));
    assert!(player.tick(active, 700));
    player.submitted(719);
    player.settle();
    assert_eq!(player.drawing(), Pose::Turn.still());
    assert_eq!(player.next_timer(719), None);
    assert!(!player.tick(active, 800));
}

#[test]
fn b06_turn_resumes_after_two_distinct_missed_deadlines() {
    // Independent 150% Turn runs, plays 65 and 76. Each tuple gives the
    // start and end of rendering in microseconds and the global drawing ID.
    // Test every offset between the recorder and the player clock.
    let cases = [
        [
            (11, 454, 3),
            (100_784, 101_134, 4),
            (303_197, 305_265, 6),
            (409_490, 412_898, 7),
            (511_768, 519_493, 8),
        ],
        [
            (10, 393, 3),
            (101_140, 101_464, 4),
            (221_006, 222_035, 5),
            (420_364, 425_564, 7),
            (500_250, 501_988, 8),
        ],
    ];
    for trace in cases {
        for phase in 0..1_000u64 {
            let mut p = Player::default();
            p.play(Pose::Turn, 0, true);
            let id = p.timer().unwrap();
            let mut previous = 3;
            for (begin, end, drawing) in trace {
                if drawing > previous + 1 {
                    // Even one millisecond before expiry the intermediate
                    // drawing must still be eligible, regardless of phase.
                    let mut before = p;
                    let deadline = u64::from(drawing - 3) * 100;
                    assert!(before.tick(id, deadline - 1));
                    assert_eq!(before.drawing(), (Pose::Turn, drawing - 4));
                }
                if drawing != 3 {
                    assert!(p.tick(id, (phase + begin) / 1_000));
                }
                assert_eq!(p.drawing(), (Pose::Turn, drawing - 3));
                let completed = (phase + end).div_ceil(1_000);
                p.submitted(completed);
                assert!(!p.tick(id, completed));
                previous = drawing;
            }
            assert_eq!(p.timer(), None);
            assert_eq!(p.drawing(), Pose::Turn.still());
            assert!(!p.tick(id, 900));
        }
    }
}

#[test]
fn b06_saved_transition_and_turn_survive_an_expired_slot() {
    // Two pauses in the exact-color screen test. Time in microseconds
    // from the original request. Reproduce the measured renderer starts
    // and completions at every offset of the player's millisecond clock.
    // The Saved pause straddled the third drawing's entire slot at 100%.
    for phase in 0..1_000u64 {
        let mut p = Player::default();
        p.play(Pose::Saved, 0, true);
        let id = p.timer().unwrap();
        p.submitted((phase + 357).div_ceil(1_000));
        assert!(p.tick(id, (phase + 102_044) / 1_000));
        assert_eq!(p.drawing(), (Pose::Saved, 1));
        p.submitted((phase + 102_337).div_ceil(1_000));
        for (time, frame) in [(200, 2), (299, 2), (300, 3)] {
            let mut near = p;
            assert!(near.tick(id, time));
            assert_eq!(near.drawing(), (Pose::Saved, frame));
        }
        for (begin, end, frame) in [
            (324_771, 328_277, 3),
            (400_597, 400_988, 4),
            (501_678, 503_281, 5),
            (600_748, 602_305, 6),
            (701_802, 703_834, 7),
        ] {
            assert!(p.tick(id, (phase + begin) / 1_000));
            assert_eq!(p.frame, (Pose::Saved, frame));
            let done = (phase + end).div_ceil(1_000);
            p.submitted(done);
            assert!(!p.tick(id, done));
        }
        assert_eq!(p.drawing(), Pose::Read.still());
        assert!(!p.tick(id, 800));
        assert_eq!(p.timer(), None);

        // Turn at 200% resumed just after the fourth drawing expired.
        p.play(Pose::Turn, 1_000, true);
        let current = p.timer().unwrap();
        assert_ne!(id, current);
        p.submitted(1_000 + (phase + 4_025).div_ceil(1_000));
        for (begin, end, frame) in [
            (101_188, 106_195, 1),
            (205_622, 208_769, 2),
            (404_481, 407_780, 4),
            (500_526, 501_380, 5),
        ] {
            if frame == 4 {
                let mut earlier = p;
                assert!(earlier.tick(current, 1_399));
                assert_eq!(earlier.drawing(), (Pose::Turn, 3));
            }
            let now = 1_000 + (phase + begin) / 1_000;
            assert!(!p.tick(id, now));
            assert!(p.tick(current, now));
            assert_eq!(p.drawing(), (Pose::Turn, frame));
            p.submitted(1_000 + (phase + end).div_ceil(1_000));
        }
        assert_eq!(p.timer(), None);
        assert_eq!(p.drawing(), Pose::Turn.still());
    }
}
