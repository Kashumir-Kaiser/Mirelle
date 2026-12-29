//! D10 matches the UI work around a synthetic batch in both logging modes.
//! The QA ticket drives the normal progress and cancellation handlers.
//! No files are opened and no artificial values enter the user's settings.
use super::*;
use std::io::Write;

#[test]
#[ignore = "requires an interactive test desktop"]
fn d02_detail_choice_during_export_matches_the_checkbox() {
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    app.click(Id::Diagnostics);
    click(&mut app, Id::Detail);
    app.shell_fault(Code::Prefs);
    let reviewed = app.log.freeze();
    assert!(reviewed.as_str().contains("\"event\":\"shell.fault\""));

    // Hold the interval after the preview was approved but before a
    // background writer has reported its result. No file I/O is needed.
    app.exporting = true;
    app.refresh(Some(Id::Detail), true);
    let checked =
        |app: &App| unsafe { SendMessageW(control(app, Id::Detail), BM_GETCHECK, 0, 0) != 0 };
    assert!(checked(&app));
    click(&mut app, Id::Detail);
    assert!(!checked(&app));
    assert_eq!(app.log.detailed(), checked(&app));
    assert!(!app.log.snapshot().contains("\"event\""));
    assert!(reviewed.as_str().contains("\"event\":\"shell.fault\""));
    app.shell_fault(Code::Access);
    click(&mut app, Id::Detail);
    assert!(checked(&app));
    assert_eq!(app.log.detailed(), checked(&app));
    assert!(!app.log.snapshot().contains("\"event\""));
    assert!(!reviewed.as_str().contains("ACCESS"));
    let log = app.log.snapshot();
    app.mail(Mail::Export(Err(Code::Access)));
    pump(&mut app);
    assert_eq!(app.log.snapshot(), log);
    assert!(app.paper.focused(Id::Export));
    click(&mut app, Id::Clear);
    assert!(app.paper.focused(Id::Keep));
    key(&mut app, VK_RETURN);
    assert_eq!(app.log.snapshot(), log);
    click(&mut app, Id::Clear);
    click(&mut app, Id::Main);
    assert!(app.log.detailed());
    assert_eq!(app.log.snapshot().lines().count(), 1);
    assert!(app.paper.focused(Id::Clear));
    click(&mut app, Id::Close);
    assert!(!app.show_paper);
    app.click(Id::Quit);
    assert!(app.exit);
}

fn check_snapshot(app: &App, detailed: bool) -> usize {
    let raw = app.log.snapshot();
    assert!(!raw.contains("CANARY") && !raw.contains("Mirelle Test"));
    assert!(!raw.contains(".pdf") && !raw.contains('\\'));
    let mut lines = raw.lines();
    let header = lines.next().unwrap();
    assert!(header.contains(&format!("\"detailed\":{detailed},\"dropped\":0")));
    let events = lines.collect::<Vec<_>>();
    if !detailed {
        assert!(events.is_empty());
        return 0;
    }
    assert_eq!(events.len(), 42);
    for (i, event) in events.iter().enumerate() {
        let stage = match i {
            0 => "plan.confirm",
            41 => "cancel.end",
            n if n % 2 == 1 => "worker.end",
            _ => "validate.end",
        };
        assert!(event.contains(&format!(
            "\"seq\":{},\"attempt\":{},\"event\":\"{stage}\",\"op\":\"pdf_compress\"",
            i + 1,
            app.attempt
        )));
        assert_eq!(event.contains("\"result\":\"cancelled\""), i >= 40);
        assert_eq!(event.contains("\"code\":\"CANCELLED\""), i >= 40);
    }
    events.len()
}

#[test]
#[ignore = "D10 paired interactive measurements with synthetic file labels"]
fn d10_matched_progress_and_cancel() {
    let dir = PathBuf::from(crate::win::measurement_output("MIRELLE_DIAGNOSTIC_TRIALS"));
    fs::create_dir_all(&dir).unwrap();
    let _ole = dialogs::Apartment::new().unwrap();
    let mut log = File::create_new(dir.join("logging.csv")).unwrap();
    writeln!(
        log,
        "session,pair,order,detail,begin_us,progress_us,cancel_us,restore_us,events"
    )
    .unwrap();
    for session in 1u64..=3 {
        let handles = Windows::open().unwrap();
        let mut app = App::new(&handles, true).unwrap();
        app.draft.accept(
            (1..=20)
                .map(|id| pdf(id, &format!("CANARY-{id}.pdf"), 4))
                .collect(),
            false,
        );
        app.show(Some(Id::Sources));
        pump(&mut app);
        click(&mut app, Id::Compress);
        let mut seed = 40 + session;
        for pair in 0u64..=100 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let first = seed >> 63 == 1;
            for (order, detail) in [first, !first].into_iter().enumerate() {
                app.log.clear();
                app.log.set_detail(detail);
                let ticket = Ticket {
                    job: pair * 2 + order as u64 + 1,
                    revision: app.draft.revision,
                };
                let job = Job::new(ticket, true);
                let start = Instant::now();
                app.working(job.clone(), Task::Process, "Compressing 20 PDFs".into());
                pump(&mut app);
                let begin = start.elapsed().as_micros();
                let start = Instant::now();
                for index in 0..20 {
                    for stage in [Stage::Worker, Stage::Validate] {
                        app.mail(Mail::Progress(Progress {
                            ticket,
                            stage,
                            index,
                            count: 20,
                            elapsed_ms: job.elapsed_ms(),
                        }));
                    }
                }
                pump(&mut app);
                let progress = start.elapsed().as_micros();
                let start = Instant::now();
                click(&mut app, Id::Cancel);
                let cancel = start.elapsed().as_micros();
                assert_eq!(job.phase(), Phase::Cancelled);
                let start = Instant::now();
                app.mail(Mail::Finished(ticket, Err(Code::Cancelled)));
                pump(&mut app);
                let restore = start.elapsed().as_micros();
                assert!(!app.occupied() && app.draft.count() == 20 && app.success.is_none());
                let events = check_snapshot(&app, detail);
                // Opting out must not leave a detailed record to export.
                app.log.set_detail(false);
                assert_eq!(check_snapshot(&app, false), 0);
                writeln!(
                    log,
                    "{session},{pair},{order},{},{begin},{progress},{cancel},{restore},{events}",
                    u8::from(detail)
                )
                .unwrap();
            }
        }
        log.flush().unwrap();
    }
}
