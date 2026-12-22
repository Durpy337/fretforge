//! Interpolate recording time on the authored, expanded score's seconds axis.
use std::ops::RangeInclusive;

use crate::{
    audio::repeats::PlaybackMap,
    music::{Tick, ValidationError},
    transport::Timeline,
};

use super::{
    Recording,
    sync::{ResolvedPosition, SyncScore},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    None,
    Insufficient,
    Partial,
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScorePoint {
    pub occurrence_index: usize,
    pub written_tick: f64,
    pub expanded_tick: f64,
}

impl From<ResolvedPosition> for ScorePoint {
    fn from(value: ResolvedPosition) -> Self {
        Self {
            occurrence_index: value.occurrence_index,
            written_tick: value.written_tick as f64,
            expanded_tick: value.expanded_tick as f64,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Anchor {
    position: ResolvedPosition,
    seconds: f64,
    milliseconds: f64,
}

#[derive(Debug)]
pub struct TimingMap {
    anchors: Vec<Anchor>,
    coverage: Coverage,
}

impl TimingMap {
    /// Legacy measurement data stays inert. Each explicit anchor must still
    /// match the same expanded measure structure.
    pub fn new(
        score: &SyncScore<'_>,
        timeline: &Timeline,
        recording: &Recording,
    ) -> Result<Self, ValidationError> {
        let order = score.order();
        if recording
            .sync_markers
            .iter()
            .any(|marker| score.stale(marker))
        {
            return Err(ValidationError(
                "The score structure changed. Review and save its sync markers again.".into(),
            ));
        }
        score.validate_markers(&recording.sync_markers, recording.duration)?;
        let anchors = recording
            .sync_markers
            .iter()
            .map(|marker| {
                let position = score.resolve(marker.position)?;
                Ok(Anchor {
                    position,
                    seconds: order.seconds_at_expanded(timeline, position.expanded_tick),
                    milliseconds: marker.timestamp.0 as f64,
                })
            })
            .collect::<Result<Vec<_>, ValidationError>>()?;
        if anchors
            .windows(2)
            .any(|pair| pair[0].seconds >= pair[1].seconds)
        {
            return Err(ValidationError(
                "The expanded score does not give distinct times to these anchors.".into(),
            ));
        }
        let coverage = match anchors.as_slice() {
            [] => Coverage::None,
            [_] => Coverage::Insufficient,
            [first, .., last]
                if first.position.expanded_tick == 0
                    && last.position.expanded_tick == order.expanded_end_tick() =>
            {
                Coverage::Full
            }
            _ => Coverage::Partial,
        };
        Ok(Self { anchors, coverage })
    }

    pub fn coverage(&self) -> Coverage {
        self.coverage
    }

    pub fn score_range(&self) -> Option<RangeInclusive<Tick>> {
        let (first, last) = self.endpoints()?;
        Some(first.position.expanded_tick..=last.position.expanded_tick)
    }

    pub fn recording_range(&self) -> Option<RangeInclusive<f64>> {
        let (first, last) = self.endpoints()?;
        Some(first.milliseconds..=last.milliseconds)
    }

    pub(crate) fn time_anchors(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        self.anchors
            .iter()
            .map(|anchor| (anchor.seconds, anchor.milliseconds / 1000.0))
    }

    fn endpoints(&self) -> Option<(&Anchor, &Anchor)> {
        (self.anchors.len() >= 2).then(|| (&self.anchors[0], &self.anchors[self.anchors.len() - 1]))
    }

    pub fn recording_at(
        &self,
        timeline: &Timeline,
        order: &PlaybackMap,
        expanded_tick: f64,
    ) -> Option<f64> {
        let covered = self.score_range()?;
        if !(*covered.start() as f64..=*covered.end() as f64).contains(&expanded_tick) {
            return None;
        }
        let index = self
            .anchors
            .partition_point(|anchor| (anchor.position.expanded_tick as f64) < expanded_tick);
        let right = self.anchors[index];
        if expanded_tick == right.position.expanded_tick as f64 {
            return Some(right.milliseconds);
        }
        let left = self.anchors[index - 1];
        let seconds = order.seconds_at_fractional_tick(timeline, expanded_tick);
        Some(interpolate(
            seconds,
            left.seconds,
            right.seconds,
            left.milliseconds,
            right.milliseconds,
        ))
    }

    pub fn score_at(
        &self,
        timeline: &Timeline,
        order: &PlaybackMap,
        milliseconds: f64,
    ) -> Option<ScorePoint> {
        if !self.recording_range()?.contains(&milliseconds) {
            return None;
        }
        let index = self
            .anchors
            .partition_point(|anchor| anchor.milliseconds < milliseconds);
        let right = self.anchors[index];
        if milliseconds == right.milliseconds {
            return Some(right.position.into());
        }
        let left = self.anchors[index - 1];
        let seconds = interpolate(
            milliseconds,
            left.milliseconds,
            right.milliseconds,
            left.seconds,
            right.seconds,
        );
        let (occurrence_index, written_tick, expanded_tick) = order.resolve(timeline, seconds);
        Some(ScorePoint {
            occurrence_index,
            written_tick,
            expanded_tick,
        })
    }
}

fn interpolate(x: f64, left: f64, right: f64, start: f64, end: f64) -> f64 {
    start + ((x - left) / (right - left)) * (end - start)
}
