//! Bounded conversion between authored seconds and media seconds for local audition.
use std::ops::RangeInclusive;

use super::{Milliseconds, Recording, mapping::TimingMap, quick::SyncMode, sync::SyncScore};
use crate::transport::Timeline;

#[derive(Debug)]
pub struct ReferenceMap {
    anchors: Vec<(f64, f64)>,
    covered: RangeInclusive<f64>,
}

impl ReferenceMap {
    pub fn new(
        score: &SyncScore<'_>,
        timeline: &Timeline,
        recording: &Recording,
        live_duration: Option<Milliseconds>,
    ) -> Result<Self, String> {
        let settings = recording.sync_settings();
        let anchors: Vec<_> = match settings.mode {
            SyncMode::Quick => {
                let (offset, scale) = settings
                    .quick
                    .transform(score, timeline)
                    .ok_or("Review the Quick Sync alignment points before auditioning.")?;
                let end = score.order().end();
                let origin = offset / 1000.0;
                vec![(0.0, origin), (end, scale.mul_add(end, origin))]
            }
            SyncMode::Advanced => TimingMap::new(score, timeline, recording)
                .map_err(|error| error.to_string())?
                .time_anchors()
                .collect(),
        };
        let [first, .., last] = anchors.as_slice() else {
            return Err("Set at least two Advanced Sync markers before auditioning.".into());
        };
        if settings.mode == SyncMode::Advanced
            && live_duration.is_some_and(|duration| last.1 > duration.0 as f64 / 1000.0)
        {
            return Err("An Advanced Sync marker is past the current video duration.".into());
        }
        let start = first.1.max(0.0);
        let end = [live_duration, recording.duration]
            .into_iter()
            .flatten()
            .fold(last.1, |end, length| end.min(length.0 as f64 / 1000.0));
        if !end.is_finite() || start >= end || first.0 >= last.0 {
            return Err("The score and recording have no usable synchronization coverage.".into());
        }
        Ok(Self {
            anchors,
            covered: start..=end,
        })
    }

    pub fn recording_range(&self) -> &RangeInclusive<f64> {
        &self.covered
    }

    pub fn authored_range(&self) -> RangeInclusive<f64> {
        self.authored_clamped(*self.covered.start())..=self.authored_clamped(*self.covered.end())
    }

    pub fn recording_at(&self, authored: f64) -> Option<f64> {
        if !self.authored_range().contains(&authored) {
            return None;
        }
        Some(
            self.map(authored, false)
                .clamp(*self.covered.start(), *self.covered.end()),
        )
    }

    pub fn authored_at(&self, recording: f64) -> Option<f64> {
        self.covered
            .contains(&recording)
            .then(|| self.map(recording, true))
    }

    /// The renderer may query modulation during a silent lead-in or at the last sample.
    pub(crate) fn authored_clamped(&self, recording: f64) -> f64 {
        self.map(
            recording.clamp(*self.covered.start(), *self.covered.end()),
            true,
        )
    }

    fn map(&self, position: f64, inverse: bool) -> f64 {
        let axes = |(authored, recording)| {
            if inverse {
                (recording, authored)
            } else {
                (authored, recording)
            }
        };
        let index = self
            .anchors
            .partition_point(|&anchor| axes(anchor).0 < position);
        let right = index.clamp(1, self.anchors.len() - 1);
        let (start, from) = axes(self.anchors[right - 1]);
        let (end, to) = axes(self.anchors[right]);
        if position == end {
            to
        } else {
            ((position - start) / (end - start)).mul_add(to - from, from)
        }
    }
}
