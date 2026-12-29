//! Which chord or interval some notes make.
use super::{Chord, ChordKind, Key, Pitch, Scale};

/// A chord found in some notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Named {
    pub chord: Chord,
    /// The lowest note, in semitones above C.
    pub bass: u8,
}

impl Named {
    /// The chord these notes make. Octaves and repeated notes make no difference. If two names
    /// fit, the one whose root is the lowest note wins, such as Am7 and C6.
    pub fn find(pitches: &[Pitch]) -> Option<Self> {
        let bass = class(*pitches.iter().min()?);
        let mut held: Vec<u8> = pitches.iter().map(|pitch| class(*pitch)).collect();
        held.sort_unstable();
        held.dedup();
        let mut found = Vec::new();
        for (order, kind) in ChordKind::ALL.into_iter().enumerate() {
            for &root in &held {
                let steps = || held.iter().map(|note| (note + 12 - root) % 12);
                if !steps().all(|step| kind.steps().contains(&step)) {
                    continue;
                }
                let mut missing = kind
                    .steps()
                    .iter()
                    .filter(|step| !steps().any(|held| held == **step));
                if missing.clone().all(|step| kind.optional(*step)) {
                    let whole = missing.next().is_none();
                    let chord = Chord { root, kind };
                    found.push(((!whole, root != bass, order), Self { chord, bass }));
                }
            }
        }
        let best = found.into_iter().min_by_key(|(rank, _)| *rank);
        best.map(|(_, named)| named)
    }

    /// The symbol, with the lowest note if it is not the root, such as `Am7/G`.
    pub fn symbol(self, key: Key) -> String {
        let symbol = self.chord.symbol_in(key);
        if self.bass == self.chord.root {
            return symbol;
        }
        let step = (self.bass + 12 - self.chord.root) % 12;
        let names = self.chord.names(Some(key));
        let bass = names.into_iter().find(|(at, _)| *at == step);
        bass.map_or(symbol.clone(), |(_, name)| format!("{symbol}/{name}"))
    }
}

/// The distance between two notes, such as `Perfect fifth`.
pub fn interval(a: Pitch, b: Pitch) -> String {
    const NAMES: [&str; 25] = [
        "Unison",
        "Minor second",
        "Major second",
        "Minor third",
        "Major third",
        "Perfect fourth",
        "Tritone",
        "Perfect fifth",
        "Minor sixth",
        "Major sixth",
        "Minor seventh",
        "Major seventh",
        "Octave",
        "Minor ninth",
        "Major ninth",
        "Minor tenth",
        "Major tenth",
        "Perfect eleventh",
        "Octave and tritone",
        "Perfect twelfth",
        "Minor thirteenth",
        "Major thirteenth",
        "Minor fourteenth",
        "Major fourteenth",
        "Two octaves",
    ];
    let semitones = usize::from(a.0.abs_diff(b.0));
    if let Some(name) = NAMES.get(semitones) {
        return (*name).into();
    }
    let octaves = semitones / 12;
    match semitones % 12 {
        0 => format!("{octaves} octaves"),
        rest => format!("{octaves} octaves and {}", NAMES[rest].to_lowercase()),
    }
}

/// The names of the notes from the lowest up, each one once.
pub fn note_names(pitches: &[Pitch], key: Key) -> Vec<String> {
    let mut pitches = pitches.to_vec();
    pitches.sort_unstable();
    let mut names = Vec::new();
    let chord = Named::find(&pitches).map(|named| named.chord);
    let members = chord.map(|chord| (chord.root, chord.names(Some(key))));
    for note in pitches.into_iter().map(class) {
        let member = members.as_ref().and_then(|(root, names)| {
            let step = (note + 12 - root) % 12;
            names.iter().find(|(at, _)| *at == step)
        });
        let name = member
            .map(|(_, name)| name.clone())
            .or_else(|| key.note(note))
            .unwrap_or_else(|| Scale::ROOTS[usize::from(note)].into());
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

fn class(pitch: Pitch) -> u8 {
    pitch.0.rem_euclid(12) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(pitches: &[i16]) -> Option<String> {
        let pitches: Vec<_> = pitches.iter().copied().map(Pitch).collect();
        Named::find(&pitches).map(|named| named.symbol(Key::default()))
    }

    #[test]
    fn chords_are_named_from_their_notes() {
        for (pitches, expected) in [
            // Open shapes with doubled notes.
            (&[40, 47, 52, 56, 59, 64][..], "E"),
            (&[45, 52, 57, 60, 64], "Am"),
            (&[43, 47, 50, 55, 59, 65], "G7"),
            // The lowest note decides between names, and an inversion shows it.
            (&[45, 48, 52, 55], "Am7"),
            (&[48, 52, 55, 57], "C6"),
            (&[52, 55, 57, 60], "Am7/E"),
            (&[52, 60, 67], "C/E"),
            (&[48, 50, 55], "Csus2"),
            (&[55, 60, 62], "Gsus4"),
            (&[40, 47], "E5"),
            (&[47, 52], "E5/B"),
            // Without its fifth.
            (&[48, 52, 58], "C7"),
            (&[47, 50, 53, 57], "Bm7b5"),
            (&[47, 50, 53, 56], "Bdim7"),
        ] {
            assert_eq!(name(pitches).as_deref(), Some(expected), "{pitches:?}");
        }
        for pitches in [&[][..], &[40], &[40, 52], &[40, 44], &[48, 49, 50]] {
            assert_eq!(name(pitches), None, "{pitches:?}");
        }
        for root in 0..12 {
            for kind in ChordKind::ALL {
                let notes = kind.steps().iter();
                let notes: Vec<_> = notes.map(|step| 48 + root + i16::from(*step)).collect();
                let chord = Chord {
                    root: root as u8,
                    kind,
                };
                assert_eq!(name(&notes), Some(chord.symbol_in(Key::default())));
            }
        }
    }

    #[test]
    fn names_follow_the_key() {
        let flats = Key::new(-5, false).unwrap();
        let find = |pitches: &[i16]| {
            let pitches: Vec<_> = pitches.iter().copied().map(Pitch).collect();
            let chord = Named::find(&pitches).map(|named| named.symbol(flats));
            (chord, note_names(&pitches, flats).join(" "))
        };
        assert_eq!(find(&[42, 46, 49]), (Some("Gb".into()), "Gb Bb Db".into()));
        assert_eq!(
            find(&[46, 51, 54]),
            (Some("Ebm/Bb".into()), "Bb Eb Gb".into())
        );
        assert_eq!(find(&[42, 46]), (None, "Gb Bb".into()));
        // Notes outside the key and without a chord have their usual names.
        assert_eq!(find(&[40, 41]), (None, "E F".into()));
    }

    #[test]
    fn intervals_have_names_at_any_distance() {
        let between = |a, b| interval(Pitch(a), Pitch(b));
        assert_eq!(between(40, 40), "Unison");
        assert_eq!(between(40, 47), "Perfect fifth");
        assert_eq!(between(47, 40), "Perfect fifth");
        assert_eq!(between(40, 46), "Tritone");
        assert_eq!(between(40, 52), "Octave");
        assert_eq!(between(40, 56), "Major tenth");
        assert_eq!(between(40, 64), "Two octaves");
        assert_eq!(between(40, 68), "2 octaves and major third");
        assert_eq!(between(40, 76), "3 octaves");
    }
}
