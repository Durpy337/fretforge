use fretforge::{
    audio::{bank::Preset, sequence::Sequence},
    import::{self, Format, ImportError, WarningKind},
    music::{ChannelMessage, EventKind},
    project::Project,
};

#[path = "fixtures/midi_study.rs"]
mod fixture;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn multitrack_midi_preserves_gates_channel_state_and_native_roundtrip() -> TestResult {
    let input = fixture::quarter_deck();
    assert_eq!(Format::detect(&input)?, Format::Midi);
    let score = import::import(&input, Some("quarter-deck.midi"))?;
    let midi = score.report.midi.as_ref().unwrap();
    assert_eq!(
        (midi.format, midi.ppq, midi.tracks.len(), midi.channel_count),
        (1, 960, 4, 3)
    );
    assert_eq!((midi.duration_ticks, midi.max_error_numerator), (5100, 480));
    assert!(!midi.default_tempo && !midi.default_meter);
    let song = &score.project.song;
    assert_eq!(song.title, "Quarter Deck");
    assert_eq!(song.tracks.len(), 3);
    assert_eq!(song.measures.len(), 2);
    assert_eq!(song.measures[1].meter.beats, 3);
    assert_eq!(song.measures[1].length_ticks, Some(630));
    assert_eq!(song.measures[1].section.as_deref(), Some("Bridge"));
    assert_eq!(
        (song.tempos[1].tick, song.tempos[1].milli_bpm),
        (480, 100_000)
    );
    let guitar = &song.tracks[0];
    let lane = guitar.performance.as_ref().unwrap();
    assert_eq!(lane.source_tracks, [1, 2]);
    assert!(
        lane.events
            .iter()
            .any(|event| event.message == ChannelMessage::Program(27))
    );
    assert_eq!(Preset::for_track(guitar, 0).program, 30);
    assert_eq!(Preset::for_track(&song.tracks[1], 0).program, 33);
    assert_eq!(Preset::for_track(&song.tracks[2], 0).bank, 128);
    assert!(
        guitar
            .events
            .iter()
            .flat_map(|event| match &event.kind {
                EventKind::Chord(notes) => notes.as_slice(),
                EventKind::Rest => &[],
            })
            .all(|note| note.fingering.is_none())
    );
    let original: Vec<_> = midi
        .notes
        .iter()
        .filter(|n| n.key == 30)
        .map(|n| (n.onset, n.gate_end, n.velocity, n.release_velocity))
        .collect();
    assert_eq!(original, [(3, 201, 95, 31), (11, 241, 74, 0)]);
    let sequence = Sequence::new(song)?;
    let low: Vec<_> = sequence.notes.iter().filter(|n| n.key == 30).collect();
    assert_eq!(
        (low[0].on_tick, low[0].gate_tick, low[0].sounding_end_tick),
        (2, 101, 240)
    );
    assert_eq!(
        (low[1].on_tick, low[1].gate_tick, low[1].sounding_end_tick),
        (6, 121, 240)
    );
    assert_eq!(low[0].modulation_at(50.0), (600.0, 1.0));
    assert_eq!(low[0].modulation_at(151.0), (600.0, 95.0 / 127.0));
    let tie = sequence
        .notes
        .iter()
        .find(|n| n.key == 59 && n.on_tick == 1800)
        .unwrap();
    assert_eq!(tie.gate_tick, 2106);
    assert_eq!(sequence.notes.len(), midi.notes.len());
    let warnings = &score.report.warnings;
    assert!(warnings.iter().any(|w| w.kind == WarningKind::Fingering));
    assert!(warnings.iter().any(|w| w.kind == WarningKind::Timing));
    assert!(warnings.iter().any(|w| w.message.contains("FIFO")));
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("deck.ffsong");
    score.project.save_new(&path)?;
    assert_eq!(Project::load(&path)?, score.project);
    Ok(())
}

#[test]
fn format_zero_ppq_variants_preserve_absolute_boundaries_without_defaults_drifting() -> TestResult {
    for ppq in [96, 480, 960, 997] {
        let ppq_u32 = u32::from(ppq);
        let on = ppq_u32 * 110 + 3;
        let off = on + ppq_u32;
        let track = fixture::track(&[(on, &[0x91, 47, 86]), (off, &[47, 0])], off + 11);
        let score = import::import(&fixture::smf(0, ppq, &[track]), Some("evening.mid"))?;
        let midi = score.report.midi.unwrap();
        assert!(midi.default_tempo && midi.default_meter);
        let sequence = Sequence::new(&score.project.song)?;
        assert_eq!(sequence.notes.len(), 1);
        let note = &sequence.notes[0];
        let tick = (u64::from(on) * 480 + u64::from(ppq) / 2) / u64::from(ppq);
        assert_eq!(
            (note.on_tick, note.gate_tick, note.key, note.velocity),
            (tick, tick + 480, 47, 86)
        );
        assert_eq!(note.off - note.on, 0.5);
    }
    Ok(())
}

#[test]
fn malformed_midi_is_rejected_and_bad_gates_are_reported() -> TestResult {
    let events = fixture::track(
        &[
            (0, &[0x80, 60, 0]),
            (1, &[0x90, 61, 79]),
            (4, &[0x90, 63, 72]),
            (13, &[0xb0, 123, 0]),
            (16, &[0x90, 66, 66]),
        ],
        20,
    );
    let valid = fixture::smf(0, 480, &[events]);
    for length in [5, 13, 14, valid.len() - 1] {
        assert!(import::import(&valid[..length], None).is_err());
    }
    for (index, replacement) in [(11, 2), (21, 255), (valid.len() - 1, 1)] {
        let mut corrupt = valid.clone();
        corrupt[index] = replacement;
        assert!(import::import(&corrupt, None).is_err());
    }
    let imported = import::import(&valid, None)?;
    assert_eq!(imported.report.notes, 2);
    assert!(
        imported
            .report
            .warnings
            .iter()
            .any(|w| w.message.contains("Unmatched"))
    );
    assert!(
        imported
            .report
            .warnings
            .iter()
            .any(|w| w.message.contains("Unterminated"))
    );
    let empty = fixture::track(&[], 0);
    for (format, division) in [(2, 480), (0, 0xe728)] {
        let bytes = fixture::smf(format, division, std::slice::from_ref(&empty));
        assert!(matches!(
            import::import(&bytes, None),
            Err(ImportError::UnsupportedMidi(_))
        ));
    }
    assert!(matches!(
        import::import(&fixture::smf(1, 480, &vec![empty; 129]), None),
        Err(ImportError::Limit(_))
    ));
    Ok(())
}

#[test]
fn midi_export_roundtrips_current_score_and_channel_performance() -> TestResult {
    use fretforge::midi_export;

    let mut original = import::import(&fixture::quarter_deck(), None)?.project.song;
    original.title = "Edited Quarter Deck".into();
    original.tracks[0].events[0].kind = match &original.tracks[0].events[0].kind {
        EventKind::Chord(notes) => {
            let mut notes = notes.clone();
            notes[0].velocity = 89;
            EventKind::Chord(notes)
        }
        EventKind::Rest => unreachable!(),
    };
    let first = Sequence::new(&original)?;
    let exported = midi_export::export(&original)?;
    assert_eq!(
        (
            exported.report.ppq,
            exported.report.tracks,
            exported.report.attacks
        ),
        (480, 3, first.notes.len())
    );
    let reloaded = import::import(&exported.bytes, None)?.project.song;
    assert_eq!(reloaded.title, original.title);
    assert_eq!(reloaded.tempos, original.tempos);
    assert_eq!(reloaded.measures, original.measures);
    let second = Sequence::new(&reloaded)?;
    let normalized = |sequence: &Sequence| {
        let mut notes: Vec<_> = sequence
            .notes
            .iter()
            .map(|n| {
                (
                    n.track,
                    n.on_tick,
                    n.gate_tick,
                    n.sounding_end_tick,
                    n.key,
                    n.velocity,
                )
            })
            .collect();
        notes.sort_unstable();
        notes
    };
    assert_eq!(normalized(&first), normalized(&second));
    assert_eq!(
        second
            .notes
            .iter()
            .find(|n| n.key == 30 && n.on_tick == 2)
            .unwrap()
            .velocity,
        89
    );
    for (before, after) in original.tracks.iter().zip(&reloaded.tracks) {
        assert_eq!(before.name, after.name);
        assert_eq!(Preset::for_track(before, 27), Preset::for_track(after, 27));
        assert_eq!(before.mixer, after.mixer);
        assert_eq!(
            before.performance.as_ref().unwrap().events,
            after.performance.as_ref().unwrap().events
        );
    }
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("export.mid");
    exported.save_new(&path)?;
    assert!(exported.save_new(&path).is_err());
    assert_eq!(std::fs::read(path)?, exported.bytes);
    Ok(())
}

#[test]
fn guitar_pro_performance_export_expands_repeats_and_isolates_bends() -> TestResult {
    use fretforge::midi_export;
    #[path = "fixtures/gpx.rs"]
    mod gpx;

    let song = import::import(&gpx::bcfz_literals(&gpx::bcfs(&gpx::study())), None)?
        .project
        .song;
    let original = Sequence::new(&song)?;
    assert!(original.order.occurrences().len() > song.measures.len());
    let exported = midi_export::export(&song)?;
    let reopened = import::import(&exported.bytes, None)?.project.song;
    let result = Sequence::new(&reopened)?;
    assert_eq!(result.notes.len(), original.notes.len());
    let normalized = |sequence: &Sequence| {
        let mut events: Vec<_> = sequence
            .notes
            .iter()
            .map(|n| (n.on_tick, n.gate_tick, n.key, n.velocity))
            .collect();
        events.sort_unstable();
        events
    };
    assert_eq!(normalized(&original), normalized(&result));
    for occurrence in original.order.occurrences() {
        let native = original
            .timeline
            .position(occurrence.written_start as f64)
            .unwrap();
        let exported = result
            .timeline
            .position(occurrence.expanded_start as f64)
            .unwrap();
        assert_eq!(
            (native.meter, native.milli_bpm),
            (exported.meter, exported.milli_bpm)
        );
    }
    let bend = original
        .notes
        .iter()
        .find(|n| n.has_note_modulation() && n.modulation_at(n.on_tick as f64 + 4.0).0.abs() > 2.0)
        .unwrap();
    let matching = result
        .notes
        .iter()
        .find(|n| {
            n.on_tick == bend.on_tick
                && n.key == bend.key
                && !n.has_note_modulation()
                && n.modulation_at(n.on_tick as f64 + 4.0).0.abs() > 2.0
        })
        .unwrap();
    let at = bend.on_tick as f64 + 4.0;
    assert!((matching.modulation_at(at).0 - bend.modulation_at(at).0).abs() < 1.0);
    Ok(())
}

#[test]
fn midi_recorded_pitch_and_pedal_survive_speed_and_audio_blocks() -> TestResult {
    use fretforge::audio::{
        bank::{BankSet, Library},
        synth::{Command, Renderer, TrackMix},
    };
    use std::{sync::Arc, time::Instant};

    let encoded = |bend| {
        fixture::smf(
            0,
            480,
            &[fixture::track(
                &[
                    (0, &[0xc0, 27]),
                    (0, &[0xb0, 101, 0]),
                    (0, &[0xb0, 100, 0]),
                    (0, &[0xb0, 6, 12]),
                    (0, &[0xe0, 0, bend]),
                    (0, &[0xb0, 64, 127]),
                    (0, &[0x90, 30, 100]),
                    (150, &[0x80, 30, 0]),
                    (960, &[0xb0, 64, 0]),
                ],
                1200,
            )],
        )
    };
    let (banks, warning) = BankSet::load(None, Library::Recorded)?;
    assert!(warning.is_empty(), "{warning}");
    let banks = Arc::new(banks);
    let render = |bend, speed, block| -> Result<Vec<f32>, Box<dyn std::error::Error>> {
        let score = import::import(&encoded(bend), None)?.project.song;
        let compiled_at = Instant::now();
        let sequence = Arc::new(Sequence::new(&score)?);
        let setup = compiled_at.elapsed();
        let note = &sequence.notes[0];
        assert_eq!(
            (
                note.on_tick,
                note.gate_tick,
                note.sounding_end_tick,
                note.key,
                note.velocity
            ),
            (0, 150, 960, 30, 100)
        );
        let mixes = [TrackMix {
            preset: Preset::for_track(&score.tracks[0], 27),
            mixer: (&score.tracks[0].mixer).into(),
        }];
        let mut renderer = Renderer::with_banks(sequence, banks.clone(), 48_000, &mixes, 0.65)?;
        renderer.command(Command::Play {
            seconds: 0.0,
            speed,
            revision: 1,
        });
        let started = Instant::now();
        let mut pcm = Vec::new();
        let mut worst = std::time::Duration::ZERO;
        for _ in 0..24_000 / block {
            let callback = Instant::now();
            renderer.render(block, |left, right| pcm.push((left + right) * 0.5));
            worst = worst.max(callback.elapsed());
        }
        println!(
            "MIDI speed {speed}, block {block}: schedule {setup:?}, PCM {:?}, worst block {worst:?}",
            started.elapsed()
        );
        Ok(pcm)
    };
    let power = |pcm: &[f32], hz: f64| {
        let samples = &pcm[5500..22_000];
        let (i, q) = samples
            .iter()
            .enumerate()
            .fold((0.0, 0.0), |(i, q), (n, x)| {
                let phase = std::f64::consts::TAU * n as f64;
                let weight = 0.5 - 0.5 * (phase / samples.len() as f64).cos();
                let (sin, cos) = (phase * hz / 48_000.0).sin_cos();
                (
                    i + weight * cos * f64::from(*x),
                    q + weight * sin * f64::from(*x),
                )
            });
        i.hypot(q)
    };
    for (bend, wanted, unwanted, speed, block) in [
        (64, 46.25, 65.41, 1.0, 120),
        (96, 65.41, 46.25, 1.0, 240),
        (96, 65.41, 46.25, 2.0, 400),
    ] {
        let pcm = render(bend, speed, block)?;
        let fundamental = power(&pcm, wanted);
        let leakage = power(&pcm, unwanted);
        println!("{wanted} Hz magnitude {fundamental:.4}, {unwanted} Hz magnitude {leakage:.4}");
        assert!(fundamental > 0.1 && fundamental > 3.0 * leakage);
    }
    Ok(())
}

#[test]
fn midi_export_refuses_channel_overflow_and_keeps_independent_pitch_state() -> TestResult {
    let project = import::import(&fixture::quarter_deck(), None)?.project;
    let mut song = project.song;
    let source = song.tracks[0].clone();
    while song.tracks.len() < 17 {
        let mut track = source.clone();
        track.id = uuid::Uuid::new_v4();
        track.events.clear();
        song.tracks.push(track);
    }
    let Err(error) = fretforge::midi_export::export(&song) else {
        panic!("expected channel capacity error")
    };
    assert!(error.to_string().contains("15 independent melodic"));
    let sequence = Sequence::new(&song)?;
    let same_time = sequence.notes.iter().find(|n| n.key == 23).unwrap();
    assert_eq!(same_time.modulation_at(50.0), (0.0, 1.0));
    Ok(())
}

#[test]
fn midi_sustain_reconstructs_active_voice_on_seek_and_loop() -> TestResult {
    use fretforge::audio::{
        bank,
        practice::LoopRange,
        synth::{Command, Renderer, TrackMix},
    };
    use std::sync::Arc;
    let low = fixture::track(
        &[
            (0, &[0xc0, 27]),
            (0, &[0xb0, 64, 127]),
            (0, &[0x90, 40, 100]),
            (120, &[0x80, 40, 0]),
            (240, &[0xe0, 0, 96]),
            (720, &[0xb0, 64, 0]),
        ],
        960,
    );
    let song = import::import(&fixture::smf(0, 480, &[low]), None)?
        .project
        .song;
    let sequence = Arc::new(Sequence::new(&song)?);
    assert_eq!(sequence.notes[0].gate_tick, 120);
    assert_eq!(sequence.notes[0].sounding_end_tick, 720);
    assert_eq!(sequence.notes[0].modulation_at(250.0).0, 100.0);
    let mix = TrackMix {
        preset: Preset::for_track(&song.tracks[0], 27),
        mixer: (&song.tracks[0].mixer).into(),
    };
    let mut renderer = Renderer::new(sequence, bank::load(None)?, 48_000, &[mix], 0.6)?;
    renderer.command(Command::Loop(LoopRange::new(0.26, 0.31, 1.0)));
    renderer.command(Command::Play {
        seconds: 0.27,
        speed: 1.0,
        revision: 1,
    });
    let mut peak = 0.0f32;
    renderer.render(11_000, |left, right| {
        peak = peak.max(left.abs()).max(right.abs())
    });
    assert!(peak > 0.0001);
    assert!((0.26..0.31).contains(&renderer.position()));
    assert_eq!(renderer.active(), 1);
    assert_eq!(renderer.steals, 0);
    Ok(())
}

#[test]
fn key_signatures_are_read_from_midi_and_written_back() -> TestResult {
    use fretforge::{midi_export, music::Key};
    let key = |sharps, minor| Key { sharps, minor };
    let mut song = import::import(&fixture::quarter_deck(), None)?.project.song;
    song.measures[0].key = key(-3, true);
    song.measures[1].key = key(2, false);
    let exported = midi_export::export(&song)?;
    let reloaded = import::import(&exported.bytes, None)?.project.song;
    assert_eq!(reloaded.measures, song.measures);
    assert!(!reloaded.description.contains("Key signature"));
    // Going back to C major is a change as well.
    song.measures[1].key = Key::default();
    let exported = midi_export::export(&song)?;
    let reloaded = import::import(&exported.bytes, None)?.project.song;
    assert_eq!(reloaded.measures, song.measures);
    Ok(())
}
