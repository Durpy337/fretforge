use std::sync::Arc;

use uuid::Uuid;

use crate::music::{
    Articulation, BendKind, Event, EventKind, Instrument, Mixer, Note, Pitch, PitchCurve,
    PitchPoint, Song, Track, VibratoSpec, VibratoWidth,
};

use super::{
    articulation::{Effect, Modulation},
    bank::{self, Preset},
    sequence::Sequence,
    synth::{Command, Renderer, TrackMix},
};

fn polyphonic(count: usize) -> Song {
    let mut song = Song::blank();
    song.tracks.push(Track {
        id: Uuid::new_v4(),
        name: "Test guitar".into(),
        mixer: Mixer::default(),
        instrument: Instrument {
            sound: None,
            library: None,
            name: "Test guitar".into(),
            preset: None,
            tuning: None,
        },
        events: vec![Event {
            measure: 0,
            voice: 0,
            offset_ticks: 0,
            duration_ticks: 960,
            kind: EventKind::Chord(
                (0..count)
                    .map(|i| Note {
                        spelling: None,
                        id: Uuid::new_v4(),
                        pitch: Pitch(40 + i as i16),
                        fingering: None,
                        velocity: 100,
                        tie_to: None,
                        articulations: if i == 0 {
                            vec![Articulation::StringBend {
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
                                ]),
                            }]
                        } else {
                            Vec::new()
                        },
                    })
                    .collect(),
            ),
        }],
        articulation_spans: Vec::new(),
        spare: Vec::new(),
        tuplets: Vec::new(),
        performance: None,
    });
    song
}

#[test]
fn pitch_curve_and_periodic_modulators_have_distinct_outputs() {
    let curve = Modulation {
        start: 120.0,
        end: 600.0,
        effect: Effect::Curve(PitchCurve(vec![
            PitchPoint {
                offset_ticks: 0,
                cents: 0,
            },
            PitchPoint {
                offset_ticks: 240,
                cents: 200,
            },
        ])),
    };
    assert_eq!(curve.value(240.0), (100.0, 1.0));
    assert_eq!(curve.value(599.0), (200.0, 1.0));
    assert_eq!(curve.value(601.0), (0.0, 1.0));
    let vibrato = Modulation {
        start: 0.0,
        end: 480.0,
        effect: Effect::Vibrato(VibratoSpec {
            width: VibratoWidth::Wide,
            depth_cents: 80,
            period_ticks: 120,
        }),
    };
    assert_eq!(vibrato.value(30.0), (80.0, 1.0));
    assert_eq!(vibrato.value(90.0), (-80.0, 1.0));
    let amplitude = Modulation {
        start: 0.0,
        end: 480.0,
        effect: Effect::Amplitude {
            period: 120,
            depth: 60,
        },
    };
    assert_eq!(amplitude.value(0.0), (0.0, 1.0));
    assert!((amplitude.value(60.0).1 - 0.4).abs() < 1e-6);
}

#[test]
fn fifteen_melodic_channels_are_bounded_and_released_after_stealing() -> Result<(), String> {
    let song = polyphonic(22);
    let mut renderer = Renderer::new(
        Arc::new(Sequence::new(&song)?),
        bank::load(None)?,
        48000,
        &[TrackMix {
            mixer: (&Mixer::default()).into(),
            preset: Preset {
                bank: 0,
                program: 27,
            },
        }],
        0.6,
    )?;
    renderer.command(Command::Play {
        seconds: 0.0,
        speed: 1.0,
        revision: 1,
    });
    renderer.render(256, |_, _| {});
    assert_eq!(renderer.active(), 15);
    assert_eq!(renderer.steals, 7);
    renderer.render(48_000, |_, _| {});
    assert_eq!(renderer.active(), 0);
    renderer.command(Command::Seek {
        seconds: 0.30,
        revision: 2,
    });
    renderer.render(256, |_, _| {});
    assert_eq!(renderer.active(), 15);
    renderer.command(Command::Stop { revision: 3 });
    renderer.render(256, |left, right| {
        assert_eq!((left, right), (0.0, 0.0));
    });
    Ok(())
}

pub(super) fn two_note_song() -> Song {
    polyphonic(2)
}
