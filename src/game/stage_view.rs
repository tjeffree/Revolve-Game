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
use crate::game::architecture::{DEEPEST, Site, Wreckage, build_tower};
use crate::game::feature_view::{self, FeatureMeshes};
use crate::game::physics::{PLAY_OFFSET, play_radius};
use crate::game::platforms::{Hazard, HazardKind, Look, Platform, PlatformKind, Sweep};
use crate::game::props::PropKind;
use crate::game::stage::Stage;
use crate::game::warden_view;
use crate::math::cylindrical::{CylAabb, CylPos, TowerProfile, delta_theta, radial, tangent};
use crate::math::rng::Rng;
use crate::math::{lerp, smoothstep};
use glam::{Mat4, Quat, Vec3, Vec4};
use std::f32::consts::TAU;

/// Outer edge of ledges, measured from the tower wall.
pub const LEDGE_DEPTH: f32 = 2.30;
/// The one colour that means "jump up through here", on every stratum.
const ARROW: Vec3 = Vec3::new(0.42, 1.0, 0.66);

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
    features: FeatureMeshes,
    wreckage: Wreckage,
}

/// How far fixed ledges reach into the wall, wherever it is set back to.
const ROOT: f32 = -DEEPEST - 0.15;

/// Room that wreckage must leave round anything the player uses.
fn keep_clear(stage: &Stage) -> Vec<CylAabb> {
    let c = &stage.course;
    let mut out: Vec<CylAabb> = c
        .platforms
        .iter()
        .filter(|p| !p.terrace)
        .map(|p| p.home)
        .collect();
    let r = |y: f32| play_radius(&stage.profile, y);
    out.extend(c.props.iter().map(|p| p.area(r(p.y))));
    out.extend(
        stage
            .hoists
            .iter()
            .map(|h| CylAabb::new(h.theta, h.rx / r(h.y), h.y - h.ry, h.y + h.ry)),
    );
    let ring = |y0, y1| CylAabb::new(0.0, std::f32::consts::PI, y0, y1);
    out.extend(stage.drums.iter().map(|d| ring(d.y0, d.y1)));
    out.extend(c.anchors.iter().map(|a| match a.sweep {
        Sweep::Astrolabe { .. } => ring(a.y - 1.0, a.y + 2.0),
        _ => CylAabb::new(a.theta, 1.0 / r(a.y), a.y - 1.0, a.y + 1.0),
    }));
    let floors = c.platforms.iter().filter(|p| p.terrace);
    out.extend(floors.map(|p| ring(p.home.y_min, p.home.y_max + 0.5)));
    out.extend(fixtures(stage));
    if stage.def.warden.is_some() {
        // The rails a Warden runs on.
        let y = stage.height;
        out.extend([ring(y + 0.7, y + 1.4), ring(y + 4.4, y + 5.2)]);
    }
    out
}

/// Things with a doorway or a front that has to be seen whole.
fn fixtures(stage: &Stage) -> Vec<CylAabb> {
    let r = |y: f32| play_radius(&stage.profile, y);
    let at = |theta: f32, half: f32, y0: f32, y1: f32| CylAabb::new(theta, half / r(y0), y0, y1);
    let mut out: Vec<CylAabb> = stage
        .shrines
        .iter()
        .map(|s| at(s.theta, 1.35, s.y, s.y + 3.4))
        .collect();
    out.push(at(stage.gate, 1.95, stage.height, stage.height + 5.6));
    out.extend(stage.mooring.map(|m| at(m.theta, 1.2, m.y, m.y + 4.0)));
    out.extend(stage.course.props.iter().filter_map(|p| match p.kind {
        PropKind::Door { .. } => Some(at(p.theta, 1.45, p.y, p.y + 3.2)),
        PropKind::Window { .. } => Some(at(p.theta, 1.9, p.y - 2.3, p.y + 2.9)),
        _ => None,
    }));
    out
}

/// Build all geometry for a stage. Heavy; runs off the main thread.
pub fn build(stage: &Stage) -> (StageGeometry, StageView) {
    let mut geo = StageGeometry::default();
    let mut lights = Vec::new();
    let profile = &stage.profile;
    let site = Site {
        profile,
        height: stage.height,
        decor: &stage.def.decor,
        masonry: &stage.def.masonry,
        palette: &stage.palette,
        seed: stage.seed,
        keep_clear: keep_clear(stage),
        fixtures: fixtures(stage),
    };
    let wreckage = build_tower(&site, &mut geo, &mut lights);
    let features = feature_view::build(stage, &mut geo);
    warden_view::bake(stage, &mut geo);

    let mut mesh_of = Vec::with_capacity(stage.course.platforms.len());
    for (i, p) in stage.course.platforms.iter().enumerate() {
        let b = &p.home;
        let near = neighbours(&geo.placed, p);
        let mut fixed = geo.start();
        rails(&mut fixed, p, profile);
        if p.terrace {
            let start = b.theta - b.half_theta;
            let radius = |y: f32| profile.radius_at(y);
            ledge(&mut fixed, p, start, b.y_max, i as u64, radius);
            mesh_of.push(None);
        } else if matches!(p.kind, PlatformKind::Static | PlatformKind::Wall) {
            // Never moves up or down, so it can follow the wall exactly; but
            // it may be held while the tower turns, so it is still placed.
            let (level, span) = (b.y_max, b.half_theta * 2.0);
            let radius = |y: f32| profile.radius_at(level + y);
            let mut m = MeshBuilder::cylindrical();
            m.around = near;
            let start = p.surface(b.theta - b.half_theta) - level;
            ledge(&mut m, p, -b.half_theta, start, i as u64, radius);
            if p.rise() != 0.0 {
                m.shear(0, -b.half_theta, span, p.rise(), radius);
            }
            mesh_of.push(Some(geo.dynamic.len()));
            geo.dynamic.push(m);
        } else {
            // Moving meshes are built around theta 0 / y 0 at a fixed radius
            // and placed by their instance.
            let r = profile.radius_at(b.y_max);
            let mut m = MeshBuilder::cylindrical();
            m.around = near;
            ledge(&mut m, p, -b.half_theta, 0.0, i as u64, |_| r);
            mesh_of.push(Some(geo.dynamic.len()));
            geo.dynamic.push(m);
        }
        geo.add(fixed, b.y_min - 3.0, b.y_max + 3.0);
    }

    for a in &stage.course.anchors {
        // Cranes and astrolabes carry theirs on an arm.
        if a.sweep != Sweep::Fixed {
            continue;
        }
        let r = profile.radius_at(a.y);
        let mut m = geo.start();
        for (w, y0, y1, out) in [(0.34, 0.50, 0.80, 1.55), (0.22, -0.9, 0.50, 0.55)] {
            m.cyl_box(
                &CylBox::new(a.theta - w * 0.5 / r, w / r, a.y + y0, a.y + y1, -0.2, out)
                    .bevel(0.05)
                    .mats(Mat::Brass, Mat::Brass),
                profile,
            );
        }
        geo.add(m, a.y - 1.0, a.y + 1.0);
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
            features,
            wreckage,
        },
    )
}

/// What stands near a ledge, in the ledge's own terms: from its middle and its
/// top. One that travels round the tower will pass everything at its height.
fn neighbours(placed: &[CylBox], p: &Platform) -> Vec<CylBox> {
    let b = &p.home;
    let stays = matches!(p.kind, PlatformKind::Static | PlatformKind::Wall);
    let close = |c: &&CylBox| c.y1 > b.y_min - 3.0 && c.y0 < b.y_max + 1.0;
    let shift = |c: &CylBox| {
        let mut c = *c;
        (c.y0, c.y1) = (c.y0 - b.y_max, c.y1 - b.y_max);
        c.theta0 -= b.theta;
        if !stays {
            c.span = TAU;
        }
        c
    };
    placed.iter().filter(close).map(shift).collect()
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
    let h = p.thickness();
    let r = radius(top) + PLAY_OFFSET;
    let ring = p.home.is_full_ring();
    let mut rng = Rng::new(seed ^ 0x1ED6E);
    let mut plain = |t0: f32, sp, y0: f32, y1: f32, inner, outer, bevel, mat, rgb, glow| {
        m.cyl_box_at(
            &CylBox::new(start + t0, sp, top + y0, top + y1, inner, outer)
                .bevel(bevel)
                .mats(mat, mat)
                .color(rgb, glow),
            radius,
        );
    };
    if feature_view::ledge(p, (span, h, r), &mut rng, &mut plain) {
        if p.look != Look::Gargoyle {
            arrows(m, (start, span), top - h, r, radius);
        } else {
            arrows(m, (start, span), top - h - 1.5, r, radius);
        }
        return;
    }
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
    let grating = (Mat::Grating, Mat::Grating);
    let pale = [1.45; 3];
    let d = LEDGE_DEPTH + p.jut;

    match p.kind {
        // A grate: thin rims around a deck and front you can see through.
        PlatformKind::Static if !p.solid => {
            add(
                0.0,
                span,
                -h,
                -0.10,
                d - 0.10,
                d,
                0.0,
                grating,
                [2.0; 3],
                0.0,
            );
            add(
                0.0,
                span,
                -0.10,
                0.0,
                0.0,
                d - 0.02,
                0.0,
                grating,
                [2.2; 3],
                0.0,
            );
            for (y0, y1, rgb) in [(-0.12, 0.02, 2.5), (-h - 0.05, -h + 0.05, 1.7)] {
                add(
                    0.0,
                    span,
                    y0,
                    y1,
                    d - 0.12,
                    d + 0.06,
                    0.03,
                    iron,
                    [rgb; 3],
                    0.0,
                );
            }
            if !ring {
                let n = ((span * r) / 1.7).round().max(1.0) as u32;
                let w = 0.10 / r;
                for i in 0..=n {
                    let t = (span - w) * i as f32 / n as f32;
                    add(t, w, -h, 0.0, 0.0, d + 0.04, 0.03, iron, [1.7; 3], 0.0);
                }
            }
        }
        PlatformKind::Static => {
            add(0.0, span, -h, 0.0, ROOT, d, 0.10, stone, pale, 0.0);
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
            add(
                0.0,
                span,
                -h,
                -0.10,
                d - 0.12,
                d,
                0.0,
                grating,
                [2.0; 3],
                0.0,
            );
            add(
                0.0,
                span,
                -0.12,
                0.0,
                0.1,
                d - 0.02,
                0.0,
                grating,
                [2.2; 3],
                0.0,
            );
            add(
                0.0,
                span,
                -h - 0.04,
                -h + 0.06,
                d - 0.12,
                d + 0.05,
                0.03,
                iron,
                [1.7; 3],
                0.0,
            );
            let w = 0.42 / r;
            for t in [0.0, span - w] {
                add(t, w, -h, 0.0, 0.1, d + 0.02, 0.05, iron, [1.7; 3], 0.0);
            }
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
                -0.14,
                0.0,
                0.25,
                d,
                0.04,
                (Mat::Brass, Mat::Iron),
                [1.4; 3],
                0.0,
            );
            add(
                0.0,
                span,
                -h,
                -0.12,
                d - 0.12,
                d,
                0.0,
                grating,
                [2.0, 1.5, 0.9],
                0.0,
            );
            add(
                0.0,
                span,
                -h - 0.02,
                -h + 0.08,
                0.25,
                d + 0.02,
                0.03,
                brass,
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
            let belt = (Mat::Belt, Mat::Belt);
            add(0.0, span, -0.17, 0.0, 0.1, d, 0.05, belt, [1.0; 3], 0.0);
            add(
                0.0,
                span,
                -h,
                -h + 0.13,
                0.1,
                d - 0.05,
                0.04,
                belt,
                [1.0; 3],
                0.0,
            );
            add(
                0.0,
                span,
                -h + 0.1,
                -0.15,
                d - 0.2,
                d - 0.1,
                0.0,
                grating,
                [1.6; 3],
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
            let ward = (Mat::Phase, Mat::Phase);
            add(0.0, span, -0.16, 0.0, 0.2, d, 0.04, ward, [1.0; 3], 0.0);
            add(
                0.0,
                span,
                -h,
                -0.14,
                d - 0.1,
                d,
                0.0,
                grating,
                [0.5, 0.9, 1.1],
                0.10,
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
        _ => add(0.0, span, -h, 0.0, 0.0, d, 0.06, brass, [1.5; 3], 0.0),
    }
    if !p.solid {
        arrows(m, (start, span), top - h, r, radius);
    }
}

/// The sign for "jump up through here", hung below a ledge's front edge.
fn arrows(
    m: &mut MeshBuilder,
    (start, span): (f32, f32),
    under: f32,
    r: f32,
    radius: impl Fn(f32) -> f32,
) {
    let n = (span * r / 0.95).round().max(1.0);
    m.cyl_panel(
        (start, span),
        (under - 1.10, under - 0.04),
        LEDGE_DEPTH - 0.04,
        n,
        [ARROW.x, ARROW.y, ARROW.z, 1.0],
        Mat::Arrows,
        radius,
    );
}

fn hazard_props(h: &Hazard, profile: &TowerProfile, out: &mut FrameData) {
    let b = &h.aabb;
    let r = play_radius(profile, b.y_min);
    let width = b.half_theta * 2.0 * r;
    let base = |theta: f32, off: f32| frame_at(theta, world_at(profile, theta, b.y_min, off));
    let mut add = |prim, frame: Mat4, at: Vec3, scale: Vec3, rgb: [f32; 3], mat| {
        let m = frame * Mat4::from_scale_rotation_translation(scale, Quat::IDENTITY, at);
        out.part(prim, LocalInstance::new(m, mat, rgb, 0.0));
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
    // Proud of the Warden's rails and pipes, which run behind it.
    let f = frame_at(stage.gate, world_at(&stage.profile, stage.gate, y, 1.0));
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
        let reach = out.reach;
        let near = |y: f32, pad: f32| (y - cam_y).abs() < 20.0 + reach + pad;
        let course = &stage.course;
        let profile = &stage.profile;
        let palette = stage.palette;
        let t = course.time;

        let mut draws = Vec::new();
        let mut lights = Vec::new();
        let mut statues = Vec::new();
        // On the dark face the tower's own fires do all the work.
        let moon = stage.def.sky.moonlight(out.cam_theta + out.turn);
        let fires = lerp(1.35, 0.85, moon);
        for (p, mesh) in course.platforms.iter().zip(&self.mesh_of) {
            let Some(mesh) = *mesh else { continue };
            let y = p.aabb.y_max - p.dy * (1.0 - alpha);
            let tall = p.home.y_max - p.home.y_min;
            let theta = p.aabb.theta - p.dtheta * (1.0 - alpha);
            // Nothing round the back is worth drawing either.
            let away = delta_theta(out.cam_theta, theta).abs() - p.home.half_theta;
            if !near(y, tall) || away > 1.9 {
                continue;
            }
            // Bricks shudder before they slide away, as cracked stone does.
            let going = matches!(p.kind, PlatformKind::Piston { .. }) && p.firm_for(t) < 0.6;
            let stress = p.stress();
            let shake = if going { 0.7 } else { stress };
            let tremble = shake * 0.05 * (time * 70.0 + p.home.theta * 9.0).sin();
            let phase = match p.kind {
                PlatformKind::Belt { speed } => speed,
                PlatformKind::Shard { .. } | PlatformKind::Slab => 0.25,
                _ => stress,
            };
            let seen = p.visibility(t);
            let folded = p.kind == PlatformKind::Bridge && p.down < 1.0;
            if seen < 0.02 || folded {
                continue;
            }
            // Beams swing about their middle; everything else is level.
            let level = p.home.y_max;
            let (y, climb) = match p.kind {
                PlatformKind::Tilt { .. } => (level, p.rise() / (2.0 * p.home.half_theta)),
                _ => (y, 0.0),
            };
            // Loose masonry does not follow the wall as it falls.
            let bulge = if p.is_falling() {
                0.0
            } else {
                profile.radius_at(y) - profile.radius_at(level)
            };
            let inward = (1.0 - p.extension(t)) * (LEDGE_DEPTH + 0.2);
            let heat = p.charge * 0.35 + 0.30 * smoothstep(0.0, 1.0, p.still.min(1.0));
            let sag = if p.is_falling() { 0.0 } else { stress * 0.12 };
            draws.push(CylDraw {
                mesh,
                inst: CylInstance {
                    offset: [theta + tremble / 14.0, y - sag, bulge - inward, phase],
                    tint: [1.0, 1.0, 1.0, seen],
                    warp: [climb, heat * 0.4, 0.0, 0.0],
                },
            });
            if p.look == Look::Gargoyle {
                statues.push((p, y - sag, tremble / 14.0));
            }
            let warn = p.brick_warning(t);
            if warn > 0.0 {
                // The seam round a brick lights up just before it moves.
                let r = play_radius(profile, y);
                for s in [-1.0, 1.0] {
                    let edge = theta + s * (p.home.half_theta + 0.1 / r);
                    let pos = world_at(profile, edge, y - 0.25, 0.35);
                    let c = palette.accent * warn * 1.4;
                    out.sprites
                        .push(Sprite::new(SpriteKind::Glow, pos, 0.55, c.extend(0.0)));
                }
            }
            if p.since_burst < 0.5 {
                let k = 1.0 - p.since_burst * 2.0;
                let pos = world_at(profile, theta, y + 0.3, PLAY_OFFSET);
                lights.push((pos, 7.0, palette.accent * 9.0 * k));
            }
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
                warp: [0.0; 4],
            },
        });
        out.cyl.extend(draws);
        for (p, y, tremble) in statues {
            feature_view::draw_statue(stage, p, y, tremble, out);
        }
        feature_view::draw(&self.features, stage, time, out, &mut lights);
        self.draw_wreckage(stage, time, out, &mut lights);

        for h in course.hazards.iter().filter(|h| near(h.aabb.y_min, 3.0)) {
            hazard_props(h, profile, out);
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
                hot * 3.6 * flick * fires,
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
        let glow = self.lights.iter().map(|l| PointLight {
            color: l.color * fires,
            ..*l
        });
        let y = out.cam_y;
        out.lights
            .extend(glow.filter(|l| (l.pos.y - y).abs() < 26.0));
    }

    /// Steam from severed conduits, chains off old harpoons, dying reactors.
    fn draw_wreckage(
        &self,
        stage: &Stage,
        time: f32,
        out: &mut FrameData,
        lights: &mut Vec<(Vec3, f32, Vec3)>,
    ) {
        let cam = (out.cam_y, radial(out.cam_theta));
        let seen = |p: &Vec3| (p.y - cam.0).abs() < 15.0 && p.dot(cam.1) > 0.0;
        for (i, (mouth, theta)) in self.wreckage.vents.iter().enumerate() {
            if !seen(mouth) {
                continue;
            }
            // Coughs rather than blows.
            let gust = 0.55 + 0.45 * (time * 0.8 + i as f32 * 2.0).sin();
            for k in 0..7 {
                let f = (k as f32 / 7.0 + time * 0.55).fract();
                let drift = radial(*theta) * f * 0.7 + tangent(*theta) * f * f * 1.4;
                let a = 0.26 * gust * (1.0 - f) * smoothstep(0.0, 0.12, f);
                let c = Vec3::splat(0.42).lerp(stage.palette.accent, 0.18 * (1.0 - f));
                out.sprites.push(Sprite::new(
                    SpriteKind::Smoke,
                    *mouth + drift + Vec3::Y * f * 1.9,
                    0.20 + f * 0.6,
                    (c * a).extend(a),
                ));
            }
        }
        let iron = Vec4::new(0.07, 0.063, 0.057, 1.0);
        for (i, (top, len)) in self.wreckage.chains.iter().enumerate() {
            if !seen(top) {
                continue;
            }
            let side = tangent(out.cam_theta) * (time * 0.7 + i as f32).sin() * 0.10;
            let point = |k: u32| {
                let f = k as f32 / 6.0;
                *top - Vec3::Y * len * f + side * f * f * *len
            };
            for k in 0..6 {
                out.beam(RibbonKind::Chain, point(k), point(k + 1), 0.07, iron);
            }
        }
        for (i, heart) in self.wreckage.husks.iter().enumerate() {
            if !seen(heart) {
                continue;
            }
            let n = time * 2.3 + i as f32 * 1.9;
            let k = (0.4 + 0.3 * n.sin() + 0.3 * (n * 3.7).sin()).max(0.05);
            let c = stage.palette.abyss * k;
            out.sprites.push(Sprite::new(
                SpriteKind::Glow,
                *heart,
                1.1,
                (c * 0.6).extend(0.0),
            ));
            lights.push((*heart + radial(out.cam_theta) * 0.4, 4.5, c * 2.4));
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::stage::{STAGE_COUNT, expand, stage_def, tower_def};
    use std::collections::BTreeMap;

    /// The five faces of a box that are ever drawn facing out, as (direction,
    /// position); arcs are in metres at radius `R`.
    const R: f32 = 16.0;
    fn faces(b: &CylBox) -> [(usize, f32, f32); 5] {
        [
            (0, -1.0, b.theta0 * R),
            (0, 1.0, (b.theta0 + b.span) * R),
            (1, -1.0, b.y0),
            (1, 1.0, b.y1),
            (2, 1.0, b.outer),
        ]
    }

    fn extent(b: &CylBox, axis: usize) -> (f32, f32) {
        match axis {
            0 => (b.theta0 * R, (b.theta0 + b.span) * R),
            1 => (b.y0, b.y1),
            _ => (b.inner, b.outer),
        }
    }

    /// Middle of the patch where a face of `a` and one of `b` share a plane
    /// and point the same way, if there is one worth seeing.
    fn clash(a: &CylBox, b: &CylBox) -> Option<(usize, [f32; 3])> {
        // The same bearing may be written a whole turn apart.
        let mut b = *b;
        let apart = (a.theta0 + a.span * 0.5) - (b.theta0 + b.span * 0.5);
        b.theta0 += (apart / TAU).round() * TAU;
        let b = &b;
        let ring = a.span.max(b.span) > TAU - 1e-3;
        for (axis, dir, at) in faces(a) {
            for (axis2, dir2, at2) in faces(b) {
                let gap = if axis == 2 { 0.006 } else { 0.003 };
                if axis != axis2 || dir != dir2 || (at - at2).abs() > gap || (axis == 0 && ring) {
                    continue;
                }
                let mut mid = [0.0; 3];
                mid[axis] = at + dir * 0.03;
                let wide = (0..3).filter(|k| *k != axis).all(|k| {
                    let ((a0, a1), (b0, b1)) = (extent(a, k), extent(b, k));
                    let (lo, hi) = (a0.max(b0), a1.min(b1));
                    mid[k] = (lo + hi) * 0.5;
                    hi - lo > 0.04
                });
                if wide {
                    return Some((axis, mid));
                }
            }
        }
        None
    }

    fn holds(b: &CylBox, p: &[f32; 3]) -> bool {
        let turned = |k: f32| {
            (0..3).all(|i| {
                let (lo, hi) = extent(b, i);
                let at = p[i] + if i == 0 { k * TAU * R } else { 0.0 };
                lo < at && at < hi
            })
        };
        [-1.0, 0.0, 1.0].into_iter().any(turned)
    }

    /// Clashes that show, by the kinds of thing involved.
    fn flicker(stage: &Stage) -> BTreeMap<String, usize> {
        let (geo, view) = build(stage);
        let mut all: Vec<(String, CylBox)> = Vec::new();
        all.extend(geo.placed.iter().map(|b| ("fixed".to_string(), *b)));
        for (p, mesh) in stage.course.platforms.iter().zip(&view.mesh_of) {
            let Some(mesh) = *mesh else { continue };
            let kind = format!("{:?}", p.kind);
            let kind = kind.split([' ', '{']).next().unwrap();
            let tag = format!("{kind}/{:?}/{}", p.look, p.solid);
            all.extend(geo.dynamic[mesh].placed.iter().map(|b| {
                let mut b = *b;
                b.theta0 += p.aabb.theta;
                b.y0 += p.aabb.y_max;
                b.y1 += p.aabb.y_max;
                (tag.clone(), b)
            }));
        }
        for (_, b) in &mut all {
            b.theta0 = b.theta0.rem_euclid(TAU);
        }
        all.sort_by(|a, b| a.1.y0.total_cmp(&b.1.y0));
        let mut found = BTreeMap::new();
        for (i, (ta, a)) in all.iter().enumerate() {
            for (tb, b) in &all[i + 1..] {
                if b.y0 > a.y1 + 0.01 {
                    break;
                }
                let Some((axis, at)) = clash(a, b) else {
                    continue;
                };
                // A sliding ledge lines up with things only as it passes them.
                let passing =
                    |t: &str| !["fixed", "Static", "Wall"].iter().any(|s| t.starts_with(s));
                if axis == 0 && ta != tb && (passing(ta) || passing(tb)) {
                    continue;
                }
                if all.iter().any(|(_, c)| holds(c, &at)) {
                    continue;
                }
                let axis = ["end", "level", "front"][axis];
                let look = |b: &CylBox| format!("{:?}{:?}", b.side, b.color[0]);
                let key = format!("{axis}: {ta} {} | {tb} {}", look(a), look(b));
                *found.entry(key).or_insert(0) += 1;
            }
        }
        found
    }

    #[test]
    fn a_part_that_shares_a_plane_is_grown_by_a_hair() {
        let slab = CylBox::new(0.0, 0.2, 0.0, 1.0, 0.0, 2.0);
        let mut m = MeshBuilder::cylindrical();
        m.cyl_box_at(&slab, |_| 15.0);
        // The same shape again, one apart from it, and one a whole turn away.
        m.cyl_box_at(&slab, |_| 15.0);
        m.cyl_box_at(
            &CylBox {
                theta0: 1.0,
                ..slab
            },
            |_| 15.0,
        );
        m.cyl_box_at(
            &CylBox {
                theta0: TAU,
                ..slab
            },
            |_| 15.0,
        );
        assert_eq!((m.placed[0], m.placed[2].theta0), (slab, 1.0));
        assert_eq!(m.placed[2].outer, slab.outer);
        for (i, j) in [(0, 1), (0, 3), (1, 3)] {
            assert!(clash(&m.placed[i], &m.placed[j]).is_none(), "{i} and {j}");
        }
        assert!(m.placed.iter().all(|b| b.outer < 2.04 && b.y1 < 1.02));
    }

    /// Doors, shrines, posts and windows, whole and on solid ground.
    #[test]
    fn nothing_cuts_across_a_window_or_stands_half_over_a_grate() {
        let mut windows = 0;
        for i in 0..STAGE_COUNT * 2 {
            let def = if i % 2 == 0 {
                stage_def(i / 2)
            } else {
                tower_def(i / 2)
            };
            for seed in 0..4 {
                let s = expand(i / 2, &def, seed);
                let r = |y: f32| play_radius(&s.profile, y);
                let straddles = |theta: f32, half: f32, y: f32| {
                    let b = CylAabb::new(theta, half / r(y), y - 0.2, y - 0.05);
                    let mut under = s.course.platforms.iter().filter(|p| p.terrace);
                    under.any(|p| {
                        // A floor that is grate all round leaves no choice.
                        !p.solid && !p.home.is_full_ring() && p.home.overlaps(&b)
                    })
                };
                let name = &def.name;
                for h in &s.shrines {
                    assert!(!straddles(h.theta, 1.1, h.y), "{name} {seed}: shrine");
                }
                assert!(!straddles(s.gate, 1.7, s.height), "{name} {seed}: gate");
                if let Some(m) = s.mooring {
                    assert!(!straddles(m.theta, 0.9, m.y), "{name} {seed}: post");
                }
                // Nor may they stand in each other's way.
                let all = fixtures(&s);
                for (i, a) in all.iter().enumerate() {
                    for b in &all[i + 1..] {
                        assert!(!a.overlaps(b), "{name} {seed}: {a:?} {b:?}");
                    }
                }
                let (geo, _) = build(&s);
                let level =
                    |b: &CylBox| CylAabb::new(b.theta0 + b.span * 0.5, b.span * 0.5, b.y0, b.y1);
                let trims: Vec<CylAabb> = geo
                    .placed
                    .iter()
                    .filter(|b| b.span > 1.0 && b.outer > 0.4 && b.outer < 0.6 && b.y1 - b.y0 < 0.7)
                    .map(level)
                    .collect();
                for b in &geo.placed {
                    if !matches!(b.side, Mat::Glass | Mat::Grate) || b.outer > 0.12 {
                        continue;
                    }
                    windows += 1;
                    let pane = level(b);
                    let ledge = s.course.platforms.iter().any(|p| p.home.overlaps(&pane));
                    assert!(!ledge, "{name} {seed}: window cut by a ledge at {}", b.y0);
                    let cut = trims.iter().any(|t| t.overlaps(&pane));
                    assert!(!cut, "{name} {seed}: window cut by trim at {}", b.y0);
                }
            }
        }
        assert!(windows > 1500, "only {windows} windows left");
    }

    /// Every tower and sister tower, checked for faces that would flicker.
    #[test]
    fn no_two_surfaces_share_a_plane() {
        let mut total: BTreeMap<String, usize> = BTreeMap::new();
        std::thread::scope(|s| {
            let jobs: Vec<_> = (0..STAGE_COUNT * 2)
                .map(|i| {
                    s.spawn(move || {
                        let k = i / 2;
                        let def = if i % 2 == 0 {
                            stage_def(k)
                        } else {
                            tower_def(k)
                        };
                        flicker(&expand(k, &def, 0))
                    })
                })
                .collect();
            for j in jobs {
                for (k, n) in j.join().unwrap() {
                    *total.entry(k).or_insert(0) += n;
                }
            }
        });
        let sum: usize = total.values().sum();
        for (k, n) in &total {
            println!("{n:5} {k}");
        }
        assert_eq!(sum, 0, "surfaces that will flicker");
    }
}
