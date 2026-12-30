use std::collections::BTreeMap;

use super::*;
use crate::{
    audio::repeats::PlaybackMap,
    music::{
        Articulation, ChordKind, Direction, HarmonicKind, Instrument, Meter, Mixer, Scale,
        ScaleKind, Tempo, TransitionTechnique, VibratoWidth,
    },
    recording::{
        Marker, Milliseconds, Recording,
        sync::{SyncMarker, SyncPosition},
    },
    transport::Timeline,
};

mod reshape;
mod roll;

const EIGHTH: Length = Length {
    value: 3,
    dotted: false,
    triplet: false,
};
const QUARTER: Length = Length { value: 2, ..EIGHTH };
const TRIPLET: Length = Length {
    triplet: true,
    ..EIGHTH
};

struct Desk {
    project: Project,
    history: History,
    view: View,
}

impl Desk {
    fn new(measures: usize) -> Self {
        let mut song = Song::blank();
        let bar = song.measures[0].clone();
        song.measures = vec![bar; measures];
        let track = Uuid::new_v4();
        song.tracks.push(Track {
            id: track,
            name: "Guitar".into(),
            instrument: Instrument {
                name: "Guitar".into(),
                tuning: Some(standard()),
                preset: None,
                library: None,
                sound: None,
            },
            mixer: Mixer::default(),
            events: Vec::new(),
            articulation_spans: Vec::new(),
            spare: Vec::new(),
            tuplets: Vec::new(),
            performance: None,
        });
        Self {
            project: Project::new(song),
            history: History::default(),
            view: View {
                track,
                arrangement: None,
            },
        }
    }

    fn write(&mut self, measure: u32, offset: u32, string: u32, fret: u16, length: Length) -> Uuid {
        self.try_write(measure, offset, string, fret, length)
            .unwrap()
    }

    fn try_write(
        &mut self,
        measure: u32,
        offset: u32,
        string: u32,
        fret: u16,
        length: Length,
    ) -> Result<Uuid> {
        self.history.write(
            &mut self.project,
            self.view,
            Place::new(measure, offset),
            Fingering { string, fret },
            length,
        )
    }

    fn arrange(&mut self) -> View {
        let mut open = standard().open_strings().to_vec();
        open[0].0 -= 2;
        let id = Uuid::new_v4();
        self.project.arrangements.push(Arrangement {
            id,
            title: "Drop D".into(),
            track_id: self.view.track,
            tuning: Tuning::new(open, 24).unwrap(),
            capo: 0,
            profile: None,
            fingerings: BTreeMap::new(),
        });
        View {
            arrangement: Some(id),
            ..self.view
        }
    }

    fn delete(&mut self, measure: u32, offset: u32, string: u32) {
        let place = Place::new(measure, offset);
        let note = note_at(&self.project, self.view, place, string).unwrap().id;
        self.history
            .delete_note(&mut self.project, self.view, place, note)
            .unwrap();
    }

    fn track(&self) -> &Track {
        &self.project.song.tracks[0]
    }

    /// Offset, length and note count of each event in a measure.
    fn bar(&self, measure: u32) -> Vec<(u32, u32, usize)> {
        let mut bar: Vec<_> = self
            .track()
            .events
            .iter()
            .filter(|event| event.measure == measure)
            .map(|event| {
                (
                    event.offset_ticks,
                    event.duration_ticks,
                    event_notes(event).len(),
                )
            })
            .collect();
        bar.sort_unstable();
        bar
    }

    fn note(&self, id: Uuid) -> &Note {
        find_note(self.track(), id).unwrap().1
    }

    fn undo(&mut self) {
        self.history
            .undo(&mut self.project, &mut ())
            .unwrap()
            .unwrap();
    }

    fn redo(&mut self) {
        self.history
            .redo(&mut self.project, &mut ())
            .unwrap()
            .unwrap();
    }
}

fn standard() -> Tuning {
    Tuning::new([40, 45, 50, 55, 59, 64].map(Pitch).to_vec(), 24).unwrap()
}

#[test]
fn writing_keeps_measures_full_and_longer_notes_replace_what_follows() {
    let mut desk = Desk::new(1);
    desk.write(0, 0, 0, 3, EIGHTH);
    assert_eq!(
        desk.bar(0),
        [(0, 240, 1), (240, 240, 0), (480, 480, 0), (960, 960, 0)]
    );
    desk.write(0, 240, 0, 5, EIGHTH);
    desk.write(0, 480, 1, 5, QUARTER);
    desk.write(0, 0, 1, 5, EIGHTH);
    assert_eq!(desk.bar(0)[0], (0, 240, 2), "same beat makes a chord");
    let place = Place::new(0, 0);
    desk.history
        .set_length(&mut desk.project, desk.view, place, place, QUARTER)
        .unwrap();
    assert_eq!(desk.bar(0), [(0, 480, 2), (480, 480, 1), (960, 960, 0)]);
    desk.history
        .set_length(&mut desk.project, desk.view, place, place, EIGHTH)
        .unwrap();
    assert_eq!(desk.bar(0)[..2], [(0, 240, 2), (240, 240, 0)]);
}

#[test]
fn a_note_may_not_cross_the_barline_or_leave_the_neck() {
    let mut desk = Desk::new(2);
    desk.write(0, 1680, 0, 3, EIGHTH);
    let before = desk.project.clone();
    let error = desk.try_write(0, 1440, 0, 3, Length { value: 0, ..EIGHTH });
    assert_eq!(
        error.unwrap_err().0,
        "A whole note doesn't fit in the rest of this measure."
    );
    let error = desk.try_write(0, 0, 0, 25, EIGHTH).unwrap_err();
    assert_eq!(error.0, "This instrument has 24 frets here.");
    let place = Place::new(0, 1680);
    assert!(
        desk.history
            .set_length(&mut desk.project, desk.view, place, place, QUARTER)
            .is_err()
    );
    assert_eq!(desk.project, before);
}

#[test]
fn triplets_fill_three_slots_and_turn_back_into_plain_notes() {
    let mut desk = Desk::new(1);
    desk.write(0, 0, 0, 3, TRIPLET);
    assert_eq!(
        desk.bar(0)[..4],
        [(0, 160, 1), (160, 160, 0), (320, 160, 0), (480, 480, 0)]
    );
    desk.write(0, 160, 0, 5, TRIPLET);
    let third = desk.write(0, 320, 0, 7, QUARTER);
    assert_eq!(desk.track().tuplets[0].members[2].note, Some(third));
    let place = Place::new(0, 0);
    let refused = desk.history.plain(&mut desk.project, desk.view, place);
    assert_eq!(
        refused.unwrap_err().0,
        "Delete the third note of the triplet first."
    );
    desk.delete(0, 320, 0);
    desk.history
        .plain(&mut desk.project, desk.view, place)
        .unwrap();
    assert!(desk.track().tuplets.is_empty());
    assert_eq!(desk.bar(0)[..2], [(0, 240, 1), (240, 240, 1)]);
}

#[test]
fn undo_reaches_past_an_arrangement_saved_later() {
    let mut desk = Desk::new(1);
    let first = desk.write(0, 0, 2, 5, EIGHTH);
    let second = desk.write(0, 240, 2, 7, EIGHTH);
    desk.arrange();
    for (id, fret) in [(first, 5), (second, 7)] {
        desk.project.arrangements[0]
            .fingerings
            .insert(id, Fingering { string: 2, fret });
    }
    let before = desk.project.clone();
    desk.undo();
    assert_eq!(desk.project.arrangements[0].fingerings.len(), 1);
    desk.undo();
    assert!(desk.project.arrangements[0].fingerings.is_empty());
    desk.redo();
    desk.redo();
    assert_eq!(desk.project, before);
}

#[test]
fn deleting_a_note_removes_its_links_and_arranged_position() {
    let mut desk = Desk::new(1);
    let first = desk.write(0, 0, 2, 5, EIGHTH);
    let second = desk.write(0, 240, 2, 7, EIGHTH);
    if let Some(note) = note_mut(&mut desk.project.song.tracks[0], first) {
        note.articulations.push(Articulation::Transition {
            technique: TransitionTechnique::HammerOn,
            target: second,
        });
    }
    let arranged = desk.arrange();
    for (id, fret) in [(first, 5), (second, 7)] {
        desk.project.arrangements[0]
            .fingerings
            .insert(id, Fingering { string: 2, fret });
    }
    desk.project.validate().unwrap();
    let before = desk.project.clone();
    desk.delete(0, 240, 2);
    assert!(desk.note(first).articulations.is_empty());
    assert_eq!(desk.project.arrangements[0].fingerings.len(), 1);
    desk.undo();
    assert_eq!(desk.project, before);

    // Fixing a fingering in one view leaves the other alone.
    let place = Place::new(0, 0);
    let moved = desk
        .history
        .move_string(&mut desk.project, arranged, place, first, false)
        .unwrap();
    assert_eq!(
        moved,
        Fingering {
            string: 1,
            fret: 10
        }
    );
    assert_eq!(
        desk.note(first).fingering,
        Some(Fingering { string: 2, fret: 5 })
    );
}

#[test]
fn a_busy_string_is_refused_and_listed_as_busy() {
    let mut desk = Desk::new(1);
    let high = desk.write(0, 0, 4, 5, EIGHTH);
    desk.write(0, 0, 3, 2, EIGHTH);
    let choices = free_choices(&desk.project, desk.view, high).unwrap();
    let summary: Vec<_> = choices
        .iter()
        .map(|c| (c.position.string, c.position.fret, c.busy))
        .collect();
    assert_eq!(
        summary,
        [
            (5, 0, false),
            (4, 5, false),
            (3, 9, true),
            (2, 14, false),
            (1, 19, false),
            (0, 24, false)
        ]
    );
    let position = Fingering { string: 3, fret: 9 };
    let place = Place::new(0, 0);
    let refused = desk
        .history
        .refinger(&mut desk.project, desk.view, place, high, position);
    assert_eq!(refused.unwrap_err().0, BUSY);
    // Moving steps over the string in use.
    let moved = desk
        .history
        .move_string(&mut desk.project, desk.view, place, high, false)
        .unwrap();
    assert_eq!(moved.string, 2);
}

#[test]
fn suggested_positions_stay_near_the_notes_around_them() {
    for (neighbors, expected) in [([5, 7, 5], 1), ([0, 2, 3], 2), ([12, 14, 12], 0)] {
        let mut desk = Desk::new(1);
        for (offset, fret) in [0, 240, 720].into_iter().zip(neighbors) {
            desk.write(0, offset, if expected == 0 { 1 } else { 2 }, fret, EIGHTH);
        }
        let place = Place::new(0, 480);
        let choices = choices(&desk.project, desk.view, place, 240, Pitch(52), &[]).unwrap();
        let position = suggest(&desk.project, desk.view, place, 240, &choices, &[]).unwrap();
        assert_eq!(position.string, expected, "{neighbors:?}");
    }
}

#[test]
fn ties_cross_barlines_and_tied_notes_change_together() {
    let mut desk = Desk::new(2);
    let first = desk.write(0, 1440, 1, 3, QUARTER);
    let place = Place::new(1, 0);
    desk.history
        .tie(&mut desk.project, desk.view, place, 1, EIGHTH)
        .unwrap();
    let second = desk.note(first).tie_to.unwrap();
    assert_eq!(desk.bar(1)[0], (0, 240, 1));
    desk.write(0, 1440, 1, 5, QUARTER);
    assert_eq!(desk.note(second).pitch, Pitch(50));
    assert_eq!(desk.note(first).tie_to, Some(second));
    desk.history
        .refinger(
            &mut desk.project,
            desk.view,
            place,
            second,
            Fingering { string: 2, fret: 0 },
        )
        .unwrap();
    assert_eq!(
        desk.note(first).fingering,
        Some(Fingering { string: 2, fret: 0 })
    );
    desk.history
        .tie(&mut desk.project, desk.view, place, 2, EIGHTH)
        .unwrap();
    assert_eq!(desk.note(first).tie_to, None);
}

#[test]
fn copy_and_paste_give_new_notes_with_their_own_links() {
    let mut desk = Desk::new(3);
    let first = desk.write(0, 0, 2, 5, TRIPLET);
    let second = desk.write(0, 160, 2, 7, TRIPLET);
    desk.write(0, 320, 2, 9, TRIPLET);
    if let Some(note) = note_mut(&mut desk.project.song.tracks[0], first) {
        note.articulations.push(Articulation::Transition {
            technique: TransitionTechnique::HammerOn,
            target: second,
        });
    }
    let partial = Clip::copy(
        &desk.project,
        desk.view,
        Place::new(0, 160),
        Place::new(0, 320),
    );
    assert!(partial.is_err(), "half a triplet cannot be copied");
    let clip = Clip::copy(
        &desk.project,
        desk.view,
        Place::new(0, 0),
        Place::new(0, 320),
    )
    .unwrap();
    let after = desk
        .history
        .paste(&mut desk.project, desk.view, Place::new(1, 480), &clip)
        .unwrap();
    assert_eq!(after, Place::new(1, 960));
    assert_eq!(
        desk.bar(1),
        [
            (0, 480, 0),
            (480, 160, 1),
            (640, 160, 1),
            (800, 160, 1),
            (960, 960, 0)
        ]
    );
    assert_eq!(desk.track().tuplets.len(), 2);
    let copy = note_at(&desk.project, desk.view, Place::new(1, 480), 2).unwrap();
    assert_ne!(copy.id, first);
    assert!(matches!(
        copy.articulations[0],
        Articulation::Transition { target, .. } if target != second
    ));
    let end = desk
        .history
        .paste(&mut desk.project, desk.view, Place::new(2, 1680), &clip);
    assert!(end.unwrap_err().0.starts_with("Add more measures first."));
}

#[test]
fn measures_move_tempos_sync_points_loops_and_repeats() {
    #[derive(Clone, PartialEq)]
    struct Loop((Tick, Tick), (Tick, Tick), Tick);
    impl Local for Loop {
        fn shift(&mut self, shift: &Shift) {
            self.0 = shift.range(self.0).unwrap_or_default();
            self.1 = shift.expanded_range(self.1).unwrap_or_default();
            self.2 = shift.point(self.2);
        }
    }
    let mut desk = Desk::new(4);
    desk.write(2, 0, 0, 3, EIGHTH);
    let song = &mut desk.project.song;
    song.measures[1].repeat_start = true;
    song.measures[2].repeat_end = Some(2);
    song.tempos.push(Tempo {
        tick: 3840,
        milli_bpm: 90_000,
    });
    let structure = PlaybackMap::expanded(song, &Timeline::new(song))
        .unwrap()
        .structure();
    let mut recording = Recording::youtube("Video".into(), "dQw4w9WgXcQ").unwrap();
    for (measure, occurrence, time) in [(0, 0, 0), (2, 0, 4000), (2, 1, 8000), (3, 0, 10_000)] {
        recording.sync_markers.push(SyncMarker {
            id: Uuid::new_v4(),
            position: SyncPosition {
                measure,
                offset_ticks: 0,
                occurrence,
            },
            timestamp: Milliseconds(time),
            score_structure: Some(structure),
            description: String::new(),
        });
    }
    recording.markers.push(Marker {
        position: MusicalPosition::Beat {
            measure: 3,
            beat: 1,
        },
        timestamp: Milliseconds(9000),
    });
    desk.project.recordings.push(recording);
    desk.project.validate().unwrap();
    assert_eq!(sync_points(&desk.project, 2), 2);
    assert_eq!(sync_points(&desk.project, 1), 0);

    let mut history = History::<Loop>::default();
    // The second range is the second pass of measure 3, with repeats written out.
    let original = Loop((3840, 5760), (7680, 9600), 4000);
    let mut local = original.clone();
    let before = desk.project.clone();
    history
        .add_measure(&mut desk.project, 2, &mut local)
        .unwrap();
    let song = &desk.project.song;
    assert_eq!(song.measures.len(), 5);
    assert_eq!(song.tempos[1].tick, 5760);
    assert_eq!(song.measures[3].repeat_end, Some(2));
    assert_eq!(desk.bar(2), [(0, 1920, 0)]);
    assert_eq!(desk.bar(3)[0], (0, 240, 1));
    let map = PlaybackMap::expanded(song, &Timeline::new(song)).unwrap();
    let markers = &desk.project.recordings[0].sync_markers;
    assert_eq!(markers[2].position.measure, 3);
    assert!(
        markers
            .iter()
            .all(|marker| marker.score_structure == Some(map.structure()))
    );
    assert!(local == Loop((5760, 7680), (11_520, 13_440), 5920));

    history.undo(&mut desk.project, &mut local).unwrap();
    assert_eq!(desk.project, before);
    assert!(local == original);

    history
        .delete_measure(&mut desk.project, 2, &mut local)
        .unwrap();
    assert_eq!(desk.project.song.measures[1].repeat_end, Some(2));
    assert_eq!(desk.project.recordings[0].sync_markers.len(), 2);
    assert_eq!(desk.project.song.tempos[1].tick, 3840);
    assert!(local.0 == (0, 0) && local.2 == 3840);
    // A setting changed after the edit is moved back instead of overwritten.
    local.2 = 100;
    history.undo(&mut desk.project, &mut local).unwrap();
    assert_eq!(desk.project, before);
    assert_eq!(local.2, 100);
}

#[test]
fn the_end_marker_follows_a_measure_added_at_the_end() {
    let mut desk = Desk::new(1);
    let mut recording = Recording::youtube("Video".into(), "dQw4w9WgXcQ").unwrap();
    for (offset_ticks, time) in [(0, 0), (1920, 2000)] {
        recording.sync_markers.push(SyncMarker {
            id: Uuid::new_v4(),
            position: SyncPosition {
                measure: 0,
                offset_ticks,
                occurrence: 0,
            },
            timestamp: Milliseconds(time),
            score_structure: None,
            description: String::new(),
        });
    }
    desk.project.recordings.push(recording);
    desk.project.validate().unwrap();
    desk.history
        .add_measure(&mut desk.project, 1, &mut ())
        .unwrap();
    let position = desk.project.recordings[0].sync_markers[1].position;
    assert_eq!((position.measure, position.offset_ticks), (1, 0));
    let last = desk.history.delete_measure(&mut desk.project, 1, &mut ());
    last.unwrap();
    let only = desk.history.delete_measure(&mut desk.project, 0, &mut ());
    assert_eq!(only.unwrap_err().0, "A song needs at least one measure.");
}

#[test]
fn recorded_midi_parts_allow_pitch_and_deleting_but_not_rhythm() {
    let mut desk = Desk::new(1);
    let id = desk.write(0, 0, 0, 3, EIGHTH);
    let track = &mut desk.project.song.tracks[0];
    track.events.retain(|event| !event_notes(event).is_empty());
    track.events[0].duration_ticks = 233;
    track.performance = Some(crate::music::ChannelPerformance {
        source_channel: 0,
        source_tracks: Vec::new(),
        source_bank: 0,
        events: Vec::new(),
    });
    desk.project.validate().unwrap();
    assert_eq!(
        desk.try_write(0, 480, 0, 3, EIGHTH).unwrap_err().0,
        RECORDED
    );
    assert_eq!(desk.try_write(0, 0, 1, 3, EIGHTH).unwrap_err().0, RECORDED);
    desk.write(0, 0, 0, 5, EIGHTH);
    assert_eq!(desk.note(id).pitch, Pitch(45));
    assert_eq!(desk.bar(0), [(0, 233, 1)]);
    desk.delete(0, 0, 0);
    assert!(desk.track().events.is_empty());
}

#[test]
fn the_cursor_steps_over_notes_and_through_rests() {
    let mut desk = Desk::new(2);
    desk.write(0, 0, 0, 3, QUARTER);
    let song = &desk.project.song;
    let mut place = Place::new(0, 0);
    let mut seen = vec![place];
    while let Some(next) = next_place(song, desk.track(), place, 480) {
        place = next;
        seen.push(place);
    }
    let expected: Vec<_> = (0..2)
        .flat_map(|measure| [0, 480, 960, 1440].map(|offset| Place::new(measure, offset)))
        .collect();
    assert_eq!(seen, expected);
    let mut back = vec![place];
    while let Some(previous) = previous_place(song, desk.track(), place, 480) {
        place = previous;
        back.push(place);
    }
    back.reverse();
    assert_eq!(back, expected);
}

#[test]
fn edits_made_elsewhere_stop_undo_instead_of_damaging_the_song() {
    let mut desk = Desk::new(2);
    desk.history
        .add_measure(&mut desk.project, 1, &mut ())
        .unwrap();
    desk.project.song.measures[2].section = Some("Verse".into());
    let before = desk.project.clone();
    assert!(desk.history.undo(&mut desk.project, &mut ()).is_err());
    assert_eq!(desk.project, before);
    assert_eq!(desk.history.undo_label(), None);
}

/// Thousands of random edits: the song stays valid, its measures stay full, and undo and redo
/// return exactly the same song.
#[test]
fn random_editing_stays_valid_full_and_fully_reversible() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut roll = |limit: u32| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % u64::from(limit)) as u32
    };
    for round in 0..12 {
        let mut desk = Desk::new(4);
        let arranged = desk.arrange();
        let original = desk.view;
        let start = desk.project.clone();
        let mut clip = None;
        let mut done = 0;
        for _ in 0..250 {
            desk.view = if roll(3) == 0 { arranged } else { original };
            let view = desk.view;
            let bars = desk.project.song.measures.len() as u32;
            let mut place = Place::new(roll(bars), 0);
            let length = Length {
                value: roll(6) as u8,
                dotted: roll(4) == 0,
                triplet: roll(5) == 0,
            };
            for _ in 0..roll(8) {
                let next = next_place(&desk.project.song, desk.track(), place, length.ticks());
                place = next.unwrap_or(place);
            }
            let to = Place::new(place.measure, place.offset + roll(960));
            let string = roll(6);
            let before = desk.project.clone();
            let label = desk.history.undo_label();
            let project = &mut desk.project;
            let history = &mut desk.history;
            let picked = note_at(project, view, place, string).map(|note| note.id);
            let result = match roll(22) {
                0..=6 => {
                    let fret = roll(26) as u16;
                    let position = Fingering { string, fret };
                    history
                        .write(project, view, place, position, length)
                        .map(|_| ())
                }
                7 => history.rest(project, view, place, length),
                8 => match note_at(project, view, place, string).map(|note| note.id) {
                    Some(id) => history.delete_note(project, view, place, id),
                    None => Ok(()),
                },
                9 => history.set_length(project, view, place, to, length),
                10 => history.tie(project, view, place, string, length),
                11 => match note_at(project, view, place, string).map(|note| note.id) {
                    Some(id) => history
                        .move_string(project, view, place, id, roll(2) == 0)
                        .map(|_| ()),
                    None => history.plain(project, view, place),
                },
                12 => Clip::copy(project, view, place, to).map(|copied| clip = Some(copied)),
                13 => clip.as_ref().map_or(Ok(()), |clip| {
                    history.paste(project, view, place, clip).map(|_| ())
                }),
                14 => history.add_measure(project, roll(bars + 1), &mut ()),
                15..=17 => {
                    let technique = TECHNIQUES[roll(TECHNIQUES.len() as u32) as usize];
                    let pick = match picked {
                        Some(id) if roll(2) == 0 => Pick::Note(id),
                        _ => Pick::Range(place, to),
                    };
                    history.technique(project, view, place, pick, technique)
                }
                18..=19 => picked.map_or(Ok(()), |id| {
                    history
                        .grace(project, view, place, id, roll(2) == 0)
                        .map(|_| ())
                }),
                20 if roll(3) == 0 => {
                    let (beats, denominator) =
                        [(4, 4), (3, 4), (6, 8), (7, 8), (5, 4)][roll(5) as usize];
                    let meter = Meter { beats, denominator };
                    history
                        .set_meter(project, place.measure, meter, roll(2) == 0, true, &mut ())
                        .map(|_| ())
                }
                20 => history.set_tempo(project, u64::from(roll(5000)), 60_000 + roll(3) * 1000),
                _ => match roll(3) {
                    0 => history.delete_measure(project, place.measure, &mut ()),
                    1 => history.cut(project, view, place, to).map(|_| ()),
                    _ => history.delete_range(project, view, place, to),
                },
            };
            desk.project.validate().unwrap();
            if let Err(error) = result {
                assert_eq!(desk.project, before, "{error}");
                assert_eq!(desk.history.undo_label(), label);
            } else if desk.project != before {
                done += 1;
            }
            for measure in 0..desk.project.song.measures.len() as u32 {
                let bar = desk.bar(measure);
                let full = desk.project.song.measures[measure as usize].duration_ticks();
                let total: u32 = bar.iter().map(|(_, length, _)| length).sum();
                assert!(
                    bar.is_empty() || Some(total) == full,
                    "round {round}, measure {measure}: {bar:?}"
                );
            }
        }
        assert!(done > 60, "round {round} only made {done} edits");
        let end = desk.project.clone();
        for _ in 0..done {
            desk.undo();
        }
        assert_eq!(desk.project, start);
        assert_eq!(desk.history.undo_label(), None);
        for _ in 0..done {
            desk.redo();
        }
        assert_eq!(desk.project, end);
    }
}

const TECHNIQUES: [Technique; 19] = [
    Technique::Legato,
    Technique::Slide { picked: false },
    Technique::Slide { picked: true },
    Technique::SlideIn(Direction::Up),
    Technique::SlideOut(Direction::Down),
    Technique::Bend(Some(Bend::FULL)),
    Technique::Bend(Some(Bend {
        cents: 50,
        shape: BendShape::PreBendRelease,
    })),
    Technique::Bend(None),
    Technique::Vibrato(VibratoWidth::Wide),
    Technique::PalmMute,
    Technique::LetRing,
    Technique::Dead,
    Technique::Harmonic(HarmonicKind::Pinch),
    Technique::Ghost,
    Technique::Staccato,
    Technique::TremoloPicking,
    Technique::Tapping,
    Technique::Dip,
    Technique::DiveBomb,
];

impl Desk {
    fn apply(&mut self, pick: Pick, technique: Technique) -> Result<()> {
        self.history.technique(
            &mut self.project,
            self.view,
            Place::default(),
            pick,
            technique,
        )
    }

    fn grace(&mut self, note: Uuid, on_beat: bool) -> Result<Place> {
        self.history.grace(
            &mut self.project,
            self.view,
            Place::default(),
            note,
            on_beat,
        )
    }

    fn meter(&mut self, measure: u32, meter: (u8, u8), onward: bool, sure: bool) -> Loss {
        let (beats, denominator) = meter;
        let meter = Meter { beats, denominator };
        self.history
            .set_meter(&mut self.project, measure, meter, onward, sure, &mut ())
            .unwrap()
    }
}

#[test]
fn every_technique_switches_on_and_off_and_matches_itself() {
    for technique in TECHNIQUES {
        let mut desk = Desk::new(1);
        let a = desk.write(0, 0, 2, 5, EIGHTH);
        desk.write(0, 240, 2, 7, EIGHTH);
        let plain = desk.project.clone();
        desk.apply(Pick::Note(a), technique).unwrap();
        if technique == Technique::Bend(None) {
            assert_eq!(desk.project, plain);
            continue;
        }
        assert!(has(desk.note(a), technique), "{technique:?}");
        let others = TECHNIQUES
            .iter()
            .filter(|other| other.name() != technique.name())
            .filter(|other| has(desk.note(a), **other));
        assert_eq!(others.count(), 0, "{technique:?}");
        let off = match technique {
            Technique::Bend(_) => Technique::Bend(None),
            other => other,
        };
        desk.apply(Pick::Note(a), off).unwrap();
        assert_eq!(desk.project, plain, "{technique:?}");
        desk.undo();
        assert!(has(desk.note(a), technique));
    }
}

#[test]
fn bends_read_back_as_they_were_chosen() {
    let mut desk = Desk::new(1);
    let note = desk.write(0, 0, 2, 5, EIGHTH);
    for shape in [
        BendShape::Bend,
        BendShape::BendRelease,
        BendShape::PreBend,
        BendShape::PreBendRelease,
    ] {
        for cents in [50, 100, 200, 300, 400] {
            let chosen = Bend { cents, shape };
            desk.apply(Pick::Note(note), Technique::Bend(Some(chosen)))
                .unwrap();
            assert_eq!(bend(desk.note(note)), Some(chosen));
            assert_eq!(desk.note(note).articulations.len(), 1);
        }
    }
}

#[test]
fn legato_follows_the_next_note_on_the_string() {
    let mut desk = Desk::new(2);
    let a = desk.write(0, 0, 2, 5, EIGHTH);
    let b = desk.write(0, 240, 2, 7, EIGHTH);
    let c = desk.write(0, 480, 2, 5, EIGHTH);
    let d = desk.write(0, 720, 3, 5, EIGHTH);
    let error = desk.apply(Pick::Note(c), Technique::Legato).unwrap_err();
    assert!(error.0.starts_with("There is no note right after"));
    let all = Pick::Range(Place::new(0, 0), Place::new(0, 720));
    desk.apply(all, Technique::Legato).unwrap();
    let link = |desk: &Desk, id| match desk.note(id).articulations.as_slice() {
        [Articulation::Transition { technique, target }] => Some((*technique, *target)),
        _ => None,
    };
    assert_eq!(link(&desk, a), Some((TransitionTechnique::HammerOn, b)));
    assert_eq!(link(&desk, b), Some((TransitionTechnique::PullOff, c)));
    assert_eq!(link(&desk, c), None);
    assert!(desk.note(d).articulations.is_empty());

    // A lower fret turns the hammer-on around. The same fret ends it.
    desk.write(0, 240, 2, 3, EIGHTH);
    assert_eq!(link(&desk, a), Some((TransitionTechnique::PullOff, b)));
    assert_eq!(link(&desk, b), Some((TransitionTechnique::HammerOn, c)));
    desk.write(0, 240, 2, 5, EIGHTH);
    assert_eq!((link(&desk, a), link(&desk, b)), (None, None));
    let error = desk.apply(Pick::Note(a), Technique::Legato).unwrap_err();
    assert_eq!(error.0, "The next note on this string has the same fret.");

    desk.write(0, 240, 2, 7, EIGHTH);
    desk.apply(Pick::Note(a), Technique::Legato).unwrap();
    desk.apply(Pick::Note(a), Technique::Slide { picked: false })
        .unwrap();
    assert_eq!(link(&desk, a), Some((TransitionTechnique::LegatoSlide, b)));
}

#[test]
fn the_whammy_bar_moves_the_whole_chord_but_a_bend_does_not() {
    let mut desk = Desk::new(1);
    let a = desk.write(0, 0, 2, 5, EIGHTH);
    let b = desk.write(0, 0, 3, 5, EIGHTH);
    desk.apply(Pick::Note(a), Technique::Dip).unwrap();
    desk.apply(Pick::Note(a), Technique::Bend(Some(Bend::FULL)))
        .unwrap();
    assert_eq!(desk.note(a).articulations.len(), 2);
    assert!(has(desk.note(b), Technique::Dip) && bend(desk.note(b)).is_none());
}

#[test]
fn grace_notes_borrow_time_and_give_it_back() {
    let mut desk = Desk::new(2);
    let a = desk.write(0, 0, 2, 5, QUARTER);
    let b = desk.write(0, 480, 2, 7, QUARTER);
    let next = desk.write(1, 0, 2, 9, QUARTER);
    let plain = desk.project.clone();
    let lengths = |desk: &Desk| -> Vec<_> {
        let bar = desk.bar(0);
        bar.iter().take(3).map(|e| (e.0, e.1)).collect()
    };
    let error = desk.grace(a, false).unwrap_err();
    assert!(error.0.starts_with("There is nothing before this note"));

    assert_eq!(desk.grace(b, false).unwrap(), Place::new(0, 420));
    assert_eq!(lengths(&desk), [(0, 420), (420, 60), (480, 480)]);
    let (small, _) = grace(desk.track(), b).unwrap();
    assert_eq!(desk.note(small).fingering.unwrap().fret, 5);
    let (event, _) = find_note(desk.track(), a).unwrap();
    assert_eq!(written_ticks(desk.track(), event), 480);

    // The same length again changes nothing. Another one keeps the grace note.
    let first = Place::new(0, 0);
    let project = &mut desk.project;
    desk.history
        .set_length(project, desk.view, first, first, QUARTER)
        .unwrap();
    assert_eq!(lengths(&desk), [(0, 420), (420, 60), (480, 480)]);
    let project = &mut desk.project;
    desk.history
        .set_length(project, desk.view, first, first, EIGHTH)
        .unwrap();
    assert_eq!(lengths(&desk), [(0, 240), (240, 180), (420, 60)]);
    desk.undo();

    assert_eq!(desk.grace(b, true).unwrap(), Place::new(0, 480));
    assert_eq!(lengths(&desk), [(0, 480), (480, 60), (540, 420)]);
    let (event, _) = find_note(desk.track(), b).unwrap();
    assert_eq!(written_ticks(desk.track(), event), 480);
    assert_eq!(desk.grace(b, true).unwrap(), Place::new(0, 480));
    assert_eq!(desk.project, plain);

    // Before the first beat, it borrows from the measure before.
    assert_eq!(desk.grace(next, false).unwrap(), Place::new(0, 1860));
    desk.delete(1, 0, 2);
    assert_eq!(desk.bar(0).iter().map(|e| e.1).sum::<u32>(), 1920);
    assert!(desk.bar(0).iter().all(|e| e.0 < 960 || e.2 == 0));
}

#[test]
fn a_new_time_signature_fits_every_part() {
    let mut desk = Desk::new(4);
    desk.write(0, 0, 0, 3, QUARTER);
    let late = desk.write(0, 1680, 0, 5, EIGHTH);
    let half = Length { value: 1, ..EIGHTH };
    desk.write(1, 960, 0, 7, half);
    let third = desk.write(2, 0, 0, 8, EIGHTH);
    desk.grace(third, false).unwrap();
    desk.project.song.tempos.push(Tempo {
        tick: 3840,
        milli_bpm: 90_000,
    });
    let before = desk.project.clone();

    let loss = desk.meter(0, (3, 4), true, false);
    assert_eq!((loss.notes, loss.shortened), (1, 1));
    assert_eq!(desk.project, before, "asks first");
    desk.meter(0, (3, 4), true, true);
    let song = &desk.project.song;
    assert!(song.measures.iter().all(|bar| bar.meter.beats == 3));
    assert_eq!(song.tempos[1].tick, 2880);
    assert!(find_note(desk.track(), late).is_none());
    // The grace note still leads into the third measure.
    assert_eq!(desk.bar(1).last(), Some(&(1380, 60, 1)));
    desk.undo();
    assert_eq!(desk.project, before);

    assert!(!desk.meter(1, (5, 4), false, false).any());
    let song = &desk.project.song;
    let beats: Vec<_> = song.measures.iter().map(|bar| bar.meter.beats).collect();
    assert_eq!(beats, [4, 5, 4, 4]);
    assert_eq!(song.tempos[1].tick, 4320);
    assert_eq!(desk.bar(1).last(), Some(&(2340, 60, 1)));
    // "Until the next change" stops where the time signature already differs.
    desk.meter(0, (2, 4), true, true);
    let song = &desk.project.song;
    let beats: Vec<_> = song.measures.iter().map(|bar| bar.meter.beats).collect();
    assert_eq!(beats, [2, 5, 4, 4]);
}

#[test]
fn a_time_signature_moves_loops_and_sync_points() {
    #[derive(Clone, PartialEq, Debug)]
    struct Loop((Tick, Tick), (Tick, Tick));
    impl Local for Loop {
        fn shift(&mut self, shift: &Shift) {
            self.0 = shift.range(self.0).unwrap_or_default();
            self.1 = shift.expanded_range(self.1).unwrap_or_default();
        }
    }
    let mut desk = Desk::new(3);
    let mut recording = Recording::youtube("Video".into(), "dQw4w9WgXcQ").unwrap();
    for (measure, offset_ticks, time) in [(0, 0, 0), (1, 1440, 3000), (2, 0, 4000), (2, 1920, 6000)]
    {
        recording.sync_markers.push(SyncMarker {
            id: Uuid::new_v4(),
            position: SyncPosition {
                measure,
                offset_ticks,
                occurrence: 0,
            },
            timestamp: Milliseconds(time),
            score_structure: None,
            description: String::new(),
        });
    }
    for beat in [1, 3] {
        recording.markers.push(Marker {
            position: MusicalPosition::Beat { measure: 1, beat },
            timestamp: Milliseconds(2000 + u64::from(beat) * 100),
        });
    }
    desk.project.recordings.push(recording);
    desk.project.validate().unwrap();
    let mut history = History::<Loop>::default();
    let original = Loop((1920, 3840), (1920, 3840));
    let mut local = original.clone();
    let meter = Meter {
        beats: 6,
        denominator: 8,
    };
    let project = &mut desk.project;
    let loss = history
        .set_meter(project, 0, meter, true, false, &mut local)
        .unwrap();
    assert_eq!((loss.notes, loss.sync_points), (0, 2));
    assert_eq!(local, original);
    history
        .set_meter(project, 0, meter, true, true, &mut local)
        .unwrap();
    assert_eq!(local, Loop((1440, 2880), (1440, 2880)));
    let recording = &project.recordings[0];
    let left = recording.sync_markers.iter().map(|m| m.position);
    let left: Vec<_> = left.map(|p| (p.measure, p.offset_ticks)).collect();
    assert_eq!(left, [(0, 0), (2, 0), (2, 1440)]);
    let beat = MusicalPosition::Beat {
        measure: 1,
        beat: 2,
    };
    assert_eq!(recording.markers.len(), 1);
    assert_eq!(recording.markers[0].position, beat);
    history.undo(project, &mut local).unwrap();
    assert_eq!(local, original);
}

#[test]
fn tempo_changes_share_the_undo_history() {
    let mut desk = Desk::new(2);
    let start = desk.project.song.tempos.clone();
    let project = &mut desk.project;
    desk.history.set_tempo(project, 1920, 90_000).unwrap();
    assert_eq!(project.song.tempos.len(), 2);
    // The speed that already applies needs no mark.
    let speed = start[0].milli_bpm;
    desk.history.set_tempo(project, 1920, speed).unwrap();
    assert_eq!(project.song.tempos, start);
    assert!(desk.history.set_tempo(project, 0, 0).is_err());
    desk.undo();
    assert_eq!(desk.project.song.tempos[1].milli_bpm, 90_000);
}

#[test]
fn a_tempo_can_cover_only_some_measures() {
    let mut desk = Desk::new(4);
    let start = desk.project.song.tempos.clone();
    let speed = start[0].milli_bpm;
    let tempo = |tick, milli_bpm| Tempo { tick, milli_bpm };
    let project = &mut desk.project;
    let history = &mut desk.history;
    history
        .set_tempo_between(project, (1920, 3840), 90_000)
        .unwrap();
    let one = vec![start[0], tempo(1920, 90_000), tempo(3840, speed)];
    assert_eq!(project.song.tempos, one);
    // A longer stretch replaces the changes inside it and keeps the tempo after it.
    history
        .set_tempo_between(project, (0, 5760), 100_000)
        .unwrap();
    let two = vec![tempo(0, 100_000), tempo(5760, speed)];
    assert_eq!(project.song.tempos, two);
    // Nothing follows the last measure, and equal speeds need no mark.
    history
        .set_tempo_between(project, (5760, 7680), 100_000)
        .unwrap();
    assert_eq!(project.song.tempos, [tempo(0, 100_000)]);
    desk.undo();
    assert_eq!(desk.project.song.tempos, two);
}

#[test]
fn a_key_covers_a_stretch_or_the_whole_song_and_can_be_undone() {
    use crate::music::Key;
    let key = |sharps| Key {
        sharps,
        minor: false,
    };
    let mut desk = Desk::new(5);
    let sharps = |desk: &Desk| -> Vec<i8> {
        let bars = desk.project.song.measures.iter();
        bars.map(|bar| bar.key.sharps).collect()
    };
    let set = |desk: &mut Desk, measure, sharps, range| {
        desk.history
            .set_key(&mut desk.project, measure, key(sharps), range)
    };
    set(&mut desk, 3, -2, KeyRange::NextChange).unwrap();
    set(&mut desk, 1, 4, KeyRange::NextChange).unwrap();
    assert_eq!(sharps(&desk), [0, 4, 4, -2, -2]);
    // A new measure takes the key of the one before it.
    desk.history
        .add_measure(&mut desk.project, 3, &mut ())
        .unwrap();
    assert_eq!(sharps(&desk), [0, 4, 4, 4, -2, -2]);
    set(&mut desk, 2, 1, KeyRange::WholeSong).unwrap();
    assert_eq!(sharps(&desk), [1; 6]);
    desk.undo();
    assert_eq!(sharps(&desk), [0, 4, 4, 4, -2, -2]);
    desk.redo();
    assert_eq!(sharps(&desk), [1; 6]);
    assert!(set(&mut desk, 0, 8, KeyRange::WholeSong).is_err());
    assert_eq!(sharps(&desk), [1; 6]);
}

#[test]
fn a_spelling_covers_tied_notes_and_ends_when_the_note_moves() {
    let mut desk = Desk::new(2);
    let first = desk.write(0, 1440, 1, 4, QUARTER);
    let second = desk
        .history
        .tie(&mut desk.project, desk.view, Place::new(1, 0), 1, QUARTER)
        .map(|_| desk.note(first).tie_to.unwrap())
        .unwrap();
    let respell = |desk: &mut Desk, id| {
        let near = Place::new(0, 1440);
        desk.history
            .respell(&mut desk.project, desk.view, near, Pick::Note(id))
    };
    let spelled = |desk: &Desk| [first, second].map(|id| desk.note(id).spelling);
    respell(&mut desk, second).unwrap();
    assert_eq!(spelled(&desk), [Some(-1); 2], "D flat");
    respell(&mut desk, first).unwrap();
    assert_eq!(spelled(&desk), [None; 2]);
    desk.undo();
    assert_eq!(spelled(&desk), [Some(-1); 2]);
    assert_eq!(desk.note(first).pitch, Pitch(49));
    // An open string has the name D and no other.
    let plain = desk.write(0, 0, 2, 0, QUARTER);
    assert!(respell(&mut desk, plain).is_err());

    // Moving the note lets the key decide again.
    let old = desk.project.song.clone();
    let mut song = old.clone();
    let track = &mut song.tracks[0];
    note_mut(track, first).unwrap().pitch = Pitch(51);
    keys::forget_moved(&old, &mut song);
    let spelling = |id| find_note(&song.tracks[0], id).unwrap().1.spelling;
    assert_eq!((spelling(first), spelling(second)), (None, Some(-1)));
}

#[test]
fn lines_and_spaces_follow_the_key_and_the_accidentals_before_them() {
    let mut desk = Desk::new(2);
    let at = Place::new;
    let pitch =
        |desk: &Desk, place, degree| staff_pitch(&desk.project, desk.view, place, degree, &[]).0;
    // F4 is the 38th letter, counted from the lowest C.
    let f = 5 * 7 + 3;
    assert_eq!(pitch(&desk, at(0, 0), f), 65);
    let sharp = desk.write(0, 480, 4, 7, QUARTER);
    assert_eq!(desk.note(sharp).pitch, Pitch(66));
    assert_eq!(pitch(&desk, at(0, 0), f), 65, "before the sign");
    assert_eq!(pitch(&desk, at(0, 480), f), 65, "on the same beat");
    assert_eq!(pitch(&desk, at(0, 960), f), 66, "after the sign");
    assert_eq!(pitch(&desk, at(0, 960), f + 7), 77, "another octave");
    assert_eq!(pitch(&desk, at(1, 0), f), 65, "the next measure");
    let view = desk.view;
    assert_eq!(
        staff_pitch(&desk.project, view, at(0, 960), f, &[sharp]),
        Pitch(65)
    );
    desk.project.song.measures[1].key.sharps = 1;
    assert_eq!(pitch(&desk, at(1, 0), f), 66, "G major");
    desk.project.song.measures[1].key.sharps = -2;
    assert_eq!(pitch(&desk, at(1, 0), f - 4), 58, "B flat major");
}

#[test]
fn a_written_pitch_joins_a_chord_on_a_free_string() {
    let mut desk = Desk::new(1);
    let write = |desk: &mut Desk, offset, pitch, length| {
        let place = Place::new(0, offset);
        desk.history
            .write_pitch(&mut desk.project, desk.view, place, Pitch(pitch), length)
    };
    let low = write(&mut desk, 0, 48, QUARTER).unwrap();
    for pitch in [52, 55, 60, 64] {
        write(&mut desk, 0, pitch, EIGHTH).unwrap();
    }
    assert_eq!(desk.bar(0)[0], (0, 480, 5), "one chord with one length");
    let events = &desk.project.song.tracks[0].events;
    let mut strings: Vec<_> = event_notes(&events[0])
        .iter()
        .map(|note| desk.view.fingering(&desk.project, note).unwrap().string)
        .collect();
    strings.sort_unstable();
    strings.dedup();
    assert_eq!(strings.len(), 5, "every note has its own string");
    let before = desk.project.clone();
    assert_eq!(write(&mut desk, 0, 48, QUARTER), Ok(low), "already there");
    assert!(write(&mut desk, 0, 30, QUARTER).is_err(), "too low");
    assert_eq!(desk.project, before);

    // A longer note takes the place of what follows, on the same string if need be.
    write(&mut desk, 480, 40, EIGHTH).unwrap();
    write(&mut desk, 720, 40, EIGHTH).unwrap();
    write(&mut desk, 960, 41, EIGHTH).unwrap();
    desk.undo();
    let place = Place::new(0, 480);
    desk.delete(0, 480, 0);
    let position = staff_position(&desk.project, desk.view, place, Pitch(40), QUARTER);
    assert_eq!(position, Ok(Fingering { string: 0, fret: 0 }));
    write(&mut desk, 480, 40, QUARTER).unwrap();
    assert_eq!(desk.bar(0)[1], (480, 480, 1));
}

#[test]
fn a_moved_note_keeps_its_string_where_it_can() {
    let mut desk = Desk::new(1);
    let note = desk.write(0, 0, 4, 1, QUARTER);
    let before = desk.project.clone();
    let to = |desk: &Desk, pitch| moved_position(&desk.project, desk.view, note, Pitch(pitch));
    assert_eq!(to(&desk, 62), Ok(Fingering { string: 4, fret: 3 }));
    // Below the open string another one has to take it.
    assert_ne!(to(&desk, 57).unwrap().string, 4);
    assert!(to(&desk, 30).is_err());
    assert_eq!(desk.project, before, "nothing is changed by asking");
}
