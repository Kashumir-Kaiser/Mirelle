#![no_main]
use libfuzzer_sys::fuzz_target;
use mirelle_core::METADATA_BYTES;
#[path = "../../crates/worker/src/image/metadata.rs"]
mod metadata;

fuzz_target!(|bytes: &[u8]| {
    if metadata::profile(bytes).is_ok() {
        assert!((132..=METADATA_BYTES).contains(&bytes.len()));
        assert_eq!(&bytes[0..4], &(bytes.len() as u32).to_be_bytes());
        assert_eq!(&bytes[16..20], b"RGB ");
        assert_eq!(&bytes[36..40], b"acsp");
        let word = |p| u32::from_be_bytes(bytes[p..p + 4].try_into().unwrap()) as u64;
        let tags = word(128);
        assert!(132 + 12 * tags <= bytes.len() as u64);
        for i in 0..tags as usize {
            let start = word(136 + i * 12);
            let length = word(140 + i * 12);
            assert!(start >= 132 + 12 * tags && start + length <= bytes.len() as u64);
        }
    }
    if let Ok(orientation) = metadata::exif(bytes) {
        assert!((14..=METADATA_BYTES).contains(&bytes.len()));
        assert!((1..=8).contains(&orientation));
        let little = &bytes[..2] == b"II";
        let word = |p| {
            let b = bytes[p..p + 2].try_into().unwrap();
            if little {
                u16::from_le_bytes(b)
            } else {
                u16::from_be_bytes(b)
            }
        };
        let p = bytes[4..8].try_into().unwrap();
        let start = if little {
            u32::from_le_bytes(p)
        } else {
            u32::from_be_bytes(p)
        } as usize;
        let expected = (0..word(start) as usize)
            .map(|i| start + 2 + i * 12)
            .find(|&p| word(p) == 0x112)
            .map(|p| word(p + 8))
            .unwrap_or(1);
        assert_eq!(orientation as u16, expected);
    }
});
