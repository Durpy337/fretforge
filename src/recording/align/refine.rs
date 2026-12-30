//! Move each measure onto its struck notes and judge the result.
use super::{BINS, Bar, FRAME, Heard, STRIKE, dot, pace::paces, score::Expected};

/// The surrounding measures fit this much better in place than a moment earlier or later.
const CLEAR: f32 = 0.12;
/// Farthest move, in steps of a struck note.
const REACH: isize = 8;

pub(super) fn bars(expected: &Expected, heard: &Heard, starts: &[f64], times: &[f64]) -> Vec<Bar> {
    let lines = lines(starts, times);
    let fits = fits(expected, heard, starts, &lines);
    let moved: Vec<f64> = lines
        .iter()
        .zip(smooth(&fits, &lines))
        .map(|(line, step)| line.at + step as f64 * STRIKE)
        .collect();
    judge(expected, heard, starts, &moved)
}

fn lines(starts: &[f64], times: &[f64]) -> Vec<Line> {
    (0..starts.len())
        .map(|index| {
            let (from, to) = (index.saturating_sub(1), (index + 1).min(starts.len() - 1));
            Line {
                at: times[index],
                slope: (times[to] - times[from]) / (starts[to] - starts[from]).max(1e-3),
            }
        })
        .collect()
}

/// How well the struck notes near each start agree with every small move.
fn fits(expected: &Expected, heard: &Heard, starts: &[f64], lines: &[Line]) -> Vec<Vec<f32>> {
    starts
        .iter()
        .zip(lines)
        .enumerate()
        .map(|(index, (&start, line))| {
            let from = starts[index.saturating_sub(1)];
            let to = starts[(index + 1).min(starts.len() - 1)];
            strike_fit(expected, heard, line, from, start, to)
        })
        .collect()
}

/// Rates the start of each measure in the recording.
pub(super) fn judge(expected: &Expected, heard: &Heard, starts: &[f64], times: &[f64]) -> Vec<Bar> {
    let mut bars: Vec<Bar> = times
        .iter()
        .enumerate()
        .map(|(occurrence, seconds)| Bar {
            occurrence,
            seconds: *seconds,
            confidence: 0.0,
        })
        .collect();
    let fits = fits(expected, heard, starts, &lines(starts, times));
    let gains: Vec<f32> = (0..starts.len() - 1)
        .map(|index| gain(expected, heard, starts, &bars, index))
        .collect();
    let paces = paces(starts, times, 4);
    for index in 0..bars.len() {
        let near = [index.checked_sub(1), Some(index)];
        let near = near.into_iter().flatten().filter_map(|i| gains.get(i));
        let sound = near.copied().fold(1.0, f32::min) / 0.2;
        let sound = sound.max(contrast(expected, heard, starts, &bars, index) / CLEAR);
        let fit = &fits[index];
        let top = fit[REACH as usize];
        let mean = fit.iter().sum::<f32>() / fit.len() as f32;
        // A clear peak stands well above the other moves.
        let peak = ((top - mean) / 0.1).clamp(0.0, 1.0);
        // Next to a cut or a sudden change of pace, a person should look.
        let odd = (index.saturating_sub(3)..(index + 3).min(starts.len() - 1)).any(|i| {
            let pace = (bars[i + 1].seconds - bars[i].seconds) / (starts[i + 1] - starts[i]);
            !(0.8..1.25).contains(&(pace / paces[i]))
        });
        let steady = if odd { 0.4 } else { 1.0 };
        bars[index].confidence = steady * sound.clamp(0.0, 1.0) * (0.7 + 0.3 * peak);
    }
    bars
}

/// The pace of the recording around one point.
#[derive(Clone, Copy)]
struct Line {
    at: f64,
    slope: f64,
}

fn strike_fit(
    expected: &Expected,
    heard: &Heard,
    line: &Line,
    from: f64,
    start: f64,
    to: f64,
) -> Vec<f32> {
    let first = expected.strikes.partition_point(|s| s.seconds < from);
    let near: Vec<_> = expected.strikes[first..]
        .iter()
        .take_while(|strike| strike.seconds <= to)
        .map(|strike| {
            let away = strike.seconds - start;
            // The notes at the start of the measure decide. Farther ones steady the result.
            let weight = strike.weight * (-(away / 0.7).powi(2)).exp() as f32;
            (line.at + away * line.slope, weight)
        })
        .collect();
    let total: f32 = near.iter().map(|(_, weight)| weight).sum();
    (-REACH..=REACH)
        .map(|step| {
            let sum: f32 = near
                .iter()
                .map(|(seconds, weight)| {
                    let at = (seconds / STRIKE).round() as isize + step;
                    let value = |at: isize| {
                        usize::try_from(at)
                            .ok()
                            .and_then(|at| heard.strikes.get(at))
                            .copied()
                            .unwrap_or(0.0)
                    };
                    weight * (0.25 * (value(at - 1) + value(at + 1)) + 0.5 * value(at))
                })
                .sum();
            if total > 0.05 { sum / total } else { 0.0 }
        })
        .collect()
}

/// Picks one move for each measure. Neighbors that move alike are preferred, because a band does
/// not jump back and forth.
fn smooth(fits: &[Vec<f32>], lines: &[Line]) -> Vec<isize> {
    let count = fits.first().map_or(0, Vec::len);
    let mut before: Vec<f32> = vec![0.0; count];
    let mut origins = Vec::with_capacity(fits.len());
    for (index, fit) in fits.iter().enumerate() {
        let joined = index > 0 && lines[index].at > lines[index - 1].at;
        let (now, origin): (Vec<f32>, Vec<usize>) = (0..count)
            .map(|step| {
                let own = fit[step] - 0.004 * (step as isize - REACH).unsigned_abs() as f32;
                let (from, value) = (0..count)
                    .map(|other| {
                        let change = step.abs_diff(other) as f32;
                        let price = if joined {
                            0.0015 * change * change
                        } else {
                            0.0
                        };
                        (other, before[other] - price.min(0.5))
                    })
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .unwrap_or((step, 0.0));
                (own + value, from)
            })
            .unzip();
        before = now;
        origins.push(origin);
    }
    let mut at = (0..count)
        .max_by(|a, b| before[*a].total_cmp(&before[*b]))
        .unwrap_or(0);
    let mut moves = Vec::with_capacity(fits.len());
    for origin in origins.iter().rev() {
        moves.push(at as isize - REACH);
        at = origin[at];
    }
    moves.reverse();
    moves
}

/// How much better a measure fits where it was put than elsewhere in the recording. The plain
/// fit says little, because distortion and singing lower it everywhere.
fn gain(expected: &Expected, heard: &Heard, starts: &[f64], bars: &[Bar], index: usize) -> f32 {
    const PLACES: usize = 40;
    let score = (starts[index], starts[index + 1]);
    let Some(here) = alike(
        expected,
        heard,
        score,
        (bars[index].seconds, bars[index + 1].seconds),
    ) else {
        // A measure without notes says nothing either way.
        return 0.09;
    };
    let length = score.1 - score.0;
    let room = (heard.seconds() - length).max(0.0);
    let elsewhere: f32 = (0..PLACES)
        .filter_map(|place| {
            let at = room * place as f64 / PLACES as f64;
            alike(expected, heard, score, (at, at + length))
        })
        .sum();
    here - elsewhere / PLACES as f32
}

/// How much better the measures around a point fit than when they are moved a little. Distorted
/// passages fit badly everywhere, but still best where they belong.
fn contrast(expected: &Expected, heard: &Heard, starts: &[f64], bars: &[Bar], index: usize) -> f32 {
    const AWAY: [f64; 6] = [-1.1, -0.8, -0.5, 0.5, 0.8, 1.1];
    let near = index.saturating_sub(2)..(index + 2).min(starts.len() - 1);
    let fit = |away: f64| {
        let parts: Vec<f32> = near
            .clone()
            .filter_map(|i| {
                let place = (bars[i].seconds + away, bars[i + 1].seconds + away);
                alike(expected, heard, (starts[i], starts[i + 1]), place)
            })
            .collect();
        parts.iter().sum::<f32>() / parts.len().max(1) as f32
    };
    fit(0.0) - AWAY.iter().map(|away| fit(*away)).sum::<f32>() / AWAY.len() as f32
}

/// How alike the ringing notes are between two times of the score and of the recording.
fn alike(
    expected: &Expected,
    heard: &Heard,
    (from, to): (f64, f64),
    (at, end): (f64, f64),
) -> Option<f32> {
    let frames = (from / FRAME) as usize..((to / FRAME) as usize).min(expected.chroma.len());
    let (mut sum, mut count) = (0.0, 0);
    for frame in frames {
        let part = (frame as f64 * FRAME - from) / (to - from);
        let place = ((at + part * (end - at)) / FRAME).max(0.0) as usize;
        let score = &expected.chroma[frame];
        if *score == [0.0; BINS] {
            continue;
        }
        count += 1;
        if let Some(sound) = heard.chroma.get(place) {
            sum += dot(score, sound);
        }
    }
    (count > 0).then(|| sum / count as f32)
}
