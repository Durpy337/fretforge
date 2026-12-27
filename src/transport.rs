//! Written-score time and the monotonic clock used by silent preview.
use std::time::{Duration, Instant};

use crate::audio::repeats::PlaybackMap;
use crate::music::{Meter, Song, TICKS_PER_QUARTER, Tick};

#[derive(Clone, Copy, Debug)]
struct TempoSegment {
    tick: Tick,
    seconds: f64,
    seconds_per_tick: f64,
    milli_bpm: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    pub tick: f64,
    pub measure: usize,
    pub beat: u32,
    pub meter: Meter,
    pub milli_bpm: u32,
}

#[derive(Default)]
pub struct Timeline {
    starts: Vec<Tick>,
    meters: Vec<Meter>,
    tempos: Vec<TempoSegment>,
}

impl Timeline {
    pub fn new(song: &Song) -> Self {
        let mut timeline = Self {
            starts: vec![0],
            ..Self::default()
        };
        let mut end = 0;
        for measure in &song.measures {
            timeline.meters.push(measure.meter);
            end += Tick::from(measure.duration_ticks().unwrap_or(0));
            timeline.starts.push(end);
        }
        let mut previous = TempoSegment {
            tick: 0,
            seconds: 0.0,
            milli_bpm: 120_000,
            seconds_per_tick: 0.5 / f64::from(TICKS_PER_QUARTER),
        };
        if song
            .tempos
            .first()
            .is_none_or(|change| change.tick != 0 || change.milli_bpm == 0)
        {
            timeline.tempos.push(previous);
        }
        for change in &song.tempos {
            if change.milli_bpm == 0 || change.tick < previous.tick {
                continue;
            }
            let seconds =
                previous.seconds + (change.tick - previous.tick) as f64 * previous.seconds_per_tick;
            previous = TempoSegment {
                tick: change.tick,
                seconds,
                milli_bpm: change.milli_bpm,
                seconds_per_tick: 60_000.0
                    / f64::from(change.milli_bpm)
                    / f64::from(TICKS_PER_QUARTER),
            };
            timeline.tempos.push(previous);
        }
        timeline
    }

    pub fn starts(&self) -> &[Tick] {
        &self.starts
    }
    pub fn end(&self) -> Tick {
        self.starts.last().copied().unwrap_or_default()
    }

    pub fn seconds_at(&self, tick: f64) -> f64 {
        let tick = tick.clamp(0.0, self.end() as f64);
        let index = self
            .tempos
            .partition_point(|tempo| tempo.tick as f64 <= tick)
            .saturating_sub(1);
        self.tempos.get(index).map_or(0.0, |tempo| {
            tempo.seconds + (tick - tempo.tick as f64) * tempo.seconds_per_tick
        })
    }

    pub fn tick_at(&self, seconds: f64) -> f64 {
        let seconds = seconds.clamp(0.0, self.seconds_at(self.end() as f64));
        let index = self
            .tempos
            .partition_point(|tempo| tempo.seconds <= seconds)
            .saturating_sub(1);
        self.tempos.get(index).map_or(0.0, |tempo| {
            (tempo.tick as f64 + (seconds - tempo.seconds) / tempo.seconds_per_tick)
                .min(self.end() as f64)
        })
    }

    /// Resolves a fractional tick from any authoritative clock.
    pub fn position(&self, tick: f64) -> Option<Position> {
        let tick = tick.clamp(0.0, self.end() as f64);
        let measure = self
            .starts
            .partition_point(|start| *start as f64 <= tick)
            .saturating_sub(1)
            .min(self.meters.len().saturating_sub(1));
        let meter = *self.meters.get(measure)?;
        let beat_ticks = f64::from(meter.beat_ticks()?);
        let offset = (tick - self.starts[measure] as f64)
            .min(self.starts[measure + 1].saturating_sub(self.starts[measure] + 1) as f64);
        let beat = ((offset / beat_ticks) as u32).min(u32::from(meter.beats) - 1);
        let tempo = self
            .tempos
            .partition_point(|tempo| tempo.tick as f64 <= tick)
            .saturating_sub(1);
        Some(Position {
            tick,
            measure,
            beat,
            meter,
            milli_bpm: self.tempos.get(tempo)?.milli_bpm,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Stopped,
    Paused,
    Playing,
}

/// Session-wide transport. The renderer consumes a fractional tick, independent of this clock.
pub struct Transport {
    timeline: Timeline,
    map: PlaybackMap,
    external: bool,
    repeat_error: Option<&'static str>,
    anchor_seconds: f64,
    anchor_time: Option<Instant>,
    speed: f64,
    state: State,
}

impl Default for Transport {
    fn default() -> Self {
        Self {
            timeline: Timeline::default(),
            map: PlaybackMap::default(),
            external: false,
            repeat_error: None,
            anchor_seconds: 0.0,
            anchor_time: None,
            speed: 1.0,
            state: State::Stopped,
        }
    }
}

impl Transport {
    pub fn new(song: &Song) -> Self {
        let timeline = Timeline::new(song);
        let (map, repeat_error) = match PlaybackMap::expanded(song, &timeline) {
            Ok(map) => (map, None),
            Err(error) => (PlaybackMap::written(song, &timeline), Some(error)),
        };
        Self {
            timeline,
            map,
            repeat_error,
            ..Self::default()
        }
    }
    pub fn timeline(&self) -> &Timeline {
        &self.timeline
    }
    pub fn state(&self) -> State {
        self.state
    }
    pub fn speed(&self) -> f64 {
        self.speed
    }

    pub fn repeat_error(&self) -> Option<&'static str> {
        self.repeat_error
    }
    pub fn end_seconds(&self) -> f64 {
        self.map.end()
    }
    pub fn order(&self) -> &PlaybackMap {
        &self.map
    }
    pub fn expanded_position(&self, now: Instant) -> (usize, f64, f64) {
        self.map.resolve(&self.timeline, self.playback_seconds(now))
    }

    pub fn written_at_offset(&self, now: Instant, seconds: f64) -> f64 {
        self.map
            .resolve(&self.timeline, self.playback_seconds(now) + seconds)
            .1
    }

    pub fn playback_seconds(&self, now: Instant) -> f64 {
        self.seconds(now).clamp(0.0, self.map.end())
    }

    /// Switch between the monotonic preview and positions supplied by the output clock.
    pub fn set_external(&mut self, external: bool, now: Instant) {
        if self.external == external {
            return;
        }
        self.anchor_seconds = self.playback_seconds(now);
        self.external = external;
        self.anchor_time = (!external && self.state == State::Playing).then_some(now);
    }

    pub fn sync_audio(&mut self, seconds: f64, ended: bool) {
        if self.external && self.state == State::Playing && seconds.is_finite() {
            self.anchor_seconds = seconds.clamp(0.0, self.map.end());
            if ended {
                self.state = State::Paused;
            }
        }
    }

    fn seconds(&self, now: Instant) -> f64 {
        self.anchor_seconds
            + self.anchor_time.map_or(0.0, |then| {
                now.saturating_duration_since(then).as_secs_f64() * self.speed
            })
    }

    pub fn update(&mut self, now: Instant) -> f64 {
        let seconds = self.playback_seconds(now);
        let (_, tick, _) = self.map.resolve(&self.timeline, seconds);
        if !self.external && self.state == State::Playing && seconds >= self.map.end() {
            self.pause(now);
        }
        tick
    }

    /// Returns to the loop start at its end and holds there for `rest` seconds. Reports a wrap.
    pub fn wrap_preview(
        &mut self,
        region: crate::audio::practice::LoopRange,
        rest: f64,
        now: Instant,
    ) -> bool {
        let seconds = self.seconds(now);
        if !self.external
            && self.state == State::Playing
            && seconds >= region.end
            && self.anchor_seconds < region.end
        {
            let rest = if rest.is_finite() {
                rest.max(0.0) * self.speed
            } else {
                0.0
            };
            let phase = (seconds - region.end).rem_euclid(region.end - region.start + rest);
            self.anchor_seconds = region.start + (phase - rest).max(0.0);
            self.anchor_time =
                Some(now + Duration::from_secs_f64((rest - phase).max(0.0) / self.speed));
            return true;
        }
        false
    }

    pub fn preview_waiting(&self, now: Instant) -> bool {
        !self.external && self.anchor_time.is_some_and(|start| start > now)
    }

    pub fn preview_delay(&self, now: Instant) -> Duration {
        self.anchor_time
            .map_or(Duration::ZERO, |start| start.saturating_duration_since(now))
    }

    pub fn hold_preview(&mut self, now: Instant, duration: Duration) {
        if !self.external && self.state == State::Playing {
            self.anchor_seconds = self.playback_seconds(now);
            self.anchor_time = Some(now + duration);
        }
    }

    pub fn play(&mut self, now: Instant) {
        let end = self.map.end();
        if self.state == State::Playing || end <= 0.0 {
            return;
        }
        if self.anchor_seconds >= end {
            self.anchor_seconds = 0.0;
        }
        self.anchor_time = (!self.external).then_some(now);
        self.state = State::Playing;
    }

    pub fn pause(&mut self, now: Instant) {
        self.anchor_seconds = self.playback_seconds(now);
        self.anchor_time = None;
        self.state = State::Paused;
    }

    pub fn stop(&mut self) {
        self.anchor_seconds = 0.0;
        self.anchor_time = None;
        self.state = State::Stopped;
    }

    pub fn seek(&mut self, tick: Tick, now: Instant) {
        self.seek_seconds(
            self.map
                .seek(&self.timeline, tick, self.playback_seconds(now)),
            now,
        );
    }

    pub fn seek_seconds(&mut self, seconds: f64, now: Instant) {
        self.anchor_seconds = seconds.clamp(0.0, self.map.end());
        if self.state == State::Playing {
            self.anchor_time = (!self.external).then_some(now);
        } else {
            self.state = State::Paused;
        }
    }

    pub fn set_speed(&mut self, speed: f64, now: Instant) {
        if !speed.is_finite() {
            return;
        }
        self.anchor_seconds = self.playback_seconds(now);
        if self.state == State::Playing {
            self.anchor_time = (!self.external).then_some(now);
        }
        self.speed = speed.clamp(0.25, 2.0);
    }
}
