//! Playable chord shapes with the root as the lowest note, for any tuning.
use std::collections::BTreeSet;

use crate::music::{ChordKind, Fingering, Pitch, Tuning};

/// Frets that one hand covers beyond the first.
const REACH: u16 = 3;
const FINGERS: usize = 4;
/// Strings that are looked at above the one with the root.
const ABOVE: usize = 7;

struct Search<'a> {
    tuning: &'a Tuning,
    root: Pitch,
    kind: ChordKind,
    /// Usable strings from the root up. None is in use by another note.
    strings: Vec<Option<u32>>,
    sounding: &'a BTreeSet<Pitch>,
    /// First fret of the hand.
    low: u16,
    /// Whether the shape has no open strings, so it can move along the neck.
    closed: bool,
    held: Vec<(usize, Fingering, Pitch)>,
    best: Option<(u32, Vec<Fingering>)>,
}

/// The easiest full shape of a chord. Busy strings and pitches that already sound are left alone.
/// The root can be asked for on one string.
pub fn shape(
    tuning: &Tuning,
    root: Pitch,
    kind: ChordKind,
    busy: &BTreeSet<u32>,
    sounding: &BTreeSet<Pitch>,
    on: Option<u32>,
) -> Option<Vec<Fingering>> {
    find(tuning, root, kind, (busy, sounding), on, false)
}

fn find(
    tuning: &Tuning,
    root: Pitch,
    kind: ChordKind,
    (busy, sounding): (&BTreeSet<u32>, &BTreeSet<Pitch>),
    on: Option<u32>,
    closed: bool,
) -> Option<Vec<Fingering>> {
    let open = tuning.open_strings();
    let mut order: Vec<u32> = (0..open.len() as u32).collect();
    order.sort_by_key(|string| open[*string as usize]);
    let mut best = None;
    for (index, &string) in order.iter().enumerate() {
        if on.is_some_and(|on| on != string) {
            continue;
        }
        let Ok(fret) = u16::try_from(root.0 - open[string as usize].0) else {
            continue;
        };
        if fret > tuning.fret_count() || busy.contains(&string) || sounding.contains(&root) {
            continue;
        }
        let strings: Vec<_> = order[index..]
            .iter()
            .take(ABOVE + 1)
            .map(|string| (!busy.contains(string)).then_some(*string))
            .collect();
        // An open root leaves the hand free to go anywhere near the nut.
        let lows = if fret == 0 {
            1..=REACH + 2
        } else {
            fret.saturating_sub(REACH).max(1)..=fret
        };
        for low in lows {
            let mut search = Search {
                tuning,
                root,
                kind,
                strings: strings.clone(),
                sounding,
                low,
                closed,
                held: vec![(0, Fingering { string, fret }, root)],
                best: best.take(),
            };
            search.go(1, 0);
            best = search.best;
        }
    }
    best.map(|(_, shape)| shape)
}

/// Shapes of a chord along the neck: for each place of the root one with open strings and one that
/// can be moved, where they exist. `root` is in semitones above C.
pub fn shapes(tuning: &Tuning, root: u8, kind: ChordKind) -> Vec<Vec<Fingering>> {
    /// Above this fret the same shapes come back an octave higher.
    const HIGHEST_ROOT: u16 = 14;
    let free = BTreeSet::new();
    let mut found: Vec<Vec<Fingering>> = Vec::new();
    for (string, open) in tuning.open_strings().iter().enumerate() {
        for fret in 0..=HIGHEST_ROOT.min(tuning.fret_count()) {
            let pitch = Pitch(open.0.saturating_add(fret as i16));
            if pitch.0.rem_euclid(12) != i16::from(root % 12) {
                continue;
            }
            let on = Some(string as u32);
            let find = |closed| find(tuning, pitch, kind, (&free, &BTreeSet::new()), on, closed);
            let open = find(false).filter(|shape| shape.iter().any(|at| at.fret == 0));
            let closed = (fret > 0).then(|| find(true)).flatten();
            for shape in open.into_iter().chain(closed) {
                if !found.contains(&shape) {
                    found.push(shape);
                }
            }
        }
    }
    let highest = |shape: &[Fingering]| shape.iter().map(|at| at.fret).max();
    found.sort_by_key(|shape| (highest(shape), std::cmp::Reverse(shape.len())));
    found
}

/// Every way to hold these pitches with one hand, from the head of the neck to the body. A muted
/// string inside a shape counts only where no shape goes without one.
pub fn holds(tuning: &Tuning, pitches: &[Pitch], busy: &BTreeSet<u32>) -> Vec<Vec<Fingering>> {
    fn go(
        choices: &[Vec<Fingering>],
        held: &mut Vec<Fingering>,
        found: &mut dyn FnMut(&[Fingering]),
    ) {
        let Some(next) = choices.get(held.len()) else {
            found(held);
            return;
        };
        for at in next {
            let frets = || held.iter().chain([at]).map(|at| at.fret).filter(|f| *f > 0);
            let span = frets().max().unwrap_or(0) - frets().min().unwrap_or(0);
            if span <= REACH && held.iter().all(|other| other.string != at.string) {
                held.push(*at);
                go(choices, held, found);
                held.pop();
            }
        }
    }
    let open = tuning.open_strings();
    let mut order: Vec<u32> = (0..open.len() as u32).collect();
    order.sort_by_key(|string| open[*string as usize]);
    let rank = |string: u32| order.iter().position(|other| *other == string).unwrap_or(0);
    let choices: Vec<Vec<_>> = pitches
        .iter()
        .map(|pitch| {
            super::positions(tuning, *pitch)
                .filter(|at| !busy.contains(&at.string))
                .collect()
        })
        .collect();
    let mut found = Vec::new();
    // More notes than strings can't be held, and trying would take long.
    if pitches.len() <= open.len().min(ABOVE + 1) {
        go(&choices, &mut Vec::new(), &mut |held| {
            let on: Vec<_> = held
                .iter()
                .zip(pitches)
                .map(|(at, pitch)| (rank(at.string), *at, *pitch))
                .collect();
            let strings = || on.iter().map(|(rank, ..)| *rank);
            let width = strings().max().unwrap_or(0) - strings().min().unwrap_or(0) + 1;
            let mut sorted = on.clone();
            sorted.sort_by_key(|(rank, ..)| *rank);
            if fingers(&sorted) <= FINGERS {
                found.push((width - on.len(), held.to_vec()));
            }
        });
    }
    let least = found.iter().map(|(muted, _)| *muted).min().unwrap_or(0);
    let mut found: Vec<_> = found
        .into_iter()
        .filter(|(muted, _)| *muted == least)
        .map(|(_, held)| held)
        .collect();
    found.sort_by_key(|held| neck(held));
    found
}

/// How far up the neck a shape is held.
pub fn neck(held: &[Fingering]) -> (u32, Vec<u16>) {
    let sum = held.iter().map(|at| u32::from(at.fret)).sum();
    (sum, held.iter().map(|at| at.fret).collect())
}

impl Search<'_> {
    fn go(&mut self, index: usize, skipped: u32) {
        self.judge(skipped);
        if self.held.len() >= self.kind.most() {
            return;
        }
        // One muted string inside a shape is still easy to play.
        let gaps = if self.kind == ChordKind::Power {
            0
        } else {
            1 - skipped.min(1)
        };
        for gap in 0..=gaps {
            let index = index + gap as usize;
            let Some(&Some(string)) = self.strings.get(index) else {
                continue;
            };
            let open = self.tuning.open_strings()[string as usize];
            let hand = self.low..=self.low + REACH;
            for fret in std::iter::once(0).chain(hand) {
                let pitch = Pitch(open.0.saturating_add(fret as i16));
                if fret > self.tuning.fret_count()
                    || self.closed && fret == 0
                    || pitch <= self.root
                    || pitch.0 > 127
                    || self.kind.step(self.root, pitch).is_none()
                    || self.sounding.contains(&pitch)
                    || self.held.iter().any(|(_, _, other)| *other == pitch)
                {
                    continue;
                }
                self.held.push((index, Fingering { string, fret }, pitch));
                if fingers(&self.held) <= FINGERS {
                    self.go(index + 1, skipped + gap);
                }
                self.held.pop();
            }
        }
    }

    /// Keeps the shape if it is complete and easier than the best one so far.
    fn judge(&mut self, skipped: u32) {
        let has = |step: u8| {
            let mut steps = self.held.iter();
            steps.any(|(_, _, pitch)| self.kind.step(self.root, *pitch) == Some(step))
        };
        let mut missing = self.kind.steps().iter().filter(|step| !has(**step));
        let mut cost = 0;
        if missing.any(|step| !self.kind.optional(*step)) {
            return;
        }
        if self.kind.steps().iter().any(|step| !has(*step)) {
            cost += 25;
        }
        let frets = || self.held.iter().map(|(_, at, _)| u32::from(at.fret));
        let highest = frets().max().unwrap_or(0);
        let lowest = frets().filter(|fret| *fret > 0).min().unwrap_or(0);
        // A closed shape is as easy anywhere, so there only the grip itself counts.
        cost += if self.closed {
            highest
        } else {
            highest * 10 + frets().sum::<u32>()
        };
        cost += (highest - lowest) * 8
            + fingers(&self.held) as u32 * 4
            + skipped * 60
            + (self.kind.most() - self.held.len()) as u32 * 24;
        // Open strings ring under a hand high on the neck, which rarely is what one wants.
        if lowest > 4 && frets().any(|fret| fret == 0) {
            cost += 40;
        }
        // A stretch around an open string is hard to place, more so if it goes back and forth.
        let mut order = self.held.iter().map(|(_, at, _)| at.fret);
        let fretted: Vec<u16> = order.clone().filter(|fret| *fret > 0).collect();
        let winds = !fretted.is_sorted() && !fretted.is_sorted_by(|a, b| a >= b);
        order.find(|fret| *fret > 0);
        order.rfind(|fret| *fret > 0);
        if highest > lowest + 1 && order.any(|fret| fret == 0) {
            cost += if winds { 45 } else { 25 };
        }
        if self.best.as_ref().is_none_or(|(least, _)| cost < *least) {
            let shape = self.held.iter().map(|(_, at, _)| *at).collect();
            self.best = Some((cost, shape));
        }
    }
}

/// Fingers for a shape. The first one can lie across several strings at the lowest fret.
fn fingers(held: &[(usize, Fingering, Pitch)]) -> usize {
    let fretted = || held.iter().filter(|(_, at, _)| at.fret > 0);
    let Some(lowest) = fretted().map(|(_, at, _)| at.fret).min() else {
        return 0;
    };
    let on: Vec<usize> = fretted()
        .filter(|(_, at, _)| at.fret == lowest)
        .map(|(index, ..)| *index)
        .collect();
    let across = on[0]..=on[on.len() - 1];
    let open = held
        .iter()
        .any(|(index, at, _)| at.fret == 0 && across.contains(index));
    fretted().count() - if open { 0 } else { on.len() - 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chord_has_shapes_all_along_the_neck() {
        let guitar = tuning(&[40, 45, 50, 55, 59, 64]);
        let written = |shape: &Vec<Fingering>| {
            (0..6)
                .map(|string| {
                    let at = shape.iter().find(|at| at.string == string);
                    at.map_or("x".into(), |at| at.fret.to_string())
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        let found: Vec<_> = shapes(&guitar, 9, ChordKind::Minor)
            .iter()
            .map(written)
            .collect();
        assert_eq!(found[0], "x 0 2 2 1 0");
        assert!(found.contains(&"5 7 7 5 5 5".into()), "{found:?}");
        assert!(found.len() >= 4, "{found:?}");
        let major = |root| -> Vec<_> {
            let found = shapes(&guitar, root, ChordKind::Major);
            found.iter().map(written).collect()
        };
        for shape in ["x 3 2 0 1 0", "x 3 5 5 5 3", "8 10 10 9 8 8"] {
            assert!(major(0).contains(&shape.into()), "{:?}", major(0));
        }
        for shape in ["3 2 0 0 0 3", "3 5 5 4 3 3"] {
            assert!(major(7).contains(&shape.into()), "{:?}", major(7));
        }
        for kind in ChordKind::ALL {
            for root in 0..12 {
                assert!(!shapes(&guitar, root, kind).is_empty(), "{root} {kind:?}");
            }
        }
    }

    fn tuning(open: &[i16]) -> Tuning {
        Tuning::new(open.iter().copied().map(Pitch).collect(), 24).unwrap()
    }

    /// A shape as guitarists write it, from the lowest string.
    fn frets(tuning: &Tuning, root: i16, kind: ChordKind) -> String {
        let found = shape(
            tuning,
            Pitch(root),
            kind,
            &BTreeSet::new(),
            &BTreeSet::new(),
            None,
        );
        let Some(found) = found else {
            return "none".into();
        };
        (0..tuning.open_strings().len() as u32)
            .map(|string| {
                let at = found.iter().find(|at| at.string == string);
                at.map_or("x".into(), |at| at.fret.to_string())
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    const STANDARD: [i16; 6] = [40, 45, 50, 55, 59, 64];

    #[test]
    fn common_chords_get_their_common_shapes() {
        let guitar = tuning(&STANDARD);
        for (root, kind, expected) in [
            (40, ChordKind::Major, "0 2 2 1 0 0"),
            (40, ChordKind::Minor, "0 2 2 0 0 0"),
            (45, ChordKind::Major, "x 0 2 2 2 0"),
            (45, ChordKind::Minor, "x 0 2 2 1 0"),
            (48, ChordKind::Major, "x 3 2 0 1 0"),
            (50, ChordKind::Major, "x x 0 2 3 2"),
            (50, ChordKind::Minor, "x x 0 2 3 1"),
            (43, ChordKind::Major, "3 2 0 0 0 3"),
            (41, ChordKind::Major, "1 3 3 2 1 1"),
            (47, ChordKind::Minor, "x 2 4 4 3 2"),
            (40, ChordKind::Power, "0 2 2 x x x"),
            (43, ChordKind::Power, "3 5 5 x x x"),
            (57, ChordKind::Power, "x x x 2 5 5"),
            (45, ChordKind::Seventh, "x 0 2 0 2 0"),
            (43, ChordKind::Seventh, "3 2 0 0 0 1"),
            (43, ChordKind::Minor, "3 5 5 3 3 3"),
            (48, ChordKind::Minor, "x 3 5 5 4 3"),
            (46, ChordKind::Major, "x 1 3 3 3 1"),
        ] {
            assert_eq!(frets(&guitar, root, kind), expected, "{root} {kind:?}");
        }
        assert_eq!(frets(&guitar, 88, ChordKind::Major), "none");
    }

    #[test]
    fn a_power_chord_can_be_held_on_the_low_strings() {
        let guitar = tuning(&STANDARD);
        let free = BTreeSet::new();
        let frets = |shape: Vec<Fingering>| -> Vec<_> {
            shape.iter().map(|at| (at.string, at.fret)).collect()
        };
        let on = |string| {
            let kind = ChordKind::Power;
            shape(&guitar, Pitch(45), kind, &free, &free_pitches(), string).map(frets)
        };
        assert_eq!(on(None).unwrap(), [(1, 0), (2, 2), (3, 2)]);
        assert_eq!(on(Some(0)).unwrap(), [(0, 5), (1, 7), (2, 7)]);
        assert_eq!(on(Some(4)), None, "too low for that string");
        // The same notes, from the head of the neck to the body.
        let pitches = [Pitch(45), Pitch(52), Pitch(57)];
        let found: Vec<_> = holds(&guitar, &pitches, &free)
            .into_iter()
            .map(frets)
            .collect();
        assert_eq!(
            found,
            [vec![(1, 0), (2, 2), (3, 2)], vec![(0, 5), (1, 7), (2, 7)]]
        );
        let busy = BTreeSet::from([0]);
        assert_eq!(holds(&guitar, &pitches, &busy).len(), 1);
    }

    fn free_pitches() -> BTreeSet<Pitch> {
        BTreeSet::new()
    }

    #[test]
    fn every_shape_can_be_played_in_any_tuning() {
        let mut found = 0;
        for open in [
            &STANDARD[..],
            &[38, 45, 50, 55, 59, 64],
            &[35, 40, 45, 50, 55, 59, 64],
            &[38, 45, 50, 54, 57, 62],
            &[28, 33, 38, 43],
            &[67, 60, 64, 69],
        ] {
            let tuning = tuning(open);
            for root in 28..90 {
                for kind in ChordKind::ALL {
                    for busy in [BTreeSet::new(), BTreeSet::from([1, 3])] {
                        let sounding = BTreeSet::from([Pitch(57)]);
                        let Some(shape) = shape(&tuning, Pitch(root), kind, &busy, &sounding, None)
                        else {
                            continue;
                        };
                        found += 1;
                        let pitches: Vec<_> = shape
                            .iter()
                            .map(|at| tuning.pitch_at(*at).unwrap())
                            .collect();
                        assert_eq!(pitches.iter().min(), Some(&Pitch(root)));
                        assert!(pitches.iter().all(|p| kind.step(Pitch(root), *p).is_some()));
                        for step in kind.steps() {
                            assert!(
                                kind.optional(*step)
                                    || pitches
                                        .iter()
                                        .any(|p| kind.step(Pitch(root), *p) == Some(*step))
                            );
                        }
                        assert!(!pitches.contains(&Pitch(57)));
                        let strings: BTreeSet<_> = shape.iter().map(|at| at.string).collect();
                        assert_eq!(strings.len(), shape.len());
                        assert!(strings.is_disjoint(&busy));
                        let frets = || shape.iter().map(|at| at.fret).filter(|fret| *fret > 0);
                        let span = frets().max().unwrap_or(0) - frets().min().unwrap_or(0);
                        assert!(span <= REACH);
                    }
                }
            }
        }
        assert!(found > 1000, "{found}");
    }
}
