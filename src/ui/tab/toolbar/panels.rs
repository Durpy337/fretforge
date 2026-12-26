//! Practice popover content and existing playback commands.
use std::time::Instant;

use eframe::egui::Ui;
use fretforge::recording::sync::SyncScore;

use super::super::{display_settings, practice_controls};
use super::{FretForge, PracticeTool};
use crate::ui::{
    PlaybackSource,
    preferences::Workspace,
    video::{self, sync::Projection},
};

impl FretForge {
    pub(super) fn practice_options(
        &mut self,
        ui: &mut Ui,
        overflow: bool,
        follow: bool,
        recording: Option<&Projection>,
        now: Instant,
    ) -> Option<practice_controls::Navigation> {
        if follow && ui.button("Resume Following").clicked() {
            self.resume_practice_following();
            ui.close();
        }
        if ui.button("Notation Guide").clicked() {
            self.session.practice.open_guide();
            ui.close();
        }
        if ui
            .button("Tempo editor…")
            .on_hover_text("Edit authored tempo changes. Playback speed is set in the transport.")
            .clicked()
        {
            self.open_tempo_editor();
            ui.close();
        }
        let midi = self
            .project()
            .and_then(|p| p.song.tracks.get(self.session.practice.track))
            .is_some_and(|track| track.performance.is_some());
        ui.collapsing("Display settings", |ui| {
            display_settings(
                ui,
                &mut self.preferences.tablature,
                &mut self.session.practice.viewport,
                midi,
            );
        });
        if let Some(message) = self.session.playback.repeat_error() {
            ui.small(message);
        }
        if overflow {
            let mut navigation = None;
            for tool in [PracticeTool::Clicks, PracticeTool::Sections] {
                ui.collapsing(tool.label(), |ui| {
                    navigation = self
                        .practice_tool(ui, tool, recording, now)
                        .or(navigation.take());
                });
            }
            let open = &mut self.session.practice.show_fretboard;
            if ui.toggle_value(open, "Fretboard").changed() {
                ui.close();
            }
            return navigation;
        }
        None
    }

    pub(super) fn practice_tool(
        &mut self,
        ui: &mut Ui,
        tool: PracticeTool,
        recording: Option<&Projection>,
        now: Instant,
    ) -> Option<practice_controls::Navigation> {
        let session = &mut self.session;
        let song = &session.document.as_ref()?.project.song;
        let viewer = &mut session.practice;
        let playback = &mut session.playback;
        match tool {
            PracticeTool::Loop => {
                if let Some(recording) = recording {
                    if let Some(order) = playback.sync_order() {
                        ui.add_enabled_ui(!session.video.assisted.active(), |ui| {
                            session.video.practice.show(
                                ui,
                                &SyncScore::new(song, order),
                                playback.timeline(),
                                recording.expanded,
                                viewer.viewport.selected.map(|(tick, _)| tick),
                                &mut viewer.selecting_loop,
                            );
                        });
                    } else {
                        ui.label("Resolve the score’s repeat structure to use recording loops.");
                    }
                } else {
                    let (_, tick) = playback.occurrence(now);
                    let previous = (playback.bounds, playback.enabled);
                    practice_controls::loop_panel(
                        ui,
                        playback,
                        song,
                        tick.round() as _,
                        viewer.viewport.selected.map(|s| s.0),
                        &mut viewer.selecting_loop,
                        now,
                    );
                    if previous != (playback.bounds, playback.enabled) {
                        viewer.viewport.suspended = false;
                        viewer.viewport.reveal = true;
                    }
                }
            }
            PracticeTool::Clicks => {
                if recording.is_some() {
                    ui.label("Audible clicks are available in Synth playback.");
                    ui.label("Visual count-in for Practice playback");
                    ui.horizontal_wrapped(|ui| {
                        let count = &mut session.video.practice.settings.count_in;
                        for (value, label) in [
                            (0, "Off"),
                            (1, "1 measure"),
                            (2, "2 measures"),
                            (4, "4 measures"),
                        ] {
                            ui.selectable_value(count, value, label);
                        }
                    });
                    crate::ui::design::checkbox(
                        ui,
                        &mut session.video.practice.settings.count_seek,
                        "After seeking during playback",
                    );
                } else {
                    practice_controls::click_panel(ui, playback);
                }
            }
            PracticeTool::Sections => {
                let position = recording.map_or(
                    practice_controls::NavigationPosition::Score(viewer.viewport.selected),
                    |r| practice_controls::NavigationPosition::Recording(r.position),
                );
                let navigation = practice_controls::navigation(
                    ui,
                    &mut session.personal,
                    song,
                    viewer.track,
                    position,
                    playback,
                    now,
                );
                if navigation.is_some() {
                    ui.close();
                }
                return navigation;
            }
        }
        None
    }

    pub(super) fn practice_sync(
        &mut self,
        ui: &mut Ui,
        recording: Option<&Projection>,
        now: Instant,
    ) {
        if ui
            .button("Open Sync Editor")
            .on_hover_text("Manage recording associations or edit Advanced Sync markers.")
            .clicked()
        {
            self.preferences.workspace = Workspace::SyncEditor;
            ui.close();
        }
        if let Some(recording) = recording {
            recording.show(ui);
        }
        self.session.video.status_ui(ui);
        let has_association = self
            .project()
            .is_some_and(|doc| doc.recordings.iter().any(|r| video::video_id(r).is_some()));
        let video = &self.session.video;
        if !has_association {
            ui.small("Associate a recording in Sync Editor.");
        } else if self.reference.active() {
            if ui.button("Return to recording").clicked() {
                self.return_from_reference();
                ui.close();
            }
        } else if video.is_hidden() {
            if ui.button("Show player").clicked() {
                self.session.video.show_player();
                ui.close();
            }
        } else if self.session.source != PlaybackSource::YouTube || !video.wants_video() {
            let label = if video.has_parked_recording() {
                "Restore player"
            } else {
                "Load YouTube player"
            };
            if ui.button(label).clicked() {
                self.request_selected_video();
                ui.close();
            }
        }
        if recording.is_some() && !self.session.video.assisted.active() {
            self.quick_practice_controls(ui, now);
            self.assisted_practice_controls(ui, now);
            if self.session.video.assisted.active() {
                ui.close();
            }
        }
        self.reference_controls(ui);
    }
}
