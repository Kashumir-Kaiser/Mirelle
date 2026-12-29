//! The lab-only still comparison has the same input registration and tray.
//! It opens and cancels a common dialog. It cannot process a document.
use super::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;

pub fn still() -> Result<()> {
    let _ole = dialogs::Apartment::new()?;
    let windows = Windows::open()?;
    let _drop = dialogs::Registration::new(windows.pet)?;
    dialogs::allow_drop(true);
    let mut tray = tray::Tray::new(windows.pet, windows.icon);
    let _ = tray.update(tray::IDLE, false);
    let dpi = unsafe { GetDpiForSystem() }.max(96);
    let mut pet = pet::Pet::new(windows.pet, dpi);
    pet.settings(dpi, true, true)?;
    pet.visibility(true)?;
    let mut msg = MSG::default();
    loop {
        // SAFETY: the test owns the window and this GUI apartment.
        let status = unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) };
        if status <= 0 {
            return if status == 0 {
                Ok(())
            } else {
                Err(Code::Internal)
            };
        }
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        while let Some(event) = pop() {
            match event {
                Event::Menu(_) | Event::End | Event::Click(Id::Quit) => return Ok(()),
                Event::Activate => {
                    if dialogs::choose(windows.pet)?.is_some() {
                        return Err(Code::Internal);
                    }
                }
                Event::Drop(_) => return Err(Code::Internal),
                Event::TrayCreated => {
                    tray.update(tray::IDLE, true);
                }
                _ => {}
            }
        }
    }
}
