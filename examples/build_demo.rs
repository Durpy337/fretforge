//! Generates the bundled Copper Switchyard project: the open CAGED chords, then a scale.
use std::path::PathBuf;

use fretforge::{
    music::{
        Event, EventKind, Fingering, Instrument, InstrumentPreset, Measure, Meter, Mixer, Note,
        Song, Tempo, Track, Tuning,
    },
    project::Project,
};
use uuid::Uuid;

const QUARTER: u32 = 480;

/// The open chords in the order that names them, from the lowest string to the highest.
const CHORDS: [[Option<u16>; 6]; 5] = [
    [None, Some(3), Some(2), Some(0), Some(1), Some(0)],
    [None, Some(0), Some(2), Some(2), Some(2), Some(0)],
    [Some(3), Some(2), Some(0), Some(0), Some(0), Some(3)],
    [Some(0), Some(2), Some(2), Some(1), Some(0), Some(0)],
    [None, None, Some(0), Some(2), Some(3), Some(2)],
];
/// The first position of the A minor pentatonic scale: two frets on each string.
const SCALE: [[u16; 2]; 6] = [[5, 8], [5, 7], [5, 7], [5, 7], [5, 8], [5, 8]];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let destination = std::env::args_os().nth(1).map_or_else(
        || PathBuf::from("assets/copper-switchyard.ffsong"),
        PathBuf::from,
    );
    let mut song = Song::blank();
    song.id = Uuid::from_u128(0x102);
    song.title = "Copper Switchyard".into();
    song.artist = "FretForge".into();
    song.description =
        "The open C, A, G, E and D chords, then the A minor pentatonic scale up and down.".into();
    song.attribution.license = "CC0-1.0".into();
    song.attribution.source = "Written for the FretForge demonstration".into();
    song.measures = (0..8)
        .map(|index| Measure {
            key: Default::default(),
            meter: Meter {
                beats: 4,
                denominator: 4,
            },
            section: match index {
                0 => Some("CAGED chords".into()),
                5 => Some("A minor pentatonic".into()),
                _ => None,
            },
            repeat_start: false,
            length_ticks: None,
            ending_passes: Vec::new(),
            navigation: Vec::new(),
            triplet_feel: None,
            repeat_end: None,
        })
        .collect();
    song.tempos = vec![Tempo {
        tick: 0,
        milli_bpm: 90_000,
    }];

    let tuning = InstrumentPreset::Guitar6.tuning(false);
    let mut id = 0x110;
    let mut events = Vec::new();
    for (measure, chord) in (0..).zip(CHORDS) {
        for (beat, length) in [(0, 2), (2, 1), (3, 1)] {
            let notes = (0..)
                .zip(chord)
                .filter_map(|(string, fret)| Some((string, fret?)))
                .map(|(string, fret)| make_note(&tuning, &mut id, string, fret))
                .collect::<Result<_, _>>()?;
            events.push(Event {
                measure,
                voice: 0,
                offset_ticks: beat * QUARTER,
                duration_ticks: length * QUARTER,
                kind: EventKind::Chord(notes),
            });
        }
    }
    let up: Vec<(u32, u16)> = (0..)
        .zip(SCALE)
        .flat_map(|(string, frets)| frets.map(|fret| (string, fret)))
        .collect();
    let down = up.iter().rev();
    for (step, &(string, fret)) in (0..).zip(up.iter().chain(down)) {
        events.push(Event {
            measure: 5 + step / 8,
            voice: 0,
            offset_ticks: step % 8 * QUARTER / 2,
            duration_ticks: QUARTER / 2,
            kind: EventKind::Chord(vec![make_note(&tuning, &mut id, string, fret)?]),
        });
    }
    song.tracks.push(Track {
        id: Uuid::from_u128(0x103),
        name: "Guitar".into(),
        instrument: Instrument {
            sound: None,
            library: None,
            name: InstrumentPreset::Guitar6.label().into(),
            preset: Some("gm:0:25".into()),
            tuning: Some(tuning),
        },
        mixer: Mixer::default(),
        events,
        articulation_spans: Vec::new(),
        tuplets: Vec::new(),
        spare: Vec::new(),
        performance: None,
    });
    let mut project = Project::new(song);
    project.id = Uuid::from_u128(0x101);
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
