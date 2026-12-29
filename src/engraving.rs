//! Written event positions for tablature. Native events remain the playback source.
use std::collections::HashMap;

pub mod rounded;

use crate::{
    music::{Articulation, EventKind, GraceTiming, Note, Tick, Track, WrittenValue},
    transport::Timeline,
};
use uuid::Uuid;

#[derive(Clone, Copy)]
pub struct Written {
    pub measure: usize,
    pub offset: u32,
    pub duration: u32,
}

pub struct Notation<'a> {
    pub events: Vec<Written>,
    notes: HashMap<Uuid, (usize, &'a Note)>,
    owners: HashMap<Uuid, usize>,
}

pub fn grace_link(note: &Note) -> Option<(Uuid, Option<GraceTiming>)> {
    note.articulations.iter().find_map(|mark| match mark {
        Articulation::GraceNote { target, timing } => Some((*target, *timing)),
        _ => None,
    })
}

impl<'a> Notation<'a> {
    /// Look up a native note and the index of its sounding event.
    pub fn note(&self, id: Uuid) -> Option<(usize, &'a Note)> {
        self.notes.get(&id).copied()
    }

    /// Find the event that owns a note in the written score, following grace links.
    pub fn owner(&self, id: Uuid) -> Option<usize> {
        self.owners.get(&id).copied()
    }

    pub fn new(track: &'a Track, timeline: &Timeline) -> Self {
        let mut result = Self {
            events: track
                .events
                .iter()
                .map(|e| Written {
                    measure: e.measure as usize,
                    offset: e.offset_ticks,
                    duration: e.duration_ticks,
                })
                .collect(),
            notes: HashMap::new(),
            owners: HashMap::new(),
        };
        let mut ordered: Vec<_> = track
            .events
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                timeline
                    .starts()
                    .get(e.measure as usize)
                    .map(|&start| (e.voice, start + Tick::from(e.offset_ticks), i))
            })
            .collect();
        ordered.sort_unstable();
        let mut previous = None;
        let mut adjusted = vec![false; track.events.len()];
        let mut graces = Vec::new();
        for &(voice, start, index) in &ordered {
            let event = &track.events[index];
            if let EventKind::Chord(notes) = &event.kind {
                for note in notes {
                    result.notes.insert(note.id, (index, note));
                    result.owners.insert(note.id, index);
                    if let Some((target, timing)) = grace_link(note) {
                        graces.push((
                            start,
                            index,
                            note.id,
                            target,
                            timing,
                            previous.filter(|&(v, _, _)| v == voice),
                        ));
                    }
                }
            }
            previous = Some((voice, start, index));
        }
        graces.sort_unstable_by_key(|&(start, ..)| std::cmp::Reverse(start));
        let tagged: HashMap<_, _> = graces
            .iter()
            .filter_map(|&(_, index, _, target, timing, _)| {
                let timing = timing.filter(|timing| !timing.on_beat)?;
                Some((index, (result.note(target)?.0, timing)))
            })
            .collect();
        let mut group_borrow = HashMap::new();
        for &(start, index, id, target, timing, previous) in &graces {
            if let Some(&owner) = result.owners.get(&target) {
                result.owners.insert(id, owner);
            }
            let Some(&(target_index, _)) = result.notes.get(&target) else {
                continue;
            };
            let grace = &track.events[index];
            let principal = &track.events[target_index];
            if let Some(timing) = timing.filter(|t| t.on_beat) {
                if grace.measure == principal.measure
                    && grace.offset_ticks + grace.duration_ticks
                        == result.events[target_index].offset
                    && timing.borrowed_ticks <= grace.duration_ticks
                {
                    let written = &mut result.events[target_index];
                    written.offset -= timing.borrowed_ticks;
                    written.duration += timing.borrowed_ticks;
                    adjusted[target_index] = true;
                }
                continue;
            }
            if let Some((_, before_start, before)) = previous {
                let prior = &track.events[before];
                let borrowed = timing.map_or(grace.duration_ticks, |t| t.borrowed_ticks)
                    + group_borrow.get(&index).copied().unwrap_or(0);
                if timing.is_some()
                    && tagged
                        .get(&before)
                        .is_some_and(|&(owner, _)| owner == target_index)
                    && before_start + Tick::from(prior.duration_ticks) == start
                {
                    group_borrow.insert(before, borrowed);
                    continue;
                }
                let combined = prior.duration_ticks + borrowed;
                if borrowed > 0
                    && !adjusted[before]
                    && before_start + Tick::from(prior.duration_ticks) == start
                    && prior.measure == grace.measure
                    && (timing.is_some()
                        || (!Rhythm::from_ticks(prior.duration_ticks).exact
                            && Rhythm::from_ticks(combined).exact))
                {
                    result.events[before].duration = combined;
                    adjusted[before] = true;
                    continue;
                }
            }
            // Older archives have no explicit on-beat marker. Recover an
            // adjacent shortened principal only when the result is conventional.
            if timing.is_none()
                && !adjusted[target_index]
                && grace.measure == principal.measure
                && grace.offset_ticks + grace.duration_ticks == principal.offset_ticks
                && !Rhythm::from_ticks(principal.duration_ticks).exact
                && Rhythm::from_ticks(principal.duration_ticks + grace.duration_ticks).exact
            {
                let written = &mut result.events[target_index];
                written.offset = grace.offset_ticks;
                written.duration += grace.duration_ticks;
                adjusted[target_index] = true;
            }
        }
        result
    }
}

/// Recognized power-of-two note values and up to two dots at 480 PPQ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rhythm {
    pub stem: bool,
    pub flags: u8,
    pub dots: u8,
    pub exact: bool,
}

impl Rhythm {
    pub fn from_value(value: WrittenValue) -> Self {
        Self {
            stem: value.power > 0,
            flags: value.power.saturating_sub(2).max(0) as u8,
            dots: value.dots,
            exact: true,
        }
    }

    pub fn from_ticks(ticks: u32) -> Self {
        for (index, base) in [1920, 960, 480, 240, 120, 60, 30, 15]
            .into_iter()
            .enumerate()
        {
            for (duration, dots) in [
                (Some(base), 0),
                ((base % 2 == 0).then_some(base * 3 / 2), 1),
                ((base % 4 == 0).then_some(base * 7 / 4), 2),
            ] {
                if duration == Some(ticks) {
                    return Self {
                        stem: index != 0,
                        flags: index.saturating_sub(2) as u8,
                        dots,
                        exact: true,
                    };
                }
            }
        }
        Self {
            stem: true,
            flags: 0,
            dots: 0,
            exact: false,
        }
    }
}
