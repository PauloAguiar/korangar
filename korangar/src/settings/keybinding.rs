//! Keybinding settings — re-exports core types from `korangar-input` and adds
//! file I/O (load/save) and the `BindingAction → InputEvent` mapping.

#[cfg(feature = "debug")]
use korangar_debug::logging::{Colorize, print_debug};
use korangar_simulation::HotbarSlot;
use ron::ser::PrettyConfig;

// Re-export all keybinding types from the input crate.
pub use korangar_input::{BindingAction, KeybindingLookup, KeybindingSettings};

#[cfg(feature = "debug")]
use crate::input::CameraEvent;
use crate::input::{GameEvent, InputEvent, UiEvent};

/// Persistent keybinding settings wrapper that adds file I/O on top of
/// `korangar_input::KeybindingSettings`.
pub struct PersistentKeybindingSettings {
    pub inner: KeybindingSettings,
}

impl PersistentKeybindingSettings {
    const FILE_NAME: &'static str = "client/keybinding_settings.ron";

    pub fn new() -> Self {
        let mut inner = Self::load().unwrap_or_else(|| {
            #[cfg(feature = "debug")]
            print_debug!("failed to load keybinding settings from {}", Self::FILE_NAME.magenta());
            KeybindingSettings::default()
        });

        // Merge any default bindings whose actions are missing from the loaded
        // settings. This ensures newly added bindings (especially debug-only
        // ones) are available even when loading an older settings file.
        let defaults = KeybindingSettings::default();
        for default_binding in &defaults.bindings {
            if !inner.bindings.iter().any(|b| b.action == default_binding.action) {
                inner.bindings.push(*default_binding);
            }
        }

        Self { inner }
    }

    fn load() -> Option<KeybindingSettings> {
        #[cfg(feature = "debug")]
        print_debug!("loading keybinding settings from {}", Self::FILE_NAME.magenta());
        std::fs::read_to_string(Self::FILE_NAME)
            .ok()
            .and_then(|data| ron::from_str(&data).ok())
    }

    pub fn save(&self) {
        #[cfg(feature = "debug")]
        print_debug!("saving keybinding settings to {}", Self::FILE_NAME.magenta());

        let data = ron::ser::to_string_pretty(&self.inner, PrettyConfig::new()).unwrap();

        if let Err(_error) = std::fs::write(Self::FILE_NAME, data) {
            #[cfg(feature = "debug")]
            print_debug!(
                "failed to save keybinding settings to {}: {:?}",
                Self::FILE_NAME.magenta(),
                _error.red()
            );
        }
    }
}

impl Drop for PersistentKeybindingSettings {
    fn drop(&mut self) {
        self.save();
    }
}

impl std::ops::Deref for PersistentKeybindingSettings {
    type Target = KeybindingSettings;

    fn deref(&self) -> &KeybindingSettings {
        &self.inner
    }
}

impl std::ops::DerefMut for PersistentKeybindingSettings {
    fn deref_mut(&mut self) -> &mut KeybindingSettings {
        &mut self.inner
    }
}

/// Convert a `BindingAction` press into the corresponding `InputEvent`.
pub fn binding_action_to_press_event(action: BindingAction) -> InputEvent {
    match action {
        BindingAction::ToggleMenuWindow => InputEvent::Ui(UiEvent::ToggleMenuWindow),
        BindingAction::ToggleInventoryWindow => InputEvent::Ui(UiEvent::ToggleInventoryWindow),
        BindingAction::ToggleEquipmentWindow => InputEvent::Ui(UiEvent::ToggleEquipmentWindow),
        BindingAction::ToggleSkillTreeWindow => InputEvent::Ui(UiEvent::ToggleSkillTreeWindow),
        BindingAction::ToggleStatsWindow => InputEvent::Ui(UiEvent::ToggleStatsWindow),
        BindingAction::ToggleFriendListWindow => InputEvent::Ui(UiEvent::ToggleFriendListWindow),
        BindingAction::ToggleGameSettingsWindow => InputEvent::Ui(UiEvent::ToggleGameSettingsWindow),
        BindingAction::ToggleInterfaceSettingsWindow => InputEvent::Ui(UiEvent::ToggleInterfaceSettingsWindow),
        BindingAction::ToggleGraphicsSettingsWindow => InputEvent::Ui(UiEvent::ToggleGraphicsSettingsWindow),
        BindingAction::ToggleAudioSettingsWindow => InputEvent::Ui(UiEvent::ToggleAudioSettingsWindow),
        BindingAction::ToggleShowInterface => InputEvent::Ui(UiEvent::ToggleShowInterface),
        BindingAction::CloseTopWindow => InputEvent::Ui(UiEvent::CloseTopWindow),
        BindingAction::ActivateHotbarSlot0 => InputEvent::Game(GameEvent::ActivateHotbarSlot { slot: HotbarSlot(0) }),
        BindingAction::ActivateHotbarSlot1 => InputEvent::Game(GameEvent::ActivateHotbarSlot { slot: HotbarSlot(1) }),
        BindingAction::ActivateHotbarSlot2 => InputEvent::Game(GameEvent::ActivateHotbarSlot { slot: HotbarSlot(2) }),
        BindingAction::ActivateHotbarSlot3 => InputEvent::Game(GameEvent::ActivateHotbarSlot { slot: HotbarSlot(3) }),
        BindingAction::ActivateHotbarSlot4 => InputEvent::Game(GameEvent::ActivateHotbarSlot { slot: HotbarSlot(4) }),
        BindingAction::ActivateHotbarSlot5 => InputEvent::Game(GameEvent::ActivateHotbarSlot { slot: HotbarSlot(5) }),
        BindingAction::ActivateHotbarSlot6 => InputEvent::Game(GameEvent::ActivateHotbarSlot { slot: HotbarSlot(6) }),
        BindingAction::ActivateHotbarSlot7 => InputEvent::Game(GameEvent::ActivateHotbarSlot { slot: HotbarSlot(7) }),
        BindingAction::ActivateHotbarSlot8 => InputEvent::Game(GameEvent::ActivateHotbarSlot { slot: HotbarSlot(8) }),
        BindingAction::ActivateHotbarSlot9 => InputEvent::Game(GameEvent::ActivateHotbarSlot { slot: HotbarSlot(9) }),
        #[cfg(feature = "debug")]
        BindingAction::ToggleMapsWindow => InputEvent::Ui(UiEvent::ToggleMapsWindow),
        #[cfg(feature = "debug")]
        BindingAction::ToggleClientStateInspectorWindow => InputEvent::Ui(UiEvent::ToggleClientStateInspectorWindow),
        #[cfg(feature = "debug")]
        BindingAction::ToggleRenderOptionsWindow => InputEvent::Ui(UiEvent::ToggleRenderOptionsWindow),
        #[cfg(feature = "debug")]
        BindingAction::ToggleProfilerWindow => InputEvent::Ui(UiEvent::ToggleProfilerWindow),
        #[cfg(feature = "debug")]
        BindingAction::ToggleCommandsWindow => InputEvent::Ui(UiEvent::ToggleCommandsWindow),
        #[cfg(feature = "debug")]
        BindingAction::TogglePacketInspectorWindow => InputEvent::Ui(UiEvent::TogglePacketInspectorWindow),
        #[cfg(feature = "debug")]
        BindingAction::ToggleDebugOverlay => InputEvent::Ui(UiEvent::ToggleDebugOverlay),
        #[cfg(feature = "debug")]
        BindingAction::CameraAccelerate => InputEvent::Camera(CameraEvent::Accelerate),
        #[cfg(feature = "debug")]
        BindingAction::CameraMoveForward => InputEvent::Camera(CameraEvent::MoveForward),
        #[cfg(feature = "debug")]
        BindingAction::CameraMoveBackward => InputEvent::Camera(CameraEvent::MoveBackward),
        #[cfg(feature = "debug")]
        BindingAction::CameraMoveLeft => InputEvent::Camera(CameraEvent::MoveLeft),
        #[cfg(feature = "debug")]
        BindingAction::CameraMoveRight => InputEvent::Camera(CameraEvent::MoveRight),
        #[cfg(feature = "debug")]
        BindingAction::CameraMoveUp => InputEvent::Camera(CameraEvent::MoveUp),
    }
}

/// Convert a `BindingAction` release into the corresponding `InputEvent`, if any.
pub fn binding_action_to_release_event(action: BindingAction) -> Option<InputEvent> {
    match action {
        BindingAction::ActivateHotbarSlot0 => Some(InputEvent::Game(GameEvent::StopSkill { slot: HotbarSlot(0) })),
        BindingAction::ActivateHotbarSlot1 => Some(InputEvent::Game(GameEvent::StopSkill { slot: HotbarSlot(1) })),
        BindingAction::ActivateHotbarSlot2 => Some(InputEvent::Game(GameEvent::StopSkill { slot: HotbarSlot(2) })),
        BindingAction::ActivateHotbarSlot3 => Some(InputEvent::Game(GameEvent::StopSkill { slot: HotbarSlot(3) })),
        BindingAction::ActivateHotbarSlot4 => Some(InputEvent::Game(GameEvent::StopSkill { slot: HotbarSlot(4) })),
        BindingAction::ActivateHotbarSlot5 => Some(InputEvent::Game(GameEvent::StopSkill { slot: HotbarSlot(5) })),
        BindingAction::ActivateHotbarSlot6 => Some(InputEvent::Game(GameEvent::StopSkill { slot: HotbarSlot(6) })),
        BindingAction::ActivateHotbarSlot7 => Some(InputEvent::Game(GameEvent::StopSkill { slot: HotbarSlot(7) })),
        BindingAction::ActivateHotbarSlot8 => Some(InputEvent::Game(GameEvent::StopSkill { slot: HotbarSlot(8) })),
        BindingAction::ActivateHotbarSlot9 => Some(InputEvent::Game(GameEvent::StopSkill { slot: HotbarSlot(9) })),
        #[cfg(feature = "debug")]
        BindingAction::CameraAccelerate => Some(InputEvent::Camera(CameraEvent::Decelerate)),
        _ => None,
    }
}
