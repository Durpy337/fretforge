//! The logo shown while FretForge loads. Its glow follows the loading steps, then the logo fades
//! away over the finished window. Loading never waits for the animation.
use std::sync::{Arc, Mutex};

use eframe::egui::{Color32, Vec2, vec2};

use super::{
    design,
    preferences::{Preferences, Theme},
};

#[cfg(windows)]
mod windows;

/// Logo width and the space around it, in logical pixels.
const LOGO: f32 = 120.0;
const SIZE: f32 = 250.0;
const OUTLINE: f32 = 2.4;
/// Distance the finished glow reaches from the logo's edge, and its strength at that edge.
const REACH: f32 = 46.0;
const STRENGTH: f32 = 0.5;

#[derive(Clone, Copy, PartialEq)]
struct Colors {
    fill: Color32,
    outline: Color32,
    glow: Color32,
}

impl Colors {
    fn new(look: design::Look) -> Self {
        // The dark shades suit a floating logo in either theme.
        let p = look.palette(Theme::Dark);
        Self {
            fill: p.primary,
            outline: p.accent.lerp_to_gamma(Color32::WHITE, 0.6),
            glow: p.accent,
        }
    }
}

#[derive(Clone, Copy)]
struct State {
    colors: Colors,
    /// Finished share of the loading steps, from 0 to 1.
    progress: f32,
    reduced_motion: bool,
    ready: bool,
    closed: bool,
}

/// Reports loading steps to the logo. Dropping it takes the logo away, including when startup fails.
#[derive(Default)]
pub(crate) struct Splash(Option<Arc<Mutex<State>>>);

impl Splash {
    /// Shows the logo where the platform supports it. Startup continues either way.
    pub fn start(storage: Option<&std::path::Path>) -> Self {
        let preferences = Preferences::stored(storage).unwrap_or_default();
        let state = Arc::new(Mutex::new(State {
            colors: Colors::new(preferences.look),
            // Window and graphics setup is under way, and takes most of the time.
            progress: 0.45,
            reduced_motion: preferences.reduced_motion,
            ready: false,
            closed: false,
        }));
        #[cfg(windows)]
        if windows::show(state.clone()) {
            return Self(Some(state));
        }
        drop(state);
        Self(None)
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        if let Some(state) = &self.0
            && let Ok(mut state) = state.lock()
        {
            change(&mut state);
        }
    }

    pub fn progress(&self, share: f32) {
        self.change(|state| state.progress = share);
    }

    /// The first frame is drawn, so the logo can finish and fade.
    pub fn finish(&mut self) {
        self.change(|state| {
            state.progress = 1.0;
            state.ready = true;
        });
        self.0 = None;
    }
}

impl Drop for Splash {
    fn drop(&mut self) {
        self.change(|state| state.closed = true);
    }
}

/// Distance from every pixel to the logo's edge, negative inside. Measured once, so each frame
/// only looks up its color.
struct Artwork {
    side: usize,
    scale: f32,
    distance: Vec<f32>,
}

impl Artwork {
    fn new(scale: f32) -> Self {
        let side = (SIZE * scale).round() as usize;
        let unit = LOGO / 23.0 * scale;
        let middle = Vec2::splat(side as f32 / 2.0);
        let shapes =
            design::BRAND.map(|shape| shape.map(|(x, y)| middle + vec2(x - 12.5, y - 14.0) * unit));
        let distance = (0..side * side)
            .map(|index| {
                let point = vec2((index % side) as f32 + 0.5, (index / side) as f32 + 0.5);
                shapes
                    .iter()
                    .map(|shape| edge_distance(shape, point))
                    .fold(f32::MAX, f32::min)
            })
            .collect();
        Self {
            side,
            scale,
            distance,
        }
    }

    /// Writes premultiplied blue, green, red and alpha bytes.
    fn paint(&self, pixels: &mut [u8], colors: Colors, glow: f32) {
        let line = OUTLINE * self.scale;
        let reach = REACH * self.scale * (0.35 + 0.65 * glow);
        for (pixel, &distance) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(&self.distance) {
            // One pixel of blending keeps each edge smooth.
            let logo = (line + 0.5 - distance).clamp(0.0, 1.0);
            let fill = (0.5 - distance).clamp(0.0, 1.0);
            let near = (1.0 - (distance - line).max(0.0) / reach).max(0.0);
            let halo = near * near * STRENGTH * glow * (1.0 - logo);
            let mix = |channel: fn(&Color32) -> u8| {
                let solid = f32::from(channel(&colors.outline)) * (1.0 - fill)
                    + f32::from(channel(&colors.fill)) * fill;
                (solid * logo + f32::from(channel(&colors.glow)) * halo).round() as u8
            };
            pixel[0] = mix(Color32::b);
            pixel[1] = mix(Color32::g);
            pixel[2] = mix(Color32::r);
            pixel[3] = ((logo + halo) * 255.0).round() as u8;
        }
    }
}

fn edge_distance(shape: &[Vec2], point: Vec2) -> f32 {
    let mut nearest = f32::MAX;
    let mut inside = false;
    let mut from = shape[shape.len() - 1];
    for &to in shape {
        let edge = to - from;
        let share = ((point - from).dot(edge) / edge.length_sq()).clamp(0.0, 1.0);
        nearest = nearest.min((point - from - edge * share).length());
        if (from.y > point.y) != (to.y > point.y)
            && point.x < from.x + edge.x * (point.y - from.y) / edge.y
        {
            inside = !inside;
        }
        from = to;
    }
    if inside { -nearest } else { nearest }
}

/// What the logo looks like at one moment.
#[derive(Clone, Copy)]
struct Motion {
    glow: f32,
    opacity: f32,
}

impl Motion {
    const START: Self = Self {
        glow: 0.0,
        opacity: 1.0,
    };
    const FADE: f32 = 0.28;

    /// Advances by `elapsed` seconds. Returns false once the logo should be gone.
    fn step(&mut self, state: &State, elapsed: f32) -> bool {
        if state.closed && !state.ready {
            return false;
        }
        if state.reduced_motion {
            self.glow = 1.0;
            return !state.ready;
        }
        let speed = if state.ready { 14.0 } else { 2.5 };
        self.glow += (state.progress - self.glow) * (1.0 - (-elapsed * speed).exp());
        if state.ready && self.glow > 0.96 {
            self.opacity -= elapsed / Self::FADE;
        }
        self.opacity > 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(progress: f32) -> State {
        State {
            colors: Colors::new(design::Look::default()),
            progress,
            reduced_motion: false,
            ready: progress == 1.0,
            closed: progress == 1.0,
        }
    }

    #[test]
    fn the_glow_follows_the_logo_edge_and_never_reaches_the_window_edge() {
        let art = Artwork::new(1.25);
        let mut pixels = vec![0; art.side * art.side * 4];
        art.paint(&mut pixels, state(1.0).colors, 1.0);
        let alpha = |index: usize| pixels[index * 4 + 3];
        for step in 0..art.side {
            let last = art.side - 1;
            for index in [
                step,
                last * art.side + step,
                step * art.side,
                step * art.side + last,
            ] {
                assert_eq!(alpha(index), 0);
            }
        }
        // Equal distances from the outline are equally bright, whatever the direction.
        for (index, &distance) in art.distance.iter().enumerate() {
            if distance > 4.0 * art.scale {
                assert!(f32::from(alpha(index)) <= 255.0 * STRENGTH);
            }
            if distance < 0.0 {
                assert_eq!(alpha(index), 255);
            }
            let [b, g, r, a] = pixels[index * 4..index * 4 + 4] else {
                unreachable!()
            };
            assert!(b <= a && g <= a && r <= a, "not premultiplied");
        }
        art.paint(&mut pixels, state(0.0).colors, 0.0);
        for (index, &distance) in art.distance.iter().enumerate() {
            if distance > 4.0 * art.scale {
                assert_eq!(pixels[index * 4 + 3], 0, "no glow before loading");
            }
        }
    }

    #[test]
    fn the_glow_grows_with_loading_and_the_logo_leaves_quickly_when_ready() {
        let mut motion = Motion::START;
        for _ in 0..120 {
            assert!(motion.step(&state(0.5), 0.016));
        }
        assert!((0.4..=0.5).contains(&motion.glow));
        assert_eq!(motion.opacity, 1.0);
        let mut frames = 0;
        while motion.step(&state(1.0), 0.016) {
            frames += 1;
        }
        assert!(frames < 40, "{frames}");
    }

    #[test]
    fn reduced_motion_and_failed_startup_remove_the_logo_at_once() {
        let mut calm = state(0.5);
        calm.reduced_motion = true;
        let mut motion = Motion::START;
        assert!(motion.step(&calm, 0.016));
        assert_eq!(motion.glow, 1.0);
        calm.ready = true;
        assert!(!motion.step(&calm, 0.016));
        let mut failed = state(0.2);
        failed.closed = true;
        assert!(!Motion::START.clone().step(&failed, 0.016));
    }
}
