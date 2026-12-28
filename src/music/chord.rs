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
}

impl ChordKind {
    pub const ALL: [Self; 12] = [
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
        }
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
