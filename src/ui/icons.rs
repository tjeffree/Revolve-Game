//! Line-art sigils for weapons and relics, built from the UI's own shapes.

use crate::engine::ui::{Rect, Rgba, UiBatch};
use crate::game::loadout::{Blade, Gun, Offer, Relic};
use crate::ui::INK;

/// Draw the sigil for `o` inside a circle of radius `s`.
pub fn sigil(ui: &mut UiBatch, o: Offer, cx: f32, cy: f32, s: f32, c: Rgba) {
    let w = (s * 0.11).max(1.6);
    // Points are given in unit space, y down.
    let lines = |ui: &mut UiBatch, pts: &[(f32, f32)], k: f32| {
        for p in pts.windows(2) {
            let ((x0, y0), (x1, y1)) = (p[0], p[1]);
            ui.line(cx + x0 * s, cy + y0 * s, cx + x1 * s, cy + y1 * s, w * k, c);
        }
    };
    let bolt = [(0.12, -0.8), (-0.32, 0.08), (0.14, 0.02), (-0.14, 0.8)];
    match o {
        Offer::Blade(b) => match b {
            Blade::HunterSword => {
                lines(ui, &[(-0.62, 0.62), (0.68, -0.68)], 1.3);
                lines(ui, &[(-0.55, 0.12), (-0.12, 0.55)], 1.0);
            }
            Blade::HalberdSaw => {
                lines(ui, &[(-0.7, 0.7), (0.2, -0.2)], 1.2);
                ui.gear(cx + 0.32 * s, cy - 0.32 * s, s * 0.46, 9.0, 0.34, 0.3, c);
            }
            Blade::PneumaticRapier => {
                lines(ui, &[(-0.7, 0.7), (0.76, -0.76)], 0.7);
                ui.ring(cx - 0.36 * s, cy + 0.36 * s, s * 0.26, w * 0.9, 0.0, 1.0, c);
            }
            Blade::ThermalGreatsword => {
                lines(ui, &[(-0.34, 0.34), (0.62, -0.62)], 3.0);
                lines(ui, &[(-0.72, 0.72), (-0.34, 0.34)], 1.1);
                lines(ui, &[(-0.68, 0.10), (-0.10, 0.68)], 1.2);
            }
        },
        Offer::Gun(g) => match g {
            Gun::BoltCaster => {
                ui.diamond(cx + 0.28 * s, cy, s * 0.42, s * 0.24, c, c, 0.0);
                lines(ui, &[(-0.8, 0.0), (-0.12, 0.0)], 1.0);
                lines(ui, &[(-0.6, -0.3), (-0.2, -0.3)], 0.8);
                lines(ui, &[(-0.6, 0.3), (-0.2, 0.3)], 0.8);
            }
            Gun::CrossbowRailgun => {
                ui.ring(cx - 0.42 * s, cy, s * 0.72, w, 0.35, 0.39, c);
                lines(ui, &[(-0.8, 0.0), (0.84, 0.0)], 0.9);
                lines(ui, &[(0.56, -0.22), (0.84, 0.0), (0.56, 0.22)], 0.9);
            }
            Gun::AlchemicalFlak => {
                for a in [-0.62f32, -0.31, 0.0, 0.31, 0.62] {
                    let (x, y) = (a.cos(), a.sin());
                    lines(
                        ui,
                        &[(-0.7 + x * 0.35, y * 0.35), (-0.7 + x * 1.25, y * 1.25)],
                        0.9,
                    );
                }
                ui.diamond(cx - 0.66 * s, cy, s * 0.2, s * 0.2, c, c, 0.0);
            }
            Gun::ArcThrower => lines(ui, &bolt, 1.3),
        },
        Offer::Relic(r) => match r {
            Relic::VampiricOil => {
                lines(ui, &[(0.0, -0.8), (-0.42, 0.12)], 0.9);
                lines(ui, &[(0.0, -0.8), (0.42, 0.12)], 0.9);
                ui.ring(cx, cy + 0.26 * s, s * 0.46, w, 1.9, 0.62, c);
                ui.diamond(cx, cy + 0.28 * s, s * 0.17, s * 0.22, c, c, 0.0);
            }
            Relic::AetherCapacitor => {
                lines(ui, &[(-0.8, 0.0), (-0.2, 0.0)], 0.9);
                lines(ui, &[(0.2, 0.0), (0.8, 0.0)], 0.9);
                lines(ui, &[(-0.2, -0.62), (-0.2, 0.62)], 1.2);
                lines(ui, &[(0.2, -0.62), (0.2, 0.62)], 1.2);
            }
            Relic::HeavyBallast => {
                lines(
                    ui,
                    &[
                        (-0.34, -0.52),
                        (0.34, -0.52),
                        (0.6, 0.34),
                        (-0.6, 0.34),
                        (-0.34, -0.52),
                    ],
                    1.0,
                );
                lines(ui, &[(-0.8, 0.68), (0.8, 0.68)], 1.0);
            }
            Relic::ReinforcedHull => {
                lines(
                    ui,
                    &[
                        (-0.56, -0.58),
                        (0.56, -0.58),
                        (0.52, 0.16),
                        (0.0, 0.76),
                        (-0.52, 0.16),
                        (-0.56, -0.58),
                    ],
                    1.0,
                );
                lines(ui, &[(0.0, -0.28), (0.0, 0.28)], 1.0);
                lines(ui, &[(-0.28, 0.0), (0.28, 0.0)], 1.0);
            }
            Relic::CoolantSigil => {
                for i in 0..3 {
                    let a = std::f32::consts::PI * i as f32 / 3.0;
                    let (x, y) = (a.sin() * 0.78, a.cos() * 0.78);
                    lines(ui, &[(-x, -y), (x, y)], 0.8);
                }
                ui.ring(cx, cy, s * 0.36, w * 0.8, 0.0, 1.0, c);
            }
            Relic::ThornedPauldrons => {
                ui.ring(cx, cy + 0.2 * s, s * 0.52, w, 4.6, 0.52, c);
                for a in [-0.9f32, -0.3, 0.3, 0.9] {
                    let (x, y) = (a.sin(), -a.cos());
                    lines(
                        ui,
                        &[(x * 0.5, 0.2 + y * 0.5), (x * 0.95, 0.2 + y * 0.95)],
                        0.9,
                    );
                }
            }
            Relic::ExecutionersGear => {
                ui.gear(cx, cy, s * 0.72, 10.0, 0.56, 0.2, c);
                ui.rect(
                    Rect::new(cx - w * 0.6, cy - s * 0.95, w * 1.2, s * 1.9),
                    INK,
                );
                lines(ui, &[(0.0, -0.9), (0.0, 0.9)], 0.8);
            }
            Relic::Stormglass => {
                lines(
                    ui,
                    &[
                        (-0.46, -0.74),
                        (0.46, -0.74),
                        (-0.46, 0.74),
                        (0.46, 0.74),
                        (-0.46, -0.74),
                    ],
                    0.9,
                );
                ui.diamond(cx, cy + 0.48 * s, s * 0.18, s * 0.18, c, c, 0.0);
            }
            Relic::BellringersCuff => {
                lines(
                    ui,
                    &[(-0.62, 0.42), (-0.36, 0.1), (-0.3, -0.4), (0.0, -0.66)],
                    1.0,
                );
                lines(
                    ui,
                    &[(0.62, 0.42), (0.36, 0.1), (0.3, -0.4), (0.0, -0.66)],
                    1.0,
                );
                lines(ui, &[(-0.7, 0.42), (0.7, 0.42)], 1.0);
                ui.diamond(cx, cy + 0.64 * s, s * 0.14, s * 0.14, c, c, 0.0);
            }
            Relic::GlaziersEye => {
                lines(
                    ui,
                    &[
                        (-0.84, 0.0),
                        (0.0, -0.5),
                        (0.84, 0.0),
                        (0.0, 0.5),
                        (-0.84, 0.0),
                    ],
                    0.9,
                );
                ui.diamond(cx, cy, s * 0.26, s * 0.26, c, c, 0.0);
                lines(ui, &[(0.0, -0.9), (0.0, -0.5)], 0.7);
                lines(ui, &[(0.0, 0.5), (0.0, 0.9)], 0.7);
            }
            Relic::ConductorLinks => {
                ui.ring(cx - 0.3 * s, cy - 0.34 * s, s * 0.34, w, 0.0, 1.0, c);
                ui.ring(cx + 0.12 * s, cy + 0.06 * s, s * 0.34, w, 0.0, 1.0, c);
                lines(
                    ui,
                    &[(0.42, 0.18), (0.2, 0.52), (0.52, 0.5), (0.3, 0.9)],
                    0.9,
                );
            }
            Relic::WreckersSeal => {
                lines(ui, &[(-0.7, -0.6), (0.7, -0.6)], 1.0);
                lines(ui, &[(-0.7, -0.6), (-0.7, 0.1), (-0.3, 0.3)], 1.0);
                lines(ui, &[(0.7, -0.6), (0.7, 0.0), (0.36, 0.2)], 1.0);
                lines(
                    ui,
                    &[(0.0, -0.6), (-0.16, -0.1), (0.14, 0.12), (0.0, 0.76)],
                    1.1,
                );
            }
            Relic::MillstoneKey => {
                ui.gear(cx, cy - 0.28 * s, s * 0.5, 9.0, 0.5, 0.2, c);
                lines(ui, &[(0.0, 0.2), (0.0, 0.88)], 1.2);
                lines(ui, &[(0.0, 0.56), (0.3, 0.56)], 1.0);
                lines(ui, &[(0.0, 0.84), (0.38, 0.84)], 1.0);
            }
            Relic::CometCore => {
                ui.ring(cx, cy, s * 0.74, w * 0.9, 0.4, 0.78, c);
                ui.diamond(cx + 0.66 * s, cy + 0.2 * s, s * 0.24, s * 0.24, c, c, 0.0);
                lines(ui, &[(-0.16, 0.0), (0.16, 0.0)], 1.0);
                lines(ui, &[(0.0, -0.16), (0.0, 0.16)], 1.0);
            }
            Relic::BoilerHeart => {
                ui.ring(cx, cy + 0.12 * s, s * 0.52, w, 0.0, 1.0, c);
                ui.diamond(cx, cy + 0.12 * s, s * 0.2, s * 0.26, c, c, 0.0);
                for x in [-0.34f32, 0.0, 0.34] {
                    lines(ui, &[(x, -0.56), (x * 1.3, -0.9)], 0.9);
                }
            }
        },
    }
}
