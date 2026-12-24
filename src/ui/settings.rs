//! Settings: Display, Audio and Controls tabs. Changes apply immediately and
//! are written to disk by the caller.

use crate::config::{FRAME_CAPS, RESOLUTIONS, Settings};
use crate::engine::audio::Cue;
use crate::engine::input::{Action, Bindings};
use crate::engine::pad::{DpadUse, Layout, LayoutChoice, PadButton, PadSettings};
use crate::engine::ui::{Align, FontId, Rect, UiBatch};
use crate::ui::{
    AMBER, CYAN, DIM, GOLD, INK, IRON, MUTED, Menu, PALE_GOLD, PLATE_LOW, PLATE_TOP, TEXT, UiInput,
    button, heading, plate, rule,
};
use winit::keyboard::KeyCode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Display,
    Audio,
    Controls,
}

const TABS: [(Tab, &str); 3] = [
    (Tab::Display, "Display"),
    (Tab::Audio, "Audio"),
    (Tab::Controls, "Controls"),
];

/// Rows of the Controls tab below the list of bindings.
const LAYOUT_ROW: usize = Action::REBINDABLE.len();
const DPAD_ROW: usize = LAYOUT_ROW + 1;

#[derive(Debug, Default)]
pub struct SettingsScreen {
    tab: Tab,
    pub menu: Menu,
    /// Waiting for a key or controller button to bind to this action.
    capturing: Option<Action>,
    /// What automatic detection currently says.
    pub detected: Layout,
    dragging: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SettingsResult {
    pub changed: bool,
    pub close: bool,
}

enum Row {
    Choice(&'static str, String),
    Slider(&'static str, f32),
    Key(Action),
    Reset,
    Back,
}

impl SettingsScreen {
    pub fn open(&mut self, detected: Layout) {
        *self = Self {
            detected,
            ..Default::default()
        };
        self.menu.open(1);
    }

    pub fn show(&mut self, tab: usize) {
        self.tab = TABS[tab.min(2)].0;
        self.menu.open(1);
    }

    pub fn is_capturing(&self) -> bool {
        self.capturing.is_some()
    }

    fn rows(&self, s: &Settings) -> Vec<Row> {
        let on = |b: bool| if b { "On" } else { "Off" }.to_string();
        let d = &s.display;
        let mut rows = match self.tab {
            Tab::Display => vec![
                Row::Choice(
                    "Window Size",
                    format!("{} x {}", d.resolution.0, d.resolution.1),
                ),
                Row::Choice(
                    "Display Mode",
                    if d.fullscreen {
                        "Fullscreen"
                    } else {
                        "Windowed"
                    }
                    .into(),
                ),
                Row::Choice("Vertical Sync", on(d.vsync)),
                Row::Choice(
                    "Frame Cap",
                    match d.frame_cap {
                        0 => "Unlimited".into(),
                        n => format!("{n} fps"),
                    },
                ),
                Row::Slider("Screen Shake", d.shake),
            ],
            Tab::Audio => vec![
                Row::Slider("Master", s.audio.master),
                Row::Slider("Effects", s.audio.sfx),
                Row::Slider("Music", s.audio.music),
            ],
            Tab::Controls => Action::REBINDABLE
                .into_iter()
                .map(Row::Key)
                .chain([
                    Row::Choice(
                        "Controller Layout",
                        match s.controller.layout {
                            LayoutChoice::Auto => format!("Auto: {}", self.detected.name()),
                            other => other.resolve(self.detected).name().into(),
                        },
                    ),
                    Row::Choice("D-Pad", s.controller.dpad.name().into()),
                    Row::Reset,
                ])
                .collect(),
        };
        rows.push(Row::Back);
        rows
    }

    /// Step a discrete or slider setting. Returns whether anything changed.
    fn adjust(&self, s: &mut Settings, row: usize, dir: i32) -> bool {
        let before = s.clone();
        let cycle = |len: usize, at: usize| (at as i32 + dir).rem_euclid(len as i32) as usize;
        let nudge = |v: f32| ((v * 20.0).round() / 20.0 + dir as f32 * 0.05).clamp(0.0, 1.0);
        match (self.tab, row) {
            (Tab::Display, 0) => {
                let at = RESOLUTIONS
                    .iter()
                    .position(|r| *r == s.display.resolution)
                    .unwrap_or(2);
                s.display.resolution = RESOLUTIONS[cycle(RESOLUTIONS.len(), at)];
            }
            (Tab::Display, 1) => s.display.fullscreen = !s.display.fullscreen,
            (Tab::Display, 2) => s.display.vsync = !s.display.vsync,
            (Tab::Display, 3) => {
                let at = FRAME_CAPS
                    .iter()
                    .position(|c| *c == s.display.frame_cap)
                    .unwrap_or(FRAME_CAPS.len() - 1);
                s.display.frame_cap = FRAME_CAPS[cycle(FRAME_CAPS.len(), at)];
            }
            (Tab::Display, 4) => s.display.shake = nudge(s.display.shake),
            (Tab::Controls, LAYOUT_ROW) => {
                let all = LayoutChoice::ALL;
                let at = all.iter().position(|l| *l == s.controller.layout);
                s.controller.layout = all[cycle(all.len(), at.unwrap_or(0))];
            }
            (Tab::Controls, DPAD_ROW) => {
                let all = DpadUse::ALL;
                let at = all.iter().position(|d| *d == s.controller.dpad);
                s.controller.dpad = all[cycle(all.len(), at.unwrap_or(0))];
            }
            (Tab::Audio, 0) => s.audio.master = nudge(s.audio.master),
            (Tab::Audio, 1) => s.audio.sfx = nudge(s.audio.sfx),
            (Tab::Audio, 2) => s.audio.music = nudge(s.audio.music),
            _ => {}
        }
        *s != before
    }

    fn set_slider(&self, s: &mut Settings, row: usize, v: f32) -> bool {
        let slot = match (self.tab, row) {
            (Tab::Display, 4) => &mut s.display.shake,
            (Tab::Audio, 0) => &mut s.audio.master,
            (Tab::Audio, 1) => &mut s.audio.sfx,
            (Tab::Audio, 2) => &mut s.audio.music,
            _ => return false,
        };
        let v = (v.clamp(0.0, 1.0) * 100.0).round() / 100.0;
        let changed = *slot != v;
        *slot = v;
        changed
    }

    pub fn draw(
        &mut self,
        ui: &mut UiBatch,
        input: &UiInput,
        key: Option<KeyCode>,
        pad: Option<PadButton>,
        s: &mut Settings,
        dt: f32,
    ) -> SettingsResult {
        let mut out = SettingsResult::default();
        let mut input = *input;

        if let Some(action) = self.capturing {
            // While capturing, every key and button belongs to the binding.
            // Escape or Start backs out.
            if let Some(k) = key {
                if k != KeyCode::Escape {
                    s.controls.rebind(action, k);
                    out.changed = true;
                    self.menu.sounds.push(Cue::UiConfirm);
                }
                self.capturing = None;
            } else if let Some(b) = pad {
                if s.controller.rebind(action, b) {
                    out.changed = true;
                    self.menu.sounds.push(Cue::UiConfirm);
                }
                self.capturing = None;
            } else if input.clicked {
                self.capturing = None;
            }
            input = UiInput {
                mouse: input.mouse,
                pad: input.pad,
                layout: input.layout,
                ..Default::default()
            };
        }

        let rows = self.rows(s);
        // Entry 0 is the tab strip; the rest are rows.
        let enabled = vec![true; rows.len() + 1];
        self.menu.begin(&input, &enabled, dt);
        let cx = ui.width * 0.5;
        ui.rect(Rect::new(0.0, 0.0, ui.width, 1080.0), INK.alpha(0.62));
        let panel = Rect::new(cx - 520.0, 96.0, 1040.0, 890.0);
        plate(ui, panel, 1.0);
        heading(ui, cx, 178.0, 46.0, "SETTINGS", 1.0);

        // Tabs.
        let mut switch = None;
        for (i, (tab, label)) in TABS.iter().enumerate() {
            let x = cx + (i as f32 - 1.0) * 300.0;
            let r = Rect::new(x - 140.0, 208.0, 280.0, 56.0);
            let on = *tab == self.tab;
            let hot = input.over(&r);
            let strip = self.menu.heat(0) * on as u32 as f32;
            let (top, low) = if on {
                (IRON.mix(GOLD, 0.18 + 0.25 * strip), PLATE_TOP)
            } else {
                (PLATE_TOP, PLATE_LOW)
            };
            let edge = if on {
                GOLD
            } else {
                IRON.alpha(if hot { 1.0 } else { 0.6 })
            };
            ui.panel(r, top, low, edge, 1.5 + strip, 12.0);
            let c = if on {
                PALE_GOLD
            } else if hot {
                TEXT
            } else {
                MUTED
            };
            ui.text(FontId::Title, 25.0, 2.0, x, 245.0, Align::Center, c, label);
            if input.clicked && hot && !on {
                switch = Some(i);
            }
        }
        let at = TABS.iter().position(|t| t.0 == self.tab).unwrap_or(0);
        if self.menu.focus == 0 {
            if input.left {
                switch = Some((at + 2) % 3);
            }
            if input.right {
                switch = Some((at + 1) % 3);
            }
        }
        rule(ui, cx, 292.0, 440.0, 0.8);

        let dense = self.tab == Tab::Controls;
        let (y0, pitch) = if dense {
            (334.0, (596.0 / rows.len() as f32).min(45.0))
        } else {
            (344.0, 84.0)
        };
        if !input.mouse_held {
            self.dragging = None;
        }
        for (i, row) in rows.iter().enumerate() {
            let entry = i + 1;
            let y = y0 + pitch * i as f32;
            let r = Rect::new(cx - 450.0, y, 900.0, pitch - 8.0);
            let mid = y + r.h * 0.5;
            if matches!(row, Row::Back) {
                let last = (cx, panel.y + panel.h - 36.0);
                if button(
                    ui,
                    &mut self.menu,
                    &input,
                    entry,
                    last,
                    32.0,
                    true,
                    "Back",
                    true,
                ) {
                    out.close = true;
                }
                continue;
            }
            let active = self.menu.hit(&input, entry, &r, true);
            let h = self.menu.heat(entry);
            if h > 0.02 {
                ui.panel(
                    r,
                    IRON.alpha(0.20 * h),
                    IRON.alpha(0.07 * h),
                    GOLD.alpha(0.45 * h),
                    1.2,
                    10.0,
                );
            }
            let base = mid + if dense { 9.0 } else { 11.0 };
            let size = if dense { 27.0 } else { 32.0 };
            let label_c = TEXT.mix(PALE_GOLD, h);
            let focused = self.menu.focus == entry;
            let mut dir = 0;
            if focused {
                dir = input.right as i32 - input.left as i32;
            }
            match row {
                Row::Choice(label, value) => {
                    ui.text(
                        FontId::Body,
                        size,
                        1.0,
                        r.x + 28.0,
                        base,
                        Align::Left,
                        label_c,
                        label,
                    );
                    let vx = r.x + r.w - 190.0;
                    ui.text(
                        FontId::Body,
                        size,
                        0.5,
                        vx,
                        base,
                        Align::Center,
                        PALE_GOLD,
                        value,
                    );
                    for (side, d) in [(-1.0, -1), (1.0, 1)] {
                        let ax = vx + side * 150.0;
                        let hot = Rect::new(ax - 24.0, y, 48.0, r.h);
                        let c = if input.over(&hot) {
                            AMBER
                        } else {
                            GOLD.alpha(0.45 + 0.55 * h)
                        };
                        ui.line(ax - side * 5.0, mid - 9.0, ax + side * 5.0, mid, 3.0, c);
                        ui.line(ax - side * 5.0, mid + 9.0, ax + side * 5.0, mid, 3.0, c);
                        if input.clicked && input.over(&hot) {
                            dir = d;
                        }
                    }
                    if dir == 0 && active {
                        dir = 1;
                    }
                }
                Row::Slider(label, v) => {
                    ui.text(
                        FontId::Body,
                        size,
                        1.0,
                        r.x + 28.0,
                        base,
                        Align::Left,
                        label_c,
                        label,
                    );
                    let bar = Rect::new(r.x + r.w - 440.0, mid - 6.0, 330.0, 12.0);
                    ui.panel(bar, PLATE_LOW, PLATE_LOW, IRON, 1.5, 4.0);
                    let fill = Rect::new(bar.x + 2.0, bar.y + 2.0, (bar.w - 4.0) * v, bar.h - 4.0);
                    ui.gradient(fill, AMBER, GOLD);
                    let knob = bar.x + bar.w * v;
                    let k = 13.0 + 3.0 * h;
                    ui.diamond(
                        knob,
                        mid,
                        k,
                        k,
                        PLATE_TOP.mix(GOLD, 0.35 + 0.5 * h),
                        PALE_GOLD,
                        2.0,
                    );
                    let pct = format!("{:.0}", v * 100.0);
                    let px = r.x + r.w - 42.0;
                    ui.text(
                        FontId::Body,
                        size,
                        0.0,
                        px,
                        base,
                        Align::Center,
                        PALE_GOLD,
                        &pct,
                    );
                    let grab = Rect::new(bar.x - 18.0, y, bar.w + 36.0, r.h);
                    if input.clicked && input.over(&grab) {
                        self.dragging = Some(entry);
                    }
                    if self.dragging == Some(entry) {
                        let v = (input.mouse.0 - bar.x) / bar.w;
                        out.changed |= self.set_slider(s, i, v);
                    }
                }
                Row::Key(a) => {
                    ui.text(
                        FontId::Body,
                        size,
                        1.0,
                        r.x + 28.0,
                        base,
                        Align::Left,
                        label_c,
                        a.label(),
                    );
                    let waiting = self.capturing == Some(*a);
                    let name = if waiting {
                        "PRESS KEY / BUTTON".into()
                    } else {
                        s.controls.key_name(*a)
                    };
                    let kr = Rect::new(r.x + 420.0, y + 2.0, 220.0, r.h - 4.0);
                    let edge = if waiting { AMBER } else { IRON.mix(GOLD, h) };
                    ui.panel(kr, PLATE_TOP, PLATE_LOW, edge, 1.5, 7.0);
                    let c = if waiting { AMBER } else { PALE_GOLD };
                    let kx = kr.x + kr.w * 0.5;
                    ui.text(
                        FontId::Body,
                        24.0,
                        0.5,
                        kx,
                        base - 1.0,
                        Align::Center,
                        c,
                        &name,
                    );
                    let px = r.x + r.w - 110.0;
                    let layout = s.controller.layout.resolve(self.detected);
                    let name = s.controller.label(*a, layout);
                    let c = if waiting && PadSettings::is_rebindable(*a) {
                        AMBER
                    } else {
                        CYAN.alpha(0.8)
                    };
                    ui.text(
                        FontId::Body,
                        24.0,
                        0.5,
                        px,
                        base - 1.0,
                        Align::Center,
                        c,
                        &name,
                    );
                    if active && self.capturing.is_none() {
                        self.capturing = Some(*a);
                    }
                    dir = 0;
                }
                Row::Reset => {
                    let c = MUTED.mix(PALE_GOLD, h);
                    ui.text(
                        FontId::Body,
                        size,
                        1.0,
                        cx,
                        base,
                        Align::Center,
                        c,
                        "Restore default controls",
                    );
                    let fresh = (Bindings::default(), PadSettings::default());
                    if active && (s.controls != fresh.0 || s.controller != fresh.1) {
                        (s.controls, s.controller) = fresh;
                        out.changed = true;
                    }
                    dir = 0;
                }
                Row::Back => {}
            }
            if dir != 0 && self.adjust(s, i, dir) {
                out.changed = true;
                self.menu.sounds.push(Cue::UiMove);
            }
        }
        if dense {
            let (y, a) = (326.0, Align::Center);
            ui.text(FontId::Body, 20.0, 3.0, cx + 80.0, y, a, DIM, "KEYBOARD");
            ui.text(FontId::Body, 20.0, 3.0, cx + 340.0, y, a, DIM, "CONTROLLER");
        }

        if let Some(i) = switch {
            self.tab = TABS[i].0;
            let focus = if self.menu.focus == 0 { 0 } else { 1 };
            self.menu.open(focus);
            self.menu.sounds.push(Cue::UiMove);
        }
        if input.back {
            out.close = true;
        }
        if out.close {
            self.menu.sounds.push(Cue::UiBack);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rig {
        screen: SettingsScreen,
        ui: UiBatch,
        s: Settings,
    }

    impl Rig {
        fn new(tab: usize) -> Self {
            let mut screen = SettingsScreen::default();
            screen.show(tab);
            let mut r = Self {
                screen,
                ui: UiBatch::default(),
                s: Settings::default(),
            };
            r.frame(UiInput::default(), None);
            r
        }

        fn frame(&mut self, i: UiInput, key: Option<KeyCode>) -> SettingsResult {
            self.ui.begin(1920, 1080);
            self.screen
                .draw(&mut self.ui, &i, key, None, &mut self.s, 0.2)
        }
    }

    fn go(f: impl Fn(&mut UiInput)) -> UiInput {
        let mut i = UiInput::default();
        f(&mut i);
        i
    }

    #[test]
    fn arrows_change_every_display_setting() {
        let mut r = Rig::new(0);
        for _ in 0..5 {
            let before = r.s.clone();
            // Shake starts at maximum, so try both directions.
            let a = r.frame(go(|i| i.right = true), None).changed;
            let b = a || r.frame(go(|i| i.left = true), None).changed;
            assert!(b, "a row did nothing");
            assert_ne!(before, r.s);
            r.frame(go(|i| i.down = true), None);
        }
    }

    #[test]
    fn volume_moves_in_steps_and_stops_at_the_ends() {
        let mut r = Rig::new(1);
        for _ in 0..40 {
            r.frame(go(|i| i.left = true), None);
        }
        assert_eq!(r.s.audio.master, 0.0);
        assert!(!r.frame(go(|i| i.left = true), None).changed);
        r.frame(go(|i| i.right = true), None);
        assert!((r.s.audio.master - 0.05).abs() < 1e-6);
    }

    #[test]
    fn rebinding_captures_the_next_key_and_escape_cancels() {
        let mut r = Rig::new(2);
        r.frame(go(|i| i.confirm = true), None);
        assert!(r.screen.is_capturing());
        let res = r.frame(go(|i| i.back = true), Some(KeyCode::Escape));
        assert!(
            !res.close && !res.changed,
            "escape only cancels the capture"
        );
        r.frame(go(|i| i.confirm = true), None);
        let res = r.frame(UiInput::default(), Some(KeyCode::KeyF));
        assert!(res.changed);
        assert_eq!(r.s.controls.0[&Action::Left], KeyCode::KeyF);
    }

    #[test]
    fn controller_buttons_can_be_rebound_by_pressing_them() {
        let mut r = Rig::new(2);
        for _ in 0..4 {
            r.frame(go(|i| i.down = true), None);
        }
        r.frame(go(|i| i.confirm = true), None);
        assert_eq!(r.screen.capturing, Some(Action::Jump));
        let press = |r: &mut Rig, b| {
            r.ui.begin(1920, 1080);
            // The same press also arrives as "back" on a Nintendo pad.
            let i = go(|i| (i.back, i.pad) = (true, true));
            r.screen.draw(&mut r.ui, &i, None, Some(b), &mut r.s, 0.2)
        };
        let res = press(&mut r, PadButton::East);
        assert!(res.changed && !res.close);
        assert_eq!(r.s.controller.buttons[&Action::Jump], PadButton::East);
        r.frame(go(|i| i.confirm = true), None);
        let res = press(&mut r, PadButton::Start);
        assert!(!res.changed && !res.close, "Start only cancels");
        assert!(!r.screen.is_capturing());
    }

    #[test]
    fn controller_layout_cycles_through_every_choice() {
        let mut r = Rig::new(2);
        for _ in 0..LAYOUT_ROW {
            r.frame(go(|i| i.down = true), None);
        }
        let mut seen = vec![r.s.controller.layout];
        for _ in 0..3 {
            r.frame(go(|i| i.right = true), None);
            seen.push(r.s.controller.layout);
        }
        assert_eq!(seen, LayoutChoice::ALL);
        r.frame(go(|i| i.down = true), None);
        r.frame(go(|i| i.right = true), None);
        assert_eq!(r.s.controller.dpad, DpadUse::Turn);
    }

    #[test]
    fn back_closes_and_tabs_switch_from_the_strip() {
        let mut r = Rig::new(0);
        assert!(r.frame(go(|i| i.back = true), None).close);
        r.frame(go(|i| i.up = true), None);
        assert_eq!(r.screen.menu.focus, 0);
        r.frame(go(|i| i.right = true), None);
        assert_eq!(r.screen.tab, Tab::Audio);
        r.frame(go(|i| i.right = true), None);
        assert_eq!(r.screen.tab, Tab::Controls);
    }

    #[test]
    fn sliders_follow_a_drag() {
        let mut r = Rig::new(1);
        let start = go(|i| {
            i.mouse = (1920.0 * 0.5 + 10.0 + 165.0, 344.0 + 38.0);
            i.clicked = true;
            i.mouse_held = true;
        });
        r.frame(start, None);
        assert!(
            (r.s.audio.master - 0.5).abs() < 0.03,
            "{}",
            r.s.audio.master
        );
        let far = UiInput {
            mouse: (5000.0, 0.0),
            clicked: false,
            ..start
        };
        r.frame(far, None);
        assert_eq!(r.s.audio.master, 1.0);
    }
}
