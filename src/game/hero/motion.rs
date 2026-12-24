//! The hunter as an actor: which strip of drawings to play, how one runs into
//! the next, and everything that drags behind.
//!
//! Nothing here can hold the game up. A new action is on screen the frame it
//! begins; only what is left of the old pose fades, limb by limb.

use crate::engine::pixel::{P, hang};
use crate::game::hero::HeroPose;
use crate::game::hero::body::{self, Body, Foot, Joints, arm_to, cycle, foot_of, play, unwind};
use crate::game::hero::clips::{self, GUARD};
use crate::math::{damp, lerp, smoothstep};
use std::f32::consts::TAU;

/// Seconds it takes to come back on guard after a cut, standing and moving.
const RECOVER: (f32, f32) = (0.32, 0.20);
/// How long the relic hand stays levelled after a shot.
const LEVELLED: f32 = 0.20;
/// The head faces the viewer for this long on the way round.
const GLANCE: f32 = 0.045;
/// Leaving the floor for less than this, without a jump, is only a bump.
const BUMP: f32 = 0.030;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Act {
    #[default]
    Guard,
    Run,
    Brake,
    Pivot,
    Leap,
    Kick,
    Wall,
    Dash,
    Heave,
    Plunge,
    Kneel,
    Hang,
    Hurt,
}

impl Act {
    /// How fast the pose before gives way, per second.
    fn haste(self) -> f32 {
        match self {
            Act::Guard => 13.0,
            Act::Run => 22.0,
            Act::Brake | Act::Pivot => 30.0,
            Act::Leap | Act::Wall | Act::Hang => 24.0,
            Act::Kick => 40.0,
            Act::Dash | Act::Heave | Act::Plunge | Act::Hurt => 42.0,
            Act::Kneel => 60.0,
        }
    }

    fn on_floor(self) -> bool {
        matches!(
            self,
            Act::Guard | Act::Run | Act::Brake | Act::Pivot | Act::Kneel
        )
    }
}

/// What the hunter is doing, judged from one moment alone.
fn act_of(p: &HeroPose) -> Act {
    if p.hurt {
        Act::Hurt
    } else if p.dashing {
        Act::Dash
    } else if p.slamming && p.vy > -4.0 {
        Act::Heave
    } else if p.slamming {
        Act::Plunge
    } else if p.sliding {
        Act::Wall
    } else if p.swinging {
        Act::Hang
    } else if p.airborne {
        Act::Leap
    } else if p.vx < -0.12 {
        Act::Pivot
    } else if p.speed > 0.12 {
        Act::Run
    } else {
        Act::Guard
    }
}

/// The drawing that belongs to an action `held` seconds into it.
fn drawing(act: Act, p: &HeroPose, held: f32, stroll: f32) -> Body {
    let strip = |clip, at| Body::from_row(play(None, clip, at));
    match act {
        Act::Guard => guard(p.time),
        Act::Run => sprint(p).mix(walk(p), stroll),
        Act::Brake => strip(clips::BRAKE, held),
        Act::Pivot => strip(clips::PIVOT, 1.0 + p.vx.max(-1.0)),
        Act::Leap => leap(p),
        Act::Kick => {
            let k = smoothstep(0.55, 1.0, held / clips::KICK_TIME);
            strip(clips::KICK, held).mix(leap(p), k)
        }
        Act::Wall => clips::WALL,
        Act::Dash => dash(p, held),
        Act::Heave => strip(clips::HEAVE, held),
        Act::Plunge => clips::PLUNGE,
        Act::Kneel => strip(clips::KNEEL, held),
        Act::Hang => hang_from(p),
        Act::Hurt => strip(clips::HURT, held),
    }
}

/// Breathing: the ribs lead, and the shoulders, hands and point follow.
fn guard(time: f32) -> Body {
    let breath = |late: f32| (time * 2.1 - late).sin();
    let mut b = GUARD;
    // His weight wanders from foot to foot, much more slowly.
    b.hip.0 += 0.7 * (time * 0.6).sin();
    b.hip.1 += 0.55 * breath(0.0);
    b.spine.1 -= 0.05 * breath(0.3);
    b.twist.1 += 0.16 * breath(0.7);
    b.sword.1 += 0.07 * breath(0.9);
    b.sword.2 += 0.05 * breath(1.3);
    b.off.0 += 0.07 * breath(0.9);
    b.off.1 += 0.06 * breath(1.2);
    b
}

fn sprint(p: &HeroPose) -> Body {
    let phase = p.run_phase;
    let near = cycle(clips::SPRINT, phase);
    let far = cycle(clips::SPRINT, phase + 0.5);
    let sword = cycle(clips::PUMP_SWORD, phase);
    let off = cycle(clips::PUMP_OFF, phase);
    // Lowest as the leg takes the weight, highest between strides.
    let bob = (2.0 * TAU * (phase - 0.12)).cos();
    // The hips turn with the leading leg, and the shoulders against them.
    let hips = (TAU * (phase + 0.05)).cos();
    let chest = -(TAU * (phase - 0.01)).cos();
    Body {
        hip: (0.9, 19.0 - 1.5 * bob),
        spine: (0.24 + 0.03 * bob, 0.08 + 0.05 * bob),
        twist: (hips, 0.85 * chest),
        head: -0.05 - 0.05 * bob,
        near: near.into(),
        far: far.into(),
        sword: sword.into(),
        off: off.into(),
    }
}

fn walk(p: &HeroPose) -> Body {
    let phase = p.run_phase * 2.0;
    let near = cycle(clips::STROLL, phase);
    let far = cycle(clips::STROLL, phase + 0.5);
    let bob = (2.0 * TAU * (phase - 0.06)).cos();
    let hips = (TAU * (phase + 0.02)).cos();
    let chest = -(TAU * (phase - 0.06)).cos();
    Body {
        hip: (0.6, 18.7 - 0.6 * bob),
        spine: (0.09, 0.05),
        twist: (0.8 * hips, 0.6 * chest),
        head: 0.0,
        near: near.into(),
        far: far.into(),
        sword: (
            -0.42 + 0.16 * chest,
            0.42 + 0.06 * chest,
            -0.90 + 0.08 * chest,
        ),
        off: (0.18 - 0.42 * chest, 0.75 - 0.20 * chest),
    }
}

fn leap(p: &HeroPose) -> Body {
    let mut b = Body::from_row(play(None, clips::LEAP, -p.vy));
    // A running jump leans in and splits the legs; drifting back does neither.
    let along = p.vx.clamp(-0.6, 1.4);
    let open = along.max(0.0) * (1.0 - (p.vy / 16.0).abs()).max(0.0);
    b.spine.0 += 0.12 * along;
    b.near.0 += 3.0 * open;
    b.far.0 -= 4.0 * open;
    b.far.1 += 1.0 * open;
    b
}

fn dash(p: &HeroPose, held: f32) -> Body {
    let mut b = Body::from_row(play(None, clips::DASH, held));
    let climb = (p.vy / 27.0).clamp(-1.0, 1.0);
    // Going up, the body stands up into it and the legs hang below.
    let up = climb.max(0.0);
    b.spine.0 -= 0.85 * up;
    b.near.0 = lerp(b.near.0, 4.0, up);
    b.near.1 = lerp(b.near.1, 7.0, up);
    b.far.0 = lerp(b.far.0, -4.0, up);
    b.far.1 = lerp(b.far.1, -1.5, up);
    b.sword.0 += 0.6 * up;
    b.sword.2 += 0.9 * up;
    // Going down, it is a drop with the knees drawn up.
    let down = (-climb).max(0.0);
    b.spine.0 -= 0.35 * down;
    b.near.1 += 2.5 * down;
    b.far.1 += 3.0 * down;
    b.sword.2 -= 0.7 * down;
    b
}

/// Hanging by the relic hand, from the chain of a grapple or of a ferry.
pub fn hang_from(p: &HeroPose) -> Body {
    let along = p.trail.unwrap_or(0.0);
    let behind = along.max(0.0);
    let line = p.chain.unwrap_or(0.0).clamp(-1.0, 1.0);
    let lean = 0.02 + 0.78 * along + 0.65 * line;
    // The body hangs below the hand, wherever along the chain that is.
    let hip = (-11.0 * (0.65 * line).sin(), 20.0 + 2.0 * line.abs());
    let lag = (p.sway.0 * 0.05).clamp(-0.6, 0.6) + 0.45 * line;
    let thigh = |rest: f32, stream: f32| rest - lag - stream * along;
    let (near, far) = (thigh(0.45, 1.35), thigh(-0.10, 1.15));
    let (bend, slack) = (0.85 - 0.30 * behind, 0.50 - 0.15 * behind);
    let point = |thigh: f32, knee: f32| 0.55 - 0.6 * (thigh - knee);
    let joint = |out: f32| (hip.0 + out, hip.1);
    Body {
        hip,
        spine: (lean, -0.10 * behind),
        twist: (0.2, -0.5),
        head: -0.25,
        near: foot_of(joint(0.9), near, bend, point(near, bend)),
        far: foot_of(joint(-1.1), far, slack, point(far, slack)),
        sword: (
            -0.45 - 0.5 * behind - 0.3 * line,
            0.3,
            -0.85 - 0.55 * behind - 0.4 * line,
        ),
        // A little ahead of the head, so that both can be seen.
        off: (2.52 - 0.40 * behind - 0.50 * line, 0.16),
    }
}

/// A blow being struck, or still being got over.
#[derive(Debug, Clone, Copy)]
struct Blow {
    combo: u32,
    /// How far through the strip.
    k: f32,
    reach: f32,
    /// The drawing that it started from.
    from: Body,
    /// 0 until the swing ends, then how far back on guard he is, up to 1.
    rest: f32,
    /// 1 if struck from a standstill, so that the legs join in.
    planted: f32,
}

impl Blow {
    /// The whole body `k` of the way through, over whatever the legs are doing.
    fn at(&self, k: f32, base: &Body) -> Body {
        let keys = clips::cut(self.combo);
        let from = self.from.wound_to(&Body::from_row(keys[0].1));
        let c = Body::from_row(play(Some(from.row()), keys, k));
        let loose = Body {
            hip: (
                base.hip.0 + (c.hip.0 - GUARD.hip.0) * 0.30,
                base.hip.1 + (c.hip.1 - GUARD.hip.1) * 0.25,
            ),
            spine: (
                c.spine.0 + (base.spine.0 - GUARD.spine.0) * 0.6,
                c.spine.1 + (base.spine.1 - GUARD.spine.1) * 0.4,
            ),
            twist: (base.twist.0 * 0.5 + c.twist.0 * 0.5, c.twist.1),
            near: base.near,
            far: base.far,
            ..c
        };
        // A scoop tucks the legs up whatever else is going on.
        let legs = if self.combo == 4 { 1.0 } else { self.planted };
        loose.mix(c, legs)
    }
}

/// Something that hangs: an angle that chases a target, late, and swings past.
#[derive(Debug, Clone, Copy, Default)]
struct Hanging {
    a: f32,
    v: f32,
}

impl Hanging {
    fn chase(&mut self, to: f32, pull: f32, damping: f32, dt: f32) {
        // Small steps, so that a slow frame cannot blow it up.
        let n = (dt / 0.006).ceil().max(1.0);
        let h = dt / n;
        for _ in 0..n as u32 {
            self.v += (pull * pull * (to - self.a) - 2.0 * damping * pull * self.v) * h;
            self.a += self.v * h;
        }
    }
}

/// Angles of everything loose: coat tails, the flap over the thigh, and the
/// two lengths of the hair.
#[derive(Debug, Clone, Copy, Default)]
pub struct Cloth {
    pub tail: f32,
    pub flap: f32,
    pub hair: P,
}

/// Where cloth settles for a given drag and rate of fall.
fn settled(j: &Joints, sway: P) -> Cloth {
    let (drag, lift) = (sway.0 * 0.055, sway.1 * 0.05);
    let swung = |l: [P; 4]| (l[1].0 - l[0].0).atan2(l[0].1 - l[1].1);
    let (near, far) = (swung(j.near), swung(j.far));
    Cloth {
        // Drawn back over whichever thigh is behind.
        tail: (-drag - lift + 0.6 * near.min(far).clamp(-1.1, 0.0)).clamp(-1.75, 0.55),
        flap: (near * 0.55 - drag * 0.5).clamp(-0.9, 1.0),
        hair: (
            (-drag * 1.2 - 0.35 - lift).clamp(-2.4, 0.2),
            (-drag * 1.5 - 0.15 - lift * 1.4).clamp(-2.6, 0.5),
        ),
    }
}

/// Everything the painter needs for one frame.
#[derive(Debug, Clone, Default)]
pub struct Drawing {
    pub body: Body,
    pub cloth: Cloth,
    /// The blade's recent past, oldest first: its point, and its other end.
    pub smear: Vec<(P, P)>,
    /// Caught halfway round, facing the viewer.
    pub glance: bool,
}

/// The hunter's memory from one frame to the next.
#[derive(Debug, Clone, Default)]
pub struct Motion {
    act: Act,
    /// Seconds spent on `act`.
    held: f32,
    /// What was drawn last, before and after the sword arm had its say.
    base: Body,
    shown: Body,
    /// What is left of the pose before this one, and how much there was of it.
    left: Body,
    owed: P,
    /// Has drawn anything yet.
    begun: bool,
    facing: f32,
    vx: f32,
    vy: f32,
    /// Smoothed change of speed, in top speeds per second.
    push: f32,
    /// Seconds since the floor was last underfoot.
    aloft: f32,
    /// From a run at 0 to a walk at 1.
    stroll: f32,
    /// How deep the knees are bent from landing.
    sink: f32,
    /// How far the relic is raised to shoot, and seconds it will stay up.
    level: f32,
    levelled: f32,
    /// Recoil, as far as the arm has felt it.
    kick: f32,
    /// Seconds left of facing the viewer on the way round.
    glance: f32,
    blow: Option<Blow>,
    tail: Hanging,
    flap: Hanging,
    hair: [Hanging; 2],
    nape: P,
}

impl Motion {
    /// A single drawing with no past.
    #[cfg(test)]
    pub fn still(p: &HeroPose) -> Drawing {
        Self::default().step(p, 1.0, 0.0)
    }

    /// Thrown upward again with nothing underfoot.
    fn kicks(&self, p: &HeroPose) -> bool {
        matches!(self.act, Act::Leap | Act::Kick) && p.vy > self.vy + 5.0
    }

    fn choose(&self, p: &HeroPose) -> Act {
        let (now, was) = (act_of(p), self.act);
        match now {
            // Barely off the floor, as when a ledge drops away underfoot.
            Act::Leap if was.on_floor() && p.vy.abs() < 5.0 && self.aloft < BUMP => was,
            Act::Leap if self.kicks(p) => Act::Kick,
            Act::Leap if was == Act::Kick && self.held < clips::KICK_TIME => was,
            Act::Run if p.speed < 0.92 && self.push < -5.0 => Act::Brake,
            Act::Run if was == Act::Brake && self.push < 2.0 && self.held < 0.07 => was,
            Act::Guard => match was {
                Act::Plunge => Act::Kneel,
                Act::Run if self.stroll < 0.5 => Act::Brake,
                Act::Kneel if self.held < clips::KNEEL_TIME => was,
                Act::Brake if self.held < clips::BRAKE_TIME => was,
                _ => now,
            },
            _ => now,
        }
    }

    /// Advance by one rendered frame.
    pub fn step(&mut self, p: &HeroPose, facing: f32, dt: f32) -> Drawing {
        self.glance = (self.glance - dt).max(0.0);
        let turned = self.begun && facing != self.facing;
        if turned {
            self.shown = self.shown.about_face();
            self.base = self.base.about_face();
            self.left = Body::default();
            if let Some(b) = &mut self.blow {
                b.from = b.from.about_face();
            }
            (self.vx, self.push, self.glance) = (p.vx, 0.0, GLANCE);
            for h in [&mut self.tail, &mut self.flap]
                .into_iter()
                .chain(&mut self.hair)
            {
                (h.a, h.v) = (-h.a, -h.v);
            }
        }
        self.facing = facing;
        self.aloft = if p.airborne { self.aloft + dt } else { 0.0 };

        // Which strip, and what is left over from the last one.
        let act = self.choose(p);
        let again = act == Act::Kick && self.kicks(p);
        let fresh = act != self.act || again || turned;
        if act != self.act || again {
            (self.act, self.held) = (act, 0.0);
        } else {
            self.held += dt;
        }
        let ambling = act == Act::Run && p.speed < 0.55 && self.push.abs() < 3.0;
        let pace = if ambling { 6.0 } else { -12.0 };
        self.stroll = (self.stroll + pace * dt).clamp(0.0, 1.0);
        let amble = smoothstep(0.0, 1.0, self.stroll);
        let goal = drawing(act, p, self.held, amble);
        if fresh && self.begun {
            self.left = self.base.less(goal);
            self.owed = (self.left.near.0, self.left.far.0);
        } else {
            self.left = self.left.zip(LAG, |a, r| damp(a, 0.0, act.haste() * r, dt));
        }
        let mut base = goal.zip(self.left, |a, b| a + b);
        if act.on_floor() {
            base.near.1 += lift(self.left.near.0, self.owed.0);
            base.far.1 += lift(self.left.far.0, self.owed.1);
            base.near.1 = base.near.1.max(0.0);
            base.far.1 = base.far.1.max(0.0);
        }
        self.base = base;

        self.weigh(p, dt);
        let mut body = self.settle(base, p);
        let smear = self.strike(p, dt, &mut body);
        self.take_aim(p, dt, &mut body);
        if p.trail.is_some() {
            // Whatever the rest is doing, that hand is on the chain.
            let hold = hang_from(p).joints().off[2];
            for _ in 0..2 {
                body.off = arm_to(body.joints().off[0], hold);
            }
        }
        let cloth = self.drape(p, &body, dt);
        self.shown = body;
        self.begun = true;
        (self.vx, self.vy) = (p.vx, p.vy);
        Drawing {
            body,
            cloth,
            smear,
            glance: self.glance > 0.0,
        }
    }
}

/// How quickly each part gives up its last pose, against the feet: the hips
/// follow the feet, then the back, the arms, and the blade last of all.
const LAG: Body = Body {
    hip: (0.9, 1.0),
    spine: (0.75, 0.65),
    twist: (0.9, 0.7),
    head: 0.8,
    near: (1.0, 1.6, 1.2),
    far: (1.0, 1.6, 1.2),
    sword: (0.62, 0.55, 0.50),
    off: (0.62, 0.52),
};

/// A foot that has to move across the floor is picked up to do it.
fn lift(left: f32, owed: f32) -> f32 {
    let far = owed.abs();
    if far < 1.0 {
        return 0.0;
    }
    let done = 1.0 - (left / owed).clamp(0.0, 1.0);
    4.0 * done * (1.0 - done) * (far * 0.35).min(3.0)
}

impl Motion {
    /// Follow the pull of landings and of changes of speed.
    fn weigh(&mut self, p: &HeroPose, dt: f32) {
        if self.begun {
            let raw = ((p.vx - self.vx) / dt.max(1e-4)).clamp(-30.0, 30.0);
            self.push = damp(self.push, raw, 45.0, dt);
        }
        // The knees give at once and straighten slowly.
        let deep = p.squash.max(0.0);
        let rate = if deep > self.sink { 55.0 } else { 13.0 };
        self.sink = if self.begun {
            damp(self.sink, deep, rate, dt)
        } else {
            deep
        };
    }

    /// Lean into a start, and fold up under a landing.
    fn settle(&self, mut b: Body, p: &HeroPose) -> Body {
        if !self.act.on_floor() || self.act == Act::Kneel {
            return b;
        }
        if self.act == Act::Run {
            b.spine.0 += (self.push * 0.012).clamp(-0.10, 0.22);
        }
        let k = self.sink * lerp(1.0, 0.55, p.speed);
        b.hip.0 -= 1.2 * k;
        b.hip.1 -= 7.0 * k;
        b.spine.0 += 0.30 * k;
        b.spine.1 += 0.24 * k;
        b.head += 0.12 * k;
        // The arms go on down when the body has stopped, then swing out.
        b.sword.0 -= 0.35 * k;
        b.sword.1 += 0.25 * k;
        b.sword.2 -= 0.45 * k;
        b.off.0 += 0.35 * k;
        b.off.1 -= 0.30 * k;
        b
    }

    /// Lay the sword stroke over the rest, and work out its smear.
    fn strike(&mut self, p: &HeroPose, dt: f32, body: &mut Body) -> Vec<(P, P)> {
        let standing = self.act.on_floor() && !matches!(self.act, Act::Run | Act::Pivot);
        if let Some(s) = p.attack {
            let same = |b: &Blow| b.combo == s.combo && b.k <= s.k && b.rest == 0.0;
            let mut b = self.blow.filter(same).unwrap_or(Blow {
                combo: s.combo,
                k: s.k,
                reach: s.reach,
                from: if self.begun { self.shown } else { *body },
                rest: 0.0,
                planted: standing as u32 as f32,
            });
            b.k = s.k;
            b.planted = damp(b.planted, standing as u32 as f32, 22.0, dt);
            self.blow = Some(b);
            let base = *body;
            *body = b.at(b.k, &base);
            return b.smear(&base, p.blade.length);
        }
        let Some(mut b) = self.blow else {
            return Vec::new();
        };
        // A cut that was broken off still runs down.
        b.k = (b.k + dt * 2.5).min(1.0);
        b.planted = damp(b.planted, standing as u32 as f32, 22.0, dt);
        let calm = matches!(self.act, Act::Guard | Act::Brake);
        b.rest += dt / if calm { RECOVER.0 } else { RECOVER.1 };
        if b.rest >= 1.0 {
            self.blow = None;
            return Vec::new();
        }
        if matches!(self.act, Act::Heave | Act::Hurt | Act::Dash) {
            // These take the sword arm over at once, from where it is.
            self.blow = None;
            let goal = body.zip(self.left, |a, b| a - b);
            self.left = self.shown.less(goal);
            *body = goal.zip(self.left, |a, b| a + b);
            self.base = *body;
            return Vec::new();
        }
        let c = b.at(b.k, body);
        let to = body.wound_to(&c);
        let part = |from: f32, till: f32| smoothstep(from, till, b.rest);
        let mut out = c.mix(to, part(0.0, 1.0));
        // Step back on guard, leading foot first.
        out.near = step_back(c.near, to.near, part(0.0, 0.7));
        out.far = step_back(c.far, to.far, part(0.35, 1.0));
        *body = out;
        self.blow = Some(b);
        Vec::new()
    }

    /// Level the relic, and ride its kick.
    fn take_aim(&mut self, p: &HeroPose, dt: f32, b: &mut Body) {
        if p.recoil > 0.0 {
            self.levelled = LEVELLED;
        } else {
            self.levelled = (self.levelled - dt).max(0.0);
        }
        let (to, rate) = if self.levelled > 0.0 {
            (1.0, 70.0)
        } else {
            (0.0, 11.0)
        };
        let shock = p.recoil * p.recoil;
        (self.level, self.kick) = if self.begun {
            (
                damp(self.level, to, rate, dt),
                damp(self.kick, shock, 80.0, dt),
            )
        } else {
            (to, shock)
        };
        if self.level < 0.004 || p.trail.is_some() || p.swinging {
            return;
        }
        let (kick, k) = (self.kick, self.level);
        let from = unwind(b.off.0, 1.4);
        b.off.0 = lerp(from, 1.36 + 0.42 * kick, k);
        b.off.1 = lerp(b.off.1, 0.06 + 0.40 * kick, k);
        b.spine.1 -= 0.13 * kick * k;
        b.head -= 0.06 * kick * k;
        if self.blow.is_none() {
            b.twist.1 = lerp(b.twist.1, -0.9 + 0.7 * kick, k);
        }
    }

    /// Hair and coat, chasing the wind and thrown about by the body.
    fn drape(&mut self, p: &HeroPose, b: &Body, dt: f32) -> Cloth {
        let to = settled(&b.joints(), p.sway);
        let nape = b.torso(13.5, 0.0);
        if !self.begun {
            self.nape = nape;
            self.tail.a = to.tail;
            self.flap.a = to.flap;
            (self.hair[0].a, self.hair[1].a) = to.hair;
            return to;
        }
        let toss = |now: f32, was: f32| ((now - was) / dt.max(1e-4) * 0.006).clamp(-0.7, 0.7);
        let (tx, ty) = (toss(nape.0, self.nape.0), toss(nape.1, self.nape.1));
        self.nape = nape;
        self.tail.chase(to.tail - 0.5 * tx, 17.0, 0.42, dt);
        self.flap.chase(to.flap - 0.3 * tx, 26.0, 0.55, dt);
        self.hair[0].chase(to.hair.0 - tx + 0.6 * ty, 21.0, 0.45, dt);
        // The ends take their cue from the roots.
        let follow = to.hair.1 + 0.8 * (self.hair[0].a - to.hair.0);
        self.hair[1].chase(follow, 15.0, 0.36, dt);
        Cloth {
            tail: self.tail.a.clamp(-2.2, 1.0),
            flap: self.flap.a.clamp(-1.1, 1.2),
            hair: (
                self.hair[0].a.clamp(-2.8, 0.9),
                self.hair[1].a.clamp(-3.0, 1.2),
            ),
        }
    }
}

fn step_back(from: Foot, to: Foot, k: f32) -> Foot {
    let up = 4.0 * k * (1.0 - k) * ((from.0 - to.0).abs() * 0.25).min(2.4);
    (
        lerp(from.0, to.0, k),
        lerp(from.1, to.1, k) + up,
        lerp(from.2, to.2, k) + 0.15 * up,
    )
}

impl Blow {
    /// Where the blade has just been. The tail end catches up as the cut dies.
    fn smear(&self, base: &Body, length: f32) -> Vec<(P, P)> {
        const STEPS: usize = 48;
        let tail = lerp(clips::LOOSED, self.k, smoothstep(0.20, 0.66, self.k));
        if self.k - tail < 0.01 {
            return Vec::new();
        }
        // Reaches a little past the steel, to where the blow really lands.
        let past = (self.reach - length - 24.8).clamp(2.0, 8.0);
        let mut path: Vec<(P, P)> = Vec::with_capacity(STEPS + 1);
        for i in 0..=STEPS {
            let b = self.at(lerp(tail, self.k, i as f32 / STEPS as f32), base);
            let hilt = b.joints().sword[2];
            let point = hang(hilt, b.sword.2, body::GUARD + length + past);
            let near = |(q, _): &(P, P)| (q.0 - point.0).hypot(q.1 - point.1) < 3.0;
            if i == STEPS || !path.last().is_some_and(near) {
                path.push((point, hilt));
            }
        }
        path
    }
}
