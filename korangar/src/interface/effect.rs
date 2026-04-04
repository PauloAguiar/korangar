use korangar_audio::SoundEffectKey;
#[cfg(feature = "debug")]
use korangar_debug::profiling::FrameMeasurement;
use korangar_simulation::{Friend, ShopId};

use crate::interface::windows::WindowClass;

/// Side effects that gameplay code needs the interface layer to execute.
/// Produced during network/input event processing and consumed by Client
/// after the gameplay mutations are complete.
///
/// This decouples gameplay logic from direct interface calls, which is
/// required for moving gameplay to a simulation thread.
#[derive(Debug)]
#[allow(dead_code)] // Some variants defined for future event migration batches.
pub enum InterfaceEffect {
    /// Close a window by its class.
    CloseWindowClass(WindowClass),
    /// Close all windows (or all except debug windows).
    CloseAllWindows,
    /// Close the topmost window.
    CloseTopWindow,
    /// Show an error message in a popup window.
    ShowError(String),
    /// Play a sound effect.
    PlaySoundEffect(SoundEffectKey),

    // -- Open window effects --
    // The effect handler constructs the window with the appropriate Path
    // arguments, so gameplay code doesn't need to know about ClientState paths.
    OpenLoginWindow,
    OpenServerSelectionWindow,
    OpenCharacterSelectionWindow,
    OpenCharacterOverviewWindow,
    OpenHotbarWindow,
    OpenRespawnWindow,
    OpenDialogWindow,
    OpenFriendRequestWindow(Friend),
    OpenBuyCartWindow,
    OpenBuyOrSellWindow(ShopId),
    OpenSellCartWindow,
    OpenMenuWindow,
    OpenInventoryWindow,
    OpenEquipmentWindow,
    OpenSkillTreeWindow,
    OpenStatsWindow,
    OpenFriendListWindow,
    OpenGameSettingsWindow,
    OpenInterfaceSettingsWindow,
    OpenGraphicsSettingsWindow,
    OpenAudioSettingsWindow,
    OpenBuyWindow,
    OpenChatWindow,
    OpenSellWindow,
    OpenCharacterCreationWindow(usize),

    // Debug-only windows
    #[cfg(feature = "debug")]
    OpenMapsWindow,
    #[cfg(feature = "debug")]
    OpenCommandsWindow,
    #[cfg(feature = "debug")]
    OpenThemeInspectorWindow,
    #[cfg(feature = "debug")]
    OpenProfilerWindow,
    #[cfg(feature = "debug")]
    OpenFrameInspectorWindow(FrameMeasurement),
    #[cfg(feature = "debug")]
    OpenPacketInspectorWindow,
    #[cfg(feature = "debug")]
    OpenRenderOptionsWindow,
}
