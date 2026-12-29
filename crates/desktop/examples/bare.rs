//! B01/B02 control. Link only the Win32 functions required for an empty popup.
//! Never included in a package. Right click or WM_CLOSE exits the test.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    use std::ptr::{null, null_mut};
    use windows_sys::{
        Win32::{
            Foundation::*, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*,
        },
        core::w,
    };
    if std::env::var_os("MIRELLE_LAB_BASELINE").is_none() {
        std::process::exit(2);
    }
    unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match m {
            WM_CLOSE | WM_RBUTTONUP => {
                unsafe { DestroyWindow(h) };
                0
            }
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => unsafe { DefWindowProcW(h, m, w, l) },
        }
    }
    // SAFETY: the class, window and message pump all belong to this test thread.
    unsafe {
        let name = w!("Mirelle.Archivist.v1");
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            hInstance: instance,
            lpfnWndProc: Some(procedure),
            lpszClassName: name,
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&class), 0);
        let y = (GetSystemMetrics(SM_CYSCREEN) - 220).max(0);
        let h = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            name,
            w!("Mirelle · Window baseline"),
            WS_POPUP,
            16,
            y,
            192,
            192,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        assert!(!h.is_null());
        ShowWindow(h, SW_SHOWNOACTIVATE);
        let mut msg = MSG::default();
        loop {
            let status = GetMessageW(&mut msg, null_mut(), 0, 0);
            assert!(status >= 0);
            if status == 0 {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Build this example for x64 Windows.");
    std::process::exit(2);
}
