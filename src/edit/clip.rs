//! Copying and pasting stretches of a part.
use std::collections::HashMap;

use uuid::Uuid;

use super::{
    EditError, History, Place, RECORDED, Result, View, bar_ticks, event_notes, fail, notes, rhythm,
    starts,
};
use crate::{
    arrangement,
    music::{Articulation, Event, EventKind, Fingering, Tick, Tuplet},
    project::Project,
};

/// Copied notes. Times count from the start of the copy.
#[derive(Clone)]
pub struct Clip {
    events: Vec<(Tick, Event)>,
    fingerings: HashMap<Uuid, Fingering>,
    tuplets: Vec<(Tick, Tuplet)>,
    length: Tick,
}

impl Clip {
    /// Copies the events that start between two places, both included.
    pub fn copy(project: &Project, view: View, from: Place, to: Place) -> Result<Self> {
        let track = view.track(project)?;
        if track.performance.is_some() {
            return fail(RECORDED);
        }
        let starts = starts(&project.song);
        let tick = |place: Place| starts[place.measure as usize] + Tick::from(place.offset);
        let base = tick(from);
        let events: Vec<_> = track
            .events
            .iter()
            .filter(|event| (from..=to).contains(&Place::of(event)))
            .map(|event| (tick(Place::of(event)) - base, event.clone()))
            .collect();
        if events
            .iter()
            .all(|(_, event)| event_notes(event).is_empty())
        {
            return fail("Select some notes to copy first.");
        }
        let mut tuplets = Vec::new();
        for group in &track.tuplets {
            let Some((start, end)) = group.bounds() else {
                continue;
            };
            let first = Place::new(group.measure, start);
            let last = group
                .members
                .iter()
                .map(|member| Place::new(group.measure, member.offset))
                .max()
                .unwrap_or(first);
            if first >= from && last <= to {
                tuplets.push((tick(first) - base, group.clone()));
            } else if Place::new(group.measure, end) > from && first <= to {
                return fail("Select the whole triplet to copy it.");
            }
        }
        Ok(Self {
            fingerings: events
                .iter()
                .flat_map(|(_, event)| event_notes(event))
                .filter_map(|note| Some((note.id, view.fingering(project, note)?)))
                .collect(),
            length: events
                .iter()
                .map(|(at, event)| at + Tick::from(event.duration_ticks))
                .max()
                .unwrap_or(0),
            events,
            tuplets,
        })
    }
}

fn paste(project: &mut Project, view: View, place: Place, clip: &Clip) -> Result<Place> {
    if view.track(project)?.performance.is_some() {
        return fail(RECORDED);
    }
    let starts = starts(&project.song);
    let end = *starts.last().unwrap_or(&0);
    let base = starts[place.measure as usize] + Tick::from(place.offset);
    if base + clip.length > end {
        return fail("Add more measures first. The copied notes run past the end of the song.");
    }
    let locate = |tick: Tick| {
        let measure = starts.partition_point(|start| *start <= tick) - 1;
        Place::new(measure as u32, (tick - starts[measure]) as u32)
    };
    let mut voices: Vec<_> = clip.events.iter().map(|(_, event)| event.voice).collect();
    voices.sort_unstable();
    voices.dedup();
    let last = locate(base + clip.length - 1).measure;
    for measure in place.measure..=last {
        let bar = bar_ticks(&project.song, measure)?;
        let start = starts[measure as usize];
        let from = base.max(start) - start;
        let to = (base + clip.length).min(start + Tick::from(bar)) - start;
        let track = view.track_mut(project)?;
        for &voice in &voices {
            rhythm::clear(track, measure, voice, from as u32, to as u32)?;
        }
    }
    let ids: HashMap<Uuid, Uuid> = clip
        .events
        .iter()
        .flat_map(|(_, event)| event_notes(event))
        .map(|note| (note.id, Uuid::new_v4()))
        .collect();
    let tuning = view.tuning(project)?.clone();
    let mut positions = Vec::new();
    for (at, event) in &clip.events {
        let to = locate(base + at);
        let mut event = event.clone();
        if to.offset + event.duration_ticks > bar_ticks(&project.song, to.measure)? {
            return fail("A copied note would cross the end of a measure here.");
        }
        (event.measure, event.offset_ticks) = (to.measure, to.offset);
        if let EventKind::Chord(notes) = &mut event.kind {
            let mut used = Vec::new();
            for note in notes.iter() {
                let same = clip.fingerings.get(&note.id).filter(|position| {
                    tuning.pitch_at(**position) == Ok(note.pitch)
                        && !used.contains(&position.string)
                });
                let position = same.copied().or_else(|| {
                    arrangement::positions(&tuning, note.pitch)
                        .filter(|position| !used.contains(&position.string))
                        .min_by_key(|position| position.fret)
                });
                let Some(position) = position else {
                    return Err(EditError(format!(
                        "{} can't be played on this instrument.",
                        note.pitch
                    )));
                };
                used.push(position.string);
                positions.push((ids[&note.id], position));
            }
            for note in notes {
                note.id = ids[&note.id];
                note.fingering = None;
                note.tie_to = note.tie_to.and_then(|id| ids.get(&id).copied());
                note.articulations.retain_mut(|mark| match mark {
                    Articulation::Transition { target, .. }
                    | Articulation::GraceNote { target, .. } => {
                        ids.get(target).map(|id| *target = *id).is_some()
                    }
                    _ => true,
                });
            }
        }
        rhythm::insert(view.track_mut(project)?, event);
    }
    for (at, group) in &clip.tuplets {
        let to = locate(base + at);
        let mut group = group.clone();
        let old = group.bounds().map_or(0, |(start, _)| start);
        group.measure = to.measure;
        for member in &mut group.members {
            member.offset = member.offset - old + to.offset;
            member.note = member.note.and_then(|id| ids.get(&id).copied());
        }
        view.track_mut(project)?.tuplets.push(group);
    }
    for (id, position) in positions {
        view.set_fingering(project, id, position)?;
    }
    for measure in place.measure..=last {
        for &voice in &voices {
            rhythm::fill_measure(&mut project.song, view.track, measure, voice)?;
        }
    }
    let after = base + clip.length;
    Ok(if after < end { locate(after) } else { place })
}

impl<L> History<L> {
    /// Replaces what follows a place with copied notes. Returns the place after them.
    pub fn paste(
        &mut self,
        project: &mut Project,
        view: View,
        place: Place,
        clip: &Clip,
    ) -> Result<Place> {
        self.run(project, "Paste", place, |project| {
            paste(project, view, place, clip)
        })
    }

    pub fn cut(
        &mut self,
        project: &mut Project,
        view: View,
        from: Place,
        to: Place,
    ) -> Result<Clip> {
        let clip = Clip::copy(project, view, from, to)?;
        self.run(project, "Cut", from, |project| {
            let ids = notes::notes_between(view.track(project)?, from, to);
            notes::remove(view.track_mut(project)?, ids);
            Ok(())
        })?;
        Ok(clip)
    }
}
