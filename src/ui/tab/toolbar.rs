//! Single-row Practice controls. Popovers reuse the existing practice and recording state.
mod panels;

use std::time::Instant;

use eframe::egui::{self, Align, Align2, Layout, Rect, Response, Stroke, Ui, Vec2, pos2, vec2};
use fretforge::{audio::bank::Preset, music::Track};

use super::{
    FretForge,
    layout::{Mode, Shows},
    practice_controls, tuning,
};
use crate::ui::{
    design::{self, Icon, Palette, Type, spacing, tooltips},
    preferences::Workspace,
    projects::{TrackSettings, Transition},
    video::sync::Projection,
};

pub(super) const HIT: f32 = 32.0;
pub(super) const GAP: f32 = 4.0;
const LAYOUT_WIDTH: f32 = 40.0;
const QUICK_MIXER: &str = "Instrument volumes";

pub(super) fn height(ctx: &egui::Context) -> f32 {
    if super::super::header::compact(ctx) {
        44.0
    } else {
        54.0
    }
}

#[derive(Clone, Copy)]
enum PracticeTool {
    Loop,
    Clicks,
    Sections,
}

impl PracticeTool {
    fn label(self) -> &'static str {
        match self {
            Self::Loop => "A–B loop and training",
            Self::Clicks => "Metronome and count-in settings",
            Self::Sections => "Sections and personal bookmarks",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Loop => Icon::Loop,
            Self::Clicks => Icon::Metronome,
            Self::Sections => Icon::Sections,
        }
    }
}

impl FretForge {
    pub(super) fn practice_toolbar(
        &mut self,
        ui: &mut Ui,
        recording: Option<&Projection>,
        now: Instant,
        popup_bounds: Rect,
        dock_open: bool,
    ) -> Option<practice_controls::Navigation> {
        let compact = super::super::header::compact(ui.ctx());
        let height = height(ui.ctx());
        let bounds = popup_bounds;
        let width = ui.available_width();
        let overflow = width < 680.0;
        let sync_label = width >= 755.0;
        let sync_width = if sync_label { 72.0 } else { HIT };
        let tuning_width = self.practice_tuning_width(ui);
        let following =
            self.preferences.tablature.auto_follow && self.session.practice.viewport.suspended;
        let resume_inline = following && width >= 704.0;
        let right_width = sync_width
            + 2.0 * HIT
            + LAYOUT_WIDTH
            + 66.0
            + 5.0 * GAP
            + if resume_inline { HIT + GAP } else { 0.0 };
        // Reserve the controls on either side before truncating the track name.
        let left_width =
            3.0 * HIT + 7.0 + 6.0 * GAP + if overflow { 0.0 } else { 4.0 * (HIT + GAP) };
        let instrument_width = width - left_width - right_width;
        let tuning_width = tuning_width.min((instrument_width - 96.0).max(76.0));
        let track_width =
            (instrument_width - tuning_width).clamp(96.0, if compact { 192.0 } else { 208.0 });
        let mut navigation = None;
        let bar = ui.allocate_ui_with_layout(
            vec2(width, height),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_height(height);
                ui.spacing_mut().item_spacing.x = GAP;
                if self.session.practice.focus {
                    let start = ui.available_rect_before_wrap().min;
                    let width =
                        self.window.width() + HIT + GAP + if following { HIT + GAP } else { 0.0 };
                    ui.add_space((ui.available_width() - width).max(0.0));
                    // The page has a margin, but the window buttons belong in the corner.
                    let window = ui.ctx().content_rect();
                    let drag = Rect::from_min_max(
                        pos2(start.x, window.top()),
                        pos2(ui.cursor().left(), start.y + height),
                    );
                    if following
                        && icon_control(ui, "Resume Following", Icon::Restore, Some(true)).clicked()
                    {
                        self.resume_practice_following();
                    }
                    self.practice_focus(ui);
                    let available = self.project_commands_available();
                    let size = vec2(self.window.width(), if compact { 43.0 } else { 50.0 });
                    let corner =
                        Rect::from_min_size(pos2(window.right() - size.x, window.top()), size);
                    let place = egui::UiBuilder::new()
                        .max_rect(corner)
                        .layout(Layout::left_to_right(Align::Center));
                    let close = ui
                        .scope_builder(place, |ui| {
                            ui.set_clip_rect(window);
                            ui.add_enabled_ui(available, |ui| {
                                self.window.show(ui, size.y, drag, available)
                            })
                            .inner
                        })
                        .inner;
                    if close {
                        self.request_transition(Transition::CloseWindow, ui.ctx());
                    }
                    return;
                }

                self.instrument_controls(ui, bounds, track_width, tuning_width);
                divider(ui);
                for tool in [
                    PracticeTool::Loop,
                    PracticeTool::Clicks,
                    PracticeTool::Sections,
                ] {
                    if overflow && !matches!(tool, PracticeTool::Loop) {
                        continue;
                    }
                    let active = match tool {
                        PracticeTool::Loop => {
                            self.session.practice.selecting_loop
                                || if recording.is_some() {
                                    self.session.video.practice.active()
                                } else {
                                    self.session.playback.enabled
                                }
                        }
                        PracticeTool::Clicks => {
                            let options = self.session.playback.options;
                            if recording.is_some() {
                                self.session.video.practice.settings.count_in > 0
                            } else {
                                options.count_length() > 0
                                    || self.session.playback.synthesized() && options.metronome
                            }
                        }
                        PracticeTool::Sections => false,
                    };
                    let button = icon_control(ui, tool.label(), tool.icon(), Some(active));
                    if let Some(result) = popup(&button, bounds, 360.0, tool.label(), |ui| {
                        self.practice_tool(ui, tool, recording, now)
                    })
                    .flatten()
                    {
                        navigation = Some(result);
                    }
                }
                if !overflow {
                    self.practice_fretboard_button(ui);
                    let mixer = icon_control(ui, QUICK_MIXER, Icon::Mixer, None);
                    popup(&mixer, bounds, 320.0, QUICK_MIXER, |ui| {
                        self.quick_mixer(ui)
                    });
                }
                ui.add_space((ui.available_width() - right_width).max(0.0));

                if resume_inline
                    && icon_control(ui, "Resume Following", Icon::Restore, Some(true)).clicked()
                {
                    self.resume_practice_following();
                }
                let sync = toolbar_button(
                    ui,
                    "Sync",
                    if sync_label { "Sync" } else { "" },
                    Some(Icon::Sync),
                    sync_width,
                    false,
                    Some(recording.is_some() || self.session.video.assisted.active()),
                );
                tooltips::show(&sync, "Sync · recording, alignment and Reference Synth");
                if sync.clicked() {
                    if dock_open && !self.reference.active() {
                        self.session
                            .video
                            .toggle_practice_sync(&mut self.preferences.video_dock, ui.ctx());
                    } else {
                        self.open_practice_sync(ui.ctx());
                    }
                }
                self.practice_view_controls(ui, bounds);
                self.practice_focus(ui);
                let options = icon_control(ui, "Practice options", Icon::More, None);
                if let Some(result) = popup(&options, bounds, 330.0, "Practice options", |ui| {
                    self.practice_options(ui, overflow, following && !resume_inline, recording, now)
                })
                .flatten()
                {
                    navigation = Some(result);
                }
            },
        );
        let edge = bar.response.rect;
        ui.painter().hline(
            edge.x_range(),
            edge.bottom(),
            Stroke::new(1.0_f32, Palette::of(ui).divider),
        );
        navigation
    }

    pub(super) fn practice_tuning_width(&self, ui: &Ui) -> f32 {
        let Some(document) = &self.session.document else {
            return 0.0;
        };
        let tracks = &document.project.song.tracks;
        let index = self
            .session
            .practice
            .track
            .min(tracks.len().saturating_sub(1));
        let Some(track) = tracks.get(index) else {
            return 0.0;
        };
        if Preset::for_track(track, self.preferences.audio.default_guitar).bank == 128 {
            return 0.0;
        }
        let active = tuning::selected(
            &document.project.arrangements,
            &self.session.personal.arrangements,
            track.id,
        );
        let (caption, _) = tuning_selector(
            track,
            active,
            self.session
                .practice
                .tuning
                .preview(track)
                .filter(|_| self.preferences.workspace == Workspace::Practice),
        );
        ui.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(caption, Type::Button.font(), egui::Color32::WHITE)
                .size()
                .x
                .ceil()
                + 30.0
        })
    }

    pub(super) fn instrument_controls(
        &mut self,
        ui: &mut Ui,
        bounds: Rect,
        width: f32,
        tuning_width: f32,
    ) {
        let viewer = &mut self.session.practice;
        let Some(document) = &mut self.session.document else {
            return;
        };
        let tracks = &document.project.song.tracks;
        viewer.track = viewer.track.min(tracks.len().saturating_sub(1));
        let Some(current) = tracks.get(viewer.track) else {
            ui.weak("No tracks");
            return;
        };
        let program = self.preferences.audio.default_guitar;
        let icon = track_icon(current, program);
        let label = format!("Track · {}", track_name(current));
        let button = toolbar_button(
            ui,
            &label,
            track_name(current),
            Some(icon),
            width,
            true,
            None,
        );
        tooltips::show(
            &button,
            format!(
                "Select track · {}\n{}",
                track_name(current),
                current.instrument.name
            ),
        );
        let starting_track = viewer.track;
        popup(&button, bounds, 312.0, "Tracks", |ui| {
            for (index, track) in tracks.iter().enumerate() {
                let active = tuning::selected(
                    &document.project.arrangements,
                    &self.session.personal.arrangements,
                    track.id,
                );
                let pitches = active
                    .map(|a| &a.tuning)
                    .or(track.instrument.tuning.as_ref());
                let details = pitches.map_or_else(
                    || track.instrument.name.clone(),
                    |t| {
                        // Every recorded part has strings, so what tells them apart is the sound.
                        let instrument = if track.performance.is_some() {
                            track.instrument.name.clone()
                        } else {
                            crate::ui::design::count(t.open_strings().len(), "string")
                        };
                        format!("{instrument} · {}", tuning::tuning_name(t))
                    },
                );
                let mix = mix_state(track);
                let entry = format!("{}  ·  {details}{mix}", track_name(track));
                let choice = toolbar_button(
                    ui,
                    &entry,
                    &entry,
                    Some(track_icon(track, program)),
                    ui.available_width(),
                    false,
                    Some(viewer.track == index),
                );
                tooltips::show(&choice, entry);
                if choice.clicked() {
                    viewer.track = index;
                    ui.close();
                }
            }
        });
        if starting_track != viewer.track {
            viewer.viewport.selected = viewer.viewport.selected.map(|(tick, _)| (tick, None));
            viewer
                .viewport
                .resume_on_navigation(self.preferences.tablature.auto_follow, true);
        }

        let track = &mut document.project.song.tracks[viewer.track];
        if Preset::for_track(track, program).bank != 128 {
            let choices = &self.session.personal.arrangements;
            let active = tuning::selected(&document.project.arrangements, choices, track.id);
            // Only the score in Practice shows a preview.
            let preview = viewer
                .tuning
                .preview(track)
                .filter(|_| self.preferences.workspace == Workspace::Practice);
            let visual = preview.or(active);
            let (caption, label) = tuning_selector(track, active, preview);
            let button = toolbar_button(ui, &label, &caption, None, tuning_width, true, None);
            let details = tuning::tuning_details(
                track,
                visual,
                viewer.viewport.cache.unresolved_for(
                    track.id,
                    self.session.generation.wrapping_add(viewer.tuning.revision),
                ),
            );
            let action = if visual.is_none() && track.instrument.tuning.is_none() {
                "Convert to guitar tab"
            } else {
                "Change instrument and tuning"
            };
            tooltips::show(&button, format!("{details}\n{action}"));
            if button.clicked() {
                viewer
                    .tuning
                    .open(track, active, self.preferences.practice_instrument.as_ref());
            }
        }
        let before = TrackSettings::read(track);
        mix_toggle(ui, "M", "Mute", &mut track.mixer.muted);
        mix_toggle(ui, "S", "Solo", &mut track.mixer.solo);
        if document
            .changes
            .record_track(&mut document.revision, track, before)
        {
            self.session.playback.mix_track(viewer.track, track);
        }
    }

    fn practice_focus(&mut self, ui: &mut Ui) {
        let viewer = &mut self.session.practice;
        let label = if viewer.focus {
            "Exit Focus view"
        } else {
            "Focus view"
        };
        let response = toolbar_button(
            ui,
            label,
            "",
            Some(Icon::Focus),
            HIT,
            false,
            Some(viewer.focus),
        );
        tooltips::show(
            &response,
            if viewer.focus {
                "Exit Focus view (Esc)"
            } else {
                "Focus view · hide application navigation"
            },
        );
        if response.clicked() {
            viewer.focus = !viewer.focus;
            viewer.selecting_loop = false;
            viewer
                .viewport
                .follow_view_change(self.preferences.tablature.auto_follow);
        }
    }

    fn practice_fretboard_button(&mut self, ui: &mut Ui) {
        let open = &mut self.session.practice.show_fretboard;
        if icon_control(ui, "Fretboard", Icon::Fretboard, Some(*open)).clicked() {
            *open = !*open;
        }
    }

    fn resume_practice_following(&mut self) {
        self.session.practice.viewport.suspended = false;
        self.session.practice.viewport.reveal = true;
    }

    pub(super) fn practice_view_controls(&mut self, ui: &mut Ui, bounds: Rect) {
        let tablature_hidden = self.roll_shown();
        let fretted = self.tablature_has_staff();
        let display = &mut self.preferences.tablature;
        // The piano roll always runs in one line.
        if !tablature_hidden {
            let previous = (display.mode, display.shows);
            let shows = [
                (Shows::Tablature, "Tablature"),
                (Shows::Both, "Tablature and notation"),
                (Shows::Notation, "Notation only"),
            ];
            let modes = [(Mode::Wrapped, "Wrapped"), (Mode::Horizontal, "Horizontal")];
            let shown = shows.iter().find(|(show, _)| *show == display.shows);
            let mode = modes.iter().find(|(mode, _)| *mode == display.mode);
            let caption = format!(
                "{} \u{b7} {}",
                shown
                    .filter(|_| fretted)
                    .map_or("Tablature", |(_, name)| name),
                mode.map_or("", |(_, name)| name).to_lowercase()
            );
            let layout = toolbar_button(
                ui,
                "Score view",
                "",
                Some(Icon::Panel),
                LAYOUT_WIDTH,
                true,
                None,
            );
            tooltips::show(&layout, format!("Score view · {caption}"));
            popup(&layout, bounds, 230.0, "Score shows", |ui| {
                ui.add_enabled_ui(fretted, |ui| {
                    for (show, label) in shows {
                        if crate::ui::design::option(ui, &mut display.shows, show, label).clicked()
                        {
                            ui.close();
                        }
                    }
                });
                if !fretted {
                    ui.label(Type::Secondary.text("Notation needs a part with strings."));
                }
                ui.separator();
                ui.label(Type::Section.text("Layout"));
                for (mode, label) in modes {
                    if crate::ui::design::option(ui, &mut display.mode, mode, label).clicked() {
                        ui.close();
                    }
                }
            });
            if (display.mode, display.shows) != previous {
                self.session
                    .practice
                    .viewport
                    .follow_view_change(display.auto_follow);
            }
        }
        let percentage = format!("{:.0}%", display.zoom * 100.0);
        let button = toolbar_button(ui, "Notation zoom", &percentage, None, 66.0, true, None);
        tooltips::show(
            &button,
            format!("Notation zoom · {percentage}\nCtrl+wheel also zooms over the score."),
        );
        popup(&button, bounds, 250.0, "Notation zoom", |ui| {
            design::slider(
                ui,
                "Zoom",
                &mut display.zoom,
                0.60..=2.0,
                design::Unit::Fraction,
            );
            if ui.button("Reset Zoom").clicked() {
                display.zoom = 1.0;
            }
        });
    }
}

fn tuning_selector(
    track: &Track,
    active: Option<&fretforge::project::Arrangement>,
    preview: Option<&fretforge::project::Arrangement>,
) -> (String, String) {
    let pitches = preview
        .or(active)
        .map(|a| &a.tuning)
        .or(track.instrument.tuning.as_ref());
    let tuning = tuning::tuning_caption(pitches);
    let label = format!("Tuning · {tuning}");
    let caption = if preview.is_some() {
        format!("Preview · {tuning}")
    } else {
        tuning
    };
    (caption, label)
}

fn track_name(track: &Track) -> &str {
    if track.name.trim().is_empty() {
        &track.instrument.name
    } else {
        &track.name
    }
}

fn mix_state(track: &Track) -> &'static str {
    match (track.mixer.muted, track.mixer.solo) {
        (true, true) => " · Muted · Solo",
        (true, false) => " · Muted",
        (false, true) => " · Solo",
        (false, false) => "",
    }
}

fn track_icon(track: &Track, guitar: u8) -> Icon {
    let preset = Preset::for_track(track, guitar);
    if preset.bank == 128 {
        Icon::Metronome
    } else if track.instrument.tuning.is_some() {
        Icon::Guitar
    } else if preset.program < 8 {
        Icon::Composer
    } else {
        Icon::Project
    }
}

fn mix_toggle(ui: &mut Ui, glyph: &str, name: &str, value: &mut bool) {
    let state = if *value { "on" } else { "off" };
    let response = toolbar_button(
        ui,
        &format!("{name} selected track · {state}"),
        glyph,
        None,
        HIT,
        false,
        Some(*value),
    );
    tooltips::show(&response, format!("{glyph} — {name} selected track"));
    if response.clicked() {
        *value = !*value;
    }
}

pub(super) fn divider(ui: &mut Ui) {
    let (_, rect) = ui.allocate_space(vec2(7.0, 22.0));
    ui.painter().vline(
        rect.center().x,
        rect.y_range(),
        Stroke::new(1.0_f32, Palette::of(ui).divider),
    );
}

pub(super) fn icon_control(
    ui: &mut Ui,
    label: &str,
    icon: Icon,
    selected: Option<bool>,
) -> Response {
    let button = toolbar_button(ui, label, "", Some(icon), HIT, false, selected);
    tooltips::show(&button, label);
    button
}

pub(super) fn toolbar_button(
    ui: &mut Ui,
    label: &str,
    caption: &str,
    icon: Option<Icon>,
    width: f32,
    chevron: bool,
    selected: Option<bool>,
) -> Response {
    let paint = ui.painter().clone();
    let left = if icon.is_some() { 28.0 } else { 8.0 };
    let surface = (icon.is_some() && chevron && !caption.is_empty())
        || (icon.is_none() && !chevron && width == HIT);
    let idle_fill = Palette::of(ui).card;
    let centered = !chevron && icon.is_none() && width == HIT;
    let galley = (!caption.is_empty()).then(|| {
        egui::WidgetText::from(Type::Button.text(caption)).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            (width - left - if chevron { 20.0 } else { 4.0 }).max(1.0),
            egui::TextStyle::Button,
        )
    });
    let kind = if surface {
        design::Chrome::Filled
    } else if icon.is_some() {
        design::Chrome::Icon
    } else {
        design::Chrome::Text
    };
    design::chrome(ui, label, vec2(width, HIT), selected, kind, |r, ink| {
        let rect = r.rect;
        if surface && selected != Some(true) && !r.hovered() && !r.is_pointer_button_down_on() {
            paint.rect_filled(rect.shrink(2.0), spacing::CONTROL_RADIUS, idle_fill);
        }
        if let Some(icon) = icon {
            let center = if galley.is_some() || chevron {
                rect.left_center() + vec2(13.0, 0.0)
            } else {
                rect.center()
            };
            icon.paint(&paint, center, spacing::ICON, ink);
        }
        if chevron {
            Icon::Expand.paint(&paint, rect.right_center() - vec2(10.0, 0.0), 13.0, ink);
        }
        if let Some(text) = galley {
            let text_rect = if centered {
                Align2::CENTER_CENTER.anchor_size(rect.center(), text.size())
            } else {
                Rect::from_min_size(
                    rect.left_center() + vec2(left, -text.size().y / 2.0),
                    text.size(),
                )
            };
            paint.galley(text_rect.min, text, ink);
        }
    })
}

/// Anchor within the central pane so the WebView child cannot cover a command.
pub(super) fn popup<R>(
    button: &Response,
    bounds: Rect,
    width: f32,
    heading: &str,
    add: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let width = width.min((bounds.width() - 16.0).max(80.0));
    let x = button.rect.left().clamp(
        bounds.left(),
        (bounds.right() - width - 16.0).max(bounds.left()),
    );
    let y = button.rect.bottom() + 5.0;
    let height = (bounds.bottom() - y - 16.0).max(54.0);
    egui::Popup::menu(button)
        .anchor(Rect::from_min_size(pos2(x, y), Vec2::ZERO))
        .align(egui::RectAlign::BOTTOM_START)
        .align_alternatives(&[])
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(width)
        .show(|ui| {
            ui.set_min_width(width);
            ui.set_max_height(height);
            ui.label(Type::Section.text(heading));
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height((height - 30.0).max(28.0))
                .auto_shrink([false, true])
                .show(ui, add)
                .inner
        })
        .map(|r| r.inner)
}
