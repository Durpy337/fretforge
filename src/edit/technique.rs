//! Playing techniques on notes: legato, slides, bends, vibrato, mutes, harmonics and more.
use std::collections::{BTreeSet, HashMap};

use uuid::Uuid;

use super::{
    EditError, History, Place, Result, View, event_notes, fail, find_note, note_mut, notes, starts,
};
use crate::{
    music::{
        Articulation, BarKind, BendKind, Direction, EventKind, HarmonicKind, Note, Pitch,
        PitchCurve, PitchPoint, Tick, Track, TransitionTechnique, VibratoSpec, VibratoWidth,
    },
    project::Project,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BendShape {
    Bend,
    BendRelease,
    PreBend,
    PreBendRelease,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bend {
    pub cents: i16,
    pub shape: BendShape,
}

impl Bend {
    pub const FULL: Self = Self {
        cents: 200,
        shape: BendShape::Bend,
    };

    fn mark(self, duration: Tick) -> Articulation {
        let quarter = duration / 4;
        let (kind, points) = match self.shape {
            BendShape::Bend => (BendKind::Bend, vec![(0, 0), (duration / 2, self.cents)]),
            BendShape::BendRelease => (
                BendKind::Bend,
                vec![
                    (0, 0),
                    (quarter, self.cents),
                    (quarter * 2, self.cents),
                    (quarter * 3, 0),
                ],
            ),
            BendShape::PreBend => (BendKind::PreBend, vec![(0, self.cents)]),
            BendShape::PreBendRelease => (
                BendKind::Release,
                vec![(0, self.cents), (quarter, self.cents), (quarter * 3, 0)],
            ),
        };
        Articulation::StringBend {
            kind,
            curve: curve(&points),
        }
    }
}

/// The bend on a note, as close as the choices here come to it.
pub fn bend(note: &Note) -> Option<Bend> {
    note.articulations.iter().find_map(|mark| match mark {
        Articulation::Bend { cents } => Some(Bend {
            cents: *cents,
            shape: BendShape::Bend,
        }),
        Articulation::StringBend { curve, .. } => {
            let peak = curve.0.iter().map(|point| point.cents).max()?;
            let released = curve.0.last()?.cents < peak;
            Some(Bend {
                cents: peak,
                shape: match (curve.0.first()?.cents > 0, released) {
                    (false, false) => BendShape::Bend,
                    (false, true) => BendShape::BendRelease,
                    (true, false) => BendShape::PreBend,
                    (true, true) => BendShape::PreBendRelease,
                },
            })
        }
        _ => None,
    })
}

fn curve(points: &[(Tick, i16)]) -> PitchCurve {
    PitchCurve(
        points
            .iter()
            .map(|&(offset_ticks, cents)| PitchPoint {
                offset_ticks,
                cents,
            })
            .collect(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Technique {
    /// A hammer-on or pull-off, whichever fits the next note.
    Legato,
    Slide {
        /// Pick the next note too.
        picked: bool,
    },
    SlideIn(Direction),
    SlideOut(Direction),
    /// Sets a bend, or removes any bend.
    Bend(Option<Bend>),
    Vibrato(VibratoWidth),
    PalmMute,
    LetRing,
    Dead,
    Harmonic(HarmonicKind),
    Ghost,
    Accent,
    Staccato,
    TremoloPicking,
    Tapping,
    /// A short dip with the whammy bar.
    Dip,
    DiveBomb,
}

impl Technique {
    pub fn name(self) -> &'static str {
        match self {
            Self::Legato => "Hammer-on / pull-off",
            Self::Slide { .. } | Self::SlideIn(_) | Self::SlideOut(_) => "Slide",
            Self::Bend(_) => "Bend",
            Self::Vibrato(_) => "Vibrato",
            Self::PalmMute => "Palm mute",
            Self::LetRing => "Let ring",
            Self::Dead => "Dead note",
            Self::Harmonic(_) => "Harmonic",
            Self::Ghost => "Ghost note",
            Self::Accent => "Accent",
            Self::Staccato => "Staccato",
            Self::TremoloPicking => "Tremolo picking",
            Self::Tapping => "Tapping",
            Self::Dip | Self::DiveBomb => "Whammy bar",
        }
    }

    /// Whether a mark is this technique.
    fn is(self, mark: &Articulation) -> bool {
        use Articulation as A;
        use TransitionTechnique as T;
        match (self, mark) {
            (Self::Legato, A::HammerOn | A::PullOff) => true,
            (Self::Legato, A::Transition { technique, .. }) => {
                matches!(technique, T::HammerOn | T::PullOff)
            }
            (Self::Slide { picked: true }, A::Slide) => true,
            (Self::Slide { picked }, A::Transition { technique, .. }) => {
                *technique
                    == if picked {
                        T::ShiftSlide
                    } else {
                        T::LegatoSlide
                    }
            }
            (Self::SlideIn(a), A::SlideIn { direction })
            | (Self::SlideOut(a), A::SlideOut { direction }) => a == *direction,
            (Self::Bend(_), _) => self.replaces(mark),
            (Self::Vibrato(width), A::MeasuredVibrato(spec)) => width == spec.width,
            (Self::Vibrato(width), A::Vibrato) => width == VibratoWidth::Narrow,
            (Self::Harmonic(a), A::HarmonicTechnique { kind, .. }) => a == *kind,
            (Self::Harmonic(kind), A::Harmonic { artificial }) => {
                kind == if *artificial {
                    HarmonicKind::Artificial
                } else {
                    HarmonicKind::Natural
                }
            }
            (Self::Dip, A::TremoloBar { kind, .. }) => *kind == BarKind::Whammy,
            (Self::DiveBomb, A::TremoloBar { kind, .. }) => *kind == BarKind::DiveBomb,
            (
                Self::Legato
                | Self::Slide { .. }
                | Self::SlideIn(_)
                | Self::SlideOut(_)
                | Self::Vibrato(_)
                | Self::Harmonic(_),
                _,
            ) => false,
            _ => self.replaces(mark),
        }
    }

    /// Whether a mark makes way for this technique.
    fn replaces(self, mark: &Articulation) -> bool {
        use Articulation as A;
        match self {
            Self::Legato | Self::Slide { .. } | Self::SlideOut(_) => matches!(
                mark,
                A::HammerOn | A::PullOff | A::Slide | A::Transition { .. } | A::SlideOut { .. }
            ),
            Self::SlideIn(_) => matches!(mark, A::SlideIn { .. }),
            Self::Bend(_) => matches!(mark, A::Bend { .. } | A::StringBend { .. }),
            Self::Vibrato(_) => matches!(mark, A::Vibrato | A::MeasuredVibrato(_)),
            Self::PalmMute => *mark == A::PalmMute,
            Self::LetRing => *mark == A::LetRing,
            Self::Dead => *mark == A::DeadNote,
            Self::Harmonic(_) => {
                matches!(mark, A::Harmonic { .. } | A::HarmonicTechnique { .. })
            }
            Self::Ghost => *mark == A::GhostNote,
            Self::Accent => *mark == A::Accent,
            Self::Staccato => *mark == A::Staccato,
            Self::TremoloPicking => matches!(mark, A::TremoloPicking { .. }),
            Self::Tapping => *mark == A::Tapping,
            Self::Dip | Self::DiveBomb => matches!(mark, A::TremoloBar { .. }),
        }
    }

    /// The mark for a note of this duration. Links to the next note are made elsewhere.
    fn mark(self, duration: Tick) -> Option<Articulation> {
        use Articulation as A;
        Some(match self {
            Self::Legato | Self::Slide { .. } | Self::Bend(None) => return None,
            Self::SlideIn(direction) => A::SlideIn { direction },
            Self::SlideOut(direction) => A::SlideOut { direction },
            Self::Bend(Some(bend)) => bend.mark(duration),
            // The same depths and speed that imported Guitar Pro files get.
            Self::Vibrato(width) => A::MeasuredVibrato(VibratoSpec {
                width,
                depth_cents: if width == VibratoWidth::Wide { 50 } else { 25 },
                period_ticks: 100,
            }),
            Self::PalmMute => A::PalmMute,
            Self::LetRing => A::LetRing,
            Self::Dead => A::DeadNote,
            Self::Harmonic(kind) => A::HarmonicTechnique {
                kind,
                touch_fret: None,
            },
            Self::Ghost => A::GhostNote,
            Self::Accent => A::Accent,
            Self::Staccato => A::Staccato,
            Self::TremoloPicking => A::TremoloPicking {
                subdivision_ticks: (duration / 2).clamp(1, 60) as u32,
            },
            Self::Tapping => A::Tapping,
            Self::Dip => A::TremoloBar {
                kind: BarKind::Whammy,
                curve: curve(&[(0, 0), (duration / 4, -200), (duration / 2, 0)]),
            },
            Self::DiveBomb => A::TremoloBar {
                kind: BarKind::DiveBomb,
                curve: curve(&[(0, 0), (duration, -1200)]),
            },
        })
    }

    /// Whether it leads out of the end of a note. On tied notes that is the last part.
    pub fn leaves(self) -> bool {
        matches!(self, Self::Legato | Self::Slide { .. } | Self::SlideOut(_))
    }

    /// The bar and the picking hand act on every string of a chord.
    fn whole_beat(self) -> bool {
        matches!(self, Self::TremoloPicking | Self::Dip | Self::DiveBomb)
    }
}

pub fn has(note: &Note, technique: Technique) -> bool {
    note.articulations.iter().any(|mark| technique.is(mark))
}

/// The notes a technique is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick<'a> {
    Note(Uuid),
    Notes(&'a [Uuid]),
    /// Every note that starts between two places, both included.
    Range(Place, Place),
}

impl Pick<'_> {
    pub(super) fn notes(self, track: &Track) -> Result<BTreeSet<Uuid>> {
        let ids = match self {
            Self::Note(id) => find_note(track, id).map(|_| id).into_iter().collect(),
            Self::Notes(ids) => ids
                .iter()
                .copied()
                .filter(|id| find_note(track, *id).is_some())
                .collect(),
            Self::Range(from, to) => notes::notes_between(track, from, to),
        };
        if ids.is_empty() {
            return fail("Select a note first.");
        }
        Ok(ids)
    }
}

/// The next note on the same string for each note that has one right after it.
fn followers(
    project: &Project,
    view: View,
    ids: &BTreeSet<Uuid>,
) -> Result<HashMap<Uuid, (Uuid, Pitch)>> {
    let track = view.track(project)?;
    let starts = starts(&project.song);
    let all = || {
        track.events.iter().flat_map(|event| {
            let start = starts[event.measure as usize] + Tick::from(event.offset_ticks);
            event_notes(event).iter().filter_map(move |note| {
                let string = view.fingering(project, note)?.string;
                Some((event, start, string, note))
            })
        })
    };
    let onsets: HashMap<_, _> = all()
        .map(|(event, start, string, note)| ((event.voice, start, string), (note.id, note.pitch)))
        .collect();
    Ok(all()
        .filter(|(.., note)| ids.contains(&note.id))
        .filter_map(|(event, start, string, note)| {
            let end = start + Tick::from(event.duration_ticks);
            Some((note.id, *onsets.get(&(event.voice, end, string))?))
        })
        .collect())
}

fn link(
    project: &mut Project,
    view: View,
    pick: Pick,
    ids: BTreeSet<Uuid>,
    technique: Technique,
) -> Result<()> {
    let next = followers(project, view, &ids)?;
    let track = view.track_mut(project)?;
    let pitch = |id| find_note(track, id).map(|(_, note)| note.pitch);
    let marked = |id: &Uuid| find_note(track, *id).is_some_and(|(_, note)| has(note, technique));
    let range = match pick {
        Pick::Note(_) => false,
        Pick::Notes(ids) => ids.len() > 1,
        Pick::Range(..) => true,
    };
    // Within a selection, only notes inside it are joined.
    let joined: Vec<_> = ids
        .iter()
        .filter_map(|id| {
            let (target, to) = *next.get(id)?;
            let from = pitch(*id)?;
            (from != to && (!range || ids.contains(&target))).then_some((*id, target, from < to))
        })
        .collect();
    let remove = if joined.is_empty() {
        ids.iter().any(marked)
    } else {
        joined.iter().all(|(id, ..)| marked(id))
    };
    if !remove && joined.is_empty() {
        let same = ids.iter().any(|id| next.contains_key(id));
        return fail(if range {
            "No two selected notes follow each other on one string with different frets."
        } else if same {
            "The next note on this string has the same fret."
        } else {
            "There is no note right after this one on the same string."
        });
    }
    if remove {
        for id in ids {
            if let Some(note) = note_mut(track, id) {
                note.articulations.retain(|mark| !technique.is(mark));
            }
        }
        return Ok(());
    }
    for (id, target, up) in joined {
        if let Some(note) = note_mut(track, id) {
            note.articulations.retain(|mark| !technique.replaces(mark));
            note.articulations.push(Articulation::Transition {
                technique: match technique {
                    Technique::Slide { picked: true } => TransitionTechnique::ShiftSlide,
                    Technique::Slide { picked: false } => TransitionTechnique::LegatoSlide,
                    _ if up => TransitionTechnique::HammerOn,
                    _ => TransitionTechnique::PullOff,
                },
                target,
            });
        }
    }
    Ok(())
}

/// After a pitch changes, a hammer-on can become a pull-off, or lead nowhere.
pub(super) fn relink(track: &mut Track, changed: &[Uuid]) {
    use TransitionTechnique as T;
    let pitches: HashMap<Uuid, Pitch> = track
        .events
        .iter()
        .flat_map(event_notes)
        .map(|note| (note.id, note.pitch))
        .collect();
    let notes = track
        .events
        .iter_mut()
        .filter_map(|event| match &mut event.kind {
            EventKind::Chord(notes) => Some(notes),
            EventKind::Rest => None,
        });
    for note in notes.flatten() {
        let (own, from) = (changed.contains(&note.id), note.pitch);
        note.articulations.retain_mut(|mark| {
            let Articulation::Transition { technique, target } = mark else {
                return true;
            };
            let Some(to) = pitches
                .get(target)
                .filter(|_| own || changed.contains(target))
            else {
                return true;
            };
            if matches!(technique, T::HammerOn | T::PullOff) {
                *technique = if from < *to { T::HammerOn } else { T::PullOff };
            }
            from != *to
        });
    }
}

impl<L> History<L> {
    /// Adds a technique, or takes it away when every chosen note already has it. A bend is
    /// always set as given.
    pub fn technique(
        &mut self,
        project: &mut Project,
        view: View,
        place: Place,
        pick: Pick,
        technique: Technique,
    ) -> Result<()> {
        self.run(project, technique.name(), place, |project| {
            let track = view.track_mut(project)?;
            let mut ids = pick.notes(track)?;
            if matches!(technique, Technique::Legato | Technique::Slide { .. }) {
                return link(project, view, pick, ids, technique);
            }
            if technique.whole_beat() {
                ids = track
                    .events
                    .iter()
                    .map(event_notes)
                    .filter(|notes| notes.iter().any(|note| ids.contains(&note.id)))
                    .flatten()
                    .map(|note| note.id)
                    .collect();
            }
            let bend = matches!(technique, Technique::Bend(_));
            let remove = !bend
                && ids
                    .iter()
                    .all(|id| find_note(track, *id).is_some_and(|(_, note)| has(note, technique)));
            for id in ids {
                let duration = find_note(track, id).map_or(0, |(event, _)| event.duration_ticks);
                if duration < 4 {
                    return Err(EditError("This note is too short for that.".into()));
                }
                let mark = technique.mark(duration.into()).filter(|_| !remove);
                if let Some(note) = note_mut(track, id) {
                    note.articulations.retain(|old| !technique.replaces(old));
                    note.articulations.extend(mark);
                }
            }
            Ok(())
        })
    }
}
