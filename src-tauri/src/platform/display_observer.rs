#[cfg(windows)]
mod native {
    use std::sync::{
        atomic::{AtomicU32, Ordering},
        Once,
    };
    use windows_sys::{
        core::GUID,
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            System::{
                LibraryLoader::GetModuleHandleW,
                Power::{
                    RegisterPowerSettingNotification, UnregisterPowerSettingNotification,
                    POWERBROADCAST_SETTING,
                },
            },
            UI::WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
                TranslateMessage, MSG, PBT_POWERSETTINGCHANGE, WM_DEVICECHANGE, WM_DISPLAYCHANGE,
                WM_POWERBROADCAST, WNDCLASSW,
            },
        },
    };
    const DISPLAY_STATE: GUID = GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);
    static START: Once = Once::new();
    static STATE: AtomicU32 = AtomicU32::new(3);
    pub(super) static REVISION: AtomicU32 = AtomicU32::new(0);
    // The power setting buffer belongs to Windows and is valid only for the
    // duration of WM_POWERBROADCAST. Consume the DWORD before returning.
    unsafe fn display_changed(
        state: &AtomicU32,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> bool {
        match message {
            WM_DISPLAYCHANGE | WM_DEVICECHANGE => return true,
            WM_POWERBROADCAST if wparam == PBT_POWERSETTINGCHANGE as usize && lparam != 0 => {}
            _ => return false,
        }
        let setting = lparam as *const POWERBROADCAST_SETTING;
        let guid = (*setting).PowerSetting;
        if guid.data1 != DISPLAY_STATE.data1
            || guid.data2 != DISPLAY_STATE.data2
            || guid.data3 != DISPLAY_STATE.data3
            || guid.data4 != DISPLAY_STATE.data4
            || (*setting).DataLength < 4
        {
            return false;
        }
        let value = std::ptr::addr_of!((*setting).Data)
            .cast::<u32>()
            .read_unaligned();
        value <= 2 && state.swap(value, Ordering::SeqCst) != value
    }

    unsafe extern "system" fn window_proc(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if display_changed(&STATE, message, wparam, lparam) {
            REVISION.fetch_add(1, Ordering::Release);
        }
        DefWindowProcW(window, message, wparam, lparam)
    }

    #[test]
    fn topology_and_distinct_display_power_messages_trigger_checks() {
        #[repr(C)]
        struct PowerMessage {
            guid: GUID,
            len: u32,
            value: u32,
        }
        let state = AtomicU32::new(3);
        let send = |guid, len, value| {
            let setting = PowerMessage { guid, len, value };
            unsafe {
                display_changed(
                    &state,
                    WM_POWERBROADCAST,
                    PBT_POWERSETTINGCHANGE as usize,
                    std::ptr::from_ref(&setting) as LPARAM,
                )
            }
        };
        unsafe {
            assert!(display_changed(&state, WM_DISPLAYCHANGE, 0, 0));
            assert!(display_changed(&state, WM_DEVICECHANGE, 0, 0));
            assert!(!display_changed(
                &state,
                WM_POWERBROADCAST,
                PBT_POWERSETTINGCHANGE as usize,
                0
            ));
            assert!(!display_changed(&state, WM_POWERBROADCAST, 0, 0));
        }
        for value in [1, 2, 0, 1] {
            assert!(send(DISPLAY_STATE, 4, value));
            assert!(!send(DISPLAY_STATE, 4, value));
        }
        assert!(!send(GUID::default(), 4, 0));
        assert!(!send(DISPLAY_STATE, 1, 0));
        assert!(!send(DISPLAY_STATE, 4, 3));
        assert_eq!(state.load(Ordering::SeqCst), 1);
    }
    pub fn powered() -> Option<bool> {
        START.call_once(|| {
            let _ = std::thread::Builder::new()
                .name("ll-display-state".into())
                .spawn(|| unsafe {
                    let name: Vec<u16> = "LLRemote.DisplayState"
                        .encode_utf16()
                        .chain(Some(0))
                        .collect();
                    let module = GetModuleHandleW(std::ptr::null());
                    let mut class: WNDCLASSW = std::mem::zeroed();
                    class.lpfnWndProc = Some(window_proc);
                    class.hInstance = module;
                    class.lpszClassName = name.as_ptr();
                    if RegisterClassW(&class) == 0 {
                        return;
                    }
                    let window = CreateWindowExW(
                        0,
                        name.as_ptr(),
                        name.as_ptr(),
                        0,
                        0,
                        0,
                        0,
                        0,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        module,
                        std::ptr::null(),
                    );
                    if window.is_null() {
                        return;
                    }
                    let notification = RegisterPowerSettingNotification(window, &DISPLAY_STATE, 0);
                    let mut message: MSG = std::mem::zeroed();
                    while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                        TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                    if notification != 0 {
                        UnregisterPowerSettingNotification(notification);
                    }
                });
        });
        match STATE.load(Ordering::SeqCst) {
            0 => Some(false),
            1 | 2 => Some(true),
            _ => None,
        }
    }
}
pub(crate) fn display_powered() -> Option<bool> {
    #[cfg(windows)]
    {
        native::powered()
    }
    #[cfg(not(windows))]
    {
        None
    }
}
pub(crate) fn display_revision() -> u32 {
    #[cfg(windows)]
    {
        native::REVISION.load(std::sync::atomic::Ordering::Acquire)
    }
    #[cfg(not(windows))]
    {
        0
    }
}
pub(crate) fn request_display_wake() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Power::{SetThreadExecutionState, ES_DISPLAY_REQUIRED};
        SetThreadExecutionState(ES_DISPLAY_REQUIRED);
    }
}
#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn native_observer_receives_initial_windows_display_state() {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            if super::display_powered().is_some() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("Windows did not deliver the initial display power notification");
    }
}
