use crate::error::{AppError, ErrorCode, Result};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, HashSet};

mod session;
pub(crate) use session::ShortcutEffect;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ShortcutAction {
    Mouse,
    Disconnect,
    Display,
    Fullscreen,
    Window,
    Windowed,
    Borderless,
    WindowAspect,
    Quality,
    Resolution,
    FrameRate,
    Bitrate,
    Sound,
    VolumeUp,
    VolumeDown,
    Mute,
    HostMute,
    Peripherals,
    MouseMode,
    OfficeMouse,
    GameMouse,
    Tools,
    Performance,
    Viewing,
    Annotation,
    Sharing,
    Panel,
    More,
    Security,
    Privacy,
    RetryPrivacy,
    Wallpaper,
    PreviousWallpaper,
    NextWallpaper,
    ScreenOff,
    ScreenWake,
    RefreshVideo,
    ReconnectVideo,
    Pen,
    Pan,
    PenColor,
    Thicker,
    Thinner,
    Undo,
    Clear,
    ZoomIn,
    ZoomOut,
    ResetView,
    RetryAnnotation,
}

impl ShortcutAction {
    pub fn from_stream_line(line: &str) -> Option<Self> {
        match line {
            "LLREMOTE_SHORTCUT_DISCONNECT" => Some(Self::Disconnect),
            "LLREMOTE_SHORTCUT_DISPLAY" => Some(Self::Display),
            _ => {
                let name = line.strip_prefix("LLREMOTE_SHORTCUT ")?;
                if name.len() > 32 { return None; }
                serde_json::from_value(serde_json::Value::String(name.into())).ok()
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, Hash)]
pub struct Shortcut {
    key: String,
    ctrl: bool,
    alt: bool,
    shift: bool,
}

impl Shortcut {
    fn default_key(key: &str) -> Self {
        Self { key: key.into(), ctrl: true, alt: true, shift: true }
    }

    fn valid(&self) -> bool {
        let letter_or_digit = matches!(self.key.as_bytes(), [b'A'..=b'Z' | b'0'..=b'9']);
        let function = matches!(
            self.key.as_str(),
            "F1" | "F2" | "F3" | "F4" | "F5" | "F6" | "F7" | "F8" | "F9" | "F10" | "F11" | "F12"
        );
        function || ((self.ctrl || self.alt || self.shift) && letter_or_digit)
    }
}

// Keep the same flat JSON shape used by earlier preferences and Moonlight.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Shortcuts(BTreeMap<ShortcutAction, Shortcut>);

impl Default for Shortcuts {
    fn default() -> Self {
        Self(BTreeMap::from([
            (ShortcutAction::Mouse, Shortcut::default_key("Z")),
            (ShortcutAction::Disconnect, Shortcut::default_key("D")),
            (ShortcutAction::Display, Shortcut::default_key("L")),
        ]))
    }
}

impl<'de> Deserialize<'de> for Shortcuts {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let entries = BTreeMap::<ShortcutAction, Shortcut>::deserialize(deserializer)?;
        let mut shortcuts = Self::default();
        shortcuts.0.extend(entries);
        Ok(shortcuts)
    }
}

impl Shortcuts {
    pub fn contains(&self, action: ShortcutAction) -> bool {
        self.0.contains_key(&action)
    }

    pub fn validate(&self) -> Result<()> {
        let mut seen = HashSet::new();
        for binding in self.0.values() {
            if !binding.valid() {
                return Err(AppError::new(
                    ErrorCode::InvalidInput,
                    "请使用 Ctrl、Alt 或 Shift 搭配字母、数字或功能键，也可单独使用 F1–F12。",
                ));
            }
            if binding == &Shortcut::default_key("F12") {
                return Err(AppError::new(ErrorCode::InvalidInput, "此组合用于紧急解除隐私屏，请换一个按键。"));
            }
            if binding.key == "F4" && binding.alt && !binding.ctrl && !binding.shift {
                return Err(AppError::new(ErrorCode::InvalidInput, "Alt + F4 用于关闭窗口，请换一个按键。"));
            }
            if !seen.insert(binding) {
                return Err(AppError::new(ErrorCode::InvalidInput, "不同功能不能使用相同的快捷键。"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn legacy_shortcuts_merge_defaults_and_preserve_explicit_keys() {
        let mut keys: Shortcuts = serde_json::from_value(json!({
            "mouse":{"key":"M","ctrl":true,"alt":false,"shift":false}
        })).unwrap();
        assert_eq!(keys.0.len(), 3);
        assert_eq!(keys.0[&ShortcutAction::Mouse].key, "M");
        assert_eq!(keys.0[&ShortcutAction::Display], Shortcut::default_key("L"));
        keys.0.insert(ShortcutAction::HostMute, Shortcut::default_key("K"));
        assert!(keys.validate().is_ok());
        let saved = serde_json::to_value(&keys).unwrap();
        assert_eq!(saved["hostMute"]["key"], "K");
        assert_eq!(serde_json::from_value::<Shortcuts>(saved).unwrap(), keys);
    }

    #[test]
    fn every_picker_action_is_accepted_by_the_stream_parser() {
        let catalog: serde_json::Value = serde_json::from_str(include_str!("../../src/shortcut-actions.json")).unwrap();
        for key in catalog.as_object().unwrap().keys() {
            let action = ShortcutAction::from_stream_line(&format!("LLREMOTE_SHORTCUT {key}")).unwrap();
            assert_eq!(serde_json::to_value(action).unwrap(), key.as_str());
        }
        for line in ["LLREMOTE_SHORTCUT bad", "LLREMOTE_SHORTCUT display ", "LLREMOTE_STREAM_READY", "LLREMOTE_SHORTCUT"] {
            assert!(ShortcutAction::from_stream_line(line).is_none());
        }
        assert_eq!(ShortcutAction::from_stream_line("LLREMOTE_SHORTCUT_DISCONNECT"), Some(ShortcutAction::Disconnect));
    }

    #[test]
    fn duplicates_invalid_and_reserved_shortcuts_are_rejected() {
        let mut keys = Shortcuts::default();
        for key in ["D", "F12", "F13", "tab", "A+B", ""] {
            keys.0.insert(ShortcutAction::Sound, Shortcut::default_key(key));
            assert!(keys.validate().is_err(), "{key}");
        }
        let mut single = Shortcut { key: "F11".into(), ctrl: false, alt: false, shift: false };
        assert!(single.valid());
        single.key = "A".into();
        assert!(!single.valid());
        single.alt = true;
        single.key = "F4".into();
        keys.0.insert(ShortcutAction::Sound, single);
        assert!(keys.validate().is_err());
        assert!(serde_json::from_value::<Shortcuts>(json!({"unknown":Shortcut::default_key("P")})).is_err());
    }
}
