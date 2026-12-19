// A monitor may keep its EDID and active Windows path while asleep. Match
// Sunshine's Desktop Duplication precheck instead of trusting that path alone.
pub(crate) fn display_capture_available(output: &str) -> Option<bool> {
    if !output.starts_with(r"\\.\DISPLAY") || output.len() >= 64 {
        return None;
    }
    #[cfg(windows)]
    { unsafe { native::probe(output) } }
    #[cfg(not(windows))]
    { None }
}

#[cfg(windows)]
mod native {
    use windows::{
        core::Interface,
        Win32::{Foundation::HMODULE, Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::{D3D11CreateDevice, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION},
            Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput1, DXGI_ERROR_NOT_FOUND},
        }},
    };

    // Permission on the secure desktop and duplication resource limits do
    // not mean the physical monitor is off. Preserve it for those failures.
    pub(super) fn failure(code: u32) -> Option<bool> {
        match code {
            0x887A0004 | 0x887A0005 | 0x887A0007 | 0x887A0026 => Some(false),
            _ => None,
        }
    }

    pub(super) unsafe fn probe(selected: &str) -> Option<bool> {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        // Bounded enumeration; incomplete queries remain unknown.
        for adapter_index in 0..32 {
            let adapter = match factory.EnumAdapters1(adapter_index) {
                Ok(adapter) => adapter,
                Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => return Some(false),
                Err(_) => return None,
            };
            for output_index in 0..64 {
                let output = match adapter.EnumOutputs(output_index) {
                    Ok(output) => output,
                    Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => break,
                    Err(_) => return None,
                };
                let desc = output.GetDesc().ok()?;
                let length = desc.DeviceName.iter().position(|value| *value == 0)
                    .unwrap_or(desc.DeviceName.len());
                let name = String::from_utf16_lossy(&desc.DeviceName[..length]);
                if !name.eq_ignore_ascii_case(selected) { continue; }
                if !desc.AttachedToDesktop.as_bool() { return Some(false); }
                let mut device = None;
                if let Err(error) = D3D11CreateDevice(
                    &adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION,
                    Some(&mut device), None, None,
                ) {
                    return failure(error.code().0 as u32);
                }
                let device = device?;
                let output: IDXGIOutput1 = output.cast().ok()?;
                // The duplication is immediately released. No frame is read,
                // display layout changed, or input sent by this probe.
                return match output.DuplicateOutput(&device) {
                    Ok(_) => Some(true),
                    Err(error) => failure(error.code().0 as u32),
                };
            }
        }
        None
    }
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn secure_desktop_and_resource_limits_do_not_trigger_virtual_switch() {
        for code in [0x80070005, 0x887A0022, 0x887A0028, 0x80004005] {
            assert_eq!(super::native::failure(code), None);
        }
        for code in [0x887A0004, 0x887A0005, 0x887A0007, 0x887A0026] {
            assert_eq!(super::native::failure(code), Some(false));
        }
    }

    #[test]
    #[ignore = "read-only native display check; requires a usable physical desktop"]
    fn native_capture_probe_duplicates_primary_and_rejects_missing_output() {
        use windows_sys::Win32::Graphics::Gdi::{
            EnumDisplayDevicesW, DISPLAY_DEVICEW, DISPLAY_DEVICE_PRIMARY_DEVICE,
        };
        let mut selected = None;
        for index in 0..32 {
            let mut device: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
            device.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
            if unsafe { EnumDisplayDevicesW(std::ptr::null(), index, &mut device, 0) } == 0 { break; }
            if device.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE != 0 {
                let length = device.DeviceName.iter().position(|value| *value == 0).unwrap();
                selected = Some(String::from_utf16_lossy(&device.DeviceName[..length]));
                break;
            }
        }
        assert_eq!(super::display_capture_available(&selected.expect("physical primary output")), Some(true));
        assert_eq!(super::display_capture_available(r"\\.\DISPLAY99999"), Some(false));
    }
}
