use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::types::{InputKeyCode, key_code_serde};

/// A key combined with modifier flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyCombo {
    #[serde(with = "key_code_serde")]
    pub key: InputKeyCode,
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
}

impl KeyCombo {
    pub const fn new(key: InputKeyCode) -> Self {
        Self {
            key,
            alt: false,
            ctrl: false,
            shift: false,
        }
    }

    pub const fn alt(key: InputKeyCode) -> Self {
        Self {
            key,
            alt: true,
            ctrl: false,
            shift: false,
        }
    }

    pub const fn ctrl(key: InputKeyCode) -> Self {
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
/// This is the semantic action layer — it describes *what the user wants to do*,
/// not *how they did it*. The main crate maps these to `InputEvent`s which carry
/// runtime data (e.g., `HotbarSlot`). Keeping this enum lean makes the RON
/// settings file human-readable.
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

    /// Whether this action has a paired release event.
    pub fn has_release_event(self) -> bool {
        matches!(
            self,
            Self::ActivateHotbarSlot0
                | Self::ActivateHotbarSlot1
                | Self::ActivateHotbarSlot2
                | Self::ActivateHotbarSlot3
                | Self::ActivateHotbarSlot4
                | Self::ActivateHotbarSlot5
                | Self::ActivateHotbarSlot6
                | Self::ActivateHotbarSlot7
                | Self::ActivateHotbarSlot8
                | Self::ActivateHotbarSlot9
        ) || {
            #[cfg(feature = "debug")]
            { matches!(self, Self::CameraAccelerate) }
            #[cfg(not(feature = "debug"))]
            { false }
        }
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
        if self.requires_debug_camera() { "DebugCamera" } else { "Normal" }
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
pub type KeybindingLookup = HashMap<InputKeyCode, Vec<Keybinding>>;

/// Persistent keybinding configuration (data only — file I/O in the main crate).
#[derive(Clone, Serialize, Deserialize)]
pub struct KeybindingSettings {
    pub bindings: Vec<Keybinding>,
}

impl KeybindingSettings {
    /// Build a lookup table grouped by primary key code for efficient per-frame
    /// checking.
    pub fn build_lookup(&self) -> KeybindingLookup {
        let mut map: KeybindingLookup = HashMap::new();
        for binding in &self.bindings {
            map.entry(binding.combo.key).or_default().push(*binding);
        }
        map
    }

    /// Update the key combo of a binding at the given index.
    pub fn update_key(&mut self, index: usize, new_key: &str, alt: bool, ctrl: bool, shift: bool) -> bool {
        if let Some(key_code) = InputKeyCode::from_name(new_key) {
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
    pub fn clear_key(&mut self, index: usize) {
        if let Some(binding) = self.bindings.get_mut(index) {
            binding.combo = KeyCombo {
                key: InputKeyCode::F24,
                alt: false,
                ctrl: false,
                shift: false,
            };
        }
    }

    /// Reset a single binding at the given index to its default key combo.
    pub fn reset_key(&mut self, index: usize) {
        let defaults = Self::default();
        if let (Some(binding), Some(default)) = (self.bindings.get_mut(index), defaults.bindings.get(index)) {
            binding.combo = default.combo;
        }
    }
}

impl Default for KeybindingSettings {
    fn default() -> Self {
        use InputKeyCode::*;

        Self {
            bindings: vec![
                // Window toggles
                Keybinding {
                    combo: KeyCombo::new(Escape),
                    action: BindingAction::ToggleMenuWindow,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::alt(KeyE),
                    action: BindingAction::ToggleInventoryWindow,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::alt(KeyS),
                    action: BindingAction::ToggleSkillTreeWindow,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::alt(KeyA),
                    action: BindingAction::ToggleStatsWindow,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::alt(KeyZ),
                    action: BindingAction::ToggleFriendListWindow,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::alt(KeyQ),
                    action: BindingAction::ToggleEquipmentWindow,
                    trigger: TriggerMode::OnPress,
                },
                // Settings toggles
                Keybinding {
                    combo: KeyCombo::ctrl(KeyS),
                    action: BindingAction::ToggleGameSettingsWindow,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::ctrl(KeyI),
                    action: BindingAction::ToggleInterfaceSettingsWindow,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::ctrl(KeyG),
                    action: BindingAction::ToggleGraphicsSettingsWindow,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::ctrl(KeyA),
                    action: BindingAction::ToggleAudioSettingsWindow,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::ctrl(KeyH),
                    action: BindingAction::ToggleShowInterface,
                    trigger: TriggerMode::OnPress,
                },
                Keybinding {
                    combo: KeyCombo::ctrl(KeyQ),
                    action: BindingAction::CloseTopWindow,
                    trigger: TriggerMode::OnPress,
                },
                // Skill hotbar (keys 1-9, 0)
                Keybinding {
                    combo: KeyCombo::new(Digit1),
                    action: BindingAction::ActivateHotbarSlot0,
                    trigger: TriggerMode::PressAndRelease,
                },
                Keybinding {
                    combo: KeyCombo::new(Digit2),
                    action: BindingAction::ActivateHotbarSlot1,
                    trigger: TriggerMode::PressAndRelease,
                },
                Keybinding {
                    combo: KeyCombo::new(Digit3),
                    action: BindingAction::ActivateHotbarSlot2,
                    trigger: TriggerMode::PressAndRelease,
                },
                Keybinding {
                    combo: KeyCombo::new(Digit4),
                    action: BindingAction::ActivateHotbarSlot3,
                    trigger: TriggerMode::PressAndRelease,
                },
                Keybinding {
                    combo: KeyCombo::new(Digit5),
                    action: BindingAction::ActivateHotbarSlot4,
                    trigger: TriggerMode::PressAndRelease,
                },
                Keybinding {
                    combo: KeyCombo::new(Digit6),
                    action: BindingAction::ActivateHotbarSlot5,
                    trigger: TriggerMode::PressAndRelease,
                },
                Keybinding {
                    combo: KeyCombo::new(Digit7),
                    action: BindingAction::ActivateHotbarSlot6,
                    trigger: TriggerMode::PressAndRelease,
                },
                Keybinding {
                    combo: KeyCombo::new(Digit8),
                    action: BindingAction::ActivateHotbarSlot7,
                    trigger: TriggerMode::PressAndRelease,
                },
                Keybinding {
                    combo: KeyCombo::new(Digit9),
                    action: BindingAction::ActivateHotbarSlot8,
                    trigger: TriggerMode::PressAndRelease,
                },
                Keybinding {
                    combo: KeyCombo::new(Digit0),
                    action: BindingAction::ActivateHotbarSlot9,
                    trigger: TriggerMode::PressAndRelease,
                },
                // Debug-only bindings
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::ctrl(KeyM),
                    action: BindingAction::ToggleMapsWindow,
                    trigger: TriggerMode::OnPress,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::ctrl(KeyJ),
                    action: BindingAction::ToggleClientStateInspectorWindow,
                    trigger: TriggerMode::OnPress,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::ctrl(KeyR),
                    action: BindingAction::ToggleRenderOptionsWindow,
                    trigger: TriggerMode::OnPress,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::ctrl(KeyP),
                    action: BindingAction::ToggleProfilerWindow,
                    trigger: TriggerMode::OnPress,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::ctrl(KeyO),
                    action: BindingAction::ToggleCommandsWindow,
                    trigger: TriggerMode::OnPress,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::ctrl(KeyN),
                    action: BindingAction::TogglePacketInspectorWindow,
                    trigger: TriggerMode::OnPress,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::new(F12),
                    action: BindingAction::ToggleDebugOverlay,
                    trigger: TriggerMode::OnPress,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::new(ShiftLeft),
                    action: BindingAction::CameraAccelerate,
                    trigger: TriggerMode::PressAndRelease,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::new(KeyW),
                    action: BindingAction::CameraMoveForward,
                    trigger: TriggerMode::WhileHeld,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::new(KeyS),
                    action: BindingAction::CameraMoveBackward,
                    trigger: TriggerMode::WhileHeld,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::new(KeyA),
                    action: BindingAction::CameraMoveLeft,
                    trigger: TriggerMode::WhileHeld,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::new(KeyD),
                    action: BindingAction::CameraMoveRight,
                    trigger: TriggerMode::WhileHeld,
                },
                #[cfg(feature = "debug")]
                Keybinding {
                    combo: KeyCombo::new(Space),
                    action: BindingAction::CameraMoveUp,
                    trigger: TriggerMode::WhileHeld,
                },
            ],
        }
    }
}

/// Resolved binding event: an action with its press/release state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BindingEvent {
    pub action: BindingAction,
    pub pressed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_bindings_have_no_duplicate_combos() {
        let settings = KeybindingSettings::default();
        let mut seen = std::collections::HashSet::new();
        for binding in &settings.bindings {
            assert!(
                seen.insert((binding.combo, binding.action)),
                "duplicate binding: {:?} -> {:?}",
                binding.combo,
                binding.action
            );
        }
    }

    #[test]
    fn build_lookup_groups_by_key() {
        let settings = KeybindingSettings::default();
        let lookup = settings.build_lookup();

        // Escape should have exactly one binding (ToggleMenuWindow).
        let esc_bindings = lookup.get(&InputKeyCode::Escape).unwrap();
        assert_eq!(esc_bindings.len(), 1);
        assert_eq!(esc_bindings[0].action, BindingAction::ToggleMenuWindow);
    }

    #[test]
    fn hotbar_bindings_use_press_and_release() {
        let settings = KeybindingSettings::default();
        for binding in &settings.bindings {
            if matches!(
                binding.action,
                BindingAction::ActivateHotbarSlot0
                    | BindingAction::ActivateHotbarSlot1
                    | BindingAction::ActivateHotbarSlot2
                    | BindingAction::ActivateHotbarSlot3
                    | BindingAction::ActivateHotbarSlot4
                    | BindingAction::ActivateHotbarSlot5
                    | BindingAction::ActivateHotbarSlot6
                    | BindingAction::ActivateHotbarSlot7
                    | BindingAction::ActivateHotbarSlot8
                    | BindingAction::ActivateHotbarSlot9
            ) {
                assert_eq!(
                    binding.trigger,
                    TriggerMode::PressAndRelease,
                    "hotbar action {:?} should use PressAndRelease",
                    binding.action
                );
            }
        }
    }

    #[test]
    fn hotbar_actions_have_release_events() {
        assert!(BindingAction::ActivateHotbarSlot0.has_release_event());
        assert!(BindingAction::ActivateHotbarSlot9.has_release_event());
    }

    #[test]
    fn window_toggle_actions_have_no_release_events() {
        assert!(!BindingAction::ToggleMenuWindow.has_release_event());
        assert!(!BindingAction::ToggleInventoryWindow.has_release_event());
        assert!(!BindingAction::CloseTopWindow.has_release_event());
    }

    #[test]
    fn serialization_round_trip() {
        let settings = KeybindingSettings::default();
        let data = ron::ser::to_string_pretty(&settings, ron::ser::PrettyConfig::new()).unwrap();
        let loaded: KeybindingSettings = ron::from_str(&data).unwrap();
        assert_eq!(settings.bindings.len(), loaded.bindings.len());
        for (a, b) in settings.bindings.iter().zip(loaded.bindings.iter()) {
            assert_eq!(a.combo, b.combo);
            assert_eq!(a.action, b.action);
            assert_eq!(a.trigger, b.trigger);
        }
    }

    #[test]
    fn update_key_changes_combo() {
        let mut settings = KeybindingSettings::default();
        let original = settings.bindings[0].combo;
        assert!(settings.update_key(0, "KeyA", false, false, false));
        assert_ne!(settings.bindings[0].combo, original);
        assert_eq!(settings.bindings[0].combo.key, InputKeyCode::KeyA);
    }

    #[test]
    fn update_key_invalid_name_returns_false() {
        let mut settings = KeybindingSettings::default();
        assert!(!settings.update_key(0, "NotAKey", false, false, false));
    }

    #[test]
    fn clear_key_sets_f24() {
        let mut settings = KeybindingSettings::default();
        settings.clear_key(0);
        assert_eq!(settings.bindings[0].combo.key, InputKeyCode::F24);
    }

    #[test]
    fn reset_key_restores_default() {
        let mut settings = KeybindingSettings::default();
        let original = settings.bindings[0].combo;
        settings.update_key(0, "KeyZ", true, true, true);
        settings.reset_key(0);
        assert_eq!(settings.bindings[0].combo, original);
    }
}
