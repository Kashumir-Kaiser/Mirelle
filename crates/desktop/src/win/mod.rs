//! Only the outer pump mutates application state. Window procedures and OLE
//! callbacks enqueue data, including when a common dialog runs a nested pump.
mod access;
#[cfg(test)]
mod activation;
mod app;
#[cfg(feature = "lab-baselines")]
mod baseline;
#[cfg(feature = "lab-baselines")]
pub use baseline::still;
mod dialogs;
mod paper;
mod pet;
mod storage;
mod trace;
mod tray;

use crate::{panel::Id, viewport::Change};
use mirelle_core::{Code, Result};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, RemoteDesktop::*, Threading::CreateMutexW},
        UI::{Controls::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

const WAKE: u32 = WM_APP + 140;
const TRAY: u32 = WM_APP + 141;
const ACTIVATE: u32 = WM_APP + 142;
const PET_CLASS: *const u16 = w!("Mirelle.Archivist.v1");
const PAPER_CLASS: *const u16 = w!("Mirelle.Paper.v1");

enum Event {
    Activate,
    Menu(Option<POINT>),
    Hover(Option<bool>),
    Drop(Result<Vec<PathBuf>>),
    Tick(usize),
    Geometry,
    Lock(bool),
    Suspend(bool),
    TrayCreated,
    End,
    Click(Id),
    Select(Id, usize),
    Input(Id, String),
    Reorder(usize, usize),
    Zoom(Change),
    Focus(Id),
    Scroll(i32),
    Escape,
}
thread_local! {
    static QUEUE:RefCell<VecDeque<Event>>=const{RefCell::new(VecDeque::new())};
    static WINDOW:Cell<HWND>=const{Cell::new(null_mut())};
    static TASKBAR:Cell<u32>=const{Cell::new(0)};
}
fn emit(event: Event) {
    let first = QUEUE.with_borrow_mut(|q| {
        q.push_back(event);
        q.len() == 1
    });
    let h = WINDOW.get();
    if first && !h.is_null() {
        unsafe {
            PostMessageW(h, WAKE, 0, 0);
        }
    }
}
fn pop() -> Option<Event> {
    QUEUE.with_borrow_mut(|q| q.pop_front())
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn module() -> HINSTANCE {
    unsafe { GetModuleHandleW(null()) }
}

fn wine_x11() -> bool {
    // Query an already loaded driver. This never loads a DLL or changes settings.
    !unsafe { GetModuleHandleW(w!("winex11.drv")) }.is_null()
}
fn set_top(h: HWND, top: bool) {
    unsafe {
        SetWindowPos(
            h,
            if top { HWND_TOPMOST } else { HWND_NOTOPMOST },
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        );
    }
}
fn point(w: usize) -> POINT {
    POINT {
        x: w as u16 as i16 as i32,
        y: (w >> 16) as u16 as i16 as i32,
    }
}
fn register(name: *const u16, proc: WNDPROC, icon: HICON, cursor: *const u16) -> Result<()> {
    let wc = WNDCLASSW {
        hInstance: module(),
        hIcon: icon,
        lpszClassName: name,
        lpfnWndProc: proc,
        hCursor: unsafe { LoadCursorW(null_mut(), cursor) },
        ..Default::default()
    };
    if unsafe { RegisterClassW(&wc) } == 0
        && unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS
    {
        Err(Code::Internal)
    } else {
        Ok(())
    }
}
unsafe extern "system" fn receiver(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let event = match m {
        WAKE => return 0,
        WM_GETOBJECT => {
            return access::object(h, w, l)
                .unwrap_or_else(|| unsafe { DefWindowProcW(h, m, w, l) });
        }
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_LBUTTONUP | ACTIVATE => Event::Activate,
        WM_CONTEXTMENU => Event::Menu(Some(point(l as usize))),
        WM_TIMER => Event::Tick(w),
        WM_CLOSE => Event::Click(Id::Quit),
        WM_ENDSESSION if w != 0 => Event::End,
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE | WM_THEMECHANGED => Event::Geometry,
        WM_WTSSESSION_CHANGE if w as u32 == WTS_SESSION_LOCK => Event::Lock(true),
        WM_WTSSESSION_CHANGE if w as u32 == WTS_SESSION_UNLOCK => Event::Lock(false),
        WM_POWERBROADCAST if w as u32 == PBT_APMSUSPEND => Event::Suspend(true),
        WM_POWERBROADCAST if matches!(w as u32, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) => {
            Event::Suspend(false)
        }
        TRAY => match (l & 0xffff) as u32 {
            NIN_SELECT | 1025 => Event::Activate,
            WM_CONTEXTMENU => Event::Menu(Some(point(w))),
            WM_RBUTTONUP if w == 1 => Event::Menu(None),
            WM_LBUTTONUP if w == 1 => Event::Activate,
            _ => return 0,
        },
        id if id != 0 && id == TASKBAR.get() => Event::TrayCreated,
        _ => return unsafe { DefWindowProcW(h, m, w, l) },
    };
    emit(event);
    if m == WM_POWERBROADCAST { 1 } else { 0 }
}
struct Instance(HANDLE);
impl Instance {
    fn claim() -> Result<Option<Self>> {
        unsafe {
            let mutex = CreateMutexW(
                null(),
                0,
                w!("Local\\Mirelle.Desktop.47f2484b-8954-47e9-977c-e0d4036eb899"),
            );
            if mutex.is_null() {
                return Err(Code::Internal);
            }
            let held = Self(mutex);
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let other = FindWindowW(PET_CLASS, null());
                if !other.is_null() {
                    let mut pid = 0;
                    GetWindowThreadProcessId(other, &mut pid);
                    if pid != 0 {
                        AllowSetForegroundWindow(pid);
                    }
                    PostMessageW(other, ACTIVATE, 0, 0);
                }
                return Ok(None);
            }
            Ok(Some(held))
        }
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

#[cfg(not(any(test, feature = "lab-baselines")))]
fn application_icon() -> HICON {
    unsafe { LoadIconW(module(), 1usize as _) }
}
// Linker resources are attached to the GUI binary only. Carry the same 32 px
// icon into the test program to exercise the real header and tray layout.
#[cfg(any(test, feature = "lab-baselines"))]
fn application_icon() -> HICON {
    static SHARED: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *SHARED.get_or_init(|| {
        let ico = include_bytes!(concat!(env!("OUT_DIR"), "/mirelle.ico"));
        let desc = &ico[38..54]; // third entry
        assert_eq!(&desc[..2], &[32, 32]);
        let len = u32::from_le_bytes(desc[8..12].try_into().unwrap());
        let start = u32::from_le_bytes(desc[12..16].try_into().unwrap()) as usize;
        let bytes = &ico[start..start + len as usize];
        let icon =
            unsafe { CreateIconFromResourceEx(bytes.as_ptr(), len, 1, 0x30000, 32, 32, LR_SHARED) };
        assert!(!icon.is_null());
        icon as usize
    }) as HICON
}

struct Windows {
    pet: HWND,
    icon: HICON,
}
impl Windows {
    fn open() -> Result<Self> {
        unsafe {
            InitCommonControlsEx(&INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_STANDARD_CLASSES | ICC_BAR_CLASSES,
            });
            TASKBAR.set(RegisterWindowMessageW(w!("TaskbarCreated")));
            let icon = application_icon();
            register(PET_CLASS, Some(receiver), icon, IDC_HAND)?;
            let pet = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                PET_CLASS,
                w!("Mirelle · Choose files"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                module(),
                null(),
            );
            if pet.is_null() {
                return Err(Code::Internal);
            }
            WINDOW.set(pet);
            WTSRegisterSessionNotification(pet, NOTIFY_FOR_THIS_SESSION);
            Ok(Self { pet, icon })
        }
    }
}
impl Drop for Windows {
    fn drop(&mut self) {
        unsafe {
            WINDOW.set(null_mut());
            WTSUnRegisterSessionNotification(self.pet);
            DestroyWindow(self.pet);
        }
    }
}

pub fn run() {
    if let Err(e) = start() {
        unsafe {
            MessageBoxW(
                null_mut(),
                wide(e.message()).as_ptr(),
                w!("Mirelle"),
                MB_ICONERROR,
            );
        }
    }
}

fn start() -> Result<()> {
    let Some(_instance) = Instance::claim()? else {
        return Ok(());
    };
    let _lab = trace::Provider::start();
    let _ole = dialogs::Apartment::new()?;
    let handles = Windows::open()?;
    let _registration = dialogs::Registration::new(handles.pet).ok();
    let mut app = app::App::new(&handles, _registration.is_some())?;
    trace::mark(trace::Mark::Ready);
    app.run()
}

/// A selected measurement must either create real evidence or fail.
#[cfg(test)]
fn measurement_output(name: &str) -> std::ffi::OsString {
    std::env::var_os(name)
        .filter(|path| !path.is_empty())
        .unwrap_or_else(|| panic!("Set {name} before running this measurement"))
}
