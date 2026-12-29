//! Provider-independent score and instrument data.
mod articulation;
mod articulation_validation;
mod chord;
mod harmony;
mod instrument;
mod key;
mod names;
mod performance;
mod rhythm;
mod scale;
mod validation;

pub use articulation::{
    Articulation, ArticulationSpan, BarKind, BendKind, Direction, GraceTiming, HarmonicKind,
    ImportedArticulation, PitchCurve, PitchPoint, SpanTechnique, TransitionTechnique, VibratoSpec,
    VibratoWidth,
};
pub use chord::ChordKind;
pub use harmony::{Named, interval, note_names};
pub use instrument::{Fingering, Instrument, InstrumentPreset, Pitch, Tuning, TuningError};
pub use key::{Key, KeyChord};
pub use names::Chord;
pub use performance::{ChannelEvent, ChannelMessage, ChannelPerformance, MAX_CHANNEL_EVENTS};
pub use rhythm::{Tuplet, TupletMember, TupletRatio, WrittenValue};
pub use scale::{Scale, ScaleKind};
pub use validation::ValidationError;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Musical time is counted in 480 integer ticks per quarter note.
pub const TICKS_PER_QUARTER: u32 = 480;
pub type Tick = u64;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Attribution {
    pub copyright: String,
    pub license: String,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contributor {
    pub name: String,
    pub role: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meter {
    pub beats: u8,
    pub denominator: u8,
}

impl Meter {
    pub fn beat_ticks(self) -> Option<u32> {
        (self.beats > 0 && self.denominator.is_power_of_two())
            .then(|| TICKS_PER_QUARTER * 4 / u32::from(self.denominator))
    }

    pub fn measure_ticks(self) -> Option<u32> {
        self.beat_ticks().map(|ticks| ticks * u32::from(self.beats))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Measure {
    pub meter: Meter,
    #[serde(default, skip_serializing_if = "Key::is_default")]
    pub key: Key,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_ticks: Option<u32>,
    #[serde(default)]
    pub section: Option<String>,
    #[serde(default)]
    pub repeat_start: bool,
    /// Total passes through the repeat, including the initial pass.
    #[serde(default)]
    pub repeat_end: Option<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ending_passes: Vec<u8>,
    /// Uninterpreted source navigation instructions such as D.S. or Fine.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub navigation: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triplet_feel: Option<String>,
}

impl Measure {
    pub fn duration_ticks(&self) -> Option<u32> {
        let nominal = self.meter.measure_ticks()?;
        match self.length_ticks {
            Some(length) if length > 0 && length < nominal => Some(length),
            Some(_) => None,
            None => Some(nominal),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tempo {
    pub tick: Tick,
    /// Thousandths of a quarter-note beat per minute.
    pub milli_bpm: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub id: Uuid,
    pub pitch: Pitch,
    #[serde(default)]
    pub fingering: Option<Fingering>,
    pub velocity: u8,
    #[serde(default)]
    pub tie_to: Option<Uuid>,
    #[serde(default)]
    pub articulations: Vec<Articulation>,
    /// The accidental to write instead of the one the key suggests: 1 is sharp, -1 is flat and
    /// 0 is none. It never changes the pitch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spelling: Option<i8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Rest,
    Chord(Vec<Note>),
}

/// Events use zero-based measure and voice indices. A chord shares an onset and duration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub measure: u32,
    pub voice: u16,
    pub offset_ticks: u32,
    pub duration_ticks: u32,
    pub kind: EventKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mixer {
    pub volume: u8,
    pub pan: i8,
    pub muted: bool,
    pub solo: bool,
}

impl Default for Mixer {
    fn default() -> Self {
        Self {
            volume: 100,
            pan: 0,
            muted: false,
            solo: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    pub id: Uuid,
    pub name: String,
    pub instrument: Instrument,
    #[serde(default)]
    pub mixer: Mixer,
    #[serde(default)]
    pub events: Vec<Event>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub articulation_spans: Vec<ArticulationSpan>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tuplets: Vec<Tuplet>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub performance: Option<ChannelPerformance>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spare: Vec<SpareNote>,
}

/// A note kept past the end of the song. It is not part of the score and never plays.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpareNote {
    /// Ticks from the end of the song. Negative if it starts in the song and runs past the end.
    pub start: i32,
    pub ticks: u32,
    pub note: Note,
}

impl SpareNote {
    /// How far from the end of the song a note can be kept, and how long it can be.
    pub const LIMIT: u32 = 1_000_000;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Song {
    pub id: Uuid,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub contributors: Vec<Contributor>,
    #[serde(default)]
    pub attribution: Attribution,
    pub measures: Vec<Measure>,
    pub tempos: Vec<Tempo>,
    #[serde(default)]
    pub tracks: Vec<Track>,
    /// A guide for writing. It changes nothing about the notes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<Scale>,
}

impl Song {
    pub fn blank() -> Self {
        Self {
            id: Uuid::new_v4(),
            title: "Untitled song".into(),
            artist: String::new(),
            album: String::new(),
            description: String::new(),
            contributors: Vec::new(),
            attribution: Attribution::default(),
            measures: vec![Measure {
                meter: Meter {
                    beats: 4,
                    denominator: 4,
                },
                key: Key::default(),
                section: None,
                length_ticks: None,
                ending_passes: Vec::new(),
                navigation: Vec::new(),
                triplet_feel: None,
                repeat_start: false,
                repeat_end: None,
            }],
            tempos: vec![Tempo {
                tick: 0,
                milli_bpm: 120_000,
            }],
            tracks: Vec::new(),
            scale: None,
        }
    }

    pub fn validate(&self) -> Result<(), ValidationError> {
        self.index().map(|_| ())
    }
}

pub(crate) use validation::{ScoreIndex, require, string_free, validate_lanes};
