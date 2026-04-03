//! Keyboard + mouse input backend.
//!
//! Wraps [`RawInputState`] and a [`KeybindingLookup`] into an [`InputBackend`]
//! implementation. This is the default backend used by the main application.

use crate::backend::{InputBackend, InputPoll, PollContext};
use crate::keybinding::KeybindingLookup;
use crate::state::RawInputState;
use crate::types::{InputKeyCode, InputMouseButton, ScreenPosition};

/// Keyboard + mouse backend.
///
/// Owns the raw input state and keybinding lookup table. The main crate
/// feeds winit events (after conversion to platform-agnostic types) via the
/// `update_*` methods, then calls [`InputBackend::poll`] once per frame.
pub struct KeyboardMouseBackend {
    state: RawInputState,
    lookup: KeybindingLookup,
}

impl KeyboardMouseBackend {
    /// Create a new backend with the given keybinding lookup.
    pub fn new(lookup: KeybindingLookup) -> Self {
        Self {
            state: RawInputState::new(),
            lookup,
        }
    }

    /// Replace the keybinding lookup (e.g., when the user edits keybindings).
    pub fn set_lookup(&mut self, lookup: KeybindingLookup) {
        self.lookup = lookup;
    }

    /// Feed a mouse position update.
    pub fn update_mouse_position(&mut self, position: ScreenPosition) {
        self.state.update_mouse_position(position);
    }

    /// Feed a mouse button update.
    pub fn update_mouse_button(&mut self, button: InputMouseButton, pressed: bool) {
        self.state.update_mouse_button(button, pressed);
    }

    /// Feed a scroll update (line units — will be multiplied internally).
    pub fn update_scroll_lines(&mut self, lines: f32) {
        self.state.update_scroll_lines(lines);
    }

    /// Feed a scroll update (pixel units — trackpad).
    pub fn update_scroll_pixels(&mut self, pixels: f32) {
        self.state.update_scroll_pixels(pixels);
    }

    /// Feed a keyboard key update.
    pub fn update_key(&mut self, key: InputKeyCode, pressed: bool) {
        self.state.update_key(key, pressed);
    }

    /// Feed a typed character.
    pub fn buffer_character(&mut self, character: char) {
        self.state.buffer_character(character);
    }

    /// Access the underlying state for queries (e.g., right_mouse_down for camera look).
    pub fn state(&self) -> &RawInputState {
        &self.state
    }
}

impl InputBackend for KeyboardMouseBackend {
    fn poll(&mut self, ctx: &PollContext) -> InputPoll {
        let report = self.state.update_delta(ctx.tick_ms);

        let alt = self.state.get_key(InputKeyCode::AltLeft).down();
        let ctrl = self.state.get_key(InputKeyCode::ControlLeft).down();
        let shift = self.state.get_key(InputKeyCode::ShiftLeft).down();

        let actions = self.state.resolve_bindings(
            &self.lookup,
            alt,
            ctrl,
            shift,
            #[cfg(feature = "debug")]
            ctx.use_debug_camera,
        );

        InputPoll { report, actions }
    }

    fn reset(&mut self) {
        self.state.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keybinding::{BindingAction, KeyCombo, Keybinding, KeybindingSettings, TriggerMode};
    use crate::types::MouseClick;

    fn make_backend(bindings: &[Keybinding]) -> KeyboardMouseBackend {
        let settings = KeybindingSettings {
            bindings: bindings.to_vec(),
        };
        KeyboardMouseBackend::new(settings.build_lookup())
    }

    fn ctx(tick_ms: u32) -> PollContext {
        PollContext {
            tick_ms,
            #[cfg(feature = "debug")]
            use_debug_camera: false,
        }
    }

    // ── Basic mouse state ──

    #[test]
    fn poll_returns_click_on_mouse_press() {
        let mut backend = make_backend(&[]);
        backend.update_mouse_button(InputMouseButton::Left, true);
        let poll = backend.poll(&ctx(100));
        assert_eq!(poll.report.mouse_click, Some(MouseClick::Left));
    }

    #[test]
    fn poll_returns_mouse_position() {
        let mut backend = make_backend(&[]);
        backend.update_mouse_position(ScreenPosition { left: 50.0, top: 75.0 });
        let poll = backend.poll(&ctx(100));
        assert_eq!(poll.report.mouse_position, ScreenPosition { left: 50.0, top: 75.0 });
    }

    #[test]
    fn poll_returns_scroll() {
        let mut backend = make_backend(&[]);
        backend.update_scroll_lines(2.0);
        let poll = backend.poll(&ctx(100));
        assert!(poll.report.scroll.is_some());
        assert!((poll.report.scroll.unwrap() - 60.0).abs() < 0.01); // 2.0 * 30.0
    }

    #[test]
    fn poll_returns_characters() {
        let mut backend = make_backend(&[]);
        backend.buffer_character('x');
        backend.buffer_character('y');
        let poll = backend.poll(&ctx(100));
        assert_eq!(poll.report.characters, vec!['x', 'y']);
    }

    // ── Keybinding resolution ──

    #[test]
    fn poll_resolves_on_press_binding() {
        let mut backend = make_backend(&[Keybinding {
            combo: KeyCombo::new(InputKeyCode::Escape),
            action: BindingAction::ToggleMenuWindow,
            trigger: TriggerMode::OnPress,
        }]);

        backend.update_key(InputKeyCode::Escape, true);
        let poll = backend.poll(&ctx(100));
        assert_eq!(poll.actions.len(), 1);
        assert_eq!(poll.actions[0].action, BindingAction::ToggleMenuWindow);
        assert!(poll.actions[0].pressed);
    }

    #[test]
    fn poll_resolves_modifier_binding() {
        let mut backend = make_backend(&[Keybinding {
            combo: KeyCombo::alt(InputKeyCode::KeyE),
            action: BindingAction::ToggleInventoryWindow,
            trigger: TriggerMode::OnPress,
        }]);

        // Press Alt + E.
        backend.update_key(InputKeyCode::AltLeft, true);
        backend.update_key(InputKeyCode::KeyE, true);
        let poll = backend.poll(&ctx(100));
        assert_eq!(poll.actions.len(), 1);
        assert_eq!(poll.actions[0].action, BindingAction::ToggleInventoryWindow);
    }

    #[test]
    fn poll_no_binding_without_modifier() {
        let mut backend = make_backend(&[Keybinding {
            combo: KeyCombo::alt(InputKeyCode::KeyE),
            action: BindingAction::ToggleInventoryWindow,
            trigger: TriggerMode::OnPress,
        }]);

        // Press E without Alt.
        backend.update_key(InputKeyCode::KeyE, true);
        let poll = backend.poll(&ctx(100));
        assert!(poll.actions.is_empty());
    }

    #[test]
    fn poll_produces_both_report_and_actions() {
        let mut backend = make_backend(&[Keybinding {
            combo: KeyCombo::new(InputKeyCode::Escape),
            action: BindingAction::ToggleMenuWindow,
            trigger: TriggerMode::OnPress,
        }]);

        backend.update_key(InputKeyCode::Escape, true);
        backend.update_mouse_button(InputMouseButton::Left, true);
        let poll = backend.poll(&ctx(100));

        // Both mouse click and keybinding should be present.
        assert_eq!(poll.report.mouse_click, Some(MouseClick::Left));
        assert_eq!(poll.actions.len(), 1);
    }

    // ── Reset ──

    #[test]
    fn reset_clears_state() {
        let mut backend = make_backend(&[]);
        backend.update_mouse_button(InputMouseButton::Left, true);
        backend.update_key(InputKeyCode::KeyA, true);
        backend.reset();
        let poll = backend.poll(&ctx(100));
        assert!(!poll.report.left_mouse_button_down);
        assert!(poll.report.mouse_click.is_none());
    }

    // ── Lookup replacement ──

    #[test]
    fn set_lookup_changes_bindings() {
        let mut backend = make_backend(&[Keybinding {
            combo: KeyCombo::new(InputKeyCode::Escape),
            action: BindingAction::ToggleMenuWindow,
            trigger: TriggerMode::OnPress,
        }]);

        // Replace with empty lookup.
        let empty = KeybindingSettings { bindings: vec![] };
        backend.set_lookup(empty.build_lookup());

        backend.update_key(InputKeyCode::Escape, true);
        let poll = backend.poll(&ctx(100));
        assert!(poll.actions.is_empty());
    }

    // ── State access ──

    #[test]
    fn state_accessor_works() {
        let mut backend = make_backend(&[]);
        backend.update_mouse_button(InputMouseButton::Right, true);
        backend.poll(&ctx(100)); // update to register the press
        assert!(backend.state().right_mouse_down());
    }
}
