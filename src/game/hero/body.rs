//! The hunter's skeleton: what a rotoscoper would trace from one frame of
//! film, and the curves that carry one drawing into the next.
//!
//! Units are sprite pixels, y up from the floor, x forward. Angles hang like
//! [`hang`]: 0 is straight down and positive swings forward.

use crate::engine::pixel::{P, add, hang};
use std::f32::consts::TAU;

/// Bone lengths. They are the same in every pose.
pub const THIGH: f32 = 9.6;
pub const SHIN: f32 = 8.6;
pub const UPPER: f32 = 7.0;
pub const FORE: f32 = 6.5;
/// Small of the back, then ribs up to the neck.
pub const LOIN: f32 = 6.0;
pub const RIBS: f32 = 7.5;
/// From the ankle to the ball of the foot, with the sole flat, and how high
/// the middle of the ball then is.
pub const FOOT: P = (3.9, -0.4);
const SOLE: f32 = 1.7;
/// From the hand to the guard of the sword.
pub const GUARD: f32 = 2.4;

/// Where the ball of the foot is (0 high is standing on it), and how far the
/// heel is lifted round it.
pub type Foot = (f32, f32, f32);

/// One drawing of the body.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Body {
    /// Pelvis.
    pub hip: P,
    /// Lean of the lower back, and how much further the ribs bend.
    pub spine: P,
    /// How far the sword side is turned forward: hips, then shoulders.
    pub twist: P,
    /// Positive looks down.
    pub head: f32,
    pub near: Foot,
    pub far: Foot,
    /// Upper arm, bend of the elbow, and the blade itself.
    pub sword: (f32, f32, f32),
    /// Upper arm and elbow of the relic hand.
    pub off: P,
}

/// Every number in a [`Body`], in order.
pub const PARTS: usize = 18;
pub type Row = [f32; PARTS];

impl Body {
    pub const fn row(self) -> Row {
        let (h, s, t) = (self.hip, self.spine, self.twist);
        let (n, f, a, o) = (self.near, self.far, self.sword, self.off);
        [
            h.0, h.1, s.0, s.1, t.0, t.1, self.head, n.0, n.1, n.2, f.0, f.1, f.2, a.0, a.1, a.2,
            o.0, o.1,
        ]
    }

    pub fn from_row(r: Row) -> Self {
        Self {
            hip: (r[0], r[1]),
            spine: (r[2], r[3]),
            twist: (r[4], r[5]),
            head: r[6],
            near: (r[7], r[8], r[9]),
            far: (r[10], r[11], r[12]),
            sword: (r[13], r[14], r[15]),
            off: (r[16], r[17]),
        }
    }

    /// Combine two drawings number by number.
    pub fn zip(self, o: Self, f: impl Fn(f32, f32) -> f32) -> Self {
        let (a, b) = (self.row(), o.row());
        Self::from_row(std::array::from_fn(|i| f(a[i], b[i])))
    }

    pub fn mix(self, o: Self, t: f32) -> Self {
        self.zip(o, |a, b| a + (b - a) * t)
    }

    /// The same pose, with the arms and blade counted from whichever whole turn
    /// brings them nearest to those of `o`: the short way there.
    pub fn wound_to(mut self, o: &Self) -> Self {
        self.sword.0 = unwind(self.sword.0, o.sword.0);
        self.sword.2 = unwind(self.sword.2, o.sword.2);
        self.off.0 = unwind(self.off.0, o.off.0);
        self
    }

    /// What it takes to get from `o` to this.
    pub fn less(self, o: Self) -> Self {
        self.wound_to(&o).zip(o, |a, b| a - b)
    }

    /// The same figure after turning on the spot to face the other way. The
    /// feet stay where they are, so the leading one becomes the trailing one.
    pub fn about_face(self) -> Self {
        let pivot = |f: Foot| (2.0 * FOOT.0 - f.0, f.1, f.2);
        Self {
            hip: (-self.hip.0, self.hip.1),
            spine: (-self.spine.0, -self.spine.1),
            twist: (self.twist.0, -self.twist.1),
            head: self.head,
            near: pivot(self.far),
            far: pivot(self.near),
            sword: (-self.sword.0, -self.sword.1, -self.sword.2),
            off: (-self.off.0, -self.off.1),
        }
    }

    /// A point `d` pixels up the spine, and `out` pixels toward the chest.
    pub fn torso(&self, d: f32, out: f32) -> P {
        let (a, b) = (self.spine.0, self.spine.0 + self.spine.1);
        let (low, high) = (d.min(LOIN), (d - LOIN).max(0.0));
        let here = if d > LOIN { b } else { a };
        (
            self.hip.0 + a.sin() * low + b.sin() * high + here.cos() * out,
            self.hip.1 + a.cos() * low + b.cos() * high - here.sin() * out,
        )
    }

    pub fn joints(&self) -> Joints {
        let shoulder = |out: f32, up: f32, upper: f32| {
            // The whole shoulder rises as the arm goes up.
            let shrug = 2.4 * (0.5 - 0.5 * upper.cos()).powi(2);
            add(self.torso(LOIN + RIBS - 2.6, out), (0.0, up + shrug))
        };
        let arm = |from: P, upper: f32, bend: f32| {
            let elbow = hang(from, upper, UPPER);
            [from, elbow, hang(elbow, upper + bend, FORE)]
        };
        let (s, o) = (self.sword, self.off);
        let (pelvis, chest) = (1.8 * self.twist.0, 2.3 * self.twist.1);
        Joints {
            near: leg(add(self.hip, (0.9 + pelvis, 0.0)), self.near),
            far: leg(add(self.hip, (-1.1 - pelvis, 0.0)), self.far),
            sword: arm(shoulder(0.4 + chest, -0.4, s.0), s.0, s.1),
            off: arm(shoulder(-chest, 0.0, o.0), o.0, o.1),
        }
    }
}

/// Where everything ends up.
#[derive(Debug, Clone, Copy)]
pub struct Joints {
    /// Hip, knee, ankle and ball of the foot.
    pub near: [P; 4],
    pub far: [P; 4],
    /// Shoulder, elbow and hand.
    pub sword: [P; 3],
    pub off: [P; 3],
}

/// Rotate clockwise, as a heel comes up.
fn turn(v: P, a: f32) -> P {
    let (s, c) = a.sin_cos();
    (v.0 * c + v.1 * s, v.1 * c - v.0 * s)
}

/// Angle at the root of a two-bone limb whose ends are `d` apart.
fn corner(a: f32, b: f32, d: f32) -> f32 {
    let c = (a * a + d * d - b * b) / (2.0 * a * d);
    c.clamp(-1.0, 1.0).acos()
}

/// Bend a leg so that the ball of its foot is where it was asked to be.
fn leg(hip: P, f: Foot) -> [P; 4] {
    let ball = (f.0, f.1 + SOLE);
    let ankle = add(ball, turn((-FOOT.0, -FOOT.1), f.2));
    let (dx, dy) = (ankle.0 - hip.0, ankle.1 - hip.1);
    // Slow down near full stretch, where a knee would snap straight.
    let full = THIGH + SHIN;
    let soft = 0.05 * full;
    let d = (dx * dx + dy * dy).sqrt().max(4.0);
    let over = (d - full + soft).max(0.0);
    let d = d.min(full - soft) + soft * (1.0 - (-over / soft).exp());
    let dir = dx.atan2(-dy);
    let knee = hang(hip, dir + corner(THIGH, SHIN, d), THIGH);
    let ankle = hang(hip, dir, d);
    [hip, knee, ankle, add(ankle, turn(FOOT, f.2))]
}

/// The foot that a thigh and knee bent like this would end in.
pub fn foot_of(hip: P, thigh: f32, knee: f32, pitch: f32) -> Foot {
    let ankle = hang(hang(hip, thigh, THIGH), thigh - knee, SHIN);
    let ball = add(ankle, turn(FOOT, pitch));
    (ball.0, ball.1 - SOLE, pitch)
}

/// Upper arm and elbow that put the hand on `to`, or as near as it will go.
pub fn arm_to(shoulder: P, to: P) -> P {
    let (dx, dy) = (to.0 - shoulder.0, to.1 - shoulder.1);
    let d = (dx * dx + dy * dy).sqrt().clamp(3.0, UPPER + FORE - 0.02);
    let root = corner(UPPER, FORE, d);
    (dx.atan2(-dy) - root, root + corner(FORE, UPPER, d))
}

/// `a` turned by whole circles until it is as near as possible to `to`.
pub fn unwind(a: f32, to: f32) -> f32 {
    a + ((to - a) / TAU).round() * TAU
}

type Keys<const N: usize> = [(f32, [f32; N])];

/// A curve through four neighbouring drawings, somewhere between the middle
/// two. It eases into every turning point and never overshoots, so a foot that
/// is keyed to stay put does stay put.
fn curve<const N: usize>(k: [(f32, [f32; N]); 4], at: f32) -> [f32; N] {
    let [before, h, after] = [k[1].0 - k[0].0, k[2].0 - k[1].0, k[3].0 - k[2].0];
    if h <= 0.0 {
        return k[2].1;
    }
    let u = ((at - k[1].0) / h).clamp(0.0, 1.0);
    let (u2, u3) = (u * u, u * u * u);
    let tangent = |ha: f32, a: f32, hb: f32, b: f32| {
        if a * b <= 0.0 {
            return 0.0;
        }
        let (wa, wb) = (2.0 * hb + ha, hb + 2.0 * ha);
        (wa + wb) / (wa / a + wb / b)
    };
    std::array::from_fn(|i| {
        let v = [k[0].1[i], k[1].1[i], k[2].1[i], k[3].1[i]];
        let d = (v[2] - v[1]) / h;
        // Straight off the mark at the start, and at rest by the end.
        let m1 = if before > 0.0 {
            tangent(before, (v[1] - v[0]) / before, h, d)
        } else {
            d
        };
        let m2 = if after > 0.0 {
            tangent(h, d, after, (v[3] - v[2]) / after)
        } else {
            0.0
        };
        v[1] * (2.0 * u3 - 3.0 * u2 + 1.0)
            + m1 * h * (u3 - 2.0 * u2 + u)
            + v[2] * (3.0 * u2 - 2.0 * u3)
            + m2 * h * (u3 - u2)
    })
}

/// Play a strip of drawings once. Given `from`, it sets off at time 0 from
/// whatever that is.
pub fn play<const N: usize>(from: Option<[f32; N]>, keys: &Keys<N>, at: f32) -> [f32; N] {
    let lead = from.is_some() as usize;
    let last = keys.len() + lead - 1;
    let key = |i: usize| match from {
        Some(b) if i == 0 => (0.0, b),
        _ => keys[i.min(last) - lead],
    };
    let i = (1..last).find(|i| key(*i).0 > at).unwrap_or(last.max(1)) - 1;
    curve([key(i.max(1) - 1), key(i), key(i + 1), key(i + 2)], at)
}

/// Play a strip that joins up with itself at every whole number. Its first
/// drawing is at 0.
pub fn cycle<const N: usize>(keys: &Keys<N>, phase: f32) -> [f32; N] {
    let n = keys.len() as i32;
    let at = phase.rem_euclid(1.0);
    let key = |i: i32| {
        let (t, v) = keys[i.rem_euclid(n) as usize];
        (t + i.div_euclid(n) as f32, v)
    };
    let i = (1..n).find(|i| key(*i).0 > at).unwrap_or(n) - 1;
    curve([key(i - 1), key(i), key(i + 1), key(i + 2)], at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_pass_through_their_keys_and_never_overshoot() {
        let keys = [(0.0, [0.0]), (0.2, [4.0]), (0.5, [4.0]), (1.0, [1.0])];
        for (t, v) in keys {
            assert!((play(None, &keys, t)[0] - v[0]).abs() < 1e-4);
        }
        for i in 0..=100 {
            let t = i as f32 / 100.0;
            let v = play(None, &keys, t)[0];
            assert!((-1e-4..=4.0001).contains(&v));
            if (0.2..=0.5).contains(&t) {
                assert!((v - 4.0).abs() < 1e-4, "a hold must hold");
            }
        }
        assert_eq!(play(None, &keys, 9.0), [1.0]);
        assert_eq!(play(Some([7.0]), &keys[1..], 0.0), [7.0]);
    }

    #[test]
    fn cycles_have_no_seam() {
        let keys = [(0.0, [0.0]), (0.3, [3.0]), (0.7, [-2.0])];
        let (a, b) = (cycle(&keys, 0.9999), cycle(&keys, 1.0001));
        assert!((a[0] - b[0]).abs() < 0.01);
        let (a, b) = (cycle(&keys, 2.4), cycle(&keys, 0.4));
        assert!((a[0] - b[0]).abs() < 1e-4);
    }

    #[test]
    fn hands_and_feet_reach_what_they_are_asked_to() {
        let hip = (0.0, 18.0);
        let ball = leg(hip, (6.0, 0.0, 0.3))[3];
        assert!((ball.0 - 6.0).abs() < 0.3 && (ball.1 - SOLE).abs() < 0.3);
        let (upper, bend) = arm_to((0.0, 30.0), (8.0, 27.0));
        let hand = hang(hang((0.0, 30.0), upper, UPPER), upper + bend, FORE);
        assert!((hand.0 - 8.0).abs() < 1e-3 && (hand.1 - 27.0).abs() < 1e-3);
        assert!(bend > 0.0, "elbows only bend one way");
    }

    #[test]
    fn turning_round_twice_changes_nothing() {
        let b = Body {
            hip: (2.0, 18.0),
            near: (8.0, 0.0, 0.2),
            far: (-3.0, 1.0, 0.4),
            twist: (0.3, -0.4),
            ..Default::default()
        };
        let back = b.about_face().about_face();
        let far = b
            .row()
            .iter()
            .zip(back.row())
            .any(|(a, b)| (a - b).abs() > 1e-5);
        assert!(!far);
    }
}
