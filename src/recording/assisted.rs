//! Plan a recording-only correction without changing the live project.
use uuid::Uuid;

use crate::{music::ValidationError, transport::Timeline};

use super::{
    Milliseconds, Recording,
    mapping::{ScorePoint, TimingMap},
    quick::{MAX_OFFSET_MS, OffsetMap, OffsetSource, QuickSync, SyncMode},
    sync::{SyncMarker, SyncPosition, SyncScore},
};

pub struct Correction {
    before: Recording,
    after: Recording,
    pub timestamp: Milliseconds,
    pub mapped: Option<ScorePoint>,
    pub shift_ms: Option<f64>,
    pub replaced: Option<Milliseconds>,
    pub replaces_unlocated_offset: bool,
}

impl Correction {
    pub fn plan(
        score: &SyncScore<'_>,
        timeline: &Timeline,
        recording: &Recording,
        position: SyncPosition,
        timestamp: Milliseconds,
        live_duration: Option<Milliseconds>,
    ) -> Result<Self, ValidationError> {
        let order = score.order();
        let target = score.resolve(position)?.expanded_tick;
        let duration = live_duration.into_iter().chain(recording.duration).min();
        let old = recording.sync_settings();
        let exact = TimingMap::new(score, timeline, recording)?;
        let quick = OffsetMap::new(score, timeline, old.quick, duration);
        let (mapped, expected) = match old.mode {
            SyncMode::Quick => quick.as_ref().map_or((None, None), |map| {
                (
                    map.score_at(timeline, order, timestamp.0 as f64),
                    map.recording_at(timeline, order, target as f64),
                )
            }),
            SyncMode::Advanced => {
                if exact
                    .recording_range()
                    .zip(duration)
                    .is_some_and(|(range, end)| *range.end() > end.0 as f64)
                {
                    (None, None)
                } else {
                    (
                        exact.score_at(timeline, order, timestamp.0 as f64),
                        exact.recording_at(timeline, order, target as f64),
                    )
                }
            }
        };

        let mut after = recording.clone();
        let existing = |at| {
            recording.sync_markers.iter().find(|marker| {
                score
                    .resolve(marker.position)
                    .is_ok_and(|point| point.expanded_tick == at)
            })
        };
        let mut replaced = existing(target).map(|marker| marker.timestamp);
        let mut marker = existing(target)
            .cloned()
            .unwrap_or_else(|| new_marker(position, timestamp));
        after.remove_sync_marker(marker.id);
        if let Some(drift) = old.quick.drift
            && (old.mode == SyncMode::Quick || recording.sync_markers.len() < 2)
            && (drift.score_timing == order.timing()
                || [drift.first, drift.second].into_iter().any(|position| {
                    !score
                        .resolve(position)
                        .is_ok_and(|point| existing(point.expanded_tick).is_some())
                }))
        {
            let (origin, scale) = old.quick.transform(score, timeline).ok_or_else(|| {
                invalid("Review the previous Quick Sync drift correction in Practice Sync before continuing.")
            })?;
            for point in [drift.first, drift.second] {
                let tick = score.resolve(point)?.expanded_tick;
                let ms = scale
                    .mul_add(order.seconds_at_expanded(timeline, tick) * 1000.0, origin)
                    .round();
                if ms < 0.0 {
                    return Err(invalid(
                        "A previous Quick Sync point falls before the recording. Review it in Practice Sync.",
                    ));
                }
                let time = Milliseconds(ms as u64);
                if tick == target {
                    replaced = replaced.or(Some(time));
                } else if let Some(saved) = existing(tick) {
                    if saved.timestamp.0.abs_diff(time.0) > 1 {
                        return Err(invalid(
                            "A saved marker disagrees with a Quick Sync point. Review that point in Practice Sync first.",
                        ));
                    }
                } else {
                    after.set_sync_marker(score, new_marker(point, time), duration)?;
                }
            }
        }
        marker.position = position;
        marker.timestamp = timestamp;
        after.set_sync_marker(score, marker, duration)?;

        let mut settings = old;
        let anchors = &after.sync_markers;
        let simple = match anchors.as_slice() {
            [one] => {
                let authored_ms = order.seconds_at_expanded(timeline, target) * 1000.0;
                let offset = (one.timestamp.0 as f64 - authored_ms).round() as i64;
                if offset.unsigned_abs() > MAX_OFFSET_MS as u64 {
                    return Err(invalid(
                        "The correction would put the Quick Sync offset outside its supported range.",
                    ));
                }
                Some(QuickSync {
                    offset_ms: offset,
                    source: OffsetSource::Aligned,
                    drift: None,
                })
            }
            [first, second] if old.mode == SyncMode::Quick || exact.recording_range().is_none() => {
                QuickSync::from_alignment_points(
                    score,
                    timeline,
                    (first.position, first.timestamp),
                    (second.position, second.timestamp),
                )
            }
            _ => None,
        };
        if let Some(simple) = simple {
            settings.mode = SyncMode::Quick;
            settings.quick = simple;
        } else {
            settings.mode = SyncMode::Advanced;
            score.validate_markers(anchors, duration)?;
        }
        after.synchronization = Some(settings);
        let located_offset = recording.sync_markers.iter().any(|marker| {
            let Ok(point) = score.resolve(marker.position) else {
                return false;
            };
            let authored = order.seconds_at_expanded(timeline, point.expanded_tick) * 1000.0;
            (authored + old.quick.offset_ms as f64 - marker.timestamp.0 as f64).abs() <= 0.5
        });
        let replaces_unlocated_offset = settings.mode == SyncMode::Quick
            && old.quick.source == OffsetSource::Aligned
            && old.quick.drift.is_none()
            && settings.quick != old.quick
            && !located_offset;

        Ok(Self {
            before: recording.clone(),
            after,
            timestamp,
            mapped,
            shift_ms: expected.map(|ms| timestamp.0 as f64 - ms),
            replaced,
            replaces_unlocated_offset,
        })
    }

    pub fn result(&self) -> &Recording {
        &self.after
    }

    pub fn can_undo(&self, recording: &Recording) -> bool {
        *recording == self.after
    }

    pub fn apply(&self, recording: &mut Recording, replace_unlocated: bool) -> bool {
        if *recording != self.before || self.replaces_unlocated_offset && !replace_unlocated {
            return false;
        }
        *recording = self.after.clone();
        true
    }

    pub fn undo(&self, recording: &mut Recording) -> bool {
        if !self.can_undo(recording) {
            return false;
        }
        *recording = self.before.clone();
        true
    }
}

fn new_marker(position: SyncPosition, timestamp: Milliseconds) -> SyncMarker {
    SyncMarker {
        id: Uuid::new_v4(),
        position,
        timestamp,
        score_structure: None,
        description: "Assisted Sync".into(),
    }
}

fn invalid(message: &str) -> ValidationError {
    ValidationError(message.into())
}
