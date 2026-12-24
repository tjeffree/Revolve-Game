//! The recordings, decoded and ready to play.
//!
//! Every file in `assets/sound` is built into the game. A file of the same name
//! on disk is used instead, so a sound can be swapped without a rebuild.

use super::score::INSTRUMENTS;
use super::{CUES, Cue};
use std::io::Cursor;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::formats::TrackType;
use symphonia::core::formats::probe::Hint;
use symphonia::core::io::MediaSourceStream;

include!(concat!(env!("OUT_DIR"), "/sounds.rs"));

/// One recording, mono. Sixteen bits are plenty and keep the bank small.
#[derive(Default)]
pub struct Sample {
    data: Vec<i16>,
    pub rate: f64,
}

impl Sample {
    pub fn len(&self) -> usize {
        self.data.len()
    }

    /// The wave at `pos` samples in, on a smooth curve through its neighbours.
    /// Before the start and past the end there is silence.
    pub fn at(&self, pos: f64) -> f32 {
        let i = pos.floor();
        let f = (pos - i) as f32;
        let i = i as i64;
        let s = |k: i64| {
            usize::try_from(i + k)
                .ok()
                .and_then(|k| self.data.get(k))
                .map_or(0.0, |v| *v as f32 / 32768.0)
        };
        let (a, b, c, d) = (s(-1), s(0), s(1), s(2));
        let (p, q) = ((c - a) * 0.5, (d - b) * 0.5);
        let (u, v) = (b - c, p + q);
        b + f * (p + f * (-3.0 * u - v - p + f * (2.0 * u + v)))
    }
}

pub struct Bank {
    /// Every take of every cue, in the order of [`CUES`].
    cues: Vec<Vec<Sample>>,
    /// Every key each instrument was recorded at, in the order of
    /// [`INSTRUMENTS`].
    notes: Vec<Vec<(i32, Sample)>>,
}

impl Bank {
    pub fn load() -> Self {
        let start = std::time::Instant::now();
        let mut all: Vec<Sample> = Vec::with_capacity(SOUNDS.len());
        std::thread::scope(|s| {
            let parts: Vec<_> = SOUNDS
                .chunks(SOUNDS.len().div_ceil(4))
                .map(|part| s.spawn(|| part.iter().map(read).collect::<Vec<_>>()))
                .collect();
            for p in parts {
                all.extend(p.join().expect("decoding never panics"));
            }
        });
        let mut bank = Self {
            cues: CUES.iter().map(|_| Vec::new()).collect(),
            notes: INSTRUMENTS.iter().map(|_| Vec::new()).collect(),
        };
        for ((path, _), sample) in SOUNDS.iter().zip(all) {
            let name = path.trim_end_matches(".ogg");
            let (folder, name) = name.split_once('/').unwrap_or(("", name));
            let (name, number) = name.rsplit_once('_').unwrap_or((name, ""));
            let cue = CUES.iter().position(|c| c.1 == name);
            let inst = INSTRUMENTS.iter().position(|i| i.name == name);
            match (folder, cue, inst, number.parse()) {
                ("effects", Some(c), _, _) => bank.cues[c].push(sample),
                ("notes", _, Some(i), Ok(key)) => bank.notes[i].push((key, sample)),
                _ => log::warn!("nothing plays {path}"),
            }
        }
        log::info!("{} sounds ready in {:?}", SOUNDS.len(), start.elapsed());
        bank
    }

    pub fn takes(&self, cue: Cue) -> &[Sample] {
        &self.cues[cue as usize]
    }

    /// Which recording of an instrument lies nearest to `key`, and its key.
    pub fn nearest(&self, inst: usize, key: i32) -> Option<(usize, i32)> {
        let keys = self.notes[inst].iter().map(|n| n.0).enumerate();
        keys.min_by_key(|(_, k)| (k - key).abs())
    }

    pub fn note(&self, inst: usize, i: usize) -> &Sample {
        &self.notes[inst][i].1
    }
}

fn read((path, built_in): &(&str, &'static [u8])) -> Sample {
    if let Ok(file) = std::fs::read(format!("assets/sound/{path}")) {
        match decode(file) {
            Ok(s) => return s,
            Err(e) => log::warn!("assets/sound/{path}: {e}; using the built-in one"),
        }
    }
    decode(*built_in).unwrap_or_else(|e| {
        log::error!("{path}: {e}");
        Sample::default()
    })
}

fn decode(file: impl AsRef<[u8]> + Send + Sync + 'static) -> Result<Sample, String> {
    let e = |e: symphonia::core::errors::Error| e.to_string();
    let source = MediaSourceStream::new(Box::new(Cursor::new(file)), Default::default());
    let mut format = symphonia::default::get_probe()
        .probe(&Hint::new(), source, Default::default(), Default::default())
        .map_err(e)?;
    let track = format.default_track(TrackType::Audio).ok_or("no sound")?;
    let id = track.id;
    let params = track.codec_params.as_ref().and_then(|p| p.audio());
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params.ok_or("no codec")?, &AudioDecoderOptions::default())
        .map_err(e)?;
    let (mut out, mut part) = (Sample::default(), Vec::<f32>::new());
    while let Some(packet) = format.next_packet().map_err(e)? {
        if packet.track_id != id {
            continue;
        }
        let buf = decoder.decode(&packet).map_err(e)?;
        let channels = buf.spec().channels().count().max(1);
        out.rate = buf.spec().rate() as f64;
        part.resize(buf.samples_interleaved(), 0.0);
        buf.copy_to_slice_interleaved(&mut part);
        // Whatever was dropped in may be stereo; the mixer does its own panning.
        out.data.extend(part.chunks(channels).map(|c| {
            let v = c.iter().sum::<f32>() / channels as f32;
            (v.clamp(-1.0, 1.0) * 32767.0) as i16
        }));
    }
    if out.data.is_empty() {
        return Err("empty".into());
    }
    Ok(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::{Arc, OnceLock};

    /// Decoded once and shared by every test that listens.
    pub fn bank() -> Arc<Bank> {
        static BANK: OnceLock<Arc<Bank>> = OnceLock::new();
        BANK.get_or_init(|| Arc::new(Bank::load())).clone()
    }

    #[test]
    fn every_cue_is_audible_bounded_and_ends_silent() {
        let bank = bank();
        for (i, (cue, name)) in CUES.iter().enumerate() {
            assert_eq!(*cue as usize, i, "CUES must be in enum order");
            assert!(!bank.takes(*cue).is_empty(), "nothing recorded for {name}");
            for s in bank.takes(*cue) {
                let peak = s.data.iter().map(|v| v.unsigned_abs()).max().unwrap();
                assert!((1000..32000).contains(&peak), "{name} peak {peak}");
                let end = s.data[s.len() - 1].unsigned_abs();
                assert!(end < 200, "{name} clicks at the end: {end}");
                assert!(s.len() as f64 / s.rate < 5.0, "{name} goes on too long");
            }
        }
    }

    #[test]
    fn a_sample_is_smooth_between_its_points_and_silent_outside_them() {
        let s = Sample {
            data: vec![0, 8000, 16000, 24000, 0],
            rate: 44_100.0,
        };
        assert_eq!(s.at(2.0), 16000.0 / 32768.0);
        assert!((s.at(1.5) - 12000.0 / 32768.0).abs() < 1e-4);
        assert_eq!(s.at(-5.5), 0.0);
        assert_eq!(s.at(90.0), 0.0);
    }

    #[test]
    fn a_file_that_is_not_sound_is_refused_politely() {
        assert!(decode(b"certainly not music".to_vec()).is_err());
    }
}
