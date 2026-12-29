//! Multiline native page field. Keep the whole list in one accessible EDIT.
//! Soft continuations are a display detail. No page numbers are reformatted.
use super::*;
use crate::range_field::{self, CAP};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::System::{
    DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard},
    Memory::{GlobalLock, GlobalSize, GlobalUnlock},
};

pub(super) fn units(h: HWND) -> Vec<u16> {
    let mut data = vec![0u16; CAP + 1];
    let len = unsafe { GetWindowTextW(h, data.as_mut_ptr(), data.len() as i32) };
    data.truncate(len.max(0) as usize);
    data
}

pub(super) fn text(h: HWND, id: Option<Id>) -> String {
    let data = units(h);
    if id == Some(Id::Range) {
        range_field::value(&data)
    } else {
        String::from_utf16_lossy(&data)
    }
}

// Break on separators instead of in the middle of a normal page or interval.
// Also supplies native Ctrl+Left / Ctrl+Right semantics.
unsafe extern "system" fn word(text: *const u16, pos: i32, len: i32, action: i32) -> i32 {
    if text.is_null() || len <= 0 {
        return 0;
    }
    // SAFETY: EDIT supplies len readable native code units for this callback.
    let s = unsafe { std::slice::from_raw_parts(text, (len as usize).min(CAP)) };
    let sep = |i: usize| matches!(s[i], 32 | 44 | 13 | 10);
    let mut i = (pos.max(0) as usize).min(s.len());
    match action {
        WB_ISDELIMITER => return i32::from(i < s.len() && sep(i)),
        WB_LEFT => {
            while i > 0 && sep(i - 1) {
                i -= 1;
            }
            while i > 0 && !sep(i - 1) {
                i -= 1;
            }
        }
        WB_RIGHT => {
            while i < s.len() && !sep(i) {
                i += 1;
            }
            while i < s.len() && sep(i) {
                i += 1;
            }
        }
        _ => {}
    }
    i as i32
}

pub(super) fn configure(h: HWND) {
    unsafe {
        SendMessageW(h, EM_SETLIMITTEXT, CAP, 0);
        SendMessageW(h, EM_SETWORDBREAKPROC, 0, word as *const () as isize);
    }
}

// Only a Paste command reads the clipboard. Copy a bounded CF_UNICODETEXT
// value and release the clipboard before sending further control messages.
fn paste(h: HWND) -> Option<Vec<u16>> {
    unsafe {
        if OpenClipboard(h) == 0 {
            return None;
        }
        let global = GetClipboardData(CF_UNICODETEXT.0 as u32);
        let mut text = None;
        if !global.is_null() {
            let n = GlobalSize(global) / size_of::<u16>();
            if n > 0 {
                let data = GlobalLock(global).cast::<u16>();
                if !data.is_null() {
                    // SAFETY: GlobalLock pins a GlobalSize-byte allocation
                    // until GlobalUnlock. Never scan beyond its actual size.
                    let mut input = Vec::new();
                    for i in 0..n.min(CAP) {
                        let c = data.add(i).read_unaligned();
                        if c == 0 {
                            break;
                        }
                        input.push(c);
                    }
                    // A short unterminated block is invalid. Preserve the
                    // overflow unit on oversized blocks, never a valid prefix.
                    if input.len() < n || input.len() == CAP {
                        text = Some(input);
                    }
                    GlobalUnlock(global);
                }
            }
        }
        CloseClipboard();
        text
    }
}

/// # Safety
/// Called only by the EDIT subclass for a WM_SETTEXT, WM_PASTE or WM_CHAR.
pub(super) unsafe fn message(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    match m {
        WM_SETTEXT => {
            // SAFETY: WM_SETTEXT supplies a null pointer or a terminated
            // UTF-16 string for the duration of the synchronous call.
            let src = l as *const u16;
            let mut data = Vec::new();
            if !src.is_null() {
                for i in 0..CAP {
                    let c = unsafe { src.add(i).read_unaligned() };
                    if c == 0 {
                        break;
                    }
                    data.push(c);
                }
            }
            let buffer = range_field::display(&data);
            let prior = UPDATING.replace(true);
            let ok = unsafe { DefSubclassProc(h, m, w, buffer.as_ptr() as isize) };
            UPDATING.set(prior);
            // A multiline EDIT does not promise EN_CHANGE for WM_SETTEXT.
            if !prior && ok != 0 {
                emit(Event::Input(Id::Range, text(h, Some(Id::Range))));
            }
            Some(ok)
        }
        WM_PASTE => {
            if let Some(data) = paste(h) {
                let buffer = range_field::display(&data);
                // One native undo unit, including all automatic line breaks.
                unsafe { SendMessageW(h, EM_REPLACESEL, 1, buffer.as_ptr() as isize) };
            }
            Some(0)
        }
        WM_CHAR if w >= 32 => {
            // Typing at the right edge of a continuation starts the next
            // token. Leave real selections to the native EDIT as usual.
            let r = unsafe { SendMessageW(h, EM_GETSEL, 0, 0) } as usize;
            let pos = r & 0xffff;
            if pos == r >> 16 && range_field::continues(&units(h), pos) {
                let next = pos + 3;
                unsafe { SendMessageW(h, EM_SETSEL, next, next as isize) };
            }
            None
        }
        _ => None,
    }
}
