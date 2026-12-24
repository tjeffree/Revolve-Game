//! Swept box-vs-world movement on the cylinder.
//!
//! Bodies store tangential velocity in m/s; it becomes angular velocity by
//! dividing by the play radius at the body's altitude, so running speed feels
//! identical on an 8 m chimney and a 28 m drum. Motion is sub-stepped so no
//! single step moves farther than [`MAX_STEP`], which is thinner than the
//! thinnest ledge: dashes cannot tunnel.

use crate::game::platforms::surface;
use crate::math::cylindrical::{CylAabb, TowerProfile, delta_theta, wrap_theta};

/// Radial distance from the tower wall at which gameplay happens.
pub const PLAY_OFFSET: f32 = 1.25;
/// Longest distance (m) travelled between collision checks.
pub const MAX_STEP: f32 = 0.15;
/// How far below a ledge's lip a falling body still snaps up onto it.
const LEDGE_FORGIVENESS: f32 = 0.24;
const SKIN: f32 = 0.004;
/// Gap kept between a body's box and a ceiling, so hair and helmets are never
/// drawn poking into the stone.
const HEADROOM: f32 = 0.30;
/// Clipping a ceiling's corner by less than this slides the body around it.
const CORNER: f32 = 0.36;
/// Feet closer than this to a slope they were already on stay glued to it.
const SLOPE_GRIP: f32 = 0.7;

pub fn play_radius(profile: &TowerProfile, y: f32) -> f32 {
    profile.radius_at(y) + PLAY_OFFSET
}

#[derive(Debug, Clone, Copy)]
pub struct Solid {
    pub id: u32,
    pub aabb: CylAabb,
    /// Metres the top climbs from its low-theta to its high-theta end.
    /// Sloped solids are always one-way.
    pub rise: f32,
    /// Can be jumped through from below and dropped through from above.
    pub one_way: bool,
    /// Can be wall-slid and wall-jumped.
    pub climbable: bool,
    /// Motion applied to this solid during the current step.
    pub dtheta: f32,
    pub dy: f32,
    /// Conveyor speed in m/s along +theta.
    pub belt: f32,
}

impl Solid {
    fn top_at(&self, theta: f32) -> f32 {
        surface(&self.aabb, self.rise, theta)
    }
}

/// A moving box. `y` is the feet; `theta` the horizontal centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
    pub theta: f32,
    pub y: f32,
    pub half_w: f32,
    pub height: f32,
    pub vx: f32,
    pub vy: f32,
}

impl Body {
    pub fn aabb(&self, r: f32) -> CylAabb {
        CylAabb::new(self.theta, self.half_w / r, self.y, self.y + self.height)
    }

    pub fn centre_y(&self) -> f32 {
        self.y + self.height * 0.5
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Contacts {
    /// Solid being stood on.
    pub ground: Option<u32>,
    /// -1: wall on the left (lower theta), +1: wall on the right.
    pub wall: i8,
    pub ceiling: bool,
}

/// Advance `body` by `dt`, resolving against `solids`.
///
/// `standing_on` is last step's ground, whose motion carries the body.
/// `ignore` is a one-way solid the body is deliberately dropping through.
pub fn move_body(
    body: &mut Body,
    profile: &TowerProfile,
    solids: &[Solid],
    dt: f32,
    standing_on: Option<u32>,
    ignore: Option<u32>,
) -> Contacts {
    let mut out = Contacts::default();

    let mut ignore = ignore;
    // Ride the platform we were standing on.
    if let Some(s) = standing_on.and_then(|id| solids.iter().find(|s| s.id == id)) {
        let r = play_radius(profile, body.y);
        body.theta = wrap_theta(body.theta + s.dtheta + s.belt * dt / r);
        let before = body.y;
        body.y += s.dy;
        // Lifted against stone: stop there and let the lift slide past, which
        // it can because only stone is solid from below.
        if s.dy > 0.0 && s.one_way {
            let b = body.aabb(r);
            for roof in solids.iter().filter(|q| !q.one_way && !q.climbable) {
                let room = roof.aabb.y_min - HEADROOM - body.height;
                if b.theta_overlap(&roof.aabb) > 0.0 && before < roof.aabb.y_min && body.y > room {
                    body.y = room.max(before);
                    body.vy = body.vy.min(0.0);
                    out.ceiling = true;
                    ignore = Some(s.id);
                }
            }
        }
    }

    // Broad phase: anything this step could possibly touch.
    let reach = body.vy.abs() * dt + 1.0;
    let near: Vec<&Solid> = solids
        .iter()
        .filter(|s| s.aabb.y_max > body.y - reach && s.aabb.y_min < body.y + body.height + reach)
        .collect();

    let r0 = play_radius(profile, body.y);
    let start_box = body.aabb(r0);
    let (start_theta, start_feet) = (body.theta, body.y);
    let longest = body.vx.abs().max(body.vy.abs()) * dt;
    let steps = (longest / MAX_STEP).ceil().max(1.0) as u32;
    let h = dt / steps as f32;

    for _ in 0..steps {
        // --- theta ---
        let theta_before = body.theta;
        let r = play_radius(profile, body.y);
        body.theta = wrap_theta(body.theta + body.vx * h / r);
        for s in near.iter().filter(|s| !s.one_way) {
            let b = body.aabb(r);
            if !b.overlaps(&s.aabb) || b.y_overlap(&s.aabb) < 0.05 {
                continue;
            }
            let push = b.theta_separation(&s.aabb);
            if !s.climbable {
                // Almost over the lip: step up instead of scraping the side.
                if s.aabb.y_max - body.y <= LEDGE_FORGIVENESS && body.vy <= 0.0 {
                    body.y = s.aabb.y_max;
                    body.vy = 0.0;
                    out.ground = Some(s.id);
                    continue;
                }
                // Pressed up into the underside (e.g. by a lift): go down, not
                // sideways.
                let under = body.y + body.height - s.aabb.y_min;
                if under > 0.0 && under < push.abs() * r {
                    body.y -= under + SKIN;
                    body.vy = body.vy.min(0.0);
                    out.ceiling = true;
                    continue;
                }
            }
            if push != 0.0 {
                body.theta = wrap_theta(body.theta + push + push.signum() * SKIN / r);
                if body.vx * push < 0.0 {
                    body.vx = 0.0;
                }
            }
        }

        // --- y ---
        let feet_before = body.y;
        // Feet that are down follow a slope both ways, and pass onto one from
        // level ground as soon as the body's centre does.
        let here = body.aabb(play_radius(profile, body.y));
        let slope = near.iter().find(|s| {
            // Already on it: hold on until both feet are past its end.
            let (grip, on) = if standing_on == Some(s.id) {
                (SLOPE_GRIP, here.theta_overlap(&s.aabb) > 0.0)
            } else {
                (LEDGE_FORGIVENESS, s.aabb.contains_theta(body.theta))
            };
            s.rise != 0.0
                && on
                && standing_on.is_some()
                && body.vy <= 1e-3
                && ignore != Some(s.id)
                && (body.y - s.top_at(body.theta)).abs() < grip
        });
        if let Some(s) = slope {
            body.y = s.top_at(body.theta);
            body.vy = 0.0;
            out.ground = Some(s.id);
            continue;
        }
        body.y += body.vy * h;
        let b = body.aabb(play_radius(profile, body.y));
        for s in &near {
            if b.theta_overlap(&s.aabb) <= 0.0 {
                continue;
            }
            let top = s.top_at(body.theta);

            // We must be descending relative to the platform. A rider has
            // already been carried, so its velocity is in the platform's frame.
            let platform_vy = if standing_on == Some(s.id) {
                0.0
            } else {
                s.dy / dt
            };
            if body.vy <= platform_vy + 1e-3 && ignore != Some(s.id) {
                let was_above = feet_before >= s.top_at(theta_before) - SKIN
                    || start_feet >= s.top_at(start_theta) - s.dy - SKIN;
                let caught_lip = s.one_way
                    && start_box.theta_overlap(&s.aabb) <= 0.0
                    && body.y >= top - LEDGE_FORGIVENESS;
                if body.y <= top + SKIN * 0.5 && (was_above || caught_lip) {
                    body.y = top;
                    body.vy = 0.0;
                    out.ground = Some(s.id);
                    continue;
                }
            }
            if !s.one_way && body.vy > 0.0 {
                let limit = s.aabb.y_min - if s.climbable { 0.0 } else { HEADROOM };
                let was_below = feet_before + body.height <= s.aabb.y_min + SKIN;
                if body.y + body.height > limit && was_below {
                    let r = play_radius(profile, body.y);
                    let push = b.theta_separation(&s.aabb);
                    if !s.climbable && push != 0.0 && push.abs() * r < CORNER {
                        body.theta = wrap_theta(body.theta + push + push.signum() * SKIN / r);
                        continue;
                    }
                    body.y = feet_before
                        .min(limit - body.height)
                        .max(feet_before - MAX_STEP);
                    body.vy = 0.0;
                    out.ceiling = true;
                }
            }
        }
        if out.ground.is_some() && body.vx == 0.0 {
            break;
        }
    }

    // Wall probe: slightly wider than the body, ignoring feet and head skin.
    let r = play_radius(profile, body.y);
    let mut probe = body.aabb(r);
    probe.half_theta += 0.05 / r;
    probe.y_min += 0.25;
    probe.y_max -= 0.25;
    for s in near.iter().filter(|s| s.climbable) {
        if probe.overlaps(&s.aabb) {
            out.wall = if delta_theta(body.theta, s.aabb.theta) > 0.0 {
                1
            } else {
                -1
            };
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    const DT: f32 = 1.0 / 120.0;

    fn tower() -> TowerProfile {
        TowerProfile::new(vec![(0.0, 12.0)])
    }

    fn body(theta: f32, y: f32) -> Body {
        Body {
            theta: wrap_theta(theta),
            y,
            half_w: 0.36,
            height: 1.7,
            vx: 0.0,
            vy: 0.0,
        }
    }

    fn ledge(id: u32, start: f32, end: f32, top: f32) -> Solid {
        Solid {
            id,
            aabb: CylAabb::from_arc(start, end, top - 0.4, top),
            rise: 0.0,
            one_way: true,
            climbable: false,
            dtheta: 0.0,
            dy: 0.0,
            belt: 0.0,
        }
    }

    fn wall(id: u32, start: f32, end: f32) -> Solid {
        Solid {
            one_way: false,
            climbable: true,
            aabb: CylAabb::from_arc(start, end, 0.0, 10.0),
            ..ledge(id, start, end, 10.0)
        }
    }

    #[test]
    fn lands_on_a_seam_spanning_ledge_from_either_side() {
        let solids = [ledge(1, 6.1, 0.2, 5.0)];
        for theta in [6.15, TAU - 0.001, 0.0, 0.15] {
            let mut b = body(theta, 6.0);
            let mut c = Contacts::default();
            for _ in 0..120 {
                b.vy -= 40.0 * DT;
                c = move_body(&mut b, &tower(), &solids, DT, c.ground, None);
            }
            assert_eq!(c.ground, Some(1), "missed at theta {theta}");
            assert!((b.y - 5.0).abs() < 1e-4);
        }
    }

    #[test]
    fn runs_across_the_seam_without_a_hitch() {
        let solids = [ledge(1, 5.8, 0.6, 5.0)];
        let mut b = body(6.0, 5.0);
        let mut ground = Some(1);
        for _ in 0..60 {
            b.vx = 9.0;
            b.vy = -0.3;
            let before = b.theta;
            ground = move_body(&mut b, &tower(), &solids, DT, ground, None).ground;
            let moved = delta_theta(before, b.theta) * 13.25;
            assert!((moved - 9.0 * DT).abs() < 1e-3, "jumped {moved} m");
            assert_eq!(ground, Some(1));
        }
        assert!(b.theta < 1.0, "should have wrapped past zero");
    }

    #[test]
    fn dash_speed_never_tunnels_through_thin_geometry() {
        // Vertical: 60 m/s straight down at a 0.4 m ledge.
        let solids = [ledge(1, 0.5, 1.5, 5.0)];
        for i in 0..40 {
            let mut b = body(1.0, 6.0 + i as f32 * 0.05);
            let mut hit = false;
            for _ in 0..12 {
                b.vy = -60.0;
                hit |= move_body(&mut b, &tower(), &solids, DT, None, None)
                    .ground
                    .is_some();
                if hit {
                    break;
                }
            }
            assert!(hit && b.y >= 5.0 - 1e-3, "fell through from {i}");
        }
        // Horizontal: 90 m/s at a wall 0.25 m thick, straddling the seam.
        let half = 0.125 / 13.25;
        let solids = [wall(2, TAU - half, half)];
        for i in 0..40 {
            let mut b = body(-0.3 - i as f32 * 0.002, 3.0);
            for _ in 0..20 {
                b.vx = 90.0;
                move_body(&mut b, &tower(), &solids, DT, None, None);
            }
            assert!(delta_theta(0.0, b.theta) < 0.0, "dashed through at {i}");
        }
    }

    #[test]
    fn one_way_ledges_pass_from_below_and_drop_through_on_request() {
        let solids = [ledge(1, 0.5, 1.5, 5.0)];
        let mut b = body(1.0, 3.0);
        b.vy = 14.0;
        let mut top: f32 = 0.0;
        for _ in 0..200 {
            b.vy -= 40.0 * DT;
            move_body(&mut b, &tower(), &solids, DT, None, None);
            top = top.max(b.y);
        }
        assert!(top > 5.2, "blocked from below at {top}");
        assert!(
            (b.y - 5.0).abs() < 1e-3,
            "should land after passing through"
        );
        for _ in 0..30 {
            b.vy -= 40.0 * DT;
            move_body(&mut b, &tower(), &solids, DT, None, Some(1));
        }
        assert!(b.y < 4.5);
    }

    #[test]
    fn walls_stop_motion_and_report_their_side() {
        let solids = [wall(1, 1.2, 1.3)];
        let mut b = body(1.0, 2.0);
        let mut c = Contacts::default();
        for _ in 0..60 {
            b.vx = 9.0;
            c = move_body(&mut b, &tower(), &solids, DT, None, None);
        }
        assert_eq!(c.wall, 1);
        let gap = delta_theta(b.theta, 1.2) * 13.25 - 0.36;
        assert!((0.0..0.02).contains(&gap), "gap {gap}");
        let mut b = body(1.5, 2.0);
        for _ in 0..60 {
            b.vx = -9.0;
            c = move_body(&mut b, &tower(), &solids, DT, None, None);
        }
        assert_eq!(c.wall, -1);
    }

    #[test]
    fn moving_platforms_carry_riders() {
        let mut s = ledge(1, 6.0, 0.3, 5.0);
        let mut b = body(6.2, 5.0);
        let mut ground = Some(1);
        let offset = delta_theta(s.aabb.theta, b.theta);
        for i in 0..240 {
            s.dtheta = 0.004;
            s.dy = if i < 120 { 0.02 } else { -0.02 };
            s.aabb.theta = wrap_theta(s.aabb.theta + s.dtheta);
            s.aabb.y_min += s.dy;
            s.aabb.y_max += s.dy;
            b.vy -= 40.0 * DT;
            ground = move_body(&mut b, &tower(), &[s], DT, ground, None).ground;
            assert_eq!(ground, Some(1), "lost the platform at step {i}");
        }
        assert!((delta_theta(s.aabb.theta, b.theta) - offset).abs() < 1e-3);
        assert!((b.y - s.aabb.y_max).abs() < 1e-3);
    }

    #[test]
    fn rising_platform_catches_a_falling_body() {
        let mut s = ledge(1, 0.5, 1.5, 4.0);
        let mut b = body(1.0, 5.5);
        let mut ground = None;
        for _ in 0..80 {
            s.dy = 0.05; // 6 m/s upward
            s.aabb.y_min += s.dy;
            s.aabb.y_max += s.dy;
            b.vy -= 40.0 * DT;
            ground = move_body(&mut b, &tower(), &[s], DT, ground, None).ground;
        }
        assert_eq!(ground, Some(1));
    }

    fn slab(id: u32, start: f32, end: f32, top: f32) -> Solid {
        Solid {
            one_way: false,
            ..ledge(id, start, end, top)
        }
    }

    #[test]
    fn stone_blocks_the_head_with_room_to_spare() {
        for speed in [6.0, 16.0, 40.0] {
            let solids = [slab(1, 0.5, 1.5, 5.0)];
            let mut b = body(1.0, 0.5);
            b.vy = speed;
            let (mut top, mut bonked) = (0.0f32, false);
            for _ in 0..120 {
                b.vy -= 40.0 * DT;
                bonked |= move_body(&mut b, &tower(), &solids, DT, None, None).ceiling;
                top = top.max(b.y + b.height);
            }
            // The underside is at 4.6.
            assert!(
                top <= 4.6 - HEADROOM + 1e-3,
                "head reached {top} at {speed}"
            );
            assert_eq!(bonked, speed > 10.0);
        }
    }

    #[test]
    fn stone_can_be_climbed_from_the_side_and_its_corner_forgives() {
        // Jump up beside the slab while pressing into it.
        let solids = [slab(1, 1.0, 1.5, 3.0)];
        let mut b = body(1.0 - 1.2 / 13.25, 0.5);
        b.vy = 15.9;
        let mut ground = None;
        for _ in 0..80 {
            b.vx = 9.0;
            b.vy -= 40.0 * DT;
            let c = move_body(&mut b, &tower(), &solids, DT, ground, None);
            assert_eq!(c.wall, 0, "ledge sides are not wall-jump walls");
            ground = c.ground;
            if ground.is_some() {
                break;
            }
        }
        assert_eq!(ground, Some(1));
        assert_eq!(b.y, 3.0);
        // Rising with only a shoulder under the edge slips past it.
        let mut b = body(1.0 - 0.10 / 13.25, 0.0);
        b.vy = 15.0;
        let mut top = 0.0f32;
        for _ in 0..60 {
            b.vy -= 40.0 * DT;
            move_body(&mut b, &tower(), &solids, DT, None, None);
            top = top.max(b.y);
        }
        assert!(top > 2.4, "stopped dead at {top}");
    }

    #[test]
    fn a_lift_cannot_push_a_rider_through_stone() {
        let mut lift = ledge(1, 0.5, 1.5, 1.0);
        let roof = slab(2, 0.2, 1.8, 4.0);
        let mut b = body(1.0, 1.0);
        let start = b.theta;
        let mut ground = Some(1);
        for _ in 0..200 {
            lift.dy = 0.03;
            lift.aabb.y_min += lift.dy;
            lift.aabb.y_max += lift.dy;
            b.vy -= 40.0 * DT;
            ground = move_body(&mut b, &tower(), &[lift, roof], DT, ground, None).ground;
            assert!(
                b.y + b.height <= 3.6 - HEADROOM + 0.01,
                "head is in the roof"
            );
        }
        assert!(b.y < 1.5, "should have slipped through the lift");
        assert!(delta_theta(start, b.theta).abs() < 0.02, "flung sideways");
    }

    /// A ramp climbing from y = 2 at theta 1.0 to y = 5 at theta 1.6.
    fn ramp(id: u32) -> Solid {
        Solid {
            rise: 3.0,
            aabb: CylAabb::from_arc(1.0, 1.6, 1.6, 5.0),
            ..ledge(id, 1.0, 1.6, 5.0)
        }
    }

    #[test]
    fn feet_follow_a_ramp_both_ways_and_join_level_ground() {
        let solids = [ledge(1, 0.6, 1.0, 2.0), ramp(2), ledge(3, 1.6, 2.0, 5.0)];
        let mut b = body(0.8, 2.0);
        let mut ground = Some(1);
        let mut visited = vec![];
        for dir in [1.0, -1.0] {
            for _ in 0..200 {
                b.vx = 9.0 * dir;
                b.vy = -0.4;
                let before = b.y;
                ground = move_body(&mut b, &tower(), &solids, DT, ground, None).ground;
                let g = ground.expect("lost the ground");
                assert!((b.y - before).abs() < 0.08, "hopped {}", b.y - before);
                if visited.last() != Some(&g) {
                    visited.push(g);
                }
                let past = delta_theta(1.3, b.theta) * dir;
                if past > 0.45 {
                    break;
                }
            }
        }
        assert_eq!(visited, [1, 2, 3, 2, 1]);
    }

    #[test]
    fn ramps_catch_a_fall_and_let_a_jump_through_from_below() {
        let solids = [ramp(1)];
        for theta in [1.05, 1.3, 1.55] {
            let mut b = body(theta, 7.0);
            let mut ground = None;
            for _ in 0..120 {
                b.vy -= 40.0 * DT;
                ground = move_body(&mut b, &tower(), &solids, DT, ground, None).ground;
            }
            assert_eq!(ground, Some(1), "fell through at {theta}");
            let want = 2.0 + 5.0 * (theta - 1.0);
            assert!((b.y - want).abs() < 0.01, "{} is not {want}", b.y);
        }
        let mut b = body(1.3, 0.5);
        b.vy = 16.0;
        let mut top: f32 = 0.0;
        for _ in 0..60 {
            b.vy -= 40.0 * DT;
            move_body(&mut b, &tower(), &solids, DT, None, None);
            top = top.max(b.y);
        }
        assert!(top > 3.6, "blocked at {top}");
    }

    #[test]
    fn near_miss_snaps_onto_the_lip() {
        let solids = [ledge(1, 1.0, 1.5, 5.0)];
        let r = 13.25;
        let mut b = body(1.0 - 0.40 / r, 4.88);
        b.vx = 9.0;
        b.vy = -4.0;
        let c = move_body(&mut b, &tower(), &solids, DT, None, None);
        assert_eq!(c.ground, Some(1));
        assert_eq!(b.y, 5.0);
        // ...but not when clearly below it.
        let mut b = body(1.0 - 0.40 / r, 4.5);
        b.vx = 9.0;
        b.vy = -4.0;
        for _ in 0..10 {
            let c = move_body(&mut b, &tower(), &solids, DT, None, None);
            assert_eq!(c.ground, None);
        }
    }

    #[test]
    fn running_speed_is_radius_independent() {
        for radius in [8.0, 28.0] {
            let p = TowerProfile::new(vec![(0.0, radius)]);
            let mut b = body(0.0, 2.0);
            b.vx = 9.0;
            for _ in 0..60 {
                move_body(&mut b, &p, &[], DT, None, None);
            }
            let metres = b.theta * (radius + PLAY_OFFSET);
            assert!((metres - 4.5).abs() < 0.01, "{metres} m at r={radius}");
        }
    }
}
