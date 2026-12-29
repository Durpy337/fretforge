use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use fretforge::{
    audio::{
        bank::{self, Preset},
        device::{self, Output, Settings},
        repeats::PlaybackMap,
        sequence::Sequence,
        synth::{Command, Mix, Renderer, TrackMix, protect, stereo_gain},
    },
    music::{
        Articulation, BendKind, Event, EventKind, Instrument, Measure, Mixer, Note, Pitch,
        PitchCurve, PitchPoint, Song, Tempo, Track,
    },
    project::Project,
    recording::{
        Milliseconds, Recording,
        quick::{QuickSync, SyncMode, SyncSettings},
        reference::ReferenceMap,
        sync::{SyncMarker, SyncPosition, SyncScore},
    },
    transport::Timeline,
};
use uuid::Uuid;

type TestError = Box<dyn std::error::Error>;
type TestResult = Result<(), TestError>;

fn study() -> Result<Project, TestError> {
    Ok(Project::from_bytes(include_bytes!(
        "../assets/copper-switchyard.ffsong"
    ))?)
}

fn fixture() -> Song {
    let mut song = Song::blank();
    song.measures.push(song.measures[0].clone());
    let track = |name: &str, events| Track {
        id: Uuid::new_v4(),
        name: name.into(),
        instrument: Instrument {
            sound: None,
            library: None,
            name: name.into(),
            preset: None,
            tuning: None,
        },
        mixer: Mixer::default(),
        events,
        articulation_spans: Vec::new(),
        spare: Vec::new(),
        tuplets: Vec::new(),
        performance: None,
    };
    let bend = Articulation::StringBend {
        kind: BendKind::Bend,
        curve: PitchCurve(vec![
            PitchPoint {
                offset_ticks: 0,
                cents: 0,
            },
            PitchPoint {
                offset_ticks: 240,
                cents: 200,
            },
            PitchPoint {
                offset_ticks: 480,
                cents: 0,
            },
        ]),
    };
    let mut first = note(52, vec![bend]);
    let next = note(52, vec![]);
    first.tie_to = Some(next.id);
    song.tracks.push(track(
        "Electric guitar",
        vec![
            event(0, 0, 0, 480, vec![first, note(59, vec![])]),
            event(0, 1, 120, 480, vec![note(64, vec![])]),
            event(0, 0, 480, 480, vec![next]),
            event(
                0,
                0,
                960,
                480,
                vec![note(
                    57,
                    vec![Articulation::TremoloPicking {
                        subdivision_ticks: 120,
                    }],
                )],
            ),
        ],
    ));
    song.tracks.push(track(
        "Drums",
        vec![
            event(0, 0, 0, 240, vec![note(36, vec![]), note(42, vec![])]),
            event(0, 0, 480, 240, vec![note(38, vec![])]),
        ],
    ));
    song.tempos.push(Tempo {
        tick: 480,
        milli_bpm: 60_000,
    });
    song
}

fn event(
    measure: u32,
    voice: u16,
    offset_ticks: u32,
    duration_ticks: u32,
    notes: Vec<Note>,
) -> Event {
    Event {
        measure,
        voice,
        offset_ticks,
        duration_ticks,
        kind: EventKind::Chord(notes),
    }
}
fn note(pitch: i16, articulations: Vec<Articulation>) -> Note {
    Note {
        spelling: None,
        id: Uuid::new_v4(),
        pitch: Pitch(pitch),
        fingering: None,
        velocity: 95,
        tie_to: None,
        articulations,
    }
}
fn mixes(song: &Song) -> Vec<TrackMix> {
    song.tracks
        .iter()
        .map(|track| TrackMix {
            mixer: (&track.mixer).into(),
            preset: Preset::for_track(track, 27),
        })
        .collect()
}
fn render_peak(renderer: &mut Renderer, frames: usize) -> (f32, f32) {
    let mut peak = (0.0_f32, 0.0_f32);
    renderer.render(frames, |l, r| {
        assert!(l.is_finite() && r.is_finite() && l.abs() <= 1.0 && r.abs() <= 1.0);
        peak.0 = peak.0.max(l.abs());
        peak.1 = peak.1.max(r.abs());
    });
    peak
}

fn anchor(measure: u32, offset_ticks: u32, occurrence: u32, timestamp: u64) -> SyncMarker {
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
fn reference_preserves_pitches_and_curves_through_quick_offsets_and_affine_scale() -> TestResult {
    let song = fixture();
    let ordinary = Sequence::new(&song)?;
    let score = SyncScore::new(&song, &ordinary.order);
    let mut recording = Recording::youtube("Reference study".into(), "M7lc1UVf-VE")?;
    for offset_ms in [0, 2000, -200] {
        recording.synchronization = Some(SyncSettings {
            mode: SyncMode::Quick,
            quick: QuickSync {
                offset_ms,
                ..QuickSync::default()
            },
        });
        let mapped = Sequence::reference(&song, &recording, None)?;
        let offset = offset_ms as f64 / 1000.0;
        assert_eq!(*mapped.reference_range().unwrap().start(), offset.max(0.0));
        for note in &mapped.notes {
            let original = ordinary
                .notes
                .iter()
                .find(|n| n.source_note == note.source_note && n.on_tick == note.on_tick)
                .unwrap();
            assert_eq!(
                (note.key, note.velocity, note.sounding_end_tick),
                (original.key, original.velocity, original.sounding_end_tick)
            );
            assert!((note.on - (original.on + offset).max(0.0)).abs() < 1e-12);
            assert!((note.off - original.off - offset).abs() < 1e-12);
        }
    }
    let quick = QuickSync::from_alignment_points(
        &score,
        &ordinary.timeline,
        (anchor(0, 0, 0, 0).position, Milliseconds(200)),
        (
            score.terminal_position().ok_or("Missing score end")?,
            Milliseconds(8200),
        ),
    )
    .unwrap();
    recording.synchronization.as_mut().unwrap().quick = quick;
    let mapped = Sequence::reference(&song, &recording, Some(Milliseconds(1200)))?;
    let (origin, scale) = quick.transform(&score, &ordinary.timeline).unwrap();
    assert_eq!(*mapped.reference_range().unwrap(), 0.2..=1.2);
    for position in [0.2, 0.55, 1.2] {
        let authored = (position - origin / 1000.0) / scale;
        assert!(
            (mapped.expanded_tick_at(position) - ordinary.expanded_tick_at(authored)).abs() < 1e-10
        );
    }
    assert!(mapped.notes.iter().all(|n| n.off <= 1.2));
    Ok(())
}

#[test]
fn reference_uses_repeat_pass_alternate_ending_pickup_and_piecewise_tempo() -> TestResult {
    let mut song = fixture();
    let first = song.measures[0].clone();
    song.measures = vec![first; 4];
    song.measures[0].repeat_start = true;
    song.measures[0].length_ticks = Some(1440);
    song.measures[1].repeat_end = Some(2);
    song.measures[1].ending_passes = vec![1];
    song.measures[2].ending_passes = vec![2];
    // One tied attack crosses the authored tempo change and the first anchor.
    let ordinary = Sequence::new(&song)?;
    let score = SyncScore::new(&song, &ordinary.order);
    let mut recording = Recording::youtube("Reference repeat study".into(), "M7lc1UVf-VE")?;
    recording.synchronization = None;
    recording.sync_markers = vec![
        anchor(0, 240, 0, 1000),
        anchor(0, 0, 1, 7900),
        anchor(2, 0, 0, 10_500),
        anchor(3, 0, 0, 14_400),
    ];
    let map = ReferenceMap::new(&score, &ordinary.timeline, &recording, None)?;
    let mapped = Sequence::reference(&song, &recording, None)?;
    assert_eq!(*map.recording_range(), 1.0..=14.4);
    assert!(map.authored_at(0.999).is_none());
    assert!(map.authored_at(14.401).is_none());
    for (marker, expected_measure) in recording.sync_markers.iter().zip([0, 0, 2, 3]) {
        let position = score.resolve(marker.position)?;
        let authored = ordinary
            .order
            .seconds_at_expanded(&ordinary.timeline, position.expanded_tick);
        let time = marker.timestamp.0 as f64 / 1000.0;
        assert_eq!(map.recording_at(authored), Some(time));
        assert!((mapped.expanded_tick_at(time) - position.expanded_tick as f64).abs() < 1e-9);
        assert_eq!(
            ordinary.order.occurrences()[position.occurrence_index].measure,
            expected_measure
        );
    }
    let first_note = ordinary
        .notes
        .iter()
        .find(|n| n.key == 52 && n.on_tick == 0)
        .unwrap();
    let repeated = mapped
        .notes
        .iter()
        .filter(|n| n.source_note == first_note.source_note)
        .collect::<Vec<_>>();
    assert_eq!(repeated.len(), 2);
    assert_eq!(repeated[0].on, 1.0);
    assert_eq!(repeated[1].on, 7.9);
    assert_eq!(
        repeated[0].modulation_at(240.0),
        first_note.modulation_at(240.0)
    );
    assert!(repeated[0].off < repeated[1].on);
    // More than one speed segment is required, including within the repeated material.
    let middle = 8.9;
    let tick = mapped.expanded_tick_at(middle);
    let seconds = ordinary
        .order
        .seconds_at_fractional_tick(&ordinary.timeline, tick);
    assert!((map.recording_at(seconds).unwrap() - middle).abs() < 1e-11);
    recording.sync_markers[2].timestamp = Milliseconds(2500);
    assert!(Sequence::reference(&song, &recording, None).is_err());
    Ok(())
}

#[test]
fn mapped_synthesis_changes_attacks_at_the_device_sample_boundary() -> TestResult {
    let mut song = fixture();
    song.tracks.truncate(1);
    let mut recording = Recording::youtube("Short audition".into(), "M7lc1UVf-VE")?;
    recording.synchronization.as_mut().unwrap().quick.offset_ms = 500;
    let seq = Arc::new(Sequence::reference(&song, &recording, None)?);
    let bank = bank::load(None)?;
    for rate in [44_100, 48_000] {
        let mut engine = Renderer::new(seq.clone(), bank.clone(), rate, &mixes(&song), 0.3)?;
        for speed in [0.5, 1.0, 1.5, 2.0] {
            // Start from a known media timestamp with no attacks at the audition origin.
            engine.command(Command::Play {
                seconds: 0.25,
                speed,
                revision: 1,
            });
            let due = Sequence::sample_at(0.25 / speed, rate) as usize;
            assert_eq!(render_peak(&mut engine, due), (0.0, 0.0));
            assert_eq!(engine.active(), 0);
            render_peak(&mut engine, 1);
            assert_eq!(engine.active(), 2);
            assert!(render_peak(&mut engine, 2000).0 > 0.002);
            engine.command(Command::Master(0.0));
            render_peak(&mut engine, 3000);
            let muted = render_peak(&mut engine, 128);
            assert!(muted.0 < 1e-6 && muted.1 < 1e-6);
            engine.command(Command::Master(0.3));
            engine.command(Command::Seek {
                seconds: 4.0,
                revision: 2,
            });
            render_peak(&mut engine, 128);
            assert_eq!(engine.active(), 0);
            engine.command(Command::Seek {
                seconds: 0.51,
                revision: 3,
            });
            render_peak(&mut engine, 128);
            assert_eq!(engine.active(), 2);
            engine.command(Command::Pause { revision: 4 });
            assert_eq!(render_peak(&mut engine, 512), (0.0, 0.0));
        }
    }
    let clipped = Arc::new(Sequence::reference(
        &song,
        &recording,
        Some(Milliseconds(650)),
    )?);
    let mut engine = Renderer::new(clipped, bank, 48_000, &mixes(&song), 0.3)?;
    engine.command(Command::Play {
        seconds: 0.5,
        speed: 1.0,
        revision: 5,
    });
    assert!(render_peak(&mut engine, 7200).0 > 0.002);
    assert_eq!(render_peak(&mut engine, 512), (0.0, 0.0));
    assert!((engine.position() - 0.65).abs() < 1e-12);
    Ok(())
}

fn reference_duration_study() -> Result<(Song, Recording), TestError> {
    let mut song = fixture();
    song.tempos.truncate(1);
    song.measures = vec![song.measures[0].clone(); 300];
    for (track, pitches) in song.tracks.iter_mut().zip([[52, 59, 64], [36, 38, 42]]) {
        track.events = (0..300)
            .map(|measure| {
                event(
                    measure,
                    0,
                    241,
                    479,
                    pitches.map(|pitch| note(pitch, vec![])).to_vec(),
                )
            })
            .collect();
    }
    let timeline = Timeline::new(&song);
    let order = PlaybackMap::expanded(&song, &timeline)?;
    let score = SyncScore::new(&song, &order);
    let mut recording = Recording::youtube("Ten-minute reference study".into(), "M7lc1UVf-VE")?;
    recording.synchronization = None;
    recording.sync_markers = vec![
        anchor(0, 0, 0, 2000),
        anchor(100, 0, 0, 206_000),
        anchor(200, 0, 0, 396_000),
        SyncMarker {
            position: score.terminal_position().ok_or("Missing score end")?,
            ..anchor(299, 0, 0, 602_000)
        },
    ];
    Ok((song, recording))
}

#[test]
fn reference_ten_minute_timing_retains_absolute_boundaries_without_drift() -> TestResult {
    let (song, recording) = reference_duration_study()?;
    let sequence = Sequence::reference(&song, &recording, None)?;
    let attacks = sequence
        .events
        .iter()
        .filter(|e| e.attack)
        .collect::<Vec<_>>();
    assert_eq!(attacks.len(), 1800);
    let mut schedule = Vec::new();
    let mut net_drift_us = 0.0_f64;
    for speed in [0.5, 0.75, 1.0, 1.25, 1.5, 2.0] {
        let mut endpoint_errors = [0.0; 2];
        for (measure, group) in attacks.as_chunks::<6>().0.iter().enumerate() {
            let authored = measure as f64 * 2.0 + 241.0 / 960.0;
            let expected = match measure {
                0..100 => 2.0 + authored * 1.02,
                100..200 => 206.0 + (authored - 200.0) * 0.95,
                _ => 396.0 + (authored - 400.0) * 1.03,
            };
            // Each candidate is scheduled from the original cue on the audio sample axis.
            let exact_output = (expected - 2.0) / speed;
            for attack in group {
                assert!((attack.seconds - expected).abs() < 1e-11);
                let sample = Sequence::sample_at((attack.seconds - 2.0) / speed, 48_000);
                let error_us = (sample as f64 / 48_000.0 - exact_output) * 1e6;
                assert!(error_us.abs() <= 1e6 / 96_000.0 + 1e-5);
                schedule.push(error_us.abs());
                if measure == 0 {
                    endpoint_errors[0] = error_us;
                }
                if measure == 299 {
                    endpoint_errors[1] = error_us;
                }
            }
        }
        net_drift_us = net_drift_us.max((endpoint_errors[1] - endpoint_errors[0]).abs());
    }
    schedule.sort_by(f64::total_cmp);
    println!(
        "600 s, 10,800 attacks at six rates, 48 kHz output errors in µs: median {:.3}, p95 {:.3}, max {:.3}, first-to-last error delta ≤{net_drift_us:.3}",
        schedule[schedule.len() / 2],
        schedule[schedule.len() * 95 / 100 - 1],
        schedule.last().unwrap(),
    );
    Ok(())
}

#[test]
#[ignore = "run optimized to compare reference and normal renderer buffer costs"]
fn reference_callback_budget() -> TestResult {
    let (song, recording) = reference_duration_study()?;
    let settings = Settings::default();
    let (banks, _) = bank::BankSet::load(None, settings.preferred_library())?;
    let banks = Arc::new(banks);
    for (label, sequence, start) in [
        ("authored", Sequence::new(&song)?, 0.0),
        (
            "reference",
            Sequence::reference(&song, &recording, None)?,
            2.0,
        ),
    ] {
        let mut engine = Renderer::with_banks(
            Arc::new(sequence),
            banks.clone(),
            48_000,
            &mixes(&song),
            0.3,
        )?;
        engine.command(Command::Play {
            seconds: start,
            speed: 1.25,
            revision: 1,
        });
        let mut blocks = Vec::new();
        let mut peak = 0.0_f32;
        for _ in 0..4500 {
            let now = Instant::now();
            engine.render(256, |l, r| peak = peak.max(l.abs()).max(r.abs()));
            blocks.push(now.elapsed().as_secs_f64() * 1000.0);
        }
        blocks.sort_by(f64::total_cmp);
        println!(
            "{label}: 4500 × 256 frames, 48 kHz, p50 {:.4} ms, p95 {:.4} ms, max {:.4} ms, peak {peak:.3}",
            blocks[2250], blocks[4274], blocks[4499]
        );
        assert!(peak > 0.01);
    }
    Ok(())
}

#[test]
#[ignore = "set FRETFORGE_PRIVATE_REFERENCE to an ignored local copy of the reproduction project"]
fn reference_private_mapping_positions() -> TestResult {
    let path = std::env::var_os("FRETFORGE_PRIVATE_REFERENCE")
        .ok_or("Set FRETFORGE_PRIVATE_REFERENCE to the ignored local project copy.")?;
    let project = Project::load(std::path::Path::new(&path))?;
    let ordinary = Sequence::new(&project.song)?;
    let score = SyncScore::new(&project.song, &ordinary.order);
    let recording = project
        .recordings
        .first()
        .ok_or("The project has no recording.")?;
    let mapped = Sequence::reference(&project.song, recording, None)?;
    let map = ReferenceMap::new(&score, &ordinary.timeline, recording, None)?;
    println!(
        "Active mode {:?}, authored {:.3} s, coverage {:?}",
        recording.sync_settings().mode,
        ordinary.end_seconds(),
        map.recording_range()
    );
    for measure in [1, 21, 22, 117, 121, 255, 258] {
        for &index in ordinary.order.occurrences_for_measure(measure - 1) {
            let occurrence = &ordinary.order.occurrences()[index];
            if let Some(time) = map.recording_at(occurrence.seconds) {
                let tick = mapped.expanded_tick_at(time);
                let expected = ordinary.expanded_tick_at(occurrence.seconds);
                assert!((tick - expected).abs() < 1e-7);
                println!(
                    "m{measure}, playback occurrence {}: authored {:.3} s → media {time:.3} s",
                    index + 1,
                    occurrence.seconds
                );
            } else {
                println!(
                    "m{measure}, playback occurrence {}: outside synchronization coverage",
                    index + 1
                );
            }
        }
    }
    Ok(())
}

#[test]
fn expanded_repeats_restore_written_tempo_and_seek_the_current_pass() -> TestResult {
    let mut song = fixture();
    song.measures[0].repeat_start = true;
    song.measures[1].repeat_end = Some(3);
    song.measures.push(Measure {
        repeat_start: false,
        length_ticks: None,
        ending_passes: Vec::new(),
        navigation: Vec::new(),
        triplet_feel: None,
        repeat_end: None,
        ..song.measures[0].clone()
    });
    let timeline = Timeline::new(&song);
    let order = PlaybackMap::expanded(&song, &timeline)?;
    assert_eq!(
        order
            .occurrences()
            .iter()
            .map(|o| o.measure)
            .collect::<Vec<_>>(),
        [0, 1, 0, 1, 0, 1, 2]
    );
    let second = order.occurrences()[2].seconds;
    let third = order.occurrences()[4].seconds;
    let (index, written, expanded) = order.resolve(&timeline, second + 0.25);
    assert_eq!((index, written, expanded), (2, 240.0, 4080.0));
    assert_eq!(order.seek(&timeline, 120, third + 0.1), third + 0.125);
    let capped = Measure {
        repeat_start: true,
        length_ticks: None,
        ending_passes: Vec::new(),
        navigation: Vec::new(),
        triplet_feel: None,
        repeat_end: Some(255),
        ..Song::blank().measures.remove(0)
    };
    song.measures = vec![capped; 400];
    assert!(PlaybackMap::expanded(&song, &Timeline::new(&song)).is_err());
    Ok(())
}

#[test]
fn nested_repeats_keep_independent_ending_passes_and_bound_invalid_forms() -> TestResult {
    let mut song = Song::blank();
    song.measures.resize(7, song.measures[0].clone());
    song.measures[0].repeat_start = true;
    song.measures[1].repeat_start = true;
    song.measures[2].repeat_end = Some(2);
    song.measures[2].ending_passes = vec![1];
    song.measures[3].ending_passes = vec![2];
    song.measures[4].repeat_end = Some(2);
    song.measures[4].ending_passes = vec![1];
    song.measures[5].ending_passes = vec![2];
    let order = PlaybackMap::expanded(&song, &Timeline::new(&song))?;
    assert_eq!(
        order
            .occurrences()
            .iter()
            .map(|occ| occ.measure)
            .collect::<Vec<_>>(),
        [0, 1, 2, 1, 3, 4, 0, 1, 2, 1, 3, 5, 6]
    );
    song.measures[3].ending_passes = vec![5];
    assert!(PlaybackMap::expanded(&song, &Timeline::new(&song)).is_err());
    Ok(())
}

#[test]
fn pickup_uses_nominal_count_in_and_its_own_playback_length() -> TestResult {
    use fretforge::audio::practice::Options;
    let mut song = Song::blank();
    song.measures.resize(2, song.measures[0].clone());
    song.measures[0].length_ticks = Some(240);
    let seq = Arc::new(Sequence::new(&song)?);
    assert_eq!(seq.order.occurrences()[1].seconds, 0.25);
    let mut renderer = Renderer::new(seq, bank::load(None)?, 8000, &[], 0.85)?;
    renderer.command(Command::Practice(Options {
        metronome: true,
        count_measures: 1,
        ..Options::default()
    }));
    renderer.command(Command::Play {
        seconds: 0.0,
        speed: 1.0,
        revision: 1,
    });
    renderer.command(Command::CountIn);
    let count_peak = render_peak(&mut renderer, 15_999);
    assert!(count_peak.0 > 0.025 && renderer.waiting().0);
    assert_eq!(renderer.position(), 0.0);
    renderer.render(2, |_, _| {});
    assert!(!renderer.waiting().0);
    assert!(render_peak(&mut renderer, 160).0 > 0.025);
    renderer.render(1840, |_, _| {});
    assert!(render_peak(&mut renderer, 160).0 > 0.025);
    Ok(())
}

#[test]
fn schedules_chords_overlapping_voices_drums_ties_and_tremolo_at_tempo_changes() -> TestResult {
    let score = fixture();
    let sequence = Sequence::new(&score)?;
    assert_eq!(
        sequence
            .events
            .iter()
            .take_while(|event| event.seconds == 0.0)
            .count(),
        4
    );
    assert!(
        sequence
            .events
            .windows(2)
            .all(|pair| pair[0].seconds <= pair[1].seconds)
    );
    let tied = sequence
        .notes
        .iter()
        .filter(|note| note.key == 52)
        .collect::<Vec<_>>();
    assert_eq!(tied.len(), 1);
    assert_eq!(tied[0].off, 1.5);
    let tremolo = sequence
        .notes
        .iter()
        .filter(|note| note.key == 57)
        .collect::<Vec<_>>();
    assert_eq!(tremolo.len(), 4);
    assert_eq!(
        tremolo
            .iter()
            .map(|note| Sequence::sample_at(note.on, 48000))
            .collect::<Vec<_>>(),
        [72_000, 84_000, 96_000, 108_000]
    );
    assert!(tremolo[0].off < tremolo[1].on);
    assert!(
        sequence
            .notes
            .iter()
            .any(|note| note.track == 1 && note.key == 36)
    );
    Ok(())
}

#[test]
fn bundled_bank_renders_audio_and_transport_clears_and_rebuilds_voices() -> TestResult {
    let song = fixture();
    let bank = bank::load(None)?;
    assert_eq!(bank.get_presets().len(), 129);
    let mut engine = Renderer::new(
        Arc::new(Sequence::new(&song)?),
        bank,
        48_000,
        &mixes(&song),
        0.65,
    )?;
    assert_eq!(render_peak(&mut engine, 512), (0.0, 0.0));
    engine.command(Command::Play {
        seconds: 0.0,
        speed: 1.0,
        revision: 1,
    });
    let (left, right) = render_peak(&mut engine, 12_000);
    assert!(left > 0.01 && right > 0.01);
    assert!(engine.active() >= 2);
    assert!((engine.position() - 0.25).abs() < 1e-9);
    engine.command(Command::Speed(0.5));
    render_peak(&mut engine, 24_000);
    assert!((engine.position() - 0.5).abs() < 1e-9);
    engine.command(Command::Seek {
        seconds: 1.25,
        revision: 2,
    });
    assert_eq!(engine.active(), 1);
    assert!(render_peak(&mut engine, 512).0 > 0.001);
    engine.command(Command::Pause { revision: 3 });
    assert_eq!(engine.active(), 0);
    assert_eq!(render_peak(&mut engine, 512), (0.0, 0.0));
    engine.command(Command::Play {
        seconds: 1.25,
        speed: 1.0,
        revision: 4,
    });
    assert!(render_peak(&mut engine, 512).0 > 0.001);
    engine.command(Command::Stop { revision: 5 });
    assert_eq!(engine.position(), 0.0);
    assert_eq!(render_peak(&mut engine, 512), (0.0, 0.0));
    engine.command(Command::Play {
        seconds: 0.0,
        speed: 2.0,
        revision: 6,
    });
    assert!(render_peak(&mut engine, 192_000).0 > 0.01);
    assert!(engine.ended);
    assert_eq!(engine.active(), 0);
    assert_eq!(render_peak(&mut engine, 512), (0.0, 0.0));
    Ok(())
}

#[test]
fn let_ring_staccato_and_accents_affect_only_the_performance_plan() -> TestResult {
    let mut song = fixture();
    song.tracks.truncate(1);
    song.tempos.truncate(1);
    song.tracks[0].events = vec![
        event(0, 0, 0, 480, vec![note(52, vec![Articulation::LetRing])]),
        event(
            0,
            0,
            960,
            480,
            vec![note(52, vec![Articulation::Staccato, Articulation::Accent])],
        ),
    ];
    let before = song.clone();
    let sequence = Sequence::new(&song)?;
    assert_eq!(sequence.notes[0].off, sequence.notes[1].on);
    assert_eq!(sequence.notes[1].off - sequence.notes[1].on, 0.25);
    assert!(sequence.notes[1].velocity > sequence.notes[0].velocity);
    assert_eq!(song, before);
    Ok(())
}

#[test]
fn explicitly_selected_soundfont_file_uses_the_same_validation() -> TestResult {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("test.sf2");
    std::fs::write(&path, include_bytes!("../assets/fretforge-compact-gm.sf2"))?;
    assert_eq!(bank::load(Some(&path))?.get_presets().len(), 129);
    std::fs::write(&path, b"corrupt SF2")?;
    assert!(bank::load(Some(&path)).is_err());
    Ok(())
}

#[test]
fn mixer_solo_mute_pan_limiter_and_device_fallback() {
    let mix = Mix {
        gain: 0.5,
        pan: -1.0,
        mute: false,
        solo: false,
    };
    assert_eq!(stereo_gain(mix, false), (0.5, 0.0));
    assert_eq!(stereo_gain(mix, true), (0.0, 0.0));
    assert_eq!(stereo_gain(Mix { solo: true, ..mix }, true), (0.5, 0.0));
    assert_eq!(
        stereo_gain(
            Mix {
                mute: true,
                solo: true,
                ..mix
            },
            true
        ),
        (0.0, 0.0)
    );
    assert!(protect(10.0) <= 1.0);
    assert!(protect(-10.0) >= -1.0);
    assert_eq!(protect(f32::NAN), 0.0);
    assert_eq!(
        device::buffer_request(
            Some(32),
            cpal::SupportedBufferSize::Range { min: 128, max: 512 }
        ),
        cpal::BufferSize::Default
    );
    assert_eq!(
        device::buffer_request(
            Some(256),
            cpal::SupportedBufferSize::Range { min: 128, max: 512 }
        ),
        cpal::BufferSize::Fixed(256)
    );
    let mut stereo = [0i16; 4];
    device::write_frame(&mut stereo, 0.5, -0.5);
    assert_eq!(stereo, [16384, -16384, 0, 0]);
    let mut mono = [0u16; 1];
    device::write_frame(&mut mono, 0.5, -0.5);
    assert_eq!(mono, [32768]);
    assert!(bank::parse(b"RIFF\xff\xff\xff\xffsfbk").is_err());
    let mut corrupt = include_bytes!("../assets/fretforge-compact-gm.sf2").to_vec();
    corrupt.truncate(corrupt.len() - 4);
    assert!(bank::parse(&corrupt).is_err());
}

#[test]
fn long_score_absolute_conversion_has_no_buffer_partition_drift() -> TestResult {
    let mut song = Song::blank();
    song.measures = vec![song.measures[0].clone(); 2048];
    song.tempos = (0..2048)
        .map(|bar| Tempo {
            tick: bar * 1920,
            milli_bpm: if bar % 2 == 0 { 123_456 } else { 174_100 },
        })
        .collect();
    let seq = Sequence::new(&song)?;
    let expected = 1024.0 * (4.0 * 60_000.0 / 123_456.0 + 4.0 * 60_000.0 / 174_100.0);
    assert!((seq.order.end() - expected).abs() < 1e-8);
    assert_eq!(
        Sequence::sample_at(seq.order.end(), 44100),
        Sequence::sample_at(expected, 44100)
    );
    Ok(())
}

#[test]
#[ignore = "explicit output probe, may play sound"]
fn windows_device_probe() -> TestResult {
    let project = study()?;
    let sequence = Arc::new(Sequence::new(&project.song)?);
    let mut output = Output::open(
        sequence,
        bank::load(None)?,
        &mixes(&project.song),
        &Settings::default(),
    )?;
    println!(
        "Backend {} • {} • {:?} • {}",
        output.backend, output.device, output.config, output.format
    );
    assert!(output.send(Command::Play {
        seconds: 0.0,
        speed: 1.0,
        revision: 1
    }));
    let start = Instant::now();
    let mut peak = 0.0_f32;
    while start.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(25));
        peak = peak.max(output.diagnostics().peak);
    }
    let x = output.diagnostics();
    println!(
        "Output PCM peak {peak:.3}; callback frames {}; latency {:?} ms; errors {}",
        x.frames, x.latency_ms, x.errors
    );
    assert!(peak > 0.0 && x.errors == 0);
    Ok(())
}

#[test]
#[ignore = "run in release mode to measure buffer processing"]
fn measure_demo_buffers() -> TestResult {
    let project = study()?;
    let mut engine = Renderer::new(
        Arc::new(Sequence::new(&project.song)?),
        bank::load(None)?,
        48000,
        &mixes(&project.song),
        0.65,
    )?;
    engine.command(Command::Play {
        seconds: 0.0,
        speed: 1.0,
        revision: 1,
    });
    let mut measurements = Vec::with_capacity(3000);
    let mut peak = 0.0f32;
    for _ in 0..3000 {
        let start = Instant::now();
        engine.render(256, |l, r| peak = peak.max(l.abs()).max(r.abs()));
        measurements.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    measurements.sort_by(f64::total_cmp);
    println!(
        "3 tracks, 48 kHz stereo f32, 256 frames (5.333 ms budget), {} buffers: mean {:.3} ms, p95 {:.3} ms, max {:.3} ms, peak {peak:.3}",
        measurements.len(),
        measurements.iter().sum::<f64>() / measurements.len() as f64,
        measurements[2849],
        measurements[2999]
    );
    assert!(peak > 0.0);
    Ok(())
}

fn practice_fixture() -> Song {
    let mut song = Song::blank();
    song.measures[0].repeat_start = true;
    let mut second = song.measures[0].clone();
    second.repeat_start = false;
    second.repeat_end = Some(2);
    second.meter = fretforge::music::Meter {
        beats: 6,
        denominator: 8,
    };
    song.measures.push(second);
    song.tempos.push(Tempo {
        tick: 1920,
        milli_bpm: 90_000,
    });
    song
}

#[test]
fn practice_range_is_exclusive_and_retains_selected_repeat_pass() -> TestResult {
    let song = practice_fixture();
    let timeline = Timeline::new(&song);
    let map = PlaybackMap::expanded(&song, &timeline)?;
    assert!(map.practice_range(&timeline, 480, 480, 0.0).is_none());
    assert!(
        map.practice_range(&timeline, 0, timeline.end() + 1, 0.0)
            .is_none()
    );
    let first = map
        .practice_range(&timeline, 480, 1920, 0.5)
        .ok_or("range missing")?;
    assert_eq!((first.start, first.end), (0.5, 2.0));
    assert!(!first.contains(first.end));
    let second = map
        .practice_range(&timeline, 480, timeline.end(), 4.1)
        .ok_or("range missing")?;
    assert_eq!((second.start, second.end), (4.5, 8.0));
    Ok(())
}

#[test]
fn loops_across_tempo_and_meter_without_cumulative_rounding_drift() -> TestResult {
    use fretforge::audio::practice::{LoopRange, Options, Trainer};

    let song = practice_fixture();
    let sequence = Arc::new(Sequence::new(&song)?);
    let range = LoopRange::new(1.91, 2.13, sequence.order.end()).ok_or("invalid range")?;
    let mut renderer = Renderer::new(sequence, bank::load(None)?, 8000, &[], 0.8)?;
    renderer.command(Command::Practice(Options {
        metronome: true,
        loop_measures: 0,
        ..Options::default()
    }));
    renderer.command(Command::Loop(Some(range)));
    renderer.command(Command::Train(Some(Trainer {
        start_percent: 137,
        target_percent: 137,
        ..Trainer::default()
    })));
    renderer.command(Command::Play {
        seconds: range.start,
        speed: 1.37,
        revision: 1,
    });
    let passes = 1000;
    let frames =
        Sequence::sample_at((range.end - range.start) * f64::from(passes) / 1.37, 8000) + 1;
    let mut remaining = frames as usize;
    while remaining > 0 {
        let len = remaining.min(197);
        renderer.render(len, |_, _| {});
        remaining -= len;
    }
    assert_eq!(renderer.training.ok_or("training missing")?.total, passes);
    assert!(renderer.position() >= range.start && renderer.position() < range.start + 3.0 / 8000.0);
    Ok(())
}

#[test]
fn compound_clicks_follow_tempo_repeat_and_accent_even_with_muted_tracks() -> TestResult {
    use fretforge::audio::practice::Options;

    let mut song = practice_fixture();
    let mut muted_track = fixture().tracks.remove(0);
    muted_track.mixer.muted = true;
    song.tracks.push(muted_track);
    let mut renderer = Renderer::new(
        Arc::new(Sequence::new(&song)?),
        bank::load(None)?,
        16000,
        &mixes(&song),
        0.85,
    )?;
    renderer.command(Command::Practice(Options {
        metronome: true,
        subdivisions: true,
        ..Options::default()
    }));
    renderer.command(Command::Play {
        seconds: 1.9,
        speed: 1.0,
        revision: 1,
    });
    let mut pcm = Vec::new();
    renderer.render(35_600, |l, _| pcm.push(l));
    let audible = |at: f64| {
        let i = Sequence::sample_at(at, 16000) as usize;
        &pcm[i..i + 160]
    };
    let pulse = |at| audible(at).iter().any(|sample| sample.abs() > 0.025);
    assert!(pulse(0.1)); // 6/8 downbeat
    assert!(pulse(0.1 + 1.0 / 3.0)); // subdivision at 90 BPM
    assert!(pulse(1.1)); // second dotted-quarter pulse
    assert!(pulse(2.1)); // repeat jump to 4/4 and 120 BPM
    assert!(!pulse(0.2));
    let crossings = |at| audible(at).windows(2).filter(|p| p[0] * p[1] < 0.0).count();
    assert!(crossings(0.1) > crossings(1.1));
    Ok(())
}

#[test]
fn count_in_holds_cursor_and_can_be_canceled() -> TestResult {
    use fretforge::audio::practice::Options;

    let song = practice_fixture();
    let mut renderer = Renderer::new(
        Arc::new(Sequence::new(&song)?),
        bank::load(None)?,
        8000,
        &[],
        0.85,
    )?;
    renderer.command(Command::Practice(Options {
        count_measures: 2,
        ..Options::default()
    }));
    let play = Command::Play {
        seconds: 2.0,
        speed: 2.0,
        revision: 1,
    };
    renderer.command(play);
    renderer.command(Command::CountIn);
    let mut audible = false;
    renderer.render(15_999, |l, _| audible |= l.abs() > 0.025);
    assert!(audible && renderer.waiting().0);
    assert_eq!(renderer.position(), 2.0);
    renderer.render(2, |_, _| {});
    assert!(!renderer.waiting().0);
    assert!((renderer.position() - 2.00025).abs() < 1e-9);
    for command in [
        Command::Pause { revision: 2 },
        Command::Stop { revision: 2 },
    ] {
        renderer.command(play);
        renderer.command(Command::CountIn);
        renderer.render(120, |_, _| {});
        renderer.command(command);
        assert!(!renderer.waiting().0);
        renderer.render(160, |l, r| assert_eq!((l, r), (0.0, 0.0)));
    }
    Ok(())
}

#[test]
fn seeking_during_synthesis_replaces_the_sample_clock_count_in() -> TestResult {
    use fretforge::audio::practice::Options;

    let mut renderer = Renderer::new(
        Arc::new(Sequence::new(&practice_fixture())?),
        bank::load(None)?,
        8000,
        &[],
        0.8,
    )?;
    renderer.command(Command::Practice(Options {
        count_measures: 1,
        ..Options::default()
    }));
    renderer.command(Command::Play {
        seconds: 0.0,
        speed: 2.0,
        revision: 1,
    });
    renderer.command(Command::SeekWithCountIn {
        seconds: 0.25,
        revision: 2,
    });
    renderer.render(500, |_, _| {});
    assert_eq!(renderer.position(), 0.25);
    renderer.command(Command::SeekWithCountIn {
        seconds: 2.0,
        revision: 3,
    });
    renderer.render(7999, |_, _| {});
    assert_eq!(renderer.position(), 2.0);
    assert!(renderer.waiting().0);
    renderer.render(2, |_, _| {});
    assert!(!renderer.waiting().0 && renderer.position() > 2.0);
    renderer.command(Command::SeekWithCountIn {
        seconds: 3.0,
        revision: 4,
    });
    renderer.command(Command::Pause { revision: 5 });
    assert!(!renderer.waiting().0 && !renderer.playing);
    renderer.command(Command::SeekWithCountIn {
        seconds: 1.0,
        revision: 6,
    });
    renderer.render(16_000, |l, r| assert_eq!((l, r), (0.0, 0.0)));
    assert_eq!(renderer.position(), 1.0);
    Ok(())
}

#[test]
fn a_loop_stops_at_b_and_counts_one_measure_at_a_by_default() -> TestResult {
    use fretforge::audio::practice::{LoopRange, Options};

    let mut renderer = Renderer::new(
        Arc::new(Sequence::new(&Song::blank())?),
        bank::load(None)?,
        8000,
        &[],
        0.85,
    )?;
    renderer.command(Command::Loop(LoopRange::new(0.5, 1.0, 2.0)));
    renderer.command(Command::Play {
        seconds: 0.5,
        speed: 1.0,
        revision: 1,
    });
    renderer.render(4000, |_, _| {});
    assert!(renderer.position() <= 1.0 && !renderer.waiting().0);
    // Four beats at 120 BPM, clicked in Synth, with the playhead already back at A.
    assert!(render_peak(&mut renderer, 160).0 > 0.025);
    assert_eq!(renderer.waiting(), (true, 4));
    assert_eq!(renderer.position(), 0.5);
    renderer.render(15_800, |_, _| {});
    assert_eq!(renderer.waiting(), (true, 1));
    renderer.render(80, |_, _| {});
    assert!(!renderer.waiting().0 && renderer.position() > 0.5);

    let old: Options = serde_json::from_str(r#"{"count_measures":2,"count_loop":true}"#)?;
    assert_eq!(old.normalized().loop_length(), 2);
    let plain: Options = serde_json::from_str(r#"{"count_measures":2}"#)?;
    assert_eq!(plain.normalized().loop_length(), 1);
    let off: Options = serde_json::from_str(r#"{"loop_measures":0}"#)?;
    assert_eq!(off.normalized().loop_length(), 0);
    Ok(())
}

#[test]
fn trainer_discards_partial_passes_clamps_and_stops_at_target() -> TestResult {
    use fretforge::audio::practice::{LoopRange, Options, Trainer};

    let song = practice_fixture();
    let mut renderer = Renderer::new(
        Arc::new(Sequence::new(&song)?),
        bank::load(None)?,
        8000,
        &[],
        0.8,
    )?;
    renderer.command(Command::Practice(Options {
        loop_measures: 0,
        ..Options::default()
    }));
    renderer.command(Command::Loop(LoopRange::new(0.1, 0.2, 8.0)));
    renderer.command(Command::Train(Some(Trainer {
        start_percent: 75,
        target_percent: 90,
        increment: 20,
        repetitions: 1,
        stop_at_target: true,
    })));
    renderer.command(Command::Play {
        seconds: 0.1,
        speed: 0.75,
        revision: 1,
    });
    renderer.command(Command::Seek {
        seconds: 0.18,
        revision: 2,
    });
    renderer.render(220, |_, _| {});
    assert_eq!(renderer.training.ok_or("training missing")?.total, 0);
    renderer.render(1100, |_, _| {});
    let first = renderer.training.ok_or("training missing")?;
    assert_eq!((first.percent, first.stage, first.total), (90, 2, 1));
    renderer.command(Command::Pause { revision: 3 });
    renderer.command(Command::Play {
        seconds: 0.15,
        speed: 0.90,
        revision: 4,
    });
    renderer.render(450, |_, _| {});
    assert_eq!(renderer.training.ok_or("training missing")?.total, 1);
    renderer.render(900, |_, _| {});
    assert!(renderer.training.ok_or("training missing")?.finished);
    assert!(!renderer.playing);
    assert_eq!(renderer.position(), 0.2);
    Ok(())
}

#[test]
#[ignore = "run in release mode to measure practice buffer processing"]
fn measure_practice_buffers() -> TestResult {
    use fretforge::audio::practice::{Options, Trainer};

    let project = study()?;
    let sequence = Arc::new(Sequence::new(&project.song)?);
    let range = sequence
        .order
        .practice_range(&sequence.timeline, 240, 2640, 0.0);
    let (banks, _) = bank::BankSet::load(None, bank::Library::Recorded)?;
    let mut engine = Renderer::with_banks(
        sequence,
        Arc::new(banks),
        48_000,
        &mixes(&project.song),
        0.65,
    )?;
    engine.command(Command::Practice(Options {
        metronome: true,
        subdivisions: true,
        count_measures: 1,
        loop_measures: 1,
        rest_seconds: 0.05,
        ..Options::default()
    }));
    engine.command(Command::Loop(range));
    engine.command(Command::Train(Some(Trainer {
        start_percent: 100,
        target_percent: 150,
        increment: 25,
        repetitions: 1,
        stop_at_target: false,
    })));
    engine.command(Command::Play {
        seconds: range.ok_or("missing range")?.start,
        speed: 1.0,
        revision: 1,
    });
    engine.command(Command::CountIn);
    let mut samples = Vec::with_capacity(3000);
    let mut peak = 0.0_f32;
    for _ in 0..3000 {
        let start = Instant::now();
        engine.render(256, |l, r| peak = peak.max(l.abs()).max(r.abs()));
        samples.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_unstable_by(f64::total_cmp);
    println!(
        "Recorded GM with loop, metronome, count-in and trainer: 3000 buffers of 256 frames, 48 kHz, mean {:.3} ms, p95 {:.3} ms, max {:.3} ms, peak {peak:.3}, {} wraps, {} limited samples",
        samples.iter().sum::<f64>() / 3000.0,
        samples[2849],
        samples[2999],
        engine.training.ok_or("training missing")?.total,
        engine.clipped
    );
    assert!(engine.training.ok_or("training missing")?.total >= 2);
    Ok(())
}

#[test]
#[ignore = "explicit WASAPI practice output probe, may play sound"]
fn windows_practice_device_probe() -> TestResult {
    use fretforge::audio::practice::{Options, Trainer};

    let project = study()?;
    let sequence = Arc::new(Sequence::new(&project.song)?);
    let range = sequence
        .order
        .practice_range(&sequence.timeline, 0, 960, 0.0)
        .ok_or("practice range missing")?;
    let (banks, _) = bank::BankSet::load(None, bank::Library::Recorded)?;
    let mut output = Output::open_with_banks(
        sequence,
        Arc::new(banks),
        &mixes(&project.song),
        &Settings::default(),
    )?;
    for command in [
        Command::Practice(Options {
            metronome: true,
            count_measures: 1,
            rest_seconds: 0.05,
            ..Options::default()
        }),
        Command::Loop(Some(range)),
        Command::Train(Some(Trainer {
            start_percent: 100,
            target_percent: 150,
            increment: 25,
            repetitions: 1,
            stop_at_target: false,
        })),
        Command::Play {
            seconds: range.start,
            speed: 1.0,
            revision: 1,
        },
        Command::CountIn,
    ] {
        assert!(output.send(command));
    }
    let start = Instant::now();
    let mut peak = 0.0_f32;
    let mut count_in = false;
    let mut repetitions = 0;
    let mut at_target = false;
    while start.elapsed() < Duration::from_secs(7) {
        std::thread::sleep(Duration::from_millis(15));
        peak = peak.max(output.diagnostics().peak);
        if let Some(clock) = output
            .clock(Instant::now())
            .filter(|clock| clock.revision == 1)
        {
            count_in |= clock.waiting && clock.countdown > 0 && clock.seconds.abs() < 1e-9;
            repetitions = repetitions.max(clock.training_total);
            at_target |= clock.training[3] == 150;
        }
    }
    assert!(output.send(Command::Stop { revision: 2 }));
    std::thread::sleep(Duration::from_millis(80));
    let diag = output.diagnostics();
    println!(
        "{} · {} · {:?} · {} · {} callback frames · delay {:?} ms · peak {peak:.3} · {repetitions} completed loops · {} errors · {} xruns",
        output.backend,
        output.device,
        output.config,
        output.format,
        diag.frames,
        diag.latency_ms,
        diag.errors,
        diag.xruns
    );
    assert!(count_in && at_target && repetitions >= 2 && peak > 0.0 && diag.errors == 0);
    assert_eq!(diag.voices, 0);
    Ok(())
}
