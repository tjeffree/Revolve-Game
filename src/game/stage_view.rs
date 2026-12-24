//! Turns an expanded stage into GPU-ready geometry (on the loading thread) and
//! draws its moving parts each frame.
//!
//! Every platform behaviour has its own silhouette and light colour so players
//! can read what a ledge will do before they jump to it.

use crate::engine::frame::{
    CylDraw, CylInstance, FrameData, LocalInstance, PointLight, RibbonKind, Sprite, SpriteKind,
};
use crate::engine::mesh::{CylBox, Mat, MeshBuilder, Prim};
use crate::engine::renderer::StageGeometry;
use crate::game::architecture::build_tower;
use crate::game::physics::{PLAY_OFFSET, play_radius};
use crate::game::platforms::{Hazard, HazardKind, Platform, PlatformKind};
use crate::game::stage::Stage;
use crate::math::cylindrical::{CylPos, TowerProfile, radial, tangent};
use crate::math::rng::Rng;
use glam::{Mat4, Quat, Vec3, Vec4};

/// Outer edge of ledges, measured from the tower wall.
const LEDGE_DEPTH: f32 = 2.30;

/// Local frame on the tower: x along +theta, y up, z outward.
pub fn frame_at(theta: f32, pos: Vec3) -> Mat4 {
    Mat4::from_cols(
        tangent(theta).extend(0.0),
        Vec4::Y,
        radial(theta).extend(0.0),
        pos.extend(1.0),
    )
}

pub fn world_at(profile: &TowerProfile, theta: f32, y: f32, offset: f32) -> Vec3 {
    CylPos::new(theta, y, offset).world(profile)
}

pub struct StageView {
    lights: Vec<PointLight>,
    /// Dynamic mesh for each platform, or `None` when it is baked in.
    mesh_of: Vec<Option<usize>>,
    slag_mesh: usize,
}

/// Build all geometry for a stage. Heavy; runs off the main thread.
pub fn build(stage: &Stage) -> (StageGeometry, StageView) {
    let mut geo = StageGeometry::default();
    let mut lights = Vec::new();
    let profile = &stage.profile;
    build_tower(
        profile,
        stage.height,
        &stage.def.decor,
        &stage.palette,
        stage.seed,
        &mut geo,
        &mut lights,
    );

    let mut mesh_of = Vec::with_capacity(stage.course.platforms.len());
    for (i, p) in stage.course.platforms.iter().enumerate() {
        let b = &p.home;
        let mut fixed = MeshBuilder::cylindrical();
        rails(&mut fixed, p, profile);
        if matches!(p.kind, PlatformKind::Static | PlatformKind::Wall) {
            let start = b.theta - b.half_theta;
            ledge(&mut fixed, p, start, b.y_max, i as u64, |y| {
                profile.radius_at(y)
            });
            mesh_of.push(None);
        } else {
            // Moving meshes are built around theta 0 / y 0 at a fixed radius
            // and placed by their instance.
            let r = profile.radius_at(b.y_max);
            let mut m = MeshBuilder::cylindrical();
            ledge(&mut m, p, -b.half_theta, 0.0, i as u64, |_| r);
            mesh_of.push(Some(geo.dynamic.len()));
            geo.dynamic.push(m);
        }
        if !fixed.indices.is_empty() {
            geo.chunks.push((fixed, b.y_min - 3.0, b.y_max + 3.0));
        }
    }

    for h in &stage.course.hazards {
        hazard_props(&mut geo, h, profile);
    }
    for a in &stage.course.anchors {
        let r = profile.radius_at(a.y);
        let mut m = MeshBuilder::cylindrical();
        for (w, y0, y1, out) in [(0.34, 0.50, 0.80, 1.55), (0.22, -0.9, 0.50, 0.55)] {
            m.cyl_box(
                &CylBox::new(a.theta - w * 0.5 / r, w / r, a.y + y0, a.y + y1, -0.2, out)
                    .bevel(0.05)
                    .mats(Mat::Brass, Mat::Brass),
                profile,
            );
        }
        geo.chunks.push((m, a.y - 1.0, a.y + 1.0));
    }
    for (theta, y) in &stage.torches {
        let base = frame_at(*theta, world_at(profile, *theta, *y, 0.0));
        let mut add = |prim, off: Vec3, scale: Vec3, rot: Quat, mat| {
            let m = base * Mat4::from_scale_rotation_translation(scale, rot, off);
            geo.props
                .push((prim, LocalInstance::new(m, mat, [0.16, 0.13, 0.11], 0.0)));
        };
        let id = Quat::IDENTITY;
        add(
            Prim::Box,
            Vec3::new(0.0, -0.25, 0.18),
            Vec3::new(0.12, 0.5, 0.5),
            id,
            Mat::Iron,
        );
        add(
            Prim::Cone,
            Vec3::new(0.0, -0.10, 0.52),
            Vec3::new(0.44, 0.42, 0.44),
            Quat::from_rotation_x(std::f32::consts::PI),
            Mat::Iron,
        );
    }
    gate_props(&mut geo, stage);

    let slag_mesh = geo.dynamic.len();
    let mut slag = MeshBuilder::cylindrical();
    slag.annulus(4.0, 180.0, 96, 10, Mat::Slag);
    geo.dynamic.push(slag);

    (
        geo,
        StageView {
            lights,
            mesh_of,
            slag_mesh,
        },
    )
}

/// Fixed machinery that shows where a moving platform will travel.
fn rails(m: &mut MeshBuilder, p: &Platform, profile: &TowerProfile) {
    let b = &p.home;
    let r = play_radius(profile, b.y_max);
    match p.kind {
        PlatformKind::Lift { amp, .. } => {
            for s in [-0.55, 0.55] {
                let t = b.theta + s * b.half_theta;
                let rail = CylBox::new(
                    t - 0.11 / r,
                    0.22 / r,
                    b.y_min - amp - 0.5,
                    b.y_max + amp + 0.3,
                    -0.1,
                    0.70,
                )
                .bevel(0.05)
                .mats(Mat::Iron, Mat::Iron);
                m.cyl_box(&rail, profile);
            }
        }
        PlatformKind::Slide { amp, .. } => {
            let span = (b.half_theta + amp) * 2.0;
            let rail = CylBox::new(
                b.theta - span * 0.5,
                span,
                b.y_max - 0.42,
                b.y_max - 0.18,
                -0.1,
                0.70,
            )
            .bevel(0.05)
            .mats(Mat::Brass, Mat::Brass);
            m.cyl_box(&rail, profile);
        }
        _ => {}
    }
}

/// Mesh for one platform whose arc starts at `start` with its top at `top`.
fn ledge(
    m: &mut MeshBuilder,
    p: &Platform,
    start: f32,
    top: f32,
    seed: u64,
    radius: impl Fn(f32) -> f32 + Copy,
) {
    let span = p.home.half_theta * 2.0;
    let h = p.home.y_max - p.home.y_min;
    let r = radius(top) + PLAY_OFFSET;
    let ring = p.home.is_full_ring();
    let mut rng = Rng::new(seed ^ 0x1ED6E);
    let mut add = |t0: f32,
                   sp: f32,
                   y0: f32,
                   y1: f32,
                   inner: f32,
                   outer: f32,
                   bevel: f32,
                   mats: (Mat, Mat),
                   rgb: [f32; 3],
                   glow: f32| {
        m.cyl_box_at(
            &CylBox::new(start + t0, sp, top + y0, top + y1, inner, outer)
                .bevel(bevel)
                .mats(mats.0, mats.1)
                .color(rgb, glow),
            radius,
        );
    };
    let stone = (Mat::Ledge, Mat::Ledge);
    let iron = (Mat::Iron, Mat::Iron);
    let brass = (Mat::Brass, Mat::Brass);
    let lamp = (Mat::Emissive, Mat::Emissive);
    let pale = [1.45; 3];
    let d = LEDGE_DEPTH;

    match p.kind {
        PlatformKind::Static => {
            add(0.0, span, -h, 0.0, -0.3, d, 0.10, stone, pale, 0.0);
            // Iron lip: the bright line players aim their jumps at.
            add(
                0.0,
                span,
                -0.17,
                0.02,
                d - 0.14,
                d + 0.07,
                0.04,
                iron,
                [2.3; 3],
                0.0,
            );
            let n = ((span * r) / if ring { 2.6 } else { 1.9 }).round().max(2.0) as u32;
            for i in 0..n {
                let c = span * (i as f32 + 0.5) / n as f32;
                let w = 0.30 / r;
                add(
                    c - w * 0.5,
                    w,
                    -h - 0.50,
                    -h,
                    -0.3,
                    1.35,
                    0.06,
                    stone,
                    [0.95; 3],
                    0.0,
                );
                add(
                    c - w * 0.5,
                    w,
                    -h - 1.0,
                    -h - 0.50,
                    -0.3,
                    0.72,
                    0.06,
                    stone,
                    [0.85; 3],
                    0.0,
                );
            }
            if !ring {
                let w = 0.16 / r;
                for t in [0.0, span - w] {
                    add(
                        t,
                        w,
                        -h - 0.04,
                        0.03,
                        0.2,
                        d + 0.10,
                        0.04,
                        iron,
                        [1.8; 3],
                        0.0,
                    );
                }
            }
        }
        PlatformKind::Wall => {
            add(0.0, span, -h, 0.0, -0.3, 2.0, 0.14, stone, [1.3; 3], 0.0);
            let bands = (h / 1.8).ceil() as u32;
            let over = 0.05 / r;
            for i in 0..=bands {
                let y = -h + (h - 0.24) * i as f32 / bands as f32;
                add(
                    -over,
                    span + over * 2.0,
                    y,
                    y + 0.24,
                    -0.3,
                    2.10,
                    0.05,
                    iron,
                    [1.9; 3],
                    0.0,
                );
            }
        }
        PlatformKind::Slide { .. } | PlatformKind::Lift { .. } => {
            add(0.0, span, -h, 0.0, 0.1, d, 0.10, iron, [1.7; 3], 0.0);
            add(
                0.0,
                span,
                -0.16,
                0.02,
                d - 0.12,
                d + 0.07,
                0.04,
                brass,
                [1.5; 3],
                0.0,
            );
            let w = 0.22 / r;
            for t in [w * 0.6, span - w * 1.6] {
                add(
                    t,
                    w,
                    -h * 0.80,
                    -h * 0.40,
                    d - 0.1,
                    d + 0.06,
                    0.0,
                    lamp,
                    [1.0, 0.62, 0.18],
                    5.0,
                );
            }
        }
        PlatformKind::Crumble => {
            // Three loose slabs, slightly out of true.
            let n = 3;
            for i in 0..n {
                let g = 0.05 / r;
                let sp = span / n as f32 - g;
                let y = -rng.range(0.0, 0.07);
                let out = d - rng.range(0.0, 0.22);
                add(
                    span * i as f32 / n as f32 + g * 0.5,
                    sp,
                    y - h * 0.72,
                    y,
                    -0.1,
                    out,
                    0.09,
                    (Mat::Cracked, Mat::Cracked),
                    [1.35, 1.25, 1.2],
                    0.0,
                );
            }
        }
        PlatformKind::Gear { .. } => {
            add(
                0.0,
                span,
                -h,
                0.0,
                0.25,
                d,
                0.08,
                (Mat::Brass, Mat::Iron),
                [1.3; 3],
                0.0,
            );
            let n = ((span * r) / 0.95).round().max(2.0) as u32;
            for i in 0..n {
                let c = span * (i as f32 + 0.5) / n as f32;
                let w = 0.42 / r;
                add(
                    c - w * 0.5,
                    w,
                    -h - 0.30,
                    -h + 0.02,
                    1.2,
                    d + 0.12,
                    0.06,
                    iron,
                    [1.8; 3],
                    0.0,
                );
            }
        }
        PlatformKind::Belt { .. } => {
            add(
                0.0,
                span,
                -h,
                0.0,
                0.1,
                d,
                0.08,
                (Mat::Belt, Mat::Belt),
                [1.0; 3],
                0.0,
            );
            let w = 0.20 / r;
            for t in [0.0, span - w] {
                add(
                    t,
                    w,
                    -h - 0.05,
                    0.03,
                    0.1,
                    d + 0.09,
                    0.05,
                    brass,
                    [1.4; 3],
                    0.0,
                );
            }
        }
        PlatformKind::Phase { .. } => {
            add(
                0.0,
                span,
                -h,
                0.0,
                0.2,
                d,
                0.08,
                (Mat::Phase, Mat::Phase),
                [1.0; 3],
                0.0,
            );
            add(
                0.0,
                span,
                -0.10,
                0.02,
                d - 0.06,
                d + 0.06,
                0.0,
                lamp,
                [0.45, 0.85, 1.0],
                2.6,
            );
        }
    }
}

fn hazard_props(geo: &mut StageGeometry, h: &Hazard, profile: &TowerProfile) {
    let b = &h.aabb;
    let r = play_radius(profile, b.y_min);
    let width = b.half_theta * 2.0 * r;
    let base = |theta: f32, off: f32| frame_at(theta, world_at(profile, theta, b.y_min, off));
    let mut add = |prim, frame: Mat4, at: Vec3, scale: Vec3, rgb: [f32; 3], mat| {
        let m = frame * Mat4::from_scale_rotation_translation(scale, Quat::IDENTITY, at);
        geo.props.push((prim, LocalInstance::new(m, mat, rgb, 0.0)));
    };
    match h.kind {
        HazardKind::Spikes => {
            let n = (width / 0.24).round().max(2.0) as u32;
            for i in 0..n {
                let t = b.theta - b.half_theta + b.half_theta * 2.0 * (i as f32 + 0.5) / n as f32;
                for (k, off) in [0.75, 1.25, 1.75].into_iter().enumerate() {
                    let tall = 0.55 + 0.12 * ((i + k as u32) % 2) as f32;
                    add(
                        Prim::Spire,
                        base(t, off),
                        Vec3::Y * tall * 0.5,
                        Vec3::new(0.17, tall, 0.17),
                        [0.34, 0.33, 0.36],
                        Mat::Armor,
                    );
                }
            }
        }
        HazardKind::Steam => {
            let f = base(b.theta, PLAY_OFFSET);
            for i in 0..4 {
                let x = (i as f32 / 3.0 - 0.5) * width * 0.8;
                add(
                    Prim::Box,
                    f,
                    Vec3::new(x, 0.05, 0.0),
                    Vec3::new(0.09, 0.14, 1.5),
                    [0.22, 0.20, 0.19],
                    Mat::Iron,
                );
            }
        }
        HazardKind::Arc => {
            for s in [-1.0, 1.0] {
                let f = base(b.theta + s * b.half_theta, PLAY_OFFSET);
                add(
                    Prim::Taper,
                    f,
                    Vec3::Y * 0.30,
                    Vec3::new(0.26, 0.6, 0.5),
                    [0.20, 0.20, 0.23],
                    Mat::Iron,
                );
            }
        }
    }
}

/// The summit gate: an iron arch around a glowing ward.
fn gate_props(geo: &mut StageGeometry, stage: &Stage) {
    let y = stage.height;
    let f = frame_at(stage.gate, world_at(&stage.profile, stage.gate, y, 0.55));
    let mut add = |prim, at: Vec3, scale: Vec3, rz: f32, rgb: [f32; 3], glow: f32, mat| {
        let m = f * Mat4::from_scale_rotation_translation(scale, Quat::from_rotation_z(rz), at);
        geo.props
            .push((prim, LocalInstance::new(m, mat, rgb, glow)));
    };
    let iron = [0.20, 0.20, 0.23];
    let gold = [1.2, 1.1, 1.0];
    for s in [-1.0, 1.0] {
        add(
            Prim::Box,
            Vec3::new(s * 1.35, 1.7, 0.0),
            Vec3::new(0.55, 3.4, 0.7),
            0.0,
            iron,
            0.0,
            Mat::Iron,
        );
        add(
            Prim::Box,
            Vec3::new(s * 1.35, 0.2, 0.05),
            Vec3::new(0.8, 0.4, 0.95),
            0.0,
            gold,
            0.0,
            Mat::Brass,
        );
        add(
            Prim::Spire,
            Vec3::new(s * 1.35, 4.1, 0.0),
            Vec3::new(0.55, 1.5, 0.6),
            0.0,
            iron,
            0.0,
            Mat::Iron,
        );
        add(
            Prim::Box,
            Vec3::new(s * 0.68, 3.65, 0.0),
            Vec3::new(1.65, 0.42, 0.62),
            -s * 0.52,
            gold,
            0.0,
            Mat::Brass,
        );
    }
    add(
        Prim::Spire,
        Vec3::new(0.0, 4.9, 0.0),
        Vec3::new(0.5, 1.9, 0.5),
        0.0,
        iron,
        0.0,
        Mat::Iron,
    );
    let a = stage.palette.accent2.to_array();
    add(
        Prim::Box,
        Vec3::new(0.0, 1.65, -0.12),
        Vec3::new(2.2, 3.3, 0.08),
        0.0,
        a,
        1.1,
        Mat::Emissive,
    );
}

impl StageView {
    pub fn draw(&self, stage: &Stage, rising_y: f32, alpha: f32, time: f32, out: &mut FrameData) {
        let cam_y = out.cam_y;
        let near = |y: f32, pad: f32| (y - cam_y).abs() < 20.0 + pad;
        let course = &stage.course;
        let profile = &stage.profile;
        let palette = stage.palette;
        let t = course.time;

        let mut draws = Vec::new();
        let mut lights = Vec::new();
        for (p, mesh) in course.platforms.iter().zip(&self.mesh_of) {
            let Some(mesh) = *mesh else { continue };
            let y = p.aabb.y_max - p.dy * (1.0 - alpha);
            if !near(y, 0.0) {
                continue;
            }
            let theta = p.aabb.theta - p.dtheta * (1.0 - alpha);
            let stress = p.stress();
            let tremble = stress * 0.05 * (time * 70.0 + p.home.theta * 9.0).sin();
            let phase = match p.kind {
                PlatformKind::Belt { speed } => speed,
                _ => stress,
            };
            draws.push(CylDraw {
                mesh,
                inst: CylInstance {
                    offset: [
                        theta + tremble / 14.0,
                        y - stress * 0.12,
                        profile.radius_at(y) - profile.radius_at(p.home.y_max),
                        phase,
                    ],
                    tint: [1.0, 1.0, 1.0, p.visibility(t)],
                },
            });
            if matches!(p.kind, PlatformKind::Phase { .. }) && p.is_solid(t) {
                let pos = world_at(profile, theta, y - 0.6, LEDGE_DEPTH + 0.4);
                lights.push((pos, 4.5, palette.accent2 * 0.8));
            }
        }
        draws.push(CylDraw {
            mesh: self.slag_mesh,
            inst: CylInstance {
                offset: [time * 0.01, rising_y, 0.0, 0.0],
                tint: [1.0; 4],
            },
        });
        out.cyl.extend(draws);

        for h in course.hazards.iter().filter(|h| near(h.aabb.y_min, 3.0)) {
            draw_hazard(h, stage, time, out);
        }
        for (i, a) in course.anchors.iter().enumerate() {
            if !near(a.y, 2.0) {
                continue;
            }
            let pos = world_at(profile, a.theta, a.y, PLAY_OFFSET);
            let f = frame_at(a.theta, pos);
            let spin = Quat::from_rotation_z(time * 0.9 + i as f32);
            let ring = Mat4::from_scale_rotation_translation(
                Vec3::new(1.05, 1.05, 0.22),
                spin,
                Vec3::ZERO,
            );
            out.part(
                Prim::Gear,
                LocalInstance::new(f * ring, Mat::Brass, [1.5; 3], 0.0),
            );
            let pulse = 0.75 + 0.25 * (time * 3.0 + i as f32).sin();
            let core = Mat4::from_scale(Vec3::splat(0.36));
            let glow = palette.accent2;
            out.part(
                Prim::Sphere,
                LocalInstance::new(f * core, Mat::Emissive, glow.to_array(), 5.0 * pulse),
            );
            out.sprites.push(Sprite::new(
                SpriteKind::Glow,
                pos,
                1.5,
                (glow * 0.5 * pulse).extend(0.0),
            ));
            lights.push((pos + radial(a.theta) * 0.6, 6.5, glow * 2.2 * pulse));
        }

        for (i, (theta, y)) in stage.torches.iter().enumerate() {
            if !near(*y, 3.0) {
                continue;
            }
            let n = time * 9.0 + i as f32 * 2.7;
            let flick = 0.84 + 0.10 * n.sin() + 0.06 * (n * 2.3).sin();
            let base = world_at(profile, *theta, *y + 0.12, 0.52);
            let sway = tangent(*theta) * (n * 0.5).sin() * 0.05;
            let hot = palette.accent;
            for (dy, size, k) in [(0.02, 0.42, 1.8), (0.22, 0.30, 1.5), (0.42, 0.18, 1.0)] {
                let pos = base + Vec3::Y * dy + sway * (dy * 4.0);
                let core = (hot * 1.4 + Vec3::splat(0.25)) * k * flick;
                out.sprites.push(Sprite::new(
                    SpriteKind::Glow,
                    pos,
                    size * flick,
                    core.extend(0.0),
                ));
            }
            out.sprites.push(Sprite::new(
                SpriteKind::Glow,
                base,
                1.7,
                (hot * 0.20 * flick).extend(0.0),
            ));
            lights.push((
                base + radial(*theta) * 0.7 + Vec3::Y * 0.3,
                8.5,
                hot * 3.6 * flick,
            ));
        }
        // The gate ward.
        if near(stage.height, 4.0) {
            let pos = world_at(profile, stage.gate, stage.height + 1.7, 1.6);
            let pulse = 0.85 + 0.15 * (time * 1.7).sin();
            lights.push((pos, 9.0, palette.accent2 * 4.0 * pulse));
            out.sprites.push(Sprite::new(
                SpriteKind::Glow,
                pos,
                2.6,
                (palette.accent2 * 0.16 * pulse).extend(0.0),
            ));
        }
        for (pos, radius, color) in lights {
            out.light(pos, radius, color);
        }
        out.lights.extend(
            self.lights
                .iter()
                .filter(|l| (l.pos.y - out.cam_y).abs() < 26.0),
        );
    }
}

fn draw_hazard(h: &Hazard, stage: &Stage, time: f32, out: &mut FrameData) {
    let profile = &stage.profile;
    let t = stage.course.time;
    let b = &h.aabb;
    let warn = h.telegraph(t);
    let active = h.is_active(t);
    let at = |theta: f32, y: f32| world_at(profile, theta, y, PLAY_OFFSET);
    let tall = b.y_max - b.y_min;
    match h.kind {
        HazardKind::Spikes => {}
        HazardKind::Steam => {
            let base = at(b.theta, b.y_min + 0.12);
            let hot = stage.palette.accent;
            if warn > 0.0 {
                out.sprites.push(Sprite::new(
                    SpriteKind::Glow,
                    base,
                    0.9,
                    (hot * warn * 1.3).extend(0.0),
                ));
            }
            // Standing puffs scroll upward; short and thin while warning.
            let reach = if active { 1.0 } else { warn * 0.28 };
            let n = (reach * 13.0) as u32;
            for i in 0..n {
                let k = (i as f32 / 13.0 + time * 1.6).fract() * reach;
                let wob = (time * 9.0 + i as f32 * 1.9).sin() * 0.10 * (1.0 + k);
                let pos = base + Vec3::Y * k * tall + tangent(b.theta) * wob;
                let a = 0.42 * (1.0 - k / reach.max(0.01)).sqrt();
                let c = Vec3::new(0.55, 0.52, 0.50).lerp(hot, 0.35 * (1.0 - k));
                out.sprites.push(Sprite::new(
                    SpriteKind::Smoke,
                    pos,
                    0.34 + k * 0.55,
                    (c * a).extend(a),
                ));
            }
            if active {
                out.light(base + Vec3::Y, 5.0, hot * 2.4);
            }
        }
        HazardKind::Arc => {
            let glow = Vec3::new(0.45, 0.75, 1.0);
            let (l, r) = (b.theta - b.half_theta, b.theta + b.half_theta);
            for th in [l, r] {
                let k = 0.3 + warn * 2.2;
                out.sprites.push(Sprite::new(
                    SpriteKind::Glow,
                    at(th, b.y_min + 0.58),
                    0.42,
                    (glow * k).extend(0.0),
                ));
            }
            if active {
                let frame = (time * 24.0).floor();
                for strand in 0..3u32 {
                    let mut rng = Rng::new(frame as u64 * 31 + strand as u64);
                    let mut prev = at(l, b.y_min + 0.5);
                    for i in 1..=6 {
                        let f = i as f32 / 6.0;
                        let jag = if i == 6 { 0.0 } else { rng.range(-0.28, 0.28) };
                        let next = at(l + (r - l) * f, b.y_min + 0.45 + jag);
                        out.beam(RibbonKind::Beam, prev, next, 0.09, (glow * 2.4).extend(1.0));
                        prev = next;
                    }
                }
                out.light(at(b.theta, b.y_min + 0.7), 5.5, glow * 4.0);
            }
        }
    }
}
