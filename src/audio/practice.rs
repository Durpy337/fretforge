//! Sample-clock practice settings and repeat accounting.
use crate::{
    music::{Meter, TICKS_PER_QUARTER},
    transport::Position,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoopRange {
    pub start: f64,
    pub end: f64,
}

impl LoopRange {
    /// Avoid repeatedly reconstructing voices within a synthesis block.
    pub const MIN_SECONDS: f64 = 0.008;

    pub fn new(start: f64, end: f64, duration: f64) -> Option<Self> {
        (start.is_finite()
            && end.is_finite()
            && start >= 0.0
            && end - start >= Self::MIN_SECONDS
            && end <= duration)
            .then_some(Self { start, end })
    }

    pub fn contains(self, seconds: f64) -> bool {
        (self.start..self.end).contains(&seconds)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Options {
    pub metronome: bool,
    pub subdivisions: bool,
    pub click_volume: u8,
    pub count_measures: u8,
    pub count_preferred: u8,
    pub count_start: bool,
    pub count_resume: bool,
    /// Read from older projects only. `normalized` moves it into `loop_measures`.
    #[serde(skip_serializing)]
    pub count_loop: bool,
    /// Measures counted before each A–B repeat, for every playback source.
    pub loop_measures: u8,
    pub count_seek: bool,
    pub rest_seconds: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            metronome: false,
            subdivisions: false,
            click_volume: 35,
            count_measures: 0,
            count_preferred: 1,
            count_start: true,
            count_resume: false,
            count_loop: false,
            loop_measures: 1,
            count_seek: true,
            rest_seconds: 0.0,
        }
    }
}

impl Options {
    pub fn normalized(mut self) -> Self {
        self.click_volume = self.click_volume.min(100);
        self.count_measures = self.count_length();
        if std::mem::take(&mut self.count_loop) && self.count_length() > 0 {
            self.loop_measures = self.count_length();
        }
        self.loop_measures = self.loop_length();
        self.count_preferred = match (self.count_measures, self.count_preferred) {
            (2 | 4, _) => self.count_measures,
            (0, 2 | 4) => self.count_preferred,
            _ => 1,
        };
        self.rest_seconds = if self.rest_seconds.is_finite() {
            self.rest_seconds.clamp(0.0, 30.0)
        } else {
            0.0
        };
        self
    }

    pub fn count_length(self) -> u8 {
        supported(self.count_measures)
    }

    pub fn loop_length(self) -> u8 {
        supported(self.loop_measures)
    }

    pub fn set_count_length(&mut self, length: u8) {
        self.count_measures = length;
        if self.count_length() > 0 {
            self.count_preferred = length;
        }
    }

    pub fn toggle_count(&mut self) {
        if self.count_length() > 0 {
            self.set_count_length(0);
        } else {
            self.set_count_length(match self.count_preferred {
                2 | 4 => self.count_preferred,
                _ => 1,
            });
        }
    }
}

fn supported(measures: u8) -> u8 {
    match measures {
        1 | 2 | 4 => measures,
        _ => 0,
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Trainer {
    pub start_percent: u16,
    pub target_percent: u16,
    pub increment: u16,
    pub repetitions: u16,
    pub stop_at_target: bool,
}

impl Default for Trainer {
    fn default() -> Self {
        Self {
            start_percent: 50,
            target_percent: 100,
            increment: 5,
            repetitions: 3,
            stop_at_target: false,
        }
    }
}

impl Trainer {
    pub fn normalized(mut self) -> Self {
        self.start_percent = self.start_percent.clamp(25, 200);
        self.target_percent = self.target_percent.clamp(self.start_percent, 200);
        self.repetitions = self.repetitions.clamp(1, 100);
        self.increment = self.increment.clamp(1, 175);
        self
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Training {
    config: Trainer,
    pub stage: u16,
    pub completed: u16,
    pub total: u32,
    pub remaining: u16,
    pub percent: u16,
    pub target: u16,
    pub finished: bool,
}

impl Training {
    pub fn new(config: Trainer) -> Self {
        let config = config.normalized();
        Self {
            config,
            stage: 1,
            remaining: config.repetitions,
            percent: config.start_percent,
            target: config.target_percent,
            ..Self::default()
        }
    }

    pub fn complete(&mut self) {
        if self.finished {
            return;
        }
        self.total = self.total.saturating_add(1);
        self.completed += 1;
        self.remaining -= 1;
        if self.remaining != 0 {
            return;
        }
        if self.percent == self.target && self.config.stop_at_target {
            self.finished = true;
            return;
        }
        if self.percent < self.target {
            self.percent = (self.percent + self.config.increment).min(self.target);
            self.stage += 1;
        }
        self.completed = 0;
        self.remaining = self.config.repetitions;
    }
}

/// Returns the denominator-unit stride and the number of main pulses.
pub fn pulse_grid(meter: Meter, subdivisions: bool) -> (f64, u8) {
    let compound = meter.beats > 3 && meter.beats.is_multiple_of(3) && meter.denominator >= 8;
    let group = if compound { 3 } else { 1 };
    let stride = match (compound, subdivisions) {
        (true, true) => 1.0,
        (false, true) => 0.5,
        _ => f64::from(group),
    };
    (stride, meter.beats / group)
}

pub fn count_parameters(position: Position, speed: f64) -> (f64, u8) {
    let (group, beats) = pulse_grid(position.meter, false);
    let quarters =
        group * f64::from(position.meter.beat_ticks().unwrap_or(0)) / f64::from(TICKS_PER_QUARTER);
    (
        quarters * 60_000.0 / f64::from(position.milli_bpm) / speed,
        beats,
    )
}
