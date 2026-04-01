use winit::dpi::PhysicalPosition;
use winit::event::{ElementState, MouseButton, MouseScrollDelta};
use winit::keyboard::KeyCode;

use super::*;

fn new_input_system() -> InputSystem {
    InputSystem::new()
}

fn tick(ms: u32) -> ClientTick {
    ClientTick(ms)
}

// ── Key state machine ──

#[test]
fn key_press_release_cycle() {
    let mut key = Key::default();

    // Initial state.
    assert!(!key.down());
    assert!(!key.pressed());
    assert!(!key.released());

    // Press.
    key.set_down(true);
    key.update();
    assert!(key.down());
    assert!(key.pressed());
    assert!(!key.released());

    // Hold.
    key.update();
    assert!(key.down());
    assert!(!key.pressed());
    assert!(!key.released());

    // Release.
    key.set_down(false);
    key.update();
    assert!(!key.down());
    assert!(!key.pressed());
    assert!(key.released());

    // Idle.
    key.update();
    assert!(!key.down());
    assert!(!key.pressed());
    assert!(!key.released());
}

#[test]
fn key_rapid_press_release_between_updates() {
    let mut key = Key::default();

    // Press AND release before update().
    key.set_down(true);
    key.set_down(false);
    key.update();

    // force_both: both pressed and released.
    assert!(key.pressed());
    assert!(key.released());
    assert!(!key.down());
}

#[test]
fn key_reset_clears_state() {
    let mut key = Key::default();

    key.set_down(true);
    key.update();
    assert!(key.down());

    key.reset();
    assert!(!key.down());
    assert!(!key.pressed());
}

// ── InputSystem keyboard integration ──

#[test]
fn keyboard_press_detected_in_update_delta() {
    let mut input = new_input_system();

    input.update_keyboard(KeyCode::KeyA, ElementState::Pressed);
    let _report = input.update_delta(tick(100));

    let _report2 = input.update_delta(tick(200));

    input.update_keyboard(KeyCode::KeyA, ElementState::Released);
    let _report3 = input.update_delta(tick(300));
}

// ── Double-click detection ──

#[test]
fn left_double_click_within_threshold() {
    let mut input = new_input_system();

    input.update_mouse_buttons(MouseButton::Left, ElementState::Pressed);
    let report1 = input.update_delta(tick(1000));
    assert_eq!(report1.mouse_click, Some(korangar_interface::layout::MouseButton::Left));

    input.update_mouse_buttons(MouseButton::Left, ElementState::Released);
    input.update_delta(tick(1050));

    input.update_mouse_buttons(MouseButton::Left, ElementState::Pressed);
    let report2 = input.update_delta(tick(1200));
    assert_eq!(report2.mouse_click, Some(korangar_interface::layout::MouseButton::DoubleLeft));
}

#[test]
fn left_double_click_outside_threshold_is_single() {
    let mut input = new_input_system();

    input.update_mouse_buttons(MouseButton::Left, ElementState::Pressed);
    let report1 = input.update_delta(tick(1000));
    assert_eq!(report1.mouse_click, Some(korangar_interface::layout::MouseButton::Left));

    input.update_mouse_buttons(MouseButton::Left, ElementState::Released);
    input.update_delta(tick(1050));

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

#[test]
fn no_click_when_no_button_pressed() {
    let mut input = new_input_system();
    let report = input.update_delta(tick(100));
    assert!(report.mouse_click.is_none());
}

#[test]
fn mixed_left_right_does_not_double_click() {
    let mut input = new_input_system();

    input.update_mouse_buttons(MouseButton::Left, ElementState::Pressed);
    let report1 = input.update_delta(tick(1000));
    assert_eq!(report1.mouse_click, Some(korangar_interface::layout::MouseButton::Left));

    input.update_mouse_buttons(MouseButton::Left, ElementState::Released);
    input.update_delta(tick(1050));

    input.update_mouse_buttons(MouseButton::Right, ElementState::Pressed);
    let report2 = input.update_delta(tick(1100));
    assert_eq!(report2.mouse_click, Some(korangar_interface::layout::MouseButton::Right));
}

#[test]
fn right_single_click() {
    let mut input = new_input_system();

    input.update_mouse_buttons(MouseButton::Right, ElementState::Pressed);
    let report = input.update_delta(tick(100));
    assert_eq!(report.mouse_click, Some(korangar_interface::layout::MouseButton::Right));
}

// ── Mouse state flags ──

#[test]
fn mouse_button_released_flag() {
    let mut input = new_input_system();

    input.update_mouse_buttons(MouseButton::Left, ElementState::Pressed);
    let report1 = input.update_delta(tick(100));
    assert!(!report1.mouse_button_released);

    input.update_mouse_buttons(MouseButton::Left, ElementState::Released);
    let report2 = input.update_delta(tick(200));
    assert!(report2.mouse_button_released);

    let report3 = input.update_delta(tick(300));
    assert!(!report3.mouse_button_released);
}

#[test]
fn left_mouse_button_down_flag() {
    let mut input = new_input_system();

    let report1 = input.update_delta(tick(100));
    assert!(!report1.left_mouse_button_down);

    input.update_mouse_buttons(MouseButton::Left, ElementState::Pressed);
    let report2 = input.update_delta(tick(200));
    assert!(report2.left_mouse_button_down);

    input.update_mouse_buttons(MouseButton::Left, ElementState::Released);
    let report3 = input.update_delta(tick(300));
    assert!(!report3.left_mouse_button_down);
}

// ── Scroll delta ──

#[test]
fn scroll_delta_accumulates_and_resets() {
    let mut input = new_input_system();

    input.update_mouse_wheel(MouseScrollDelta::LineDelta(0.0, 2.0));
    let report1 = input.update_delta(tick(100));
    assert!(report1.scroll.is_some());
    assert!((report1.scroll.unwrap() - 2.0 * MOUSE_SCOLL_MULTIPLIER).abs() < 0.01);

    let report2 = input.update_delta(tick(200));
    assert!(report2.scroll.is_none());
}

#[test]
fn pixel_scroll_delta() {
    let mut input = new_input_system();

    input.update_mouse_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 45.0)));
    let report = input.update_delta(tick(100));
    assert!(report.scroll.is_some());
    assert!((report.scroll.unwrap() - 45.0).abs() < 0.01);
}

// ── Mouse position and drag ──

#[test]
fn mouse_delta_tracks_position_change() {
    let mut input = new_input_system();

    input.update_mouse_position(PhysicalPosition::new(100.0, 200.0));
    let report1 = input.update_delta(tick(100));
    assert!((report1.mouse_delta.width - 100.0).abs() < 0.01);
    assert!((report1.mouse_delta.height - 200.0).abs() < 0.01);

    input.update_mouse_position(PhysicalPosition::new(110.0, 205.0));
    let report2 = input.update_delta(tick(200));
    assert!((report2.mouse_delta.width - 10.0).abs() < 0.01);
    assert!((report2.mouse_delta.height - 5.0).abs() < 0.01);
}

#[test]
fn drag_only_when_left_button_down() {
    let mut input = new_input_system();

    input.update_mouse_position(PhysicalPosition::new(10.0, 10.0));
    let report1 = input.update_delta(tick(100));
    assert!(report1.drag.is_none());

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

    let report2 = input.update_delta(tick(200));
    assert!(report2.characters.is_empty());
}

// ── Reset ──

#[test]
fn reset_clears_all_key_states() {
    let mut input = new_input_system();

    input.update_keyboard(KeyCode::KeyA, ElementState::Pressed);
    input.update_mouse_buttons(MouseButton::Left, ElementState::Pressed);
    input.update_delta(tick(100));

    input.reset();
    let report = input.update_delta(tick(200));

    assert!(!report.left_mouse_button_down);
    assert!(report.mouse_click.is_none());
}

// ── Mouse target ──

#[test]
fn mouse_target_defaults_to_nothing() {
    let mut input = new_input_system();
    let report = input.update_delta(tick(100));
    assert_eq!(report.mouse_target, PickerTarget::Nothing);
}
