//! Bounded checks use the production move, arithmetic, animation and gate operations.
//! The environment supplies codec and OS decisions, not file contents.
use super::*;
use state::{Event, Gate, Phase, Ticket};

fn any_pose() -> motion::Pose {
    let index = usize::from(kani::any::<u8>());
    kani::assume(index < motion::CLIPS.len());
    motion::CLIPS[index].0
}

/// Include arbitrarily late submissions, even after the clip would normally
/// have ended. Only require that the remaining hold fits the clock.
#[kani::proof]
fn a_submitted_drawing_cannot_flash() {
    use motion::{FRAME_MS, MIN_SUBMISSION_MS, Player, Pose};
    let pose = any_pose();
    let frame = kani::any::<u8>();
    kani::assume(pose.frames() > 1 && frame < pose.frames());
    kani::assume(pose == Pose::Saved || frame + 1 < pose.frames());
    let start = kani::any::<u64>();
    let completed = kani::any::<u64>();
    kani::assume(completed <= u64::MAX - MIN_SUBMISSION_MS);
    kani::assume(start <= completed && completed - start >= u64::from(frame) * u64::from(FRAME_MS));
    let age = u64::from(kani::any::<u8>());
    kani::assume(age < MIN_SUBMISSION_MS);
    let now = completed + age;

    let mut player = Player::default();
    player.play(pose, start, true);
    // Cover every live drawing, independent of how many callbacks were skipped.
    player.frame.1 = frame;
    player.submitted(completed);
    let snapshot = player;
    let (id, delay) = player.next_timer(now).unwrap();
    assert!(u64::from(delay) >= MIN_SUBMISSION_MS - age);
    assert!(delay <= FRAME_MS);
    assert!(!player.tick(id, now));
    assert!(player == snapshot);
    kani::cover!(pose == Pose::Saved && frame == 6 && completed - start == 705 && age == 1);
    kani::cover!(pose == Pose::Turn && frame == 4 && age == MIN_SUBMISSION_MS - 1);
}

/// Choose the slot and phase independently of the player clock. A delayed
/// callback should go straight to the live drawing, including the final hold.
#[kani::proof]
fn a_late_tick_skips_expired_drawings() {
    use motion::{FRAME_MS, MIN_SUBMISSION_MS, Player, Pose};
    let pose = any_pose();
    kani::assume(pose.frames() > 1);
    let slot = u64::from(kani::any::<u16>());
    let phase = u64::from(kani::any::<u8>());
    kani::assume(phase < u64::from(FRAME_MS));
    let elapsed = slot * u64::from(FRAME_MS) + phase;
    kani::assume(elapsed >= MIN_SUBMISSION_MS);
    let start = kani::any::<u64>();
    kani::assume(start <= u64::MAX - elapsed);
    let mut player = Player::default();
    player.play(pose, start, true);
    player.submitted(start);
    let previous = player.drawing();
    let id = player.timer().unwrap();
    let changed = player.tick(id, start + elapsed);
    let finished = slot >= u64::from(pose.frames());
    let target = if finished {
        pose.still()
    } else {
        (pose, slot as u8)
    };
    assert!(player.frame == target);
    assert!(changed == (previous != player.drawing()));
    if finished || (pose != Pose::Saved && slot + 1 == u64::from(pose.frames())) {
        assert!(player.timer().is_none());
    }
    if pose == Pose::Saved && slot + 1 >= u64::from(pose.frames()) {
        assert!(player.drawing() == (Pose::Read, 0));
    }
    kani::cover!(pose == Pose::Turn && elapsed == 350 && player.frame.1 == 3);
    kani::cover!(pose == Pose::Saved && elapsed == 705 && player.drawing() == (Pose::Read, 0));
    kani::cover!(pose == Pose::Look && finished);
}

#[kani::proof]
fn a_stale_timer_cannot_revive_a_gesture() {
    use motion::{Player, Pose};
    let mut player = Player::default();
    player.play(Pose::Saved, 0, true);
    let stale = player.timer().unwrap();
    let time = kani::any::<u64>();
    player.submitted(time);
    let replacement = any_pose();
    let animate = kani::any::<bool>();
    player.play(replacement, time, animate);
    let snapshot = player;
    assert!(!player.tick(stale, kani::any()));
    assert!(player == snapshot);
    if !animate || replacement.frames() == 1 {
        assert!(player.frame == replacement.still() && player.timer().is_none());
    } else {
        assert!(player.frame == (replacement, 0));
        assert!(player.timer().is_some());
    }
    player.settle();
    assert!(player.frame == replacement.still());
    assert!(player.next_timer(kani::any()).is_none());
    assert!(!player.tick(kani::any(), kani::any()));
    kani::cover!(animate && replacement == Pose::Turn);
    kani::cover!(!animate && replacement == Pose::Saved);
}

#[kani::proof]
#[kani::unwind(10)]
fn move_preserves_occurrences() {
    let mut a = [(0u8, 0u8); 6];
    let len = usize::from(kani::any::<u8>());
    let from = usize::from(kani::any::<u8>());
    let to = usize::from(kani::any::<u8>());
    kani::assume((1..=6).contains(&len) && from < len && to < len);
    for (index, x) in a.iter_mut().enumerate() {
        *x = (index as u8, kani::any());
    }
    let old = a;
    let moved = plan::move_row(&mut a[..len], from, to);
    assert_eq!(moved, from != to);
    for i in 0..6 {
        let expected = if i == to {
            from
        } else if from <= i && i < to {
            i + 1
        } else if to < i && i <= from {
            i - 1
        } else {
            i
        };
        assert!(a[i] == old[expected]);
    }
    kani::cover!(len == 6 && from == 0 && to == 5 && old[0].1 == old[5].1);
}

#[kani::proof]
fn buffer_matches_wide_model() {
    let w: u32 = kani::any();
    let h: u32 = kani::any();
    let stride: u32 = kani::any();
    let channels: u32 = kani::any();
    let available: usize = kani::any();
    let total = (h as u128) * (stride as u128);
    let fits = w > 0
        && h > 0
        && w <= 16_384
        && h <= 16_384
        && (w as u128) * (h as u128) <= 32_000_000
        && channels > 0
        && channels <= 4
        && (stride as u128) >= (w as u128) * (channels as u128)
        && total <= available as u128
        && total <= JOB_MEMORY as u128;
    let result = checked_buffer(w, h, stride, channels, available);
    assert!(result.is_ok() == fits);
    if let Ok(size) = result {
        assert!(size as u128 == total);
    }
    kani::cover!(fits && channels == 4);
}

#[kani::proof]
#[kani::unwind(10)]
fn one_approved_publication_per_job() {
    // New tickets represent a retry after a failed or cancelled job.
    let first = Ticket {
        job: 1,
        revision: 3,
    };
    let second = Ticket {
        job: 2,
        revision: 4,
    };
    let compare: bool = kani::any();
    let mut gate = Gate::new(first, compare);
    let mut cancelled = false;
    let mut validated = false;
    let mut approved = !compare;
    let mut published = false;
    for _ in 0..8 {
        let ticket = if kani::any() { first } else { second };
        let kind: u8 = kani::any();
        if kind == 7
            && gate.ticket() == first
            && matches!(gate.phase(), Phase::Cancelled | Phase::Failed)
        {
            gate = Gate::new(second, compare);
            validated = false;
            cancelled = false;
            approved = !compare;
            continue;
        }
        let event = match kind {
            0 => Event::Validated,
            1 => Event::Approve,
            2 => Event::BeginSave,
            3 => Event::Collision,
            4 => Event::Saved,
            5 => Event::Cancel,
            _ => Event::Fail,
        };
        let before = gate;
        let accepted = gate.apply(ticket, event);
        if ticket != before.ticket() {
            assert!(!accepted && gate == before);
        }
        if accepted {
            assert!(ticket == gate.ticket());
            match event {
                Event::Validated => validated = true,
                Event::Approve => approved = true,
                Event::Collision => approved = false,
                Event::Cancel => cancelled = true,
                Event::BeginSave => assert!(approved && validated && !cancelled && !published),
                Event::Saved => {
                    assert!(!published && approved && validated && !cancelled);
                    published = true;
                }
                Event::Fail => {}
            }
        }
        assert!(!(cancelled && published));
        kani::cover!(cancelled);
        kani::cover!(published && compare);
        kani::cover!(published && gate.ticket() == second);
    }
}
