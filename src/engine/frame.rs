//! Everything the renderer needs to draw one frame. Gameplay code fills a
//! [`FrameData`]; the renderer never looks at gameplay state directly.

use crate::engine::mesh::{Mat, PRIM_COUNT, Prim};
use crate::engine::pixel::Canvas;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};
use std::sync::Arc;

pub const MAX_LIGHTS: usize = 48;

#[derive(Debug, Clone, Copy)]
pub struct PointLight {
    pub pos: Vec3,
    pub radius: f32,
    pub color: Vec3,
}

/// Placement of a cylindrical mesh.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct CylInstance {
    /// dtheta, dy, dr, material phase (crack progress, belt speed...).
    pub offset: [f32; 4],
    /// rgb multiplier, visibility.
    pub tint: [f32; 4],
    /// Climb in metres per radian about the mesh's own theta 0, white heat, -.
    pub warp: [f32; 4],
}

impl CylInstance {
    pub const IDENTITY: Self = Self {
        offset: [0.0; 4],
        tint: [1.0; 4],
        warp: [0.0; 4],
    };
}

/// Placement of a rigid primitive.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct LocalInstance {
    pub rows: [[f32; 4]; 3],
    pub color: [f32; 4],
    /// material id, white flash, visibility, rim light.
    pub params: [f32; 4],
}

impl LocalInstance {
    pub fn new(m: Mat4, mat: Mat, rgb: [f32; 3], emissive: f32) -> Self {
        Self {
            rows: [
                m.row(0).to_array(),
                m.row(1).to_array(),
                m.row(2).to_array(),
            ],
            color: [rgb[0], rgb[1], rgb[2], emissive],
            params: [mat as u32 as f32, 0.0, 1.0, 0.0],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SpriteKind {
    Glow = 0,
    Spark = 1,
    Smoke = 2,
    Ring = 3,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct Sprite {
    pub pos: [f32; 4],
    pub stretch: [f32; 4],
    pub color: [f32; 4],
}

impl Sprite {
    pub fn new(kind: SpriteKind, pos: Vec3, size: f32, color: Vec4) -> Self {
        Self {
            pos: pos.extend(size).to_array(),
            stretch: [0.0, 0.0, 0.0, kind as u32 as f32],
            color: color.to_array(),
        }
    }

    pub fn stretched(mut self, half_axis: Vec3) -> Self {
        self.stretch[..3].copy_from_slice(&half_axis.to_array());
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RibbonKind {
    Beam = 0,
    Chain = 1,
    /// A shaft of light seen through haze: soft all the way across.
    Haze = 2,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct RibbonVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 3],
    pub color: [f32; 4],
}

/// Per-stratum look. Linear RGB.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub stone_a: Vec3,
    pub stone_b: Vec3,
    pub block_columns: f32,
    pub wetness: f32,
    pub metal: Vec3,
    pub rust: f32,
    pub accent: Vec3,
    pub accent2: Vec3,
    pub fog: Vec3,
    pub fog_density: f32,
    pub abyss: Vec3,
    pub sky_top: Vec3,
    pub stars: f32,
    pub sky_low: Vec3,
    pub storm: f32,
    pub key: Vec3,
    pub key_strength: f32,
    pub ambient_up: Vec3,
    pub ambient_down: Vec3,
    /// Wall skins: bearing of the first, threshold, and the two kinds.
    pub skin: Vec4,
    /// Up to three cloud decks: heights and densities.
    pub cloud_y: Vec4,
    pub cloud_d: Vec4,
    /// Bearing of the moon.
    pub moon: f32,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            stone_a: Vec3::new(0.115, 0.112, 0.125),
            stone_b: Vec3::new(0.070, 0.074, 0.092),
            block_columns: 40.0,
            wetness: 0.7,
            metal: Vec3::new(0.105, 0.105, 0.115),
            rust: 0.55,
            accent: Vec3::new(1.0, 0.36, 0.08),
            accent2: Vec3::new(0.18, 0.72, 0.95),
            fog: Vec3::new(0.026, 0.030, 0.052),
            fog_density: 0.040,
            abyss: Vec3::new(1.0, 0.24, 0.04),
            sky_top: Vec3::new(0.006, 0.008, 0.018),
            stars: 0.5,
            sky_low: Vec3::new(0.030, 0.030, 0.050),
            storm: 0.3,
            key: Vec3::new(0.62, 0.72, 1.0),
            key_strength: 2.1,
            ambient_up: Vec3::new(0.085, 0.10, 0.16),
            ambient_down: Vec3::new(0.060, 0.035, 0.030),
            skin: Vec4::new(0.0, 9.0, 0.0, 0.0),
            cloud_y: Vec4::ZERO,
            cloud_d: Vec4::ZERO,
            moon: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PostParams {
    pub aberration: f32,
    pub damage: f32,
    pub fade: f32,
    pub desaturate: f32,
    pub lightning: f32,
}

/// One dynamic cylindrical mesh: which uploaded mesh, and where it is now.
#[derive(Debug, Clone, Copy)]
pub struct CylDraw {
    pub mesh: usize,
    pub inst: CylInstance,
}

/// A pixel-art character standing in the scene.
#[derive(Debug, Clone)]
pub struct Actor {
    pub canvas: Arc<Canvas>,
    /// World position of the canvas origin (the feet).
    pub pos: Vec3,
    /// Metres per sprite pixel.
    pub pixel: f32,
    /// Toward 1 burns white; toward -1 sinks into a rim-lit silhouette.
    pub flash: f32,
    /// Sort this many metres nearer the camera than it stands.
    pub lift: f32,
    /// Draw as an additive afterimage of this colour and strength instead.
    pub ghost: Option<Vec4>,
}

#[derive(Debug, Clone)]
pub struct FrameData {
    pub time: f32,
    pub view_proj: Mat4,
    pub cam_pos: Vec3,
    pub cam_theta: f32,
    pub cam_y: f32,
    pub cam_axis_dist: f32,
    /// Extra metres above and below the camera to draw, for distant views.
    pub reach: f32,
    pub tower_radius: f32,
    /// How far the tower has been turned against the sky, in radians.
    pub turn: f32,
    pub palette: Palette,
    pub abyss_y: f32,
    /// World position and visibility of the player's contact shadow.
    pub player: Vec4,
    pub lights: Vec<PointLight>,
    pub cyl: Vec<CylDraw>,
    pub parts: [Vec<LocalInstance>; PRIM_COUNT],
    pub actors: Vec<Actor>,
    pub sprites: Vec<Sprite>,
    pub ribbons: Vec<RibbonVertex>,
    pub post: PostParams,
}

impl Default for FrameData {
    fn default() -> Self {
        Self {
            time: 0.0,
            view_proj: Mat4::IDENTITY,
            cam_pos: Vec3::ZERO,
            cam_theta: 0.0,
            cam_y: 0.0,
            cam_axis_dist: 30.0,
            reach: 0.0,
            tower_radius: 12.0,
            turn: 0.0,
            palette: Palette::default(),
            abyss_y: -1000.0,
            player: Vec4::ZERO,
            lights: Vec::new(),
            cyl: Vec::new(),
            parts: Default::default(),
            actors: Vec::new(),
            sprites: Vec::new(),
            ribbons: Vec::new(),
            post: PostParams::default(),
        }
    }
}

impl FrameData {
    pub fn part(&mut self, prim: Prim, inst: LocalInstance) {
        self.parts[prim as usize].push(inst);
    }

    pub fn light(&mut self, pos: Vec3, radius: f32, color: Vec3) {
        self.lights.push(PointLight { pos, radius, color });
    }

    /// Append a ribbon through `(left, right)` edge pairs as a triangle list.
    /// `u` runs 0..1 along the strip unless `u_scale` stretches it (chains).
    pub fn ribbon(
        &mut self,
        kind: RibbonKind,
        edges: &[(Vec3, Vec3)],
        color: impl Fn(f32) -> Vec4,
        u_scale: f32,
    ) {
        if edges.len() < 2 {
            return;
        }
        let k = kind as u32 as f32;
        let n = (edges.len() - 1) as f32;
        let vert = |i: usize, side: usize| {
            let t = i as f32 / n;
            let p = if side == 0 { edges[i].0 } else { edges[i].1 };
            RibbonVertex {
                pos: p.to_array(),
                uv: [t * u_scale, side as f32, k],
                color: color(t).to_array(),
            }
        };
        for i in 0..edges.len() - 1 {
            self.ribbons.extend([
                vert(i, 0),
                vert(i, 1),
                vert(i + 1, 1),
                vert(i, 0),
                vert(i + 1, 1),
                vert(i + 1, 0),
            ]);
        }
    }

    /// Camera-facing beam or chain between two points.
    pub fn beam(&mut self, kind: RibbonKind, a: Vec3, b: Vec3, half_width: f32, color: Vec4) {
        let axis = (b - a).normalize_or_zero();
        let view = ((a + b) * 0.5 - self.cam_pos).normalize_or_zero();
        let side = axis.cross(view).normalize_or_zero() * half_width;
        let len = (b - a).length();
        let u = if kind == RibbonKind::Chain {
            len * 2.2
        } else {
            1.0
        };
        self.ribbon(
            kind,
            &[(a - side, a + side), (b - side, b + side)],
            |_| color,
            u,
        );
    }

    /// Keep the most significant lights for the camera and drop the rest.
    pub fn cull_lights(&mut self) {
        let focus = self.cam_pos * 0.45 + Vec3::Y * self.cam_y * 0.55;
        self.lights.retain(|l| {
            l.color.max_element() > 0.001 && (l.pos.y - self.cam_y).abs() < 22.0 + l.radius
        });
        self.lights.sort_by(|a, b| {
            a.pos
                .distance_squared(focus)
                .total_cmp(&b.pos.distance_squared(focus))
        });
        self.lights.truncate(MAX_LIGHTS);
    }
}
