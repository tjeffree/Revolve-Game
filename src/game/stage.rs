//! Stage files (`assets/stages/*.ron`) and their expansion into a playable
//! course.
//!
//! A stratum is a stack of sections, each closed by a full-ring terrace. A
//! section is either authored platform by platform or generated from a seeded
//! recipe. Generation is only ever a proposal: [`load`] proves with the real
//! player controller that every step of the critical path can be climbed, and
//! re-rolls the seed if not.

use crate::engine::frame::Palette;
use crate::game::architecture::Decor;
use crate::game::autopilot;
use crate::game::physics::play_radius;
use crate::game::platforms::{Anchor, Course, Hazard, HazardKind, Platform, PlatformKind};
use crate::game::player::{Tech, TechSet};
#[cfg(test)]
use crate::math::cylindrical::delta_theta;
use crate::math::cylindrical::{CylAabb, TowerProfile, wrap_theta};
use crate::math::rng::Rng;
use glam::Vec3;
use serde::Deserialize;
use std::f32::consts::TAU;

type Rgb = (f32, f32, f32);

const LEDGE_THICKNESS: f32 = 0.5;
/// Clear width between the two walls of a wall-jump shaft.
const SHAFT_GAP: f32 = 3.3;

#[derive(Debug, Clone, Deserialize)]
pub struct PaletteDef {
    stone_a: Rgb,
    stone_b: Rgb,
    block_columns: f32,
    wetness: f32,
    metal: Rgb,
    rust: f32,
    accent: Rgb,
    accent2: Rgb,
    fog: Rgb,
    fog_density: f32,
    abyss: Rgb,
    sky_top: Rgb,
    sky_low: Rgb,
    stars: f32,
    storm: f32,
    key: Rgb,
    key_strength: f32,
    ambient_up: Rgb,
    ambient_down: Rgb,
}

impl PaletteDef {
    pub fn resolve(&self) -> Palette {
        let v = |c: Rgb| Vec3::new(c.0, c.1, c.2);
        Palette {
            stone_a: v(self.stone_a),
            stone_b: v(self.stone_b),
            block_columns: self.block_columns,
            wetness: self.wetness,
            metal: v(self.metal),
            rust: self.rust,
            accent: v(self.accent),
            accent2: v(self.accent2),
            fog: v(self.fog),
            fog_density: self.fog_density,
            abyss: v(self.abyss),
            sky_top: v(self.sky_top),
            stars: self.stars,
            sky_low: v(self.sky_low),
            storm: self.storm,
            key: v(self.key),
            key_strength: self.key_strength,
            ambient_up: v(self.ambient_up),
            ambient_down: v(self.ambient_down),
        }
    }
}

/// The thing climbing after you.
#[derive(Debug, Clone, Deserialize)]
pub struct RisingDef {
    pub delay: f32,
    pub speed: f32,
    /// Never falls farther than this below the player's best height.
    pub max_lag: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PlatformDef {
    start: f32,
    end: f32,
    y: f32,
    #[serde(default = "ledge_thickness")]
    h: f32,
    #[serde(default = "static_kind")]
    kind: PlatformKind,
    /// Optional side platforms are not part of the critical path.
    #[serde(default)]
    side: bool,
}

fn ledge_thickness() -> f32 {
    LEDGE_THICKNESS
}

fn static_kind() -> PlatformKind {
    PlatformKind::Static
}

#[derive(Debug, Clone, Deserialize)]
pub struct HazardDef {
    kind: HazardKind,
    start: f32,
    end: f32,
    y: f32,
    h: f32,
    #[serde(default = "hazard_period")]
    period: f32,
    #[serde(default = "hazard_duty")]
    duty: f32,
    #[serde(default)]
    offset: f32,
}

fn hazard_period() -> f32 {
    3.4
}

fn hazard_duty() -> f32 {
    0.38
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum EnemyKind {
    Halberdier,
    Gargoyle,
    Turret,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct EnemySpawn {
    pub kind: EnemyKind,
    pub theta: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub enum LedgeStyle {
    Static,
    Slide,
    Lift,
    Crumble,
    Belt,
    Phase,
    /// A whole ring of rotating segments.
    Gear,
    /// Wall-jump shaft.
    Shaft,
    /// Long gap under a grapple pylon.
    Pylon,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BandDef {
    seed: u64,
    /// Horizontal edge-to-edge gap, vertical rise and ledge width, in metres.
    gap: (f32, f32),
    rise: (f32, f32),
    width: (f32, f32),
    /// Weighted ledge styles.
    styles: Vec<(LedgeStyle, f32)>,
    /// Chance per step of reversing direction around the tower.
    turn: f32,
    /// Oscillation period range for moving ledges.
    tempo: (f32, f32),
    #[serde(default)]
    enemies: Vec<(EnemyKind, f32)>,
    /// Average metres of climb between enemies.
    #[serde(default = "enemy_spacing")]
    enemy_every: f32,
    #[serde(default)]
    hazards: Vec<(HazardKind, f32)>,
}

fn enemy_spacing() -> f32 {
    9.0
}

#[derive(Debug, Clone, Deserialize)]
pub enum Section {
    Authored {
        platforms: Vec<PlatformDef>,
        #[serde(default)]
        hazards: Vec<HazardDef>,
        #[serde(default)]
        anchors: Vec<(f32, f32)>,
        #[serde(default)]
        enemies: Vec<EnemySpawn>,
        #[serde(default)]
        torches: Vec<(f32, f32)>,
    },
    Procedural(BandDef),
}

#[derive(Debug, Clone, Deserialize)]
pub struct SectionDef {
    /// Altitude of the terrace that closes this section.
    top: f32,
    /// Weapon shrine on that terrace, as metres to the side of where the
    /// route arrives.
    #[serde(default)]
    shrine: Option<f32>,
    content: Section,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StageDef {
    pub name: String,
    pub numeral: String,
    /// Altitude band shown to the player, in metres.
    pub altitude: (f32, f32),
    pub unlocks: Vec<Tech>,
    pub lore: Vec<String>,
    pub palette: PaletteDef,
    pub decor: Decor,
    pub profile: Vec<(f32, f32)>,
    pub rising: RisingDef,
    pub sections: Vec<SectionDef>,
}

impl StageDef {
    pub fn parse(text: &str) -> Result<Self, String> {
        let def: StageDef = ron::from_str(text).map_err(|e| e.to_string())?;
        if def.sections.is_empty() {
            return Err("a stage needs at least one section".into());
        }
        if def.sections.windows(2).any(|w| w[1].top <= w[0].top) {
            return Err("section tops must ascend".into());
        }
        if def.profile.iter().any(|(_, r)| !(6.0..=40.0).contains(r)) {
            return Err("tower radius must stay within 6..40 m".into());
        }
        if def.lore.is_empty() {
            return Err("a stage needs at least one lore fragment".into());
        }
        Ok(def)
    }

    pub fn height(&self) -> f32 {
        self.sections.last().map_or(0.0, |s| s.top)
    }
}

/// Every stratum in climbing order. Files on disk override the embedded copy,
/// so stages can be edited without rebuilding.
const STAGES: [(&str, &str); 6] = [
    (
        "1_ash_crypts",
        include_str!("../../assets/stages/1_ash_crypts.ron"),
    ),
    (
        "2_ironworks",
        include_str!("../../assets/stages/2_ironworks.ron"),
    ),
    ("3_belfry", include_str!("../../assets/stages/3_belfry.ron")),
    (
        "4_engine_nave",
        include_str!("../../assets/stages/4_engine_nave.ron"),
    ),
    (
        "5_reliquary",
        include_str!("../../assets/stages/5_reliquary.ron"),
    ),
    (
        "6_apex_spire",
        include_str!("../../assets/stages/6_apex_spire.ron"),
    ),
];

pub const STAGE_COUNT: usize = STAGES.len();

pub fn stage_def(index: usize) -> StageDef {
    let (name, embedded) = STAGES[index.min(STAGE_COUNT - 1)];
    let path = format!("assets/stages/{name}.ron");
    if let Ok(text) = std::fs::read_to_string(&path) {
        match StageDef::parse(&text) {
            Ok(def) => return def,
            Err(e) => log::error!("{path}: {e}; using the built-in copy"),
        }
    }
    StageDef::parse(embedded).expect("embedded stages are covered by tests")
}

/// Tech the player owns by the time they stand at the foot of `index`.
pub fn tech_through(index: usize) -> TechSet {
    let mut set = TechSet::default();
    for i in 0..=index.min(STAGE_COUNT - 1) {
        for t in stage_def(i).unlocks {
            set.grant(t);
        }
    }
    set
}

#[derive(Debug, Clone, Copy)]
pub struct Shrine {
    pub theta: f32,
    pub y: f32,
}

/// A fully expanded stratum.
#[derive(Debug, Clone)]
pub struct Stage {
    pub index: usize,
    pub def: StageDef,
    pub seed: u64,
    pub profile: TowerProfile,
    pub palette: Palette,
    pub height: f32,
    pub course: Course,
    pub spawns: Vec<EnemySpawn>,
    pub shrines: Vec<Shrine>,
    /// Angle of the exit gate on the summit terrace.
    pub gate: f32,
    pub torches: Vec<(f32, f32)>,
}

impl Stage {
    /// Altitude to display for a height within this stage.
    pub fn altitude(&self, y: f32) -> f32 {
        let (a, b) = self.def.altitude;
        a + (b - a) * (y / self.height).clamp(0.0, 1.0)
    }
}

/// Expand stage `index`. Re-rolls procedural sections until the autopilot can
/// climb the whole thing. `progress` receives 0..1.
pub fn load(index: usize, seed: u64, progress: &dyn Fn(f32)) -> Stage {
    let def = stage_def(index);
    let tech = tech_through(index);
    let mut stage = expand(index, &def, seed);
    for attempt in 0..16u64 {
        match autopilot::verify(&stage, &tech, &|p| progress(p * 0.95)) {
            Ok(()) => return stage,
            Err(step) => {
                log::warn!(
                    "{} seed {seed}: step {step} unclimbable, re-rolling",
                    def.name
                );
                stage = expand(index, &def, seed.wrapping_add((attempt + 1) * 7919));
            }
        }
    }
    log::error!("{}: no climbable layout found in 16 seeds", def.name);
    stage
}

struct Builder<'a> {
    profile: &'a TowerProfile,
    platforms: Vec<Platform>,
    hazards: Vec<Hazard>,
    anchors: Vec<Anchor>,
    spawns: Vec<EnemySpawn>,
    torches: Vec<(f32, f32)>,
    route: u32,
}

impl Builder<'_> {
    fn add(&mut self, kind: PlatformKind, aabb: CylAabb, on_route: bool) {
        let mut p = Platform::new(kind, aabb);
        p.route = on_route.then_some(self.route);
        self.platforms.push(p);
    }

    fn terrace(&mut self, y: f32) {
        self.add(
            PlatformKind::Static,
            CylAabb::from_arc(0.0, TAU, y - 0.6, y),
            true,
        );
        self.route += 1;
        let r = play_radius(self.profile, y);
        let n = (r * TAU / 13.0).round() as u32;
        self.torches
            .extend((0..n).map(|i| (TAU * (i as f32 + 0.5) / n as f32, y + 2.4)));
    }
}

/// Deterministically expand a stage definition; no climbability guarantee.
pub fn expand(index: usize, def: &StageDef, seed: u64) -> Stage {
    let profile = TowerProfile::new(def.profile.clone());
    let mut b = Builder {
        profile: &profile,
        platforms: vec![],
        hazards: vec![],
        anchors: vec![],
        spawns: vec![],
        torches: vec![],
        route: 0,
    };
    let mut shrines = vec![];
    let mut gate = 0.0;
    b.terrace(0.0);
    let mut floor = 0.0;
    for (i, s) in def.sections.iter().enumerate() {
        match &s.content {
            Section::Authored {
                platforms,
                hazards,
                anchors,
                enemies,
                torches,
            } => {
                for p in platforms {
                    let aabb = CylAabb::from_arc(p.start, p.end, p.y - p.h, p.y);
                    let on_route = !p.side && p.kind != PlatformKind::Wall;
                    b.add(p.kind, aabb, on_route);
                    if on_route {
                        b.route += 1;
                    }
                }
                b.hazards.extend(hazards.iter().map(|h| Hazard {
                    kind: h.kind,
                    aabb: CylAabb::from_arc(h.start, h.end, h.y, h.y + h.h),
                    period: h.period,
                    duty: h.duty,
                    offset: h.offset,
                }));
                b.anchors
                    .extend(anchors.iter().map(|&(theta, y)| Anchor { theta, y }));
                b.spawns.extend(enemies.iter().copied());
                b.torches.extend(torches.iter().copied());
            }
            Section::Procedural(band) => {
                let mix = seed.wrapping_mul(0x9E37_79B9).wrapping_add(i as u64 * 131);
                generate(&mut b, band, floor, s.top, Rng::new(band.seed ^ mix));
            }
        }
        // Where the critical path meets the terrace.
        let arrival = b
            .platforms
            .iter()
            .rev()
            .find(|p| p.route.is_some())
            .map_or(0.0, |p| p.home.theta);
        b.terrace(s.top);
        if let Some(offset) = s.shrine {
            shrines.push(Shrine {
                theta: wrap_theta(arrival + offset / play_radius(&profile, s.top)),
                y: s.top,
            });
        }
        floor = s.top;
        gate = wrap_theta(arrival - 4.5 / play_radius(&profile, s.top));
    }
    let course = Course::new(b.platforms, b.hazards, b.anchors);
    let (spawns, torches) = (b.spawns, b.torches);
    Stage {
        index,
        gate,
        palette: def.palette.resolve(),
        height: def.height(),
        seed,
        course,
        spawns,
        shrines,
        torches,
        profile,
        def: def.clone(),
    }
}

fn pick<T: Copy>(rng: &mut Rng, items: &[(T, f32)]) -> Option<T> {
    let total: f32 = items.iter().map(|i| i.1).sum();
    let mut roll = rng.unit() * total;
    for (item, w) in items {
        roll -= w;
        if roll <= 0.0 {
            return Some(*item);
        }
    }
    items.last().map(|i| i.0)
}

fn generate(b: &mut Builder, band: &BandDef, floor: f32, top: f32, mut rng: Rng) {
    // Cursor: centre angle, altitude and half width (m) of the last ledge.
    let mut theta = rng.range(0.0, TAU);
    let mut y = floor;
    let mut half = 2.0;
    let mut dir = rng.sign();
    let mut last = LedgeStyle::Static;
    let mut next_enemy = floor + band.enemy_every * rng.range(0.7, 1.2);

    while top - y > band.rise.1 {
        // Never repeat a gimmick twice; it keeps the rhythm readable.
        let mut style = pick(&mut rng, &band.styles).unwrap_or(LedgeStyle::Static);
        if style == last && style != LedgeStyle::Static {
            style = LedgeStyle::Static;
        }
        let mut turned = rng.chance(band.turn);
        let mut rise = rng.range(band.rise.0, band.rise.1);
        let mut gap = rng.range(band.gap.0, band.gap.1);
        let mut width = rng.range(band.width.0, band.width.1);
        match style {
            LedgeStyle::Shaft if top - y > 14.0 => {
                rise = rise.min(2.3);
                gap = gap.min(2.4);
                width = SHAFT_GAP + 3.4;
            }
            LedgeStyle::Pylon if top - y > 9.0 => {
                rise = rng.range(1.5, 3.0);
                gap = rng.range(8.5, 10.5);
                width = width.max(4.2);
                turned = false;
            }
            LedgeStyle::Shaft | LedgeStyle::Pylon => style = LedgeStyle::Static,
            LedgeStyle::Slide | LedgeStyle::Lift => gap = gap.min(band.gap.1 * 0.75),
            LedgeStyle::Gear => {
                rise = rise.min(band.rise.1 * 0.85);
                gap = 0.0;
            }
            _ => {}
        }
        // Keep headroom under the closing terrace: split what is left into two
        // even steps rather than tucking a ledge right beneath it.
        let left = top - y;
        if style != LedgeStyle::Shaft && left - rise < 1.7 {
            rise = left * 0.5;
        }
        if turned {
            dir = -dir;
        }
        let r = play_radius(b.profile, y + rise);
        let prev = (theta, y, half);
        y += rise;
        theta = wrap_theta(theta + dir * (half + gap + width * 0.5) / r);
        half = width * 0.5;
        let hw = half / r;
        let ledge = |t: f32, y: f32| CylAabb::new(t, hw, y - LEDGE_THICKNESS, y);
        let period = rng.range(band.tempo.0, band.tempo.1);
        let phase = rng.range(0.0, TAU);

        match style {
            LedgeStyle::Static => b.add(PlatformKind::Static, ledge(theta, y), true),
            LedgeStyle::Crumble => b.add(PlatformKind::Crumble, ledge(theta, y), true),
            LedgeStyle::Slide => {
                let kind = PlatformKind::Slide {
                    amp: rng.range(1.6, 3.0) / r,
                    period,
                    phase,
                };
                b.add(kind, ledge(theta, y), true);
            }
            LedgeStyle::Lift => {
                let kind = PlatformKind::Lift {
                    amp: rng.range(0.9, 1.6),
                    period,
                    phase,
                };
                b.add(kind, ledge(theta, y), true);
            }
            LedgeStyle::Belt => {
                let speed = rng.range(2.5, 4.5) * rng.sign();
                b.add(PlatformKind::Belt { speed }, ledge(theta, y), true);
            }
            LedgeStyle::Phase => {
                let kind = PlatformKind::Phase {
                    period: period * 1.1,
                    duty: 0.62,
                    offset: phase / TAU,
                };
                b.add(kind, ledge(theta, y), true);
            }
            LedgeStyle::Gear => {
                // Segments ~4 m long with ~4 m gaps all the way round.
                let n = ((TAU * r) / 8.4).round().max(3.0) as u32;
                let speed = rng.sign() * rng.range(1.3, 2.6) / r;
                for k in 0..n {
                    let c = theta + TAU * k as f32 / n as f32;
                    let seg = CylAabb::new(c, 2.1 / r, y - LEDGE_THICKNESS, y);
                    b.add(PlatformKind::Gear { speed }, seg, true);
                }
                half = 2.1;
            }
            LedgeStyle::Shaft => {
                b.add(PlatformKind::Static, ledge(theta, y), true);
                b.route += 1;
                let h = rng.range(5.5, 7.5);
                let (y0, y1) = (y + 2.35, y + 2.35 + h);
                let wall_half = 0.55 / r;
                for s in [-1.0, 1.0] {
                    let t = theta + s * (SHAFT_GAP * 0.5 / r + wall_half);
                    b.add(
                        PlatformKind::Wall,
                        CylAabb::new(t, wall_half, y0, y1),
                        false,
                    );
                }
                y = y1 + 0.55;
                half = SHAFT_GAP * 0.5 + 0.9;
                let cap = CylAabb::new(theta, half / r, y - LEDGE_THICKNESS, y);
                b.add(PlatformKind::Static, cap, true);
            }
            LedgeStyle::Pylon => {
                b.add(PlatformKind::Static, ledge(theta, y), true);
                let mid = prev.0 + dir * (prev.2 + gap * 0.52) / r;
                b.anchors.push(Anchor {
                    theta: wrap_theta(mid),
                    y: prev.1 + rng.range(6.6, 7.6),
                });
            }
        }
        b.route += 1;
        last = style;

        if rng.chance(0.45) {
            b.torches.push((theta, y + 2.3));
        }
        populate(
            b,
            band,
            &mut rng,
            style,
            (theta, y, half, r),
            &mut next_enemy,
        );
    }
}

/// Enemies and hazards for the ledge that was just placed.
fn populate(
    b: &mut Builder,
    band: &BandDef,
    rng: &mut Rng,
    style: LedgeStyle,
    (theta, y, half, r): (f32, f32, f32, f32),
    next_enemy: &mut f32,
) {
    if y >= *next_enemy
        && let Some(mut kind) = pick(rng, &band.enemies)
    {
        // Halberdiers need solid ground to patrol; otherwise send a drone.
        if kind == EnemyKind::Halberdier && (style != LedgeStyle::Static || half < 2.0) {
            kind = EnemyKind::Gargoyle;
        }
        let (dt, dy) = match kind {
            EnemyKind::Halberdier => (0.0, 0.0),
            EnemyKind::Gargoyle => (rng.range(-3.0, 3.0), rng.range(2.6, 3.8)),
            EnemyKind::Turret => (rng.sign() * rng.range(4.0, 7.0), rng.range(1.5, 3.5)),
        };
        b.spawns.push(EnemySpawn {
            kind,
            theta: wrap_theta(theta + dt / r),
            y: y + dy,
        });
        *next_enemy = y + band.enemy_every * rng.range(0.75, 1.3);
        return;
    }
    // Hazards share a ledge with nothing else and always leave a safe side.
    if style == LedgeStyle::Static && half >= 1.8 {
        for (kind, chance) in &band.hazards {
            if rng.chance(*chance) {
                let (w, h) = match kind {
                    HazardKind::Steam => (0.9, 3.0),
                    HazardKind::Arc => (1.5, 0.7),
                    HazardKind::Spikes => (0.9, 0.55),
                };
                let side = rng.sign() * (half - w * 0.5 - 0.1);
                b.hazards.push(Hazard {
                    kind: *kind,
                    aabb: CylAabb::new(theta + side / r, w * 0.5 / r, y, y + h),
                    period: rng.range(2.8, 3.8),
                    duty: 0.40,
                    offset: rng.unit(),
                });
                break;
            }
        }
    }
}

/// Horizontal clearance in metres between two platforms (0 when overlapping).
#[cfg(test)]
pub fn gap_between(profile: &TowerProfile, a: &CylAabb, b: &CylAabb) -> f32 {
    let r = play_radius(profile, (a.y_max + b.y_max) * 0.5);
    ((delta_theta(a.theta, b.theta).abs() - a.half_theta - b.half_theta) * r).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_embedded_stages_deserialize_and_ascend() {
        let mut last_top = 0.0;
        for (name, text) in STAGES {
            let def = StageDef::parse(text).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(def.altitude.0, last_top, "{name} must continue the climb");
            assert!(def.altitude.1 > def.altitude.0);
            assert!(def.height() > 60.0);
            assert!(!def.name.is_empty() && !def.numeral.is_empty());
            last_top = def.altitude.1;
        }
    }

    #[test]
    fn malformed_stages_are_rejected_with_a_reason() {
        assert!(StageDef::parse("(name: \"x\")").is_err());
        assert!(StageDef::parse("not ron at all").is_err());
        let broken = STAGES[0].1.replacen("altitude", "altitood", 1);
        assert!(StageDef::parse(&broken).is_err());
    }

    #[test]
    fn unlock_order_matches_the_design_table() {
        let t = |i| tech_through(i);
        assert_eq!(t(0), TechSet::default());
        assert!(t(1).has(Tech::DoubleJump) && !t(1).has(Tech::Dash));
        assert!(t(2).has(Tech::Dash) && !t(2).has(Tech::Grapple));
        assert!(t(3).has(Tech::Grapple) && !t(3).has(Tech::EightWayDash));
        assert!(t(4).has(Tech::EightWayDash) && t(4).has(Tech::DoubleDash));
        assert!(Tech::ALL.iter().all(|x| t(5).has(*x)));
    }

    #[test]
    fn expansion_is_deterministic_and_seeded() {
        let def = stage_def(1);
        let key = |s: &Stage| {
            s.course
                .platforms
                .iter()
                .map(|p| (p.home.theta * 1e4) as i64)
                .collect::<Vec<_>>()
        };
        let a = expand(1, &def, 5);
        assert_eq!(key(&a), key(&expand(1, &def, 5)));
        assert_ne!(key(&a), key(&expand(1, &def, 6)), "seed must matter");
    }

    #[test]
    fn stages_are_well_formed() {
        for i in 0..STAGE_COUNT {
            let s = expand(i, &stage_def(i), 1);
            let route = s.course.route();
            assert!(route.len() >= 12, "{} is too short", s.def.name);
            let tops: Vec<f32> = route
                .iter()
                .map(|g| s.course.platforms[g[0] as usize].home.y_max)
                .collect();
            assert_eq!(tops[0], 0.0);
            assert_eq!(*tops.last().unwrap(), s.height);
            assert!(!s.shrines.is_empty(), "{} has no shrine", s.def.name);
            for e in &s.spawns {
                assert!((0.0..s.height + 6.0).contains(&e.y));
            }
            for w in route.windows(2) {
                let (a, b) = (
                    &s.course.platforms[w[0][0] as usize],
                    &s.course.platforms[w[1][0] as usize],
                );
                assert!(gap_between(&s.profile, &a.home, &b.home) < 14.0);
            }
        }
    }
}
