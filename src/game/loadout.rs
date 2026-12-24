//! Weapons and relics: the roguelite half of a climb. Everything here lasts
//! for one run; movement tech is permanent and lives in `player.rs`.

use crate::engine::pixel::Rgb8;
use crate::game::hero::BladeLook;
use crate::game::player::{TORQUE, Tech, TechSet};
use crate::math::rng::Rng;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Blade {
    #[default]
    HunterSword,
    HalberdSaw,
    PneumaticRapier,
    ThermalGreatsword,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Gun {
    #[default]
    BoltCaster,
    CrossbowRailgun,
    AlchemicalFlak,
    ArcThrower,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Relic {
    VampiricOil,
    AetherCapacitor,
    HeavyBallast,
    ReinforcedHull,
    CoolantSigil,
    ThornedPauldrons,
    ExecutionersGear,
    Stormglass,
    BellringersCuff,
    GlaziersEye,
    ConductorLinks,
    WreckersSeal,
    MillstoneKey,
    CometCore,
    BoilerHeart,
}

#[derive(Debug, Clone, Copy)]
pub struct BladeStats {
    pub damage: f32,
    /// Forward reach and vertical coverage in metres.
    pub reach: f32,
    pub tall: f32,
    /// Seconds per swing.
    pub time: f32,
    /// Times one swing can hit the same enemy.
    pub hits: u32,
    /// Damage dealt over time after a hit.
    pub burn: f32,
    pub knock: f32,
    pub look: BladeLook,
}

#[derive(Debug, Clone, Copy)]
pub struct GunStats {
    pub damage: f32,
    pub speed: f32,
    pub life: f32,
    pub pellets: u32,
    pub pierce: bool,
    /// Instant chaining lightning instead of a projectile.
    pub arc: bool,
    /// Flies right round the tower, and back to whoever fired it.
    pub orbits: bool,
    /// Ammo cells per shot.
    pub cost: f32,
    pub cooldown: f32,
    pub color: Rgb8,
}

fn look(length: f32, width: f32, glow: Rgb8, edge_lit: bool, saw: bool) -> BladeLook {
    BladeLook {
        length,
        width,
        glow,
        edge_lit,
        saw,
    }
}

impl Blade {
    pub fn stats(self) -> BladeStats {
        match self {
            Blade::HunterSword => BladeStats {
                damage: 2.0,
                reach: 2.2,
                tall: 2.2,
                time: 0.27,
                hits: 1,
                burn: 0.0,
                knock: 5.0,
                look: look(24.0, 1.5, [150, 220, 255], false, false),
            },
            Blade::HalberdSaw => BladeStats {
                damage: 1.1,
                reach: 2.8,
                tall: 2.4,
                time: 0.44,
                hits: 3,
                burn: 0.0,
                knock: 3.0,
                look: look(29.0, 1.2, [255, 176, 72], false, true),
            },
            Blade::PneumaticRapier => BladeStats {
                damage: 1.3,
                reach: 2.6,
                tall: 1.5,
                time: 0.155,
                hits: 1,
                burn: 0.0,
                knock: 2.0,
                look: look(29.0, 0.8, [190, 255, 214], true, false),
            },
            Blade::ThermalGreatsword => BladeStats {
                damage: 4.0,
                reach: 2.9,
                tall: 2.7,
                time: 0.50,
                hits: 1,
                burn: 2.0,
                knock: 9.0,
                look: look(32.0, 2.8, [255, 120, 44], true, false),
            },
        }
    }
}

impl Gun {
    pub fn stats(self) -> GunStats {
        let base = GunStats {
            damage: 2.0,
            speed: 25.0,
            life: 0.75,
            pellets: 1,
            pierce: false,
            arc: false,
            orbits: true,
            cost: 1.0,
            cooldown: 0.24,
            color: [120, 230, 255],
        };
        match self {
            Gun::BoltCaster => base,
            Gun::CrossbowRailgun => GunStats {
                damage: 4.5,
                speed: 62.0,
                life: 0.42,
                pierce: true,
                cost: 1.5,
                cooldown: 0.48,
                color: [206, 160, 255],
                ..base
            },
            Gun::AlchemicalFlak => GunStats {
                damage: 1.1,
                speed: 23.0,
                life: 0.30,
                orbits: false,
                pellets: 6,
                cooldown: 0.38,
                color: [170, 255, 90],
                ..base
            },
            Gun::ArcThrower => GunStats {
                damage: 1.8,
                arc: true,
                orbits: false,
                cooldown: 0.32,
                color: [110, 170, 255],
                ..base
            },
        }
    }
}

/// Everything carried on this climb.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Loadout {
    pub blade: Blade,
    pub gun: Gun,
    pub relics: Vec<Relic>,
}

impl Loadout {
    pub fn has(&self, r: Relic) -> bool {
        self.relics.contains(&r)
    }

    pub fn max_ammo(&self) -> f32 {
        if self.has(Relic::CoolantSigil) {
            5.0
        } else {
            3.0
        }
    }

    /// Ammo cells recovered per second.
    pub fn ammo_rate(&self) -> f32 {
        if self.has(Relic::CoolantSigil) {
            1.1
        } else {
            0.55
        }
    }

    /// Metres the tower can be turned on one wind.
    pub fn torque(&self) -> f32 {
        if self.has(Relic::MillstoneKey) {
            TORQUE * 1.6
        } else {
            TORQUE
        }
    }

    pub fn bonus_hull(&self) -> i32 {
        if self.has(Relic::ReinforcedHull) {
            2
        } else {
            0
        }
    }

    pub fn take(&mut self, o: Offer) {
        match o {
            Offer::Blade(b) => self.blade = b,
            Offer::Gun(g) => self.gun = g,
            Offer::Relic(r) => {
                if !self.has(r) {
                    self.relics.push(r);
                }
            }
        }
    }

    pub fn owns(&self, o: Offer) -> bool {
        match o {
            Offer::Blade(b) => self.blade == b,
            Offer::Gun(g) => self.gun == g,
            Offer::Relic(r) => self.has(r),
        }
    }
}

/// Something a shrine can grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offer {
    Blade(Blade),
    Gun(Gun),
    Relic(Relic),
}

impl Offer {
    pub const POOL: [Offer; 21] = [
        Offer::Blade(Blade::HalberdSaw),
        Offer::Blade(Blade::PneumaticRapier),
        Offer::Blade(Blade::ThermalGreatsword),
        Offer::Gun(Gun::CrossbowRailgun),
        Offer::Gun(Gun::AlchemicalFlak),
        Offer::Gun(Gun::ArcThrower),
        Offer::Relic(Relic::VampiricOil),
        Offer::Relic(Relic::AetherCapacitor),
        Offer::Relic(Relic::HeavyBallast),
        Offer::Relic(Relic::ReinforcedHull),
        Offer::Relic(Relic::CoolantSigil),
        Offer::Relic(Relic::ThornedPauldrons),
        Offer::Relic(Relic::ExecutionersGear),
        Offer::Relic(Relic::Stormglass),
        Offer::Relic(Relic::BellringersCuff),
        Offer::Relic(Relic::GlaziersEye),
        Offer::Relic(Relic::ConductorLinks),
        Offer::Relic(Relic::WreckersSeal),
        Offer::Relic(Relic::MillstoneKey),
        Offer::Relic(Relic::CometCore),
        Offer::Relic(Relic::BoilerHeart),
    ];

    /// Relics that modify a technique, or a kind of architecture, are only
    /// offered once the climb has reached it.
    fn usable(self, tech: &TechSet) -> bool {
        match self {
            Offer::Relic(Relic::VampiricOil | Relic::AetherCapacitor) => tech.has(Tech::Dash),
            Offer::Relic(Relic::HeavyBallast) => tech.has(Tech::HeavySlam),
            Offer::Relic(Relic::WreckersSeal | Relic::BoilerHeart) => tech.has(Tech::DoubleJump),
            Offer::Relic(Relic::BellringersCuff | Relic::ConductorLinks) => tech.has(Tech::Dash),
            Offer::Relic(Relic::GlaziersEye) => tech.has(Tech::EightWayDash),
            _ => true,
        }
    }

    /// Does nothing on a tower that will not turn.
    pub fn needs_turning(self) -> bool {
        self == Offer::Relic(Relic::MillstoneKey)
    }

    pub fn name(self) -> &'static str {
        match self {
            Offer::Blade(b) => match b {
                Blade::HunterSword => "Hunter's Sword",
                Blade::HalberdSaw => "Halberd-Saw",
                Blade::PneumaticRapier => "Pneumatic Rapier",
                Blade::ThermalGreatsword => "Thermal Greatsword",
            },
            Offer::Gun(g) => match g {
                Gun::BoltCaster => "Bolt Caster",
                Gun::CrossbowRailgun => "Crossbow Railgun",
                Gun::AlchemicalFlak => "Alchemical Flak Cannon",
                Gun::ArcThrower => "Chain-Lightning Arc-Thrower",
            },
            Offer::Relic(r) => match r {
                Relic::VampiricOil => "Vampiric Oil",
                Relic::AetherCapacitor => "Aether Capacitor",
                Relic::HeavyBallast => "Heavy Ballast",
                Relic::ReinforcedHull => "Reinforced Hull",
                Relic::CoolantSigil => "Coolant Sigil",
                Relic::ThornedPauldrons => "Thorned Pauldrons",
                Relic::ExecutionersGear => "Executioner's Gear",
                Relic::Stormglass => "Stormglass",
                Relic::BellringersCuff => "Bellringer's Cuff",
                Relic::GlaziersEye => "Glazier's Eye",
                Relic::ConductorLinks => "Conductor Links",
                Relic::WreckersSeal => "Wrecker's Seal",
                Relic::MillstoneKey => "Millstone Key",
                Relic::CometCore => "Comet Core",
                Relic::BoilerHeart => "Boiler Heart",
            },
        }
    }

    pub fn category(self) -> &'static str {
        match self {
            Offer::Blade(_) => "KINETIC BLADE",
            Offer::Gun(_) => "RANGED RELIC",
            Offer::Relic(_) => "MODIFIER",
        }
    }

    pub fn describe(self) -> &'static str {
        match self {
            Offer::Blade(b) => match b {
                Blade::HunterSword => "Balanced steel. Three-part combo.",
                Blade::HalberdSaw => "Long reach. The saw bites three times with every swing.",
                Blade::PneumaticRapier => "Piston-driven thrusts, almost twice as fast.",
                Blade::ThermalGreatsword => {
                    "Slow, enormous, and still burning when it leaves the wound."
                }
            },
            Offer::Gun(g) => match g {
                Gun::BoltCaster => "A reliable bolt of cold light.",
                Gun::CrossbowRailgun => "A bolt too fast to see. Pierces everything in line.",
                Gun::AlchemicalFlak => "Six burning fragments. Ruinous up close.",
                Gun::ArcThrower => "Lightning that finds its own target, then finds two more.",
            },
            Offer::Relic(r) => match r {
                Relic::VampiricOil => "Killing within a breath of dashing repairs one hull.",
                Relic::AetherCapacitor => "Parrying a shot in mid-air grants an extra dash.",
                Relic::HeavyBallast => "Slams send a shockwave across thirty degrees of the tower.",
                Relic::ReinforcedHull => "Two more hull plates, fitted at once.",
                Relic::CoolantSigil => "Two more relic cells, recharging twice as fast.",
                Relic::ThornedPauldrons => "Whatever strikes you in melee is struck back.",
                Relic::ExecutionersGear => "Half again as much damage to wounded automatons.",
                Relic::Stormglass => "Every third strike that lands calls down an arc.",
                Relic::BellringersCuff => "A bell's golden ring wounds all it passes through.",
                Relic::GlaziersEye => "You leave stained glass in a burst of cutting shards.",
                Relic::ConductorLinks => {
                    "Kicking off a chain sends lightning to the nearest three."
                }
                Relic::WreckersSeal => "Falling masonry crushes those nearby and fills your cells.",
                Relic::MillstoneKey => {
                    "Turn the tower half as far again, and grind guards as it goes."
                }
                Relic::CometCore => "Shots strike twice as hard past the far side, and never you.",
                Relic::BoilerHeart => "When the tower throws you, you land like a slam.",
            },
        }
    }

    /// Everything of use at this point in the climb, in a random order.
    pub fn deal(rng: &mut Rng, tech: &TechSet) -> Vec<Offer> {
        let mut pool: Vec<Offer> = Self::POOL.into_iter().filter(|o| o.usable(tech)).collect();
        let mut line = Vec::with_capacity(pool.len());
        while !pool.is_empty() {
            line.push(pool.swap_remove(rng.below(pool.len())));
        }
        line
    }

    /// The first three in `line` that the hunter does not already carry.
    pub fn pick(line: &[Offer], loadout: &Loadout) -> Vec<Offer> {
        let mut out: Vec<Offer> = Vec::with_capacity(3);
        for o in line {
            // At most one weapon of each kind, so there is always a choice of
            // direction rather than three swords.
            let kind = std::mem::discriminant(o);
            let twin = !matches!(o, Offer::Relic(_))
                && out.iter().any(|x| std::mem::discriminant(x) == kind);
            if out.len() < 3 && !twin && !loadout.owns(*o) {
                out.push(*o);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::stage::tech_through;

    fn roll(seed: u64, loadout: &Loadout, tech: &TechSet) -> Vec<Offer> {
        Offer::pick(&Offer::deal(&mut Rng::new(seed), tech), loadout)
    }

    #[test]
    fn rolls_three_distinct_unowned_usable_offers() {
        for stage in 0..6 {
            let tech = tech_through(stage);
            for seed in 0..200 {
                let mut l = Loadout::default();
                l.take(Offer::Relic(Relic::Stormglass));
                l.take(Offer::Blade(Blade::HalberdSaw));
                let o = roll(seed, &l, &tech);
                assert_eq!(o.len(), 3);
                assert!(o[0] != o[1] && o[1] != o[2] && o[0] != o[2]);
                assert!(o.iter().all(|x| !l.owns(*x) && x.usable(&tech)));
                let blades = o.iter().filter(|x| matches!(x, Offer::Blade(_))).count();
                assert!(blades <= 1);
            }
        }
    }

    #[test]
    fn taking_something_changes_only_that_card() {
        let tech = tech_through(5);
        for seed in 0..200 {
            let line = Offer::deal(&mut Rng::new(seed), &tech);
            let mut l = Loadout::default();
            let before = Offer::pick(&line, &l);
            l.take(before[1]);
            let after = Offer::pick(&line, &l);
            assert_eq!(after.len(), 3);
            assert!(!after.contains(&before[1]));
            assert!(after.contains(&before[0]) && after.contains(&before[2]));
        }
    }

    #[test]
    fn offers_run_dry_gracefully() {
        let mut l = Loadout::default();
        for o in Offer::POOL {
            l.take(o);
        }
        assert_eq!(l.relics.len(), 15);
        let tech = tech_through(5);
        // Only the two weapon slots still have alternatives.
        assert!(roll(1, &l, &tech).len() <= 2);
        l.take(Offer::Relic(Relic::Stormglass));
        assert_eq!(l.relics.len(), 15, "no duplicate relics");
    }

    #[test]
    fn relics_change_the_numbers_they_claim_to() {
        let mut l = Loadout::default();
        let (ammo, rate) = (l.max_ammo(), l.ammo_rate());
        l.take(Offer::Relic(Relic::CoolantSigil));
        l.take(Offer::Relic(Relic::ReinforcedHull));
        assert_eq!(l.max_ammo(), ammo + 2.0);
        assert_eq!(l.ammo_rate(), rate * 2.0);
        assert_eq!(l.bonus_hull(), 2);
    }

    #[test]
    fn every_weapon_is_a_sidegrade() {
        // Sustained damage stays within a band so no choice is a trap.
        let dps = |b: Blade| {
            let s = b.stats();
            (s.damage * s.hits as f32 + s.burn) / s.time
        };
        let base = dps(Blade::HunterSword);
        for b in [
            Blade::HalberdSaw,
            Blade::PneumaticRapier,
            Blade::ThermalGreatsword,
        ] {
            let k = dps(b) / base;
            assert!((0.9..1.9).contains(&k), "{b:?} is {k} of baseline");
        }
    }
}
