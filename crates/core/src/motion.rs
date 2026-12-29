//! Discrete frame clock. Holding a pose never needs a timer.
#[path = "clips.rs"]
mod clips;
pub use clips::{CLIPS, FRAME_MS, Pose};

/// Minimum separation for successful submissions within one timed clip.
pub const MIN_SUBMISSION_MS: u64 = 35;

impl Pose {
    pub const fn frames(self) -> u8 {
        CLIPS[self as usize].2
    }
    pub const fn still(self) -> (Self, u8) {
        if matches!(self, Self::Saved) {
            (Self::Read, 0)
        } else {
            (self, self.frames() - 1)
        }
    }
}

#[derive(Debug, Default, Clone, Copy, Eq, PartialEq)]
pub struct Player {
    pub frame: (Pose, u8),
    start_ms: u64,
    earliest_ms: u64,
    generation: usize,
    playing: bool,
}

impl Player {
    pub fn play(&mut self, pose: Pose, now_ms: u64, animate: bool) {
        self.generation = self.generation.wrapping_add(1).max(1);
        self.start_ms = now_ms;
        self.earliest_ms = now_ms;
        self.playing = animate && pose.frames() > 1;
        self.frame = if self.playing {
            (pose, 0)
        } else {
            pose.still()
        };
    }
    pub fn settle(&mut self) {
        self.playing = false;
        self.frame = self.frame.0.still();
    }
    pub fn timer(&self) -> Option<usize> {
        self.playing.then_some(self.generation)
    }
    /// A slow submission can leave a second timer message already waiting.
    /// Give this drawing two 60 Hz refresh periods plus rounding margin.
    /// Only the same clip waits. Interruptions and new poses take priority.
    pub fn submitted(&mut self, completed_ms: u64) {
        if self.playing {
            self.earliest_ms = completed_ms.saturating_add(MIN_SUBMISSION_MS);
        }
    }
    /// Reset the timer against the original timeline after a delayed tick.
    /// We do not add a full frame of delay to every late submission.
    pub fn next_timer(&self, now_ms: u64) -> Option<(usize, u32)> {
        let id = self.timer()?;
        let frame_end = (u64::from(self.frame.1) + 1) * u64::from(FRAME_MS);
        let due = self
            .start_ms
            .saturating_add(frame_end)
            .max(self.earliest_ms);
        let wait = due.saturating_sub(now_ms).clamp(1, u64::from(FRAME_MS));
        Some((id, wait as u32))
    }
    /// A05 ends on the exact A01 artwork. Give those pixels one identity
    /// so the transition to the hold never queues a duplicate submission.
    pub fn drawing(&self) -> (Pose, u8) {
        if self.frame == (Pose::Saved, Pose::Saved.frames() - 1) {
            Pose::Read.still()
        } else {
            self.frame
        }
    }
    pub fn tick(&mut self, id: usize, now_ms: u64) -> bool {
        if self.timer() != Some(id) || now_ms < self.earliest_ms {
            return false;
        }
        let displayed = self.drawing();
        let old = self.frame;
        let elapsed = now_ms.saturating_sub(self.start_ms) / u64::from(FRAME_MS);
        if elapsed >= old.0.frames() as u64 {
            self.settle();
        } else {
            self.frame.1 = elapsed as u8;
            if self.frame.1 + 1 == old.0.frames() && old.0 != Pose::Saved {
                self.playing = false;
            }
        }
        self.drawing() != displayed
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

pub fn dip(n: i32, dpi: u32) -> i32 {
    ((n as i64 * dpi as i64 + 48) / 96) as i32
}

impl Bounds {
    pub fn pet(self, dpi: u32) -> Self {
        let size = dip(192, dpi).min(self.width).min(self.height);
        let inset = dip(12, dpi).min(self.width - size).min(self.height - size);
        Self {
            x: self.x + inset,
            y: self.y + self.height - size - inset,
            width: size,
            height: size,
        }
    }

    pub fn bubble(self, dpi: u32, width: i32, height: i32) -> Self {
        let pet = self.pet(dpi);
        let gap = dip(8, dpi);
        let (width, height) = (width.min(self.width), height.min(self.height));
        let above = pet.y - gap - height;
        let (x, y) = if above >= self.y {
            (pet.x, above)
        } else {
            (pet.x + pet.width + gap, pet.y + pet.height - height)
        };
        Self {
            x: x.clamp(self.x, self.x + self.width - width),
            y: y.clamp(self.y, self.y + self.height - height),
            width,
            height,
        }
    }
}
