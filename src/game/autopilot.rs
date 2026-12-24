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
use crate::game::platforms::{Anchor, Course, PlatformKind, Sweep};
use crate::game::player::{Intent, MoveEvent, Player, RUN_SPEED, Tech, TechSet};
use crate::game::props::{Prop, PropKind};
use crate::game::stage::Stage;
use crate::game::warden::{Mood as WardenMood, Warden, WardenMove};
use crate::game::world::World;
use crate::math::cylindrical::{TowerProfile, delta_theta};
use crate::math::rng::Rng;

/// Plans tried per hop before declaring it impossible.
const ATTEMPTS: u32 = 220;
/// A timed ledge must have this long left in it to be worth landing on.
const FOOTING: f32 = 0.75;
/// Fresh starts allowed, from a hop or two further down, at any one place.
const SETBACKS: usize = 5;
/// Longest a single hop may take, in simulation steps.
const HOP_STEPS: u32 = 720;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    Leap,
    WallClimb,
    Grapple,
    /// Make use of the prop at this index on the way.
    Via(usize),
    /// Turn the tower until the next ledge is in reach.
    Turn,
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
    /// A patient bot tries every moment equally; otherwise it goes at once if
    /// it can.
    fn random(rng: &mut Rng, attempt: u32, modes: &[Mode], patient: bool) -> Self {
        let mode = modes[attempt as usize % modes.len()];
        Self {
            mode,
            delay: if attempt < 6 && !patient {
                0.0
            } else if rng.chance(0.4) && !patient {
                rng.range(0.0, 0.5)
            } else {
                rng.range(0.0, 3.6)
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
    /// Finished with the prop named by the plan.
    used: bool,
    was: (f32, f32),
}

/// The player's position relative to a prop, in metres.
fn offset_to(p: &Player, q: &Prop, r: f32) -> (f32, f32) {
    (
        delta_theta(p.body.theta, q.theta) * r,
        q.y - p.body.centre_y(),
    )
}

impl Pilot {
    fn new(plan: Plan) -> Self {
        Self {
            plan,
            clock: 0.0,
            airborne: false,
            let_go: false,
            side: plan.side,
            used: false,
            was: (0.0, 0.0),
        }
    }

    /// Steering for the prop a plan goes through, until it is done with.
    fn via(
        &mut self,
        i: usize,
        p: &Player,
        course: &Course,
        r: f32,
        toward: f32,
        below: f32,
    ) -> Option<Intent> {
        let q = &course.props[i];
        let (px, py) = offset_to(p, q, r);
        let grounded = p.ground.is_some();
        let mut out = Intent {
            x: if px.abs() < 0.25 { 0.0 } else { px.signum() },
            jump_held: !grounded && p.body.vy > -1.0,
            ..Default::default()
        };
        match q.kind {
            PropKind::Door { .. } => {
                if p.crypt.is_some() {
                    self.used = true;
                } else if grounded {
                    out.interact_pressed = px.abs() < 0.5;
                }
                Some(out)
            }
            PropKind::Window { .. } => {
                let jumped = delta_theta(self.was.0, p.body.theta).abs() * r > 2.0;
                if jumped && self.clock > 0.1 {
                    self.used = true;
                    return None;
                }
                let level = py.abs() < 1.6;
                out.dash_pressed = level && px.abs() < 3.6;
                if !level && py > 0.0 && grounded && px.abs() < 4.0 {
                    (out.jump_pressed, out.jump_held) = (true, true);
                }
                Some(out)
            }
            PropKind::Plume { .. } => {
                if grounded {
                    (out.jump_pressed, out.jump_held) = (px.abs() < 3.4, true);
                } else if below < -0.5 {
                    self.used = true;
                    return None;
                }
                Some(out)
            }
            PropKind::Chain { .. } => {
                if grounded {
                    return None;
                }
                out.x = toward;
                let mut me = p.body.aabb(r);
                me.half_theta *= 0.8;
                let on = course.touching(
                    &me,
                    |_| r,
                    |c| matches!(c.kind, PropKind::Chain { .. }) && c.since > 0.3,
                );
                if on.is_some() && p.body.vy < 2.0 {
                    (out.jump_pressed, out.jump_held) = (true, true);
                    return Some(out);
                }
                None
            }
            PropKind::Pylon => {
                // The next one up that has not just been used.
                let next = course
                    .props
                    .iter()
                    .filter(|q| q.kind == PropKind::Pylon && q.since > 1.5)
                    .map(|q| offset_to(p, q, r))
                    .filter(|(dx, dy)| *dy > 0.3 && dx.hypot(*dy) < 9.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                let (px, py) = next?;
                out.x = if px.abs() < 0.3 { 0.0 } else { px.signum() };
                if grounded {
                    (out.jump_pressed, out.jump_held) = (px.abs() < 2.6, true);
                } else if px.hypot(py) < 4.2 && p.body.vy < 6.0 && !p.is_dashing() {
                    out.dash_pressed = p.dash_charges > 0;
                    let slant = px.abs() > py * 0.45;
                    (out.x, out.y) = (if slant { px.signum() } else { 0.0 }, 1.0);
                    if p.dash_charges == 0 && p.can_double_jump() {
                        (out.jump_pressed, out.jump_held) = (true, true);
                    }
                }
                Some(out)
            }
            _ => None,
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
        let Some(goal) = targets
            .iter()
            .map(|i| &course.platforms[*i as usize])
            .min_by(|a, b| {
                let d = |x: f32| delta_theta(p.body.theta, x).abs();
                d(a.aabb.theta).total_cmp(&d(b.aabb.theta))
            })
        else {
            return out;
        };
        let t = &goal.aabb;
        let ring = t.is_full_ring();
        let half = t.half_theta * r;
        let dx = if ring {
            0.0
        } else if goal.is_stable() && goal.rise() != 0.0 && p.ground.is_some() {
            // Get onto a ramp at its nearer end, unless that is out of reach.
            let c = delta_theta(p.body.theta, t.theta) * r;
            let end = |s: f32| c + s * (half - 1.2 - plan.aim.abs());
            let near = if c > 0.0 { -1.0 } else { 1.0 };
            let up = goal.surface(t.theta + near * t.half_theta) - p.body.y;
            end(if up < 2.8 { near } else { -near })
        } else {
            delta_theta(p.body.theta, t.theta) * r + plan.aim * half
        };
        let below = goal.surface(p.body.theta) - p.body.y;
        let toward = if dx.abs() < 0.22 { 0.0 } else { dx.signum() };

        if let Mode::Via(i) = plan.mode
            && !self.used
            && (p.ground.is_none() || self.clock >= plan.delay)
        {
            let step = self.via(i, p, course, r, toward, below);
            self.was = (p.body.theta, p.body.y);
            if let Some(i) = step {
                return i;
            }
        }

        if let Some(g) = p.ground
            && plan.mode == Mode::Turn
            && !self.used
        {
            let here = &course.platforms[g as usize].aabb;
            let c = delta_theta(here.theta, t.theta) * r;
            let close = half + here.half_theta * r + 0.8 + plan.launch * 0.7;
            if c.abs() > close && p.torque > 0.5 {
                out.turn = -c.signum();
                return out;
            }
            self.used = true;
        }
        if let Some(g) = p.ground {
            let here = &course.platforms[g as usize];
            let floor = here.terrace;
            match here.kind {
                // Stand still and let the boiler do the work.
                PlatformKind::Hatch { .. } if below > 3.0 => {
                    let off = delta_theta(p.body.theta, here.aabb.theta) * r;
                    out.x = (off * 1.5).clamp(-1.0, 1.0);
                    return out;
                }
                // Hop straight up at one end and come down hard on it.
                PlatformKind::Tilt { sprung: true, .. } if below > 3.4 => {
                    let end = here.aabb.theta + here.aabb.half_theta * 0.72 * plan.side;
                    let off = delta_theta(p.body.theta, end) * r;
                    if off.abs() > 0.4 {
                        out.x = off.signum();
                    } else {
                        (out.jump_pressed, out.jump_held) = (p.body.vx.abs() < 1.0, true);
                    }
                    return out;
                }
                _ => {}
            }
            if self.clock < plan.delay {
                // Wait at the chosen spot, resisting conveyors.
                let belt = course
                    .solids()
                    .iter()
                    .find(|s| s.id == g)
                    .map_or(0.0, |s| s.belt);
                out.x = -(belt / RUN_SPEED);
                if !floor {
                    let spot = here.aabb.theta + here.aabb.half_theta * plan.stand;
                    let off = delta_theta(p.body.theta, spot) * r;
                    out.x = (out.x + off * 1.2).clamp(-1.0, 1.0);
                }
                return out;
            }
            let level = |a: &Anchor| (0.0..12.0).contains(&(a.y - p.body.y));
            if plan.mode == Mode::Grapple
                && course
                    .anchors
                    .iter()
                    .any(|a| a.sweep != Sweep::Fixed && level(a))
            {
                // A moving arm lifts us straight off the ledge: wait for it.
                let near = p.best_anchor(course, profile, &out);
                out.grapple_held = near.is_some_and(|a| course.anchors[a].sweep != Sweep::Fixed);
                out.x = if out.grapple_held { toward } else { 0.0 };
                return out;
            }
            let edge = if floor {
                f32::MAX
            } else {
                let off = delta_theta(here.aabb.theta, p.body.theta) * dx.signum();
                (here.aabb.half_theta - off) * r
            };
            // Standing underneath stone: step out from under it first.
            let centre = delta_theta(p.body.theta, t.theta) * r;
            if goal.solid && below > 0.5 && centre.abs() < half + 0.9 {
                out.x = if centre > 0.0 { -1.0 } else { 1.0 };
                return out;
            }
            // `dx` is measured to the near end of a ramp, not to its middle.
            let grab = if goal.rise() == 0.0 { half } else { 0.6 };
            let to_target_edge = (dx.abs() - grab).max(0.0);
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
            let reach = if floor { 1.5 + plan.launch * 2.0 } else { 0.4 };
            // Racing down a buttress: take every metre of it.
            let lip = if p.coasting {
                plan.launch.min(0.8)
            } else {
                plan.launch
            };
            if edge < lip || (to_target_edge < reach && !p.coasting) {
                out.jump_pressed = true;
                out.jump_held = true;
            }
            self.airborne = false;
            return out;
        }

        self.airborne = true;
        out.jump_held = p.body.vy > -1.0;
        out.x = toward;
        // Thrown straight up by a beam: get above the target before crossing.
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
                out.x = dx.signum();
                out.grapple_held = if a.sweep == Sweep::Fixed {
                    let past = -delta_theta(p.body.theta, a.theta) * r * dx.signum();
                    past < plan.release
                } else {
                    // Ride it until the far side is within a leap.
                    dx.abs() > 1.5 + plan.release * 1.4
                };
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
    patient: bool,
) -> Option<Plan> {
    let r = play_radius(profile, player.body.y);
    // Still a walk away along the floor: don't waste a search on it.
    let on_floor = player
        .ground
        .is_some_and(|g| course.platforms[g as usize].terrace);
    let nearest = targets
        .iter()
        .map(|i| &course.platforms[*i as usize].aabb)
        .map(|t| (delta_theta(player.body.theta, t.theta).abs() - t.half_theta) * r)
        .fold(f32::MAX, f32::min);
    if on_floor && nearest > 11.0 {
        return None;
    }
    let modes = modes_from(player, course, r, tech);
    let attempts = ATTEMPTS + 60 * (modes.len() as u32 - 1);
    (0..attempts)
        .map(|a| Plan::random(rng, a, &modes, patient))
        .find(|plan| simulate(*plan, player, course, profile, tech, targets).is_some())
}

/// Every way of moving on that the surroundings offer.
fn modes_from(player: &Player, course: &Course, r: f32, tech: &TechSet) -> Vec<Mode> {
    let near = |t: f32, y: f32| {
        delta_theta(player.body.theta, t).abs() * r < 16.0 && (y - player.body.y).abs() < 14.0
    };
    let mut modes = vec![Mode::Leap];
    let on_ledge = player
        .ground
        .is_some_and(|g| !course.platforms[g as usize].terrace);
    let sign = course
        .props
        .iter()
        .any(|q| matches!(q.kind, PropKind::Keyway { .. }) && near(q.theta, q.y));
    if on_ledge && sign && player.torque > 14.0 {
        modes.push(Mode::Turn);
    }
    let walls = course
        .platforms
        .iter()
        .any(|p| p.is_wall() && near(p.aabb.theta, p.aabb.y_min));
    if walls {
        modes.push(Mode::WallClimb);
    }
    let level = |y: f32| (y - player.body.y).abs() < 14.0;
    let hook = |a: &Anchor| near(a.theta, a.y) || (a.sweep != Sweep::Fixed && level(a.y));
    if tech.has(Tech::Grapple) && course.anchors.iter().any(hook) {
        modes.push(Mode::Grapple);
    }
    // The closest useful prop of each kind.
    let mut seen: Vec<std::mem::Discriminant<PropKind>> = Vec::new();
    let mut props: Vec<(f32, usize)> = course
        .props
        .iter()
        .enumerate()
        .map(|(i, q)| (offset_to(player, q, r), i))
        .filter(|((dx, dy), _)| dx.abs() < 13.0 && (-3.0..9.0).contains(dy))
        .map(|((dx, dy), i)| (dx.hypot(dy), i))
        .collect();
    props.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, i) in props {
        let kind = course.props[i].kind;
        let useful = match kind {
            PropKind::Door { .. } | PropKind::Plume { .. } | PropKind::Chain { .. } => true,
            PropKind::Window { .. } => tech.has(Tech::Dash),
            PropKind::Pylon => tech.has(Tech::EightWayDash),
            _ => false,
        };
        let d = std::mem::discriminant(&kind);
        if useful && !seen.contains(&d) {
            seen.push(d);
            modes.push(Mode::Via(i));
        }
    }
    modes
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
    let mut c = course.near(p.body.y);
    let mut pilot = Pilot::new(plan);
    let mut events: Vec<MoveEvent> = Vec::new();
    let start_y = p.body.y;
    // A buttress may run a long way down before the leap at its foot.
    let from = p.ground;
    let dip = from.map_or(0.0, |g| {
        let g = &c.platforms[g as usize];
        start_y - g.surface(p.body.theta).min(g.aabb.y_max - g.rise().abs())
    });
    let floor = start_y - 3.0 - dip;
    let goal = targets
        .first()
        .and_then(|t| c.platforms[*t as usize].route)
        .or(Some(u32::MAX));
    // Riding an arm right round the tower takes a while.
    let waits = plan.mode == Mode::Grapple
        && c.anchors
            .iter()
            .any(|a| matches!(a.sweep, Sweep::Astrolabe { .. }));
    for _ in 0..HOP_STEPS * if waits { 2 } else { 1 } {
        c.step(SIM_DT);
        let i = pilot.intent(&p, &c, profile, tech, targets);
        events.clear();
        p.step(&i, &c, profile, tech, SIM_DT, &mut events);
        for e in &events {
            c.react(*e, &p.body, play_radius(profile, p.body.y));
        }
        p.haul(&mut c, profile, SIM_DT);
        if let Some(g) = p.ground {
            c.press(g, p.body.theta, p.impact);
            // Overshooting onto a later step of the route is a bonus.
            if targets.contains(&g) || c.platforms[g as usize].route > goal {
                c.widen();
                // Nobody sensible hops onto a brick that is about to go.
                let lasts = c.platforms[g as usize].firm_for(c.time) > FOOTING;
                let good = lasts && safe_to_stand(&p, &c, profile);
                return good.then_some((p, c));
            }
            // Touching down on the way up is fine; losing ground is not.
            if p.body.y < start_y - 2.0 && Some(g) != from {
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
    // Where each hop so far began. Arriving on a timed ledge at a bad moment
    // is not a dead end: a player drops back and tries again, and so does this.
    let mut past: Vec<(usize, Player, Course)> = Vec::new();
    let (mut worst, mut setbacks) = (0, 0);
    while let Some(targets) = route.get(i) {
        // From a terrace, start beneath the first ledge like a player would.
        if let Some(g) = player.ground
            && course.platforms[g as usize].terrace
        {
            let first = &course.platforms[targets[0] as usize];
            // Stone has to be approached from beside it.
            let r = play_radius(&stage.profile, player.body.y);
            let aside = if first.solid {
                1.6 / r + first.home.half_theta
            } else {
                0.0
            };
            player.body.theta = first.home.theta - aside;
        }
        let found = find_plan(
            &player,
            &course,
            &stage.profile,
            tech,
            targets,
            &mut rng,
            setbacks > 0,
        )
        .and_then(|plan| simulate(plan, &player, &course, &stage.profile, tech, targets));
        let Some(after) = found else {
            setbacks += 1;
            if i > worst {
                (worst, setbacks) = (i, 1);
            }
            // One hop back, then two if that keeps failing.
            let back = 1 + setbacks / 3;
            if setbacks > SETBACKS || past.len() < back {
                return Err(worst);
            }
            past.truncate(past.len() - back + 1);
            if let Some(p) = past.pop() {
                (i, player, course) = p;
            }
            continue;
        };
        past.push((i, player, course));
        if past.len() > 4 {
            past.remove(0);
        }
        (player, course) = after;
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

/// Fight a Warden the way it asks to be fought: get round to its heart, and
/// jump whatever comes round the ring.
fn duel(w: &World, k: &Warden) -> Intent {
    let r = play_radius(&w.stage.profile, k.y);
    let p = &w.player;
    let mut i = Intent {
        jump_held: p.body.vy > 0.0,
        ..Default::default()
    };
    let heart = w.arc_to(k.heart());
    if heart.abs() > 1.3 {
        i.x = heart.signum();
    } else {
        i.x = heart.signum() * 0.32;
        i.attack_pressed = w.fight.swing.is_none_or(|s| s.progress() > 0.7);
    }
    // Get out from under anything that is about to land.
    let falling = k.drops.iter().map(|d| w.arc_to(d.theta));
    let fist = matches!(k.mood, WardenMood::Tell(WardenMove::Slam)).then(|| w.arc_to(k.mark));
    let vent = k.vent.map(|v| w.arc_to(v.0) * 0.75);
    let over = falling.chain(fist).chain(vent).find(|x| x.abs() < 2.4);
    if let Some(x) = over {
        i.x = if x.abs() < 0.3 {
            heart.signum()
        } else {
            -x.signum()
        };
        i.attack_pressed = false;
    }
    // Everything else runs along the floor.
    let bolts = w.shots.iter().filter(|s| {
        let coming = w.arc_to(s.theta) * s.vx < 0.0;
        let ours = s.friendly && s.swept < 4.5;
        coming && !ours && (s.y - p.body.y - 0.9).abs() < 1.4
    });
    let soonest = bolts
        .map(|s| w.arc_to(s.theta).abs() / (s.vx.abs() + p.body.vx.abs()).max(1.0))
        .chain(k.next_jump(p.body.theta, r))
        .fold(f32::MAX, f32::min);
    if p.ground.is_some() && soonest < 0.17 {
        (i.jump_pressed, i.jump_held) = (true, true);
    }
    if let Some((dx, dy, _)) = w.threat()
        && dx.abs() < 2.4
        && dy.abs() < 1.8
    {
        i.attack_pressed = true;
    }
    i.shoot_held = w.fight.ammo >= w.loadout.max_ammo() - 0.05 && heart.abs() > 6.0;
    i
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
        if let Some(k) = w.warden.as_ref().filter(|k| k.stands())
            && w.player.body.y > w.stage.height - 0.1
        {
            return duel(w, k);
        }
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
        let stale = self.timer > 7.0 && p.crypt.is_none();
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
            self.pilot = find_plan(
                p,
                course,
                profile,
                tech,
                &self.targets,
                &mut self.rng,
                false,
            )
            .map(Pilot::new);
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
    use crate::game::pieces::PieceKind;
    use crate::game::platforms::Platform;
    use crate::game::stage::{STAGE_COUNT, expand, gap_between, stage_def, tech_through};
    use crate::game::stage::{StageDef, tower_def, trial};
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
        find_plan(&p, &course, &profile, tech, &[1], &mut Rng::new(1), false).is_some()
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
        check_def(index, &stage_def(index), seeds);
    }

    fn check_def(index: usize, def: &StageDef, seeds: std::ops::Range<u64>) {
        let tech = tech_through(index);
        let mut failed = Vec::new();
        for seed in seeds.clone() {
            let mut stage = expand(index, def, seed);
            if let Err(step) = stage.prove(&tech, &|_| {}) {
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

    macro_rules! towers {
        ($($name:ident: $i:expr;)*) => {$(
            #[test]
            fn $name() { check_def($i, &tower_def($i), 0..12); }
        )*};
    }

    // Their strange rules bind the bot as well.
    towers! {
        tower_1_is_climbable: 0;
        tower_2_is_climbable: 1;
        tower_3_is_climbable: 2;
        tower_4_is_climbable: 3;
        tower_5_is_climbable: 4;
        tower_6_is_climbable: 5;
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

    /// Every set-piece must be climbable, nearly always, with only the moves
    /// owned on the first stratum that uses it.
    fn piece(kind: PieceKind, index: usize) {
        const SEEDS: u64 = 16;
        let tech = tech_through(index);
        let mut failed = Vec::new();
        for seed in 0..SEEDS {
            let mut stage = trial(index, kind, seed);
            if let Err(step) = stage.prove(&tech, &|_| {}) {
                println!("seed {seed} step {step}: {}", describe(&stage, step));
                failed.push((seed, step));
            }
        }
        let n = failed.len();
        assert!(
            n as u64 <= SEEDS / 8,
            "{kind:?}: {n} of {SEEDS}: {failed:?}"
        );
    }

    macro_rules! pieces {
        ($($name:ident: $k:ident $i:expr;)*) => {$(
            #[test]
            fn $name() { piece(PieceKind::$k, $i); }
        )*};
    }

    pieces! {
        piece_bricks: Bricks 0;
        piece_buttress: Buttress 0;
        piece_chute: Chute 0;
        piece_perch: Perch 0;
        piece_cracked: Cracked 0;
        piece_crypt: Crypt 0;
        piece_vista: Vista 0;
        piece_turnkey: Turnkey 0;
        piece_seesaw: Seesaw 1;
        piece_hatch: Hatch 1;
        piece_buckets: Buckets 1;
        piece_plume: Plume 1;
        piece_chains: Chains 2;
        piece_drum: Drum 2;
        piece_wheel: Wheel 2;
        piece_crane: Crane 3;
        piece_window: Window 4;
        piece_pylons: Pylons 4;
        piece_astrolabe: Astrolabe 5;
    }

    /// What a hop relies on, for the forgiveness table.
    fn label(c: &Course, from: &Platform, to: &Platform, r: f32) -> String {
        let y = from.home.y_max;
        let near = |t: f32| (delta_theta(from.home.theta, t) * r).abs() < 14.0;
        let level = |h: f32| (-2.0..9.5).contains(&(h - y));
        let gap = (delta_theta(from.home.theta, to.home.theta).abs()
            - from.home.half_theta
            - to.home.half_theta)
            * r;
        let rise = to.home.y_max - y;
        let has = |f: fn(&PropKind) -> bool| {
            c.props
                .iter()
                .any(|p| f(&p.kind) && near(p.theta) && level(p.y))
        };
        if from.terrace {
            return "from a floor".into();
        }
        if matches!(from.kind, PlatformKind::Tilt { .. }) {
            return "off a seesaw".into();
        }
        if matches!(from.kind, PlatformKind::Hatch { .. }) {
            return "off a hatch".into();
        }
        if from.rise() != 0.0 {
            return if from.slide > 6.0 {
                "off a chute"
            } else {
                "off a buttress"
            }
            .into();
        }
        if gap > 7.0 || rise > 5.9 {
            let far = [
                (
                    has(|k| matches!(k, PropKind::Door { .. })),
                    "through a crypt",
                ),
                (
                    has(|k| matches!(k, PropKind::Window { .. })),
                    "through a window",
                ),
                (has(|k| matches!(k, PropKind::Chain { .. })), "along chains"),
                (has(|k| *k == PropKind::Pylon), "up pylons"),
                (has(|k| matches!(k, PropKind::Plume { .. })), "up steam"),
                (
                    c.anchors
                        .iter()
                        .any(|a| a.sweep != Sweep::Fixed && level(a.y - 2.0)),
                    "on a crane or astrolabe",
                ),
            ];
            if let Some((_, name)) = far.iter().find(|f| f.0) {
                return (*name).into();
            }
        }
        match (to.kind, to.look) {
            (_, l) if l != crate::game::platforms::Look::Plain => format!("onto a {l:?}"),
            (PlatformKind::Static, _) if to.spin != 0.0 => "onto a drum".into(),
            (k, _) => {
                let k = format!("{k:?}");
                format!("onto {}", k.split([' ', '{']).next().unwrap_or(""))
            }
        }
    }

    /// How many careless attempts at each kind of hop succeed. Not a pass or
    /// fail: a way to see which pieces would frustrate a person.
    /// `REVOLVE_STAGE=0..5`.
    #[test]
    #[ignore = "diagnostic"]
    fn forgiveness() {
        const TRIES: u32 = 120;
        let index: usize = std::env::var("REVOLVE_STAGE").map_or(0, |v| v.parse().unwrap());
        let tech = tech_through(index);
        let mut table: std::collections::BTreeMap<String, Vec<f32>> = Default::default();
        for seed in 0..3 {
            let mut s = expand(index, &stage_def(index), seed);
            if s.prove(&tech, &|_| {}).is_err() {
                continue;
            }
            let route = s.course.route();
            let mut rng = Rng::new(seed + 77);
            let (mut p, mut c) = (Player::new(0.0, 0.0), s.course.clone());
            p.ground = route[0].first().copied();
            p.refill(&tech);
            let mut i = 1;
            while let Some(targets) = route.get(i) {
                let from = c.platforms[p.ground.unwrap() as usize].clone();
                let first = &c.platforms[targets[0] as usize];
                let r = play_radius(&s.profile, p.body.y);
                if from.terrace {
                    let aside = if first.solid {
                        1.6 / r + first.home.half_theta
                    } else {
                        0.0
                    };
                    p.body.theta = first.home.theta - aside;
                }
                let name = label(&c, &from, first, r);
                let modes = modes_from(&p, &c, r, &tech);
                let mut landed = Vec::new();
                for a in 0..TRIES {
                    let plan = Plan::random(&mut rng, a, &modes, true);
                    landed.extend(simulate(plan, &p, &c, &s.profile, &tech, targets));
                }
                let share = landed.len() as f32 / TRIES as f32;
                if share < 0.06 {
                    let (dy, w) = (
                        first.home.y_max - from.home.y_max,
                        first.home.half_theta * 2.0 * r,
                    );
                    println!(
                        "{index} HARD seed {seed} step {i} {name}: {:.1}% rise {dy:.1} width {w:.1} {:?} {:?} -> {:?} solid {}",
                        share * 100.0,
                        modes,
                        from.kind,
                        first.kind,
                        first.solid
                    );
                }
                table.entry(name).or_default().push(share * 100.0);
                // Carry on from any success; start the next hop fresh if not.
                if let Some(next) = landed.pop() {
                    (p, c) = next;
                } else {
                    let t = &c.platforms[targets[0] as usize];
                    p.place(t.aabb.theta, t.aabb.y_max);
                    p.refill(&tech);
                    p.ground = Some(targets[0]);
                }
                let at = p.ground.and_then(|g| c.platforms[g as usize].route);
                i = at.map_or(i, |o| o as usize).max(i) + 1;
            }
        }
        for (name, mut v) in table {
            v.sort_by(f32::total_cmp);
            let mid = v[v.len() / 2];
            println!(
                "{index} {name:24} n {:3}  worst {:5.1}%  median {mid:5.1}%",
                v.len(),
                v[0]
            );
        }
    }

    /// Prints what stands around a hop: `REVOLVE_HOP=stage,seed,step`.
    #[test]
    #[ignore = "diagnostic"]
    fn look_at_hop() {
        let var = std::env::var("REVOLVE_HOP").expect("set REVOLVE_HOP=stage,seed,step");
        let v: Vec<u64> = var.split(',').map(|x| x.parse().unwrap()).collect();
        let (index, step) = (v[0] as usize, v[2] as usize);
        let mut s = expand(index, &stage_def(index), v[1]);
        println!("{:?}", s.prove(&tech_through(index), &|_| {}));
        let route = s.course.route();
        let from = s.course.platforms[route[step - 1][0] as usize].home;
        let r = play_radius(&s.profile, from.y_max);
        let at = |t: f32| delta_theta(from.theta, t) * r;
        for (i, p) in s.course.platforms.iter().enumerate() {
            let (x, y) = (at(p.home.theta), p.home.y_max - from.y_max);
            if x.abs() < 12.0 && (-4.0..9.0).contains(&y) {
                let half = p.home.half_theta * r;
                println!(
                    "{i:3} route {:?} x {:.1}..{:.1} y {y:.1} solid {} {:?}",
                    p.route,
                    x - half,
                    x + half,
                    p.solid,
                    p.kind
                );
            }
        }
        for p in &s.course.props {
            println!(
                "prop x {:.1} y {:.1} {:?}",
                at(p.theta),
                p.y - from.y_max,
                p.kind
            );
        }
        for h in &s.course.hazards {
            let y = h.aabb.y_min - from.y_max;
            if y.abs() < 6.0 {
                println!("hazard x {:.1} y {y:.1} {:?}", at(h.aabb.theta), h.kind);
            }
        }
    }

    #[test]
    fn covers_every_stage() {
        assert_eq!(STAGE_COUNT, 6, "add a climbable test for new strata");
    }
}
