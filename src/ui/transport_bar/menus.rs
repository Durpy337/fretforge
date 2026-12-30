//! Source-specific choices on the shared bottom command surface.
use super::*;
use crate::ui::{Workspace, design, tab::practice_controls::toggle_count};

struct TransportPopup<'a> {
    popup: egui::Popup<'a>,
    max_height: Option<f32>,
}

impl TransportPopup<'_> {
    fn show(self, title: &str, add: impl FnOnce(&mut Ui)) {
        self.popup.show(|ui| {
            ui.label(design::Type::Section.text(title));
            ui.separator();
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
        // Shows the field for a link. Opening the menu starts without it.
        let adding = ui.id().with("add_recording");
        if response.clicked() {
            ui.data_mut(|data| data.remove::<bool>(adding));
        }
        let can_add = self.project().is_some();
        self.transport_popup(&response, 250.0, 330.0)
            .show("Playback source", |ui| {
                for (item, label, help) in [
                    (
                        PlaybackSource::Synthesized,
                        "Synth",
                        "Play the score using the selected instruments.",
                    ),
                    (
                        PlaybackSource::Silent,
                        "Silent",
                        "Follow the score without synthesized audio.",
                    ),
                    (
                        PlaybackSource::YouTube,
                        "YouTube",
                        "Follow the associated recording.",
                    ),
                ] {
                    let missing = item == PlaybackSource::YouTube && !associated;
                    let enabled = !missing || can_add;
                    let selected = item == source && !reference;
                    let detail = if selected {
                        "Selected"
                    } else if missing {
                        "Add a recording"
                    } else {
                        ""
                    };
                    let help = if missing {
                        "Add a YouTube video to follow."
                    } else {
                        help
                    };
                    if ui
                        .add_enabled_ui(enabled, |ui| {
                            design::list_row(ui, selected, label, detail, label)
                        })
                        .inner
                        .on_hover_text(help)
                        .on_disabled_hover_text("Open a song to add a recording.")
                        .clicked()
                    {
                        if missing {
                            ui.data_mut(|data| data.insert_temp(adding, true));
                            // The field takes the keyboard when nothing else has it.
                            ui.memory_mut(|memory| memory.stop_text_input());
                            continue;
                        }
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
                let open = ui.data(|data| data.get_temp(adding).unwrap_or(false));
                if associated && !open {
                    design::outlined(ui);
                    let width = ui.available_width();
                    if design::wide_button(ui, "Change video", width).clicked() {
                        ui.data_mut(|data| data.insert_temp(adding, true));
                        ui.memory_mut(|memory| memory.stop_text_input());
                    }
                }
                if open && let Some(document) = &mut self.session.document {
                    design::outlined(ui);
                    let recordings = &mut document.project.recordings;
                    let video = &mut self.session.video;
                    if if associated {
                        video.change_recording(ui, recordings)
                    } else {
                        video.add_recording(ui, recordings)
                    } {
                        document.mark_changed();
                        self.request_selected_video();
                        ui.close();
                    }
                }
                if let Some(action) = player {
                    design::outlined(ui);
                    let width = ui.available_width();
                    if design::wide_button(ui, action.label(), width).clicked() {
                        self.player_action(action);
                        ui.close();
                    }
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
            self.transport_popup(&response, 230.0, 170.0)
                .show("Go to", |ui| {
                    design::outlined(ui);
                    if local {
                        let mut measure = p.measure + 1;
                        let count = self
                            .session
                            .playback
                            .timeline()
                            .starts()
                            .len()
                            .saturating_sub(1);
                        if design::field_row(ui, "Written measure", |ui| {
                            ui.add(egui::DragValue::new(&mut measure).range(1..=count))
                        })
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
                    let width = ui.available_width();
                    if design::wide_button(ui, "Tempo editor…", width)
                        .on_hover_text(
                            "Edit authored tempo. Playback speed is controlled separately.",
                        )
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
        self.transport_popup(&response, 230.0, 235.0)
            .show("Playback speed", |ui| {
                design::group(ui, "", |ui| {
                    if local {
                        let current = self.session.playback.speed();
                        let rates = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
                        if let Some(index) = rate_tiles(ui, &rates, Some(current)) {
                            self.session.playback.set_speed(rates[index], now);
                            ui.close();
                        }
                        let mut percent = current * 100.0;
                        if design::field_row(ui, "Precise speed", |ui| {
                            ui.add(
                                egui::DragValue::new(&mut percent)
                                    .range(25.0..=200.0)
                                    .suffix("%"),
                            )
                        })
                        .changed()
                        {
                            self.session.playback.set_speed(percent / 100.0, now);
                        }
                    } else if let Some(video) = video {
                        let rates: Vec<_> = video
                            .rates
                            .iter()
                            .map(|rate| f64::from(*rate) / 1000.0)
                            .collect();
                        if let Some(_index) = rate_tiles(ui, &rates, video.rate) {
                            #[cfg(all(windows, feature = "webview2"))]
                            self.session
                                .video
                                .transport_command(RecordingAction::Rate(video.rates[_index]), now);
                            ui.close();
                        }
                    }
                });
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
            self.transport_popup(&response, 179.0, 130.0)
                .show(&caption, |ui| {
                    design::outlined(ui);
                    let width = ui.available_width();
                    if design::wide_button(ui, if muted { "Unmute" } else { "Mute" }, width)
                        .clicked()
                    {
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
            let response =
                crate::ui::design::slider::rail(ui, &mut value, 0..=100, width, "Volume level");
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
        self.transport_popup(&response, 278.0, 455.0)
            .show("Playback options", |ui| {
                egui::ScrollArea::vertical()
                    .max_height(400.0)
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
                        design::group(ui, "", |ui| {
                            self.playback_controls(ui, player, video, seek_from, now);
                        });
                        design::group(ui, "Song", |ui| self.song_status(ui));
                    });
            });
    }

    fn playback_controls(
        &mut self,
        ui: &mut Ui,
        player: Option<PlayerAction>,
        video: Option<&RecordingView>,
        seek_from: Option<f64>,
        now: Instant,
    ) {
        let local = self.session.source != PlaybackSource::YouTube;
        if let Some(action) = player {
            let width = ui.available_width();
            if design::wide_button(ui, action.label(), width).clicked() {
                self.player_action(action);
                ui.close();
            }
        }
        ui.horizontal(|ui| {
            let width = design::share(ui, 2);
            for (label, delta) in [("−5 s", -5.0), ("+5 s", 5.0)] {
                if ui
                    .add_enabled_ui(seek_from.is_some(), |ui| {
                        design::wide_button(ui, label, width)
                    })
                    .inner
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
        let loop_help = "Repeat between A and B. Set the range in Practice.";
        if local {
            let playback = &mut self.session.playback;
            let mut enabled = playback.enabled;
            if design::switch_row(ui, &mut enabled, "A–B loop", loop_help).changed() {
                playback.toggle_loop(now);
            }
            ui.add_enabled_ui(playback.synthesized(), |ui| {
                if design::switch_row(
                    ui,
                    &mut playback.options.metronome,
                    "Metronome",
                    "Click on each beat.",
                )
                .changed()
                {
                    playback.apply_options();
                }
                let mut count = playback.options.count_length() != 0;
                if design::switch_row(
                    ui,
                    &mut count,
                    "Count-in",
                    "Count before playback. Choose the length in Practice.",
                )
                .changed()
                {
                    toggle_count(playback);
                }
            });
        } else if !self.reference.active() {
            let mut active = self.session.video.practice.active();
            if design::switch_row(ui, &mut active, "A–B loop", loop_help).changed() {
                self.session.video.practice.toggle();
            }
        }
        let width = ui.available_width();
        if design::wide_button(ui, "Practice tools", width).clicked() {
            self.preferences.workspace = Workspace::Practice;
            ui.close();
        }
    }

    fn song_status(&mut self, ui: &mut Ui) {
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
        if self.session.last_import_report.is_some() {
            let width = ui.available_width();
            if design::wide_button(ui, "Import report", width).clicked() {
                self.session.show_import_report = true;
                ui.close();
            }
        }
        ui.small(format!("FretForge v{}", crate::ui::version()));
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
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .anchor(anchor)
                .align(egui::RectAlign::TOP_END)
                .align_alternatives(&[])
                .gap(5.0)
                .width(width),
            max_height: dock_top.map(|top| (top - screen.top() - 58.0).max(28.0)),
        }
    }
}

/// Speeds as a grid of three columns. Returns the index of a clicked speed.
fn rate_tiles(ui: &mut Ui, rates: &[f64], current: Option<f64>) -> Option<usize> {
    let mut chosen = None;
    let width = design::share(ui, 3);
    for (row, chunk) in rates.chunks(3).enumerate() {
        ui.horizontal(|ui| {
            for (column, &rate) in chunk.iter().enumerate() {
                let label = rate_label(rate);
                let size = vec2(width, design::spacing::COMPACT_CONTROL);
                if design::tile(ui, current == Some(rate), &label, &label, size).clicked() {
                    chosen = Some(row * 3 + column);
                }
            }
        });
    }
    chosen
}

fn rate_label(rate: f64) -> String {
    if rate.fract() == 0.0 {
        format!("{rate:.1}×")
    } else {
        format!("{rate:.3}").trim_end_matches('0').to_owned() + "×"
    }
}
