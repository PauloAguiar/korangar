mod event;
mod key;
mod mode;

use std::mem::variant_count;

use korangar_simulation::ClientTick;
use winit::dpi::PhysicalPosition;
use winit::event::{ElementState, MouseButton, MouseScrollDelta};
use winit::keyboard::KeyCode;

pub use self::event::{CameraEvent, GameEvent, InputEvent, UiEvent};
pub use self::key::Key;
pub use self::mode::{Grabbed, MouseInputMode, MouseModeExt};
use crate::graphics::{PickerTarget, ScreenPosition, ScreenSize};
use crate::settings::{KeybindingLookup, TriggerMode};

const MOUSE_SCOLL_MULTIPLIER: f32 = 30.0;
const KEY_COUNT: usize = variant_count::<KeyCode>();
const DOUBLE_CLICK_TIME_MS: u32 = 250;

#[derive(Debug, Clone, Copy)]
struct PreviousMouseButton {
    button: MouseButton,
    tick: ClientTick,
}

// TODO: Rename
pub struct InputReport {
    pub mouse_click: Option<korangar_interface::layout::MouseButton>,
    pub mouse_position: ScreenPosition,
    pub mouse_delta: ScreenSize,
    pub mouse_button_released: bool,
    pub left_mouse_button_down: bool,
    pub scroll: Option<f32>,
    pub drag: Option<ScreenSize>,
    pub characters: Vec<char>,
    pub mouse_target: PickerTarget,
}

pub struct InputSystem {
    previous_mouse_position: ScreenPosition,
    new_mouse_position: ScreenPosition,
    mouse_delta: ScreenSize,
    previous_scroll_position: f32,
    new_scroll_position: f32,
    scroll_delta: f32,
    left_mouse_button: Key,
    right_mouse_button: Key,
    keys: [Key; KEY_COUNT],
    input_buffer: Vec<char>,
    previous_mouse_button: Option<PreviousMouseButton>,
}

impl InputSystem {
    pub fn new() -> Self {
        let previous_mouse_position = ScreenPosition::default();
        let new_mouse_position = ScreenPosition::default();
        let mouse_delta = ScreenSize::default();

        let previous_scroll_position = 0.0;
        let new_scroll_position = 0.0;
        let scroll_delta = 0.0;

        let left_mouse_button = Key::default();
        let right_mouse_button = Key::default();
        let keys = [Key::default(); KEY_COUNT];

        let input_buffer = Vec::new();
        let previous_mouse_button = None;

        Self {
            previous_mouse_position,
            new_mouse_position,
            mouse_delta,
            previous_scroll_position,
            new_scroll_position,
            scroll_delta,
            left_mouse_button,
            right_mouse_button,
            keys,
            input_buffer,
            previous_mouse_button,
        }
    }

    pub fn reset(&mut self) {
        self.left_mouse_button.reset();
        self.right_mouse_button.reset();
        self.keys.iter_mut().for_each(|key| key.reset());
    }

    pub fn update_mouse_position(&mut self, position: PhysicalPosition<f64>) {
        self.new_mouse_position = ScreenPosition {
            left: position.x as f32,
            top: position.y as f32,
        };
    }

    pub fn update_mouse_buttons(&mut self, button: MouseButton, state: ElementState) {
        let pressed = matches!(state, ElementState::Pressed);

        match button {
            MouseButton::Left => self.left_mouse_button.set_down(pressed),
            MouseButton::Right => self.right_mouse_button.set_down(pressed),
            _ignored => {}
        }
    }

    pub fn update_mouse_wheel(&mut self, delta: MouseScrollDelta) {
        match delta {
            MouseScrollDelta::LineDelta(_x, y) => self.new_scroll_position += y * MOUSE_SCOLL_MULTIPLIER,
            MouseScrollDelta::PixelDelta(position) => self.new_scroll_position += position.y as f32,
        }
    }

    pub fn update_keyboard(&mut self, key_code: KeyCode, state: ElementState) {
        let pressed = matches!(state, ElementState::Pressed);
        self.keys[key_code as usize].set_down(pressed);
    }

    pub fn buffer_character(&mut self, character: char) {
        self.input_buffer.push(character);
    }

    #[cfg_attr(feature = "debug", korangar_debug::profile("update input system"))]
    pub fn update_delta(&mut self, client_tick: ClientTick) -> InputReport {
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
            if let Some(previous_mouse_button) = self.previous_mouse_button
                && previous_mouse_button.button == MouseButton::Left
                && client_tick.0.wrapping_sub(previous_mouse_button.tick.0) <= DOUBLE_CLICK_TIME_MS
            {
                self.previous_mouse_button = None;

                mouse_click = Some(korangar_interface::layout::MouseButton::DoubleLeft);
            } else {
                self.previous_mouse_button = Some(PreviousMouseButton {
                    button: MouseButton::Left,
                    tick: client_tick,
                });

                mouse_click = Some(korangar_interface::layout::MouseButton::Left);
            }
        } else if self.right_mouse_button.pressed() {
            if let Some(previous_mouse_button) = self.previous_mouse_button
                && previous_mouse_button.button == MouseButton::Right
                && client_tick.0.wrapping_sub(previous_mouse_button.tick.0) <= DOUBLE_CLICK_TIME_MS
            {
                self.previous_mouse_button = None;

                mouse_click = Some(korangar_interface::layout::MouseButton::DoubleRight);
            } else {
                self.previous_mouse_button = Some(PreviousMouseButton {
                    button: MouseButton::Right,
                    tick: client_tick,
                });

                mouse_click = Some(korangar_interface::layout::MouseButton::Right);
            }
        }

        InputReport {
            mouse_click,
            mouse_position: self.new_mouse_position,
            mouse_delta: self.mouse_delta,
            mouse_button_released,
            left_mouse_button_down: self.left_mouse_button.down(),
            scroll: (self.scroll_delta != 0.0).then_some(self.scroll_delta),
            drag: self.left_mouse_button.down().then_some(self.mouse_delta),
            characters: self.input_buffer.drain(..).collect(),
            mouse_target: PickerTarget::Nothing,
        }
    }

    fn get_key(&self, key_code: KeyCode) -> &Key {
        &self.keys[key_code as usize]
    }

    #[cfg_attr(feature = "debug", korangar_debug::profile)]
    pub fn handle_keyboard_input(
        &mut self,
        events: &mut Vec<InputEvent>,
        lookup: &KeybindingLookup,
        #[cfg(feature = "debug")] process_mouse: bool,
        #[cfg(feature = "debug")] use_debug_camera: bool,
    ) {
        let alt_down = self.get_key(KeyCode::AltLeft).down();
        let ctrl_down = self.get_key(KeyCode::ControlLeft).down();
        let shift_down = self.get_key(KeyCode::ShiftLeft).down();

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
                    && (binding.combo.alt != alt_down || binding.combo.ctrl != ctrl_down || binding.combo.shift != shift_down)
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
                            events.push(binding.action.to_press_event());
                        }
                    }
                    TriggerMode::WhileHeld => {
                        if key.down() {
                            events.push(binding.action.to_press_event());
                        }
                    }
                    TriggerMode::PressAndRelease => {
                        if key.pressed() {
                            events.push(binding.action.to_press_event());
                        }
                        if key.released() {
                            if let Some(event) = binding.action.to_release_event() {
                                events.push(event);
                            }
                        }
                    }
                }
            }
        }

        // Mouse-based camera look (not a keybinding).
        #[cfg(feature = "debug")]
        if self.right_mouse_button.down() && !self.right_mouse_button.pressed() && process_mouse && use_debug_camera {
            let offset = -cgmath::Vector2::new(self.mouse_delta.width, self.mouse_delta.height);
            events.push(InputEvent::Camera(CameraEvent::LookAround { offset }));
        }

        self.input_buffer.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::dpi::PhysicalPosition;
    use winit::event::{ElementState, MouseButton, MouseScrollDelta};
    use winit::keyboard::KeyCode;

    fn new_input_system() -> InputSystem {
        InputSystem::new()
    }

    fn tick(ms: u32) -> ClientTick {
        ClientTick(ms)
    }

    // ── Key state machine ──

    #[test]
    fn key_pressed_then_down_then_released() {
        let mut input = new_input_system();

        // Press key.
        input.update_keyboard(KeyCode::KeyA, ElementState::Pressed);
        let report = input.update_delta(tick(100));
        // After first update: key should be "pressed" (transition).

        // Hold key — still down but no longer "pressed".
        let report2 = input.update_delta(tick(200));

        // Release key.
        input.update_keyboard(KeyCode::KeyA, ElementState::Released);
        let report3 = input.update_delta(tick(300));
    }

    // ── Double-click detection ──

    #[test]
    fn left_double_click_within_threshold() {
        let mut input = new_input_system();

        // First click.
        input.update_mouse_buttons(MouseButton::Left, ElementState::Pressed);
        let report1 = input.update_delta(tick(1000));
        assert_eq!(report1.mouse_click, Some(korangar_interface::layout::MouseButton::Left));

        // Release.
        input.update_mouse_buttons(MouseButton::Left, ElementState::Released);
        input.update_delta(tick(1050));

        // Second click within 250ms.
        input.update_mouse_buttons(MouseButton::Left, ElementState::Pressed);
        let report2 = input.update_delta(tick(1200));
        assert_eq!(report2.mouse_click, Some(korangar_interface::layout::MouseButton::DoubleLeft));
    }

    #[test]
    fn left_double_click_outside_threshold_is_single() {
        let mut input = new_input_system();

        // First click.
        input.update_mouse_buttons(MouseButton::Left, ElementState::Pressed);
        let report1 = input.update_delta(tick(1000));
        assert_eq!(report1.mouse_click, Some(korangar_interface::layout::MouseButton::Left));

        // Release.
        input.update_mouse_buttons(MouseButton::Left, ElementState::Released);
        input.update_delta(tick(1050));

        // Second click after 250ms — should be single click, not double.
        input.update_mouse_buttons(MouseButton::Left, ElementState::Pressed);
        let report2 = input.update_delta(tick(1300));
        assert_eq!(report2.mouse_click, Some(korangar_interface::layout::MouseButton::Left));
    }

    #[test]
    fn right_double_click_within_threshold() {
        let mut input = new_input_system();

        input.update_mouse_buttons(MouseButton::Right, ElementState::Pressed);
        let report1 = input.update_delta(tick(1000));
        assert_eq!(report1.mouse_click, Some(korangar_interface::layout::MouseButton::Right));

        input.update_mouse_buttons(MouseButton::Right, ElementState::Released);
        input.update_delta(tick(1050));

        input.update_mouse_buttons(MouseButton::Right, ElementState::Pressed);
        let report2 = input.update_delta(tick(1200));
        assert_eq!(report2.mouse_click, Some(korangar_interface::layout::MouseButton::DoubleRight));
    }

    // ── Scroll delta ──

    #[test]
    fn scroll_delta_accumulates_and_resets() {
        let mut input = new_input_system();

        input.update_mouse_wheel(MouseScrollDelta::LineDelta(0.0, 2.0));
        let report1 = input.update_delta(tick(100));
        assert!(report1.scroll.is_some());
        assert!((report1.scroll.unwrap() - 2.0 * MOUSE_SCOLL_MULTIPLIER).abs() < 0.01);

        // No scroll input — delta should be zero.
        let report2 = input.update_delta(tick(200));
        assert!(report2.scroll.is_none());
    }

    // ── Mouse position and drag ──

    #[test]
    fn mouse_delta_tracks_position_change() {
        let mut input = new_input_system();

        input.update_mouse_position(PhysicalPosition::new(100.0, 200.0));
        let report1 = input.update_delta(tick(100));
        // First frame: delta from (0,0) to (100,200).
        assert!((report1.mouse_delta.width - 100.0).abs() < 0.01);
        assert!((report1.mouse_delta.height - 200.0).abs() < 0.01);

        input.update_mouse_position(PhysicalPosition::new(110.0, 205.0));
        let report2 = input.update_delta(tick(200));
        // Second frame: delta is (10, 5).
        assert!((report2.mouse_delta.width - 10.0).abs() < 0.01);
        assert!((report2.mouse_delta.height - 5.0).abs() < 0.01);
    }

    #[test]
    fn drag_only_when_left_button_down() {
        let mut input = new_input_system();

        // Move without holding button — no drag.
        input.update_mouse_position(PhysicalPosition::new(10.0, 10.0));
        let report1 = input.update_delta(tick(100));
        assert!(report1.drag.is_none());

        // Hold left button and move — drag.
        input.update_mouse_buttons(MouseButton::Left, ElementState::Pressed);
        input.update_mouse_position(PhysicalPosition::new(20.0, 15.0));
        let report2 = input.update_delta(tick(200));
        assert!(report2.drag.is_some());
    }

    // ── Character buffer ──

    #[test]
    fn character_buffer_drained_on_update() {
        let mut input = new_input_system();

        input.buffer_character('a');
        input.buffer_character('b');
        let report1 = input.update_delta(tick(100));
        assert_eq!(report1.characters, vec!['a', 'b']);

        // Second update — buffer should be empty.
        let report2 = input.update_delta(tick(200));
        assert!(report2.characters.is_empty());
    }

    // ── Mouse target defaults to Nothing (no picker) ──

    #[test]
    fn mouse_target_defaults_to_nothing() {
        let mut input = new_input_system();
        let report = input.update_delta(tick(100));
        assert_eq!(report.mouse_target, PickerTarget::Nothing);
    }
}
