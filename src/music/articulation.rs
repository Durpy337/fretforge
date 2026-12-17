//! Guitar and bass performance markings, independent of notation and playback.
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::Tick;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionTechnique {
    HammerOn,
    PullOff,
    LegatoSlide,
    ShiftSlide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BendKind {
    Bend,
    PreBend,
    Release,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarKind {
    Whammy,
    DiveBomb,
}

/// One control point in a piecewise-linear pitch curve, relative to the nominal pitch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PitchPoint {
    pub offset_ticks: Tick,
    pub cents: i16,
}

/// Relative to the start of the note or span. The final value holds to its end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PitchCurve(pub Vec<PitchPoint>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VibratoWidth {
    Narrow,
    Wide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VibratoSpec {
    pub width: VibratoWidth,
    pub depth_cents: u16,
    pub period_ticks: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HarmonicKind {
    Natural,
    Artificial,
    Pinch,
    Tapped,
}

/// Source-specific marking retained as inert data for re-export or later interpretation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedArticulation {
    pub source: String,
    pub code: String,
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub payload: serde_json::Value,
}

/// Describes how a grace event occupies a portion of a written beat.
/// Playback uses the timed events regardless of this engraving information.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraceTiming {
    pub on_beat: bool,
    pub borrowed_ticks: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Articulation {
    // Keep the original representations for existing files without inventing missing details.
    Bend {
        cents: i16,
    },
    Slide,
    Vibrato,
    HammerOn,
    PullOff,
    Harmonic {
        artificial: bool,
    },

    Transition {
        technique: TransitionTechnique,
        target: Uuid,
    },
    /// Direction of movement approaching the note.
    SlideIn {
        direction: Direction,
    },
    /// Direction of movement leaving the note.
    SlideOut {
        direction: Direction,
    },
    StringBend {
        kind: BendKind,
        curve: PitchCurve,
    },
    MeasuredVibrato(VibratoSpec),
    TremoloPicking {
        subdivision_ticks: u32,
    },
    TremoloBar {
        kind: BarKind,
        curve: PitchCurve,
    },
    AmplitudeTremolo {
        period_ticks: u32,
        depth_percent: u8,
    },
    PalmMute,
    HarmonicTechnique {
        kind: HarmonicKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        touch_fret: Option<u16>,
    },
    Tapping,
    Trill {
        interval_semitones: i8,
        subdivision_ticks: u32,
    },
    DeadNote,
    GhostNote,
    LetRing,
    Staccato,
    Accent,
    /// The marked, timed note is the grace note. The target is the principal note.
    GraceNote {
        target: Uuid,
        /// Optional written timing recovered from the source ornament.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timing: Option<GraceTiming>,
    },
    PickStroke {
        direction: Direction,
    },
    SweepPicking {
        direction: Direction,
    },
    PickScrape {
        direction: Direction,
    },
    Rasgueado,
    BassSlap,
    BassPop,
    Imported(ImportedArticulation),
}

/// A track-wide marking on the written (unexpanded) score's half-open tick range.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArticulationSpan {
    pub start_tick: Tick,
    pub end_tick: Tick,
    pub technique: SpanTechnique,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpanTechnique {
    LetRing,
    PalmMute,
    MeasuredVibrato(VibratoSpec),
    TremoloPicking {
        subdivision_ticks: u32,
    },
    TremoloBar {
        kind: BarKind,
        curve: PitchCurve,
    },
    AmplitudeTremolo {
        period_ticks: u32,
        depth_percent: u8,
    },
    SweepPicking {
        direction: Direction,
    },
    PickScrape {
        direction: Direction,
    },
    Rasgueado,
    Imported(ImportedArticulation),
}
