//! Bounded channel automation projection, compiled before entering the audio callback.
use crate::music::{ChannelEvent, ChannelMessage, Tick};

use super::repeats::PlaybackMap;

const MAX_EXPANDED_POINTS: usize = 1_000_000;

#[derive(Clone, Copy)]
struct State {
    wheel: u16,
    range_msb: u8,
    range_lsb: u8,
    rpn: (u8, u8),
    expression: u8,
    sustain: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            wheel: 8192,
            range_msb: 2,
            range_lsb: 0,
            rpn: (127, 127),
            expression: 127,
            sustain: false,
        }
    }
}

impl State {
    fn change(&mut self, message: ChannelMessage) {
        match message {
            ChannelMessage::PitchWheel(value) => self.wheel = value,
            ChannelMessage::Control { number, value } => match number {
                101 => self.rpn.0 = value,
                100 => self.rpn.1 = value,
                98 | 99 => self.rpn = (127, 127),
                6 if self.rpn == (0, 0) => self.range_msb = value,
                38 if self.rpn == (0, 0) => self.range_lsb = value.min(99),
                11 => self.expression = value,
                64 => self.sustain = value >= 64,
                120 => self.sustain = false,
                121 => {
                    self.wheel = 8192;
                    self.expression = 127;
                    self.sustain = false;
                    self.rpn = (127, 127);
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn point(self) -> Point {
        let range = f32::from(self.range_msb) * 100.0 + f32::from(self.range_lsb);
        Point {
            cents: ((f32::from(self.wheel) - 8192.0) * range / 8192.0).clamp(-4800.0, 4800.0),
            expression: self.expression,
            sustain: self.sustain,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Point {
    cents: f32,
    expression: u8,
    sustain: bool,
}

pub(super) struct Lane {
    points: Vec<(Tick, Point)>,
    pedal: Vec<(Tick, Tick)>,
    repeat_cuts: Vec<Tick>,
}

impl Lane {
    pub fn compile(events: &[ChannelEvent], order: &PlaybackMap) -> Result<Self, String> {
        let mut state = State::default();
        let written: Vec<_> = events
            .iter()
            .filter_map(|event| {
                let old = state.point();
                state.change(event.message);
                let point = state.point();
                (old != point).then_some((event.tick, point))
            })
            .collect();

        let mut lane = Self {
            points: Vec::new(),
            pedal: Vec::new(),
            repeat_cuts: Vec::new(),
        };
        let mut visited = 0;
        let mut previous_written_end = None;
        for o in order.occurrences() {
            let first = written.partition_point(|(tick, _)| *tick < o.written_start);
            let last = written.partition_point(|(tick, _)| *tick < o.written_start + o.length);
            if previous_written_end != Some(o.written_start) {
                if previous_written_end.is_some() {
                    lane.repeat_cuts.push(o.expanded_start);
                }
                // A repeat jump reconstructs controller state and releases previous pedal holds.
                if let Some((_, point)) = lane.points.last()
                    && point.sustain
                {
                    lane.record(
                        o.expanded_start,
                        Point {
                            sustain: false,
                            ..*point
                        },
                    );
                }
                let point = first
                    .checked_sub(1)
                    .map_or(State::default().point(), |i| written[i].1);
                lane.record(o.expanded_start, point);
            }
            previous_written_end = Some(o.written_start + o.length);
            visited += last - first;
            if visited > MAX_EXPANDED_POINTS {
                return Err("Expanded channel automation exceeds the playback limit.".into());
            }
            for &(tick, point) in &written[first..last] {
                lane.record(o.expanded_start + tick - o.written_start, point);
            }
        }
        if let Some((_, point)) = lane.points.last()
            && point.sustain
            && let Some(end) = order.occurrences().last()
        {
            lane.record(
                end.expanded_start + end.length,
                Point {
                    sustain: false,
                    ..*point
                },
            );
        }
        Ok(lane)
    }

    fn record(&mut self, tick: Tick, point: Point) {
        let prior = self
            .points
            .last()
            .map_or(State::default().point(), |(_, point)| *point);
        if prior == point {
            return;
        }
        if !prior.sustain && point.sustain {
            self.pedal.push((tick, tick));
        } else if prior.sustain
            && !point.sustain
            && let Some((_, end)) = self.pedal.last_mut()
        {
            *end = tick;
        }
        self.points.push((tick, point));
    }

    pub fn modulation_at(&self, tick: f64) -> (f32, f32) {
        let after = self
            .points
            .partition_point(|(start, _)| *start as f64 <= tick + 1e-7);
        after.checked_sub(1).map_or((0.0, 1.0), |i| {
            let point = self.points[i].1;
            (point.cents, f32::from(point.expression) / 127.0)
        })
    }

    pub fn sounding_end(&self, gate_end: Tick) -> Tick {
        if self.repeat_cuts.binary_search(&gate_end).is_ok() {
            return gate_end;
        }
        let after = self.pedal.partition_point(|&(start, _)| start <= gate_end);
        after
            .checked_sub(1)
            .map_or(gate_end, |i| gate_end.max(self.pedal[i].1))
    }
}
