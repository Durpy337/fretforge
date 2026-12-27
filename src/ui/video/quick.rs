//! Shared Quick Sync controls for the recording editor and the Practice dock.
use std::time::Instant;

use eframe::egui::{DragValue, Ui};
use fretforge::{
    recording::{
        Milliseconds,
        quick::{MAX_OFFSET_MS, OffsetSource, QuickSync},
    },
    transport::Timeline,
};

use super::Panel;
use crate::ui::design::{self, Action, Mark};
use fretforge::recording::{Recording, sync::SyncScore};

pub(super) fn alignment_label(source: OffsetSource) -> &'static str {
    match source {
        OffsetSource::Assumed => "Assumed alignment",
        OffsetSource::Manual => "User-set offset",
        OffsetSource::Aligned => "Manually aligned",
    }
}

fn set_offset(sync: &mut QuickSync, offset_ms: i64, source: OffsetSource) {
    sync.offset_ms = offset_ms.clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS);
    sync.source = source;
}

/// The offset, its nudges and its reset. These edit the saved value directly.
fn fine_tune(ui: &mut Ui, sync: &mut QuickSync) {
    let mut offset = sync.offset_ms;
    let limit = (offset.unsigned_abs().div_ceil(1000) * 1000) as i64;
    let limit = limit.clamp(1_000, MAX_OFFSET_MS);
    let label = if sync.drift.is_some() {
        "First point offset"
    } else {
        "Offset"
    };
    let hint = "Positive places the score later in the video. Negative means the recording starts after the song has begun.";
    let entry = design::field_row(ui, label, |ui| {
        ui.add(
            DragValue::new(&mut offset)
                .range(-MAX_OFFSET_MS..=MAX_OFFSET_MS)
                .custom_formatter(|number, _| format!("{number:+.0}"))
                .speed(1)
                .suffix(" ms"),
        )
    })
    .on_hover_text(hint);
    let width = ui.available_width();
    let slider =
        design::slider::rail(ui, &mut offset, -limit..=limit, width, "Offset").on_hover_text(hint);
    if slider.changed() || entry.changed() {
        set_offset(sync, offset, OffsetSource::Manual);
    }
    if let Some(step) = design::button_row(ui, &["−100 ms", "−10 ms", "+10 ms", "+100 ms"]) {
        let delta = [-100, -10, 10, 100][step];
        set_offset(sync, sync.offset_ms + delta, OffsetSource::Manual);
    }
    ui.small("+ later in video  ·  − earlier in video");
    if design::button_row(ui, &["Reset offset"]).is_some() {
        set_offset(sync, 0, OffsetSource::Assumed);
    }
}

impl Panel {
    pub(super) fn quick_controls(
        &mut self,
        ui: &mut Ui,
        score: &SyncScore<'_>,
        timeline: &Timeline,
        recording: &Recording,
        quick: &mut QuickSync,
        now: Instant,
    ) {
        let capture = self.confirmed_time(recording, now);
        let aligned = if quick.source == OffsetSource::Aligned {
            Mark::Done
        } else {
            Mark::Step(1)
        };
        design::section(
            ui,
            aligned,
            "Line up the start",
            alignment_label(quick.source),
            |ui| self.start_controls(ui, score, timeline, quick, capture),
        );
        design::section(ui, Mark::Step(2), "Fine-tune", "", |ui| {
            fine_tune(ui, quick);
        });
        design::section(
            ui,
            Mark::Step(3),
            "Fix drift",
            drift_status(quick, score, timeline),
            |ui| self.drift_controls(ui, score, timeline, quick, capture),
        );
    }

    fn start_controls(
        &mut self,
        ui: &mut Ui,
        score: &SyncScore<'_>,
        timeline: &Timeline,
        quick: &mut QuickSync,
        capture: Option<Milliseconds>,
    ) {
        ui.small("Pause the video where the song begins.");
        let ready = capture.is_some() && quick.drift.is_none();
        let width = ui.available_width();
        let start = ui
            .add_enabled_ui(ready, |ui| {
                design::action_sized(ui, "Align song start", Action::Primary, width)
            })
            .inner
            .on_hover_text("Set the song start to the confirmed video time.")
            .on_disabled_hover_text("Wait for a confirmed video time. With drift correction configured, adjust or reset it below.");
        if start.clicked()
            && let Some(time) = capture
        {
            set_offset(quick, time.0 as i64, OffsetSource::Aligned);
        }
        ui.collapsing("Align a score position instead", |ui| {
            self.editor.position_fields(ui, score);
            let position = self
                .editor
                .selected_position(score)
                .and_then(|position| score.resolve(position).ok());
            let ready = position.is_some() && ready;
            let width = ui.available_width();
            let align = ui
                .add_enabled_ui(ready, |ui| {
                    design::wide_button(ui, "Align selected score position", width)
                })
                .inner
                .on_disabled_hover_text(
                    "Choose the score position and wait for confirmed video time.",
                );
            if align.clicked()
                && let (Some(position), Some(recorded)) = (position, capture)
            {
                let authored_ms = score.order().at_written_tick(
                    timeline,
                    position.occurrence_index,
                    position.written_tick,
                ) * 1000.0;
                set_offset(
                    quick,
                    (recorded.0 as f64 - authored_ms).round() as i64,
                    OffsetSource::Aligned,
                );
            }
        });
    }

    fn drift_controls(
        &mut self,
        ui: &mut Ui,
        score: &SyncScore<'_>,
        timeline: &Timeline,
        quick: &mut QuickSync,
        capture: Option<Milliseconds>,
    ) {
        ui.small("Pause the video and capture two points far apart in the song.");
        ui.push_id("quick_drift_position", |ui| {
            self.editor.position_fields(ui, score)
        });
        let selected = self
            .editor
            .selected_position(score)
            .filter(|&position| score.resolve(position).is_ok());
        let capture = selected.zip(capture);
        let half = design::share(ui, 2);
        let button = |ui: &mut Ui, enabled: bool, label: &str, width: f32| {
            ui.add_enabled_ui(enabled, |ui| design::wide_button(ui, label, width))
                .inner
                .clicked()
        };
        let second_ready = self.editor.first_alignment.is_some() && capture.is_some();
        ui.horizontal(|ui| {
            if button(ui, capture.is_some(), "Set first point", half) {
                self.editor.first_alignment = capture;
                self.editor.alignment_error = None;
            }
            if button(ui, second_ready, "Set second point", half)
                && let (Some(first), Some(second)) = (self.editor.first_alignment, capture)
            {
                match QuickSync::from_alignment_points(score, timeline, first, second) {
                    Some(corrected) => {
                        *quick = corrected;
                        self.editor.first_alignment = None;
                        self.editor.alignment_error = None;
                    }
                    None => self.editor.alignment_error = Some(
                        "Choose a later expanded score position and a later confirmed video time.",
                    ),
                }
            }
        });
        let resettable = quick.drift.is_some() || self.editor.first_alignment.is_some();
        let width = ui.available_width();
        if button(ui, resettable, "Reset drift correction", width) {
            if let Some((origin, _)) = quick.transform(score, timeline) {
                let source = quick.source;
                set_offset(quick, origin.round() as i64, source);
            }
            quick.drift = None;
            self.editor.first_alignment = None;
            self.editor.alignment_error = None;
        }
        if let Some((position, time)) = self.editor.first_alignment {
            ui.small(point_label(
                "First capture",
                score,
                position,
                "Confirmed video",
                time.0 as i64,
            ));
        }
        if let Some(drift) = quick.drift {
            if let Some((origin, scale)) = quick.transform(score, timeline) {
                for (name, point) in [("First point", drift.first), ("Second point", drift.second)]
                {
                    if let Ok(position) = score.resolve(point) {
                        let authored = score
                            .order()
                            .seconds_at_expanded(timeline, position.expanded_tick);
                        let time = (origin + scale * authored * 1000.0).round() as i64;
                        ui.small(point_label(name, score, point, "Mapped video", time));
                    }
                }
                ui.small(format!(
                    "Gradual drift correction {:+.3}%",
                    (scale - 1.0) * 100.0
                ))
                .on_hover_text(
                    "Moving the offset also moves the mapped video times of both points.",
                );
            } else {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "Score timing changed. Recapture both points or reset the correction.",
                );
            }
        }
        if let Some(error) = self.editor.alignment_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
    }
}

fn drift_status(quick: &QuickSync, score: &SyncScore<'_>, timeline: &Timeline) -> &'static str {
    if quick.drift.is_none() {
        "Optional"
    } else if quick.transform(score, timeline).is_some() {
        "Active"
    } else {
        "Needs review"
    }
}

fn point_label(
    name: &str,
    score: &SyncScore<'_>,
    position: fretforge::recording::sync::SyncPosition,
    cue: &str,
    time: i64,
) -> String {
    let spot = if score.terminal_position() == Some(position) {
        "End of expanded score".to_owned()
    } else if let Some(measure) = score.song.measures.get(position.measure as usize) {
        let beat = position.offset_ticks / measure.meter.beat_ticks().unwrap_or(1) + 1;
        format!(
            "M{} beat {beat} · Pass {}",
            position.measure + 1,
            position.occurrence + 1
        )
    } else {
        "Score position unavailable".to_owned()
    };
    let sign = if time < 0 { "−" } else { "" };
    format!(
        "{name} · {spot} · {cue} {sign}{}",
        super::editor::time_label(Milliseconds(time.unsigned_abs()))
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;
    use fretforge::{audio::repeats::PlaybackMap, music::Song, recording::sync::SyncPosition};

    #[test]
    fn drawing_the_slider_keeps_precise_or_large_numeric_offsets() {
        for offset_ms in [-875, 25_371] {
            let initial = QuickSync {
                offset_ms,
                source: OffsetSource::Manual,
                ..QuickSync::default()
            };
            let mut sync = initial;
            let context = egui::Context::default();
            crate::ui::design::initialize(&context, crate::ui::preferences::Theme::Dark, false);
            for _ in 0..2 {
                let _ = context.run(egui::RawInput::default(), |context| {
                    egui::CentralPanel::default().show(context, |ui| fine_tune(ui, &mut sync));
                });
                assert_eq!(sync, initial);
            }
        }
    }

    #[test]
    fn drift_status_uses_the_existing_fit_and_validation() {
        let mut song = Song::blank();
        song.measures.push(song.measures[0].clone());
        let timeline = Timeline::new(&song);
        let order = PlaybackMap::expanded(&song, &timeline).unwrap();
        let score = SyncScore::new(&song, &order);
        let mut quick = QuickSync::default();
        assert!(drift_status(&quick, &score, &timeline).ends_with("Optional"));
        let first = (SyncPosition::default(), Milliseconds(500));
        let second = (
            SyncPosition {
                measure: 1,
                ..SyncPosition::default()
            },
            Milliseconds(2750),
        );
        assert!(QuickSync::from_alignment_points(&score, &timeline, second, first).is_none());
        quick = QuickSync::from_alignment_points(&score, &timeline, first, second).unwrap();
        assert!(drift_status(&quick, &score, &timeline).ends_with("Active"));
        quick.drift.as_mut().unwrap().score_timing ^= 1;
        assert!(drift_status(&quick, &score, &timeline).ends_with("Needs review"));
    }
}
