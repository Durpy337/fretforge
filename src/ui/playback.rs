//! Ownership and source selection for the one project transport shown across workspaces.
use std::time::Instant;

#[cfg(test)]
use eframe::egui;

use super::{FretForge, PlaybackSource};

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

    pub(super) fn request_selected_video(&mut self) {
        if let Some(doc) = &self.session.document
            && let Some(id) = self.session.video.select_available(&doc.project.recordings)
        {
            self.switch_playback(PlaybackSource::YouTube);
            self.session.video.request(id);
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
