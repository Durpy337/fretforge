//! Original generated fixtures, dedicated to the public domain under CC0-1.0.
use fretforge::{
    audio::sequence::Sequence,
    import::{self, Format},
    music::{Articulation, EventKind, Pitch},
};

fn fixture(version: u8, minor: u8) -> Vec<u8> {
    let mut score = guitarpro::Song {
        name: "Copper Interval Study".into(),
        artist: "FretForge test fixtures".into(),
        tempo: 110,
        ..Default::default()
    };
    score.channels = (0..64).map(|_| Default::default()).collect();
    score.channels[0].instrument = 27;
    score
        .measure_headers
        .push(guitarpro::MeasureHeader::default());
    let mut track = guitarpro::Track {
        name: "Open-string study".into(),
        fret_count: 24,
        offset: 2,
        strings: vec![
            (1, 64),
            (2, 59),
            (3, 55),
            (4, 50),
            (5, 45),
            (6, 40),
            (7, 35),
        ],
        ..Default::default()
    };
    let mut bar = guitarpro::Measure::default();
    let mut voice = guitarpro::Voice::default();
    let mut attack = guitarpro::Beat {
        status: guitarpro::BeatStatus::Normal,
        ..Default::default()
    };
    let mut first = guitarpro::Note {
        string: 7,
        value: 3,
        velocity: 95,
        kind: guitarpro::NoteType::Normal,
        ..Default::default()
    };
    first.effect.ghost_note = true;
    attack.notes.push(first);
    attack.notes.push(guitarpro::Note {
        string: 1,
        value: 0,
        velocity: 95,
        kind: guitarpro::NoteType::Normal,
        ..Default::default()
    });
    voice.beats.push(attack);
    voice.beats.push(guitarpro::Beat {
        status: guitarpro::BeatStatus::Rest,
        ..Default::default()
    });
    bar.voices.push(voice);
    track.measures.push(bar);
    score.tracks.push(track);
    score
        .write((version, minor, 0), None)
        .expect("original test score must serialize")
}

#[test]
fn legacy_versions_convert_original_notes_and_round_trip() {
    for (version, minor, format) in [
        (3, 0, Format::Gp3),
        (4, 0, Format::Gp4),
        (5, 0, Format::Gp5),
        (5, 1, Format::Gp5),
    ] {
        let data = fixture(version, minor);
        assert_eq!(Format::detect(&data).unwrap(), format);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(format!("study.gp{version}"));
        std::fs::write(&path, &data).unwrap();
        let imported = import::load(&path).unwrap();
        let song = &imported.project.song;
        assert_eq!(song.title, "Copper Interval Study");
        assert_eq!(song.artist, "FretForge test fixtures");
        assert_eq!(song.tempos[0].milli_bpm, 110_000);
        assert_eq!(
            song.tracks[0]
                .instrument
                .tuning
                .as_ref()
                .unwrap()
                .open_strings()
                .len(),
            7
        );
        let EventKind::Chord(notes) = &song.tracks[0].events[0].kind else {
            panic!("expected chord")
        };
        assert_eq!(notes.len(), 2);
        assert!(notes.iter().any(|n| n.pitch == Pitch(40)
            && n.fingering.unwrap().string == 6
            && n.fingering.unwrap().fret == 3));
        assert!(notes.iter().any(|n| n.pitch == Pitch(66)));
        if version >= 4 {
            assert!(
                notes
                    .iter()
                    .any(|note| note.articulations.contains(&Articulation::GhostNote))
            );
        }
        assert!(matches!(song.tracks[0].events[1].kind, EventKind::Rest));
        let sequence = Sequence::new(song).unwrap();
        assert_eq!(sequence.notes.len(), 2);
        let native = directory.path().join("study.ffsong");
        imported.project.save_new(&native).unwrap();
        let reopened = fretforge::project::Project::load(&native).unwrap();
        assert_eq!(&reopened.song, song);
        assert_eq!(std::fs::read(path).unwrap(), data);
    }
}

#[test]
fn malformed_truncated_mismatched_and_oversized_inputs_have_diagnostics() {
    let data = fixture(5, 0);
    for length in [0, 10, 31, data.len() / 2] {
        assert!(import::import(&data[..length], None).is_err());
    }
    let mut corrupt = data.clone();
    corrupt[0] = 255;
    assert!(matches!(
        import::import(&corrupt, None),
        Err(import::ImportError::UnsupportedFormat)
    ));
    assert!(matches!(
        import::import(&vec![0; import::MAX_INPUT_BYTES + 1], None),
        Err(import::ImportError::Limit(_))
    ));
    let imported = import::import(&data, Some("incorrect.gp3")).unwrap();
    assert!(
        imported
            .report
            .warnings
            .iter()
            .any(|w| w.kind == import::WarningKind::Extension)
    );
}

#[test]
fn huge_declared_measure_count_is_rejected_before_body_parsing() {
    let mut data = fixture(3, 0);
    let mut cursor = 31;
    for _ in 0..8 {
        let field = u32::from_le_bytes(data[cursor..cursor + 4].try_into().unwrap()) as usize;
        cursor += 4 + field;
    }
    // No notices, followed by triplet feel, tempo, key and 64 MIDI channels.
    cursor += 4 + 1 + 8 + 64 * 12;
    data[cursor..cursor + 4].copy_from_slice(&i32::MAX.to_le_bytes());
    data.truncate(cursor + 8);
    assert!(matches!(
        import::import(&data, None),
        Err(import::ImportError::Limit(_))
    ));
}

#[path = "fixtures/engraving.rs"]
mod engraving;

#[test]
fn legacy_slide_flags_ties_and_bend_units_remain_distinct() {
    use fretforge::music::TransitionTechnique;
    for major in [4, 5] {
        let result = import::import(&engraving::engraving_study(major), None).unwrap();
        for (n, track) in result.project.song.tracks.iter().enumerate() {
            assert_eq!(
                track
                    .instrument
                    .tuning
                    .as_ref()
                    .unwrap()
                    .open_strings()
                    .len(),
                n + 6
            );
            let chord = |i: usize| match &track.events[i].kind {
                EventKind::Chord(notes) => notes,
                EventKind::Rest => panic!("expected a chord"),
            };
            let on_string = |i, string| {
                chord(i)
                    .iter()
                    .find(|note| note.fingering.unwrap().string == string)
                    .unwrap()
            };
            let first = on_string(0, 0);
            let next = on_string(1, 0);
            let second = on_string(0, 1);
            let second_next = on_string(1, 1);
            assert!(first.articulations.contains(&Articulation::Transition {
                technique: TransitionTechnique::LegatoSlide,
                target: next.id
            }));
            assert!(second.articulations.contains(&Articulation::Transition {
                technique: TransitionTechnique::ShiftSlide,
                target: second_next.id
            }));
            assert!(first.pitch < next.pitch && second.pitch > second_next.pitch);
            let tie = on_string(0, 2);
            assert_eq!(tie.tie_to, Some(on_string(1, 2).id));
            assert!(
                !tie.articulations
                    .iter()
                    .any(|mark| matches!(mark, Articulation::Transition { .. }))
            );
            let bend = on_string(2, 0);
            assert!(bend.articulations.iter().any(|mark| matches!(mark, Articulation::StringBend { curve, .. } if curve.0.last().unwrap().cents == 200)));
        }
    }
}

#[path = "fixtures/import_repair.rs"]
mod import_repair;

#[test]
fn encoded_legacy_graces_ties_and_transitions_preserve_pitches_and_stop_at_beat_boundaries() {
    use fretforge::music::{Direction, TransitionTechnique as T};
    for version in [3, 5] {
        let imported = import::import(&import_repair::repair_study(version), None).unwrap();
        let track = &imported.project.song.tracks[0];
        let chord = |measure, offset| {
            let event = track
                .events
                .iter()
                .find(|event| {
                    event.measure == measure && event.offset_ticks == offset && event.voice == 0
                })
                .unwrap();
            let EventKind::Chord(notes) = &event.kind else {
                panic!("expected chord at {measure}:{offset}");
            };
            assert_eq!(notes.len(), 1);
            (&notes[0], event.duration_ticks)
        };
        let frets: Vec<_> = track
            .events
            .iter()
            .filter(|e| e.measure == 0)
            .map(|e| {
                let (note, duration) = chord(0, e.offset_ticks);
                assert_eq!(duration, 240);
                note.fingering.unwrap().fret
            })
            .collect();
        assert_eq!(frets, [9, 11, 9, 9, 7, 15, 7, 5]);
        let (nine, _) = chord(0, 0);
        let (eleven, _) = chord(0, 240);
        let (back, _) = chord(0, 480);
        assert_eq!(
            (nine.pitch, eleven.pitch, back.pitch),
            (Pitch(54), Pitch(56), Pitch(54))
        );
        assert!(nine.articulations.contains(&Articulation::Transition {
            technique: T::HammerOn,
            target: eleven.id
        }));
        assert!(eleven.articulations.contains(&Articulation::Transition {
            technique: T::PullOff,
            target: back.id
        }));
        assert_eq!(back.tie_to, Some(chord(0, 720).0.id));
        let ghost = chord(0, 1200).0;
        assert!(
            chord(0, 960)
                .0
                .articulations
                .contains(&Articulation::Transition {
                    technique: T::ShiftSlide,
                    target: ghost.id
                })
        );
        assert!(ghost.articulations.contains(&Articulation::GhostNote));
        assert!(
            !ghost
                .articulations
                .iter()
                .any(|a| matches!(a, Articulation::Transition { .. }))
        );
        if version == 5 {
            assert!(ghost.articulations.contains(&Articulation::SlideOut {
                direction: Direction::Down
            }));
            assert!(
                chord(0, 1680)
                    .0
                    .articulations
                    .contains(&Articulation::SlideOut {
                        direction: Direction::Up
                    })
            );
            assert!(
                chord(1, 1440)
                    .0
                    .articulations
                    .contains(&Articulation::SlideIn {
                        direction: Direction::Down
                    })
            );
            let voice_track = &imported.project.song.tracks[1];
            assert_eq!(
                voice_track.events.iter().filter(|e| e.voice == 1).count(),
                2
            );
            assert!(voice_track.events.iter().all(|e| {
                match &e.kind {
                    EventKind::Chord(notes) => notes
                        .iter()
                        .flat_map(|n| &n.articulations)
                        .all(|a| !matches!(a, Articulation::Transition { .. })),
                    _ => true,
                }
            }));
        }
        assert!(
            chord(0, 1680)
                .0
                .articulations
                .contains(&Articulation::Transition {
                    technique: if version == 5 {
                        T::LegatoSlide
                    } else {
                        T::ShiftSlide
                    },
                    target: chord(1, 0).0.id,
                })
        );
        let (grace, duration) = chord(1, 465);
        let (principal, main_duration) = chord(1, 480);
        assert_eq!(
            (grace.pitch, principal.pitch, duration, main_duration),
            (Pitch(54), Pitch(56), 15, 240)
        );
        assert!(grace.articulations.contains(&Articulation::GraceNote {
            target: principal.id
        }));
        assert!(grace.articulations.contains(&Articulation::Transition {
            technique: T::HammerOn,
            target: principal.id
        }));
        assert!(
            !chord(1, 720)
                .0
                .articulations
                .iter()
                .any(|a| matches!(a, Articulation::Transition { .. }))
        );
        assert_eq!(chord(1, 1680).0.tie_to, Some(chord(2, 0).0.id));
        assert!(
            imported
                .report
                .warnings
                .iter()
                .any(|w| w.message.contains("outgoing slide") && !w.examples.is_empty())
        );
        let sequence = Sequence::new(&imported.project.song).unwrap();
        let first_keys: Vec<_> = sequence
            .notes
            .iter()
            .filter(|n| n.track == 0)
            .take(3)
            .map(|n| n.key)
            .collect();
        assert_eq!(first_keys, [54, 56, 54]);
        assert!(
            sequence
                .notes
                .iter()
                .any(|n| n.key == 54 && (n.on - (2.0 + 465.0 / 960.0)).abs() < 1e-6)
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("repair.ffsong");
        imported.project.save_new(&path).unwrap();
        assert_eq!(
            fretforge::project::Project::load(&path).unwrap().song,
            imported.project.song
        );
    }
}
