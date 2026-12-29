//! Writing, moving, tying and deleting notes.
use std::collections::BTreeSet;

use uuid::Uuid;

use super::{
    BUSY, EditError, History, Length, Place, RECORDED, Result, View, bar_ticks, event_at,
    event_notes, fail, fallback, find_note, grace, main_voice, note_at, note_mut, rhythm, starts,
    technique,
};
use crate::{
    arrangement,
    engraving::grace_link,
    music::{Event, EventKind, Fingering, Note, Pitch, Tick, Track},
    project::Project,
    transport::Timeline,
};

pub(super) const VELOCITY: u8 = 95;

/// One way to play a pitch at a place in the score.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub position: Fingering,
    /// Another note is using this string at the same time.
    pub busy: bool,
}

/// Every position for a pitch, from the highest string to the lowest. `ignore` lists notes that
/// would move out of the way, such as the one being changed.
pub fn choices(
    project: &Project,
    view: View,
    place: Place,
    ticks: u32,
    pitch: Pitch,
    ignore: &[Uuid],
) -> Result<Vec<Choice>> {
    let track = view.track(project)?;
    let tuning = view.tuning(project)?;
    let starts = starts(&project.song);
    let from = starts.get(place.measure as usize).copied().unwrap_or(0) + Tick::from(place.offset);
    let used = used_strings(
        project,
        view,
        track,
        &starts,
        (from, from + Tick::from(ticks)),
        ignore,
    );
    let mut choices: Vec<_> = arrangement::positions(tuning, pitch)
        .map(|position| Choice {
            position,
            busy: used.contains(&position.string),
        })
        .collect();
    choices.sort_by_key(|choice| {
        std::cmp::Reverse(tuning.open_strings()[choice.position.string as usize])
    });
    Ok(choices)
}

/// The free position that suits the notes around it best.
pub fn suggest(
    project: &Project,
    view: View,
    place: Place,
    ticks: u32,
    choices: &[Choice],
    ignore: &[Uuid],
) -> Option<Fingering> {
    let free: Vec<_> = choices
        .iter()
        .filter(|choice| !choice.busy)
        .map(|choice| choice.position)
        .collect();
    if free.len() < 2 {
        return free.first().copied();
    }
    let track = view.track(project).ok()?;
    let starts = starts(&project.song);
    let timeline = Timeline::new(&project.song);
    let neighbor = |place: Place, ticks: u32, options: Vec<Fingering>| {
        let start = starts[place.measure as usize] + Tick::from(place.offset);
        let end = start + Tick::from(ticks);
        arrangement::Neighbor {
            start,
            end,
            seconds: (
                timeline.seconds_at(start as f64),
                timeline.seconds_at(end as f64),
            ),
            options,
        }
    };
    let mut notes: Vec<_> = track
        .events
        .iter()
        .filter(|event| event.measure.abs_diff(place.measure) <= 1)
        .flat_map(|event| event_notes(event).iter().map(move |note| (event, note)))
        .filter(|(_, note)| !ignore.contains(&note.id))
        .filter_map(|(event, note)| {
            let position = view.fingering(project, note)?;
            Some(neighbor(
                Place::of(event),
                event.duration_ticks,
                vec![position],
            ))
        })
        .collect();
    notes.push(neighbor(place, ticks, free));
    arrangement::suggest(view.tuning(project).ok()?, view.capo(project), notes)
}

/// Positions for a note that already exists.
pub fn free_choices(project: &Project, view: View, note: Uuid) -> Result<Vec<Choice>> {
    let track = view.track(project)?;
    let (event, found) =
        find_note(track, note).ok_or_else(|| EditError("That note no longer exists.".into()))?;
    let chain = chain(track, note);
    choices(
        project,
        view,
        Place::of(event),
        event.duration_ticks,
        found.pitch,
        &chain,
    )
}

pub(super) fn used_strings(
    project: &Project,
    view: View,
    track: &Track,
    starts: &[Tick],
    (from, to): (Tick, Tick),
    ignore: &[Uuid],
) -> BTreeSet<u32> {
    track
        .events
        .iter()
        .filter(|event| {
            let start = starts[event.measure as usize] + Tick::from(event.offset_ticks);
            start < to && start + Tick::from(event.duration_ticks) > from
        })
        .flat_map(event_notes)
        .filter(|note| !ignore.contains(&note.id))
        .filter_map(|note| view.fingering(project, note))
        .map(|position| position.string)
        .collect()
}

/// A note with everything tied to it. They share one pitch and one string.
pub(super) fn chain(track: &Track, id: Uuid) -> Vec<Uuid> {
    let links: std::collections::HashMap<Uuid, Uuid> = track
        .events
        .iter()
        .flat_map(event_notes)
        .filter_map(|note| Some((note.id, note.tie_to?)))
        .collect();
    let back: std::collections::HashMap<Uuid, Uuid> =
        links.iter().map(|(from, to)| (*to, *from)).collect();
    let mut first = id;
    while let Some(previous) = back.get(&first) {
        first = *previous;
    }
    let mut chain = vec![first];
    while let Some(next) = links.get(chain.last().unwrap_or(&first)) {
        chain.push(*next);
    }
    chain
}

pub(super) fn writable(track: &Track) -> Result<()> {
    if track.performance.is_some() {
        fail(RECORDED)
    } else {
        Ok(())
    }
}

/// Writes a fret at a place, replacing whatever was on that string.
pub(super) fn write(
    project: &mut Project,
    view: View,
    place: Place,
    position: Fingering,
    length: Length,
) -> Result<Uuid> {
    let tuning = view.tuning(project)?;
    let pitch = tuning.pitch_at(position).map_err(|_| {
        EditError(format!(
            "This instrument has {} frets here.",
            tuning.fret_count()
        ))
    })?;
    if !(0..=127).contains(&pitch.0) {
        return fail("That note is outside the playable range.");
    }
    if let Some(note) = note_at(project, view, place, position.string) {
        let id = note.id;
        if note.pitch != pitch {
            let chain = chain(view.track(project)?, id);
            let own = view.arrangement.is_none();
            let track = view.track_mut(project)?;
            for id in &chain {
                if let Some(note) = note_mut(track, *id) {
                    note.pitch = pitch;
                    note.fingering = None;
                }
            }
            technique::relink(track, &chain);
            for id in chain {
                if own {
                    view.set_fingering(project, id, position)?;
                } else {
                    place_elsewhere(project, view, id)?;
                    view.set_fingering(project, id, position)?;
                }
            }
        }
        return Ok(id);
    }
    let track = view.track(project)?;
    let voice = main_voice(track, place.measure);
    let velocity = track
        .events
        .iter()
        .rfind(|event| Place::of(event) <= place && !event_notes(event).is_empty())
        .map_or(VELOCITY, |event| event_notes(event)[0].velocity);
    let note = Note {
        spelling: None,
        id: Uuid::new_v4(),
        pitch,
        fingering: None,
        velocity,
        tie_to: None,
        articulations: Vec::new(),
    };
    let id = note.id;
    let chord = event_at(track, place).filter(|event| !event_notes(event).is_empty());
    if let Some(ticks) = chord.map(|event| event.duration_ticks) {
        writable(track)?;
        let free = choices(project, view, place, ticks, pitch, &[])?
            .iter()
            .any(|choice| choice.position == position && !choice.busy);
        if !free {
            return fail(BUSY);
        }
        let track = view.track_mut(project)?;
        if let Some(index) = rhythm::chord_index(track, place)
            && let EventKind::Chord(notes) = &mut track.events[index].kind
        {
            notes.push(note);
        }
    } else {
        writable(track)?;
        let ticks = rhythm::reserve(&mut project.song, view.track, place, voice, length)?;
        rhythm::insert(
            view.track_mut(project)?,
            Event {
                measure: place.measure,
                voice,
                offset_ticks: place.offset,
                duration_ticks: ticks,
                kind: EventKind::Chord(vec![note]),
            },
        );
        rhythm::fill_measure(&mut project.song, view.track, place.measure, voice)?;
    }
    if view.arrangement.is_some() {
        place_elsewhere(project, view, id)?;
    }
    view.set_fingering(project, id, position)?;
    Ok(id)
}

/// Gives a note written in a saved arrangement a simple position in the original part too.
pub(super) fn place_elsewhere(project: &mut Project, view: View, id: Uuid) -> Result<()> {
    let original = View {
        arrangement: None,
        ..view
    };
    if original.tuning(project).is_err() {
        return Ok(());
    }
    let track = original.track(project)?;
    let Some((event, note)) = find_note(track, id) else {
        return Ok(());
    };
    let starts = starts(&project.song);
    let from = starts[event.measure as usize] + Tick::from(event.offset_ticks);
    let span = (from, from + Tick::from(event.duration_ticks));
    let used: Vec<_> = used_strings(project, original, track, &starts, span, &[id])
        .into_iter()
        .collect();
    let position = fallback(original.tuning(project)?, note.pitch, &used);
    if let Some(note) = note_mut(original.track_mut(project)?, id) {
        note.fingering = position;
    }
    Ok(())
}

/// Turns notes into rests. Grace notes leave together with the note they lead to.
pub(super) fn remove(track: &mut Track, mut ids: BTreeSet<Uuid>) {
    let graces: Vec<_> = track
        .events
        .iter()
        .flat_map(event_notes)
        .filter(|note| grace_link(note).is_some_and(|(target, _)| ids.contains(&target)))
        .map(|note| note.id)
        .collect();
    ids.extend(graces);
    grace::lift(track, |event| {
        event_notes(event).iter().all(|note| ids.contains(&note.id))
    });
    let recorded = track.performance.is_some();
    track.events.retain_mut(|event| {
        let EventKind::Chord(notes) = &mut event.kind else {
            return true;
        };
        notes.retain(|note| !ids.contains(&note.id));
        if notes.is_empty() {
            event.kind = EventKind::Rest;
            return !recorded;
        }
        true
    });
}

/// Notes that start between two places, both included.
pub(super) fn notes_between(track: &Track, from: Place, to: Place) -> BTreeSet<Uuid> {
    track
        .events
        .iter()
        .filter(|event| (from..=to).contains(&Place::of(event)))
        .flat_map(event_notes)
        .map(|note| note.id)
        .collect()
}

impl<L> History<L> {
    pub fn write(
        &mut self,
        project: &mut Project,
        view: View,
        place: Place,
        position: Fingering,
        length: Length,
    ) -> Result<Uuid> {
        self.run(project, "Write note", place, |project| {
            write(project, view, place, position, length)
        })
    }

    /// Writes a chord in a given shape, in place of the notes that start there.
    pub fn write_chord(
        &mut self,
        project: &mut Project,
        view: View,
        place: Place,
        shape: &[Fingering],
        length: Length,
    ) -> Result<()> {
        self.run(project, "Insert chord", place, |project| {
            let track = view.track(project)?;
            writable(track)?;
            let old = notes_between(track, place, place);
            remove(view.track_mut(project)?, old);
            for position in shape {
                write(project, view, place, *position, length)?;
            }
            Ok(())
        })
    }

    /// Turns a chord into a rest, or splits a longer rest.
    pub fn rest(
        &mut self,
        project: &mut Project,
        view: View,
        place: Place,
        length: Length,
    ) -> Result<()> {
        self.run(project, "Write rest", place, |project| {
            let track = view.track(project)?;
            writable(track)?;
            let voice = main_voice(track, place.measure);
            if rhythm::chord_index(track, place).is_some() {
                let ids = notes_between(track, place, place);
                remove(view.track_mut(project)?, ids);
                return Ok(());
            }
            let ticks = rhythm::reserve(&mut project.song, view.track, place, voice, length)?;
            rhythm::insert(
                view.track_mut(project)?,
                Event {
                    measure: place.measure,
                    voice,
                    offset_ticks: place.offset,
                    duration_ticks: ticks,
                    kind: EventKind::Rest,
                },
            );
            rhythm::fill_measure(&mut project.song, view.track, place.measure, voice)
        })
    }

    pub fn delete_note(
        &mut self,
        project: &mut Project,
        view: View,
        place: Place,
        note: Uuid,
    ) -> Result<()> {
        self.run(project, "Delete note", place, |project| {
            remove(view.track_mut(project)?, [note].into());
            Ok(())
        })
    }

    pub fn delete_range(
        &mut self,
        project: &mut Project,
        view: View,
        from: Place,
        to: Place,
    ) -> Result<()> {
        self.run(project, "Delete notes", from, |project| {
            let ids = notes_between(view.track(project)?, from, to);
            remove(view.track_mut(project)?, ids);
            Ok(())
        })
    }

    /// Changes the length of every chord between two places.
    pub fn set_length(
        &mut self,
        project: &mut Project,
        view: View,
        from: Place,
        to: Place,
        length: Length,
    ) -> Result<()> {
        self.run(project, "Change length", from, |project| {
            let track = view.track(project)?;
            writable(track)?;
            let chosen = || {
                track
                    .events
                    .iter()
                    .filter(|event| (from..=to).contains(&Place::of(event)))
                    .filter(|event| !event_notes(event).is_empty())
            };
            if from == to && chosen().any(grace::is_grace) {
                return fail("Grace notes are always short. Change the note they lead to instead.");
            }
            let mut chords: Vec<_> = chosen()
                .filter(|event| !grace::is_grace(event))
                .filter(|event| {
                    grace::written_ticks(track, event) != length.ticks()
                        || rhythm::in_tuplet(track, event) != length.triplet
                })
                .map(|event| (Place::of(event), event.voice, event_notes(event)[0].id))
                .collect();
            chords.sort_unstable();
            for (place, voice, id) in chords {
                // Grace notes step aside, so the note has its full written length again.
                let lifted = grace::lift(view.track_mut(project)?, |event| {
                    (event.measure, event.voice) == (place.measure, voice)
                });
                let at = find_note(view.track(project)?, id).map(|(event, _)| Place::of(event));
                if let Some(at) = at {
                    rhythm::set_length(&mut project.song, view.track, at, length)?;
                    rhythm::fill_measure(&mut project.song, view.track, at.measure, voice)?;
                }
                grace::reseat(&mut project.song, view.track, lifted)?;
            }
            Ok(())
        })
    }

    /// Turns the triplet at a place back into plain notes.
    pub fn plain(&mut self, project: &mut Project, view: View, place: Place) -> Result<()> {
        self.run(project, "Turn off triplet", place, |project| {
            let track = view.track_mut(project)?;
            writable(track)?;
            let voice = event_at(track, place)
                .map_or_else(|| main_voice(track, place.measure), |event| event.voice);
            let lifted = grace::lift(track, |event| {
                (event.measure, event.voice) == (place.measure, voice)
            });
            rhythm::plain(track, place, voice)?;
            grace::reseat(&mut project.song, view.track, lifted)
        })
    }

    /// Plays the same note on another string.
    pub fn refinger(
        &mut self,
        project: &mut Project,
        view: View,
        place: Place,
        note: Uuid,
        position: Fingering,
    ) -> Result<()> {
        self.run(project, "Change fingering", place, |project| {
            let ids = chain(view.track(project)?, note);
            for id in &ids {
                let found = free_choices(project, view, *id)?
                    .into_iter()
                    .find(|choice| choice.position == position);
                match found {
                    Some(choice) if !choice.busy => {}
                    Some(_) => return fail(BUSY),
                    None => return fail("This note can't be played there."),
                }
            }
            for id in ids {
                view.set_fingering(project, id, position)?;
            }
            Ok(())
        })
    }

    /// Moves a note to the next free string at the same pitch. Up means a higher string.
    pub fn move_string(
        &mut self,
        project: &mut Project,
        view: View,
        place: Place,
        note: Uuid,
        up: bool,
    ) -> Result<Fingering> {
        let current = find_note(view.track(project)?, note)
            .and_then(|(_, found)| view.fingering(project, found));
        let choices = free_choices(project, view, note)?;
        let at = choices
            .iter()
            .position(|choice| Some(choice.position) == current)
            .unwrap_or(0);
        let next = if up {
            choices[..at].iter().rev().find(|choice| !choice.busy)
        } else {
            choices.iter().skip(at + 1).find(|choice| !choice.busy)
        };
        let Some(next) = next.map(|choice| choice.position) else {
            return fail(if up {
                "No higher string is free for this note."
            } else {
                "No lower string is free for this note."
            });
        };
        self.refinger(project, view, place, note, next)?;
        Ok(next)
    }

    /// Ties the note at the cursor to the one before it, or takes that tie away. On a rest, it
    /// writes the previous note again and ties it.
    pub fn tie(
        &mut self,
        project: &mut Project,
        view: View,
        place: Place,
        string: u32,
        length: Length,
    ) -> Result<()> {
        self.run(project, "Tie", place, |project| {
            let track = view.track(project)?;
            writable(track)?;
            let starts = starts(&project.song);
            bar_ticks(&project.song, place.measure)?;
            let here = starts[place.measure as usize] + Tick::from(place.offset);
            let previous = track
                .events
                .iter()
                .filter(|event| {
                    starts[event.measure as usize]
                        + Tick::from(event.offset_ticks)
                        + Tick::from(event.duration_ticks)
                        == here
                })
                .flat_map(event_notes)
                .find_map(|note| {
                    view.fingering(project, note)
                        .filter(|position| position.string == string)
                        .map(|position| (note.id, note.tie_to, position))
                });
            let Some((source, tie, position)) = previous else {
                return fail("There is no note on this string right before the cursor.");
            };
            let current = note_at(project, view, place, string).map(|note| note.id);
            let target = match current {
                Some(id) if tie == Some(id) => None,
                Some(id) => {
                    let same = note_at(project, view, place, string)
                        .is_some_and(|note| view.fingering(project, note) == Some(position));
                    if !same {
                        return fail("Only two notes with the same fret can be tied.");
                    }
                    Some(id)
                }
                None => Some(write(project, view, place, position, length)?),
            };
            if let Some(note) = note_mut(view.track_mut(project)?, source) {
                note.tie_to = target;
            }
            Ok(())
        })
    }
}
