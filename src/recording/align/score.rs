//! What a recording of the score should sound like, at the authored tempo.
use crate::{
    audio::{bank::Preset, sequence::Sequence},
    music::Song,
};

use super::{
    BINS, Chroma, FRAME,
    listen::{HIGH, LOW, third},
    normalize,
};

/// A moment where at least one note starts.
#[derive(Clone, Copy, Debug)]
pub(super) struct Strike {
    pub seconds: f64,
    pub weight: f32,
}

pub(super) struct Expected {
    pub chroma: Vec<Chroma>,
    pub strikes: Vec<Strike>,
}

impl Expected {
    /// `rotations` moves each track by thirds of a semitone.
    pub fn new(song: &Song, sequence: &Sequence, rotations: &[usize]) -> Self {
        let mut strikes: Vec<Strike> = Vec::new();
        let mut notes: Vec<_> = sequence.notes.iter().collect();
        notes.sort_by(|a, b| a.on.total_cmp(&b.on));
        for note in notes {
            let strength = f32::from(note.velocity) / 127.0;
            match strikes.last_mut() {
                Some(last) if note.on - last.seconds < 0.012 => last.weight += strength,
                _ => strikes.push(Strike {
                    seconds: note.on,
                    weight: strength,
                }),
            }
        }
        for strike in &mut strikes {
            strike.weight = strike.weight.min(4.0).sqrt();
        }
        let chroma = chroma(song, sequence, |track| Some(rotations[track]));
        Self { chroma, strikes }
    }
}

/// The ringing notes of the tracks that get a rotation. Drums have none.
pub(super) fn chroma(
    song: &Song,
    sequence: &Sequence,
    rotation: impl Fn(usize) -> Option<usize>,
) -> Vec<Chroma> {
    let frames = (sequence.end_seconds() / FRAME).ceil() as usize + 1;
    let mut chroma = vec![[0.0; BINS]; frames];
    let rotations: Vec<_> = song
        .tracks
        .iter()
        .enumerate()
        .map(|(index, track)| {
            let drums = Preset::for_track(track, 27).bank == 128;
            if drums { None } else { rotation(index) }
        })
        .collect();
    for note in &sequence.notes {
        let Some(rotation) = rotations[note.track] else {
            continue;
        };
        let partials = partials(note.key);
        let from = (note.on / FRAME).round() as usize;
        let to = ((note.off / FRAME).round() as usize).max(from + 2);
        let strength = (f32::from(note.velocity) / 127.0).sqrt();
        for (age, frame) in chroma.iter_mut().take(to).skip(from).enumerate() {
            let level = strength * (-(age as f32) * FRAME as f32 / 1.5).exp();
            for &(bin, weight) in &partials {
                frame[(bin + rotation) % BINS] += level * weight;
            }
        }
    }
    chroma.iter_mut().for_each(|c| normalize(c, 1e-3));
    chroma
}

/// The overtones that a listener reads, with their strength.
fn partials(key: u8) -> Vec<(usize, f32)> {
    let base = 440.0 * ((f32::from(key) - 69.0) / 12.0).exp2();
    let audible = (1..=10).filter(|n| (LOW..HIGH).contains(&(base * *n as f32)));
    let mut result = Vec::new();
    for n in audible {
        let center = third(base * n as f32).round() as i32;
        let weight = 0.8_f32.powi(n - 1);
        for (offset, part) in [(-1, 0.4), (0, 1.0), (1, 0.4)] {
            let bin = (center + offset).rem_euclid(BINS as i32) as usize;
            result.push((bin, weight * part));
        }
    }
    result
}
