use mirelle_core::{
    Code, Result,
    diagnostics::Stage,
    state::{Event, Gate, Phase, Ticket},
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug)]
pub struct Progress {
    pub ticket: Ticket,
    pub stage: Stage,
    /// Zero-based index within the selection.
    pub index: usize,
    pub count: usize,
    pub elapsed_ms: u64,
}

struct State {
    gate: Mutex<Gate>,
    sequence: AtomicU32,
    elapsed: AtomicU64,
    row: AtomicU32,
}

#[derive(Clone)]
pub struct Job(Arc<State>, bool, Option<mirelle_wire::Crop>);

impl Job {
    pub fn new(ticket: Ticket, compare: bool) -> Self {
        Self(
            Arc::new(State {
                gate: Mutex::new(Gate::new(ticket, compare)),
                sequence: AtomicU32::new(0),
                elapsed: AtomicU64::new(0),
                row: AtomicU32::new(u32::MAX),
            }),
            compare,
            None,
        )
    }

    /// Suggest the first displayed fit before starting a comparison.
    /// The broker independently checks eligibility against the plan.
    pub fn with_first_fit(mut self, fit: mirelle_wire::Crop) -> Self {
        self.2 = Some(fit);
        self
    }

    pub(crate) fn first_fit(&self) -> Option<mirelle_wire::Crop> {
        self.2
    }

    pub fn compare(&self) -> bool {
        self.1
    }
    pub fn ticket(&self) -> Ticket {
        self.0.gate.lock().unwrap().ticket()
    }
    pub fn phase(&self) -> Phase {
        self.0.gate.lock().unwrap().phase()
    }
    pub fn row(&self) -> Option<usize> {
        let i = self.0.row.load(Ordering::SeqCst);
        (i != u32::MAX).then_some(i as usize)
    }
    pub(crate) fn set_row(&self, i: Option<usize>) {
        self.0
            .row
            .store(i.map(|i| i as u32).unwrap_or(u32::MAX), Ordering::SeqCst);
    }
    pub fn cancel(&self) -> bool {
        self.transition(Event::Cancel).is_ok()
    }

    pub(crate) fn transition(&self, event: Event) -> Result<()> {
        let mut gate = self.0.gate.lock().unwrap();
        let ticket = gate.ticket();
        if gate.apply(ticket, event) {
            Ok(())
        } else if gate.phase() == Phase::Cancelled {
            Err(Code::Cancelled)
        } else {
            Err(Code::Protocol)
        }
    }
    /// Count actual worker requests in a single-job measurement.
    #[cfg(feature = "lab-counters")]
    pub fn worker_requests(&self) -> u32 {
        self.0.sequence.load(Ordering::SeqCst)
    }

    pub(crate) fn next_sequence(&self) -> Result<u32> {
        self.0
            .sequence
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |s| s.checked_add(1))
            .map(|i| i + 1)
            .map_err(|_| Code::Limit)
    }
    pub(crate) fn measure(&self) -> Budget<'_> {
        Budget {
            job: self,
            start: Clock::start(),
        }
    }
    pub fn elapsed_ms(&self) -> u64 {
        self.0.elapsed.load(Ordering::Relaxed)
    }
    pub(crate) fn check(&self) -> Result<()> {
        match self.phase() {
            Phase::Cancelled => Err(Code::Cancelled),
            Phase::Running | Phase::Ready | Phase::Comparing => Ok(()),
            _ => Err(Code::Protocol),
        }
    }
}

pub(crate) struct Budget<'a> {
    pub job: &'a Job,
    start: Clock,
}
impl Budget<'_> {
    pub fn check(&self) -> Result<()> {
        self.job.check()?;
        if self.elapsed_ms() >= 600_000 {
            return Err(Code::Timeout);
        }
        Ok(())
    }
    fn elapsed_ms(&self) -> u64 {
        self.job
            .elapsed_ms()
            .saturating_add(self.start.elapsed().as_millis() as u64)
    }
    pub fn progress(&self, stage: Stage, index: usize, count: usize) -> Progress {
        Progress {
            ticket: self.job.ticket(),
            stage,
            index,
            count,
            elapsed_ms: self.elapsed_ms(),
        }
    }
}
impl Drop for Budget<'_> {
    fn drop(&mut self) {
        self.job
            .0
            .elapsed
            .fetch_add(self.start.elapsed().as_millis() as u64, Ordering::Relaxed);
    }
}

/// Windows' unbiased clock excludes suspension. A review screen holds no budget guard.
pub(crate) struct Clock {
    instant: Instant,
    #[cfg(windows)]
    tick: Option<u64>,
}
impl Clock {
    pub fn start() -> Self {
        Self {
            instant: Instant::now(),
            #[cfg(windows)]
            tick: crate::platform::active_time(),
        }
    }
    pub fn elapsed(&self) -> Duration {
        #[cfg(windows)]
        if let (Some(a), Some(b)) = (self.tick, crate::platform::active_time()) {
            return Duration::from_micros(b.saturating_sub(a) / 10);
        }
        self.instant.elapsed()
    }
}

#[cfg(test)]
#[path = "job_tests.rs"]
mod tests;
