//! Audio: recorded effects and a score played live by recorded instruments,
//! mixed here into one stone hall.
//!
//! The device callback owns the mixer. The game talks to it through a channel
//! and three atomics, so neither side ever waits on the other. Recordings are
//! decoded on a thread of their own, and there is silence until they are ready.
//! If there is no audio device the game simply runs silent.

mod bank;
mod hall;
mod score;

pub use score::Mood;

use crate::math::rng::Rng;
use bank::Bank;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use hall::Hall;
use score::Score;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum Cue {
    Jump,
    DoubleJump,
    Land,
    Step,
    Dash,
    ChainOn,
    ChainOff,
    Slam,
    Crack,
    Collapse,
    Hurt,
    Death,
    Slash,
    Hit,
    Kill,
    Shoot,
    EnemyShoot,
    Telegraph,
    Block,
    Shrine,
    Gate,
    Swallowed,
    /// A cracked bronze bell.
    Bell,
    /// A boiler hatch or counterweight letting go.
    Burst,
    /// Stained glass turning to light.
    Glass,
    /// Masonry coming down.
    Shatter,
    /// Heavy doors and drawbridges.
    Gears,
    /// The whole tower turning on its axis.
    Grind,
    /// A Warden, waking or wounded.
    Roar,
    UiMove,
    UiConfirm,
    UiBack,
}

/// Every cue, and what its recordings are called.
const CUES: [(Cue, &str); 32] = [
    (Cue::Jump, "jump"),
    (Cue::DoubleJump, "double_jump"),
    (Cue::Land, "land"),
    (Cue::Step, "step"),
    (Cue::Dash, "dash"),
    (Cue::ChainOn, "chain_on"),
    (Cue::ChainOff, "chain_off"),
    (Cue::Slam, "slam"),
    (Cue::Crack, "crack"),
    (Cue::Collapse, "collapse"),
    (Cue::Hurt, "hurt"),
    (Cue::Death, "death"),
    (Cue::Slash, "slash"),
    (Cue::Hit, "hit"),
    (Cue::Kill, "kill"),
    (Cue::Shoot, "shoot"),
    (Cue::EnemyShoot, "enemy_shoot"),
    (Cue::Telegraph, "telegraph"),
    (Cue::Block, "block"),
    (Cue::Shrine, "shrine"),
    (Cue::Gate, "gate"),
    (Cue::Swallowed, "swallowed"),
    (Cue::Bell, "bell"),
    (Cue::Burst, "burst"),
    (Cue::Glass, "glass"),
    (Cue::Shatter, "shatter"),
    (Cue::Gears, "gears"),
    (Cue::Grind, "grind"),
    (Cue::Roar, "roar"),
    (Cue::UiMove, "ui_move"),
    (Cue::UiConfirm, "ui_confirm"),
    (Cue::UiBack, "ui_back"),
];

impl Cue {
    /// How far each playing may stray in pitch. Anything with a note in it
    /// stays in tune.
    fn stray(self) -> f64 {
        match self {
            Cue::Shrine | Cue::Gate | Cue::Bell | Cue::UiConfirm | Cue::UiBack => 0.0,
            _ => 0.045,
        }
    }

    /// How much of it goes out into the hall.
    fn send(self) -> f32 {
        match self {
            Cue::UiMove | Cue::UiConfirm | Cue::UiBack => 0.0,
            Cue::Bell | Cue::Roar | Cue::Shatter | Cue::Death | Cue::Gate => 0.55,
            Cue::Step | Cue::Jump => 0.45,
            _ => 0.32,
        }
    }

    /// Seconds before it may be heard again. Two at once are only louder, and
    /// the tower's grinding is one long sound made of overlapping pieces.
    fn gap(self) -> f32 {
        match self {
            Cue::Grind => 0.70,
            _ => 0.03,
        }
    }
}

enum Msg {
    Ready(Box<Bank>),
    Play { cue: Cue, gain: f32, pan: f32 },
    Music { key: i32, tension: f32, mood: Mood },
}

#[derive(Default)]
struct Volumes {
    master: AtomicU32,
    sfx: AtomicU32,
    music: AtomicU32,
}

struct Voice {
    cue: Cue,
    take: usize,
    pos: f64,
    step: f64,
    left: f32,
    right: f32,
}

struct Mixer {
    rate: f32,
    bank: Option<Box<Bank>>,
    voices: Vec<Voice>,
    /// For each cue, the take last heard and how long it must keep quiet.
    last: [(usize, f32); CUES.len()],
    rng: Rng,
    rx: Receiver<Msg>,
    vol: Arc<Volumes>,
    /// Smoothed master, sfx, music.
    gain: [f32; 3],
    score: Score,
    hall: Hall,
}

const MAX_VOICES: usize = 40;
/// Brings the players down to sit under the effects.
const SCORE: f32 = 1.15;

/// Leaves everything below the knee untouched and rounds off the rest.
fn limit(x: f32) -> f32 {
    const KNEE: f32 = 0.7;
    let over = x.abs() - KNEE;
    if over <= 0.0 {
        x
    } else {
        x.signum() * (KNEE + (1.0 - KNEE) * (over / (1.0 - KNEE)).tanh())
    }
}

impl Mixer {
    fn new(rate: f32, rx: Receiver<Msg>, vol: Arc<Volumes>) -> Self {
        Self {
            rate,
            bank: None,
            voices: Vec::with_capacity(MAX_VOICES),
            last: [(0, 0.0); CUES.len()],
            rng: Rng::new(1),
            rx,
            vol,
            gain: [0.0; 3],
            score: Score::new(rate),
            hall: Hall::new(rate),
        }
    }

    fn drain(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Ready(bank) => self.bank = Some(bank),
                Msg::Play { cue, gain, pan } => self.start(cue, gain, pan),
                Msg::Music { key, tension, mood } => self.score.follow(key, tension, mood),
            }
        }
    }

    fn start(&mut self, cue: Cue, gain: f32, pan: f32) {
        let Some(bank) = &self.bank else {
            return;
        };
        let takes = bank.takes(cue);
        let (last, wait) = &mut self.last[cue as usize];
        if *wait > 0.0 || takes.is_empty() {
            return;
        }
        // Never the same take twice running.
        let take = match takes.len() {
            1 => 0,
            n => (*last + 1 + self.rng.below(n - 1)) % n,
        };
        (*last, *wait) = (take, cue.gap());
        if self.voices.len() >= MAX_VOICES {
            self.voices.swap_remove(0);
        }
        let p = pan.clamp(-1.0, 1.0) * 0.5 + 0.5;
        let stray = 1.0 + cue.stray() * self.rng.range(-1.0, 1.0) as f64;
        self.voices.push(Voice {
            cue,
            take,
            pos: 0.0,
            step: takes[take].rate / self.rate as f64 * stray,
            left: gain * (1.0 - p).sqrt() * 1.2,
            right: gain * p.sqrt() * 1.2,
        });
    }

    fn next(&mut self) -> (f32, f32) {
        for (g, v) in self
            .gain
            .iter_mut()
            .zip([&self.vol.master, &self.vol.sfx, &self.vol.music])
        {
            *g += (f32::from_bits(v.load(Ordering::Relaxed)) - *g) * 0.0008;
        }
        let Some(bank) = &self.bank else {
            return (0.0, 0.0);
        };
        let (mut l, mut r, mut out) = (0.0, 0.0, 0.0);
        self.voices.retain_mut(|v| {
            let s = &bank.takes(v.cue)[v.take];
            if v.pos >= s.len() as f64 {
                return false;
            }
            let x = s.at(v.pos);
            l += x * v.left;
            r += x * v.right;
            out += x * (v.left + v.right) * v.cue.send();
            v.pos += v.step;
            true
        });
        let [master, sfx, music] = self.gain;
        let music = music * SCORE;
        let m = self.score.next(bank);
        let wet = self.hall.answer(out * sfx + (m.0 + m.1) * music * 0.42);
        (
            limit((l * sfx + m.0 * music + wet.0) * master),
            limit((r * sfx + m.1 * music + wet.1) * master),
        )
    }

    fn fill<T: SizedSample + FromSample<f32>>(&mut self, data: &mut [T], channels: usize) {
        self.drain();
        let passed = (data.len() / channels) as f32 / self.rate;
        for (_, wait) in &mut self.last {
            *wait -= passed;
        }
        for frame in data.chunks_mut(channels) {
            let (l, r) = self.next();
            for (i, s) in frame.iter_mut().enumerate() {
                let v = match (channels, i) {
                    (1, _) => (l + r) * 0.5,
                    (_, 0) => l,
                    (_, 1) => r,
                    _ => 0.0,
                };
                *s = T::from_sample(v);
            }
        }
    }
}

pub struct AudioEngine {
    tx: Option<Sender<Msg>>,
    vol: Arc<Volumes>,
    _stream: Option<cpal::Stream>,
}

impl AudioEngine {
    /// A silent engine for headless runs.
    pub fn silent() -> Self {
        Self {
            tx: None,
            vol: Arc::default(),
            _stream: None,
        }
    }

    pub fn open() -> Self {
        let (tx, rx) = channel();
        let vol = Arc::<Volumes>::default();
        match Self::stream(rx, vol.clone()) {
            Ok(stream) => {
                let ready = tx.clone();
                std::thread::spawn(move || ready.send(Msg::Ready(Box::new(Bank::load()))));
                Self {
                    tx: Some(tx),
                    vol,
                    _stream: Some(stream),
                }
            }
            Err(e) => {
                log::warn!("running without audio: {e}");
                Self::silent()
            }
        }
    }

    fn stream(rx: Receiver<Msg>, vol: Arc<Volumes>) -> Result<cpal::Stream, String> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("no output device")?;
        let supported = device.default_output_config().map_err(|e| e.to_string())?;
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let mixer = Mixer::new(config.sample_rate as f32, rx, vol);
        let stream = match format {
            SampleFormat::F32 => build::<f32>(&device, config, mixer),
            SampleFormat::I16 => build::<i16>(&device, config, mixer),
            SampleFormat::I32 => build::<i32>(&device, config, mixer),
            SampleFormat::U16 => build::<u16>(&device, config, mixer),
            other => Err(format!("unsupported sample format {other}")),
        }?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(stream)
    }

    pub fn set_volumes(&self, master: f32, sfx: f32, music: f32) {
        // Perceptual taper: halving the slider roughly halves the loudness.
        for (a, v) in [
            (&self.vol.master, master),
            (&self.vol.sfx, sfx),
            (&self.vol.music, music),
        ] {
            a.store((v * v).to_bits(), Ordering::Relaxed);
        }
    }

    /// Play a cue. `pan` runs -1 (left) to 1 (right).
    pub fn play(&self, cue: Cue, gain: f32, pan: f32) {
        self.tell(Msg::Play { cue, gain, pan });
    }

    /// Set the score's key (a MIDI note), how tense it is, and what is going on.
    pub fn music(&self, key: i32, tension: f32, mood: Mood) {
        self.tell(Msg::Music { key, tension, mood });
    }

    fn tell(&self, m: Msg) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(m);
        }
    }
}

fn build<T: SizedSample + FromSample<f32> + Send + 'static>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut mixer: Mixer,
) -> Result<cpal::Stream, String> {
    let channels = config.channels as usize;
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| mixer.fill(data, channels),
            |e| log::warn!("audio stream: {e}"),
            None,
        )
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    fn mixer(volume: f32) -> (Sender<Msg>, Mixer) {
        let (tx, rx) = channel();
        let vol = Arc::<Volumes>::default();
        for a in [&vol.master, &vol.sfx, &vol.music] {
            a.store(volume.to_bits(), Ordering::Relaxed);
        }
        tx.send(Msg::Ready(Box::new(Bank::load()))).unwrap();
        (tx, Mixer::new(RATE, rx, vol))
    }

    fn play(cue: Cue) -> Msg {
        Msg::Play {
            cue,
            gain: 1.0,
            pan: 0.3,
        }
    }

    #[test]
    fn mixer_survives_a_barrage_without_clipping() {
        let (tx, mut m) = mixer(1.0);
        let mut buf = vec![0.0f32; 4800];
        let mut energy = 0.0;
        for k in 0..20 {
            for (cue, _) in CUES {
                tx.send(play(cue)).unwrap();
            }
            tx.send(Msg::Music {
                key: 33,
                tension: k as f32 / 20.0,
                mood: Mood::Fight,
            })
            .unwrap();
            m.fill(&mut buf, 2);
            assert!(m.voices.len() <= MAX_VOICES);
            assert!(buf.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
            energy += buf.iter().map(|v| v * v).sum::<f32>();
        }
        assert!(energy > 1.0);
    }

    #[test]
    fn zero_volume_is_silence() {
        let (tx, mut m) = mixer(0.0);
        tx.send(play(Cue::Slam)).unwrap();
        let mut buf = vec![1.0f32; 2000];
        m.fill(&mut buf, 2);
        assert!(buf.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn a_sound_never_repeats_itself_or_piles_up() {
        let (tx, mut m) = mixer(1.0);
        let mut buf = vec![0.0f32; 4800];
        let mut last = usize::MAX;
        for _ in 0..30 {
            // Five guards struck by one swing make one blow, not five.
            (0..5).for_each(|_| tx.send(play(Cue::Hit)).unwrap());
            m.voices.clear();
            m.fill(&mut buf, 2);
            assert_eq!(m.voices.len(), 1);
            assert_ne!(m.voices[0].take, last, "the same take twice running");
            last = m.voices[0].take;
        }
    }

    /// Writes the mix out to be listened to or measured: every effect in turn,
    /// then each mood of the score.
    #[test]
    #[ignore]
    fn listen() {
        let Ok(dir) = std::env::var("REVOLVE_LISTEN") else {
            return;
        };
        let write = |name: &str, m: &mut Mixer, secs: f32| {
            let mut buf = vec![0.0f32; (RATE * secs) as usize * 2];
            buf.chunks_mut(960).for_each(|b| m.fill(b, 2));
            let bytes: Vec<u8> = buf.iter().flat_map(|v| v.to_le_bytes()).collect();
            std::fs::write(format!("{dir}/{name}.f32"), bytes).unwrap();
        };
        let only = std::env::var("REVOLVE_ONLY").unwrap_or_default();
        let wanted = |name: &str| only.is_empty() || only.split(',').any(|o| o == name);
        if wanted("hall") {
            let mut hall = Hall::new(RATE);
            let click = (0..RATE as usize * 3).map(|i| hall.answer((i == 0) as u8 as f32).0);
            let bytes: Vec<u8> = click.flat_map(|v| v.to_le_bytes()).collect();
            std::fs::write(format!("{dir}/hall.f32"), bytes).unwrap();
        }
        for (cue, name) in CUES.into_iter().filter(|c| wanted(c.1)) {
            let (tx, mut m) = mixer(1.0);
            m.vol.music.store(0, Ordering::Relaxed);
            // Let the volume come up first.
            m.fill(&mut vec![0.0f32; 48_000], 2);
            tx.send(play(cue)).unwrap();
            write(name, &mut m, 5.0);
        }
        for (name, tension, mood) in [
            ("music_low", 0.2, Mood::Climb),
            ("music_mid", 0.55, Mood::Climb),
            ("music_high", 0.95, Mood::Climb),
            ("music_fight", 0.9, Mood::Fight),
            ("music_dawn", 0.3, Mood::Dawn),
        ]
        .into_iter()
        .filter(|w| wanted(w.0))
        {
            let (tx, mut m) = mixer(1.0);
            let key = 33;
            tx.send(Msg::Music { key, tension, mood }).unwrap();
            write(name, &mut m, 110.0);
        }
    }
}
