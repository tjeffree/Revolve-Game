//! Mesh building in two spaces.
//!
//! * **Cylindrical** vertices are `(theta, y, r)`; the vertex shader wraps them.
//! * **Local** vertices are ordinary metres, placed by an instance transform.
//!
//! Builders never worry about winding: each quad is flipped to face its own
//! normal when it is emitted.

use crate::math::cylindrical::{TowerProfile, radial, tangent, to_world};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use std::f32::consts::TAU;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub mat: u32,
}

/// Material ids understood by `world.wgsl`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Mat {
    Wall = 0,
    Ledge = 1,
    Iron = 2,
    Brass = 3,
    Emissive = 4,
    Grate = 5,
    Glass = 6,
    Armor = 7,
    Cracked = 8,
    Belt = 9,
    Phase = 10,
    Slag = 11,
    Far = 12,
    /// Open ironwork: the holes are really cut out, in shadows too.
    Grating = 13,
    /// Glowing chevrons that climb: "you can jump up through this".
    Arrows = 14,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Space {
    Cyl,
    Local,
}

#[derive(Debug, Clone)]
pub struct MeshBuilder {
    pub verts: Vec<Vertex>,
    pub indices: Vec<u32>,
    space: Space,
    /// Every box so far, so that the next can keep its faces clear of them.
    pub placed: Vec<CylBox>,
    /// Boxes in other meshes nearby, to be kept clear of as well.
    pub around: Vec<CylBox>,
}

/// A curved box hugging the tower: the building block for platforms,
/// buttresses, cornices, pipes and window frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CylBox {
    /// Arc from `theta0`, running `span` radians in +theta.
    pub theta0: f32,
    pub span: f32,
    pub y0: f32,
    pub y1: f32,
    /// Radial extent measured from the tower surface.
    pub inner: f32,
    pub outer: f32,
    pub bevel: f32,
    pub color: [f32; 4],
    pub side: Mat,
    pub top: Mat,
}

/// Longest flat piece of a curved face, in metres.
const CHORD: f32 = 0.8;

impl CylBox {
    fn is_ring(&self) -> bool {
        self.span >= TAU - 1e-4
    }

    pub fn new(theta0: f32, span: f32, y0: f32, y1: f32, inner: f32, outer: f32) -> Self {
        Self {
            theta0,
            span,
            y0,
            y1,
            inner,
            outer,
            bevel: 0.0,
            color: [1.0, 1.0, 1.0, 0.0],
            side: Mat::Iron,
            top: Mat::Iron,
        }
    }

    pub fn mats(mut self, side: Mat, top: Mat) -> Self {
        self.side = side;
        self.top = top;
        self
    }

    pub fn bevel(mut self, b: f32) -> Self {
        self.bevel = b;
        self
    }

    pub fn color(mut self, rgb: [f32; 3], emissive: f32) -> Self {
        self.color = [rgb[0], rgb[1], rgb[2], emissive];
        self
    }
}

#[derive(Clone, Copy)]
struct Corner {
    pos: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
}

fn corner(pos: [f32; 3], normal: [f32; 3], uv: [f32; 2]) -> Corner {
    Corner { pos, normal, uv }
}

impl MeshBuilder {
    pub fn cylindrical() -> Self {
        Self {
            verts: Vec::new(),
            indices: Vec::new(),
            space: Space::Cyl,
            placed: Vec::new(),
            around: Vec::new(),
        }
    }

    pub fn local() -> Self {
        Self {
            space: Space::Local,
            ..Self::cylindrical()
        }
    }

    fn position(&self, c: &Corner) -> Vec3 {
        match self.space {
            Space::Cyl => to_world(c.pos[0], c.pos[1], c.pos[2]),
            Space::Local => Vec3::from(c.pos),
        }
    }

    fn normal(&self, c: &Corner) -> Vec3 {
        match self.space {
            Space::Cyl => {
                tangent(c.pos[0]) * c.normal[0]
                    + Vec3::Y * c.normal[1]
                    + radial(c.pos[0]) * c.normal[2]
            }
            Space::Local => Vec3::from(c.normal),
        }
    }

    fn quad(&mut self, q: [Corner; 4], color: [f32; 4], mat: Mat) {
        let p: Vec<Vec3> = q.iter().map(|c| self.position(c)).collect();
        let face = (p[2] - p[0]).cross(p[3] - p[1]);
        let n: Vec3 = q.iter().map(|c| self.normal(c)).sum();
        let base = self.verts.len() as u32;
        self.verts.extend(q.iter().map(|c| Vertex {
            pos: c.pos,
            normal: c.normal,
            uv: c.uv,
            color,
            mat: mat as u32,
        }));
        let order: [u32; 6] = if face.dot(n) >= 0.0 {
            [0, 1, 2, 0, 2, 3]
        } else {
            [0, 2, 1, 0, 3, 2]
        };
        self.indices.extend(order.iter().map(|i| base + i));
    }

    /// Plain round tower wall between two altitudes.
    #[cfg(test)]
    pub fn tower_wall(&mut self, profile: &TowerProfile, y0: f32, y1: f32, segments: u32) {
        self.shaped_wall(profile, (y0, y1), segments, |_, _, _| 0.0, |_, _| 0.0);
    }

    /// Tower wall set back by `recess(theta, y, radius)` metres, and torn open
    /// where `breach(theta, y)` rises toward 1. The shader finds the breach in
    /// the green channel and the nominal radius in alpha.
    pub fn shaped_wall(
        &mut self,
        profile: &TowerProfile,
        (y0, y1): (f32, f32),
        segments: u32,
        recess: impl Fn(f32, f32, f32) -> f32,
        breach: impl Fn(f32, f32) -> f32,
    ) {
        let at = |theta: f32, y: f32| {
            let r = profile.radius_at(y);
            r - recess(theta, y, r)
        };
        let rows = ((y1 - y0) / 0.75).ceil().max(1.0) as u32;
        let base = self.verts.len() as u32;
        for j in 0..=rows {
            let y = y0 + (y1 - y0) * j as f32 / rows as f32;
            let nominal = profile.radius_at(y);
            // `segments + 1` columns: the last repeats the first at theta = TAU
            // so UVs stay continuous while positions coincide exactly.
            for i in 0..=segments {
                let theta = TAU * i as f32 / segments as f32;
                // The seam column must match the first exactly.
                let t = if i == segments { 0.0 } else { theta };
                const E: f32 = 0.02;
                let r = at(t, y);
                let across = (at(t + E, y) - at(t - E, y)) / (2.0 * E * r);
                let up = (at(t, y + 0.1) - at(t, y - 0.1)) / 0.2;
                let n = Vec3::new(-across, -up, 1.0).normalize();
                self.verts.push(Vertex {
                    pos: [theta, y, r],
                    normal: n.to_array(),
                    uv: [theta * nominal, y],
                    color: [1.0, 1.0 - breach(t, y), 1.0, nominal],
                    mat: Mat::Wall as u32,
                });
            }
        }
        let w = segments + 1;
        for j in 0..rows {
            for i in 0..segments {
                let a = base + j * w + i;
                // Outward-facing with +theta to the right and +y up.
                self.indices
                    .extend([a, a + 1, a + w + 1, a, a + w + 1, a + w]);
            }
        }
    }

    pub fn cyl_box(&mut self, b: &CylBox, profile: &TowerProfile) {
        self.cyl_box_at(b, |y| profile.radius_at(y));
    }

    /// `radius` maps altitude to the surface the box sits on.
    pub fn cyl_box_at(&mut self, b: &CylBox, radius: impl Fn(f32) -> f32) {
        let b = self.settle(b, radius((b.y0 + b.y1) * 0.5) + b.outer);
        self.placed.push(b);
        self.raw_box(&b, radius);
    }

    /// Two faces in one plane flicker as the view moves, because rounding
    /// decides which of them is in front. Grow `b` by a hair wherever it would
    /// share a plane with something already here; the newcomer always wins.
    fn settle(&self, b: &CylBox, r: f32) -> CylBox {
        const CLEAR: f32 = 0.006;
        // Curved fronts are made of flat chords, which sag by this much more.
        let front = 0.004 + CHORD * CHORD / (8.0 * r);
        let near = |a: f32, b: f32, gap: f32| (a - b).abs() < gap * 0.9;
        let mut b = *b;
        // Growing can bring a face level with another, so look again.
        for _ in 0..12 {
            let before = b;
            for a in self.around.iter().chain(&self.placed) {
                let tall = a.y1.min(b.y1) - a.y0.max(b.y0);
                let deep = a.outer.min(b.outer) - a.inner.max(b.inner);
                if tall < -CLEAR || deep < -CLEAR {
                    continue;
                }
                let apart = (b.theta0 + b.span * 0.5) - (a.theta0 + a.span * 0.5);
                let a0 = a.theta0 + (apart / TAU).round() * TAU;
                let (a1, b1) = (a0 + a.span, b.theta0 + b.span);
                let arc = (a1.min(b1) - a0.max(b.theta0)) * r;
                // Patches narrower than this are too small to see.
                let (tall, deep, arc) = (tall > 0.01, deep > 0.01, arc > 0.01);
                if arc && deep && near(a.y1, b.y1, CLEAR) {
                    b.y1 = a.y1 + CLEAR;
                }
                if arc && deep && near(a.y0, b.y0, CLEAR) {
                    b.y0 = a.y0 - CLEAR;
                }
                if arc && tall && near(a.outer, b.outer, front) {
                    b.outer = a.outer + front;
                }
                if tall && deep && !a.is_ring() && !b.is_ring() {
                    if near(a0 * r, b.theta0 * r, CLEAR) {
                        b.span += b.theta0 - (a0 - CLEAR / r);
                        b.theta0 = a0 - CLEAR / r;
                    }
                    if near(a1 * r, (b.theta0 + b.span) * r, CLEAR) {
                        b.span = a1 + CLEAR / r - b.theta0;
                    }
                }
            }
            if b == before {
                break;
            }
        }
        b
    }

    fn raw_box(&mut self, b: &CylBox, radius: impl Fn(f32) -> f32) {
        let full = b.is_ring();
        let r_mid = radius((b.y0 + b.y1) * 0.5) + b.outer;
        let segs = ((b.span * r_mid) / CHORD).ceil().clamp(1.0, 400.0) as u32;
        let rows = ((b.y1 - b.y0) / 1.5).ceil().max(1.0) as u32;
        let bev = b
            .bevel
            .min((b.y1 - b.y0) * 0.45)
            .min((b.outer - b.inner) * 0.45);
        let th = |i: u32| b.theta0 + b.span * i as f32 / segs as f32;
        let (yb, yt) = (b.y0 + bev, b.y1 - bev);
        let half = std::f32::consts::FRAC_1_SQRT_2;

        for i in 0..segs {
            let (t0, t1) = (th(i), th(i + 1));
            let (u0, u1) = ((t0 - b.theta0) * r_mid, (t1 - b.theta0) * r_mid);
            // Outer face.
            for j in 0..rows {
                let ya = yb + (yt - yb) * j as f32 / rows as f32;
                let yc = yb + (yt - yb) * (j + 1) as f32 / rows as f32;
                let (ra, rc) = (radius(ya) + b.outer, radius(yc) + b.outer);
                let n = [0.0, 0.0, 1.0];
                self.quad(
                    [
                        corner([t0, ya, ra], n, [u0, ya - b.y0]),
                        corner([t1, ya, ra], n, [u1, ya - b.y0]),
                        corner([t1, yc, rc], n, [u1, yc - b.y0]),
                        corner([t0, yc, rc], n, [u0, yc - b.y0]),
                    ],
                    b.color,
                    b.side,
                );
            }
            let (rt, rb) = (radius(b.y1), radius(b.y0));
            let (ro_t, ro_b) = (rt + b.outer - bev, rb + b.outer - bev);
            // Top and bottom.
            let depth = b.outer - bev - b.inner;
            for (y, r_in, r_out, ny, mat) in [
                (b.y1, rt + b.inner, ro_t, 1.0, b.top),
                (b.y0, rb + b.inner, ro_b, -1.0, b.side),
            ] {
                let n = [0.0, ny, 0.0];
                self.quad(
                    [
                        corner([t0, y, r_in], n, [u0, 0.0]),
                        corner([t1, y, r_in], n, [u1, 0.0]),
                        corner([t1, y, r_out], n, [u1, depth]),
                        corner([t0, y, r_out], n, [u0, depth]),
                    ],
                    b.color,
                    mat,
                );
            }
            if bev > 0.0 {
                // Chamfered lips catch the key light and outline every ledge.
                let lit = [
                    b.color[0] * 1.35,
                    b.color[1] * 1.35,
                    b.color[2] * 1.35,
                    b.color[3],
                ];
                for (y_in, y_out, r_in, r_out, ny) in [
                    (b.y1, yt, ro_t, radius(yt) + b.outer, half),
                    (b.y0, yb, ro_b, radius(yb) + b.outer, -half),
                ] {
                    let n = [0.0, ny, half];
                    self.quad(
                        [
                            corner([t0, y_in, r_in], n, [u0, 0.0]),
                            corner([t1, y_in, r_in], n, [u1, 0.0]),
                            corner([t1, y_out, r_out], n, [u1, bev]),
                            corner([t0, y_out, r_out], n, [u0, bev]),
                        ],
                        lit,
                        b.side,
                    );
                }
            }
        }
        if !full {
            for (t, nt) in [(b.theta0, -1.0), (b.theta0 + b.span, 1.0)] {
                for j in 0..rows {
                    let ya = b.y0 + (b.y1 - b.y0) * j as f32 / rows as f32;
                    let yc = b.y0 + (b.y1 - b.y0) * (j + 1) as f32 / rows as f32;
                    let (ra, rc) = (radius(ya), radius(yc));
                    let n = [nt, 0.0, 0.0];
                    self.quad(
                        [
                            corner([t, ya, ra + b.inner], n, [0.0, ya - b.y0]),
                            corner([t, ya, ra + b.outer], n, [b.outer - b.inner, ya - b.y0]),
                            corner([t, yc, rc + b.outer], n, [b.outer - b.inner, yc - b.y0]),
                            corner([t, yc, rc + b.inner], n, [0.0, yc - b.y0]),
                        ],
                        b.color,
                        b.side,
                    );
                }
            }
        }
    }

    /// Tilt every vertex added since `from` so that it climbs `rise` metres
    /// over the arc from `theta0` across `span`.
    pub fn shear(
        &mut self,
        from: usize,
        theta0: f32,
        span: f32,
        rise: f32,
        radius: impl Fn(f32) -> f32,
    ) {
        for v in &mut self.verts[from..] {
            let y = v.pos[1] + rise * (v.pos[0] - theta0) / span;
            v.pos[2] += radius(y) - radius(v.pos[1]);
            v.pos[1] = y;
            let grade = rise / (span * v.pos[2]);
            let [nx, ny, nz] = v.normal;
            v.normal = Vec3::new(nx - grade * ny, ny, nz).normalize().to_array();
        }
    }

    /// A straight girder from `a` to `b`, each `(theta, y)`, `thick` metres
    /// deep and spanning `(inner, outer)` from the surface.
    #[allow(clippy::too_many_arguments)]
    pub fn strut(
        &mut self,
        a: (f32, f32),
        b: (f32, f32),
        thick: f32,
        (inner, outer): (f32, f32),
        mat: Mat,
        rgb: [f32; 3],
        radius: impl Fn(f32) -> f32 + Copy,
    ) {
        let from = self.verts.len();
        let (half, span) = (thick * 0.5, b.0 - a.0);
        let bar = CylBox::new(a.0, span, a.1 - half, a.1 + half, inner, outer)
            .bevel(0.04)
            .mats(mat, mat)
            .color(rgb, 0.0);
        // Not where it will end up, so it has nothing to settle against yet.
        self.raw_box(&bar, radius);
        self.shear(from, a.0, span, b.1 - a.1, radius);
    }

    /// A single curved sheet facing outward, `offset` from the surface. `u`
    /// counts whole cells across the span and `v` runs upward in metres, so
    /// repeating patterns always finish cleanly at both ends.
    #[allow(clippy::too_many_arguments)]
    pub fn cyl_panel(
        &mut self,
        (theta0, span): (f32, f32),
        (y0, y1): (f32, f32),
        offset: f32,
        cells: f32,
        color: [f32; 4],
        mat: Mat,
        radius: impl Fn(f32) -> f32,
    ) {
        let r_mid = radius((y0 + y1) * 0.5) + offset;
        let segs = ((span * r_mid) / 0.8).ceil().clamp(1.0, 400.0) as u32;
        let (r0, r1) = (radius(y0) + offset, radius(y1) + offset);
        let n = [0.0, 0.0, 1.0];
        for i in 0..segs {
            let (f0, f1) = (i as f32 / segs as f32, (i + 1) as f32 / segs as f32);
            let (t0, t1) = (theta0 + span * f0, theta0 + span * f1);
            let (u0, u1) = (cells * f0, cells * f1);
            self.quad(
                [
                    corner([t0, y0, r0], n, [u0, 0.0]),
                    corner([t1, y0, r0], n, [u1, 0.0]),
                    corner([t1, y1, r1], n, [u1, y1 - y0]),
                    corner([t0, y1, r1], n, [u0, y1 - y0]),
                ],
                color,
                mat,
            );
        }
    }

    /// Flat annulus at altitude 0 (the slag / storm surface).
    pub fn annulus(&mut self, r0: f32, r1: f32, segments: u32, rings: u32, mat: Mat) {
        for k in 0..rings {
            let ra = r0 + (r1 - r0) * (k as f32 / rings as f32).powi(2);
            let rb = r0 + (r1 - r0) * ((k + 1) as f32 / rings as f32).powi(2);
            for i in 0..segments {
                let t0 = TAU * i as f32 / segments as f32;
                let t1 = TAU * (i + 1) as f32 / segments as f32;
                let n = [0.0, 1.0, 0.0];
                self.quad(
                    [
                        corner([t0, 0.0, ra], n, [t0, ra]),
                        corner([t1, 0.0, ra], n, [t1, ra]),
                        corner([t1, 0.0, rb], n, [t1, rb]),
                        corner([t0, 0.0, rb], n, [t0, rb]),
                    ],
                    [1.0, 1.0, 1.0, 1.0],
                    mat,
                );
            }
        }
    }

    // --- Local primitives (unit size, centred on the origin) ---------------

    /// General hexahedron: `lo`/`hi` are the half extents of the bottom and
    /// top rectangles, so tapering gives wedges and pyramids.
    pub fn hexa(&mut self, lo: (f32, f32), hi: (f32, f32), y0: f32, y1: f32) {
        let b = [
            Vec3::new(-lo.0, y0, -lo.1),
            Vec3::new(lo.0, y0, -lo.1),
            Vec3::new(lo.0, y0, lo.1),
            Vec3::new(-lo.0, y0, lo.1),
        ];
        let t = [
            Vec3::new(-hi.0, y1, -hi.1),
            Vec3::new(hi.0, y1, -hi.1),
            Vec3::new(hi.0, y1, hi.1),
            Vec3::new(-hi.0, y1, hi.1),
        ];
        self.flat_quad([b[0], b[1], b[2], b[3]], -Vec3::Y);
        self.flat_quad([t[0], t[1], t[2], t[3]], Vec3::Y);
        for i in 0..4 {
            let k = (i + 1) % 4;
            let mid = (b[i] + b[k] + t[i] + t[k]) * 0.25 - Vec3::Y * (y0 + y1) * 0.5;
            let mut n = (b[k] - b[i]).cross(t[i] - b[i]);
            if n.length_squared() < 1e-12 {
                n = (b[k] - b[i]).cross(t[k] - b[k]);
            }
            let n = n.normalize_or_zero();
            let n = if n.dot(mid) < 0.0 { -n } else { n };
            self.flat_quad([b[i], b[k], t[k], t[i]], n);
        }
    }

    fn flat_quad(&mut self, p: [Vec3; 4], n: Vec3) {
        let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let c = |i: usize| corner(p[i].to_array(), n.to_array(), uv[i]);
        self.quad([c(0), c(1), c(2), c(3)], [1.0; 4], Mat::Armor);
    }

    /// Box with 45 degree edges along Y; reads as machined plate, not a cube.
    pub fn bevel_box(&mut self) {
        let (h, c) = (0.5, 0.36);
        self.hexa((c, c), (h, h), -h, -c);
        self.hexa((h, h), (h, h), -c, c);
        self.hexa((h, h), (c, c), c, h);
    }

    pub fn cylinder(&mut self, sides: u32, r_bottom: f32, r_top: f32) {
        let slope = r_bottom - r_top;
        for i in 0..sides {
            let a0 = TAU * i as f32 / sides as f32;
            let a1 = TAU * (i + 1) as f32 / sides as f32;
            let (d0, d1) = (radial(a0), radial(a1));
            let n0 = (d0 + Vec3::Y * slope).normalize();
            let n1 = (d1 + Vec3::Y * slope).normalize();
            let (y0, y1) = (Vec3::Y * -0.5, Vec3::Y * 0.5);
            let v = |p: Vec3, n: Vec3, u: f32, w: f32| corner(p.to_array(), n.to_array(), [u, w]);
            self.quad(
                [
                    v(d0 * r_bottom + y0, n0, a0, 0.0),
                    v(d1 * r_bottom + y0, n1, a1, 0.0),
                    v(d1 * r_top + y1, n1, a1, 1.0),
                    v(d0 * r_top + y1, n0, a0, 1.0),
                ],
                [1.0; 4],
                Mat::Armor,
            );
            for (y, r, n) in [(y0, r_bottom, -Vec3::Y), (y1, r_top, Vec3::Y)] {
                if r > 1e-3 {
                    self.quad(
                        [
                            v(y, n, 0.5, 0.5),
                            v(d0 * r + y, n, 0.0, 0.0),
                            v(d1 * r + y, n, 1.0, 0.0),
                            v(d1 * r + y, n, 1.0, 0.0),
                        ],
                        [1.0; 4],
                        Mat::Armor,
                    );
                }
            }
        }
    }

    pub fn bell(&mut self, sides: u32) {
        // Radius and height down the outside of a church bell.
        const SHAPE: [(f32, f32); 8] = [
            (0.0, 0.50),
            (0.16, 0.48),
            (0.24, 0.38),
            (0.27, 0.10),
            (0.33, -0.20),
            (0.44, -0.40),
            (0.50, -0.50),
            (0.36, -0.46),
        ];
        for w in SHAPE.windows(2) {
            let ((r0, y0), (r1, y1)) = (w[0], w[1]);
            // Outward normal of this band; the last one faces down.
            let n = Vec3::new(y0 - y1, r1 - r0, 0.0).normalize_or_zero();
            for i in 0..sides {
                let a = |k: u32| TAU * k as f32 / sides as f32;
                let (d0, d1) = (radial(a(i)), radial(a(i + 1)));
                let v = |d: Vec3, r: f32, y: f32, u: f32| {
                    corner(
                        (d * r + Vec3::Y * y).to_array(),
                        (d * n.x + Vec3::Y * n.y).to_array(),
                        [u, y],
                    )
                };
                let (u0, u1) = (a(i) * 0.5, a(i + 1) * 0.5);
                self.quad(
                    [
                        v(d0, r1, y1, u0),
                        v(d1, r1, y1, u1),
                        v(d1, r0, y0, u1),
                        v(d0, r0, y0, u0),
                    ],
                    [1.0; 4],
                    Mat::Armor,
                );
            }
        }
    }

    pub fn sphere(&mut self, lat: u32, lon: u32) {
        let p = |i: u32, j: u32| {
            let phi = std::f32::consts::PI * i as f32 / lat as f32;
            let d = radial(TAU * j as f32 / lon as f32) * phi.sin() + Vec3::Y * phi.cos();
            corner(
                (d * 0.5).to_array(),
                d.to_array(),
                [j as f32 / lon as f32, i as f32 / lat as f32],
            )
        };
        for i in 0..lat {
            for j in 0..lon {
                self.quad(
                    [p(i, j), p(i, j + 1), p(i + 1, j + 1), p(i + 1, j)],
                    [1.0; 4],
                    Mat::Armor,
                );
            }
        }
    }

    /// Toothed ring in the XY plane, facing +Z. Radius 0.5, depth 1.
    pub fn gear(&mut self, teeth: u32) {
        let steps = teeth * 4;
        let r = |i: u32| if (i / 2).is_multiple_of(2) { 0.5 } else { 0.41 };
        let inner = 0.27;
        let dir = |i: u32| {
            let a = TAU * i as f32 / steps as f32;
            Vec3::new(a.cos(), a.sin(), 0.0)
        };
        for i in 0..steps {
            let (d0, d1) = (dir(i), dir(i + 1));
            let (r0, r1) = (r(i), r((i + 1) % steps));
            for z in [-0.5, 0.5] {
                let o = Vec3::Z * z;
                self.flat_quad(
                    [d0 * inner + o, d1 * inner + o, d1 * r1 + o, d0 * r0 + o],
                    Vec3::Z * z.signum(),
                );
            }
            let (f, b) = (Vec3::Z * 0.5, Vec3::Z * -0.5);
            let edge = d1 * r1 - d0 * r0;
            let mut n = edge.cross(Vec3::Z).normalize_or_zero();
            if n.dot(d0) < -1e-3 {
                n = -n;
            }
            self.flat_quad([d0 * r0 + b, d1 * r1 + b, d1 * r1 + f, d0 * r0 + f], n);
            self.flat_quad(
                [
                    d0 * inner + b,
                    d1 * inner + b,
                    d1 * inner + f,
                    d0 * inner + f,
                ],
                -(d0 + d1).normalize(),
            );
        }
    }
}

/// Rigid primitives available to `vs_local` instances.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum Prim {
    /// Unit cube with chamfered top and bottom edges.
    Box = 0,
    /// Box tapering to half width at the top.
    Taper = 1,
    /// Square pyramid.
    Spire = 2,
    Cone = 3,
    Sphere = 4,
    Gear = 5,
    /// Hollow-mouthed bell, a metre tall and wide.
    Bell = 6,
}

pub const PRIM_COUNT: usize = 7;

pub fn build_prim(p: usize) -> MeshBuilder {
    let mut m = MeshBuilder::local();
    match p {
        0 => m.bevel_box(),
        1 => m.hexa((0.5, 0.5), (0.26, 0.30), -0.5, 0.5),
        2 => m.hexa((0.5, 0.5), (0.0, 0.0), -0.5, 0.5),
        3 => m.cylinder(14, 0.5, 0.0),
        4 => m.sphere(10, 16),
        5 => m.gear(12),
        _ => m.bell(18),
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(m: &MeshBuilder, i: u32) -> (Vec3, Vec3) {
        let v = &m.verts[i as usize];
        let c = corner(v.pos, v.normal, v.uv);
        (m.position(&c), m.normal(&c))
    }

    fn assert_winding(m: &MeshBuilder, what: &str) {
        for t in m.indices.chunks(3) {
            let (a, na) = world(m, t[0]);
            let (b, nb) = world(m, t[1]);
            let (c, nc) = world(m, t[2]);
            let face = (b - a).cross(c - a);
            if face.length() > 1e-6 {
                assert!(
                    face.dot(na + nb + nc) >= -1e-6,
                    "{what}: triangle faces away from its normal"
                );
            }
        }
    }

    #[test]
    fn every_primitive_faces_outward() {
        for p in 0..PRIM_COUNT {
            let m = build_prim(p);
            assert!(!m.indices.is_empty());
            assert!(m.indices.iter().all(|i| (*i as usize) < m.verts.len()));
            assert!(
                m.verts
                    .iter()
                    .all(|v| (Vec3::from(v.normal).length() - 1.0).abs() < 0.01)
            );
            assert_winding(&m, &format!("prim {p}"));
        }
    }

    #[test]
    fn tower_and_boxes_face_outward() {
        let p = TowerProfile::new(vec![(0.0, 10.0), (20.0, 20.0)]);
        let mut m = MeshBuilder::cylindrical();
        m.tower_wall(&p, -5.0, 25.0, 64);
        m.cyl_box(&CylBox::new(6.1, 0.4, 3.0, 3.5, -0.2, 2.0).bevel(0.08), &p);
        m.cyl_box(&CylBox::new(0.0, TAU, 9.0, 9.5, -0.2, 2.0), &p);
        assert_winding(&m, "tower");
    }

    #[test]
    fn sheared_boxes_and_shaped_walls_still_face_outward() {
        let p = TowerProfile::new(vec![(0.0, 10.0), (20.0, 20.0)]);
        let mut m = MeshBuilder::cylindrical();
        for (a, b) in [((0.2, 3.0), (0.9, 7.0)), ((6.0, 9.0), (6.6, 5.0))] {
            m.strut(a, b, 0.4, (-0.2, 2.0), Mat::Iron, [1.0; 3], |y| {
                p.radius_at(y)
            });
        }
        let top = m.verts.iter().map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!((top - 9.2).abs() < 0.01, "{top}");
        m.shaped_wall(
            &p,
            (0.0, 20.0),
            96,
            |t, y, _| 0.4 + 0.4 * (t * 6.0 + y).sin(),
            |_, _| 0.0,
        );
        assert_winding(&m, "sheared");
    }

    #[test]
    fn wall_seam_is_watertight() {
        let p = TowerProfile::new(vec![(0.0, 10.0), (20.0, 20.0)]);
        let mut m = MeshBuilder::cylindrical();
        let segs = 96;
        m.tower_wall(&p, 0.0, 20.0, segs);
        for row in m.verts.chunks(segs as usize + 1) {
            let first = to_world(row[0].pos[0], row[0].pos[1], row[0].pos[2]);
            let l = row.last().unwrap();
            let last = to_world(l.pos[0], l.pos[1], l.pos[2]);
            assert!((first - last).length() < 1e-3, "gap at the seam");
        }
    }
}
