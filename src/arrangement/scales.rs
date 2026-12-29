//! Scale positions along the neck, for any tuning.
use crate::music::{Fingering, Scale, Tuning};

/// Frets that the highest string gets. The others go on until the next string takes over.
const HAND: i16 = 5;
/// Strings further apart than this leave a jump in the scale, because no hand reaches it.
const WIDEST: i16 = 7;
/// Frets that a hand can start below its first note.
const BELOW: u16 = 3;

/// The positions of a scale from the head of the neck to the body. Each one rises from the lowest
/// string to the highest without leaving a note out.
///
/// There is one for each note of the scale on the lowest string. Of two notes a semitone apart
/// only the lower one starts a position, because the other would give nearly the same one.
pub fn scale_positions(tuning: &Tuning, scale: Scale) -> Vec<Vec<Fingering>> {
    let open = tuning.open_strings();
    let mut order: Vec<usize> = (0..open.len()).collect();
    order.sort_by_key(|string| open[*string]);
    let Some(&lowest) = order.first() else {
        return Vec::new();
    };
    let degree = |fret: u16| {
        let string = lowest as u32;
        let pitch = tuning.pitch_at(Fingering { string, fret }).ok()?;
        scale.degree(pitch)
    };
    let mut found: Vec<Vec<Fingering>> = Vec::new();
    for first in 0..=tuning.fret_count() {
        let Some(step) = degree(first) else {
            continue;
        };
        let doubled = first == 1 && degree(0).is_some();
        if first > 0 && (doubled || !starts(scale, step)) {
            continue;
        }
        let best = (first.saturating_sub(BELOW)..=first)
            .filter(|low| (*low..first).all(|fret| degree(fret).is_none()))
            .filter_map(|low| hand(tuning, scale, &order, low))
            .min_by_key(|run| effort(run));
        if let Some(run) = best
            && found.last() != Some(&run)
        {
            found.push(run);
        }
    }
    found
}

/// Whether a position starts on this note of the scale.
fn starts(scale: Scale, step: u8) -> bool {
    let below = (step + 11) % 12;
    !scale.kind.steps().contains(&below) || !starts(scale, below)
}

/// The notes under a hand whose first finger is at a fret. None if the neck ends too early.
fn hand(tuning: &Tuning, scale: Scale, order: &[usize], low: u16) -> Option<Vec<Fingering>> {
    let open = tuning.open_strings();
    let mut run = Vec::new();
    for (index, &string) in order.iter().enumerate() {
        let next = order.get(index + 1);
        let frets = next.map_or(HAND, |next| (open[*next].0 - open[string].0).min(WIDEST));
        for fret in (low..).take(frets.max(0) as usize) {
            let position = Fingering {
                string: string as u32,
                fret,
            };
            let step = scale.degree(crate::music::Pitch(open[string].0 + fret as i16));
            if step.is_some() {
                tuning.pitch_at(position).ok()?;
                run.push(position);
            }
        }
    }
    (!run.is_empty()).then_some(run)
}

/// How hard a position is: its width, how unevenly the strings share the notes, and the stretches
/// on single strings.
fn effort(run: &[Fingering]) -> (u16, usize, u16) {
    let strings = || run.chunk_by(|a, b| a.string == b.string);
    let counts = || strings().map(<[_]>::len);
    let (low, high) = span(run);
    (
        high - low,
        counts().max().unwrap_or(0) - counts().min().unwrap_or(0),
        strings().map(|on| on[on.len() - 1].fret - on[0].fret).sum(),
    )
}

/// The lowest and the highest fret.
pub fn span(run: &[Fingering]) -> (u16, u16) {
    let frets = || run.iter().map(|at| at.fret);
    (frets().min().unwrap_or(0), frets().max().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::{Pitch, ScaleKind};

    fn tuning(open: &[i16], frets: u16) -> Tuning {
        Tuning::new(open.iter().copied().map(Pitch).collect(), frets).unwrap()
    }

    /// A position as frets for each string, from the first string of the tuning on.
    fn written(run: &[Fingering]) -> String {
        let strings: Vec<String> = run
            .chunk_by(|a, b| a.string == b.string)
            .map(|on| {
                let frets: Vec<_> = on.iter().map(|at| at.fret.to_string()).collect();
                frets.join(" ")
            })
            .collect();
        strings.join(" | ")
    }

    fn all(tuning: &Tuning, root: u8, kind: ScaleKind) -> Vec<String> {
        let found = scale_positions(tuning, Scale { root, kind });
        found.iter().map(|run| written(run)).collect()
    }

    const STANDARD: [i16; 6] = [40, 45, 50, 55, 59, 64];

    #[test]
    fn a_guitar_gets_the_five_known_patterns() {
        let guitar = tuning(&STANDARD, 24);
        let minor = all(&guitar, 9, ScaleKind::MinorPentatonic);
        assert_eq!(
            minor[..6],
            [
                "0 3 | 0 3 | 0 2 | 0 2 | 1 3 | 0 3",
                "3 5 | 3 5 | 2 5 | 2 5 | 3 5 | 3 5",
                "5 8 | 5 7 | 5 7 | 5 7 | 5 8 | 5 8",
                "8 10 | 7 10 | 7 10 | 7 9 | 8 10 | 8 10",
                "10 12 | 10 12 | 10 12 | 9 12 | 10 13 | 10 12",
                "12 15 | 12 15 | 12 14 | 12 14 | 13 15 | 12 15",
            ]
        );
        let major = all(&guitar, 7, ScaleKind::Major);
        assert_eq!(
            major[..6],
            [
                "0 2 3 | 0 2 3 | 0 2 4 | 0 2 | 0 1 3 | 0 2 3",
                "2 3 5 | 2 3 5 | 2 4 5 | 2 4 5 | 3 5 | 2 3 5",
                "5 7 8 | 5 7 | 4 5 7 | 4 5 7 | 5 7 8 | 5 7 8",
                "7 8 10 | 7 9 10 | 7 9 10 | 7 9 | 7 8 10 | 7 8 10",
                "10 12 | 9 10 12 | 9 10 12 | 9 11 12 | 10 12 13 | 10 12",
                "12 14 15 | 12 14 15 | 12 14 | 11 12 14 | 12 13 15 | 12 14 15",
            ]
        );
        // The blue note adds no position of its own.
        let blues = all(&guitar, 9, ScaleKind::Blues);
        assert_eq!(blues.len(), minor.len());
        assert_eq!(blues[2], "5 8 | 5 6 7 | 5 7 | 5 7 8 | 5 8 | 5 8");
        // The root is an open string here, so the scale has a position at the nut.
        assert!(all(&guitar, 4, ScaleKind::Major)[0].starts_with("0 2 4 |"));
    }

    #[test]
    fn every_position_climbs_the_scale_without_gaps_in_any_tuning() {
        for (open, frets) in [
            (&STANDARD[..], 24),
            (&STANDARD[..], 19),
            (&[38, 45, 50, 55, 59, 64], 24),
            (&[35, 40, 45, 50, 55, 59, 64], 24),
            (&[30, 35, 40, 45, 50, 55, 59, 64], 24),
            (&[38, 43, 50, 55, 59, 62], 22),
            (&[28, 33, 38, 43], 20),
            (&[67, 60, 64, 69], 15),
            (&[43, 50, 57, 64], 20),
            (&[64, 59, 55, 50, 45, 40], 22),
        ] {
            let tuning = tuning(open, frets);
            for kind in ScaleKind::ALL {
                for root in 0..12 {
                    let scale = Scale { root, kind };
                    let found = scale_positions(&tuning, scale);
                    assert!(found.len() >= 3, "{open:?} {root} {kind:?}");
                    for run in &found {
                        let pitches: Vec<_> =
                            run.iter().map(|at| tuning.pitch_at(*at).unwrap()).collect();
                        let (low, high) = (pitches[0].0, pitches[pitches.len() - 1].0);
                        let expected: Vec<_> = (low..=high)
                            .map(Pitch)
                            .filter(|pitch| scale.degree(*pitch).is_some())
                            .collect();
                        assert_eq!(pitches, expected, "{open:?} {root} {kind:?}");
                        let (from, to) = span(run);
                        assert!(to - from < WIDEST as u16, "{open:?} {}", written(run));
                    }
                }
            }
        }
    }

    #[test]
    fn unusual_instruments_are_no_problem() {
        let one = tuning(&[40], 12);
        assert!(!all(&one, 4, ScaleKind::Major).is_empty());
        let far = tuning(&[28, 52], 24);
        assert!(!all(&far, 4, ScaleKind::Major).is_empty());
        let same = tuning(&[40, 40, 52], 24);
        assert!(!all(&same, 4, ScaleKind::Major).is_empty());
        assert!(all(&tuning(&STANDARD, 2), 0, ScaleKind::Major).is_empty());
    }
}
