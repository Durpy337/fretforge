//! Native controls for a repeat-aware recording loop. The runner owns no player.
use std::time::Duration;

use eframe::egui::{self, Ui};
use fretforge::{
    audio::repeats::PlaybackMap,
    music::Tick,
    recording::{
        practice::{MediaLoop, Run, Settings, progression},
        sync::SyncScore,
    },
    transport::Timeline,
};

#[cfg(all(windows, feature = "webview2"))]
use fretforge::recording::{
    Milliseconds, Recording,
    practice::{Action, Frame},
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
        self.rate = None;
        self.rates.clear();
        self.media = None;
        #[cfg(all(windows, feature = "webview2"))]
        {
            self.key = None;
        }
    }

    pub fn active(&self) -> bool {
        self.run.is_some()
    }

    pub(in crate::ui) fn transport_range(&self) -> Option<(u64, u64, bool)> {
        let range = self.media.as_ref()?.as_ref().ok()?;
        Some((range.a, range.b, self.active()))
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
        let mut bounds = self.checked_bounds(order);
        let minimum = if is_b { bounds.0 } else { None };
        if let Some(tick) = order.seek_occurrence(timeline, tick, near, |tick| {
            minimum.is_none_or(|a| a < tick)
        }) {
            if is_b {
                bounds.1 = Some(tick);
            } else {
                bounds.0 = Some(tick);
            }
            self.set_bounds(order, bounds);
        } else {
            self.message = "No playable occurrence matches this boundary.";
        }
    }

    pub fn painted_range(
        &self,
        order: &PlaybackMap,
        expanded: Option<Tick>,
    ) -> Option<(Tick, Tick)> {
        let (a, b) = self
            .checked_bounds(order)
            .0
            .zip(self.checked_bounds(order).1)?;
        if a >= b || b > order.expanded_end_tick() {
            return None;
        }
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
        Some((
            start.written_start + a.saturating_sub(start.expanded_start),
            finish.written_start + (b - finish.expanded_start).min(finish.length),
        ))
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
        let quarters =
            f64::from(position.meter.beats) * 4.0 / f64::from(position.meter.denominator);
        Duration::from_secs_f64(
            (quarters * 60_000.0 / f64::from(position.milli_bpm)
                * f64::from(self.settings.count_in.min(4))
                * 1000.0
                / f64::from(rate.max(1)))
            .min(30.0),
        )
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        score: &SyncScore<'_>,
        timeline: &Timeline,
        point: Option<Tick>,
        tab_selection: Option<Tick>,
        selecting: &mut bool,
    ) {
        let order = score.order();
        let song = score.song;
        let end = order.expanded_end_tick();
        if end == 0 {
            return;
        }
        let near = point.unwrap_or(0);
        let (_, written, _) = order.resolve(timeline, order.seconds_at_expanded(timeline, near));
        let picked = tab_selection.unwrap_or(written.floor() as Tick);
        ui.collapsing("A–B loop and training", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.toggle_value(selecting, "Select on tab")
                    .on_hover_text("Drag across the tablature or click A and B. Turn off to seek normally.");
                if ui.button("Set A").clicked() { self.set_written_boundary(order, timeline, picked, near, false); }
                if ui.button("Set B").clicked() { self.set_written_boundary(order, timeline, picked, near, true); }
                if ui.button("Loop measure").clicked()
                    && let Some(p) = timeline.position(picked as f64)
                {
                    self.pick_range(order, timeline, timeline.starts()[p.measure], timeline.starts()[p.measure + 1], near);
                }
                ui.menu_button("Loop section", |ui| {
                    let mut sections = song.measures.iter().enumerate()
                        .filter_map(|(i, measure)| Some((i, measure.section.as_deref()?))).peekable();
                    while let Some((i, name)) = sections.next() {
                        if ui.button(format!("{name} · M{}", i + 1)).clicked() {
                            let last = sections.peek().map_or(timeline.end(), |(j, _)| timeline.starts()[*j]);
                            self.pick_range(order, timeline, timeline.starts()[i], last, near);
                            ui.close();
                        }
                    }
                });
                if ui.button("Loop song").clicked() { self.set_bounds(order, (Some(0), Some(end))); }
                if ui.button("Clear").clicked() { self.set_bounds(order, (None, None)); }
            });
            let mut bounds = self.checked_bounds(order);
            ui.horizontal_wrapped(|ui| {
                boundary_control(ui, order, timeline, "A", &mut bounds.0, 0..=end.saturating_sub(1));
                boundary_control(ui, order, timeline, "B (exclusive)", &mut bounds.1, 1..=end);
            });
            if bounds != self.checked_bounds(order) { self.set_bounds(order, bounds); }
            if self.settings.structure.is_some() && self.settings.structure != Some(order.structure()) {
                ui.small("The repeat structure changed. Select the loop boundaries again.");
            }
            let valid = self.media.as_ref().and_then(|m| m.as_ref().ok()).zip(self.rate)
                .is_some_and(|(range, rate)| range.check_rate(rate).is_ok());
            if let Some(Err(error)) = &self.media {
                ui.small(error);
            } else if !valid && bounds.0.zip(bounds.1).is_some() {
                if let Some((range, rate)) = self.media.as_ref().and_then(|m| m.as_ref().ok()).zip(self.rate) {
                    if let Err(error) = range.check_rate(rate) { ui.small(error); }
                } else {
                    ui.small("Load a visible player and wait for confirmed synchronization coverage.");
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(valid || self.active(), egui::Button::new(if self.active() { "Turn loop off" } else { "Activate loop" })).clicked() {
                    self.toggle();
                }
                let can_start = self.run.as_ref().is_some_and(|run| !run.busy());
                if ui.add_enabled(valid && can_start, egui::Button::new("Play from A")).clicked() {
                    let count = self.count_in(order, timeline, self.rate.unwrap_or(1000));
                    if let Some(run) = &mut self.run { run.start(count); }
                }
                let rest = ui.add(egui::DragValue::new(&mut self.settings.rest_seconds).range(0.0..=30.0)
                    .speed(0.1).prefix("Loop rest ").suffix(" s"));
                if rest.changed() { self.clear_run(); }
            });
            let setup = &mut self.settings.trainer;
            let before = *setup;
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::DragValue::new(&mut setup.start_percent).range(25..=200).prefix("Start ").suffix("%"));
                ui.add(egui::DragValue::new(&mut setup.target_percent).range(setup.start_percent..=200).prefix("Target ").suffix("%"));
                ui.add(egui::DragValue::new(&mut setup.increment).range(1..=175).prefix("Step ").suffix("%"));
                ui.add(egui::DragValue::new(&mut setup.repetitions).range(1..=100).prefix("Reps per stage "));
                ui.checkbox(&mut setup.stop_at_target, "Stop after target repetitions");
            });
            let config = *setup;
            if config != before && let Some(run) = &mut self.run && run.progress().is_some() {
                self.cancel_pending |= run.busy();
                run.cancel_training();
            }
            let plan = progression(config, &self.rates);
            let fastest = plan.last().copied();
            if !plan.is_empty() {
                let rates = plan.iter().map(|&rate| format!("{:.1}%", f32::from(rate) / 10.0)).collect::<Vec<_>>().join(" → ");
                ui.small(format!("Supported progression · {rates}"));
            }
            let ready = self.media.as_ref().and_then(|m| m.as_ref().ok()).zip(fastest)
                .filter(|(range, rate)| range.check_rate(*rate).is_ok());
            if ui.add_enabled(ready.is_some() && self.run.as_ref().is_none_or(|run| !run.busy()), egui::Button::new("Start trainer"))
                .on_disabled_hover_text("Wait for supported rates and select a loop of at least 1.5 seconds at the fastest training speed.")
                .clicked()
                && let Some((&range, _)) = ready
            {
                let count = self.count_in(order, timeline, plan[0]);
                let mut run = Run::new(range, self.settings.rest_seconds);
                run.train(config, plan, count);
                self.clear_run();
                self.run = Some(run);
            }
            if let Some(run) = &mut self.run {
                ui.label(run.status);
                if let Some((rate, completed, reps)) = run.progress() {
                    ui.label(format!("Training · {:.1}% stage · {completed}/{reps} repetitions · {} total", f32::from(rate) / 10.0, run.total));
                    if ui.button("Cancel trainer").clicked() {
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
        });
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
    let mut value = tick.unwrap_or(*limits.start());
    let label = ui.label(label);
    if ui
        .add(
            egui::DragValue::new(&mut value)
                .range(limits)
                .suffix(" expanded tick"),
        )
        .labelled_by(label.id)
        .changed()
    {
        *tick = Some(value);
    }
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
    } else {
        ui.small("Unset");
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
        let Some(recording) = self.session.video.selected_recording(&project.recordings) else {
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
        if self.session.video.assisted.active() {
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
            if practice.run.take().is_some() {
                practice.message =
                    "Synchronization changed. Review the loop and activate it again.";
                if view.pending {
                    player.host.pause_for_hide(now);
                }
            }
            let score = SyncScore::new(&project.song, order);
            practice.media = Some(
                ReferenceMap::new(&score, timeline, recording, Some(duration)).and_then(|map| {
                    MediaLoop::from_score(&map, order, timeline, bounds).map_err(str::to_owned)
                }),
            );
            practice.key = Some(Key {
                generation,
                recording: recording.clone(),
                duration,
                bounds,
            });
        }
        let Some(run) = &mut practice.run else {
            return;
        };
        let previous_total = run.total;
        let frame = Frame {
            now,
            observation: view.observation,
            pending: view.pending,
            failed: view.warning.is_some(),
        };
        if let Some(action) = run.update(frame) {
            let delivered = match action {
                Action::Pause => player.host.try_send(Command::Pause, now),
                Action::Seek(time) => player.host.seek_practice(time, now),
                Action::Play => player.host.try_send(Command::Play, now),
                Action::Rate(rate) => player.host.try_send(Command::Rate(rate), now),
            };
            if !delivered {
                run.suspend(
                    "YouTube could not receive the practice command. Use Play from A to retry.",
                );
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
        context.request_repaint_after(Duration::from_millis(90));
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
