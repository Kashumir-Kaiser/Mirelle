//! B04 measures the COM and window-message path with synthetic file offers.
//! Cancellation before the broker is ready is useful under Wine. The native
//! developer lane also waits for real, freshly inspected page counts.
use super::*;
use std::{io::Write, time::Duration};

const FILES: [&str; 3] = ["appendix.pdf", "report.pdf", "cover.pdf"];

fn deliver(app: &mut App, paths: &[PathBuf]) -> (Instant, u128) {
    assert!(app.accepts_drop() && !app.show_paper);
    app.sync_drop();
    let names: Vec<_> = paths.iter().map(|p| p.to_str().unwrap()).collect();
    let start = dialogs::tests::offer_files(&names, || pump(app));
    let mut delivered = 0;
    while let Some(event) = super::super::super::pop() {
        if matches!(event, Event::Drop(_)) {
            delivered += 1;
        }
        app.event(event);
    }
    pump(app);
    let cancel = control(app, Id::Cancel);
    // The production paper synchronously invalidates and updates its HWNDs.
    // A round trip to the real button is the software end marker. This
    // measures no external screen capture and makes no claim about scanout.
    unsafe {
        assert_ne!(IsWindowVisible(cancel), 0);
        assert_ne!(IsWindowEnabled(cancel), 0);
        assert!(SendMessageW(cancel, WM_GETTEXTLENGTH, 0, 0) > 0);
    }
    let ready = start.elapsed().as_micros();
    assert_eq!(delivered, 1);
    assert!(app.show_paper && app.occupied() && !app.accepts_drop());
    assert_eq!(app.pending.as_ref().unwrap().paths, paths);
    (start, ready)
}

fn await_counts(app: &mut App, paths: &[PathBuf], start: Instant) -> u128 {
    while app.occupied() {
        assert!(start.elapsed() < Duration::from_secs(65));
        pump(app);
        while let Ok(mail) = app.receive.try_recv() {
            app.mail(mail);
        }
        if app.occupied() {
            // The worker posts WAKE after each send. A timeout bounds
            // the wait if a wakeup is lost during an exceptional exit.
            assert_ne!(
                unsafe {
                    MsgWaitForMultipleObjectsEx(0, null(), 1000, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
                },
                WAIT_FAILED
            );
        }
    }
    let list = control(app, Id::Sources);
    assert_eq!(unsafe { SendMessageW(list, LB_GETCOUNT, 0, 0) }, 3);
    let counts = start.elapsed().as_micros();
    assert!(app.pending.is_none() && app.selection.is_none() && app.error.is_none());
    assert_eq!(app.draft.count(), 3);
    for (index, expected) in [2, 6, 1].into_iter().enumerate() {
        let item = &app.draft.active().items[index];
        assert_eq!(item.path, paths[index]);
        assert_eq!(item.entry.document.page_count(), expected);
        let n = unsafe { SendMessageW(list, LB_GETTEXTLEN, index, 0) };
        assert!((1..1024).contains(&n));
        let mut text = vec![0u16; n as usize + 1];
        assert_eq!(
            unsafe { SendMessageW(list, LB_GETTEXT, index, text.as_mut_ptr() as isize) },
            n
        );
        let label = String::from_utf16(&text[..n as usize]).unwrap();
        assert!(label.contains(FILES[index]));
        assert!(label.contains(&format!("{expected} page")));
    }
    click(app, Id::Discard);
    click(app, Id::Main);
    counts
}

#[test]
#[ignore = "B04 synthetic file drop sessions on a disposable desktop"]
fn b04_drop_to_responsive_cancel_and_native_counts() {
    let dir = PathBuf::from(crate::win::measurement_output("MIRELLE_DROP_TEST"));
    let native = std::env::var_os("MIRELLE_UI_NATIVE").is_some();
    let fixture = if native {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("tests/fixtures/reference")
    } else {
        PathBuf::from(r"C:\Mirelle Test")
    };
    let paths = FILES.map(|name| fixture.join(name));
    let _ole = dialogs::Apartment::new().unwrap();
    fs::create_dir_all(&dir).unwrap();
    let mut csv = File::create_new(dir.join("drops.csv")).unwrap();
    writeln!(csv, "session,iteration,mode,cancel_button_us,counts_us").unwrap();
    for session in 1..=3 {
        let handles = Windows::open().unwrap();
        let _registration = dialogs::Registration::new(handles.pet).unwrap();
        let mut app = App::new(&handles, true).unwrap();
        let mode = if native {
            // Cargo's test executable is in a hashed build subdirectory.
            // Use the exact developer release and a separate, empty cache.
            if app.broker.is_none() {
                let initial = app.receive.recv_timeout(Duration::from_secs(60)).unwrap();
                assert!(matches!(initial, Mail::Boot(_)));
                drop(initial);
            }
            let release = PathBuf::from(std::env::var_os("MIRELLE_STARTUP_EXE").unwrap());
            let installed = release.parent().unwrap();
            let cache = dir.join(format!("session-{session}"));
            let broker = Broker::open(
                &cache,
                &installed.join("mirelle-worker.exe"),
                &[dir.clone(), installed.to_owned()],
            )
            .unwrap();
            app.mail(Mail::Boot(Ok(broker)));
            "native"
        } else {
            // Deliberately leave the actual boot message pending. Cancel
            // every offer before any file access. No Wine broker substitute.
            app.broker = None;
            "awaiting-storage"
        };
        pump(&mut app);
        let mut responses = Vec::new();
        let mut counts = Vec::new();
        for i in 0..=100 {
            let (start, ready) = deliver(&mut app, &paths);
            if i == 0 && session == 1 {
                capture(&app, "15-drop");
            }
            let elapsed = if native {
                let time = await_counts(&mut app, &paths, start);
                if i != 0 {
                    counts.push(time);
                }
                time.to_string()
            } else {
                assert!(app.awaiting && app.busy.is_none());
                click(&mut app, Id::Cancel);
                String::new()
            };
            pump(&mut app);
            assert!(app.pending.is_none() && app.accepts_drop() && !app.show_paper);
            assert_eq!(app.draft.count(), 0);
            if i != 0 {
                writeln!(csv, "{session},{i},{mode},{ready},{elapsed}").unwrap();
                responses.push(ready);
            }
        }
        if !native && let Ok(mail) = app.receive.recv_timeout(Duration::from_secs(5)) {
            app.mail(mail);
            assert!(!app.occupied() && app.pending.is_none() && app.draft.count() == 0);
        }
        responses.sort_unstable();
        println!(
            "B04 {mode} session {session} Cancel p95 {} us, max {} us",
            responses[94], responses[99]
        );
        if native {
            counts.sort_unstable();
            assert_eq!(counts.len(), 100);
            println!(
                "B04 session {session} counts p95 {} us, max {} us",
                counts[94], counts[99]
            );
            assert!(responses[94] < 100_000 && counts[94] <= 1_000_000);
        }
        app.click(Id::Quit);
        assert!(app.exit);
    }
}
