//! How the eight classes fight. Each keeps the contract of the older guards:
//! a clear windup, a committed act, and a recovery that can be punished.

use super::*;

const CUT_SPEED: f32 = 15.0;
/// Seconds a sweep needs before it can throw another flask.
const SMOKE_REST: f32 = 8.0;
/// Damage that breaks a litany, however many blows it takes.
const LITANY_NERVE: f32 = 2.0;
const JUDGE_REST: f32 = 5.0;
/// Seconds a Binder needs between one summoning's end and the next.
const BIND_REST: f32 = 7.0;
const HEX_SPEED: f32 = 7.0;
const CINDER_SPEED: f32 = 8.5;
const WALKER_PACE: f32 = 2.2;
/// Seconds in a Carillonneur's bar; everyone strikes on the last beat.
const BAR: f32 = 2.4;
/// How close a false ember lets anyone come.
pub const LURE: f32 = 2.6;

/// What an attack under way will turn into, for those with more than one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Act {
    #[default]
    Main,
    /// Throwing a flask, and coming out of the smoke with a knife.
    Smoke,
    Cut,
    Judge,
    Litany,
    Bind,
    Hex,
}

/// What an enemy cannot work out for itself, refreshed before every step.
#[derive(Debug, Clone, Copy, Default)]
pub struct Told {
    /// The hunter has their feet on something.
    pub grounded: bool,
    pub smoke: bool,
    /// Another guard close by who is worse hurt.
    pub patient: Option<u32>,
    /// How many of its summoned creatures are still at large.
    pub brood: u32,
    /// An ember near enough to steal: bearing and height.
    pub prize: Option<(f32, f32)>,
    /// How far through the bar we are, if somebody is conducting.
    pub beat: Option<f32>,
}

/// Everything the classes need beyond what any guard has.
#[derive(Debug, Clone, Default)]
pub struct Craft {
    pub act: Act,
    pub told: Told,
    /// 0 plain to see, 1 quite gone.
    pub veil: f32,
    /// Seconds until the great trick can be tried again.
    pub rest: f32,
    /// Owes a cut from the cloud it is hiding in.
    pub lurks: bool,
    pub litanies: u32,
    /// Damage taken since the litany began.
    taken: f32,
    broken: bool,
    spilled: bool,
    /// Knocked senseless for this much longer.
    pub daze: f32,
    pub master: Option<u32>,
    /// Index of the ember it carries, or was made around.
    pub loot: Option<usize>,
    /// Counts summonings, so that they take turns.
    pub verse: u32,
    pub tier: usize,
    bar: f32,
}

impl Enemy {
    /// Set up whatever is particular to a class.
    pub(super) fn train(&mut self, stage: usize, course: &Course) {
        self.craft.tier = stage;
        self.craft.litanies = 2;
        // They know what they are there to do, and get on with it.
        self.craft.rest = 0.0;
        if !matches!(
            self.kind,
            EnemyKind::Halberdier | EnemyKind::Gargoyle | EnemyKind::Turret
        ) {
            self.cooldown = 0.25;
        }
        if self.kind == EnemyKind::FalseEmber {
            // It has swallowed the real one that used to be here.
            self.craft.loot = course.props.iter().position(|p| {
                p.kind == PropKind::Ember
                    && p.used
                    && (p.y - 0.45 - self.body.y).abs() < 0.1
                    && delta_theta(p.theta, self.body.theta).abs() < 0.01
            });
        }
    }

    /// A litany or a binding under way, which can be broken.
    pub fn is_channelling(&self) -> bool {
        let busy = matches!(self.mood, Mood::Windup | Mood::Strike);
        busy && matches!(self.craft.act, Act::Litany | Act::Bind)
    }

    /// 0..1 through a litany's healing.
    pub fn litany(&self) -> Option<f32> {
        (self.kind == EnemyKind::Votary
            && self.mood == Mood::Strike
            && self.craft.act == Act::Litany)
            .then(|| (self.timer / LITANY_TIME).min(1.0))
    }

    /// How far through the bar a Carillonneur is, while it plays.
    pub fn conducts(&self) -> Option<f32> {
        (self.kind == EnemyKind::Carillonneur && self.mood == Mood::Idle && self.is_roused())
            .then(|| (self.craft.bar / BAR).fract())
    }

    /// Has noticed the hunter at least once.
    fn is_roused(&self) -> bool {
        self.craft.bar > 0.0
    }

    /// Struck senseless for `secs`.
    pub fn daze(&mut self, secs: f32) {
        self.falter();
        self.enter(Mood::Stagger);
        self.craft.daze = self.craft.daze.max(secs);
        self.craft.lurks = false;
    }

    /// Lose the thread of whatever was being sung.
    pub(super) fn falter(&mut self) {
        if self.is_channelling() {
            self.craft.broken = self.kind == EnemyKind::Votary;
            self.craft.daze = 0.6;
            self.enter(Mood::Stagger);
        }
    }

    /// How a class takes a blow. Returns false if it is not a class's affair.
    pub(super) fn flinch(&mut self, amount: f32, knock: f32) -> bool {
        self.craft.taken += amount;
        match self.kind {
            EnemyKind::Votary => {
                if self.craft.act == Act::Litany && self.is_channelling() {
                    if self.craft.taken >= LITANY_NERVE {
                        self.falter();
                    }
                } else if self.mood != Mood::Strike && (amount >= 3.0 || knock * self.facing > 0.0)
                {
                    self.enter(Mood::Stagger);
                }
            }
            EnemyKind::Binder => {
                if self.is_channelling() {
                    self.falter();
                }
            }
            EnemyKind::HollowWalker => {
                if amount >= 3.0 && self.mood != Mood::Strike {
                    self.enter(Mood::Stagger);
                }
            }
            EnemyKind::Archer => {
                if amount >= 1.5 {
                    self.enter(Mood::Stagger);
                }
            }
            _ => return false,
        }
        true
    }

    /// Runs before the class's own step. Returns false while it is senseless.
    pub(super) fn gather_wits(&mut self, dt: f32, out: &mut Vec<Action>) -> bool {
        let c = &mut self.craft;
        c.rest = (c.rest - dt).max(0.0);
        if c.broken {
            c.broken = false;
            if !c.spilled {
                c.spilled = true;
                out.push(Action::Spill);
            }
        }
        if c.daze > 0.0 {
            c.daze -= dt;
            c.veil = approach(c.veil, 0.0, 8.0 * dt);
            self.enter(Mood::Stagger);
            self.body.vx = 0.0;
            return false;
        }
        true
    }

    fn begin(&mut self, act: Act, out: &mut Vec<Action>) {
        self.craft.act = act;
        self.craft.taken = 0.0;
        self.enter(Mood::Windup);
        out.push(Action::Telegraph);
    }

    /// Stand still until `secs` have passed, then go back on guard.
    fn catch_breath(&mut self, secs: f32, cooldown: f32, dt: f32) {
        self.body.vx = approach(self.body.vx, 0.0, 60.0 * dt);
        if self.timer > secs {
            self.cooldown = cooldown;
            self.craft.act = Act::Main;
            self.enter(Mood::Idle);
        }
    }

    /// Rogue: smoke, then a knife out of it. Harmless until the next flask.
    pub(super) fn sootcloak(&mut self, dx: f32, dy: f32, r: f32, dt: f32, out: &mut Vec<Action>) {
        let sees = dx.abs() < 9.5 && dy.abs() < 2.4;
        if !self.craft.told.smoke && self.mood != Mood::Strike {
            // The cloud ran out before it found its nerve.
            self.craft.lurks = false;
            if self.craft.act == Act::Cut && self.mood == Mood::Windup {
                self.enter(Mood::Recover);
            }
        }
        let gone = self.craft.lurks && matches!(self.mood, Mood::Idle | Mood::Windup);
        let (veil, rate) = if gone { (1.0, 3.2) } else { (0.0, 9.0) };
        self.craft.veil = approach(self.craft.veil, veil, rate * dt);
        match self.mood {
            Mood::Idle if !sees => {
                self.body.vx = approach(self.body.vx, 1.9 * self.facing, 12.0 * dt);
            }
            Mood::Idle => {
                self.facing = dx.signum();
                let mut speed = match dx.abs() {
                    d if d < 4.6 => -2.8 * self.facing,
                    d if d > 7.5 => 3.2 * self.facing,
                    _ => 0.0,
                };
                if self.craft.lurks {
                    // Never where it was last seen.
                    speed = (self.clock * 2.3).sin() * 2.4;
                    if self.timer > 0.9 && self.ready() {
                        self.begin(Act::Cut, out);
                    }
                } else if self.craft.rest == 0.0 && self.craft.told.grounded && self.ready() {
                    self.begin(Act::Smoke, out);
                }
                self.body.vx = approach(self.body.vx, speed, 26.0 * dt);
            }
            Mood::Windup => {
                self.body.vx = approach(self.body.vx, 0.0, 40.0 * dt);
                if self.timer > self.windup_time() {
                    if self.craft.act == Act::Smoke {
                        out.push(Action::Smoke);
                        self.craft.lurks = true;
                        self.craft.told.smoke = true;
                        self.craft.rest = SMOKE_REST;
                        self.cooldown = 0.2;
                        self.enter(Mood::Idle);
                    } else {
                        self.enter(Mood::Strike);
                        self.body.vx = CUT_SPEED * self.facing;
                        out.push(Action::Lunge);
                    }
                }
            }
            Mood::Strike => {
                self.craft.lurks = false;
                if self.timer > 0.27 {
                    self.enter(Mood::Recover);
                }
            }
            Mood::Recover => self.catch_breath(1.0, 0.5, dt),
            Mood::Stagger => self.catch_breath(0.4, 0.5, dt),
        }
        self.keep_post(sees, r, dt);
    }

    /// Paladin: a mace up close, a judgement from afar, and a litany when hurt.
    pub(super) fn votary(&mut self, dx: f32, dy: f32, r: f32, dt: f32, out: &mut Vec<Action>) {
        let sees = dx.abs() < 11.0 && dy.abs() < 4.5;
        match self.mood {
            Mood::Idle if !sees => {
                self.body.vx = approach(self.body.vx, 1.1 * self.facing, 12.0 * dt);
            }
            Mood::Idle => {
                self.facing = dx.signum();
                let c = &self.craft;
                let needed = self.hp < self.max_hp * 0.5 || c.told.patient.is_some();
                let pious = needed && c.litanies > 0;
                let speed = match dx.abs() {
                    // Gives ground, looking for a quiet moment to pray.
                    d if pious && d < 5.0 => -1.9,
                    d if !pious && d > 2.4 => 1.9,
                    _ => 0.0,
                };
                self.body.vx = approach(self.body.vx, speed * self.facing, 16.0 * dt);
                if !self.ready() {
                } else if pious && dx.abs() >= 4.0 {
                    self.craft.litanies -= 1;
                    self.begin(Act::Litany, out);
                } else if dx.abs() < 3.0 && dy.abs() < 1.8 {
                    self.begin(Act::Main, out);
                } else if c.rest == 0.0 {
                    self.craft.rest = JUDGE_REST;
                    self.begin(Act::Judge, out);
                    out.push(Action::Judge);
                }
            }
            Mood::Windup => {
                self.body.vx = approach(self.body.vx, 0.0, 30.0 * dt);
                if self.timer > self.windup_time() {
                    match self.craft.act {
                        Act::Judge => self.enter(Mood::Recover),
                        Act::Litany => {
                            self.enter(Mood::Strike);
                            out.push(Action::Chant);
                        }
                        _ => {
                            self.enter(Mood::Strike);
                            self.body.vx = 3.5 * self.facing;
                            out.push(Action::Lunge);
                        }
                    }
                }
            }
            Mood::Strike if self.craft.act == Act::Litany => {
                self.body.vx = 0.0;
                if self.timer > LITANY_TIME {
                    out.push(Action::Mend);
                    self.enter(Mood::Recover);
                }
            }
            Mood::Strike => {
                if self.timer > 0.20 {
                    self.enter(Mood::Recover);
                }
            }
            Mood::Recover if self.craft.act == Act::Main => self.catch_breath(1.1, 0.5, dt),
            Mood::Recover => self.catch_breath(0.6, 0.6, dt),
            Mood::Stagger => self.catch_breath(0.5, 0.6, dt),
        }
        self.keep_post(sees, r, dt);
    }

    /// Warlock: calls things up, and hexes whoever interrupts. Never moves.
    pub(super) fn binder(&mut self, dx: f32, dy: f32, dt: f32, out: &mut Vec<Action>) {
        let far = dx.hypot(dy);
        self.facing = dx.signum();
        if self.craft.told.brood > 0 {
            self.craft.rest = BIND_REST;
        }
        match self.mood {
            Mood::Idle if far < 13.0 && self.ready() => {
                if self.craft.told.brood == 0 && self.craft.rest == 0.0 {
                    self.begin(Act::Bind, out);
                } else if far < 11.0 {
                    self.begin(Act::Hex, out);
                }
            }
            Mood::Windup if self.timer > self.windup_time() => {
                if self.craft.act == Act::Bind {
                    self.craft.rest = BIND_REST;
                    out.push(Action::Summon);
                } else {
                    let d = far.max(0.1);
                    out.push(Action::Hex {
                        vx: dx / d * HEX_SPEED,
                        vy: dy / d * HEX_SPEED,
                    });
                }
                self.enter(Mood::Recover);
            }
            Mood::Recover => self.catch_breath(0.6, 2.6 * self.haste, dt),
            Mood::Stagger => self.catch_breath(0.5, 1.0, dt),
            _ => {}
        }
    }

    /// Imp: throws cinders, but would rather steal.
    pub(super) fn imp(&mut self, dx: f32, dy: f32, r: f32, dt: f32, out: &mut Vec<Action>) {
        let (mut want_x, mut want_y) = (0.0, 0.0);
        let near = dx.hypot(dy) < 14.0;
        let rich = self.craft.loot.is_some();
        if near {
            self.facing = dx.signum();
            let off = if rich { 8.5 } else { 3.6 };
            want_x = (dx - off * dx.signum()).clamp(-5.0, 5.0) + (self.clock * 3.1).sin() * 1.6;
            want_y = (dy + 1.7).clamp(-4.0, 4.0) + (self.clock * 4.3).cos() * 1.3;
        }
        let prize = self.craft.told.prize.filter(|_| !rich);
        if let Some((theta, y)) = prize {
            let to = (
                delta_theta(self.body.theta, theta) * r,
                y - self.body.centre_y(),
            );
            self.facing = to.0.signum();
            (want_x, want_y) = (to.0.clamp(-5.0, 5.0) * 1.6, to.1.clamp(-5.0, 5.0) * 1.6);
            if to.0.hypot(to.1) < 0.7 {
                out.push(Action::Snatch);
            }
        }
        let still = if self.mood == Mood::Windup { 0.2 } else { 1.0 };
        self.body.vx = damp(self.body.vx, want_x * 1.3 * still, 4.0, dt);
        self.body.vy = damp(self.body.vy, want_y * 1.2 * still, 4.0, dt);
        self.body.theta = wrap_theta(self.body.theta + self.body.vx * dt / r);
        self.body.y += self.body.vy * dt;
        match self.mood {
            Mood::Idle if near && !rich && prize.is_none() && self.ready() => {
                self.begin(Act::Main, out);
            }
            Mood::Windup if self.timer > self.windup_time() => {
                let d = dx.hypot(dy).max(0.1);
                out.push(Action::Shoot {
                    vx: dx / d * CINDER_SPEED,
                    vy: dy / d * CINDER_SPEED,
                });
                self.cooldown = 2.4;
                self.enter(Mood::Recover);
            }
            Mood::Recover if self.timer > 0.35 => self.enter(Mood::Idle),
            Mood::Stagger if self.timer > 0.45 => self.enter(Mood::Idle),
            _ => {}
        }
    }

    /// Void walker: through the stone, always the shorter way round.
    pub(super) fn walker(&mut self, dx: f32, dy: f32, r: f32, dt: f32, out: &mut Vec<Action>) {
        // Between its soles and the hunter's.
        let rise = dy + (self.body.height - 1.75) * 0.5;
        if self.craft.told.grounded && matches!(self.mood, Mood::Idle) {
            self.body.y += (rise * 2.0).clamp(-3.0, 3.0) * dt;
        }
        match self.mood {
            Mood::Idle => {
                self.facing = dx.signum();
                let speed = if dx.abs() > 1.2 { WALKER_PACE } else { 0.0 };
                self.body.vx = approach(self.body.vx, speed * self.facing, 9.0 * dt);
                if dx.abs() < 1.8 && rise.abs() < 1.2 && self.ready() {
                    self.begin(Act::Main, out);
                }
            }
            Mood::Windup => {
                self.body.vx = approach(self.body.vx, 0.0, 20.0 * dt);
                if self.timer > self.windup_time() {
                    self.enter(Mood::Strike);
                    out.push(Action::Lunge);
                }
            }
            Mood::Strike => {
                if self.timer > 0.22 {
                    self.enter(Mood::Recover);
                }
            }
            Mood::Recover => self.catch_breath(1.2, 0.4, dt),
            Mood::Stagger => self.catch_breath(0.6, 0.4, dt),
        }
        self.body.theta = wrap_theta(self.body.theta + self.body.vx * dt / r);
    }

    /// Ranger: guards one height, and shoots the long way round.
    pub(super) fn archer(&mut self, dx: f32, dy: f32, dt: f32, out: &mut Vec<Action>) {
        if self.mood == Mood::Idle {
            self.facing = -dx.signum();
        }
        match self.mood {
            Mood::Idle if dy.abs() < 5.0 && self.ready() => self.begin(Act::Main, out),
            Mood::Windup if self.timer > self.windup_time() => {
                out.push(Action::Loose { dir: self.facing });
                self.enter(Mood::Recover);
            }
            Mood::Recover => self.catch_breath(0.5, 2.0 * self.haste, dt),
            Mood::Stagger => self.catch_breath(0.6, 1.0, dt),
            _ => {}
        }
    }

    /// Bard: harmless alone, but keeps the others in time.
    pub(super) fn carillonneur(
        &mut self,
        dx: f32,
        dy: f32,
        r: f32,
        dt: f32,
        out: &mut Vec<Action>,
    ) {
        let hears = dx.abs() < 14.0 && dy.abs() < 9.0;
        let sees = dx.abs() < 9.0 && dy.abs() < 2.4;
        match self.mood {
            Mood::Idle => {
                if hears {
                    let beat = |t: f32| (t / BAR * 4.0) as u32;
                    let before = beat(self.craft.bar);
                    self.craft.bar += dt;
                    if beat(self.craft.bar) != before {
                        out.push(Action::Beat(beat(self.craft.bar) as u8 % 4));
                    }
                }
                let speed = if sees {
                    // Backs away, still playing.
                    self.facing = dx.signum();
                    if dx.abs() < 5.0 { -1.5 } else { 0.0 }
                } else {
                    0.8
                };
                self.body.vx = approach(self.body.vx, speed * self.facing, 12.0 * dt);
            }
            _ => self.catch_breath(0.5, 0.0, dt),
        }
        self.keep_post(sees, r, dt);
    }

    /// Mimic: awake now, and no longer pretending.
    pub(super) fn false_ember(&mut self, dx: f32, dy: f32, r: f32, dt: f32, out: &mut Vec<Action>) {
        let far = dx.hypot(dy);
        let home = (
            delta_theta(self.body.theta, self.home.0) * r,
            self.home.1 - self.body.y,
        );
        let hover = (self.clock * 3.0).sin() * 0.5;
        self.facing = dx.signum();
        match self.mood {
            Mood::Idle => {
                self.body.vx = damp(self.body.vx, home.0 * 1.6, 5.0, dt);
                self.body.vy = damp(self.body.vy, home.1 * 1.6 + hover, 5.0, dt);
                if far < 3.6 && self.ready() {
                    self.begin(Act::Main, out);
                }
            }
            Mood::Windup => {
                (self.body.vx, self.body.vy) = (0.0, 0.0);
                if self.timer > self.windup_time() {
                    let d = far.max(0.1);
                    self.body.vx = dx / d * 10.5;
                    self.body.vy = dy / d * 10.5;
                    self.enter(Mood::Strike);
                    out.push(Action::Lunge);
                }
            }
            Mood::Strike => {
                if self.timer > 0.22 {
                    self.enter(Mood::Recover);
                }
            }
            Mood::Recover | Mood::Stagger => {
                self.body.vx = damp(self.body.vx, 0.0, 6.0, dt);
                self.body.vy = damp(self.body.vy, hover, 6.0, dt);
                if self.timer > 1.2 {
                    self.cooldown = 0.6;
                    self.enter(Mood::Idle);
                }
            }
        }
        self.body.theta = wrap_theta(self.body.theta + self.body.vx * dt / r);
        self.body.y += self.body.vy * dt;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::platforms::{Platform, PlatformKind};

    const DT: f32 = 1.0 / 120.0;

    fn profile() -> TowerProfile {
        TowerProfile::new(vec![(0.0, 14.0)])
    }

    fn course() -> Course {
        let b = CylAabb::from_arc(0.5, 1.1, 4.5, 5.0);
        Course::new(vec![Platform::new(PlatformKind::Static, b)], vec![], vec![])
    }

    fn enemy(kind: EnemyKind) -> Enemy {
        let s = EnemySpawn {
            kind,
            theta: 0.8,
            y: 5.0,
            asleep: None,
        };
        Enemy::spawn(&s, 3, &course(), &profile())
    }

    fn hunter(dx: f32) -> Body {
        Body {
            theta: 0.8 + dx / 15.25,
            y: 5.0,
            half_w: 0.36,
            height: 1.75,
            vx: 0.0,
            vy: 0.0,
        }
    }

    fn until(e: &mut Enemy, p: &Body, max: f32, f: impl Fn(&Enemy) -> bool) -> Option<Vec<Action>> {
        let mut acts = vec![];
        for _ in 0..(max / DT) as u32 {
            e.craft.told.grounded = true;
            if f(e) {
                return Some(acts);
            }
            e.step(p, &profile(), DT, &mut acts);
        }
        None
    }

    #[test]
    fn every_class_warns_before_it_can_hurt() {
        for (kind, dx, smoke) in [
            (EnemyKind::Sootcloak, 3.0, true),
            (EnemyKind::Votary, 1.8, false),
            (EnemyKind::HollowWalker, 1.2, false),
            (EnemyKind::FalseEmber, 1.6, false),
        ] {
            let mut e = enemy(kind);
            e.craft.lurks = smoke;
            let p = hunter(dx);
            let (mut warned, mut hit) = (None, None);
            for i in 0..(8.0 / DT) as u32 {
                e.craft.told.smoke = smoke;
                e.craft.told.grounded = true;
                e.step(&p, &profile(), DT, &mut vec![]);
                let t = i as f32 * DT;
                if e.mood == Mood::Windup && warned.is_none() && e.craft.act != Act::Smoke {
                    warned = Some(t);
                }
                if e.hits(&p, &profile()) {
                    hit = Some(t);
                    break;
                }
            }
            let gap = hit.expect("never struck") - warned.expect("never warned");
            assert!(gap > 0.55, "{kind:?} gave {gap}s of warning");
        }
    }

    #[test]
    fn a_sweep_hides_in_its_smoke_and_comes_out_once() {
        let mut e = enemy(EnemyKind::Sootcloak);
        let p = hunter(5.5);
        let acts = until(&mut e, &p, 4.0, |e| e.craft.lurks).expect("never threw it");
        assert!(acts.contains(&Action::Smoke));
        // Keep it in the cloud until it has struck and recovered.
        let mut cuts = 0;
        for _ in 0..(3.5 / DT) as u32 {
            e.craft.told.smoke = true;
            let before = e.mood;
            e.step(&p, &profile(), DT, &mut vec![]);
            cuts += (before != Mood::Strike && e.mood == Mood::Strike) as u32;
            if e.mood == Mood::Recover && e.timer > 0.2 {
                assert!(e.craft.veil < 0.1, "still hidden while it recovers");
            }
        }
        assert_eq!(cuts, 1, "one cut to a cloud");
    }

    #[test]
    fn a_votary_heals_only_if_it_is_left_alone() {
        let chanting = |e: &Enemy| e.litany().is_some_and(|k| k > 0.3);
        let p = hunter(6.0);
        let mut e = enemy(EnemyKind::Votary);
        e.hp = e.max_hp * 0.4;
        until(&mut e, &p, 9.0, chanting).expect("never sang");
        assert!(e.clone().craft.litanies == 1);
        // Left alone it finishes.
        let mut calm = e.clone();
        let acts = until(&mut calm, &p, 3.0, |e| e.mood == Mood::Recover).unwrap();
        assert!(acts.contains(&Action::Mend));
        // Two light blows are enough, though neither would stagger it.
        e.damage(1.1, 0.0);
        assert!(e.litany().is_some());
        e.damage(1.1, 0.0);
        assert!(e.litany().is_none() && e.mood == Mood::Stagger);
        let mut acts = vec![];
        e.step(&p, &profile(), DT, &mut acts);
        assert_eq!(acts, [Action::Spill]);
        // It tries once more, and drops nothing the second time.
        until(&mut e, &p, 12.0, chanting).expect("never sang again");
        e.damage(2.0, 0.0);
        let acts = until(&mut e, &p, 20.0, |e| e.litany().is_some());
        assert!(acts.is_none(), "a third litany");
        assert_eq!(e.craft.litanies, 0);
    }

    #[test]
    fn a_binder_sings_again_only_after_its_creatures_are_gone() {
        let mut e = enemy(EnemyKind::Binder);
        let p = hunter(6.0);
        let summons = |a: &[Action]| a.iter().filter(|a| **a == Action::Summon).count();
        let acts = until(&mut e, &p, 6.0, |e| e.craft.rest > 5.0).unwrap();
        assert_eq!(summons(&acts), 1);
        let mut acts = vec![];
        e.craft.told.brood = 2;
        for _ in 0..(20.0 / DT) as u32 {
            e.step(&p, &profile(), DT, &mut acts);
        }
        assert_eq!(summons(&acts), 0, "called more while the last still lived");
        assert!(acts.iter().any(|a| matches!(a, Action::Hex { .. })));
        e.craft.told.brood = 0;
        let mut waited = 0.0;
        while summons(&acts) == 0 && waited < 20.0 {
            e.step(&p, &profile(), DT, &mut acts);
            waited += DT;
        }
        assert!((7.0..14.0).contains(&waited), "waited {waited}");
        // And any blow at all interrupts it.
        e.craft.rest = 0.0;
        until(&mut e, &p, 9.0, |e| e.is_channelling()).unwrap();
        e.damage(0.4, 0.0);
        assert_eq!(e.mood, Mood::Stagger);
    }

    #[test]
    fn a_walker_goes_the_short_way_and_swallows_only_what_it_faces() {
        let mut e = enemy(EnemyKind::HollowWalker);
        let mut p = hunter(0.0);
        for (at, sign) in [(2.8, 1.0), (4.0, -1.0)] {
            p.theta = wrap_theta(0.8 + at);
            e.body.theta = 0.8;
            for _ in 0..120 {
                e.step(&p, &profile(), DT, &mut vec![]);
            }
            assert!(delta_theta(0.8, e.body.theta) * sign > 0.05, "{at}");
        }
        assert!(e.blocks(-e.facing * 20.0) && !e.blocks(e.facing * 20.0));
        e.mood = Mood::Recover;
        assert!(!e.blocks(-e.facing * 20.0), "open after a grasp");
    }

    #[test]
    fn conducted_guards_strike_only_on_the_last_beat() {
        let mut e = enemy(EnemyKind::Halberdier);
        let p = hunter(2.0);
        let mut starts = vec![];
        for i in 0..(12.0 / DT) as u32 {
            let beat = (i as f32 * DT / BAR).fract();
            e.craft.told.beat = Some(beat);
            let before = e.mood;
            e.step(&p, &profile(), DT, &mut vec![]);
            if before == Mood::Idle && e.mood == Mood::Windup {
                starts.push(beat);
            }
        }
        assert!(starts.len() >= 3, "{starts:?}");
        assert!(starts.iter().all(|b| *b > 0.8), "{starts:?}");
    }
}
