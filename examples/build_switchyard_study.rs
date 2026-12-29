//! Generates the first Copper Switchyard, which now only serves the tests: shifting meters and
//! many techniques in three parts.
use std::path::PathBuf;

use fretforge::{
    music::{
        Articulation as A, ArticulationSpan, BendKind, Direction, Event, EventKind, Fingering,
        HarmonicKind, Instrument, InstrumentPreset, Measure, Meter, Mixer, Note, PitchCurve,
        PitchPoint, Song, SpanTechnique, Tempo, Tick, Track, TransitionTechnique, Tuning,
        VibratoSpec, VibratoWidth,
    },
    project::Project,
};
use uuid::Uuid;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let destination = std::env::args_os().nth(1).map_or_else(
        || PathBuf::from("tests/fixtures/switchyard-study.ffsong"),
        PathBuf::from,
    );
    let mut song = Song::blank();
    song.id = Uuid::from_u128(2);
    song.title = "Copper Switchyard".into();
    song.artist = "FretForge".into();
    song.description = "An original study in shifting meters for seven-string guitar, six-string rhythm guitar, and bass.".into();
    song.attribution.license = "CC0-1.0".into();
    song.attribution.source = "Original composition for the FretForge demonstration".into();
    song.measures = (0..20)
        .map(|index| Measure {
            key: Default::default(),
            meter: if (4..8).contains(&index) {
                Meter {
                    beats: 7,
                    denominator: 8,
                }
            } else {
                Meter {
                    beats: 4,
                    denominator: 4,
                }
            },
            section: match index {
                0 => Some("Switchyard".into()),
                4 => Some("Seven-eighths".into()),
                8 => Some("Return".into()),
                16 => Some("Coda".into()),
                _ => None,
            },
            repeat_start: index == 8,
            length_ticks: None,
            ending_passes: Vec::new(),
            navigation: Vec::new(),
            triplet_feel: None,
            repeat_end: (index == 11).then_some(2),
        })
        .collect();
    let mut starts = vec![0];
    let mut tick = 0;
    for measure in &song.measures {
        tick += Tick::from(measure.meter.measure_ticks().ok_or("Invalid demo meter")?);
        starts.push(tick);
    }
    song.tempos = [
        (0, 112_000),
        (2, 136_000),
        (4, 104_000),
        (8, 128_000),
        (16, 92_000),
    ]
    .into_iter()
    .map(|(index, milli_bpm)| Tempo {
        tick: starts[index],
        milli_bpm,
    })
    .collect();

    let mut id = 16_u128;
    for (part, preset, name) in [
        (0, InstrumentPreset::Guitar7, "Seven-string electric"),
        (1, InstrumentPreset::Guitar6, "Six-string rhythm"),
        (2, InstrumentPreset::Bass4, "Four-string bass"),
    ] {
        let tuning = preset.tuning(false);
        let mut events = Vec::new();
        let mut lead_ids = Vec::new();
        for (bar, measure) in song.measures.iter().enumerate() {
            let beat = measure.meter.beat_ticks().ok_or("Invalid demo beat")?;
            let total = measure
                .meter
                .measure_ticks()
                .ok_or("Invalid demo measure")?;
            let bar = bar as u32;
            if part == 0 {
                let grace = bar == 2;
                let mut head = Vec::new();
                let offsets = [
                    0,
                    if grace { beat / 8 } else { beat / 2 },
                    beat,
                    beat * 2,
                    total - beat,
                ];
                let frets: [u16; 5] = match bar % 5 {
                    0 => [0, 3, 5, 3, 5],
                    1 => [0, 2, 7, 5, 5],
                    2 => [5, 7, 9, 12, 5],
                    3 => [0, 5, 7, 3, 7],
                    _ => [0, 2, 3, 2, 5],
                };
                for (i, (&offset, fret)) in offsets.iter().zip(frets).enumerate() {
                    let length = [offsets[1], beat / 2, beat / 2, beat / 2, beat][i];
                    let note = make_note(&tuning, &mut id, 0, fret)?;
                    head.push(note.id);
                    let mut notes = vec![note];
                    if i == 3 {
                        notes.push(make_note(
                            &tuning,
                            &mut id,
                            2,
                            if bar.is_multiple_of(2) { 7 } else { 0 },
                        )?);
                        notes.push(make_note(&tuning, &mut id, 5, 12)?);
                    }
                    events.push(Event {
                        measure: bar,
                        voice: 0,
                        offset_ticks: offset,
                        duration_ticks: length,
                        kind: EventKind::Chord(notes),
                    });
                }
                if bar == 3 {
                    events.push(Event {
                        measure: bar,
                        voice: 1,
                        offset_ticks: beat,
                        duration_ticks: beat / 2,
                        kind: EventKind::Chord(vec![make_note(&tuning, &mut id, 6, 0)?]),
                    });
                }
                lead_ids.push(head);
            } else {
                for step in 0..u32::from(measure.meter.beats) {
                    let duration = if step % 2 == 0 { beat } else { beat * 3 / 4 };
                    let kind = if bar % 4 == 2 && step == 2 {
                        EventKind::Rest
                    } else {
                        let fret = ((bar + step) % 4 * 2) as u16;
                        let mut notes = vec![make_note(&tuning, &mut id, 0, fret)?];
                        if part == 1 && step % 2 == 0 {
                            notes.push(make_note(&tuning, &mut id, 1, fret + 2)?);
                            notes.push(make_note(&tuning, &mut id, 2, fret + 2)?);
                        } else if part == 2 && step == 0 && bar >= 8 {
                            notes[0].articulations.push(A::BassSlap);
                        }
                        EventKind::Chord(notes)
                    };
                    events.push(Event {
                        measure: bar,
                        voice: 0,
                        offset_ticks: step * beat,
                        duration_ticks: duration,
                        kind,
                    });
                }
            }
        }

        let mut spans = Vec::new();
        if part == 0 {
            for event in &mut events {
                let EventKind::Chord(notes) = &mut event.kind else {
                    continue;
                };
                let note = &mut notes[0];
                let first = &lead_ids[0];
                let second = &lead_ids[1];
                let third = &lead_ids[2];
                let fourth = &lead_ids[3];
                let change = [
                    (
                        first[0],
                        A::Transition {
                            technique: TransitionTechnique::HammerOn,
                            target: first[1],
                        },
                    ),
                    (
                        first[2],
                        A::Transition {
                            technique: TransitionTechnique::PullOff,
                            target: first[3],
                        },
                    ),
                    (
                        first[4],
                        A::Transition {
                            technique: TransitionTechnique::LegatoSlide,
                            target: second[0],
                        },
                    ),
                    (
                        second[1],
                        A::StringBend {
                            kind: BendKind::Bend,
                            curve: PitchCurve(vec![
                                PitchPoint {
                                    offset_ticks: 0,
                                    cents: 0,
                                },
                                PitchPoint {
                                    offset_ticks: 120,
                                    cents: 200,
                                },
                                PitchPoint {
                                    offset_ticks: 240,
                                    cents: 0,
                                },
                            ]),
                        },
                    ),
                    (
                        second[3],
                        A::MeasuredVibrato(VibratoSpec {
                            width: VibratoWidth::Wide,
                            depth_cents: 58,
                            period_ticks: 90,
                        }),
                    ),
                    (
                        third[0],
                        A::GraceNote {
                            target: third[1],
                            timing: None,
                        },
                    ),
                    (
                        third[2],
                        A::TremoloPicking {
                            subdivision_ticks: 60,
                        },
                    ),
                    (
                        third[3],
                        A::HarmonicTechnique {
                            kind: HarmonicKind::Natural,
                            touch_fret: Some(12),
                        },
                    ),
                    (
                        fourth[1],
                        A::SlideIn {
                            direction: Direction::Up,
                        },
                    ),
                ];
                for (source, marking) in change {
                    if note.id == source {
                        note.articulations.push(marking);
                    }
                }
                if note.id == second[4] {
                    note.tie_to = Some(third[0]);
                }
            }
            spans.push(ArticulationSpan {
                start_tick: 480,
                end_tick: starts[1] + 480,
                technique: SpanTechnique::PalmMute,
            });
            spans.push(ArticulationSpan {
                start_tick: starts[3] + 960,
                end_tick: starts[4] + 480,
                technique: SpanTechnique::LetRing,
            });
        }
        song.tracks.push(Track {
            id: Uuid::from_u128(3 + part),
            name: name.into(),
            instrument: Instrument {
                sound: None,
                library: None,
                name: preset.label().into(),
                preset: Some(format!("gm:0:{}", [27, 25, 33][part as usize])),
                tuning: Some(tuning),
            },
            mixer: Mixer::default(),
            events,
            articulation_spans: spans,
            tuplets: Vec::new(),
            spare: Vec::new(),
            performance: None,
        });
    }
    let mut project = Project::new(song);
    project.id = Uuid::from_u128(1);
    project.save_new(&destination)?;
    Ok(())
}

fn make_note(
    tuning: &Tuning,
    next: &mut u128,
    string: u32,
    fret: u16,
) -> Result<Note, Box<dyn std::error::Error>> {
    let fingering = Fingering { string, fret };
    let id = Uuid::from_u128(*next);
    *next += 1;
    Ok(Note {
        spelling: None,
        id,
        pitch: tuning.pitch_at(fingering)?,
        fingering: Some(fingering),
        velocity: 90,
        tie_to: None,
        articulations: Vec::new(),
    })
}
