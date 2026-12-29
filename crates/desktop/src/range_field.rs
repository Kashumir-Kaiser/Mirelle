//! Keep layout marks out of the PDF page grammar. The native EDIT soft line
//! separator is CR CR LF. Only a comma may introduce a continuation. Removing
//! a comma can therefore never splice two digits across an unseen separator.
#![forbid(unsafe_code)]

use mirelle_core::RANGE_LEN;

const SOFT: [u16; 3] = [13, 13, 10];
const COMMA: u16 = b',' as u16;
const WIDTH: usize = 36;
// Keep an extra unit to make truncation distinguishable from a valid maximum.
// Even a full string of commas can fit along with all automatic continuations.
pub const CAP: usize = RANGE_LEN + SOFT.len() * (RANGE_LEN / WIDTH) + 1;

pub fn continues(units: &[u16], pos: usize) -> bool {
    pos > 0 && pos < units.len() && units[pos - 1] == COMMA && units[pos..].starts_with(&SOFT)
}

/// NUL-terminated for WM_SETTEXT and EM_REPLACESEL. A native soft break
/// already present on the clipboard must not acquire a second one.
pub fn display(units: &[u16]) -> Vec<u16> {
    let mut visible = Vec::with_capacity(units.len().min(CAP) + 1);
    let mut start = 0;
    for (i, &unit) in units.iter().take(CAP).enumerate() {
        visible.push(unit);
        if unit == COMMA && i + 1 < units.len() {
            if continues(units, i + 1) {
                start = i + 1 + SOFT.len();
            } else if units.len() > WIDTH * 4 && i + 1 >= start + WIDTH {
                visible.extend_from_slice(&SOFT);
                start = i + 1;
            }
        }
    }
    visible.truncate(CAP);
    visible.push(0);
    visible
}

/// Return the logical selection including any invalid characters. The
/// over-limit buffer remains invalid even if it contains many layout marks.
pub fn value(units: &[u16]) -> String {
    if units.len() >= CAP || !units.contains(&SOFT[0]) {
        return String::from_utf16_lossy(units);
    }
    let mut plain = Vec::with_capacity(units.len());
    let mut i = 0;
    while i < units.len() {
        plain.push(units[i]);
        i += 1;
        if continues(units, i) {
            i += SOFT.len();
        }
    }
    String::from_utf16_lossy(&plain)
}

/// Native selection offsets count UTF-16 units including control line breaks.
pub fn offset(units: &[u16], logical: usize) -> usize {
    if units.len() >= CAP {
        return logical.min(units.len());
    }
    let mut i = 0;
    for _ in 0..logical.min(units.len()) {
        if i >= units.len() {
            break;
        }
        i += 1;
        if continues(units, i) {
            i += SOFT.len();
        }
    }
    i
}

#[cfg(test)]
#[path = "range_field_tests.rs"]
mod tests;
