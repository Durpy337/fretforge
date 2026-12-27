use std::{error::Error, fmt};

use serde::{Deserialize, Serialize};

/// Semitones relative to MIDI note zero (C-1). The model extends beyond MIDI's range.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Pitch(pub i16);

impl fmt::Display for Pitch {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        const NAMES: [&str; 12] = [
            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
        ];
        write!(
            formatter,
            "{}{}",
            NAMES[self.0.rem_euclid(12) as usize],
            self.0.div_euclid(12) - 1
        )
    }
}

impl Pitch {
    /// Parses a note name with an optional sharp or flat and a required octave.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().to_ascii_uppercase();
        let (letter, suffix) = text.split_at_checked(1)?;
        let base = match letter {
            "C" => 0,
            "D" => 2,
            "E" => 4,
            "F" => 5,
            "G" => 7,
            "A" => 9,
            "B" => 11,
            _ => return None,
        };
        let (accidental, octave) = if let Some(rest) = suffix.strip_prefix('#') {
            (1, rest)
        } else if let Some(rest) = suffix.strip_prefix('B') {
            (-1, rest)
        } else {
            (0, suffix)
        };
        let octave = i32::from(octave.parse::<i16>().ok()?);
        i16::try_from((octave + 1) * 12 + base + accidental)
            .ok()
            .map(Self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fingering {
    /// Zero-based index in the instrument tuning.
    pub string: u32,
    /// Zero denotes an open string.
    pub fret: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tuning {
    // Keep instrument order, including re-entrant or doubled strings.
    open_strings: Vec<Pitch>,
    fret_count: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TuningError {
    NoStrings,
    PitchOverflow,
    StringOutOfRange,
    FretOutOfRange,
}

impl fmt::Display for TuningError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NoStrings => "A tuning needs at least one string.",
            Self::PitchOverflow => "A fretted pitch exceeds the supported pitch range.",
            Self::StringOutOfRange => "The fingering refers to a string outside this tuning.",
            Self::FretOutOfRange => "The fingering exceeds the instrument's fret count.",
        })
    }
}

impl Error for TuningError {}

impl Tuning {
    pub fn new(open_strings: Vec<Pitch>, fret_count: u16) -> Result<Self, TuningError> {
        let tuning = Self {
            open_strings,
            fret_count,
        };
        tuning.validate()?;
        Ok(tuning)
    }

    pub fn validate(&self) -> Result<(), TuningError> {
        if self.open_strings.is_empty() {
            return Err(TuningError::NoStrings);
        }
        if self
            .open_strings
            .iter()
            .any(|pitch| i32::from(pitch.0) + i32::from(self.fret_count) > i32::from(i16::MAX))
        {
            return Err(TuningError::PitchOverflow);
        }
        Ok(())
    }

    pub fn open_strings(&self) -> &[Pitch] {
        &self.open_strings
    }
    pub fn fret_count(&self) -> u16 {
        self.fret_count
    }

    pub fn pitch_at(&self, fingering: Fingering) -> Result<Pitch, TuningError> {
        let open = self
            .open_strings
            .get(fingering.string as usize)
            .ok_or(TuningError::StringOutOfRange)?;
        if fingering.fret > self.fret_count {
            return Err(TuningError::FretOutOfRange);
        }
        i16::try_from(i32::from(open.0) + i32::from(fingering.fret))
            .map(Pitch)
            .map_err(|_| TuningError::PitchOverflow)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instrument {
    /// Optional local library identifier. The existing preset stays portable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
    pub name: String,
    /// The instrument named by the song.
    #[serde(default)]
    pub preset: Option<String>,
    /// The sound the user picked instead, as a `gm:bank:program` key. None means automatic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<String>,
    #[serde(default)]
    pub tuning: Option<Tuning>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstrumentPreset {
    #[default]
    Guitar6,
    Guitar7,
    Guitar8,
    Bass4,
    Bass5,
    Custom,
}

impl InstrumentPreset {
    pub const ALL: [Self; 6] = [
        Self::Guitar6,
        Self::Guitar7,
        Self::Guitar8,
        Self::Bass4,
        Self::Bass5,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Guitar6 => "6-string guitar",
            Self::Guitar7 => "7-string guitar",
            Self::Guitar8 => "8-string guitar",
            Self::Bass4 => "4-string bass",
            Self::Bass5 => "5-string bass",
            Self::Custom => "Custom instrument",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Guitar6 => "guitar_6",
            Self::Guitar7 => "guitar_7",
            Self::Guitar8 => "guitar_8",
            Self::Bass4 => "bass_4",
            Self::Bass5 => "bass_5",
            Self::Custom => "custom",
        }
    }

    pub fn tuning(self, drop: bool) -> Tuning {
        let (pitches, fret_count): (&[i16], u16) = match self {
            Self::Guitar6 | Self::Custom => (&[40, 45, 50, 55, 59, 64], 22),
            Self::Guitar7 => (&[35, 40, 45, 50, 55, 59, 64], 24),
            Self::Guitar8 => (&[30, 35, 40, 45, 50, 55, 59, 64], 24),
            Self::Bass4 => (&[28, 33, 38, 43], 20),
            Self::Bass5 => (&[23, 28, 33, 38, 43], 24),
        };
        let open_strings = pitches
            .iter()
            .enumerate()
            .map(|(index, pitch)| Pitch(pitch - if drop && index == 0 { 2 } else { 0 }))
            .collect();
        Tuning {
            open_strings,
            fret_count,
        }
    }
}
