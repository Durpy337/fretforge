//! Describe sound while it arrives, without keeping it.
use std::collections::VecDeque;

use super::{BINS, Chroma, FINE, FRAME, STRIKE, fft::Fft, normalize};

/// Notes are read between these frequencies. Lower ones are found by their overtones.
pub(super) const LOW: f32 = 110.0;
pub(super) const HIGH: f32 = 3000.0;

/// Magnitudes below this are silence.
const SILENCE: f32 = 1e-5;
/// How far below the loudest part a sound still counts. Higher reads fainter ones.
const DEPTH: f32 = 10.0;
/// The same for struck notes, which are faint beside ringing ones.
const HITS: f32 = 300.0;
/// Fade of the level for each step: about half in 3 seconds.
const FADE: f32 = 0.9988;

/// What was heard. Times count from the first sample.
#[derive(Clone, Debug, Default)]
pub struct Heard {
    pub(super) chroma: Vec<Chroma>,
    /// How strongly something is struck, relative to its surroundings.
    pub(super) strikes: Vec<f32>,
}

impl Heard {
    pub fn seconds(&self) -> f64 {
        self.chroma.len() as f64 * FRAME
    }

    pub(super) fn silent(&self) -> bool {
        self.strikes.iter().all(|value| *value == 0.0)
    }
}

/// Takes mono samples in pieces of any size.
pub struct Listener {
    rate: f64,
    samples: VecDeque<f32>,
    /// Index of the first kept sample. The sound starts at 0.
    first: i64,
    notes: Fft,
    hits: Fft,
    /// Third of a semitone for each bin, or `None` outside the range.
    bins: Vec<Option<(usize, f32)>>,
    before: Vec<f32>,
    spectrum: Vec<f32>,
    /// Loudest recent part of the sound. It rises at once and sinks slowly.
    level: f32,
    step: usize,
    chroma: Vec<Chroma>,
    flux: Vec<f32>,
}

impl Listener {
    pub fn new(rate: u32) -> Self {
        let rate = f64::from(rate.max(8000));
        let size = |seconds: f64| ((rate * seconds) as usize).next_power_of_two();
        let notes = Fft::new(size(0.1));
        let hits = Fft::new(size(0.015));
        let bins = (0..notes.size() / 2)
            .map(|bin| {
                let hertz = (bin as f64 * rate / notes.size() as f64) as f32;
                (LOW..HIGH).contains(&hertz).then(|| {
                    let place = third(hertz).rem_euclid(BINS as f32);
                    (place as usize % BINS, place.fract())
                })
            })
            .collect();
        let half = notes.size() / 2;
        Self {
            rate,
            samples: vec![0.0; half].into(),
            first: -(half as i64),
            before: vec![0.0; hits.size() / 2],
            spectrum: vec![0.0; notes.size() / 2],
            level: 0.0,
            notes,
            hits,
            bins,
            step: 0,
            chroma: Vec::new(),
            flux: Vec::new(),
        }
    }

    pub fn push(&mut self, samples: &[f32]) {
        self.samples.extend(samples);
        while self.advance() {}
    }

    /// Describes one more moment, once enough sound follows it.
    fn advance(&mut self) -> bool {
        let center = (self.step as f64 * STRIKE * self.rate).round() as i64;
        let half = (self.notes.size() / 2) as i64;
        if center + half > self.first + self.samples.len() as i64 {
            return false;
        }
        let from = |size: usize| (center - size as i64 / 2 - self.first) as usize;
        if self.step.is_multiple_of(FINE) {
            let start = from(self.notes.size());
            let spectrum = &mut self.spectrum;
            self.notes
                .magnitudes(self.samples.range(start..).copied(), |bin, value| {
                    spectrum[bin] = value;
                });
            let read = || self.bins.iter().zip(&*spectrum);
            let top = read()
                .filter(|(bin, _)| bin.is_some())
                .fold(0.0, |top, (_, value)| f32::max(top, *value));
            let mut chroma = [0.0; BINS];
            if top > SILENCE {
                // Relative to this moment, so the volume of the player does not matter.
                let scale = DEPTH / top;
                for (bin, value) in read() {
                    if let Some((place, part)) = *bin {
                        // Quiet notes count nearly as much as loud ones.
                        let value = (1.0 + scale * value).ln();
                        chroma[place] += value * (1.0 - part);
                        chroma[(place + 1) % BINS] += value * part;
                    }
                }
            }
            // Noise and drums raise every bin.
            let mut sorted = chroma;
            sorted.sort_by(f32::total_cmp);
            let base = sorted[BINS / 2];
            chroma.iter_mut().for_each(|v| *v = (*v - base).max(0.0));
            normalize(&mut chroma, 0.5);
            self.chroma.push(chroma);
        }
        let start = from(self.hits.size());
        let spectrum = &mut self.spectrum;
        let mut top = 0.0;
        self.hits
            .magnitudes(self.samples.range(start..).copied(), |bin, value| {
                spectrum[bin] = value;
                top = f32::max(top, value);
            });
        self.level = top.max(self.level * FADE).max(SILENCE);
        let scale = HITS / self.level;
        let mut flux = 0.0;
        for (before, value) in self.before.iter_mut().zip(spectrum) {
            // Compare at the same level, or a fading level would look like struck notes.
            flux += ((1.0 + scale * *value) / (1.0 + scale * *before))
                .ln()
                .max(0.0);
            *before = *value;
        }
        self.flux.push(flux / self.before.len() as f32);
        self.step += 1;
        let next = (self.step as f64 * STRIKE * self.rate).round() as i64;
        let unused = (next - half - self.first).max(0) as usize;
        self.samples.drain(..unused.min(self.samples.len()));
        self.first += unused as i64;
        true
    }

    pub fn finish(mut self) -> Heard {
        self.push(&vec![0.0; self.notes.size() / 2]);
        let strikes = relative(&self.flux);
        Heard {
            chroma: self.chroma,
            strikes,
        }
    }
}

/// Thirds of a semitone above C.
pub(super) fn third(hertz: f32) -> f32 {
    ((hertz / 440.0).log2() * 12.0 + 69.0) * 3.0
}

/// Peaks above the local average, on a scale where the strongest ones nearby reach 1.
fn relative(flux: &[f32]) -> Vec<f32> {
    let around = (0.4 / STRIKE) as usize;
    let mut sums = vec![0.0_f64];
    sums.extend(flux.iter().scan(0.0, |sum, value| {
        *sum += f64::from(*value);
        Some(*sum)
    }));
    let raised: Vec<f32> = (0..flux.len())
        .map(|i| {
            let (from, to) = (i.saturating_sub(around), (i + around).min(flux.len()));
            let mean = ((sums[to] - sums[from]) / (to - from) as f64) as f32;
            (flux[i] - 1.2 * mean).max(0.0)
        })
        .collect();
    let wide = 5 * around;
    // The strongest peak of each stretch, then of its neighbors.
    let peaks: Vec<f32> = raised
        .chunks(wide)
        .map(|part| part.iter().copied().fold(0.0, f32::max))
        .collect();
    raised
        .iter()
        .enumerate()
        .map(|(i, value)| {
            let at = i / wide;
            let near = &peaks[at.saturating_sub(1)..(at + 2).min(peaks.len())];
            let top = near.iter().copied().fold(0.02, f32::max);
            (value / top).sqrt()
        })
        .collect()
}
