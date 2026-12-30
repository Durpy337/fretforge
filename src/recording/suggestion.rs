//! Turns a found alignment into sync points that a person can check, try and undo.
use uuid::Uuid;

use crate::music::ValidationError;

use super::{
    Milliseconds, Recording,
    align::{Alignment, Bar},
    quick::SyncMode,
    sync::{SyncMarker, SyncPosition, SyncScore},
};

/// Unsure measures in a row before they are worth a look. Fewer are bridged evenly.
const STRETCH: usize = 4;
/// Less than this part of the measures found means that the music does not match. Another song
/// reaches up to 0.4 when it shares the key and the tempo. The right one reaches 0.75 and more.
const ENOUGH: f32 = 0.45;

/// Neighboring measures without a sure time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Check {
    /// Zero-based written measures, both included.
    pub first: u32,
    pub last: u32,
    /// Where the first one starts in the recording, bridged from the sure points around it.
    pub at: Milliseconds,
}

#[derive(Clone, Debug)]
pub struct Suggestion {
    markers: Vec<SyncMarker>,
    pub checks: Vec<Check>,
    /// Written measures inside the checks.
    pub unsure: Vec<usize>,
    /// Semitones from the score to the recording.
    pub transposition: f32,
    structure: u64,
}

impl Suggestion {
    /// `video_ms` converts the times of the alignment to the recording.
    pub fn new(
        score: &SyncScore<'_>,
        found: &Alignment,
        video_ms: impl Fn(f64) -> f64,
        duration: Option<Milliseconds>,
    ) -> Result<Self, ValidationError> {
        let order = score.order();
        let bars = order.occurrences();
        let sure = found.bars.iter().filter(|bar| !bar.doubtful()).count();
        if bars.is_empty()
            || found.bars.len() != bars.len() + 1
            || sure < 2
            || (sure as f32) < ENOUGH * found.bars.len() as f32
        {
            return Err(ValidationError(
                "Too little of this recording matches the tab. Check that it is the same version of the song."
                    .into(),
            ));
        }
        // The first and last measure stay even when unsure, so the whole score is covered.
        let kept =
            |bar: &&Bar| !bar.doubtful() || bar.occurrence == 0 || bar.occurrence == bars.len();
        let tick = |occurrence: usize| {
            bars.get(occurrence)
                .map_or(order.expanded_end_tick(), |bar| bar.expanded_start) as f64
        };
        let second =
            |occurrence: usize| bars.get(occurrence).map_or(order.end(), |bar| bar.seconds);
        let pace = |i: usize| (second(i + 1) - second(i)) / (tick(i + 1) - tick(i)).max(1.0);
        let mut points: Vec<(f64, f64)> = Vec::new();
        let mut before: Option<(usize, f64)> = None;
        for bar in found.bars.iter().filter(kept) {
            let (index, ms) = (bar.occurrence, video_ms(bar.seconds));
            if before.is_some_and(|(_, last)| ms <= last + 1.0) {
                continue;
            }
            if let Some((from, last)) = before {
                // A gap follows the tempo changes of the score.
                let whole = second(index) - second(from);
                for i in from + 1..index {
                    if (pace(i) / pace(i - 1) - 1.0).abs() > 0.002 {
                        let part = (second(i) - second(from)) / whole;
                        points.push((tick(i), last + (ms - last) * part));
                    }
                }
            }
            points.push((tick(index), ms));
            before = Some((index, ms));
        }
        let end = duration.map_or(f64::INFINITY, |end| end.0 as f64);
        clip(&mut points, 0.0, end);
        if points.len() < 2 {
            return Err(ValidationError(
                "The tab and this recording do not overlap.".into(),
            ));
        }

        let mut checks = Vec::new();
        let mut unsure = Vec::new();
        let written = &found.bars[..bars.len()];
        for run in written.chunk_by(|a, b| a.doubtful() == b.doubtful()) {
            if !run[0].doubtful() || run.len() < STRETCH {
                continue;
            }
            let measure = |bar: &Bar| bars[bar.occurrence].measure;
            unsure.extend(run.iter().map(measure));
            let at = between(&points, tick(run[0].occurrence)).clamp(0.0, end);
            checks.push(Check {
                first: measure(&run[0]) as u32,
                last: measure(&run[run.len() - 1]) as u32,
                at: Milliseconds(at.round() as u64),
            });
        }
        unsure.sort_unstable();
        unsure.dedup();

        let mut markers: Vec<SyncMarker> = Vec::with_capacity(points.len());
        for (tick, ms) in points {
            let timestamp = Milliseconds(ms.round() as u64);
            let Some(position) = position(score, tick.round() as u64) else {
                continue;
            };
            if markers
                .last()
                .is_none_or(|last| timestamp > last.timestamp && position != last.position)
            {
                markers.push(SyncMarker {
                    id: Uuid::new_v4(),
                    position,
                    timestamp,
                    score_structure: Some(order.structure()),
                    description: "Automatic".into(),
                });
            }
        }
        score.validate_markers(&markers, duration)?;
        Ok(Self {
            markers,
            checks,
            unsure,
            transposition: found.transposition,
            structure: order.structure(),
        })
    }

    pub fn points(&self) -> usize {
        self.markers.len()
    }

    pub fn start(&self) -> Milliseconds {
        self.markers
            .first()
            .map_or(Milliseconds(0), |marker| marker.timestamp)
    }

    /// Whether the measures and repeats are still the ones that were matched.
    pub fn fits(&self, score: &SyncScore<'_>) -> bool {
        self.structure == score.order().structure()
    }

    /// The recording with these points in place of its current synchronization.
    pub fn applied(&self, recording: &Recording) -> Recording {
        let mut after = recording.clone();
        after.sync_markers = self.markers.clone();
        let mut settings = recording.sync_settings();
        settings.mode = SyncMode::Advanced;
        after.synchronization = Some(settings);
        after
    }
}

/// Restores the synchronization that a suggestion replaced.
pub struct Undo {
    before: Recording,
    after: Recording,
}

impl Undo {
    /// Applies the suggestion and remembers what was there.
    pub fn apply(suggestion: &Suggestion, recording: &mut Recording) -> Self {
        let after = suggestion.applied(recording);
        let before = std::mem::replace(recording, after.clone());
        Self { before, after }
    }

    pub fn ready(&self, recording: &Recording) -> bool {
        *recording == self.after
    }

    pub fn undo(&self, recording: &mut Recording) -> bool {
        let ready = self.ready(recording);
        if ready {
            *recording = self.before.clone();
        }
        ready
    }
}

/// Cuts the points where the recording starts and ends, on the line between them.
fn clip(points: &mut Vec<(f64, f64)>, start: f64, end: f64) {
    let whole = points.clone();
    points.retain(|point| (start..=end).contains(&point.1));
    for pair in whole.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let cut = |ms: f64| (a.0 + (b.0 - a.0) * (ms - a.1) / (b.1 - a.1), ms);
        if a.1 < start && b.1 > start {
            points.insert(0, cut(start));
        }
        if a.1 < end && b.1 > end {
            points.push(cut(end));
        }
    }
}

/// The time at a tick, on the line between the points around it.
fn between(points: &[(f64, f64)], tick: f64) -> f64 {
    let after = points
        .partition_point(|point| point.0 <= tick)
        .clamp(1, points.len() - 1);
    let (a, b) = (points[after - 1], points[after]);
    a.1 + (b.1 - a.1) * (tick - a.0) / (b.0 - a.0)
}

fn position(score: &SyncScore<'_>, tick: u64) -> Option<SyncPosition> {
    let order = score.order();
    if tick >= order.expanded_end_tick() {
        return score.terminal_position();
    }
    let bars = order.occurrences();
    let index = bars
        .partition_point(|bar| bar.expanded_start <= tick)
        .checked_sub(1)?;
    let measure = bars[index].measure as u32;
    let passes = score.occurrences(measure);
    Some(SyncPosition {
        measure,
        offset_ticks: (tick - bars[index].expanded_start) as u32,
        occurrence: passes.iter().position(|pass| *pass == index)? as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        audio::repeats::PlaybackMap,
        music::{Song, Tempo},
        transport::Timeline,
    };

    fn song() -> (Song, PlaybackMap) {
        let mut song = Song::blank();
        song.measures = vec![song.measures[0].clone(); 10];
        song.measures[0].repeat_start = true;
        song.measures[1].repeat_end = Some(2);
        let order = PlaybackMap::expanded(&song, &Timeline::new(&song)).unwrap();
        (song, order)
    }

    fn found(order: &PlaybackMap, first: f64, doubtful: std::ops::Range<usize>) -> Alignment {
        Alignment {
            bars: (0..=order.occurrences().len())
                .map(|occurrence| Bar {
                    occurrence,
                    seconds: first + occurrence as f64 * 2.0,
                    confidence: if doubtful.contains(&occurrence) {
                        0.1
                    } else {
                        0.9
                    },
                })
                .collect(),
            transposition: 0.0,
        }
    }

    #[test]
    fn unsure_measures_are_bridged_and_listed() {
        let (song, order) = song();
        let score = SyncScore::new(&song, &order);
        let found = found(&order, 3.0, 5..9);
        let result = Suggestion::new(&score, &found, |s| s * 1000.0, None).unwrap();
        // Twelve played measures and the end, without the four unsure ones.
        assert_eq!(result.points(), 9);
        assert_eq!(result.start(), Milliseconds(3000));
        assert_eq!(
            result.checks,
            [Check {
                first: 3,
                last: 6,
                at: Milliseconds(13_000)
            }]
        );
        assert_eq!(result.unsure, [3, 4, 5, 6]);
    }

    #[test]
    fn a_gap_follows_the_tempo_changes_of_the_score() {
        let mut song = Song::blank();
        song.measures = vec![song.measures[0].clone(); 10];
        let slow = Tempo {
            tick: Timeline::new(&song).starts()[6],
            milli_bpm: song.tempos[0].milli_bpm / 2,
        };
        song.tempos.push(slow);
        let order = PlaybackMap::expanded(&song, &Timeline::new(&song)).unwrap();
        let score = SyncScore::new(&song, &order);
        let mut found = found(&order, 0.0, 4..8);
        for bar in &mut found.bars {
            let played = order.occurrences().get(bar.occurrence);
            bar.seconds = played.map_or(order.end(), |played| played.seconds);
        }
        let result = Suggestion::new(&score, &found, |s| s * 1000.0, None).unwrap();
        let seconds = order.occurrences()[6].seconds;
        assert!(result.markers.iter().any(|marker| {
            marker.position.measure == 6
                && marker.timestamp == Milliseconds((seconds * 1000.0).round() as u64)
        }));
    }

    #[test]
    fn a_recording_that_starts_late_and_ends_early_is_cut_inside_a_measure() {
        let (song, order) = song();
        let score = SyncScore::new(&song, &order);
        let found = found(&order, -1.0, 0..0);
        let duration = Some(Milliseconds(20_000));
        let result = Suggestion::new(&score, &found, |s| s * 1000.0, duration).unwrap();
        let recording = result.applied(&Recording::youtube("A".into(), "M7lc1UVf-VE").unwrap());
        let markers = &recording.sync_markers;
        let half = order.occurrences()[0].length as u32 / 2;
        let ends = [markers[0].clone(), markers[markers.len() - 1].clone()];
        assert_eq!(ends[0].timestamp, Milliseconds(0));
        assert_eq!(ends[0].position.offset_ticks, half);
        assert_eq!(ends[1].timestamp, Milliseconds(20_000));
        assert_eq!(ends[1].position.offset_ticks, half);
        assert_eq!(recording.sync_settings().mode, SyncMode::Advanced);
    }

    #[test]
    fn undo_restores_the_earlier_synchronization_until_it_is_edited() {
        let (song, order) = song();
        let score = SyncScore::new(&song, &order);
        let result =
            Suggestion::new(&score, &found(&order, 0.0, 0..0), |s| s * 1000.0, None).unwrap();
        let mut recording = Recording::youtube("A".into(), "M7lc1UVf-VE").unwrap();
        let before = recording.clone();
        let undo = Undo::apply(&result, &mut recording);
        assert_eq!(recording.sync_markers.len(), 13);
        let mut edited = recording.clone();
        edited.sync_markers.pop();
        assert!(!undo.undo(&mut edited));
        assert!(undo.undo(&mut recording));
        assert_eq!(recording, before);
    }

    #[test]
    fn another_song_is_refused() {
        let (song, order) = song();
        let score = SyncScore::new(&song, &order);
        let found = found(&order, 0.0, 0..12);
        assert!(Suggestion::new(&score, &found, |s| s * 1000.0, None).is_err());
    }
}
