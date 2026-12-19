use eframe::egui::{Frame, RichText, Ui};
use fretforge::{
    music::Track,
    recording::{LocalAudio, RecordingSource},
};

use super::{
    Action, FretForge,
    preferences::{Theme, Workspace},
    projects::recent_label,
    theme,
};

impl FretForge {
    pub(super) fn workspace(&mut self, ui: &mut Ui) {
        let workspace = self.preferences.workspace;
        ui.heading(workspace.label());
        ui.add_space(8.0);
        match workspace {
            Workspace::Home => self.home(ui),
            Workspace::Library => {
                self.action_button(ui, Action::FindSongs);
                self.recent(ui);
            }
            Workspace::Community => card(ui, |ui| {
                ui.strong("Community repositories");
                ui.label("Browsing and adding community repositories is not yet implemented.");
            }),
            Workspace::Practice => self.practice(ui),
            Workspace::Composer => {
                card(ui, |ui| {
                    self.score_summary(ui);
                    self.show_tracks(ui);
                });
                ui.label("Synchronized score editing is not yet implemented.");
                ui.columns(3, |columns| {
                    for (column, label) in
                        columns
                            .iter_mut()
                            .zip(["Tablature", "Notation", "Piano Roll"])
                    {
                        card(column, |ui| {
                            ui.strong(label);
                        });
                    }
                });
            }
            Workspace::Arrange => {
                card(ui, |ui| {
                    ui.strong("Instruments and tunings");
                    self.show_tracks(ui);
                });
                card(ui, |ui| {
                    ui.strong("Alternative arrangements");
                    if let Some(project) = self.project() {
                        if project.arrangements.is_empty() {
                            ui.label("No alternative arrangements");
                        }
                        for arrangement in &project.arrangements {
                            let track = project
                                .song
                                .tracks
                                .iter()
                                .find(|track| track.id == arrangement.track_id);
                            ui.label(format!(
                                "{} · {} · {} mapped notes",
                                arrangement.title,
                                track.map_or("", |track| track.name.as_str()),
                                arrangement.fingerings.len()
                            ));
                        }
                    }
                    ui.label("Fingering conversion, retuning, and transposition are not yet implemented.");
                });
            }
            Workspace::Mixer => self.mix_workspace(ui),
            Workspace::SyncEditor => {
                card(ui, |ui| {
                    ui.strong("Recordings");
                    if let Some(project) = self.project() {
                        if project.recordings.is_empty() {
                            ui.label("No associated recordings");
                        }
                        for recording in &project.recordings {
                            let source = match &recording.source {
                                RecordingSource::Youtube { video_id } => {
                                    format!("YouTube · {video_id}")
                                }
                                RecordingSource::LocalAudio {
                                    reference: LocalAudio::Embedded(name),
                                } => format!("Embedded audio · {name}"),
                                RecordingSource::LocalAudio {
                                    reference: LocalAudio::External(_),
                                } => "External audio reference".into(),
                            };
                            ui.label(format!(
                                "{} · {} · {} markers",
                                recording.title,
                                source,
                                recording.markers.len()
                            ));
                        }
                    } else {
                        ui.label("No project open");
                    }
                });
                card(ui, |ui| {
                    ui.strong("Synchronization");
                    ui.label("Recording playback and marker editing are not yet implemented.");
                });
            }
            Workspace::Settings => {
                self.settings(ui);
                self.audio_settings(ui);
            }
        }
    }

    fn home(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            ui.label(RichText::new("Start a song").size(26.0).strong());
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for action in [Action::New, Action::Import, Action::FindSongs, Action::Open] {
                    self.action_button(ui, action);
                }
            });
        });
        card(ui, |ui| {
            ui.strong("Copper Switchyard");
            ui.label("Original practice piece for seven-string guitar, six-string rhythm guitar, and bass.");
            if ui.button("Open Original Demo").clicked() {
                self.open_demo = true;
            }
        });
        card(ui, |ui| {
            ui.strong("Current project");
            self.score_summary(ui);
            if let Some(project) = self.project() {
                let song = &project.song;
                if !song.artist.is_empty() {
                    ui.label(format!("Artist · {}", song.artist));
                }
                if !song.album.is_empty() {
                    ui.label(format!("Album · {}", song.album));
                }
                if !song.description.is_empty() {
                    ui.label(&song.description);
                }
                for contributor in &song.contributors {
                    ui.label(format!("{} · {}", contributor.role, contributor.name));
                }
                ui.label(format!(
                    "{} associated recordings",
                    project.recordings.len()
                ));
                self.action_button(ui, Action::Close);
            }
        });
        self.recent(ui);
    }

    fn recent(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            ui.strong("Recent projects");
            if self.preferences.recent_projects.is_empty() {
                ui.label("Open or save a project to add it here.");
            }
            for path in &self.preferences.recent_projects {
                if ui
                    .button(recent_label(path))
                    .on_hover_text(path.display().to_string())
                    .clicked()
                {
                    self.open_recent = Some(path.clone());
                }
            }
        });
    }

    fn score_summary(&self, ui: &mut Ui) {
        let Some(project) = self.project() else {
            ui.label("No project open");
            return;
        };
        let song = &project.song;
        ui.label(RichText::new(&song.title).size(21.0));
        ui.label(format!(
            "{} tracks · {} measures",
            song.tracks.len(),
            song.measures.len()
        ));
        if let (Some(tempo), Some(measure)) = (song.tempos.first(), song.measures.first()) {
            ui.label(format!(
                "Starts at {} BPM · {}/{}",
                f64::from(tempo.milli_bpm) / 1000.0,
                measure.meter.beats,
                measure.meter.denominator
            ));
        }
    }

    fn show_tracks(&self, ui: &mut Ui) {
        if let Some(project) = self.project() {
            if project.song.tracks.is_empty() {
                ui.label("No instrument tracks");
            }
            for track in &project.song.tracks {
                track_summary(ui, track);
            }
        } else {
            ui.label("No project open");
        }
    }

    fn action_button(&mut self, ui: &mut Ui, action: Action) {
        let label = RichText::new(action.label());
        let label = if matches!(action, Action::New) {
            label.color(theme::accent(self.preferences.theme)).strong()
        } else {
            label
        };
        if ui.button(label).on_hover_text(action.tooltip()).clicked() {
            self.command = Some(action);
        }
    }

    fn settings(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            ui.strong("Appearance");
            let previous = self.preferences.theme;
            ui.horizontal(|ui| {
                ui.label("Theme");
                ui.selectable_value(&mut self.preferences.theme, Theme::Dark, "Dark");
                ui.selectable_value(&mut self.preferences.theme, Theme::Light, "Light");
            });
            if self.preferences.theme != previous {
                theme::apply(ui.ctx(), self.preferences.theme);
            }
            ui.checkbox(&mut self.preferences.sidebar_collapsed, "Collapse sidebar")
                .on_hover_text("Show workspace icons only.");
        });
    }
}

fn track_summary(ui: &mut Ui, track: &Track) {
    ui.strong(&track.name);
    if let Some(tuning) = &track.instrument.tuning {
        let pitches = tuning
            .open_strings()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" ");
        ui.label(format!(
            "{} · {} strings · {} frets · {pitches}",
            track.instrument.name,
            tuning.open_strings().len(),
            tuning.fret_count()
        ));
    } else {
        ui.label(&track.instrument.name);
    }
}

fn card(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    let visuals = ui.visuals();
    Frame::new()
        .fill(visuals.window_fill())
        .stroke(visuals.widgets.noninteractive.bg_stroke)
        .corner_radius(12)
        .inner_margin(20)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            content(ui);
        });
    ui.add_space(6.0);
}
