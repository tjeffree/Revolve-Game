//! In-game telemetry: hull pips, dash runes and an altimeter. Kept to the
//! screen edges and quiet until something changes.

use crate::engine::ui::{Align, FontId, Rect, UiBatch};
use crate::game::loadout::Offer;
use crate::game::player::Tech;
use crate::game::world::World;
use crate::math::damp;
use crate::ui::icons::sigil;
use crate::ui::{
    AMBER, CYAN, DIM, GOLD, INK, IRON, MUTED, PALE_GOLD, PLATE_LOW, PLATE_TOP, RED, TEXT, metres,
    rule,
};

#[derive(Debug, Clone)]
struct Toast {
    title: String,
    line: String,
    age: f32,
}

#[derive(Debug, Default)]
pub struct Hud {
    /// Recently lost hull, shown as a fading red pip.
    lost: f32,
    last_hull: i32,
    altitude: f32,
    toasts: Vec<Toast>,
    age: f32,
}

const TOAST_TIME: f32 = 4.6;

impl Hud {
    pub fn new(w: &World) -> Self {
        Self {
            last_hull: w.hull,
            altitude: w.altitude(),
            ..Default::default()
        }
    }

    pub fn toast(&mut self, title: impl Into<String>, line: impl Into<String>) {
        self.toasts.push(Toast {
            title: title.into(),
            line: line.into(),
            age: 0.0,
        });
    }

    pub fn update(&mut self, w: &World, dt: f32) {
        self.age += dt;
        if w.hull < self.last_hull {
            self.lost = 1.0;
        }
        self.last_hull = w.hull;
        self.lost = (self.lost - dt * 1.4).max(0.0);
        self.altitude = damp(self.altitude, w.altitude(), 9.0, dt);
        // Toasts queue: only the front one ages.
        if let Some(t) = self.toasts.first_mut() {
            t.age += dt;
            if t.age > TOAST_TIME {
                self.toasts.remove(0);
            }
        }
    }

    /// `interact` is the label of the interact key on the active device.
    pub fn draw(&self, ui: &mut UiBatch, w: &World, interact: &str) {
        let show = (self.age * 2.0).min(1.0);
        ui.opacity = show;
        self.hull(ui, w);
        self.charges(ui, w);
        self.altimeter(ui, w);
        self.arsenal(ui, w);
        ui.opacity = 1.0;
        if w.shrine_in_reach().is_some() {
            prompt(ui, interact, "Commune with the shrine");
        } else if w.door_in_reach() {
            prompt(ui, interact, "Walk through the crypt");
        }
        self.draw_toast(ui);
        self.warning(ui, w);
    }

    fn hull(&self, ui: &mut UiBatch, w: &World) {
        let n = w.max_hull;
        let r = Rect::new(44.0, 40.0, 58.0 + n as f32 * 40.0, 64.0);
        ui.panel(
            r,
            PLATE_TOP.alpha(0.82),
            PLATE_LOW.alpha(0.86),
            IRON,
            2.0,
            16.0,
        );
        let critical = w.hull == 1;
        let beat = if critical {
            0.5 + 0.5 * (self.age * 7.0).sin()
        } else {
            0.0
        };
        for i in 0..n {
            let (x, y) = (r.x + 48.0 + i as f32 * 40.0, r.y + 32.0);
            if i < w.hull {
                let c = AMBER.mix(RED, if critical { 0.5 + 0.5 * beat } else { 0.0 });
                ui.glow(
                    Rect::new(x - 22.0, y - 26.0, 44.0, 52.0),
                    c.alpha(0.35 + 0.3 * beat),
                );
                ui.diamond(x, y, 13.0, 19.0, c, PALE_GOLD, 2.0);
            } else {
                ui.diamond(x, y, 13.0, 19.0, INK, DIM, 2.0);
                if i == w.hull && self.lost > 0.0 {
                    let k = 1.0 + (1.0 - self.lost) * 0.8;
                    let c = RED.alpha(self.lost);
                    ui.diamond(x, y, 13.0 * k, 19.0 * k, c, PALE_GOLD.alpha(self.lost), 2.0);
                }
            }
        }
    }

    fn charges(&self, ui: &mut UiBatch, w: &World) {
        let (mut x, y) = (66.0, 134.0);
        for i in 0..w.player.max_dashes(&w.tech) {
            let ready = i < w.player.dash_charges;
            let (c, e) = if ready { (CYAN, TEXT) } else { (INK, DIM) };
            if ready {
                ui.glow(Rect::new(x - 18.0, y - 18.0, 36.0, 36.0), CYAN.alpha(0.35));
            }
            // Twin chevrons.
            for k in [0.0, 9.0] {
                ui.line(
                    x - 6.0 + k,
                    y - 9.0,
                    x + 2.0 + k,
                    y,
                    3.4,
                    if ready { c } else { e },
                );
                ui.line(
                    x - 6.0 + k,
                    y + 9.0,
                    x + 2.0 + k,
                    y,
                    3.4,
                    if ready { c } else { e },
                );
            }
            x += 40.0;
        }
        if w.tech.has(Tech::Grapple) {
            let ready = w.player.swing.is_none();
            let c = if ready { CYAN } else { DIM };
            ui.ring(x + 6.0, y - 5.0, 8.0, 3.0, 0.0, 1.0, c);
            ui.ring(x + 6.0, y + 5.0, 9.0, 3.2, 1.4, 0.62, c);
        }
    }

    /// Vertical gauge of the whole stratum: you, the hazard and the shrines.
    fn altimeter(&self, ui: &mut UiBatch, w: &World) {
        let x = ui.width - 78.0;
        let (top, bottom) = (150.0, 850.0);
        let at = |y: f32| bottom - (bottom - top) * (y / w.stage.height).clamp(0.0, 1.0);
        ui.panel(
            Rect::new(x - 5.0, top - 14.0, 10.0, bottom - top + 28.0),
            PLATE_TOP.alpha(0.85),
            PLATE_LOW.alpha(0.85),
            IRON.alpha(0.8),
            1.5,
            4.0,
        );
        for i in 0..=20 {
            let y = top + (bottom - top) * i as f32 / 20.0;
            let long = i % 5 == 0;
            let l = if long { 16.0 } else { 8.0 };
            let c = if long { MUTED } else { DIM };
            ui.line(x + 10.0, y, x + 10.0 + l, y, 1.5, c);
        }
        // Rising hazard fills from below.
        let hy = at(w.rising_y);
        if w.rising_y > 0.0 {
            let fill = Rect::new(x - 3.0, hy, 6.0, bottom - hy);
            ui.gradient(fill, AMBER, RED.alpha(0.6));
            ui.glow(Rect::new(x - 26.0, hy - 14.0, 52.0, 28.0), AMBER.alpha(0.5));
        }
        for (s, state) in w.stage.shrines.iter().zip(&w.shrines) {
            let c = if state.used { DIM } else { CYAN };
            ui.diamond(x, at(s.y), 7.0, 7.0, INK, c, 1.8);
        }
        ui.diamond(x, at(w.stage.height), 10.0, 10.0, GOLD, PALE_GOLD, 1.5);
        let py = at(w.player.body.y);
        ui.line(x - 34.0, py, x - 12.0, py, 2.5, PALE_GOLD);
        ui.diamond(x, py, 9.0, 9.0, PALE_GOLD, INK, 1.5);

        let s = metres(self.altitude);
        let a = Align::Right;
        ui.text_shadow(
            FontId::Body,
            40.0,
            0.5,
            ui.width - 48.0,
            916.0,
            a,
            PALE_GOLD,
            &s,
        );
        ui.text_shadow(
            FontId::Body,
            19.0,
            4.0,
            ui.width - 48.0,
            942.0,
            a,
            MUTED,
            "ALTITUDE",
        );
    }

    /// Blade, relic gun with its cells, then passive relics.
    fn arsenal(&self, ui: &mut UiBatch, w: &World) {
        let y = 1006.0;
        let slot = |ui: &mut UiBatch, x: f32, o: Offer, r: f32, lit: bool| {
            let b = Rect::new(x - r, y - r, r * 2.0, r * 2.0);
            let edge = if lit { GOLD } else { IRON };
            ui.panel(
                b,
                PLATE_TOP.alpha(0.84),
                PLATE_LOW.alpha(0.88),
                edge.alpha(0.9),
                1.8,
                r * 0.34,
            );
            sigil(ui, o, x, y, r * 0.56, if lit { PALE_GOLD } else { MUTED });
        };
        slot(
            ui,
            80.0,
            Offer::Blade(w.loadout.blade),
            36.0,
            w.fight.swing.is_some(),
        );
        let st = w.loadout.gun.stats();
        slot(
            ui,
            162.0,
            Offer::Gun(w.loadout.gun),
            36.0,
            w.fight.ammo >= st.cost,
        );
        for i in 0..w.loadout.max_ammo() as i32 {
            let fill = (w.fight.ammo - i as f32).clamp(0.0, 1.0);
            let r = Rect::new(210.0 + i as f32 * 13.0, y - 26.0, 8.0, 52.0);
            ui.panel(r, INK, INK, IRON.alpha(0.8), 1.2, 2.0);
            let h = (r.h - 4.0) * fill;
            let c = if fill >= 1.0 {
                CYAN
            } else {
                CYAN.mix(DIM, 0.55)
            };
            ui.rect(Rect::new(r.x + 2.0, r.y + r.h - 2.0 - h, r.w - 4.0, h), c);
        }
        for (i, r) in w.loadout.relics.iter().enumerate() {
            let x = 318.0 + i as f32 * 54.0;
            slot(ui, x, Offer::Relic(*r), 23.0, true);
        }
    }

    fn draw_toast(&self, ui: &mut UiBatch) {
        let Some(t) = self.toasts.first() else { return };
        let a = (t.age * 2.5).min(1.0) * ((TOAST_TIME - t.age) * 1.8).clamp(0.0, 1.0);
        let cx = ui.width * 0.5;
        let y = 104.0 - (1.0 - a) * 12.0;
        ui.glow(
            Rect::new(cx - 540.0, y - 100.0, 1080.0, 210.0),
            INK.alpha(0.90 * a),
        );
        let c = PALE_GOLD.alpha(a);
        ui.text_shadow(FontId::Title, 40.0, 6.0, cx, y, Align::Center, c, &t.title);
        rule(ui, cx, y + 20.0, 230.0 * a, a);
        let c = TEXT.alpha(a);
        ui.text_shadow(
            FontId::Body,
            25.0,
            1.2,
            cx,
            y + 52.0,
            Align::Center,
            c,
            &t.line,
        );
    }

    /// Edge glow when the hazard is close beneath.
    fn warning(&self, ui: &mut UiBatch, w: &World) {
        let gap = w.player.body.y - w.rising_y;
        let k = (1.0 - gap / 9.0).clamp(0.0, 1.0);
        if k > 0.0 && w.time > w.stage.def.rising.delay {
            let a = k * (0.75 + 0.25 * (self.age * 6.0).sin());
            let r = Rect::new(-200.0, 900.0, ui.width + 400.0, 420.0);
            ui.glow(r, RED.mix(AMBER, 0.5).alpha(0.55 * a));
        }
    }
}

/// Key prompt near the bottom centre.
fn prompt(ui: &mut UiBatch, key: &str, what: &str) {
    let cx = ui.width * 0.5;
    let y = 806.0;
    let tw = ui.measure(FontId::Body, 30.0, 0.5, what);
    let kw = ui.measure(FontId::Body, 28.0, 0.0, key) + 28.0;
    let x = cx - (tw + kw + 18.0) * 0.5;
    ui.glow(
        Rect::new(x - 90.0, y - 70.0, tw + kw + 198.0, 130.0),
        INK.alpha(0.85),
    );
    let r = Rect::new(x, y - 29.0, kw, 40.0);
    ui.panel(r, PLATE_TOP, PLATE_LOW, GOLD, 2.0, 8.0);
    ui.text(
        FontId::Body,
        28.0,
        0.0,
        x + kw * 0.5,
        y,
        Align::Center,
        PALE_GOLD,
        key,
    );
    ui.text_shadow(
        FontId::Body,
        30.0,
        0.5,
        x + kw + 18.0,
        y,
        Align::Left,
        TEXT,
        what,
    );
}
