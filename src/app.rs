//! The game itself, minus the window: owns the state machine, the current
//! climb, menus, audio and saves. Each frame it consumes input and produces a
//! [`FrameData`] and a UI batch. It never touches the GPU or the OS window;
//! anything it needs from them is queued as a [`HostCmd`].

use crate::config::{DailyScore, Display, Progress, RunSave, Settings, Store, Tally, ascent_name};
use crate::diary::Diary;
use crate::engine::audio::{AudioEngine, Cue, Mood};
use crate::engine::frame::FrameData;
use crate::engine::input::{Action, Input};
use crate::engine::renderer::StageGeometry;
use crate::engine::timestep::{FixedTimestep, SIM_DT};
use crate::engine::ui::{Align, FontId, Rect, UiBatch};
use crate::game::autopilot::Autopilot;
use crate::game::enemies::{Enemy, LURE};
use crate::game::ferry::{Beat, Ride};
use crate::game::ghost::{self, Daily, Ghost};
use crate::game::loadout::{Loadout, Offer};
use crate::game::player::{Intent, MoveEvent, Tech, TechSet};
use crate::game::props::Struck;
use crate::game::scene::Scene;
use crate::game::stage::{self, EnemyKind, EnemySpawn, STAGE_COUNT, Stage};
use crate::game::stage_view::{self, StageView};
use crate::game::warden::Deed;
use crate::game::world::{Event, EventKind, Outcome, World};
use crate::math::{approach, damp};
use crate::state::{GameState, StateMachine};
use crate::ui::hud::Hud;
use crate::ui::lessons::{Tutor, moves};
use crate::ui::loading::{self, LoadingInfo};
use crate::ui::screens::{self, Choice, DailyCard, Summary};
use crate::ui::settings::SettingsScreen;
use crate::ui::shrine::{self, Pick};
use crate::ui::{GOLD, INK, Menu, PALE_GOLD, PLATE_LOW, PLATE_TOP, UiInput, metres};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// Requests for the platform layer.
pub enum HostCmd {
    Upload(Box<StageGeometry>),
    ApplyDisplay(Display),
    Quit,
}

/// How the app was launched.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// No audio, no saves, no artificial waits: tests and screenshots.
    pub headless: bool,
    /// Let the bot play.
    pub autoplay: bool,
    /// F1-F7 toggle movement tech, F8 heals, F9 clears the stratum.
    pub dev: bool,
    /// Started on a chosen stratum or screen: leave the player's save alone.
    pub practice: bool,
    pub seed: Option<u64>,
    /// Pretend it is this day, counted from 1970, for the daily tower.
    pub day: Option<u32>,
}

/// What a climb is for: this decides what is saved when it ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Venture {
    /// The climb proper, carried from stratum to stratum.
    Climb,
    /// The layout of a best time, against its ghost.
    Race,
    /// Today's tower.
    Daily(u32),
    /// A side trip to a sister tower; the climb waits.
    Sister,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goal {
    Title,
    Play(Venture),
    /// Back from a sister tower to the climb that was left.
    Return,
}

/// What a trip to a sister tower brings home.
#[derive(Debug, Clone)]
struct Prize {
    loadout: Loadout,
    hull: i32,
    won: bool,
}

struct Loaded {
    stage: Stage,
    geo: StageGeometry,
    view: StageView,
}

struct LoadJob {
    goal: Goal,
    progress: Arc<AtomicU32>,
    rx: Receiver<Loaded>,
    done: Option<Loaded>,
}

struct Session {
    world: World,
    scene: Scene,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    Load {
        stratum: usize,
        seed: u64,
        goal: Goal,
    },
    /// The finished load job takes over.
    Enter,
    Title,
    Quit,
}

const FADE_TIME: f32 = 0.32;
/// Long enough to read the title and lore, even when loading is instant.
const MIN_LOADING: f32 = 2.6;
/// Beat between the end of a climb and its summary.
const OUTCOME_DELAY: f32 = 1.25;

impl Session {
    /// Leap for the chain, from wherever the hunter is standing by it.
    fn set_sail(&mut self) {
        let (b, stage) = (self.world.player.body, &self.world.stage);
        if let Some(m) = stage.mooring {
            let radius = stage.profile.radius_at(m.y);
            let dock = (m.theta, m.y);
            self.scene.board(Ride::out(dock, (b.theta, b.y), radius));
        }
    }
}

/// How long the gap to a ghost stays on screen.
const GAP_SHOWN: f32 = 2.6;
/// Key of each stratum's score, as a MIDI note.
const KEYS: [i32; STAGE_COUNT] = [33, 31, 34, 32, 30, 29];

pub struct App {
    options: Options,
    pub machine: StateMachine,
    pub settings: Settings,
    pub progress: Progress,
    store: Store,
    pub input: Input,
    audio: AudioEngine,
    pub ui: UiBatch,
    menu: Menu,
    strata_open: bool,
    settings_screen: SettingsScreen,
    /// Shrine whose offers are on screen; the climb waits meanwhile.
    communing: Option<usize>,
    hud: Hud,
    tutor: Tutor,
    session: Option<Session>,
    job: Option<LoadJob>,
    info: Option<LoadingInfo>,
    shown_progress: f32,
    fade: f32,
    pending: Option<Pending>,
    clock: FixedTimestep,
    pub time: f32,
    bot: Option<Autopilot>,
    /// `(numeral, name, altitude)` for every stratum.
    strata: Vec<(String, String, (f32, f32))>,
    summary: Summary,
    outcome_timer: f32,
    /// Controller message and its age.
    notice: Option<(String, f32)>,
    /// Stratum and seed of the climb in progress.
    current: (usize, u64),
    venture: Venture,
    /// The climb left behind while visiting a sister tower.
    parked: Option<World>,
    prize: Option<Prize>,

    /// This climb as it happens, and the one it is up against.
    tape: Ghost,
    rival: Option<Ghost>,
    /// Ghosts already read or made, by name.
    ghosts: BTreeMap<String, Ghost>,
    /// Height at which the rival was last compared.
    marked: f32,
    daily: Daily,
    /// Notes and pictures of this session, if it is a playtest.
    pub diary: Option<Diary>,
    /// Seconds since the last gate of all opened.
    epilogue: f32,
    lore_turn: u64,
    pub commands: Vec<HostCmd>,
}

impl App {
    pub fn new(options: Options) -> Self {
        let (store, audio) = if options.headless {
            (Store::memory(), AudioEngine::silent())
        } else {
            (Store::user(), AudioEngine::open())
        };
        let settings = store.load_settings();
        let progress = store.load_progress();
        let store = if options.practice {
            Store::memory()
        } else {
            store
        };
        let strata = (0..STAGE_COUNT)
            .map(|i| {
                let d = stage::stage_def(i);
                (d.numeral, d.name, d.altitude)
            })
            .collect();
        let mut app = Self {
            machine: StateMachine::new(),
            input: Input::new(
                settings.controls.clone(),
                settings.controller.clone(),
                !options.headless,
            ),
            settings,
            store,
            audio,
            ui: UiBatch::default(),
            menu: Menu::default(),
            strata_open: false,
            settings_screen: SettingsScreen::default(),
            communing: None,
            hud: Hud::default(),
            tutor: Tutor::default(),
            session: None,
            job: None,
            info: None,
            shown_progress: 0.0,
            fade: 0.0,
            pending: None,
            clock: FixedTimestep::default(),
            time: 0.0,
            bot: None,
            strata,
            summary: Summary::default(),
            outcome_timer: 0.0,
            notice: None,
            current: (0, 0),
            venture: Venture::Climb,
            parked: None,
            prize: None,

            tape: Ghost::default(),
            rival: None,
            ghosts: BTreeMap::new(),
            marked: 0.0,
            daily: Daily::on(options.day.unwrap_or_else(ghost::today)),
            diary: None,
            epilogue: 0.0,
            lore_turn: 0,
            commands: Vec::new(),
            progress,
            options,
        };
        app.apply_volumes();
        let shown = app
            .progress
            .run
            .as_ref()
            .map_or(app.progress.unlocked, |r| r.stratum);
        app.start_load(shown, 0, Goal::Title);
        app
    }

    pub fn state(&self) -> GameState {
        self.machine.current()
    }

    #[cfg(test)]
    fn world(&self) -> Option<&World> {
        self.session.as_ref().map(|s| &s.world)
    }

    /// The mouse pointer is hidden during play.
    pub fn wants_cursor(&self) -> bool {
        self.state() != GameState::Playing
    }

    fn apply_volumes(&self) {
        let a = &self.settings.audio;
        self.audio.set_volumes(a.master, a.sfx, a.music);
    }

    fn fresh_seed(&self) -> u64 {
        self.options.seed.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_nanos() as u64 & 0xFFFF_FFFF)
        })
    }

    // --- Loading ------------------------------------------------------------

    fn start_load(&mut self, stratum: usize, seed: u64, goal: Goal) {
        let progress = Arc::new(AtomicU32::new(0));
        let (tx, rx) = channel();
        let shared = progress.clone();
        let def = self.def_for(stratum, goal);
        // The stage to go back to is already built and proven.
        let kept = (goal == Goal::Return)
            .then(|| self.parked.as_ref().map(|w| w.stage.clone()))
            .flatten();
        let plan = def.clone();
        std::thread::spawn(move || {
            let report = |p: f32| shared.store((p * 1e4) as u32, Ordering::Relaxed);
            let stage =
                kept.unwrap_or_else(|| stage::load(stratum, &plan, seed, &|p| report(p * 0.7)));
            report(0.72);
            let (geo, view) = stage_view::build(&stage);
            report(1.0);
            // The receiver only disappears if the game is shutting down.
            let _ = tx.send(Loaded { stage, geo, view });
        });
        self.job = Some(LoadJob {
            goal,
            progress,
            rx,
            done: None,
        });
        self.shown_progress = 0.0;
        self.info = (goal != Goal::Title).then(|| {
            let d = def;
            self.lore_turn += 1;
            let pick = (seed.wrapping_add(self.lore_turn) % d.lore.len() as u64) as usize;
            LoadingInfo {
                numeral: d.numeral,
                name: d.name,
                altitude: d.altitude,
                lore: d.lore[pick].clone(),
                unlocks: d.unlocks,
            }
        });
        if let Goal::Play(v) = goal {
            self.venture = v;
            if v != Venture::Sister {
                self.current = (stratum, seed);
                self.parked = None;
            }
        }
    }

    /// The stage file behind a load, with the day's twists if it is a daily.
    fn def_for(&self, stratum: usize, goal: Goal) -> stage::StageDef {
        match goal {
            Goal::Play(Venture::Sister) => {
                let mut d = stage::tower_def(stratum);
                d.ascend(self.ascent());
                d
            }
            Goal::Play(Venture::Climb) => {
                let mut d = stage::stage_def(stratum);
                d.ascend(self.ascent());
                d
            }
            Goal::Play(Venture::Daily(_)) => {
                let mut d = stage::stage_def(stratum);
                self.daily.bend(&mut d);
                d
            }
            _ => stage::stage_def(stratum),
        }
    }

    /// Which ascent the saved climb is.
    fn ascent(&self) -> u32 {
        self.progress.run.as_ref().map_or(0, |r| r.ascent)
    }

    /// The ghost kept under `name`, from memory or disk.
    fn ghost(&mut self, name: &str) -> Option<Ghost> {
        if !self.ghosts.contains_key(name)
            && let Some(g) = self.store.load_ghost(name)
        {
            self.ghosts.insert(name.into(), g);
        }
        self.ghosts.get(name).cloned()
    }

    fn keep_ghost(&mut self, name: &str) {
        let g = self.tape.clone();
        self.store.save_ghost(name, &g);
        self.ghosts.insert(name.into(), g);
    }

    fn update_loading(&mut self, dt: f32) {
        let headless = self.options.headless;
        let Some(job) = &mut self.job else { return };
        if job.done.is_none() {
            let got = if headless {
                job.rx.recv().map_err(|_| TryRecvError::Disconnected)
            } else {
                job.rx.try_recv()
            };
            match got {
                Ok(l) => job.done = Some(l),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    log::error!("stage loading failed; returning to the title");
                    self.job = None;
                    self.request(Pending::Title);
                    return;
                }
            }
        }
        let real = job.progress.load(Ordering::Relaxed) as f32 / 1e4;
        let min = match (headless, job.goal) {
            (true, _) => 0.0,
            (_, Goal::Title) => 0.7,
            (_, Goal::Return) => 1.4,
            (_, Goal::Play(_)) => MIN_LOADING,
        };
        let ready = job.done.is_some() && self.machine.elapsed >= min;
        // Never show more than is really done, nor finish before the minimum.
        let paced = if min > 0.0 {
            (self.machine.elapsed / min).min(1.0)
        } else {
            1.0
        };
        self.shown_progress = damp(self.shown_progress, real.min(paced), 9.0, dt);
        if ready && (self.shown_progress > 0.985 || headless) {
            self.shown_progress = 1.0;
            self.request(Pending::Enter);
        }
    }

    fn enter_loaded(&mut self) {
        let Some(LoadJob {
            goal,
            done: Some(l),
            ..
        }) = self.job.take()
        else {
            return;
        };
        let index = l.stage.index;
        self.commands.push(HostCmd::Upload(Box::new(l.geo)));
        let tech = stage::tech_through(index);
        let (seed, mut resumed) = (self.current.1, false);
        let mut world = match goal {
            Goal::Return => self.come_ashore(l.stage, tech),
            Goal::Title => World::new(l.stage, tech, Loadout::default()),
            Goal::Play(Venture::Climb) => {
                let run = self
                    .progress
                    .run
                    .clone()
                    .unwrap_or_else(|| RunSave::fresh(index, seed));
                let mut w = World::new(l.stage, tech, run.loadout.clone());
                if let Some(h) = run.hull {
                    w.hull = h.clamp(1, w.max_hull);
                }
                if run.at_warden {
                    w.start_at_warden();
                    w.time = run.clock;
                    resumed = true;
                }
                w
            }
            Goal::Play(Venture::Race) => World::new(l.stage, tech, Loadout::default()),
            Goal::Play(Venture::Daily(_)) => {
                let gear = self.daily.loadout(&tech);
                let mut w = World::new(l.stage, tech, gear);
                self.daily.equip(&mut w);
                w
            }
            Goal::Play(Venture::Sister) => {
                let from = self.session.take().map(|s| s.world);
                let gear = from.as_ref().map(|w| w.loadout.clone());
                let mut w = World::new(l.stage, tech, gear.unwrap_or_default());
                if let Some(f) = &from {
                    w.hull = f.hull;
                }
                self.parked = from;
                w
            }
        };
        self.communing = None;
        if let Goal::Play(v) = goal
            && v != Venture::Sister
        {
            let rival = match v {
                Venture::Daily(_) => self.ghost("daily"),
                _ => self.ghost(&index.to_string()),
            };
            self.rival = rival.filter(|g| g.seed == seed && g.stratum == index && !resumed);
            // A retry from the Warden's floor still belongs to the same climb.
            if !resumed || (self.tape.seed, self.tape.stratum) != (seed, index) {
                self.tape = Ghost::new(index, seed);
            }
            self.marked = 0.0;
        }
        world.events.clear();
        let b = world.player.body;
        let mut scene = Scene::new(l.view, &world.stage, b.theta, b.y);
        // Trips to and from a sister tower come in along the chain.
        let dock = match goal {
            Goal::Play(Venture::Sister) => Some((b.theta, b.y)),
            Goal::Return => world.stage.mooring.map(|m| (m.theta, m.y)),
            _ => None,
        };
        if let Some(d) = dock {
            let radius = world.stage.profile.radius_at(d.1);
            scene.board(Ride::home(d, (b.theta, b.y), radius));
        }
        self.hud = Hud::new(&world);
        self.audio.music(KEYS[index], 0.15, Mood::Climb);
        self.clock.reset();
        self.outcome_timer = 0.0;
        match goal {
            Goal::Title => {
                self.session = Some(Session { world, scene });
                self.machine.go(GameState::MainMenu);
                self.open_title();
            }
            Goal::Return => {
                let won = self.prize.take().is_some_and(|p| p.won);
                let (title, line) = if won {
                    (
                        "THE CHAIN HOLDS",
                        "Back to the climb, with what you found there",
                    )
                } else {
                    (
                        "DRAGGED HOME",
                        "The chain brought you back, and little else",
                    )
                };
                self.hud.toast(title, line);
                self.session = Some(Session { world, scene });
                self.machine.go(GameState::Playing);
                self.venture = Venture::Climb;
            }
            Goal::Play(v) => {
                let def = &world.stage.def;
                let title = format!("{}   {}", def.numeral, def.name.to_uppercase());
                let line = match (v, &world.warden) {
                    (Venture::Daily(_), _) => {
                        let [a, b] = self.daily.twists;
                        format!("{}  -  {}", a.name(), b.name())
                    }
                    (Venture::Race, _) => "Race your own ghost".into(),
                    (_, Some(k)) if resumed => format!("{} is waiting", k.def.name),
                    (Venture::Climb, _) if self.ascent() > 0 => {
                        let to = metres(def.altitude.1);
                        format!("{}  -  climb to {to}", ascent_name(self.ascent()))
                    }
                    _ => format!("Climb to {}", metres(def.altitude.1)),
                };
                self.hud.toast(title, line);
                for t in def
                    .unlocks
                    .iter()
                    .filter(|_| v == Venture::Climb && !resumed)
                {
                    self.hud.toast(t.name(), t.hint());
                }
                self.tutor = Tutor::new(index, &def.unlocks, &self.progress.learned);
                self.bot = self
                    .options
                    .autoplay
                    .then(|| Autopilot::new(self.current.1));
                self.session = Some(Session { world, scene });
                self.machine.go(GameState::Playing);
            }
        }
    }

    // --- Sister towers --------------------------------------------------------

    /// Step off the chain into the climb that was left, prize in hand.
    fn come_ashore(&mut self, stage: Stage, tech: TechSet) -> World {
        let Some(mut w) = self.parked.take() else {
            return World::new(stage, tech, Loadout::default());
        };
        if let Some(p) = &self.prize {
            w.loadout = p.loadout.clone();
            w.refit();
            w.hull = p.hull.clamp(1, w.max_hull);
            w.fight.ammo = w.loadout.max_ammo();
        }
        w.ferried = true;
        // The slag has not waited, but it has not cheated either.
        w.player.iframes = 2.0;
        w
    }

    /// The visit is over: head back with whatever came of it.
    fn sail_home(&mut self, won: bool) {
        let Some(s) = &self.session else { return };
        let before = self.parked.as_ref().map(|w| w.loadout.clone());
        self.prize = Some(Prize {
            // Losing costs whatever was gained there, and nearly all your hull.
            loadout: if won {
                s.world.loadout.clone()
            } else {
                before.unwrap_or_default()
            },
            hull: if won { s.world.hull + 1 } else { 1 },
            won,
        });
        let (stratum, seed) = self.current;
        self.request(Pending::Load {
            stratum,
            seed,
            goal: Goal::Return,
        });
    }

    /// Reached the top with only the Warden left: remember it.
    fn mark_checkpoint(&mut self) {
        let Some(s) = &self.session else { return };
        let w = &s.world;
        if self.venture != Venture::Climb || self.bot.is_some() {
            return;
        }
        let old = self.progress.run.take();
        self.progress.run = Some(RunSave {
            loadout: w.loadout.clone(),
            hull: Some(w.hull.max(3).min(w.max_hull)),
            at_warden: true,
            clock: w.time,
            ..old.unwrap_or_else(|| RunSave::fresh(self.current.0, self.current.1))
        });
        self.store.save_progress(&self.progress);
    }

    // --- Transitions --------------------------------------------------------

    fn request(&mut self, p: Pending) {
        if self.pending.is_none() {
            self.pending = Some(p);
        }
    }

    fn update_fade(&mut self, dt: f32) {
        let target = if self.pending.is_some() { 1.0 } else { 0.0 };
        let rate = if self.options.headless {
            1e3
        } else {
            dt / FADE_TIME
        };
        self.fade = approach(self.fade, target, rate);
        if self.fade < 1.0 {
            return;
        }
        match self.pending.take() {
            Some(Pending::Load {
                stratum,
                seed,
                goal,
            }) => {
                if self.machine.go(GameState::Loading) {
                    self.start_load(stratum, seed, goal);
                }
            }
            Some(Pending::Enter) => self.enter_loaded(),
            Some(Pending::Title) => {
                if self.machine.go(GameState::MainMenu) {
                    self.open_title();
                }
            }
            Some(Pending::Quit) => self.commands.push(HostCmd::Quit),
            None => {}
        }
        self.input.clear_presses();
    }

    fn open_title(&mut self) {
        self.menu.open(0);
        self.strata_open = false;
        self.bot = None;
        (self.parked, self.prize) = (None, None);
        self.venture = Venture::Climb;
        self.daily = Daily::on(self.options.day.unwrap_or_else(ghost::today));
        self.audio.music(KEYS[self.current.0], 0.12, Mood::Climb);
    }

    fn begin_climb(&mut self, run: RunSave) {
        let (stratum, seed) = (run.stratum, run.seed);
        self.progress.run = Some(run);
        self.store.save_progress(&self.progress);
        self.request(Pending::Load {
            stratum,
            seed,
            goal: Goal::Play(Venture::Climb),
        });
    }

    /// Start something that leaves the saved climb alone.
    fn begin_venture(&mut self, stratum: usize, seed: u64, v: Venture) {
        if let Venture::Daily(day) = v {
            let d = &mut self.progress.daily;
            if d.day != day {
                *d = DailyScore {
                    day,
                    ..Default::default()
                };
                self.ghosts.remove("daily");
            }
            d.tries += 1;
            self.store.save_progress(&self.progress);
        }
        self.request(Pending::Load {
            stratum,
            seed,
            goal: Goal::Play(v),
        });
    }

    fn choose(&mut self, c: Choice) {
        match c {
            // Starting again means whatever was being played.
            Choice::Restart if self.venture == Venture::Sister => self.sail_home(false),
            Choice::Restart if self.venture != Venture::Climb => {
                self.begin_venture(self.current.0, self.current.1, self.venture);
            }
            Choice::Race(i) => {
                if let Some(seed) = self.progress.best_seeds[i] {
                    self.begin_venture(i, seed, Venture::Race);
                }
            }
            Choice::Daily => {
                let d = self.daily.clone();
                self.begin_venture(d.stratum, d.seed, Venture::Daily(d.day));
            }
            Choice::FromFoot => {
                let (stratum, seed) = self.current;
                let mut run = RunSave::fresh(stratum, seed);
                if let Some(old) = &self.progress.run {
                    run.loadout = old.loadout.clone();
                    (run.ascent, run.tally) = (old.ascent, old.tally);
                }
                self.begin_climb(run);
            }
            Choice::Ascend => {
                let ascent = self.progress.ascent.max(1);
                self.begin_climb(RunSave {
                    ascent,
                    ..RunSave::fresh(0, self.fresh_seed())
                });
            }
            // The saved run always describes the foot of the next stratum to
            // play, or the Warden at its head, so continuing, ascending and
            // retrying are the same thing.
            Choice::Continue | Choice::NextStratum | Choice::Restart => {
                let (stratum, seed) = self.current;
                let run = self
                    .progress
                    .run
                    .clone()
                    .unwrap_or_else(|| RunSave::fresh(stratum, seed));
                self.begin_climb(run);
            }
            Choice::NewClimb => self.begin_climb(RunSave::fresh(0, self.fresh_seed())),
            Choice::Start(i) => self.begin_climb(RunSave::fresh(i, self.fresh_seed())),
            Choice::OpenStrata => {
                self.strata_open = true;
                self.menu.open(self.progress.unlocked);
            }
            Choice::CloseStrata => {
                self.strata_open = false;
                self.menu.open(2);
            }
            Choice::Settings => {
                if self.machine.go(GameState::Settings) {
                    self.settings_screen.open(self.input.detected_layout());
                }
            }
            Choice::Resume => {
                if self.machine.go(GameState::Playing) {
                    self.clock.reset();
                }
            }
            Choice::Title => self.request(Pending::Title),
            Choice::Quit => self.request(Pending::Quit),
        }
    }

    pub fn pause(&mut self) {
        if self.state() == GameState::Playing && self.machine.go(GameState::Paused) {
            self.menu.open(0);
            self.audio.play(Cue::UiBack, 1.0, 0.0);
        }
    }

    // --- Frame --------------------------------------------------------------

    /// Advance and draw one frame of `dt` seconds into `self.ui`.
    pub fn frame(&mut self, dt: f32, width: u32, height: u32) -> FrameData {
        self.time += dt;
        self.machine.elapsed += dt;
        self.input.poll_pads();
        self.ui.begin(width, height);
        self.watch_controllers(dt);
        self.update_fade(dt);

        let aspect = width as f32 / height.max(1) as f32;
        let mut frame = match self.state() {
            GameState::Loading => {
                self.update_loading(dt);
                loading::draw(
                    &mut self.ui,
                    self.info.as_ref(),
                    self.shown_progress,
                    self.time,
                );
                self.input.clear_presses();
                FrameData {
                    post: crate::engine::frame::PostParams {
                        fade: 1.0,
                        ..Default::default()
                    },
                    ..Default::default()
                }
            }
            GameState::MainMenu => self.main_menu(dt, aspect),
            GameState::Playing => self.play(dt, aspect),
            GameState::Paused | GameState::Death | GameState::StratumClear => {
                self.overlay(dt, aspect)
            }
            GameState::Settings => self.settings(dt, aspect),
        };
        frame.time = self.time;

        for cue in self
            .menu
            .sounds
            .drain(..)
            .chain(self.settings_screen.menu.sounds.drain(..))
        {
            self.audio.play(cue, 1.0, 0.0);
        }
        self.draw_notice();
        if self.fade > 0.0 {
            let k = self.fade * self.fade * (3.0 - 2.0 * self.fade);
            let full = Rect::new(0.0, 0.0, self.ui.width, 1080.0);
            self.ui.rect(full, INK.alpha(k));
        }
        self.input.end_frame();
        if let Some(d) = &mut self.diary {
            let world = self.session.as_ref().map(|s| &s.world);
            d.frame(self.machine.current(), world);
        }
        frame
    }

    /// Announce controllers, and pause if the one in use disappears.
    fn watch_controllers(&mut self, dt: f32) {
        if let Some(name) = self.input.connected.take() {
            let layout = self.input.layout().name();
            self.notice = Some((format!("{name}  -  {layout} layout"), 0.0));
        }
        if self.input.lost {
            self.notice = Some(("Controller disconnected".into(), 0.0));
            self.pause();
        }
        if let Some((_, age)) = &mut self.notice {
            *age += dt;
            if *age > 5.0 {
                self.notice = None;
            }
        }
    }

    fn draw_notice(&mut self) {
        let Some((text, age)) = &self.notice else {
            return;
        };
        let a = (age * 4.0).min(1.0) * ((5.0 - age) * 2.0).clamp(0.0, 1.0);
        let (ui, size) = (&mut self.ui, 25.0);
        let w = ui.measure(FontId::Body, size, 0.5, text) + 56.0;
        let r = Rect::new(ui.width * 0.5 - w * 0.5, 1012.0, w, 44.0);
        ui.panel(
            r,
            PLATE_TOP.alpha(0.95 * a),
            PLATE_LOW.alpha(0.95 * a),
            GOLD.alpha(a),
            1.5,
            10.0,
        );
        let (x, y) = (ui.width * 0.5, 1042.0);
        ui.text(
            FontId::Body,
            size,
            0.5,
            x,
            y,
            Align::Center,
            PALE_GOLD.alpha(a),
            text,
        );
    }

    /// Menu input, muted while a transition is under way.
    fn menu_input(&mut self) -> UiInput {
        let i = UiInput::take(&mut self.input, &self.ui);
        if self.pending.is_some() {
            UiInput::default()
        } else {
            i
        }
    }

    fn main_menu(&mut self, dt: f32, aspect: f32) -> FrameData {
        let frame = self.backdrop(dt, aspect);
        let input = self.menu_input();
        let best = (self.progress.daily.day == self.daily.day)
            .then_some(self.progress.daily.best)
            .flatten();
        let daily = DailyCard {
            date: ghost::date(self.daily.day),
            stratum: self.strata[self.daily.stratum].1.clone(),
            twists: self.daily.twists.map(|t| t.name()),
            best,
        };
        let choice = if self.strata_open {
            screens::strata_select(
                &mut self.ui,
                &mut self.menu,
                &input,
                &self.progress,
                &self.strata,
                dt,
            )
        } else {
            let run = self.progress.run.as_ref().map(|r| {
                let s = &self.strata[r.stratum];
                let at = if r.at_warden { ", at its Warden" } else { "" };
                format!("Stratum {} - {}{at}", s.0, s.1)
            });
            screens::main_menu(
                &mut self.ui,
                &mut self.menu,
                &input,
                &self.progress,
                run.as_deref(),
                &daily,
                self.time,
                dt,
            )
        };
        if let Some(c) = choice {
            self.choose(c);
        }
        frame
    }

    /// The tower turning slowly behind the title, pushed to the right.
    fn backdrop(&mut self, dt: f32, aspect: f32) -> FrameData {
        let Some(s) = &mut self.session else {
            return FrameData::default();
        };
        s.scene.update_orbit(&s.world.stage, dt);
        let mut f = s.scene.draw_orbit(&s.world.stage, aspect);
        let shift = if self.strata_open { 0.0 } else { 0.40 };
        f.view_proj = glam::Mat4::from_translation(glam::Vec3::X * shift) * f.view_proj;
        f
    }

    /// The frozen climb behind an overlay.
    fn frozen(&mut self, dt: f32, aspect: f32, grey: f32) -> FrameData {
        let Some(s) = &mut self.session else {
            return FrameData::default();
        };
        // After a climb ends the scene keeps breathing; a pause is absolute.
        if self.machine.current() != GameState::Paused {
            let events = std::mem::take(&mut s.world.events);
            s.scene.update(&s.world, &events, 1.0, dt * 0.35);
        }
        let mut f = s.scene.draw(&s.world, self.clock.alpha(), aspect);
        f.post.desaturate = grey;
        f
    }

    fn overlay(&mut self, dt: f32, aspect: f32) -> FrameData {
        let state = self.state();
        if state == GameState::StratumClear
            && self.summary.whole.is_some()
            && let Some(s) = &mut self.session
        {
            let frame = s.scene.epilogue(&s.world, self.epilogue, dt, aspect);
            self.audio.music(KEYS[STAGE_COUNT - 1], 0.3, Mood::Dawn);
            let input = self.menu_input();
            let (ui, m, t) = (&mut self.ui, &mut self.menu, &mut self.epilogue);
            if let Some(c) = screens::ending(ui, m, &input, &self.summary, t, dt) {
                self.choose(c);
            }
            return frame;
        }
        let grey = match state {
            GameState::Death => 0.75,
            GameState::Paused => 0.45,
            _ => 0.15,
        };
        let frame = self.frozen(dt, aspect, grey * self.menu.enter(0));
        let input = self.menu_input();
        let (ui, m, sum) = (&mut self.ui, &mut self.menu, &self.summary);
        let choice = match state {
            GameState::Death => screens::death(ui, m, &input, sum, dt),
            GameState::StratumClear => screens::clear(ui, m, &input, sum, dt),
            _ => {
                let name = &self.strata[self.current.0].1;
                let known = self.session.as_ref().map(|s| moves(&s.world.tech));
                let cap = |a| self.input.cap(a);
                screens::pause(ui, m, &input, name, (&known.unwrap_or_default(), &cap), dt)
            }
        };
        if let Some(c) = choice {
            self.choose(c);
        }
        frame
    }

    fn settings(&mut self, dt: f32, aspect: f32) -> FrameData {
        // `frozen` draws whichever scene Settings was opened over.
        let playing = self.session.as_ref().is_some_and(|s| s.world.time > 0.0);
        let frame = if playing {
            let Some(s) = &self.session else {
                return FrameData::default();
            };
            let mut f = s.scene.draw(&s.world, self.clock.alpha(), aspect);
            f.post.desaturate = 0.45;
            f
        } else {
            self.backdrop(dt, aspect)
        };
        let (key, pad) = (self.input.last_key, self.input.last_pad);
        self.settings_screen.detected = self.input.detected_layout();
        let capturing = self.settings_screen.is_capturing();
        let input = self.menu_input();
        let old = self.settings.clone();
        let r = self.settings_screen.draw(
            &mut self.ui,
            &input,
            key.filter(|_| capturing),
            pad.filter(|_| capturing),
            &mut self.settings,
            dt,
        );
        if r.changed {
            self.apply_volumes();
            self.input.bindings = self.settings.controls.clone();
            self.input.pad = self.settings.controller.clone();
            if self.settings.display != old.display {
                self.commands
                    .push(HostCmd::ApplyDisplay(self.settings.display.clone()));
            }
        }
        if r.close && self.machine.close_settings() {
            self.store.save_settings(&self.settings);
            self.menu.open(if self.state() == GameState::Paused {
                2
            } else {
                4
            });
        }
        frame
    }

    // --- Playing ------------------------------------------------------------

    /// Collect one step of player input, consuming latched presses.
    fn intent(input: &mut Input) -> Intent {
        let (x, y) = input.axis();
        Intent {
            x,
            y,
            turn: input.turn_axis(),
            jump_pressed: input.take(Action::Jump),
            jump_held: input.held(Action::Jump),
            dash_pressed: input.take(Action::Dash),
            grapple_held: input.held(Action::Grapple),
            attack_pressed: input.take(Action::Attack),
            shoot_held: input.held(Action::Shoot),
            interact_pressed: input.take(Action::Interact),
        }
    }

    fn play(&mut self, dt: f32, aspect: f32) -> FrameData {
        if self.communing.is_some() {
            return self.commune(dt, aspect);
        }
        if self
            .session
            .as_ref()
            .is_some_and(|s| s.scene.ride.is_some())
        {
            return self.ride(dt, aspect);
        }
        if self.input.take(Action::Pause) && self.pending.is_none() && self.outcome_timer == 0.0 {
            self.pause();
            self.input.clear_presses();
        }
        if self.options.dev {
            self.dev_keys();
        }
        let Some(s) = &mut self.session else {
            return FrameData::default();
        };
        if self.machine.current() == GameState::Playing {
            for _ in 0..self.clock.advance(dt) {
                let live = Self::intent(&mut self.input);
                let i = match &mut self.bot {
                    Some(b) => b.play(&s.world),
                    None => live,
                };
                if i.interact_pressed
                    && let Some(n) = s.world.shrine_in_reach()
                {
                    self.communing = Some(n);
                    self.menu.open(0);
                    self.audio.play(Cue::Shrine, 0.9, 0.0);
                    break;
                }
                if i.interact_pressed
                    && self.venture == Venture::Climb
                    && s.world.mooring_in_reach()
                {
                    s.set_sail();
                    break;
                }
                s.world.step(&i, SIM_DT);
            }
        }
        // Race the clock only up to the Warden's floor, as the ghost did.
        let duel = s.world.warden.as_ref().is_some_and(|k| k.is_awake());
        if self.bot.is_none() && self.venture != Venture::Sister && !duel {
            self.tape.record(s.world.time, &s.world.moment());
        }
        s.scene.rival = self
            .rival
            .as_ref()
            .filter(|_| !duel)
            .and_then(|g| g.at(s.world.time));
        if let Some(g) = &self.rival
            && s.world.player.ground.is_some()
            && s.world.player.body.y > self.marked + 1.0
        {
            self.marked = s.world.player.body.y;
            if let Some(t) = g.reached(self.marked) {
                self.hud.gap = Some((s.world.time - t, GAP_SHOWN));
            }
        }
        // Menu-only presses must not leak into the next menu.
        for a in [Action::Confirm, Action::Back] {
            self.input.take(a);
        }
        let events = std::mem::take(&mut s.world.events);
        for e in &events {
            sound(&mut self.audio, &s.world, e);
        }
        if let Some(d) = &mut self.diary {
            d.events(&s.world, &events);
        }
        if events.iter().any(|e| e.kind == EventKind::PlayerHurt) {
            self.hud.sting = s.world.blame.map(|b| (b.name(), 2.2));
        }
        let reached = events
            .iter()
            .any(|e| e.kind == EventKind::Warden(Deed::Wake));
        let alpha = self.clock.alpha();
        s.scene.camera.shake_scale = self.settings.display.shake;
        s.scene.update(&s.world, &events, alpha, dt);
        self.hud.update(&s.world, dt);
        let frame = s.scene.draw(&s.world, alpha, aspect);
        let key = self.input.label(Action::Interact);
        self.hud.draw(&mut self.ui, &s.world, &key);
        // The bot's moves teach the player nothing.
        if self.bot.is_none() {
            let done = self.tutor.update(&s.world, &events, dt);
            if !done.is_empty() {
                self.progress.learned.extend(done);
                self.store.save_progress(&self.progress);
            }
            // Shrine and door prompts sit in the same place and matter more.
            let busy = s.world.shrine_in_reach().is_some()
                || s.world.door_in_reach()
                || s.world.mooring_in_reach();
            if !busy && s.world.outcome.is_none() {
                self.tutor.draw(&mut self.ui, &|a| self.input.cap(a));
            }
        }

        // Music tightens as the hazard closes and the summit nears.
        let w = &s.world;
        let near = (1.0 - (w.player.body.y - w.rising_y) / 24.0).clamp(0.0, 1.0);
        let high = w.player.body.y / w.stage.height;
        let fight = w.warden.as_ref().is_some_and(|k| k.is_awake());
        let (tension, mood) = match fight {
            true => (0.9, Mood::Fight),
            false => (0.15 + 0.45 * near + 0.35 * high, Mood::Climb),
        };
        self.audio.music(KEYS[w.stage.index], tension, mood);

        if let Some(o) = w.outcome {
            self.outcome_timer += dt;
            if self.outcome_timer > OUTCOME_DELAY || self.options.headless {
                self.finish(o);
            }
        }
        if reached {
            self.mark_checkpoint();
        }
        frame
    }

    /// On the chain, to a sister tower or back. The climb stands still.
    fn ride(&mut self, dt: f32, aspect: f32) -> FrameData {
        let Some(s) = &mut self.session else {
            return FrameData::default();
        };
        for b in s.scene.travel(&s.world, dt) {
            let (cue, gain) = match b {
                Beat::Leap => (Cue::Jump, 0.8),
                Beat::Grab => (Cue::ChainOn, 1.0),
                Beat::Haul => (Cue::Gears, 0.6),
                Beat::Link => (Cue::ChainOn, 0.22),
                Beat::Release => (Cue::ChainOff, 0.8),
                Beat::Land => (Cue::Land, 0.9),
            };
            self.audio.play(cue, gain, 0.0);
        }
        let frame = s.scene.draw(&s.world, 1.0, aspect);
        self.input.clear_presses();
        let (over, inbound) = match &s.scene.ride {
            Some(r) => (r.is_over(), r.inbound),
            None => (false, false),
        };
        if over && inbound {
            // Touchdown: the hunter is the player's again.
            s.scene.ride = None;
            s.world.player.facing = 1.0;
            s.world.player.squash = 0.8;
            self.clock.reset();
        } else if over {
            self.request(Pending::Load {
                stratum: self.current.0,
                seed: self.fresh_seed(),
                goal: Goal::Play(Venture::Sister),
            });
        }
        frame
    }

    /// The shrine overlay: the climb is frozen until a choice is made.
    fn commune(&mut self, dt: f32, aspect: f32) -> FrameData {
        let input = self.menu_input();
        let (Some(n), Some(s)) = (self.communing, &mut self.session) else {
            return FrameData::default();
        };
        let w = &mut s.world;
        let mut frame = s.scene.draw(w, self.clock.alpha(), aspect);
        frame.post.desaturate = 0.35 * self.menu.enter(0);
        let offers = w.offers(n);
        let hull = (w.hull, w.max_hull);
        let pick = shrine::draw(
            &mut self.ui,
            &mut self.menu,
            &input,
            &offers,
            &w.loadout,
            hull,
            dt,
        );
        match pick {
            Some(Pick::Take(o)) => {
                w.commune(n, Some(o));
                self.hud.toast(o.name(), o.describe());
            }
            Some(Pick::Repair) => w.commune(n, None),
            Some(Pick::Leave) | None => {}
        }
        if pick.is_some() {
            self.communing = None;
            self.clock.reset();
            self.input.clear_presses();
        }
        frame
    }

    fn finish(&mut self, outcome: Outcome) {
        if self.venture == Venture::Sister {
            self.sail_home(outcome == Outcome::Cleared);
            return;
        }
        let Some(s) = &self.session else { return };
        let w = &s.world;
        let index = w.stage.index;
        let resumable = self.venture == Venture::Climb
            && self.progress.run.as_ref().is_some_and(|r| r.at_warden);
        self.summary = Summary {
            stratum: w.stage.def.name.clone(),
            time: w.time,
            altitude: w.stage.altitude(w.best_y),
            slain: w.slain,
            relics: w
                .loadout
                .relics
                .iter()
                .map(|r| Offer::Relic(*r).name().into())
                .collect(),
            new_best: false,
            last_stratum: index + 1 == STAGE_COUNT,
            at_warden: resumable && outcome == Outcome::Died,
            felled: w.blame.map(|b| b.name()),
            whole: None,
            ghost: self.rival.as_ref().map(|g| g.time),
            again: match self.venture {
                Venture::Climb | Venture::Sister => None,
                Venture::Race => Some("Race It Again"),
                Venture::Daily(_) => Some("Climb Today's Again"),
            },
        };
        let time = w.time;
        let ascent = self.ascent();
        let mut all = self
            .progress
            .run
            .as_ref()
            .map_or(Tally::default(), |r| r.tally);
        all.hits += w.hits;
        all.slain += w.slain;
        let state = match outcome {
            Outcome::Died => {
                if self.venture == Venture::Climb
                    && let Some(run) = &mut self.progress.run
                {
                    all.deaths += 1;
                    run.tally = all;
                    self.store.save_progress(&self.progress);
                }
                GameState::Death
            }
            Outcome::Cleared => {
                if self.venture == Venture::Climb {
                    all.time += time;
                    let run = RunSave {
                        loadout: w.loadout.clone(),
                        // The gate patches two plates, and never sends you up
                        // in ruins.
                        hull: Some((w.hull + 2).max(3).min(w.max_hull)),
                        ascent,
                        tally: all,
                        ..RunSave::fresh(index + 1, self.current.1)
                    };
                    self.progress.run = (index + 1 < STAGE_COUNT).then_some(run);
                    if index + 1 == STAGE_COUNT {
                        self.summary.whole = Some((all, ascent));
                        self.progress.ascent = self.progress.ascent.max(ascent + 1);
                        self.epilogue = 0.0;
                    }
                }
                self.summary.new_best = self.record(index, time);
                self.store.save_progress(&self.progress);
                GameState::StratumClear
            }
        };
        if self.machine.go(state) {
            self.menu.open(0);
            self.outcome_timer = 0.0;
            self.input.clear_presses();
        }
    }

    /// Which ascent the climb just finished was, whether or not it goes on.
    fn summary_ascent(&self) -> u32 {
        match &self.summary.whole {
            Some((_, n)) => *n,
            None => self.ascent(),
        }
    }

    /// Note a finished climb, and keep its ghost if it was the best yet.
    fn record(&mut self, index: usize, time: f32) -> bool {
        let whole = self.tape.is_whole() && self.bot.is_none();
        if let Venture::Daily(_) = self.venture {
            let d = &mut self.progress.daily;
            let best = d.best.is_none_or(|b| time < b);
            if best {
                d.best = Some(time);
                if whole {
                    self.keep_ghost("daily");
                }
            }
            return best;
        }
        // Times are for the tower as it first stood.
        if self.venture == Venture::Climb && self.summary_ascent() > 0 {
            return false;
        }
        let best = self.progress.record_clear(index, time);
        if best {
            self.progress.best_seeds[index] = whole.then_some(self.current.1);
            if whole {
                self.keep_ghost(&index.to_string());
            }
        }
        best
    }

    fn dev_keys(&mut self) {
        use winit::keyboard::KeyCode as K;
        let (Some(key), Some(s)) = (self.input.last_key, &mut self.session) else {
            return;
        };
        const KEYS: [K; 7] = [K::F1, K::F2, K::F3, K::F4, K::F5, K::F6, K::F7];
        if let Some(i) = KEYS.iter().position(|k| *k == key) {
            let t = Tech::ALL[i];
            s.world.tech.toggle(t);
            let on = if s.world.tech.has(t) {
                "enabled"
            } else {
                "disabled"
            };
            self.hud.toast(t.name(), on);
        }
        match key {
            K::F8 => s.world.hull = s.world.max_hull,
            K::F9 => s.world.outcome = Some(Outcome::Cleared),
            _ => {}
        }
    }
}

/// Map a simulation event to sound, panned by where it happened.
fn sound(audio: &mut AudioEngine, w: &World, e: &Event) {
    let pan = (w.arc_to(e.theta) / 14.0).clamp(-0.8, 0.8);
    let (cue, gain) = match e.kind {
        EventKind::Move(m) => match m {
            MoveEvent::Jump | MoveEvent::WallJump(_) => (Cue::Jump, 0.8),
            MoveEvent::DoubleJump => (Cue::DoubleJump, 0.9),
            MoveEvent::Land(v) => (Cue::Land, (v / 26.0).clamp(0.12, 0.9)),
            MoveEvent::Dash => (Cue::Dash, 0.9),
            MoveEvent::GrappleAttach => (Cue::ChainOn, 0.9),
            MoveEvent::GrappleRelease => (Cue::ChainOff, 0.9),
            MoveEvent::SlamStart => (Cue::Slash, 0.7),
            MoveEvent::SlamLand => (Cue::Slam, 1.0),
            MoveEvent::Footstep => (Cue::Step, 0.7),
            MoveEvent::Thrown(_) => (Cue::Burst, 0.9),
            MoveEvent::ChainJump(_) => (Cue::ChainOff, 0.9),
            MoveEvent::Warp(_) => (Cue::Glass, 0.9),
            MoveEvent::PylonDash(_) => (Cue::Block, 0.9),
            MoveEvent::EnterCrypt => (Cue::Gears, 0.8),
            MoveEvent::LeaveCrypt => (Cue::Gears, 0.5),
        },
        EventKind::Awake => (Cue::Shatter, 0.6),
        EventKind::Grind => (Cue::Grind, 0.7),
        EventKind::Incoming => (Cue::Telegraph, 0.9),
        EventKind::Lightning => (Cue::Burst, 1.0),
        EventKind::Warden(d) => match d {
            Deed::Wake | Deed::Roar => (Cue::Roar, 1.0),
            Deed::Recoil(_) => (Cue::Block, 1.0),
            Deed::Vent(_) => (Cue::Burst, 0.9),
            Deed::Tell(_) => (Cue::Telegraph, 1.0),
            Deed::Impact(_) => (Cue::Slam, 0.9),
            Deed::BeamOn | Deed::Bolt(_) => (Cue::EnemyShoot, 1.0),
            Deed::Summon(_) => (Cue::Shatter, 0.6),
            Deed::Fallen => (Cue::Death, 1.0),
        },
        EventKind::Struck(s) => match s {
            Struck::Bell => (Cue::Bell, 1.0),
            Struck::Pylon => (Cue::Block, 0.9),
            Struck::Chain => (Cue::ChainOn, 0.6),
            Struck::Shattered => (Cue::Shatter, 1.0),
            Struck::PinHit => (Cue::Hit, 0.7),
            Struck::PinSheared => (Cue::Gears, 1.0),
        },
        EventKind::Crack => (Cue::Crack, 0.8),
        EventKind::Collapse => (Cue::Collapse, 0.7),
        EventKind::PlayerHurt => (Cue::Hurt, 1.0),
        EventKind::Swallowed => (Cue::Swallowed, 1.0),
        EventKind::PlayerDied => (Cue::Death, 1.0),
        EventKind::GateOpened => (Cue::Gate, 1.0),
        EventKind::Swing(_) => (Cue::Slash, 0.75),
        EventKind::Hit(d) => (Cue::Hit, (0.45 + d * 0.12).min(1.0)),
        EventKind::Kill(_) => (Cue::Kill, 1.0),
        EventKind::Shoot => (Cue::Shoot, 0.7),
        EventKind::EnemyShoot | EventKind::Beam => (Cue::EnemyShoot, 0.8),
        EventKind::Telegraph(_) => (Cue::Telegraph, 0.7),
        EventKind::Lunge => (Cue::Slash, 0.9),
        EventKind::Parry | EventKind::Blocked => (Cue::Block, 0.9),
        EventKind::Fizzle => (Cue::Crack, 0.3),
        EventKind::Shockwave(_) => (Cue::Slam, 1.0),
        EventKind::Healed | EventKind::ShrineTaken => (Cue::Shrine, 0.9),
        EventKind::Smoke => (Cue::Burst, 0.5),
        EventKind::Exposed => (Cue::Block, 0.7),
        EventKind::Chant => (Cue::Bell, 0.35),
        EventKind::Mended => (Cue::Shrine, 0.6),
        EventKind::Broken => (Cue::Glass, 0.7),
        EventKind::Judgement => (Cue::Slam, 0.6),
        EventKind::Summoned => (Cue::Roar, 0.4),
        EventKind::Snatched => (Cue::ChainOn, 0.6),
        EventKind::Beat(3) => (Cue::Bell, 0.4),
        EventKind::Beat(_) => (Cue::Step, 0.7),
        EventKind::Tick => (Cue::UiMove, 0.35),
    };
    audio.play(cue, gain, pan);
}

/// Jump straight to a screen, for screenshots and smoke tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shot {
    Title,
    Strata,
    Settings(usize),
    Loading,
    Play,
    Pause,
    Death,
    Clear,
    Shrine,
    /// On the first floor, beside the chain ferry.
    Mooring,
    /// On the chain, going out and coming in.
    Ride,
    Arrive,
    /// In the sister tower itself.
    Tower,
    /// The very top, and what comes after.
    Ending,
    Daily,
}

impl App {
    /// Drive real transitions until the requested screen is showing.
    pub fn goto(&mut self, shot: Shot, stratum: usize) {
        let run = |app: &mut App, n: u32| {
            for _ in 0..n {
                app.frame(1.0 / 60.0, 1280, 720);
            }
        };
        self.settle(GameState::MainMenu);
        if stratum > 0 {
            self.progress.unlocked = self.progress.unlocked.max(stratum);
        }
        match shot {
            Shot::Title => {}
            Shot::Strata => {
                for (i, t) in self
                    .progress
                    .best_times
                    .iter_mut()
                    .take(stratum)
                    .enumerate()
                {
                    *t = Some(94.3 + i as f32 * 31.7);
                }
                self.choose(Choice::OpenStrata);
            }
            Shot::Settings(tab) => {
                self.choose(Choice::Settings);
                self.settings_screen.show(tab);
            }
            Shot::Loading => {
                let seed = self.fresh_seed();
                self.machine.go(GameState::Loading);
                self.start_load(stratum, seed, Goal::Play(Venture::Climb));
                self.shown_progress = 0.62;
            }
            Shot::Daily => {
                self.choose(Choice::Daily);
                self.settle(GameState::Playing);
            }
            Shot::Play
            | Shot::Pause
            | Shot::Death
            | Shot::Clear
            | Shot::Shrine
            | Shot::Mooring
            | Shot::Ride
            | Shot::Arrive
            | Shot::Ending
            | Shot::Tower => {
                let stratum = if shot == Shot::Ending {
                    STAGE_COUNT - 1
                } else {
                    stratum
                };
                let seed = self.fresh_seed();
                self.begin_climb(RunSave::fresh(stratum, seed));
                self.settle(GameState::Playing);
                match shot {
                    Shot::Mooring | Shot::Ride | Shot::Arrive | Shot::Tower => {
                        if let Some(s) = &mut self.session
                            && let Some(m) = s.world.stage.mooring
                        {
                            s.world.player.place(m.theta, m.y);
                            s.world.enemies.clear();
                        }
                        run(self, 60);
                        if shot != Shot::Mooring
                            && let Some(s) = &mut self.session
                        {
                            s.set_sail();
                        }
                        if matches!(shot, Shot::Arrive | Shot::Tower) {
                            self.settle(GameState::Loading);
                            self.settle(GameState::Playing);
                        }
                        if shot == Shot::Tower {
                            run(self, 150);
                        }
                    }
                    Shot::Shrine => {
                        if let Some(s) = &mut self.session {
                            let at = s.world.stage.shrines[0];
                            s.world.player.place(at.theta, at.y);
                            s.world.hull = 3;
                        }
                        run(self, 90);
                        self.communing = Some(0);
                        self.menu.open(0);
                    }
                    Shot::Pause => {
                        run(self, 60);
                        self.pause();
                    }
                    Shot::Ending => {
                        if let Some(s) = &mut self.session {
                            s.world.start_at_warden();
                            s.world.enemies.clear();
                            s.world.warden = None;
                            s.world.outcome = Some(Outcome::Cleared);
                        }
                        self.settle(GameState::StratumClear);
                    }
                    Shot::Death | Shot::Clear => {
                        run(self, 120);
                        if let Some(s) = &mut self.session {
                            if shot == Shot::Death {
                                s.world.hurt(99, 0.0, 6.0);
                            } else {
                                s.world.outcome = Some(Outcome::Cleared);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// Run frames until `want` is showing. Loading happens on another thread
    /// in real time, so give it some.
    fn settle(&mut self, want: GameState) {
        for _ in 0..20_000 {
            if self.state() == want {
                return;
            }
            self.frame(1.0 / 60.0, 1280, 720);
            if !self.options.headless {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        log::error!("gave up waiting for {want:?} in {:?}", self.state());
    }

    /// Freeze the loading screen as if work were still in progress.
    pub fn loading_still(&mut self, width: u32, height: u32) -> FrameData {
        self.ui.begin(width, height);
        loading::draw(&mut self.ui, self.info.as_ref(), 0.62, 3.0);
        FrameData {
            post: crate::engine::frame::PostParams {
                fade: 1.0,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// Clear the tower and put chosen enemies near the player, to practise on.
    pub fn send_for(&mut self, kinds: &[EnemyKind]) {
        let Some(s) = &mut self.session else { return };
        let w = &mut s.world;
        let b = w.player.body;
        let r = w.stage.profile.radius_at(b.y) + 1.25;
        w.enemies.clear();
        for (i, kind) in kinds.iter().enumerate() {
            let (away, up) = match kind {
                EnemyKind::Archer => (std::f32::consts::FRAC_PI_2 * r, 0.0),
                EnemyKind::Binder | EnemyKind::Turret => (7.0, 1.6),
                EnemyKind::Imp | EnemyKind::Gargoyle => (6.0, 3.0),
                EnemyKind::FalseEmber => (5.0, 0.8),
                _ => (6.5, 0.0),
            };
            let spawn = EnemySpawn {
                kind: *kind,
                theta: b.theta + (away + 1.6 * i as f32) / r,
                y: b.y + up,
                asleep: (*kind == EnemyKind::FalseEmber).then_some(LURE),
            };
            let (course, profile) = (&w.stage.course, &w.stage.profile);
            let e = Enemy::spawn(&spawn, w.stage.tier, course, profile);
            w.enemies.push(e);
        }
    }

    /// Place the player on the first critical-path ledge at or above `y`.
    pub fn teleport(&mut self, y: f32) {
        let Some(s) = &mut self.session else { return };
        let w = &mut s.world;
        let spot = w
            .route
            .iter()
            .map(|r| w.stage.course.platforms[r[0] as usize].home)
            .find(|b| b.y_max >= y);
        if let Some(b) = spot {
            w.player.place(b.theta, b.y_max);
            w.player.refill(&w.tech);
            w.best_y = b.y_max;
            s.scene
                .camera
                .snap_to(&crate::engine::camera::CameraTarget {
                    theta: b.theta,
                    y: b.y_max,
                    vx: 0.0,
                    vy: 0.0,
                    grounded: true,
                    radius: w.stage.profile.radius_at(b.y_max),
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::event::ElementState::{Pressed, Released};
    use winit::keyboard::KeyCode;

    struct Rig(App);

    impl Rig {
        fn new() -> Self {
            Self::with(Options {
                headless: true,
                seed: Some(0),
                ..Default::default()
            })
        }

        fn with(o: Options) -> Self {
            let mut r = Rig(App::new(o));
            r.until(GameState::MainMenu);
            r
        }

        fn frames(&mut self, n: u32) {
            for _ in 0..n {
                self.0.frame(1.0 / 60.0, 1280, 720);
            }
        }

        fn until(&mut self, s: GameState) {
            for _ in 0..200 {
                if self.0.state() == s {
                    // Let the screen finish opening before pressing anything.
                    self.frames(20);
                    return;
                }
                self.frames(1);
            }
            panic!("stuck in {:?}, wanted {s:?}", self.0.state());
        }

        fn tap(&mut self, k: KeyCode) {
            self.0.input.key(k, Pressed, false);
            self.frames(1);
            self.0.input.key(k, Released, false);
            self.frames(12);
        }
    }

    #[test]
    fn keyboard_only_tour_of_every_screen() {
        let mut r = Rig::new();
        // Title -> Settings -> back.
        for _ in 0..3 {
            r.tap(KeyCode::ArrowDown);
        }
        r.tap(KeyCode::Enter);
        assert_eq!(r.0.state(), GameState::Settings);
        r.tap(KeyCode::Escape);
        assert_eq!(r.0.state(), GameState::MainMenu);
        // Focus returns to Settings; go up to New Climb.
        r.tap(KeyCode::ArrowUp);
        r.tap(KeyCode::ArrowUp);
        r.tap(KeyCode::ArrowUp);
        r.tap(KeyCode::Enter);
        r.until(GameState::Playing);
        r.tap(KeyCode::Escape);
        assert_eq!(r.0.state(), GameState::Paused);
        r.tap(KeyCode::Escape);
        assert_eq!(r.0.state(), GameState::Playing, "escape resumes");
        // Pause -> Settings -> back lands in Paused, not the title.
        r.tap(KeyCode::Escape);
        r.tap(KeyCode::ArrowDown);
        r.tap(KeyCode::ArrowDown);
        r.tap(KeyCode::Enter);
        assert_eq!(r.0.state(), GameState::Settings);
        r.tap(KeyCode::Escape);
        assert_eq!(r.0.state(), GameState::Paused);
        // Return to title.
        r.tap(KeyCode::ArrowDown);
        r.tap(KeyCode::Enter);
        r.until(GameState::MainMenu);
        assert!(r.0.progress.run.is_some(), "the climb can be continued");
    }

    /// The whole loop on a Nintendo-layout pad: A (right) confirms, B (bottom)
    /// goes back in menus and jumps in play.
    #[test]
    fn nintendo_pad_plays_the_whole_loop() {
        use crate::engine::pad::{LayoutChoice, PadButton as B};
        let mut r = Rig::new();
        r.0.settings.controller.layout = LayoutChoice::Nintendo;
        r.0.input.pad.layout = LayoutChoice::Nintendo;
        fn tap(r: &mut Rig, b: B) {
            r.0.input.pad_button(b, true);
            r.frames(1);
            r.0.input.pad_button(b, false);
            r.frames(12);
        }
        // B must not start a climb from the title.
        tap(&mut r, B::South);
        assert_eq!(r.0.state(), GameState::MainMenu);
        tap(&mut r, B::East);
        r.until(GameState::Playing);
        r.0.input.pad_button(B::South, true);
        r.frames(6);
        assert!(r.0.world().unwrap().player.body.vy > 3.0, "B should jump");
        r.0.input.pad_button(B::South, false);
        r.frames(80);
        tap(&mut r, B::Start);
        assert_eq!(r.0.state(), GameState::Paused);
        tap(&mut r, B::South);
        assert_eq!(r.0.state(), GameState::Playing, "B backs out of pause");
        let grounded = r.0.world().unwrap().player.ground.is_some();
        assert!(grounded, "backing out must not also jump");
        // Unplugging mid-climb pauses.
        r.0.input.lost = true;
        r.frames(1);
        assert_eq!(r.0.state(), GameState::Paused);
    }

    #[test]
    fn lessons_are_remembered_between_climbs() {
        use crate::ui::lessons::Lesson;
        let mut r = Rig::new();
        r.0.goto(Shot::Play, 1);
        r.frames(90);
        assert_eq!(r.0.tutor.current(), Some(Lesson::DoubleJump));
        for _ in 0..2 {
            r.0.input.key(KeyCode::Space, Pressed, false);
            r.frames(14);
            r.0.input.key(KeyCode::Space, Released, false);
            r.frames(2);
        }
        assert!(r.0.progress.learned.contains(&Lesson::DoubleJump));
        r.0.pause();
        r.0.choose(Choice::Restart);
        r.frames(3);
        r.until(GameState::Playing);
        r.frames(90);
        assert_eq!(r.0.tutor.current(), Some(Lesson::HeavySlam));
    }

    #[test]
    fn pausing_freezes_the_simulation() {
        let mut r = Rig::new();
        r.0.goto(Shot::Play, 0);
        r.frames(30);
        let before = r.0.world().unwrap().time;
        r.0.pause();
        r.frames(60);
        assert_eq!(r.0.world().unwrap().time, before);
        r.tap(KeyCode::Escape);
        r.frames(10);
        assert!(r.0.world().unwrap().time > before);
    }

    #[test]
    fn menu_confirm_does_not_leak_into_a_jump() {
        let mut r = Rig::new();
        r.0.goto(Shot::Play, 0);
        r.frames(30);
        r.0.pause();
        r.frames(20);
        // Space confirms "Resume" and is also the jump key.
        r.0.input.key(KeyCode::Space, Pressed, false);
        r.frames(1);
        assert_eq!(r.0.state(), GameState::Playing);
        r.frames(6);
        assert!(
            r.0.world().unwrap().player.ground.is_some(),
            "jumped on resume"
        );
    }

    #[test]
    fn dying_offers_a_retry_of_the_same_stratum() {
        let mut r = Rig::new();
        r.0.goto(Shot::Death, 2);
        r.until(GameState::Death);
        r.tap(KeyCode::Enter);
        r.until(GameState::Playing);
        assert_eq!(r.0.world().unwrap().stage.index, 2);
        assert_eq!(r.0.world().unwrap().hull, crate::game::world::BASE_HULL);
    }

    #[test]
    fn clearing_every_stratum_chains_to_the_ascension() {
        let mut r = Rig::new();
        r.0.goto(Shot::Play, 0);
        for i in 0..STAGE_COUNT {
            r.until(GameState::Playing);
            let w = r.0.world().unwrap();
            assert_eq!(w.stage.index, i);
            for t in stage::stage_def(i).unlocks {
                assert!(w.tech.has(t), "{t:?} should be unlocked on stratum {i}");
            }
            r.0.session.as_mut().unwrap().world.outcome = Some(Outcome::Cleared);
            r.until(GameState::StratumClear);
            assert!(r.0.progress.best_times[i].is_some());
            if i + 1 < STAGE_COUNT {
                assert_eq!(r.0.progress.run.as_ref().unwrap().stratum, i + 1);
                r.tap(KeyCode::Enter);
            }
        }
        assert!(r.0.progress.ascended && r.0.progress.run.is_none());
        assert!(r.0.summary.last_stratum);
    }

    #[test]
    fn autoplay_climbs_through_the_app() {
        let mut r = Rig::with(Options {
            headless: true,
            autoplay: true,
            seed: Some(0),
            ..Default::default()
        });
        r.0.goto(Shot::Play, 0);
        for _ in 0..60 * 200 {
            r.frames(1);
            if r.0.state() != GameState::Playing {
                break;
            }
        }
        assert_eq!(r.0.state(), GameState::StratumClear);
    }

    impl Rig {
        fn world_mut(&mut self) -> &mut World {
            &mut self.0.session.as_mut().unwrap().world
        }

        fn riding(&self) -> bool {
            self.0.session.as_ref().unwrap().scene.ride.is_some()
        }

        /// Pretend to climb for `secs`, then take the gate.
        fn finish_climb(&mut self, secs: f32) {
            for i in 0..(secs * 15.0) as u32 {
                let t = i as f32 / 15.0;
                let m = crate::game::ghost::Moment {
                    theta: 1.0,
                    y: t * 2.0,
                    facing: 1.0,
                    airborne: false,
                    running: true,
                };
                self.0.tape.record(t, &m);
            }
            let w = self.world_mut();
            w.time = secs;
            w.outcome = Some(Outcome::Cleared);
            self.until(GameState::StratumClear);
        }
    }

    #[test]
    fn a_best_time_leaves_a_ghost_to_race() {
        let mut r = Rig::new();
        r.0.goto(Shot::Play, 0);
        r.finish_climb(40.0);
        assert!(r.0.summary.new_best);
        let seed = r.0.progress.best_seeds[0].expect("kept its layout");
        let carried = r.0.progress.run.clone();
        r.0.choose(Choice::Title);
        r.until(GameState::MainMenu);
        r.0.choose(Choice::Race(0));
        r.until(GameState::Playing);
        assert_eq!((r.0.venture, r.0.current), (Venture::Race, (0, seed)));
        assert!(r.0.rival.is_some());
        r.frames(20);
        assert!(r.0.session.as_ref().unwrap().scene.rival.is_some());
        // Losing leaves the ghost alone; the climb itself is never touched.
        r.finish_climb(50.0);
        assert!(!r.0.summary.new_best);
        assert_eq!(
            r.0.ghost("0").unwrap().time,
            r.0.rival.as_ref().unwrap().time
        );
        assert_eq!(r.0.progress.run, carried);
    }

    #[test]
    fn the_daily_tower_is_shared_scored_and_leaves_the_climb_alone() {
        let on = |day: u32| {
            Rig::with(Options {
                headless: true,
                day: Some(day),
                ..Default::default()
            })
        };
        let mut r = on(20_811);
        r.0.choose(Choice::Daily);
        r.until(GameState::Playing);
        let d = Daily::on(20_811);
        assert_eq!(r.0.current, (d.stratum, d.seed));
        assert_eq!(
            r.world_mut().loadout,
            d.loadout(&stage::tech_through(d.stratum))
        );
        assert!(r.0.progress.run.is_none());
        r.finish_climb(33.0);
        let score = r.0.progress.daily.clone();
        assert_eq!(
            (score.day, score.best, score.tries),
            (20_811, Some(33.0), 1)
        );
        r.0.choose(Choice::Restart);
        r.frames(3);
        r.until(GameState::Playing);
        assert!(r.0.rival.is_some() && r.0.progress.daily.tries == 2);
        assert_ne!(Daily::on(20_812).seed, d.seed);
    }

    #[test]
    fn falling_to_a_warden_means_facing_it_again_not_climbing_again() {
        let mut r = Rig::new();
        r.0.goto(Shot::Play, 1);
        r.world_mut().time = 61.0;
        r.world_mut().start_at_warden();
        r.frames(20);
        let run = r.0.progress.run.clone().unwrap();
        assert!(run.at_warden && (run.clock - 61.0).abs() < 0.5, "{run:?}");
        r.world_mut().hurt(99, 0.0, 0.0);
        r.until(GameState::Death);
        assert!(r.0.summary.at_warden);
        r.tap(KeyCode::Enter);
        r.until(GameState::Playing);
        let (h, w) = (stage::stage_def(1).height(), r.world_mut());
        assert!((w.player.body.y - h).abs() < 0.1, "at {}", w.player.body.y);
        assert!(w.time > 60.0 && w.hull >= 3);
        // Or start over from the bottom, by choice.
        r.world_mut().hurt(99, 0.0, 0.0);
        r.until(GameState::Death);
        r.0.choose(Choice::FromFoot);
        r.frames(3);
        r.until(GameState::Playing);
        assert!(r.world_mut().player.body.y < 1.0);
    }

    #[test]
    fn the_top_leads_to_an_ending_and_a_harder_climb() {
        let mut r = Rig::new();
        let last = STAGE_COUNT - 1;
        let mut run = RunSave::fresh(last, 5);
        run.tally = Tally {
            time: 600.0,
            hits: 7,
            slain: 40,
            deaths: 0,
        };
        r.0.begin_climb(run);
        r.until(GameState::Playing);
        let first = r.world_mut().stage.def.warden.as_ref().unwrap().hp;
        // One fall on the way counts, and does not lose what came before.
        r.world_mut().hurt(99, 0.0, 0.0);
        r.until(GameState::Death);
        r.tap(KeyCode::Enter);
        r.until(GameState::Playing);
        r.world_mut().hits = 2;
        r.finish_climb(60.0);
        let (all, n) = r.0.summary.whole.expect("the end of the whole climb");
        assert_eq!((all.time, all.hits, all.deaths, n), (660.0, 10, 1, 0));
        assert!(r.0.summary.new_best && r.0.progress.ascent == 1);
        // Hurried through the lines, then on to the next ascent.
        r.frames(90);
        r.tap(KeyCode::Enter);
        assert_eq!(r.0.state(), GameState::StratumClear);
        r.frames(60);
        r.tap(KeyCode::Enter);
        r.frames(3);
        r.until(GameState::Playing);
        let run = r.0.progress.run.clone().unwrap();
        assert_eq!((run.stratum, run.ascent), (0, 1));
        assert_eq!(run.tally, Tally::default());
        assert!(r.world_mut().stage.tier > 0);
        // It stays harder all the way up, and sets no times against the first.
        let best = r.0.progress.best_times.clone();
        r.finish_climb(1.0);
        assert!(!r.0.summary.new_best);
        assert_eq!(r.0.progress.best_times, best);
        let mut run = r.0.progress.run.clone().unwrap();
        assert_eq!((run.stratum, run.ascent, run.tally.time), (1, 1, 1.0));
        run.stratum = last;
        r.0.begin_climb(run);
        r.frames(3);
        r.until(GameState::Playing);
        assert!(r.world_mut().stage.def.warden.as_ref().unwrap().hp > first * 1.2);
        r.finish_climb(1.0);
        assert_eq!(r.0.progress.ascent, 2);
        // A new climb is the first ascent again.
        r.0.choose(Choice::NewClimb);
        r.frames(3);
        r.until(GameState::Playing);
        assert_eq!(r.0.ascent(), 0);
    }

    #[test]
    fn a_sister_tower_is_a_detour_and_not_a_new_climb() {
        use crate::game::loadout::Relic;
        for won in [true, false] {
            let mut r = Rig::new();
            r.0.goto(Shot::Mooring, 2);
            assert!(r.world_mut().mooring_in_reach());
            let (at, time) = (r.world_mut().player.body, r.world_mut().time);
            r.tap(KeyCode::KeyE);
            assert!(r.riding());
            r.until(GameState::Loading);
            r.until(GameState::Playing);
            assert_eq!(r.0.venture, Venture::Sister);
            // Nothing happens to the hunter until they are down.
            let start = r.world_mut().player.body;
            while r.riding() {
                assert_eq!(r.world_mut().time, 0.0);
                r.frames(1);
            }
            assert_eq!(r.world_mut().player.body.y, start.y);
            r.frames(3);
            assert!(r.world_mut().player.ground.is_some());
            let name = stage::tower_def(2).name;
            assert_eq!(r.world_mut().stage.def.name, name);
            r.world_mut()
                .loadout
                .take(Offer::Relic(Relic::MillstoneKey));
            r.world_mut().outcome = Some(if won { Outcome::Cleared } else { Outcome::Died });
            r.frames(4);
            r.until(GameState::Playing);
            while r.riding() {
                r.frames(1);
            }
            let v = r.0.venture;
            let w = r.world_mut();
            assert_eq!((v, w.stage.index), (Venture::Climb, 2));
            assert_eq!(w.stage.def.name, stage::stage_def(2).name);
            assert!((w.player.body.y - at.y).abs() < 0.1, "put back elsewhere");
            assert!(w.time - time < 1.5, "the clock ran on");
            assert_eq!(w.loadout.has(Relic::MillstoneKey), won);
            assert_eq!(w.hull == 1, !won);
            assert!(!w.mooring_in_reach(), "one trip each climb");
        }
    }

    #[test]
    fn dev_keys_toggle_tech() {
        let mut r = Rig::with(Options {
            headless: true,
            dev: true,
            seed: Some(0),
            ..Default::default()
        });
        r.0.goto(Shot::Play, 0);
        assert!(!r.0.world().unwrap().tech.has(Tech::DoubleJump));
        r.tap(KeyCode::F1);
        assert!(r.0.world().unwrap().tech.has(Tech::DoubleJump));
        r.tap(KeyCode::F1);
        assert!(!r.0.world().unwrap().tech.has(Tech::DoubleJump));
    }
}
