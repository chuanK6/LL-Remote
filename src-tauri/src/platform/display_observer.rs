#[cfg(windows)]
mod native {
    use std::sync::{Once, atomic::{AtomicU32, Ordering}};
    use windows_sys::{core::GUID, Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, Power::{RegisterPowerSettingNotification, UnregisterPowerSettingNotification, POWERBROADCAST_SETTING}},
        UI::WindowsAndMessaging::{CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, TranslateMessage, MSG, WNDCLASSW, WM_POWERBROADCAST, PBT_POWERSETTINGCHANGE},
    }};
    const DISPLAY_STATE: GUID=GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);
    static START: Once=Once::new();
    static STATE: AtomicU32=AtomicU32::new(3);
    unsafe extern "system" fn window_proc(window: HWND, message:u32, wparam:WPARAM, lparam:LPARAM)->LRESULT {
        if message==WM_POWERBROADCAST && wparam==PBT_POWERSETTINGCHANGE as usize && lparam!=0 {
            let setting=&*(lparam as *const POWERBROADCAST_SETTING);
            let guid=setting.PowerSetting;
            if guid.data1==DISPLAY_STATE.data1 && guid.data2==DISPLAY_STATE.data2 && guid.data3==DISPLAY_STATE.data3 && guid.data4==DISPLAY_STATE.data4 && setting.DataLength>=4 {
                let value=std::ptr::read_unaligned(setting.Data.as_ptr() as *const u32);
                if value<=2 {STATE.store(value,Ordering::SeqCst);}
            }
        }
        DefWindowProcW(window,message,wparam,lparam)
    }
    pub fn powered()->Option<bool> {
        START.call_once(|| {
            let _=std::thread::Builder::new().name("ll-display-state".into()).spawn(|| unsafe {
                let name:Vec<u16>="LLRemote.DisplayState".encode_utf16().chain(Some(0)).collect();
                let module=GetModuleHandleW(std::ptr::null());
                let mut class:WNDCLASSW=std::mem::zeroed();class.lpfnWndProc=Some(window_proc);class.hInstance=module;class.lpszClassName=name.as_ptr();
                if RegisterClassW(&class)==0 {return;}
                let window=CreateWindowExW(0,name.as_ptr(),name.as_ptr(),0,0,0,0,0,std::ptr::null_mut(),std::ptr::null_mut(),module,std::ptr::null());
                if window.is_null(){return;}
                let notification=RegisterPowerSettingNotification(window,&DISPLAY_STATE,0);
                let mut message:MSG=std::mem::zeroed();
                while GetMessageW(&mut message,std::ptr::null_mut(),0,0)>0 {TranslateMessage(&message);DispatchMessageW(&message);}
                if notification!=0{UnregisterPowerSettingNotification(notification);}
            });
        });
        match STATE.load(Ordering::SeqCst){0=>Some(false),1|2=>Some(true),_=>None}
    }
}
pub(crate) fn display_powered()->Option<bool> {
    #[cfg(windows)] {native::powered()}
    #[cfg(not(windows))] {None}
}
pub(crate) fn request_display_wake() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Power::{SetThreadExecutionState, ES_DISPLAY_REQUIRED};
        SetThreadExecutionState(ES_DISPLAY_REQUIRED);
    }
}
#[cfg(all(test,windows))]
mod tests {
    #[test]
    fn native_observer_receives_initial_windows_display_state() {
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(2);
        while std::time::Instant::now()<deadline {
            if super::display_powered().is_some(){return;}
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("Windows did not deliver the initial display power notification");
    }
}
