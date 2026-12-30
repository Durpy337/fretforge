//! Match a recording to a score and suggest one time for each measure.
//!
//! [`Listener`] turns sound into two small descriptions and keeps no audio: which notes ring
//! ([`Heard::chroma`]) and when something is struck ([`Heard::strikes`]). [`align`] derives the
//! same descriptions from the score and finds the path that fits both best. The recording may
//! start earlier, end later, drift in tempo, sound in another key or hold extra music.
mod fft;
mod intake;
mod keys;
mod listen;
mod pace;
mod path;
mod refine;
mod score;
mod steady;

pub use intake::{Intake, Moment, Take};
pub use listen::{Heard, Listener};

use crate::{
    audio::sequence::Sequence,
    music::{Song, ValidationError},
};
use score::Expected;

/// Parts of an octave. Three for each semitone, so a detuned band still matches.
const BINS: usize = 36;
type Chroma = [f32; BINS];

/// Seconds between two descriptions of the ringing notes.
const FRAME: f64 = 0.02;
/// Descriptions of struck notes for each of the ringing notes.
const FINE: usize = 4;
/// Seconds between two descriptions of struck notes.
const STRIKE: f64 = FRAME / FINE as f64;

/// Where one measure of the expanded playback order starts in the recording.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    /// Index in the expanded playback order. The last one is the end of the score.
    pub occurrence: usize,
    pub seconds: f64,
    /// How well the surrounding music fits, from 0 to 1.
    pub confidence: f32,
}

impl Bar {
    /// Below this confidence, a person should check the time.
    pub const DOUBTFUL: f32 = 0.5;

    pub fn doubtful(self) -> bool {
        self.confidence < Self::DOUBTFUL
    }
}

#[derive(Clone, Debug)]
pub struct Alignment {
    pub bars: Vec<Bar>,
    /// Semitones from the pitch of most parts to the pitch of the recording, from -6 to 6.
    pub transposition: f32,
}

/// Finds the start of every measure in the recording.
pub fn align(song: &Song, heard: &Heard) -> Result<Alignment, ValidationError> {
    let sequence = Sequence::new(song).map_err(ValidationError)?;
    let written = Expected::new(song, &sequence, &vec![0; song.tracks.len()]);
    if written.strikes.is_empty() {
        return Err(ValidationError(
            "The score has no notes to listen for.".into(),
        ));
    }
    if heard.silent() {
        return Err(ValidationError(
            "The recording has no sound to match.".into(),
        ));
    }
    let (rotation, usual) = path::key(&written, heard)?;
    let mut rotations = vec![rotation; song.tracks.len()];
    let mut expected = Expected::new(song, &sequence, &rotations);
    let mut path = path::find(&expected, heard, usual);
    // Some scores write one part in another key than the rest, often the vocals.
    if keys::correct(song, &sequence, heard, &path, &mut rotations) {
        expected = Expected::new(song, &sequence, &rotations);
        path = path::find(&expected, heard, usual);
    }

    let mut starts: Vec<f64> = sequence
        .order
        .occurrences()
        .iter()
        .map(|occ| occ.seconds)
        .collect();
    starts.push(sequence.end_seconds());
    let times = pace::place(&expected, heard, &starts, &path);
    let bars = refine::bars(&expected, heard, &starts, &times);
    let settled = steady::settle(&expected, heard, &starts, &bars);
    let mut bars = refine::judge(&expected, heard, &starts, &settled.times);
    settled.vouch(&mut bars);
    let signed = if rotation > BINS / 2 {
        rotation as f32 - BINS as f32
    } else {
        rotation as f32
    };
    Ok(Alignment {
        bars,
        transposition: signed / 3.0,
    })
}

fn rotated(chroma: &Chroma, rotation: usize) -> Chroma {
    let mut result = *chroma;
    result.rotate_right(rotation);
    result
}

fn dot(a: &Chroma, b: &Chroma) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// Scales to a length of one. Near silence stays empty.
fn normalize(chroma: &mut Chroma, floor: f32) {
    let length = dot(chroma, chroma).sqrt();
    let scale = if length > floor { 1.0 / length } else { 0.0 };
    chroma.iter_mut().for_each(|value| *value *= scale);
}
