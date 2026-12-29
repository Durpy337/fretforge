//! Adding and deleting measures, and moving everything that names a place in the score.
use std::collections::BTreeSet;

use super::{
    EditError, History, Result, event_notes, grace, history::Local, notes, rhythm, starts,
};
use crate::{
    audio::repeats::PlaybackMap,
    music::{EventKind, Measure, Meter, Song, Tick, Track},
    project::Project,
    recording::{MusicalPosition, Recording, sync::SyncPosition},
    transport::Timeline,
};

/// What happened to the measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Change {
    Added(u32),
    Deleted(u32),
    /// Some measures became longer or shorter.
    Resized,
}

impl Change {
    pub fn reversed(self) -> Self {
        match self {
            Self::Added(measure) => Self::Deleted(measure),
            Self::Deleted(measure) => Self::Added(measure),
            Self::Resized => Self::Resized,
        }
    }
}

/// How places move when measures change.
pub struct Shift {
    change: Change,
    old: Vec<Tick>,
    new: Vec<Tick>,
    orders: Option<Box<[(Timeline, PlaybackMap); 2]>>,
}

impl Shift {
    pub(super) fn new(old: &Song, new: &Song, change: Change) -> Self {
        let order = |song: &Song| {
            let timeline = Timeline::new(song);
            let order = PlaybackMap::expanded(song, &timeline).ok()?;
            Some((timeline, order))
        };
        Self {
            change,
            old: starts(old),
            new: starts(new),
            orders: order(old).zip(order(new)).map(|(a, b)| Box::new([a, b])),
        }
    }

    /// The new number of a measure, or nothing if it was deleted.
    pub fn measure(&self, measure: u32) -> Option<u32> {
        match self.change {
            Change::Added(at) if measure >= at => Some(measure + 1),
            Change::Deleted(at) if measure == at => None,
            Change::Deleted(at) if measure > at => Some(measure - 1),
            _ => Some(measure),
        }
    }

    fn end_tick(&self) -> Tick {
        self.new.last().copied().unwrap_or(0)
    }

    /// The length of a measure before and after.
    fn lengths(&self, measure: u32) -> Option<(Tick, Tick)> {
        let to = self.measure(measure)? as usize;
        let from = measure as usize;
        Some((
            self.old.get(from + 1)? - self.old[from],
            self.new.get(to + 1)? - self.new[to],
        ))
    }

    /// Moves the start of something. Places that are gone go to the next one that is left.
    pub fn start(&self, tick: Tick) -> Tick {
        let measure = self.old.partition_point(|start| *start <= tick) - 1;
        let offset = tick - self.old[measure];
        if measure + 1 == self.old.len() {
            return self.end_tick() + offset;
        }
        match self.measure(measure as u32).map(|to| to as usize) {
            Some(to) => self.new[to] + offset.min(self.new[to + 1] - self.new[to]),
            None => self.new[measure],
        }
    }

    /// Moves the exclusive end of something.
    pub fn end(&self, tick: Tick) -> Tick {
        match self.change {
            Change::Added(at) if self.old.get(at as usize) == Some(&tick) => tick,
            _ => self.start(tick),
        }
    }

    /// Moves a range, or drops it when nothing of it is left.
    pub fn range(&self, (from, to): (Tick, Tick)) -> Option<(Tick, Tick)> {
        let range = (self.start(from), self.end(to));
        (range.0 < range.1).then_some(range)
    }

    /// Moves a single place and keeps it inside the song.
    pub fn point(&self, tick: Tick) -> Tick {
        self.start(tick).min(self.end_tick().saturating_sub(1))
    }

    /// Moves a place on the playback axis, where repeats are written out.
    fn expanded(&self, tick: Tick, end: bool) -> Option<Tick> {
        let inside = tick.checked_sub(Tick::from(end))?;
        let [(_, old), (_, new)] = self.orders.as_deref()?;
        let index = old
            .occurrences()
            .partition_point(|occ| occ.expanded_start <= inside)
            .checked_sub(1)?;
        let occurrence = &old.occurrences()[index];
        let pass = old
            .occurrences_for_measure(occurrence.measure)
            .iter()
            .position(|item| *item == index)?;
        let measure = self.measure(occurrence.measure as u32)?;
        let at = *new.occurrences_for_measure(measure as usize).get(pass)?;
        let (from, to) = self.lengths(occurrence.measure as u32)?;
        let offset = tick - occurrence.expanded_start;
        let offset = match end {
            true if offset == from => to,
            true => offset.min(to),
            false => offset.min(to - 1),
        };
        Some(new.occurrences()[at].expanded_start + offset)
    }

    /// Moves a loop on the playback axis. A loop that starts or ends in a deleted measure is
    /// dropped.
    pub fn expanded_range(&self, (from, to): (Tick, Tick)) -> Option<(Tick, Tick)> {
        let range = (self.expanded(from, false)?, self.expanded(to, true)?);
        (range.0 < range.1).then_some(range)
    }

    pub fn structures(&self) -> Option<[u64; 2]> {
        let [(_, old), (_, new)] = self.orders.as_deref()?;
        Some([old.structure(), new.structure()])
    }
}

/// Sync points that would be lost with a measure.
pub fn sync_points(project: &Project, measure: u32) -> usize {
    project
        .recordings
        .iter()
        .map(|recording| {
            let exact = recording
                .sync_markers
                .iter()
                .filter(|marker| marker.position.measure == measure)
                .count();
            let older = recording
                .markers
                .iter()
                .filter(|marker| marker_measure(&marker.position) == Some(measure))
                .count();
            exact + older
        })
        .sum()
}

fn marker_measure(position: &MusicalPosition) -> Option<u32> {
    match position {
        MusicalPosition::Measure { measure } | MusicalPosition::Beat { measure, .. } => {
            Some(*measure)
        }
        MusicalPosition::Note { .. } => None,
    }
}

fn shift_song(song: &mut Song, shift: &Shift) {
    let mut tempos: Vec<crate::music::Tempo> = Vec::with_capacity(song.tempos.len());
    for mut tempo in song.tempos.drain(..) {
        // The first tempo also covers a measure added in front of it.
        if tempo.tick > 0 {
            tempo.tick = shift.start(tempo.tick);
        }
        match tempos.last_mut() {
            Some(last) if last.tick == tempo.tick => *last = tempo,
            _ if tempo.tick < shift.end_tick() => tempos.push(tempo),
            _ => {}
        }
    }
    song.tempos = tempos;
    for track in &mut song.tracks {
        track.events.retain_mut(|event| {
            shift
                .measure(event.measure)
                .map(|measure| event.measure = measure)
                .is_some()
        });
        track.tuplets.retain_mut(|group| {
            shift
                .measure(group.measure)
                .map(|measure| group.measure = measure)
                .is_some()
        });
        track.articulation_spans.retain_mut(|span| {
            shift
                .range((span.start_tick, span.end_tick))
                .map(|(from, to)| (span.start_tick, span.end_tick) = (from, to))
                .is_some()
        });
        // Notes past the end move along with it.
        let end = i32::try_from(shift.end_tick()).unwrap_or(i32::MAX);
        for spare in &mut track.spare {
            spare.start = spare.start.max(-end);
        }
        if let Some(performance) = &mut track.performance {
            for event in &mut performance.events {
                // Settings at the very start, such as the sound, stay at the start.
                if event.tick > 0 {
                    event.tick = shift.start(event.tick).min(shift.end_tick());
                }
            }
        }
    }
}

fn shift_recordings(old: &Song, project: &mut Project, shift: &Shift) {
    let bars = starts(old);
    let last = old.measures.len() as u32 - 1;
    let exact = |position: SyncPosition| {
        let length = bars[position.measure as usize + 1] - bars[position.measure as usize];
        // The end of the song becomes the start of a measure added after it.
        if matches!(shift.change, Change::Added(at) if at > last)
            && position.measure == last
            && Tick::from(position.offset_ticks) == length
        {
            return Some(SyncPosition {
                measure: last + 1,
                offset_ticks: 0,
                occurrence: 0,
            });
        }
        let (from, to) = shift.lengths(position.measure)?;
        let mut offset_ticks = position.offset_ticks;
        if from != to {
            if Tick::from(offset_ticks) == from {
                offset_ticks = to as u32;
            } else if Tick::from(offset_ticks) >= to {
                return None;
            }
        }
        Some(SyncPosition {
            measure: shift.measure(position.measure)?,
            offset_ticks,
            ..position
        })
    };
    let meters = |song: &Song| -> Vec<_> { song.measures.iter().map(|bar| bar.meter).collect() };
    let (before, after) = (meters(old), meters(&project.song));
    // A beat keeps its place in the measure, so its number follows the new beat length.
    let beat = |measure: u32, beat: u8| {
        let to = shift.measure(measure)?;
        let (from, to_meter) = (before[measure as usize], after[to as usize]);
        if from == to_meter {
            return Some((to, beat));
        }
        let ticks = from.beat_ticks()? * u32::from(beat);
        let unit = to_meter.beat_ticks()?;
        let length = shift.lengths(measure)?.1;
        (ticks.is_multiple_of(unit) && Tick::from(ticks) < length)
            .then_some((to, (ticks / unit) as u8))
    };
    for recording in &mut project.recordings {
        shift_recording(recording, shift, &exact, &beat);
    }
}

fn shift_recording(
    recording: &mut Recording,
    shift: &Shift,
    exact: &impl Fn(SyncPosition) -> Option<SyncPosition>,
    beat: &impl Fn(u32, u8) -> Option<(u32, u8)>,
) {
    recording
        .markers
        .retain_mut(|marker| match &mut marker.position {
            MusicalPosition::Measure { measure } => shift
                .measure(*measure)
                .map(|moved| *measure = moved)
                .is_some(),
            MusicalPosition::Beat {
                measure,
                beat: number,
            } => beat(*measure, *number)
                .map(|moved| (*measure, *number) = moved)
                .is_some(),
            MusicalPosition::Note { .. } => true,
        });
    let structures = shift.structures();
    recording.sync_markers.retain_mut(|marker| {
        let Some(position) = exact(marker.position) else {
            return false;
        };
        marker.position = position;
        if let Some([old, new]) = structures
            && marker.score_structure == Some(old)
        {
            marker.score_structure = Some(new);
        }
        true
    });
    if let Some(settings) = &mut recording.synchronization
        && let Some(drift) = settings.quick.drift
        && let Some([(_, old), (_, new)]) = shift.orders.as_deref()
        && drift.score_timing == old.timing()
    {
        settings.quick.drift =
            exact(drift.first)
                .zip(exact(drift.second))
                .map(|(first, second)| crate::recording::quick::DriftCorrection {
                    first,
                    second,
                    score_timing: new.timing(),
                    ..drift
                });
    }
}

fn playable(song: &Song) -> bool {
    PlaybackMap::expanded(song, &Timeline::new(song)).is_ok()
}

fn finish(old: &Song, project: &mut Project, change: Change) -> Result<()> {
    if playable(old) && !playable(&project.song) {
        return Err(EditError(
            "This would break the repeats around this measure.".into(),
        ));
    }
    let shift = Shift::new(old, &project.song, change);
    shift_song(&mut project.song, &shift);
    shift_recordings(old, project, &shift);
    Ok(())
}

/// What a shorter time signature takes away.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Loss {
    pub notes: usize,
    pub shortened: usize,
    pub sync_points: usize,
}

impl Loss {
    pub fn any(self) -> bool {
        self != Self::default()
    }

    fn count(project: &Project) -> (usize, usize) {
        let notes = project
            .song
            .tracks
            .iter()
            .flat_map(|track| &track.events)
            .map(|event| event_notes(event).len())
            .sum();
        let points = project
            .recordings
            .iter()
            .map(|recording| recording.markers.len() + recording.sync_markers.len())
            .sum();
        (notes, points)
    }
}

/// Cuts a measure off at a new length and drops the rests at its end. Returns how many notes
/// were shortened.
fn cut(track: &mut Track, measure: u32, length: u32) -> usize {
    // A tuplet that no longer fits goes as a whole.
    let broken: Vec<_> = track
        .tuplets
        .iter()
        .filter(|group| group.measure == measure)
        .filter_map(|group| Some((group.voice, group.bounds()?)))
        .filter(|(_, (_, end))| *end > length)
        .collect();
    let lost: BTreeSet<_> = track
        .events
        .iter()
        .filter(|event| event.measure == measure)
        .filter(|event| {
            event.offset_ticks >= length
                || broken.iter().any(|(voice, (from, to))| {
                    *voice == event.voice && (*from..*to).contains(&event.offset_ticks)
                })
        })
        .flat_map(event_notes)
        .map(|note| note.id)
        .collect();
    notes::remove(track, lost);
    track.tuplets.retain(|group| {
        group.measure != measure || group.bounds().is_some_and(|(_, end)| end <= length)
    });
    let mut shortened = 0;
    let mut used = std::collections::HashMap::<u16, u32>::new();
    for event in &mut track.events {
        if event.measure != measure || event.kind == EventKind::Rest {
            continue;
        }
        let old = event.duration_ticks;
        let new = old.min(length - event.offset_ticks);
        if new < old {
            shortened += event_notes(event).len();
            rhythm::rescale(event, old, new);
            event.duration_ticks = new;
        }
        let until = used.entry(event.voice).or_default();
        *until = (*until).max(rhythm::end(event));
    }
    for group in track
        .tuplets
        .iter()
        .filter(|group| group.measure == measure)
    {
        if let Some((_, end)) = group.bounds() {
            let until = used.entry(group.voice).or_default();
            *until = (*until).max(end);
        }
    }
    track.events.retain(|event| {
        event.measure != measure
            || event.kind != EventKind::Rest
            || rhythm::end(event) <= used.get(&event.voice).copied().unwrap_or(0)
    });
    shortened
}

/// Makes the events of every part fit measures that changed their length.
fn resize(song: &mut Song, old: &Song) -> Result<usize> {
    let lengths: Vec<_> = old
        .measures
        .iter()
        .zip(&song.measures)
        .map(|(old, new)| (old.duration_ticks(), new.duration_ticks()))
        .collect();
    let changed = |measure: u32| {
        lengths
            .get(measure as usize)
            .is_some_and(|(old, new)| old != new)
    };
    let mut shortened = 0;
    let ids: Vec<_> = song.tracks.iter().map(|track| track.id).collect();
    for (index, id) in ids.into_iter().enumerate() {
        let track = &mut song.tracks[index];
        let lifted = grace::lift(track, |event| changed(event.measure));
        let lanes: BTreeSet<_> = track
            .events
            .iter()
            .filter(|event| changed(event.measure))
            .map(|event| (event.measure, event.voice))
            .collect();
        let measures: BTreeSet<_> = lanes.iter().map(|(measure, _)| *measure).collect();
        for measure in measures {
            if let Some(length) = lengths[measure as usize].1 {
                shortened += cut(track, measure, length);
            }
        }
        for (measure, voice) in lanes {
            rhythm::fill_measure(song, id, measure, voice)?;
        }
        grace::reseat(song, id, lifted)?;
    }
    Ok(shortened)
}

impl<L: Local> History<L> {
    /// Changes the time signature of one measure, or of all measures up to the next change.
    /// Nothing changes yet when notes or sync points would be lost and `sure` is not set.
    pub fn set_meter(
        &mut self,
        project: &mut Project,
        measure: u32,
        meter: Meter,
        onward: bool,
        sure: bool,
        local: &mut L,
    ) -> Result<Loss> {
        let mut loss = Loss::default();
        let label = ("Change time signature", measure, Change::Resized);
        let result = self.run_shift(project, local, label, |project| {
            let old = project.song.clone();
            let before = Loss::count(project);
            let first = measure as usize;
            let same = old.measures[first].meter;
            let bars = project.song.measures[first..].iter_mut().enumerate();
            for (_, bar) in
                bars.take_while(|(index, bar)| *index == 0 || (onward && bar.meter == same))
            {
                bar.meter = meter;
                let full = meter.measure_ticks().unwrap_or(0);
                bar.length_ticks = bar.length_ticks.filter(|length| *length < full);
            }
            if project.song.measures == old.measures {
                return Ok(());
            }
            loss.shortened = resize(&mut project.song, &old)?;
            finish(&old, project, Change::Resized)?;
            let after = Loss::count(project);
            loss.notes = before.0 - after.0;
            loss.sync_points = before.1 - after.1;
            if loss.any() && !sure {
                // Nothing is kept. The caller asks first.
                return Err(EditError(String::new()));
            }
            Ok(())
        });
        match result {
            Err(_) if loss.any() && !sure => Ok(loss),
            result => result.map(|()| loss),
        }
    }
}

impl<L: Local> History<L> {
    /// Adds an empty measure that will have the given number.
    pub fn add_measure(
        &mut self,
        project: &mut Project,
        measure: u32,
        local: &mut L,
    ) -> Result<()> {
        let change = Change::Added(measure);
        self.run_shift(
            project,
            local,
            ("Add measure", measure, change),
            |project| {
                let old = project.song.clone();
                let at = measure as usize;
                if at > old.measures.len() {
                    return Err(EditError("That measure is outside the song.".into()));
                }
                let previous = at.checked_sub(1).and_then(|index| old.measures.get(index));
                let next = old.measures.get(at);
                let Some(like) = previous.or(next) else {
                    return Err(EditError("The song has no measures.".into()));
                };
                let inside_ending = previous.zip(next).is_some_and(|(a, b)| {
                    a.ending_passes == b.ending_passes && a.repeat_end.is_none()
                });
                project.song.measures.insert(
                    at,
                    Measure {
                        meter: like.meter,
                        key: like.key,
                        length_ticks: None,
                        section: None,
                        repeat_start: false,
                        repeat_end: None,
                        ending_passes: if inside_ending {
                            like.ending_passes.clone()
                        } else {
                            Vec::new()
                        },
                        navigation: Vec::new(),
                        triplet_feel: like.triplet_feel.clone(),
                    },
                );
                finish(&old, project, change)?;
                let tracks: Vec<_> = project.song.tracks.iter().map(|track| track.id).collect();
                for track in tracks {
                    rhythm::fill_measure(&mut project.song, track, measure, 0)?;
                }
                if at == old.measures.len() {
                    super::roll::absorb(project, at)?;
                }
                Ok(())
            },
        )
    }

    pub fn delete_measure(
        &mut self,
        project: &mut Project,
        measure: u32,
        local: &mut L,
    ) -> Result<()> {
        let change = Change::Deleted(measure);
        self.run_shift(
            project,
            local,
            ("Delete measure", measure, change),
            |project| {
                let old = project.song.clone();
                let at = measure as usize;
                if old.measures.len() < 2 {
                    return Err(EditError("A song needs at least one measure.".into()));
                }
                let bar = project.song.measures.remove(at);
                // Repeat signs and section names move to the neighbor they still belong to.
                if let Some(next) = project.song.measures.get_mut(at) {
                    if bar.repeat_start && bar.repeat_end.is_none() {
                        next.repeat_start = true;
                    }
                    if next.section.is_none() {
                        next.section = bar.section;
                    }
                }
                if !bar.repeat_start
                    && let Some(previous) = at
                        .checked_sub(1)
                        .and_then(|index| project.song.measures.get_mut(index))
                    && previous.ending_passes == bar.ending_passes
                    && previous.repeat_end.is_none()
                {
                    previous.repeat_end = bar.repeat_end;
                }
                finish(&old, project, change)
            },
        )
    }
}
