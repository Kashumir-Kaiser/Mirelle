//! Shell COM objects live only on the GUI apartment. Never forward a shell
//! object, drop handle, or shell location to the codec process.
use super::{Event, emit, wide};
use mirelle_core::{Code, PATH_UNITS, ROWS, Result, SELECTION_BYTES};
use std::{cell::Cell, ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, ptr::null_mut};
use windows::{
    Win32::{
        Foundation::{HWND, POINTL},
        System::{Com::*, Ole::*, SystemServices::MODIFIERKEYS_FLAGS},
        UI::Shell::{Common::COMDLG_FILTERSPEC, *},
    },
    core::{HRESULT, PCWSTR, Ref, Result as ComResult, implement, w},
};
use windows_sys::Win32::{
    Foundation::HWND as Handle,
    System::Memory::{GlobalLock, GlobalSize, GlobalUnlock},
};

pub(super) struct Apartment;
impl Apartment {
    pub(super) fn new() -> Result<Self> {
        // SAFETY: created once on the message-pumping application thread.
        unsafe { OleInitialize(None) }.map_err(|_| Code::Internal)?;
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { OleUninitialize() }
    }
}

thread_local! {
    static ACCEPT:Cell<bool>=const{Cell::new(false)};
}
pub(super) fn allow_drop(value: bool) {
    ACCEPT.set(value);
}
#[implement(IDropTarget)]
struct Target {
    offered: Cell<bool>,
    last: Cell<Option<bool>>,
}

fn format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn effects(valid: bool, ptr: *mut DROPEFFECT) -> ComResult<bool> {
    // The pointer is borrowed from OLE for this callback only.
    let effect = unsafe { ptr.as_mut() }
        .ok_or_else(|| windows::core::Error::from_hresult(HRESULT(0x80004003u32 as i32)))?;
    let ok = valid && ACCEPT.get() && effect.0 & DROPEFFECT_COPY.0 != 0;
    *effect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
    Ok(ok)
}
impl Target {
    fn hover(&self, active: Option<bool>) {
        if self.last.replace(active) != active {
            emit(Event::Hover(active));
        }
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        out: *mut DROPEFFECT,
    ) -> ComResult<()> {
        let offered = ACCEPT.get()
            && data
                .as_ref()
                .is_some_and(|d| unsafe { d.QueryGetData(&format()) }.is_ok());
        self.offered.set(offered);
        self.hover(Some(effects(offered, out)?));
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, out: *mut DROPEFFECT) -> ComResult<()> {
        self.hover(Some(effects(self.offered.get(), out)?));
        Ok(())
    }
    fn DragLeave(&self) -> ComResult<()> {
        self.offered.set(false);
        self.hover(None);
        Ok(())
    }
    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        out: *mut DROPEFFECT,
    ) -> ComResult<()> {
        super::trace::mark(super::trace::Mark::DropEntry);
        self.hover(None);
        let valid = self.offered.replace(false)
            && data
                .as_ref()
                .is_some_and(|d| unsafe { d.QueryGetData(&format()) }.is_ok());
        if effects(valid, out)?
            && let Some(data) = data.as_ref()
        {
            // Release the medium before dispatching the request. No filesystem calls here.
            let result = read_drop(data);
            if result.is_err() {
                effects(false, out)?;
            }
            allow_drop(false);
            emit(Event::Drop(result));
        }
        Ok(())
    }
}

struct Medium(STGMEDIUM);
impl Drop for Medium {
    fn drop(&mut self) {
        unsafe { ReleaseStgMedium(&mut self.0) }
    }
}
struct Locked(Handle);
impl Drop for Locked {
    fn drop(&mut self) {
        unsafe {
            GlobalUnlock(self.0);
        }
    }
}

fn read_drop(data: &IDataObject) -> Result<Vec<PathBuf>> {
    // SAFETY: OLE transfers exactly one STGMEDIUM on success. The HGLOBAL
    // lifetime encloses the lock. Parse a bounded copy of the UTF-16 list and
    // don't ask shell extensions to resolve links or materialize virtual files.
    let medium = Medium(unsafe { data.GetData(&format()) }.map_err(|_| Code::Unsupported)?);
    if medium.0.tymed != TYMED_HGLOBAL.0 as u32 {
        return Err(Code::Unsupported);
    }
    let global = unsafe { medium.0.u.hGlobal.0 };
    let bytes = unsafe { GlobalSize(global) };
    if !(24..=SELECTION_BYTES + 4096).contains(&bytes) {
        return Err(Code::Limit);
    }
    let ptr = unsafe { GlobalLock(global) }.cast::<u8>();
    if ptr.is_null() {
        return Err(Code::Unsupported);
    }
    let _lock = Locked(global);
    let slice = unsafe { std::slice::from_raw_parts(ptr, bytes) };
    // DROPFILES is five DWORDs including POINT and fWide.
    let start = u32::from_le_bytes(slice[0..4].try_into().unwrap()) as usize;
    if start < 20 || start > bytes - 4 || start % 2 != 0 || slice[16..20] == [0; 4] {
        return Err(Code::Unsupported);
    }
    let mut paths = Vec::new();
    let mut name = Vec::new();
    for pair in slice[start..].as_chunks::<2>().0 {
        let unit = u16::from_le_bytes([pair[0], pair[1]]);
        if unit != 0 {
            if name.len() >= PATH_UNITS {
                return Err(Code::Limit);
            }
            name.push(unit);
        } else if name.is_empty() {
            mirelle_broker::selection_size(&paths, 0)?;
            return Ok(paths);
        } else {
            if paths.len() >= ROWS {
                return Err(Code::TooMany);
            }
            paths.push(PathBuf::from(OsString::from_wide(&name)));
            name.clear();
        }
    }
    Err(Code::Unsupported)
}

pub(super) struct Registration(HWND);
impl Registration {
    pub(super) fn new(owner: Handle) -> Result<Self> {
        let target: IDropTarget = Target {
            offered: Cell::new(false),
            last: Cell::new(None),
        }
        .into();
        // RegisterDragDrop takes a reference until RevokeDragDrop.
        unsafe { RegisterDragDrop(HWND(owner), &target) }.map_err(|_| Code::Internal)?;
        Ok(Self(HWND(owner)))
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        let _ = unsafe { RevokeDragDrop(self.0) };
    }
}

fn path(item: IShellItem) -> Result<PathBuf> {
    let name = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }.map_err(|_| Code::NotLocal)?;
    // The shell returns a CoTaskMem-allocated NUL terminated path.
    let path = unsafe { PathBuf::from(OsString::from_wide(name.as_wide())) };
    unsafe { CoTaskMemFree(Some(name.0.cast())) };
    Ok(path)
}
fn show(dialog: &IFileDialog, owner: Handle) -> Result<bool> {
    match unsafe { dialog.Show(Some(HWND(owner))) } {
        Ok(()) => Ok(true),
        Err(e) if e.code().0 as u32 == 0x800704c7 => Ok(false),
        Err(_) => Err(Code::Access),
    }
}
fn options(dialog: &IFileDialog, extra: FILEOPENDIALOGOPTIONS) -> ComResult<()> {
    unsafe {
        let opts = dialog.GetOptions()?
            | FOS_FORCEFILESYSTEM
            | FOS_DONTADDTORECENT
            | FOS_NODEREFERENCELINKS
            | FOS_PATHMUSTEXIST
            | extra;
        dialog.SetOptions(opts)
    }
}

pub(super) fn choose(owner: Handle) -> Result<Option<Vec<PathBuf>>> {
    // SAFETY: owner belongs to this STA. The strings remain valid through each call.
    let dialog = (|| unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        options(&d, FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST)?;
        d.SetTitle(w!("Choose local PDFs, PNGs or JPEGs"))?;
        d.SetFileTypes(&[
            COMDLG_FILTERSPEC {
                pszName: w!("PDFs and images"),
                pszSpec: w!("*.pdf;*.png;*.jpg;*.jpeg;*.jpe"),
            },
            COMDLG_FILTERSPEC {
                pszName: w!("All files"),
                pszSpec: w!("*.*"),
            },
        ])?;
        ComResult::Ok(d)
    })()
    .map_err(|_| Code::Access)?;
    if !show(&dialog, owner)? {
        return Ok(None);
    }
    let list = unsafe { dialog.GetResults() }.map_err(|_| Code::Access)?;
    let count = unsafe { list.GetCount() }.map_err(|_| Code::Access)?;
    if count as usize > ROWS {
        return Err(Code::TooMany);
    }
    let mut chosen = Vec::new();
    for i in 0..count {
        chosen.push(path(
            unsafe { list.GetItemAt(i) }.map_err(|_| Code::Unsupported)?,
        )?);
        mirelle_broker::selection_size(&chosen, 0)?;
    }
    Ok(Some(chosen))
}

pub(super) fn folder(owner: Handle) -> Result<Option<PathBuf>> {
    let dialog = (|| unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        options(&d, FOS_PICKFOLDERS | FOS_NOTESTFILECREATE)?;
        d.SetTitle(w!("Choose a parent for the new folder"))?;
        ComResult::Ok(d)
    })()
    .map_err(|_| Code::Access)?;
    if !show(&dialog, owner)? {
        return Ok(None);
    }
    path(unsafe { dialog.GetResult() }.map_err(|_| Code::Access)?).map(Some)
}

#[implement(IFileDialogEvents)]
struct RefuseOverwrite;
impl IFileDialogEvents_Impl for RefuseOverwrite_Impl {
    fn OnFileOk(&self, _: Ref<IFileDialog>) -> ComResult<()> {
        Ok(())
    }
    fn OnFolderChanging(&self, _: Ref<IFileDialog>, _: Ref<IShellItem>) -> ComResult<()> {
        Ok(())
    }
    fn OnFolderChange(&self, _: Ref<IFileDialog>) -> ComResult<()> {
        Ok(())
    }
    fn OnSelectionChange(&self, _: Ref<IFileDialog>) -> ComResult<()> {
        Ok(())
    }
    fn OnShareViolation(
        &self,
        _: Ref<IFileDialog>,
        _: Ref<IShellItem>,
    ) -> ComResult<FDE_SHAREVIOLATION_RESPONSE> {
        Ok(FDESVR_REFUSE)
    }
    fn OnTypeChange(&self, _: Ref<IFileDialog>) -> ComResult<()> {
        Ok(())
    }
    fn OnOverwrite(
        &self,
        _: Ref<IFileDialog>,
        _: Ref<IShellItem>,
    ) -> ComResult<FDE_OVERWRITE_RESPONSE> {
        // FDEOR_REFUSE leaves the picker open. No replacement action is offered.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow(),
                w!("Name already used. Choose a new name.").0,
                w!("Mirelle").0,
                0x30,
            )
        };
        Ok(FDEOR_REFUSE)
    }
}

pub(super) fn save(owner: Handle, name: &str, comparison: bool) -> Result<Option<PathBuf>> {
    let ext = name.rsplit_once('.').ok_or(Code::BadName)?.1;
    let name = wide(name);
    let suffix = wide(ext);
    let pattern = wide(&format!("*.{ext}"));
    let filter = wide(match ext {
        "pdf" => "PDF document",
        "jpg" => "JPEG image",
        "png" => "PNG image",
        _ => "Diagnostics (JSON Lines)",
    });
    let events: IFileDialogEvents = RefuseOverwrite.into();
    let (dialog, cookie) = (|| unsafe {
        let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        options(
            &d,
            FOS_NOTESTFILECREATE | FOS_OVERWRITEPROMPT | FOS_STRICTFILETYPES,
        )?;
        d.SetTitle(w!("Choose a new name"))?;
        if comparison {
            d.SetOkButtonLabel(w!("Compare sizes"))?;
        }
        d.SetFileTypes(&[COMDLG_FILTERSPEC {
            pszName: PCWSTR(filter.as_ptr()),
            pszSpec: PCWSTR(pattern.as_ptr()),
        }])?;
        d.SetDefaultExtension(PCWSTR(suffix.as_ptr()))?;
        d.SetFileName(PCWSTR(name.as_ptr()))?;
        let cookie = d.Advise(&events)?;
        ComResult::Ok((d, cookie))
    })()
    .map_err(|_| Code::Access)?;
    let ok = show(&dialog, owner);
    let _ = unsafe { dialog.Unadvise(cookie) };
    if !ok? {
        return Ok(None);
    }
    path(unsafe { dialog.GetResult() }.map_err(|_| Code::Access)?).map(Some)
}

#[cfg(test)]
pub(super) mod tests;
