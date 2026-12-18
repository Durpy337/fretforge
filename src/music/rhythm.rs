//! Optional written rhythm groups. The playback grid remains 480 PPQ.
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{EventKind, ScoreIndex, TICKS_PER_QUARTER, Tick, Track, ValidationError, require};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrittenValue {
    /// The base value is 2^power subdivisions of a whole note.
    /// Negative powers represent breves and long notes.
    pub power: i8,
    pub dots: u8,
}

impl WrittenValue {
    /// Integer units of 1/2048 of a whole note. Every supported dotted value is exact here.
    pub fn units(self) -> Option<u32> {
        if !(-2..=8).contains(&self.power) || self.dots > 3 {
            return None;
        }
        Some(((2 << self.dots) - 1) << (11 - self.power - self.dots as i8))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TupletRatio {
    pub actual: u8,
    pub normal: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TupletMember {
    /// The first note identifies a chord. A rest is identified by its written offset.
    pub note: Option<Uuid>,
    pub offset: u32,
    pub duration: u32,
    pub value: WrittenValue,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tuplet {
    pub measure: u32,
    pub voice: u16,
    pub ratio: TupletRatio,
    pub members: Vec<TupletMember>,
}

impl Tuplet {
    pub fn bounds(&self) -> Option<(u32, u32)> {
        let last = self.members.last()?;
        Some((
            self.members.first()?.offset,
            last.offset.checked_add(last.duration)?,
        ))
    }
}

pub(super) fn validate(track: &Track, index: &ScoreIndex<'_>) -> Result<(), ValidationError> {
    let rests: HashMap<_, _> = track
        .events
        .iter()
        .filter_map(|event| {
            matches!(event.kind, EventKind::Rest).then_some((
                (event.measure, event.voice, event.offset_ticks),
                event.duration_ticks,
            ))
        })
        .collect();
    let mut lanes = Vec::with_capacity(track.tuplets.len());
    for group in &track.tuplets {
        let invalid = || {
            format!(
                "Invalid tuplet on {} measure {} voice {}.",
                track.name,
                u64::from(group.measure) + 1,
                u32::from(group.voice) + 1
            )
        };
        let measure = group.measure as usize;
        let [bar_start, bar_end] = *index
            .measure_starts
            .get(measure..)
            .and_then(|bars| bars.first_chunk())
            .ok_or_else(|| ValidationError(invalid()))?;
        let (start, end) = group.bounds().ok_or_else(|| ValidationError(invalid()))?;
        require(
            (2..=64).contains(&group.members.len())
                && (2..=64).contains(&group.ratio.actual)
                && (1..=64).contains(&group.ratio.normal)
                && group.ratio.actual != group.ratio.normal
                && Tick::from(end) <= bar_end - bar_start,
            invalid,
        )?;
        let mut boundary = start;
        let mut units = 0;
        for member in &group.members {
            let value = member
                .value
                .units()
                .ok_or_else(|| ValidationError(invalid()))?;
            require(member.offset == boundary && member.duration > 0, invalid)?;
            boundary = boundary
                .checked_add(member.duration)
                .ok_or_else(|| ValidationError(invalid()))?;
            let absolute = bar_start + Tick::from(member.offset);
            let actual_end = bar_start + Tick::from(boundary);
            let exists = if let Some(id) = member.note {
                index.notes.get(&id).is_some_and(|note| {
                    note.track == track.id
                        && note.voice == group.voice
                        && note.start >= absolute
                        && note.end <= actual_end
                        && !note
                            .note
                            .articulations
                            .iter()
                            .any(|mark| matches!(mark, super::Articulation::GraceNote { .. }))
                })
            } else {
                rests
                    .get(&(group.measure, group.voice, member.offset))
                    .is_some_and(|&duration| duration <= member.duration)
            };
            require(exists, invalid)?;
            units += u64::from(value);
            let scale = 2048 * u64::from(group.ratio.actual);
            let expected = units * u64::from(TICKS_PER_QUARTER * 4) * u64::from(group.ratio.normal);
            require(
                (u64::from(boundary - start) * scale).abs_diff(expected) <= scale,
                invalid,
            )?;
        }
        lanes.push((
            u32::from(group.voice),
            bar_start + Tick::from(start),
            bar_start + Tick::from(end),
        ));
    }
    super::validate_lanes(&mut lanes, "tuplet voice")
}
