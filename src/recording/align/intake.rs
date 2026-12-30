//! Joins captured sound with the player's own time, so only the video itself is heard once.
//!
//! Sound arrives without knowing what is on screen. The player reports its position a few times a
//! second. Sound counts only between two reports that show the video playing at normal speed.
//! Pauses, loading and advertisements are therefore left out, replayed parts are ignored, and lost
//! sound becomes silence of the same length.
use std::collections::VecDeque;

use super::{Heard, Listener};

/// Two reports further apart than this say nothing about the time between them.
const REPORTS: f64 = 2.0;
/// Accepted difference between elapsed time and elapsed video.
const UNEVEN: f64 = 0.3;
/// Smaller holes between pieces of sound are jitter in their times.
const JITTER: f64 = 0.03;
/// A larger step ahead leaves music unheard.
const SKIP: f64 = 2.0;
/// How long sound may arrive after its time.
const LATE: f64 = 0.5;
/// Reports on each side that decide the exact time of a moment.
const NEAR: usize = 20;

/// One report of the player. Both times are in seconds.
#[derive(Clone, Copy, Debug)]
pub struct Moment {
    /// On the clock that also times the sound.
    pub at: f64,
    /// Within the video.
    pub position: f64,
    /// Whether the video itself plays, at normal speed and with sound.
    pub playing: bool,
}

struct Piece {
    at: f64,
    samples: VecDeque<f32>,
}

enum Span {
    Playing(Moment, Moment),
    Break,
}

/// Sound without a break. Pairs of heard seconds and the difference to the video's time.
struct Run {
    first: f64,
    marks: Vec<(f64, f64)>,
}

pub struct Intake {
    rate: f64,
    listener: Listener,
    fed: u64,
    sound: VecDeque<Piece>,
    spans: VecDeque<Span>,
    last: Option<Moment>,
    /// End of the newest sound.
    newest: f64,
    /// Where the open run continues, on the sound's clock.
    next: Option<f64>,
    reached: f64,
    ahead: bool,
    runs: Vec<Run>,
}

impl Intake {
    pub fn new(rate: u32) -> Self {
        Self {
            rate: f64::from(rate),
            listener: Listener::new(rate),
            fed: 0,
            sound: VecDeque::new(),
            spans: VecDeque::new(),
            last: None,
            newest: f64::NEG_INFINITY,
            next: None,
            reached: 0.0,
            ahead: false,
            runs: Vec::new(),
        }
    }

    /// Mono samples whose first one sounded at `at`.
    pub fn sound(&mut self, at: f64, samples: impl IntoIterator<Item = f32>) {
        let samples: VecDeque<f32> = samples.into_iter().collect();
        self.newest = at + samples.len() as f64 / self.rate;
        self.sound.push_back(Piece { at, samples });
    }

    pub fn report(&mut self, moment: Moment) {
        let span = self
            .last
            .replace(moment)
            .filter(|last| last.playing && moment.playing)
            .filter(|last| {
                let wall = moment.at - last.at;
                let video = moment.position - last.position;
                wall < REPORTS && video > 0.0 && (video - wall).abs() < UNEVEN
            })
            .map_or(Span::Break, |last| Span::Playing(last, moment));
        self.spans.push_back(span);
    }

    /// Listens to everything that is confirmed by now.
    pub fn advance(&mut self, now: f64) {
        while let Some(span) = self.spans.front() {
            if let Span::Playing(_, to) = span
                && self.newest < to.at
                && now < to.at + LATE
            {
                return;
            }
            match self.spans.pop_front() {
                Some(Span::Playing(from, to)) => self.play(from, to),
                _ => self.next = None,
            }
        }
        // Nothing before the latest report can still be confirmed.
        let unused = self.last.map_or(now - REPORTS, |last| last.at) - JITTER;
        while self
            .sound
            .front()
            .is_some_and(|piece| self.end(piece) < unused)
        {
            self.sound.pop_front();
        }
    }

    /// The part of the video heard so far, in seconds from its start.
    pub fn reached(&self) -> f64 {
        self.reached
    }

    /// Whether the video plays beyond a part that was not heard yet.
    pub fn ahead(&self) -> bool {
        self.ahead
    }

    pub fn finish(mut self) -> Take {
        self.advance(f64::INFINITY);
        Take {
            heard: self.listener.finish(),
            runs: self.runs,
        }
    }

    fn heard(&self) -> f64 {
        self.fed as f64 / self.rate
    }

    fn end(&self, piece: &Piece) -> f64 {
        piece.at + piece.samples.len() as f64 / self.rate
    }

    fn play(&mut self, from: Moment, to: Moment) {
        let start = if let Some(next) = self.next {
            next
        } else {
            self.ahead = from.position > self.reached + SKIP;
            if self.ahead || to.position <= self.reached {
                return;
            }
            let position = from.position.max(self.reached);
            self.silence(position - self.reached);
            self.runs.push(Run {
                first: self.heard(),
                marks: Vec::new(),
            });
            from.at + position - from.position
        };
        self.next = Some(self.take(start, to.at));
        self.reached = to.position;
        let heard = self.heard();
        if let Some(run) = self.runs.last_mut() {
            run.marks.push((heard, to.position - heard));
        }
    }

    /// Listens to the sound between two times. Returns where it ended.
    fn take(&mut self, mut at: f64, to: f64) -> f64 {
        let sample = 1.0 / self.rate;
        // A run starts exactly. Later pieces follow each other in spite of small jitter.
        let mut early = if self.next.is_some() { JITTER } else { 0.0 };
        while at + sample <= to {
            let Some(piece) = self.sound.front() else {
                self.silence(to - at);
                return to;
            };
            let (start, end) = (piece.at, self.end(piece));
            if end <= at - early || piece.samples.is_empty() {
                self.sound.pop_front();
                continue;
            }
            if start > at + JITTER {
                let until = start.min(to);
                self.silence(until - at);
                at = until;
                continue;
            }
            let skip = if start < at - early {
                ((at - start) * self.rate) as usize
            } else {
                0
            };
            let Some(piece) = self.sound.front_mut() else {
                break;
            };
            piece.samples.drain(..skip.min(piece.samples.len()));
            // At least one, or rounding could keep the loop here forever.
            let count = (((to - at) * self.rate).round() as usize)
                .max(1)
                .min(piece.samples.len());
            let taken: Vec<f32> = piece.samples.drain(..count).collect();
            piece.at = start + (skip + count) as f64 * sample;
            self.listener.push(&taken);
            self.fed += count as u64;
            at += count as f64 * sample;
            early = JITTER;
        }
        at
    }

    fn silence(&mut self, seconds: f64) {
        let count = (seconds * self.rate).max(0.0) as usize;
        self.listener.push(&vec![0.0; count]);
        self.fed += count as u64;
    }
}

/// Everything heard, with the video's time for each moment.
pub struct Take {
    pub heard: Heard,
    runs: Vec<Run>,
}

impl Take {
    /// Seconds within the video for a time in [`Heard`].
    pub fn video_seconds(&self, heard: f64) -> f64 {
        let index = self.runs.partition_point(|run| run.first <= heard);
        let Some(run) = self.runs.get(index.saturating_sub(1)) else {
            return heard;
        };
        let near = run.marks.partition_point(|mark| mark.0 < heard);
        let marks = &run.marks[near
            .saturating_sub(NEAR)
            .min(run.marks.len().saturating_sub(NEAR))
            ..(near + NEAR).min(run.marks.len())];
        let mut offsets: Vec<f64> = marks.iter().map(|mark| mark.1).collect();
        offsets.sort_by(f64::total_cmp);
        heard + offsets.get(offsets.len() / 2).copied().unwrap_or(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::STRIKE;
    use super::*;

    const RATE: u32 = 8000;

    /// A video with a click every half second, and a room that hears whatever plays.
    struct Room {
        intake: Intake,
        now: f64,
    }

    impl Room {
        fn new() -> Self {
            Self {
                intake: Intake::new(RATE),
                now: 100.0,
            }
        }

        /// Plays from `position`. Without `video`, an advertisement with its own clicks plays.
        fn play(&mut self, position: f64, seconds: f64, video: bool, lost: bool) {
            for step in 0..(seconds * 100.0) as usize {
                let passed = step as f64 / 100.0;
                if step % 25 == 0 {
                    // Reports are never perfectly on time.
                    let late = [0.0, 0.004, 0.012, 0.002][step / 25 % 4];
                    self.intake.report(Moment {
                        at: self.now + late,
                        position: position + passed,
                        playing: video,
                    });
                }
                if !(lost && (1.0..1.6).contains(&passed)) {
                    let every = if video { RATE / 2 } else { RATE / 7 };
                    let first = ((position + passed) * f64::from(RATE)).round() as u32;
                    let samples = (first..first + RATE / 100).map(|sample| {
                        let since = sample % every;
                        let ring = (-(since as f32) / 60.0).exp();
                        ring * 0.5 * (since as f32 * 1.3).sin()
                    });
                    self.intake.sound(self.now + 0.003, samples);
                }
                self.now += 0.01;
                self.intake.advance(self.now);
            }
        }

        fn rest(&mut self, position: f64, seconds: f64) {
            for _ in 0..(seconds * 4.0) as usize {
                self.intake.report(Moment {
                    at: self.now,
                    position,
                    playing: false,
                });
                self.now += 0.25;
                self.intake.advance(self.now);
            }
        }

        /// Times of the strikes in the video.
        fn clicks(self) -> (Vec<f64>, f64) {
            let take = self.intake.finish();
            let strikes = &take.heard.strikes;
            let clicks = (1..strikes.len() - 1)
                .filter(|&i| {
                    strikes[i] > 0.5 && strikes[i] >= strikes[i - 1] && strikes[i] > strikes[i + 1]
                })
                .map(|i| take.video_seconds(i as f64 * STRIKE))
                .collect();
            (clicks, take.heard.seconds())
        }
    }

    fn on_the_beat(clicks: &[f64]) {
        for click in clicks {
            let off = (click * 2.0 - (click * 2.0).round()).abs() / 2.0;
            assert!(off < 0.02, "{click} in {clicks:?}");
        }
    }

    #[test]
    fn pauses_and_advertisements_are_left_out() {
        let mut room = Room::new();
        room.play(0.0, 6.0, false, false);
        room.play(0.0, 5.0, true, false);
        room.rest(5.0, 3.0);
        room.play(5.0, 4.0, true, false);
        room.play(3.0, 2.0, false, false);
        room.play(9.0, 5.0, true, false);
        assert!((room.intake.reached() - 13.75).abs() < 0.02);
        let (clicks, seconds) = room.clicks();
        assert!((seconds - 13.75).abs() < 0.15, "{seconds}");
        assert!(clicks.len() >= 24, "{clicks:?}");
        on_the_beat(&clicks);
    }

    #[test]
    fn a_replayed_part_counts_once_and_a_skipped_part_is_waited_for() {
        let mut room = Room::new();
        room.play(0.0, 6.0, true, false);
        room.play(2.0, 7.0, true, false);
        assert!((room.intake.reached() - 8.75).abs() < 0.02);
        room.play(30.0, 5.0, true, false);
        assert!(room.intake.ahead());
        assert!((room.intake.reached() - 8.75).abs() < 0.02);
        room.play(8.0, 4.0, true, false);
        assert!(!room.intake.ahead());
        let (clicks, seconds) = room.clicks();
        assert!((seconds - 11.75).abs() < 0.15, "{seconds}");
        on_the_beat(&clicks);
    }

    #[test]
    fn lost_sound_does_not_move_what_follows() {
        let mut room = Room::new();
        room.play(0.0, 12.0, true, true);
        let (clicks, _) = room.clicks();
        assert!(clicks.iter().filter(|click| **click > 2.0).count() >= 18);
        on_the_beat(&clicks);
    }

    #[test]
    fn missing_sound_still_moves_on() {
        let mut intake = Intake::new(RATE);
        for step in 0..20 {
            let time = f64::from(step) * 0.25;
            intake.report(Moment {
                at: time,
                position: time,
                playing: true,
            });
            intake.advance(time);
        }
        intake.advance(6.0);
        assert!((intake.reached() - 4.75).abs() < 0.01);
        assert!((intake.finish().heard.seconds() - 4.75).abs() < 0.1);
    }
}
