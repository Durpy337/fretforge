//! Chord types by their notes above the root.
use super::Pitch;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChordKind {
    Power,
    #[default]
    Major,
    Minor,
    Seventh,
    MajorSeventh,
    MinorSeventh,
    Sus2,
    Sus4,
    Diminished,
    Augmented,
    Add9,
    DiminishedSeventh,
    Sixth,
    MinorSixth,
    Ninth,
    MinorNinth,
    MajorNinth,
    SeventhSus4,
    HalfDiminished,
}

impl ChordKind {
    pub const ALL: [Self; 19] = [
        Self::Power,
        Self::Major,
        Self::Minor,
        Self::Seventh,
        Self::MajorSeventh,
        Self::MinorSeventh,
        Self::Sus2,
        Self::Sus4,
        Self::Diminished,
        Self::Augmented,
        Self::Add9,
        Self::DiminishedSeventh,
        Self::Sixth,
        Self::MinorSixth,
        Self::Ninth,
        Self::MinorNinth,
        Self::MajorNinth,
        Self::SeventhSus4,
        Self::HalfDiminished,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Power => "Power",
            Self::Major => "Major",
            Self::Minor => "Minor",
            Self::Seventh => "7th",
            Self::MajorSeventh => "Maj 7",
            Self::MinorSeventh => "Min 7",
            Self::Sus2 => "Sus 2",
            Self::Sus4 => "Sus 4",
            Self::Diminished => "Dim",
            Self::Augmented => "Aug",
            Self::Add9 => "Add 9",
            Self::DiminishedSeventh => "Dim 7",
            Self::Sixth => "6",
            Self::MinorSixth => "Min 6",
            Self::Ninth => "9th",
            Self::MinorNinth => "Min 9",
            Self::MajorNinth => "Maj 9",
            Self::SeventhSus4 => "7 sus 4",
            Self::HalfDiminished => "Half dim",
        }
    }

    /// What follows the root in a chord symbol.
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Power => "5",
            Self::Major => "",
            Self::Minor => "m",
            Self::Seventh => "7",
            Self::MajorSeventh => "maj7",
            Self::MinorSeventh => "m7",
            Self::Sus2 => "sus2",
            Self::Sus4 => "sus4",
            Self::Diminished => "dim",
            Self::Augmented => "aug",
            Self::Add9 => "add9",
            Self::DiminishedSeventh => "dim7",
            Self::Sixth => "6",
            Self::MinorSixth => "m6",
            Self::Ninth => "9",
            Self::MinorNinth => "m9",
            Self::MajorNinth => "maj9",
            Self::SeventhSus4 => "7sus4",
            Self::HalfDiminished => "m7b5",
        }
    }

    /// Semitones above the root, within one octave.
    pub fn steps(self) -> &'static [u8] {
        match self {
            Self::Power => &[0, 7],
            Self::Major => &[0, 4, 7],
            Self::Minor => &[0, 3, 7],
            Self::Seventh => &[0, 4, 7, 10],
            Self::MajorSeventh => &[0, 4, 7, 11],
            Self::MinorSeventh => &[0, 3, 7, 10],
            Self::Sus2 => &[0, 2, 7],
            Self::Sus4 => &[0, 5, 7],
            Self::Diminished => &[0, 3, 6],
            Self::Augmented => &[0, 4, 8],
            Self::Add9 => &[0, 2, 4, 7],
            Self::DiminishedSeventh => &[0, 3, 6, 9],
            Self::Sixth => &[0, 4, 7, 9],
            Self::MinorSixth => &[0, 3, 7, 9],
            Self::Ninth => &[0, 2, 4, 7, 10],
            Self::MinorNinth => &[0, 2, 3, 7, 10],
            Self::MajorNinth => &[0, 2, 4, 7, 11],
            Self::SeventhSus4 => &[0, 5, 7, 10],
            Self::HalfDiminished => &[0, 3, 6, 10],
        }
    }

    /// Each step with its place in the scale, which decides the letter of the note.
    pub fn members(self) -> Vec<(u8, u8)> {
        let degree = |step| match step {
            0 => 1,
            1 | 2 => 2,
            3 | 4 => 3,
            5 => 4,
            6..=8 => 5,
            9 if self != Self::DiminishedSeventh => 6,
            _ => 7,
        };
        self.steps()
            .iter()
            .map(|step| (*step, degree(*step)))
            .collect()
    }

    /// Whether the chord is still itself without this step. Guitarists often leave out the
    /// fifth of a chord with four notes.
    pub fn optional(self, step: u8) -> bool {
        step == 7 && self.steps().len() > 3
    }

    /// The most strings to use.
    pub fn most(self) -> usize {
        if self == Self::Power { 3 } else { 6 }
    }

    /// Semitones above the root, if the pitch belongs to the chord.
    pub fn step(self, root: Pitch, pitch: Pitch) -> Option<u8> {
        let step = (pitch.0 - root.0).rem_euclid(12) as u8;
        self.steps().contains(&step).then_some(step)
    }
}
