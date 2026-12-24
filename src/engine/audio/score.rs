//! The music: written out as chords and a tune, and played live by recorded
//! instruments, so that it can follow the climb.
//!
//! Tension brings instruments in one by one. A Warden doubles the pace and
//! brings the drums; the way out of the tower turns everything to the major.

use super::bank::Bank;
use crate::math::rng::Rng;
use crate::math::smoothstep;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Climb,
    Fight,
    Dawn,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Bass,
    Cello,
    CelloLoud,
    Viola,
    Violin,
    Organ,
    Pedal,
    PedalLoud,
    Harpsichord,
    Bell,
    Timpani,
}

pub struct Instrument {
    part: Part,
    /// As its files are named.
    pub name: &'static str,
    pan: f32,
}

const fn seat(part: Part, name: &'static str, pan: f32) -> Instrument {
    Instrument { part, name, pan }
}

/// Seated roughly as an orchestra would be, in the order of [`Part`].
pub const INSTRUMENTS: [Instrument; 11] = [
    seat(Part::Bass, "bass", 0.25),
    seat(Part::Cello, "cello", 0.40),
    seat(Part::CelloLoud, "cello_f", 0.40),
    seat(Part::Viola, "viola", -0.10),
    seat(Part::Violin, "violin", -0.40),
    seat(Part::Organ, "organ", 0.0),
    seat(Part::Pedal, "pedal", 0.0),
    seat(Part::PedalLoud, "pedal_f", 0.0),
    seat(Part::Harpsichord, "harpsichord", -0.25),
    seat(Part::Bell, "bell", 0.55),
    seat(Part::Timpani, "timpani", 0.15),
];

/// Semitones above the stratum's own key: a bass note, four voices over it,
/// and two notes of the tune.
struct Chord {
    bass: i32,
    voices: [i32; 4],
    tune: [i32; 2],
}

const fn chord(bass: i32, voices: [i32; 4], tune: [i32; 2]) -> Chord {
    Chord { bass, voices, tune }
}

const REST: i32 = i32::MIN;

/// Minor, falling to the sixth and turning on a bright fifth.
const CLIMB: [Chord; 8] = [
    chord(0, [12, 19, 24, 27], [31, 36]),
    chord(-4, [12, 20, 24, 27], [39, 36]),
    chord(5, [12, 20, 24, 29], [41, 36]),
    chord(-5, [14, 19, 23, 26], [38, 35]),
    chord(0, [12, 19, 24, 27], [36, 43]),
    chord(-2, [14, 17, 22, 26], [41, 38]),
    chord(-4, [15, 20, 24, 27], [39, 36]),
    chord(-5, [14, 19, 23, 26], [35, REST]),
];

/// The answer, by way of the flattened second.
const ANSWER: [Chord; 8] = [
    chord(5, [12, 20, 24, 29], [36, 41]),
    chord(3, [12, 19, 24, 27], [39, 43]),
    chord(5, [13, 20, 25, 29], [44, 41]),
    chord(-5, [14, 19, 23, 26], [38, 35]),
    chord(0, [12, 19, 24, 27], [36, 31]),
    chord(3, [15, 19, 22, 27], [34, 39]),
    chord(5, [12, 17, 24, 29], [41, 36]),
    chord(-5, [14, 19, 23, 26], [38, 35]),
];

const FIGHT: [Chord; 8] = [
    chord(0, [12, 19, 24, 27], [36, 39]),
    chord(-4, [12, 20, 24, 27], [36, 32]),
    chord(5, [12, 20, 24, 29], [41, 36]),
    chord(-5, [14, 19, 23, 26], [38, 35]),
    chord(0, [12, 19, 24, 27], [43, 39]),
    chord(3, [15, 19, 22, 27], [39, 34]),
    chord(1, [13, 20, 25, 29], [41, 37]),
    chord(-5, [14, 19, 23, 26], [38, 35]),
];

const DAWN: [Chord; 8] = [
    chord(0, [12, 19, 24, 28], [31, 36]),
    chord(-1, [14, 19, 23, 26], [38, 35]),
    chord(-3, [12, 16, 21, 28], [40, 36]),
    chord(5, [12, 17, 21, 26], [36, 41]),
    chord(4, [12, 19, 24, 28], [40, 43]),
    chord(5, [12, 17, 21, 26], [41, 36]),
    chord(-5, [14, 19, 23, 26], [38, 35]),
    chord(0, [12, 19, 24, 28], [36, REST]),
];

/// Which voice the harpsichord plays on each quaver of half a bar.
const FIGURES: [[usize; 8]; 4] = [
    [0, 1, 2, 3, 2, 1, 2, 1],
    [0, 2, 1, 3, 2, 3, 1, 2],
    [3, 2, 1, 2, 0, 1, 2, 1],
    [0, 1, 2, 1, 3, 2, 1, 2],
];

/// One quaver, at 80 beats a minute.
const QUAVER: f32 = 0.375;
const MAX_NOTES: usize = 40;

struct Note {
    inst: usize,
    take: usize,
    /// Negative while the note waits its turn.
    pos: f64,
    step: f64,
    left: f32,
    right: f32,
    env: f32,
    /// Held until the chord changes, rather than struck and left to ring.
    held: bool,
    ending: bool,
}

pub struct Score {
    rate: f32,
    /// The stratum's key, as a MIDI note.
    key: i32,
    pub tension: f32,
    mood: Mood,
    /// How loud each instrument is, and is on its way to being.
    now: [f32; INSTRUMENTS.len()],
    goal: [f32; INSTRUMENTS.len()],
    clock: f32,
    quaver: usize,
    chord: usize,
    verse: usize,
    figure: usize,
    notes: Vec<Note>,
    rng: Rng,
}

impl Score {
    pub fn new(rate: f32) -> Self {
        Self {
            rate,
            key: 33,
            tension: 0.2,
            mood: Mood::Climb,
            now: [0.0; INSTRUMENTS.len()],
            goal: [0.0; INSTRUMENTS.len()],
            clock: 0.0,
            quaver: 0,
            chord: 0,
            verse: 0,
            figure: 0,
            notes: Vec::with_capacity(MAX_NOTES),
            rng: Rng::new(0xBE11),
        }
    }

    pub fn follow(&mut self, key: i32, tension: f32, mood: Mood) {
        self.tension = tension.clamp(0.0, 1.0);
        if (key, mood) != (self.key, self.mood) {
            // A new place, or a new turn of events, starts on a downbeat.
            if mood != self.mood {
                self.verse = 0;
            }
            (self.key, self.mood) = (key, mood);
            (self.quaver, self.chord) = (0, 0);
        }
    }

    fn loudness(&self, part: Part) -> f32 {
        let t = self.tension;
        let from = |a: f32, b: f32| smoothstep(a, b, t);
        let fight = self.mood == Mood::Fight;
        let dawn = self.mood == Mood::Dawn;
        match part {
            Part::Bass => 0.80,
            Part::Cello => 0.45 + 0.35 * from(0.1, 0.4),
            Part::CelloLoud if fight => 0.75,
            Part::CelloLoud => 0.55 * from(0.75, 0.95),
            Part::Viola if dawn => 0.8,
            Part::Viola => 0.70 * from(0.15, 0.45),
            Part::Violin if fight => 0.75,
            Part::Violin => 0.60,
            Part::Organ if dawn => 0.55,
            Part::Organ => 0.50 * from(0.40, 0.75),
            Part::Pedal => 0.45,
            Part::PedalLoud if fight => 0.60,
            Part::PedalLoud => 0.45 * from(0.80, 1.0),
            Part::Harpsichord if fight => 0.60,
            Part::Harpsichord if dawn => 0.0,
            Part::Harpsichord => 0.45 * from(0.45, 0.80),
            Part::Bell => 0.42,
            Part::Timpani if fight => 0.95,
            Part::Timpani if dawn => 0.0,
            Part::Timpani => 0.70 * from(0.50, 0.85),
        }
    }

    fn play(&mut self, bank: &Bank, part: Part, key: i32, gain: f32, held: bool) {
        let inst = part as usize;
        if self.goal[inst] < 0.01 && self.now[inst] < 0.01 {
            return;
        }
        let Some((take, recorded)) = bank.nearest(inst, key) else {
            return;
        };
        if self.notes.len() >= MAX_NOTES {
            self.notes.swap_remove(0);
        }
        let step = 2f64.powf((key - recorded) as f64 / 12.0) * bank.note(inst, take).rate
            / self.rate as f64;
        // Players are never quite together, nor ever twice as loud.
        let late = self.rng.range(0.0, 0.022) * self.rate;
        let gain = gain * self.rng.range(0.88, 1.0);
        let p = INSTRUMENTS[inst].pan * 0.5 + 0.5;
        self.notes.push(Note {
            inst,
            take,
            pos: -(late as f64) * step,
            step,
            left: gain * (1.0 - p).sqrt(),
            right: gain * p.sqrt(),
            env: if held { 0.0 } else { 1.0 },
            held,
            ending: false,
        });
    }

    /// Everything that happens on one quaver.
    fn beat(&mut self, bank: &Bank) {
        self.goal = std::array::from_fn(|i| self.loudness(INSTRUMENTS[i].part));
        let fight = self.mood == Mood::Fight;
        let (line, tune) = match (self.mood, self.verse % 4) {
            (Mood::Climb, v) => (if v < 2 { &CLIMB } else { &ANSWER }, v == 1 || v == 2),
            (Mood::Fight, v) => (&FIGHT, v % 2 == 1),
            (Mood::Dawn, _) => (&DAWN, true),
        };
        let bar = if fight { 8 } else { 16 };
        let (k, c, key) = (self.quaver, &line[self.chord], self.key);
        // Below the lowest string, a note goes up an octave.
        let low = key + c.bass + if key + c.bass < 28 { 12 } else { 0 };

        if k == 0 {
            for n in &mut self.notes {
                n.ending |= n.held;
            }
            self.figure = self.rng.below(FIGURES.len());
            self.play(bank, Part::Bass, low, 1.0, true);
            self.play(bank, Part::Pedal, low + 12, 1.0, true);
            self.play(bank, Part::PedalLoud, low, 1.0, true);
            for v in &c.voices[..2] {
                self.play(bank, Part::Cello, key + v, 1.0, true);
                self.play(bank, Part::CelloLoud, key + v, 1.0, true);
            }
            for v in &c.voices[2..] {
                self.play(bank, Part::Viola, key + v, 1.0, true);
            }
            for v in &c.voices[1..] {
                self.play(bank, Part::Organ, key + v, 0.8, true);
            }
            if self.chord == 0 || (self.chord == 4 && !fight) {
                let up = if self.chord == 0 { 36 } else { 31 };
                self.play(bank, Part::Bell, key + up, 1.0, false);
            }
        }
        if tune && k % (bar / 2) == 0 {
            let n = c.tune[k / (bar / 2)];
            if n != REST {
                self.play(bank, Part::Violin, key + n, 1.0, false);
            }
        }

        let strong = k % 4 == 0;
        if strong || fight || self.rng.chance(0.25 + 0.7 * self.tension) {
            let v = c.voices[FIGURES[self.figure][k % 8]];
            let gain = if strong { 1.0 } else { 0.66 };
            self.play(bank, Part::Harpsichord, key + v + 12, gain, false);
        }

        let hit = match (fight, k) {
            (_, 0) => 1.0,
            (true, 3) => 0.55,
            (true, 6) => 0.75,
            (true, 7) if self.chord % 2 == 1 => 0.55,
            (false, 8) => 0.6,
            (false, 14) if self.tension > 0.7 => 0.5,
            _ => 0.0,
        };
        if hit > 0.0 {
            let drum = low + if low < 40 { 12 } else { 0 };
            self.play(bank, Part::Timpani, drum, hit, false);
        }

        self.quaver += 1;
        if self.quaver >= bar {
            self.quaver = 0;
            self.chord += 1;
            if self.chord == line.len() {
                self.chord = 0;
                self.verse += 1;
            }
        }
    }

    /// One stereo sample.
    pub fn next(&mut self, bank: &Bank) -> (f32, f32) {
        let dt = 1.0 / self.rate;
        self.clock -= dt;
        if self.clock <= 0.0 {
            self.clock += QUAVER;
            self.beat(bank);
        }
        for (now, goal) in self.now.iter_mut().zip(self.goal) {
            *now += (goal - *now) * dt * 1.1;
        }
        let (mut l, mut r) = (0.0, 0.0);
        let now = &self.now;
        self.notes.retain_mut(|n| {
            let s = bank.note(n.inst, n.take);
            if n.pos >= s.len() as f64 {
                return false;
            }
            if n.ending {
                n.env -= dt / 1.1;
                if n.env <= 0.0 {
                    return false;
                }
            } else {
                n.env = (n.env + dt / 0.2).min(1.0);
            }
            let x = s.at(n.pos) * n.env * now[n.inst];
            l += x * n.left;
            r += x * n.right;
            n.pos += n.step;
            true
        });
        (l, r)
    }
}

#[cfg(test)]
mod tests {
    use super::super::bank::tests::bank;
    use super::*;

    #[test]
    fn every_instrument_is_seated_in_order_and_in_reach_of_its_part() {
        let bank = bank();
        for (i, inst) in INSTRUMENTS.iter().enumerate() {
            assert_eq!(inst.part as usize, i);
            assert!(bank.nearest(i, 50).is_some(), "{} is missing", inst.name);
        }
        // Stretching a recording too far is what makes it sound artificial.
        let near = |part: Part, key: i32| {
            let k = bank.nearest(part as usize, key).unwrap().1;
            let name = INSTRUMENTS[part as usize].name;
            assert!((k - key).abs() <= 4, "{name} {key} is played from {k}");
        };
        for key in 29..=34 {
            for c in CLIMB.iter().chain(&ANSWER).chain(&FIGHT).chain(&DAWN) {
                let low = key + c.bass + if key + c.bass < 28 { 12 } else { 0 };
                near(Part::Bass, low);
                near(Part::Pedal, low + 12);
                near(Part::PedalLoud, low);
                c.voices[..2]
                    .iter()
                    .for_each(|v| near(Part::Cello, key + v));
                c.voices[..2]
                    .iter()
                    .for_each(|v| near(Part::CelloLoud, key + v));
                c.voices[2..]
                    .iter()
                    .for_each(|v| near(Part::Viola, key + v));
                c.voices[1..]
                    .iter()
                    .for_each(|v| near(Part::Organ, key + v));
                let tune = c.tune.iter().filter(|n| **n != REST);
                tune.for_each(|n| near(Part::Violin, key + n));
            }
        }
    }

    #[test]
    fn score_stays_bounded_over_a_long_climb() {
        let bank = bank();
        // At a low rate, this covers minutes of music quickly.
        let mut s = Score::new(8000.0);
        let mut quietest = f32::MAX;
        for (mood, tension) in [
            (Mood::Climb, 0.1),
            (Mood::Climb, 1.0),
            (Mood::Fight, 1.0),
            (Mood::Dawn, 0.3),
        ] {
            s.follow(31, tension, mood);
            let (mut peak, mut second) = (0.0f32, 0.0f32);
            for i in 0..8000 * 60 {
                let (l, r) = s.next(&bank);
                peak = peak.max(l.abs()).max(r.abs());
                second = second.max(l.abs());
                if i % 8000 == 7999 {
                    // The first second is allowed to creep in.
                    quietest = if i > 8000 {
                        quietest.min(second)
                    } else {
                        quietest
                    };
                    second = 0.0;
                }
            }
            assert!(peak.is_finite() && peak < 1.6, "{mood:?} peak {peak}");
            assert!(s.notes.len() < MAX_NOTES);
        }
        assert!(quietest > 0.01, "the music drops out: {quietest}");
    }

    #[test]
    fn a_warden_brings_the_drums_in_on_a_downbeat() {
        let bank = bank();
        let mut s = Score::new(8000.0);
        s.follow(33, 0.2, Mood::Climb);
        (0..8000 * 8).for_each(|_| {
            s.next(&bank);
        });
        let drum = Part::Timpani as usize;
        assert!(s.notes.iter().all(|n| n.inst != drum));
        s.follow(33, 0.9, Mood::Fight);
        assert_eq!((s.quaver, s.chord), (0, 0));
        (0..8000).for_each(|_| {
            s.next(&bank);
        });
        assert!(s.notes.iter().any(|n| n.inst == drum));
    }
}
