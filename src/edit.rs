//! Score editing without any GUI code.
//!
//! Every edit runs through [`History`], which repairs links, validates the whole project and
//! takes the edit back if anything is wrong. Measures always stay full: rests fill empty space.
mod clip;
mod grace;
mod history;
mod keys;
mod measures;
mod notes;
mod reshape;
mod rhythm;
mod roll;
mod staff;
mod technique;
#[cfg(test)]
mod tests;

pub use clip::Clip;
pub use grace::{grace, written_ticks};
pub use history::{Applied, History, Local};
pub use keys::KeyRange;
pub use measures::{Loss, Shift, sync_points};
pub use notes::{Choice, choices, free_choices, suggest};
pub use reshape::{chord_shape, chord_strings, row};
pub use rhythm::{Length, in_tuplet, next_place, previous_place};
pub use roll::{Block, NoteClip, blocks, grown, place_at, snap};
pub use staff::{moved_position, staff_pitch, staff_position};
pub use technique::{Bend, BendShape, Pick, Technique, bend, has};

use std::fmt;

use uuid::Uuid;

use crate::{
    arrangement,
    music::{Event, EventKind, Fingering, Note, Pitch, Song, Tick, Track, Tuning, ValidationError},
    project::{Arrangement, Project},
    recording::MusicalPosition,
};

/// A message that can be shown to the user as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditError(pub String);

impl fmt::Display for EditError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for EditError {}

impl From<ValidationError> for EditError {
    fn from(error: ValidationError) -> Self {
        // The score model names lanes. Say what that means on a guitar.
        Self(if error.0.starts_with("Overlapping events") {
            BUSY.into()
        } else {
            error.0
        })
    }
}

type Result<T, E = EditError> = std::result::Result<T, E>;

const BUSY: &str = "Another note is still playing on that string.";
const RECORDED: &str = "This part keeps its recorded MIDI timing, so its rhythm can't be changed in the tab. \
     Use the piano roll instead.";

fn fail<T>(text: &str) -> Result<T> {
    Err(EditError(text.into()))
}

/// A point in the written score.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Place {
    pub measure: u32,
    pub offset: u32,
}

impl Place {
    pub fn new(measure: u32, offset: u32) -> Self {
        Self { measure, offset }
    }

    fn of(event: &Event) -> Self {
        Self::new(event.measure, event.offset_ticks)
    }
}

/// The part being edited, and whose strings and frets are used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    pub track: Uuid,
    /// A saved arrangement of the track, or its own fingerings.
    pub arrangement: Option<Uuid>,
}

impl View {
    pub fn track(self, project: &Project) -> Result<&Track> {
        project
            .song
            .tracks
            .iter()
            .find(|track| track.id == self.track)
            .ok_or_else(|| EditError("This part no longer exists.".into()))
    }

    fn arrangement(self, project: &Project) -> Option<&Arrangement> {
        let id = self.arrangement?;
        project
            .arrangements
            .iter()
            .find(|item| item.id == id && item.track_id == self.track)
    }

    pub fn tuning(self, project: &Project) -> Result<&Tuning> {
        match self.arrangement(project) {
            Some(arrangement) => Some(&arrangement.tuning),
            None => self.track(project)?.instrument.tuning.as_ref(),
        }
        .ok_or_else(|| EditError("Choose a part with strings to write tablature.".into()))
    }

    pub fn capo(self, project: &Project) -> u16 {
        self.arrangement(project).map_or(0, |item| item.capo)
    }

    pub fn fingering(self, project: &Project, note: &Note) -> Option<Fingering> {
        match self.arrangement(project) {
            Some(arrangement) => arrangement.fingerings.get(&note.id).copied(),
            None => note.fingering,
        }
    }

    fn track_mut(self, project: &mut Project) -> Result<&mut Track> {
        project
            .song
            .tracks
            .iter_mut()
            .find(|track| track.id == self.track)
            .ok_or_else(|| EditError("This part no longer exists.".into()))
    }

    fn clear_fingering(self, project: &mut Project, note: Uuid) -> Result<()> {
        if let Some(id) = self.arrangement(project).map(|item| item.id) {
            if let Some(item) = project.arrangements.iter_mut().find(|item| item.id == id) {
                item.fingerings.remove(&note);
            }
        } else if let Some(note) = note_mut(self.track_mut(project)?, note) {
            note.fingering = None;
        }
        Ok(())
    }

    /// Stores a position in this view. The other views keep theirs.
    fn set_fingering(self, project: &mut Project, note: Uuid, position: Fingering) -> Result<()> {
        if let Some(id) = self.arrangement(project).map(|item| item.id) {
            if let Some(item) = project.arrangements.iter_mut().find(|item| item.id == id) {
                item.fingerings.insert(note, position);
            }
        } else if let Some(note) = note_mut(self.track_mut(project)?, note) {
            note.fingering = Some(position);
        }
        Ok(())
    }
}

fn event_notes(event: &Event) -> &[Note] {
    match &event.kind {
        EventKind::Chord(notes) => notes,
        EventKind::Rest => &[],
    }
}

fn find_note(track: &Track, id: Uuid) -> Option<(&Event, &Note)> {
    track.events.iter().find_map(|event| {
        event_notes(event)
            .iter()
            .find(|note| note.id == id)
            .map(|note| (event, note))
    })
}

fn note_mut(track: &mut Track, id: Uuid) -> Option<&mut Note> {
    track
        .events
        .iter_mut()
        .find_map(|event| match &mut event.kind {
            EventKind::Chord(notes) => notes.iter_mut().find(|note| note.id == id),
            EventKind::Rest => None,
        })
}

fn bar_ticks(song: &Song, measure: u32) -> Result<u32> {
    song.measures
        .get(measure as usize)
        .and_then(crate::music::Measure::duration_ticks)
        .ok_or_else(|| EditError("That measure is outside the song.".into()))
}

/// Where each measure starts, and where the song ends.
pub fn starts(song: &Song) -> Vec<Tick> {
    let mut start = 0;
    let mut starts = vec![0];
    for measure in &song.measures {
        start += Tick::from(measure.duration_ticks().unwrap_or(0));
        starts.push(start);
    }
    starts
}

/// The voice that new notes in a measure belong to.
pub fn main_voice(track: &Track, measure: u32) -> u16 {
    track
        .events
        .iter()
        .filter(|event| event.measure == measure)
        .map(|event| event.voice)
        .min()
        .unwrap_or(0)
}

/// The note on a string at exactly this place.
pub fn note_at(project: &Project, view: View, place: Place, string: u32) -> Option<&Note> {
    view.track(project).ok()?.events.iter().find_map(|event| {
        (Place::of(event) == place)
            .then(|| {
                event_notes(event).iter().find(|note| {
                    view.fingering(project, note)
                        .is_some_and(|position| position.string == string)
                })
            })
            .flatten()
    })
}

/// The event that starts here. Chords win over rests in other voices.
pub fn event_at(track: &Track, place: Place) -> Option<&Event> {
    let mut found = None;
    for event in track.events.iter().filter(|e| Place::of(e) == place) {
        if matches!(event.kind, EventKind::Chord(_)) {
            return Some(event);
        }
        found = found.or(Some(event));
    }
    found
}

/// Takes away positions of notes that are gone, or that no longer have the pitch of that position.
/// Returns the arrangement, the note and the position of each.
fn drop_stale_positions(project: &mut Project) -> Vec<(Uuid, Uuid, Fingering)> {
    let pitches: std::collections::HashMap<Uuid, (Uuid, Pitch)> = project
        .song
        .tracks
        .iter()
        .flat_map(|track| {
            track
                .events
                .iter()
                .flat_map(event_notes)
                .map(|note| (note.id, (track.id, note.pitch)))
        })
        .collect();
    let mut dropped = Vec::new();
    for item in &mut project.arrangements {
        item.fingerings.retain(|id, position| {
            let fits = pitches.get(id).is_some_and(|&(track, pitch)| {
                track == item.track_id && item.tuning.pitch_at(*position) == Ok(pitch)
            });
            if !fits {
                dropped.push((item.id, *id, *position));
            }
            fits
        });
    }
    dropped
}

/// Keeps everything that refers to notes consistent after a change.
fn repair(project: &mut Project) -> Result<()> {
    rhythm::relink_tuplets(&mut project.song);
    project.song.drop_broken_links()?;
    drop_stale_positions(project);
    for item in &mut project.arrangements {
        drop_overlaps(&project.song, item);
    }
    Ok(())
}

/// A longer note can run into the next one on the same string of another view. The later note
/// then has no position there, so it shows as unresolved instead of blocking the edit.
fn drop_overlaps(song: &Song, item: &mut Arrangement) {
    let Some(track) = song.tracks.iter().find(|track| track.id == item.track_id) else {
        return;
    };
    let starts = starts(song);
    let mut taken = Vec::new();
    for event in &track.events {
        let start = starts[event.measure as usize] + Tick::from(event.offset_ticks);
        for note in event_notes(event) {
            if let Some(position) = item.fingerings.get(&note.id) {
                let end = start + Tick::from(event.duration_ticks);
                taken.push((position.string, start, end, note.id));
            }
        }
    }
    taken.sort_unstable();
    let mut last = None;
    for (string, start, end, id) in taken {
        if last.is_some_and(|(other, until)| other == string && start < until) {
            item.fingerings.remove(&id);
        } else {
            last = Some((string, end));
        }
    }
}

/// Older sync points can name a note. If that note is gone, name its beat instead.
fn repair_markers(old: &Song, project: &mut Project) {
    let song = &project.song;
    let exists = |id: Uuid| {
        song.tracks
            .iter()
            .any(|track| find_note(track, id).is_some())
    };
    let same_measures = old.measures == song.measures;
    let beat = |id: Uuid| {
        let event = old
            .tracks
            .iter()
            .find_map(|track| find_note(track, id))
            .map(|(event, _)| event)?;
        let ticks = old.measures[event.measure as usize].meter.beat_ticks()?;
        (same_measures && event.offset_ticks.is_multiple_of(ticks)).then_some(
            MusicalPosition::Beat {
                measure: event.measure,
                beat: (event.offset_ticks / ticks) as u8,
            },
        )
    };
    for recording in &mut project.recordings {
        recording.markers.retain_mut(|marker| {
            let MusicalPosition::Note { note_id } = marker.position else {
                return true;
            };
            exists(note_id)
                || beat(note_id)
                    .map(|position| marker.position = position)
                    .is_some()
        });
    }
}

/// The easiest free position, for views other than the one being edited.
fn fallback(tuning: &Tuning, pitch: Pitch, used: &[u32]) -> Option<Fingering> {
    arrangement::positions(tuning, pitch)
        .filter(|position| !used.contains(&position.string))
        .min_by_key(|position| position.fret)
}
