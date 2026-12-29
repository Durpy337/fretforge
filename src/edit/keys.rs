//! Key signatures and the spelling of single notes. Neither changes a pitch.
use std::collections::HashMap;

use uuid::Uuid;

use super::{History, Pick, Place, Result, View, event_notes, fail, note_mut, notes};
use crate::{
    music::{EventKind, Key, Pitch, Song},
    project::Project,
};

/// How far a new key reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyRange {
    /// From the measure up to the next change of key.
    NextChange,
    WholeSong,
}

impl<L> History<L> {
    /// Changes the key signature from a measure on, or everywhere.
    pub fn set_key(
        &mut self,
        project: &mut Project,
        measure: u32,
        key: Key,
        range: KeyRange,
    ) -> Result<()> {
        self.run(
            project,
            "Change key signature",
            Place::new(measure, 0),
            |project| {
                let measures = &mut project.song.measures;
                match range {
                    KeyRange::WholeSong => measures.iter_mut().for_each(|bar| bar.key = key),
                    KeyRange::NextChange => {
                        let old = measures[measure as usize].key;
                        measures[measure as usize..]
                            .iter_mut()
                            .take_while(|bar| bar.key == old)
                            .for_each(|bar| bar.key = key);
                    }
                }
                Ok(())
            },
        )
    }

    /// Writes notes under their other name, such as D♭ for C♯. Doing it again goes back.
    pub fn respell(
        &mut self,
        project: &mut Project,
        view: View,
        near: Place,
        pick: Pick<'_>,
    ) -> Result<()> {
        self.run(project, "Switch sharp or flat", near, |project| {
            let track = view.track(project)?;
            let mut changes = HashMap::new();
            for id in pick.notes(track)? {
                let chain = notes::chain(track, id);
                let Some((event, note)) = super::find_note(track, chain[0]) else {
                    continue;
                };
                let key = project.song.measures[event.measure as usize].key;
                if let Some(spelling) = key.other_spelling(note.pitch, note.spelling) {
                    changes.extend(chain.into_iter().map(|id| (id, spelling)));
                }
            }
            if changes.is_empty() {
                return fail("This note is only written one way.");
            }
            let track = view.track_mut(project)?;
            for (id, spelling) in changes {
                if let Some(note) = note_mut(track, id) {
                    note.spelling = spelling;
                }
            }
            Ok(())
        })
    }
}

/// A chosen spelling belongs to one pitch. A note that moved follows the key again.
pub(super) fn forget_moved(old: &Song, song: &mut Song) {
    let spelled = |song: &Song| -> HashMap<Uuid, Pitch> {
        song.tracks
            .iter()
            .flat_map(|track| &track.events)
            .flat_map(event_notes)
            .filter(|note| note.spelling.is_some())
            .map(|note| (note.id, note.pitch))
            .collect()
    };
    let before = spelled(old);
    if before.is_empty() {
        return;
    }
    for event in song.tracks.iter_mut().flat_map(|track| &mut track.events) {
        if let EventKind::Chord(notes) = &mut event.kind {
            for note in notes {
                if before.get(&note.id).is_some_and(|old| *old != note.pitch) {
                    note.spelling = None;
                }
            }
        }
    }
}
