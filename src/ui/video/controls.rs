//! Shared controls are driven by confirmed browser observations.
use std::time::{Duration, Instant};

use super::{
    Panel,
    bridge::{Command, Status},
};
use eframe::egui::{self, Ui};
use fretforge::recording::clock::PlaybackState;

impl Panel {
    pub(in crate::ui) fn toggle_play(&mut self) {
        if self.is_hidden() || self.is_pausing() {
            return;
        }
        let now = Instant::now();
        if let Some(player) = &self.player
            && let Status::Playback(state) = player.host.view(now).status
        {
            player.host.send(play_pause(state), now);
        }
    }

    pub(in crate::ui) fn transport_ui(&mut self, ui: &mut Ui) {
        let now = Instant::now();
        let Some(player) = &self.player else {
            return;
        };
        let view = player.host.view(now);
        let Status::Playback(state) = view.status else {
            ui.label(view.status.label());
            return;
        };
        let Some(observation) = view.observation else {
            return;
        };
        let position = observation.display_time(now, view.duration, view.pending).0;
        let available =
            !self.is_hidden() && !self.is_pausing() && !view.pending && observation.fresh(now);
        let mut command = None;
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(available, |ui| {
                let toggle = play_pause(state);
                if ui
                    .button(if toggle == Command::Pause {
                        "Pause"
                    } else {
                        "Play"
                    })
                    .clicked()
                {
                    command = Some(toggle);
                }
                if ui.button("Stop").clicked() {
                    command = Some(Command::Stop);
                }
                if let Some(duration) = view.duration {
                    for (label, target) in [
                        ("−5 s", position.saturating_sub(5000)),
                        ("+5 s", (position + 5000).min(duration.0)),
                    ] {
                        if ui.button(label).clicked() {
                            command = Some(Command::Seek(target));
                        }
                    }
                }
                ui.add_enabled_ui(!view.rates.is_empty(), |ui| {
                    egui::ComboBox::from_label("Video speed")
                        .selected_text(rate_label(observation.rate_milli))
                        .show_ui(ui, |ui| {
                            for rate in &view.rates {
                                if ui
                                    .selectable_label(
                                        *rate == observation.rate_milli,
                                        rate_label(*rate),
                                    )
                                    .clicked()
                                {
                                    ui.close();
                                    command = Some(Command::Rate(*rate));
                                }
                            }
                        })
                        .response
                        .widget_info(|| {
                            let mut info = egui::WidgetInfo::labeled(
                                egui::WidgetType::ComboBox,
                                available,
                                "Video speed",
                            );
                            info.current_text_value = Some(rate_label(observation.rate_milli));
                            info
                        });
                });
                let mut volume = self.volume_edit.unwrap_or(view.volume);
                let label = ui.label("Video volume");
                let response = ui
                    .add(egui::Slider::new(&mut volume, 0..=100).suffix("%"))
                    .labelled_by(label.id);
                if response.dragged() {
                    self.volume_edit = Some(volume);
                } else if response.drag_stopped() || response.changed() {
                    self.volume_edit = None;
                    command = Some(Command::Volume(volume));
                }
                if ui
                    .button(if view.muted {
                        "Unmute video"
                    } else {
                        "Mute video"
                    })
                    .clicked()
                {
                    command = Some(Command::Mute(!view.muted));
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(view.status.label());
            let duration_label = view
                .duration
                .map_or("—".into(), |duration| time_label(duration.0));
            ui.label(format!(
                "Recording {} / {duration_label}",
                time_label(position)
            ));
            if view.pending {
                ui.spinner();
                ui.small("Waiting for YouTube");
            } else if !observation.fresh(now) {
                ui.small("Recording timing unavailable");
            }
            if let Some(duration) = view.duration {
                let mut target = self.scrub.unwrap_or(position).min(duration.0);
                let label = ui.label("Recording progress");
                let response = ui
                    .add_enabled(
                        available,
                        egui::Slider::new(&mut target, 0..=duration.0).show_value(false),
                    )
                    .labelled_by(label.id)
                    .on_hover_text("Seek within this recording");
                if response.dragged() {
                    self.scrub = Some(target);
                } else if response.drag_stopped() || response.changed() {
                    self.scrub = None;
                    command = Some(Command::Seek(target));
                }
            }
        });
        if let Some(warning) = view.warning {
            ui.small(warning);
        }
        if let Some(command) = command {
            player.host.send(command, now);
        }
        ui.ctx()
            .request_repaint_after(if state == PlaybackState::Playing && available {
                Duration::from_millis(100)
            } else {
                Duration::from_millis(250)
            });
    }
}

fn play_pause(state: PlaybackState) -> Command {
    if matches!(state, PlaybackState::Playing | PlaybackState::Buffering) {
        Command::Pause
    } else {
        Command::Play
    }
}

fn rate_label(rate: u16) -> String {
    format!("{}×", f64::from(rate) / 1000.0)
}

fn time_label(milliseconds: u64) -> String {
    let seconds = milliseconds / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
