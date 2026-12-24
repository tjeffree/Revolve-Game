//! The hunter: a gothic pixel-art hero in a long coat, painted from a posed
//! 2D skeleton onto a small canvas each frame.
//!
//! Units are sprite pixels, y up from the feet, x forward. The figure stands
//! about 44 pixels tall. This file holds the paint. The skeleton is in
//! `body.rs`, the hand-keyed drawings in `clips.rs`, and `motion.rs` acts them
//! out, with a new in-between for every frame that is shown.

use crate::engine::pixel::{Canvas, GLOW, P, Ramp, Rgb8, SOLID, add, hang, lerp_p};
use crate::math::lerp;
use std::f32::consts::{PI, TAU};

mod body;
mod clips;
#[cfg(test)]
mod icon;
mod motion;
#[cfg(test)]
mod takes;

use body::{Body, GUARD, LOIN, RIBS};
pub use motion::{Drawing, Motion};

/// From the pelvis to the neck.
const NECK: f32 = LOIN + RIBS;

/// World size of one sprite pixel, in metres.
pub const PIXEL: f32 = 0.0425;
pub const CANVAS: (usize, usize) = (176, 136);
pub const ORIGIN: (i32, i32) = (88, 100);

/// Turns of `run_phase` for each metre run, which decides where feet fall.
pub const CYCLES_PER_METRE: f32 = 0.30;

/// Accent light of the hunter's eyes and relic, shared by particles.
pub const HERO_GLOW: glam::Vec3 = glam::Vec3::new(0.22, 0.85, 1.0);

const INK: Rgb8 = [9, 8, 16];
const COAT: Ramp = Ramp(&[
    [17, 17, 33],
    [29, 31, 56],
    [46, 51, 88],
    [74, 84, 132],
    [116, 130, 182],
]);
const COAT_FAR: Ramp = Ramp(&[[13, 13, 25], [20, 21, 40], [31, 34, 60]]);
const LINING: Ramp = Ramp(&[[58, 8, 20], [104, 14, 28], [150, 26, 34]]);
const CAPE: Ramp = Ramp(&[
    [70, 8, 20],
    [122, 14, 28],
    [178, 30, 34],
    [224, 66, 44],
    [250, 122, 66],
]);
const LEATHER: Ramp = Ramp(&[[26, 17, 18], [50, 32, 28], [84, 54, 40], [128, 88, 60]]);
const LEATHER_FAR: Ramp = Ramp(&[[20, 13, 15], [34, 22, 21], [54, 35, 29]]);
const TROUSER: Ramp = Ramp(&[[26, 24, 34], [44, 42, 56], [70, 68, 86]]);
const TROUSER_FAR: Ramp = Ramp(&[[18, 17, 25], [30, 28, 40]]);
const STEEL: Ramp = Ramp(&[
    [44, 48, 66],
    [88, 96, 122],
    [150, 162, 188],
    [222, 232, 246],
]);
const SKIN: Ramp = Ramp(&[[150, 98, 86], [214, 160, 132], [246, 212, 180]]);
const HAIR: Ramp = Ramp(&[
    [108, 104, 130],
    [168, 166, 192],
    [222, 222, 238],
    [250, 250, 255],
]);
const GOLD: Ramp = Ramp(&[
    [104, 62, 24],
    [180, 122, 44],
    [238, 194, 94],
    [255, 238, 170],
]);
const LINEN: Rgb8 = [232, 228, 240];
const EYE: Rgb8 = [120, 236, 255];

/// Three-quarter head, facing forward (right). Hand-placed pixels.
const HEAD: [&str; 14] = [
    "....2333332....",
    "..223333333 2..",
    ".22333323333 2.",
    ".2333323323332.",
    "22332223222312.",
    "2232211b22 bb1.",
    "223211bbccbccb.",
    "2221abbcEcccEc.",
    "1221abbccccccc.",
    "12211abbcccccb.",
    "11221.abbccbb..",
    ".1121.aabbbb...",
    ".112..aaab.....",
    "..1...aaa......",
];

/// The same head full face, for the moment of turning round.
const HEAD_ON: [&str; 14] = [
    "....2333332....",
    "..22333333322..",
    ".2233333333322.",
    ".2333323233332.",
    ".2332232322332.",
    ".2321b2b2b1232.",
    ".231bbcccbb132.",
    ".231bEcccEb132.",
    ".131bcccccb131.",
    ".121bbcccbb121.",
    ".11.1bbcbb1.11.",
    "..1..abbba..1..",
    ".....aabaa.....",
    "......aaa......",
];

fn head_key(ch: char) -> Option<(Rgb8, u8)> {
    Some(match ch {
        '1' => (HAIR.0[0], SOLID),
        '2' => (HAIR.0[1], SOLID),
        '3' => (HAIR.0[2], SOLID),
        'a' => (SKIN.0[0], SOLID),
        'b' => (SKIN.0[1], SOLID),
        'c' => (SKIN.0[2], SOLID),
        'E' => (EYE, GLOW),
        _ => return None,
    })
}

/// The head is drawn at multiples of this angle.
const TILT: f32 = 0.14;

/// Look of the equipped blade.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BladeLook {
    /// Length and width in pixels.
    pub length: f32,
    pub width: f32,
    /// Edge light; trails use the same hue.
    pub glow: Rgb8,
    pub edge_lit: bool,
    /// Toothed disc at the tip.
    pub saw: bool,
}

impl Default for BladeLook {
    fn default() -> Self {
        Self {
            length: 24.0,
            width: 1.5,
            glow: [150, 220, 255],
            edge_lit: false,
            saw: false,
        }
    }
}

/// A swing of the sword under way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    /// How far through it is, 0..1.
    pub k: f32,
    /// Which cut; see [`crate::game::combat::Swing::pose`].
    pub combo: u32,
    /// How far from the hunter's middle it bites, in pixels.
    pub reach: f32,
}

/// What the hunter is doing at one moment, as the simulation sees it.
/// [`Motion`] turns a run of these into drawings.
#[derive(Debug, Clone, Copy, Default)]
pub struct HeroPose {
    pub run_phase: f32,
    /// 0..1 fraction of top speed, on the ground only.
    pub speed: f32,
    /// Speed along the ledge as a fraction of top speed; negative is backward.
    pub vx: f32,
    pub airborne: bool,
    pub vy: f32,
    pub sliding: bool,
    pub dashing: bool,
    pub swinging: bool,
    pub slamming: bool,
    pub hurt: bool,
    pub squash: f32,
    pub time: f32,
    pub blade: BladeLook,
    pub attack: Option<Stroke>,
    /// Off-hand relic recoil, 0..1.
    pub recoil: f32,
    /// Smoothed drag on cloth and hair: x trails behind, y lifts when falling.
    pub sway: P,
    /// Riding a chain by one hand: at 1 the body streams out behind it, at 0
    /// it hangs straight, and below that it swings ahead.
    pub trail: Option<f32>,
    /// Which way a chain pulls: 0 is straight up, positive is ahead.
    pub chain: Option<f32>,
}

/// Where the raised hand closes on a chain, in character space.
pub fn grip(p: &HeroPose) -> P {
    motion::hang_from(p).joints().off[2]
}

/// Where the cape hangs from, in character space.
pub fn cape_root(b: &Body) -> P {
    add(b.torso(12.0, 0.0), (-2.4, 0.0))
}

fn leg(c: &mut Canvas, [hip, knee, ankle, ball]: [P; 4], near: bool) {
    let (cloth, boot) = if near {
        (TROUSER, LEATHER)
    } else {
        (TROUSER_FAR, LEATHER_FAR)
    };
    if near {
        c.limb_inked(hip, knee, 3.5, 2.7, cloth, INK);
    } else {
        c.limb(hip, knee, 3.4, 2.6, cloth);
    }
    c.limb(ankle, ball, 1.9, 1.35, boot);
    c.limb(knee, ankle, 2.7, 1.9, boot);
    // Turned-down boot cuff.
    let cuff = lerp_p(knee, ankle, 0.16);
    let shin = (ankle.0 - knee.0).atan2(knee.1 - ankle.1);
    let across = (shin.cos() * 2.9, shin.sin() * 2.9);
    c.line(
        add(cuff, (-across.0, -across.1)),
        add(cuff, across),
        boot.0[2],
        SOLID,
    );
}

/// Swinging coat panel hung between two waist points.
#[allow(clippy::too_many_arguments)]
fn panel(c: &mut Canvas, a: P, b: P, angle: f32, len: f32, flare: f32, time: f32, ramp: Ramp) {
    let wave = (time * 6.0 + a.0).sin() * 0.10;
    let ta = hang(a, angle - flare + wave, len);
    let tb = hang(b, angle + flare * 0.6 + wave * 0.5, len * 0.94);
    let ma = hang(a, angle * 0.6 - flare * 0.5, len * 0.5);
    let mb = hang(b, angle * 0.6 + flare * 0.3, len * 0.5);
    let (x0, w) = (ta.0.min(a.0), (tb.0 - ta.0).abs().max(b.0 - a.0).max(1.0));
    let top = a.1;
    c.poly(&[a, b, mb, tb, ta, ma], |x, y| {
        // Vertical folds, darker toward the hem.
        let u = (x - x0) / w;
        let fold = (u * 7.5 + (y - top) * 0.10 + 2.0).sin() * 0.22;
        let v = 0.52 + fold - (top - y) * 0.010 - u * 0.16;
        (ramp.at(v), SOLID)
    });
    c.line(ta, tb, GOLD.0[1], SOLID);
}

/// Paint the cape through points given in character space (shoulder first),
/// down to the `floor`.
fn cape(c: &mut Canvas, pts: &[P], floor: f32) {
    let n = pts.len();
    if n < 2 {
        return;
    }
    let normal = |i: usize| {
        let (a, b) = (pts[i.saturating_sub(1)], pts[(i + 1).min(n - 1)]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = (dx * dx + dy * dy).sqrt().max(1e-3);
        (-dy / l, dx / l)
    };
    let edge = |i: usize, s: f32| {
        let t = i as f32 / (n - 1) as f32;
        let w = 2.6 + 4.6 * t.powf(0.7);
        let k = normal(i);
        add(pts[i], (k.0 * w * s, k.1 * w * s))
    };
    for i in 0..n - 1 {
        let quad = [
            edge(i, -1.0),
            edge(i, 1.0),
            edge(i + 1, 1.0),
            edge(i + 1, -1.0),
        ];
        let (mid, k) = (lerp_p(pts[i], pts[i + 1], 0.5), normal(i));
        let t = i as f32 / (n - 1) as f32;
        c.poly(&quad, |x, y| {
            // `s` runs across the cloth: folds follow its length.
            let s = (x - mid.0) * k.0 + (y - mid.1) * k.1;
            let fold = (s * 1.15 + t * 3.0).sin() * 0.26;
            // Ragged hem.
            let torn = t > 0.84 && ((s * 1.9).sin() + (t - 0.84) * 9.0) > 1.0;
            let a = if torn || y < floor { 0 } else { SOLID };
            (CAPE.at(0.46 + fold - t * 0.10 + s * 0.02), a)
        });
    }
}

/// Paint one drawing of the hunter. `cape_pts` are in character space.
pub fn draw(c: &mut Canvas, p: &HeroPose, d: &Drawing, cape_pts: &[P]) {
    let (b, cloth, time) = (&d.body, &d.cloth, p.time);
    let j = b.joints();
    let hip = b.hip;
    let neck = b.torso(NECK, 0.0);
    let chest = b.spine.0 + b.spine.1;

    // --- Back to front ---
    cape(c, cape_pts, if p.airborne { f32::MIN } else { 0.0 });

    let waist_back = add(hip, (-4.6, 1.8));
    let waist_mid = add(hip, (0.4, 1.4));
    let waist_front = add(hip, (4.4, 1.6));

    // Off-hand arm, behind the body. Reaching for a chain brings it into the
    // light, ahead of the face.
    let [shoulder, elbow, hand] = j.off;
    let (sleeve, glove) = if p.swinging {
        (COAT, LEATHER)
    } else {
        (COAT_FAR, LEATHER_FAR)
    };
    c.limb(shoulder, elbow, 2.6, 2.1, sleeve);
    c.limb(elbow, hand, 2.2, 1.7, glove);
    if p.swinging {
        c.limb(hand, hand, 2.3, 2.3, glove);
    }
    // The relic: a gem set in the gauntlet.
    let gem = lerp_p(elbow, hand, if p.swinging { 0.55 } else { 1.0 });
    c.glow_limb(
        gem,
        gem,
        1.3 + p.recoil * 1.6,
        1.0,
        if p.recoil > 0.4 { [255; 3] } else { EYE },
    );

    panel(
        c,
        waist_back,
        waist_mid,
        cloth.tail * 0.85,
        15.5,
        0.30,
        time,
        LINING,
    );
    leg(c, j.far, false);
    leg(c, j.near, true);
    panel(c, waist_back, waist_mid, cloth.tail, 14.0, 0.20, time, COAT);
    panel(
        c,
        add(waist_mid, (0.4, 0.2)),
        waist_front,
        cloth.flap,
        9.5,
        0.10,
        time,
        COAT,
    );

    // Torso: coat with linen at the throat, gold piping and a buckled belt.
    // The piping runs down the breastbone, so it shows which way he is turned.
    let waist = b.torso(LOIN, 0.0);
    c.limb(add(hip, (0.0, 1.0)), waist, 4.4, 4.9, COAT);
    c.limb(waist, b.torso(NECK - 4.0, 0.0), 4.9, 5.4, COAT);
    let open = 1.5 * b.twist.1;
    let mid = b.torso(LOIN, 1.9 + 0.6 * open);
    c.line(b.torso(2.5, 2.0), mid, GOLD.0[2], SOLID);
    c.line(mid, b.torso(NECK - 2.0, 1.7 + open), GOLD.0[2], SOLID);
    c.line(b.torso(3.0, 4.0), b.torso(LOIN, 4.1), COAT.0[1], SOLID);
    c.line(
        b.torso(LOIN, 4.1),
        b.torso(NECK - 2.5, 4.2),
        COAT.0[1],
        SOLID,
    );
    for up in [0.5, 1.5, 2.5] {
        let out = 1.6 + 0.5 * open;
        c.line(
            b.torso(NECK - up, out),
            b.torso(NECK - up, out + 1.4),
            LINEN,
            SOLID,
        );
    }
    c.line(b.torso(1.6, -4.4), b.torso(1.6, 4.4), LEATHER.0[1], SOLID);
    c.line(b.torso(0.8, -4.4), b.torso(0.8, 4.4), LEATHER.0[2], SOLID);
    let buckle = b.torso(1.2, 2.2 + 0.8 * b.twist.0);
    c.limb(buckle, buckle, 1.4, 1.4, GOLD);

    // Hair streaming from the nape, then the high collar and head.
    let top = add(neck, (chest * 2.0, 0.0));
    let nape = add(
        neck,
        (
            -4.0 + 6.0 * b.head.sin(),
            6.0 * b.head.cos() + 4.0 * b.head.sin(),
        ),
    );
    let h1 = hang(nape, cloth.hair.0, 6.0);
    let h2 = hang(h1, cloth.hair.1 + (time * 5.0).sin() * 0.10, 6.5);
    c.limb(h1, h2, 2.0, 0.8, HAIR);
    c.limb(nape, h1, 2.7, 2.1, HAIR);
    // Only a few angles, or it would shimmer.
    let tilt = (b.head / TILT).round() * TILT;
    let face = if d.glance { &HEAD_ON } else { &HEAD };
    c.stamp(face, (7, 12), top, tilt, head_key);
    c.poly(
        &[
            b.torso(NECK - 2.0, -5.0),
            b.torso(NECK + 4.0, -5.4),
            b.torso(NECK + 0.6, 0.6),
            b.torso(NECK - 2.4, 1.0),
        ],
        |x, y| {
            (
                COAT.at(0.66 + (x - y + neck.1 - neck.0 - 33.0) * 0.012),
                SOLID,
            )
        },
    );
    c.line(
        b.torso(NECK + 4.0, -5.2),
        b.torso(NECK + 0.4, 0.8),
        GOLD.0[2],
        SOLID,
    );

    // Sword arm.
    let [shoulder, elbow, hand] = j.sword;
    smear(c, &d.smear, p.blade.glow);
    // Between cuts the blade does not pass through stone: what would be under
    // the floor is hidden by it. A cut in full flow is let through, or its arc
    // would be broken.
    let floor = (!p.airborne && d.smear.is_empty()).then_some(-1.0);
    sword(c, hand, b.sword.2, &p.blade, floor, time);
    c.limb_inked(shoulder, elbow, 2.9, 2.3, COAT, INK);
    c.limb_inked(elbow, hand, 2.4, 1.9, STEEL, INK);
    c.limb(hand, hand, 1.8, 1.8, LEATHER);
    // Pauldron with a gilt rim.
    let cap = add(shoulder, (-0.4, 1.2));
    c.ink_capsule(cap, cap, 4.9, 4.9, INK);
    c.limb(cap, cap, 3.9, 3.9, STEEL);
    c.line(
        add(cap, (-3.4, -2.6)),
        add(cap, (3.2, -2.6)),
        GOLD.0[2],
        SOLID,
    );

    c.finish(INK, 0.30);
}

fn sword(c: &mut Canvas, grip: P, dir: f32, b: &BladeLook, floor: Option<f32>, time: f32) {
    let pommel = hang(grip, dir + PI, 2.6);
    let guard = hang(grip, dir, GUARD);
    let length = match floor {
        Some(y) if dir.cos() > 0.01 => {
            let y = if b.saw { y + 5.0 } else { y };
            b.length.min(((guard.1 - y) / dir.cos()).max(2.0))
        }
        _ => b.length,
    };
    let tip = hang(guard, dir, length);
    let across = (dir.cos(), dir.sin());
    c.limb(pommel, guard, 0.9, 0.9, LEATHER);
    if b.saw {
        c.limb(guard, tip, 1.0, 1.0, LEATHER);
        let r = 6.0;
        c.limb(tip, tip, r, r, STEEL);
        for i in 0..8 {
            let a = TAU * i as f32 / 8.0 + time * 14.0;
            let t = hang(tip, a, r + 1.4);
            c.limb(t, t, 1.2, 1.2, STEEL);
        }
        c.glow_limb(tip, tip, 1.8, 1.8, b.glow);
    } else {
        // Lit edge and shadowed edge either side of the fuller.
        let end = lerp(b.width + 0.3, 0.5, length / b.length);
        c.limb(guard, tip, b.width + 0.3, end, STEEL);
        let off = |k: f32| (across.0 * k, across.1 * k);
        let edge = if b.edge_lit {
            (b.glow, GLOW)
        } else {
            (STEEL.0[3], SOLID)
        };
        let w = (b.width - 0.4).max(0.4);
        let near_tip = lerp_p(guard, tip, 0.94);
        c.line(
            add(guard, off(w)),
            add(near_tip, off(w * 0.4)),
            edge.0,
            edge.1,
        );
        if b.edge_lit && b.width > 1.8 {
            c.line(guard, near_tip, [255, 250, 235], GLOW);
        }
    }
    let g = b.width + 2.4;
    c.limb(
        add(guard, (-across.0 * g, -across.1 * g)),
        add(guard, (across.0 * g, across.1 * g)),
        0.95,
        0.95,
        GOLD,
    );
}

/// Chunky pixel smear along the path the blade has just taken.
fn smear(c: &mut Canvas, path: &[(P, P)], glow: Rgb8) {
    let mix = |t: f32| [0, 1, 2].map(|i| (glow[i] as f32 * (1.0 - t) + 255.0 * t) as u8);
    let dark = glow.map(|v| (v as f32 * 0.34) as u8);
    let mid = glow.map(|v| (v as f32 * 0.68) as u8);
    let ramp = [dark, mid, mid, glow, glow, mix(0.55), [255; 3]];
    c.ribbon(path, 0.42, &ramp);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::loadout::Blade;

    pub fn poses() -> Vec<(&'static str, HeroPose)> {
        let d = HeroPose::default;
        let run = |k: u32| HeroPose {
            speed: 1.0,
            vx: 1.0,
            run_phase: k as f32 / 8.0,
            sway: (9.0, 0.0),
            ..d()
        };
        let air = |vy: f32, sway: P| HeroPose {
            airborne: true,
            vy,
            sway,
            ..d()
        };
        let mut v = vec![("idle", d()), ("idle2", HeroPose { time: 0.7, ..d() })];
        v.extend((0..8).map(|k| ("run", run(k))));
        v.extend([
            ("jump", air(13.0, (7.0, -6.0))),
            ("apex", air(0.0, (6.0, 2.0))),
            ("fall", air(-18.0, (5.0, 14.0))),
            (
                "dash",
                HeroPose {
                    dashing: true,
                    vx: 2.9,
                    ..air(0.0, (27.0, 0.0))
                },
            ),
            (
                "slide",
                HeroPose {
                    sliding: true,
                    ..air(-3.0, (0.0, 4.0))
                },
            ),
            (
                "swing",
                HeroPose {
                    swinging: true,
                    chain: Some(0.5),
                    ..air(0.0, (10.0, 0.0))
                },
            ),
            (
                "ride",
                HeroPose {
                    swinging: true,
                    trail: Some(1.0),
                    ..air(0.0, (14.0, 0.0))
                },
            ),
            (
                "slam",
                HeroPose {
                    slamming: true,
                    ..air(-30.0, (0.0, 22.0))
                },
            ),
            (
                "hurt",
                HeroPose {
                    hurt: true,
                    ..air(0.0, (-6.0, 0.0))
                },
            ),
            ("pivot", HeroPose { vx: -0.8, ..d() }),
            ("land", HeroPose { squash: 1.0, ..d() }),
            ("fire", HeroPose { recoil: 1.0, ..d() }),
        ]);
        for combo in 0..5 {
            for k in [0.12, 0.2, 0.4, 0.75] {
                let attack = Some(Stroke {
                    k,
                    combo,
                    reach: 68.0,
                });
                v.push(("attack", HeroPose { attack, ..d() }));
            }
            // The longest blades, at full stretch.
            for name in [Blade::ThermalGreatsword, Blade::HalberdSaw] {
                let attack = Some(Stroke {
                    k: 0.17,
                    combo,
                    reach: name.stats().reach / PIXEL,
                });
                let blade = name.stats().look;
                v.push((
                    "heavy",
                    HeroPose {
                        attack,
                        blade,
                        ..d()
                    },
                ));
            }
        }
        v
    }

    fn cape_for(p: &HeroPose, root: P) -> Vec<P> {
        let a = (-p.sway.0 * 0.06 - p.sway.1 * 0.07 - 0.12).clamp(-2.6, 0.4);
        (0..9)
            .map(|i| {
                let t = i as f32;
                let q = hang(root, a, t * 3.4);
                (q.0, q.1 + (t * 0.8 + p.time * 6.0).sin() * 0.8)
            })
            .collect()
    }

    fn paint(p: &HeroPose, flip: bool) -> Canvas {
        let mut c = Canvas::new(CANVAS.0, CANVAS.1, ORIGIN.0, ORIGIN.1);
        c.clear(flip);
        let d = Motion::still(p);
        draw(&mut c, p, &d, &cape_for(p, cape_root(&d.body)));
        c
    }

    #[test]
    fn every_pose_is_a_solid_figure_of_the_right_height() {
        for (name, p) in poses() {
            let c = paint(&p, false);
            let rows: Vec<usize> = (0..c.h)
                .filter(|y| c.px[y * c.w..(y + 1) * c.w].iter().any(|p| p[3] > 0))
                .collect();
            let tall = rows.last().unwrap() - rows[0];
            let most = if p.attack.is_some() { 130 } else { 110 };
            assert!((26..most).contains(&tall), "{name} is {tall} px tall");
            // Boots stay on the floor; only sword arcs may dip below it.
            let low = *rows.last().unwrap();
            assert!(
                p.attack.is_some() || low <= ORIGIN.1 as usize + 12,
                "{name} sinks"
            );
            // Nothing may touch the canvas edge, or it would be cut off.
            let edge = |x: usize, y: usize| c.px[y * c.w + x][3] > 0;
            assert!(
                !(0..c.w).any(|x| edge(x, 0) || edge(x, c.h - 1)),
                "{name} clipped"
            );
            assert!(
                !(0..c.h).any(|y| edge(0, y) || edge(c.w - 1, y)),
                "{name} clipped"
            );
        }
    }

    #[test]
    fn palette_stays_small() {
        // Pixel art lives or dies by restraint.
        let c = paint(&HeroPose::default(), false);
        let mut colours: Vec<_> = c.px.iter().filter(|p| p[3] > 0).collect();
        colours.sort();
        colours.dedup();
        assert!(colours.len() < 90, "{} colours", colours.len());
    }

    /// `cargo test --release paint_time -- --ignored --nocapture`
    #[test]
    #[ignore = "times the painter"]
    fn paint_time() {
        let all = poses();
        let mut best = vec![f64::MAX; all.len()];
        for _ in 0..300 {
            for (b, (_, p)) in best.iter_mut().zip(&all) {
                let t = std::time::Instant::now();
                std::hint::black_box(paint(p, false));
                *b = b.min(t.elapsed().as_secs_f64() * 1e6);
            }
        }
        for (b, (name, _)) in best.iter().zip(&all) {
            print!("{name} {b:.0}, ");
        }
        println!("microseconds");
    }

    /// `REVOLVE_SHEET=out.png cargo test sprite_sheet -- --ignored`
    #[test]
    #[ignore = "writes a preview image"]
    fn sprite_sheet() {
        let path = std::env::var("REVOLVE_SHEET").expect("set REVOLVE_SHEET to a file path");
        let all = poses();
        let (cw, ch, cols, zoom) = (124, 112, 8, 2);
        let rows = all.len().div_ceil(cols);
        let (w, h) = (cw * cols * zoom, ch * rows * zoom);
        let mut img = vec![0u8; w * h * 4];
        for px in img.chunks_mut(4) {
            px.copy_from_slice(&[52, 54, 68, 255]);
        }
        for (i, (_, p)) in all.iter().enumerate() {
            let c = paint(p, i == 9);
            for y in 0..ch * zoom {
                for x in 0..cw * zoom {
                    let s = c.px[(y / zoom + 12) * c.w + x / zoom + 26];
                    if s[3] > 0 {
                        let o = ((i / cols * ch * zoom + y) * w + i % cols * cw * zoom + x) * 4;
                        img[o..o + 3].copy_from_slice(&s[..3]);
                    }
                }
            }
        }
        let path = std::path::Path::new(&path);
        crate::engine::renderer::save_png(path, w as u32, h as u32, &img).unwrap();
    }
}
