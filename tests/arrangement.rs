use std::time::Instant;

use fretforge::{
    arrangement::{self, Mode, Target},
    audio::sequence::Sequence,
    music::{
        Articulation, EventKind, Fingering, InstrumentPreset, Pitch, TransitionTechnique, Tuning,
    },
    project::Project,
};

#[path = "fixtures/midi_study.rs"]
mod fixture;

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

fn target(tuning: Tuning) -> Target {
    Target {
        title: "Study".into(),
        tuning,
        capo: 0,
        profile: InstrumentPreset::Guitar6,
        preferred_span: 4,
    }
}

fn import(
    events: &[(u32, &[u8])],
    end: u32,
) -> std::result::Result<Project, fretforge::import::ImportError> {
    fretforge::import::import(&fixture::smf(0, 480, &[fixture::track(events, end)]), None)
        .map(|result| result.project)
}

#[test]
fn positions_respect_standard_drop_custom_and_capo_geometry() -> Result {
    use InstrumentPreset::*;
    for (profile, lowest, highs) in [(Guitar6, 40, 86), (Guitar7, 35, 88), (Guitar8, 30, 88)] {
        let tuning = profile.tuning(false);
        assert_eq!(
            arrangement::positions(&tuning, Pitch(lowest)).collect::<Vec<_>>(),
            [Fingering { string: 0, fret: 0 }]
        );
        assert_eq!(arrangement::positions(&tuning, Pitch(highs)).count(), 1);
        assert_eq!(arrangement::positions(&tuning, Pitch(highs + 1)).count(), 0);
    }
    let seven = arrangement::presets(Guitar7)
        .iter()
        .find(|tuning| tuning.name == "Drop A")
        .unwrap()
        .tuning(Guitar7);
    assert_eq!(seven.open_strings()[0], Pitch(33));
    let custom = arrangement::with_capo(&[Pitch(55), Pitch(43), Pitch(55)], 20, 3)?;
    assert_eq!(custom.open_strings(), &[Pitch(58), Pitch(46), Pitch(58)]);
    assert_eq!(custom.fret_count(), 17);
    for f in arrangement::positions(&custom, Pitch(60)) {
        assert_eq!(custom.pitch_at(f)?, Pitch(60));
    }
    assert_eq!(arrangement::positions(&custom, Pitch(60)).count(), 3);
    assert!(arrangement::with_capo(&[Pitch(43)], 5, 6).is_err());
    Ok(())
}

#[test]
fn simultaneous_and_strummed_chords_fit_distinct_strings_without_editing_midi() -> Result {
    for step in [0, 7] {
        let project = import(
            &[
                (0, &[0x90, 52, 76]),
                (step, &[0x90, 57, 80]),
                (step * 2, &[0x90, 61, 90]),
                (400, &[0x80, 52, 0]),
                (400, &[0x80, 57, 0]),
                (400, &[0x80, 61, 0]),
            ],
            480,
        )?;
        let mut archive = project.clone();
        let track = &project.song.tracks[0];
        let conversion = arrangement::convert(
            &project.song,
            track.id,
            None,
            target(InstrumentPreset::Guitar6.tuning(false)),
            Mode::PreservePitch,
        )?;
        let first = &conversion.arrangement;
        assert_eq!(conversion.report.assigned, 3);
        assert_eq!(conversion.report.unresolved, 0);
        assert_eq!(
            first
                .fingerings
                .values()
                .map(|f| f.string)
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            3
        );
        assert_eq!(
            first.fingerings,
            arrangement::convert(
                &project.song,
                track.id,
                None,
                target(first.tuning.clone()),
                Mode::PreservePitch
            )?
            .arrangement
            .fingerings
        );
        let projected = conversion.preview_track(track);
        for (before, after) in track.events.iter().zip(projected.events) {
            assert_eq!(
                (before.offset_ticks, before.duration_ticks),
                (after.offset_ticks, after.duration_ticks)
            );
            let (EventKind::Chord(old), EventKind::Chord(new)) = (&before.kind, &after.kind) else {
                panic!("chord expected")
            };
            for (old, new) in old.iter().zip(new) {
                assert_eq!(
                    (old.id, old.pitch, old.velocity),
                    (new.id, new.pitch, new.velocity)
                );
                assert_eq!(first.tuning.pitch_at(new.fingering.unwrap())?, old.pitch);
            }
        }
        archive.arrangements.push(conversion.arrangement);
        archive.validate()?;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("arranged.ffsong");
        archive.save_new(&path)?;
        assert_eq!(Project::load(&path)?, archive);
        assert_eq!(
            fretforge::midi_export::export(&archive.song)?.bytes,
            fretforge::midi_export::export(&project.song)?.bytes
        );
    }
    Ok(())
}

#[test]
fn sustained_notes_reserve_strings_and_unplayable_notes_keep_their_pitch() -> Result {
    let project = import(
        &[
            (0, &[0xb0, 64, 127]),
            (0, &[0x90, 45, 76]),
            (24, &[0x80, 45, 0]),
            (48, &[0x90, 46, 80]),
            (48, &[0x90, 35, 70]),
            (80, &[0x80, 46, 0]),
            (80, &[0x80, 35, 0]),
            (240, &[0xb0, 64, 0]),
        ],
        480,
    )?;
    let mut archived = project.clone();
    let conversion = arrangement::convert(
        &project.song,
        project.song.tracks[0].id,
        None,
        target(Tuning::new(vec![Pitch(40)], 20)?),
        Mode::PreservePitch,
    )?;
    assert_eq!(
        (
            conversion.report.assigned,
            conversion.report.unresolved,
            conversion.report.out_of_range
        ),
        (1, 2, 1)
    );
    assert_eq!(conversion.report.problem_measures, [0]);
    archived.arrangements.push(conversion.arrangement);
    archived.validate()?;
    let sequence = Sequence::new(&archived.song)?;
    assert_eq!(
        sequence.notes.iter().map(|n| n.key).collect::<Vec<_>>(),
        [45, 35, 46]
    );
    assert!(sequence.notes.iter().all(|n| n.sounding_end_tick == 240));
    Ok(())
}

#[test]
fn ties_and_linked_technique_remain_on_one_string_and_retuning_derives_a_copy() -> Result {
    let mut project = import(
        &[
            (1880, &[0x90, 52, 76]),
            (1970, &[0x80, 52, 0]),
            (1970, &[0x90, 54, 80]),
            (2020, &[0x80, 54, 0]),
        ],
        2160,
    )?;
    let track = &mut project.song.tracks[0];
    let track_id = track.id;
    let EventKind::Chord(notes) = &track.events[2].kind else {
        panic!("missing principal")
    };
    let principal = notes[0].id;
    let EventKind::Chord(notes) = &mut track.events[1].kind else {
        panic!("missing tied segment")
    };
    notes[0].articulations.push(Articulation::Transition {
        technique: TransitionTechnique::HammerOn,
        target: principal,
    });
    let conversion = arrangement::convert(
        &project.song,
        track_id,
        None,
        target(InstrumentPreset::Guitar6.tuning(false)),
        Mode::PreservePitch,
    )?;
    assert_eq!(conversion.report.assigned, 3);
    assert_eq!(conversion.report.articulation_conflicts, 0);
    assert!(
        conversion
            .arrangement
            .fingerings
            .values()
            .all(|f| f.string == conversion.arrangement.fingerings[&principal].string)
    );
    let retune = arrangement::convert(
        &project.song,
        track_id,
        Some(&conversion.arrangement),
        target(
            arrangement::presets(InstrumentPreset::Guitar6)[1].tuning(InstrumentPreset::Guitar6),
        ),
        Mode::PreserveFrets,
    )?;
    let copy = retune.derive(&project)?;
    assert_ne!(copy.id, project.id);
    assert_eq!(copy.song.tracks[0].id, track_id);
    assert_eq!(retune.report.pitch_changes, 3);
    assert_eq!(Sequence::new(&copy.song)?.notes[0].key, 51);
    assert_eq!(Sequence::new(&project.song)?.notes[0].key, 52);
    let transpose = arrangement::convert(
        &project.song,
        track_id,
        None,
        target(InstrumentPreset::Guitar7.tuning(true)),
        Mode::Transpose(2),
    )?;
    assert_eq!(
        Sequence::new(&transpose.derive(&project)?.song)?.notes[0].key,
        54
    );
    Ok(())
}

#[test]
fn long_melody_and_extended_range_assignment_remain_bounded() -> Result {
    let events: Vec<_> = (0..4_000)
        .flat_map(|i| {
            [
                (i * 120, &[0x90, 46, 85][..]),
                (i * 120 + 75, &[0x80, 46, 0][..]),
            ]
        })
        .collect();
    let project = import(&events, 480_000)?;
    let started = Instant::now();
    let result = arrangement::convert(
        &project.song,
        project.song.tracks[0].id,
        None,
        target(InstrumentPreset::Guitar8.tuning(false)),
        Mode::PreservePitch,
    )?;
    println!("4,000 notes on eight strings in {:?}", started.elapsed());
    assert_eq!(result.report.assigned, 4_000);
    assert_eq!(result.report.large_shifts, 0);
    assert!(started.elapsed().as_secs() < 15);
    Ok(())
}

#[test]
fn quarter_deck_guitar_reveals_extended_range_without_transposition() -> Result {
    let project = fretforge::import::import(&fixture::quarter_deck(), None)?.project;
    let id = project.song.tracks[0].id;
    let result =
        |profile, drop| arrangement::convert(&project.song, id, None, target(profile), drop);
    let six = result(InstrumentPreset::Guitar6.tuning(false), Mode::PreservePitch)?;
    let eight = result(InstrumentPreset::Guitar8.tuning(false), Mode::PreservePitch)?;
    assert_eq!(six.report.out_of_range, 2);
    assert_eq!(eight.report.out_of_range, 0);
    assert!(eight.report.assigned > six.report.assigned);
    assert!(
        arrangement::convert(
            &project.song,
            project.song.tracks[2].id,
            None,
            target(InstrumentPreset::Guitar6.tuning(false)),
            Mode::PreservePitch
        )
        .is_err()
    );
    Ok(())
}
