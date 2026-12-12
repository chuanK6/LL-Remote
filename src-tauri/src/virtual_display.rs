//! Optional host display lease. No display or driver changes occur while disabled.
use crate::{
    engines::command,
    error::{AppError, ErrorCode, Result},
    model::{VirtualDisplayOptions, VirtualDisplayStatus},
    storage::atomic_write,
};
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{fs, path::PathBuf, process::Stdio, time::Duration};
use tokio::io::AsyncWriteExt;

const MAX_LAYOUT: usize = 512 * 1024;
const INSTANCE: &str = r"ROOT\LLREMOTE_VIRTUALDISPLAY\0000";

trait Executor: Send + Sync {
    fn run(&self, request: Value) -> BoxFuture<'_, Result<Value>>;
}

struct NativeExecutor {
    data_root: PathBuf,
    resource_root: PathBuf,
}
impl Executor for NativeExecutor {
    fn run(&self, mut request: Value) -> BoxFuture<'_, Result<Value>> {
        Box::pin(async move {
            if !cfg!(windows) {
                return Err(AppError::new(ErrorCode::ComponentMissing, "虚拟显示器仅支持 Windows 10 / 11。"));
            }
            request["dataRoot"] = json!(self.data_root);
            request["resourceRoot"] = json!(self.resource_root);
            let script = self.resource_root.join("component-tools/ConfigureVirtualDisplay.ps1");
            if !script.is_file() {
                return Err(AppError::new(ErrorCode::ComponentMissing, "虚拟显示器组件缺失，请使用完整便携包。"));
            }
            let mut child = command(std::path::Path::new("powershell.exe"), &self.resource_root)
                .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
                .arg(&script)
                .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
                .kill_on_drop(true).spawn()?;
            let bytes = serde_json::to_vec(&request)?;
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(&bytes).await?;
                stdin.shutdown().await?;
            }
            let output = tokio::time::timeout(Duration::from_secs(120), child.wait_with_output())
                .await.map_err(|_| AppError::new(ErrorCode::Timeout, "虚拟显示器操作超时。请关闭虚拟显示器后重试。"))??;
            if output.stdout.len() > 2 * MAX_LAYOUT + 32 * 1024 {
                return Err(AppError::new(ErrorCode::ProtocolUnsupported, "虚拟显示器返回数据过大，恢复记录已保留。"));
            }
            // Do not echo PowerShell exception text, arbitrary paths or native output.
            let report: Value = serde_json::from_slice(&output.stdout).map_err(|_| {
                AppError::new(ErrorCode::SystemFailed, "虚拟显示器组件未返回有效结果，恢复记录已保留。")
            })?;
            if !output.status.success() || report["ok"] != true {
                return Err(report_error(&report));
            }
            Ok(report.get("data").cloned().unwrap_or(Value::Null))
        })
    }
}

fn report_error(report: &Value) -> AppError {
    let text = match report["code"].as_str().unwrap_or("") {
        "foreign-driver" | "foreign-registry" | "foreign-driver-present" | "foreign-driver-config" => "检测到其他软件的虚拟显示驱动或配置。请保持现有环境，LL 不会接管或覆盖。",
        "driver-missing" | "driver-not-ready" | "device-missing" => "请先安装 LL 管理的虚拟显示驱动。",
        "signature-invalid" | "package-invalid" | "package-signature-invalid" | "package-hash-mismatch" | "package-missing" => "虚拟显示驱动包或签名校验失败，已停止安装。",
        "topology-conflict" => "显示布局已改变或原屏幕暂不可用。请检查实体屏后重新切换虚拟显示器选项。",
        "device-busy" | "device-in-use" => "虚拟显示设备正在使用，请先关闭接受控制。",
        "driver-not-owned" | "unmanaged-device" => "此驱动不属于 LL，不能移除。",
        "access-denied" | "administrator-required" => "Windows 驱动操作需要管理员权限，请以管理员权限运行 LL远程。",
        "restore-failed" => "原屏幕恢复尚未完成，恢复记录已保留。请连接实体屏后重试。",
        _ if report["win32Code"] == 5 => "Windows 拒绝虚拟显示器操作，请以管理员权限运行 LL远程。",
        _ => "虚拟显示器操作未完成，请查看状态或重新切换虚拟显示器选项。",
    };
    let suffix = report["win32Code"].as_u64().filter(|code| *code <= u32::MAX as u64)
        .map(|code| format!("（Windows {code}）")).unwrap_or_default();
    AppError::new(ErrorCode::SystemFailed, format!("{text}{suffix}"))
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Journal {
    schema: u32,
    device_instance: String,
    monitor_instance: Option<String>,
    original_layout: String,
    applied_layout: Option<String>,
}
impl Journal {
    fn validate(&self) -> Result<()> {
        if self.schema != 1 || !self.device_instance.eq_ignore_ascii_case(INSTANCE)
            || self.original_layout.len() > MAX_LAYOUT
            || self.applied_layout.as_ref().is_some_and(|layout| layout.len() > MAX_LAYOUT)
            || self.monitor_instance.as_ref().is_some_and(|id| id.len() > 1024 || id.contains(['\0','\r','\n']))
        {
            return Err(AppError::new(ErrorCode::StorageFailed, "虚拟显示器恢复记录无效，已保留以供检查。"));
        }
        serde_json::from_str::<Value>(&self.original_layout)?;
        if let Some(layout) = &self.applied_layout { serde_json::from_str::<Value>(layout)?; }
        Ok(())
    }
}

pub struct VirtualDisplayManager {
    journal_path: PathBuf,
    executor: Box<dyn Executor>,
    pub status: VirtualDisplayStatus,
    initialized: bool,
    failure: Option<AppError>,
    lease: Option<Lease>,
}
impl VirtualDisplayManager {
    pub fn new(data_root: PathBuf, resource_root: PathBuf) -> Self {
        Self {
            journal_path: data_root.join("virtual-display-session.json"),
            executor: Box::new(NativeExecutor { data_root, resource_root }),
            status: VirtualDisplayStatus::default(), initialized: false, failure: None, lease: None,
        }
    }
    fn read_journal(&self) -> Result<Option<Journal>> {
        if !self.journal_path.exists() { return Ok(None); }
        if fs::metadata(&self.journal_path)?.len() > (2 * MAX_LAYOUT + 4096) as u64 {
            return Err(AppError::new(ErrorCode::StorageFailed, "虚拟显示器恢复记录过大，已停止自动恢复。"));
        }
        let record: Journal = serde_json::from_slice(&fs::read(&self.journal_path)?)?;
        record.validate()?;
        Ok(Some(record))
    }
    fn save_journal(&mut self, journal: &Journal) -> Result<()> {
        journal.validate()?;
        atomic_write(&self.journal_path, &serde_json::to_vec(journal)?)?;
        self.status.recovery_pending = true;
        Ok(())
    }
    pub fn note_error(&mut self, error: &AppError) {
        self.status.error = Some(error.message.clone());
        self.status.status = "操作未完成".into();
        self.status.recovery_pending |= self.journal_path.exists();
        self.failure = Some(error.clone());
    }
    pub fn set_options(&mut self, options: &VirtualDisplayOptions) {
        self.status.width = options.width;
        self.status.height = options.height;
        self.status.refresh_rate = options.refresh_rate;
    }
    pub async fn refresh_driver(&mut self) -> Result<Value> {
        let report = self.executor.run(json!({"operation":"status"})).await?;
        self.status.driver_installed = report["driverInstalled"] == true;
        self.status.driver_managed = report["driverManaged"] == true;
        self.status.recovery_pending = self.journal_path.exists() || report["recoveryPending"] == true;
        if self.status.error.is_none() && !self.status.active {
            self.status.status = if self.status.recovery_pending { "需要恢复" }
                else if self.status.driver_managed { "驱动已安装 · 等待接受控制" }
                else if self.status.driver_installed { "已有其他虚拟显示驱动" }
                else { "驱动未安装" }.into();
        }
        Ok(report)
    }
    pub async fn initialize(&mut self) -> Result<()> {
        if self.initialized { return Ok(()); }
        self.initialized = true;
        let result = async {
            self.refresh_driver().await?;
            if self.journal_path.exists() { self.release(false).await?; }
            Ok(())
        }.await;
        if let Err(error) = &result { self.note_error(error); }
        result
    }
    pub async fn driver_action(&mut self, operation: &str) -> Result<()> {
        if !["install", "remove"].contains(&operation) {
            return Err(AppError::new(ErrorCode::InvalidInput, "虚拟显示驱动操作无效。"));
        }
        if self.journal_path.exists() || self.status.active {
            return Err(AppError::new(ErrorCode::Busy, "请先关闭虚拟显示器，再操作驱动。"));
        }
        let _lease = Lease::acquire()?;
        let result = async {
            self.executor.run(json!({"operation":operation})).await?;
            self.status.error = None;
            self.failure = None;
            self.refresh_driver().await?;
            Ok(())
        }.await;
        if let Err(error) = &result {
            let _ = self.refresh_driver().await;
            self.note_error(error);
        }
        result
    }
    pub fn require_available(&self) -> Result<()> {
        if self.status.recovery_pending {
            return Err(AppError::new(ErrorCode::Busy, "虚拟显示器恢复尚未完成，请先关闭虚拟显示器。"));
        }
        if !self.status.driver_managed {
            return Err(AppError::new(ErrorCode::ComponentMissing, "请先安装 LL 管理的虚拟显示驱动。"));
        }
        Ok(())
    }
    pub fn retry(&mut self) { self.failure = None; self.status.error = None; }
    pub async fn prepare(&mut self, options: &VirtualDisplayOptions) -> Result<String> {
        options.validate()?;
        self.set_options(options);
        if let Some(error) = &self.failure { return Err(error.clone()); }
        if self.status.active {
            return Err(AppError::new(ErrorCode::Busy, "虚拟显示器已被接受控制占用。"));
        }
        self.refresh_driver().await?;
        self.require_available()?;
        self.lease = Some(Lease::acquire()?);
        let result = async {
            let captured = self.executor.run(json!({"operation":"capture"})).await?;
            let original = captured["layout"].as_str().ok_or_else(|| AppError::new(ErrorCode::SystemFailed, "无法保存原显示布局。"))?;
            let mut journal = Journal { schema:1, device_instance:INSTANCE.into(), monitor_instance:None,
                original_layout:original.into(), applied_layout:None };
            // Durable recovery information exists BEFORE the device can add a monitor.
            self.save_journal(&journal)?;
            let enabled = self.executor.run(json!({"operation":"enable"})).await?;
            journal.monitor_instance = enabled["monitorInstance"].as_str().map(str::to_owned);
            if journal.monitor_instance.is_none() {
                return Err(AppError::new(ErrorCode::SystemFailed, "无法确认 LL 虚拟显示器的唯一屏幕身份。"));
            }
            self.save_journal(&journal)?;
            let activated = self.executor.run(json!({"operation":"activate", "monitorInstance":journal.monitor_instance,
                "width":options.width,"height":options.height,"refreshRate":options.refresh_rate})).await?;
            let output = activated["outputName"].as_str().filter(|output| output.starts_with(r"\\.\DISPLAY") && output.len() < 64)
                .ok_or_else(|| AppError::new(ErrorCode::SystemFailed, "无法确认虚拟屏的采集输出。"))?.to_owned();
            journal.applied_layout = activated["layout"].as_str().map(str::to_owned);
            if journal.applied_layout.is_none() {
                return Err(AppError::new(ErrorCode::SystemFailed, "无法保存虚拟屏应用后的显示布局。"));
            }
            self.save_journal(&journal)?;
            self.status.active = true;
            self.status.status = "虚拟显示器已就绪".into();
            self.status.error = None;
            Ok(output)
        }.await;
        if let Err(error) = &result {
            // Preparation failed before any stream started; request the original layout explicitly.
            // Any rollback error keeps the record and the last working screen.
            let rollback = self.release(true).await;
            self.note_error(error);
            if let Err(restore) = rollback {
                self.status.recovery_pending = true;
                return Err(AppError::new(ErrorCode::SystemFailed, format!("{} {}", error.message, restore.message)));
            }
        }
        result
    }
    pub async fn release(&mut self, explicit_restore: bool) -> Result<()> {
        let record = self.read_journal()?;
        if record.is_none() {
            if explicit_restore {
                if self.lease.is_none() { self.lease = Some(Lease::acquire()?); }
                self.executor.run(json!({"operation":"recover","explicitRestore":explicit_restore})).await?;
                self.retry();
                self.refresh_driver().await?;
            }
            self.lease = None;
            return Ok(());
        }
        if self.lease.is_none() { self.lease = Some(Lease::acquire()?); }
        let journal = record.unwrap();
        let result = async {
            let restored = self.executor.run(json!({"operation":"restore", "deviceInstance":journal.device_instance,
                "monitorInstance":journal.monitor_instance,"originalLayout":journal.original_layout,
                "appliedLayout":journal.applied_layout,"explicitRestore":explicit_restore})).await?;
            if restored["restored"] != true {
                return Err(AppError::new(ErrorCode::SystemFailed, "原屏幕布局尚未恢复，恢复记录已保留。请检查实体屏并重新切换虚拟显示器选项。"));
            }
            // Never remove the last working virtual output before original restoration succeeds.
            self.executor.run(json!({"operation":"disable"})).await?;
            fs::remove_file(&self.journal_path)?;
            self.status.active = false;
            self.status.recovery_pending = false;
            self.lease = None;
            self.retry();
            self.refresh_driver().await?;
            Ok(())
        }.await;
        if let Err(error) = &result { self.note_error(error); }
        result
    }
}

// Keep one Windows-wide lease across the entire acceptance period, including internal reconnects.
struct Lease(isize);
impl Lease {
    fn acquire() -> Result<Self> {
        #[cfg(test)] { return Ok(Self(0)); }
        #[cfg(all(windows, not(test)))] {
            use windows_sys::Win32::{Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS}, System::Threading::CreateMutexW};
            let name: Vec<u16> = r"Global\LLRemote-VirtualDisplay-Session-v1".encode_utf16().chain(Some(0)).collect();
            let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
            let error = unsafe { GetLastError() };
            if handle.is_null() { return Err(AppError::new(ErrorCode::SystemFailed, "无法锁定虚拟显示设备。")); }
            if error == ERROR_ALREADY_EXISTS {
                unsafe { CloseHandle(handle); }
                return Err(AppError::new(ErrorCode::Busy, "另一 LL远程实例正在管理虚拟显示器。"));
            }
            return Ok(Self(handle as isize));
        }
        #[cfg(all(not(windows), not(test)))] { Ok(Self(0)) }
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        #[cfg(windows)] if self.0 != 0 { unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0 as _); } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::VecDeque, sync::{Arc, Mutex}};
    struct Mock(Arc<Mutex<VecDeque<(&'static str, Result<Value>)>>>);
    impl Executor for Mock {
        fn run(&self, request: Value) -> BoxFuture<'_, Result<Value>> {
            let (operation, response) = self.0.lock().unwrap().pop_front().expect("unexpected native operation");
            assert_eq!(request["operation"], operation);
            if operation == "recover" { assert_eq!(request["explicitRestore"], true); }
            Box::pin(async move { response })
        }
    }
    fn fixture(steps: Vec<(&'static str, Result<Value>)>) -> (VirtualDisplayManager, PathBuf) {
        let root = std::env::temp_dir().join(format!("ll-vdd-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let mut manager = VirtualDisplayManager::new(root.clone(), root.clone());
        manager.executor = Box::new(Mock(Arc::new(Mutex::new(steps.into()))));
        (manager, root)
    }
    fn owned() -> Value { json!({"driverInstalled":true,"driverManaged":true}) }
    fn options() -> VirtualDisplayOptions { VirtualDisplayOptions {enabled:true,width:1920,height:1080,refresh_rate:60} }
    #[tokio::test]
    async fn activation_failure_restores_before_disabling_and_clears_journal_only_on_success() {
        let (mut manager, root) = fixture(vec![
            ("status",Ok(owned())), ("capture",Ok(json!({"layout":"{\"schema\":1}"}))),
            ("enable",Ok(json!({"monitorInstance":"DISPLAY\\LL_TEST\\0001"}))),
            ("activate",Err(AppError::new(ErrorCode::SystemFailed,"injected failure"))),
            ("restore",Ok(json!({"restored":true}))), ("disable",Ok(json!({}))), ("status",Ok(owned())),
        ]);
        assert!(manager.prepare(&options()).await.is_err());
        assert!(!manager.journal_path.exists());
        assert!(!manager.status.active);
        assert!(!manager.status.recovery_pending);
        assert!(manager.prepare(&options()).await.is_err()); // stable latch: no repeated native mutations
        fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn restore_failure_keeps_journal_and_never_disables_the_last_output() {
        let (mut manager, root) = fixture(vec![("restore",Ok(json!({"restored":false,"conflict":true})))]);
        manager.save_journal(&Journal {schema:1,device_instance:INSTANCE.into(),monitor_instance:Some("DISPLAY\\LL_TEST\\0001".into()),
            original_layout:"{\"schema\":1}".into(),applied_layout:None}).unwrap();
        assert!(manager.release(false).await.is_err());
        assert!(manager.journal_path.exists());
        assert!(manager.status.recovery_pending);
        fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn a_foreign_driver_is_never_enabled_or_installed_implicitly() {
        let (mut manager, root) = fixture(vec![("status",Ok(json!({"driverInstalled":true,"driverManaged":false})))]);
        assert!(manager.prepare(&options()).await.is_err());
        assert!(!manager.journal_path.exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn failure_before_journaling_reuses_lease_and_manual_recovery_is_retryable() {
        let (mut manager, root) = fixture(vec![
            ("status",Ok(owned())), ("capture",Err(AppError::new(ErrorCode::SystemFailed,"capture failure"))),
            ("recover",Ok(json!({}))), ("status",Ok(owned())),
            ("recover",Ok(json!({}))), ("status",Ok(owned())),
        ]);
        assert!(manager.prepare(&options()).await.is_err());
        assert!(manager.lease.is_none());
        manager.release(true).await.unwrap();
        assert!(manager.lease.is_none());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn journal_rejects_unowned_devices_and_unbounded_layouts() {
        let mut journal = Journal {schema:1,device_instance:r"ROOT\FOREIGN\0000".into(),monitor_instance:None,original_layout:"{}".into(),applied_layout:None};
        assert!(journal.validate().is_err());
        journal.device_instance = INSTANCE.into();
        journal.original_layout = "x".repeat(MAX_LAYOUT+1);
        assert!(journal.validate().is_err());
        assert!(!crate::model::Preferences::default().virtual_display);
    }
    #[cfg(windows)]
    #[tokio::test]
    async fn native_read_only_status_uses_the_production_file_entry_and_utf8_protocol() {
        let root = std::env::temp_dir().join(format!("LL 虚拟显示只读 {}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let resource = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        let native = NativeExecutor {data_root:root.clone(),resource_root:resource};
        let report = native.run(json!({"operation":"status"})).await.unwrap();
        assert!(report["driverInstalled"].is_boolean());
        assert!(report["driverManaged"].is_boolean());
        assert!(!root.join("virtual-display-session.json").exists());
        assert_eq!(fs::read_dir(&root).unwrap().count(),0);
        fs::remove_dir_all(root).unwrap();
    }
}
