//! Find parts that a score writes in another key than the rest.
use crate::{audio::sequence::Sequence, music::Song};

use super::{BINS, FRAME, Heard, dot, rotated, score::chroma};

/// Another key must fit this much better.
const BETTER: f32 = 0.05;
/// The same for the next third of a semitone.
const FINER: f32 = 0.005;
/// Seconds of notes that a part needs before it can speak for itself.
const ENOUGH: f64 = 10.0;

/// Corrects the rotation of each track along a first path. Returns whether one changed.
pub(super) fn correct(
    song: &Song,
    sequence: &Sequence,
    heard: &Heard,
    path: &[usize],
    rotations: &mut [usize],
) -> bool {
    let mut changed = false;
    for (track, rotation) in rotations.iter_mut().enumerate() {
        let part = chroma(song, sequence, |other| (other == track).then_some(0));
        let mut fits = [0.0_f32; BINS];
        let mut count = 0;
        for (frame, at) in part.iter().zip(path).step_by(5) {
            if *frame == [0.0; BINS] {
                continue;
            }
            count += 1;
            for (turn, fit) in fits.iter_mut().enumerate() {
                *fit += dot(&rotated(frame, turn), &heard.chroma[*at]);
            }
        }
        if f64::from(count) * 5.0 * FRAME < ENOUGH {
            continue;
        }
        let best = (0..BINS)
            .max_by(|a, b| fits[*a].total_cmp(&fits[*b]))
            .unwrap_or(*rotation);
        // A neighbor is only a finer reading of the same key.
        let near = [1, BINS - 1].contains(&((best + BINS - *rotation) % BINS));
        let needed = if near { FINER } else { BETTER };
        if fits[best] - fits[*rotation] > needed * count as f32 {
            *rotation = best;
            changed = true;
        }
    }
    changed
}
