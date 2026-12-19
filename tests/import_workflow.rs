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
    music::InstrumentPreset,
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
