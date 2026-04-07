use crate::key::Key;
use crate::keybinding::{BindingEvent, KeybindingLookup, TriggerMode};
use crate::types::{InputKeyCode, InputMouseButton, MouseClick, ScreenDelta, ScreenPosition, INPUT_KEY_COUNT};

const MOUSE_SCROLL_MULTIPLIER: f32 = 30.0;
const DOUBLE_CLICK_TIME_MS: u32 = 250;

#[derive(Debug, Clone, Copy)]
struct PreviousMouseButton {
    button: InputMouseButton,
    tick: u32,
}

/// Platform-agnostic report of input state changes for one frame.
///
/// This is the output of `RawInputState::update_delta()`. The main crate
/// wraps this in its own `InputReport` by adding `mouse_target: PickerTarget`
/// (which requires the GPU picker).
pub struct RawInputReport {
    /// Mouse click detected this frame (with double-click detection).
    pub mouse_click: Option<MouseClick>,
    /// Current mouse position in physical pixels.
    pub mouse_position: ScreenPosition,
    /// Mouse movement since last frame.
    pub mouse_delta: ScreenDelta,
    /// Whether any mouse button was released this frame.
    pub mouse_button_released: bool,
    /// Whether the left mouse button is currently held.
    pub left_mouse_button_down: bool,
    /// Scroll delta (if any scroll happened this frame).
    pub scroll: Option<f32>,
    /// Drag delta (mouse delta while left button is held).
    pub drag: Option<ScreenDelta>,
    /// Characters typed this frame (for text input).
    pub characters: Vec<char>,
}

/// Core input state machine. Platform-agnostic, no GPU or windowing dependencies.
///
/// The main crate feeds OS events into this via the `update_*` methods,
/// then calls `update_delta()` once per frame to get a `RawInputReport`,
/// and `resolve_bindings()` to get keybinding events.
pub struct RawInputState {
    previous_mouse_position: ScreenPosition,
    new_mouse_position: ScreenPosition,
    mouse_delta: ScreenDelta,
    previous_scroll_position: f32,
    new_scroll_position: f32,
    scroll_delta: f32,
    left_mouse_button: Key,
    right_mouse_button: Key,
    keys: [Key; INPUT_KEY_COUNT],
    input_buffer: Vec<char>,
    previous_mouse_button: Option<PreviousMouseButton>,
}

impl RawInputState {
    pub fn new() -> Self {
        Self {
            previous_mouse_position: ScreenPosition::default(),
            new_mouse_position: ScreenPosition::default(),
            mouse_delta: ScreenDelta::default(),
            previous_scroll_position: 0.0,
            new_scroll_position: 0.0,
            scroll_delta: 0.0,
            left_mouse_button: Key::default(),
            right_mouse_button: Key::default(),
            keys: [Key::default(); INPUT_KEY_COUNT],
            input_buffer: Vec::new(),
            previous_mouse_button: None,
        }
    }

    /// Reset all key and button state (e.g., when the window loses focus).
    pub fn reset(&mut self) {
        self.left_mouse_button.reset();
        self.right_mouse_button.reset();
        self.keys.iter_mut().for_each(|key| key.reset());
    }

    /// Update the mouse position (from OS event).
    pub fn update_mouse_position(&mut self, position: ScreenPosition) {
        self.new_mouse_position = position;
    }

    /// Update a mouse button state (from OS event).
    pub fn update_mouse_button(&mut self, button: InputMouseButton, pressed: bool) {
        match button {
            InputMouseButton::Left => self.left_mouse_button.set_down(pressed),
            InputMouseButton::Right => self.right_mouse_button.set_down(pressed),
            InputMouseButton::Middle => {} // Not tracked currently.
        }
    }

    /// Update scroll input. The caller should pre-convert line deltas
    /// by multiplying with MOUSE_SCROLL_MULTIPLIER.
    pub fn update_scroll_lines(&mut self, lines: f32) {
        self.new_scroll_position += lines * MOUSE_SCROLL_MULTIPLIER;
    }

    /// Update scroll input in pixel units (e.g., from trackpad).
    pub fn update_scroll_pixels(&mut self, pixels: f32) {
        self.new_scroll_position += pixels;
    }

    /// Update a key state (from OS event).
    pub fn update_key(&mut self, key: InputKeyCode, pressed: bool) {
        self.keys[key.index()].set_down(pressed);
    }

    /// Buffer a typed character (from OS text input event).
    pub fn buffer_character(&mut self, character: char) {
        self.input_buffer.push(character);
    }

    /// Compute per-frame deltas and return a `RawInputReport`.
    ///
    /// Must be called exactly once per frame, before `resolve_bindings()`.
    /// The `tick` parameter is used for double-click timing.
    pub fn update_delta(&mut self, tick: u32) -> RawInputReport {
        self.mouse_delta = self.new_mouse_position - self.previous_mouse_position;
        self.previous_mouse_position = self.new_mouse_position;

        self.scroll_delta = self.new_scroll_position - self.previous_scroll_position;
        self.previous_scroll_position = self.new_scroll_position;

        self.left_mouse_button.update();
        self.right_mouse_button.update();
        self.keys.iter_mut().for_each(|key| key.update());

        let mouse_button_released = self.left_mouse_button.released() || self.right_mouse_button.released();

        let mut mouse_click = None;

        if self.left_mouse_button.pressed() {
            if let Some(prev) = self.previous_mouse_button
                && prev.button == InputMouseButton::Left
                && tick.wrapping_sub(prev.tick) <= DOUBLE_CLICK_TIME_MS
            {
                self.previous_mouse_button = None;
                mouse_click = Some(MouseClick::DoubleLeft);
            } else {
                self.previous_mouse_button = Some(PreviousMouseButton {
                    button: InputMouseButton::Left,
                    tick,
                });
                mouse_click = Some(MouseClick::Left);
            }
        } else if self.right_mouse_button.pressed() {
            if let Some(prev) = self.previous_mouse_button
                && prev.button == InputMouseButton::Right
                && tick.wrapping_sub(prev.tick) <= DOUBLE_CLICK_TIME_MS
            {
                self.previous_mouse_button = None;
                mouse_click = Some(MouseClick::DoubleRight);
            } else {
                self.previous_mouse_button = Some(PreviousMouseButton {
                    button: InputMouseButton::Right,
                    tick,
                });
                mouse_click = Some(MouseClick::Right);
            }
        }

        RawInputReport {
            mouse_click,
            mouse_position: self.new_mouse_position,
            mouse_delta: self.mouse_delta,
            mouse_button_released,
            left_mouse_button_down: self.left_mouse_button.down(),
            scroll: (self.scroll_delta != 0.0).then_some(self.scroll_delta),
            drag: self.left_mouse_button.down().then_some(self.mouse_delta),
            characters: self.input_buffer.drain(..).collect(),
        }
    }

    /// Get the state of a specific key.
    pub fn get_key(&self, key: InputKeyCode) -> &Key {
        &self.keys[key.index()]
    }

    /// Whether the right mouse button is held (for camera look detection).
    pub fn right_mouse_down(&self) -> bool {
        self.right_mouse_button.down()
    }

    /// Whether the right mouse button was just pressed this frame.
    pub fn right_mouse_pressed(&self) -> bool {
        self.right_mouse_button.pressed()
    }

    /// Get the mouse delta (for camera look).
    pub fn mouse_delta(&self) -> ScreenDelta {
        self.mouse_delta
    }

    /// Resolve keybindings against current key state.
    ///
    /// Returns a list of `BindingEvent`s (action + pressed/released) for
    /// bindings whose trigger conditions are met. The main crate converts
    /// these to `InputEvent`s.
    ///
    /// `use_debug_camera` controls whether debug camera bindings shadow
    /// normal bindings (only relevant with the "debug" feature).
    pub fn resolve_bindings(
        &mut self,
        lookup: &KeybindingLookup,
        alt: bool,
        ctrl: bool,
        shift: bool,
        #[cfg(feature = "debug")] use_debug_camera: bool,
    ) -> Vec<BindingEvent> {
        let mut events = Vec::new();

        for (key_code, bindings) in lookup.iter() {
            let key = self.get_key(*key_code);

            for binding in bindings {
                #[cfg(feature = "debug")]
                if binding.action.requires_debug_camera() && !use_debug_camera {
                    continue;
                }

                // Debug camera bindings ignore modifier state — they match
                // on the primary key alone, just like the original hardcoded
                // checks. This allows holding Shift for acceleration while
                // simultaneously using WASD for movement.
                #[cfg(feature = "debug")]
                let skip_modifier_check = binding.action.requires_debug_camera();
                #[cfg(not(feature = "debug"))]
                let skip_modifier_check = false;

                if !skip_modifier_check
                    && (binding.combo.alt != alt || binding.combo.ctrl != ctrl || binding.combo.shift != shift)
                {
                    continue;
                }

                // When the debug camera is active, debug camera bindings
                // shadow normal bindings with the same combo. Skip the
                // normal binding if a debug camera binding exists for this
                // exact combo.
                #[cfg(feature = "debug")]
                if use_debug_camera
                    && !binding.action.requires_debug_camera()
                    && bindings
                        .iter()
                        .any(|other| other.combo == binding.combo && other.action.requires_debug_camera())
                {
                    continue;
                }

                match binding.trigger {
                    TriggerMode::OnPress => {
                        if key.pressed() {
                            events.push(BindingEvent {
                                action: binding.action,
                                pressed: true,
                            });
                        }
                    }
                    TriggerMode::WhileHeld => {
                        if key.down() {
                            events.push(BindingEvent {
                                action: binding.action,
                                pressed: true,
                            });
                        }
                    }
                    TriggerMode::PressAndRelease => {
                        if key.pressed() {
                            events.push(BindingEvent {
                                action: binding.action,
                                pressed: true,
                            });
                        }
                        if key.released() {
                            events.push(BindingEvent {
                                action: binding.action,
                                pressed: false,
                            });
                        }
                    }
                }
            }
        }

        self.input_buffer.clear();
        events
    }
}

impl Default for RawInputState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keybinding::{BindingAction, KeyCombo, Keybinding, KeybindingSettings};

    fn make_lookup(bindings: &[Keybinding]) -> KeybindingLookup {
        let settings = KeybindingSettings {
            bindings: bindings.to_vec(),
        };
        settings.build_lookup()
    }

    /// Helper to call resolve_bindings with the debug parameter handled.
    fn resolve(state: &mut RawInputState, lookup: &KeybindingLookup, alt: bool, ctrl: bool, shift: bool) -> Vec<BindingEvent> {
        state.resolve_bindings(
            lookup,
            alt,
            ctrl,
            shift,
            #[cfg(feature = "debug")]
            false,
        )
    }

    #[test]
    fn update_delta_returns_no_click_initially() {
        let mut state = RawInputState::new();
        let report = state.update_delta(0);
        assert!(report.mouse_click.is_none());
        assert!(!report.left_mouse_button_down);
        assert!(!report.mouse_button_released);
    }

    #[test]
    fn left_click_detected() {
        let mut state = RawInputState::new();
        state.update_mouse_button(InputMouseButton::Left, true);
        let report = state.update_delta(0);
        assert_eq!(report.mouse_click, Some(MouseClick::Left));
        assert!(report.left_mouse_button_down);
    }

    #[test]
    fn right_click_detected() {
        let mut state = RawInputState::new();
        state.update_mouse_button(InputMouseButton::Right, true);
        let report = state.update_delta(0);
        assert_eq!(report.mouse_click, Some(MouseClick::Right));
    }

    #[test]
    fn double_left_click_within_threshold() {
        let mut state = RawInputState::new();

        // First click.
        state.update_mouse_button(InputMouseButton::Left, true);
        let report = state.update_delta(100);
        assert_eq!(report.mouse_click, Some(MouseClick::Left));

        // Release.
        state.update_mouse_button(InputMouseButton::Left, false);
        state.update_delta(150);

        // Second click within 250ms.
        state.update_mouse_button(InputMouseButton::Left, true);
        let report = state.update_delta(300);
        assert_eq!(report.mouse_click, Some(MouseClick::DoubleLeft));
    }

    #[test]
    fn double_left_click_outside_threshold_is_single() {
        let mut state = RawInputState::new();

        // First click.
        state.update_mouse_button(InputMouseButton::Left, true);
        state.update_delta(100);

        // Release.
        state.update_mouse_button(InputMouseButton::Left, false);
        state.update_delta(150);

        // Second click after 250ms.
        state.update_mouse_button(InputMouseButton::Left, true);
        let report = state.update_delta(400);
        assert_eq!(report.mouse_click, Some(MouseClick::Left));
    }

    #[test]
    fn double_right_click_within_threshold() {
        let mut state = RawInputState::new();

        state.update_mouse_button(InputMouseButton::Right, true);
        state.update_delta(100);
        state.update_mouse_button(InputMouseButton::Right, false);
        state.update_delta(150);
        state.update_mouse_button(InputMouseButton::Right, true);
        let report = state.update_delta(300);
        assert_eq!(report.mouse_click, Some(MouseClick::DoubleRight));
    }

    #[test]
    fn scroll_delta_accumulated() {
        let mut state = RawInputState::new();
        state.update_scroll_lines(1.0);
        state.update_scroll_lines(0.5);
        let report = state.update_delta(0);
        // 1.5 * 30.0 = 45.0
        assert_eq!(report.scroll, Some(45.0));
    }

    #[test]
    fn scroll_resets_between_frames() {
        let mut state = RawInputState::new();
        state.update_scroll_lines(1.0);
        state.update_delta(0);
        // No new scroll input.
        let report = state.update_delta(1);
        assert!(report.scroll.is_none());
    }

    #[test]
    fn mouse_delta_computed() {
        let mut state = RawInputState::new();
        state.update_mouse_position(ScreenPosition { left: 100.0, top: 200.0 });
        state.update_delta(0); // First frame establishes position.

        state.update_mouse_position(ScreenPosition { left: 110.0, top: 205.0 });
        let report = state.update_delta(1);
        assert_eq!(report.mouse_delta, ScreenDelta { width: 10.0, height: 5.0 });
    }

    #[test]
    fn drag_reported_when_left_held() {
        let mut state = RawInputState::new();
        state.update_mouse_button(InputMouseButton::Left, true);
        state.update_mouse_position(ScreenPosition { left: 10.0, top: 20.0 });
        state.update_delta(0);

        state.update_mouse_position(ScreenPosition { left: 15.0, top: 25.0 });
        let report = state.update_delta(1);
        assert!(report.drag.is_some());
        let drag = report.drag.unwrap();
        assert_eq!(drag, ScreenDelta { width: 5.0, height: 5.0 });
    }

    #[test]
    fn no_drag_when_left_not_held() {
        let mut state = RawInputState::new();
        state.update_mouse_position(ScreenPosition { left: 10.0, top: 20.0 });
        state.update_delta(0);

        state.update_mouse_position(ScreenPosition { left: 15.0, top: 25.0 });
        let report = state.update_delta(1);
        assert!(report.drag.is_none());
    }

    #[test]
    fn character_buffer_drained_on_update() {
        let mut state = RawInputState::new();
        state.buffer_character('a');
        state.buffer_character('b');
        let report = state.update_delta(0);
        assert_eq!(report.characters, vec!['a', 'b']);

        // Buffer should be empty now.
        let report = state.update_delta(1);
        assert!(report.characters.is_empty());
    }

    #[test]
    fn release_detected() {
        let mut state = RawInputState::new();
        state.update_mouse_button(InputMouseButton::Left, true);
        state.update_delta(0);
        state.update_mouse_button(InputMouseButton::Left, false);
        let report = state.update_delta(1);
        assert!(report.mouse_button_released);
    }

    #[test]
    fn reset_clears_all_state() {
        let mut state = RawInputState::new();
        state.update_mouse_button(InputMouseButton::Left, true);
        state.update_key(InputKeyCode::KeyA, true);
        state.reset();
        let report = state.update_delta(0);
        assert!(!report.left_mouse_button_down);
        // Key should not register as pressed after reset.
        assert!(!state.get_key(InputKeyCode::KeyA).down());
    }

    // ── Keybinding resolution tests ──────────────────────────

    #[test]
    fn resolve_on_press_fires_once() {
        let mut state = RawInputState::new();
        let lookup = make_lookup(&[Keybinding {
            combo: KeyCombo::new(InputKeyCode::Escape),
            action: BindingAction::ToggleMenuWindow,
            trigger: TriggerMode::OnPress,
        }]);

        state.update_key(InputKeyCode::Escape, true);
        state.update_delta(0);

        let events = resolve(&mut state, &lookup, false, false, false);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, BindingAction::ToggleMenuWindow);
        assert!(events[0].pressed);

        // Second frame — key still held, OnPress should NOT fire again.
        state.update_delta(1);
        let events = resolve(&mut state, &lookup, false, false, false);
        assert!(events.is_empty());
    }

    #[test]
    fn resolve_while_held_fires_every_frame() {
        let mut state = RawInputState::new();
        let lookup = make_lookup(&[Keybinding {
            combo: KeyCombo::new(InputKeyCode::KeyW),
            action: BindingAction::ToggleMenuWindow, // Using arbitrary action.
            trigger: TriggerMode::WhileHeld,
        }]);

        state.update_key(InputKeyCode::KeyW, true);
        state.update_delta(0);
        let events = resolve(&mut state, &lookup, false, false, false);
        assert_eq!(events.len(), 1);

        // Second frame — still held, WhileHeld fires again.
        state.update_delta(1);
        let events = resolve(&mut state, &lookup, false, false, false);
        assert_eq!(events.len(), 1);
    }

    #[test]
    fn resolve_press_and_release_fires_on_both() {
        let mut state = RawInputState::new();
        let lookup = make_lookup(&[Keybinding {
            combo: KeyCombo::new(InputKeyCode::Digit1),
            action: BindingAction::ActivateHotbarSlot(0),
            trigger: TriggerMode::PressAndRelease,
        }]);

        // Press.
        state.update_key(InputKeyCode::Digit1, true);
        state.update_delta(0);
        let events = resolve(&mut state, &lookup, false, false, false);
        assert_eq!(events.len(), 1);
        assert!(events[0].pressed);

        // Release.
        state.update_key(InputKeyCode::Digit1, false);
        state.update_delta(1);
        let events = resolve(&mut state, &lookup, false, false, false);
        assert_eq!(events.len(), 1);
        assert!(!events[0].pressed);
    }

    #[test]
    fn modifier_mismatch_suppresses_binding() {
        let mut state = RawInputState::new();
        let lookup = make_lookup(&[Keybinding {
            combo: KeyCombo::alt(InputKeyCode::KeyE),
            action: BindingAction::ToggleInventoryWindow,
            trigger: TriggerMode::OnPress,
        }]);

        state.update_key(InputKeyCode::KeyE, true);
        state.update_delta(0);

        // Alt is NOT held — binding should NOT fire.
        let events = resolve(&mut state, &lookup, false, false, false);
        assert!(events.is_empty());

        // Now with alt.
        state.update_key(InputKeyCode::KeyE, false);
        state.update_delta(1);
        state.update_key(InputKeyCode::KeyE, true);
        state.update_delta(2);
        let events = resolve(&mut state, &lookup, true, false, false);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, BindingAction::ToggleInventoryWindow);
    }

    #[test]
    fn multiple_bindings_on_same_key_with_different_modifiers() {
        let mut state = RawInputState::new();
        let lookup = make_lookup(&[
            Keybinding {
                combo: KeyCombo::new(InputKeyCode::KeyA),
                action: BindingAction::ToggleMenuWindow,
                trigger: TriggerMode::OnPress,
            },
            Keybinding {
                combo: KeyCombo::alt(InputKeyCode::KeyA),
                action: BindingAction::ToggleStatsWindow,
                trigger: TriggerMode::OnPress,
            },
        ]);

        state.update_key(InputKeyCode::KeyA, true);
        state.update_delta(0);

        // Without alt — first binding fires.
        let events = resolve(&mut state, &lookup, false, false, false);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, BindingAction::ToggleMenuWindow);

        // Reset and press again with alt.
        state.update_key(InputKeyCode::KeyA, false);
        state.update_delta(1);
        state.update_key(InputKeyCode::KeyA, true);
        state.update_delta(2);
        let events = resolve(&mut state, &lookup, true, false, false);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, BindingAction::ToggleStatsWindow);
    }

    #[test]
    fn input_buffer_cleared_after_resolve() {
        let mut state = RawInputState::new();
        let lookup = make_lookup(&[]);

        state.buffer_character('x');
        state.update_delta(0);
        resolve(&mut state, &lookup, false, false, false);

        // Buffer should be cleared.
        let report = state.update_delta(1);
        assert!(report.characters.is_empty());
    }
}
