//! Models for the Wardens and everything they send round the ring. A Warden is
//! far too wide for one flat model, so its arms are laid out along the curve
//! of the tower piece by piece.

use crate::engine::frame::{FrameData, LocalInstance, RibbonKind, Sprite, SpriteKind};
use crate::engine::mesh::{CylBox, Mat, Prim};
use crate::engine::renderer::StageGeometry;
use crate::game::architecture::DEEPEST;
use crate::game::physics::PLAY_OFFSET;
use crate::game::stage::Stage;
use crate::game::stage_view::{frame_at, world_at};
use crate::game::warden::{
    BEAM_HEIGHT, Mood, RING_HEIGHT, VENT_REACH, VENT_TIME, Warden, WardenMove, WardenShape,
};
use crate::math::cylindrical::{delta_theta, radial, wrap_theta};
use crate::math::{lerp, smoothstep};
use glam::{Mat4, Quat, Vec3};
use std::f32::consts::{PI, TAU};

/// Metres from the Warden's middle to a shoulder.
const SHOULDER: f32 = 2.3;

/// The rails it runs on, baked with the stage.
pub fn bake(stage: &Stage, geo: &mut StageGeometry) {
    if stage.def.warden.is_none() {
        return;
    }
    let y = stage.height;
    let mut m = geo.start();
    for (at, out) in [(0.95, 0.62), (4.70, 0.50)] {
        m.cyl_box(
            &CylBox::new(0.0, TAU, y + at, y + at + 0.34, -DEEPEST - 0.15, out)
                .bevel(0.07)
                .mats(Mat::Brass, Mat::Brass)
                .color([1.2; 3], 0.0),
            &stage.profile,
        );
        let n = 48;
        for i in 0..n {
            let t = TAU * i as f32 / n as f32;
            m.cyl_box(
                &CylBox::new(
                    t,
                    TAU / n as f32 * 0.4,
                    y + at - 0.16,
                    y + at,
                    -0.2,
                    out - 0.06,
                )
                .bevel(0.03)
                .mats(Mat::Iron, Mat::Iron),
                &stage.profile,
            );
        }
    }
    geo.add(m, y, y + 6.0);
}

struct Rig<'a> {
    out: &'a mut FrameData,
    stage: &'a Stage,
    r: f32,
    flash: f32,
}

impl Rig<'_> {
    fn at(&self, theta: f32, y: f32, off: f32) -> Mat4 {
        frame_at(theta, world_at(&self.stage.profile, theta, y, off))
    }

    /// Nothing on the far side of the tower is drawn.
    fn sees(&self, theta: f32) -> bool {
        delta_theta(self.out.cam_theta, theta).abs() < 1.8
    }

    #[allow(clippy::too_many_arguments)]
    fn part(
        &mut self,
        f: Mat4,
        prim: Prim,
        at: Vec3,
        size: Vec3,
        turn: Quat,
        mat: Mat,
        rgb: Vec3,
        glow: f32,
    ) {
        let m = f * Mat4::from_scale_rotation_translation(size, turn, at);
        let mut inst = LocalInstance::new(m, mat, rgb.to_array(), glow);
        // White when struck, and always rimmed, so it stands off the wall.
        inst.params[1] = self.flash * 0.6;
        inst.params[3] = if glow > 0.0 { 0.0 } else { 0.45 };
        self.out.part(prim, inst);
    }

    fn glow(&mut self, theta: f32, y: f32, off: f32, size: f32, c: Vec3) {
        let p = world_at(&self.stage.profile, theta, y, off);
        self.out
            .sprites
            .push(Sprite::new(SpriteKind::Glow, p, size, c.extend(0.0)));
    }

    fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, c: Vec3, kind: RibbonKind) {
        let off = PLAY_OFFSET + 0.35;
        let p = |q: (f32, f32)| world_at(&self.stage.profile, q.0, q.1, off);
        let (a, b) = (p(a), p(b));
        self.out.beam(kind, a, b, width, c.extend(1.0));
    }
}

/// Where a fist is: bearing, height, and distance off the wall.
type Fist = (f32, f32, f32);

fn fist(w: &Warden, s: f32, r: f32, time: f32) -> Fist {
    let y = w.y;
    let u = w.unfolded();
    let breath = (time * 1.5 + s).sin() * 0.14;
    let rest = (
        w.theta + s * lerp(2.6, 4.5, u) / r,
        y + lerp(1.0, 2.5, u) + breath,
        lerp(0.7, 1.25, u),
    );
    let mix = |a: Fist, b: Fist, k: f32| {
        (
            wrap_theta(a.0 + delta_theta(a.0, b.0) * k),
            lerp(a.1, b.1, k),
            lerp(a.2, b.2, k),
        )
    };
    let ease = |x: f32| smoothstep(0.0, 1.0, x);
    let (m, k) = match w.mood {
        Mood::Tell(m) => (m, ease(w.charge() * 1.4)),
        Mood::Act(m) => (m, 1.0),
        Mood::Spent(m) => (m, w.swing()),
        _ => return rest,
    };
    let near = delta_theta(w.theta, w.mark) * s >= 0.0;
    match m {
        WardenMove::Slam if near => {
            let up = (w.mark, y + 7.4, 1.3);
            let down = (w.mark, y + 0.75, 1.3);
            match w.mood {
                Mood::Tell(_) => mix(rest, up, k),
                Mood::Act(_) => mix(up, down, w.swing()),
                _ => mix(rest, down, k),
            }
        }
        WardenMove::Toll => {
            let side = w.theta + s * 1.9 / r;
            let beat = (w.t * TAU / 0.8).cos() * 0.5 + 0.5;
            let height = if matches!(w.mood, Mood::Act(_)) {
                beat * 4.0
            } else {
                5.0
            };
            mix(rest, (side, y + 0.8 + height, 1.3), k)
        }
        WardenMove::Charge => mix(rest, (w.theta + s * 1.5 / r, y + 1.4, 1.4), k),
        WardenMove::Volley => mix(rest, (w.theta + s * 5.2 / r, y + 1.1, 1.3), k),
        WardenMove::Rubble | WardenMove::Roost => {
            mix(rest, (w.theta + s * 3.4 / r, y + 7.0, 1.1), k)
        }
        _ => rest,
    }
}

pub fn draw(
    stage: &Stage,
    w: &Warden,
    time: f32,
    out: &mut FrameData,
    lights: &mut Vec<(Vec3, f32, Vec3)>,
) {
    if w.mood == Mood::Dead || (w.y - out.cam_y).abs() > 24.0 {
        return;
    }
    let r = stage.profile.radius_at(w.y) + PLAY_OFFSET;
    let hot = stage.palette.accent;
    let mut g = Rig {
        out,
        stage,
        r,
        flash: w.flash,
    };
    if g.sees(w.theta) {
        body(&mut g, w, time, hot, lights);
    }
    for s in [-1.0, 1.0] {
        arm(&mut g, w, s, time, hot, lights);
    }
    heart(&mut g, w, time, lights);
    g.flash = 0.0;
    works(&mut g, w, time, hot, lights);
}

fn body(g: &mut Rig, w: &Warden, time: f32, hot: Vec3, lights: &mut Vec<(Vec3, f32, Vec3)>) {
    let v = Vec3::new;
    let id = Quat::IDENTITY;
    let u = w.unfolded();
    let tremor = if w.mood == Mood::Dying {
        (time * 50.0).sin() * 0.06
    } else {
        0.0
    };
    let bob = (time * 1.5).sin() * 0.07 * u + tremor;
    let y = w.y + lerp(1.7, 2.75, u) + bob;
    let f = g.at(w.theta, y, 0.45);
    let iron = g.stage.palette.metal * 1.9 + Vec3::splat(0.03);
    let pale = iron * 1.5;
    let trim = Vec3::splat(1.35);
    let live = if w.is_awake() { u } else { 0.12 * u };
    let burn = live * (1.6 + 5.0 * w.charge() + 0.4 * (time * 3.0).sin());

    g.part(
        f,
        Prim::Box,
        v(0.0, 0.0, 0.0),
        v(3.5, 3.5, 1.2),
        id,
        Mat::Iron,
        iron,
        0.0,
    );
    g.part(
        f,
        Prim::Box,
        v(0.0, 0.35, 0.65),
        v(2.7, 2.2, 1.0),
        id,
        Mat::Iron,
        pale,
        0.0,
    );
    g.part(
        f,
        Prim::Taper,
        v(0.0, -1.75, 0.45),
        v(2.5, 1.7, 1.3),
        Quat::from_rotation_x(PI),
        Mat::Iron,
        iron,
        0.0,
    );
    // A furnace behind bars, where a chest should be.
    g.part(
        f,
        Prim::Box,
        v(0.0, 0.25, 1.12),
        v(1.5, 1.25, 0.12),
        id,
        Mat::Emissive,
        hot,
        burn,
    );
    for k in -2..=2 {
        let x = k as f32 * 0.32;
        g.part(
            f,
            Prim::Box,
            v(x, 0.25, 1.22),
            v(0.10, 1.4, 0.10),
            id,
            Mat::Iron,
            pale,
            0.0,
        );
    }
    let flat = Quat::from_rotation_x(PI * 0.5);
    g.part(
        f,
        Prim::Gear,
        v(0.0, 1.75, 0.45),
        v(2.4, 2.4, 0.5),
        flat,
        Mat::Brass,
        trim,
        0.0,
    );
    lights.push((
        world_at(&g.stage.profile, w.theta, y, 2.6),
        9.0,
        hot * (1.4 * burn),
    ));

    // Shoulders, each on its own stretch of the curve.
    for s in [-1.0, 1.0] {
        let m = g.at(w.theta + s * SHOULDER / g.r, y + 0.9, 0.55);
        let lean = Quat::from_rotation_z(-s * 0.35);
        match w.def.shape {
            WardenShape::Ossuary => {
                let bone = v(0.52, 0.48, 0.40);
                g.part(
                    m,
                    Prim::Sphere,
                    v(0.0, 0.2, 0.2),
                    v(1.9, 1.8, 1.7),
                    id,
                    Mat::Ledge,
                    bone * 3.0,
                    0.0,
                );
                for k in 0..3 {
                    let a = Quat::from_rotation_z(-s * (0.2 + 0.45 * k as f32));
                    let at = a * v(0.0, 1.25, 0.2);
                    g.part(
                        m,
                        Prim::Spire,
                        at,
                        v(0.30, 0.9, 0.30),
                        a,
                        Mat::Ledge,
                        bone * 3.0,
                        0.0,
                    );
                }
            }
            WardenShape::Furnace => {
                g.part(
                    m,
                    Prim::Box,
                    v(0.0, 0.2, 0.2),
                    v(1.8, 1.7, 1.7),
                    lean,
                    Mat::Iron,
                    iron,
                    0.0,
                );
                for x in [-0.4, 0.4] {
                    g.part(
                        m,
                        Prim::Taper,
                        v(x, 1.6, 0.0),
                        v(0.5, 1.7, 0.5),
                        id,
                        Mat::Brass,
                        trim,
                        0.0,
                    );
                    let top = world_at(
                        &g.stage.profile,
                        w.theta + (s * SHOULDER + x) / g.r,
                        y + 3.6,
                        0.6,
                    );
                    let puff = (time * 0.8 + x + s).fract();
                    let a = 0.35 * (1.0 - puff) * live;
                    g.out.sprites.push(Sprite::new(
                        SpriteKind::Smoke,
                        top + Vec3::Y * puff * 1.6,
                        0.35 + puff * 0.8,
                        (Vec3::splat(0.20) * a).extend(a),
                    ));
                }
            }
            WardenShape::Bell => {
                let swing = Quat::from_rotation_z((time * 2.0 + s).sin() * 0.12 - s * 0.2);
                g.part(
                    m,
                    Prim::Bell,
                    v(0.0, 0.1, 0.25),
                    v(2.3, 2.2, 2.1),
                    swing,
                    Mat::Brass,
                    v(1.5, 1.35, 1.1),
                    0.0,
                );
            }
            WardenShape::Engine => {
                let spin = Quat::from_rotation_z(time * 0.9 * s);
                g.part(
                    m,
                    Prim::Gear,
                    v(0.0, 0.2, 0.5),
                    v(2.6, 2.6, 0.7),
                    spin,
                    Mat::Brass,
                    trim,
                    0.0,
                );
                g.part(
                    m,
                    Prim::Sphere,
                    v(0.0, 0.2, 0.9),
                    v(1.0, 1.0, 0.8),
                    id,
                    Mat::Iron,
                    pale,
                    0.0,
                );
            }
            WardenShape::Glass => {
                let c = g.stage.palette.accent2;
                g.part(
                    m,
                    Prim::Box,
                    v(0.0, 0.2, 0.2),
                    v(1.5, 1.5, 1.4),
                    lean,
                    Mat::Iron,
                    iron,
                    0.0,
                );
                for k in 0..4 {
                    let a = Quat::from_rotation_z(-s * (0.15 + 0.42 * k as f32));
                    let at = a * v(0.0, 1.9, -0.1);
                    let size = v(0.55, 2.3 - 0.25 * k as f32, 0.10);
                    g.part(
                        m,
                        Prim::Spire,
                        at,
                        size,
                        a,
                        Mat::Emissive,
                        c,
                        0.7 * live + 0.1,
                    );
                }
            }
            WardenShape::Crown => {
                g.part(
                    m,
                    Prim::Box,
                    v(0.0, 0.1, 0.2),
                    v(1.7, 1.4, 1.6),
                    lean,
                    Mat::Iron,
                    iron,
                    0.0,
                );
                for k in 0..5 {
                    let a = Quat::from_rotation_z(-s * (-0.3 + 0.36 * k as f32));
                    let tall = 1.2 + 0.5 * ((k * 7) % 3) as f32;
                    g.part(
                        m,
                        Prim::Spire,
                        a * v(0.0, 0.7 + tall * 0.5, 0.1),
                        v(0.34, tall, 0.34),
                        a,
                        Mat::Iron,
                        pale,
                        0.0,
                    );
                }
            }
        }
    }

    // The helm tips toward whatever it is about to do.
    let look = delta_theta(w.theta, w.mark).clamp(-0.8, 0.8) * w.charge();
    let nod = Quat::from_rotation_y(look) * Quat::from_rotation_x(lerp(0.7, 0.18, u));
    let h = g.at(w.theta, y + lerp(1.9, 2.75, u), 1.0);
    let mut head = |prim, at: Vec3, size: Vec3, turn: Quat, mat, rgb: Vec3, e: f32| {
        g.part(h, prim, nod * at, size, nod * turn, mat, rgb, e);
    };
    head(
        Prim::Box,
        v(0.0, 0.0, 0.0),
        v(1.15, 1.15, 1.15),
        id,
        Mat::Iron,
        pale,
        0.0,
    );
    head(
        Prim::Taper,
        v(0.0, 0.80, 0.0),
        v(1.05, 0.55, 1.05),
        id,
        Mat::Iron,
        iron,
        0.0,
    );
    head(
        Prim::Box,
        v(0.0, 0.26, 0.55),
        v(1.25, 0.20, 0.30),
        id,
        Mat::Brass,
        trim,
        0.0,
    );
    head(
        Prim::Box,
        v(0.0, 0.05, 0.60),
        v(0.86, 0.13, 0.08),
        id,
        Mat::Emissive,
        hot,
        live * (4.0 + 7.0 * w.charge()),
    );
    head(
        Prim::Taper,
        v(0.0, -0.62, 0.35),
        v(0.80, 0.55, 0.60),
        Quat::from_rotation_x(PI),
        Mat::Iron,
        iron,
        0.0,
    );
    let horns: &[(f32, f32)] = match w.def.shape {
        WardenShape::Crown => &[(0.0, 1.3), (0.45, 1.1), (0.9, 0.9), (1.35, 0.7)],
        WardenShape::Glass => &[(0.25, 1.5)],
        WardenShape::Engine => &[(1.35, 0.7)],
        WardenShape::Furnace => &[(1.0, 0.8)],
        _ => &[(0.75, 1.1)],
    };
    for (a, long) in horns {
        for s in [-1.0, 1.0] {
            let turn = Quat::from_rotation_z(-s * a);
            let at = turn * v(0.0, 0.75 + long * 0.5, -0.05);
            head(
                Prim::Spire,
                at,
                v(0.24, *long, 0.24),
                turn,
                Mat::Brass,
                trim,
                0.0,
            );
        }
    }
    let eye = y + lerp(1.9, 2.75, u);
    g.glow(
        w.theta,
        eye,
        1.8,
        1.3,
        hot * (0.25 + 0.9 * w.charge()) * live,
    );
}

fn arm(g: &mut Rig, w: &Warden, s: f32, time: f32, hot: Vec3, lights: &mut Vec<(Vec3, f32, Vec3)>) {
    let u = w.unfolded();
    let from = (w.theta + s * SHOULDER / g.r, w.y + lerp(2.4, 3.8, u), 0.9);
    let to = fist(w, s, g.r, time);
    let iron = g.stage.palette.metal * 1.8 + Vec3::splat(0.03);
    let n = 8;
    let span = delta_theta(from.0, to.0);
    let point = |k: i32| {
        let f = k as f32 / n as f32;
        // Hydraulics bow outward and up between shoulder and wrist.
        let bow = (f * PI).sin();
        (
            from.0 + span * f,
            lerp(from.1, to.1, f) + bow * 0.7 * u,
            lerp(from.2, to.2, f) + bow * 0.25,
        )
    };
    for k in 0..n {
        let (a, b) = (point(k), point(k + 1));
        let mid = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5, (a.2 + b.2) * 0.5);
        if !g.sees(mid.0) {
            continue;
        }
        let dx = delta_theta(a.0, b.0) * g.r;
        let dy = b.1 - a.1;
        let turn = Quat::from_rotation_z(dy.atan2(dx));
        let f = g.at(mid.0, mid.1, mid.2);
        let long = dx.hypot(dy) + 0.12;
        let thick = if k % 2 == 0 { 0.62 } else { 0.44 };
        let (mat, rgb) = if k % 2 == 0 {
            (Mat::Iron, iron)
        } else {
            (Mat::Brass, Vec3::splat(1.3))
        };
        g.part(
            f,
            Prim::Box,
            Vec3::ZERO,
            Vec3::new(long, thick, thick),
            turn,
            mat,
            rgb,
            0.0,
        );
        if k == 3 {
            g.part(
                f,
                Prim::Gear,
                Vec3::Z * 0.3,
                Vec3::new(1.0, 1.0, 0.3),
                turn,
                Mat::Brass,
                Vec3::splat(1.5),
                0.0,
            );
        }
    }
    if !g.sees(to.0) {
        return;
    }
    let f = g.at(to.0, to.1, to.2);
    let v = Vec3::new;
    let id = Quat::IDENTITY;
    let pale = iron * 1.5;
    g.part(
        f,
        Prim::Box,
        v(0.0, 0.0, 0.0),
        v(1.7, 1.45, 1.5),
        id,
        Mat::Iron,
        pale,
        0.0,
    );
    for k in -1..=1 {
        g.part(
            f,
            Prim::Box,
            v(k as f32 * 0.52, -0.62, 0.25),
            v(0.46, 0.50, 1.1),
            id,
            Mat::Iron,
            iron,
            0.0,
        );
    }
    g.part(
        f,
        Prim::Gear,
        v(0.0, 0.1, 0.80),
        v(1.1, 1.1, 0.16),
        Quat::from_rotation_z(time),
        Mat::Brass,
        Vec3::splat(1.5),
        0.0,
    );
    let heat = w.charge()
        + if matches!(w.mood, Mood::Act(_)) {
            1.0
        } else {
            0.0
        };
    if heat > 0.0 {
        g.part(
            f,
            Prim::Sphere,
            v(0.0, 0.1, 0.86),
            Vec3::splat(0.42),
            id,
            Mat::Emissive,
            hot,
            6.0 * heat,
        );
        g.glow(to.0, to.1, 2.2, 1.8, hot * 0.7 * heat);
        lights.push((
            world_at(&g.stage.profile, to.0, to.1, 2.6),
            6.0,
            hot * 5.0 * heat,
        ));
    }
}

fn heart(g: &mut Rig, w: &Warden, time: f32, lights: &mut Vec<(Vec3, f32, Vec3)>) {
    let theta = w.heart();
    let live = match (w.is_awake(), w.is_shut()) {
        (true, true) => 0.10,
        (true, false) => w.unfolded(),
        _ => 0.15,
    };
    let blood = Vec3::new(1.0, 0.16, 0.10);
    // Beats faster as it weakens.
    let rate = 1.1 + 0.5 * w.phase() as f32;
    let beat = (time * rate * PI).sin().abs().powi(6);
    // Pipes carry the pulse along the wall from one side to the other.
    for s in [-1.0, 1.0] {
        let n = 18;
        for k in 0..n {
            let a = |k: i32| theta + s * (0.9 / g.r + (PI - 1.6 / g.r) * k as f32 / n as f32);
            let (t0, t1) = (a(k), a(k + 1));
            if !g.sees(t0) {
                continue;
            }
            let y = |k: i32| w.y + 2.1 + 0.22 * ((k % 2) as f32 - 0.5);
            let pulse = (time * rate * PI - k as f32 * 0.35).sin().abs().powi(6);
            let c = blood * (0.10 + 0.9 * pulse * live) + Vec3::splat(0.03);
            let p = |t: f32, y: f32| world_at(&g.stage.profile, t, y, 0.72);
            let (p0, p1) = (p(t0, y(k)), p(t1, y(k + 1)));
            g.out.beam(RibbonKind::Chain, p0, p1, 0.12, c.extend(1.0));
        }
    }
    // Where it is about to vent: a red floor closing in, then steam.
    if let Some((at, t)) = w.vent
        && g.sees(at)
    {
        let k = (t / VENT_TIME).min(1.0);
        let pos =
            |x: f32, y: f32| world_at(&g.stage.profile, at + x / g.r, w.y + y, PLAY_OFFSET + 0.2);
        let warn = blood * (0.5 + 2.2 * k);
        for s in [-1.0, 1.0] {
            let edge = pos(s * VENT_REACH, 0.05);
            g.out.beam(
                RibbonKind::Haze,
                edge,
                pos(s * VENT_REACH, 2.6),
                0.5,
                (warn * 0.6).extend(1.0),
            );
        }
        g.out.beam(
            RibbonKind::Beam,
            pos(-VENT_REACH, 0.08),
            pos(VENT_REACH, 0.08),
            0.10 + 0.14 * k,
            warn.extend(1.0),
        );
    }
    if !g.sees(theta) {
        return;
    }
    let v = Vec3::new;
    let id = Quat::IDENTITY;
    let f = g.at(theta, w.y + 1.65, 0.55);
    let iron = g.stage.palette.metal * 1.7 + Vec3::splat(0.03);
    g.part(
        f,
        Prim::Box,
        v(0.0, 0.0, -0.15),
        v(2.3, 2.9, 0.7),
        id,
        Mat::Iron,
        iron,
        0.0,
    );
    g.part(
        f,
        Prim::Spire,
        v(0.0, 2.0, -0.1),
        v(1.6, 1.1, 0.6),
        id,
        Mat::Brass,
        Vec3::splat(1.3),
        0.0,
    );
    let spin = Quat::from_rotation_z(time * 0.5);
    g.part(
        f,
        Prim::Gear,
        v(0.0, 0.0, 0.32),
        v(2.2, 2.2, 0.26),
        spin,
        Mat::Brass,
        Vec3::splat(1.5),
        0.0,
    );
    let size = 1.0 + 0.16 * beat;
    g.part(
        f,
        Prim::Sphere,
        v(0.0, 0.0, 0.55),
        Vec3::splat(size),
        id,
        Mat::Emissive,
        blood,
        live * (1.6 + 4.0 * beat),
    );
    for k in 0..4 {
        let a = Quat::from_rotation_z(k as f32 * PI * 0.5 + PI * 0.25);
        g.part(
            f,
            Prim::Box,
            a * v(0.0, 0.62, 0.85),
            v(0.10, 0.75, 0.14),
            a,
            Mat::Iron,
            iron * 1.6,
            0.0,
        );
    }
    let c = blood * live * (0.35 + 0.8 * beat);
    g.glow(theta, w.y + 1.65, 1.7, 2.6, c);
    let at = world_at(&g.stage.profile, theta, w.y + 1.7, 2.6) + radial(theta) * 0.2;
    lights.push((at, 10.0, blood * live * (2.5 + 6.0 * beat)));
}

/// Marks, rings, beams and falling stone.
fn works(g: &mut Rig, w: &Warden, time: f32, hot: Vec3, lights: &mut Vec<(Vec3, f32, Vec3)>) {
    let y = w.y;
    let r = g.r;
    let warn = Vec3::new(1.0, 0.22, 0.10);
    if w.mood == Mood::Tell(WardenMove::Slam) && g.sees(w.mark) {
        let k = w.charge();
        let pulse = 0.6 + 0.4 * (time * (8.0 + 16.0 * k)).sin();
        g.line(
            (w.mark, y),
            (w.mark, y + 8.0),
            1.8,
            warn * (0.10 + 0.40 * k * pulse),
            RibbonKind::Haze,
        );
        let half = 1.8 / r;
        for e in 0..6 {
            let a = |e: i32| w.mark - half + 2.0 * half * e as f32 / 6.0;
            g.line(
                (a(e), y + 0.08),
                (a(e + 1), y + 0.08),
                0.10,
                warn * (0.5 + 1.6 * k),
                RibbonKind::Beam,
            );
        }
    }
    if let Mood::Tell(WardenMove::Charge) | Mood::Act(WardenMove::Charge) = w.mood {
        for s in [-1.0, 1.0] {
            let t = w.theta + s * 1.8 / r;
            if g.sees(t) {
                g.glow(t, y + 0.9, 1.4, 1.6, hot * (0.5 + 1.2 * w.charge()));
                lights.push((world_at(&g.stage.profile, t, y + 0.9, 2.0), 6.0, hot * 6.0));
            }
        }
    }
    for d in &w.drops {
        if !g.sees(d.theta) || d.t < 0.0 {
            continue;
        }
        let p = d.progress();
        g.line(
            (d.theta, y),
            (d.theta, y + 9.0),
            0.9,
            warn * (0.08 + 0.30 * p),
            RibbonKind::Haze,
        );
        let half = 0.9 / r;
        g.line(
            (d.theta - half, y + 0.08),
            (d.theta + half, y + 0.08),
            0.08,
            warn * (0.4 + 1.4 * p),
            RibbonKind::Beam,
        );
        // Hangs, then drops all at once.
        let fall = smoothstep(0.62, 1.0, p).powi(2);
        let f = g.at(d.theta, y + 0.6 + 9.0 * (1.0 - fall), PLAY_OFFSET);
        let tumble = Quat::from_rotation_z(p * 5.0) * Quat::from_rotation_y(p * 3.0);
        g.part(
            f,
            Prim::Box,
            Vec3::ZERO,
            Vec3::new(1.3, 1.1, 1.2),
            tumble,
            Mat::Ledge,
            Vec3::splat(1.5),
            0.0,
        );
    }
    for ring in w.rings.iter().filter(|x| x.front > 0.0) {
        for s in [-1.0, 1.0] {
            let at = |back: f32| ring.theta + s * (ring.front - back / r).max(0.0);
            if !g.sees(at(0.0)) {
                continue;
            }
            // A low breaking wave: tall at the front, trailing away behind.
            g.line(
                (at(0.0), y),
                (at(0.25), y + RING_HEIGHT),
                0.20,
                hot * 2.4,
                RibbonKind::Beam,
            );
            for k in 0..4 {
                let (b0, b1) = (k as f32 * 0.8, (k + 1) as f32 * 0.8);
                let (h0, h1) = (
                    RING_HEIGHT * 0.7 / (1.0 + b0),
                    RING_HEIGHT * 0.7 / (1.0 + b1),
                );
                let c = hot * (1.5 / (1.0 + b0 * 1.6));
                g.line(
                    (at(b0), y + h0),
                    (at(b1), y + h1),
                    0.13,
                    c,
                    RibbonKind::Beam,
                );
            }
            lights.push((
                world_at(&g.stage.profile, at(0.0), y + 0.6, 2.0),
                6.0,
                hot * 6.0,
            ));
        }
    }
    if let Some(b) = w.beam {
        let at = |back: f32| b.theta - b.dir * back;
        if g.sees(b.theta) {
            for (x, width, k) in [
                (0.0, 0.26, 3.0),
                (0.05, 0.14, 1.4),
                (0.10, 0.10, 0.8),
                (0.16, 0.08, 0.4),
            ] {
                let c = hot * k;
                g.line(
                    (at(x), y + 0.05),
                    (at(x), y + BEAM_HEIGHT),
                    width,
                    c,
                    RibbonKind::Beam,
                );
            }
            g.line(
                (at(0.0), y + 0.1),
                (at(0.0), y + 8.0),
                0.8,
                hot * 0.35,
                RibbonKind::Haze,
            );
            lights.push((
                world_at(&g.stage.profile, b.theta, y + 0.8, 2.2),
                9.0,
                hot * 10.0,
            ));
        }
    }
}
