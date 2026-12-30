//! Find the way through both descriptions that costs the least, first roughly and then closely.
use crate::music::ValidationError;

use super::{BINS, Chroma, FINE, FRAME, Heard, dot, normalize, rotated, score::Expected};

/// Longest sound that is matched, in seconds.
const LONGEST: f64 = 45.0 * 60.0;
/// Compared pairs in one search.
const PAIRS: usize = 16_000_000;
/// Cost of standing still, of the even pace, and of moving two or three steps at once.
const PACE: [f32; 4] = [0.5, 0.0, 0.12, 0.4];
/// Cost of leaving out part of the recording, in seconds of badly fitting music. Distorted or
/// crowded passages fit badly even in their right place, so leaving them must not pay off.
const GAP: f64 = 10.0;
/// Leaving out part of the score costs this much more than its usual fit.
const LEFT_OUT: f32 = 0.2;
/// Marks a step that comes back from a part that was left out.
const RETURNS: u32 = 1 << 30;
/// Marks a part that was already left out one moment earlier.
const STAYS: u32 = 1 << 31;

/// One stretch of time.
#[derive(Clone, Copy)]
struct Moment {
    chroma: Chroma,
    strike: f32,
}

impl Moment {
    fn cost(&self, other: &Self) -> f32 {
        let sound = |moment: &Self| moment.chroma.iter().any(|value| *value > 0.0);
        let notes = match (sound(self), sound(other)) {
            (true, true) => 1.0 - dot(&self.chroma, &other.chroma),
            (false, false) => 0.15,
            _ => 0.6,
        };
        notes + 0.4 * (self.strike - other.strike).abs()
    }
}

fn blocks(chroma: &[Chroma], strikes: &[f32], size: usize) -> Vec<Moment> {
    chroma
        .chunks(size)
        .enumerate()
        .map(|(index, part)| {
            let mut sum = [0.0; BINS];
            for frame in part {
                sum.iter_mut().zip(frame).for_each(|(sum, v)| *sum += v);
            }
            normalize(&mut sum, 0.2 * part.len() as f32);
            let from = (index * size).min(strikes.len());
            let to = ((index + 1) * size).min(strikes.len());
            Moment {
                chroma: sum,
                strike: strikes[from..to].iter().copied().fold(0.0, f32::max),
            }
        })
        .collect()
}

/// Struck notes of the score for each frame, spread a little so near misses still count.
pub(super) fn expected_strikes(expected: &Expected) -> Vec<f32> {
    let mut result = vec![0.0_f32; expected.chroma.len()];
    for strike in &expected.strikes {
        let at = (strike.seconds / FRAME).round() as usize;
        let near = [(at.wrapping_sub(1), 0.5), (at, 1.0), (at + 1, 0.5)];
        for (at, part) in near {
            if let Some(value) = result.get_mut(at) {
                *value = value.max((strike.weight / 1.2).min(1.0) * part);
            }
        }
    }
    result
}

pub(super) fn heard_strikes(heard: &Heard) -> Vec<f32> {
    (0..heard.chroma.len())
        .map(|frame| {
            let center = frame * FINE;
            let range = center.saturating_sub(FINE)..(center + FINE + 1).min(heard.strikes.len());
            heard.strikes[range].iter().copied().fold(0.0, f32::max)
        })
        .collect()
}

/// Frames in one block, so a search compares at most `pairs`.
fn size(expected: &Expected, heard: &Heard, pairs: usize, least: usize) -> usize {
    let all = expected.chroma.len() as f64 * heard.chroma.len() as f64;
    ((all / pairs as f64).sqrt().ceil() as usize).max(least)
}

/// The rotation of the pitch that fits best, and its mean cost. A rough look is enough.
pub(super) fn key(expected: &Expected, heard: &Heard) -> Result<(usize, f32), ValidationError> {
    let longest = heard.seconds().max(expected.chroma.len() as f64 * FRAME);
    if longest > LONGEST {
        return Err(ValidationError(
            "The song or its recording is longer than 45 minutes.".into(),
        ));
    }
    let rough = size(expected, heard, 400_000, 10);
    let score = blocks(&expected.chroma, &expected_strikes(expected), rough);
    let sound = blocks(&heard.chroma, &heard_strikes(heard), rough);
    let seconds = rough as f64 * FRAME;
    let all = vec![(0, sound.len()); score.len()];
    let average = |moments: &[Moment]| {
        let mut sum = [0.0; BINS];
        for moment in moments {
            let part = moment.chroma.iter().map(|v| v / moments.len() as f32);
            sum.iter_mut().zip(part).for_each(|(sum, v)| *sum += v);
        }
        sum
    };
    let anywhere = average(&sound);
    let tries: Vec<(f32, f32)> = (0..BINS)
        .map(|rotation| {
            let turned = turn(&score, rotation);
            let total = search(&turned, &sound, &all, seconds, 1.0, None);
            // A wrong key can fit everywhere a little, because a power chord often sounds like
            // its other note. The right one fits its own place better than the song on average.
            let chance = dot(&average(&turned), &anywhere);
            // Bands tune down a little, seldom a lot.
            let semitones = rotation.min(BINS - rotation) as f32 / 3.0;
            (total, total + chance + 0.004 * semitones)
        })
        .collect();
    // The neighbors, a third of a semitone away, show where the middle of the key is.
    let value = |rotation: usize| {
        let near = tries[(rotation + 1) % BINS].1 + tries[(rotation + BINS - 1) % BINS].1;
        tries[rotation].1 + 0.5 * near
    };
    let best = (0..BINS)
        .min_by(|a, b| value(*a).total_cmp(&value(*b)))
        .unwrap_or(0);
    Ok((best, tries[best].0))
}

/// The frame of the recording for each frame of the score. `usual` is the cost from [`key`].
pub(super) fn find(expected: &Expected, heard: &Heard, usual: f32) -> Vec<usize> {
    let left_out = usual + LEFT_OUT;
    let score_strikes = expected_strikes(expected);
    let heard_strikes = heard_strikes(heard);
    let coarse = size(expected, heard, PAIRS, 5);
    let score = blocks(&expected.chroma, &score_strikes, coarse);
    let sound = blocks(&heard.chroma, &heard_strikes, coarse);
    let all = vec![(0, sound.len()); score.len()];
    let seconds = coarse as f64 * FRAME;
    let mut path = Vec::new();
    search(&score, &sound, &all, seconds, left_out, Some(&mut path));

    let score = blocks(&expected.chroma, &score_strikes, 1);
    let sound = blocks(&heard.chroma, &heard_strikes, 1);
    let reach = coarse * 6;
    let ranges: Vec<_> = (0..score.len())
        .map(|frame| {
            let center = path[(frame / coarse).min(path.len() - 1)] * coarse + frame % coarse;
            let from = center.saturating_sub(reach).min(sound.len() - 1);
            (from, (center + reach).clamp(from + 1, sound.len()))
        })
        .collect();
    let mut fine = Vec::new();
    search(&score, &sound, &ranges, FRAME, left_out, Some(&mut fine));
    fine
}

fn turn(moments: &[Moment], rotation: usize) -> Vec<Moment> {
    moments
        .iter()
        .map(|moment| Moment {
            chroma: rotated(&moment.chroma, rotation),
            strike: moment.strike,
        })
        .collect()
}

/// Returns the mean cost for each moment of the score. The recording may start and end freely.
/// `ranges` limits the moments of the recording for each one of the score.
fn search(
    score: &[Moment],
    sound: &[Moment],
    ranges: &[(usize, usize)],
    seconds: f64,
    left_out: f32,
    path: Option<&mut Vec<usize>>,
) -> f32 {
    let gap = (GAP / seconds) as f32 * 0.5;
    let mut origins: Vec<Vec<u32>> = Vec::new();
    let mut before: Vec<f32> = Vec::new();
    // Costs while the score goes on without the recording.
    let mut without: Vec<f32> = Vec::new();
    let mut last = (0, 0);
    for (i, &(from, to)) in ranges.iter().enumerate() {
        let costs: Vec<f32> = sound[from..to].iter().map(|m| score[i].cost(m)).collect();
        if i == 0 {
            without = vec![f32::INFINITY; to - from];
            before = costs;
            last = (from, to);
            continue;
        }
        let mut now = Vec::with_capacity(to - from);
        let mut origin = Vec::with_capacity(if path.is_some() { to - from } else { 0 });
        let earlier = |j: usize| {
            if (last.0..last.1).contains(&j) {
                before[j - last.0]
            } else {
                f32::INFINITY
            }
        };
        let missing = |j: usize| {
            if (last.0..last.1).contains(&j) {
                without[j - last.0]
            } else {
                f32::INFINITY
            }
        };
        let mut gone = Vec::with_capacity(to - from);
        // The best place so far to leave the recording and continue later.
        let mut leave = (f32::INFINITY, 0);
        let mut seen = last.0;
        for j in from..to {
            let cost = costs[j - from];
            while seen + PACE.len() <= j && seen < last.1 {
                let value = earlier(seen);
                if value < leave.0 {
                    leave = (value, seen);
                }
                seen += 1;
            }
            let mut best = (leave.0 + gap + cost, leave.1);
            for (steps, pace) in PACE.iter().enumerate().take(j + 1) {
                let cost = match steps {
                    0 | 1 => cost,
                    // What is passed over has to fit as well.
                    _ if j > from => 0.5 * (cost + costs[j - 1 - from]),
                    _ => cost,
                };
                let value = earlier(j - steps) + pace + cost;
                if value < best.0 {
                    best = (value, j - steps);
                }
            }
            let mut code = best.1 as u32;
            if j > 0 && missing(j - 1) + cost < best.0 {
                best.0 = missing(j - 1) + cost;
                code = (j - 1) as u32 | RETURNS;
            }
            let (stays, leaves) = (missing(j), earlier(j) + gap);
            gone.push(stays.min(leaves) + left_out);
            if stays < leaves {
                code |= STAYS;
            }
            now.push(best.0);
            if path.is_some() {
                origin.push(code);
            }
        }
        if path.is_some() {
            origins.push(origin);
        }
        before = now;
        without = gone;
        last = (from, to);
    }
    let (end, total) = before
        .iter()
        .enumerate()
        .min_by(|a, b| a.1.total_cmp(b.1))
        .map_or((0, f32::INFINITY), |(at, total)| (at + last.0, *total));
    if let Some(path) = path {
        path.push(end);
        let mut at = end;
        let mut absent = false;
        for (origin, range) in origins.iter().zip(&ranges[1..]).rev() {
            let code = origin[at - range.0];
            if absent {
                absent = code & STAYS != 0;
            } else {
                at = (code & (RETURNS - 1)) as usize;
                absent = code & RETURNS != 0;
            }
            path.push(at);
        }
        path.reverse();
    }
    total / score.len() as f32
}
