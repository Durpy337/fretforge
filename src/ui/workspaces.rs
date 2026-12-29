use eframe::egui::Ui;

use super::{
    Action, FretForge,
    design::{self, card},
    preferences::{Theme, Workspace},
};

impl FretForge {
    pub(super) fn workspace(&mut self, ui: &mut Ui) {
        let workspace = self.preferences.workspace;
        ui.heading(workspace.label());
        ui.add_space(8.0);
        match workspace {
            Workspace::Home => self.home(ui),
            Workspace::Library => self.library(ui),
            Workspace::Community => card(ui, |ui| {
                ui.strong("Community repositories");
                ui.label("Browsing and adding community repositories is not yet implemented.");
            }),
            Workspace::Practice => self.practice(ui),
            // With a song open, Composer draws its own page.
            Workspace::Composer => card(ui, |ui| {
                ui.strong("Write a song");
                ui.label("Create or open a song to write and edit its tablature.");
                ui.horizontal_wrapped(|ui| {
                    for action in [Action::New, Action::Import, Action::Open] {
                        self.action_button(ui, action);
                    }
                });
            }),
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
