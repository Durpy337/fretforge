//! Original 152 BPM short-ornament study, CC0-1.0.
use fretforge::music::{
    Articulation as A, BendKind, Event, EventKind, Instrument, Mixer, Note, Pitch, PitchCurve,
    PitchPoint, Song, Track, TransitionTechnique as T,
};
use uuid::Uuid;

#[derive(Clone, Copy)]
pub enum Ornament {
    Hammer,
    Bend,
    Slide,
    Picked,
    Absent,
}

pub const GRACE_TICK: u32 = 465;
pub const PRINCIPAL_TICK: u32 = 480;
pub const GRACE_NOTE: Uuid = Uuid::from_u128(11);
pub const PRINCIPAL: Uuid = Uuid::from_u128(12);

/// Compare a gate with an unmodulated attack at the same key. Resampling the
/// reference tests the recorded waveform against the expected pitch trajectory.
pub fn pitch_fit(observed: &[f32], reference: &[f32], cents: impl Fn(f64) -> f64) -> f64 {
    let first = reference
        .iter()
        .position(|x| x.abs() > 0.00003)
        .unwrap_or(0);
    let mut phase = first as f64;
    let (mut xy, mut xx, mut yy) = (0.0, 0.0, 0.0);
    for (i, &value) in observed.iter().enumerate().skip(first) {
        let index = phase as usize;
        let Some(&right) = reference.get(index + 1) else {
            break;
        };
        let left = f64::from(reference[index]);
        let predicted = left + (f64::from(right) - left) * phase.fract();
        let value = f64::from(value);
        xy += predicted * value;
        xx += predicted * predicted;
        yy += value * value;
        phase += 2.0_f64.powf(cents(i as f64 / observed.len() as f64) / 1200.0);
    }
    xy / (xx * yy).sqrt()
}

pub fn phrase(ornament: Ornament) -> Song {
    let mut song = Song::blank();
    song.title = "Short Ornament Study".into();
    song.tempos[0].milli_bpm = 152_000;
    let note = |id, key, articulations| Note {
        spelling: None,
        id,
        pitch: Pitch(key),
        fingering: None,
        velocity: 95,
        tie_to: None,
        articulations,
    };
    let event = |offset_ticks, duration_ticks, n| Event {
        measure: 0,
        voice: 0,
        offset_ticks,
        duration_ticks,
        kind: EventKind::Chord(vec![n]),
    };
    let mut marks = Vec::new();
    if matches!(
        ornament,
        Ornament::Hammer | Ornament::Bend | Ornament::Slide
    ) {
        marks.push(A::GraceNote {
            target: PRINCIPAL,
            timing: None,
        });
    }
    match ornament {
        Ornament::Hammer | Ornament::Slide => marks.push(A::Transition {
            target: PRINCIPAL,
            technique: if matches!(ornament, Ornament::Hammer) {
                T::HammerOn
            } else {
                T::LegatoSlide
            },
        }),
        Ornament::Bend => marks.push(A::StringBend {
            kind: BendKind::Bend,
            curve: PitchCurve(vec![
                PitchPoint {
                    offset_ticks: 0,
                    cents: 0,
                },
                PitchPoint {
                    offset_ticks: 15,
                    cents: 200,
                },
            ]),
        }),
        Ornament::Picked | Ornament::Absent => {}
    }
    let mut events = vec![
        event(PRINCIPAL_TICK, 240, note(PRINCIPAL, 61, vec![])),
        event(840, 120, note(Uuid::from_u128(13), 64, vec![])),
        event(1080, 360, note(Uuid::from_u128(14), 55, vec![])),
    ];
    if !matches!(ornament, Ornament::Absent) {
        events.insert(
            0,
            event(
                GRACE_TICK,
                PRINCIPAL_TICK - GRACE_TICK,
                note(GRACE_NOTE, 59, marks),
            ),
        );
    }
    song.tracks.push(Track {
        id: Uuid::from_u128(10),
        name: "Distortion guitar".into(),
        instrument: Instrument {
            sound: None,
            library: None,
            name: "Distortion guitar".into(),
            preset: Some("gm:0:30".into()),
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
