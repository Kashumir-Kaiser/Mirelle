//! Screen behavior with deliberately distinct, in-memory color swatches.
//! Actual preview pixels and approved file bytes are checked by the worker tests.
use super::*;

fn setup(app: &mut App) {
    let inputs = (1..=20)
        .map(|id| {
            Item::fixture(
                &format!(r"C:\Mirelle Test\swatch-{id:02}.jpg"),
                Entry {
                    row: id,
                    source: id,
                    document: Document::Jpeg {
                        width: 2048,
                        height: 1536,
                        orientation: 6,
                    },
                },
                527622,
            )
        })
        .collect();
    app.draft.accept(inputs, false);
    app.show(None);
    pump(app);
    click(app, Id::Optimize);
    click(app, Id::Consent);
    app.compare = Some(ComparisonScreen {
        rows: (1..=20)
            .map(|id| Comparison {
                name: format!("swatch-{id:02}-compressed.jpg"),
                before: 527622,
                after: if id == 10 { 552622 } else { 347012 },
                skipped: id == 10,
            })
            .collect(),
        destination: r"C:\Tests\out\Mirelle copies".into(),
        selected: 0,
        view: None,
        pixels: None,
        warning: None,
        narrow: false,
        after: false,
    });
    app.show(Some(Id::CompareList));
    pump(app);
}

fn swatches(view: Viewport) -> Preview {
    let crop = view.crop;
    let (w, h) = (crop.out_width, crop.out_height);
    let mut pixels = Vec::with_capacity((w * h * 8) as usize);
    // BGRA. The last swatch changes between panes.
    for side in 0..2 {
        for y in 0..h {
            for x in 0..w {
                let column = (x * 6 / w) as usize;
                let mut color = [
                    [136, 84, 36],
                    [176, 137, 49],
                    [191, 185, 101],
                    [144, 207, 248],
                    [97, 147, 226],
                    [104, 79, 201],
                ][column];
                if side == 1 && column == 5 {
                    color = [100, 74, 197];
                }
                if y * 2 >= h {
                    for channel in &mut color {
                        *channel = (*channel as u16 * 2 / 3) as u8;
                    }
                }
                pixels.extend(color);
                pixels.push(255);
            }
        }
    }
    Preview { crop, pixels }
}

fn show_ready(app: &mut App, view: Viewport) {
    let c = app.compare.as_mut().unwrap();
    c.view = Some(view);
    assert!(c.receive(c.selected, view, Ok(swatches(view))));
    app.refresh(Some(Id::Image), true);
    pump(app);
}

fn visible_colors(app: &App) -> (usize, usize) {
    let (_, data) = frame(app);
    let count = |color: [u8; 4]| {
        data.as_chunks::<4>()
            .0
            .iter()
            .filter(|p| **p == color)
            .count()
    };
    (count([201, 79, 104, 255]), count([197, 74, 100, 255]))
}

#[test]
#[ignore = "B13 on a disposable interactive desktop"]
fn b13_ux08_latest_selection_zoom_and_paired_pixels() {
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    setup(&mut app);
    let doc = app.draft.active().items[0].doc();
    let (w, h) = app.paper.preview_size(false);
    let fit = Viewport::new(doc, w, h).unwrap();
    let active = Job::new(
        Ticket {
            job: 7,
            revision: app.draft.revision,
        },
        true,
    );
    app.compare.as_mut().unwrap().view = Some(fit);
    app.working(active, Task::Preview, "Loading preview…".into());
    pump(&mut app);
    let list = control(&app, Id::CompareList);
    assert_eq!(unsafe { GetFocus() }, list);
    for i in 1..20 {
        // Use the actual control notification path, as a user holding Down would.
        unsafe {
            SendMessageW(list, WM_KEYDOWN, VK_DOWN as usize, 0);
        }
        pump(&mut app);
        let c = app.compare.as_ref().unwrap();
        assert_eq!(c.selected, i);
        assert_eq!(
            unsafe { SendMessageW(list, LB_GETCURSEL, 0, 0) },
            i as isize
        );
        assert!(c.view.is_none() && c.pixels.is_none() && c.warning.is_none());
        assert!(app.busy.is_some());
        assert!(app.panel().footer.iter().all(|b| b.id != Id::Save));
    }
    app.busy = None;
    let c = app.compare.as_mut().unwrap();
    assert!(!c.receive(0, fit, Ok(swatches(fit))));
    assert!(!c.receive(0, fit, Err(Code::Codec)));
    assert!(c.pixels.is_none() && c.warning.is_none());
    c.view = Some(fit);
    let actual = fit.change(doc, Change::Actual).unwrap();
    assert!(c.receive(19, fit, Ok(swatches(actual))));
    assert!(c.pixels.is_none() && c.warning == Some(Code::Invalid));
    app.refresh(Some(Id::Fit), true);
    pump(&mut app);
    assert_ne!(unsafe { IsWindowEnabled(control(&app, Id::Fit)) }, 0);
    click(&mut app, Id::Fit);
    assert!(app.compare.as_ref().unwrap().warning.is_none());

    show_ready(&mut app, fit);
    capture(&app, "12-paired");
    let (left, right) = visible_colors(&app);
    assert!(
        left > 100 && left == right,
        "{left} and {right} reference pixels"
    );
    verify_scroll(&app);
    key(&mut app, VK_ADD);
    let larger = app.compare.as_ref().unwrap().view.unwrap();
    assert!(larger.scale > fit.scale);
    assert!(app.compare.as_ref().unwrap().pixels.is_none());
    show_ready(&mut app, actual);
    key(&mut app, VK_RIGHT);
    let moved = app.compare.as_ref().unwrap().view.unwrap();
    assert!(moved.crop.x > actual.crop.x && moved.crop.y == actual.crop.y);
    assert!(
        !app.compare
            .as_mut()
            .unwrap()
            .receive(19, actual, Ok(swatches(actual)))
    );
    app.compare.as_mut().unwrap().narrow = true;
    show_ready(&mut app, moved);
    let (before, hidden) = visible_colors(&app);
    assert!(before > 100 && hidden == 0);
    click(&mut app, Id::SelectAfter);
    app.refresh(Some(Id::Image), true);
    pump(&mut app);
    let (hidden, after) = visible_colors(&app);
    assert_eq!((hidden, after), (0, before));
    assert_eq!(app.compare.as_ref().unwrap().view.unwrap(), moved);
    capture(&app, "13-after");
    app.select(Id::CompareList, 9);
    pump(&mut app);
    assert!(app.compare.as_ref().unwrap().pixels.is_none());
    assert_eq!(visible_colors(&app), (0, 0));
    capture(&app, "14-skipped");
    app.compare = None;
    app.draft.accept(vec![], false);
    app.restore();
    app.click(Id::Quit);
    assert!(app.exit);
}
