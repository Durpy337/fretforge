//! Undo and redo. A step stores only what changed, so long songs stay cheap to edit.
use std::collections::VecDeque;

use uuid::Uuid;

use super::{
    EditError, Place, Result, Shift, keys, measures::Change, repair, repair_markers, starts,
};
use crate::{
    music::{
        ArticulationSpan, ChannelPerformance, Event, Fingering, Measure, Scale, Song, SpareNote,
        Tempo, Tick, Track, Tuplet,
    },
    project::{Arrangement, Project},
    recording::Recording,
};

const MAX_STEPS: usize = 500;
/// Stored events across all steps.
const MAX_WEIGHT: usize = 400_000;

/// Per-song settings that name places in the score, such as loops and bookmarks.
pub trait Local: Clone + PartialEq {
    fn shift(&mut self, shift: &Shift);
}

impl Local for () {
    fn shift(&mut self, _: &Shift) {}
}

/// The result of an undo or redo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Applied {
    pub label: &'static str,
    /// Where the change was made.
    pub place: Place,
}

/// The run of a list that differs between two versions.
struct Delta<T> {
    at: usize,
    old: Vec<T>,
    new: Vec<T>,
}

impl<T: Clone + PartialEq> Delta<T> {
    fn between(old: &[T], new: &[T]) -> Self {
        let at = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let tail = old[at..]
            .iter()
            .rev()
            .zip(new[at..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        Self {
            at,
            old: old[at..old.len() - tail].to_vec(),
            new: new[at..new.len() - tail].to_vec(),
        }
    }

    fn is_empty(&self) -> bool {
        self.old.is_empty() && self.new.is_empty()
    }

    fn weight(&self) -> usize {
        self.old.len() + self.new.len()
    }

    /// Swaps one version for the other. Fails if the list no longer holds the expected version.
    fn apply(&self, list: &mut Vec<T>, undo: bool) -> Option<()> {
        let (from, to) = if undo {
            (&self.new, &self.old)
        } else {
            (&self.old, &self.new)
        };
        let range = self.at..self.at + from.len();
        if list.get(range.clone())? != from.as_slice() {
            return None;
        }
        list.splice(range, to.iter().cloned());
        Some(())
    }
}

struct TrackDelta {
    id: Uuid,
    events: Delta<Event>,
    spans: Delta<ArticulationSpan>,
    tuplets: Delta<Tuplet>,
    spare: Delta<SpareNote>,
    performance: Option<[Option<ChannelPerformance>; 2]>,
}

impl TrackDelta {
    fn between(old: &Track, new: &Track) -> Self {
        Self {
            id: old.id,
            events: Delta::between(&old.events, &new.events),
            spans: Delta::between(&old.articulation_spans, &new.articulation_spans),
            tuplets: Delta::between(&old.tuplets, &new.tuplets),
            spare: Delta::between(&old.spare, &new.spare),
            performance: (old.performance != new.performance)
                .then(|| [old.performance.clone(), new.performance.clone()]),
        }
    }

    fn is_empty(&self) -> bool {
        self.events.is_empty()
            && self.spans.is_empty()
            && self.tuplets.is_empty()
            && self.spare.is_empty()
            && self.performance.is_none()
    }

    fn weight(&self) -> usize {
        let lanes = self.performance.iter().flatten().flatten();
        self.events.weight()
            + self.spans.weight()
            + self.tuplets.weight()
            + self.spare.weight()
            + lanes.map(|lane| lane.events.len()).sum::<usize>()
    }
}

struct Step<L> {
    label: &'static str,
    place: Place,
    measures: Delta<Measure>,
    tempos: Delta<Tempo>,
    scale: [Option<Scale>; 2],
    tracks: Vec<TrackDelta>,
    /// Arrangement, note, and its position before and after.
    fingerings: Vec<(Uuid, Uuid, [Option<Fingering>; 2])>,
    recordings: Vec<[Recording; 2]>,
    /// How places moved, with the local settings around it.
    shift: Option<(Change, [L; 2])>,
}

/// The parts of a project that editing can change. Embedded audio stays out of it.
struct Snapshot {
    song: Song,
    arrangements: Vec<Arrangement>,
    recordings: Vec<Recording>,
}

impl Snapshot {
    fn of(project: &Project) -> Self {
        Self {
            song: project.song.clone(),
            arrangements: project.arrangements.clone(),
            recordings: project.recordings.clone(),
        }
    }

    fn restore(self, project: &mut Project) {
        project.song = self.song;
        project.arrangements = self.arrangements;
        project.recordings = self.recordings;
    }
}

impl<L> Step<L> {
    fn between(label: &'static str, place: Place, old: &Snapshot, new: &Project) -> Self {
        let mut fingerings = Vec::new();
        for (old, new) in old.arrangements.iter().zip(&new.arrangements) {
            let ids: std::collections::BTreeSet<_> =
                old.fingerings.keys().chain(new.fingerings.keys()).collect();
            for note in ids {
                let pair = [
                    old.fingerings.get(note).copied(),
                    new.fingerings.get(note).copied(),
                ];
                if pair[0] != pair[1] {
                    fingerings.push((old.id, *note, pair));
                }
            }
        }
        Self {
            label,
            place,
            measures: Delta::between(&old.song.measures, &new.song.measures),
            tempos: Delta::between(&old.song.tempos, &new.song.tempos),
            scale: [old.song.scale, new.song.scale],
            tracks: old
                .song
                .tracks
                .iter()
                .zip(&new.song.tracks)
                .map(|(old, new)| TrackDelta::between(old, new))
                .filter(|delta| !delta.is_empty())
                .collect(),
            fingerings,
            recordings: old
                .recordings
                .iter()
                .zip(&new.recordings)
                .filter(|(old, new)| old != new)
                .map(|(old, new)| [old.clone(), new.clone()])
                .collect(),
            shift: None,
        }
    }

    fn is_empty(&self) -> bool {
        self.measures.is_empty()
            && self.tempos.is_empty()
            && self.scale[0] == self.scale[1]
            && self.tracks.is_empty()
            && self.fingerings.is_empty()
            && self.recordings.is_empty()
    }

    fn weight(&self) -> usize {
        self.tracks.iter().map(TrackDelta::weight).sum::<usize>()
            + self.measures.weight()
            + self.fingerings.len()
    }

    fn apply(&self, project: &mut Project, undo: bool) -> Option<()> {
        let (from, to) = if undo { (1, 0) } else { (0, 1) };
        self.measures.apply(&mut project.song.measures, undo)?;
        self.tempos.apply(&mut project.song.tempos, undo)?;
        if self.scale[0] != self.scale[1] {
            project.song.scale = self.scale[to];
        }
        for delta in &self.tracks {
            let track = project.song.tracks.iter_mut().find(|t| t.id == delta.id)?;
            delta.events.apply(&mut track.events, undo)?;
            delta.spans.apply(&mut track.articulation_spans, undo)?;
            delta.tuplets.apply(&mut track.tuplets, undo)?;
            delta.spare.apply(&mut track.spare, undo)?;
            if let Some(lanes) = &delta.performance {
                track.performance.clone_from(&lanes[to]);
            }
        }
        for (id, note, pair) in &self.fingerings {
            let item = project
                .arrangements
                .iter_mut()
                .find(|item| item.id == *id)?;
            if item.fingerings.get(note).copied() != pair[from] {
                return None;
            }
            match pair[to] {
                Some(position) => item.fingerings.insert(*note, position),
                None => item.fingerings.remove(note),
            };
        }
        for pair in &self.recordings {
            let item = project
                .recordings
                .iter_mut()
                .find(|item| item.id == pair[from].id)?;
            if *item != pair[from] {
                return None;
            }
            item.clone_from(&pair[to]);
        }
        Some(())
    }
}

/// Undo and redo for one open song.
pub struct History<L = ()> {
    undo: VecDeque<Step<L>>,
    redo: Vec<Step<L>>,
    changes: u64,
}

impl<L> Default for History<L> {
    fn default() -> Self {
        Self {
            undo: VecDeque::new(),
            redo: Vec::new(),
            changes: 0,
        }
    }
}

impl<L> History<L> {
    pub fn undo_label(&self) -> Option<&'static str> {
        self.undo.back().map(|step| step.label)
    }

    /// Counts every change to the project, including undo and redo.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    pub fn redo_label(&self) -> Option<&'static str> {
        self.redo.last().map(|step| step.label)
    }

    /// Makes one change. If anything about the result is wrong, the project stays as it was.
    pub(super) fn run<T>(
        &mut self,
        project: &mut Project,
        label: &'static str,
        place: Place,
        action: impl FnOnce(&mut Project) -> Result<T>,
    ) -> Result<T> {
        if place.measure as usize >= project.song.measures.len() {
            return Err(EditError("That measure is outside the song.".into()));
        }
        let before = Snapshot::of(project);
        let result = action(project).and_then(|value| {
            keys::forget_moved(&before.song, &mut project.song);
            repair(project)?;
            repair_markers(&before.song, project);
            project.validate()?;
            Ok(value)
        });
        match result {
            Ok(value) => {
                let step = Step::between(label, place, &before, project);
                if !step.is_empty() {
                    self.push(step);
                }
                Ok(value)
            }
            Err(error) => {
                before.restore(project);
                Err(error)
            }
        }
    }

    fn push(&mut self, step: Step<L>) {
        self.changes += 1;
        self.redo.clear();
        self.undo.push_back(step);
        let mut weight: usize = self.undo.iter().map(Step::weight).sum();
        while self.undo.len() > MAX_STEPS || (weight > MAX_WEIGHT && self.undo.len() > 1) {
            if let Some(old) = self.undo.pop_front() {
                weight -= old.weight();
            }
        }
    }
}

impl<L: Local> History<L> {
    /// Like `run`, for edits that move places in the song. Local settings move along.
    pub(super) fn run_shift(
        &mut self,
        project: &mut Project,
        local: &mut L,
        (label, measure, change): (&'static str, u32, Change),
        action: impl FnOnce(&mut Project) -> Result<()>,
    ) -> Result<()> {
        let old = project.song.clone();
        let near = measure.min(old.measures.len().saturating_sub(1) as u32);
        let changes = self.changes;
        self.run(project, label, Place::new(near, 0), action)?;
        if self.changes == changes {
            return Ok(());
        }
        let before = local.clone();
        local.shift(&Shift::new(&old, &project.song, change));
        if let Some(step) = self.undo.back_mut() {
            step.shift = Some((change, [before, local.clone()]));
        }
        Ok(())
    }

    /// Sets the tempo from a place on, up to the next tempo change.
    pub fn set_tempo(&mut self, project: &mut Project, tick: Tick, milli_bpm: u32) -> Result<()> {
        let mut tempos = project.song.tempos.clone();
        tempos.retain(|tempo| tempo.tick != tick);
        let at = tempos.partition_point(|tempo| tempo.tick < tick);
        // Without a change in speed there is nothing to mark.
        if at == 0 || tempos[at - 1].milli_bpm != milli_bpm {
            tempos.insert(at, Tempo { tick, milli_bpm });
        }
        self.set_tempos(project, tempos, tick)
    }

    /// Sets the tempo from `tick` up to `end`, where the tempo from before continues.
    pub fn set_tempo_between(
        &mut self,
        project: &mut Project,
        (tick, end): (Tick, Tick),
        milli_bpm: u32,
    ) -> Result<()> {
        let mut tempos = project.song.tempos.clone();
        let after = tempos.iter().rfind(|tempo| tempo.tick <= end).copied();
        tempos.retain(|tempo| tempo.tick < tick || tempo.tick > end);
        let at = tempos.partition_point(|tempo| tempo.tick < tick);
        let song_end = starts(&project.song).last().copied().unwrap_or(0);
        if let Some(after) = after.filter(|after| end < song_end && after.milli_bpm != milli_bpm) {
            tempos.insert(at, Tempo { tick: end, ..after });
        }
        if at == 0 || tempos[at - 1].milli_bpm != milli_bpm {
            tempos.insert(at, Tempo { tick, milli_bpm });
        }
        self.set_tempos(project, tempos, tick)
    }

    /// Replaces the whole tempo map.
    pub fn set_tempos(
        &mut self,
        project: &mut Project,
        tempos: Vec<Tempo>,
        near: Tick,
    ) -> Result<()> {
        let starts = starts(&project.song);
        let measure = starts
            .partition_point(|start| *start <= near)
            .saturating_sub(1)
            .min(project.song.measures.len().saturating_sub(1));
        let place = Place::new(measure as u32, 0);
        self.run(project, "Change tempo", place, |project| {
            project.song.tempos = tempos;
            Ok(())
        })
    }

    /// Sets the scale that Composer shows as a guide.
    pub fn set_scale(
        &mut self,
        project: &mut Project,
        near: Place,
        scale: Option<Scale>,
    ) -> Result<()> {
        self.run(project, "Change scale", near, |project| {
            project.song.scale = scale;
            Ok(())
        })
    }

    pub fn undo(&mut self, project: &mut Project, local: &mut L) -> Result<Option<Applied>> {
        let Some(mut step) = self.undo.pop_back() else {
            return Ok(None);
        };
        let applied = self.travel(&mut step, project, local, true)?;
        self.redo.push(step);
        Ok(Some(applied))
    }

    pub fn redo(&mut self, project: &mut Project, local: &mut L) -> Result<Option<Applied>> {
        let Some(mut step) = self.redo.pop() else {
            return Ok(None);
        };
        let applied = self.travel(&mut step, project, local, false)?;
        self.undo.push_back(step);
        Ok(Some(applied))
    }

    fn travel(
        &mut self,
        step: &mut Step<L>,
        project: &mut Project,
        local: &mut L,
        undo: bool,
    ) -> Result<Applied> {
        let before = Snapshot::of(project);
        let applied = step.apply(project, undo);
        // An arrangement saved after this step can place notes that are now gone. The step
        // remembers those positions, so going the other way brings them back.
        for (id, note, position) in super::drop_stale_positions(project) {
            let pair = if undo {
                [None, Some(position)]
            } else {
                [Some(position), None]
            };
            step.fingerings.push((id, note, pair));
        }
        if applied.is_none() || project.validate().is_err() {
            before.restore(project);
            self.undo.clear();
            self.redo.clear();
            return Err(EditError(
                "The song was changed somewhere else, so earlier edits can't be undone.".into(),
            ));
        }
        if let Some((change, versions)) = &step.shift {
            let (from, to) = if undo { (1, 0) } else { (0, 1) };
            if *local == versions[from] {
                local.clone_from(&versions[to]);
            } else {
                local.shift(&Shift::new(
                    &before.song,
                    &project.song,
                    if undo { change.reversed() } else { *change },
                ));
            }
        }
        self.changes += 1;
        let last = project.song.measures.len().saturating_sub(1) as u32;
        Ok(Applied {
            label: step.label,
            place: if step.place.measure > last {
                Place::new(last, 0)
            } else {
                step.place
            },
        })
    }
}
