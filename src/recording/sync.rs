//! Exact recording anchors on the expanded playback axis.
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    audio::repeats::PlaybackMap,
    music::{Song, Tick, ValidationError, require},
};

use super::{Marker, Milliseconds, MusicalPosition, Recording, measure_tick};

const MAX_MARKERS: usize = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncPosition {
    /// Zero-based written measure and exact offset within it.
    pub measure: u32,
    pub offset_ticks: u32,
    /// Zero-based appearance of this measure in the expanded playback order.
    pub occurrence: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncMarker {
    pub id: Uuid,
    pub position: SyncPosition,
    pub timestamp: Milliseconds,
    /// Written measure structure at the time this anchor was confirmed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score_structure: Option<u64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedPosition {
    pub written_tick: Tick,
    pub expanded_tick: Tick,
    pub occurrence_index: usize,
    /// Zero-based denominator beat within the written measure.
    pub beat: u32,
}

pub struct SyncScore<'a> {
    pub song: &'a Song,
    order: &'a PlaybackMap,
}

impl<'a> SyncScore<'a> {
    pub fn new(song: &'a Song, order: &'a PlaybackMap) -> Self {
        Self { song, order }
    }

    pub fn terminal_position(&self) -> Option<SyncPosition> {
        let occ = self.order.occurrences().last()?;
        let measure = occ.measure as u32;
        Some(SyncPosition {
            measure,
            offset_ticks: occ.length as u32,
            occurrence: self.occurrences(measure).len().checked_sub(1)? as u32,
        })
    }

    pub fn stale(&self, marker: &SyncMarker) -> bool {
        marker
            .score_structure
            .is_some_and(|structure| structure != self.order.structure())
    }

    pub fn order(&self) -> &PlaybackMap {
        self.order
    }

    pub fn occurrences(&self, measure: u32) -> &[usize] {
        self.order.occurrences_for_measure(measure as usize)
    }

    pub fn resolve(&self, position: SyncPosition) -> Result<ResolvedPosition, ValidationError> {
        self.position_in(
            position.measure,
            position.offset_ticks,
            position.occurrence as usize,
        )
    }

    fn position_in(
        &self,
        measure: u32,
        offset: u32,
        occurrence: usize,
    ) -> Result<ResolvedPosition, ValidationError> {
        let bar =
            self.song.measures.get(measure as usize).ok_or_else(|| {
                ValidationError("Select a measure within the written score.".into())
            })?;
        let occurrence_index = *self.occurrences(measure).get(occurrence).ok_or_else(|| {
            ValidationError("This measure has no such playback occurrence.".into())
        })?;
        let occ = &self.order.occurrences()[occurrence_index];
        require(
            Tick::from(offset) < occ.length
                || Tick::from(offset) == occ.length
                    && occurrence_index + 1 == self.order.occurrences().len(),
            || "The tick is outside the written measure.".into(),
        )?;
        let beat_ticks = bar
            .meter
            .beat_ticks()
            .ok_or_else(|| ValidationError("The measure has an invalid meter.".into()))?;
        Ok(ResolvedPosition {
            written_tick: occ.written_start + Tick::from(offset),
            expanded_tick: occ.expanded_start + Tick::from(offset),
            occurrence_index,
            beat: offset.min(occ.length.saturating_sub(1) as u32) / beat_ticks,
        })
    }

    /// Preserve the old written measure/beat and note-onset definitions.
    /// Ambiguous legacy occurrences stay unset until explicitly chosen.
    pub fn review_position(
        &self,
        marker: &Marker,
    ) -> Result<(u32, u32, Option<u32>), ValidationError> {
        let (measure, offset) = match marker.position {
            MusicalPosition::Measure { measure } => (measure, 0),
            MusicalPosition::Beat { measure, beat } => {
                let index = self.song.index()?;
                let tick = measure_tick(self.song, &index, measure, beat)?;
                (
                    measure,
                    (tick - index.measure_starts[measure as usize]) as u32,
                )
            }
            MusicalPosition::Note { note_id } => {
                let index = self.song.index()?;
                let tick = index
                    .notes
                    .get(&note_id)
                    .ok_or_else(|| {
                        ValidationError("The imported anchor note no longer exists.".into())
                    })?
                    .start;
                let measure = index.measure_starts.partition_point(|&start| start <= tick) - 1;
                (
                    measure as u32,
                    (tick - index.measure_starts[measure]) as u32,
                )
            }
        };
        let count = self.occurrences(measure).len();
        Ok((measure, offset, (count == 1).then_some(0)))
    }

    pub(crate) fn validate_markers(
        &self,
        markers: &[SyncMarker],
        duration: Option<Milliseconds>,
    ) -> Result<(), ValidationError> {
        require(markers.len() <= MAX_MARKERS, || {
            "Recording has too many sync markers.".into()
        })?;
        let mut previous: Option<(Tick, Milliseconds)> = None;
        for marker in markers {
            require(!marker.id.is_nil(), || {
                "A sync marker needs a valid identifier.".into()
            })?;
            require(
                marker.description.len() <= 512
                    && !marker.description.chars().any(char::is_control),
                || "Use a single-line description of up to 512 bytes.".into(),
            )?;
            require(marker.timestamp.0 <= (1_u64 << 53), || {
                "The recording timestamp exceeds the timing precision limit.".into()
            })?;
            require(duration.is_none_or(|end| marker.timestamp <= end), || {
                "The timestamp is past the recording duration.".into()
            })?;
            if self.stale(marker) {
                continue;
            }
            let tick = self.resolve(marker.position)?.expanded_tick;
            if let Some((last_tick, last_time)) = previous {
                require(tick > last_tick, || {
                    "A marker already exists here or the markers are out of playback order. Edit the existing marker or select a different score position.".into()
                })?;
                require(marker.timestamp > last_time, || {
                    "Video timestamps must strictly increase in score playback order.".into()
                })?;
            }
            previous = Some((tick, marker.timestamp));
        }
        Ok(())
    }
}

impl Recording {
    /// Insert or replace one anchor in expanded order. Reject conflicts without changing the recording.
    pub fn set_sync_marker(
        &mut self,
        score: &SyncScore<'_>,
        mut marker: SyncMarker,
        known_duration: Option<Milliseconds>,
    ) -> Result<(), ValidationError> {
        let target = score.resolve(marker.position)?.expanded_tick;
        marker.score_structure = Some(score.order.structure());
        let mut next = Vec::with_capacity((self.sync_markers.len() + 1).min(MAX_MARKERS));
        let mut insert = 0;
        for existing in &self.sync_markers {
            if existing.id != marker.id {
                if !score.stale(existing) {
                    let existing_tick = score.resolve(existing.position)?.expanded_tick;
                    require(existing_tick != target, || {
                        "A sync marker already exists at this position. Edit the existing marker or select a different score position.".into()
                    })?;
                    if existing_tick < target {
                        insert = next.len() + 1;
                    }
                }
                next.push(existing.clone());
            }
        }
        next.insert(insert, marker);
        // Apply the observed duration to the edited anchor. A duration change
        // at the provider must not prevent correction of one anchor at a time.
        if let Some(end) = known_duration {
            require(next[insert].timestamp <= end, || {
                "The timestamp is past the current video duration.".into()
            })?;
        }
        score.validate_markers(&next, self.duration)?;
        self.sync_markers = next;
        Ok(())
    }

    pub fn remove_sync_marker(&mut self, id: Uuid) -> bool {
        if let Some(index) = self.sync_markers.iter().position(|marker| marker.id == id) {
            self.sync_markers.remove(index);
            true
        } else {
            false
        }
    }
}
