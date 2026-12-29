//! Keep the commands usable when presentation fails. All fault switches
//! live on this test instance. The user's animation policy stays untouched.
use super::*;

// Deliver an in-memory completion through the real UI handler. This tests
// the gesture and controls only. The worker suites verify actual files.
fn publication(ticket: Ticket) -> Mail {
    Mail::Finished(
        ticket,
        Ok(work::Outcome::Published(Success {
            folder: None,
            path: PathBuf::from(r"C:\Mirelle Test\result.pdf"),
            pages: 9,
            count: 1,
            directory: false,
            compared: false,
            skipped: 0,
        })),
    )
}

#[test]
#[ignore = "requires a disposable interactive Windows desktop"]
fn ux16_b06_saved_follows_current_success_and_keeps_done_available() {
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    app.pet.trial.system_allows = Some(true);
    for (i, reduced) in [false, true, false].into_iter().enumerate() {
        app.prefs.reduced_motion = reduced;
        app.settings(false);
        app.draft.accept(vec![pdf(1, "packet.pdf", 9)], false);
        app.show(Some(Id::Sources));
        pump(&mut app);
        let current = Ticket {
            job: i as u64 + 2,
            revision: app.draft.revision,
        };
        app.working(Job::new(current, false), Task::Process, "Extracting".into());
        app.mail(publication(Ticket {
            job: current.job - 1,
            ..current
        }));
        assert_eq!(app.pet.observed(), (Some(Pose::Work.still()), None));
        assert!(app.success.is_none());
        app.mail(publication(current));
        let snapshot = app.pet.observed();
        assert_eq!(app.panel().section, "Saved");
        assert!(app.paper.focused(Id::Done));
        // A duplicate completion cannot restart the timer or steal focus.
        app.mail(publication(current));
        assert_eq!(app.pet.observed(), snapshot);
        if reduced {
            assert_eq!(snapshot, (Some(Pose::Read.still()), None));
        } else {
            assert_eq!(snapshot.0, Some((Pose::Saved, 0)));
            assert!(snapshot.1.is_some());
        }
        if i == 0 {
            let start = Instant::now();
            let mut seen = vec![snapshot.0.unwrap()];
            while app.pet.observed().1.is_some() {
                assert!(start.elapsed().as_secs() < 5, "Saved timer never settled");
                unsafe {
                    MsgWaitForMultipleObjectsEx(0, null(), 100, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                }
                pump(&mut app);
                let current = app.pet.observed().0.unwrap();
                if seen.last() != Some(&current) {
                    seen.push(current);
                }
                assert!(app.paper.focused(Id::Done));
            }
            assert_eq!(seen.last(), Some(&Pose::Read.still()));
            assert!(
                seen.windows(2)
                    .any(|p| p == [(Pose::Saved, 1), (Pose::Saved, 2)]),
                "Missing drawing 11 to 12 in the completion UI: {seen:?}"
            );
        }
        // The last iteration interrupts the clip from the actual button.
        click(&mut app, Id::Done);
        assert!(app.success.is_none());
        if let Some(stale) = snapshot.1 {
            app.event(Event::Tick(stale));
        }
        assert_eq!(app.pet.observed(), (Some(Pose::Read.still()), None));
    }
}

#[test]
#[ignore = "requires a disposable interactive Windows desktop"]
fn ux16_b06_cancelled_or_failed_jobs_never_play_saved() {
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    app.pet.trial.system_allows = Some(true);
    app.prefs.reduced_motion = false;
    app.settings(false);
    app.draft.accept(vec![pdf(1, "packet.pdf", 9)], false);
    app.show(Some(Id::Sources));
    pump(&mut app);
    let cancelled = Ticket {
        job: 5,
        revision: app.draft.revision,
    };
    let job = Job::new(cancelled, false);
    app.working(job.clone(), Task::Process, "Extracting".into());
    assert!(job.cancel());
    app.mail(publication(cancelled));
    assert!(app.success.is_none() && app.busy.is_none());
    assert_eq!(app.pet.observed(), (Some(Pose::Turn.still()), None));
    assert_eq!(app.notice.as_deref(), Some(Code::Cancelled.message()));

    let failed = Ticket {
        job: 6,
        ..cancelled
    };
    app.working(Job::new(failed, false), Task::Process, "Extracting".into());
    app.mail(Mail::Finished(failed, Err(Code::NoSpace)));
    app.mail(publication(failed));
    pump(&mut app);
    assert_eq!(app.error, Some((Code::NoSpace, None)));
    assert!(app.success.is_none() && app.busy.is_none());
    assert_eq!(app.pet.observed(), (Some(Pose::Attention.still()), None));
    assert_eq!(app.draft.count(), 1);
    click(&mut app, Id::Back);
    assert_eq!(app.pet.observed(), (Some(Pose::Turn.still()), None));
    assert_eq!(app.draft.count(), 1);
}

#[test]
#[ignore = "requires a disposable interactive Windows desktop"]
fn ux16_motion_faults_leave_the_draft_actionable() {
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    app.draft.accept(vec![pdf(1, "packet.pdf", 9)], false);
    app.pet.trial.system_allows = Some(true);
    app.prefs.reduced_motion = false;
    app.settings(false);
    app.show(Some(Id::Sources));
    pump(&mut app);
    app.log.clear();
    app.pet.trial.refuse_timer = true;
    app.pose(Pose::Look, true);
    assert_eq!(app.pet.observed(), (Some(Pose::Read.still()), None));
    assert!(app.log.snapshot().contains("ART"));
    assert!(app.visual_ok);
    assert_ne!(unsafe { IsWindowEnabled(control(&app, Id::Split)) }, 0);

    app.log.clear();
    app.pet.trial.refuse_timer = false;
    app.pose(Pose::Turn, true);
    let id = app.pet.observed().1.unwrap();
    app.pet.trial.refuse_timer = true;
    app.event(Event::Tick(id));
    assert_eq!(app.pet.observed(), (Some(Pose::Read.still()), None));
    assert!(app.log.snapshot().contains("ART"));
    app.event(Event::Tick(id));
    assert_eq!(app.pet.observed(), (Some(Pose::Read.still()), None));
    app.log.clear();
    app.pet.trial.refuse_timer = false;
    app.pose(Pose::Work, false);
    assert_eq!(app.pet.observed(), (Some(Pose::Work.still()), None));
    // Simulate a loss of both entry points. The existing paper must be
    // recoverable even when no new character pixels can be submitted.
    app.show_paper = false;
    app.paper.hide();
    app.tray.live = false;
    app.pet.trial.missing_art = true;
    app.pose(Pose::Turn, true);
    assert!(app.log.snapshot().contains("ART"));
    assert!(!app.visual_ok && app.show_paper);
    assert_eq!(app.pet.observed().1, None);
    assert_ne!(unsafe { IsWindowVisible(app.paper.hwnd) }, 0);
    click(&mut app, Id::Split);
    assert_eq!(app.draft.count(), 1);
    assert_eq!(app.pet.observed().1, None);
    app.pet.trial.missing_art = false;
    app.settings(false);
    app.pose(Pose::Turn, false);
    assert!(app.visual_ok);
    assert_eq!(app.pet.observed(), (Some(Pose::Turn.still()), None));
}

#[test]
#[ignore = "requires a disposable interactive Windows desktop"]
fn ux17_motion_policy_changes_settle_and_never_replay() {
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    for (os_enabled, reduce) in [(false, false), (true, true), (false, true)] {
        app.pet.trial.system_allows = Some(true);
        app.prefs.reduced_motion = false;
        app.settings(false);
        app.pose(Pose::Turn, true);
        let old = app.pet.observed().1.unwrap();
        app.pet.trial.system_allows = Some(os_enabled);
        app.prefs.reduced_motion = reduce;
        app.settings(false);
        app.event(Event::Tick(old));
        assert_eq!(app.pet.observed(), (Some(Pose::Turn.still()), None));
        for pose in [Pose::Look, Pose::Turn, Pose::Saved] {
            app.pose(pose, true);
            assert_eq!(app.pet.observed(), (Some(pose.still()), None));
        }
        app.prefs.reduced_motion = false;
        app.pet.trial.system_allows = Some(true);
        app.settings(false);
        assert_eq!(app.pet.observed(), (Some(Pose::Read.still()), None));
    }
    app.pose(Pose::Saved, true);
    let token = app.pet.observed().1.unwrap();
    app.event(Event::Lock(true));
    assert!(app.pet.observed().1.is_none());
    app.event(Event::Lock(false));
    app.event(Event::Tick(token));
    assert_eq!(app.pet.observed(), (Some(Pose::Read.still()), None));
}

#[cfg(feature = "lab-baselines")]
mod result_window;
