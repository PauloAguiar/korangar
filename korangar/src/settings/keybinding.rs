use std::collections::HashMap;
use std::fmt;

#[cfg(feature = "debug")]
use korangar_debug::logging::{Colorize, print_debug};
use korangar_simulation::HotbarSlot;
use ron::ser::PrettyConfig;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use winit::keyboard::KeyCode;

use crate::input::InputEvent;

/// Serialize/deserialize [`KeyCode`] as its variant name string, since winit
/// does not provide serde support.
mod key_code_serde {
    use super::*;

    pub fn serialize<S: Serializer>(key: &KeyCode, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format!("{key:?}"))
    }

    struct KeyCodeVisitor;

    impl<'de> Visitor<'de> for KeyCodeVisitor {
        type Value = KeyCode;

        fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
            formatter.write_str("a KeyCode variant name like \"KeyA\", \"Escape\", \"Space\"")
        }

        fn visit_str<E: de::Error>(self, value: &str) -> Result<KeyCode, E> {
            parse_key_code(value).ok_or_else(|| E::custom(format!("unknown KeyCode: {value}")))
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<KeyCode, D::Error> {
        deserializer.deserialize_str(KeyCodeVisitor)
    }

    pub(super) fn parse_key_code(s: &str) -> Option<KeyCode> {
        Some(match s {
            "Backquote" => KeyCode::Backquote,
            "Backslash" => KeyCode::Backslash,
            "BracketLeft" => KeyCode::BracketLeft,
            "BracketRight" => KeyCode::BracketRight,
            "Comma" => KeyCode::Comma,
            "Digit0" => KeyCode::Digit0,
            "Digit1" => KeyCode::Digit1,
            "Digit2" => KeyCode::Digit2,
            "Digit3" => KeyCode::Digit3,
            "Digit4" => KeyCode::Digit4,
            "Digit5" => KeyCode::Digit5,
            "Digit6" => KeyCode::Digit6,
            "Digit7" => KeyCode::Digit7,
            "Digit8" => KeyCode::Digit8,
            "Digit9" => KeyCode::Digit9,
            "Equal" => KeyCode::Equal,
            "IntlBackslash" => KeyCode::IntlBackslash,
            "IntlRo" => KeyCode::IntlRo,
            "IntlYen" => KeyCode::IntlYen,
            "KeyA" => KeyCode::KeyA,
            "KeyB" => KeyCode::KeyB,
            "KeyC" => KeyCode::KeyC,
            "KeyD" => KeyCode::KeyD,
            "KeyE" => KeyCode::KeyE,
            "KeyF" => KeyCode::KeyF,
            "KeyG" => KeyCode::KeyG,
            "KeyH" => KeyCode::KeyH,
            "KeyI" => KeyCode::KeyI,
            "KeyJ" => KeyCode::KeyJ,
            "KeyK" => KeyCode::KeyK,
            "KeyL" => KeyCode::KeyL,
            "KeyM" => KeyCode::KeyM,
            "KeyN" => KeyCode::KeyN,
            "KeyO" => KeyCode::KeyO,
            "KeyP" => KeyCode::KeyP,
            "KeyQ" => KeyCode::KeyQ,
            "KeyR" => KeyCode::KeyR,
            "KeyS" => KeyCode::KeyS,
            "KeyT" => KeyCode::KeyT,
            "KeyU" => KeyCode::KeyU,
            "KeyV" => KeyCode::KeyV,
            "KeyW" => KeyCode::KeyW,
            "KeyX" => KeyCode::KeyX,
            "KeyY" => KeyCode::KeyY,
            "KeyZ" => KeyCode::KeyZ,
            "Minus" => KeyCode::Minus,
            "Period" => KeyCode::Period,
            "Quote" => KeyCode::Quote,
            "Semicolon" => KeyCode::Semicolon,
            "Slash" => KeyCode::Slash,
            "AltLeft" => KeyCode::AltLeft,
            "AltRight" => KeyCode::AltRight,
            "Backspace" => KeyCode::Backspace,
            "CapsLock" => KeyCode::CapsLock,
            "ContextMenu" => KeyCode::ContextMenu,
            "ControlLeft" => KeyCode::ControlLeft,
            "ControlRight" => KeyCode::ControlRight,
            "Enter" => KeyCode::Enter,
            "SuperLeft" => KeyCode::SuperLeft,
            "SuperRight" => KeyCode::SuperRight,
            "ShiftLeft" => KeyCode::ShiftLeft,
            "ShiftRight" => KeyCode::ShiftRight,
            "Space" => KeyCode::Space,
            "Tab" => KeyCode::Tab,
            "Delete" => KeyCode::Delete,
            "End" => KeyCode::End,
            "Home" => KeyCode::Home,
            "Insert" => KeyCode::Insert,
            "PageDown" => KeyCode::PageDown,
            "PageUp" => KeyCode::PageUp,
            "ArrowDown" => KeyCode::ArrowDown,
            "ArrowLeft" => KeyCode::ArrowLeft,
            "ArrowRight" => KeyCode::ArrowRight,
            "ArrowUp" => KeyCode::ArrowUp,
            "NumLock" => KeyCode::NumLock,
            "Numpad0" => KeyCode::Numpad0,
            "Numpad1" => KeyCode::Numpad1,
            "Numpad2" => KeyCode::Numpad2,
            "Numpad3" => KeyCode::Numpad3,
            "Numpad4" => KeyCode::Numpad4,
            "Numpad5" => KeyCode::Numpad5,
            "Numpad6" => KeyCode::Numpad6,
            "Numpad7" => KeyCode::Numpad7,
            "Numpad8" => KeyCode::Numpad8,
            "Numpad9" => KeyCode::Numpad9,
            "NumpadAdd" => KeyCode::NumpadAdd,
            "NumpadDecimal" => KeyCode::NumpadDecimal,
            "NumpadDivide" => KeyCode::NumpadDivide,
            "NumpadEnter" => KeyCode::NumpadEnter,
            "NumpadEqual" => KeyCode::NumpadEqual,
            "NumpadMultiply" => KeyCode::NumpadMultiply,
            "NumpadSubtract" => KeyCode::NumpadSubtract,
            "Escape" => KeyCode::Escape,
            "F1" => KeyCode::F1,
            "F2" => KeyCode::F2,
            "F3" => KeyCode::F3,
            "F4" => KeyCode::F4,
            "F5" => KeyCode::F5,
            "F6" => KeyCode::F6,
            "F7" => KeyCode::F7,
            "F8" => KeyCode::F8,
            "F9" => KeyCode::F9,
            "F10" => KeyCode::F10,
            "F11" => KeyCode::F11,
            "F12" => KeyCode::F12,
            "F13" => KeyCode::F13,
            "F14" => KeyCode::F14,
            "F15" => KeyCode::F15,
            "F16" => KeyCode::F16,
            "F17" => KeyCode::F17,
            "F18" => KeyCode::F18,
            "F19" => KeyCode::F19,
            "F20" => KeyCode::F20,
            "F21" => KeyCode::F21,
            "F22" => KeyCode::F22,
            "F23" => KeyCode::F23,
            "F24" => KeyCode::F24,
            "PrintScreen" => KeyCode::PrintScreen,
            "ScrollLock" => KeyCode::ScrollLock,
            "Pause" => KeyCode::Pause,
            _ => return None,
        })
    }
}

/// A key combined with modifier flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyCombo {
    #[serde(with = "key_code_serde")]
    pub key: KeyCode,
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
}

impl KeyCombo {
    const fn new(key: KeyCode) -> Self {
        Self {
            key,
            alt: false,
            ctrl: false,
            shift: false,
        }
    }

    const fn alt(key: KeyCode) -> Self {
        Self {
            key,
            alt: true,
            ctrl: false,
            shift: false,
        }
    }

    const fn ctrl(key: KeyCode) -> Self {
        Self {
            key,
            alt: false,
            ctrl: true,
            shift: false,
        }
    }
}

/// How a keybinding fires.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriggerMode {
    /// Fire once when the key is first pressed.
    OnPress,
    /// Fire every frame the key is held down.
    WhileHeld,
    /// Fire on both press (primary event) and release (paired event).
    PressAndRelease,
}

/// Names every rebindable keyboard action.
///
/// This is separate from [`InputEvent`] because `InputEvent` carries complex
/// runtime data and has many non-keyboard-triggered variants. Keeping this enum
/// lean makes the RON settings file human-readable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BindingAction {
    ToggleMenuWindow,
    ToggleInventoryWindow,
    ToggleEquipmentWindow,
    ToggleSkillTreeWindow,
    ToggleStatsWindow,
    ToggleFriendListWindow,
    ToggleGameSettingsWindow,
    ToggleInterfaceSettingsWindow,
    ToggleGraphicsSettingsWindow,
    ToggleAudioSettingsWindow,
    ToggleShowInterface,
    CloseTopWindow,
    ActivateHotbarSlot0,
    ActivateHotbarSlot1,
    ActivateHotbarSlot2,
    ActivateHotbarSlot3,
    ActivateHotbarSlot4,
    ActivateHotbarSlot5,
    ActivateHotbarSlot6,
    ActivateHotbarSlot7,
    ActivateHotbarSlot8,
    ActivateHotbarSlot9,
    #[cfg(feature = "debug")]
    ToggleMapsWindow,
    #[cfg(feature = "debug")]
    ToggleClientStateInspectorWindow,
    #[cfg(feature = "debug")]
    ToggleRenderOptionsWindow,
    #[cfg(feature = "debug")]
    ToggleProfilerWindow,
    #[cfg(feature = "debug")]
    ToggleCommandsWindow,
    #[cfg(feature = "debug")]
    TogglePacketInspectorWindow,
    #[cfg(feature = "debug")]
    ToggleDebugOverlay,
    #[cfg(feature = "debug")]
    CameraAccelerate,
    #[cfg(feature = "debug")]
    CameraMoveForward,
    #[cfg(feature = "debug")]
    CameraMoveBackward,
    #[cfg(feature = "debug")]
    CameraMoveLeft,
    #[cfg(feature = "debug")]
    CameraMoveRight,
    #[cfg(feature = "debug")]
    CameraMoveUp,
}

impl BindingAction {
    /// Convert this action to the [`InputEvent`] emitted on key press.
    pub fn to_press_event(self) -> InputEvent {
        match self {
            Self::ToggleMenuWindow => InputEvent::ToggleMenuWindow,
            Self::ToggleInventoryWindow => InputEvent::ToggleInventoryWindow,
            Self::ToggleEquipmentWindow => InputEvent::ToggleEquipmentWindow,
            Self::ToggleSkillTreeWindow => InputEvent::ToggleSkillTreeWindow,
            Self::ToggleStatsWindow => InputEvent::ToggleStatsWindow,
            Self::ToggleFriendListWindow => InputEvent::ToggleFriendListWindow,
            Self::ToggleGameSettingsWindow => InputEvent::ToggleGameSettingsWindow,
            Self::ToggleInterfaceSettingsWindow => InputEvent::ToggleInterfaceSettingsWindow,
            Self::ToggleGraphicsSettingsWindow => InputEvent::ToggleGraphicsSettingsWindow,
            Self::ToggleAudioSettingsWindow => InputEvent::ToggleAudioSettingsWindow,
            Self::ToggleShowInterface => InputEvent::ToggleShowInterface,
            Self::CloseTopWindow => InputEvent::CloseTopWindow,
            Self::ActivateHotbarSlot0 => InputEvent::ActivateHotbarSlot { slot: HotbarSlot(0) },
            Self::ActivateHotbarSlot1 => InputEvent::ActivateHotbarSlot { slot: HotbarSlot(1) },
            Self::ActivateHotbarSlot2 => InputEvent::ActivateHotbarSlot { slot: HotbarSlot(2) },
            Self::ActivateHotbarSlot3 => InputEvent::ActivateHotbarSlot { slot: HotbarSlot(3) },
            Self::ActivateHotbarSlot4 => InputEvent::ActivateHotbarSlot { slot: HotbarSlot(4) },
            Self::ActivateHotbarSlot5 => InputEvent::ActivateHotbarSlot { slot: HotbarSlot(5) },
            Self::ActivateHotbarSlot6 => InputEvent::ActivateHotbarSlot { slot: HotbarSlot(6) },
            Self::ActivateHotbarSlot7 => InputEvent::ActivateHotbarSlot { slot: HotbarSlot(7) },
            Self::ActivateHotbarSlot8 => InputEvent::ActivateHotbarSlot { slot: HotbarSlot(8) },
            Self::ActivateHotbarSlot9 => InputEvent::ActivateHotbarSlot { slot: HotbarSlot(9) },
            #[cfg(feature = "debug")]
            Self::ToggleMapsWindow => InputEvent::ToggleMapsWindow,
            #[cfg(feature = "debug")]
            Self::ToggleClientStateInspectorWindow => InputEvent::ToggleClientStateInspectorWindow,
            #[cfg(feature = "debug")]
            Self::ToggleRenderOptionsWindow => InputEvent::ToggleRenderOptionsWindow,
            #[cfg(feature = "debug")]
            Self::ToggleProfilerWindow => InputEvent::ToggleProfilerWindow,
            #[cfg(feature = "debug")]
            Self::ToggleCommandsWindow => InputEvent::ToggleCommandsWindow,
            #[cfg(feature = "debug")]
            Self::TogglePacketInspectorWindow => InputEvent::TogglePacketInspectorWindow,
            #[cfg(feature = "debug")]
            Self::ToggleDebugOverlay => InputEvent::ToggleDebugOverlay,
            #[cfg(feature = "debug")]
            Self::CameraAccelerate => InputEvent::CameraAccelerate,
            #[cfg(feature = "debug")]
            Self::CameraMoveForward => InputEvent::CameraMoveForward,
            #[cfg(feature = "debug")]
            Self::CameraMoveBackward => InputEvent::CameraMoveBackward,
            #[cfg(feature = "debug")]
            Self::CameraMoveLeft => InputEvent::CameraMoveLeft,
            #[cfg(feature = "debug")]
            Self::CameraMoveRight => InputEvent::CameraMoveRight,
            #[cfg(feature = "debug")]
            Self::CameraMoveUp => InputEvent::CameraMoveUp,
        }
    }

    /// Convert this action to the [`InputEvent`] emitted on key release, if
    /// any.
    pub fn to_release_event(self) -> Option<InputEvent> {
        match self {
            Self::ActivateHotbarSlot0 => Some(InputEvent::StopSkill { slot: HotbarSlot(0) }),
            Self::ActivateHotbarSlot1 => Some(InputEvent::StopSkill { slot: HotbarSlot(1) }),
            Self::ActivateHotbarSlot2 => Some(InputEvent::StopSkill { slot: HotbarSlot(2) }),
            Self::ActivateHotbarSlot3 => Some(InputEvent::StopSkill { slot: HotbarSlot(3) }),
            Self::ActivateHotbarSlot4 => Some(InputEvent::StopSkill { slot: HotbarSlot(4) }),
            Self::ActivateHotbarSlot5 => Some(InputEvent::StopSkill { slot: HotbarSlot(5) }),
            Self::ActivateHotbarSlot6 => Some(InputEvent::StopSkill { slot: HotbarSlot(6) }),
            Self::ActivateHotbarSlot7 => Some(InputEvent::StopSkill { slot: HotbarSlot(7) }),
            Self::ActivateHotbarSlot8 => Some(InputEvent::StopSkill { slot: HotbarSlot(8) }),
            Self::ActivateHotbarSlot9 => Some(InputEvent::StopSkill { slot: HotbarSlot(9) }),
            #[cfg(feature = "debug")]
            Self::CameraAccelerate => Some(InputEvent::CameraDecelerate),
            _ => None,
        }
    }

    /// Whether this action requires the debug camera to be active.
    #[cfg(feature = "debug")]
    pub fn requires_debug_camera(self) -> bool {
        matches!(
            self,
            Self::CameraAccelerate
                | Self::CameraMoveForward
                | Self::CameraMoveBackward
                | Self::CameraMoveLeft
                | Self::CameraMoveRight
                | Self::CameraMoveUp
        )
    }

    /// Human-readable display name for this action.
    #[cfg(feature = "debug")]
    pub fn display_name(self) -> &'static str {
        match self {
            Self::ToggleMenuWindow => "Toggle Menu",
            Self::ToggleInventoryWindow => "Toggle Inventory",
            Self::ToggleEquipmentWindow => "Toggle Equipment",
            Self::ToggleSkillTreeWindow => "Toggle Skill Tree",
            Self::ToggleStatsWindow => "Toggle Stats",
            Self::ToggleFriendListWindow => "Toggle Friend List",
            Self::ToggleGameSettingsWindow => "Toggle Game Settings",
            Self::ToggleInterfaceSettingsWindow => "Toggle Interface Settings",
            Self::ToggleGraphicsSettingsWindow => "Toggle Graphics Settings",
            Self::ToggleAudioSettingsWindow => "Toggle Audio Settings",
            Self::ToggleShowInterface => "Toggle Interface Visibility",
            Self::CloseTopWindow => "Close Top Window",
            Self::ActivateHotbarSlot0 => "Hotbar Slot 1",
            Self::ActivateHotbarSlot1 => "Hotbar Slot 2",
            Self::ActivateHotbarSlot2 => "Hotbar Slot 3",
            Self::ActivateHotbarSlot3 => "Hotbar Slot 4",
            Self::ActivateHotbarSlot4 => "Hotbar Slot 5",
            Self::ActivateHotbarSlot5 => "Hotbar Slot 6",
            Self::ActivateHotbarSlot6 => "Hotbar Slot 7",
            Self::ActivateHotbarSlot7 => "Hotbar Slot 8",
            Self::ActivateHotbarSlot8 => "Hotbar Slot 9",
            Self::ActivateHotbarSlot9 => "Hotbar Slot 10",
            Self::ToggleMapsWindow => "Toggle Maps Window",
            Self::ToggleClientStateInspectorWindow => "Toggle Client Inspector",
            Self::ToggleRenderOptionsWindow => "Toggle Render Options",
            Self::ToggleProfilerWindow => "Toggle Profiler",
            Self::ToggleCommandsWindow => "Toggle Commands",
            Self::TogglePacketInspectorWindow => "Toggle Packet Inspector",
            Self::ToggleDebugOverlay => "Toggle Debug Overlay",
            Self::CameraAccelerate => "Camera Accelerate",
            Self::CameraMoveForward => "Camera Forward",
            Self::CameraMoveBackward => "Camera Backward",
            Self::CameraMoveLeft => "Camera Left",
            Self::CameraMoveRight => "Camera Right",
            Self::CameraMoveUp => "Camera Up",
        }
    }

    /// Category for grouping in the keybinding editor.
    #[cfg(feature = "debug")]
    pub fn category(self) -> &'static str {
        match self {
            Self::ToggleMenuWindow
            | Self::ToggleInventoryWindow
            | Self::ToggleEquipmentWindow
            | Self::ToggleSkillTreeWindow
            | Self::ToggleStatsWindow
            | Self::ToggleFriendListWindow
            | Self::ToggleShowInterface
            | Self::CloseTopWindow => "Window",
            Self::ToggleGameSettingsWindow
            | Self::ToggleInterfaceSettingsWindow
            | Self::ToggleGraphicsSettingsWindow
            | Self::ToggleAudioSettingsWindow => "Settings",
            Self::ActivateHotbarSlot0
            | Self::ActivateHotbarSlot1
            | Self::ActivateHotbarSlot2
            | Self::ActivateHotbarSlot3
            | Self::ActivateHotbarSlot4
            | Self::ActivateHotbarSlot5
            | Self::ActivateHotbarSlot6
            | Self::ActivateHotbarSlot7
            | Self::ActivateHotbarSlot8
            | Self::ActivateHotbarSlot9 => "Hotbar",
            Self::ToggleMapsWindow
            | Self::ToggleClientStateInspectorWindow
            | Self::ToggleRenderOptionsWindow
            | Self::ToggleProfilerWindow
            | Self::ToggleCommandsWindow
            | Self::TogglePacketInspectorWindow
            | Self::ToggleDebugOverlay => "Debug",
            Self::CameraAccelerate
            | Self::CameraMoveForward
            | Self::CameraMoveBackward
            | Self::CameraMoveLeft
            | Self::CameraMoveRight
            | Self::CameraMoveUp => "Camera",
        }
    }

    /// Whether this is a debug-only action.
    #[cfg(feature = "debug")]
    pub fn is_debug_only(self) -> bool {
        matches!(
            self,
            Self::ToggleMapsWindow
                | Self::ToggleClientStateInspectorWindow
                | Self::ToggleRenderOptionsWindow
                | Self::ToggleProfilerWindow
                | Self::ToggleCommandsWindow
                | Self::TogglePacketInspectorWindow
                | Self::ToggleDebugOverlay
                | Self::CameraAccelerate
                | Self::CameraMoveForward
                | Self::CameraMoveBackward
                | Self::CameraMoveLeft
                | Self::CameraMoveRight
                | Self::CameraMoveUp
        )
    }

    /// The exclusive binding mode for this action.
    #[cfg(feature = "debug")]
    pub fn binding_mode(self) -> &'static str {
        if self.requires_debug_camera() {
            "DebugCamera"
        } else {
            "Normal"
        }
    }
}

/// A single keybinding entry.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Keybinding {
    pub combo: KeyCombo,
    pub action: BindingAction,
    pub trigger: TriggerMode,
}

/// Efficient per-frame lookup: keybindings grouped by their primary key code.
pub type KeybindingLookup = HashMap<KeyCode, Vec<Keybinding>>;

/// Persistent keybinding configuration.
#[derive(Clone, Serialize, Deserialize)]
pub struct KeybindingSettings {
    pub bindings: Vec<Keybinding>,
}

impl KeybindingSettings {
    const FILE_NAME: &'static str = "client/keybinding_settings.ron";

    pub fn new() -> Self {
        Self::load().unwrap_or_else(|| {
            #[cfg(feature = "debug")]
            print_debug!("failed to load keybinding settings from {}", Self::FILE_NAME.magenta());
            Default::default()
        })
    }

    pub fn load() -> Option<Self> {
        #[cfg(feature = "debug")]
        print_debug!("loading keybinding settings from {}", Self::FILE_NAME.magenta());
        std::fs::read_to_string(Self::FILE_NAME)
            .ok()
            .and_then(|data| ron::from_str(&data).ok())
    }

    pub fn save(&self) {
        #[cfg(feature = "debug")]
        print_debug!("saving keybinding settings to {}", Self::FILE_NAME.magenta());

        let data = ron::ser::to_string_pretty(self, PrettyConfig::new()).unwrap();

        if let Err(_error) = std::fs::write(Self::FILE_NAME, data) {
            #[cfg(feature = "debug")]
            print_debug!(
                "failed to save keybinding settings to {}: {:?}",
                Self::FILE_NAME.magenta(),
                _error.red()
            );
        }
    }

    /// Build a lookup table grouped by primary key code for efficient per-frame
    /// checking.
    pub fn build_lookup(&self) -> KeybindingLookup {
        let mut map: KeybindingLookup = HashMap::new();
        for binding in &self.bindings {
            map.entry(binding.combo.key).or_default().push(*binding);
        }
        map
    }

    /// Convert all bindings to display entries for the debug overlay.
    #[cfg(feature = "debug")]
    pub fn to_display_entries(&self) -> Vec<korangar_debug::overlay::KeybindingDisplayEntry> {
        self.bindings
            .iter()
            .map(|b| korangar_debug::overlay::KeybindingDisplayEntry {
                action: b.action.display_name().to_owned(),
                key: format!("{:?}", b.combo.key),
                alt: b.combo.alt,
                ctrl: b.combo.ctrl,
                shift: b.combo.shift,
                trigger: format!("{:?}", b.trigger),
                debug_only: b.action.is_debug_only(),
                category: b.action.category().to_owned(),
                mode: b.action.binding_mode().to_owned(),
            })
            .collect()
    }

    /// Update the key combo of a binding at the given index.
    #[cfg(feature = "debug")]
    pub fn update_key(&mut self, index: usize, new_key: &str, alt: bool, ctrl: bool, shift: bool) -> bool {
        if let Some(key_code) = key_code_serde::parse_key_code(new_key) {
            if let Some(binding) = self.bindings.get_mut(index) {
                binding.combo = KeyCombo {
                    key: key_code,
                    alt,
                    ctrl,
                    shift,
                };
                return true;
            }
        }
        false
    }

    /// Clear the key combo of a binding at the given index by setting it to
    /// an unbound placeholder key.
    #[cfg(feature = "debug")]
    pub fn clear_key(&mut self, index: usize) {
        if let Some(binding) = self.bindings.get_mut(index) {
            binding.combo = KeyCombo {
                key: KeyCode::F24,
                alt: false,
                ctrl: false,
                shift: false,
            };
        }
    }

    /// Reset a single binding at the given index to its default key combo.
    #[cfg(feature = "debug")]
    pub fn reset_key(&mut self, index: usize) {
        let defaults = Self::default();
        if let (Some(binding), Some(default)) = (self.bindings.get_mut(index), defaults.bindings.get(index)) {
            binding.combo = default.combo;
        }
    }
}

impl Default for KeybindingSettings {
    fn default() -> Self {
        Self {
            bindings: vec![
                // Window toggles
                Keybinding {
                    combo: KeyCombo::new(KeyCode::Escape),
                    action: BindingAction::ToggleMenuWindow,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::alt(KeyCode::KeyE),
                    action: BindingAction::ToggleInventoryWindow,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::alt(KeyCode::KeyS),
                    action: BindingAction::ToggleSkillTreeWindow,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::alt(KeyCode::KeyA),
                    action: BindingAction::ToggleStatsWindow,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::alt(KeyCode::KeyZ),
                    action: BindingAction::ToggleFriendListWindow,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::alt(KeyCode::KeyQ),
                    action: BindingAction::ToggleEquipmentWindow,
                    trigger: TriggerMode::OnPress,
                },
                // Settings toggles
                Keybinding {
                    combo: KeyCombo::ctrl(KeyCode::KeyS),
                    action: BindingAction::ToggleGameSettingsWindow,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::ctrl(KeyCode::KeyI),
                    action: BindingAction::ToggleInterfaceSettingsWindow,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::ctrl(KeyCode::KeyG),
                    action: BindingAction::ToggleGraphicsSettingsWindow,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::ctrl(KeyCode::KeyA),
                    action: BindingAction::ToggleAudioSettingsWindow,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::ctrl(KeyCode::KeyH),
                    action: BindingAction::ToggleShowInterface,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::ctrl(KeyCode::KeyQ),
                    action: BindingAction::CloseTopWindow,
                    trigger: TriggerMode::OnPress,
                },
                // Skill hotbar (keys 1-9, 0)
                Keybinding {
                    combo: KeyCombo::new(KeyCode::Digit1),
                    action: BindingAction::ActivateHotbarSlot0,
                    trigger: TriggerMode::PressAndRelease,
                },
                Keybinding {
                    combo: KeyCombo::new(KeyCode::Digit2),
                    action: BindingAction::ActivateHotbarSlot1,
                    trigger: TriggerMode::PressAndRelease,
                },
                Keybinding {
                    combo: KeyCombo::new(KeyCode::Digit3),
                    action: BindingAction::ActivateHotbarSlot2,
                    trigger: TriggerMode::PressAndRelease,
                },
                Keybinding {
                    combo: KeyCombo::new(KeyCode::Digit4),
                    action: BindingAction::ActivateHotbarSlot3,
                    trigger: TriggerMode::PressAndRelease,
                },
                Keybinding {
                    combo: KeyCombo::new(KeyCode::Digit5),
                    action: BindingAction::ActivateHotbarSlot4,
                    trigger: TriggerMode::PressAndRelease,
                },
                Keybinding {
                    combo: KeyCombo::new(KeyCode::Digit6),
                    action: BindingAction::ActivateHotbarSlot5,
                    trigger: TriggerMode::PressAndRelease,
                },
                Keybinding {
                    combo: KeyCombo::new(KeyCode::Digit7),
                    action: BindingAction::ActivateHotbarSlot6,
                    trigger: TriggerMode::PressAndRelease,
                },
                Keybinding {
                    combo: KeyCombo::new(KeyCode::Digit8),
                    action: BindingAction::ActivateHotbarSlot7,
                    trigger: TriggerMode::PressAndRelease,
                },
                Keybinding {
                    combo: KeyCombo::new(KeyCode::Digit9),
                    action: BindingAction::ActivateHotbarSlot8,
                    trigger: TriggerMode::PressAndRelease,
                },
                Keybinding {
                    combo: KeyCombo::new(KeyCode::Digit0),
                    action: BindingAction::ActivateHotbarSlot9,
                    trigger: TriggerMode::PressAndRelease,
                },
                // Debug-only bindings
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::ctrl(KeyCode::KeyM),
                    action: BindingAction::ToggleMapsWindow,
                    trigger: TriggerMode::OnPress,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::ctrl(KeyCode::KeyJ),
                    action: BindingAction::ToggleClientStateInspectorWindow,
                    trigger: TriggerMode::OnPress,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::ctrl(KeyCode::KeyR),
                    action: BindingAction::ToggleRenderOptionsWindow,
                    trigger: TriggerMode::OnPress,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::ctrl(KeyCode::KeyP),
                    action: BindingAction::ToggleProfilerWindow,
                    trigger: TriggerMode::OnPress,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::ctrl(KeyCode::KeyO),
                    action: BindingAction::ToggleCommandsWindow,
                    trigger: TriggerMode::OnPress,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::ctrl(KeyCode::KeyN),
                    action: BindingAction::TogglePacketInspectorWindow,
                    trigger: TriggerMode::OnPress,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::new(KeyCode::F12),
                    action: BindingAction::ToggleDebugOverlay,
                    trigger: TriggerMode::OnPress,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::new(KeyCode::ShiftLeft),
                    action: BindingAction::CameraAccelerate,
                    trigger: TriggerMode::PressAndRelease,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::new(KeyCode::KeyW),
                    action: BindingAction::CameraMoveForward,
                    trigger: TriggerMode::WhileHeld,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::new(KeyCode::KeyS),
                    action: BindingAction::CameraMoveBackward,
                    trigger: TriggerMode::WhileHeld,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::new(KeyCode::KeyA),
                    action: BindingAction::CameraMoveLeft,
                    trigger: TriggerMode::WhileHeld,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::new(KeyCode::KeyD),
                    action: BindingAction::CameraMoveRight,
                    trigger: TriggerMode::WhileHeld,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::new(KeyCode::Space),
                    action: BindingAction::CameraMoveUp,
                    trigger: TriggerMode::WhileHeld,
                },
            ],
        }
    }
}

impl Drop for KeybindingSettings {
    fn drop(&mut self) {
        self.save();
    }
}
