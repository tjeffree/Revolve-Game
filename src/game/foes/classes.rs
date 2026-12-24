//! The eight classes. Each has one shape and one colour that nobody else has,
//! so that it can be told apart at a glance and half hidden.

use super::*;
use crate::game::enemies::Act;

const SOOT: Ramp = Ramp(&[[18, 17, 23], [34, 32, 43], [56, 54, 69], [90, 88, 106]]);
const SOOT_FAR: Ramp = Ramp(&[[14, 13, 18], [24, 23, 31]]);
const KNIFE: Ramp = Ramp(&[[150, 168, 190], [226, 238, 250]]);
const IVORY: Ramp = Ramp(&[
    [92, 76, 84],
    [150, 132, 130],
    [206, 191, 179],
    [250, 240, 224],
]);
const IVORY_FAR: Ramp = Ramp(&[[58, 48, 56], [96, 84, 86], [134, 122, 119]]);
const ROSE: Ramp = Ramp(&[[82, 20, 44], [138, 38, 70], [198, 82, 106]]);
const VIOLET: Ramp = Ramp(&[[30, 15, 48], [56, 29, 88], [92, 52, 138], [142, 94, 192]]);
const BONE: Ramp = Ramp(&[
    [92, 76, 60],
    [152, 132, 104],
    [208, 190, 156],
    [246, 234, 208],
]);
const TAR: Ramp = Ramp(&[[24, 17, 18], [48, 35, 33], [80, 59, 51]]);
const COPPER: Ramp = Ramp(&[[70, 30, 22], [128, 60, 38], [192, 104, 62], [240, 168, 112]]);
const OXBLOOD: Ramp = Ramp(&[[46, 10, 17], [84, 20, 29], [126, 38, 43]]);
const IMP: Ramp = Ramp(&[[54, 14, 17], [112, 31, 25], [176, 58, 35], [234, 118, 60]]);
const PLATE: Ramp = Ramp(&[[30, 38, 56], [58, 70, 96], [98, 114, 142], [156, 174, 200]]);
const VOID: Rgb8 = [12, 9, 28];
/// What a Binder's lantern and everything tied to it burns.
pub const HEX: Rgb8 = [188, 104, 255];
const STAR: Rgb8 = [150, 226, 255];

fn mix(a: Rgb8, b: Rgb8, t: f32) -> Rgb8 {
    let t = t.clamp(0.0, 1.0);
    let k = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t) as u8;
    [k(0), k(1), k(2)]
}

/// Move in drawn frames, not smoothly.
fn ticks(e: &Enemy, rate: f32) -> f32 {
    (e.clock * rate).floor() / rate
}

/// Hip, thigh and knee angles, then segment lengths and thicknesses.
struct Limb {
    from: P,
    thigh: f32,
    knee: f32,
    len: (f32, f32),
    fat: (f32, f32, f32),
    foot: f32,
}

fn leg(c: &mut Canvas, l: &Limb, ramp: Ramp) {
    let k = hang(l.from, l.thigh, l.len.0);
    let a = hang(k, l.thigh - l.knee, l.len.1);
    c.limb(l.from, k, l.fat.0, l.fat.1, ramp);
    c.limb(a, add(a, (l.foot, -0.3)), l.fat.2, l.fat.2 * 0.7, ramp);
    c.limb(k, a, l.fat.1, l.fat.2, ramp);
}

pub(super) fn sootcloak(c: &mut Canvas, e: &Enemy) {
    let (charge, act) = (e.charge(), e.craft.act);
    let cutting = act == Act::Cut && e.mood == Mood::Windup;
    let throwing = act == Act::Smoke && e.mood == Mood::Windup;
    let striking = e.mood == Mood::Strike;
    let tick = ticks(e, 10.0);
    let stride = (e.body.vx.abs() / 3.0).min(1.0);
    let cyc = tick * TAU * 1.3;
    let (lean, low) = match e.mood {
        Mood::Strike => (1.0, 4.0),
        Mood::Windup if cutting => (0.10 - 0.30 * charge, 4.0),
        Mood::Windup => (-0.12, 0.0),
        Mood::Recover => (0.72, 4.5),
        Mood::Stagger => (-0.45, 2.0),
        Mood::Idle => (0.34, 1.0 + stride * (cyc * 2.0).sin().abs()),
    };
    let hip = (0.0, 14.0 - low);
    let up = |d: f32| (hip.0 + lean.sin() * d, hip.1 + lean.cos() * d);

    // Quick thin legs.
    for (s, ramp) in [(-1.0, SOOT_FAR), (1.0, SOOT)] {
        let swing = match e.mood {
            Mood::Strike | Mood::Recover => s * 0.75,
            _ if stride > 0.1 => (cyc + if s > 0.0 { 0.0 } else { PI }).sin() * 0.7 * stride,
            _ => s * 0.28,
        };
        let l = Limb {
            from: add(hip, (s * 1.6, 0.0)),
            thigh: swing + 0.22,
            knee: 0.55,
            len: (7.0, 7.2 - low * 0.7),
            fat: (2.5, 2.0, 1.6),
            foot: 3.2,
        };
        leg(c, &l, ramp);
    }

    // The stovepipe it carries its soot in.
    let base = add(up(3.0), (-5.5, 0.0));
    let top = add(up(24.0), (-9.0, 1.5));
    c.limb(base, top, 3.1, 3.1, IRON);
    for t in [0.25, 0.7] {
        let p = lerp_p(base, top, t);
        c.line(add(p, (-3.0, 0.6)), add(p, (3.0, -0.6)), IRON.0[0], SOLID);
    }
    if throwing {
        let r = 1.4 + 2.6 * charge;
        c.glow_limb(
            add(top, (0.0, 2.0)),
            add(top, (0.0, 3.5)),
            r,
            r,
            heat(charge, false),
        );
    }
    c.poly(
        &[
            add(top, (-6.0, 4.0)),
            add(top, (6.0, 4.0)),
            add(top, (0.0, 9.5)),
        ],
        |x, _| (IRON.at(0.6 - (x - top.0) * 0.05), SOLID),
    );

    // Cloak: a ragged triangle.
    let neck = up(16.0);
    let flap = (tick * 9.0).sin() * 1.6 * (0.3 + stride);
    let hem = [
        add(neck, (3.8, 1.0)),
        add(neck, (-4.5, 1.0)),
        add(hip, (-9.5, 2.0)),
        add(hip, (-14.0 - stride * 3.0, -6.5 + flap)),
        add(hip, (-8.5, -4.5)),
        add(hip, (-7.0, -10.0 + flap * 0.5)),
        add(hip, (-3.0, -5.0)),
        add(hip, (0.5, -10.5)),
        add(hip, (3.5, -4.5)),
        add(hip, (7.0, -8.0 - flap * 0.5)),
        add(hip, (6.5, 2.0)),
    ];
    c.poly(&hem, |x, y| {
        let fold = (x * 0.95 + y * 0.12).sin() * 0.14;
        let v = 0.50 - (x - hip.0) * 0.022 + (y - hip.1) * 0.014 + fold;
        (SOOT.at(v), SOLID)
    });

    // Hood, with nothing in it but eyes.
    let head = add(neck, (2.0 + lean * 2.0, 4.5));
    c.limb(
        add(head, (-2.0, 2.5)),
        add(head, (-8.0, 5.0)),
        3.0,
        0.5,
        SOOT,
    );
    c.limb_inked(neck, head, 4.6, 5.4, SOOT, INK);
    let face = add(head, (2.0, -0.8));
    c.limb(face, face, 3.3, 3.3, Ramp(&[INK]));
    let hot = if striking || cutting {
        mix([170, 186, 214], [255; 3], 0.4 + charge)
    } else {
        [150, 162, 188]
    };
    for x in [0.8, 3.4] {
        let p = add(face, (x - 0.6, 0.4));
        let r = if cutting { 0.6 + 1.3 * charge } else { 0.7 };
        c.glow_limb(p, p, r, r, hot);
    }

    // One cold edge.
    let shoulder = up(13.0);
    let (grip, dir) = match e.mood {
        Mood::Strike => (add(shoulder, (13.0, -1.0)), PI * 0.5),
        Mood::Windup if cutting => (add(shoulder, (-7.0 * charge, 1.0)), PI * 0.5 + 0.35),
        Mood::Recover => (add(shoulder, (10.0, -8.0)), 0.9),
        Mood::Stagger => (add(shoulder, (-5.0, 4.0)), 2.6),
        _ => (add(shoulder, (6.0, -7.0)), 2.0),
    };
    c.limb_inked(shoulder, grip, 2.5, 1.9, SOOT, INK);
    let tip = hang(grip, dir, 11.0);
    c.limb(grip, tip, 1.5, 0.4, KNIFE);
    if striking || cutting {
        c.line(grip, tip, [240, 248, 255], GLOW);
    }
    if throwing {
        let hand = add(shoulder, (4.0, 7.0 + 4.0 * charge));
        c.limb_inked(shoulder, hand, 2.4, 1.8, SOOT, INK);
        let flask = add(hand, (1.0, 2.5));
        c.limb(flask, flask, 2.8, 2.8, BRASS);
        c.glow_limb(flask, flask, 1.4, 1.4, heat(charge, false));
    }
    if striking {
        for (y, len) in [(2.0, 20.0), (-4.0, 14.0), (7.0, 11.0)] {
            let from = add(hip, (-12.0, y));
            c.line(from, add(from, (-len, 0.0)), [176, 190, 214], GLOW);
        }
    }
}

pub(super) fn votary(c: &mut Canvas, e: &Enemy) {
    let (charge, act) = (e.charge(), e.craft.act);
    let song = e.litany();
    let kneeling = act == Act::Litany && matches!(e.mood, Mood::Windup | Mood::Strike);
    let judging = act == Act::Judge && e.mood == Mood::Windup;
    let striking = e.mood == Mood::Strike && !kneeling;
    let tick = ticks(e, 8.0);
    let stride = (e.body.vx.abs() / 1.6).min(1.0);
    let cyc = tick * TAU * 0.55;
    let gold: Rgb8 = [255, 214, 132];
    let hot = mix(
        [255, 150, 96],
        [255, 250, 226],
        charge.max(song.unwrap_or(0.0)),
    );
    let (lean, hip) = if kneeling {
        (0.16, (0.0, 15.0))
    } else {
        match e.mood {
            Mood::Windup if judging => (-0.08, (0.0, 23.0)),
            Mood::Windup => (-0.24 * charge, (-2.5 * charge, 22.0)),
            Mood::Strike => (0.46, (4.0, 20.0)),
            Mood::Recover if act == Act::Main => (0.34, (3.0, 20.0)),
            Mood::Stagger => (-0.28, (-2.0, 21.0)),
            _ => (0.04, (0.0, 23.0 + (cyc * 2.0).sin().round() * stride)),
        }
    };
    let up = |d: f32| (hip.0 + lean.sin() * d, hip.1 + lean.cos() * d);
    let neck = up(24.0);
    let head = add(neck, (1.5, 5.5));

    // The halo is a clock: it fills as the litany goes on.
    let halo = add(head, (-2.0, 1.0));
    let spin = tick * if song.is_some() { 4.0 } else { 0.4 };
    let lit = song.map_or(if judging { charge } else { 0.0 }, |k| 0.1 + 0.9 * k);
    for i in 0..24 {
        let a = TAU * i as f32 / 24.0;
        let p = hang(halo, PI - a, 10.5);
        c.limb(p, p, 1.7, 1.7, BRASS);
        if i % 2 == 0 {
            let t = hang(halo, spin + a, 13.2);
            c.limb(t, t, 1.2, 1.2, BRASS);
        }
    }
    for i in 0..(lit * 24.0) as u32 {
        let p = hang(halo, PI - TAU * i as f32 / 24.0, 10.5);
        c.glow_limb(p, p, 1.3, 1.3, hot);
    }

    // Shield on its back when it is not between you.
    let shield = |c: &mut Canvas, at: P, squash: f32| {
        let disc = |r: f32| -> Vec<P> {
            (0..20)
                .map(|i| {
                    let a = TAU * i as f32 / 20.0;
                    add(at, (a.cos() * r * squash, a.sin() * r))
                })
                .collect()
        };
        let shade = |x: f32, y: f32| 0.55 - (x - at.0) * 0.035 + (y - at.1) * 0.03;
        c.poly(&disc(12.0), |x, y| (BRASS.at(shade(x, y)), SOLID));
        c.poly(&disc(10.2), |x, y| (IVORY.at(shade(x, y) + 0.1), SOLID));
        c.poly(&disc(6.4), |x, y| (ROSE.at(shade(x, y)), SOLID));
        for i in 0..8 {
            let a = TAU * i as f32 / 8.0;
            let p = add(at, (a.cos() * 9.6 * squash, a.sin() * 9.6));
            c.line(at, p, BRASS.0[2], SOLID);
        }
        c.limb(at, at, 2.6, 2.6, BRASS);
    };
    let guard = e.mood == Mood::Idle;
    if !guard {
        shield(c, add(hip, (-11.0, 9.0)), 0.6);
    }

    // Legs like buttresses.
    let (far, near) = if kneeling {
        ((-0.35, 1.45), (1.25, 1.35))
    } else if striking {
        ((-0.75, 0.15), (0.85, 0.75))
    } else {
        let s = cyc.sin() * 0.36 * stride;
        ((-0.20 - s, 0.12), (0.24 + s, 0.20))
    };
    for (x, (thigh, knee), ramp) in [(-3.0, far, IVORY_FAR), (3.0, near, IVORY)] {
        let l = Limb {
            from: add(hip, (x, 0.0)),
            thigh,
            knee,
            len: (10.5, 10.5),
            fat: (5.0, 4.4, 3.8),
            foot: 5.0,
        };
        leg(c, &l, ramp);
        let k = hang(l.from, thigh, 10.5);
        c.limb(k, k, 3.0, 3.0, BRASS);
    }
    let tab = add(hip, (1.0, 2.0));
    c.poly(
        &[
            add(tab, (-6.0, 0.0)),
            add(tab, (7.0, 0.0)),
            add(tab, (5.5, -15.0)),
            add(tab, (1.0, -12.0)),
            add(tab, (-4.0, -15.5)),
        ],
        |x, y| {
            let v = 0.6 - (x - tab.0) * 0.05 + (x * 0.9).sin() * 0.12 + (y - tab.1) * 0.01;
            (ROSE.at(v), SOLID)
        },
    );

    // The breastplate is a shrine with a candle in it.
    c.limb(add(hip, (0.0, 2.0)), up(15.0), 8.0, 11.0, IVORY);
    c.line(up(2.0), add(up(2.0), (8.0, 0.0)), BRASS.0[2], SOLID);
    let w = add(up(10.5), (3.0, 0.0));
    let arch = |k: f32| {
        [
            add(w, (-4.0 * k, -5.0 * k)),
            add(w, (4.0 * k, -5.0 * k)),
            add(w, (4.0 * k, 2.0 * k)),
            add(w, (0.0, 7.0 * k)),
            add(w, (-4.0 * k, 2.0 * k)),
        ]
    };
    c.poly(&arch(1.3), |_, _| (BRASS.0[1], SOLID));
    c.poly(&arch(0.95), |x, y| {
        // Leaded panes, two colours of glass.
        let pane =
            ((x - w.0 + 20.0) / 2.6).floor() as i32 + ((y - w.1 + 20.0) / 3.0).floor() as i32;
        let glass = if pane % 2 == 0 { [255, 126, 118] } else { gold };
        (mix(glass, hot, charge.max(lit)), GLOW)
    });

    // Great helm with a cross cut in it.
    c.limb(neck, head, 5.8, 5.6, IVORY);
    c.limb(
        add(head, (-0.5, 4.0)),
        add(head, (0.0, 6.5)),
        4.2,
        2.6,
        IVORY,
    );
    let slit = add(head, (2.5, 0.0));
    c.line(add(slit, (-2.5, 0.5)), add(slit, (3.0, 0.5)), hot, GLOW);
    c.line(add(slit, (0.8, -4.0)), add(slit, (0.8, 3.0)), hot, GLOW);

    // Mace.
    let shoulder = add(up(19.0), (0.0, 0.0));
    let (grip, dir) = if kneeling {
        (add(hip, (14.0, 9.0)), PI)
    } else {
        match e.mood {
            Mood::Windup if judging => (add(shoulder, (8.0, 8.0 + 3.0 * charge)), PI),
            Mood::Windup => (
                add(shoulder, (5.0 - 10.0 * charge, -4.0 + 10.0 * charge)),
                PI - 0.5 - 1.3 * charge,
            ),
            Mood::Strike => (add(shoulder, (14.0, -4.0)), PI * 0.5 - 0.35),
            Mood::Recover if act == Act::Main => (add(shoulder, (12.0, -10.0)), 0.9),
            Mood::Stagger => (add(shoulder, (-4.0, -5.0)), PI + 0.8),
            _ => (add(shoulder, (7.0, -10.0)), PI - 0.45),
        }
    };
    let top = hang(grip, dir, 16.0);
    c.limb(hang(grip, dir + PI, 6.0), top, 1.3, 1.3, POLE);
    gear(c, top, 5.0, 7, dir, BRASS);
    if charge > 0.25 || striking {
        let r = 1.4 + 2.2 * charge;
        c.glow_limb(top, top, r, r, hot);
    }
    if striking {
        for off in [-3.0, 0.0, 3.0] {
            let from = hang(top, dir + PI * 0.5, off);
            c.line(from, hang(from, dir + PI * 0.72, 17.0), gold, GLOW);
        }
    }
    c.limb_inked(shoulder, grip, 3.8, 3.0, IVORY, INK);
    c.ink_capsule(shoulder, shoulder, 7.8, 7.8, INK);
    c.limb(shoulder, shoulder, 6.8, 6.8, IVORY);
    c.line(
        add(shoulder, (-6.0, -3.5)),
        add(shoulder, (6.0, -3.5)),
        BRASS.0[2],
        SOLID,
    );
    if guard {
        shield(c, add(hip, (13.0, 3.0)), 0.86);
    }
}

pub(super) fn binder(c: &mut Canvas, e: &Enemy) {
    let (charge, act) = (e.charge(), e.craft.act);
    let binding = act == Act::Bind && e.mood == Mood::Windup;
    let hurt = e.mood == Mood::Stagger;
    let sway = (ticks(e, 12.0) * 1.4).sin();
    let hot = mix(HEX, [250, 232, 255], charge);
    let lean = if hurt { -0.22 } else { 0.05 + 0.03 * sway };
    let up = |d: f32| (lean.sin() * d, 4.0 + lean.cos() * d);

    // Robes, narrow as a candle.
    let robe = [
        (-10.0, 2.0),
        (10.0, 2.0),
        add(up(22.0), (6.5, 0.0)),
        add(up(32.0), (4.5, 0.0)),
        add(up(32.0), (-5.0, 0.0)),
        add(up(22.0), (-7.5, 0.0)),
    ];
    c.poly(&robe, |x, y| {
        let v = 0.52 - x * 0.035 + y * 0.004 + (x * 1.25).sin() * 0.13;
        (VIOLET.at(v), SOLID)
    });
    let stole = add(up(30.0), (1.5, 0.0));
    c.line(stole, (3.5, 6.0), BRASS.0[2], SOLID);
    c.line(add(stole, (1.0, 0.0)), (4.5, 6.0), BRASS.0[1], SOLID);

    // Pale mask under a tall mitre.
    let face = add(up(37.0), (1.5, 0.0));
    c.limb(up(32.0), face, 3.4, 4.6, BONE);
    c.poly(
        &[
            add(face, (-5.5, 2.0)),
            add(face, (5.5, 2.0)),
            add(face, (6.0, 12.0)),
            add(face, (0.5, 21.0)),
            add(face, (-5.0, 12.0)),
        ],
        |x, y| {
            let v = 0.62 - (x - face.0) * 0.05 + (y - face.1) * 0.006;
            (VIOLET.at(v), SOLID)
        },
    );
    c.line(
        add(face, (-5.0, 3.0)),
        add(face, (5.0, 3.0)),
        BRASS.0[2],
        SOLID,
    );
    c.line(
        add(face, (0.5, 4.0)),
        add(face, (0.5, 18.0)),
        BRASS.0[2],
        SOLID,
    );
    for x in [0.0, 3.0] {
        let p = add(face, (x, -0.5));
        c.glow_limb(p, p, 0.8 + charge * 0.5, 0.8 + charge * 0.5, hot);
    }
    // A mouth that opens when it sings.
    if binding {
        let m = add(face, (1.8, -3.0));
        c.limb(m, m, 0.8 + 1.2 * charge, 0.8 + 1.2 * charge, Ramp(&[INK]));
    }

    // The free hand, raised to conduct or to curse.
    let shoulder = up(28.0);
    let lift = if hurt { 0.2 } else { 1.1 + 1.5 * charge };
    let elbow = hang(add(shoulder, (-3.0, 0.0)), -lift, 8.0);
    let hand = hang(elbow, -lift - 0.6, 7.0);
    c.limb_inked(shoulder, elbow, 3.4, 3.0, VIOLET, INK);
    c.limb_inked(elbow, hand, 3.2, 1.6, VIOLET, INK);
    c.limb(hand, hand, 1.6, 1.6, BONE);

    // Lantern on a chain; it whirls overhead for a summoning.
    let grip = add(shoulder, (12.0, 3.0 + 6.0 * charge * binding as i32 as f32));
    c.limb_inked(shoulder, grip, 3.3, 2.2, VIOLET, INK);
    c.limb(grip, grip, 1.7, 1.7, BONE);
    let swing = if binding { e.clock * 11.0 } else { sway * 0.35 };
    let lamp = hang(grip, swing, 13.0);
    for i in 0..5 {
        let p = lerp_p(grip, lamp, i as f32 / 5.0);
        c.put(p.0 as i32, p.1 as i32, BRASS.0[2 + i % 2], SOLID);
    }
    c.limb(
        add(lamp, (0.0, 2.5)),
        add(lamp, (0.0, -2.5)),
        3.8,
        3.8,
        BRASS,
    );
    let r = 2.3 + 1.6 * charge;
    c.glow_limb(lamp, lamp, r, r, hot);

    // The pulpit, in front of all of it.
    let brick = |x: f32, y: f32| {
        let joint = y.rem_euclid(5.0) < 1.0 || (x + (y / 5.0).floor() * 3.0).rem_euclid(7.0) < 1.0;
        let v = 0.60 - x * 0.02 + y * 0.008 - if joint { 0.26 } else { 0.0 };
        (STONE.at(v), SOLID)
    };
    c.poly(
        &[(-13.0, -1.0), (13.0, -1.0), (13.0, 13.0), (-13.0, 13.0)],
        brick,
    );
    c.poly(
        &[
            (-13.0, -1.0),
            (13.0, -1.0),
            (8.0, -10.0),
            (2.0, -20.0),
            (-2.0, -20.0),
            (-8.0, -10.0),
        ],
        brick,
    );
    c.limb((-13.5, 14.0), (13.5, 14.0), 1.8, 1.8, IRON);
    c.limb((-13.5, -1.0), (13.5, -1.0), 1.6, 1.6, IRON);
    for x in [-6.5, 0.0, 6.5] {
        c.limb((x, 3.5), (x, 8.0), 1.8, 1.8, Ramp(&[[20, 14, 30]]));
        c.put(x as i32, 6, HEX, GLOW);
    }
}

pub(super) fn imp(c: &mut Canvas, e: &Enemy) {
    let charge = e.charge();
    let hurt = e.mood == Mood::Stagger;
    let beat = (e.clock * if hurt { 5.0 } else { 17.0 }).sin();
    let body = (0.0, 9.0 + beat);
    let head = add(body, (3.0, 7.0));
    for (x, ramp) in [(1.5, Ramp(&HIDE_FAR)), (-2.0, HIDE)] {
        if ramp.0.len() == HIDE.0.len() {
            // Tail, between the wings.
            let t = add(body, (-8.0, -4.0 - beat));
            c.limb(add(body, (-2.0, -2.0)), t, 1.4, 0.7, IMP);
            c.poly(
                &[add(t, (1.0, 2.0)), add(t, (-4.0, 0.5)), add(t, (0.5, -2.5))],
                |_, _| (IMP.0[1], SOLID),
            );
        }
        let root = add(body, (x, 3.0));
        let wrist = add(root, (-6.0, 6.0 + beat * 5.0));
        c.poly(
            &[
                root,
                wrist,
                add(wrist, (-7.0, 1.0 + beat * 3.0)),
                add(wrist, (-5.0, -4.0)),
                add(wrist, (-3.0, -7.0)),
                add(root, (-2.0, -4.0)),
            ],
            |x, y| (ramp.at(0.5 + ((x + y) * 0.7).sin() * 0.2), SOLID),
        );
    }
    // A pot belly on two dangling legs.
    for x in [-1.5, 2.0] {
        let k = add(body, (x, -6.0));
        c.limb(add(body, (x, -2.0)), k, 1.8, 1.3, IMP);
        c.limb(k, add(k, (1.8, -0.5)), 1.2, 0.8, IMP);
    }
    c.limb(add(body, (0.0, -1.0)), add(body, (1.0, 2.0)), 5.2, 4.4, IMP);
    c.limb(head, head, 5.6, 5.6, IMP);
    // Ears, horns, and altogether too much grin.
    c.limb(
        add(head, (-3.5, 1.5)),
        add(head, (-9.0, 4.5)),
        2.0,
        0.4,
        IMP,
    );
    for x in [-1.5, 2.5] {
        let b = add(head, (x, 4.5));
        c.limb(b, add(b, (1.5, 4.5)), 1.4, 0.3, BONE);
    }
    let eye = mix([255, 214, 70], [255, 252, 220], charge);
    for x in [0.6, 3.8] {
        let p = add(head, (x, 1.2));
        c.glow_limb(p, p, 1.0, 1.0, eye);
    }
    let lip = add(head, (-0.5, -2.4));
    for i in 0..7 {
        let y = lip.1 - if i == 0 || i == 6 { -1.0 } else { 0.0 };
        let tooth = if i % 2 == 0 { BONE.0[3] } else { INK };
        c.put((lip.0 + i as f32) as i32, y as i32, tooth, SOLID);
    }
    // A cinder over its head, or somebody else's ember.
    let reach = add(body, (3.0, 3.0));
    if e.craft.loot.is_some() {
        let held = add(body, (6.0, -1.0));
        c.glow_limb(held, held, 3.0, 3.0, [255, 156, 60]);
        c.glow_limb(held, held, 1.4, 1.4, [255, 236, 180]);
        c.limb(reach, add(held, (0.0, 2.0)), 1.6, 1.2, IMP);
    } else if charge > 0.0 {
        let ball = add(head, (2.0, 10.0 + charge * 2.0));
        c.limb(reach, add(ball, (0.0, -3.0)), 1.6, 1.2, IMP);
        let r = 1.0 + 2.8 * charge;
        c.glow_limb(ball, ball, r, r, heat(charge, false));
    } else {
        c.limb(reach, add(reach, (4.0, -3.0)), 1.6, 1.0, IMP);
    }
}

pub(super) fn walker(c: &mut Canvas, e: &Enemy) {
    let charge = e.charge();
    let striking = e.mood == Mood::Strike;
    let open = matches!(e.mood, Mood::Recover | Mood::Stagger);
    let tick = ticks(e, 8.0);
    let bob = (tick * 2.2).sin() * 1.2;
    let cyc = tick * TAU * 0.5;
    let stride = (e.body.vx.abs() / 2.2).min(1.0);
    let (lean, shift) = match e.mood {
        Mood::Windup => (-0.16 * charge, -2.0 * charge),
        Mood::Strike => (0.40, 4.0),
        Mood::Recover => (0.30, 2.0),
        Mood::Stagger => (-0.30, -2.0),
        Mood::Idle => (0.12, 0.0),
    };
    let hip = (shift, 23.0 + bob);
    let up = |d: f32| (hip.0 + lean.sin() * d, hip.1 + lean.cos() * d);

    // Night, in the shape of a man, with stars that do not move with it.
    let night = |x: f32, y: f32| {
        let (i, j) = ((x + 200.0).floor() as i32, (y + 200.0).floor() as i32);
        let h = (i.wrapping_mul(7349) ^ j.wrapping_mul(9151)).unsigned_abs() % 97;
        let blink = ((tick * 1.7 + h as f32).sin() + 1.0) * 0.5;
        if h < 4 && blink > 0.25 {
            (mix(VOID, STAR, blink), GLOW)
        } else {
            let k = 0.10 * (x * 0.4 + y * 0.3 + tick).sin();
            (mix(VOID, [44, 34, 84], 0.25 + k), SOLID)
        }
    };
    let trail = |s: f32| {
        let swing = (cyc + s).sin() * 4.0 * stride;
        (hip.0 + swing + if striking { -6.0 } else { 0.0 }, 1.0 + bob)
    };
    // Its legs come to nothing before they reach the floor.
    for (s, w) in [(0.0, 4.5), (PI, 5.0)] {
        let f = trail(s);
        c.poly(
            &[
                add(hip, (-w, 2.0)),
                add(hip, (w, 2.0)),
                (f.0 + 2.0, 8.0),
                (f.0 - 2.0, f.1),
                (f.0 - 4.0, 9.0),
            ],
            night,
        );
        // Greaves with no shins in them.
        let k = lerp_p(hip, f, 0.62);
        c.limb(add(k, (0.0, 3.0)), add(k, (-0.5, -4.0)), 3.4, 2.4, PLATE);
        c.line(add(k, (-1.0, 3.0)), add(k, (-1.0, -3.0)), PLATE.0[0], SOLID);
    }
    let chest = up(15.0);
    c.poly(
        &[
            add(hip, (-5.0, 0.0)),
            add(hip, (6.0, 0.0)),
            add(chest, (9.0, 2.0)),
            add(chest, (6.0, 9.0)),
            add(chest, (-7.0, 9.0)),
            add(chest, (-9.0, 2.0)),
        ],
        night,
    );
    // The cuirass hangs open down the middle.
    let gap = if open { 4.5 } else { 2.0 };
    for (s, w) in [(-1.0, 8.0), (1.0, 6.5)] {
        c.poly(
            &[
                add(chest, (s * gap, 7.0)),
                add(chest, (s * (gap + w), 5.0)),
                add(chest, (s * (gap + w - 1.0), -5.0)),
                add(hip, (s * (gap + 2.0), 2.0)),
                add(chest, (s * gap, -6.0)),
            ],
            |x, y| {
                let v = 0.55 - (x - chest.0) * 0.03 + (y - chest.1) * 0.02;
                (PLATE.at(v), SOLID)
            },
        );
    }
    if open {
        // Now there is something in there to hit.
        c.glow_limb(chest, add(chest, (0.0, -4.0)), 2.2, 1.2, STAR);
    }

    // Arms too long for the sleeves they came in.
    let hot = mix([92, 120, 220], [232, 250, 255], charge);
    for (s, near) in [(-1.0, false), (1.0, true)] {
        let shoulder = add(up(20.0), (s * 6.5, 0.0));
        let hand = match e.mood {
            Mood::Windup => add(shoulder, (s * 6.0 - 6.0 * charge, 4.0 + 13.0 * charge)),
            Mood::Strike => add(shoulder, (24.0 - s * 2.0, -4.0 + s * 4.0)),
            Mood::Recover => add(shoulder, (15.0, -15.0)),
            _ => add(shoulder, (5.0 + (cyc + s).sin() * 2.5 * stride, -20.0)),
        };
        let elbow = add(lerp_p(shoulder, hand, 0.5), (-2.0, -2.0));
        for (a, b, ra, rb) in [(shoulder, elbow, 2.8, 2.4), (elbow, hand, 2.4, 1.8)] {
            c.limb(a, b, ra, rb, Ramp(&[VOID, [30, 24, 60]]));
        }
        c.limb(lerp_p(elbow, hand, 0.45), hand, 3.0, 2.6, PLATE);
        for k in [-1.4, 0.0, 1.4] {
            let reach = if striking { (6.0, k) } else { (2.0 + k, -4.5) };
            c.line(add(hand, (k * 0.6, 0.0)), add(hand, reach), hot, GLOW);
        }
        if near {
            c.ink_capsule(shoulder, shoulder, 6.6, 6.6, INK);
        }
        c.limb(shoulder, shoulder, 5.6, 5.6, PLATE);
        c.limb(shoulder, add(shoulder, (s * 5.0, 4.5)), 2.0, 0.4, PLATE);
    }

    // An empty helm, tipped to one side.
    let neck = up(26.0);
    let crown = add(neck, (1.5, 7.0));
    c.limb(neck, crown, 5.4, 5.0, PLATE);
    c.poly(
        &[
            add(neck, (0.0, 0.0)),
            add(neck, (6.5, 1.0)),
            add(neck, (7.0, 7.0)),
            add(neck, (1.0, 8.0)),
        ],
        night,
    );
    for x in [2.6, 5.4] {
        let p = add(neck, (x, 4.8));
        let r = 0.7 + 0.8 * charge;
        c.glow_limb(p, p, r, r, hot);
    }
    c.limb(
        add(crown, (-1.0, 4.0)),
        add(crown, (-7.0, 8.0)),
        1.8,
        0.4,
        PLATE,
    );
}

pub(super) fn archer(c: &mut Canvas, e: &Enemy) {
    let charge = e.charge();
    let hurt = e.mood == Mood::Stagger;
    let loosed = e.mood == Mood::Recover;
    let breath = (ticks(e, 6.0) * 1.6).sin() * 0.6;

    // An iron bracket to kneel on.
    c.poly(
        &[
            (-14.0, 0.0),
            (12.0, 0.0),
            (10.0, -3.5),
            (-3.0, -6.0),
            (-9.0, -16.0),
            (-13.0, -16.0),
        ],
        |x, y| (IRON.at(0.50 - x * 0.015 + y * 0.02), SOLID),
    );
    c.limb((-14.0, 0.0), (12.0, 0.0), 1.6, 1.6, BRASS_FAR);

    let lean = if hurt { -0.35 } else { -0.08 - 0.12 * charge };
    let hip = (-3.0, 9.5);
    let up = |d: f32| (hip.0 + lean.sin() * d, hip.1 + lean.cos() * d + breath);
    let far = Limb {
        from: hip,
        thigh: -0.15,
        knee: 1.45,
        len: (7.5, 8.0),
        fat: (3.2, 2.6, 2.0),
        foot: 1.0,
    };
    leg(c, &far, TAR);
    // Quiver, full of long pale shafts.
    let q = add(up(12.0), (-5.0, 0.0));
    for x in [-2.4, -0.4, 1.8] {
        let t = add(q, (x - 3.0, 13.0 - x.abs()));
        c.line(q, t, BONE.0[1], SOLID);
        c.limb(t, add(t, (-0.6, 2.4)), 1.1, 0.6, CLOTH);
    }
    c.limb(add(q, (2.0, -8.0)), add(q, (-1.5, 5.0)), 2.4, 2.8, TAR);

    let near = Limb {
        from: add(hip, (1.5, 0.0)),
        thigh: 1.35,
        knee: 1.40,
        len: (8.5, 8.5),
        fat: (3.4, 2.8, 2.2),
        foot: 3.6,
    };
    leg(c, &near, TAR);
    c.limb(hip, up(13.0), 5.0, 6.0, TAR);
    c.poly(
        &[
            add(up(14.0), (-6.0, 1.0)),
            add(up(14.0), (5.0, 1.0)),
            add(hip, (5.0, -2.0)),
            add(hip, (-4.0, -5.0)),
            add(hip, (-9.0, -3.0)),
        ],
        |x, y| {
            (
                TAR.at(0.55 - x * 0.03 + (x * 0.8 + y * 0.2).sin() * 0.16),
                SOLID,
            )
        },
    );
    // Hood, and a mask made from something's skull.
    let head = add(up(18.0), (1.5, 1.5));
    c.limb(
        add(head, (-2.0, 1.0)),
        add(head, (-7.0, -1.0)),
        3.4,
        1.0,
        TAR,
    );
    c.limb(head, head, 5.6, 5.6, TAR);
    let mask = add(head, (2.4, -0.8));
    c.limb(mask, add(mask, (3.0, -2.0)), 3.2, 1.6, BONE);
    let eye = heat(charge, false);
    c.put(mask.0 as i32 + 1, mask.1 as i32 + 1, eye, GLOW);
    c.put(mask.0 as i32 + 2, mask.1 as i32 + 1, eye, GLOW);

    // A bow taller than its archer.
    let hold = add(up(13.0), (15.0, 1.0));
    let bend = 5.0 + 5.0 * charge;
    let limb = |t: f32| (hold.0 + 2.0 - bend * t * t, hold.1 + 27.0 * t);
    for i in -9i32..9 {
        let (a, b) = (i as f32 / 9.0, (i + 1) as f32 / 9.0);
        let w = 1.9 - 1.1 * a.abs().max(b.abs());
        c.limb(limb(a), limb(b), w, w, BONE);
    }
    for t in [-0.12, 0.12] {
        c.limb(limb(t), limb(t), 1.9, 1.9, OXBLOOD);
    }
    let shoulder = up(12.0);
    let draw = if loosed || hurt {
        limb(1.0).0 - 0.5
    } else {
        limb(1.0).0 - 13.0 * charge
    };
    let nock = (draw, hold.1);
    let string = mix([150, 138, 116], [255, 240, 200], charge);
    let shine = if charge > 0.4 { GLOW } else { SOLID };
    c.line(limb(1.0), nock, string, shine);
    c.line(limb(-1.0), nock, string, shine);
    if !loosed && !hurt {
        let tip = (hold.0 + 6.0, hold.1);
        c.line(nock, tip, BONE.0[3], SOLID);
        let r = 0.9 + 2.0 * charge;
        c.glow_limb(tip, add(tip, (1.5, 0.0)), r, r * 0.6, heat(charge, false));
    }
    c.limb_inked(shoulder, hold, 2.4, 1.8, TAR, INK);
    c.limb(hold, hold, 1.9, 1.9, BONE);
    let elbow = add(lerp_p(shoulder, nock, 0.4), (-5.0, 2.5));
    c.limb_inked(shoulder, elbow, 2.6, 2.2, TAR, INK);
    c.limb_inked(elbow, nock, 2.2, 1.6, TAR, INK);
}

pub(super) fn carillonneur(c: &mut Canvas, e: &Enemy) {
    // 0..1 through the bar; everything here moves on the beat.
    let bar = e.charge();
    let beat = (bar * 4.0).floor();
    let part = (bar * 4.0).fract();
    let hurt = e.mood == Mood::Stagger;
    let stride = (e.body.vx.abs() / 1.2).min(1.0);
    let cyc = ticks(e, 8.0) * TAU * 0.6;
    let nod = if bar > 0.0 { (1.0 - part) * 1.6 } else { 0.0 };
    let (lean, hip): (f32, P) = if hurt {
        (-0.15, (-1.0, 12.0))
    } else {
        (0.62, (-2.0, 14.0 - nod))
    };
    let up = |d: f32| (hip.0 + lean.sin() * d, hip.1 + lean.cos() * d);
    let hot = mix([255, 170, 80], [255, 248, 220], bar);

    for (s, ramp) in [(-1.0, OXBLOOD), (1.0, TAR)] {
        let l = Limb {
            from: add(hip, (s * 2.0, 0.0)),
            thigh: 0.15 + (cyc + s).sin() * 0.45 * stride,
            knee: 0.45,
            len: (6.8, 7.0),
            fat: (3.4, 2.6, 2.1),
            foot: 3.4,
        };
        leg(c, &l, ramp);
    }
    // Habit, all hump.
    let back = up(12.0);
    c.poly(
        &[
            add(back, (9.0, 1.0)),
            add(back, (2.0, 9.0)),
            add(back, (-8.0, 7.0)),
            add(back, (-14.0, -4.0)),
            add(hip, (-11.0, -8.0)),
            add(hip, (-4.0, -5.5)),
            add(hip, (3.0, -9.0)),
            add(hip, (8.0, -4.0)),
        ],
        |x, y| {
            let v = 0.52 - (x - hip.0) * 0.03 + (y - hip.1) * 0.012 + (x * 0.8).sin() * 0.14;
            (OXBLOOD.at(v), SOLID)
        },
    );
    c.line(
        add(hip, (-9.0, 1.0)),
        add(hip, (7.0, 2.0)),
        BRASS.0[2],
        SOLID,
    );
    let head = add(back, (10.0, 1.5));
    c.limb(add(back, (4.0, 3.0)), head, 4.6, 5.0, OXBLOOD);
    let face = add(head, (2.4, -1.0));
    c.limb(face, face, 3.2, 3.2, BONE);
    for x in [0.0, 2.4] {
        let p = add(face, (x, 0.4));
        c.glow_limb(p, p, 0.8, 0.8, hot);
    }

    // The yoke, and its two bells: one, the other, one again, then both.
    let yoke = add(back, (0.0, 13.0));
    c.limb(add(back, (-1.0, 5.0)), yoke, 2.0, 1.6, POLE);
    c.limb(
        add(yoke, (-22.0, -1.0)),
        add(yoke, (22.0, 1.0)),
        1.7,
        1.7,
        POLE,
    );
    for (i, x) in [-19.0f32, 19.0].into_iter().enumerate() {
        let rung = bar > 0.0 && (beat as usize % 2 == i || beat >= 3.0);
        let swing = if rung {
            (part * 11.0).sin() * 0.50 * (1.0 - part * 0.7)
        } else {
            0.05 * (cyc + i as f32).sin()
        };
        let at = add(yoke, (x, -1.5 + x * 0.05));
        let out = |a: f32, l: f32| hang(at, swing + a, l);
        let bell = [
            out(-0.60, 4.0),
            out(0.60, 4.0),
            out(0.36, 13.0),
            out(0.46, 18.0),
            out(-0.46, 18.0),
            out(-0.36, 13.0),
        ];
        c.ink_capsule(out(0.0, 5.0), out(0.0, 14.0), 6.0, 9.0, INK);
        c.poly(&bell, |px, py| {
            let v = 0.55 - (px - at.0) * 0.05 + (py - at.1) * 0.012;
            (COPPER.at(v + if rung { 0.2 } else { 0.0 }), SOLID)
        });
        c.line(out(-0.42, 15.0), out(0.42, 15.0), COPPER.0[3], SOLID);
        let clapper = out(-swing * 0.4, 18.5);
        let r = if rung { 2.4 } else { 1.4 };
        c.glow_limb(clapper, clapper, r, r, if rung { hot } else { BRASS.0[1] });
    }
    // Four lamps along the yoke count the bar in.
    for i in 0..4 {
        let p = add(yoke, (-9.0 + i as f32 * 6.0, 3.6));
        c.limb(p, p, 1.7, 1.7, IRON);
        if bar > 0.0 && i as f32 <= beat {
            let r = if i == 3 { 2.0 } else { 1.3 };
            c.glow_limb(p, p, r, r, hot);
        }
    }
    // Both hands up on the ropes.
    for x in [-8.0, 9.0] {
        let hand = add(yoke, (x, -2.0));
        c.limb_inked(add(back, (x * 0.3, 2.0)), hand, 2.4, 1.7, OXBLOOD, INK);
        c.limb(hand, hand, 1.7, 1.7, BONE);
    }
}

/// Only once it has been seen through; until then it is drawn as an ember.
pub(super) fn false_ember(c: &mut Canvas, e: &Enemy) {
    let charge = e.charge();
    let striking = e.mood == Mood::Strike;
    let tired = matches!(e.mood, Mood::Recover | Mood::Stagger);
    let snap = ticks(e, 14.0);
    let gape = if striking {
        0.15
    } else if tired {
        0.25
    } else {
        0.18 + 0.75 * charge + 0.05 * (snap * 9.0).sin()
    };
    let hinge = (-7.0, 10.0);
    let hot = heat(charge, striking);
    // What it swallowed, still burning.
    let core = (-1.0, 10.0);
    let r = 3.0 + 1.4 * charge;
    c.glow_limb(core, add(core, (5.0, 1.0)), r, 1.2 + charge, [255, 150, 52]);
    c.glow_limb(core, core, r * 0.5, r * 0.5, [255, 232, 176]);
    for (s, len) in [(1.0f32, 17.0f32), (-1.0, 15.0)] {
        // Angle of each jaw above or below straight ahead.
        let a = PI * 0.5 + s * gape;
        let tip = hang(hinge, a, len);
        let n = (0.0, s);
        let out = |t: f32, h: f32| {
            let p = lerp_p(hinge, tip, t);
            (p.0, p.1 + n.1 * h)
        };
        c.poly(
            &[
                out(0.0, -1.0),
                out(0.15, 5.0),
                out(0.55, 7.0),
                out(0.9, 4.0),
                out(1.05, 0.0),
            ],
            |x, y| {
                let v = 0.52 - x * 0.02 + (y - hinge.1) * 0.03;
                (BRASS.at(v), SOLID)
            },
        );
        c.line(out(0.12, 4.0), out(0.9, 3.0), BRASS.0[0], SOLID);
        for k in 0..5 {
            let t = 0.30 + k as f32 * 0.16;
            c.poly(
                &[out(t - 0.07, 0.5), out(t + 0.07, 0.5), out(t, -3.4)],
                |_, _| (BONE.0[3], SOLID),
            );
        }
        if s > 0.0 {
            for t in [0.42, 0.62] {
                let p = out(t, 4.4);
                c.glow_limb(p, p, 1.2, 1.2, hot);
            }
        }
    }
    gear(c, hinge, 3.4, 8, snap * 4.0, IRON);
}

#[cfg(test)]
pub(super) const ALL: [EnemyKind; 8] = [
    EnemyKind::Sootcloak,
    EnemyKind::Votary,
    EnemyKind::Binder,
    EnemyKind::Imp,
    EnemyKind::HollowWalker,
    EnemyKind::Archer,
    EnemyKind::Carillonneur,
    EnemyKind::FalseEmber,
];
