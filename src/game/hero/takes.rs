//! Rehearsals: scripted bits of real play, to check how the hunter moves and
//! to look at it one frame at a time.

use crate::engine::pixel::P;
use crate::engine::timestep::SIM_DT;
use crate::game::hero::body::{Body, FORE, GUARD, Joints, SHIN, THIGH, UPPER, unwind};
use crate::game::hero::{CYCLES_PER_METRE, PIXEL, clips};
use crate::game::loadout::{Blade, Loadout};
use crate::game::physics::play_radius;
use crate::game::platforms::{Anchor, Platform, PlatformKind};
use crate::game::player::{Intent, RUN_SPEED};
use crate::game::scene::Scene;
use crate::game::stage::{expand, stage_def, tech_through};
use crate::game::stage_view;
use crate::game::world::World;
use crate::math::cylindrical::{CylAabb, delta_theta};
use std::f32::consts::PI;

/// Where every take begins, on the bare floor at the foot of a tower.
const MARK: f32 = 3.0;

/// Name, seconds, and what happens at each step.
type Take = (&'static str, f32, fn(u32, &mut World) -> Intent);

fn on(n: u32, secs: f32) -> bool {
    n == (secs / SIM_DT).round() as u32
}

fn within(n: u32, from: f32, to: f32) -> bool {
    (from..to).contains(&(n as f32 * SIM_DT))
}

fn go(x: f32) -> Intent {
    Intent {
        x,
        ..Default::default()
    }
}

fn cut(x: f32, y: f32, press: bool) -> Intent {
    Intent {
        x,
        y,
        attack_pressed: press,
        ..Default::default()
    }
}

fn hop(x: f32, n: u32, at: f32) -> Intent {
    Intent {
        x,
        jump_pressed: on(n, at),
        jump_held: within(n, at, at + 0.5),
        ..Default::default()
    }
}

/// A bearing this many metres along from the mark.
fn beside(w: &World, metres: f32) -> f32 {
    MARK + metres / play_radius(&w.stage.profile, 0.0)
}

fn takes() -> Vec<Take> {
    vec![
        ("idle", 1.6, |_, _| go(0.0)),
        ("run", 0.80, |_, _| go(1.0)),
        ("stop", 0.95, |n, _| {
            go(if within(n, 0.0, 0.42) { 1.0 } else { 0.0 })
        }),
        ("turn", 0.90, |n, _| {
            go(if within(n, 0.0, 0.42) { 1.0 } else { -1.0 })
        }),
        ("about", 0.40, |n, _| {
            go(if within(n, 0.1, 0.13) { -1.0 } else { 0.0 })
        }),
        ("walk", 1.50, |_, _| go(0.35)),
        ("jump", 1.10, |n, _| hop(0.0, n, 0.1)),
        // Cut short, then landed on the run.
        ("skip", 1.00, |n, _| Intent {
            jump_held: within(n, 0.1, 0.16) || within(n, 0.6, 0.63),
            jump_pressed: on(n, 0.1) || on(n, 0.6),
            ..go(if n > 30 { 1.0 } else { 0.0 })
        }),
        ("leap", 1.20, |n, _| hop(1.0, n, 0.2)),
        ("double", 1.45, |n, _| Intent {
            jump_pressed: on(n, 0.1) || on(n, 0.45),
            jump_held: true,
            ..go(0.3)
        }),
        ("dash", 0.60, |n, _| Intent {
            dash_pressed: on(n, 0.1),
            ..go(0.0)
        }),
        ("air_dash", 0.80, |n, _| Intent {
            dash_pressed: on(n, 0.4),
            y: if within(n, 0.35, 0.5) { 1.0 } else { 0.0 },
            ..hop(1.0, n, 0.1)
        }),
        ("slam", 1.30, |n, _| Intent {
            y: if within(n, 0.4, 0.5) { -1.0 } else { 0.0 },
            ..hop(0.0, n, 0.1)
        }),
        ("rise", 0.75, |n, _| cut(0.0, 0.0, on(n, 0.1))),
        ("combo", 1.20, |n, _| {
            cut(0.0, 0.0, on(n, 0.1) || on(n, 0.25) || on(n, 0.42))
        }),
        ("slow_combo", 1.60, |n, _| {
            cut(0.0, 0.0, on(n, 0.1) || on(n, 0.55) || on(n, 1.0))
        }),
        // Off again before he is back on guard.
        ("cut_and_run", 0.80, |n, _| {
            cut(if n > 54 { 1.0 } else { 0.0 }, 0.0, on(n, 0.1))
        }),
        ("cut_and_jump", 0.80, |n, _| Intent {
            attack_pressed: on(n, 0.1),
            ..hop(0.0, n, 0.42)
        }),
        ("cut_and_dash", 0.70, |n, _| Intent {
            dash_pressed: on(n, 0.42),
            ..cut(0.0, 0.0, on(n, 0.1))
        }),
        ("up_cut", 0.75, |n, _| cut(0.0, 1.0, on(n, 0.1))),
        ("run_cut", 0.90, |n, _| {
            cut(1.0, 0.0, on(n, 0.2) || on(n, 0.36) || on(n, 0.53))
        }),
        ("air_cut", 0.90, |n, _| Intent {
            attack_pressed: on(n, 0.25) || on(n, 0.42),
            ..hop(0.6, n, 0.1)
        }),
        ("down_cut", 0.90, |n, w| {
            // Pressed down in the air this would be a slam, if he knew how.
            w.tech = tech_through(0);
            Intent {
                attack_pressed: on(n, 0.4),
                y: if within(n, 0.35, 0.5) { -1.0 } else { 0.0 },
                ..hop(0.0, n, 0.1)
            }
        }),
        ("shoot", 0.90, |n, _| Intent {
            shoot_held: within(n, 0.1, 0.45),
            ..go(0.0)
        }),
        ("run_shoot", 0.70, |n, _| Intent {
            shoot_held: within(n, 0.1, 0.45),
            ..go(1.0)
        }),
        ("hurt", 1.00, |n, w| {
            if on(n, 0.1) {
                w.player.launch(-7.5, 8.5, 0.34);
            }
            go(0.0)
        }),
        ("wall", 1.30, |n, w| {
            if n == 0 {
                let r = play_radius(&w.stage.profile, 0.0);
                let (from, to) = (beside(w, 1.6), beside(w, 3.0));
                let at = CylAabb::new((from + to) * 0.5, 0.7 / r, 0.0, 12.0);
                let mut wall = Platform::new(PlatformKind::Wall, at);
                wall.solid = true;
                w.stage.course.platforms.push(wall);
            }
            Intent {
                jump_pressed: on(n, 0.1) || on(n, 0.95),
                ..hop(1.0, n, 0.1)
            }
        }),
        ("grapple", 1.60, |n, w| {
            if n == 0 {
                let theta = beside(w, 4.0);
                w.stage.course.anchors.push(Anchor::fixed(theta, 7.0));
            }
            Intent {
                grapple_held: within(n, 0.35, 1.3),
                ..hop(1.0, n, 0.1)
            }
        }),
    ]
}

/// The hunter on the mark, having stood about for a while.
fn on_set(blade: Blade) -> (World, Scene) {
    let stage = expand(1, &stage_def(1), 0);
    let (_, view) = stage_view::build(&stage);
    let loadout = Loadout {
        blade,
        ..Default::default()
    };
    let mut w = World::new(stage, tech_through(5), loadout);
    w.stage.def.rising.delay = 1e9;
    w.enemies.clear();
    w.player.place(MARK, 0.0);
    w.player.refill(&w.tech);
    let mut s = Scene::new(view, &w.stage, MARK, 0.0);
    for _ in 0..90 {
        w.step(&Intent::default(), SIM_DT);
        s.update(&w, &[], 1.0, SIM_DT);
    }
    w.events.clear();
    (w, s)
}

/// Where the hunter is, in sprite pixels from the mark.
fn place(w: &World) -> P {
    let b = &w.player.body;
    let r = play_radius(&w.stage.profile, b.y);
    (delta_theta(MARK, b.theta) * r / PIXEL, b.y / PIXEL)
}

/// Every joint that is worth watching, by name and in the order of `points`.
const NAMES: [&str; 11] = [
    "hip",
    "neck",
    "knee",
    "ankle",
    "ball",
    "far knee",
    "far ankle",
    "far ball",
    "elbow",
    "hand",
    "far hand",
];

fn points(b: &Body, j: &Joints) -> [P; 11] {
    [
        b.hip,
        b.torso(13.5, 0.0),
        j.near[1],
        j.near[2],
        j.near[3],
        j.far[1],
        j.far[2],
        j.far[3],
        j.sword[1],
        j.sword[2],
        j.off[2],
    ]
}

fn apart(a: P, b: P) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

#[test]
fn bones_keep_their_length_and_no_joint_jumps() {
    for (name, secs, script) in takes() {
        let (mut w, mut s) = on_set(Blade::default());
        let mut last: Option<([P; 11], f32)> = None;
        for n in 0..(secs / SIM_DT) as u32 {
            let i = script(n, &mut w);
            w.step(&i, SIM_DT);
            w.events.clear();
            s.update(&w, &[], 1.0, SIM_DT);
            let b = s.drawn.body;
            let j = b.joints();
            for (bone, long) in [
                ((j.near[0], j.near[1]), THIGH),
                ((j.far[0], j.far[1]), THIGH),
                ((j.near[1], j.near[2]), SHIN),
                ((j.far[1], j.far[2]), SHIN),
                ((j.sword[0], j.sword[1]), UPPER),
                ((j.off[0], j.off[1]), UPPER),
                ((j.sword[1], j.sword[2]), FORE),
                ((j.off[1], j.off[2]), FORE),
            ] {
                let l = apart(bone.0, bone.1);
                assert!((l - long).abs() < 0.02, "{name} {n}: bone of {l}");
            }
            // Turning round swaps the legs over, which is not a jump.
            let now = points(&b, &j);
            let facing = w.player.facing;
            if let Some((was, _)) = last.filter(|l| l.1 == facing) {
                let cutting = w.fight.swing.is_some();
                for (k, joint) in NAMES.iter().enumerate() {
                    let d = apart(was[k], now[k]);
                    let most = match k {
                        0 | 1 => 5.5,
                        // Two steps of a strike take the hand right across.
                        8..=10 if cutting => 24.0,
                        _ => 7.8,
                    };
                    assert!(d < most, "{name}, step {n}: {joint} jumped {d:.1} px");
                }
            }
            last = Some((now, facing));
        }
    }
}

#[test]
fn a_planted_foot_stays_where_it_was_put() {
    let (mut w, mut s) = on_set(Blade::default());
    // Speed up, and get clear of the start.
    for _ in 0..60 {
        w.step(&go(1.0), SIM_DT);
        s.update(&w, &[], 1.0, SIM_DT);
    }
    assert!((w.player.body.vx - RUN_SPEED).abs() < 0.1);
    let mut planted = [None::<f32>; 2];
    let (mut worst, mut steps) = (0.0f32, 0);
    for _ in 0..240 {
        w.step(&go(1.0), SIM_DT);
        s.update(&w, &[], 1.0, SIM_DT);
        let j = s.drawn.body.joints();
        let phase = w.player.run_phase;
        for (foot, (ball, lag)) in [(j.near[3], 0.0), (j.far[3], 0.5)].into_iter().enumerate() {
            let down = (phase + lag).rem_euclid(1.0) < clips::STANCE;
            let at = place(&w).0 + ball.0;
            match planted[foot] {
                Some(was) if down => worst = worst.max((at - was).abs()),
                None if down => {
                    planted[foot] = Some(at);
                    steps += 1;
                }
                _ => planted[foot] = None,
            }
        }
    }
    assert!(steps > 8, "only {steps} footfalls");
    assert!(worst < 0.7, "a foot slid {worst:.2} px");
}

#[test]
fn strides_match_the_ground_that_is_covered() {
    let (mut w, _) = on_set(Blade::default());
    let from = (place(&w).0, w.player.run_phase);
    for _ in 0..120 {
        w.step(&go(1.0), SIM_DT);
    }
    let run = (place(&w).0 - from.0) * PIXEL * CYCLES_PER_METRE;
    let turned = w.player.run_phase - from.1;
    assert!((run - turned).abs() < 0.05, "{run} strides, {turned} drawn");
}

/// The edge has to go through whatever it is aimed at while it can hurt, and
/// early, because that is when the world stops for the impact.
#[test]
fn every_cut_crosses_its_target_as_the_blow_lands() {
    for blade in [
        Blade::HunterSword,
        Blade::HalberdSaw,
        Blade::PneumaticRapier,
        Blade::ThermalGreatsword,
    ] {
        for wanted in 0..5 {
            let (mut w, mut s) = on_set(blade);
            if wanted == 4 {
                w.tech = tech_through(0);
                for n in 0..30 {
                    w.step(&hop(0.0, n, 0.0), SIM_DT);
                    s.update(&w, &[], 1.0, SIM_DT);
                }
            }
            let y = [0.0, 0.0, 0.0, 1.0, -1.0][wanted as usize];
            let target = [PI / 2.0, PI / 2.0, PI / 2.0, PI, 0.0][wanted as usize];
            let (mut last, mut crossed) = (None::<f32>, None);
            for _ in 0..400 {
                // Press on until the right cut of the combo comes round.
                let swing = w.fight.swing.map(|s| s.pose());
                w.step(&cut(0.0, y, swing != Some(wanted)), SIM_DT);
                s.update(&w, &[], 1.0, SIM_DT);
                let Some(now) = w.fight.swing.filter(|s| s.pose() == wanted) else {
                    last = None;
                    continue;
                };
                let off = unwind(s.drawn.body.sword.2, target) - target;
                if last.is_some_and(|l: f32| l * off <= 0.0 && (l - off).abs() < 3.0) {
                    let live = w.blade_box().is_some();
                    crossed = Some((now.progress(), live));
                    break;
                }
                last = Some(off);
            }
            let (k, live) = crossed.expect("never crossed its target");
            assert!(live, "{blade:?} {wanted} crossed at {k}, harmlessly");
            assert!(k < 0.22, "{blade:?} {wanted} was late, at {k}");
        }
    }
}

#[test]
fn the_smear_leads_up_to_the_blade() {
    for x in [0.0, 1.0] {
        let (mut w, mut s) = on_set(Blade::default());
        let steel = Blade::default().stats().look.length + GUARD;
        let mut drawn = 0;
        for n in 0..70 {
            w.step(&cut(x, 0.0, n == 30), SIM_DT);
            s.update(&w, &[], 1.0, SIM_DT);
            let Some((point, hilt)) = s.drawn.smear.last() else {
                continue;
            };
            let b = s.drawn.body;
            let hand = b.joints().sword[2];
            assert!(apart(*hilt, hand) < 0.01, "the smear has left the hand");
            let along = apart(*point, hand) - steel;
            assert!((1.0..9.0).contains(&along));
            // Close enough together to draw as one curve.
            for w in s.drawn.smear.windows(2) {
                assert!(apart(w[0].0, w[1].0) < 12.0, "gap in the smear");
            }
            drawn += 1;
        }
        assert!(drawn > 10);
    }
}

/// `REVOLVE_HERO=folder cargo test hero_strips -- --ignored` draws every take
/// as it looks at 60 frames a second, one picture each. `REVOLVE_TAKE=run,jump`
/// limits it to those, and `REVOLVE_BLADE=HalberdSaw` hands him another blade.
#[test]
#[ignore = "writes preview images"]
fn hero_strips() {
    let folder = std::env::var("REVOLVE_HERO").expect("set REVOLVE_HERO to a folder");
    let folder = std::path::Path::new(&folder);
    std::fs::create_dir_all(folder).unwrap();
    let only = std::env::var("REVOLVE_TAKE").unwrap_or_default();
    let blade = std::env::var("REVOLVE_BLADE").map_or(Blade::default(), |b| {
        ron::from_str(&b).expect("REVOLVE_BLADE must be the name of a blade")
    });
    let (cw, ch, cols, zoom) = (124, 112, 8, 2);
    for (name, secs, script) in takes() {
        if !only.is_empty() && !only.split(',').any(|o| o == name) {
            continue;
        }
        let (mut w, mut s) = on_set(blade);
        let frames = (secs * 60.0) as usize;
        let (iw, ih) = (cw * cols * zoom, ch * frames.div_ceil(cols) * zoom);
        let mut img = [52, 54, 68, 255].repeat(iw * ih);
        for i in 0..frames {
            for k in 0..2 {
                let input = script(i as u32 * 2 + k, &mut w);
                w.step(&input, SIM_DT);
            }
            let events = std::mem::take(&mut w.events);
            s.update(&w, &events, 1.0, SIM_DT * 2.0);
            let c = &s.hero;
            let (x0, y0) = (i % cols * cw * zoom, i / cols * ch * zoom);
            let (x, y) = place(&w);
            let floor = 100 + y as usize;
            for py in 0..ch * zoom {
                for px in 0..cw * zoom {
                    let (sx, sy) = (px / zoom + 26, py / zoom + 12);
                    let p = c.px[sy * c.w + sx];
                    let o = ((y0 + py) * iw + x0 + px) * 4;
                    // Marks on the floor, so that a sliding foot shows.
                    let mark = (sx as i32 - 88 + x.round() as i32).rem_euclid(10) == 0;
                    if p[3] > 0 {
                        img[o..o + 3].copy_from_slice(&p[..3]);
                    } else if sy == floor || (mark && (floor..floor + 4).contains(&sy)) {
                        img[o..o + 3].copy_from_slice(&[96, 98, 116]);
                    } else if px == 0 {
                        img[o..o + 3].copy_from_slice(&[64, 66, 80]);
                    }
                }
            }
        }
        let path = folder.join(format!("{name}.png"));
        crate::engine::renderer::save_png(&path, iw as u32, ih as u32, &img).unwrap();
    }
}
