//! The space everything is heard in: a tall stone stairwell.
//!
//! Sixteen delays feed each other through a mixing matrix, after a chain of
//! all-pass filters has smeared the sound going in. Too few delays, too short
//! or too steady, ring at pitches of their own and sound like a tin pipe; so
//! there are plenty, they add up to well over a second, and they drift.

use std::f32::consts::TAU;

/// Lengths in milliseconds, chosen to share no common beat.
const LINES: [f32; N] = [
    41.3, 47.9, 53.3, 59.9, 64.1, 70.7, 76.1, 82.7, 88.3, 94.9, 101.1, 107.3, 113.9, 120.1, 127.7,
    134.3,
];
const N: usize = 16;
const SMEAR: [f32; 5] = [3.1, 5.3, 8.9, 14.7, 23.9];
/// Seconds for the echo to fall by 60 dB.
const TAIL: f32 = 2.1;
/// Seconds each delay wanders either way.
const DRIFT: f32 = 0.0004;

struct Line {
    buf: Vec<f32>,
    pos: usize,
    delay: f32,
    keep: f32,
    damp: f32,
    phase: f32,
}

pub struct Hall {
    lines: [Line; N],
    smear: [(Vec<f32>, usize); 5],
    /// Low rumble is kept out of the echo, where it only turns to mud.
    low: f32,
    rate: f32,
}

impl Hall {
    pub fn new(rate: f32) -> Self {
        let line = |i: usize| {
            let delay = LINES[i] * 0.001 * rate;
            Line {
                buf: vec![0.0; (delay + DRIFT * rate) as usize + 4],
                pos: 0,
                delay,
                keep: 10f32.powf(-3.0 * LINES[i] * 0.001 / TAIL),
                damp: 0.0,
                phase: (i as f32 * 0.618).fract(),
            }
        };
        Self {
            lines: std::array::from_fn(line),
            smear: SMEAR.map(|ms| (vec![0.0; (ms * 0.001 * rate) as usize + 1], 0)),
            low: 0.0,
            rate,
        }
    }

    /// What the room answers, left and right.
    pub fn answer(&mut self, x: f32) -> (f32, f32) {
        self.low += (x - self.low) * (TAU * 170.0 / self.rate);
        let mut x = x - self.low;
        for (buf, pos) in &mut self.smear {
            let old = buf[*pos];
            let new = x + old * 0.62;
            buf[*pos] = new;
            x = old - new * 0.62;
            *pos = (*pos + 1) % buf.len();
        }
        let mut heard = [0.0f32; N];
        for (i, (l, h)) in self.lines.iter_mut().zip(&mut heard).enumerate() {
            l.phase = (l.phase + (0.17 + 0.043 * i as f32) / self.rate).fract();
            // A parabola is close enough to a sine for a slow drift.
            let p = l.phase * 2.0 - 1.0;
            let back = l.delay + DRIFT * self.rate * 4.0 * p * (1.0 - p.abs());
            let (whole, part) = (back as usize, back.fract());
            let n = l.buf.len();
            let a = l.buf[(l.pos + n - whole) % n];
            let b = l.buf[(l.pos + n - whole - 1) % n];
            // Stone and air take the brightness first.
            l.damp += (a + (b - a) * part - l.damp) * 0.42;
            *h = l.damp * l.keep;
        }
        let ear = |k: usize| heard.iter().skip(k).step_by(2).enumerate();
        let side = |k: usize| ear(k).map(|(i, h)| if i % 2 == 0 { *h } else { -*h });
        let out = (side(0).sum::<f32>() * 0.4, side(1).sum::<f32>() * 0.4);
        // Every delay hears every other: a Hadamard matrix, done in place.
        let mut gap = 1;
        while gap < N {
            for i in (0..N).filter(|i| i & gap == 0) {
                let (a, b) = (heard[i], heard[i + gap]);
                (heard[i], heard[i + gap]) = (a + b, a - b);
            }
            gap *= 2;
        }
        for (l, h) in self.lines.iter_mut().zip(heard) {
            l.buf[l.pos] = x + h * 0.25;
            l.pos = (l.pos + 1) % l.buf.len();
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_echo_dies_away_and_favours_neither_ear() {
        let rate = 48_000.0;
        let mut hall = Hall::new(rate);
        let mut heard = [(0.0f64, 0.0f64); 4];
        for i in 0..(rate as usize * 4) {
            let x = if i < 480 {
                1.0 - 2.0 * (i % 2) as f32
            } else {
                0.0
            };
            let (l, r) = hall.answer(x);
            assert!(l.is_finite() && r.abs() < 4.0);
            let h = &mut heard[i / rate as usize];
            h.0 += (l * l) as f64;
            h.1 += (r * r) as f64;
        }
        assert!(heard[0].0 > 0.0);
        let ratio = heard[0].0 / heard[0].1;
        assert!((0.4..2.5).contains(&ratio), "lopsided: {ratio}");
        for w in heard.windows(2) {
            assert!(w[1].0 < w[0].0 * 0.05, "still ringing: {heard:?}");
        }
    }
}
