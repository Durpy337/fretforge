//! Confirmed recording time is a media axis, independent of the score and audio device.
use std::time::{Duration, Instant};

use super::Milliseconds;

pub const FRESHNESS: Duration = Duration::from_millis(850);
const MAX_DISPLAY_LEAD: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackState {
    Ready,
    Playing,
    Paused,
    Buffering,
    Ended,
}

/// Timestamp and rate are sampled from the recording player. The observation time
/// is when the app received them. Only display time may interpolate.
#[derive(Clone, Copy, Debug)]
pub struct Observation {
    pub position: Milliseconds,
    pub observed_at: Instant,
    pub rate_milli: u16,
    pub state: PlaybackState,
    pub discontinuity: u64,
    advancing: bool,
}

impl Observation {
    pub fn fresh(self, now: Instant) -> bool {
        now.saturating_duration_since(self.observed_at) <= FRESHNESS
    }

    /// A synchronization anchor can only use an actual, settled player sample.
    pub fn capture_time(self, now: Instant, command_pending: bool) -> Option<Milliseconds> {
        (!command_pending
            && self.fresh(now)
            && match self.state {
                PlaybackState::Buffering => false,
                PlaybackState::Playing => self.advancing,
                PlaybackState::Ready | PlaybackState::Paused | PlaybackState::Ended => true,
            })
        .then_some(self.position)
    }

    pub fn can_interpolate(self, now: Instant) -> bool {
        self.state == PlaybackState::Playing && self.advancing && self.fresh(now)
    }

    /// Bounded, fractional media milliseconds for the visual score projection.
    pub fn projected_ms(self, now: Instant) -> f64 {
        let offset = if self.can_interpolate(now) {
            now.saturating_duration_since(self.observed_at)
                .min(MAX_DISPLAY_LEAD)
                .as_secs_f64()
                * f64::from(self.rate_milli)
        } else {
            0.0
        };
        self.position.0 as f64 + offset
    }

    pub fn display_time(
        self,
        now: Instant,
        duration: Option<Milliseconds>,
        held: bool,
    ) -> Milliseconds {
        if held || !self.can_interpolate(now) {
            return self.position;
        }
        let elapsed_ms = now
            .saturating_duration_since(self.observed_at)
            .min(MAX_DISPLAY_LEAD)
            .as_millis() as u64;
        let estimated = self
            .position
            .0
            .saturating_add(elapsed_ms * u64::from(self.rate_milli) / 1000);
        Milliseconds(duration.map_or(estimated, |duration| estimated.min(duration.0)))
    }
}

#[derive(Default)]
pub struct Clock {
    latest: Option<Observation>,
}

impl Clock {
    pub fn latest(&self) -> Option<Observation> {
        self.latest
    }

    pub fn observe(
        &mut self,
        position: Milliseconds,
        rate_milli: u16,
        state: PlaybackState,
        now: Instant,
        sought: bool,
    ) {
        let old = self.latest;
        let jumped = sought
            || old.is_some_and(|old| {
                let elapsed = now.saturating_duration_since(old.observed_at).as_millis();
                let old_rate = u128::from(old.rate_milli.max(rate_milli));
                let distance = position.0.saturating_sub(old.position.0);
                position.0 < old.position.0
                    || u128::from(distance) > 1_000 + elapsed.saturating_mul(old_rate) / 1000
            });
        let advancing = !jumped
            && old.is_some_and(|old| {
                old.fresh(now) && old.state == PlaybackState::Playing && position.0 > old.position.0
            });
        self.latest = Some(Observation {
            position,
            observed_at: now,
            rate_milli,
            state,
            discontinuity: old
                .map_or(0, |observation| observation.discontinuity)
                .wrapping_add(u64::from(jumped)),
            advancing,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PlaybackState::*;

    #[test]
    fn only_fresh_advancing_playback_can_interpolate() {
        let start = Instant::now();
        let mut clock = Clock::default();
        clock.observe(Milliseconds(0), 1500, Playing, start, false);
        let confirmed_at = start + Duration::from_millis(250);
        clock.observe(Milliseconds(375), 1500, Playing, confirmed_at, false);
        let observation = clock.latest().unwrap();
        let later = confirmed_at + Duration::from_millis(500);
        assert_eq!(observation.position, Milliseconds(375));
        assert_eq!(
            observation.display_time(later, None, false),
            Milliseconds(825)
        );
        assert_eq!(
            observation.display_time(later, Some(Milliseconds(600)), false),
            Milliseconds(600)
        );
        assert_eq!(
            observation.display_time(later, None, true),
            Milliseconds(375)
        );
        let stale = confirmed_at + FRESHNESS + Duration::from_millis(1);
        assert!(!observation.fresh(stale));
        assert_eq!(
            observation.display_time(stale, None, false),
            Milliseconds(375)
        );
        clock.observe(Milliseconds(375), 1500, Playing, stale, false);
        assert_eq!(
            clock
                .latest()
                .unwrap()
                .display_time(stale + Duration::from_millis(1), None, false),
            Milliseconds(375)
        );
    }

    #[test]
    fn marker_capture_excludes_estimates_stale_and_unsettled_states() {
        let start = Instant::now();
        let mut clock = Clock::default();
        clock.observe(Milliseconds(1000), 1000, Playing, start, false);
        assert_eq!(clock.latest().unwrap().capture_time(start, false), None);
        let confirmed = start + Duration::from_millis(250);
        clock.observe(Milliseconds(1250), 1000, Playing, confirmed, false);
        let sample = clock.latest().unwrap();
        let later = confirmed + Duration::from_millis(100);
        assert_eq!(sample.capture_time(later, false), Some(Milliseconds(1250)));
        assert_eq!(sample.capture_time(later, true), None);
        assert_eq!(sample.capture_time(later + FRESHNESS, false), None);
        clock.observe(Milliseconds(1250), 1000, Buffering, later, false);
        assert_eq!(clock.latest().unwrap().capture_time(later, false), None);
        clock.observe(Milliseconds(100), 1000, Paused, later, true);
        assert_eq!(
            clock.latest().unwrap().capture_time(later, false),
            Some(Milliseconds(100))
        );
    }

    #[test]
    fn interruptions_are_frozen_and_skips_are_counted() {
        let start = Instant::now();
        let mut clock = Clock::default();
        clock.observe(Milliseconds(3_000), 1000, Playing, start, false);
        let mut time = start;
        for state in [Buffering, Paused, Ended] {
            time += Duration::from_millis(250);
            clock.observe(Milliseconds(3_010), 1000, state, time, false);
            assert_eq!(
                clock.latest().unwrap().display_time(
                    time + Duration::from_millis(250),
                    None,
                    false
                ),
                Milliseconds(3_010)
            );
        }
        clock.observe(Milliseconds(1_000), 1000, Paused, time, false);
        assert_eq!(clock.latest().unwrap().discontinuity, 1);
        clock.observe(Milliseconds(1_100), 1000, Paused, time, true);
        assert_eq!(clock.latest().unwrap().discontinuity, 2);
    }
}
