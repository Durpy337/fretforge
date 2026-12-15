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

#[derive(Default)]
pub struct PlaybackMap {
    occurrences: Vec<Occurrence>,
    passes: Vec<Vec<usize>>,
    end: f64,
}

impl PlaybackMap {
    pub fn expanded(song: &Song, timeline: &Timeline) -> Result<Self, &'static str> {
        let mut starts = Vec::new();
        let mut anchors = vec![None; song.measures.len()];
        let mut implicit_start = 0;
        for (index, measure) in song.measures.iter().enumerate() {
            if measure.repeat_start {
                starts.push(index);
            }
            if let Some(passes) = measure.repeat_end.filter(|&passes| passes >= 2) {
                let start = starts.pop().unwrap_or(implicit_start);
                anchors[index] = Some((start, passes));
                if starts.is_empty() {
                    implicit_start = index + 1;
                }
            }
        }
        let mut count = vec![0u8; anchors.len()];
        let mut order = Vec::new();
        let mut index = 0;
        while index < anchors.len() {
            if order.len() == MAX_OCCURRENCES {
                return Err("Repeat expansion exceeds 100,000 measure occurrences.");
            }
            order.push(index);
            if let Some((start, passes)) = anchors[index] {
                count[index] += 1;
                if count[index] < passes {
                    index = start;
                    continue;
                }
                count[index] = 0;
            }
            index += 1;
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
            ..Self::default()
        };
        let mut expanded_start = 0;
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
            result.end += timeline.seconds_at(end as f64) - written_seconds;
            expanded_start += length;
        }
        result
    }

    pub fn occurrences(&self) -> &[Occurrence] {
        &self.occurrences
    }
    pub fn end(&self) -> f64 {
        self.end
    }

    pub fn resolve(&self, timeline: &Timeline, seconds: f64) -> (usize, f64, f64) {
        let seconds = seconds.clamp(0.0, self.end);
        let index = self
            .occurrences
            .partition_point(|occ| occ.seconds <= seconds)
            .saturating_sub(1);
        self.occurrences.get(index).map_or((0, 0.0, 0.0), |occ| {
            let local = (timeline.tick_at(occ.written_seconds + seconds - occ.seconds)
                - occ.written_start as f64)
                .clamp(0.0, occ.length as f64);
            (
                index,
                occ.written_start as f64 + local,
                occ.expanded_start as f64 + local,
            )
        })
    }

    /// Uses the current pass when inside this measure, otherwise the nearest occurrence.
    pub fn seek(&self, timeline: &Timeline, tick: Tick, current: f64) -> f64 {
        if tick >= timeline.end() {
            return self.end;
        }
        let Some(position) = timeline.position(tick as f64) else {
            return 0.0;
        };
        let index = self.resolve(timeline, current).0;
        if self
            .occurrences
            .get(index)
            .is_some_and(|occ| occ.measure == position.measure)
        {
            return self.at_written_tick(timeline, index, tick);
        }
        let passes = &self.passes[position.measure];
        let after = passes.partition_point(|&index| self.occurrences[index].seconds < current);
        let candidates = &passes[after.saturating_sub(1)..(after + 1).min(passes.len())];
        candidates
            .iter()
            .map(|&i| self.at_written_tick(timeline, i, tick))
            .min_by(|a, b| (a - current).abs().total_cmp(&(b - current).abs()))
            .unwrap_or_default()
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
        if a >= b || b > timeline.end() {
            return None;
        }
        let start = self.seek(timeline, a, current);
        let first = self.resolve(timeline, start).0;
        let last_measure = timeline.position((b - 1) as f64)?.measure;
        let passes = self.passes.get(last_measure)?;
        let last = *passes.get(passes.partition_point(|&index| index < first))?;
        let end = self.at_written_tick(timeline, last, b);
        super::practice::LoopRange::new(start, end, self.end)
    }

    pub fn at_written_tick(&self, timeline: &Timeline, index: usize, tick: Tick) -> f64 {
        let occ = &self.occurrences[index];
        occ.seconds
            + (timeline
                .seconds_at(tick.clamp(occ.written_start, occ.written_start + occ.length) as f64)
                - occ.written_seconds)
    }

    pub fn seconds_at_expanded(&self, timeline: &Timeline, tick: Tick) -> f64 {
        let index = self
            .occurrences
            .partition_point(|occ| occ.expanded_start <= tick)
            .saturating_sub(1);
        let Some(occ) = self.occurrences.get(index) else {
            return 0.0;
        };
        self.at_written_tick(
            timeline,
            index,
            occ.written_start + (tick - occ.expanded_start).min(occ.length),
        )
    }
}
