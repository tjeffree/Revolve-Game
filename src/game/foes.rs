//! Pixel-art enemies, painted with the same tools and light as the hunter.
//!
//! Every windup shows twice: the pose coils back, and the eye or muzzle burns
//! from amber to white.

use crate::engine::pixel::{Canvas, GLOW, P, Ramp, Rgb8, SOLID, add, hang, lerp_p};
use crate::game::enemies::{Enemy, Mood};
use crate::game::stage::EnemyKind;
use std::f32::consts::{PI, TAU};

mod classes;
pub use classes::HEX;

pub const CANVAS: (usize, usize) = (136, 112);
pub const ORIGIN: (i32, i32) = (68, 86);

const INK: Rgb8 = [10, 8, 14];
const IRON: Ramp = Ramp(&[
    [24, 26, 36],
    [44, 48, 64],
    [74, 80, 102],
    [118, 126, 150],
    [176, 184, 204],
]);
const IRON_FAR: Ramp = Ramp(&[[16, 17, 25], [30, 32, 44], [48, 52, 68]]);
const BRASS: Ramp = Ramp(&[[74, 42, 20], [134, 84, 34], [198, 140, 58], [248, 208, 118]]);
const BRASS_FAR: Ramp = Ramp(&[[50, 28, 16], [90, 56, 26], [132, 90, 40]]);
const STONE: Ramp = Ramp(&[[36, 36, 46], [62, 62, 76], [94, 94, 110], [138, 138, 154]]);
const CLOTH: Ramp = Ramp(&[[40, 14, 24], [72, 22, 34], [108, 34, 42]]);
const HIDE: Ramp = Ramp(&[[36, 22, 34], [62, 36, 48], [94, 54, 62]]);
const POLE: Ramp = Ramp(&[[34, 22, 20], [66, 44, 34], [104, 72, 50]]);

/// Eye and muzzle colour: calm amber, then white-hot as an attack charges.
fn heat(charge: f32, striking: bool) -> Rgb8 {
    if striking {
        return [255, 240, 214];
    }
    let t = charge.clamp(0.0, 1.0);
    let mix = |a: f32, b: f32| (a + (b - a) * t) as u8;
    // Pulse faster as the strike nears.
    [255, mix(150.0, 236.0), mix(52.0, 200.0)]
}

fn gear(c: &mut Canvas, at: P, r: f32, teeth: u32, spin: f32, ramp: Ramp) {
    c.limb(at, at, r, r, ramp);
    for i in 0..teeth {
        let t = hang(at, spin + TAU * i as f32 / teeth as f32, r + 0.7);
        c.limb(t, t, 1.1, 1.1, ramp);
    }
    c.limb(at, at, r * 0.45, r * 0.45, Ramp(&[INK]));
}

pub fn draw(c: &mut Canvas, e: &Enemy) {
    match e.kind {
        EnemyKind::Halberdier => halberdier(c, e),
        EnemyKind::Gargoyle => gargoyle(c, e),
        EnemyKind::Turret => turret(c, e),
        EnemyKind::Sootcloak => classes::sootcloak(c, e),
        EnemyKind::Votary => classes::votary(c, e),
        EnemyKind::Binder => classes::binder(c, e),
        EnemyKind::Imp => classes::imp(c, e),
        EnemyKind::HollowWalker => classes::walker(c, e),
        EnemyKind::Archer => classes::archer(c, e),
        EnemyKind::Carillonneur => classes::carillonneur(c, e),
        EnemyKind::FalseEmber => classes::false_ember(c, e),
    }
    c.finish(INK, 0.24);
    health(c, e);
}

/// A bar over the head, only once wounded.
fn health(c: &mut Canvas, e: &Enemy) {
    if e.hp >= e.max_hp {
        return;
    }
    let y = match e.kind {
        EnemyKind::Halberdier => 60,
        EnemyKind::Gargoyle => 44,
        EnemyKind::Turret => 50,
        EnemyKind::Sootcloak => 52,
        EnemyKind::Votary => 74,
        EnemyKind::Binder => 70,
        EnemyKind::Imp => 34,
        EnemyKind::HollowWalker => 68,
        EnemyKind::Archer => 60,
        EnemyKind::Carillonneur => 48,
        EnemyKind::FalseEmber => 32,
    };
    let w = 22;
    let full = ((e.hp / e.max_hp).clamp(0.0, 1.0) * w as f32).ceil() as i32;
    for x in -1..=w {
        for k in -1..=2 {
            let edge = x < 0 || x == w || k < 0 || k == 2;
            let (rgb, a) = if edge {
                (INK, SOLID)
            } else if x < full {
                ([255, 120, 44], GLOW)
            } else {
                ([54, 24, 24], SOLID)
            };
            c.put(x - w / 2, y + k, rgb, a);
        }
    }
}

fn halberdier(c: &mut Canvas, e: &Enemy) {
    let charge = e.charge();
    let striking = e.mood == Mood::Strike;
    let eye = heat(charge, striking);
    // Clockwork moves in ticks.
    let tick = (e.clock * 8.0).floor() / 8.0;
    let stride = (e.body.vx.abs() / 3.0).min(1.0);
    let cyc = tick * TAU * (0.7 + stride * 0.5);
    let walking = e.mood == Mood::Idle && stride > 0.1;

    // Weight shifts back on the windup and hurls forward on the lunge.
    let (lean, shift, hip_y) = match e.mood {
        Mood::Idle => (
            0.06,
            0.0,
            19.0 + if walking {
                (cyc * 2.0).sin().round()
            } else {
                0.0
            },
        ),
        Mood::Windup => (-0.24 * charge.min(0.6) / 0.6, -3.0 * charge, 17.5),
        Mood::Strike => (0.62, 5.0, 16.0),
        Mood::Recover => (0.42, 3.0, 16.0),
        Mood::Stagger => (-0.38, -2.0, 18.0),
    };
    let hip = (shift, hip_y);
    let up = |d: f32| (hip.0 + lean.sin() * d, hip.1 + lean.cos() * d);

    let (far, near) = match e.mood {
        Mood::Idle if walking => (
            (-(cyc.sin()) * 0.50, 0.25 + (-cyc.cos()).max(0.0) * 0.6),
            (cyc.sin() * 0.50, 0.25 + cyc.cos().max(0.0) * 0.6),
        ),
        Mood::Strike => ((-0.85, 0.15), (0.95, 0.75)),
        Mood::Windup => ((-0.42, 0.30), (0.52, 0.55)),
        Mood::Recover => ((-0.60, 0.30), (0.80, 0.80)),
        _ => ((-0.22, 0.10), (0.26, 0.20)),
    };
    let leg = |c: &mut Canvas, x: f32, (th, kn): (f32, f32), ramp: Ramp, trim: Ramp| {
        let h = add(hip, (x, 0.0));
        let k = hang(h, th, 9.0);
        let a = hang(k, th - kn, 8.0);
        c.limb(h, k, 4.4, 3.6, ramp);
        c.limb(a, add(a, (4.6, -0.4)), 2.4, 1.7, ramp);
        c.limb(k, a, 3.6, 3.0, ramp);
        c.limb(k, k, 2.6, 2.6, trim);
    };

    // Winding key, turning on its back.
    let back = add(up(15.0), (-9.5, 0.0));
    let turn = (tick * 2.6).cos();
    c.limb(add(back, (4.0, 0.0)), back, 1.2, 1.2, BRASS_FAR);
    for s in [-1.0, 1.0] {
        let lobe = add(back, (-1.5, s * 4.2 * turn));
        c.limb(back, lobe, 1.3, 2.6, BRASS);
    }

    leg(c, -2.2, far, IRON_FAR, BRASS_FAR);

    // Shield: raised on guard, swung behind when attacking.
    let guard = e.mood == Mood::Idle;
    let shield = |c: &mut Canvas, x: f32, y: f32, tilt: f32| {
        let p = |dx: f32, dy: f32| (x + dx + dy * tilt, y + dy);
        let outer = [
            p(-5.0, 13.0),
            p(5.5, 13.0),
            p(6.5, 2.0),
            p(1.0, -15.0),
            p(-5.5, 1.0),
        ];
        c.poly(&outer, |px, py| {
            (IRON.at(0.60 - (px - x) * 0.045 + (py - y) * 0.012), SOLID)
        });
        let inner = [
            p(-3.2, 11.0),
            p(3.6, 11.0),
            p(4.4, 2.0),
            p(0.8, -10.5),
            p(-3.6, 1.0),
        ];
        c.poly(&inner, |px, py| {
            (CLOTH.at(0.62 - (px - x) * 0.06 + (py - y) * 0.01), SOLID)
        });
        c.line(p(0.4, 10.0), p(0.4, -9.0), BRASS.0[2], SOLID);
        c.line(p(-3.0, 4.0), p(3.6, 4.0), BRASS.0[2], SOLID);
        c.limb(p(0.4, 4.0), p(0.4, 4.0), 1.7, 1.7, BRASS);
    };
    if !guard {
        shield(c, hip.0 - 9.0, 24.0, 0.25);
    }

    leg(c, 2.0, near, IRON, BRASS);

    // Cuirass around an exposed movement.
    let chest = up(14.0);
    c.limb(add(hip, (0.0, 1.0)), chest, 6.2, 9.0, IRON);
    c.line(up(1.5), add(up(1.5), (6.0, 0.0)), BRASS.0[2], SOLID);
    let tab = add(hip, (2.0, 1.0));
    c.poly(
        &[
            add(tab, (-3.0, 0.0)),
            add(tab, (4.0, 0.0)),
            add(tab, (3.0, -11.0)),
            add(tab, (-2.0, -9.5)),
        ],
        |x, _| (CLOTH.at(0.6 - (x - tab.0) * 0.08), SOLID),
    );
    let heart = add(up(11.0), (2.6, 0.0));
    gear(c, heart, 3.6, 8, tick * 3.0, BRASS);
    c.glow_limb(heart, heart, 1.5 + charge, 1.5 + charge, eye);

    // Great helm with a burning slit and a ragged plume.
    let neck = up(22.0);
    let crown = add(neck, (lean * 5.0 + 1.0, 9.0));
    for i in 0..4 {
        let sway = (tick * 3.0 + i as f32).sin() * 0.8;
        let a = add(
            crown,
            (-1.0 - i as f32 * 2.0, 3.5 - i as f32 * 0.6 + sway * 0.4),
        );
        c.limb(crown, a, 1.6, 1.3, CLOTH);
    }
    c.limb(neck, crown, 5.2, 4.8, IRON);
    c.line(
        add(crown, (1.0, 4.0)),
        add(neck, (1.8, -2.0)),
        BRASS.0[2],
        SOLID,
    );
    let slit = lerp_p(neck, crown, 0.52);
    for k in 0..6 {
        c.put((slit.0 + k as f32 - 0.5) as i32, slit.1 as i32, eye, GLOW);
        if charge > 0.6 || striking {
            c.put(
                (slit.0 + k as f32 - 0.5) as i32,
                slit.1 as i32 + 1,
                eye,
                GLOW,
            );
        }
    }

    // Halberd: butt, blade direction from straight down, and grip point.
    let shoulder = add(up(18.0), (-1.0, 0.0));
    let (grip, dir) = match e.mood {
        Mood::Idle => (add(shoulder, (5.0, -9.0)), PI - 0.10),
        Mood::Windup => {
            let k = (charge * 1.6).min(1.0);
            (
                add(shoulder, (5.0 - 11.0 * k, -9.0 + 5.0 * k)),
                PI - 0.10 - (PI * 0.5 - 0.16) * k,
            )
        }
        Mood::Strike => (add(shoulder, (13.0, -4.0)), PI * 0.5 + 0.02),
        Mood::Recover => {
            let k = (e.timer * 2.4).min(1.0);
            (
                add(shoulder, (12.0 - 4.0 * k, -5.0 - 3.0 * k)),
                PI * 0.5 - 0.62 * k,
            )
        }
        Mood::Stagger => (add(shoulder, (-3.0, -4.0)), PI + 0.55),
    };
    let tip = hang(grip, dir, 27.0);
    let butt = hang(grip, dir + PI, 15.0);
    c.limb(butt, tip, 1.0, 1.0, POLE);
    let (d, n) = ((dir.sin(), -dir.cos()), (dir.cos(), dir.sin()));
    let at = |along: f32, off: f32| {
        (
            tip.0 + d.0 * along + n.0 * off,
            tip.1 + d.1 * along + n.1 * off,
        )
    };
    let steel = |x: f32, y: f32| {
        let v = 0.55 + ((x - tip.0) * -0.03 + (y - tip.1) * 0.05);
        (IRON.at(v + 0.2), SOLID)
    };
    c.poly(
        &[
            at(-5.0, 1.0),
            at(-7.0, -7.5),
            at(-1.0, -9.0),
            at(4.0, -6.5),
            at(1.0, 1.0),
        ],
        steel,
    );
    c.poly(&[at(-3.0, 0.0), at(-1.5, 5.5), at(0.5, 0.0)], steel);
    c.poly(&[at(0.0, -1.6), at(11.0, 0.0), at(0.0, 1.6)], steel);
    if striking || charge > 0.35 {
        c.line(at(-6.5, -7.8), at(3.5, -7.0), eye, GLOW);
        c.line(at(1.0, 0.0), at(10.0, 0.0), eye, GLOW);
    }
    if striking {
        // Speed lines along the thrust.
        for (off, len) in [(-5.0, 22.0), (3.0, 16.0), (-10.0, 12.0)] {
            c.line(at(-12.0, off), at(-12.0 - len, off), [255, 176, 92], GLOW);
        }
    }

    // Near arm and pauldron over everything but the raised shield.
    let elbow = add(lerp_p(shoulder, grip, 0.5), (-1.5, -2.5));
    c.limb_inked(shoulder, elbow, 3.4, 3.0, IRON, INK);
    c.limb_inked(elbow, grip, 3.0, 2.5, IRON, INK);
    c.ink_capsule(shoulder, shoulder, 6.6, 6.6, INK);
    c.limb(shoulder, shoulder, 5.6, 5.6, IRON);
    c.line(
        add(shoulder, (-4.8, -3.0)),
        add(shoulder, (4.8, -3.0)),
        BRASS.0[2],
        SOLID,
    );
    c.limb(
        add(shoulder, (0.0, 1.5)),
        add(shoulder, (-1.0, 8.0)),
        1.6,
        0.4,
        BRASS,
    );
    if guard {
        shield(c, hip.0 + 13.0, 20.0, 0.04);
    }
}

fn gargoyle(c: &mut Canvas, e: &Enemy) {
    let charge = e.charge();
    let hot = heat(charge, false);
    let hurt = e.mood == Mood::Stagger;
    let beat = (e.clock * if hurt { 3.0 } else { 8.5 }).sin();
    let body = (0.0, 14.0 + beat * -1.2);
    let head = add(body, (6.5, 7.5));

    let wing = |c: &mut Canvas, x: f32, ramp: Ramp, bone: Ramp, lag: f32| {
        let f = (e.clock * 8.5 - lag).sin() * if hurt { 0.3 } else { 1.0 };
        let root = add(body, (x, 5.0));
        let wrist = add(root, (-9.0, 11.0 + f * 6.0));
        let tips = [
            add(wrist, (-9.0, 3.0 + f * 8.0)),
            add(wrist, (-14.0, -5.0 + f * 5.0)),
            add(wrist, (-10.0, -13.0 + f * 2.0)),
            add(root, (-5.0, -7.0)),
        ];
        let mut hull = vec![root, wrist];
        for (i, t) in tips.iter().enumerate() {
            hull.push(*t);
            // Scalloped membrane between the fingers.
            if let Some(n) = tips.get(i + 1) {
                let m = lerp_p(*t, *n, 0.5);
                hull.push(lerp_p(m, wrist, 0.30));
            }
        }
        c.poly(&hull, |px, py| {
            let v = 0.42 + ((px * 0.55 + py * 0.35).sin()) * 0.16 + (py - root.1) * 0.012;
            (ramp.at(v), SOLID)
        });
        c.limb(root, wrist, 1.8, 1.4, bone);
        for t in &tips[..3] {
            c.limb(wrist, *t, 1.2, 0.5, bone);
        }
        c.limb(wrist, add(wrist, (1.5, 3.5)), 1.1, 0.3, bone);
    };
    wing(c, 1.5, Ramp(&HIDE_FAR), BRASS_FAR, 0.35);

    // Tail with a barbed end.
    let t1 = add(body, (-8.0, -4.0));
    let t2 = add(t1, (-6.0, -3.0 + beat * 2.0));
    c.limb(body, t1, 3.0, 1.8, BRASS);
    c.limb(t1, t2, 1.7, 0.9, BRASS);
    c.poly(
        &[
            add(t2, (1.0, 2.5)),
            add(t2, (-5.0, 0.0)),
            add(t2, (1.0, -2.5)),
        ],
        |_, _| (IRON.0[3], SOLID),
    );

    // Dangling talons.
    for (x, l) in [(-1.5, 7.0), (3.0, 8.0)] {
        let k = add(body, (x, -6.0));
        let f = add(k, (1.5, -l * 0.6 - beat));
        c.limb(add(body, (x, -3.0)), k, 2.6, 2.0, BRASS_FAR);
        c.limb(k, f, 1.8, 1.2, IRON);
        for s in [-1.4, 0.6, 2.4] {
            c.line(f, add(f, (s, -3.0)), IRON.0[4], SOLID);
        }
    }

    // Riveted barrel body and furnace heart.
    c.limb(
        add(body, (-2.0, -2.0)),
        add(body, (3.0, 3.5)),
        6.0,
        6.8,
        BRASS,
    );
    for i in 0..4 {
        let r = add(body, (-5.0 + i as f32 * 3.2, 6.5 - (i as f32 - 1.5).abs()));
        c.put(r.0 as i32, r.1 as i32, BRASS.0[3], SOLID);
    }
    let core = add(body, (3.6, 0.0));
    c.limb(core, core, 3.8, 3.8, IRON_FAR);
    let r = 2.1 + charge * 1.6;
    c.glow_limb(core, core, r, r, hot);
    c.line(
        add(core, (-3.0, 0.0)),
        add(core, (3.0, 0.0)),
        IRON.0[1],
        SOLID,
    );

    wing(c, -2.0, HIDE, BRASS, 0.0);

    // Horned head; the maw opens as it charges.
    c.limb(add(body, (3.0, 4.0)), head, 3.4, 3.8, IRON);
    let jaw = charge * 3.0;
    c.limb(add(head, (1.0, 0.8)), add(head, (6.0, 0.6)), 2.8, 1.5, IRON);
    c.limb(
        add(head, (1.0, -2.2 - jaw)),
        add(head, (5.0, -2.4 - jaw)),
        1.7,
        1.0,
        IRON,
    );
    if charge > 0.05 {
        c.glow_limb(
            add(head, (3.0, -1.0)),
            add(head, (6.0, -1.0)),
            0.8 + jaw * 0.7,
            0.6 + jaw,
            hot,
        );
    }
    for (x, l) in [(-2.0, 7.5), (0.8, 6.5)] {
        let b = add(head, (x, 2.8));
        let m = add(b, (-3.0, l * 0.6));
        c.limb(b, m, 1.5, 1.1, STONE);
        c.limb(m, add(m, (0.8, l * 0.5)), 1.0, 0.3, STONE);
    }
    c.put(head.0 as i32 + 2, head.1 as i32 + 1, hot, GLOW);
    c.put(head.0 as i32 + 3, head.1 as i32 + 1, hot, GLOW);
}

const HIDE_FAR: [Rgb8; 2] = [[26, 16, 26], [44, 26, 36]];

fn turret(c: &mut Canvas, e: &Enemy) {
    let charge = e.charge();
    let striking = e.mood == Mood::Strike;
    let hot = heat(charge, striking);
    let centre = (0.0, 17.5);

    // Pointed tomb niche.
    let arch = [
        (-13.0, -2.0),
        (13.0, -2.0),
        (13.0, 26.0),
        (7.0, 36.0),
        (0.0, 42.0),
        (-7.0, 36.0),
        (-13.0, 26.0),
    ];
    let brick = |x: f32, y: f32| {
        let row = (y / 5.0).floor();
        let joint = (y.rem_euclid(5.0) < 1.0) || ((x + row * 3.5).rem_euclid(7.0) < 1.0);
        let v = 0.62 - x * 0.016 + y * 0.004 - if joint { 0.28 } else { 0.0 };
        (STONE.at(v), SOLID)
    };
    c.poly(&arch, brick);
    let niche = [
        (-8.5, 2.0),
        (8.5, 2.0),
        (8.5, 25.0),
        (0.0, 35.0),
        (-8.5, 25.0),
    ];
    c.poly(&niche, |x, y| {
        let v = 0.25 + (y - 10.0) * 0.012 - x * 0.02;
        (
            Ramp(&[[14, 13, 20], [24, 22, 32], [36, 33, 46]]).at(v),
            SOLID,
        )
    });
    for s in [-1.0, 1.0] {
        c.limb((s * 14.0, -2.0), (s * 14.0, 27.0), 2.6, 2.3, STONE);
        c.limb((s * 14.0, 28.0), (s * 14.0, 37.0), 2.0, 0.3, IRON);
    }
    c.limb((-15.0, -3.5), (15.0, -3.5), 2.2, 2.2, IRON);
    // Skull keystone with lit sockets.
    c.limb((0.0, 38.0), (0.0, 35.5), 4.2, 3.0, STONE);
    for x in [-2, 1] {
        c.put(x, 37, hot, GLOW);
        c.put(x, 38, hot, GLOW);
    }

    // Cannon on a brass trunnion.
    let kick = if striking { -1.0 } else { charge * -2.5 };
    let base = hang(centre, e.aim, kick);
    let breech = hang(base, e.aim + PI, 7.0);
    let muzzle = hang(base, e.aim, 17.0);
    c.limb_inked(breech, muzzle, 6.0, 4.0, IRON, INK);
    for t in [0.30, 0.55, 0.80] {
        let p = lerp_p(breech, muzzle, t);
        let w = 5.6 - t * 1.6;
        let n = (e.aim.cos() * w, e.aim.sin() * w);
        c.line(add(p, (-n.0, -n.1)), add(p, n), BRASS.0[2], SOLID);
    }
    c.limb(muzzle, muzzle, 4.8, 4.8, BRASS);
    c.limb(muzzle, muzzle, 3.0, 3.0, Ramp(&[INK]));
    if charge > 0.0 || striking {
        let r = if striking { 3.6 } else { 0.8 + charge * 2.4 };
        c.glow_limb(muzzle, muzzle, r, r, hot);
    }
    gear(c, centre, 4.2, 8, e.clock * 1.5 + e.aim, BRASS);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::enemies::Act;
    use crate::game::platforms::Course;
    use crate::game::stage::EnemySpawn;
    use crate::math::cylindrical::TowerProfile;

    fn gallery() -> Vec<Enemy> {
        let course = Course::new(vec![], vec![], vec![]);
        let profile = TowerProfile::new(vec![(0.0, 12.0)]);
        let mut out = vec![];
        let guards = [
            EnemyKind::Halberdier,
            EnemyKind::Gargoyle,
            EnemyKind::Turret,
        ];
        for kind in guards.into_iter().chain(classes::ALL) {
            let spawn = EnemySpawn {
                kind,
                theta: 1.0,
                y: 5.0,
                asleep: None,
            };
            let base = Enemy::spawn(&spawn, 0, &course, &profile);
            for (mood, timer, clock) in [
                (Mood::Idle, 0.0, 0.0),
                (Mood::Idle, 0.0, 0.2),
                (Mood::Idle, 0.0, 0.45),
                (Mood::Windup, 0.25, 0.6),
                (Mood::Windup, 0.60, 0.7),
                (Mood::Strike, 0.1, 0.8),
                (Mood::Recover, 0.4, 0.9),
                (Mood::Stagger, 0.1, 1.0),
            ] {
                let mut e = base.clone();
                (e.mood, e.timer, e.clock) = (mood, timer, clock);
                // Show off the trick each class is known for.
                e.craft.act = match kind {
                    EnemyKind::Sootcloak if timer == 0.25 => Act::Smoke,
                    EnemyKind::Sootcloak => Act::Cut,
                    EnemyKind::Votary if mood == Mood::Strike => Act::Litany,
                    EnemyKind::Votary if timer == 0.25 => Act::Judge,
                    EnemyKind::Binder if mood == Mood::Windup => Act::Bind,
                    _ => Act::Main,
                };
                if kind == EnemyKind::Votary && mood == Mood::Strike {
                    e.timer = 1.0;
                }
                if kind == EnemyKind::Imp && clock == 0.45 {
                    e.craft.loot = Some(0);
                }
                e.aim = 1.2 + clock;
                e.body.vx = if mood == Mood::Idle { 1.7 } else { 0.0 };
                if mood == Mood::Recover {
                    e.hp *= 0.45;
                }
                out.push(e);
            }
        }
        out
    }

    fn paint(e: &Enemy) -> Canvas {
        let mut c = Canvas::new(CANVAS.0, CANVAS.1, ORIGIN.0, ORIGIN.1);
        c.clear(false);
        draw(&mut c, e);
        c
    }

    #[test]
    fn enemies_fit_their_canvas_and_telegraph_visibly() {
        for e in gallery() {
            let c = paint(&e);
            let set = |x: usize, y: usize| c.px[y * c.w + x][3] > 0;
            assert!(
                !(0..c.w).any(|x| set(x, 0) || set(x, c.h - 1)),
                "{:?} clipped",
                e.kind
            );
            assert!(
                !(0..c.h).any(|y| set(0, y) || set(c.w - 1, y)),
                "{:?} {:?} clipped",
                e.kind,
                e.mood
            );
        }
        let glow = |c: &Canvas| c.px.iter().filter(|p| p[3] == GLOW).count();
        for row in gallery().chunks(8) {
            let calm = glow(&paint(&row[0]));
            let charged = glow(&paint(&row[4]));
            assert!(
                charged > calm + 3,
                "{:?} windup is not visible",
                row[0].kind
            );
        }
    }

    /// `REVOLVE_FOES=out.png cargo test foe_sheet -- --ignored`
    #[test]
    #[ignore = "writes a preview image"]
    fn foe_sheet() {
        let path = std::env::var("REVOLVE_FOES").expect("set REVOLVE_FOES to a file path");
        let all = gallery();
        let (cw, ch, cols, zoom) = (124, 100, 8, 2);
        let rows = all.len().div_ceil(cols);
        let (w, h) = (cw * cols * zoom, ch * rows * zoom);
        let mut img: Vec<u8> = [52, 54, 68, 255].repeat(w * h);
        for (i, e) in all.iter().enumerate() {
            let c = paint(e);
            for y in 0..ch * zoom {
                for x in 0..cw * zoom {
                    let s = c.px[(y / zoom + 8) * c.w + x / zoom + 6];
                    if s[3] > 0 {
                        let o = ((i / cols * ch * zoom + y) * w + i % cols * cw * zoom + x) * 4;
                        img[o..o + 3].copy_from_slice(&s[..3]);
                    }
                }
            }
        }
        crate::engine::renderer::save_png(std::path::Path::new(&path), w as u32, h as u32, &img)
            .unwrap();
    }
}
