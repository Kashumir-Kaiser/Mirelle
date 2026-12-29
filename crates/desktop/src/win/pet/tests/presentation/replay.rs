//! Additional B06 transport stress. Run only on a disposable test desktop.
//! No clock, timer or observation code here is part of the distributed app.
use super::*;
use std::path::Path;

const FIRST: usize = 11;
const SECOND: usize = 12;
const SIDE: usize = 384;
const SCENARIOS: [(&str, usize, u64); 5] = [
    ("hold", 0, 0),
    ("identical", 600, 0),
    ("burst", 1800, 0),
    ("rapid", 1000, 3),
    ("paced", 100, 100),
];

fn point_class(mask: u32) -> char {
    const A: u32 = 1 << FIRST;
    const B: u32 = 1 << SECOND;
    const BOTH: u32 = A | B;
    match mask {
        A => 'A',
        B => 'B',
        BOTH => 'C',
        BLACK => 'K',
        0 => 'X',
        _ => panic!("Unexpected drawing in a two-drawing test"),
    }
}

#[test]
fn b06_pair_keeps_black_separate_from_both_drawings() {
    let keys = Fingerprints {
        tolerance: 3,
        offsets: (0..15).collect(),
        ids: vec![
            (FIRST as i32, vec![10; 15]),
            (SECOND as i32, [vec![20; 6], vec![10; 9]].concat()),
        ],
        left: 0,
        top: 0,
        width: 5,
        height: 1,
    };
    let mixed = [10, 10, 10, 20, 20, 20, 10, 10, 10, 0, 3, 0, 4, 0, 0];
    let codes: String = keys
        .compatible(&mixed)
        .into_iter()
        .map(point_class)
        .collect();
    assert_eq!(codes, "ABCKX");
}

fn sample_pair(
    area: Bounds,
    folder: PathBuf,
    ready: Sender<()>,
    stop: Receiver<()>,
    start: Instant,
) -> (usize, usize) {
    let mut keys = Fingerprints::new(SIDE);
    keys.ids
        .retain(|&(id, _)| id == FIRST as i32 || id == SECOND as i32);
    assert_eq!(keys.ids.len(), 2);
    let mut observer = Observer::new(SIDE);
    let mut log = BufWriter::new(fs::File::create_new(folder.join("gdi.csv")).unwrap());
    writeln!(log, "begin_us,end_us,drawing,black,neither").unwrap();
    // Fingerprints put the strongest discriminators first. Export failure
    // classifications in the same scan order as the independent reader.
    let mut order: Vec<_> = (0..keys.offsets.len() / 3).collect();
    order.sort_unstable_by_key(|&i| keys.offsets[3 * i]);
    let mut points = BufWriter::new(fs::File::create_new(folder.join("gdi-points.csv")).unwrap());
    writeln!(points, "begin_us,end_us,runs").unwrap();
    let mut total = 0;
    let mut failed = 0;
    while stop.try_recv() == Err(TryRecvError::Empty) {
        let begin = start.elapsed().as_micros();
        let id = observer.sample(area, &keys);
        let end = start.elapsed().as_micros();
        let mut black = 0;
        let mut neither = 0;
        if id == -1 {
            failed += 1;
            let memberships = keys.compatible(observer.pixels());
            let mut classes = Vec::with_capacity(order.len());
            for &i in &order {
                let class = point_class(memberships[i]);
                neither += usize::from(matches!(class, 'K' | 'X'));
                black += usize::from(class == 'K');
                classes.push(class);
            }
            // No screen colors or pixels outside the opaque artwork.
            write!(points, "{begin},{end},").unwrap();
            for run in classes.chunk_by(|a, b| a == b) {
                write!(points, "{}{}", run[0], run.len()).unwrap();
            }
            writeln!(points).unwrap();
        }
        writeln!(log, "{begin},{end},{id},{black},{neither}").unwrap();
        total += 1;
        if total == 1 {
            // Signal after the first read, even if it is bad. Never wait
            // for a clean match or discard an earlier observation.
            ready.send(()).unwrap();
        }
        observer.wait(1000);
    }
    log.flush().unwrap();
    points.flush().unwrap();
    (total, failed)
}

pub(super) fn signal(path: &Path, name: &str, wait: &str, pet: &mut Pet) {
    fs::File::create_new(path.join(name)).unwrap();
    let begin = Instant::now();
    while !path.join(wait).exists() {
        assert!(begin.elapsed() < Duration::from_secs(15), "No {wait}");
        // A lead-in must still be fresh when the UI sees the reply.
        // Poll only in this handshake. During playback there is no wait.
        thread::sleep(Duration::from_millis(1));
        drain(pet);
    }
}

fn save_reference(root: &Path, area: Bounds) {
    fs::write(root.join("point-format.txt"), "ABCKX-1\n").unwrap();
    let scale = Scale::new(SIDE).unwrap();
    let mut file = fs::File::create_new(root.join("reference.bgra")).unwrap();
    for index in [FIRST, SECOND] {
        let mut pixels = vec![0; SIDE * SIDE * 4];
        scale.draw(ART, index, &mut pixels).unwrap();
        // These are compiled drawings, never screenshots.
        file.write_all(&pixels).unwrap();
    }
    let mut location = fs::File::create_new(root.join("area.txt")).unwrap();
    writeln!(location, "{} {} {}", area.x, area.y, SIDE).unwrap();
}

#[test]
#[ignore = "B06 two-drawing stress, separate from normal timing"]
fn b06_cover_replay() {
    let root = PathBuf::from(crate::win::measurement_output("MIRELLE_COVER_REPLAY"));
    assert_eq!(
        std::env::var("MIRELLE_DISPOSABLE_DESKTOP").as_deref(),
        Ok("1")
    );
    let x11 = std::env::var("MIRELLE_X11_OBSERVER").as_deref() == Ok("1");
    let complete = std::env::var("MIRELLE_REPLAY_FULL_REDRAW").as_deref() == Ok("1");
    assert_eq!(START[Pose::Saved as usize] + 1, FIRST);
    let _ole = dialogs::Apartment::new().unwrap();
    let windows = Windows::open().unwrap();
    let mut pet = Pet::new(windows.pet, 192);
    if x11 {
        assert!(
            pet.wine_x11,
            "Private X11 trial must exercise the Wine driver"
        );
        if std::env::var("MIRELLE_REPLAY_NO_REPLY").as_deref() == Ok("1") {
            pet.wine_x11 = false;
        }
        fs::write(root.join("x11-reply.txt"), pet.wine_x11.to_string()).unwrap();
    }
    pet.settings(192, true, false).unwrap();
    pet.player.frame = (Pose::Saved, 1);
    pet.visibility(true).unwrap();
    drain(&mut pet);
    let area = pet.bounds;
    assert_eq!((area.width, area.height), (SIDE as i32, SIDE as i32));
    fs::create_dir_all(&root).unwrap();
    assert!(!complete || x11, "Full redraw is a two-reader control only");
    Fingerprints::record_comparison(&root, &pet);
    save_reference(&root, area);
    let mut errors = 0;
    for (name, updates, wait_ms) in SCENARIOS {
        let dir = root.join(name);
        fs::create_dir(&dir).unwrap();
        pet.player.frame = (Pose::Saved, 1);
        pet.render().unwrap();
        drain(&mut pet);
        thread::sleep(Duration::from_millis(100));
        drain(&mut pet);
        assert_visible(&pet);
        let start = Instant::now();
        let (ready, first) = mpsc::channel();
        let (stop, stopped) = mpsc::channel();
        let output = dir.clone();
        let reader = thread::spawn(move || sample_pair(area, output, ready, stopped, start));
        loop {
            drain(&mut pet);
            match first.recv_timeout(Duration::from_millis(3)) {
                Ok(()) => break,
                Err(mpsc::RecvTimeoutError::Timeout) if start.elapsed().as_secs() < 10 => (),
                _ => panic!("GDI reader did not start"),
            }
        }
        if x11 {
            signal(&dir, "start", "ready", &mut pet);
        }

        // The two readers run independently throughout the measured loop.
        // Force identical resubmissions in one control. Other cases use the
        // real renderer and change only the synthetic frame clock.
        pet.trial.since = Some(start);
        pet.trial.submissions.clear();
        pet.trial.submissions.reserve(updates);
        if name == "hold" {
            thread::sleep(Duration::from_secs(1));
        }
        for i in 0..updates {
            if complete || name == "identical" {
                pet.shown = None;
            }
            let next = if name == "identical" || i % 2 == 1 {
                1
            } else {
                2
            };
            pet.player.frame = (Pose::Saved, next);
            pet.render().unwrap();
            drain(&mut pet);
            if wait_ms > 0 {
                thread::sleep(Duration::from_millis(wait_ms));
            }
        }
        pet.trial.since = None;
        thread::sleep(Duration::from_millis(80));
        if x11 {
            signal(&dir, "done", "ended", &mut pet);
        }
        stop.send(()).unwrap();
        let (reads, bad) = reader.join().unwrap();
        assert_visible(&pet);
        assert_eq!(pet.trial.submissions.len(), updates);
        let mut log = BufWriter::new(fs::File::create_new(dir.join("submissions.csv")).unwrap());
        writeln!(log, "step,submit_us,drawing").unwrap();
        for (i, row) in pet.trial.submissions.iter().enumerate() {
            let t = row.submitted;
            let (tag, n) = row.drawing;
            let index = START[tag as usize] + n as usize;
            writeln!(log, "{i},{t},{index}").unwrap();
        }
        log.flush().unwrap();
        println!("B06 {name} {updates} updates {reads} GDI reads {bad} unidentified");
        errors += bad;
    }
    // Record all five scenarios before reporting an error. The independent
    // X11 observer and the raw-log auditor have their own failure gates.
    assert_eq!(errors, 0, "B06 unidentified GDI reads");
}
