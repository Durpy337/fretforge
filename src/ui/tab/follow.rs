//! UI-only following state. Playback positions are sampled by the caller.
#[derive(Default)]
pub(super) struct Follow {
    pub was_playing: bool,
    pub last_tick: Option<f64>,
    pub last_measure: Option<usize>,
    idle_since: Option<f64>,
    motion: Option<ScrollMotion>,
}

struct ScrollMotion {
    from: f32,
    to: f32,
    since: f64,
}

impl Follow {
    pub fn reset_motion(&mut self) {
        self.motion = None;
    }

    pub fn touch(&mut self, now: f64) {
        self.idle_since = Some(now);
    }

    pub fn idle_elapsed(&mut self, now: f64, delay: f64) -> bool {
        now - *self.idle_since.get_or_insert(now) >= delay
    }

    pub fn wrapped(&mut self, from: f32, to: f32, now: f64, animate: bool) -> (f32, bool) {
        if !animate || (to - from).abs() <= 0.5 {
            self.motion = None;
            return (to, false);
        }
        let motion = self.motion.get_or_insert(ScrollMotion {
            from,
            to,
            since: now,
        });
        if (motion.to - to).abs() > 0.5 {
            *motion = ScrollMotion {
                from,
                to,
                since: now,
            };
        }
        let t = ((now - motion.since) / 0.18).clamp(0.0, 1.0) as f32;
        let y = egui_lerp(motion.from, motion.to, 1.0 - (1.0 - t).powi(3));
        if t >= 1.0 {
            self.motion = None;
        }
        (y, t < 1.0)
    }
}

fn egui_lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

pub(super) fn wrapped_target(layout: &super::layout::Layout, tick: f64) -> eframe::egui::Vec2 {
    layout
        .point_at(tick)
        .map_or(eframe::egui::Vec2::ZERO, |(index, _)| {
            eframe::egui::vec2(0.0, (layout.systems[index].top - 4.0).max(0.0))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_delay_restarts_and_is_independent_per_viewport() {
        let mut a = Follow::default();
        let mut b = Follow::default();
        a.touch(10.0);
        assert!(!a.idle_elapsed(12.99, 3.0));
        a.touch(12.99);
        assert!(!a.idle_elapsed(15.98, 3.0));
        assert!(a.idle_elapsed(16.0, 3.0));
        assert!(!b.idle_elapsed(16.0, 3.0));
    }

    #[test]
    fn scrolling_finishes_at_target_and_discontinuity_cancels_motion() {
        let mut follow = Follow::default();
        assert_eq!(follow.wrapped(0.0, 100.0, 4.0, true), (0.0, true));
        let (y, pending) = follow.wrapped(0.0, 100.0, 4.09, true);
        assert!(pending && (y - 87.5).abs() < 0.01);
        assert_eq!(follow.wrapped(y, 100.0, 4.181, true), (100.0, false));
        follow.wrapped(100.0, 200.0, 4.2, true);
        assert_eq!(follow.wrapped(130.0, 500.0, 4.23, false), (500.0, false));
    }
}
