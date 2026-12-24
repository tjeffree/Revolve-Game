//! Iron-and-brass interface: theme, focus handling and shared widgets.
//!
//! Screens are immediate-mode functions that draw themselves and return what
//! the player chose. Mouse and keyboard/pad share one focus: hovering moves
//! it, arrows move it, and the pointer never fights the stick.

pub mod hud;
pub mod icons;
pub mod lessons;
pub mod loading;
pub mod screens;
pub mod settings;
pub mod shrine;

use crate::engine::audio::Cue;
use crate::engine::input::{Action, Device, Input};
use crate::engine::pad::{Layout, PadButton};
use crate::engine::ui::{Align, FontId, Rect, Rgba, UiBatch};
use crate::math::damp;

pub const INK: Rgba = Rgba::hex(0x07080c);
pub const PLATE_TOP: Rgba = Rgba::hex(0x191c25);
pub const PLATE_LOW: Rgba = Rgba::hex(0x0d0f15);
pub const IRON: Rgba = Rgba::hex(0x565d6e);
pub const GOLD: Rgba = Rgba::hex(0xd9a441);
pub const PALE_GOLD: Rgba = Rgba::hex(0xf6dca0);
pub const AMBER: Rgba = Rgba::hex(0xff8a2b);
pub const TEXT: Rgba = Rgba::hex(0xc6cad6);
pub const MUTED: Rgba = Rgba::hex(0x838a9c);
pub const DIM: Rgba = Rgba::hex(0x4a5061);
pub const CYAN: Rgba = Rgba::hex(0x62e0ff);
pub const RED: Rgba = Rgba::hex(0xe8402c);

/// One frame of menu input in virtual coordinates.
#[derive(Debug, Clone, Copy, Default)]
pub struct UiInput {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub confirm: bool,
    pub back: bool,
    /// The interact control: a second thing to do with a menu entry.
    pub other: bool,
    pub mouse: (f32, f32),
    pub mouse_moved: bool,
    pub clicked: bool,
    pub mouse_held: bool,
    pub pad: bool,
    /// Printed labels on the controller in hand.
    pub layout: Layout,
}

impl UiInput {
    /// Read menu presses, leaving nothing latched for gameplay.
    pub fn take(input: &mut Input, ui: &UiBatch) -> Self {
        let out = Self {
            up: input.take(Action::Up),
            down: input.take(Action::Down),
            left: input.take(Action::Left),
            right: input.take(Action::Right),
            confirm: input.take(Action::Confirm),
            back: input.take(Action::Back),
            other: input.take(Action::Interact),
            mouse: ui.to_virtual(input.mouse.0, input.mouse.1),
            mouse_moved: input.mouse_moved,
            clicked: input.clicked,
            mouse_held: input.mouse_held,
            pad: input.device == Device::Pad,
            layout: input.layout(),
        };
        input.clear_presses();
        out
    }

    pub fn over(&self, r: &Rect) -> bool {
        r.contains(self.mouse.0, self.mouse.1)
    }
}

/// Focus and hover animation for one screen.
#[derive(Debug, Default)]
pub struct Menu {
    pub focus: usize,
    heat: Vec<f32>,
    pub age: f32,
    dt: f32,
    pub sounds: Vec<Cue>,
}

impl Menu {
    /// Call when the screen opens.
    pub fn open(&mut self, focus: usize) {
        *self = Self {
            focus,
            ..Default::default()
        };
    }

    /// Start a frame: move focus vertically among `enabled` entries.
    pub fn begin(&mut self, input: &UiInput, enabled: &[bool], dt: f32) {
        let n = enabled.len();
        self.age += dt;
        self.dt = dt;
        self.heat.resize(n, 0.0);
        if !enabled.iter().any(|e| *e) {
            return;
        }
        self.focus = self.focus.min(n - 1);
        let old = self.focus;
        let step = |from: usize, d: usize| {
            (1..=n)
                .map(|k| (from + d * k) % n)
                .find(|i| enabled[*i])
                .unwrap_or(from)
        };
        if input.down {
            self.focus = step(self.focus, 1);
        }
        if input.up {
            self.focus = step(self.focus, n - 1);
        }
        if !enabled[self.focus] {
            self.focus = step(self.focus, 1);
        }
        if self.focus != old && (input.up || input.down) {
            self.sounds.push(Cue::UiMove);
        }
        for i in 0..n {
            let on = if i == self.focus { 1.0 } else { 0.0 };
            self.heat[i] = damp(self.heat[i], on, 16.0, dt);
        }
    }

    pub fn heat(&self, i: usize) -> f32 {
        self.heat.get(i).copied().unwrap_or(0.0)
    }

    /// Pointer/confirm handling for entry `i` occupying `r`. Returns true when
    /// activated this frame.
    pub fn hit(&mut self, input: &UiInput, i: usize, r: &Rect, enabled: bool) -> bool {
        if !enabled {
            return false;
        }
        if input.mouse_moved && input.over(r) && self.focus != i {
            self.focus = i;
            self.sounds.push(Cue::UiMove);
        }
        let clicked = input.clicked && input.over(r);
        // Swallow input while the screen is still fading in.
        let active = self.age > 0.12 && (clicked || (input.confirm && self.focus == i));
        if active {
            self.focus = i;
            self.sounds.push(Cue::UiConfirm);
        }
        active
    }

    /// Entrance animation: 0..1, staggered by row.
    pub fn enter(&self, row: usize) -> f32 {
        let t = ((self.age - row as f32 * 0.035) / 0.28).clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(3)
    }
}

/// Riveted iron plate with a thin gold inlay.
pub fn plate(ui: &mut UiBatch, r: Rect, alpha: f32) {
    ui.glow(
        Rect::new(r.x - 60.0, r.y - 50.0, r.w + 120.0, r.h + 110.0),
        INK.alpha(0.75 * alpha),
    );
    ui.panel(
        r,
        PLATE_TOP.alpha(0.95 * alpha),
        PLATE_LOW.alpha(0.97 * alpha),
        IRON.alpha(alpha),
        3.0,
        22.0,
    );
    ui.panel(
        r.inset(9.0),
        Rgba(0.0, 0.0, 0.0, 0.0),
        Rgba(0.0, 0.0, 0.0, 0.0),
        GOLD.alpha(0.30 * alpha),
        1.0,
        18.0,
    );
    for (x, y) in [
        (r.x + 24.0, r.y + 24.0),
        (r.x + r.w - 24.0, r.y + 24.0),
        (r.x + 24.0, r.y + r.h - 24.0),
        (r.x + r.w - 24.0, r.y + r.h - 24.0),
    ] {
        ui.diamond(
            x,
            y,
            5.0,
            5.0,
            IRON.alpha(alpha),
            GOLD.alpha(0.6 * alpha),
            1.0,
        );
    }
}

/// Gold rule with a central diamond, used under headings.
pub fn rule(ui: &mut UiBatch, cx: f32, y: f32, half: f32, alpha: f32) {
    let c = GOLD.alpha(0.55 * alpha);
    ui.line(cx - half, y, cx - 16.0, y, 1.6, c);
    ui.line(cx + 16.0, y, cx + half, y, 1.6, c);
    ui.diamond(
        cx,
        y,
        6.5,
        6.5,
        GOLD.alpha(alpha),
        PALE_GOLD.alpha(alpha),
        1.0,
    );
}

pub fn heading(ui: &mut UiBatch, cx: f32, y: f32, size: f32, text: &str, alpha: f32) {
    let (c, a) = (PALE_GOLD.alpha(alpha), Align::Center);
    ui.text_shadow(FontId::Title, size, size * 0.12, cx, y, a, c, text);
}

/// Text button. `x` is the left edge, or the centre when `centred`.
#[allow(clippy::too_many_arguments)]
pub fn button(
    ui: &mut UiBatch,
    m: &mut Menu,
    input: &UiInput,
    i: usize,
    (x, y): (f32, f32),
    size: f32,
    centred: bool,
    label: &str,
    enabled: bool,
) -> bool {
    let w = ui.measure(FontId::Title, size, 3.0, label);
    let left = if centred { x - w * 0.5 } else { x };
    let r = Rect::new(left - 40.0, y - size * 1.12, w + 80.0, size * 1.66);
    let hit = m.hit(input, i, &r, enabled);
    let (h, e) = (m.heat(i), m.enter(i));
    let slide = (1.0 - e) * -24.0 + if centred { 0.0 } else { h * 14.0 };
    let color = if enabled { TEXT.mix(PALE_GOLD, h) } else { DIM };
    if h > 0.02 {
        ui.glow(
            Rect::new(r.x - 30.0, r.y - 6.0, r.w + 60.0, r.h + 14.0),
            AMBER.alpha(0.16 * h * e),
        );
        let my = y - size * 0.34;
        let d = 7.0 * h;
        ui.diamond(
            left + slide - 24.0,
            my,
            d,
            d,
            GOLD.alpha(h * e),
            PALE_GOLD.alpha(h * e),
            1.2,
        );
        if centred {
            ui.diamond(
                left + w + 24.0,
                my,
                d,
                d,
                GOLD.alpha(h * e),
                PALE_GOLD.alpha(h * e),
                1.2,
            );
        }
        let uy = y + size * 0.26;
        let half = w * 0.5 * h;
        let cx = left + slide + w * 0.5;
        ui.line(cx - half, uy, cx + half, uy, 1.8, GOLD.alpha(0.8 * h * e));
    }
    ui.text_shadow(
        FontId::Title,
        size,
        3.0,
        left + slide,
        y,
        Align::Left,
        color.alpha(e),
        label,
    );
    hit
}

/// Controller side of a key hint.
#[derive(Debug, Clone, Copy)]
pub enum PadHint {
    Stick,
    Confirm,
    Back,
    /// The interact button, by position.
    Other,
}

/// Bottom-of-screen key hints that follow the active device and its labels.
pub fn hints(ui: &mut UiBatch, input: &UiInput, pairs: &[(&str, PadHint, &str)]) {
    let mut x = ui.width - 60.0;
    for (key, pad_key, what) in pairs.iter().rev() {
        let key = match (input.pad, pad_key) {
            (false, _) => key.to_string(),
            (true, PadHint::Stick) => "Stick".into(),
            (true, PadHint::Confirm) => input.layout.label(input.layout.confirm()),
            (true, PadHint::Back) => input.layout.label(input.layout.back()),
            (true, PadHint::Other) => input.layout.label(PadButton::North),
        };
        let key = key.as_str();
        x -= ui.text(
            FontId::Body,
            22.0,
            0.5,
            x,
            1044.0,
            Align::Right,
            MUTED,
            what,
        ) + 12.0;
        let w = ui.measure(FontId::Body, 20.0, 0.0, key) + 20.0;
        let r = Rect::new(x - w, 1021.0, w, 31.0);
        ui.panel(r, PLATE_TOP, PLATE_LOW, IRON, 1.5, 6.0);
        ui.text(
            FontId::Body,
            20.0,
            0.0,
            x - w * 0.5,
            1043.0,
            Align::Center,
            TEXT,
            key,
        );
        x -= w + 34.0;
    }
}

pub fn clock(secs: f32) -> String {
    let t = secs.max(0.0);
    format!("{:02}:{:05.2}", (t / 60.0) as u32, t % 60.0)
}

pub fn metres(m: f32) -> String {
    let v = m.round() as i64;
    if v >= 1000 {
        format!("{},{:03} m", v / 1000, v % 1000)
    } else {
        format!("{v} m")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(f: impl Fn(&mut UiInput)) -> UiInput {
        let mut i = UiInput::default();
        f(&mut i);
        i
    }

    #[test]
    fn focus_wraps_and_skips_disabled_entries() {
        let mut m = Menu::default();
        let on = [false, true, true, false, true];
        m.begin(&UiInput::default(), &on, 0.016);
        assert_eq!(m.focus, 1, "starts on the first usable entry");
        let down = press(|i| i.down = true);
        for want in [2, 4, 1] {
            m.begin(&down, &on, 0.016);
            assert_eq!(m.focus, want);
        }
        m.begin(&press(|i| i.up = true), &on, 0.016);
        assert_eq!(m.focus, 4);
    }

    #[test]
    fn confirm_activates_only_the_focused_entry() {
        let mut m = Menu::default();
        let r = Rect::new(0.0, 0.0, 100.0, 30.0);
        m.begin(&UiInput::default(), &[true, true], 0.5);
        let ok = press(|i| {
            i.confirm = true;
            i.mouse = (-1.0, -1.0);
        });
        assert!(m.hit(&ok, 0, &r, true));
        assert!(!m.hit(&ok, 1, &r, true));
        assert!(!m.hit(&ok, 0, &r, false), "disabled entries never fire");
    }

    #[test]
    fn mouse_hover_takes_focus_only_when_it_moves() {
        let mut m = Menu::default();
        m.begin(&UiInput::default(), &[true, true], 0.5);
        let r = Rect::new(0.0, 40.0, 100.0, 30.0);
        let still = press(|i| i.mouse = (50.0, 50.0));
        m.hit(&still, 1, &r, true);
        assert_eq!(m.focus, 0, "a resting pointer must not steal focus");
        let moved = UiInput {
            mouse_moved: true,
            ..still
        };
        m.hit(&moved, 1, &r, true);
        assert_eq!(m.focus, 1);
    }

    #[test]
    fn input_is_ignored_while_opening() {
        let mut m = Menu::default();
        m.open(0);
        m.begin(&UiInput::default(), &[true], 0.01);
        let r = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert!(!m.hit(&press(|i| i.confirm = true), 0, &r, true));
    }

    #[test]
    fn formatting() {
        assert_eq!(clock(83.456), "01:23.46");
        assert_eq!(metres(499.6), "500 m");
        assert_eq!(metres(4200.0), "4,200 m");
    }
}
