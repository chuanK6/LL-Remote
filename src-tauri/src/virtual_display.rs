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
            let timeout = if request["operation"] == "probe" { Duration::from_secs(5) } else { Duration::from_secs(120) };
            let output = tokio::time::timeout(timeout, child.wait_with_output())
                .await.map_err(|_| AppError::new(ErrorCode::Timeout, "虚拟显示器操作超时。请关闭虚拟显示器后重试。"))??;
            if output.stdout.len() > 2 * MAX_LAYOUT + 32 * 1024 {
                return Err(AppError::new(ErrorCode::ProtocolUnsupported, "虚拟显示器返回数据过大，恢复记录已保留。"));
            }
            // Do not echo PowerShell exception text, arbitrary paths or native output.
            let report: Value = serde_json::from_slice(&output.stdout).map_err(|_| {
                AppError::new(ErrorCode::SystemFailed, "虚拟显示器组件未返回有效结果，恢复记录已保留。")
            })?;
            if !output.status.success() || report["ok"] != true {
                log_native_failure(&request, &report);
                return Err(report_error(&report));
            }
            Ok(report.get("data").cloned().unwrap_or(Value::Null))
        })
    }
}

// Native responses can contain exception text or arbitrary paths. Only a bounded
// ASCII identifier is permitted in diagnostics; phases additionally need a label.
fn diagnostic_identifier(value: &Value) -> Option<&str> {
    let identifier = value.as_str()?;
    let bytes = identifier.as_bytes();
    (bytes.len() >= 2 && bytes.len() <= 65 && bytes[0].is_ascii_lowercase()
        && bytes[1..].iter().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-'))
        .then_some(identifier)
}

fn phase_label(value: &Value) -> Option<&'static str> {
    match diagnostic_identifier(value)? {
        "read-input" | "parse-request" => Some("读取请求"),
        "load-native" | "load-device-helper" | "load-topology-helper" => Some("加载显示组件"),
        "validate-manifest" | "manifest-validation" => Some("检查组件清单"),
        "read-state" | "recovery-state" => Some("读取恢复记录"),
        "check-permission" | "permission-check" | "admin-check" => Some("检查管理员权限"),
        "enumerate-device" | "device-enumeration" | "inspect-environment" => Some("检查显示环境"),
        "validate-package" | "verify-package" | "package-verification" => Some("校验驱动包"),
        "prepare-directory" | "protect-directory" | "directory-preparation" | "preparing" => Some("准备驱动目录"),
        "save-recovery" | "write-state" => Some("保存恢复记录"),
        "write-registry" | "registry-write" => Some("配置虚拟显示驱动"),
        "restore-registry" => Some("恢复驱动配置"),
        "configure-display-mode" => Some("沿用实体屏配置"),
        "stage-driver" | "staging" => Some("暂存驱动"),
        "register-device" | "registering" => Some("注册显示设备"),
        "bind-driver" | "installing" => Some("绑定显示驱动"),
        "identify-monitor" | "monitor-identification" => Some("确认虚拟屏"),
        "restore-install-layout" => Some("恢复安装前屏幕"),
        "disable-device" => Some("关闭虚拟显示设备"),
        "enable-device" => Some("启动虚拟显示设备"),
        "capture-layout" | "capture-original" | "original-layout" => Some("保存原显示布局"),
        "probe-display" => Some("检查实体显示输出"),
        "wake-physical" => Some("唤醒实体屏"),
        "return-physical" => Some("切回实体屏"),
        "activate-display" => Some("切换虚拟屏"),
        "restore-display" => Some("恢复原显示布局"),
        "cleanup-driver" => Some("清理本次驱动准备"),
        _ => None,
    }
}

fn native_u32(value: &Value) -> Option<u32> {
    value.as_u64().and_then(|code| u32::try_from(code).ok())
        .or_else(|| value.as_i64().and_then(|code| i32::try_from(code).ok()).map(|code| code as u32))
}

fn win32_code(report: &Value) -> Option<u32> {
    native_u32(&report["win32Code"]).or_else(|| {
        // Some .NET exceptions report HRESULT_FROM_WIN32 instead of a native
        // field. Preserve the low Windows code only for that exact facility.
        native_u32(&report["hresult"]).filter(|code| code & 0xffff0000 == 0x80070000)
            .map(|code| code & 0xffff)
    })
}

fn log_native_failure(request: &Value, report: &Value) {
    let operation = match request["operation"].as_str() {
        Some(operation @ ("status" | "plan" | "probe" | "wake" | "return-physical" | "configure-mode" | "install" | "remove" | "recover" | "enable" | "disable" | "capture" | "activate" | "restore")) => operation,
        _ => "unknown",
    };
    let code = diagnostic_identifier(&report["code"]);
    let phase = diagnostic_identifier(&report["phase"]).filter(|_| phase_label(&report["phase"]).is_some());
    let win32 = win32_code(report);
    let hresult = native_u32(&report["hresult"]);
    tracing::warn!(operation, native_code = code, native_phase = phase, win32_code = win32, hresult,
        "Virtual display native operation failed");
}

fn report_error(report: &Value) -> AppError {
    let code = diagnostic_identifier(&report["code"]);
    let text = match code.unwrap_or("") {
        "foreign-driver" | "foreign-registry" | "foreign-driver-present" | "foreign-driver-config" => "检测到其他软件的虚拟显示驱动或配置。请保持现有环境，LL 不会接管或覆盖。",
        "driver-missing" | "driver-not-ready" | "device-missing" => "内置虚拟显示驱动尚未准备就绪，请关闭选项后重新开启。",
        "signature-invalid" | "package-invalid" | "package-signature-invalid" | "package-hash-mismatch" | "package-missing" | "invalid-package-manifest" | "catalog-member-invalid" => "虚拟显示驱动包或签名校验失败，已停止准备。请使用完整便携包。",
        "physical-display-required-for-install" => "首次准备虚拟显示器需要一块可用实体屏。请先点亮或连接显示器，再开启此选项。",
        "physical-display-history-unavailable" => "当前没有可用显示输出，也没有保存的原屏幕布局。请先点亮或连接显示器后重试。",
        "install-directory-conflict" => "内置虚拟显示驱动的准备目录存在文件冲突，已停止准备。请保留现有文件并查看错误码。",
        "driver-stage-recovery-pending" => "Windows 驱动暂存记录尚未完成，已保留清理记录。请关闭虚拟显示器后重试。",
        "driver-reboot-required" => "Windows 要求重新启动电脑以完成驱动准备。请保存工作并重启后再开启虚拟显示器。",
        "driver-bind-mismatch" => "Windows 未将已校验的驱动绑定到 LL 显示设备，已停止准备。请关闭虚拟显示器后重试。",
        "driver-start-failed" => "Windows 未能启动虚拟显示驱动，请查看设备问题码后重试。",
        "driver-candidate-unavailable" => "Windows 未找到内置兼容驱动的匹配项，已停止准备。请使用完整便携包。",
        "windows-version-unsupported" => "虚拟显示器需要 Windows 10 1803 或更新系统。",
        "monitor-not-ready" | "monitor-identity-unavailable" | "monitor-identity-ambiguous" => "驱动启动后未能确认唯一的虚拟屏。请关闭虚拟显示器后重试。",
        "topology-conflict" => "显示布局已改变或原屏幕暂不可用。请检查实体屏后重新切换虚拟显示器选项。",
        "device-busy" | "device-in-use" => "虚拟显示设备正在使用，请先关闭接受控制。",
        "busy" => "另一虚拟显示器操作正在进行，请等待完成后重试。",
        "driver-not-owned" | "unmanaged-device" => "此驱动不属于 LL，不能移除。",
        "device-identity-mismatch" | "device-identity-ambiguous" | "device-driver-mismatch" => "虚拟显示设备身份或驱动已变化，LL 已停止修改。请保留现有显示设备并查看错误码。",
        "access-denied" | "administrator-required" => "Windows 驱动操作需要管理员权限，请以管理员权限运行 LL远程。",
        "restore-failed" | "display-restore-pending" => "原屏幕恢复尚未完成，恢复记录已保留。请连接实体屏后关闭虚拟显示器并重试。",
        "invalid-path" | "reparse-path" => "虚拟显示器组件或记录目录路径无效，已停止操作。请从完整便携目录运行 LL远程。",
        "invalid-recovery-record" => "虚拟显示器恢复记录无法校验，已停止后续操作。请保留记录并查看错误码。",
        "unsupported-display-mode" => "虚拟显示器只支持 1080p／1440p 和 30／60 Hz，请选择支持的画质。",
        "invalid-operation" => "虚拟显示组件不支持本次操作，请完整更新 LL远程程序包。",
        _ if win32_code(report) == Some(5) => "Windows 拒绝虚拟显示器操作，请以管理员权限运行 LL远程。",
        _ => "Windows 未完成虚拟显示器操作，请关闭选项后重试。",
    };
    let mut details = Vec::new();
    if let Some(phase) = phase_label(&report["phase"]) { details.push(format!("步骤：{phase}")); }
    details.push(match code { Some(code) => format!("代码：{code}"), None => "未返回有效错误码".into() });
    if let Some(win32) = win32_code(report) { details.push(format!("Windows {win32} / 0x{win32:08X}")); }
    if let Some(hresult) = native_u32(&report["hresult"]).filter(|code| *code != 0) {
        details.push(format!("HRESULT 0x{hresult:08X}"));
    }
    if let Some(problem) = native_u32(&report["device"]["problemCode"]) { details.push(format!("设备问题码：{problem}")); }
    if let Some(status) = native_u32(&report["device"]["problemStatus"]).filter(|code| *code != 0) { details.push(format!("设备状态：0x{status:08X}")); }
    if let Some(build) = report["windowsBuild"].as_u64().filter(|build| (17134..=99999).contains(build)) { details.push(format!("Windows 构建：{build}")); }
    if let Some(release @ ("24.12.24" | "26.12.3")) = report["driverRelease"].as_str() { details.push(format!("驱动：{release}")); }
    AppError::new(ErrorCode::SystemFailed, format!("{text}（{}）", details.join("；")))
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
    deferred_restore: bool,
}
fn physical_probe_available(report: &Value, capture: Option<bool>) -> Result<bool> {
    let available = report["physicalAvailable"].as_bool().ok_or_else(||
        AppError::new(ErrorCode::ProtocolUnsupported, "显示检测未返回有效状态，已保留当前采集。"))?;
    Ok(available && capture != Some(false))
}
impl VirtualDisplayManager {
    pub fn new(data_root: PathBuf, resource_root: PathBuf) -> Self {
        Self {
            journal_path: data_root.join("virtual-display-session.json"),
            executor: Box::new(NativeExecutor { data_root, resource_root }),
            status: VirtualDisplayStatus::default(), initialized: false, failure: None, lease: None, deferred_restore: false,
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
        self.status.refresh_rate = options.refresh_rate as f64;
    }
    fn update_mode(&mut self, mode: &Value) {
        if let (Some(width),Some(height),Some(refresh)) = (mode["width"].as_u64(),mode["height"].as_u64(),mode["refreshRate"].as_f64()) {
            if width <= 7680 && height <= 7680 && (24.0..=240.0).contains(&refresh) {
                self.status.width=width as u32; self.status.height=height as u32; self.status.refresh_rate=refresh;
            }
        }
        self.status.status=match mode["reason"].as_str() {
            Some("inherited")=>"自动沿用实体屏配置",
            Some("refresh-limited")=>"实体屏刷新率较高，已使用兼容刷新率",
            Some("refresh-invalid")=>"未能读取原屏刷新率，保留原分辨率并使用 60 Hz",
            Some("mode-out-of-range")=>"实体屏配置超出支持范围，已使用 1920 × 1080 · 60 Hz",
            Some("reload-deferred")=>"为保留当前可用输出，使用已加载的兼容配置",
            Some("loaded-refresh-fallback")=>"保留原分辨率，使用驱动已加载的兼容刷新率",
            Some("resolution-reload-deferred")=>"当前可用输出仍在使用旧模式，实体屏可用后可重新准备原屏配置",
            Some("driver-refresh-fallback")=>"驱动未接受原刷新率，已保留原分辨率并降低刷新率",
            Some("driver-fallback")=>"驱动未接受原屏配置，已使用 1920 × 1080 · 60 Hz",
            _=>"无法读取原屏配置，已使用 1920 × 1080 · 60 Hz",
        }.into();
        self.status.scale_percent=mode["scalePercent"].as_f64().filter(|scale| (50.0..=1000.0).contains(scale));
        if mode["scaleMatched"]==false {
            if let Some(requested)=mode["requestedScalePercent"].as_f64() {
                self.status.status.push_str(&format!(" · Windows 尚未确认沿用原屏 {}% 缩放",requested));
            } else { self.status.status.push_str(" · 原屏缩放倍率尚未读取"); }
        }
    }
    pub async fn configure_auto_mode(&mut self, preferred_output: &str, display_off: bool) -> Result<()> {
        let _=self.executor.run(json!({"operation":"probe","preferredOutput":preferred_output,"displayOff":display_off})).await;
        let captured=self.executor.run(json!({"operation":"capture"})).await?;
        let mode=self.executor.run(json!({"operation":"configure-mode","originalLayout":captured["layout"],
            "allowReload":true,"preferredOutput":preferred_output,"displayOff":display_off})).await?;
        self.update_mode(&mode);
        Ok(())
    }
    pub async fn refresh_driver(&mut self) -> Result<Value> {
        let report = self.executor.run(json!({"operation":"status"})).await?;
        self.status.driver_installed = report["driverInstalled"] == true;
        self.status.driver_managed = report["driverManaged"] == true;
        self.deferred_restore = report["originalRestoreDeferred"] == true;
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
    pub fn has_session_journal(&self) -> bool { self.journal_path.exists() }
    pub fn needs_physical_return(&self) -> bool {
        self.deferred_restore || self.status.active || self.has_session_journal()
    }
    pub async fn try_return_to_physical(&mut self, display_off: bool) -> Result<bool> {
        if !self.needs_physical_return() || display_off { return Ok(false); }
        // Do not restore an active EDID path which Sunshine still cannot capture.
        if !self.physical_available("", display_off).await? { return Ok(false); }
        let record = self.read_journal()?;
        if self.lease.is_none() { self.lease = Some(Lease::acquire()?); }
        let result = self.executor.run(json!({
            "operation":"return-physical",
            "originalLayout":record.as_ref().map(|journal| &journal.original_layout),
            "appliedLayout":record.as_ref().and_then(|journal| journal.applied_layout.as_ref()),
            "displayOff":display_off,
        })).await;
        if record.is_none() { self.lease = None; }
        if result?["restored"] != true { return Ok(false); }
        if record.is_some() { fs::remove_file(&self.journal_path)?; }
        self.status.active = false;
        self.status.recovery_pending = false;
        self.deferred_restore = false;
        self.lease = None;
        self.retry();
        self.status.status = "已切回实体屏".into();
        Ok(true)
    }
    pub async fn physical_available(&mut self, preferred_output: &str, display_off: bool) -> Result<bool> {
        let report=self.executor.run(json!({"operation":"probe","preferredOutput":preferred_output,"displayOff":display_off})).await?;
        if report["mode"].is_object() { self.update_mode(&report["mode"]); }
        if !physical_probe_available(&report, None)? || display_off { return Ok(false); }
        let output = report["outputName"].as_str().unwrap_or_default().to_owned();
        let capture = tokio::task::spawn_blocking(move || crate::platform::display_capture_available(&output))
            .await.unwrap_or(None);
        if capture == Some(false) {
            tracing::debug!("Physical display has an active path but Desktop Duplication is unavailable");
        }
        physical_probe_available(&report, capture)
    }
    pub async fn wake_physical(&self, preferred_output: &str) -> Result<()> {
        self.executor.run(json!({"operation":"wake","preferredOutput":preferred_output})).await?;
        Ok(())
    }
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
            tracing::info!(saved_layout = captured["fallback"] == true, "Virtual display original layout captured");
            let mut journal = Journal { schema:1, device_instance:INSTANCE.into(), monitor_instance:None,
                original_layout:original.into(), applied_layout:None };
            // Durable recovery information exists BEFORE the device can add a monitor.
            self.save_journal(&journal)?;
            let mode=self.executor.run(json!({"operation":"configure-mode","originalLayout":original})).await?;
            let enabled = self.executor.run(json!({"operation":"enable"})).await?;
            journal.monitor_instance = enabled["monitorInstance"].as_str().map(str::to_owned);
            if journal.monitor_instance.is_none() {
                return Err(AppError::new(ErrorCode::SystemFailed, "无法确认 LL 虚拟显示器的唯一屏幕身份。"));
            }
            self.save_journal(&journal)?;
            let activated = self.executor.run(json!({"operation":"activate", "monitorInstance":journal.monitor_instance,
                "width":mode["width"],"height":mode["height"],"refreshRate":mode["refreshRate"],"modeReason":mode["reason"],"scalePercent":mode["scalePercent"]})).await?;
            let output = activated["outputName"].as_str().filter(|output| output.starts_with(r"\\.\DISPLAY") && output.len() < 64)
                .ok_or_else(|| AppError::new(ErrorCode::SystemFailed, "无法确认虚拟屏的采集输出。"))?.to_owned();
            journal.applied_layout = activated["layout"].as_str().map(str::to_owned);
            if journal.applied_layout.is_none() {
                return Err(AppError::new(ErrorCode::SystemFailed, "无法保存虚拟屏应用后的显示布局。"));
            }
            self.save_journal(&journal)?;
            self.status.active = true;
            self.update_mode(&activated);
            self.status.error = None;
            Ok(output)
        }.await;
        if let Err(error) = &result {
            if !self.has_session_journal() {
                // A failed read must never trigger explicit layout recovery.
                self.lease = None;
                return result;
            }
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
        self.release_with_policy(explicit_restore, false).await
    }
    pub async fn disable(&mut self) -> Result<()> {
        // A user explicitly switched the feature off while no stream is active.
        self.release_with_policy(true, true).await
    }
    async fn release_with_policy(&mut self, explicit_restore: bool, disable_device: bool) -> Result<()> {
        let record = self.read_journal()?;
        if record.is_none() {
            if explicit_restore {
                if self.lease.is_none() { self.lease = Some(Lease::acquire()?); }
                self.executor.run(json!({"operation":"recover","explicitRestore":explicit_restore,"disableDevice":disable_device})).await?;
                self.status.active = false;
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
                "appliedLayout":journal.applied_layout,"explicitRestore":explicit_restore,"disableDevice":disable_device})).await?;
            if restored["restored"] != true && restored["deferred"] != true {
                return Err(AppError::new(ErrorCode::SystemFailed, "原屏幕布局尚未恢复，恢复记录已保留。请检查实体屏并重新切换虚拟显示器选项。"));
            }
            // With the physical monitor off, normal session end keeps the usable
            // virtual output. The global driver record retains the original layout.
            if restored["restored"] == true && restored["disabled"] != true {
                self.executor.run(json!({"operation":"disable"})).await?;
            } else if disable_device && restored["disabled"] != true {
                return Err(AppError::new(ErrorCode::SystemFailed, "虚拟显示器尚未关闭，请重试关闭选项。"));
            }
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
            if operation == "activate" {
                assert_eq!(request["width"],2560);
                assert_eq!(request["height"],1440);
                assert_eq!(request["refreshRate"],59.94);
                if response.as_ref().ok().and_then(|value|value["scalePercent"].as_f64()).is_some() { assert_eq!(request["scalePercent"],150); }
            }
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
    #[test]
    fn sleeping_active_path_requires_capture_but_unknown_results_preserve_physical() {
        let active = json!({"physicalAvailable":true});
        assert!(!physical_probe_available(&active, Some(false)).unwrap());
        assert!(physical_probe_available(&active, Some(true)).unwrap());
        assert!(physical_probe_available(&active, None).unwrap());
        assert!(!physical_probe_available(&json!({"physicalAvailable":false}), Some(true)).unwrap());
        assert!(physical_probe_available(&json!({}), Some(false)).is_err());
    }
    #[tokio::test]
    async fn sleeping_physical_return_keeps_virtual_output_and_recovery_until_usable() {
        let (mut manager, root) = fixture(vec![
            ("probe", Ok(json!({"physicalAvailable":false}))),
            ("probe", Ok(json!({"physicalAvailable":true}))),
            ("return-physical", Ok(json!({"restored":true}))),
        ]);
        manager.save_journal(&Journal {schema:1,device_instance:INSTANCE.into(),monitor_instance:Some("DISPLAY\\LL_TEST\\0001".into()),
            original_layout:"{}".into(),applied_layout:Some("{}".into())}).unwrap();
        manager.status.active = true;
        assert!(!manager.try_return_to_physical(true).await.unwrap());
        assert!(!manager.try_return_to_physical(false).await.unwrap());
        assert!(manager.status.active && manager.journal_path.exists());
        assert!(manager.try_return_to_physical(false).await.unwrap());
        assert!(!manager.status.active && !manager.journal_path.exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn automatic_mode_overrides_old_presets_and_reports_actual_fallback() {
        let (mut manager,root)=fixture(vec![
            ("status",Ok(owned())),("capture",Ok(json!({"layout":"{\"schema\":1}"}))),
            ("configure-mode",Ok(json!({"width":2560,"height":1440,"refreshRate":59.94,"reason":"inherited","scalePercent":150}))),
            ("enable",Ok(json!({"monitorInstance":"DISPLAY\\LL_TEST\\0001"}))),
            ("activate",Ok(json!({"outputName":r"\\.\DISPLAY2","layout":"{\"schema\":1}","width":2560,"height":1440,"refreshRate":60.0,"reason":"driver-refresh-fallback","scalePercent":150,"scaleMatched":true}))),
            ("restore",Ok(json!({"restored":true}))), ("disable",Ok(json!({}))), ("status",Ok(owned())),
        ]);
        assert_eq!(manager.prepare(&options()).await.unwrap(),r"\\.\DISPLAY2");
        assert!(manager.status.active);
        assert_eq!(manager.status.width,2560);
        assert_eq!(manager.status.refresh_rate,60.0);
        assert!(manager.status.status.contains("已保留原分辨率"));
        assert_eq!(manager.status.scale_percent,Some(150.0));
        manager.release(false).await.unwrap();
        assert!(!manager.journal_path.exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn unconfirmed_scaling_reports_actual_scale_and_keeps_resolution() {
        let (mut manager,root)=fixture(vec![]);
        manager.update_mode(&json!({"width":2560,"height":1440,"refreshRate":60,"reason":"driver-refresh-fallback",
            "scalePercent":100,"requestedScalePercent":150,"scaleMatched":false}));
        assert_eq!((manager.status.width,manager.status.height),(2560,1440));
        assert_eq!(manager.status.scale_percent,Some(100.0));
        assert!(manager.status.status.contains("尚未确认沿用原屏 150%"));
        fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn physical_probe_never_creates_a_session_or_changes_the_display_lease() {
        let (mut manager,root)=fixture(vec![
            ("probe",Ok(json!({"physicalAvailable":true}))),
            ("probe",Ok(json!({"physicalAvailable":false}))),
            ("probe",Ok(json!({"physicalAvailable":"false"}))),
        ]);
        assert!(manager.physical_available("",false).await.unwrap());
        assert!(!manager.physical_available("",true).await.unwrap());
        assert!(manager.physical_available("",false).await.is_err());
        assert!(!manager.journal_path.exists());
        assert!(!manager.status.active);
        assert!(manager.lease.is_none() && manager.failure.is_none());
        fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn activation_failure_restores_before_disabling_and_clears_journal_only_on_success() {
        let (mut manager, root) = fixture(vec![
            ("status",Ok(owned())), ("capture",Ok(json!({"layout":"{\"schema\":1}"}))),
            ("configure-mode",Ok(json!({"width":2560,"height":1440,"refreshRate":59.94,"reason":"inherited"}))),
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
    async fn unavailable_physical_monitor_defers_restore_without_failing_session_end() {
        let (mut manager, root) = fixture(vec![
            ("restore",Ok(json!({"restored":false,"deferred":true}))),
            ("status",Ok(json!({"driverInstalled":true,"driverManaged":true,"deviceEnabled":true,"originalRestoreDeferred":true}))),
        ]);
        manager.save_journal(&Journal {schema:1,device_instance:INSTANCE.into(),monitor_instance:Some("DISPLAY\\LL_TEST\\0001".into()),
            original_layout:"{\"schema\":1}".into(),applied_layout:Some("{\"schema\":1}".into())}).unwrap();
        manager.status.active=true;
        manager.release(false).await.unwrap();
        assert!(!manager.journal_path.exists());
        assert!(!manager.status.active);
        assert!(!manager.status.recovery_pending);
        assert!(manager.failure.is_none());
        assert!(manager.lease.is_none());
        fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn explicit_feature_off_can_finish_a_deferred_session() {
        let (mut manager, root) = fixture(vec![
            ("restore",Ok(json!({"restored":false,"deferred":true,"disabled":true}))),
            ("status",Ok(owned())),
        ]);
        manager.save_journal(&Journal {schema:1,device_instance:INSTANCE.into(),monitor_instance:Some("DISPLAY\\LL_TEST\\0001".into()),
            original_layout:"{\"schema\":1}".into(),applied_layout:None}).unwrap();
        manager.disable().await.unwrap();
        assert!(!manager.journal_path.exists());
        assert!(!manager.status.recovery_pending);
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
    #[test]
    fn installer_and_layout_failures_show_actionable_text_and_native_step() {
        for (code, phase, expected) in [
            ("physical-display-required-for-install", "capture-layout", "点亮或连接显示器"),
            ("install-directory-conflict", "prepare-directory", "目录存在文件冲突"),
            ("driver-stage-recovery-pending", "stage-driver", "暂存记录尚未完成"),
            ("driver-reboot-required", "bind-driver", "重新启动电脑"),
            ("display-restore-pending", "restore-display", "原屏幕恢复尚未完成"),
            ("driver-bind-mismatch", "bind-driver", "未将已校验的驱动绑定"),
            ("monitor-not-ready", "identify-monitor", "未能确认唯一的虚拟屏"),
            ("busy", "inspect-environment", "另一虚拟显示器操作"),
            ("invalid-path", "load-native", "路径无效"),
        ] {
            let error = report_error(&json!({"code":code,"phase":phase}));
            assert!(error.message.contains(expected), "{code}: {}", error.message);
            assert!(error.message.contains(code), "{code}: {}", error.message);
            assert!(error.message.contains("步骤："));
        }
        let fallback = report_error(&json!({"code":"native-operation-failed","phase":"register-device"}));
        assert!(fallback.message.contains("代码：native-operation-failed"));
        assert!(fallback.message.contains("步骤：注册显示设备"));
    }
    #[test]
    fn setupapi_signed_codes_and_win32_hresult_keep_their_bit_patterns() {
        let setupapi = report_error(&json!({"code":"native-operation-failed","phase":"stage-driver","win32Code":-536870329_i32}));
        assert_eq!(win32_code(&json!({"win32Code":-536870329_i32})), Some(0xe0000247));
        assert!(setupapi.message.contains("Windows 3758096967 / 0xE0000247"));
        let denied = report_error(&json!({"code":"native-operation-failed","hresult":-2147024891_i32}));
        assert!(denied.message.contains("管理员权限"));
        assert!(denied.message.contains("Windows 5 / 0x00000005"));
        assert!(denied.message.contains("HRESULT 0x80070005"));
        assert_eq!(win32_code(&json!({"hresult":-2146233079_i32})),None);
        for invalid in [json!(u32::MAX as u64 + 1),json!(i32::MIN as i64 - 1),json!("5")] {
            assert_eq!(native_u32(&invalid),None);
        }
    }
    #[test]
    fn driver_start_diagnostics_show_only_bounded_device_status_and_known_package() {
        let error=report_error(&json!({"code":"driver-start-failed","phase":"identify-monitor","device":{"problemCode":43,"problemStatus":-1073741823_i32},"windowsBuild":19045,"driverRelease":"24.12.24"}));
        assert!(error.message.contains("设备问题码：43"));
        assert!(error.message.contains("设备状态：0xC0000001"));
        assert!(error.message.contains("Windows 构建：19045"));
        assert!(error.message.contains("驱动：24.12.24"));
        let invalid=report_error(&json!({"code":"monitor-not-ready","device":{"problemCode":"fixture-secret","problemStatus":u32::MAX as u64+1},"windowsBuild":100000,"driverRelease":"fixture-secret"}));
        assert!(!invalid.message.contains("fixture-secret"));
        assert!(!invalid.message.contains("设备问题码："));
        assert!(!invalid.message.contains("Windows 构建："));
    }
    #[test]
    fn native_error_text_rejects_unbounded_identifiers_and_arbitrary_fields() {
        for code in ["fixture-secret\nprivate", "C:\\private\\fixture-secret", "A", "bad_token"] {
            let error = report_error(&json!({"code":code,"phase":"fixture-secret","exceptionType":"fixture-secret","message":"fixture-secret"}));
            assert!(error.message.contains("未返回有效错误码"));
            assert!(!error.message.contains("fixture-secret"));
            assert!(!error.message.contains("步骤："));
        }
        let oversized = report_error(&json!({"code":"x".repeat(66),"win32Code":"fixture-secret"}));
        assert!(oversized.message.contains("未返回有效错误码"));
        assert!(!oversized.message.contains(&"x".repeat(66)));
        let future_code = report_error(&json!({"code":"new-native-failure","phase":"unrecognized-phase"}));
        assert!(future_code.message.contains("代码：new-native-failure"));
        assert!(!future_code.message.contains("unrecognized-phase"));
    }
    #[test]
    fn native_failure_log_contains_only_validated_diagnostic_fields() {
        #[derive(Clone)]
        struct Captured(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for Captured {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes); Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
        }
        let bytes=Arc::new(Mutex::new(Vec::new()));
        let writer=Captured(bytes.clone());
        let subscriber=tracing_subscriber::fmt().with_ansi(false).without_time()
            .with_writer(move || writer.clone()).finish();
        tracing::subscriber::with_default(subscriber, || {
            log_native_failure(&json!({"operation":"install","password":"fixture-secret"}),
                &json!({"code":"native-operation-failed","phase":"stage-driver","win32Code":-536870329_i32,
                    "exceptionType":"C:\\private\\fixture-secret","message":"fixture-secret"}));
            log_native_failure(&json!({"operation":"fixture-secret"}),
                &json!({"code":"bad\nfixture-secret","phase":"fixture-secret","win32Code":"fixture-secret"}));
        });
        let output=String::from_utf8(bytes.lock().unwrap().clone()).unwrap();
        assert!(output.contains("native-operation-failed"));
        assert!(output.contains("stage-driver"));
        assert!(output.contains("3758096967"));
        assert!(!output.contains("fixture-secret"));
        assert!(!output.contains("C:\\private"));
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
