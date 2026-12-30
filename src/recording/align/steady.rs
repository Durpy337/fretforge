//! Keep a recording that was played to a click on its even pace, where the sound allows it.
//!
//! Quiet, repeating or fading music can fit almost anywhere, so the measures there wander. Long
//! stretches that are exactly even show the click, and continue into such passages.
use super::{
    BINS, Bar, FRAME, Heard, dot,
    path::{expected_strikes, heard_strikes},
    score::Expected,
};

/// Farthest distance of a measure from an even line, in seconds.
const TIGHT: f64 = 0.013;
/// Measures in a row on one line that show a click. People do not play this evenly.
const LEAST: usize = 12;
/// The line may fit this much worse than what was found.
const MARGIN: f32 = 0.02;
/// The same where what was found is doubtful, and where its pace is unlikely as well.
const DOUBTFUL: f32 = 0.12;
const UNLIKELY: f32 = 0.35;
/// Sure measures on both sides of an unsure one that vouch for it.
const WITNESSES: usize = 4;
/// Confidence of a measure that others vouch for.
const VOUCHED: f32 = 0.6;

/// Seconds of the recording for the seconds of the score.
#[derive(Clone, Copy)]
struct Line {
    slope: f64,
    base: f64,
}

impl Line {
    /// The line with the least squared distance from the points.
    fn through(starts: &[f64], times: &[f64]) -> Self {
        let count = starts.len() as f64;
        let mean = |values: &[f64]| values.iter().sum::<f64>() / count;
        let (x, y) = (mean(starts), mean(times));
        let (mut both, mut own) = (0.0, 0.0);
        for (start, time) in starts.iter().zip(times) {
            both += (start - x) * (time - y);
            own += (start - x) * (start - x);
        }
        let slope = both / own.max(1e-9);
        Self {
            slope,
            base: y - slope * x,
        }
    }

    fn at(self, start: f64) -> f64 {
        self.base + self.slope * start
    }
}

struct Run {
    /// First and last measure.
    first: usize,
    last: usize,
    line: Line,
    /// Stretches with one number continue each other.
    number: usize,
}

/// Even stretches, in order.
fn runs(starts: &[f64], bars: &[Bar]) -> Vec<Run> {
    let times: Vec<f64> = bars.iter().map(|bar| bar.seconds).collect();
    let mut runs: Vec<Run> = Vec::new();
    let mut first = 0;
    while first + LEAST <= times.len() {
        let mut found = None;
        for last in first + LEAST - 1..times.len() {
            let line = Line::through(&starts[first..=last], &times[first..=last]);
            let even = (first..=last).all(|i| (line.at(starts[i]) - times[i]).abs() < TIGHT);
            if !even || !(0.8..1.25).contains(&line.slope) {
                break;
            }
            let same = runs.last().filter(|run| {
                let away = |i: usize| (run.line.at(starts[i]) - line.at(starts[i])).abs();
                away(run.last) < TIGHT && away(first) < TIGHT
            });
            let number = same.map_or(runs.len(), |run| run.number);
            found = Some(Run {
                first,
                last,
                line,
                number,
            });
        }
        let sure = |run: &Run| {
            let sure = bars[run.first..=run.last].iter().filter(|b| !b.doubtful());
            sure.count() * 2 > run.last - run.first
        };
        match found.filter(sure) {
            Some(run) => {
                first = run.last + 1;
                runs.push(run);
            }
            None => first += 1,
        }
    }
    runs
}

/// The start of each measure in the recording, with the even stretches made longer.
pub(super) struct Settled {
    pub times: Vec<f64>,
    /// The number of the even stretch that each measure belongs to.
    owners: Vec<Option<usize>>,
}

impl Settled {
    /// A click that goes on unchanged after an unclear passage also ran during it.
    pub fn vouch(&self, bars: &mut [Bar]) {
        let sure: Vec<Option<usize>> = bars
            .iter()
            .zip(&self.owners)
            .map(|(bar, owner)| owner.filter(|_| !bar.doubtful()))
            .collect();
        for (index, bar) in bars.iter_mut().enumerate() {
            let Some(owner) = self.owners[index] else {
                continue;
            };
            let count = |side: &[Option<usize>]| side.iter().filter(|s| **s == Some(owner)).count();
            if count(&sure[..index]) >= WITNESSES && count(&sure[index + 1..]) >= WITNESSES {
                bar.confidence = bar.confidence.max(VOUCHED);
            }
        }
    }
}

pub(super) fn settle(expected: &Expected, heard: &Heard, starts: &[f64], bars: &[Bar]) -> Settled {
    let view = View {
        expected,
        heard,
        strikes: expected_strikes(expected),
        hits: heard_strikes(heard),
        starts,
    };
    let runs = runs(starts, bars);
    let mut times: Vec<f64> = bars.iter().map(|bar| bar.seconds).collect();
    for run in &runs {
        for index in run.first..=run.last {
            times[index] = run.line.at(starts[index]);
        }
    }
    let mut owners = vec![None; bars.len()];
    for run in &runs {
        owners[run.first..=run.last].fill(Some(run.number));
    }
    for run in &runs {
        let after = run.last + 1..bars.len();
        let before = (0..run.first).rev();
        view.extend(run, after, bars, &mut owners, &mut times);
        view.extend(run, before, bars, &mut owners, &mut times);
    }
    for index in 1..times.len() {
        times[index] = times[index].max(times[index - 1] + FRAME);
    }
    Settled { times, owners }
}

struct View<'a> {
    expected: &'a Expected,
    heard: &'a Heard,
    strikes: Vec<f32>,
    hits: Vec<f32>,
    starts: &'a [f64],
}

impl View<'_> {
    /// Moves one measure after the other onto the line, until the sound speaks against it.
    fn extend(
        &self,
        run: &Run,
        measures: impl Iterator<Item = usize>,
        bars: &[Bar],
        owners: &mut [Option<usize>],
        times: &mut [f64],
    ) {
        let line = run.line;
        for index in measures {
            if owners[index].is_some() {
                break;
            }
            let near = index.saturating_sub(1)..=(index + 1).min(bars.len() - 1);
            let doubtful = near.filter(|i| bars[*i].doubtful()).count() >= 2;
            let place = line.at(self.starts[index]);
            // Where the sound ends before the score, the rest was found squeezed into it.
            let squeezed = if index > run.last {
                bars[index].seconds <= times[index - 1]
            } else {
                bars[index].seconds >= times[index + 1]
            };
            let away = (place - bars[index].seconds).abs() >= TIGHT;
            if away && !(squeezed && doubtful) {
                let (from, to) = (index.saturating_sub(2), (index + 2).min(bars.len() - 1));
                let even = self.fit(from, to, |i| line.at(self.starts[i]));
                let found = self.fit(from, to, |i| bars[i].seconds);
                let unlikely = (from..to).any(|i| {
                    let played = bars[i + 1].seconds - bars[i].seconds;
                    let pace = played / (self.starts[i + 1] - self.starts[i]);
                    !(0.8..1.25).contains(&(pace / line.slope))
                });
                let margin = match (doubtful, unlikely) {
                    (false, _) => MARGIN,
                    (true, false) => DOUBTFUL,
                    (true, true) => UNLIKELY,
                };
                if even < found - margin {
                    break;
                }
            }
            owners[index] = Some(run.number);
            times[index] = place;
        }
    }

    /// How well the measures between two points fit when they start at `place`.
    fn fit(&self, from: usize, to: usize, place: impl Fn(usize) -> f64) -> f32 {
        let (mut notes, mut count) = (0.0, 0);
        let (mut both, mut own, mut other) = (0.0, 0.0, 0.0);
        for index in from..to {
            let (start, end) = (self.starts[index], self.starts[index + 1]);
            let (at, until) = (place(index), place(index + 1));
            let last = ((end / FRAME) as usize).min(self.strikes.len());
            for frame in (start / FRAME) as usize..last {
                let part = (frame as f64 * FRAME - start) / (end - start);
                let time = ((at + part * (until - at)) / FRAME).round();
                let score = &self.expected.chroma[frame];
                // Outside the recording nothing speaks for or against the place.
                let sound = (time >= 0.0)
                    .then(|| self.heard.chroma.get(time as usize))
                    .flatten();
                if *score != [0.0; BINS] {
                    count += 1;
                    notes += sound.map_or(0.4, |sound| dot(score, sound));
                }
                if sound.is_some() {
                    let (strike, hit) = (self.strikes[frame], self.hits[time as usize]);
                    both += strike * hit;
                    own += strike * strike;
                    other += hit * hit;
                }
            }
        }
        notes / count.max(1) as f32 + both / (own * other).sqrt().max(0.01)
    }
}
