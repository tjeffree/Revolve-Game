//! Models for the tower's reactive architecture. Fixed parts are baked with
//! the stage; anything that swings, glows or breaks is drawn each frame.

use crate::engine::frame::{
    CylDraw, CylInstance, FrameData, LocalInstance, RibbonKind, Sprite, SpriteKind,
};
use crate::engine::mesh::{CylBox, Mat, MeshBuilder, Prim};
use crate::engine::renderer::StageGeometry;
use crate::game::architecture::DEEPEST;
use crate::game::features::{Drum, Hoist};
use crate::game::physics::PLAY_OFFSET;
use crate::game::platforms::{Look, Platform, PlatformKind, Sweep};
use crate::game::props::{Prop, PropKind, Wave};
use crate::game::stage::Stage;
use crate::game::stage_view::{LEDGE_DEPTH, frame_at, world_at};
use crate::math::cylindrical::{delta_theta, radial, tangent};
use crate::math::rng::Rng;
use crate::math::smoothstep;
use glam::{Mat4, Quat, Vec3};
use std::f32::consts::{PI, TAU};

const ROOT: f32 = -DEEPEST - 0.15;
const GOLD: Vec3 = Vec3::new(1.0, 0.74, 0.32);

/// Meshes made for props and drums, by index into the stage's dynamic list.
#[derive(Debug, Default)]
pub struct FeatureMeshes {
    /// One per drum.
    drums: Vec<usize>,
    /// Drawn while the facade at this prop index still stands.
    facades: Vec<(usize, usize)>,
}

fn place(at: Vec3, size: Vec3, turn: Quat) -> Mat4 {
    Mat4::from_scale_rotation_translation(size, turn, at)
}

/// A hunched stone beast whose shoulders are the platform. `m` is the frame at
/// the wall, level with the top of the platform.
pub fn gargoyle(
    m: Mat4,
    width: f32,
    eyes: [f32; 3],
    glow: f32,
    add: &mut dyn FnMut(Prim, LocalInstance),
) {
    let id = Quat::IDENTITY;
    let mut part = |prim, at: Vec3, size: Vec3, turn: Quat, rgb: [f32; 3]| {
        let m = m * place(at, size, turn);
        add(prim, LocalInstance::new(m, Mat::Ledge, rgb, 0.0));
    };
    let (pale, dim) = ([1.55; 3], [1.0; 3]);
    let v = Vec3::new;
    // Shoulders, haunches and the corbel they crouch on.
    part(
        Prim::Box,
        v(0.0, -0.21, 1.15),
        v(width, 0.42, 2.1),
        id,
        pale,
    );
    part(
        Prim::Box,
        v(0.0, -0.75, 0.75),
        v(width * 0.78, 0.8, 1.7),
        id,
        dim,
    );
    part(
        Prim::Taper,
        v(0.0, -1.45, 0.2),
        v(width * 0.7, 0.9, 1.6),
        Quat::from_rotation_x(PI),
        dim,
    );
    // Head thrust out under the lip, with horns and a jaw.
    part(
        Prim::Box,
        v(0.0, -0.40, 2.36),
        v(0.62, 0.52, 0.62),
        id,
        pale,
    );
    part(
        Prim::Taper,
        v(0.0, -0.62, 2.62),
        v(0.42, 0.40, 0.46),
        Quat::from_rotation_x(1.9),
        pale,
    );
    for s in [-1.0, 1.0] {
        let tilt = Quat::from_rotation_z(-s * 0.7) * Quat::from_rotation_x(-0.5);
        part(
            Prim::Spire,
            v(s * 0.30, -0.16, 2.30),
            v(0.16, 0.46, 0.16),
            tilt,
            pale,
        );
        // Folded wings and hooked claws.
        let fold = Quat::from_rotation_z(s * 0.20);
        part(
            Prim::Box,
            v(s * width * 0.52, -0.78, 0.8),
            v(0.13, 1.5, 1.5),
            fold,
            dim,
        );
        part(
            Prim::Spire,
            v(s * width * 0.60, -1.72, 0.9),
            v(0.16, 0.7, 0.5),
            Quat::from_rotation_x(PI),
            dim,
        );
        part(
            Prim::Box,
            v(s * width * 0.30, -0.98, 1.70),
            v(0.22, 0.34, 0.5),
            id,
            pale,
        );
    }
    for s in [-1.0, 1.0] {
        let m = m * place(v(s * 0.15, -0.36, 2.68), Vec3::splat(0.10), id);
        add(
            Prim::Sphere,
            LocalInstance::new(m, Mat::Emissive, eyes, glow),
        );
    }
}

/// Bake everything that never moves, and make meshes for what does.
pub fn build(stage: &Stage, geo: &mut StageGeometry) -> FeatureMeshes {
    let mut out = FeatureMeshes::default();
    for (i, p) in stage.course.props.iter().enumerate() {
        bake_prop(stage, geo, &mut out, i, p);
    }
    for d in &stage.drums {
        out.drums.push(geo.dynamic.len());
        geo.dynamic.push(drum_mesh(stage, d));
    }
    for h in &stage.hoists {
        bake_hoist(stage, geo, h);
    }
    for p in &stage.course.platforms {
        match p.kind {
            PlatformKind::Piston { .. } => socket(stage, geo, p),
            PlatformKind::Tilt { .. } => axle(stage, geo, p),
            _ => {}
        }
    }
    for a in &stage.course.anchors {
        if a.sweep != Sweep::Fixed {
            // The rail a crane slews along, or an astrolabe's ring.
            let mut m = geo.start();
            let (t0, span) = match a.sweep {
                Sweep::Crane { amp, .. } => (a.home - amp - 0.08, amp * 2.0 + 0.16),
                _ => (0.0, TAU),
            };
            for (y0, y1, out) in [(0.92, 1.14, 0.75), (1.30, 1.42, 0.85)] {
                m.cyl_box(
                    &CylBox::new(t0, span, a.y + y0, a.y + y1, ROOT, out)
                        .bevel(0.04)
                        .mats(Mat::Brass, Mat::Brass)
                        .color([1.3; 3], 0.0),
                    &stage.profile,
                );
            }
            geo.add(m, a.y + 0.8, a.y + 1.5);
        }
    }
    out
}

/// The slot in the wall that a telescoping brick slides out of.
fn socket(stage: &Stage, geo: &mut StageGeometry, p: &Platform) {
    let (b, r) = (&p.home, stage.profile.radius_at(p.home.y_max));
    let (t0, span) = (b.theta - b.half_theta, b.half_theta * 2.0);
    let w = 0.16 / r;
    let mut m = geo.start();
    let mut bar = |t: f32, s: f32, y0: f32, y1: f32| {
        m.cyl_box(
            &CylBox::new(t, s, y0, y1, ROOT, 0.22)
                .bevel(0.04)
                .mats(Mat::Iron, Mat::Iron)
                .color([1.5; 3], 0.0),
            &stage.profile,
        );
    };
    bar(t0 - w, span + w * 2.0, b.y_max + 0.03, b.y_max + 0.18);
    bar(t0 - w, span + w * 2.0, b.y_min - 0.18, b.y_min - 0.03);
    bar(t0 - w, w * 0.8, b.y_min - 0.1, b.y_max + 0.1);
    bar(t0 + span + w * 0.2, w * 0.8, b.y_min - 0.1, b.y_max + 0.1);
    geo.add(m, b.y_min - 0.2, b.y_max + 0.2);
}

/// Post and hub that a beam rocks on.
fn axle(stage: &Stage, geo: &mut StageGeometry, p: &Platform) {
    let y = p.home.y_max - 0.32;
    let base = frame_at(p.home.theta, world_at(&stage.profile, p.home.theta, y, 0.0));
    let mut add = |prim, at: Vec3, size: Vec3, turn: Quat, mat, k: f32| {
        let m = base * place(at, size, turn);
        geo.props.push((
            prim,
            LocalInstance::new(m, mat, [0.24 * k, 0.24 * k, 0.27 * k], 0.0),
        ));
    };
    let v = Vec3::new;
    add(
        Prim::Box,
        v(0.0, -0.35, 1.0),
        v(0.36, 0.36, 3.2),
        Quat::IDENTITY,
        Mat::Iron,
        1.0,
    );
    add(
        Prim::Taper,
        v(0.0, -1.1, 0.5),
        v(0.9, 1.6, 1.6),
        Quat::IDENTITY,
        Mat::Iron,
        1.0,
    );
    add(
        Prim::Gear,
        v(0.0, -0.10, LEDGE_DEPTH + 0.10),
        v(1.0, 1.0, 0.2),
        Quat::IDENTITY,
        Mat::Brass,
        5.0,
    );
}

fn bake_hoist(stage: &Stage, geo: &mut StageGeometry, h: &Hoist) {
    let hub = frame_at(h.theta, world_at(&stage.profile, h.theta, h.y, 0.0));
    let mut add = |prim, at: Vec3, size: Vec3, mat| {
        let m = hub * place(at, size, Quat::IDENTITY);
        geo.props
            .push((prim, LocalInstance::new(m, mat, [0.26, 0.25, 0.27], 0.0)));
    };
    let v = Vec3::new;
    if h.gear {
        add(Prim::Box, v(0.0, 0.0, 0.2), v(1.0, 1.0, 1.6), Mat::Iron);
    } else {
        // Head and tail sheaves, and the frame between them.
        for s in [-1.0, 1.0] {
            add(
                Prim::Box,
                v(0.0, s * (h.ry + 0.7), 0.4),
                v(0.5, 0.5, 2.0),
                Mat::Iron,
            );
            add(
                Prim::Box,
                v(s * 0.5, 0.0, 0.10),
                v(0.14, h.ry * 2.0 + 1.4, 0.5),
                Mat::Iron,
            );
        }
    }
}

fn drum_mesh(stage: &Stage, d: &Drum) -> MeshBuilder {
    let mid = (d.y0 + d.y1) * 0.5;
    let r = stage.profile.radius_at(mid);
    let mut m = MeshBuilder::cylindrical();
    let mut add = |t: f32, s: f32, y0: f32, y1: f32, out: f32, mat, rgb: [f32; 3], e: f32| {
        m.cyl_box_at(
            &CylBox::new(t, s, y0, y1, -0.4, out)
                .bevel(if e > 0.0 { 0.0 } else { 0.05 })
                .mats(mat, mat)
                .color(rgb, e),
            |_| r,
        );
    };
    let (lo, hi) = (d.y0 - mid, d.y1 - mid);
    add(0.0, TAU, lo, hi, 0.42, Mat::Iron, [1.0; 3], 0.0);
    for (y0, y1) in [(lo, lo + 0.26), (hi - 0.26, hi)] {
        add(0.0, TAU, y0, y1, 0.66, Mat::Brass, [1.2; 3], 0.0);
    }
    // Arched slots and ladder ribs: something to see it turning by.
    let n = ((TAU * r) / 3.4).round().max(6.0) as u32;
    let glow = stage.palette.accent2.to_array();
    for i in 0..n {
        let t = TAU * i as f32 / n as f32;
        add(
            t - 0.13 / r,
            0.26 / r,
            lo + 0.2,
            hi - 0.2,
            0.60,
            Mat::Iron,
            [1.5; 3],
            0.0,
        );
        let c = t + PI / n as f32;
        let slot = (hi - lo) * 0.5;
        add(
            c - 0.34 / r,
            0.68 / r,
            -slot * 0.55,
            slot * 0.45,
            0.45,
            Mat::Grate,
            glow,
            1.6,
        );
        for k in 0..3 {
            let y = -slot * 0.4 + slot * 0.36 * k as f32;
            add(
                c - 0.42 / r,
                0.84 / r,
                y,
                y + 0.09,
                0.54,
                Mat::Brass,
                [1.3; 3],
                0.0,
            );
        }
    }
    m
}

fn bake_prop(
    stage: &Stage,
    geo: &mut StageGeometry,
    out: &mut FeatureMeshes,
    index: usize,
    p: &Prop,
) {
    let profile = &stage.profile;
    let r = profile.radius_at(p.y);
    let base = frame_at(p.theta, world_at(profile, p.theta, p.y, 0.0));
    let v = Vec3::new;
    let iron = [0.22, 0.22, 0.25];
    let mut add = |prim, at: Vec3, size: Vec3, turn: Quat, mat, rgb: [f32; 3], e: f32| {
        let m = base * place(at, size, turn);
        geo.props.push((prim, LocalInstance::new(m, mat, rgb, e)));
    };
    let id = Quat::IDENTITY;
    match p.kind {
        PropKind::Bell { .. } => {
            add(
                Prim::Box,
                v(0.0, 1.05, 0.5),
                v(0.30, 0.28, 2.4),
                id,
                Mat::Iron,
                iron,
                0.0,
            );
            let brace = Quat::from_rotation_x(-0.85);
            add(
                Prim::Box,
                v(0.0, 0.55, 0.35),
                v(0.18, 0.18, 1.5),
                brace,
                Mat::Iron,
                iron,
                0.0,
            );
        }
        PropKind::Window { .. } => {
            let glow = stage.palette.accent2;
            let pane = (glow * 0.9 + Vec3::splat(0.1)).to_array();
            let mut m = geo.start();
            let mut slab = |half: f32, y0: f32, y1: f32, out: f32, mat, rgb: [f32; 3], e: f32| {
                m.cyl_box(
                    &CylBox::new(
                        p.theta - half / r,
                        half * 2.0 / r,
                        p.y + y0,
                        p.y + y1,
                        ROOT,
                        out,
                    )
                    .bevel(if e > 0.0 { 0.0 } else { 0.05 })
                    .mats(mat, mat)
                    .color(rgb, e),
                    profile,
                );
            };
            // A tall lancet, stepped to a point, with the pane proud of it.
            for (half, y0, y1) in [
                (1.45, -1.9, 1.35),
                (1.15, 1.35, 1.85),
                (0.70, 1.85, 2.30),
                (0.28, 2.30, 2.70),
            ] {
                slab(half, y0, y1, 0.30, Mat::Brass, [1.25; 3], 0.0);
            }
            for (half, y0, y1) in [(1.15, -1.6, 1.25), (0.85, 1.25, 1.65), (0.45, 1.65, 2.0)] {
                slab(half, y0, y1, 0.38, Mat::Glass, pane, 3.4);
            }
            slab(1.75, -2.15, -1.9, 0.60, Mat::Ledge, [1.1; 3], 0.0);
            geo.add(m, p.y - 2.3, p.y + 2.8);
        }
        PropKind::Door { .. } => {
            let mut m = geo.start();
            let mut slab =
                |c: f32, half: f32, y0: f32, y1: f32, out: f32, mat, rgb: [f32; 3], e: f32| {
                    m.cyl_box(
                        &CylBox::new(
                            p.theta + (c - half) / r,
                            half * 2.0 / r,
                            p.y + y0,
                            p.y + y1,
                            ROOT,
                            out,
                        )
                        .bevel(if e > 0.0 { 0.0 } else { 0.05 })
                        .mats(mat, mat)
                        .color(rgb, e),
                        profile,
                    );
                };
            // The dark within, and an iron arch round it.
            slab(
                0.0,
                0.95,
                0.0,
                2.5,
                0.10,
                Mat::Armor,
                [0.004, 0.004, 0.006],
                0.0,
            );
            slab(
                0.0,
                0.62,
                2.5,
                2.9,
                0.10,
                Mat::Armor,
                [0.004, 0.004, 0.006],
                0.0,
            );
            for s in [-1.0, 1.0] {
                slab(s * 1.18, 0.24, 0.0, 2.6, 0.52, Mat::Ledge, [1.5; 3], 0.0);
                slab(s * 1.18, 0.32, 0.0, 0.35, 0.66, Mat::Ledge, [1.2; 3], 0.0);
                slab(s * 0.82, 0.20, 2.5, 2.95, 0.46, Mat::Ledge, [1.5; 3], 0.0);
                // The grille, drawn up out of the way.
                for k in 0..2 {
                    slab(
                        s * (0.18 + 0.36 * k as f32),
                        0.04,
                        2.05,
                        2.9,
                        0.20,
                        Mat::Iron,
                        [1.4; 3],
                        0.0,
                    );
                }
            }
            slab(0.0, 0.62, 2.95, 3.25, 0.46, Mat::Ledge, [1.5; 3], 0.0);
            slab(
                0.0,
                0.13,
                3.0,
                3.2,
                0.50,
                Mat::Emissive,
                stage.palette.accent2.to_array(),
                4.0,
            );
            geo.add(m, p.y, p.y + 3.3);
        }
        PropKind::Pylon => {
            add(
                Prim::Box,
                v(0.0, 0.0, 0.3),
                v(0.22, 0.22, 1.7),
                id,
                Mat::Iron,
                iron,
                0.0,
            );
            add(
                Prim::Gear,
                v(0.0, 0.0, 0.95),
                v(0.9, 0.9, 0.18),
                id,
                Mat::Brass,
                [1.4; 3],
                0.0,
            );
        }
        PropKind::Chain { .. } => {
            add(
                Prim::Box,
                v(0.0, 0.10, 0.5),
                v(0.36, 0.24, 2.4),
                id,
                Mat::Iron,
                iron,
                0.0,
            );
            add(
                Prim::Taper,
                v(0.0, -0.35, 0.0),
                v(0.5, 0.9, 1.0),
                Quat::from_rotation_x(PI),
                Mat::Iron,
                iron,
                0.0,
            );
        }
        PropKind::Plume { half, .. } => {
            add(
                Prim::Box,
                v(0.0, -0.45, 0.7),
                v(half * 2.4, 0.5, 2.6),
                id,
                Mat::Iron,
                iron,
                0.0,
            );
            add(
                Prim::Box,
                v(0.0, -0.18, 1.2),
                v(half * 2.0, 0.20, 1.5),
                id,
                Mat::Brass,
                [1.3; 3],
                0.0,
            );
            add(
                Prim::Taper,
                v(0.0, -1.2, 0.3),
                v(half * 1.6, 1.2, 1.4),
                Quat::from_rotation_x(PI),
                Mat::Iron,
                iron,
                0.0,
            );
        }
        PropKind::Facade { half, h } => {
            // Loose courses standing a little proud of the wall.
            let mut m = MeshBuilder::cylindrical();
            let mut rng = Rng::new(index as u64 ^ 0xFACE);
            let rows = (h / 0.95).round() as u32;
            for j in 0..rows {
                let y = p.y + h * j as f32 / rows as f32;
                let n = 3 + (j % 2);
                for i in 0..n {
                    let w = half * 2.0 / n as f32;
                    let x = -half + w * i as f32 + rng.range(-0.05, 0.05);
                    let block = CylBox::new(
                        p.theta + x / r,
                        (w - 0.07) / r,
                        y + 0.03,
                        y + h / rows as f32 - 0.03,
                        ROOT,
                        rng.range(0.30, 0.52),
                    )
                    .bevel(0.07)
                    .mats(Mat::Cracked, Mat::Cracked)
                    .color([1.25, 1.18, 1.12], 0.0);
                    // Built about theta 0 / y 0, like every moving mesh.
                    let local = CylBox {
                        theta0: block.theta0 - p.theta,
                        y0: block.y0 - p.y,
                        y1: block.y1 - p.y,
                        ..block
                    };
                    m.cyl_box_at(&local, |_| r);
                }
            }
            out.facades.push((index, geo.dynamic.len()));
            geo.dynamic.push(m);
        }
        PropKind::Keyway { .. } => {
            // A dark lock set deep in the wall.
            add(
                Prim::Gear,
                v(0.0, 0.0, 0.05),
                v(2.9, 2.9, 0.4),
                id,
                Mat::Iron,
                [0.10, 0.10, 0.12],
                0.0,
            );
        }
        PropKind::Pin { .. } | PropKind::Ember => {}
    }
}

/// Per-frame drawing of everything reactive. `lights` collects point lights
/// for the caller to add.
pub fn draw(
    meshes: &FeatureMeshes,
    stage: &Stage,
    time: f32,
    out: &mut FrameData,
    lights: &mut Vec<(Vec3, f32, Vec3)>,
) {
    let cam_y = out.cam_y;
    let near = |y: f32, pad: f32| (y - cam_y).abs() < 17.0 + pad;
    // Nothing on the far side of the tower is worth the vertices.
    let cam = out.cam_theta;
    let facing = |t: f32| delta_theta(cam, t).abs() < 1.75;
    let course = &stage.course;

    for (d, mesh) in stage.drums.iter().zip(&meshes.drums) {
        let mid = (d.y0 + d.y1) * 0.5;
        if !near(mid, 3.0) {
            continue;
        }
        // Follow a ledge that rides on it, so a stilled ring stops too.
        let rider = course
            .platforms
            .iter()
            .find(|p| p.spin == d.omega && (d.y0 - 0.5..d.y1 + 0.5).contains(&p.home.y_max));
        let turn = rider.map_or(d.omega * course.time, |p| p.aabb.theta - p.home.theta);
        let mut inst = CylInstance::IDENTITY;
        inst.offset[0] = turn;
        inst.offset[1] = mid;
        out.cyl.push(CylDraw { mesh: *mesh, inst });
    }
    for (i, mesh) in &meshes.facades {
        let p = &course.props[*i];
        if p.used || !near(p.y, 8.0) {
            continue;
        }
        // Knits itself back together, one dithered block at a time.
        let back = smoothstep(0.0, 1.2, p.since - 0.2);
        let mut inst = CylInstance::IDENTITY;
        (inst.offset[0], inst.offset[1]) = (p.theta, p.y);
        inst.offset[3] = 0.06 + 0.05 * (time * 1.7 + p.theta).sin();
        inst.tint[3] = back;
        out.cyl.push(CylDraw { mesh: *mesh, inst });
    }
    for h in stage
        .hoists
        .iter()
        .filter(|h| near(h.y, 5.0) && facing(h.theta))
    {
        draw_hoist(stage, h, out);
    }
    for p in course
        .props
        .iter()
        .filter(|p| near(p.y, 6.0) && facing(p.theta))
    {
        draw_prop(stage, p, time, out, lights);
    }
    for a in &course.anchors {
        if a.sweep != Sweep::Fixed && near(a.y, 4.0) && facing(a.theta) {
            boom(
                stage,
                a.theta,
                a.y,
                matches!(a.sweep, Sweep::Astrolabe { .. }),
                time,
                out,
            );
        }
    }
    for p in &course.platforms {
        if p.kind == PlatformKind::Bridge && p.down < 1.0 && near(p.home.y_max, 4.0) {
            draw_bridge(stage, p, out);
        }
    }
    for w in &course.waves {
        draw_wave(stage, w, out, lights);
    }
}

/// The arm that carries a moving grapple point.
fn boom(stage: &Stage, theta: f32, y: f32, astrolabe: bool, time: f32, out: &mut FrameData) {
    let base = frame_at(theta, world_at(&stage.profile, theta, y, 0.0));
    let mut add = |prim, at: Vec3, size: Vec3, turn: Quat, mat, rgb: [f32; 3]| {
        out.part(
            prim,
            LocalInstance::new(base * place(at, size, turn), mat, rgb, 0.0),
        );
    };
    let v = Vec3::new;
    let id = Quat::IDENTITY;
    let brass = [1.35; 3];
    add(
        Prim::Box,
        v(0.0, 1.18, 0.9),
        v(0.42, 0.34, 2.6),
        id,
        Mat::Brass,
        brass,
    );
    add(
        Prim::Box,
        v(0.0, 0.72, PLAY_OFFSET),
        v(0.14, 0.9, 0.14),
        id,
        Mat::Iron,
        [0.3; 3],
    );
    let tail = Quat::from_rotation_x(-0.6);
    add(
        Prim::Box,
        v(0.0, 1.75, 0.4),
        v(0.16, 0.16, 1.7),
        tail,
        Mat::Iron,
        [0.3; 3],
    );
    if astrolabe {
        // Nested rings, turning on their own business.
        for (k, d) in [1.9, 1.35].into_iter().enumerate() {
            let spin = Quat::from_rotation_y(time * (0.9 + 0.5 * k as f32) + k as f32)
                * Quat::from_rotation_z(time * 0.7);
            add(
                Prim::Gear,
                v(0.0, 2.5, 0.9),
                v(d, d, 0.10),
                spin,
                Mat::Brass,
                brass,
            );
        }
    }
}

fn draw_hoist(stage: &Stage, h: &Hoist, out: &mut FrameData) {
    let profile = &stage.profile;
    // The angle of whatever rides it, so bells stop the works as well.
    let r = profile.radius_at(h.y) + PLAY_OFFSET;
    let rider = stage.course.platforms.iter().find(|p| {
        matches!(p.kind, PlatformKind::Orbit { period, .. } if period == h.period)
            && delta_theta(p.home.theta, h.theta).abs() < 1e-4
            && p.home.y_max == h.y
    });
    let a = rider.map_or(0.0, |p| {
        let dx = delta_theta(h.theta, p.aabb.theta) * r / h.rx.max(0.1);
        ((p.aabb.y_max - h.y) / h.ry.max(0.1)).atan2(dx)
    });
    if h.gear {
        let hub = frame_at(h.theta, world_at(profile, h.theta, h.y, 0.0));
        let mut add = |prim, at: Vec3, size: Vec3, turn: Quat, mat, rgb: [f32; 3]| {
            out.part(
                prim,
                LocalInstance::new(hub * place(at, size, turn), mat, rgb, 0.0),
            );
        };
        let spin = Quat::from_rotation_z(a);
        let d = h.rx * 1.72;
        let v = Vec3::new;
        add(
            Prim::Gear,
            v(0.0, 0.0, 0.62),
            v(d, d, 0.42),
            spin,
            Mat::Brass,
            [1.1; 3],
        );
        add(
            Prim::Gear,
            v(0.0, 0.0, 0.92),
            v(d * 0.62, d * 0.62, 0.3),
            spin,
            Mat::Iron,
            [0.30; 3],
        );
        // Spokes out to the footholds.
        for k in 0..5 {
            let turn = Quat::from_rotation_z(a + TAU * k as f32 / 5.0);
            let at = turn * Vec3::X * h.rx * 0.62 + Vec3::Z * 0.95;
            add(
                Prim::Box,
                at,
                v(h.rx * 0.8, 0.26, 0.3),
                turn,
                Mat::Iron,
                [0.34; 3],
            );
        }
        return;
    }
    // Endless chain round the loop the buckets follow.
    let n = 22;
    let point = |k: u32| {
        let a = TAU * k as f32 / n as f32;
        world_at(
            profile,
            h.theta + h.rx * a.cos() / r,
            h.y + (h.ry + 0.1) * a.sin(),
            0.75,
        )
    };
    let iron = Vec3::new(0.085, 0.075, 0.066).extend(1.0);
    for k in 0..n {
        out.beam(RibbonKind::Chain, point(k), point(k + 1), 0.085, iron);
    }
}

/// A walkway folded up against the wall, or part way through its fall.
fn draw_bridge(stage: &Stage, p: &Platform, out: &mut FrameData) {
    let hinge = p.home.theta - p.home.half_theta;
    let r = stage.profile.radius_at(p.home.y_max) + PLAY_OFFSET;
    let len = p.home.half_theta * 2.0 * r;
    let base = frame_at(hinge, world_at(&stage.profile, hinge, p.home.y_max, 0.0));
    // Accelerates as it falls, like anything heavy.
    let turn = Quat::from_rotation_z((1.0 - p.down * p.down) * PI * 0.5);
    let n = 4;
    for k in 0..n {
        let x = len * (k as f32 + 0.5) / n as f32;
        for (z, w, rgb) in [(0.55, 1.0, 0.24), (1.35, 0.30, 0.40)] {
            let at = turn * Vec3::new(x, -0.12, 0.0) + Vec3::Z * z;
            let size = Vec3::new(len / n as f32 - 0.08, 0.22, w);
            let m = base * place(at, size, turn);
            out.part(Prim::Box, LocalInstance::new(m, Mat::Iron, [rgb; 3], 0.0));
        }
    }
}

/// Golden ring rolling out both ways from a struck bell.
fn draw_wave(stage: &Stage, w: &Wave, out: &mut FrameData, lights: &mut Vec<(Vec3, f32, Vec3)>) {
    let profile = &stage.profile;
    let f = w.front();
    let fade = (1.0 - f / w.reach).powf(0.6);
    for s in [-1.0, 1.0] {
        let at = |a: f32, y: f32| world_at(profile, w.theta + s * a, w.y + y, PLAY_OFFSET + 0.5);
        let bright = (GOLD * 2.0 * fade).extend(1.0);
        // A tall, bowed front...
        let bow = |k: i32| {
            let y = k as f32 * 1.6;
            at((f - 0.012 * (k * k) as f32).max(0.0), y)
        };
        for k in -4..4 {
            out.beam(RibbonKind::Beam, bow(k), bow(k + 1), 0.16, bright);
        }
        // ...trailing its own echo.
        for k in 1..5 {
            let lag = (f - 0.05 * k as f32).max(0.0);
            let c = (GOLD * 0.7 * fade / k as f32).extend(1.0);
            out.beam(RibbonKind::Beam, at(lag, -4.6), at(lag, 4.6), 0.07, c);
        }
        lights.push((at(f, 0.0), 7.0, GOLD * 6.0 * fade));
    }
}

fn draw_prop(
    stage: &Stage,
    p: &Prop,
    time: f32,
    out: &mut FrameData,
    lights: &mut Vec<(Vec3, f32, Vec3)>,
) {
    let profile = &stage.profile;
    let palette = &stage.palette;
    let at = world_at(profile, p.theta, p.y, PLAY_OFFSET);
    let base = frame_at(p.theta, at);
    let away = radial(p.theta);
    let v = Vec3::new;
    let id = Quat::IDENTITY;
    let glow = |out: &mut FrameData, pos: Vec3, size: f32, c: Vec3| {
        out.sprites
            .push(Sprite::new(SpriteKind::Glow, pos, size, c.extend(0.0)));
    };
    match p.kind {
        PropKind::Bell { .. } => {
            // Swings from its bracket, a metre above its middle.
            let hang = base
                * Mat4::from_translation(Vec3::Y * 0.95)
                * Mat4::from_rotation_z(p.sway)
                * Mat4::from_translation(Vec3::Y * -0.95);
            let hum = (1.0 - p.since / 2.5).max(0.0);
            let bronze = [1.5 + hum, 1.35 + hum * 0.8, 1.1];
            let mut part = |prim, m: Mat4, mat, rgb: [f32; 3], e: f32| {
                out.part(prim, LocalInstance::new(hang * m, mat, rgb, e));
            };
            part(
                Prim::Bell,
                place(Vec3::ZERO, v(1.7, 1.7, 1.7), id),
                Mat::Brass,
                bronze,
                0.0,
            );
            part(
                Prim::Box,
                place(v(0.0, 0.86, 0.0), v(0.22, 0.3, 0.22), id),
                Mat::Iron,
                [0.3; 3],
                0.0,
            );
            let tongue = Quat::from_rotation_z(-p.sway * 1.6);
            part(
                Prim::Sphere,
                place(tongue * v(0.0, -0.82, 0.0), Vec3::splat(0.34), id),
                Mat::Iron,
                [0.35; 3],
                0.0,
            );
            glow(out, at, 1.5, GOLD * (0.10 + 0.8 * hum));
            lights.push((at + away * 0.8, 5.0, GOLD * (0.8 + 5.0 * hum)));
        }
        PropKind::Window { .. } => {
            let c = palette.accent2;
            let flash = (1.0 - p.since / 0.6).max(0.0);
            let pulse = 0.8 + 0.2 * (time * 2.1 + p.theta * 5.0).sin();
            glow(out, at, 2.6, c * (0.14 * pulse + flash));
            out.sprites.push(Sprite::new(
                SpriteKind::Ring,
                at,
                1.5 + 0.10 * (time * 3.0).sin() + flash * 2.0,
                (c * (0.45 * pulse + 2.0 * flash)).extend(0.0),
            ));
            lights.push((at + away * 0.5, 7.0, c * (2.4 * pulse + 9.0 * flash)));
        }
        PropKind::Door { .. } => {
            let lamp = world_at(profile, p.theta, p.y + 3.1, 0.8);
            let pulse = 0.85 + 0.15 * (time * 2.0).sin();
            glow(out, lamp, 0.7, palette.accent2 * 0.5 * pulse);
            lights.push((lamp + away * 0.4, 5.5, palette.accent2 * 2.6 * pulse));
        }
        PropKind::Pylon => {
            let c = Vec3::new(0.40, 0.82, 1.0);
            let ready = smoothstep(0.0, 0.5, p.since);
            let pulse = 0.75 + 0.25 * (time * 5.0 + p.y).sin();
            let m = base * place(Vec3::ZERO, Vec3::splat(0.52), id);
            out.part(
                Prim::Sphere,
                LocalInstance::new(m, Mat::Emissive, c.to_array(), 5.0 * pulse * ready + 0.4),
            );
            glow(out, at, 1.5, c * 0.6 * pulse * ready);
            // Restless arcs to its own cage.
            let mut rng = Rng::new((time * 18.0) as u64 * 31 + (p.y * 10.0) as u64);
            for _ in 0..2 {
                let a = rng.range(0.0, TAU);
                let rim = at + tangent(p.theta) * a.cos() * 0.85 + Vec3::Y * a.sin() * 0.85;
                out.beam(
                    RibbonKind::Beam,
                    at,
                    rim,
                    0.05,
                    (c * 1.8 * ready).extend(1.0),
                );
            }
            lights.push((at + away * 0.4, 5.5, c * 3.4 * pulse * ready));
        }
        PropKind::Chain { len } => {
            // Bends more toward its loose end.
            let n = 9;
            let point = |k: i32| {
                let f = k as f32 / n as f32;
                let idle = (time * 0.9 + p.theta * 7.0).sin() * 0.05;
                let bend = (p.sway + idle) * f.powf(1.4);
                at + tangent(p.theta) * bend.sin() * len * f - Vec3::Y * bend.cos() * len * f
            };
            let iron = Vec3::new(0.20, 0.145, 0.08).extend(1.0);
            for k in 0..n {
                out.beam(RibbonKind::Chain, point(k), point(k + 1), 0.11, iron);
            }
            // A smoking censer for a weight.
            let end = point(n);
            let m = Mat4::from_translation(end) * Mat4::from_rotation_z(p.sway);
            out.part(
                Prim::Bell,
                LocalInstance::new(
                    m * place(Vec3::ZERO, Vec3::splat(0.62), id),
                    Mat::Brass,
                    [1.5; 3],
                    0.0,
                ),
            );
            let hot = palette.accent;
            glow(out, end - Vec3::Y * 0.25, 0.7, hot * 0.8);
            lights.push((end + away * 0.4, 4.0, hot * 1.6));
        }
        PropKind::Plume { half, h, lean, .. } => {
            let bent = p.is_deflected(stage.course.time);
            let push = if bent { lean.signum() } else { 0.0 };
            let n = 16;
            for k in 0..n {
                let f = (k as f32 / n as f32 + time * 0.85).fract();
                let wob = (time * 5.0 + k as f32 * 2.3).sin() * half * 0.45;
                // Louvres throw the jet over before it can climb.
                let x = wob + push * f * h * 0.55;
                let y = f * h * if bent { 0.55 } else { 1.0 };
                let pos = at + tangent(p.theta) * x + Vec3::Y * y;
                let a = 0.34 * (1.0 - f).sqrt() * smoothstep(0.0, 0.08, f);
                let c = Vec3::new(0.60, 0.58, 0.56).lerp(palette.accent, 0.22 * (1.0 - f));
                out.sprites.push(Sprite::new(
                    SpriteKind::Smoke,
                    pos,
                    half * (0.55 + 0.7 * f),
                    (c * a).extend(a),
                ));
            }
            for s in [-1.0, 0.0, 1.0] {
                let turn = Quat::from_rotation_z(if bent { -push * 0.95 } else { 1.35 });
                let m = base
                    * place(
                        v(s * half * 0.7, 0.05, 0.0),
                        v(half * 0.62, 0.07, 1.36),
                        turn,
                    );
                out.part(Prim::Box, LocalInstance::new(m, Mat::Brass, [1.4; 3], 0.0));
            }
            lights.push((at + Vec3::Y * 0.6 + away * 0.4, 4.5, palette.accent * 1.8));
        }
        PropKind::Pin { .. } if !p.used => {
            let hit = (1.0 - p.since / 0.3).max(0.0);
            let bronze = Vec3::new(1.0, 0.55, 0.18);
            let turn = Quat::from_rotation_z(time * 0.4);
            let m = base * place(Vec3::ZERO, v(0.8, 0.8, 0.3), turn);
            out.part(Prim::Gear, LocalInstance::new(m, Mat::Brass, [1.8; 3], 0.0));
            let m = base * place(Vec3::ZERO, Vec3::splat(0.36), id);
            out.part(
                Prim::Sphere,
                LocalInstance::new(m, Mat::Emissive, bronze.to_array(), 4.0 + 8.0 * hit),
            );
            glow(out, at, 1.2, bronze * (0.5 + hit));
            lights.push((at + away * 0.5, 5.0, bronze * 3.0));
        }
        PropKind::Ember if !p.used => {
            let bob = Vec3::Y * (time * 2.0 + p.theta * 9.0).sin() * 0.12;
            let c = Vec3::new(1.0, 0.46, 0.14);
            let turn = Quat::from_rotation_y(time * 1.6);
            for s in [0.0, PI] {
                let half = Quat::from_rotation_x(s);
                let m = Mat4::from_translation(at + bob)
                    * place(
                        turn * half * (Vec3::Y * 0.17),
                        v(0.30, 0.34, 0.30),
                        turn * half,
                    );
                out.part(
                    Prim::Spire,
                    LocalInstance::new(m, Mat::Emissive, c.to_array(), 3.2),
                );
            }
            glow(out, at + bob, 1.0, c * 0.7);
            ember_sparks(at + bob + away * 0.1, time, p.theta * 9.0, 1.0, out);
            lights.push((at + bob + away * 0.4, 5.0, c * 3.0));
        }
        PropKind::Keyway { push } => {
            // The key turns with the tower, and points the way otherwise.
            let turn = Quat::from_rotation_z(-stage.course.turn * 3.0);
            let wall = frame_at(p.theta, world_at(profile, p.theta, p.y, 0.35));
            let mut part = |prim, m: Mat4, mat, rgb: [f32; 3], e: f32| {
                out.part(prim, LocalInstance::new(wall * m, mat, rgb, e));
            };
            part(
                Prim::Gear,
                place(Vec3::ZERO, v(2.0, 2.0, 0.30), turn),
                Mat::Brass,
                [1.5; 3],
                0.0,
            );
            part(
                Prim::Box,
                place(Vec3::ZERO, v(0.30, 1.7, 0.5), turn),
                Mat::Brass,
                [1.8; 3],
                0.0,
            );
            let c = Vec3::new(1.0, 0.74, 0.32);
            let mut beat = 0.0;
            // Three arrowheads running the way to push, one after another.
            for k in 0..3 {
                let run = (time * 1.5 - k as f32 * 0.22).rem_euclid(1.0);
                let lit = (1.0 - (run - 0.2).abs() * 3.0).max(0.0);
                beat = f32::max(beat, lit);
                for y in [0.28f32, -0.28] {
                    let tilt = Quat::from_rotation_z(-push * y.signum() * 0.85);
                    let at = v(push * (1.65 + 0.72 * k as f32), y, 0.1);
                    let m = place(at, v(0.80, 0.16, 0.16), tilt);
                    part(Prim::Box, m, Mat::Emissive, c.to_array(), 0.7 + 3.4 * lit);
                }
            }
            glow(out, at, 1.8, c * 0.16 * beat);
            lights.push((at, 6.0, c * 2.2 * beat));
        }
        PropKind::Pin { .. } | PropKind::Ember | PropKind::Facade { .. } => {}
    }
}

/// Sparks off an ember: up for a real one (`way` = 1), as heat goes.
pub fn ember_sparks(at: Vec3, time: f32, seed: f32, way: f32, out: &mut FrameData) {
    let c = Vec3::new(1.0, 0.46, 0.14);
    for k in 0..5 {
        let k = k as f32;
        let f = (time * 0.55 + seed + k * 0.2).fract();
        let a = seed * 3.0 + k * 2.4 + f * 2.5;
        let drift = Vec3::new(a.sin(), 0.0, a.cos()) * (0.10 + 0.14 * f);
        let pos = at + drift + Vec3::Y * way * (0.12 + 1.15 * f);
        let glow = c * 3.0 * (1.0 - f) * smoothstep(0.0, 0.15, f);
        out.sprites.push(Sprite::new(
            SpriteKind::Glow,
            pos,
            0.075 * (1.0 - 0.5 * f),
            glow.extend(0.0),
        ));
    }
}

/// Statue parts for gargoyle ledges, which may be trembling or falling.
pub fn draw_statue(stage: &Stage, p: &Platform, y: f32, tremble: f32, out: &mut FrameData) {
    let theta = p.aabb.theta + tremble;
    let r = stage.profile.radius_at(p.home.y_max);
    let pos = crate::math::cylindrical::to_world(theta, y, r);
    let hot = stage.palette.accent.to_array();
    let width = p.home.half_theta * 2.0 * (r + PLAY_OFFSET);
    let glow = 0.8 + 6.0 * p.stress();
    gargoyle(frame_at(theta, pos), width, hot, glow, &mut |prim, inst| {
        out.part(prim, inst);
    });
}

/// Extra meshes for the platforms whose kind or look is new, in the same
/// frame as [`stage_view`](crate::game::stage_view)'s ledges: `add` takes arc
/// offset, span, bottom, top, inner, outer, bevel, material, tint and glow.
/// Returns false for anything it does not draw.
#[allow(clippy::type_complexity)]
pub fn ledge(
    p: &Platform,
    (span, h, r): (f32, f32, f32),
    rng: &mut Rng,
    add: &mut dyn FnMut(f32, f32, f32, f32, f32, f32, f32, Mat, [f32; 3], f32),
) -> bool {
    let d = LEDGE_DEPTH + p.jut;
    let m = |x: f32| x / r;
    match (p.kind, p.look) {
        // Drawn as a statue instead.
        (_, Look::Gargoyle) => {}
        (_, Look::Buttress) => {
            // Stone coping over open tracery, sheared to its slope later.
            add(
                0.0,
                span,
                -0.14,
                0.0,
                ROOT,
                d - 0.02,
                0.0,
                Mat::Grating,
                [2.2; 3],
                0.0,
            );
            add(
                0.0,
                span,
                -0.20,
                0.05,
                d - 0.30,
                d + 0.08,
                0.05,
                Mat::Ledge,
                [1.7; 3],
                0.0,
            );
            add(
                0.0,
                span,
                -h,
                -0.18,
                d - 0.12,
                d - 0.02,
                0.0,
                Mat::Grating,
                [1.8; 3],
                0.0,
            );
            add(
                0.0,
                span,
                -h - 0.16,
                -h + 0.04,
                d - 0.30,
                d + 0.04,
                0.05,
                Mat::Ledge,
                [1.4; 3],
                0.0,
            );
            let n = (span * r / 2.2).round().max(2.0) as u32;
            for i in 0..=n {
                let t = (span - m(0.34)) * i as f32 / n as f32;
                add(
                    t,
                    m(0.34),
                    -h - 0.1,
                    0.03,
                    ROOT,
                    d + 0.02,
                    0.05,
                    Mat::Ledge,
                    [1.4; 3],
                    0.0,
                );
                // Fliers reaching back and down to the wall.
                add(
                    t + m(0.05),
                    m(0.24),
                    -h - 0.9,
                    -h,
                    ROOT,
                    1.2,
                    0.05,
                    Mat::Ledge,
                    [1.1; 3],
                    0.0,
                );
                add(
                    t + m(0.05),
                    m(0.24),
                    -h - 1.7,
                    -h - 0.9,
                    ROOT,
                    0.45,
                    0.05,
                    Mat::Ledge,
                    [1.0; 3],
                    0.0,
                );
            }
        }
        (PlatformKind::Piston { .. }, _) => {
            // Two or three ashlars in an iron cradle.
            let n = (span * r / 1.2).round().max(2.0) as u32;
            for i in 0..n {
                let w = span / n as f32;
                let out = d - rng.range(0.0, 0.12);
                add(
                    w * i as f32 + m(0.03),
                    w - m(0.06),
                    -h,
                    0.0,
                    -0.3,
                    out,
                    0.09,
                    Mat::Ledge,
                    [1.75, 1.65, 1.5],
                    0.0,
                );
            }
            add(
                0.0,
                span,
                -0.36,
                -0.20,
                -0.3,
                d + 0.06,
                0.03,
                Mat::Iron,
                [2.2; 3],
                0.0,
            );
        }
        (PlatformKind::Orbit { .. }, Look::Bucket) => {
            add(
                0.0,
                span,
                -0.10,
                0.0,
                0.3,
                d - 0.1,
                0.0,
                Mat::Grating,
                [2.0; 3],
                0.0,
            );
            add(
                0.0,
                span,
                -1.15,
                -0.95,
                0.4,
                d - 0.2,
                0.05,
                Mat::Iron,
                [1.4; 3],
                0.0,
            );
            // Slag slopping behind the bars.
            add(
                m(0.1),
                span - m(0.2),
                -0.9,
                -0.30,
                0.5,
                d - 0.3,
                0.0,
                Mat::Emissive,
                [1.0, 0.34, 0.06],
                2.6,
            );
            add(
                0.0,
                span,
                -0.95,
                -0.12,
                d - 0.2,
                d - 0.08,
                0.0,
                Mat::Grating,
                [1.9; 3],
                0.0,
            );
            add(
                0.0,
                span,
                -0.16,
                0.02,
                d - 0.14,
                d + 0.05,
                0.03,
                Mat::Brass,
                [1.6; 3],
                0.0,
            );
            for t in [0.0, span - m(0.14)] {
                add(
                    t,
                    m(0.14),
                    -1.15,
                    0.02,
                    0.3,
                    d,
                    0.03,
                    Mat::Iron,
                    [1.6; 3],
                    0.0,
                );
            }
        }
        (PlatformKind::Orbit { .. }, _) => {
            add(
                0.0,
                span,
                -0.16,
                0.0,
                0.5,
                d,
                0.04,
                Mat::Brass,
                [1.7; 3],
                0.0,
            );
            add(
                span * 0.12,
                span * 0.76,
                -0.50,
                -0.14,
                0.7,
                d - 0.1,
                0.06,
                Mat::Iron,
                [1.8; 3],
                0.0,
            );
        }
        (PlatformKind::Tilt { sprung, .. }, _) => {
            add(
                0.0,
                span,
                -0.12,
                0.0,
                0.3,
                d - 0.02,
                0.0,
                Mat::Grating,
                [2.2; 3],
                0.0,
            );
            add(
                0.0,
                span,
                -0.40,
                0.02,
                d - 0.16,
                d + 0.04,
                0.03,
                Mat::Iron,
                [1.9; 3],
                0.0,
            );
            add(
                0.0,
                span,
                -0.40,
                -0.14,
                0.3,
                0.5,
                0.03,
                Mat::Iron,
                [1.6; 3],
                0.0,
            );
            let n = (span * r / 1.1).round().max(3.0) as u32;
            for i in 0..=n {
                let t = (span - m(0.12)) * i as f32 / n as f32;
                add(
                    t,
                    m(0.12),
                    -0.36,
                    -0.02,
                    0.3,
                    d,
                    0.02,
                    Mat::Iron,
                    [1.5; 3],
                    0.0,
                );
            }
            if sprung {
                // Brass weights and lit pads: land here, hard.
                for t in [m(0.1), span - m(1.3)] {
                    add(
                        t,
                        m(1.2),
                        -0.95,
                        -0.40,
                        0.5,
                        d - 0.2,
                        0.08,
                        Mat::Brass,
                        [1.3; 3],
                        0.0,
                    );
                    add(
                        t,
                        m(1.2),
                        -0.02,
                        0.03,
                        d - 0.55,
                        d - 0.25,
                        0.0,
                        Mat::Emissive,
                        [1.0, 0.62, 0.16],
                        2.6,
                    );
                }
            }
        }
        (PlatformKind::Hatch { .. }, _) => {
            add(
                0.0,
                span,
                -h,
                -0.10,
                0.0,
                d - 0.05,
                0.08,
                Mat::Iron,
                [1.4; 3],
                0.0,
            );
            add(
                m(0.12),
                span - m(0.24),
                -0.12,
                0.0,
                0.2,
                d,
                0.05,
                Mat::Brass,
                [1.9, 1.35, 1.0],
                0.0,
            );
            // Slots that show the pressure building.
            let n = 4;
            for i in 0..n {
                let t = span * (i as f32 + 0.5) / n as f32;
                add(
                    t - m(0.16),
                    m(0.32),
                    -h + 0.12,
                    -0.16,
                    d - 0.1,
                    d + 0.01,
                    0.0,
                    Mat::Emissive,
                    [1.0, 0.40, 0.10],
                    2.2,
                );
            }
            for t in [0.0, span - m(0.2)] {
                add(
                    t,
                    m(0.2),
                    -h - 0.06,
                    0.05,
                    0.0,
                    d + 0.08,
                    0.04,
                    Mat::Brass,
                    [1.5; 3],
                    0.0,
                );
            }
        }
        (PlatformKind::Bridge, _) => {
            add(
                0.0,
                span,
                -0.10,
                0.0,
                0.05,
                d - 0.02,
                0.0,
                Mat::Grating,
                [2.2; 3],
                0.0,
            );
            add(
                0.0,
                span,
                -0.26,
                0.02,
                d - 0.14,
                d + 0.05,
                0.03,
                Mat::Iron,
                [2.0; 3],
                0.0,
            );
            add(
                0.0,
                span,
                -0.26,
                0.02,
                0.05,
                0.20,
                0.03,
                Mat::Iron,
                [1.8; 3],
                0.0,
            );
            let n = (span * r / 1.0).round().max(2.0) as u32;
            for i in 0..=n {
                let t = (span - m(0.10)) * i as f32 / n as f32;
                add(
                    t,
                    m(0.10),
                    -0.22,
                    0.0,
                    0.05,
                    d,
                    0.02,
                    Mat::Iron,
                    [1.6; 3],
                    0.0,
                );
            }
        }
        (PlatformKind::Shard { .. }, _) => {
            add(
                0.0,
                span * 0.58,
                -h,
                0.0,
                0.2,
                d - 0.1,
                0.10,
                Mat::Cracked,
                [1.5, 1.4, 1.3],
                0.0,
            );
            add(
                span * 0.60,
                span * 0.40,
                -h * 0.8,
                -0.03,
                0.3,
                d - 0.3,
                0.10,
                Mat::Cracked,
                [1.4, 1.3, 1.2],
                0.0,
            );
        }
        (PlatformKind::Slab, _) => {
            add(
                0.0,
                span,
                -h * 0.8,
                0.0,
                ROOT,
                d,
                0.08,
                Mat::Cracked,
                [1.5, 1.4, 1.3],
                0.0,
            );
            for t in [0.0, span - m(0.12)] {
                add(
                    t,
                    m(0.12),
                    -h,
                    0.03,
                    ROOT,
                    d + 0.06,
                    0.03,
                    Mat::Iron,
                    [1.8; 3],
                    0.0,
                );
            }
        }
        _ => return false,
    }
    true
}
