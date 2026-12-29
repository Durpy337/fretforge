//! Key signatures. They decide how notes are written, and never how they sound.
use serde::{Deserialize, Serialize};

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
        let fifth = i32::from(self.sharps) + if self.minor { 3 } else { 0 };
        let letter = ["C", "D", "E", "F", "G", "A", "B"][(fifth * 4).rem_euclid(7) as usize];
        let sign = match (fifth + 1).div_euclid(7) {
            0 => "",
            1 => "♯",
            _ => "♭",
        };
        format!("{letter}{sign}")
    }

    pub fn title(self) -> String {
        let mode = if self.minor { "minor" } else { "major" };
        format!("{} {mode}", self.tonic())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
