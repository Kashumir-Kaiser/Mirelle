//! Exercise the COM interfaces with a caller-owned transfer. The counter on
//! pUnkForRelease proves that even malformed data is released exactly once.
use super::*;
use std::{mem::ManuallyDrop, rc::Rc};
use windows::{
    Win32::Foundation::{DV_E_FORMATETC, E_NOTIMPL, E_OUTOFMEMORY, HGLOBAL, S_OK},
    core::{BOOL, Interface},
};
use windows_sys::Win32::{
    Foundation::GlobalFree,
    System::Memory::{GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc},
};

#[derive(Default)]
struct Counts {
    queries: Cell<usize>,
    reads: Cell<usize>,
    releases: Cell<usize>,
    free_errors: Cell<usize>,
}
#[implement(IInitializeWithWindow)]
struct Owner {
    global: Handle,
    counters: Rc<Counts>,
}
impl IInitializeWithWindow_Impl for Owner_Impl {
    fn Initialize(&self, _: HWND) -> ComResult<()> {
        Err(E_NOTIMPL.into())
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        self.counters.releases.set(self.counters.releases.get() + 1);
        // SAFETY: Owner holds the sole HGLOBAL release obligation.
        if !unsafe { GlobalFree(self.global) }.is_null() {
            self.counters
                .free_errors
                .set(self.counters.free_errors.get() + 1);
        }
    }
}
#[implement(IDataObject)]
struct Offer {
    counters: Rc<Counts>,
    bytes: Option<Vec<u8>>,
}
impl IDataObject_Impl for Offer_Impl {
    fn GetData(&self, p: *const FORMATETC) -> ComResult<STGMEDIUM> {
        self.counters.reads.set(self.counters.reads.get() + 1);
        if self.QueryGetData(p) != S_OK {
            return Err(DV_E_FORMATETC.into());
        }
        let data = self.bytes.as_deref().ok_or(DV_E_FORMATETC)?;
        // SAFETY: buffer is at least data.len() bytes and unlocked before the
        // caller obtains the storage medium. The owner manages GlobalFree.
        let global = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, data.len()) };
        if global.is_null() {
            return Err(E_OUTOFMEMORY.into());
        }
        let owner: IInitializeWithWindow = Owner {
            global,
            counters: self.counters.clone(),
        }
        .into();
        unsafe {
            let ptr = GlobalLock(global);
            if ptr.is_null() {
                return Err(E_OUTOFMEMORY.into());
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), ptr.cast(), data.len());
            GlobalUnlock(global);
        }
        Ok(STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 {
                hGlobal: HGLOBAL(global),
            },
            pUnkForRelease: ManuallyDrop::new(Some(owner.cast()?)),
        })
    }
    fn QueryGetData(&self, p: *const FORMATETC) -> HRESULT {
        self.counters.queries.set(self.counters.queries.get() + 1);
        if self.bytes.is_some()
            && unsafe { p.as_ref() }.is_some_and(|f| {
                f.cfFormat == CF_HDROP.0
                    && f.tymed == TYMED_HGLOBAL.0 as u32
                    && f.dwAspect == DVASPECT_CONTENT.0
                    && f.lindex == -1
                    && f.ptd.is_null()
            })
        {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }
    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> ComResult<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
        E_NOTIMPL
    }
    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> ComResult<()> {
        Err(E_NOTIMPL.into())
    }
    fn EnumFormatEtc(&self, _: u32) -> ComResult<IEnumFORMATETC> {
        Err(E_NOTIMPL.into())
    }
    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> ComResult<u32> {
        Err(E_NOTIMPL.into())
    }
    fn DUnadvise(&self, _: u32) -> ComResult<()> {
        Err(E_NOTIMPL.into())
    }
    fn EnumDAdvise(&self) -> ComResult<IEnumSTATDATA> {
        Err(E_NOTIMPL.into())
    }
}
fn payload(paths: &[&str]) -> Vec<u8> {
    let mut head = vec![0; 20];
    head[0] = 20;
    head[16] = 1;
    for name in paths {
        head.extend(wide(name).into_iter().flat_map(u16::to_le_bytes));
    }
    head.extend([0, 0]);
    head
}
fn counts(bytes: Option<Vec<u8>>) -> (Rc<Counts>, IDataObject) {
    let counters = Rc::new(Counts::default());
    let item: IDataObject = Offer {
        counters: counters.clone(),
        bytes,
    }
    .into();
    (counters, item)
}
fn take_drop() -> Option<Result<Vec<PathBuf>>> {
    let mut drop = None;
    while let Some(event) = super::super::pop() {
        if let Event::Drop(value) = event {
            assert!(drop.replace(value).is_none());
        }
    }
    drop
}
#[test]
fn i01_com_copy_hover_busy_virtual_and_release() {
    let _ole = Apartment::new().unwrap();
    let target: IDropTarget = Target {
        offered: Cell::new(false),
        last: Cell::new(None),
    }
    .into();
    let paths = [
        r"C:\Samples\海 🗃.pdf",
        r"C:\Other\A.jpg",
        r"C:\Samples\海 🗃.pdf",
    ];
    let (n, item) = counts(Some(payload(&paths)));
    let (v, virtual_only) = counts(None);
    let key = MODIFIERKEYS_FLAGS::default();
    let p = POINTL::default();
    let mut effect = DROPEFFECT_COPY;
    unsafe {
        allow_drop(true);
        target
            .DragEnter(&virtual_only, key, p, &mut effect)
            .unwrap();
        assert_eq!(effect, DROPEFFECT_NONE);
        target.DragLeave().unwrap();
        assert_eq!(v.reads.get(), 0);
        effect = DROPEFFECT_MOVE;
        target.DragEnter(&item, key, p, &mut effect).unwrap();
        assert_eq!(effect, DROPEFFECT_NONE);
        target.DragLeave().unwrap();
        effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        target.DragEnter(&item, key, p, &mut effect).unwrap();
        assert_eq!(effect, DROPEFFECT_COPY);
        for _ in 0..100 {
            target.DragOver(key, p, &mut effect).unwrap();
        }
        assert_eq!(n.reads.get(), 0);
        allow_drop(false);
        target.Drop(&item, key, p, &mut effect).unwrap();
        assert_eq!(effect, DROPEFFECT_NONE);
        assert!(take_drop().is_none());
        assert_eq!(n.reads.get(), 0);
        allow_drop(true);
        effect = DROPEFFECT_COPY;
        target.DragEnter(&item, key, p, &mut effect).unwrap();
        target.Drop(&item, key, p, &mut effect).unwrap();
    }
    assert_eq!(effect, DROPEFFECT_COPY);
    assert_eq!(take_drop().unwrap().unwrap(), paths.map(PathBuf::from));
    assert_eq!(n.reads.get(), 1);
    assert_eq!(n.releases.get(), 1);
    assert_eq!(n.free_errors.get(), 0);
    assert!(!ACCEPT.get());
}

#[test]
fn i01_invalid_mediums_are_released_and_never_truncated_to_fit() {
    let _ole = Apartment::new().unwrap();
    let mut odd = payload(&["a"]);
    odd[0] = 21;
    let mut ansi = payload(&["a"]);
    ansi[16] = 0;
    let mut missing = payload(&["alpha"]);
    missing.resize(64, 1);
    missing[20..].fill(1);
    for input in [
        vec![0; 8],
        vec![0; SELECTION_BYTES + 4097],
        odd,
        ansi,
        missing,
        payload(&vec!["a"; ROWS + 1]),
        payload(&[&"a".repeat(PATH_UNITS)]),
    ] {
        let (n, o) = counts(Some(input));
        assert!(read_drop(&o).is_err());
        assert_eq!(n.releases.get(), 1);
        assert_eq!(n.reads.get(), 1);
        assert_eq!(n.free_errors.get(), 0);
    }
}

/// Send an in-process, caller-owned CF_HDROP through the production COM
/// implementation. The real Explorer and compositor need independent traces.
pub(in crate::win) fn offer_files(paths: &[&str], hover: impl FnOnce()) -> std::time::Instant {
    let target: IDropTarget = Target {
        offered: Cell::new(false),
        last: Cell::new(None),
    }
    .into();
    let (counters, item) = counts(Some(payload(paths)));
    let key = MODIFIERKEYS_FLAGS::default();
    let point = POINTL::default();
    let mut effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;
    unsafe {
        target.DragEnter(&item, key, point, &mut effect).unwrap();
        assert_eq!(effect, DROPEFFECT_COPY);
        hover();
        target.DragOver(key, point, &mut effect).unwrap();
        assert_eq!(counters.reads.get(), 0);
        let start = std::time::Instant::now();
        target.Drop(&item, key, point, &mut effect).unwrap();
        assert_eq!(effect, DROPEFFECT_COPY);
        assert_eq!(counters.reads.get(), 1);
        assert_eq!(counters.releases.get(), 1);
        assert_eq!(counters.free_errors.get(), 0);
        assert!(!ACCEPT.get());
        start
    }
}
