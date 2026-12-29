//! The panel with chords and scales beside the score.
use std::collections::VecDeque;

use eframe::egui::{
    self, Align2, FontId, Rect, Response, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    WidgetInfo, WidgetType, pos2, vec2,
};
use fretforge::{
    arrangement,
    edit::{self, View},
    music::{Chord, ChordKind, Fingering, Pitch, Scale, ScaleKind, Tick, Tuning},
    transport::State,
};

use super::{FretForge, drop_focus, score};
use crate::ui::{
    design::{self, Icon, Palette, Type, spacing, tooltips},
    tab::toolbar,
};

pub(super) const TITLE: &str = "Chords & scales";
const WIDTH: f32 = 296.0;
const GAP: f32 = 10.0;
const TILE: f32 = 104.0;
/// Frets that a diagram shows.
const FRETS: u16 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Tab {
    #[default]
    Chords,
    Scales,
}

/// What the shapes were made for.
type Wanted = (Tuning, u8, ChordKind);

#[derive(Default)]
pub(super) struct Library {
    pub open: bool,
    pub tab: Tab,
    pub root: u8,
    pub chord: ChordKind,
    pub scale: Option<ScaleKind>,
    pub search: String,
    /// The chosen one of the shapes.
    pub shape: usize,
    shapes: Option<(Wanted, Vec<Vec<Fingering>>)>,
}

/// A button of the panel.
#[derive(Clone, Copy, PartialEq)]
enum Act {
    Close,
    Hear,
    Insert,
    Fretboard,
}

impl Library {
    pub fn chord(&self) -> Chord {
        Chord {
            root: self.root,
            kind: self.chord,
        }
    }

    pub fn scale(&self) -> Scale {
        Scale {
            root: self.root,
            kind: self.scale.unwrap_or(ScaleKind::Major),
        }
    }

    /// The scale to mark on the fretboard.
    pub fn on_neck(&self) -> Option<Scale> {
        (self.open && self.tab == Tab::Scales).then(|| self.scale())
    }

    /// Goes to the typed chord or scale. Names that are both stay on the page that is open.
    pub fn find(&mut self) -> bool {
        let chord = Chord::parse(&self.search);
        let scale = Scale::parse(&self.search);
        let on_scales = self.tab == Tab::Scales;
        let root = match (chord, scale) {
            (Some((root, kind)), scale) if !on_scales || scale.is_none() => {
                self.tab = Tab::Chords;
                self.chord = kind;
                root
            }
            (_, Some((root, kind))) => {
                self.tab = Tab::Scales;
                self.scale = Some(kind);
                root
            }
            _ => return false,
        };
        self.root = root.unwrap_or(self.root);
        self.shape = 0;
        true
    }

    /// The shapes of the chosen chord on this instrument.
    pub fn shapes(&mut self, tuning: &Tuning) -> &[Vec<Fingering>] {
        let fits = self.shapes.as_ref().is_some_and(|((on, root, kind), _)| {
            (on, *root, *kind) == (tuning, self.root, self.chord)
        });
        if !fits {
            let found = arrangement::shapes(tuning, self.root, self.chord);
            self.shapes = Some(((tuning.clone(), self.root, self.chord), found));
        }
        let found = self.shapes.as_ref().map_or(&[][..], |(_, found)| found);
        self.shape = self.shape.min(found.len().saturating_sub(1));
        found
    }

    fn contents(&mut self, ui: &mut Ui, tuning: &Tuning, on_neck: bool) -> Option<Act> {
        let mut act = None;
        ui.horizontal(|ui| {
            let tabs = [(Tab::Chords, "Chords"), (Tab::Scales, "Scales")];
            let width = ui.available_width() - toolbar::HIT - ui.spacing().item_spacing.x;
            ui.allocate_ui(vec2(width, spacing::CONTROL), |ui| {
                if design::choices(ui, &mut self.tab, &tabs) {
                    self.search.clear();
                }
            });
            if toolbar::icon_control(ui, "Close chords and scales", Icon::Close, None).clicked() {
                act = Some(Act::Close);
            }
        });
        let hint = match self.tab {
            Tab::Chords => "Find a chord, such as Am7",
            Tab::Scales => "Find a scale, such as A blues",
        };
        let field = ui.add(
            design::search(&mut self.search, hint)
                .desired_width(f32::INFINITY)
                .char_limit(40),
        );
        field.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Find by name"));
        if field.changed() {
            self.find();
        }
        let unknown = !self.search.trim().is_empty()
            && Chord::parse(&self.search).is_none()
            && Scale::parse(&self.search).is_none();
        if unknown {
            ui.label(Type::Secondary.text("No chord or scale has this name."));
        }

        let before = (self.root, self.chord, self.scale());
        // A black key is written the way this chord or scale writes it.
        let named = |root| match self.tab {
            Tab::Chords => {
                let kind = self.chord;
                Chord { root, kind }.notes().swap_remove(0)
            }
            Tab::Scales => {
                let kind = self.scale().kind;
                Scale { root, kind }.notes().swap_remove(0)
            }
        };
        let names: [String; 12] = std::array::from_fn(|root| named(root as u8));
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("library_root")
                .selected_text(names[usize::from(self.root)].as_str())
                .width(64.0)
                .show_ui(ui, |ui| {
                    for (root, name) in (0..12).zip(&names) {
                        design::option(ui, &mut self.root, root, name);
                    }
                })
                .response
                .on_hover_text("Root");
            let width = ui.available_width();
            match self.tab {
                Tab::Chords => egui::ComboBox::from_id_salt("library_chord")
                    .selected_text(self.chord.name())
                    .width(width)
                    .height(420.0)
                    .show_ui(ui, |ui| {
                        for kind in ChordKind::ALL {
                            design::option(ui, &mut self.chord, kind, kind.name());
                        }
                    }),
                Tab::Scales => {
                    let mut kind = self.scale().kind;
                    let list = egui::ComboBox::from_id_salt("library_scale")
                        .selected_text(kind.name())
                        .width(width)
                        .height(420.0)
                        .show_ui(ui, |ui| {
                            for option in ScaleKind::ALL {
                                design::option(ui, &mut kind, option, option.name());
                            }
                        });
                    self.scale = Some(kind);
                    list
                }
            }
            .response
            .on_hover_text("Type");
        });
        if before != (self.root, self.chord, self.scale()) {
            self.shape = 0;
            if !field.changed() {
                self.search.clear();
            }
        }

        let (title, notes) = match self.tab {
            Tab::Chords => (self.chord().symbol(), self.chord().notes()),
            Tab::Scales => (self.scale().title(), self.scale().notes()),
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(Type::Section.text(title));
            ui.label(Type::Body.text(notes.join("  ")));
        });
        match self.tab {
            Tab::Chords => {
                if self.shape_tiles(ui, tuning) {
                    act = Some(Act::Hear);
                }
            }
            Tab::Scales if on_neck => {
                ui.label(Type::Secondary.text("Its notes are marked on the fretboard below."));
            }
            Tab::Scales => {
                if design::wide_button(ui, "Show on fretboard", ui.available_width()).clicked() {
                    act = Some(Act::Fretboard);
                }
            }
        }
        act
    }

    /// Diagrams to choose from. Returns whether one was pressed.
    fn shape_tiles(&mut self, ui: &mut Ui, tuning: &Tuning) -> bool {
        let chosen = self.shape;
        let shapes = self.shapes(tuning);
        if shapes.is_empty() {
            ui.label(Type::Secondary.text("This instrument has no playable shape for this chord."));
            return false;
        }
        let mut order = score::string_order(tuning.open_strings());
        order.reverse();
        let mut picked = None;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            // Many strings need wider diagrams.
            let columns = if order.len() > 7 { 2 } else { 3 };
            let width = (ui.available_width() - 6.0 * (columns - 1) as f32) / columns as f32;
            for (row, tiles) in shapes.chunks(columns).enumerate() {
                ui.horizontal(|ui| {
                    for (column, shape) in tiles.iter().enumerate() {
                        let index = row * columns + column;
                        if diagram(ui, &order, shape, index == chosen, width).clicked() {
                            picked = Some(index);
                        }
                    }
                });
            }
        });
        if let Some(index) = picked {
            self.shape = index;
        }
        picked.is_some()
    }
}

/// The frets of a shape from the lowest string up, such as `x 0 2 2 1 0`.
fn written(order: &[usize], shape: &[Fingering]) -> String {
    let frets: Vec<_> = order
        .iter()
        .map(|string| {
            let at = shape.iter().find(|at| at.string as usize == *string);
            at.map_or("x".into(), |at| at.fret.to_string())
        })
        .collect();
    frets.join(" ")
}

fn diagram(
    ui: &mut Ui,
    order: &[usize],
    shape: &[Fingering],
    selected: bool,
    width: f32,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, TILE), Sense::click());
    let name = written(order, shape);
    response.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, selected, &name));
    design::no_sweep(&response);
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let p = Palette::of(ui);
    let painter = ui.painter();
    let (fill, edge) = match selected {
        true => (p.selected, p.accent),
        false if response.hovered() => (p.raised, p.outline),
        false => (p.canvas, p.border),
    };
    let line = if selected || response.has_focus() {
        2.0
    } else {
        1.0_f32
    };
    painter.rect(
        rect,
        spacing::CONTROL_RADIUS,
        fill,
        Stroke::new(line, if response.has_focus() { p.accent } else { edge }),
        StrokeKind::Inside,
    );
    let fretted = || shape.iter().map(|at| at.fret).filter(|fret| *fret > 0);
    let highest = fretted().max().unwrap_or(0);
    let lowest = fretted().min().unwrap_or(1);
    // Shapes near the nut are drawn with it, others from their lowest fret on.
    let first = if highest <= FRETS { 1 } else { lowest };
    let rows = FRETS.max((highest + 1).saturating_sub(first));
    let board = Rect::from_min_max(rect.min + vec2(24.0, 24.0), rect.max - vec2(11.0, 12.0));
    let step = board.width() / (order.len().max(2) - 1) as f32;
    let space = board.height() / f32::from(rows);
    let small = FontId::proportional(11.0);
    for fret in 0..=rows {
        let nut = fret == 0 && first == 1;
        painter.hline(
            board.x_range(),
            board.top() + f32::from(fret) * space,
            Stroke::new(
                if nut { 3.0 } else { 1.0_f32 },
                if nut { p.text } else { p.outline },
            ),
        );
    }
    if first > 1 {
        painter.text(
            pos2(board.left() - 9.0, board.top() + space / 2.0),
            Align2::RIGHT_CENTER,
            first,
            small.clone(),
            p.text,
        );
    }
    let radius = (step * 0.42).min(space * 0.42).min(5.5);
    for (index, string) in order.iter().enumerate() {
        let x = board.left() + index as f32 * step;
        painter.vline(x, board.y_range(), Stroke::new(1.0_f32, p.outline));
        let at = shape.iter().find(|at| at.string as usize == *string);
        let above = pos2(x, board.top() - 8.0);
        match at.map(|at| at.fret) {
            Some(0) => {
                painter.circle_stroke(above, 3.0, Stroke::new(1.2_f32, p.text));
            }
            Some(fret) => {
                let y = board.top() + (f32::from(fret - first) + 0.5) * space;
                painter.circle_filled(pos2(x, y), radius, p.accent);
            }
            None => {
                let arm = 2.6;
                for side in [-1.0, 1.0] {
                    painter.line_segment(
                        [
                            above + vec2(-arm, -arm * side),
                            above + vec2(arm, arm * side),
                        ],
                        Stroke::new(1.2_f32, p.secondary),
                    );
                }
            }
        }
    }
    tooltips::show(&response, name);
    response
}

impl FretForge {
    /// Space the panel takes from the right side of the score.
    pub(super) fn library_width(&self, page: Rect) -> f32 {
        if self.composer.library.open {
            WIDTH.min(page.width() * 0.45) + GAP
        } else {
            0.0
        }
    }

    pub(super) fn library_panel(&mut self, ui: &mut Ui, area: Rect, view: View) {
        let rect = area.with_min_x(area.left() + GAP).shrink2(vec2(0.0, 4.0));
        let p = Palette::of(ui);
        ui.painter().rect(
            rect,
            spacing::CARD_RADIUS,
            p.panel,
            Stroke::new(1.0_f32, p.border),
            StrokeKind::Inside,
        );
        let Some(document) = &self.session.document else {
            return;
        };
        let Ok(tuning) = view.tuning(&document.project) else {
            return;
        };
        let hears = self.composing_with_sound() && self.session.playback.state() != State::Playing;
        let on_neck = self.preferences.composer_fretboard;
        let library = &mut self.composer.library;
        let inner = rect.shrink(12.0);
        let foot = Rect::from_min_max(
            pos2(inner.left(), inner.bottom() - spacing::CONTROL),
            inner.max,
        );
        // The scroll bar runs beside the list, in the margin of the panel.
        let list = Rect::from_min_max(inner.min, pos2(rect.right() - 1.0, foot.top() - 8.0));
        let mut child = ui.new_child(UiBuilder::new().id_salt("library").max_rect(list));
        child.set_clip_rect(list.intersect(ui.clip_rect()));
        design::overlay_scroll(&mut child);
        let mut act = ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                ui.set_max_width(inner.width());
                ui.spacing_mut().item_spacing.y = 6.0;
                library.contents(ui, tuning, on_neck)
            })
            .inner;
        let ready = !library.shapes(tuning).is_empty();
        let insert = library.tab == Tab::Chords;
        let mut foot = ui.new_child(UiBuilder::new().id_salt("library_foot").max_rect(foot));
        let width = if insert {
            design::share(&foot, 2)
        } else {
            foot.available_width()
        };
        foot.horizontal(|ui| {
            let hear = ui
                .add_enabled_ui(hears && (ready || !insert), |ui| {
                    design::wide_button(ui, "Hear", width)
                })
                .inner;
            let why = "Stop playback and use the Synth as the sound to hear this.";
            if hear.on_disabled_hover_text(why).clicked() {
                act = Some(Act::Hear);
            }
            if insert {
                let button = ui
                    .add_enabled_ui(ready, |ui| {
                        let kind = design::Action::Primary;
                        design::action_sized(ui, "Insert", kind, width)
                    })
                    .inner;
                tooltips::show(
                    &button,
                    "Writes the chord at the cursor, in place of the notes there",
                );
                if button.clicked() {
                    act = Some(Act::Insert);
                }
            }
        });
        let ctx = ui.ctx().clone();
        if act.is_some() {
            drop_focus(&ctx);
        }
        match act {
            Some(Act::Close) => self.composer.library.open = false,
            Some(Act::Hear) => self.hear_library(view),
            Some(Act::Insert) => self.insert_chord(&ctx, view),
            Some(Act::Fretboard) => self.preferences.composer_fretboard = true,
            None => {}
        }
    }

    fn hear_library(&mut self, view: View) {
        let Some(project) = self.session.document.as_ref().map(|doc| &doc.project) else {
            return;
        };
        let (Ok(tuning), Ok(track)) = (view.tuning(project), view.track(project)) else {
            return;
        };
        let library = &mut self.composer.library;
        match library.tab {
            Tab::Chords => {
                let index = library.shape;
                let shape = library.shapes(tuning).get(index);
                let pitches: Vec<_> = shape
                    .into_iter()
                    .flatten()
                    .filter_map(|at| tuning.pitch_at(*at).ok())
                    .collect();
                self.hear_pitches(&pitches);
            }
            Tab::Scales => {
                let run = scale_run(tuning, library.scale());
                if self.session.playback.state() != State::Playing && self.composing_with_sound() {
                    let settings = &self.preferences.audio;
                    self.composer.sound.play_run(track, run, settings);
                }
            }
        }
    }

    /// Writes the chosen shape at the cursor, in place of the notes that start there.
    pub(super) fn insert_chord(&mut self, ctx: &egui::Context, view: View) {
        let Some(project) = self.session.document.as_ref().map(|doc| &doc.project) else {
            return;
        };
        let (Ok(tuning), Ok(track)) = (view.tuning(project), view.track(project)) else {
            return;
        };
        let library = &mut self.composer.library;
        let index = library.shape;
        let Some(shape) = library.shapes(tuning).get(index).cloned() else {
            return;
        };
        let composer = &self.session.composer;
        let place = composer.place;
        let written = if composer.roll.on {
            let ticks = composer.roll.kept.unwrap_or(composer.length.ticks());
            let start = edit::starts(&project.song)
                .get(place.measure as usize)
                .copied()
                .unwrap_or(0);
            let tick = start + Tick::from(place.offset);
            let ids = self.edit(ctx, |history, project, view, _| {
                history.stamp_shape(project, view, tick, ticks, &shape)
            });
            ids.map(|ids| self.pick_notes(view, ids)).is_some()
        } else {
            let length = composer.current_length(track);
            let done = self.edit(ctx, |history, project, view, _| {
                history.write_chord(project, view, place, &shape, length)
            });
            let composer = &mut self.session.composer;
            composer.anchor = None;
            composer.unplaced = None;
            composer.typed = None;
            composer.reveal = true;
            if let (true, Some(root)) = (done.is_some(), shape.first()) {
                composer.string = root.string;
            }
            done.is_some()
        };
        if written {
            self.hear_library(view);
        }
    }
}

/// A scale from its lowest root on the instrument up to the next one.
fn scale_run(tuning: &Tuning, scale: Scale) -> VecDeque<Pitch> {
    let low = tuning.open_strings().iter().min().map_or(40, |low| low.0);
    let root = (low..low + 12)
        .find(|pitch| scale.degree(Pitch(*pitch)) == Some(0))
        .unwrap_or(low);
    let steps = scale.kind.steps().iter().map(|step| i16::from(*step));
    steps.chain([12]).map(|step| Pitch(root + step)).collect()
}
