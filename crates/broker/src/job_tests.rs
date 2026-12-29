use super::*;
#[test]
fn f10_active_job_budget_and_monotonic_sequence_exhaustion() {
    let j = Job::new(
        Ticket {
            job: 1,
            revision: 3,
        },
        false,
    );
    j.0.elapsed.store(600_000, Ordering::SeqCst);
    assert_eq!(j.measure().check(), Err(Code::Timeout));
    assert_eq!(j.next_sequence(), Ok(1));
    j.0.sequence.store(u32::MAX - 1, Ordering::SeqCst);
    assert_eq!(j.next_sequence(), Ok(u32::MAX));
    assert_eq!(j.next_sequence(), Err(Code::Limit));
    assert!(j.cancel());
    assert_eq!(j.measure().check(), Err(Code::Cancelled));
}
