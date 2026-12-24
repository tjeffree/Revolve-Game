//! Procedural tower dressing: the shape and skin of the wall, buttress ribs,
//! cornices, furnace grates, stained-glass wards, pipework, machinery and the
//! damage of old wars.
//!
//! Nothing here collides. The wall is only ever set *back* from the play
//! radius, never forward, and a test keeps everything on it close enough that
//! it can never cover the play surface.

use crate::engine::frame::{LocalInstance, Palette, PointLight};
use crate::engine::mesh::{CylBox, Mat, MeshBuilder, Prim};
use crate::engine::renderer::StageGeometry;
use crate::math::cylindrical::{CylAabb, TowerProfile, delta_theta, radial, tangent, to_world};
use crate::math::rng::Rng;
use glam::{Mat4, Quat, Vec3};
use serde::Deserialize;
use std::f32::consts::{PI, TAU};

/// How far the tower continues past the playable span.
const BELOW: f32 = 34.0;
const ABOVE: f32 = 52.0;
const CHUNK: f32 = 10.0;
/// Deepest the wall is ever set back. Everything fixed to it reaches in at
/// least this far, so nothing is left floating.
pub const DEEPEST: f32 = 1.25;
const ROOT: f32 = -DEEPEST - 0.15;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum WindowKind {
    /// Barred furnace mouths.
    Grate,
    /// Stained-glass data wards.
    Glass,
    /// Narrow lit arrow slits.
    Slit,
}

/// Architectural style of a stratum, authored in the stage file.
#[derive(Debug, Clone, Deserialize)]
pub struct Decor {
    pub ribs: u32,
    pub rib_metal: bool,
    pub cornice_every: f32,
    pub window: WindowKind,
    /// Probability that a bay between two ribs holds a window.
    pub window_density: f32,
    pub pipes: u32,
    pub brass: bool,
}

/// What a face of the tower is made of, besides its own ashlar. Ids match
/// `wall_skin` in `world.wgsl`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Skin {
    Sandstone = 0,
    CastIron = 1,
    Slag = 2,
    Copper = 3,
    Obsidian = 4,
}

/// Cross-section of a stretch of wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Tier {
    Round,
    /// Flat masonry faces meeting at corners.
    Octagon,
    /// Shallow vertical flutes, like a cathedral pier.
    Fluted,
    /// Wall set back behind a skeleton of crossed girders.
    Truss,
    /// Swelling reactor drums.
    Bulge,
    /// Broken, splintered facets.
    Jagged,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct Masonry {
    /// Bearing of the face that wears the first skin; the opposite face wears
    /// the second, and plain stone lies between.
    pub faces: f32,
    pub skins: (Skin, Skin),
    /// 0 all stone, 1 hardly any.
    pub blend: f32,
    /// Section of the wall from each height upward.
    pub tiers: Vec<(f32, Tier)>,
    /// Holes torn right through: `(y0, y1, theta0, theta1)`.
    pub breaches: Vec<(f32, f32, f32, f32)>,
    /// 0..1: how much wreckage hangs on the walls.
    pub ruin: f32,
}

impl Default for Masonry {
    fn default() -> Self {
        Self {
            faces: 0.0,
            skins: (Skin::Sandstone, Skin::CastIron),
            blend: 0.0,
            tiers: vec![],
            breaches: vec![],
            ruin: 0.0,
        }
    }
}

/// Deterministic value in 0..1 for a lattice cell.
fn cell(a: i32, b: i32) -> f32 {
    Rng::new((a as i64 * 7919 + b as i64 * 104_729) as u64 ^ 0x5EED).unit()
}

impl Masonry {
    pub fn tier_at(&self, y: f32) -> Tier {
        self.tiers
            .iter()
            .rev()
            .find(|t| y >= t.0)
            .map_or(Tier::Round, |t| t.1)
    }

    /// Metres the wall is set back at `(theta, y)`, where the tower's nominal
    /// radius is `r`. Always within `0..=DEEPEST`.
    pub fn recess(&self, theta: f32, y: f32, r: f32) -> f32 {
        let d = match self.tier_at(y) {
            Tier::Round => 0.0,
            Tier::Octagon => {
                // More sides on a wider drum, so the faces never cut too deep.
                let n = if r < 14.0 {
                    8.0
                } else if r < 22.0 {
                    12.0
                } else {
                    16.0
                };
                let half = PI / n;
                let f = (theta.rem_euclid(2.0 * half)) - half;
                r * (1.0 - half.cos() / f.cos())
            }
            Tier::Fluted => 0.30 * (1.0 - (theta * 24.0).cos()),
            Tier::Truss => 1.05,
            Tier::Bulge => {
                let f = (y / 8.5).rem_euclid(1.0);
                1.1 * (1.0 - (f * PI).sin().sqrt())
            }
            Tier::Jagged => {
                // Bilinear facets between random depths.
                let (u, v) = (theta / TAU * 24.0, y / 3.4);
                let (i, j) = (u.floor() as i32, v.floor() as i32);
                let (fu, fv) = (u - u.floor(), v - v.floor());
                let at = |di: i32, dj: i32| cell((i + di).rem_euclid(24), j + dj);
                let lo = at(0, 0) * (1.0 - fu) + at(1, 0) * fu;
                let hi = at(0, 1) * (1.0 - fu) + at(1, 1) * fu;
                1.15 * (lo * (1.0 - fv) + hi * fv)
            }
        };
        d.clamp(0.0, DEEPEST)
    }

    /// 0 on sound wall, rising to 1 in the middle of a breach.
    pub fn breach(&self, theta: f32, y: f32) -> f32 {
        self.breaches
            .iter()
            .map(|(y0, y1, t0, t1)| {
                let b = CylAabb::from_arc(*t0, *t1, *y0, *y1);
                let across = 1.0 - delta_theta(b.theta, theta).abs() / b.half_theta.max(1e-3);
                let up = 1.0 - (y - (y0 + y1) * 0.5).abs() / ((y1 - y0) * 0.5).max(1e-3);
                (across.min(up) * 2.2).clamp(0.0, 1.0)
            })
            .fold(0.0, f32::max)
    }
}

/// Everything the dressing needs to know about the stage.
pub struct Site<'a> {
    pub profile: &'a TowerProfile,
    pub height: f32,
    pub decor: &'a Decor,
    pub masonry: &'a Masonry,
    pub palette: &'a Palette,
    pub seed: u64,
    /// Boxes that wreckage and windows have to keep clear of.
    pub keep_clear: Vec<CylAabb>,
    /// Doorways, gates and shrines, which no trim may run across.
    pub fixtures: Vec<CylAabb>,
}

/// The arcs left of a whole ring at `y0..y1` once a gap has been cut round
/// every fixture it would cross, as `(start, span)`.
fn ring_arcs(fixtures: &[CylAabb], y0: f32, y1: f32) -> Vec<(f32, f32)> {
    let mut cuts: Vec<(f32, f32)> = fixtures
        .iter()
        .filter(|b| b.y_max > y0 && b.y_min < y1)
        .map(|b| ((b.theta - b.half_theta).rem_euclid(TAU), b.half_theta * 2.0))
        .collect();
    if cuts.is_empty() {
        return vec![(0.0, TAU)];
    }
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = Vec::new();
    // Start at the first cut and go once round, from the end of each to the
    // start of the next.
    let begin = cuts[0].0;
    let mut end = begin + cuts[0].1;
    for (a, w) in cuts.iter().skip(1) {
        if *a > end + 0.02 {
            out.push((end, a - end));
        }
        end = end.max(a + w);
    }
    if begin + TAU > end + 0.02 {
        out.push((end, begin + TAU - end));
    }
    out
}

/// Dressing that is animated: conduits venting steam, and trailing chains.
#[derive(Debug, Default)]
pub struct Wreckage {
    /// Mouth of each severed conduit, in world space, and its bearing.
    pub vents: Vec<(Vec3, f32)>,
    /// Chains hanging from harpoons, from where to how long.
    pub chains: Vec<(Vec3, f32)>,
    /// Hearts of burned-out reactors.
    pub husks: Vec<Vec3>,
}

pub fn build_tower(site: &Site, geo: &mut StageGeometry, lights: &mut Vec<PointLight>) -> Wreckage {
    let Site {
        profile,
        height,
        decor,
        masonry,
        ..
    } = *site;
    let mut rng = Rng::new(site.seed ^ 0xA5C3);
    let trim = if decor.brass { Mat::Brass } else { Mat::Iron };
    // Rings banding the tower at regular heights and wherever its section
    // changes. Windows have to fit between them.
    let mut courses: Vec<f32> = Vec::new();
    let mut y = -20.0 + decor.cornice_every * 0.5;
    while y < height + ABOVE - 2.0 {
        courses.push(y);
        y += decor.cornice_every;
    }
    for (from, _) in masonry.tiers.iter().filter(|t| t.0 > -30.0) {
        courses.retain(|c| (c - from).abs() > 2.5);
        courses.push(*from - 0.3);
    }
    let bands = courses
        .iter()
        .map(|y| CylAabb::new(0.0, PI, y - 0.62, y + 0.55));
    let busy: Vec<CylAabb> = site.keep_clear.iter().copied().chain(bands).collect();
    let pipes: Vec<(f32, f32, bool)> = (0..decor.pipes)
        .map(|_| (rng.range(0.0, TAU), rng.range(0.10, 0.20), rng.chance(0.35)))
        .collect();

    let first = (-BELOW / CHUNK).floor() as i32;
    let last = ((height + ABOVE) / CHUNK).ceil() as i32;
    for c in first..last {
        let (y0, y1) = (c as f32 * CHUNK, (c + 1) as f32 * CHUNK);
        let mut m = geo.start();
        m.shaped_wall(
            profile,
            (y0, y1),
            192,
            |t, y, r| masonry.recess(t, y, r),
            |t, y| masonry.breach(t, y),
        );
        ribs(&mut m, profile, decor, y0, y1);
        // Stretches alternate between crowded and bare, never two alike.
        let mood = match c.rem_euclid(3) {
            0 => 0.35,
            1 => 1.45,
            _ => 0.9,
        };
        for (theta, w, brass) in &pipes {
            let r = profile.radius_at(y0 + CHUNK * 0.5);
            let mat = if *brass { Mat::Brass } else { Mat::Iron };
            let pipe = CylBox::new(*theta, w / r * 2.0, y0, y1, ROOT, 0.16 + w)
                .bevel(w * 0.4)
                .mats(mat, mat);
            m.cyl_box(&pipe, profile);
            // Pipe clamps every few metres.
            for k in 0..3 {
                let y = y0 + 1.7 + k as f32 * 3.3;
                let clamp = CylBox::new(
                    theta - w / r * 0.6,
                    w / r * 3.2,
                    y,
                    y + 0.28,
                    ROOT,
                    0.24 + w,
                )
                .bevel(0.05)
                .mats(Mat::Iron, Mat::Iron);
                m.cyl_box(&clamp, profile);
            }
        }
        if masonry.tier_at((y0 + y1) * 0.5) == Tier::Truss {
            girders(&mut m, profile, masonry, decor.ribs, y0, y1);
        }
        windows(
            &mut m,
            site,
            &busy,
            trim,
            decor.window_density * mood,
            &mut rng,
            (y0, y1),
            lights,
        );
        if mood > 1.0 {
            machinery(&mut m, profile, masonry, decor, &mut rng, y0);
        }
        geo.add(m, y0, y1);
    }

    // Cornices, with dentils underneath, broken round every doorway.
    for y in courses {
        let mut m = geo.start();
        for (t, span) in ring_arcs(&site.fixtures, y - 0.62, y + 0.55) {
            m.cyl_box(
                &CylBox::new(t, span, y, y + 0.55, ROOT, 0.50)
                    .bevel(0.14)
                    .mats(trim, trim),
                profile,
            );
            m.cyl_box(
                &CylBox::new(t, span, y - 0.28, y, ROOT, 0.30)
                    .bevel(0.06)
                    .mats(Mat::Ledge, Mat::Ledge)
                    .color([0.75; 3], 0.0),
                profile,
            );
        }
        let teeth = decor.ribs * 5;
        for i in 0..teeth {
            let t = TAU * i as f32 / teeth as f32;
            let half = TAU / teeth as f32 * 0.225;
            let tooth = CylAabb::new(t + half, half, y - 0.62, y - 0.28);
            if site.fixtures.iter().any(|b| b.overlaps(&tooth)) {
                continue;
            }
            m.cyl_box(
                &CylBox::new(t, TAU / teeth as f32 * 0.45, y - 0.62, y - 0.28, ROOT, 0.26)
                    .bevel(0.05)
                    .mats(Mat::Ledge, Mat::Ledge)
                    .color([0.7; 3], 0.0),
                profile,
            );
        }
        geo.add(m, y - 0.7, y + 0.6);
    }

    breach_works(site, geo, lights);
    wreckage(site, geo, &mut rng)
}

/// Crossed girders bridging the bays of a truss tier.
fn girders(
    m: &mut MeshBuilder,
    profile: &TowerProfile,
    masonry: &Masonry,
    ribs: u32,
    y0: f32,
    y1: f32,
) {
    let bay = TAU / ribs as f32;
    let mid = (y0 + y1) * 0.5;
    for i in 0..ribs {
        let t = i as f32 * bay;
        for (lo, hi) in [(y0, mid), (mid, y1)] {
            for rise in [hi - lo, lo - hi] {
                // One passes in front of the other where they cross.
                let (base, front) = if rise > 0.0 { (lo, -0.30) } else { (hi, -0.27) };
                m.strut(
                    (t, base),
                    (t + bay, base + rise),
                    0.26,
                    (-0.62, front),
                    Mat::Iron,
                    [1.15; 3],
                    |y| profile.radius_at(y),
                );
            }
            // A dull glow from deep inside, where there is wall to hold it.
            let lit = (i + (lo as i32).unsigned_abs()).is_multiple_of(5);
            if lit && masonry.breach(t + bay * 0.5, lo) == 0.0 {
                let r = profile.radius_at(lo);
                let slit = CylBox::new(
                    t + bay * 0.5 - 0.5 / r,
                    1.0 / r,
                    lo + 1.6,
                    lo + 1.8,
                    ROOT,
                    -0.95,
                )
                .mats(Mat::Emissive, Mat::Emissive)
                .color([1.0, 0.42, 0.12], 1.4);
                m.cyl_box(&slit, profile);
            }
        }
        let r = profile.radius_at(mid);
        let post = CylBox::new(t - 0.24 / r, 0.48 / r, y0, y1, ROOT, -0.10)
            .bevel(0.06)
            .mats(Mat::Iron, Mat::Iron);
        m.cyl_box(&post, profile);
    }
}

/// Valves, housings and flywheels crowding a busy stretch of wall.
fn machinery(
    m: &mut MeshBuilder,
    profile: &TowerProfile,
    masonry: &Masonry,
    decor: &Decor,
    rng: &mut Rng,
    y0: f32,
) {
    for _ in 0..decor.ribs {
        let (t, y) = (rng.range(0.0, TAU), y0 + rng.range(0.8, 8.2));
        if masonry.breach(t, y) > 0.0 {
            continue;
        }
        let r = profile.radius_at(y);
        let (w, h) = (rng.range(0.5, 1.5), rng.range(0.4, 1.3));
        let mat = if rng.chance(0.3) {
            Mat::Brass
        } else {
            Mat::Iron
        };
        let mut add = |dt: f32, w: f32, y: f32, h: f32, out: f32, mat: Mat| {
            m.cyl_box(
                &CylBox::new(t + dt / r, w / r, y, y + h, ROOT, out)
                    .bevel(0.05)
                    .mats(mat, mat)
                    .color([0.9; 3], 0.0),
                profile,
            );
        };
        add(0.0, w, y, h, 0.34, mat);
        add(w * 0.2, w * 0.6, y + h * 0.2, h * 0.6, 0.48, Mat::Iron);
        // Conduits running off it, up and along.
        add(w * 0.4, 0.14, y + h, rng.range(0.8, 2.4), 0.20, mat);
        add(w, rng.range(0.8, 2.0), y + h * 0.5, 0.13, 0.20, mat);
    }
}

/// What a breach lays bare: ribs, ring beams, and a core of live conduits.
/// The far wall is only ever seen from behind, so the sky shows through.
fn breach_works(site: &Site, geo: &mut StageGeometry, lights: &mut Vec<PointLight>) {
    let glow = site.palette.accent2;
    for (y0, y1, t0, t1) in &site.masonry.breaches {
        let b = CylAabb::from_arc(*t0, *t1, *y0, *y1);
        let r = site.profile.radius_at((y0 + y1) * 0.5);
        let mut m = geo.start();
        let n = (b.half_theta * 2.0 * r / 2.6).round().max(2.0) as u32;
        for i in 0..=n {
            let t = b.theta - b.half_theta + b.half_theta * 2.0 * i as f32 / n as f32;
            let rib = CylBox::new(t - 0.16 / r, 0.32 / r, y0 - 1.0, y1 + 1.0, -1.7, -0.75)
                .bevel(0.07)
                .mats(Mat::Iron, Mat::Iron)
                .color([1.2; 3], 0.0);
            m.cyl_box(&rib, site.profile);
        }
        let mut y = y0 + 0.6;
        while y < *y1 {
            let beam = CylBox::new(0.0, TAU, y, y + 0.24, -1.9, -1.35)
                .mats(Mat::Iron, Mat::Iron)
                .color([1.1; 3], 0.0);
            m.cyl_box(&beam, site.profile);
            y += 3.1;
        }
        geo.add(m, y0 - 1.0, y1 + 1.0);
        // The core: a dark shaft with bright veins, off centre from every
        // viewpoint but one.
        let mid = (y0 + y1) * 0.5;
        let tall = y1 - y0 + 14.0;
        let mut add = |at: Vec3, size: Vec3, mat, rgb: [f32; 3], e: f32| {
            let m = Mat4::from_scale_rotation_translation(size, Quat::IDENTITY, at);
            geo.props
                .push((Prim::Box, LocalInstance::new(m, mat, rgb, e)));
        };
        add(
            Vec3::Y * mid,
            Vec3::new(r * 0.30, tall, r * 0.30),
            Mat::Iron,
            [0.8; 3],
            0.0,
        );
        for k in 0..6 {
            let a = TAU * k as f32 / 6.0 + 0.3;
            let at = radial(a) * r * 0.24 + Vec3::Y * mid;
            add(
                at,
                Vec3::new(0.18, tall, 0.18),
                Mat::Emissive,
                glow.to_array(),
                1.5,
            );
        }
        for k in 0..3 {
            let y = y0 + (y1 - y0) * (0.2 + 0.3 * k as f32);
            lights.push(PointLight {
                pos: radial(b.theta) * r * 0.62 + Vec3::Y * y,
                radius: r * 0.8,
                color: glow * 5.0,
            });
        }
    }
}

/// Old harpoons, severed conduits, dead reactors and rusted scaffolding, kept
/// well away from anything the player has to stand on or read.
fn wreckage(site: &Site, geo: &mut StageGeometry, rng: &mut Rng) -> Wreckage {
    let mut out = Wreckage::default();
    let n = (site.masonry.ruin * site.height / 5.0) as u32;
    for i in 0..n {
        let (theta, y) = (rng.range(0.0, TAU), rng.range(3.0, site.height - 3.0));
        let r = site.profile.radius_at(y);
        let spot = CylAabb::new(theta, 3.6 / r, y - 2.6, y + 4.0);
        let busy = site.keep_clear.iter().any(|b| b.overlaps(&spot));
        if busy || site.masonry.breach(theta, y) > 0.0 {
            continue;
        }
        let set_back = site.masonry.recess(theta, y, r);
        let at = to_world(theta, y, r - set_back);
        let (side, away) = (tangent(theta), radial(theta));
        let frame = Mat4::from_cols(
            side.extend(0.0),
            glam::Vec4::Y,
            away.extend(0.0),
            at.extend(1.0),
        );
        let mut add = |prim, m: Mat4, mat, rgb: [f32; 3]| {
            geo.props
                .push((prim, LocalInstance::new(frame * m, mat, rgb, 0.0)));
        };
        let iron = [0.20, 0.19, 0.20];
        match i % 4 {
            0 => {
                // Harpoon buried in the stone, trailing its chain.
                let tilt = Quat::from_rotation_z(rng.range(-0.5, 0.5))
                    * Quat::from_rotation_x(rng.range(0.9, 1.2));
                let shaft = Mat4::from_quat(tilt);
                let long = rng.range(2.6, 3.4);
                add(
                    Prim::Box,
                    shaft
                        * Mat4::from_scale_rotation_translation(
                            Vec3::new(0.17, long, 0.17),
                            Quat::IDENTITY,
                            Vec3::Y * (long * 0.5 - 0.9),
                        ),
                    Mat::Iron,
                    iron,
                );
                add(
                    Prim::Cone,
                    Mat4::from_scale(Vec3::new(0.9, 0.5, 0.5)),
                    Mat::Iron,
                    iron,
                );
                let tail = frame.transform_point3(shaft.transform_point3(Vec3::Y * (long - 0.9)));
                out.chains.push((tail, rng.range(3.0, 6.5)));
            }
            1 => {
                // Severed conduit, still venting.
                for (y, h) in [(-1.6, 1.4), (0.5, 1.3)] {
                    let m = Mat4::from_scale_rotation_translation(
                        Vec3::new(0.42, h, 0.42),
                        Quat::from_rotation_z(0.12 * y),
                        Vec3::new(0.0, y + h * 0.5, 0.22),
                    );
                    add(Prim::Box, m, Mat::Brass, [0.8; 3]);
                }
                out.vents
                    .push((frame.transform_point3(Vec3::new(0.0, -0.1, 0.4)), theta));
            }
            2 => {
                // Burned-out reactor, split open.
                let bulk = Mat4::from_scale_rotation_translation(
                    Vec3::new(2.3, 2.1, 1.3),
                    Quat::from_rotation_z(0.3),
                    Vec3::new(0.0, 0.0, 0.0),
                );
                add(Prim::Sphere, bulk, Mat::Iron, [0.10, 0.09, 0.09]);
                for k in 0..5 {
                    let a = k as f32 * 1.26;
                    let spoke = Mat4::from_rotation_z(a)
                        * Mat4::from_scale_rotation_translation(
                            Vec3::new(0.16, 0.9, 0.2),
                            Quat::IDENTITY,
                            Vec3::new(0.0, 1.25, 0.30),
                        );
                    add(Prim::Box, spoke, Mat::Iron, iron);
                }
                out.husks
                    .push(frame.transform_point3(Vec3::new(0.0, 0.0, 0.75)));
            }
            _ => {
                // A last few metres of scaffolding.
                for x in [-1.5, 0.0, 1.5] {
                    let pole = Mat4::from_scale_rotation_translation(
                        Vec3::new(0.09, 4.2, 0.09),
                        Quat::from_rotation_z(0.03 * x),
                        Vec3::new(x, 0.3, 0.55),
                    );
                    add(Prim::Box, pole, Mat::Iron, [0.24, 0.15, 0.10]);
                }
                for (y, tip) in [(-1.0, 0.05), (0.7, -0.10)] {
                    let plank = Mat4::from_scale_rotation_translation(
                        Vec3::new(3.6, 0.08, 0.6),
                        Quat::from_rotation_z(tip),
                        Vec3::new(0.0, y, 0.30),
                    );
                    add(Prim::Box, plank, Mat::Iron, [0.17, 0.11, 0.07]);
                }
            }
        }
    }
    out
}

fn ribs(m: &mut MeshBuilder, profile: &TowerProfile, decor: &Decor, y0: f32, y1: f32) {
    let mat = if decor.rib_metal {
        Mat::Iron
    } else {
        Mat::Ledge
    };
    for i in 0..decor.ribs {
        let centre = TAU * i as f32 / decor.ribs as f32;
        // Constant angular width: ribs swell with the tower like fluting.
        let wide = CylBox::new(centre - 0.042, 0.084, y0, y1, ROOT, 0.34)
            .bevel(0.07)
            .mats(mat, mat)
            .color([0.72; 3], 0.0);
        m.cyl_box(&wide, profile);
        let core = CylBox::new(centre - 0.020, 0.040, y0, y1, -0.2, 0.52)
            .bevel(0.06)
            .mats(mat, mat)
            .color([0.86; 3], 0.0);
        m.cyl_box(&core, profile);
    }
}

#[allow(clippy::too_many_arguments)]
fn windows(
    m: &mut MeshBuilder,
    site: &Site,
    busy: &[CylAabb],
    trim: Mat,
    density: f32,
    rng: &mut Rng,
    (y0, y1): (f32, f32),
    lights: &mut Vec<PointLight>,
) {
    let (profile, decor) = (site.profile, site.decor);
    let accent = site.palette.accent;
    let bay = TAU / decor.ribs as f32;
    let (w, h, pane, strength) = match decor.window {
        WindowKind::Grate => (1.9, 1.5, Mat::Grate, 3.6),
        WindowKind::Glass => (1.7, 3.6, Mat::Glass, 2.2),
        WindowKind::Slit => (0.42, 2.4, Mat::Emissive, 2.6),
    };
    for i in 0..decor.ribs {
        if !rng.chance(density) {
            continue;
        }
        // Somewhere in the bay that the whole of it fits, frame and all.
        let spot = (0..14).find_map(|_| {
            let y = rng.range(y0 + 0.4, y1 - h - 0.8);
            let r = profile.radius_at(y + h * 0.5);
            let half = w * 0.5 / r;
            if half * 2.6 > bay {
                return None;
            }
            let c = (i as f32 + 0.5) * bay + rng.range(-0.2, 0.2) * (bay - half * 2.6);
            let frame = CylAabb::new(c, half + 0.38 / r, y - 0.35, y + h + 0.82);
            let whole = site.masonry.breach(c, y) + site.masonry.breach(c, y + h) == 0.0;
            (whole && !busy.iter().any(|b| b.overlaps(&frame))).then_some((y, r, half, c))
        });
        let Some((y, r, half, c)) = spot else {
            continue;
        };
        let glow = accent.to_array();
        let mut add =
            |t0: f32, span: f32, a: f32, b: f32, out: f32, mat: Mat, col: [f32; 3], e: f32| {
                m.cyl_box(
                    &CylBox::new(t0, span, a, b, ROOT, out)
                        .bevel(if e > 0.0 { 0.0 } else { 0.05 })
                        .mats(mat, mat)
                        .color(col, e),
                    profile,
                );
            };
        let j = 0.20 / r;
        add(c - half, half * 2.0, y, y + h, 0.05, pane, glow, strength);
        // Jambs, sill and a stepped pointed arch.
        for t in [c - half - j, c + half] {
            add(t, j, y - 0.1, y + h, 0.26, trim, [1.0; 3], 0.0);
        }
        let sill = half + j * 1.7;
        let ledge = Mat::Ledge;
        add(
            c - sill,
            sill * 2.0,
            y - 0.32,
            y - 0.08,
            0.42,
            ledge,
            [0.9; 3],
            0.0,
        );
        let top = y + h;
        for (k, a, b, out) in [
            (1.0 + j / half, 0.0, 0.24, 0.30),
            (0.7, 0.24, 0.46, 0.26),
            (0.28, 0.46, 0.80, 0.22),
        ] {
            let s = half * k;
            add(c - s, s * 2.0, top + a, top + b, out, trim, [1.0; 3], 0.0);
        }
        lights.push(PointLight {
            pos: to_world(c, y + h * 0.5, r + 1.3),
            radius: 6.5,
            color: accent
                * if decor.window == WindowKind::Slit {
                    0.9
                } else {
                    2.1
                },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Maximum protrusion of decoration from the tower surface.
    const DECOR_DEPTH: f32 = 0.62;

    const TIERS: [Tier; 6] = [
        Tier::Round,
        Tier::Octagon,
        Tier::Fluted,
        Tier::Truss,
        Tier::Bulge,
        Tier::Jagged,
    ];

    #[test]
    fn walls_are_only_ever_set_back_and_close_up_round_the_seam() {
        for (k, tier) in TIERS.into_iter().enumerate() {
            let m = Masonry {
                tiers: vec![(0.0, tier)],
                ..Default::default()
            };
            let mut deepest: f32 = 0.0;
            for i in 0..720 {
                for y in [0.3, 4.1, 9.7, 15.2] {
                    for r in [8.0, 15.0, 28.0] {
                        let d = m.recess(TAU * i as f32 / 720.0, y, r);
                        assert!((0.0..=DEEPEST).contains(&d), "{tier:?} gives {d}");
                        deepest = deepest.max(d);
                    }
                }
            }
            assert_eq!(k == 0, deepest < 0.05, "{tier:?} should show: {deepest}");
            let seam = m.recess(0.0, 6.0, 14.0) - m.recess(TAU, 6.0, 14.0);
            assert!(seam.abs() < 0.02, "{tier:?} splits at the seam by {seam}");
        }
    }

    #[test]
    fn breaches_open_in_the_middle_and_leave_the_rest_sound() {
        let m = Masonry {
            breaches: vec![(10.0, 20.0, 6.0, 0.6)],
            ..Default::default()
        };
        assert_eq!(m.breach(0.16, 15.0), 1.0, "across the seam");
        assert_eq!(m.breach(0.16, 9.0), 0.0);
        assert_eq!(m.breach(3.0, 15.0), 0.0);
        assert!(m.breach(6.05, 15.0) < 0.5);
    }

    #[test]
    fn tower_covers_playable_span_with_margin_and_no_deep_decor() {
        let profile = TowerProfile::new(vec![(0.0, 14.0), (60.0, 9.0)]);
        let decor = Decor {
            ribs: 12,
            rib_metal: false,
            cornice_every: 9.0,
            window: WindowKind::Grate,
            window_density: 0.6,
            pipes: 5,
            brass: true,
        };
        let masonry = Masonry {
            tiers: TIERS
                .iter()
                .enumerate()
                .map(|(i, t)| (i as f32 * 10.0, *t))
                .collect(),
            breaches: vec![(20.0, 28.0, 1.0, 2.0)],
            ruin: 1.0,
            ..Default::default()
        };
        let busy = CylAabb::new(1.0, 1.5, 0.0, 60.0);
        let site = Site {
            profile: &profile,
            height: 60.0,
            decor: &decor,
            masonry: &masonry,
            palette: &Palette::default(),
            seed: 3,
            keep_clear: vec![busy],
            fixtures: vec![],
        };
        let mut geo = StageGeometry::default();
        let mut lights = Vec::new();
        let wrecks = build_tower(&site, &mut geo, &mut lights);
        let lo = geo.chunks.iter().map(|c| c.1).fold(f32::MAX, f32::min);
        let hi = geo.chunks.iter().map(|c| c.2).fold(f32::MIN, f32::max);
        assert!(lo <= -30.0 && hi >= 100.0);
        assert!(!lights.is_empty() && !geo.props.is_empty());
        for (m, ..) in &geo.chunks {
            for v in &m.verts {
                let depth = v.pos[2] - profile.radius_at(v.pos[1]);
                assert!(depth <= DECOR_DEPTH, "decor protrudes {depth}");
            }
        }
        assert!(wrecks.vents.len() + wrecks.chains.len() + wrecks.husks.len() > 3);
        for (_, theta) in &wrecks.vents {
            assert!(!busy.contains_theta(*theta), "wreckage in the way");
        }
    }
}
