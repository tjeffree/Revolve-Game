//! The game's icon: the hunter inside the cog that stands for the O of the
//! title. Windows shows icons at many sizes, and a whole figure turns to mush
//! at the small ones, so those get a portrait, and the smallest the cog alone
//! with the ember at its heart.
//!
//! The finished file is committed, because the build needs it before any of
//! this can run.

use super::body::Body;
use super::motion::Motion;
use super::{CANVAS, HeroPose, INK, ORIGIN, cape_root, clips, draw};
use crate::engine::pixel::{Canvas, P, Rgb8, hang};
use std::f32::consts::TAU;

const BRASS: [Rgb8; 5] = [
    [66, 38, 20],
    [104, 62, 24],
    [180, 122, 44],
    [238, 194, 94],
    [255, 238, 170],
];
/// Night at the top of the tower, down to the slag rising underneath.
const SKY: [Rgb8; 7] = [
    [16, 14, 28],
    [28, 20, 38],
    [52, 26, 40],
    [96, 36, 34],
    [158, 60, 30],
    [226, 108, 40],
    [255, 164, 74],
];
const SOCKET: Rgb8 = [58, 24, 26];
const EMBER: [Rgb8; 2] = [[255, 150, 50], [255, 226, 150]];

/// What is set in the middle of the cog.
enum Heart {
    /// The hunter, with his feet here. In a portrait the rim cuts him off
    /// below the middle.
    Hunter { feet: (i32, i32), portrait: bool },
    /// Half the width and height of a glowing stone.
    Ember(f32, f32),
}

/// One drawing, on a square of `side` pixels.
struct Design {
    side: usize,
    teeth: f32,
    /// How far the teeth stand out, and the width of the rim behind them.
    tooth: f32,
    rim: f32,
    heart: Heart,
    /// The sizes it is used at, as multiples of `side`.
    zooms: &'static [usize],
}

const fn ember(side: usize, teeth: f32, rim: f32, half: (f32, f32)) -> Design {
    Design {
        side,
        teeth,
        tooth: 2.0,
        rim,
        heart: Heart::Ember(half.0, half.1),
        zooms: &[1],
    }
}

const fn hunter_in(side: usize, cog: (f32, f32, f32), feet: (i32, i32)) -> Design {
    Design {
        side,
        teeth: cog.0,
        tooth: cog.1,
        rim: cog.2,
        heart: Heart::Hunter {
            feet,
            portrait: side < 48,
        },
        zooms: match side {
            64 => &[1, 2, 4],
            48 => &[1, 2],
            _ => &[1],
        },
    }
}

const DESIGNS: [Design; 7] = [
    ember(16, 8.0, 2.0, (2.2, 3.6)),
    ember(20, 8.0, 3.0, (3.4, 5.0)),
    ember(24, 10.0, 4.0, (4.0, 6.0)),
    hunter_in(32, (12.0, 3.0, 3.0), (19, 49)),
    hunter_in(40, (12.0, 4.0, 4.0), (23, 53)),
    hunter_in(48, (12.0, 4.0, 5.0), (23, 46)),
    hunter_in(64, (14.0, 5.0, 7.0), (33, 54)),
];

/// Braced on a wall, cape down one side and blade down the other, with the
/// relic hand out of sight.
fn hunter() -> Canvas {
    let p = HeroPose {
        sliding: true,
        airborne: true,
        vy: -3.0,
        sway: (0.0, 4.0),
        ..Default::default()
    };
    let mut d = Motion::still(&p);
    d.body = Body {
        off: (-0.2, 0.3),
        ..clips::WALL
    };
    let root = cape_root(&d.body);
    let cape: Vec<P> = (0..9)
        .map(|i| {
            let (x, y) = hang(root, -0.40, i as f32 * 3.4);
            (x, y + (i as f32 * 0.8).sin() * 0.8)
        })
        .collect();
    let mut c = Canvas::new(CANVAS.0, CANVAS.1, ORIGIN.0, ORIGIN.1);
    draw(&mut c, &p, &d, &cape);
    c
}

impl Design {
    /// Colours from the top left, row by row.
    fn paint(&self) -> Vec<[u8; 4]> {
        let n = self.side as i32;
        let mid = n as f32 / 2.0;
        let root = mid - 1.0 - self.tooth;
        let hole = root - self.rim;
        let spot = |x: i32, y: i32| (x as f32 + 0.5 - mid, y as f32 + 0.5 - mid);
        let cells = || (0..n).flat_map(|y| (0..n).map(move |x| (x, y)));
        let at = |x: i32, y: i32| (y * n + x) as usize;

        let mut px = vec![[0u8; 4]; self.side * self.side];
        for (x, y) in cells() {
            let (dx, dy) = spot(x, y);
            let r = dx.hypot(dy);
            let turn = (dx.atan2(-dy) / TAU * self.teeth).rem_euclid(1.0);
            let wide = 0.29 - 0.05 * (r - root) / self.tooth;
            let tooth = r <= root + self.tooth && turn.min(1.0 - turn) < wide;
            if r > root && !tooth {
                continue;
            }
            let c = if r >= hole {
                // Bevelled: the outer half faces out and the inner half in.
                let out = if r > (root + hole) / 2.0 { 1.0 } else { -1.0 };
                let lit = 0.55 + 0.38 * out * (-0.6 * dx - 0.75 * dy) / r;
                let lip = if r < hole + 1.0 { 0.25 } else { 0.0 };
                BRASS[((lit - lip) * 5.0).clamp(0.0, 4.0) as usize]
            } else if let Heart::Ember(w, h) = self.heart {
                match dx.abs() / w + dy.abs() / h {
                    k if k < 0.55 => EMBER[1],
                    k if k < 1.0 => EMBER[0],
                    _ => SOCKET,
                }
            } else {
                let far = dx.hypot(dy - hole * 0.55) / (hole * 1.35);
                SKY[((1.0 - far) * 7.4).clamp(0.0, 6.0) as usize]
            };
            px[at(x, y)] = [c[0], c[1], c[2], 255];
        }

        // A dark line round the cog keeps it clear of any background.
        let cog = px.clone();
        let solid =
            |x: i32, y: i32| (0..n).contains(&x) && (0..n).contains(&y) && cog[at(x, y)][3] > 0;
        for (x, y) in cells() {
            let beside = solid(x - 1, y) || solid(x + 1, y) || solid(x, y - 1) || solid(x, y + 1);
            if beside && !solid(x, y) {
                px[at(x, y)] = [INK[0], INK[1], INK[2], 255];
            }
        }

        if let Heart::Hunter { feet, portrait } = self.heart {
            let c = hunter();
            for (x, y) in cells() {
                let (dx, dy) = spot(x, y);
                let (cx, cy) = (x - feet.0 + c.ox, y - feet.1 + c.oy);
                let cut_off = portrait && dy > 0.0 && dx.hypot(dy) >= hole;
                if cut_off || cx < 0 || cy < 0 || cx >= c.w as i32 || cy >= c.h as i32 {
                    continue;
                }
                let p = c.px[cy as usize * c.w + cx as usize];
                if p[3] > 0 {
                    px[at(x, y)] = [p[0], p[1], p[2], 255];
                }
            }
        }
        px
    }
}

/// One picture of an icon file: a bitmap, or a PNG for the largest, which is
/// what Windows expects of each.
fn encode(px: &[[u8; 4]], side: usize) -> Vec<u8> {
    let mut out = Vec::new();
    if side >= 256 {
        let mut enc = png::Encoder::new(&mut out, side as u32, side as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut to = enc.write_header().unwrap();
        to.write_image_data(px.as_flattened()).unwrap();
        to.finish().unwrap();
        return out;
    }
    // The height counts the colours and the mask under them.
    for v in [40, side as u32, side as u32 * 2, 1 | 32 << 16] {
        out.extend(v.to_le_bytes());
    }
    out.extend([0; 24]);
    for row in px.rchunks(side) {
        out.extend(row.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]));
    }
    // One bit for each clear pixel, in rows of whole 32-bit words.
    for row in px.rchunks(side) {
        let mut bits = vec![0u8; side.div_ceil(32) * 4];
        for (x, _) in row.iter().enumerate().filter(|(_, p)| p[3] == 0) {
            bits[x / 8] |= 128 >> (x % 8);
        }
        out.extend(bits);
    }
    out
}

/// `REVOLVE_ICON=assets/icon.ico cargo test draw_the_icon -- --ignored`
#[test]
#[ignore = "writes the icon"]
fn draw_the_icon() {
    let path = std::env::var("REVOLVE_ICON").expect("set REVOLVE_ICON to a file path");
    let mut all: Vec<(usize, Vec<u8>)> = Vec::new();
    for d in &DESIGNS {
        let px = d.paint();
        for zoom in d.zooms {
            let side = d.side * zoom;
            let big: Vec<_> = (0..side * side)
                .map(|i| px[i / side / zoom * d.side + i % side / zoom])
                .collect();
            all.push((side, encode(&big, side)));
        }
    }
    all.sort_by_key(|(side, _)| *side);

    let mut file = Vec::new();
    for v in [0, 1, all.len() as u16] {
        file.extend(v.to_le_bytes());
    }
    let mut start = 6 + 16 * all.len();
    for (side, data) in &all {
        // 256 is written as 0.
        file.extend([*side as u8, *side as u8, 0, 0, 1, 0, 32, 0]);
        file.extend((data.len() as u32).to_le_bytes());
        file.extend((start as u32).to_le_bytes());
        start += data.len();
    }
    file.extend(all.into_iter().flat_map(|(_, data)| data));
    std::fs::write(path, file).unwrap();
}
