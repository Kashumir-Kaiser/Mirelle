use super::*;

fn folded(s: &str) -> Vec<u16> {
    let mut result = display(&s.encode_utf16().collect::<Vec<_>>());
    assert_eq!(result.pop(), Some(0));
    result
}

#[test]
fn exact_order_length_grammar_and_selection() {
    for n in [1, 9, 36, 130, 144, 145, 199, 500, 999, 1000] {
        let text = (1..=n).map(|v| v.to_string()).collect::<Vec<_>>().join(",");
        let screen = folded(&text);
        let roundtrip = value(&screen);
        assert!(screen.len() < CAP);
        assert_eq!(text, roundtrip);
        assert_eq!(folded(&String::from_utf16(&screen).unwrap()), screen);
        assert_eq!(offset(&screen, text.len()), screen.len());
        for (i, b) in text.bytes().enumerate().step_by(17) {
            assert_eq!(screen[offset(&screen, i)], u16::from(b));
        }
        assert_eq!(
            mirelle_core::pages::extract(&text, 10000),
            mirelle_core::pages::extract(&roundtrip, 10000)
        );
    }
}

#[test]
fn invalid_text_cannot_join_pages_across_a_line_or_hide_overflow() {
    for s in [
        "1\r\r\n2",
        "1,\r\n2",
        "1,\n2",
        "1,2\r3",
        "1,\r\r\n,2",
        "1,\r\r\n",
    ] {
        assert!(mirelle_core::pages::extract(&value(&folded(s)), 10000).is_err());
    }
    let original = "1,\r\r\n200,3";
    let screen = folded(original);
    assert_eq!(value(&screen), "1,200,3");
    assert_eq!(offset(&screen, 2), 5);
    assert_eq!(offset(&screen, 5), 8);
    assert_eq!(offset(&screen, usize::MAX), screen.len());
    assert!(!continues(&screen, usize::MAX));
    for part in ["0", ",", "1,", "2-4,", "2000, ", "📘,"] {
        let mut units: Vec<_> = part.encode_utf16().cycle().take(RANGE_LEN).collect();
        let mut shown = display(&units);
        shown.pop();
        assert!(shown.len() < CAP);
        assert_eq!(value(&shown), String::from_utf16_lossy(&units));
        units.push(49);
        let mut excess = display(&units);
        excess.pop();
        assert!(value(&excess).len() > RANGE_LEN);
    }
    let huge = folded(&original.repeat(CAP));
    assert_eq!(huge.len(), CAP);
    assert_eq!(offset(&huge, CAP + 1), CAP);
    assert!(mirelle_core::pages::extract(&value(&huge), 10000).is_err());
}
