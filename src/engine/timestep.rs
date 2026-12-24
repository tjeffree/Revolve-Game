//! Fixed-timestep accumulator: the simulation always advances in exact
//! `1/120 s` steps and rendering interpolates between the last two states.

pub const SIM_HZ: f32 = 120.0;
pub const SIM_DT: f32 = 1.0 / SIM_HZ;

/// Longest real frame we will try to catch up on. Anything longer (window
/// drag, debugger, disk stall) slows the game down instead of spiralling.
const MAX_FRAME: f32 = 0.1;

#[derive(Debug, Default)]
pub struct FixedTimestep {
    accumulator: f32,
}

impl FixedTimestep {
    /// Add elapsed real time; returns how many simulation steps to run now.
    pub fn advance(&mut self, frame_dt: f32) -> u32 {
        self.accumulator += frame_dt.clamp(0.0, MAX_FRAME);
        let steps = (self.accumulator / SIM_DT + 1e-4).floor() as u32;
        self.accumulator = (self.accumulator - steps as f32 * SIM_DT).max(0.0);
        steps
    }

    /// Interpolation factor in `[0, 1]` between previous and current state.
    pub fn alpha(&self) -> f32 {
        (self.accumulator / SIM_DT).clamp(0.0, 1.0)
    }

    pub fn reset(&mut self) {
        self.accumulator = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_count_tracks_real_time_at_any_frame_rate() {
        for fps in [24.0, 59.94, 60.0, 119.0, 144.0, 240.0, 1000.0] {
            let mut ts = FixedTimestep::default();
            let frames = (fps * 5.0) as u32;
            let steps: u32 = (0..frames).map(|_| ts.advance(1.0 / fps)).sum();
            let expected = frames as f32 / fps * SIM_HZ;
            assert!(
                (steps as f32 - expected).abs() <= 1.5,
                "{fps} fps: {steps} vs {expected}"
            );
            assert!((0.0..=1.0).contains(&ts.alpha()));
        }
    }

    #[test]
    fn long_stall_is_clamped() {
        let mut ts = FixedTimestep::default();
        assert!(ts.advance(30.0) <= (MAX_FRAME * SIM_HZ) as u32 + 1);
        assert_eq!(ts.advance(0.0), 0);
        assert_eq!(ts.advance(-1.0), 0, "clock going backwards is ignored");
    }

    #[test]
    fn exact_frames_do_not_jitter() {
        let mut ts = FixedTimestep::default();
        assert!((0..600).all(|_| ts.advance(1.0 / 60.0) == 2));
    }
}
