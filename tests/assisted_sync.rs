//! Original score and recording coordinates for the assisted alignment workflow.
use fretforge::{
    audio::repeats::PlaybackMap,
    music::Song,
    project::Project,
    recording::{
        Milliseconds, Recording,
        assisted::Correction,
        mapping::TimingMap,
        quick::{OffsetMap, OffsetSource, QuickSync, SyncMode},
        sync::{SyncPosition, SyncScore},
    },
    transport::Timeline,
};

fn study() -> Song {
    let mut song = Song::blank();
    song.measures = vec![song.measures[0].clone(); 6];
    song
}

fn bar(measure: u32) -> SyncPosition {
    SyncPosition {
        measure,
        ..SyncPosition::default()
    }
}

#[test]
fn confirmed_points_progress_from_offset_to_drift_to_advanced_and_reopen() {
    let song = study();
    let timeline = Timeline::new(&song);
    let order = PlaybackMap::expanded(&song, &timeline).unwrap();
    let score = SyncScore::new(&song, &order);
    let mut recording = Recording::youtube("Original study".into(), "M7lc1UVf-VE").unwrap();
    let plan = |recording: &Recording, measure, ms| {
        Correction::plan(
            &score,
            &timeline,
            recording,
            bar(measure),
            Milliseconds(ms),
            Some(Milliseconds(15_000)),
        )
        .unwrap()
    };

    let first = plan(&recording, 1, 2250);
    assert_eq!(first.shift_ms, Some(250.0));
    assert!(recording.sync_markers.is_empty());
    assert!(first.apply(&mut recording, false));
    let first_marker = recording.sync_markers[0].clone();
    let quick = recording.sync_settings().quick;
    assert_eq!(
        (quick.offset_ms, quick.source, quick.drift),
        (250, OffsetSource::Aligned, None)
    );

    let second = plan(&recording, 3, 7000);
    assert!(second.apply(&mut recording, false));
    assert_eq!(first_marker, recording.sync_markers[0]);
    let drift = recording.sync_settings().quick;
    let map = OffsetMap::new(&score, &timeline, drift, None).unwrap();
    assert_eq!(drift.transform(&score, &timeline), Some((-125.0, 1.1875)));
    for (measure, ms) in [(1, 2250.0), (3, 7000.0)] {
        assert_eq!(
            map.recording_at(&timeline, &order, timeline.starts()[measure] as f64),
            Some(ms)
        );
    }

    let saved = recording.sync_markers.clone();
    let third = plan(&recording, 5, 10_500);
    assert!(third.apply(&mut recording, false));
    assert_eq!(recording.sync_settings().mode, SyncMode::Advanced);
    assert_eq!(recording.sync_settings().quick, drift);
    assert_eq!(&saved, &recording.sync_markers[..2]);
    let map = TimingMap::new(&score, &timeline, &recording).unwrap();
    assert_eq!(map.recording_range(), Some(2250.0..=10_500.0));
    assert_eq!(
        map.recording_at(&timeline, &order, timeline.starts()[2] as f64),
        Some(4625.0)
    );
    assert_eq!(
        map.recording_at(&timeline, &order, timeline.starts()[4] as f64),
        Some(8750.0)
    );
    assert!(map.score_at(&timeline, &order, 2000.0).is_none());

    let mut project = Project::new(song);
    project.recordings.push(recording.clone());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assisted.ffsong");
    project.save_new(&path).unwrap();
    assert_eq!(Project::load(&path).unwrap().recordings, [recording]);
}

#[test]
fn replacement_and_undo_keep_other_markers_and_reject_conflicts() {
    let mut song = study();
    song.measures[1].repeat_start = true;
    song.measures[2].repeat_end = Some(2);
    let timeline = Timeline::new(&song);
    let order = PlaybackMap::expanded(&song, &timeline).unwrap();
    let score = SyncScore::new(&song, &order);
    let mut recording = Recording::youtube("Original study".into(), "M7lc1UVf-VE").unwrap();
    let fix = |r: &Recording, p, ms| {
        Correction::plan(
            &score,
            &timeline,
            r,
            p,
            Milliseconds(ms),
            Some(Milliseconds(20_000)),
        )
    };
    let second_pass = SyncPosition {
        occurrence: 1,
        ..bar(1)
    };
    for (pos, time) in [(bar(1), 2100), (second_pass, 6200), (bar(5), 15_000)] {
        assert!(
            fix(&recording, pos, time)
                .unwrap()
                .apply(&mut recording, false)
        );
    }
    let original = recording.clone();
    assert!(fix(&recording, second_pass, 2000).is_err());
    assert!(fix(&recording, second_pass, 2100).is_err());
    assert!(fix(&recording, bar(5), 21_000).is_err());
    assert!(
        fix(
            &recording,
            SyncPosition {
                occurrence: 2,
                ..bar(1)
            },
            9000
        )
        .is_err()
    );
    assert_eq!(recording, original);
    let replacement = fix(&recording, second_pass, 6600).unwrap();
    assert_eq!(replacement.replaced, Some(Milliseconds(6200)));
    assert!(replacement.apply(&mut recording, false));
    assert_eq!(recording.sync_markers[0], original.sync_markers[0]);
    assert_eq!(recording.sync_markers[2], original.sync_markers[2]);
    assert_eq!(recording.sync_markers[1].id, original.sync_markers[1].id);
    assert_eq!(recording.sync_markers[1].timestamp, Milliseconds(6600));
    assert!(replacement.undo(&mut recording));
    assert_eq!(recording, original);

    let extension = fix(&recording, bar(0), 500).unwrap();
    assert_eq!(extension.shift_ms, None);
    assert_eq!(extension.mapped, None);
    let mut extended = original.clone();
    assert!(extension.apply(&mut extended, false));
    assert_eq!(&extended.sync_markers[1..], &original.sync_markers);
    assert_eq!(extended.sync_markers[0].timestamp, Milliseconds(500));

    recording.synchronization.as_mut().unwrap().quick.offset_ms += 1;
    assert!(!replacement.apply(&mut recording, false));
    assert!(!replacement.undo(&mut recording));
}

#[test]
fn legacy_quick_calibration_is_preserved_or_explicitly_replaced() {
    let song = study();
    let timeline = Timeline::new(&song);
    let order = PlaybackMap::expanded(&song, &timeline).unwrap();
    let score = SyncScore::new(&song, &order);
    let mut recording = Recording::youtube("Original study".into(), "M7lc1UVf-VE").unwrap();
    let fix = |r: &Recording| {
        Correction::plan(&score, &timeline, r, bar(4), Milliseconds(8500), None).unwrap()
    };
    recording.synchronization.as_mut().unwrap().quick = QuickSync {
        offset_ms: 500,
        source: OffsetSource::Aligned,
        drift: None,
    };
    assert!(!fix(&recording).replaces_unlocated_offset);
    let plan = Correction::plan(
        &score,
        &timeline,
        &recording,
        bar(4),
        Milliseconds(8600),
        None,
    )
    .unwrap();
    assert!(plan.replaces_unlocated_offset);
    assert!(!plan.apply(&mut recording, false));
    assert!(plan.apply(&mut recording, true));
    assert!(plan.undo(&mut recording));

    let quick = QuickSync::from_alignment_points(
        &score,
        &timeline,
        (bar(0), Milliseconds(500)),
        (bar(2), Milliseconds(4500)),
    )
    .unwrap();
    recording.synchronization.as_mut().unwrap().quick = quick;
    let plan = fix(&recording);
    assert!(plan.apply(&mut recording, false));
    assert_eq!(recording.sync_settings().mode, SyncMode::Advanced);
    assert_eq!(recording.sync_settings().quick, quick);
    assert_eq!(
        recording
            .sync_markers
            .iter()
            .map(|m| (m.position, m.timestamp.0))
            .collect::<Vec<_>>(),
        [(bar(0), 500), (bar(2), 4500), (bar(4), 8500)]
    );
}
