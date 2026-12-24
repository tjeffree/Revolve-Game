//! Belfry Wardens: one at the head of every stratum, bolted to the tower and
//! barring its gate.
//!
//! A Warden always turns to face the hunter, and its heart is always on the
//! far side of the tower. So the fight is about getting round: run while it
//! is committed to a blow, turn the tower, or send a shot the long way.
//! Everything it does either marks a spot or travels round the ring, and all
//! of it can be jumped.

use crate::math::cylindrical::{CylAabb, delta_theta, wrap_theta};
use crate::math::rng::Rng;
use crate::math::smoothstep;
use serde::Deserialize;
use std::f32::consts::{PI, TAU};

/// How far round from its face a fist can come down, in radians.
const REACH: f32 = 2.2;
/// Half width of a falling fist, and of the Warden's own bulk, in metres.
const FIST: f32 = 1.7;
const BULK: f32 = 1.7;
/// Jump higher than these to clear a ground ring, a beam and a charge.
pub const RING_HEIGHT: f32 = 0.9;
pub const BEAM_HEIGHT: f32 = 1.35;
pub const CHARGE_HEIGHT: f32 = 1.9;
/// Well above a run, so that a ring overtakes anyone fleeing it cleanly.
const RING_SPEED: f32 = 13.5;
const WAKE_TIME: f32 = 2.4;
pub const DEATH_TIME: f32 = 2.8;
/// Damage taken by the breastplate, a stuck fist and the heart.
const PLATE: f32 = 0.25;
const HAND: f32 = 1.0;
const HEART: f32 = 1.6;
/// Seconds a marked stone hangs before it falls.
const DROP_TIME: f32 = 1.0;
/// Share of its strength it will lose in one opening before it slams its
/// heart shut and whips round.
const OPENING: f32 = 0.15;
/// How long that takes, and how fast it turns.
const RECOIL_TIME: f32 = 1.25;
const RECOIL_TURN: f32 = 3.4;
/// The shut heart vents: how long after, and how far to either side in metres.
pub const VENT_TIME: f32 = 0.60;
pub const VENT_REACH: f32 = 2.3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum WardenMove {
    /// A fist comes down on the mark and sends a ring round the floor.
    Slam,
    /// Bolts sent right round the tower, both ways.
    Volley,
    /// A low beam sweeping a full lap.
    Sweep,
    /// Stones shaken loose above the hunter.
    Rubble,
    /// Wakes gargoyles, never more than two at a time.
    Roost,
    /// Races a full lap round its rail.
    Charge,
    /// Three rings, one after another.
    Toll,
}

/// Which body a Warden wears.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum WardenShape {
    Ossuary,
    Furnace,
    Bell,
    Engine,
    Glass,
    Crown,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct WardenDef {
    pub name: String,
    pub shape: WardenShape,
    pub hp: f32,
    /// Overall speed of its blows; 1 is ordinary.
    pub pace: f32,
    /// How fast it turns to face the hunter, in radians per second.
    pub turn: f32,
    pub moves: Vec<(WardenMove, f32)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mood {
    /// Folded against the wall until someone sets foot on its floor.
    Dormant,
    Waking,
    /// Turning to face the hunter.
    Stalk,
    /// Winding up, committed to its aim.
    Tell(WardenMove),
    Act(WardenMove),
    /// Recovering, and open.
    Spent(WardenMove),
    /// Hurt too much at once: the heart is shut, and it is coming round.
    Recoil,
    Dying,
    Dead,
}

/// Something running round the floor from `theta`, both ways.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ring {
    pub theta: f32,
    /// Radians travelled either way; negative while it has yet to start.
    pub front: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beam {
    pub theta: f32,
    /// Direction of travel, and how far it has gone.
    pub dir: f32,
    pub swept: f32,
}

/// A stone about to fall.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drop {
    pub theta: f32,
    /// Counts up to [`DROP_TIME`]; the stone lands then.
    pub t: f32,
}

impl Drop {
    /// 0..1 progress toward landing.
    pub fn progress(&self) -> f32 {
        (self.t / DROP_TIME).clamp(0.0, 1.0)
    }
}

/// Things for the world to carry out or show.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Deed {
    Wake,
    Tell(WardenMove),
    /// A fist or stone struck the floor at this bearing.
    Impact(f32),
    BeamOn,
    /// Fire an orbiting bolt from its hand, toward +theta or -theta.
    Bolt(f32),
    /// Call a gargoyle down at this bearing.
    Summon(f32),
    /// The heart has slammed shut at this bearing, and then vented there.
    Recoil(f32),
    Vent(f32),
    /// Lost a third of its strength.
    Roar,
    Fallen,
}

/// Where a blow can land on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Plate,
    Hand,
    Heart,
}

#[derive(Debug, Clone)]
pub struct Warden {
    pub def: WardenDef,
    /// Height of its floor.
    pub y: f32,

    /// Bearing of its face. The heart is opposite.
    pub theta: f32,
    pub hp: f32,
    pub mood: Mood,
    /// Seconds in the current mood.
    pub t: f32,
    /// Where the current blow is aimed.
    pub mark: f32,
    pub rings: Vec<Ring>,
    pub beam: Option<Beam>,
    pub drops: Vec<Drop>,
    /// Where the heart was when it shut, and seconds since.
    pub vent: Option<(f32, f32)>,
    pub flash: f32,
    /// Lap direction of a charge.
    pub lap: f32,
    last: Option<WardenMove>,
    /// Damage taken through the heart since it last shut.
    bled: f32,
    /// This blow follows straight on from another.
    chained: bool,
    fired: u32,
    /// Last swing to hit, and how often it has.
    struck: (u32, u32),
    rng: Rng,
}

impl Warden {
    pub fn new(def: WardenDef, y: f32, theta: f32, seed: u64) -> Self {
        Self {
            y,

            theta: wrap_theta(theta),
            hp: def.hp,
            mood: Mood::Dormant,
            t: 0.0,
            mark: theta,
            rings: vec![],
            beam: None,
            drops: vec![],
            vent: None,
            flash: 0.0,
            lap: 1.0,
            last: None,
            bled: 0.0,
            chained: false,
            fired: 0,
            struck: (0, 0),
            rng: Rng::new(seed ^ 0xB055),
            def,
        }
    }

    pub fn heart(&self) -> f32 {
        wrap_theta(self.theta + PI)
    }

    /// Barring the gate, awake or not.
    pub fn stands(&self) -> bool {
        !matches!(self.mood, Mood::Dying | Mood::Dead)
    }

    pub fn is_awake(&self) -> bool {
        self.stands() && self.mood != Mood::Dormant
    }

    /// 0, 1 or 2: thirds of its strength already lost.
    pub fn phase(&self) -> u32 {
        (((1.0 - self.hp / self.def.hp) * 3.0) as u32).min(2)
    }

    /// Everything quickens as it is worn down.
    fn pace(&self) -> f32 {
        self.def.pace * (1.0 + 0.14 * self.phase() as f32)
    }

    fn enter(&mut self, m: Mood) {
        self.mood = m;
        self.t = 0.0;
        self.fired = 0;
    }

    pub fn tell_time(&self, m: WardenMove) -> f32 {
        let s = match m {
            WardenMove::Slam => 0.95,
            WardenMove::Volley => 0.80,
            WardenMove::Sweep => 1.10,
            WardenMove::Rubble => 0.60,
            WardenMove::Roost => 0.90,
            WardenMove::Charge => 1.15,
            WardenMove::Toll => 0.95,
        };
        // The second of two blows comes quicker, but never without warning.
        let hurry = if self.chained { 0.72 } else { 1.0 };
        (s * hurry / self.pace()).max(0.45)
    }

    fn spent_time(m: WardenMove) -> f32 {
        match m {
            WardenMove::Slam => 1.9,
            WardenMove::Sweep | WardenMove::Charge => 2.2,
            WardenMove::Toll => 1.7,
            _ => 1.3,
        }
    }

    fn choose(&mut self) -> WardenMove {
        let last = self.last;
        let open: Vec<_> = self
            .def
            .moves
            .iter()
            .filter(|m| Some(m.0) != last || self.def.moves.len() == 1)
            .copied()
            .collect();
        let mut roll = self.rng.unit() * open.iter().map(|m| m.1).sum::<f32>();
        for (m, w) in &open {
            roll -= w;
            if roll <= 0.0 {
                return *m;
            }
        }
        open.last().map_or(WardenMove::Slam, |m| m.0)
    }

    /// Advance one step. `hunter` is the player's bearing and height, `r` the
    /// play radius of the floor.
    pub fn step(&mut self, hunter: (f32, f32), r: f32, dt: f32, out: &mut Vec<Deed>) {
        self.t += dt;

        self.flash = (self.flash - dt * 6.0).max(0.0);
        self.step_works(r, dt, out);
        let level = (hunter.1 - self.y).abs() < 7.0;
        let pace = self.pace();
        match self.mood {
            Mood::Dormant | Mood::Dead => {}
            Mood::Waking => {
                self.face(hunter.0, 1.2, dt);
                if self.t > WAKE_TIME {
                    self.enter(Mood::Stalk);
                }
            }
            Mood::Stalk => {
                self.face(hunter.0, self.def.turn * pace, dt);
                if self.t > 0.9 / pace && level && self.beam.is_none() {
                    self.chained = false;
                    self.aim(hunter.0, out);
                }
            }
            Mood::Tell(m) => {
                if self.t > self.tell_time(m) {
                    self.enter(Mood::Act(m));
                    self.strike(m, hunter.0, r, out);
                }
            }
            Mood::Act(m) => {
                if self.act(m, dt, out) {
                    // Once it is hurt, one blow may lead straight into another.
                    let odds = [0.0, 0.45, 0.75][self.phase() as usize];
                    if !self.chained && level && self.beam.is_none() && self.rng.chance(odds) {
                        self.chained = true;
                        self.aim(hunter.0, out);
                    } else {
                        self.chained = false;
                        self.enter(Mood::Spent(m));
                    }
                }
            }
            Mood::Recoil => {
                self.face(hunter.0, RECOIL_TURN, dt);
                if self.t > RECOIL_TIME {
                    self.enter(Mood::Stalk);
                }
            }
            Mood::Spent(m) => {
                if self.t > Self::spent_time(m) / pace.max(1.0) {
                    self.enter(Mood::Stalk);
                }
            }
            Mood::Dying => {
                if self.t > DEATH_TIME {
                    self.enter(Mood::Dead);
                }
            }
        }
    }

    /// Settle on a blow, and on where it will land.
    fn aim(&mut self, hunter: f32, out: &mut Vec<Deed>) {
        let m = self.choose();
        self.last = Some(m);
        // As far round toward the hunter as an arm can reach.
        let off = delta_theta(self.theta, hunter).clamp(-REACH, REACH);
        self.mark = wrap_theta(self.theta + off);
        self.lap = if off >= 0.0 { 1.0 } else { -1.0 };
        self.enter(Mood::Tell(m));
        out.push(Deed::Tell(m));
    }

    /// The heart is shut, and a blow there does no more than on the plate.
    pub fn is_shut(&self) -> bool {
        self.mood == Mood::Recoil
    }

    fn face(&mut self, to: f32, speed: f32, dt: f32) {
        let d = delta_theta(self.theta, to);
        self.theta = wrap_theta(self.theta + d.clamp(-speed * dt, speed * dt));
    }

    /// The instant a blow is let go.
    fn strike(&mut self, m: WardenMove, hunter: f32, r: f32, out: &mut Vec<Deed>) {
        match m {
            WardenMove::Slam => {
                out.push(Deed::Impact(self.mark));
                self.rings.push(Ring {
                    theta: self.mark,
                    front: 0.0,
                });
                if self.phase() == 2 {
                    // A second ring follows close behind.
                    self.rings.push(Ring {
                        theta: self.mark,
                        front: -RING_SPEED * 0.75 / r,
                    });
                }
            }
            WardenMove::Toll => {
                for k in 0..3 {
                    self.rings.push(Ring {
                        theta: self.theta,
                        front: -RING_SPEED * 0.80 / r * k as f32,
                    });
                }
                out.push(Deed::Impact(self.theta));
            }
            WardenMove::Sweep => {
                self.beam = Some(Beam {
                    theta: wrap_theta(self.theta + self.lap * 0.5),
                    dir: self.lap,
                    swept: 0.0,
                });
                out.push(Deed::BeamOn);
            }
            WardenMove::Rubble => {
                let n = 4 + 2 * self.phase();
                for k in 0..n {
                    // One where the hunter stands, the rest to either side.
                    let side = if k % 2 == 0 { 1.0 } else { -1.0 };
                    let off = side * (k as f32 * 0.5).ceil() * 3.1 / r;
                    self.drops.push(Drop {
                        theta: wrap_theta(hunter + off),
                        t: -0.10 * k as f32,
                    });
                }
            }
            WardenMove::Volley | WardenMove::Roost | WardenMove::Charge => {}
        }
    }

    /// Carry on with a blow; true once it is finished.
    fn act(&mut self, m: WardenMove, dt: f32, out: &mut Vec<Deed>) -> bool {
        match m {
            WardenMove::Slam | WardenMove::Rubble => self.t > 0.25,
            WardenMove::Toll => self.t > 1.6,
            WardenMove::Sweep => self.beam.is_none(),
            WardenMove::Volley => {
                let n = 3 + self.phase();
                let due = (self.t / 0.42) as u32 + 1;
                if self.fired < due.min(n) {
                    self.fired += 1;
                    let dir = if self.fired.is_multiple_of(2) {
                        -1.0
                    } else {
                        1.0
                    };
                    out.push(Deed::Bolt(dir * self.lap));
                }
                self.fired >= n && self.t > n as f32 * 0.42
            }
            WardenMove::Roost => {
                if self.fired == 0 {
                    self.fired = 1;
                    for s in [-1.0, 1.0] {
                        out.push(Deed::Summon(wrap_theta(self.theta + s * 0.45)));
                    }
                }
                self.t > 0.5
            }
            WardenMove::Charge => {
                let speed = 1.75 * self.pace();
                self.theta = wrap_theta(self.theta + self.lap * speed * dt);
                self.t * speed > TAU
            }
        }
    }

    /// Rings, beams and stones carry on whatever the Warden itself is doing.
    fn step_works(&mut self, r: f32, dt: f32, out: &mut Vec<Deed>) {
        for ring in &mut self.rings {
            ring.front += RING_SPEED / r * dt;
        }
        self.rings.retain(|x| x.front < PI);
        let speed = 1.45 * self.pace();
        if let Some(b) = &mut self.beam {
            b.theta = wrap_theta(b.theta + b.dir * speed * dt);
            b.swept += speed * dt;
            if b.swept > TAU * 1.08 {
                self.beam = None;
            }
        }
        for d in &mut self.drops {
            let before = d.t;
            d.t += dt;
            if before < DROP_TIME && d.t >= DROP_TIME {
                out.push(Deed::Impact(d.theta));
            }
        }
        self.drops.retain(|d| d.t < DROP_TIME + 0.25);
        if let Some((theta, t)) = &mut self.vent {
            let before = *t;
            *t += dt;
            if before < VENT_TIME && *t >= VENT_TIME {
                out.push(Deed::Vent(*theta));
            }
            if *t > VENT_TIME + 0.35 {
                self.vent = None;
            }
        }
        if !self.stands() {
            self.vent = None;
            (self.rings, self.drops) = (vec![], vec![]);
            self.beam = None;
        }
    }

    /// Does anything it is doing touch the hunter this step? Returns the side
    /// to be thrown toward.
    pub fn hits(&self, body: &CylAabb, r: f32, dt: f32) -> Option<f32> {
        if !self.stands() {
            return None;
        }
        let (theta, half) = (body.theta, body.half_theta);
        let feet = body.y_min - self.y;
        if !(-1.0..8.0).contains(&feet) {
            return None;
        }
        let across = |t: f32| delta_theta(t, theta);
        let near = |t: f32, w: f32| across(t).abs() < half + w / r;
        for ring in self.rings.iter().filter(|x| x.front > 0.0) {
            let thick = 0.35 / r + RING_SPEED / r * dt;
            let gap = (across(ring.theta).abs() - ring.front).abs();
            if feet < RING_HEIGHT && gap < half + thick {
                return Some(across(ring.theta).signum());
            }
        }
        if let Some(b) = self.beam
            && feet < BEAM_HEIGHT
            && near(b.theta, 0.35)
        {
            return Some(b.dir);
        }
        if let Some((at, t)) = self.vent
            && (VENT_TIME..VENT_TIME + 0.12).contains(&t)
            && near(at, VENT_REACH)
            && feet < 3.0
        {
            return Some(if across(at) >= 0.0 { 1.0 } else { -1.0 });
        }
        for d in &self.drops {
            let landing = (DROP_TIME..DROP_TIME + 0.12).contains(&d.t);
            if landing && near(d.theta, 0.9) && feet < 3.2 {
                return Some(across(d.theta).signum());
            }
        }
        match self.mood {
            Mood::Act(WardenMove::Slam) if self.t < 0.12 => {
                (near(self.mark, FIST) && feet < 3.0).then(|| across(self.mark).signum())
            }
            Mood::Act(WardenMove::Charge) => {
                (near(self.theta, BULK) && feet < CHARGE_HEIGHT).then_some(self.lap)
            }
            _ => None,
        }
    }

    /// Seconds until the next thing the hunter at `theta` has to jump arrives,
    /// for the bot.
    pub fn next_jump(&self, theta: f32, r: f32) -> Option<f32> {
        let rings = self.rings.iter().map(|x| {
            let gap = delta_theta(x.theta, theta).abs() - x.front;
            (gap, RING_SPEED / r)
        });
        let ahead = |at: f32, dir: f32| wrap_theta((theta - at) * dir);
        let beam = self
            .beam
            .map(|b| (ahead(b.theta, b.dir), 1.45 * self.pace()));
        let charge = (self.mood == Mood::Act(WardenMove::Charge))
            .then(|| (ahead(self.theta, self.lap) - BULK / r, 1.75 * self.pace()));
        rings
            .chain(beam)
            .chain(charge)
            .filter(|(gap, _)| *gap > -0.02)
            .map(|(gap, v)| gap / v)
            .min_by(f32::total_cmp)
    }

    // --- Being hurt -----------------------------------------------------------

    fn part_box(&self, p: Part, r: f32) -> Option<CylAabb> {
        let y = self.y;
        match p {
            Part::Heart => Some(CylAabb::new(self.heart(), 1.0 / r, y + 0.3, y + 3.0)),
            Part::Plate => Some(CylAabb::new(self.theta, 1.5 / r, y + 0.6, y + 4.4)),
            Part::Hand => matches!(
                self.mood,
                Mood::Act(WardenMove::Slam) | Mood::Spent(WardenMove::Slam)
            )
            .then(|| CylAabb::new(self.mark, 1.1 / r, y, y + 2.2)),
        }
    }

    /// The best thing a blow covering `area` would land on.
    pub fn struck_part(&self, area: &CylAabb, r: f32) -> Option<(Part, f32)> {
        if !self.is_awake() || self.mood == Mood::Waking {
            return None;
        }
        [Part::Heart, Part::Hand, Part::Plate]
            .into_iter()
            .find_map(|p| {
                let b = self.part_box(p, r)?;
                b.overlaps(area).then_some((p, b.theta))
            })
    }

    /// Whether swing `id` may hurt it again, having `due` bites so far.
    pub fn may_hit(&mut self, id: u32, due: u32) -> bool {
        let times = if self.struck.0 == id {
            self.struck.1
        } else {
            0
        };
        if times < due {
            self.struck = (id, times + 1);
        }
        times < due
    }

    /// Take a blow. Returns the damage done.
    pub fn wound(&mut self, part: Part, amount: f32, out: &mut Vec<Deed>) -> f32 {
        if !self.stands() {
            return 0.0;
        }
        let before = self.phase();
        let done = amount
            * match part {
                Part::Heart if self.is_shut() => PLATE,
                Part::Heart => HEART,
                Part::Hand => HAND,
                Part::Plate => PLATE,
            };
        self.hp -= done;
        self.flash = if part == Part::Plate { 0.35 } else { 1.0 };
        if self.hp <= 0.0 {
            self.hp = 0.0;
            self.enter(Mood::Dying);
            out.push(Deed::Fallen);
        } else {
            if self.phase() > before {
                out.push(Deed::Roar);
            }
            if part == Part::Heart && !self.is_shut() {
                self.bled += done;
            }
            if self.bled >= self.def.hp * OPENING {
                self.recoil(out);
            }
        }
        done
    }

    /// Slam the heart shut, vent whoever was at it, and whip round.
    fn recoil(&mut self, out: &mut Vec<Deed>) {
        self.bled = 0.0;
        let at = self.heart();
        self.vent = Some((at, 0.0));
        self.enter(Mood::Recoil);
        out.push(Deed::Recoil(at));
    }

    // --- For drawing ------------------------------------------------------------

    /// 0..1: how far a raised fist has come down.
    pub fn swing(&self) -> f32 {
        match self.mood {
            Mood::Tell(_) => 0.0,
            Mood::Act(_) => smoothstep(0.0, 0.07, self.t),
            Mood::Spent(m) => {
                let end = Self::spent_time(m) / self.pace().max(1.0);
                1.0 - smoothstep(end - 0.5, end, self.t)
            }
            _ => 0.0,
        }
    }

    /// 0..1 progress of the wind-up.
    pub fn charge(&self) -> f32 {
        match self.mood {
            Mood::Tell(m) => (self.t / self.tell_time(m)).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }

    /// 0 folded away, 1 fully unfolded.
    pub fn unfolded(&self) -> f32 {
        match self.mood {
            Mood::Dormant => 0.0,
            Mood::Waking => smoothstep(0.0, WAKE_TIME * 0.8, self.t),
            Mood::Dying => 1.0 - 0.6 * smoothstep(0.4, DEATH_TIME, self.t),
            Mood::Dead => 0.0,
            _ => 1.0,
        }
    }

    pub fn wake(&mut self, out: &mut Vec<Deed>) {
        if self.mood == Mood::Dormant {
            self.enter(Mood::Waking);
            out.push(Deed::Wake);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 120.0;
    const R: f32 = 15.0;

    fn warden(moves: &[WardenMove]) -> Warden {
        let def = WardenDef {
            name: "Test".into(),
            shape: WardenShape::Ossuary,
            hp: 90.0,
            pace: 1.0,
            turn: 0.5,
            moves: moves.iter().map(|m| (*m, 1.0)).collect(),
        };
        let mut w = Warden::new(def, 50.0, 1.0, 3);
        let mut out = vec![];
        w.wake(&mut out);
        assert_eq!(out, [Deed::Wake]);
        w
    }

    fn body(theta: f32, feet: f32) -> CylAabb {
        CylAabb::new(theta, 0.3 / R, 50.0 + feet, 51.7 + feet)
    }

    /// Run until `f` says stop, or give up.
    fn until(w: &mut Warden, hunter: f32, f: impl Fn(&Warden) -> bool) -> Vec<Deed> {
        let mut out = vec![];
        for _ in 0..4000 {
            if f(w) {
                return out;
            }
            w.step((hunter, 50.0), R, DT, &mut out);
        }
        panic!("never happened; in {:?}", w.mood);
    }

    #[test]
    fn it_faces_the_hunter_but_not_while_it_is_committed() {
        let mut w = warden(&[WardenMove::Slam]);
        until(&mut w, 2.0, |w| matches!(w.mood, Mood::Tell(_)));
        assert!(delta_theta(w.theta, 2.0).abs() < 0.3);
        assert!((delta_theta(w.heart(), w.theta).abs() - PI).abs() < 1e-3);
        let face = w.theta;
        // Slip round behind it while the blow is falling.
        until(&mut w, 4.5, |w| matches!(w.mood, Mood::Spent(_)));
        assert_eq!(w.theta, face, "still facing where the hunter was");
    }

    #[test]
    fn rings_run_right_round_and_can_be_jumped() {
        let mut w = warden(&[WardenMove::Slam]);
        until(&mut w, 1.0, |w| !w.rings.is_empty());
        let far = w.mark + 2.6;
        let (mut low, mut high) = (false, false);
        let mut out = vec![];
        // Until the first ring has gone by; the next blow comes soon after.
        while w.rings.first().is_some_and(|x| x.front < 2.8) {
            w.step((far, 50.0), R, DT, &mut out);
            low |= w.hits(&body(far, 0.0), R, DT).is_some();
            high |= w.hits(&body(far, 1.2), R, DT).is_some();
        }
        assert!(low && !high);
    }

    #[test]
    fn the_beam_sweeps_a_whole_lap() {
        let mut w = warden(&[WardenMove::Sweep]);
        until(&mut w, 1.0, |w| w.beam.is_some());
        let mut touched = [false; 12];
        let mut out = vec![];
        while w.beam.is_some() {
            w.step((1.0, 50.0), R, DT, &mut out);
            for (i, t) in touched.iter_mut().enumerate() {
                let at = TAU * i as f32 / 12.0;
                *t |= w.hits(&body(at, 0.0), R, DT).is_some();
                assert!(w.hits(&body(at, 1.6), R, DT).is_none(), "too tall");
            }
        }
        assert!(touched.iter().all(|t| *t), "{touched:?}");
    }

    #[test]
    fn the_heart_is_the_place_to_strike() {
        let mut out = vec![];
        let mut hurt = |at: fn(&Warden) -> f32| {
            let mut w = warden(&[WardenMove::Volley]);
            until(&mut w, 1.0, |w| w.mood == Mood::Stalk);
            let area = CylAabb::new(at(&w), 1.0 / R, 50.8, 52.0);
            let (part, _) = w.struck_part(&area, R).expect("a hit");
            (part, w.wound(part, 2.0, &mut out))
        };
        let (front, back) = (hurt(|w| w.theta), hurt(|w| w.heart()));
        assert_eq!((front.0, back.0), (Part::Plate, Part::Heart));
        assert!(back.1 > front.1 * 5.0);
    }

    #[test]
    fn a_stuck_fist_is_open_and_thirds_make_it_roar() {
        let mut w = warden(&[WardenMove::Slam]);
        until(&mut w, 1.0, |w| matches!(w.mood, Mood::Spent(_)));
        let area = CylAabb::new(w.mark, 0.5 / R, 50.2, 51.0);
        // Its own chest is right behind the fist here, and worth less.
        assert_eq!(w.struck_part(&area, R).unwrap().0, Part::Hand);
        let mut out = vec![];
        w.wound(Part::Hand, 31.0, &mut out);
        assert!(!w.is_shut(), "only the heart can be shut");
        assert_eq!((out.as_slice(), w.phase()), (&[Deed::Roar][..], 1));
        w.wound(Part::Heart, 100.0, &mut out);
        assert_eq!(out.last(), Some(&Deed::Fallen));
        assert!(!w.stands() && w.struck_part(&area, R).is_none());
        until(&mut w, 1.0, |w| w.mood == Mood::Dead);
    }

    #[test]
    fn too_much_at_once_shuts_the_heart_and_brings_it_round() {
        let mut w = warden(&[WardenMove::Volley]);
        until(&mut w, 1.0, |w| w.mood == Mood::Stalk);
        let hunter = w.heart();
        let mut out = vec![];
        while !w.is_shut() {
            assert!(out.is_empty());
            w.wound(Part::Heart, 1.0, &mut out);
        }
        assert_eq!(out, [Deed::Recoil(hunter)]);
        let lost = 1.0 - w.hp / w.def.hp;
        assert!((0.14..0.20).contains(&lost), "lost {lost}");
        assert!(w.wound(Part::Heart, 4.0, &mut out) < 1.5, "still open");
        // There is time to get clear of it, but not to stand there.
        let (mut burnt, mut clear, mut t) = (None, true, 0.0);
        while w.mood != Mood::Stalk {
            w.step((hunter, 50.0), R, DT, &mut out);
            t += DT;
            if w.hits(&body(hunter, 0.0), R, DT).is_some() && burnt.is_none() {
                burnt = Some(t);
            }
            clear &= w.hits(&body(hunter + 3.0 / R, 0.0), R, DT).is_none();
        }
        assert!(burnt.is_some_and(|t| t > 0.5) && clear, "{burnt:?} {clear}");
        // And it ends up facing the hunter.
        assert!(delta_theta(w.theta, hunter).abs() < 0.1);
        assert!(!w.is_shut());
    }

    #[test]
    fn a_hurt_warden_follows_one_blow_with_another() {
        let mut w = warden(&[WardenMove::Slam, WardenMove::Volley]);
        let mut chained = |hp: f32| {
            w.hp = w.def.hp * hp;
            let (mut runs, mut seen) = (0, 0);
            for _ in 0..12 {
                until(&mut w, 1.0, |w| matches!(w.mood, Mood::Act(_)));
                until(&mut w, 1.0, |w| !matches!(w.mood, Mood::Act(_)));
                seen += 1;
                runs += matches!(w.mood, Mood::Tell(_)) as u32;
                until(&mut w, 1.0, |w| !matches!(w.mood, Mood::Spent(_)));
            }
            (runs, seen)
        };
        assert_eq!(chained(1.0).0, 0, "fresh, it takes its time");
        let (runs, seen) = chained(0.2);
        assert!(runs >= 3 && runs < seen, "{runs} of {seen}");
    }

    #[test]
    fn every_move_ends_and_warns_first() {
        use WardenMove::*;
        for m in [Slam, Volley, Sweep, Rubble, Roost, Charge, Toll] {
            let mut w = warden(&[m]);
            until(&mut w, 1.0, |w| w.mood == Mood::Tell(m));
            assert!(w.tell_time(m) >= 0.5, "{m:?} gives no warning");
            let deeds = until(&mut w, 1.0, |w| w.mood == Mood::Spent(m));
            let bolts = deeds.iter().filter(|d| matches!(d, Deed::Bolt(_))).count();
            assert_eq!(bolts, if m == Volley { 3 } else { 0 });
            until(&mut w, 1.0, |w| w.mood == Mood::Stalk);
        }
    }
}
