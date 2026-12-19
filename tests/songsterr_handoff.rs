use fretforge::{
    import::{
        ImportError, Imported, online,
        songsterr::{self, BrowserMetadata},
        sources::SourceId,
        workflow::{Candidate, Selection},
    },
    music::{EventKind, Fingering, Pitch},
    project::{FORMAT_VERSION, Project},
    recording::{Marker, Milliseconds, MusicalPosition, RecordingSource},
};
use serde_json::{Value, json};

const METADATA: &[u8] = include_bytes!("fixtures/lantern-circuit-browser-metadata.json");
const SCORE: &[u8] = include_bytes!("fixtures/lantern-circuit.songsterr.json");

type TestResult = Result<(), Box<dyn std::error::Error>>;
type NoteEvent = (u32, u16, u32, u32, Pitch, Option<Fingering>, u8);

fn metadata_value() -> Value {
    serde_json::from_slice(METADATA).unwrap()
}

fn parse(value: &Value) -> Result<BrowserMetadata, ImportError> {
    BrowserMetadata::parse(&serde_json::to_vec(value).unwrap())
}

fn authored() -> Value {
    let mut value = metadata_value();
    value["fretforgeRecording"] = json!({
        "version": 1,
        "songId": 901,
        "revisionId": 17,
        "video": "https://www.youtube.com/watch?v=Fixture0001&handoff=discard-this",
        "durationMs": 12000,
        "markers": [
            {"measure": 0, "timeMs": 120},
            {"measure": 1, "beat": 0, "timeMs": 860}
        ]
    });
    value
}

fn musical_events(imported: &Imported) -> Vec<NoteEvent> {
    imported
        .project
        .song
        .tracks
        .iter()
        .flat_map(|track| track.events.iter())
        .flat_map(|event| {
            let notes = match &event.kind {
                EventKind::Chord(notes) => notes.as_slice(),
                _ => &[],
            };
            notes.iter().map(|note| {
                (
                    event.measure,
                    event.voice,
                    event.offset_ticks,
                    event.duration_ticks,
                    note.pitch,
                    note.fingering,
                    note.velocity,
                )
            })
        })
        .collect()
}

#[test]
fn decoded_browser_metadata_is_local_data_and_keeps_musical_authority() -> TestResult {
    let mut payload = metadata_value();
    payload["tracks"][0]["tuning"] = json!([73, 68, 64, 59, 54, 49]);
    payload["tracks"][0]["instrumentId"] = json!(12);
    payload["image"] = json!("unused-transport-hint");
    payload["futureTransport"] = json!({"url": "file:///nonexistent-score.json"});
    let metadata = parse(&payload)?;
    assert_eq!(metadata.identity(), (901, 17));
    assert_eq!(metadata.title(), Some("Lantern Circuit"));
    assert_eq!(metadata.track_count(), 3);

    let mut input: Value = serde_json::from_slice(SCORE)?;
    input["meta"]["title"] = Value::Null;
    input["meta"]["tracks"][0]["name"] = Value::Null;
    input["revisions"][0]["trackMeta"]["title"] = Value::Null;
    input["revisions"][0]["revision"]["name"] = Value::Null;
    let input = serde_json::to_vec(&input)?;
    let plain = songsterr::interpret(&input)?;
    let paired = songsterr::interpret_with_metadata(&input, Some(&metadata))?;
    assert_eq!(paired.project.song.title, "Lantern Circuit");
    assert_eq!(paired.project.song.tracks[0].name, "Handed-off lead");
    let paired_instrument = &paired.project.song.tracks[0].instrument;
    let source_instrument = &plain.project.song.tracks[0].instrument;
    assert_eq!(paired_instrument.library, source_instrument.library);
    assert_eq!(paired_instrument.preset, source_instrument.preset);
    assert_eq!(paired_instrument.tuning, source_instrument.tuning);
    assert_eq!(musical_events(&paired), musical_events(&plain));
    assert!(Candidate::from_songsterr_json(METADATA).is_err());
    assert!(paired.project.assets.is_empty());
    assert!(
        !paired
            .project
            .song
            .attribution
            .source
            .contains("unused-transport-hint")
    );
    Ok(())
}

#[test]
fn malformed_or_changed_metadata_fails_with_bounded_diagnostics() -> TestResult {
    for input in [
        b"<html>blocked</html>".as_slice(),
        b"#songsterr=not-json",
        b"{",
        SCORE,
    ] {
        assert!(matches!(
            BrowserMetadata::parse(input),
            Err(ImportError::MalformedSongsterr(_))
        ));
    }
    for (field, value) in [
        ("songId", json!(0)),
        ("revisionId", json!(9_007_199_254_740_992_u64)),
        ("tracks", json!([{"partId": 0}, {"partId": 0}])),
        ("tracks", json!([{"partId": 0, "tuning": [128]}])),
        ("tracks", json!([])),
        ("title", json!("Invalid\u{0000} title")),
        (
            "byLinkUrl",
            json!("https://www.songsterr.com.example.org/a/wsa/lantern-tab-s901"),
        ),
        (
            "byLinkUrl",
            json!("https://www.songsterr.com/a/wsa/lantern-tab-s902"),
        ),
        (
            "byLinkUrl",
            json!("https://www.songsterr.com/a/wsa/lantern-tab-s901t9/r17"),
        ),
        (
            "byLinkUrl",
            json!("https://www.songsterr.com/a/wsa/lantern-tab-s901t0/r18"),
        ),
        (
            "youtubeUrl",
            json!("https://example.org/watch?v=Fixture0001"),
        ),
    ] {
        let mut payload = metadata_value();
        payload[field] = value;
        assert!(
            matches!(parse(&payload), Err(ImportError::MalformedSongsterr(_))),
            "{field}"
        );
    }
    let long = vec![b' '; 128 * 1024 + 1];
    assert!(matches!(
        BrowserMetadata::parse(&long),
        Err(ImportError::Limit(_))
    ));
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("long.json");
    std::fs::write(&path, long)?;
    assert!(matches!(
        BrowserMetadata::from_file(&path),
        Err(ImportError::Limit(_))
    ));
    Ok(())
}

#[test]
fn explicitly_bound_alignment_survives_selection_and_native_round_trip() -> TestResult {
    let metadata = parse(&authored())?;
    let candidate = Candidate::from_songsterr_json_with_metadata(SCORE, Some(&metadata))?;
    assert_eq!(candidate.provenance.source, SourceId::Songsterr);
    assert!(
        candidate
            .compatibility_text()
            .contains("2 synchronization markers")
    );
    assert!(!candidate.compatibility_text().contains("discard-this"));
    assert_eq!(candidate.preview.tracks.len(), 6);
    let selected = candidate.preview.tracks[1].id;
    let completed = candidate.finish(Selection {
        tracks: [selected].into(),
        guitar: None,
    })?;
    let project = completed.project;
    assert_eq!(project.song.tracks.len(), 1);
    let recording = &project.recordings[0];
    assert_eq!(
        recording.source,
        RecordingSource::Youtube {
            video_id: "Fixture0001".into()
        }
    );
    assert_eq!(recording.duration, Some(Milliseconds(12_000)));
    assert_eq!(
        recording.markers,
        [
            Marker {
                position: MusicalPosition::Measure { measure: 0 },
                timestamp: Milliseconds(120)
            },
            Marker {
                position: MusicalPosition::Beat {
                    measure: 1,
                    beat: 0
                },
                timestamp: Milliseconds(860)
            },
        ]
    );
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("lantern-handoff.ffsong");
    project.save_new(&path)?;
    assert_eq!(Project::load(&path)?, project);
    assert_eq!(FORMAT_VERSION, 2);
    Ok(())
}

#[test]
fn unconfirmed_ids_omit_alignment_and_conflicting_ids_fail() -> TestResult {
    let metadata = parse(&authored())?;
    let mut input: Value = serde_json::from_slice(SCORE)?;
    input["meta"]["songId"] = Value::Null;
    input["meta"]["revisionId"] = Value::Null;
    for entry in input["revisions"].as_array_mut().unwrap() {
        entry["revision"]["songId"] = Value::Null;
        entry["revision"]["revisionId"] = Value::Null;
    }
    let candidate = Candidate::from_songsterr_json_with_metadata(
        &serde_json::to_vec(&input)?,
        Some(&metadata),
    )?;
    assert!(candidate.project().recordings[0].markers.is_empty());
    assert!(
        candidate
            .project()
            .song
            .attribution
            .source
            .contains("locally supplied metadata")
    );
    assert!(
        candidate
            .compatibility_text()
            .contains("does not supply both matching song and revision IDs")
    );
    input["meta"]["songId"] = json!(902);
    let invalid =
        Candidate::from_songsterr_json_with_metadata(&serde_json::to_vec(&input)?, Some(&metadata));
    assert!(matches!(invalid, Err(ImportError::MalformedSongsterr(_))));
    Ok(())
}

#[test]
fn invalid_alignment_is_rejected_before_a_candidate_can_replace_a_project() -> TestResult {
    let mut input = authored();
    input["fretforgeRecording"]["markers"][1]["timeMs"] = json!(100);
    assert!(matches!(
        parse(&input),
        Err(ImportError::MalformedSongsterr(_))
    ));
    let mut input = authored();
    input["fretforgeRecording"]["markers"][1]["measure"] = json!(4000);
    let metadata = parse(&input)?;
    assert!(matches!(
        Candidate::from_songsterr_json_with_metadata(SCORE, Some(&metadata)),
        Err(ImportError::InvalidScore(_))
    ));
    let mut input = authored();
    input["fretforgeRecording"]["revisionId"] = json!(21);
    assert!(matches!(
        parse(&input),
        Err(ImportError::MalformedSongsterr(_))
    ));
    Ok(())
}

#[test]
fn recognized_metadata_does_not_make_provider_urls_downloadable() -> TestResult {
    let metadata = BrowserMetadata::parse(METADATA)?;
    let payload = metadata_value();
    let link = payload["byLinkUrl"].as_str().unwrap();
    assert!(matches!(
        online::DirectUrl::parse(link),
        Err(online::Error::Provider(SourceId::Songsterr))
    ));
    let takeaway = Candidate::from_songsterr_json_with_metadata(SCORE, Some(&metadata))?;
    assert_eq!(takeaway.preview.tracks.len(), 6);
    Ok(())
}
