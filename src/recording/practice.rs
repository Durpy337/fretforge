//! Recording practice advances only from observations and acknowledged player commands.

mod seek_count_in;
pub use seek_count_in::SeekCountIn;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{
    clock::{Observation, PlaybackState},
    reference::ReferenceMap,
};
use crate::{
    audio::{
        practice::{Trainer, count_parameters},
        repeats::PlaybackMap,
    },
    music::Tick,
    transport::{Position, Timeline},
};

/// Wall time at the fastest active rate. Allows six nominal 250 ms player reports.
pub const MIN_LOOP_MS: u64 = 1500;
const LAND_EARLY_MS: u64 = 100;
const LAND_LATE_MS: u64 = 250;
const RECOVERY: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub bounds: (Option<Tick>, Option<Tick>),
    pub structure: Option<u64>,
    pub rest_seconds: f32,
    pub trainer: Trainer,
    pub count_in: u8,
    pub count_seek: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            bounds: (None, None),
            structure: None,
            rest_seconds: 0.0,
            trainer: Trainer::default(),
            count_in: 0,
            count_seek: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MediaLoop {
    pub a: u64,
    pub b: u64,
}

impl MediaLoop {
    pub fn from_score(
        map: &ReferenceMap,
        order: &PlaybackMap,
        timeline: &Timeline,
        bounds: (Option<Tick>, Option<Tick>),
    ) -> Result<Self, &'static str> {
        let (a, b) = bounds
            .0
            .zip(bounds.1)
            .ok_or("Select A and B on the score.")?;
        if a >= b || b > order.expanded_end_tick() {
            return Err("Set B after A within the expanded score.");
        }
        let media = |tick| map.recording_at(order.seconds_at_expanded(timeline, tick));
        let (a, b) = media(a)
            .zip(media(b))
            .ok_or("The loop must be inside synchronization coverage.")?;
        let first = (map.recording_range().start() * 1000.0 - 1e-7).ceil();
        let last = (map.recording_range().end() * 1000.0 + 1e-7).floor();
        if first >= last {
            return Err("The synchronized region has no distinct millisecond boundaries.");
        }
        let toward_downbeat =
            |seconds: f64| (seconds * 1000.0 - 1e-7_f64).ceil().clamp(first, last) as u64;
        Ok(Self {
            a: toward_downbeat(a),
            b: toward_downbeat(b),
        })
    }

    pub fn check_rate(self, rate: u16) -> Result<(), &'static str> {
        if rate == 0 || self.b.saturating_sub(self.a) * 1000 < MIN_LOOP_MS * u64::from(rate) {
            return Err(
                "Loop too short. Select at least 1.5 seconds at the fastest practice speed.",
            );
        }
        Ok(())
    }

    fn near_start(self, time: Observation, delay: Duration) -> bool {
        let lead = if time.state == PlaybackState::Playing {
            delay.min(Duration::from_millis(350)).as_millis() as u64 * u64::from(time.rate_milli)
                / 1000
        } else {
            0
        };
        (self.a.saturating_sub(LAND_EARLY_MS)..=self.a + LAND_LATE_MS + lead)
            .contains(&time.position.0)
    }
}

/// A visual count-in at the authored tempo of A. The confirmed recording speed scales it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CountIn {
    period: f64,
    pulses: u16,
}

impl CountIn {
    pub fn new(position: Position, measures: u8) -> Self {
        let (period, beats) = count_parameters(position, 1.0);
        Self {
            period,
            pulses: u16::from(beats) * u16::from(measures),
        }
    }

    fn beat(self, rate: u16) -> f64 {
        self.period * 1000.0 / f64::from(rate.max(1))
    }

    pub fn duration(self, rate: u16) -> Duration {
        Duration::from_secs_f64((self.beat(rate) * f64::from(self.pulses)).clamp(0.0, 120.0))
    }
}

pub fn progression(settings: Trainer, rates: &[u16]) -> Vec<u16> {
    let settings = settings.normalized();
    let mut rates: Vec<_> = rates
        .iter()
        .copied()
        .filter(|&rate| (250..=2000).contains(&rate))
        .collect();
    rates.sort_unstable();
    rates.dedup();
    let nearest = |percent: u16| {
        rates
            .iter()
            .copied()
            .min_by_key(|&rate| rate.abs_diff(percent * 10))
    };
    let Some((mut current, target)) =
        nearest(settings.start_percent).zip(nearest(settings.target_percent))
    else {
        return Vec::new();
    };
    let mut plan = vec![current];
    while current < target {
        let goal = (current + settings.increment * 10).min(target);
        current = rates
            .iter()
            .copied()
            .filter(|&rate| rate > current && rate <= target)
            .min_by_key(|&rate| rate.abs_diff(goal))
            .expect("target is available");
        plan.push(current);
    }
    plan
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Pause,
    Seek(u64),
    Rate(u16),
    Play,
}

#[derive(Clone, Copy)]
pub struct Frame {
    pub now: Instant,
    pub observation: Option<Observation>,
    pub pending: bool,
    pub failed: bool,
}

struct Training {
    rates: Vec<u16>,
    repetitions: u16,
    stop_at_target: bool,
    stage: usize,
    completed: u16,
}

impl Training {
    fn next(&self, count: bool) -> (u16, bool) {
        let complete = count && self.completed + 1 == self.repetitions;
        let stage = (self.stage + usize::from(complete)).min(self.rates.len() - 1);
        (
            self.rates[stage],
            complete && stage == self.stage && self.stop_at_target,
        )
    }

    fn count(&mut self) {
        self.completed += 1;
        if self.completed == self.repetitions {
            self.completed = 0;
            self.stage = (self.stage + 1).min(self.rates.len() - 1);
        }
    }
}

#[derive(Clone, Copy)]
struct Transition {
    pause: bool,
    seek: bool,
    keep_playing: bool,
    rate: Option<u16>,
    expected_rate: u16,
    rest: Duration,
    count: bool,
    finish: bool,
    wait: Option<(Action, Instant)>,
    resting: Option<(Instant, u64, u64)>,
    last_fresh: Instant,
    count_in: bool,
    /// Pulses at the end of `rest`, and the seconds between them.
    pulses: u16,
    beat: f64,
}

enum Phase {
    Armed,
    Start(Duration),
    Playing { last: Observation, complete: bool },
    Waiting(Instant),
    AwaitPlay,
    Change(Transition),
    Suspended,
    Finished,
}

pub struct Run {
    pub range: MediaLoop,
    phase: Phase,
    rest: Duration,
    /// Counted at A before each repeat. The count-in before Play from A has its own length.
    pub repeat_count: CountIn,
    training: Option<Training>,
    pub total: u32,
    pub status: &'static str,
    failed: bool,
}

impl Run {
    pub fn new(range: MediaLoop, rest_seconds: f32) -> Self {
        Self {
            range,
            phase: Phase::Armed,
            rest: seconds(rest_seconds),
            repeat_count: CountIn::default(),
            training: None,
            total: 0,
            status: "Loop active. Play from A or use the player.",
            failed: false,
        }
    }

    pub fn train(&mut self, settings: Trainer, rates: Vec<u16>, count_in: Duration) -> bool {
        if rates.is_empty()
            || rates
                .iter()
                .any(|&rate| self.range.check_rate(rate).is_err())
        {
            return false;
        }
        self.training = Some(Training {
            rates,
            repetitions: settings.normalized().repetitions,
            stop_at_target: settings.stop_at_target,
            stage: 0,
            completed: 0,
        });
        self.total = 0;
        self.start(count_in);
        true
    }

    pub fn start(&mut self, count_in: Duration) {
        if matches!(self.phase, Phase::Finished) {
            self.training = None;
        }
        self.phase = Phase::Start(count_in);
        self.status = "Waiting for recording.";
        self.failed = false;
    }

    pub fn pause(&mut self) {
        self.suspend("Practice paused. Use Play from A to resume.");
    }

    pub fn suspend(&mut self, message: &'static str) {
        self.phase = Phase::Suspended;
        self.status = message;
        self.failed = false;
    }

    /// Stops after the player failed to follow the loop. Restarting always needs a user action.
    pub fn fail(&mut self, message: &'static str) {
        self.suspend(message);
        self.failed = true;
    }

    /// Why the loop stopped without the user asking it to.
    pub fn failure(&self) -> Option<&'static str> {
        self.failed.then_some(self.status)
    }

    pub fn manual_seek(&mut self) {
        self.training = None;
        self.suspend("Practice interrupted by a manual control. Use Play from A to resume.");
    }

    pub fn cancel_training(&mut self) {
        self.training = None;
        self.suspend("Training canceled. Use Play from A to restart the loop.");
    }

    pub fn busy(&self) -> bool {
        matches!(self.phase, Phase::Start(_) | Phase::Change(_))
    }

    pub fn paused(&self) -> bool {
        matches!(
            self.phase,
            Phase::Armed | Phase::Suspended | Phase::Finished
        )
    }

    pub fn progress(&self) -> Option<(u16, u16, u16)> {
        let state = self.training.as_ref()?;
        Some((state.rates[state.stage], state.completed, state.repetitions))
    }

    pub fn countdown(&self, now: Instant) -> Option<f64> {
        match self.phase {
            Phase::Change(transition) => transition
                .resting
                .map(|(until, _, _)| until.saturating_duration_since(now).as_secs_f64()),
            _ => None,
        }
    }

    /// Beats left in the visual count-in. Zero marks a rest before it.
    pub fn pulses(&self, now: Instant) -> Option<u16> {
        let Phase::Change(step) = self.phase else {
            return None;
        };
        let (until, _, _) = step.resting?;
        if step.beat <= 0.0 {
            return Some(0);
        }
        let left = until.saturating_duration_since(now).as_secs_f64() / step.beat;
        Some(if left > f64::from(step.pulses) + 0.01 {
            0
        } else {
            (left.ceil() as u16).clamp(1, step.pulses.max(1))
        })
    }

    /// The last recording millisecond inside the loop, while the playhead must not pass B.
    pub fn hold_at(&self, state: PlaybackState) -> Option<u64> {
        let repeating = match self.phase {
            Phase::Playing { .. } | Phase::Waiting(_) => true,
            Phase::Change(step) => !step.count_in,
            Phase::Finished => state != PlaybackState::Playing,
            _ => false,
        };
        repeating.then(|| self.range.b.saturating_sub(1))
    }

    /// Wall time until the estimated position reaches B, so the caller can wake exactly then.
    pub fn until_end(&self, frame: Frame) -> Option<Duration> {
        let time = frame.observation?;
        (matches!(self.phase, Phase::Playing { .. }) && time.can_interpolate(frame.now)).then(
            || {
                let left = self.range.b as f64 - time.projected_ms(frame.now);
                Duration::from_secs_f64(left.max(0.0) / f64::from(time.rate_milli.max(1)))
            },
        )
    }

    pub fn update(&mut self, frame: Frame) -> Option<Action> {
        let time = frame.observation.filter(|time| time.fresh(frame.now));
        match self.phase {
            Phase::Suspended | Phase::Finished => None,
            Phase::AwaitPlay => {
                if let Some(time) =
                    time.filter(|time| time.state == PlaybackState::Playing && !frame.pending)
                {
                    let at_cue = self.range.near_start(time, Duration::from_millis(350));
                    let expected_rate = self
                        .training
                        .as_ref()
                        .is_none_or(|s| s.rates[s.stage] == time.rate_milli);
                    if at_cue && expected_rate {
                        self.phase = Phase::Playing {
                            last: time,
                            complete: true,
                        };
                        self.status = "Loop active.";
                    } else {
                        self.manual_seek();
                    }
                }
                None
            }
            Phase::Start(rest) => {
                let Some(time) =
                    time.filter(|t| !frame.pending && t.state != PlaybackState::Buffering)
                else {
                    self.fail("The recording was not ready to play from A.");
                    return None;
                };
                self.transition(frame, time, rest, false, true)
            }
            Phase::Change(transition) => self.advance(frame, time, transition),
            Phase::Armed | Phase::Waiting(_) | Phase::Playing { .. } => self.track(frame, time),
        }
    }

    fn track(&mut self, frame: Frame, time: Option<Observation>) -> Option<Action> {
        // Player reports are about 250 ms apart. Act when the estimate from an accepted report
        // reaches B instead of letting the recording run on until the next report.
        if !frame.pending
            && let (Some(time), Phase::Playing { last, complete }) = (time, &self.phase)
            && time.observed_at == last.observed_at
            && time.can_interpolate(frame.now)
            && time.projected_ms(frame.now) >= self.range.b as f64
        {
            let complete = *complete;
            return self.transition(frame, time, self.rest, complete, false);
        }
        if !frame.pending
            && let (Some(time), Phase::Playing { last, .. }) = (time, &self.phase)
            && time.observed_at == last.observed_at
        {
            return None;
        }
        if let Some(time) = time
            && !frame.pending
            && let Phase::Playing { last, complete } = self.phase
            && time.observed_at > last.observed_at
        {
            let distance = time.position.0.saturating_sub(last.position.0);
            let elapsed = time
                .observed_at
                .saturating_duration_since(last.observed_at)
                .as_millis() as u64;
            let natural = time.discontinuity == last.discontinuity
                && time.position.0 >= last.position.0
                && distance <= elapsed * u64::from(last.rate_milli) / 1000 + 350
                && last.fresh(time.observed_at);
            if time.rate_milli != last.rate_milli
                || time.discontinuity != last.discontinuity
                || (time.state == PlaybackState::Playing && !natural)
            {
                self.manual_seek();
                return None;
            }
            if natural
                && distance > 0
                && time.position.0 >= self.range.b
                && matches!(time.state, PlaybackState::Playing | PlaybackState::Ended)
            {
                return self.transition(frame, time, self.rest, complete, false);
            }
        }
        if let Some(time) = time.filter(|time| !frame.pending && time.can_interpolate(frame.now)) {
            if self.range.check_rate(time.rate_milli).is_err() {
                self.suspend("Loop too short for the confirmed recording speed.");
            } else if time.position.0 >= self.range.b {
                self.fail("The recording moved past B before the loop could restart.");
            } else if let Phase::Playing { complete, .. } = self.phase {
                self.phase = Phase::Playing {
                    last: time,
                    complete: complete || time.position.0 <= self.range.a,
                };
                self.status = "Loop active.";
            } else {
                if self
                    .training
                    .as_ref()
                    .is_some_and(|training| training.rates[training.stage] != time.rate_milli)
                {
                    self.manual_seek();
                    return None;
                }
                self.phase = Phase::Playing {
                    last: time,
                    complete: time.position.0 <= self.range.a,
                };
                self.status = "Loop active.";
            }
        } else if let Some(time) = time.filter(|time| !frame.pending && settled(*time)) {
            if !matches!(self.phase, Phase::Armed) {
                self.pause();
            }
            if time.state == PlaybackState::Ended {
                self.suspend("Recording ended. Use Play from A to practice again.");
            }
        } else if let Phase::Waiting(since) = self.phase {
            if frame.now.saturating_duration_since(since) >= RECOVERY {
                self.fail("YouTube stopped reporting reliable recording time.");
            }
        } else if !matches!(self.phase, Phase::Armed) {
            self.phase = Phase::Waiting(frame.now);
            self.status = "Waiting for reliable recording time.";
        }
        None
    }

    fn transition(
        &mut self,
        frame: Frame,
        time: Observation,
        rest: Duration,
        count: bool,
        start: bool,
    ) -> Option<Action> {
        let (rate, finish) = self
            .training
            .as_ref()
            .map_or((time.rate_milli, false), |training| training.next(count));
        if let Err(message) = self.range.check_rate(rate) {
            self.suspend(message);
            return None;
        }
        let (rest, pulses, beat) = if start {
            let beat = self.repeat_count.beat(rate);
            let pulses = if beat > 0.0 {
                (rest.as_secs_f64() / beat).round() as u16
            } else {
                0
            };
            (rest, pulses, beat)
        } else {
            (
                rest + self.repeat_count.duration(rate),
                self.repeat_count.pulses,
                self.repeat_count.beat(rate),
            )
        };
        let keep_playing = time.state == PlaybackState::Playing
            && !start
            && !finish
            && rest.is_zero()
            && rate == time.rate_milli;
        self.advance(
            frame,
            Some(time),
            Transition {
                pause: !keep_playing,
                seek: !finish,
                keep_playing,
                rate: (rate != time.rate_milli).then_some(rate),
                expected_rate: rate,
                rest: if finish { Duration::ZERO } else { rest },
                count,
                finish,
                wait: None,
                resting: None,
                last_fresh: frame.now,
                count_in: start,
                pulses,
                beat,
            },
        )
    }

    fn advance(
        &mut self,
        frame: Frame,
        time: Option<Observation>,
        mut step: Transition,
    ) -> Option<Action> {
        if time.is_some() {
            step.last_fresh = frame.now;
        } else if frame.now.saturating_duration_since(step.last_fresh) >= RECOVERY {
            self.fail("YouTube stopped reporting reliable recording time.");
            return None;
        }
        if let Some((action, sent)) = step.wait {
            if frame.failed || frame.now.saturating_duration_since(sent) >= RECOVERY {
                if action == Action::Play
                    && time.is_some_and(|time| {
                        settled(time) && self.range.near_start(time, Duration::ZERO)
                    })
                {
                    self.phase = Phase::AwaitPlay;
                    self.status = "Recording cued. Press Play in the YouTube player to continue.";
                } else {
                    self.fail(match action {
                        Action::Pause => "YouTube did not confirm the pause before A.",
                        Action::Seek(_) => "YouTube did not confirm the seek to A.",
                        Action::Rate(_) => "YouTube did not confirm the speed change.",
                        Action::Play => "YouTube did not confirm playback from A.",
                    });
                }
                return None;
            }
            if step.keep_playing
                && action == Action::Seek(self.range.a)
                && time.is_some_and(|t| t.observed_at > sent && t.state == PlaybackState::Paused)
            {
                self.pause();
                return None;
            }
            let confirmed = time
                .filter(|t| t.observed_at > sent && !frame.pending)
                .is_some_and(|t| match action {
                    Action::Pause => settled(t),
                    Action::Seek(_) => {
                        (if step.keep_playing {
                            t.state == PlaybackState::Playing
                        } else {
                            settled(t)
                        }) && self
                            .range
                            .near_start(t, frame.now.saturating_duration_since(sent))
                    }
                    Action::Rate(rate) => settled(t) && t.rate_milli == rate,
                    Action::Play => t.state == PlaybackState::Playing,
                });
            if !confirmed {
                self.phase = Phase::Change(step);
                return None;
            }
            step.wait = None;
        }
        let Some(time) = time else {
            self.phase = Phase::Change(step);
            return None;
        };
        if step.rate.is_none() && step.expected_rate != time.rate_milli {
            self.manual_seek();
            return None;
        }
        if let Some((until, epoch, position)) = step.resting {
            if !settled(time)
                || time.discontinuity != epoch
                || time.position.0.abs_diff(position) > 100
            {
                self.manual_seek();
                return None;
            }
            if frame.now < until {
                self.phase = Phase::Change(step);
                return None;
            }
            step.resting = None;
        }
        let pause = std::mem::take(&mut step.pause) && !settled(time);
        let action = if pause {
            Action::Pause
        } else if step.seek && (step.keep_playing || self.range.a.abs_diff(time.position.0) > 15) {
            step.pause = false;
            step.seek = false;
            Action::Seek(self.range.a)
        } else if let Some(rate) = step.rate.take().filter(|&rate| rate != time.rate_milli) {
            step.seek = false;
            Action::Rate(rate)
        } else if !step.rest.is_zero() {
            step.seek = false;
            step.resting = Some((frame.now + step.rest, time.discontinuity, time.position.0));
            step.rest = Duration::ZERO;
            self.phase = Phase::Change(step);
            self.status = if step.pulses > 0 {
                "Visual count-in."
            } else {
                "Resting before playback."
            };
            return None;
        } else if !step.finish && settled(time) {
            // The cue is already at A. Playback reports start past it, so a leftover seek would
            // chase the moving position and wait for a paused landing that cannot arrive.
            step.seek = false;
            Action::Play
        } else {
            if step.count {
                self.total = self.total.saturating_add(1);
                if let Some(training) = &mut self.training {
                    if step.finish {
                        training.completed += 1;
                    } else {
                        training.count();
                    }
                }
            }
            if step.finish {
                self.phase = Phase::Finished;
                self.status = "Training completed.";
            } else {
                self.phase = Phase::Playing {
                    last: time,
                    complete: true,
                };
                self.status = "Loop active.";
            }
            return None;
        };
        step.wait = Some((action, frame.now));
        self.status = "Waiting for recording to confirm the practice command.";
        self.phase = Phase::Change(step);
        Some(action)
    }
}

fn settled(time: Observation) -> bool {
    matches!(
        time.state,
        PlaybackState::Ready | PlaybackState::Paused | PlaybackState::Ended
    )
}

fn seconds(value: f32) -> Duration {
    Duration::from_secs_f32(if value.is_finite() {
        value.clamp(0.0, 30.0)
    } else {
        0.0
    })
}
