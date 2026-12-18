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
            library: None,
            name: name.into(),
            preset: None,
            tuning: None,
        },
        mixer: Mixer::default(),
        events,
        articulation_spans: Vec::new(),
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
fn trainer_discards_partial_passes_clamps_and_stops_at_target() -> TestResult {
    use fretforge::audio::practice::{LoopRange, Trainer};

    let song = practice_fixture();
    let mut renderer = Renderer::new(
        Arc::new(Sequence::new(&song)?),
        bank::load(None)?,
        8000,
        &[],
        0.8,
    )?;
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
        count_loop: true,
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
