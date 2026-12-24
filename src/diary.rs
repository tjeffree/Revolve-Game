//! `--playtest DIR`: a record of somebody playing, for whoever is tuning the
//! game. A line for everything worth knowing, and a picture every few seconds
//! and whenever something goes wrong. It only watches; the game plays the same.

use crate::game::player::MoveEvent;
use crate::game::warden::Deed;
use crate::game::world::{Event, EventKind, World};
use crate::math::cylindrical::delta_theta;
use crate::state::GameState;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Seconds between ordinary pictures, and the least between any two.
const EVERY: f32 = 5.0;
const GAP: f32 = 0.6;
/// Enough for half an hour or so.
const MOST: u32 = 600;
/// Seconds without getting any higher that count as being stuck.
const STUCK: f32 = 30.0;
/// Seconds between running totals.
const TALLY: f32 = 60.0;
/// A frame this long, in seconds, is one that can be felt.
const HITCH: f32 = 0.030;

pub struct Diary {
    dir: PathBuf,
    log: File,
    /// Play time, by the wall clock.
    t: f32,
    last: Instant,
    state: Option<GameState>,
    /// The picture to take next, and when.
    want: Option<(f32, String)>,
    shot_at: f32,
    shots: u32,
    met: Vec<String>,
    tally: BTreeMap<&'static str, u32>,
    tallied: f32,
    best: f32,
    since_best: f32,
    hitches: u32,
}

impl Diary {
    /// Start a new numbered run inside `dir`.
    pub fn open(dir: &Path) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let n = (1..).find(|n| !dir.join(format!("run-{n:02}")).exists());
        let dir = dir.join(format!("run-{:02}", n.unwrap_or(1)));
        std::fs::create_dir(&dir)?;
        Ok(Self {
            log: File::create(dir.join("log.txt"))?,
            dir,
            t: 0.0,
            last: Instant::now(),
            state: None,
            want: None,
            shot_at: -GAP,
            shots: 0,
            met: Vec::new(),
            tally: BTreeMap::new(),
            tallied: 0.0,
            best: 0.0,
            since_best: 0.0,
            hitches: 0,
        })
    }

    fn write(&mut self, w: Option<&World>, what: &str) {
        let place = w.map_or(String::new(), |w| {
            format!(
                "{} {:5.1}/{:.0} m  hull {}/{}",
                w.stage.def.numeral, w.player.body.y, w.stage.height, w.hull, w.max_hull
            )
        });
        // A diary that cannot be written must not stop anyone playing.
        let _ = writeln!(self.log, "{:7.1}s  {place:<30} {what}", self.t);
    }

    /// Ask for a picture `delay` seconds from now, unless one is already due.
    fn picture(&mut self, delay: f32, tag: &str) {
        if self.want.is_none() {
            self.want = Some((self.t + delay, tag.to_string()));
        }
    }

    fn count(&mut self, what: &'static str) {
        *self.tally.entry(what).or_insert(0) += 1;
    }

    /// Note whatever happened in the world this frame.
    pub fn events(&mut self, w: &World, events: &[Event]) {
        for e in events {
            match e.kind {
                EventKind::PlayerHurt => {
                    let by = w.blame.map_or("?".into(), |b| format!("{b:?}"));
                    self.write(Some(w), &format!("HURT by {by}"));
                    let tag: String = by.chars().filter(|c| c.is_alphanumeric()).collect();
                    self.picture(0.06, &format!("hurt-{tag}"));
                    self.count("hits taken");
                }
                EventKind::PlayerDied => {
                    self.write(Some(w), "DIED");
                    self.picture(0.3, "died");
                }
                EventKind::Swallowed => self.write(Some(w), "FELL into the slag"),
                EventKind::Kill(k) => {
                    self.write(Some(w), &format!("killed {k:?}"));
                    self.count("kills");
                }
                EventKind::ShrineTaken => {
                    let l = &w.loadout;
                    let gear = format!("{:?}, {:?}, {:?}", l.blade, l.gun, l.relics);
                    self.write(Some(w), &format!("shrine used; now carrying {gear}"));
                }
                EventKind::Warden(d @ (Deed::Wake | Deed::Fallen)) => {
                    self.write(Some(w), &format!("Warden: {d:?}"));
                    self.picture(0.8, "warden");
                }
                EventKind::GateOpened => self.write(Some(w), "reached the gate"),
                EventKind::Smoke
                | EventKind::Exposed
                | EventKind::Chant
                | EventKind::Mended
                | EventKind::Broken
                | EventKind::Judgement
                | EventKind::Summoned
                | EventKind::Snatched => self.write(Some(w), &format!("({:?})", e.kind)),
                EventKind::Shoot => self.count("shots"),
                EventKind::Swing(_) => self.count("strikes"),
                EventKind::Parry => self.count("parries"),
                EventKind::Blocked => self.count("shots blocked"),
                EventKind::Healed => self.count("repairs"),
                // One every quarter of a second.
                EventKind::Grind => self.count("quarter-seconds of turning"),
                EventKind::Move(m) => match m {
                    MoveEvent::Jump => self.count("jumps"),
                    MoveEvent::DoubleJump => self.count("double jumps"),
                    MoveEvent::WallJump(_) => self.count("wall jumps"),
                    MoveEvent::Dash => self.count("dashes"),
                    MoveEvent::SlamStart => self.count("slams"),
                    MoveEvent::GrappleAttach => self.count("grapples"),
                    MoveEvent::Warp(_) => self.count("windows"),
                    MoveEvent::ChainJump(_) => self.count("chain kicks"),
                    MoveEvent::EnterCrypt => self.count("crypts"),
                    _ => {}
                },
                _ => {}
            }
        }
    }

    /// Once a frame, whatever is on screen.
    pub fn frame(&mut self, state: GameState, world: Option<&World>) {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32();
        self.last = now;
        self.t += dt;
        let world = world.filter(|_| state != GameState::MainMenu && state != GameState::Loading);
        if self.state != Some(state) {
            self.write(world, &format!("-- {state:?}"));
            self.state = Some(state);
            self.since_best = 0.0;
            if matches!(state, GameState::Death | GameState::StratumClear) {
                self.picture(0.9, "screen");
            }
            return;
        }
        let Some(w) = world.filter(|_| state == GameState::Playing) else {
            return;
        };
        if dt > HITCH && dt < 1.0 {
            self.hitches += 1;
            self.write(Some(w), &format!("slow frame: {:.0} ms", dt * 1e3));
        }
        // Anyone met for the first time.
        let b = &w.player.body;
        for e in &w.enemies {
            let r = w.stage.profile.radius_at(b.y);
            let near = (delta_theta(b.theta, e.body.theta) * r).abs() < 9.0;
            let name = format!("{:?}", e.kind);
            if near && (e.body.y - b.y).abs() < 6.0 && !self.met.contains(&name) {
                self.write(Some(w), &format!("first sight of {name}"));
                self.picture(0.3, &format!("met-{name}"));
                self.met.push(name);
            }
        }
        if w.best_y > self.best + 0.5 || w.best_y < self.best - 3.0 {
            self.best = w.best_y;
            self.since_best = 0.0;
        }
        self.since_best += dt;
        if self.since_best > STUCK && w.best_y < w.stage.height - 0.5 {
            self.since_best = 0.0;
            self.write(Some(w), &format!("NO HIGHER for {STUCK:.0} s"));
            self.picture(0.0, "stuck");
        }
        if self.t - self.tallied > TALLY {
            self.tallied = self.t;
            let all: Vec<String> = self.tally.iter().map(|(k, n)| format!("{n} {k}")).collect();
            self.write(Some(w), &format!("so far: {}", all.join(", ")));
        }
        if self.t - self.shot_at > EVERY {
            self.picture(0.0, "play");
        }
    }

    /// Where to save a picture of this frame, if one is due.
    pub fn due(&mut self) -> Option<PathBuf> {
        let ready = self.want.as_ref().is_some_and(|w| w.0 <= self.t);
        if !ready || self.t - self.shot_at < GAP || self.shots >= MOST {
            return None;
        }
        let (_, tag) = self.want.take()?;
        self.shots += 1;
        self.shot_at = self.t;
        let name = format!("{:04}-{:04}s-{tag}.png", self.shots, self.t as u32);
        self.write(None, &format!("[{name}]"));
        Some(self.dir.join(name))
    }
}

impl Drop for Diary {
    fn drop(&mut self) {
        let all: Vec<String> = self.tally.iter().map(|(k, n)| format!("{n} {k}")).collect();
        let slow = self.hitches;
        self.write(
            None,
            &format!("THE END. {}. {slow} slow frames.", all.join(", ")),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::loadout::Loadout;
    use crate::game::stage::{expand, stage_def, tech_through};
    use crate::game::world::Harm;

    #[test]
    fn a_diary_says_what_hurt_and_asks_for_a_picture_of_it() {
        let dir = std::env::temp_dir().join(format!("revolve-diary-{}", std::process::id()));
        let mut w = World::new(
            expand(0, &stage_def(0), 0),
            tech_through(0),
            Loadout::default(),
        );
        let mut d = Diary::open(&dir).unwrap();
        d.frame(GameState::Playing, Some(&w));
        w.blame = Some(Harm::Slag);
        w.hurt(1, 0.0, 0.0);
        let events = std::mem::take(&mut w.events);
        d.events(&w, &events);
        assert!(d.due().is_none(), "a moment later, not at once");
        std::thread::sleep(std::time::Duration::from_millis(90));
        d.frame(GameState::Playing, Some(&w));
        let shot = d.due().expect("no picture");
        assert!(shot.to_string_lossy().ends_with("s-hurt-Slag.png"));
        assert!(d.due().is_none(), "one is enough");
        drop(d);
        let log = std::fs::read_to_string(dir.join("run-01/log.txt")).unwrap();
        assert!(
            log.contains("HURT by Slag") && log.contains("1 hits taken"),
            "{log}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
