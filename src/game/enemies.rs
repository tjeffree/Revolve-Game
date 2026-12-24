//! Enemy behaviour. Every attack follows the same contract: a clear windup,
//! a committed strike that can be dodged, and a recovery that can be
//! punished.

use crate::game::physics::{Body, play_radius};
use crate::game::platforms::Course;
use crate::game::props::PropKind;
use crate::game::stage::{EnemyKind, EnemySpawn};
use crate::math::cylindrical::{CylAabb, TowerProfile, delta_theta, wrap_theta};
use crate::math::{approach, damp};
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicU32, Ordering};

mod classes;
pub use classes::{Act, Craft, LURE, Told};

/// Seconds a paladin has to sing before anyone is healed.
const LITANY_TIME: f32 = 1.6;

/// Enemies farther than this above or below the player sleep.
const ACTIVE_RANGE: f32 = 20.0;
pub const TURRET_BEAM: f32 = 11.0;
const LUNGE_SPEED: f32 = 13.5;
const BOLT_SPEED: f32 = 9.5;
const SWEEP: f32 = 1.25;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mood {
    /// Patrolling, hovering or scanning.
    Idle,
    Windup,
    Strike,
    Recover,
    Stagger,
}

#[derive(Debug, Clone)]
pub struct Enemy {
    /// Its own for life; its place in the list is not.
    pub id: u32,
    pub kind: EnemyKind,
    pub body: Body,
    pub prev: (f32, f32),
    home: (f32, f32),
    /// Patrol limits as offsets from home, in radians.
    leash: f32,
    pub hp: f32,
    pub max_hp: f32,
    pub facing: f32,
    pub mood: Mood,
    /// Seconds spent in the current mood.
    pub timer: f32,
    pub flash: f32,
    pub burn: f32,
    /// Aim direction (radians, 0 = down, positive toward +theta).
    pub aim: f32,
    sweep_dir: f32,
    /// Id of the last player swing that hit, and how many times it has.
    pub struck: (u32, u32),
    pub clock: f32,
    /// Telegraphs shorten slightly with altitude.
    haste: f32,
    cooldown: f32,
    /// Bolted to the wall until the player comes this close (metres).
    pub asleep: Option<f32>,
    /// Platform a guard was posted on.
    pub ledge: Option<u32>,
    pub craft: Craft,
}

/// What an enemy did this step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    /// A sleeping statue has torn itself off the wall.
    Wake,
    Telegraph,
    Lunge,
    /// Fire a bolt with this velocity (m/s along the wall and up).
    Shoot {
        vx: f32,
        vy: f32,
    },
    BeamOn,
    /// Throw down a cloud of soot.
    Smoke,
    /// Call a light down on where the hunter stands.
    Judge,
    /// Begin a litany, and finish one.
    Chant,
    Mend,
    /// Drop an ember, startled out of a litany.
    Spill,
    Summon,
    Hex {
        vx: f32,
        vy: f32,
    },
    /// An arrow toward this side, all the way round.
    Loose {
        dir: f32,
    },
    /// Reached the ember it was after.
    Snatch,
    /// A beat of the bar has gone by.
    Beat(u8),
    /// The faintest click from something that should not have clockwork in it.
    Tick,
}

impl Enemy {
    pub fn spawn(s: &EnemySpawn, stage: usize, course: &Course, profile: &TowerProfile) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        // An imp is one blow on any stratum.
        let scale = match s.kind {
            EnemyKind::Imp => 1.0,
            _ => 1.0 + 0.30 * stage as f32,
        };
        let (hp, half_w, height) = match s.kind {
            EnemyKind::Halberdier => (6.0, 0.55, 2.0),
            EnemyKind::Gargoyle => (4.0, 0.60, 1.2),
            EnemyKind::Turret => (5.0, 0.65, 1.5),
            EnemyKind::Sootcloak => (6.0, 0.50, 1.6),
            EnemyKind::Votary => (13.0, 0.72, 2.3),
            EnemyKind::Binder => (8.0, 0.50, 2.2),
            EnemyKind::Imp => (1.5, 0.36, 0.8),
            EnemyKind::HollowWalker => (11.0, 0.60, 2.2),
            EnemyKind::Archer => (4.0, 0.55, 1.6),
            EnemyKind::Carillonneur => (8.0, 0.60, 1.7),
            EnemyKind::FalseEmber => (5.0, 0.40, 0.9),
        };
        let r = play_radius(profile, s.y);
        // Guards patrol the ledge they were posted on.
        let mut leash = 3.0 / r;
        let mut theta = s.theta;
        let mut ledge = None;
        if s.kind.walks()
            && let Some((id, p)) = course.platforms.iter().enumerate().find(|(_, p)| {
                !p.is_wall()
                    && (p.home.y_max - s.y).abs() < 0.3
                    && !p.terrace
                    && p.home.contains_theta(s.theta)
            })
        {
            theta = p.home.theta;
            ledge = Some(id as u32);
            leash = (p.home.half_theta - (half_w + 0.15) / r).max(0.0);
        }
        let mut e = Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            kind: s.kind,
            body: Body {
                theta: wrap_theta(theta),
                y: s.y,
                half_w,
                height,
                vx: 0.0,
                vy: 0.0,
            },
            prev: (wrap_theta(theta), s.y),
            home: (wrap_theta(theta), s.y),
            leash,
            hp: hp * scale,
            max_hp: hp * scale,
            facing: 1.0,
            mood: Mood::Idle,
            timer: 0.0,
            flash: 0.0,
            burn: 0.0,
            aim: 0.0,
            sweep_dir: 1.0,
            struck: (0, 0),
            clock: s.theta * 7.0,
            haste: (1.0 - 0.05 * stage as f32).max(0.6),
            cooldown: 0.8,
            asleep: s.asleep,
            ledge,
            craft: Craft::default(),
        };
        e.train(stage, course);
        e
    }

    /// Shift it, post and all: its ledge moved, or the tower turned past it.
    pub fn ride(&mut self, dtheta: f32, dy: f32) {
        self.body.theta = wrap_theta(self.body.theta + dtheta);
        self.home.0 = wrap_theta(self.home.0 + dtheta);
        self.body.y += dy;
        self.home.1 += dy;
    }

    /// On the wing, so nothing the tower does moves it.
    pub fn is_adrift(&self) -> bool {
        match self.kind {
            EnemyKind::Gargoyle => self.asleep.is_none(),
            // Pretends to be fixed to the tower, but is not.
            EnemyKind::Imp | EnemyKind::FalseEmber => true,
            _ => false,
        }
    }

    /// A false ember that nobody has seen through yet.
    pub fn is_lure(&self) -> bool {
        self.kind == EnemyKind::FalseEmber && self.asleep.is_some()
    }

    /// Fights hand to hand, so thorns can answer it.
    pub fn is_melee(&self) -> bool {
        !matches!(
            self.kind,
            EnemyKind::Turret | EnemyKind::Gargoyle | EnemyKind::Archer
        )
    }

    /// Free to attack: rested, and on the beat if somebody is conducting.
    fn ready(&self) -> bool {
        match self.craft.told.beat {
            Some(k) => k > 0.86 && self.cooldown < 1.2,
            None => self.cooldown == 0.0,
        }
    }

    #[cfg(test)]
    pub fn hold_fire(&mut self, secs: f32) {
        self.cooldown = secs;
    }

    /// The ground has lurched under its feet.
    pub fn unbalance(&mut self) {
        // A knight that size only loses the thread of what it was singing.
        self.falter();
        let standing = self.kind.walks() && self.kind != EnemyKind::Votary;
        if standing && !matches!(self.mood, Mood::Stagger | Mood::Strike) {
            self.enter(Mood::Stagger);
        }
    }

    pub fn aabb(&self, profile: &TowerProfile) -> CylAabb {
        self.body.aabb(play_radius(profile, self.body.y))
    }

    fn enter(&mut self, m: Mood) {
        self.mood = m;
        self.timer = 0.0;
    }

    pub fn windup_time(&self) -> f32 {
        self.haste
            * match (self.kind, self.craft.act) {
                (EnemyKind::Halberdier, _) => 0.58,
                (EnemyKind::Gargoyle, _) => 0.68,
                (EnemyKind::Turret, _) => 0.95,
                // The light lands when it lands, however high the tower.
                (_, Act::Judge) => return crate::game::world::STRIKE_TIME,
                (_, Act::Smoke) => 0.70,
                (_, Act::Cut) => 0.80,
                (_, Act::Litany) => 0.80,
                (_, Act::Bind) => 1.10,
                (_, Act::Hex) => 0.85,
                (EnemyKind::Votary, _) => 0.80,
                (EnemyKind::HollowWalker, _) => 0.95,
                (EnemyKind::Archer, _) => 0.90,
                _ => 0.78,
            }
    }

    /// 0..1 progress of the windup, for telegraph visuals.
    pub fn charge(&self) -> f32 {
        if self.mood == Mood::Windup {
            (self.timer / self.windup_time()).clamp(0.0, 1.0)
        } else {
            self.conducts().unwrap_or(0.0)
        }
    }

    /// A raised shield stops shots from the front while on guard.
    pub fn blocks(&self, shot_vx: f32) -> bool {
        let guarded = match self.kind {
            EnemyKind::Halberdier | EnemyKind::Votary => self.mood == Mood::Idle,
            // There is nothing in there to hit until it has reached out.
            EnemyKind::HollowWalker => !matches!(self.mood, Mood::Recover | Mood::Stagger),
            _ => false,
        };
        guarded && shot_vx * self.facing < 0.0
    }

    /// Share of a blade's bite that gets past a raised shield. `dir` is the
    /// way the blow is travelling.
    pub fn past_guard(&self, dir: f32) -> f32 {
        let held = self.mood == Mood::Idle && dir * self.facing < 0.0;
        match self.kind {
            EnemyKind::Votary if held => 0.35,
            // The first stratum's guards have yet to learn how to use theirs.
            EnemyKind::Halberdier if held && self.craft.tier > 0 => 0.60,
            _ => 1.0,
        }
    }

    /// Apply damage. Returns true if this killed it.
    pub fn damage(&mut self, amount: f32, knock: f32) -> bool {
        self.asleep = None;
        self.hp -= amount;
        self.flash = 1.0;
        if self.flinch(amount, knock) {
            return self.hp <= 0.0;
        }
        // Heavy hits interrupt; a lunge in progress cannot be stopped.
        if self.kind != EnemyKind::Turret && self.mood != Mood::Strike {
            self.body.vx = knock;
            if amount >= 1.5 {
                self.enter(Mood::Stagger);
            }
        }
        self.hp <= 0.0
    }

    pub fn step(&mut self, player: &Body, profile: &TowerProfile, dt: f32, out: &mut Vec<Action>) {
        self.prev = (self.body.theta, self.body.y);
        self.flash = (self.flash - dt * 7.0).max(0.0);
        if (player.y - self.body.y).abs() > ACTIVE_RANGE {
            return;
        }
        self.clock += dt;
        self.timer += dt;
        self.cooldown = (self.cooldown - dt).max(0.0);
        if self.burn > 0.0 {
            let tick = dt.min(self.burn);
            self.burn -= tick;
            self.hp -= tick;
        }
        let r = play_radius(profile, self.body.y);
        let dx = delta_theta(self.body.theta, player.theta) * r;
        let dy = player.centre_y() - self.body.centre_y();
        if let Some(near) = self.asleep {
            if dx.hypot(dy) > near {
                let second = self.clock.floor() != (self.clock - dt).floor();
                if self.is_lure() && second && dx.hypot(dy) < 7.0 {
                    out.push(Action::Tick);
                }
                return;
            }
            // A clear start before it can do anything.
            self.asleep = None;
            if self.kind == EnemyKind::FalseEmber {
                self.cooldown = 0.0;
            } else {
                self.cooldown = 1.1;
                out.push(Action::Wake);
            }
        }
        if !self.gather_wits(dt, out) {
            return;
        }
        match self.kind {
            EnemyKind::Halberdier => self.halberdier(dx, dy, r, dt, out),
            EnemyKind::Gargoyle => self.gargoyle(dx, dy, r, dt, out),
            EnemyKind::Turret => self.turret(dx, dy, dt, out),
            EnemyKind::Sootcloak => self.sootcloak(dx, dy, r, dt, out),
            EnemyKind::Votary => self.votary(dx, dy, r, dt, out),
            EnemyKind::Binder => self.binder(dx, dy, dt, out),
            EnemyKind::Imp => self.imp(dx, dy, r, dt, out),
            EnemyKind::HollowWalker => self.walker(dx, dy, r, dt, out),
            EnemyKind::Archer => self.archer(dx, dy, dt, out),
            EnemyKind::Carillonneur => self.carillonneur(dx, dy, r, dt, out),
            EnemyKind::FalseEmber => self.false_ember(dx, dy, r, dt, out),
        }
    }

    /// Move, but never leave the ledge; turn round at its ends on patrol.
    fn keep_post(&mut self, sees: bool, r: f32, dt: f32) {
        self.body.theta = wrap_theta(self.body.theta + self.body.vx * dt / r);
        let off = delta_theta(self.home.0, self.body.theta);
        if off.abs() > self.leash {
            self.body.theta = wrap_theta(self.home.0 + self.leash * off.signum());
            if self.mood == Mood::Idle && !sees {
                self.facing = -off.signum();
            }
            self.body.vx = 0.0;
        }
    }

    fn halberdier(&mut self, dx: f32, dy: f32, r: f32, dt: f32, out: &mut Vec<Action>) {
        let sees = dx.abs() < 8.5 && dy.abs() < 2.2;
        match self.mood {
            Mood::Idle => {
                if sees {
                    self.facing = dx.signum();
                    let speed = if dx.abs() > 3.6 {
                        3.4 * self.facing
                    } else {
                        0.0
                    };
                    self.body.vx = approach(self.body.vx, speed, 24.0 * dt);
                    if dx.abs() < 4.8 && self.ready() {
                        self.enter(Mood::Windup);
                        out.push(Action::Telegraph);
                    }
                } else {
                    self.body.vx = approach(self.body.vx, 1.7 * self.facing, 12.0 * dt);
                }
            }
            Mood::Windup => {
                // Coil back slightly; facing is locked in, so it can be baited.
                self.body.vx = approach(self.body.vx, -0.7 * self.facing, 30.0 * dt);
                if self.timer > self.windup_time() {
                    self.enter(Mood::Strike);
                    self.body.vx = LUNGE_SPEED * self.facing;
                    out.push(Action::Lunge);
                }
            }
            Mood::Strike => {
                if self.timer > 0.26 {
                    self.enter(Mood::Recover);
                }
            }
            Mood::Recover | Mood::Stagger => {
                self.body.vx = approach(self.body.vx, 0.0, 60.0 * dt);
                let rest = if self.mood == Mood::Recover {
                    0.85
                } else {
                    0.34
                };
                if self.timer > rest {
                    self.cooldown = 0.45;
                    self.enter(Mood::Idle);
                }
            }
        }
        self.keep_post(sees, r, dt);
    }

    fn gargoyle(&mut self, dx: f32, dy: f32, r: f32, dt: f32, out: &mut Vec<Action>) {
        let near = dx.abs() < 13.0 && dy.abs() < 9.0;
        let (mut want_x, mut want_y) = (0.0, 0.0);
        if near && self.mood != Mood::Stagger {
            self.facing = dx.signum();
            // Hold a firing perch up and to one side of the hunter.
            want_x = (dx - 5.2 * dx.signum()).clamp(-4.0, 4.0);
            want_y = (dy + 2.0).clamp(-3.0, 3.0);
        } else if !near {
            let back = delta_theta(self.body.theta, self.home.0) * r;
            want_x = back.clamp(-2.0, 2.0);
            want_y = (self.home.1 - self.body.y).clamp(-2.0, 2.0);
        }
        // Stay in the neighbourhood of the perch it guards.
        let strayed = self.body.y - self.home.1;
        want_y -= (strayed.abs() - 5.0).max(0.0) * strayed.signum() * 2.0;
        want_y += (self.clock * 2.6).sin() * 0.6;
        let still = if self.mood == Mood::Windup { 0.25 } else { 1.0 };
        self.body.vx = damp(self.body.vx, want_x * 0.85 * still, 2.6, dt);
        self.body.vy = damp(self.body.vy, want_y * 0.9 * still, 2.8, dt);
        self.body.theta = wrap_theta(self.body.theta + self.body.vx * dt / r);
        self.body.y += self.body.vy * dt;

        self.aim = dx.atan2(-dy);
        match self.mood {
            Mood::Idle if near && self.ready() => {
                self.enter(Mood::Windup);
                out.push(Action::Telegraph);
            }
            Mood::Windup if self.timer > self.windup_time() => {
                let d = (dx * dx + dy * dy).sqrt().max(0.1);
                out.push(Action::Shoot {
                    vx: dx / d * BOLT_SPEED,
                    vy: dy / d * BOLT_SPEED,
                });
                // Recoil.
                self.body.vx -= dx / d * 3.0;
                self.cooldown = 1.9 * self.haste;
                self.enter(Mood::Recover);
            }
            Mood::Recover if self.timer > 0.4 => self.enter(Mood::Idle),
            Mood::Stagger if self.timer > 0.45 => {
                self.cooldown = self.cooldown.max(0.6);
                self.enter(Mood::Idle);
            }
            _ => {}
        }
    }

    fn turret(&mut self, dx: f32, dy: f32, dt: f32, out: &mut Vec<Action>) {
        let to = dx.atan2(-dy);
        let near = dx * dx + dy * dy < TURRET_BEAM * TURRET_BEAM;
        let turn = |from: f32, to: f32| delta_theta(wrap_theta(from), wrap_theta(to));
        match self.mood {
            Mood::Idle => {
                // Track lazily, settling just to one side of the target so the
                // sweep has somewhere to go.
                if near {
                    let off = turn(self.aim, to - self.sweep_dir * SWEEP * 0.5);
                    self.aim += off.clamp(-1.6 * dt, 1.6 * dt);
                    if self.ready() && off.abs() < 0.12 {
                        self.enter(Mood::Windup);
                        out.push(Action::Telegraph);
                    }
                } else {
                    self.aim += (self.clock * 0.6).sin() * 0.4 * dt;
                }
            }
            // The aim is frozen during the warning: read it and move.
            Mood::Windup => {
                if self.timer > self.windup_time() {
                    self.enter(Mood::Strike);
                    out.push(Action::BeamOn);
                }
            }
            Mood::Strike => {
                self.aim += self.sweep_dir * SWEEP / 1.05 * dt;
                if self.timer > 1.05 {
                    self.sweep_dir = -self.sweep_dir;
                    self.enter(Mood::Recover);
                }
            }
            Mood::Recover | Mood::Stagger => {
                if self.timer > 0.9 {
                    self.cooldown = 1.3 * self.haste;
                    self.enter(Mood::Idle);
                }
            }
        }
        self.aim = self.aim.rem_euclid(TAU);
        self.facing = if self.aim.sin() >= 0.0 { 1.0 } else { -1.0 };
    }

    /// Muzzle position as `(metres right, metres up)` from the feet centre.
    pub fn muzzle(&self) -> (f32, f32) {
        match self.kind {
            EnemyKind::Turret => (
                self.aim.sin() * 0.85,
                self.body.height * 0.5 - self.aim.cos() * 0.85,
            ),
            _ => (self.facing * 0.55, self.body.height * 0.5),
        }
    }

    /// Does this enemy's active attack touch a player at `target`?
    pub fn hits(&self, target: &Body, profile: &TowerProfile) -> bool {
        if self.mood != Mood::Strike {
            return false;
        }
        let r = play_radius(profile, self.body.y);
        let dx = delta_theta(self.body.theta, target.theta) * r;
        match self.kind {
            EnemyKind::Halberdier => {
                // The halberd's thrust, from chest to a pace ahead.
                let ahead = dx * self.facing;
                let dy = target.centre_y() - (self.body.y + 1.0);
                ahead > -0.4 && ahead < 1.9 + target.half_w && dy.abs() < 1.15
            }
            EnemyKind::Turret => {
                // Distance from the player's centre to the beam segment.
                let (mx, my) = self.muzzle();
                let (px, py) = (dx - mx, target.centre_y() - self.body.y - my);
                let (ux, uy) = (self.aim.sin(), -self.aim.cos());
                let along = px * ux + py * uy;
                let across = (px * uy - py * ux).abs();
                (0.0..TURRET_BEAM).contains(&along) && across < 0.52
            }
            EnemyKind::Sootcloak => {
                let dy = target.centre_y() - (self.body.y + 0.8);
                let ahead = dx * self.facing;
                ahead > -0.4 && ahead < 1.1 + target.half_w && dy.abs() < 1.1
            }
            EnemyKind::Votary if self.craft.act == Act::Main => {
                let dy = target.centre_y() - (self.body.y + 1.0);
                let ahead = dx * self.facing;
                ahead > -0.5 && ahead < 2.2 + target.half_w && dy.abs() < 1.3
            }
            EnemyKind::HollowWalker => {
                let dy = target.centre_y() - (self.body.y + 1.0);
                let ahead = dx * self.facing;
                ahead > -0.4 && ahead < 1.6 + target.half_w && dy.abs() < 1.3
            }
            EnemyKind::FalseEmber => dx.hypot(target.centre_y() - self.body.centre_y()) < 0.95,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::platforms::{Platform, PlatformKind};

    const DT: f32 = 1.0 / 120.0;

    fn profile() -> TowerProfile {
        TowerProfile::new(vec![(0.0, 12.0)])
    }

    fn course() -> Course {
        // The guard's ledge crosses the seam.
        let b = CylAabb::from_arc(6.0, 0.3, 4.5, 5.0);
        Course::new(vec![Platform::new(PlatformKind::Static, b)], vec![], vec![])
    }

    fn enemy(kind: EnemyKind, theta: f32) -> Enemy {
        let s = EnemySpawn {
            kind,
            theta,
            y: 5.0,
            asleep: None,
        };
        Enemy::spawn(&s, 0, &course(), &profile())
    }

    fn player(theta: f32, y: f32) -> Body {
        Body {
            theta: wrap_theta(theta),
            y,
            half_w: 0.36,
            height: 1.75,
            vx: 0.0,
            vy: 0.0,
        }
    }

    /// Run until `f` holds, returning how long it took.
    fn until(e: &mut Enemy, p: &Body, max: f32, f: impl Fn(&Enemy) -> bool) -> Option<f32> {
        let mut acts = vec![];
        for i in 0..(max / DT) as u32 {
            if f(e) {
                return Some(i as f32 * DT);
            }
            e.step(p, &profile(), DT, &mut acts);
        }
        None
    }

    #[test]
    fn guard_patrols_its_ledge_across_the_seam() {
        let mut e = enemy(EnemyKind::Halberdier, 0.0);
        let far = player(3.0, 5.0);
        let (mut lo, mut hi) = (0.0f32, 0.0f32);
        let mut acts = vec![];
        for _ in 0..(30.0 / DT) as u32 {
            e.step(&far, &profile(), DT, &mut acts);
            let off = delta_theta(e.home.0, e.body.theta);
            (lo, hi) = (lo.min(off), hi.max(off));
            assert!(course().platforms[0].home.contains_theta(e.body.theta));
        }
        assert!(lo < -0.1 && hi > 0.1, "should pace both ways: {lo} {hi}");
        assert!(acts.is_empty(), "never attacks what it cannot see");
    }

    #[test]
    fn every_attack_is_telegraphed_before_it_can_hurt() {
        for (kind, at) in [
            (EnemyKind::Halberdier, player(0.18, 5.0)),
            (EnemyKind::Turret, player(0.35, 5.0)),
        ] {
            let mut e = enemy(kind, 0.0);
            until(&mut e, &at, 8.0, |e| e.mood == Mood::Windup).expect("never attacked");
            let warn = until(&mut e, &at, 3.0, |e| e.hits(&at, &profile()));
            assert!(
                warn.unwrap() >= 0.5,
                "{kind:?} gave only {warn:?}s of warning"
            );
        }
    }

    #[test]
    fn lunge_can_be_jumped_and_is_punishable() {
        let mut e = enemy(EnemyKind::Halberdier, 0.0);
        let near = player(0.18, 5.0);
        until(&mut e, &near, 5.0, |e| e.mood == Mood::Strike).unwrap();
        let above = player(0.18, 7.6);
        assert!(!e.hits(&above, &profile()), "jumping clears the lunge");
        let rest = until(&mut e, &near, 3.0, |e| e.mood == Mood::Idle).unwrap();
        assert!(rest > 0.8, "recovery window is only {rest}s");
    }

    #[test]
    fn gargoyle_fires_at_the_player_over_the_seam() {
        let mut e = enemy(EnemyKind::Gargoyle, 6.2);
        e.cooldown = 0.0;
        let p = player(0.3, 5.0);
        let mut acts = vec![];
        for _ in 0..(3.0 / DT) as u32 {
            e.step(&p, &profile(), DT, &mut acts);
        }
        let shot = acts.iter().find_map(|a| match a {
            Action::Shoot { vx, vy } => Some((*vx, *vy)),
            _ => None,
        });
        let (vx, vy) = shot.expect("never fired");
        assert!(vx > 0.0, "must aim the short way round");
        assert!((vx.hypot(vy) - BOLT_SPEED).abs() < 0.01);
    }

    #[test]
    fn turret_beam_sweeps_through_the_target_then_rests() {
        let mut e = enemy(EnemyKind::Turret, 0.0);
        let p = player(0.4, 5.0);
        let mut acts = vec![];
        let (mut hit, mut steps) = (0, 0);
        for _ in 0..(6.0 / DT) as u32 {
            e.step(&p, &profile(), DT, &mut acts);
            if e.mood == Mood::Strike {
                steps += 1;
                hit += e.hits(&p, &profile()) as u32;
            }
        }
        assert!(hit > 0, "beam never crossed the player");
        assert!(hit < steps, "beam must also be somewhere else");
    }

    #[test]
    fn shield_blocks_frontal_shots_only_on_guard() {
        let mut e = enemy(EnemyKind::Halberdier, 0.0);
        e.facing = 1.0;
        assert!(e.blocks(-20.0), "shot travelling left hits the shield");
        assert!(!e.blocks(20.0), "shot in the back does not");
        e.enter(Mood::Windup);
        assert!(!e.blocks(-20.0), "windup drops the guard");
    }

    #[test]
    fn damage_staggers_and_kills() {
        let mut e = enemy(EnemyKind::Gargoyle, 0.0);
        assert!(!e.damage(2.0, 5.0));
        assert_eq!(e.mood, Mood::Stagger);
        assert!(e.damage(2.0, 0.0));
    }

    #[test]
    fn distant_enemies_sleep() {
        let mut e = enemy(EnemyKind::Gargoyle, 0.0);
        let mut acts = vec![];
        for _ in 0..600 {
            e.step(&player(0.0, 80.0), &profile(), DT, &mut acts);
        }
        assert!(acts.is_empty() && e.body.y == 5.0);
    }
}
