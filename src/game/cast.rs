//! Casting: hands some of a stratum's posts to the enemy classes. It runs
//! after the tower has been laid out and draws its own random numbers, so the
//! same seed gives the same climb whoever is standing on it.

use crate::game::physics::play_radius;
use crate::game::platforms::{Course, Look, Platform, PlatformKind};
use crate::game::props::PropKind;
use crate::game::stage::{EnemyKind, EnemySpawn, StageDef};
use crate::math::cylindrical::{CylAabb, TowerProfile, delta_theta, wrap_theta};
use crate::math::rng::Rng;
use std::f32::consts::TAU;

/// A bard needs somebody to play to within this many metres of climb.
const AUDIENCE: f32 = 12.0;
/// Fewest metres of climb between two enemies of the same class.
const SPACING: f32 = 7.0;
/// Height of an arrow above the ledge it guards.
const ARROW: f32 = 0.95;

/// Recast some of the spawns numbered in `open` as `def.cast` asks: each entry
/// is a class and the share of suitable posts it takes. A class that is listed
/// always appears if there is anywhere for it to stand.
pub fn cast(
    def: &StageDef,
    seed: u64,
    profile: &TowerProfile,
    course: &mut Course,
    spawns: &mut Vec<EnemySpawn>,
    open: &[usize],
) {
    let mut rng = Rng::new(seed ^ 0x00CA_570F_C1A5);
    let mut free = open.to_vec();
    for (kind, share) in &def.cast {
        if *kind == EnemyKind::FalseEmber {
            plant_lies(*share, &mut rng, course, spawns, def);
            continue;
        }
        let mut posts: Vec<(usize, EnemySpawn)> = free
            .iter()
            .filter_map(|i| Some((*i, post(*kind, *i, spawns, profile, course, def)?)))
            .collect();
        let want = ((posts.len() as f32 * share).round() as usize).max(1);
        let mut taken: Vec<f32> = Vec::new();
        while taken.len() < want && !posts.is_empty() {
            let (i, spawn) = posts.swap_remove(rng.below(posts.len()));
            if taken.iter().any(|y| (y - spawn.y).abs() < SPACING) {
                continue;
            }
            taken.push(spawn.y);
            spawns[i] = spawn;
            free.retain(|f| *f != i);
        }
    }
    reinforce(def, &mut rng, profile, course, spawns);
}

/// Post `def.guards` more on empty ledges, spread over the climb. The upper
/// strata need them: by then a hunter is quick, and well armed.
fn reinforce(
    def: &StageDef,
    rng: &mut Rng,
    profile: &TowerProfile,
    course: &Course,
    spawns: &mut Vec<EnemySpawn>,
) {
    let mut kinds: Vec<EnemyKind> = def.cast.iter().map(|c| c.0).filter(|k| k.walks()).collect();
    kinds.push(EnemyKind::Halberdier);
    let mut ledges: Vec<&Platform> = course
        .platforms
        .iter()
        .filter(|p| p.kind == PlatformKind::Static && !p.terrace && p.rise() == 0.0)
        .filter(|p| p.look == Look::Plain && p.home.y_max > def.height() * 0.12)
        .filter(|p| p.home.half_theta * play_radius(profile, p.home.y_max) > 1.7)
        .collect();
    let mut left = def.guards;
    while left > 0 && !ledges.is_empty() {
        let p = ledges.swap_remove(rng.below(ledges.len()));
        let (theta, y) = (p.home.theta, p.home.y_max);
        let mut above = p.home;
        (above.y_min, above.y_max) = (y, y + 2.0);
        let crowded = spawns.iter().any(|s| {
            let r = play_radius(profile, y);
            (delta_theta(s.theta, theta) * r).hypot(s.y - y) < 6.0
        });
        if crowded || course.hazards.iter().any(|h| h.aabb.overlaps(&above)) {
            continue;
        }
        spawns.push(EnemySpawn {
            kind: kinds[rng.below(kinds.len())],
            theta,
            y,
            asleep: None,
        });
        left -= 1;
    }
}

/// Where `kind` would stand if it took over spawn `i`, if it could.
fn post(
    kind: EnemyKind,
    i: usize,
    spawns: &[EnemySpawn],
    profile: &TowerProfile,
    course: &Course,
    def: &StageDef,
) -> Option<EnemySpawn> {
    let s = spawns[i];
    if s.asleep.is_some() {
        return None;
    }
    let r = play_radius(profile, s.y);
    let host = match kind {
        EnemyKind::Binder => EnemyKind::Turret,
        EnemyKind::Archer => EnemyKind::Gargoyle,
        // On foot: in place of a halberdier, or on a ledge near a gargoyle.
        _ if s.kind == EnemyKind::Gargoyle => EnemyKind::Gargoyle,
        _ => EnemyKind::Halberdier,
    };
    if s.kind != host {
        return None;
    }
    let spawn = EnemySpawn { kind, ..s };
    if kind.walks() {
        // Room for a cloud with both ends of the ledge left clear, or for a
        // very large knight; level, firm, and nobody else's.
        let drop = if host == EnemyKind::Gargoyle {
            -1.0..7.0
        } else {
            -0.3..0.3
        };
        let half = |p: &Platform| p.home.half_theta * r;
        let least = match kind {
            EnemyKind::Sootcloak => 1.7,
            EnemyKind::Votary => 1.5,
            _ => 1.35,
        };
        let ledge = course
            .platforms
            .iter()
            .filter(|p| p.kind == PlatformKind::Static && !p.terrace && p.rise() == 0.0)
            .filter(|p| p.look == Look::Plain && half(p) > least)
            .filter(|p| drop.contains(&(s.y - p.home.y_max)))
            .filter(|p| (delta_theta(p.home.theta, s.theta) * r).abs() < half(p) + 12.0)
            .min_by(|a, b| {
                let d = |p: &Platform| delta_theta(p.home.theta, s.theta).abs();
                d(a).total_cmp(&d(b))
            })?;
        let taken = |(k, o): (usize, &EnemySpawn)| {
            let on = (o.y - ledge.home.y_max).abs() < 0.3 && ledge.home.contains_theta(o.theta);
            k != i && on && o.kind.walks()
        };
        let mut above = ledge.home;
        (above.y_min, above.y_max) = (above.y_max, above.y_max + 2.0);
        let burning = course.hazards.iter().any(|h| h.aabb.overlaps(&above));
        if burning || spawns.iter().enumerate().any(taken) {
            return None;
        }
        let near = |(k, o): (usize, &EnemySpawn)| k != i && (o.y - s.y).abs() < AUDIENCE;
        if kind == EnemyKind::Carillonneur && !spawns.iter().enumerate().any(near) {
            return None;
        }
        return Some(EnemySpawn {
            theta: ledge.home.theta,
            y: ledge.home.y_max,
            ..spawn
        });
    }
    match kind {
        EnemyKind::Archer => {
            // The first stratum teaches the other guards before this one.
            if def.altitude.0 == 0.0 && s.y < def.height() * 0.40 {
                return None;
            }
            // It guards the ledge that the gargoyle was hovering over.
            let ledge = course
                .platforms
                .iter()
                .filter(|p| p.kind == PlatformKind::Static && p.route.is_some())
                .filter(|p| (2.0..4.4).contains(&(s.y - p.home.y_max)))
                .min_by(|a, b| {
                    let d = |p: &Platform| delta_theta(p.home.theta, s.theta).abs();
                    d(a).total_cmp(&d(b))
                })?;
            let y = ledge.home.y_max;
            // From whichever side has a clear run of three quarters round.
            [1.0, -1.0].into_iter().find_map(|side: f32| {
                let theta = wrap_theta(ledge.home.theta + side * TAU / 4.0);
                is_clear(theta, side, y + ARROW, course, profile).then_some(EnemySpawn {
                    theta,
                    y,
                    ..spawn
                })
            })
        }
        _ => Some(spawn),
    }
}

/// Whether an arrow loosed at `theta` toward `side` gets three quarters of the
/// way round at height `y`.
fn is_clear(theta: f32, side: f32, y: f32, course: &Course, profile: &TowerProfile) -> bool {
    let r = play_radius(profile, y);
    let flight = |b: &CylAabb| {
        let ahead = (delta_theta(theta, b.theta) * side).rem_euclid(TAU);
        ahead < TAU * 0.76 && b.y_min - 0.2 < y && y < b.y_max + 0.2
    };
    let walls = course.platforms.iter().filter(|p| p.is_wall());
    let stops = |k: &PropKind| {
        matches!(
            k,
            PropKind::Bell { .. }
                | PropKind::Pylon
                | PropKind::Chain { .. }
                | PropKind::Facade { .. }
                | PropKind::Pin { .. }
        )
    };
    !walls.map(|p| p.home).any(|b| flight(&b))
        && !course
            .props
            .iter()
            .filter(|p| stops(&p.kind))
            .any(|p| flight(&p.area(r)))
}

/// Swap up to `share` of the embers above the first floor for false ones, each
/// wrapped round the ember it replaced.
fn plant_lies(
    share: f32,
    rng: &mut Rng,
    course: &mut Course,
    spawns: &mut Vec<EnemySpawn>,
    def: &StageDef,
) {
    let mut embers: Vec<usize> = (0..course.props.len())
        .filter(|i| course.props[*i].kind == PropKind::Ember)
        .filter(|i| course.props[*i].y > def.height() * 0.25)
        .collect();
    // Most embers must stay honest, or nobody would trust any of them.
    let all = course
        .props
        .iter()
        .filter(|p| p.kind == PropKind::Ember)
        .count();
    let want = (all as f32 * share).floor() as usize;
    for _ in 0..want.max((all >= 2) as usize) {
        if embers.is_empty() {
            return;
        }
        let i = embers.swap_remove(rng.below(embers.len()));
        let p = &mut course.props[i];
        p.used = true;
        spawns.push(EnemySpawn {
            kind: EnemyKind::FalseEmber,
            theta: p.theta,
            y: p.y - 0.45,
            asleep: Some(crate::game::enemies::LURE),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::stage::{STAGE_COUNT, expand, stage_def, tower_def};
    use std::collections::BTreeMap;

    #[test]
    fn casting_changes_who_stands_there_and_nothing_else() {
        for i in 0..STAGE_COUNT * 2 {
            let def = match i {
                i if i < STAGE_COUNT => stage_def(i),
                i => tower_def(i - STAGE_COUNT),
            };
            let mut plain = def.clone();
            plain.cast.clear();
            plain.guards = 0;
            for seed in 0..6 {
                let index = i % STAGE_COUNT;
                let (a, b) = (expand(index, &def, seed), expand(index, &plain, seed));
                let boxes = |s: &crate::game::stage::Stage| {
                    s.course
                        .platforms
                        .iter()
                        .map(|p| p.home)
                        .collect::<Vec<_>>()
                };
                assert_eq!(format!("{:?}", boxes(&a)), format!("{:?}", boxes(&b)));
                assert_eq!(a.course.hazards.len(), b.course.hazards.len());
                assert_eq!(a.course.props.len(), b.course.props.len());
                let lies = a.spawns.iter().filter(|s| s.kind == EnemyKind::FalseEmber);
                let extra = a.spawns.len() - b.spawns.len() - lies.count();
                assert!(extra <= def.guards as usize);
            }
        }
    }

    /// What the classes cost a climber who never dodges, for tuning. Bot
    /// climbs, to the foot of each Warden, with and without them.
    #[test]
    #[ignore = "diagnostic"]
    fn what_the_classes_cost() {
        use crate::engine::timestep::SIM_DT;
        use crate::game::autopilot::Autopilot;
        use crate::game::loadout::Loadout;
        use crate::game::stage::tech_through;
        use crate::game::world::{EventKind, World};
        let climb = |i: usize, seed: u64, how: usize| {
            let mut def = stage_def(i);
            def.ascend([0, 0, 2, 7][how]);
            if how == 0 {
                def.cast.clear();
                def.guards = 0;
            }
            let s = expand(i, &def, seed);
            let (top, mut w) = (s.height, World::new(s, tech_through(i), Loadout::default()));
            let (mut bot, mut hits, mut t) = (Autopilot::new(seed), [0, 0], 0.0);
            while w.player.body.y < top - 0.1 && t < 300.0 {
                let a = bot.play(&w);
                w.step(&a, SIM_DT);
                t += SIM_DT;
                for (n, kind) in hits
                    .iter_mut()
                    .zip([EventKind::PlayerHurt, EventKind::Swallowed])
                {
                    *n += w.events.iter().filter(|e| e.kind == kind).count();
                }
                w.events.clear();
                w.hull = w.max_hull;
            }
            (hits, t)
        };
        std::thread::scope(|scope| {
            let runs: Vec<_> = (0..STAGE_COUNT)
                .map(|i| {
                    scope.spawn(move || {
                        [0, 1, 2, 3].map(|how| {
                            let (mut hits, mut time) = ([0, 0], 0.0);
                            for seed in 0..4 {
                                let (h, t) = climb(i, seed, how);
                                hits = [hits[0] + h[0], hits[1] + h[1]];
                                time += t;
                            }
                            let of = |n: usize| n as f32 / 4.0;
                            let (hurt, sunk) = (of(hits[0]), of(hits[1]));
                            format!("{hurt:4.1} hits {sunk:3.1} sunk {:3.0} s", time / 4.0)
                        })
                    })
                })
                .collect();
            println!("stratum: no classes | first ascent | third | eighth");
            for (i, r) in runs.into_iter().enumerate() {
                println!("{}: {}", i + 1, r.join().unwrap().join(" | "));
            }
        });
    }

    #[test]
    fn a_later_ascent_is_the_same_tower_with_more_in_it() {
        for i in 0..STAGE_COUNT {
            let first = stage_def(i);
            let mut later = first.clone();
            later.ascend(2);
            let (a, b) = (expand(i, &first, 3), expand(i, &later, 3));
            let spots = |s: &crate::game::stage::Stage| -> Vec<_> {
                let p = s.course.platforms.iter();
                p.map(|p| (p.home.theta, p.home.y_max)).collect()
            };
            assert_eq!(spots(&a), spots(&b), "stratum {i} was laid out anew");
            assert!(b.spawns.len() >= a.spawns.len());
            assert!(b.tier > a.tier);
            let hp = |s: &crate::game::stage::Stage| s.def.warden.as_ref().unwrap().hp;
            assert!(hp(&b) > hp(&a) * 1.4);
        }
    }

    #[test]
    fn every_class_turns_up_where_it_is_promised() {
        let mut everywhere: BTreeMap<String, u32> = BTreeMap::new();
        let mut all: Vec<BTreeMap<String, u32>> = Vec::new();
        for i in 0..STAGE_COUNT {
            let def = stage_def(i);
            let mut seen: BTreeMap<String, u32> = BTreeMap::new();
            for seed in 0..12 {
                let s = expand(i, &def, seed);
                let mut here: Vec<String> =
                    s.spawns.iter().map(|e| format!("{:?}", e.kind)).collect();
                here.sort();
                here.dedup();
                for k in here {
                    *seen.entry(k).or_insert(0) += 1;
                }
                let embers = |k: bool| {
                    let all = s.course.props.iter().filter(|p| p.kind == PropKind::Ember);
                    all.filter(|p| p.used == k).count()
                };
                assert!(embers(true) <= embers(false), "more lies than embers");
            }
            println!("{:<18} {seen:?}", def.name);
            all.push(seen);
        }
        for (i, seen) in all.iter().enumerate() {
            let def = stage_def(i);
            for (kind, _) in &def.cast {
                let n = seen.get(&format!("{kind:?}")).copied().unwrap_or(0);
                // A surprise in some strata, but never an empty promise.
                assert!(n >= 3, "{kind:?} in {n} of 12 climbs of {}", def.name);
                let most = everywhere.entry(format!("{kind:?}")).or_insert(0);
                *most = n.max(*most);
            }
        }
        // Imps and walkers are only ever called up. Everyone else is a common
        // sight in at least one stratum.
        assert_eq!(everywhere.len(), 6, "{everywhere:?}");
        assert!(everywhere.values().all(|n| *n >= 7), "{everywhere:?}");
    }
}
