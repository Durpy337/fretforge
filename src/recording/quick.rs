//! Constant offset synchronization on the expanded authored time axis.
use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

use crate::{audio::repeats::PlaybackMap, transport::Timeline};

use super::{Milliseconds, mapping::ScorePoint};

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
    offset_ms: f64,
    score_end_ms: f64,
    recording: RangeInclusive<f64>,
}

impl OffsetMap {
    pub fn new(
        order: &PlaybackMap,
        quick: QuickSync,
        video_duration: Option<Milliseconds>,
    ) -> Option<Self> {
        if quick.offset_ms.unsigned_abs() > MAX_OFFSET_MS as u64 || order.end() <= 0.0 {
            return None;
        }
        let offset_ms = quick.offset_ms as f64;
        let score_end_ms = order.end() * 1000.0;
        let start = offset_ms.max(0.0);
        let end = score_end_ms + offset_ms;
        let end = video_duration.map_or(end, |duration| end.min(duration.0 as f64));
        (start <= end).then_some(Self {
            offset_ms,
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
        let time =
            order.seconds_at_fractional_tick(timeline, expanded_tick) * 1000.0 + self.offset_ms;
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
        let elapsed = (recording_ms - self.offset_ms).clamp(0.0, self.score_end_ms);
        let (occurrence_index, written_tick, expanded_tick) =
            order.resolve(timeline, elapsed / 1000.0);
        Some(ScorePoint {
            occurrence_index,
            written_tick,
            expanded_tick,
        })
    }
}
