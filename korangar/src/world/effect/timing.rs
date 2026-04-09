/// Easing curve types for effect animations.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EasingCurve {
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
}

impl EasingCurve {
    /// Parse from a Lua string.
    pub fn from_str(s: &str) -> Self {
        match s {
            "ease_in" => Self::EaseIn,
            "ease_out" => Self::EaseOut,
            "ease_in_out" => Self::EaseInOut,
            _ => Self::Linear,
        }
    }

    /// Apply the easing curve to a normalized time value (0.0 to 1.0).
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::EaseIn => t * t,
            Self::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
            Self::EaseInOut => {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
                }
            }
        }
    }
}

/// Common timing parameters for effect primitives.
#[derive(Debug, Clone)]
pub struct EffectTiming {
    /// Total lifetime in seconds.
    pub duration: f32,
    /// Delay before the effect starts (seconds).
    pub delay: f32,
    /// Fade-in duration (seconds).
    pub fade_in: f32,
    /// Fade-out duration (seconds).
    pub fade_out: f32,
    /// Easing curve for animated properties.
    pub easing: EasingCurve,
    /// Number of loops (0 = infinite until removed, 1 = play once).
    pub loops: u32,
}

impl Default for EffectTiming {
    fn default() -> Self {
        Self {
            duration: 1.0,
            delay: 0.0,
            fade_in: 0.1,
            fade_out: 0.3,
            easing: EasingCurve::Linear,
            loops: 1,
        }
    }
}

impl EffectTiming {
    /// Parse timing parameters from a Lua table, using defaults for missing fields.
    pub fn from_lua_table(table: &mlua::Table) -> mlua::Result<Self> {
        let duration: f32 = table.get("duration").unwrap_or(1.0);
        let delay: f32 = table.get("delay").unwrap_or(0.0);
        let fade_in: f32 = table.get("fade_in").unwrap_or(0.1);
        let fade_out: f32 = table.get("fade_out").unwrap_or(0.3);
        let easing = table
            .get::<String>("easing")
            .map(|s| EasingCurve::from_str(&s))
            .unwrap_or(EasingCurve::Linear);
        let loops: u32 = table.get("loops").unwrap_or(1);

        Ok(Self {
            duration,
            delay,
            fade_in,
            fade_out,
            easing,
            loops,
        })
    }

    /// Calculate the current opacity based on elapsed time, considering delay, fade-in/out.
    pub fn calculate_opacity(&self, elapsed: f32) -> f32 {
        let active_time = elapsed - self.delay;
        if active_time < 0.0 {
            return 0.0;
        }

        let loop_time = if self.loops == 0 {
            active_time % self.duration
        } else {
            let total = self.duration * self.loops as f32;
            if active_time >= total {
                return 0.0;
            }
            active_time % self.duration
        };

        // Fade in
        let fade_in_alpha = if self.fade_in > 0.0 {
            (loop_time / self.fade_in).min(1.0)
        } else {
            1.0
        };

        // Fade out
        let time_remaining = self.duration - loop_time;
        let fade_out_alpha = if self.fade_out > 0.0 {
            (time_remaining / self.fade_out).min(1.0)
        } else {
            1.0
        };

        fade_in_alpha * fade_out_alpha
    }

    /// Calculate the normalized progress (0.0 to 1.0) with easing applied.
    pub fn calculate_progress(&self, elapsed: f32) -> f32 {
        let active_time = elapsed - self.delay;
        if active_time < 0.0 {
            return 0.0;
        }

        let loop_time = if self.loops == 0 {
            active_time % self.duration
        } else {
            active_time.min(self.duration * self.loops as f32)
                % self.duration
        };

        let t = (loop_time / self.duration).clamp(0.0, 1.0);
        self.easing.apply(t)
    }

    /// Returns true if the effect has finished all loops.
    pub fn is_finished(&self, elapsed: f32) -> bool {
        if self.loops == 0 {
            return false; // infinite
        }
        let active_time = elapsed - self.delay;
        active_time >= self.duration * self.loops as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_easing() {
        assert!((EasingCurve::Linear.apply(0.0) - 0.0).abs() < 0.001);
        assert!((EasingCurve::Linear.apply(0.5) - 0.5).abs() < 0.001);
        assert!((EasingCurve::Linear.apply(1.0) - 1.0).abs() < 0.001);
    }

    #[test]
    fn ease_out_starts_fast() {
        let mid = EasingCurve::EaseOut.apply(0.5);
        assert!(mid > 0.5); // ease_out is ahead of linear at midpoint
    }

    #[test]
    fn ease_in_starts_slow() {
        let mid = EasingCurve::EaseIn.apply(0.5);
        assert!(mid < 0.5); // ease_in is behind linear at midpoint
    }

    #[test]
    fn fade_in_out() {
        let timing = EffectTiming {
            duration: 2.0,
            fade_in: 0.5,
            fade_out: 0.5,
            ..Default::default()
        };

        assert!((timing.calculate_opacity(0.0) - 0.0).abs() < 0.001);
        assert!((timing.calculate_opacity(0.25) - 0.5).abs() < 0.001);
        assert!((timing.calculate_opacity(0.5) - 1.0).abs() < 0.001);
        assert!((timing.calculate_opacity(1.0) - 1.0).abs() < 0.001);
        assert!((timing.calculate_opacity(1.75) - 0.5).abs() < 0.001);
        assert!((timing.calculate_opacity(2.0) - 0.0).abs() < 0.001);
    }

    #[test]
    fn delay_offsets_start() {
        let timing = EffectTiming {
            duration: 1.0,
            delay: 0.5,
            fade_in: 0.0,
            fade_out: 0.0,
            ..Default::default()
        };

        assert!((timing.calculate_opacity(0.0) - 0.0).abs() < 0.001);
        assert!((timing.calculate_opacity(0.4) - 0.0).abs() < 0.001);
        assert!((timing.calculate_opacity(0.6) - 1.0).abs() < 0.001);
    }

    #[test]
    fn finished_after_duration() {
        let timing = EffectTiming {
            duration: 1.0,
            loops: 1,
            ..Default::default()
        };

        assert!(!timing.is_finished(0.5));
        assert!(timing.is_finished(1.0));
        assert!(timing.is_finished(2.0));
    }

    #[test]
    fn infinite_loops_never_finish() {
        let timing = EffectTiming {
            duration: 1.0,
            loops: 0,
            ..Default::default()
        };

        assert!(!timing.is_finished(100.0));
    }

    #[test]
    fn progress_with_easing() {
        let timing = EffectTiming {
            duration: 2.0,
            easing: EasingCurve::EaseOut,
            ..Default::default()
        };

        let p = timing.calculate_progress(1.0); // halfway through
        assert!(p > 0.5); // ease_out is ahead at midpoint
    }
}
