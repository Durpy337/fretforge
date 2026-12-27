//! Source-specific choices on the shared bottom command surface.
use super::*;
use crate::ui::{Workspace, tab::practice_controls::toggle_count};

struct TransportPopup<'a> {
    popup: egui::Popup<'a>,
    max_height: Option<f32>,
}

impl TransportPopup<'_> {
    fn show(self, add: impl FnOnce(&mut Ui)) {
        self.popup.show(|ui| {
            if let Some(height) = self.max_height {
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .auto_shrink([false, true])
                    .show(ui, add);
            } else {
                add(ui);
            }
        });
    }
}

impl FretForge {
    pub(super) fn transport_source(
        &mut self,
        ui: &mut Ui,
        reference: bool,
        player: Option<PlayerAction>,
    ) {
        let source = self.session.source;
        let (caption, icon) = if reference {
            ("Reference", Icon::Sync)
        } else {
            match source {
                PlaybackSource::Synthesized => ("Synth", Icon::Sync),
                PlaybackSource::Silent => ("Silent", Icon::Mute),
                PlaybackSource::YouTube => ("YouTube", Icon::Video),
            }
        };
        let response = chip(ui, "Playback source", caption, Some(icon), SOURCE);
        tooltips::show(&response, format!("Playback source: {caption}"));
        let associated = self.project().is_some_and(|doc| {
            doc.recordings
                .iter()
                .any(|r| crate::ui::video::video_id(r).is_some())
        });
        self.transport_popup(&response, 234.0, 255.0).show(|ui| {
            for (item, label, detail) in [
                (
                    PlaybackSource::Synthesized,
                    "Synth",
                    "Play the score using the selected instruments.",
                ),
                (
                    PlaybackSource::YouTube,
                    "YouTube",
                    "Follow the associated recording.",
                ),
                (
                    PlaybackSource::Silent,
                    "Silent",
                    "Follow the score without synthesized audio.",
                ),
            ] {
                let enabled = item != PlaybackSource::YouTube || associated;
                if ui
                    .add_enabled(
                        enabled,
                        egui::Button::selectable(item == source && !reference, label),
                    )
                    .on_hover_text(detail)
                    .clicked()
                {
                    if item != source {
                        if item == PlaybackSource::YouTube {
                            self.request_selected_video();
                        } else {
                            self.switch_playback(item);
                        }
                    } else if let Some(action) = player {
                        self.player_action(action);
                    }
                    ui.close();
                }
            }
            if let Some(action) = player
                && ui.button(action.label()).clicked()
            {
                self.player_action(action);
                ui.close();
            }
            if !associated {
                ui.small("Add a recording to use YouTube playback.");
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn transport_position(
        &mut self,
        ui: &mut Ui,
        position: Option<Position>,
        width: f32,
        wide: bool,
        speed: Option<f64>,
        player: Option<PlayerAction>,
        video: Option<&RecordingView>,
        now: Instant,
    ) {
        let local = self.session.source != PlaybackSource::YouTube;
        if let Some(action) = player {
            let response = chip(ui, action.label(), action.label(), None, width);
            tooltips::show(&response, action.label());
            if response.clicked() {
                self.player_action(action);
            }
            return;
        }
        let transport = &self.session.playback;
        let training = if local && transport.training {
            let [_, completed, remaining, _] = transport.training_progress;
            Some((
                format!(
                    "{completed}/{} → {}%",
                    completed + remaining,
                    transport.training_target
                ),
                crate::ui::tab::practice_controls::local_training_label(transport),
            ))
        } else if local {
            None
        } else {
            self.session.video.practice.training_feedback(now)
        };
        let countdown = if local {
            transport.countdown
        } else {
            video.and_then(|v| v.countdown)
        };
        let detail = if let Some(pulses) = countdown {
            Some(if pulses == 0 {
                "Loop rest".into()
            } else {
                format!("Count-in · {pulses}")
            })
        } else if let Some((label, _)) = &training {
            Some(label.clone())
        } else {
            video.and_then(|view| view.indicator.map(str::to_owned))
        };
        let label = detail.unwrap_or_else(|| {
            position.map_or_else(
                || {
                    if video.is_some_and(|v| v.available) {
                        "Unmapped".into()
                    } else {
                        "—".into()
                    }
                },
                |p| {
                    let location = format!("M{} · B{}", p.measure + 1, p.beat + 1);
                    if wide && local {
                        format!(
                            "{location}     {:.0} BPM",
                            f64::from(p.milli_bpm) / 1000.0 * speed.unwrap_or(1.0)
                        )
                    } else {
                        location
                    }
                },
            )
        });
        let name = if countdown.is_some() {
            label.clone()
        } else if let Some((_, details)) = &training {
            details.clone()
        } else if let Some(p) = position {
            let location = format!("Measure {} · Beat {}", p.measure + 1, p.beat + 1);
            if let Some(indicator) = video.and_then(|view| view.indicator) {
                format!("{indicator} · {location}")
            } else {
                location
            }
        } else {
            label.clone()
        };
        let response = ui
            .add_enabled_ui(position.is_some() || training.is_some(), |ui| {
                chip(ui, &name, &label, None, width)
            })
            .inner;
        if let Some(p) = position {
            let authored = f64::from(p.milli_bpm) / 1000.0;
            let help = if local {
                let (occ, _) = self.session.playback.occurrence(now);
                format!(
                    "{name} · Tick {:.0} · Playback occurrence {}\n{authored:.1} authored BPM · {:.1} effective BPM\nOpen to go to a written measure.",
                    p.tick,
                    occ + 1,
                    authored * speed.unwrap_or(1.0)
                )
            } else {
                format!(
                    "{name} · Tick {:.0}\nMapped from recording time. Authored tempo {authored:.1} BPM.",
                    p.tick
                )
            };
            tooltips::show(&response, help);
            self.transport_popup(&response, 174.0, 145.0).show(|ui| {
                if local {
                    let mut measure = p.measure + 1;
                    let count = self
                        .session
                        .playback
                        .timeline()
                        .starts()
                        .len()
                        .saturating_sub(1);
                    let label = ui.label("Go to written measure");
                    if ui
                        .add(egui::DragValue::new(&mut measure).range(1..=count))
                        .labelled_by(label.id)
                        .changed()
                        && let Some(&tick) =
                            self.session.playback.timeline().starts().get(measure - 1)
                    {
                        self.session.playback.seek(tick, now);
                        self.reveal_transport_seek();
                    }
                } else {
                    ui.label(&name);
                    ui.small(format!("{authored:.1} authored BPM"));
                }
                if ui
                    .button("Tempo editor…")
                    .on_hover_text("Edit authored tempo. Playback speed is controlled separately.")
                    .clicked()
                {
                    self.session.video.exit_recording_focus(ui.ctx());
                    self.open_tempo_editor();
                    ui.close();
                }
            });
        } else {
            tooltips::show(
                &response,
                training.as_ref().map_or_else(
                    || video.map_or("Playback location is unavailable.", |v| v.status),
                    |(_, details)| details.as_str(),
                ),
            );
        }
    }

    pub(super) fn transport_rate(
        &mut self,
        ui: &mut Ui,
        reference: bool,
        speed: Option<f64>,
        video: Option<&RecordingView>,
        now: Instant,
    ) {
        let local = self.session.source != PlaybackSource::YouTube;
        let available =
            local || !reference && video.is_some_and(|v| v.available && !v.rates.is_empty());
        let label = speed.map_or("—".into(), rate_label);
        let response = ui
            .add_enabled_ui(available, |ui| {
                chip(ui, "Playback speed", &label, None, RATE)
            })
            .inner;
        tooltips::show(
            &response,
            if available {
                format!("Playback speed: {label}")
            } else {
                "Playback speed is fixed or unavailable.".into()
            },
        );
        self.transport_popup(&response, 149.0, 360.0).show(|ui| {
            ui.strong("Playback speed");
            if local {
                let current = self.session.playback.speed();
                for rate in [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0] {
                    if ui
                        .selectable_label(current == rate, rate_label(rate))
                        .clicked()
                    {
                        self.session.playback.set_speed(rate, now);
                        ui.close();
                    }
                }
                let mut percent = current * 100.0;
                let label = ui.label("Precise speed");
                if ui
                    .add(
                        egui::DragValue::new(&mut percent)
                            .range(25.0..=200.0)
                            .suffix("%"),
                    )
                    .labelled_by(label.id)
                    .changed()
                {
                    self.session.playback.set_speed(percent / 100.0, now);
                }
            } else if let Some(video) = video {
                for rate in &video.rates {
                    let r = f64::from(*rate) / 1000.0;
                    if ui
                        .selectable_label(video.rate == Some(r), rate_label(r))
                        .clicked()
                    {
                        #[cfg(all(windows, feature = "webview2"))]
                        self.session
                            .video
                            .transport_command(RecordingAction::Rate(*rate), now);
                        ui.close();
                    }
                }
            }
        });
    }

    pub(super) fn transport_volume(
        &mut self,
        ui: &mut Ui,
        reference: bool,
        video: Option<&RecordingView>,
        inline: bool,
        now: Instant,
    ) {
        let synth = self.session.source == PlaybackSource::Synthesized;
        let available = reference || synth || video.is_some_and(|v| v.available);
        let (value, muted) = if reference {
            (
                self.preferences.reference.volume,
                self.preferences.reference.muted,
            )
        } else if synth {
            let v = self.preferences.audio.master;
            (v, v == 0)
        } else {
            video.map_or((0, false), |v| (v.volume, v.muted))
        };
        let caption = if available {
            format!("Volume {value}%{}", if muted { " · muted" } else { "" })
        } else {
            "Volume is unavailable in this playback mode.".into()
        };
        let response = ui
            .add_enabled_ui(available, |ui| {
                icon_button(
                    ui,
                    if muted { Icon::Mute } else { Icon::Volume },
                    if inline {
                        if muted { "Unmute" } else { "Mute" }
                    } else {
                        "Volume"
                    },
                    &caption,
                )
            })
            .inner;
        if inline {
            if response.clicked() {
                self.mute_transport(!muted, reference, now);
            }
            self.volume_slider(ui, value, 76.0, reference, video.is_some(), now);
        } else {
            self.transport_popup(&response, 179.0, 130.0).show(|ui| {
                ui.strong(&caption);
                if ui.button(if muted { "Unmute" } else { "Mute" }).clicked() {
                    self.mute_transport(!muted, reference, now);
                }
                self.volume_slider(ui, value, 135.0, reference, video.is_some(), now);
            });
        }
    }

    fn volume_slider(
        &mut self,
        ui: &mut Ui,
        original: u8,
        width: f32,
        reference: bool,
        video: bool,
        now: Instant,
    ) {
        let stream = &mut self.session;
        let mut value = video
            .then_some(stream.video.volume_edit)
            .flatten()
            .unwrap_or(original);
        ui.scope(|ui| {
            ui.spacing_mut().slider_width = width;
            let response = ui.add(egui::Slider::new(&mut value, 0..=100).show_value(false));
            response
                .widget_info(|| egui::WidgetInfo::slider(true, f64::from(value), "Volume level"));
            tooltips::show(&response, format!("Volume {value}%"));
            if video && response.dragged() {
                stream.video.volume_edit = Some(value);
            } else if response.changed() || video && response.drag_stopped() {
                if reference {
                    self.preferences.reference.volume = value;
                } else if video {
                    stream.video.volume_edit = None;
                    #[cfg(all(windows, feature = "webview2"))]
                    stream
                        .video
                        .transport_command(RecordingAction::Volume(value), now);
                } else {
                    self.preferences.audio.master = value;
                    stream.playback.set_master(value);
                }
            }
        });
        #[cfg(not(all(windows, feature = "webview2")))]
        let _ = now;
    }

    fn mute_transport(&mut self, muted: bool, reference: bool, now: Instant) {
        if reference {
            self.preferences.reference.muted = muted;
        } else if self.session.source == PlaybackSource::Synthesized {
            let master = &mut self.preferences.audio.master;
            if muted && *master != 0 {
                self.preferences.last_master_volume = Some(*master);
                *master = 0;
            } else if !muted && *master == 0 {
                *master = self
                    .preferences
                    .last_master_volume
                    .unwrap_or(65)
                    .clamp(1, 100);
            }
            self.session.playback.set_master(*master);
        } else {
            #[cfg(all(windows, feature = "webview2"))]
            self.session
                .video
                .transport_command(RecordingAction::Mute(muted), now);
        }
        #[cfg(not(all(windows, feature = "webview2")))]
        let _ = now;
    }

    pub(super) fn transport_more(
        &mut self,
        ui: &mut Ui,
        player: Option<PlayerAction>,
        video: Option<&RecordingView>,
        seek_from: Option<f64>,
        now: Instant,
    ) {
        let local = self.session.source != PlaybackSource::YouTube;
        let reference = self.reference.active();
        let audio_message = self.session.playback.status();
        let warning = video.and_then(|v| v.warning);
        let error = self.session.video.transport_error();
        let status = [
            &*self.notice,
            error.unwrap_or_default(),
            warning.unwrap_or_default(),
            audio_message,
        ]
        .into_iter()
        .find(|s| !s.is_empty());
        let tooltip =
            status.unwrap_or_else(|| video.map_or("Playback options and status", |v| v.status));
        let response = icon_button(
            ui,
            if status.is_some() {
                Icon::Warning
            } else {
                Icon::More
            },
            "Playback options and status",
            tooltip,
        );
        self.transport_popup(&response, 278.0, 390.0).show(|ui| {
            egui::ScrollArea::vertical()
                .max_height(330.0)
                .show(ui, |ui| {
                    if !self.notice.is_empty() {
                        ui.label(&self.notice);
                    }
                    if !self.session.playback.status().is_empty() {
                        ui.label(self.session.playback.status());
                    }
                    self.session.video.status_ui(ui);
                    if let Some(video) = video {
                        ui.label(video.status);
                        if let Some(warning) = video.warning {
                            ui.label(warning);
                        }
                        let practice = &mut self.session.video.practice;
                        if !reference
                            && practice.failure().is_some()
                            && ui
                                .add_enabled(
                                    practice.can_retry(),
                                    egui::Button::new("Retry loop from A"),
                                )
                                .clicked()
                        {
                            practice.retry();
                            ui.close();
                        }
                    } else if reference {
                        ui.label(self.reference.status_label(now));
                    }
                    if let Some(action) = player
                        && ui.button(action.label()).clicked()
                    {
                        self.player_action(action);
                        ui.close();
                    }
                    ui.horizontal(|ui| {
                        for (label, delta) in [("−5 s", -5.0), ("+5 s", 5.0)] {
                            if ui
                                .add_enabled(seek_from.is_some(), egui::Button::new(label))
                                .clicked()
                                && let Some(elapsed) = seek_from
                            {
                                let factor = if local {
                                    self.session.playback.speed()
                                } else {
                                    1.0
                                };
                                self.transport_seek(
                                    (elapsed + delta * factor)
                                        .max(0.0)
                                        .min(video.map_or(f64::INFINITY, |v| v.duration)),
                                    now,
                                );
                                ui.close();
                            }
                        }
                    });
                    if local {
                        let playback = &mut self.session.playback;
                        if ui.selectable_label(playback.enabled, "A–B loop").clicked() {
                            playback.toggle_loop(now);
                        }
                        ui.add_enabled_ui(playback.synthesized(), |ui| {
                            if ui
                                .checkbox(&mut playback.options.metronome, "Metronome")
                                .changed()
                            {
                                playback.apply_options();
                            }
                            if ui
                                .selectable_label(playback.options.count_length() != 0, "Count-in")
                                .clicked()
                            {
                                toggle_count(playback);
                            }
                        });
                    } else if !reference
                        && ui
                            .selectable_label(self.session.video.practice.active(), "A–B loop")
                            .clicked()
                    {
                        self.session.video.practice.toggle();
                    }
                    if ui.button("Practice tools").clicked() {
                        self.preferences.workspace = Workspace::Practice;
                        ui.close();
                    }
                    ui.separator();
                    if let Some(doc) = &self.session.document {
                        ui.add(egui::Label::new(&doc.project.song.title).truncate())
                            .on_hover_text(&doc.project.song.title);
                        ui.small(if doc.dirty() {
                            "Unsaved changes"
                        } else if doc.path.is_none() {
                            "Built-in demo"
                        } else {
                            "Saved"
                        });
                    }
                    if self.session.last_import_report.is_some()
                        && ui.button("Import report").clicked()
                    {
                        self.session.show_import_report = true;
                        ui.close();
                    }
                    ui.small(concat!("FretForge v", env!("CARGO_PKG_VERSION")));
                });
        });
    }

    fn transport_popup<'a>(
        &self,
        response: &'a Response,
        width: f32,
        height: f32,
    ) -> TransportPopup<'a> {
        let ctx = &response.ctx;
        let screen = ctx.content_rect();
        let x = response
            .rect
            .right()
            .min(screen.right() - 6.0)
            .max(screen.left() + width + 16.0);
        let bound = Rect::from_min_max(
            pos2(x - width - 16.0, response.rect.top() - height),
            pos2(x, response.rect.top()),
        );
        let bound = self.session.video.clear_menu_column(ctx, bound, screen);
        let dock_top = self.session.video.overlapping_dock_top(ctx, bound);
        let y = dock_top.unwrap_or(response.rect.top());
        let anchor = Rect::from_min_size(pos2(bound.right(), y), Vec2::ZERO);
        TransportPopup {
            popup: egui::Popup::menu(response)
                .anchor(anchor)
                .align(egui::RectAlign::TOP_END)
                .align_alternatives(&[])
                .gap(5.0)
                .width(width),
            max_height: dock_top.map(|top| (top - screen.top() - 22.0).max(28.0)),
        }
    }
}

fn rate_label(rate: f64) -> String {
    if rate.fract() == 0.0 {
        format!("{rate:.1}×")
    } else {
        format!("{rate:.3}").trim_end_matches('0').to_owned() + "×"
    }
}
