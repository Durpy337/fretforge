//! The Practice dock chooses a task. The recording owns the saved mapping.
use std::time::Instant;

use eframe::egui::{self, Align, Button, Layout, Rect, Ui, UiBuilder};
use fretforge::recording::{LocalAudio, RecordingSource, quick::SyncMode, sync::SyncScore};

use super::{FretForge, Panel, PreviewAction, sync::Projection, video_id};
use crate::ui::{
    Workspace,
    design::{self, Type},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tab {
    #[cfg(all(windows, feature = "webview2"))]
    Automatic,
    Quick,
    Assisted,
    Advanced,
}

impl Tab {
    /// The tab that suits a recording before the user picks one.
    fn fallback(recording: &fretforge::recording::Recording) -> Self {
        #[cfg(all(windows, feature = "webview2"))]
        if !recording.has_sync_work() {
            return Self::Automatic;
        }
        match recording.sync_settings().mode {
            SyncMode::Quick => Self::Quick,
            SyncMode::Advanced => Self::Advanced,
        }
    }
}

impl FretForge {
    pub(in crate::ui) fn open_practice_sync(&mut self, ctx: &egui::Context) {
        self.preferences.workspace = Workspace::Practice;
        self.preferences.video_dock.open_practice_tools();
        self.session.video.practice_tools = true;
        self.session.video.exit_recording_focus(ctx);
        ctx.request_repaint();
    }

    pub(in crate::ui) fn practice_dock_sync(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        now: Instant,
        projection: Option<&Projection>,
    ) {
        let recording = self
            .project()
            .and_then(|project| self.session.video.selected_recording(&project.recordings));
        let associated = recording.is_some();
        let suited = recording.map_or(Tab::Quick, Tab::fallback);
        let video = &mut self.session.video;
        // The choice stays while a result is applied, since that changes what suits.
        let previous = *video.practice_sync_tab.get_or_insert(suited);
        let mut next = previous;
        let mut dock = ui.new_child(
            UiBuilder::new()
                .id_salt("practice_sync_controls")
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
        );
        dock.set_clip_rect(rect.intersect(ui.clip_rect()));
        if !video.wants_video() || video.is_hidden() {
            let mut load = false;
            dock.horizontal(|ui| {
                ui.label(Type::Section.text("Recording Sync"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button("Close")
                        .on_hover_text("Close synchronization")
                        .clicked()
                    {
                        video.practice_tools = false;
                        video.assisted.cancel();
                        video.stop_marker_editing();
                        ui.ctx().request_repaint();
                    }
                });
            });
            if associated {
                let label = if video.is_hidden() {
                    "Show video"
                } else if video.has_parked_recording() {
                    "Restore player"
                } else {
                    "Load YouTube player"
                };
                let width = dock.available_width();
                load = design::action_sized(&mut dock, label, design::Action::Primary, width)
                    .clicked();
            }
            if load {
                if video.is_hidden() {
                    video.show_player();
                } else {
                    self.request_selected_video();
                }
                ui.ctx().request_repaint();
            }
        }
        design::choices(
            &mut dock,
            &mut next,
            &[
                #[cfg(all(windows, feature = "webview2"))]
                (Tab::Automatic, "Automatic"),
                (Tab::Quick, "Quick"),
                (Tab::Assisted, "Assisted"),
                (Tab::Advanced, "Advanced"),
            ],
        );
        if next != previous {
            let video = &mut self.session.video;
            video.practice_sync_tab = Some(next);
            video.assisted.cancel();
            video.stop_marker_editing();
            video.leave_automatic();
            if next == Tab::Assisted {
                video.assisted.start();
            }
        }
        let height = dock.available_height();
        egui::ScrollArea::vertical()
            .id_salt(next as u8)
            .max_height(height)
            .auto_shrink([false, false])
            .show(&mut dock, |ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                // Keeps the floating scroll bar beside the cards instead of over them.
                ui.set_max_width(ui.available_width() - design::spacing::DEFAULT);
                if associated {
                    match next {
                        #[cfg(all(windows, feature = "webview2"))]
                        Tab::Automatic => self.automatic_controls(ui, now),
                        Tab::Quick => self.practice_quick_sync(ui, now),
                        Tab::Assisted => self.assisted_practice_controls(ui, now),
                        Tab::Advanced => self.practice_advanced_sync(ui, now),
                    }
                    self.reference_controls(ui);
                }
                design::group(ui, "", |ui| {
                    egui::CollapsingHeader::new("Recording and diagnostics")
                        .id_salt(associated)
                        .default_open(!associated)
                        .show(ui, |ui| {
                            if let Some(projection) = projection {
                                projection.show(ui);
                            }
                            self.recording_tools(ui, now);
                        });
                });
            });
    }

    fn practice_advanced_sync(&mut self, ui: &mut Ui, now: Instant) {
        let Some(document) = &mut self.session.document else {
            return;
        };
        let video = &mut self.session.video;
        let Some(recording) = document
            .project
            .recordings
            .iter_mut()
            .find(|recording| Some(recording.id) == video.selected)
        else {
            return;
        };
        let Some(order) = self.session.playback.sync_order() else {
            ui.small("Resolve the score's repeat structure before editing markers.");
            return;
        };
        let score = SyncScore::new(&document.project.song, order);
        let mut settings = recording.sync_settings();
        let mut changed = false;
        if settings.mode == SyncMode::Quick {
            design::group(ui, "", |ui| {
                ui.small("Quick Sync is active. Your markers are kept but not used.");
                if design::button_row(ui, &["Use Advanced Sync"]).is_some() {
                    settings.mode = SyncMode::Advanced;
                    recording.synchronization = Some(settings);
                    changed = true;
                }
            });
        }
        let parkable = video.wants_video() && !video.is_hidden();
        let width = design::share(ui, 1 + usize::from(parkable));
        ui.horizontal(|ui| {
            let label = if video.marker_editing {
                "Done editing score"
            } else {
                "Select on score"
            };
            let size = egui::vec2(width, ui.spacing().interact_size.y);
            if design::tile(ui, video.marker_editing, label, label, size)
                .on_hover_text(
                    "Click to select · Alt + click to seek · Drag the recording playhead to scrub",
                )
                .clicked()
            {
                if video.marker_editing {
                    video.stop_marker_editing();
                } else {
                    video.marker_editing = true;
                }
            }
            if parkable
                && design::wide_button(ui, "Park video to edit", width)
                    .on_hover_text("Pause at the confirmed cue and give the editor more space.")
                    .clicked()
            {
                video.practice_tools = true;
                video.pause_and_hide(false);
                ui.ctx().request_repaint();
            }
        });
        if let Some(message) = video.editor.preview_message {
            ui.small(message);
        }
        changed |= video.edit_markers(ui, &score, recording, now).changed;
        if changed {
            document.mark_changed();
            video.synchronization = super::sync::DisplayMap::default();
            ui.ctx().request_repaint();
        }
    }

    fn recording_tools(&mut self, ui: &mut Ui, now: Instant) {
        self.tempo_editor(ui);
        let Some(document) = &mut self.session.document else {
            return;
        };
        let active = self.session.source == crate::ui::PlaybackSource::YouTube;
        let video = &mut self.session.video;
        if video.show(ui, &mut document.project.recordings) {
            document.mark_changed();
        }
        video.status_ui(ui);
        if let Some(recording) = video.selected_recording(&document.project.recordings) {
            let timeline = self.session.playback.timeline();
            let video_length = video.live_duration(recording, now).or(recording.duration);
            ui.small(format!(
                "Authored score {} · Video {}",
                super::editor::time_label(fretforge::recording::Milliseconds(
                    (timeline.seconds_at(timeline.end() as f64) * 1000.0).round() as u64
                )),
                video_length.map_or_else(|| "duration unknown".into(), super::editor::time_label),
            ));
            if let Some(order) = self.session.playback.sync_order() {
                if order.unresolved_navigation() {
                    ui.small("Score duration excludes unsupported navigation instructions.");
                }
                #[cfg(all(windows, feature = "webview2"))]
                video.matched_beat_trace(
                    ui,
                    &SyncScore::new(&document.project.song, order),
                    timeline,
                    recording,
                    now,
                );
            }
        }
        if !video.wants_video()
            && document
                .project
                .recordings
                .iter()
                .any(|r| video_id(r).is_none())
        {
            ui.collapsing("Local audio references", |ui| {
                for recording in &document.project.recordings {
                    let RecordingSource::LocalAudio { reference } = &recording.source else {
                        continue;
                    };
                    let source = match reference {
                        LocalAudio::Embedded(name) => format!("Embedded audio · {name}"),
                        LocalAudio::External(_) => "External audio reference".into(),
                    };
                    ui.label(format!(
                        "{} · {source} · {}",
                        recording.title,
                        crate::ui::design::count(
                            recording.markers.len() + recording.sync_markers.len(),
                            "marker"
                        )
                    ));
                }
            });
        }
        if video.wants_video() && !active {
            self.switch_playback(crate::ui::PlaybackSource::YouTube);
        } else if active
            && !document
                .project
                .recordings
                .iter()
                .any(|r| video_id(r).is_some())
        {
            self.switch_playback(self.session.local_source);
        }
    }

    pub(in crate::ui) fn handle_advanced_score(&mut self, action: PreviewAction, now: Instant) {
        let Some(document) = &self.session.document else {
            return;
        };
        let video = &mut self.session.video;
        let Some(recording) = video.selected_recording(&document.project.recordings) else {
            return;
        };
        let Some(order) = self.session.playback.sync_order() else {
            return;
        };
        video.preview_action(
            action,
            &SyncScore::new(&document.project.song, order),
            self.session.playback.timeline(),
            recording,
            now,
        );
    }

    pub(in crate::ui) fn practice_quick_sync(&mut self, ui: &mut Ui, now: Instant) {
        let Some(document) = &mut self.session.document else {
            return;
        };
        let video = &mut self.session.video;
        let Some(recording) = document
            .project
            .recordings
            .iter_mut()
            .find(|recording| Some(recording.id) == video.selected)
        else {
            return;
        };
        let settings = recording.sync_settings();
        let mut next = settings;
        if settings.mode == SyncMode::Advanced {
            design::group(ui, "", |ui| {
                ui.small("This recording uses Advanced Sync. Switching keeps its saved markers.");
                if design::button_row(ui, &["Use Quick Sync"]).is_some() {
                    next.mode = SyncMode::Quick;
                }
            });
        } else if let Some(order) = self.session.playback.sync_order() {
            video.quick_controls(
                ui,
                &SyncScore::new(&document.project.song, order),
                self.session.playback.timeline(),
                recording,
                &mut next.quick,
                now,
            );
        } else {
            ui.add_enabled(false, Button::new("Quick Sync"))
                .on_disabled_hover_text("Resolve the score's repeat structure first.");
        }
        if next != settings {
            recording.synchronization = Some(next);
            document.mark_changed();
            video.synchronization = super::sync::DisplayMap::default();
            ui.ctx().request_repaint();
        }
    }
}

impl Panel {
    pub(in crate::ui) fn practice_tools_visible(&self) -> bool {
        self.practice_tools
    }

    pub(in crate::ui) fn stop_marker_editing(&mut self) {
        self.marker_editing = false;
        self.editor.park();
    }

    pub(in crate::ui) fn score_markers(
        &mut self,
        recordings: &[fretforge::recording::Recording],
        score: &SyncScore<'_>,
        timeline: &fretforge::transport::Timeline,
        anchors: &mut Vec<(usize, fretforge::music::Tick)>,
    ) -> Option<(Option<fretforge::music::Tick>, bool, bool)> {
        anchors.clear();
        if !self.marker_editing {
            return None;
        }
        let recording = self.selected_recording(recordings)?;
        anchors.extend(recording.sync_markers.iter().filter_map(|marker| {
            (!score.stale(marker))
                .then(|| score.resolve(marker.position).ok())
                .flatten()
                .map(|resolved| (marker.position.measure as usize, resolved.written_tick))
        }));
        anchors.sort_unstable();
        anchors.dedup();
        let map_active = recording.sync_settings().mode == SyncMode::Advanced && !self.is_hidden();
        let (tick, reveal) = self.editor.viewport_selection(score, timeline);
        Some((tick, reveal, map_active))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{preferences::Theme, projects::Document};
    use eframe::egui::{Event, Modifiers, PointerButton, Pos2, epaint::Shape, vec2};
    use fretforge::{music::Song, project::Project, recording::Recording};

    #[test]
    fn dock_offset_edits_only_dirty_the_active_project_and_survive_saving() {
        let dir = tempfile::tempdir().unwrap();
        let mut project = Project::new(Song::blank());
        project
            .recordings
            .push(Recording::youtube("Study".into(), "M7lc1UVf-VE").unwrap());
        let id = project.recordings[0].id;
        let path = dir.path().join("sync.ffsong");
        project.save_new(&path).unwrap();
        let mut app = FretForge::default();
        let mut document = Document::new(project.clone());
        document.path = Some(path);
        document.changes = Default::default();
        let first = app.insert_session(document);
        let mut document = Document::new(project);
        document.changes = Default::default();
        let second = app.insert_session(document);
        app.activate_session(first);
        app.session.video.selected = Some(id);
        let ctx = egui::Context::default();
        design::initialize(&ctx, Theme::Dark, true);
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(470.0, 620.0));
        let frame = |app: &mut FretForge, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let rect = ui.available_rect_before_wrap();
                        app.practice_dock_sync(ui, rect, Instant::now(), None);
                    });
                },
            )
        };
        let click = |app: &mut FretForge, name: &str| {
            let output = frame(app, vec![]);
            let pos = output
                .shapes
                .iter()
                .find_map(|clipped| {
                    let Shape::Text(text) = &clipped.shape else {
                        return None;
                    };
                    (text.galley.text() == name).then(|| text.pos + text.galley.size() / 2.0)
                })
                .unwrap_or_else(|| panic!("Missing visible dock control {name}"));
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(app, vec![Event::PointerMoved(pos)]);
            frame(app, vec![button(true)]);
            frame(app, vec![button(false)]);
        };
        assert!(!app.dirty());
        click(&mut app, "Advanced");
        assert!(!app.dirty());
        assert_eq!(
            app.project().unwrap().recordings[0].sync_settings().mode,
            SyncMode::Quick
        );
        click(&mut app, "Quick");
        click(&mut app, "+100 ms");
        assert!(app.dirty());
        assert_eq!(
            app.project().unwrap().recordings[0]
                .sync_settings()
                .quick
                .offset_ms,
            100
        );
        assert!(
            !app.session(second)
                .unwrap()
                .document
                .as_ref()
                .unwrap()
                .dirty()
        );
        let edited = dir.path().join("edited.ffsong");
        app.project().unwrap().save_new(&edited).unwrap();
        assert_eq!(
            Project::load(&edited).unwrap().recordings[0]
                .sync_settings()
                .quick
                .offset_ms,
            100
        );
        click(&mut app, "Reset offset");
        assert_eq!(
            app.project().unwrap().recordings[0]
                .sync_settings()
                .quick
                .offset_ms,
            0
        );
    }
}
