//! Learn-by-doing prompts. Each move is taught the moment it matters, with the
//! real button for the device in hand, and the prompt stays until the player
//! has actually done it. Learned moves are saved and never nag again.

use crate::engine::input::Action;
use crate::engine::ui::{Align, FontId, Rect, UiBatch};
use crate::game::physics::play_radius;
use crate::game::platforms::PlatformKind;
use crate::game::player::{MoveEvent, Tech, TechSet};
use crate::game::props::{PropKind, Struck};
use crate::game::world::{Event, EventKind, World};
use crate::math::cylindrical::delta_theta;
use crate::ui::{GOLD, INK, PALE_GOLD, PLATE_LOW, PLATE_TOP, TEXT};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lesson {
    Jump,
    Grates,
    Strike,
    WallJump,
    DoubleJump,
    HeavySlam,
    Dash,
    Grapple,
    EightWayDash,
    DoubleDash,
    // Taught wherever the architecture first calls for them.
    Chute,
    Seesaw,
    Bell,
    Chains,
    Window,
    Pylons,
    Turn,
    Heart,
}

/// Lessons that belong to a place rather than a stratum.
const SITES: [Lesson; 8] = [
    Lesson::Heart,
    Lesson::Turn,
    Lesson::Chute,
    Lesson::Seesaw,
    Lesson::Bell,
    Lesson::Chains,
    Lesson::Window,
    Lesson::Pylons,
];

/// A piece of a prompt: a key cap or some words.
#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    Key(Action),
    Text(&'static str),
}

impl Lesson {
    /// What stratum `index` should teach, in order.
    fn for_stratum(index: usize, unlocks: &[Tech]) -> Vec<Lesson> {
        let mut out = SITES.to_vec();
        if index == 0 {
            out.extend([
                Lesson::Jump,
                Lesson::Grates,
                Lesson::Strike,
                Lesson::WallJump,
            ]);
        }
        out.extend(unlocks.iter().filter_map(|t| match t {
            Tech::DoubleJump => Some(Lesson::DoubleJump),
            Tech::HeavySlam => Some(Lesson::HeavySlam),
            Tech::Dash => Some(Lesson::Dash),
            Tech::Grapple => Some(Lesson::Grapple),
            Tech::EightWayDash => Some(Lesson::EightWayDash),
            Tech::DoubleDash => Some(Lesson::DoubleDash),
            Tech::DashReset => None,
        }));
        out
    }

    pub fn tokens(self) -> Vec<Token> {
        use Token::*;
        match self {
            Lesson::Jump => vec![Key(Action::Jump), Text("Jump - hold it to go higher")],
            Lesson::Grates => vec![Text("Jump up through any ledge with glowing arrows")],
            Lesson::Strike => vec![Key(Action::Attack), Text("Strike")],
            Lesson::WallJump => vec![
                Text("Leap at the wall, then"),
                Key(Action::Jump),
                Text("again to kick off it"),
            ],
            Lesson::DoubleJump => vec![
                Key(Action::Jump),
                Text("then"),
                Key(Action::Jump),
                Text("again in mid-air to double jump"),
            ],
            Lesson::HeavySlam => vec![
                Text("In mid-air, press"),
                Key(Action::Down),
                Text("to slam"),
            ],
            Lesson::Dash => vec![
                Key(Action::Dash),
                Text("Dash across gaps and through attacks"),
            ],
            Lesson::Grapple => vec![
                Text("Hold"),
                Key(Action::Grapple),
                Text("near a glowing pylon, let go to fly"),
            ],
            Lesson::EightWayDash => vec![
                Text("Hold"),
                Key(Action::Up),
                Text("and"),
                Key(Action::Dash),
                Text("to dash upward"),
            ],
            Lesson::DoubleDash => vec![
                Key(Action::Dash),
                Key(Action::Dash),
                Text("Dash twice before landing"),
            ],
            Lesson::Chute => vec![
                Text("Race down the slope, then"),
                Key(Action::Jump),
                Text("at the very end"),
            ],
            Lesson::Seesaw => vec![
                Key(Action::Jump),
                Text("Jump high, land on a lit end and be thrown"),
            ],
            Lesson::Bell => vec![
                Key(Action::Attack),
                Text("Strike the bell: its ring stills machinery"),
            ],
            Lesson::Chains => vec![
                Key(Action::Jump),
                Text("Kick off a hanging chain in mid-air"),
            ],
            Lesson::Heart => vec![Text(
                "Its heart beats on the far side of the tower. Go round, or shoot round",
            )],
            Lesson::Turn => vec![
                Text("Stand still and hold"),
                Key(Action::TurnLeft),
                Text("or"),
                Key(Action::TurnRight),
                Text("the way the golden arrows run"),
            ],
            Lesson::Window => vec![Key(Action::Dash), Text("Dash into the glowing glass")],
            Lesson::Pylons => vec![
                Key(Action::Dash),
                Text("Dash through a pylon to dash again"),
            ],
        }
    }

    /// Moves you cannot finish the stratum without are taught until done;
    /// the rest give up after a while.
    fn patience(self) -> f32 {
        match self {
            Lesson::Strike | Lesson::HeavySlam | Lesson::DoubleDash => 14.0,
            Lesson::Grates => 7.0,
            Lesson::Turn => f32::INFINITY,
            l if SITES.contains(&l) => 14.0,
            _ => f32::INFINITY,
        }
    }

    /// Is now a good time to show it?
    fn fits(self, w: &World) -> bool {
        let body = &w.player.body;
        let r = play_radius(&w.stage.profile, body.y);
        let across = |theta: f32| (delta_theta(body.theta, theta) * r).abs();
        let course = &w.stage.course;
        let prop = |reach: f32, want: fn(&PropKind) -> bool| {
            course.props.iter().any(|p| {
                want(&p.kind) && across(p.theta) < reach && (-4.0..9.0).contains(&(p.y - body.y))
            })
        };
        match self {
            Lesson::Chute => w.player.ground.is_some_and(|g| {
                let p = &course.platforms[g as usize];
                p.rise() != 0.0 && p.slide > 6.0
            }),
            Lesson::Seesaw => course.platforms.iter().any(|p| {
                matches!(p.kind, PlatformKind::Tilt { sprung: true, .. })
                    && across(p.home.theta) < 6.0
                    && (-3.0..2.5).contains(&(p.home.y_max - body.y))
            }),
            Lesson::Heart => w.warden.as_ref().is_some_and(|k| k.is_awake()),
            Lesson::Turn => prop(8.0, |k| matches!(k, PropKind::Keyway { .. })),
            Lesson::Bell => prop(4.5, |k| matches!(k, PropKind::Bell { .. })),
            Lesson::Chains => prop(7.0, |k| matches!(k, PropKind::Chain { .. })),
            Lesson::Window => {
                w.tech.has(Tech::Dash) && prop(5.0, |k| matches!(k, PropKind::Window { .. }))
            }
            Lesson::Pylons => {
                w.tech.has(Tech::EightWayDash) && prop(6.0, |k| *k == PropKind::Pylon)
            }
            Lesson::Grates => w.stage.course.platforms.iter().any(|p| {
                let up = p.aabb.y_max - body.y;
                !p.solid && (0.5..5.5).contains(&up) && across(p.aabb.theta) < 6.0
            }),
            Lesson::Strike => w
                .enemies
                .iter()
                .any(|e| across(e.body.theta) < 9.0 && (e.body.y - body.y).abs() < 4.0),
            Lesson::WallJump => w.stage.course.platforms.iter().any(|p| {
                p.is_wall() && across(p.aabb.theta) < 5.0 && {
                    let up = p.aabb.y_min - body.y;
                    (-8.0..4.0).contains(&up)
                }
            }),
            Lesson::Grapple => w
                .stage
                .course
                .anchors
                .iter()
                .any(|a| across(a.theta) < 13.0 && (-1.0..12.0).contains(&(a.y - body.y))),
            _ => true,
        }
    }

    fn done_by(self, m: MoveEvent, w: &World) -> bool {
        match self {
            Lesson::Jump => m == MoveEvent::Jump,
            Lesson::WallJump => matches!(m, MoveEvent::WallJump(_)),
            Lesson::DoubleJump => m == MoveEvent::DoubleJump,
            Lesson::HeavySlam => m == MoveEvent::SlamStart,
            Lesson::Dash => m == MoveEvent::Dash,
            Lesson::Grapple => m == MoveEvent::GrappleRelease,
            Lesson::EightWayDash => m == MoveEvent::Dash && w.player.dash_is_vertical(),
            Lesson::Seesaw => matches!(m, MoveEvent::Thrown(_)),
            Lesson::Chains => matches!(m, MoveEvent::ChainJump(_)),
            Lesson::Window => matches!(m, MoveEvent::Warp(_)),
            Lesson::Pylons => matches!(m, MoveEvent::PylonDash(_)),
            // The second of two charges has just gone.
            Lesson::DoubleDash => m == MoveEvent::Dash && w.player.dash_charges == 0,
            Lesson::Grates
            | Lesson::Strike
            | Lesson::Chute
            | Lesson::Bell
            | Lesson::Turn
            | Lesson::Heart => false,
        }
    }
}

/// Runs the lessons of one climb.
#[derive(Debug, Default)]
pub struct Tutor {
    queue: Vec<Lesson>,
    current: Option<Lesson>,
    /// Seconds the current prompt has been visible.
    shown: f32,
    alpha: f32,
    /// Lets a finished prompt linger for a beat, as a small reward.
    praise: f32,
    wait: f32,
}

impl Tutor {
    pub fn new(index: usize, unlocks: &[Tech], learned: &[Lesson]) -> Self {
        let mut queue = Lesson::for_stratum(index, unlocks);
        queue.retain(|l| !learned.contains(l));
        Self {
            queue,
            wait: 0.9,
            ..Default::default()
        }
    }

    /// Advance; returns lessons the player has just demonstrated.
    pub fn update(&mut self, w: &World, events: &[Event], dt: f32) -> Vec<Lesson> {
        let mut done = Vec::new();
        for e in events {
            // Doing any pending move early counts, prompt or not.
            self.queue.retain(|l| {
                let did = match e.kind {
                    EventKind::Move(m) => l.done_by(m, w),
                    EventKind::Swing(_) => *l == Lesson::Strike,
                    // A nudge is not enough: the ledge has to have come round.
                    EventKind::Grind => {
                        *l == Lesson::Turn && w.player.torque < w.player.max_torque * 0.75
                    }
                    EventKind::Struck(Struck::Bell) => *l == Lesson::Bell,
                    _ => false,
                };
                if did {
                    done.push(*l);
                }
                !did
            });
        }
        if let Some(c) = self.current
            && done.contains(&c)
            && self.praise == 0.0
        {
            self.praise = 0.8;
        }
        if self.praise > 0.0 {
            self.praise -= dt;
            if self.praise <= 0.0 {
                (self.praise, self.current, self.wait) = (0.0, None, 0.7);
            }
        }
        self.wait = (self.wait - dt).max(0.0);

        match self.current {
            None if self.wait == 0.0 => {
                self.current = self.queue.iter().copied().find(|l| l.fits(w));
                self.shown = 0.0;
            }
            // Something here and now beats a standing reminder.
            Some(c)
                if self.praise == 0.0
                    && !SITES.contains(&c)
                    && self.queue.iter().any(|l| SITES.contains(l) && l.fits(w)) =>
            {
                (self.current, self.wait) = (None, 0.25);
            }
            Some(c) if self.praise == 0.0 => {
                self.shown += dt;
                if self.shown > c.patience() {
                    // Seen for long enough: don't bring it up again.
                    self.queue.retain(|l| *l != c);
                    done.push(c);
                    (self.current, self.wait) = (None, 0.7);
                } else if !c.fits(w) {
                    (self.current, self.wait) = (None, 0.4);
                }
            }
            _ => {}
        }
        let target = if self.current.is_some() { 1.0 } else { 0.0 };
        self.alpha = crate::math::approach(self.alpha, target, dt * 5.0);
        done
    }

    #[cfg(test)]
    pub fn current(&self) -> Option<Lesson> {
        self.current
    }

    /// `label` names an action's control on the device in use.
    pub fn draw(&self, ui: &mut UiBatch, label: &KeyCap) {
        let Some(l) = self.current else { return };
        let done = self.praise > 0.0;
        strip(ui, &l.tokens(), label, 806.0, self.alpha, done);
    }
}

/// A move's name and how to do it.
pub type Move = (&'static str, Vec<Token>);
/// Names an action's control on the device in use.
pub type KeyCap<'a> = dyn Fn(Action) -> String + 'a;

/// Moves the player owns, for the pause screen.
pub fn moves(tech: &TechSet) -> Vec<Move> {
    use Token::*;
    let mut out = vec![
        ("Jump", vec![Key(Action::Jump)]),
        ("Strike", vec![Key(Action::Attack)]),
        ("Strike upward", vec![Key(Action::Up), Key(Action::Attack)]),
        ("Fire relic", vec![Key(Action::Shoot)]),
        (
            "Drop through grate",
            vec![Key(Action::Down), Key(Action::Jump)],
        ),
        ("Wall jump", vec![Text("at a wall"), Key(Action::Jump)]),
        ("Use doors, shrines", vec![Key(Action::Interact)]),
        (
            "Turn the tower",
            vec![Key(Action::TurnLeft), Key(Action::TurnRight)],
        ),
    ];
    let mut add = |t: Tech, name, tokens| {
        if tech.has(t) {
            out.push((name, tokens));
        }
    };
    let j = || Key(Action::Jump);
    let d = || Key(Action::Dash);
    add(Tech::DoubleJump, "Double jump", vec![j(), j()]);
    add(Tech::HeavySlam, "Slam (in air)", vec![Key(Action::Down)]);
    add(Tech::Dash, "Dash", vec![d()]);
    add(Tech::EightWayDash, "Dash any way", vec![Text("aim"), d()]);
    add(Tech::DoubleDash, "Double dash", vec![d(), d()]);
    add(
        Tech::Grapple,
        "Grapple",
        vec![Text("hold"), Key(Action::Grapple)],
    );
    out
}

const KEY_SIZE: f32 = 28.0;
const TEXT_SIZE: f32 = 30.0;
const GAP: f32 = 13.0;

fn width_of(ui: &mut UiBatch, t: &Token, label: &KeyCap, k: f32) -> f32 {
    match t {
        Token::Key(a) => {
            (ui.measure(FontId::Body, KEY_SIZE * k, 0.0, &label(*a)) + 28.0 * k).max(44.0 * k)
        }
        Token::Text(s) => ui.measure(FontId::Body, TEXT_SIZE * k, 0.5, s),
    }
}

/// Draw tokens from `x`, returning the width used. `y` is the text baseline.
pub fn tokens(
    ui: &mut UiBatch,
    list: &[Token],
    label: &KeyCap,
    (x, y): (f32, f32),
    k: f32,
    alpha: f32,
) -> f32 {
    let mut at = x;
    for t in list {
        let w = width_of(ui, t, label, k);
        match t {
            Token::Key(a) => {
                let r = Rect::new(at, y - 30.0 * k, w, 42.0 * k);
                let (top, low) = (PLATE_TOP.alpha(alpha), PLATE_LOW.alpha(alpha));
                ui.panel(r, top, low, GOLD.alpha(alpha), 2.0, 9.0 * k);
                let (cx, c) = (at + w * 0.5, PALE_GOLD.alpha(alpha));
                let name = label(*a);
                ui.text(
                    FontId::Body,
                    KEY_SIZE * k,
                    0.0,
                    cx,
                    y,
                    Align::Center,
                    c,
                    &name,
                );
            }
            Token::Text(s) => {
                let c = TEXT.alpha(alpha);
                ui.text_shadow(FontId::Body, TEXT_SIZE * k, 0.5, at, y, Align::Left, c, s);
            }
        }
        at += w + GAP * k;
    }
    at - x - GAP * k
}

pub fn measure(ui: &mut UiBatch, list: &[Token], label: &KeyCap, k: f32) -> f32 {
    let widths: f32 = list.iter().map(|t| width_of(ui, t, label, k)).sum();
    widths + GAP * k * (list.len() as f32 - 1.0)
}

/// Centred prompt strip.
pub fn strip(ui: &mut UiBatch, list: &[Token], label: &KeyCap, y: f32, alpha: f32, done: bool) {
    let w = measure(ui, list, label, 1.0);
    let x = ui.width * 0.5 - w * 0.5;
    let r = Rect::new(x - 34.0, y - 48.0, w + 68.0, 78.0);
    ui.glow(
        Rect::new(r.x - 60.0, r.y - 40.0, r.w + 120.0, r.h + 80.0),
        INK.alpha(0.8 * alpha),
    );
    let edge = if done { PALE_GOLD } else { GOLD.alpha(0.45) };
    let fill = if done {
        GOLD.alpha(0.35)
    } else {
        INK.alpha(0.72)
    };
    ui.panel(
        r,
        fill.alpha(alpha),
        INK.alpha(0.78 * alpha),
        edge.alpha(alpha),
        1.6,
        14.0,
    );
    tokens(ui, list, label, (x, y), 1.0, alpha);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::loadout::Loadout;
    use crate::game::stage::{STAGE_COUNT, expand, stage_def, tech_through};

    fn world(i: usize) -> World {
        World::new(
            expand(i, &stage_def(i), 0),
            tech_through(i),
            Loadout::default(),
        )
    }

    fn did(m: MoveEvent) -> Event {
        Event {
            kind: EventKind::Move(m),
            theta: 0.0,
            y: 0.0,
        }
    }

    fn run(t: &mut Tutor, w: &World, secs: f32) {
        for _ in 0..(secs * 60.0) as u32 {
            t.update(w, &[], 1.0 / 60.0);
        }
    }

    #[test]
    fn double_jump_prompt_waits_until_it_is_actually_done() {
        let w = world(1);
        let mut t = Tutor::new(1, &w.stage.def.unlocks, &[]);
        run(&mut t, &w, 2.0);
        assert_eq!(t.current(), Some(Lesson::DoubleJump));
        // Single jumps do not satisfy it, however long it takes.
        for _ in 0..20 {
            t.update(&w, &[did(MoveEvent::Jump)], 1.0 / 60.0);
            run(&mut t, &w, 3.0);
        }
        assert_eq!(t.current(), Some(Lesson::DoubleJump));
        let done = t.update(&w, &[did(MoveEvent::DoubleJump)], 1.0 / 60.0);
        assert_eq!(done, [Lesson::DoubleJump]);
        run(&mut t, &w, 2.0);
        assert_eq!(t.current(), Some(Lesson::HeavySlam), "then the next lesson");
    }

    #[test]
    fn learned_moves_are_not_taught_again() {
        let w = world(1);
        let known = [Lesson::DoubleJump, Lesson::HeavySlam];
        let mut t = Tutor::new(1, &w.stage.def.unlocks, &known);
        run(&mut t, &w, 5.0);
        assert_eq!(t.current(), None);
    }

    #[test]
    fn every_movement_unlock_is_taught_by_the_stratum_that_grants_it() {
        for i in 0..STAGE_COUNT {
            let def = stage_def(i);
            let lessons = Lesson::for_stratum(i, &def.unlocks);
            let active = def.unlocks.iter().filter(|t| **t != Tech::DashReset);
            assert!(lessons.len() >= active.count(), "{}", def.name);
        }
    }

    #[test]
    fn the_place_you_are_in_interrupts_a_standing_reminder() {
        let mut w = world(2);
        let mut t = Tutor::new(2, &w.stage.def.unlocks, &[]);
        run(&mut t, &w, 2.0);
        assert_eq!(t.current(), Some(Lesson::Dash));
        let bell = w
            .stage
            .course
            .props
            .iter()
            .find(|p| matches!(p.kind, PropKind::Bell { .. }))
            .expect("the Belfry opens with a bell");
        let (theta, y) = (bell.theta, bell.y - 3.0);
        w.player.place(theta, y);
        run(&mut t, &w, 1.0);
        assert_eq!(t.current(), Some(Lesson::Bell));
        let rung = Event {
            kind: EventKind::Struck(Struck::Bell),
            theta,
            y,
        };
        assert_eq!(t.update(&w, &[rung], 1.0 / 60.0), [Lesson::Bell]);
        run(&mut t, &w, 2.5);
        assert_eq!(t.current(), Some(Lesson::Dash), "and then back to it");
    }

    #[test]
    fn optional_prompts_give_up_and_required_ones_do_not() {
        let w = world(1);
        let mut t = Tutor::new(1, &[Tech::HeavySlam], &[]);
        run(&mut t, &w, 40.0);
        assert_eq!(t.current(), None);
        let mut t = Tutor::new(2, &[Tech::Dash], &[]);
        run(&mut t, &w, 120.0);
        assert_eq!(t.current(), Some(Lesson::Dash));
    }
}
