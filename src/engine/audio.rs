//! Audio: every sound is synthesised at start-up and mixed here, so the game
//! ships without a single audio file.
//!
//! The device callback owns the mixer. The game talks to it through a channel
//! and three atomics, so neither side ever waits on the other. If there is no
//! audio device the game simply runs silent.

use crate::math::rng::Rng;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use std::f32::consts::TAU;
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

pub const CUES: [Cue; 32] = [
    Cue::Jump,
    Cue::DoubleJump,
    Cue::Land,
    Cue::Step,
    Cue::Dash,
    Cue::ChainOn,
    Cue::ChainOff,
    Cue::Slam,
    Cue::Crack,
    Cue::Collapse,
    Cue::Hurt,
    Cue::Death,
    Cue::Slash,
    Cue::Hit,
    Cue::Kill,
    Cue::Shoot,
    Cue::EnemyShoot,
    Cue::Telegraph,
    Cue::Block,
    Cue::Shrine,
    Cue::Gate,
    Cue::Swallowed,
    Cue::Bell,
    Cue::Burst,
    Cue::Glass,
    Cue::Shatter,
    Cue::Gears,
    Cue::Grind,
    Cue::Roar,
    Cue::UiMove,
    Cue::UiConfirm,
    Cue::UiBack,
];

/// One layer of a synthesised sound.
#[derive(Clone, Copy)]
struct Layer {
    wave: Wave,
    /// Start and end frequency (Hz), swept exponentially.
    from: f32,
    to: f32,
    gain: f32,
    attack: f32,
    /// Exponential decay time constant in seconds.
    decay: f32,
    delay: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Wave {
    Sine,
    Tri,
    Saw,
    /// Band-limited noise whose colour follows the frequency sweep.
    Noise,
    /// Inharmonic partials: struck iron.
    Metal,
}

const fn layer(wave: Wave, from: f32, to: f32, gain: f32, decay: f32) -> Layer {
    Layer {
        wave,
        from,
        to,
        gain,
        attack: 0.002,
        decay,
        delay: 0.0,
    }
}

const fn later(mut l: Layer, delay: f32) -> Layer {
    l.delay = delay;
    l
}

const fn soft(mut l: Layer, attack: f32) -> Layer {
    l.attack = attack;
    l
}

fn recipe(cue: Cue) -> Vec<Layer> {
    use Wave::*;
    match cue {
        Cue::Jump => vec![
            layer(Noise, 900.0, 2400.0, 0.22, 0.05),
            layer(Tri, 170.0, 330.0, 0.30, 0.07),
        ],
        Cue::DoubleJump => vec![
            layer(Noise, 1500.0, 5200.0, 0.26, 0.08),
            layer(Sine, 380.0, 820.0, 0.28, 0.10),
        ],
        Cue::Land => vec![
            layer(Sine, 130.0, 55.0, 0.55, 0.06),
            layer(Noise, 1100.0, 260.0, 0.26, 0.05),
        ],
        Cue::Step => vec![
            layer(Metal, 420.0, 380.0, 0.05, 0.03),
            layer(Noise, 700.0, 300.0, 0.10, 0.025),
        ],
        Cue::Dash => vec![
            soft(layer(Noise, 700.0, 6500.0, 0.42, 0.10), 0.012),
            layer(Saw, 240.0, 70.0, 0.16, 0.10),
        ],
        Cue::ChainOn => vec![
            layer(Metal, 1250.0, 1180.0, 0.34, 0.14),
            layer(Noise, 5200.0, 1800.0, 0.20, 0.05),
        ],
        Cue::ChainOff => vec![
            layer(Metal, 900.0, 1300.0, 0.18, 0.07),
            layer(Noise, 1200.0, 4200.0, 0.18, 0.09),
        ],
        Cue::Slam => vec![
            layer(Sine, 115.0, 30.0, 0.95, 0.22),
            layer(Noise, 2600.0, 160.0, 0.50, 0.16),
            layer(Metal, 210.0, 190.0, 0.30, 0.28),
        ],
        Cue::Crack => vec![
            layer(Noise, 3600.0, 900.0, 0.30, 0.03),
            later(layer(Noise, 2600.0, 700.0, 0.24, 0.04), 0.07),
        ],
        Cue::Collapse => vec![
            layer(Noise, 900.0, 120.0, 0.50, 0.20),
            layer(Sine, 85.0, 38.0, 0.45, 0.18),
        ],
        Cue::Hurt => vec![
            layer(Saw, 210.0, 60.0, 0.38, 0.13),
            layer(Metal, 340.0, 300.0, 0.38, 0.22),
            layer(Noise, 3000.0, 500.0, 0.34, 0.08),
        ],
        Cue::Death => vec![
            layer(Sine, 150.0, 28.0, 0.85, 0.65),
            layer(Metal, 155.0, 145.0, 0.45, 0.90),
            layer(Noise, 1800.0, 90.0, 0.42, 0.50),
        ],
        Cue::Slash => vec![
            soft(layer(Noise, 5200.0, 1300.0, 0.34, 0.06), 0.010),
            layer(Metal, 2300.0, 1900.0, 0.07, 0.09),
        ],
        Cue::Hit => vec![
            layer(Metal, 720.0, 640.0, 0.42, 0.11),
            layer(Noise, 4200.0, 900.0, 0.36, 0.04),
            layer(Sine, 180.0, 70.0, 0.45, 0.06),
        ],
        Cue::Kill => vec![
            layer(Metal, 330.0, 240.0, 0.45, 0.30),
            layer(Noise, 2600.0, 200.0, 0.46, 0.20),
            layer(Sine, 140.0, 36.0, 0.65, 0.20),
        ],
        Cue::Shoot => vec![
            layer(Saw, 900.0, 160.0, 0.24, 0.07),
            layer(Noise, 5200.0, 900.0, 0.26, 0.05),
        ],
        Cue::EnemyShoot => vec![
            layer(Tri, 620.0, 190.0, 0.32, 0.12),
            layer(Noise, 1800.0, 500.0, 0.18, 0.07),
        ],
        Cue::Telegraph => vec![
            soft(layer(Sine, 520.0, 1250.0, 0.20, 0.24), 0.05),
            soft(layer(Metal, 700.0, 1400.0, 0.08, 0.20), 0.04),
        ],
        Cue::Block => vec![
            layer(Metal, 1500.0, 1450.0, 0.40, 0.12),
            layer(Noise, 6000.0, 3000.0, 0.16, 0.03),
        ],
        Cue::Shrine => vec![
            soft(layer(Sine, 220.0, 220.0, 0.24, 0.90), 0.05),
            later(soft(layer(Sine, 329.6, 329.6, 0.20, 0.80), 0.04), 0.12),
            later(soft(layer(Metal, 440.0, 440.0, 0.10, 1.00), 0.02), 0.24),
        ],
        Cue::Gate => vec![
            soft(layer(Sine, 110.0, 165.0, 0.40, 0.90), 0.10),
            later(layer(Metal, 220.0, 220.0, 0.30, 1.20), 0.10),
            later(soft(layer(Sine, 440.0, 660.0, 0.16, 0.80), 0.10), 0.25),
        ],
        Cue::Swallowed => vec![
            layer(Noise, 600.0, 2600.0, 0.40, 0.30),
            layer(Sine, 70.0, 190.0, 0.42, 0.25),
        ],
        Cue::Bell => vec![
            layer(Metal, 196.0, 195.0, 0.50, 1.60),
            layer(Sine, 98.0, 97.5, 0.42, 1.90),
            later(soft(layer(Sine, 294.0, 293.0, 0.14, 1.20), 0.02), 0.02),
            layer(Noise, 3400.0, 900.0, 0.18, 0.03),
        ],
        Cue::Burst => vec![
            layer(Noise, 5200.0, 700.0, 0.55, 0.22),
            layer(Sine, 160.0, 48.0, 0.60, 0.14),
            layer(Metal, 480.0, 420.0, 0.22, 0.20),
        ],
        Cue::Glass => vec![
            soft(layer(Sine, 660.0, 1980.0, 0.22, 0.30), 0.02),
            later(layer(Metal, 2100.0, 2600.0, 0.14, 0.40), 0.05),
            layer(Noise, 7000.0, 3500.0, 0.16, 0.10),
        ],
        Cue::Shatter => vec![
            layer(Noise, 1900.0, 140.0, 0.60, 0.30),
            layer(Sine, 105.0, 34.0, 0.60, 0.24),
            later(layer(Noise, 2800.0, 500.0, 0.26, 0.08), 0.16),
            later(layer(Noise, 2300.0, 400.0, 0.22, 0.08), 0.31),
        ],
        Cue::Gears => vec![
            layer(Metal, 150.0, 120.0, 0.36, 0.34),
            later(layer(Metal, 170.0, 130.0, 0.28, 0.30), 0.14),
            layer(Noise, 700.0, 200.0, 0.24, 0.24),
        ],
        Cue::Grind => vec![
            soft(layer(Noise, 190.0, 120.0, 0.55, 0.22), 0.05),
            soft(layer(Sine, 46.0, 41.0, 0.55, 0.30), 0.04),
            later(layer(Metal, 88.0, 84.0, 0.16, 0.20), 0.06),
        ],
        Cue::Roar => vec![
            soft(layer(Saw, 58.0, 38.0, 0.55, 0.80), 0.10),
            soft(layer(Saw, 87.0, 55.0, 0.30, 0.70), 0.14),
            soft(layer(Noise, 420.0, 130.0, 0.50, 0.65), 0.08),
            later(layer(Metal, 74.0, 70.0, 0.34, 0.90), 0.05),
        ],
        Cue::UiMove => vec![layer(Metal, 1500.0, 1500.0, 0.07, 0.035)],
        Cue::UiConfirm => vec![
            layer(Metal, 520.0, 520.0, 0.20, 0.16),
            layer(Sine, 130.0, 90.0, 0.30, 0.08),
        ],
        Cue::UiBack => vec![layer(Metal, 380.0, 300.0, 0.15, 0.09)],
    }
}

/// Render a cue to mono samples.
pub fn synth(cue: Cue, rate: f32) -> Vec<f32> {
    let layers = recipe(cue);
    let secs = layers
        .iter()
        .map(|l| l.delay + l.attack + l.decay * 5.0)
        .fold(0.05, f32::max)
        .min(4.0);
    let n = (secs * rate) as usize;
    let mut out = vec![0.0f32; n];
    let mut rng = Rng::new(cue as u64 + 17);
    for l in layers {
        let mut phase = [0.0f32; 5];
        let (mut lp, mut bp) = (0.0f32, 0.0f32);
        let start = (l.delay * rate) as usize;
        for (i, s) in out.iter_mut().enumerate().skip(start) {
            let t = (i - start) as f32 / rate;
            // Pitch sweeps over roughly the audible part of the decay.
            let k = (t / (l.decay * 2.0)).min(1.0);
            let hz = l.from * (l.to / l.from).powf(k);
            let env = (t / l.attack).min(1.0) * (-(t - l.attack).max(0.0) / l.decay).exp();
            let mut osc = |j: usize, mult: f32| {
                phase[j] = (phase[j] + hz * mult / rate).fract();
                phase[j]
            };
            let v = match l.wave {
                Wave::Sine => (osc(0, 1.0) * TAU).sin(),
                Wave::Tri => 4.0 * (osc(0, 1.0) - 0.5).abs() - 1.0,
                Wave::Saw => 2.0 * osc(0, 1.0) - 1.0,
                Wave::Metal => {
                    let mut v = 0.0;
                    for (j, (m, a)) in [
                        (1.0, 0.45),
                        (1.483, 0.30),
                        (2.094, 0.26),
                        (2.755, 0.18),
                        (4.071, 0.12),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        // Higher partials die faster, like real iron.
                        let fade = (-t * j as f32 * 0.9 / l.decay).exp();
                        v += (osc(j, m) * TAU).sin() * a * fade;
                    }
                    v
                }
                Wave::Noise => {
                    // Two-pole state-variable filter centred on `hz`.
                    let f = (std::f32::consts::PI * (hz / rate).min(0.24)).sin() * 2.0;
                    let x = rng.range(-1.0, 1.0);
                    lp += f * bp;
                    bp += f * (x - lp - bp * 0.9);
                    (bp + lp * 0.35) * 1.5
                }
            };
            *s += v * env * l.gain;
        }
    }
    // Short fade so truncated tails never click.
    let fade = (0.006 * rate) as usize;
    for i in 0..fade.min(n) {
        out[n - 1 - i] *= i as f32 / fade as f32;
    }
    for s in &mut out {
        *s = s.tanh();
    }
    out
}

enum Msg {
    Play {
        cue: Cue,
        gain: f32,
        pan: f32,
        pitch: f32,
    },
    Music {
        root: f32,
        tension: f32,
    },
}

#[derive(Default)]
struct Volumes {
    master: AtomicU32,
    sfx: AtomicU32,
    music: AtomicU32,
}

struct Voice {
    cue: usize,
    pos: f32,
    pitch: f32,
    left: f32,
    right: f32,
}

/// Generative score: a detuned drone, a slow minor pad, a heartbeat drum and
/// sparse bells, all following the stratum's root note and tension.
struct Score {
    rate: f32,
    root: f32,
    target_root: f32,
    tension: f32,
    target_tension: f32,
    drone: [f32; 4],
    pad: [f32; 6],
    lp: [f32; 2],
    beat: f32,
    drum_phase: f32,
    drum_env: f32,
    bell: [(f32, f32, f32); 4],
    next_bell: f32,
    chord_time: f32,
    rng: Rng,
}

/// Natural-minor chords (semitones from the root) the pad drifts through.
const CHORDS: [[f32; 3]; 4] = [
    [0.0, 7.0, 15.0],
    [-4.0, 3.0, 12.0],
    [-2.0, 5.0, 14.0],
    [-5.0, 3.0, 10.0],
];
const BELL_SCALE: [f32; 7] = [12.0, 15.0, 19.0, 20.0, 22.0, 24.0, 27.0];
const CHORD_SECS: f32 = 9.0;

fn semis(n: f32) -> f32 {
    (n / 12.0).exp2()
}

impl Score {
    fn new(rate: f32) -> Self {
        Self {
            rate,
            root: 55.0,
            target_root: 55.0,
            tension: 0.2,
            target_tension: 0.2,
            drone: [0.0, 0.25, 0.5, 0.75],
            pad: [0.0, 0.1, 0.3, 0.5, 0.7, 0.9],
            lp: [0.0; 2],
            beat: 0.0,
            drum_phase: 0.0,
            drum_env: 0.0,
            bell: [(0.0, 0.0, 0.0); 4],
            next_bell: 3.0,
            chord_time: 0.0,
            rng: Rng::new(0xBE11),
        }
    }

    /// One stereo sample.
    fn next(&mut self) -> (f32, f32) {
        let dt = 1.0 / self.rate;
        self.root += (self.target_root - self.root) * dt * 0.8;
        self.tension += (self.target_tension - self.tension) * dt * 0.5;
        let saw = |p: &mut f32, hz: f32| {
            *p = (*p + hz * dt).fract();
            2.0 * *p - 1.0
        };

        // Drone: four slightly detuned saws through a slow low-pass.
        let mut d = [0.0f32; 2];
        for (i, m) in [1.0, 1.0043, 0.5, 1.4983].into_iter().enumerate() {
            let v = saw(&mut self.drone[i], self.root * m);
            d[i % 2] += v * 0.5;
        }
        let cutoff = 0.012 + 0.030 * self.tension;
        for (lp, x) in self.lp.iter_mut().zip(d) {
            *lp += (x - *lp) * cutoff;
        }

        // Pad: crossfade between chords.
        self.chord_time += dt;
        let c = self.chord_time / CHORD_SECS;
        let (now, blend) = (c as usize, (c.fract() * 4.0 - 3.0).max(0.0));
        let (a, b) = (CHORDS[now % 4], CHORDS[(now + 1) % 4]);
        let mut pad = 0.0;
        for i in 0..3 {
            for (chord, gain, slot) in [(a, 1.0 - blend, i), (b, blend, i + 3)] {
                let p = &mut self.pad[slot];
                *p = (*p + self.root * 2.0 * semis(chord[i]) * dt).fract();
                let s = (*p * TAU).sin();
                // A touch of third harmonic gives it a reed-organ edge.
                pad += (s + 0.22 * s * s * s) * gain;
            }
        }
        // The next chord's oscillators become the current ones.
        if blend == 0.0 && c.fract() < dt * 2.0 / CHORD_SECS {
            let (cur, next) = self.pad.split_at_mut(3);
            cur.copy_from_slice(next);
        }

        // Heartbeat, quickening with tension.
        self.beat += dt * (0.62 + 0.75 * self.tension);
        if self.beat >= 1.0 {
            self.beat -= 1.0;
            self.drum_env = 1.0;
            self.drum_phase = 0.0;
        }
        self.drum_env *= 1.0 - dt * 7.0;
        self.drum_phase += dt * (38.0 + 60.0 * self.drum_env * self.drum_env);
        let drum = (self.drum_phase * TAU).sin() * self.drum_env * (0.18 + 0.55 * self.tension);

        // Bells: (phase, hz, envelope).
        self.next_bell -= dt;
        if self.next_bell <= 0.0 {
            let note = BELL_SCALE[self.rng.below(BELL_SCALE.len())];
            let slot = self.rng.below(4);
            self.bell[slot] = (0.0, self.root * 2.0 * semis(note), 1.0);
            self.next_bell = self.rng.range(1.6, 5.5) * (1.3 - 0.6 * self.tension);
        }
        let (mut bl, mut br) = (0.0, 0.0);
        for (i, (ph, hz, env)) in self.bell.iter_mut().enumerate() {
            if *env > 1e-4 {
                *ph += *hz * dt;
                *env *= 1.0 - dt * 1.1;
                let v = ((*ph * TAU).sin() + 0.4 * (*ph * TAU * 2.76).sin() * *env) * *env * *env;
                let pan = 0.2 + 0.2 * i as f32;
                bl += v * (1.0 - pan);
                br += v * pan;
            }
        }
        // Keep phases small so precision never degrades in long sessions.
        self.drum_phase = self.drum_phase.fract();
        if self.chord_time > CHORD_SECS * 4.0 {
            self.chord_time -= CHORD_SECS * 4.0;
        }
        let mid = pad * 0.045 + drum * 0.55;
        (
            mid + self.lp[0] * 0.55 + bl * 0.085,
            mid + self.lp[1] * 0.55 + br * 0.085,
        )
    }
}

/// Stereo feedback delay: cheap cathedral space for the whole mix.
struct Echo {
    buf: Vec<(f32, f32)>,
    pos: usize,
    damp: (f32, f32),
}

impl Echo {
    fn new(rate: f32) -> Self {
        Self {
            buf: vec![(0.0, 0.0); (rate * 0.31) as usize],
            pos: 0,
            damp: (0.0, 0.0),
        }
    }

    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let n = self.buf.len();
        let a = self.buf[self.pos];
        let b = self.buf[(self.pos + n * 38 / 100) % n];
        let wet = (a.0 * 0.6 + b.1 * 0.4, a.1 * 0.6 + b.0 * 0.4);
        self.damp.0 += (wet.0 - self.damp.0) * 0.35;
        self.damp.1 += (wet.1 - self.damp.1) * 0.35;
        // Cross-feed so repeats wander around the listener.
        self.buf[self.pos] = (l + self.damp.1 * 0.52, r + self.damp.0 * 0.52);
        self.pos = (self.pos + 1) % n;
        wet
    }
}

struct Mixer {
    bank: Vec<Vec<f32>>,
    voices: Vec<Voice>,
    rx: Receiver<Msg>,
    vol: Arc<Volumes>,
    /// Smoothed master, sfx, music.
    gain: [f32; 3],
    score: Score,
    echo: Echo,
}

const MAX_VOICES: usize = 40;

impl Mixer {
    fn new(rate: f32, rx: Receiver<Msg>, vol: Arc<Volumes>) -> Self {
        Self {
            bank: CUES.iter().map(|c| synth(*c, rate)).collect(),
            voices: Vec::with_capacity(MAX_VOICES),
            rx,
            vol,
            gain: [0.0; 3],
            score: Score::new(rate),
            echo: Echo::new(rate),
        }
    }

    fn drain(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Play {
                    cue,
                    gain,
                    pan,
                    pitch,
                } => {
                    if self.voices.len() >= MAX_VOICES {
                        self.voices.swap_remove(0);
                    }
                    let p = pan.clamp(-1.0, 1.0) * 0.5 + 0.5;
                    self.voices.push(Voice {
                        cue: cue as usize,
                        pos: 0.0,
                        pitch,
                        left: gain * (1.0 - p).sqrt() * 1.2,
                        right: gain * p.sqrt() * 1.2,
                    });
                }
                Msg::Music { root, tension } => {
                    self.score.target_root = root;
                    self.score.target_tension = tension.clamp(0.0, 1.0);
                }
            }
        }
    }

    fn next(&mut self) -> (f32, f32) {
        for (g, v) in self
            .gain
            .iter_mut()
            .zip([&self.vol.master, &self.vol.sfx, &self.vol.music])
        {
            *g += (f32::from_bits(v.load(Ordering::Relaxed)) - *g) * 0.0008;
        }
        let (mut l, mut r) = (0.0, 0.0);
        let bank = &self.bank;
        self.voices.retain_mut(|v| {
            let s = &bank[v.cue];
            let i = v.pos as usize;
            if i + 1 >= s.len() {
                return false;
            }
            let f = v.pos.fract();
            let x = s[i] * (1.0 - f) + s[i + 1] * f;
            l += x * v.left;
            r += x * v.right;
            v.pos += v.pitch;
            true
        });
        let [master, sfx, music] = self.gain;
        let m = self.score.next();
        let dry = (l * sfx + m.0 * music, r * sfx + m.1 * music);
        let wet = self.echo.process(dry.0, dry.1);
        (
            ((dry.0 + wet.0 * 0.28) * master).tanh(),
            ((dry.1 + wet.1 * 0.28) * master).tanh(),
        )
    }

    fn fill<T: SizedSample + FromSample<f32>>(&mut self, data: &mut [T], channels: usize) {
        self.drain();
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
    rng: Rng,
}

impl AudioEngine {
    /// A silent engine for headless runs.
    pub fn silent() -> Self {
        Self {
            tx: None,
            vol: Arc::default(),
            _stream: None,
            rng: Rng::new(1),
        }
    }

    pub fn open() -> Self {
        let (tx, rx) = channel();
        let vol = Arc::<Volumes>::default();
        match Self::stream(rx, vol.clone()) {
            Ok(stream) => Self {
                tx: Some(tx),
                vol,
                _stream: Some(stream),
                rng: Rng::new(1),
            },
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

    /// Play a cue. `pan` runs -1 (left) to 1 (right). A little random pitch
    /// keeps repeated sounds from machine-gunning.
    pub fn play(&mut self, cue: Cue, gain: f32, pan: f32) {
        let pitch = self.rng.range(0.94, 1.06);
        if let Some(tx) = &self.tx {
            let _ = tx.send(Msg::Play {
                cue,
                gain,
                pan,
                pitch,
            });
        }
    }

    pub fn music(&self, root: f32, tension: f32) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Msg::Music { root, tension });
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

    #[test]
    fn every_cue_is_audible_bounded_and_ends_silent() {
        for (i, cue) in CUES.iter().enumerate() {
            assert_eq!(*cue as usize, i, "CUES must be in enum order");
            let s = synth(*cue, RATE);
            let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(s.iter().all(|v| v.is_finite()));
            assert!((0.02..=1.0).contains(&peak), "{cue:?} peak {peak}");
            assert!(s.last().unwrap().abs() < 1e-3, "{cue:?} clicks at the end");
        }
    }

    #[test]
    fn mixer_survives_a_barrage_without_clipping() {
        let (tx, rx) = channel();
        let vol = Arc::<Volumes>::default();
        for a in [&vol.master, &vol.sfx, &vol.music] {
            a.store(1.0f32.to_bits(), Ordering::Relaxed);
        }
        let mut m = Mixer::new(RATE, rx, vol);
        let mut buf = vec![0.0f32; 4800];
        let mut energy = 0.0;
        for k in 0..20 {
            for cue in CUES {
                tx.send(Msg::Play {
                    cue,
                    gain: 1.0,
                    pan: 0.3,
                    pitch: 1.0,
                })
                .unwrap();
            }
            tx.send(Msg::Music {
                root: 55.0,
                tension: k as f32 / 20.0,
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
    fn score_stays_bounded_over_a_long_climb() {
        // At a low rate, this covers minutes of music quickly.
        let mut s = Score::new(8000.0);
        s.target_tension = 1.0;
        let mut peak = 0.0f32;
        for _ in 0..8000 * 90 {
            let (l, r) = s.next();
            peak = peak.max(l.abs()).max(r.abs());
        }
        assert!(peak.is_finite() && peak < 1.6, "peak {peak}");
        assert!(peak > 0.05);
    }

    #[test]
    fn zero_volume_is_silence() {
        let (tx, rx) = channel();
        let mut m = Mixer::new(RATE, rx, Arc::default());
        tx.send(Msg::Play {
            cue: Cue::Slam,
            gain: 1.0,
            pan: 0.0,
            pitch: 1.0,
        })
        .unwrap();
        let mut buf = vec![1.0f32; 2000];
        m.fill(&mut buf, 2);
        assert!(buf.iter().all(|v| *v == 0.0));
    }
}
