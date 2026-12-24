//! Platforms, walls and hazards: everything in a stage that moves, collides
//! or hurts, minus the enemies.
//!
//! Oscillation is a pure function of stage time, so platforms never drift and
//! replays are exact. Only crumbling ledges carry state.

use crate::game::physics::Solid;
use crate::math::cylindrical::{CylAabb, delta_theta, wrap_theta};
use serde::Deserialize;
use std::f32::consts::TAU;

pub const CRUMBLE_DELAY: f32 = 0.60;
pub const CRUMBLE_RESPAWN: f32 = 2.6;
/// Phase platforms flicker for this long before vanishing.
pub const PHASE_WARNING: f32 = 0.55;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub enum PlatformKind {
    Static,
    /// Oscillates along theta by `amp` radians.
    Slide {
        amp: f32,
        period: f32,
        phase: f32,
    },
    /// Oscillates vertically by `amp` metres.
    Lift {
        amp: f32,
        period: f32,
        phase: f32,
    },
    /// Falls shortly after being stood on, then rebuilds.
    Crumble,
    /// Part of a rotating gear ring; `speed` in rad/s.
    Gear {
        speed: f32,
    },
    /// Conveyor; `speed` in m/s along +theta.
    Belt {
        speed: f32,
    },
    /// Solid for `duty` of each `period`.
    Phase {
        period: f32,
        duty: f32,
        offset: f32,
    },
    /// Solid pillar: blocks movement, can be wall-slid and wall-jumped.
    Wall,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Crumble {
    Intact,
    Shaking(f32),
    Gone(f32),
}

#[derive(Debug, Clone)]
pub struct Platform {
    pub kind: PlatformKind,
    /// Rest pose.
    pub home: CylAabb,
    /// Pose at the end of the current step.
    pub aabb: CylAabb,
    pub dtheta: f32,
    pub dy: f32,
    crumble: Crumble,
    /// Platforms on the critical path are visited in this order.
    pub route: Option<u32>,
}

impl Platform {
    pub fn new(kind: PlatformKind, home: CylAabb) -> Self {
        let mut p = Self {
            kind,
            home,
            aabb: home,
            dtheta: 0.0,
            dy: 0.0,
            crumble: Crumble::Intact,
            route: None,
        };
        p.aabb = p.pose(0.0);
        p
    }

    /// Where the platform is at stage time `t`.
    pub fn pose(&self, t: f32) -> CylAabb {
        let mut b = self.home;
        match self.kind {
            PlatformKind::Slide { amp, period, phase } => {
                b.theta = wrap_theta(b.theta + amp * (TAU * t / period + phase).sin());
            }
            PlatformKind::Lift { amp, period, phase } => {
                let dy = amp * (TAU * t / period + phase).sin();
                b.y_min += dy;
                b.y_max += dy;
            }
            PlatformKind::Gear { speed } => b.theta = wrap_theta(b.theta + speed * t),
            _ => {}
        }
        b
    }

    pub fn is_wall(&self) -> bool {
        self.kind == PlatformKind::Wall
    }

    /// Safe to respawn on: never moves, vanishes or hurts.
    pub fn is_stable(&self) -> bool {
        matches!(self.kind, PlatformKind::Static)
    }

    /// Fraction of the phase cycle elapsed since it last became solid, and
    /// seconds until it vanishes; `None` for non-phasing platforms.
    fn phase_state(&self, t: f32) -> Option<(bool, f32)> {
        let PlatformKind::Phase {
            period,
            duty,
            offset,
        } = self.kind
        else {
            return None;
        };
        let f = (t / period + offset).rem_euclid(1.0);
        Some((f < duty, (duty - f) * period))
    }

    pub fn is_solid(&self, t: f32) -> bool {
        !matches!(self.crumble, Crumble::Gone(_))
            && self.phase_state(t).is_none_or(|(solid, _)| solid)
    }

    /// 0..1 visibility for rendering.
    pub fn visibility(&self, t: f32) -> f32 {
        if let Crumble::Gone(left) = self.crumble {
            // Rebuild shimmer during the last moments before returning.
            return (0.35 - left).max(0.0) * 1.6;
        }
        match self.phase_state(t) {
            None => 1.0,
            Some((false, _)) => 0.10,
            Some((true, left)) if left < PHASE_WARNING => {
                let flicker = (left * 34.0).sin() * 0.5 + 0.5;
                0.45 + 0.5 * flicker
            }
            _ => 1.0,
        }
    }

    /// 0..1 progress toward collapse.
    pub fn stress(&self) -> f32 {
        match self.crumble {
            Crumble::Shaking(t) => (t / CRUMBLE_DELAY).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }

    /// Returns true on the step it collapses.
    fn step(&mut self, t: f32, dt: f32) -> bool {
        let next = self.pose(t);
        self.dtheta = delta_theta(self.aabb.theta, next.theta);
        self.dy = next.y_max - self.aabb.y_max;
        self.aabb = next;
        match &mut self.crumble {
            Crumble::Shaking(s) => {
                *s += dt;
                if *s >= CRUMBLE_DELAY {
                    self.crumble = Crumble::Gone(CRUMBLE_RESPAWN);
                    return true;
                }
            }
            Crumble::Gone(s) => {
                *s -= dt;
                if *s <= 0.0 {
                    self.crumble = Crumble::Intact;
                }
            }
            Crumble::Intact => {}
        }
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum HazardKind {
    /// Scalding jet, cycling on and off.
    Steam,
    /// Electrified rail, cycling on and off.
    Arc,
    /// Always lethal to touch.
    Spikes,
}

#[derive(Debug, Clone)]
pub struct Hazard {
    pub kind: HazardKind,
    pub aabb: CylAabb,
    pub period: f32,
    pub duty: f32,
    pub offset: f32,
}

/// Seconds of visible warning before a cycling hazard fires.
pub const HAZARD_TELEGRAPH: f32 = 0.65;

impl Hazard {
    fn cycle(&self, t: f32) -> f32 {
        (t / self.period + self.offset).rem_euclid(1.0)
    }

    pub fn is_active(&self, t: f32) -> bool {
        self.kind == HazardKind::Spikes || self.cycle(t) < self.duty
    }

    /// 0..1 ramp during the warning window before firing.
    pub fn telegraph(&self, t: f32) -> f32 {
        if self.is_active(t) {
            return 1.0;
        }
        let until = (1.0 - self.cycle(t)) * self.period;
        (1.0 - until / HAZARD_TELEGRAPH).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Anchor {
    pub theta: f32,
    pub y: f32,
}

/// All collidable geometry of a stage plus its clock.
#[derive(Debug, Clone)]
pub struct Course {
    pub platforms: Vec<Platform>,
    pub hazards: Vec<Hazard>,
    pub anchors: Vec<Anchor>,
    pub time: f32,
    solids: Vec<Solid>,
}

impl Course {
    pub fn new(platforms: Vec<Platform>, hazards: Vec<Hazard>, anchors: Vec<Anchor>) -> Self {
        let mut c = Self {
            platforms,
            hazards,
            anchors,
            time: 0.0,
            solids: Vec::new(),
        };
        c.rebuild_solids();
        c
    }

    fn rebuild_solids(&mut self) {
        self.solids.clear();
        let t = self.time;
        self.solids.extend(
            self.platforms
                .iter()
                .enumerate()
                .filter(|(_, p)| p.is_solid(t))
                .map(|(i, p)| Solid {
                    id: i as u32,
                    aabb: p.aabb,
                    one_way: !p.is_wall(),
                    dtheta: p.dtheta,
                    dy: p.dy,
                    belt: match p.kind {
                        PlatformKind::Belt { speed } => speed,
                        _ => 0.0,
                    },
                }),
        );
    }

    /// Advance every platform; returns the ones that just collapsed.
    pub fn step(&mut self, dt: f32) -> Vec<u32> {
        self.time += dt;
        let t = self.time;
        let mut fallen = Vec::new();
        for (i, p) in self.platforms.iter_mut().enumerate() {
            if p.step(t, dt) {
                fallen.push(i as u32);
            }
        }
        self.rebuild_solids();
        fallen
    }

    pub fn solids(&self) -> &[Solid] {
        &self.solids
    }

    /// Tell the course something is standing on platform `id`. Returns true
    /// when that starts a collapse.
    pub fn press(&mut self, id: u32) -> bool {
        let Some(p) = self.platforms.get_mut(id as usize) else {
            return false;
        };
        if p.kind == PlatformKind::Crumble && p.crumble == Crumble::Intact {
            p.crumble = Crumble::Shaking(0.0);
            return true;
        }
        false
    }

    pub fn hazard_hit(&self, b: &CylAabb) -> Option<&Hazard> {
        self.hazards
            .iter()
            .find(|h| h.aabb.overlaps(b) && h.is_active(self.time))
    }

    /// Critical path in climbing order. Each entry is a set of equivalent
    /// platforms (every segment of a gear ring counts as one step).
    pub fn route(&self) -> Vec<Vec<u32>> {
        let mut steps: Vec<Vec<u32>> = Vec::new();
        for (i, p) in self.platforms.iter().enumerate() {
            if let Some(o) = p.route {
                let o = o as usize;
                if steps.len() <= o {
                    steps.resize_with(o + 1, Vec::new);
                }
                steps[o].push(i as u32);
            }
        }
        steps.retain(|s| !s.is_empty());
        steps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 120.0;

    fn course(kind: PlatformKind) -> Course {
        let home = CylAabb::from_arc(6.1, 0.2, 4.6, 5.0);
        Course::new(vec![Platform::new(kind, home)], vec![], vec![])
    }

    #[test]
    fn slide_is_continuous_and_periodic_across_the_seam() {
        let mut c = course(PlatformKind::Slide {
            amp: 0.5,
            period: 3.0,
            phase: 0.0,
        });
        let start = c.platforms[0].aabb.theta;
        let mut travelled: f32 = 0.0;
        for _ in 0..360 {
            c.step(DT);
            let p = &c.platforms[0];
            assert!(p.dtheta.abs() < 0.02, "teleported by {}", p.dtheta);
            travelled += p.dtheta;
        }
        assert!(travelled.abs() < 1e-3);
        assert!(delta_theta(start, c.platforms[0].aabb.theta).abs() < 1e-3);
    }

    #[test]
    fn lift_reports_exact_vertical_motion() {
        let mut c = course(PlatformKind::Lift {
            amp: 2.0,
            period: 4.0,
            phase: 0.0,
        });
        let mut y = c.platforms[0].aabb.y_max;
        for _ in 0..500 {
            c.step(DT);
            y += c.platforms[0].dy;
            assert!((y - c.platforms[0].aabb.y_max).abs() < 1e-3);
        }
    }

    #[test]
    fn crumble_collapses_and_returns() {
        let mut c = course(PlatformKind::Crumble);
        assert!(c.press(0) && !c.press(0), "only the first press starts it");
        let mut fell_at = None;
        for i in 0..600 {
            if !c.step(DT).is_empty() {
                fell_at = Some(i as f32 * DT);
                assert!(c.solids().is_empty());
            }
        }
        assert!((fell_at.unwrap() - CRUMBLE_DELAY).abs() < 0.02);
        assert_eq!(c.solids().len(), 1, "should have rebuilt");
    }

    #[test]
    fn phase_duty_cycle() {
        let mut c = course(PlatformKind::Phase {
            period: 2.0,
            duty: 0.6,
            offset: 0.0,
        });
        let solid = (0..2400)
            .filter(|_| {
                c.step(DT);
                !c.solids().is_empty()
            })
            .count();
        assert!((solid as f32 / 2400.0 - 0.6).abs() < 0.02);
    }

    #[test]
    fn hazards_telegraph_before_firing() {
        let h = Hazard {
            kind: HazardKind::Steam,
            aabb: CylAabb::from_arc(0.0, 0.3, 0.0, 3.0),
            period: 3.0,
            duty: 0.4,
            offset: 0.0,
        };
        assert!(h.is_active(0.1) && !h.is_active(1.5));
        assert_eq!(h.telegraph(1.5), 0.0);
        assert!(h.telegraph(2.9) > 0.8);
    }
}
