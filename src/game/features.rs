//! The level vocabulary: what a stage file can ask for beyond a flat shelf,
//! and how each request becomes platforms, props and anchors.
//!
//! Gameplay happens on one curved surface, so `r_offset` changes how far the
//! masonry stands out, not where the player collides with it.

use crate::game::physics::play_radius;
use crate::game::platforms::{Anchor, Hazard, Look, Platform, PlatformKind, Sweep};
use crate::game::props::{Prop, PropKind};
use crate::game::stage::{EnemyKind, EnemySpawn, LEDGE_THICKNESS};
use crate::math::cylindrical::{CylAabb, TowerProfile, wrap_theta};
use serde::Deserialize;
use std::f32::consts::TAU;

/// When a telescoping brick is out: for `duty` of every `period` seconds.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct AnimCurve {
    pub period: f32,
    pub duty: f32,
    #[serde(default)]
    pub offset: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub enum GargoyleState {
    /// A small, steady perch.
    WeatheredStone,
    /// Trembles underfoot, then shears off and can be ridden down.
    Cracked,
    /// Bolted to the wall until someone comes near, then takes wing.
    Awakening { wake_radius_m: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub enum PropDef {
    Bell {
        shockwave_arc_rad: f32,
        freeze_duration_s: f32,
    },
    /// Leads to the portal whose `linked_id` is `exit_id`.
    StainedGlassPortal {
        exit_id: u32,
        exit_boost: f32,
    },
    /// `exit_y` is the floor on the far side.
    CryptDoorway {
        exit_theta: f32,
        exit_y: f32,
    },
    Gargoyle {
        state: GargoyleState,
    },
    /// Folded against the wall until its pin, 2.4 m above, is sheared.
    HingeBridge {
        length_rad: f32,
        pin_hp: u8,
    },
    BoilerHatch {
        launch_vel: (f32, f32),
        charge_time_s: f32,
    },
    ParryPylon,
    ChainCurtain {
        count: u32,
        spacing_m: f32,
        length_m: f32,
    },
    SteamPlume {
        height_m: f32,
        /// Sideways push while the louvres are shut, and their cycle.
        #[serde(default)]
        lean: f32,
        #[serde(default)]
        louvre_s: f32,
    },
    /// Breaks into a falling staircase of `slabs`.
    CrackedFacade {
        height_m: f32,
        slabs: u32,
    },
    /// Floor that only a slam or a long fall goes through.
    CrackedSlab,
    Ember,
    /// Marks a gap that is crossed by turning the tower this way.
    Keyway {
        push: f32,
    },
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub enum TowerFeature {
    /// Arc ledge, optionally moving, and optionally sliding out of the wall.
    Ledge {
        theta: (f32, f32),
        y: f32,
        #[serde(default = "thickness")]
        h: f32,
        #[serde(default)]
        r_offset: f32,
        #[serde(default)]
        piston_curve: Option<AnimCurve>,
        #[serde(default = "plain")]
        kind: PlatformKind,
        /// Not part of the critical path.
        #[serde(default)]
        side: bool,
    },
    /// Helical ramp or flying buttress between two `(theta, y, r_offset)`.
    Slope {
        start: (f32, f32, f32),
        end: (f32, f32, f32),
        /// Extra running speed downhill, in m/s.
        #[serde(default)]
        slide_boost: f32,
        #[serde(default)]
        side: bool,
    },
    /// Something that reacts instead of simply blocking movement.
    Prop {
        kind: PropDef,
        theta: f32,
        y: f32,
        /// Half width, for the kinds that have one.
        #[serde(default = "prop_radius")]
        radius_m: f32,
        /// Name that other props can refer to.
        #[serde(default)]
        linked_id: Option<u32>,
        #[serde(default)]
        side: bool,
    },
    /// A band of the tower that turns, carrying whatever is on it. Ledges at
    /// one height count as a single step of the route.
    DrumRing {
        y_band: (f32, f32),
        /// Radians per second.
        omega: f32,
        children: Vec<TowerFeature>,
    },
    /// Beam on an axle; a counterweighted one throws hard landings upward.
    PivotBeam {
        anchor: (f32, f32),
        span_rad: f32,
        /// Metres each end can dip.
        max_tilt: f32,
        counterweight: bool,
        #[serde(default)]
        side: bool,
    },
    /// A great upright gear whose teeth are footholds.
    GearWheel {
        hub: (f32, f32),
        radius_m: f32,
        teeth: u32,
        /// Seconds per turn; negative turns the other way.
        period_s: f32,
        #[serde(default)]
        side: bool,
    },
    /// Slag buckets endlessly climbing between two heights.
    BucketChain {
        theta: f32,
        y: (f32, f32),
        count: u32,
        period_s: f32,
        #[serde(default)]
        side: bool,
    },
    /// A grapple point on a slewing gantry or an orbiting astrolabe.
    Crane { theta: f32, y: f32, sweep: Sweep },
}

fn thickness() -> f32 {
    LEDGE_THICKNESS
}

fn plain() -> PlatformKind {
    PlatformKind::Static
}

fn prop_radius() -> f32 {
    1.0
}

/// A band of wall that turns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drum {
    pub y0: f32,
    pub y1: f32,
    pub omega: f32,
}

/// A great gear on the tower's face, or the chain loop of a bucket hoist.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hoist {
    pub theta: f32,
    pub y: f32,
    /// Horizontal and vertical radius in metres.
    pub rx: f32,
    pub ry: f32,
    pub period: f32,
    /// A gear rather than a chain.
    pub gear: bool,
}

/// Accumulates a stage as features, sections and floors are laid down.
pub struct Builder<'a> {
    pub profile: &'a TowerProfile,
    pub platforms: Vec<Platform>,
    pub hazards: Vec<Hazard>,
    pub anchors: Vec<Anchor>,
    pub props: Vec<Prop>,
    pub drums: Vec<Drum>,
    pub hoists: Vec<Hoist>,
    pub spawns: Vec<EnemySpawn>,
    pub torches: Vec<(f32, f32)>,
    pub route: u32,
    /// Portals by name, and exits still to be resolved: `(prop, name)`.
    names: Vec<(u32, usize)>,
    exits: Vec<(usize, u32)>,
}

impl<'a> Builder<'a> {
    pub fn new(profile: &'a TowerProfile) -> Self {
        Self {
            profile,
            platforms: vec![],
            hazards: vec![],
            anchors: vec![],
            props: vec![],
            drums: vec![],
            hoists: vec![],
            spawns: vec![],
            torches: vec![],
            route: 0,
            names: vec![],
            exits: vec![],
        }
    }

    pub fn r(&self, y: f32) -> f32 {
        play_radius(self.profile, y)
    }

    /// Add a platform, on the current route step or off the route. Returns
    /// its id.
    pub fn put(&mut self, mut p: Platform, on_route: bool) -> u32 {
        p.route = on_route.then_some(self.route);
        self.platforms.push(p);
        self.platforms.len() as u32 - 1
    }

    /// Add a platform as a route step of its own.
    pub fn step(&mut self, p: Platform) -> u32 {
        let id = self.put(p, true);
        self.route += 1;
        id
    }

    pub fn add(&mut self, kind: PlatformKind, aabb: CylAabb, on_route: bool) {
        self.put(Platform::new(kind, aabb), on_route);
    }

    pub fn prop(&mut self, p: Prop) -> usize {
        self.props.push(p);
        self.props.len() - 1
    }

    /// Ledge box centred on `theta`, `width` metres wide, with its top at `y`.
    pub fn slab(&self, theta: f32, y: f32, width: f32) -> CylAabb {
        CylAabb::new(theta, width * 0.5 / self.r(y), y - LEDGE_THICKNESS, y)
    }

    // --- Pieces shared by authored and generated sections --------------------

    /// Teeth of a gear, or buckets on a chain, as one route step.
    #[allow(clippy::too_many_arguments)]
    pub fn hoist(
        &mut self,
        (theta, y): (f32, f32),
        (rx, ry): (f32, f32),
        count: u32,
        period: f32,
        width: f32,
        gear: bool,
        on_route: bool,
    ) {
        let r = self.r(y);
        for k in 0..count {
            let kind = PlatformKind::Orbit {
                rx: rx / r,
                ry,
                period,
                phase: TAU * k as f32 / count as f32,
            };
            let look = if gear { Look::Tooth } else { Look::Bucket };
            let home = CylAabb::new(theta, width * 0.5 / r, y - 0.42, y);
            self.put(Platform::new(kind, home).looking(look), on_route);
        }
        if on_route {
            self.route += 1;
        }
        self.hoists.push(Hoist {
            theta,
            y,
            rx,
            ry,
            period,
            gear,
        });
    }

    /// Hang `count` chains from `y`, `spacing` metres apart along `dir`.
    pub fn chains(&mut self, (theta, y): (f32, f32), count: u32, spacing: f32, len: f32) {
        let r = self.r(y);
        for k in 0..count {
            let t = theta + spacing * k as f32 / r;
            self.prop(Prop::new(PropKind::Chain { len }, t, y));
        }
    }

    /// Cracked masonry rising from `y`, hiding a staircase of rubble.
    pub fn facade(&mut self, theta: f32, y: f32, half: f32, h: f32, slabs: u32) {
        let r = self.r(y + h * 0.5);
        let links = (0..slabs)
            .map(|k| {
                let side = if k % 2 == 0 { -1.0 } else { 1.0 };
                let top = y + 2.4 + (h - 1.0) * k as f32 / slabs.max(1) as f32;
                let kind = PlatformKind::Shard {
                    delay: 0.10 + 0.16 * k as f32,
                    speed: 1.0,
                };
                let home = CylAabb::new(theta + side * half * 0.5 / r, 0.95 / r, top - 0.55, top);
                self.put(Platform::new(kind, home), false)
            })
            .collect();
        self.prop(Prop::new(PropKind::Facade { half, h }, theta, y).linked(links));
    }

    /// Drawbridge at floor height `y`, with the pin that holds it.
    pub fn bridge(&mut self, theta: f32, y: f32, width: f32, hp: u8, pin: f32) {
        let home = self.slab(theta, y, width);
        let id = self.put(Platform::new(PlatformKind::Bridge, home), false);
        self.prop(Prop::new(PropKind::Pin { hp }, pin, y + 2.4).linked(vec![id]));
    }

    /// A pair of crypt doors, each leading to the other. Heights are floors.
    pub fn crypt(&mut self, a: (f32, f32), b: (f32, f32)) {
        self.prop(Prop::new(PropKind::Door { exit: b }, a.0, a.1));
        self.prop(Prop::new(PropKind::Door { exit: a }, b.0, b.1));
    }

    /// A pair of windows, each leading to the other. Heights are centres.
    pub fn windows(&mut self, a: (f32, f32), b: (f32, f32), boost: f32) {
        let i = self.props.len();
        for (exit, (theta, y)) in [(i + 1, a), (i, b)] {
            self.prop(Prop::new(PropKind::Window { exit, boost }, theta, y));
        }
    }

    // --- Authored features ----------------------------------------------------

    /// Lay down one authored feature. `spin` is that of the drum it sits on.
    pub fn feature(&mut self, f: &TowerFeature, spin: f32) {
        match f {
            TowerFeature::Ledge {
                theta,
                y,
                h,
                r_offset,
                piston_curve,
                kind,
                side,
            } => {
                let kind = piston_curve.map_or(*kind, |c| PlatformKind::Piston {
                    period: c.period,
                    duty: c.duty,
                    offset: c.offset,
                });
                let home = CylAabb::from_arc(theta.0, theta.1, y - h, *y);
                let mut p = Platform::new(kind, home).spinning(spin);
                p.jut = *r_offset;
                let on_route = !side && kind != PlatformKind::Wall;
                self.put(p, on_route);
                if on_route && spin == 0.0 {
                    self.route += 1;
                }
            }
            TowerFeature::Slope {
                start,
                end,
                slide_boost,
                side,
            } => {
                let (a, b) = ((start.0, start.1), (end.0, end.1));
                let mut p = Platform::ramp(a, b, LEDGE_THICKNESS, *slide_boost).spinning(spin);
                p.jut = (start.2 + end.2) * 0.5;
                self.put_step(p, !side);
            }
            TowerFeature::Prop {
                kind,
                theta,
                y,
                radius_m,
                linked_id,
                side,
            } => {
                let first = self.props.len();
                self.authored_prop(kind, (*theta, *y), *radius_m, !side);
                if let Some(name) = linked_id {
                    self.names.push((*name, first));
                }
            }
            TowerFeature::DrumRing {
                y_band,
                omega,
                children,
            } => {
                self.drums.push(Drum {
                    y0: y_band.0,
                    y1: y_band.1,
                    omega: *omega,
                });
                let mut level = None;
                for c in children {
                    if let TowerFeature::Ledge { y, side: false, .. } = c {
                        if level.is_some_and(|l| l != *y) {
                            self.route += 1;
                        }
                        level = Some(*y);
                    }
                    self.feature(c, *omega);
                }
                if level.is_some() {
                    self.route += 1;
                }
            }
            TowerFeature::PivotBeam {
                anchor,
                span_rad,
                max_tilt,
                counterweight,
                side,
            } => {
                let y = anchor.1;
                let home = CylAabb::new(anchor.0, span_rad * 0.5, y - 0.4, y);
                let kind = PlatformKind::Tilt {
                    max: *max_tilt,
                    sprung: *counterweight,
                };
                self.put_step(Platform::new(kind, home), !side);
            }
            TowerFeature::GearWheel {
                hub,
                radius_m,
                teeth,
                period_s,
                side,
            } => {
                let size = (*radius_m, *radius_m);
                self.hoist(*hub, size, *teeth, *period_s, 1.7, true, !side);
            }
            TowerFeature::BucketChain {
                theta,
                y,
                count,
                period_s,
                side,
            } => {
                let hub = (*theta, (y.0 + y.1) * 0.5);
                let size = (1.3, (y.1 - y.0) * 0.5);
                self.hoist(hub, size, *count, *period_s, 2.0, false, !side);
            }
            TowerFeature::Crane { theta, y, sweep } => {
                self.anchors.push(Anchor::moving(*theta, *y, *sweep));
            }
        }
    }

    fn put_step(&mut self, p: Platform, on_route: bool) {
        if on_route {
            self.step(p);
        } else {
            self.put(p, false);
        }
    }

    fn authored_prop(&mut self, k: &PropDef, (theta, y): (f32, f32), half: f32, on_route: bool) {
        let one = |kind| Prop::new(kind, theta, y);
        match *k {
            PropDef::Bell {
                shockwave_arc_rad,
                freeze_duration_s,
            } => {
                self.prop(one(PropKind::Bell {
                    arc: shockwave_arc_rad,
                    freeze: freeze_duration_s,
                }));
            }
            PropDef::StainedGlassPortal {
                exit_id,
                exit_boost,
            } => {
                let i = self.prop(one(PropKind::Window {
                    exit: 0,
                    boost: exit_boost,
                }));
                self.exits.push((i, exit_id));
            }
            PropDef::CryptDoorway { exit_theta, exit_y } => {
                self.crypt((theta, y), (wrap_theta(exit_theta), exit_y));
            }
            PropDef::Gargoyle { state } => match state {
                GargoyleState::Awakening { wake_radius_m } => self.spawns.push(EnemySpawn {
                    kind: EnemyKind::Gargoyle,
                    theta,
                    y,
                    asleep: Some(wake_radius_m),
                }),
                _ => {
                    let kind = if state == GargoyleState::Cracked {
                        PlatformKind::Fall
                    } else {
                        PlatformKind::Static
                    };
                    let home = self.slab(theta, y, half * 2.0);
                    let p = Platform::new(kind, home).looking(Look::Gargoyle);
                    self.put_step(p, on_route);
                }
            },
            PropDef::HingeBridge { length_rad, pin_hp } => {
                let width = length_rad * self.r(y);
                let pin = theta - length_rad * 0.5;
                self.bridge(theta, y, width, pin_hp, pin);
            }
            PropDef::BoilerHatch {
                launch_vel,
                charge_time_s,
            } => {
                let kind = PlatformKind::Hatch {
                    launch: launch_vel,
                    charge: charge_time_s,
                };
                let home = self.slab(theta, y, half * 2.0);
                self.put_step(Platform::new(kind, home), on_route);
            }
            PropDef::ParryPylon => {
                self.prop(one(PropKind::Pylon));
            }
            PropDef::ChainCurtain {
                count,
                spacing_m,
                length_m,
            } => self.chains((theta, y), count, spacing_m, length_m),
            PropDef::SteamPlume {
                height_m,
                lean,
                louvre_s,
            } => {
                self.prop(one(PropKind::Plume {
                    half,
                    h: height_m,
                    lean,
                    period: louvre_s,
                }));
            }
            PropDef::CrackedFacade { height_m, slabs } => {
                self.facade(theta, y, half, height_m, slabs);
            }
            PropDef::CrackedSlab => {
                let home = self.slab(theta, y, half * 2.0);
                self.put(Platform::new(PlatformKind::Slab, home), false);
            }
            PropDef::Ember => {
                self.prop(one(PropKind::Ember));
            }
            PropDef::Keyway { push } => {
                self.prop(one(PropKind::Keyway { push }));
            }
        }
    }

    /// Connect named portals. Fails on an exit nobody claims.
    pub fn resolve(&mut self) -> Result<(), String> {
        for (i, name) in std::mem::take(&mut self.exits) {
            let Some((_, to)) = self.names.iter().find(|(n, _)| *n == name) else {
                return Err(format!("no portal has linked_id {name}"));
            };
            if let PropKind::Window { exit, .. } = &mut self.props[i].kind {
                *exit = *to;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(text: &str) -> Result<(Vec<Platform>, Vec<Prop>, u32), String> {
        let features: Vec<TowerFeature> = ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(text)
            .map_err(|e| e.to_string())?;
        let profile = TowerProfile::new(vec![(0.0, 12.0)]);
        let mut b = Builder::new(&profile);
        for f in &features {
            b.feature(f, 0.0);
        }
        b.resolve()?;
        Ok((b.platforms, b.props, b.route))
    }

    #[test]
    fn every_feature_reads_from_ron_and_takes_its_place_on_the_route() {
        let (p, props, route) = build(
            "[
            Ledge(theta: (6.1, 0.2), y: 2.0),
            Ledge(theta: (0.3, 0.5), y: 4.0, r_offset: 0.3,
                  piston_curve: (period: 4.0, duty: 0.6)),
            Slope(start: (0.6, 4.0, 0.0), end: (1.2, 7.0, 0.0), slide_boost: 5.0),
            PivotBeam(anchor: (1.5, 8.0), span_rad: 0.4, max_tilt: 0.8, counterweight: true),
            DrumRing(y_band: (9.0, 12.0), omega: 0.2, children: [
                Ledge(theta: (0.0, 0.3), y: 10.0), Ledge(theta: (2.0, 2.3), y: 10.0),
                Ledge(theta: (1.0, 1.3), y: 11.8),
            ]),
            GearWheel(hub: (2.0, 14.0), radius_m: 3.0, teeth: 5, period_s: -8.0),
            BucketChain(theta: 2.5, y: (14.0, 20.0), count: 2, period_s: 6.0),
            Crane(theta: 3.0, y: 22.0, sweep: Crane(amp: 0.4, period: 6.0, phase: 0.0)),
            Prop(kind: Gargoyle(state: WeatheredStone), theta: 3.0, y: 20.0, radius_m: 0.8),
            Prop(kind: Gargoyle(state: Cracked), theta: 3.2, y: 22.0, radius_m: 0.8),
            Prop(kind: BoilerHatch(launch_vel: (0.0, 24.0), charge_time_s: 0.6), theta: 3.4, y: 24.0),
            Prop(kind: Bell(shockwave_arc_rad: 6.28, freeze_duration_s: 4.0), theta: 3.4, y: 27.0),
            Prop(kind: StainedGlassPortal(exit_id: 2, exit_boost: 5.0), theta: 3.6, y: 26.0,
                 linked_id: 1),
            Prop(kind: StainedGlassPortal(exit_id: 1, exit_boost: 5.0), theta: 4.4, y: 33.0,
                 linked_id: 2),
            Prop(kind: CryptDoorway(exit_theta: 1.0, exit_y: 30.0), theta: 4.1, y: 30.0),
            Prop(kind: HingeBridge(length_rad: 0.4, pin_hp: 2), theta: 4.6, y: 30.0),
            Prop(kind: ChainCurtain(count: 3, spacing_m: 3.0, length_m: 5.0), theta: 5.0, y: 38.0),
            Prop(kind: SteamPlume(height_m: 8.0, lean: 5.0, louvre_s: 4.0), theta: 5.2, y: 30.0),
            Prop(kind: CrackedFacade(height_m: 7.0, slabs: 4), theta: 5.4, y: 30.0),
            Prop(kind: CrackedSlab, theta: 5.6, y: 30.0), Prop(kind: ParryPylon, theta: 5.8, y: 30.0),
            Prop(kind: Ember, theta: 5.9, y: 30.0),
            ]",
        )
        .unwrap();
        // 4 single steps, 2 on the drum, wheel, buckets, 2 gargoyles, hatch.
        assert_eq!(route, 11);
        let steps: std::collections::BTreeSet<_> = p.iter().filter_map(|x| x.route).collect();
        assert_eq!(steps.len(), 11);
        let drum: Vec<_> = p.iter().filter(|x| x.spin != 0.0).collect();
        assert_eq!(drum[0].route, drum[1].route, "one height, one step");
        assert_ne!(drum[0].route, drum[2].route);
        let windows: Vec<_> = props
            .iter()
            .filter_map(|x| match x.kind {
                PropKind::Window { exit, .. } => Some(props[exit].theta),
                _ => None,
            })
            .collect();
        assert_eq!(windows, [4.4, 3.6], "each leads to the other");
        assert_eq!(props.iter().filter(|x| !x.links.is_empty()).count(), 2);
    }

    #[test]
    fn dangling_portals_are_reported() {
        let e = build(
            "[Prop(kind: StainedGlassPortal(exit_id: 9, exit_boost: 1.0), theta: 1.0, y: 2.0)]",
        );
        assert!(e.unwrap_err().contains('9'));
    }
}
