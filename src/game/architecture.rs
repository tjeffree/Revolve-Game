//! Procedural tower dressing: buttress ribs, cornices, furnace grates,
//! stained-glass wards, pipework and the distant spires around it.
//!
//! Nothing here collides, and a test keeps all of it close enough to the wall
//! that it can never cover the play surface.

use crate::engine::frame::{LocalInstance, Palette, PointLight};
use crate::engine::mesh::{CylBox, Mat, MeshBuilder, Prim};
use crate::engine::renderer::StageGeometry;
use crate::math::cylindrical::{TowerProfile, to_world};
use crate::math::rng::Rng;
use glam::{Mat4, Quat, Vec3};
use serde::Deserialize;
use std::f32::consts::TAU;

/// How far the tower continues past the playable span.
const BELOW: f32 = 34.0;
const ABOVE: f32 = 52.0;
const CHUNK: f32 = 10.0;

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

pub fn build_tower(
    profile: &TowerProfile,
    height: f32,
    decor: &Decor,
    palette: &Palette,
    seed: u64,
    geo: &mut StageGeometry,
    lights: &mut Vec<PointLight>,
) {
    let mut rng = Rng::new(seed ^ 0xA5C3);
    let trim = if decor.brass { Mat::Brass } else { Mat::Iron };
    let pipes: Vec<(f32, f32, bool)> = (0..decor.pipes)
        .map(|_| (rng.range(0.0, TAU), rng.range(0.10, 0.20), rng.chance(0.35)))
        .collect();

    let first = (-BELOW / CHUNK).floor() as i32;
    let last = ((height + ABOVE) / CHUNK).ceil() as i32;
    for c in first..last {
        let (y0, y1) = (c as f32 * CHUNK, (c + 1) as f32 * CHUNK);
        let mut m = MeshBuilder::cylindrical();
        m.tower_wall(profile, y0, y1, 192);
        ribs(&mut m, profile, decor, y0, y1);
        for (theta, w, brass) in &pipes {
            let r = profile.radius_at(y0 + CHUNK * 0.5);
            let mat = if *brass { Mat::Brass } else { Mat::Iron };
            let pipe = CylBox::new(*theta, w / r * 2.0, y0, y1, -0.1, 0.16 + w)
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
                    -0.1,
                    0.24 + w,
                )
                .bevel(0.05)
                .mats(Mat::Iron, Mat::Iron);
                m.cyl_box(&clamp, profile);
            }
        }
        windows(
            &mut m, profile, decor, palette, trim, &mut rng, y0, y1, lights,
        );
        geo.chunks.push((m, y0, y1));
    }

    // Cornices: iron rings banding the tower, with dentils underneath.
    let mut y = -20.0 + decor.cornice_every * 0.5;
    while y < height + ABOVE - 2.0 {
        let mut m = MeshBuilder::cylindrical();
        m.cyl_box(
            &CylBox::new(0.0, TAU, y, y + 0.55, -0.3, 0.50)
                .bevel(0.14)
                .mats(trim, trim),
            profile,
        );
        m.cyl_box(
            &CylBox::new(0.0, TAU, y - 0.28, y, -0.3, 0.30)
                .bevel(0.06)
                .mats(Mat::Ledge, Mat::Ledge)
                .color([0.75; 3], 0.0),
            profile,
        );
        let teeth = decor.ribs * 5;
        for i in 0..teeth {
            let t = TAU * i as f32 / teeth as f32;
            m.cyl_box(
                &CylBox::new(t, TAU / teeth as f32 * 0.45, y - 0.62, y - 0.28, -0.3, 0.26)
                    .bevel(0.05)
                    .mats(Mat::Ledge, Mat::Ledge)
                    .color([0.7; 3], 0.0),
                profile,
            );
        }
        geo.chunks.push((m, y - 0.7, y + 0.6));
        y += decor.cornice_every;
    }

    far_spires(height, palette, &mut rng, geo);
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
        let wide = CylBox::new(centre - 0.042, 0.084, y0, y1, -0.2, 0.34)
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
    profile: &TowerProfile,
    decor: &Decor,
    palette: &Palette,
    trim: Mat,
    rng: &mut Rng,
    y0: f32,
    y1: f32,
    lights: &mut Vec<PointLight>,
) {
    let bay = TAU / decor.ribs as f32;
    let (w, h, pane, strength) = match decor.window {
        WindowKind::Grate => (1.9, 1.5, Mat::Grate, 3.6),
        WindowKind::Glass => (1.7, 3.6, Mat::Glass, 2.2),
        WindowKind::Slit => (0.42, 2.4, Mat::Emissive, 2.6),
    };
    for i in 0..decor.ribs {
        if !rng.chance(decor.window_density) {
            continue;
        }
        let y = rng.range(y0 + 0.6, y1 - h - 0.9);
        let r = profile.radius_at(y + h * 0.5);
        let half = w * 0.5 / r;
        if half * 2.6 > bay {
            continue;
        }
        let c = (i as f32 + 0.5) * bay + rng.range(-0.2, 0.2) * (bay - half * 2.6);
        let accent = palette.accent;
        let glow = accent.to_array();
        let mut add =
            |t0: f32, span: f32, a: f32, b: f32, out: f32, mat: Mat, col: [f32; 3], e: f32| {
                m.cyl_box(
                    &CylBox::new(t0, span, a, b, -0.3, out)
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
        add(
            c - sill,
            sill * 2.0,
            y - 0.32,
            y - 0.08,
            0.42,
            Mat::Ledge,
            [0.9; 3],
            0.0,
        );
        add(
            c - half - j,
            (half + j) * 2.0,
            y + h,
            y + h + 0.24,
            0.30,
            trim,
            [1.0; 3],
            0.0,
        );
        add(
            c - half * 0.7,
            half * 1.4,
            y + h + 0.24,
            y + h + 0.46,
            0.26,
            trim,
            [1.0; 3],
            0.0,
        );
        add(
            c - half * 0.28,
            half * 0.56,
            y + h + 0.46,
            y + h + 0.80,
            0.22,
            trim,
            [1.0; 3],
            0.0,
        );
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

/// Silhouettes of other towers, far enough out to sit in the haze.
fn far_spires(height: f32, palette: &Palette, rng: &mut Rng, geo: &mut StageGeometry) {
    let tint = (palette.fog * 1.4).to_array();
    for i in 0..22 {
        let theta = TAU * (i as f32 + rng.range(-0.35, 0.35)) / 22.0;
        let dist = rng.range(85.0, 210.0);
        let w = rng.range(7.0, 20.0);
        let top = rng.range(height * 0.15, height + 70.0);
        let base = -140.0;
        let pos = to_world(theta, 0.0, dist);
        let rot = Quat::from_rotation_y(rng.range(0.0, TAU));
        let mut add = |prim: Prim, w: f32, y0: f32, y1: f32, off: Vec3| {
            let m = Mat4::from_scale_rotation_translation(
                Vec3::new(w, y1 - y0, w),
                rot,
                pos + rot * off + Vec3::Y * (y0 + y1) * 0.5,
            );
            geo.props
                .push((prim, LocalInstance::new(m, Mat::Far, tint, 0.0)));
        };
        add(Prim::Box, w, base, top, Vec3::ZERO);
        add(Prim::Box, w * 1.25, top - 5.0, top - 2.5, Vec3::ZERO);
        add(
            Prim::Spire,
            w * 0.95,
            top,
            top + w * rng.range(1.4, 3.2),
            Vec3::ZERO,
        );
        for s in [-1.0, 1.0] {
            let h = top - rng.range(4.0, 30.0);
            let off = Vec3::new(s * w * 0.62, 0.0, 0.0);
            add(Prim::Box, w * 0.32, base, h, off);
            add(Prim::Spire, w * 0.36, h, h + w * 0.9, off);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Maximum protrusion of decoration from the tower surface.
    const DECOR_DEPTH: f32 = 0.62;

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
        let mut geo = StageGeometry::default();
        let mut lights = Vec::new();
        build_tower(
            &profile,
            60.0,
            &decor,
            &Palette::default(),
            3,
            &mut geo,
            &mut lights,
        );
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
    }
}
