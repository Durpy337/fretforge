//! Project the confirmed recording clock onto the existing score viewport.
use std::time::Instant;

use fretforge::{
    music::ValidationError,
    recording::{
        Milliseconds, Recording,
        clock::{Observation, PlaybackState},
        mapping::{Coverage, ScorePoint, TimingMap},
        quick::{OffsetMap, SyncMode},
        sync::SyncScore,
    },
    transport::{Position, Timeline},
};
use uuid::Uuid;

use super::{super::FretForge, Panel, editor::time_label, quick::alignment_label};
#[cfg(all(windows, feature = "webview2"))]
use super::{bridge::Status, video_id};

pub(in crate::ui) struct Projection {
    pub position: Option<Position>,
    pub playing: bool,
    pub jump: bool,
    message: String,
    range: String,
}

impl Projection {
    fn inactive(message: impl Into<String>) -> Self {
        Self {
            position: None,
            playing: false,
            jump: false,
            message: message.into(),
            range: String::new(),
        }
    }

    pub(in crate::ui) fn show(&self, ui: &mut eframe::egui::Ui) {
        ui.small(&self.message).on_hover_text(&self.range);
    }
}

#[derive(Clone, Copy)]
struct Sample {
    time: Observation,
    duration: Option<Milliseconds>,
    held: bool,
}

#[derive(Default)]
pub(super) struct DisplayMap {
    // The document generation changes when the canonical score and its transport
    // timeline are replaced. Editor mutations explicitly drop this cache.
    key: Option<(Uuid, u64)>,
    mapping: Option<Result<TimingMap, ValidationError>>,
    cursor: Option<(ScorePoint, u64)>,
    offset: Option<i64>,
}

impl DisplayMap {
    pub fn clear_cursor(&mut self) {
        self.cursor = None;
    }

    fn project(
        &mut self,
        recording: &Recording,
        generation: u64,
        score: &SyncScore<'_>,
        timeline: &Timeline,
        sample: Option<Sample>,
        now: Instant,
    ) -> Projection {
        let order = score.order();
        let key = (recording.id, generation);
        if self.key != Some(key) {
            *self = Self {
                key: Some(key),
                ..Self::default()
            };
        }
        let settings = recording.sync_settings();
        let quick = settings.mode == SyncMode::Quick;
        let offset = quick.then_some(settings.quick.offset_ms);
        let realigned = self.offset != offset;
        self.offset = offset;
        let known_duration = match (
            recording.duration,
            sample.and_then(|sample| sample.duration),
        ) {
            (Some(saved), Some(live)) => Some(saved.min(live)),
            (saved, live) => saved.or(live),
        };
        let quick_map = quick
            .then(|| OffsetMap::new(order, settings.quick, known_duration))
            .flatten();
        if !quick && self.mapping.is_none() {
            self.mapping = Some(TimingMap::new(score, timeline, recording));
        }
        let (map, media, coverage, range) = if quick {
            let Some(map) = &quick_map else {
                self.cursor = None;
                return Projection::inactive(
                    "Quick Sync · The score and video do not overlap at this offset.",
                );
            };
            let media = map.recording_range().clone();
            let range = format!(
                "Video {} to {}",
                time_label(Milliseconds(media.start().round() as u64)),
                time_label(Milliseconds(media.end().round() as u64))
            );
            (
                None,
                media,
                format!("Quick Sync · {}", alignment_label(settings.quick.source)),
                range,
            )
        } else {
            let map = match self.mapping.as_ref().expect("mapping prepared") {
                Ok(map) => map,
                Err(error) => {
                    return Projection::inactive(format!("Invalid synchronization. {error}"));
                }
            };
            let coverage = match map.coverage() {
                Coverage::None => {
                    return Projection::inactive(
                        "No synchronization markers. Add them in Sync Editor.",
                    );
                }
                Coverage::Insufficient => {
                    return Projection::inactive(
                        "Incomplete synchronization. Add a second marker in Sync Editor.",
                    );
                }
                Coverage::Partial => "Partial synchronization",
                Coverage::Full => "Synchronized recording",
            };
            let media = map.recording_range().expect("covered media range");
            let ticks = map.score_range().expect("covered score range");
            let range = format!(
                "Video {} to {} · Expanded ticks {} to {}",
                time_label(Milliseconds(*media.start() as u64)),
                time_label(Milliseconds(*media.end() as u64)),
                ticks.start(),
                ticks.end()
            );
            (Some(map), media, coverage.to_owned(), range)
        };
        let Some(sample) = sample else {
            self.cursor = None;
            return Projection {
                range,
                ..Projection::inactive(format!("{coverage}. Waiting for YouTube timing."))
            };
        };
        if !quick
            && sample
                .duration
                .is_some_and(|duration| *media.end() > duration.0 as f64)
        {
            self.cursor = None;
            return Projection {
                range,
                ..Projection::inactive(
                    "Invalid synchronization. A marker is past the video duration.",
                )
            };
        }
        let state = sample.time.state;
        let frozen = sample.held || !sample.time.fresh(now) || state == PlaybackState::Buffering;
        let adjust_held = realigned && (self.cursor.is_some() || sample.time.fresh(now));
        let confirmed_ms = sample.time.position.0 as f64;
        let projected = if frozen && !adjust_held {
            self.cursor.map(|(point, _)| point)
        } else if media.contains(&confirmed_ms) {
            let time = if frozen {
                confirmed_ms
            } else {
                sample.time.projected_ms(now).min(*media.end())
            };
            if let Some(quick) = &quick_map {
                quick.score_at(timeline, order, time)
            } else {
                map.and_then(|map| map.score_at(timeline, order, time))
            }
        } else {
            None
        };
        let Some(point) = projected else {
            self.cursor = None;
            let message = if frozen {
                "Waiting for confirmed YouTube timing"
            } else if (sample.time.position.0 as f64) < *media.start() {
                "Before the synchronized range"
            } else {
                "After the synchronized range"
            };
            return Projection {
                range,
                ..Projection::inactive(format!("{coverage} · {message}"))
            };
        };
        let occ = order.occurrences()[point.occurrence_index];
        let passes = order.occurrences_for_measure(occ.measure);
        let occurrence = passes.partition_point(|&index| index < point.occurrence_index) + 1;
        let jump = adjust_held
            || !frozen
                && self.cursor.is_none_or(|(previous, discontinuity)| {
                    discontinuity != sample.time.discontinuity
                        || (previous.occurrence_index != point.occurrence_index
                            && order.occurrences()[previous.occurrence_index].measure + 1
                                != occ.measure)
                });
        if !frozen || adjust_held {
            self.cursor = Some((point, sample.time.discontinuity));
        }
        // The terminal barline belongs to the final playback occurrence, even
        // when another written measure follows it in a skipped ending.
        let tick = point
            .written_tick
            .min(((occ.written_start + occ.length) as f64).next_down());
        let position = timeline.position(tick);
        let message = position.map_or_else(
            || coverage.clone(),
            |pos| {
                let timing = if frozen {
                    " · Waiting for confirmed YouTube timing"
                } else {
                    ""
                };
                format!(
                    "{coverage} · Measure {} · Beat {} · Occurrence {occurrence} of {}{timing}",
                    pos.measure + 1,
                    pos.beat + 1,
                    passes.len()
                )
            },
        );
        Projection {
            position,
            playing: !frozen && sample.time.can_interpolate(now),
            jump,
            message,
            range,
        }
    }
}

impl FretForge {
    pub(in crate::ui) fn recording_projection(&mut self, now: Instant) -> Projection {
        let Some(document) = &self.session.document else {
            return Projection::inactive("No recording selected.");
        };
        let Some(recording) = document
            .project
            .recordings
            .iter()
            .find(|r| Some(r.id) == self.video.selected)
        else {
            return Projection::inactive("No recording selected.");
        };
        let Some(order) = self.session.playback.sync_order() else {
            return Projection::inactive(
                "Invalid synchronization. The score's repeat structure could not be resolved.",
            );
        };
        let sample = self.video.recording_sample(recording, now);
        self.video.synchronization.project(
            recording,
            self.session.generation,
            &SyncScore::new(&document.project.song, order),
            self.session.playback.timeline(),
            sample,
            now,
        )
    }
}

impl Panel {
    fn recording_sample(&self, recording: &Recording, now: Instant) -> Option<Sample> {
        #[cfg(all(windows, feature = "webview2"))]
        {
            let player = self
                .player
                .as_ref()
                .filter(|player| video_id(recording) == Some(player.id.as_str()))?;
            let view = player.host.view(now);
            if !matches!(view.status, Status::Playback(_)) {
                return None;
            }
            Some(Sample {
                time: view.observation?,
                duration: view.duration,
                held: view.pending || self.is_pausing(),
            })
        }
        #[cfg(not(all(windows, feature = "webview2")))]
        {
            let _ = (recording, now);
            None
        }
    }

    pub(super) fn confirmed_time(
        &self,
        recording: &Recording,
        now: Instant,
    ) -> Option<Milliseconds> {
        if self.is_hidden() {
            return None;
        }
        let sample = self.recording_sample(recording, now)?;
        sample.time.capture_time(now, sample.held)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use fretforge::{
        audio::repeats::PlaybackMap,
        music::Song,
        recording::{
            clock::Clock,
            sync::{SyncMarker, SyncPosition},
        },
    };

    use super::*;

    fn sample(clock: &Clock) -> Option<Sample> {
        clock.latest().map(|time| Sample {
            time,
            duration: Some(Milliseconds(15_000)),
            held: false,
        })
    }

    #[test]
    fn projection_follows_confirmed_rate_and_freezes_then_jumps_on_a_seek() {
        let song = Song::blank();
        let timeline = Timeline::new(&song);
        let order = PlaybackMap::expanded(&song, &timeline).unwrap();
        let score = SyncScore::new(&song, &order);
        let mut recording = Recording::youtube("Projection".into(), "M7lc1UVf-VE").unwrap();
        recording.synchronization = None;
        for (position, timestamp) in [
            (SyncPosition::default(), 1000),
            (score.terminal_position().unwrap(), 3000),
        ] {
            recording
                .set_sync_marker(
                    &score,
                    SyncMarker {
                        id: Uuid::new_v4(),
                        position,
                        timestamp: Milliseconds(timestamp),
                        score_structure: None,
                        description: String::new(),
                    },
                    None,
                )
                .unwrap();
        }
        let mut display = DisplayMap::default();
        let mut clock = Clock::default();
        let start = Instant::now();
        assert!(
            display
                .project(&recording, 1, &score, &timeline, None, start)
                .position
                .is_none()
        );
        clock.observe(
            Milliseconds(900),
            1500,
            PlaybackState::Playing,
            start,
            false,
        );
        assert!(
            display
                .project(&recording, 1, &score, &timeline, sample(&clock), start)
                .position
                .is_none()
        );
        let observed = start + Duration::from_millis(250);
        clock.observe(
            Milliseconds(1275),
            1500,
            PlaybackState::Playing,
            observed,
            false,
        );
        let frame = display.project(
            &recording,
            1,
            &score,
            &timeline,
            sample(&clock),
            observed + Duration::from_millis(100),
        );
        assert!((frame.position.unwrap().tick - 408.0).abs() < 1e-8);
        assert!(frame.playing && frame.jump);

        let paused = observed + Duration::from_millis(200);
        clock.observe(
            Milliseconds(1425),
            1500,
            PlaybackState::Paused,
            paused,
            false,
        );
        let frame = display.project(&recording, 1, &score, &timeline, sample(&clock), paused);
        let stopped = frame.position;
        assert!(!frame.playing && !frame.jump);
        let stale = paused + Duration::from_secs(2);
        let frame = display.project(&recording, 1, &score, &timeline, sample(&clock), stale);
        assert_eq!(frame.position, stopped);
        assert!(!frame.playing && !frame.jump);
        clock.observe(
            Milliseconds(1990),
            1500,
            PlaybackState::Buffering,
            stale,
            false,
        );
        assert_eq!(
            display
                .project(&recording, 1, &score, &timeline, sample(&clock), stale)
                .position,
            stopped
        );

        let seeked = stale + Duration::from_millis(250);
        clock.observe(Milliseconds(2200), 500, PlaybackState::Paused, seeked, true);
        let frame = display.project(&recording, 1, &score, &timeline, sample(&clock), seeked);
        assert!((frame.position.unwrap().tick - 1152.0).abs() < 1e-8);
        assert!(!frame.playing && frame.jump);

        let playing = seeked + Duration::from_millis(250);
        clock.observe(
            Milliseconds(2325),
            500,
            PlaybackState::Playing,
            playing,
            false,
        );
        clock.observe(
            Milliseconds(2450),
            500,
            PlaybackState::Playing,
            playing + Duration::from_millis(250),
            false,
        );
        let frame = display.project(
            &recording,
            1,
            &score,
            &timeline,
            sample(&clock),
            playing + Duration::from_millis(350),
        );
        assert!((frame.position.unwrap().tick - 1440.0).abs() < 1e-8);
        assert!(frame.playing && !frame.jump);

        let mut other = Recording::youtube("Other".into(), "abcdefghijk").unwrap();
        other.synchronization = None;
        assert!(
            display
                .project(&other, 1, &score, &timeline, sample(&clock), playing)
                .position
                .is_none()
        );
    }
}

#[cfg(test)]
mod quick_tests {
    use super::{DisplayMap, Sample};
    use fretforge::{
        audio::repeats::PlaybackMap,
        music::Song,
        recording::{
            Milliseconds, Recording,
            clock::{Clock, PlaybackState},
            sync::SyncScore,
        },
        transport::Timeline,
    };
    use std::time::{Duration, Instant};

    #[test]
    fn quick_adjustments_reproject_the_same_clock_without_changing_advancement() {
        let song = Song::blank();
        let timeline = Timeline::new(&song);
        let order = PlaybackMap::expanded(&song, &timeline).unwrap();
        let score = SyncScore::new(&song, &order);
        let mut recording = Recording::youtube("Quick test".into(), "M7lc1UVf-VE").unwrap();
        let mut display = DisplayMap::default();
        let mut clock = Clock::default();
        let start = Instant::now();
        let next = start + Duration::from_millis(250);
        clock.observe(
            Milliseconds(500),
            1500,
            PlaybackState::Playing,
            start,
            false,
        );
        clock.observe(Milliseconds(875), 1500, PlaybackState::Playing, next, false);
        let sample = |clock: &Clock| {
            clock.latest().map(|time| Sample {
                time,
                duration: Some(Milliseconds(10_000)),
                held: false,
            })
        };
        let now = next + Duration::from_millis(100);
        let frame = display.project(&recording, 1, &score, &timeline, sample(&clock), now);
        assert!(frame.playing);
        assert!((frame.position.unwrap().tick - 984.0).abs() < 1e-8);
        recording.synchronization.as_mut().unwrap().quick.offset_ms = 300;
        let adjusted = display.project(&recording, 1, &score, &timeline, sample(&clock), now);
        assert!(adjusted.playing && adjusted.jump);
        assert!((adjusted.position.unwrap().tick - 696.0).abs() < 1e-8);
        assert_eq!(clock.latest().unwrap().position, Milliseconds(875));

        clock.observe(
            Milliseconds(900),
            1500,
            PlaybackState::Buffering,
            now,
            false,
        );
        let held = display.project(&recording, 1, &score, &timeline, sample(&clock), now);
        assert_eq!(held.position, adjusted.position);
        assert!(!held.playing);
        recording.synchronization.as_mut().unwrap().quick.offset_ms = -100;
        clock.observe(Milliseconds(400), 1000, PlaybackState::Paused, now, true);
        let paused = display.project(&recording, 1, &score, &timeline, sample(&clock), now);
        assert!(paused.jump && !paused.playing);
        assert_eq!(paused.position.unwrap().tick, 480.0);
    }
}
