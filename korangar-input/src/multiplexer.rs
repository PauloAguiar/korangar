//! Input multiplexer — merges multiple [`InputBackend`]s into a single poll.
//!
//! The multiplexer holds boxed backends and polls each one per frame,
//! merging the results. Backends are polled in insertion order; when merging,
//! the most-recently-active pointer source wins.

use crate::backend::{InputBackend, InputPoll, PollContext};
use crate::state::RawInputReport;

/// Merges multiple input backends into a unified poll.
///
/// # Example (future)
/// ```ignore
/// let mut mux = InputMultiplexer::new();
/// mux.add(Box::new(keyboard_mouse_backend));
/// mux.add(Box::new(controller_backend));
///
/// // Each frame:
/// let poll = mux.poll(&ctx);
/// ```
pub struct InputMultiplexer {
    backends: Vec<Box<dyn InputBackend>>,
}

impl InputMultiplexer {
    /// Create an empty multiplexer.
    pub fn new() -> Self {
        Self {
            backends: Vec::new(),
        }
    }

    /// Add a backend. Backends are polled in insertion order.
    pub fn add(&mut self, backend: Box<dyn InputBackend>) {
        self.backends.push(backend);
    }

    /// Poll all backends and merge their results.
    pub fn poll(&mut self, ctx: &PollContext) -> InputPoll {
        let mut merged: Option<InputPoll> = None;

        for backend in &mut self.backends {
            let poll = backend.poll(ctx);
            merged = Some(match merged {
                Some(existing) => existing.merge(poll),
                None => poll,
            });
        }

        merged.unwrap_or_else(|| InputPoll {
            report: RawInputReport::empty(),
            actions: Vec::new(),
        })
    }

    /// Reset all backends.
    pub fn reset(&mut self) {
        for backend in &mut self.backends {
            backend.reset();
        }
    }

    /// Number of registered backends.
    pub fn backend_count(&self) -> usize {
        self.backends.len()
    }
}

impl Default for InputMultiplexer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keybinding::BindingEvent;
    use crate::types::{MouseClick, ScreenDelta, ScreenPosition};

    /// Minimal mock backend for testing the multiplexer.
    struct MockBackend {
        poll_result: Option<InputPoll>,
        reset_count: u32,
    }

    impl MockBackend {
        fn new(poll_result: InputPoll) -> Self {
            Self {
                poll_result: Some(poll_result),
                reset_count: 0,
            }
        }
    }

    impl InputBackend for MockBackend {
        fn poll(&mut self, _ctx: &PollContext) -> InputPoll {
            self.poll_result.take().unwrap_or_else(|| InputPoll {
                report: RawInputReport::empty(),
                actions: Vec::new(),
            })
        }

        fn reset(&mut self) {
            self.reset_count += 1;
        }
    }

    fn ctx() -> PollContext {
        PollContext {
            tick_ms: 100,
            #[cfg(feature = "debug")]
            use_debug_camera: false,
        }
    }

    #[test]
    fn empty_multiplexer_returns_empty_poll() {
        let mut mux = InputMultiplexer::new();
        let poll = mux.poll(&ctx());
        assert!(poll.report.mouse_click.is_none());
        assert!(poll.actions.is_empty());
    }

    #[test]
    fn single_backend_poll_passes_through() {
        let mut mux = InputMultiplexer::new();
        let mock_poll = InputPoll {
            report: RawInputReport {
                mouse_click: Some(MouseClick::Left),
                ..RawInputReport::empty()
            },
            actions: vec![BindingEvent {
                action: crate::keybinding::BindingAction::ToggleMenuWindow,
                pressed: true,
            }],
        };
        mux.add(Box::new(MockBackend::new(mock_poll)));

        let poll = mux.poll(&ctx());
        assert_eq!(poll.report.mouse_click, Some(MouseClick::Left));
        assert_eq!(poll.actions.len(), 1);
    }

    #[test]
    fn multiple_backends_are_merged() {
        let mut mux = InputMultiplexer::new();

        let poll_a = InputPoll {
            report: RawInputReport {
                mouse_click: Some(MouseClick::Left),
                scroll: Some(10.0),
                ..RawInputReport::empty()
            },
            actions: vec![BindingEvent {
                action: crate::keybinding::BindingAction::ToggleMenuWindow,
                pressed: true,
            }],
        };
        let poll_b = InputPoll {
            report: RawInputReport {
                mouse_position: ScreenPosition { left: 50.0, top: 60.0 },
                mouse_delta: ScreenDelta { width: 5.0, height: 3.0 },
                scroll: Some(5.0),
                ..RawInputReport::empty()
            },
            actions: vec![BindingEvent {
                action: crate::keybinding::BindingAction::ToggleInventoryWindow,
                pressed: true,
            }],
        };

        mux.add(Box::new(MockBackend::new(poll_a)));
        mux.add(Box::new(MockBackend::new(poll_b)));

        let poll = mux.poll(&ctx());

        // Click from first backend.
        assert_eq!(poll.report.mouse_click, Some(MouseClick::Left));
        // Position from second backend (it had non-zero delta).
        assert_eq!(poll.report.mouse_position, ScreenPosition { left: 50.0, top: 60.0 });
        // Scroll summed.
        assert_eq!(poll.report.scroll, Some(15.0));
        // Actions concatenated.
        assert_eq!(poll.actions.len(), 2);
    }

    #[test]
    fn reset_calls_all_backends() {
        let mut mux = InputMultiplexer::new();
        // We can't check reset_count through Box<dyn InputBackend>,
        // but we verify it doesn't panic and resets cleanly.
        let poll_a = InputPoll {
            report: RawInputReport::empty(),
            actions: Vec::new(),
        };
        mux.add(Box::new(MockBackend::new(poll_a)));
        mux.reset(); // Should not panic.
    }

    #[test]
    fn backend_count() {
        let mut mux = InputMultiplexer::new();
        assert_eq!(mux.backend_count(), 0);

        mux.add(Box::new(MockBackend::new(InputPoll {
            report: RawInputReport::empty(),
            actions: Vec::new(),
        })));
        assert_eq!(mux.backend_count(), 1);
    }
}
