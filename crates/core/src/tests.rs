use super::guards;

#[test]
fn u07_guard_rejects_out_of_range_and_overflow_without_changing_the_prefix() {
    let mut spans = vec![(1, 3)];
    for (total, first, last, slots, limit) in [
        (3, 1, 1, 1, 9),
        (3, 0, 1, 2, 9),
        (3, 8, 7, 2, 9),
        (3, 4, 10, 2, 9),
        (3, 1, 7, 2, 9),
        (u32::MAX, 1, 1, 2, u32::MAX),
        (3, 1, u32::MAX, 2, u32::MAX),
    ] {
        assert_eq!(
            guards::append(&mut spans, (first, last), total, first, last, slots, limit),
            None
        );
        assert_eq!(spans, [(1, 3)]);
    }
    assert_eq!(guards::append(&mut spans, (4, 9), 3, 4, 9, 2, 9), Some(9));
    assert_eq!(spans, [(1, 3), (4, 9)]);
}
