use super::ShortcutAction;
use crate::{
    error::{AppError, ErrorCode, Result},
    model::{SessionPatch, SessionSnapshot, PEN_COLORS},
};

#[derive(Debug)]
pub(crate) enum ShortcutEffect {
    Panel,
    Capture,
    Performance,
    Patch(SessionPatch),
}

fn unavailable(reason: &str) -> AppError {
    AppError::new(ErrorCode::InvalidInput, reason)
}

impl ShortcutAction {
    pub(crate) fn session_effect(self, session: &SessionSnapshot) -> Result<ShortcutEffect> {
        use ShortcutAction::*;
        let prefs = session.preferences.as_ref().ok_or_else(||
            AppError::new(ErrorCode::SessionEnded, "当前没有可调整的远控会话。"))?;
        let annotation = &session.annotation;
        let patch = match self {
            Disconnect | Display => return Err(unavailable("此操作不属于串流设置。")),
            Panel | Quality | Resolution | FrameRate | Bitrate | Window | WindowAspect |
            Sound | Peripherals | Tools | Security | Wallpaper | More => return Ok(ShortcutEffect::Panel),
            Performance => return Ok(ShortcutEffect::Performance),
            Mouse | MouseMode | OfficeMouse | GameMouse if session.viewing =>
                return Err(unavailable("请先关闭观看模式再调整鼠标。")),
            Mouse => return Ok(ShortcutEffect::Capture),
            MouseMode | OfficeMouse | GameMouse => {
                let game = self == GameMouse || (self == MouseMode && prefs.mouse_mode == "office");
                SessionPatch::Mouse { mode: if game { "game" } else { "office" }.into() }
            }
            Fullscreen | Windowed | Borderless => {
                let mode = match self {
                    Fullscreen if prefs.window_mode != "fullscreen" => "fullscreen",
                    Fullscreen if session.restore_window_mode.as_deref() == Some("borderless") => "borderless",
                    Borderless => "borderless",
                    _ => "windowed",
                };
                SessionPatch::Window { mode: mode.into() }
            }
            VolumeUp | VolumeDown | Mute | HostMute => SessionPatch::Audio {
                volume: match self {
                    VolumeUp => prefs.volume.saturating_add(5).min(100),
                    VolumeDown => prefs.volume.saturating_sub(5),
                    _ => prefs.volume,
                },
                muted: if self == Mute { !prefs.muted } else { prefs.muted },
                host_audio: if self == HostMute { !prefs.host_audio } else { prefs.host_audio },
                device: prefs.audio_device.clone(),
            },
            Viewing => SessionPatch::Viewing { enabled: !session.viewing },
            Sharing => {
                if session.viewing { return Err(unavailable("请先关闭观看模式再使用文件传输。")); }
                if !session.sharing.available { return Err(unavailable("文件传输尚未就绪，请检查被控端的共享设置。")); }
                SessionPatch::Sharing { open: true }
            }
            Annotation => {
                if !session.viewing { return Err(unavailable("请先开启观看模式再使用标注。")); }
                SessionPatch::AnnotationToolbar { open: !annotation.toolbar_open }
            }
            Privacy | RetryPrivacy | PreviousWallpaper | NextWallpaper | ScreenOff | ScreenWake | RefreshVideo => {
                return self.privacy_effect(session)
            }
            ReconnectVideo => SessionPatch::ReconnectVideo { wake_id: session.privacy_screen.wake_id },
            ZoomIn | ZoomOut | ResetView => SessionPatch::View {
                action: match self { ZoomIn => "zoomIn", ZoomOut => "zoomOut", _ => "reset" }.into(),
            },
            Pen | Pan | PenColor | Thicker | Thinner | Undo | Clear | RetryAnnotation => {
                if !session.viewing || !annotation.toolbar_open {
                    return Err(unavailable("请先在观看模式下打开标注工具。"));
                }
                if !annotation.available && !matches!(self, Pan | RetryAnnotation) {
                    return Err(unavailable("标注尚未连接，请先重连标注。"));
                }
                let action = match self {
                    Pan => "pan", Undo => "undo", Clear => "clear", RetryAnnotation => "retry", _ => "pen",
                };
                let color = (self == PenColor).then(|| {
                    let index = PEN_COLORS.iter().position(|&c| c == annotation.color).unwrap_or(0);
                    PEN_COLORS[(index + 1) % PEN_COLORS.len()].to_string()
                });
                let width = match self {
                    Thicker => Some(annotation.width.saturating_add(1).min(12)),
                    Thinner => Some(annotation.width.saturating_sub(1).max(1)),
                    _ => None,
                };
                SessionPatch::Annotation { action: action.into(), color, width }
            }
        };
        Ok(ShortcutEffect::Patch(patch))
    }

    fn privacy_effect(self, session: &SessionSnapshot) -> Result<ShortcutEffect> {
        use ShortcutAction::*;
        let state = &session.privacy_screen;
        if state.pending { return Err(unavailable("隐私屏正在切换，请稍后重试。")); }
        if !state.available && self != RetryPrivacy {
            return Err(unavailable("隐私屏尚未就绪，请在「安全」中检查连接。"));
        }
        let current = state.mode.as_deref().unwrap_or("disabled");
        let mut wallpaper = state.wallpaper.unwrap_or(1).clamp(1, 13);
        let mode = match self {
            RetryPrivacy => "retry",
            Privacy if matches!(current, "off" | "wallpaper") => "disabled",
            Privacy => "wallpaper",
            PreviousWallpaper | NextWallpaper => {
                if current != "wallpaper" { return Err(unavailable("请先开启隐私屏壁纸。")); }
                wallpaper = (wallpaper + if self == NextWallpaper { 0 } else { 11 }) % 13 + 1;
                "wallpaper"
            }
            ScreenOff => "off",
            ScreenWake if state.virtual_privacy &&
                (current == "off" || state.virtual_active || state.physical_pending) => "wake",
            ScreenWake if current == "off" => "disabled",
            RefreshVideo if current == "off" && state.virtual_privacy && state.refresh_available => "refresh",
            _ => return Err(unavailable("当前显示状态不支持此操作，请查看「安全」设置。")),
        };
        Ok(ShortcutEffect::Patch(SessionPatch::PrivacyScreen { mode: mode.into(), wallpaper }))
    }
}

#[cfg(test)]
mod tests {
    use super::{ShortcutAction::*, *};
    use crate::model::StreamPreferences;

    fn session() -> SessionSnapshot {
        let mut session = SessionSnapshot::default();
        session.set_stream_preferences(StreamPreferences {
            window_mode: "borderless".into(),
            audio_device: "耳机".into(),
            volume: 98,
            ..Default::default()
        });
        session
    }

    fn patch(session: &SessionSnapshot, action: ShortcutAction) -> SessionPatch {
        let ShortcutEffect::Patch(patch) = action.session_effect(session).unwrap() else {
            panic!("{action:?} did not produce a session update");
        };
        session.preferences.as_ref().unwrap().patched(&patch).unwrap();
        patch
    }

    #[test]
    fn fullscreen_toggles_back_after_sound_changes_and_keeps_both_mutes_independent() {
        let mut session = session();
        for action in [Fullscreen, VolumeUp, Mute, HostMute] {
            let next = session.preferences.as_ref().unwrap().patched(&patch(&session, action)).unwrap();
            session.set_stream_preferences(next);
        }
        let prefs = session.preferences.as_ref().unwrap();
        assert_eq!(prefs.window_mode, "fullscreen");
        assert_eq!(prefs.audio_device, "耳机");
        assert!(prefs.muted && prefs.host_audio);
        assert_eq!(prefs.volume, 100);
        assert!(matches!(patch(&session, Fullscreen), SessionPatch::Window { mode } if mode == "borderless"));
        assert!(matches!(patch(&session, HostMute), SessionPatch::Audio { muted: true, host_audio: false, .. }));
        assert!(matches!(patch(&session, VolumeDown), SessionPatch::Audio { volume: 95, .. }));
    }

    #[test]
    fn viewing_disallows_input_and_sharing_even_when_bound() {
        let mut session = session();
        session.sharing.available = true;
        assert!(matches!(patch(&session, Sharing), SessionPatch::Sharing { open: true }));
        assert!(Annotation.session_effect(&session).is_err());
        session.viewing = true;
        for action in [Mouse, MouseMode, GameMouse, OfficeMouse, Sharing, Pen] {
            assert!(action.session_effect(&session).is_err(), "{action:?}");
        }
        assert!(matches!(patch(&session, Annotation), SessionPatch::AnnotationToolbar { open: true }));
        session.annotation.toolbar_open = true;
        assert!(Pen.session_effect(&session).is_err());
        assert!(matches!(patch(&session, Pan), SessionPatch::Annotation { action, .. } if action == "pan"));
        session.annotation.available = true;
        session.annotation.width = 12;
        assert!(matches!(patch(&session, Thicker), SessionPatch::Annotation { width: Some(12), .. }));
        assert!(matches!(patch(&session, PenColor), SessionPatch::Annotation { color: Some(c), .. } if c == PEN_COLORS[1]));
    }

    #[test]
    fn privacy_shortcuts_use_the_current_wallpaper_and_wake_method() {
        let mut session = session();
        assert!(ScreenOff.session_effect(&session).is_err());
        session.privacy_screen.available = true;
        session.privacy_screen.mode = Some("wallpaper".into());
        session.privacy_screen.wallpaper = Some(1);
        assert!(matches!(patch(&session, PreviousWallpaper), SessionPatch::PrivacyScreen { wallpaper: 13, .. }));
        session.privacy_screen.wallpaper = Some(13);
        assert!(matches!(patch(&session, NextWallpaper), SessionPatch::PrivacyScreen { wallpaper: 1, .. }));
        session.privacy_screen.mode = Some("off".into());
        assert!(NextWallpaper.session_effect(&session).is_err());
        assert!(matches!(patch(&session, ScreenWake), SessionPatch::PrivacyScreen { mode, .. } if mode == "disabled"));
        session.privacy_screen.virtual_privacy = true;
        assert!(matches!(patch(&session, ScreenWake), SessionPatch::PrivacyScreen { mode, .. } if mode == "wake"));
        session.privacy_screen.pending = true;
        assert!(ScreenWake.session_effect(&session).is_err());
    }
}
