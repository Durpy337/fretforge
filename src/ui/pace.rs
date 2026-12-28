//! Keeps continuous drawing smooth without a busy processor.
//!
//! With vertical sync, some graphics drivers wait for the display by spinning, which holds a full
//! core for a frame that takes about a millisecond to draw. Sleeping through most of that wait
//! gives the same frame rate for a fraction of the processor time. Musical clocks are unaffected.
use std::time::{Duration, Instant};

/// Frames measured before the display's interval is trusted.
const SAMPLES: usize = 24;
/// Time kept free before the display needs the frame.
const MARGIN: f32 = 0.0015;
/// Slower than this is not continuous drawing.
const CONTINUOUS: f32 = 0.040;
/// Extra room after a late frame.
const LATE: f32 = 0.0005;
/// Room given back by each frame on time. A single late frame is forgotten after 3600 of them.
const RECOVER: f32 = LATE / 3600.0;
/// This much extra room means the measured interval no longer holds.
const REMEASURE: f32 = 0.006;

#[derive(Default)]
pub(super) struct Pace {
    last: Option<Instant>,
    /// Sleep in the previous frame, which its measured drawing time includes.
    slept: f32,
    samples: Vec<f32>,
    period: Option<f32>,
    margin: f32,
}

impl Pace {
    /// Call at the start of a frame. `work` is how long the previous frame took to draw.
    pub fn wait(&mut self, work: Option<f32>) {
        let now = Instant::now();
        let gap = self
            .last
            .replace(now)
            .map(|last| (now - last).as_secs_f32());
        let work = (work.unwrap_or(0.0) - self.slept).max(0.0);
        let pause = self.pause(gap, work);
        self.slept = 0.0;
        if !pause.is_zero() {
            std::thread::sleep(pause);
            self.slept = now.elapsed().as_secs_f32();
        }
    }

    fn pause(&mut self, gap: Option<f32>, work: f32) -> Duration {
        let Some(gap) = gap.filter(|gap| *gap < CONTINUOUS) else {
            // Drawing stopped, and the window may be on another display when it resumes.
            *self = Self {
                last: self.last,
                ..Self::default()
            };
            return Duration::ZERO;
        };
        let Some(period) = self.period else {
            self.samples.push(gap);
            if self.samples.len() == SAMPLES {
                self.samples.sort_by(f32::total_cmp);
                self.period = Some(self.samples[SAMPLES / 2]);
                self.samples.clear();
            }
            return Duration::ZERO;
        };
        // A late frame costs smoothness, so give the display more room for a while.
        if gap > period * 1.4 {
            self.margin += LATE;
            if self.margin > REMEASURE {
                self.period = None;
                self.margin = 0.0;
                return Duration::ZERO;
            }
        } else {
            self.margin = (self.margin - RECOVER).max(0.0);
        }
        let spare = period - work - MARGIN - self.margin;
        Duration::from_secs_f32(spare.clamp(0.0, period * 0.75))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steady(pace: &mut Pace, gap: f32) {
        for _ in 0..SAMPLES {
            assert!(pace.pause(Some(gap), 0.001).is_zero());
        }
    }

    #[test]
    fn sleeps_only_during_steady_drawing_and_leaves_room_for_the_next_frame() {
        let mut pace = Pace::default();
        assert!(pace.pause(None, 0.0).is_zero());
        steady(&mut pace, 1.0 / 60.0);
        let pause = pace.pause(Some(1.0 / 60.0), 0.002).as_secs_f32();
        assert!(pause > 0.008 && pause + 0.002 + MARGIN <= 1.0 / 60.0 + 1e-4);
        // Work that fills the frame leaves nothing to sleep through.
        assert!(pace.pause(Some(1.0 / 60.0), 0.016).is_zero());
        // An idle stretch starts over.
        assert!(pace.pause(Some(0.5), 0.0).is_zero());
        assert!(pace.pause(Some(1.0 / 60.0), 0.0).is_zero());
    }

    #[test]
    fn late_frames_shorten_the_sleep_and_then_measure_again() {
        let mut pace = Pace::default();
        steady(&mut pace, 0.007);
        let before = pace.pause(Some(0.007), 0.001);
        let after = pace.pause(Some(0.014), 0.001);
        assert!(after < before);
        for _ in 0..12 {
            pace.pause(Some(0.014), 0.001);
        }
        assert!(pace.period.is_none());
    }

    #[test]
    fn the_sleep_recovers_after_late_frames() {
        let mut pace = Pace::default();
        steady(&mut pace, 0.007);
        let full = pace.pause(Some(0.007), 0.001);
        for _ in 0..4 {
            pace.pause(Some(0.014), 0.001);
        }
        let short = pace.pause(Some(0.007), 0.001);
        assert!(short + Duration::from_micros(1900) < full);
        for _ in 0..15000 {
            pace.pause(Some(0.007), 0.001);
        }
        assert_eq!(pace.pause(Some(0.007), 0.001), full);
    }

    #[test]
    fn an_unsynchronized_display_is_never_slowed() {
        let mut pace = Pace::default();
        steady(&mut pace, 0.0012);
        assert!(pace.pause(Some(0.0012), 0.001).is_zero());
    }
}
