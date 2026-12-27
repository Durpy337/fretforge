//! Finds the notes sounding at the playback position and fades them after release.
//!
//! The position always comes from the playback clock. Frame time only drives the visual fade, so
//! the glow can never move the playhead.
use std::collections::HashMap;

use fretforge::music::Tick;
use uuid::Uuid;

use crate::ui::design::motion::NOTE_RELEASE;

/// Generous bound on playback speed, used to tell normal progress from a jump.
const FASTEST: f64 = 4.0;

/// Authored sounding ranges in onset order.
#[derive(Default)]
pub(super) struct Spans(Vec<Span>);

struct Span {
    start: Tick,
    end: Tick,
    /// Latest end among this span and all earlier ones. It bounds the backward search.
    latest: Tick,
    note: Uuid,
}

impl Spans {
    pub fn new(notes: impl IntoIterator<Item = (Tick, Tick, Uuid)>) -> Self {
        let mut spans: Vec<_> = notes
            .into_iter()
            .map(|(start, end, note)| Span {
                start,
                end: end.max(start + 1),
                latest: 0,
                note,
            })
            .collect();
        spans.sort_by_key(|span| span.start);
        let mut latest = 0;
        for span in &mut spans {
            latest = latest.max(span.end);
            span.latest = latest;
        }
        Self(spans)
    }

    /// Visits notes that started by `tick` and ended after `since`, latest onset first.
    fn visit(&self, since: f64, tick: f64, mut visit: impl FnMut(&Span)) {
        let started = self.0.partition_point(|span| span.start as f64 <= tick);
        for span in self.0[..started].iter().rev() {
            if span.latest as f64 <= since {
                break;
            }
            if span.end as f64 > since {
                visit(span);
            }
        }
    }
}

/// One playback frame. `tick` is absent unless music is currently advancing.
#[derive(Clone, Copy)]
pub(super) struct Frame {
    pub tick: Option<f64>,
    pub milli_bpm: u32,
    pub jump: bool,
    pub now: f64,
    pub fade: bool,
}

#[derive(Default)]
pub(super) struct Glow {
    last: Option<(f64, f64)>,
    held: Vec<Uuid>,
    released: Vec<(Uuid, f64)>,
}

impl Glow {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Advances to a frame and returns the strength of each lit note, from 0 to 1.
    pub fn advance(&mut self, spans: &Spans, frame: Frame) -> HashMap<Uuid, f32> {
        let Some(tick) = frame.tick else {
            self.clear();
            return HashMap::new();
        };
        let continues = !frame.jump
            && self.last.is_some_and(|(last, at)| {
                let per_second = f64::from(frame.milli_bpm) / 60_000.0 * 480.0;
                let reach = (frame.now - at).max(0.0) * per_second * FASTEST + 1.0;
                (0.0..=reach).contains(&(tick - last))
            });
        let since = match self.last {
            Some((last, _)) if continues => last,
            _ => {
                self.clear();
                tick
            }
        };
        self.last = Some((tick, frame.now));
        self.held.clear();
        let (held, released) = (&mut self.held, &mut self.released);
        released.retain(|&(_, at)| frame.now - at < f64::from(NOTE_RELEASE));
        spans.visit(since, tick, |span| {
            if span.end as f64 > tick {
                held.push(span.note);
            } else if frame.fade {
                // This also catches notes short enough to start and end between two frames.
                released.push((span.note, frame.now));
            }
        });
        let mut levels: HashMap<_, _> = released
            .iter()
            .map(|&(note, at)| {
                // Easing out keeps a tail visible without competing with the next full-strength flash.
                let left = 1.0 - (frame.now - at) as f32 / NOTE_RELEASE;
                (note, left.clamp(0.0, 1.0).powi(2))
            })
            .collect();
        levels.extend(held.iter().map(|&note| (note, 1.0)));
        levels
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(tick: f64, now: f64) -> Frame {
        Frame {
            tick: Some(tick),
            milli_bpm: 120_000,
            jump: false,
            now,
            fade: true,
        }
    }

    fn study() -> (Spans, [Uuid; 4]) {
        let id = [1, 2, 3, 4].map(Uuid::from_u128);
        // A two-note chord with unequal ends, a very short grace note, then a later note.
        let spans = Spans::new([
            (960, 1440, id[3]),
            (0, 480, id[0]),
            (0, 960, id[1]),
            (482, 485, id[2]),
        ]);
        (spans, id)
    }

    #[test]
    fn a_chord_lights_together_and_each_note_fades_slowly_after_its_own_release() {
        let (spans, id) = study();
        let mut glow = Glow::default();
        let lit = glow.advance(&spans, frame(470.0, 1.0));
        assert_eq!(lit, HashMap::from([(id[0], 1.0), (id[1], 1.0)]));
        // The release and the whole grace note fall between two frames.
        let lit = glow.advance(&spans, frame(486.0, 1.0167));
        assert_eq!(lit.len(), 3);
        assert!(lit.values().all(|&level| level == 1.0));
        let lit = glow.advance(&spans, frame(678.0, 1.2167));
        assert!((lit[&id[0]] - 0.25).abs() < 0.01 && (lit[&id[2]] - 0.25).abs() < 0.01);
        assert_eq!(lit[&id[1]], 1.0);
        let lit = glow.advance(&spans, frame(871.0, 1.4177));
        assert_eq!(lit, HashMap::from([(id[1], 1.0)]));
        // A new note is at full strength on its first frame. There is no fade in.
        let lit = glow.advance(&spans, frame(960.0, 1.51));
        assert_eq!(lit[&id[3]], 1.0);
    }

    #[test]
    fn seeking_looping_and_stopping_leave_no_stale_notes() {
        let (spans, id) = study();
        for (tick, jump, expected) in [
            (0.0, false, vec![id[0], id[1]]),
            (1000.0, false, vec![id[3]]),
            (500.0, true, vec![id[1]]),
        ] {
            let mut glow = Glow::default();
            glow.advance(&spans, frame(470.0, 1.0));
            glow.advance(&spans, frame(486.0, 1.0167));
            let next = Frame {
                jump,
                ..frame(tick, 1.0334)
            };
            let lit = glow.advance(&spans, next);
            assert_eq!(lit, expected.into_iter().map(|note| (note, 1.0)).collect());
        }
        let mut glow = Glow::default();
        glow.advance(&spans, frame(470.0, 1.0));
        let stopped = Frame {
            tick: None,
            ..frame(0.0, 1.01)
        };
        assert!(glow.advance(&spans, stopped).is_empty());
        assert!(glow.held.is_empty() && glow.released.is_empty());
    }

    #[test]
    fn reduced_motion_switches_notes_off_without_a_fade() {
        let (spans, id) = study();
        let mut glow = Glow::default();
        for (tick, now) in [(470.0, 1.0), (486.0, 1.0167)] {
            let still = Frame {
                fade: false,
                ..frame(tick, now)
            };
            let lit = glow.advance(&spans, still);
            assert_eq!(lit.contains_key(&id[0]), tick < 480.0);
            assert_eq!(lit[&id[1]], 1.0);
        }
    }
}
