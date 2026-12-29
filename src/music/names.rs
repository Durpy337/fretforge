//! Names of chords and scales: how their notes are written, and how typed names are read.
use super::{ChordKind, Key, Scale, ScaleKind};

const LETTERS: [(char, i16); 7] = [
    ('C', 0),
    ('D', 2),
    ('E', 4),
    ('F', 5),
    ('G', 7),
    ('A', 9),
    ('B', 11),
];

/// A chord type on a root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    /// Semitones above C, from 0 to 11.
    pub root: u8,
    pub kind: ChordKind,
}

impl Chord {
    /// The names of its notes, from the root up. A ninth comes last.
    pub fn notes(self) -> Vec<String> {
        self.names(None).into_iter().map(|(_, name)| name).collect()
    }

    /// The names of its notes. A root that belongs to the key is written like there.
    pub fn notes_in(self, key: Key) -> Vec<String> {
        let names = self.names(Some(key)).into_iter();
        names.map(|(_, name)| name).collect()
    }

    /// Semitones above the root and the name of each note.
    pub(super) fn names(self, key: Option<Key>) -> Vec<(u8, String)> {
        let mut members = self.kind.members();
        if self.kind.steps().len() > 3
            && let Some(ninth) = members.iter().position(|(step, _)| *step == 2)
        {
            let ninth = members.remove(ninth);
            members.push(ninth);
        }
        let root = key.and_then(|key| key.note(self.root));
        let steps = members.iter().map(|(step, _)| *step);
        steps
            .zip(spell(self.root, &members, root.as_deref()))
            .collect()
    }

    /// The short name, such as `F#m7`.
    pub fn symbol(self) -> String {
        format!("{}{}", self.notes()[0], self.kind.symbol())
    }

    /// The short name as it is written in a key, such as `Gb` in D flat major.
    pub fn symbol_in(self, key: Key) -> String {
        format!("{}{}", self.notes_in(key)[0], self.kind.symbol())
    }

    /// Reads a name such as `Am7`, `F# sus4` or `minor 7`. The root is optional.
    pub fn parse(text: &str) -> Option<(Option<u8>, ChordKind)> {
        parse(text, chord_kind)
    }
}

impl Scale {
    /// The names of its notes, from the root up.
    pub fn notes(self) -> Vec<String> {
        spell(self.root, &self.kind.members(), None)
    }

    /// The name with the root as musicians write it, such as `Bb major`.
    pub fn title(self) -> String {
        format!("{} {}", self.notes()[0], self.kind.name().to_lowercase())
    }

    /// Reads a name such as `A minor pentatonic` or `dorian`. The root is optional.
    pub fn parse(text: &str) -> Option<(Option<u8>, ScaleKind)> {
        parse(text, scale_kind)
    }
}

/// Writes notes with one letter for each degree. Of the two names of a black key, the root gets
/// the one that needs fewer sharps and flats in total, unless its name is given.
fn spell(root: u8, members: &[(u8, u8)], name: Option<&str>) -> Vec<String> {
    let sign = |letter: usize, step: u8| {
        (i16::from(root) + i16::from(step) - LETTERS[letter % 7].1 + 6).rem_euclid(12) - 6
    };
    let place = |start: usize, degree: u8| start + usize::from(degree) - 1;
    let given = name.and_then(|name| name.chars().next());
    let given = given.and_then(|name| LETTERS.iter().position(|(letter, _)| *letter == name));
    let fewest = (0..7)
        .filter(|start| sign(*start, 0).abs() <= 1)
        .min_by_key(|start| {
            let signs = members
                .iter()
                .map(|(step, degree)| sign(place(*start, *degree), *step).abs());
            // Sharps win a tie.
            (signs.sum::<i16>(), sign(*start, 0) < 0)
        })
        .unwrap_or(0);
    let start = given.unwrap_or(fewest);
    members
        .iter()
        .map(|(step, degree)| {
            let letter = place(start, *degree);
            let sign = sign(letter, *step);
            let mark = if sign < 0 { "b" } else { "#" };
            let mark = mark.repeat(usize::from(sign.unsigned_abs()));
            format!("{}{mark}", LETTERS[letter % 7].0)
        })
        .collect()
}

/// Splits a name into root and type. A word such as `dorian` is a type, not a D.
fn parse<K>(text: &str, kind: impl Fn(&str) -> Option<K>) -> Option<(Option<u8>, K)> {
    let text = text.trim();
    let mut letters = text.chars();
    let first = letters.next()?.to_ascii_uppercase();
    let rooted = LETTERS
        .iter()
        .find(|(letter, _)| *letter == first)
        .and_then(|(_, pitch)| {
            let rest = letters.as_str();
            let (sign, rest) = match rest.chars().next() {
                Some('#' | '♯') => (1, rest),
                Some('b' | '♭') => (-1, rest),
                _ => (0, rest),
            };
            let rest = if sign == 0 {
                rest
            } else {
                rest.trim_start_matches(['#', '♯', 'b', '♭'])
            };
            Some((Some((pitch + sign).rem_euclid(12) as u8), kind(rest)?))
        });
    rooted.or_else(|| Some((None, kind(text)?)))
}

fn chord_kind(text: &str) -> Option<ChordKind> {
    // A capital M alone means major.
    let mut long = String::new();
    let mut letters = text.chars().filter(|c| !" ()-_".contains(*c)).peekable();
    if text.trim_start().starts_with('-') {
        long.push('m');
    }
    while let Some(letter) = letters.next() {
        let word = letters.peek().is_some_and(char::is_ascii_alphabetic);
        match letter {
            'M' if !word => long.push_str("maj"),
            'Δ' | '△' => long.push_str("maj"),
            '°' => long.push_str("dim"),
            'ø' => long.push_str("m7b5"),
            '+' => long.push_str("aug"),
            '♭' => long.push('b'),
            _ => long.extend(letter.to_lowercase()),
        }
    }
    for (word, short) in [
        ("diminished", "dim"),
        ("dominant", ""),
        ("augmented", "aug"),
        ("suspended", "sus"),
        ("major", "maj"),
        ("minor", "m"),
        ("min", "m"),
        ("seventh", "7"),
        ("7th", "7"),
        ("ninth", "9"),
        ("9th", "9"),
        ("sixth", "6"),
        ("6th", "6"),
        ("chord", ""),
    ] {
        long = long.replace(word, short);
    }
    Some(match long.as_str() {
        "5" | "power" => ChordKind::Power,
        "" | "maj" => ChordKind::Major,
        "m" => ChordKind::Minor,
        "7" | "dom7" => ChordKind::Seventh,
        "maj7" => ChordKind::MajorSeventh,
        "m7" => ChordKind::MinorSeventh,
        "sus2" => ChordKind::Sus2,
        "sus4" | "sus" => ChordKind::Sus4,
        "dim" => ChordKind::Diminished,
        "aug" => ChordKind::Augmented,
        "add9" | "add2" => ChordKind::Add9,
        "dim7" => ChordKind::DiminishedSeventh,
        "6" | "maj6" => ChordKind::Sixth,
        "m6" => ChordKind::MinorSixth,
        "9" => ChordKind::Ninth,
        "m9" => ChordKind::MinorNinth,
        "maj9" => ChordKind::MajorNinth,
        "7sus4" | "7sus" => ChordKind::SeventhSus4,
        "m7b5" | "halfdim" | "halfdim7" => ChordKind::HalfDiminished,
        _ => return None,
    })
}

fn scale_kind(text: &str) -> Option<ScaleKind> {
    let plain = |text: &str| {
        let text = text.to_lowercase().replace("scale", "");
        text.replace([' ', '-', '_'], "")
    };
    let name = plain(text);
    Some(match name.as_str() {
        "" | "maj" | "ionian" => ScaleKind::Major,
        "m" | "min" | "aeolian" | "naturalminor" => ScaleKind::Minor,
        "pentatonic" | "minpentatonic" | "mpentatonic" => ScaleKind::MinorPentatonic,
        "majpentatonic" => ScaleKind::MajorPentatonic,
        _ => ScaleKind::ALL
            .into_iter()
            .find(|kind| plain(kind.name()) == name)
            .or_else(|| {
                let mut kinds = ScaleKind::ALL.into_iter();
                kinds.find(|kind| name.len() > 2 && plain(kind.name()).starts_with(&name))
            })?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_have_the_names_musicians_use() {
        let chord = |root, kind| Chord { root, kind }.notes().join(" ");
        assert_eq!(chord(9, ChordKind::MinorSeventh), "A C E G");
        assert_eq!(chord(10, ChordKind::Major), "Bb D F");
        assert_eq!(chord(6, ChordKind::Minor), "F# A C#");
        assert_eq!(chord(3, ChordKind::Major), "Eb G Bb");
        assert_eq!(chord(0, ChordKind::Ninth), "C E G Bb D");
        assert_eq!(chord(11, ChordKind::HalfDiminished), "B D F A");
        assert_eq!(chord(11, ChordKind::DiminishedSeventh), "B D F Ab");
        assert_eq!(chord(5, ChordKind::Power), "F C");
        let scale = |root, kind| Scale { root, kind }.notes().join(" ");
        assert_eq!(scale(5, ScaleKind::Major), "F G A Bb C D E");
        assert_eq!(scale(9, ScaleKind::MinorPentatonic), "A C D E G");
        assert_eq!(scale(9, ScaleKind::Blues), "A C D Eb E G");
        assert_eq!(scale(4, ScaleKind::PhrygianDominant), "E F G# A B C D");
        let title = Scale {
            root: 10,
            kind: ScaleKind::Major,
        };
        assert_eq!(title.title(), "Bb major");
        // Every member has its own pitch and at most a double sharp or flat.
        for root in 0..12 {
            for kind in ChordKind::ALL {
                let chord = Chord { root, kind };
                assert_eq!(chord.notes().len(), kind.steps().len());
                assert!(chord.notes().iter().all(|name| name.chars().count() <= 3));
                assert_eq!(
                    Chord::parse(&chord.symbol()),
                    Some((Some(root), kind)),
                    "{}",
                    chord.symbol()
                );
            }
            for kind in ScaleKind::ALL {
                let scale = Scale { root, kind };
                assert_eq!(Scale::parse(&scale.title()), Some((Some(root), kind)));
            }
        }
    }

    #[test]
    fn typed_names_are_understood() {
        for (text, root, kind) in [
            ("Am7", Some(9), ChordKind::MinorSeventh),
            ("am7", Some(9), ChordKind::MinorSeventh),
            ("CM7", Some(0), ChordKind::MajorSeventh),
            ("C major 7", Some(0), ChordKind::MajorSeventh),
            ("F#sus4", Some(6), ChordKind::Sus4),
            ("f# sus", Some(6), ChordKind::Sus4),
            ("Bb", Some(10), ChordKind::Major),
            ("bb minor", Some(10), ChordKind::Minor),
            ("b", Some(11), ChordKind::Major),
            ("E5", Some(4), ChordKind::Power),
            ("G dominant 7", Some(7), ChordKind::Seventh),
            ("D diminished", Some(2), ChordKind::Diminished),
            ("diminished", None, ChordKind::Diminished),
            ("aug", None, ChordKind::Augmented),
            ("add9", None, ChordKind::Add9),
            ("Bm7b5", Some(11), ChordKind::HalfDiminished),
            ("Bø", Some(11), ChordKind::HalfDiminished),
            ("minor 7", None, ChordKind::MinorSeventh),
        ] {
            assert_eq!(Chord::parse(text), Some((root, kind)), "{text}");
        }
        for text in ["", "H", "Cx", "A minor pentatonic", "C##q"] {
            assert_eq!(Chord::parse(text), None, "{text}");
        }
        for (text, root, kind) in [
            ("A minor pentatonic", Some(9), ScaleKind::MinorPentatonic),
            ("a pentatonic", Some(9), ScaleKind::MinorPentatonic),
            ("dorian", None, ScaleKind::Dorian),
            ("D dorian", Some(2), ScaleKind::Dorian),
            ("blues", None, ScaleKind::Blues),
            ("Eb mixo", Some(3), ScaleKind::Mixolydian),
            ("C#", Some(1), ScaleKind::Major),
        ] {
            assert_eq!(Scale::parse(text), Some((root, kind)), "{text}");
        }
        assert_eq!(Scale::parse("Am7"), None);
    }
}
