//! Pause, cue, and count using confirmed video observations. The countdown never advances media.
use super::{Action, Frame, LAND_EARLY_MS, LAND_LATE_MS, Observation, PlaybackState, RECOVERY};
use crate::{audio::practice::count_parameters, transport::Position};
use std::time::{Duration, Instant};

enum Phase {
    Preparing(Instant),
    CueSent(Instant),
    Counting {
        cue: Observation,
        until: Instant,
        period: f64,
    },
}

pub struct SeekCountIn {
    target: u64,
    authored_period: f64,
    pulses: u16,
    phase: Phase,
}

impl SeekCountIn {
    pub fn new(target: u64, position: Position, measures: u8, now: Instant) -> Self {
        let (authored_period, beats) = count_parameters(position, 1.0);
        Self {
            target,
            authored_period,
            pulses: u16::from(beats) * u16::from(measures),
            phase: Phase::Preparing(now),
        }
    }

    pub fn remaining(&self, now: Instant) -> Option<u16> {
        match self.phase {
            Phase::Counting { until, period, .. } => Some(
                ((until.saturating_duration_since(now).as_secs_f64() / period).ceil() as u16)
                    .clamp(1, self.pulses.max(1)),
            ),
            _ => None,
        }
    }

    /// Return one command for this frame. The caller drops the count-in after Play or an error.
    pub fn update(&mut self, frame: Frame) -> Result<Option<Action>, &'static str> {
        let sample = frame.observation.filter(|s| s.fresh(frame.now));
        let paused =
            |s: Observation| matches!(s.state, PlaybackState::Ready | PlaybackState::Paused);
        let target = self.target;
        match self.phase {
            Phase::Preparing(since) | Phase::CueSent(since) => {
                if frame.failed || frame.now.saturating_duration_since(since) >= RECOVERY {
                    return Err(
                        "YouTube did not confirm the count-in cue. Press Play to continue.",
                    );
                }
                let Some(sample) = sample.filter(|_| !frame.pending) else {
                    return Ok(None);
                };
                let is_cue = match self.phase {
                    Phase::Preparing(_) => {
                        if sample.state == PlaybackState::Playing {
                            return Ok(Some(Action::Pause));
                        }
                        if !paused(sample) {
                            return Ok(None);
                        }
                        if sample.position.0.abs_diff(target) > 15 {
                            self.phase = Phase::CueSent(frame.now);
                            return Ok(Some(Action::Seek(target)));
                        }
                        true
                    }
                    Phase::CueSent(_) => {
                        if sample.observed_at <= since {
                            return Ok(None);
                        }
                        paused(sample)
                            && (target.saturating_sub(LAND_EARLY_MS)..=target + LAND_LATE_MS)
                                .contains(&sample.position.0)
                    }
                    Phase::Counting { .. } => unreachable!(),
                };
                if !is_cue {
                    return Err("YouTube moved before the count-in could start.");
                }
                let period = self.authored_period * 1000.0 / f64::from(sample.rate_milli.max(1));
                self.phase = Phase::Counting {
                    cue: sample,
                    until: frame.now + Duration::from_secs_f64(period * f64::from(self.pulses)),
                    period,
                };
                Ok(None)
            }
            Phase::Counting { cue, until, .. } => {
                if frame.failed
                    || !sample.is_some_and(|s| {
                        paused(s)
                            && s.discontinuity == cue.discontinuity
                            && s.position == cue.position
                            && s.rate_milli == cue.rate_milli
                    })
                {
                    return Err("The recording changed during count-in. Press Play to continue.");
                }
                Ok((!frame.pending && frame.now >= until).then_some(Action::Play))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        music::{Meter, Song},
        recording::{Milliseconds, clock::Clock},
        transport::Timeline,
    };

    #[test]
    fn playback_waits_for_the_latest_confirmed_paused_cue_and_uses_its_rate() {
        let began = Instant::now();
        let mut position = Timeline::new(&Song::blank()).position(0.0).unwrap();
        position.milli_bpm = 100_000;
        position.meter = Meter {
            beats: 6,
            denominator: 8,
        };
        let mut count = SeekCountIn::new(7000, position, 1, began);
        let mut clock = Clock::default();
        let mut step = |count: &mut SeekCountIn, elapsed, ms, state, sought, pending| {
            let now = began + Duration::from_millis(elapsed);
            clock.observe(Milliseconds(ms), 2000, state, now, sought);
            count
                .update(Frame {
                    now,
                    observation: clock.latest(),
                    pending,
                    failed: false,
                })
                .unwrap()
        };
        assert_eq!(
            step(&mut count, 0, 4200, PlaybackState::Playing, false, false),
            Some(Action::Pause)
        );
        assert_eq!(
            step(&mut count, 100, 4300, PlaybackState::Paused, false, true),
            None
        );
        assert_eq!(
            step(&mut count, 120, 4300, PlaybackState::Paused, false, false),
            Some(Action::Seek(7000))
        );
        // A second seek replaces the count-in while the first cue is still in flight.
        let mut count = SeekCountIn::new(9000, position, 1, began + Duration::from_millis(130));
        assert_eq!(
            step(&mut count, 140, 7000, PlaybackState::Paused, true, true),
            None
        );
        assert_eq!(
            step(&mut count, 180, 7000, PlaybackState::Paused, false, false),
            Some(Action::Seek(9000))
        );
        assert_eq!(
            step(&mut count, 200, 9000, PlaybackState::Paused, true, true),
            None
        );
        assert_eq!(
            step(&mut count, 370, 9000, PlaybackState::Paused, false, false),
            None
        );
        assert_eq!(count.remaining(began + Duration::from_millis(370)), Some(2));
        assert_eq!(
            step(&mut count, 1269, 9000, PlaybackState::Paused, false, false),
            None
        );
        assert_eq!(
            step(&mut count, 1270, 9000, PlaybackState::Paused, false, false),
            Some(Action::Play)
        );
    }

    #[test]
    fn a_native_seek_or_stale_observation_cannot_resume_the_old_count_in() {
        let began = Instant::now();
        let position = Timeline::new(&Song::blank()).position(0.0).unwrap();
        for changed in [false, true] {
            let mut count = SeekCountIn::new(7000, position, 1, began);
            let mut clock = Clock::default();
            clock.observe(Milliseconds(7000), 1000, PlaybackState::Paused, began, true);
            assert_eq!(
                count.update(Frame {
                    now: began,
                    observation: clock.latest(),
                    pending: false,
                    failed: false
                }),
                Ok(None)
            );
            let now = began + Duration::from_secs(3);
            if changed {
                clock.observe(Milliseconds(7400), 1000, PlaybackState::Paused, now, true);
            }
            assert!(
                count
                    .update(Frame {
                        now,
                        observation: clock.latest(),
                        pending: false,
                        failed: false
                    })
                    .is_err()
            );
        }
    }
}
