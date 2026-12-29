//! The bitmap is a single button to automation clients. The paper uses HWND
//! providers for its ordinary child controls, so frames are never announced.
use super::ACTIVATE;
use windows::{
    Win32::{
        Foundation::{E_NOINTERFACE, HWND, LPARAM, WPARAM},
        System::Variant::VARIANT,
        UI::{Accessibility::*, WindowsAndMessaging::PostMessageW},
    },
    core::{BSTR, IUnknown, IUnknownImpl, Interface, Result, implement},
};

#[implement(IRawElementProviderSimple, IInvokeProvider)]
struct PetButton {
    handle: usize,
}

impl IInvokeProvider_Impl for PetButton_Impl {
    fn Invoke(&self) -> Result<()> {
        unsafe { PostMessageW(Some(HWND(self.handle as _)), ACTIVATE, WPARAM(0), LPARAM(0)) }
    }
}
impl IRawElementProviderSimple_Impl for PetButton_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }
    fn GetPatternProvider(&self, id: UIA_PATTERN_ID) -> Result<IUnknown> {
        if id == UIA_InvokePatternId {
            self.to_interface::<IInvokeProvider>().cast()
        } else {
            Err(E_NOINTERFACE.into())
        }
    }
    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        Ok(if id == UIA_NamePropertyId {
            "Mirelle · Choose files".into()
        } else if id == UIA_AutomationIdPropertyId {
            "Mirelle.Choose".into()
        } else if id == UIA_ControlTypePropertyId {
            UIA_ButtonControlTypeId.0.into()
        } else if id == UIA_HelpTextPropertyId {
            "Choose local PDFs, PNGs or JPEGs, or return to the current task.".into()
        } else if id == UIA_IsInvokePatternAvailablePropertyId {
            true.into()
        } else {
            VARIANT::default()
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(HWND(self.handle as _)) }
    }
}

pub(super) fn object(h: *mut core::ffi::c_void, w: usize, l: isize) -> Option<isize> {
    if l as i32 != UiaRootObjectId {
        return None;
    }
    let provider: IRawElementProviderSimple = PetButton { handle: h as usize }.into();
    Some(unsafe { UiaReturnRawElementProvider(HWND(h), WPARAM(w), LPARAM(l), &provider) }.0)
}
pub(super) fn speak(h: *mut core::ffi::c_void, s: &str) {
    if s.is_empty() {
        return;
    }
    // Notification is a courtesy. Failure cannot influence any draft decision.
    unsafe {
        if UiaClientsAreListening().as_bool()
            && let Ok(p) = UiaHostProviderFromHwnd(HWND(h))
        {
            let _ = UiaRaiseNotificationEvent(
                &p,
                NotificationKind_Other,
                NotificationProcessing_ImportantMostRecent,
                &BSTR::from(s),
                &BSTR::from("Mirelle.Status"),
            );
        }
    }
}

#[test]
#[ignore = "UX14 needs an interactive, disposable Win32 desktop"]
fn ux14_reader_exposes_one_named_action_and_posts_to_the_ui_thread() {
    use super::{Event, Windows, dialogs::Apartment, pop};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
    };

    let _ole = Apartment::new().unwrap();
    let host = Windows::open().unwrap();
    assert_eq!(object(host.pet, 0, 0), None);
    let provider: IRawElementProviderSimple = PetButton {
        handle: host.pet as usize,
    }
    .into();
    // Inspect the real COM vtable without requiring a cross-process UIA
    // client. Windows integration separately checks the host bridge.
    unsafe {
        assert_eq!(
            provider.ProviderOptions().unwrap(),
            ProviderOptions_ServerSideProvider
        );
        let property = |id| provider.GetPropertyValue(id).unwrap();
        let text = |id| BSTR::try_from(&property(id)).unwrap().to_string();
        assert_eq!(text(UIA_AutomationIdPropertyId), "Mirelle.Choose");
        assert_eq!(text(UIA_NamePropertyId), "Mirelle · Choose files");
        assert!(text(UIA_HelpTextPropertyId).contains("return to the current task"));
        // Check the actual discriminant before reading each union. Coercion
        // could mask a provider returning the correct value in the wrong type.
        use windows::Win32::System::Variant::{VT_BOOL, VT_I4};
        let button_type = property(UIA_ControlTypePropertyId);
        assert_eq!(button_type.vt(), VT_I4);
        assert_eq!(
            button_type.Anonymous.Anonymous.Anonymous.lVal,
            UIA_ButtonControlTypeId.0
        );
        let action_available = property(UIA_IsInvokePatternAvailablePropertyId);
        assert_eq!(action_available.vt(), VT_BOOL);
        assert_eq!(action_available.Anonymous.Anonymous.Anonymous.boolVal.0, -1);
        assert!(property(UIA_ValueValuePropertyId).is_empty());
        assert!(provider.GetPatternProvider(UIA_ValuePatternId).is_err());
        let action: IInvokeProvider = provider
            .GetPatternProvider(UIA_InvokePatternId)
            .unwrap()
            .cast()
            .unwrap();
        while pop().is_some() {}
        action.Invoke().unwrap();
        assert!(pop().is_none());
        let mut msg = MSG::default();
        assert_ne!(
            PeekMessageW(&mut msg, host.pet, ACTIVATE, ACTIVATE, PM_REMOVE),
            0
        );
        DispatchMessageW(&msg);
        assert!(matches!(pop(), Some(Event::Activate)));
        assert!(pop().is_none());
        assert_eq!(
            PeekMessageW(&mut msg, host.pet, ACTIVATE, ACTIVATE, PM_REMOVE),
            0
        );
    }
}
