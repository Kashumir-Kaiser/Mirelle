//! B06 on a disposable, unobstructed test desktop only. This independent
//! observer reads a small rectangle on the screen, never the app's backing
//! bitmap. Record drawing matches and timings, never desktop colors.
use super::*;
use std::{
    io::BufWriter,
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
};
use windows_sys::Win32::System::Threading::*;

mod replay;
mod x11;

// Bits 0..18 are drawing identities (17 uses 0). A black point gets
// its own bit only when it matches none of the known drawings.
const BLACK: u32 = 1 << 19;
const MASK_LIMIT: usize = 16 * 1024 * 1024;

struct Fingerprints {
    tolerance: u8,
    offsets: Vec<usize>,
    ids: Vec<(i32, Vec<u8>)>,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
}

impl Fingerprints {
    // The independent reader must never change which pixels GDI accepts.
    // Use an unobstructed SDR display for the standalone Windows test.
    const RGB_TOLERANCE: u8 = 0;

    fn record_comparison(root: &std::path::Path, pet: &Pet) {
        let mut marker = fs::File::create_new(root.join("rgb-tolerance.txt")).unwrap();
        writeln!(marker, "{}", Self::RGB_TOLERANCE).unwrap();
        if std::env::var("MIRELLE_X11_OBSERVER").as_deref() != Ok("1") {
            let mut source = fs::File::create_new(root.join("gdi-source.txt")).unwrap();
            let driver = if pet.wine_x11 { "wine-x11" } else { "win32" };
            writeln!(source, "{driver}").unwrap();
        }
    }

    fn new(side: usize) -> Self {
        let scale = Scale::new(side).unwrap();
        let pictures: Vec<_> = (0..19)
            .map(|n| {
                let mut bytes = vec![0; side * side * 4];
                scale.draw(ART, n, &mut bytes).unwrap();
                bytes
            })
            .collect();
        // Saved's last drawing is the reading hold. Every other drawing
        // must be distinguishable without knowing the clip or the time.
        assert_eq!(pictures[0], pictures[17]);
        let ids: Vec<usize> = (0..pictures.len()).filter(|n| *n != 17).collect();
        let opaque: Vec<usize> = (0..side * side)
            .map(|i| 4 * i)
            .filter(|&i| pictures.iter().all(|art| art[i + 3] == 255))
            .collect();
        let mut points = Vec::new();
        for (n, &first) in ids.iter().enumerate() {
            for &second in &ids[..n] {
                let a = &pictures[first];
                let b = &pictures[second];
                let (distance, point) = opaque
                    .iter()
                    .map(|&i| {
                        let diff = |j: usize| a[j].abs_diff(b[j]);
                        (diff(i).max(diff(i + 1)).max(diff(i + 2)), i)
                    })
                    .max()
                    .unwrap();
                assert!(distance > 8, "Weak drawing pair {first} and {second}");
                points.push(point);
            }
        }
        points.sort_unstable();
        points.dedup();
        // Probe the strongest discriminators first, then check every
        // opaque pixel, including the static books and boots. A partly
        // exposed drawing must not pass just because a few marks match.
        for frame in &pictures {
            assert!(
                frame
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(pictures[0].as_chunks::<4>().0)
                    .all(|(a, b)| a == b || a[3] == 255 && b[3] == 255),
                "Animation escaped the opaque region"
            );
        }
        let mut rest: Vec<_> = opaque
            .into_iter()
            .filter(|&i| points.binary_search(&i).is_err())
            .collect();
        points.append(&mut rest);
        let x = |&i: &usize| i / 4 % side;
        let y = |&i: &usize| i / 4 / side;
        let left = points.iter().map(x).min().unwrap();
        let top = points.iter().map(y).min().unwrap();
        let width = points.iter().map(x).max().unwrap() + 1 - left;
        let height = points.iter().map(y).max().unwrap() + 1 - top;
        let origin = (top * side + left) * 4;
        let channels: Vec<_> = points.iter().flat_map(|&i| i..(i + 3)).collect();
        Self {
            tolerance: Self::RGB_TOLERANCE,
            offsets: channels.iter().map(|i| i - origin).collect(),
            ids: ids
                .into_iter()
                .map(|id| {
                    let values = channels.iter().map(|&i| pictures[id][i]).collect();
                    (id as i32, values)
                })
                .collect(),
            left: left as i32,
            top: top as i32,
            width: width as i32,
            height: height as i32,
        }
    }

    fn classify(&self, bitmap: &[u8]) -> i32 {
        self.ids
            .iter()
            .find(|(_, reference)| {
                self.offsets
                    .iter()
                    .zip(reference)
                    .all(|(&i, &v)| bitmap[i].abs_diff(v) <= self.tolerance)
            })
            .map_or(-1, |(id, _)| *id)
    }

    // An unknown screen sample is never replaced by a guessed drawing.
    // Work on the original read. Save only compatible drawing IDs per
    // opaque point, including points far from the page that is moving.
    fn compatible(&self, bitmap: &[u8]) -> Vec<u32> {
        let (points, tail) = self.offsets.as_chunks::<3>();
        assert!(tail.is_empty());
        let mut sets = vec![0; points.len()];
        for (id, reference) in &self.ids {
            assert_eq!(reference.len(), self.offsets.len());
            for ((set, rgb), expected) in sets
                .iter_mut()
                .zip(points)
                .zip(reference.as_chunks::<3>().0)
            {
                if rgb
                    .iter()
                    .zip(expected)
                    .all(|(&i, &v)| bitmap[i].abs_diff(v) <= self.tolerance)
                {
                    *set |= 1 << id;
                }
            }
        }
        for (set, rgb) in sets.iter_mut().zip(points) {
            if *set == 0 && rgb.iter().all(|&i| bitmap[i] <= self.tolerance) {
                *set = BLACK;
            }
        }
        sets
    }

    fn point_record(&self, before: u128, after: u128, sets: &[u32]) -> Vec<u8> {
        // Classification tries discriminating points first. Restore the
        // same top-to-bottom scan order as the independent X11 observer.
        assert_eq!(self.offsets.len(), 3 * sets.len());
        let mut order: Vec<_> = self
            .offsets
            .as_chunks::<3>()
            .0
            .iter()
            .map(|rgb| rgb[0])
            .zip(sets)
            .collect();
        order.sort_unstable_by_key(|&(i, _)| i);
        let mut line = Vec::new();
        write!(line, "{before},{after},").unwrap();
        for span in order.chunk_by(|a, b| a.1 == b.1) {
            write!(line, "{}:{:x};", span.len(), span[0].1).unwrap();
        }
        line.push(b'\n');
        line
    }
}

#[derive(Default)]
struct Capture {
    probes: usize,
    readings: Vec<(u128, u128, i32)>,
    uncertain: Vec<(u128, i32, i32, [u32; 4])>,
    last: Option<Vec<u32>>,
}

impl Capture {
    fn finish_previous(&mut self, next: i32) {
        let Some(sets) = self.last.take() else {
            return;
        };
        let at = self.readings.len() - 1;
        let previous = if at == 0 { -1 } else { self.readings[at - 1].2 };
        let mut counts = [0; 4];
        for set in sets {
            let matches = |d: i32| usize::from(d >= 0 && set & (1 << d) != 0);
            counts[matches(previous) + 2 * matches(next)] += 1;
        }
        self.uncertain
            .push((self.readings[at].1, previous, next, counts));
    }
}

#[test]
fn b06_single_level_rgb_error_fails_even_on_a_stationary_pixel() {
    let mut keys = Fingerprints {
        tolerance: Fingerprints::RGB_TOLERANCE,
        offsets: (0..6).collect(),
        ids: vec![(11, vec![10; 6]), (12, vec![20, 20, 20, 10, 10, 10])],
        left: 0,
        top: 0,
        width: 2,
        height: 1,
    };
    assert_eq!(keys.classify(&[10; 6]), 11);
    for i in 0..6 {
        for v in [9, 11] {
            let mut pixels = [10; 6];
            pixels[i] = v;
            assert_eq!(keys.classify(&pixels), -1);
            let sets = keys.compatible(&pixels);
            assert_eq!(sets[i / 3], 0);
            assert_ne!(sets[1 - i / 3] & (1 << 11), 0);
            keys.tolerance = 3;
            assert_eq!(keys.classify(&pixels), 11);
            keys.tolerance = Fingerprints::RGB_TOLERANCE;
        }
    }
}

#[test]
fn b06_combined_probes_stay_unknown() {
    let keys = Fingerprints {
        tolerance: 3,
        offsets: (0..12).collect(),
        ids: vec![
            (11, vec![10; 12]),
            (12, vec![20, 20, 20, 20, 20, 20, 20, 20, 20, 10, 10, 10]),
        ],
        left: 0,
        top: 0,
        width: 4,
        height: 1,
    };
    let pixels = [12, 12, 12, 20, 20, 20, 10, 20, 10, 10, 10, 10];
    assert_eq!(keys.classify(&pixels), -1);
    let mut trace = Capture {
        readings: vec![(0, 2, 11), (5, 7, -1)],
        last: Some(keys.compatible(&pixels)),
        ..Default::default()
    };
    trace.finish_previous(12);
    assert_eq!(trace.uncertain, vec![(7, 11, 12, [1, 1, 1, 1])]);
    assert_eq!(trace.readings[1].2, -1);
    assert!(trace.last.is_none());
}

#[test]
fn b06_failed_read_preserves_black_unmatched_and_shared_points_in_scan_order() {
    let keys = Fingerprints {
        tolerance: 3,
        offsets: [8, 0, 16, 4, 12]
            .into_iter()
            .flat_map(|i| i..i + 3)
            .collect(),
        ids: vec![
            (11, vec![10; 15]),
            (
                12,
                vec![10, 10, 10, 20, 20, 20, 30, 30, 30, 20, 20, 20, 30, 30, 30],
            ),
        ],
        left: 0,
        top: 0,
        width: 5,
        height: 1,
    };
    let pixels = [
        23, 20, 20, 0, 20, 20, 20, 0, 10, 10, 10, 0, 0, 3, 0, 0, 7, 10, 19, 0,
    ];
    assert_eq!(keys.classify(&pixels), -1);
    let sets = keys.compatible(&pixels);
    assert_eq!(
        keys.point_record(8, 42, &sets),
        b"8,42,2:1000;1:1800;1:80000;1:0;\n"
    );
}

struct Observer {
    clock: HANDLE,
    screen: HDC,
    surface: Surface,
}

impl Observer {
    fn new(side: usize) -> Self {
        let mut this = Self {
            clock: null_mut(),
            screen: null_mut(),
            surface: Surface::create(side).unwrap(),
        };
        unsafe {
            this.screen = GetDC(null_mut());
            this.clock = CreateWaitableTimerExW(
                null(),
                null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS,
            );
        }
        assert!(!this.screen.is_null() && !this.clock.is_null());
        this
    }

    fn sample(&mut self, area: Bounds, keys: &Fingerprints) -> i32 {
        // SAFETY: both DCs and the DIB are owned by this observer thread.
        // Copy only the minimal probe rectangle within the known pet bounds.
        // The DIB stride remains side * 4. Never store pixels in the trace.
        unsafe {
            assert_ne!(
                BitBlt(
                    self.surface.memory,
                    0,
                    0,
                    keys.width,
                    keys.height,
                    self.screen,
                    area.x + keys.left,
                    area.y + keys.top,
                    SRCCOPY | CAPTUREBLT,
                ),
                0
            );
            assert_ne!(GdiFlush(), 0);
            let side = self.surface.scale.side();
            let pixels = std::slice::from_raw_parts(self.surface.bits, side * side * 4);
            keys.classify(pixels)
        }
    }

    fn wait(&self, microseconds: u32) {
        // A private one-shot wait avoids changing the process-wide timer
        // resolution and leaves the UI thread's coalescing policy intact.
        unsafe {
            assert_ne!(
                SetWaitableTimer(
                    self.clock,
                    &(-10 * i64::from(microseconds)),
                    0,
                    None,
                    null(),
                    0
                ),
                0
            );
            assert_eq!(WaitForSingleObject(self.clock, 1_000), WAIT_OBJECT_0);
        }
    }

    fn pixels(&self) -> &[u8] {
        // SAFETY: only used after a completed, flushed sample and before
        // the next write. This observer owns the selected top-down DIB.
        let side = self.surface.scale.side();
        unsafe { std::slice::from_raw_parts(self.surface.bits, side * side * 4) }
    }

    fn mismatch_count(&self, keys: &Fingerprints) -> usize {
        let pixels = self.pixels();
        keys.offsets
            .iter()
            .zip(&keys.ids[0].1)
            .filter(|(at, value)| pixels[**at].abs_diff(**value) > keys.tolerance)
            .count()
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        unsafe {
            if !self.clock.is_null() {
                CloseHandle(self.clock);
            }
            if !self.screen.is_null() {
                ReleaseDC(null_mut(), self.screen);
            }
        }
    }
}

fn observe(
    area: Bounds,
    start: Instant,
    ready: Sender<()>,
    stopped: Receiver<()>,
    holds: Arc<[AtomicU64; 2]>,
    mut masks: BufWriter<fs::File>,
) -> Capture {
    let side = area.width as usize;
    let keys = Fingerprints::new(side);
    let mut observer = Observer::new(side);
    let mut trace = Capture {
        readings: Vec::with_capacity(60_000),
        probes: keys.offsets.len() / 3,
        ..Default::default()
    };
    let mut matched = false;
    let mut recorded = 0;
    writeln!(masks, "begin_us,end_us,runs").unwrap();
    masks.flush().unwrap();
    let deadline = start.elapsed() + Duration::from_secs(5);
    loop {
        // Stop only after one whole screen read beyond the last clip.
        // The test window and its final drawing remain in place until join.
        let final_read = match stopped.try_recv() {
            Ok(()) => true,
            Err(TryRecvError::Empty) => false,
            Err(TryRecvError::Disconnected) => break,
        };
        let before = start.elapsed().as_micros();
        let id = observer.sample(area, &keys);
        let after = start.elapsed().as_micros();
        trace.finish_previous(id);
        trace.readings.push((before, after, id));
        if id == -1 {
            let sets = keys.compatible(observer.pixels());
            let row = keys.point_record(before, after, &sets);
            recorded += row.len();
            assert!(
                recorded <= MASK_LIMIT,
                "Too many unidentified readings at this scale"
            );
            masks.write_all(&row).unwrap();
            masks.flush().unwrap();
            trace.last = Some(sets);
        }
        if matches!(id, 0 | 18) {
            holds[usize::from(id == 18)].store(after as u64, Ordering::Relaxed);
        }
        if !matched {
            assert!(
                start.elapsed() < deadline,
                "No visible reading hold within five seconds, id {id}, {} of {} probes differ",
                observer.mismatch_count(&keys),
                keys.offsets.len()
            );
            if id == 0 {
                ready.send(()).unwrap();
                matched = true;
            }
        }
        if final_read {
            break;
        }
        observer.wait(4_000);
    }
    trace.finish_previous(-1);
    trace
}

fn assert_visible(pet: &Pet) {
    let mut rect = RECT::default();
    let expected = pet.bounds;
    unsafe {
        assert_ne!(IsWindowVisible(pet.hwnd), 0);
        assert_ne!(GetWindowRect(pet.hwnd, &mut rect), 0);
    }
    assert_eq!(rect.left, expected.x);
    assert_eq!(rect.top, expected.y);
    assert_eq!(rect.right - rect.left, expected.width);
    assert_eq!(rect.bottom - rect.top, expected.height);
}

// The very first X11 reply can take longer than a second during a host
// pause. Share one absolute timeout across both observers and all retries.
// This budget applies only before requesting a clip. It never changes
// freshness, the playback clock, or the set of readings being inspected.
const LEAD_TIMEOUT_US: u128 = 15_000_000;

#[derive(Debug, PartialEq, Eq)]
enum Lead {
    Start,
    RenewX11,
    Wait,
    Timeout,
}

fn lead_state(now: u128, earliest: u128, gdi: u128, x11: Option<u128>) -> Lead {
    if now >= earliest + LEAD_TIMEOUT_US {
        Lead::Timeout
    } else if x11.is_some_and(|begin| now - begin > 16_000) {
        Lead::RenewX11
    } else if gdi >= earliest && now - gdi <= 8_000 {
        Lead::Start
    } else {
        Lead::Wait
    }
}

#[test]
fn b06_renew_expired_pre_roll_after_the_copied_display_pause() {
    // Actual X11 request and reply around Turn 66 at 192 DPI. The earlier
    // one-second limit aborted on receipt, before it could check freshness.
    let begin = 325_890_031;
    let reply = 326_934_969;
    let earliest = 325_860_846;
    let sample = 326_922_850;
    assert!(reply - begin > 1_000_000);
    assert_eq!(
        lead_state(reply, earliest, sample, Some(begin)),
        Lead::RenewX11
    );
    assert_eq!(
        lead_state(reply, earliest, reply, Some(begin)),
        Lead::RenewX11
    );
    // A new acknowledgement alone cannot make an old GDI sample fresh.
    assert_eq!(
        lead_state(reply + 1, earliest, sample, Some(reply)),
        Lead::Wait
    );
    assert_eq!(
        lead_state(reply + 16_000, earliest, reply + 8_000, Some(reply)),
        Lead::Start
    );
    assert_eq!(
        lead_state(reply + 16_001, earliest, reply + 16_001, Some(reply)),
        Lead::RenewX11
    );
    assert_eq!(lead_state(reply + 8_001, earliest, reply, None), Lead::Wait);
    assert_eq!(
        lead_state(reply + 8_000, earliest, reply, None),
        Lead::Start
    );
    assert_eq!(
        lead_state(earliest, earliest, earliest - 1, None),
        Lead::Wait
    );
    let limit = earliest + LEAD_TIMEOUT_US;
    assert_eq!(
        lead_state(limit, earliest, limit, Some(limit)),
        Lead::Timeout
    );
    assert_eq!(
        lead_state(limit, earliest, limit, Some(begin)),
        Lead::Timeout
    );
}

fn play_clip(
    pet: &mut Pet,
    start: Instant,
    dpi: u32,
    (pose, play): (Pose, i32),
    holds: &[AtomicU64; 2],
    cross: &mut Option<x11::CrossCheck>,
    log: &mut impl Write,
) {
    let reduced = play == -1;
    let stall = play == -2;
    pet.pose(if reduced { Pose::Attention } else { Pose::Read }, false)
        .unwrap();
    drain(pet);
    let earliest = start.elapsed().as_micros() + 40_000;
    let deadline = earliest + LEAD_TIMEOUT_US;
    thread::sleep(Duration::from_millis(60));
    drain(pet);
    assert_visible(pet);
    pet.trial.submissions.clear();
    pet.trial.submissions.reserve(8);
    pet.trial.since = Some(start);
    let mut lead = cross.as_mut().map(|reader| {
        reader.begin_clip(start);
        reader.lead_in(pet, start, deadline)
    });
    // Align only the untimed lead-in. The observer must have seen the
    // correct hold recently before we start a trial. From this instant
    // the UI thread never synchronizes with the observer during playback.
    let requested = loop {
        let sample = holds[usize::from(reduced)].load(Ordering::Relaxed);
        let now = start.elapsed().as_micros();
        // A wait for GDI, file-system delay or scheduling pause may age
        // an earlier X11 acknowledgement. Require both at the same instant.
        // Only time can renew this handshake. All reads remain in the log.
        match lead_state(now, earliest, sample.into(), lead) {
            Lead::Start => break now,
            Lead::RenewX11 => {
                lead = Some(cross.as_mut().unwrap().lead_in(pet, start, deadline));
            }
            Lead::Wait => {
                thread::sleep(Duration::from_millis(1));
                drain(pet);
            }
            Lead::Timeout => panic!(
                "No fresh pre-roll at {dpi} DPI before {pose:?} play {play}, now {now}, GDI {sample}, X11 {lead:?}"
            ),
        }
    };
    pet.pose(pose, true).unwrap();
    if reduced {
        assert_eq!(pet.shown, Some(pose.still()));
        assert!(pet.player.timer().is_none());
        thread::sleep(Duration::from_millis(pose.frames() as u64 * 100 + 50));
    }
    if stall {
        let token = pet.player.timer().unwrap();
        // The budget starts at the request. Including the first draw a
        // second time can accidentally turn this into a 400+ ms stall.
        let elapsed = start.elapsed().as_micros() - requested;
        let left = 350_000_u128.saturating_sub(elapsed);
        thread::sleep(Duration::from_micros(left as u64));
        let actual = start.elapsed().as_micros() - requested;
        assert!(
            (345_000..399_000).contains(&actual),
            "Invalid 350 ms stall, got {actual} us"
        );
        pet.tick(token).unwrap();
        assert_eq!(pet.shown, Some((Pose::Turn, 3)));
    }
    while pet.player.timer().is_some() {
        assert!(
            start.elapsed().as_micros() - requested < 3_000_000,
            "Stalled clock"
        );
        unsafe {
            MsgWaitForMultipleObjectsEx(0, null(), 250, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
        drain(pet);
    }
    // Look and Turn disarm the timer at the *start* of their final
    // drawing. Hold it for a full slot before resetting the test window.
    // Saved normally disarms at the end. Keep its post-roll as well.
    // Never extend an interval based on what an observer happened to see.
    let slot_us = u128::from(mirelle_core::motion::FRAME_MS) * 1000;
    let last = pet.trial.submissions.last().unwrap();
    let until = (requested + u128::from(pose.frames()) * slot_us)
        .max(last.complete + slot_us)
        .max(start.elapsed().as_micros() + 50_000);
    loop {
        let remaining = until.saturating_sub(start.elapsed().as_micros());
        if remaining == 0 {
            break;
        }
        thread::sleep(Duration::from_micros(remaining as u64));
    }
    drain(pet);
    let end = start.elapsed().as_micros();
    pet.trial.since = None;
    assert_eq!(pet.shown, Some(pose.still()));
    assert_visible(pet);
    assert!(end >= until);
    for step in &pet.trial.submissions {
        let (tag, frame) = step.drawing;
        let submitted = step.submitted;
        assert!(requested <= step.begin && step.begin <= step.ready && step.ready <= submitted);
        assert!(submitted <= step.complete && step.complete <= end);
        let id = START[tag as usize] + frame as usize;
        writeln!(
            log,
            "{dpi},{pose:?},{play},{requested},{submitted},{end},{id},{},{},{},{}",
            step.begin, step.ready, step.complete, step.pixels
        )
        .unwrap();
    }
}

#[test]
#[ignore = "GDI observation on a disposable, unobstructed synthetic desktop only"]
fn b06_presented_frames() {
    let root = PathBuf::from(crate::win::measurement_output("MIRELLE_PRESENTATION"));
    assert_eq!(
        std::env::var("MIRELLE_DISPOSABLE_DESKTOP").as_deref(),
        Ok("1")
    );
    let plays: i32 = std::env::var("MIRELLE_PRESENTATION_PLAYS")
        .map(|s| s.parse().unwrap())
        .unwrap_or(100);
    assert!((1..=100).contains(&plays));
    let _ole = dialogs::Apartment::new().unwrap();
    let windows = Windows::open().unwrap();
    let mut pet = Pet::new(windows.pet, 96);
    fs::create_dir_all(&root).unwrap();
    let all_scales = std::env::var("MIRELLE_PRESENTATION_ALL_SCALES").as_deref() == Ok("1");
    let scales: &[u32] = if all_scales {
        &[96, 120, 144, 168, 192]
    } else {
        &[96, 192]
    };
    let mut manifest = fs::File::create_new(root.join("scales.txt")).unwrap();
    for dpi in scales {
        writeln!(manifest, "{dpi}").unwrap();
    }
    drop(manifest);
    if std::env::var("MIRELLE_X11_OBSERVER").as_deref() == Ok("1") {
        assert!(
            pet.wine_x11,
            "Private X11 trial must exercise the Wine driver"
        );
        fs::write(root.join("x11-reply.txt"), pet.wine_x11.to_string()).unwrap();
    }
    pet.visibility(true).unwrap();
    let guard_us = mirelle_core::motion::MIN_SUBMISSION_MS * 1000;
    fs::write(root.join("pacing.txt"), format!("{guard_us}\n")).unwrap();
    let slot_us = mirelle_core::motion::FRAME_MS * 1000;
    fs::write(root.join("final-slot.txt"), format!("{slot_us}\n")).unwrap();
    Fingerprints::record_comparison(&root, &pet);
    fs::write(root.join("post-roll.txt"), b"after-stop-v1\n").unwrap();
    fs::write(root.join("timed-format.txt"), b"opaque-mask-v1\n").unwrap();
    let mut log = BufWriter::new(fs::File::create_new(root.join("submissions.csv")).unwrap());
    let mut screen = BufWriter::new(fs::File::create_new(root.join("samples.csv")).unwrap());
    let mut unknown = BufWriter::new(fs::File::create_new(root.join("unknown.csv")).unwrap());
    let mut coverage = BufWriter::new(fs::File::create_new(root.join("probes.csv")).unwrap());
    writeln!(coverage, "dpi,probes").unwrap();
    writeln!(
        log,
        "dpi,clip,play,request_us,submit_us,stop_us,drawing,render_us,ready_us,complete_us,pixels"
    )
    .unwrap();
    writeln!(screen, "dpi,begin_us,end_us,drawing").unwrap();
    writeln!(
        unknown,
        "dpi,end_us,previous,next,neither,previous_only,next_only,both"
    )
    .unwrap();
    let start = Instant::now();
    for &dpi in scales {
        pet.settings(dpi, true, true).unwrap();
        pet.pose(Pose::Read, false).unwrap();
        drain(&mut pet);
        assert_visible(&pet);
        let area = pet.bounds;
        assert_eq!(area.width as u32, dpi * 2);
        assert_eq!(area.width, area.height);
        let mut cross = x11::CrossCheck::prepare(&root, dpi, area);
        let (ready, first) = mpsc::channel();
        let (stop, stopped) = mpsc::channel();
        let holds = Arc::new([AtomicU64::new(0), AtomicU64::new(0)]);
        let signal = holds.clone();
        let dir = root.join(dpi.to_string());
        fs::create_dir_all(&dir).unwrap();
        let masks = BufWriter::new(fs::File::create_new(dir.join("gdi-masks.csv")).unwrap());
        let observer = thread::spawn(move || observe(area, start, ready, stopped, signal, masks));
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            drain(&mut pet);
            match first.recv_timeout(Duration::from_millis(5)) {
                Ok(()) => break,
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => (),
                _ => {
                    drop(stop);
                    observer.join().unwrap();
                    panic!("Screen observer did not start");
                }
            }
        }
        if let Some(reader) = &mut cross {
            reader.start(&mut pet, start);
        }
        // If a check fails in playback, close both observers and persist
        // the original readings before reporting the same test failure.
        let playback = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for pose in [Pose::Look, Pose::Turn, Pose::Saved] {
                play_clip(
                    &mut pet,
                    start,
                    dpi,
                    (pose, -1),
                    &holds,
                    &mut cross,
                    &mut log,
                );
            }
            // Enable animation on this test window only. Deliberately deliver
            // a stale timer after an interrupted clip without changing OS policy.
            pet.animate = true;
            pet.pose(Pose::Turn, true).unwrap();
            let old = pet.player.timer().unwrap();
            pet.pose(Pose::Read, false).unwrap();
            pet.tick(old).unwrap();
            assert_eq!(pet.shown, Some(Pose::Read.still()));
            play_clip(
                &mut pet,
                start,
                dpi,
                (Pose::Turn, -2),
                &holds,
                &mut cross,
                &mut log,
            );
            for play in 0..=plays {
                for pose in [Pose::Look, Pose::Turn, Pose::Saved] {
                    play_clip(
                        &mut pet,
                        start,
                        dpi,
                        (pose, play),
                        &holds,
                        &mut cross,
                        &mut log,
                    );
                }
            }
        }));
        if playback.is_err() {
            pet.stop();
        }
        thread::sleep(Duration::from_millis(25));
        if let Some(reader) = &mut cross {
            reader.finish(&mut pet, start);
        }
        stop.send(()).unwrap();
        let trace = observer.join().unwrap();
        writeln!(coverage, "{dpi},{}", trace.probes).unwrap();
        coverage.flush().unwrap();
        for (time, previous, next, [n, p, f, b]) in trace.uncertain {
            writeln!(unknown, "{dpi},{time},{previous},{next},{n},{p},{f},{b}").unwrap();
        }
        unknown.flush().unwrap();
        for (before, after, id) in trace.readings {
            writeln!(screen, "{dpi},{before},{after},{id}").unwrap();
        }
        screen.flush().unwrap();
        log.flush().unwrap();
        if let Err(failure) = playback {
            std::panic::resume_unwind(failure);
        }
        println!("B06 observed {plays} sets at {dpi} DPI");
    }
}
