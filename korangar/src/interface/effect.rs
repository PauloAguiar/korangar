use korangar_audio::SoundEffectKey;

use crate::interface::windows::WindowClass;

/// Side effects that gameplay code needs the interface layer to execute.
/// Produced during network/input event processing and consumed by Client
/// after the gameplay mutations are complete.
///
/// This decouples gameplay logic from direct interface calls, which is
/// required for moving gameplay to a simulation thread.
#[derive(Debug)]
pub enum InterfaceEffect {
    /// Close a window by its class.
    CloseWindowClass(WindowClass),
    /// Close all windows (or all except debug windows).
    CloseAllWindows,
    /// Show an error message in a popup window.
    ShowError(String),
    /// Play a sound effect.
    PlaySoundEffect(SoundEffectKey),
}
