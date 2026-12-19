//! Original "Lantern Circuit" and compact synthetic Songsterr regression inputs.
use std::sync::Arc;

use fretforge::{
    audio::{
        bank,
        sequence::Sequence,
        synth::{Command, Renderer, TrackMix},
    },
    engraving::{Notation, grace_link},
    import::{
        self, Format, ImportError, WarningKind,
        providers::{ImportAvailability, songsterr_link},
        songsterr,
        sources::{Availability, SourceId},
        workflow::{Candidate, Selection},
    },
    music::{
        Articulation, BendKind, Event, EventKind, Fingering, Note, Pitch, TransitionTechnique,
    },
    project::Project,
    recording::RecordingSource,
    transport::Timeline,
};
use serde_json::{Value, json};

const STUDY: &[u8] = include_bytes!("fixtures/lantern-circuit.songsterr.json");
type TestResult = Result<(), Box<dyn std::error::Error>>;

fn notes(event: &Event) -> &[Note] {
    match &event.kind {
        EventKind::Chord(notes) => notes,
        EventKind::Rest => &[],
    }
}

fn standalone(beats: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "version": 8, "tuning": [64,59,55,50,45,40], "frets": 24, "instrumentId": 27,
        "measures": [{"signature": [4,4], "voices": [{"beats": beats}]}]
    }))
    .unwrap()
}

#[test]
fn recognizes_only_canonical_public_songsterr_song_links_offline() {
    for url in [
        "https://www.songsterr.com/a/wsa/lantern-circuit-tab-s901",
        "https://songsterr.com:443/a/wsa/lantern-circuit-tab-s901/?revision=17#track=2",
        "  https://SONGSTERR.COM/a/wsa/lantern-circuit-tab-s901  ",
    ] {
        let link = songsterr_link(url).unwrap();
        assert_eq!(link.song_id, 901, "{url}");
        assert_eq!((link.track_index, link.revision_id), (None, None));
        assert!(matches!(
            import::online::DirectUrl::parse(url),
            Err(import::online::Error::Provider(SourceId::Songsterr))
        ));
    }
    let track = songsterr_link("https://songsterr.com/a/wsa/lantern-tab-s901t0/r17").unwrap();
    assert_eq!(
        (track.song_id, track.track_index, track.revision_id),
        (901, Some(0), Some(17))
    );
    let current = songsterr_link("https://songsterr.com/a/wsa/lantern-tab-s901t7").unwrap();
    assert_eq!((current.track_index, current.revision_id), (Some(7), None));
    for url in [
        "http://www.songsterr.com/a/wsa/lantern-tab-s901",
        "https://user:secret@songsterr.com/a/wsa/lantern-tab-s901",
        "https://@songsterr.com/a/wsa/lantern-tab-s901",
        "https://songsterr.com.evil.example/a/wsa/lantern-tab-s901",
        "https://evil.example/a/wsa/lantern-tab-s901?host=songsterr.com",
        "https://static.songsterr.com/a/wsa/lantern-tab-s901",
        "https://songsterr.com:444/a/wsa/lantern-tab-s901",
        "https://songsterr.com/a/wsa/other/../lantern-tab-s901",
        "https://songsterr.com/a/wsa/other%2Flantern-tab-s901",
        "https://songsterr.com/a/wsa/lantern-tab-s0",
        "https://songsterr.com/a/wsa/lantern-tab-s18446744073709551616",
        "https://songsterr.com/?next=/a/wsa/lantern-tab-s901",
        "https://songsterr.com/a/wsa/lantern-tab-s901/asset.json",
        "https://songsterr.com/a/wsa/lantern-tab-s901/r17",
        "https://songsterr.com/a/wsa/lantern-tab-s901t0/r0",
        "https://songsterr.com/a/wsa/lantern-tab-s901t0/r17/../r18",
    ] {
        assert!(songsterr_link(url).is_err(), "{url}");
    }
}

#[test]
fn normalizes_source_metadata_without_using_native_display_defaults() -> TestResult {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("lantern.songsterr.json");
    std::fs::write(&input, STUDY)?;
    let candidate = Candidate::from_songsterr_file(&input)?;
    let metadata = candidate.report().provider.as_ref().unwrap();
    assert_eq!(metadata.provider, SourceId::Songsterr);
    assert_eq!(metadata.format, Some(Format::SongsterrJson));
    assert_eq!(metadata.source_id.as_deref(), Some("901"));
    assert_eq!(metadata.revision.as_deref(), Some("17"));
    assert_eq!(metadata.title.as_deref(), Some("Lantern Circuit"));
    assert_eq!(
        metadata.artist.as_deref(),
        Some("FretForge Original Studies")
    );
    assert_eq!(
        metadata.arrangement_author.as_deref(),
        Some("Fixture author")
    );
    assert_eq!(metadata.import, ImportAvailability::LocalFile);
    assert_eq!(metadata.recording_available, Some(true));
    let tracks = metadata.tracks.as_ref().unwrap();
    assert_eq!(tracks[1].part_id.as_deref(), Some("1"));
    assert_eq!(tracks[1].midi_program, Some(30));
    assert_eq!(tracks[1].string_count, Some(7));
    assert_eq!(tracks[1].tuning.as_ref().unwrap()[0], Pitch(37));
    assert_eq!(tracks[2].string_count, Some(8));
    assert_eq!(tracks[4].percussion, Some(true));
    assert_eq!(tracks[5].string_count, None);
    assert_eq!(tracks[5].tuning, None);
    assert_eq!(
        candidate.provenance.filename.as_deref(),
        Some("lantern.songsterr.json")
    );
    assert!(candidate.compatibility_text().contains("revision 17"));
    assert!(
        candidate
            .compatibility_text()
            .contains("no verified synchronization map")
    );
    assert_eq!(std::fs::read(&input)?, STUDY);

    let bytes =
        br#"{"measures":[{"voices":[{"beats":[{"duration":[1,4],"notes":[{"midiPitch":60}]}]}]}]}"#;
    let bare = Candidate::from_songsterr_json(bytes)?;
    let unknown = bare.report().provider.as_ref().unwrap();
    assert_eq!(unknown.title, None);
    assert_eq!(unknown.artist, None);
    assert_eq!(unknown.source_id, None);
    assert_eq!(unknown.revision, None);
    assert_eq!(unknown.recording_available, None);
    let track = &unknown.tracks.as_ref().unwrap()[0];
    assert_eq!(track.name, None);
    assert_eq!(track.instrument, None);
    assert_eq!(track.string_count, None);
    assert_eq!(track.percussion, None);
    assert!(
        bare.compatibility_text()
            .contains("No verified recording association")
    );
    Ok(())
}

#[test]
fn encoded_instruments_preserve_source_pitches_and_string_indexing() -> TestResult {
    let score = songsterr::interpret(STUDY)?;
    let song = &score.project.song;
    assert_eq!(score.report.format, Format::SongsterrJson);
    assert_eq!(score.report.version.as_deref(), Some("8"));
    assert_eq!(song.title, "Lantern Circuit");
    assert_eq!(song.artist, "FretForge Original Studies");
    assert_eq!(song.contributors[0].name, "Fixture author");
    assert!(
        song.attribution.source.contains("song 901")
            && song.attribution.source.contains("revision 17")
    );
    assert_eq!(song.tracks.len(), 6);
    for (track, expected) in song.tracks.iter().take(4).zip([
        (6, vec![(67, 5, 3)]),
        (7, vec![(37, 0, 0)]),
        (8, vec![(30, 1, 0), (35, 0, 0)]),
        (4, vec![(30, 0, 2)]),
    ]) {
        assert_eq!(
            track
                .instrument
                .tuning
                .as_ref()
                .unwrap()
                .open_strings()
                .len(),
            expected.0
        );
        assert_eq!(
            notes(&track.events[0])
                .iter()
                .map(|note| {
                    let fret = note.fingering.unwrap();
                    (note.pitch.0, fret.string, fret.fret)
                })
                .collect::<Vec<_>>(),
            expected.1
        );
    }
    assert_eq!(score.report.tracks[1].capo, 2);
    assert_eq!(
        song.tracks[1]
            .instrument
            .tuning
            .as_ref()
            .unwrap()
            .fret_count(),
        22
    );
    assert_eq!(
        song.tracks[4].instrument.preset.as_deref(),
        Some("gm:128:0")
    );
    assert_eq!(song.tracks[5].instrument.preset.as_deref(), Some("gm:0:4"));
    for (track, pitches) in song.tracks[4..].iter().zip([[36, 42], [60, 76]]) {
        assert!(track.instrument.tuning.is_none());
        assert_eq!(
            notes(&track.events[0])
                .iter()
                .map(|note| note.pitch.0)
                .collect::<Vec<_>>(),
            pitches
        );
        assert!(
            notes(&track.events[0])
                .iter()
                .all(|note| note.fingering.is_none())
        );
    }
    assert_eq!(notes(&song.tracks[5].events[0])[1].velocity, 85);
    assert!(
        score
            .report
            .note_sources
            .iter()
            .any(|note| note.track == 2 && note.string == Some(7) && note.fret == Some(0))
    );
    Ok(())
}

#[test]
fn pickup_tempo_repeat_and_written_tuplet_preserve_voice_boundaries() -> TestResult {
    let score = songsterr::interpret(STUDY)?;
    let song = &score.project.song;
    assert_eq!(Timeline::new(song).starts(), [0, 480, 2400, 4320, 5760]);
    assert_eq!(
        song.tempos
            .iter()
            .map(|tempo| (tempo.tick, tempo.milli_bpm))
            .collect::<Vec<_>>(),
        [(0, 100_000), (1440, 125_000), (4320, 147_500)]
    );
    assert_eq!(song.measures[1].section.as_deref(), Some("Circuit"));
    assert_eq!(song.measures[2].ending_passes, [1]);
    assert_eq!(song.measures[3].ending_passes, [2]);
    let group = &song.tracks[0].tuplets[0];
    assert_eq!(
        (
            group.measure,
            group.voice,
            group.ratio.actual,
            group.ratio.normal
        ),
        (1, 0, 3, 2)
    );
    assert_eq!(group.bounds(), Some((0, 480)));
    assert!(group.members[2].note.is_none());
    assert_eq!(
        song.tracks[0]
            .events
            .iter()
            .filter(|event| event.voice == 1)
            .count(),
        4
    );
    let sequence = Sequence::new(song)?;
    assert_eq!(
        sequence
            .order
            .occurrences()
            .iter()
            .map(|bar| bar.measure)
            .collect::<Vec<_>>(),
        [0, 1, 2, 1, 3]
    );
    assert_eq!(score.report.tuplets, 1);
    assert_eq!(score.report.partial_measures, 1);
    assert_eq!(score.report.ending_measures, 2);
    Ok(())
}

#[test]
fn graces_and_bends_preserve_sounding_and_written_timing() -> TestResult {
    let score = songsterr::interpret(STUDY)?;
    let song = &score.project.song;
    let track = &song.tracks[0];
    let timeline = Timeline::new(song);
    let notation = Notation::new(track, &timeline);

    assert_eq!(
        (track.events[0].duration_ticks, notation.events[0].duration),
        (390, 480)
    );
    let grace = &notes(&track.events[1])[0];
    let (target, timing) = grace_link(grace).unwrap();
    assert_eq!(timing.unwrap().borrowed_ticks, 60);
    assert_eq!(
        (
            track.events[1].measure,
            track.events[1].offset_ticks,
            track.events[1].duration_ticks,
            grace.velocity
        ),
        (0, 390, 60, 61)
    );
    assert_eq!(
        notation.events[notation.owner(grace.id).unwrap()].measure,
        1
    );
    assert_eq!(notation.events[notation.owner(grace.id).unwrap()].offset, 0);
    assert_eq!(target, notes(&track.events[3])[0].id);
    assert!(
        !grace
            .articulations
            .iter()
            .any(|mark| matches!(mark, Articulation::Transition { .. }))
    );
    let curve = grace
        .articulations
        .iter()
        .find_map(|mark| match mark {
            Articulation::StringBend {
                kind: BendKind::Bend,
                curve,
            } => Some(curve),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        curve
            .0
            .iter()
            .map(|point| (point.offset_ticks, point.cents))
            .collect::<Vec<_>>(),
        [(0, 0), (20, 50), (40, 150), (60, 200)]
    );
    assert!(
        notes(&track.events[2])[0]
            .articulations
            .contains(&Articulation::Transition {
                technique: TransitionTechnique::ShiftSlide,
                target,
            })
    );
    assert!(
        notes(&track.events[3])[0]
            .articulations
            .contains(&Articulation::Transition {
                technique: TransitionTechnique::HammerOn,
                target: notes(&track.events[4])[0].id,
            })
    );
    assert_eq!(notes(&track.events[3])[0].velocity, 63);

    let on = &notes(&track.events[6])[0];
    let (_, timing) = grace_link(on).unwrap();
    assert!(timing.unwrap().on_beat);
    assert_eq!(on.velocity, 77);
    assert_eq!(
        (track.events[7].offset_ticks, track.events[7].duration_ticks),
        (540, 420)
    );
    assert_eq!(
        (notation.events[7].offset, notation.events[7].duration),
        (480, 480)
    );
    assert!(
        notes(&track.events[7])[0]
            .articulations
            .contains(&Articulation::TremoloPicking {
                subdivision_ticks: 60
            })
    );
    let seq = Sequence::new(song)?;
    let playing = seq
        .notes
        .iter()
        .find(|note| note.source_note == grace.id)
        .unwrap();
    assert_eq!(
        (playing.key, playing.on_tick, playing.gate_tick),
        (66, 390, 450)
    );
    assert!((playing.modulation_at(430.0).0 - 150.0).abs() < 0.01);
    Ok(())
}

#[test]
fn ties_do_not_retrigger_and_invalid_connected_techniques_do_not_guess() -> TestResult {
    let score = songsterr::interpret(STUDY)?;
    let track = &score.project.song.tracks[0];
    let previous = &notes(&track.events[9])[0];
    let tied = &notes(&track.events[10])[0];
    assert_eq!(previous.tie_to, Some(tied.id));
    let seq = Sequence::new(&score.project.song)?;
    assert_eq!(
        seq.notes
            .iter()
            .filter(|note| note.source_note == previous.id)
            .count(),
        2
    );
    assert!(!seq.notes.iter().any(|note| note.source_note == tied.id));
    assert!(
        seq.notes
            .iter()
            .any(|note| note.source_note == previous.id && note.gate_tick == 4320)
    );
    assert!(
        score
            .report
            .warnings
            .iter()
            .any(|warning| warning.kind == WarningKind::Technique
                && warning.message.contains("Unknown Songsterr slide"))
    );

    let bytes = standalone(vec![
        json!({"duration":[1,4],"notes":[{"string":0,"fret":4,"slide":"legato"}]}),
        json!({"duration":[1,4],"notes":[{"string":2,"fret":4,"tie":true}]}),
        json!({"duration":[1,4],"notes":[{"string":0,"fret":7}]}),
    ]);
    let score = songsterr::interpret(&bytes)?;
    let first = &notes(&score.project.song.tracks[0].events[0])[0];
    assert!(first.tie_to.is_none());
    assert!(
        !first
            .articulations
            .iter()
            .any(|mark| matches!(mark, Articulation::Transition { .. }))
    );
    for detail in ["same-string destination", "equal-pitch source"] {
        assert!(
            score
                .report
                .warnings
                .iter()
                .any(|warning| warning.message.contains(detail) && !warning.examples.is_empty())
        );
    }
    Ok(())
}

#[test]
fn irregular_fractions_round_once_and_elapsed_tuplet_ratio_is_derived() -> TestResult {
    let beats = (0..7)
        .map(|i| {
            json!({
                "type": 8, "duration":[1,14], "tuplet":7, "tupletStart":i==0, "tupletStop":i==6,
                "notes":[{"string":5,"fret":i}]
            })
        })
        .collect();
    let score = songsterr::interpret(&standalone(beats))?;
    let track = &score.project.song.tracks[0];
    assert_eq!(
        track
            .events
            .iter()
            .map(|event| event.offset_ticks)
            .collect::<Vec<_>>(),
        [0, 137, 274, 411, 549, 686, 823]
    );
    assert_eq!(track.tuplets[0].bounds(), Some((0, 960)));
    assert_eq!(
        (track.tuplets[0].ratio.actual, track.tuplets[0].ratio.normal),
        (7, 4)
    );
    assert!(
        score
            .report
            .warnings
            .iter()
            .any(|w| w.message.contains("cumulative boundaries"))
    );

    let beats = (0..2)
        .map(|i| {
            json!({
                "type":8, "duration":[3,16], "tuplet":2, "tupletStart":i==0, "tupletStop":i==1,
                "notes":[{"string":5,"fret":i}]
            })
        })
        .collect();
    let score = songsterr::interpret(&standalone(beats))?;
    let group = &score.project.song.tracks[0].tuplets[0];
    assert_eq!(group.bounds(), Some((0, 720)));
    assert_eq!((group.ratio.actual, group.ratio.normal), (2, 3));
    Ok(())
}

#[test]
fn incomplete_and_malformed_inputs_fail_with_bounded_diagnostics() -> TestResult {
    for bytes in [b"{".as_slice(), b"{}", b"{\"revisions\":[]}", b"{\"measures\":[]}", b"{\"measures\":[{\"voices\":[{\"beats\":[{\"duration\":[1,0],\"notes\":[{\"string\":0,\"fret\":1}]}]}]}]}"] {
        assert!(songsterr::interpret(bytes).is_err());
    }
    assert!(matches!(
        songsterr::interpret(&vec![b' '; songsterr::MAX_JSON_BYTES + 1]),
        Err(ImportError::Limit(_))
    ));
    assert!(matches!(
        songsterr::interpret(&[b'['; 49]),
        Err(ImportError::Limit(_))
    ));
    assert!(matches!(
        songsterr::interpret(&vec![b','; 1_500_001]),
        Err(ImportError::Limit(_))
    ));
    let mut document: Value = serde_json::from_slice(STUDY)?;
    document["revisions"][1]["revision"]["revisionId"] = json!(91);
    assert!(songsterr::interpret(&serde_json::to_vec(&document)?).is_err());
    document["revisions"][1]["revision"]["revisionId"] = json!(17);
    document["revisions"].as_array_mut().unwrap().pop();
    let partial = songsterr::interpret(&serde_json::to_vec(&document)?)?;
    assert!(
        partial
            .report
            .warnings
            .iter()
            .any(|warning| warning.message.contains("omits revisions"))
    );
    Ok(())
}

#[test]
fn explicit_local_candidate_saves_and_reopens_with_inert_recording_metadata() -> TestResult {
    assert_eq!(
        SourceId::Songsterr.capability().availability,
        Availability::Available
    );
    assert!(import::import(STUDY, Some("lantern-circuit.json")).is_err());
    let candidate = Candidate::from_songsterr_json(STUDY)?;
    assert_eq!(candidate.provenance.source, SourceId::Songsterr);
    assert_eq!(candidate.format_name(), "Songsterr JSON");
    assert!(candidate.compatibility_text().contains("synchronization"));
    let project = candidate
        .finish(Selection {
            tracks: candidate.all_tracks(),
            guitar: None,
        })?
        .project;
    let recording = &project.recordings[0];
    assert_eq!(
        recording.source,
        RecordingSource::Youtube {
            video_id: "Fixture0001".into()
        }
    );
    assert!(recording.markers.is_empty());
    assert!(project.assets.is_empty());
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("lantern.ffsong");
    project.save_new(&file)?;
    assert_eq!(Project::load(&file)?, project);
    Ok(())
}

#[test]
fn songsterr_recording_urls_and_ambiguous_alignment_stay_inert() -> TestResult {
    let mut document: Value = serde_json::from_slice(STUDY)?;
    document["meta"]["youtubeUrl"] =
        json!("https://www.youtube.com/watch?v=Fixture0001&t=42&reference=test");
    document["meta"]["offset"] = json!(42);
    let candidate = Candidate::from_songsterr_json(&serde_json::to_vec(&document)?)?;
    assert_eq!(candidate.project().recordings.len(), 1);
    assert_eq!(
        candidate.project().recordings[0].source,
        RecordingSource::Youtube {
            video_id: "Fixture0001".into(),
        }
    );
    assert!(candidate.project().recordings[0].markers.is_empty());
    assert!(!candidate.compatibility_text().contains("reference=test"));

    for other in [
        "https://example.org/watch?v=Fixture0001",
        "https://youtu.be/Fixture0002",
    ] {
        document["meta"]["youtubeUrl"] = json!(other);
        let candidate = Candidate::from_songsterr_json(&serde_json::to_vec(&document)?)?;
        assert!(candidate.project().recordings.is_empty());
        assert_eq!(
            candidate
                .report()
                .provider
                .as_ref()
                .unwrap()
                .recording_available,
            None
        );
        let text = candidate.compatibility_text();
        assert!(text.contains("conflicting explicit Songsterr YouTube references"));
        assert!(text.contains("No verified recording association"));
    }
    Ok(())
}

#[test]
fn overlap_and_disagreeing_pitch_keep_notes_without_invalid_fingerings() -> TestResult {
    let bytes = br#"{"tuning":[64,59,55,50,45,40],"instrumentId":27,"frets":24,"measures":[{"voices":[
       {"beats":[{"duration":[1,4],"notes":[{"string":0,"fret":2}]}]},
       {"beats":[{"duration":[1,8],"notes":[{"string":0,"fret":5}]},{"duration":[1,8],"notes":[{"string":3,"fret":0,"midi":51}]}]}
    ]}]}"#;
    let imported = songsterr::interpret(bytes)?;
    let events = &imported.project.song.tracks[0].events;
    assert_eq!(
        notes(&events[0])[0].fingering,
        Some(Fingering { string: 5, fret: 2 })
    );
    assert_eq!(notes(&events[1])[0].pitch, Pitch(69));
    assert!(notes(&events[1])[0].fingering.is_none());
    assert_eq!(notes(&events[2])[0].pitch, Pitch(51));
    assert!(notes(&events[2])[0].fingering.is_none());
    assert_eq!(Sequence::new(&imported.project.song)?.notes.len(), 3);
    Ok(())
}

#[test]
fn synthesized_lantern_study_has_bounded_audible_pcm() -> TestResult {
    let score = songsterr::interpret(STUDY)?;
    let sequence = Arc::new(Sequence::new(&score.project.song)?);
    let mixes = score
        .project
        .song
        .tracks
        .iter()
        .map(|track| TrackMix {
            preset: bank::Preset::for_track(track, 27),
            mixer: (&track.mixer).into(),
        })
        .collect::<Vec<_>>();
    let mut renderer = Renderer::new(sequence, bank::load(None)?, 48_000, &mixes, 0.5)?;
    renderer.command(Command::Play {
        seconds: 0.0,
        speed: 1.0,
        revision: 1,
    });
    let mut peak = 0.0f32;
    renderer.render(4096, |left, right| {
        assert!(left.is_finite() && right.is_finite());
        peak = peak.max(left.abs()).max(right.abs());
    });
    assert!((0.001..=1.0).contains(&peak));
    Ok(())
}
