//! One climb of one stratum: the authoritative game state, advanced in fixed
//! steps. It knows nothing about rendering or audio; everything they need is
//! either readable state or a drained [`Event`].

use crate::game::combat::{ArcFx, Fight, Shot, ShrineState};
use crate::game::enemies::Enemy;
use crate::game::loadout::{Loadout, Offer};
use crate::game::physics::play_radius;
use crate::game::platforms::HazardKind;
use crate::game::player::{Intent, MoveEvent, Player, TechSet};
use crate::game::props::{PropKind, Struck};
use crate::game::stage::{EnemyKind, Stage};
use crate::math::cylindrical::delta_theta;
use crate::math::rng::Rng;

pub const BASE_HULL: i32 = 5;
/// The gate opens for a player standing this close (metres).
const GATE_REACH: f32 = 0.9;

/// Something that happened at `(theta, y)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Event {
    pub kind: EventKind,
    pub theta: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EventKind {
    Move(MoveEvent),
    /// A crumbling ledge was stepped on / gave way.
    Crack,
    Collapse,
    PlayerHurt,
    /// Swallowed by the rising hazard and returned to safe ground.
    Swallowed,
    PlayerDied,
    GateOpened,
    /// Combo step of a swing that just began.
    Swing(u32),
    /// Damage dealt to an enemy.
    Hit(f32),
    Kill(EnemyKind),
    Shoot,
    EnemyShoot,
    Telegraph(EnemyKind),
    Lunge,
    Beam,
    Parry,
    Blocked,
    /// A shot died against masonry.
    Fizzle,
    /// Heavy Ballast wave; half-width in radians.
    Shockwave(f32),
    Healed,
    ShrineTaken,
    /// The architecture took a blow.
    Struck(Struck),
    /// A sleeping gargoyle tore itself off the wall.
    Awake,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Died,
    Cleared,
}

pub struct World {
    pub stage: Stage,
    pub route: Vec<Vec<u32>>,
    pub player: Player,
    pub tech: TechSet,
    /// Climb time in seconds; excludes hitstop and pauses.
    pub time: f32,
    pub rising_y: f32,
    pub best_y: f32,
    pub hull: i32,
    pub max_hull: i32,
    pub hitstop: f32,
    pub events: Vec<Event>,
    pub outcome: Option<Outcome>,
    pub loadout: Loadout,
    pub fight: Fight,
    pub enemies: Vec<Enemy>,
    pub shots: Vec<Shot>,
    pub arcs: Vec<ArcFx>,
    /// Parallel to `stage.shrines`.
    pub shrines: Vec<ShrineState>,
    pub slain: u32,
    /// Presses made during hitstop, delivered when time resumes.
    carried: Intent,
    safe: (f32, f32),
}

impl World {
    pub fn new(stage: Stage, tech: TechSet, loadout: Loadout) -> Self {
        let route = stage.course.route();
        // Begin a few strides before the first ledge, facing it.
        let first = &stage.course.platforms[route[1][0] as usize].home;
        let r = play_radius(&stage.profile, 0.0);
        let theta = first.theta - first.half_theta - 3.5 / r;
        let mut player = Player::new(theta, 0.0);
        player.refill(&tech);
        let enemies = stage
            .spawns
            .iter()
            .map(|s| Enemy::spawn(s, stage.index, &stage.course, &stage.profile))
            .collect();
        // Offers are fixed by the seed, so a retry meets the same shrines.
        let mut rng = Rng::new(stage.seed ^ (0x5A1E * (stage.index as u64 + 1)));
        let shrines = stage
            .shrines
            .iter()
            .map(|_| ShrineState {
                used: false,
                offers: Offer::roll(&mut rng, &loadout, &tech),
            })
            .collect();
        let max_hull = BASE_HULL + loadout.bonus_hull();
        Self {
            fight: Fight::new(loadout.max_ammo()),
            loadout,
            enemies,
            shots: Vec::new(),
            arcs: Vec::new(),
            shrines,
            slain: 0,
            route,
            safe: (player.body.theta, 0.0),
            player,
            tech,
            time: 0.0,
            rising_y: -9.0,
            best_y: 0.0,
            hull: max_hull,
            max_hull,
            hitstop: 0.0,
            events: Vec::new(),
            outcome: None,
            carried: Intent::default(),
            stage,
        }
    }

    pub fn emit(&mut self, kind: EventKind) {
        let (theta, y) = (self.player.body.theta, self.player.body.centre_y());
        self.events.push(Event { kind, theta, y });
    }

    /// Metres along the ring from the player to `theta`; positive is right.
    pub fn arc_to(&self, theta: f32) -> f32 {
        delta_theta(self.player.body.theta, theta)
            * play_radius(&self.stage.profile, self.player.body.y)
    }

    pub fn altitude(&self) -> f32 {
        self.stage.altitude(self.player.body.y)
    }

    pub fn step(&mut self, input: &Intent, dt: f32) {
        if self.outcome.is_some() {
            return;
        }
        let mut intent = *input;
        intent.jump_pressed |= self.carried.jump_pressed;
        intent.dash_pressed |= self.carried.dash_pressed;
        intent.attack_pressed |= self.carried.attack_pressed;
        if self.hitstop > 0.0 {
            self.hitstop -= dt;
            self.carried = intent;
            // Freeze interpolation too, or the player would jitter in place.
            self.player.prev = (self.player.body.theta, self.player.body.y);
            return;
        }
        self.carried = Intent::default();
        self.time += dt;

        for id in self.stage.course.step(dt) {
            let b = self.stage.course.platforms[id as usize].aabb;
            self.events.push(Event {
                kind: EventKind::Collapse,
                theta: b.theta,
                y: b.y_max,
            });
        }

        let mut moves = Vec::new();
        self.player.step(
            &intent,
            &self.stage.course,
            &self.stage.profile,
            &self.tech,
            dt,
            &mut moves,
        );
        for m in moves {
            self.emit(EventKind::Move(m));
            self.disturb(m);
        }
        if let Some(id) = self.player.ground {
            let (theta, impact) = (self.player.body.theta, self.player.impact);
            if self.stage.course.press(id, theta, impact) {
                self.emit(EventKind::Crack);
            }
        }
        self.gather_embers();

        self.track_safe_ground();
        self.step_combat(&intent, dt);
        self.check_hazards();
        self.advance_rising(dt);
        self.check_gate();
    }

    /// What the player's own movement does to the architecture.
    fn disturb(&mut self, m: MoveEvent) {
        let body = self.player.body;
        let r = play_radius(&self.stage.profile, body.y);
        self.stage.course.react(m, &body, r);
        match m {
            MoveEvent::SlamLand => self.slam_impact(),
            MoveEvent::PylonDash(_) => self.hitstop = self.hitstop.max(0.05),
            _ => {}
        }
    }

    /// Standing in front of a crypt door.
    pub fn door_in_reach(&self) -> bool {
        let b = &self.player.body;
        let r = |y: f32| play_radius(&self.stage.profile, y);
        self.player.ground.is_some()
            && self
                .stage
                .course
                .touching(&b.aabb(r(b.y)), r, |p| {
                    matches!(p.kind, PropKind::Door { .. })
                })
                .is_some()
    }

    fn gather_embers(&mut self) {
        let profile = &self.stage.profile;
        let me = self
            .player
            .body
            .aabb(play_radius(profile, self.player.body.y));
        let r = |y: f32| play_radius(profile, y);
        let found = self
            .stage
            .course
            .touching(&me, r, |p| p.kind == PropKind::Ember);
        if let Some(i) = found {
            self.stage.course.props[i].used = true;
            self.hull = (self.hull + 1).min(self.max_hull);
            self.fight.ammo = self.loadout.max_ammo();
            self.emit(EventKind::Healed);
        }
    }

    fn track_safe_ground(&mut self) {
        let Some(id) = self.player.ground else { return };
        self.best_y = self.best_y.max(self.player.body.y);
        let p = &self.stage.course.platforms[id as usize];
        let b = self
            .player
            .body
            .aabb(play_radius(&self.stage.profile, self.player.body.y));
        let clear = !self
            .stage
            .course
            .hazards
            .iter()
            .any(|h| h.aabb.overlaps(&b));
        if p.is_stable() && clear {
            self.safe = (self.player.body.theta, self.player.body.y);
        }
    }

    fn check_hazards(&mut self) {
        let r = play_radius(&self.stage.profile, self.player.body.y);
        let mut b = self.player.body.aabb(r);
        // Slightly forgiving hurtbox.
        b.half_theta *= 0.75;
        b.y_max -= 0.15;
        if let Some(h) = self.stage.course.hazard_hit(&b) {
            let away = -delta_theta(self.player.body.theta, h.aabb.theta).signum();
            let lift = if h.kind == HazardKind::Steam {
                12.0
            } else {
                10.0
            };
            self.hurt(1, away * 6.0, lift);
        }
    }

    fn advance_rising(&mut self, dt: f32) {
        let def = &self.stage.def.rising;
        if self.time > def.delay {
            self.rising_y += def.speed * dt;
        }
        // It never lags hopelessly far behind, and never climbs past the
        // closing terrace.
        self.rising_y = self
            .rising_y
            .max(self.best_y - def.max_lag)
            .min(self.stage.height - 7.0);
        if self.player.body.y < self.rising_y - 0.3 {
            self.swallow();
        }
    }

    /// Fell in: lose a pip and return to the last safe ledge.
    fn swallow(&mut self) {
        self.emit(EventKind::Swallowed);
        self.player.iframes = 0.0;
        self.hurt(1, 0.0, 0.0);
        if self.outcome.is_some() {
            return;
        }
        let (mut theta, mut y) = self.safe;
        if y < self.rising_y + 1.5 {
            // The safe ledge is gone: use the lowest stable step above it.
            let spot = self
                .route
                .iter()
                .flatten()
                .map(|i| &self.stage.course.platforms[*i as usize])
                .find(|p| p.is_stable() && p.home.y_max > self.rising_y + 2.0);
            if let Some(p) = spot {
                y = p.home.y_max;
                if !p.terrace {
                    theta = p.home.theta;
                }
            }
        }
        self.player.place(theta, y);
        self.player.iframes = 1.8;
        self.player.refill(&self.tech);
        // Give a little ground back so the respawn is never a death sentence.
        self.rising_y = self.rising_y.min(y - 5.0);
        self.best_y = self.best_y.min(y + self.stage.def.rising.max_lag - 5.0);
    }

    pub fn hurt(&mut self, amount: i32, vx: f32, vy: f32) -> bool {
        if self.player.iframes > 0.0 || self.outcome.is_some() {
            return false;
        }
        self.hull -= amount;
        self.player.iframes = crate::game::player::HURT_IFRAMES;
        self.player.launch(vx, vy, 0.20);
        self.hitstop = 0.085;
        self.emit(EventKind::PlayerHurt);
        if self.hull <= 0 {
            self.hull = 0;
            self.outcome = Some(Outcome::Died);
            self.emit(EventKind::PlayerDied);
        }
        true
    }

    fn check_gate(&mut self) {
        let on_top =
            self.player.ground.is_some() && (self.player.body.y - self.stage.height).abs() < 0.01;
        if on_top && self.arc_to(self.stage.gate).abs() < GATE_REACH {
            self.outcome = Some(Outcome::Cleared);
            self.emit(EventKind::GateOpened);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::timestep::SIM_DT;
    use crate::game::autopilot::Autopilot;
    use crate::game::props::Prop;
    use crate::game::stage::{expand, stage_def, tech_through};

    fn world(index: usize) -> World {
        World::new(
            expand(index, &stage_def(index), 0),
            tech_through(index),
            Loadout::default(),
        )
    }

    /// Let the bot play for up to `secs`, returning the finished world.
    fn autoplay(mut w: World, secs: f32) -> World {
        let mut bot = Autopilot::new(5);
        for _ in 0..(secs / SIM_DT) as u32 {
            let i = bot.play(&w);
            w.step(&i, SIM_DT);
            w.events.clear();
            assert!(w.player.body.y.is_finite() && w.player.body.theta.is_finite());
            if w.outcome.is_some() {
                break;
            }
        }
        w
    }

    #[test]
    fn standing_still_is_eventually_fatal() {
        let mut w = world(0);
        for _ in 0..(300.0 / SIM_DT) as u32 {
            w.step(&Intent::default(), SIM_DT);
            if w.outcome.is_some() {
                break;
            }
        }
        // The slag stops below the summit but must reach the ground floor.
        assert!(w.hull < BASE_HULL, "the rising slag never arrived");
    }

    /// Ground-floor world with the given props standing round theta 3.
    fn yard(index: usize, props: Vec<Prop>) -> World {
        let mut w = world(index);
        w.enemies.clear();
        w.stage.def.rising.delay = 1e9;
        w.stage.course.props = props;
        w.player.place(3.0, 0.0);
        for _ in 0..10 {
            w.step(&Intent::default(), SIM_DT);
        }
        w
    }

    fn saw(w: &World, k: EventKind) -> bool {
        w.events.iter().any(|e| e.kind == k)
    }

    #[test]
    fn a_blade_rings_bells_and_a_pogo_bounces_off_them() {
        let bell = PropKind::Bell {
            arc: 6.0,
            freeze: 3.0,
        };
        let r = 17.0;
        let mut w = yard(0, vec![Prop::new(bell, 3.0 + 1.2 / r, 1.0)]);
        let strike = Intent {
            attack_pressed: true,
            ..Default::default()
        };
        w.step(&strike, SIM_DT);
        for _ in 0..40 {
            w.step(&Intent::default(), SIM_DT);
        }
        assert!(saw(&w, EventKind::Struck(Struck::Bell)));
        assert!(!w.stage.course.waves.is_empty() || w.stage.course.props[0].sway != 0.0);
        // Falling onto it blade first throws you back up.
        let mut w = yard(0, vec![Prop::new(bell, 3.0, 2.0)]);
        w.player.place(3.0, 4.6);
        w.step(&Intent { y: -1.0, ..strike }, SIM_DT);
        let mut up: f32 = 0.0;
        for _ in 0..60 {
            w.step(&Intent::default(), SIM_DT);
            up = up.max(w.player.body.vy);
        }
        assert!(up > 10.0, "no bounce: {up}");
    }

    #[test]
    fn embers_mend_one_plate_once() {
        let mut w = yard(0, vec![Prop::new(PropKind::Ember, 3.0 + 1.5 / 17.0, 0.8)]);
        w.hull = 2;
        for _ in 0..60 {
            w.step(
                &Intent {
                    x: 1.0,
                    ..Default::default()
                },
                SIM_DT,
            );
        }
        assert_eq!(w.hull, 3);
        assert!(w.stage.course.props[0].used);
    }

    #[test]
    fn a_turret_can_be_baited_into_opening_a_facade() {
        let wall = PropKind::Facade { half: 1.5, h: 5.0 };
        let mut w = yard(0, vec![Prop::new(wall, 3.0 + 4.0 / 17.0, 0.0)]);
        w.shots.push(crate::game::combat::Shot::hostile(
            3.0 + 9.0 / 17.0,
            1.2,
            -9.0,
            0.0,
        ));
        for _ in 0..80 {
            w.step(&Intent::default(), SIM_DT);
        }
        assert!(saw(&w, EventKind::Struck(Struck::Shattered)));
        assert!(w.shots.is_empty(), "the bolt is spent on it");
        assert_eq!(w.hull, w.max_hull);
    }

    #[test]
    fn sleeping_gargoyles_wake_only_when_approached() {
        use crate::game::enemies::Mood;
        let mut w = yard(0, vec![]);
        let spawn = crate::game::stage::EnemySpawn {
            kind: EnemyKind::Gargoyle,
            theta: 3.0 + 12.0 / 17.0,
            y: 2.0,
            asleep: Some(6.0),
        };
        w.enemies = vec![Enemy::spawn(&spawn, 0, &w.stage.course, &w.stage.profile)];
        for _ in 0..240 {
            w.step(&Intent::default(), SIM_DT);
        }
        assert!(w.enemies[0].asleep.is_some() && w.enemies[0].mood == Mood::Idle);
        for _ in 0..90 {
            w.step(
                &Intent {
                    x: 1.0,
                    ..Default::default()
                },
                SIM_DT,
            );
        }
        assert!(saw(&w, EventKind::Awake));
        assert!(w.enemies[0].asleep.is_none());
    }

    #[test]
    fn swallowed_players_return_above_the_hazard() {
        let mut w = world(0);
        w.time = 100.0;
        w.rising_y = 20.0;
        w.best_y = 22.0;
        w.player.place(2.0, 10.0);
        w.step(&Intent::default(), SIM_DT);
        assert_eq!(w.hull, BASE_HULL - 1);
        assert!(w.player.body.y > w.rising_y + 3.0);
        assert!(w.player.iframes > 1.0);
    }

    #[test]
    fn iframes_prevent_chained_damage() {
        let mut w = world(0);
        assert!(w.hurt(1, 0.0, 0.0));
        assert!(!w.hurt(1, 0.0, 0.0));
        assert_eq!(w.hull, BASE_HULL - 1);
    }

    #[test]
    fn presses_during_hitstop_are_delivered_afterwards() {
        let mut w = world(0);
        for _ in 0..30 {
            w.step(&Intent::default(), SIM_DT);
        }
        w.hitstop = 0.05;
        w.step(
            &Intent {
                jump_pressed: true,
                jump_held: true,
                ..Default::default()
            },
            SIM_DT,
        );
        for _ in 0..12 {
            w.step(
                &Intent {
                    jump_held: true,
                    ..Default::default()
                },
                SIM_DT,
            );
        }
        assert!(w.player.body.vy > 5.0, "jump was swallowed by hitstop");
    }

    /// The bot fights and climbs with enemies awake. It is no expert, so it
    /// is patched up as it goes; what matters is that every stratum can be
    /// finished and nothing breaks along the way.
    fn soak(index: usize) {
        let mut w = world(index);
        let mut bot = Autopilot::new(9);
        let mut worst = 0;
        for _ in 0..(420.0 / SIM_DT) as u32 {
            let i = bot.play(&w);
            w.step(&i, SIM_DT);
            worst = worst.max(w.shots.len());
            w.events.clear();
            if w.hull < 3 && w.outcome.is_none() {
                w.hull = w.max_hull;
            }
            let b = &w.player.body;
            assert!(b.y.is_finite() && b.theta.is_finite() && b.y > w.rising_y - 2.0);
            assert!(w.hull <= w.max_hull);
            assert!(w.enemies.iter().all(|e| e.body.y.is_finite()));
            if w.outcome.is_some() {
                break;
            }
        }
        assert_eq!(
            w.outcome,
            Some(Outcome::Cleared),
            "{} stalled at y={:.0} of {:.0} after {:.0}s",
            w.stage.def.name,
            w.player.body.y,
            w.stage.height,
            w.time
        );
        assert!(worst < 200, "shots are piling up: {worst}");
    }

    macro_rules! soak {
        ($($name:ident: $i:expr;)*) => {$(
            #[test]
            fn $name() { soak($i); }
        )*};
    }

    soak! {
        soak_stratum_1: 0;
        soak_stratum_2: 1;
        soak_stratum_3: 2;
        soak_stratum_4: 3;
        soak_stratum_5: 4;
        soak_stratum_6: 5;
    }

    #[test]
    fn autopilot_clears_the_first_stratum() {
        let w = autoplay(world(0), 240.0);
        assert_eq!(w.outcome, Some(Outcome::Cleared), "y={}", w.player.body.y);
        assert!(w.time > 15.0, "suspiciously fast: {}", w.time);
    }
}
