//! How pitches are written on a staff: clefs, note names and accidentals. Nothing here draws.
use std::collections::HashMap;

use crate::music::{Pitch, Tuning};

/// A clef of a fretted instrument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clef {
    Treble,
    /// Treble with an 8 below: written an octave higher than it sounds, as usual for guitar.
    GuitarTreble,
    /// Bass with an 8 below, for the same reason.
    LowBass,
}

impl Clef {
    pub fn for_tuning(tuning: &Tuning) -> Self {
        let open = || tuning.open_strings().iter().map(|pitch| pitch.0);
        if open().max().unwrap_or(64) <= 52 {
            Self::LowBass
        } else if open().min().unwrap_or(40) >= 55 {
            Self::Treble
        } else {
            Self::GuitarTreble
        }
    }

    /// Whether an 8 stands below the clef.
    pub fn octave_lower(self) -> bool {
        self != Self::Treble
    }

    /// Lines and spaces above the bottom line. Zero is the line itself.
    pub fn step(self, name: Name) -> i32 {
        let bottom = match self {
            // E4, or E3 where the music is written an octave higher.
            Self::Treble => 5 * 7 + 2,
            Self::GuitarTreble => 4 * 7 + 2,
            // G2, written an octave higher.
            Self::LowBass => 2 * 7 + 4,
        };
        name.degree - bottom
    }
}

/// A key signature: sharps, or flats below zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Key {
    pub sharps: i8,
}

/// The name of a pitch: C, D, E and so on counted up from the lowest octave, and its accidental.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Name {
    pub degree: i32,
    /// Semitones above the letter: 1 is sharp, -1 is flat.
    pub alter: i8,
}

/// Semitones of the letters above C.
const LETTERS: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];

impl Key {
    /// The usual name in this key. Notes outside of it become the nearest ones by fifths, so C
    /// major gets F#, C#, G#, Bb and Eb.
    pub fn name(self, pitch: Pitch) -> Name {
        // Fifths from C: F is -1, G is 1, F# is 6.
        let class = i32::from(pitch.0).rem_euclid(12) * 7 % 12;
        let low = i32::from(self.sharps) - 3;
        let fifth = low + (class - low).rem_euclid(12);
        let letter = (fifth * 4).rem_euclid(7);
        let alter = (fifth + 1).div_euclid(7);
        let octave = (i32::from(pitch.0) - alter - LETTERS[letter as usize]).div_euclid(12);
        Name {
            degree: octave * 7 + letter,
            alter: alter as i8,
        }
    }

    /// What the key signature does to a letter.
    fn alter(self, degree: i32) -> i8 {
        // Place in the order F C G D A E B.
        let order = (degree.rem_euclid(7) * 2 + 1).rem_euclid(7);
        let sharps = i32::from(self.sharps);
        if order < sharps {
            1
        } else if 6 - order < -sharps {
            -1
        } else {
            0
        }
    }
}

/// The accidentals that are in force within one measure.
#[derive(Default)]
pub struct Accidentals {
    key: Key,
    written: HashMap<i32, i8>,
}

impl Accidentals {
    pub fn new(key: Key) -> Self {
        Self {
            key,
            written: HashMap::new(),
        }
    }

    /// The accidental to write before a note, if it needs one. Zero is a natural sign. A note
    /// tied over from the measure before never needs one.
    pub fn sign(&mut self, name: Name, tied: bool) -> Option<i8> {
        let current = self
            .written
            .get(&name.degree)
            .copied()
            .unwrap_or_else(|| self.key.alter(name.degree));
        if tied || current == name.alter {
            return None;
        }
        self.written.insert(name.degree, name.alter);
        Some(name.alter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spelled(key: i8, pitch: i16) -> String {
        let name = Key { sharps: key }.name(Pitch(pitch));
        let sign = match name.alter {
            -2 => "bb",
            -1 => "b",
            0 => "",
            1 => "#",
            _ => "x",
        };
        let letter = ["C", "D", "E", "F", "G", "A", "B"][name.degree.rem_euclid(7) as usize];
        format!("{letter}{sign}{}", name.degree.div_euclid(7) - 1)
    }

    #[test]
    fn names_follow_the_key_and_always_keep_the_pitch() {
        let names = |key| (60..72).map(|p| spelled(key, p)).collect::<Vec<_>>();
        assert_eq!(
            names(0),
            [
                "C4", "C#4", "D4", "Eb4", "E4", "F4", "F#4", "G4", "G#4", "A4", "Bb4", "B4"
            ]
        );
        assert_eq!(spelled(1, 63), "D#4", "E minor");
        assert_eq!(spelled(-3, 68), "Ab4");
        assert_eq!(spelled(-6, 59), "Cb4", "the octave belongs to the letter");
        assert_eq!(spelled(7, 60), "B#3");
        for key in -7..=7 {
            for pitch in 0..=127 {
                let name = Key { sharps: key }.name(Pitch(pitch));
                let letter = LETTERS[name.degree.rem_euclid(7) as usize];
                let sounds = name.degree.div_euclid(7) * 12 + letter + i32::from(name.alter);
                assert_eq!(sounds, i32::from(pitch));
                assert!(name.alter.abs() <= 2);
            }
        }
    }

    #[test]
    fn every_note_of_a_key_is_written_without_accidentals() {
        for sharps in -7..=7_i8 {
            let key = Key { sharps };
            let tonic = 60 + (i16::from(sharps) * 7).rem_euclid(12);
            let mut bar = Accidentals::new(key);
            for step in [0, 2, 4, 5, 7, 9, 11] {
                let name = key.name(Pitch(tonic + step));
                assert_eq!(bar.sign(name, false), None, "{sharps} {step}");
            }
        }
    }

    #[test]
    fn an_accidental_lasts_for_its_measure_and_octave() {
        let key = Key::default();
        let mut bar = Accidentals::new(key);
        let mut sign = |pitch, tied| bar.sign(key.name(Pitch(pitch)), tied);
        assert_eq!(sign(66, true), None, "tied from the measure before");
        assert_eq!(sign(66, false), Some(1));
        assert_eq!(sign(66, false), None);
        assert_eq!(sign(78, false), Some(1), "another octave");
        assert_eq!(sign(65, false), Some(0));
        assert_eq!(sign(66, false), Some(1));
    }

    #[test]
    fn clefs_suit_the_instrument() {
        let clef = |open: &[i16]| {
            Clef::for_tuning(&Tuning::new(open.iter().map(|p| Pitch(*p)).collect(), 24).unwrap())
        };
        let step = |clef: Clef, pitch| clef.step(Key::default().name(Pitch(pitch)));
        let guitar = clef(&[40, 45, 50, 55, 59, 64]);
        assert_eq!(guitar, Clef::GuitarTreble);
        // The open high E is in the top space, and the low one below three extra lines.
        assert_eq!(step(guitar, 64), 7);
        assert_eq!(step(guitar, 40), -7);
        let bass = clef(&[28, 33, 38, 43]);
        assert_eq!(bass, Clef::LowBass);
        assert_eq!(step(bass, 43), 7);
        assert_eq!(step(bass, 28), -2);
        assert_eq!(clef(&[67, 60, 64, 69]), Clef::Treble);
        assert_eq!(step(Clef::Treble, 64), 0);
        assert_eq!(clef(&[35, 40, 45, 50, 55, 59, 64]), Clef::GuitarTreble);
    }
}
