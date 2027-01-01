use crate::model::{SunshineDeviceOption, SunshineDeviceOptions};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CaptureAdapter {
    pub name: String,
    pub vendor: u32,
}

// Keep the output-to-adapter association before the settings lists are sorted
// and de-duplicated. Adapter order, monitor numbers and GPU preference are not
// interchangeable on hybrid laptops.
#[derive(Default)]
struct Displays {
    outputs: Vec<SunshineDeviceOption>,
    adapters: Vec<SunshineDeviceOption>,
    attached: Vec<(String, CaptureAdapter)>,
    vendors: Vec<u32>,
}

impl Displays {
    fn capture_adapter(&self, output: &str) -> Option<CaptureAdapter> {
        let mut matches = self.attached.iter().filter(|(name, _)| name.eq_ignore_ascii_case(output));
        let (_, adapter) = matches.next()?;
        if matches.next().is_some() || adapter.name.encode_utf16().count() > 127
            || adapter.name.chars().any(char::is_control) || adapter.name.trim().is_empty()
        {
            return None;
        }
        Some(adapter.clone())
    }
}

pub(crate) fn capture_adapter(output: &str) -> Option<CaptureAdapter> {
    #[cfg(windows)]
    { windows_devices::enumerate_displays().capture_adapter(output) }
    #[cfg(not(windows))]
    { let _ = output; None }
}

pub(crate) fn hardware_gpu_vendors() -> Vec<u32> {
    #[cfg(windows)]
    { windows_devices::enumerate_displays().vendors }
    #[cfg(not(windows))]
    { Vec::new() }
}

pub(crate) fn sunshine_device_options() -> SunshineDeviceOptions {
    #[cfg(windows)]
    {
        windows_devices::enumerate()
    }
    #[cfg(not(windows))]
    {
        SunshineDeviceOptions::default()
    }
}

// SDL2-compat reports a generic "System default" for its default device.
// Read its current display name separately. Keep the SDL selection empty.
pub(crate) fn default_audio_output() -> Option<String> {
    #[cfg(windows)]
    { windows_devices::default_audio_output() }
    #[cfg(not(windows))]
    { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_identity_wins_over_gpu_order_and_duplicate_names_are_ambiguous() {
        let intel = CaptureAdapter { name: "Intel(R) UHD Graphics 620".into(), vendor: 0x8086 };
        let nvidia = CaptureAdapter { name: "NVIDIA GeForce MX150".into(), vendor: 0x10de };
        let mut displays = Displays::default();
        displays.attached.push((r"\\.\DISPLAY21".into(), nvidia.clone()));
        displays.attached.push((r"\\.\DISPLAY1".into(), intel.clone()));
        assert_eq!(displays.capture_adapter(r"\\.\display1"), Some(intel));
        assert_eq!(displays.capture_adapter(r"\\.\DISPLAY21"), Some(nvidia.clone()));
        assert_eq!(displays.capture_adapter(r"\\.\DISPLAY2"), None);
        displays.attached.push((r"\\.\DISPLAY1".into(), nvidia));
        assert_eq!(displays.capture_adapter(r"\\.\DISPLAY1"), None);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "read-only active desktop and hardware DXGI adapter association"]
    fn native_capture_adapter_matches_hardware_and_excludes_missing_outputs() {
        let displays = windows_devices::enumerate_displays();
        let (output, expected) = displays.attached.first().expect("one active hardware output");
        assert_eq!(capture_adapter(output).as_ref(), Some(expected));
        assert!(hardware_gpu_vendors().contains(&expected.vendor));
        assert_eq!(capture_adapter(r"\\.\DISPLAY99999"), None);
        println!("DXGI physical GPU vendor {:#06x}, {} GPU vendors", expected.vendor, displays.vendors.len());
    }
}

#[cfg(windows)]
mod windows_devices {
    use super::*;
    use std::collections::HashMap;
    use windows::Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ERROR_NOT_FOUND},
        Media::Audio::{
            eRender, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
        },
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
            COINIT_MULTITHREADED, STGM_READ,
        },
        System::Variant::VT_LPWSTR,
    };

    pub(super) fn enumerate() -> SunshineDeviceOptions {
        let Displays { outputs, adapters, .. } = enumerate_displays();
        let audio_sinks = enumerate_audio_sinks();
        SunshineDeviceOptions {
            outputs,
            audio_sinks,
            adapters,
        }
    }

    pub(super) fn enumerate_displays() -> Displays {
        let mut displays = Displays::default();
        let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
            return displays;
        };

        for adapter_index in 0..32 {
            let adapter = match unsafe { factory.EnumAdapters1(adapter_index) } {
                Ok(adapter) => adapter,
                Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(_) => continue,
            };
            let gpu = unsafe { adapter.GetDesc1() }.ok().and_then(|description| {
                let name = wide_string(&description.Description);
                if name.is_empty() { return None; }
                displays.adapters.push(SunshineDeviceOption {
                    value: name.clone(),
                    label: name.clone(),
                });
                use windows::Win32::Graphics::Dxgi::DXGI_ADAPTER_FLAG_SOFTWARE;
                if description.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 { return None; }
                if !displays.vendors.contains(&description.VendorId) {
                    displays.vendors.push(description.VendorId);
                }
                Some(CaptureAdapter { name, vendor: description.VendorId })
            });

            for output_index in 0..64 {
                let output = match unsafe { adapter.EnumOutputs(output_index) } {
                    Ok(output) => output,
                    Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => break,
                    Err(_) => continue,
                };
                let Ok(description) = (unsafe { output.GetDesc() }) else {
                    continue;
                };
                let name = wide_string(&description.DeviceName);
                if !name.is_empty() {
                    if let Some(gpu) = gpu.as_ref().filter(|_| description.AttachedToDesktop.as_bool()) {
                        displays.attached.push((name.clone(), gpu.clone()));
                    }
                    displays.outputs.push(SunshineDeviceOption {
                        value: name.clone(),
                        label: name,
                    });
                }
            }
        }

        sort_options(&mut displays.outputs);
        sort_options(&mut displays.adapters);
        displays
    }

    pub(super) fn default_audio_output() -> Option<String> {
        let _com = ComApartment::open().ok()?;
        let devices: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()?;
        let device = unsafe {
            devices.GetDefaultAudioEndpoint(eRender, windows::Win32::Media::Audio::eMultimedia)
        }.ok()?;
        endpoint_name(&device).filter(|name| !name.trim().is_empty())
    }

    fn enumerate_audio_sinks() -> Vec<SunshineDeviceOption> {
        let Ok(_com) = ComApartment::open() else {
            return Vec::new();
        };
        let devices: IMMDeviceEnumerator =
            match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
                Ok(devices) => devices,
                Err(_) => return Vec::new(),
            };
        let Ok(endpoints) = (unsafe { devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) })
        else {
            return Vec::new();
        };
        let Ok(count) = (unsafe { endpoints.GetCount() }) else {
            return Vec::new();
        };

        let mut entries = Vec::new();
        for index in 0..count {
            let Ok(device) = (unsafe { endpoints.Item(index) }) else {
                continue;
            };
            let Some(value) = endpoint_id(&device) else {
                continue;
            };
            let Some(label) = endpoint_name(&device) else {
                continue;
            };
            if !label.trim().is_empty() {
                entries.push((value, label.trim().to_owned()));
            }
        }

        let mut label_counts = HashMap::new();
        for (_, label) in &entries {
            *label_counts.entry(label.clone()).or_insert(0usize) += 1;
        }
        let mut options = entries
            .into_iter()
            .map(|(value, label)| {
                let label = if label_counts.get(&label).copied().unwrap_or_default() > 1 {
                    format!("{label} · {}", endpoint_suffix(&value))
                } else {
                    label
                };
                SunshineDeviceOption { value, label }
            })
            .collect::<Vec<_>>();
        sort_options(&mut options);
        options
    }

    fn endpoint_id(device: &IMMDevice) -> Option<String> {
        let id = unsafe { device.GetId() }.ok()?;
        let value = unsafe { id.to_string() }.ok();
        unsafe { CoTaskMemFree(Some(id.as_ptr().cast())) };
        value.filter(|value| !value.is_empty())
    }

    fn endpoint_name(device: &IMMDevice) -> Option<String> {
        let properties = unsafe { device.OpenPropertyStore(STGM_READ) }.ok()?;
        let value = unsafe { properties.GetValue(&PKEY_Device_FriendlyName) }.ok()?;
        if value.vt() != VT_LPWSTR {
            return None;
        }
        unsafe { value.Anonymous.Anonymous.Anonymous.pwszVal.to_string() }.ok()
    }

    fn endpoint_suffix(value: &str) -> String {
        value
            .rsplit('#')
            .next()
            .unwrap_or(value)
            .chars()
            .take(8)
            .collect()
    }

    fn sort_options(options: &mut Vec<SunshineDeviceOption>) {
        options.sort_by(|left, right| {
            left.label
                .to_lowercase()
                .cmp(&right.label.to_lowercase())
                .then_with(|| left.value.cmp(&right.value))
        });
        options.dedup_by(|left, right| left.value == right.value);
    }

    fn wide_string(value: &[u16]) -> String {
        let length = value
            .iter()
            .position(|character| *character == 0)
            .unwrap_or(value.len());
        String::from_utf16_lossy(&value[..length]).trim().to_owned()
    }

    struct ComApartment;

    impl ComApartment {
        fn open() -> windows::core::Result<Self> {
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
            Ok(Self)
        }
    }

    impl Drop for ComApartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
}
