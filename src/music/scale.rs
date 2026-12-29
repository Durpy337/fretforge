//! Keys and scales, as a guide for writing. They never change how a song sounds.
use serde::{Deserialize, Serialize};

use super::Pitch;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScaleKind {
    Major,
    Minor,
    HarmonicMinor,
    MelodicMinor,
    MajorPentatonic,
    MinorPentatonic,
    Blues,
    Dorian,
    Phrygian,
    PhrygianDominant,
    Lydian,
    Mixolydian,
    Locrian,
}

impl ScaleKind {
    pub const ALL: [Self; 13] = [
        Self::Major,
        Self::Minor,
        Self::HarmonicMinor,
        Self::MelodicMinor,
        Self::MajorPentatonic,
        Self::MinorPentatonic,
        Self::Blues,
        Self::Dorian,
        Self::Phrygian,
        Self::PhrygianDominant,
        Self::Lydian,
        Self::Mixolydian,
        Self::Locrian,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Major => "Major",
            Self::Minor => "Minor",
            Self::HarmonicMinor => "Harmonic minor",
            Self::MelodicMinor => "Melodic minor",
            Self::MajorPentatonic => "Major pentatonic",
            Self::MinorPentatonic => "Minor pentatonic",
            Self::Blues => "Blues",
            Self::Dorian => "Dorian",
            Self::Phrygian => "Phrygian",
            Self::PhrygianDominant => "Phrygian dominant",
            Self::Lydian => "Lydian",
            Self::Mixolydian => "Mixolydian",
            Self::Locrian => "Locrian",
        }
    }

    /// Semitones above the root.
    pub fn steps(self) -> &'static [u8] {
        match self {
            Self::Major => &[0, 2, 4, 5, 7, 9, 11],
            Self::Minor => &[0, 2, 3, 5, 7, 8, 10],
            Self::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
            Self::MelodicMinor => &[0, 2, 3, 5, 7, 9, 11],
            Self::MajorPentatonic => &[0, 2, 4, 7, 9],
            Self::MinorPentatonic => &[0, 3, 5, 7, 10],
            Self::Blues => &[0, 3, 5, 6, 7, 10],
            Self::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Self::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
            Self::PhrygianDominant => &[0, 1, 4, 5, 7, 8, 10],
            Self::Lydian => &[0, 2, 4, 6, 7, 9, 11],
            Self::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
            Self::Locrian => &[0, 1, 3, 5, 6, 8, 10],
        }
    }

    /// Each step with its place in the scale, which decides the letter of the note.
    pub fn members(self) -> Vec<(u8, u8)> {
        let degrees: &[u8] = match self {
            Self::MajorPentatonic => &[1, 2, 3, 5, 6],
            Self::MinorPentatonic => &[1, 3, 4, 5, 7],
            Self::Blues => &[1, 3, 4, 5, 5, 7],
            _ => &[1, 2, 3, 4, 5, 6, 7],
        };
        self.steps()
            .iter()
            .copied()
            .zip(degrees.iter().copied())
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scale {
    /// Semitones above C, from 0 to 11.
    pub root: u8,
    pub kind: ScaleKind,
}

impl Scale {
    pub const ROOTS: [&'static str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];

    /// Semitones from the root below, if the pitch is in the scale. Zero is the root.
    pub fn degree(self, pitch: Pitch) -> Option<u8> {
        let step = (pitch.0 - i16::from(self.root)).rem_euclid(12) as u8;
        self.kind.steps().contains(&step).then_some(step)
    }

    pub fn name(self) -> String {
        let root = Self::ROOTS[usize::from(self.root % 12)];
        format!("{root} {}", self.kind.name().to_lowercase())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_hold_the_right_notes() {
        let notes = |root, kind| {
            let scale = Scale { root, kind };
            (60..72)
                .filter(|pitch| scale.degree(Pitch(*pitch)).is_some())
                .map(|pitch| pitch % 12)
                .collect::<Vec<_>>()
        };
        // C major and A minor share their notes, and so do E Phrygian and B Locrian.
        let white = [0, 2, 4, 5, 7, 9, 11];
        for (root, kind) in [
            (0, ScaleKind::Major),
            (9, ScaleKind::Minor),
            (2, ScaleKind::Dorian),
            (4, ScaleKind::Phrygian),
            (5, ScaleKind::Lydian),
            (7, ScaleKind::Mixolydian),
            (11, ScaleKind::Locrian),
        ] {
            assert_eq!(notes(root, kind), white, "{kind:?}");
        }
        assert_eq!(notes(4, ScaleKind::MinorPentatonic), [2, 4, 7, 9, 11]);
        assert_eq!(notes(7, ScaleKind::MajorPentatonic), [2, 4, 7, 9, 11]);
        assert_eq!(notes(9, ScaleKind::Blues), [0, 2, 3, 4, 7, 9]);
        assert_eq!(notes(9, ScaleKind::HarmonicMinor), [0, 2, 4, 5, 8, 9, 11]);
        assert_eq!(notes(9, ScaleKind::MelodicMinor), [0, 2, 4, 6, 8, 9, 11]);
        assert_eq!(
            notes(4, ScaleKind::PhrygianDominant),
            [0, 2, 4, 5, 8, 9, 11]
        );
        for kind in ScaleKind::ALL {
            assert_eq!(kind.steps()[0], 0);
            assert!(kind.steps().is_sorted_by(|a, b| a < b && *b < 12));
        }
        let root = Scale {
            root: 4,
            kind: ScaleKind::Minor,
        };
        assert_eq!(root.degree(Pitch(40)), Some(0));
        assert_eq!(root.name(), "E minor");
    }
}
