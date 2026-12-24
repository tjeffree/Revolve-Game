//! Draws what the enemy classes put into the world: smoke, bonds, litanies,
//! beats, and embers that are not embers.

use crate::engine::frame::{FrameData, LocalInstance, RibbonKind, Sprite, SpriteKind};
use crate::engine::mesh::{Mat, Prim};
use crate::game::enemies::{Enemy, Mood};
use crate::game::feature_view::ember_sparks;
use crate::game::foes::HEX;
use crate::game::hero;
use crate::game::physics::{PLAY_OFFSET, play_radius};
use crate::game::stage::EnemyKind;
use crate::game::stage_view::world_at;
use crate::game::troupe::Smoke;
use crate::game::world::World;
use crate::math::cylindrical::{delta_theta, radial};
use crate::math::rng::Rng;
use glam::{Mat4, Quat, Vec3};
use std::f32::consts::PI;

/// Puffs hang between the walking line and a ledge's front edge, so the edge,
/// the arrows under it and the hunter all stay in front of them.
const PUFFS: (f32, f32) = (1.45, 2.05);
/// Seconds between a false ember's blinks, and how long one lasts.
const BLINK: (f32, f32) = (3.7, 0.16);

pub fn colour(c: [u8; 3]) -> Vec3 {
    let v = Vec3::new(c[0] as f32, c[1] as f32, c[2] as f32) / 255.0;
    v * v
}

pub fn draw(w: &World, time: f32, f: &mut FrameData) {
    for s in &w.smokes {
        draw_smoke(w, s, time, f);
    }
    for e in &w.enemies {
        if (e.body.y - f.cam_y).abs() > 13.0 {
            continue;
        }
        if e.is_lure() {
            draw_lure(w, e, time, f);
            continue;
        }
        if e.craft.told.smoke {
            draw_eyes(w, e, f);
        }
        if let Some(b) = w.enemies.iter().find(|b| Some(b.id) == e.craft.master) {
            draw_bond(w, b, e, time, f);
        }
        if e.kind == EnemyKind::Votary {
            draw_litany(w, e, time, f);
        }
        if let Some(k) = e.craft.told.beat {
            draw_beat(w, e, k, f);
        }
    }
}

fn draw_smoke(w: &World, s: &Smoke, time: f32, f: &mut FrameData) {
    let profile = &w.stage.profile;
    let r = play_radius(profile, s.y);
    let mut rng = Rng::new(s.by as u64 * 131 + 7);
    let me = &w.player.body;
    let thick = s.thickness();
    let out = 0.55 + 0.45 * (s.t * 3.0).min(1.0);
    for i in 0..38 {
        let x = rng.range(-1.0, 1.0) * s.half * out;
        let up = rng.range(0.25, 2.3);
        let (size, speed) = (rng.range(0.65, 1.10), rng.range(0.6, 1.5));
        let phase = rng.range(0.0, 6.0);
        let x = x + (time * speed + phase).sin() * 0.22;
        let y = s.y + up + (time * speed * 0.8 + phase).cos() * 0.16;
        let theta = s.theta + x / r;
        // Whoever is playing must always be able to see themselves.
        let dx = delta_theta(me.theta, theta) * r;
        let clear = dx.hypot(y - me.centre_y()) > 1.5;
        let off = if clear && i % 4 != 0 {
            rng.range(PUFFS.0, PUFFS.1)
        } else {
            0.7
        };
        let c = Vec3::new(0.050, 0.047, 0.062) * rng.range(0.7, 1.5);
        let a = 0.92 * thick;
        f.sprites.push(Sprite::new(
            SpriteKind::Smoke,
            world_at(profile, theta, y, off),
            size * out,
            (c * a).extend(a),
        ));
    }
}

/// Where the eyes are, in metres from the feet: ahead, and up.
fn eyes(e: &Enemy) -> (f32, f32) {
    let (x, y) = match e.kind {
        EnemyKind::Halberdier => (3.0, 46.0),
        EnemyKind::Sootcloak => (6.0, 34.0),
        EnemyKind::Votary => (5.0, 52.0),
        EnemyKind::Carillonneur => (14.0, 28.0),
        EnemyKind::Archer => (4.0, 29.0),
        EnemyKind::HollowWalker => (6.0, 54.0),
        _ => (3.0, e.body.height * 0.6 / hero::PIXEL),
    };
    (x * hero::PIXEL * e.facing, y * hero::PIXEL)
}

/// Eyes burn through smoke, and flare before anything comes out of it.
fn draw_eyes(w: &World, e: &Enemy, f: &mut FrameData) {
    let charge = e.charge();
    let rogue = e.kind == EnemyKind::Sootcloak;
    if rogue && e.mood != Mood::Windup && e.craft.lurks {
        return;
    }
    let profile = &w.stage.profile;
    let (x, y) = eyes(e);
    let r = play_radius(profile, e.body.y);
    let c = if rogue {
        Vec3::new(0.80, 0.90, 1.0)
    } else {
        Vec3::new(1.0, 0.55, 0.20)
    };
    for k in [-0.055, 0.055] {
        let theta = e.body.theta + (x + k * e.facing) / r;
        let pos = world_at(profile, theta, e.body.y + y, PLAY_OFFSET + 0.1);
        f.sprites.push(Sprite::new(
            SpriteKind::Glow,
            pos,
            0.10 + 0.26 * charge,
            (c * (1.2 + 4.0 * charge)).extend(0.0),
        ));
    }
    if rogue && charge > 0.0 {
        let pos = world_at(profile, e.body.theta, e.body.y + y, PUFFS.1);
        f.light(pos, 3.5, c * 3.0 * charge);
    }
}

/// The chain between a Binder's lantern and whatever it called up.
fn draw_bond(w: &World, b: &Enemy, e: &Enemy, time: f32, f: &mut FrameData) {
    let profile = &w.stage.profile;
    let r = play_radius(profile, b.body.y);
    let from = (b.body.theta + b.facing * 0.55 / r, b.body.y + 1.5);
    let arc = delta_theta(from.0, e.body.theta);
    let to = e.body.centre_y();
    // Slack that tightens with distance.
    let sag = (1.6 - arc.abs() * r * 0.12).max(0.15);
    let at = |t: f32| {
        let y = from.1 + (to - from.1) * t - sag * (t * PI).sin();
        world_at(profile, from.0 + arc * t, y, 0.95 + 0.25 * t)
    };
    let c = colour(HEX);
    let n = ((arc.abs() * r / 0.7).ceil() as u32).clamp(4, 40);
    for i in 0..n {
        let (a, b) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
        // Light runs down it from the lantern.
        let pulse = (0.5 + 0.5 * (time * 5.0 - a * 9.0).sin()).powi(3);
        f.beam(
            RibbonKind::Beam,
            at(a),
            at(b),
            0.05,
            (c * (0.35 + 1.5 * pulse)).extend(1.0),
        );
    }
}

fn draw_litany(w: &World, e: &Enemy, time: f32, f: &mut FrameData) {
    let profile = &w.stage.profile;
    let Some(k) = e.litany() else { return };
    let gold = Vec3::new(1.0, 0.72, 0.36);
    let at = |y: f32| world_at(profile, e.body.theta, e.body.y + y, PLAY_OFFSET + 0.1);
    let shaft = gold * (0.16 + 0.34 * k);
    f.beam(RibbonKind::Haze, at(-0.2), at(6.5), 1.5, shaft.extend(1.0));
    f.light(at(1.6), 7.0, gold * (3.0 + 5.0 * k));
    f.sprites.push(Sprite::new(
        SpriteKind::Ring,
        at(1.2),
        1.7 - 0.7 * k + 0.05 * (time * 20.0).sin(),
        (gold * (0.5 + 1.2 * k)).extend(0.0),
    ));
    // Whoever it is for.
    let patient = e.craft.told.patient;
    if let Some(p) = w.enemies.iter().find(|p| Some(p.id) == patient) {
        let to = world_at(profile, p.body.theta, p.body.centre_y(), PLAY_OFFSET + 0.1);
        f.beam(
            RibbonKind::Beam,
            at(1.6),
            to,
            0.07,
            (gold * (0.5 + k)).extend(1.0),
        );
    }
}

/// Four lamps over the head of everyone being conducted; they strike on the
/// last. Meant to be read with the sound off.
fn draw_beat(w: &World, e: &Enemy, k: f32, f: &mut FrameData) {
    let profile = &w.stage.profile;
    let r = play_radius(profile, e.body.y);
    let beat = (k * 4.0) as i32;
    for i in 0..4 {
        let theta = e.body.theta + (i as f32 - 1.5) * 0.24 / r;
        let y = e.body.y + e.body.height + 0.75;
        let last = i == 3;
        let (size, v) = match (i <= beat, last) {
            (true, true) => (0.30, 3.6),
            (true, false) => (0.16, 1.7),
            _ => (0.09, 0.30),
        };
        let c = if last && beat == 3 {
            Vec3::new(1.0, 0.34, 0.16)
        } else {
            Vec3::new(1.0, 0.66, 0.28)
        };
        let pos = world_at(profile, theta, y, PLAY_OFFSET + 0.4);
        f.sprites.push(Sprite::new(
            SpriteKind::Glow,
            pos,
            size,
            (c * v).extend(0.0),
        ));
    }
}

/// Very nearly an ember. It moves in ticks, throws no light on the wall, its
/// sparks sink instead of rising, and now and then it blinks.
fn draw_lure(w: &World, e: &Enemy, time: f32, f: &mut FrameData) {
    let profile = &w.stage.profile;
    let own = (e.id % 17) as f32 * 0.37;
    let step = (time * 5.0).floor() / 5.0;
    let y = e.body.y + 0.45 + (step * 2.0 + own * 9.0).sin() * 0.12;
    let at = world_at(profile, e.body.theta, y, PLAY_OFFSET);
    let c = Vec3::new(1.0, 0.46, 0.14);
    let blink = (time + own * 5.0).rem_euclid(BLINK.0) < BLINK.1;
    if blink {
        // The flame shuts, and something looks out.
        for k in [-0.07, 0.07] {
            let r = play_radius(profile, y);
            let pos = world_at(profile, e.body.theta + k / r, y + 0.05, PLAY_OFFSET + 0.2);
            let white = Vec3::new(1.0, 0.90, 0.62) * 2.2;
            f.sprites
                .push(Sprite::new(SpriteKind::Glow, pos, 0.075, white.extend(0.0)));
        }
    }
    let open = if blink { 0.35 } else { 1.0 };
    let turn = Quat::from_rotation_y(step * 1.6);
    for s in [0.0, PI] {
        let half = turn * Quat::from_rotation_x(s);
        let m = Mat4::from_translation(at)
            * Mat4::from_scale_rotation_translation(
                Vec3::new(0.30, 0.34 * open, 0.30),
                half,
                half * (Vec3::Y * 0.17 * open),
            );
        let glow = if blink { 0.8 } else { 3.2 };
        f.part(
            Prim::Spire,
            LocalInstance::new(m, Mat::Emissive, c.to_array(), glow),
        );
    }
    let halo = Sprite::new(SpriteKind::Glow, at, 1.0, (c * 0.7 * open).extend(0.0));
    f.sprites.push(halo);
    ember_sparks(at + radial(e.body.theta) * 0.1, time, own, -1.0, f);
}
