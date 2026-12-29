#![no_main]
use libfuzzer_sys::fuzz_target;
use mirelle_core::{PAGE_COUNT, RANGE_LEN, SPANS, pages};

// A scalar parser with an explicit page vector. It does not call production helpers.
fn model(text: &str) -> Option<Vec<u32>> {
    if text.len() > RANGE_LEN {
        return None;
    }
    fn number(input: &str) -> Option<u32> {
        let mut n = 0u32;
        for c in input.trim_matches(' ').bytes() {
            if !c.is_ascii_digit() {
                return None;
            }
            n = 10 * n + u32::from(c - b'0');
            if n > PAGE_COUNT {
                return None;
            }
        }
        (n > 0).then_some(n)
    }
    let mut pages = vec![];
    for (index, word) in text.split(',').enumerate() {
        if index >= SPANS {
            return None;
        }
        let mut nums = word.split('-');
        let first = number(nums.next()?)?;
        let last = match nums.next() {
            None => first,
            Some(x) => number(x)?,
        };
        if nums.next().is_some()
            || last < first
            || pages.len() + (last - first + 1) as usize > PAGE_COUNT as usize
        {
            return None;
        }
        pages.extend(first..=last);
    }
    Some(pages)
}

fuzz_target!(|bytes: &[u8]| {
    let Ok(input) = std::str::from_utf8(bytes) else {
        return;
    };
    let result = pages::extract(input, PAGE_COUNT);
    let reference = model(input);
    assert_eq!(result.is_ok(), reference.is_some());
    if let Ok(parsed) = result {
        let expanded = reference.unwrap();
        assert_eq!(expanded.len(), parsed.total as usize);
        assert!(
            parsed
                .spans
                .iter()
                .flat_map(|s| s.first..=s.last)
                .eq(expanded.iter().copied())
        );
        let mut used = [false; PAGE_COUNT as usize + 1];
        let repeated = expanded
            .into_iter()
            .filter(|&n| std::mem::replace(&mut used[n as usize], true))
            .min();
        assert_eq!(parsed.repeated_page, repeated);
    }
});
