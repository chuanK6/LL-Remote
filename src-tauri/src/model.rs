use crate::error::{AppError, ErrorCode, Result};
use serde::{Deserialize, Serialize};

pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
    pub published_at: Option<String>,
    pub installer: Option<UpdateInstaller>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInstaller {
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub phase: &'static str,
    pub received: u64,
    pub total: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioOutputs {
    pub default_device: Option<String>,
    pub devices: Vec<String>,
}

pub fn valid_audio_device(name: &str) -> bool {
    name.len() <= 256 && !name.contains('\0')
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct StreamPreferences {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub codec: String,
    pub window_mode: String,
    pub window_aspect: String,
    pub mouse_mode: String,
    pub audio_config: String,
    pub host_audio: bool,
    pub volume: u32,
    pub muted: bool,
    pub audio_device: String,
    pub capture_keys: String,
    pub gamepad: bool,
    pub vsync: bool,
}
impl Default for StreamPreferences {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 60,
            bitrate_kbps: 15000,
            codec: "auto".into(),
            window_mode: "windowed".into(),
            window_aspect: "stream".into(),
            mouse_mode: "office".into(),
            audio_config: "stereo".into(),
            host_audio: false,
            volume: 75,
            muted: false,
            audio_device: String::new(),
            capture_keys: "fullscreen".into(),
            gamepad: true,
            vsync: true,
        }
    }
}
pub(crate) const PEN_COLORS: [&str; 6] = [
    "#ff4d4f", "#ffd43b", "#51cf66", "#339af0", "#cc5de8", "#ffffff",
];

impl StreamPreferences {
    pub fn validate(&self) -> Result<()> {
        if !(320..=7680).contains(&self.width)
            || !(200..=4320).contains(&self.height)
            || self.width % 2 != 0
            || self.height % 2 != 0
        {
            return Err(AppError::new(
                ErrorCode::InvalidInput,
                "分辨率须为有效偶数，范围为 320–7680 × 200–4320。",
            ));
        }
        if !(10..=360).contains(&self.fps)
            || !(1000..=500000).contains(&self.bitrate_kbps)
            || self.volume > 100
        {
            return Err(AppError::new(
                ErrorCode::InvalidInput,
                "请检查帧率、码率和音量范围。",
            ));
        }
        for (value, allowed) in [
            (self.codec.as_str(), &["auto", "h264", "hevc", "av1"][..]),
            (
                self.window_mode.as_str(),
                &["fullscreen", "windowed", "borderless"][..],
            ),
            (
                self.window_aspect.as_str(),
                &["stream", "16:9", "16:10", "4:3", "21:9"][..],
            ),
            (self.mouse_mode.as_str(), &["game", "office"][..]),
            (self.audio_config.as_str(), &["stereo", "5.1", "7.1"][..]),
            (
                self.capture_keys.as_str(),
                &["fullscreen", "always", "never"][..],
            ),
        ] {
            if !allowed.contains(&value) {
                return Err(AppError::new(
                    ErrorCode::InvalidInput,
                    "设置包含不支持的选项。",
                ));
            }
        }
        if !valid_audio_device(&self.audio_device) {
            return Err(AppError::new(ErrorCode::InvalidInput, "音频设备名称无效。"));
        }
        Ok(())
    }
    pub fn patched(&self, patch: &SessionPatch) -> Result<Self> {
        let mut value = self.clone();
        match patch {
            SessionPatch::Viewing { .. } | SessionPatch::AnnotationToolbar { .. } | SessionPatch::Sharing { .. }
            | SessionPatch::ReconnectVideo { .. } => {}
            SessionPatch::Annotation {
                action,
                color,
                width,
            } => {
                if !["pen", "pan", "clear", "undo", "retry"].contains(&action.as_str())
                    || width.is_some_and(|width| !(1..=12).contains(&width))
                    || color.as_ref().is_some_and(|color| !PEN_COLORS.contains(&color.as_str()))
                {
                    return Err(AppError::new(
                        ErrorCode::InvalidInput,
                        "标注工具、颜色或线宽无效。",
                    ));
                }
            }
            SessionPatch::PrivacyScreen { mode, wallpaper } => {
                if !(1..=13).contains(wallpaper)
                    || !["query", "retry", "disabled", "wallpaper", "off", "wake", "refresh"].contains(&mode.as_str())
                {
                    return Err(AppError::new(ErrorCode::InvalidInput, "隐私屏设置无效。"));
                }
            }
            SessionPatch::View { action } => {
                if !["zoomIn", "zoomOut", "reset"].contains(&action.as_str()) {
                    return Err(AppError::new(ErrorCode::InvalidInput, "画面浏览操作无效。"));
                }
            }
            SessionPatch::Quality {
                width,
                height,
                fps,
                bitrate_kbps,
            } => {
                value.width = *width;
                value.height = *height;
                value.fps = *fps;
                value.bitrate_kbps = *bitrate_kbps;
            }
            SessionPatch::Resolution { width, height } => {
                value.width = *width;
                value.height = *height;
            }
            SessionPatch::Bitrate { bitrate_kbps } => value.bitrate_kbps = *bitrate_kbps,
            SessionPatch::Fps { fps } => value.fps = *fps,
            SessionPatch::Mouse { mode } => value.mouse_mode = mode.clone(),
            SessionPatch::Window { mode } => value.window_mode = mode.clone(),
            SessionPatch::WindowAspect { aspect } => {
                if value.window_mode != "windowed" {
                    return Err(AppError::new(
                        ErrorCode::InvalidInput,
                        "请在窗口模式下调整窗口比例。",
                    ));
                }
                value.window_aspect = aspect.clone();
            }
            SessionPatch::Audio {
                volume,
                muted,
                device,
                host_audio,
            } => {
                value.volume = *volume;
                value.muted = *muted;
                value.audio_device = device.clone();
                value.host_audio = *host_audio;
            }
        }
        value.validate()?;
        Ok(value)
    }
}

impl SessionSnapshot {
    pub fn set_stream_preferences(&mut self, preferences: StreamPreferences) {
        if preferences.window_mode != "fullscreen" {
            self.restore_window_mode = Some(preferences.window_mode.clone());
        }
        self.preferences = Some(preferences);
    }

    pub fn check_host_audio_change(&self) -> Result<()> {
        let privacy = &self.privacy_screen;
        if self.sharing.open {
            return Err(AppError::new(ErrorCode::Busy, "请先完成传输并关闭文件传输窗口。"));
        }
        if self.annotation.toolbar_open || self.annotation.strokes > 0 {
            return Err(AppError::new(ErrorCode::Busy, "请先清空标注并关闭画笔。"));
        }
        if privacy.pending || privacy.virtual_active || privacy.physical_pending
            || matches!(privacy.mode.as_deref(), Some("off" | "wallpaper"))
        {
            return Err(AppError::new(ErrorCode::Busy, "请先解除隐私屏并恢复显示器。"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SessionPatch {
    Sharing { open: bool },
    #[serde(rename_all = "camelCase")]
    ReconnectVideo { wake_id: u32 },
    PrivacyScreen {
        mode: String,
        wallpaper: u8,
    },
    AnnotationToolbar {
        open: bool,
    },
    Annotation {
        action: String,
        color: Option<String>,
        width: Option<u32>,
    },
    View {
        action: String,
    },
    Viewing {
        enabled: bool,
    },
    #[serde(rename_all = "camelCase")]
    Quality {
        width: u32,
        height: u32,
        fps: u32,
        bitrate_kbps: u32,
    },
    Resolution {
        width: u32,
        height: u32,
    },
    #[serde(rename_all = "camelCase")]
    Bitrate {
        bitrate_kbps: u32,
    },
    Fps {
        fps: u32,
    },
    Mouse {
        mode: String,
    },
    Window {
        mode: String,
    },
    WindowAspect {
        aspect: String,
    },
    #[serde(rename_all = "camelCase")]
    Audio {
        volume: u32,
        muted: bool,
        device: String,
        host_audio: bool,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Preferences {
    pub prevent_sleep: bool,
    pub keep_display_awake: bool,
    pub virtual_display: bool,
    pub virtual_display_width: u32,
    pub virtual_display_height: u32,
    pub virtual_display_refresh_rate: u32,
    pub shortcuts: crate::shortcuts::Shortcuts,
    pub autostart: bool,
    // Existing explicit choices remain persisted; fresh installs close to tray.
    pub keep_running_in_tray_on_close: bool,
    pub remember_login: bool,
    pub auto_retry: bool,
    pub accept_clipboard: bool,
    pub accept_file_transfer: bool,
    pub always_accept_control: bool,
    pub automatic_role_switch: bool,
    #[serde(skip_deserializing)]
    pub accept_control: bool,
    pub show_float_ball: bool,
    pub show_performance_monitor: bool,
    pub setup_complete: bool,
    pub onboarding_complete: bool,
    pub first_connection_complete: bool,
    pub sunshine_username: Option<String>,
    pub reuse_existing: bool,
    pub moonlight_imported: bool,
    pub stream: StreamPreferences,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            prevent_sleep: true,
            keep_display_awake: false,
            virtual_display: false,
            virtual_display_width: 1920,
            virtual_display_height: 1080,
            virtual_display_refresh_rate: 60,
            shortcuts: crate::shortcuts::Shortcuts::default(),
            autostart: false,
            keep_running_in_tray_on_close: true,
            remember_login: true,
            auto_retry: true,
            accept_clipboard: true,
            accept_file_transfer: true,
            always_accept_control: false,
            automatic_role_switch: false,
            accept_control: false,
            show_float_ball: true,
            show_performance_monitor: false,
            setup_complete: false,
            onboarding_complete: false,
            first_connection_complete: false,
            sunshine_username: None,
            reuse_existing: true,
            moonlight_imported: false,
            stream: StreamPreferences::default(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneralPreferencesPatch {
    pub prevent_sleep: Option<bool>,
    pub keep_display_awake: Option<bool>,
    pub autostart: Option<bool>,
    pub keep_running_in_tray_on_close: Option<bool>,
    pub remember_login: Option<bool>,
    pub auto_retry: Option<bool>,
    pub accept_clipboard: Option<bool>,
    pub accept_file_transfer: Option<bool>,
    pub always_accept_control: Option<bool>,
    pub automatic_role_switch: Option<bool>,
    pub show_float_ball: Option<bool>,
    pub reuse_existing: Option<bool>,
}

impl GeneralPreferencesPatch {
    pub fn apply(self, preferences: &mut Preferences) {
        for (setting, value) in [
            (&mut preferences.prevent_sleep, self.prevent_sleep),
            (&mut preferences.keep_display_awake, self.keep_display_awake),
            (&mut preferences.autostart, self.autostart),
            (
                &mut preferences.keep_running_in_tray_on_close,
                self.keep_running_in_tray_on_close,
            ),
            (&mut preferences.remember_login, self.remember_login),
            (&mut preferences.auto_retry, self.auto_retry),
            (&mut preferences.accept_clipboard, self.accept_clipboard),
            (&mut preferences.accept_file_transfer, self.accept_file_transfer),
            (
                &mut preferences.always_accept_control,
                self.always_accept_control,
            ),
            (
                &mut preferences.automatic_role_switch,
                self.automatic_role_switch,
            ),
            (&mut preferences.show_float_ball, self.show_float_ball),
            (&mut preferences.reuse_existing, self.reuse_existing),
        ] {
            if let Some(value) = value {
                *setting = value;
            }
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Account {
    pub username: Option<String>,
    pub authenticated: bool,
    pub quota_minutes: Option<u64>,
    pub quota_state: String,
    pub updated_at: Option<String>,
    pub local_code: Option<String>,
    pub local_name: Option<String>,
    pub local_vpn_address: Option<String>,
    pub server_running: bool,
    pub protocol_supported: bool,
}

#[derive(Default, Serialize, zeroize::Zeroize, zeroize::ZeroizeOnDrop)]
#[serde(rename_all = "camelCase")]
pub struct LocalServerPasswords {
    pub connection_password: String,
    pub web_password: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishedApp {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Device {
    pub id: String,
    pub host_name: String,
    pub display_name: String,
    pub source: String,
    pub nat_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_host_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sunshine_host_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direct_address: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known_nat_ids: Vec<String>,
    pub uuid: Option<String>,
    pub address: Option<String>,
    pub peer_code: Option<String>,
    pub status: String,
    #[serde(skip_deserializing)]
    pub network_connected: bool,
    #[serde(skip_deserializing)]
    pub account_online: bool,
    pub service_ready: Option<bool>,
    pub observed_at: Option<String>,
    pub last_connected_at: Option<String>,
    pub history_fallback_hidden: bool,
    pub favorite: bool,
    pub note: String,
    pub wallpaper: Option<String>,
    pub credential_ref: Option<String>,
    pub credential_state: String,
    pub preferences: StreamPreferences,
    pub apps: Vec<PublishedApp>,
    pub quick_apps: Vec<String>,
}
impl Default for Device {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            host_name: String::new(),
            display_name: String::new(),
            source: "existing".into(),
            nat_id: None,
            account_host_name: None,
            sunshine_host_name: None,
            direct_address: None,
            known_nat_ids: Vec::new(),
            uuid: None,
            address: None,
            peer_code: None,
            status: "unknown".into(),
            network_connected: false,
            account_online: false,
            service_ready: None,
            observed_at: None,
            last_connected_at: None,
            history_fallback_hidden: false,
            favorite: false,
            note: String::new(),
            wallpaper: None,
            credential_ref: None,
            credential_state: "missing".into(),
            preferences: StreamPreferences::default(),
            apps: vec![],
            quick_apps: vec!["Desktop".into()],
        }
    }
}
pub fn host_name_key(value: &str) -> Option<String> {
    let value = value.trim().trim_end_matches('.').trim().to_lowercase();
    if value.is_empty() || value.chars().count() > 255 || value.chars().any(char::is_control)
        || value.contains('�') || value.starts_with("识别码 ")
        || matches!(value.as_str(), "未知设备" | "远程电脑" | "远程设备" | "已连接设备"
            | "未命名设备" | "localhost" | "localhost.localdomain" | "unknown" | "null" | "undefined")
        || value.parse::<std::net::IpAddr>().is_ok()
        || value.parse::<std::net::SocketAddr>().is_ok()
    {
        None
    } else {
        Some(value)
    }
}

impl Device {
    pub fn matches_uuid(&self, uuid: &str) -> bool {
        !uuid.trim().is_empty() && self.uuid.as_deref()
            .is_some_and(|known| known.trim().eq_ignore_ascii_case(uuid.trim()))
    }

    pub fn host_name_key(&self) -> Option<String> {
        self.sunshine_host_name.as_deref().and_then(host_name_key)
            .or_else(|| host_name_key(&self.host_name))
    }

    pub fn directory_name_key(&self) -> Option<String> {
        self.account_host_name.as_deref().and_then(host_name_key)
            .or_else(|| (self.source == "account").then(|| self.host_name_key()).flatten())
    }

    pub fn connection_code(&self) -> Option<&str> {
        if self.account_online && self.nat_id.is_some() {
            None
        } else {
            self.peer_code.as_deref()
        }
    }

    pub fn same_host(&self, other: &Device) -> bool {
        let equal = |a: &Option<String>, b: &Option<String>| {
            a.as_ref().zip(b.as_ref()).is_some_and(|(a, b)| {
                !a.trim().is_empty() && a.trim().eq_ignore_ascii_case(b.trim())
            })
        };
        if let (Some(left), Some(right)) = (&self.uuid, &other.uuid) {
            if !left.trim().is_empty() && !right.trim().is_empty() {
                return self.matches_uuid(right);
            }
        }
        if (self.source == "direct") != (other.source == "direct") {
            return false;
        }
        self.nat_id.iter().chain(&self.known_nat_ids).any(|left| {
            other
                .nat_id
                .iter()
                .chain(&other.known_nat_ids)
                .any(|right| {
                    !left.trim().is_empty() && left.trim().eq_ignore_ascii_case(right.trim())
                })
        }) || equal(&self.peer_code, &other.peer_code)
            || (!self.id.is_empty() && self.id == other.id)
    }
    pub fn credential_identity(&self) -> Result<String> {
        self.uuid
            .clone()
            .or_else(|| self.nat_id.clone())
            .ok_or_else(|| {
                AppError::new(
                    ErrorCode::CredentialUnavailable,
                    "尚未确认设备身份，不能复用保存的连接凭据。",
                )
            })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostIdentityPrompt {
    pub host_name: String,
    pub recent_device_name: String,
    pub last_connected_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostIdentityDecision {
    pub same_host: bool,
    pub note: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: String,
    pub device_id: Option<String>,
    pub peer_code: Option<String>,
    pub connected_at: String,
    pub method: String,
    pub result: String,
    pub error_code: Option<ErrorCode>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountData {
    pub devices: Vec<Device>,
    pub history: Vec<HistoryEntry>,
    #[serde(default)]
    pub identity_migration_version: u8,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentStatus {
    pub name: String,
    pub available: bool,
    pub running: bool,
    pub ready: bool,
    pub owned: bool,
    pub version: String,
    pub detail: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SunshineStatus {
    pub running: bool,
    #[serde(default)]
    pub compatibility_encoder: bool,
    pub ready: bool,
    pub account_initialized: bool,
    pub account_username: Option<String>,
    pub credential_valid: bool,
    pub external: bool,
    pub port: u16,
    pub locale: String,
    pub apps: Vec<PublishedApp>,
    pub pending_pairings: Vec<PendingPairing>,
    pub config: SunshineSettings,
    #[serde(default)]
    pub devices: SunshineDeviceOptions,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SunshineSettings {
    pub output_name: String,
    pub audio_sink: String,
    pub adapter_name: String,
    pub gamepad_driver: String,
    pub gamepad: String,
}
impl Default for SunshineSettings {
    fn default() -> Self {
        Self {
            output_name: String::new(),
            audio_sink: String::new(),
            adapter_name: String::new(),
            gamepad_driver: "all".into(),
            gamepad: "x360".into(),
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SunshineDeviceOptions {
    pub outputs: Vec<SunshineDeviceOption>,
    pub audio_sinks: Vec<SunshineDeviceOption>,
    pub adapters: Vec<SunshineDeviceOption>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SunshineDeviceOption {
    pub value: String,
    pub label: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingPairing {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomingControl {
    pub count: usize,
    pub started_at: Option<String>,
    pub device_name: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSnapshot {
    #[serde(default)]
    pub restore_window_mode: Option<String>,
    pub id: Option<String>,
    pub device_id: Option<String>,
    pub device_name: Option<String>,
    pub stage: String,
    pub attempt: u32,
    pub app: Option<String>,
    pub pin: Option<String>,
    pub error: Option<AppError>,
    pub preferences: Option<StreamPreferences>,
    pub started_at: Option<String>,
    pub metrics: Metrics,
    pub extension_available: bool,
    #[serde(default)]
    pub local_acceptance_paused: bool,
    #[serde(default)]
    pub viewing: bool,
    #[serde(default)]
    pub annotation: AnnotationState,
    #[serde(default)]
    pub privacy_screen: PrivacyScreenState,
    #[serde(default)]
    pub sharing: SharingState,
    #[serde(default)]
    pub host_identity_prompt: Option<HostIdentityPrompt>,
    #[serde(default)]
    pub requested_device_id: Option<String>,
    #[serde(default)]
    pub direct: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SharingState {
    pub available: bool,
    pub open: bool,
    pub error: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PrivacyScreenState {
    pub available: bool,
    pub pending: bool,
    pub virtual_privacy: bool,
    pub virtual_active: bool,
    pub physical_pending: bool,
    pub refresh_available: bool,
    pub video_state: Option<String>,
    pub wake_id: u32,
    pub no_frames_after_wake: bool,
    pub mode: Option<String>,
    pub wallpaper: Option<u8>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AnnotationState {
    pub available: bool,
    pub toolbar_open: bool,
    pub tool: String,
    pub color: String,
    pub width: u32,
    pub zoom: f64,
    pub strokes: u32,
    pub message: Option<String>,
    pub render_mode: String,
}
impl Default for AnnotationState {
    fn default() -> Self {
        Self {
            available: false,
            toolbar_open: false,
            tool: "pan".into(),
            color: "#ff4d4f".into(),
            width: 4,
            zoom: 1.0,
            strokes: 0,
            message: None,
            render_mode: "local".into(),
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationHostStatus {
    pub ready: bool,
    pub address: Option<String>,
    pub port: Option<u16>,
    pub error: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub fps: Option<f64>,
    pub bitrate_mbps: Option<f64>,
    pub network_ms: Option<f64>,
    pub decode_ms: Option<f64>,
    pub render_ms: Option<f64>,
    pub dropped_percent: Option<f64>,
    pub updated_at: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    pub name: String,
    pub status: String,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshot {
    pub directory_refresh_failed: bool,
    pub version: String,
    pub portable: bool,
    pub data_directory: String,
    pub preferences: Preferences,
    pub account: Account,
    pub devices: Vec<Device>,
    pub history: Vec<HistoryEntry>,
    pub sunshine: SunshineStatus,
    pub direct_acceptance: Option<DirectAcceptanceStatus>,
    pub annotation_host: AnnotationHostStatus,
    pub virtual_display: VirtualDisplayStatus,
    pub session: SessionSnapshot,
    pub components: Vec<ComponentStatus>,
    pub power_status: String,
    pub storage_warning: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DirectAccess {
    Lan,
    Internet,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VirtualDisplayOptions {
    pub enabled: bool,
    pub width: u32,
    pub height: u32,
    pub refresh_rate: u32,
}
impl VirtualDisplayOptions {
    pub fn validate(&self) -> Result<()> {
        if ![(1920, 1080), (2560, 1440)].contains(&(self.width, self.height))
            || ![30, 60].contains(&self.refresh_rate)
        {
            return Err(AppError::new(ErrorCode::InvalidInput, "虚拟显示器支持 1080p / 1440p 和 30 / 60 Hz。"));
        }
        Ok(())
    }
    pub fn from_preferences(preferences: &Preferences) -> Self {
        Self {
            enabled: preferences.virtual_display,
            width: preferences.virtual_display_width,
            height: preferences.virtual_display_height,
            refresh_rate: preferences.virtual_display_refresh_rate,
        }
    }
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VirtualDisplayStatus {
    pub driver_installed: bool,
    pub driver_managed: bool,
    pub compatible_device_count: Option<u32>,
    pub ll_device_present: bool,
    pub device_enabled: bool,
    pub boot_disabled: Option<bool>,
    pub active: bool,
    pub recovery_pending: bool,
    pub status: String,
    pub error: Option<String>,
    pub width: u32,
    pub height: u32,
    pub refresh_rate: f64,
    pub scale_percent: Option<f64>,
}
impl Default for VirtualDisplayStatus {
    fn default() -> Self {
        Self {
            driver_installed: false,
            driver_managed: false,
            compatible_device_count: None,
            ll_device_present: false,
            device_enabled: false,
            boot_disabled: None,
            active: false,
            recovery_pending: false,
            status: "尚未检查".into(),
            error: None,
            width: 1920,
            height: 1080,
            refresh_rate: 60.0,
            scale_percent: None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectAcceptanceStatus {
    pub access: DirectAccess,
    pub address: String,
    pub port: u16,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceEdit {
    pub device_id: String,
    pub display_name: String,
    pub favorite: bool,
    pub note: String,
    pub wallpaper_path: Option<String>,
    pub reset_wallpaper: bool,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectRequest {
    #[serde(default)]
    pub viewing: bool,
    pub device_id: Option<String>,
    pub peer_code: Option<String>,
    pub password: Option<String>,
    pub app: Option<String>,
    pub address: Option<String>,
}
impl Drop for ConnectRequest {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        if let Some(password) = &mut self.password {
            password.zeroize();
        }
    }
}

#[cfg(test)]
mod viewing_tests {
    use super::*;

    #[test]
    fn sharing_settings_upgrade_and_persist_independently() {
        let mut p: Preferences = serde_json::from_str("{}").unwrap();
        assert!(p.accept_clipboard && p.accept_file_transfer);
        for (patch, expected) in [
            (r#"{"acceptClipboard":false}"#, (false, true)),
            (r#"{"acceptFileTransfer":false}"#, (false, false)),
            (r#"{"acceptClipboard":true}"#, (true, false)),
        ] {
            serde_json::from_str::<GeneralPreferencesPatch>(patch).unwrap().apply(&mut p);
            p = serde_json::from_value(serde_json::to_value(&p).unwrap()).unwrap();
            assert_eq!((p.accept_clipboard, p.accept_file_transfer), expected);
        }
    }

    #[test]
    fn annotation_and_view_actions_are_validated_and_never_saved_as_stream_preferences() {
        let preferences = StreamPreferences::default();
        for patch in [
            SessionPatch::Annotation {
                action: "retry".into(),
                color: None,
                width: None,
            },
            SessionPatch::Annotation {
                action: "pen".into(),
                color: Some("#339af0".into()),
                width: Some(8),
            },
            SessionPatch::View {
                action: "zoomIn".into(),
            },
            SessionPatch::View {
                action: "reset".into(),
            },
        ] {
            assert_eq!(preferences.patched(&patch).unwrap(), preferences);
        }
        assert!(preferences
            .patched(&SessionPatch::Annotation {
                action: "pen".into(),
                color: Some("arbitrary".into()),
                width: None
            })
            .is_err());
        assert!(preferences
            .patched(&SessionPatch::Annotation {
                action: "pen".into(),
                color: None,
                width: Some(100)
            })
            .is_err());
        assert!(preferences
            .patched(&SessionPatch::View {
                action: "injectInput".into()
            })
            .is_err());
        let state: AnnotationState = serde_json::from_str(r##"{"available":true,"tool":"pen","color":"#339af0","width":4,"zoom":1.25,"strokes":2,"message":""}"##).unwrap();
        assert!(state.available);
        assert_eq!(state.zoom, 1.25);
    }

    #[test]
    fn viewing_is_session_only_and_old_requests_use_normal_mode() {
        let normal: ConnectRequest = serde_json::from_str(r#"{"deviceId":"host"}"#).unwrap();
        assert!(!normal.viewing);
        let watching: ConnectRequest =
            serde_json::from_str(r#"{"deviceId":"host","viewing":true}"#).unwrap();
        assert!(watching.viewing);
        let preferences = StreamPreferences::default();
        assert_eq!(
            preferences
                .patched(&SessionPatch::Viewing { enabled: true })
                .unwrap(),
            preferences
        );
        assert!(serde_json::to_value(&preferences)
            .unwrap()
            .get("viewing")
            .is_none());
        let session: SessionSnapshot =
            serde_json::from_value(serde_json::to_value(SessionSnapshot::default()).unwrap())
                .unwrap();
        assert!(!session.viewing);
    }
}
