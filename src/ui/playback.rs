//! Ownership and source selection for the one project transport shown across workspaces.
use std::time::Instant;

use eframe::egui::{self, Ui};

use super::{FretForge, PlaybackSource, video};

impl FretForge {
    pub(super) fn switch_playback(&mut self, source: PlaybackSource) {
        let previous = self.session.source;
        if previous == source {
            return;
        }
        self.reference.cancel();
        if source == PlaybackSource::YouTube {
            self.audio_panel.release_preview();
            self.session.playback.park(Instant::now());
        } else {
            self.session.local_source = source;
            self.preferences.audio.silent = source == PlaybackSource::Silent;
            if previous == PlaybackSource::YouTube {
                // Close the previous output before any local device is prepared.
                self.session.video.unload();
                self.session.playback.resume_local(
                    self.session.document.as_ref().map(|doc| &doc.project.song),
                    self.preferences.audio.clone(),
                );
            } else {
                let now = Instant::now();
                self.session.playback.pause(now);
                self.session
                    .playback
                    .use_silent(self.preferences.audio.silent, now);
            }
        }
        self.session.source = source;
        self.session_audio_pending = false;
    }

    fn request_selected_video(&mut self) {
        if let Some(doc) = &self.session.document
            && let Some(id) = self.session.video.select_available(&doc.project.recordings)
        {
            self.switch_playback(PlaybackSource::YouTube);
            self.session.video.request(id);
        }
    }

    pub(super) fn shared_controls(&mut self, ui: &mut Ui) {
        let has_video = self.project().is_some_and(|project| {
            project
                .recordings
                .iter()
                .any(|r| video::video_id(r).is_some())
        });
        let mut selected = self.session.source;
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_label("Playback source")
                .selected_text(selected.label())
                .show_ui(ui, |ui| {
                    for source in [
                        PlaybackSource::Synthesized,
                        PlaybackSource::Silent,
                        PlaybackSource::YouTube,
                    ] {
                        if (source != PlaybackSource::YouTube || has_video)
                            && ui
                                .selectable_value(&mut selected, source, source.label())
                                .clicked()
                        {
                            ui.close();
                        }
                    }
                });
            if selected == self.session.source && selected == PlaybackSource::YouTube {
                if self.reference.active() {
                    if ui.button("Return to recording").clicked() {
                        self.return_from_reference();
                    }
                } else if self.session.video.is_hidden() {
                    if ui.button("Show player").clicked() {
                        self.session.video.show_player();
                    }
                } else if !self.session.video.wants_video() {
                    let parked = self.session.video.has_parked_recording();
                    let label = if parked {
                        "Restore player"
                    } else {
                        "Load YouTube player"
                    };
                    if ui
                        .button(label)
                        .on_hover_text(if parked {
                            "Reconnect to YouTube and restore the saved cue paused."
                        } else {
                            "Connect to YouTube and load the selected recording."
                        })
                        .clicked()
                    {
                        self.request_selected_video();
                    }
                    if parked {
                        ui.weak("Recording parked when switching projects");
                    }
                }
            }
        });
        if selected != self.session.source {
            if selected == PlaybackSource::YouTube {
                self.request_selected_video();
            } else {
                self.switch_playback(selected);
            }
        }
        if self.session.source == PlaybackSource::YouTube {
            if self.reference.active() {
                ui.small(self.reference.status_label(std::time::Instant::now()));
            } else {
                #[cfg(all(windows, feature = "webview2"))]
                self.session.video.transport_ui(ui);
                self.session.video.status_ui(ui);
            }
        } else {
            self.score_controls(ui);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::projects::Transition;
    use fretforge::{music::Song, project::Project, recording::Recording, transport::State};

    #[test]
    fn selecting_recording_parks_score_until_an_explicit_local_play() {
        let mut app = FretForge::default();
        let ctx = egui::Context::default();
        let mut project = Project::new(Song::blank());
        project
            .recordings
            .push(Recording::youtube("Reference".into(), "M7lc1UVf-VE").unwrap());
        app.preferences.audio.silent = true;
        app.request_transition(Transition::Derived(Box::new(project), None), &ctx);
        let now = Instant::now();
        app.session.playback.seek(480, now);
        app.session.playback.play(now);
        assert!(app.session.source == PlaybackSource::Silent);
        app.request_selected_video();
        assert!(app.session.source == PlaybackSource::YouTube);
        assert!(app.session.video.wants_video());
        assert_ne!(app.session.playback.state(), State::Playing);
        assert!(app.session.playback.output().is_none());
        app.session.playback.play(Instant::now());
        assert_ne!(app.session.playback.state(), State::Playing);
        let parked = app.session.playback.position(Instant::now()).unwrap().tick;
        app.switch_playback(PlaybackSource::Silent);
        assert!(!app.session.video.wants_video());
        assert_ne!(app.session.playback.state(), State::Playing);
        assert_eq!(
            app.session.playback.position(Instant::now()).unwrap().tick,
            parked
        );
    }
}
