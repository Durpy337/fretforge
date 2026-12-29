use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Write},
    path::Path,
};

use fretforge::{
    music::{
        Articulation, Attribution, Event, EventKind, Fingering, Instrument, InstrumentPreset,
        Measure, Meter, Mixer, Note, Pitch, Song, Tempo, Track, Tuning, TuningError,
    },
    project::{Arrangement, Asset, Project, ProjectError},
    recording::{
        LocalAudio, Marker, Milliseconds, MusicalPosition, Recording, RecordingSource,
        normalize_youtube_id,
    },
};
use uuid::Uuid;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Original two-measure study, with no externally sourced content.
fn open_string_study() -> Project {
    let mut song = Song::blank();
    song.scale = Some(fretforge::music::Scale {
        root: 4,
        kind: fretforge::music::ScaleKind::MinorPentatonic,
    });
    song.title = "Open String Study".into();
    song.artist = "FretForge fixture".into();
    song.album = "Original Examples".into();
    song.description = "An original low-register chord study.".into();
    song.attribution.license = "CC0-1.0".into();
    song.measures[0].section = Some("Opening".into());
    song.measures[0].repeat_start = true;
    song.measures.push(Measure {
        key: Default::default(),
        meter: Meter {
            beats: 7,
            denominator: 8,
        },
        section: Some("Turnaround".into()),
        repeat_start: false,
        length_ticks: None,
        ending_passes: Vec::new(),
        navigation: Vec::new(),
        triplet_feel: None,
        repeat_end: Some(2),
    });
    song.tempos.push(Tempo {
        tick: 1920,
        milli_bpm: 98_500,
    });
    let mut guitar = preset_track(InstrumentPreset::Guitar7);
    guitar.mixer = Mixer {
        volume: 80,
        pan: -15,
        muted: false,
        solo: true,
    };
    let mut bass = preset_track(InstrumentPreset::Bass5);
    let lead_id = Uuid::new_v4();
    let tied_id = Uuid::new_v4();
    guitar.events = vec![
        Event {
            measure: 0,
            voice: 0,
            offset_ticks: 1440,
            duration_ticks: 480,
            kind: EventKind::Chord(vec![
                Note {
                    id: lead_id,
                    tie_to: Some(tied_id),
                    articulations: vec![Articulation::PalmMute],
                    ..note(35, 0, 0)
                },
                note(40, 1, 0),
            ]),
        },
        Event {
            measure: 0,
            voice: 1,
            offset_ticks: 1440,
            duration_ticks: 240,
            kind: EventKind::Chord(vec![note(64, 6, 0)]),
        },
        Event {
            measure: 1,
            voice: 0,
            offset_ticks: 0,
            duration_ticks: 240,
            kind: EventKind::Chord(vec![Note {
                id: tied_id,
                articulations: vec![Articulation::Vibrato],
                ..note(35, 0, 0)
            }]),
        },
    ];
    bass.events = vec![
        Event {
            measure: 0,
            voice: 0,
            offset_ticks: 0,
            duration_ticks: 480,
            kind: EventKind::Rest,
        },
        Event {
            measure: 1,
            voice: 0,
            offset_ticks: 0,
            duration_ticks: 480,
            kind: EventKind::Chord(vec![note(23, 0, 0)]),
        },
    ];
    let guitar_id = guitar.id;
    song.tracks = vec![guitar, bass];
    let mut project = Project::new(song);
    project.arrangements.push(Arrangement {
        id: Uuid::new_v4(),
        title: "Drop A guitar".into(),
        track_id: guitar_id,
        tuning: InstrumentPreset::Guitar7.tuning(true),
        capo: 0,
        profile: None,
        fingerings: BTreeMap::from([
            (lead_id, Fingering { string: 0, fret: 2 }),
            (tied_id, Fingering { string: 0, fret: 2 }),
        ]),
    });
    project.assets.insert("study.wav".into(), Asset {
        attribution: Attribution { license: "CC0-1.0".into(), source: "Generated one-sample recording".into(), ..Attribution::default() },
        // PCM WAV structure containing one silent 8-bit sample and its pad byte.
        bytes: b"RIFF\x26\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x40\x1f\x00\x00\x40\x1f\x00\x00\x01\x00\x08\x00data\x01\x00\x00\x00\x80\x00".to_vec(),
    });
    project.recordings.push(Recording {
        id: Uuid::new_v4(),
        title: "Fixture recording".into(),
        source: RecordingSource::LocalAudio {
            reference: LocalAudio::Embedded("study.wav".into()),
        },
        duration: Some(Milliseconds(3500)),
        sync_markers: Vec::new(),
        synchronization: None,
        markers: vec![
            Marker {
                position: MusicalPosition::Measure { measure: 0 },
                timestamp: Milliseconds(80),
            },
            Marker {
                position: MusicalPosition::Note { note_id: lead_id },
                timestamp: Milliseconds(1640),
            },
            Marker {
                position: MusicalPosition::Beat {
                    measure: 1,
                    beat: 1,
                },
                timestamp: Milliseconds(2500),
            },
        ],
        attribution: Attribution {
            license: "CC0-1.0".into(),
            ..Attribution::default()
        },
    });
    project
}

fn preset_track(preset: InstrumentPreset) -> Track {
    Track {
        id: Uuid::new_v4(),
        name: preset.label().into(),
        mixer: Mixer::default(),
        events: Vec::new(),
        articulation_spans: Vec::new(),
        spare: Vec::new(),
        tuplets: Vec::new(),
        performance: None,
        instrument: Instrument {
            sound: None,
            library: None,
            name: preset.label().into(),
            preset: Some(preset.key().into()),
            tuning: Some(preset.tuning(false)),
        },
    }
}

fn note(pitch: i16, string: u32, fret: u16) -> Note {
    Note {
        spelling: None,
        id: Uuid::new_v4(),
        pitch: Pitch(pitch),
        fingering: Some(Fingering { string, fret }),
        velocity: 90,
        tie_to: None,
        articulations: Vec::new(),
    }
}

#[test]
fn original_multitrack_study_round_trips_and_safely_replaces() -> TestResult {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("study.ffsong");
    let copy = directory.path().join("study-copy.ffsong");
    let mut project = open_string_study();
    project.recordings.push(Recording::youtube(
        "Independent recording".into(),
        "abcdefghijk",
    )?);
    project.save_new(&path)?;
    assert!(project.save_new(&path).is_err());
    assert_eq!(Project::load(&path)?, project);
    let mut changed = Project::load(&path)?;
    changed.song.title = "Open String Study, revision".into();
    changed.save(&copy)?;
    changed.save(&path)?;
    assert_eq!(Project::load(&copy)?, changed);
    assert_eq!(Project::load(&path)?, changed);

    changed.song.tempos.clear();
    assert!(changed.save(&path).is_err());
    assert_eq!(Project::load(&path)?, Project::load(&copy)?);
    Ok(())
}

#[test]
fn presets_and_custom_tuning_validate() -> TestResult {
    for (preset, notes, frets) in [
        (InstrumentPreset::Guitar6, &[40, 45, 50, 55, 59, 64][..], 22),
        (InstrumentPreset::Guitar7, &[35, 40, 45, 50, 55, 59, 64], 24),
        (
            InstrumentPreset::Guitar8,
            &[30, 35, 40, 45, 50, 55, 59, 64],
            24,
        ),
        (InstrumentPreset::Bass4, &[28, 33, 38, 43], 20),
        (InstrumentPreset::Bass5, &[23, 28, 33, 38, 43], 24),
    ] {
        let standard = preset.tuning(false);
        let drop = preset.tuning(true);
        assert_eq!(
            standard.open_strings(),
            notes.iter().copied().map(Pitch).collect::<Vec<_>>()
        );
        assert_eq!(standard.fret_count(), frets);
        assert_eq!(drop.open_strings()[0], Pitch(notes[0] - 2));
        assert_eq!(drop.open_strings()[1..], standard.open_strings()[1..]);
        standard.validate()?;
        drop.validate()?;
    }

    let custom = vec![
        Pitch(52),
        Pitch(45),
        Pitch(45),
        Pitch(65),
        Pitch(75),
        Pitch(75),
        Pitch(79),
        Pitch(81),
        Pitch(80),
    ];
    let tuning = Tuning::new(custom.clone(), 27)?;
    assert_eq!(tuning.open_strings(), custom);
    assert_eq!(
        tuning.pitch_at(Fingering {
            string: 8,
            fret: 27
        })?,
        Pitch(107)
    );
    assert_eq!(
        tuning.pitch_at(Fingering { string: 9, fret: 0 }),
        Err(TuningError::StringOutOfRange)
    );
    assert_eq!(
        tuning.pitch_at(Fingering {
            string: 0,
            fret: 28
        }),
        Err(TuningError::FretOutOfRange)
    );
    assert_eq!(Tuning::new(vec![], 0), Err(TuningError::NoStrings));
    assert_eq!(
        Tuning::new(vec![Pitch(i16::MAX)], 1),
        Err(TuningError::PitchOverflow)
    );
    assert_eq!(
        Tuning::new(vec![Pitch(40)], 0)?.pitch_at(Fingering { string: 0, fret: 0 })?,
        Pitch(40)
    );
    assert_eq!(Pitch::parse("Bb3"), Some(Pitch(58)));
    assert_eq!(Pitch(35).to_string(), "B1");
    Ok(())
}

#[test]
fn invalid_notes_events_tempo_meter_and_arrangements_are_rejected() -> TestResult {
    let fixture = open_string_study();
    fixture.validate()?;
    let mut project = fixture.clone();
    let EventKind::Chord(notes) = &mut project.song.tracks[0].events[0].kind else {
        panic!("fixture chord required")
    };
    notes[0].fingering = Some(Fingering { string: 0, fret: 1 });
    assert_eq!(notes[0].pitch, Pitch(35));
    assert!(project.validate().is_err());

    let mut project = fixture.clone();
    project.song.tracks[0].events[0].duration_ticks += 1;
    assert!(project.validate().is_err());

    let mut project = fixture.clone();
    project.song.tracks[0].events[1].voice = 0;
    assert!(project.validate().is_err());

    let mut project = fixture.clone();
    project.song.tempos[1].tick = 0;
    assert!(project.validate().is_err());

    let mut project = fixture.clone();
    project.song.measures[1].meter.denominator = 3;
    assert!(project.validate().is_err());

    let mut project = fixture.clone();
    let mut mappings = project.arrangements[0].fingerings.values_mut();
    if let Some(fingering) = mappings.next() {
        fingering.fret = 99;
    }
    assert!(project.validate().is_err());

    let mut project = fixture;
    project.arrangements[0].track_id = project.song.tracks[1].id;
    assert!(project.validate().is_err());
    Ok(())
}

#[test]
fn youtube_links_normalize_without_accepting_other_hosts() -> TestResult {
    let id = "abcd-EFG_12";
    for url in [
        id,
        "https://www.youtube.com/watch?list=demo&v=abcd-EFG_12&t=1",
        "https://youtu.be/abcd-EFG_12?si=test",
        "youtu.be/abcd-EFG_12?si=test",
        "https://m.youtube.com/watch?v=abcd-EFG_12",
        "https://www.youtube.com/embed/abcd-EFG_12",
        "https://youtube.com/shorts/abcd-EFG_12",
        "https://www.youtube.com/live/abcd-EFG_12",
        "https://www.youtube-nocookie.com/embed/abcd-EFG_12",
    ] {
        assert_eq!(normalize_youtube_id(url)?, id);
    }
    for invalid in [
        "https://youtube.com.example/watch?v=abcd-EFG_12",
        "https://youtube.com@elsewhere.test/watch?v=abcd-EFG_12",
        "https://youtu.be/short",
        "https://youtu.be/abcd-EFG_12/extra",
        "https://youtube.com/watch?v=abcd-EFG_12&v=abcdefghijk",
        "https://youtube.com/playlist?list=abc",
    ] {
        assert!(normalize_youtube_id(invalid).is_err(), "{invalid}");
    }
    Ok(())
}

#[test]
fn marker_time_and_musical_positions_must_strictly_increase() -> TestResult {
    let fixture = open_string_study();
    fixture.validate()?;
    let mut project = fixture.clone();
    project.recordings[0].markers.swap(0, 1);
    assert!(project.validate().is_err());

    let mut project = fixture.clone();
    project.recordings[0].markers[1].timestamp = Milliseconds(80);
    assert!(project.validate().is_err());

    let mut project = fixture.clone();
    project.recordings[0].markers[2].timestamp = Milliseconds(3501);
    assert!(project.validate().is_err());

    let mut project = fixture.clone();
    project.recordings[0].markers[0].position = MusicalPosition::Beat {
        measure: 0,
        beat: 4,
    };
    assert!(project.validate().is_err());

    let mut project = fixture.clone();
    project.recordings[0].markers[1].position = MusicalPosition::Note {
        note_id: Uuid::nil(),
    };
    assert!(project.validate().is_err());

    let mut project = fixture;
    project.assets.clear();
    assert!(project.validate().is_err());
    Ok(())
}

const VALID_MANIFEST: &[u8] = br#"{"format":"fretforge.song","format_version":1,"project_id":"254437b8-01d0-4c1c-a766-25ebaf532be6","application_version":"0.1.0"}"#;

fn write_zip(path: &Path, entries: &[(&str, &[u8])]) -> TestResult {
    let mut archive = ZipWriter::new(File::create(path)?);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, data) in entries {
        archive.start_file(*name, options)?;
        archive.write_all(data)?;
    }
    archive.finish()?;
    Ok(())
}

#[test]
fn reports_missing_corrupt_and_unsupported_project_data() -> TestResult {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("invalid.ffsong");
    assert!(
        matches!(Project::load(&path), Err(ProjectError::Io(error)) if error.kind() == io::ErrorKind::NotFound)
    );
    fs::write(&path, "not a ZIP")?;
    assert!(matches!(Project::load(&path), Err(ProjectError::Zip(_))));
    write_zip(&path, &[("song.json", b"{}")])?;
    assert!(matches!(
        Project::load(&path),
        Err(ProjectError::Missing("manifest.json"))
    ));
    write_zip(&path, &[("manifest.json", VALID_MANIFEST)])?;
    assert!(matches!(
        Project::load(&path),
        Err(ProjectError::Missing("song.json"))
    ));
    write_zip(
        &path,
        &[("manifest.json", VALID_MANIFEST), ("song.json", b"{")],
    )?;
    assert!(matches!(
        Project::load(&path),
        Err(ProjectError::Json {
            entry: "song.json",
            ..
        })
    ));
    write_zip(
        &path,
        &[
            (
                "manifest.json",
                br#"{"format":"fretforge.song","format_version":42}"#,
            ),
            ("new-data.json", b"{}"),
        ],
    )?;
    assert!(matches!(
        Project::load(&path),
        Err(ProjectError::UnsupportedVersion(42))
    ));
    Ok(())
}

#[test]
fn rejects_unsafe_paths_and_duplicate_zip_names() -> TestResult {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("invalid.ffsong");
    for entry in [
        "../escaped.txt",
        "assets/../escaped.txt",
        "assets/a\\b",
        "assets/NUL.wav",
        "/absolute.txt",
        "C:/absolute.txt",
        "assets/audio.wav:extra",
    ] {
        write_zip(
            &path,
            &[("manifest.json", VALID_MANIFEST), (entry, b"sample")],
        )?;
        assert!(
            matches!(Project::load(&path), Err(ProjectError::InvalidArchive(_))),
            "{entry}"
        );
    }

    // The ZIP writer prohibits duplicate names. Change a same-length name in both headers.
    write_zip(
        &path,
        &[
            ("manifest.json", VALID_MANIFEST),
            ("song.json", b"{}"),
            ("next.json", b"{}"),
        ],
    )?;
    let mut zip = fs::read(&path)?;
    let offsets: Vec<_> = zip
        .windows(b"next.json".len())
        .enumerate()
        .filter_map(|(index, bytes)| (bytes == b"next.json").then_some(index))
        .collect();
    assert_eq!(offsets.len(), 2);
    for offset in offsets {
        zip[offset..offset + b"song.json".len()].copy_from_slice(b"song.json");
    }
    fs::write(&path, zip)?;
    assert!(
        matches!(Project::load(&path), Err(ProjectError::InvalidArchive(message)) if message.contains("duplicate"))
    );
    Ok(())
}

#[test]
fn rejects_excessive_compressed_expanded_and_entry_counts() -> TestResult {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("invalid.ffsong");
    File::create(&path)?.set_len(64 * 1024 * 1024 + 1)?;
    assert!(matches!(
        Project::load(&path),
        Err(ProjectError::InvalidArchive(_))
    ));
    let too_large = vec![b' '; 1024 * 1024 + 1];
    write_zip(&path, &[("manifest.json", &too_large)])?;
    assert!(
        matches!(Project::load(&path), Err(ProjectError::InvalidArchive(message)) if message.contains("decompressed"))
    );
    let names: Vec<_> = (0..129)
        .map(|index| format!("assets/{index}.wav"))
        .collect();
    let entries: Vec<_> = names
        .iter()
        .map(|name| (name.as_str(), &b"x"[..]))
        .collect();
    write_zip(&path, &entries)?;
    assert!(
        matches!(Project::load(&path), Err(ProjectError::InvalidArchive(message)) if message.contains("too many"))
    );
    let mut archive = ZipWriter::new(File::create(&path)?);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    archive.start_file("manifest.json", options)?;
    archive.write_all(VALID_MANIFEST)?;
    for index in 0..5 {
        archive.start_file(format!("assets/{index}.wav"), options)?;
        io::copy(
            &mut std::io::Read::take(io::repeat(0), 26 * 1024 * 1024),
            &mut archive,
        )?;
    }
    archive.finish()?;
    assert!(
        matches!(Project::load(&path), Err(ProjectError::InvalidArchive(message)) if message.contains("total decompressed"))
    );
    Ok(())
}
