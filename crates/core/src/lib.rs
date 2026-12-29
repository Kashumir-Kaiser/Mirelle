//! Portable policy. The UI and the broker both derive their view from the same plan.
#![forbid(unsafe_code)]
pub mod diagnostics;
mod guards;
pub mod motion;
pub mod names;
pub mod pages;
pub mod plan;
pub mod state;
pub use plan::{Action, Approval, Document, Entry, Format, Output, Plan, Recipe};

pub const ROWS: usize = 100;
pub const FILE_BYTES: u64 = 256 << 20;
pub const TOTAL_BYTES: u64 = 1 << 30;
pub const RESERVED_BYTES: u64 = 256 << 20;
pub const PAGE_COUNT: u32 = 10_000;
pub const OUTPUTS: usize = 100;
pub const RANGE_LEN: usize = 4096;
pub const SPANS: usize = 1000;
pub const PATH_UNITS: usize = 32767;
pub const SELECTION_BYTES: usize = 1 << 20;
pub const METADATA_BYTES: usize = 1 << 20;
pub const INSPECTION_BYTES: usize = 16 << 20;
pub const CROP: u32 = 1024;
pub const JOB_MEMORY: usize = 768 << 20;

pub type Result<T> = std::result::Result<T, Code>;

macro_rules! codes {
    ($( $case:ident : $label:literal => $message:literal ),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
        pub enum Code { $($case),+ }
        impl Code {
            pub const fn label(self) -> &'static str {
                match self { $(Self::$case => $label),+ }
            }
            pub const fn message(self) -> &'static str {
                match self { $(Self::$case => $message),+ }
            }
        }
    };
}

codes! {
    Unsupported: "UNSUPPORTED" => "Choose a local PDF, PNG or JPEG in a supported format.",
    NotLocal: "NOT_LOCAL" => "Choose a regular file on a local NTFS drive. Make a local copy first.",
    WrongVolume: "DEST_VOLUME" => "Choose a local NTFS folder on the same drive as your profile.",
    Metadata: "METADATA" => "This file has metadata I can’t safely preserve. Choose another copy.",
    Protected: "PDF_PROTECTED" => "Signed or encrypted PDF. Choose an unsigned, unprotected copy.",
    Complex: "PDF_COMPLEX" => "This document has interactive features or revisions. Choose a plain PDF.",
    Tagged: "PDF_TAGGED" => "This would lose the document’s reading structure. Try compression instead.",
    Busy: "SOURCE_BUSY" => "Close the file in the other app and try again.",
    Changed: "SOURCE_CHANGED" => "The file changed. Refresh the list and review it again.",
    Limit: "LIMIT" => "This job exceeds a safety limit. Try fewer or smaller files.",
    TooMany: "TOO_MANY" => "Choose up to 100 files, including repeats.",
    FileSize: "FILE_SIZE" => "Use files up to 256 MiB each and 1 GiB in total.",
    PageLimit: "PAGE_LIMIT" => "Select up to 10,000 pages in total, including repeats.",
    ImageLimit: "IMAGE_LIMIT" => "Choose an image up to 32 MP and 16,384 pixels per side.",
    NoSpace: "NO_SPACE" => "Free some space and try again. Leave at least 256 MiB free.",
    Access: "ACCESS" => "Access denied or file unavailable. Check permissions or choose another location.",
    PdfWarning: "PDF_WARNING" => "The PDF needs repair. Try exporting a fresh copy.",
    Codec: "CODEC_FAILED" => "I couldn’t process this file. Try another copy.",
    Invalid: "INVALID_OUTPUT" => "I couldn’t verify the result. No copy was saved.",
    Isolation: "ISOLATION" => "Windows couldn’t start the protected worker. Check application restrictions and try again.",
    Protocol: "PROTOCOL" => "Unexpected worker response. Try again or repair the installation.",
    Worker: "WORKER_EXIT" => "The worker stopped. Try a smaller file or repair the installation.",
    Timeout: "TIMEOUT" => "Processing took too long. Try a smaller selection.",
    NameTaken: "NAME_TAKEN" => "This name is already in use. Choose a new name.",
    BadName: "BAD_NAME" => "Choose a valid new name with the expected extension.",
    Destination: "DEST_CHANGED" => "This folder changed or isn’t available. Choose another folder.",
    NoSavings: "NO_SAVINGS" => "No smaller copies. Originals unchanged.",
    Cancelled: "CANCELLED" => "Cancelled. Your originals are unchanged.",
    Cleanup: "CLEANUP_PENDING" => "Temporary files need attention. Close other copies of Mirelle and try again.",
    Unknown: "RESULT_UNKNOWN" => "Check the destination before trying again.",
    Tray: "TRAY" => "The tray icon is unavailable. Right-click Mirelle for controls.",
    Art: "ART" => "Character artwork is unavailable. Use the tray to continue.",
    Prefs: "PREFS" => "Settings couldn’t be saved. Check your profile permissions.",
    Internal: "INTERNAL" => "I couldn’t complete that step. Please try again.",
    Choice: "CHOICE" => "Review your selection before continuing.",
    Repeat: "REPEAT" => "This selection contains repeated files or pages. Review the order.",
    Lossy: "LOSSY" => "Confirm that the new copy may lose detail.",
    Range: "RANGE" => "Enter page numbers or ascending ranges, for example 1, 3-5.",
    Cut: "CUT" => "Use a different cut after a page before the last page.",
    Quality: "QUALITY" => "Enter a JPEG quality from 1 to 100.",
    NoSandbox: "SANDBOX_UNAVAILABLE" => "Wine cannot provide the Windows AppContainer required to process files. Open Mirelle on Windows 11.",
    StreamCheck: "STREAM_CHECK" => "This system cannot check file streams. Use a local NTFS drive on Windows 11.",
}

impl std::fmt::Display for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}
impl std::error::Error for Code {}

/// Only a closed code crosses an error boundary. Never forward file paths or stderr.
impl From<std::io::Error> for Code {
    fn from(error: std::io::Error) -> Self {
        use std::io::ErrorKind::*;
        match error.kind() {
            AlreadyExists => Self::NameTaken,
            StorageFull | QuotaExceeded => Self::NoSpace,
            TimedOut => Self::Timeout,
            WouldBlock => Self::Busy,
            _ if cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33)) => Self::Busy,
            _ => Self::Access,
        }
    }
}

pub const fn valid_dimensions(width: u32, height: u32) -> bool {
    width != 0
        && height != 0
        && width <= 16_384
        && height <= 16_384
        && width as u64 * height as u64 <= 32_000_000
}

pub fn checked_buffer(
    width: u32,
    height: u32,
    stride: u32,
    bytes_per_pixel: u32,
    bytes: usize,
) -> Result<usize> {
    if !valid_dimensions(width, height)
        || !(1..=4).contains(&bytes_per_pixel)
        || stride < width * bytes_per_pixel
    {
        return Err(Code::ImageLimit);
    }
    let need = (height as u64) * stride as u64;
    if need > bytes as u64 || need > JOB_MEMORY as u64 {
        return Err(Code::ImageLimit);
    }
    Ok(need as usize)
}

pub fn savings(input: u64, output: u64) -> Result<Option<u64>> {
    if output == 0 || input == 0 {
        return Err(Code::Invalid);
    }
    Ok((output < input).then(|| input - output))
}

pub fn size(bytes: u64) -> String {
    if bytes >= 1 << 20 {
        format!("{:.1} MiB", bytes as f64 / 1048576.)
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.)
    } else {
        format!("{bytes} B")
    }
}

pub fn saving_label(input: u64, output: u64) -> String {
    match savings(input, output) {
        Ok(Some(saved)) => {
            let pct = 100. * saved as f64 / input as f64;
            let pct = if pct < 0.1 {
                "<0.1".to_owned()
            } else {
                format!("{pct:.1}")
            };
            format!("{saved} bytes smaller ({pct}%)")
        }
        Ok(None) => "Skipped · no size reduction".into(),
        Err(_) => "Invalid result".into(),
    }
}

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod tests;
