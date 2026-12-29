use super::{TRAY, wide};
use crate::panel::Id;
use mirelle_core::diagnostics::Preferences;
use std::{mem::size_of, ptr::null};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Shell::*, WindowsAndMessaging::*},
};

pub(super) const IDLE: &str = "Mirelle\nChoose local PDFs, PNGs or JPEGs";
pub(super) struct Tray {
    handle: NOTIFYICONDATAW,
    pub live: bool,
}
impl Tray {
    pub(super) fn new(owner: HWND, icon: HICON) -> Self {
        let handle = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: owner,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: TRAY,
            hIcon: icon,
            ..Default::default()
        };
        Self {
            handle,
            live: false,
        }
    }
    pub(super) fn update(&mut self, hint: &str, restart: bool) -> bool {
        let mut tip = [0; 128];
        for (slot, unit) in tip[..127].iter_mut().zip(hint.encode_utf16()) {
            *slot = unit;
        }
        if tip == self.handle.szTip && self.live && !restart {
            return true;
        }
        self.handle.szTip = tip;
        unsafe {
            if !restart && self.live && Shell_NotifyIconW(NIM_MODIFY, &self.handle) != 0 {
                return true;
            }
            self.live = Shell_NotifyIconW(NIM_ADD, &self.handle) != 0;
            if !self.live && Shell_NotifyIconW(NIM_MODIFY, &self.handle) != 0 {
                self.live = true;
            }
            if self.live {
                self.handle.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                Shell_NotifyIconW(NIM_SETVERSION, &self.handle);
            }
        }
        self.live
    }
    pub(super) fn menu(
        &self,
        point: Option<POINT>,
        caption: Option<&str>,
        prefs: Preferences,
        hidden: bool,
        busy: bool,
    ) -> Option<Id> {
        // All menu labels are constant UI strings. The tray never sees a file name.
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return None;
            }
            let mut entries = vec![];
            let mut item = |id: Id, title: &str, enabled: bool, checked: bool| {
                let mut flags = MF_STRING;
                if !enabled {
                    flags |= MF_GRAYED
                }
                if checked {
                    flags |= MF_CHECKED
                }
                AppendMenuW(menu, flags, id as usize, wide(title).as_ptr());
                entries.push(id);
            };
            item(Id::Choose, "Choose files…", !busy, false);
            if let Some(text) = caption {
                item(Id::Return, text, true, false);
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            item(
                Id::Show,
                if hidden { "Show" } else { "Hide" },
                self.live || hidden,
                false,
            );
            item(Id::ToggleTop, "Always on top", true, prefs.topmost);
            item(
                Id::ToggleMotion,
                "Reduced motion",
                true,
                prefs.reduced_motion,
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            item(Id::Diagnostics, "Diagnostics…", true, false);
            item(Id::Quit, "Quit", true, false);
            let mut pt = point.unwrap_or_default();
            if point.is_none() || pt.x == -1 && pt.y == -1 {
                GetCursorPos(&mut pt);
            }
            let owner = self.handle.hWnd;
            SetForegroundWindow(owner);
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
                pt.x,
                pt.y,
                0,
                owner,
                null(),
            );
            PostMessageW(owner, WM_NULL, 0, 0);
            DestroyMenu(menu);
            if id == 0 && self.live {
                Shell_NotifyIconW(NIM_SETFOCUS, &self.handle);
            }
            entries.into_iter().find(|entry| *entry as i32 == id)
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        if self.live {
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &self.handle);
            }
        }
    }
}
