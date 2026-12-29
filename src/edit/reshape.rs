//! Piano roll tools that write or reshape several notes at once.
use std::collections::{BTreeMap, BTreeSet};

use uuid::Uuid;

use super::{
    BUSY, EditError, History, Length, Place, Result, View, fail, note_mut,
    notes::{writable, write},
    roll::{self, Block, Move, blocks, chosen, near, spot, timed, whole},
    starts,
};
use crate::{
    arrangement,
    music::{Articulation, ChordKind, Fingering, Pitch, Tick},
    project::Project,
};

/// Notes this close together start as one chord. Played chords are never exact.
const TOGETHER: Tick = 20;

/// Where a row of notes from one time to another starts. Taken places are left out.
pub fn row(blocks: &[Block], from: Tick, to: Tick, ticks: u32, pitch: Pitch) -> Vec<Tick> {
    let ticks = Tick::from(ticks.max(1));
    let first = if to < from {
        from - ((from - to).div_ceil(ticks) * ticks).min(from / ticks * ticks)
    } else {
        from
    };
    let last = from.max(to);
    (0..)
        .map(|index| first + index * ticks)
        .take_while(|start| *start <= last)
        .filter(|start| {
            !blocks.iter().any(|block| {
                block.pitch == pitch && block.written.0 < start + ticks && block.written.1 > *start
            })
        })
        .collect()
}

/// The shape a chord would get here, with the root as its lowest note. Notes that sound at the
/// same time keep their strings. A string asked for the root is used where it can hold the chord.
pub fn chord_shape(
    project: &Project,
    view: View,
    blocks: &[Block],
    (from, to): (Tick, Tick),
    root: Pitch,
    kind: ChordKind,
    on: Option<u32>,
) -> Result<Vec<Fingering>> {
    let tuning = view.tuning(project)?;
    let (busy, sounding) = taken(blocks, (from, to));
    let find = |on| arrangement::shape(tuning, root, kind, &busy, &sounding, on);
    if let Some(shape) = on.and_then(|on| find(Some(on))).or_else(|| find(None)) {
        return Ok(shape);
    }
    let free = BTreeSet::new();
    if arrangement::shape(tuning, root, kind, &free, &BTreeSet::new(), None).is_some() {
        fail("The chord doesn't fit beside the notes that are playing there.")
    } else {
        fail(&format!(
            "No playable shape for this chord starts on {root}. Try a lower root."
        ))
    }
}

/// The strings that can hold the root of a chord here, from the lowest one up.
pub fn chord_strings(
    project: &Project,
    view: View,
    blocks: &[Block],
    span: (Tick, Tick),
    root: Pitch,
    kind: ChordKind,
) -> Result<Vec<u32>> {
    let tuning = view.tuning(project)?;
    let (busy, sounding) = taken(blocks, span);
    let mut strings: Vec<u32> = (0..tuning.open_strings().len() as u32)
        .filter(|on| arrangement::shape(tuning, root, kind, &busy, &sounding, Some(*on)).is_some())
        .collect();
    strings.sort_by_key(|string| tuning.open_strings()[*string as usize]);
    Ok(strings)
}

/// Strings and pitches of the notes that sound in a stretch of time.
fn taken(blocks: &[Block], (from, to): (Tick, Tick)) -> (BTreeSet<u32>, BTreeSet<Pitch>) {
    let near = || {
        blocks
            .iter()
            .filter(|block| block.written.0 < to && block.written.1 > from)
    };
    let strings = near().filter_map(|block| block.position);
    (
        strings.map(|position| position.string).collect(),
        near().map(|block| block.pitch).collect(),
    )
}

/// Marks that belong to the whole length of a note, not to its start or end.
fn lasts(mark: &Articulation) -> bool {
    matches!(
        mark,
        Articulation::Vibrato
            | Articulation::MeasuredVibrato(_)
            | Articulation::Harmonic { .. }
            | Articulation::HarmonicTechnique { .. }
            | Articulation::TremoloPicking { .. }
            | Articulation::AmplitudeTremolo { .. }
            | Articulation::PalmMute
            | Articulation::DeadNote
            | Articulation::GhostNote
            | Articulation::LetRing
    )
}

fn put_shape(
    project: &mut Project,
    view: View,
    span: (Tick, Tick),
    shape: &[Fingering],
) -> Result<Vec<Uuid>> {
    let starts = starts(&project.song);
    let new = shape
        .iter()
        .map(|&position| {
            let pitch = view.tuning(project)?.pitch_at(position);
            let pitch = pitch.map_err(|error| EditError(error.to_string()))?;
            let note = roll::plain_note(view.track(project)?, &starts, span.0, pitch);
            Ok((span, note, Some(position)))
        })
        .collect::<Result<_>>()?;
    roll::put(project, view, new)
}

impl<L> History<L> {
    /// Writes a row of equal notes and returns their first parts.
    pub fn paint(
        &mut self,
        project: &mut Project,
        view: View,
        at: &[Tick],
        ticks: u32,
        pitch: Pitch,
    ) -> Result<Vec<Uuid>> {
        let Some(first) = at.first() else {
            return Ok(Vec::new());
        };
        let starts = starts(&project.song);
        self.run(project, "Paint notes", spot(&starts, *first), |project| {
            let end = *starts.last().unwrap_or(&0);
            let track = view.track(project)?;
            let new = at
                .iter()
                .map(|&at| {
                    let note = roll::plain_note(track, &starts, at, pitch);
                    (roll::span(at, ticks, end), note, None)
                })
                .collect();
            roll::put(project, view, new)
        })
    }

    /// Writes a chord in a playable shape and returns its notes from the lowest string up.
    pub fn stamp(
        &mut self,
        project: &mut Project,
        view: View,
        at: Tick,
        ticks: u32,
        (root, on): (Pitch, Option<u32>),
        kind: ChordKind,
    ) -> Result<Vec<Uuid>> {
        let starts = starts(&project.song);
        let span = roll::span(at, ticks, *starts.last().unwrap_or(&0));
        let blocks = blocks(project, view);
        let shape = chord_shape(project, view, &blocks, span, root, kind, on)?;
        self.run(project, "Write chord", spot(&starts, at), |project| {
            put_shape(project, view, span, &shape)
        })
    }

    /// Writes a chord in a given shape, in place of the notes that start at the same time.
    pub fn stamp_shape(
        &mut self,
        project: &mut Project,
        view: View,
        at: Tick,
        ticks: u32,
        shape: &[Fingering],
    ) -> Result<Vec<Uuid>> {
        let starts = starts(&project.song);
        let span = roll::span(at, ticks, *starts.last().unwrap_or(&0));
        self.run(project, "Insert chord", spot(&starts, at), |project| {
            let (old, rest): (Vec<_>, Vec<_>) = blocks(project, view)
                .into_iter()
                .partition(|block| block.start == at);
            let (busy, _) = taken(&rest, span);
            if shape.iter().any(|at| busy.contains(&at.string)) {
                return fail("The chord doesn't fit beside the notes that are playing there.");
            }
            if !old.is_empty() {
                roll::erase(project, view, old)?;
            }
            put_shape(project, view, span, shape)
        })
    }

    /// Writes single notes one after another, in place of the notes that start in that stretch.
    /// Notes that cross a barline are tied. Returns the place after them.
    pub fn write_run(
        &mut self,
        project: &mut Project,
        view: View,
        place: Place,
        run: &[Fingering],
        length: Length,
    ) -> Result<Place> {
        writable(view.track(project)?)?;
        let starts = starts(&project.song);
        let measure = starts.get(place.measure as usize).copied().unwrap_or(0);
        let at = measure + Tick::from(place.offset);
        // Whole triplets read better than the tied parts they would become otherwise.
        let group = Tick::from(length.ticks()) * 3;
        let whole = length.triplet
            && (0..run.len().div_ceil(3)).all(|index| {
                let from = at + group * index as Tick;
                let next = starts.iter().find(|start| **start > from);
                next.is_some_and(|next| from + group <= *next)
            });
        self.place_run(
            project,
            view,
            (at, length.ticks()),
            run,
            whole.then_some(length),
        )
        .map_err(|error| match error.0.as_str() {
            // The tab has no grid to choose.
            roll::MISFIT => EditError(
                "The notes don't line up with the measure here. Start on a beat, or choose \
                     another note length."
                    .into(),
            ),
            _ => error,
        })?;
        let after = at + Tick::from(length.ticks()) * run.len() as Tick;
        let end = *starts.last().unwrap_or(&0);
        Ok(if after < end {
            roll::place_at(&starts, after)
        } else {
            place
        })
    }

    /// Like `write_run`, from any time on the piano roll. Returns the new notes.
    pub fn stamp_run(
        &mut self,
        project: &mut Project,
        view: View,
        at: Tick,
        ticks: u32,
        run: &[Fingering],
    ) -> Result<Vec<Uuid>> {
        self.place_run(project, view, (at, ticks), run, None)
    }

    fn place_run(
        &mut self,
        project: &mut Project,
        view: View,
        (at, ticks): (Tick, u32),
        run: &[Fingering],
        triplets: Option<Length>,
    ) -> Result<Vec<Uuid>> {
        let starts = starts(&project.song);
        let end = *starts.last().unwrap_or(&0);
        let ticks = Tick::from(ticks.max(1));
        let to = at + ticks * run.len() as Tick;
        if to > end {
            let bar = starts
                .windows(2)
                .last()
                .map_or(1920, |last| last[1] - last[0]);
            let more = (to - end).div_ceil(bar.max(1));
            return fail(&if more == 1 {
                "These notes need one more measure. Add it at the end of the song first.".into()
            } else {
                format!(
                    "These notes need {more} more measures. Add them at the end of the song first."
                )
            });
        }
        self.run(project, "Insert scale", spot(&starts, at), |project| {
            let (old, rest): (Vec<_>, Vec<_>) = blocks(project, view)
                .into_iter()
                .partition(|block| (at..to).contains(&block.start));
            if !old.is_empty() {
                roll::erase(project, view, old)?;
            }
            let mut ids = Vec::new();
            let mut new = Vec::new();
            for (index, &position) in run.iter().enumerate() {
                let from = at + ticks * index as Tick;
                let span = (from, from + ticks);
                if taken(&rest, span).0.contains(&position.string) {
                    return fail(BUSY);
                }
                if let Some(length) = triplets {
                    let place = roll::place_at(&starts, from);
                    ids.push(write(project, view, place, position, length)?);
                    continue;
                }
                let pitch = view.tuning(project)?.pitch_at(position);
                let pitch = pitch.map_err(|error| EditError(error.to_string()))?;
                let note = roll::plain_note(view.track(project)?, &starts, at, pitch);
                new.push((span, note, Some(position)));
            }
            ids.extend(roll::put(project, view, new)?);
            Ok(ids)
        })
    }

    /// Holds the same notes elsewhere on the neck. Notes that start together move as one shape. Up
    /// means higher strings and lower frets, as for a single note.
    pub fn move_shape(
        &mut self,
        project: &mut Project,
        view: View,
        ids: &[Uuid],
        up: bool,
    ) -> Result<()> {
        let chosen = chosen(project, view, ids)?;
        let place = near(project, &chosen);
        let mut chords = BTreeMap::<Tick, Vec<Block>>::new();
        for block in chosen {
            chords.entry(block.start).or_default().push(block);
        }
        self.run(project, "Change fingering", place, |project| {
            let mut moved = false;
            for chord in chords.values() {
                let own: BTreeSet<Uuid> = chord.iter().map(Block::id).collect();
                let others: Vec<_> = blocks(project, view)
                    .into_iter()
                    .filter(|block| !own.contains(&block.id()))
                    .collect();
                let mut busy = BTreeSet::new();
                for block in chord {
                    busy.extend(taken(&others, block.written).0);
                }
                let pitches: Vec<_> = chord.iter().map(|block| block.pitch).collect();
                let holds = arrangement::holds(view.tuning(project)?, &pitches, &busy);
                let now: Option<Vec<_>> = chord.iter().map(|block| block.position).collect();
                let next = match now.map(|now| arrangement::neck(&now)) {
                    Some(now) if up => holds.iter().rfind(|held| arrangement::neck(held) < now),
                    Some(now) => holds.iter().find(|held| arrangement::neck(held) > now),
                    None => holds.first(),
                };
                let Some(next) = next else {
                    continue;
                };
                moved = true;
                for (block, position) in chord.iter().zip(next) {
                    for id in &block.ids {
                        view.set_fingering(project, *id, *position)?;
                    }
                    if block.spare && view.arrangement.is_none() {
                        let spare = view.track_mut(project)?.spare.iter_mut();
                        for item in spare.filter(|item| item.note.id == block.id()) {
                            item.note.fingering = Some(*position);
                        }
                    }
                }
            }
            if moved {
                Ok(())
            } else if up {
                fail("These notes can't be played any closer to the nut.")
            } else {
                fail("These notes can't be played any higher up the neck.")
            }
        })
    }

    /// Cuts a note in two and returns both.
    pub fn slice(
        &mut self,
        project: &mut Project,
        view: View,
        id: Uuid,
        at: Tick,
    ) -> Result<Vec<Uuid>> {
        let blocks = timed(chosen(project, view, &[id])?)?;
        let block = blocks[0].clone();
        let (from, to) = block.written;
        if at <= from || at >= to {
            return fail("The cut has to be inside the note. A finer grid gives more places.");
        }
        self.run(project, "Slice note", near(project, &blocks), |project| {
            let Some(note) = whole(view.track(project)?, &block) else {
                return fail("That note no longer exists.");
            };
            let mut second = note;
            second.id = Uuid::new_v4();
            (second.tie_to, second.fingering) = (None, None);
            second
                .articulations
                .retain(|mark| lasts(mark) || roll::leaves(mark));
            let position = block.position.filter(|_| !block.spare);
            let first = Move {
                span: (from, at),
                pitch: block.pitch,
                block,
            };
            roll::replace_at(project, view, vec![first], true)?;
            // What leads out of the note now stands on the second half.
            drop_leaving(project, view, id)?;
            let new = roll::put(project, view, vec![((at, to), second, position)])?;
            Ok(vec![id, new[0]])
        })
    }

    /// Joins notes of the same pitch that follow each other. Returns the notes that are left.
    pub fn glue(&mut self, project: &mut Project, view: View, ids: &[Uuid]) -> Result<Vec<Uuid>> {
        let picked = timed(chosen(project, view, ids)?)?;
        let mut groups: Vec<Vec<Block>> = Vec::new();
        let mut open: BTreeMap<Pitch, usize> = BTreeMap::new();
        // An unselected note in between keeps its neighbors apart.
        for block in blocks(project, view).into_iter().filter(|b| !b.grace) {
            if !picked.iter().any(|other| other.id() == block.id()) {
                open.remove(&block.pitch);
            } else if let Some(group) = open.get(&block.pitch) {
                groups[*group].push(block);
            } else {
                open.insert(block.pitch, groups.len());
                groups.push(vec![block]);
            }
        }
        if groups.iter().all(|group| group.len() < 2) {
            return fail("Select two or more notes of the same pitch that follow each other.");
        }
        let left = groups.iter().map(|group| group[0].id()).collect();
        self.run(project, "Glue notes", near(project, &picked), |project| {
            for group in groups.into_iter().filter(|group| group.len() > 1) {
                let head = group[0].clone();
                let id = head.id();
                let end = group.iter().map(|block| block.written.1).max();
                let tail = group.iter().max_by_key(|block| block.written.1);
                let leaving: Vec<_> = tail
                    .and_then(|block| whole(view.track(project).ok()?, block))
                    .into_iter()
                    .flat_map(|note| note.articulations)
                    .filter(roll::leaves)
                    .collect();
                roll::erase(project, view, group[1..].to_vec())?;
                drop_leaving(project, view, id)?;
                let joined = Move {
                    span: (head.written.0, end.unwrap_or(head.written.1)),
                    pitch: head.pitch,
                    block: head,
                };
                roll::replace_at(project, view, vec![joined], true)?;
                // Marks that no longer fit are dropped with the other broken links.
                let last = chosen(project, view, &[id])?.remove(0);
                if let Some(note) = last
                    .ids
                    .last()
                    .and_then(|id| note_mut(view.track_mut(project).ok()?, *id))
                {
                    note.articulations.extend(leaving);
                }
            }
            Ok(left)
        })
    }

    /// Ends each note where the next selected one starts. A single note reaches to the next
    /// note of the part.
    pub fn connect(&mut self, project: &mut Project, view: View, ids: &[Uuid]) -> Result<()> {
        let picked = timed(chosen(project, view, ids)?)?;
        let mut onsets: Vec<Tick> = if picked.len() == 1 {
            blocks(project, view)
                .iter()
                .filter(|block| !block.grace)
                .map(|block| block.written.0)
                .collect()
        } else {
            picked.iter().map(|block| block.written.0).collect()
        };
        onsets.sort_unstable();
        let next = |from: Tick| {
            let index = onsets.partition_point(|onset| *onset < from + TOGETHER);
            onsets.get(index).copied()
        };
        if picked.iter().all(|block| next(block.written.0).is_none()) {
            return fail("There is no later note to connect to.");
        }
        self.run(project, "Quick legato", near(project, &picked), |project| {
            let end = *starts(&project.song).last().unwrap_or(&0);
            let moves = picked
                .iter()
                .map(|block| {
                    let (from, to) = block.written;
                    let mut to = next(from).unwrap_or(to);
                    if from < end {
                        to = to.min(end);
                    }
                    Move {
                        span: (from, to),
                        pitch: block.pitch,
                        block: block.clone(),
                    }
                })
                .collect();
            roll::replace_at(project, view, moves, true)
        })
    }
}

/// Takes away the marks that lead out of a note.
fn drop_leaving(project: &mut Project, view: View, id: Uuid) -> Result<()> {
    let block = chosen(project, view, &[id])?.remove(0);
    let track = view.track_mut(project)?;
    for id in &block.ids {
        if let Some(note) = note_mut(track, *id) {
            note.articulations.retain(|mark| !roll::leaves(mark));
        }
    }
    if let Some(spare) = track.spare.iter_mut().find(|spare| spare.note.id == id) {
        spare.note.articulations.retain(|mark| !roll::leaves(mark));
    }
    Ok(())
}
