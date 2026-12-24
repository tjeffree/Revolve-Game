//! One climb of one stratum: the authoritative game state, advanced in fixed
//! steps. It knows nothing about rendering or audio; everything they need is
//! either readable state or a drained [`Event`].

use crate::game::combat::{ArcFx, Fight, Shot, ShrineState};
use crate::game::enemies::Enemy;
use crate::game::ghost::Moment;
use crate::game::loadout::{Loadout, Offer, Relic};
use crate::game::physics::play_radius;
use crate::game::platforms::HazardKind;
use crate::game::player::{Intent, MoveEvent, Player, TechSet};
use crate::game::props::{PropKind, Struck};
use crate::game::stage::{EnemyKind, Quirk, Stage};
use crate::game::troupe::Smoke;
use crate::game::warden::{Deed, Mood, Warden};
use crate::math::cylindrical::{delta_theta, wrap_theta};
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
    /// The tower is being turned.
    Grind,
    /// One of the hunter's own shots is about to arrive from behind.
    Incoming,
    Warden(Deed),
    Lightning,
    /// A flask of soot has burst, or a cloud been blown away.
    Smoke,
    /// A sweep caught out of its cloud.
    Exposed,
    /// A paladin's litany: begun, finished, or broken off.
    Chant,
    Mended,
    Broken,
    /// Its light coming down.
    Judgement,
    Summoned,
    Snatched,
    /// One of the four beats of a bard's bar.
    Beat(u8),
    /// Embers do not tick.
    Tick,
}

/// What last did the hunter any harm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Harm {
    Slag,
    Hazard(HazardKind),
    Lightning,
    Judgement,
    Bolt,
    /// Something that came round the tower.
    LongShot,
    OwnShot,
    Foe(EnemyKind),
    Warden,
}

impl Harm {
    /// To follow "Struck by" or "Felled by".
    pub fn name(self) -> &'static str {
        match self {
            Harm::Slag => "the slag",
            Harm::Hazard(HazardKind::Steam) => "scalding steam",
            Harm::Hazard(HazardKind::Arc) => "a live rail",
            Harm::Hazard(HazardKind::Spikes) => "spikes",
            Harm::Lightning => "lightning",
            Harm::Judgement => "a Votary's judgement",
            Harm::Bolt => "a bolt",
            Harm::LongShot => "a shot from round the tower",
            Harm::OwnShot => "your own shot, come home",
            Harm::Warden => "the Warden",
            Harm::Foe(k) => match k {
                EnemyKind::Halberdier => "a Halberdier",
                EnemyKind::Gargoyle => "a Gargoyle",
                EnemyKind::Turret => "a Turret's beam",
                EnemyKind::Sootcloak => "a Sootcloak",
                EnemyKind::Votary => "a Votary's mace",
                EnemyKind::Binder => "a Binder",
                EnemyKind::Imp => "an Imp",
                EnemyKind::HollowWalker => "a Hollow Walker",
                EnemyKind::Archer => "a Meridian Archer",
                EnemyKind::Carillonneur => "a Carillonneur",
                EnemyKind::FalseEmber => "a False Ember",
            },
        }
    }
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
    /// Bars the gate at the summit.
    pub warden: Option<Warden>,
    pub slain: u32,
    /// Presses made during hitstop, delivered when time resumes.
    carried: Intent,
    /// Last good footing: a ledge and the bearing from its middle, or a
    /// bearing on a floor; and its height.
    safe: (Option<u32>, f32, f32),
    /// Counts down to the next groan of the turning tower.
    grind: f32,
    /// Boiler Heart: thrown, and yet to land.
    pub heated: bool,
    /// The chain ferry has been taken; it does not come back twice.
    pub ferried: bool,
    /// Multiplies every blow the hunter lands.
    pub might: f32,
    /// Hull before any relic, and a multiplier on how far the tower turns.
    pub plates: i32,
    pub wind: f32,
    /// Lightning about to strike, and seconds until the next looks for us.
    pub strikes: Vec<Strike>,
    next_strike: f32,
    pub smokes: Vec<Smoke>,
    /// What did it, and where: set just before each call to [`World::hurt`].
    pub blame: Option<Harm>,
    pub blame_at: (f32, f32),
    /// Blows taken on this climb.
    pub hits: u32,
}

/// Lightning gathering over a bearing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strike {
    pub theta: f32,
    pub y: f32,
    /// Counts up to [`STRIKE_TIME`].
    pub t: f32,
    /// The paladin who called for it, if it is a judgement and not weather.
    pub by: Option<u32>,
}

/// Seconds of warning before lightning lands.
pub const STRIKE_TIME: f32 = 1.0;

impl World {
    pub fn new(stage: Stage, tech: TechSet, loadout: Loadout) -> Self {
        let route = stage.course.route();
        // Begin a few strides before the first ledge, facing it.
        let first = &stage.course.platforms[route[1][0] as usize].home;
        let r = play_radius(&stage.profile, 0.0);
        let theta = first.theta - first.half_theta - 3.5 / r;
        let mut player = Player::new(theta, 0.0);
        player.refill(&tech);
        player.max_torque = loadout.torque();
        player.torque = player.max_torque;
        let enemies = stage
            .spawns
            .iter()
            .map(|s| Enemy::spawn(s, stage.tier, &stage.course, &stage.profile))
            .collect();
        // Fixed by the seed, so a retry meets the same shrines.
        let mut rng = Rng::new(stage.seed ^ (0x5A1E * (stage.index as u64 + 1)));
        let shrines = stage
            .shrines
            .iter()
            .map(|_| ShrineState {
                used: false,
                line: Offer::deal(&mut rng, &tech),
            })
            .collect();
        let max_hull = BASE_HULL + loadout.bonus_hull();
        let warden = stage
            .def
            .warden
            .clone()
            .map(|d| Warden::new(d, stage.height, stage.gate, stage.seed));
        Self {
            warden,
            fight: Fight::new(loadout.max_ammo()),
            loadout,
            enemies,
            shots: Vec::new(),
            arcs: Vec::new(),
            shrines,
            slain: 0,
            route,
            safe: (None, player.body.theta, 0.0),
            grind: 0.0,
            heated: false,
            ferried: false,
            might: 1.0,
            plates: BASE_HULL,
            wind: 1.0,
            strikes: Vec::new(),
            next_strike: 4.0,
            smokes: Vec::new(),
            blame: None,
            blame_at: (0.0, 0.0),
            hits: 0,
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
        if self.carried.y < -0.5 {
            intent.y = self.carried.y;
        }
        if self.hitstop > 0.0 {
            self.hitstop -= dt;
            self.carried = intent;
            // Freeze interpolation too, or the player would jitter in place.
            self.player.prev = (self.player.body.theta, self.player.body.y);
            return;
        }
        self.carried = Intent::default();
        // The climb is timed to the foot of the Warden; the duel is its own.
        if !self.warden.as_ref().is_some_and(|k| k.is_awake()) {
            self.time += dt;
        }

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
        let by = self
            .player
            .haul(&mut self.stage.course, &self.stage.profile, dt);
        self.feel_the_turn(by, dt);
        if let Some(id) = self.player.ground {
            let (theta, impact) = (self.player.body.theta, self.player.impact);
            if self.stage.course.press(id, theta, impact) {
                self.emit(EventKind::Crack);
            }
        }
        self.gather_embers();

        self.track_safe_ground();
        self.step_rings(dt);
        self.deafen(dt);
        self.brief_enemies();
        self.step_combat(&intent, dt);
        self.step_smoke(dt);
        self.step_warden(dt);
        self.step_storm(dt);
        self.check_hazards();
        self.advance_rising(dt);
        self.check_gate();
    }

    /// The Millstone Key: whatever stands on the turning tower is ground down.
    fn grind_guards(&mut self) {
        for n in 0..self.enemies.len() {
            let e = &self.enemies[n];
            let level = (e.body.y - self.player.body.y).abs() < 12.0;
            if level && !e.is_adrift() && e.asleep.is_none() && e.ledge != self.player.ground {
                self.wound(n, 1.0, 0.0);
            }
        }
    }

    /// Things that are not fixed to the tower keep their place against the
    /// sky as it turns by `by`; guards standing on it are thrown off balance.
    fn feel_the_turn(&mut self, by: f32, dt: f32) {
        // Guards go wherever their ledge does, whatever is moving it.
        let course = &self.stage.course;
        for e in &mut self.enemies {
            if let Some(p) = e.ledge.and_then(|id| course.platforms.get(id as usize)) {
                e.ride(p.dtheta, p.dy);
            }
        }
        if by == 0.0 {
            self.grind = 0.0;
            return;
        }
        for s in &mut self.shots {
            s.theta = wrap_theta(s.theta - by);
        }
        for s in &mut self.smokes {
            s.theta = wrap_theta(s.theta - by);
        }
        let hard = self.player.turning.abs() > 7.0;
        for e in &mut self.enemies {
            if e.is_adrift() {
                e.ride(-by, 0.0);
            } else if hard && e.ledge != self.player.ground {
                e.unbalance();
            }
        }
        self.grind -= dt;
        if self.grind <= 0.0 {
            self.grind = 0.24;
            self.emit(EventKind::Grind);
            if hard && self.loadout.has(Relic::MillstoneKey) {
                self.grind_guards();
            }
        }
    }

    /// What the player's own movement does to the architecture.
    fn disturb(&mut self, m: MoveEvent) {
        let body = self.player.body;
        let r = play_radius(&self.stage.profile, body.y);
        self.stage.course.react(m, &body, r);
        self.relics_on_move(m);
        match m {
            MoveEvent::SlamStart => self.fight.sheathe(),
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
            let (theta, y) = (self.player.body.theta, self.player.body.y);
            self.safe = if p.terrace {
                (None, theta, y)
            } else {
                (Some(id), delta_theta(p.aabb.theta, theta), y)
            };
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
            self.blame = Some(Harm::Hazard(h.kind));
            self.blame_at = (h.aabb.theta, h.aabb.y_min + 0.6);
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
        self.blame = Some(Harm::Slag);
        self.blame_at = (self.player.body.theta, self.player.body.y);
        self.hurt(1, 0.0, 0.0);
        if self.outcome.is_some() {
            return;
        }
        let (ledge, off, mut y) = self.safe;
        // It may have crept back since it was held out of place.
        // Never on the very lip, or holding the stick means walking straight
        // back off.
        let r = play_radius(&self.stage.profile, y);
        let mut theta = ledge.map_or(off, |id| {
            let b = &self.stage.course.platforms[id as usize].aabb;
            let inside = (b.half_theta - 0.8 / r).max(0.0);
            wrap_theta(b.theta + off.clamp(-inside, inside))
        });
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
                    theta = p.aabb.theta;
                }
            }
        }
        self.player.place(theta, y);
        // On their feet, with nothing left over from the fall: a buffered
        // press would otherwise fire as a jump in mid-air.
        self.player.ground = self.floor_under(theta, y);
        self.carried = Intent::default();
        self.player.iframes = 1.8;
        self.player.refill(&self.tech);
        // Give a little ground back so the respawn is never a death sentence.
        self.rising_y = self.rising_y.min(y - 5.0);
        self.best_y = self.best_y.min(y + self.stage.def.rising.max_lag - 5.0);
    }

    /// The platform whose surface is at `(theta, y)`.
    fn floor_under(&self, theta: f32, y: f32) -> Option<u32> {
        let on = |p: &crate::game::platforms::Platform| {
            p.aabb.contains_theta(theta) && (p.surface(theta) - y).abs() < 0.05
        };
        let all = &self.stage.course.platforms;
        all.iter().position(on).map(|i| i as u32)
    }

    pub fn hurt(&mut self, amount: i32, vx: f32, vy: f32) -> bool {
        if self.player.iframes > 0.0 || self.outcome.is_some() {
            return false;
        }
        self.hull -= amount;
        self.hits += 1;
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

    /// The needle's own law: lightning gathers wherever the hunter stands. A
    /// paladin's judgement falls the same way, but only so far.
    fn step_storm(&mut self, dt: f32) {
        let b = self.player.body;
        if let Some(Quirk::Storm(every)) = self.stage.def.quirk {
            self.next_strike -= dt;
            if self.next_strike <= 0.0 {
                self.next_strike = every;
                self.strikes.push(Strike {
                    theta: b.theta,
                    y: b.y,
                    t: 0.0,
                    by: None,
                });
            }
        }
        let r = play_radius(&self.stage.profile, b.y);
        let mut landed = Vec::new();
        for s in &mut self.strikes {
            let before = s.t;
            s.t += dt;
            if before < STRIKE_TIME && s.t >= STRIKE_TIME {
                landed.push(*s);
            }
        }
        self.strikes.retain(|s| s.t < STRIKE_TIME + 0.22);
        for s in landed {
            let (kind, tall) = match s.by {
                Some(_) => (EventKind::Judgement, 2.6),
                None => (EventKind::Lightning, 9.0),
            };
            self.events.push(Event {
                kind,
                theta: s.theta,
                y: s.y,
            });
            let off = delta_theta(s.theta, b.theta) * r;
            if off.abs() < 1.1 && (b.y - s.y).abs() < tall {
                self.blame = Some(match s.by {
                    Some(_) => Harm::Judgement,
                    None => Harm::Lightning,
                });
                self.blame_at = (s.theta, s.y + 1.2);
                self.hurt(1, off.signum() * 7.0, 8.0);
            }
        }
    }

    /// Standing by the chain ferry, with the ferry still there.
    pub fn mooring_in_reach(&self) -> bool {
        !self.ferried
            && self.player.ground.is_some()
            && self.stage.mooring.is_some_and(|m| {
                (m.y - self.player.body.y).abs() < 0.5 && self.arc_to(m.theta).abs() < 1.6
            })
    }

    /// What a ghost of this moment would look like.
    pub fn moment(&self) -> Moment {
        let p = &self.player;
        Moment {
            theta: p.body.theta,
            y: p.body.y,
            facing: p.facing,
            airborne: p.ground.is_none(),
            running: p.body.vx.abs() > 2.0,
        }
    }

    /// Begin on the summit floor, a little way round from the Warden.
    pub fn start_at_warden(&mut self) {
        let y = self.stage.height;
        let away = 9.0 / play_radius(&self.stage.profile, y);
        self.player.place(self.stage.gate + away, y);
        self.player.refill(&self.tech);
        self.player.facing = -1.0;
        self.player.ground = self.floor_under(self.player.body.theta, y);
        (self.best_y, self.rising_y) = (y, y - 7.0);
        self.safe = (None, self.player.body.theta, y);
    }

    fn check_gate(&mut self) {
        if self.warden.as_ref().is_some_and(|k| k.mood != Mood::Dead) {
            return;
        }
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
    use crate::game::stage::{expand, stage_def, tech_through, tower_def};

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
            (3.0 + 9.0 / 17.0, 1.2),
            (-9.0, 0.0),
        ));
        for _ in 0..80 {
            w.step(&Intent::default(), SIM_DT);
        }
        assert!(saw(&w, EventKind::Struck(Struck::Shattered)));
        assert!(w.shots.is_empty(), "the bolt is spent on it");
        assert_eq!(w.hull, w.max_hull);
    }

    #[test]
    fn turning_carries_guards_off_balance_and_leaves_bolts_where_they_fly() {
        use crate::game::enemies::Mood;
        let mut w = world(0);
        w.stage.def.rising.delay = 1e9;
        let guard = w
            .enemies
            .iter()
            .position(|e| e.kind == EnemyKind::Halberdier)
            .expect("the Ash Crypts have guards");
        w.enemies.swap(0, guard);
        w.enemies.truncate(1);
        assert!(w.enemies[0].ledge.is_some());
        w.shots
            .push(crate::game::combat::Shot::hostile((1.0, 14.0), (0.0, 0.0)));
        let turn = Intent {
            turn: 1.0,
            ..Default::default()
        };
        for _ in 0..70 {
            w.step(&turn, SIM_DT);
        }
        assert!(saw(&w, EventKind::Grind));
        assert_eq!(w.enemies[0].mood, Mood::Stagger);
        let kept = delta_theta(1.0, w.shots[0].theta) + w.stage.course.turn;
        assert!(kept.abs() < 1e-3, "the bolt went with the tower");
    }

    fn guard(theta: f32, facing: f32) -> Enemy {
        let spawn = crate::game::stage::EnemySpawn {
            kind: EnemyKind::Halberdier,
            theta,
            y: 0.0,
            asleep: None,
        };
        let w = world(0);
        let mut e = Enemy::spawn(&spawn, 0, &w.stage.course, &w.stage.profile);
        e.facing = facing;
        e
    }

    fn fire(w: &mut World) {
        let shoot = Intent {
            shoot_held: true,
            ..Default::default()
        };
        w.step(&shoot, SIM_DT);
    }

    #[test]
    fn a_shot_goes_right_round_and_can_be_batted_on() {
        let mut w = yard(0, vec![]);
        fire(&mut w);
        assert_eq!(w.shots.len(), 1);
        let (mut warned, mut back) = (None, None);
        for i in 0..800 {
            w.step(&Intent::default(), SIM_DT);
            if saw(&w, EventKind::Incoming) && warned.is_none() {
                warned = Some(i);
            }
            if saw(&w, EventKind::PlayerHurt) {
                back = Some(i);
                break;
            }
        }
        let (warned, back) = (warned.expect("no warning"), back.expect("never came back"));
        let notice = (back - warned) as f32 * SIM_DT;
        assert!((0.5..1.0).contains(&notice), "{notice} s of warning");
        assert_eq!(w.hull, w.max_hull - 1);

        // Struck in time, it goes round again, harder.
        let mut w = yard(0, vec![]);
        w.player.facing = 1.0;
        fire(&mut w);
        let first = w.shots[0].damage;
        for _ in 0..800 {
            let near = w.shots[0].swept > std::f32::consts::TAU - 0.13;
            let i = Intent {
                attack_pressed: near && w.shots[0].volley == 0,
                x: if near { -1.0 } else { 0.0 },
                ..Default::default()
            };
            w.step(&i, SIM_DT);
            if w.shots.first().is_none_or(|s| s.volley > 0) {
                break;
            }
        }
        assert_eq!(w.shots[0].volley, 1);
        assert!(w.shots[0].damage > first && w.shots[0].swept < 0.5);
        assert_eq!(w.hull, w.max_hull);
    }

    #[test]
    fn round_the_back_is_the_way_past_a_shield() {
        // The guard faces us across a quarter of the tower, shield up.
        let hit = |facing_shot: f32| {
            let mut w = yard(0, vec![]);
            w.enemies = vec![guard(3.0 + 1.5, -1.0)];
            w.player.facing = facing_shot;
            fire(&mut w);
            for _ in 0..700 {
                w.enemies[0].facing = -1.0;
                w.step(&Intent::default(), SIM_DT);
                if w.shots.is_empty() || w.enemies.is_empty() {
                    break;
                }
            }
            (
                saw(&w, EventKind::Blocked),
                w.events.iter().any(|e| matches!(e.kind, EventKind::Hit(_))),
            )
        };
        assert_eq!(hit(1.0), (true, false), "straight at the shield");
        assert_eq!(hit(-1.0), (false, true), "the long way round");
    }

    #[test]
    fn new_relics_do_what_they_say() {
        let with = |r: Relic, props: Vec<Prop>| {
            let mut w = yard(4, props);
            w.loadout.take(Offer::Relic(r));
            w.enemies = vec![guard(3.0 + 4.0 / 15.0, 1.0)];
            w.enemies[0].hp = 50.0;
            w
        };
        let run = |w: &mut World, i: Intent, n: u32| {
            for _ in 0..n {
                w.step(&i, SIM_DT);
            }
        };
        let idle = Intent::default();
        // Bells wound.
        let bell = PropKind::Bell {
            arc: 6.0,
            freeze: 1.0,
        };
        let mut w = with(Relic::BellringersCuff, vec![Prop::new(bell, 3.05, 1.0)]);
        run(
            &mut w,
            Intent {
                attack_pressed: true,
                x: 0.4,
                ..idle
            },
            1,
        );
        run(&mut w, idle, 60);
        assert!(w.enemies[0].hp < 50.0, "the ring passed through unharmed");
        // Falling masonry crushes and reloads.
        let wall = PropKind::Facade { half: 1.0, h: 4.0 };
        let mut w = with(Relic::WreckersSeal, vec![Prop::new(wall, 3.1, 0.0)]);
        w.fight.ammo = 0.0;
        run(
            &mut w,
            Intent {
                attack_pressed: true,
                x: 0.4,
                ..idle
            },
            1,
        );
        run(&mut w, idle, 30);
        assert!(w.enemies[0].hp < 50.0 && w.fight.ammo > 2.0);
        // Chains conduct, glass cuts.
        for (relic, m) in [
            (Relic::ConductorLinks, MoveEvent::ChainJump(0)),
            (Relic::GlaziersEye, MoveEvent::Warp(0)),
        ] {
            let mut w = with(relic, vec![]);
            w.enemies[0].body.theta = 3.0 + 2.0 / 15.0;
            // Its shield is down, or it would stop the glass.
            w.enemies[0].mood = crate::game::enemies::Mood::Recover;
            w.relics_on_move(m);
            run(&mut w, idle, 20);
            assert!(w.enemies[0].hp < 50.0, "{relic:?} did nothing");
        }
        // The key winds further.
        let mut w = yard(0, vec![]);
        let before = w.player.max_torque;
        w.shrines[0].used = false;
        w.commune(0, Some(Offer::Relic(Relic::MillstoneKey)));
        assert!(w.player.max_torque > before * 1.4);
        // A comet comes home without harm.
        let mut w = yard(0, vec![]);
        w.loadout.take(Offer::Relic(Relic::CometCore));
        fire(&mut w);
        run(&mut w, idle, 700);
        assert_eq!(w.hull, w.max_hull);
        // And a throw lands like a slam.
        let mut w = with(Relic::BoilerHeart, vec![]);
        w.enemies[0].body.theta = 3.0 + 1.0 / 15.0;
        w.relics_on_move(MoveEvent::Thrown(20.0));
        w.relics_on_move(MoveEvent::Land(20.0));
        assert!(w.enemies[0].hp < 50.0 && !w.heated);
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
    fn running_off_a_ledge_does_not_put_you_back_on_its_lip() {
        let mut w = world(0);
        w.enemies.clear();
        w.stage.def.rising.delay = 1e9;
        let id = w.route[2][0];
        let b = w.stage.course.platforms[id as usize].home;
        w.player.place(b.theta, b.y_max);
        let run = Intent {
            x: 1.0,
            ..Default::default()
        };
        // Off the end, and swallowed while holding the stick and mashing jump.
        for _ in 0..200 {
            w.step(&run, SIM_DT);
        }
        let run = Intent {
            jump_pressed: true,
            ..run
        };
        w.rising_y = w.player.body.y + 1.0;
        w.best_y = w.rising_y + 2.0;
        w.step(&run, SIM_DT);
        assert!(saw(&w, EventKind::Swallowed));
        assert!(w.player.ground.is_some(), "back on solid ground at once");
        let inside = delta_theta(b.theta, w.player.body.theta).abs();
        assert!(inside < b.half_theta - 0.5 / 17.0, "left on the lip");
        w.step(&run, SIM_DT);
        let off = saw(&w, EventKind::Move(MoveEvent::DoubleJump));
        assert!(!off, "an old press threw them off again");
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

    /// Sister towers have no Warden; reaching the gate is enough.
    #[test]
    fn soak_sister_towers() {
        for i in 0..6 {
            let mut w = World::new(
                expand(i, &tower_def(i), 0),
                tech_through(i),
                Loadout::default(),
            );
            let mut bot = Autopilot::new(4);
            for _ in 0..(300.0 / SIM_DT) as u32 {
                let a = bot.play(&w);
                w.step(&a, SIM_DT);
                w.events.clear();
                if w.hull < 3 && w.outcome.is_none() {
                    w.hull = w.max_hull;
                }
                if w.outcome.is_some() {
                    break;
                }
            }
            let name = &w.stage.def.name;
            let y = w.player.body.y;
            assert_eq!(
                w.outcome,
                Some(Outcome::Cleared),
                "{name} stalled at {y:.0}"
            );
        }
    }

    #[test]
    fn lightning_warns_then_strikes_where_you_stood() {
        let stay = |go: bool| {
            let stage = expand(5, &tower_def(5), 0);
            let mut w = World::new(stage, tech_through(5), Loadout::default());
            w.enemies.clear();
            let mut warned = false;
            for _ in 0..(5.4 / SIM_DT) as u32 {
                warned |= w.strikes.iter().any(|s| s.t < 0.2);
                let x = if go && !w.strikes.is_empty() {
                    1.0
                } else {
                    0.0
                };
                w.step(
                    &Intent {
                        x,
                        ..Default::default()
                    },
                    SIM_DT,
                );
            }
            assert!(warned && saw(&w, EventKind::Lightning));
            w.max_hull - w.hull
        };
        assert_eq!(stay(false), 1);
        assert_eq!(stay(true), 0, "moving away is enough");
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

    /// How the bot fares against each Warden, for tuning.
    #[test]
    #[ignore = "diagnostic"]
    fn duels() {
        for i in 0..6 {
            for seed in 0..3 {
                let mut w = World::new(
                    expand(i, &stage_def(i), seed),
                    tech_through(i),
                    Loadout::default(),
                );
                w.start_at_warden();
                let mut bot = Autopilot::new(seed);
                let (mut t, mut hurt) = (0.0, 0);
                let mut by = std::collections::BTreeMap::new();
                while w.outcome.is_none() && t < 240.0 {
                    let a = bot.play(&w);
                    w.step(&a, SIM_DT);
                    t += SIM_DT;
                    let hit = |e: &&Event| e.kind == EventKind::PlayerHurt;
                    if w.events.iter().filter(hit).count() > 0 {
                        hurt += 1;
                        let k = w.warden.as_ref().unwrap();
                        let near = |f: bool, s: &str| if f { s.to_string() } else { String::new() };
                        let r = play_radius(&w.stage.profile, k.y);
                        let here = w.player.body.theta;
                        let ring = k
                            .rings
                            .iter()
                            .any(|x| (delta_theta(x.theta, here).abs() - x.front).abs() * r < 1.6);
                        let what = format!(
                            "{:?} {}{}{}",
                            w.blame.unwrap(),
                            near(ring, "ring "),
                            near(k.beam.is_some(), "beam "),
                            near(!k.drops.is_empty(), "stones "),
                        );
                        *by.entry(what).or_insert(0) += 1;
                    }
                    w.events.clear();
                    w.hull = w.max_hull;
                }
                let left = w.warden.as_ref().map_or(0.0, |k| k.hp);
                println!("stratum {i} seed {seed}: {t:.0} s, hurt {hurt}, {left:.0} left {by:?}");
            }
        }
    }

    #[test]
    fn autopilot_clears_the_first_stratum() {
        let w = autoplay(world(0), 240.0);
        assert_eq!(w.outcome, Some(Outcome::Cleared), "y={}", w.player.body.y);
        assert!(w.time > 15.0, "suspiciously fast: {}", w.time);
    }
}
