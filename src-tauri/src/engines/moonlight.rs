use crate::{
    engines::{command, EnginePaths},
    error::{AppError, ErrorCode, Result},
    model::{valid_audio_device, AudioOutputs, Metrics, PublishedApp, StreamPreferences},
    shortcuts::{ShortcutAction, Shortcuts},
};
use serde_json::{json, Value};
use std::{
    borrow::Cow,
    process::Stdio,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Child,
};
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

pub fn stream_args(
    address: &str,
    app: &str,
    preferences: &StreamPreferences,
) -> Result<Vec<String>> {
    super::sunshine::validate_address(address)?;
    preferences.validate()?;
    if app.is_empty() || app.chars().count() > 256 || app.contains(['\0', '\r', '\n']) {
        return Err(AppError::new(ErrorCode::InvalidInput, "远程应用名称无效。"));
    }
    let codec = match preferences.codec.as_str() {
        "h264" => "H.264",
        "hevc" => "HEVC",
        "av1" => "AV1",
        _ => "auto",
    };
    Ok(vec![
        "stream".into(),
        address.into(),
        app.into(),
        "--no-quit-after".into(),
        "--resolution".into(),
        format!("{}x{}", preferences.width, preferences.height),
        "--fps".into(),
        preferences.fps.to_string(),
        "--bitrate".into(),
        preferences.bitrate_kbps.to_string(),
        "--display-mode".into(),
        preferences.window_mode.clone(),
        "--video-codec".into(),
        codec.into(),
        "--audio-config".into(),
        preferences.audio_config.clone(),
        "--capture-system-keys".into(),
        preferences.capture_keys.clone(),
        if preferences.mouse_mode == "office" {
            "--absolute-mouse"
        } else {
            "--no-absolute-mouse"
        }
        .into(),
        if preferences.host_audio {
            "--audio-on-host"
        } else {
            "--no-audio-on-host"
        }
        .into(),
        if preferences.gamepad {
            "--background-gamepad"
        } else {
            "--no-background-gamepad"
        }
        .into(),
        "--no-mute-on-focus-loss".into(),
        if preferences.vsync { "--vsync" } else { "--no-vsync" }.into(),
    ])
}

fn annotation_endpoint(address: &str) -> Result<Value> {
    let (host, port) = super::sunshine::validate_address(address)?;
    // URL parsing preserves brackets for an IPv6 host; QSslSocket expects the
    // host without them. Keep the validated LL route even if Moonlight finds LAN.
    let host = host
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(&host);
    Ok(json!({"address": host, "httpPort": port}))
}

pub enum AppList {
    Paired(Vec<PublishedApp>),
    NeedsPairing,
}

fn parse_audio_outputs(bytes: &[u8]) -> Result<Vec<String>> {
    let mut devices: Vec<String> = serde_json::from_slice(bytes)
        .map_err(|_| AppError::new(ErrorCode::StreamFailed, "无法读取 Moonlight 音频设备列表。"))?;
    let mut seen = std::collections::HashSet::new();
    devices.retain(|name| !name.trim().is_empty() && valid_audio_device(name) && seen.insert(name.clone()));
    Ok(devices)
}

fn decode_cli_output(bytes: &[u8]) -> Cow<'_, str> {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Cow::Borrowed(text);
    }
    // Qt's qPrintable uses the Windows ANSI code page for localized CLI text.
    #[cfg(windows)]
    if let Some(text) = crate::platform::decode_system_ansi(bytes) {
        return Cow::Owned(text);
    }
    String::from_utf8_lossy(bytes)
}

pub struct StreamProcess {
    pub child: Child,
    pub verified: Arc<AtomicBool>,
    pub shortcut_events: tokio::sync::mpsc::Receiver<ShortcutAction>,
}
#[derive(Clone)]
pub struct MoonlightAdapter {
    pub paths: EnginePaths,
    data_directory: Option<std::path::PathBuf>,
}
impl MoonlightAdapter {
    fn settings_path(&self) -> Option<std::path::PathBuf> {
        let base = self.data_directory.clone().or_else(|| {
            let base = self.paths.root.join("engines/Moonlight");
            base.join("portable.dat").exists().then_some(base)
        });
        base.map(|base| base.join("Moonlight Game Streaming Project/Moonlight.ini"))
    }
    pub fn read_preferences(&self, base: &StreamPreferences) -> Result<Option<StreamPreferences>> {
        super::moonlight_preferences::read(self.settings_path().as_deref(), base)
    }
    pub fn write_preferences(&self, preferences: &StreamPreferences) -> Result<()> {
        super::moonlight_preferences::write(self.settings_path().as_deref(), preferences)
    }
    pub fn new(paths: EnginePaths, data_directory: Option<std::path::PathBuf>) -> Self {
        Self {
            paths,
            data_directory,
        }
    }
    async fn cli(
        &self,
        args: &[String],
        host_uuid: Option<&str>,
        cancel: &CancellationToken,
        limit: Duration,
    ) -> Result<std::process::Output> {
        let executable = self.paths.executable(&self.paths.manifest.moonlight)?;
        let mut process = command(&executable, executable.parent().unwrap());
        process.env("LLREMOTE_EXACT_ADDRESS", "1");
        process.env("LLREMOTE_TARGET_UUID", host_uuid.unwrap_or_default());
        if let Some(directory) = &self.data_directory {
            std::fs::create_dir_all(directory)?;
            process.env("LLREMOTE_MOONLIGHT_DATA_DIR", directory);
        }
        if args.first().is_some_and(|arg| arg == "pair") {
            process.env("LLREMOTE_HEADLESS_PAIR", "1");
        }
        process
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        tokio::select! { _ = cancel.cancelled() => Err(AppError::new(ErrorCode::Canceled, "连接已取消。")), value = tokio::time::timeout(limit, process.output()) => value.map_err(|_| AppError::new(ErrorCode::Timeout, "Moonlight 响应超时。"))?.map_err(|_| AppError::new(ErrorCode::StreamFailed, "Moonlight 无法启动，请检查随包依赖。")) }
    }
    pub async fn audio_outputs(&self) -> Result<AudioOutputs> {
        let executable = self.paths.executable(&self.paths.manifest.moonlight)?;
        let mut process = command(&executable, executable.parent().unwrap());
        process.arg("--ll-audio-outputs").kill_on_drop(true);
        let output = tokio::time::timeout(Duration::from_secs(5), process.output())
            .await
            .map_err(|_| AppError::new(ErrorCode::Timeout, "读取本机输出设备超时，请刷新重试。"))??;
        if !output.status.success() {
            return Err(AppError::new(ErrorCode::StreamFailed, "Moonlight 无法读取本机输出设备。"));
        }
        let devices = parse_audio_outputs(&output.stdout)?;
        let default_device = tokio::task::spawn_blocking(crate::platform::default_audio_output)
            .await.unwrap_or_default();
        Ok(AudioOutputs { default_device, devices })
    }
    pub async fn list_apps(
        &self,
        address: &str,
        host_uuid: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<AppList> {
        super::sunshine::validate_address(address)?;
        let output = self
            .cli(
                &["list".into(), address.into()],
                host_uuid,
                cancel,
                Duration::from_secs(35),
            )
            .await?;
        if output.stdout.len() > 1024 * 1024 || output.stderr.len() > 1024 * 1024 {
            return Err(AppError::new(
                ErrorCode::StreamFailed,
                "Moonlight 返回的应用列表过大。",
            ));
        }
        if output.status.success() {
            let apps = decode_cli_output(&output.stdout)
                .lines()
                .filter(|line| !line.trim().is_empty())
                .enumerate()
                .map(|(index, name)| PublishedApp {
                    id: index.to_string(),
                    name: name.trim().into(),
                })
                .collect();
            Ok(AppList::Paired(apps))
        } else {
            let error = Zeroizing::new(decode_cli_output(&output.stderr).to_lowercase());
            if error.contains("not been paired")
                || error.contains("未配对")
                || error.contains("尚未配对")
            {
                Ok(AppList::NeedsPairing)
            } else {
                let (reason, code, message) = if error.contains("server certificate mismatch")
                    || error.contains("tls initialization failed")
                    || error.contains("ssl handshake failed")
                {
                    ("tls", ErrorCode::StreamFailed, "Moonlight 无法建立受信任的 Sunshine 加密连接。请核对被控端是否更换了 Sunshine 证书或安装目录。")
                } else if error.contains("failed to connect to ")
                    || error.contains("request timed out")
                {
                    (
                        "timeout",
                        ErrorCode::Timeout,
                        "Moonlight 等待对方 Sunshine 响应超时，请检查被控端 Sunshine 和组网连接。",
                    )
                } else if error.contains("connection refused") {
                    (
                        "refused",
                        ErrorCode::NetworkFailed,
                        "对方拒绝了 Moonlight 的连接，请检查被控端 Sunshine 是否仍在运行。",
                    )
                } else if error.contains("invalid applist xml") || error.contains("malformed xml") {
                    (
                        "invalid_response",
                        ErrorCode::StreamFailed,
                        "Sunshine 返回的应用列表格式无效，请检查被控端的 Sunshine 日志。",
                    )
                } else {
                    (
                        "unknown",
                        ErrorCode::StreamFailed,
                        "Moonlight 无法读取远程应用，请检查主机与配对状态。",
                    )
                };
                tracing::warn!(reason, exit_code = ?output.status.code(), "Moonlight could not list remote applications");
                Err(AppError::new(code, message))
            }
        }
    }
    pub async fn apps_after_pairing(
        &self,
        address: &str,
        host_uuid: &str,
        cancel: &CancellationToken,
    ) -> Result<Vec<PublishedApp>> {
        let first = self.list_apps(address, Some(host_uuid), cancel).await;
        match first {
            Ok(AppList::Paired(apps)) => return Ok(apps),
            Err(error) if error.code != ErrorCode::NetworkFailed => return Err(error),
            _ => {}
        }
        tokio::select! {
            _ = cancel.cancelled() => return Err(AppError::new(ErrorCode::Canceled, "连接已取消。")),
            _ = tokio::time::sleep(Duration::from_millis(750)) => {}
        }
        match self.list_apps(address, Some(host_uuid), cancel).await? {
            AppList::Paired(apps) => Ok(apps),
            AppList::NeedsPairing => Err(AppError::new(
                ErrorCode::PairingFailed,
                "已提交 PIN，但 Sunshine 仍未授权此电脑。请检查被控端的 Sunshine 已配对设备。",
            )),
        }
    }
    pub async fn pair(
        &self,
        address: &str,
        host_uuid: Option<&str>,
        pin: &str,
        cancel: &CancellationToken,
    ) -> Result<()> {
        super::sunshine::validate_address(address)?;
        if pin.len() != 4 || !pin.bytes().all(|b| b.is_ascii_digit()) {
            return Err(AppError::new(ErrorCode::InvalidInput, "配对 PIN 无效。"));
        }
        let output = self
            .cli(
                &["pair".into(), address.into(), "--pin".into(), pin.into()],
                host_uuid,
                cancel,
                Duration::from_secs(120),
            )
            .await?;
        if !output.status.success() {
            return Err(AppError::new(
                ErrorCode::PairingFailed,
                "首次配对未完成，请确认对方已填写正确 PIN。",
            ));
        }
        Ok(())
    }
    pub fn spawn_stream(
        &self,
        address: &str,
        host_uuid: Option<&str>,
        app: &str,
        preferences: &StreamPreferences,
        pipe_name: &str,
        token: &str,
        shortcuts: &Shortcuts,
        viewing: bool,
        display_recovery: bool,
    ) -> Result<StreamProcess> {
        let executable = self.paths.executable(&self.paths.manifest.moonlight)?;
        let mut process = command(&executable, executable.parent().unwrap());
        if let Some(directory) = &self.data_directory {
            std::fs::create_dir_all(directory)?;
            process.env("LLREMOTE_MOONLIGHT_DATA_DIR", directory);
        }
        process
            .args(stream_args(address, app, preferences)?)
            .env("LLREMOTE_EXACT_ADDRESS", "stream")
            .env("LLREMOTE_TARGET_UUID", host_uuid.unwrap_or_default())
            .env(
                "LLREMOTE_ANNOTATION_ENDPOINT",
                serde_json::to_string(&annotation_endpoint(address)?)?,
            )
            .env("LLREMOTE_PIPE_NAME", pipe_name)
            .env("LLREMOTE_SESSION_TOKEN", token)
            .env("LLREMOTE_VIEWING", if viewing { "1" } else { "0" })
            .env("LLREMOTE_DISPLAY_RECOVERY", if display_recovery { "1" } else { "0" })
            .env("LLREMOTE_SHORTCUTS", serde_json::to_string(shortcuts)?)
            .env("LLREMOTE_WINDOW_ASPECT", &preferences.window_aspect)
            .env("LLREMOTE_AUDIO_DEVICE", &preferences.audio_device)
            .env("LLREMOTE_AUDIO_VOLUME", preferences.volume.to_string())
            .env(
                "LLREMOTE_AUDIO_MUTED",
                if preferences.muted { "1" } else { "0" },
            )
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let mut child = process.spawn().map_err(|_| {
            AppError::new(
                ErrorCode::StreamFailed,
                "Moonlight 启动失败，请检查完整运行资源。",
            )
        })?;
        let verified = Arc::new(AtomicBool::new(false));
        let (shortcut_sender, shortcut_events) = tokio::sync::mpsc::channel(8);
        if let Some(stdout) = child.stdout.take() {
            let ready = verified.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    if line == "LLREMOTE_STREAM_READY" {
                        ready.store(true, Ordering::SeqCst);
                    } else if let Some(action) = ShortcutAction::from_stream_line(&line) {
                        let _ = shortcut_sender.try_send(action);
                    }
                    // Never forward native stdout or request data to the app log.
                }
            });
        }
        Ok(StreamProcess {
            child,
            verified,
            shortcut_events,
        })
    }
    pub fn open_settings(&self) -> Result<Option<String>> {
        let executable = self.paths.executable(&self.paths.manifest.moonlight)?;
        let mut process = command(&executable, executable.parent().unwrap());
        if let Some(directory) = &self.data_directory {
            std::fs::create_dir_all(directory)?;
            process.env("LLREMOTE_MOONLIGHT_DATA_DIR", directory);
        }
        if self.paths.manifest.moonlight.extension_protocol == 1 {
            process.arg("--ll-settings");
        }
        process
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| AppError::new(ErrorCode::StreamFailed, "无法打开 Moonlight 原设置。"))?;
        Ok((self.paths.manifest.moonlight.extension_protocol != 1)
            .then(|| "当前 Moonlight 尚未包含设置直达扩展，已打开原界面。".into()))
    }
    pub async fn ipc(
        &self,
        pipe_name: &str,
        token: &str,
        action: &str,
        payload: Value,
        expected_pid: u32,
    ) -> Result<Value> {
        if self.paths.manifest.moonlight.extension_protocol != 1 {
            return Err(AppError::new(
                ErrorCode::ProtocolUnsupported,
                "此 Moonlight 内核未提供 LL 会话扩展。",
            ));
        }
        if !["status", "apply", "disconnect", "input", "privacyLease", "privacyDisplayResult", "displayPrepared", "annotationOutput"].contains(&action) {
            return Err(AppError::new(
                ErrorCode::PermissionDenied,
                "会话操作不在允许范围内。",
            ));
        }
        if !pipe_name.starts_with("LLRemote-")
            || !pipe_name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        {
            return Err(AppError::new(
                ErrorCode::PermissionDenied,
                "会话管道名称无效。",
            ));
        }
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use tokio::net::windows::named_pipe::ClientOptions;
            let path = format!("\\\\.\\pipe\\{pipe_name}");
            let mut pipe = ClientOptions::new().open(&path).map_err(|_| {
                AppError::new(ErrorCode::StreamFailed, "Moonlight 会话接口尚未就绪。")
            })?;
            let mut owner = 0;
            let verified = unsafe {
                windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId(
                    pipe.as_raw_handle() as _,
                    &mut owner,
                )
            };
            if verified == 0 || owner != expected_pid {
                return Err(AppError::new(
                    ErrorCode::PermissionDenied,
                    "会话管道不属于本次启动的 Moonlight。",
                ));
            }
            let bytes = Zeroizing::new(serde_json::to_vec(
                &json!({ "version": 1, "token": token, "action": action, "payload": payload }),
            )?);
            let response = tokio::time::timeout(Duration::from_secs(3), async {
                pipe.write_all(&bytes).await?;
                pipe.write_all(b"\n").await?;
                let mut reader = BufReader::new(pipe);
                let mut response = vec![];
                reader.read_until(b'\n', &mut response).await?;
                if response.len() > 65536 {
                    return Err(AppError::new(ErrorCode::StreamFailed, "会话接口数据过大。"));
                }
                serde_json::from_slice::<Value>(&response).map_err(AppError::from)
            })
            .await
            .map_err(|_| AppError::new(ErrorCode::Timeout, "会话设置响应超时。"))??;
            if response.get("version") != Some(&json!(1))
                || response.get("ok") != Some(&Value::Bool(true))
            {
                return Err(AppError::new(
                    ErrorCode::ProtocolUnsupported,
                    "Moonlight 会话接口拒绝此请求。",
                ));
            }
            Ok(response)
        }
        #[cfg(not(windows))]
        {
            let _ = (token, payload, expected_pid);
            Err(AppError::new(
                ErrorCode::SystemFailed,
                "会话管道仅支持 Windows。",
            ))
        }
    }
    pub fn metrics(response: &Value) -> Metrics {
        response
            .get("metrics")
            .cloned()
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default()
    }
    pub fn executable(&self) -> Result<std::path::PathBuf> {
        self.paths.executable(&self.paths.manifest.moonlight)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vsync_defaults_for_old_data_and_is_explicit_on_every_launch() {
        let mut preferences: StreamPreferences = serde_json::from_value(json!({"fps":60})).unwrap();
        assert!(preferences.vsync);
        let args=stream_args("192.0.2.1","Desktop",&preferences).unwrap();
        assert!(args.iter().any(|arg|arg=="--vsync"));
        assert!(!args.iter().any(|arg|arg=="--no-vsync"));
        preferences.vsync=false;
        let args=stream_args("192.0.2.1","Desktop",&preferences).unwrap();
        assert!(args.iter().any(|arg|arg=="--no-vsync"));
        assert!(!args.iter().any(|arg|arg=="--vsync"));
    }
    use crate::model::SessionPatch;

    #[test]
    fn audio_outputs_use_exact_playback_names_and_filter_unusable_entries() {
        let names = json!(["耳机 🎧", "扬声器 (USB)", "耳机 🎧", " ", "nul\0name", "a".repeat(257)]);
        let outputs = parse_audio_outputs(&serde_json::to_vec(&names).unwrap()).unwrap();
        assert_eq!(outputs, ["耳机 🎧", "扬声器 (USB)"]);
        assert!(parse_audio_outputs(b"[]").unwrap().is_empty());
        assert!(parse_audio_outputs(b"invalid data").is_err());
    }

    #[test]
    fn annotation_endpoint_keeps_ll_route_and_http_port() {
        assert_eq!(
            annotation_endpoint("10.6.22.1").unwrap(),
            json!({"address":"10.6.22.1","httpPort":47989})
        );
        assert_eq!(
            annotation_endpoint("192.168.1.42:50000").unwrap(),
            json!({"address":"192.168.1.42","httpPort":50000})
        );
        assert_eq!(
            annotation_endpoint("[2001:db8::1]:50000").unwrap(),
            json!({"address":"2001:db8::1","httpPort":50000})
        );
        assert_eq!(
            annotation_endpoint("2001:db8::1").unwrap(),
            json!({"address":"2001:db8::1","httpPort":47989})
        );
        assert!(annotation_endpoint("host.invalid/other").is_err());
    }

    #[test]
    fn reads_live_bitrate_from_moonlight_metrics() {
        let metrics = MoonlightAdapter::metrics(&json!({
            "metrics": { "bitrateMbps": 23.7 }
        }));
        assert_eq!(metrics.bitrate_mbps, Some(23.7));
    }

    #[test]
    fn independent_changes_always_pass_full_quality_snapshot() {
        let original = StreamPreferences {
            bitrate_kbps: 42000,
            fps: 120,
            ..StreamPreferences::default()
        };
        let updated = original
            .patched(&SessionPatch::Resolution {
                width: 2560,
                height: 1440,
            })
            .unwrap();
        let args = stream_args("10.3.0.1", "Desktop", &updated).unwrap();
        assert!(args.windows(2).any(|v| v == ["--bitrate", "42000"]));
        assert!(args.windows(2).any(|v| v == ["--fps", "120"]));
        assert!(args.contains(&"--no-quit-after".to_string()));
        let mouse = updated
            .patched(&SessionPatch::Mouse {
                mode: "game".into(),
            })
            .unwrap();
        assert_eq!(
            (mouse.width, mouse.height, mouse.fps, mouse.bitrate_kbps),
            (2560, 1440, 120, 42000)
        );
        assert_eq!(mouse.audio_config, original.audio_config);
    }

    #[test]
    fn session_menu_applies_one_complete_quality_snapshot() {
        let original = StreamPreferences::default();
        let patch = serde_json::from_value(json!({
            "kind": "quality", "width": 2560, "height": 1440, "fps": 120, "bitrateKbps": 32000
        })).unwrap();
        let updated = original.patched(&patch).unwrap();
        let args = stream_args("10.3.0.1", "Desktop", &updated).unwrap();
        assert!(args.windows(2).any(|item| item == ["--resolution", "2560x1440"]));
        assert!(args.windows(2).any(|item| item == ["--fps", "120"]));
        assert!(args.windows(2).any(|item| item == ["--bitrate", "32000"]));
        assert_eq!(updated.volume, original.volume);
        assert!(original.patched(&SessionPatch::Quality {
            width: 2560, height: 1440, fps: 120, bitrate_kbps: 999,
        }).is_err());
    }

    #[test]
    fn session_menu_window_ratio_is_compatible_with_saved_preferences() {
        let old: StreamPreferences = serde_json::from_value(json!({ "fps": 120 })).unwrap();
        assert_eq!(old.window_aspect, "stream");
        let resized = old.patched(&SessionPatch::WindowAspect { aspect: "4:3".into() }).unwrap();
        assert_eq!(resized.window_aspect, "4:3");
        assert_eq!(
            stream_args("10.3.0.1", "Desktop", &resized).unwrap(),
            stream_args("10.3.0.1", "Desktop", &old).unwrap(),
        );
        let fullscreen = resized.patched(&SessionPatch::Window { mode: "fullscreen".into() }).unwrap();
        assert_eq!(fullscreen.window_aspect, "4:3");
        assert!(fullscreen.patched(&SessionPatch::WindowAspect { aspect: "16:9".into() }).is_err());
        assert!(old.patched(&SessionPatch::WindowAspect { aspect: "0:0".into() }).is_err());
    }
}
