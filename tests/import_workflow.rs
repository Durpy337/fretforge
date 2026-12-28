use std::{
    collections::BTreeSet,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use fretforge::{
    arrangement::Target,
    import::{
        Format, WarningKind,
        sources::{Availability, Input, Provenance, SOURCES, SourceId},
        workflow::{Candidate, Selection, Worker},
    },
    music::{EventKind, InstrumentPreset, Pitch},
};

#[path = "fixtures/gpx.rs"]
mod gpx;
#[path = "fixtures/import_repair.rs"]
mod legacy;
#[path = "fixtures/midi_study.rs"]
mod midi;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn from_bytes(data: &[u8], name: &str) -> Result<Candidate, fretforge::import::ImportError> {
    Candidate::from_score_bytes(
        data,
        Provenance {
            source: SourceId::LocalMusic,
            filename: Some(name.into()),
            origin: None,
        },
    )
}

#[test]
fn registry_separates_available_files_native_open_and_planned_providers() {
    let keys: BTreeSet<_> = SOURCES.iter().map(|source| source.key).collect();
    assert_eq!(keys.len(), 9);
    assert_eq!(
        SOURCES
            .iter()
            .filter(|s| s.availability == Availability::Available)
            .count(),
        4
    );
    assert_eq!(SourceId::default().capability().input, Input::File);
    assert_eq!(
        SourceId::NativeProject.capability().availability,
        Availability::OpenProject
    );
    assert!(SourceId::NativeProject.capability().native_project);
    assert!(
        SOURCES
            .iter()
            .filter(|s| s.requires_network
                && !matches!(s.id, SourceId::DirectMusicUrl | SourceId::GuitarProTabs))
            .all(|s| s.availability == Availability::Planned)
    );
    assert_eq!(
        SourceId::DirectMusicUrl.capability().availability,
        Availability::Available
    );
    let songsterr = SourceId::Songsterr.capability();
    assert_eq!(songsterr.input, Input::FileAndUrl);
    assert_eq!(songsterr.availability, Availability::Available);
    assert_eq!(songsterr.formats, &[Format::SongsterrJson]);
    assert!(!songsterr.requires_network);
    for ext in ["gp3", "gp4", "gp5", "gpx", "gp", "mid", "midi"] {
        assert!(
            SourceId::LocalMusic
                .capability()
                .formats
                .contains(&Format::from_extension(ext).unwrap())
        );
    }
}

#[test]
fn local_candidate_uses_content_and_reports_legacy_version() -> TestResult {
    let folder = tempfile::tempdir()?;
    let filename = folder.path().join("score.gp5");
    std::fs::write(&filename, legacy::repair_study(3))?;
    let candidate = Candidate::from_local(&filename)?;
    assert_eq!(candidate.report().format, Format::Gp3);
    assert_eq!(
        from_bytes(&legacy::grace_study()?, "grace.gp5")?
            .report()
            .format,
        Format::Gp5
    );
    assert_eq!(candidate.report().version.as_deref(), Some("3.00"));
    assert_eq!(candidate.provenance.filename.as_deref(), Some("score.gp5"));
    assert_eq!(candidate.project().song.attribution.source, "score.gp5");
    assert!(
        candidate
            .report()
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::Extension)
    );
    assert!(candidate.compatibility_text().contains("Version: 3.00"));
    std::fs::write(&filename, b"MThd")?;
    assert!(Candidate::from_local(&filename).is_err());
    assert_eq!(candidate.report().format, Format::Gp3);
    Ok(())
}

#[test]
fn midi_track_filtering_retains_conductor_and_shared_channel_data() -> TestResult {
    let candidate = from_bytes(&midi::quarter_deck(), "quarter-deck.mid")?;
    assert_eq!(candidate.report().format, Format::Midi);
    assert_eq!(candidate.preview.initial_meter.beats, 4);
    assert_eq!(candidate.preview.initial_tempo, 120_000);
    assert!(candidate.preview.seconds > 0.0);
    let text = candidate.compatibility_text();
    assert!(text.contains("960 PPQ") && text.contains("4 physical tracks"));
    let original = &candidate.project().song;
    let melodic = candidate
        .preview
        .tracks
        .iter()
        .find(|track| track.can_arrange)
        .unwrap();
    let source = original
        .tracks
        .iter()
        .find(|track| track.id == melodic.id)
        .unwrap();
    let selected = candidate.finish(Selection {
        tracks: BTreeSet::from([melodic.id]),
        guitar: None,
    })?;
    assert_eq!(selected.initial_track, melodic.id);
    assert_eq!(selected.project.song.measures, original.measures);
    assert_eq!(selected.project.song.tempos, original.tempos);
    assert_eq!(
        selected.project.song.tracks.as_slice(),
        std::slice::from_ref(source)
    );
    assert!(source.performance.as_ref().unwrap().source_tracks.len() > 1);
    selected.project.validate()?;
    assert!(
        candidate
            .finish(Selection {
                tracks: BTreeSet::new(),
                guitar: None
            })
            .is_err()
    );
    assert!(
        candidate
            .finish(Selection {
                tracks: BTreeSet::from([uuid::Uuid::new_v4()]),
                guitar: None
            })
            .is_err()
    );
    assert!(candidate.project().song.tracks.len() > 1);
    Ok(())
}

#[test]
fn selected_guitar_pro_tracks_keep_valid_techniques_and_shared_score() -> TestResult {
    let candidate = from_bytes(&gpx::bcfz_literals(&gpx::bcfs(&gpx::study())), "harbor.gpx")?;
    let original = &candidate.project().song;
    let track = original.tracks.iter().find(|track| track.events.iter().any(|event| {
        matches!(&event.kind, fretforge::music::EventKind::Chord(notes) if notes.iter().any(|note| note.tie_to.is_some() || !note.articulations.is_empty()))
    })).unwrap();
    let selected = candidate.finish(Selection {
        tracks: BTreeSet::from([track.id]),
        guitar: None,
    })?;
    assert_eq!(
        selected.project.song.tracks.as_slice(),
        std::slice::from_ref(track)
    );
    assert_eq!(selected.project.song.measures, original.measures);
    assert_eq!(selected.project.song.tempos, original.tempos);
    selected.project.validate()?;
    Ok(())
}

#[test]
fn optional_midi_arrangement_reuses_solver_and_rejects_percussion() -> TestResult {
    let candidate = from_bytes(&midi::quarter_deck(), "quarter-deck.mid")?;
    let target = || Target {
        title: "B standard".into(),
        tuning: InstrumentPreset::Guitar7.tuning(false),
        capo: 0,
        profile: InstrumentPreset::Guitar7,
        preferred_span: 4,
    };
    let selected = candidate
        .preview
        .tracks
        .iter()
        .find(|track| track.can_arrange)
        .unwrap()
        .id;
    let completed = candidate.finish(Selection {
        tracks: candidate.all_tracks(),
        guitar: Some((selected, target())),
    })?;
    assert_eq!(completed.project.song, candidate.project().song);
    assert_eq!(completed.initial_track, selected);
    let (id, report) = completed.guitar.unwrap();
    assert!(report.assigned > 0 && report.unresolved > 0);
    assert_eq!(completed.project.arrangements[0].id, id);
    completed.project.validate()?;
    let percussion = candidate
        .preview
        .tracks
        .iter()
        .find(|track| track.percussion)
        .unwrap()
        .id;
    assert!(
        candidate
            .finish(Selection {
                tracks: candidate.all_tracks(),
                guitar: Some((percussion, target()))
            })
            .is_err()
    );
    Ok(())
}

#[test]
fn cancelled_job_drains_before_a_fresh_job_and_never_publishes() -> TestResult {
    let mut worker = Worker::default();
    let (release, wait) = mpsc::channel();
    worker.start(move || {
        wait.recv().unwrap();
        1
    })?;
    worker.cancel();
    assert!(worker.start(|| 2).is_err());
    release.send(())?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while worker.busy() {
        assert!(worker.poll().is_none());
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    worker.start(|| 3)?;
    loop {
        if let Some(result) = worker.poll() {
            assert_eq!(result?, 3);
            break;
        }
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    Ok(())
}

/// One note for each entry: start, length and key, in sixteenths. Notes run `late` ticks over.
fn midi_file(channel: u8, program: u8, late: u32, notes: &[(u32, u32, u8)]) -> Vec<u8> {
    let mut events = Vec::new();
    for &(start, length, key) in notes {
        events.push((start * 24, vec![0x90 | channel, key, 100]));
        events.push(((start + length) * 24 + late, vec![0x80 | channel, key, 0]));
    }
    events.sort_by_key(|(tick, bytes)| (*tick, bytes[0] & 0xF0));
    let mut track = vec![0, 0xC0 | channel, program];
    let mut now = 0;
    for (tick, bytes) in events {
        let delta = tick - now;
        now = tick;
        if delta > 127 {
            track.push(0x80 | (delta >> 7) as u8);
        }
        track.push((delta & 127) as u8);
        track.extend(bytes);
    }
    track.extend([0, 0xFF, 0x2F, 0]);
    let mut file = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk".to_vec();
    file.extend((track.len() as u32).to_be_bytes());
    file.extend(track);
    file
}

/// The number of strings, the lowest one, and the pitches that were left without a fret.
fn placed(data: &[u8]) -> Result<(usize, Pitch, usize), Box<dyn std::error::Error>> {
    let candidate = from_bytes(data, "riff.mid")?;
    let done = candidate.finish(Selection {
        tracks: candidate.all_tracks(),
        guitar: None,
    })?;
    done.project.validate()?;
    let track = &done.project.song.tracks[0];
    let tuning = track.instrument.tuning.as_ref().ok_or("tuning")?;
    let mut open = 0;
    for event in &track.events {
        if let EventKind::Chord(notes) = &event.kind {
            for note in notes {
                match note.fingering {
                    Some(at) => assert_eq!(tuning.pitch_at(at)?, note.pitch),
                    None => open += 1,
                }
            }
        }
    }
    let strings = tuning.open_strings();
    Ok((strings.len(), *strings.iter().min().ok_or("strings")?, open))
}

#[test]
fn midi_guitar_and_bass_parts_arrive_with_frets() -> TestResult {
    // A slow line, a faster one, and power chords.
    let mut riff = vec![(0, 12, 53), (12, 4, 56), (16, 12, 55), (28, 4, 58)];
    for (index, key) in [65, 63, 61, 70, 68, 67, 72].into_iter().enumerate() {
        riff.push((32 + index as u32 * 2, 2, key));
    }
    for (index, root) in [53, 53, 45, 45, 53, 45, 45, 53, 54].into_iter().enumerate() {
        let fifth = if root == 45 { 5 } else { 7 };
        let top = if root == 45 { 10 } else { 12 };
        for key in [root, root + fifth, root + top] {
            riff.push((48 + index as u32 * 2, 2, key));
        }
    }
    let lower = |by: u8| -> Vec<_> {
        let fifths = |key| match key {
            50 => 52,
            55 => 57,
            _ => key,
        };
        let moved = riff.iter().map(|&(a, b, key)| (a, b, fifths(key) - by));
        moved.collect()
    };
    for late in [0, 3] {
        assert_eq!(
            placed(&midi_file(0, 27, late, &riff))?,
            (6, Pitch(40), 0),
            "{late}"
        );
        // The lowest A becomes D, C and B.
        assert_eq!(
            placed(&midi_file(0, 30, late, &lower(7)))?,
            (6, Pitch(38), 0)
        );
        assert_eq!(
            placed(&midi_file(0, 30, late, &lower(9)))?,
            (6, Pitch(36), 0)
        );
        assert_eq!(
            placed(&midi_file(0, 30, late, &lower(10)))?,
            (6, Pitch(35), 0)
        );
        assert_eq!(placed(&midi_file(0, 30, late, &lower(12)))?.0, 7);
    }
    // Stacked fourths on a low D need D standard, since drop D has two of them on one string.
    let fourths = [(0, 4, 38), (0, 4, 43), (0, 4, 48), (4, 4, 40)];
    let data = midi_file(0, 27, 0, &fourths);
    let candidate = from_bytes(&data, "fourths.mid")?;
    let tuning = candidate.project().song.tracks[0]
        .instrument
        .tuning
        .as_ref();
    assert_eq!(tuning.ok_or("tuning")?.open_strings()[1], Pitch(43));
    assert_eq!(placed(&data)?.2, 0);
    let bass = [(0, 4, 28), (4, 4, 31), (8, 4, 33), (12, 4, 40)];
    assert_eq!(placed(&midi_file(1, 33, 0, &bass))?, (4, Pitch(28), 0));
    let low = [(0, 4, 23), (4, 4, 31), (8, 4, 33), (12, 4, 40)];
    assert_eq!(placed(&midi_file(1, 33, 0, &low))?, (5, Pitch(23), 0));
    Ok(())
}

#[test]
fn a_held_pedal_does_not_take_the_frets_away() -> TestResult {
    let line: Vec<_> = (0..64)
        .map(|index: u32| {
            (
                index * 2,
                2,
                [52, 55, 57, 59, 62, 64, 62, 59][index as usize % 8],
            )
        })
        .collect();
    let mut data = midi_file(0, 27, 0, &line);
    assert_eq!(placed(&data)?, (6, Pitch(40), 0));
    // Press the pedal before the first note and never let go.
    let length = u32::from_be_bytes(data[18..22].try_into()?) + 4;
    data.splice(18..22, length.to_be_bytes());
    data.splice(25..25, [0, 0xB0, 64, 127]);
    assert_eq!(placed(&data)?, (6, Pitch(40), 0));
    Ok(())
}

#[test]
fn every_melodic_midi_part_gets_frets_and_keeps_its_sound() -> TestResult {
    // A piano, a marimba and a tuba, with the lowest string each one gets.
    for (program, keys, lowest) in [
        (0, [48, 52, 55, 60], 40),
        (12, [57, 69, 86, 88], 40),
        (58, [28, 31, 33, 40], 28),
    ] {
        let notes: Vec<_> = (0..4).map(|at| (at * 4, 4, keys[at as usize])).collect();
        let data = midi_file(3, program, 0, &notes);
        assert_eq!(placed(&data)?.1, Pitch(lowest), "{program}");
        assert_eq!(placed(&data)?.2, 0, "{program}");
        let candidate = from_bytes(&data, "part.mid")?;
        let track = &candidate.project().song.tracks[0];
        let preset = format!("gm:0:{program}");
        assert_eq!(track.instrument.preset.as_deref(), Some(preset.as_str()));
        assert!(candidate.preview.tracks[0].can_arrange);
    }
    let drums = midi_file(9, 0, 0, &[(0, 4, 40), (4, 4, 43)]);
    let candidate = from_bytes(&drums, "drums.mid")?;
    assert!(
        candidate.project().song.tracks[0]
            .instrument
            .tuning
            .is_none()
    );
    assert!(!candidate.preview.tracks[0].can_arrange);
    Ok(())
}
