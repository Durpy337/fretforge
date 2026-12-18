//! Practice workspace and the native tablature viewer.
mod fretboard;
mod layout;
mod paint;
pub(super) mod practice_controls;
mod score;
mod symbols;
mod viewport;

use std::time::Instant;

use eframe::egui::{self, Color32, FontId, Rect, Sense, Ui, vec2};
use fretforge::{music::Track, transport::State};
use serde::{Deserialize, Serialize};

use self::{
    layout::{Mode, Techniques, zoom},
    symbols::{Mark, Symbol, paint_mark},
    viewport::Viewport,
};
use super::{FretForge, audio_ui::mix_buttons, preferences::Workspace};

#[derive(Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Display {
    mode: Mode,
    zoom: f32,
    techniques: Techniques,
    source_effects: bool,
    rhythm: bool,
    changes_only: bool,
    cursor: [u8; 3],
    thickness: f32,
    highlight_measure: bool,
    auto_follow: bool,
    follow_region: f32,
    smooth_horizontal_follow: bool,
    horizontal_anchor: f32,
    high_contrast: bool,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            mode: Mode::Wrapped,
            zoom: 1.0,
            techniques: Techniques::Full,
            source_effects: true,
            rhythm: true,
            changes_only: false,
            cursor: [56, 184, 113],
            thickness: 2.4,
            highlight_measure: true,
            auto_follow: true,
            follow_region: 0.42,
            smooth_horizontal_follow: true,
            horizontal_anchor: 0.25,
            high_contrast: false,
        }
    }
}

#[derive(Default)]
pub(super) struct Practice {
    track: usize,
    viewport: Viewport,
    guide: bool,
    query: String,
    focus: bool,
    selecting_loop: bool,
    fretboard: fretboard::Fretboard,
}

impl FretForge {
    pub(super) fn practice(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(8.0, 7.0);
        ui.spacing_mut().slider_width = 70.0;
        let Some(document) = &mut self.session.document else {
            ui.heading("Practice");
            ui.label("Open a song to view its tablature and try silent playback.");
            if ui.button("Open Original Demo").clicked() {
                self.open_demo = true;
            }
            return;
        };
        let song = &mut document.project.song;
        let playback = &mut self.session.playback;
        let viewer = &mut self.practice;
        let display = &mut self.preferences.tablature;
        if let Some(scale) = viewer.viewport.wheel_zoom(ui) {
            display.zoom = zoom(display.zoom * scale);
        }
        display.zoom = zoom(display.zoom);
        display.thickness = finite_range(display.thickness, 2.4, 1.0, 6.0);
        display.follow_region = finite_range(display.follow_region, 0.42, 0.25, 0.65);
        display.horizontal_anchor = finite_range(display.horizontal_anchor, 0.25, 0.10, 0.50);

        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(&song.title).size(26.0).strong());
            if !song.artist.is_empty() {
                ui.label(&song.artist);
            }
            if ui
                .button(if viewer.focus {
                    "Exit focus view"
                } else {
                    "Focus view"
                })
                .on_hover_text("Hide or restore navigation and practice panels (Escape)")
                .clicked()
            {
                viewer.focus = !viewer.focus;
                viewer.selecting_loop = false;
            }
            if viewer.focus {
                return;
            }
            let mut silent = playback.prefers_silent();
            egui::ComboBox::from_label("Playback mode")
                .selected_text(if playback.synthesized() {
                    "Synthesized playback"
                } else {
                    "Silent preview"
                })
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_value(&mut silent, false, "Synthesized playback")
                        .clicked()
                    {
                        ui.close();
                    }
                    if ui
                        .selectable_value(&mut silent, true, "Silent preview")
                        .clicked()
                    {
                        ui.close();
                    }
                });
            if silent != playback.prefers_silent() {
                self.preferences.audio.silent = silent;
                playback.use_silent(silent, Instant::now());
            }
        });
        if !viewer.focus {
            let old_track = viewer.track;
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_label("Track")
                    .selected_text(
                        song.tracks
                            .get(viewer.track)
                            .map_or("No tracks", |track| &track.name),
                    )
                    .show_ui(ui, |ui| {
                        for (index, track) in song.tracks.iter().enumerate() {
                            if ui
                                .selectable_value(&mut viewer.track, index, &track.name)
                                .clicked()
                            {
                                ui.close();
                            }
                        }
                    })
                    .response
                    .on_hover_text("Select the track shown in tablature.");
                if let Some(track) = song.tracks.get(viewer.track) {
                    instrument(ui, track);
                }
                if let Some(track) = song.tracks.get_mut(viewer.track)
                    && mix_buttons(ui, track)
                {
                    document.dirty = true;
                    playback.mix_track(viewer.track, track);
                }
                display_menu(ui, display, &mut viewer.viewport);
            });
            if old_track != viewer.track {
                viewer.viewport.selected = viewer.viewport.selected.map(|(tick, _)| (tick, None));
                viewer
                    .viewport
                    .resume_on_navigation(display.auto_follow, true);
            }
        }
        ui.separator();

        if playback.pending_setup() {
            ui.label("Preparing synthesized playback…");
        }
        if !playback.status().is_empty() {
            ui.label(playback.status());
        }
        if let Some(error) = playback.repeat_error() {
            ui.label(error);
        }
        let now = Instant::now();
        let pos = playback.position(now);
        if !viewer.focus {
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_label("Layout")
                    .selected_text(if display.mode == Mode::Wrapped {
                        "Multiline"
                    } else {
                        "Horizontal"
                    })
                    .show_ui(ui, |ui| {
                        for (mode, label) in [
                            (Mode::Wrapped, "Multiline"),
                            (Mode::Horizontal, "Horizontal"),
                        ] {
                            if ui
                                .selectable_value(&mut display.mode, mode, label)
                                .clicked()
                            {
                                ui.close();
                            }
                        }
                    })
                    .response
                    .on_hover_text("Wrap measures to fit or show them in a single scrolling row.");
                ui.add(
                    egui::Slider::new(&mut display.zoom, 0.60..=2.0)
                        .text("Zoom")
                        .custom_formatter(|value, _| format!("{:.0}%", value * 100.0)),
                )
                .on_hover_text("Change notation size. Ctrl+wheel also zooms over the score.");
                if ui.button("Reset Zoom").clicked() {
                    display.zoom = 1.0;
                }
                if ui.button("Notation Guide").clicked() {
                    viewer.guide = true;
                }
                if display.auto_follow
                    && viewer.viewport.suspended
                    && ui.button("Resume Following").clicked()
                {
                    viewer.viewport.suspended = false;
                    viewer.viewport.reveal = true;
                }
            });

            let controls_height = (ui.available_height() * 0.48).clamp(85.0, 300.0);
            egui::ScrollArea::vertical()
                .id_salt("practice_settings")
                .max_height(controls_height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let (_, tick) = playback.occurrence(now);
                    let previous_loop = (playback.bounds, playback.enabled);
                    practice_controls::loop_panel(
                        ui,
                        playback,
                        song,
                        tick.round() as _,
                        viewer.viewport.selected.map(|s| s.0),
                        &mut viewer.selecting_loop,
                        now,
                    );
                    if previous_loop != (playback.bounds, playback.enabled) {
                        viewer.viewport.suspended = false;
                        viewer.viewport.reveal = true;
                    }
                    practice_controls::click_panel(ui, playback);
                    let personal = self
                        .preferences
                        .personal
                        .entry(document.project.id)
                        .or_default();
                    if let Some(track) = practice_controls::navigation(
                        ui,
                        personal,
                        song,
                        viewer.track,
                        viewer.viewport.selected,
                        playback,
                        now,
                    ) {
                        if let Some(index) = song
                            .tracks
                            .iter()
                            .position(|candidate| Some(candidate.id) == track)
                        {
                            viewer.track = index;
                        }
                        viewer.viewport.suspended = false;
                        viewer.viewport.reveal = true;
                        viewer.viewport.selected = None;
                    }
                    if let (Some(track), Some(pos)) = (song.tracks.get(viewer.track), pos) {
                        viewer.fretboard.show(
                            ui,
                            self.session.generation,
                            track,
                            playback.timeline(),
                            pos,
                            playback.next_written_measure(now),
                        );
                    }
                });
        }

        if let (Some(track), Some(pos)) = (song.tracks.get(viewer.track), playback.position(now)) {
            if viewer.viewport.cache.interpret(
                self.session.generation,
                song,
                track,
                playback.timeline(),
            ) {
                if let Some(score) = viewer.viewport.cache.score() {
                    if score.note_count == 0 {
                        ui.label(
                            "This track has no notes. Its measure grid is available for practice.",
                        );
                    }
                    if score.unresolved > 0 {
                        ui.label(format!("{} notes have unresolved fingerings. Look for pitch labels below the strings.", score.unresolved));
                    } else if score.strings.is_empty() {
                        ui.label("Pitch and rhythm");
                    }
                }
                let range = playback
                    .enabled
                    .then(|| playback.bounds.0.zip(playback.bounds.1))
                    .flatten();
                viewer.viewport.loop_range = range;
                viewer.viewport.select_loop = viewer.selecting_loop;
                if let Some(action) =
                    viewer
                        .viewport
                        .show(ui, display, pos, playback.state() == State::Playing)
                {
                    match action {
                        viewport::Interaction::Seek(selection) => {
                            viewer.viewport.selected = Some(selection);
                            playback.seek(selection.0, now);
                            viewer
                                .viewport
                                .resume_on_navigation(display.auto_follow, true);
                        }
                        viewport::Interaction::Boundary(tick) => {
                            let bounds = match playback.bounds {
                                (Some(a), None) if a != tick => {
                                    (Some(a.min(tick)), Some(a.max(tick)))
                                }
                                _ => (Some(tick), None),
                            };
                            playback.set_bounds(bounds, true, now);
                            if bounds.1.is_some() {
                                viewer.selecting_loop = false;
                            }
                            viewer.viewport.suspended = false;
                        }
                        viewport::Interaction::Range(a, b) => {
                            playback.set_bounds((Some(a), Some(b)), true, now);
                            viewer.selecting_loop = false;
                            viewer.viewport.suspended = false;
                        }
                    }
                    ui.ctx().request_repaint();
                }
            } else {
                ui.label("This instrument has no fretted tuning. Select a fretted track to view tablature.");
            }
        } else {
            ui.label("This project has no instrument tracks.");
        }
        if playback.state() == State::Playing {
            ui.ctx().request_repaint();
        }
        if viewer.guide {
            viewer.show_guide(ui.ctx());
        }
    }
}

fn display_menu(ui: &mut Ui, display: &mut Display, viewport: &mut Viewport) {
    ui.menu_button("Display", |ui| {
        ui.label("Technique markings");
        ui.selectable_value(&mut display.techniques, Techniques::Full, "Full");
        ui.selectable_value(
            &mut display.techniques,
            Techniques::Simplified,
            "Simplified",
        );
        ui.selectable_value(&mut display.techniques, Techniques::Hidden, "Hidden");
        ui.separator();
        ui.checkbox(&mut display.rhythm, "Rhythm notation");
        ui.checkbox(&mut display.changes_only, "Tempo and meter at changes")
            .on_hover_text("Hide repeated tempo and meter labels. Wrapped systems retain their starting context.");
        ui.checkbox(&mut display.source_effects, "Unmapped source effects")
            .on_hover_text("Show FX indicators for source effects retained in the score.");
        ui.checkbox(&mut display.high_contrast, "High-contrast notation");
        ui.checkbox(&mut display.highlight_measure, "Highlight current measure");
        if ui
            .checkbox(&mut display.auto_follow, "Automatic scrolling")
            .changed()
        {
            viewport.suspended = false;
            viewport.reveal = display.auto_follow;
        }
        ui.checkbox(
            &mut display.smooth_horizontal_follow,
            "Continuous horizontal follow",
        )
        .on_hover_text(
            "Keep the playhead at its anchor. Turn off to scroll after it leaves a visible region.",
        );
        ui.add(
            egui::Slider::new(&mut display.horizontal_anchor, 0.10..=0.50)
                .text("Horizontal playhead anchor")
                .custom_formatter(|value, _| format!("{:.0}%", value * 100.0)),
        )
        .on_hover_text(
            "Position measured across the score area, starting after the fixed string labels.",
        );
        if ui.button("Reset horizontal following").clicked() {
            display.smooth_horizontal_follow = true;
            display.horizontal_anchor = 0.25;
        }
        ui.horizontal(|ui| {
            ui.label("Cursor color");
            ui.color_edit_button_srgb(&mut display.cursor);
        });
        ui.add(egui::Slider::new(&mut display.thickness, 1.0..=6.0).text("Cursor thickness"));
    });
}

fn instrument(ui: &mut Ui, track: &Track) {
    ui.label(&track.instrument.name);
    if let Some(tuning) = &track.instrument.tuning {
        let text = format!(
            "{} strings · {} frets",
            tuning.open_strings().len(),
            tuning.fret_count()
        );
        let tuning = tuning
            .open_strings()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("  ");
        ui.label(text)
            .on_hover_text(format!("Stored string order\n{tuning}"));
    }
}

fn finite_range(value: f32, fallback: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

impl FretForge {
    pub(super) fn shared_controls(&mut self, ui: &mut Ui) {
        let now = Instant::now();
        if practice_controls::controls(
            ui,
            &mut self.session.playback,
            &mut self.preferences.audio.master,
            now,
        ) {
            self.practice
                .viewport
                .resume_on_navigation(self.preferences.tablature.auto_follow, true);
            self.practice.viewport.selected = None;
        }
    }
}

impl Practice {
    pub(super) fn focus(&self) -> bool {
        self.focus
    }
    pub(super) fn workspace_changed(
        &mut self,
        previous: Option<Workspace>,
        current: Workspace,
        state: State,
        display: &Display,
    ) {
        if current == Workspace::Practice
            && previous.is_some_and(|from| from != Workspace::Practice)
        {
            self.viewport
                .resume_on_navigation(display.auto_follow, state == State::Playing);
        }
    }
    fn show_guide(&mut self, context: &egui::Context) {
        let mut open = true;
        egui::Window::new("Tablature Notation Guide").open(&mut open)
            .default_width(500.0).default_height(460.0).show(context, |ui| {
                let label = ui.label("Find a technique");
                ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("e.g. bend or palm mute")).labelled_by(label.id);
                ui.label("Numbers show frets. 0 is an open string. A ? with a pitch means no usable fingering. Arrows at a system edge continue a marking.");
                let query = self.query.trim().to_lowercase();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let mut found = false;
                    for &symbol in Symbol::ALL {
                        let (glyph, name, help) = symbol.info();
                        if !name.to_lowercase().contains(&query) && !help.to_lowercase().contains(&query)
                            && !glyph.to_lowercase().contains(&query) { continue; }
                        found = true;
                        ui.separator();
                        ui.horizontal_top(|ui| {
                            let (rect, response) = ui.allocate_exact_size(vec2(58.0, 26.0), Sense::hover());
                            let mark = Mark::new(symbol);
                            let ink: Color32 = ui.visuals().text_color();
                            paint_mark(ui.painter(), &mark, Rect::from_center_size(rect.center(), rect.size()),
                                &FontId::proportional(14.0), ink);
                            response.on_hover_text(mark.tooltip());
                            ui.vertical(|ui| { ui.strong(name); ui.label(help); });
                        });
                    }
                    if !found { ui.label("No techniques match the search."); }
                });
            });
        self.guide = open;
    }
}

#[cfg(test)]
mod tests;
