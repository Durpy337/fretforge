//! Piano roll tools: paint, slice, glue and quick legato.
use super::*;

impl Desk {
    fn slice(&mut self, id: Uuid, at: Tick) -> Result<Vec<Uuid>> {
        self.history.slice(&mut self.project, self.view, id, at)
    }

    fn glue(&mut self, ids: &[Uuid]) -> Result<Vec<Uuid>> {
        self.history.glue(&mut self.project, self.view, ids)
    }

    fn connect(&mut self, ids: &[Uuid]) -> Result<()> {
        self.history.connect(&mut self.project, self.view, ids)
    }
}

#[test]
fn the_scale_is_undone_and_leaves_notes_alone() {
    let mut desk = Desk::new(1);
    desk.draw(0, 480, 52).unwrap();
    let sounds = desk.sounds();
    let scale = Scale {
        root: 4,
        kind: ScaleKind::Minor,
    };
    let set = |desk: &mut Desk, scale| {
        desk.history
            .set_scale(&mut desk.project, Place::new(0, 0), scale)
    };
    set(&mut desk, Some(scale)).unwrap();
    assert_eq!(desk.sounds(), sounds);
    desk.undo();
    assert_eq!(desk.project.song.scale, None);
    desk.redo();
    assert_eq!(desk.project.song.scale, Some(scale));
    let wrong = Scale { root: 12, ..scale };
    assert!(set(&mut desk, Some(wrong)).is_err());
    assert_eq!(desk.project.song.scale, Some(scale));
}

#[test]
fn a_painted_row_skips_taken_places_and_is_one_step() {
    let mut desk = Desk::new(1);
    desk.draw(480, 240, 52).unwrap();
    let before = desk.project.clone();
    let blocks = desk.blocks();
    let at = row(&blocks, 0, 1000, 240, Pitch(52));
    assert_eq!(at, [0, 240, 720, 960]);
    assert_eq!(row(&blocks, 720, 100, 240, Pitch(52)), [0, 240, 720]);
    assert_eq!(row(&blocks, 100, 0, 240, Pitch(40)), [100]);
    // The last notes lie past the end of the song.
    let at = row(&blocks, 1680, 2200, 240, Pitch(52));
    let ids = desk
        .history
        .paint(&mut desk.project, desk.view, &at, 240, Pitch(52))
        .unwrap();
    assert_eq!(ids.len(), 3);
    assert_eq!(desk.spare().len(), 2);
    assert!(desk.sounds().contains(&(1680, 1920, 52)));
    desk.check();
    desk.undo();
    assert_eq!(desk.project, before);
}

#[test]
fn a_sliced_note_keeps_its_marks_and_glue_restores_it() {
    let mut desk = Desk::new(2);
    let id = desk.draw(960, 1920, 45).unwrap();
    let next = desk.draw(2880, 240, 47).unwrap();
    desk.apply(Pick::Note(id), Technique::PalmMute).unwrap();
    let string = desk.note(id).fingering.unwrap().string;
    assert!(desk.slice(id, 960).is_err());
    assert!(desk.slice(id, 2880).is_err());
    let halves = desk.slice(id, 1680).unwrap();
    assert_eq!(halves[0], id);
    assert_eq!(
        desk.sounds(),
        [(960, 1680, 45), (1680, 2880, 45), (2880, 3120, 47)]
    );
    for half in &halves {
        let note = desk.note(*half);
        assert!(note.articulations.contains(&Articulation::PalmMute));
        assert_eq!(note.fingering.unwrap().string, string);
    }
    desk.check();
    assert!(desk.glue(&[id, next]).is_err(), "different pitches");
    assert_eq!(desk.glue(&halves).unwrap(), [id]);
    assert_eq!(desk.sounds(), [(960, 2880, 45), (2880, 3120, 47)]);
    desk.check();
    desk.undo();
    desk.undo();
    assert_eq!(desk.sounds(), [(960, 2880, 45), (2880, 3120, 47)]);
}

#[test]
fn a_slide_out_of_a_sliced_note_stays_at_its_end() {
    let mut desk = Desk::new(1);
    let id = desk.draw(0, 960, 45).unwrap();
    let next = desk.draw(960, 480, 47).unwrap();
    desk.apply(Pick::Note(id), Technique::Slide { picked: false })
        .unwrap();
    let leads = |desk: &Desk, id| {
        desk.note(id)
            .articulations
            .iter()
            .any(|mark| matches!(mark, Articulation::Transition { target, .. } if *target == next))
    };
    assert!(leads(&desk, id));
    let halves = desk.slice(id, 480).unwrap();
    assert!(!leads(&desk, halves[0]));
    assert!(leads(&desk, halves[1]));
    desk.glue(&halves).unwrap();
    assert!(leads(&desk, id));
    desk.check();
}

#[test]
fn glue_joins_over_gaps_but_not_over_other_notes() {
    let mut desk = Desk::new(1);
    let a = desk.draw(0, 240, 45).unwrap();
    let b = desk.draw(480, 240, 45).unwrap();
    let c = desk.draw(960, 240, 45).unwrap();
    assert!(desk.glue(&[a, c]).is_err(), "b lies between them");
    let other = desk.draw(480, 240, 52).unwrap();
    assert_eq!(desk.glue(&[a, b, other]).unwrap().len(), 2);
    assert_eq!(
        desk.sounds(),
        [(0, 720, 45), (480, 720, 52), (960, 1200, 45)]
    );
    // Gluing onto a note past the end takes the whole note there.
    let late = desk.draw(2400, 240, 45).unwrap();
    desk.glue(&[c, late]).unwrap();
    assert_eq!(desk.spare(), [(960, 2640, 45)]);
    desk.check();
}

#[test]
fn quick_legato_reaches_the_next_selected_note() {
    let mut desk = Desk::new(1);
    let a = desk.draw(0, 240, 45).unwrap();
    let chord = desk.draw(0, 240, 52).unwrap();
    let bass = desk.draw(480, 240, 40).unwrap();
    let b = desk.draw(960, 240, 47).unwrap();
    desk.connect(&[a, chord, b]).unwrap();
    assert_eq!(
        desk.sounds(),
        [(0, 960, 45), (0, 960, 52), (480, 720, 40), (960, 1200, 47)]
    );
    desk.check();
    // A single note reaches to the next note of the part.
    desk.connect(&[bass]).unwrap();
    assert!(desk.sounds().contains(&(480, 960, 40)));
    assert!(desk.connect(&[b]).is_err());
}

#[test]
fn a_stamped_chord_is_one_step_in_a_playable_shape() {
    let mut desk = Desk::new(2);
    let stamp = |desk: &mut Desk, at, root, kind| {
        desk.history.stamp(
            &mut desk.project,
            desk.view,
            at,
            480,
            (Pitch(root), None),
            kind,
        )
    };
    let before = desk.project.clone();
    let ids = stamp(&mut desk, 480, 40, ChordKind::Major).unwrap();
    let frets: Vec<_> = ids
        .iter()
        .map(|id| desk.note(*id).fingering.unwrap())
        .map(|at| (at.string, at.fret))
        .collect();
    assert_eq!(frets, [(0, 0), (1, 2), (2, 2), (3, 1), (4, 0), (5, 0)]);
    let pitches: Vec<_> = desk.sounds().iter().map(|note| note.2).collect();
    assert_eq!(pitches, [40, 47, 52, 56, 59, 64]);
    desk.check();
    desk.undo();
    assert_eq!(desk.project, before);

    // A held note keeps its string, and the chord goes around it.
    let held = desk.write(
        0,
        0,
        5,
        3,
        Length {
            value: 0,
            ..QUARTER
        },
    );
    let ids = stamp(&mut desk, 480, 45, ChordKind::Minor).unwrap();
    assert_eq!(desk.note(held).fingering.unwrap().fret, 3);
    assert!(
        ids.iter()
            .all(|id| desk.note(*id).fingering.unwrap().string < 5)
    );
    desk.check();
    let before = desk.project.clone();
    assert!(stamp(&mut desk, 480, 45, ChordKind::Major).is_err());
    assert!(stamp(&mut desk, 1920, 88, ChordKind::Major).is_err());
    assert_eq!(desk.project, before);

    // Past the end the chord waits beside the song in the same shape.
    let ids = stamp(&mut desk, 3840, 43, ChordKind::Power).unwrap();
    assert_eq!(ids.len(), 3);
    assert_eq!(
        desk.spare(),
        [(3840, 4320, 43), (3840, 4320, 50), (3840, 4320, 55)]
    );
    desk.check();
}

#[test]
fn chords_can_be_stamped_in_triplets_and_in_an_arrangement() {
    let mut desk = Desk::new(1);
    desk.view = desk.arrange();
    for at in [0, 160, 320] {
        let ids = desk
            .history
            .stamp(
                &mut desk.project,
                desk.view,
                at,
                160,
                (Pitch(38), None),
                ChordKind::Power,
            )
            .unwrap();
        let found = desk.blocks();
        let mut positions = ids.iter().map(|id| {
            let block = found.iter().find(|block| block.id() == *id).unwrap();
            block.position.unwrap()
        });
        // Drop D plays power chords with one finger, or none.
        assert!(positions.all(|at| at.fret == 0));
    }
    assert_eq!(desk.sounds().len(), 9);
    desk.check();
}
