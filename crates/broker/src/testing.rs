//! Deterministic transport and I/O fault points. Compiled only into the broker's
//! own test process. All application and worker integration tests use the real
//! transport and codecs, including in debug builds.
use super::{Broker, Job, Review, Row, job::Budget, selection_size};
use mirelle_core::{
    Action, Approval, Code, Document, Format, PATH_UNITS, ROWS, Result, SELECTION_BYTES,
    state::Phase,
};
use mirelle_wire::{self as wire, Command, Outcome, Reply, Task};
use std::{
    cell::Cell,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Reserve,
    Write,
    Inspect,
    Create,
    Validate,
    Rename,
}
thread_local! {
    static FAIL: Cell<Option<(Step,usize,Code)>> = const { Cell::new(None) };
}
fn inject(step: Step, occurrence: usize, code: Code) {
    assert!(occurrence > 0);
    FAIL.with(|f| assert!(f.replace(Some((step, occurrence, code))).is_none()));
}
pub(super) fn checkpoint(s: Step) -> Result<()> {
    FAIL.with(|f| {
        let Some((step, n, code)) = f.get() else {
            return Ok(());
        };
        if s != step {
            return Ok(());
        }
        if n > 1 {
            f.set(Some((step, n - 1, code)));
            return Ok(());
        }
        f.set(None);
        Err(if code == Code::NoSpace {
            io::Error::from(io::ErrorKind::StorageFull).into()
        } else {
            code
        })
    })
}

// Put the stub on the far side of serialization and before response acceptance.
// A stage/session/permission error still takes the production cleanup path.
pub(super) fn launch(
    _: &Path,
    root: &Path,
    budget: &Budget<'_>,
    _: Duration,
    _: u64,
) -> Result<()> {
    budget.check()?;
    let cmd: Command = wire::decode(File::open(root.join(wire::REQUEST))?)?;
    cmd.verify()?;
    let outcome = match cmd.task {
        Task::Inspect(Format::Pdf) => {
            checkpoint(Step::Inspect)?;
            Outcome::Inspected(Document::Pdf {
                pages: 3,
                tagged: false,
            })
        }
        Task::Create { .. } => {
            checkpoint(Step::Create)?;
            fs::write(
                root.join(wire::candidate(Format::Pdf, true)),
                b"fixture result",
            )?;
            Outcome::Created
        }
        Task::Validate { .. } => {
            checkpoint(Step::Validate)?;
            assert_eq!(
                fs::read(root.join(wire::candidate(Format::Pdf, false)))?,
                b"fixture result"
            );
            Outcome::Verified
        }
        _ => panic!("unexpected command in the fault harness"),
    };
    wire::encode(
        File::create_new(root.join(wire::RESPONSE))?,
        &Reply {
            stamp: cmd.stamp,
            outcome,
        },
    )
}

struct Lab {
    broker: Broker,
    src: [PathBuf; 2],
    root: tempfile::TempDir,
}
impl Lab {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let broker = Broker::open(
            &root.path().join("cache"),
            &root.path().join("unused.exe"),
            &[],
        )
        .unwrap();
        let src = ["A.pdf", "B.pdf"].map(|n| {
            let p = root.path().join(n);
            fs::write(&p, n).unwrap();
            p
        });
        Self { broker, src, root }
    }
    fn inspect(&self) -> Result<Vec<Row>> {
        self.broker
            .inspect(&self.broker.job(1, false), &[], &self.src, |_| {})
            .map(|i| i.accepted)
    }
    fn prepare(&self, rows: &[Row], job: &Job, action: &Action, target: &Path) -> Result<Review> {
        self.broker
            .prepare(job, rows, action, Approval::default(), target, |_| {})
    }
    fn idle(&self) {
        FAIL.with(|f| assert!(f.get().is_none()));
        assert!(!self.broker.cleanup_pending());
        let root = self.root.path().join("cache");
        let sessions = fs::read_dir(root).unwrap().collect::<Vec<_>>();
        assert_eq!(sessions.len(), 1);
        let session = sessions[0].as_ref().unwrap().path();
        let files: Vec<_> = fs::read_dir(session)
            .unwrap()
            .map(|f| f.unwrap().file_name())
            .collect();
        assert_eq!(files, ["lease"]);
        for p in &self.src {
            assert_eq!(
                fs::read_to_string(p).unwrap(),
                p.file_name().unwrap().to_str().unwrap()
            );
        }
    }
    fn recover(&self) {
        self.idle();
        let retry = self.root.path().join("retry.pdf");
        let rows = self.inspect().unwrap();
        let mut review = self
            .prepare(&rows, &self.broker.job(2, false), &Action::Merge, &retry)
            .unwrap();
        assert_eq!(review.publish().unwrap(), retry);
        assert_eq!(fs::read(&retry).unwrap(), b"fixture result");
        drop(review);
        drop(rows);
        fs::remove_file(retry).unwrap();
        self.idle();
    }
}

#[test]
fn u09_utf16_selection_budget_includes_terminators_and_repeats() {
    let short = PathBuf::from("🗃.pdf");
    assert_eq!(selection_size(&[], 0), Err(Code::TooMany));
    assert!(selection_size(&vec![short.clone(); ROWS], 0).is_ok());
    assert_eq!(
        selection_size(std::slice::from_ref(&short), ROWS),
        Err(Code::TooMany)
    );
    assert_eq!(selection_size(&[short], usize::MAX), Err(Code::TooMany));
    let path = PathBuf::from("𐐷".repeat((PATH_UNITS - 1) / 2));
    assert_eq!(selection_size(std::slice::from_ref(&path), 0), Ok(()));
    let mut over = path.clone();
    over.as_mut_os_string().push("1");
    assert_eq!(selection_size(&[over], 0), Err(Code::Limit));
    let mut names = vec![path; SELECTION_BYTES / (PATH_UNITS * 2)];
    let left = SELECTION_BYTES / 2 - names.len() * PATH_UNITS;
    names.push("a".repeat(left - 1).into());
    assert!(selection_size(&names, 0).is_ok());
    names.last_mut().unwrap().as_mut_os_string().push("b");
    assert_eq!(selection_size(&names, 0), Err(Code::Limit));
}

#[test]
fn f01_f02_f03_f09_f10_no_partial_result_then_reuse_broker() {
    let lab = Lab::new();
    for (point, code) in [
        (Step::Reserve, Code::NoSpace),
        (Step::Write, Code::NoSpace),
        (Step::Inspect, Code::Worker),
        (Step::Inspect, Code::Timeout),
        (Step::Inspect, Code::Isolation),
    ] {
        inject(point, 1, code);
        assert_eq!(lab.inspect().err(), Some(code));
        lab.recover();
    }
    for (point, code) in [
        (Step::Create, Code::NoSpace),
        (Step::Validate, Code::NoSpace),
        (Step::Create, Code::Worker),
        (Step::Validate, Code::Worker),
        (Step::Create, Code::Timeout),
        (Step::Validate, Code::Timeout),
        (Step::Create, Code::Isolation),
        (Step::Validate, Code::Isolation),
        (Step::Validate, Code::Invalid),
        (Step::Validate, Code::Protocol),
        (Step::Rename, Code::NoSpace),
        (Step::Rename, Code::Access),
    ] {
        let rows = lab.inspect().unwrap();
        let target = lab.root.path().join("all three");
        let job = lab.broker.job(5, false);
        inject(point, if point == Step::Rename { 1 } else { 2 }, code);
        let result = lab
            .prepare(&rows[..1], &job, &Action::Split(vec![1, 2]), &target)
            .and_then(|mut r| r.publish());
        assert_eq!(result, Err(code));
        assert!(!target.exists());
        if point == Step::Rename {
            assert_eq!(job.phase(), Phase::Failed);
        } else {
            assert_eq!(job.row(), Some(0));
        }
        drop(rows);
        lab.recover();
    }
}

#[test]
fn f01_b16_reserve_lost_between_validation_and_cancellation() {
    use mirelle_core::diagnostics::Stage;
    let lab = Lab::new();
    // Reserve calls 1 and 2 check the first part and its worker. Call 3
    // checks validation. At 4 we seal that part, at 5 we begin the next.
    for failure in [Some(4), Some(5), None] {
        let rows = lab.inspect().unwrap();
        let target = lab.root.path().join("packet");
        let job = lab.broker.job(3, false);
        if let Some(check) = failure {
            inject(Step::Reserve, check, Code::NoSpace);
        }
        let mut seen = Vec::new();
        let outcome = lab.broker.prepare(
            &job,
            &rows[..1],
            &Action::Split(vec![1, 2]),
            Approval::default(),
            &target,
            |event| {
                if matches!(event.stage, Stage::Worker | Stage::Validate) {
                    seen.push((event.stage, event.index));
                }
                if event.stage == Stage::Worker && event.index == 1 {
                    assert!(job.cancel());
                }
            },
        );
        let mut expected = vec![(Stage::Worker, 0), (Stage::Validate, 0)];
        if failure.is_some() {
            assert_eq!(outcome.err(), Some(Code::NoSpace));
        } else {
            expected.push((Stage::Worker, 1));
            assert_eq!(outcome.err(), Some(Code::Cancelled));
        }
        assert_eq!(seen, expected);
        assert!(!target.exists());
        drop(rows);
        lab.recover();
    }
}

#[test]
fn f06_one_hundred_barriers_on_both_sides_of_save() {
    let lab = Lab::new();
    let rows = lab.inspect().unwrap();
    let path = lab.root.path().join("done.pdf");
    for _ in 0..100 {
        for early in [true, false] {
            let job = lab.broker.job(9, false);
            let mut review = lab.prepare(&rows, &job, &Action::Merge, &path).unwrap();
            assert_eq!(lab.inspect().err(), Some(Code::Busy));
            let (at, paused) = mpsc::sync_channel(0);
            let (proceed, go) = mpsc::sync_channel(0);
            let thread = std::thread::spawn(move || {
                let barrier = || {
                    at.send(()).unwrap();
                    go.recv_timeout(Duration::from_secs(10)).unwrap();
                };
                if early {
                    barrier();
                }
                let result = review.publish_with(|| {
                    if !early {
                        barrier();
                    }
                });
                assert!(review.publish().is_err());
                result
            });
            paused.recv_timeout(Duration::from_secs(10)).unwrap();
            assert_eq!(job.cancel(), early);
            assert!(!job.cancel());
            proceed.send(()).unwrap();
            let result = thread.join().unwrap();
            assert!(!job.cancel());
            if early {
                assert_eq!(result, Err(Code::Cancelled));
                assert_eq!(job.phase(), Phase::Cancelled);
                assert!(!path.exists());
            } else {
                assert_eq!(job.phase(), Phase::Complete);
                assert_eq!(result.as_ref(), Ok(&path));
                assert_eq!(fs::read(&path).unwrap(), b"fixture result");
                fs::remove_file(&path).unwrap();
            }
        }
    }
    drop(rows);
    lab.recover();
}

#[test]
fn f04_removed_or_renamed_parent_never_receives_a_result() {
    let lab = Lab::new();
    let parent = lab.root.path().join("chosen");
    fs::create_dir(&parent).unwrap();
    let target = parent.join("done.pdf");
    let rows = lab.inspect().unwrap();
    let job = lab.broker.job(4, false);
    let mut review = lab.prepare(&rows, &job, &Action::Merge, &target).unwrap();
    let other = lab.root.path().join("replacement");
    if fs::rename(&parent, &other).is_ok() {
        fs::create_dir(&parent).unwrap();
        assert_eq!(review.publish(), Err(Code::Destination));
        assert!(!other.join("done.pdf").exists());
    } else {
        // Windows can instead deny the rename while the directory is pinned.
        assert!(job.cancel());
    }
    assert!(!target.exists());
    drop(review);
    drop(rows);
    lab.recover();
}

#[cfg(target_os = "linux")]
#[test]
fn f02_f03_f10_real_process_termination_memory_cap_and_missing_executable() {
    use std::{
        io::Read,
        os::unix::{fs::PermissionsExt, net::UnixListener},
        time::Instant,
    };
    let lab = Lab::new();
    let worker = lab.root.path().join("child.py");
    let launch = |job: &Job, limit: Duration| {
        crate::platform::launch(&worker, lab.root.path(), &job.measure(), limit, 0)
    };
    let job = || lab.broker.job(1, false);
    let normal = Duration::from_secs(5);
    assert_eq!(launch(&job(), normal), Err(Code::Worker));
    lab.recover();
    let script = |body: &str| {
        fs::write(&worker, format!("#!/usr/bin/python3 -I\n{body}\n")).unwrap();
        fs::set_permissions(&worker, fs::Permissions::from_mode(0o700)).unwrap();
    };
    script("raise SystemExit(35)");
    assert_eq!(launch(&job(), normal), Err(Code::Worker));
    lab.recover();
    script("import signal\nsignal.pause()");
    assert_eq!(
        launch(&job(), Duration::from_millis(50)),
        Err(Code::Timeout)
    );
    lab.recover();
    // RLIMIT_AS must reject the address-space reservation before touching memory.
    script(
        "import mmap\ntry:\n mmap.mmap(-1, 800<<20)\nexcept OSError:\n raise SystemExit(0)\nraise SystemExit(3)",
    );
    assert_eq!(launch(&job(), normal), Ok(()));
    lab.recover();
    let listener = UnixListener::bind(lab.root.path().join("notify")).unwrap();
    // The inherited socket closes only after *both* stub processes are gone.
    // The worker does not need an arbitrary delay to convince us it has started.
    script(
        "import os, signal, socket\ns=socket.socket(socket.AF_UNIX)\ns.settimeout(3)\ns.connect('notify')\nif not os.fork():\n s.sendall(b'R')\nsignal.pause()",
    );
    let active = job();
    std::thread::scope(|scope| {
        let task = scope.spawn(|| launch(&active, normal));
        listener.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + normal;
        let mut sock = loop {
            match listener.accept() {
                Ok((s, _)) => break s,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    assert!(!task.is_finished());
                    std::thread::yield_now();
                }
                Err(e) => panic!("child not ready: {e}"),
            }
        };
        sock.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut ack = [0u8; 1];
        sock.read_exact(&mut ack).unwrap();
        assert_eq!(&ack, b"R");
        let start = Instant::now();
        assert!(active.cancel());
        assert_eq!(task.join().unwrap(), Err(Code::Cancelled));
        assert_eq!(sock.read(&mut ack).unwrap(), 0);
        assert!(start.elapsed() < Duration::from_secs(2));
    });
    lab.recover();
}

#[test]
fn e01_ux12_open_only_the_same_folder_after_success() {
    let lab = Lab::new();
    let rows = lab.inspect().unwrap();
    for split in [false, true] {
        let parent = lab.root.path().join(if split { "multi" } else { "single" });
        fs::create_dir(&parent).unwrap();
        let (action, rows, path) = if split {
            (Action::Split(vec![1]), &rows[..1], parent.join("parts"))
        } else {
            (Action::Merge, &rows[..], parent.join("packet.pdf"))
        };
        let job = lab.broker.job(2, false);
        let mut review = lab.prepare(rows, &job, &action, &path).unwrap();
        let (published, folder) = review.publish_receipt(|| {}).unwrap();
        drop(review);
        let expected = if split { &path } else { &parent };
        assert_eq!(path, published);
        assert_eq!(&folder.visit(Path::to_owned).unwrap(), expected);
        let renamed = expected.with_extension("moved");
        fs::rename(expected, &renamed).unwrap();
        assert_eq!(
            folder.visit(|_| panic!("missing folder")),
            Err(Code::Destination)
        );
        fs::create_dir(expected).unwrap();
        assert_eq!(
            folder.visit(|_| panic!("different folder")),
            Err(Code::Destination)
        );
        #[cfg(unix)]
        {
            fs::remove_dir(expected).unwrap();
            std::os::unix::fs::symlink(&renamed, expected).unwrap();
            assert_eq!(
                folder.visit(|_| panic!("redirected folder")),
                Err(Code::Destination)
            );
        }
        assert!(renamed.is_dir());
    }
    drop(rows);
    lab.idle();
}
