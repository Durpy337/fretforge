//! Practice workflow for previewing a confirmed recording alignment.
use std::time::Instant;

use eframe::egui::{Button, Ui};
use fretforge::{
    music::Tick,
    recording::{
        Milliseconds, Recording,
        assisted::Correction,
        quick::SyncMode,
        sync::{SyncPosition, SyncScore},
    },
    transport::Timeline,
};

use super::{FretForge, editor::time_label};
use crate::ui::design::{self, Action, Mark};

type Capture = (Milliseconds, u64);

struct Preview {
    correction: Correction,
    capture: Capture,
    generation: u64,
    replace_unlocated: bool,
}

#[derive(Default)]
pub(in crate::ui) struct Panel {
    active: bool,
    selected: Option<Tick>,
    occurrence: Option<u32>,
    preview: Option<Preview>,
    undo: Option<Correction>,
    message: Option<String>,
}

impl Panel {
    pub(super) fn start(&mut self) {
        self.active = true;
    }

    pub fn active(&self) -> bool {
        self.active
    }

    pub fn selection(&self) -> Option<Tick> {
        self.selected
    }

    pub fn pick(&mut self, tick: Tick) {
        self.selected = Some(tick);
        self.occurrence = None;
        self.preview = None;
        self.message = None;
    }

    pub(in crate::ui) fn cancel(&mut self) {
        self.active = false;
        self.selected = None;
        self.occurrence = None;
        self.preview = None;
        self.message = None;
    }

    pub(super) fn park(&mut self) {
        self.preview = None;
        self.message = None;
    }

    fn preview_alignment(
        &mut self,
        recording: &Recording,
        context: &Timing<'_>,
        position: SyncPosition,
        capture: Capture,
    ) {
        match Correction::plan(
            &context.score,
            context.timeline,
            recording,
            position,
            capture.0,
            context.duration,
        ) {
            Ok(correction) => {
                self.preview = Some(Preview {
                    correction,
                    capture,
                    generation: context.generation,
                    replace_unlocated: false,
                });
                self.message = None;
            }
            Err(error) => {
                self.preview = None;
                self.message = Some(error.to_string());
            }
        }
    }

    fn apply_preview(&mut self, recording: &mut Recording, context: &Timing<'_>) -> bool {
        let Some(preview) = &self.preview else {
            return false;
        };
        if !preview.current(context)
            || !preview
                .correction
                .apply(recording, preview.replace_unlocated)
        {
            self.message =
                Some("The recording's alignment changed. Preview the alignment again.".into());
            return false;
        }
        self.undo = self.preview.take().map(|preview| preview.correction);
        self.cancel();
        true
    }

    /// The chosen beat, once any repeat has been resolved.
    fn picked(&self, score: &SyncScore<'_>, timeline: &Timeline) -> Option<SyncPosition> {
        let tick = self.selected?;
        let pos = timeline.position(tick as f64)?;
        let occurrence = match score.occurrences(pos.measure as u32).len() {
            0 => return None,
            1 => 0,
            _ => self.occurrence?,
        };
        Some(SyncPosition {
            measure: pos.measure as u32,
            offset_ticks: (tick - timeline.starts()[pos.measure]) as u32,
            occurrence,
        })
    }

    fn select_position(
        &mut self,
        ui: &mut Ui,
        score: &SyncScore<'_>,
        timeline: &Timeline,
    ) -> Option<SyncPosition> {
        let pos = timeline.position(self.selected? as f64)?;
        let count = score.occurrences(pos.measure as u32).len();
        if count == 0 {
            ui.small(
                "This measure is skipped in the expanded playback order. Select another position.",
            );
            return None;
        }
        if count > 1 {
            let before = self.occurrence;
            if count <= 4 {
                ui.label("Playback occurrence");
                let names: Vec<_> = (1..=count).map(|pass| format!("Pass {pass}")).collect();
                let options: Vec<_> = names
                    .iter()
                    .enumerate()
                    .map(|(pass, name)| (Some(pass as u32), name.as_str()))
                    .collect();
                design::choices(ui, &mut self.occurrence, &options);
            } else {
                let mut number = self.occurrence.map_or(0, |pass| pass + 1);
                super::editor::occurrence_entry(ui, "Playback occurrence", &mut number, count);
                self.occurrence = number.checked_sub(1);
            }
            if before != self.occurrence {
                self.preview = None;
                self.message = None;
            }
        }
        self.picked(score, timeline)
    }

    fn show(&mut self, ui: &mut Ui, recording: &mut Recording, context: &Timing<'_>) -> bool {
        let time = context.capture.map(|(time, _)| time_label(time));
        let mark = |done, number| if done { Mark::Done } else { Mark::Step(number) };
        design::section(
            ui,
            mark(time.is_some(), 1),
            "Pause at a beat you recognize",
            time.as_deref().unwrap_or_default(),
            |ui| {
                if time.is_none() {
                    ui.small("Waiting for a paused video time.");
                }
            },
        );
        let place = self
            .selected
            .filter(|_| self.active)
            .and_then(|tick| context.timeline.position(tick as f64))
            .map(|pos| format!("Measure {} · Beat {}", pos.measure + 1, pos.beat + 1));
        let picked = self.active && self.picked(&context.score, context.timeline).is_some();
        let selected = design::section(
            ui,
            mark(picked, 2),
            "Select that beat on the tab",
            place.as_deref().unwrap_or_default(),
            |ui| {
                if self.active {
                    if self.selected.is_none() {
                        ui.small("Click the matching beat. The video will not move.");
                    }
                    self.select_position(ui, &context.score, context.timeline)
                } else {
                    if design::button_row(ui, &["Select on tablature"]).is_some() {
                        self.start();
                    }
                    None
                }
            },
        );
        let mut changed = design::section(ui, Mark::Step(3), "Check and apply", "", |ui| {
            self.check(ui, recording, context, selected)
        });
        if let Some(undo) = &self.undo {
            let can_undo = undo.can_undo(recording);
            let width = ui.available_width();
            if ui
                .add_enabled_ui(can_undo, |ui| {
                    design::wide_button(ui, "Undo Last Correction", width)
                })
                .inner
                .on_disabled_hover_text(
                    "The recording's alignment has been edited since this correction.",
                )
                .clicked()
                && undo.undo(recording)
            {
                self.undo = None;
                self.preview = None;
                changed = true;
            }
        }
        changed
    }

    fn check(
        &mut self,
        ui: &mut Ui,
        recording: &mut Recording,
        context: &Timing<'_>,
        selected: Option<SyncPosition>,
    ) -> bool {
        let ready = selected.zip(context.capture);
        let width = ui.available_width();
        if ui
            .add_enabled_ui(ready.is_some(), |ui| {
                design::wide_button(ui, "Preview alignment", width)
            })
            .inner
            .on_disabled_hover_text(
                "Wait for a confirmed paused video time and select a score position.",
            )
            .clicked()
            && let Some((position, capture)) = ready
        {
            self.preview_alignment(recording, context, position, capture);
        }
        let valid = self
            .preview
            .as_mut()
            .is_some_and(|preview| preview.show(ui, context));
        let mut changed = false;
        let half = design::share(ui, 2);
        ui.horizontal(|ui| {
            if ui
                .add_enabled_ui(self.active, |ui| design::wide_button(ui, "Cancel", half))
                .inner
                .clicked()
            {
                self.cancel();
            }
            if ui
                .add_enabled_ui(valid, |ui| {
                    design::action_sized(ui, "Apply correction", Action::Primary, half)
                })
                .inner
                .on_disabled_hover_text("Preview the alignment first.")
                .clicked()
            {
                changed = self.apply_preview(recording, context);
            }
        });
        if let Some(message) = &self.message {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        changed
    }
}

struct Timing<'a> {
    score: SyncScore<'a>,
    timeline: &'a Timeline,
    capture: Option<Capture>,
    duration: Option<Milliseconds>,
    generation: u64,
}

impl Preview {
    fn current(&self, context: &Timing<'_>) -> bool {
        Some(self.capture) == context.capture && self.generation == context.generation
    }

    /// Describes the change. Returns whether it can be applied as shown.
    fn show(&mut self, ui: &mut Ui, context: &Timing<'_>) -> bool {
        let valid = self.current(context);
        let correction = &self.correction;
        let mapped = correction.mapped.and_then(|point| {
            let occurrence = &context.score.order().occurrences()[point.occurrence_index];
            let end = (occurrence.written_start + occurrence.length) as f64;
            let pos = context
                .timeline
                .position(point.written_tick.min(end.next_down()))?;
            let passes = context.score.occurrences(pos.measure as u32);
            let pass = passes.partition_point(|&index| index < point.occurrence_index) + 1;
            Some(format!(
                "M{} · Beat {} · Pass {pass}",
                pos.measure + 1,
                pos.beat + 1
            ))
        });
        match mapped {
            Some(place) => design::fact(ui, "Currently mapped", &place),
            None => {
                ui.small("The current map has no score position at this video time.");
            }
        }
        if let Some(shift) = correction.shift_ms {
            design::fact(ui, "Position moves", &format!("{:+.3} s", shift / 1000.0));
        } else {
            ui.small("This selection is outside current synchronization coverage or the current map is unavailable.");
        }
        let result = correction.result();
        let settings = result.sync_settings();
        let (summary, note) = match settings.mode {
            SyncMode::Quick => match settings.quick.transform(&context.score, context.timeline) {
                Some((_, scale)) if settings.quick.drift.is_some() => (
                    format!("Quick Sync · two points · {:+.3}%", (scale - 1.0) * 100.0),
                    "The percentage is the timing scale adjustment.",
                ),
                _ => (
                    format!(
                        "Quick Sync · offset {:+.3} s",
                        settings.quick.offset_ms as f64 / 1000.0
                    ),
                    "",
                ),
            },
            SyncMode::Advanced => (
                format!("Advanced Sync · {} points", result.sync_markers.len()),
                "Covers the music between the first and last points.",
            ),
        };
        design::fact(ui, "Result", &summary);
        if !note.is_empty() {
            ui.small(note);
        }
        if let Some(previous) = correction.replaced {
            ui.small(format!(
                "Updates the point previously at {}. Other confirmed points keep their times.",
                time_label(previous)
            ));
        } else {
            ui.small("Adds one confirmed point. Existing points keep their times.");
        }
        if correction.replaces_unlocated_offset {
            ui.small("The earlier Quick Sync offset has no saved score position to keep as an additional point.");
            design::switch_row(
                ui,
                &mut self.replace_unlocated,
                "Replace the earlier Quick Sync offset",
                "Required before this correction can be applied.",
            );
        }
        if !valid {
            ui.small(
                "The video time or score timing changed. Pause and preview the alignment again.",
            );
        }
        valid && (!self.correction.replaces_unlocated_offset || self.replace_unlocated)
    }
}

impl FretForge {
    pub(in crate::ui) fn assisted_practice_controls(&mut self, ui: &mut Ui, now: Instant) {
        if !cfg!(all(windows, feature = "webview2")) {
            return;
        }
        let Some(document) = &mut self.session.document else {
            return;
        };
        let Some(recording) = document
            .project
            .recordings
            .iter_mut()
            .find(|r| Some(r.id) == self.session.video.selected)
        else {
            return;
        };
        let Some(order) = self.session.playback.sync_order() else {
            ui.add_enabled(false, Button::new("Assisted Sync"))
                .on_disabled_hover_text("Resolve the score's repeat structure before aligning it.");
            return;
        };
        let context = Timing {
            score: SyncScore::new(&document.project.song, order),
            timeline: self.session.playback.timeline(),
            capture: self.session.video.assisted_capture(recording, now),
            duration: self.session.video.live_duration(recording, now),
            generation: self.session.generation,
        };
        if self.session.video.assisted.show(ui, recording, &context) {
            document.mark_changed();
            self.session.video.synchronization = super::sync::DisplayMap::default();
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;
    use fretforge::{audio::repeats::PlaybackMap, music::Song, project::Project};

    #[test]
    fn assisted_draft_waits_for_repeat_choice_and_only_applies_the_current_preview() {
        let mut song = Song::blank();
        song.measures = vec![song.measures[0].clone(); 4];
        song.measures[0].repeat_start = true;
        song.measures[1].repeat_end = Some(2);
        let timeline = Timeline::new(&song);
        let order = PlaybackMap::expanded(&song, &timeline).unwrap();
        let capture = (Milliseconds(5000), 3);
        let mut timing = Timing {
            score: SyncScore::new(&song, &order),
            timeline: &timeline,
            capture: Some(capture),
            duration: Some(Milliseconds(18_000)),
            generation: 12,
        };
        let mut recording = Recording::youtube("Alignment study".into(), "M7lc1UVf-VE").unwrap();
        let before = recording.clone();
        let mut panel = Panel::default();
        panel.start();
        panel.pick(0);
        let ctx = egui::Context::default();
        crate::ui::design::initialize(&ctx, crate::ui::preferences::Theme::Dark, false);
        let selection = |panel: &mut Panel| {
            let mut position = None;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    position = panel.select_position(ui, &timing.score, &timeline);
                });
            });
            position
        };
        assert_eq!(selection(&mut panel), None);
        panel.occurrence = Some(1);
        let selected = selection(&mut panel).unwrap();
        assert_eq!(selected.occurrence, 1);
        panel.preview_alignment(&recording, &timing, selected, capture);
        assert!(panel.preview.is_some());
        assert_eq!(recording, before);
        panel.cancel();
        assert!(!panel.active());
        assert!(panel.selection().is_none());
        assert!(!panel.apply_preview(&mut recording, &timing));
        assert_eq!(recording, before);
        panel.start();
        panel.preview_alignment(&recording, &timing, selected, capture);
        timing.generation += 1;
        assert!(!panel.apply_preview(&mut recording, &timing));
        assert_eq!(recording, before);
        panel.preview_alignment(&recording, &timing, selected, capture);
        assert!(panel.apply_preview(&mut recording, &timing));
        assert_eq!(recording.sync_markers[0].position.occurrence, 1);
        assert!(panel.undo.as_ref().unwrap().can_undo(&recording));

        let mut project = Project::new(song);
        project.recordings.push(recording);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("assisted-dock.ffsong");
        project.save_new(&path).unwrap();
        assert_eq!(Project::load(&path).unwrap().recordings, project.recordings);
    }
}
