//! Offset and optional affine synchronization on the expanded authored time axis.
use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

use crate::{audio::repeats::PlaybackMap, transport::Timeline};

use super::{
    Milliseconds,
    mapping::ScorePoint,
    sync::{SyncPosition, SyncScore},
};

/// Matches the maximum duration accepted by the embedded media bridge.
pub const MAX_OFFSET_MS: i64 = 604_800_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncMode {
    Quick,
    #[default]
    Advanced,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OffsetSource {
    #[default]
    Assumed,
    Manual,
    Aligned,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickSync {
    pub offset_ms: i64,
    pub source: OffsetSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drift: Option<DriftCorrection>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriftCorrection {
    pub first: SyncPosition,
    pub second: SyncPosition,
    /// Second offset minus the first offset, in recording milliseconds.
    pub offset_delta_ms: i64,
    pub score_timing: u64,
}

impl QuickSync {
    pub fn from_alignment_points(
        score: &SyncScore<'_>,
        timeline: &Timeline,
        first: (SyncPosition, Milliseconds),
        second: (SyncPosition, Milliseconds),
    ) -> Option<Self> {
        if second.1 <= first.1 {
            return None;
        }
        let offset = |(position, time): (SyncPosition, Milliseconds)| {
            let tick = score.resolve(position).ok()?.expanded_tick;
            let authored = score.order().seconds_at_expanded(timeline, tick) * 1000.0;
            Some((time.0 as f64 - authored).round() as i64)
        };
        let first_offset = offset(first)?;
        let second_offset = offset(second)?;
        if [first_offset, second_offset]
            .iter()
            .any(|value| value.unsigned_abs() > MAX_OFFSET_MS as u64)
        {
            return None;
        }
        let quick = Self {
            offset_ms: first_offset,
            source: OffsetSource::Aligned,
            drift: Some(DriftCorrection {
                first: first.0,
                second: second.0,
                offset_delta_ms: second_offset - first_offset,
                score_timing: score.order().timing(),
            }),
        };
        quick.transform(score, timeline)?;
        Some(quick)
    }

    /// Returns the recording timestamp at authored zero and recording seconds per score second.
    pub fn transform(self, score: &SyncScore<'_>, timeline: &Timeline) -> Option<(f64, f64)> {
        if self.offset_ms.unsigned_abs() > MAX_OFFSET_MS as u64 {
            return None;
        }
        let Some(drift) = self.drift else {
            return Some((self.offset_ms as f64, 1.0));
        };
        if drift.score_timing != score.order().timing()
            || drift.offset_delta_ms.unsigned_abs() > 2 * MAX_OFFSET_MS as u64
        {
            return None;
        }
        let first = score.resolve(drift.first).ok()?;
        let second = score.resolve(drift.second).ok()?;
        if second.expanded_tick <= first.expanded_tick {
            return None;
        }
        let time = |tick| score.order().seconds_at_expanded(timeline, tick) * 1000.0;
        let first_ms = time(first.expanded_tick);
        let span = time(second.expanded_tick) - first_ms;
        let scale = (span + drift.offset_delta_ms as f64) / span;
        let origin = self.offset_ms as f64 - (scale - 1.0) * first_ms;
        (scale.is_finite() && scale > 0.0 && origin.is_finite()).then_some((origin, scale))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncSettings {
    pub mode: SyncMode,
    pub quick: QuickSync,
}

impl SyncSettings {
    pub fn quick_default() -> Self {
        Self {
            mode: SyncMode::Quick,
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug)]
pub struct OffsetMap {
    origin_ms: f64,
    scale: f64,
    score_end_ms: f64,
    recording: RangeInclusive<f64>,
}

impl OffsetMap {
    pub fn new(
        score: &SyncScore<'_>,
        timeline: &Timeline,
        quick: QuickSync,
        video_duration: Option<Milliseconds>,
    ) -> Option<Self> {
        let (origin_ms, scale) = quick.transform(score, timeline)?;
        let score_end_ms = score.order().end() * 1000.0;
        if score_end_ms <= 0.0 {
            return None;
        }
        let start = origin_ms.max(0.0);
        let end = scale.mul_add(score_end_ms, origin_ms);
        let end = video_duration.map_or(end, |duration| end.min(duration.0 as f64));
        (start <= end).then_some(Self {
            origin_ms,
            scale,
            score_end_ms,
            recording: start..=end,
        })
    }

    pub fn recording_range(&self) -> &RangeInclusive<f64> {
        &self.recording
    }

    pub fn recording_at(
        &self,
        timeline: &Timeline,
        order: &PlaybackMap,
        expanded_tick: f64,
    ) -> Option<f64> {
        if !(0.0..=order.expanded_end_tick() as f64).contains(&expanded_tick) {
            return None;
        }
        let authored_ms = order.seconds_at_fractional_tick(timeline, expanded_tick) * 1000.0;
        let time = self.scale.mul_add(authored_ms, self.origin_ms);
        self.recording.contains(&time).then_some(time)
    }

    pub fn score_at(
        &self,
        timeline: &Timeline,
        order: &PlaybackMap,
        recording_ms: f64,
    ) -> Option<ScorePoint> {
        if !self.recording.contains(&recording_ms) {
            return None;
        }
        let elapsed = ((recording_ms - self.origin_ms) / self.scale).clamp(0.0, self.score_end_ms);
        let (occurrence_index, written_tick, expanded_tick) =
            order.resolve(timeline, elapsed / 1000.0);
        Some(ScorePoint {
            occurrence_index,
            written_tick,
            expanded_tick,
        })
    }
}
