//! A bot that climbs using the real player controller.
//!
//! It serves two jobs: proving that generated stages can be finished (the
//! loader and the tests both call [`verify`]) and playing the full game loop
//! for `--autoplay` soak tests.
//!
//! For each hop it tries randomised plans in a cloned simulation until one
//! lands, then replays that plan for real.

use crate::engine::timestep::SIM_DT;
use crate::game::physics::play_radius;
use crate::game::platforms::Course;
use crate::game::player::{Intent, MoveEvent, Player, RUN_SPEED, Tech, TechSet};
use crate::game::stage::Stage;
use crate::game::world::World;
use crate::math::cylindrical::{TowerProfile, delta_theta};
use crate::math::rng::Rng;

/// Plans tried per hop before declaring it impossible.
const ATTEMPTS: u32 = 220;
/// Longest a single hop may take, in simulation steps.
const HOP_STEPS: u32 = 720;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    Leap,
    WallClimb,
    Grapple,
}

/// Parameters of one closed-loop hop.
#[derive(Debug, Clone, Copy)]
pub struct Plan {
    mode: Mode,
    /// Seconds to wait before committing (lets moving ledges come round).
    delay: f32,
    /// Where on the current ledge to wait, as a fraction of its half width.
    stand: f32,
    /// Distance from the ledge edge at which to jump.
    launch: f32,
    /// Where on the target to aim, as a fraction of its half width.
    aim: f32,
    /// Fall speed at which to spend the double jump.
    double_at: f32,
    /// Use a dash when farther than this from the target (metres).
    dash_beyond: f32,
    dash_at: f32,
    /// Let go of the chain this far past the pylon.
    release: f32,
    side: f32,
}

impl Plan {
    fn random(
        rng: &mut Rng,
        attempt: u32,
        tech: &TechSet,
        grapple_near: bool,
        walls: bool,
    ) -> Self {
        let mode = match attempt % 3 {
            0 if walls => Mode::WallClimb,
            1 if grapple_near && tech.has(Tech::Grapple) => Mode::Grapple,
            _ => Mode::Leap,
        };
        Self {
            mode,
            delay: if attempt < 6 {
                0.0
            } else {
                rng.range(0.0, 3.2)
            },
            stand: rng.range(-0.75, 0.75),
            launch: if rng.chance(0.6) {
                rng.range(0.1, 1.0)
            } else {
                rng.range(1.0, 3.2)
            },
            aim: rng.range(-0.75, 0.75),
            double_at: if rng.chance(0.6) {
                rng.range(-3.0, 1.5)
            } else {
                rng.range(-12.0, -3.0)
            },
            dash_beyond: if rng.chance(0.7) {
                rng.range(1.5, 5.0)
            } else {
                99.0
            },
            dash_at: rng.range(-9.0, 9.0),
            release: rng.range(0.0, 4.5),
            side: rng.sign(),
        }
    }
}

/// Executes a [`Plan`] toward a set of acceptable target platforms.
#[derive(Debug, Clone)]
pub struct Pilot {
    plan: Plan,
    clock: f32,
    airborne: bool,
    let_go: bool,
    side: f32,
}

impl Pilot {
    fn new(plan: Plan) -> Self {
        Self {
            plan,
            clock: 0.0,
            airborne: false,
            let_go: false,
            side: plan.side,
        }
    }

    pub fn intent(
        &mut self,
        p: &Player,
        course: &Course,
        profile: &TowerProfile,
        tech: &TechSet,
        targets: &[u32],
    ) -> Intent {
        self.clock += SIM_DT;
        let r = play_radius(profile, p.body.y);
        let plan = self.plan;
        let mut out = Intent::default();
        // Nearest acceptable platform.
        let Some(t) = targets
            .iter()
            .map(|i| &course.platforms[*i as usize].aabb)
            .min_by(|a, b| {
                let d = |x: f32| delta_theta(p.body.theta, x).abs();
                d(a.theta).total_cmp(&d(b.theta))
            })
        else {
            return out;
        };
        let ring = t.is_full_ring();
        let half = t.half_theta * r;
        let dx = if ring {
            0.0
        } else {
            delta_theta(p.body.theta, t.theta) * r + plan.aim * half
        };
        let below = t.y_max - p.body.y;
        let toward = if dx.abs() < 0.22 { 0.0 } else { dx.signum() };

        if let Some(g) = p.ground {
            let here = &course.platforms[g as usize].aabb;
            if self.clock < plan.delay {
                // Wait at the chosen spot, resisting conveyors.
                let belt = course
                    .solids()
                    .iter()
                    .find(|s| s.id == g)
                    .map_or(0.0, |s| s.belt);
                out.x = -(belt / RUN_SPEED);
                if !here.is_full_ring() {
                    let spot = here.theta + here.half_theta * plan.stand;
                    let off = delta_theta(p.body.theta, spot) * r;
                    out.x = (out.x + off * 1.2).clamp(-1.0, 1.0);
                }
                return out;
            }
            let edge = if here.is_full_ring() {
                f32::MAX
            } else {
                let to_edge = here.half_theta - delta_theta(here.theta, p.body.theta) * dx.signum();
                to_edge * r
            };
            let to_target_edge = (dx.abs() - half).max(0.0);
            if plan.mode == Mode::WallClimb {
                // Line up under the middle of the shaft before jumping.
                let dx = delta_theta(p.body.theta, t.theta) * r;
                out.x = if dx.abs() < 0.3 { 0.0 } else { dx.signum() };
                out.jump_pressed = dx.abs() < 0.6;
                out.jump_held = out.jump_pressed;
                return out;
            }
            out.x = toward;
            // Jump when under/near the target, or at the lip of our ledge.
            let reach = if here.is_full_ring() {
                1.5 + plan.launch * 2.0
            } else {
                0.4
            };
            if edge < plan.launch || to_target_edge < reach {
                out.jump_pressed = true;
                out.jump_held = true;
            }
            self.airborne = false;
            return out;
        }

        self.airborne = true;
        out.jump_held = p.body.vy > -1.0;
        out.x = toward;
        if plan.mode == Mode::WallClimb && below > 0.4 {
            if p.wall != 0 {
                out.x = p.wall as f32;
                out.jump_pressed = p.body.vy < 9.0;
                self.side = -(p.wall as f32);
            } else {
                out.x = self.side;
            }
            return out;
        }
        if plan.mode == Mode::Grapple && !self.let_go {
            if let Some(s) = p.swing {
                let a = course.anchors[s.anchor];
                let past = -delta_theta(p.body.theta, a.theta) * r * dx.signum();
                out.x = dx.signum();
                out.grapple_held = past < plan.release;
                self.let_go = !out.grapple_held;
                return out;
            }
            out.grapple_held = p.body.vy < 8.0;
        }
        let short = below > -0.2 || dx.abs() > half;
        // Press only when it will do something: a mashed jump stays buffered
        // and would fire again on touchdown.
        if short && p.body.vy < plan.double_at && p.can_double_jump() {
            out.jump_pressed = true;
            out.jump_held = true;
        }
        if p.dash_charges > 0
            && !p.is_dashing()
            && p.body.vy < plan.dash_at
            && (dx.abs() > plan.dash_beyond || (tech.has(Tech::EightWayDash) && below > 1.5))
        {
            out.dash_pressed = true;
            out.x = if dx.abs() > 0.8 { dx.signum() } else { 0.0 };
            out.y = if below > 1.0 { 1.0 } else { 0.0 };
        }
        out
    }
}

/// Search for a plan that takes `player` onto one of `targets`.
pub fn find_plan(
    player: &Player,
    course: &Course,
    profile: &TowerProfile,
    tech: &TechSet,
    targets: &[u32],
    rng: &mut Rng,
) -> Option<Plan> {
    let near = |t: f32, y: f32| {
        let r = play_radius(profile, player.body.y);
        delta_theta(player.body.theta, t).abs() * r < 16.0 && (y - player.body.y).abs() < 14.0
    };
    let grapple = course.anchors.iter().any(|a| near(a.theta, a.y));
    let walls = course
        .platforms
        .iter()
        .any(|p| p.is_wall() && near(p.aabb.theta, p.aabb.y_min));
    (0..ATTEMPTS)
        .map(|a| Plan::random(rng, a, tech, grapple, walls))
        .find(|plan| simulate(*plan, player, course, profile, tech, targets).is_some())
}

/// Not inside the footprint of any hazard, dormant or not.
fn safe_to_stand(p: &Player, course: &Course, profile: &TowerProfile) -> bool {
    let mut b = p.body.aabb(play_radius(profile, p.body.y));
    b.half_theta *= 1.2;
    !course.hazards.iter().any(|h| h.aabb.overlaps(&b))
}

/// Run a plan in a sandbox; returns the player's state on success.
fn simulate(
    plan: Plan,
    player: &Player,
    course: &Course,
    profile: &TowerProfile,
    tech: &TechSet,
    targets: &[u32],
) -> Option<(Player, Course)> {
    let mut p = player.clone();
    let mut c = course.clone();
    let mut pilot = Pilot::new(plan);
    let mut events: Vec<MoveEvent> = Vec::new();
    let start_y = p.body.y;
    let floor = start_y - 3.0;
    let goal = targets
        .first()
        .and_then(|t| c.platforms[*t as usize].route)
        .or(Some(u32::MAX));
    for _ in 0..HOP_STEPS {
        c.step(SIM_DT);
        let i = pilot.intent(&p, &c, profile, tech, targets);
        events.clear();
        p.step(&i, &c, profile, tech, SIM_DT, &mut events);
        if let Some(g) = p.ground {
            c.press(g);
            // Overshooting onto a later step of the route is a bonus.
            if targets.contains(&g) || c.platforms[g as usize].route > goal {
                return safe_to_stand(&p, &c, profile).then_some((p, c));
            }
            // Touching down on the way up is fine; losing ground is not.
            if p.body.y < start_y - 2.0 {
                return None;
            }
        }
        let r = play_radius(profile, p.body.y);
        if p.body.y < floor || c.hazard_hit(&p.body.aabb(r)).is_some() {
            return None;
        }
    }
    None
}

/// Check that the critical path can be climbed end to end. On failure returns
/// the index of the first impossible hop.
pub fn verify(stage: &Stage, tech: &TechSet, progress: &dyn Fn(f32)) -> Result<(), usize> {
    let route = stage.course.route();
    let mut rng = Rng::new(stage.seed ^ 0xB07);
    let mut course = stage.course.clone();
    let mut player = Player::new(0.0, 0.0);
    player.ground = route[0].first().copied();
    player.refill(tech);
    let mut i = 1;
    while let Some(targets) = route.get(i) {
        // From a terrace, start beneath the first ledge like a player would.
        if let Some(g) = player.ground
            && course.platforms[g as usize].home.is_full_ring()
        {
            player.body.theta = course.platforms[targets[0] as usize].home.theta;
        }
        let plan = find_plan(&player, &course, &stage.profile, tech, targets, &mut rng).ok_or(i)?;
        (player, course) =
            simulate(plan, &player, &course, &stage.profile, tech, targets).ok_or(i)?;
        progress(i as f32 / (route.len() - 1) as f32);
        // Continue from wherever we landed, which may have skipped a step.
        let landed = player
            .ground
            .and_then(|g| course.platforms[g as usize].route)
            .map_or(i, |o| o as usize);
        i = landed.max(i) + 1;
    }
    Ok(())
}

/// Plays a live stage: replans every time it lands.
pub struct Autopilot {
    /// Planning works on a clone of the live course, so it sees the future of
    /// every moving platform but none of the enemies.
    rng: Rng,
    pilot: Option<Pilot>,
    targets: Vec<u32>,
    planned_from: Option<u32>,
    timer: f32,
    /// Wait before searching again after finding no way up.
    retry: f32,
}

impl Autopilot {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: Rng::new(seed),
            pilot: None,
            targets: Vec::new(),
            planned_from: None,
            timer: 0.0,
            retry: 0.0,
        }
    }

    /// Decide this step's input for a live world.
    pub fn play(&mut self, w: &World) -> Intent {
        let on_top = w.player.ground.is_some() && w.player.body.y > w.stage.height - 0.1;
        if on_top {
            return Intent {
                x: w.arc_to(w.stage.gate).signum(),
                ..Default::default()
            };
        }
        let mut i = self.climb(
            &w.player,
            &w.stage.course,
            &w.stage.profile,
            &w.tech,
            &w.route,
        );
        if let Some((dx, dy, _)) = w.threat() {
            let facing = if i.x != 0.0 {
                i.x.signum()
            } else {
                w.player.facing
            };
            let ahead = dx * facing > -0.5;
            // Strike in passing, but never spend a slam mid-hop.
            i.attack_pressed = ahead && dx.abs() < 2.4 && dy.abs() < 1.6 && i.y >= 0.0;
            i.shoot_held = ahead && dx.abs() < 9.0 && dy.abs() < 1.1;
        }
        i
    }

    fn climb(
        &mut self,
        p: &Player,
        course: &Course,
        profile: &TowerProfile,
        tech: &TechSet,
        route: &[Vec<u32>],
    ) -> Intent {
        self.timer += SIM_DT;
        self.retry -= SIM_DT;
        let stale = self.timer > 5.0;
        let lost = self.pilot.is_none() && self.retry <= 0.0;
        if let Some(g) = p.ground
            && p.stun == 0.0
            && (lost || (self.pilot.is_some() && self.planned_from != Some(g)) || stale)
        {
            // Aim for the next group above wherever we are standing now.
            let here = course.platforms[g as usize].aabb.y_max;
            let at = route.iter().position(|r| r.contains(&g));
            let next = match at {
                Some(i) => i + 1,
                None => route
                    .iter()
                    .position(|r| course.platforms[r[0] as usize].home.y_max > here + 0.5)
                    .unwrap_or(route.len()),
            };
            self.targets = route.get(next).cloned().unwrap_or_default();
            self.planned_from = Some(g);
            self.timer = 0.0;
            self.pilot =
                find_plan(p, course, profile, tech, &self.targets, &mut self.rng).map(Pilot::new);
            if self.pilot.is_none() {
                self.retry = 0.4;
            }
        }
        match &mut self.pilot {
            Some(pilot) => pilot.intent(p, course, profile, tech, &self.targets),
            // Too far to plan from here: walk toward the next ledge.
            None => Intent {
                x: self.targets.first().map_or(0.0, |t| {
                    let to = course.platforms[*t as usize].aabb.theta;
                    delta_theta(p.body.theta, to).signum()
                }),
                ..Default::default()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::platforms::{Platform, PlatformKind};
    use crate::game::stage::{STAGE_COUNT, expand, gap_between, stage_def, tech_through};
    use crate::math::cylindrical::CylAabb;

    fn hop(rise: f32, gap: f32, tech: &TechSet) -> bool {
        let profile = TowerProfile::new(vec![(0.0, 12.0)]);
        let r = 13.25;
        let a = CylAabb::new(1.0, 2.0 / r, -0.5, 0.0);
        let b = CylAabb::new(1.0 + (4.0 + gap) / r, 2.0 / r, rise - 0.5, rise);
        let course = Course::new(
            vec![
                Platform::new(PlatformKind::Static, a),
                Platform::new(PlatformKind::Static, b),
            ],
            vec![],
            vec![],
        );
        let mut p = Player::new(1.0, 0.0);
        p.ground = Some(0);
        p.refill(tech);
        find_plan(&p, &course, &profile, tech, &[1], &mut Rng::new(1)).is_some()
    }

    #[test]
    fn solver_knows_what_is_and_is_not_possible() {
        let basic = tech_through(0);
        assert!(hop(2.4, 2.5, &basic));
        assert!(!hop(4.5, 1.0, &basic), "too high for a single jump");
        assert!(!hop(1.0, 12.0, &basic), "too far without a dash");
        let double = tech_through(1);
        assert!(hop(4.5, 1.0, &double));
        assert!(hop(1.0, 8.0, &tech_through(2)));
    }

    /// Human-readable summary of a hop, for failure messages.
    fn describe(stage: &Stage, step: usize) -> String {
        let route = stage.course.route();
        let get = |i: usize| &stage.course.platforms[route[i][0] as usize];
        let (a, b) = (get(step - 1), get(step));
        let r = play_radius(&stage.profile, b.home.y_max);
        format!(
            "{:?} -> {:?}, rise {:.1} gap {:.1} (r {r:.0}, target width {:.1}, y {:.0}, walls {})",
            a.kind,
            b.kind,
            b.home.y_max - a.home.y_max,
            gap_between(&stage.profile, &a.home, &b.home),
            b.home.half_theta * 2.0 * r,
            b.home.y_max,
            stage
                .course
                .platforms
                .iter()
                .any(|p| p.is_wall() && p.home.y_min > a.home.y_max && p.home.y_max < b.home.y_max),
        )
    }

    fn check(index: usize, seeds: std::ops::Range<u64>) {
        let (def, tech) = (stage_def(index), tech_through(index));
        let mut failed = Vec::new();
        for seed in seeds.clone() {
            let stage = expand(index, &def, seed);
            if let Err(step) = verify(&stage, &tech, &|_| {}) {
                failed.push((seed, step));
                println!("seed {seed} step {step}: {}", describe(&stage, step));
            }
        }
        // The loader re-rolls failures, so a few are tolerable; the canonical
        // seed must work first time.
        let limit = seeds.count() / 12;
        assert!(failed.len() <= limit, "{}: {failed:?}", def.name);
        assert!(
            !failed.iter().any(|(s, _)| *s == 0),
            "{}: canonical layout fails at {:?}",
            def.name,
            failed[0]
        );
    }

    macro_rules! climbable {
        ($($name:ident: $i:expr;)*) => {$(
            #[test]
            fn $name() { check($i, 0..24); }
        )*};
    }

    // One test per stratum so they run in parallel.
    climbable! {
        stratum_1_is_climbable: 0;
        stratum_2_is_climbable: 1;
        stratum_3_is_climbable: 2;
        stratum_4_is_climbable: 3;
        stratum_5_is_climbable: 4;
        stratum_6_is_climbable: 5;
    }

    #[test]
    fn covers_every_stage() {
        assert_eq!(STAGE_COUNT, 6, "add a climbable test for new strata");
    }
}
