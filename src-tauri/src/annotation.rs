use crate::{
    engines::command,
    error::{AppError, ErrorCode, Result},
    model::AnnotationHostStatus,
    runtime::Runtime,
};
use serde_json::json;
use std::{path::PathBuf, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Child,
};
use zeroize::Zeroizing;

#[derive(Default)]
pub struct HostService {
    child: Option<Child>,
    configuration: Option<String>,
    output: String,
    pipe: String,
    token: Zeroizing<String>,
    attempts: AttemptGate,
    firewall_pending: bool,
    cleanup_blocked: bool,
    display_preflight: bool,
    privacy_active: bool,
    display_request: Option<PrivacyDisplayRequest>,
    pub status: AnnotationHostStatus,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PrivacyDisplayRequest {
    pub id: uuid::Uuid,
    pub turn_off: bool,
    #[serde(default)]
    pub refresh: bool,
    pub after_wake: Option<uuid::Uuid>,
}

impl HostService {
    fn update_display(&mut self, response: &serde_json::Value) {
        self.display_preflight = response["displayPreflight"] == true;
        self.privacy_active = response["privacyActive"] == true || response["privacyOff"] == true;
        self.display_request = response.get("privacyDisplayRequest")
            .and_then(|request| serde_json::from_value::<PrivacyDisplayRequest>(request.clone()).ok())
            .filter(|request| self.privacy_active && !request.id.is_nil()
                && match request.after_wake {
                    Some(wake) => request.refresh && !request.turn_off && !wake.is_nil() && wake != request.id,
                    None => !request.refresh || request.turn_off,
                });
    }
}

#[derive(Default)]
struct AttemptGate {
    failed_configuration: Option<String>,
    retry_after: Option<std::time::Instant>,
    retries: usize,
}

impl AttemptGate {
    fn enter(&mut self, configuration: &str, force: bool) -> bool {
        let changed = self.failed_configuration.as_deref() != Some(configuration);
        if !force && !changed && !self.retry_after.is_some_and(|at| std::time::Instant::now() >= at) {
            return false;
        }
        if force || changed {
            self.retries = 0;
        }
        self.retry_after = None;
        self.failed_configuration = Some(configuration.to_owned());
        true
    }
    fn retry_transient(&mut self) {
        if let Some(delay) = [3, 10, 30].get(self.retries) {
            self.retry_after = Some(std::time::Instant::now() + Duration::from_secs(*delay));
            self.retries += 1;
        }
    }
    fn reset(&mut self) {
        *self = Self::default();
    }
}

fn address_ready(address: &str) -> bool {
    let Ok(ip) = address.parse::<std::net::IpAddr>() else { return false };
    // A local bind checks address assignment without sending a packet.
    !ip.is_unspecified() && !ip.is_multicast() && std::net::UdpSocket::bind((ip, 0)).is_ok()
}

impl HostService {
    fn begin_start_attempt(&mut self, configuration: &str, force: bool) -> bool {
        if !self.attempts.enter(configuration, force) {
            return false;
        }
        // Startup cleanup can run before Windows can resolve the VPN interface.
        // A ready binding gets one fresh check, even on the very first attempt.
        // The attempt gate still suppresses repeated polls after a conflict.
        self.cleanup_blocked = false;
        true
    }

    fn begin_cleanup(&mut self, force: bool) -> bool {
        if self.cleanup_blocked && !force {
            return false;
        }
        self.cleanup_blocked = true;
        true
    }
}

fn conflict_program(response: &serde_json::Value) -> Option<&str> {
    let path = response["conflictProgram"].as_str()?;
    let bytes = path.as_bytes();
    if !bytes.first()?.is_ascii_alphabetic()
        || bytes.get(1..3)? != b":\\"
        || path.len() > 1024
        || !path.to_ascii_lowercase().ends_with(".exe")
        || path[3..].contains([':', '*', '?', '"', '<', '>', '|', '/'])
        || path.chars().any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    {
        return None;
    }
    Some(path)
}

fn firewall_error(response: &serde_json::Value) -> AppError {
    let (code, message) = match response["code"].as_str().unwrap_or_default() {
        "access-denied" => (
            ErrorCode::PermissionDenied,
            "Windows 拒绝调整标注访问规则，请以管理员权限运行。",
        ),
        "explicit-port-block" => (
            ErrorCode::PermissionDenied,
            "Windows 自定义或组织防火墙规则阻止了标注端口，请检查对应阻止规则后重试标注。",
        ),
        "policy-inbound-disabled" | "policy-local-rules-disabled" => (
            ErrorCode::PermissionDenied,
            "Windows 防火墙策略禁止本机放行标注端口，请检查组织策略后重试标注。",
        ),
        "address-not-bound" => (
            ErrorCode::NetworkFailed,
            "标注使用的网卡地址尚未就绪，请在网卡就绪后重试标注。",
        ),
        "owner-running" => (
            ErrorCode::Busy,
            "旧版 LL 组件仍在运行。请先退出旧版，再点击「重试服务」。",
        ),
        "owner-unverified" => (
            ErrorCode::SystemFailed,
            "无法确认旧版 LL 组件是否已退出，已保留原规则。请检查运行状态后重试服务。",
        ),
        "owned-rule-conflict" => (
            ErrorCode::SystemFailed,
            "同名规则的归属或设置与预期不符，已保留原规则。请核对程序路径、网卡、地址和端口后重试服务。",
        ),
        "state-conflict" | "state-invalid" => (
            ErrorCode::SystemFailed,
            "标注防火墙恢复记录或规则发生冲突，请检查现有规则后重试标注。",
        ),
        "rules-ineffective" => (
            ErrorCode::SystemFailed,
            "标注访问规则未进入 Windows 有效策略，请检查防火墙策略后重试标注。",
        ),
        _ => (
            ErrorCode::SystemFailed,
            "标注访问规则调整失败，请检查 Windows 防火墙后重试标注。",
        ),
    };
    let phase = match response["phase"].as_str().unwrap_or_default() {
        "validation" => "参数检查",
        "interfaces" => "网卡检查",
        "policy" => "策略检查",
        "migration" => "旧规则迁移",
        "recovery" | "restore" => "规则恢复",
        "port-exception" => "端口例外",
        "create-rule" => "创建规则",
        "verify-rule" => "规则验证",
        _ => "规则调整",
    };
    let mut diagnostics = Vec::new();
    if let Some(value) = response["hresult"]
        .as_i64()
        .filter(|value| i32::try_from(*value).is_ok())
    {
        diagnostics.push(format!("HRESULT {value}"));
    }
    if let Some(value) = response["nativeErrorCode"]
        .as_u64()
        .filter(|value| u32::try_from(*value).is_ok())
    {
        diagnostics.push(format!("Windows {value}"));
    }
    let detail = if diagnostics.is_empty() {
        phase.into()
    } else {
        format!("{phase}，{}", diagnostics.join("，"))
    };
    let mut text = format!("{message}（{detail}）");
    if matches!(response["code"].as_str(), Some("owned-rule-conflict" | "owner-running" | "owner-unverified")) {
        text.push_str("\n入站规则 LLRemote-Annotation-TCP");
        if let Some(path) = conflict_program(response) {
            text.push_str(&format!("\n关联程序 {path}"));
        }
    }
    let mut error = AppError::new(code, text);
    if response["code"] == "owned-rule-conflict"
        && matches!(response["phase"].as_str(), Some("restore" | "recovery"))
        && response["interfaceUnresolved"] == true
    {
        error.retryable = true;
    }
    error
}

fn capture_start_error(line: &str) -> Option<AppError> {
    let value = line.strip_prefix("LLREMOTE_ANNOTATION_ERROR_CAPTURE:")?;
    let message = value
        .parse::<u32>()
        .ok()
        .map(|code| {
            format!("Windows 未能恢复标注窗口的正常采集状态（错误 {code}），请检查图形驱动。")
        })
        .unwrap_or_else(|| "Windows 未能恢复标注窗口的正常采集状态，请检查图形驱动。".into());
    Some(AppError::new(ErrorCode::SystemFailed, message))
}

impl Runtime {
    async fn annotation_firewall(
        &self,
        action: &str,
        program: &std::path::Path,
        address: Option<&str>,
        port: u16,
    ) -> Result<()> {
        let script = self
            .engines
            .paths
            .root
            .join("component-tools/ConfigureAnnotation.ps1");
        let mut process = command(
            std::path::Path::new("powershell.exe"),
            &self.engines.paths.root,
        );
        process
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(script)
            .args(["-Action", action, "-Program"])
            .arg(program)
            .args(["-Port", &port.to_string(), "-StateFile"])
            .arg(self.store()?.root.join("annotation-firewall.json"));
        if let Some(address) = address {
            process.args(["-LocalAddress", address]);
        }
        let output =
            tokio::time::timeout(Duration::from_secs(40), process.kill_on_drop(true).output())
                .await
                .map_err(|_| AppError::new(ErrorCode::Timeout, "隐私屏与标注访问规则调整超时。"))??;
        let response: serde_json::Value =
            serde_json::from_slice(&output.stdout).unwrap_or_default();
        if output.status.success() && response["ok"] == true {
            if response["replacedRule"] == true {
                tracing::info!("Privacy channel replaced a verified stale firewall rule");
            }
            return Ok(());
        }
        let error = firewall_error(&response);
        tracing::warn!(action, detail = %error.message.lines().next().unwrap_or_default(), "Privacy channel access rule failure");
        Err(error)
    }

    async fn stop_annotation_inner(&self, service: &mut HostService, force: bool) -> Result<bool> {
        if let Some(child) = service.child.as_mut() {
            if child.try_wait()?.is_none() {
                if let Some(pid) = child.id() {
                    let _ = self
                        .moonlight
                        .ipc(&service.pipe, &service.token, "disconnect", json!({}), pid)
                        .await;
                }
                match tokio::time::timeout(Duration::from_secs(3), child.wait()).await {
                    Ok(result) => {
                        result?;
                    }
                    Err(_) => child.kill().await?,
                }
            }
        }
        service.child = None;
        service.output.clear();
        service.display_preflight = false;
        service.privacy_active = false;
        service.display_request = None;
        service.status.ready = false;
        if service.firewall_pending {
            if !service.begin_cleanup(force) {
                return Ok(false);
            }
            let program = self
                .engines
                .paths
                .executable(&self.engines.paths.manifest.moonlight)?;
            self.annotation_firewall(
                "remove",
                &program,
                None,
                service.status.port.unwrap_or(48020),
            )
            .await?;
            service.firewall_pending = false;
            service.cleanup_blocked = false;
        }
        service.configuration = None;
        Ok(true)
    }

    pub async fn stop_annotation_host(&self) -> Result<()> {
        let mut service = self.annotation_host.lock().await;
        service.attempts.reset();
        // Nothing was started or changed: do not touch system firewall rules.
        if service.child.is_none() && service.configuration.is_none() && !service.firewall_pending {
            service.status = AnnotationHostStatus::default();
            return Ok(());
        }
        let result = self.stop_annotation_inner(&mut service, true).await;
        if let Err(error) = result {
            service.status.error = Some(error.message.clone());
            if service.child.is_some() {
                return Err(error);
            }
            // Retain the lease for explicit retry/next launch. Optional cleanup
            // must not block Sunshine/NAT teardown or repeat every polling tick.
            tracing::warn!(code = ?error.code, "Annotation helper stopped; firewall cleanup pending");
        } else {
            service.status = AnnotationHostStatus::default();
        }
        Ok(())
    }

    pub async fn recover_annotation_firewall(&self) {
        // Startup recovery and a user opening acceptance must not mutate the
        // same journal/rules concurrently.
        let mut service = self.annotation_host.lock().await;
        if service.child.is_some() {
            // Acceptance may have finished before the startup task acquired
            // this lock; its live lease belongs to the current helper.
            return;
        }
        if let Ok(program) = self
            .engines
            .paths
            .executable(&self.engines.paths.manifest.moonlight)
        {
            match self.annotation_firewall("remove", &program, None, 48020).await {
                Ok(()) => {
                    service.firewall_pending = false;
                    service.cleanup_blocked = false;
                }
                Err(error) => {
                    service.status.error = Some(if error.retryable
                        && self.store().is_ok_and(|s| s.preferences.accept_control)
                    {
                        "上次的访问规则尚未恢复，网卡就绪后将自动重试。".into()
                    } else {
                        error.message
                    });
                    service.firewall_pending = true;
                    service.cleanup_blocked = true;
                }
            }
        }
    }

    pub async fn sync_annotation_host(&self) {
        self.update_annotation_host(false).await;
    }

    pub async fn renew_control_lease(&self, active_stream: bool) -> bool {
        let Ok(mut service) = self.annotation_host.try_lock() else { return false };
        if let Some(pid) = service.child.as_ref().and_then(Child::id) {
            let response = self.moonlight.ipc(
                &service.pipe, &service.token, "privacyLease",
                {
                    let (clipboard, files) = self.store().map(|s| {
                        (s.preferences.accept_clipboard, s.preferences.accept_file_transfer)
                    }).unwrap_or_default();
                    // Renew the 5 s input lease even while the display lock is
                    // held for driver startup or a slow monitor wake.
                    let virtual_active = self.virtual_display.try_lock().ok().map(|d| d.status.active);
                    json!({ "active": active_stream, "clipboard": clipboard, "files": files, "virtualActive": virtual_active })
                }, pid,
            ).await;
            if let Ok(response) = response {
                service.update_display(&response);
                // Only a single authenticated controller may opt out of LL's
                // extra endpoint mute. Legacy peers keep the previous default.
                return active_stream && response["hostAudio"] == true;
            } else {
                service.display_preflight = false;
                service.display_request = None;
            }
        }
        false
    }

    pub(super) async fn display_preflight_state(&self) -> (bool, bool) {
        let service = self.annotation_host.lock().await;
        (service.display_preflight, service.privacy_active)
    }

    pub(crate) async fn privacy_display_request(&self) -> Option<PrivacyDisplayRequest> {
        self.annotation_host.lock().await.display_request.clone()
    }

    pub(crate) async fn privacy_request_current(&self, request: &PrivacyDisplayRequest) -> bool {
        if self.exiting.load(std::sync::atomic::Ordering::SeqCst)
            || self.sunshine.incoming_control().await.count != 1 { return false; }
        let mut service = self.annotation_host.lock().await;
        if service.display_request.as_ref() != Some(request) { return false; }
        let Some(pid) = service.child.as_ref().and_then(Child::id) else { return false };
        let Ok(response) = self.moonlight.ipc(
            &service.pipe, &service.token, "status", json!({}), pid,
        ).await else { return false };
        service.update_display(&response);
        service.display_request.as_ref() == Some(request)
    }

    pub(crate) async fn finish_privacy_display(&self, request: &PrivacyDisplayRequest,
        result: &Result<Option<(String, String)>>) {
        let mut service = self.annotation_host.lock().await;
        if service.display_request.as_ref() != Some(request) { return; }
        let Some(pid) = service.child.as_ref().and_then(Child::id) else { return };
        let (output, monitor) = result.as_ref().ok().and_then(Option::as_ref)
            .map(|(name,id)| (name.as_str(), id.as_str())).unwrap_or_default();
        let encoder_failed = result.as_ref().is_err_and(|error| error.code == ErrorCode::StreamFailed);
        if let Ok(response) = self.moonlight.ipc(
            &service.pipe, &service.token, "privacyDisplayResult",
            json!({"id":request.id, "output":output, "monitor":monitor, "success":result.is_ok(),
                "encoderFailed":encoder_failed}), pid,
        ).await {
            service.update_display(&response);
        }
    }

    pub(super) async fn finish_display_preflight(&self) {
        let mut service = self.annotation_host.lock().await;
        if !service.display_preflight { return; }
        service.display_preflight = false;
        if let Some(pid) = service.child.as_ref().and_then(Child::id) {
            let _ = self.moonlight.ipc(
                &service.pipe, &service.token, "displayPrepared", json!({}), pid,
            ).await;
        }
    }

    pub async fn retry_annotation_host(&self) {
        self.update_annotation_host(true).await;
    }

    async fn update_annotation_host(&self, force: bool) {
        let mut service = self.annotation_host.lock().await;
        let previous = service.status.clone();
        let result = self.sync_annotation_inner(&mut service, force).await;
        if let Err(error) = result {
            if previous.error.as_deref() != Some(&error.message) || force {
                tracing::warn!(code = ?error.code, "Privacy channel host operation failed");
            }
            service.status.error = Some(error.message);
        }
        if previous.ready != service.status.ready || previous.error != service.status.error
            || previous.address != service.status.address || previous.port != service.status.port || force {
            tracing::info!(listening = service.status.ready, address = ?service.status.address,
                port = ?service.status.port, failed = service.status.error.is_some(), "Privacy channel host status");
        }
    }

    async fn sync_annotation_inner(&self, service: &mut HostService, force: bool) -> Result<()> {
        let account = self.nat.cached_account().await;
        let direct = self.annotation_direct_address().await;
        let requested = self.store()?.preferences.accept_control;
        let accepting = requested
            && account.authenticated
            && account.server_running;
        let address = direct.or_else(|| accepting.then_some(account.local_vpn_address).flatten());
        let exiting = self.exiting.load(std::sync::atomic::Ordering::SeqCst);
        let waiting = if exiting || (!requested && address.is_none()) {
            None
        } else if address.is_none() {
            Some("等待皎月连提供本机组网地址。")
        } else if !self.sunshine.running().await {
            Some("等待 Sunshine 启动。")
        } else if !address_ready(address.as_deref().unwrap()) {
            Some("等待 Windows 网卡地址就绪，将自动重试。")
        } else { None };
        if exiting || waiting.is_some() || address.is_none() {
            service.attempts.reset();
            if self.stop_annotation_inner(service, force).await? {
                service.status = AnnotationHostStatus {
                    error: waiting.map(String::from),
                    ..Default::default()
                };
            }
            return Ok(());
        }
        let address = address.unwrap();
        let (state, certificate, key, output, port) = self.sunshine.annotation_parameters()?;
        let display_preflight = self.store()?.preferences.virtual_display && !self.sunshine.external;
        let generation = |path: &std::path::Path| {
            std::fs::metadata(path)
                .ok()
                .and_then(|metadata| metadata.modified().ok())
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_nanos())
                .unwrap_or_default()
        };
        let configuration = format!(
            "{address}:{port}:{display_preflight}:{}:{}:{}:{}",
            state.display(),
            certificate.display(),
            generation(&certificate),
            generation(&key)
        );
        if service.status.ready
            && service.configuration.as_ref() == Some(&configuration)
            && service
                .child
                .as_mut()
                .is_some_and(|child| child.try_wait().ok() == Some(None))
        {
            if force {
                let program = self.engines.paths.executable(&self.engines.paths.manifest.moonlight)?;
                self.annotation_firewall("apply", &program, Some(&address), port).await?;
                service.status.error = None;
                tracing::info!(port, "Privacy channel access rules refreshed");
            }
            if service.output == output { return Ok(()); }
            if let Some(pid) = service.child.as_ref().and_then(Child::id) {
                if self.moonlight.ipc(&service.pipe, &service.token, "annotationOutput",
                    json!({"output": output}), pid).await.is_ok() {
                    service.output = output;
                    return Ok(());
                }
            }
        }
        let attempt_key = format!("{configuration}:{}", generation(&state));
        if !service.begin_start_attempt(&attempt_key, force) {
            return Ok(());
        }
        match self.stop_annotation_inner(service, force).await {
            Ok(true) => {}
            Ok(false) => return Ok(()),
            Err(error) => {
                if service.firewall_pending && error.retryable {
                    service.attempts.retry_transient();
                }
                return Err(error);
            }
        }
        service.status.address = Some(address.clone());
        service.status.port = Some(port);
        tracing::info!(address = %address, port, "Privacy channel starting listener");
        let executable = self
            .engines
            .paths
            .executable(&self.engines.paths.manifest.moonlight)?;
        let data: PathBuf = self.store()?.root.join("engines/Moonlight/annotation-host");
        std::fs::create_dir_all(&data)?;
        let id = uuid::Uuid::new_v4();
        let pipe = format!("LLRemote-Annotation-{id}");
        let token = Zeroizing::new(format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        ));
        let mut process = command(&executable, executable.parent().unwrap());
        process
            .current_dir(executable.parent().unwrap())
            .arg("--ll-annotation-host")
            .env("LLREMOTE_ANNOTATION_HOST", "1")
            .env("LLREMOTE_ANNOTATION_STATE", state)
            .env("LLREMOTE_ANNOTATION_CERT", certificate)
            .env("LLREMOTE_ANNOTATION_KEY", key)
            .env("LLREMOTE_ANNOTATION_BIND", &address)
            .env("LLREMOTE_ANNOTATION_PORT", port.to_string())
            .env("LLREMOTE_ANNOTATION_OUTPUT", &output)
            .env("LLREMOTE_DISPLAY_PREFLIGHT", if display_preflight { "1" } else { "0" })
            .env("LLREMOTE_PRIVACY_WALLPAPERS", self.engines.paths.root.join("component-tools/privacy-wallpapers"))
            .env("LLREMOTE_ANNOTATION_PARENT", std::process::id().to_string())
            .env("LLREMOTE_PIPE_NAME", &pipe)
            .env("LLREMOTE_SESSION_TOKEN", token.as_str())
            .env("LLREMOTE_MOONLIGHT_DATA_DIR", data)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let mut child = process.spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| AppError::new(ErrorCode::SystemFailed, "标注服务没有提供就绪信号。"))?;
        let mut reader = BufReader::new(stdout).lines();
        let readiness = tokio::time::timeout(Duration::from_secs(8), async {
            while let Some(line) = reader.next_line().await? {
                if line == "LLREMOTE_ANNOTATION_READY" {
                    return Ok(());
                }
                if line.starts_with("LLREMOTE_ANNOTATION_ERROR_") {
                    if line == "LLREMOTE_ANNOTATION_ERROR_BIND" {
                        service.attempts.retry_transient();
                        tracing::warn!(port, "Privacy channel bind failed");
                        return Err(AppError::new(ErrorCode::SystemFailed,
                            format!("无法监听 {address} 的 TCP {port}，请检查网卡或端口占用。")));
                    }
                    if let Some(error) = capture_start_error(&line) { return Err(error); }
                    return Err(AppError::new(
                        ErrorCode::SystemFailed,
                        match line.as_str() {
                            "LLREMOTE_ANNOTATION_ERROR_DISPLAY" => {
                                "标注显示器与 Sunshine 采集设置不匹配，请核对采集显示器。"
                            }
                            "LLREMOTE_ANNOTATION_ERROR_CAPTURE" => {
                                "Windows 未能排除标注层的画面采集，标注服务未启动。"
                            }
                            "LLREMOTE_ANNOTATION_ERROR_TLS" => {
                                "标注无法读取有效的 Sunshine 配对与证书，请先完成 Sunshine 设置。"
                            }
                            _ => "标注服务未能启动，请检查地址、端口及配对设置。",
                        },
                    ));
                }
                if let Some(code) = line.strip_prefix("LLREMOTE_ANNOTATION_CAPTURE_FALLBACK:").and_then(|code| code.parse::<u32>().ok()) {
                    tracing::warn!(win32_code = code, "Annotation uses captured host pixels because display exclusion is unavailable");
                }
            }
            Err(AppError::new(
                ErrorCode::SystemFailed,
                "标注服务在就绪前退出。",
            ))
        })
        .await
        .map_err(|_| AppError::new(ErrorCode::Timeout, "标注服务启动超时。"))?;
        readiness?;
        service.pipe = pipe;
        service.token = token;
        service.child = Some(child);
        service.configuration = Some(configuration);
        service.output = output;
        service.status = AnnotationHostStatus {
            ready: false,
            address: Some(address.clone()),
            port: Some(port),
            error: service.status.error.clone(),
        };
        service.firewall_pending = true;
        tracing::info!(port, "Privacy channel checking access rules");
        if let Err(error) = self
            .annotation_firewall("apply", &executable, Some(&address), port)
            .await
        {
            if let Err(cleanup) = self.stop_annotation_inner(service, true).await {
                tracing::warn!(code = ?cleanup.code, "Annotation firewall rollback pending");
                if error.message == cleanup.message {
                    return Err(error);
                }
                return Err(AppError::new(
                    error.code,
                    format!("{}；{}", error.message, cleanup.message),
                ));
            }
            if error.retryable {
                service.attempts.retry_transient();
            }
            return Err(error);
        }
        // Accept fixed diagnostic codes only. Never forward raw native output.
        tokio::spawn(async move {
            while let Ok(Some(line)) = reader.next_line().await {
                if let Some(stage) = line.strip_prefix("LLREMOTE_CHANNEL_") {
                    match stage {
                        "TCP" | "TLS" | "READY" | "CLOSED" => tracing::info!(stage, "Privacy channel"),
                        "FULL" | "TLS_FAILED" | "STATE" | "NO_CERT" | "PAIRING" | "HOST" | "INACTIVE" =>
                            tracing::warn!(stage, "Privacy channel"),
                        _ => (),
                    }
                }
            }
        });
        service.status = AnnotationHostStatus {
            ready: true,
            address: Some(address),
            port: Some(port),
            error: None,
        };
        service.attempts.reset();
        Ok(())
    }
}

#[cfg(test)]
mod capture_tests {
    use super::*;
    #[test]
    fn only_live_typed_privacy_requests_can_survive_a_lease_update() {
        let mut service = HostService::default();
        let id = uuid::Uuid::new_v4();
        let request = json!({"id":id, "turnOff":true});
        service.update_display(&json!({"privacyActive":true,"privacyDisplayRequest":request}));
        assert_eq!(service.display_request, Some(PrivacyDisplayRequest { id, turn_off:true, refresh:false, after_wake:None }));
        service.update_display(&json!({"privacyActive":true,"privacyDisplayRequest":{"id":id,"turnOff":true,"refresh":true}}));
        assert_eq!(service.display_request, Some(PrivacyDisplayRequest { id, turn_off:true, refresh:true, after_wake:None }));
        service.update_display(&json!({"privacyActive":true,"privacyDisplayRequest":{"id":id,"turnOff":false}}));
        assert_eq!(service.display_request, Some(PrivacyDisplayRequest { id, turn_off:false, refresh:false, after_wake:None }));
        let wake = uuid::Uuid::new_v4();
        service.update_display(&json!({"privacyActive":true,"privacyDisplayRequest":{"id":id,"turnOff":false,"refresh":true,"afterWake":wake}}));
        assert_eq!(service.display_request, Some(PrivacyDisplayRequest { id, turn_off:false, refresh:true, after_wake:Some(wake) }));
        service.update_display(&json!({"privacyActive":false,"privacyDisplayRequest":request}));
        assert!(!service.privacy_active && service.display_request.is_none());
        for invalid in [json!({"id":"unknown","turnOff":true}), json!({"id":id,"turnOff":"yes"}),
            json!({"id":id,"turnOff":false,"refresh":true,"afterWake":id}),
            json!({"id":id,"turnOff":true,"refresh":true,"afterWake":wake}),
            json!({"id":id,"turnOff":false,"afterWake":wake}),
            json!({"id":id,"turnOff":false,"refresh":true}), json!({"id":id,"turnOff":true,"refresh":1}),
            json!({"id":uuid::Uuid::nil(),"turnOff":false}), json!({})] {
            service.update_display(&json!({"privacyActive":true,"privacyDisplayRequest":invalid}));
            assert!(service.privacy_active && service.display_request.is_none());
        }
        service.update_display(&json!({"displayPreflight":true}));
        assert!(service.display_preflight && !service.privacy_active && service.display_request.is_none());
    }
    #[test]
    fn only_transient_failures_retry_and_backoff_is_bounded() {
        let mut gate = AttemptGate::default();
        assert!(gate.enter("a", false));
        for _ in 0..3 {
            gate.retry_transient();
            assert!(!gate.enter("a", false));
            assert!(gate.retry_after.is_some());
            gate.retry_after = Some(std::time::Instant::now());
            assert!(gate.enter("a", false));
        }
        gate.retry_transient();
        assert!(!gate.enter("a", false));
        assert!(gate.enter("a", true));
        assert_eq!(gate.retries, 0);
        assert!(address_ready("127.0.0.1"));
        assert!(!address_ready("0.0.0.0"));
        assert!(!address_ready("invalid"));
    }
    #[test]
    fn first_ready_binding_rechecks_startup_cleanup_without_polling_a_conflict() {
        let mut service = HostService {
            firewall_pending: true,
            cleanup_blocked: true,
            ..Default::default()
        };
        for _ in 0..3 {
            service.attempts.reset();
            assert!(!service.begin_cleanup(false));
        }
        assert!(service.begin_start_attempt("address:port:cert", false));
        assert!(service.begin_cleanup(false));
        for _ in 0..12 {
            assert!(!service.begin_start_attempt("address:port:cert", false));
            assert!(!service.begin_cleanup(false));
        }
        assert!(service.firewall_pending);
        assert!(service.begin_start_attempt("another-address:port:cert", false));
        assert!(service.begin_cleanup(false));
        assert!(service.begin_start_attempt("another-address:port:cert", true));
        assert!(service.begin_cleanup(true));
    }

    #[test]
    fn unresolved_interface_can_retry_cleanup_after_binding_with_a_limit() {
        let mut response = json!({"code":"owned-rule-conflict","phase":"restore"});
        assert!(!firewall_error(&response).retryable);
        response["interfaceUnresolved"] = json!(true);
        assert!(firewall_error(&response).retryable);
        response["phase"] = json!("verify-rule");
        assert!(!firewall_error(&response).retryable);
        response["phase"] = json!("recovery");
        assert!(firewall_error(&response).retryable);
        response["code"] = json!("owner-running");
        assert!(!firewall_error(&response).retryable);

        let mut service = HostService::default();
        for _ in 0..3 {
            assert!(service.begin_start_attempt("host", false));
            assert!(service.begin_cleanup(false));
            service.attempts.retry_transient();
            assert!(!service.begin_start_attempt("host", false));
            assert!(service.attempts.retry_after.is_some());
            service.attempts.retry_after = Some(std::time::Instant::now());
        }
        assert!(service.begin_start_attempt("host", false));
        assert!(service.begin_cleanup(false));
        service.attempts.retry_transient();
        assert!(!service.begin_start_attempt("host", false));
        assert!(!service.begin_cleanup(false));
    }

    #[test]
    fn failed_cleanup_waits_for_explicit_retry_and_keeps_the_error() {
        let mut service = HostService::default();
        service.firewall_pending = true;
        service.status.error = Some("规则恢复失败".into());
        assert!(service.begin_cleanup(false));
        for _ in 0..12 {
            assert!(!service.begin_cleanup(false));
        }
        assert_eq!(service.status.error.as_deref(), Some("规则恢复失败"));
        assert!(service.begin_cleanup(true));
        assert!(service.firewall_pending);
    }
    #[test]
    fn failed_attempts_wait_for_retry_change_or_acceptance_cycle() {
        let mut gate = AttemptGate::default();
        assert!(gate.enter("address:port:cert", false));
        for _ in 0..12 {
            assert!(!gate.enter("address:port:cert", false));
        }
        assert!(gate.enter("address:port:cert", true));
        assert!(!gate.enter("address:port:cert", false));
        assert!(gate.enter("new-address:port:cert", false));
        gate.reset(); // success or acceptance stopped
        assert!(gate.enter("new-address:port:cert", false));
    }

    #[test]
    fn firewall_conflict_shows_only_checked_executable_paths() {
        let path = r"D:\旧版 LL\engines\Moonlight\Moonlight.exe";
        let mut response = json!({"code":"owner-running","phase":"migration","conflictProgram":path});
        let error = firewall_error(&response);
        assert_eq!(error.code, ErrorCode::Busy);
        assert!(error.message.contains(path));
        assert!(error.message.contains("旧规则迁移"));
        assert!(error.message.contains("LLRemote-Annotation-TCP"));
        assert!(!error.message.lines().next().unwrap().contains(path));
        response["code"] = json!("owned-rule-conflict");
        assert!(firewall_error(&response).message.contains(path));
        response["code"] = json!("owner-unverified");
        assert!(firewall_error(&response).message.contains("无法确认"));
        for bad in ["", "private-secret", "C:\\test\nprivate.exe", "C:\\file.exe:private.exe"] {
            response["conflictProgram"] = json!(bad);
            assert!(!firewall_error(&response).message.contains("关联程序"));
        }
    }

    #[test]
    fn firewall_diagnostics_are_localized_and_do_not_forward_private_text() {
        assert!(firewall_error(&json!({"code":"address-not-bound"})).retryable);
        assert!(!firewall_error(&json!({"code":"explicit-port-block"})).retryable);
        let denied = firewall_error(
            &json!({"code":"access-denied","phase":"create-rule","hresult":-2147024891i64,"nativeErrorCode":5}),
        );
        assert_eq!(denied.code, ErrorCode::PermissionDenied);
        assert!(denied.message.contains("创建规则"));
        assert!(denied.message.contains("HRESULT -2147024891"));
        assert!(denied.message.contains("Windows 5"));
        let unknown = firewall_error(
            &json!({"code":"private-secret","phase":"C:/private-path","hresult":"private-secret","stderr":"private-secret"}),
        );
        assert_eq!(unknown.code, ErrorCode::SystemFailed);
        assert!(!unknown.message.contains("private"));
        let policy = firewall_error(&json!({"code":"explicit-port-block","phase":"policy"}));
        assert!(policy.message.contains("自定义或组织"));
    }
    #[test]
    fn capture_errors_keep_numeric_codes_without_forwarding_native_text() {
        assert!(capture_start_error("LLREMOTE_ANNOTATION_ERROR_CAPTURE:87")
            .unwrap()
            .message
            .contains("错误 87"));
        let invalid =
            capture_start_error("LLREMOTE_ANNOTATION_ERROR_CAPTURE:private-path-or-secret")
                .unwrap();
        assert!(!invalid.message.contains("private-path-or-secret"));
        assert!(capture_start_error("LLREMOTE_ANNOTATION_CAPTURE_FALLBACK:87").is_none());
    }
}
