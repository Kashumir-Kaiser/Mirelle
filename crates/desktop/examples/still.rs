//! B01/B02 control. Uses the actual reader, drop registration, tray and dialog.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    if std::env::var_os("MIRELLE_LAB_BASELINE").is_none() {
        std::process::exit(2);
    }
    if mirelle_desktop::win::still().is_err() {
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Build this example for x64 Windows.");
    std::process::exit(2);
}
