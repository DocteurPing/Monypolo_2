//! What the sounds are made of: sine waves and noise, mixed when a sound is
//! needed for the first time. There are no recordings, and no files to load.

use bevy::audio::{ChannelCount, Decodable, Sample, SampleRate, Source};
use bevy::prelude::*;
use std::f32::consts::TAU;
use std::sync::Arc;
use std::time::Duration;

/// How many samples a second has.
const RATE: SampleRate = SampleRate::new(44_100).unwrap();
/// Seconds that every part takes to start. Without this, it would click.
const ATTACK: f32 = 0.004;
/// Seconds at the end in which everything fades out, for the same reason.
const RELEASE: f32 = 0.02;

/// What a part of a sound is like.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Voice {
    /// A small bell that plays a note.
    Bell,
    /// Metal that is hit, with overtones that don't fit together.
    Metal,
    /// Wood that is hit: a dull note that is gone at once.
    Wood,
    /// Paper that moves. The pitch is how bright it is.
    Paper,
}

/// A part of a sound: when it starts, how high it is in hertz, how many seconds
/// it takes, and how loud it is, from 0 to 1.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Part {
    pub(crate) voice: Voice,
    pub(crate) start: f32,
    pub(crate) pitch: f32,
    pub(crate) seconds: f32,
    pub(crate) volume: f32,
}

/// A sound that is ready to be played.
#[derive(Asset, TypePath, Debug, Clone)]
pub(crate) struct Tone {
    samples: Arc<[f32]>,
}

impl Tone {
    /// Plays all parts together.
    pub(crate) fn mix(parts: &[Part]) -> Self {
        let rate = RATE.get() as f32;
        let ends = parts.iter().map(|part| part.start + part.seconds);
        let seconds = ends.fold(0.0, f32::max);
        let mut samples = vec![0.0; (seconds * rate).ceil() as usize];
        for part in parts {
            let start = (part.start * rate) as usize;
            for (sample, value) in samples[start..].iter_mut().zip(part.samples()) {
                *sample += value;
            }
        }
        let samples = samples.into();
        Tone { samples }
    }

    pub(crate) fn seconds(&self) -> f32 {
        self.samples.len() as f32 / RATE.get() as f32
    }

    /// The highest sample. More than 1 can't be played.
    #[cfg(test)]
    pub(crate) fn loudest(&self) -> f32 {
        self.samples
            .iter()
            .fold(0.0, |most, sample| most.max(sample.abs()))
    }
}

impl Part {
    fn samples(self) -> impl Iterator<Item = f32> {
        let rate = RATE.get() as f32;
        let mut noise = Noise::default();
        (0..(self.seconds * rate) as usize).map(move |index| {
            let time = index as f32 / rate;
            let left = self.seconds - time;
            let edges = (time / ATTACK).min(left / RELEASE).min(1.0);
            self.volume * edges * self.wave(time, &mut noise)
        })
    }

    /// The part at this time after its start, from -1 to 1.
    fn wave(&self, time: f32, noise: &mut Noise) -> f32 {
        // How much is left, if it takes this part of the length to fade to 1/e.
        let fade = |part: f32| (-time / (self.seconds * part)).exp();
        let sine = |multiple: f32| (TAU * self.pitch * multiple * time).sin();
        match self.voice {
            // High overtones fade first, like those of real bells.
            Voice::Bell => {
                0.72 * sine(1.0) * fade(0.3)
                    + 0.2 * sine(2.0) * fade(0.15)
                    + 0.08 * sine(3.0) * fade(0.08)
            }
            Voice::Metal => {
                0.45 * sine(1.0) * fade(0.3)
                    + 0.3 * sine(2.76) * fade(0.2)
                    + 0.25 * sine(5.4) * fade(0.1)
            }
            Voice::Wood => 0.75 * sine(1.0) * fade(0.2) + 0.25 * noise.next(0.4) * fade(0.06),
            Voice::Paper => {
                let swell = (TAU / 2.0 * time / self.seconds).sin();
                noise.next(TAU * self.pitch / RATE.get() as f32) * swell * swell
            }
        }
    }
}

/// Noise that is the same every time.
struct Noise {
    seed: u32,
    last: f32,
}

impl Default for Noise {
    fn default() -> Self {
        Noise { seed: 1, last: 0.0 }
    }
}

impl Noise {
    /// The next sample. The less of it is new, from 0 to 1, the duller it is.
    fn next(&mut self, new: f32) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        let random = self.seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
        self.last += (random - self.last) * new.min(1.0);
        self.last
    }
}

/// Reads a tone while it is played.
pub(crate) struct ToneReader {
    samples: Arc<[f32]>,
    next: usize,
}

impl Iterator for ToneReader {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        let sample = self.samples.get(self.next).copied();
        self.next += 1;
        sample
    }
}

impl Source for ToneReader {
    fn current_span_len(&self) -> Option<usize> {
        None // Nothing changes until the end.
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::MIN
    }

    fn sample_rate(&self) -> SampleRate {
        RATE
    }

    fn total_duration(&self) -> Option<Duration> {
        let seconds = self.samples.len() as f64 / f64::from(RATE.get());
        Some(Duration::from_secs_f64(seconds))
    }
}

impl Decodable for Tone {
    type Decoder = ToneReader;

    fn decoder(&self) -> ToneReader {
        let samples = self.samples.clone();
        ToneReader { samples, next: 0 }
    }
}

#[cfg(test)]
mod tests;
