//! Settings and progress, persisted as human-readable `.ron`.
//!
//! Files live in the platform's per-user config folder (override with
//! `REVOLVE_DATA_DIR`). Writes go to a temporary file first, so a crash can
//! never leave a half-written save, and an unreadable file is set aside as
//! `*.bad` rather than overwritten.

use crate::engine::input::Bindings;
use crate::engine::pad::PadSettings;
use crate::game::ghost::Ghost;
use crate::game::loadout::Loadout;
use crate::game::stage::STAGE_COUNT;
use crate::ui::lessons::Lesson;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const RESOLUTIONS: [(u32, u32); 7] = [
    (1280, 720),
    (1366, 768),
    (1600, 900),
    (1920, 1080),
    (2560, 1440),
    (3440, 1440),
    (3840, 2160),
];
/// 0 means unlimited.
pub const FRAME_CAPS: [u32; 6] = [60, 120, 144, 165, 240, 0];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Display {
    pub resolution: (u32, u32),
    pub fullscreen: bool,
    pub vsync: bool,
    pub frame_cap: u32,
    /// 0..1 multiplier on camera shake.
    pub shake: f32,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            resolution: (1600, 900),
            fullscreen: false,
            vsync: true,
            frame_cap: 0,
            shake: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Audio {
    pub master: f32,
    pub sfx: f32,
    pub music: f32,
}

impl Default for Audio {
    fn default() -> Self {
        Self {
            master: 0.8,
            sfx: 0.9,
            music: 0.6,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub display: Display,
    pub audio: Audio,
    pub controls: Bindings,
    pub controller: PadSettings,
}

impl Settings {
    /// Clamp anything a hand-edited file could have broken.
    fn sanitise(&mut self) {
        let d = &mut self.display;
        d.resolution.0 = d.resolution.0.clamp(640, 7680);
        d.resolution.1 = d.resolution.1.clamp(360, 4320);
        if d.frame_cap != 0 {
            d.frame_cap = d.frame_cap.clamp(30, 1000);
        }
        let unit = |v: &mut f32| {
            *v = if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                1.0
            }
        };
        unit(&mut d.shake);
        unit(&mut self.audio.master);
        unit(&mut self.audio.sfx);
        unit(&mut self.audio.music);
        self.controls.complete();
        self.controller.complete();
    }
}

/// An unfinished climb, saved between strata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunSave {
    pub stratum: usize,
    pub seed: u64,
    /// Carried gear and hull as they were at the foot of the stratum, or on
    /// reaching its Warden.
    #[serde(default)]
    pub loadout: Loadout,
    #[serde(default)]
    pub hull: Option<i32>,
    /// The climb is done and only the Warden is left; and how long it took.
    #[serde(default)]
    pub at_warden: bool,
    #[serde(default)]
    pub clock: f32,
    /// 0 for a first climb, 1 for the Second Ascent, and so on.
    #[serde(default)]
    pub ascent: u32,
    /// The whole climb so far, from the ground floor.
    #[serde(default)]
    pub tally: Tally,
}

/// What a climb has cost, over every stratum of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tally {
    pub time: f32,
    pub hits: u32,
    pub slain: u32,
    pub deaths: u32,
}

/// "Second Ascent" for 1, and so on.
pub fn ascent_name(n: u32) -> String {
    const NTH: [&str; 9] = [
        "First", "Second", "Third", "Fourth", "Fifth", "Sixth", "Seventh", "Eighth", "Ninth",
    ];
    match NTH.get(n as usize) {
        Some(nth) => format!("{nth} Ascent"),
        None => format!("Ascent {}", n + 1),
    }
}

impl RunSave {
    pub fn fresh(stratum: usize, seed: u64) -> Self {
        Self {
            stratum,
            seed,
            loadout: Loadout::default(),
            hull: None,
            at_warden: false,
            clock: 0.0,
            ascent: 0,
            tally: Tally::default(),
        }
    }
}

/// How the player has done on the latest daily tower they tried.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DailyScore {
    pub day: u32,
    pub best: Option<f32>,
    pub tries: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    /// Highest stratum index the player may start from.
    pub unlocked: usize,
    pub best_times: Vec<Option<f32>>,
    /// Layout each best time was set on, if a ghost of it was kept.
    pub best_seeds: Vec<Option<u64>>,
    pub daily: DailyScore,
    pub run: Option<RunSave>,
    pub ascended: bool,
    /// Highest ascent that may be begun; 0 until the tower has been climbed.
    pub ascent: u32,
    /// Moves the player has shown they know; never prompted for again.
    pub learned: Vec<Lesson>,
}

impl Progress {
    fn sanitise(&mut self) {
        self.unlocked = self.unlocked.min(STAGE_COUNT - 1);
        // Climbed to the top before there was a second ascent to begin.
        self.ascent = self.ascent.max(self.ascended as u32);
        self.best_times.resize(STAGE_COUNT, None);
        self.best_seeds.resize(STAGE_COUNT, None);
        if self.run.as_ref().is_some_and(|r| r.stratum >= STAGE_COUNT) {
            self.run = None;
        }
    }

    /// Record a clear; returns true for a new best time.
    pub fn record_clear(&mut self, stratum: usize, time: f32) -> bool {
        self.sanitise();
        self.unlocked = self.unlocked.max((stratum + 1).min(STAGE_COUNT - 1));
        self.ascended |= stratum + 1 == STAGE_COUNT;
        let best = &mut self.best_times[stratum];
        let improved = best.is_none_or(|b| time < b);
        if improved {
            *best = Some(time);
        }
        improved
    }
}

/// Where things are saved; `None` keeps everything in memory (headless runs).
#[derive(Debug, Clone)]
pub struct Store {
    dir: Option<PathBuf>,
}

impl Store {
    pub fn user() -> Self {
        let env = |k: &str| {
            std::env::var_os(k)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let dir = env("REVOLVE_DATA_DIR").or_else(|| {
            if cfg!(windows) {
                env("APPDATA").map(|d| d.join("Revolve"))
            } else {
                env("XDG_CONFIG_HOME")
                    .or_else(|| env("HOME").map(|h| h.join(".config")))
                    .map(|d| d.join("revolve"))
            }
        });
        Self { dir }
    }

    pub fn memory() -> Self {
        Self { dir: None }
    }

    #[cfg(test)]
    fn at(dir: &Path) -> Self {
        Self {
            dir: Some(dir.to_path_buf()),
        }
    }

    fn load<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        let Some(path) = self.dir.as_ref().map(|d| d.join(name)) else {
            return T::default();
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            return T::default();
        };
        ron::from_str(&text).unwrap_or_else(|e| {
            log::warn!("{} is unreadable ({e}); starting fresh", path.display());
            let _ = std::fs::rename(&path, path.with_extension("ron.bad"));
            T::default()
        })
    }

    fn save<T: Serialize>(&self, name: &str, value: &T) {
        let Some(dir) = &self.dir else { return };
        if let Err(e) = write_atomic(dir, name, value) {
            log::error!("could not save {name}: {e}");
        }
    }

    pub fn load_settings(&self) -> Settings {
        let mut s: Settings = self.load("settings.ron");
        s.sanitise();
        s
    }

    pub fn save_settings(&self, s: &Settings) {
        self.save("settings.ron", s);
    }

    pub fn load_progress(&self) -> Progress {
        let mut p: Progress = self.load("progress.ron");
        p.sanitise();
        p
    }

    pub fn save_progress(&self, p: &Progress) {
        self.save("progress.ron", p);
    }

    /// `name` is a stratum number, or `daily`.
    pub fn load_ghost(&self, name: &str) -> Option<Ghost> {
        let g: Ghost = self.load(&format!("ghost-{name}.ron"));
        g.is_whole().then_some(g)
    }

    pub fn save_ghost(&self, name: &str, g: &Ghost) {
        self.save(&format!("ghost-{name}.ron"), g);
    }
}

fn write_atomic<T: Serialize>(dir: &Path, name: &str, value: &T) -> Result<(), String> {
    let text = ron::ser::to_string_pretty(value, Default::default()).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(name)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::input::Action;
    use crate::engine::pad::{LayoutChoice, PadButton};
    use winit::keyboard::KeyCode;

    /// A unique folder under the system temp dir, removed when dropped.
    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let d = std::env::temp_dir().join(format!("revolve-test-{tag}-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&d);
            Self(d)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn settings_round_trip() {
        let dir = TempDir::new("settings");
        let store = Store::at(&dir.0);
        let mut s = Settings::default();
        s.display.resolution = (2560, 1440);
        s.display.vsync = false;
        s.audio.music = 0.25;
        s.controls.rebind(Action::Dash, KeyCode::KeyQ);
        s.controller
            .rebind(Action::Jump, crate::engine::pad::PadButton::East);
        s.controller.layout = crate::engine::pad::LayoutChoice::Nintendo;
        store.save_settings(&s);
        assert_eq!(store.load_settings(), s);
    }

    #[test]
    fn missing_and_partial_files_fall_back_to_defaults() {
        let dir = TempDir::new("partial");
        let store = Store::at(&dir.0);
        assert_eq!(store.load_settings(), Settings::default());
        std::fs::write(dir.0.join("settings.ron"), "(audio: (music: 0.1))").unwrap();
        let s = store.load_settings();
        assert_eq!(s.audio.music, 0.1);
        assert_eq!(s.audio.master, Audio::default().master);
        assert_eq!(s.display, Display::default());
        assert_eq!(s.controls, Bindings::default());
    }

    #[test]
    fn a_setting_that_no_longer_exists_costs_nothing() {
        // Builds up to 24 December 2026 let the D-pad turn the tower.
        for old in ["Auto", "Turn", "Walk"] {
            let dir = TempDir::new("dpad");
            let text = format!(
                "(audio: (master: 0.3), controller: (layout: Nintendo, dpad: {old}, \
                 buttons: {{Jump: East, Dash: L1}}))"
            );
            std::fs::write(dir.0.join("settings.ron"), text).unwrap();
            let s = Store::at(&dir.0).load_settings();
            assert_eq!(s.audio.master, 0.3);
            assert_eq!(s.controller.layout, LayoutChoice::Nintendo);
            assert_eq!(s.controller.buttons[&Action::Jump], PadButton::East);
            assert!(!dir.0.join("settings.ron.bad").exists());
        }
    }

    #[test]
    fn corrupt_files_are_set_aside_not_destroyed() {
        let dir = TempDir::new("corrupt");
        let store = Store::at(&dir.0);
        std::fs::write(dir.0.join("settings.ron"), "{{{ nope").unwrap();
        assert_eq!(store.load_settings(), Settings::default());
        let kept = std::fs::read_to_string(dir.0.join("settings.ron.bad")).unwrap();
        assert_eq!(kept, "{{{ nope");
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let dir = TempDir::new("range");
        std::fs::write(
            dir.0.join("settings.ron"),
            "(display: (resolution: (1, 99999), frame_cap: 3), audio: (master: 9.0, sfx: -4.0))",
        )
        .unwrap();
        let s = Store::at(&dir.0).load_settings();
        assert_eq!(s.display.resolution, (640, 4320));
        assert_eq!(s.display.frame_cap, 30);
        assert_eq!((s.audio.master, s.audio.sfx), (1.0, 0.0));
    }

    #[test]
    fn progress_round_trips_and_tracks_unlocks() {
        let dir = TempDir::new("progress");
        let store = Store::at(&dir.0);
        let mut p = store.load_progress();
        assert_eq!(p.unlocked, 0);
        assert!(p.record_clear(0, 90.0));
        assert!(!p.record_clear(0, 120.0), "slower is not a best");
        assert!(p.record_clear(0, 80.0));
        let mut run = RunSave::fresh(1, 77);
        run.loadout.take(crate::game::loadout::Offer::POOL[1]);
        run.hull = Some(3);
        p.run = Some(run);
        p.learned = vec![Lesson::Jump, Lesson::DoubleJump];
        store.save_progress(&p);
        let q = store.load_progress();
        assert_eq!(q, p);
        assert_eq!(q.unlocked, 1);
        assert_eq!(q.best_times[0], Some(80.0));
        p.record_clear(STAGE_COUNT - 1, 1.0);
        assert_eq!(p.unlocked, STAGE_COUNT - 1);
        assert!(p.ascended);
    }

    /// Exactly what the game wrote before lessons existed.
    #[test]
    fn saves_from_before_lessons_still_load() {
        let dir = TempDir::new("old-progress");
        std::fs::write(
            dir.0.join("progress.ron"),
            "(unlocked: 2, best_times: [Some(75.9), Some(112.1), None, None, None, None],
              run: Some((stratum: 2, seed: 1146472564, loadout: (blade: PneumaticRapier,
              gun: ArcThrower, relics: []), hull: Some(3))), ascended: false)",
        )
        .unwrap();
        let p = Store::at(&dir.0).load_progress();
        assert_eq!((p.unlocked, p.best_times[0]), (2, Some(75.9)));
        assert!(p.best_seeds.iter().all(|s| s.is_none()) && p.daily.day == 0);
        assert_eq!(p.ascent, p.ascended as u32);
        let run = p.run.expect("the climb survives");
        assert_eq!((run.stratum, run.hull), (2, Some(3)));
        assert!(!run.at_warden && run.clock == 0.0);
        assert!(p.learned.is_empty());
    }

    #[test]
    fn memory_store_writes_nothing() {
        let s = Store::memory();
        s.save_settings(&Settings::default());
        assert_eq!(s.load_settings(), Settings::default());
    }
}
