//! Combat resolution for a [`World`]: the hunter's swings and shots, enemy
//! attacks, parries, relic effects and shrines.

use crate::game::enemies::{Action, Enemy, Mood};
use crate::game::loadout::{Offer, Relic};
use crate::game::physics::play_radius;
use crate::game::platforms::PlatformKind;
use crate::game::player::{Intent, MoveEvent, Tech};
use crate::game::props::{Struck, WAVE_HEIGHT, WAVE_SPEED};
use crate::game::stage::{EnemyKind, EnemySpawn};
use crate::game::warden::{Deed, Part};
use crate::game::world::{Event, EventKind, Harm, World};
use crate::math::cylindrical::{CylAabb, delta_theta, wrap_theta};
use std::f32::consts::{PI, TAU};

const ATTACK_BUFFER: f32 = 0.13;
/// Swings chain into the next combo step within this window.
const COMBO_WINDOW: f32 = 0.34;
/// Fraction of a swing during which the blade is live.
const ACTIVE: (f32, f32) = (0.10, 0.62);
/// A swing may be cancelled into the next one after this fraction.
const CHAIN_AT: f32 = 0.62;
const DASH_KILL_WINDOW: f32 = 0.60;
const SLAM_RADIUS: f32 = 3.2;
const SLAM_DAMAGE: f32 = 5.0;
/// Seconds a slam leaves whatever survives it reeling, shields and all.
const SLAM_DAZE: f32 = 0.7;
/// How much harder a shot strikes once it is past the far side of the tower,
/// and with the Comet Core.
const FAR_SIDE: (f32, f32) = (1.5, 2.5);
/// Half-width of the Heavy Ballast shockwave: 30 degrees in total.
const BALLAST_ARC: f32 = 15.0 * std::f32::consts::PI / 180.0;
const THORNS: f32 = 3.0;
const PARRY_DAMAGE: f32 = 3.0;
const SHRINE_REACH: f32 = 1.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aim {
    Forward,
    Up,
    Down,
}

#[derive(Debug, Clone, Copy)]
pub struct Swing {
    pub id: u32,
    pub t: f32,
    pub time: f32,
    pub combo: u32,
    pub aim: Aim,
    pub facing: f32,
}

impl Swing {
    pub fn progress(&self) -> f32 {
        (self.t / self.time).clamp(0.0, 1.0)
    }

    /// Animation index understood by the hunter's sprite.
    pub fn pose(&self) -> u32 {
        match self.aim {
            Aim::Forward => self.combo,
            Aim::Up => 3,
            Aim::Down => 4,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Shot {
    pub theta: f32,
    pub y: f32,
    pub prev: (f32, f32),
    pub vx: f32,
    pub vy: f32,
    pub life: f32,
    pub damage: f32,
    pub friendly: bool,
    pub pierce: bool,
    pub color: [u8; 3],
    /// Flies until it has been right round the tower.
    pub orbits: bool,
    /// Radians flown since it was fired or last struck.
    pub swept: f32,
    /// Times it has been batted back into orbit.
    pub volley: u32,
    /// Enemies already pierced, by their own numbers: their places in the list
    /// shift whenever one of them dies.
    pub hit: Vec<u32>,
    /// Has given warning that it is about to arrive from behind.
    pub whined: bool,
}

/// An orbiting shot dies this far round, just past whoever fired it.
const ORBIT: f32 = TAU * 1.12;
/// From here on it is coming back, and is anybody's.
const COMING_BACK: f32 = TAU * 0.80;
/// Warning given before a shot arrives home, in seconds.
const RETURN_WARNING: f32 = 0.8;
/// Shots this far above or below the hunter are forgotten.
const SHOT_RANGE: f32 = 32.0;

impl Shot {
    /// An ordinary enemy bolt from `(theta, y)`.
    pub fn hostile(from: (f32, f32), v: (f32, f32)) -> Self {
        Self {
            theta: from.0,
            y: from.1,
            prev: from,
            vx: v.0,
            vy: v.1,
            life: 3.2,
            damage: 1.0,
            friendly: false,
            pierce: false,
            color: [255, 96, 60],
            orbits: false,
            swept: 0.0,
            volley: 0,
            hit: vec![],
            whined: false,
        }
    }

    /// Past the far side of the tower.
    pub fn is_returning(&self) -> bool {
        self.orbits && self.swept > PI
    }
}

/// Lightning drawn between two points for a moment.
#[derive(Debug, Clone, Copy)]
pub struct ArcFx {
    pub from: (f32, f32),
    pub to: (f32, f32),
    pub life: f32,
}

#[derive(Debug, Clone, Default)]
pub struct ShrineState {
    pub used: bool,
    /// All it could grant, in its own order; see [`World::offers`].
    pub line: Vec<Offer>,
}

/// The hunter's side of a fight.
#[derive(Debug, Clone)]
pub struct Fight {
    pub swing: Option<Swing>,
    buffer: f32,
    since_swing: f32,
    combo: u32,
    next_id: u32,
    pub ammo: f32,
    pub gun_cooldown: f32,
    pub recoil: f32,
    /// Landed strikes, for Stormglass.
    landed: u32,
}

impl Fight {
    pub fn new(ammo: f32) -> Self {
        Self {
            swing: None,
            buffer: 0.0,
            since_swing: 1.0,
            combo: 0,
            next_id: 1,
            ammo,
            gun_cooldown: 0.0,
            recoil: 0.0,
            landed: 0,
        }
    }

    /// A slam takes over from whatever the blade was doing.
    pub fn sheathe(&mut self) {
        self.swing = None;
        self.buffer = 0.0;
    }
}

impl World {
    pub(super) fn at(&mut self, kind: EventKind, theta: f32, y: f32) {
        self.events.push(Event { kind, theta, y });
    }

    pub fn step_combat(&mut self, i: &Intent, dt: f32) {
        self.step_swing(i, dt);
        self.step_gun(i, dt);
        self.step_shots(dt);
        self.step_enemies(dt);
        for a in &mut self.arcs {
            a.life -= dt;
        }
        self.arcs.retain(|a| a.life > 0.0);
        self.bury_the_dead();
    }

    // --- The hunter's blade ---------------------------------------------------

    fn step_swing(&mut self, i: &Intent, dt: f32) {
        let f = &mut self.fight;
        f.buffer = if i.attack_pressed {
            ATTACK_BUFFER
        } else {
            (f.buffer - dt).max(0.0)
        };
        if let Some(s) = &mut f.swing {
            s.t += dt;
            if s.t >= s.time {
                f.swing = None;
                f.since_swing = 0.0;
            }
        } else {
            f.since_swing += dt;
        }
        let ready = f.swing.is_none_or(|s| s.progress() >= CHAIN_AT);
        let busy = self.player.stun > 0.0 || self.player.is_slamming();
        if f.buffer > 0.0 && ready && !busy {
            let airborne = self.player.ground.is_none();
            if airborne && i.y < -0.5 && self.tech.has(Tech::HeavySlam) {
                f.sheathe();
                self.player.start_slam();
                return;
            }
            let aim = if i.y > 0.5 {
                Aim::Up
            } else if airborne && i.y < -0.5 {
                Aim::Down
            } else {
                Aim::Forward
            };
            let chained = f.swing.is_some() || f.since_swing < COMBO_WINDOW;
            f.combo = if chained && aim == Aim::Forward {
                (f.combo + 1) % 3
            } else {
                0
            };
            f.buffer = 0.0;
            let facing = if i.x.abs() > 0.3 {
                i.x.signum()
            } else {
                self.player.facing
            };
            self.player.facing = facing;
            f.swing = Some(Swing {
                id: f.next_id,
                t: 0.0,
                time: self.loadout.blade.stats().time,
                combo: f.combo,
                aim,
                facing,
            });
            f.next_id += 1;
            let combo = f.combo;
            self.emit(EventKind::Swing(combo));
        }
        self.resolve_swing();
    }

    /// Area the blade covers right now, or `None` outside its active frames.
    pub fn blade_box(&self) -> Option<CylAabb> {
        let s = self.fight.swing?;
        let k = s.progress();
        if k < ACTIVE.0 || k > ACTIVE.1 {
            return None;
        }
        let st = self.loadout.blade.stats();
        let b = &self.player.body;
        let r = play_radius(&self.stage.profile, b.y);
        let (x0, x1, y0, y1) = match s.aim {
            Aim::Forward => (-0.3, st.reach, 0.85 - st.tall * 0.5, 0.95 + st.tall * 0.5),
            Aim::Up => (-1.2, 1.2, 1.0, 1.3 + st.reach),
            Aim::Down => (-1.1, 1.1, -st.reach * 0.75, 0.8),
        };
        let mid = (x0 + x1) * 0.5 * s.facing;
        Some(CylAabb::new(
            b.theta + mid / r,
            (x1 - x0) * 0.5 / r,
            b.y + y0,
            b.y + y1,
        ))
    }

    fn resolve_swing(&mut self) {
        let (Some(area), Some(s)) = (self.blade_box(), self.fight.swing) else {
            return;
        };
        let st = self.loadout.blade.stats();
        // Multi-hit blades bite at even intervals through the active frames.
        let k = (s.progress() - ACTIVE.0) / (ACTIVE.1 - ACTIVE.0);
        let due = ((k * st.hits as f32) as u32 + 1).min(st.hits);
        let mut landed = Vec::new();
        for (n, e) in self.enemies.iter_mut().enumerate() {
            let times = if e.struck.0 == s.id { e.struck.1 } else { 0 };
            if times < due && e.hp > 0.0 && e.aabb(&self.stage.profile).overlaps(&area) {
                e.struck = (s.id, times + 1);
                landed.push(n);
            }
        }
        for n in &landed {
            self.enemies[*n].burn = self.enemies[*n].burn.max(st.burn);
            let last = s.combo == 2 && s.aim == Aim::Forward;
            let bonus = if last { 1.35 } else { 1.0 };
            // A shield turns most of a blow that meets it head on.
            let past = match s.aim {
                Aim::Forward => self.enemies[*n].past_guard(s.facing),
                _ => 1.0,
            };
            if past < 1.0 {
                let b = &self.enemies[*n].body;
                let at = (b.theta, b.centre_y());
                self.at(EventKind::Blocked, at.0, at.1);
            }
            self.wound(*n, st.damage * bonus * past, s.facing * st.knock * bonus);
        }
        let duel = self.strike_warden(&area, s.id, due, st.damage);
        if !landed.is_empty() || duel {
            let heavy = (st.damage / 4.0).min(1.0);
            let bites = landed.len().max(1);
            self.hitstop = self.hitstop.max(0.035 + 0.05 * heavy);
            self.fight.ammo = (self.fight.ammo + 0.34 * bites as f32).min(self.loadout.max_ammo());
            if s.aim == Aim::Down {
                // Pogo off whatever was struck.
                self.player.body.vy = 14.0;
                self.player.refill(&self.tech);
            } else if self.player.ground.is_none() {
                self.player.body.vy = self.player.body.vy.max(2.5);
            }
            self.fight.landed += 1;
            let third = self.fight.landed.is_multiple_of(3);
            if self.loadout.has(Relic::Stormglass) && third && !landed.is_empty() {
                let e = &self.enemies[landed[0]];
                let from = (e.body.theta, e.body.centre_y());
                self.chain(from, Some(landed[0]), 2, 2.0);
            }
        }
        self.parry(&area, s.facing);
        self.strike_props(&area, s.facing, s.aim);
    }

    /// Let a blade meet the architecture: ring bells, shear pins, bring down
    /// facades, and bounce off whatever is solid enough.
    fn strike_props(&mut self, area: &CylAabb, dir: f32, aim: Aim) {
        let hits = self.hit_course(area, dir);
        let solid = |s: &Struck| matches!(s, Struck::Bell | Struck::Pylon | Struck::Chain);
        if hits.is_empty() {
            return;
        }
        self.hitstop = self.hitstop.max(0.045);
        let airborne = self.player.ground.is_none();
        if airborne && hits.contains(&Struck::Pylon) {
            self.player.body.vy = 15.0;
            self.player.refill(&self.tech);
        } else if airborne && aim == Aim::Down && hits.iter().any(solid) {
            self.player.body.vy = 14.0;
            self.player.refill(&self.tech);
        }
    }

    /// Strike everything breakable in `area`, reporting each as an event.
    fn hit_course(&mut self, area: &CylAabb, dir: f32) -> Vec<Struck> {
        let profile = &self.stage.profile;
        let r = |y: f32| play_radius(profile, y);
        let hits = self.stage.course.strike(area, r, dir);
        for (s, theta, y) in &hits {
            self.at(EventKind::Struck(*s), *theta, *y);
            let fell = matches!(s, Struck::Shattered | Struck::PinSheared);
            if fell && self.loadout.has(Relic::WreckersSeal) {
                self.fight.ammo = self.loadout.max_ammo();
                self.blast((*theta, *y + 2.0), 6.5, 4.0);
            }
        }
        hits.into_iter().map(|h| h.0).collect()
    }

    /// Bat hostile shots back where they came from.
    fn parry(&mut self, area: &CylAabb, facing: f32) {
        let mut hits = Vec::new();
        for s in &mut self.shots {
            let r = play_radius(&self.stage.profile, s.y);
            let met = CylAabb::new(s.theta, 0.3 / r, s.y - 0.3, s.y + 0.3).overlaps(area);
            if met && s.friendly {
                // Our own, home again: send it round harder and faster.
                if s.swept > COMING_BACK {
                    let speed = (s.vx.abs() * 1.12).min(70.0);
                    (s.vx, s.vy) = (speed * facing, 0.0);
                    s.damage *= 1.4;
                    s.volley += 1;
                    s.swept = 0.0;
                    s.life = f32::MAX;
                    s.whined = false;
                    s.hit.clear();
                    hits.push((s.theta, s.y));
                }
            } else if met {
                s.friendly = true;
                s.damage = PARRY_DAMAGE;
                // A bolt meant for the whole ring keeps going the other way.
                s.life = if s.orbits { f32::MAX } else { 1.4 };
                s.swept = 0.0;
                s.whined = false;
                s.color = [255, 240, 190];
                // Straight back along its path, but never into our own face.
                (s.vx, s.vy) = (-s.vx * 2.2, -s.vy * 2.2);
                if s.vx * facing < 0.0 {
                    s.vx = -s.vx;
                }
                hits.push((s.theta, s.y));
            }
        }
        for (theta, y) in hits {
            self.hitstop = self.hitstop.max(0.07);
            self.at(EventKind::Parry, theta, y);
            if self.loadout.has(Relic::AetherCapacitor) && self.player.ground.is_none() {
                self.player.dash_charges += 1;
            }
        }
    }

    /// Damage enemy `n`, applying relic bonuses and reporting the hit.
    pub fn wound(&mut self, n: usize, amount: f32, knock: f32) {
        let gear = self.loadout.has(Relic::ExecutionersGear);
        let e = &mut self.enemies[n];
        if e.hp <= 0.0 {
            return;
        }
        let bonus = if gear && e.hp < e.max_hp * 0.5 {
            1.5
        } else {
            1.0
        };
        let dealt = amount * bonus * self.might;
        e.damage(dealt, knock);
        let (theta, y) = (e.body.theta, e.body.centre_y());
        self.at(EventKind::Hit(dealt), theta, y);
    }

    /// Lightning that leaps between the nearest enemies.
    fn chain(&mut self, from: (f32, f32), skip: Option<usize>, leaps: u32, damage: f32) -> bool {
        let mut at = from;
        let mut done: Vec<usize> = skip.into_iter().collect();
        let mut any = false;
        for _ in 0..leaps {
            let r = play_radius(&self.stage.profile, at.1);
            let next = self
                .enemies
                .iter()
                .enumerate()
                .filter(|(n, e)| e.hp > 0.0 && !done.contains(n))
                .map(|(n, e)| {
                    let dx = delta_theta(at.0, e.body.theta) * r;
                    (n, dx.hypot(e.body.centre_y() - at.1))
                })
                .filter(|(_, d)| *d < 8.0)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let Some((n, _)) = next else { break };
            let to = (self.enemies[n].body.theta, self.enemies[n].body.centre_y());
            self.arcs.push(ArcFx {
                from: at,
                to,
                life: 0.16,
            });
            self.wound(n, damage, 0.0);
            done.push(n);
            at = to;
            any = true;
        }
        any
    }

    /// Called when a slam reaches the ground.
    pub fn slam_impact(&mut self) {
        let b = self.player.body;
        let r = play_radius(&self.stage.profile, b.y);
        let ballast = self.loadout.has(Relic::HeavyBallast);
        let half = if ballast {
            BALLAST_ARC.max(SLAM_RADIUS / r)
        } else {
            SLAM_RADIUS / r
        };
        let area = CylAabb::new(b.theta, half, b.y - 0.8, b.y + 2.2);
        let hit: Vec<(usize, f32)> = self
            .enemies
            .iter()
            .enumerate()
            .filter(|(_, e)| e.hp > 0.0 && e.aabb(&self.stage.profile).overlaps(&area))
            .map(|(n, e)| (n, delta_theta(b.theta, e.body.theta).signum()))
            .collect();
        self.hitstop = self.hitstop.max(if hit.is_empty() { 0.03 } else { 0.09 });
        for (n, side) in hit {
            self.wound(n, SLAM_DAMAGE, side * 8.0);
            if self.enemies[n].hp > 0.0 {
                self.enemies[n].daze(SLAM_DAZE);
            }
        }
        self.hit_course(&area, self.player.facing);
        self.blow_smoke(b.theta, b.y);
        self.stage.course.jolt(b.theta, b.y, half * 3.0);
        self.fight.next_id += 1;
        self.strike_warden(&area, self.fight.next_id, 1, SLAM_DAMAGE);
        self.fight.next_id += 1;
        if ballast {
            self.at(EventKind::Shockwave(half), b.theta, b.y);
        }
    }

    // --- The hunter's relic gun ----------------------------------------------

    fn step_gun(&mut self, i: &Intent, dt: f32) {
        let st = self.loadout.gun.stats();
        let f = &mut self.fight;
        f.gun_cooldown = (f.gun_cooldown - dt).max(0.0);
        f.recoil = (f.recoil - dt * 5.0).max(0.0);
        f.ammo = (f.ammo + self.loadout.ammo_rate() * dt).min(self.loadout.max_ammo());
        let can = i.shoot_held
            && f.gun_cooldown == 0.0
            && f.ammo >= st.cost
            && self.player.stun == 0.0
            && !self.player.is_slamming();
        if !can {
            return;
        }
        f.ammo -= st.cost;
        f.gun_cooldown = st.cooldown;
        f.recoil = 1.0;
        let b = self.player.body;
        let face = self.player.facing;
        let r = play_radius(&self.stage.profile, b.y);
        let muzzle = (wrap_theta(b.theta + face * 0.6 / r), b.y + 1.15);
        self.emit(EventKind::Shoot);
        if st.arc {
            // Prefer targets in front, but let the lightning choose.
            let near = CylAabb::new(b.theta + face * 4.0 / r, 4.5 / r, b.y, b.y + 3.0);
            self.fight.next_id += 1;
            if self.strike_warden(&near, self.fight.next_id, 1, st.damage * 1.5) {
                self.arcs.push(ArcFx {
                    from: muzzle,
                    to: (muzzle.0 + face * 6.0 / r, muzzle.1 + 0.8),
                    life: 0.16,
                });
            } else if !self.chain(muzzle, None, 3, st.damage) {
                self.arcs.push(ArcFx {
                    from: muzzle,
                    to: (muzzle.0 + face * 3.0 / r, muzzle.1 + 0.4),
                    life: 0.12,
                });
            }
            return;
        }
        let tilt = if i.y.abs() > 0.5 {
            i.y.signum() * 0.7
        } else {
            0.0
        };
        for k in 0..st.pellets {
            let spread = (k as f32 - (st.pellets as f32 - 1.0) * 0.5) * 0.11;
            let a: f32 = tilt + spread;
            self.shots.push(Shot {
                theta: muzzle.0,
                y: muzzle.1,
                prev: muzzle,
                vx: a.cos() * st.speed * face,
                vy: a.sin() * st.speed,
                life: if st.orbits { f32::MAX } else { st.life },
                damage: st.damage,
                friendly: true,
                pierce: st.pierce,
                color: st.color,
                orbits: st.orbits,
                swept: 0.0,
                volley: 0,
                hit: vec![],
                whined: false,
            });
        }
    }

    fn step_shots(&mut self, dt: f32) {
        let walls: Vec<CylAabb> = self
            .stage
            .course
            .platforms
            .iter()
            .filter(|p| p.kind == PlatformKind::Wall)
            .map(|p| p.aabb)
            .collect();
        let mut shots = std::mem::take(&mut self.shots);
        let here = self.player.body.y;
        for s in &mut shots {
            s.prev = (s.theta, s.y);
            s.life -= dt;
            if s.orbits {
                let rate = s.vx.abs() / play_radius(&self.stage.profile, s.y);
                s.swept += rate * dt;
                // A rising whine as one of our own comes home, or an arrow
                // that went the long way round is about to arrive.
                let safe = s.friendly && self.loadout.has(Relic::CometCore);
                let level = (s.y - here - 0.9).abs() < 2.0;
                let gap = delta_theta(s.theta, self.player.body.theta) * s.vx.signum();
                let soon = gap.rem_euclid(TAU) < rate * RETURN_WARNING;
                if s.swept > PI && soon && level && !safe && !s.whined {
                    s.whined = true;
                    self.at(EventKind::Incoming, s.theta, s.y);
                }
                if s.swept > ORBIT || (s.y - here).abs() > SHOT_RANGE {
                    s.life = 0.0;
                }
            }
            // Sub-step fast rounds so they cannot skip past a target.
            let steps = ((s.vx.hypot(s.vy) * dt) / 0.3).ceil().max(1.0) as u32;
            let h = dt / steps as f32;
            for _ in 0..steps {
                if s.life <= 0.0 {
                    break;
                }
                let r = play_radius(&self.stage.profile, s.y);
                s.theta = wrap_theta(s.theta + s.vx * h / r);
                s.y += s.vy * h;
                let b = CylAabb::new(s.theta, 0.16 / r, s.y - 0.16, s.y + 0.16);
                if walls.iter().any(|w| w.overlaps(&b)) {
                    s.life = 0.0;
                    self.at(EventKind::Fizzle, s.theta, s.y);
                } else if !self.hit_course(&b, s.vx.signum()).is_empty() {
                    // Anyone's shot will do: turrets can be baited into it.
                    s.life = if s.pierce { s.life } else { 0.0 };
                } else if s.friendly && self.shot_vs_warden(s, &b) {
                    s.life = if s.pierce { s.life } else { 0.0 };
                } else if s.friendly && !self.is_our_own_undoing(s) {
                    self.shot_vs_enemies(s, &b);
                } else if self.player_box().overlaps(&b) {
                    // Dashing through a bolt leaves it flying.
                    if self.player.iframes == 0.0 {
                        s.life = 0.0;
                        let by = match (s.friendly, s.orbits) {
                            (true, _) => Harm::OwnShot,
                            (_, true) => Harm::LongShot,
                            _ => Harm::Bolt,
                        };
                        // Where it came from: a few metres back along its path.
                        let back = 2.5 / s.vx.hypot(s.vy).max(1.0);
                        self.blame = Some(by);
                        self.blame_at = (s.theta - s.vx * back / r, s.y - s.vy * back);
                        self.hurt(1, s.vx.signum() * 6.0, 7.0);
                    }
                }
            }
        }
        shots.retain(|s| s.life > 0.0);
        // Parries during this step may have queued nothing; keep any new shots.
        shots.append(&mut self.shots);
        self.shots = shots;
    }

    /// A shot of the hunter's that is about to hit the hunter in the back.
    fn is_our_own_undoing(&self, s: &Shot) -> bool {
        let r = play_radius(&self.stage.profile, s.y);
        s.swept > COMING_BACK
            && !self.loadout.has(Relic::CometCore)
            && (delta_theta(s.theta, self.player.body.theta) * r).abs() < 0.8
    }

    /// Shots gather force on the long way round.
    fn far_side(&self, s: &Shot) -> f32 {
        match (s.is_returning(), self.loadout.has(Relic::CometCore)) {
            (false, _) => 1.0,
            (true, false) => FAR_SIDE.0,
            (true, true) => FAR_SIDE.1,
        }
    }

    fn shot_vs_enemies(&mut self, s: &mut Shot, b: &CylAabb) {
        for n in 0..self.enemies.len() {
            let e = &self.enemies[n];
            if e.hp <= 0.0 || s.hit.contains(&e.id) || !e.aabb(&self.stage.profile).overlaps(b) {
                continue;
            }
            s.hit.push(e.id);
            if e.blocks(s.vx) {
                s.life = 0.0;
                self.at(EventKind::Blocked, s.theta, s.y);
                return;
            }
            let damage = s.damage * self.far_side(s);
            self.wound(n, damage, s.vx.signum() * 2.5);
            self.hitstop = self.hitstop.max(0.02);
            if !s.pierce {
                s.life = 0.0;
                return;
            }
        }
    }

    // --- The Warden -----------------------------------------------------------

    /// Land a blow on whatever part of the Warden `area` covers.
    fn strike_warden(&mut self, area: &CylAabb, id: u32, due: u32, damage: f32) -> bool {
        let Some(k) = &mut self.warden else {
            return false;
        };
        let r = play_radius(&self.stage.profile, k.y);
        let Some((part, theta)) = k.struck_part(area, r) else {
            return false;
        };
        if !k.may_hit(id, due) {
            return false;
        }
        let mut deeds = Vec::new();
        let done = k.wound(part, damage * self.might, &mut deeds);
        let y = k.y + 1.6;
        self.at(EventKind::Hit(done), theta, y);
        if part == Part::Plate {
            self.at(EventKind::Blocked, theta, y);
        }
        self.warden_deeds(deeds);
        true
    }

    fn shot_vs_warden(&mut self, s: &mut Shot, b: &CylAabb) -> bool {
        /// Stands for the Warden in a shot's list of things already hit.
        const WARDEN: u32 = u32::MAX;
        if s.hit.contains(&WARDEN) {
            return false;
        }
        self.fight.next_id += 1;
        let damage = s.damage * self.far_side(s);
        let hit = self.strike_warden(b, self.fight.next_id, 1, damage);
        if hit {
            s.hit.push(WARDEN);
        }
        hit
    }

    pub fn step_warden(&mut self, dt: f32) {
        let me = self.player_box();
        let Some(k) = &mut self.warden else { return };
        let mut deeds = Vec::new();
        let b = self.player.body;
        let r = play_radius(&self.stage.profile, k.y);
        if self.player.ground.is_some() && b.y > k.y - 0.01 {
            k.wake(&mut deeds);
        }
        k.step((b.theta, b.y), r, dt, &mut deeds);
        let hit = k.hits(&me, r, dt);
        if let Some(side) = hit {
            self.blame = Some(Harm::Warden);
            self.blame_at = (wrap_theta(b.theta - side * 1.6 / r), b.y + 0.4);
            self.hurt(1, side * 7.0, 8.0);
        }
        self.warden_deeds(deeds);
    }

    fn warden_deeds(&mut self, deeds: Vec<Deed>) {
        let Some(k) = &self.warden else { return };
        let (theta, y, r) = (k.theta, k.y, play_radius(&self.stage.profile, k.y));
        for d in deeds {
            let at = match d {
                Deed::Impact(t) | Deed::Summon(t) | Deed::Recoil(t) | Deed::Vent(t) => t,
                _ => theta,
            };
            self.at(EventKind::Warden(d), at, y);
            match d {
                Deed::Bolt(dir) => {
                    let from = wrap_theta(theta + dir * 3.0 / r);
                    self.shots.push(Shot {
                        life: f32::MAX,
                        orbits: true,
                        ..Shot::hostile((from, y + 0.95), (dir * 12.5, 0.0))
                    });
                }
                Deed::Summon(t) => {
                    // Only those up here: one left behind far below is no help.
                    let near = |e: &&Enemy| e.is_adrift() && (e.body.y - y).abs() < 14.0;
                    if self.enemies.iter().filter(near).count() < 2 {
                        let spawn = EnemySpawn {
                            kind: EnemyKind::Gargoyle,
                            theta: t,
                            y: y + 4.0,
                            asleep: None,
                        };
                        let (course, profile) = (&self.stage.course, &self.stage.profile);
                        let e = Enemy::spawn(&spawn, self.stage.tier, course, profile);
                        self.enemies.push(e);
                    }
                }
                Deed::Fallen => {
                    self.slain += 1;
                    self.shots.retain(|s| s.friendly);
                    self.hull = (self.hull + 1).min(self.max_hull);
                    self.fight.ammo = self.loadout.max_ammo();
                    self.hitstop = 0.35;
                    self.player.iframes = self.player.iframes.max(3.0);
                }
                Deed::Roar => self.hitstop = self.hitstop.max(0.16),
                _ => {}
            }
        }
    }

    // --- Enemies --------------------------------------------------------------

    fn player_box(&self) -> CylAabb {
        let r = play_radius(&self.stage.profile, self.player.body.y);
        let mut b = self.player.body.aabb(r);
        b.half_theta *= 0.8;
        b.y_max -= 0.12;
        b
    }

    fn step_enemies(&mut self, dt: f32) {
        let player = self.player.body;
        let mut acts = Vec::new();
        for n in 0..self.enemies.len() {
            acts.clear();
            let e = &mut self.enemies[n];
            e.step(&player, &self.stage.profile, dt, &mut acts);
            let (theta, y, kind) = (e.body.theta, e.body.centre_y(), e.kind);
            for a in acts.drain(..) {
                match a {
                    Action::Wake => self.at(EventKind::Awake, theta, y),
                    Action::Telegraph => self.at(EventKind::Telegraph(kind), theta, y),
                    Action::Lunge => self.at(EventKind::Lunge, theta, y),
                    Action::Tick => self.at(EventKind::Tick, theta, y),
                    Action::BeamOn => self.at(EventKind::Beam, theta, y),
                    Action::Shoot { vx, vy } => {
                        self.at(EventKind::EnemyShoot, theta, y);
                        self.shots.push(Shot::hostile((theta, y), (vx, vy)));
                    }
                    other => self.perform(n, other),
                }
            }
            if self.enemies[n].hits(&player, &self.stage.profile) {
                let side = delta_theta(theta, player.theta).signum();
                self.blame = Some(Harm::Foe(kind));
                self.blame_at = (theta, y);
                let struck = self.hurt(1, side * 8.0, 7.5);
                if struck && self.enemies[n].is_melee() && self.loadout.has(Relic::ThornedPauldrons)
                {
                    self.wound(n, THORNS, -side * 6.0);
                }
            }
        }
    }

    fn bury_the_dead(&mut self) {
        let mut fallen: Vec<Enemy> = Vec::new();
        self.enemies.retain(|e| {
            if e.hp <= 0.0 {
                fallen.push(e.clone());
            }
            e.hp > 0.0
        });
        // Whatever a binder called up goes down with it, and earns nothing.
        for b in fallen.iter().filter(|e| e.kind == EnemyKind::Binder) {
            let mut bound = Vec::new();
            self.enemies.retain(|e| {
                let mine = e.craft.master == Some(b.id);
                if mine {
                    bound.push(e.clone());
                }
                !mine
            });
            for e in bound {
                self.at(EventKind::Kill(e.kind), e.body.theta, e.body.centre_y());
                self.drop_loot(&e);
            }
        }
        for e in fallen {
            self.slain += 1;
            self.drop_loot(&e);
            self.hitstop = self.hitstop.max(0.075);
            self.at(EventKind::Kill(e.kind), e.body.theta, e.body.centre_y());
            if self.tech.has(Tech::DashReset) {
                self.player.refill(&self.tech);
            }
            let dashed = self.player.is_dashing() || self.player.since_dash < DASH_KILL_WINDOW;
            // There is no end to imps, so they must not be worth farming.
            let bound = e.craft.master.is_some();
            if !bound {
                self.fight.ammo = (self.fight.ammo + 1.0).min(self.loadout.max_ammo());
            }
            let dashed = dashed && !bound;
            if dashed && self.loadout.has(Relic::VampiricOil) && self.hull < self.max_hull {
                self.hull += 1;
                self.emit(EventKind::Healed);
            }
        }
    }

    // --- Relics that wake the architecture --------------------------------------

    /// Wound every living enemy within `reach` metres of a point.
    fn blast(&mut self, (theta, y): (f32, f32), reach: f32, damage: f32) {
        let r = play_radius(&self.stage.profile, y);
        for n in 0..self.enemies.len() {
            let e = &self.enemies[n].body;
            let dx = delta_theta(theta, e.theta) * r;
            if dx.hypot(e.centre_y() - y) < reach {
                self.wound(n, damage, dx.signum() * 6.0);
            }
        }
    }

    /// Bell rings bite whatever they pass, with the Bellringer's Cuff.
    pub fn step_rings(&mut self, dt: f32) {
        if !self.loadout.has(Relic::BellringersCuff) {
            return;
        }
        let waves = self.stage.course.waves.clone();
        for w in waves {
            let (front, before) = (w.front(), w.front() - WAVE_SPEED * dt);
            for n in 0..self.enemies.len() {
                let e = &self.enemies[n].body;
                let d = delta_theta(w.theta, e.theta).abs();
                if d > before && d <= front && (e.y - w.y).abs() < WAVE_HEIGHT {
                    self.wound(n, 3.0, 0.0);
                }
            }
        }
    }

    /// Relics that answer the hunter's own movement.
    pub fn relics_on_move(&mut self, m: MoveEvent) {
        let b = self.player.body;
        let at = (b.theta, b.centre_y());
        match m {
            MoveEvent::Warp(_) if self.loadout.has(Relic::GlaziersEye) => {
                for k in 0..8 {
                    let a = TAU * (k as f32 + 0.5) / 8.0;
                    self.shots.push(Shot {
                        theta: at.0,
                        y: at.1,
                        prev: at,
                        vx: a.cos() * 26.0,
                        vy: a.sin() * 26.0,
                        life: 0.32,
                        damage: 2.0,
                        friendly: true,
                        pierce: true,
                        color: [170, 235, 255],
                        orbits: false,
                        swept: 0.0,
                        volley: 0,
                        hit: vec![],
                        whined: false,
                    });
                }
            }
            MoveEvent::ChainJump(_) if self.loadout.has(Relic::ConductorLinks) => {
                self.chain(at, None, 3, 2.5);
            }
            MoveEvent::Thrown(_) => self.heated = self.loadout.has(Relic::BoilerHeart),
            MoveEvent::Land(_) if self.heated => {
                self.heated = false;
                self.slam_impact();
                self.at(EventKind::Shockwave(SLAM_RADIUS / 14.0), b.theta, b.y);
            }
            _ => {}
        }
    }

    // --- Shrines ----------------------------------------------------------------

    /// The unused shrine the hunter is standing at.
    pub fn shrine_in_reach(&self) -> Option<usize> {
        self.player.ground?;
        // A shrine on the Warden's own floor is part of the prize.
        let held = self.warden.as_ref().is_some_and(|k| k.stands());
        self.stage.shrines.iter().enumerate().position(|(i, s)| {
            !self.shrines[i].used
                && !(held && s.y >= self.stage.height)
                && (s.y - self.player.body.y).abs() < 0.5
                && self.arc_to(s.theta).abs() < SHRINE_REACH
        })
    }

    /// What shrine `i` has for the hunter as they are equipped now: never
    /// anything they already carry, nor anything that could not work.
    pub fn offers(&self, i: usize) -> Vec<Offer> {
        let mut line = self.shrines[i].line.clone();
        line.retain(|o| self.wind > 0.0 || !o.needs_turning());
        Offer::pick(&line, &self.loadout)
    }

    /// Bring hull and wind into line with what is carried. Extra plates come
    /// already fitted.
    pub fn refit(&mut self) {
        let max = self.plates + self.loadout.bonus_hull();
        self.hull = (self.hull + (max - self.max_hull).max(0)).min(max);
        self.max_hull = max;
        self.player.max_torque = self.loadout.torque() * self.wind;
    }

    /// Accept an offer (or repairs, when `None`) from shrine `i`.
    pub fn commune(&mut self, i: usize, offer: Option<Offer>) {
        if self.shrines[i].used {
            return;
        }
        self.shrines[i].used = true;
        match offer {
            Some(o) => {
                self.loadout.take(o);
                self.refit();
                self.fight.ammo = self.loadout.max_ammo();
            }
            None => self.hull = (self.hull + 2).min(self.max_hull),
        }
        let s = self.stage.shrines[i];
        self.at(EventKind::ShrineTaken, s.theta, s.y + 1.4);
    }

    /// The nearest living threat, for the autopilot.
    pub fn threat(&self) -> Option<(f32, f32, Mood)> {
        self.enemies
            .iter()
            .map(|e| {
                (
                    self.arc_to(e.body.theta),
                    e.body.centre_y() - self.player.body.centre_y(),
                    e.mood,
                )
            })
            .min_by(|a, b| a.0.hypot(a.1).total_cmp(&b.0.hypot(b.1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::timestep::SIM_DT;
    use crate::game::loadout::{Blade, Gun, Loadout};
    use crate::game::stage::{EnemySpawn, expand, stage_def, tech_through};
    use crate::game::world::BASE_HULL;

    /// A quiet stretch of the ground terrace with chosen enemies.
    fn arena(stage: usize, loadout: Loadout, foes: &[(EnemyKind, f32, f32)]) -> World {
        let s = expand(stage, &stage_def(stage), 0);
        let mut w = World::new(s, tech_through(stage), loadout);
        w.player.place(3.0, 0.0);
        w.player.refill(&w.tech);
        w.stage.def.rising.delay = 1e9;
        let r = play_radius(&w.stage.profile, 0.0);
        w.enemies = foes
            .iter()
            .map(|(kind, dx, y)| {
                let sp = EnemySpawn {
                    kind: *kind,
                    theta: 3.0 + dx / r,
                    y: *y,
                    asleep: None,
                };
                Enemy::spawn(&sp, stage, &w.stage.course, &w.stage.profile)
            })
            .collect();
        w.events.clear();
        w
    }

    fn run(w: &mut World, secs: f32, i: Intent) {
        for _ in 0..(secs / SIM_DT) as u32 {
            w.step(&i, SIM_DT);
        }
    }

    fn tap(w: &mut World, i: Intent) {
        w.step(&i, SIM_DT);
        run(
            w,
            0.5,
            Intent {
                attack_pressed: false,
                ..i
            },
        );
    }

    fn count(w: &World, f: impl Fn(&EventKind) -> bool) -> usize {
        w.events.iter().filter(|e| f(&e.kind)).count()
    }

    const IDLE: Intent = Intent {
        x: 0.0,
        y: 0.0,
        turn: 0.0,
        jump_pressed: false,
        jump_held: false,
        dash_pressed: false,
        grapple_held: false,
        attack_pressed: false,
        shoot_held: false,
        interact_pressed: false,
    };
    const ATTACK: Intent = Intent {
        attack_pressed: true,
        ..IDLE
    };

    #[test]
    fn one_swing_hits_once_and_only_in_front() {
        let foes = [
            (EnemyKind::Turret, 1.8, 0.0),
            (EnemyKind::Turret, -2.6, 0.0),
        ];
        let mut w = arena(0, Loadout::default(), &foes);
        let hp = w.enemies[0].hp;
        tap(&mut w, ATTACK);
        assert_eq!(w.enemies[0].hp, hp - 2.0);
        assert_eq!(w.enemies[1].hp, hp, "enemy behind was hit");
        assert_eq!(count(&w, |e| matches!(e, EventKind::Hit(_))), 1);
    }

    #[test]
    fn swings_reach_across_the_seam() {
        let mut w = arena(0, Loadout::default(), &[]);
        w.player.place(6.25, 0.0);
        let sp = EnemySpawn {
            kind: EnemyKind::Turret,
            theta: 0.06,
            y: 0.0,
            asleep: None,
        };
        w.enemies = vec![Enemy::spawn(&sp, 0, &w.stage.course, &w.stage.profile)];
        tap(&mut w, ATTACK);
        assert_eq!(count(&w, |e| matches!(e, EventKind::Hit(_))), 1);
    }

    #[test]
    fn halberd_saw_bites_three_times() {
        let l = Loadout {
            blade: Blade::HalberdSaw,
            ..Default::default()
        };
        let mut w = arena(0, l, &[(EnemyKind::Turret, 1.8, 0.0)]);
        w.enemies[0].hp = 50.0;
        tap(&mut w, ATTACK);
        assert_eq!(count(&w, |e| matches!(e, EventKind::Hit(_))), 3);
    }

    #[test]
    fn hits_cause_hitstop_that_freezes_everyone() {
        let mut w = arena(0, Loadout::default(), &[(EnemyKind::Turret, 1.8, 0.0)]);
        w.step(&ATTACK, SIM_DT);
        while w.hitstop <= 0.0 {
            w.step(&IDLE, SIM_DT);
        }
        let t = w.time;
        w.step(&IDLE, SIM_DT);
        assert_eq!(w.time, t, "time passed during hitstop");
    }

    #[test]
    fn combo_advances_when_chained_and_resets_when_not() {
        let mut w = arena(0, Loadout::default(), &[]);
        let mut seen = vec![];
        for _ in 0..4 {
            w.step(&ATTACK, SIM_DT);
            seen.push(w.fight.swing.unwrap().combo);
            run(&mut w, 0.30, IDLE);
        }
        assert_eq!(seen, [0, 1, 2, 0]);
        run(&mut w, 1.0, IDLE);
        w.step(&ATTACK, SIM_DT);
        assert_eq!(w.fight.swing.unwrap().combo, 0);
    }

    #[test]
    fn shots_travel_hit_and_cost_ammo() {
        let mut w = arena(0, Loadout::default(), &[(EnemyKind::Turret, 6.0, 0.4)]);
        let (hp, ammo) = (w.enemies[0].hp, w.fight.ammo);
        w.step(
            &Intent {
                shoot_held: true,
                ..IDLE
            },
            SIM_DT,
        );
        assert!(w.fight.ammo < ammo - 0.9);
        run(&mut w, 0.5, IDLE);
        assert_eq!(w.enemies[0].hp, hp - 3.0);
        assert!(w.shots.is_empty());
    }

    #[test]
    fn railgun_pierces_a_line() {
        let l = Loadout {
            gun: Gun::CrossbowRailgun,
            ..Default::default()
        };
        let foes = [3.0, 6.0, 9.0].map(|x| (EnemyKind::Turret, x, 0.4));
        let mut w = arena(0, l, &foes);
        for e in &mut w.enemies {
            e.hp = 40.0;
        }
        w.step(
            &Intent {
                shoot_held: true,
                ..IDLE
            },
            SIM_DT,
        );
        run(&mut w, 0.4, IDLE);
        assert!(w.enemies.iter().all(|e| e.hp < 40.0));
    }

    #[test]
    fn arc_thrower_chains_between_enemies() {
        let l = Loadout {
            gun: Gun::ArcThrower,
            ..Default::default()
        };
        let foes = [4.0, 8.0, 12.0].map(|x| (EnemyKind::Turret, x, 0.4));
        let mut w = arena(0, l, &foes);
        w.step(
            &Intent {
                shoot_held: true,
                ..IDLE
            },
            SIM_DT,
        );
        assert_eq!(w.arcs.len(), 3);
        assert!(w.enemies.iter().all(|e| e.hp < e.max_hp));
    }

    #[test]
    fn shields_block_bolts() {
        let mut w = arena(0, Loadout::default(), &[(EnemyKind::Halberdier, 7.5, 0.0)]);
        w.enemies[0].facing = -1.0;
        w.step(
            &Intent {
                shoot_held: true,
                ..IDLE
            },
            SIM_DT,
        );
        run(&mut w, 0.32, IDLE);
        assert_eq!(count(&w, |e| matches!(e, EventKind::Blocked)), 1);
        assert_eq!(w.enemies[0].hp, w.enemies[0].max_hp);
    }

    fn hostile(w: &World, dx: f32, y: f32, vx: f32) -> Shot {
        let r = play_radius(&w.stage.profile, 0.0);
        Shot::hostile((w.player.body.theta + dx / r, y), (vx, 0.0))
    }

    #[test]
    fn enemy_bolts_hurt_unless_dashing() {
        let mut w = arena(2, Loadout::default(), &[]);
        w.shots.push(hostile(&w, 2.0, 1.0, -9.0));
        run(&mut w, 0.5, IDLE);
        assert_eq!(w.hull, BASE_HULL - 1);
        let mut w = arena(2, Loadout::default(), &[]);
        run(&mut w, 0.1, IDLE);
        w.shots.push(hostile(&w, 1.2, 1.0, -9.0));
        w.step(
            &Intent {
                dash_pressed: true,
                x: 1.0,
                ..IDLE
            },
            SIM_DT,
        );
        run(&mut w, 0.12, Intent { x: 1.0, ..IDLE });
        assert_eq!(w.hull, BASE_HULL, "dash i-frames failed");
    }

    #[test]
    fn slashing_a_bolt_sends_it_back() {
        let mut w = arena(0, Loadout::default(), &[(EnemyKind::Turret, 6.0, 0.4)]);
        let hp = w.enemies[0].hp;
        w.shots.push(hostile(&w, 2.2, 1.1, -9.0));
        w.step(&ATTACK, SIM_DT);
        run(&mut w, 0.7, IDLE);
        assert_eq!(count(&w, |e| matches!(e, EventKind::Parry)), 1);
        assert_eq!(w.hull, BASE_HULL);
        assert_eq!(w.enemies[0].hp, hp - PARRY_DAMAGE);
    }

    #[test]
    fn aether_capacitor_rewards_aerial_parries() {
        for (relic, bonus) in [(false, 0), (true, 1)] {
            let mut l = Loadout::default();
            if relic {
                l.take(Offer::Relic(Relic::AetherCapacitor));
            }
            let mut w = arena(2, l, &[]);
            w.player.body.y = 5.0;
            w.player.refill(&w.tech.clone());
            let before = w.player.dash_charges;
            w.shots.push(hostile(&w, 1.8, 6.0, -9.0));
            w.step(&ATTACK, SIM_DT);
            run(&mut w, 0.12, IDLE);
            assert!(w.player.ground.is_none());
            assert_eq!(w.player.dash_charges, before + bonus);
        }
    }

    #[test]
    fn vampiric_oil_heals_on_dash_kills_only() {
        for (since, healed) in [(0.2, true), (3.0, false)] {
            let mut l = Loadout::default();
            l.take(Offer::Relic(Relic::VampiricOil));
            let mut w = arena(2, l, &[(EnemyKind::Turret, 1.8, 0.0)]);
            w.hull = 2;
            w.enemies[0].hp = 1.0;
            w.player.since_dash = since;
            tap(&mut w, ATTACK);
            assert_eq!(w.slain, 1);
            assert_eq!(w.hull, if healed { 3 } else { 2 });
        }
    }

    #[test]
    fn slam_hits_around_and_ballast_widens_it() {
        for (relic, expect) in [(false, 1), (true, 2)] {
            let mut l = Loadout::default();
            if relic {
                l.take(Offer::Relic(Relic::HeavyBallast));
            }
            // At this radius 15 degrees is about 3.7 m.
            let foes = [
                (EnemyKind::Turret, 1.5, 0.0),
                (EnemyKind::Turret, -4.0, 0.0),
            ];
            let mut w = arena(1, l, &foes);
            w.player.body.y = 5.0;
            w.step(&Intent { y: -1.0, ..ATTACK }, SIM_DT);
            assert!(w.player.is_slamming());
            run(&mut w, 0.6, IDLE);
            assert_eq!(count(&w, |e| matches!(e, EventKind::Hit(_))), expect);
        }
    }

    #[test]
    fn down_alone_slams_even_out_of_a_strike() {
        let down = Intent { y: -1.0, ..IDLE };
        for (stage, slams) in [(0, false), (1, true)] {
            let foes = [(EnemyKind::Turret, 1.5, 0.0)];
            let mut w = arena(stage, Loadout::default(), &foes);
            w.player.body.y = 5.0;
            w.step(&ATTACK, SIM_DT);
            assert!(w.fight.swing.is_some());
            w.step(&down, SIM_DT);
            assert_eq!(w.player.is_slamming(), slams, "stage {stage}");
            run(&mut w, 0.15, down);
            assert_eq!(w.fight.swing.is_none(), slams, "stage {stage}");
            run(&mut w, 0.5, down);
            let hit = count(&w, |e| matches!(e, EventKind::Hit(_)));
            assert_eq!(hit, slams as usize, "stage {stage}");
        }
        // A tap during the freeze after a hit still counts.
        let mut w = arena(1, Loadout::default(), &[]);
        w.player.body.y = 6.0;
        w.step(&IDLE, SIM_DT);
        w.hitstop = 0.08;
        run(&mut w, 0.03, down);
        run(&mut w, 0.10, IDLE);
        assert!(w.player.is_slamming(), "the tap was swallowed");
    }

    #[test]
    fn down_strike_pogos_before_slam_is_learned() {
        let mut w = arena(0, Loadout::default(), &[(EnemyKind::Turret, 0.0, 0.0)]);
        w.player.body.y = 2.6;
        w.step(&Intent { y: -1.0, ..ATTACK }, SIM_DT);
        let mut top: f32 = 0.0;
        for _ in 0..60 {
            w.step(&IDLE, SIM_DT);
            top = top.max(w.player.body.vy);
        }
        assert!(top > 9.0, "no bounce: {top}");
    }

    #[test]
    fn thorns_and_executioner() {
        let mut l = Loadout::default();
        l.take(Offer::Relic(Relic::ExecutionersGear));
        let mut w = arena(0, l, &[(EnemyKind::Turret, 1.8, 0.0)]);
        w.enemies[0].hp = 2.4;
        w.enemies[0].max_hp = 10.0;
        w.wound(0, 2.0, 0.0);
        assert!(w.enemies[0].hp < 0.0, "wounded enemies should take 1.5x");
    }

    #[test]
    fn reaper_momentum_refills_dashes_on_kill() {
        let mut w = arena(5, Loadout::default(), &[(EnemyKind::Turret, 1.8, 5.0)]);
        w.player.body.y = 5.0;
        w.player.dash_charges = 0;
        w.enemies[0].hp = 0.5;
        w.step(&ATTACK, SIM_DT);
        for _ in 0..30 {
            w.step(&IDLE, SIM_DT);
            if w.slain == 1 {
                break;
            }
        }
        assert_eq!(w.slain, 1);
        assert_eq!(w.player.dash_charges, 2);
    }

    #[test]
    fn a_shrine_never_offers_what_is_already_carried() {
        let mut later = 0;
        for stage in 0..6 {
            for seed in 0..12 {
                let s = expand(stage, &stage_def(stage), seed);
                for card in 0..3 {
                    let mut w = World::new(s.clone(), tech_through(stage), Loadout::default());
                    for i in 0..w.shrines.len() {
                        let o = w.offers(i);
                        assert_eq!(o.len(), 3, "stage {stage} seed {seed} shrine {i}");
                        assert_eq!(o, w.offers(i), "the cards must hold still");
                        for x in &o {
                            let held = w.loadout.owns(*x);
                            assert!(!held, "stage {stage} seed {seed}: {} again", x.name());
                        }
                        w.commune(i, Some(o[card]));
                        later += (i > 0) as u32;
                    }
                }
            }
        }
        assert!(later > 0, "no stage has a second shrine to check");
    }

    #[test]
    fn a_rail_goes_through_everyone_even_as_they_fall() {
        let foes = [
            (EnemyKind::Turret, 5.0, 0.0),
            (EnemyKind::Turret, 5.9, 0.0),
            (EnemyKind::Turret, 8.0, 0.0),
        ];
        let l = Loadout {
            gun: Gun::CrossbowRailgun,
            ..Default::default()
        };
        let mut w = arena(0, l, &foes);
        // The first dies in passing, which moves the others down the list.
        for e in &mut w.enemies {
            (e.hp, e.max_hp) = (20.0, 20.0);
        }
        w.enemies[0].hp = 0.5;
        w.player.facing = 1.0;
        w.step(
            &Intent {
                shoot_held: true,
                ..IDLE
            },
            SIM_DT,
        );
        run(&mut w, 0.4, IDLE);
        assert_eq!(w.enemies.len(), 2);
        assert!(w.enemies.iter().all(|e| e.hp < e.max_hp), "one was missed");
    }

    #[test]
    fn shrines_grant_one_choice_and_repairs_heal() {
        let mut w = arena(0, Loadout::default(), &[]);
        let s = w.stage.shrines[0];
        assert!(w.shrine_in_reach().is_none());
        w.player.place(s.theta, s.y);
        run(&mut w, 0.1, IDLE);
        let i = w.shrine_in_reach().expect("standing at the shrine");
        assert_eq!(w.offers(i).len(), 3);
        w.commune(i, Some(Offer::Relic(Relic::ReinforcedHull)));
        assert_eq!((w.hull, w.max_hull), (BASE_HULL + 2, BASE_HULL + 2));
        assert!(w.shrine_in_reach().is_none(), "one blessing each");
        w.commune(i, Some(Offer::Relic(Relic::Stormglass)));
        assert!(!w.loadout.has(Relic::Stormglass));
        w.hull = 1;
        w.commune(1, None);
        assert_eq!(w.hull, 3);
    }
}
