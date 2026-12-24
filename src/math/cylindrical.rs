//! Cylindrical coordinate math.
//!
//! The playfield is a 2D manifold `(theta, y)` wrapped around the tower's Y
//! axis. World space uses `x = r sin(theta)`, `z = r cos(theta)`, so for a
//! camera outside the tower looking inward, **increasing theta is always
//! screen-right**.

use glam::Vec3;
use std::f32::consts::{PI, TAU};

/// Wrap an angle into `[0, 2π)`.
pub fn wrap_theta(theta: f32) -> f32 {
    let w = theta.rem_euclid(TAU);
    // `rem_euclid` of a tiny negative number rounds up to exactly TAU in f32.
    if w >= TAU { 0.0 } else { w }
}

/// Signed shortest angular distance that takes `from` to `to`, in `(-π, π]`.
pub fn delta_theta(from: f32, to: f32) -> f32 {
    let d = wrap_theta(to - from);
    if d > PI { d - TAU } else { d }
}

/// Interpolate between two angles along the shortest arc.
pub fn lerp_theta(a: f32, b: f32, t: f32) -> f32 {
    wrap_theta(a + delta_theta(a, b) * t)
}

/// Unit vector pointing away from the tower axis at `theta`.
pub fn radial(theta: f32) -> Vec3 {
    let (s, c) = theta.sin_cos();
    Vec3::new(s, 0.0, c)
}

/// Unit vector pointing toward increasing `theta`.
pub fn tangent(theta: f32) -> Vec3 {
    let (s, c) = theta.sin_cos();
    Vec3::new(c, 0.0, -s)
}

pub fn to_world(theta: f32, y: f32, r: f32) -> Vec3 {
    let (s, c) = theta.sin_cos();
    Vec3::new(r * s, y, r * c)
}

/// A position on the playfield. `r_offset` is measured outward from the tower
/// surface at `y` (see [`TowerProfile::radius_at`]).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CylPos {
    pub theta: f32,
    pub y: f32,
    pub r_offset: f32,
}

impl CylPos {
    pub fn new(theta: f32, y: f32, r_offset: f32) -> Self {
        Self {
            theta: wrap_theta(theta),
            y,
            r_offset,
        }
    }

    pub fn world(&self, profile: &TowerProfile) -> Vec3 {
        to_world(
            self.theta,
            self.y,
            profile.radius_at(self.y) + self.r_offset,
        )
    }

    pub fn lerp(&self, other: &CylPos, t: f32) -> CylPos {
        CylPos {
            theta: lerp_theta(self.theta, other.theta, t),
            y: self.y + (other.y - self.y) * t,
            r_offset: self.r_offset + (other.r_offset - self.r_offset) * t,
        }
    }
}

/// Tower radius as a function of altitude: a monotone cubic (Fritsch-Carlson)
/// spline through authored knots. Monotone tangents guarantee the radius never
/// overshoots its knots, so a stage author's min/max are the real min/max.
#[derive(Debug, Clone)]
pub struct TowerProfile {
    knots: Vec<(f32, f32)>,
    tangents: Vec<f32>,
}

impl TowerProfile {
    /// Build from `(y, radius)` knots. Knots are sorted; duplicates in `y` are
    /// dropped. An empty list yields a plain 12 m cylinder.
    pub fn new(mut knots: Vec<(f32, f32)>) -> Self {
        knots.sort_by(|a, b| a.0.total_cmp(&b.0));
        knots.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-4);
        if knots.is_empty() {
            knots.push((0.0, 12.0));
        }
        let n = knots.len();
        let mut tangents = vec![0.0; n];
        if n >= 2 {
            let secants: Vec<f32> = knots
                .windows(2)
                .map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0))
                .collect();
            for i in 1..n - 1 {
                let (a, b) = (secants[i - 1], secants[i]);
                // Local extremum -> flat tangent; otherwise harmonic mean.
                tangents[i] = if a * b <= 0.0 {
                    0.0
                } else {
                    2.0 * a * b / (a + b)
                };
            }
        }
        Self { knots, tangents }
    }

    pub fn radius_at(&self, y: f32) -> f32 {
        let k = &self.knots;
        let last = k.len() - 1;
        if y <= k[0].0 {
            return k[0].1;
        }
        if y >= k[last].0 {
            return k[last].1;
        }
        let i = k.partition_point(|p| p.0 <= y) - 1;
        let h = k[i + 1].0 - k[i].0;
        let t = (y - k[i].0) / h;
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * k[i].1
            + (t3 - 2.0 * t2 + t) * h * self.tangents[i]
            + (-2.0 * t3 + 3.0 * t2) * k[i + 1].1
            + (t3 - t2) * h * self.tangents[i + 1]
    }

    /// `dr/dy`, used to tilt the tower's surface normals.
    #[cfg(test)]
    pub fn slope_at(&self, y: f32) -> f32 {
        const E: f32 = 0.05;
        (self.radius_at(y + E) - self.radius_at(y - E)) / (2.0 * E)
    }
}

/// Axis-aligned box on the unrolled cylinder: centre angle and half-width in
/// radians, plus a vertical span in metres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CylAabb {
    pub theta: f32,
    pub half_theta: f32,
    pub y_min: f32,
    pub y_max: f32,
}

impl CylAabb {
    pub fn new(theta: f32, half_theta: f32, y_min: f32, y_max: f32) -> Self {
        Self {
            theta: wrap_theta(theta),
            half_theta: half_theta.min(PI),
            y_min,
            y_max,
        }
    }

    /// Build from an arc that runs in the +theta direction from `start` to
    /// `end`. `end < start` means the arc crosses the seam (e.g. 6.1 -> 0.2).
    /// An arc of a full turn or more becomes a complete ring.
    pub fn from_arc(start: f32, end: f32, y_min: f32, y_max: f32) -> Self {
        let span = if end - start >= TAU - 1e-4 {
            TAU
        } else {
            wrap_theta(end - start)
        };
        Self::new(start + span * 0.5, span * 0.5, y_min, y_max)
    }

    pub fn is_full_ring(&self) -> bool {
        self.half_theta >= PI - 1e-4
    }

    /// How deep the two boxes overlap along theta (radians); `<= 0` is apart.
    pub fn theta_overlap(&self, other: &CylAabb) -> f32 {
        if self.is_full_ring() || other.is_full_ring() {
            return TAU;
        }
        self.half_theta + other.half_theta - delta_theta(self.theta, other.theta).abs()
    }

    pub fn y_overlap(&self, other: &CylAabb) -> f32 {
        self.y_max.min(other.y_max) - self.y_min.max(other.y_min)
    }

    pub fn overlaps(&self, other: &CylAabb) -> bool {
        self.y_overlap(other) > 0.0 && self.theta_overlap(other) > 0.0
    }

    pub fn contains_theta(&self, theta: f32) -> bool {
        self.is_full_ring() || delta_theta(self.theta, theta).abs() <= self.half_theta
    }

    /// Signed theta correction that moves `self` out of `other` along the
    /// shorter way round. Zero when already apart or when `other` is a ring.
    pub fn theta_separation(&self, other: &CylAabb) -> f32 {
        let depth = self.theta_overlap(other);
        if depth <= 0.0 || self.is_full_ring() || other.is_full_ring() {
            return 0.0;
        }
        if delta_theta(other.theta, self.theta) >= 0.0 {
            depth
        } else {
            -depth
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn wrap_stays_in_range() {
        for t in [0.0, 1.0, -1.0, TAU, -TAU, 7.0, -13.0, 100.0, -1e-9, -1e-12] {
            let w = wrap_theta(t);
            assert!((0.0..TAU).contains(&w), "wrap({t}) = {w}");
        }
        assert!(close(wrap_theta(TAU + 0.25), 0.25));
        assert!(close(wrap_theta(-0.25), TAU - 0.25));
    }

    #[test]
    fn delta_takes_the_short_way_over_the_seam() {
        assert!(close(delta_theta(6.2, 0.1), TAU - 6.1));
        assert!(close(delta_theta(0.1, 6.2), 6.1 - TAU));
        assert!(close(delta_theta(1.0, 1.5), 0.5));
        assert!(close(delta_theta(1.5, 1.0), -0.5));
        assert!(close(delta_theta(0.0, PI).abs(), PI));
    }

    #[test]
    fn delta_is_antisymmetric_and_consistent() {
        for i in 0..64 {
            for j in 0..64 {
                let (a, b) = (i as f32 * 0.0977, j as f32 * 0.0977);
                let d = delta_theta(a, b);
                assert!(d.abs() <= PI + 1e-5);
                assert!(delta_theta(wrap_theta(a + d), wrap_theta(b)).abs() < 1e-3);
                if d.abs() < PI - 1e-3 {
                    assert!(close(d, -delta_theta(b, a)));
                }
            }
        }
    }

    #[test]
    fn lerp_theta_crosses_seam() {
        let mid = lerp_theta(6.2, 0.1, 0.5);
        assert!(delta_theta(mid, 6.2 + (TAU - 6.1) * 0.5).abs() < 1e-4);
    }

    #[test]
    fn frame_is_orthonormal_and_theta_moves_right() {
        for i in 0..16 {
            let t = i as f32 * 0.4;
            assert!(radial(t).dot(tangent(t)).abs() < 1e-5);
            // Camera outside looking inward: forward = -radial, right = f x up.
            let right = (-radial(t)).cross(Vec3::Y);
            assert!((right - tangent(t)).length() < 1e-5);
            let step = to_world(t + 1e-3, 0.0, 10.0) - to_world(t, 0.0, 10.0);
            assert!(step.dot(tangent(t)) > 0.0);
        }
    }

    #[test]
    fn profile_hits_knots_without_overshoot() {
        let knots = vec![(0.0, 14.0), (20.0, 9.0), (45.0, 9.0), (60.0, 26.0)];
        let p = TowerProfile::new(knots.clone());
        for (y, r) in &knots {
            assert!(close(p.radius_at(*y), *r));
        }
        for i in 0..=1200 {
            let r = p.radius_at(-10.0 + i as f32 * 0.07);
            assert!((9.0 - 1e-3..=26.0 + 1e-3).contains(&r), "overshoot {r}");
        }
        assert!(close(p.radius_at(-50.0), 14.0));
        assert!(close(p.radius_at(500.0), 26.0));
        assert!(close(p.radius_at(30.0), 9.0), "flat span must stay flat");
    }

    #[test]
    fn profile_is_continuous() {
        let p = TowerProfile::new(vec![(0.0, 8.0), (10.0, 20.0), (18.0, 12.0), (40.0, 28.0)]);
        let mut prev = p.radius_at(0.0);
        for i in 1..4000 {
            let r = p.radius_at(i as f32 * 0.01);
            assert!((r - prev).abs() < 0.06);
            prev = r;
        }
        assert!(p.slope_at(5.0) > 0.0 && p.slope_at(14.0) < 0.0);
    }

    #[test]
    fn degenerate_profiles_are_safe() {
        assert!(close(TowerProfile::new(vec![]).radius_at(5.0), 12.0));
        let p = TowerProfile::new(vec![(3.0, 10.0), (3.0, 11.0)]);
        assert!(p.radius_at(3.0).is_finite());
    }

    #[test]
    fn seam_spanning_platform_overlaps_both_sides() {
        // The brief's example: a platform from theta = 6.1 to 0.2.
        let plat = CylAabb::from_arc(6.1, 0.2, 0.0, 1.0);
        assert!(close(plat.half_theta * 2.0, TAU - 5.9));
        for t in [6.15, TAU - 0.003, 0.0, 0.05, 0.19] {
            assert!(plat.contains_theta(t), "{t} should be on the platform");
            assert!(plat.overlaps(&CylAabb::new(t, 0.02, 0.5, 1.5)));
        }
        for t in [6.0, 0.3, 3.0] {
            assert!(!plat.contains_theta(t));
            assert!(!plat.overlaps(&CylAabb::new(t, 0.02, 0.5, 1.5)));
        }
    }

    #[test]
    fn seam_separation_pushes_out_the_near_side() {
        let plat = CylAabb::from_arc(6.1, 0.2, 0.0, 1.0);
        for (t, sign) in [(0.18, 1.0), (6.12, -1.0)] {
            let mut b = CylAabb::new(t, 0.05, 0.2, 0.8);
            let push = b.theta_separation(&plat);
            assert!(push * sign > 0.0, "wrong direction at {t}: {push}");
            b.theta = wrap_theta(b.theta + push);
            assert!(b.theta_overlap(&plat).abs() < 1e-4);
        }
    }

    #[test]
    fn vertical_separation_means_no_overlap() {
        let a = CylAabb::new(1.0, 0.2, 0.0, 1.0);
        assert!(!a.overlaps(&CylAabb::new(1.0, 0.2, 1.0, 2.0)));
        assert!(a.overlaps(&CylAabb::new(1.0, 0.2, 0.99, 2.0)));
    }

    #[test]
    fn full_ring_overlaps_everywhere() {
        let ring = CylAabb::from_arc(0.0, TAU, 0.0, 1.0);
        assert!(ring.is_full_ring());
        for i in 0..32 {
            let b = CylAabb::new(i as f32 * 0.2, 0.01, 0.5, 0.7);
            assert!(ring.overlaps(&b));
            assert_eq!(b.theta_separation(&ring), 0.0);
        }
    }
}
