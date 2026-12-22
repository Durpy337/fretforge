//! Maps expanded playback time to written measures without copying score events.
use crate::{
    music::{Song, Tick},
    transport::Timeline,
};

const MAX_OCCURRENCES: usize = 100_000;

#[derive(Clone, Copy, Debug)]
pub struct Occurrence {
    pub measure: usize,
    pub written_start: Tick,
    pub expanded_start: Tick,
    pub length: Tick,
    pub seconds: f64,
    pub written_seconds: f64,
}

#[derive(Clone, Copy)]
struct RepeatSpan {
    start: usize,
    tail: usize,
    passes: u8,
}

struct RepeatPlan {
    spans: Vec<RepeatSpan>,
    close: Vec<Option<usize>>,
    tail: Vec<Option<usize>>,
    ending: Vec<Option<usize>>,
}

impl RepeatPlan {
    fn new(song: &Song) -> Result<Self, &'static str> {
        let len = song.measures.len();
        let mut spans: Vec<RepeatSpan> = Vec::new();
        let mut close = vec![None; len];
        let mut starts = Vec::new();
        let mut implicit = 0;
        let mut trailing = None::<usize>;
        for (index, measure) in song.measures.iter().enumerate() {
            if !measure.repeat_start
                && !measure.ending_passes.is_empty()
                && let Some(owner) = trailing
                && (starts.is_empty()
                    || song.measures[index - 1].ending_passes == measure.ending_passes
                    || song.measures[index - 1]
                        .ending_passes
                        .last()
                        .is_some_and(|last| measure.ending_passes[0] > *last))
            {
                let span = &mut spans[owner];
                span.tail = index;
                if let Some(count) = measure.repeat_end {
                    if count != span.passes {
                        return Err("Alternate endings disagree about their repeat count.");
                    }
                    close[index] = Some(owner);
                }
                if starts.is_empty() {
                    implicit = index + 1;
                }
                continue;
            }
            trailing = None;
            if measure.repeat_start {
                starts.push(index);
            }
            if let Some(passes) = measure.repeat_end.filter(|&passes| passes >= 2) {
                let start = starts.pop().unwrap_or(implicit);
                let owner = spans.len();
                spans.push(RepeatSpan {
                    start,
                    tail: index,
                    passes,
                });
                close[index] = Some(owner);
                trailing = Some(owner);
                if starts.is_empty() {
                    implicit = index + 1;
                }
            }
        }
        let mut opens = vec![Vec::new(); len];
        let mut tail = vec![None; len];
        for (id, span) in spans.iter().enumerate().rev() {
            opens[span.start].push(id);
            if tail[span.tail].replace(id).is_some() {
                return Err("More than one repeat uses the same ending boundary.");
            }
        }
        let mut active = Vec::<usize>::new();
        let mut ending = vec![None; len];
        for (index, measure) in song.measures.iter().enumerate() {
            while active.last().is_some_and(|&id| spans[id].tail < index) {
                active.pop();
            }
            for &id in &opens[index] {
                if active
                    .last()
                    .is_some_and(|&parent| spans[id].tail > spans[parent].tail)
                {
                    return Err("Repeat endings cross incompatible repeat scopes.");
                }
                active.push(id);
            }
            if !measure.ending_passes.is_empty() {
                let &owner = active.last().ok_or("An alternate ending has no repeat.")?;
                if measure
                    .ending_passes
                    .iter()
                    .any(|&pass| pass == 0 || pass > spans[owner].passes)
                {
                    return Err("An alternate ending refers to a nonexistent repeat pass.");
                }
                ending[index] = Some(owner);
            }
        }
        Ok(Self {
            spans,
            close,
            tail,
            ending,
        })
    }
}

/// Stable FNV-1a change detector for the written measure and repeat structure.
/// Tempo and performance data are deliberately excluded.
pub(crate) fn measure_structure(song: &Song) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    let mut add = |byte: u8| {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
    };
    for bar in &song.measures {
        for byte in [
            bar.meter.beats,
            bar.meter.denominator,
            u8::from(bar.repeat_start),
            bar.repeat_end.unwrap_or(0),
        ]
        .into_iter()
        .chain(bar.length_ticks.unwrap_or(0).to_le_bytes())
        .chain(bar.ending_passes.iter().copied())
        .chain([0])
        {
            add(byte);
        }
    }
    hash
}

#[derive(Default)]
pub struct PlaybackMap {
    occurrences: Vec<Occurrence>,
    passes: Vec<Vec<usize>>,
    end: f64,
    structure: u64,
    timing: u64,
    unresolved_navigation: bool,
}

impl PlaybackMap {
    pub fn expanded(song: &Song, timeline: &Timeline) -> Result<Self, &'static str> {
        let plan = RepeatPlan::new(song)?;
        let mut passes = vec![1; plan.spans.len()];
        let mut order = Vec::new();
        let mut index = 0;
        let mut steps = 0;
        while index < song.measures.len() {
            steps += 1;
            if order.len() == MAX_OCCURRENCES || steps > MAX_OCCURRENCES * 2 {
                return Err("Repeat expansion exceeds its measure occurrence budget.");
            }
            let included = plan.ending[index]
                .is_none_or(|owner| song.measures[index].ending_passes.contains(&passes[owner]));
            if included {
                order.push(index);
            }
            let boundary =
                plan.tail[index].or_else(|| included.then_some(plan.close[index]).flatten());
            if let Some(owner) = boundary {
                let span = &plan.spans[owner];
                if passes[owner] < span.passes {
                    passes[owner] += 1;
                    index = span.start;
                    continue;
                }
                if plan.tail[index] == Some(owner) {
                    passes[owner] = 1;
                }
            }
            index += 1;
        }
        if order.is_empty() {
            return Err("Repeat endings leave no playable measures.");
        }
        Ok(Self::from_order(song, timeline, order))
    }

    pub fn written(song: &Song, timeline: &Timeline) -> Self {
        Self::from_order(song, timeline, 0..song.measures.len())
    }

    fn from_order(
        song: &Song,
        timeline: &Timeline,
        order: impl IntoIterator<Item = usize>,
    ) -> Self {
        let mut result = Self {
            passes: vec![Vec::new(); song.measures.len()],
            structure: measure_structure(song),
            unresolved_navigation: song.measures.iter().any(|bar| !bar.navigation.is_empty()),
            ..Self::default()
        };
        result.timing = song.tempos.iter().fold(result.structure, |hash, change| {
            change
                .tick
                .to_le_bytes()
                .into_iter()
                .chain(change.milli_bpm.to_le_bytes())
                .fold(hash, |hash, byte| {
                    (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
                })
        });
        let mut expanded_start = 0;
        let mut rounding = 0.0;
        for measure in order {
            let start = timeline.starts()[measure];
            let end = timeline.starts()[measure + 1];
            let written_seconds = timeline.seconds_at(start as f64);
            let length = end - start;
            result.passes[measure].push(result.occurrences.len());
            result.occurrences.push(Occurrence {
                measure,
                written_start: start,
                expanded_start,
                length,
                seconds: result.end,
                written_seconds,
            });
            // Carry floating-point addition error across repeated boundaries.
            let duration = (timeline.seconds_at(end as f64) - written_seconds) - rounding;
            let next = result.end + duration;
            rounding = (next - result.end) - duration;
            result.end = next;
            expanded_start += length;
        }
        result
    }

    pub fn occurrences(&self) -> &[Occurrence] {
        &self.occurrences
    }

    pub fn occurrences_for_measure(&self, measure: usize) -> &[usize] {
        self.passes.get(measure).map_or(&[], Vec::as_slice)
    }
    pub fn end(&self) -> f64 {
        self.end
    }

    /// Unlooped running time at a positive rate, excluding count-in and pauses between loops.
    pub fn duration_at_speed(&self, speed: f64) -> f64 {
        self.end / speed
    }

    pub fn unresolved_navigation(&self) -> bool {
        self.unresolved_navigation
    }

    pub fn expanded_end_tick(&self) -> Tick {
        self.occurrences
            .last()
            .map_or(0, |occ| occ.expanded_start + occ.length)
    }

    pub fn structure(&self) -> u64 {
        self.structure
    }

    pub fn timing(&self) -> u64 {
        self.timing
    }

    /// Select a playable occurrence, preferring the one currently sounding.
    /// When coverage is limited, consider only occurrences accepted by the caller.
    pub fn seek_occurrence(
        &self,
        timeline: &Timeline,
        tick: Tick,
        current: f64,
        covered: impl Fn(Tick) -> bool,
    ) -> Option<Tick> {
        if tick == timeline.end() {
            let end = self.expanded_end_tick();
            return covered(end).then_some(end);
        }
        if tick > timeline.end() {
            return None;
        }
        let position = timeline.position(tick as f64)?;
        let current_index = self.resolve(timeline, current).0;
        let offset = tick - timeline.starts()[position.measure];
        if let Some(occurrence) = self.occurrences.get(current_index)
            && occurrence.measure == position.measure
        {
            let expanded = occurrence.expanded_start + offset;
            if covered(expanded) {
                return Some(expanded);
            }
        }
        let passes = self.occurrences_for_measure(position.measure);
        let seconds = |index| self.at_written_tick(timeline, index, tick);
        let split = passes.partition_point(|&index| seconds(index) < current);
        let candidate = |&index: &usize| {
            let expanded = self.occurrences[index].expanded_start + offset;
            covered(expanded).then(|| ((seconds(index) - current).abs(), expanded))
        };
        passes[..split]
            .iter()
            .rev()
            .find_map(candidate)
            .into_iter()
            .chain(passes[split..].iter().find_map(candidate))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, tick)| tick)
    }

    pub fn resolve(&self, timeline: &Timeline, seconds: f64) -> (usize, f64, f64) {
        let seconds = seconds.clamp(0.0, self.end);
        let index = self
            .occurrences
            .partition_point(|occ| occ.seconds <= seconds)
            .saturating_sub(1);
        self.occurrences.get(index).map_or((0, 0.0, 0.0), |occ| {
            let local = if seconds == self.end {
                occ.length as f64
            } else {
                (timeline.tick_at(occ.written_seconds + (seconds - occ.seconds))
                    - occ.written_start as f64)
                    .clamp(0.0, occ.length as f64)
            };
            (
                index,
                occ.written_start as f64 + local,
                occ.expanded_start as f64 + local,
            )
        })
    }

    /// Uses the current pass when inside this measure, otherwise the nearest occurrence.
    pub fn seek(&self, timeline: &Timeline, tick: Tick, current: f64) -> f64 {
        self.seek_occurrence(timeline, tick.min(timeline.end()), current, |_| true)
            .map_or(0.0, |expanded| self.seconds_at_expanded(timeline, expanded))
    }

    /// Anchor A to the current or nearest pass. Use the first occurrence of
    /// B's containing measure from there, including intervening repeat jumps.
    pub fn practice_range(
        &self,
        timeline: &Timeline,
        a: Tick,
        b: Tick,
        current: f64,
    ) -> Option<super::practice::LoopRange> {
        let (a, b) = self.practice_ticks(timeline, a, b, current)?;
        let start = self.seconds_at_expanded(timeline, a);
        let end = self.seconds_at_expanded(timeline, b);
        super::practice::LoopRange::new(start, end, self.end)
    }

    pub fn practice_ticks(
        &self,
        timeline: &Timeline,
        a: Tick,
        b: Tick,
        current: f64,
    ) -> Option<(Tick, Tick)> {
        if a >= b || b > timeline.end() {
            return None;
        }
        let a = self.seek_occurrence(timeline, a, current, |_| true)?;
        let start = self.seconds_at_expanded(timeline, a);
        let first = self.resolve(timeline, start).0;
        let last_measure = timeline.position((b - 1) as f64)?.measure;
        let passes = self.passes.get(last_measure)?;
        let last = *passes.get(passes.partition_point(|&index| index < first))?;
        let occurrence = &self.occurrences[last];
        let b = occurrence.expanded_start + b - occurrence.written_start;
        (a < b).then_some((a, b))
    }

    pub fn at_written_tick(&self, timeline: &Timeline, index: usize, tick: Tick) -> f64 {
        let occ = &self.occurrences[index];
        if tick >= occ.written_start + occ.length {
            return self
                .occurrences
                .get(index + 1)
                .map_or(self.end, |next| next.seconds);
        }
        occ.seconds
            + (timeline.seconds_at(tick.max(occ.written_start) as f64) - occ.written_seconds)
    }

    pub fn seconds_at_expanded(&self, timeline: &Timeline, tick: Tick) -> f64 {
        self.seconds_at_fractional_tick(timeline, tick as f64)
    }

    pub fn seconds_at_fractional_tick(&self, timeline: &Timeline, tick: f64) -> f64 {
        if tick >= self.expanded_end_tick() as f64 {
            return self.end;
        }
        let index = self
            .occurrences
            .partition_point(|occ| occ.expanded_start as f64 <= tick)
            .saturating_sub(1);
        let Some(occ) = self.occurrences.get(index) else {
            return 0.0;
        };
        let offset = (tick - occ.expanded_start as f64).clamp(0.0, occ.length as f64);
        occ.seconds + (timeline.seconds_at(occ.written_start as f64 + offset) - occ.written_seconds)
    }
}
