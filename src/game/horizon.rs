//! The wider world: sister towers on the horizon, the traffic between them,
//! weather by altitude, and the lit and shadowed faces of our own tower.
//!
//! Distant towers stand at real positions round the axis, so orbiting the
//! tower sweeps them past at a rate set by their distance and brings each one
//! back after exactly one lap. Only their height is damped: they sink more
//! slowly than we climb, which is what makes them look so far away.

use crate::engine::frame::{FrameData, LocalInstance, RibbonKind, Sprite, SpriteKind};
use crate::engine::mesh::{Mat, Prim};
use crate::game::stage::Stage;
use crate::math::cylindrical::{delta_theta, radial, tangent, to_world};
use crate::math::rng::Rng;
use crate::math::{lerp, smoothstep};
use glam::{Mat4, Quat, Vec3};
use serde::Deserialize;
use std::f32::consts::PI;
#[cfg(test)]
use std::f32::consts::TAU;

impl TowerSilhouette {
    /// What the crew of the chain ferry call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::LeaningSpire => "the Leaning Spire",
            Self::FoundryStack => "the Foundry Stacks",
            Self::CrownNeedle => "the Crown Needle",
            Self::RuinedColossus => "the Ruined Colossus",
            Self::Cathedral => "the Far Cathedral",
            Self::GearShaft => "the Gear Shaft",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum TowerSilhouette {
    /// Tilted at an impossible angle and pouring ash.
    LeaningSpire,
    /// Stacks and pulsing furnace slits, with searchlights.
    FoundryStack,
    /// Needle that draws lightning out of the stratosphere.
    CrownNeedle,
    /// Snapped in half; the top hangs beside the stump.
    RuinedColossus,
    /// Twin spires with a lit rose window.
    Cathedral,
    /// A shaft ringed by enormous turning gears.
    GearShaft,
}

/// Background monoliths forming the wider universe of towers.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct HorizonTower {
    pub theta_anchor: f32,
    /// 1 stands nearest and sweeps past fastest; smaller is farther away.
    pub distance_factor: f32,
    pub silhouette: TowerSilhouette,
    pub emissive_color: (f32, f32, f32),
    /// Joined to our own tower by a sagging chain.
    #[serde(default)]
    pub linked_chains: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Weather {
    /// Ash sifting down.
    Ash,
    /// Slanting acid rain.
    Rain,
    /// Sparks rising from the works below.
    Embers,
    /// Charged motes that hang and flicker.
    Aether,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct SkyDef {
    /// Bearing of the moon. The face turned toward it is the pale one; the
    /// opposite face is black but for its own fires.
    pub moon: f32,
    /// Cloud decks as `(height in the stage, density)`: climbed through, then
    /// looked down on.
    pub clouds: Vec<(f32, f32)>,
    /// Weather from each height upward.
    pub weather: Vec<(f32, Weather)>,
    pub freighters: u32,
    /// Mechanical drakes circling the far towers.
    pub drakes: u32,
    /// Every face is a dark one.
    pub moonless: bool,
}

impl Default for SkyDef {
    fn default() -> Self {
        Self {
            moon: 0.0,
            clouds: vec![],
            weather: vec![(0.0, Weather::Ash)],
            freighters: 1,
            drakes: 0,
            moonless: false,
        }
    }
}

impl SkyDef {
    pub fn weather_at(&self, y: f32) -> Weather {
        self.weather
            .iter()
            .rev()
            .find(|(from, _)| y >= *from)
            .or(self.weather.first())
            .map_or(Weather::Ash, |w| w.1)
    }

    /// 0 on the face turned away from the moon, 1 full in its light.
    pub fn moonlight(&self, theta: f32) -> f32 {
        if self.moonless {
            return 0.0;
        }
        smoothstep(-0.75, 0.75, delta_theta(self.moon, theta).cos())
    }
}

/// Distance of a horizon tower from our axis.
fn distance(t: &HorizonTower) -> f32 {
    68.0 / t.distance_factor.clamp(0.25, 1.0)
}

/// How much of our own climb the horizon shares: far things sink slowly.
const SINK: f32 = 0.45;

struct Painter<'a> {
    out: &'a mut FrameData,
    /// Frame of the tower being drawn: x across the view, z toward us.
    frame: Mat4,
    tint: [f32; 3],
}

impl Painter<'_> {
    fn part(&mut self, prim: Prim, at: Vec3, size: Vec3, turn: Quat, glow: f32) {
        let m = self.frame * Mat4::from_scale_rotation_translation(size, turn, at);
        self.out
            .part(prim, LocalInstance::new(m, Mat::Far, self.tint, glow));
    }

    fn block(&mut self, x: f32, y0: f32, y1: f32, w: f32) {
        let at = Vec3::new(x, (y0 + y1) * 0.5, 0.0);
        self.part(Prim::Box, at, Vec3::new(w, y1 - y0, w), Quat::IDENTITY, 0.0);
    }

    fn spire(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let at = Vec3::new(x, y + h * 0.5, 0.0);
        self.part(Prim::Spire, at, Vec3::new(w, h, w), Quat::IDENTITY, 0.0);
    }

    fn glow(&mut self, at: Vec3, size: f32, color: Vec3) {
        let p = self.frame.transform_point3(at);
        self.out
            .sprites
            .push(Sprite::new(SpriteKind::Glow, p, size, color.extend(0.0)));
    }
}

/// Draw the horizon for the current camera.
pub fn draw(stage: &Stage, time: f32, out: &mut FrameData) {
    let towers = &stage.def.horizon;
    let cam_y = out.cam_y;
    // Everything out there sinks at a fraction of the rate we climb.
    let base = cam_y * SINK;
    for (i, t) in towers.iter().enumerate() {
        // They stand still while our own tower turns.
        let t = &HorizonTower {
            theta_anchor: t.theta_anchor - out.turn,
            ..*t
        };
        // Only what the camera can see: it looks inward, across the axis.
        let away = delta_theta(out.cam_theta + PI, t.theta_anchor).abs();
        if away > 1.25 {
            continue;
        }
        tower(stage, i, t, base, time, out);
    }
    traffic(stage, base, time, out);
}

fn tower(stage: &Stage, i: usize, t: &HorizonTower, base: f32, time: f32, out: &mut FrameData) {
    let far = distance(t);
    let mut rng = Rng::new(0x70_3E5 ^ (i as u64 * 7919));
    let w = rng.range(9.0, 14.0);
    let h = stage.height * 0.45 + rng.range(6.0, 34.0);
    let foot = base - 90.0;
    let pos = to_world(t.theta_anchor, 0.0, far);
    // Face the axis, so silhouettes are always seen side on.
    let frame = Mat4::from_cols(
        (-tangent(t.theta_anchor)).extend(0.0),
        glam::Vec4::Y,
        (-radial(t.theta_anchor)).extend(0.0),
        (pos + Vec3::Y * base).extend(1.0),
    );
    let hot = Vec3::from(t.emissive_color);
    let haze = (stage.palette.fog * 1.3).to_array();
    let phase = i as f32 * 1.7;
    let mut p = Painter {
        out,
        frame,
        tint: haze,
    };
    let lo = foot - base;
    match t.silhouette {
        TowerSilhouette::LeaningSpire => {
            let lean = Quat::from_rotation_z(rng.sign() * rng.range(0.16, 0.26));
            p.frame *= Mat4::from_quat(lean);
            p.block(0.0, lo, h * 0.72, w);
            p.block(0.0, h * 0.40, h * 0.46, w * 1.25);
            // The snapped edge, and what is left of the crown.
            p.spire(-w * 0.28, h * 0.72, w * 0.40, w * 1.1);
            p.spire(w * 0.20, h * 0.72, w * 0.55, w * 0.55);
            for k in 0..9 {
                let f = (k as f32 / 9.0 + time * 0.018 + phase).fract();
                let drift = (f * 5.0 + phase).sin() * 2.0;
                let at = Vec3::new(drift + f * 9.0, h * 0.74 + f * 30.0, 0.0);
                let at = p.frame.transform_point3(at);
                let a = 0.34 * (1.0 - f) * smoothstep(0.0, 0.1, f);
                let c = stage.palette.fog * 2.2;
                p.out.sprites.push(Sprite::new(
                    SpriteKind::Smoke,
                    at,
                    3.0 + f * 8.0,
                    (c * a).extend(a),
                ));
            }
        }
        TowerSilhouette::FoundryStack => {
            p.block(0.0, lo, h * 0.62, w * 1.2);
            for (x, tall) in [(-0.42, 1.0), (0.0, 0.84), (0.42, 0.94)] {
                p.block(x * w, h * 0.55, h * tall, w * 0.24);
                p.block(x * w, h * tall - 1.4, h * tall, w * 0.32);
            }
            let beat = 0.6 + 0.4 * (time * 0.9 + phase).sin();
            for k in 0..5 {
                let y = h * (0.10 + 0.10 * k as f32);
                p.tint = (hot * beat).to_array();
                let size = Vec3::new(w * 0.62, 0.7, 0.4);
                p.part(
                    Prim::Box,
                    Vec3::new(0.0, y, w * 0.6),
                    size,
                    Quat::IDENTITY,
                    2.0 * beat,
                );
                p.tint = haze;
            }
            p.glow(Vec3::new(0.0, h * 0.30, w), w * 2.2, hot * 0.16 * beat);
            p.glow(Vec3::new(0.0, h, 0.0), w, hot * 0.10);
            searchlights(&mut p, h * 0.62, time * 0.23 + phase, hot);
        }
        TowerSilhouette::CrownNeedle => {
            p.block(0.0, lo, h * 0.7, w * 0.46);
            p.block(0.0, h * 0.62, h * 0.66, w * 0.8);
            p.spire(0.0, h * 0.7, w * 0.42, h * 0.75);
            for s in [-1.0, 1.0] {
                p.spire(s * w * 0.3, h * 0.66, w * 0.12, h * 0.24);
            }
            // Silent, constant lightning into the tip.
            let tip = p.frame.transform_point3(Vec3::Y * h * 1.44);
            let beat = (time * 7.0 + phase * 3.0).floor();
            let mut r = Rng::new(beat as u64 * 131 + i as u64);
            if r.chance(0.55) {
                let mut from = tip;
                for k in 1..=7 {
                    let up = Vec3::Y * 7.0 * k as f32;
                    let side = tangent(t.theta_anchor) * r.range(-4.0, 4.0);
                    let to = tip + up + side * (k as f32 * 0.35);
                    let c = (hot * 1.7).extend(1.0);
                    p.out.beam(RibbonKind::Beam, from, to, 0.32, c);
                    from = to;
                }
            }
            p.glow(Vec3::Y * h * 1.44, 6.0, hot * 0.6);
        }
        TowerSilhouette::RuinedColossus => {
            p.block(0.0, lo, h * 0.52, w * 1.5);
            for k in 0..4 {
                let x = (k as f32 / 3.0 - 0.5) * w * 1.2;
                p.spire(x, h * 0.52, w * 0.34, rng.range(2.0, 9.0));
            }
            // The upper half never finished falling.
            let hang = Quat::from_rotation_z(0.42);
            let at = Vec3::new(w * 1.5, h * 0.62, -2.0);
            p.part(Prim::Box, at, Vec3::new(w * 1.2, h * 0.5, w), hang, 0.0);
            p.glow(Vec3::new(0.0, h * 0.5, w), w * 1.4, hot * 0.10);
        }
        TowerSilhouette::Cathedral => {
            p.block(0.0, lo, h * 0.60, w * 1.5);
            for s in [-1.0, 1.0] {
                p.block(s * w * 0.62, lo, h * 0.82, w * 0.5);
                p.spire(s * w * 0.62, h * 0.82, w * 0.5, w * 2.4);
            }
            p.spire(0.0, h * 0.60, w * 0.9, w * 0.8);
            let beat = 0.8 + 0.2 * (time * 0.6 + phase).sin();
            p.tint = (hot * beat).to_array();
            let spin = Quat::from_rotation_z(time * 0.03);
            let at = Vec3::new(0.0, h * 0.47, w * 0.8);
            p.part(Prim::Gear, at, Vec3::new(w * 0.7, w * 0.7, 0.4), spin, 1.6);
            p.glow(at, w * 1.5, hot * 0.22 * beat);
        }
        TowerSilhouette::GearShaft => {
            p.block(0.0, lo, h * 0.9, w * 0.8);
            p.spire(0.0, h * 0.9, w * 0.8, w * 1.6);
            for (k, y) in [0.24, 0.50, 0.74].into_iter().enumerate() {
                let way = if k % 2 == 0 { 1.0 } else { -1.0 };
                // Gears lie flat round the shaft, tipped to show their teeth.
                let turn = Quat::from_rotation_x(1.32)
                    * Quat::from_rotation_z(time * 0.10 * way + k as f32);
                let d = w * (2.7 - 0.4 * k as f32);
                p.part(Prim::Gear, Vec3::Y * h * y, Vec3::new(d, d, 2.4), turn, 0.0);
            }
            p.glow(Vec3::Y * h * 0.5, w * 1.6, hot * 0.12);
        }
    }
    // Someone is always welding something out there.
    let spell = (time * 0.31 + phase).floor();
    let mut r = Rng::new(spell as u64 * 977 + i as u64 * 31);
    if r.chance(0.35) && (time * 23.0 + phase).sin() * (time * 61.0).sin() > 0.1 {
        let at = Vec3::new(r.range(-0.5, 0.5) * w, r.range(0.1, 0.6) * h, w * 0.7);
        p.glow(at, 1.8, Vec3::new(1.2, 1.7, 2.4));
    }
    if t.linked_chains {
        catenary(stage, t, p.out, base + h * 0.52);
    }
}

/// Two pale beams sweeping the haze.
fn searchlights(p: &mut Painter, y: f32, a: f32, hot: Vec3) {
    for s in [-1.0, 1.0] {
        let from = Vec3::new(s * 3.0, y, 4.0);
        let tilt = s * (0.5 + 0.45 * (a + s).sin());
        let to = from + Vec3::new(tilt.sin(), tilt.cos(), 0.25) * 46.0;
        let (a, b) = (p.frame.transform_point3(from), p.frame.transform_point3(to));
        let side = p.frame.transform_vector3(Vec3::X);
        let c = hot * 0.5 + Vec3::splat(0.4);
        // Fades out along its length, so give it a few steps to fade over.
        let edges: Vec<_> = (0..=6)
            .map(|k| {
                let f = k as f32 / 6.0;
                let (at, half) = (a.lerp(b, f), side * lerp(0.5, 5.0, f));
                (at - half, at + half)
            })
            .collect();
        p.out.ribbon(
            RibbonKind::Haze,
            &edges,
            |t| (c * 0.085 * (1.0 - t)).extend(1.0),
            1.0,
        );
    }
}

/// A colossal chain sagging from our tower to a neighbour.
fn catenary(stage: &Stage, t: &HorizonTower, out: &mut FrameData, far_y: f32) {
    // Moored every so often, so there is nearly always one in view.
    let every = 46.0;
    let y0 = ((out.cam_y - 8.0) / every).round() * every + 14.0;
    if y0 < -10.0 || y0 > stage.height + 40.0 {
        return;
    }
    let r = stage.profile.radius_at(y0);
    let a = to_world(t.theta_anchor, y0, r - 0.5);
    let b = to_world(t.theta_anchor, lerp(far_y, y0, 0.45), distance(t) - 5.0);
    let n = 16;
    let point = |k: usize| {
        let f = k as f32 / n as f32;
        a.lerp(b, f) - Vec3::Y * (f * (1.0 - f) * 4.0) * 13.0
    };
    let near = stage.palette.fog * 1.1 + stage.palette.metal * 0.35;
    for k in 0..n {
        let f = k as f32 / n as f32;
        let c = near.lerp(stage.palette.fog * 1.5, f);
        let width = lerp(0.62, 0.95, f);
        out.beam(
            RibbonKind::Chain,
            point(k),
            point(k + 1),
            width,
            c.extend(1.0),
        );
    }
}

/// Freighters crossing between towers, and drakes circling them.
fn traffic(stage: &Stage, base: f32, time: f32, out: &mut FrameData) {
    let sky = &stage.def.sky;
    let haze = (stage.palette.fog * 1.1).to_array();
    let turn = out.turn;
    for i in 0..sky.freighters {
        let k = i as f32;
        let speed = 0.011 + 0.004 * k;
        let way = if i % 2 == 0 { 1.0 } else { -1.0 };
        let theta = k * 2.4 + 0.8 - turn + time * speed * way;
        let y = base + 18.0 + 17.0 * k + (time * 0.13 + k).sin() * 1.5;
        let pos = to_world(theta, y, 92.0 + 22.0 * k);
        let frame = Mat4::from_cols(
            tangent(theta).extend(0.0),
            glam::Vec4::Y,
            radial(theta).extend(0.0),
            pos.extend(1.0),
        );
        let mut add = |prim, at: Vec3, size: Vec3| {
            let m = frame * Mat4::from_scale_rotation_translation(size, Quat::IDENTITY, at);
            out.part(prim, LocalInstance::new(m, Mat::Far, haze, 0.0));
        };
        add(Prim::Box, Vec3::ZERO, Vec3::new(17.0, 2.6, 4.0));
        add(
            Prim::Taper,
            Vec3::new(-5.0, 2.4, 0.0),
            Vec3::new(4.0, 2.4, 3.0),
        );
        for x in [-6.0, 0.0, 6.0] {
            add(
                Prim::Sphere,
                Vec3::new(x, 4.6, 0.0),
                Vec3::new(7.0, 3.6, 3.6),
            );
        }
        let blink = if (time * 0.8 + k).fract() < 0.12 {
            1.0
        } else {
            0.12
        };
        for (x, c) in [
            (-8.6, Vec3::new(1.6, 0.2, 0.1)),
            (8.6, Vec3::new(0.3, 1.2, 0.5)),
        ] {
            let at = frame.transform_point3(Vec3::new(x, 0.4, 0.0));
            out.sprites.push(Sprite::new(
                SpriteKind::Glow,
                at,
                1.3,
                (c * blink).extend(0.0),
            ));
        }
    }
    let towers = &stage.def.horizon;
    for i in 0..sky.drakes.min(towers.len() as u32 * 3) {
        let t = &towers[i as usize % towers.len()];
        let k = i as f32;
        let a = time * (0.22 + 0.03 * k) + k * 2.1;
        let hub = to_world(t.theta_anchor - turn, base + 22.0 + 9.0 * k, distance(t));
        let ring = 15.0 + 3.0 * k;
        let at = hub + Vec3::new(a.sin(), (a * 1.7).sin() * 0.12, a.cos()) * ring;
        let heading = Quat::from_rotation_y(a);
        let flap = (time * 3.1 + k * 1.3).sin() * 0.55;
        let mut add = |at_: Vec3, size: Vec3, roll: f32| {
            let m = Mat4::from_rotation_translation(heading, at)
                * Mat4::from_rotation_z(roll)
                * Mat4::from_scale_rotation_translation(size, Quat::IDENTITY, at_);
            out.part(Prim::Box, LocalInstance::new(m, Mat::Far, haze, 0.0));
        };
        add(Vec3::ZERO, Vec3::new(0.7, 0.6, 5.2), 0.0);
        for s in [-1.0, 1.0] {
            add(
                Vec3::new(s * 2.4, 0.0, 0.2),
                Vec3::new(4.4, 0.16, 2.0),
                s * flap,
            );
        }
        let eye = stage.palette.accent * 0.9;
        out.sprites
            .push(Sprite::new(SpriteKind::Glow, at, 0.9, eye.extend(0.0)));
    }
}

/// Bearing of the horizon tower nearest the middle of the view, for tests.
#[cfg(test)]
fn in_view(towers: &[HorizonTower], cam: f32) -> usize {
    towers
        .iter()
        .filter(|t| delta_theta(cam + PI, t.theta_anchor).abs() < 0.75)
        .count()
}

/// Evenly spaced bearings, for tests that go right round.
#[cfg(test)]
fn compass(n: u32) -> impl Iterator<Item = f32> {
    (0..n).map(move |i| TAU * i as f32 / n as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::stage::{STAGE_COUNT, expand, stage_def};

    #[test]
    fn the_horizon_is_never_empty_and_never_the_same_twice() {
        for i in 0..STAGE_COUNT {
            let def = stage_def(i);
            assert!(def.horizon.len() >= 5, "{} has a bare horizon", def.name);
            let kinds: std::collections::BTreeSet<_> =
                def.horizon.iter().map(|t| t.silhouette as u8).collect();
            assert!(kinds.len() >= 3, "{} repeats itself", def.name);
            assert!(def.horizon.iter().any(|t| t.linked_chains));
            for cam in compass(24) {
                assert!(
                    in_view(&def.horizon, cam) > 0,
                    "{}: nothing to see from {cam:.2}",
                    def.name
                );
            }
        }
    }

    #[test]
    fn everything_out_there_stays_finite_and_out_of_reach() {
        for i in 0..STAGE_COUNT {
            let stage = expand(i, &stage_def(i), 0);
            for cam in compass(8) {
                for y in [0.0, stage.height * 0.5, stage.height] {
                    let mut f = FrameData {
                        cam_theta: cam,
                        cam_y: y,
                        cam_pos: to_world(cam, y, 34.0),
                        ..Default::default()
                    };
                    draw(&stage, 41.3 + y, &mut f);
                    let parts = f.parts.iter().flatten();
                    let mut n = 0;
                    for p in parts {
                        let at = Vec3::new(p.rows[0][3], 0.0, p.rows[2][3]);
                        assert!(at.is_finite() && at.length() > 45.0, "{at} is too close");
                        n += 1;
                    }
                    assert!(n > 3 && n < 220, "{n} parts");
                    assert!(
                        f.ribbons
                            .iter()
                            .all(|r| r.pos.iter().all(|v| v.is_finite()))
                    );
                }
            }
        }
    }

    #[test]
    fn weather_and_moonlight_change_with_height_and_bearing() {
        let sky = SkyDef {
            moon: 1.0,
            weather: vec![(0.0, Weather::Ash), (30.0, Weather::Rain)],
            ..Default::default()
        };
        assert_eq!(sky.weather_at(-5.0), Weather::Ash);
        assert_eq!(sky.weather_at(29.0), Weather::Ash);
        assert_eq!(sky.weather_at(80.0), Weather::Rain);
        assert!(sky.moonlight(1.0) > 0.95);
        assert!(sky.moonlight(1.0 + PI) < 0.05);
    }
}
