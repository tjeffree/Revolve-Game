//! Stage files (`assets/stages/*.ron`) and their expansion into a playable
//! course.
//!
//! A stratum is a stack of sections, each closed by a full-ring terrace. A
//! section is either authored platform by platform or generated from a seeded
//! recipe. Generation is only ever a proposal: [`load`] proves with the real
//! player controller that every step of the critical path can be climbed, and
//! re-rolls the seed if not.

use crate::engine::frame::Palette;
use crate::game::architecture::{Decor, Masonry};
use crate::game::autopilot;
use crate::game::cast::cast;
use crate::game::features::{Builder, Drum, Hoist, TowerFeature};
use crate::game::horizon::{HorizonTower, SkyDef, TowerSilhouette};
use crate::game::physics::play_radius;
use crate::game::pieces::{Cursor, Extra, PieceKind};
use crate::game::platforms::{Anchor, Course, Hazard, HazardKind, Platform, PlatformKind};
#[cfg(test)]
use crate::game::platforms::{Look, Sweep};
use crate::game::player::{Tech, TechSet};
use crate::game::props::PropKind;
use crate::game::warden::WardenDef;
use crate::math::cylindrical::{CylAabb, TowerProfile, delta_theta, wrap_theta};
use crate::math::rng::Rng;
use glam::{Vec3, Vec4};
use serde::Deserialize;
use std::f32::consts::{PI, TAU};

type Rgb = (f32, f32, f32);

pub const LEDGE_THICKNESS: f32 = 0.5;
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
            ..Default::default()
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
    /// Rogue: a chimney sweep who fights out of a cloud of soot.
    Sootcloak,
    /// Paladin: a knight with a lit shrine for a breastplate.
    Votary,
    /// Warlock, and the two things it can call up.
    Binder,
    Imp,
    HollowWalker,
    /// Ranger: shoots the long way round the tower.
    Archer,
    /// Bard: makes the other guards strike together.
    Carillonneur,
    /// Mimic: a hull repair with teeth.
    FalseEmber,
}

impl EnemyKind {
    /// Posted on a ledge, which it paces and never leaves.
    pub fn walks(self) -> bool {
        matches!(
            self,
            EnemyKind::Halberdier
                | EnemyKind::Sootcloak
                | EnemyKind::Votary
                | EnemyKind::Carillonneur
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct EnemySpawn {
    pub kind: EnemyKind,
    pub theta: f32,
    pub y: f32,
    /// Sits as a statue until the player is within this many metres.
    #[serde(default)]
    pub asleep: Option<f32>,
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
    /// Weighted set-pieces, drawn from the same hat as the styles.
    #[serde(default)]
    pieces: Vec<(PieceKind, f32)>,
    /// Chance of each extra on each ordinary ledge.
    #[serde(default)]
    extras: Vec<(Extra, f32)>,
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
        /// Everything the section is built from, in climbing order.
        #[serde(default)]
        features: Vec<TowerFeature>,
        /// Shorthand for plain ledges; laid down before the features.
        #[serde(default)]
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

/// A law of nature that one of the sister towers does not keep.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub enum Quirk {
    /// Everything falls this much more slowly, or quickly.
    Gravity(f32),
    /// The air slides toward +theta, in m/s².
    Lean(f32),
    /// Lightning looks for the hunter every so many seconds.
    Storm(f32),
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
    #[serde(default)]
    pub masonry: Masonry,
    #[serde(default)]
    pub sky: SkyDef,
    /// Classes that take over some of the generated posts, and the share of
    /// the suitable ones that each takes.
    #[serde(default)]
    pub cast: Vec<(EnemyKind, f32)>,
    /// Extra guards posted on ledges that generation left empty.
    #[serde(default)]
    pub guards: u32,
    /// How many times the tower has been climbed before; see [`Self::ascend`].
    #[serde(skip)]
    ascent: u32,
    /// Sister tower whose chain is moored at the first floor.
    #[serde(default)]
    pub mooring: Option<TowerSilhouette>,
    #[serde(default)]
    pub quirk: Option<Quirk>,
    /// Who bars the gate at the top.
    #[serde(default)]
    pub warden: Option<WardenDef>,
    /// Sister towers standing round this one.
    #[serde(default)]
    pub horizon: Vec<HorizonTower>,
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
        // Catch broken portal links here rather than halfway up a climb.
        let profile = TowerProfile::new(def.profile.clone());
        for s in &def.sections {
            if let Section::Authored { features, .. } = &s.content {
                let mut b = Builder::new(&profile);
                features.iter().for_each(|f| b.feature(f, 0.0));
                b.resolve()?;
            }
        }
        Ok(def)
    }

    pub fn height(&self) -> f32 {
        self.sections.last().map_or(0.0, |s| s.top)
    }

    /// Harden a stratum for somebody who has already been to the top `n`
    /// times. The layout stays as fair as it was; only what is on it changes.
    pub fn ascend(&mut self, n: u32) {
        let k = n as f32;
        self.ascent = n;
        self.guards += 2 * n;
        // Any faster and the last strata cannot be outrun.
        self.rising.speed *= 1.0 + 0.10 * k.min(2.0);
        self.rising.max_lag *= 1.0 - 0.06 * k.min(2.0);
        if let Some(w) = &mut self.warden {
            w.hp *= 1.0 + 0.30 * k;
            w.pace *= 1.0 + 0.06 * k.min(5.0);
            w.turn *= 1.0 + 0.08 * k.min(5.0);
        }
    }

    /// Leave out every gap that can only be crossed by turning the tower.
    pub fn seize(&mut self) {
        for s in &mut self.sections {
            if let Section::Procedural(b) = &mut s.content {
                b.pieces.retain(|p| p.0 != PieceKind::Turnkey);
            }
        }
    }

    /// Hang sleeping gargoyles round every generated section.
    pub fn haunt(&mut self) {
        for s in &mut self.sections {
            if let Section::Procedural(b) = &mut s.content {
                b.extras.retain(|e| e.0 != Extra::Roost);
                b.extras.insert(0, (Extra::Roost, 0.55));
            }
        }
    }

    /// The palette, with everything about the walls and sky that the shaders
    /// need to know.
    fn look(&self) -> Palette {
        let mut p = self.palette.resolve();
        let m = &self.masonry;
        let threshold = if m.blend > 0.0 { 1.0 - m.blend } else { 9.0 };
        let (a, b) = m.skins;
        p.skin = Vec4::new(m.faces, threshold, a as u32 as f32, b as u32 as f32);
        for (i, (y, density)) in self.sky.clouds.iter().take(3).enumerate() {
            (p.cloud_y[i], p.cloud_d[i]) = (*y, *density);
        }
        p.moon = self.sky.moon;
        p
    }
}

/// The sister tower reached from each stratum.
const TOWERS: [(&str, &str); 6] = [
    ("colossus", include_str!("../../assets/towers/colossus.ron")),
    ("foundry", include_str!("../../assets/towers/foundry.ron")),
    ("leaning", include_str!("../../assets/towers/leaning.ron")),
    ("gears", include_str!("../../assets/towers/gears.ron")),
    (
        "cathedral",
        include_str!("../../assets/towers/cathedral.ron"),
    ),
    ("needle", include_str!("../../assets/towers/needle.ron")),
];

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
    read("stages", STAGES[index.min(STAGE_COUNT - 1)])
}

/// The sister tower moored at stratum `index`.
pub fn tower_def(index: usize) -> StageDef {
    read("towers", TOWERS[index.min(STAGE_COUNT - 1)])
}

fn read(folder: &str, (name, embedded): (&str, &str)) -> StageDef {
    let path = format!("assets/{folder}/{name}.ron");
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

/// Where the chain ferry to a sister tower is tied up.
#[derive(Debug, Clone, Copy)]
pub struct Mooring {
    pub theta: f32,
    pub y: f32,
    pub to: TowerSilhouette,
}

/// A fully expanded stratum.
#[derive(Debug, Clone)]
pub struct Stage {
    pub index: usize,
    /// How hardened its guards are: the stratum, and more on later ascents.
    pub tier: usize,
    pub def: StageDef,
    pub seed: u64,
    pub profile: TowerProfile,
    pub palette: Palette,
    pub height: f32,
    pub course: Course,
    pub spawns: Vec<EnemySpawn>,
    pub shrines: Vec<Shrine>,
    pub mooring: Option<Mooring>,
    /// Angle of the exit gate on the summit terrace.
    pub gate: f32,
    pub torches: Vec<(f32, f32)>,
    /// Turning bands of wall, and the great wheels and hoists on it.
    pub drums: Vec<Drum>,
    pub hoists: Vec<Hoist>,
}

impl Stage {
    /// Altitude to display for a height within this stage.
    pub fn altitude(&self, y: f32) -> f32 {
        let (a, b) = self.def.altitude;
        a + (b - a) * (y / self.height).clamp(0.0, 1.0)
    }
}

impl Stage {
    /// Prove the critical path with the bot. Where stone gets in the way of a
    /// hop, open it up into grates and try again.
    pub fn prove(&mut self, tech: &TechSet, progress: &dyn Fn(f32)) -> Result<(), usize> {
        loop {
            match autopilot::verify(self, tech, progress) {
                Err(step) if self.open_up(step as u32) => {}
                other => return other,
            }
        }
    }

    /// Turn stone ledges around route step `step` into grates. Returns false
    /// if there were none left to open.
    fn open_up(&mut self, step: u32) -> bool {
        let near = |r: Option<u32>| r.is_some_and(|r| r + 3 > step && r <= step + 1);
        let mut any = false;
        for p in &mut self.course.platforms {
            if p.solid && !p.is_wall() && !p.terrace && near(p.route) {
                p.solid = false;
                any = true;
            }
        }
        any
    }
}

/// Expand stage `index`. Re-rolls procedural sections until the autopilot can
/// climb the whole thing. `progress` receives 0..1.
pub fn load(index: usize, def: &StageDef, seed: u64, progress: &dyn Fn(f32)) -> Stage {
    let tech = tech_through(index);
    let mut stage = expand(index, def, seed);
    for attempt in 0..16u64 {
        match stage.prove(&tech, &|p| progress(p * 0.95)) {
            Ok(()) => return stage,
            Err(step) => {
                log::warn!(
                    "{} seed {seed}: step {step} unclimbable, re-rolling",
                    def.name
                );
                stage = expand(index, def, seed.wrapping_add((attempt + 1) * 7919));
            }
        }
    }
    log::error!("{}: no climbable layout found in 16 seeds", def.name);
    stage
}

impl Builder<'_> {
    /// A stone floor right round the tower, with a grated hatch where the
    /// route comes up through it.
    fn terrace(&mut self, y: f32, hatch: Hatch) {
        let (y0, r) = (y - 0.6, play_radius(self.profile, y));
        let first = self.platforms.len();
        match hatch {
            Hatch::None | Hatch::Everywhere => {
                self.add(
                    PlatformKind::Static,
                    CylAabb::from_arc(0.0, TAU, y0, y),
                    true,
                );
                self.platforms[first].solid = hatch == Hatch::None;
            }
            Hatch::At { theta, half } => {
                let h = half / r;
                let grate = CylAabb::new(theta, h, y0, y);
                let stone = CylAabb::new(theta + PI, PI - h, y0, y);
                self.add(PlatformKind::Static, grate, true);
                self.add(PlatformKind::Static, stone, true);
                self.platforms[first + 1].solid = true;
            }
        }
        for p in &mut self.platforms[first..] {
            p.terrace = true;
        }
        self.route += 1;
        let n = (r * TAU / 13.0).round() as u32;
        self.torches
            .extend((0..n).map(|i| (TAU * (i as f32 + 0.5) / n as f32, y + 2.4)));
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hatch {
    /// The ground floor: nothing comes up from below.
    None,
    At {
        theta: f32,
        /// Half width in metres.
        half: f32,
    },
    /// Above a gear ring, which may deliver the player anywhere.
    Everywhere,
}

/// Metres a platform strays sideways from its rest position.
fn sway(p: &Platform, r: f32) -> f32 {
    match p.kind {
        PlatformKind::Slide { amp, .. } => amp * r,
        PlatformKind::Orbit { rx, .. } => rx * r,
        _ => 0.0,
    }
}

/// Decide which ledges are solid stone. A ledge may only block from below when
/// there is always clear air beside it to jump up through; anything that must
/// be entered from underneath stays an open grate.
fn lay_stone(platforms: &mut [Platform], profile: &TowerProfile) {
    /// Clear width needed beside a stone ledge, in metres.
    const CLEARANCE: f32 = 1.0;
    /// Highest a leap can carry a head above the ledge it started from.
    const OVERHANG: f32 = 5.4;
    let all: Vec<Platform> = platforms.to_vec();
    let steps = |p: &Platform, by: i64| p.route.map(|r| r as i64 + by);
    for p in platforms
        .iter_mut()
        .filter(|p| p.is_stable() && !p.terrace && p.rise() == 0.0)
    {
        let top = p.home.y_max;
        let r = play_radius(profile, top);
        let clear = all.iter().filter(|q| q.home != p.home).all(|q| {
            let below = top - q.home.y_max;
            if q.terrace || !(0.3..OVERHANG).contains(&below) {
                return true;
            }
            // Gear segments pass everywhere on their ring.
            if q.turns() {
                return false;
            }
            gap_between(profile, &p.home, &q.home) - sway(q, r) >= CLEARANCE
        });
        // Long pylon swings may arrive from any direction, including below.
        let swung_to = all.iter().any(|q| {
            q.route.is_some()
                && q.route.map(i64::from) == steps(p, -1)
                && !q.terrace
                && gap_between(profile, &p.home, &q.home) > 7.0
        });
        p.solid = clear && !swung_to;
    }
}

/// Where the route arrives under a floor at `top`, and the opening it needs.
///
/// The hatch spans every hop whose arc would otherwise end against the floor's
/// underside: the last ledge always, and each hop before it that lands too
/// close to the stone to fit a jump beneath.
fn way_up(platforms: &[Platform], profile: &TowerProfile, top: f32) -> (f32, Hatch) {
    /// A hop needs this much between its landing and the floor above: the
    /// floor itself, headroom, the player, and the top of the jump's arc.
    const JUMP_ROOM: f32 = 3.4;
    /// How much of the ledge a hop starts from is left open to the sky.
    const RUN_UP: f32 = 1.5;
    const MARGIN: f32 = 1.3;
    let r = play_radius(profile, top);
    let mut route = platforms.iter().rev().filter(|p| p.route.is_some());
    let Some(last) = route.next() else {
        return (0.0, Hatch::Everywhere);
    };

    let arrival = last.home.theta;
    if last.turns() {
        return (arrival, Hatch::Everywhere);
    }
    // Extent in metres either side of the last ledge's centre.
    let reach = |p: &Platform| p.home.half_theta * r + sway(p, r);
    let (mut lo, mut hi) = (-reach(last) - MARGIN, reach(last) + MARGIN);
    let mut landing = last;
    for from in route {
        let tight = landing.home.y_max > top - JUMP_ROOM;
        if !tight || from.terrace {
            break;
        }
        if from.turns() {
            return (arrival, Hatch::Everywhere);
        }
        let c = delta_theta(arrival, from.home.theta) * r;
        // Open the whole ledge if it is tight too, else just its near end.
        let (mut a, mut b) = (c - reach(from), c + reach(from));
        if from.home.y_max > top - JUMP_ROOM {
            (a, b) = (a - MARGIN, b + MARGIN);
        } else if c >= 0.0 {
            b = b.min(a + RUN_UP);
        } else {
            a = a.max(b - RUN_UP);
        }
        lo = lo.min(a);
        hi = hi.max(b);
        landing = from;
    }
    let half = (hi - lo) * 0.5;
    if half > PI * r * 0.8 {
        return (arrival, Hatch::Everywhere);
    }
    let hatch = Hatch::At {
        theta: wrap_theta(arrival + (lo + hi) * 0.5 / r),
        half: half.max(2.6),
    };
    (arrival, hatch)
}

/// Bearings on one floor that are already spoken for, in metres from where
/// the route arrives.
struct Plan {
    arrival: f32,
    r: f32,
    /// Middle and half width of each.
    taken: Vec<(f32, f32)>,
}

impl Plan {
    fn new(arrival: f32, hatch: Hatch, r: f32) -> Self {
        let taken = match hatch {
            Hatch::At { theta, half } => vec![(delta_theta(arrival, theta) * r, half)],
            _ => vec![],
        };
        Self { arrival, r, taken }
    }

    /// Keep out from under anything low over a floor at `y`.
    fn avoid(&mut self, boxes: impl Iterator<Item = CylAabb>, y: f32) {
        for b in boxes.filter(|b| b.y_max > y + 0.1 && b.y_min < y + 4.0) {
            let at = delta_theta(self.arrival, b.theta) * self.r;
            self.taken.push((at, b.half_theta * self.r));
        }
    }

    /// The nearest place to `want` metres along, on the same side of the
    /// opening if possible, where something `half` wide stands clear.
    fn place(&mut self, want: f32, half: f32) -> f32 {
        let around = std::f32::consts::PI * self.r;
        let free = |x: f32| {
            let clear = |(at, w): &(f32, f32)| {
                let d = delta_theta(x / self.r, at / self.r).abs() * self.r;
                d > w + half + 0.35
            };
            self.taken.iter().all(clear)
        };
        let out = want.signum();
        let steps = (around / 0.25) as i32;
        let x = (0..steps)
            .map(|k| want + out * k as f32 * 0.25)
            .chain((0..steps).map(|k| want - out * k as f32 * 0.25))
            .find(|x| free(*x))
            .unwrap_or(want);
        self.taken.push((x, half));
        wrap_theta(self.arrival + x / self.r)
    }
}

/// Deterministically expand a stage definition; no climbability guarantee.
pub fn expand(index: usize, def: &StageDef, seed: u64) -> Stage {
    let profile = TowerProfile::new(def.profile.clone());
    let mut b = Builder::new(&profile);
    let mut shrines = vec![];
    let mut mooring = None;
    // Each floor above the ground: its height, where the route arrives, how
    // it opens, and the shrine it was promised.
    let mut floors: Vec<(f32, f32, Hatch, Option<f32>)> = vec![];
    // Posts that casting may hand to somebody else.
    let mut open: Vec<usize> = vec![];
    b.terrace(0.0, Hatch::None);
    let mut floor = 0.0;
    for (i, s) in def.sections.iter().enumerate() {
        match &s.content {
            Section::Authored {
                features,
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
                features.iter().for_each(|f| b.feature(f, 0.0));
                if let Err(e) = b.resolve() {
                    log::error!("{}: {e}", def.name);
                }
                b.hazards.extend(hazards.iter().map(|h| Hazard {
                    kind: h.kind,
                    aabb: CylAabb::from_arc(h.start, h.end, h.y, h.y + h.h),
                    period: h.period,
                    duty: h.duty,
                    offset: h.offset,
                    on: None,
                }));
                b.anchors
                    .extend(anchors.iter().map(|&(theta, y)| Anchor::fixed(theta, y)));
                b.spawns.extend(enemies.iter().copied());
                b.torches.extend(torches.iter().copied());
            }
            Section::Procedural(band) => {
                let mix = seed.wrapping_mul(0x9E37_79B9).wrapping_add(i as u64 * 131);
                let from = b.spawns.len();
                generate(&mut b, band, floor, s.top, Rng::new(band.seed ^ mix));
                open.extend(from..b.spawns.len());
            }
        }
        // Where the critical path meets the terrace.
        let (arrival, hatch) = way_up(&b.platforms, &profile, s.top);
        b.terrace(s.top, hatch);
        floors.push((s.top, arrival, hatch, s.shrine));
        floor = s.top;
    }
    // Only now that everything else is up can the floors be furnished: on
    // stone, clear of the way up, of the ledges above, and of each other.
    let mut gate = 0.0;
    for (i, (y, arrival, hatch, shrine)) in floors.iter().copied().enumerate() {
        let r = play_radius(&profile, y);
        let mut plan = Plan::new(arrival, hatch, r);
        let ledges = b.platforms.iter().filter(|p| !p.terrace);
        plan.avoid(ledges.map(|p| p.home), y);
        let doors = b.props.iter().filter_map(|p| match p.kind {
            PropKind::Door { .. } => Some(CylAabb::new(p.theta, 1.45 / r, p.y, p.y + 3.2)),
            PropKind::Window { .. } => Some(CylAabb::new(p.theta, 1.9 / r, p.y - 2.3, p.y + 2.9)),
            PropKind::Chain { .. } | PropKind::Plume { .. } | PropKind::Facade { .. } => {
                Some(p.area(r))
            }
            _ => None,
        });
        plan.avoid(doors, y);
        if i + 1 == floors.len() {
            gate = plan.place(-4.5, 1.95);
        }
        if let Some(offset) = shrine {
            shrines.push(Shrine {
                theta: plan.place(offset, 1.35),
                y,
            });
        }
        if let Some(to) = def.mooring.filter(|_| i == 0) {
            mooring = Some(Mooring {
                theta: plan.place(-7.0, 1.2),
                y,
                to,
            });
        }
    }
    lay_stone(&mut b.platforms, &profile);
    let mut course = Course::new(b.platforms, b.hazards, b.anchors).with_props(b.props);
    match def.quirk {
        Some(Quirk::Gravity(g)) => course.gravity = g,
        Some(Quirk::Lean(a)) => course.lean = a,
        _ => {}
    }
    let (mut spawns, torches) = (b.spawns, b.torches);
    cast(def, seed, &profile, &mut course, &mut spawns, &open);
    let (drums, hoists) = (b.drums, b.hoists);
    Stage {
        index,
        tier: index + 2 * def.ascent as usize,
        gate,
        palette: def.look(),
        height: def.height(),
        seed,
        course,
        spawns,
        shrines,
        mooring,
        torches,
        drums,
        hoists,
        profile,
        def: def.clone(),
    }
}

/// A short stage of stratum `index` built around one kind of set-piece.
#[cfg(test)]
pub fn trial(index: usize, piece: PieceKind, seed: u64) -> Stage {
    let mut def = stage_def(index);
    let mut band = def
        .sections
        .iter()
        .find_map(|s| match &s.content {
            Section::Procedural(b) => Some(b.clone()),
            _ => None,
        })
        .expect("every stage has a generated section");
    band.styles = vec![(LedgeStyle::Static, 0.02)];
    band.pieces = vec![(piece, 1.0)];
    (band.extras, band.hazards) = (vec![], vec![]);
    def.sections = vec![SectionDef {
        top: 30.0,
        shrine: None,
        content: Section::Procedural(band),
    }];
    expand(index, &def, seed)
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
    let mut last_piece = None;
    let mut next_enemy = floor + band.enemy_every * rng.range(0.7, 1.2);
    let weigh = |w: f32, v: &[f32]| w / (w + v.iter().sum::<f32>()).max(1e-3);
    let styles: Vec<f32> = band.styles.iter().map(|s| s.1).collect();
    let piece_share = weigh(band.pieces.iter().map(|p| p.1).sum(), &styles);

    while top - y > band.rise.1 {
        let hurried = last == LedgeStyle::Crumble || last_piece == Some(PieceKind::Cracked);
        let piece = (rng.chance(piece_share))
            .then(|| {
                let fits =
                    |p: PieceKind| Some(p) != last_piece && p.fits(top - y, y == floor, hurried);
                pick_piece(&mut rng, &band.pieces, fits)
            })
            .flatten();
        if let Some(piece) = piece {
            if rng.chance(band.turn) {
                dir = -dir;
            }
            let at = Cursor { theta, y, half };
            let jump = (
                rng.range(band.gap.0, band.gap.1),
                rng.range(band.rise.0, band.rise.1),
            );
            let end = piece.build(b, at, dir, jump, &mut rng);
            (theta, y, half) = (end.theta, end.y, end.half);
            (last, last_piece) = (LedgeStyle::Static, Some(piece));
            if rng.chance(0.55) {
                b.torches.push((theta, y + 2.3));
            }
            if half > 1.4 && piece != PieceKind::Vista {
                hang_extras(b, band, end, top - y, &mut rng);
            }
            continue;
        }
        last_piece = None;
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
                b.anchors
                    .push(Anchor::fixed(mid, prev.1 + rng.range(6.6, 7.6)));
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
        if style == LedgeStyle::Static && half > 1.4 {
            let at = Cursor { theta, y, half };
            hang_extras(b, band, at, top - y, &mut rng);
        }
    }
}

/// Draw one of the set-pieces that suit this spot.
fn pick_piece(
    rng: &mut Rng,
    pieces: &[(PieceKind, f32)],
    suits: impl Fn(PieceKind) -> bool,
) -> Option<PieceKind> {
    let fits: Vec<_> = pieces.iter().filter(|(p, _)| suits(*p)).copied().collect();
    pick(rng, &fits)
}

/// At most one extra per ledge, so none of them gets in another's way.
fn hang_extras(b: &mut Builder, band: &BandDef, at: Cursor, up: f32, rng: &mut Rng) {
    for (extra, chance) in &band.extras {
        if rng.chance(*chance) {
            extra.hang(b, at, up, rng);
            return;
        }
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
            // Cast later, never drawn here.
            _ => (0.0, 0.0),
        };
        b.spawns.push(EnemySpawn {
            kind,
            theta: wrap_theta(theta + dt / r),
            y: y + dy,
            asleep: None,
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
                    on: None,
                });
                break;
            }
        }
    }
}

/// Horizontal clearance in metres between two platforms (0 when overlapping).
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
    fn every_stratum_has_a_warden_and_a_chain_to_a_tower_on_its_horizon() {
        let mut quirks = 0;
        for i in 0..STAGE_COUNT {
            let def = stage_def(i);
            assert!(def.warden.is_some(), "{} is unguarded", def.name);
            let to = def.mooring.expect("a mooring");
            let there = def.horizon.iter().find(|t| t.silhouette == to);
            assert!(
                there.is_some_and(|t| t.linked_chains),
                "{} to {to:?}",
                def.name
            );
            let s = expand(i, &def, 3);
            let m = s.mooring.expect("placed on the first floor");
            assert_eq!(m.y, def.sections[0].top);
            let t = tower_def(i);
            assert!(t.warden.is_none() && t.mooring.is_none() && t.unlocks.is_empty());
            assert!(t.height() < 60.0, "{} is no short climb", t.name);
            assert!(
                !expand(i, &t, 0).shrines.is_empty(),
                "{} has no prize",
                t.name
            );
            quirks += t.quirk.is_some() as u32;
        }
        assert!(quirks >= 3);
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
                // From a terrace you can walk to wherever the next ledge is;
                // anywhere else, a long way across needs something to carry
                // you over it.
                let level = |y: f32| (y - a.home.y_max).abs() < 13.0;
                let carried = s.course.props.iter().any(|p| {
                    use crate::game::props::PropKind as K;
                    level(p.y)
                        && matches!(
                            p.kind,
                            K::Window { .. }
                                | K::Door { .. }
                                | K::Chain { .. }
                                | K::Pylon
                                | K::Keyway { .. }
                        )
                }) || s
                    .course
                    .anchors
                    .iter()
                    .any(|a| a.sweep != Sweep::Fixed && level(a.y));
                let gap = gap_between(&s.profile, &a.home, &b.home);
                let easy = a.terrace || a.turns() || b.turns() || gap < 14.0;
                assert!(easy || carried, "{gap} m at {} in {i}", b.home.y_max);
            }
        }
    }

    /// The spec's own yardstick: a good third of the climb should be made of
    /// architecture that does something.
    #[test]
    fn flat_shelves_are_no_longer_the_rule() {
        for i in 0..STAGE_COUNT {
            let (mut built, mut all) = (0, 0);
            let mut kinds = std::collections::BTreeSet::new();
            for seed in 0..12 {
                let s = expand(i, &stage_def(i), seed);
                let route = s.course.route();
                for step in &route {
                    let p = &s.course.platforms[step[0] as usize];
                    let new = p.look != Look::Plain
                        || p.spin != 0.0
                        || matches!(
                            p.kind,
                            PlatformKind::Piston { .. }
                                | PlatformKind::Tilt { .. }
                                | PlatformKind::Hatch { .. }
                                | PlatformKind::Orbit { .. }
                        );
                    if new {
                        kinds.insert(
                            format!("{:?}{:?}{}", p.look, p.kind, p.spin != 0.0)[..9].to_string(),
                        );
                    }
                    built += new as u32;
                    all += !p.terrace as u32;
                }
                // Portals, doors and chains stand in for a ledge each.
                let props = s.course.props.iter();
                built += props
                    .filter(|p| {
                        use crate::game::props::PropKind as K;
                        matches!(
                            p.kind,
                            K::Window { .. }
                                | K::Door { .. }
                                | K::Chain { .. }
                                | K::Pylon
                                | K::Plume { .. }
                        )
                    })
                    .count() as u32
                    / 2;
                let arms = s.course.anchors.iter().map(|a| match a.sweep {
                    Sweep::Fixed => 0.0,
                    Sweep::Crane { .. } => 1.0,
                    // These come in pairs.
                    Sweep::Astrolabe { .. } => 0.5,
                });
                built += arms.sum::<f32>() as u32;
            }
            let share = built as f32 / all as f32;
            println!(
                "{i}: {:.0}% of {all} steps, {} kinds",
                share * 100.0,
                kinds.len()
            );
            assert!(
                share > 0.30,
                "stratum {i} is only {:.0}% new",
                share * 100.0
            );
        }
    }

    #[test]
    fn what_looks_solid_is_solid_and_never_traps_you() {
        for i in 0..STAGE_COUNT {
            let (mut stone, mut grates) = (0, 0);
            for seed in 0..12 {
                let mut s = expand(i, &stage_def(i), seed);
                let _ = s.prove(&tech_through(i), &|_| {});
                let all = &s.course.platforms;
                for p in all.iter().filter(|p| !p.is_wall() && !p.terrace) {
                    stone += p.solid as u32;
                    grates += !p.solid as u32;
                    assert!(
                        !p.solid || p.kind == PlatformKind::Static,
                        "moving ledges must stay passable: {:?}",
                        p.kind
                    );
                }
                // Every floor above the ground has a way up through it.
                for top in s.def.sections.iter().map(|x| x.top) {
                    assert!(
                        all.iter()
                            .any(|p| p.terrace && !p.solid && p.home.y_max == top),
                        "{} floor {top} is sealed",
                        s.def.name
                    );
                }
            }
            assert!(stone > 20, "{i}: hardly any stone ({stone})");
            assert!(grates > 20, "{i}: hardly any grates ({grates})");
        }
    }
}
