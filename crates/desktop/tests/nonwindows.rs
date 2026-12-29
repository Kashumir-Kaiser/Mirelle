//! The development build on unsupported hosts must stop before accepting files.
#![cfg(not(windows))]

use std::process::Command;

#[test]
fn wrong_platform_fails_with_guidance_without_echoing_any_argument() {
    for args in [&[][..], &["PRIVATE-PACKET-CANARY.pdf", "PRIVATE-NAME.png"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_Mirelle"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert_eq!(
            output.stderr,
            b"Mirelle runs on Windows 11 x64. See README.md for cross-build instructions.\n"
        );
    }
}
