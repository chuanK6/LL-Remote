use crate::model::{SunshineDeviceOption, SunshineDeviceOptions};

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
        let (outputs, adapters) = enumerate_displays();
        let audio_sinks = enumerate_audio_sinks();
        SunshineDeviceOptions {
            outputs,
            audio_sinks,
            adapters,
        }
    }

    fn enumerate_displays() -> (Vec<SunshineDeviceOption>, Vec<SunshineDeviceOption>) {
        let mut outputs = Vec::new();
        let mut adapters = Vec::new();
        let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
            return (outputs, adapters);
        };

        for adapter_index in 0..32 {
            let adapter = match unsafe { factory.EnumAdapters1(adapter_index) } {
                Ok(adapter) => adapter,
                Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(_) => continue,
            };
            if let Ok(description) = unsafe { adapter.GetDesc1() } {
                let name = wide_string(&description.Description);
                if !name.is_empty() {
                    adapters.push(SunshineDeviceOption {
                        value: name.clone(),
                        label: name,
                    });
                }
            }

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
                    outputs.push(SunshineDeviceOption {
                        value: name.clone(),
                        label: name,
                    });
                }
            }
        }

        sort_options(&mut outputs);
        sort_options(&mut adapters);
        (outputs, adapters)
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
