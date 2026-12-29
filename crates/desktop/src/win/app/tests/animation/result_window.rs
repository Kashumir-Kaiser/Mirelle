//! Synthetic completions delivered to the real Saved window during a screen recording.
//! This module exists only in lab test executables. No file is published.
use super::*;
use std::io::Write;
use std::time::Duration;

fn hold(app: &mut App, millis: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(millis) {
        unsafe {
            MsgWaitForMultipleObjectsEx(0, null(), 10, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
        pump(app);
    }
}

fn handshake(app: &mut App, root: &Path, send: &str, wait: &str) {
    File::create_new(root.join(send)).unwrap();
    let start = Instant::now();
    while !root.join(wait).is_file() {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "No acknowledgement for {send}"
        );
        hold(app, 10);
    }
}

#[test]
#[ignore = "Use scripts/qa/result_window.py on its disposable desktop"]
fn b06_saved_result_window() {
    let root = PathBuf::from(crate::win::measurement_output("MIRELLE_RESULT_WINDOW"));
    assert_eq!(
        std::env::var("MIRELLE_DISPOSABLE_DESKTOP").as_deref(),
        Ok("1")
    );
    let count: u32 = fs::read_to_string(root.join("count.txt"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!((1..=101).contains(&count));
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    app.pet.trial.system_allows = Some(true);
    app.prefs.reduced_motion = false;
    app.settings(false);
    let dpi = unsafe { GetDpiForSystem() };
    let mut out = File::create_new(root.join("result.csv")).unwrap();
    writeln!(out, "dpi,play,job,revision,frame,elapsed_us,focus_checks").unwrap();
    hold(&mut app, 350);
    assert_eq!(app.pet.observed(), (Some(Pose::Read.still()), None));
    handshake(&mut app, &root, "waiting", "begin");
    for play in 0..count {
        app.draft
            .accept(vec![pdf(play as u64 + 1, "packet.pdf", 9)], false);
        app.show(Some(Id::Sources));
        pump(&mut app);
        let current = Ticket {
            job: play as u64 + 2,
            revision: app.draft.revision,
        };
        app.working(Job::new(current, false), Task::Process, "Extracting".into());
        // Hold the working pose for a fixed time, independent of the observers.
        hold(&mut app, 130);
        app.mail(publication(Ticket {
            job: current.job - 1,
            ..current
        }));
        assert_eq!(app.pet.observed(), (Some(Pose::Work.still()), None));
        assert!(app.success.is_none());
        let start = Instant::now();
        app.mail(publication(current));
        let first = app.pet.observed();
        assert_eq!(app.panel().section, "Saved");
        assert_eq!(first.0, Some((Pose::Saved, 0)));
        assert!(first.1.is_some());
        assert!(app.paper.focused(Id::Done));
        app.mail(publication(current));
        assert_eq!(app.pet.observed(), first);
        let mut frames = Vec::new();
        let mut checks = 0;
        loop {
            let (drawing, timer) = app.pet.observed();
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "Saved did not settle"
            );
            assert!(app.paper.focused(Id::Done));
            let done = control(&app, Id::Done);
            assert_ne!(unsafe { IsWindowEnabled(done) }, 0);
            assert_ne!(unsafe { IsWindowVisible(done) }, 0);
            checks += 1;
            let frame = match drawing {
                Some((Pose::Saved, n @ 0..=6)) => n + 10,
                Some((Pose::Read, 0)) => 0,
                other => panic!("Unexpected result frame {other:?}"),
            };
            if frames.last().map(|(n, _, _)| *n) != Some(frame) {
                frames.push((frame, start.elapsed().as_micros(), checks));
            }
            if timer.is_none() {
                break;
            }
            unsafe {
                MsgWaitForMultipleObjectsEx(0, null(), 100, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
            pump(&mut app);
        }
        click(&mut app, Id::Done);
        assert!(app.success.is_none());
        app.event(Event::Tick(first.1.unwrap()));
        assert_eq!(app.pet.observed(), (Some(Pose::Read.still()), None));
        for (frame, elapsed, focused) in frames {
            writeln!(
                out,
                "{dpi},{play},{},{},{frame},{elapsed},{focused}",
                current.job, current.revision
            )
            .unwrap();
        }
        out.flush().unwrap();
    }
    // Leave the final Read pose on screen until both independent controls exit.
    hold(&mut app, 200);
    handshake(&mut app, &root, "complete", "release");
}
