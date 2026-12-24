//! Ghosts of earlier climbs, and the tower everyone climbs on a given day.

use crate::game::loadout::{Loadout, Offer};
use crate::game::player::TechSet;
use crate::game::stage::{STAGE_COUNT, StageDef};
use crate::game::world::World;
use crate::math::rng::Rng;
use crate::math::{cylindrical::lerp_theta, lerp};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

/// Samples kept per second of climbing.
const RATE: f32 = 15.0;
/// A climb longer than this is not worth haunting anyone with.
const LONGEST: usize = (RATE as usize) * 60 * 20;

const LEFT: u8 = 1;
const AIRBORNE: u8 = 2;
const RUNNING: u8 = 4;

/// A climb worth racing: where the hunter was, fifteen times a second.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ghost {
    pub stratum: usize,
    pub seed: u64,
    pub time: f32,
    /// Bearing and height as fractions of a turn and centimetres, and what
    /// the hunter was doing.
    path: Vec<(u16, u16, u8)>,
}

/// A moment of a ghost's climb.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moment {
    pub theta: f32,
    pub y: f32,
    pub facing: f32,
    pub airborne: bool,
    pub running: bool,
}

impl Ghost {
    pub fn new(stratum: usize, seed: u64) -> Self {
        Self {
            stratum,
            seed,
            ..Default::default()
        }
    }

    /// Note where the hunter is at `time`; call as often as you like.
    pub fn record(&mut self, time: f32, m: &Moment) {
        if self.path.len() >= LONGEST {
            return;
        }
        // Catch up if steps were skipped, so index always means time.
        while (self.path.len() as f32) < time * RATE + 1e-3 {
            let turn = (m.theta / TAU).rem_euclid(1.0);
            let mut what = 0;
            what |= if m.facing < 0.0 { LEFT } else { 0 };
            what |= if m.airborne { AIRBORNE } else { 0 };
            what |= if m.running { RUNNING } else { 0 };
            let y = (m.y.max(0.0) * 100.0).min(65_000.0) as u16;
            self.path.push(((turn * 65_535.0) as u16, y, what));
        }
        self.time = time;
    }

    /// Whether it can be raced: something was recorded, from the very foot.
    pub fn is_whole(&self) -> bool {
        self.path.len() as f32 > RATE * 5.0 && self.path[0].1 < 300
    }

    pub fn at(&self, time: f32) -> Option<Moment> {
        let f = (time * RATE).max(0.0);
        let i = f as usize;
        let (a, b) = (self.path.get(i)?, self.path.get(i + 1)?);
        let bearing = |p: &(u16, u16, u8)| p.0 as f32 / 65_535.0 * TAU;
        let k = f.fract();
        // A window or crypt is a jump, not a very fast run.
        let near = (a.1 as f32 - b.1 as f32).abs() < 300.0;
        Some(Moment {
            theta: if near {
                lerp_theta(bearing(a), bearing(b), k)
            } else {
                bearing(a)
            },
            y: lerp(a.1 as f32, if near { b.1 } else { a.1 } as f32, k) / 100.0,
            facing: if a.2 & LEFT != 0 { -1.0 } else { 1.0 },
            airborne: a.2 & AIRBORNE != 0,
            running: a.2 & RUNNING != 0,
        })
    }

    /// When it first stood as high as `y`.
    pub fn reached(&self, y: f32) -> Option<f32> {
        let cm = (y * 100.0) as i32 - 2;
        let i = self.path.iter().position(|p| p.1 as i32 >= cm)?;
        Some(i as f32 / RATE)
    }
}

/// Something that sets a day apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Twist {
    /// What rises from below rises faster.
    SwiftSlag,
    /// Three plates of hull, and heavier blows.
    BrittleHull,
    /// No moon, on any face.
    LongNight,
    /// The tower will not turn.
    Seized,
    /// Twice the wind for turning it.
    Overwound,
    /// More statues than usual, and none of them are statues.
    Haunted,
}

impl Twist {
    const ALL: [Twist; 6] = [
        Twist::SwiftSlag,
        Twist::BrittleHull,
        Twist::LongNight,
        Twist::Seized,
        Twist::Overwound,
        Twist::Haunted,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Twist::SwiftSlag => "Swift Slag",
            Twist::BrittleHull => "Brittle Hull",
            Twist::LongNight => "Long Night",
            Twist::Seized => "Seized Tower",
            Twist::Overwound => "Overwound",
            Twist::Haunted => "Haunted",
        }
    }
}

/// The tower for one day: the same for everybody.
#[derive(Debug, Clone, PartialEq)]
pub struct Daily {
    pub day: u32,
    pub stratum: usize,
    pub seed: u64,
    pub twists: [Twist; 2],
}

/// Days since 1 January 1970, in UTC, so the whole world changes together.
pub fn today() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| (d.as_secs() / 86_400) as u32)
}

/// `24 December 2026`, from a day number.
pub fn date(day: u32) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    // Howard Hinnant's civil-from-days, for dates after 1970.
    let z = day as i64 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{d} {} {y}", MONTHS[(m - 1) as usize])
}

impl Daily {
    pub fn on(day: u32) -> Self {
        let mut rng = Rng::new(day as u64 ^ 0xDA11_7000);
        let seed = rng.next_u64() & 0xFFFF_FFFF;
        // Every stratum comes round once in six days, in a shuffled order.
        let mut order: Vec<usize> = (0..STAGE_COUNT).collect();
        let mut week = Rng::new((day / STAGE_COUNT as u32) as u64 ^ 0x5EC7);
        for i in (1..order.len()).rev() {
            order.swap(i, week.below(i + 1));
        }
        let first = Twist::ALL[rng.below(Twist::ALL.len())];
        let second = loop {
            let t = Twist::ALL[rng.below(Twist::ALL.len())];
            let clash = matches!(
                (first, t),
                (Twist::Seized, Twist::Overwound) | (Twist::Overwound, Twist::Seized)
            );
            if t != first && !clash {
                break t;
            }
        };
        Self {
            day,
            stratum: order[day as usize % STAGE_COUNT],
            seed,
            twists: [first, second],
        }
    }

    pub fn has(&self, t: Twist) -> bool {
        self.twists.contains(&t)
    }

    /// Everyone starts the day with the same gear.
    pub fn loadout(&self, tech: &TechSet) -> Loadout {
        let mut l = Loadout::default();
        let mut rng = Rng::new(self.seed ^ 0x6EA2);
        for _ in 0..2 {
            let mut line = Offer::deal(&mut rng, tech);
            line.retain(|o| !self.has(Twist::Seized) || !o.needs_turning());
            for o in Offer::pick(&line, &l).into_iter().take(2) {
                l.take(o);
            }
        }
        l
    }

    /// Give the hunter the day's handicaps and gifts.
    pub fn equip(&self, w: &mut World) {
        if self.has(Twist::BrittleHull) {
            w.plates = 3;
            w.might = 1.5;
        }
        w.wind = match self {
            d if d.has(Twist::Seized) => 0.0,
            d if d.has(Twist::Overwound) => 2.0,
            _ => 1.0,
        };
        w.refit();
        w.player.torque = w.player.max_torque;
    }

    /// Bend a stratum to the day's twists.
    pub fn bend(&self, def: &mut StageDef) {
        if self.has(Twist::SwiftSlag) {
            def.rising.speed *= 1.4;
            def.rising.delay *= 0.7;
            def.rising.max_lag *= 0.85;
        }
        if self.has(Twist::LongNight) {
            def.sky.moonless = true;
        }
        if self.has(Twist::Haunted) {
            def.haunt();
        }
        if self.has(Twist::Seized) {
            def.seize();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::stage::{stage_def, tech_through};

    #[test]
    fn a_ghost_retraces_the_climb() {
        let mut g = Ghost::new(2, 9);
        for i in 0..1200 {
            let t = i as f32 / 120.0;
            let m = Moment {
                theta: 6.0 + t * 0.1,
                y: t * 2.0,
                facing: -1.0,
                airborne: t > 5.0,
                running: true,
            };
            g.record(t, &m);
        }
        assert!(g.is_whole());
        for t in [0.5, 3.3, 8.1] {
            let m = g.at(t).unwrap();
            assert!((m.y - t * 2.0).abs() < 0.1, "{} at {t}", m.y);
            let want = (6.0 + t * 0.1).rem_euclid(TAU);
            assert!(crate::math::cylindrical::delta_theta(want, m.theta).abs() < 0.02);
            assert_eq!((m.facing, m.airborne), (-1.0, t > 5.0));
        }
        assert!((g.reached(10.0).unwrap() - 5.0).abs() < 0.1);
        assert!(g.at(60.0).is_none() && g.reached(90.0).is_none());
        let text = ron::to_string(&g).unwrap();
        assert_eq!(ron::from_str::<Ghost>(&text).unwrap(), g);
    }

    #[test]
    fn dates_are_right() {
        for (day, want) in [
            (0, "1 January 1970"),
            (59, "1 March 1970"),
            (11_016, "29 February 2000"),
            (20_811, "24 December 2026"),
        ] {
            assert_eq!(date(day), want);
        }
    }

    #[test]
    fn every_day_is_fixed_different_and_fair() {
        let mut strata = [0; STAGE_COUNT];
        for day in 20_802..20_862 {
            let d = Daily::on(day);
            assert_eq!(d, Daily::on(day));
            assert_ne!(d.seed, Daily::on(day + 1).seed);
            assert_ne!(d.twists[0], d.twists[1]);
            assert!(!(d.has(Twist::Seized) && d.has(Twist::Overwound)));
            strata[d.stratum] += 1;
            let tech = tech_through(d.stratum);
            assert_eq!(d.loadout(&tech), d.loadout(&tech));
            let mut def = stage_def(d.stratum);
            let speed = def.rising.speed;
            d.bend(&mut def);
            assert_eq!(def.rising.speed > speed, d.has(Twist::SwiftSlag));
        }
        assert_eq!(strata, [10; STAGE_COUNT], "every stratum comes round");
    }

    #[test]
    fn a_shrine_gift_does_not_lift_the_days_twists() {
        use crate::game::loadout::Relic;
        let mut seen = [false; 3];
        for day in 20_802..20_862 {
            let d = Daily::on(day);
            let kinds = [Twist::BrittleHull, Twist::Seized, Twist::Overwound];
            if !kinds.iter().any(|t| d.has(*t)) {
                continue;
            }
            for (s, t) in seen.iter_mut().zip(kinds) {
                *s |= d.has(t);
            }
            let tech = tech_through(d.stratum);
            let stage = crate::game::stage::expand(d.stratum, &stage_def(d.stratum), d.seed);
            // Bare hands, so that only the gift itself can change anything.
            let mut w = World::new(stage, tech, Loadout::default());
            d.equip(&mut w);
            let before = (w.hull, w.max_hull, w.player.max_torque);
            w.commune(0, Some(Offer::Relic(Relic::CoolantSigil)));
            let after = (w.hull, w.max_hull, w.player.max_torque);
            assert_eq!(before, after, "{}: {:?}", date(day), d.twists);
        }
        assert_eq!(seen, [true; 3], "every such twist was tried");
    }

    #[test]
    fn a_seized_tower_never_deals_in_turning() {
        let mut seized = 0;
        for day in 20_802..20_922 {
            let d = Daily::on(day);
            let tech = tech_through(d.stratum);
            let stage = crate::game::stage::expand(d.stratum, &stage_def(d.stratum), d.seed);
            let mut w = World::new(stage, tech.clone(), d.loadout(&tech));
            d.equip(&mut w);
            if !d.has(Twist::Seized) {
                continue;
            }
            seized += 1;
            assert!(
                !w.loadout
                    .relics
                    .iter()
                    .any(|r| Offer::Relic(*r).needs_turning())
            );
            for i in 0..w.shrines.len() {
                let o = w.offers(i);
                assert_eq!(o.len(), 3);
                assert!(!o.iter().any(|o| o.needs_turning()), "{}", date(day));
            }
        }
        assert!(seized > 20, "only {seized} seized days");
    }

    /// Two months of dailies, each climbed under its own twists.
    #[test]
    fn dailies_can_be_climbed_even_when_the_tower_will_not_turn() {
        use crate::game::props::PropKind;
        let mut seized = 0;
        for day in (20_811..20_871).step_by(5) {
            let d = Daily::on(day);
            let mut def = stage_def(d.stratum);
            d.bend(&mut def);
            let s = crate::game::stage::load(d.stratum, &def, d.seed, &|_| {});
            let turn = |k: &PropKind| matches!(k, PropKind::Keyway { .. });
            let locks = s.course.props.iter().any(|p| turn(&p.kind));
            if d.has(Twist::Seized) {
                seized += 1;
                assert!(!locks, "{} needs a turn it cannot have", date(day));
            }
            let tech = tech_through(d.stratum);
            let proven = s.clone().prove(&tech, &|_| {});
            assert!(proven.is_ok(), "{}: {proven:?}", date(day));
        }
        assert!(seized > 0, "no seized day in the sample");
    }
}
