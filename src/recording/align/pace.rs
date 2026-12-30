//! Place whole measures together, because a band keeps a steady pace.
use super::{
    BINS, Chroma, FRAME, Heard, dot,
    path::{expected_strikes, heard_strikes},
    score::Expected,
};

/// Farthest move of a measure in one round, in frames.
const REACH: usize = 50;
/// A change of pace of this share costs as much as one unit of `STIFF`.
const EASY: f64 = 0.03;
const STIFF: f32 = 0.04;
/// Beyond this cost the recording was cut or paused.
const CUT: f32 = 1.5;
const SKIP: usize = 2;

/// `starts` holds the start of each measure and the end, in seconds of the score.
/// Returns the same points in seconds of the recording.
pub(super) fn place(
    expected: &Expected,
    heard: &Heard,
    starts: &[f64],
    path: &[usize],
) -> Vec<f64> {
    let view = View {
        score: &expected.chroma,
        sound: &heard.chroma,
        score_strikes: &expected_strikes(expected),
        heard_strikes: &heard_strikes(heard),
    };
    let mut times: Vec<f64> = starts
        .iter()
        .map(|start| {
            let at = ((start / FRAME).round() as usize).min(path.len() - 1);
            path[at] as f64 * FRAME
        })
        .collect();
    for round in 0..3 {
        let near = [8, 4, 3][round];
        let paces = paces(starts, &times, near);
        // Start from the pace of the neighbors, so one bad measure cannot hold itself in place.
        let centers = settle(starts, &times, near);
        times = view.search(starts, &centers, &paces);
    }
    times
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(1.0)
}

/// Seconds of the recording for one second of the score, for each measure.
pub(super) fn paces(starts: &[f64], times: &[f64], near: usize) -> Vec<f64> {
    (0..starts.len() - 1)
        .map(|index| {
            let from = index.saturating_sub(near);
            let to = (index + near + 1).min(starts.len() - 1);
            let mut slopes = Vec::new();
            for a in from..to {
                // Short spans, so few of them cross a jump.
                for b in a + (near / 4).max(1)..=(a + near / 2).min(to) {
                    slopes.push((times[b] - times[a]) / (starts[b] - starts[a]).max(1e-3));
                }
            }
            median(slopes).clamp(0.3, 3.0)
        })
        .collect()
}

fn settle(starts: &[f64], times: &[f64], near: usize) -> Vec<f64> {
    let paces = paces(starts, times, near);
    (0..starts.len())
        .map(|index| {
            let pace = paces[index.min(paces.len() - 1)];
            let from = index.saturating_sub(near / 2);
            let to = (index + near / 2 + 1).min(starts.len());
            let guesses: Vec<f64> = (from..to)
                .map(|other| times[other] + (starts[index] - starts[other]) * pace)
                .collect();
            // Where the recording jumps, only the measures on the same side count.
            let own = times[index];
            let alike: Vec<f64> = guesses
                .iter()
                .copied()
                .filter(|guess| (guess - own).abs() < 0.8)
                .collect();
            median(if alike.len() >= 3 { alike } else { guesses })
        })
        .collect()
}

struct View<'a> {
    score: &'a [Chroma],
    sound: &'a [Chroma],
    score_strikes: &'a [f32],
    heard_strikes: &'a [f32],
}

impl View<'_> {
    fn search(&self, starts: &[f64], centers: &[f64], paces: &[f64]) -> Vec<f64> {
        let count = 2 * REACH + 1;
        let frame = |index: usize, step: usize| {
            (centers[index] / FRAME).round() as isize + step as isize - REACH as isize
        };
        let mut before = vec![0.0_f32; count];
        let mut origins = Vec::with_capacity(paces.len());
        for (index, pace) in paces.iter().enumerate() {
            let from = (starts[index] / FRAME).round() as usize;
            let to =
                ((starts[index + 1] / FRAME).round() as usize).clamp(from + 1, self.score.len());
            let grid = Grid::new(self, from, to, frame(index, 0), frame(index + 1, count - 1));
            let usual = pace * (to - from) as f64;
            let mut now = vec![f32::NEG_INFINITY; count];
            let mut origin = vec![0; count];
            for (b, (now, origin)) in now.iter_mut().zip(&mut origin).enumerate() {
                let end = frame(index + 1, b);
                for (a, before) in before.iter().enumerate() {
                    let start = frame(index, a);
                    let length = end - start;
                    if length < 2 {
                        continue;
                    }
                    let change = (length as f64 / usual).ln() / EASY;
                    let price = (STIFF * (change * change) as f32).min(CUT);
                    if before - price + grid.most <= *now {
                        continue;
                    }
                    let mut fit = grid.fit(start, length);
                    if price == CUT {
                        // The measure may also play as usual before or after the jump.
                        let usual = usual.round() as isize;
                        fit = fit
                            .max(grid.fit(start, usual))
                            .max(grid.fit(end - usual, usual));
                    }
                    let value = before - price + fit;
                    if value > *now {
                        (*now, *origin) = (value, a);
                    }
                }
            }
            // A measure can always follow at the usual pace.
            for (b, value) in now.iter_mut().enumerate() {
                if *value == f32::NEG_INFINITY {
                    (*value, origin[b]) = (before[b] - CUT, b);
                }
            }
            before = now;
            origins.push(origin);
        }
        let mut at = (0..count)
            .max_by(|a, b| before[*a].total_cmp(&before[*b]))
            .unwrap_or(REACH);
        let mut times = vec![frame(paces.len(), at) as f64 * FRAME];
        for (index, origin) in origins.iter().enumerate().rev() {
            at = origin[at];
            times.push(frame(index, at) as f64 * FRAME);
        }
        times.reverse();
        times
    }
}

/// How well each moment of one measure fits each moment of the recording.
struct Grid {
    values: Vec<f32>,
    /// Best sum any place could reach.
    most: f32,
    first: isize,
    width: usize,
    frames: usize,
}

impl Grid {
    fn new(view: &View<'_>, from: usize, to: usize, first: isize, last: isize) -> Self {
        let width = (last - first).max(0) as usize + 1;
        let share = (SKIP as f64 * FRAME) as f32;
        let mut values = Vec::with_capacity((to - from).div_ceil(SKIP) * width);
        let mut most = 0.0;
        for frame in (from..to).step_by(SKIP) {
            let score = &view.score[frame];
            let quiet = *score == [0.0; BINS];
            // Struck notes between two looked-at frames still count.
            let strike = view.score_strikes[frame..(frame + SKIP).min(to)]
                .iter()
                .copied()
                .fold(0.0, f32::max);
            let mut top = f32::NEG_INFINITY;
            for column in 0..width {
                let at = usize::try_from(first + column as isize).ok();
                let value = at
                    .and_then(|at| Some((view.sound.get(at)?, view.heard_strikes[at])))
                    .map_or(-0.5, |(sound, heard)| {
                        let notes = if quiet { 0.4 } else { dot(score, sound) };
                        notes - 0.5 * (strike - heard).abs()
                    });
                top = f32::max(top, value);
                values.push(value * share);
            }
            most += top * share;
        }
        Self {
            values,
            most,
            first,
            width,
            frames: to - from,
        }
    }

    fn fit(&self, start: isize, length: isize) -> f32 {
        let step = length as f32 * SKIP as f32 / self.frames as f32;
        let from = (start - self.first) as f32 + 0.5;
        self.values
            .chunks_exact(self.width)
            .enumerate()
            .map(|(row, values)| {
                let at = (from + row as f32 * step).max(0.0) as usize;
                values[at.min(self.width - 1)]
            })
            .sum()
    }
}
