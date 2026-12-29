use crate::{
    draft::*,
    panel::{Id, Line, Panel},
    viewport::{Change, Viewport},
};
use mirelle_core::{Action, Code, Document, Entry, plan::Group};

fn doc(n: u32) -> Document {
    Document::Pdf {
        pages: n,
        tagged: false,
    }
}
fn item(row: u64, source: u64, path: &str, document: Document) -> Item {
    Item::fixture(
        path,
        Entry {
            row,
            source,
            document,
        },
        5000,
    )
}
fn enabled(p: &Panel, id: Id) -> bool {
    p.footer
        .iter()
        .chain(p.lines.iter().flat_map(|l| match l {
            Line::Buttons(v) => v.as_slice(),
            _ => &[],
        }))
        .any(|b| b.id == id && b.enabled)
}
fn text(p: &Panel) -> String {
    p.lines
        .iter()
        .filter_map(|l| match l {
            Line::Label(_, s) | Line::Check(_, s, _) => Some(s.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}
const PNG: Document = Document::Png {
    width: 655,
    height: 41,
};
const JPEG: Document = Document::Jpeg {
    width: 4000,
    height: 8000,
    orientation: 8,
};

#[test]
fn u01_u02_mixed_draft_selection_and_retirement() {
    let mut d = Draft::default();
    d.accept(vec![item(1, 1, "packet.pdf", doc(9))], false);
    assert!(enabled(&d.panel(), Id::Split));
    assert!(!enabled(&d.panel(), Id::Merge));
    d.edit().set_mode(Mode::Extract);
    d.edit().extract = "1,9".into();
    let v = d.revision;
    d.accept(
        vec![item(2, 2, "photo.jpg", JPEG), item(3, 3, "map.png", PNG)],
        true,
    );
    assert!(d.revision > v);
    assert_eq!(d.count(), 3);
    assert_eq!(d.active().current(), Ok(Action::Extract("1,9".into())));
    assert!(enabled(&d.panel(), Id::Images));
    d.group = Group::Images;
    d.edit().set_mode(Mode::Images);
    d.edit().selected = 1;
    assert_eq!(d.active().quality, "85");
    assert!(!enabled(&d.panel(), Id::Main));
    assert!(text(&d.panel()).contains("location"));
    d.edit().approval.lossy = true;
    assert!(enabled(&d.panel(), Id::Main));
    d.retire();
    assert_eq!(d.count(), 1);
    assert_eq!(d.group, Group::Pdf);
    assert_eq!(d.active().current(), Ok(Action::Extract("1,9".into())));
    d.accept(vec![item(4, 4, "only.pdf", doc(1))], false);
    assert_eq!(d.active().mode, Mode::Choose);
    assert!(!enabled(&d.panel(), Id::Split));
    d.retire();
    assert_eq!(d.count(), 0);
}

#[test]
fn u03_move_keeps_selected_item_and_recomputes_ranges() {
    let mut d = Draft::default();
    d.accept(
        vec![
            item(1, 1, "appendix.pdf", doc(2)),
            item(2, 2, "report.pdf", doc(6)),
            item(3, 3, "cover.pdf", doc(1)),
        ],
        false,
    );
    assert!(enabled(&d.panel(), Id::Merge));
    d.edit().set_mode(Mode::Merge);
    assert!(!enabled(&d.panel(), Id::Up));
    assert!(d.edit().move_to(2, 1));
    assert!(d.edit().move_to(1, 0));
    assert_eq!(d.active().selected().unwrap().entry.row, 3);
    assert!(d.active().announcement().contains("position 1 of 3"));
    assert!(d.edit().move_to(1, 2));
    assert!(!enabled(&d.panel(), Id::Down));
    assert_eq!(
        (0..3)
            .map(|i| d.active().interval(i).unwrap())
            .collect::<Vec<_>>(),
        [(1, 1), (2, 7), (8, 9)]
    );
    assert!(d.active().announcement().contains("8–9"));
    assert!(enabled(&d.panel(), Id::Main));
    assert!(d.panel().footer.iter().any(|b| b.text == "Merge 9 pages"));
    assert!(!d.edit().move_to(0, 9));
    d.edit().remove(2);
    assert_eq!(d.active().selected, 1);
    d.edit().remove(0);
    assert_eq!(d.active().mode, Mode::Choose);
    d.edit().remove(0);
    d.changed();
    assert_eq!(d.count(), 0);
}

#[test]
fn u04_distinguishes_names_occurrences_and_bidi_controls() {
    let mut d = Draft::default();
    d.accept(
        vec![
            item(1, 1, "first/same.pdf", doc(2)),
            item(2, 2, "second/same.pdf", doc(1)),
            item(3, 1, "first/same.pdf", doc(2)),
        ],
        false,
    );
    let mut choose = d.panel();
    assert!(text(&choose).contains("appears 2 times. Review repeats before you save."));
    assert!(matches!(d.snapshots(), Err(Code::Choice)));
    choose.alert("Check your files");
    assert!(
        matches!(&choose.lines[0], Line::Label(crate::panel::Tone::Alert, message)
                     if message == "Check your files")
    );
    assert_eq!(d.active().interval(usize::MAX), None);
    d.edit().set_mode(Mode::Merge);
    assert_eq!(d.active().first_repeat(), Some((2, 2)));
    assert!(!enabled(&d.panel(), Id::Main));
    assert!(d.active().row_name(0).contains("first"));
    assert!(d.active().row_name(1).contains("second"));
    assert!(d.active().row_name(2).contains("repeat 2"));
    assert!(d.active().ready().is_err());
    d.edit().approval.repeats = true;
    assert_eq!(d.active().ready().unwrap().1, Action::Merge);
    assert!(enabled(&d.panel(), Id::Main));
    d.edit().move_to(2, 1);
    assert!(!d.active().approval.repeats);
    d.edit().remove(1);
    assert!(d.active().first_repeat().is_none());
    assert_eq!(
        d.active()
            .items
            .iter()
            .map(|i| i.entry.row)
            .collect::<Vec<_>>(),
        [1, 2]
    );
    assert_eq!(isolated("العربية.pdf"), "\u{2068}العربية\u{2069}.pdf");
    assert_eq!(isolated("תמונה.JPEG"), "\u{2068}תמונה\u{2069}.JPEG");
    assert_eq!(isolated("file\u{202e}.pdf"), "file[U+202E].pdf");
    assert_eq!(short("abcdefghij.png", 10).chars().count(), 10);
}

#[test]
fn u05_u07_inline_errors_do_not_unlock_save() {
    let mut d = Draft::default();
    d.accept(vec![item(1, 1, "nine.pdf", doc(9))], false);
    d.edit().set_mode(Mode::Split);
    assert!(!enabled(&d.panel(), Id::Main));
    for n in [7, 1] {
        d.edit().cut = n.to_string();
        d.edit().add_cut().unwrap();
    }
    assert_eq!(d.active().cuts, [1, 7]);
    assert!(enabled(&d.panel(), Id::Main));
    d.edit().cut = "7".into();
    assert_eq!(d.edit().add_cut(), Err(Code::Cut));
    assert!(!enabled(&d.panel(), Id::Main));
    d.edit().cut.clear();
    d.edit().remove_cut();
    assert_eq!(d.active().cuts, [7]);
    d.edit().set_mode(Mode::Extract);
    d.edit().extract = "3,1-3".into();
    assert!(!enabled(&d.panel(), Id::Main));
    assert!(text(&d.panel()).contains("redaction"));
    d.edit().approval.repeats = true;
    assert_eq!(d.active().ready().unwrap().0.total_pages, 4);
    d.edit().extract = "1,99".into();
    assert!(text(&d.panel()).contains("Item 2"));
    assert!(!enabled(&d.panel(), Id::Main));
}
#[test]
fn u12_quality_slider_and_lossless_only_modes() {
    let mut d = Draft::default();
    d.accept(
        vec![item(1, 1, "a.jpg", JPEG), item(2, 2, "b.png", PNG)],
        false,
    );
    d.edit().set_mode(Mode::Images);
    for q in ["0", "1", "85", "100", "101", "+1", "-2", "1e2", ""] {
        d.edit().quality = q.into();
        assert_eq!(
            d.active().current().is_ok(),
            matches!(q, "1" | "85" | "100")
        );
        assert!(!enabled(&d.panel(), Id::Main));
    }
    d.edit().remove(0);
    assert!(enabled(&d.panel(), Id::Main));
    assert!(!d.panel().lines.iter().any(|l| matches!(l, Line::Slider(_))));
    d.accept(vec![item(3, 3, "a.pdf", doc(5))], false);
    d.edit().set_mode(Mode::Compress);
    assert!(d.active().ready().is_ok());
    d.edit().pdf_lossy = true;
    assert_eq!(d.active().ready().unwrap_err(), Code::Lossy);
}

#[test]
fn ux08_zoom_both_dimensions_inside_display_oriented_bounds() {
    for doc in [
        JPEG,
        PNG,
        Document::Png {
            width: 1,
            height: 16384,
        },
        Document::Png {
            width: 40,
            height: 20,
        },
    ] {
        for (w, h) in [(235, 136), (1, 1), (1000, 500), (1100, 1100)] {
            let original = Viewport::new(doc, w, h).unwrap();
            let mut v = original;
            for op in [
                Change::Actual,
                Change::Closer,
                Change::Closer,
                Change::Closer,
                Change::Closer,
                Change::Pan(i32::MIN, 1),
                Change::Pan(i32::MAX, -1),
                Change::Further,
                Change::Pan(0, 1),
                Change::Further,
                Change::Further,
                Change::Fit,
            ] {
                v = v.change(doc, op).unwrap();
                assert!(v.crop.length(doc).is_ok());
                assert!(v.drawn().0 > 0 && v.drawn().1 > 0);
                assert!(!v.label().is_empty());
                assert!(v.scale <= 80000);
            }
            assert_eq!(v, original);
        }
    }
    let v = Viewport::new(PNG, 131, 90)
        .unwrap()
        .change(PNG, Change::Closer)
        .unwrap();
    assert_eq!(v.crop.out_height, 16);
    let v = Viewport::new(JPEG, 235, 136)
        .unwrap()
        .change(JPEG, Change::Actual)
        .unwrap();
    assert_eq!(v.drawn(), (235, 136));
    assert_eq!(v.scale, 10_000);
}

#[test]
fn ux06_full_accessible_names_middle_ellipses_and_unique_parents() {
    let mut d = Draft::default();
    let name = format!("report-{}-signed-copy.pdf", "資料".repeat(30));
    let paths = ["north", "south"].map(|part| format!("set/{part}/run/day/{name}"));
    d.accept(
        vec![item(1, 1, &paths[0], doc(1)), item(2, 2, &paths[1], doc(2))],
        false,
    );
    d.edit().set_mode(Mode::Merge);
    let p = d.panel();
    let list = p
        .lines
        .iter()
        .find_map(|line| match line {
            Line::List(l) if l.id == Id::Sources => Some(l),
            _ => None,
        })
        .unwrap();
    for (i, part) in ["north", "south"].iter().enumerate() {
        assert!(list.items[i].contains(&name));
        let visual = &list.shown()[i];
        assert!(visual.contains("…") && visual.contains(".pdf") && visual.contains(part));
        assert!(!visual.contains(&name));
        assert!(visual.contains('→'));
    }
}

#[test]
fn u01_ux07_tagged_files_are_compression_only_and_lossy_is_explicit() {
    let mut d = Draft::default();
    let tagged = Document::Pdf {
        pages: 3,
        tagged: true,
    };
    d.accept(vec![item(1, 1, "tagged.pdf", tagged)], false);
    assert_eq!(d.active().current(), Err(Code::Choice));
    assert!(text(&d.panel()).contains("tagged"));
    assert!(enabled(&d.panel(), Id::Compress));
    assert!(!enabled(&d.panel(), Id::Split));
    assert!(!enabled(&d.panel(), Id::Extract));
    d.edit().set_mode(Mode::Compress);
    assert_eq!(d.panel().title, "Compress PDF");
    assert!(text(&d.panel()).contains("Structural"));
    assert!(enabled(&d.panel(), Id::Main));
    assert!(!text(&d.panel()).contains("lose detail"));
    d.edit().pdf_lossy = true;
    assert!(text(&d.panel()).contains("lose detail"));
    assert!(!enabled(&d.panel(), Id::Main));
    d.edit().approval.lossy = true;
    assert!(enabled(&d.panel(), Id::Main));
    d.accept(vec![item(2, 2, "other.pdf", doc(1))], true);
    assert_eq!(d.panel().title, "Compress separately");
    assert!(!d.active().approval.lossy);
    d.edit().set_mode(Mode::Choose);
    assert!(!enabled(&d.panel(), Id::Merge));
    assert!(enabled(&d.panel(), Id::Compress));
}

#[test]
fn ux05_ux06_uncommitted_cut_and_source_repeats_are_visible() {
    let mut d = Draft::default();
    let first = item(1, 1, "chapter.pdf", doc(5));
    d.accept(vec![first], false);
    d.edit().set_mode(Mode::Split);
    d.edit().cut = "2".into();
    d.edit().add_cut().unwrap();
    assert!(enabled(&d.panel(), Id::Main));
    d.edit().cut = "4".into();
    assert!(!enabled(&d.panel(), Id::Main));
    assert!(text(&d.panel()).contains("Add this cut"));
    d.edit().cut.clear();
    assert_eq!(d.active().cuts, [2]);
    d.edit().set_mode(Mode::Extract);
    assert!(!enabled(&d.panel(), Id::Main));
    assert!(text(&d.panel()).contains("Enter pages"));
    d.accept(vec![item(2, 1, "chapter.pdf", doc(5))], true);
    d.edit().set_mode(Mode::Merge);
    let panel = d.panel();
    assert!(text(&panel).contains("appears 2 times"));
    assert!(!enabled(&panel, Id::Main));
    d.edit().approval.repeats = true;
    assert!(enabled(&d.panel(), Id::Main));
    d.edit().remove(usize::MAX);
    assert_eq!(d.count(), 2);
    d.edit().remove(1);
    assert_eq!(d.active().mode, Mode::Choose);
    assert!(!d.active().approval.repeats);
}

#[test]
fn ux08_visible_image_actions_and_safe_labels() {
    let mut d = Draft::default();
    assert!(d.active().announcement().is_empty());
    for (document, path, label) in [
        (PNG, "still.png", "Optimize PNG"),
        (JPEG, "shot.jpg", "Compress JPEG"),
    ] {
        d.accept(vec![item(1, 1, path, document)], false);
        assert_eq!(d.active().interval(0), None);
        assert!(enabled(&d.panel(), Id::Optimize));
        assert!(!enabled(&d.panel(), Id::Merge));
        d.edit().set_mode(Mode::Images);
        assert_eq!(d.panel().title, label);
        assert_eq!(enabled(&d.panel(), Id::Main), document == PNG);
        assert!(text(&d.panel()).contains("location"));
    }
    d.accept(vec![item(2, 2, "map.png", PNG)], true);
    d.edit().set_mode(Mode::Choose);
    assert!(enabled(&d.panel(), Id::Optimize));
    assert!(text(&d.panel()).is_empty() || !text(&d.panel()).contains("page"));
    assert_eq!(isolated("مجلد"), "\u{2068}مجلد\u{2069}");
    assert_eq!(copies(1), "1 copy");
    assert_eq!(copies(2), "2 copies");
    assert_eq!(files(0), "0 files");
    assert_eq!(files(1), "1 file");
}
