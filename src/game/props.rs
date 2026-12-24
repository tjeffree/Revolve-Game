//! Architecture that reacts instead of simply holding you up: bells, stained
//! glass, crypt doors, chains, steam, pylons, cracked facades and hinge pins.
//!
//! Props live in the [`Course`](crate::game::platforms::Course), so the bot
//! that proves a stage can be climbed sees them exactly as the player does.

use crate::math::cylindrical::{CylAabb, delta_theta, wrap_theta};

/// How fast a bell's ring sweeps round the tower, in radians per second.
pub const WAVE_SPEED: f32 = 3.4;
/// Metres above and below a bell that its ring reaches.
pub const WAVE_HEIGHT: f32 = 17.0;
/// Seconds before a struck prop can be struck again.
const REARM: f32 = 0.35;
/// Seconds a shattered facade takes to knit itself back together.
pub const FACADE_REBUILD: f32 = 7.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PropKind {
    /// Rings when struck. The wave stills machinery and firms up phase ledges.
    Bell { arc: f32, freeze: f32 },
    /// Dash in, burst out of the window at index `exit` with speed kept.
    Window { exit: usize, boost: f32 },
    /// Walk in here, out there.
    Door { exit: (f32, f32) },
    /// Dash through or strike it to get every air move back.
    Pylon,
    /// Hanging chain, `len` metres long from `y` down: jump off it in mid-air.
    Chain { len: f32 },
    /// A column of rising steam `half` metres either side of centre and `h`
    /// tall. With louvres (`period` > 0) it is bent sideways half the time.
    Plume {
        half: f32,
        h: f32,
        lean: f32,
        period: f32,
    },
    /// Cracked masonry; shattering it frees the linked rubble to climb.
    Facade { half: f32, h: f32 },
    /// Holds the linked drawbridge up until it has been struck `hp` times.
    Pin { hp: u8 },
    /// Repairs one plate of hull.
    Ember,
    /// A great keyhole in the wall: the gap ahead wants the tower turned.
    /// `push` is the way to push the tower: toward +theta or -theta.
    Keyway { push: f32 },
}

#[derive(Debug, Clone)]
pub struct Prop {
    pub kind: PropKind,
    pub theta: f32,
    pub y: f32,
    /// Platforms this prop acts on.
    pub links: Vec<u32>,
    /// Seconds since it was last struck, used or passed.
    pub since: f32,
    /// Spent: an ember taken, a pin sheared, a facade in pieces.
    pub used: bool,
    hits: u8,
    /// Chains and bells swing: angle in radians and its rate.
    pub sway: f32,
    sway_v: f32,
}

/// What a blow did to a prop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Struck {
    Bell,
    Pylon,
    Chain,
    Shattered,
    PinHit,
    PinSheared,
}

/// A golden ring spreading both ways round the tower from a bell.
#[derive(Debug, Clone, Copy)]
pub struct Wave {
    pub theta: f32,
    pub y: f32,
    pub age: f32,
    /// Half of the arc it covers before dying.
    pub reach: f32,
    pub freeze: f32,
}

impl Wave {
    /// Radians the front has travelled either way.
    pub fn front(&self) -> f32 {
        (self.age * WAVE_SPEED).min(self.reach)
    }

    pub fn is_spent(&self) -> bool {
        self.age * WAVE_SPEED > self.reach
    }
}

impl Prop {
    pub fn new(kind: PropKind, theta: f32, y: f32) -> Self {
        Self {
            kind,
            theta: wrap_theta(theta),
            y,
            links: Vec::new(),
            since: 100.0,
            used: false,
            hits: 0,
            sway: 0.0,
            sway_v: 0.0,
        }
    }

    pub fn linked(mut self, links: Vec<u32>) -> Self {
        self.links = links;
        self
    }

    /// Area that a blade, bolt or body has to touch. `r` is the play radius.
    pub fn area(&self, r: f32) -> CylAabb {
        // Half width, and extent below and above `y`, in metres.
        let (w, lo, hi) = match self.kind {
            PropKind::Bell { .. } => (0.85, 0.9, 0.9),
            PropKind::Window { .. } => (1.15, 1.6, 1.6),
            PropKind::Door { .. } => (0.75, 0.1, 2.2),
            PropKind::Pylon => (0.55, 0.55, 0.55),
            PropKind::Chain { len } => (0.42, len, 0.0),
            PropKind::Plume { half, h, .. } => (half, 0.0, h),
            PropKind::Facade { half, h } => (half, 0.0, h),
            PropKind::Pin { .. } => (0.45, 0.45, 0.45),
            PropKind::Ember => (0.45, 0.45, 0.45),
            PropKind::Keyway { .. } => (1.0, 1.0, 1.0),
        };
        CylAabb::new(self.theta, w / r, self.y - lo, self.y + hi)
    }

    /// Give it a push; positive swings toward +theta.
    pub fn push(&mut self, amount: f32) {
        self.sway_v += amount;
    }

    /// Velocity a plume gives to a body inside it at stage time `t`.
    pub fn draught(&self, t: f32) -> Option<(f32, f32)> {
        let PropKind::Plume { lean, .. } = self.kind else {
            return None;
        };
        Some(if self.is_deflected(t) {
            (lean, 9.0)
        } else {
            (0.0, 13.5)
        })
    }

    /// Whether a plume's louvres are shut, bending it sideways.
    pub fn is_deflected(&self, t: f32) -> bool {
        match self.kind {
            PropKind::Plume { period, .. } if period > 0.0 => (t / period).rem_euclid(1.0) > 0.62,
            _ => false,
        }
    }

    pub(crate) fn step(&mut self, dt: f32) {
        self.since += dt;
        // A lightly damped pendulum, for chains and bells.
        self.sway_v += (-self.sway * 14.0 - self.sway_v * 1.1) * dt;
        self.sway = (self.sway + self.sway_v * dt).clamp(-0.8, 0.8);
        if matches!(self.kind, PropKind::Facade { .. }) && self.since > FACADE_REBUILD {
            self.used = false;
        }
    }

    /// React to a blow travelling toward `dir`.
    pub(crate) fn strike(&mut self, dir: f32) -> Option<Struck> {
        if self.used || self.since < REARM {
            return None;
        }
        let out = match self.kind {
            PropKind::Bell { .. } => {
                self.push(dir * 3.4);
                Struck::Bell
            }
            PropKind::Pylon => Struck::Pylon,
            PropKind::Chain { .. } => {
                self.push(dir * 2.2);
                Struck::Chain
            }
            PropKind::Facade { .. } => {
                self.used = true;
                Struck::Shattered
            }
            PropKind::Pin { hp } => {
                self.hits += 1;
                self.used = self.hits >= hp.max(1);
                if self.used {
                    Struck::PinSheared
                } else {
                    Struck::PinHit
                }
            }
            _ => return None,
        };
        self.since = 0.0;
        Some(out)
    }

    /// Angle of the wave front as it passes this prop, if it does this step.
    pub(crate) fn feel(&mut self, w: &Wave, before: f32) {
        let d = delta_theta(w.theta, self.theta);
        let hit = d.abs() > before && d.abs() <= w.front() && (self.y - w.y).abs() < WAVE_HEIGHT;
        if hit && matches!(self.kind, PropKind::Chain { .. }) {
            self.push(d.signum() * 2.6);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_need_their_blows_and_facades_grow_back() {
        let mut pin = Prop::new(PropKind::Pin { hp: 2 }, 1.0, 5.0);
        assert_eq!(pin.strike(1.0), Some(Struck::PinHit));
        assert_eq!(pin.strike(1.0), None, "one swing is one blow");
        pin.step(REARM + 0.01);
        assert_eq!(pin.strike(1.0), Some(Struck::PinSheared));
        pin.step(1.0);
        assert_eq!(pin.strike(1.0), None, "already sheared");

        let mut wall = Prop::new(PropKind::Facade { half: 2.0, h: 6.0 }, 1.0, 5.0);
        assert_eq!(wall.strike(1.0), Some(Struck::Shattered));
        assert!(wall.used);
        wall.step(FACADE_REBUILD + 0.1);
        assert!(!wall.used);
    }

    #[test]
    fn chains_swing_and_settle() {
        let mut c = Prop::new(PropKind::Chain { len: 5.0 }, 1.0, 9.0);
        c.push(3.0);
        let mut widest: f32 = 0.0;
        for _ in 0..1200 {
            c.step(1.0 / 120.0);
            widest = widest.max(c.sway.abs());
        }
        assert!(widest > 0.4, "barely moved: {widest}");
        assert!(c.sway.abs() < 0.02, "never settled: {}", c.sway);
    }

    #[test]
    fn louvres_bend_the_steam_and_open_again() {
        let p = Prop::new(
            PropKind::Plume {
                half: 1.0,
                h: 8.0,
                lean: 7.0,
                period: 4.0,
            },
            1.0,
            0.0,
        );
        assert_eq!(p.draught(0.5), Some((0.0, 13.5)));
        assert_eq!(p.draught(3.5).unwrap().0, 7.0);
        assert!(!p.is_deflected(4.5));
    }
}
