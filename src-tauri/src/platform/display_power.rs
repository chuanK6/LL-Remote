use serde::{Deserialize, Serialize};
use std::{io, ptr};
use uuid::Uuid;
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::{CloseHandle, GetLastError, LocalFree, ERROR_ALREADY_EXISTS, ERROR_SUCCESS},
        System::{
            Power::{
                PowerGetActiveScheme, PowerReadACValueIndex, PowerReadDCValueIndex,
                PowerSetActiveScheme, PowerSettingAccessCheck, PowerWriteACValueIndex,
                PowerWriteDCValueIndex, ACCESS_AC_POWER_SETTING_INDEX,
                ACCESS_DC_POWER_SETTING_INDEX,
            },
            Registry::RegFlushKey,
            Threading::CreateMutexW,
        },
    },
};
use winreg::{
    enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE},
    RegKey,
};

const DISPLAY_SUBGROUP: GUID = GUID::from_u128(0x7516b95f_f776_4464_8c53_06167f40cc99);
const DISPLAY_IDLE: GUID = GUID::from_u128(0x3c0bc021_c8a8_4e07_a973_6b14cbcb2b7e);
const LOCKED_DISPLAY_IDLE: GUID = GUID::from_u128(0x8ec4b3a5_6868_48c2_be75_4f3044be88a7);
const BACKUP_KEY: &str = r"SOFTWARE\LLRemote\Power";
const BACKUP_VALUE: &str = "DisplayTimeoutsV1";

pub(super) struct DisplayPower {
    _lease: DisplayLease,
}

impl DisplayPower {
    pub(super) fn recover() -> io::Result<()> {
        if let Some(_lease) = DisplayLease::try_acquire()? {
            Self::restore_pending()?;
        }
        Ok(())
    }

    pub(super) fn start() -> io::Result<Self> {
        let lease = DisplayLease::try_acquire()?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::AlreadyExists,
                "另一个 LL远程实例正在管理显示超时",
            )
        })?;
        Self::restore_pending()?;

        let scheme = active_scheme()?;
        let mut seconds = [0; 4];
        for (setting, original) in SETTINGS.iter().zip(&mut seconds) {
            *original = setting.read(scheme)?;
            if *original != 0 {
                setting.check_policy()?;
            }
        }
        if seconds != [0; 4] {
            let backup = DisplayTimeouts { scheme, seconds };
            let (key, _) = RegKey::predef(HKEY_LOCAL_MACHINE).create_subkey(BACKUP_KEY)?;
            key.set_value(BACKUP_VALUE, &serde_json::to_string(&backup)?)?;
            win32(unsafe { RegFlushKey(key.raw_handle()) })?;
            if let Err(error) = backup.apply() {
                if let Err(restore) = Self::restore_pending() {
                    return Err(io::Error::other(format!(
                        "{error}；恢复原显示超时失败（{restore}），下次启动将重试"
                    )));
                }
                return Err(error);
            }
        }
        Ok(Self { _lease: lease })
    }

    pub(super) fn restore(&self) -> io::Result<()> {
        Self::restore_pending()
    }

    fn restore_pending() -> io::Result<()> {
        let key = match RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags(BACKUP_KEY, KEY_READ | KEY_WRITE)
        {
            Ok(key) => key,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        let backup: String = match key.get_value(BACKUP_VALUE) {
            Ok(value) => value,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        let backup: DisplayTimeouts = serde_json::from_str(&backup)?;
        backup.restore()?;
        key.delete_value(BACKUP_VALUE)?;
        win32(unsafe { RegFlushKey(key.raw_handle()) })
    }
}

// The name stays reserved until this handle closes, independent of the calling thread.
struct DisplayLease(isize);

impl DisplayLease {
    fn try_acquire() -> io::Result<Option<Self>> {
        let name: Vec<u16> = r"Global\LLRemote-DisplayTimeouts-09e4957d"
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let handle = unsafe { CreateMutexW(ptr::null(), 0, name.as_ptr()) };
        let status = unsafe { GetLastError() };
        if handle.is_null() {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let lease = Self(handle as isize);
        Ok((status != ERROR_ALREADY_EXISTS).then_some(lease))
    }
}

impl Drop for DisplayLease {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0 as _) };
    }
}

#[derive(Serialize, Deserialize)]
struct DisplayTimeouts {
    scheme: Uuid,
    seconds: [u32; 4],
}

impl DisplayTimeouts {
    fn apply(&self) -> io::Result<()> {
        for (setting, original) in SETTINGS.iter().zip(self.seconds) {
            if original != 0 {
                setting.write(self.scheme, 0)?;
            }
        }
        if active_scheme()? != self.scheme {
            return Err(io::Error::other("Windows 已切换电源计划，请重新开启常亮"));
        }
        activate(self.scheme)?;
        for setting in &SETTINGS {
            if setting.read(self.scheme)? != 0 {
                return Err(io::Error::other("Windows 显示超时写入后的读回值不是“从不”"));
            }
        }
        Ok(())
    }

    fn restore(&self) -> io::Result<()> {
        let mut result = Ok(());
        for (setting, original) in SETTINGS.iter().zip(self.seconds) {
            if original == 0 {
                continue;
            }
            // Keep timeouts explicitly changed to another value while LLRemote was active.
            let restored = match setting.read(self.scheme) {
                Ok(0) => setting.write(self.scheme, original),
                Ok(_) => Ok(()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(error),
            };
            result = result.and(restored);
        }
        if active_scheme()? == self.scheme {
            result = result.and(activate(self.scheme));
        }
        result
    }
}

struct Setting {
    guid: GUID,
    on_battery: bool,
}

const SETTINGS: [Setting; 4] = [
    Setting {
        guid: DISPLAY_IDLE,
        on_battery: false,
    },
    Setting {
        guid: DISPLAY_IDLE,
        on_battery: true,
    },
    Setting {
        guid: LOCKED_DISPLAY_IDLE,
        on_battery: false,
    },
    Setting {
        guid: LOCKED_DISPLAY_IDLE,
        on_battery: true,
    },
];

impl Setting {
    fn check_policy(&self) -> io::Result<()> {
        let access = if self.on_battery {
            ACCESS_DC_POWER_SETTING_INDEX
        } else {
            ACCESS_AC_POWER_SETTING_INDEX
        };
        win32(unsafe { PowerSettingAccessCheck(access, &self.guid) })
    }

    fn read(&self, scheme: Uuid) -> io::Result<u32> {
        let scheme = GUID::from_u128(scheme.as_u128());
        let read = if self.on_battery {
            PowerReadDCValueIndex
        } else {
            PowerReadACValueIndex
        };
        let mut seconds = 0;
        win32(unsafe {
            read(
                ptr::null_mut(),
                &scheme,
                &DISPLAY_SUBGROUP,
                &self.guid,
                &mut seconds,
            )
        })?;
        Ok(seconds)
    }

    fn write(&self, scheme: Uuid, seconds: u32) -> io::Result<()> {
        let scheme = GUID::from_u128(scheme.as_u128());
        let write = if self.on_battery {
            PowerWriteDCValueIndex
        } else {
            PowerWriteACValueIndex
        };
        win32(unsafe {
            write(
                ptr::null_mut(),
                &scheme,
                &DISPLAY_SUBGROUP,
                &self.guid,
                seconds,
            )
        })
    }
}

fn active_scheme() -> io::Result<Uuid> {
    let mut scheme = ptr::null_mut();
    win32(unsafe { PowerGetActiveScheme(ptr::null_mut(), &mut scheme) })?;
    if scheme.is_null() {
        return Err(io::Error::other("Windows 没有返回当前电源计划"));
    }
    let guid = unsafe {
        let guid = *scheme;
        LocalFree(scheme.cast());
        guid
    };
    Ok(Uuid::from_fields(
        guid.data1,
        guid.data2,
        guid.data3,
        &guid.data4,
    ))
}

fn activate(scheme: Uuid) -> io::Result<()> {
    win32(unsafe { PowerSetActiveScheme(ptr::null_mut(), &GUID::from_u128(scheme.as_u128())) })
}

fn win32(status: u32) -> io::Result<()> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}
