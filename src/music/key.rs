//! Key signatures. They decide how notes are written, and never how they sound.
use serde::{Deserialize, Serialize};

use super::{Chord, ChordKind};

/// A key signature. C major is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    /// Sharps, or flats below zero.
    pub sharps: i8,
    #[serde(default)]
    pub minor: bool,
}

impl Key {
    pub const MOST: i8 = 7;

    /// A key from a file. Anything beyond seven sharps or flats is not a key.
    pub fn new(sharps: i32, minor: bool) -> Option<Self> {
        let sharps = i8::try_from(sharps).ok()?;
        let key = Self { sharps, minor };
        key.is_valid().then_some(key)
    }

    pub fn is_valid(self) -> bool {
        (-Self::MOST..=Self::MOST).contains(&self.sharps)
    }

    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The note the key is named after, such as F♯ or B♭.
    pub fn tonic(self) -> String {
        named(self.home()).replace('#', "♯").replace('b', "♭")
    }

    /// Fifths from C up to the note the key is named after.
    fn home(self) -> i32 {
        i32::from(self.sharps) + if self.minor { 3 } else { 0 }
    }

    /// The name of a note in this key, such as `Bb`. None if it is not in the key.
    pub fn note(self, class: u8) -> Option<String> {
        let first = i32::from(self.sharps) - 1;
        (first..first + 7)
            .find(|fifth| (fifth * 7).rem_euclid(12) == i32::from(class))
            .map(named)
    }

    /// The chords on each note of the key. A minor key also gets its usual major chord on the
    /// fifth note, which leads back home.
    pub fn chords(self) -> Vec<KeyChord> {
        use ChordKind::{Diminished, Major, Minor};
        let steps: &[_] = if self.minor {
            &[
                ("i", 0, Minor),
                ("ii°", 2, Diminished),
                ("III", 3, Major),
                ("iv", 5, Minor),
                ("v", 7, Minor),
                ("V", 7, Major),
                ("VI", 8, Major),
                ("VII", 10, Major),
            ]
        } else {
            &[
                ("I", 0, Major),
                ("ii", 2, Minor),
                ("iii", 4, Minor),
                ("IV", 5, Major),
                ("V", 7, Major),
                ("vi", 9, Minor),
                ("vii°", 11, Diminished),
            ]
        };
        let home = self.home() * 7;
        steps
            .iter()
            .map(|&(numeral, step, kind)| KeyChord {
                numeral,
                chord: Chord {
                    root: (home + step).rem_euclid(12) as u8,
                    kind,
                },
            })
            .collect()
    }

    pub fn title(self) -> String {
        let mode = if self.minor { "minor" } else { "major" };
        format!("{} {mode}", self.tonic())
    }
}

/// The name of a note by its fifths from C, such as `F#` for 6.
fn named(fifth: i32) -> String {
    let letter = ["C", "D", "E", "F", "G", "A", "B"][(fifth * 4).rem_euclid(7) as usize];
    let sign = match (fifth + 1).div_euclid(7) {
        0 => "",
        1 => "#",
        _ => "b",
    };
    format!("{letter}{sign}")
}

/// A chord of a key and its place there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyChord {
    /// Roman numeral. Small letters are minor.
    pub numeral: &'static str,
    pub chord: Chord,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_of_a_key_use_its_notes_and_names() {
        let chords = |sharps, minor| {
            let key = Key { sharps, minor };
            let all = key.chords().into_iter();
            let all: Vec<_> = all.map(|on| on.chord.symbol_in(key)).collect();
            all.join(" ")
        };
        assert_eq!(chords(0, false), "C Dm Em F G Am Bdim");
        assert_eq!(chords(0, true), "Am Bdim C Dm Em E F G");
        assert_eq!(chords(3, true), "F#m G#dim A Bm C#m C# D E");
        assert_eq!(chords(-5, false), "Db Ebm Fm Gb Ab Bbm Cdim");
        assert_eq!(chords(-6, false), "Gb Abm Bbm Cb Db Ebm Fdim");
        for sharps in -7..=7 {
            for minor in [false, true] {
                let key = Key { sharps, minor };
                for on in key.chords() {
                    let raised = on.numeral == "V" && minor;
                    let steps = on.chord.kind.steps().iter();
                    let mut notes = steps.map(|step| (on.chord.root + step) % 12);
                    assert!(raised || notes.all(|note| key.note(note).is_some()));
                }
            }
        }
    }

    #[test]
    fn keys_have_their_usual_names() {
        let name = |sharps, minor| Key { sharps, minor }.title();
        assert_eq!(name(0, false), "C major");
        assert_eq!(name(0, true), "A minor");
        assert_eq!(name(1, true), "E minor");
        assert_eq!(name(4, true), "C♯ minor");
        assert_eq!(name(-1, true), "D minor");
        assert_eq!(name(-3, false), "E♭ major");
        assert_eq!(name(7, false), "C♯ major");
        assert_eq!(name(7, true), "A♯ minor");
        assert_eq!(name(-7, false), "C♭ major");
        assert_eq!(name(-7, true), "A♭ minor");
        assert_eq!(Key::new(8, false), None);
        assert_eq!(Key::new(300, false), None);
    }
}
