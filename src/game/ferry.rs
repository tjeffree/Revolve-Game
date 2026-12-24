//! The chain ferry: how the hunter leaps for the chain, is hauled away along
//! it, and comes in to land at the far end. This is only a performance; the
//! climb stands still while it plays.

use crate::game::hero::{self, HeroPose};
use crate::game::physics::PLAY_OFFSET;
use crate::math::cylindrical::{CylPos, delta_theta};
use crate::math::{lerp, smoothstep};
use std::f32::consts::PI;

/// Seconds spent crouching, then in the air on the way up to the chain.
const CROUCH: f32 = 0.16;
const LEAP: f32 = 0.34;
/// Dangling, before the winch takes up the slack.
const HANG: f32 = 0.28;
/// How the winch pulls, in chain lengths per second: acceleration, top speed.
const HAUL: (f32, f32) = (1.2, 0.95);
/// When to start fading out; the ride goes on meanwhile.
pub const AWAY: f32 = 2.4;

/// Seconds spent gliding in, swinging to a stop, and dropping to the floor.
const GLIDE: f32 = 1.6;
const SETTLE: f32 = 0.18;
const DROP: f32 = 0.26;
/// Where along the chain an arrival comes into view.
const FAR: f32 = 0.95;

/// From the chain down to the hand, by way of the pulley's strap.
pub const STRAP: f32 = 0.34;
/// The chain is drawn this many lengths out, well past the edge of the view.
pub const CHAIN_END: f32 = 1.9;

/// Things worth hearing or throwing sparks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beat {
    Leap,
    Grab,
    Haul,
    /// The pulley ran over another few links.
    Link,
    Release,
    Land,
}

/// Along the chain from the post at `dock` (bearing and floor): out over the
/// drop, sagging a little, then up and away. 0 is at the post.
pub fn chain(dock: (f32, f32), k: f32) -> CylPos {
    CylPos::new(
        dock.0 - 0.32 * k,
        dock.1 + 3.3 - 1.8 * k + 6.0 * k * k,
        1.9 + 12.0 * k,
    )
}

#[derive(Debug, Clone)]
pub struct Ride {
    pub t: f32,
    pub inbound: bool,
    pub dock: (f32, f32),
    /// Where the hunter stands before leaving, or after landing.
    stand: CylPos,
    /// Tower radius at the dock.
    radius: f32,
}

/// The hunter at one moment of a ride.
#[derive(Debug, Clone)]
pub struct Rider {
    /// The soles of their boots.
    pub feet: CylPos,
    /// How far along the chain the pulley is, and how far they drag it down.
    pub k: f32,
    pub dip: f32,
    pub holding: bool,
    pub facing: f32,
    pub pose: HeroPose,
}

impl Ride {
    /// Away from `dock`, starting from where the hunter stands.
    pub fn out(dock: (f32, f32), stand: (f32, f32), radius: f32) -> Self {
        Self {
            t: 0.0,
            inbound: false,
            dock,
            stand: CylPos::new(stand.0, stand.1, PLAY_OFFSET),
            radius,
        }
    }

    /// In to `dock`, ending where the hunter stands.
    pub fn home(dock: (f32, f32), stand: (f32, f32), radius: f32) -> Self {
        Self {
            inbound: true,
            ..Self::out(dock, stand, radius)
        }
    }

    /// Out of the way: fading for a departure, on the floor for an arrival.
    pub fn is_over(&self) -> bool {
        self.t
            >= if self.inbound {
                GLIDE + SETTLE + DROP
            } else {
                AWAY
            }
    }

    /// Position along the chain, and speed along it, at time `t`.
    fn along(&self, t: f32) -> (f32, f32) {
        if self.inbound {
            let left = (1.0 - t / GLIDE).max(0.0);
            return (FAR * left * left, 2.0 * FAR * left / GLIDE);
        }
        let s = (t - CROUCH - LEAP - HANG).max(0.0);
        let (pull, top) = HAUL;
        let full = top / pull;
        if s < full {
            (0.5 * pull * s * s, pull * s)
        } else {
            (top * (s - full * 0.5), top)
        }
    }

    /// Advance, reporting what happened on the way.
    pub fn step(&mut self, dt: f32) -> Vec<Beat> {
        let (from, to) = (self.t, self.t + dt);
        self.t = to;
        let marks: &[(f32, Beat)] = if self.inbound {
            &[
                (GLIDE + SETTLE, Beat::Release),
                (GLIDE + SETTLE + DROP, Beat::Land),
            ]
        } else {
            &[
                (CROUCH, Beat::Leap),
                (CROUCH + LEAP, Beat::Grab),
                (CROUCH + LEAP + HANG, Beat::Haul),
            ]
        };
        let mut out: Vec<Beat> = marks
            .iter()
            .filter(|m| from < m.0 && m.0 <= to)
            .map(|m| m.1)
            .collect();
        let links = |t: f32| (self.along(t).0 * 14.0).floor();
        if links(from) != links(to) {
            out.push(Beat::Link);
        }
        out
    }

    /// Hanging from the chain at `k`: where that puts the boots.
    fn hang(&self, k: f32, dip: f32, facing: f32, pose: &HeroPose) -> CylPos {
        let hold = chain(self.dock, k);
        let (x, y) = hero::grip(pose);
        let around = facing * x * hero::PIXEL / (self.radius + hold.r_offset);
        CylPos::new(
            hold.theta - around,
            hold.y - dip - STRAP - y * hero::PIXEL,
            hold.r_offset,
        )
    }

    pub fn rider(&self) -> Rider {
        let t = self.t;
        let (k, speed) = self.along(t);
        let facing = if self.inbound { 1.0 } else { -1.0 };
        let hanging = |trail: f32, kick: f32| HeroPose {
            airborne: true,
            swinging: true,
            trail: Some(trail),
            sway: (14.0 * trail.max(0.0) + 12.0 * kick, 0.0),
            ..Default::default()
        };
        let mut r = Rider {
            feet: self.stand,
            k,
            dip: 0.0,
            holding: false,
            facing,
            pose: HeroPose::default(),
        };
        if self.inbound {
            // Streaming behind, then swinging forward as the pulley slows.
            let u = (t / GLIDE).min(1.0);
            let stop = smoothstep(0.55, 0.9, u) * (1.0 - smoothstep(GLIDE, GLIDE + SETTLE, t));
            let pose = hanging(1.0 - u - 0.45 * stop, 0.5 * stop + 0.06 * (t * 8.0).sin());
            let dip = 0.14 * (1.0 - smoothstep(GLIDE, GLIDE + SETTLE, t));
            let at = self.hang(k, dip, facing, &pose);
            if t < GLIDE + SETTLE {
                (r.feet, r.dip, r.holding, r.pose) = (at, dip, true, pose);
                return r;
            }
            let u = ((t - GLIDE - SETTLE) / DROP).min(1.0);
            r.feet = at.lerp(&self.stand, u);
            r.feet.y = lerp(at.y, self.stand.y, u * u);
            r.pose.airborne = u < 1.0;
            r.pose.vy = -2.0 * u * (at.y - self.stand.y) / DROP;
            r.pose.sway = (2.0, -r.pose.vy);
            return r;
        }
        if t < CROUCH {
            // Down, and up onto the toes.
            r.pose.squash = 0.9 * (PI * t / CROUCH).sin();
            return r;
        }
        let first = hanging(0.0, 0.5);
        if t < CROUCH + LEAP {
            let u = (t - CROUCH) / LEAP;
            let to = self.hang(0.0, 0.0, facing, &first);
            // Up quickly, slowing as they reach for it.
            let rise = to.y - self.stand.y;
            r.feet = self.stand.lerp(&to, smoothstep(0.0, 1.0, u));
            r.feet.y = self.stand.y + rise * (1.6 * u - 0.6 * u * u);
            r.pose.airborne = true;
            r.pose.squash = -0.6 * (1.0 - u);
            // Reaching for it well before it is there.
            r.pose.swinging = u > 0.35;
            r.pose.vy = rise * (1.6 - 1.2 * u) / LEAP;
            r.pose.sway = (3.0, -r.pose.vy);
            return r;
        }
        // The chain gives under the weight and takes a while to forget it.
        let s = t - CROUCH - LEAP;
        let bounce = 0.30 * (-3.6 * s).exp() * (12.0 * s).sin();
        r.dip = 0.14 * (1.0 - (-9.0 * s).exp()) + bounce;
        let trail = speed / HAUL.1;
        let kick = 0.5 * (-1.9 * s).exp() * (7.5 * s).cos() + 0.07 * trail * (t * 9.0).sin();
        r.pose = hanging(trail, kick);
        r.holding = true;
        r.feet = self.hang(k, r.dip, facing, &r.pose);
        r
    }

    /// What the camera should look at, and how far back it should stand:
    /// partway from where the hunter stands to where they have got to.
    pub fn view(&self) -> (f32, f32, f32) {
        let r = self.rider();
        let away = delta_theta(self.stand.theta, r.feet.theta);
        (
            self.stand.theta + away * 0.7,
            lerp(self.stand.y, r.feet.y, 0.5 * r.k.min(1.0)),
            18.5 + 7.0 * r.k.min(1.0),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::cylindrical::TowerProfile;

    const DT: f32 = 1.0 / 120.0;
    const DOCK: (f32, f32) = (0.1, 12.0);
    const STAND: (f32, f32) = (0.16, 12.0);

    fn rides() -> [Ride; 2] {
        [Ride::out(DOCK, STAND, 15.0), Ride::home(DOCK, STAND, 15.0)]
    }

    #[test]
    fn the_ride_starts_and_ends_on_the_hunters_own_feet() {
        let spot = |r: &Ride| {
            let f = r.rider().feet;
            delta_theta(f.theta, STAND.0).abs() * 16.0 + (f.y - STAND.1).abs()
        };
        let [out, mut home] = rides();
        assert!(spot(&out) < 1e-3);
        let mut beats = Vec::new();
        while !home.is_over() {
            beats.extend(home.step(DT));
        }
        assert!(spot(&home) < 0.02, "landed {} m away", spot(&home));
        assert_eq!(home.rider().feet.r_offset, PLAY_OFFSET);
        beats.retain(|b| *b != Beat::Link);
        assert_eq!(beats, [Beat::Release, Beat::Land]);
    }

    #[test]
    fn nothing_jumps_and_the_hand_stays_on_the_chain() {
        let profile = TowerProfile::new(vec![(0.0, 15.0), (60.0, 15.0)]);
        for mut ride in rides() {
            let mut last = ride.rider().feet.world(&profile);
            let (mut beats, mut fastest) = (Vec::new(), 0.0f32);
            // Departures carry on through the fade.
            while ride.t < AWAY + 0.4 && !(ride.inbound && ride.is_over()) {
                beats.extend(ride.step(DT));
                let r = ride.rider();
                let at = r.feet.world(&profile);
                fastest = fastest.max(at.distance(last) / DT);
                last = at;
                assert!(r.feet.y > STAND.1 - 0.01, "through the floor at {}", ride.t);
                if r.holding {
                    let hold = chain(DOCK, r.k);
                    let (gx, gy) = hero::grip(&r.pose);
                    let hand = r.feet.y + gy * hero::PIXEL + STRAP + r.dip;
                    let x = delta_theta(r.feet.theta, hold.theta) * (15.0 + hold.r_offset);
                    assert!((hand - hold.y).abs() < 1e-3);
                    assert!((x - r.facing * gx * hero::PIXEL).abs() < 1e-3);
                    assert!(r.k < CHAIN_END, "ran off the end of the chain");
                }
            }
            assert!(fastest < 26.0, "{fastest} m/s is a jump cut");
            assert!(beats.iter().filter(|b| **b == Beat::Link).count() > 8);
        }
    }
}
