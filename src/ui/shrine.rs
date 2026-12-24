//! The shrine: three weapon or relic cards, or a repair.

use crate::engine::ui::{Align, FontId, Rect, UiBatch};
use crate::game::loadout::{Loadout, Offer};
use crate::ui::icons::sigil;
use crate::ui::{
    AMBER, CYAN, GOLD, INK, IRON, MUTED, Menu, PALE_GOLD, PLATE_LOW, PLATE_TOP, PadHint, TEXT,
    UiInput, button, heading, hints, rule,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Take(Offer),
    Repair,
    Leave,
}

pub fn draw(
    ui: &mut UiBatch,
    m: &mut Menu,
    input: &UiInput,
    offers: &[Offer],
    loadout: &Loadout,
    hull: (i32, i32),
    dt: f32,
) -> Option<Pick> {
    let n = offers.len();
    // Cards run left to right with the repair plate beneath them.
    let mut nav = *input;
    nav.up = input.left || input.up;
    nav.down = input.right || input.down;
    if input.down && m.focus < n {
        (nav.down, nav.up) = (false, false);
        m.focus = n;
    } else if input.up && m.focus == n && n > 0 {
        (nav.down, nav.up) = (false, false);
        m.focus = n / 2;
    }
    let hurt = hull.0 < hull.1;
    let mut enabled = vec![true; n];
    enabled.push(hurt || n == 0);
    m.begin(&nav, &enabled, dt);

    let e = m.enter(0);
    ui.rect(Rect::new(0.0, 0.0, ui.width, 1080.0), INK.alpha(0.70 * e));
    let cx = ui.width * 0.5;
    ui.glow(
        Rect::new(cx - 900.0, 120.0, 1800.0, 860.0),
        CYAN.alpha(0.07 * e),
    );
    heading(ui, cx, 188.0, 52.0, "ARMORY SHRINE", e);
    let line = "Take one. The tower keeps the rest.";
    ui.text(
        FontId::Body,
        27.0,
        1.0,
        cx,
        232.0,
        Align::Center,
        MUTED.alpha(e),
        line,
    );
    rule(ui, cx, 262.0, 360.0, e);

    let mut out = None;
    let (w, gap) = (400.0, 34.0);
    let x0 = cx - (w * n as f32 + gap * (n as f32 - 1.0)) * 0.5;
    for (i, o) in offers.iter().enumerate() {
        let (h, k) = (m.heat(i), m.enter(i + 1));
        let r = Rect::new(
            x0 + i as f32 * (w + gap),
            306.0 - 16.0 * h + (1.0 - k) * 60.0,
            w,
            506.0,
        );
        if m.hit(input, i, &r, true) {
            out = Some(Pick::Take(*o));
        }
        let mid = r.x + w * 0.5;
        if h > 0.02 {
            ui.glow(
                Rect::new(r.x - 80.0, r.y - 70.0, w + 160.0, r.h + 140.0),
                AMBER.alpha(0.26 * h),
            );
        }
        let edge = IRON.mix(GOLD, h).alpha(k);
        ui.panel(
            r,
            PLATE_TOP.alpha(0.97 * k),
            PLATE_LOW.alpha(0.98 * k),
            edge,
            2.0 + h,
            24.0,
        );
        let c = CYAN.mix(GOLD, 0.25).alpha(k);
        ui.text(
            FontId::Body,
            20.0,
            4.0,
            mid,
            r.y + 46.0,
            Align::Center,
            c,
            o.category(),
        );

        // Sigil in a turning ring.
        let cy = r.y + 148.0;
        ui.gear(
            mid,
            cy,
            82.0,
            18.0,
            0.86,
            m.age * (0.2 + 0.6 * h),
            edge.alpha(0.7),
        );
        ui.ring(mid, cy, 66.0, 2.0, 0.0, 1.0, edge);
        ui.glow(
            Rect::new(mid - 70.0, cy - 70.0, 140.0, 140.0),
            AMBER.alpha(0.18 + 0.25 * h),
        );
        sigil(ui, *o, mid, cy, 40.0, PALE_GOLD.alpha(k));

        let lines = ui.wrap(FontId::Title, 30.0, w - 50.0, o.name());
        for (j, l) in lines.iter().enumerate() {
            let y = r.y + 274.0 + j as f32 * 36.0;
            ui.text(
                FontId::Title,
                30.0,
                1.0,
                mid,
                y,
                Align::Center,
                PALE_GOLD.alpha(k),
                l,
            );
        }
        let top = r.y + 274.0 + lines.len() as f32 * 36.0 + 8.0;
        for (j, l) in ui
            .wrap(FontId::Body, 25.0, w - 64.0, o.describe())
            .iter()
            .enumerate()
        {
            let y = top + j as f32 * 31.0;
            ui.text(
                FontId::Body,
                25.0,
                0.3,
                mid,
                y,
                Align::Center,
                TEXT.alpha(k),
                l,
            );
        }
        // Weapons replace what is in hand; say so before the player commits.
        let swaps = match o {
            Offer::Blade(_) => Some(Offer::Blade(loadout.blade).name()),
            Offer::Gun(_) => Some(Offer::Gun(loadout.gun).name()),
            Offer::Relic(_) => None,
        };
        if let Some(old) = swaps {
            let s = format!("Replaces {old}");
            let y = r.y + r.h - 28.0;
            ui.text(
                FontId::Body,
                21.0,
                0.3,
                mid,
                y,
                Align::Center,
                MUTED.alpha(k),
                &s,
            );
        }
    }
    let label = if hurt {
        format!("Repair Hull  {} / {}", hull.0, hull.1)
    } else {
        "Hull Intact".to_string()
    };
    if button(ui, m, input, n, (cx, 896.0), 34.0, true, &label, enabled[n]) {
        out = Some(if hurt { Pick::Repair } else { Pick::Leave });
    }
    if input.back && m.age > 0.12 {
        out = Some(Pick::Leave);
    }
    hints(
        ui,
        input,
        &[
            ("A/D", PadHint::Stick, "Choose"),
            ("Enter", PadHint::Confirm, "Take"),
            ("Esc", PadHint::Back, "Decide later"),
        ],
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::loadout::{Gun, Relic};

    const OFFERS: [Offer; 3] = [
        Offer::Relic(Relic::Stormglass),
        Offer::Gun(Gun::ArcThrower),
        Offer::Relic(Relic::CoolantSigil),
    ];

    fn drive(hull: (i32, i32), moves: &[fn(&mut UiInput)]) -> Option<Pick> {
        let (mut ui, mut m) = (UiBatch::default(), Menu::default());
        ui.begin(1920, 1080);
        let l = Loadout::default();
        let mut last = draw(&mut ui, &mut m, &UiInput::default(), &OFFERS, &l, hull, 0.3);
        for f in moves {
            let mut i = UiInput {
                mouse: (-9.0, -9.0),
                ..Default::default()
            };
            f(&mut i);
            last = draw(&mut ui, &mut m, &i, &OFFERS, &l, hull, 0.3);
        }
        last
    }

    #[test]
    fn cards_navigate_sideways_and_repair_is_below() {
        let ok: fn(&mut UiInput) = |i| i.confirm = true;
        let right: fn(&mut UiInput) = |i| i.right = true;
        let down: fn(&mut UiInput) = |i| i.down = true;
        let up: fn(&mut UiInput) = |i| i.up = true;
        assert_eq!(drive((5, 5), &[ok]), Some(Pick::Take(OFFERS[0])));
        assert_eq!(drive((5, 5), &[right, ok]), Some(Pick::Take(OFFERS[1])));
        assert_eq!(drive((2, 5), &[down, ok]), Some(Pick::Repair));
        assert_eq!(drive((2, 5), &[down, up, ok]), Some(Pick::Take(OFFERS[1])));
        // With a full hull there is nothing to repair, so focus stays on cards.
        assert!(matches!(drive((5, 5), &[down, ok]), Some(Pick::Take(_))));
        assert_eq!(drive((5, 5), &[|i| i.back = true]), Some(Pick::Leave));
    }
}
