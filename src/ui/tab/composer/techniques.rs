//! The techniques row below the toolbar. Narrow windows fold it into one button.
use eframe::egui::{
    Align, Color32, Layout, Painter, Pos2, Rect, Response, Shape, Stroke, Ui, vec2,
};
use fretforge::{
    edit::{self, Bend, BendShape, Technique as T, View},
    music::{Direction, HarmonicKind, Note, VibratoWidth},
    project::Project,
};

use super::{Command, Composer, FretForge, library, notes, roll};
use crate::ui::{
    design::{self, Chrome, Icon, Palette, Type, tooltips},
    tab::toolbar::{self, GAP, HIT},
};

const HEIGHT: f32 = 38.0;
const TEMPO: f32 = 88.0;
pub(super) const FOLDED_WIDTH: f32 = 102.0;

#[derive(Clone, Copy)]
enum Glyph {
    Legato,
    Slide,
    Bend,
    Vibrato,
    PalmMute,
    LetRing,
    Dead,
    Harmonic,
    More,
}

#[derive(Clone, Copy, PartialEq)]
enum Menu {
    Slide,
    Bend,
    Vibrato,
    Harmonic,
    More,
}

/// What a button in the row does.
#[derive(Clone, Copy)]
enum Act {
    Toggle(T),
    Open(Menu),
    /// Starts a new group.
    Divider,
}

const ROW: [(&str, Glyph, &str, Act); 11] = [
    (
        "Hammer / pull",
        Glyph::Legato,
        "Hammer-on or pull-off to the next note on this string (H)",
        Act::Toggle(T::Legato),
    ),
    ("Slide", Glyph::Slide, "Slides (S)", Act::Open(Menu::Slide)),
    ("Bend", Glyph::Bend, "Bends (B)", Act::Open(Menu::Bend)),
    (
        "Vibrato",
        Glyph::Vibrato,
        "Vibrato (V)",
        Act::Open(Menu::Vibrato),
    ),
    ("", Glyph::More, "", Act::Divider),
    (
        "Palm mute",
        Glyph::PalmMute,
        "Palm mute (P)",
        Act::Toggle(T::PalmMute),
    ),
    (
        "Let ring",
        Glyph::LetRing,
        "Let ring (I)",
        Act::Toggle(T::LetRing),
    ),
    ("Dead", Glyph::Dead, "Dead note (X)", Act::Toggle(T::Dead)),
    ("", Glyph::More, "", Act::Divider),
    (
        "Harmonic",
        Glyph::Harmonic,
        "Harmonics (Y)",
        Act::Open(Menu::Harmonic),
    ),
    (
        "More",
        Glyph::More,
        "More techniques",
        Act::Open(Menu::More),
    ),
];

const DIVIDER: f32 = 7.0;

fn button_width(ui: &Ui, label: &str, menu: bool) -> f32 {
    let text = ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(label.into(), Type::Button.font(), Color32::WHITE)
            .size()
            .x
    });
    (text + 36.0 + if menu { 16.0 } else { 0.0 }).ceil()
}

fn row_width(ui: &Ui) -> f32 {
    ROW.iter()
        .map(|(label, _, _, act)| match act {
            Act::Divider => DIVIDER + GAP,
            Act::Toggle(_) => button_width(ui, label, false) + GAP,
            Act::Open(_) => button_width(ui, label, true) + GAP,
        })
        .sum()
}

/// Whether the whole row fits, with at least the small switch.
pub(super) fn row_fits(ui: &Ui) -> bool {
    row_width(ui) + roll::SMALL_WIDTH <= ui.available_width()
}

/// The techniques that the selected notes have in common.
pub(super) struct Marks<'a> {
    /// First and last part of each note. They differ for tied notes on the piano roll.
    notes: Vec<(&'a Note, &'a Note)>,
    /// Whether the selected note has a grace note, and whether that is played on the beat.
    grace: Option<bool>,
}

impl<'a> Marks<'a> {
    pub fn of(composer: &Composer, project: &'a Project, view: View) -> Self {
        let track = view.track(project).ok();
        let notes: Vec<_> = if composer.roll.on {
            composer.picked_notes(project, view)
        } else if composer.anchor.is_some() {
            let (from, to) = composer.range();
            track.map_or_else(Vec::new, |track| {
                track
                    .events
                    .iter()
                    .filter(|event| {
                        (from..=to).contains(&edit::Place::new(event.measure, event.offset_ticks))
                    })
                    .flat_map(notes)
                    .map(|note| (note, note))
                    .collect()
            })
        } else {
            let note = composer.selected(project, view);
            note.map(|note| (note, note)).into_iter().collect()
        };
        let grace = match notes.as_slice() {
            [(note, _)] if composer.roll.on || composer.anchor.is_none() => track
                .and_then(|track| edit::grace(track, note.id))
                .map(|(_, on_beat)| on_beat),
            _ => None,
        };
        Self { notes, grace }
    }

    pub fn has(&self, technique: T) -> bool {
        !self.notes.is_empty()
            && self.notes.iter().all(|(first, last)| {
                edit::has(if technique.leaves() { last } else { first }, technique)
            })
    }

    fn bend(&self) -> Option<Bend> {
        let first = edit::bend(self.notes.first()?.0)?;
        self.notes
            .iter()
            .all(|(note, _)| edit::bend(note) == Some(first))
            .then_some(first)
    }

    pub fn bent(&self) -> bool {
        self.has(T::Bend(None))
    }

    pub fn grace(&self) -> Option<bool> {
        self.grace
    }

    fn any(&self, menu: Menu) -> bool {
        match menu {
            Menu::Bend => self.bent(),
            Menu::More => {
                self.grace.is_some()
                    || MORE.iter().any(|(_, _, technique)| self.has(*technique))
                    || self.has(T::Dip)
                    || self.has(T::DiveBomb)
            }
            Menu::Slide => SLIDES.iter().any(|(_, _, technique)| self.has(*technique)),
            Menu::Vibrato => VIBRATOS
                .iter()
                .any(|(_, _, technique)| self.has(*technique)),
            Menu::Harmonic => HARMONICS
                .iter()
                .any(|(_, _, technique)| self.has(*technique)),
        }
    }
}

type Row = (&'static str, &'static str, T);

const SLIDES: [Row; 6] = [
    ("To next note", "S", T::Slide { picked: false }),
    (
        "To next note, picked again",
        "Shift+S",
        T::Slide { picked: true },
    ),
    ("In from below", "", T::SlideIn(Direction::Up)),
    ("In from above", "", T::SlideIn(Direction::Down)),
    ("Out upward", "", T::SlideOut(Direction::Up)),
    ("Out downward", "", T::SlideOut(Direction::Down)),
];
const VIBRATOS: [Row; 2] = [
    ("Narrow", "V", T::Vibrato(VibratoWidth::Narrow)),
    ("Wide", "Shift+V", T::Vibrato(VibratoWidth::Wide)),
];
const HARMONICS: [Row; 4] = [
    ("Natural", "Y", T::Harmonic(HarmonicKind::Natural)),
    ("Pinch", "", T::Harmonic(HarmonicKind::Pinch)),
    ("Artificial", "", T::Harmonic(HarmonicKind::Artificial)),
    ("Tapped", "", T::Harmonic(HarmonicKind::Tapped)),
];
const MORE: [Row; 5] = [
    ("Ghost note", "O", T::Ghost),
    ("Accent", ";", T::Accent),
    ("Staccato", "!", T::Staccato),
    ("Tremolo picking", "", T::TremoloPicking),
    ("Tapping", "No sound change", T::Tapping),
];

fn row(ui: &mut Ui, selected: bool, title: &str, key: &str) -> bool {
    let label = if key.is_empty() {
        title.to_owned()
    } else {
        format!("{title}, {key}")
    };
    design::list_row(ui, selected, title, key, &label).clicked()
}

fn rows(ui: &mut Ui, marks: &Marks<'_>, list: &[Row]) -> Option<Command> {
    let mut chosen = None;
    for &(title, key, technique) in list {
        if row(ui, marks.has(technique), title, key) {
            chosen = Some(Command::Technique(technique));
            ui.close();
        }
    }
    chosen
}

fn caption(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(Type::Secondary.text(text));
}

fn bend_rows(ui: &mut Ui, marks: &Marks<'_>) -> Option<Command> {
    let current = marks.bend();
    let mut chosen = None;
    let mut cents = current.map_or(0, |bend| bend.cents);
    let shape = current.map_or(BendShape::Bend, |bend| bend.shape);
    let amounts = [
        (50, "\u{bc}"),
        (100, "\u{bd}"),
        (200, "Full"),
        (300, "1\u{bd}"),
        (400, "2"),
    ];
    if design::choices(ui, &mut cents, &amounts) {
        chosen = Some(Some(Bend { cents, shape }));
    }
    for (title, option) in [
        ("Bend", BendShape::Bend),
        ("Bend and release", BendShape::BendRelease),
        ("Pre-bend", BendShape::PreBend),
        ("Pre-bend and release", BendShape::PreBendRelease),
    ] {
        let selected = current.is_some_and(|bend| bend.shape == option);
        if row(ui, selected, title, "") {
            chosen = Some(Some(Bend {
                cents: current.map_or(Bend::FULL.cents, |bend| bend.cents),
                shape: option,
            }));
        }
    }
    if marks.bent() && row(ui, false, "Remove bend", "B") {
        chosen = Some(None);
        ui.close();
    }
    chosen.map(|bend| Command::Technique(T::Bend(bend)))
}

fn menu_rows(ui: &mut Ui, marks: &Marks<'_>, menu: Menu) -> Option<Command> {
    ui.spacing_mut().item_spacing.y = 2.0;
    match menu {
        Menu::Slide => {
            let first = rows(ui, marks, &SLIDES[..2]);
            caption(ui, "Into the note");
            let second = rows(ui, marks, &SLIDES[2..4]);
            caption(ui, "Out of the note");
            first.or(second).or(rows(ui, marks, &SLIDES[4..]))
        }
        Menu::Bend => bend_rows(ui, marks),
        Menu::Vibrato => rows(ui, marks, &VIBRATOS),
        Menu::Harmonic => rows(ui, marks, &HARMONICS),
        Menu::More => {
            let mut chosen = rows(ui, marks, &MORE);
            caption(ui, "Grace note");
            for (title, key, on_beat) in
                [("Before the beat", "G", false), ("On the beat", "", true)]
            {
                if row(ui, marks.grace == Some(on_beat), title, key) {
                    chosen = Some(Command::Grace { on_beat });
                    ui.close();
                }
            }
            caption(ui, "Whammy bar");
            chosen.or(rows(
                ui,
                marks,
                &[("Dip", "", T::Dip), ("Dive bomb", "", T::DiveBomb)],
            ))
        }
    }
}

impl FretForge {
    /// The row itself.
    pub(super) fn technique_row(&self, ui: &mut Ui, bounds: Rect) -> Option<Command> {
        let view = self.view()?;
        let project = &self.session.document.as_ref()?.project;
        let marks = Marks::of(&self.session.composer, project, view);
        let editable = view.tuning(project).is_ok();
        let mut command = None;
        let row = ui.allocate_ui_with_layout(
            vec2(ui.available_width(), HEIGHT),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_height(HEIGHT);
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing.x = GAP;
                let space = ui.available_width();
                let wide = row_width(ui) + roll::SWITCH_WIDTH <= space;
                let switch = if wide {
                    roll::SWITCH_WIDTH
                } else {
                    roll::SMALL_WIDTH
                };
                // What is left after the switch goes to the library button. The options menu has it too.
                let spare = space - row_width(ui) - switch - GAP;
                let tempo = editable && spare >= TEMPO;
                let spare = if tempo { spare - TEMPO - GAP } else { spare };
                let word = button_width(ui, library::TITLE, false);
                let look_up = if spare >= word {
                    word
                } else if spare >= HIT {
                    HIT
                } else {
                    0.0
                };
                let left = ui.cursor().left();
                ui.scope(|ui| {
                    if !editable {
                        ui.disable();
                    }
                    for (label, glyph, help, act) in ROW {
                        match act {
                            Act::Divider => toolbar::divider(ui),
                            Act::Toggle(technique) => {
                                let lit = marks.has(technique);
                                if button(ui, label, glyph, lit, false, help).clicked() {
                                    command = Some(Command::Technique(technique));
                                }
                            }
                            Act::Open(menu) => {
                                let lit = marks.any(menu);
                                let opener = button(ui, label, glyph, lit, true, help);
                                let title = if menu == Menu::More { help } else { label };
                                let picked = toolbar::popup(&opener, bounds, 260.0, title, |ui| {
                                    menu_rows(ui, &marks, menu)
                                });
                                command = command.or(picked.flatten());
                            }
                        }
                    }
                });
                let used = ui.cursor().left() - left;
                let beside = if look_up > 0.0 { look_up + GAP } else { 0.0 };
                let beside = beside + if tempo { TEMPO + GAP } else { 0.0 };
                ui.add_space((space - used - switch - beside).max(0.0));
                if tempo {
                    // The box shows more digits than fit here.
                    let speed = self.session.composer.speed(&project.song);
                    let caption = format!("{} BPM", (speed * 10.0).round() / 10.0);
                    let label = format!("Tempo \u{b7} {caption}");
                    let button =
                        toolbar::toolbar_button(ui, &label, &caption, None, TEMPO, false, None);
                    tooltips::show(
                        &button,
                        "Change the tempo from this measure on, or only for some measures",
                    );
                    if button.clicked() {
                        command = Some(Command::Tempo);
                    }
                }
                if look_up > 0.0 && editable {
                    let caption = if look_up > HIT { library::TITLE } else { "" };
                    let lit = Some(self.composer.library.open);
                    let icon = Some(Icon::Fretboard);
                    let button = toolbar::toolbar_button(
                        ui,
                        library::TITLE,
                        caption,
                        icon,
                        look_up,
                        false,
                        lit,
                    );
                    tooltips::show(&button, "Look up chords and scales");
                    if button.clicked() {
                        command = Some(Command::Library);
                    }
                }
                let on = self.session.composer.roll.on;
                if editable
                    && if wide {
                        roll::switch(ui, on)
                    } else {
                        roll::small_switch(ui, on)
                    }
                {
                    command = Some(Command::Roll);
                }
            },
        );
        let edge = row.response.rect;
        ui.painter().hline(
            edge.x_range(),
            edge.bottom(),
            Stroke::new(1.0_f32, Palette::of(ui).divider),
        );
        command
    }
}

/// Everything from the row in one list, for windows that are too narrow for it.
pub(super) fn folded(ui: &mut Ui, bounds: Rect, marks: &Marks<'_>) -> Option<Command> {
    let opener = toolbar::toolbar_button(
        ui,
        "Techniques",
        "Techniques",
        None,
        FOLDED_WIDTH,
        true,
        None,
    );
    toolbar::popup(&opener, bounds, 270.0, "Techniques", |ui| {
        let mut chosen = rows(
            ui,
            marks,
            &[
                ("Hammer-on / pull-off", "H", T::Legato),
                ("Palm mute", "P", T::PalmMute),
                ("Let ring", "I", T::LetRing),
                ("Dead note", "X", T::Dead),
            ],
        );
        for (title, menu) in [
            ("Slide", Menu::Slide),
            ("Bend", Menu::Bend),
            ("Vibrato", Menu::Vibrato),
            ("Harmonic", Menu::Harmonic),
            ("More", Menu::More),
        ] {
            ui.separator();
            ui.label(Type::Button.text(title));
            chosen = chosen.or(menu_rows(ui, marks, menu));
        }
        chosen
    })
    .flatten()
}

fn button(ui: &mut Ui, label: &str, glyph: Glyph, lit: bool, menu: bool, help: &str) -> Response {
    let painter = ui.painter().clone();
    let width = button_width(ui, label, menu);
    let response = design::chrome(
        ui,
        label,
        vec2(width, HIT),
        Some(lit),
        Chrome::Icon,
        |response, ink| {
            let rect = response.rect;
            paint(&painter, glyph, rect.left_center() + vec2(17.0, 0.0), ink);
            painter.text(
                rect.left_center() + vec2(31.0, 0.0),
                eframe::egui::Align2::LEFT_CENTER,
                label,
                Type::Button.font(),
                ink,
            );
            if menu {
                Icon::Expand.paint(&painter, rect.right_center() - vec2(10.0, 0.0), 13.0, ink);
            }
        },
    );
    tooltips::show(&response, help);
    response
}

fn paint(painter: &Painter, glyph: Glyph, center: Pos2, ink: Color32) {
    let line = Stroke::new(1.6_f32, ink);
    let path = |points: &[(f32, f32)]| {
        painter.add(Shape::line(
            points.iter().map(|&(x, y)| center + vec2(x, y)).collect(),
            line,
        ));
    };
    match glyph {
        Glyph::Legato => {
            let arc: Vec<_> = (0..=12)
                .map(|step| {
                    let x = step as f32 / 6.0 - 1.0;
                    (x * 8.0, 6.0 * x * x - 3.0)
                })
                .collect();
            path(&arc);
        }
        Glyph::Slide => path(&[(-7.0, 5.0), (7.0, -5.0)]),
        Glyph::Bend => {
            let arc: Vec<_> = (0..=8)
                .map(|step| {
                    let angle = std::f32::consts::FRAC_PI_2 * step as f32 / 8.0;
                    (-6.0 + 10.0 * angle.sin(), -4.0 + 10.0 * angle.cos())
                })
                .collect();
            path(&arc);
            path(&[(4.0, -4.0), (4.0, -7.0)]);
            path(&[(0.8, -3.6), (4.0, -7.2), (7.2, -3.6)]);
        }
        Glyph::Vibrato => {
            let wave: Vec<_> = (0..=20)
                .map(|step| {
                    let x = step as f32 / 20.0;
                    (
                        x * 16.0 - 8.0,
                        (x * std::f32::consts::TAU * 2.5).sin() * 3.0,
                    )
                })
                .collect();
            path(&wave);
        }
        Glyph::PalmMute => {
            path(&[(-8.0, 0.0), (-4.5, 0.0)]);
            path(&[(-1.5, 0.0), (2.0, 0.0)]);
            path(&[(4.5, 0.0), (7.0, 0.0)]);
            path(&[(7.0, -4.0), (7.0, 4.0)]);
        }
        Glyph::LetRing => {
            path(&[(-7.0, 0.0), (7.0, 0.0)]);
            path(&[(3.0, -4.0), (7.0, 0.0), (3.0, 4.0)]);
        }
        Glyph::Dead => {
            path(&[(-4.5, -4.5), (4.5, 4.5)]);
            path(&[(-4.5, 4.5), (4.5, -4.5)]);
        }
        Glyph::Harmonic => path(&[
            (0.0, -6.0),
            (6.0, 0.0),
            (0.0, 6.0),
            (-6.0, 0.0),
            (0.0, -6.0),
        ]),
        Glyph::More => {
            for x in [-5.0, 0.0, 5.0] {
                painter.circle_filled(center + vec2(x, 0.0), 1.4, ink);
            }
        }
    }
}
