//! The single toolbar row. Narrow windows move controls into the options menu.
use eframe::egui::{
    Align, Color32, Layout, Painter, Pos2, Rect, Response, Shape, Stroke, Ui, pos2, vec2,
};
use fretforge::{
    edit::Length,
    music::{Pitch, Tuning},
};

use super::{Command, FretForge, roll, techniques};
use crate::ui::{
    design::{self, Chrome, Icon, Palette, Type, spacing, tooltips},
    tab::toolbar::{self, GAP, HIT},
};

impl FretForge {
    pub(super) fn composer_bar(
        &mut self,
        ui: &mut Ui,
        bounds: Rect,
        folded: bool,
    ) -> Option<Command> {
        let mut command = None;
        let view = self.view()?;
        let project = &self.session.document.as_ref()?.project;
        let composer = &self.session.composer;
        let current = view
            .track(project)
            .map_or(composer.length, |track| composer.current_length(track));
        let on_roll = composer.roll.on;
        let library = self.composer.library.open;
        let (undo, redo) = (composer.history.undo_label(), composer.history.redo_label());
        let editable = view.tuning(project).is_ok();
        let picks = composer.selected(project, view).is_some()
            || composer.anchor.is_some()
            || !composer.roll.picked.is_empty();
        let height = toolbar::height(ui.ctx());
        let width = ui.available_width();
        let tuning = self
            .practice_tuning_width(ui)
            .min(if folded { 84.0 } else { 190.0 });
        let fold = if folded {
            techniques::FOLDED_WIDTH + GAP
        } else {
            0.0
        };
        // Everything right of the track selector, from the widest version to the narrowest.
        let fixed = tuning + 5.0 * HIT + 40.0 + 66.0 + 2.0 * 7.0 + 10.0 * GAP + fold;
        // The roll hides the tablature layout button, which makes room for the switch back.
        // Very narrow windows have the way there in the options menu.
        let small = HIT + GAP;
        let fixed = if on_roll { fixed - 40.0 - GAP } else { fixed };
        let show_switch =
            folded && (on_roll || width >= fixed + small + 52.0 + 2.0 * GAP + HIT + 90.0);
        let fixed = if show_switch { fixed + small } else { fixed };
        let marks = 4.0 * (HIT + GAP) + 11.0;
        let lengths = 6.0 * (HIT + GAP) + 11.0;
        let words = 92.0 + 112.0 + 2.0 * GAP;
        let icons = HIT + GAP;
        let room = width - fixed - 120.0;
        let show_words = room >= marks + lengths + words + icons;
        let show_lengths = room >= marks + lengths + icons;
        let show_marks = room >= marks + 52.0 + icons;
        let used = fixed
            + if show_marks { marks } else { 0.0 }
            + if show_lengths { lengths } else { 52.0 + GAP }
            + if show_words { words } else { 0.0 }
            + icons;
        let track = (width - used).clamp(90.0, 200.0);
        let bar = ui.allocate_ui_with_layout(
            vec2(width, height),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_height(height);
                ui.spacing_mut().item_spacing.x = GAP;
                self.instrument_controls(ui, bounds, track, tuning);
                toolbar::divider(ui);
                for (label, name, icon, key, action) in [
                    ("Undo", undo, Icon::Undo, "Ctrl+Z", Command::Undo),
                    ("Redo", redo, Icon::Redo, "Ctrl+Y", Command::Redo),
                ] {
                    let help = name.map_or_else(
                        || format!("{label} ({key})"),
                        |name| format!("{label}: {} ({key})", name.to_lowercase()),
                    );
                    if ui
                        .add_enabled_ui(name.is_some(), |ui| {
                            let button = toolbar::toolbar_button(
                                ui,
                                label,
                                "",
                                Some(icon),
                                HIT,
                                false,
                                None,
                            );
                            tooltips::show(&button, help);
                            button
                        })
                        .inner
                        .clicked()
                    {
                        command = Some(action);
                    }
                }
                toolbar::divider(ui);
                ui.scope(|ui| {
                    if !editable {
                        ui.disable();
                    }
                    if show_lengths {
                        for value in 0..=Length::SHORTEST {
                            let length = Length { value, ..current };
                            if length_button(ui, length, HIT, current.value == value).clicked() {
                                command = Some(Command::Length(length));
                            }
                        }
                        toolbar::divider(ui);
                    } else {
                        let button = length_button(ui, current, 52.0, false);
                        Icon::Expand.paint(
                            ui.painter(),
                            button.rect.right_center() - vec2(10.0, 0.0),
                            13.0,
                            Palette::of(ui).secondary,
                        );
                        toolbar::popup(&button, bounds, 200.0, "Note length", |ui| {
                            for value in 0..=Length::SHORTEST {
                                let length = Length { value, ..current };
                                let name = Length {
                                    value,
                                    ..Length::default()
                                }
                                .name();
                                if design::list_row(ui, value == current.value, &name, "", &name)
                                    .clicked()
                                {
                                    command = Some(Command::Length(length));
                                    ui.close();
                                }
                            }
                        });
                    }
                    if show_marks {
                        for (mark, action) in [
                            (Glyph::Dot, Command::Dotted),
                            (Glyph::Triplet, Command::Triplet),
                            (Glyph::Rest, Command::Rest),
                            (Glyph::Tie, Command::Tie),
                        ] {
                            let selected = match mark {
                                Glyph::Dot => Some(current.dotted),
                                Glyph::Triplet => Some(current.triplet),
                                Glyph::Rest | Glyph::Tie => None,
                            };
                            if glyph_button(ui, mark, selected).clicked() {
                                command = Some(action);
                            }
                        }
                        toolbar::divider(ui);
                    }
                    if show_words {
                        for (label, width, help, action) in [
                            (
                                "Add note",
                                92.0,
                                "Add a note by name, such as E3 (N)",
                                Command::Pitch,
                            ),
                            (
                                "Add measure",
                                112.0,
                                "Add a measure after this one (Ins)",
                                Command::AddMeasure { before: false },
                            ),
                        ] {
                            let button = word_button(ui, label, width);
                            tooltips::show(&button, help);
                            if button.clicked() {
                                command = Some(action);
                            }
                        }
                    }
                    if folded && let Some(document) = &self.session.document {
                        let marks =
                            techniques::Marks::of(&self.session.composer, &document.project, view);
                        command = command.or(techniques::folded(ui, bounds, &marks));
                        if show_switch && roll::small_switch(ui, on_roll) {
                            command = Some(Command::Roll);
                        }
                    }
                    let trash = ui
                        .add_enabled_ui(picks, |ui| {
                            toolbar::icon_control(ui, "Delete notes (Del)", Icon::Trash, None)
                        })
                        .inner;
                    if trash.clicked() {
                        command = Some(Command::Delete);
                    }
                });
                let layout = if on_roll { 0.0 } else { 40.0 + GAP };
                let right = layout + 66.0 + HIT + GAP;
                ui.add_space((ui.available_width() - right - GAP).max(0.0));
                self.practice_view_controls(ui, bounds);
                let options = ui
                    .add_enabled_ui(editable, |ui| {
                        toolbar::icon_control(ui, "Composer options", Icon::More, None)
                    })
                    .inner;
                if let Some(Some(action)) =
                    toolbar::popup(&options, bounds, 290.0, "Composer options", |ui| {
                        let mut chosen = None;
                        for (index, group) in
                            options_menu(current, on_roll, library).iter().enumerate()
                        {
                            if index > 0 {
                                ui.separator();
                            }
                            for &(name, key, action) in group {
                                let label = if key.is_empty() {
                                    name.to_owned()
                                } else {
                                    format!("{name}, {key}")
                                };
                                if design::list_row(ui, false, name, key, &label).clicked() {
                                    chosen = Some(action);
                                    ui.close();
                                }
                            }
                        }
                        chosen
                    })
                {
                    command = Some(action);
                }
            },
        );
        let edge = bar.response.rect;
        ui.painter().hline(
            edge.x_range(),
            edge.bottom(),
            Stroke::new(1.0_f32, Palette::of(ui).divider),
        );
        command
    }
}

type Row = (&'static str, &'static str, Command);

/// Every command with its key, so nothing depends on the width of the window.
fn options_menu(current: Length, on_roll: bool, library: bool) -> [Vec<Row>; 6] {
    let other = if on_roll {
        "Show score"
    } else {
        "Show piano roll"
    };
    let chords = if library {
        "Hide chords & scales"
    } else {
        "Show chords & scales"
    };
    let mut groups = [
        vec![(other, "", Command::Roll), (chords, "", Command::Library)],
        vec![
            ("Add note", "N", Command::Pitch),
            ("Rest", "R", Command::Rest),
            ("Tie to previous note", "T", Command::Tie),
            ("Dotted", ".", Command::Dotted),
            ("Triplet", "/", Command::Triplet),
            ("Switch sharp or flat", "J", Command::Respell),
        ],
        vec![
            ("Shorter", "+", Command::Length(current.shorter())),
            ("Longer", "-", Command::Length(current.longer())),
        ],
        vec![
            ("Cut", "Ctrl+X", Command::Cut),
            ("Copy", "Ctrl+C", Command::Copy),
            ("Paste", "Ctrl+V", Command::Paste),
            ("Delete notes", "Del", Command::Delete),
        ],
        vec![
            (
                "Add measure after",
                "Ins",
                Command::AddMeasure { before: false },
            ),
            (
                "Add measure before",
                "",
                Command::AddMeasure { before: true },
            ),
            ("Delete measure", "", Command::DeleteMeasure),
        ],
        vec![
            ("Tempo\u{2026}", "", Command::Tempo),
            ("Time signature\u{2026}", "", Command::Meter),
            ("Key signature\u{2026}", "", Command::Key),
        ],
    ];
    if on_roll {
        // Its rows are pitches, so there is no spelling to see.
        groups[1].retain(|(_, _, command)| *command != Command::Respell);
    }
    groups
}

fn word_button(ui: &mut Ui, label: &str, width: f32) -> Response {
    let painter = ui.painter().clone();
    let idle = Palette::of(ui).card;
    design::chrome(
        ui,
        label,
        vec2(width, HIT),
        None,
        Chrome::Filled,
        |response, ink| {
            if !response.hovered() && !response.is_pointer_button_down_on() {
                painter.rect_filled(response.rect.shrink(2.0), spacing::CONTROL_RADIUS, idle);
            }
            painter.text(
                response.rect.center(),
                eframe::egui::Align2::CENTER_CENTER,
                label,
                Type::Button.font(),
                ink,
            );
        },
    )
}

fn length_button(ui: &mut Ui, length: Length, width: f32, selected: bool) -> Response {
    let painter = ui.painter().clone();
    let name = Length {
        value: length.value,
        ..Length::default()
    }
    .name();
    let label = format!("{name} note");
    let button = design::chrome(
        ui,
        &label,
        vec2(width, HIT),
        Some(selected),
        Chrome::Icon,
        |response, ink| {
            let left = response.rect.left() + 14.0;
            paint_note(
                &painter,
                pos2(left, response.rect.center().y),
                length.value,
                ink,
            );
        },
    );
    tooltips::show(&button, format!("{label}\n+ is shorter, − is longer"));
    button
}

#[derive(Clone, Copy)]
enum Glyph {
    Dot,
    Triplet,
    Rest,
    Tie,
}

fn glyph_button(ui: &mut Ui, glyph: Glyph, selected: Option<bool>) -> Response {
    let painter = ui.painter().clone();
    let (label, help) = match glyph {
        Glyph::Dot => ("Dotted", "Dotted: half as long again (.)"),
        Glyph::Triplet => ("Triplet", "Triplet: three in the time of two (/)"),
        Glyph::Rest => ("Rest", "Rest (R)"),
        Glyph::Tie => ("Tie", "Tie to the previous note (T)"),
    };
    let button = design::chrome(
        ui,
        label,
        vec2(HIT, HIT),
        selected,
        Chrome::Icon,
        |response, ink| {
            let center = response.rect.center();
            let line = Stroke::new(1.8_f32, ink);
            match glyph {
                Glyph::Dot => {
                    paint_note(&painter, center - vec2(4.0, 0.0), 2, ink);
                    painter.circle_filled(center + vec2(7.0, 6.0), 1.9, ink);
                }
                Glyph::Triplet => {
                    painter.text(
                        center,
                        eframe::egui::Align2::CENTER_CENTER,
                        "3",
                        Type::Section.font(),
                        ink,
                    );
                }
                Glyph::Rest => {
                    let points = [
                        (-2.5, -8.5),
                        (2.5, -3.0),
                        (-1.5, 1.0),
                        (3.0, 5.0),
                        (-0.5, 4.2),
                        (-1.8, 6.0),
                        (0.8, 9.0),
                    ];
                    painter.add(Shape::line(
                        points.iter().map(|&(x, y)| center + vec2(x, y)).collect(),
                        line,
                    ));
                }
                Glyph::Tie => {
                    let points = (0..=12).map(|step| {
                        let x = step as f32 / 6.0 - 1.0;
                        center + vec2(x * 10.0, 4.0 - 7.0 * x * x)
                    });
                    painter.add(Shape::line(points.collect(), line));
                }
            }
        },
    );
    tooltips::show(&button, help);
    button
}

fn paint_note(painter: &Painter, center: Pos2, value: u8, ink: Color32) {
    let head = center + vec2(0.0, 6.0);
    let tilt = -0.32_f32;
    let outline: Vec<_> = (0..20)
        .map(|step| {
            let angle = std::f32::consts::TAU * step as f32 / 20.0;
            let (x, y) = (4.5 * angle.cos(), 3.2 * angle.sin());
            head + vec2(
                x * tilt.cos() - y * tilt.sin(),
                x * tilt.sin() + y * tilt.cos(),
            )
        })
        .collect();
    let line = Stroke::new(1.5_f32, ink);
    let fill = if value < 2 { Color32::TRANSPARENT } else { ink };
    painter.add(Shape::convex_polygon(outline, fill, line));
    if value == 0 {
        return;
    }
    let stem = head + vec2(4.0, -1.0);
    let top = stem - vec2(0.0, 15.0);
    painter.line_segment([stem, top], line);
    for flag in 0..value.saturating_sub(2) {
        let start = top + vec2(0.0, 4.2 * f32::from(flag));
        painter.line_segment([start, start + vec2(5.5, 4.8)], Stroke::new(1.7_f32, ink));
    }
}

/// How a string is called. The octave is added only when two strings share a letter.
pub(super) fn string_name(tuning: &Tuning, string: u32) -> String {
    let open = tuning.open_strings();
    let Some(pitch) = open.get(string as usize) else {
        return String::new();
    };
    let class = |pitch: &Pitch| pitch.0.rem_euclid(12);
    if open
        .iter()
        .filter(|other| class(other) == class(pitch))
        .count()
        > 1
    {
        return format!("{pitch} string");
    }
    let name = pitch.to_string();
    let letter = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-');
    format!("{letter} string")
}
