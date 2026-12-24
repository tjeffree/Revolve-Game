//! The knight-mech: movement state machine and tuning.
//!
//! The controller only sees an [`Intent`] (already-buffered buttons) and the
//! [`Course`], so tests and the autopilot drive exactly the code players do.

use crate::game::physics::{Body, Contacts, move_body, play_radius};
use crate::game::platforms::Course;
use crate::math::cylindrical::{TowerProfile, delta_theta, wrap_theta};
use crate::math::{approach, smoothstep};
use serde::{Deserialize, Serialize};

// --- Tuning -----------------------------------------------------------------
pub const RUN_SPEED: f32 = 9.2;
const GROUND_ACCEL: f32 = 105.0;
const GROUND_BRAKE: f32 = 120.0;
const AIR_ACCEL: f32 = 66.0;
const AIR_BRAKE: f32 = 34.0;
const GRAVITY_RISE: f32 = 40.0;
const GRAVITY_FALL: f32 = 58.0;
/// Gravity multiplier near the apex while jump is held: a beat of hang time.
const APEX_GRAVITY: f32 = 0.55;
const APEX_SPEED: f32 = 2.2;
const MAX_FALL: f32 = 25.0;
pub const JUMP_SPEED: f32 = 15.9;
const DOUBLE_JUMP_SPEED: f32 = 14.4;
/// Upward speed kept when jump is released early.
const JUMP_CUT: f32 = 0.42;
pub const COYOTE_TIME: f32 = 0.120;
pub const JUMP_BUFFER: f32 = 0.130;
const WALL_SLIDE_SPEED: f32 = 3.2;
const WALL_JUMP_X: f32 = 9.8;
const WALL_JUMP_Y: f32 = 15.0;
/// Steering is ignored this long after a wall jump so it always clears.
const WALL_JUMP_LOCK: f32 = 0.13;
const DASH_SPEED: f32 = 27.0;
const DASH_TIME: f32 = 0.15;
const DASH_EXIT: f32 = 0.42;
const DASH_COOLDOWN: f32 = 0.16;
const DASH_BUFFER: f32 = 0.10;
const DASH_IFRAMES: f32 = DASH_TIME + 0.05;
pub const GRAPPLE_RANGE: f32 = 12.0;
const GRAPPLE_REEL: f32 = 7.0;
const GRAPPLE_MIN: f32 = 2.6;
const SWING_ACCEL: f32 = 26.0;
const SLAM_WINDUP: f32 = 0.09;
const SLAM_SPEED: f32 = 34.0;
pub const HURT_IFRAMES: f32 = 1.15;

/// Permanent movement and combat unlocks, granted by reaching strata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Tech {
    DoubleJump,
    HeavySlam,
    Dash,
    Grapple,
    EightWayDash,
    DoubleDash,
    DashReset,
}

impl Tech {
    pub const ALL: [Tech; 7] = [
        Tech::DoubleJump,
        Tech::HeavySlam,
        Tech::Dash,
        Tech::Grapple,
        Tech::EightWayDash,
        Tech::DoubleDash,
        Tech::DashReset,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tech::DoubleJump => "Double Jump",
            Tech::HeavySlam => "Heavy Slam",
            Tech::Dash => "Horizontal Dash",
            Tech::Grapple => "Chain-Lance Grapple",
            Tech::EightWayDash => "Eight-Way Dash",
            Tech::DoubleDash => "Double Dash",
            Tech::DashReset => "Reaper's Momentum",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Tech::DoubleJump => "Press jump again in the air",
            Tech::HeavySlam => "Hold down and strike in the air",
            Tech::Dash => "Dash through attacks and across gaps",
            Tech::Grapple => "Hold grapple near a pylon, release to fly",
            Tech::EightWayDash => "Dash in any direction you hold",
            Tech::DoubleDash => "Two dashes before touching ground",
            Tech::DashReset => "Every kill restores your dashes",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TechSet(Vec<Tech>);

impl TechSet {
    pub fn has(&self, t: Tech) -> bool {
        self.0.contains(&t)
    }

    /// Returns true if it was newly granted.
    pub fn grant(&mut self, t: Tech) -> bool {
        if self.has(t) {
            return false;
        }
        self.0.push(t);
        true
    }

    pub fn toggle(&mut self, t: Tech) {
        if self.has(t) {
            self.0.retain(|x| *x != t);
        } else {
            self.0.push(t);
        }
    }
}

/// One simulation step's worth of player input.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Intent {
    /// -1..1; positive is +theta (screen right).
    pub x: f32,
    /// -1..1; positive is up.
    pub y: f32,
    pub jump_pressed: bool,
    pub jump_held: bool,
    pub dash_pressed: bool,
    pub grapple_held: bool,
    pub attack_pressed: bool,
    pub shoot_held: bool,
    pub interact_pressed: bool,
}

/// Things the controller did this step, for sound and particles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MoveEvent {
    Jump,
    DoubleJump,
    WallJump(f32),
    Land(f32),
    Dash,
    GrappleAttach,
    GrappleRelease,
    SlamStart,
    SlamLand,
    Footstep,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Swing {
    pub anchor: usize,
    pub length: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Slam {
    None,
    Windup(f32),
    Falling,
}

#[derive(Debug, Clone)]
pub struct Player {
    pub body: Body,
    /// Pose at the start of the step, for render interpolation.
    pub prev: (f32, f32),
    pub facing: f32,
    pub ground: Option<u32>,
    pub wall: i8,
    pub sliding: bool,
    coyote: f32,
    jump_buffer: f32,
    /// Jump rose from the ground and has not been cut or spent yet.
    rising_jump: bool,
    double_jump_ready: bool,
    wall_coyote: f32,
    wall_side: f32,
    steer_lock: f32,
    dash_buffer: f32,
    dash_cooldown: f32,
    pub dash_time: f32,
    dash_dir: (f32, f32),
    pub dash_charges: u32,
    /// Extra charges from relics.
    pub bonus_dashes: u32,
    /// Seconds since the last dash ended; "dash kills" check this.
    pub since_dash: f32,
    pub swing: Option<Swing>,
    grapple_latched: bool,
    slam: Slam,
    pub iframes: f32,
    dropping: Option<u32>,
    drop_timer: f32,
    /// Control is suspended while reeling from a hit.
    pub stun: f32,
    // Animation state.
    pub run_phase: f32,
    pub squash: f32,
    pub air_time: f32,
}

impl Player {
    pub fn new(theta: f32, y: f32) -> Self {
        Self {
            body: Body {
                theta: wrap_theta(theta),
                y,
                half_w: 0.36,
                height: 1.75,
                vx: 0.0,
                vy: 0.0,
            },
            prev: (wrap_theta(theta), y),
            facing: 1.0,
            ground: None,
            wall: 0,
            sliding: false,
            coyote: 0.0,
            jump_buffer: 0.0,
            rising_jump: false,
            double_jump_ready: false,
            wall_coyote: 0.0,
            wall_side: 0.0,
            steer_lock: 0.0,
            dash_buffer: 0.0,
            dash_cooldown: 0.0,
            dash_time: 0.0,
            dash_dir: (1.0, 0.0),
            dash_charges: 0,
            bonus_dashes: 0,
            since_dash: 10.0,
            swing: None,
            grapple_latched: false,
            slam: Slam::None,
            iframes: 0.0,
            dropping: None,
            drop_timer: 0.0,
            stun: 0.0,
            run_phase: 0.0,
            squash: 0.0,
            air_time: 0.0,
        }
    }

    pub fn is_dashing(&self) -> bool {
        self.dash_time > 0.0
    }

    pub fn is_slamming(&self) -> bool {
        self.slam != Slam::None
    }

    pub fn can_double_jump(&self) -> bool {
        self.double_jump_ready && self.ground.is_none() && self.coyote == 0.0
    }

    pub fn max_dashes(&self, tech: &TechSet) -> u32 {
        match (tech.has(Tech::Dash), tech.has(Tech::DoubleDash)) {
            (false, _) => 0,
            (true, false) => 1 + self.bonus_dashes,
            (true, true) => 2 + self.bonus_dashes,
        }
    }

    pub fn refill(&mut self, tech: &TechSet) {
        self.double_jump_ready = tech.has(Tech::DoubleJump);
        self.dash_charges = self.max_dashes(tech);
    }

    /// Teleport (respawn), clearing all momentum and transient state.
    pub fn place(&mut self, theta: f32, y: f32) {
        let keep = (self.bonus_dashes, self.facing);
        *self = Self::new(theta, y);
        (self.bonus_dashes, self.facing) = keep;
    }

    /// Fling the player, e.g. from taking a hit or bouncing off a slam.
    pub fn launch(&mut self, vx: f32, vy: f32, stun: f32) {
        self.body.vx = vx;
        self.body.vy = vy;
        self.stun = stun;
        self.dash_time = 0.0;
        self.swing = None;
        self.slam = Slam::None;
        self.ground = None;
        self.coyote = 0.0;
        self.rising_jump = false;
    }

    pub fn start_slam(&mut self) {
        if self.slam == Slam::None {
            self.slam = Slam::Windup(SLAM_WINDUP);
            self.swing = None;
            self.dash_time = 0.0;
        }
    }

    /// Advance one fixed step.
    pub fn step(
        &mut self,
        intent: &Intent,
        course: &Course,
        profile: &TowerProfile,
        tech: &TechSet,
        dt: f32,
        events: &mut Vec<MoveEvent>,
    ) {
        self.prev = (self.body.theta, self.body.y);
        let locked = self.stun > 0.0;
        let input = if locked { Intent::default() } else { *intent };

        // Buffers tick down first, so a press survives exactly its window.
        let tick = |t: &mut f32| *t = (*t - dt).max(0.0);
        tick(&mut self.jump_buffer);
        tick(&mut self.coyote);
        tick(&mut self.wall_coyote);
        tick(&mut self.steer_lock);
        tick(&mut self.dash_buffer);
        tick(&mut self.dash_cooldown);
        tick(&mut self.iframes);
        tick(&mut self.stun);
        tick(&mut self.drop_timer);
        self.squash = approach(self.squash, 0.0, 5.0 * dt);
        if self.drop_timer == 0.0 {
            self.dropping = None;
        }
        if !self.is_dashing() {
            self.since_dash += dt;
        }
        if input.jump_pressed {
            self.jump_buffer = JUMP_BUFFER;
        }
        if input.dash_pressed {
            self.dash_buffer = DASH_BUFFER;
        }
        if input.x.abs() > 0.2 && self.steer_lock == 0.0 && !self.is_dashing() {
            self.facing = input.x.signum();
        }

        self.try_grapple(&input, course, profile, tech, events);
        self.try_dash(&input, tech, events);

        if self.is_dashing() {
            self.dash_time -= dt;
            self.body.vx = self.dash_dir.0 * DASH_SPEED;
            self.body.vy = self.dash_dir.1 * DASH_SPEED;
            if self.dash_time <= 0.0 {
                self.dash_time = 0.0;
                self.body.vx *= DASH_EXIT;
                self.body.vy *= DASH_EXIT;
                self.dash_cooldown = DASH_COOLDOWN;
                self.since_dash = 0.0;
            }
        } else if self.swing.is_some() {
            self.swing_forces(&input, course, profile, dt);
        } else {
            self.walk_forces(&input, dt);
        }
        self.try_jump(&input, course, tech, events);
        match self.slam {
            Slam::Windup(t) => {
                self.body.vx *= 0.8;
                self.body.vy = 1.5;
                self.slam = if t - dt <= 0.0 {
                    events.push(MoveEvent::SlamStart);
                    Slam::Falling
                } else {
                    Slam::Windup(t - dt)
                };
            }
            Slam::Falling => {
                self.body.vx = approach(self.body.vx, input.x * 4.0, 60.0 * dt);
                self.body.vy = -SLAM_SPEED;
            }
            Slam::None => {}
        }

        let fall_speed = -self.body.vy;
        let c = move_body(
            &mut self.body,
            profile,
            course.solids(),
            dt,
            self.ground,
            self.dropping,
        );
        self.after_move(&input, c, tech, fall_speed, dt, events);
    }

    fn walk_forces(&mut self, input: &Intent, dt: f32) {
        let grounded = self.ground.is_some();
        if self.steer_lock == 0.0 && self.stun == 0.0 {
            let want = input.x * RUN_SPEED;
            let speeding = self.body.vx.abs() > RUN_SPEED && want * self.body.vx > 0.0;
            let rate = match (grounded, input.x.abs() > 0.05) {
                (true, true) => GROUND_ACCEL,
                (true, false) => GROUND_BRAKE,
                // Preserve dash and swing momentum when steering with it.
                (false, true) if speeding => 9.0,
                (false, true) => AIR_ACCEL,
                (false, false) => AIR_BRAKE,
            };
            self.body.vx = approach(self.body.vx, want, rate * dt);
        }

        let vy = self.body.vy;
        let mut g = if vy > 0.0 { GRAVITY_RISE } else { GRAVITY_FALL };
        if vy.abs() < APEX_SPEED && input.jump_held && !grounded {
            g *= APEX_GRAVITY;
        }
        // Early release trims the jump once.
        if self.rising_jump && !input.jump_held && vy > 0.0 {
            self.body.vy *= JUMP_CUT;
            self.rising_jump = false;
        }
        if vy <= 0.0 {
            self.rising_jump = false;
        }
        self.body.vy = (self.body.vy - g * dt).max(-MAX_FALL);

        // Wall slide while pressing into a wall and falling.
        self.sliding =
            !grounded && self.wall != 0 && input.x * self.wall as f32 > 0.3 && self.body.vy < 0.0;
        if self.sliding {
            self.body.vy = self.body.vy.max(-WALL_SLIDE_SPEED);
            self.facing = -(self.wall as f32);
        }
    }

    fn try_jump(
        &mut self,
        input: &Intent,
        course: &Course,
        tech: &TechSet,
        events: &mut Vec<MoveEvent>,
    ) {
        if self.jump_buffer == 0.0 || self.is_slamming() {
            return;
        }
        // Down + jump drops through a one-way ledge.
        if let Some(id) = self.ground
            && input.y < -0.5
            && course
                .platforms
                .get(id as usize)
                .is_some_and(|p| !p.is_wall() && !p.home.is_full_ring())
        {
            self.jump_buffer = 0.0;
            self.dropping = Some(id);
            self.drop_timer = 0.22;
            self.ground = None;
            self.coyote = 0.0;
            self.body.vy = -2.0;
            return;
        }
        if self.swing.take().is_some() {
            // Leaping off the chain keeps swing speed and adds height.
            self.body.vy = (self.body.vy * 1.05 + 6.0).clamp(9.0, 19.0);
            self.body.vx *= 1.08;
            self.jump_buffer = 0.0;
            self.rising_jump = false;
            events.push(MoveEvent::GrappleRelease);
            return;
        }
        if self.is_dashing() && self.ground.is_none() && self.coyote == 0.0 {
            return;
        }
        if self.ground.is_some() || self.coyote > 0.0 {
            self.start_jump(JUMP_SPEED);
            events.push(MoveEvent::Jump);
        } else if self.wall_coyote > 0.0 {
            let away = -self.wall_side;
            self.start_jump(WALL_JUMP_Y);
            self.body.vx = away * WALL_JUMP_X;
            self.steer_lock = WALL_JUMP_LOCK;
            self.facing = away;
            self.wall_coyote = 0.0;
            events.push(MoveEvent::WallJump(away));
        } else if self.double_jump_ready && tech.has(Tech::DoubleJump) {
            self.double_jump_ready = false;
            self.start_jump(DOUBLE_JUMP_SPEED);
            events.push(MoveEvent::DoubleJump);
        }
    }

    fn start_jump(&mut self, speed: f32) {
        self.body.vy = speed;
        self.jump_buffer = 0.0;
        self.coyote = 0.0;
        self.ground = None;
        self.rising_jump = true;
        self.squash = -0.6;
        if self.is_dashing() {
            // Dash-jump: keep most of the burst.
            self.dash_time = 0.0;
            self.body.vx = self.dash_dir.0 * DASH_SPEED * 0.62;
            self.dash_cooldown = DASH_COOLDOWN;
            self.since_dash = 0.0;
        }
    }

    fn try_dash(&mut self, input: &Intent, tech: &TechSet, events: &mut Vec<MoveEvent>) {
        if self.dash_buffer == 0.0
            || self.dash_cooldown > 0.0
            || self.dash_charges == 0
            || self.is_dashing()
            || self.is_slamming()
            || !tech.has(Tech::Dash)
        {
            return;
        }
        let mut dir = (0.0f32, 0.0f32);
        if input.x.abs() > 0.3 {
            dir.0 = input.x.signum();
        }
        if tech.has(Tech::EightWayDash) && input.y.abs() > 0.4 {
            dir.1 = input.y.signum();
        }
        if dir == (0.0, 0.0) {
            dir.0 = self.facing;
        }
        let len = (dir.0 * dir.0 + dir.1 * dir.1).sqrt();
        self.dash_dir = (dir.0 / len, dir.1 / len);
        self.dash_buffer = 0.0;
        self.dash_charges -= 1;
        self.dash_time = DASH_TIME;
        self.iframes = self.iframes.max(DASH_IFRAMES);
        self.swing = None;
        self.rising_jump = false;
        self.steer_lock = 0.0;
        events.push(MoveEvent::Dash);
    }

    fn try_grapple(
        &mut self,
        input: &Intent,
        course: &Course,
        profile: &TowerProfile,
        tech: &TechSet,
        events: &mut Vec<MoveEvent>,
    ) {
        if !input.grapple_held {
            self.grapple_latched = false;
            if self.swing.take().is_some() {
                self.body.vy = (self.body.vy + 3.0).min(17.0);
                events.push(MoveEvent::GrappleRelease);
            }
            return;
        }
        if self.swing.is_some() || self.grapple_latched || !tech.has(Tech::Grapple) {
            return;
        }
        if let Some(i) = self.best_anchor(course, profile, input) {
            let (dx, dy) = self.to_anchor(course, profile, i);
            self.swing = Some(Swing {
                anchor: i,
                length: (dx * dx + dy * dy).sqrt().max(GRAPPLE_MIN),
            });
            self.grapple_latched = true;
            self.dash_time = 0.0;
            self.slam = Slam::None;
            self.ground = None;
            self.coyote = 0.0;
            self.refill(tech);
            events.push(MoveEvent::GrappleAttach);
        }
    }

    /// Offset from the player's centre to an anchor, in metres.
    fn to_anchor(&self, course: &Course, profile: &TowerProfile, i: usize) -> (f32, f32) {
        let a = course.anchors[i];
        let r = play_radius(profile, self.body.y);
        (
            delta_theta(self.body.theta, a.theta) * r,
            a.y - self.body.centre_y(),
        )
    }

    /// Closest anchor in range, favouring the held or facing direction.
    pub fn best_anchor(
        &self,
        course: &Course,
        profile: &TowerProfile,
        input: &Intent,
    ) -> Option<usize> {
        let dir = if input.x.abs() > 0.2 {
            input.x.signum()
        } else {
            self.facing
        };
        (0..course.anchors.len())
            .filter_map(|i| {
                let (dx, dy) = self.to_anchor(course, profile, i);
                let d = (dx * dx + dy * dy).sqrt();
                (d <= GRAPPLE_RANGE && dy > -0.5).then(|| {
                    let bias = if dx * dir >= -0.5 { 0.0 } else { 5.0 };
                    (i, d + bias)
                })
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    fn swing_forces(&mut self, input: &Intent, course: &Course, profile: &TowerProfile, dt: f32) {
        let Some(mut s) = self.swing else { return };
        s.length = (s.length - GRAPPLE_REEL * dt).max(GRAPPLE_MIN);
        self.swing = Some(s);
        self.sliding = false;
        self.body.vx += input.x * SWING_ACCEL * dt;
        self.body.vy = (self.body.vy - GRAVITY_RISE * 0.85 * dt).max(-MAX_FALL);

        // Rope constraint, solved on next-step positions so the body never
        // visibly stretches past the chain.
        let (dx, dy) = self.to_anchor(course, profile, s.anchor);
        let (nx, ny) = (dx - self.body.vx * dt, dy - self.body.vy * dt);
        let dist = (nx * nx + ny * ny).sqrt();
        if dist > s.length && dist > 1e-3 {
            let pull = (dist - s.length) / dt;
            let max_pull = 40.0 * GRAVITY_RISE * dt + pull.min(16.0);
            let k = pull.min(max_pull) / dist;
            self.body.vx += nx * k;
            self.body.vy += ny * k;
        }
        let speed = (self.body.vx.powi(2) + self.body.vy.powi(2)).sqrt();
        const MAX_SWING: f32 = 21.0;
        if speed > MAX_SWING {
            self.body.vx *= MAX_SWING / speed;
            self.body.vy *= MAX_SWING / speed;
        }
    }

    fn after_move(
        &mut self,
        input: &Intent,
        c: Contacts,
        tech: &TechSet,
        fall_speed: f32,
        dt: f32,
        events: &mut Vec<MoveEvent>,
    ) {
        let was_grounded = self.ground.is_some();
        self.ground = c.ground;
        self.wall = c.wall;
        if c.ground.is_some() {
            if !was_grounded && self.air_time > 0.05 {
                self.squash = smoothstep(4.0, 24.0, fall_speed);
                events.push(MoveEvent::Land(fall_speed));
            }
            if self.slam == Slam::Falling {
                self.slam = Slam::None;
                self.squash = 1.0;
                events.push(MoveEvent::SlamLand);
            }
            self.air_time = 0.0;
            self.coyote = COYOTE_TIME;
            self.sliding = false;
            self.swing = None;
            // A dash along the ground must not refund itself mid-dash.
            if !self.is_dashing() {
                self.refill(tech);
            }
            let v = self.body.vx.abs();
            if v > 1.0 {
                let before = self.run_phase;
                // Cycles per metre: a long, loping stride.
                self.run_phase += v * dt * 0.30;
                if (before * 2.0).floor() != (self.run_phase * 2.0).floor() {
                    events.push(MoveEvent::Footstep);
                }
            }
        } else {
            self.air_time += dt;
            if c.wall != 0 {
                self.wall_coyote = COYOTE_TIME * 0.8;
                self.wall_side = c.wall as f32;
            }
            // Pressing away from the wall releases the slide immediately.
            if input.x * self.wall_side < -0.3 && self.wall == 0 {
                self.sliding = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::platforms::{Anchor, Platform, PlatformKind};
    use crate::math::cylindrical::CylAabb;
    use std::f32::consts::TAU;

    const DT: f32 = 1.0 / 120.0;

    struct Rig {
        p: Player,
        course: Course,
        profile: TowerProfile,
        tech: TechSet,
        events: Vec<MoveEvent>,
    }

    impl Rig {
        fn new(platforms: Vec<Platform>, tech: &[Tech]) -> Self {
            let mut t = TechSet::default();
            tech.iter().for_each(|x| {
                t.grant(*x);
            });
            Self {
                p: Player::new(1.0, 0.0),
                course: Course::new(platforms, vec![], vec![]),
                profile: TowerProfile::new(vec![(0.0, 12.0)]),
                tech: t,
                events: vec![],
            }
        }

        fn floor() -> Platform {
            Platform::new(PlatformKind::Static, CylAabb::from_arc(0.0, TAU, -1.0, 0.0))
        }

        fn step(&mut self, i: Intent) {
            self.course.step(DT);
            self.p.step(
                &i,
                &self.course,
                &self.profile,
                &self.tech,
                DT,
                &mut self.events,
            );
        }

        fn run(&mut self, secs: f32, i: Intent) {
            for _ in 0..(secs / DT).round() as u32 {
                self.step(i);
            }
        }

        fn count(&self, f: impl Fn(&MoveEvent) -> bool) -> usize {
            self.events.iter().filter(|e| f(e)).count()
        }
    }

    const IDLE: Intent = Intent {
        x: 0.0,
        y: 0.0,
        jump_pressed: false,
        jump_held: false,
        dash_pressed: false,
        grapple_held: false,
        attack_pressed: false,
        shoot_held: false,
        interact_pressed: false,
    };
    const RIGHT: Intent = Intent { x: 1.0, ..IDLE };
    const PRESS: Intent = Intent {
        jump_pressed: true,
        jump_held: true,
        ..IDLE
    };
    const HOLD: Intent = Intent {
        jump_held: true,
        ..IDLE
    };

    fn apex(rig: &mut Rig, hold_secs: f32) -> f32 {
        rig.run(0.1, IDLE);
        rig.step(PRESS);
        let mut top: f32 = 0.0;
        for i in 0..150 {
            rig.step(if (i as f32) * DT < hold_secs {
                HOLD
            } else {
                IDLE
            });
            top = top.max(rig.p.body.y);
        }
        top
    }

    #[test]
    fn jump_height_is_variable() {
        let full = apex(&mut Rig::new(vec![Rig::floor()], &[]), 1.0);
        let tap = apex(&mut Rig::new(vec![Rig::floor()], &[]), 0.03);
        assert!((3.0..3.7).contains(&full), "full jump {full}");
        assert!(tap < full * 0.55, "tap {tap} vs full {full}");
    }

    #[test]
    fn accelerates_and_stops_crisply() {
        let mut r = Rig::new(vec![Rig::floor()], &[]);
        r.run(0.12, RIGHT);
        assert!((r.p.body.vx - RUN_SPEED).abs() < 0.01, "slow to start");
        r.run(0.10, IDLE);
        assert_eq!(r.p.body.vx, 0.0, "slides after release");
    }

    /// Walk off a ledge and press jump `delay` seconds later.
    fn coyote_jump(delay: f32) -> bool {
        let ledge = Platform::new(
            PlatformKind::Static,
            CylAabb::from_arc(0.5, 1.05, -0.5, 0.0),
        );
        let mut r = Rig::new(vec![ledge], &[]);
        r.run(0.05, IDLE);
        while r.p.ground.is_some() {
            r.step(RIGHT);
        }
        r.run(delay, RIGHT);
        r.step(Intent { x: 1.0, ..PRESS });
        r.count(|e| *e == MoveEvent::Jump) == 1
    }

    #[test]
    fn coyote_time_is_120ms() {
        assert!(coyote_jump(0.0));
        assert!(coyote_jump(0.10));
        assert!(!coyote_jump(0.14));
    }

    /// Press jump `early` seconds before landing.
    fn buffered_jump(early: f32) -> bool {
        // Measure the fall first, then replay with the press in place.
        let fall = |press_at: Option<u32>| {
            let mut r = Rig::new(vec![Rig::floor()], &[]);
            r.p.body.y = 3.0;
            let mut landed = 0;
            for i in 0..200 {
                let press = press_at == Some(i);
                r.step(if press { PRESS } else { HOLD });
                if landed == 0 && r.p.ground.is_some() {
                    landed = i;
                }
            }
            (landed, r.count(|e| *e == MoveEvent::Jump))
        };
        let (landed, _) = fall(None);
        let at = landed - (early / DT).round() as u32;
        fall(Some(at)).1 == 1
    }

    #[test]
    fn jump_buffer_is_130ms() {
        assert!(buffered_jump(0.02));
        assert!(buffered_jump(0.12));
        assert!(!buffered_jump(0.15));
    }

    fn shaft() -> Vec<Platform> {
        let w =
            |a: f32, b: f32| Platform::new(PlatformKind::Wall, CylAabb::from_arc(a, b, 0.0, 40.0));
        vec![Rig::floor(), w(1.25, 1.35), w(0.65, 0.75)]
    }

    #[test]
    fn wall_slide_is_slow_and_wall_jump_pushes_away() {
        let mut r = Rig::new(shaft(), &[]);
        r.p.body.y = 20.0;
        r.run(0.8, RIGHT);
        assert!(r.p.sliding, "should be sliding");
        assert!((r.p.body.vy + WALL_SLIDE_SPEED).abs() < 0.5);
        r.step(Intent { x: 1.0, ..PRESS });
        assert!(r.p.body.vx < -8.0 && r.p.body.vy > 12.0);
        assert_eq!(r.count(|e| matches!(e, MoveEvent::WallJump(_))), 1);
    }

    #[test]
    fn wall_jumps_climb_a_shaft_without_other_tech() {
        let mut r = Rig::new(shaft(), &[]);
        r.run(0.05, IDLE);
        r.step(Intent { x: 1.0, ..PRESS });
        let mut dir = 1.0;
        for _ in 0..600 {
            let touching = r.p.wall != 0 && r.p.wall as f32 == dir;
            let i = if touching {
                dir = -dir;
                Intent { x: -dir, ..PRESS }
            } else {
                Intent { x: dir, ..HOLD }
            };
            r.step(i);
        }
        assert!(r.p.body.y > 15.0, "only reached {}", r.p.body.y);
    }

    #[test]
    fn double_jump_requires_tech_and_refreshes_on_landing() {
        let double = |tech: &[Tech]| {
            let mut r = Rig::new(vec![Rig::floor()], tech);
            r.run(0.05, IDLE);
            r.step(PRESS);
            r.run(0.35, HOLD);
            r.step(PRESS);
            r.run(0.2, HOLD);
            r.step(PRESS);
            r.run(2.0, HOLD);
            r.count(|e| *e == MoveEvent::DoubleJump)
        };
        assert_eq!(double(&[]), 0);
        assert_eq!(double(&[Tech::DoubleJump]), 1, "only one per airtime");
    }

    #[test]
    fn dash_is_fast_flat_and_grants_iframes() {
        let mut r = Rig::new(vec![Rig::floor()], &[Tech::Dash]);
        r.p.body.y = 6.0;
        r.p.refill(&r.tech.clone());
        let (t0, y0) = (r.p.body.theta, r.p.body.y);
        r.step(Intent {
            dash_pressed: true,
            y: 1.0,
            ..RIGHT
        });
        assert!(r.p.iframes > 0.1);
        r.run(DASH_TIME - DT, RIGHT);
        let dist = delta_theta(t0, r.p.body.theta) * 13.25;
        assert!((3.5..4.6).contains(&dist), "dashed {dist} m");
        assert!((r.p.body.y - y0).abs() < 0.05, "horizontal dash drifted");
        r.run(0.3, IDLE);
        r.step(Intent {
            dash_pressed: true,
            ..RIGHT
        });
        assert_eq!(r.count(|e| *e == MoveEvent::Dash), 1, "one charge only");
    }

    #[test]
    fn eight_way_and_double_dash() {
        let tech = [Tech::Dash, Tech::EightWayDash, Tech::DoubleDash];
        let mut r = Rig::new(vec![Rig::floor()], &tech);
        r.p.body.y = 6.0;
        r.p.refill(&r.tech.clone());
        let up = Intent {
            y: 1.0,
            dash_pressed: true,
            ..IDLE
        };
        r.step(up);
        r.run(DASH_TIME, IDLE);
        assert!(r.p.body.y > 9.0, "upward dash reached {}", r.p.body.y);
        r.run(DASH_COOLDOWN, IDLE);
        r.step(Intent { x: 1.0, ..up });
        assert_eq!(r.count(|e| *e == MoveEvent::Dash), 2);
        let (dx, dy) = r.p.dash_dir;
        assert!((dx - dy).abs() < 1e-3 && (dx * dx + dy * dy - 1.0).abs() < 1e-3);
    }

    #[test]
    fn grapple_swings_and_flings() {
        let mut r = Rig::new(vec![Rig::floor()], &[Tech::Grapple]);
        r.course.anchors = vec![Anchor {
            theta: 1.0 + 6.0 / 13.25,
            y: 16.0,
        }];
        r.p.body.y = 10.0;
        let hold = Intent {
            grapple_held: true,
            ..RIGHT
        };
        r.step(hold);
        assert!(r.p.swing.is_some());
        let mut fastest: f32 = 0.0;
        for _ in 0..90 {
            r.step(hold);
            let s = r.p.swing.expect("stays attached");
            let (dx, dy) = r.p.to_anchor(&r.course, &r.profile, 0);
            let d = (dx * dx + dy * dy).sqrt();
            assert!(d < s.length + 0.8, "chain stretched to {d} of {}", s.length);
            fastest = fastest.max(r.p.body.vx);
        }
        assert!(fastest > 9.5, "swing never beat running: {fastest}");
        r.step(IDLE);
        assert!(r.p.swing.is_none());
        assert_eq!(r.count(|e| *e == MoveEvent::GrappleRelease), 1);
    }

    #[test]
    fn slam_drops_hard_and_reports_landing() {
        let mut r = Rig::new(vec![Rig::floor()], &[Tech::HeavySlam]);
        r.p.body.y = 8.0;
        r.p.start_slam();
        r.run(0.6, IDLE);
        assert_eq!(r.count(|e| *e == MoveEvent::SlamLand), 1);
        assert!(!r.p.is_slamming());
    }

    #[test]
    fn drops_through_ledges_but_not_ring_floors() {
        let ledge = Platform::new(PlatformKind::Static, CylAabb::from_arc(0.5, 1.5, 3.6, 4.0));
        let mut r = Rig::new(vec![Rig::floor(), ledge], &[]);
        r.p.body.y = 4.0;
        r.run(0.1, IDLE);
        assert_eq!(r.p.ground, Some(1));
        let down = Intent { y: -1.0, ..PRESS };
        r.step(down);
        r.run(0.8, IDLE);
        assert_eq!(r.p.ground, Some(0));
        r.step(down);
        assert!(r.p.body.vy > 0.0, "ring floors give a normal jump");
    }

    #[test]
    fn belts_carry_a_standing_player() {
        let belt = Platform::new(
            PlatformKind::Belt { speed: 4.0 },
            CylAabb::from_arc(0.0, TAU, -1.0, 0.0),
        );
        let mut r = Rig::new(vec![belt], &[]);
        r.run(1.0, IDLE);
        let moved = delta_theta(1.0, r.p.body.theta) * 13.25;
        assert!((moved - 4.0).abs() < 0.15, "moved {moved}");
    }
}
