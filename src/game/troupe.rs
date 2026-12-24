//! What the enemy classes do to the world: smoke, judgement, summoning, theft
//! and song. `enemies/classes.rs` decides when.

use crate::game::combat::Shot;
use crate::game::enemies::{Action, Enemy, Mood, Told};
use crate::game::physics::play_radius;
use crate::game::props::{Prop, PropKind, WAVE_HEIGHT, WAVE_SPEED};
use crate::game::stage::{EnemyKind, EnemySpawn};
use crate::game::world::{EventKind, Strike, World};
use crate::math::cylindrical::{delta_theta, wrap_theta};
use crate::math::smoothstep;

pub const SMOKE_TIME: f32 = 4.0;
const SMOKE_HALF: f32 = 2.5;
const SMOKE_TALL: f32 = 2.6;
/// A slam this near blows a cloud away.
const GUST: f32 = 5.0;
/// How far a litany, a song and a thief can reach, in metres.
const LITANY_REACH: f32 = 8.0;
const SONG_REACH: f32 = 12.0;
const THIEF_REACH: f32 = 8.0;
const MEND: f32 = 0.30;
/// Seconds a real bell leaves a bard's audience reeling.
const DEAFENED: f32 = 2.0;
const ARROW_SPEED: f32 = 20.0;

/// A cloud of soot. It hangs in the air, so a turning tower slides out of it.
#[derive(Debug, Clone, Copy)]
pub struct Smoke {
    pub theta: f32,
    /// The floor it was thrown on.
    pub y: f32,
    /// Half its width in metres; never wider than its ledge.
    pub half: f32,
    pub t: f32,
    pub by: u32,
}

impl Smoke {
    pub fn holds(&self, theta: f32, y: f32, r: f32) -> bool {
        (delta_theta(self.theta, theta) * r).abs() < self.half + 0.2
            && (-0.6..SMOKE_TALL).contains(&(y - self.y))
    }

    /// 0..1, billowing out and thinning away.
    pub fn thickness(&self) -> f32 {
        smoothstep(0.0, 0.25, self.t) * (1.0 - smoothstep(SMOKE_TIME - 0.7, SMOKE_TIME, self.t))
    }
}

impl World {
    /// Tell every enemy what it could not know by itself.
    pub fn brief_enemies(&mut self) {
        let grounded = self.player.ground.is_some();
        let profile = &self.stage.profile;
        let spot = |e: &Enemy| (e.body.theta, e.body.centre_y());
        let apart = |a: (f32, f32), b: (f32, f32)| {
            (delta_theta(a.0, b.0) * play_radius(profile, a.1)).hypot(b.1 - a.1)
        };
        let songs: Vec<_> = self
            .enemies
            .iter()
            .filter_map(|e| e.conducts().map(|k| (e.id, spot(e), k)))
            .collect();
        let told: Vec<Told> = self
            .enemies
            .iter()
            .map(|e| {
                let at = spot(e);
                let mut t = Told {
                    grounded,
                    ..Told::default()
                };
                if (at.1 - self.player.body.y).abs() > 24.0 {
                    return t;
                }
                let r = play_radius(profile, at.1);
                t.smoke = self.smokes.iter().any(|s| s.holds(at.0, e.body.y, r));
                t.beat = songs
                    .iter()
                    .find(|(id, from, _)| *id != e.id && apart(*from, at) < SONG_REACH)
                    .map(|s| s.2);
                match e.kind {
                    EnemyKind::Votary => {
                        t.patient = self
                            .enemies
                            .iter()
                            .filter(|p| p.id != e.id && p.hp > 0.0 && p.hp < p.max_hp * 0.5)
                            .filter(|p| {
                                p.craft.master.is_none() && apart(spot(p), at) < LITANY_REACH
                            })
                            .map(|p| p.id)
                            .next();
                    }
                    EnemyKind::Binder => {
                        let mine = |b: &&Enemy| b.craft.master == Some(e.id);
                        t.brood = self.enemies.iter().filter(mine).count() as u32;
                    }
                    EnemyKind::Imp => {
                        // It cannot tell a false ember from a real one either.
                        let real = self.stage.course.props.iter();
                        let real = real.filter(|p| p.kind == PropKind::Ember && !p.used);
                        let lies = self.enemies.iter().filter(|f| f.is_lure());
                        t.prize = real
                            .map(|p| (p.theta, p.y))
                            .chain(lies.map(&spot))
                            .filter(|p| apart(at, *p) < THIEF_REACH)
                            .min_by(|a, b| apart(at, *a).total_cmp(&apart(at, *b)));
                    }
                    _ => {}
                }
                t
            })
            .collect();
        let mut exposed = Vec::new();
        for (e, t) in self.enemies.iter_mut().zip(told) {
            // Its cloud is still there, but it is not in it any more.
            if e.craft.lurks && !t.smoke && self.smokes.iter().any(|s| s.by == e.id) {
                exposed.push(e.id);
            }
            e.craft.told = t;
        }
        for id in exposed {
            self.expose(id);
        }
    }

    /// Catch a sweep out of its smoke: it stumbles about in plain sight.
    fn expose(&mut self, id: u32) {
        if let Some(e) = self.enemies.iter_mut().find(|e| e.id == id) {
            e.daze(1.2);
            let at = (e.body.theta, e.body.centre_y());
            self.at(EventKind::Exposed, at.0, at.1);
        }
    }

    /// Carry out what enemy `n` has decided to do.
    pub fn perform(&mut self, n: usize, a: Action) {
        let e = &self.enemies[n];
        let (id, body) = (e.id, e.body);
        let (theta, y) = (body.theta, body.centre_y());
        let r = play_radius(&self.stage.profile, body.y);
        match a {
            Action::Smoke => {
                // Never past the ends of the ledge: they must stay in view.
                let ledge = e
                    .ledge
                    .and_then(|i| self.stage.course.platforms.get(i as usize));
                let (mid, half) = match ledge {
                    Some(p) => {
                        let half = (p.aabb.half_theta * r - 0.7).clamp(0.8, SMOKE_HALF);
                        let slack = (p.aabb.half_theta - (half + 0.7) / r).max(0.0);
                        let off = delta_theta(p.aabb.theta, theta).clamp(-slack, slack);
                        (wrap_theta(p.aabb.theta + off), half)
                    }
                    None => (theta, SMOKE_HALF),
                };
                self.smokes.push(Smoke {
                    theta: mid,
                    y: body.y,
                    half,
                    t: 0.0,
                    by: id,
                });
                self.at(EventKind::Smoke, mid, y);
            }
            Action::Judge => {
                let b = self.player.body;
                self.strikes.push(Strike {
                    theta: b.theta,
                    y: b.y,
                    t: 0.0,
                    by: Some(id),
                });
            }
            Action::Chant => self.at(EventKind::Chant, theta, y),
            Action::Mend => {
                let other = self.enemies[n].craft.told.patient;
                let own = self.enemies[n].hp / self.enemies[n].max_hp;
                let to = other
                    .and_then(|id| self.enemies.iter().position(|e| e.id == id))
                    .filter(|i| self.enemies[*i].hp / self.enemies[*i].max_hp < own)
                    .unwrap_or(n);
                let e = &mut self.enemies[to];
                e.hp = (e.hp + e.max_hp * MEND).min(e.max_hp);
                let at = (e.body.theta, e.body.centre_y());
                self.at(EventKind::Mended, at.0, at.1);
            }
            Action::Spill => {
                let ember = Prop::new(PropKind::Ember, theta, body.y + 0.9);
                self.stage.course.props.push(ember);
                self.at(EventKind::Broken, theta, y);
            }
            Action::Summon => {
                let c = &mut self.enemies[n].craft;
                c.verse += 1;
                let (tier, walker) = (c.tier, c.tier >= 4 && c.verse % 2 == 1);
                let calls: &[(EnemyKind, f32, f32)] = if walker {
                    &[(EnemyKind::HollowWalker, 3.0, 0.0)]
                } else {
                    &[(EnemyKind::Imp, -1.4, 1.6), (EnemyKind::Imp, 1.4, 2.4)]
                };
                for (kind, dx, up) in calls {
                    let spawn = EnemySpawn {
                        kind: *kind,
                        theta: wrap_theta(theta + dx / r),
                        y: body.y + up,
                        asleep: None,
                    };
                    let mut e = Enemy::spawn(&spawn, tier, &self.stage.course, &self.stage.profile);
                    e.craft.master = Some(id);
                    self.at(EventKind::Summoned, spawn.theta, spawn.y + 0.8);
                    self.enemies.push(e);
                }
            }
            Action::Hex { vx, vy } => {
                self.at(EventKind::EnemyShoot, theta, y);
                self.shots.push(Shot {
                    color: [176, 84, 255],
                    ..Shot::hostile((theta, y), (vx, vy))
                });
            }
            Action::Loose { dir } => {
                self.at(EventKind::EnemyShoot, theta, y);
                self.shots.push(Shot {
                    color: [240, 214, 160],
                    orbits: true,
                    life: f32::MAX,
                    ..Shot::hostile((theta, body.y + 0.95), (dir * ARROW_SPEED, 0.0))
                });
            }
            Action::Beat(k) => self.at(EventKind::Beat(k), theta, y),
            Action::Snatch => self.snatch(n),
            _ => {}
        }
    }

    /// An imp has reached an ember, or something that looks like one.
    fn snatch(&mut self, n: usize) {
        let b = self.enemies[n].body;
        let r = play_radius(&self.stage.profile, b.y);
        let close =
            |theta: f32, y: f32| (delta_theta(b.theta, theta) * r).hypot(y - b.centre_y()) < 1.0;
        let lure = self
            .enemies
            .iter()
            .position(|e| e.is_lure() && close(e.body.theta, e.body.centre_y()));
        if let Some(i) = lure {
            // Eaten, and the game is up.
            self.enemies[n].hp = 0.0;
            self.enemies[i].asleep = None;
            self.at(EventKind::Lunge, b.theta, b.centre_y());
            return;
        }
        let props = &mut self.stage.course.props;
        let real = |p: &Prop| p.kind == PropKind::Ember && !p.used && close(p.theta, p.y);
        if let Some(i) = props.iter().position(real) {
            props[i].used = true;
            self.enemies[n].craft.loot = Some(i);
            self.at(EventKind::Snatched, b.theta, b.centre_y());
        }
    }

    /// Give back whatever ember a dead enemy was carrying.
    pub fn drop_loot(&mut self, e: &Enemy) {
        let Some(i) = e.craft.loot else { return };
        if let Some(p) = self.stage.course.props.get_mut(i) {
            (p.used, p.theta, p.y) = (false, e.body.theta, e.body.y + 0.45);
        }
    }

    /// A slam at `(theta, y)` blows away any smoke nearby.
    pub fn blow_smoke(&mut self, theta: f32, y: f32) {
        let r = play_radius(&self.stage.profile, y);
        let hit = |s: &Smoke| {
            (delta_theta(s.theta, theta) * r).abs() < GUST + s.half && (s.y - y).abs() < 3.0
        };
        let blown: Vec<Smoke> = self.smokes.iter().copied().filter(hit).collect();
        self.smokes.retain(|s| !hit(s));
        for s in blown {
            self.at(EventKind::Smoke, s.theta, s.y + 1.0);
            let hiding = |e: &&Enemy| e.id == s.by && e.craft.lurks;
            if self.enemies.iter().any(|e| hiding(&e)) {
                self.expose(s.by);
            }
        }
    }

    /// A real bell drowns out a bard and breaks a litany.
    pub fn deafen(&mut self, dt: f32) {
        let mut silenced = false;
        for w in &self.stage.course.waves {
            let (front, before) = (w.front(), w.front() - WAVE_SPEED * dt);
            for e in &mut self.enemies {
                let d = delta_theta(w.theta, e.body.theta).abs();
                if d >= before && d <= front && (e.body.y - w.y).abs() < WAVE_HEIGHT {
                    silenced |= e.conducts().is_some();
                    if e.kind == EnemyKind::Carillonneur || e.is_channelling() {
                        e.daze(DEAFENED);
                    }
                }
            }
        }
        // Everyone who was keeping its time loses it with it.
        if silenced {
            let audience = |e: &&mut Enemy| e.craft.told.beat.is_some();
            self.enemies
                .iter_mut()
                .filter(audience)
                .for_each(|e| e.daze(DEAFENED));
        }
    }

    pub fn step_smoke(&mut self, dt: f32) {
        for s in &mut self.smokes {
            s.t += dt;
        }
        self.smokes.retain(|s| s.t < SMOKE_TIME);
        // A judgement dies with whoever called for it, or loses their nerve.
        let enemies = &self.enemies;
        let stands = |id: u32| {
            let caller = enemies.iter().find(|e| e.id == id);
            caller.is_some_and(|e| e.mood != Mood::Stagger)
        };
        self.strikes
            .retain(|s| s.t >= crate::game::world::STRIKE_TIME || s.by.is_none_or(stands));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::timestep::SIM_DT;
    use crate::game::loadout::{Loadout, Offer, Relic};
    use crate::game::player::Intent;
    use crate::game::stage::{expand, stage_def, tech_through};
    use std::f32::consts::{PI, TAU};

    /// The ground floor of a stratum with chosen enemies, metres from the
    /// hunter and above the floor.
    fn den(stage: usize, foes: &[(EnemyKind, f32, f32)]) -> World {
        let s = expand(stage, &stage_def(stage), 0);
        let mut w = World::new(s, tech_through(stage), Loadout::default());
        w.stage.def.rising.delay = 1e9;
        w.stage.course.props.clear();
        w.stage.course.hazards.clear();
        w.player.place(3.0, 0.0);
        let r = play_radius(&w.stage.profile, 0.0);
        w.enemies = foes
            .iter()
            .map(|(kind, dx, y)| {
                let s = EnemySpawn {
                    kind: *kind,
                    theta: 3.0 + dx / r,
                    y: *y,
                    asleep: None,
                };
                Enemy::spawn(&s, stage, &w.stage.course, &w.stage.profile)
            })
            .collect();
        w.events.clear();
        w
    }

    fn run(w: &mut World, secs: f32, i: Intent) {
        for _ in 0..(secs / SIM_DT) as u32 {
            w.hull = w.max_hull;
            w.step(&i, SIM_DT);
        }
    }

    fn until(w: &mut World, secs: f32, f: impl Fn(&World) -> bool) -> bool {
        for _ in 0..(secs / SIM_DT) as u32 {
            if f(w) {
                return true;
            }
            w.hull = w.max_hull;
            w.step(&Intent::default(), SIM_DT);
        }
        false
    }

    fn saw(w: &World, k: EventKind) -> bool {
        w.events.iter().any(|e| e.kind == k)
    }

    const TURN: Intent = Intent {
        x: 0.0,
        y: 0.0,
        turn: 1.0,
        jump_pressed: false,
        jump_held: false,
        dash_pressed: false,
        grapple_held: false,
        attack_pressed: false,
        shoot_held: false,
        interact_pressed: false,
    };

    #[test]
    fn turning_the_tower_or_slamming_strips_the_smoke_away() {
        let hiding = |w: &World| w.enemies[0].craft.veil > 0.9;
        for slam in [false, true] {
            let mut w = den(1, &[(EnemyKind::Sootcloak, 6.0, 0.0)]);
            // On its own patch, as if on a ledge the hunter is not on.
            w.enemies[0].ledge = Some(7777);
            assert!(until(&mut w, 6.0, hiding), "never hid");
            w.enemies[0].hold_fire(3.0);
            w.events.clear();
            if slam {
                w.player.body.y = 3.0;
                w.player.ground = None;
                w.step(
                    &Intent {
                        y: -1.0,
                        ..Intent::default()
                    },
                    SIM_DT,
                );
                run(&mut w, 0.5, Intent::default());
            } else {
                run(&mut w, 1.1, TURN);
            }
            assert!(saw(&w, EventKind::Exposed), "slam: {slam}");
            assert!(w.enemies[0].craft.veil < 0.5 && w.enemies[0].mood == Mood::Stagger);
        }
    }

    #[test]
    fn a_judgement_can_be_walked_out_of_or_stopped() {
        for (walk, kill) in [(false, false), (true, false), (false, true)] {
            let mut w = den(3, &[(EnemyKind::Votary, 7.0, 0.0)]);
            assert!(until(&mut w, 6.0, |w| !w.strikes.is_empty()));
            w.events.clear();
            if kill {
                w.enemies[0].hp = 0.0;
            }
            let x = if walk { -1.0 } else { 0.0 };
            run(
                &mut w,
                1.15,
                Intent {
                    x,
                    ..Intent::default()
                },
            );
            let hurt = saw(&w, EventKind::PlayerHurt);
            assert_eq!(hurt, !walk && !kill, "walk {walk} kill {kill}");
        }
    }

    #[test]
    fn a_broken_litany_spills_an_ember_and_a_bell_breaks_one() {
        let sings = |w: &World| w.enemies[0].litany().is_some();
        let mut w = den(3, &[(EnemyKind::Votary, 6.5, 0.0)]);
        w.enemies[0].hp = 3.0;
        assert!(until(&mut w, 9.0, sings), "never sang");
        w.wound(0, 2.0, 0.0);
        run(&mut w, 0.1, Intent::default());
        let spilled = |w: &World| {
            let live = |p: &&Prop| p.kind == PropKind::Ember && !p.used;
            w.stage.course.props.iter().filter(live).count()
        };
        assert_eq!(spilled(&w), 1);
        // A bell does the same from across the tower.
        let mut w = den(3, &[(EnemyKind::Votary, 6.5, 0.0)]);
        w.enemies[0].hp = 3.0;
        assert!(until(&mut w, 9.0, sings));
        w.stage.course.waves.push(crate::game::props::Wave {
            theta: w.enemies[0].body.theta + 0.3,
            y: 1.0,
            age: 0.0,
            reach: PI,
            freeze: 0.0,
        });
        run(&mut w, 0.3, Intent::default());
        assert!(!sings(&w) && w.enemies[0].craft.daze > 1.0);
        // Left alone it heals, itself or whoever is worse off.
        let foes = [(EnemyKind::Votary, 6.5, 0.0), (EnemyKind::Turret, 9.0, 1.0)];
        let mut w = den(3, &foes);
        w.enemies[1].hp = 1.0;
        assert!(
            until(&mut w, 12.0, |w| w.enemies[1].hp > 2.0),
            "no help came"
        );
        assert!(saw(&w, EventKind::Mended));
    }

    #[test]
    fn whatever_a_binder_calls_up_goes_down_with_it() {
        for (stage, kind, n) in [(2, EnemyKind::Imp, 2), (4, EnemyKind::HollowWalker, 1)] {
            let mut w = den(stage, &[(EnemyKind::Binder, 6.0, 1.0)]);
            assert!(until(&mut w, 6.0, |w| w.enemies.len() > 1));
            let called = w.enemies.iter().filter(|e| e.kind == kind).count();
            assert_eq!((called, w.enemies.len()), (n, n + 1));
            // Bound creatures feed no relic: they could be farmed for ever.
            w.loadout.take(Offer::Relic(Relic::VampiricOil));
            w.player.since_dash = 0.0;
            w.hull = 2;
            w.enemies[1].hp = 0.0;
            w.step(&Intent::default(), SIM_DT);
            assert_eq!(w.hull, 2, "an imp healed the hunter");
            w.enemies[0].hp = 0.0;
            run(&mut w, 0.2, Intent::default());
            assert!(w.enemies.is_empty(), "{:?} left behind", w.enemies.len());
        }
    }

    #[test]
    fn imps_steal_embers_and_give_them_back_dead() {
        let mut w = den(2, &[(EnemyKind::Imp, 5.0, 2.0)]);
        let r = play_radius(&w.stage.profile, 0.0);
        let ember = Prop::new(PropKind::Ember, 3.0 + 9.0 / r, 2.0);
        w.stage.course.props.push(ember);
        assert!(until(&mut w, 6.0, |w| w.stage.course.props[0].used));
        assert_eq!(w.enemies[0].craft.loot, Some(0));
        run(&mut w, 1.0, Intent::default());
        let at = w.enemies[0].body.theta;
        w.enemies[0].hp = 0.0;
        w.step(&Intent::default(), SIM_DT);
        let p = &w.stage.course.props[0];
        assert!(!p.used && delta_theta(p.theta, at).abs() < 0.1);
    }

    #[test]
    fn a_false_ember_floats_bites_and_gives_up_the_real_one() {
        let mut w = den(2, &[]);
        let r = play_radius(&w.stage.profile, 0.0);
        let mut real = Prop::new(PropKind::Ember, 3.0 + 6.0 / r, 1.2);
        real.used = true;
        w.stage.course.props.push(real);
        let s = EnemySpawn {
            kind: EnemyKind::FalseEmber,
            theta: 3.0 + 6.0 / r,
            y: 0.75,
            asleep: Some(2.6),
        };
        let e = Enemy::spawn(&s, 2, &w.stage.course, &w.stage.profile);
        assert_eq!(e.craft.loot, Some(0));
        w.enemies.push(e);
        run(&mut w, 1.0, Intent::default());
        assert!(w.enemies[0].is_lure(), "woke too soon");
        // Anything fixed to the tower keeps its bearing as it turns.
        let before = w.enemies[0].body.theta;
        run(&mut w, 0.5, TURN);
        assert!(delta_theta(before, w.enemies[0].body.theta).abs() > 0.05);
        // Walk up to it.
        let near = w.enemies[0].body.theta;
        w.player.place(near - 1.5 / r, 0.0);
        w.events.clear();
        run(&mut w, 1.5, Intent::default());
        assert!(!w.enemies[0].is_lure() && saw(&w, EventKind::PlayerHurt));
        w.enemies[0].hp = 0.0;
        w.step(&Intent::default(), SIM_DT);
        assert!(!w.stage.course.props[0].used, "kept the ember");
        // An imp is no better at telling them apart.
        let mut w = den(2, &[(EnemyKind::Imp, 6.0, 2.0)]);
        let e = Enemy::spawn(&s, 2, &w.stage.course, &w.stage.profile);
        w.enemies.push(e);
        assert!(until(&mut w, 6.0, |w| w.enemies.len() == 1), "not eaten");
        assert_eq!(w.enemies[0].kind, EnemyKind::FalseEmber);
    }

    #[test]
    fn an_arrow_comes_round_behind_with_a_warning_and_can_be_sent_back() {
        for bat in [false, true] {
            let mut w = den(0, &[]);
            let s = EnemySpawn {
                kind: EnemyKind::Archer,
                theta: 3.0 + TAU / 4.0,
                y: 0.0,
                asleep: None,
            };
            let e = Enemy::spawn(&s, 0, &w.stage.course, &w.stage.profile);
            w.enemies.push(e);
            let full = w.enemies[0].hp;
            w.player.facing = 1.0;
            assert!(until(&mut w, 4.0, |w| !w.shots.is_empty()));
            assert!(w.shots[0].vx > 0.0, "it shoots away from the hunter");
            let (mut warned, mut struck) = (None, None);
            for i in 0..(9.0 / SIM_DT) as u32 {
                let t = i as f32 * SIM_DT;
                w.hull = w.max_hull;
                w.shots.truncate(1);
                // It comes in from the left, so face left to meet it.
                let gap = w.shots.first().map_or(99.0, |s| -w.arc_to(s.theta));
                let swing = bat && (0.0..3.4).contains(&gap);
                let i = Intent {
                    x: if bat && warned.is_some() { -0.31 } else { 0.0 },
                    attack_pressed: swing && w.fight.swing.is_none(),
                    ..Intent::default()
                };
                w.step(&i, SIM_DT);
                if saw(&w, EventKind::Incoming) && warned.is_none() {
                    warned = Some(t);
                }
                if saw(&w, EventKind::PlayerHurt) {
                    struck = Some(t);
                    break;
                }
                if w.enemies.is_empty() || w.enemies[0].hp < full {
                    break;
                }
            }
            if bat {
                assert!(struck.is_none(), "not batted away");
                assert!(w.enemies.is_empty() || w.enemies[0].hp < full);
            } else {
                let gap = struck.expect("never arrived") - warned.expect("no whine");
                assert!((0.55..1.0).contains(&gap), "{gap}s of warning");
            }
        }
    }

    #[test]
    fn a_bard_keeps_time_until_a_real_bell_drowns_it_out() {
        let foes = [
            (EnemyKind::Carillonneur, 8.0, 0.0),
            (EnemyKind::Turret, 5.0, 2.0),
        ];
        let mut w = den(2, &foes);
        run(&mut w, 1.0, Intent::default());
        assert!(w.enemies[1].craft.told.beat.is_some());
        let theta = w.enemies[0].body.theta;
        w.stage.course.waves.push(crate::game::props::Wave {
            theta,
            y: 1.0,
            age: 0.0,
            reach: PI,
            freeze: 0.0,
        });
        run(&mut w, 0.4, Intent::default());
        assert!(w.enemies.iter().all(|e| e.craft.daze > 1.0));
        assert!(w.enemies[0].conducts().is_none());
    }
}
