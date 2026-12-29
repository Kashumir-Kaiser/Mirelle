#![no_main]
use libfuzzer_sys::fuzz_target;
use mirelle_core::{Format, names};

fuzz_target!(|bytes: &[u8]| {
    let Ok(input) = std::str::from_utf8(bytes) else {
        return;
    };
    let printable = names::display(input);
    assert_eq!(names::display(&printable), printable);
    assert!(printable.chars().all(|c| !c.is_control()));
    for fmt in [
        None,
        Some(Format::Pdf),
        Some(Format::Png),
        Some(Format::Jpeg),
    ] {
        if names::validate(input, fmt).is_ok() {
            assert!(!input.is_empty() && input.encode_utf16().count() <= 255);
            assert!(!input.contains(['/', '\\', ':', '\0']));
            assert!(!input.ends_with([' ', '.']));
            assert_eq!(printable, input);
            let next = names::numbered(input, fmt.is_none(), 2);
            if input.encode_utf16().count() < 255 {
                assert_ne!(input, next);
            }
            assert!(next.encode_utf16().count() <= 255);
            assert!(names::validate(&next, fmt).is_ok());
        }
    }
});
