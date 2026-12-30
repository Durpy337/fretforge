//! Native controls for a repeat-aware recording loop. The runner owns no player.
use std::time::Duration;

use crate::ui::{
    design,
    tab::{
        loop_view::{Appearance, Boundary, LoopView, move_boundary},
        practice_ui,
    },
};

use eframe::egui::{self, Ui};
use fretforge::{
    audio::repeats::PlaybackMap,
    music::Tick,
    recording::{
        practice::{CountIn, MediaLoop, Run, Settings, progression},
        sync::SyncScore,
    },
    transport::Timeline,
};

#[cfg(all(windows, feature = "webview2"))]
use fretforge::recording::{
    Milliseconds, Recording,
    practice::{Action, Frame, SeekCountIn},
    reference::ReferenceMap,
};
#[cfg(all(windows, feature = "webview2"))]
use std::time::Instant;

#[derive(Default)]
pub(in crate::ui) struct Panel {
    pub settings: Settings,
    pub(super) run: Option<Run>,
    rates: Vec<u16>,
    rate: Option<u16>,
    media: Option<Result<MediaLoop, String>>,
    #[cfg(all(windows, feature = "webview2"))]
    key: Option<Key>,
    message: &'static str,
    cancel_pending: bool,
    retry: bool,
    #[cfg(all(windows, feature = "webview2"))]
    pub(super) seek_count: Option<SeekCountIn>,
    #[cfg(all(windows, feature = "webview2"))]
    pub(super) seek_warning: Option<&'static str>,
}

#[cfg(all(windows, feature = "webview2"))]
struct Key {
    generation: u64,
    recording: Recording,
    duration: Milliseconds,
    bounds: (Option<Tick>, Option<Tick>),
}

impl Panel {
    pub(super) fn interrupt(&mut self) {
        if self.run.take().is_some() {
            self.message = "Recording practice stopped. Loop boundaries are retained.";
        }
        self.cancel_pending = false;
        self.retry = false;
        self.rate = None;
        self.rates.clear();
        self.media = None;
        #[cfg(all(windows, feature = "webview2"))]
        {
            self.key = None;
            self.seek_count = None;
            self.seek_warning = None;
        }
    }

    pub(in crate::ui) fn training_feedback(
        &self,
        now: std::time::Instant,
    ) -> Option<(String, String)> {
        let run = self.run.as_ref()?;
        let (rate, done, reps) = run.progress()?;
        let target = progression(self.settings.trainer, &self.rates)
            .last()
            .copied()
            .unwrap_or(rate);
        let target = f32::from(target) / 10.0;
        let compact = run.countdown(now).map_or_else(
            || format!("{done}/{reps} → {target:.0}%"),
            |left| format!("Rest · {left:.1} s"),
        );
        let details = format!(
            "Training · {:.1}% · {done}/{reps} confirmed reps · target {target:.1}% · {} total
{}",
            f32::from(rate) / 10.0,
            run.total,
            run.status,
        );
        Some((compact, details))
    }

    pub fn active(&self) -> bool {
        self.run.is_some()
    }

    /// The reason the loop stopped unexpectedly, until it restarts or is turned off.
    pub(in crate::ui) fn failure(&self) -> Option<&'static str> {
        self.run.as_ref()?.failure()
    }

    pub(in crate::ui) fn can_retry(&self) -> bool {
        self.failure().is_some()
            && self.loop_fits()
            && self
                .media
                .as_ref()
                .and_then(|media| media.as_ref().ok())
                .zip(self.rate)
                .is_some_and(|(range, rate)| range.check_rate(rate).is_ok())
    }

    pub(super) fn loop_fits(&self) -> bool {
        !matches!(self.media, Some(Err(_)))
    }

    /// Restarts from A on the next update, with the same count-in as **Play from A**.
    pub(in crate::ui) fn retry(&mut self) {
        self.retry = self.can_retry();
    }

    fn play_from_a(&mut self, order: &PlaybackMap, timeline: &Timeline) {
        self.cancel_seek_count();
        let count = self.count_in(order, timeline, self.rate.unwrap_or(1000));
        if let Some(run) = &mut self.run {
            run.start(count);
        }
    }

    /// YouTube revises its reported duration while it loads and starts a cue. The loop continues
    /// while its media boundaries are unaffected. Returns whether a run was stopped.
    #[cfg(all(windows, feature = "webview2"))]
    fn refresh_media(&mut self, key: Key, media: Result<MediaLoop, String>) -> bool {
        let duration_only = self.key.as_ref().is_some_and(|old| {
            old.generation == key.generation
                && old.recording == key.recording
                && old.bounds == key.bounds
        });
        let mut stopped = false;
        if let Some(run) = &mut self.run {
            if !duration_only {
                self.run = None;
                self.message = "Synchronization changed. Review the loop and activate it again.";
                stopped = true;
            } else if media.as_ref() != Ok(&run.range) {
                if let Ok(range) = &media {
                    run.range = *range;
                }
                run.fail("YouTube changed the video length and the loop no longer fits. Move B earlier or retry.");
                stopped = true;
            }
        }
        self.media = Some(media);
        self.key = Some(key);
        stopped
    }

    pub(in crate::ui) fn transport_range(&self) -> Option<(u64, u64, Appearance)> {
        let range = self.media.as_ref()?.as_ref().ok()?;
        Some((range.a, range.b, self.appearance()))
    }

    fn appearance(&self) -> Appearance {
        if self.run.as_ref().is_some_and(|run| run.paused())
            || self.media.as_ref().is_some_and(Result::is_err)
        {
            Appearance::Suspended
        } else if self.active() {
            Appearance::Enabled
        } else {
            Appearance::Selected
        }
    }

    pub fn set_bounds(&mut self, order: &PlaybackMap, bounds: (Option<Tick>, Option<Tick>)) {
        if self.settings.bounds != bounds {
            self.clear_run();
            self.media = None;
            self.message = "";
            self.settings.bounds = bounds;
            self.settings.structure = Some(order.structure());
        }
    }

    pub fn checked_bounds(&self, order: &PlaybackMap) -> (Option<Tick>, Option<Tick>) {
        if self.settings.structure == Some(order.structure()) {
            self.settings.bounds
        } else {
            (None, None)
        }
    }

    pub fn pick_range(
        &mut self,
        order: &PlaybackMap,
        timeline: &Timeline,
        a: Tick,
        b: Tick,
        current: Tick,
    ) {
        let near = order.seconds_at_expanded(timeline, current);
        if let Some((a, b)) = order.practice_ticks(timeline, a, b, near) {
            self.set_bounds(order, (Some(a), Some(b)));
        } else {
            self.message = "No playable repeat occurrence matches the selected range.";
        }
    }

    pub fn toggle(&mut self) {
        if self.run.is_some() {
            self.clear_run();
            self.message = "Loop off.";
        } else if let Some(Ok(range)) = self.media
            && let Some(rate) = self.rate
            && range.check_rate(rate).is_ok()
        {
            self.run = Some(Run::new(range, self.settings.rest_seconds));
            self.message = "";
        } else {
            self.message = "Set an in-coverage loop and wait for the player.";
        }
    }

    fn clear_run(&mut self) {
        self.cancel_pending |= self.run.take().is_some_and(|run| run.busy());
    }

    pub fn set_written_boundary(
        &mut self,
        order: &PlaybackMap,
        timeline: &Timeline,
        tick: Tick,
        current: Tick,
        is_b: bool,
    ) {
        let near = order.seconds_at_expanded(timeline, current);
        let bounds = self.checked_bounds(order);
        let edge = if is_b { Boundary::B } else { Boundary::A };
        let limit = order.expanded_end_tick();
        if let Some(next) = order
            .seek_occurrence(timeline, tick, near, |point| {
                move_boundary(bounds, edge, point, limit).is_some()
            })
            .and_then(|point| move_boundary(bounds, edge, point, limit))
        {
            self.set_bounds(order, next);
        } else {
            self.message = "No playable occurrence matches this boundary.";
        }
    }

    pub fn move_boundary(
        &mut self,
        order: &PlaybackMap,
        timeline: &Timeline,
        edge: Boundary,
        written: Tick,
    ) {
        let edges = self.checked_bounds(order);
        let original = if edge == Boundary::A {
            edges.0
        } else {
            edges.1
        };
        let Some(original) = original else { return };
        let near = order.seconds_at_expanded(timeline, original);
        let limit = order.expanded_end_tick();
        if let Some(tick) = order.seek_occurrence(timeline, written, near, |tick| {
            move_boundary(edges, edge, tick, limit).is_some()
        }) {
            if let Some(edges) = move_boundary(edges, edge, tick, limit) {
                self.set_bounds(order, edges);
            }
        } else {
            self.message = "No playable repeat occurrence fits the moved boundary.";
        }
    }

    /// The written measure that plays after the one at `expanded`, with repeats and the loop.
    pub(in crate::ui) fn next_measure(&self, order: &PlaybackMap, expanded: Tick) -> Option<usize> {
        let bars = order.occurrences();
        let after = |tick| bars.partition_point(|occ| occ.expanded_start <= tick);
        let next = after(expanded);
        if self.active()
            && let (Some(a), Some(b)) = self.checked_bounds(order)
            && expanded < b
            && bars.get(next).is_none_or(|occ| occ.expanded_start >= b)
        {
            return bars.get(after(a).checked_sub(1)?).map(|occ| occ.measure);
        }
        bars.get(next).map(|occ| occ.measure)
    }

    pub fn loop_view(&self, order: &PlaybackMap, expanded: Option<Tick>) -> Option<LoopView> {
        let edges = self.checked_bounds(order);
        let appearance = self.appearance();
        if edges == (None, None) {
            return None;
        }
        let bars = order.occurrences();
        let written_edge = |tick: Tick, exclusive: bool| {
            let point = tick.saturating_sub(Tick::from(exclusive));
            let index = bars
                .partition_point(|occ| occ.expanded_start <= point)
                .checked_sub(1)?;
            let occ = bars.get(index)?;
            Some(occ.written_start + (tick - occ.expanded_start).min(occ.length))
        };
        let start_only = || LoopView {
            range: None,
            edges: (
                edges.0.and_then(|a| written_edge(a, false)),
                edges.1.and_then(|b| written_edge(b, true)),
            ),
            appearance,
        };
        let Some((a, b)) = edges
            .0
            .zip(edges.1)
            .filter(|(a, b)| a < b && *b <= order.expanded_end_tick())
        else {
            return Some(start_only());
        };
        let bars = order.occurrences();
        let index = |tick| {
            bars.partition_point(|occurrence| occurrence.expanded_start <= tick)
                .saturating_sub(1)
        };
        let first = index(a);
        let last = index(b - 1);
        let current = index(expanded.unwrap_or(a)).clamp(first, last);
        // The written score has one copy of each measure. Show the contiguous
        // written fragment for the current pass, including context on either side.
        let begin = (first.max(current.saturating_sub(64))..current)
            .rev()
            .take_while(|&i| bars[i].measure + 1 == bars[i + 1].measure)
            .last()
            .unwrap_or(current);
        let end = ((current + 1)..=last.min(current + 64))
            .take_while(|&i| bars[i - 1].measure + 1 == bars[i].measure)
            .last()
            .unwrap_or(current);
        let start = bars[begin];
        let finish = bars[end];
        let range = (
            start.written_start + a.saturating_sub(start.expanded_start),
            finish.written_start + (b - finish.expanded_start).min(finish.length),
        );
        Some(LoopView {
            range: Some(range),
            edges: (
                (begin == first).then_some(range.0),
                (end == last).then_some(range.1),
            ),
            appearance,
        })
    }

    fn count_in(&self, order: &PlaybackMap, timeline: &Timeline, rate: u16) -> Duration {
        let Some(a) = self.checked_bounds(order).0 else {
            return Duration::ZERO;
        };
        let authored = order.seconds_at_expanded(timeline, a);
        let (_, written, _) = order.resolve(timeline, authored);
        let Some(position) = timeline.position(written) else {
            return Duration::ZERO;
        };
        CountIn::new(position, self.settings.count_in.min(4)).duration(rate)
    }

    /// The count-in shared by every source, at the tempo of A.
    #[cfg(all(windows, feature = "webview2"))]
    fn repeat_count(&self, order: &PlaybackMap, timeline: &Timeline, measures: u8) -> CountIn {
        self.checked_bounds(order)
            .0
            .and_then(|a| {
                let authored = order.seconds_at_expanded(timeline, a);
                timeline.position(order.resolve(timeline, authored).1)
            })
            .map_or_else(CountIn::default, |position| {
                CountIn::new(position, measures)
            })
    }

    /// The last recording millisecond the playhead may show while the loop is repeating.
    #[cfg(all(windows, feature = "webview2"))]
    pub(super) fn hold_at(&self, state: fretforge::recording::clock::PlaybackState) -> Option<u64> {
        self.run.as_ref()?.hold_at(state)
    }

    #[cfg(all(windows, feature = "webview2"))]
    pub(super) fn count_pulses(&self, now: Instant) -> Option<u16> {
        self.run.as_ref()?.pulses(now)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        score: &SyncScore<'_>,
        timeline: &Timeline,
        point: Option<Tick>,
        tab_selection: Option<Tick>,
        selecting: &mut bool,
        repeat_measures: &mut u8,
    ) {
        let order = score.order();
        let song = score.song;
        let end = order.expanded_end_tick();
        if end == 0 {
            return;
        }
        let bounds = self.checked_bounds(order);
        let authored = bounds.0.zip(bounds.1).filter(|(a, b)| a < b).map(|(a, b)| {
            order.seconds_at_expanded(timeline, b) - order.seconds_at_expanded(timeline, a)
        });
        let mapped = self
            .media
            .as_ref()
            .and_then(|range| range.as_ref().ok())
            .map(|range| (range.b - range.a) as f64 / 1000.0);
        let near = point.unwrap_or(0);
        let (_, written, _) = order.resolve(timeline, order.seconds_at_expanded(timeline, near));
        let picked = tab_selection.unwrap_or(written.floor() as Tick);
        let valid = self
            .media
            .as_ref()
            .and_then(|m| m.as_ref().ok())
            .zip(self.rate)
            .is_some_and(|(range, rate)| range.check_rate(rate).is_ok());
        let mut active = self.active();
        design::group(ui, "", |ui| {
            if ui
                .add_enabled_ui(valid || active, |ui| {
                    design::switch_row(
                        ui,
                        &mut active,
                        "A–B loop",
                        "Repeat from A up to the exclusive B boundary.",
                    )
                })
                .inner
                .changed()
            {
                self.toggle();
            }
            let can_start = valid && self.run.as_ref().is_some_and(|run| !run.busy());
            let width = ui.available_width();
            if ui
                .add_enabled_ui(can_start, |ui| {
                    design::wide_button(ui, "Play from A", width)
                })
                .inner
                .on_disabled_hover_text("Turn on the A–B loop first.")
                .clicked()
            {
                self.play_from_a(order, timeline);
            }
            self.run_status(ui);
        });
        let labels = [(bounds.0, false), (bounds.1, true)]
            .map(|(tick, end)| practice_ui::boundary_label(timeline, Some(order), tick, end));
        let lengths = practice_ui::Lengths {
            authored,
            media: mapped,
            speed: f64::from(self.rate.unwrap_or(1000)) / 1000.0,
        };
        design::group(ui, "Range", |ui| {
            if let Some(edge) = practice_ui::loop_range(ui, &labels[0], &labels[1], &lengths) {
                self.set_written_boundary(order, timeline, picked, near, edge == Boundary::B);
            }
            if authored.is_some() && mapped.is_none() {
                ui.small("Recording duration requires synchronization coverage.");
            }
            match practice_ui::loop_picker(ui, song, timeline, selecting) {
                Some(practice_ui::Pick::OnTab) => ui.close(),
                Some(practice_ui::Pick::Measure) => {
                    if let Some(p) = timeline.position(picked as f64) {
                        let starts = timeline.starts();
                        let (a, b) = (starts[p.measure], starts[p.measure + 1]);
                        self.pick_range(order, timeline, a, b, near);
                    }
                }
                Some(practice_ui::Pick::Song) => self.set_bounds(order, (Some(0), Some(end))),
                Some(practice_ui::Pick::Clear) => self.set_bounds(order, (None, None)),
                Some(practice_ui::Pick::Range(a, b)) => {
                    self.pick_range(order, timeline, a, b, near);
                    ui.close();
                }
                None => {}
            }
            self.advanced_bounds(ui, order, timeline, end);
        });
        let bounds = self.checked_bounds(order);
        if self.settings.structure.is_some() && self.settings.structure != Some(order.structure()) {
            ui.small("The repeat structure changed. Select the loop boundaries again.");
        }
        if let Some(Err(error)) = &self.media {
            ui.small(error);
        } else if !valid && bounds.0.zip(bounds.1).is_some() {
            if let Some((range, rate)) = self
                .media
                .as_ref()
                .and_then(|m| m.as_ref().ok())
                .zip(self.rate)
            {
                if let Err(error) = range.check_rate(rate) {
                    ui.small(error);
                }
            } else {
                ui.small("Load a visible player and wait for confirmed synchronization coverage.");
            }
        }
        design::group(ui, "Between repeats", |ui| {
            practice_ui::repeat_count(ui, repeat_measures);
            if practice_ui::rest_field(ui, &mut self.settings.rest_seconds) {
                self.clear_run();
            }
        });
        design::group(ui, "Progressive speed training", |ui| {
            self.training_setup(ui, order, timeline);
        });
    }

    fn run_status(&mut self, ui: &mut Ui) {
        if self.failure().is_some()
            && ui
                .add_enabled(self.can_retry(), egui::Button::new("Retry"))
                .on_hover_text("Play from A again.")
                .clicked()
        {
            self.retry();
        }
        if let Some(run) = &mut self.run {
            ui.label(run.status);
            if let Some((rate, completed, reps)) = run.progress() {
                ui.label(format!(
                    "Training · {:.1}% stage · {completed}/{reps} repetitions · {} total",
                    f32::from(rate) / 10.0,
                    run.total
                ));
                if ui.button("Stop training").clicked() {
                    self.cancel_pending |= run.busy();
                    run.cancel_training();
                }
            } else {
                ui.small(format!("{} completed loop passes", run.total));
            }
            if let Some(remaining) = run.countdown(std::time::Instant::now()) {
                ui.strong(format!("Resume in {:.1} s", remaining));
            }
        } else if !self.message.is_empty() {
            ui.small(self.message);
        }
    }

    fn advanced_bounds(
        &mut self,
        ui: &mut Ui,
        order: &PlaybackMap,
        timeline: &Timeline,
        end: Tick,
    ) {
        let mut bounds = self.checked_bounds(order);
        ui.collapsing("Advanced · expanded ticks and passes", |ui| {
            boundary_control(
                ui,
                order,
                timeline,
                "A",
                &mut bounds.0,
                0..=end.saturating_sub(1),
            );
            boundary_control(ui, order, timeline, "B (exclusive)", &mut bounds.1, 1..=end);
        });
        if bounds != self.checked_bounds(order) && bounds.0.zip(bounds.1).is_none_or(|(a, b)| a < b)
        {
            self.set_bounds(order, bounds);
        }
    }

    fn training_setup(&mut self, ui: &mut Ui, order: &PlaybackMap, timeline: &Timeline) {
        let setup = &mut self.settings.trainer;
        let before = *setup;
        practice_ui::trainer_fields(ui, setup);
        let config = *setup;
        if config != before
            && let Some(run) = &mut self.run
            && run.progress().is_some()
        {
            self.cancel_pending |= run.busy();
            run.cancel_training();
        }
        let plan = progression(config, &self.rates);
        let fastest = plan.last().copied();
        if !plan.is_empty() {
            let rates = plan
                .iter()
                .map(|&rate| format!("{:.1}%", f32::from(rate) / 10.0))
                .collect::<Vec<_>>()
                .join(" → ");
            ui.small(format!("Supported progression · {rates}"));
        }
        let ready = self
            .media
            .as_ref()
            .and_then(|m| m.as_ref().ok())
            .copied()
            .zip(fastest)
            .filter(|(range, rate)| range.check_rate(*rate).is_ok());
        let can_start = ready.is_some() && self.run.as_ref().is_none_or(|run| !run.busy());
        if ui
            .add_enabled_ui(can_start, |ui| {
                design::action(ui, "Start trainer", design::Action::Primary)
            })
            .inner
            .on_disabled_hover_text("Wait for supported rates and select a loop of at least 1.5 seconds at the fastest training speed.")
            .clicked()
            && let Some((range, _)) = ready
        {
            self.cancel_seek_count();
            let count = self.count_in(order, timeline, plan[0]);
            let mut run = Run::new(range, self.settings.rest_seconds);
            run.train(config, plan, count);
            self.clear_run();
            self.run = Some(run);
        }
    }

    fn cancel_seek_count(&mut self) {
        #[cfg(all(windows, feature = "webview2"))]
        if self.seek_count.take().is_some() {
            self.cancel_pending = true;
        }
    }
}

fn boundary_control(
    ui: &mut Ui,
    order: &PlaybackMap,
    timeline: &Timeline,
    label: &str,
    tick: &mut Option<Tick>,
    limits: std::ops::RangeInclusive<Tick>,
) {
    practice_ui::advanced_tick(ui, label, tick, limits);
    if let Some(value) = tick {
        let value = *value;
        let end = order.expanded_end_tick();
        if value == end {
            ui.small("Song end");
            return;
        }
        let seconds = order.seconds_at_expanded(timeline, value);
        let (occurrence, written, _) = order.resolve(timeline, seconds);
        if let Some(position) = timeline.position(written.round())
            && let Some(bar) = order.occurrences().get(occurrence)
        {
            let passes = order.occurrences_for_measure(bar.measure);
            let current = passes.partition_point(|&index| index < occurrence);
            ui.small(format!(
                "M{} beat {}",
                position.measure + 1,
                position.beat + 1
            ));
            if passes.len() > 1 {
                let mut pass = current + 1;
                if ui
                    .add(
                        egui::DragValue::new(&mut pass)
                            .range(1..=passes.len())
                            .prefix("Pass "),
                    )
                    .changed()
                {
                    let offset = value - bar.expanded_start;
                    *tick = Some(order.occurrences()[passes[pass - 1]].expanded_start + offset);
                }
            }
        }
    }
}

#[cfg(all(windows, feature = "webview2"))]
impl super::super::FretForge {
    pub(in crate::ui) fn update_recording_practice(&mut self, context: &egui::Context) {
        use super::{
            bridge::{Command, Status},
            video_id,
        };
        let Some(project) = self.session.document.as_ref().map(|doc| &doc.project) else {
            return;
        };
        if self.session.video.is_hidden() || self.session.video.is_pausing() {
            return;
        }
        let trial = self.session.video.trial();
        let Some(recording) = trial
            .as_deref()
            .or_else(|| self.session.video.selected_recording(&project.recordings))
        else {
            return;
        };
        let Some(player) = self
            .session
            .video
            .player
            .as_ref()
            .filter(|p| video_id(recording) == Some(p.id.as_str()))
        else {
            return;
        };
        let now = Instant::now();
        let view = player.host.view(now);
        let practice = &mut self.session.video.practice;
        // A loop would move the video while it is being listened to.
        if self.session.video.assisted.active() || self.session.video.automatic.listening() {
            if practice.run.as_ref().is_some_and(|run| run.busy()) {
                player.host.interrupt(Command::Pause, now);
            }
            practice.interrupt();
            return;
        }
        if std::mem::take(&mut practice.cancel_pending)
            && (view.pending
                || matches!(
                    view.status,
                    Status::Playback(fretforge::recording::clock::PlaybackState::Playing)
                ))
        {
            player.host.interrupt(Command::Pause, now);
            return;
        }
        if !matches!(view.status, Status::Playback(_)) {
            practice.interrupt();
            return;
        }
        let send = |action| match action {
            Action::Pause => player.host.try_send(Command::Pause, now),
            Action::Seek(time) => player.host.seek_practice(time, now),
            Action::Play => player.host.try_send(Command::Play, now),
            Action::Rate(rate) => player.host.try_send(Command::Rate(rate), now),
        };
        if let Some(mut count) = practice.seek_count.take() {
            let counting = count.remaining(now).is_some();
            match count.update(Frame {
                now,
                observation: view.observation,
                pending: view.pending,
                failed: view.warning.is_some(),
            }) {
                Ok(action) => {
                    if !action.is_none_or(send) {
                        practice.seek_warning = Some(
                            "YouTube could not complete the seek count-in. Press Play to continue.",
                        );
                    } else if action == Some(Action::Play) {
                        player
                            .host
                            .trace_event(|| serde_json::json!({ "kind": "seek_count_in_resume" }));
                    } else {
                        if !counting && count.remaining(now).is_some() {
                            player.host.trace_event(|| {
                                serde_json::json!({
                                    "kind": "seek_count_in_start",
                                    "position_ms": view.observation.map(|sample| sample.position.0),
                                    "rate_milli": view.observation.map(|sample| sample.rate_milli),
                                })
                            });
                        }
                        practice.seek_count = Some(count);
                        context.request_repaint_after(Duration::from_millis(60));
                    }
                }
                Err(reason) => practice.seek_warning = Some(reason),
            }
            return;
        }
        practice.rates.clone_from(&view.rates);
        practice.rate = view
            .observation
            .filter(|sample| sample.fresh(now))
            .map(|sample| sample.rate_milli);
        let Some((duration, order)) = view.duration.zip(self.session.playback.sync_order()) else {
            practice.interrupt();
            return;
        };
        let timeline = self.session.playback.timeline();
        let bounds = practice.checked_bounds(order);
        let generation = self.session.generation;
        if practice.media.is_none()
            || practice.key.as_ref().is_none_or(|key| {
                key.generation != generation
                    || key.duration != duration
                    || key.recording != *recording
                    || key.bounds != bounds
            })
        {
            let score = SyncScore::new(&project.song, order);
            let media =
                ReferenceMap::new(&score, timeline, recording, Some(duration)).and_then(|map| {
                    MediaLoop::from_score(&map, order, timeline, bounds).map_err(str::to_owned)
                });
            let key = Key {
                generation,
                recording: recording.clone(),
                duration,
                bounds,
            };
            if practice.refresh_media(key, media) && view.pending {
                player.host.pause_for_hide(now);
            }
        }
        if std::mem::take(&mut practice.retry) && practice.can_retry() {
            practice.play_from_a(order, timeline);
        }
        let measures = self.session.playback.options.loop_length();
        let repeat_count = practice.repeat_count(order, timeline, measures);
        let Some(run) = &mut practice.run else {
            return;
        };
        run.repeat_count = repeat_count;
        let previous_total = run.total;
        let frame = Frame {
            now,
            observation: view.observation,
            pending: view.pending,
            failed: view.warning.is_some(),
        };
        if let Some(action) = run.update(frame) {
            if !send(action) {
                run.fail("YouTube could not receive the practice command.");
            } else if let Action::Seek(target) = action {
                player.host.trace_event(|| {
                    serde_json::json!({
                        "kind": "practice_seek", "a_ms": target, "b_ms": run.range.b,
                        "from_ms": view.observation.map(|sample| sample.position.0),
                    })
                });
            }
        }
        if run.total != previous_total {
            player.host.trace_event(|| {
                serde_json::json!({
                    "kind": "practice_pass", "total": run.total,
                    "position_ms": view.observation.map(|sample| sample.position.0),
                    "a_ms": run.range.a, "b_ms": run.range.b,
                })
            });
        }
        let wake = Duration::from_millis(90);
        context.request_repaint_after(run.until_end(frame).map_or(wake, |end| end.min(wake)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fretforge::music::Song;

    #[test]
    fn closing_the_host_for_comparison_keeps_bounds_and_invalidates_the_loop() {
        let song = Song::blank();
        let timeline = Timeline::new(&song);
        let order = PlaybackMap::expanded(&song, &timeline).unwrap();
        let mut video = super::super::Panel::default();
        let bounds = (Some(100), Some(1800));
        video.practice.set_bounds(&order, bounds);
        video.practice.run = Some(Run::new(MediaLoop { a: 1000, b: 3500 }, 0.0));
        video.close();
        assert!(!video.practice.active());
        assert_eq!(video.practice.checked_bounds(&order), bounds);
        let next_project = super::super::Panel::default();
        assert_eq!(next_project.practice.checked_bounds(&order), (None, None));
    }

    #[test]
    fn the_next_measure_follows_the_song_and_an_active_loop() {
        let mut song = Song::blank();
        song.measures = vec![song.measures[0].clone(); 4];
        let order = PlaybackMap::expanded(&song, &Timeline::new(&song)).unwrap();
        let start = |index: usize| order.occurrences()[index].expanded_start;
        let mut practice = Panel::default();
        assert_eq!(practice.next_measure(&order, start(0)), Some(1));
        assert_eq!(practice.next_measure(&order, start(2) + 1), Some(3));
        assert_eq!(practice.next_measure(&order, start(3)), None);

        practice.set_bounds(&order, (Some(start(1)), Some(start(3))));
        assert_eq!(practice.next_measure(&order, start(2)), Some(3), "loop off");
        practice.run = Some(Run::new(MediaLoop { a: 1000, b: 3500 }, 0.0));
        assert_eq!(practice.next_measure(&order, start(1)), Some(2));
        assert_eq!(practice.next_measure(&order, start(2)), Some(1));
        assert_eq!(practice.next_measure(&order, start(3)), None);
    }

    #[cfg(all(windows, feature = "webview2"))]
    #[test]
    fn a_revised_duration_keeps_a_loop_that_still_fits_and_explains_one_that_does_not() {
        let recording = Recording::youtube("Study".into(), "M7lc1UVf-VE").unwrap();
        let key = |duration, generation| Key {
            generation,
            recording: recording.clone(),
            duration: Milliseconds(duration),
            bounds: (Some(0), Some(1800)),
        };
        let range = MediaLoop { a: 6000, b: 8000 };
        let mut practice = Panel {
            rate: Some(1000),
            ..Panel::default()
        };
        assert!(!practice.refresh_media(key(601_000, 1), Ok(range)));
        let mut run = Run::new(range, 0.0);
        run.start(Duration::ZERO);
        practice.run = Some(run);

        // The revisions observed whenever a fresh cue starts and later pauses.
        for duration in [600_061, 601_000, 600_000] {
            assert!(!practice.refresh_media(key(duration, 1), Ok(range)));
            assert!(practice.run.as_ref().unwrap().busy());
            assert_eq!(practice.failure(), None);
        }

        assert!(practice.refresh_media(key(7000, 1), Err("outside".into())));
        assert!(practice.failure().unwrap().contains("video length"));
        assert!(!practice.loop_fits() && !practice.can_retry());
        assert!(!practice.refresh_media(key(601_000, 1), Ok(range)));
        assert!(practice.can_retry());
        practice.retry();
        assert!(practice.retry);

        assert!(practice.refresh_media(key(601_000, 2), Ok(range)));
        assert!(!practice.active());
        assert!(practice.message.starts_with("Synchronization changed"));
    }

    #[test]
    fn changing_an_expanded_boundary_discards_an_in_flight_transition() {
        let song = Song::blank();
        let timeline = Timeline::new(&song);
        let order = PlaybackMap::expanded(&song, &timeline).unwrap();
        let mut practice = Panel::default();
        practice.set_bounds(&order, (Some(0), Some(1800)));
        let mut run = Run::new(MediaLoop { a: 1000, b: 3500 }, 0.0);
        run.start(Duration::ZERO);
        practice.run = Some(run);
        practice.set_bounds(&order, (Some(0), Some(1500)));
        assert!(!practice.active());
        assert!(practice.cancel_pending);
        assert_eq!(practice.checked_bounds(&order), (Some(0), Some(1500)));
        let mut changed_score = song.clone();
        changed_score.measures.push(song.measures[0].clone());
        let changed_order =
            PlaybackMap::expanded(&changed_score, &Timeline::new(&changed_score)).unwrap();
        assert_eq!(practice.checked_bounds(&changed_order), (None, None));
    }
}
