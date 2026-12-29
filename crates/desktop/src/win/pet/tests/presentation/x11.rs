//! Optional B06 observer on a private Linux test display. Windows uses
//! the GDI observer independently. No file polling during a timed clip.
use super::*;
use std::{
    io::Read,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) struct CrossCheck {
    dir: PathBuf,
    clocks: BufWriter<fs::File>,
    leads: BufWriter<fs::File>,
    requests: fs::File,
    replies: fs::File,
    clip: usize,
    trial: usize,
}

impl CrossCheck {
    pub(super) fn prepare(root: &Path, dpi: u32, area: Bounds) -> Option<Self> {
        if std::env::var("MIRELLE_X11_OBSERVER").as_deref() != Ok("1") {
            return None;
        }
        let dir = root.join(dpi.to_string());
        fs::create_dir(&dir).unwrap();
        let side = area.width as usize;
        let scale = Scale::new(side).unwrap();
        let mut art = fs::File::create_new(dir.join("reference.bgra")).unwrap();
        let mut pixels = vec![0; side * side * 4];
        for index in 0..19 {
            scale.draw(ART, index, &mut pixels).unwrap();
            art.write_all(&pixels).unwrap();
        }
        let mut location = fs::File::create_new(dir.join("area.txt")).unwrap();
        writeln!(location, "{} {} {}", area.x, area.y, side).unwrap();
        let mut clocks = BufWriter::new(fs::File::create_new(dir.join("app-clock.csv")).unwrap());
        writeln!(clocks, "begin_us,unix_us,end_us").unwrap();
        let mut leads = BufWriter::new(fs::File::create_new(dir.join("app-leads.csv")).unwrap());
        writeln!(leads, "clip,trial,begin_us,ack_us").unwrap();
        // Give each direction one sequential byte stream. The private X11
        // client opens its own handles before it signals readiness.
        let requests = fs::File::create_new(dir.join("lead-requests.txt")).unwrap();
        let replies = fs::File::create_new(dir.join("lead-replies.txt")).unwrap();
        Some(Self {
            dir,
            clocks,
            leads,
            requests,
            replies,
            clip: 0,
            trial: 0,
        })
    }

    pub(super) fn start(&mut self, pet: &mut Pet, zero: Instant) {
        self.anchor(zero);
        replay::signal(&self.dir, "start", "ready", pet);
    }

    pub(super) fn finish(&mut self, pet: &mut Pet, zero: Instant) {
        replay::signal(&self.dir, "done", "ended", pet);
        self.anchor(zero);
        self.clocks.flush().unwrap();
        self.leads.flush().unwrap();
    }

    pub(super) fn begin_clip(&mut self, zero: Instant) {
        self.anchor(zero);
        self.clip += 1;
    }

    pub(super) fn lead_in(&mut self, pet: &mut Pet, zero: Instant, deadline: u128) -> u128 {
        // Acknowledge the first subsequent read unconditionally. Its ID
        // and timestamp must still pass the independent audit.
        self.trial += 1;
        let begin = zero.elapsed().as_micros();
        // Opening and checking paths on every attempt added Wine server
        // calls to the freshness window. Only one request can be pending.
        // Each marker covers a single read, even if its pixels are wrong.
        self.requests.write_all(b"?").unwrap();
        let mut reply = [0];
        while self.replies.read(&mut reply).unwrap() == 0 {
            assert!(
                zero.elapsed().as_micros() < deadline,
                "No X11 read before the pre-roll deadline for clip {}",
                self.clip
            );
            thread::sleep(Duration::from_millis(1));
            drain(pet);
        }
        assert_eq!(&reply, b"!");
        let ack = zero.elapsed().as_micros();
        writeln!(self.leads, "{},{},{begin},{ack}", self.clip, self.trial).unwrap();
        begin
    }

    pub(super) fn anchor(&mut self, zero: Instant) {
        // Bracket the shared wall clock with the independent monotonic
        // counter. Keep all three observations, including any preemption.
        for _ in 0..3 {
            let begin = zero.elapsed().as_micros();
            let epoch = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_micros();
            let end = zero.elapsed().as_micros();
            writeln!(self.clocks, "{begin},{epoch},{end}").unwrap();
        }
    }
}
