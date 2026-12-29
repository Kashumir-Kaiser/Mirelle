#![cfg_attr(windows, windows_subsystem = "windows")]
#![allow(non_snake_case)]
#[cfg(windows)]
fn main() {
    mirelle_desktop::win::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Mirelle runs on Windows 11 x64. See README.md for cross-build instructions.");
    std::process::exit(1);
}
