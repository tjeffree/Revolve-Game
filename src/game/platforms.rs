//! Platforms, walls and hazards: everything in a stage that moves, collides
//! or hurts, minus the enemies.
//!
//! Oscillation is a pure function of a platform's own clock, so nothing ever
//! drifts and replays are exact. A bell's ring can stop that clock for a
//! while. Only things that break, tip or burst carry state.

use crate::game::physics::{Body, Solid};
use crate::game::player::MoveEvent;
use crate::game::props::{Prop, PropKind, Struck, WAVE_HEIGHT, Wave};
use crate::math::cylindrical::{CylAabb, delta_theta, wrap_theta};
use crate::math::{approach, smoothstep};
use serde::Deserialize;
use std::f32::consts::TAU;

pub const CRUMBLE_DELAY: f32 = 0.60;
pub const CRUMBLE_RESPAWN: f32 = 2.6;
/// Phase platforms flicker for this long before vanishing.
pub const PHASE_WARNING: f32 = 0.55;
/// Seconds a telescoping brick takes to slide out or back.
const PISTON_TRAVEL: f32 = 0.28;
/// Far enough out of the wall to be stood on.
const PISTON_FIRM: f32 = 0.55;
/// Metres a sheared gargoyle falls before it is lost.
const FALL_DEPTH: f32 = 14.0;
const FALL_ACCEL: f32 = 17.0;
const FALL_SPEED: f32 = 13.0;
/// Seconds that rubble from a facade can be stood on.
const SHARD_LIFE: f32 = 3.4;
/// Landing on a sprung beam faster than this trips its counterweight.
pub const FLING_IMPACT: f32 = 13.0;
/// Upward speed of the resulting throw.
pub const FLING_SPEED: f32 = 21.5;
/// Harder than any ordinary jump lands: a slam, or a drop of five metres.
const SLAB_IMPACT: f32 = 23.0;
/// Seconds a slammed piston stays out.
const PISTON_FORCED: f32 = 2.4;
/// A ledge left out of place by a turn waits this long, then drifts back at
/// this many radians per second.
const SETTLE_AFTER: f32 = 4.0;
const SETTLE_SPEED: f32 = 0.16;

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
    /// Masonry that slides out of the wall for `duty` of each `period`.
    Piston {
        period: f32,
        duty: f32,
        offset: f32,
    },
    /// Carried round an ellipse: gear teeth, slag buckets.
    Orbit {
        /// Horizontal radius in radians, vertical in metres.
        rx: f32,
        ry: f32,
        period: f32,
        phase: f32,
    },
    /// Cracked gargoyle: trembles, shears off, and can be ridden down.
    Fall,
    /// Beam on an axle. Each end dips by up to `max` metres; a sprung one
    /// throws whoever lands hard on it.
    Tilt {
        max: f32,
        sprung: bool,
    },
    /// Boiler hatch: bursts after bearing weight for `charge` seconds.
    Hatch {
        launch: (f32, f32),
        charge: f32,
    },
    /// Drawbridge, folded away until its pin is sheared.
    Bridge,
    /// Rubble, which exists only while falling out of a broken facade.
    Shard {
        delay: f32,
        speed: f32,
    },
    /// Cracked floor that a heavy landing goes straight through.
    Slab,
}

/// What a platform is made to look like, where its kind does not say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Look {
    #[default]
    Plain,
    /// A hunched stone beast; the player stands on its shoulders.
    Gargoyle,
    /// Open-traceried flying buttress.
    Buttress,
    /// Slag bucket on a chain.
    Bucket,
    /// Tooth of a great wheel.
    Tooth,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Rest,
    Shaking(f32),
    Waiting(f32),
    Falling(f32),
    Gone(f32),
}

#[derive(Debug, Clone)]
pub struct Platform {
    pub kind: PlatformKind,
    pub look: Look,
    /// Rest pose. For a slope this is the box around the whole of it.
    pub home: CylAabb,
    /// Pose at the end of the current step.
    pub aabb: CylAabb,
    pub dtheta: f32,
    pub dy: f32,
    /// Metres the surface climbs from its low-theta to its high-theta end.
    slope: f32,
    /// Extra running speed (m/s) when sliding down it.
    pub slide: f32,
    /// Carried round the tower by a drum ring, in rad/s.
    pub spin: f32,
    /// Metres the masonry stands proud of (or back from) the usual edge.
    pub jut: f32,
    /// Platforms on the critical path are visited in this order.
    pub route: Option<u32>,
    /// Stone: blocks from below. Everything else can be jumped up through and
    /// is drawn as an open grate.
    pub solid: bool,
    /// Part of a floor that runs all the way round the tower.
    pub terrace: bool,
    state: State,
    /// Seconds its own clock has been held back by bells.
    lag: f32,
    /// Seconds a bell will go on holding it.
    pub still: f32,
    /// Vertical displacement of anything that has come loose.
    shift: f32,
    fall_v: f32,
    /// -1..1: which end of a beam is up, and how fast that is changing.
    tilt: f32,
    tilt_v: f32,
    /// Where on a beam someone is standing, -1..1.
    load: Option<f32>,
    /// Counts down to a throw.
    fuse: f32,
    /// 0..1 pressure under a hatch.
    pub charge: f32,
    pressed: bool,
    /// Seconds since a hatch last burst.
    pub since_burst: f32,
    /// Throws a rider this step, at this velocity.
    pub fire: Option<(f32, f32)>,
    /// 0 folded, 1 across.
    pub down: f32,
    dropping: bool,
    /// Seconds a shaken piston is held out.
    forced: f32,
    /// Radians it has been held back while the tower turned behind it.
    pub turned: f32,
    /// Seconds since anyone stood on it.
    idle: f32,
}

impl Platform {
    pub fn new(kind: PlatformKind, home: CylAabb) -> Self {
        let mut p = Self {
            kind,
            look: Look::Plain,
            home,
            aabb: home,
            dtheta: 0.0,
            dy: 0.0,
            slope: 0.0,
            slide: 0.0,
            spin: 0.0,
            jut: 0.0,
            route: None,
            solid: kind == PlatformKind::Wall,
            terrace: false,
            state: State::Rest,
            lag: 0.0,
            still: 0.0,
            shift: 0.0,
            fall_v: 0.0,
            tilt: 0.0,
            tilt_v: 0.0,
            load: None,
            fuse: 0.0,
            charge: 0.0,
            pressed: false,
            since_burst: 100.0,
            fire: None,
            down: 0.0,
            dropping: false,
            forced: 0.0,
            turned: 0.0,
            idle: 0.0,
        };
        p.aabb = p.pose(0.0);
        p
    }

    /// A ramp whose surface runs from `a` to `b`, each `(theta, y)`, the short
    /// way round. `thick` is its vertical thickness.
    pub fn ramp(a: (f32, f32), b: (f32, f32), thick: f32, slide: f32) -> Self {
        let d = delta_theta(a.0, b.0);
        let home = CylAabb::new(
            a.0 + d * 0.5,
            d.abs() * 0.5,
            a.1.min(b.1) - thick,
            a.1.max(b.1),
        );
        let mut p = Self::new(PlatformKind::Static, home);
        p.slope = (b.1 - a.1) * d.signum();
        p.slide = slide;
        p.look = Look::Buttress;
        p
    }

    pub fn looking(mut self, look: Look) -> Self {
        self.look = look;
        self
    }

    pub fn spinning(mut self, spin: f32) -> Self {
        self.spin = spin;
        self
    }

    /// Where the platform is at time `t` on its own clock.
    pub fn pose(&self, t: f32) -> CylAabb {
        let mut b = self.home;
        let mut lift = self.shift;
        b.theta += self.spin * t + self.turned;
        match self.kind {
            PlatformKind::Slide { amp, period, phase } => {
                b.theta += amp * (TAU * t / period + phase).sin();
            }
            PlatformKind::Lift { amp, period, phase } => {
                lift += amp * (TAU * t / period + phase).sin();
            }
            PlatformKind::Gear { speed } => b.theta += speed * t,
            PlatformKind::Orbit {
                rx,
                ry,
                period,
                phase,
            } => {
                let a = TAU * t / period + phase;
                b.theta += rx * a.cos();
                lift += ry * a.sin();
            }
            PlatformKind::Tilt { max, .. } => {
                b.y_max += max * self.tilt.abs();
                b.y_min -= max * self.tilt.abs();
            }
            _ => {}
        }
        b.theta = wrap_theta(b.theta);
        b.y_min += lift;
        b.y_max += lift;
        b
    }

    /// Metres the surface climbs, right now, from one end to the other.
    pub fn rise(&self) -> f32 {
        match self.kind {
            PlatformKind::Tilt { max, .. } => 2.0 * max * self.tilt,
            _ => self.slope,
        }
    }

    /// Height of the surface at `theta`, clamped to its ends.
    pub fn surface(&self, theta: f32) -> f32 {
        surface(&self.aabb, self.rise(), theta)
    }

    /// Vertical thickness, whatever its slope.
    pub fn thickness(&self) -> f32 {
        self.home.y_max - self.home.y_min - self.slope.abs()
    }

    pub fn is_wall(&self) -> bool {
        self.kind == PlatformKind::Wall
    }

    /// Goes right round the tower, so it may meet the player anywhere.
    pub fn turns(&self) -> bool {
        self.spin != 0.0 || matches!(self.kind, PlatformKind::Gear { .. })
    }

    /// Safe to respawn on: never moves, vanishes or hurts.
    pub fn is_stable(&self) -> bool {
        self.kind == PlatformKind::Static && self.spin == 0.0
    }

    /// Whether it is solid in its cycle, and seconds until it vanishes;
    /// `None` for non-phasing platforms.
    fn phase_state(&self, t: f32) -> Option<(bool, f32)> {
        let PlatformKind::Phase {
            period,
            duty,
            offset,
        } = self.kind
        else {
            return None;
        };
        // A bell's ring makes ward-light firm for as long as it lasts.
        if self.still > 0.0 {
            return Some((true, self.still + PHASE_WARNING));
        }
        let f = ((t - self.lag) / period + offset).rem_euclid(1.0);
        Some((f < duty, (duty - f) * period))
    }

    /// 0..1: how far out of the wall a telescoping brick stands. Always 1 for
    /// everything else.
    pub fn extension(&self, t: f32) -> f32 {
        let PlatformKind::Piston {
            period,
            duty,
            offset,
        } = self.kind
        else {
            return 1.0;
        };
        let f = ((t - self.lag) / period + offset).rem_euclid(1.0) * period;
        let out = (f / PISTON_TRAVEL).min((duty * period - f) / PISTON_TRAVEL);
        smoothstep(0.0, 1.0, out.max(self.forced / PISTON_TRAVEL))
    }

    /// Seconds until it can no longer be stood on, if it runs to a clock.
    pub fn firm_for(&self, t: f32) -> f32 {
        if !self.is_solid(t) {
            return 0.0;
        }
        if let PlatformKind::Piston {
            period,
            duty,
            offset,
        } = self.kind
        {
            let f = ((t - self.lag) / period + offset).rem_euclid(1.0) * period;
            return (duty * period - f - PISTON_TRAVEL * 0.5)
                .max(self.forced)
                .max(self.still);
        }
        self.phase_state(t).map_or(f32::INFINITY, |(_, left)| left)
    }

    /// 0..1 ramp over the half second before a brick slides out.
    pub fn brick_warning(&self, t: f32) -> f32 {
        let PlatformKind::Piston { period, offset, .. } = self.kind else {
            return 0.0;
        };
        let f = ((t - self.lag) / period + offset).rem_euclid(1.0) * period;
        ((f - period + 0.6) / 0.6).clamp(0.0, 1.0)
    }

    pub fn is_solid(&self, t: f32) -> bool {
        let there = match self.state {
            State::Gone(_) | State::Waiting(_) => false,
            State::Rest => !matches!(self.kind, PlatformKind::Shard { .. }),
            _ => true,
        };
        there
            && self.phase_state(t).is_none_or(|(solid, _)| solid)
            && self.extension(t) > PISTON_FIRM
            && (self.kind != PlatformKind::Bridge || self.down >= 1.0)
    }

    /// 0..1 visibility for rendering.
    pub fn visibility(&self, t: f32) -> f32 {
        match (self.kind, self.state) {
            (PlatformKind::Shard { .. }, State::Falling(s)) => {
                return ((SHARD_LIFE - s) * 2.0).clamp(0.0, 1.0);
            }
            (PlatformKind::Shard { .. }, _) => return 0.0,
            // Rebuild shimmer during the last moments before returning.
            (_, State::Gone(left)) => return (0.35 - left).max(0.0) * 1.6,
            _ => {}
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
        match self.state {
            State::Shaking(t) => (t / CRUMBLE_DELAY).clamp(0.0, 1.0),
            State::Falling(_) if self.kind == PlatformKind::Fall => 1.0,
            _ => 0.0,
        }
    }

    /// Sheared off and on its way down.
    pub fn is_falling(&self) -> bool {
        matches!(self.state, State::Falling(_))
    }

    /// Returns true on the step it collapses.
    fn step(&mut self, t: f32, dt: f32) -> bool {
        self.fire = None;
        self.since_burst += dt;
        self.forced = (self.forced - dt).max(0.0);
        self.idle += dt;
        if self.idle > SETTLE_AFTER {
            // Whatever was held back creeps home, so the way up always mends.
            self.turned = approach(self.turned, 0.0, SETTLE_SPEED * dt);
        }
        if self.still > 0.0 {
            self.still -= dt;
            self.lag += dt;
        }
        let gave_way = self.step_state(dt);
        self.step_beam(dt);
        self.step_hatch(dt);
        if self.dropping {
            self.down = approach(self.down, 1.0, dt / 0.42);
        }
        let next = self.pose(t - self.lag);
        self.dtheta = delta_theta(self.aabb.theta, next.theta);
        // A tipping beam changes shape rather than moving as a whole.
        self.dy = if matches!(self.kind, PlatformKind::Tilt { .. }) {
            0.0
        } else {
            next.y_max - self.aabb.y_max
        };
        self.aabb = next;
        gave_way
    }

    fn step_state(&mut self, dt: f32) -> bool {
        match &mut self.state {
            State::Rest => {}
            State::Shaking(s) => {
                *s += dt;
                if *s >= CRUMBLE_DELAY {
                    self.fall_v = 0.0;
                    self.state = if self.kind == PlatformKind::Fall {
                        State::Falling(0.0)
                    } else {
                        State::Gone(CRUMBLE_RESPAWN)
                    };
                    return true;
                }
            }
            State::Waiting(s) => {
                *s -= dt;
                if *s <= 0.0 {
                    self.fall_v = 0.0;
                    self.state = State::Falling(0.0);
                }
            }
            State::Falling(s) => {
                *s += dt;
                let (limit, over) = match self.kind {
                    PlatformKind::Shard { speed, .. } => (speed, *s > SHARD_LIFE),
                    _ => (FALL_SPEED, -self.shift > FALL_DEPTH),
                };
                self.fall_v = approach(self.fall_v, limit, FALL_ACCEL * dt);
                self.shift -= self.fall_v * dt;
                if over {
                    // Back home while out of sight, so nothing ever sees it
                    // jump up there.
                    self.shift = 0.0;
                    self.state = State::Gone(CRUMBLE_RESPAWN);
                }
            }
            State::Gone(s) => {
                *s -= dt;
                if *s <= 0.0 {
                    self.state = State::Rest;
                }
            }
        }
        false
    }

    fn step_beam(&mut self, dt: f32) {
        if !matches!(self.kind, PlatformKind::Tilt { .. }) {
            return;
        }
        let (goal, stiff, drag) = match self.load.take() {
            Some(x) => (-x, 30.0, 8.0),
            None => (0.0, 9.0, 3.4),
        };
        self.tilt_v += ((goal - self.tilt) * stiff - self.tilt_v * drag) * dt;
        self.tilt = (self.tilt + self.tilt_v * dt).clamp(-1.0, 1.0);
        if self.fuse > 0.0 {
            self.fuse -= dt;
            if self.fuse <= 0.0 {
                self.fuse = 0.0;
                self.fire = Some((0.0, FLING_SPEED));
                // The thrown end whips up past level.
                self.tilt_v = -self.tilt.signum() * 9.0;
                self.since_burst = 0.0;
            }
        }
    }

    fn step_hatch(&mut self, dt: f32) {
        let PlatformKind::Hatch { launch, charge } = self.kind else {
            return;
        };
        if std::mem::take(&mut self.pressed) {
            self.charge += dt / charge;
            if self.charge >= 1.0 {
                self.charge = 0.0;
                self.since_burst = 0.0;
                self.fire = Some(launch);
            }
        } else {
            self.charge = approach(self.charge, 0.0, dt * 1.5);
        }
    }

    /// Someone is standing here, having landed at `impact` m/s (0 if already
    /// standing). Returns true when that starts a collapse.
    fn press(&mut self, theta: f32, impact: f32) -> bool {
        self.idle = 0.0;
        match self.kind {
            PlatformKind::Crumble | PlatformKind::Fall if self.state == State::Rest => {
                self.state = State::Shaking(0.0);
                return true;
            }
            PlatformKind::Slab if impact > SLAB_IMPACT => return self.shatter(),
            PlatformKind::Hatch { .. } => self.pressed = true,
            PlatformKind::Tilt { sprung, .. } => {
                let x = delta_theta(self.aabb.theta, theta) / self.aabb.half_theta.max(1e-4);
                let x = x.clamp(-1.0, 1.0);
                self.load = Some(x);
                if sprung && impact > FLING_IMPACT && x.abs() > 0.30 && self.fuse == 0.0 {
                    self.fuse = 0.13;
                }
            }
            _ => {}
        }
        false
    }

    fn shatter(&mut self) -> bool {
        let whole = self.kind == PlatformKind::Slab && self.state == State::Rest;
        if whole {
            self.state = State::Gone(CRUMBLE_RESPAWN * 3.0);
        }
        whole
    }
}

/// Height at `theta` of a surface with box `b` climbing `rise` across it.
pub fn surface(b: &CylAabb, rise: f32, theta: f32) -> f32 {
    if rise == 0.0 {
        return b.y_max;
    }
    let f = (delta_theta(b.theta, theta) / (2.0 * b.half_theta).max(1e-4)).clamp(-0.5, 0.5);
    b.y_max - rise.abs() * 0.5 + rise * f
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
    /// The ledge it is fixed to, and its bearing from the middle of that.
    pub on: Option<(u32, f32)>,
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

/// How a grapple point moves.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub enum Sweep {
    Fixed,
    /// A gantry crane slewing back and forth by `amp` radians.
    Crane {
        amp: f32,
        period: f32,
        phase: f32,
    },
    /// An astrolabe arm going right round the tower, in rad/s.
    Astrolabe {
        speed: f32,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct Anchor {
    /// Where it is now.
    pub theta: f32,
    pub y: f32,
    pub home: f32,
    pub sweep: Sweep,
}

impl Anchor {
    pub fn fixed(theta: f32, y: f32) -> Self {
        Self::moving(theta, y, Sweep::Fixed)
    }

    pub fn moving(theta: f32, y: f32, sweep: Sweep) -> Self {
        let mut a = Self {
            theta,
            y,
            home: theta,
            sweep,
        };
        a.theta = a.pose(0.0);
        a
    }

    fn pose(&self, t: f32) -> f32 {
        wrap_theta(match self.sweep {
            Sweep::Fixed => self.home,
            Sweep::Crane { amp, period, phase } => {
                self.home + amp * (TAU * t / period + phase).sin()
            }
            Sweep::Astrolabe { speed } => self.home + speed * t,
        })
    }
}

/// All collidable geometry of a stage plus its clock.
#[derive(Debug, Clone)]
pub struct Course {
    pub platforms: Vec<Platform>,
    pub hazards: Vec<Hazard>,
    pub anchors: Vec<Anchor>,
    pub props: Vec<Prop>,
    pub waves: Vec<Wave>,
    pub time: f32,
    /// How far the tower has been turned against the sky, in radians. The
    /// simulation runs in the tower's own frame, so it is the player, their
    /// foothold, the camera and the horizon that move, the other way.
    pub turn: f32,
    /// Pull of the ground, where 1 is ordinary, and a sideways slide in m/s²
    /// for anyone in the air: sister towers have their own ideas.
    pub gravity: f32,
    pub lean: f32,
    solids: Vec<Solid>,
    /// Only these platforms are being simulated; `None` means all of them.
    live: Option<Vec<u32>>,
}

impl Course {
    /// A copy that only simulates what is within reach of height `y`: enough
    /// to try out a move in, at a fraction of the cost of the whole tower.
    pub fn near(&self, y: f32) -> Self {
        let mut c = self.clone();
        let reach = |p: &Platform| p.home.y_max > y - 16.0 && p.home.y_min < y + 22.0;
        let ids = c.platforms.iter().enumerate().filter(|(_, p)| reach(p));
        c.live = Some(ids.map(|(i, _)| i as u32).collect());
        c.rebuild_solids();
        c
    }

    /// Go back to simulating everything.
    pub fn widen(&mut self) {
        self.live = None;
        self.rebuild_solids();
    }

    pub fn new(platforms: Vec<Platform>, mut hazards: Vec<Hazard>, anchors: Vec<Anchor>) -> Self {
        // Spikes and jets belong to the ledge beneath them.
        for h in &mut hazards {
            let under = |p: &Platform| {
                !p.terrace
                    && (p.home.y_max - h.aabb.y_min).abs() < 0.3
                    && p.home.contains_theta(h.aabb.theta)
            };
            h.on = platforms.iter().position(under).map(|i| {
                let mid = platforms[i].home.theta;
                (i as u32, delta_theta(mid, h.aabb.theta))
            });
        }
        let mut c = Self {
            platforms,
            hazards,
            anchors,
            props: Vec::new(),
            waves: Vec::new(),
            time: 0.0,
            turn: 0.0,
            gravity: 1.0,
            lean: 0.0,
            solids: Vec::new(),
            live: None,
        };
        c.rebuild_solids();
        c
    }

    pub fn with_props(mut self, props: Vec<Prop>) -> Self {
        self.props = props;
        self
    }

    fn rebuild_solids(&mut self) {
        self.solids.clear();
        let t = self.time;
        let solid = |(i, p): (u32, &Platform)| {
            p.is_solid(t).then(|| Solid {
                id: i,
                aabb: p.aabb,
                rise: p.rise(),
                one_way: !p.solid,
                climbable: p.is_wall(),
                dtheta: p.dtheta,
                dy: p.dy,
                belt: match p.kind {
                    PlatformKind::Belt { speed } => speed,
                    _ => 0.0,
                },
            })
        };
        let all = &self.platforms;
        match &self.live {
            None => self.solids.extend((0u32..).zip(all).filter_map(solid)),
            Some(ids) => self
                .solids
                .extend(ids.iter().filter_map(|i| solid((*i, &all[*i as usize])))),
        }
    }

    /// Advance every platform; returns the ones that just collapsed.
    pub fn step(&mut self, dt: f32) -> Vec<u32> {
        self.time += dt;
        let t = self.time;
        for a in &mut self.anchors {
            a.theta = a.pose(t);
        }
        for p in &mut self.props {
            p.step(dt);
        }
        self.step_waves(dt);
        let mut fallen = Vec::new();
        match &self.live {
            None => {
                for (i, p) in self.platforms.iter_mut().enumerate() {
                    if p.step(t, dt) {
                        fallen.push(i as u32);
                    }
                }
            }
            Some(ids) => {
                for i in ids {
                    if self.platforms[*i as usize].step(t, dt) {
                        fallen.push(*i);
                    }
                }
            }
        }
        for h in &mut self.hazards {
            if let Some((id, off)) = h.on {
                h.aabb.theta = wrap_theta(self.platforms[id as usize].aabb.theta + off);
            }
        }
        self.rebuild_solids();
        fallen
    }

    /// Turn the tower by `by` radians (positive is to the right) round
    /// whoever stands on `ground`, which is held still. Returns true if that
    /// is a floor, where the player has to be held in place instead.
    pub fn turn_by(&mut self, ground: Option<u32>, by: f32) -> bool {
        self.turn += by;
        let Some(id) = ground else { return true };
        let Some(g) = self.platforms.get(id as usize) else {
            return true;
        };
        if g.terrace {
            return true;
        }
        // A turning ring is held as a whole, not one segment of it.
        let ring = g.turns().then_some((g.home.y_max, g.spin, g.kind));
        for (i, p) in self.platforms.iter_mut().enumerate() {
            let held = i as u32 == id || ring == Some((p.home.y_max, p.spin, p.kind));
            if held {
                p.turned = delta_theta(0.0, wrap_theta(p.turned - by));
            }
        }
        false
    }

    fn step_waves(&mut self, dt: f32) {
        for w in &mut self.waves {
            let before = w.front();
            w.age += dt;
            for p in &mut self.platforms {
                let d = delta_theta(w.theta, p.aabb.theta).abs();
                let level = (p.aabb.y_max - w.y).abs() < WAVE_HEIGHT;
                if d > before && d <= w.front() && level {
                    p.still = w.freeze;
                }
            }
            for p in &mut self.props {
                p.feel(w, before);
            }
        }
        self.waves.retain(|w| !w.is_spent());
    }

    pub fn solids(&self) -> &[Solid] {
        &self.solids
    }

    /// Tell the course that someone at `theta` is standing on platform `id`,
    /// having landed on it at `impact` m/s this step (0 if already there).
    /// Returns true when that starts a collapse.
    pub fn press(&mut self, id: u32, theta: f32, impact: f32) -> bool {
        self.platforms
            .get_mut(id as usize)
            .is_some_and(|p| p.press(theta, impact))
    }

    /// Land a blow moving toward `dir` on every prop and cracked slab within
    /// `area`. Reports what each one did, and where.
    pub fn strike(
        &mut self,
        area: &CylAabb,
        radius: impl Fn(f32) -> f32,
        dir: f32,
    ) -> Vec<(Struck, f32, f32)> {
        let mut out = Vec::new();
        let mut drops: Vec<u32> = Vec::new();
        for p in &mut self.props {
            if !p.area(radius(p.y)).overlaps(area) {
                continue;
            }
            let Some(s) = p.strike(dir) else { continue };
            out.push((s, p.theta, p.y));
            match (s, p.kind) {
                (Struck::Bell, PropKind::Bell { arc, freeze }) => self.waves.push(Wave {
                    theta: p.theta,
                    y: p.y,
                    age: 0.0,
                    reach: arc * 0.5,
                    freeze,
                }),
                (Struck::Shattered | Struck::PinSheared, _) => drops.extend(&p.links),
                _ => {}
            }
        }
        for id in drops {
            let Some(p) = self.platforms.get_mut(id as usize) else {
                continue;
            };
            match p.kind {
                PlatformKind::Shard { delay, .. } => p.state = State::Waiting(delay),
                _ => p.dropping = true,
            }
        }
        for p in &mut self.platforms {
            if p.kind == PlatformKind::Slab && p.aabb.overlaps(area) && p.shatter() {
                out.push((Struck::Shattered, p.aabb.theta, p.aabb.y_max));
            }
        }
        out
    }

    /// What the player's own movement does to chains, windows and pylons.
    /// `r` is the play radius at `body`.
    pub fn react(&mut self, m: MoveEvent, body: &Body, r: f32) {
        let kick = body.vx.signum();
        match m {
            MoveEvent::ChainJump(i) => {
                self.props[i].push(-kick * 3.2);
                self.props[i].since = 0.0;
            }
            MoveEvent::Warp(i) => {
                if let PropKind::Window { exit, .. } = self.props[i].kind {
                    self.props[exit].since = 0.0;
                }
                self.props[i].since = 0.0;
            }
            MoveEvent::PylonDash(i) => self.props[i].since = 0.0,
            MoveEvent::Dash => {
                // Chains sway in the wake of a dash.
                let near = CylAabb::new(body.theta, 3.0 / r, body.y - 1.0, body.y + 3.0);
                for p in &mut self.props {
                    if matches!(p.kind, PropKind::Chain { .. }) && p.area(r).overlaps(&near) {
                        p.push(kick * 2.0);
                    }
                }
            }
            _ => {}
        }
    }

    /// Masonry jolted by a slam at `(theta, y)` jumps out of the wall.
    pub fn jolt(&mut self, theta: f32, y: f32, half: f32) {
        for p in &mut self.platforms {
            let near = delta_theta(theta, p.aabb.theta).abs() < half + p.aabb.half_theta
                && (p.aabb.y_max - y).abs() < 9.0;
            if near && matches!(p.kind, PlatformKind::Piston { .. }) {
                p.forced = PISTON_FORCED;
            }
        }
    }

    /// First prop of a kind that `b` touches.
    pub fn touching(
        &self,
        b: &CylAabb,
        radius: impl Fn(f32) -> f32,
        want: impl Fn(&Prop) -> bool,
    ) -> Option<usize> {
        self.props
            .iter()
            .position(|p| want(p) && !p.used && p.area(radius(p.y)).overlaps(b))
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
        assert!(
            c.press(0, 0.0, 0.0) && !c.press(0, 0.0, 0.0),
            "only the first press starts it"
        );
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
            on: None,
        };
        assert!(h.is_active(0.1) && !h.is_active(1.5));
        assert_eq!(h.telegraph(1.5), 0.0);
        assert!(h.telegraph(2.9) > 0.8);
    }

    const R: f32 = 13.25;

    fn at(kind: PlatformKind) -> Course {
        let home = CylAabb::new(1.0, 1.5 / R, 4.5, 5.0);
        Course::new(vec![Platform::new(kind, home)], vec![], vec![])
    }

    fn run(c: &mut Course, secs: f32) {
        for _ in 0..(secs / DT).round() as u32 {
            c.step(DT);
        }
    }

    #[test]
    fn ramps_know_their_surface_even_across_the_seam() {
        for (a, b) in [((6.1, 2.0), (0.3, 5.0)), ((0.3, 5.0), (6.1, 2.0))] {
            let p = Platform::ramp(a, b, 0.4, 0.0);
            assert!((p.surface(6.1) - 2.0).abs() < 1e-3);
            assert!((p.surface(0.3) - 5.0).abs() < 1e-3);
            let mid = wrap_theta(6.1 + delta_theta(6.1, 0.3) * 0.5);
            assert!((p.surface(mid) - 3.5).abs() < 1e-3);
            assert!((p.thickness() - 0.4).abs() < 1e-3);
            assert_eq!(p.surface(5.0), 2.0, "clamped past the low end");
        }
    }

    #[test]
    fn bricks_slide_out_hold_and_retract() {
        let mut c = at(PlatformKind::Piston {
            period: 4.0,
            duty: 0.5,
            offset: 0.0,
        });
        run(&mut c, 1.0);
        assert_eq!(c.solids().len(), 1);
        assert_eq!(c.platforms[0].extension(c.time), 1.0);
        let left = c.platforms[0].firm_for(c.time);
        assert!((0.7..1.0).contains(&left), "{left}");
        run(&mut c, 2.0);
        assert!(c.solids().is_empty() && c.platforms[0].extension(c.time) == 0.0);
        // A slam nearby drives it out early.
        c.jolt(1.1, 5.0, 0.2);
        c.step(DT);
        assert_eq!(c.solids().len(), 1);
    }

    #[test]
    fn cracked_gargoyles_can_be_ridden_down_and_come_back() {
        let mut c = at(PlatformKind::Fall);
        assert!(c.press(0, 1.0, 5.0));
        run(&mut c, CRUMBLE_DELAY + 0.6);
        assert!(c.platforms[0].is_falling() && c.solids().len() == 1);
        assert!(c.platforms[0].aabb.y_max < 3.5 && c.platforms[0].dy < 0.0);
        let mut leap: f32 = 0.0;
        for _ in 0..(6.0 / DT) as u32 {
            c.step(DT);
            if !c.solids().is_empty() {
                leap = leap.max(c.platforms[0].dy);
            }
        }
        assert_eq!(c.platforms[0].aabb.y_max, 5.0);
        assert_eq!(leap, 0.0, "it must never be seen jumping back up");
    }

    #[test]
    fn beams_dip_under_a_rider_and_level_out() {
        let mut c = at(PlatformKind::Tilt {
            max: 0.8,
            sprung: false,
        });
        let end = 1.0 + 1.4 / R;
        for _ in 0..200 {
            c.press(0, end, 0.0);
            c.step(DT);
        }
        let p = &c.platforms[0];
        assert!(p.surface(end) < 4.5, "{}", p.surface(end));
        assert!(p.surface(1.0 - 1.4 / R) > 5.5);
        run(&mut c, 5.0);
        assert!(c.platforms[0].rise().abs() < 0.02);
    }

    #[test]
    fn only_a_hard_landing_near_an_end_trips_the_counterweight() {
        let fired = |x: f32, impact: f32| {
            let mut c = at(PlatformKind::Tilt {
                max: 0.8,
                sprung: true,
            });
            c.press(0, 1.0 + x / R, impact);
            (0..60).any(|_| {
                c.step(DT);
                c.press(0, 1.0 + x / R, 0.0);
                c.platforms[0].fire.is_some()
            })
        };
        assert!(fired(1.2, 18.0));
        assert!(!fired(1.2, 6.0), "a gentle step must not");
        assert!(!fired(0.0, 18.0), "nor landing over the axle");
    }

    #[test]
    fn a_held_ledge_keeps_its_spikes_and_creeps_home_when_left() {
        let spikes = Hazard {
            kind: HazardKind::Spikes,
            aabb: CylAabb::new(1.0 + 1.0 / R, 0.2 / R, 5.0, 5.5),
            period: 1.0,
            duty: 1.0,
            offset: 0.0,
            on: None,
        };
        let home = CylAabb::new(1.0, 1.5 / R, 4.5, 5.0);
        let ledge = Platform::new(PlatformKind::Static, home);
        let mut c = Course::new(vec![ledge], vec![spikes], vec![]);
        for _ in 0..60 {
            c.press(0, 1.0, 0.0);
            assert!(!c.turn_by(Some(0), 0.01), "a ledge is held, not a floor");
            c.step(DT);
        }
        assert!((c.turn - 0.6).abs() < 1e-4);
        assert!((delta_theta(1.0, c.platforms[0].aabb.theta) + 0.6).abs() < 1e-3);
        let off = delta_theta(c.platforms[0].aabb.theta, c.hazards[0].aabb.theta);
        assert!((off - 1.0 / R).abs() < 1e-3, "spikes left behind");
        run(&mut c, SETTLE_AFTER - 0.5);
        assert!((delta_theta(1.0, c.platforms[0].aabb.theta) + 0.6).abs() < 1e-3);
        run(&mut c, 5.0);
        assert!(delta_theta(1.0, c.platforms[0].aabb.theta).abs() < 1e-3);
    }

    #[test]
    fn hatches_burst_after_bearing_weight() {
        let mut c = at(PlatformKind::Hatch {
            launch: (4.0, 22.0),
            charge: 0.5,
        });
        let mut at_step = None;
        for i in 0..120 {
            c.press(0, 1.0, 0.0);
            c.step(DT);
            if c.platforms[0].fire.is_some() && at_step.is_none() {
                assert_eq!(c.platforms[0].fire, Some((4.0, 22.0)));
                at_step = Some(i);
            }
        }
        assert!((at_step.unwrap() as f32 * DT - 0.5).abs() < 0.03);
    }

    #[test]
    fn a_bell_stills_gears_and_firms_up_wards_as_its_ring_passes() {
        let home = |t: f32| CylAabb::new(t, 1.5 / R, 4.5, 5.0);
        let gear = Platform::new(PlatformKind::Gear { speed: 0.3 }, home(1.0));
        let ward = PlatformKind::Phase {
            period: 2.0,
            duty: 0.1,
            offset: 0.5,
        };
        let far = Platform::new(PlatformKind::Gear { speed: 0.3 }, home(1.0 + 2.8));
        let bell = Prop::new(
            PropKind::Bell {
                arc: std::f32::consts::PI,
                freeze: 3.0,
            },
            0.6,
            6.0,
        );
        let platforms = vec![gear, Platform::new(ward, home(1.3)), far];
        let mut c = Course::new(platforms, vec![], vec![]).with_props(vec![bell]);
        run(&mut c, 0.05);
        let blow = CylAabb::new(0.6, 0.05, 5.5, 6.5);
        assert_eq!(c.strike(&blow, |_| R, 1.0)[0].0, Struck::Bell);
        run(&mut c, 1.0);
        assert!(c.waves.is_empty(), "the ring dies at the end of its arc");
        let before = c.platforms[0].aabb.theta;
        run(&mut c, 1.0);
        let turned = (c.platforms[0].aabb.theta - before).abs();
        assert!(turned < 1e-4, "gear should be still, turned {turned}");
        assert!(c.platforms[1].is_solid(c.time), "ward should be firm");
        assert!(c.platforms[2].still <= 0.0, "beyond the arc");
        run(&mut c, 2.0);
        assert!(
            (c.platforms[0].aabb.theta - before).abs() > 0.1,
            "and turns again"
        );
    }

    #[test]
    fn shattering_a_facade_drops_a_staircase_and_a_pin_drops_its_bridge() {
        let step = |k: u32| {
            let y = 5.0 + 2.0 * k as f32;
            let kind = PlatformKind::Shard {
                delay: 0.3 * k as f32,
                speed: 1.5,
            };
            Platform::new(kind, CylAabb::new(1.0, 1.0 / R, y - 0.4, y))
        };
        let bridge = Platform::new(PlatformKind::Bridge, CylAabb::new(2.0, 2.0 / R, 4.6, 5.0));
        let props = vec![
            Prop::new(PropKind::Facade { half: 2.0, h: 6.0 }, 1.0, 3.0).linked(vec![0, 1]),
            Prop::new(PropKind::Pin { hp: 1 }, 2.0, 7.0).linked(vec![2]),
        ];
        let mut c = Course::new(vec![step(0), step(1), bridge], vec![], vec![]).with_props(props);
        assert!(c.solids().is_empty(), "nothing to stand on yet");
        c.strike(&CylAabb::new(1.0, 0.1, 3.0, 5.0), |_| R, 1.0);
        run(&mut c, 0.2);
        assert_eq!(c.solids().len(), 1, "rubble comes loose from the bottom");
        run(&mut c, 0.3);
        assert_eq!(c.solids().len(), 2);
        c.strike(&CylAabb::new(2.0, 0.1, 6.0, 8.0), |_| R, 1.0);
        run(&mut c, 6.0);
        assert_eq!(c.solids().len(), 1, "only the bridge stays");
        assert_eq!(c.solids()[0].id, 2);
    }
}
