//! Visual and keyboard smoke exercises the production UI with in-memory rows.
//! No real documents, alternate worker policy or mocked system security.
use super::*;
use crate::draft::Item;
use mirelle_core::{Document, Entry};
use std::fs::{self, File};
use std::ptr::null;
use windows_sys::Win32::{Graphics::Gdi::*, UI::Input::KeyboardAndMouse::*};

fn pdf(id: u64, name: &str, pages: u32) -> Item {
    Item::fixture(
        &format!(r"C:\Mirelle Test\{name}"),
        Entry {
            row: id,
            source: id,
            document: Document::Pdf {
                pages,
                tagged: false,
            },
        },
        38936,
    )
}

fn frame(app: &App) -> (RECT, Vec<u8>) {
    let mut r = RECT::default();
    // Copy the front buffer of this test window, with its native descendants.
    let pixels = unsafe {
        let h = app.paper.hwnd;
        assert_ne!(GetClientRect(h, &mut r), 0);
        let (w, hgt) = (r.right, r.bottom);
        let dc = GetDC(h);
        let screen = CreateCompatibleDC(dc);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -hgt,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut ptr = null_mut();
        let bmp = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
        assert!(!ptr.is_null());
        let prev = SelectObject(screen, bmp);
        assert_ne!(BitBlt(screen, 0, 0, w, hgt, dc, 0, 0, SRCCOPY), 0);
        GdiFlush();
        let len = w as usize * hgt as usize * 4;
        let mut data = std::slice::from_raw_parts(ptr.cast::<u8>(), len).to_vec();
        // Source DC clipping does not apply to BitBlt. Use the window's
        // native region as an alpha mask to exclude old pixels beyond its tail.
        let shape = CreateRectRgn(0, 0, 0, 0);
        assert_ne!(GetWindowRgn(h, shape), 0);
        FillRect(screen, &r, GetStockObject(BLACK_BRUSH) as HBRUSH);
        FillRgn(screen, shape, GetStockObject(WHITE_BRUSH) as HBRUSH);
        GdiFlush();
        let alpha = std::slice::from_raw_parts(ptr.cast::<u8>(), len);
        for (p, a) in data
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(alpha.as_chunks::<4>().0)
        {
            if a[0] == 0 {
                p.fill(0);
            } else {
                p.swap(0, 2);
                p[3] = 255;
            }
        }
        DeleteObject(shape);
        SelectObject(screen, prev);
        DeleteObject(bmp);
        DeleteDC(screen);
        ReleaseDC(h, dc);
        data
    };
    (r, pixels)
}

fn capture(app: &App, name: &str) {
    let Some(folder) = std::env::var_os("MIRELLE_UI_CAPTURES").map(PathBuf::from) else {
        return;
    };
    fs::create_dir_all(&folder).unwrap();
    let (r, pixels) = frame(app);
    let mut encoder = png::Encoder::new(
        File::create(folder.join(format!("{name}.png"))).unwrap(),
        r.right as _,
        r.bottom as _,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
}

fn verify_scroll(app: &App) {
    // A move must not copy old sibling pixels into a newly exposed row.
    // Compare the actual view before and after an independent complete paint.
    // Allow minor focus cues and theme transitions on native controls.
    let (_, before) = frame(app);
    unsafe {
        assert_ne!(
            RedrawWindow(
                app.paper.hwnd,
                null(),
                null_mut(),
                RDW_ALLCHILDREN | RDW_UPDATENOW | RDW_INVALIDATE | RDW_ERASE,
            ),
            0
        );
    }
    let (_, after) = frame(app);
    assert_eq!(before.len(), after.len());
    let different = before
        .as_chunks::<4>()
        .0
        .iter()
        .zip(after.as_chunks::<4>().0)
        .filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 24))
        .count();
    assert!(
        different <= before.len() / 800,
        "{different} stale pixels after scrolling"
    );
}

fn pump(app: &mut App) {
    use crate::win::trace::edits::{Queue, queued};
    let mut msg = MSG::default();
    for _ in 0..200 {
        let available = unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) };
        queued(Queue::Poll);
        if available == 0 {
            break;
        }
        if !app.paper.key(&msg) {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        queued(Queue::Dispatch);
        while let Some(e) = super::super::pop() {
            app.event(e);
        }
        queued(Queue::Event);
    }
    while let Some(e) = super::super::pop() {
        app.event(e);
    }
    queued(Queue::Event);
}

fn control(app: &App, id: Id) -> HWND {
    let mut h = unsafe { GetDlgItem(app.paper.hwnd, id as i32) };
    if h.is_null() {
        let body = unsafe { GetWindow(app.paper.hwnd, GW_CHILD) };
        // The body is the single child with the window's class.
        let mut current = body;
        while !current.is_null() {
            h = unsafe { GetDlgItem(current, id as i32) };
            if !h.is_null() {
                break;
            }
            current = unsafe { GetWindow(current, GW_HWNDNEXT) };
        }
    }
    assert!(!h.is_null(), "No such control {id:?}");
    h
}
fn click(app: &mut App, id: Id) {
    let h = control(app, id);
    assert_ne!(unsafe { IsWindowEnabled(h) }, 0, "Disabled {id:?}");
    unsafe {
        SendMessageW(h, BM_CLICK, 0, 0);
    }
    pump(app);
}
fn press_key(app: &App, key: u16) {
    let msg = MSG {
        hwnd: unsafe { GetFocus() },
        message: WM_KEYDOWN,
        wParam: key as usize,
        ..Default::default()
    };
    assert!(app.paper.key(&msg));
}
fn key(app: &mut App, key: u16) {
    press_key(app, key);
    pump(app);
}

#[test]
#[ignore = "requires a disposable interactive Windows desktop"]
fn walk_native_controls() {
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    app.draft.accept(
        vec![
            pdf(1, "appendix.pdf", 2),
            pdf(2, "report.pdf", 6),
            pdf(3, "cover.pdf", 1),
        ],
        false,
    );
    app.show(Some(Id::Sources));
    pump(&mut app);
    capture(&app, "01-choose");
    click(&mut app, Id::Merge);
    app.select(Id::Sources, 2);
    click(&mut app, Id::Up);
    click(&mut app, Id::Up);
    app.select(Id::Sources, 1);
    click(&mut app, Id::Down);
    assert_eq!(app.draft.active().interval(1), Some((2, 7)));
    assert_eq!(app.draft.active().interval(2), Some((8, 9)));
    capture(&app, "02-merge");
    click(&mut app, Id::Discard);
    capture(&app, "03-cancel");
    key(&mut app, VK_ESCAPE);
    assert_eq!(app.draft.count(), 3);
    app.draft.accept(vec![pdf(4, "packet.pdf", 9)], false);
    app.show(Some(Id::Sources));
    pump(&mut app);
    click(&mut app, Id::Split);
    for value in ["7", "1"] {
        let edit = control(&app, Id::Cut);
        unsafe {
            SetWindowTextW(edit, wide(value).as_ptr());
            SetFocus(edit);
        }
        pump(&mut app);
        assert_eq!(edit, control(&app, Id::Cut));
        key(&mut app, VK_RETURN);
    }
    assert_eq!(app.draft.active().cuts, [1, 7]);
    capture(&app, "04-split");
    click(&mut app, Id::Back);
    click(&mut app, Id::Extract);
    let edit = control(&app, Id::Range);
    unsafe {
        SetWindowTextW(edit, w!("3,1-3"));
        SetFocus(edit);
    }
    pump(&mut app);
    key(&mut app, VK_RETURN);
    assert_eq!(unsafe { IsWindowEnabled(control(&app, Id::Main)) }, 0);
    capture(&app, "05-extract");
    click(&mut app, Id::Repeat);
    assert_ne!(unsafe { IsWindowEnabled(control(&app, Id::Main)) }, 0);
    click(&mut app, Id::Back);
    click(&mut app, Id::Compress);
    click(&mut app, Id::PdfLossy);
    capture(&app, "06-compression");
    app.draft.accept(
        vec![
            Item::fixture(
                r"C:\Tests\lighthouse.jpg",
                Entry {
                    row: 8,
                    source: 8,
                    document: Document::Jpeg {
                        width: 800,
                        height: 600,
                        orientation: 6,
                    },
                },
                347900,
            ),
            Item::fixture(
                r"C:\Tests\ribbon.png",
                Entry {
                    row: 9,
                    source: 9,
                    document: Document::Png {
                        width: 100,
                        height: 70,
                    },
                },
                5109,
            ),
        ],
        true,
    );
    app.show(Some(Id::Images));
    pump(&mut app);
    click(&mut app, Id::Images);
    click(&mut app, Id::Optimize);
    assert_eq!(app.draft.group, Group::Images);
    capture(&app, "07-images");
    click(&mut app, Id::Consent);
    assert!(app.draft.active().ready().is_ok());
    capture(&app, "07b-consent");
    verify_scroll(&app);
    app.draft.retire();
    app.restore();
    assert_eq!(app.draft.active().mode, Mode::Compress);
    app.present_error(Code::Changed, Some(r"C:\Tests\packet.pdf".into()));
    capture(&app, "08-error");
    app.error = None;
    app.success = Some(Success {
        folder: None,
        path: r"C:\Tests\out\packet.pdf".into(),
        pages: 9,
        count: 1,
        directory: false,
        compared: false,
        skipped: 0,
    });
    app.refresh(Some(Id::Done), true);
    capture(&app, "09-saved");
    click(&mut app, Id::Done);
    assert_eq!(app.draft.count(), 0);
    app.click(Id::Diagnostics);
    click(&mut app, Id::Detail);
    capture(&app, "10-diagnostics");
    assert!(app.log.detailed());
    click(&mut app, Id::Clear);
    click(&mut app, Id::Main);
    assert!(!app.log.snapshot().contains("SOURCE_CHANGED"));
    click(&mut app, Id::Close);
    assert!(!app.show_paper);
    app.click(Id::Quit);
    assert!(app.exit);
}

mod animation;
mod comparison;
mod drops;
mod logging;
mod ranges;
mod reorder;
mod scale;
mod settled;
mod stress;

#[test]
#[ignore = "Requires a disposable interactive desktop"]
fn f07_e08_stale_events_lock_and_shell_recovery() {
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    app.draft.accept(vec![pdf(1, "packet.pdf", 9)], false);
    app.show(Some(Id::Sources));
    pump(&mut app);
    let current = Ticket {
        job: 12,
        revision: app.draft.revision,
    };
    let stale = Ticket { job: 11, ..current };
    let current_job = Job::new(current, true);
    app.working(current_job.clone(), Task::Process, "Comparing".into());
    let state = app.panel();
    let prior = app.log.snapshot();
    for old in [
        stale,
        Ticket {
            revision: current.revision - 1,
            ..current
        },
    ] {
        app.mail(Mail::Progress(Progress {
            ticket: old,
            stage: Stage::Worker,
            index: 0,
            count: 1,
            elapsed_ms: 50,
        }));
        app.mail(Mail::Finishing(old));
        app.mail(Mail::Finished(old, Err(Code::Codec)));
        app.mail(Mail::Finished(
            old,
            Ok(work::Outcome::Published(Success {
                folder: None,
                path: PathBuf::from(r"C:\Tests\late.pdf"),
                pages: 9,
                count: 1,
                directory: false,
                compared: false,
                skipped: 0,
            })),
        ));
        assert!(
            app.success.is_none()
                && app.error.is_none()
                && app.busy.as_ref().unwrap().progress.is_none()
        );
        assert_eq!(app.panel(), state);
        assert_eq!(app.log.snapshot(), prior);
    }
    app.event(Event::Drop(Err(Code::Unsupported)));
    assert_eq!(app.panel(), state);
    app.event(Event::Lock(true));
    assert!(app.asleep() && !app.accepts_drop());
    assert_eq!(unsafe { IsWindowVisible(app.paper.hwnd) }, 0);
    assert_eq!(unsafe { IsWindowVisible(handles.pet) }, 0);
    app.event(Event::TrayCreated);
    app.event(Event::Suspend(true));
    app.event(Event::Lock(false));
    assert!(app.asleep());
    app.event(Event::Suspend(false));
    assert!(!app.asleep());
    assert_eq!(app.busy.as_ref().unwrap().job.ticket(), current);
    assert!(current_job.cancel());
    app.mail(Mail::Finished(current, Err(Code::Cancelled)));
    assert!(app.busy.is_none() && app.pending.is_none() && app.success.is_none());
    assert_eq!(app.draft.count(), 1);
    app.event(Event::Lock(true));
    app.event(Event::Drop(Err(Code::Unsupported)));
    assert!(app.error.is_none() && app.pending.is_none());
    app.event(Event::Lock(false));
    app.event(Event::TrayCreated);
    assert_ne!(unsafe { IsWindowVisible(handles.pet) }, 0);
    app.click(Id::Show);
    assert!(app.hidden && !app.show_paper && !app.accepts_drop());
    app.click(Id::Return);
    assert!(app.show_paper && app.hidden);
    app.click(Id::Show);
    assert!(!app.hidden && app.show_paper);
    app.click(Id::Quit);
    app.click(Id::Keep);
    assert!(!app.exit);
    app.click(Id::Quit);
    app.click(Id::Main);
    assert!(app.exit);
}
