//! Pure math: cylindrical coordinates, deterministic RNG and easing helpers.

pub mod cylindrical;
pub mod rng;

/// Frame-rate independent exponential smoothing.
///
/// `rate` is roughly "how many times per second we close ~63% of the gap".
pub fn damp(current: f32, target: f32, rate: f32, dt: f32) -> f32 {
    target + (current - target) * (-rate * dt).exp()
}

/// Move `current` toward `target` by at most `max_delta`.
pub fn approach(current: f32, target: f32, max_delta: f32) -> f32 {
    if current < target {
        (current + max_delta).min(target)
    } else {
        (current - max_delta).max(target)
    }
}

pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approach_never_overshoots() {
        assert_eq!(approach(0.0, 1.0, 0.3), 0.3);
        assert_eq!(approach(0.9, 1.0, 0.3), 1.0);
        assert_eq!(approach(1.0, -1.0, 5.0), -1.0);
    }

    #[test]
    fn damp_is_frame_rate_independent() {
        let one = damp(0.0, 10.0, 8.0, 0.1);
        let mut many = 0.0;
        for _ in 0..10 {
            many = damp(many, 10.0, 8.0, 0.01);
        }
        assert!((one - many).abs() < 1e-3);
    }
}
