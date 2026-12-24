//! Run the bundled Sunshine in the LL user's session with the service's SYSTEM
//! token, as the upstream Sunshine service does for secure-desktop capture.

use crate::error::{AppError, ErrorCode, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[cfg(windows)]
fn sunshine_path(path: &Path) -> PathBuf {
    use std::path::{Component, Prefix};
    let mut components = path.components();
    let mut normal = match components.next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::VerbatimDisk(drive) => PathBuf::from(format!("{}:", char::from(drive))),
            Prefix::VerbatimUNC(server, share) => {
                let mut unc = PathBuf::from(r"\\");
                unc.push(server);
                unc.push(share);
                unc
            }
            _ => return path.to_path_buf(),
        },
        _ => return path.to_path_buf(),
    };
    normal.extend(components);
    normal
}

#[derive(Serialize, Deserialize)]
pub struct Launch {
    pub engine_root: PathBuf,
    pub config: PathBuf,
    pub output: Option<String>,
    pub adaptive_display: bool,
    #[serde(default)]
    pub software_encoder: bool,
    owner_pid: u32,
    owner_created: u64,
}

impl Launch {
    pub fn new(
        engine_root: PathBuf,
        config: PathBuf,
        output: Option<String>,
        adaptive_display: bool,
    ) -> Self {
        Self {
            engine_root,
            config,
            output,
            adaptive_display,
            software_encoder: false,
            owner_pid: std::process::id(),
            owner_created: 0,
        }
    }

    fn arguments(&self) -> Vec<String> {
        // Desktop Duplication supports the secure desktop with a SYSTEM token.
        // WGC may keep returning the last normal-desktop frame during UAC.
        let mut arguments = vec![
            self.config.to_string_lossy().into_owned(),
            "capture=ddx".into(),
        ];
        if let Some(output) = &self.output {
            arguments.push(format!("output_name={output}"));
        }
        if self.adaptive_display || self.output.is_some() {
            arguments.push("dd_configuration_option=disabled".into());
        }
        if self.adaptive_display && self.software_encoder {
            // Software H.264 consumes system memory on either adapter. Avoid
            // expensive x265 on the low-power CPUs found in hybrid laptops.
            arguments.extend(["encoder=software", "sw_preset=ultrafast", "hevc_mode=1", "av1_mode=1"]
                .into_iter().map(String::from));
        }
        arguments
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::{
        ffi::OsStr,
        io,
        os::windows::ffi::OsStrExt,
        ptr,
        sync::{
            atomic::{AtomicIsize, Ordering},
            OnceLock,
        },
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::{CloseHandle, GetLastError, FILETIME, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Security::{
            DuplicateTokenEx, SecurityImpersonation, SetTokenInformation, TokenPrimary,
            TokenSessionId, TOKEN_ALL_ACCESS, TOKEN_DUPLICATE,
        },
        System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
                SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            },
            RemoteDesktop::ProcessIdToSessionId,
            Services::*,
            Threading::{
                CreateEventW, CreateProcessAsUserW, GetCurrentProcess, GetProcessTimes,
                OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, ResumeThread, SetEvent,
                TerminateProcess, WaitForMultipleObjects, WaitForSingleObject, CREATE_NO_WINDOW,
                CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, STARTUPINFOW,
            },
        },
    };

    static SERVICE_NAME: OnceLock<Vec<u16>> = OnceLock::new();
    static STOP_EVENT: AtomicIsize = AtomicIsize::new(0);
    static STATUS_HANDLE: AtomicIsize = AtomicIsize::new(0);

    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    pub struct CaptureService {
        // SCM handles can be used on any thread. Store the handle as an integer
        // so the controller can move into tokio's blocking pool for shutdown.
        handle: isize,
        // Tie reuse to the launch associated with this exact SCM handle.
        pub(crate) adaptive_display: bool,
    }
    impl Drop for CaptureService {
        fn drop(&mut self) {
            unsafe {
                let mut status = std::mem::zeroed();
                ControlService(self.handle as SC_HANDLE, SERVICE_CONTROL_STOP, &mut status);
                DeleteService(self.handle as SC_HANDLE);
                CloseServiceHandle(self.handle as SC_HANDLE);
            }
        }
    }

    fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
        value.as_ref().encode_wide().chain(Some(0)).collect()
    }
    fn check(success: i32) -> io::Result<()> {
        if success == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
    fn handle(value: HANDLE) -> io::Result<Handle> {
        if value.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Handle(value))
        }
    }
    fn app_error(error: impl std::fmt::Display) -> AppError {
        AppError::new(
            ErrorCode::SunshineUnavailable,
            format!("安全桌面采集服务启动失败（{error}）。请以管理员权限运行 LL远程后重试。"),
        )
    }
    fn created(process: HANDLE) -> io::Result<u64> {
        let mut creation: FILETIME = unsafe { std::mem::zeroed() };
        let mut exit = creation;
        let mut kernel = creation;
        let mut user = creation;
        check(unsafe {
            GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user)
        })?;
        Ok((u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime))
    }
    fn state(service: SC_HANDLE) -> io::Result<u32> {
        let mut status: SERVICE_STATUS = unsafe { std::mem::zeroed() };
        check(unsafe { QueryServiceStatus(service, &mut status) })?;
        if status.dwCurrentState == SERVICE_STOPPED && status.dwWin32ExitCode != 0 {
            return Err(io::Error::from_raw_os_error(status.dwWin32ExitCode as i32));
        }
        Ok(status.dwCurrentState)
    }

    impl CaptureService {
        pub fn start(mut launch: Launch) -> Result<Self> {
            // Tauri's packaged resource directory uses verbatim Win32 paths.
            // D3DCompileFromFile cannot resolve relative #includes when the
            // process current directory retains that prefix.
            launch.engine_root = sunshine_path(&launch.engine_root);
            launch.config = sunshine_path(&launch.config);
            launch.owner_created = created(unsafe { GetCurrentProcess() }).map_err(app_error)?;
            let service_name = wide(format!("LLRemoteCapture-{}", uuid::Uuid::new_v4().simple()));
            let executable = std::env::current_exe()?;
            #[cfg(not(test))]
            let command_line = wide(format!(
                "{} --sunshine-capture-service {}",
                quote(&executable.to_string_lossy()),
                String::from_utf16_lossy(&service_name[..service_name.len() - 1])
            ));
            // Native integration tests run inside libtest, which has its own
            // main function. Use its isolated service-dispatch test as the entry.
            #[cfg(test)]
            let command_line = wide(format!(
                "{} --exact --ignored capture_service::windows::tests::service_dispatcher {}",
                quote(&executable.to_string_lossy()),
                String::from_utf16_lossy(&service_name[..service_name.len() - 1])
            ));
            let manager =
                unsafe { OpenSCManagerW(ptr::null(), ptr::null(), SC_MANAGER_CREATE_SERVICE) };
            if manager.is_null() {
                return Err(app_error(io::Error::last_os_error()));
            }
            let service = unsafe {
                CreateServiceW(
                    manager,
                    service_name.as_ptr(),
                    service_name.as_ptr(),
                    SERVICE_QUERY_STATUS | SERVICE_START | SERVICE_STOP | 0x10000,
                    SERVICE_WIN32_OWN_PROCESS,
                    SERVICE_DEMAND_START,
                    SERVICE_ERROR_NORMAL,
                    command_line.as_ptr(),
                    ptr::null(),
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                )
            };
            let error = io::Error::last_os_error();
            unsafe {
                CloseServiceHandle(manager);
            }
            if service.is_null() {
                return Err(app_error(error));
            }
            let controller = Self {
                handle: service as isize,
                adaptive_display: launch.adaptive_display,
            };
            let argument = wide(serde_json::to_string(&launch)?);
            check(unsafe { StartServiceW(service, 1, &argument.as_ptr()) }).map_err(app_error)?;
            // A demand-start registration is deleted once it stops and our SCM
            // handle closes, including when LL crashes or is forcefully closed.
            check(unsafe { DeleteService(service) }).map_err(app_error)?;
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                match state(service).map_err(app_error)? {
                    SERVICE_RUNNING => return Ok(controller),
                    SERVICE_START_PENDING if Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(50))
                    }
                    _ => return Err(app_error("服务未能进入运行状态")),
                }
            }
        }

        pub fn running(&self) -> Result<bool> {
            state(self.handle as SC_HANDLE)
                .map(|state| state == SERVICE_RUNNING)
                .map_err(app_error)
        }

        pub fn stop(&self) -> Result<()> {
            let service = self.handle as SC_HANDLE;
            // A stopped service is already cleaned up even if its last launch
            // failed. Keep the startup error from preventing shutdown retries.
            let mut status: SERVICE_STATUS = unsafe { std::mem::zeroed() };
            check(unsafe { QueryServiceStatus(service, &mut status) }).map_err(app_error)?;
            if status.dwCurrentState != SERVICE_STOPPED {
                let mut status: SERVICE_STATUS = unsafe { std::mem::zeroed() };
                check(unsafe { ControlService(service, SERVICE_CONTROL_STOP, &mut status) })
                    .map_err(app_error)?;
                let deadline = Instant::now() + Duration::from_secs(10);
                while state(service).map_err(app_error)? != SERVICE_STOPPED {
                    if Instant::now() >= deadline {
                        return Err(AppError::new(
                            ErrorCode::Timeout,
                            "安全桌面采集服务尚未退出，请稍后重试。",
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            Ok(())
        }
    }

    // CommandLineToArgvW/CRT escaping, including paths ending with a backslash.
    fn quote(argument: &str) -> String {
        let mut quoted = String::from("\"");
        let mut slashes = 0;
        for ch in argument.chars() {
            if ch == '\\' {
                slashes += 1;
                continue;
            }
            quoted.extend(std::iter::repeat_n(
                '\\',
                if ch == '"' { slashes * 2 + 1 } else { slashes },
            ));
            quoted.push(ch);
            slashes = 0;
        }
        quoted.extend(std::iter::repeat_n('\\', slashes * 2));
        quoted.push('"');
        quoted
    }

    fn report(state: u32, error: u32) {
        let mut status = SERVICE_STATUS {
            dwServiceType: SERVICE_WIN32_OWN_PROCESS,
            dwCurrentState: state,
            dwControlsAccepted: if state == SERVICE_RUNNING {
                SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN
            } else {
                0
            },
            dwWin32ExitCode: error,
            dwServiceSpecificExitCode: 0,
            dwCheckPoint: 0,
            dwWaitHint: if state == SERVICE_START_PENDING || state == SERVICE_STOP_PENDING {
                5000
            } else {
                0
            },
        };
        unsafe {
            SetServiceStatus(
                STATUS_HANDLE.load(Ordering::SeqCst) as SERVICE_STATUS_HANDLE,
                &mut status,
            );
        }
    }

    unsafe extern "system" fn control(
        code: u32,
        _: u32,
        _: *mut std::ffi::c_void,
        _: *mut std::ffi::c_void,
    ) -> u32 {
        match code {
            SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
                report(SERVICE_STOP_PENDING, 0);
                SetEvent(STOP_EVENT.load(Ordering::SeqCst) as HANDLE);
                0
            }
            SERVICE_CONTROL_INTERROGATE => 0,
            _ => 120,
        }
    }

    unsafe extern "system" fn service_main(count: u32, args: *mut *mut u16) {
        let name = SERVICE_NAME.get().unwrap();
        let status = RegisterServiceCtrlHandlerExW(name.as_ptr(), Some(control), ptr::null());
        if status.is_null() {
            return;
        }
        STATUS_HANDLE.store(status as isize, Ordering::SeqCst);
        report(SERVICE_START_PENDING, 0);
        let result = run(count, args);
        let error = match result {
            Ok(()) => 0,
            Err(error) => error.raw_os_error().unwrap_or(1) as u32,
        };
        report(SERVICE_STOPPED, error);
    }

    unsafe fn run(count: u32, args: *mut *mut u16) -> io::Result<()> {
        if count != 2 {
            return Err(io::Error::from_raw_os_error(87));
        }
        let argument = *args.add(1);
        let mut length = 0;
        while *argument.add(length) != 0 {
            length += 1;
        }
        let launch: Launch = serde_json::from_str(&String::from_utf16_lossy(
            std::slice::from_raw_parts(argument, length),
        ))
        .map_err(|_| io::Error::from_raw_os_error(87))?;
        let stop = handle(CreateEventW(ptr::null(), 1, 0, ptr::null()))?;
        STOP_EVENT.store(stop.0 as isize, Ordering::SeqCst);
        let owner = handle(OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            launch.owner_pid,
        ))?;
        if created(owner.0)? != launch.owner_created
            || WaitForSingleObject(owner.0, 0) != WAIT_TIMEOUT
        {
            return Err(io::Error::from_raw_os_error(87));
        }
        // The owner must be the same LL executable that SCM started. Pin its
        // creation time and hold its process handle to protect against PID reuse.
        let mut owner_image = vec![0u16; 32768];
        let mut image_length = owner_image.len() as u32;
        check(QueryFullProcessImageNameW(
            owner.0,
            0,
            owner_image.as_mut_ptr(),
            &mut image_length,
        ))?;
        let owner_path = PathBuf::from(String::from_utf16_lossy(
            &owner_image[..image_length as usize],
        ));
        if owner_path.canonicalize()? != std::env::current_exe()?.canonicalize()? {
            return Err(io::Error::from_raw_os_error(5));
        }
        let mut session = 0;
        check(ProcessIdToSessionId(launch.owner_pid, &mut session))?;
        if session == 0 {
            return Err(io::Error::from_raw_os_error(87));
        }
        let paths = crate::engines::EnginePaths::open(launch.engine_root.clone())
            .map_err(|_| io::Error::from_raw_os_error(87))?;
        let executable = paths
            .executable(&paths.manifest.sunshine)
            .map_err(|_| io::Error::from_raw_os_error(2))?;
        let executable = sunshine_path(&executable);
        if executable.file_name() != Some(OsStr::new("sunshine.exe"))
            || !launch.config.is_absolute()
            || !launch.config.is_file()
        {
            return Err(io::Error::from_raw_os_error(87));
        }
        let mut token = ptr::null_mut();
        check(OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_DUPLICATE,
            &mut token,
        ))?;
        let token = Handle(token);
        let mut session_token = ptr::null_mut();
        check(DuplicateTokenEx(
            token.0,
            TOKEN_ALL_ACCESS,
            ptr::null(),
            SecurityImpersonation,
            TokenPrimary,
            &mut session_token,
        ))?;
        let session_token = Handle(session_token);
        check(SetTokenInformation(
            session_token.0,
            TokenSessionId,
            &session as *const _ as _,
            std::mem::size_of_val(&session) as u32,
        ))?;

        let job = handle(CreateJobObjectW(ptr::null(), ptr::null()))?;
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
        check(SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            &limits as *const _ as _,
            std::mem::size_of_val(&limits) as u32,
        ))?;
        let mut arguments = vec![executable.to_string_lossy().into_owned()];
        arguments.extend(launch.arguments());
        let mut command = wide(
            arguments
                .iter()
                .map(|argument| quote(argument))
                .collect::<Vec<_>>()
                .join(" "),
        );
        let desktop = wide("winsta0\\default");
        let mut startup: STARTUPINFOW = std::mem::zeroed();
        startup.cb = std::mem::size_of_val(&startup) as u32;
        startup.lpDesktop = desktop.as_ptr() as _;
        let mut child: PROCESS_INFORMATION = std::mem::zeroed();
        check(CreateProcessAsUserW(
            session_token.0,
            wide(&executable).as_ptr(),
            command.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            0,
            CREATE_SUSPENDED | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
            ptr::null(),
            wide(executable.parent().unwrap()).as_ptr(),
            &startup,
            &mut child,
        ))?;
        let process = Handle(child.hProcess);
        let thread = Handle(child.hThread);
        if let Err(error) = check(AssignProcessToJobObject(job.0, process.0)) {
            TerminateProcess(process.0, 1);
            return Err(error);
        }
        if ResumeThread(thread.0) == u32::MAX {
            return Err(io::Error::last_os_error());
        }
        report(SERVICE_RUNNING, 0);
        let waits = [stop.0, owner.0, process.0];
        let result = WaitForMultipleObjects(waits.len() as u32, waits.as_ptr(), 0, u32::MAX);
        // Closing our job ends the exact Sunshine instance on stop, LL exit or
        // service failure. A service crash also closes the job automatically.
        drop(job);
        WaitForSingleObject(process.0, 3000);
        STOP_EVENT.store(0, Ordering::SeqCst);
        if result < WAIT_OBJECT_0 + waits.len() as u32 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    pub fn run_helper() -> Option<i32> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.first().map(String::as_str) != Some("--sunshine-capture-service") {
            return None;
        }
        if args.len() != 2
            || !args[1]
                .strip_prefix("LLRemoteCapture-")
                .is_some_and(|suffix| {
                    suffix.len() == 32 && suffix.bytes().all(|byte| byte.is_ascii_hexdigit())
                })
        {
            return Some(2);
        }
        Some(dispatch(&args[1]))
    }

    fn dispatch(name: &str) -> i32 {
        let _ = SERVICE_NAME.set(wide(name));
        let table = [
            SERVICE_TABLE_ENTRYW {
                lpServiceName: SERVICE_NAME.get().unwrap().as_ptr() as _,
                lpServiceProc: Some(service_main),
            },
            SERVICE_TABLE_ENTRYW {
                lpServiceName: ptr::null_mut(),
                lpServiceProc: None,
            },
        ];
        if unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } != 0 {
            0
        } else {
            (unsafe { GetLastError() }) as i32
        }
    }

    #[cfg(debug_assertions)]
    pub fn run_probe() -> Option<i32> {
        if std::env::args().nth(1).as_deref() != Some("--sunshine-capture-probe") {
            return None;
        }
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf();
        let hold = std::env::args().nth(2).as_deref() == Some("--hold");
        let evidence = root.join(if hold {
            ".work/secure-desktop-crash-probe.json"
        } else {
            ".work/secure-desktop-probe.json"
        });
        let result = tokio::runtime::Runtime::new().unwrap().block_on(async {
            let data = root.join(".work").join(format!("安全桌面 采集验证-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(&data)?;
            // Match Tauri Release's canonical resource paths, including the
            // verbatim prefix that breaks shader includes without normalization.
            let paths = crate::engines::EnginePaths::open(root.canonicalize()?)?;
            let adapter = crate::engines::sunshine::SunshineAdapter::new(paths, data.clone(), false)?;
            let config_dir = adapter.config_path.parent().unwrap();
            std::fs::create_dir_all(config_dir)?;
            let config = format!("port = 25189\ncredentials_file = {}\nfile_state = {}\nfile_apps = {}\ncert = {}\npkey = {}\nlog_path = {}\n", adapter.state_path.display(), adapter.state_path.display(), config_dir.join("apps.json").display(), config_dir.join("cacert.pem").display(), config_dir.join("cakey.pem").display(), config_dir.join("sunshine.log").display());
            std::fs::write(&adapter.config_path, &config)?;
            std::fs::write(config_dir.join("apps.json"), r#"{"env":{},"apps":[{"name":"Desktop"}]}"#)?;
            let adapter = crate::engines::sunshine::SunshineAdapter::new(
                crate::engines::EnginePaths::open(root.canonicalize()?)?, data.canonicalize()?, false)?;
            let result: Result<()> = async {
                adapter.start().await?;
                if !crate::platform::verify_listener(25190, &root.join("engines/Sunshine/sunshine.exe")) {
                    return Err(app_error("采集接口的进程身份未确认"));
                }
                if std::fs::read_to_string(&adapter.config_path)? != config {
                    return Err(app_error("原始配置发生变化"));
                }
                if hold {
                    std::fs::write(&evidence, serde_json::to_vec_pretty(&serde_json::json!({"ok":true,"holding":true,"ownerPid":std::process::id(),"data":data}))?)?;
                    tokio::time::sleep(Duration::from_secs(45)).await;
                }
                adapter.stop().await?;
                if adapter.running().await {
                    return Err(app_error("采集服务未停止"));
                }
                Ok(())
            }.await;
            let _ = adapter.stop().await;
            result?;
            Ok::<_, AppError>(serde_json::json!({"ok":true,"adapterStartStop":true,"listenerIdentity":true,"configPreserved":true,"data":data,"secureDesktopTested":false}))
        });
        let code = if result.is_ok() { 0 } else { 1 };
        let report = match result {
            Ok(value) => value,
            Err(error) => serde_json::json!({"ok":false,"error":error.to_string()}),
        };
        let _ = std::fs::write(evidence, serde_json::to_vec_pretty(&report).unwrap());
        Some(code)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use windows_sys::Win32::{Foundation::LocalFree, UI::Shell::CommandLineToArgvW};

        #[test]
        #[ignore = "SCM-only entry for isolated native Sunshine service tests"]
        fn service_dispatcher() {
            let name = std::env::args()
                .find(|arg| arg.starts_with("LLRemoteCapture-"))
                .expect("The service controller must provide its registration name");
            assert_eq!(dispatch(&name), 0);
        }

        #[test]
        fn capture_command_line_round_trips_windows_paths() {
            let expected = [
                "E:\\中文 路径\\sunshine.exe",
                "E:\\资料\\",
                "output_name=\\\\.\\DISPLAY1",
                "a\\\"b",
                "",
            ];
            let command = wide(
                expected
                    .iter()
                    .map(|argument| quote(argument))
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            let mut count = 0;
            let args = unsafe { CommandLineToArgvW(command.as_ptr(), &mut count) };
            assert!(!args.is_null());
            let actual: Vec<String> = (0..count as usize)
                .map(|index| unsafe {
                    let arg = *args.add(index);
                    let mut size = 0;
                    while *arg.add(size) != 0 {
                        size += 1;
                    }
                    String::from_utf16_lossy(std::slice::from_raw_parts(arg, size))
                })
                .collect();
            unsafe {
                LocalFree(args as _);
            }
            assert_eq!(actual, expected);
        }

        #[test]
        fn sunshine_startup_paths_remove_verbatim_disk_and_unc_prefixes() {
            for (verbatim, normal) in [
                (
                    r"\\?\E:\LL Remote\中文\engines\Sunshine",
                    r"E:\LL Remote\中文\engines\Sunshine",
                ),
                (
                    r"\\?\UNC\server\share\中文\Sunshine",
                    r"\\server\share\中文\Sunshine",
                ),
                (r"E:\LL Remote\Sunshine", r"E:\LL Remote\Sunshine"),
            ] {
                assert_eq!(sunshine_path(Path::new(verbatim)), PathBuf::from(normal));
            }
        }
    }
}

#[cfg(windows)]
pub use windows::{run_helper, CaptureService};

#[cfg(all(windows, debug_assertions))]
pub use windows::run_probe;

#[cfg(not(windows))]
pub fn run_helper() -> Option<i32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn software_compatibility_requires_adaptive_mode_and_keeps_secure_capture() {
        let mut launch = Launch::new("E:/LL".into(), "E:/LL/sunshine.conf".into(), None, false);
        launch.software_encoder = true;
        assert_eq!(launch.arguments(), ["E:/LL/sunshine.conf", "capture=ddx"]);
        launch.adaptive_display = true;
        let reloaded: Launch = serde_json::from_slice(&serde_json::to_vec(&launch).unwrap()).unwrap();
        assert_eq!(reloaded.arguments(), ["E:/LL/sunshine.conf", "capture=ddx",
            "dd_configuration_option=disabled", "encoder=software", "sw_preset=ultrafast",
            "hevc_mode=1", "av1_mode=1"]);
    }

    #[test]
    fn secure_capture_keeps_output_and_adaptive_display_overrides() {
        let launch = Launch::new(
            "E:/LL".into(),
            "E:/LL/Data/config/sunshine.conf".into(),
            Some("\\\\.\\DISPLAY9".into()),
            false,
        );
        let args = launch.arguments();
        assert!(args.contains(&"capture=ddx".into()));
        assert!(args.contains(&"output_name=\\\\.\\DISPLAY9".into()));
        assert!(args.contains(&"dd_configuration_option=disabled".into()));
        let ordinary = Launch::new(
            "E:/LL".into(),
            "E:/LL/Data/config/sunshine.conf".into(),
            None,
            false,
        );
        assert_eq!(ordinary.arguments().len(), 2);
        let adaptive = Launch::new(
            "E:/LL".into(),
            "E:/LL/Data/config/sunshine.conf".into(),
            None,
            true,
        );
        assert!(adaptive
            .arguments()
            .contains(&"dd_configuration_option=disabled".into()));
    }
}
