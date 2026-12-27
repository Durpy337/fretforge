//! Practice popover content and existing playback commands.
use std::time::Instant;

use eframe::egui::Ui;
use fretforge::recording::sync::SyncScore;

use super::super::{DisplayTab, display_settings, practice_controls};
use super::{FretForge, PracticeTool, QUICK_MIXER, mix_state, track_name};
use crate::ui::{design, video::sync::Projection};

impl FretForge {
    pub(super) fn practice_options(
        &mut self,
        ui: &mut Ui,
        overflow: bool,
        follow: bool,
        recording: Option<&Projection>,
        now: Instant,
    ) -> Option<practice_controls::Navigation> {
        design::group(ui, "", |ui| {
            if follow {
                let width = ui.available_width();
                if design::wide_button(ui, "Resume Following", width).clicked() {
                    self.resume_practice_following();
                    ui.close();
                }
            }
            if design::list_row(ui, false, "Notation Guide", "›", "Notation Guide").clicked() {
                self.session.practice.open_guide();
                ui.close();
            }
            if design::list_row(ui, false, "Tempo editor…", "›", "Tempo editor…")
                .on_hover_text(
                    "Edit authored tempo changes. Playback speed is set in the transport.",
                )
                .clicked()
            {
                self.open_tempo_editor();
                ui.close();
            }
        });
        let midi = self
            .project()
            .and_then(|p| p.song.tracks.get(self.session.practice.track))
            .is_some_and(|track| track.performance.is_some());
        let id = eframe::egui::Id::new("practice_options_tab");
        let mut tab = ui.data(|data| data.get_temp::<DisplayTab>(id).unwrap_or_default());
        if design::choices(ui, &mut tab, &DisplayTab::ALL) {
            ui.data_mut(|data| data.insert_temp(id, tab));
        }
        design::group(ui, "", |ui| {
            display_settings(
                ui,
                tab,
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
            ui.collapsing(QUICK_MIXER, |ui| self.quick_mixer(ui));
            let open = &mut self.session.practice.show_fretboard;
            if ui.toggle_value(open, "Fretboard").changed() {
                ui.close();
            }
            return navigation;
        }
        None
    }

    /// One volume slider per instrument. These are the Mixer's own values, not copies.
    pub(in crate::ui::tab) fn quick_mixer(&mut self, ui: &mut Ui) {
        let Some(document) = &mut self.session.document else {
            return;
        };
        if document.project.song.tracks.is_empty() {
            ui.label("This project has no instrument tracks.");
            return;
        }
        let playback = &mut self.session.playback;
        design::group(ui, "", |ui| {
            document.mix_tracks(playback, |track| {
                ui.push_id(track.id, |ui| {
                    let label = format!("{}{}", track_name(track), mix_state(track));
                    let spoken = format!("Volume {}", track_name(track));
                    let volume = &mut track.mixer.volume;
                    design::named_slider(
                        ui,
                        &label,
                        &spoken,
                        volume,
                        0..=100,
                        design::Unit::Percent,
                    );
                });
            });
        });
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
                        let mut measures = playback.options.loop_length();
                        ui.add_enabled_ui(!session.video.assisted.active(), |ui| {
                            session.video.practice.show(
                                ui,
                                &SyncScore::new(song, order),
                                playback.timeline(),
                                recording.expanded,
                                viewer.viewport.selected.map(|(tick, _)| tick),
                                &mut viewer.selecting_loop,
                                &mut measures,
                            );
                        });
                        if measures != playback.options.loop_length() {
                            playback.options.loop_measures = measures;
                            playback.apply_options();
                        }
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
                let recording = recording
                    .is_some()
                    .then_some(&mut session.video.practice.settings);
                practice_controls::click_panel(ui, playback, recording);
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
}
