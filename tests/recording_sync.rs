use fretforge::{
    audio::repeats::PlaybackMap,
    music::{Song, Tempo},
    project::{FORMAT_VERSION, Project},
    recording::{
        Marker, Milliseconds, MusicalPosition, Recording,
        mapping::{Coverage, TimingMap},
        sync::{SyncMarker, SyncPosition, SyncScore},
    },
    transport::Timeline,
};
use uuid::Uuid;

#[allow(dead_code)]
#[path = "fixtures/import_repair.rs"]
mod original_grace;

fn split_endings() -> Song {
    let mut song = Song::blank();
    let bar = song.measures[0].clone();
    song.measures = vec![bar; 4];
    song.measures[0].repeat_start = true;
    song.measures[0].length_ticks = Some(480);
    song.measures[1].ending_passes = vec![1];
    song.measures[1].repeat_end = Some(2);
    song.measures[2].ending_passes = vec![2];
    song.measures[2].section = Some("Second ending".into());
    song
}

#[test]
fn authored_and_effective_duration_use_the_terminal_expanded_boundary() {
    use fretforge::{music::Meter, transport::Transport};

    let mut song = split_endings();
    song.tempos.push(Tempo {
        tick: 240,
        milli_bpm: 60_000,
    });
    song.measures[3].meter = Meter {
        beats: 3,
        denominator: 4,
    };
    let transport = Transport::new(&song);
    let order = transport.order();
    assert_eq!(order.expanded_end_tick(), 6240);
    assert_eq!(transport.end_seconds(), 12.5);
    assert_eq!(order.seconds_at_expanded(transport.timeline(), 6240), 12.5);
    assert_eq!(order.duration_at_speed(0.5), 25.0);
    assert_eq!(order.duration_at_speed(1.25), 10.0);
    assert_eq!(order.duration_at_speed(2.0), 6.25);

    let mut long = Song::blank();
    long.tempos[0].milli_bpm = 137_000;
    long.measures = vec![long.measures[0].clone(); 2048];
    let timeline = Timeline::new(&long);
    let many = PlaybackMap::expanded(&long, &timeline).unwrap();
    let expected = 2048.0 * 4.0 * 60.0 / 137.0;
    let error = (many.end() - expected).abs();
    println!("2,048 bars at 137 BPM, duration error {error:e} seconds");
    assert!(error < 1e-10);
}

#[test]
fn quick_correction_restores_a_known_timing_scale_and_survives_reopen() {
    use fretforge::recording::quick::{
        DriftCorrection, OffsetMap, OffsetSource, QuickSync, SyncMode, SyncSettings,
    };

    let mut song = split_endings();
    song.tempos.push(Tempo {
        tick: 240,
        milli_bpm: 60_000,
    });
    let timeline = Timeline::new(&song);
    let order = PlaybackMap::expanded(&song, &timeline).unwrap();
    let score = SyncScore::new(&song, &order);
    let drift = DriftCorrection {
        first: marker(0, 0, 1, 0).position,
        second: score.terminal_position().unwrap(),
        offset_delta_ms: 800,
        score_timing: order.timing(),
    };
    let mut quick = QuickSync {
        offset_ms: -250,
        source: OffsetSource::Aligned,
        drift: Some(drift),
    };
    let first = score.resolve(drift.first).unwrap().expanded_tick;
    let first_ms = order.seconds_at_expanded(&timeline, first) * 1000.0;
    let media_end = order.end() * 1000.0 + 550.0;
    let map = OffsetMap::new(&score, &timeline, quick, Some(Milliseconds(30_000))).unwrap();
    assert!(
        (map.recording_at(&timeline, &order, first as f64).unwrap() - (first_ms - 250.0)).abs()
            < 1e-9
    );
    assert!((map.recording_range().end() - media_end).abs() < 1e-9);
    let after = map.score_at(&timeline, &order, media_end).unwrap();
    assert!((after.expanded_tick - order.expanded_end_tick() as f64).abs() < 1e-8);
    let mut worst = 0.0_f64;
    for tick in (first..=order.expanded_end_tick()).map(|tick| tick as f64) {
        let media = map.recording_at(&timeline, &order, tick).unwrap();
        let back = map
            .score_at(&timeline, &order, media)
            .unwrap()
            .expanded_tick;
        worst = worst.max((back - tick).abs());
    }
    println!("Known 800 ms end drift removed, worst inverse error {worst:e} ticks");
    assert!(worst < 1e-8);
    let shifted = QuickSync {
        offset_ms: 250,
        ..quick
    };
    assert!(
        (shifted.transform(&score, &timeline).unwrap().0
            - quick.transform(&score, &timeline).unwrap().0
            - 500.0)
            .abs()
            < 1e-9
    );
    for invalid in [
        DriftCorrection {
            second: drift.first,
            ..drift
        },
        DriftCorrection {
            offset_delta_ms: -50_000,
            ..drift
        },
    ] {
        quick.drift = Some(invalid);
        assert!(quick.transform(&score, &timeline).is_none());
    }
    quick.drift = Some(drift);
    let mut project = Project::new(song);
    let mut recording = Recording::youtube("Two-point study".into(), "M7lc1UVf-VE").unwrap();
    recording.synchronization = Some(SyncSettings {
        mode: SyncMode::Quick,
        quick,
    });
    project.recordings.push(recording);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("drift.ffsong");
    project.save_new(&path).unwrap();
    let mut reopened = Project::load(&path).unwrap();
    assert_eq!(reopened.recordings[0].sync_settings().quick, quick);
    reopened.song.tempos[0].milli_bpm += 1;
    reopened.validate().unwrap();
    let timeline = Timeline::new(&reopened.song);
    let order = PlaybackMap::expanded(&reopened.song, &timeline).unwrap();
    assert!(
        quick
            .transform(&SyncScore::new(&reopened.song, &order), &timeline)
            .is_none()
    );
}

fn marker(measure: u32, offset_ticks: u32, occurrence: u32, timestamp: u64) -> SyncMarker {
    SyncMarker {
        id: Uuid::new_v4(),
        position: SyncPosition {
            measure,
            offset_ticks,
            occurrence,
        },
        timestamp: Milliseconds(timestamp),
        score_structure: None,
        description: String::new(),
    }
}

#[test]
fn exact_anchor_uses_written_tick_and_playback_occurrence_independently() {
    let song = split_endings();
    song.validate().unwrap();
    let order = PlaybackMap::expanded(&song, &Timeline::new(&song)).unwrap();
    let score = SyncScore::new(&song, &order);
    assert_eq!(
        order
            .occurrences()
            .iter()
            .map(|occ| occ.measure)
            .collect::<Vec<_>>(),
        [0, 1, 0, 2, 3]
    );
    let first = score.resolve(marker(0, 35, 0, 0).position).unwrap();
    let second = score.resolve(marker(0, 35, 1, 3000).position).unwrap();
    assert_eq!(first.written_tick, second.written_tick);
    assert_eq!(first.written_tick, 35);
    assert_eq!(first.expanded_tick, 35);
    assert_eq!(second.expanded_tick, 2435);
    assert_eq!(second.occurrence_index, 2);
    let second_ending = score.resolve(marker(2, 485, 0, 5000).position).unwrap();
    assert_eq!(second_ending.beat, 1);
    assert_eq!(second_ending.occurrence_index, 3);
    for invalid in [marker(0, 480, 0, 0), marker(1, 0, 1, 0), marker(4, 0, 0, 0)] {
        assert!(score.resolve(invalid.position).is_err());
    }
}

#[test]
fn synchronization_uses_the_written_barline_even_when_a_grace_sounds_before_it() {
    use fretforge::{
        engraving::{Notation, grace_link},
        music::EventKind,
    };

    let project = fretforge::import::import(&original_grace::grace_study().unwrap(), None)
        .unwrap()
        .project;
    let song = &project.song;
    let timeline = Timeline::new(song);
    let order = PlaybackMap::expanded(song, &timeline).unwrap();
    let score = SyncScore::new(song, &order);
    let track = &song.tracks[0];
    let notation = Notation::new(track, &timeline);
    let grace = track
        .events
        .iter()
        .find_map(|event| match &event.kind {
            EventKind::Chord(notes) if event.measure == 0 && event.offset_ticks == 1905 => {
                notes.iter().find(|note| grace_link(note).is_some())
            }
            _ => None,
        })
        .unwrap();
    let owner = notation.events[notation.owner(grace.id).unwrap()];
    let anchor = score
        .resolve(marker(owner.measure as u32, owner.offset, 0, 500).position)
        .unwrap();
    assert_eq!(anchor.written_tick, 1920);
    let legacy = Marker {
        position: MusicalPosition::Note { note_id: grace.id },
        timestamp: Milliseconds(500),
    };
    assert_eq!(score.review_position(&legacy).unwrap(), (0, 1905, Some(0)));
}

#[test]
fn edits_and_removals_preserve_identity_and_reject_conflicts_atomically() {
    let song = split_endings();
    let order = PlaybackMap::expanded(&song, &Timeline::new(&song)).unwrap();
    let score = SyncScore::new(&song, &order);
    let mut recording = Recording::youtube("Test".into(), "M7lc1UVf-VE").unwrap();
    recording.duration = Some(Milliseconds(7000));
    let mut second = marker(0, 10, 1, 4000);
    second.score_structure = Some(order.structure());
    let mut first = marker(0, 10, 0, 0);
    first.score_structure = Some(order.structure());
    recording
        .set_sync_marker(&score, second.clone(), None)
        .unwrap();
    recording
        .set_sync_marker(&score, first.clone(), None)
        .unwrap();
    assert_eq!(recording.sync_markers, [first.clone(), second.clone()]);
    second.position.offset_ticks = 12;
    second.timestamp = Milliseconds(4001);
    second.description = "Second pass".into();
    recording
        .set_sync_marker(&score, second.clone(), None)
        .unwrap();
    assert_eq!(recording.sync_markers, [first.clone(), second.clone()]);
    for (invalid, message, duration) in [
        (
            marker(0, 10, 0, 2),
            "select a different score position",
            None,
        ),
        (marker(1, 0, 0, 4001), "strictly increase", None),
        (marker(2, 0, 0, 3000), "strictly increase", None),
        (marker(2, 0, 0, 7001), "recording duration", None),
        (
            marker(2, 0, 0, 6500),
            "current video duration",
            Some(Milliseconds(6000)),
        ),
    ] {
        let error = recording
            .set_sync_marker(&score, invalid, duration)
            .unwrap_err();
        assert!(error.0.contains(message), "{error}");
        assert_eq!(recording.sync_markers, [first.clone(), second.clone()]);
    }
    assert!(recording.remove_sync_marker(first.id));
    assert!(!recording.remove_sync_marker(first.id));
    assert_eq!(recording.sync_markers, [second]);
}

#[test]
fn native_v2_retains_ids_and_inert_legacy_markers_after_reopen() {
    let song = split_endings();
    let order = PlaybackMap::expanded(&song, &Timeline::new(&song)).unwrap();
    let score = SyncScore::new(&song, &order);
    let mut recording = Recording::youtube("Test".into(), "M7lc1UVf-VE").unwrap();
    recording.markers = vec![
        Marker {
            position: MusicalPosition::Measure { measure: 0 },
            timestamp: Milliseconds(250),
        },
        Marker {
            position: MusicalPosition::Beat {
                measure: 2,
                beat: 1,
            },
            timestamp: Milliseconds(7400),
        },
    ];
    assert_eq!(
        score.review_position(&recording.markers[0]).unwrap(),
        (0, 0, None)
    );
    assert_eq!(
        score.review_position(&recording.markers[1]).unwrap(),
        (2, 480, Some(0))
    );
    recording
        .set_sync_marker(&score, marker(0, 0, 1, 4000), None)
        .unwrap();
    recording
        .set_sync_marker(&score, marker(2, 1, 0, 6800), None)
        .unwrap();
    let mut project = Project::new(song);
    project.recordings.push(recording);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("repeat-sync.ffsong");
    project.save_new(&path).unwrap();
    assert_eq!(FORMAT_VERSION, 2);
    assert_eq!(project, Project::load(&path).unwrap());

    let anchors = &mut project.recordings[0].sync_markers;
    anchors[1].id = anchors[0].id;
    assert!(
        project
            .validate()
            .unwrap_err()
            .0
            .contains("duplicate identifier")
    );
    project.recordings[0].sync_markers[1].id = Uuid::new_v4();
    project.recordings[0].sync_markers.swap(0, 1);
    assert!(project.validate().unwrap_err().0.contains("playback order"));
}

#[test]
fn expanded_authored_seconds_map_both_ways_with_tempo_pickup_and_alternate_endings() {
    let mut song = split_endings();
    song.tempos.push(Tempo {
        tick: 240,
        milli_bpm: 60_000,
    });
    let timeline = Timeline::new(&song);
    let order = PlaybackMap::expanded(&song, &timeline).unwrap();
    let score = SyncScore::new(&song, &order);
    let mut recording = Recording::youtube("Offset".into(), "M7lc1UVf-VE").unwrap();
    let mut end = marker(3, 1920, 0, 23_000);
    end.position = score.terminal_position().unwrap();
    for anchor in [
        marker(0, 0, 0, 3000),
        marker(1, 0, 0, 4500),
        marker(0, 0, 1, 12500),
        end,
    ] {
        recording.set_sync_marker(&score, anchor, None).unwrap();
    }
    let map = TimingMap::new(&score, &timeline, &recording).unwrap();
    assert_eq!(map.coverage(), Coverage::Full);
    assert_eq!(map.score_range(), Some(0..=6720));
    assert_eq!(map.recording_range(), Some(3000.0..=23000.0));
    assert_eq!(map.recording_at(&timeline, &order, 120.0), Some(3250.0));
    assert_eq!(map.recording_at(&timeline, &order, 360.0), Some(4000.0));
    assert_eq!(
        map.score_at(&timeline, &order, 4500.0)
            .unwrap()
            .occurrence_index,
        1
    );
    let second = map.score_at(&timeline, &order, 12500.0).unwrap();
    assert_eq!(
        (
            second.occurrence_index,
            second.written_tick,
            second.expanded_tick
        ),
        (2, 0.0, 2400.0)
    );
    assert_eq!(
        map.score_at(&timeline, &order, 23_000.0)
            .unwrap()
            .expanded_tick,
        6720.0
    );
    let mut worst = 0.0_f64;
    for subdivision in 0..=20_160 {
        let tick = f64::from(subdivision) / 3.0;
        let time = map.recording_at(&timeline, &order, tick).unwrap();
        let back = map.score_at(&timeline, &order, time).unwrap().expanded_tick;
        worst = worst.max((tick - back).abs());
    }
    println!("20,161 fractional score samples, max round-trip error {worst:e} ticks");
    assert!(worst < 1e-8, "{worst}");
    for time in [2999.999, 23000.001, f64::NAN, f64::INFINITY] {
        assert_eq!(map.score_at(&timeline, &order, time), None);
    }
    assert_eq!(map.recording_at(&timeline, &order, -0.1), None);
    assert_eq!(map.recording_at(&timeline, &order, 6720.01), None);
}

#[test]
fn partial_coverage_and_stale_anchors_remain_explicit_after_native_reopen() {
    let mut song = split_endings();
    let timeline = Timeline::new(&song);
    let order = PlaybackMap::expanded(&song, &timeline).unwrap();
    let score = SyncScore::new(&song, &order);
    let mut recording = Recording::youtube("Review".into(), "M7lc1UVf-VE").unwrap();
    assert_eq!(
        TimingMap::new(&score, &timeline, &recording)
            .unwrap()
            .coverage(),
        Coverage::None
    );
    recording
        .set_sync_marker(&score, marker(0, 90, 0, 500), None)
        .unwrap();
    let single = TimingMap::new(&score, &timeline, &recording).unwrap();
    assert_eq!(single.coverage(), Coverage::Insufficient);
    assert!(single.recording_range().is_none());
    recording
        .set_sync_marker(&score, marker(2, 960, 0, 4500), None)
        .unwrap();
    let partial = TimingMap::new(&score, &timeline, &recording).unwrap();
    assert_eq!(partial.coverage(), Coverage::Partial);
    assert_eq!(partial.score_range(), Some(90..=3840));
    assert_eq!(partial.recording_range(), Some(500.0..=4500.0));
    assert!(partial.score_at(&timeline, &order, 499.0).is_none());
    assert!(partial.score_at(&timeline, &order, 4501.0).is_none());

    let mut conflict = recording.clone();
    conflict.sync_markers[1].timestamp = Milliseconds(400);
    assert!(TimingMap::new(&score, &timeline, &conflict).is_err());
    song.tempos.push(Tempo {
        tick: 100,
        milli_bpm: 65_000,
    });
    let changed_tempo = Timeline::new(&song);
    let changed_order = PlaybackMap::expanded(&song, &changed_tempo).unwrap();
    assert_eq!(order.structure(), changed_order.structure());
    let remapped = TimingMap::new(
        &SyncScore::new(&song, &changed_order),
        &changed_tempo,
        &recording,
    )
    .unwrap();
    assert_ne!(
        partial.recording_at(&timeline, &order, 300.0),
        remapped.recording_at(&changed_tempo, &changed_order, 300.0),
    );

    song.measures[0].length_ticks = Some(240);
    let changed_timeline = Timeline::new(&song);
    let changed_order = PlaybackMap::expanded(&song, &changed_timeline).unwrap();
    let changed_score = SyncScore::new(&song, &changed_order);
    assert!(
        TimingMap::new(&changed_score, &changed_timeline, &recording)
            .unwrap_err()
            .0
            .contains("structure changed")
    );
    let mut project = Project::new(song.clone());
    project.recordings.push(recording.clone());
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("stale-sync.ffsong");
    project.save_new(&path).unwrap();
    assert_eq!(Project::load(&path).unwrap(), project);
    for anchor in recording.sync_markers.clone() {
        recording
            .set_sync_marker(&changed_score, anchor, None)
            .unwrap();
    }
    assert_eq!(
        TimingMap::new(&changed_score, &changed_timeline, &recording)
            .unwrap()
            .coverage(),
        Coverage::Partial
    );
}

#[test]
fn terminal_anchor_is_tied_to_the_last_expanded_occurrence() {
    let mut song = Song::blank();
    song.measures.push(song.measures[0].clone());
    song.measures[0].repeat_start = true;
    song.measures[1].repeat_end = Some(2);
    let timeline = Timeline::new(&song);
    let order = PlaybackMap::expanded(&song, &timeline).unwrap();
    let score = SyncScore::new(&song, &order);
    assert!(score.resolve(marker(1, 1920, 0, 1000).position).is_err());
    let end = score.terminal_position().unwrap();
    assert_eq!(
        (end.measure, end.occurrence, end.offset_ticks),
        (1, 1, 1920)
    );
    assert_eq!(score.resolve(end).unwrap().expanded_tick, 7680);
}

#[test]
fn imported_tuplet_boundaries_map_on_both_occurrences_without_rounding_to_beats() {
    let source = include_bytes!("fixtures/lantern-circuit.songsterr.json");
    let converted = fretforge::import::songsterr::interpret(source).unwrap();
    let song = &converted.project.song;
    let group = &song.tracks[0].tuplets[0];
    assert_eq!(
        group
            .members
            .iter()
            .map(|member| member.offset)
            .collect::<Vec<_>>(),
        [0, 160, 320]
    );
    let timeline = Timeline::new(song);
    let order = PlaybackMap::expanded(song, &timeline).unwrap();
    let score = SyncScore::new(song, &order);
    let mut recording = Recording::youtube("Lantern Circuit test".into(), "abcdefghijk").unwrap();
    for (pass, start) in [(0, 1000), (1, 7000)] {
        recording
            .set_sync_marker(&score, marker(group.measure, 0, pass, start), None)
            .unwrap();
        recording
            .set_sync_marker(&score, marker(group.measure, 480, pass, start + 750), None)
            .unwrap();
    }
    let map = TimingMap::new(&score, &timeline, &recording).unwrap();
    for (pass, start) in [(0, 1000.0), (1, 7000.0)] {
        let position = score
            .resolve(marker(group.measure, 160, pass, 0).position)
            .unwrap();
        let time = map
            .recording_at(&timeline, &order, position.expanded_tick as f64)
            .unwrap();
        assert!((time - start - 250.0).abs() < 1e-9);
        let inverse = map.score_at(&timeline, &order, start + 500.0).unwrap();
        assert!((inverse.written_tick - 800.0).abs() < 1e-9);
        assert_eq!(inverse.occurrence_index, position.occurrence_index);
    }
}

#[test]
fn quick_sync_maps_signed_offsets_through_tempo_changes_and_clips_media_boundaries() {
    use fretforge::recording::quick::{OffsetMap, QuickSync};

    let mut song = split_endings();
    song.tempos.push(Tempo {
        tick: 240,
        milli_bpm: 60_000,
    });
    let timeline = Timeline::new(&song);
    let order = PlaybackMap::expanded(&song, &timeline).unwrap();
    let score = SyncScore::new(&song, &order);
    let zero = OffsetMap::new(&score, &timeline, QuickSync::default(), None).unwrap();
    assert_eq!(zero.recording_at(&timeline, &order, 0.0), Some(0.0));
    assert_eq!(zero.recording_at(&timeline, &order, 360.0), Some(500.0));
    let repeat = zero.score_at(&timeline, &order, 4750.0).unwrap();
    assert_eq!((repeat.occurrence_index, repeat.written_tick), (2, 0.0));
    let ending = zero.score_at(&timeline, &order, 5500.0).unwrap();
    assert_eq!((ending.occurrence_index, ending.written_tick), (3, 2400.0));
    let positive = OffsetMap::new(
        &score,
        &timeline,
        QuickSync {
            offset_ms: 1250,
            ..QuickSync::default()
        },
        Some(Milliseconds(6000)),
    )
    .unwrap();
    assert_eq!(positive.recording_range(), &(1250.0..=6000.0));
    assert!(positive.score_at(&timeline, &order, 1249.99).is_none());
    assert!(positive.score_at(&timeline, &order, 6000.01).is_none());
    assert_eq!(positive.score_at(&timeline, &order, 6000.0), Some(repeat));

    let negative = OffsetMap::new(
        &score,
        &timeline,
        QuickSync {
            offset_ms: -500,
            ..QuickSync::default()
        },
        Some(Milliseconds(500)),
    )
    .unwrap();
    assert_eq!(negative.recording_range(), &(0.0..=500.0));
    assert!(negative.recording_at(&timeline, &order, 120.0).is_none());
    assert_eq!(negative.recording_at(&timeline, &order, 360.0), Some(0.0));
    assert_eq!(
        negative
            .score_at(&timeline, &order, 0.0)
            .unwrap()
            .written_tick,
        360.0
    );
    assert!(
        OffsetMap::new(
            &score,
            &timeline,
            QuickSync {
                offset_ms: -60_000,
                ..QuickSync::default()
            },
            None
        )
        .is_none()
    );
    assert!(
        OffsetMap::new(
            &score,
            &timeline,
            QuickSync {
                offset_ms: 6000,
                ..QuickSync::default()
            },
            Some(Milliseconds(500))
        )
        .is_none()
    );
}

#[test]
fn native_file_keeps_both_sync_modes_and_reads_prior_recordings_as_advanced() {
    use fretforge::recording::quick::{OffsetSource, QuickSync, SyncMode, SyncSettings};

    let song = split_endings();
    let order = PlaybackMap::expanded(&song, &Timeline::new(&song)).unwrap();
    let score = SyncScore::new(&song, &order);
    let mut recording = Recording::youtube("Default".into(), "M7lc1UVf-VE").unwrap();
    assert_eq!(recording.sync_settings(), SyncSettings::quick_default());
    assert!(!recording.has_sync_work());
    recording.synchronization = None;
    recording
        .set_sync_marker(&score, marker(0, 0, 0, 450), None)
        .unwrap();
    recording
        .set_sync_marker(&score, marker(0, 0, 1, 3450), None)
        .unwrap();
    let advanced = recording.sync_markers.clone();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.ffsong");
    let mut project = Project::new(song);
    project.recordings.push(recording);
    project.save_new(&path).unwrap();
    let mut reopened = Project::load(&path).unwrap();
    assert_eq!(
        reopened.recordings[0].sync_settings().mode,
        SyncMode::Advanced
    );
    assert_eq!(reopened.recordings[0].sync_markers, advanced);
    let quick = QuickSync {
        offset_ms: -3721,
        source: OffsetSource::Aligned,
        ..QuickSync::default()
    };
    reopened.recordings[0].synchronization = Some(SyncSettings {
        mode: SyncMode::Quick,
        quick,
    });
    let quick_path = dir.path().join("quick.ffsong");
    reopened.save_new(&quick_path).unwrap();
    let mut reopened = Project::load(&quick_path).unwrap();
    assert_eq!(reopened.recordings[0].sync_settings().mode, SyncMode::Quick);
    assert_eq!(reopened.recordings[0].sync_settings().quick, quick);
    assert_eq!(reopened.recordings[0].sync_markers, advanced);
    reopened.recordings[0]
        .synchronization
        .as_mut()
        .unwrap()
        .mode = SyncMode::Advanced;
    let advanced_path = dir.path().join("advanced.ffsong");
    reopened.save_new(&advanced_path).unwrap();
    let reopened = Project::load(&advanced_path).unwrap();
    assert_eq!(reopened.recordings[0].sync_settings().quick, quick);
    assert_eq!(reopened.recordings[0].sync_markers, advanced);
}
