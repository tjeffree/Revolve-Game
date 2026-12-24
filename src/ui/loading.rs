//! Loading screen: obsidian void, a turning sigil that fills as the stratum is
//! forged, and a fragment of lore.

use crate::engine::ui::{Align, FontId, Rect, UiBatch};
use crate::game::player::Tech;
use crate::ui::{
    AMBER, CYAN, DIM, GOLD, INK, IRON, MUTED, PALE_GOLD, PLATE_LOW, TEXT, metres, rule,
};

#[derive(Debug, Clone, Default)]
pub struct LoadingInfo {
    pub numeral: String,
    pub name: String,
    pub altitude: (f32, f32),
    pub lore: String,
    pub unlocks: Vec<Tech>,
}

/// `progress` is the true fraction of work finished, already smoothed.
pub fn draw(ui: &mut UiBatch, info: Option<&LoadingInfo>, progress: f32, time: f32) {
    let (w, h) = (ui.width, 1080.0);
    ui.gradient(Rect::new(0.0, 0.0, w, h), INK, PLATE_LOW);
    ui.glow(
        Rect::new(w * 0.5 - 700.0, 40.0, 1400.0, 820.0),
        AMBER.alpha(0.055),
    );
    let (cx, cy) = (w * 0.5, 372.0);
    sigil(ui, cx, cy, progress, time);

    let pct = format!("{:.0}", progress * 100.0);
    let Some(info) = info else {
        // First boot: only the engine itself is waking.
        ui.text(
            FontId::Title,
            40.0,
            0.0,
            cx,
            cy + 14.0,
            Align::Center,
            PALE_GOLD,
            &pct,
        );
        let s = "WAKING THE TOWER";
        ui.text(FontId::Body, 26.0, 9.0, cx, 700.0, Align::Center, MUTED, s);
        return;
    };
    ui.text(
        FontId::Title,
        92.0,
        2.0,
        cx,
        cy + 32.0,
        Align::Center,
        PALE_GOLD,
        &info.numeral,
    );

    let title = info.name.to_uppercase();
    ui.text_shadow(
        FontId::Title,
        66.0,
        9.0,
        cx,
        700.0,
        Align::Center,
        PALE_GOLD,
        &title,
    );
    rule(ui, cx, 732.0, 330.0, 1.0);

    // Altitude counts up as the stratum loads, like a climbing altimeter.
    let (a, b) = info.altitude;
    let now = a + (b - a) * progress;
    let band = format!("ALTITUDE  {}  /  {}", metres(now), metres(b));
    ui.text(
        FontId::Body,
        27.0,
        4.0,
        cx,
        776.0,
        Align::Center,
        TEXT,
        &band,
    );

    if !info.unlocks.is_empty() {
        let names: Vec<_> = info
            .unlocks
            .iter()
            .map(|t| t.name().to_uppercase())
            .collect();
        let s = format!("TECH UNSEALED:  {}", names.join("  +  "));
        ui.text(FontId::Body, 26.0, 3.0, cx, 826.0, Align::Center, CYAN, &s);
    }
    for (i, line) in ui
        .wrap(FontId::Body, 28.0, 860.0, &info.lore)
        .iter()
        .enumerate()
    {
        let y = 890.0 + i as f32 * 36.0;
        ui.text(FontId::Body, 28.0, 0.4, cx, y, Align::Center, MUTED, line);
    }
    let r = Rect::new(cx - 260.0, 1012.0, 520.0, 4.0);
    ui.rect(r, DIM.alpha(0.5));
    ui.rect(Rect::new(r.x, r.y, r.w * progress, r.h), GOLD);
    ui.diamond(
        r.x + r.w * progress,
        r.y + 2.0,
        8.0,
        8.0,
        PALE_GOLD,
        GOLD,
        1.0,
    );
}

/// Three meshing rings around a progress arc.
fn sigil(ui: &mut UiBatch, cx: f32, cy: f32, progress: f32, time: f32) {
    let turn = time * 0.35 + progress * 2.2;
    ui.gear(cx, cy, 226.0, 28.0, 0.80, turn, IRON.alpha(0.55));
    ui.ring(cx, cy, 176.0, 2.0, 0.0, 1.0, GOLD.alpha(0.35));
    ui.ring(cx, cy, 166.0, 13.0, 0.0, 1.0, DIM.alpha(0.45));
    ui.ring(cx, cy, 166.0, 13.0, 0.0, progress, AMBER);
    ui.ring(cx, cy, 142.0, 1.5, 0.0, 1.0, GOLD.alpha(0.45));
    for i in 0..12 {
        let a = std::f32::consts::TAU * i as f32 / 12.0;
        let (s, c) = a.sin_cos();
        let lit = progress * 12.0 > i as f32;
        let col = if lit { PALE_GOLD } else { DIM };
        ui.line(
            cx + s * 180.0,
            cy - c * 180.0,
            cx + s * 193.0,
            cy - c * 193.0,
            2.5,
            col,
        );
    }
    // Two small gears driven by the large one.
    for (dx, dy, r, teeth) in [(-268.0, 128.0, 72.0, 9.0), (274.0, -112.0, 58.0, 7.0)] {
        let spin = -turn * 28.0 / teeth;
        ui.gear(cx + dx, cy + dy, r, teeth, 0.42, spin, IRON.alpha(0.42));
        ui.ring(cx + dx, cy + dy, r * 0.32, 2.0, 0.0, 1.0, GOLD.alpha(0.4));
    }
}
