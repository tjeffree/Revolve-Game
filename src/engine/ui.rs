//! Immediate-mode UI batch: signed-distance panels, gauges and gears plus text
//! rasterised on demand into a single-channel glyph atlas.
//!
//! All coordinates are in virtual units where the screen is always 1080 units
//! tall; the batch scales to physical pixels, so glyphs are rasterised at the
//! exact size they appear.

use ab_glyph::{Font as _, FontRef, PxScale, ScaleFont as _};
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;

pub const ATLAS_SIZE: u32 = 2048;
pub const VIRTUAL_HEIGHT: f32 = 1080.0;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct UiQuad {
    pub rect: [f32; 4],
    pub color_a: [f32; 4],
    pub color_b: [f32; 4],
    pub border: [f32; 4],
    pub params: [f32; 4],
    pub uv: [f32; 4],
    pub kind: u32,
}

/// sRGB colour with straight alpha, converted to linear when batched.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba(pub f32, pub f32, pub f32, pub f32);

impl Rgba {
    pub const fn hex(rgb: u32) -> Self {
        Self(
            ((rgb >> 16) & 0xff) as f32 / 255.0,
            ((rgb >> 8) & 0xff) as f32 / 255.0,
            (rgb & 0xff) as f32 / 255.0,
            1.0,
        )
    }

    pub fn alpha(self, a: f32) -> Self {
        Self(self.0, self.1, self.2, self.3 * a)
    }

    pub fn mix(self, o: Self, t: f32) -> Self {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Self(
            m(self.0, o.0),
            m(self.1, o.1),
            m(self.2, o.2),
            m(self.3, o.3),
        )
    }

    pub fn linear(self) -> [f32; 4] {
        let f = |c: f32| {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        [f(self.0), f(self.1), f(self.2), self.3]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontId {
    /// Cinzel: carved Roman capitals for titles.
    Title,
    /// Rajdhani: squared technical sans for telemetry and body text.
    Body,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    pub fn inset(&self, d: f32) -> Self {
        Self::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }
}

#[derive(Debug, Clone, Copy)]
struct Glyph {
    uv: [f32; 4],
    /// Offset from the pen to the quad's top-left, and its size, in pixels.
    offset: [f32; 2],
    size: [f32; 2],
    advance: f32,
}

pub struct FontAtlas {
    fonts: [FontRef<'static>; 2],
    glyphs: HashMap<(FontId, u32, char), Glyph>,
    pub pixels: Vec<u8>,
    pub dirty: bool,
    pen: (u32, u32),
    row_h: u32,
}

impl Default for FontAtlas {
    fn default() -> Self {
        let load = |b: &'static [u8]| FontRef::try_from_slice(b).expect("embedded font is valid");
        Self {
            fonts: [
                load(include_bytes!("../../assets/fonts/Cinzel-Bold.ttf")),
                load(include_bytes!("../../assets/fonts/Rajdhani-SemiBold.ttf")),
            ],
            glyphs: HashMap::new(),
            pixels: vec![0; (ATLAS_SIZE * ATLAS_SIZE) as usize],
            dirty: true,
            pen: (1, 1),
            row_h: 0,
        }
    }
}

impl FontAtlas {
    fn clear(&mut self) {
        self.glyphs.clear();
        self.pixels.fill(0);
        self.pen = (1, 1);
        self.row_h = 0;
        self.dirty = true;
    }

    fn font(&self, id: FontId) -> &FontRef<'static> {
        &self.fonts[id as usize]
    }

    fn scale(&self, id: FontId, px: f32) -> PxScale {
        // Treat `px` as em size; ab_glyph's PxScale is ascent-descent height.
        let f = self.font(id);
        let em = f.units_per_em().unwrap_or(1000.0);
        PxScale::from(px * f.height_unscaled() / em)
    }

    fn glyph(&mut self, id: FontId, px: u32, ch: char) -> Glyph {
        if let Some(g) = self.glyphs.get(&(id, px, ch)) {
            return *g;
        }
        let scale = self.scale(id, px as f32);
        let font = &self.fonts[id as usize];
        let gid = font.glyph_id(ch);
        let advance = font.as_scaled(scale).h_advance(gid);
        let mut out = Glyph {
            uv: [0.0; 4],
            offset: [0.0; 2],
            size: [0.0; 2],
            advance,
        };
        if let Some(o) = font.outline_glyph(gid.with_scale(scale)) {
            let b = o.px_bounds();
            let (w, h) = (b.width().ceil() as u32, b.height().ceil() as u32);
            if self.pen.0 + w + 2 > ATLAS_SIZE {
                self.pen = (1, self.pen.1 + self.row_h + 1);
                self.row_h = 0;
            }
            if self.pen.1 + h + 2 > ATLAS_SIZE {
                // Atlas full (many window sizes in one session): start over.
                self.clear();
            }
            let (x0, y0) = self.pen;
            let pixels = &mut self.pixels;
            o.draw(|x, y, c| {
                let i = ((y0 + y) * ATLAS_SIZE + x0 + x) as usize;
                if let Some(p) = pixels.get_mut(i) {
                    *p = (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                }
            });
            self.pen.0 += w + 2;
            self.row_h = self.row_h.max(h + 1);
            self.dirty = true;
            let s = ATLAS_SIZE as f32;
            out.uv = [
                x0 as f32 / s,
                y0 as f32 / s,
                (x0 + w) as f32 / s,
                (y0 + h) as f32 / s,
            ];
            out.offset = [b.min.x, b.min.y];
            out.size = [w as f32, h as f32];
        }
        self.glyphs.insert((id, px, ch), out);
        out
    }
}

#[derive(Default)]
pub struct UiBatch {
    pub quads: Vec<UiQuad>,
    pub atlas: FontAtlas,
    /// Physical pixels per virtual unit.
    scale: f32,
    pub width: f32,
    /// Multiplies every alpha; used for screen fades.
    pub opacity: f32,
}

const PANEL: u32 = 0;
const GLYPH: u32 = 1;
const RING: u32 = 2;
const GEAR: u32 = 3;
const DIAMOND: u32 = 4;
const GLOW: u32 = 5;
const LINE: u32 = 6;

impl UiBatch {
    pub fn begin(&mut self, width_px: u32, height_px: u32) {
        self.quads.clear();
        self.scale = height_px.max(1) as f32 / VIRTUAL_HEIGHT;
        self.width = width_px as f32 / self.scale;
        self.opacity = 1.0;
    }

    /// Physical pixels to virtual units (for mouse input).
    pub fn to_virtual(&self, x: f32, y: f32) -> (f32, f32) {
        let s = self.scale.max(1e-4);
        (x / s, y / s)
    }

    fn push(&mut self, r: Rect, a: Rgba, b: Rgba, kind: u32) -> &mut UiQuad {
        let s = self.scale;
        let (a, b) = (a.alpha(self.opacity), b.alpha(self.opacity));
        self.quads.push(UiQuad {
            rect: [
                (r.x + r.w * 0.5) * s,
                (r.y + r.h * 0.5) * s,
                r.w * 0.5 * s,
                r.h * 0.5 * s,
            ],
            color_a: a.linear(),
            color_b: b.linear(),
            border: [0.0; 4],
            params: [0.0; 4],
            uv: [0.0; 4],
            kind,
        });
        self.quads.last_mut().expect("just pushed")
    }

    pub fn rect(&mut self, r: Rect, c: Rgba) {
        self.push(r, c, c, PANEL);
    }

    pub fn gradient(&mut self, r: Rect, top: Rgba, bottom: Rgba) {
        self.push(r, top, bottom, PANEL);
    }

    /// Chamfered, bordered plate.
    pub fn panel(&mut self, r: Rect, top: Rgba, bottom: Rgba, border: Rgba, bw: f32, cut: f32) {
        let (s, o) = (self.scale, self.opacity);
        let q = self.push(r, top, bottom, PANEL);
        q.border = border.alpha(o).linear();
        q.params[0] = cut * s;
        q.params[1] = (bw * s).max(1.0);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, th: f32, start: f32, frac: f32, c: Rgba) {
        let s = self.scale;
        let q = self.push(Rect::new(cx - r, cy - r, r * 2.0, r * 2.0), c, c, RING);
        q.params[0] = th * s;
        q.uv = [start, frac.clamp(0.0, 1.0), 0.0, 0.0];
    }

    #[allow(clippy::too_many_arguments)]
    pub fn gear(&mut self, cx: f32, cy: f32, r: f32, teeth: f32, hole: f32, rot: f32, c: Rgba) {
        let dark = c.mix(Rgba(0.0, 0.0, 0.0, c.3), 0.35);
        let q = self.push(Rect::new(cx - r, cy - r, r * 2.0, r * 2.0), c, dark, GEAR);
        q.params[2] = rot;
        q.uv = [teeth, hole, 0.0, 0.0];
    }

    #[allow(clippy::too_many_arguments)]
    pub fn diamond(
        &mut self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        fill: Rgba,
        border: Rgba,
        bw: f32,
    ) {
        let (s, o) = (self.scale, self.opacity);
        let r = Rect::new(cx - rx, cy - ry, rx * 2.0, ry * 2.0);
        let q = self.push(r, fill, fill, DIAMOND);
        q.border = border.alpha(o).linear();
        q.params[1] = bw * s;
    }

    pub fn glow(&mut self, r: Rect, c: Rgba) {
        self.push(r, c, c, GLOW);
    }

    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: Rgba) {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len = (dx * dx + dy * dy).sqrt() + width;
        let (cx, cy) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
        let r = Rect::new(cx - len * 0.5, cy - width * 0.5, len, width);
        self.push(r, c, c, LINE).params[2] = dy.atan2(dx);
    }

    fn px(&self, size: f32) -> u32 {
        (size * self.scale).round().clamp(6.0, 400.0) as u32
    }

    /// Width of `text` in virtual units.
    pub fn measure(&mut self, font: FontId, size: f32, tracking: f32, text: &str) -> f32 {
        let px = self.px(size);
        let n = text.chars().count().max(1) as f32;
        let w: f32 = text
            .chars()
            .map(|c| self.atlas.glyph(font, px, c).advance)
            .sum();
        w / self.scale + tracking * (n - 1.0)
    }

    /// Draw one line of text with its baseline at `y`. Returns its width.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        font: FontId,
        size: f32,
        tracking: f32,
        x: f32,
        y: f32,
        align: Align,
        color: Rgba,
        text: &str,
    ) -> f32 {
        let width = self.measure(font, size, tracking, text);
        let x = match align {
            Align::Left => x,
            Align::Center => x - width * 0.5,
            Align::Right => x - width,
        };
        let px = self.px(size);
        let color = color.alpha(self.opacity).linear();
        let mut pen = x * self.scale;
        let base = (y * self.scale).round();
        for ch in text.chars() {
            let g = self.atlas.glyph(font, px, ch);
            if g.size[0] > 0.0 {
                let left = (pen + g.offset[0]).round();
                let top = (base + g.offset[1]).round();
                self.quads.push(UiQuad {
                    rect: [
                        left + g.size[0] * 0.5,
                        top + g.size[1] * 0.5,
                        g.size[0] * 0.5,
                        g.size[1] * 0.5,
                    ],
                    color_a: color,
                    color_b: color,
                    border: [0.0; 4],
                    params: [0.0; 4],
                    uv: g.uv,
                    kind: GLYPH,
                });
            }
            pen += g.advance + tracking * self.scale;
        }
        width
    }

    /// Text with a soft drop shadow, for anything drawn straight over the game.
    #[allow(clippy::too_many_arguments)]
    pub fn text_shadow(
        &mut self,
        font: FontId,
        size: f32,
        tracking: f32,
        x: f32,
        y: f32,
        align: Align,
        color: Rgba,
        text: &str,
    ) -> f32 {
        let shade = Rgba(0.0, 0.0, 0.0, color.3 * 0.75);
        let d = (size * 0.06).max(1.5);
        self.text(font, size, tracking, x + d, y + d, align, shade, text);
        self.text(font, size, tracking, x, y, align, color, text)
    }

    /// Greedy word wrap.
    pub fn wrap(&mut self, font: FontId, size: f32, max_width: f32, text: &str) -> Vec<String> {
        let mut lines = Vec::new();
        let mut line = String::new();
        for word in text.split_whitespace() {
            let candidate = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && self.measure(font, size, 0.0, &candidate) > max_width {
                lines.push(std::mem::replace(&mut line, word.to_string()));
            } else {
                line = candidate;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_measures_and_rasterises() {
        let mut ui = UiBatch::default();
        ui.begin(1920, 1080);
        let w = ui.text(
            FontId::Title,
            40.0,
            0.0,
            100.0,
            100.0,
            Align::Left,
            Rgba::hex(0xffffff),
            "REVOLVE",
        );
        assert!(w > 100.0 && w < 400.0, "unexpected width {w}");
        assert_eq!(ui.quads.len(), 7);
        assert!(ui.atlas.pixels.iter().any(|p| *p > 200));
    }

    #[test]
    fn layout_is_resolution_independent() {
        let mut ui = UiBatch::default();
        ui.begin(1920, 1080);
        let a = ui.measure(FontId::Body, 30.0, 0.0, "ALTITUDE 1200");
        ui.begin(3840, 2160);
        let b = ui.measure(FontId::Body, 30.0, 0.0, "ALTITUDE 1200");
        assert!((a - b).abs() < a * 0.03, "{a} vs {b}");
        assert_eq!(ui.width, 1920.0);
    }

    #[test]
    fn wrap_respects_width() {
        let mut ui = UiBatch::default();
        ui.begin(1920, 1080);
        let text = "The dead were stacked here until the stone learned to breathe for them.";
        let lines = ui.wrap(FontId::Body, 24.0, 260.0, text);
        assert!(lines.len() > 2);
        for l in &lines {
            assert!(ui.measure(FontId::Body, 24.0, 0.0, l) <= 260.0);
        }
        assert_eq!(lines.join(" "), text);
    }

    #[test]
    fn fonts_cover_ui_characters() {
        let atlas = FontAtlas::default();
        for id in [FontId::Title, FontId::Body] {
            for ch in "ABCXYZabcxyz0123456789.,:;'!?-+/()%".chars() {
                assert_ne!(atlas.font(id).glyph_id(ch).0, 0, "{id:?} lacks {ch}");
            }
        }
    }

    #[test]
    fn atlas_overflow_recovers() {
        let mut ui = UiBatch::default();
        for h in (400..4000).step_by(100) {
            ui.begin(h * 16 / 9, h);
            ui.measure(FontId::Title, 90.0, 0.0, "ABCDEFGHIJKLMNOPQRSTUVWXYZ");
        }
        assert!(ui.atlas.pen.1 < ATLAS_SIZE);
    }
}
