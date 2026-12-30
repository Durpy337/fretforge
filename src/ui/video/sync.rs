//! Project the confirmed recording clock onto the existing score viewport.
use std::time::Instant;

use fretforge::{
    music::{Tick, ValidationError},
    recording::{
        Milliseconds, Recording,
        clock::{Observation, PlaybackState},
        mapping::{Coverage, ScorePoint, TimingMap},
        quick::{OffsetMap, QuickSync, SyncMode},
        sync::SyncScore,
    },
    transport::{Position, Timeline},
};
use uuid::Uuid;

use super::{super::FretForge, Panel, editor::time_label, quick::alignment_label};
#[cfg(all(windows, feature = "webview2"))]
use super::{bridge::Status, trace::ProjectionTrace, video_id};

pub(in crate::ui) struct Projection {
    pub position: Option<Position>,
    pub expanded: Option<Tick>,
    pub playing: bool,
    pub jump: bool,
    message: String,
    range: String,
    #[cfg(all(windows, feature = "webview2"))]
    trace: ProjectionTrace,
}

impl Projection {
    fn inactive(message: impl Into<String>) -> Self {
        Self {
            position: None,
            expanded: None,
            playing: false,
            jump: false,
            message: message.into(),
            range: String::new(),
            #[cfg(all(windows, feature = "webview2"))]
            trace: ProjectionTrace::default(),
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
    /// While an A–B loop repeats, the playhead stops here instead of running past B.
    limit: Option<u64>,
}

/// The player overruns B slightly before it confirms a pause or seek. Hide only that overrun, so
/// a position well outside the loop still shows where the recording is.
pub(super) fn hold(time: f64, limit: Option<u64>) -> f64 {
    match limit {
        Some(limit) if (0.0..2000.0).contains(&(time - limit as f64)) => limit as f64,
        _ => time,
    }
}

impl Sample {
    fn paused_capture(self, now: Instant) -> Option<(Milliseconds, u64)> {
        if !matches!(
            self.time.state,
            PlaybackState::Paused | PlaybackState::Ready | PlaybackState::Ended
        ) {
            return None;
        }
        Some((
            self.time.capture_time(now, self.held)?,
            self.time.discontinuity,
        ))
    }
}

#[derive(Default)]
pub(super) struct DisplayMap {
    // The document generation changes when the canonical score and its transport
    // timeline are replaced. Editor mutations explicitly drop this cache.
    key: Option<(Uuid, u64)>,
    mapping: Option<Result<TimingMap, ValidationError>>,
    cursor: Option<(ScorePoint, u64)>,
    quick: Option<QuickSync>,
}

impl DisplayMap {
    pub fn clear_cursor(&mut self) {
        self.cursor = None;
    }

    pub(super) fn select(&mut self, recording: &Recording, generation: u64) {
        let key = (recording.id, generation);
        if self.key != Some(key) {
            *self = Self {
                key: Some(key),
                ..Self::default()
            };
        }
    }

    pub(super) fn advanced(
        &mut self,
        score: &SyncScore<'_>,
        timeline: &Timeline,
        recording: &Recording,
    ) -> Result<&TimingMap, &ValidationError> {
        self.mapping
            .get_or_insert_with(|| TimingMap::new(score, timeline, recording))
            .as_ref()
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
        self.select(recording, generation);
        let settings = recording.sync_settings();
        let quick = settings.mode == SyncMode::Quick;
        let next = quick.then_some(settings.quick);
        let realigned = self.quick != next;
        self.quick = next;
        let known_duration = media_duration(recording, sample.and_then(|sample| sample.duration));
        let quick_map = quick
            .then(|| OffsetMap::new(score, timeline, settings.quick, known_duration))
            .flatten();
        if !quick && self.mapping.is_none() {
            let _ = self.advanced(score, timeline, recording);
        }
        let (map, media, coverage, range) = if quick {
            let Some(map) = &quick_map else {
                self.cursor = None;
                let message = if settings.quick.transform(score, timeline).is_none() {
                    "Quick Sync · Review the timing correction in Practice Sync."
                } else {
                    "Quick Sync · The score and video do not overlap at this offset."
                };
                return Projection::inactive(message);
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
                        "No synchronization markers. Add them in Practice Sync.",
                    );
                }
                Coverage::Insufficient => {
                    return Projection::inactive(
                        "Incomplete synchronization. Add a second marker in Practice Sync.",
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
        let time = if frozen {
            confirmed_ms
        } else {
            let estimate = sample.time.projected_ms(now);
            // A real video end bounds the display clock. The score coverage is
            // checked against this same clock instead of delaying until the next report.
            sample.duration.map_or(estimate, |duration| {
                estimate.min((duration.0 as f64).max(confirmed_ms))
            })
        };
        let time = hold(time, sample.limit);
        let projected = if frozen && !adjust_held {
            self.cursor.map(|(point, _)| point)
        } else if media.contains(&time) {
            if let Some(quick) = &quick_map {
                quick.score_at(timeline, order, time)
            } else {
                map.and_then(|map| map.score_at(timeline, order, time))
            }
        } else {
            None
        };
        #[cfg(all(windows, feature = "webview2"))]
        let trace = ProjectionTrace {
            computed_at: Some(now),
            receipt: Some(sample.time.observed_at),
            media_ms: Some(time),
            expanded_tick: projected.map(|point| point.expanded_tick),
            occurrence: projected.map(|point| point.occurrence_index),
            mode: Some(settings.mode),
            held: frozen,
            ..ProjectionTrace::default()
        };
        let Some(point) = projected else {
            self.cursor = None;
            let message = if frozen {
                "Waiting for confirmed YouTube timing"
            } else if time < *media.start() {
                "Before the synchronized range"
            } else {
                "After the synchronized range"
            };
            return Projection {
                range,
                #[cfg(all(windows, feature = "webview2"))]
                trace,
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
            expanded: Some(point.expanded_tick.floor() as Tick),
            playing: !frozen && sample.time.can_interpolate(now),
            jump,
            message,
            range,
            #[cfg(all(windows, feature = "webview2"))]
            trace: ProjectionTrace {
                pass: Some(occurrence),
                written_tick: position.map(|pos| pos.tick),
                ..trace
            },
        }
    }
}

fn media_duration(recording: &Recording, live: Option<Milliseconds>) -> Option<Milliseconds> {
    match (recording.duration, live) {
        (Some(saved), Some(live)) => Some(saved.min(live)),
        (saved, live) => saved.or(live),
    }
}

#[cfg(any(test, all(windows, feature = "webview2")))]
fn seek_target(
    score: &SyncScore<'_>,
    timeline: &Timeline,
    written_tick: Tick,
    current: Milliseconds,
    media: std::ops::RangeInclusive<f64>,
    score_at: impl Fn(f64) -> Option<ScorePoint>,
    recording_at: impl Fn(f64) -> Option<f64>,
) -> Option<(Tick, Milliseconds)> {
    let order = score.order();
    let current = (current.0 as f64).clamp(*media.start(), *media.end());
    let nearby = score_at(current)?;
    let expanded = order.seek_occurrence(
        timeline,
        written_tick,
        order.seconds_at_fractional_tick(timeline, nearby.expanded_tick),
        |tick| recording_at(tick as f64).is_some_and(|time| media.contains(&time)),
    )?;
    Some((expanded, seek_ms(recording_at(expanded as f64)?, media)?))
}

#[cfg(any(test, all(windows, feature = "webview2")))]
fn seek_ms(time: f64, media: std::ops::RangeInclusive<f64>) -> Option<Milliseconds> {
    let first_ms = media.start().ceil();
    let last_ms = media.end().floor();
    if first_ms > last_ms || !media.contains(&time) {
        return None;
    }
    // Rounding down can leave a confirmed downbeat seek in the previous bar.
    // Allow floating-point noise at exact milliseconds and stay inside coverage.
    let target = (time - 1e-7).ceil().clamp(first_ms, last_ms);
    Some(Milliseconds(target as u64))
}

#[cfg(any(test, all(windows, feature = "webview2")))]
pub(super) fn preview_seek_target(
    score: &SyncScore<'_>,
    timeline: &Timeline,
    map: &TimingMap,
    written: Tick,
    explicit: Option<fretforge::recording::sync::SyncPosition>,
    current: Milliseconds,
    dragging: bool,
) -> Option<(Tick, Milliseconds)> {
    let order = score.order();
    let media = map.recording_range()?;
    if let Some(position) = explicit {
        let expanded = score.resolve(position).ok()?.expanded_tick;
        return Some((
            expanded,
            seek_ms(map.recording_at(timeline, order, expanded as f64)?, media)?,
        ));
    }
    if dragging {
        let reference = map.score_at(
            timeline,
            order,
            (current.0 as f64).clamp(*media.start(), *media.end()),
        )?;
        // Follow the drag's direction along the written score from the initial
        // pass. A late beat in the next bar can otherwise be nearer on pass one.
        let delta =
            timeline.seconds_at(written as f64) - timeline.seconds_at(reference.written_tick);
        let nearby = order.seconds_at_fractional_tick(timeline, reference.expanded_tick) + delta;
        let covered_time = |tick| map.recording_at(timeline, order, tick as f64);
        let expanded = order.seek_occurrence(timeline, written, nearby, |tick| {
            covered_time(tick).is_some()
        })?;
        return Some((expanded, seek_ms(covered_time(expanded)?, media)?));
    }
    seek_target(
        score,
        timeline,
        written,
        current,
        media,
        |ms| map.score_at(timeline, order, ms),
        |tick| map.recording_at(timeline, order, tick),
    )
}

impl FretForge {
    #[cfg(all(windows, feature = "webview2"))]
    pub(in crate::ui) fn recording_measure_target(
        &self,
        at: Tick,
        step: i32,
        now: Instant,
    ) -> Option<f64> {
        use fretforge::recording::reference::ReferenceMap;

        let project = self.project()?;
        let recording = self.session.video.selected_recording(&project.recordings)?;
        let trial = self.session.video.trial();
        let recording = trial.as_deref().unwrap_or(recording);
        let duration = self.session.video.live_duration(recording, now)?;
        let order = self.session.playback.sync_order()?;
        let timeline = self.session.playback.timeline();
        let occurrences = order.occurrences();
        let current = occurrences
            .partition_point(|occ| occ.expanded_start <= at)
            .checked_sub(1)?;
        let adjacent = current
            .saturating_add_signed(step as isize)
            .min(occurrences.len().saturating_sub(1));
        let target = occurrences.get(adjacent)?.seconds;
        ReferenceMap::new(
            &SyncScore::new(&project.song, order),
            timeline,
            recording,
            Some(duration),
        )
        .ok()?
        .recording_at(target)
    }

    pub(in crate::ui) fn seek_recording_from_score(
        &mut self,
        tick: Tick,
        count_in: bool,
        now: Instant,
    ) -> bool {
        #[cfg(all(windows, feature = "webview2"))]
        let result = self.recording_score_seek(tick, count_in, now);
        #[cfg(not(all(windows, feature = "webview2")))]
        let result: Result<(), &str> = {
            let _ = (tick, count_in, now);
            Err("Embedded video is unavailable in this build.")
        };
        if let Err(message) = result {
            self.notice = message.into();
            return false;
        }
        true
    }

    #[cfg(all(windows, feature = "webview2"))]
    fn recording_score_seek(
        &mut self,
        tick: Tick,
        count_in: bool,
        now: Instant,
    ) -> Result<(), &'static str> {
        let document = self
            .session
            .document
            .as_ref()
            .ok_or("Open a project first.")?;
        let recording = document
            .project
            .recordings
            .iter()
            .find(|recording| Some(recording.id) == self.session.video.selected)
            .ok_or("Select a recording first.")?;
        let trial = self.session.video.trial();
        let recording = trial.as_deref().unwrap_or(recording);
        let player = self
            .session
            .video
            .player
            .as_ref()
            .filter(|player| {
                video_id(recording) == Some(player.id.as_str())
                    && !self.session.video.is_hidden()
                    && !self.session.video.is_pausing()
            })
            .ok_or("Show the selected player before seeking from tablature.")?;
        let view = player.host.view(now);
        let time = view
            .observation
            .filter(|obs| obs.fresh(now))
            .ok_or("Wait for a confirmed video position before seeking.")?
            .position;
        let end = view
            .duration
            .ok_or("Wait for YouTube to report the video duration.")?;
        let order = self
            .session
            .playback
            .sync_order()
            .ok_or("Resolve the repeat structure before seeking the recording.")?;
        let score = SyncScore::new(&document.project.song, order);
        let timeline = self.session.playback.timeline();
        let settings = recording.sync_settings();
        let destination = if settings.mode == SyncMode::Quick {
            let map = OffsetMap::new(
                &score,
                timeline,
                settings.quick,
                media_duration(recording, Some(end)),
            )
            .ok_or("Review Quick Sync timing before seeking the recording.")?;
            seek_target(
                &score,
                timeline,
                tick,
                time,
                map.recording_range().clone(),
                |ms| map.score_at(timeline, order, ms),
                |tick| map.recording_at(timeline, order, tick),
            )
        } else {
            let display = &mut self.session.video.synchronization;
            display.select(recording, self.session.generation);
            let map = display
                .advanced(&score, timeline, recording)
                .map_err(|_| "Review the Advanced Sync markers before seeking.")?;
            let media = map
                .recording_range()
                .ok_or("Add two valid Advanced Sync markers before seeking.")?;
            if *media.end() > end.0 as f64 {
                return Err("An Advanced Sync marker is past the video duration.");
            }
            seek_target(
                &score,
                timeline,
                tick,
                time,
                media,
                |ms| map.score_at(timeline, order, ms),
                |tick| map.recording_at(timeline, order, tick),
            )
        }
        .ok_or("This score position has no synchronized video time.")?;
        let (expanded, target) = destination;
        let position = count_in.then(|| timeline.position(tick as f64)).flatten();
        if !self.session.video.practice_seek(target.0, position, now) {
            return Err("YouTube is unable to seek now. Wait for the current operation to finish.");
        }
        if let Some(player) = &self.session.video.player {
            player.host.trace_event(|| {
                serde_json::json!({
                    "kind": "score_seek", "written_tick": tick, "expanded_tick": expanded,
                    "target_ms": target.0, "sync_mode": settings.mode,
                })
            });
        }
        Ok(())
    }

    #[cfg(all(windows, feature = "webview2"))]
    pub(in crate::ui) fn seek_recording_timeline(&mut self, seconds: f64, now: Instant) {
        use fretforge::recording::reference::ReferenceMap;

        let session = &mut self.session;
        let target = (seconds * 1000.0).round() as u64;
        let position = (|| {
            let practice = &session.video.practice;
            if !practice.settings.count_seek || practice.settings.count_in == 0 {
                return None;
            }
            let view = session.video.player.as_ref()?.host.view(now);
            if practice.seek_count.is_none()
                && !matches!(
                    view.status,
                    super::bridge::Status::Playback(PlaybackState::Playing)
                )
            {
                return None;
            }
            let project = &session.document.as_ref()?.project;
            let recording = session.video.selected_recording(&project.recordings)?;
            let trial = session.video.trial();
            let recording = trial.as_deref().unwrap_or(recording);
            let order = session.playback.sync_order()?;
            let timeline = session.playback.timeline();
            let map = ReferenceMap::new(
                &SyncScore::new(&project.song, order),
                timeline,
                recording,
                view.duration,
            )
            .ok()?;
            let authored = map.authored_at(target as f64 / 1000.0)?;
            timeline.position(order.resolve(timeline, authored).1)
        })();
        if !session.video.practice_seek(target, position, now) {
            self.notice =
                "YouTube is unable to seek now. Wait for the current operation to finish.".into();
        }
    }

    pub(in crate::ui) fn recording_projection(&mut self, now: Instant) -> Projection {
        let Some(document) = &self.session.document else {
            return Projection::inactive("No recording selected.");
        };
        let Some(recording) = document
            .project
            .recordings
            .iter()
            .find(|r| Some(r.id) == self.session.video.selected)
        else {
            return Projection::inactive("No recording selected.");
        };
        let Some(order) = self.session.playback.sync_order() else {
            return Projection::inactive(
                "Invalid synchronization. The score's repeat structure could not be resolved.",
            );
        };
        let trial = self.session.video.trial();
        self.session.video.project_recording(
            trial.as_deref().unwrap_or(recording),
            self.session.generation,
            &SyncScore::new(&document.project.song, order),
            self.session.playback.timeline(),
            now,
        )
    }
}

impl Panel {
    pub(super) fn project_recording(
        &mut self,
        recording: &Recording,
        generation: u64,
        score: &SyncScore<'_>,
        timeline: &Timeline,
        now: Instant,
    ) -> Projection {
        let sample = self.recording_sample(recording, now);
        self.synchronization
            .project(recording, generation, score, timeline, sample, now)
    }
    #[cfg(all(windows, feature = "webview2"))]
    pub(super) fn matched_beat_trace(
        &mut self,
        ui: &mut eframe::egui::Ui,
        score: &SyncScore<'_>,
        timeline: &Timeline,
        recording: &Recording,
        now: Instant,
    ) {
        let enabled = self.runtime.trace_path().is_some();
        let player = self.player.as_ref().filter(|player| {
            video_id(recording) == Some(player.id.as_str()) && player.host.tracing()
        });
        let confirmed = self.assisted_capture(recording, now).map(|(time, _)| time);
        let duration = self.live_duration(recording, now);
        ui.collapsing("Trace a matched beat", |ui| {
            if !enabled {
                ui.small("Enable Settings → Synchronization diagnostics → Record local sync trace.");
                return;
            }
            let Some(player) = player else {
                ui.small("Load the associated YouTube player to capture its confirmed time.");
                return;
            };
            ui.small("Pause the video at a recognizable beat, select the matching score position, then log it.");
            ui.push_id("match_position", |ui| self.editor.position_fields(ui, score));
            let selection = self.editor.selected_position(score);
            let resolved = selection.and_then(|pos| score.resolve(pos).ok());
            let log = ui.add_enabled(
                resolved.is_some() && confirmed.is_some(),
                eframe::egui::Button::new("Log matched beat"),
            ).on_disabled_hover_text("Select a score position, pause the video and wait for a confirmed time.");
            let id = ui.id().with(("matched_beat_logged", recording.id));
            if log.clicked() && let (Some(position), Some(resolved), Some(time)) = (selection, resolved, confirmed) {
                let authored = score.order().seconds_at_expanded(timeline, resolved.expanded_tick);
                let alignment = matched_alignment(score, timeline, recording, duration, resolved.expanded_tick, time);
                let queued = player.host.trace_event(|| serde_json::json!({
                    "kind": "matched_beat",
                    "recording_ms": time.0,
                    "measure": position.measure + 1,
                    "beat": resolved.beat + 1,
                    "measure_pass": position.occurrence + 1,
                    "written_tick": resolved.written_tick,
                    "expanded_tick": resolved.expanded_tick,
                    "authored_score_ms": authored * 1000.0,
                    "sync_mode": recording.sync_settings().mode,
                    "alignment": alignment,
                }));
                let status = if queued {
                    let difference = alignment["confirmed_minus_expected_ms"].as_f64().map_or_else(
                        || " · outside the current map or map unavailable".to_owned(),
                        |ms| format!(" · video is {:+.0} ms from the mapped time", ms),
                    );
                    format!("Logged measure {} · beat {} at {}{difference}", position.measure + 1,
                        resolved.beat + 1, time_label(time))
                } else {
                    "Trace output is unavailable. Use a new trace file to resume capture.".to_owned()
                };
                ui.data_mut(|data| data.insert_temp(id, status));
            }
            if let Some(message) = ui.data(|data| data.get_temp::<String>(id)) {
                ui.small(message);
            }
        });
    }

    #[cfg(all(windows, feature = "webview2"))]
    pub(in crate::ui) fn trace_frame(
        &self,
        projection: &Projection,
        rendered: Option<(f64, eframe::egui::Pos2)>,
        scroll: eframe::egui::Vec2,
    ) {
        if let Some(player) = &self.player {
            player.host.trace_frame(
                &projection.trace,
                projection.position.map(|pos| pos.measure),
                rendered,
                scroll,
            );
        }
    }

    pub(super) fn live_duration(
        &self,
        recording: &Recording,
        now: Instant,
    ) -> Option<Milliseconds> {
        self.recording_sample(recording, now)?.duration
    }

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
                limit: view
                    .observation
                    .and_then(|time| self.practice.hold_at(time.state)),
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

    pub(super) fn assisted_capture(
        &self,
        recording: &Recording,
        now: Instant,
    ) -> Option<(Milliseconds, u64)> {
        if self.is_hidden() {
            return None;
        }
        self.recording_sample(recording, now)?.paused_capture(now)
    }

    pub(in crate::ui) fn reference_capture(
        &self,
        recording: &Recording,
        now: Instant,
    ) -> Option<(Milliseconds, u16, Option<Milliseconds>)> {
        if self.is_hidden() {
            return None;
        }
        let sample = self.recording_sample(recording, now)?;
        sample.paused_capture(now)?;
        Some((
            sample.time.position,
            sample.time.rate_milli,
            sample.duration,
        ))
    }
}

#[cfg(all(windows, feature = "webview2"))]
fn matched_alignment(
    score: &SyncScore<'_>,
    timeline: &Timeline,
    recording: &Recording,
    duration: Option<Milliseconds>,
    expanded_tick: Tick,
    confirmed: Milliseconds,
) -> serde_json::Value {
    let settings = recording.sync_settings();
    let order = score.order();
    let expanded = expanded_tick as f64;
    let actual = confirmed.0 as f64;
    let duration = media_duration(recording, duration);
    let (expected, calculated) = match settings.mode {
        SyncMode::Quick => {
            OffsetMap::new(score, timeline, settings.quick, duration).map_or((None, None), |map| {
                (
                    map.recording_at(timeline, order, expanded),
                    map.score_at(timeline, order, actual),
                )
            })
        }
        SyncMode::Advanced => TimingMap::new(score, timeline, recording)
            .ok()
            .filter(|map| {
                !map.recording_range()
                    .zip(duration)
                    .is_some_and(|(range, end)| *range.end() > end.0 as f64)
            })
            .map_or((None, None), |map| {
                (
                    map.recording_at(timeline, order, expanded),
                    map.score_at(timeline, order, actual),
                )
            }),
    };
    let mut anchors: Vec<_> = recording
        .sync_markers
        .iter()
        .filter_map(|marker| Some((marker, score.resolve(marker.position).ok()?)))
        .collect();
    anchors.sort_by_key(|(_, pos)| pos.expanded_tick);
    let next = anchors.partition_point(|(_, pos)| pos.expanded_tick < expanded_tick);
    let after = next
        + usize::from(
            anchors
                .get(next)
                .is_some_and(|(_, pos)| pos.expanded_tick == expanded_tick),
        );
    let surrounding: Vec<_> = anchors[next.saturating_sub(1)..(after + 1).min(anchors.len())]
        .iter()
        .map(|(marker, pos)| {
            serde_json::json!({
                "measure": marker.position.measure + 1, "beat": pos.beat + 1,
                "measure_pass": marker.position.occurrence + 1,
                "expanded_tick": pos.expanded_tick, "recording_ms": marker.timestamp.0,
                "stale": score.stale(marker),
            })
        })
        .collect();
    let position = calculated.and_then(|point| timeline.position(point.written_tick));
    serde_json::json!({
        "expected_recording_ms": expected,
        "confirmed_minus_expected_ms": expected.map(|ms| actual - ms),
        "calculated_measure": position.map(|pos| pos.measure + 1),
        "calculated_beat": position.map(|pos| pos.beat + 1),
        "calculated_written_tick": calculated.map(|point| point.written_tick),
        "calculated_expanded_tick": calculated.map(|point| point.expanded_tick),
        "calculated_occurrence": calculated.map(|point| point.occurrence_index + 1),
        "calculated_minus_selected_ticks": calculated.map(|point| point.expanded_tick - expanded),
        "quick_settings": (settings.mode == SyncMode::Quick).then_some(settings.quick),
        "surrounding_advanced_anchors": surrounding,
    })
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

    #[test]
    fn preview_seek_honors_explicit_repeat_and_scrub_stays_near_its_starting_pass() {
        let mut song = Song::blank();
        song.measures.push(song.measures[0].clone());
        song.measures[0].repeat_start = true;
        song.measures[1].repeat_end = Some(2);
        let timeline = Timeline::new(&song);
        let order = PlaybackMap::expanded(&song, &timeline).unwrap();
        let score = SyncScore::new(&song, &order);
        let mut recording = Recording::youtube("Preview study".into(), "M7lc1UVf-VE").unwrap();
        for (position, timestamp) in [
            (SyncPosition::default(), 0),
            (score.terminal_position().unwrap(), 8000),
        ] {
            recording
                .set_sync_marker(
                    &score,
                    SyncMarker {
                        id: Uuid::new_v4(),
                        position,
                        timestamp: Milliseconds(timestamp),
                        description: String::new(),
                        score_structure: None,
                    },
                    None,
                )
                .unwrap();
        }
        let mut map = TimingMap::new(&score, &timeline, &recording).unwrap();
        let explicit = SyncPosition {
            measure: 1,
            offset_ticks: 1440,
            occurrence: 0,
        };
        let origin = Milliseconds(4500);
        assert_eq!(
            preview_seek_target(&score, &timeline, &map, 3360, Some(explicit), origin, false),
            Some((3360, Milliseconds(3500)))
        );
        assert_eq!(
            preview_seek_target(&score, &timeline, &map, 3360, None, origin, true),
            Some((7200, Milliseconds(7500)))
        );
        recording.sync_markers[0].position.occurrence = 1;
        recording.sync_markers[0].timestamp = Milliseconds(4000);
        map = TimingMap::new(&score, &timeline, &recording).unwrap();
        assert!(
            preview_seek_target(&score, &timeline, &map, 3360, Some(explicit), origin, false)
                .is_none()
        );
        assert_eq!(
            preview_seek_target(&score, &timeline, &map, 3360, None, origin, false),
            Some((7200, Milliseconds(7500)))
        );
    }

    #[test]
    fn assisted_capture_requires_a_fresh_settled_paused_sample() {
        let now = Instant::now();
        let mut clock = Clock::default();
        clock.observe(Milliseconds(1250), 1000, PlaybackState::Paused, now, true);
        let paused = Sample {
            time: clock.latest().unwrap(),
            duration: None,
            held: false,
            limit: None,
        };
        assert_eq!(paused.paused_capture(now).unwrap().0, Milliseconds(1250));
        assert!(
            paused
                .paused_capture(now + Duration::from_secs(1))
                .is_none()
        );
        assert!(
            Sample {
                held: true,
                limit: None,
                ..paused
            }
            .paused_capture(now)
            .is_none()
        );
        for state in [PlaybackState::Playing, PlaybackState::Buffering] {
            clock.observe(Milliseconds(1500), 1000, state, now, false);
            assert!(
                Sample {
                    time: clock.latest().unwrap(),
                    ..paused
                }
                .paused_capture(now)
                .is_none()
            );
        }
    }

    #[test]
    fn score_seek_prefers_the_current_repeat_and_falls_back_to_a_covered_pass() {
        let mut song = fretforge::music::Song::blank();
        song.measures[0].repeat_start = true;
        song.measures[0].repeat_end = Some(2);
        let timeline = Timeline::new(&song);
        let order = fretforge::audio::repeats::PlaybackMap::expanded(&song, &timeline).unwrap();
        let score = SyncScore::new(&song, &order);
        let map = OffsetMap::new(&score, &timeline, QuickSync::default(), None).unwrap();
        let target = |tick, range| {
            seek_target(
                &score,
                &timeline,
                tick,
                Milliseconds(2750),
                range,
                |time| map.score_at(&timeline, &order, time),
                |tick| map.recording_at(&timeline, &order, tick),
            )
        };
        assert_eq!(target(480, 0.0..=4000.0), Some((2400, Milliseconds(2500))));
        assert_eq!(target(480, 0.0..=2000.0), Some((480, Milliseconds(500))));
        assert_eq!(target(480, 600.0..=2400.0), None);
        assert_eq!(target(1920, 0.0..=4000.0), Some((3840, Milliseconds(4000))));
    }

    #[test]
    fn fractional_downbeat_seeks_land_in_the_selected_measure() {
        let mut song = Song::blank();
        song.measures = vec![song.measures[0].clone(); 4];
        song.tempos[0].milli_bpm = 143_000;
        let timeline = Timeline::new(&song);
        let order = PlaybackMap::expanded(&song, &timeline).unwrap();
        let score = SyncScore::new(&song, &order);
        let mut recording = Recording::youtube("Timing study".into(), "M7lc1UVf-VE").unwrap();
        for (measure, ms) in [(0, 0), (3, 4501)] {
            recording
                .set_sync_marker(
                    &score,
                    SyncMarker {
                        id: Uuid::new_v4(),
                        position: SyncPosition {
                            measure,
                            ..SyncPosition::default()
                        },
                        timestamp: Milliseconds(ms),
                        score_structure: None,
                        description: String::new(),
                    },
                    None,
                )
                .unwrap();
        }
        let advanced = TimingMap::new(&score, &timeline, &recording).unwrap();
        let quick = OffsetMap::new(&score, &timeline, QuickSync::default(), None).unwrap();
        let downbeat = timeline.starts()[1];
        let quick_target = seek_target(
            &score,
            &timeline,
            downbeat,
            Milliseconds(0),
            quick.recording_range().clone(),
            |ms| quick.score_at(&timeline, &order, ms),
            |tick| quick.recording_at(&timeline, &order, tick),
        );
        let advanced_target = seek_target(
            &score,
            &timeline,
            downbeat,
            Milliseconds(0),
            advanced.recording_range().unwrap(),
            |ms| advanced.score_at(&timeline, &order, ms),
            |tick| advanced.recording_at(&timeline, &order, tick),
        );
        assert_eq!(quick_target, Some((downbeat, Milliseconds(1679))));
        assert_eq!(advanced_target, Some((downbeat, Milliseconds(1501))));
        assert_eq!(
            quick
                .score_at(&timeline, &order, 1679.0)
                .unwrap()
                .occurrence_index,
            1
        );
        assert_eq!(
            advanced
                .score_at(&timeline, &order, 1501.0)
                .unwrap()
                .occurrence_index,
            1
        );
    }

    #[test]
    fn paused_seeks_resolve_to_the_saved_maps_when_recorded_pace_changes_mid_song() {
        let mut song = Song::blank();
        song.measures = vec![song.measures[0].clone(); 8];
        let timeline = Timeline::new(&song);
        let order = PlaybackMap::expanded(&song, &timeline).unwrap();
        let score = SyncScore::new(&song, &order);
        let mut recording =
            Recording::youtube("Original timing study".into(), "M7lc1UVf-VE").unwrap();
        for (measure, ms) in [(0, 0), (4, 8_000), (7, 12_000)] {
            recording
                .set_sync_marker(
                    &score,
                    SyncMarker {
                        id: Uuid::new_v4(),
                        position: SyncPosition {
                            measure,
                            ..SyncPosition::default()
                        },
                        timestamp: Milliseconds(ms),
                        score_structure: None,
                        description: String::new(),
                    },
                    None,
                )
                .unwrap();
        }
        let quick = OffsetMap::new(&score, &timeline, QuickSync::default(), None).unwrap();
        let advanced = TimingMap::new(&score, &timeline, &recording).unwrap();
        let mut display = DisplayMap::default();
        let mut clock = Clock::default();
        let now = Instant::now();
        // At 12 s the shorter performance reaches bar 8. The constant
        // authored timeline reaches bar 7 at the same recording time.
        for mode in [SyncMode::Quick, SyncMode::Advanced] {
            recording.synchronization.as_mut().unwrap().mode = mode;
            let sample = |clock: &Clock| {
                clock.latest().map(|time| Sample {
                    time,
                    duration: Some(Milliseconds(16_000)),
                    held: false,
                    limit: None,
                })
            };
            let expected = if mode == SyncMode::Quick { 6 } else { 7 };
            for (media, measure) in [(1_000, 0), (12_000, expected)] {
                clock.observe(Milliseconds(media), 1000, PlaybackState::Paused, now, true);
                let frame = display.project(&recording, 0, &score, &timeline, sample(&clock), now);
                assert_eq!(frame.position.unwrap().measure, measure);
                assert!(frame.jump && !frame.playing);
            }
            let tick = timeline.starts()[7];
            let destination = if mode == SyncMode::Quick {
                seek_target(
                    &score,
                    &timeline,
                    tick,
                    Milliseconds(12_000),
                    quick.recording_range().clone(),
                    |ms| quick.score_at(&timeline, &order, ms),
                    |tick| quick.recording_at(&timeline, &order, tick),
                )
            } else {
                seek_target(
                    &score,
                    &timeline,
                    tick,
                    Milliseconds(12_000),
                    advanced.recording_range().unwrap(),
                    |ms| advanced.score_at(&timeline, &order, ms),
                    |tick| advanced.recording_at(&timeline, &order, tick),
                )
            }
            .unwrap();
            let landed = if mode == SyncMode::Quick {
                14_000
            } else {
                12_000
            };
            assert_eq!(destination, (tick, Milliseconds(landed)));
            clock.observe(destination.1, 1000, PlaybackState::Paused, now, true);
            assert_eq!(
                display
                    .project(&recording, 0, &score, &timeline, sample(&clock), now)
                    .position
                    .unwrap()
                    .tick,
                tick as f64
            );
        }
    }

    fn sample(clock: &Clock) -> Option<Sample> {
        clock.latest().map(|time| Sample {
            time,
            duration: Some(Milliseconds(15_000)),
            held: false,
            limit: None,
        })
    }

    #[test]
    fn coverage_edges_follow_the_fresh_playing_estimate_between_reports() {
        let song = Song::blank();
        let timeline = Timeline::new(&song);
        let order = PlaybackMap::expanded(&song, &timeline).unwrap();
        let score = SyncScore::new(&song, &order);
        let mut recording = Recording::youtube("Coverage".into(), "M7lc1UVf-VE").unwrap();
        recording.synchronization.as_mut().unwrap().quick.offset_ms = 1_000;
        let mut display = DisplayMap::default();
        let mut clock = Clock::default();
        let start = Instant::now();
        clock.observe(
            Milliseconds(700),
            1000,
            PlaybackState::Playing,
            start,
            false,
        );
        let before_start = start + Duration::from_millis(250);
        clock.observe(
            Milliseconds(950),
            1000,
            PlaybackState::Playing,
            before_start,
            false,
        );
        let render = |display: &mut DisplayMap, clock: &Clock, now| {
            display.project(&recording, 1, &score, &timeline, sample(clock), now)
        };
        let entering = render(
            &mut display,
            &clock,
            before_start + Duration::from_millis(49),
        );
        assert!(entering.position.is_none());
        let first = render(
            &mut display,
            &clock,
            before_start + Duration::from_millis(50),
        );
        assert_eq!(first.position.unwrap().tick, 0.0);
        assert!(first.jump);

        let near_end = before_start + Duration::from_millis(1900);
        clock.observe(
            Milliseconds(2600),
            1000,
            PlaybackState::Playing,
            near_end - Duration::from_millis(250),
            false,
        );
        clock.observe(
            Milliseconds(2850),
            1000,
            PlaybackState::Playing,
            near_end,
            false,
        );
        let end = near_end + Duration::from_millis(150);
        assert!(render(&mut display, &clock, end).position.is_some());
        let outside = render(&mut display, &clock, end + Duration::from_millis(1));
        assert!(outside.position.is_none());
        assert!(outside.message.contains("After the synchronized range"));

        let ended_at = end + Duration::from_millis(50);
        let at_actual_video_end = display.project(
            &recording,
            1,
            &score,
            &timeline,
            sample(&clock).map(|sample| Sample {
                duration: Some(Milliseconds(3000)),
                ..sample
            }),
            ended_at,
        );
        assert_eq!(at_actual_video_end.position.unwrap().measure, 0);
    }

    #[test]
    fn long_projection_tracks_absolute_reports_through_repeats_and_tempo_changes() {
        use fretforge::music::{Meter, Tempo};

        let mut song = Song::blank();
        song.measures = vec![song.measures[0].clone(); 304];
        song.measures[0].length_ticks = Some(480);
        song.measures[1].repeat_start = true;
        song.measures[2].meter = Meter {
            beats: 3,
            denominator: 4,
        };
        song.measures[2].ending_passes = vec![1];
        song.measures[2].repeat_end = Some(2);
        song.measures[3].meter = Meter {
            beats: 5,
            denominator: 8,
        };
        song.measures[3].ending_passes = vec![2];
        song.tempos.extend([
            Tempo {
                tick: 2400,
                milli_bpm: 90_000,
            },
            Tempo {
                tick: 3840,
                milli_bpm: 150_000,
            },
            Tempo {
                tick: 5040,
                milli_bpm: 120_000,
            },
        ]);
        let timeline = Timeline::new(&song);
        let order = PlaybackMap::expanded(&song, &timeline).unwrap();
        assert_eq!(order.end(), 607.5);
        let score = SyncScore::new(&song, &order);
        let mut recording = Recording::youtube("Timing study".into(), "M7lc1UVf-VE").unwrap();
        recording.synchronization.as_mut().unwrap().quick.offset_ms = 500;
        // Independently authored starts in milliseconds for the pickup, first pass,
        // repeat jump and second ending. The remaining bars are 2 s each.
        let coordinate = |ms: f64| match ms {
            t if t < 500.0 => (0, t * 0.96),
            t if t < 2500.0 => (1, 480.0 + (t - 500.0) * 0.96),
            t if t < 4500.0 => (2, 2400.0 + (t - 2500.0) * 0.72),
            t if t < 6500.0 => (1, 480.0 + (t - 4500.0) * 0.96),
            t if t < 7500.0 => (3, 3840.0 + (t - 6500.0) * 1.2),
            t => (
                4 + ((t - 7500.0) / 2000.0) as usize,
                5040.0 + (t - 7500.0) * 0.96,
            ),
        };
        let at_sample = |clock: &Clock| {
            sample(clock).map(|sample| Sample {
                duration: Some(Milliseconds(615_000)),
                ..sample
            })
        };

        let mut boundary_clock = Clock::default();
        let mut boundary_display = DisplayMap::default();
        let epoch = Instant::now();
        for (media, expected_jump) in [
            (4499, true),
            (4500, true),
            (6499, false),
            (6500, true),
            (7500, false),
        ] {
            let now = epoch + Duration::from_millis(media);
            boundary_clock.observe(
                Milliseconds(media + 500),
                1000,
                PlaybackState::Paused,
                now,
                false,
            );
            let frame = boundary_display.project(
                &recording,
                0,
                &score,
                &timeline,
                at_sample(&boundary_clock),
                now,
            );
            let (measure, tick) = coordinate(media as f64);
            let actual = frame.position.unwrap();
            assert_eq!(actual.measure, measure);
            assert!((actual.tick - tick).abs() < 1e-8);
            assert_eq!(frame.jump, expected_jump);
        }

        for rate in [1000, 1500] {
            for variable_delivery in [false, true] {
                let mut clock = Clock::default();
                let mut display = DisplayMap::default();
                let mut worst_clock_error = 0.0_f64;
                let mut worst_score_error = 0.0_f64;
                let mut last_receipt_lag = 0.0;
                for captured in (0..=600_000_000 / u64::from(rate)).step_by(250) {
                    let media = captured * u64::from(rate) / 1000;
                    let delay = if variable_delivery {
                        40 + media / 5000
                    } else {
                        0
                    };
                    let received = epoch + Duration::from_millis(captured + delay);
                    clock.observe(
                        Milliseconds(500 + media),
                        rate,
                        PlaybackState::Playing,
                        received,
                        false,
                    );
                    if captured == 0 {
                        continue;
                    }
                    let frame_time = received + Duration::from_millis(100);
                    let expected = media as f64 + f64::from(rate) / 10.0;
                    let estimate = clock.latest().unwrap().projected_ms(frame_time) - 500.0;
                    worst_clock_error = worst_clock_error.max((estimate - expected).abs());
                    let frame = display.project(
                        &recording,
                        0,
                        &score,
                        &timeline,
                        at_sample(&clock),
                        frame_time,
                    );
                    let actual = frame.position.unwrap();
                    let (measure, tick) = coordinate(expected);
                    assert_eq!(actual.measure, measure);
                    worst_score_error = worst_score_error.max((actual.tick - tick).abs());
                    assert!(frame.playing);
                    last_receipt_lag =
                        (captured + delay + 100) as f64 * f64::from(rate) / 1000.0 - estimate;
                    assert!(
                        (last_receipt_lag - delay as f64 * f64::from(rate) / 1000.0).abs() < 1e-8
                    );
                }
                println!(
                    "rate {rate}, delayed delivery {variable_delivery}: clock error {worst_clock_error:e} ms, score error {worst_score_error:e} ticks, final delivery lag {last_receipt_lag:.1} ms"
                );
                assert!(worst_clock_error < 1e-8);
                assert!(worst_score_error < 1e-8);
            }
        }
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
                limit: None,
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
