//! Interactive preview using the same native widget styles as the app.

use eframe::egui::{self, Context, Ui, vec2};

use super::{
    Action, Icon, Palette, Status, Type, action, badge, dark_light, dirty_dot, icon_button, motion,
    numeric, search, segments, spacing, switch,
};
use crate::ui::preferences::Theme;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Overview,
    Typography,
    Controls,
}

#[derive(Default)]
pub(in crate::ui) struct Showcase {
    pub open: bool,
    page: Page,
    switch: bool,
    checked: bool,
    favorite: bool,
    volume: f32,
    input: String,
    search: String,
    numeric: f64,
    alternative: bool,
    tab: usize,
    dialog: bool,
}

impl Showcase {
    pub fn show(
        &mut self,
        ctx: &Context,
        theme: &mut Theme,
        look: super::Look,
        reduced_motion: bool,
    ) {
        if !self.open {
            return;
        }
        let mut open = self.open;
        let mut dismiss = false;
        let previous = *theme;
        egui::Window::new("Design system showcase")
            .open(&mut open)
            .default_pos([208.0, 110.0])
            .default_size([680.0, 600.0])
            .fade_in(!reduced_motion)
            .fade_out(!reduced_motion)
            .vscroll(true)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    segments(
                        ui,
                        &mut self.page,
                        &[
                            (Page::Overview, "Overview"),
                            (Page::Typography, "Typography and icons"),
                            (Page::Controls, "Components"),
                        ],
                    );
                    ui.separator();
                    dark_light(ui, theme);
                    dismiss = icon_button(
                        ui,
                        Icon::Close,
                        "Close showcase",
                        "Close design system showcase",
                        spacing::COMPACT_CONTROL,
                        None,
                    )
                    .clicked();
                });
                ui.separator();
                match self.page {
                    Page::Overview => self.overview(ui),
                    Page::Typography => typography(ui),
                    Page::Controls => self.controls(ui),
                }
            });
        self.open = open && !dismiss;
        if previous != *theme {
            super::apply(ctx, *theme, look, reduced_motion);
        }
        if self.open && self.dialog {
            egui::Modal::new(egui::Id::new("design_preview_dialog")).show(ctx, |ui| {
                ui.label(Type::Dialog.text("Discard preview changes?"));
                ui.label("This resets the showcase controls.");
                ui.horizontal(|ui| {
                    if action(ui, "Cancel", Action::Secondary).clicked() {
                        self.dialog = false;
                    }
                    if action(ui, "Discard preview changes", Action::Destructive).clicked() {
                        *self = Self {
                            open: true,
                            page: Page::Controls,
                            ..Self::default()
                        };
                    }
                });
            });
        }
    }

    fn overview(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(
                vec2(spacing::SECTION, spacing::SECTION),
                egui::Sense::hover(),
            );
            super::brand(ui.painter(), rect.center(), spacing::XL, p.accent);
            ui.label(Type::Brand.text("FretForge"));
        });
        ui.label(Type::Workspace.text("Desktop design system"));
        ui.horizontal_wrapped(|ui| {
            let _ = action(ui, "Primary action", Action::Primary);
            let _ = action(ui, "Secondary action", Action::Secondary);
            if action(ui, "Preview confirmation", Action::Ghost).clicked() {
                self.dialog = true;
            }
        });
        ui.add_space(spacing::MEDIUM);
        ui.label(Type::Section.text("Semantic colors"));
        egui::Grid::new("design_swatches")
            .num_columns(3)
            .spacing([spacing::LARGE, spacing::SMALL])
            .show(ui, |ui| {
                for (i, (name, color)) in [
                    ("Canvas", p.canvas),
                    ("Panel", p.panel),
                    ("Card", p.card),
                    ("Raised", p.raised),
                    ("Divider", p.divider),
                    ("Control border", p.border),
                    ("Lavender", p.accent),
                    ("Primary", p.primary),
                    ("Selection", p.selected),
                    ("Playback", p.playback),
                    ("Sync selection", p.sync),
                    ("Marker", p.marker),
                    ("Recording cue", p.recording),
                    ("Staff", p.staff),
                    ("Error", p.error),
                ]
                .into_iter()
                .enumerate()
                {
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(
                            vec2(spacing::XL, spacing::LARGE),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect(
                            rect,
                            spacing::SMALL_RADIUS,
                            color,
                            egui::Stroke::new(1.0_f32, p.border),
                            egui::StrokeKind::Inside,
                        );
                        ui.label(name);
                    });
                    if i % 3 == 2 {
                        ui.end_row();
                    }
                }
            });
        ui.add_space(spacing::MEDIUM);
        ui.label(Type::Section.text("Project tabs"));
        ui.horizontal_wrapped(|ui| {
            for (i, title) in ["Copper Switchyard", "Harbor Signal"]
                .into_iter()
                .enumerate()
            {
                let selected = self.tab == i;
                let state = if i == 1 { ", unsaved changes" } else { "" };
                let (rect, response) =
                    ui.allocate_exact_size(vec2(158.0, spacing::CONTROL), egui::Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        true,
                        selected,
                        format!("{title}{state}"),
                    )
                });
                let paint = ui.painter();
                super::controls::tab_surface(
                    paint,
                    rect,
                    p,
                    selected,
                    response.hovered(),
                    response.has_focus(),
                );
                Icon::Project.paint(
                    paint,
                    rect.left_center() + vec2(13.0, 0.0),
                    spacing::ICON_SMALL,
                    p.accent,
                );
                paint.text(
                    rect.left_center() + vec2(26.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    title,
                    Type::Tab.font(),
                    p.text,
                );
                if i == 1 {
                    dirty_dot(ui, paint, rect.right_center() - vec2(spacing::MEDIUM, 0.0));
                }
                super::tooltips::show(&response, format!("{title}{state}"));
                if response.clicked() {
                    self.tab = i;
                }
            }
        });
    }

    fn controls(&mut self, ui: &mut Ui) {
        ui.label(Type::Section.text("Buttons and states"));
        ui.horizontal_wrapped(|ui| {
            let _ = action(ui, "Primary", Action::Primary);
            let _ = action(ui, "Secondary", Action::Secondary);
            let _ = action(ui, "Ghost", Action::Ghost);
            if action(ui, "Preview confirmation", Action::Destructive).clicked() {
                self.dialog = true;
            }
            ui.add_enabled_ui(false, |ui| action(ui, "Disabled", Action::Secondary));
        });
        ui.horizontal_wrapped(|ui| {
            let _ = icon_button(
                ui,
                Icon::Play,
                "Preview Play",
                "Play or pause (Space)",
                spacing::CONTROL,
                None,
            );
            if icon_button(
                ui,
                Icon::Bookmark,
                "Favorite",
                "Toggle favorite (preview)",
                spacing::CONTROL,
                Some(self.favorite),
            )
            .clicked()
            {
                self.favorite = !self.favorite;
            }
            ui.add_enabled_ui(false, |ui| {
                icon_button(
                    ui,
                    Icon::Video,
                    "Restore recording",
                    "Restore recording • Choose a recording first",
                    spacing::CONTROL,
                    None,
                )
            });
        });
        ui.separator();
        ui.label(Type::Section.text("Inputs"));
        ui.horizontal_wrapped(|ui| {
            switch(
                ui,
                &mut self.switch,
                "Automatic following",
                "Follow the current measure (preview)",
            );
            super::controls::checkbox(ui, &mut self.checked, "Show bar numbers");
        });
        ui.horizontal_wrapped(|ui| {
            super::slider(
                ui,
                "Volume",
                &mut self.volume,
                0.0..=100.0,
                super::Unit::Percent,
            );
            let label = ui.label("Offset");
            ui.add(numeric(&mut self.numeric).speed(0.1).suffix(" ms"))
                .labelled_by(label.id);
        });
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("Layout");
            egui::ComboBox::from_id_salt("layout")
                .selected_text(if self.alternative {
                    "Horizontal"
                } else {
                    "Wrapped"
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.alternative, false, "Wrapped");
                    ui.selectable_value(&mut self.alternative, true, "Horizontal");
                })
                .response
                .labelled_by(label.id);
            let label = ui.label("Search");
            ui.add(search(&mut self.search, "Song or artist").desired_width(132.0))
                .labelled_by(label.id);
            let label = ui.label("Title");
            ui.add(super::controls::text_field(&mut self.input).desired_width(116.0))
                .labelled_by(label.id);
        });
        ui.separator();
        ui.label(Type::Section.text("Status"));
        ui.horizontal_wrapped(|ui| {
            badge(ui, Status::Success, "Ready");
            badge(ui, Status::Information, "Information");
            badge(ui, Status::Warning, "Warning");
            badge(ui, Status::Error, "Unavailable");
        });
        ui.weak(format!(
            "Tooltip {} ms • Hover {} ms • Press {} ms • Future sidebar {} ms • Note release {} ms",
            ms(motion::TOOLTIP_DELAY),
            ms(motion::HOVER),
            ms(motion::PRESS),
            ms(motion::SIDEBAR),
            ms(motion::NOTE_RELEASE),
        ));
    }
}

fn ms(seconds: f32) -> u32 {
    (seconds * 1000.0).round() as u32
}

fn typography(ui: &mut Ui) {
    ui.label(Type::Brand.text("FretForge"));
    ui.label(Type::Workspace.text("Workspace title"));
    ui.label(Type::Dialog.text("Dialog title"));
    ui.label(Type::Section.text("Section heading"));
    ui.label(Type::Body.text("Étude d’Alba  ·  Γειά  ·  Музыка  ·  日本語の練習"));
    ui.label(Type::Secondary.text("‘A’ and “B”  ·  C♯ E♭  ·  ¼ ½ ¾  ·  𝅝 𝅗𝅥 ♩ ♪ 𝄽  ·  ← → ± × ≤ ≥"));
    ui.label(Type::Numeric.text("00:54.307 / 02:31.500"));
    ui.label(Type::Notation.text("P.M.  12  7  0   let ring"));
    ui.separator();
    ui.label(Type::Section.text("Navigation and playback icons"));
    ui.horizontal_wrapped(|ui| {
        for (icon, label) in [
            (Icon::House, "Home"),
            (Icon::Library, "Library"),
            (Icon::Community, "People"),
            (Icon::Guitar, "Guitar"),
            (Icon::Composer, "Edit"),
            (Icon::Mixer, "Mixer"),
            (Icon::Sync, "Sync"),
            (Icon::Settings, "Setup"),
            (Icon::Play, "Play"),
            (Icon::Pause, "Pause"),
            (Icon::Stop, "Stop"),
            (Icon::Previous, "Prior"),
            (Icon::Next, "Next"),
            (Icon::Back, "Back"),
            (Icon::Forward, "Fwd"),
            (Icon::Loop, "Loop"),
            (Icon::Training, "Train"),
            (Icon::Metronome, "Click"),
            (Icon::CountIn, "Count"),
            (Icon::New, "New"),
            (Icon::Open, "Open"),
            (Icon::Save, "Save"),
            (Icon::Import, "Import"),
            (Icon::Search, "Find"),
            (Icon::Speed, "Speed"),
            (Icon::Volume, "Gain"),
            (Icon::Mute, "Mute"),
            (Icon::Sections, "Part"),
            (Icon::Fretboard, "Board"),
            (Icon::Tuning, "Tune"),
            (Icon::Restore, "Restore"),
            (Icon::Sun, "Light"),
            (Icon::Moon, "Dark"),
            (Icon::Zoom, "Zoom"),
            (Icon::Focus, "Focus"),
            (Icon::Expand, "More"),
            (Icon::Collapse, "Less"),
            (Icon::Left, "Left"),
            (Icon::Right, "Right"),
            (Icon::Panel, "Panel"),
            (Icon::Score, "Score"),
            (Icon::More, "Menu"),
        ] {
            super::controls::icon_sample(ui, icon, label, spacing::ICON_PROMINENT);
        }
    });
}
