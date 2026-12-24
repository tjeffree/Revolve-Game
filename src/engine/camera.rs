//! Orbiting camera: sits outside the tower at `(theta, y)` and looks inward at
//! the axis, tracking a target smoothly across the 0 / 2π seam.

use crate::math::cylindrical::{delta_theta, radial, tangent, wrap_theta};
use crate::math::{approach, damp};
use glam::camera::rh::{proj, view};
use glam::{Mat4, Vec3};

#[derive(Debug, Clone, Copy)]
pub struct CameraTarget {
    pub theta: f32,
    pub y: f32,
    /// Tangential speed in m/s and vertical speed in m/s, for look-ahead.
    pub vx: f32,
    pub vy: f32,
    pub grounded: bool,
    /// Tower radius at the target.
    pub radius: f32,
}

#[derive(Debug, Clone)]
pub struct OrbitCamera {
    pub theta: f32,
    pub y: f32,
    /// Smoothed tower radius under the camera.
    pub radius: f32,
    /// Distance from the play surface to the eye.
    pub zoom: f32,
    pub fov_y: f32,
    /// Eye height above the look-at point; positive shows platform tops.
    pub pitch: f32,
    lead: f32,
    shake: f32,
    shake_time: f32,
    /// Player preference, 0..1.
    pub shake_scale: f32,
    /// Tilt of the whole view in radians, for a tower that does not stand up
    /// straight.
    pub roll: f32,
}

/// Height the camera keeps the target below centre: climbers look up.
const HEADROOM: f32 = 1.6;

impl OrbitCamera {
    pub fn new(theta: f32, y: f32, radius: f32) -> Self {
        Self {
            theta: wrap_theta(theta),
            y: y + HEADROOM,
            radius,
            zoom: 18.5,
            fov_y: 44f32.to_radians(),
            pitch: 3.4,
            lead: 0.0,
            shake: 0.0,
            shake_time: 0.0,
            shake_scale: 1.0,
            roll: 0.0,
        }
    }

    pub fn snap_to(&mut self, t: &CameraTarget) {
        self.theta = wrap_theta(t.theta);
        self.y = t.y + HEADROOM;
        self.radius = t.radius;
        self.lead = 0.0;
        self.shake = 0.0;
    }

    pub fn follow(&mut self, t: &CameraTarget, dt: f32) {
        // Horizontal look-ahead eases toward the direction of travel; it is
        // rate-limited so quick direction flips never whip the view.
        let want_lead = (t.vx * 0.26).clamp(-3.2, 3.2);
        self.lead = approach(self.lead, want_lead, 5.5 * dt);
        let goal = t.theta + self.lead / (t.radius + 1.0).max(1.0);
        let d = delta_theta(self.theta, goal);
        self.theta = wrap_theta(self.theta + d * (1.0 - (-7.5 * dt).exp()));

        // Vertical: relaxed while airborne so hops don't bob the horizon, firm
        // on landing, and always firm once the target nears the frame edge.
        let goal_y = t.y + HEADROOM + (t.vy * 0.10).clamp(-3.5, 0.8);
        let err = (goal_y - self.y).abs();
        let mut rate = if t.grounded { 6.0 } else { 2.6 };
        rate += ((err - 2.2).max(0.0) * 3.2).min(16.0);
        self.y = damp(self.y, goal_y, rate, dt);

        self.radius = damp(self.radius, t.radius, 2.5, dt);
        self.shake = (self.shake - self.shake * 7.0 * dt - 0.05 * dt).max(0.0);
        self.shake_time += dt;
    }

    pub fn add_shake(&mut self, amount: f32) {
        self.shake = (self.shake + amount).min(0.9);
    }

    /// Distance of the eye from the tower axis. Wide drums pull the camera
    /// back a little so their curvature still reads.
    pub fn axis_distance(&self) -> f32 {
        self.radius + self.zoom + (self.radius - 8.0).max(0.0) * 0.10
    }

    pub fn eye(&self) -> Vec3 {
        radial(self.theta) * self.axis_distance() + Vec3::Y * (self.y + self.pitch)
    }

    fn shake_offset(&self) -> Vec3 {
        let t = self.shake_time * 38.0;
        let s = self.shake * self.shake_scale;
        tangent(self.theta) * ((t).sin() + (t * 1.7 + 1.0).sin()) * 0.5 * s
            + Vec3::Y * ((t * 1.3 + 2.0).sin() + (t * 2.1).sin()) * 0.5 * s
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let off = self.shake_offset();
        let eye = self.eye() + off;
        // Aim at the play surface so pitch does not depend on tower radius.
        let look = radial(self.theta) * (self.radius + 1.0) + Vec3::Y * self.y + off * 0.7;
        let view = view::look_at_mat4(eye, look, Vec3::Y);
        let roll = Mat4::from_rotation_z(self.roll);
        proj::directx::perspective(self.fov_y, aspect, 0.5, 420.0) * roll * view
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::cylindrical::to_world;
    use std::f32::consts::TAU;

    fn target(theta: f32, y: f32) -> CameraTarget {
        CameraTarget {
            theta,
            y,
            vx: 0.0,
            vy: 0.0,
            grounded: true,
            radius: 12.0,
        }
    }

    #[test]
    fn follows_across_the_seam_the_short_way() {
        let mut cam = OrbitCamera::new(6.2, 0.0, 12.0);
        let mut travelled = 0.0;
        let mut prev = cam.theta;
        for _ in 0..240 {
            cam.follow(&target(0.1, 0.0), 1.0 / 120.0);
            travelled += delta_theta(prev, cam.theta).abs();
            prev = cam.theta;
        }
        assert!(delta_theta(cam.theta, 0.1).abs() < 0.01);
        assert!(travelled < 0.3, "went the long way round: {travelled}");
    }

    #[test]
    fn converges_on_target_height() {
        let mut cam = OrbitCamera::new(0.0, 0.0, 12.0);
        for _ in 0..360 {
            cam.follow(&target(0.0, 40.0), 1.0 / 120.0);
        }
        assert!((cam.y - 40.0 - HEADROOM).abs() < 0.05);
    }

    #[test]
    fn target_projects_near_centre_and_theta_is_screen_right() {
        for theta in [0.0f32, 1.0, 3.0, TAU - 0.01] {
            let cam = OrbitCamera::new(theta, 5.0, 12.0);
            let vp = cam.view_proj(16.0 / 9.0);
            let c = vp.project_point3(to_world(theta, 5.0, 13.0));
            assert!(c.x.abs() < 0.01 && c.y.abs() < 0.4, "{c:?}");
            let r = vp.project_point3(to_world(theta + 0.1, 5.0, 13.0));
            assert!(r.x > c.x + 0.02, "+theta must move right on screen");
        }
    }

    #[test]
    fn shake_decays_to_nothing() {
        let mut cam = OrbitCamera::new(0.0, 0.0, 12.0);
        cam.add_shake(5.0);
        for _ in 0..240 {
            cam.follow(&target(0.0, 0.0), 1.0 / 120.0);
        }
        assert!(cam.shake_offset().length() < 1e-3);
    }
}
