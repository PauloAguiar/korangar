//! Input backend abstraction.
//!
//! Each input source (keyboard/mouse, controller, touch) implements [`InputBackend`].
//! The trait defines only the *output* side — each backend has its own typed
//! `update_*` methods for feeding raw OS/hardware events.
//!
//! Per frame, the application calls [`InputBackend::poll`] on each backend to get
//! an [`InputPoll`], then merges them via [`InputPoll::merge`] (or uses
//! [`InputMultiplexer`](crate::multiplexer::InputMultiplexer)).

use crate::keybinding::BindingEvent;
use crate::state::RawInputReport;
use crate::types::{ScreenDelta, ScreenPosition};

/// External state the application provides to backends each frame.
pub struct PollContext {
    /// Current client tick in milliseconds.
    pub tick_ms: u32,
    /// Whether the debug camera is active (only used with `debug` feature).
    #[cfg(feature = "debug")]
    pub use_debug_camera: bool,
}

/// Combined output from an input backend for one frame.
pub struct InputPoll {
    /// Mouse/pointer state for this frame.
    pub report: RawInputReport,
    /// Semantic binding actions triggered this frame.
    pub actions: Vec<BindingEvent>,
}

/// Trait implemented by each input source.
///
/// The trait is object-safe so backends can be stored as `Box<dyn InputBackend>`.
pub trait InputBackend {
    /// Process accumulated input for this frame and return the results.
    ///
    /// Must be called exactly once per frame. The `ctx` provides external state
    /// (tick, debug flags) that backends may need.
    fn poll(&mut self, ctx: &PollContext) -> InputPoll;

    /// Reset all tracked state (e.g., when the window loses focus).
    fn reset(&mut self);
}

impl InputPoll {
    /// Merge another poll into this one.
    ///
    /// Used when multiple backends are active simultaneously.
    ///
    /// Merge strategy:
    /// - **Pointer position**: if `other` moved the pointer this frame (non-zero delta),
    ///   its position wins; otherwise keep `self`'s.
    /// - **Mouse delta**: summed.
    /// - **Mouse click**: first `Some` wins.
    /// - **Button released / button down**: logical OR.
    /// - **Scroll**: summed.
    /// - **Drag**: first `Some` wins.
    /// - **Characters**: concatenated.
    /// - **Actions**: concatenated.
    pub fn merge(mut self, other: InputPoll) -> Self {
        // Pointer position: last-active backend wins.
        let other_moved = other.report.mouse_delta.width != 0.0 || other.report.mouse_delta.height != 0.0;
        let mouse_position = if other_moved {
            other.report.mouse_position
        } else {
            self.report.mouse_position
        };

        let mouse_delta = ScreenDelta {
            width: self.report.mouse_delta.width + other.report.mouse_delta.width,
            height: self.report.mouse_delta.height + other.report.mouse_delta.height,
        };

        let mouse_click = self.report.mouse_click.or(other.report.mouse_click);
        let mouse_button_released = self.report.mouse_button_released || other.report.mouse_button_released;
        let left_mouse_button_down = self.report.left_mouse_button_down || other.report.left_mouse_button_down;

        let scroll = match (self.report.scroll, other.report.scroll) {
            (Some(a), Some(b)) => Some(a + b),
            (a, b) => a.or(b),
        };

        let drag = self.report.drag.or(other.report.drag);

        let mut characters = self.report.characters;
        characters.extend(other.report.characters);

        self.actions.extend(other.actions);

        InputPoll {
            report: RawInputReport {
                mouse_click,
                mouse_position,
                mouse_delta,
                mouse_button_released,
                left_mouse_button_down,
                scroll,
                drag,
                characters,
            },
            actions: self.actions,
        }
    }
}

impl RawInputReport {
    /// Create an empty report (no input activity).
    pub fn empty() -> Self {
        Self {
            mouse_click: None,
            mouse_position: ScreenPosition::default(),
            mouse_delta: ScreenDelta::default(),
            mouse_button_released: false,
            left_mouse_button_down: false,
            scroll: None,
            drag: None,
            characters: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keybinding::BindingAction;
    use crate::types::MouseClick;

    fn empty_poll() -> InputPoll {
        InputPoll {
            report: RawInputReport::empty(),
            actions: Vec::new(),
        }
    }

    fn poll_with_position(left: f32, top: f32, delta_x: f32, delta_y: f32) -> InputPoll {
        InputPoll {
            report: RawInputReport {
                mouse_position: ScreenPosition { left, top },
                mouse_delta: ScreenDelta {
                    width: delta_x,
                    height: delta_y,
                },
                ..RawInputReport::empty()
            },
            actions: Vec::new(),
        }
    }

    // ── Merge: actions ──

    #[test]
    fn merge_concatenates_actions() {
        let a = InputPoll {
            report: RawInputReport::empty(),
            actions: vec![BindingEvent {
                action: BindingAction::ToggleMenuWindow,
                pressed: true,
            }],
        };
        let b = InputPoll {
            report: RawInputReport::empty(),
            actions: vec![BindingEvent {
                action: BindingAction::ToggleInventoryWindow,
                pressed: true,
            }],
        };
        let merged = a.merge(b);
        assert_eq!(merged.actions.len(), 2);
        assert_eq!(merged.actions[0].action, BindingAction::ToggleMenuWindow);
        assert_eq!(merged.actions[1].action, BindingAction::ToggleInventoryWindow);
    }

    // ── Merge: pointer ──

    #[test]
    fn merge_position_uses_active_backend() {
        let a = poll_with_position(100.0, 200.0, 0.0, 0.0); // no movement
        let b = poll_with_position(50.0, 60.0, 5.0, 3.0); // moved this frame
        let merged = a.merge(b);
        assert_eq!(merged.report.mouse_position, ScreenPosition { left: 50.0, top: 60.0 });
    }

    #[test]
    fn merge_position_keeps_first_when_second_idle() {
        let a = poll_with_position(100.0, 200.0, 1.0, 0.0); // moved
        let b = poll_with_position(0.0, 0.0, 0.0, 0.0); // idle
        let merged = a.merge(b);
        assert_eq!(merged.report.mouse_position, ScreenPosition { left: 100.0, top: 200.0 });
    }

    #[test]
    fn merge_sums_mouse_deltas() {
        let a = poll_with_position(0.0, 0.0, 3.0, 4.0);
        let b = poll_with_position(0.0, 0.0, 1.0, 2.0);
        let merged = a.merge(b);
        assert!((merged.report.mouse_delta.width - 4.0).abs() < 0.01);
        assert!((merged.report.mouse_delta.height - 6.0).abs() < 0.01);
    }

    // ── Merge: clicks ──

    #[test]
    fn merge_click_first_wins() {
        let mut a = empty_poll();
        a.report.mouse_click = Some(MouseClick::Left);
        let mut b = empty_poll();
        b.report.mouse_click = Some(MouseClick::Right);
        let merged = a.merge(b);
        assert_eq!(merged.report.mouse_click, Some(MouseClick::Left));
    }

    #[test]
    fn merge_click_takes_some_over_none() {
        let a = empty_poll();
        let mut b = empty_poll();
        b.report.mouse_click = Some(MouseClick::Right);
        let merged = a.merge(b);
        assert_eq!(merged.report.mouse_click, Some(MouseClick::Right));
    }

    // ── Merge: flags ──

    #[test]
    fn merge_button_released_is_or() {
        let mut a = empty_poll();
        a.report.mouse_button_released = false;
        let mut b = empty_poll();
        b.report.mouse_button_released = true;
        let merged = a.merge(b);
        assert!(merged.report.mouse_button_released);
    }

    #[test]
    fn merge_left_button_down_is_or() {
        let mut a = empty_poll();
        a.report.left_mouse_button_down = true;
        let b = empty_poll();
        let merged = a.merge(b);
        assert!(merged.report.left_mouse_button_down);
    }

    // ── Merge: scroll ──

    #[test]
    fn merge_scroll_sums() {
        let mut a = empty_poll();
        a.report.scroll = Some(10.0);
        let mut b = empty_poll();
        b.report.scroll = Some(5.0);
        let merged = a.merge(b);
        assert_eq!(merged.report.scroll, Some(15.0));
    }

    #[test]
    fn merge_scroll_takes_some_over_none() {
        let a = empty_poll();
        let mut b = empty_poll();
        b.report.scroll = Some(7.0);
        let merged = a.merge(b);
        assert_eq!(merged.report.scroll, Some(7.0));
    }

    // ── Merge: characters ──

    #[test]
    fn merge_concatenates_characters() {
        let mut a = empty_poll();
        a.report.characters = vec!['a', 'b'];
        let mut b = empty_poll();
        b.report.characters = vec!['c'];
        let merged = a.merge(b);
        assert_eq!(merged.report.characters, vec!['a', 'b', 'c']);
    }

    // ── Merge: drag ──

    #[test]
    fn merge_drag_first_wins() {
        let mut a = empty_poll();
        a.report.drag = Some(ScreenDelta { width: 1.0, height: 2.0 });
        let mut b = empty_poll();
        b.report.drag = Some(ScreenDelta { width: 3.0, height: 4.0 });
        let merged = a.merge(b);
        assert_eq!(merged.report.drag, Some(ScreenDelta { width: 1.0, height: 2.0 }));
    }

    // ── Empty report ──

    #[test]
    fn empty_report_has_no_activity() {
        let report = RawInputReport::empty();
        assert!(report.mouse_click.is_none());
        assert!(!report.mouse_button_released);
        assert!(!report.left_mouse_button_down);
        assert!(report.scroll.is_none());
        assert!(report.drag.is_none());
        assert!(report.characters.is_empty());
    }
}
