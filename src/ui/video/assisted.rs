//! Practice workflow for previewing a confirmed recording alignment.
use std::time::Instant;

use eframe::egui::{self, Button, Ui};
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

    pub(super) fn cancel(&mut self) {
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

    fn select_position(
        &mut self,
        ui: &mut Ui,
        score: &SyncScore<'_>,
        timeline: &Timeline,
    ) -> Option<SyncPosition> {
        let tick = self.selected?;
        let pos = timeline.position(tick as f64)?;
        let count = score.occurrences(pos.measure as u32).len();
        ui.label(format!(
            "Selected · Measure {} · Beat {}",
            pos.measure + 1,
            pos.beat + 1
        ));
        if count == 0 {
            ui.small(
                "This measure is skipped in the expanded playback order. Select another position.",
            );
            return None;
        }
        if count > 1 {
            let before = self.occurrence;
            egui::ComboBox::from_label("Playback occurrence")
                .selected_text(before.map_or_else(
                    || "Choose occurrence".into(),
                    |value| format!("{} of {count}", value + 1),
                ))
                .show_ui(ui, |ui| {
                    for index in 0..count as u32 {
                        if ui
                            .selectable_value(
                                &mut self.occurrence,
                                Some(index),
                                format!("Occurrence {}", index + 1),
                            )
                            .clicked()
                        {
                            ui.close();
                        }
                    }
                });
            if before != self.occurrence {
                self.preview = None;
                self.message = None;
            }
        }
        Some(SyncPosition {
            measure: pos.measure as u32,
            offset_ticks: (tick - timeline.starts()[pos.measure]) as u32,
            occurrence: if count == 1 { 0 } else { self.occurrence? },
        })
    }

    fn show(&mut self, ui: &mut Ui, recording: &mut Recording, context: &Timing<'_>) -> bool {
        if !self.active {
            let mut changed = false;
            ui.horizontal(|ui| {
                if ui.button("Assisted Sync").clicked() {
                    self.active = true;
                }
                if let Some(undo) = &self.undo {
                    let can_undo = undo.can_undo(recording);
                    if ui
                        .add_enabled(can_undo, Button::new("Undo Last Correction"))
                        .on_disabled_hover_text(
                            "The recording's alignment has been edited since this correction.",
                        )
                        .clicked()
                        && undo.undo(recording)
                    {
                        self.undo = None;
                        changed = true;
                    }
                }
            });
            return changed;
        }
        self.edit(ui, recording, context)
    }

    fn edit(&mut self, ui: &mut Ui, recording: &mut Recording, context: &Timing<'_>) -> bool {
        ui.group(|ui| {
            ui.strong("Assisted Sync");
            ui.small("Pause at a beat or note you recognize. Click the matching spot on the tab, then choose Align Here. The tab will select without seeking.");
            let selected = self.select_position(ui, &context.score, context.timeline);
            let mut changed = false;
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(selected.is_some() && context.capture.is_some(), Button::new("Align Here"))
                    .on_disabled_hover_text("Wait for a confirmed paused video time and select a score position.")
                    .clicked()
                    && let Some((position, capture)) = selected.zip(context.capture)
                {
                    match Correction::plan(&context.score, context.timeline, recording, position, capture.0, context.duration) {
                        Ok(correction) => {
                            self.preview = Some(Preview { correction, capture, generation: context.generation, replace_unlocated: false });
                            self.message = None;
                        }
                        Err(error) => {
                            self.preview = None;
                            self.message = Some(error.to_string());
                        }
                    }
                }
                if ui.button("Cancel").clicked() {
                    self.cancel();
                }
            });
            if let Some(preview) = &mut self.preview {
                let valid = Some(preview.capture) == context.capture && preview.generation == context.generation;
                if preview.show(ui, context, valid) {
                    if preview.correction.apply(recording, preview.replace_unlocated) {
                        self.undo = self.preview.take().map(|preview| preview.correction);
                        self.cancel();
                        changed = true;
                    } else {
                        self.message = Some("The recording's alignment changed. Choose Align Here to preview again.".into());
                    }
                }
            }
            if let Some(message) = &self.message {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            changed
        }).inner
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
    fn show(&mut self, ui: &mut Ui, context: &Timing<'_>, valid: bool) -> bool {
        let correction = &self.correction;
        ui.label(format!(
            "Confirmed video time {}",
            time_label(correction.timestamp)
        ));
        if let Some(point) = correction.mapped {
            let occurrence = &context.score.order().occurrences()[point.occurrence_index];
            let end = (occurrence.written_start + occurrence.length) as f64;
            if let Some(pos) = context
                .timeline
                .position(point.written_tick.min(end.next_down()))
            {
                let pass = context
                    .score
                    .occurrences(pos.measure as u32)
                    .partition_point(|&index| index < point.occurrence_index)
                    + 1;
                ui.label(format!(
                    "Currently mapped · Measure {} · Beat {} · Occurrence {pass}",
                    pos.measure + 1,
                    pos.beat + 1
                ));
            }
        } else {
            ui.label("The current map has no score position at this video time.");
        }
        if let Some(shift) = correction.shift_ms {
            ui.label(format!(
                "Selected position moves {:+.3} s on the video timeline",
                shift / 1000.0
            ));
        } else {
            ui.label("This selection is outside current synchronization coverage or the current map is unavailable.");
        }
        let result = correction.result();
        let settings = result.sync_settings();
        let summary = match settings.mode {
            SyncMode::Quick => match settings.quick.transform(&context.score, context.timeline) {
                Some((_, scale)) if settings.quick.drift.is_some() => format!(
                    "Quick Sync · two points · {:+.3}% timing scale adjustment",
                    (scale - 1.0) * 100.0
                ),
                _ => format!(
                    "Quick Sync · offset {:+.3} s",
                    settings.quick.offset_ms as f64 / 1000.0
                ),
            },
            SyncMode::Advanced => format!(
                "Advanced Sync · {} points · coverage between the first and last points",
                result.sync_markers.len()
            ),
        };
        ui.label(summary);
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
            ui.checkbox(
                &mut self.replace_unlocated,
                "Replace the earlier Quick Sync offset",
            );
        }
        if !valid {
            ui.small("The video time or score timing changed. Pause and choose Align Here again.");
        }
        ui.add_enabled(
            valid && (!correction.replaces_unlocated_offset || self.replace_unlocated),
            Button::new("Apply correction"),
        )
        .clicked()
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
