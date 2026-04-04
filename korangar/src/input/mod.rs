mod event;
mod key_convert;
mod mode;

use korangar_input::{InputMouseButton, RawInputState};
use korangar_simulation::ClientTick;
use winit::dpi::PhysicalPosition;
use winit::event::{ElementState, MouseButton, MouseScrollDelta};
use winit::keyboard::KeyCode;

pub use self::event::{CameraEvent, GameEvent, InputEvent, UiEvent};
pub use self::mode::{Grabbed, MouseInputMode, MouseModeExt};
use crate::graphics::{PickerTarget, ScreenPosition, ScreenSize};
use crate::settings::{KeybindingLookup, binding_action_to_press_event, binding_action_to_release_event};

/// Report of per-frame input state, including the GPU picker target.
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

/// Thin adapter wrapping `korangar_input::RawInputState`.
///
/// Converts winit types to platform-agnostic types and adds the GPU
/// picker target to the report.
pub struct InputSystem {
    inner: RawInputState,
}

impl InputSystem {
    pub fn new() -> Self {
        Self {
            inner: RawInputState::new(),
        }
    }

    pub fn reset(&mut self) {
        self.inner.reset();
    }

    pub fn update_mouse_position(&mut self, position: PhysicalPosition<f64>) {
        self.inner.update_mouse_position(korangar_input::ScreenPosition {
            left: position.x as f32,
            top: position.y as f32,
        });
    }

    pub fn update_mouse_buttons(&mut self, button: MouseButton, state: ElementState) {
        let pressed = matches!(state, ElementState::Pressed);
        let input_button = match button {
            MouseButton::Left => InputMouseButton::Left,
            MouseButton::Right => InputMouseButton::Right,
            MouseButton::Middle => InputMouseButton::Middle,
            _ => return,
        };
        self.inner.update_mouse_button(input_button, pressed);
    }

    pub fn update_mouse_wheel(&mut self, delta: MouseScrollDelta) {
        match delta {
            MouseScrollDelta::LineDelta(_x, y) => self.inner.update_scroll_lines(y),
            MouseScrollDelta::PixelDelta(position) => self.inner.update_scroll_pixels(position.y as f32),
        }
    }

    pub fn update_keyboard(&mut self, key_code: KeyCode, state: ElementState) {
        if let Some(input_key) = key_convert::to_input_key_code(key_code) {
            let pressed = matches!(state, ElementState::Pressed);
            self.inner.update_key(input_key, pressed);
        }
    }

    pub fn buffer_character(&mut self, character: char) {
        self.inner.buffer_character(character);
    }

    #[cfg_attr(feature = "debug", korangar_debug::profile("update input system"))]
    pub fn update_delta(&mut self, client_tick: ClientTick) -> InputReport {
        let raw = self.inner.update_delta(client_tick.0);

        // Convert MouseClick → korangar_interface::layout::MouseButton.
        let mouse_click = raw.mouse_click.map(|click| match click {
            korangar_input::MouseClick::Left => korangar_interface::layout::MouseButton::Left,
            korangar_input::MouseClick::Right => korangar_interface::layout::MouseButton::Right,
            korangar_input::MouseClick::DoubleLeft => korangar_interface::layout::MouseButton::DoubleLeft,
            korangar_input::MouseClick::DoubleRight => korangar_interface::layout::MouseButton::DoubleRight,
        });

        InputReport {
            mouse_click,
            mouse_position: ScreenPosition {
                left: raw.mouse_position.left,
                top: raw.mouse_position.top,
            },
            mouse_delta: ScreenSize {
                width: raw.mouse_delta.width,
                height: raw.mouse_delta.height,
            },
            mouse_button_released: raw.mouse_button_released,
            left_mouse_button_down: raw.left_mouse_button_down,
            scroll: raw.scroll,
            drag: raw.drag.map(|d| ScreenSize {
                width: d.width,
                height: d.height,
            }),
            characters: raw.characters,
            mouse_target: PickerTarget::Nothing,
        }
    }

    /// Check if a key was pressed this frame (for bypass checks).
    #[allow(dead_code)]
    pub fn is_key_pressed(&self, key: korangar_input::InputKeyCode) -> bool {
        self.inner.get_key(key).pressed()
    }

    pub fn handle_keyboard_input(
        &mut self,
        events: &mut Vec<InputEvent>,
        lookup: &KeybindingLookup,
        #[cfg(feature = "debug")] process_mouse: bool,
        #[cfg(feature = "debug")] use_debug_camera: bool,
    ) {
        let alt = self.inner.get_key(korangar_input::InputKeyCode::AltLeft).down();
        let ctrl = self.inner.get_key(korangar_input::InputKeyCode::ControlLeft).down();
        let shift = self.inner.get_key(korangar_input::InputKeyCode::ShiftLeft).down();

        let binding_events = self.inner.resolve_bindings(
            lookup,
            alt,
            ctrl,
            shift,
            #[cfg(feature = "debug")]
            use_debug_camera,
        );

        for be in binding_events {
            if be.pressed {
                events.push(binding_action_to_press_event(be.action));
            } else {
                if let Some(event) = binding_action_to_release_event(be.action) {
                    events.push(event);
                }
            }
        }

        // Mouse-based camera look (not a keybinding).
        #[cfg(feature = "debug")]
        if self.inner.right_mouse_down() && !self.inner.right_mouse_pressed() && process_mouse && use_debug_camera {
            let delta = self.inner.mouse_delta();
            let offset = -cgmath::Vector2::new(delta.width, delta.height);
            events.push(InputEvent::Camera(CameraEvent::LookAround { offset }));
        }
    }
}

#[cfg(test)]
mod tests;
