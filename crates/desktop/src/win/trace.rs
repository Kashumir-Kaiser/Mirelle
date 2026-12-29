//! Optional engineering provider, confined to the UI apartment. The shipping
//! binary has neither a registration nor a writable trace sink. In a lab build
//! a separately started ETW session must explicitly enable the provider.
use mirelle_core::{diagnostics::Stage, motion::Pose};

#[derive(Clone, Copy)]
#[repr(u8)]
pub(super) enum Activity {
    Intake = 1,
    Process,
    Preview,
    Save,
}

#[derive(Clone, Copy)]
#[cfg_attr(not(feature = "lab-trace"), allow(dead_code))]
pub(super) enum Mark {
    Launch,
    Ready,
    DropEntry,
    Paper,
    Begin(Activity),
    Phase(Stage),
    Finish(Activity, bool),
    Frame(Pose, u8),
    Cancel(bool),
    Stop,
}

pub(super) struct Provider;

impl Provider {
    pub(super) fn start() -> Self {
        #[cfg(feature = "lab-trace")]
        etw::open();
        mark(Mark::Launch);
        Self
    }
}
impl Drop for Provider {
    fn drop(&mut self) {
        mark(Mark::Stop);
        #[cfg(feature = "lab-trace")]
        etw::close();
    }
}

#[inline(always)]
pub(super) fn mark(_value: Mark) {
    #[cfg(test)]
    match _value {
        Mark::Frame(..) => observations::increment(0),
        Mark::Paper => observations::increment(1),
        Mark::Begin(..) => observations::increment(2),
        _ => {}
    }
    #[cfg(feature = "lab-trace")]
    etw::write(_value);
}

#[cfg(test)]
pub(super) mod edits {
    //! B05 measures the first dispatch, layout, control reconciliation and
    //! synchronous paint separately. Keep only the elapsed times, on the UI
    //! thread. No keys, text, file choices or window handles are recorded.
    use std::{
        cell::Cell,
        time::{Duration, Instant},
    };

    #[derive(Clone, Copy)]
    struct Times {
        last: Instant,
        elapsed: [u128; 4],
        after_paint: [Duration; 3],
        next: usize,
    }
    thread_local! {
        static TIMES: Cell<Option<Times>> = const { Cell::new(None) };
    }
    pub(in crate::win) enum Step {
        Dispatch,
        Layout,
        Widgets,
        Paint,
    }
    pub(in crate::win) enum Queue {
        Poll,
        Dispatch,
        Event,
    }
    pub(in crate::win) fn start() {
        assert!(TIMES.get().is_none());
        TIMES.set(Some(Times {
            last: Instant::now(),
            elapsed: [0; 4],
            after_paint: [Duration::ZERO; 3],
            next: 0,
        }));
    }
    pub(in crate::win) fn done(step: Step) {
        if let Some(mut t) = TIMES.get() {
            let index = step as usize;
            // Any subsequent redraw in this pump belongs to the remainder.
            if t.next == 4 {
                return;
            }
            assert_eq!(index, t.next);
            let now = Instant::now();
            t.elapsed[index] = now.duration_since(t.last).as_micros();
            t.last = now;
            t.next += 1;
            TIMES.set(Some(t));
        }
    }
    /// From the end of the first synchronous paint, split the rest of
    /// the pump into polling Windows, dispatch and app event handling.
    /// No message or payload is recorded.
    pub(in crate::win) fn queued(stage: Queue) {
        if let Some(mut times) = TIMES.get()
            && times.next == 4
        {
            let now = Instant::now();
            times.after_paint[stage as usize] += now.duration_since(times.last);
            times.last = now;
            TIMES.set(Some(times));
        }
    }
    pub(in crate::win) fn finish() -> ([u128; 4], [u128; 3]) {
        let times = TIMES.take().expect("B05 measurement was not started");
        assert_eq!(times.next, 4, "Editor did not complete the update");
        (times.elapsed, times.after_paint.map(|d| d.as_micros()))
    }
}

#[cfg(test)]
pub(super) mod observations {
    use std::cell::Cell;
    thread_local! {
        static TOTALS: Cell<[u64; 5]> = const { Cell::new([0; 5]) };
        static ACTION_PAINTS: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
    }
    pub(in crate::win) fn action_paint(matches_enabled_state: bool) {
        let (all, stale) = ACTION_PAINTS.get();
        ACTION_PAINTS.set((all + 1, stale + u64::from(!matches_enabled_state)));
    }
    pub(in crate::win) fn action_paints() -> (u64, u64) {
        ACTION_PAINTS.take()
    }
    pub(in crate::win) fn increment(index: usize) {
        let mut state = TOTALS.get();
        state[index] += 1;
        TOTALS.set(state);
    }
    pub(in crate::win) fn take() -> [u64; 5] {
        TOTALS.take()
    }
}

#[cfg(feature = "lab-trace")]
mod etw {
    use super::*;
    use std::{cell::Cell, ptr::null};
    use windows_sys::{Win32::System::Diagnostics::Etw::*, core::GUID};

    const ID: GUID = GUID::from_u128(0xe98524cb_68e2_4cc2_a35c_856a9ced37f1);
    const LEVEL: u8 = 4;
    const KEYWORD: u64 = 1;
    thread_local! {
        static HANDLE:Cell<REGHANDLE>=const{Cell::new(0)};
        static SEQ:Cell<u64>=const{Cell::new(0)};
    }

    pub(super) fn open() {
        let mut reg = 0;
        // SAFETY: ID is static. No callback or foreign context is registered.
        if unsafe { EventRegister(&ID, None, null(), &mut reg) } == 0 {
            HANDLE.set(reg);
            SEQ.set(0);
        }
    }
    pub(super) fn close() {
        let reg = HANDLE.replace(0);
        if reg != 0 {
            // SAFETY: the registration resides on the owner thread only.
            unsafe {
                EventUnregister(reg);
            }
        }
    }
    fn fields(m: Mark) -> (u8, u8, u8) {
        match m {
            Mark::Launch => (1, 0, 0),
            Mark::Ready => (2, 0, 0),
            Mark::DropEntry => (3, 0, 0),
            Mark::Paper => (4, 0, 0),
            Mark::Begin(a) => (5, a as u8, 0),
            Mark::Phase(s) => (
                6,
                match s {
                    Stage::Inspect => 1,
                    Stage::Worker => 2,
                    Stage::Validate => 3,
                    Stage::Publish => 4,
                    Stage::Cleanup => 5,
                    _ => 0,
                },
                0,
            ),
            Mark::Finish(a, ok) => (7, a as u8, ok as u8),
            Mark::Frame(p, i) => (8, p as u8, i),
            Mark::Cancel(accepted) => (9, accepted as u8, 0),
            Mark::Stop => (10, 0, 0),
        }
    }
    pub(super) fn write(m: Mark) {
        let handle = HANDLE.get();
        // SAFETY: a live nonzero handle belongs to this thread. EventWriteString
        // copies the terminated message before return. Trace errors must never
        // affect user actions, missing sequence numbers invalidate a lab trial.
        if handle == 0 || !unsafe { EventProviderEnabled(handle, LEVEL, KEYWORD) } {
            return;
        }
        let seq = SEQ.get().saturating_add(1);
        SEQ.set(seq);
        let (id, a, b) = fields(m);
        let text = super::super::wide(&format!("MIRELLE,1,{seq},{id},{a},{b}"));
        unsafe {
            EventWriteString(handle, LEVEL, KEYWORD, text.as_ptr());
        }
    }
    #[test]
    fn d10_etw_schema_is_closed() {
        assert_eq!(fields(Mark::Phase(Stage::Inspect)), (6, 1, 0));
        assert_eq!(fields(Mark::Phase(Stage::Validate)), (6, 3, 0));
        assert_eq!(fields(Mark::Frame(Pose::Saved, 6)), (8, 4, 6));
        assert_eq!(fields(Mark::Finish(Activity::Save, true)), (7, 4, 1));
    }
}
