//! Original instrument comparison phrase shared across every audition preset.
use uuid::Uuid;

use crate::music::{
    Articulation as A, BendKind, Event, EventKind, Instrument, Mixer, Note, Pitch, PitchCurve,
    PitchPoint, Song, TransitionTechnique, VibratoSpec, VibratoWidth,
};

use super::bank::Preset;

pub fn comparison(preset: Preset, library: Option<String>) -> Song {
    let mut song = Song::blank();
    song.title = "Open String Comparison".into();
    song.tempos[0].milli_bpm = 114_000;
    song.measures.resize(3, song.measures[0].clone());
    let mut next_id = 16;
    let mut note = |key: i16, articulations: Vec<A>| {
        next_id += 1;
        Note {
            spelling: None,
            id: Uuid::from_u128(next_id),
            pitch: Pitch(key),
            fingering: None,
            velocity: 94,
            tie_to: None,
            articulations,
        }
    };
    let mut hammer = note(45, Vec::new());
    let mut pull = note(47, Vec::new());
    let mut slide = note(45, Vec::new());
    let destination = note(52, Vec::new());
    hammer.articulations.push(A::Transition {
        technique: TransitionTechnique::HammerOn,
        target: pull.id,
    });
    pull.articulations.push(A::Transition {
        technique: TransitionTechnique::PullOff,
        target: slide.id,
    });
    slide.articulations.push(A::Transition {
        technique: TransitionTechnique::LegatoSlide,
        target: destination.id,
    });
    let make = |measure, offset_ticks, duration_ticks, chord| Event {
        measure,
        voice: 0,
        offset_ticks,
        duration_ticks,
        kind: EventKind::Chord(chord),
    };
    let events = vec![
        // Open low B in standard seven-string and open low A in Drop A.
        make(0, 0, 420, vec![note(35, vec![])]),
        make(0, 480, 400, vec![note(33, vec![])]),
        make(0, 960, 240, vec![note(33, vec![A::PalmMute])]),
        make(0, 1200, 240, vec![note(33, vec![A::PalmMute])]),
        make(
            0,
            1440,
            440,
            vec![
                note(35, vec![A::Accent]),
                note(42, vec![]),
                note(47, vec![]),
            ],
        ),
        make(
            1,
            0,
            900,
            vec![note(33, vec![]), note(40, vec![]), note(45, vec![])],
        ),
        make(1, 960, 180, vec![hammer]),
        make(1, 1140, 180, vec![pull]),
        make(1, 1320, 180, vec![slide]),
        make(1, 1500, 400, vec![destination]),
        make(
            2,
            0,
            600,
            vec![note(
                54,
                vec![A::StringBend {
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
                            offset_ticks: 600,
                            cents: 0,
                        },
                    ]),
                }],
            )],
        ),
        make(
            2,
            600,
            480,
            vec![note(
                52,
                vec![A::MeasuredVibrato(VibratoSpec {
                    width: VibratoWidth::Wide,
                    depth_cents: 55,
                    period_ticks: 100,
                })],
            )],
        ),
        make(
            2,
            1080,
            480,
            vec![note(
                47,
                vec![A::TremoloPicking {
                    subdivision_ticks: 80,
                }],
            )],
        ),
        make(2, 1560, 280, vec![note(33, vec![]), note(40, vec![])]),
    ];
    song.tracks.push(crate::music::Track {
        id: Uuid::from_u128(3),
        name: "Instrument audition".into(),
        instrument: Instrument {
            sound: Some(preset.project_key()),
            library,
            name: "Instrument comparison".into(),
            preset: Some(preset.project_key()),
            tuning: None,
        },
        mixer: Mixer::default(),
        events,
        articulation_spans: Vec::new(),
        spare: Vec::new(),
        tuplets: Vec::new(),
        performance: None,
    });
    song
}
