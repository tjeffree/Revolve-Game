//! A tiny software canvas for pixel-art characters.
//!
//! Sprites are painted every frame from posed shapes with short colour ramps,
//! then outlined, so animation is unlimited but the result obeys pixel-art
//! rules: hard edges, few colours, one-pixel lines. The GPU only ever sees a
//! small texture drawn with nearest-neighbour sampling.
//!
//! Painting happens in character space: x forward, y up, origin at the feet,
//! one unit per pixel. Mirroring for left-facing sprites is automatic, while
//! light always comes from the same side of the *screen*.

pub type Rgb8 = [u8; 3];
pub type P = (f32, f32);

/// Alpha values double as material flags for `actor.wgsl`.
pub const SOLID: u8 = 255;
/// Opaque and self-lit.
pub const GLOW: u8 = 200;

/// Colours from shadow to highlight.
#[derive(Debug, Clone, Copy)]
pub struct Ramp(pub &'static [Rgb8]);

impl Ramp {
    /// Pick a tone for brightness `v` in 0..1.
    pub fn at(&self, v: f32) -> Rgb8 {
        let n = self.0.len();
        self.0[((v.clamp(0.0, 0.999)) * n as f32) as usize]
    }
}

#[derive(Debug, Clone)]
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    /// Pixel column / row (from the top) of the character-space origin.
    pub ox: i32,
    pub oy: i32,
    /// Facing left.
    pub flip: bool,
    pub px: Vec<[u8; 4]>,
}

impl Canvas {
    /// Turn whatever has been drawn to weathered stone, eyes and all.
    pub fn petrify(&mut self) {
        for p in self.px.iter_mut().filter(|p| p[3] > 0) {
            let light = (p[0] as u32 * 3 + p[1] as u32 * 5 + p[2] as u32 * 2) / 10;
            let v = 34 + light * 92 / 255;
            // Opaque, because lower alpha marks pixels that glow.
            *p = [v as u8, (v + 2) as u8, (v + 9) as u8, 255];
        }
    }

    /// Sink into smoke: hardly more than a shape.
    pub fn shroud(&mut self) {
        for p in self.px.iter_mut().filter(|p| p[3] > 0) {
            let light = (p[0] as u32 + p[1] as u32 + p[2] as u32) / 3;
            let v = 16 + light * 26 / 255;
            *p = [v as u8, (v - 1) as u8, (v + 5) as u8, 255];
        }
    }

    /// Lose `k` of the pixels in an ordered pattern, as if fading away.
    pub fn dissolve(&mut self, k: f32) {
        const ORDER: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
        let gone = (k.clamp(0.0, 1.0) * 16.0) as u8;
        for (i, p) in self.px.iter_mut().enumerate() {
            if ORDER[(i / self.w % 4) * 4 + i % self.w % 4] < gone {
                *p = [0; 4];
            }
        }
    }
}

pub fn add(a: P, b: P) -> P {
    (a.0 + b.0, a.1 + b.1)
}

/// Point `len` away at `angle`, where 0 hangs straight down and positive
/// swings forward.
pub fn hang(from: P, angle: f32, len: f32) -> P {
    (from.0 + angle.sin() * len, from.1 - angle.cos() * len)
}

pub fn lerp_p(a: P, b: P, t: f32) -> P {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

impl Canvas {
    pub fn new(w: usize, h: usize, ox: i32, oy: i32) -> Self {
        Self {
            w,
            h,
            ox,
            oy,
            flip: false,
            px: vec![[0; 4]; w * h],
        }
    }

    pub fn clear(&mut self, flip: bool) {
        self.px.fill([0; 4]);
        self.flip = flip;
    }

    fn index(&self, x: i32, y: i32) -> Option<usize> {
        let cx = if self.flip {
            self.ox - 1 - x
        } else {
            self.ox + x
        };
        let cy = self.oy - 1 - y;
        (cx >= 0 && cy >= 0 && (cx as usize) < self.w && (cy as usize) < self.h)
            .then(|| cy as usize * self.w + cx as usize)
    }

    pub fn put(&mut self, x: i32, y: i32, c: Rgb8, a: u8) {
        if let Some(i) = self.index(x, y) {
            self.px[i] = [c[0], c[1], c[2], a];
        }
    }

    pub fn is_set(&self, x: i32, y: i32) -> bool {
        self.index(x, y).is_some_and(|i| self.px[i][3] > 0)
    }

    /// Direction toward the light in character space: up and screen-left.
    fn light(&self) -> (f32, f32, f32) {
        let x = if self.flip { 0.52 } else { -0.52 };
        (x, 0.62, 0.59)
    }

    fn scan(&self, lo: P, hi: P) -> (std::ops::RangeInclusive<i32>, std::ops::RangeInclusive<i32>) {
        (
            lo.0.floor() as i32..=hi.0.ceil() as i32,
            lo.1.floor() as i32..=hi.1.ceil() as i32,
        )
    }

    /// Shaded tapered capsule.
    pub fn limb(&mut self, a: P, b: P, ra: f32, rb: f32, ramp: Ramp) {
        self.capsule(a, b, ra, rb, |shade, _| (ramp.at(shade), SOLID));
    }

    /// Like [`Self::limb`], separated from whatever is behind it by a dark
    /// one-pixel line.
    pub fn limb_inked(&mut self, a: P, b: P, ra: f32, rb: f32, ramp: Ramp, ink: Rgb8) {
        self.ink_capsule(a, b, ra + 1.0, rb + 1.0, ink);
        self.limb(a, b, ra, rb, ramp);
    }

    pub fn glow_limb(&mut self, a: P, b: P, ra: f32, rb: f32, c: Rgb8) {
        self.capsule(a, b, ra, rb, |_, _| (c, GLOW));
    }

    /// Darken only pixels that are already painted.
    pub fn ink_capsule(&mut self, a: P, b: P, ra: f32, rb: f32, ink: Rgb8) {
        let hits = self.cover(a, b, ra, rb);
        for (x, y, ..) in hits {
            if self.is_set(x, y) {
                self.put(x, y, ink, SOLID);
            }
        }
    }

    /// Pixels inside a tapered capsule with their surface offset `(nx, ny)`
    /// and position `t` along it.
    fn cover(&self, a: P, b: P, ra: f32, rb: f32) -> Vec<(i32, i32, f32, f32, f32)> {
        let r = ra.max(rb);
        let (xs, ys) = self.scan(
            (a.0.min(b.0) - r, a.1.min(b.1) - r),
            (a.0.max(b.0) + r, a.1.max(b.1) + r),
        );
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = (dx * dx + dy * dy).max(1e-4);
        let mut out = Vec::new();
        for y in ys {
            for x in xs.clone() {
                let (px, py) = (x as f32 + 0.5 - a.0, y as f32 + 0.5 - a.1);
                let t = ((px * dx + py * dy) / len2).clamp(0.0, 1.0);
                let rad = (ra + (rb - ra) * t).max(0.01);
                let (ex, ey) = ((px - dx * t) / rad, (py - dy * t) / rad);
                if ex * ex + ey * ey <= 1.0 {
                    out.push((x, y, ex, ey, t));
                }
            }
        }
        out
    }

    pub fn capsule(
        &mut self,
        a: P,
        b: P,
        ra: f32,
        rb: f32,
        paint: impl Fn(f32, f32) -> (Rgb8, u8),
    ) {
        let l = self.light();
        for (x, y, ex, ey, t) in self.cover(a, b, ra, rb) {
            let ez = (1.0 - ex * ex - ey * ey).max(0.0).sqrt();
            let shade = (ex * l.0 + ey * l.1 + ez * l.2) * 0.62 + 0.36;
            let (c, alpha) = paint(shade, t);
            self.put(x, y, c, alpha);
        }
    }

    /// Fill a polygon; `paint` maps a pixel centre to a colour.
    pub fn poly(&mut self, pts: &[P], paint: impl Fn(f32, f32) -> (Rgb8, u8)) {
        let fold = |f: fn(f32, f32) -> f32, s: f32| {
            pts.iter().fold((s, s), |m, p| (f(m.0, p.0), f(m.1, p.1)))
        };
        let (xs, ys) = self.scan(fold(f32::min, f32::MAX), fold(f32::max, f32::MIN));
        for y in ys {
            for x in xs.clone() {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let mut inside = false;
                let mut j = pts.len() - 1;
                for i in 0..pts.len() {
                    let ((xi, yi), (xj, yj)) = (pts[i], pts[j]);
                    if (yi > py) != (yj > py) && px < (xj - xi) * (py - yi) / (yj - yi) + xi {
                        inside = !inside;
                    }
                    j = i;
                }
                if inside {
                    let (c, a) = paint(px, py);
                    self.put(x, y, c, a);
                }
            }
        }
    }

    /// One-pixel line.
    pub fn line(&mut self, a: P, b: P, c: Rgb8, alpha: u8) {
        let n = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil().max(1.0);
        for i in 0..=n as i32 {
            let p = lerp_p(a, b, i as f32 / n);
            self.put(p.0.floor() as i32, p.1.floor() as i32, c, alpha);
        }
    }

    /// Paste hand-drawn pixels. `(x, y)` is the top-left corner; `key` maps
    /// characters to colours and `None` leaves the canvas untouched.
    pub fn stamp(
        &mut self,
        rows: &[&str],
        x: i32,
        y: i32,
        key: impl Fn(char) -> Option<(Rgb8, u8)>,
    ) {
        for (r, row) in rows.iter().enumerate() {
            for (c, ch) in row.chars().enumerate() {
                if let Some((rgb, a)) = key(ch) {
                    self.put(x + c as i32, y - r as i32, rgb, a);
                }
            }
        }
    }

    /// Sword-trail crescent: sweeps from angle `a0` to `a1` around `c`.
    /// Colours run from the hot leading edge to the fading wake.
    pub fn crescent(&mut self, c: P, radius: f32, thick: f32, a0: f32, a1: f32, ramp: &[Rgb8]) {
        let (lo, hi) = (a0.min(a1), a0.max(a1));
        let span = (hi - lo).max(1e-3);
        let (xs, ys) = self.scan((c.0 - radius, c.1 - radius), (c.0 + radius, c.1 + radius));
        for y in ys {
            for x in xs.clone() {
                let (dx, dy) = (x as f32 + 0.5 - c.0, y as f32 + 0.5 - c.1);
                let d = (dx * dx + dy * dy).sqrt();
                if d > radius || d < radius - thick {
                    continue;
                }
                // Angle measured like `hang`: 0 is down, positive forward.
                let mut a = dx.atan2(-dy);
                while a < lo {
                    a += std::f32::consts::TAU;
                }
                if a > hi {
                    continue;
                }
                // 1 at the leading edge, 0 at the tail.
                let lead = if a1 >= a0 {
                    (a - lo) / span
                } else {
                    (hi - a) / span
                };
                let width = thick * lead.powf(0.7);
                let depth = (radius - d) / width.max(0.01);
                if depth > 1.0 {
                    continue;
                }
                let v = (lead * 0.75 + (1.0 - depth) * 0.45).min(0.999);
                self.put(x, y, ramp[(v * ramp.len() as f32) as usize], GLOW);
            }
        }
    }

    /// Wrap the silhouette in a one-pixel outline, then light its upper edge.
    pub fn finish(&mut self, ink: Rgb8, rim: f32) {
        let (w, h) = (self.w as i32, self.h as i32);
        let src = self.px.clone();
        let at = |x: i32, y: i32| {
            if x < 0 || y < 0 || x >= w || y >= h {
                [0; 4]
            } else {
                src[(y * w + x) as usize]
            }
        };
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                let near = [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(dx, dy)| at(x + dx, y + dy));
                if src[i][3] == 0 {
                    // Glowing parts bleed light instead of being outlined.
                    if near.iter().any(|p| p[3] == SOLID) {
                        self.px[i] = [ink[0], ink[1], ink[2], SOLID];
                    }
                } else if src[i][3] == SOLID && (at(x, y - 1)[3] == 0 || at(x - 1, y)[3] == 0) {
                    for k in 0..3 {
                        let v = src[i][k] as f32;
                        self.px[i][k] = (v + (255.0 - v) * rim * [0.75, 0.88, 1.0][k]) as u8;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREY: Ramp = Ramp(&[[20, 20, 20], [120, 120, 120], [250, 250, 250]]);

    fn canvas(flip: bool) -> Canvas {
        let mut c = Canvas::new(40, 40, 20, 36);
        c.clear(flip);
        c
    }

    #[test]
    fn mirroring_reflects_shape_but_not_lighting() {
        let draw = |flip| {
            let mut c = canvas(flip);
            c.limb((6.0, 6.0), (6.0, 18.0), 4.0, 4.0, GREY);
            c
        };
        let (a, b) = (draw(false), draw(true));
        for y in 0..40 {
            for x in 0..40 {
                assert_eq!(
                    a.px[y * 40 + x][3] > 0,
                    b.px[y * 40 + 39 - x][3] > 0,
                    "silhouette must mirror"
                );
            }
        }
        // The screen-left side is the lit side in both.
        for c in [&a, &b] {
            let row = &c.px[20 * 40..21 * 40];
            let lit: Vec<_> = row.iter().filter(|p| p[3] > 0).map(|p| p[0]).collect();
            assert!(lit[0] > *lit.last().unwrap());
        }
    }

    #[test]
    fn outline_surrounds_the_silhouette() {
        let mut c = canvas(false);
        c.limb((0.0, 10.0), (0.0, 16.0), 3.0, 3.0, GREY);
        let before = c.px.iter().filter(|p| p[3] > 0).count();
        c.finish([1, 2, 3], 0.0);
        let ink = c.px.iter().filter(|p| p[..3] == [1, 2, 3]).count();
        assert!(ink > 12);
        assert_eq!(c.px.iter().filter(|p| p[3] > 0).count(), before + ink);
    }

    #[test]
    fn drawing_off_canvas_is_harmless() {
        let mut c = canvas(false);
        c.limb((-90.0, -90.0), (90.0, 90.0), 5.0, 5.0, GREY);
        c.line((-500.0, 0.0), (500.0, 3.0), [9; 3], SOLID);
        c.crescent((0.0, 0.0), 80.0, 10.0, 0.0, 5.0, &[[1; 3], [2; 3]]);
        c.finish([0; 3], 0.3);
    }

    #[test]
    fn hang_convention() {
        let p = hang((0.0, 10.0), 0.0, 4.0);
        assert!((p.0).abs() < 1e-5 && (p.1 - 6.0).abs() < 1e-5);
        assert!(
            hang((0.0, 10.0), 0.5, 4.0).0 > 0.0,
            "positive swings forward"
        );
    }
}
