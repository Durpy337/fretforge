//! Writing on the notation staff: which pitch a line or space stands for, and where to play it.
use uuid::Uuid;

use super::{
    EditError, History, Length, Place, Result, View, event_at, event_notes, find_note, main_voice,
    notes,
};
use crate::{
    music::{Fingering, Key, Pitch},
    project::Project,
};

/// The pitch that a reader expects on a line or space: as the key has it, or as the last
/// accidental before it in the measure says. `ignore` lists notes that are being moved.
pub fn staff_pitch(
    project: &Project,
    view: View,
    place: Place,
    degree: i32,
    ignore: &[Uuid],
) -> Pitch {
    let key = project
        .song
        .measures
        .get(place.measure as usize)
        .map_or(Key::default(), |measure| measure.key);
    let Ok(track) = view.track(project) else {
        return key.pitch(degree);
    };
    // A note tied over from the measure before has no sign of its own.
    let tied = |id: Uuid| {
        let first = notes::chain(track, id)[0];
        first != id
            && find_note(track, first).is_some_and(|(event, _)| event.measure != place.measure)
    };
    track
        .events
        .iter()
        .filter(|event| event.measure == place.measure && event.offset_ticks < place.offset)
        .flat_map(|event| event_notes(event).iter().map(move |note| (event, note)))
        .filter(|(_, note)| !ignore.contains(&note.id))
        // Only a note the key itself writes here, so that the new one lands where it was put.
        .filter(|(_, note)| {
            key.spell(note.pitch, note.spelling).degree == degree
                && key.name(note.pitch).degree == degree
        })
        .filter(|(_, note)| !tied(note.id))
        .max_by_key(|(event, _)| event.offset_ticks)
        .map_or_else(|| key.pitch(degree), |(_, note)| note.pitch)
}

/// Where a new note would be played, or why it can't be.
pub fn staff_position(
    project: &Project,
    view: View,
    place: Place,
    pitch: Pitch,
    length: Length,
) -> Result<Fingering> {
    let track = view.track(project)?;
    let chord = event_at(track, place).filter(|event| !event_notes(event).is_empty());
    let ticks = chord.map_or(length.ticks(), |event| event.duration_ticks);
    // Without a chord to join, the note takes the place of what follows it in its voice.
    let voice = main_voice(track, place.measure);
    let replaced: Vec<Uuid> = track
        .events
        .iter()
        .filter(|event| {
            chord.is_none()
                && (event.measure, event.voice) == (place.measure, voice)
                && event.offset_ticks > place.offset
        })
        .flat_map(event_notes)
        .map(|note| note.id)
        .collect();
    let choices = notes::choices(project, view, place, ticks, pitch, &replaced)?;
    if choices.is_empty() {
        return Err(EditError(format!(
            "{pitch} can't be played on this instrument."
        )));
    }
    notes::suggest(project, view, place, ticks, &choices, &replaced).ok_or_else(|| {
        EditError(format!(
            "No string is free for {pitch} there. Another note is still playing."
        ))
    })
}

/// Where a note would be played after a change of pitch. It stays on its string if it can.
pub fn moved_position(
    project: &Project,
    view: View,
    note: Uuid,
    pitch: Pitch,
) -> Result<Fingering> {
    // Without the recordings and their audio, which can be large.
    let mut trial = Project::new(project.song.clone());
    trial.arrangements = project.arrangements.clone();
    let track = view.track(project)?;
    let (_, old) =
        find_note(track, note).ok_or_else(|| EditError("That note no longer exists.".into()))?;
    History::<()>::default().shift_notes(&mut trial, view, &[note], 0, pitch.0 - old.pitch.0)?;
    let (_, new) = find_note(view.track(&trial)?, note)
        .ok_or_else(|| EditError("That note no longer exists.".into()))?;
    view.fingering(&trial, new)
        .ok_or_else(|| EditError(format!("{pitch} can't be played on this instrument.")))
}

impl<L> History<L> {
    /// Writes a pitch at a place on the best free string. It joins a chord that is there, and
    /// otherwise takes the place of what follows, as a typed fret does.
    pub fn write_pitch(
        &mut self,
        project: &mut Project,
        view: View,
        place: Place,
        pitch: Pitch,
        length: Length,
    ) -> Result<Uuid> {
        let track = view.track(project)?;
        notes::writable(track)?;
        let same = track
            .events
            .iter()
            .filter(|event| Place::of(event) == place)
            .flat_map(event_notes)
            .find(|note| note.pitch == pitch);
        if let Some(note) = same {
            return Ok(note.id);
        }
        let position = staff_position(project, view, place, pitch, length)?;
        self.write(project, view, place, position, length)
    }
}
