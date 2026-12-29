//! Original generated fixtures, dedicated to the public domain under CC0-1.0.
use fretforge::{
    audio::sequence::Sequence,
    import::{self, Format},
    music::{Articulation, EventKind, Pitch},
};

#[allow(dead_code)]
#[path = "fixtures/gp_modern.rs"]
mod modern_fixture;

fn study() -> guitarpro::Song {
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
}

fn fixture(version: u8, minor: u8) -> Vec<u8> {
    study()
        .write((version, minor, 0), None)
        .expect("original test score must serialize")
}

#[test]
fn encoded_tempo_changes_drive_both_recording_maps_and_local_playback() {
    use fretforge::{
        recording::{
            Milliseconds, Recording,
            mapping::TimingMap,
            quick::OffsetMap,
            sync::{SyncMarker, SyncPosition, SyncScore},
        },
        transport::Transport,
    };
    use guitarpro::model::legacy::mix_table::{MixTableChange, MixTableItem};
    use std::{fmt::Write, time::Instant};

    // Original four-bar sequence. Author the same tempo events independently in GPIF.
    let mut legacy = study();
    legacy.tempo = 120;
    legacy.measure_headers.clear();
    let mut attack = legacy.tracks[0].measures[0].voices[0].beats[0].clone();
    attack.notes.truncate(1);
    legacy.tracks[0].measures.clear();
    for bar in 0..4 {
        legacy.measure_headers.push(guitarpro::MeasureHeader {
            number: bar + 1,
            repeat_open: bar == 1,
            repeat_close: if bar == 2 { 1 } else { -1 },
            ..Default::default()
        });
        let mut beats = vec![attack.clone(); 4];
        if let Some(bpm) = [None, Some(60), Some(240), None][bar as usize] {
            beats[1].effect.mix_table_change = Some(MixTableChange {
                tempo: Some(MixTableItem {
                    value: bpm,
                    ..Default::default()
                }),
                ..Default::default()
            });
        }
        legacy.tracks[0].measures.push(guitarpro::Measure {
            header_index: usize::from(bar),
            voices: vec![guitarpro::Voice {
                beats,
                ..Default::default()
            }],
            ..Default::default()
        });
    }
    let mut gpif = String::from(
        r#"<GPIF><GPVersion>7.5.0</GPVersion><Score><Title>Tempo Steps</Title></Score>
<MasterTrack><Tracks>0</Tracks><Automations>
<Automation><Type>Tempo</Type><Bar>0</Bar><Position>0</Position><Value>120 2</Value></Automation>
<Automation><Type>Tempo</Type><Bar>1</Bar><Position>0.25</Position><Value>60 2</Value></Automation>
<Automation><Type>Tempo</Type><Bar>2</Bar><Position>0.25</Position><Value>240 2</Value></Automation>
</Automations></MasterTrack><Tracks><Track id="0"><Name>Lead</Name><Staves><Staff><Properties>
<Property name="Tuning"><Pitches>40 45 50 55 59 64</Pitches></Property></Properties></Staff></Staves></Track></Tracks><MasterBars>"#,
    );
    for (bar, repeat) in [
        "",
        r#"<Repeat start="true"/>"#,
        r#"<Repeat end="true" count="2"/>"#,
        "",
    ]
    .into_iter()
    .enumerate()
    {
        write!(
            gpif,
            "<MasterBar><Time>4/4</Time>{repeat}<Bars>{bar}</Bars></MasterBar>"
        )
        .unwrap();
    }
    gpif.push_str("</MasterBars><Bars>");
    for bar in 0..4 {
        write!(gpif, r#"<Bar id="{bar}"><Voices>0</Voices></Bar>"#).unwrap();
    }
    gpif.push_str(r#"</Bars><Voices><Voice id="0"><Beats>0 1 2 3</Beats></Voice></Voices><Beats>"#);
    for beat in 0..4 {
        write!(
            gpif,
            r#"<Beat id="{beat}"><Rhythm ref="0"/><Notes>0</Notes></Beat>"#
        )
        .unwrap();
    }
    gpif.push_str(r#"</Beats><Notes><Note id="0"><Properties><Property name="String"><String>0</String></Property><Property name="Fret"><Fret>2</Fret></Property></Properties></Note></Notes><Rhythms><Rhythm id="0"><NoteValue>Quarter</NoteValue></Rhythm></Rhythms></GPIF>"#);
    let mut inputs: Vec<_> = [(3, 0), (4, 0), (5, 0), (5, 1)]
        .into_iter()
        .map(|(major, minor)| legacy.write((major, minor, 0), None).unwrap())
        .collect();
    let gpx = gpif.replace("7.5.0", "6.0.0");
    inputs.push(guitarpro::io::gpx::pack_bcfs_files(&[("score.gpif", gpx.as_bytes())]).unwrap());
    inputs.push(modern_fixture::archive(
        &[(modern_fixture::SCORE, gpif.as_bytes())],
        zip::CompressionMethod::Deflated,
    ));
    let gp8 = gpif.replace("7.5.0", "8.1.3");
    inputs.push(modern_fixture::archive(
        &[(modern_fixture::SCORE, gp8.as_bytes())],
        zip::CompressionMethod::Deflated,
    ));

    for input in inputs {
        let song = import::import(&input, None).unwrap().project.song;
        assert_eq!(
            song.tempos
                .iter()
                .map(|t| (t.tick, t.milli_bpm))
                .collect::<Vec<_>>(),
            [(0, 120_000), (2400, 60_000), (4320, 240_000)]
        );
        let mut silent = Transport::new(&song);
        let sequence = Sequence::new(&song).unwrap();
        let timeline = &sequence.timeline;
        let order = &sequence.order;
        assert_eq!(
            order
                .occurrences()
                .iter()
                .map(|m| m.measure)
                .collect::<Vec<_>>(),
            [0, 1, 2, 1, 2, 3]
        );
        assert!((silent.end_seconds() - 13.5).abs() < 1e-9);
        let score = SyncScore::new(&song, order);
        let mut recording =
            Recording::youtube("Original timing study".into(), "M7lc1UVf-VE").unwrap();
        let positions = [
            SyncPosition {
                measure: 0,
                offset_ticks: 0,
                occurrence: 0,
            },
            score.terminal_position().unwrap(),
        ];
        for (position, time) in positions.into_iter().zip([1000, 14_500]) {
            recording
                .set_sync_marker(
                    &score,
                    SyncMarker {
                        id: uuid::Uuid::new_v4(),
                        position,
                        timestamp: Milliseconds(time),
                        description: String::new(),
                        score_structure: None,
                    },
                    None,
                )
                .unwrap();
        }
        let mut settings = recording.sync_settings();
        settings.quick.offset_ms = 1000;
        let quick = OffsetMap::new(&score, timeline, settings.quick, None).unwrap();
        let advanced = TimingMap::new(&score, timeline, &recording).unwrap();
        // Quarter beats before, on and after both changes, including the repeated occurrence.
        let now = Instant::now();
        for (index, seconds) in [
            0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.5, 4.5, 5.5, 6.5, 6.75, 7.0, 7.25, 7.75, 8.75, 9.75,
            10.75, 11.75, 12.0, 12.25, 12.5, 12.75, 13.0, 13.25,
        ]
        .into_iter()
        .enumerate()
        {
            let tick = index as u64 * 480;
            assert!(
                sequence
                    .notes
                    .iter()
                    .any(|note| note.on_tick == tick && (note.on - seconds).abs() < 1e-9)
            );
            silent.seek_seconds(seconds, now);
            assert!((silent.expanded_position(now).2 - tick as f64).abs() < 1e-8);
            let video_ms = seconds * 1000.0 + 1000.0;
            for seek in [
                quick.recording_at(timeline, order, tick as f64),
                advanced.recording_at(timeline, order, tick as f64),
            ] {
                assert!((seek.unwrap() - video_ms).abs() < 1e-8);
            }
            for point in [
                quick.score_at(timeline, order, video_ms),
                advanced.score_at(timeline, order, video_ms),
            ] {
                assert!((point.unwrap().expanded_tick - tick as f64).abs() < 1e-8);
            }
        }
    }
}

#[test]
fn original_legacy_study_has_the_same_normalized_events_in_gp3_through_modern_zip() {
    let source = study();
    let scores = [
        fixture(3, 0),
        fixture(4, 0),
        fixture(5, 0),
        fixture(5, 1),
        source.write_gpx().unwrap(),
        source.write_gp().unwrap(),
    ];
    for data in scores {
        let imported = import::import(&data, None).unwrap();
        let song = &imported.project.song;
        let track = &song.tracks[0];
        assert_eq!(song.tempos[0].milli_bpm, 110_000);
        assert_eq!(
            (
                song.measures[0].meter.beats,
                song.measures[0].meter.denominator
            ),
            (4, 4)
        );
        let tuning = track.instrument.tuning.as_ref().unwrap();
        let mut strings = tuning
            .open_strings()
            .iter()
            .map(|p| p.0)
            .collect::<Vec<_>>();
        strings.sort_unstable();
        assert_eq!(strings, [37, 42, 47, 52, 57, 61, 66]);
        let event = &track.events[0];
        assert_eq!(
            (
                event.measure,
                event.voice,
                event.offset_ticks,
                event.duration_ticks
            ),
            (0, 0, 0, 480)
        );
        let EventKind::Chord(notes) = &event.kind else {
            panic!("expected the first event to be a chord");
        };
        let mut normalized = notes
            .iter()
            .map(|note| {
                let f = note.fingering.unwrap();
                (
                    note.pitch.0,
                    tuning.open_strings()[f.string as usize].0,
                    f.fret,
                    note.velocity,
                )
            })
            .collect::<Vec<_>>();
        normalized.sort_unstable();
        assert_eq!(normalized, [(40, 37, 3, 95), (66, 66, 0, 95)]);
        let rest = &track.events[1];
        assert!(matches!(rest.kind, EventKind::Rest));
        assert_eq!((rest.offset_ticks, rest.duration_ticks), (480, 480));
        let scheduled = Sequence::new(song).unwrap();
        assert_eq!(
            scheduled
                .notes
                .iter()
                .map(|n| (n.key, n.on, n.off))
                .collect::<Vec<_>>(),
            [(40, 0.0, 60.0 / 110.0), (66, 0.0, 60.0 / 110.0)]
        );
    }
}

#[test]
fn legacy_on_beat_grace_chord_preserves_its_authored_strings_and_velocities()
-> Result<(), Box<dyn std::error::Error>> {
    use fretforge::engraving::{Notation, grace_link};
    use fretforge::transport::Timeline;
    let mut source = study();
    let principal = &mut source.tracks[0].measures[0].voices[0].beats[0];
    principal.notes[0].effect.grace = Some(guitarpro::model::legacy::effects::GraceEffect {
        fret: 1,
        velocity: 79,
        duration: 128,
        is_on_beat: true,
        transition: guitarpro::GraceEffectTransition::Hammer,
        ..Default::default()
    });
    principal.notes[1].effect.grace = Some(guitarpro::model::legacy::effects::GraceEffect {
        fret: 2,
        velocity: 111,
        duration: 128,
        is_on_beat: true,
        transition: guitarpro::GraceEffectTransition::Hammer,
        ..Default::default()
    });
    let bytes = source.write((5, 0, 0), None)?;
    let project = import::import(&bytes, None)?.project;
    let track = &project.song.tracks[0];
    let timeline = Timeline::new(&project.song);
    let notation = Notation::new(track, &timeline);
    let EventKind::Chord(graces) = &track.events[0].kind else {
        panic!("expected a grace chord")
    };
    assert_eq!(track.events[0].duration_ticks, 15);
    assert_eq!(track.events[1].offset_ticks, 15);
    assert_eq!(
        (notation.events[1].offset, notation.events[1].duration),
        (0, 480)
    );
    assert_eq!(
        graces
            .iter()
            .map(|note| (note.pitch.0, note.velocity))
            .collect::<Vec<_>>(),
        [(68, 111), (38, 79)]
    );
    for grace in graces {
        let target = notation.note(grace_link(grace).unwrap().0).unwrap().1;
        assert_eq!(
            grace.fingering.unwrap().string,
            target.fingering.unwrap().string
        );
    }
    Ok(())
}

#[test]
fn encoded_legacy_ending_masks_are_normalized_across_gp3_gp4_and_gp5()
-> Result<(), Box<dyn std::error::Error>> {
    let mut source = study();
    source
        .measure_headers
        .resize(3, source.measure_headers[0].clone());
    source.measure_headers[0].repeat_open = true;
    source.measure_headers[1].repeat_alternative = 1;
    source.measure_headers[1].repeat_close = 1;
    source.measure_headers[2].repeat_alternative = 2;
    let track = &mut source.tracks[0];
    track.measures.resize(3, track.measures[0].clone());
    for version in [3, 4, 5] {
        let bytes = source.write((version, 0, 0), None)?;
        let imported = import::import(&bytes, None)?;
        let song = &imported.project.song;
        assert_eq!(song.measures[1].ending_passes, [1], "GP{version}");
        assert_eq!(song.measures[2].ending_passes, [2], "GP{version}");
        let seq = Sequence::new(song)?;
        assert_eq!(
            seq.order
                .occurrences()
                .iter()
                .map(|occ| occ.measure)
                .collect::<Vec<_>>(),
            [0, 1, 0, 2]
        );
    }
    Ok(())
}

#[test]
fn encoded_legacy_prebend_renders_one_semitone_above_the_written_note()
-> Result<(), Box<dyn std::error::Error>> {
    use fretforge::audio::{
        bank::{BankSet, Library, Preset},
        synth::{Command, Renderer, TrackMix},
    };
    use guitarpro::model::legacy::effects::{BendEffect, BendPoint};
    use std::sync::Arc;

    let mut source = study();
    let beat = &mut source.tracks[0].measures[0].voices[0].beats[0];
    beat.notes.remove(0);
    beat.notes[0].effect.bend = Some(BendEffect {
        points: [0, 12]
            .map(|position| BendPoint {
                position,
                value: 2,
                vibrato: false,
            })
            .into(),
        ..Default::default()
    });
    let bytes = source.write((5, 0, 0), None)?;
    let imported = import::import(&bytes, None)?;
    let song = &imported.project.song;
    let sequence = Arc::new(Sequence::new(song)?);
    assert_eq!(sequence.notes[0].key, 66);
    assert_eq!(sequence.notes[0].modulation_at(240.0).0, 100.0);
    let track = &song.tracks[0];
    let (banks, _) = BankSet::load(None, Library::Recorded)?;
    let mut renderer = Renderer::with_banks(
        sequence,
        Arc::new(banks),
        48_000,
        &[TrackMix {
            preset: Preset::for_track(track, 27),
            mixer: (&track.mixer).into(),
        }],
        0.65,
    )?;
    renderer.command(Command::Play {
        seconds: 0.0,
        speed: 1.0,
        revision: 1,
    });
    let mut pcm = Vec::new();
    renderer.render(16_000, |l, r| pcm.push((l + r) * 0.5));
    let steady = &pcm[4500..15500];
    let fit = |lag: usize| {
        let (a, b) = (&steady[..steady.len() - lag], &steady[lag..]);
        let power = |samples: &[f32]| samples.iter().map(|x| x * x).sum::<f32>();
        a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>() / (power(a) * power(b)).sqrt()
    };
    let lag = (109..138)
        .max_by(|&a, &b| fit(a).total_cmp(&fit(b)))
        .unwrap();
    assert!(
        fit(lag) > 0.5 && (48_000.0 / lag as f32 - 391.995).abs() < 5.0,
        "lag {lag}, fit {}",
        fit(lag)
    );
    Ok(())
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
            assert!(bend.articulations.iter().any(|mark| matches!(mark, Articulation::StringBend { curve, .. } if curve.0.last().unwrap().cents == 100)));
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
            target: principal.id,
            timing: Some(fretforge::music::GraceTiming {
                on_beat: false,
                borrowed_ticks: 15
            }),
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
#[test]
fn encoded_grace_transitions_preserve_sounding_events_and_frets() {
    use fretforge::music::{Articulation as A, EventKind, GraceTiming, TransitionTechnique as T};

    let data = import_repair::grace_study().unwrap();
    let imported = fretforge::import::import(&data, None).unwrap();
    let song = &imported.project.song;
    let track = &song.tracks[0];
    let seq = Sequence::new(song).unwrap();
    let event = |measure, offset| {
        track
            .events
            .iter()
            .find_map(|e| {
                let EventKind::Chord(notes) = &e.kind else {
                    return None;
                };
                (e.measure == measure && e.offset_ticks == offset).then_some((e, &notes[0]))
            })
            .unwrap()
    };
    for (measure, offset, main_offset, frets, transition) in [
        (0, 1905, 0, (5, 7), None),
        (1, 480, 495, (9, 11), Some(T::LegatoSlide)),
        (1, 1200, 1215, (16, 14), Some(T::PullOff)),
    ] {
        let (grace_event, grace) = event(measure, offset);
        let (principal_event, principal) = event(1, main_offset);
        assert_eq!(
            (
                grace.fingering.unwrap().fret,
                principal.fingering.unwrap().fret
            ),
            frets
        );
        assert_eq!(grace_event.duration_ticks, 15);
        assert_eq!(grace.velocity, 95);
        assert_eq!(
            principal_event.duration_ticks,
            if measure == 0 { 240 } else { 225 }
        );
        assert!(grace.articulations.contains(&A::GraceNote {
            target: principal.id,
            timing: Some(GraceTiming {
                on_beat: measure == 1,
                borrowed_ticks: 15
            }),
        }));
        assert_eq!(
            grace.articulations.iter().find_map(|a| match a {
                A::Transition { technique, target } if *target == principal.id => Some(*technique),
                _ => None,
            }),
            transition
        );
        let bend: Vec<_> = grace
            .articulations
            .iter()
            .filter_map(|a| match a {
                A::StringBend { curve, .. } => Some(curve),
                _ => None,
            })
            .collect();
        if measure == 0 {
            assert_eq!(bend.len(), 1);
            assert_eq!(
                bend[0]
                    .0
                    .iter()
                    .map(|p| (p.offset_ticks, p.cents))
                    .collect::<Vec<_>>(),
                [(0, 0), (15, 200)]
            );
            assert_eq!(grace.articulations.len(), 2);
        } else {
            assert!(bend.is_empty());
        }
        for (note, tick) in [
            (grace, u32::from(measure == 1) * 1920 + offset),
            (principal, 1920 + main_offset),
        ] {
            let scheduled = seq.notes.iter().find(|s| s.source_note == note.id).unwrap();
            assert_eq!((scheduled.track, scheduled.key), (0, note.pitch.0 as u8));
            if note.id == grace.id {
                assert_eq!(scheduled.velocity, 95);
            }
            assert!((scheduled.on - f64::from(tick) / 960.0).abs() < 1e-9);
            if measure == 0 {
                let expected = if note.id == grace.id {
                    [0.0, 100.0, 200.0]
                } else {
                    [0.0; 3]
                };
                assert_eq!(
                    [0.0, 7.5, 15.0]
                        .map(|offset| scheduled.modulation_at(f64::from(tick) + offset).0),
                    expected
                );
            }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("grace.ffsong");
    imported.project.save_new(&path).unwrap();
    assert_eq!(
        fretforge::project::Project::load(&path).unwrap().song,
        *song
    );
}

#[test]
fn legacy_key_signatures_are_read_with_their_changes() -> Result<(), Box<dyn std::error::Error>> {
    use fretforge::music::Key;
    let key = |sharps, minor| Key { sharps, minor };
    for version in [(3, 0, 0), (4, 0, 0), (5, 1, 0)] {
        let mut score = study();
        let bar = score.tracks[0].measures[0].clone();
        for number in 2..=3 {
            let start = score.measure_headers[0].start + 3840 * (number - 1);
            score.measure_headers.push(guitarpro::MeasureHeader {
                number: number as u16,
                start,
                ..Default::default()
            });
            score.tracks[0].measures.push(bar.clone());
        }
        for (header, (sharps, minor)) in
            score
                .measure_headers
                .iter_mut()
                .zip([(-3, false), (-3, false), (4, true)])
        {
            header.key_signature.key = sharps;
            header.key_signature.is_minor = minor;
        }
        if version.0 == 3 {
            score.key.key = -3;
        }
        let bytes = score.write(version, None)?;
        let imported = fretforge::import::import(&bytes, None)?.project;
        let keys: Vec<_> = imported.song.measures.iter().map(|bar| bar.key).collect();
        // The test writer only stores the key of the song in the oldest format.
        let last = if version.0 == 3 {
            key(-3, false)
        } else {
            key(4, true)
        };
        assert_eq!(keys, [key(-3, false), key(-3, false), last], "{version:?}");
    }
    Ok(())
}
