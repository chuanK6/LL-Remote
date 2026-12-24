//! Activation requires opt-in. Recovery of an owned output survives a fresh Data directory.
use crate::{
    engines::command,
    error::{AppError, ErrorCode, Result},
    model::{VirtualDisplayOptions, VirtualDisplayStatus},
    platform::{self, CaptureAdapter},
    storage::atomic_write,
};
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{fs, path::PathBuf, process::Stdio, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

mod return_capture;

const MAX_LAYOUT: usize = 512 * 1024;
const INSTANCE: &str = r"ROOT\LLREMOTE_VIRTUALDISPLAY\0000";

fn display_name(value: &Value) -> Option<&str> {
    let name = value.as_str()?;
    let suffix = name.strip_prefix(r"\\.\DISPLAY")?;
    (!suffix.is_empty() && suffix.len() <= 10 && suffix.bytes().all(|n| n.is_ascii_digit())).then_some(name)
}

fn mode_request(captured: &Value, adapter: Option<&CaptureAdapter>) -> Value {
    let mut request = json!({"operation":"configure-mode","originalLayout":captured["layout"]});
    if captured["fallback"] != true {
        if let (Some(output), Some(identity), Some(gpu)) = (
            display_name(&captured["outputName"]),
            captured["sourceIdentity"].as_str().filter(|id| !id.is_empty()),
            adapter,
        ) {
            request["sourceIdentity"] = json!(identity);
            request["physicalOutput"] = json!(output);
            request["renderAdapter"] = json!(gpu.name);
        }
    }
    request
}

async fn capture_adapter_for(output: &str) -> Option<CaptureAdapter> {
    let name = output.to_owned();
    tokio::time::timeout(Duration::from_secs(2),
        tokio::task::spawn_blocking(move || platform::capture_adapter(&name)))
        .await.ok()?.ok()?
}

async fn physical_adapter(captured: &Value) -> Option<CaptureAdapter> {
    if captured["fallback"] == true { return None; }
    capture_adapter_for(display_name(&captured["outputName"])?).await
}

pub(crate) async fn wait_for_display_capture(output: String, require_confirmation: bool) -> Option<bool> {
    // A validated CCD layout may precede DXGI enumeration. An unknown result
    // can be expected on a secure desktop, but must not retire a good fallback.
    let task = tokio::task::spawn_blocking(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            let available = crate::platform::display_capture_available(&output);
            if available == Some(true) || (!require_confirmation && available.is_none())
                || std::time::Instant::now() >= deadline {
                return available;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    });
    tokio::time::timeout(Duration::from_secs(3), task).await.ok()?.ok()?
}

trait Executor: Send + Sync {
    fn run(&self, request: Value) -> BoxFuture<'_, Result<Value>>;
    fn display_off(&self) -> bool;
}

struct NativeExecutor {
    data_root: PathBuf,
    resource_root: PathBuf,
}
impl Executor for NativeExecutor {
    fn display_off(&self) -> bool {
        platform::display_powered() == Some(false)
    }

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
            let check_capture = request["operation"] == "return-physical" && request["deferOnly"] != true;
            let mut process = command(std::path::Path::new("powershell.exe"), &self.resource_root);
            process.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"]).arg(&script);
            if check_capture { process.arg("-CheckCapture"); }
            let mut child = process.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
                .kill_on_drop(true).spawn()?;
            let mut bytes = serde_json::to_vec(&request)?;
            let timeout = match request["operation"].as_str() {
                // A slow DDC/CI wake must not consume the 25 s stream preflight.
                Some("probe" | "wake" | "virtual-output") => 5,
                Some("refresh-virtual" | "refresh-physical") => 8,
                Some("return-physical") => 25,
                _ => 120,
            };
            let (status, report) = tokio::time::timeout(Duration::from_secs(timeout), async {
                let mut stdin = child.stdin.take().unwrap();
                if check_capture { bytes.push(b'\n'); }
                stdin.write_all(&bytes).await?;
                stdin.flush().await?;
                let mut stdin = check_capture.then_some(stdin);
                let max = (2 * MAX_LAYOUT + 32 * 1024) as u64;
                let mut reader = BufReader::new(child.stdout.take().unwrap().take(max));
                let mut checks = 0;
                let mut ready = true;
                let mut handoff = None;
                let invalid = || AppError::new(ErrorCode::ProtocolUnsupported, "虚拟显示器组件未返回有效结果，恢复记录已保留。");
                loop {
                    let mut line = Vec::new();
                    if reader.read_until(b'\n', &mut line).await? == 0 || reader.get_ref().limit() == 0 {
                        return Err(invalid());
                    }
                    let report: Value = serde_json::from_slice(&line).map_err(|_| invalid())?;
                    if let Some(value) = report.get("checkCapture") {
                        let pipe = stdin.as_mut().ok_or_else(invalid)?;
                        let output = display_name(value).ok_or_else(invalid)?;
                        checks += 1;
                        if checks > 2 { return Err(invalid()); }
                        if checks == 2 {
                            if let Some(tracker) = handoff.take() {
                                return_capture::settle(tracker).await;
                            }
                        }
                        ready &= wait_for_display_capture(output.to_owned(), true).await == Some(true)
                            && crate::platform::display_powered() != Some(false);
                        if checks == 1 && ready {
                            // The script still has both outputs. Start at EOF immediately
                            // before it retires the virtual path, never at session start.
                            if let Some(previous) = display_name(&request["retiringOutput"]) {
                                let log = self.data_root.join("engines/Sunshine/config/sunshine.log");
                                handoff = Some(return_capture::checkpoint(&log, previous).await);
                            }
                        }
                        pipe.write_all(if ready { b"ready\n" } else { b"unavailable\n" }).await?;
                        pipe.flush().await?;
                        continue;
                    }
                    if check_capture && report["data"]["restored"] == true && (checks != 2 || !ready) {
                        return Err(invalid());
                    }
                    drop(stdin);
                    return Ok((child.wait().await?, report));
                }
            }).await.map_err(|_| AppError::new(ErrorCode::Timeout, "虚拟显示器操作超时，已保留恢复记录。"))??;
            if !status.success() || report["ok"] != true {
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
        "protect-boot" => Some("设置重启时禁用虚拟屏"),
        "enable-device" => Some("启动虚拟显示设备"),
        "capture-layout" | "capture-original" | "original-layout" => Some("保存原显示布局"),
        "probe-display" => Some("检查实体显示输出"),
        "wake-physical" => Some("唤醒实体屏"),
        "return-physical" => Some("切回实体屏"),
        "activate-display" => Some("切换虚拟屏"),
        "refresh-virtual" => Some("刷新虚拟屏画面"),
        "refresh-physical" => Some("刷新实体屏采集"),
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
        Some(operation @ ("status" | "plan" | "probe" | "wake" | "return-physical" | "use-current-desktop" | "virtual-output" | "refresh-virtual" | "refresh-physical" | "configure-mode" | "install" | "remove" | "recover" | "protect-boot" | "enable" | "disable" | "capture" | "activate" | "restore")) => operation,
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
        "boot-policy-unconfirmed" | "boot-policy-changed" => "未确认 Windows 重启时禁用虚拟屏。请先点亮并切回实体屏，再重启电脑。",
        "driver-candidate-unavailable" => "Windows 未找到内置兼容驱动的匹配项，已停止准备。请使用完整便携包。",
        "windows-version-unsupported" => "虚拟显示器需要 Windows 10 1803 或更新系统。",
        "monitor-not-ready" | "monitor-identity-unavailable" | "monitor-identity-ambiguous" => "驱动启动后未能确认唯一的虚拟屏。请关闭虚拟显示器后重试。",
        "topology-conflict" => "显示布局已改变或原屏幕暂不可用。请检查实体屏后重新切换虚拟显示器选项。",
        "device-busy" | "device-in-use" => "虚拟显示设备正在使用，请先关闭接受控制。",
        "busy" => "另一虚拟显示器操作正在进行，请等待完成后重试。",
        "driver-not-owned" | "unmanaged-device" => "此驱动不属于 LL，不能移除。",
        "device-identity-mismatch" | "device-identity-ambiguous" | "device-driver-mismatch" | "monitor-identity-invalid" => "虚拟显示设备身份或驱动已变化，LL 已停止修改。请保留现有显示设备并查看错误码。",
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
    inventory_pending: bool,
    failure: Option<AppError>,
    lease: Option<Lease>,
    deferred_restore: bool,
    original_disconnected: bool,
    physical_adapter: Option<CaptureAdapter>,
    // Only the locally recorded layout from this wake can be refreshed.
    recent_wake: Option<(uuid::Uuid, tokio::time::Instant, Journal)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PhysicalReturn {
    Observe,
    Reconnect,
    Wake,
    // Only the local settings action, never an automatic wake or a remote request.
    Disable,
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
            status: VirtualDisplayStatus::default(), initialized: false, inventory_pending: false,
            failure: None, lease: None, deferred_restore: false,
            original_disconnected: false, physical_adapter: None, recent_wake: None,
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
        self.recent_wake = None;
        journal.validate()?;
        atomic_write(&self.journal_path, &serde_json::to_vec(journal)?)?;
        self.status.recovery_pending = true;
        Ok(())
    }
    // An existing desktop is sufficient for a local toggle. Keep this separate
    // from a stream handoff, which still requires two capture confirmations.
    pub(crate) async fn use_current_desktop(&mut self, explicit: bool) -> Result<bool> {
        let _lease = if self.lease.is_none() { Some(Lease::acquire()?) } else { None };
        let result = self.executor.run(json!({"operation":"use-current-desktop","explicit":explicit})).await?;
        if result["confirmed"] != true { return Ok(false); }
        // Even a malformed journal from another portable directory is evidence,
        // never an instruction to change the live desktop.
        if self.has_session_journal() {
            let archive = self.journal_path.with_file_name(format!("virtual-display-session.stale-{}.json", uuid::Uuid::new_v4()));
            fs::rename(&self.journal_path, archive)?;
            tracing::info!("Virtual display stale journal archived");
        }
        self.recent_wake = None;
        self.original_disconnected = false;
        self.status.boot_disabled = result["bootDisabled"].as_bool();
        self.status.device_enabled = false;
        self.status.active = false;
        self.status.recovery_pending = false;
        self.deferred_restore = false;
        self.lease = None;
        self.retry();
        self.status.status = "已保留当前桌面".into();
        tracing::info!(explicit, "Virtual display current desktop confirmed");
        Ok(true)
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
        let adapter = physical_adapter(&captured).await;
        let mut request = mode_request(&captured, adapter.as_ref());
        request["allowReload"] = json!(true);
        request["preferredOutput"] = json!(preferred_output);
        request["displayOff"] = json!(display_off);
        let mode = self.executor.run(request).await?;
        self.update_mode(&mode);
        Ok(())
    }
    pub async fn refresh_driver(&mut self) -> Result<Value> {
        let report = self.executor.run(json!({"operation":"status"})).await?;
        self.status.driver_installed = report["driverInstalled"] == true;
        self.status.driver_managed = report["driverManaged"] == true;
        self.status.compatible_device_count = report["compatibleDeviceCount"].as_u64().and_then(|n| u32::try_from(n).ok());
        self.status.ll_device_present = report["llDevicePresent"] == true;
        self.status.device_enabled = self.status.driver_managed && report["deviceEnabled"] == true;
        self.status.boot_disabled = report["bootDisabled"].as_bool();
        // ProgramData can be ready before PnP has enumerated the adapter.
        // A deferred record alone authorizes another inventory, never a switch.
        self.inventory_pending = report["originalRestoreDeferred"] == true
            && !self.status.driver_managed && report["recoveryPending"] == false
            && self.status.compatible_device_count.is_some_and(|count| count <= 1);
        self.deferred_restore = self.status.driver_managed && self.status.driver_installed
            && self.status.ll_device_present && self.status.compatible_device_count == Some(1)
            && report["recoveryPending"] == false && report["deviceEnabled"].is_boolean()
            && (self.status.device_enabled || report["originalRestoreDeferred"] == true);
        self.status.recovery_pending = self.journal_path.exists() || report["recoveryPending"] == true;
        if self.status.error.is_none() && !self.status.active {
            self.status.status = if self.status.recovery_pending { "需要恢复" }
                else if self.status.driver_managed { "驱动已安装 · 等待接受控制" }
                else if self.status.ll_device_present { "检测到 LL 设备，归属未确认" }
                else if self.status.driver_installed { "已有其他虚拟显示驱动" }
                else { "驱动未安装" }.into();
        }
        Ok(report)
    }
    pub(crate) fn inventory_pending(&self) -> bool { !self.initialized || self.inventory_pending }
    pub(crate) async fn retry_inventory(&mut self) -> Result<()> {
        if !self.initialized { return self.initialize().await; }
        if self.inventory_pending { self.startup_inventory().await?; }
        Ok(())
    }
    async fn startup_inventory(&mut self) -> Result<()> {
        let report = self.refresh_driver().await?;
        // A legacy adapter can still be live with a missing portable Data
        // directory. Repair its next-boot setting without removing the last
        // usable output or requiring the old physical monitor to be ready.
        if self.status.driver_managed && self.status.driver_installed && self.status.ll_device_present
            && self.status.compatible_device_count == Some(1) && report["recoveryPending"] == false
            && report["deviceEnabled"].is_boolean() && self.status.boot_disabled == Some(false)
        {
            let _lease = if self.lease.is_none() { Some(Lease::acquire()?) } else { None };
            let result = self.executor.run(json!({"operation":"protect-boot"})).await?;
            self.confirm_boot_policy(&result)?;
            tracing::info!("Virtual display legacy boot setting verified");
        }
        Ok(())
    }
    fn confirm_boot_policy(&mut self, report: &Value) -> Result<()> {
        self.status.boot_disabled = report["bootDisabled"].as_bool();
        if self.status.boot_disabled != Some(true) {
            return Err(report_error(&json!({"code":"boot-policy-unconfirmed","phase":"protect-boot"})));
        }
        Ok(())
    }
    pub async fn initialize(&mut self) -> Result<()> {
        if self.initialized { return Ok(()); }
        let result = async {
            self.startup_inventory().await?;
            self.retry();
            self.initialized = true;
            if !self.status.device_enabled && self.needs_physical_return() && self.use_current_desktop(false).await? {
                return Ok(());
            }
            if self.journal_path.exists() { self.release(false).await?; }
            Ok(())
        }.await;
        if let Err(error) = &result { self.note_error(error); }
        if result.is_ok() {
            tracing::info!(compatible = self.status.compatible_device_count, managed = self.status.driver_managed,
                ll_instance = self.status.ll_device_present, enabled = self.status.device_enabled,
                boot_disabled = ?self.status.boot_disabled, pending = self.needs_physical_return(), "Virtual display device inventory");
        }
        result
    }
    // Run before accepting connections and again on clean exit. No install,
    // feature toggle or forced disable is allowed here. A partial activation
    // journal belongs to release_with_policy, which knows how to roll it back.
    pub(crate) async fn wake_retained(&mut self) -> Result<bool> {
        if !self.needs_physical_return() { return Ok(false); }
        if self.read_journal()?.is_some_and(|record| record.applied_layout.is_none()) {
            return Ok(false);
        }
        self.try_return_to_physical(false, PhysicalReturn::Wake).await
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
        if self.status.compatible_device_count.is_some_and(|count| count > 1) {
            return Err(AppError::new(ErrorCode::Busy, "存在多个兼容虚拟显示设备，已停止修改。请核对其他软件的虚拟屏设置。"));
        }
        if self.status.recovery_pending {
            return Err(AppError::new(ErrorCode::Busy, "虚拟显示器恢复尚未完成，请先关闭虚拟显示器。"));
        }
        if !self.status.driver_managed && self.status.ll_device_present {
            return Err(AppError::new(ErrorCode::ComponentMissing, "检测到 LL 虚拟显示设备，但无法核对安装记录。请以管理员权限运行，保留现有设备和配置。"));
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
    // A fresh portable Data directory can have the option off even though
    // an older installation left the machine-wide LL adapter enabled.
    pub(crate) async fn restore_retained(&mut self) -> Result<()> {
        let report = self.refresh_driver().await?;
        // A missing flag from an older or incomplete helper cannot confirm
        // that a previous installation is idle or already disabled.
        if !self.status.driver_installed || !report["deviceEnabled"].is_boolean()
            || report["recoveryPending"] != false
            || self.status.compatible_device_count != Some(1) || !self.status.ll_device_present
            || !self.status.driver_managed || self.status.active || self.has_session_journal()
        {
            return Err(AppError::new(ErrorCode::Busy, "无法确认唯一的 LL 备用设备和恢复记录，已保留当前显示。"));
        }
        if self.status.device_enabled {
            if !self.try_return_to_physical(false, PhysicalReturn::Disable).await? {
                return Err(AppError::new(ErrorCode::Busy, "未确认其他屏幕可用，已保留虚拟输出。请确认实体屏正在显示桌面后重试。"));
            }
        }
        self.retry();
        Ok(())
    }
    pub async fn try_return_to_physical(&mut self, display_off: bool, intent: PhysicalReturn) -> Result<bool> {
        self.return_with_capture(display_off, intent, None).await
    }
    pub(crate) async fn wake_in_stream(&mut self, previous: &str, wake: uuid::Uuid) -> Result<bool> {
        self.return_with_capture(false, PhysicalReturn::Wake, Some((previous, wake))).await
    }
    pub(crate) async fn refresh_returned_output(&mut self, wake: uuid::Uuid) -> Result<bool> {
        let Some((id, at, record)) = self.recent_wake.take() else { return Ok(false) };
        if id != wake || at.elapsed() > Duration::from_secs(15) || self.executor.display_off()
            || self.needs_physical_return() || self.status.device_enabled || self.status.recovery_pending
            || self.status.error.is_some() || record.monitor_instance.is_none() {
            return Ok(false);
        }
        let _lease = Lease::acquire()?;
        let report = self.executor.run(json!({
            "operation":"refresh-physical","monitorInstance":record.monitor_instance,
            "originalLayout":record.original_layout
        })).await?;
        Ok(display_name(&report["outputName"]).is_some())
    }
    async fn return_with_capture(&mut self, display_off: bool, intent: PhysicalReturn, previous: Option<(&str, uuid::Uuid)>) -> Result<bool> {
        self.recent_wake = None;
        let wake = matches!(intent, PhysicalReturn::Wake | PhysicalReturn::Disable);
        if !self.needs_physical_return() || (display_off && !wake) { return Ok(false); }
        let record = self.read_journal()?;
        if self.lease.is_none() { self.lease = Some(Lease::acquire()?); }
        #[cfg(not(test))]
        if wake { platform::request_display_wake(); }
        // An attached EDID alone is not a wake event. During a stream only
        // stage inactive targets after a real disconnect/reconnect or a request.
        let allow_inactive = intent != PhysicalReturn::Observe || self.original_disconnected;
        let result = self.executor.run(json!({
            "operation":"return-physical",
            "retiringOutput":previous.map(|(output, _)| output),
            "checkRetained":record.is_none(),
            "monitorInstance":record.as_ref().and_then(|journal| journal.monitor_instance.as_ref()),
            "originalLayout":record.as_ref().map(|journal| &journal.original_layout),
            "appliedLayout":record.as_ref().and_then(|journal| journal.applied_layout.as_ref()),
            "allowInactive":allow_inactive, "wake":wake, "closeOwned":intent == PhysicalReturn::Disable,
        })).await;
        if record.is_none() { self.lease = None; }
        let report = result?;
        if intent != PhysicalReturn::Observe || report["restored"] == true {
            let layout = diagnostic_identifier(&report["layoutKind"]).unwrap_or("unverified");
            tracing::info!(layout, restored = report["restored"] == true, conflict = report["conflict"] == true,
                local = record.is_some(), "Virtual display return check");
        }
        self.original_disconnected = report["connected"] == false;
        if report["rebound"] == true || report["empty"] == true {
            tracing::info!(empty = report["empty"] == true, apply_failed = report["applyFailed"] == true,
                restored = report["restored"] == true, "Virtual display boot layout recovery");
        }
        if report["restored"] != true && !self.status.active && self.failure.is_some()
            && (report["empty"] == true || matches!(report["layoutKind"].as_str(), Some("virtual" | "physical" | "beside" | "current"))) {
            // The device may have appeared only after startup inventory.
            // Retry the guarded handoff under the machine mutex.
            if let Some(journal) = &record { self.defer_session(journal).await?; }
        }
        if report["restored"] != true { return Ok(false); }
        self.status.boot_disabled = report["bootDisabled"].as_bool();
        if record.is_some() { fs::remove_file(&self.journal_path)?; }
        if let (Some((_, id)), Some(record)) = (previous, record) {
            self.recent_wake = Some((id, tokio::time::Instant::now(), record));
        }
        self.status.active = false;
        self.status.device_enabled = false;
        self.status.recovery_pending = false;
        self.deferred_restore = false;
        self.lease = None;
        self.retry();
        self.status.status = "已切回实体屏".into();
        Ok(true)
    }
    pub async fn sole_virtual_output(&self, refresh: bool) -> Result<Option<(String,String)>> {
        let Some(record) = self.read_journal()? else { return Ok(None) };
        let Some(monitor) = record.monitor_instance.filter(|_| self.status.active) else { return Ok(None) };
        if refresh && record.applied_layout.is_none() { return Ok(None); }
        let report = self.executor.run(json!({
            "operation": if refresh { "refresh-virtual" } else { "virtual-output" },
            "monitorInstance":monitor, "appliedLayout":record.applied_layout,
        })).await?;
        Ok(display_name(&report["outputName"]).map(|output| (output.to_owned(),monitor)))
    }
    pub(crate) async fn capture_vendors(&self, output: &str) -> Option<(u32, u32)> {
        let expected = self.physical_adapter.as_ref()?;
        let actual = capture_adapter_for(output).await?;
        let same_vendor = expected.vendor == actual.vendor;
        tracing::info!(physical_vendor = expected.vendor, virtual_vendor = actual.vendor,
            same_device_name = expected.name == actual.name, same_vendor,
            "Virtual display capture adapter");
        Some((expected.vendor, actual.vendor))
    }
    pub async fn physical_available(&mut self, preferred_output: &str, display_off: bool) -> Result<bool> {
        Ok(self.probe_physical(preferred_output, display_off).await?.0)
    }
    pub(crate) async fn probe_physical(&mut self, preferred_output: &str, display_off: bool) -> Result<(bool, Option<u64>)> {
        let report=self.executor.run(json!({"operation":"probe","preferredOutput":preferred_output,"displayOff":display_off})).await?;
        if report["mode"].is_object() { self.update_mode(&report["mode"]); }
        let paths = report["activePaths"].as_u64();
        if !physical_probe_available(&report, None)? || display_off { return Ok((false, paths)); }
        let output = report["outputName"].as_str().unwrap_or_default().to_owned();
        let probe = tokio::task::spawn_blocking(move || crate::platform::display_capture_available(&output));
        let capture = tokio::time::timeout(Duration::from_secs(3), probe).await
            .ok().and_then(|result| result.ok()).flatten();
        if capture == Some(false) {
            tracing::debug!("Physical display has an active path but Desktop Duplication is unavailable");
        }
        Ok((physical_probe_available(&report, capture)?, paths))
    }
    pub async fn wake_physical(&self, preferred_output: &str) -> Result<()> {
        self.executor.run(json!({"operation":"wake","preferredOutput":preferred_output})).await?;
        Ok(())
    }
    #[cfg(test)]
    async fn prepare(&mut self, options: &VirtualDisplayOptions) -> Result<String> {
        self.prepare_while(options, false, || std::future::ready(true)).await
    }
    pub async fn prepare_while<F, Fut>(&mut self, options: &VirtualDisplayOptions, only_if_empty: bool, authorized: F) -> Result<String>
    where F: Fn() -> Fut, Fut: std::future::Future<Output = bool> {
        options.validate()?;
        self.set_options(options);
        // A prior handoff may have run in the middle of a hot-plug. A fresh
        // request can retry the read-only check once the paths have settled.
        if !self.status.active && self.failure.is_some() && self.has_session_journal() {
            if let Some(record) = self.read_journal()?.filter(|journal| journal.applied_layout.is_some()) {
                if !authorized().await {
                    return Err(AppError::new(ErrorCode::Canceled, "显示切换请求已取消。"));
                }
                if self.lease.is_none() { self.lease = Some(Lease::acquire()?); }
                self.defer_session(&record).await?;
            }
        }
        if let Some(error) = &self.failure { return Err(error.clone()); }
        if self.status.active {
            return Err(AppError::new(ErrorCode::Busy, "虚拟显示器已被接受控制占用。"));
        }
        self.refresh_driver().await?;
        self.require_available()?;
        self.lease = Some(Lease::acquire()?);
        let mut journal_written = false;
        let mut enabling = false;
        let result = async {
            let captured = self.executor.run(json!({"operation":"capture"})).await?;
            let original = captured["layout"].as_str().ok_or_else(|| AppError::new(ErrorCode::SystemFailed, "无法保存原显示布局。"))?;
            let canceled = || AppError::new(ErrorCode::Canceled, "显示切换请求已取消。");
            if (only_if_empty && captured["empty"] != true) || !authorized().await { return Err(canceled()); }
            tracing::info!(saved_layout = captured["fallback"] == true, "Virtual display original layout captured");
            let mut journal = Journal { schema:1, device_instance:INSTANCE.into(), monitor_instance:None,
                original_layout:original.into(), applied_layout:None };
            // Durable recovery information exists BEFORE the device can add a monitor.
            self.save_journal(&journal)?;
            journal_written = true;
            let adapter = physical_adapter(&captured).await;
            let mode = self.executor.run(mode_request(&captured, adapter.as_ref())).await?;
            tracing::info!(vendor = adapter.as_ref().map(|gpu| gpu.vendor),
                requested = adapter.is_some(), "Virtual display render adapter");
            if !authorized().await { return Err(canceled()); }
            enabling = true;
            self.status.boot_disabled = None;
            let enabled = self.executor.run(json!({"operation":"enable","onlyIfEmpty":only_if_empty})).await?;
            if only_if_empty && enabled["physicalReturned"] == true {
                enabling = false;
                return Err(canceled());
            }
            self.status.device_enabled = true;
            journal.monitor_instance = enabled["monitorInstance"].as_str().map(str::to_owned);
            if journal.monitor_instance.is_none() {
                return Err(AppError::new(ErrorCode::SystemFailed, "无法确认 LL 虚拟显示器的唯一屏幕身份。"));
            }
            self.save_journal(&journal)?;
            self.confirm_boot_policy(&enabled)?;
            tracing::info!("Virtual display boot disable verified before activation");
            if !authorized().await { return Err(canceled()); }
            let activated = self.executor.run(json!({"operation":"activate", "monitorInstance":journal.monitor_instance,
                "originalLayout":journal.original_layout,"onlyIfEmpty":only_if_empty,
                "width":mode["width"],"height":mode["height"],"refreshRate":mode["refreshRate"],"modeReason":mode["reason"],"scalePercent":mode["scalePercent"]})).await?;
            if only_if_empty && activated["physicalReturned"] == true {
                // No exclusive layout was applied. Never restore the old
                // snapshot over a monitor that arrived during driver startup.
                enabling = false;
                self.deferred_restore = true;
                return Err(canceled());
            }
            let output = display_name(&activated["outputName"])
                .ok_or_else(|| AppError::new(ErrorCode::SystemFailed, "无法确认虚拟屏的采集输出。"))?.to_owned();
            journal.applied_layout = activated["layout"].as_str().map(str::to_owned);
            if journal.applied_layout.is_none() {
                return Err(AppError::new(ErrorCode::SystemFailed, "无法保存虚拟屏应用后的显示布局。"));
            }
            self.save_journal(&journal)?;
            self.status.active = true;
            self.physical_adapter = adapter;
            self.original_disconnected = false;
            self.update_mode(&activated);
            self.status.error = None;
            Ok(output)
        }.await;
        if let Err(error) = &result {
            if !enabling {
                // No live change yet. Do not reapply a stale original desktop
                // after cancellation, a failed read or a mode config error.
                if journal_written {
                    fs::remove_file(&self.journal_path)?;
                    self.status.recovery_pending = false;
                }
                self.lease = None;
                return result;
            }
            // Roll back an incomplete switch, including a revoked privacy request.
            // Any rollback error keeps the record and the last working screen.
            let rollback = self.release(true).await;
            if error.code != ErrorCode::Canceled { self.note_error(error); }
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
        // Never force an old layout over a completed stream. Use the same
        // two capture checks and rollback as an in-stream wake.
        let record = self.read_journal()?;
        let retained = record.is_none() && self.refresh_driver().await?["originalRestoreDeferred"] == true
            && self.deferred_restore;
        if record.as_ref().is_some_and(|journal| journal.applied_layout.is_some()) || retained
        {
            if self.try_return_to_physical(false, PhysicalReturn::Disable).await? { return Ok(()); }
            if self.has_session_journal() {
                if let Some(record) = &record { self.defer_session(record).await?; }
            }
            if self.status.device_enabled || self.status.boot_disabled != Some(true) {
                return Err(AppError::new(ErrorCode::Busy, "尚未确认其他屏幕可以采集，已保留虚拟输出。请确认实体屏正在显示桌面后重试关闭。"));
            }
            return Ok(());
        }
        // An incomplete activation has no verified applied snapshot.
        self.release_with_policy(true, true).await
    }
    async fn defer_session(&mut self, journal: &Journal) -> Result<()> {
        let deferred = self.executor.run(json!({
            "operation":"return-physical", "deferOnly":true,
            "monitorInstance":journal.monitor_instance,"originalLayout":journal.original_layout,
            "appliedLayout":journal.applied_layout,
        })).await?;
        let layout = diagnostic_identifier(&deferred["layoutKind"]).unwrap_or("unverified");
        tracing::info!(layout, deferred = deferred["deferred"] == true, disabled = deferred["bootDisabled"] == true,
            "Virtual display session handoff");
        if deferred["deferred"] != true {
            if layout == "record-mismatch" {
                return Err(AppError::new(ErrorCode::SystemFailed, "当前 Data 与本机的恢复记录不一致，已保留当前输出。其他屏幕有显示信号时，可在设置中直接关闭虚拟显示器。"));
            }
            return Err(AppError::new(ErrorCode::SystemFailed, "无法核对 LL 设备或恢复记录，已保留当前输出。请确认实体屏正在显示桌面，停止接受控制后重试关闭虚拟显示器。"));
        }
        fs::remove_file(&self.journal_path)?;
        self.deferred_restore = deferred["completed"] != true;
        self.status.active = false;
        self.status.recovery_pending = false;
        self.status.status = if deferred["bootDisabled"] == true {
            self.status.device_enabled = false;
            self.status.boot_disabled = Some(true);
            if self.deferred_restore {
                tracing::info!("Virtual display disabled after restart, recovery retained on machine");
                "等待实体屏恢复 · 虚拟设备已停用".into()
            } else { "实体屏已恢复 · 虚拟设备已停用".into() }
        } else {
            self.status.device_enabled = true;
            "等待实体屏恢复 · 保留虚拟输出".into()
        };
        self.lease = None;
        self.retry();
        Ok(())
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
            if !explicit_restore && journal.applied_layout.is_some() {
                // Normal disconnect and startup recovery use the same capture
                // checks as manual wake. If unsuccessful, transfer the record
                // to the driver without trying a second, unchecked restore.
                let asleep = self.executor.display_off();
                if self.try_return_to_physical(asleep, PhysicalReturn::Reconnect).await? { return Ok(()); }
                if !self.has_session_journal() { return Ok(()); }
                return self.defer_session(&journal).await;
            }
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
        fn display_off(&self) -> bool { false }

        fn run(&self, request: Value) -> BoxFuture<'_, Result<Value>> {
            let (operation, response) = self.0.lock().unwrap().pop_front().expect("unexpected native operation");
            assert_eq!(request["operation"], operation);
            if let Some(expected) = response.as_ref().ok().and_then(|v| v["expectCloseOwned"].as_bool()) {
                assert_eq!(request["closeOwned"], expected);
            }
            if let Some(expected) = response.as_ref().ok().and_then(|v| v["expectExplicit"].as_bool()) {
                assert_eq!(request["explicit"], expected);
            }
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
    fn only_the_live_physical_output_supplies_the_virtual_render_adapter() {
        let adapter = CaptureAdapter { name: "Intel(R) UHD Graphics 620".into(), vendor: 0x8086 };
        let mut captured = json!({"layout":"{}", "outputName":r"\\.\DISPLAY1", "sourceIdentity":r"DISPLAY\TEST\1"});
        assert_eq!(mode_request(&captured, Some(&adapter)), json!({"operation":"configure-mode", "originalLayout":"{}",
            "physicalOutput":r"\\.\DISPLAY1", "sourceIdentity":r"DISPLAY\TEST\1", "renderAdapter":"Intel(R) UHD Graphics 620"}));
        assert!(mode_request(&captured, None).get("renderAdapter").is_none());
        captured["fallback"] = json!(true);
        assert!(mode_request(&captured, Some(&adapter)).get("renderAdapter").is_none());
        captured["fallback"] = json!(false);
        captured["outputName"] = json!("invalid");
        assert!(mode_request(&captured, Some(&adapter)).get("renderAdapter").is_none());
    }
    #[tokio::test]
    async fn old_live_adapter_gets_boot_protection_before_any_topology_operation() {
        let legacy = json!({"driverManaged":true,"driverInstalled":true,"deviceEnabled":true,
            "llDevicePresent":true,"compatibleDeviceCount":1,"recoveryPending":false,"bootDisabled":false});
        let (mut manager, root) = fixture(vec![
            ("status",Ok(legacy.clone())), ("protect-boot",Ok(json!({"bootDisabled":true}))),
            ("return-physical",Ok(json!({"restored":false}))),
        ]);
        manager.initialize().await.unwrap();
        assert_eq!(manager.status.boot_disabled, Some(true));
        assert!(!manager.wake_retained().await.unwrap());
        assert!(manager.status.device_enabled && manager.lease.is_none());
        fs::remove_dir_all(root).unwrap();
        for (key,value) in [("driverManaged",json!(false)), ("llDevicePresent",json!(false)),
            ("compatibleDeviceCount",json!(2)), ("recoveryPending",json!(true)),
            ("deviceEnabled",Value::Null), ("bootDisabled",json!(true))] {
            let mut report=legacy.clone();
            report[key]=value;
            let (mut manager, root)=fixture(vec![("status",Ok(report))]);
            manager.initialize().await.unwrap();
            fs::remove_dir_all(root).unwrap();
        }
    }
    #[tokio::test]
    async fn missing_or_negative_boot_readback_rolls_back_before_virtual_only() {
        for value in [Value::Null, json!(false), json!("true")] {
            let (mut manager, root)=fixture(vec![
                ("status",Ok(owned())), ("capture",Ok(json!({"layout":"{}"}))),
                ("configure-mode",Ok(json!({}))),
                ("enable",Ok(json!({"monitorInstance":"DISPLAY\\LL_TEST\\0001","bootDisabled":value}))),
                ("restore",Ok(json!({"restored":true}))), ("disable",Ok(json!({}))), ("status",Ok(owned())),
            ]);
            let error=manager.prepare(&options()).await.unwrap_err();
            assert!(error.message.contains("boot-policy-unconfirmed"));
            assert!(!manager.status.active && manager.lease.is_none() && !manager.has_session_journal());
            fs::remove_dir_all(root).unwrap();
        }
    }
    #[tokio::test]
    async fn startup_and_exit_wake_only_a_verified_retained_adapter() {
        let report = json!({"driverManaged":true,"driverInstalled":true,"deviceEnabled":true,
            "llDevicePresent":true,"compatibleDeviceCount":1,"recoveryPending":false});
        let (mut manager, root) = fixture(vec![
            ("status", Err(AppError::new(ErrorCode::Busy,"inventory not ready"))),
            ("status", Ok(report.clone())),
            ("return-physical", Ok(json!({"restored":false,"connected":false}))),
            ("return-physical", Ok(json!({"restored":true}))),
        ]);
        assert!(manager.initialize().await.is_err() && manager.inventory_pending());
        manager.retry_inventory().await.unwrap();
        assert!(!manager.has_session_journal() && manager.status.error.is_none());
        assert!(!manager.wake_retained().await.unwrap());
        assert!(manager.status.device_enabled && manager.lease.is_none());
        assert!(manager.wake_retained().await.unwrap());
        assert!(!manager.wake_retained().await.unwrap() && !manager.status.device_enabled);
        fs::remove_dir_all(root).unwrap();
        let (mut manager, root) = fixture(vec![
            ("status", Ok(json!({"originalRestoreDeferred":true, "compatibleDeviceCount":0, "recoveryPending":false}))),
            ("status", Ok(report.clone())),
            ("return-physical", Ok(json!({"restored":true}))),
        ]);
        manager.initialize().await.unwrap();
        assert!(manager.inventory_pending() && !manager.wake_retained().await.unwrap());
        manager.retry_inventory().await.unwrap();
        assert!(!manager.inventory_pending() && manager.wake_retained().await.unwrap());
        fs::remove_dir_all(root).unwrap();
        for (field, value) in [("driverManaged",json!(false)), ("driverInstalled",json!(false)),
            ("compatibleDeviceCount",json!(2)), ("llDevicePresent",json!(false)),
            ("recoveryPending",json!(true)), ("recoveryPending",Value::Null), ("deviceEnabled",Value::Null)] {
            let mut invalid = report.clone();
            invalid["originalRestoreDeferred"] = json!(true);
            invalid[field] = value;
            let (mut manager, root) = fixture(vec![("status", Ok(invalid))]);
            manager.initialize().await.unwrap();
            assert!(!manager.wake_retained().await.unwrap());
            fs::remove_dir_all(root).unwrap();
        }
    }
    #[tokio::test]
    async fn reinstall_uses_machine_state_and_keeps_the_last_screen_on_failure() {
        let report = json!({"driverManaged":true,"driverInstalled":true,"deviceEnabled":true,"recoveryPending":false,
            "compatibleDeviceCount":1,"llDevicePresent":true});
        let (mut manager, root) = fixture(vec![
            ("status", Ok(report.clone())),
            ("return-physical", Ok(json!({"restored":false}))),
            ("status", Ok(report.clone())),
            ("return-physical", Ok(json!({"restored":true}))),
        ]);
        assert!(manager.restore_retained().await.is_err());
        assert!(manager.status.device_enabled && manager.needs_physical_return());
        assert!(!manager.has_session_journal() && manager.lease.is_none());
        manager.restore_retained().await.unwrap();
        assert!(manager.status.driver_managed && !manager.status.device_enabled);
        assert!(!manager.needs_physical_return());
        fs::remove_dir_all(root).unwrap();
        for (name, value) in [("driverManaged",json!(false)), ("compatibleDeviceCount",json!(2)),
            ("llDevicePresent", json!(false)), ("recoveryPending", json!(true)),
            ("driverInstalled", json!(false)), ("recoveryPending", Value::Null), ("deviceEnabled", Value::Null)] {
            let mut unsafe_state = report.clone();
            unsafe_state[name] = value;
            let (mut manager, root) = fixture(vec![("status",Ok(unsafe_state))]);
            assert!(manager.restore_retained().await.is_err());
            assert!(manager.lease.is_none());
            fs::remove_dir_all(root).unwrap();
        }
    }
    #[tokio::test]
    async fn retained_device_disabled_before_click_needs_no_topology_change() {
        let (mut manager, root) = fixture(vec![("status", Ok(json!({
            "driverManaged":true,"driverInstalled":true,"deviceEnabled":false,
            "recoveryPending":false,"compatibleDeviceCount":1,"llDevicePresent":true
        })))]);
        manager.restore_retained().await.unwrap();
        assert!(!manager.status.device_enabled && !manager.needs_physical_return() && manager.lease.is_none());
        fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn retained_owned_device_is_reconciled_without_a_local_journal() {
        let (mut manager, root) = fixture(vec![
            ("status",Ok(json!({"driverManaged":true,"driverInstalled":true,"deviceEnabled":true,
                "llDevicePresent":true,"compatibleDeviceCount":1,"recoveryPending":false}))),
            ("return-physical", Ok(json!({"restored":true}))),
            ("status",Ok(json!({"driverManaged":false,"driverInstalled":true,"deviceEnabled":true}))),
        ]);
        manager.initialize().await.unwrap();
        assert!(manager.needs_physical_return());
        assert!(manager.try_return_to_physical(true, PhysicalReturn::Wake).await.unwrap());
        assert!(!manager.needs_physical_return());
        manager.refresh_driver().await.unwrap();
        assert!(!manager.needs_physical_return());
        fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn manual_wake_keeps_the_journal_and_exact_output_until_both_checks_succeed() {
        let (mut manager, root) = fixture(vec![
            ("virtual-output", Ok(json!({"outputName":"DISPLAYx"}))),
            ("virtual-output", Ok(json!({"outputName":r"\\.\DISPLAY7"}))),
            ("refresh-virtual", Ok(json!({"outputName":r"\\.\DISPLAY7"}))),
            ("refresh-virtual", Ok(json!({"outputName":null}))),
            ("return-physical", Ok(json!({"restored":false}))),
            ("return-physical", Err(AppError::new(ErrorCode::Timeout,"fixture timeout"))),
            ("return-physical", Ok(json!({"restored":true}))),
        ]);
        manager.save_journal(&Journal {schema:1,device_instance:INSTANCE.into(),monitor_instance:Some("DISPLAY\\LL_TEST\\0001".into()),
            original_layout:"{}".into(),applied_layout:Some("{}".into())}).unwrap();
        manager.status.active=true;
        assert!(manager.sole_virtual_output(false).await.unwrap().is_none());
        let expected = Some((r"\\.\DISPLAY7".into(),r"DISPLAY\LL_TEST\0001".into()));
        assert_eq!(manager.sole_virtual_output(false).await.unwrap(),expected);
        assert_eq!(manager.sole_virtual_output(true).await.unwrap(),expected);
        assert!(manager.sole_virtual_output(true).await.unwrap().is_none());
        assert!(manager.status.active && manager.has_session_journal());
        assert!(!manager.try_return_to_physical(true,PhysicalReturn::Wake).await.unwrap());
        assert!(manager.try_return_to_physical(false,PhysicalReturn::Wake).await.is_err());
        assert!(manager.status.active && manager.has_session_journal() && manager.lease.is_some());
        assert!(manager.try_return_to_physical(false,PhysicalReturn::Wake).await.unwrap());
        assert!(!manager.status.active && !manager.has_session_journal() && manager.lease.is_none());
        fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test(start_paused = true)]
    async fn only_the_recent_returned_layout_can_be_refreshed_once() {
        let wake = uuid::Uuid::new_v4();
        for scenario in ["current", "late", "new-output", "wrong-id", "declined"] {
            let mut steps = vec![("return-physical", Ok(json!({"restored":true})))];
            if scenario == "current" {
                steps.push(("refresh-physical", Ok(json!({"outputName":r"\\.\DISPLAY3"}))));
            } else if scenario == "declined" {
                steps.push(("refresh-physical", Ok(json!({"outputName":null}))));
            }
            let (mut manager, root) = fixture(steps);
            assert!(!manager.refresh_returned_output(wake).await.unwrap());
            manager.save_journal(&Journal {
                schema:1, device_instance:INSTANCE.into(), monitor_instance:Some(r"DISPLAY\LL_TEST\1".into()),
                original_layout:"{}".into(), applied_layout:Some("{}".into()),
            }).unwrap();
            manager.status.active = true;
            assert!(manager.wake_in_stream(r"\\.\DISPLAY7", wake).await.unwrap());
            if scenario == "late" { tokio::time::advance(Duration::from_secs(16)).await; }
            if scenario == "new-output" { manager.status.active = true; }
            let id = if scenario == "wrong-id" { uuid::Uuid::new_v4() } else { wake };
            assert_eq!(manager.refresh_returned_output(id).await.unwrap(), scenario == "current");
            assert!(!manager.refresh_returned_output(wake).await.unwrap());
            assert!(!manager.has_session_journal() && manager.lease.is_none());
            fs::remove_dir_all(root).unwrap();
        }
    }
    #[tokio::test]
    async fn revoked_privacy_before_driver_activation_rolls_back_and_permits_retry() {
        let (mut manager,root)=fixture(vec![
            ("status",Ok(owned())), ("capture",Ok(json!({"layout":"{}"}))),
            ("configure-mode",Ok(json!({"width":2560,"height":1440,"refreshRate":59.94}))),
            ("enable",Ok(json!({"monitorInstance":"DISPLAY\\LL_TEST\\0001","bootDisabled":true}))),
            ("restore",Ok(json!({"restored":true}))), ("disable",Ok(json!({}))), ("status",Ok(owned())),
        ]);
        let attempts = std::cell::Cell::new(0);
        let result = manager.prepare_while(&options(), false, || {
            attempts.set(attempts.get() + 1);
            std::future::ready(attempts.get() < 3)
        }).await;
        assert_eq!(result.unwrap_err().code, ErrorCode::Canceled);
        assert!(!manager.has_session_journal() && manager.lease.is_none() && manager.failure.is_none());
        fs::remove_dir_all(root).unwrap();
    }
    #[cfg(windows)]
    fn return_fixture() -> (tempfile::TempDir, NativeExecutor) {
        // Exercise the actual stdin/stdout framing without running any
        // topology operation, even when the test process is elevated.
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_owned();
        fs::create_dir(root.join("component-tools")).unwrap();
        let source = include_str!("../../component-tools/ConfigureVirtualDisplay.ps1");
        let start = source.find("function ConfirmPhysicalCapture(").unwrap();
        let end = source.find("function TestPhysicalCapture(").unwrap();
        let script = format!("param([switch]$CheckCapture)\n{}\n{}", &source[start..end], r#"
$request = [Console]::In.ReadLine() | ConvertFrom-Json
if($request.skip){$ok=$true}
else {$ok=(ConfirmPhysicalCapture $request.outputName) -and (ConfirmPhysicalCapture $request.outputName)}
[Console]::WriteLine((@{ok=$true;data=@{restored=$ok}} | ConvertTo-Json -Compress))
"#);
        fs::write(root.join("component-tools/ConfigureVirtualDisplay.ps1"),script).unwrap();
        (dir, NativeExecutor {data_root:root.clone(),resource_root:root})
    }
    #[cfg(windows)]
    #[tokio::test]
    async fn return_handshake_rejects_skipped_and_missing_capture_without_touching_displays() {
        let (_dir,native) = return_fixture();
        let invalid = native.run(json!({"operation":"return-physical","skip":true})).await;
        assert_eq!(invalid.unwrap_err().code,ErrorCode::ProtocolUnsupported);
        let result = native.run(json!({"operation":"return-physical","outputName":r"\\.\DISPLAY99999"})).await.unwrap();
        assert_eq!(result["restored"],false);
    }
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "read-only DXGI confirmation requires a usable physical desktop"]
    async fn native_physical_return_handshake_checks_two_real_duplications() {
        let (_dir,native) = return_fixture();
        let output = crate::platform::sunshine_device_options().outputs.into_iter()
            .map(|option| option.value).find(|name| crate::platform::display_capture_available(name) == Some(true))
            .expect("one capturable output");
        let result = native.run(json!({"operation":"return-physical","outputName":output})).await.unwrap();
        assert_eq!(result["restored"],true);
    }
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
            ("return-physical", Ok(json!({"restored":false,"connected":false}))),
            ("return-physical", Ok(json!({"restored":true}))),
        ]);
        manager.save_journal(&Journal {schema:1,device_instance:INSTANCE.into(),monitor_instance:Some("DISPLAY\\LL_TEST\\0001".into()),
            original_layout:"{}".into(),applied_layout:Some("{}".into())}).unwrap();
        manager.status.active = true;
        assert!(!manager.try_return_to_physical(true, PhysicalReturn::Observe).await.unwrap());
        assert!(!manager.try_return_to_physical(false, PhysicalReturn::Observe).await.unwrap());
        assert!(manager.original_disconnected);
        assert!(manager.status.active && manager.journal_path.exists());
        assert!(manager.try_return_to_physical(false, PhysicalReturn::Observe).await.unwrap());
        assert!(!manager.status.active && !manager.journal_path.exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn automatic_mode_overrides_old_presets_and_reports_actual_fallback() {
        let (mut manager,root)=fixture(vec![
            ("status",Ok(owned())),("capture",Ok(json!({"layout":"{\"schema\":1}"}))),
            ("configure-mode",Ok(json!({"width":2560,"height":1440,"refreshRate":59.94,"reason":"inherited","scalePercent":150}))),
            ("enable",Ok(json!({"monitorInstance":"DISPLAY\\LL_TEST\\0001","bootDisabled":true}))),
            ("activate",Ok(json!({"outputName":r"\\.\DISPLAY2","layout":"{\"schema\":1}","width":2560,"height":1440,"refreshRate":60.0,"reason":"driver-refresh-fallback","scalePercent":150,"scaleMatched":true}))),
            ("return-physical", Ok(json!({"restored":true}))),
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
            ("enable",Ok(json!({"monitorInstance":"DISPLAY\\LL_TEST\\0001","bootDisabled":true}))),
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
    async fn restart_with_no_output_releases_verified_session_and_can_prepare_again() {
        let disabled = json!({"driverManaged":true,"driverInstalled":true,"deviceEnabled":false,
            "llDevicePresent":true,"compatibleDeviceCount":1,"recoveryPending":false,
            "bootDisabled":true,"originalRestoreDeferred":true});
        for late in [false, true] {
            let mut steps = vec![("status", Ok(disabled.clone())),
                ("use-current-desktop",Ok(json!({"confirmed":false})))];
            if late {
                steps.push(("return-physical",Err(AppError::new(ErrorCode::Busy,"device still starting"))));
            }
            steps.extend([
                ("return-physical",Ok(json!({"empty":true,"restored":false}))),
                ("return-physical",Ok(json!({"deferred":true,"bootDisabled":true}))),
                ("status",Ok(disabled.clone())),
                ("capture",Ok(json!({"layout":"{}","empty":true,"fallback":true}))),
                ("configure-mode",Ok(json!({"width":2560,"height":1440,"refreshRate":59.94}))),
                ("enable",Ok(json!({"monitorInstance":r"DISPLAY\LL_TEST\1","bootDisabled":true}))),
                ("activate",Ok(json!({"outputName":r"\\.\DISPLAY7","layout":"{}"}))),
            ]);
            let (mut manager, root) = fixture(steps);
            manager.save_journal(&Journal { schema:1, device_instance:INSTANCE.into(),
                monitor_instance:Some(r"DISPLAY\LL_TEST\1".into()), original_layout:"{}".into(),
                applied_layout:Some("{}".into()) }).unwrap();
            assert_eq!(manager.initialize().await.is_err(), late);
            if late {
                assert!(manager.has_session_journal());
                assert!(!manager.wake_retained().await.unwrap());
            }
            assert!(manager.needs_physical_return() && !manager.has_session_journal());
            assert!(!manager.status.device_enabled && manager.status.error.is_none());
            let output = manager.prepare_while(&options(), true, || std::future::ready(true)).await.unwrap();
            assert_eq!(output, r"\\.\DISPLAY7");
            assert!(manager.status.active && manager.has_session_journal());
            fs::remove_dir_all(root).unwrap();
        }
    }
    #[tokio::test]
    async fn headless_preflight_cancels_when_physical_returns_without_reapplying_old_desktop() {
        for stop in 0..3 {
            let mut steps = vec![("status",Ok(owned())), ("capture",Ok(json!({"layout":"{}","empty":stop != 0})))];
            if stop > 0 {
                steps.push(("configure-mode",Ok(json!({"width":2560,"height":1440,"refreshRate":59.94}))));
                steps.push(("enable",Ok(json!({"monitorInstance":r"DISPLAY\LL_TEST\1","bootDisabled":true,"physicalReturned":stop == 1}))));
            }
            if stop == 2 { steps.push(("activate",Ok(json!({"physicalReturned":true})))); }
            let (mut manager, root) = fixture(steps);
            let result = manager.prepare_while(&options(), true, || std::future::ready(true)).await;
            assert_eq!(result.unwrap_err().code, ErrorCode::Canceled);
            assert!(!manager.status.active && !manager.has_session_journal() && manager.lease.is_none());
            assert_eq!(manager.needs_physical_return(), stop == 2);
            fs::remove_dir_all(root).unwrap();
        }
    }
    #[tokio::test]
    async fn unavailable_physical_monitor_defers_restore_without_failing_session_end() {
        let (mut manager, root) = fixture(vec![
            ("return-physical",Ok(json!({"restored":false}))),
            ("return-physical",Ok(json!({"restored":false,"deferred":true}))),
            ("return-physical",Ok(json!({"restored":true}))),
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
        assert!(manager.needs_physical_return());
        assert!(manager.try_return_to_physical(false, PhysicalReturn::Reconnect).await.unwrap());
        assert!(!manager.needs_physical_return());
        fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn a_new_switch_rechecks_a_transient_layout_conflict_before_reusing_the_driver() {
        let (mut manager, root) = fixture(vec![
            ("return-physical",Ok(json!({"restored":false,"conflict":true}))),
            ("return-physical",Ok(json!({"deferred":false}))),
            ("return-physical",Ok(json!({"deferred":true,"layoutKind":"virtual"}))),
            ("status",Ok(owned())), ("capture",Ok(json!({"layout":"{}","fallback":true}))),
            ("configure-mode",Ok(json!({"width":2560,"height":1440,"refreshRate":59.94}))),
            ("enable",Ok(json!({"monitorInstance":r"DISPLAY\LL_TEST\1","bootDisabled":true}))),
            ("activate",Ok(json!({"outputName":r"\\.\DISPLAY7","layout":"{}"}))),
        ]);
        manager.save_journal(&Journal {schema:1, device_instance:INSTANCE.into(),
            monitor_instance:Some(r"DISPLAY\LL_TEST\1".into()), original_layout:"{}".into(),
            applied_layout:Some("{}".into())}).unwrap();
        assert!(manager.release(false).await.is_err());
        assert!(manager.has_session_journal() && manager.status.error.is_some());
        assert_eq!(manager.prepare_while(&options(), false, || std::future::ready(false)).await.unwrap_err().code, ErrorCode::Canceled);
        assert!(manager.has_session_journal());
        assert_eq!(manager.prepare(&options()).await.unwrap(), r"\\.\DISPLAY7");
        assert!(manager.status.active && manager.status.error.is_none());
        fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn disable_rechecks_completed_sessions_without_forcing_a_layout() {
        for (layout, restored, disabled) in [
            ("physical", true, true), ("virtual", false, false),
            ("physical", false, true), ("conflict", false, false)
        ] {
            let mut steps = vec![("return-physical", Ok(json!({
                "restored":restored, "layoutKind":layout, "bootDisabled":disabled
            })))];
            if !restored {
                steps.push(("return-physical", Ok(json!({
                    "deferred":layout != "conflict", "layoutKind":layout, "bootDisabled":disabled
                }))));
            }
            let (mut manager, root) = fixture(steps);
            manager.save_journal(&Journal { schema:1, device_instance:INSTANCE.into(),
                monitor_instance:Some(r"DISPLAY\LL_TEST\1".into()), original_layout:"{}".into(),
                applied_layout:Some("{}".into()) }).unwrap();
            assert_eq!(manager.disable().await.is_ok(), disabled);
            assert_eq!(manager.has_session_journal(), layout == "conflict");
            assert_eq!(manager.needs_physical_return(), !restored);
            fs::remove_dir_all(root).unwrap();
        }
    }
    #[tokio::test]
    async fn use_live_desktop_before_parsing_old_data_at_logon_or_on_toggle() {
        for explicit in [false, true] {
            let mut steps = vec![];
            if !explicit {
                steps.push(("status",Ok(json!({"driverManaged":true,"driverInstalled":true,"deviceEnabled":false,
                    "llDevicePresent":true,"compatibleDeviceCount":1,"recoveryPending":false,
                    "bootDisabled":true,"originalRestoreDeferred":true}))));
            }
            steps.push(("use-current-desktop",Ok(json!({"confirmed":true,"bootDisabled":true,"expectExplicit":explicit}))));
            let (mut manager, root) = fixture(steps);
            let old = b"invalid portable journal";
            fs::write(&manager.journal_path,old).unwrap();
            if explicit {
                manager.status.active = true;
                manager.lease = Some(Lease::acquire().unwrap());
                manager.note_error(&AppError::new(ErrorCode::SystemFailed,"record-mismatch"));
                assert!(manager.use_current_desktop(true).await.unwrap());
            } else {
                manager.initialize().await.unwrap();
                manager.require_available().unwrap();
            }
            assert!(!manager.has_session_journal() && !manager.status.recovery_pending);
            assert!(manager.lease.is_none() && manager.status.error.is_none() && !manager.status.device_enabled);
            assert!(!manager.needs_physical_return() && !manager.wake_retained().await.unwrap());
            let archived = fs::read_dir(&root).unwrap().next().unwrap().unwrap();
            assert!(archived.file_name().to_string_lossy().starts_with("virtual-display-session.stale-"));
            assert_eq!(fs::read(archived.path()).unwrap(),old);
            fs::remove_dir_all(root).unwrap();
        }
    }
    #[tokio::test]
    async fn no_other_output_preserves_session_and_lease() {
        let (mut manager, root) = fixture(vec![("use-current-desktop",Ok(json!({"confirmed":false})))]);
        manager.lease = Some(Lease::acquire().unwrap());
        manager.status.active = true;
        manager.save_journal(&Journal {schema:1,device_instance:INSTANCE.into(),monitor_instance:Some(r"DISPLAY\LL_TEST\1".into()),
            original_layout:"{}".into(),applied_layout:Some("{}".into())}).unwrap();
        assert!(!manager.use_current_desktop(true).await.unwrap());
        assert!(manager.has_session_journal() && manager.status.recovery_pending && manager.lease.is_some() && manager.status.active);
        fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn reboot_with_a_different_desktop_can_stop_disable_and_prepare_again() {
        let mut idle = json!({"driverManaged":true,"driverInstalled":true,"deviceEnabled":false,
            "llDevicePresent":true,"compatibleDeviceCount":1,"recoveryPending":false,
            "bootDisabled":true,"originalRestoreDeferred":true});
        let mut steps = vec![
            ("status",Ok(idle.clone())),
            ("use-current-desktop",Ok(json!({"confirmed":false}))),
            ("return-physical",Ok(json!({"layoutKind":"current","restored":false,"expectCloseOwned":false}))),
            ("return-physical",Ok(json!({"layoutKind":"current","deferred":true,"bootDisabled":true}))),
            ("status",Ok(idle.clone())),
            ("return-physical",Ok(json!({"layoutKind":"current","restored":true,"bootDisabled":true,"expectCloseOwned":true}))),
        ];
        idle["originalRestoreDeferred"] = json!(false);
        steps.extend([
            ("status",Ok(idle)), ("capture",Ok(json!({"layout":"{\"new\":true}"}))),
            ("configure-mode",Ok(json!({"width":2560,"height":1440,"refreshRate":59.94}))),
            ("enable",Ok(json!({"monitorInstance":r"DISPLAY\LL_TEST\1","bootDisabled":true}))),
            ("activate",Ok(json!({"outputName":r"\\.\DISPLAY7","layout":"{}"}))),
        ]);
        let (mut manager, root) = fixture(steps);
        manager.save_journal(&Journal {schema:1,device_instance:INSTANCE.into(),
            monitor_instance:Some(r"DISPLAY\LL_TEST\1".into()), original_layout:"{\"old\":true}".into(),
            applied_layout:Some("{}".into())}).unwrap();
        manager.initialize().await.unwrap();
        assert!(!manager.has_session_journal() && manager.needs_physical_return());
        manager.disable().await.unwrap();
        assert!(!manager.needs_physical_return() && !manager.status.device_enabled);
        manager.prepare(&options()).await.unwrap();
        assert_eq!(manager.read_journal().unwrap().unwrap().original_layout, "{\"new\":true}");
        fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn disable_with_machine_record_only_retries_capture_before_retiring_output() {
        let retained = json!({"driverManaged":true,"driverInstalled":true,"deviceEnabled":true,
            "llDevicePresent":true,"compatibleDeviceCount":1,"recoveryPending":false,
            "bootDisabled":true,"originalRestoreDeferred":true});
        let (mut manager, root) = fixture(vec![
            ("status",Ok(retained.clone())), ("return-physical",Ok(json!({"restored":false}))),
            ("status",Ok(retained)), ("return-physical",Ok(json!({"restored":true,"bootDisabled":true}))),
        ]);
        assert!(manager.disable().await.is_err());
        assert!(manager.needs_physical_return() && manager.status.device_enabled);
        manager.disable().await.unwrap();
        assert!(!manager.needs_physical_return() && !manager.status.device_enabled);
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
            ("monitor-identity-invalid", "identify-monitor", "身份或驱动已变化"),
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
