pub mod backend;
pub mod backends;
pub mod click;
pub mod key;
pub mod keybinding;
pub mod multiplexer;
pub mod state;
pub mod types;

// Re-exports for convenience.
pub use backend::{InputBackend, InputPoll, PollContext};
pub use backends::keyboard_mouse::KeyboardMouseBackend;
pub use click::{ClickAction, ClickContext, ClickEntity, ClickEntityKind, ClickTarget, CursorState};
pub use key::Key;
pub use keybinding::{BindingAction, BindingEvent, KeyCombo, Keybinding, KeybindingLookup, KeybindingSettings, TriggerMode};
pub use multiplexer::InputMultiplexer;
pub use state::{RawInputReport, RawInputState};
pub use types::{InputKeyCode, InputMouseButton, MouseClick, ScreenDelta, ScreenPosition, INPUT_KEY_COUNT};
