//! The hunter: a gothic pixel-art hero in a long coat, painted from a posed
//! 2D skeleton onto a small canvas each frame.
//!
//! Units are sprite pixels, y up from the feet, x forward. The figure stands
//! about 44 pixels tall. Cyclic motion is stepped to a handful of frames so
//! it moves like drawn animation rather than a puppet.

use crate::engine::pixel::{Canvas, GLOW, P, Ramp, Rgb8, SOLID, add, hang, lerp_p};
use std::f32::consts::{PI, TAU};

/// World size of one sprite pixel, in metres.
pub const PIXEL: f32 = 0.0425;
pub const CANVAS: (usize, usize) = (176, 136);
pub const ORIGIN: (i32, i32) = (88, 100);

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

#[derive(Debug, Clone, Copy, Default)]
pub struct HeroPose {
    pub run_phase: f32,
    /// 0..1 fraction of top speed.
    pub speed: f32,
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
    /// Active swing: progress 0..1, combo index and reach in pixels.
    pub attack: Option<(f32, u32, f32)>,
    /// Off-hand relic recoil, 0..1.
    pub recoil: f32,
    /// Smoothed drag on cloth and hair: x trails behind, y lifts when falling.
    pub sway: P,
    /// Riding a chain by one hand: at 1 the body streams out behind it, at 0
    /// it hangs straight, and below that it swings ahead.
    pub trail: Option<f32>,
}

/// Blade direction during a swing, measured from straight down.
pub fn swing_angles(combo: u32) -> (f32, f32) {
    match combo {
        0 => (3.7, 0.45),
        1 => (0.15, 3.2),
        2 => (4.3, 0.10),
        // Rising and falling strikes.
        3 => (0.9, 3.9),
        _ => (2.0, -0.9),
    }
}

fn swing_at(progress: f32, combo: u32) -> f32 {
    let (from, to) = swing_angles(combo);
    let p = (progress * 1.9).min(1.0);
    from + (to - from) * (1.0 - (1.0 - p).powi(3))
}

struct Leg {
    thigh: f32,
    knee: f32,
    flat: bool,
}

fn leg(c: &mut Canvas, hip: P, l: &Leg, near: bool) {
    let (cloth, boot) = if near {
        (TROUSER, LEATHER)
    } else {
        (TROUSER_FAR, LEATHER_FAR)
    };
    let shin = l.thigh - l.knee;
    let knee = hang(hip, l.thigh, 9.6);
    let ankle = hang(knee, shin, 8.6);
    if near {
        c.limb_inked(hip, knee, 3.5, 2.7, cloth, INK);
    } else {
        c.limb(hip, knee, 3.4, 2.6, cloth);
    }
    let toe = if l.flat {
        0.0
    } else {
        (shin * 0.9).clamp(-0.9, 0.5) - 0.25
    };
    let tip = add(ankle, (toe.cos() * 3.9, toe.sin() * 3.9 - 0.4));
    c.limb(ankle, tip, 1.9, 1.35, boot);
    c.limb(knee, ankle, 2.7, 1.9, boot);
    // Turned-down boot cuff.
    let cuff = lerp_p(knee, ankle, 0.16);
    let across = (shin.cos() * 2.9, shin.sin() * 2.9);
    let ramp = if near { LEATHER } else { LEATHER_FAR };
    c.line(
        add(cuff, (-across.0, -across.1)),
        add(cuff, across),
        ramp.0[2],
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
        let fold = (u * 7.5 + y * 0.10).sin() * 0.22;
        let v = 0.52 + fold - (top - y) * 0.010 - u * 0.16;
        (ramp.at(v), SOLID)
    });
    c.line(ta, tb, GOLD.0[1], SOLID);
}

/// Paint the cape through points given in character space (shoulder first).
fn cape(c: &mut Canvas, pts: &[P]) {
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
            let a = if torn { 0 } else { SOLID };
            (CAPE.at(0.46 + fold - t * 0.10 + s * 0.02), a)
        });
    }
}

/// Torso lean in radians; positive tips forward.
fn lean_of(p: &HeroPose, run: f32) -> f32 {
    if p.hurt {
        -0.55
    } else if p.dashing {
        1.05
    } else if p.slamming {
        0.30
    } else if p.sliding {
        -0.10
    } else if p.airborne {
        0.12 + (p.vy * 0.010).clamp(-0.14, 0.16) + 0.70 * p.trail.unwrap_or(0.0)
    } else {
        0.03 + 0.26 * run
    }
}

fn run_of(p: &HeroPose) -> f32 {
    if p.speed > 0.12 {
        0.55 + 0.45 * p.speed
    } else {
        0.0
    }
}

/// Shoulder, elbow and hand of the arm that rides a chain, stretched up past
/// the face so that it can be seen to hold on.
fn reach(p: &HeroPose) -> [P; 3] {
    let (lean, d) = (lean_of(p, 0.0), 13.5 - 2.6);
    let shoulder = (lean.sin() * d + 1.5, 20.0 + lean.cos() * d);
    let up = 2.62 - 0.42 * p.trail.unwrap_or(0.0).max(0.0);
    let elbow = hang(shoulder, up - 0.10, 9.0);
    [shoulder, elbow, hang(elbow, up + 0.10, 9.0)]
}

/// Where the raised hand closes on a chain, in character space.
pub fn grip(p: &HeroPose) -> P {
    reach(p)[2]
}

/// Where the cape hangs from, in character space.
pub fn cape_root(p: &HeroPose) -> P {
    let lean = lean_of(p, run_of(p));
    let hip = 20.0 - p.squash.max(0.0) * 6.0 - if p.dashing { 3.0 } else { 0.0 };
    (lean.sin() * 12.0 - 2.4, hip + lean.cos() * 12.0)
}

/// Paint the hunter. `cape_pts` are in character space.
pub fn draw(c: &mut Canvas, p: &HeroPose, cape_pts: &[P]) {
    // Hold poses for a few ticks, like drawn frames.
    let step = |v: f32, n: f32| (v * n).floor() / n;
    let time = step(p.time, 12.0);
    let cyc = step(p.run_phase, 8.0) * TAU;
    let run = run_of(p);
    let idle = !p.airborne && run == 0.0 && !p.dashing;

    let lean = lean_of(p, run);
    let breathe = if idle {
        ((time * 2.4).sin() * 0.8).round() * 0.5
    } else {
        0.0
    };
    let bob = if run > 0.0 {
        ((cyc * 2.0 + 0.6).sin() * 1.3).round()
    } else {
        0.0
    };
    let crouch = (p.squash.max(0.0) * 6.0).round();
    let hip_y = 20.0 + bob - crouch - if p.dashing { 3.0 } else { 0.0 };
    let hip = (0.0, hip_y);
    let torso_len = 13.5 + breathe - p.squash * 1.5;
    let up = |d: f32| (hip.0 + lean.sin() * d, hip.1 + lean.cos() * d);
    let neck = up(torso_len);
    let chest = up(torso_len - 4.0);

    let mk = |thigh, knee, flat| Leg { thigh, knee, flat };
    let (far, near) = if p.hurt {
        (mk(0.75, 0.5, false), mk(0.25, 0.9, false))
    } else if p.dashing {
        (mk(-1.05, 0.35, false), mk(-0.62, 0.75, false))
    } else if p.slamming {
        (mk(0.9, 1.9, false), mk(1.25, 2.0, false))
    } else if p.sliding {
        (mk(-0.25, 0.75, false), mk(0.85, 1.75, false))
    } else if p.swinging {
        let s = (p.sway.0 * 0.05).clamp(-0.6, 0.6);
        let k = p.trail.unwrap_or(0.0);
        (
            mk(-0.35 + s - 1.35 * k, 0.5 - 0.15 * k, false),
            mk(0.15 + s - 1.55 * k, 0.85 - 0.30 * k, false),
        )
    } else if p.airborne {
        if p.vy > 1.5 {
            (mk(-0.45, 0.55, false), mk(1.05, 1.45, false))
        } else {
            (mk(-0.30, 0.65, false), mk(0.55, 0.60, false))
        }
    } else if run > 0.0 {
        let stride = |ph: f32| {
            let thigh = 0.14 + ph.sin() * 0.92 * run;
            // Knee folds while the leg swings through.
            let knee = 0.18 + (ph.cos().max(0.0) * 1.35 + (-ph.sin()).max(0.0) * 0.35) * run;
            mk(thigh, knee, false)
        };
        (stride(cyc + PI), stride(cyc))
    } else {
        // Weight on the back foot; crouching folds both knees.
        let k = crouch * 0.13;
        (
            mk(-0.26 + k * 0.4, 0.05 + k * 1.6, true),
            mk(0.24 + k, 0.10 + k * 2.0, true),
        )
    };

    // --- Back to front ---
    cape(c, cape_pts);

    let drag = p.sway.0 * 0.055;
    let lift = p.sway.1 * 0.05;
    let tail = (-drag - lift).clamp(-1.75, 0.55);
    let waist_back = add(hip, (-4.6, 1.8));
    let waist_mid = add(hip, (0.4, 1.4));
    let waist_front = add(hip, (4.4, 1.6));

    // Off-hand arm (behind the body).
    let shoulder = up(torso_len - 2.6);
    let (fa, fe) = if p.swinging {
        (2.95, 0.05)
    } else if p.recoil > 0.0 {
        (1.55 + p.recoil * 0.30, 0.05)
    } else if p.dashing {
        (-1.2, 0.3)
    } else if p.sliding {
        (-1.9, 0.5)
    } else if p.hurt {
        (1.9, 0.6)
    } else if p.airborne {
        (0.9 + (p.vy * 0.03).clamp(-0.4, 0.5), 0.7)
    } else {
        (0.20 + cyc.sin() * 0.95 * run, 0.30 + 0.75 * run)
    };
    let elbow = hang(shoulder, fa, 7.0);
    let hand = hang(elbow, fa + fe, 6.6);
    if p.trail.is_none() {
        c.limb(shoulder, elbow, 2.6, 2.1, COAT_FAR);
        c.limb(elbow, hand, 2.2, 1.7, LEATHER_FAR);
        // The relic: a gem set in the gauntlet.
        c.glow_limb(
            hand,
            hand,
            1.3 + p.recoil * 1.6,
            1.0,
            if p.recoil > 0.4 { [255; 3] } else { EYE },
        );
    }

    panel(
        c,
        waist_back,
        waist_mid,
        tail * 0.85,
        15.5,
        0.30,
        time,
        LINING,
    );
    leg(c, add(hip, (-1.2, 0.0)), &far, false);
    leg(c, add(hip, (1.0, 0.0)), &near, true);
    panel(c, waist_back, waist_mid, tail, 14.0, 0.20, time, COAT);
    let flap = (near.thigh * 0.55 - drag * 0.5).clamp(-0.9, 0.95);
    panel(
        c,
        add(waist_mid, (0.4, 0.2)),
        waist_front,
        flap,
        9.5,
        0.10,
        time,
        COAT,
    );

    // Torso: coat with linen at the throat, gold piping and a buckled belt.
    c.limb(add(hip, (0.0, 1.0)), chest, 4.4, 5.4, COAT);
    let front = |d: f32, off: f32| {
        let q = up(d);
        (q.0 + lean.cos() * off, q.1 - lean.sin() * off)
    };
    c.line(
        front(2.5, 2.0),
        front(torso_len - 2.0, 1.4),
        GOLD.0[2],
        SOLID,
    );
    c.line(
        front(3.0, 4.0),
        front(torso_len - 2.5, 4.2),
        COAT.0[1],
        SOLID,
    );
    for d in [torso_len - 0.5, torso_len - 1.5, torso_len - 2.5] {
        c.line(front(d, 1.6), front(d, 3.0), LINEN, SOLID);
    }
    c.line(front(1.6, -4.4), front(1.6, 4.4), LEATHER.0[1], SOLID);
    c.line(front(0.8, -4.4), front(0.8, 4.4), LEATHER.0[2], SOLID);
    let buckle = front(1.2, 2.2);
    c.limb(buckle, buckle, 1.4, 1.4, GOLD);

    // Hair streaming from the nape, then the high collar and head.
    let nape = add(neck, (-4.0, 6.0));
    let h1 = hang(nape, (-drag * 1.2 - 0.35 - lift).clamp(-2.4, 0.2), 6.0);
    let h2 = hang(
        h1,
        (-drag * 1.5 - 0.15 - lift * 1.4 + (time * 5.0).sin() * 0.12).clamp(-2.6, 0.5),
        6.5,
    );
    c.limb(h1, h2, 2.0, 0.8, HAIR);
    c.limb(nape, h1, 2.7, 2.1, HAIR);
    let nod = if p.dashing {
        1
    } else if p.airborne && p.vy < -8.0 {
        -1
    } else {
        0
    };
    let (hx, hy) = (
        (neck.0 + lean * 2.0).round() as i32 - 7,
        neck.1.round() as i32 + 12,
    );
    c.stamp(&HEAD, hx, hy - nod, head_key);
    c.poly(
        &[
            front(torso_len - 2.0, -5.0),
            front(torso_len + 4.0, -5.4),
            front(torso_len + 0.6, 0.6),
            front(torso_len - 2.4, 1.0),
        ],
        |x, y| (COAT.at(0.66 + (x - y) * 0.012), SOLID),
    );
    c.line(
        front(torso_len + 4.0, -5.2),
        front(torso_len + 0.4, 0.8),
        GOLD.0[2],
        SOLID,
    );

    // Sword arm.
    let (arm, bend, blade_dir) = match p.attack {
        Some((k, combo, _)) => {
            let a = swing_at(k, combo);
            (a, 0.12, a)
        }
        None if p.dashing => (-1.35, 0.1, -1.55),
        None if p.slamming => (0.55, 0.4, 0.0),
        None if p.sliding => (0.35, 0.8, 0.75),
        None if p.hurt => (-1.6, 0.4, -2.2),
        None if p.swinging => {
            let k = p.trail.unwrap_or(0.0).max(0.0);
            (-0.35 - 0.6 * k, 0.3, -0.65 - 0.75 * k)
        }
        None if p.airborne => {
            let a = -0.55 - (p.vy * 0.03).clamp(-0.5, 0.4);
            (a, 0.4, a - 0.55)
        }
        None if run > 0.0 => {
            let a = -0.62 - cyc.sin() * 0.34 * run;
            (a, 0.35, -1.18 - cyc.sin() * 0.10)
        }
        None => (-0.22, 0.32, -0.62),
    };
    let near_shoulder = add(shoulder, (0.4, -0.4));
    let elbow = hang(near_shoulder, arm, 7.0);
    let grip = hang(elbow, arm + bend, 6.4);
    if let Some((k, combo, reach)) = p.attack {
        trail(c, near_shoulder, k, combo, reach, p.blade.glow);
    }
    sword(c, grip, blade_dir, &p.blade, time);
    c.limb_inked(near_shoulder, elbow, 2.9, 2.3, COAT, INK);
    c.limb_inked(elbow, grip, 2.4, 1.9, STEEL, INK);
    c.limb(grip, grip, 1.8, 1.8, LEATHER);
    // Pauldron with a gilt rim.
    let cap = add(near_shoulder, (-0.4, 1.2));
    c.ink_capsule(cap, cap, 4.9, 4.9, INK);
    c.limb(cap, cap, 3.9, 3.9, STEEL);
    c.line(
        add(cap, (-3.4, -2.6)),
        add(cap, (3.2, -2.6)),
        GOLD.0[2],
        SOLID,
    );
    if p.trail.is_some() {
        // In front of the face, with the gem at the wrist.
        let [shoulder, elbow, hand] = reach(p);
        c.limb_inked(shoulder, elbow, 2.7, 2.2, COAT, INK);
        c.limb_inked(elbow, hand, 2.3, 1.8, LEATHER, INK);
        c.limb(hand, hand, 2.3, 2.3, LEATHER);
        let wrist = lerp_p(elbow, hand, 0.55);
        c.glow_limb(wrist, wrist, 1.2, 1.0, EYE);
    }

    c.finish(INK, 0.30);
}

fn sword(c: &mut Canvas, grip: P, dir: f32, b: &BladeLook, time: f32) {
    let pommel = hang(grip, dir + PI, 2.6);
    let guard = hang(grip, dir, 2.4);
    let tip = hang(guard, dir, b.length);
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
        c.limb(guard, tip, b.width + 0.3, 0.5, STEEL);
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

/// Chunky pixel smear behind a swing.
fn trail(c: &mut Canvas, centre: P, k: f32, combo: u32, reach: f32, glow: Rgb8) {
    let (from, _) = swing_angles(combo);
    let now = swing_at(k, combo);
    // The tail catches up as the swing ends.
    let tail = from + (now - from) * ((k - 0.30) / 0.55).clamp(0.0, 0.96);
    if (now - tail).abs() < 0.08 {
        return;
    }
    let mix = |t: f32| [0, 1, 2].map(|i| (glow[i] as f32 * (1.0 - t) + 255.0 * t) as u8);
    let dark = glow.map(|v| (v as f32 * 0.34) as u8);
    let mid = glow.map(|v| (v as f32 * 0.68) as u8);
    let ramp = [dark, mid, mid, glow, glow, mix(0.55), [255; 3]];
    c.crescent(
        centre,
        reach,
        reach * 0.27 * (1.0 - k * 0.35),
        tail,
        now,
        &ramp,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn poses() -> Vec<(&'static str, HeroPose)> {
        let d = HeroPose::default;
        let run = |k: u32| HeroPose {
            speed: 1.0,
            run_phase: k as f32 / 8.0,
            sway: (9.0, 0.0),
            ..d()
        };
        let mut v = vec![("idle", d()), ("idle2", HeroPose { time: 0.7, ..d() })];
        v.extend((0..8).map(|k| ("run", run(k))));
        v.extend([
            (
                "jump",
                HeroPose {
                    airborne: true,
                    vy: 13.0,
                    sway: (7.0, -6.0),
                    ..d()
                },
            ),
            (
                "apex",
                HeroPose {
                    airborne: true,
                    vy: 0.0,
                    sway: (6.0, 2.0),
                    ..d()
                },
            ),
            (
                "fall",
                HeroPose {
                    airborne: true,
                    vy: -18.0,
                    sway: (5.0, 14.0),
                    ..d()
                },
            ),
            (
                "dash",
                HeroPose {
                    airborne: true,
                    dashing: true,
                    sway: (27.0, 0.0),
                    ..d()
                },
            ),
            (
                "slide",
                HeroPose {
                    airborne: true,
                    sliding: true,
                    vy: -3.0,
                    sway: (0.0, 4.0),
                    ..d()
                },
            ),
            (
                "swing",
                HeroPose {
                    airborne: true,
                    swinging: true,
                    sway: (10.0, 0.0),
                    ..d()
                },
            ),
            (
                "ride",
                HeroPose {
                    airborne: true,
                    swinging: true,
                    trail: Some(1.0),
                    sway: (14.0, 0.0),
                    ..d()
                },
            ),
            (
                "slam",
                HeroPose {
                    airborne: true,
                    slamming: true,
                    vy: -30.0,
                    sway: (0.0, 22.0),
                    ..d()
                },
            ),
            (
                "hurt",
                HeroPose {
                    airborne: true,
                    hurt: true,
                    sway: (-6.0, 0.0),
                    ..d()
                },
            ),
            ("land", HeroPose { squash: 1.0, ..d() }),
            ("fire", HeroPose { recoil: 1.0, ..d() }),
        ]);
        for combo in 0..5 {
            for k in [0.15, 0.4, 0.75] {
                v.push((
                    "attack",
                    HeroPose {
                        attack: Some((k, combo, 48.0)),
                        ..d()
                    },
                ));
            }
        }
        v
    }

    pub fn cape_for(p: &HeroPose) -> Vec<P> {
        let a = (-p.sway.0 * 0.06 - p.sway.1 * 0.07 - 0.12).clamp(-2.6, 0.4);
        (0..9)
            .map(|i| {
                let t = i as f32;
                let start = (-3.0, 32.0);
                let q = hang(start, a, t * 3.4);
                (q.0, q.1 + (t * 0.8 + p.time * 6.0).sin() * 0.8)
            })
            .collect()
    }

    fn paint(p: &HeroPose, flip: bool) -> Canvas {
        let mut c = Canvas::new(CANVAS.0, CANVAS.1, ORIGIN.0, ORIGIN.1);
        c.clear(flip);
        draw(&mut c, p, &cape_for(p));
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
            assert!((26..110).contains(&tall), "{name} is {tall} px tall");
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

    /// `REVOLVE_SHEET=out.png cargo test sprite_sheet -- --ignored`
    #[test]
    #[ignore = "writes a preview image"]
    fn sprite_sheet() {
        let path = std::env::var("REVOLVE_SHEET").expect("set REVOLVE_SHEET to a file path");
        let all = poses();
        let (cw, ch, cols, zoom) = (112, 96, 9, 2);
        let rows = all.len().div_ceil(cols);
        let (w, h) = (cw * cols * zoom, ch * rows * zoom);
        let mut img = vec![0u8; w * h * 4];
        for px in img.chunks_mut(4) {
            px.copy_from_slice(&[52, 54, 68, 255]);
        }
        for (i, (_, p)) in all.iter().enumerate() {
            let c = paint(p, i % 9 == 8);
            for y in 0..ch * zoom {
                for x in 0..cw * zoom {
                    let s = c.px[(y / zoom + 22) * c.w + x / zoom + 32];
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
