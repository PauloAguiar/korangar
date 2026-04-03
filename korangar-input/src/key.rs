/// Per-key state machine tracking press/release transitions.
///
/// Tracks whether a key is currently held, was held last frame, and
/// detects press/release edges. Handles the case where a key is pressed
/// and released between two `update()` calls (via `force_both`).
#[derive(Copy, Clone, Debug, Default)]
pub struct Key {
    is_down: bool,
    was_down: bool,
    is_pressed: bool,
    is_released: bool,
    force_both: bool,
}

impl Key {
    pub fn reset(&mut self) {
        self.update();
        self.is_down = false;
    }

    pub fn set_down(&mut self, is_down: bool) {
        self.is_down = is_down;

        // Key was released before we had a chance to call the update method, so we make
        // sure that we don't drop the key press.
        if !is_down && !self.was_down {
            self.force_both = true;
        }
    }

    pub fn update(&mut self) {
        self.is_pressed = self.force_both || (self.is_down && !self.was_down);
        self.is_released = self.force_both || (!self.is_down && self.was_down);
        self.was_down = self.is_down;
        self.force_both = false;
    }

    pub fn down(&self) -> bool {
        self.is_down
    }

    pub fn pressed(&self) -> bool {
        self.is_pressed
    }

    pub fn released(&self) -> bool {
        self.is_released
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_key_is_not_down() {
        let key = Key::default();
        assert!(!key.down());
        assert!(!key.pressed());
        assert!(!key.released());
    }

    #[test]
    fn press_detected_after_update() {
        let mut key = Key::default();
        key.set_down(true);
        key.update();
        assert!(key.down());
        assert!(key.pressed());
        assert!(!key.released());
    }

    #[test]
    fn release_detected_after_update() {
        let mut key = Key::default();
        // Press
        key.set_down(true);
        key.update();
        // Release
        key.set_down(false);
        key.update();
        assert!(!key.down());
        assert!(!key.pressed());
        assert!(key.released());
    }

    #[test]
    fn press_is_transient_one_frame() {
        let mut key = Key::default();
        key.set_down(true);
        key.update();
        assert!(key.pressed());
        // Second update without state change — press should be gone.
        key.update();
        assert!(key.down());
        assert!(!key.pressed());
        assert!(!key.released());
    }

    #[test]
    fn release_is_transient_one_frame() {
        let mut key = Key::default();
        key.set_down(true);
        key.update();
        key.set_down(false);
        key.update();
        assert!(key.released());
        // Second update — release gone.
        key.update();
        assert!(!key.released());
    }

    #[test]
    fn rapid_press_release_within_frame_uses_force_both() {
        let mut key = Key::default();
        // Press and release before any update.
        key.set_down(true);
        key.set_down(false);
        // force_both should be set because is_down=false and was_down=false
        // when set_down(false) was called.
        key.update();
        assert!(key.pressed(), "rapid press-release should still detect press");
        assert!(key.released(), "rapid press-release should still detect release");
    }

    #[test]
    fn force_both_clears_after_one_update() {
        let mut key = Key::default();
        key.set_down(true);
        key.set_down(false);
        key.update();
        assert!(key.pressed());
        assert!(key.released());
        // Second update — force_both was consumed.
        key.update();
        assert!(!key.pressed());
        assert!(!key.released());
    }

    #[test]
    fn reset_clears_held_state() {
        let mut key = Key::default();
        key.set_down(true);
        key.update();
        assert!(key.down());
        key.reset();
        assert!(!key.down());
    }

    #[test]
    fn reset_while_held_produces_release() {
        let mut key = Key::default();
        key.set_down(true);
        key.update();
        // reset calls update() internally then sets is_down = false.
        // After reset, the internal update sees was_down=true, is_down=true → not released yet.
        // Then is_down is set to false. Next update() will see the release.
        key.reset();
        key.update();
        assert!(key.released());
    }

    #[test]
    fn multiple_rapid_cycles() {
        let mut key = Key::default();
        // First rapid cycle.
        key.set_down(true);
        key.set_down(false);
        key.update();
        assert!(key.pressed());
        assert!(key.released());
        // Second rapid cycle.
        key.set_down(true);
        key.set_down(false);
        key.update();
        assert!(key.pressed());
        assert!(key.released());
    }

    #[test]
    fn held_key_reports_down_not_pressed_after_first_frame() {
        let mut key = Key::default();
        key.set_down(true);
        key.update(); // frame 1: pressed + down
        key.update(); // frame 2: down only
        key.update(); // frame 3: still down only
        assert!(key.down());
        assert!(!key.pressed());
        assert!(!key.released());
    }
}
