use eframe::egui::{RichText, Ui};
use fretforge::music::Track;

use super::{
    Action, FretForge,
    design::{self, Type, card},
    preferences::{Theme, Workspace},
    projects::recent_label,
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
            Workspace::Mixer => design::page(ui, |ui| self.mix_workspace(ui)),
            Workspace::Settings => design::page(ui, |ui| {
                self.appearance_settings(ui);
                self.audio_settings(ui);
                design::group(ui, "Diagnostics", |ui| {
                    super::audio_ui::diagnostics(ui, &self.session.playback);
                    #[cfg(all(windows, feature = "webview2"))]
                    self.session.video.diagnostic_settings(ui);
                });
            }),
        }
    }

    fn home(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            ui.label(Type::Section.text("Start a song"));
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
                ui.label(super::design::count(
                    project.recordings.len(),
                    "associated recording",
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
            "{} · {}",
            super::design::count(song.tracks.len(), "track"),
            super::design::count(song.measures.len(), "measure")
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
        let kind = if matches!(action, Action::New) {
            design::Action::Primary
        } else {
            design::Action::Secondary
        };
        let response = design::action(ui, action.label(), kind);
        design::tooltips::show(&response, action.tooltip());
        if response.clicked() {
            self.command = Some(action);
        }
    }

    fn appearance_settings(&mut self, ui: &mut Ui) {
        design::group(ui, "Appearance", |ui| {
            let prefs = &mut self.preferences;
            let previous = (prefs.theme, prefs.look, prefs.reduced_motion);
            ui.label("Color theme");
            let width = design::share(ui, design::Preset::ALL.len());
            ui.horizontal(|ui| {
                for preset in design::Preset::ALL {
                    let selected = prefs.look.custom.is_none() && prefs.look.preset == preset;
                    if design::swatch(ui, selected, preset.label(), preset.colors(), width)
                        .clicked()
                    {
                        prefs.look.preset = preset;
                        prefs.look.custom = None;
                    }
                }
            });
            design::field_row(ui, "Primary color", |ui| {
                let (response, picked) =
                    design::color_button(ui, "Primary color", prefs.look.colors()[0]);
                if let Some(color) = picked {
                    prefs.look.custom = Some([color.r(), color.g(), color.b()]);
                }
                // Placed second so its arrival does not move the open picker's identity.
                if prefs.look.custom.is_some() && ui.button("Use theme color").clicked() {
                    prefs.look.custom = None;
                }
                response.on_hover_text("Pick any color. Shades adjust so text stays readable.")
            });
            ui.label("Gradients");
            design::choices(
                ui,
                &mut prefs.look.gradients,
                &[
                    (design::Gradients::Off, "Off"),
                    (design::Gradients::Soft, "Soft"),
                    (design::Gradients::Bold, "Bold"),
                ],
            );
            ui.label("Brightness");
            design::choices(
                ui,
                &mut prefs.theme,
                &[(Theme::Dark, "Dark"), (Theme::Light, "Light")],
            );
            design::switch_row(
                ui,
                &mut prefs.reduced_motion,
                "Reduced motion",
                "Show tooltips without fades and reduce visual transitions.",
            );
            if previous != (prefs.theme, prefs.look, prefs.reduced_motion) {
                prefs.apply_look(ui.ctx());
            }
            design::switch_row(
                ui,
                &mut self.preferences.sidebar_collapsed,
                "Collapse sidebar",
                "Show workspace icons only.",
            );
            #[cfg(debug_assertions)]
            {
                let width = ui.available_width();
                if design::wide_button(ui, "Open Design System Showcase", width).clicked() {
                    self.design_showcase.open = true;
                }
            }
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
            "{} · {} · {} · {pitches}",
            track.instrument.name,
            super::design::count(tuning.open_strings().len(), "string"),
            super::design::count(tuning.fret_count(), "fret")
        ));
    } else {
        ui.label(&track.instrument.name);
    }
}
