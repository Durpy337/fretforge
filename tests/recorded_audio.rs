use std::{path::Path, sync::Arc, time::Instant};

use fretforge::{
    audio::{
        bank::{self, BankSet, Library, Preset},
        preview,
        sequence::Sequence,
        synth::{Command, Renderer, TrackMix},
    },
    music::{EventKind, Pitch, Song},
    project::Project,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[path = "fixtures/grace_audio.rs"]
mod grace_audio;

use grace_audio::{GRACE_NOTE, GRACE_TICK, Ornament, PRINCIPAL, PRINCIPAL_TICK, phrase, pitch_fit};

fn sound(program: u8) -> Preset {
    Preset { bank: 0, program }
}
fn recorded() -> Result<Arc<BankSet>, String> {
    let (banks, warning) = BankSet::load(None, Library::Recorded)?;
    if !warning.is_empty() {
        return Err(warning);
    }
    Ok(Arc::new(banks))
}
fn tracks(song: &Song) -> Vec<TrackMix> {
    song.tracks
        .iter()
        .map(|track| TrackMix {
            mixer: (&track.mixer).into(),
            preset: Preset::for_track(track, 27),
        })
        .collect()
}
fn render(engine: &mut Renderer, frames: usize) -> Vec<f32> {
    let mut pcm = Vec::with_capacity(frames);
    engine.render(frames, |left, right| pcm.push((left + right) * 0.5));
    pcm
}
fn play(engine: &mut Renderer) {
    engine.command(Command::Play {
        seconds: 0.0,
        speed: 1.0,
        revision: 1,
    });
}

fn render_blocks(engine: &mut Renderer, frames: usize, block: usize) -> Vec<f32> {
    let mut wave = Vec::with_capacity(frames);
    while wave.len() < frames {
        engine.render(block.min(frames - wave.len()), |l, r| {
            wave.push((l + r) * 0.5)
        });
    }
    wave
}

#[test]
fn short_recorded_hammer_preserves_velocity_and_attacking_pitch() -> TestResult {
    let banks = recorded()?;
    let song = phrase(Ornament::Hammer);
    let mix = tracks(&song);
    let seq = Arc::new(Sequence::new(&song)?);
    let picked = Arc::new(Sequence::new(&phrase(Ornament::Picked))?);
    let absent = Arc::new(Sequence::new(&phrase(Ornament::Absent))?);
    let start = seq.timeline.seconds_at(f64::from(GRACE_TICK));
    let beat = seq.timeline.seconds_at(f64::from(PRINCIPAL_TICK));
    assert!((beat - start - 15.0 / 480.0 * 60.0 / 152.0).abs() < 1e-12);
    let grace = seq
        .notes
        .iter()
        .find(|n| n.source_note == GRACE_NOTE)
        .unwrap();
    assert_eq!(
        (grace.key, grace.velocity, grace.on, grace.off),
        (59, 95, start, beat)
    );
    for seq in [&seq, &picked, &absent] {
        let n = seq
            .notes
            .iter()
            .find(|n| n.source_note == PRINCIPAL)
            .unwrap();
        assert_eq!((n.on, n.key), (beat, 61));
    }
    for (rate, block) in [(44_100, 32), (48_000, 257), (96_000, 1024)] {
        for speed in [0.25, 0.5, 0.75, 1.0, 2.0] {
            let at = |time| Sequence::sample_at(time / speed, rate) as usize;
            let mut pcm = Vec::new();
            for seq in [&seq, &picked, &absent] {
                let mut engine =
                    Renderer::with_banks(seq.clone(), banks.clone(), rate, &mix, 0.65)?;
                engine.command(Command::Play {
                    seconds: 0.0,
                    speed,
                    revision: 1,
                });
                pcm.push(render_blocks(&mut engine, at(beat) + 1024, block));
                assert_eq!((engine.active(), engine.steals), (1, 0));
            }
            let window = at(start)..at(beat);
            assert!(pcm[0][..at(start)].iter().all(|&x| x == 0.0));
            assert!(pcm[2][..at(beat)].iter().all(|&x| x == 0.0));
            assert!(pcm[2][at(beat)..].iter().any(|x| x.abs() > 0.001));
            assert!(pcm[0][window.clone()].iter().any(|x| x.abs() > 0.001));
            assert_eq!(
                pcm[0][window.clone()],
                pcm[1][window],
                "rate {rate}, speed {speed}"
            );
        }
    }
    Ok(())
}

#[test]
fn recorded_short_bend_and_slide_follow_one_pitch_trajectory() -> TestResult {
    let banks = recorded()?;
    let song = phrase(Ornament::Picked);
    let mix = tracks(&song);
    let reference = Arc::new(Sequence::new(&song)?);
    let rate = 48_000;
    for (ornament, midpoint) in [(Ornament::Bend, 100.0), (Ornament::Slide, 0.0)] {
        let seq = Arc::new(Sequence::new(&phrase(ornament))?);
        let n = seq
            .notes
            .iter()
            .find(|n| n.source_note == GRACE_NOTE)
            .unwrap();
        assert_eq!(
            [465.0, 472.5, 480.0].map(|tick| n.modulation_at(tick).0),
            [0.0, midpoint, 200.0]
        );
        let before = Sequence::sample_at(n.on, rate) as usize;
        let beat = Sequence::sample_at(n.off, rate) as usize;
        let measure = |seq: &Arc<Sequence>| -> Result<Vec<f32>, String> {
            let mut engine = Renderer::with_banks(seq.clone(), banks.clone(), rate, &mix, 0.65)?;
            play(&mut engine);
            Ok(render_blocks(&mut engine, beat, 257))
        };
        let actual = measure(&seq)?;
        let reference_pcm = measure(&reference)?;
        let actual = &actual[before..];
        let reference_pcm = &reference_pcm[before..];
        let steady = pitch_fit(actual, reference_pcm, |_| 0.0);
        let moving = pitch_fit(actual, reference_pcm, |fraction| match ornament {
            Ornament::Bend => 200.0 * fraction,
            _ => 200.0 * (fraction * 3.0 - 2.0).max(0.0),
        });
        assert!(
            moving > 0.97 && moving > steady + 0.01,
            "static {steady}, trajectory {moving}"
        );
    }
    Ok(())
}

#[test]
fn short_ornament_survives_repeat_seek_loop_and_speed_change() -> TestResult {
    use fretforge::audio::practice::LoopRange;
    let banks = recorded()?;
    let mut song = phrase(Ornament::Bend);
    song.measures[0].repeat_start = true;
    song.measures[0].repeat_end = Some(2);
    let seq = Arc::new(Sequence::new(&song)?);
    let rate = 48_000;
    let second = seq.order.occurrences()[1].seconds;
    let start = seq.timeline.seconds_at(f64::from(GRACE_TICK));
    let beat = seq.timeline.seconds_at(f64::from(PRINCIPAL_TICK));
    let gates: Vec<_> = seq
        .notes
        .iter()
        .filter(|n| n.source_note == GRACE_NOTE)
        .collect();
    assert_eq!(gates.len(), 2);
    assert!((gates[1].on - second - start).abs() < 1e-12);
    let mut renderer = Renderer::with_banks(seq.clone(), banks, rate, &tracks(&song), 0.65)?;
    let loop_start = second + start - 0.02;
    let loop_end = second + beat + 0.05;
    renderer.command(Command::Loop(LoopRange::new(
        loop_start,
        loop_end,
        seq.order.end(),
    )));
    renderer.command(Command::Play {
        seconds: loop_start,
        speed: 1.0,
        revision: 1,
    });
    let into_grace = Sequence::sample_at(second + start + 0.006 - loop_start, rate) as usize;
    let before = render_blocks(&mut renderer, into_grace, 127);
    assert!(before.iter().any(|x| x.abs() > 0.001));
    assert_eq!(renderer.active(), 1);
    let position = renderer.position();
    renderer.command(Command::Speed(2.0));
    assert_eq!(position, renderer.position());
    let after = render_blocks(&mut renderer, 64, 64);
    assert!(after.iter().any(|x| x.abs() > 0.001));
    assert_eq!(renderer.active(), 1);
    let remaining = Sequence::sample_at((loop_end - renderer.position()) / 2.0, rate) as usize;
    render_blocks(&mut renderer, remaining + 64, 127);
    assert!(renderer.position() < second + start);
    assert_eq!(renderer.active(), 0);
    renderer.command(Command::Seek {
        seconds: gates[1].on,
        revision: 2,
    });
    let replay = render_blocks(&mut renderer, 256, 97);
    assert!(replay.iter().any(|x| x.abs() > 0.001));
    assert_eq!(renderer.active(), 1);
    renderer.command(Command::Stop { revision: 3 });
    assert_eq!(renderer.active(), 0);
    Ok(())
}

#[test]
fn recorded_bank_is_valid_through_the_external_loader() -> TestResult {
    let bank = bank::load(Some(Path::new(
        "assets/libraries/fretforge-recorded-gm.sf2",
    )))?;
    for (bank_number, program) in [(0, 0), (0, 24), (0, 25), (0, 33), (0, 34), (128, 0)] {
        assert!(
            bank.get_presets()
                .iter()
                .any(|p| p.get_bank_number() == bank_number && p.get_patch_number() == program),
            "missing {bank_number}:{program}"
        );
    }
    // Programs 27 to 30 play through the amplifier from their own file.
    assert!(bank.get_presets().len() >= 125);
    let guitar = bank::parse(bank::RAW_GUITAR)?;
    let mut takes: Vec<_> = guitar
        .get_presets()
        .iter()
        .map(|p| (p.get_bank_number(), p.get_patch_number()))
        .collect();
    takes.sort_unstable();
    assert_eq!(takes, (0..6).map(|take| (0, take)).collect::<Vec<_>>());
    Ok(())
}

#[test]
fn exact_program_routing_and_missing_library_fallback() -> TestResult {
    let song = preview::comparison(sound(30), None);
    assert_eq!(Preset::for_track(&song.tracks[0], 27), sound(30));
    let banks = recorded()?;
    assert_eq!(
        banks.resolve(None, sound(30)),
        (Library::Recorded, sound(30))
    );
    assert_eq!(
        banks.resolve(Some(Library::Custom), sound(30)),
        (Library::Recorded, sound(30))
    );
    assert_eq!(
        banks.resolve(Some(Library::Compact), sound(30)),
        (Library::Compact, sound(30))
    );
    let (custom, warning) = BankSet::load(
        Some(Path::new("assets/fretforge-compact-gm.sf2")),
        Library::Custom,
    )?;
    assert!(warning.is_empty());
    assert_eq!(
        custom.resolve(None, sound(30)),
        (Library::Custom, sound(30))
    );
    assert_eq!(
        custom.resolve(Some(Library::Recorded), sound(30)),
        (Library::Recorded, sound(30))
    );
    Ok(())
}

#[test]
fn recorded_guitar_programs_render_distinct_original_phrases() -> TestResult {
    let banks = recorded()?;
    let song = preview::comparison(sound(27), None);
    let seq = Arc::new(Sequence::new(&song)?);
    let mut samples = Vec::new();
    for program in [27, 28, 29, 30, 33] {
        let mix = [TrackMix {
            mixer: tracks(&song)[0].mixer,
            preset: sound(program),
        }];
        let mut engine = Renderer::with_banks(seq.clone(), banks.clone(), 48000, &mix, 0.65)?;
        play(&mut engine);
        let pcm = render(&mut engine, 36_000);
        assert!(pcm.iter().all(|sample| sample.is_finite()));
        assert!(
            pcm.iter().any(|sample| sample.abs() > 0.005),
            "{program} has no audio"
        );
        for old in &samples {
            let delta: f32 = pcm
                .iter()
                .zip(old)
                .map(|(a, b): (&f32, &f32)| (*a - *b).abs())
                .sum();
            assert!(delta > 1.0, "{program} sounds identical to a prior program");
        }
        samples.push(pcm);
    }
    Ok(())
}

/// Four even eighth notes on the low string at 120 beats per minute, muted or open.
fn eighths(muted: bool, strings: Option<Vec<i16>>) -> Song {
    use fretforge::music::{Articulation, Tuning};
    let mut song = preview::comparison(sound(30), None);
    song.tempos[0].milli_bpm = 120_000;
    let track = &mut song.tracks[0];
    let mut event = track.events[0].clone();
    event.duration_ticks = 240;
    track.events = (0..4)
        .map(|i| {
            let mut event = event.clone();
            event.offset_ticks = i * 240;
            if let EventKind::Chord(notes) = &mut event.kind {
                notes[0].id = uuid::Uuid::from_u128(900 + u128::from(i));
                notes[0].pitch = Pitch(40);
                notes[0].velocity = 100;
                if muted {
                    notes[0].articulations.push(Articulation::PalmMute);
                }
            }
            event
        })
        .collect();
    track.instrument.tuning = strings
        .map(|open| Tuning::new(open.into_iter().map(Pitch).collect(), 24).expect("valid tuning"));
    song
}

fn level(pcm: &[f32]) -> f32 {
    20.0 * (pcm.iter().map(|x| x * x).sum::<f32>() / pcm.len() as f32)
        .sqrt()
        .max(1e-9)
        .log10()
}

#[test]
fn guitar_palm_mutes_last_their_written_length_and_stay_strong() -> TestResult {
    let banks = recorded()?;
    let play_song = |song: &Song, program: u8, library: Library| -> Result<Vec<f32>, String> {
        let mix = [TrackMix {
            mixer: tracks(song)[0].mixer,
            preset: sound(program),
        }];
        let seq = Arc::new(Sequence::new(song)?);
        let mut engine = Renderer::with_banks(seq, banks.clone(), 48000, &mix, 0.65)?;
        engine.command(Command::Route {
            track: 0,
            library: Some(library),
        });
        play(&mut engine);
        Ok(render(&mut engine, 48_000))
    };
    // Each eighth note is 12,000 samples long.
    let start = |pcm: &[f32]| level(&pcm[12_000..15_000]);
    let end = |pcm: &[f32]| level(&pcm[21_000..23_500]);
    for program in [27, 29, 30] {
        let open = play_song(&eighths(false, None), program, Library::Recorded)?;
        let muted = play_song(&eighths(true, None), program, Library::Recorded)?;
        assert!(start(&muted) > start(&open) - 9.0, "{program} starts weak");
        assert!(end(&muted) < end(&open) - 1.0, "{program} is not damped");
        assert!(end(&muted) > -65.0, "{program} stops early");
    }
    // Seven strings use the looser mute with distortion only.
    let seven = || Some(vec![64, 59, 55, 50, 45, 40, 35]);
    let six = play_song(&eighths(true, None), 30, Library::Recorded)?;
    let heavy = play_song(&eighths(true, seven()), 30, Library::Recorded)?;
    assert!(end(&heavy) > end(&six) + 1.0);
    assert_eq!(
        play_song(&eighths(true, None), 29, Library::Recorded)?,
        play_song(&eighths(true, seven()), 29, Library::Recorded)?
    );
    // Repeated notes alternate between two recorded takes.
    let same = six[..11_000]
        .iter()
        .zip(&six[12_000..23_000])
        .filter(|(a, b)| (*a - *b).abs() < 1e-4)
        .count();
    assert!(same < 5_500, "{same}");
    // Other libraries keep the shorter imitation.
    let compact = play_song(&eighths(true, None), 30, Library::Compact)?;
    assert!(end(&compact) < start(&compact) - 20.0);
    Ok(())
}

#[test]
fn recorded_low_b_and_drop_a_keep_their_fundamentals() -> TestResult {
    let banks = recorded()?;
    for program in [27, 30] {
        for (midi, expected) in [(33, 55.0), (35, 61.735)] {
            let mut song = preview::comparison(sound(program), None);
            song.tracks[0].events.truncate(1);
            song.tracks[0].events[0].duration_ticks = 480;
            if let EventKind::Chord(notes) = &mut song.tracks[0].events[0].kind {
                notes[0].pitch = Pitch(midi);
            }
            let seq = Arc::new(Sequence::new(&song)?);
            assert_eq!(seq.notes[0].key, midi as u8);
            let mut engine = Renderer::with_banks(seq, banks.clone(), 48000, &tracks(&song), 0.65)?;
            play(&mut engine);
            let pcm = render(&mut engine, 22_000);
            let spectrum = |hz: f64| {
                let ang = hz * std::f64::consts::TAU / 48000.0;
                let (i, q) =
                    pcm[3600..20_400]
                        .iter()
                        .enumerate()
                        .fold((0.0, 0.0), |(a, b), (n, x)| {
                            let window = (0.5
                                - 0.5 * (std::f64::consts::TAU * n as f64 / 16_800.0).cos())
                                * f64::from(*x);
                            let (sin, cos) = (ang * n as f64).sin_cos();
                            (a + window * cos, b + window * sin)
                        });
                i.hypot(q)
            };
            let (frequency, power) = (180..280)
                .map(|bin| {
                    let hz = f64::from(bin) / 4.0;
                    (hz, spectrum(hz))
                })
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .ok_or("empty spectrum")?;
            println!("MIDI {midi}, program {program}: fundamental {frequency} Hz");
            assert!(
                power > 0.1 && (frequency - expected).abs() < 1.9,
                "{midi}, {program}, {frequency} Hz, {power}"
            );
        }
    }
    Ok(())
}

#[test]
fn live_program_and_bank_changes_leave_sustains_sample_identical_and_clock_continuous() -> TestResult
{
    let song = preview::comparison(sound(27), None);
    let seq = Arc::new(Sequence::new(&song)?);
    let banks = recorded()?;
    let mix = tracks(&song);
    let make = || Renderer::with_banks(seq.clone(), banks.clone(), 48000, &mix, 0.65);
    let mut control = make()?;
    let mut switched = make()?;
    play(&mut control);
    play(&mut switched);
    assert_eq!(render(&mut control, 6000), render(&mut switched, 6000));
    let before = switched.position();
    for i in 0..1200 {
        switched.command(Command::Mix {
            track: 0,
            mix: TrackMix {
                mixer: mix[0].mixer,
                preset: sound([27, 29, 30][i % 3]),
            },
        });
        switched.command(Command::Route {
            track: 0,
            library: Some(if i % 2 == 0 {
                Library::Recorded
            } else {
                Library::Compact
            }),
        });
    }
    assert_eq!(switched.position(), before);
    assert_eq!(switched.active(), 1);
    let steady = render(&mut control, 9000);
    assert_eq!(steady, render(&mut switched, 9000));
    assert!(steady.iter().any(|sample| sample.abs() > 0.005));
    assert_eq!(control.position(), switched.position());
    assert_ne!(render(&mut control, 20_000), render(&mut switched, 20_000));
    switched.command(Command::Stop { revision: 2 });
    assert_eq!(switched.active(), 0);
    assert!(
        render(&mut switched, 512)
            .iter()
            .all(|sample| *sample == 0.0)
    );
    Ok(())
}

#[test]
#[ignore = "set FRETFORGE_TEST_SF2 to the extracted FreePats clean SF2"]
fn upstream_clean_soundfont_import() -> TestResult {
    let path = std::env::var("FRETFORGE_TEST_SF2")?;
    let (banks, warning) = BankSet::load(Some(Path::new(&path)), Library::Recorded)?;
    assert!(warning.is_empty(), "{warning}");
    let route = banks.resolve(Some(Library::Custom), sound(27));
    assert_eq!(route.0, Library::Custom);
    Ok(())
}

#[test]
#[ignore = "run optimized to compare library setup and callback processing"]
fn compare_bank_cost() -> TestResult {
    let project = Project::from_bytes(include_bytes!("../assets/copper-switchyard.ffsong"))?;
    let seq = Arc::new(Sequence::new(&project.song)?);
    let mix = tracks(&project.song);
    for library in [Library::Compact, Library::Recorded] {
        let load_started = Instant::now();
        let banks = if library == Library::Compact {
            Arc::new(BankSet::single(bank::load(None)?))
        } else {
            recorded()?
        };
        let load_ms = load_started.elapsed().as_secs_f64() * 1000.0;
        let mut engine = Renderer::with_banks(seq.clone(), banks, 48_000, &mix, 0.65)?;
        play(&mut engine);
        let mut times = Vec::with_capacity(3000);
        let mut peak = 0.0_f32;
        for _ in 0..3000 {
            let start = Instant::now();
            engine.render(256, |l, r| peak = peak.max(l.abs()).max(r.abs()));
            times.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(f64::total_cmp);
        println!(
            "{library:?}: load {load_ms:.1} ms, mean {:.3} ms, p95 {:.3} ms, max {:.3} ms (5.333 ms budget), PCM peak {peak:.3}",
            times.iter().sum::<f64>() / times.len() as f64,
            times[2849],
            times[2999]
        );
        assert!(peak > 0.01);
    }
    Ok(())
}

#[test]
fn automatic_sound_follows_the_song_until_the_user_picks_one() -> TestResult {
    use fretforge::audio::device::Settings;
    let mut song = preview::comparison(sound(30), None);
    let track = &mut song.tracks[0];
    track.instrument.sound = None;
    let mut settings = Settings::default();
    // Written program and the sound Automatic plays in its place.
    for (written, played) in [
        (30, 30),
        (29, 29),
        (27, 27),
        (26, 27),
        (25, 24),
        (24, 24),
        (33, 33),
        (0, 0),
        (48, 48),
    ] {
        track.instrument.preset = Some(sound(written).project_key());
        assert_eq!(settings.sound(track), sound(played), "program {written}");
        // Export and notation keep the written instrument.
        assert_eq!(Preset::for_track(track, 27), sound(written));
    }
    // Steel stays available as a choice, for one track or for every acoustic track.
    track.instrument.preset = Some("gm:0:25".into());
    settings.default_guitar = 25;
    assert_eq!(settings.sound(track), sound(25));
    settings.default_guitar = 27;
    track.instrument.sound = Some("gm:0:25".into());
    assert_eq!(settings.sound(track), sound(25));
    // Another library plays its own version of the written instrument.
    track.instrument.sound = None;
    settings.default_library = Some(Library::Compact);
    assert_eq!(settings.sound(track), sound(25));
    settings.default_library = None;
    // A damaged choice falls back to Automatic.
    track.instrument.sound = Some("gm:0:900".into());
    assert_eq!(settings.sound(track), sound(24));
    // The choice survives saving, and older projects without it still open.
    track.instrument.sound = Some("gm:0:30".into());
    let saved = serde_json::to_string(&track.instrument)?;
    assert_eq!(
        serde_json::from_str::<fretforge::music::Instrument>(&saved)?,
        track.instrument
    );
    track.instrument.sound = None;
    let saved = serde_json::to_string(&track.instrument)?;
    assert!(!saved.contains("sound"));
    assert_eq!(
        serde_json::from_str::<fretforge::music::Instrument>(&saved)?.sound,
        None
    );
    Ok(())
}
