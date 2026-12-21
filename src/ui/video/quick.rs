//! Shared Quick Sync controls for the recording editor and the Practice menu.
use std::time::Instant;

use eframe::egui::{self, Button, DragValue, Slider, Ui};
use fretforge::{
    recording::{
        Milliseconds,
        quick::{MAX_OFFSET_MS, OffsetSource, QuickSync, SyncMode},
    },
    transport::Timeline,
};

use super::{super::FretForge, Panel};
use fretforge::recording::{Recording, sync::SyncScore};

pub(super) fn alignment_label(source: OffsetSource) -> &'static str {
    match source {
        OffsetSource::Assumed => "Assumed alignment",
        OffsetSource::Manual => "User-set offset",
        OffsetSource::Aligned => "Manually aligned",
    }
}

fn set_offset(sync: &mut QuickSync, offset_ms: i64, source: OffsetSource) {
    *sync = QuickSync {
        offset_ms: offset_ms.clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS),
        source,
    };
}

fn controls(ui: &mut Ui, sync: &mut QuickSync, capture: Option<Milliseconds>) {
    ui.small(alignment_label(sync.source));
    ui.horizontal_wrapped(|ui| {
        let mut seconds = sync.offset_ms as f64 / 1000.0;
        let limit = (seconds.abs() / 10.0).ceil().max(1.0) * 10.0;
        let label = ui.label("Recording offset");
        if ui
            .add(Slider::new(&mut seconds, -limit..=limit).show_value(false))
            .labelled_by(label.id)
            .on_hover_text("Positive offsets place the score later in the video.")
            .changed()
        {
            set_offset(
                sync,
                (seconds * 1000.0).round() as i64,
                OffsetSource::Manual,
            );
        }
        let label = ui.label("Offset (seconds)");
        let limit = MAX_OFFSET_MS as f64 / 1000.0;
        if ui
            .add(
                DragValue::new(&mut seconds)
                    .range(-limit..=limit)
                    .fixed_decimals(3)
                    .speed(0.01),
            )
            .labelled_by(label.id)
            .on_hover_text("Click to enter an exact offset in seconds.")
            .changed()
        {
            set_offset(
                sync,
                (seconds * 1000.0).round() as i64,
                OffsetSource::Manual,
            );
        }
    });
    ui.horizontal_wrapped(|ui| {
        for (label, delta) in [
            ("−0.1 s", -100),
            ("−0.01 s", -10),
            ("+0.01 s", 10),
            ("+0.1 s", 100),
        ] {
            if ui.button(label).clicked() {
                set_offset(sync, sync.offset_ms + delta, OffsetSource::Manual);
            }
        }
        if ui.button("Reset to zero").clicked() {
            *sync = QuickSync::default();
        }
        if ui
            .add_enabled(capture.is_some(), Button::new("Set song start here"))
            .on_disabled_hover_text("Load the recording and wait for a confirmed video time.")
            .clicked()
            && let Some(time) = capture
        {
            set_offset(sync, time.0 as i64, OffsetSource::Aligned);
        }
    });
}

impl Panel {
    pub(super) fn synchronization_editor(
        &mut self,
        ui: &mut Ui,
        score: &SyncScore<'_>,
        timeline: &Timeline,
        recording: &mut Recording,
        now: Instant,
    ) -> super::editor::Action {
        let old = recording.sync_settings();
        let mut settings = old;
        egui::ComboBox::from_label("Synchronization mode")
            .selected_text(match settings.mode {
                SyncMode::Quick => "Quick Sync",
                SyncMode::Advanced => "Advanced Sync",
            })
            .show_ui(ui, |ui| {
                for (mode, label) in [
                    (SyncMode::Quick, "Quick Sync"),
                    (SyncMode::Advanced, "Advanced Sync"),
                ] {
                    if ui
                        .selectable_value(&mut settings.mode, mode, label)
                        .clicked()
                    {
                        ui.close();
                    }
                }
            });
        let mut action = if settings.mode == SyncMode::Advanced {
            self.edit_markers(ui, score, recording, now)
        } else {
            let capture = self.confirmed_time(recording, now);
            controls(ui, &mut settings.quick, capture);
            ui.collapsing("Align a score position", |ui| {
                self.editor.position_fields(ui, score);
                let position = self
                    .editor
                    .selected_position(score)
                    .and_then(|position| score.resolve(position).ok());
                if ui
                    .add_enabled(
                        position.is_some() && capture.is_some(),
                        Button::new("Align selected score position"),
                    )
                    .on_disabled_hover_text(
                        "Choose the score position and wait for confirmed video time.",
                    )
                    .clicked()
                    && let (Some(position), Some(recorded)) = (position, capture)
                {
                    let authored_ms = score.order().at_written_tick(
                        timeline,
                        position.occurrence_index,
                        position.written_tick,
                    ) * 1000.0;
                    set_offset(
                        &mut settings.quick,
                        (recorded.0 as f64 - authored_ms).round() as i64,
                        OffsetSource::Aligned,
                    );
                }
            });
            super::editor::Action::default()
        };
        if settings != old {
            recording.synchronization = Some(settings);
            action.changed = true;
        }
        action
    }

    pub(super) fn quick_menu(
        &mut self,
        ui: &mut Ui,
        recording: &mut Recording,
        now: Instant,
    ) -> bool {
        let mut settings = recording.sync_settings();
        if settings.mode != SyncMode::Quick {
            return false;
        }
        let previous = settings.quick;
        let capture = self.confirmed_time(recording, now);
        ui.menu_button("Quick Sync", |ui| {
            controls(ui, &mut settings.quick, capture)
        });
        if settings.quick != previous {
            recording.synchronization = Some(settings);
            ui.ctx().request_repaint();
            true
        } else {
            false
        }
    }
}

impl FretForge {
    pub(in crate::ui) fn quick_practice_controls(&mut self, ui: &mut Ui, now: Instant) {
        let Some(document) = &mut self.session.document else {
            return;
        };
        if let Some(recording) = document
            .project
            .recordings
            .iter_mut()
            .find(|recording| Some(recording.id) == self.video.selected)
        {
            document.dirty |= self.video.quick_menu(ui, recording, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawing_the_slider_keeps_precise_or_large_numeric_offsets() {
        for offset_ms in [-875, 25_371] {
            let initial = QuickSync {
                offset_ms,
                source: OffsetSource::Manual,
            };
            let mut sync = initial;
            let context = egui::Context::default();
            for _ in 0..2 {
                let _ = context.run(egui::RawInput::default(), |context| {
                    egui::CentralPanel::default().show(context, |ui| controls(ui, &mut sync, None));
                });
                assert_eq!(sync, initial);
            }
        }
    }
}
