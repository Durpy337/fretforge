//! The panel with chords and scales beside the score.
use std::collections::{HashSet, VecDeque};

use eframe::egui::{
    self, Align2, FontId, PointerButton, Rect, Response, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, WidgetInfo, WidgetType, pos2, vec2,
};
use fretforge::{
    arrangement,
    edit::{self, View},
    music::{
        self, Articulation, Chord, ChordKind, Fingering, Key, KeyChord, Named, Pitch, Scale,
        ScaleKind, Song, Tick, Tuning,
    },
    project::Project,
    transport::State,
};

use super::{Composer, FretForge, drop_focus, score};
use crate::ui::{
    design::{self, Icon, Palette, Type, spacing, tooltips},
    tab::toolbar,
};

pub(super) const TITLE: &str = "Chords & scales";
const WIDTH: f32 = 296.0;
const GAP: f32 = 10.0;
/// The panel goes below a recording when it has this much height there.
pub(super) const SHORTEST: f32 = 330.0;
/// Beside a score that is lower than this, there is no room for the panel.
pub(super) const LOWEST: f32 = 120.0;
/// Width of the button for the whole neck.
const WHOLE: f32 = 92.0;
/// Height of a fret in the diagram of a scale position.
const FRET: f32 = 20.0;
const TILE: f32 = 104.0;
/// Where the parts of the panel can go.
const DRAG: &str = "Drag it into the song";
/// Height of a chord of the key.
const CHORD: f32 = 40.0;
/// Height of the lines about the selected notes.
const PICKED: f32 = 44.0;
/// Frets that a diagram shows.
const FRETS: u16 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Tab {
    #[default]
    Chords,
    Scales,
}

/// Positions of a scale, and what they were made for.
type Positions = ((Tuning, Scale), Vec<Vec<Fingering>>);

/// How a position is written and played.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Way {
    #[default]
    Up,
    Down,
    /// Up and back down. The highest note comes once.
    Both,
}

impl Way {
    pub fn along(self, run: &[Fingering]) -> Vec<Fingering> {
        let back = run.iter().rev().copied();
        match self {
            Self::Up => run.to_vec(),
            Self::Down => back.collect(),
            Self::Both => run.iter().copied().chain(back.skip(1)).collect(),
        }
    }
}

/// What the shapes were made for.
type Wanted = (Tuning, u8, ChordKind);

#[derive(Default)]
pub(super) struct Library {
    pub open: bool,
    /// Whether diagrams are mirrored.
    pub left: bool,
    /// The key at the cursor.
    pub key: Key,
    pub tab: Tab,
    pub root: u8,
    pub chord: ChordKind,
    pub scale: Option<ScaleKind>,
    pub search: String,
    /// The chosen one of the shapes.
    pub shape: usize,
    shapes: Option<(Wanted, Vec<Vec<Fingering>>)>,
    /// Shows a scale on the whole neck instead of one position.
    pub whole: bool,
    /// The chosen position, or else the one that starts on the root.
    pub position: Option<usize>,
    pub way: Way,
    /// What is being dragged into the song.
    pub held: Option<Tab>,
    positions: Option<Positions>,
}

/// What the fretboard shows of a scale.
pub(super) struct Marked {
    pub scale: Scale,
    /// The notes of one position, or every note if there is none.
    pub only: Option<Vec<Fingering>>,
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
    pub fn on_neck(&mut self, tuning: &Tuning) -> Option<Marked> {
        (self.open && self.tab == Tab::Scales).then(|| Marked {
            scale: self.scale(),
            only: self.run(tuning),
        })
    }

    /// The positions of the chosen scale on this instrument, and which one is chosen.
    pub fn positions(&mut self, tuning: &Tuning) -> (usize, &[Vec<Fingering>]) {
        let scale = self.scale();
        let made = self.positions.take();
        let made = made.filter(|((on, of), _)| on == tuning && *of == scale);
        let (_, found) = self.positions.insert(made.unwrap_or_else(|| {
            let found = arrangement::scale_positions(tuning, scale);
            ((tuning.clone(), scale), found)
        }));
        let is_root = |at: &Fingering| {
            tuning
                .pitch_at(*at)
                .is_ok_and(|p| scale.degree(p) == Some(0))
        };
        let last = found.len().saturating_sub(1);
        let chosen = self.position.map(|index| index.min(last));
        let chosen = chosen.unwrap_or_else(|| {
            let first = |run: &Vec<Fingering>| run.first().is_some_and(is_root);
            let low = |run: &Vec<Fingering>| {
                let mut on = run.iter().take_while(|at| at.string == run[0].string);
                on.any(is_root)
            };
            let from_root = found.iter().position(first);
            from_root
                .or_else(|| found.iter().position(low))
                .unwrap_or(0)
        });
        (chosen, found)
    }

    /// The notes of the chosen position from the lowest up. None on the whole neck.
    pub fn run(&mut self, tuning: &Tuning) -> Option<Vec<Fingering>> {
        if self.whole {
            return None;
        }
        let (index, found) = self.positions(tuning);
        found.get(index).cloned()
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
        self.position = None;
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

    /// The notes that are being dragged, and whether they are played one after another.
    pub fn held(&mut self, tuning: &Tuning) -> Option<(Vec<Fingering>, bool)> {
        match self.held? {
            Tab::Chords => {
                let index = self.shape;
                Some((self.shapes(tuning).get(index)?.clone(), false))
            }
            Tab::Scales => Some((self.way.along(&self.run(tuning)?), true)),
        }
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
                Chord { root, kind }.notes_in(self.key).swap_remove(0)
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
            self.position = None;
            if !field.changed() {
                self.search.clear();
            }
        }

        if self.tab == Tab::Chords && self.key_chords(ui) {
            act = Some(Act::Hear);
        }

        // The arrows come first, so they stay in sight above an open fretboard.
        let run = match self.tab {
            Tab::Scales => self.position_controls(ui, tuning),
            Tab::Chords => None,
        };
        let (title, notes) = match self.tab {
            Tab::Chords => (
                self.chord().symbol_in(self.key),
                self.chord().notes_in(self.key),
            ),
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
            Tab::Scales => {
                // A diagram stands in for a hidden fretboard.
                if let Some(run) = run.filter(|_| !on_neck) {
                    let drawn = position_diagram(ui, tuning, self.scale(), &run, self.left);
                    tooltips::show(&drawn, DRAG);
                    if grip(&drawn) {
                        self.held = Some(Tab::Scales);
                    }
                }
                if on_neck {
                    ui.label(Type::Secondary.text("Its notes are marked on the fretboard below."));
                } else if design::wide_button(ui, "Show on fretboard", ui.available_width())
                    .clicked()
                {
                    act = Some(Act::Fretboard);
                }
            }
        }
        act
    }

    /// The chords of the key at the cursor. Returns whether one was chosen.
    fn key_chords(&mut self, ui: &mut Ui) -> bool {
        const GAP: f32 = 3.0;
        let key = self.key;
        let title = format!("Chords in {}", plain(&key.title()));
        let label = ui.label(Type::Secondary.text(title));
        tooltips::show(
            &label,
            "The key signature at the cursor. Click it on the staff to change it.",
        );
        let chords = key.chords();
        let mut picked = None;
        let mut held = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            let count = chords.len() as f32;
            let width = (ui.available_width() - GAP * (count - 1.0)) / count;
            for on in chords {
                let chosen = on.chord == self.chord();
                let button = key_chord(ui, on, key, chosen, width);
                let dragged = button.drag_started_by(PointerButton::Primary);
                held |= dragged;
                if dragged || button.clicked() {
                    picked = Some(on.chord);
                }
            }
        });
        if let Some(chord) = picked {
            (self.root, self.chord) = (chord.root, chord.kind);
            self.shape = 0;
            self.search.clear();
        }
        if held {
            self.held = Some(Tab::Chords);
        }
        picked.is_some() && !held
    }

    /// Steps along the neck and chooses the direction. Returns the chosen position.
    fn position_controls(&mut self, ui: &mut Ui, tuning: &Tuning) -> Option<Vec<Fingering>> {
        let mut whole = self.whole;
        let (index, found) = self.positions(tuning);
        let count = found.len();
        let Some(run) = found.get(index).cloned() else {
            let text = "This instrument is too short for a position of this scale.";
            ui.label(Type::Secondary.text(text));
            return None;
        };
        let (low, high) = arrangement::span(&run);
        let mut next = index;
        let mut held = false;
        ui.horizontal(|ui| {
            let step = |ui: &mut Ui, label, icon, enabled| {
                let button = |ui: &mut Ui| toolbar::icon_control(ui, label, icon, None).clicked();
                ui.add_enabled_ui(enabled, button).inner
            };
            if step(ui, "Lower position", Icon::Left, !whole && index > 0) {
                next -= 1;
            }
            let gaps = 2.0 * ui.spacing().item_spacing.x;
            let room = (ui.available_width() - toolbar::HIT - WHOLE - gaps).max(0.0);
            let (rect, label) = ui.allocate_exact_size(
                vec2(room, toolbar::HIT),
                if whole {
                    Sense::focusable_noninteractive()
                } else {
                    Sense::drag()
                },
            );
            let text = if whole {
                "Every note".into()
            } else {
                format!("Frets {low}\u{2013}{high}")
            };
            let place = format!("Position {} of {count}", index + 1);
            label.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Label, true, format!("{text}, {place}"))
            });
            if !whole {
                tooltips::show(&label, format!("{place}\n{DRAG}"));
                held |= grip(&label);
            }
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                text,
                Type::Button.font(),
                Palette::of(ui).text,
            );
            let more = !whole && index + 1 < count;
            if step(ui, "Higher position", Icon::Right, more) {
                next += 1;
            }
            let all = "Whole neck";
            let button = toolbar::toolbar_button(ui, all, all, None, WHOLE, false, Some(whole));
            tooltips::show(&button, "Shows every note of the scale on the fretboard");
            whole ^= button.clicked();
        });
        if next != index {
            self.position = Some(next);
        }
        if held {
            self.held = Some(Tab::Scales);
        }
        self.whole = whole;
        if whole {
            return None;
        }
        let ways = [
            (Way::Up, "Up"),
            (Way::Down, "Down"),
            (Way::Both, "Up & back"),
        ];
        design::choices(ui, &mut self.way, &ways);
        Some(run)
    }

    /// Diagrams to choose from. Returns whether one was pressed.
    fn shape_tiles(&mut self, ui: &mut Ui, tuning: &Tuning) -> bool {
        let (chosen, left) = (self.shape, self.left);
        let shapes = self.shapes(tuning);
        if shapes.is_empty() {
            ui.label(Type::Secondary.text("This instrument has no playable shape for this chord."));
            return false;
        }
        let mut order = score::string_order(tuning.open_strings());
        order.reverse();
        let mut picked = None;
        let mut held = false;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            // Many strings need wider diagrams.
            let columns = if order.len() > 7 { 2 } else { 3 };
            let width = (ui.available_width() - 6.0 * (columns - 1) as f32) / columns as f32;
            for (row, tiles) in shapes.chunks(columns).enumerate() {
                ui.horizontal(|ui| {
                    for (column, shape) in tiles.iter().enumerate() {
                        let index = row * columns + column;
                        let tile = diagram(ui, &order, shape, (index == chosen, left), width);
                        let dragged = tile.drag_started_by(PointerButton::Primary);
                        held |= dragged;
                        if dragged || tile.clicked() {
                            picked = Some(index);
                        }
                    }
                });
            }
        });
        if let Some(index) = picked {
            self.shape = index;
        }
        if held {
            self.held = Some(Tab::Chords);
        }
        picked.is_some() && !held
    }
}

/// Key titles use music signs. The panel writes sharps and flats like chord names do.
fn plain(title: &str) -> String {
    title.replace('♯', "#").replace('♭', "b")
}

/// A small button with a chord and its place in the key.
fn key_chord(ui: &mut Ui, on: KeyChord, key: Key, selected: bool, width: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, CHORD), Sense::click_and_drag());
    let symbol = on.chord.symbol_in(key);
    response.widget_info(|| {
        let name = format!("{symbol}, {}", on.numeral);
        WidgetInfo::selected(WidgetType::Button, true, selected, name)
    });
    design::no_sweep(&response);
    if ui.is_rect_visible(rect) {
        let p = Palette::of(ui);
        let (fill, edge) = match selected {
            true => (p.selected, p.accent),
            false if response.hovered() => (p.raised, p.outline),
            false => (p.canvas, p.border),
        };
        let focused = response.has_focus();
        let line = Stroke::new(
            if focused { 2.0_f32 } else { 1.0 },
            if focused { p.accent } else { edge },
        );
        let painter = ui.painter();
        painter.rect(
            rect,
            spacing::CONTROL_RADIUS,
            fill,
            line,
            StrokeKind::Inside,
        );
        // The narrow buttons use the round sign for diminished.
        let short = symbol.replace("dim", "°");
        let middle = rect.center();
        for (text, y, size, ink) in [
            (short.as_str(), -6.0, 12.0, p.text),
            (on.numeral, 9.0, 10.0, p.secondary),
        ] {
            painter.text(
                middle + vec2(0.0, y),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(size),
                ink,
            );
        }
    }
    let notes = on.chord.notes_in(key).join("  ");
    tooltips::show(&response, format!("{symbol}\n{notes}\n{DRAG}"));
    response
}

/// What the selected notes are: the name of their chord or interval, and the notes.
pub(super) fn describe(pitches: &[Pitch], key: Key) -> Option<(String, String)> {
    let mut each = pitches.to_vec();
    each.sort_unstable();
    each.dedup();
    let named = Named::find(&each).map(|named| named.symbol(key));
    let title = match each.as_slice() {
        [] => return None,
        [_] if pitches.len() == 1 => return None,
        [one] => music::interval(*one, *one),
        [low, high] => {
            let distance = music::interval(*low, *high);
            named.map_or(distance.clone(), |chord| format!("{distance} · {chord}"))
        }
        _ => named.unwrap_or_else(|| "No common chord".into()),
    };
    Some((title, music::note_names(&each, key).join("  ")))
}

/// Shows that something can be dragged. Returns whether a drag begins.
fn grip(response: &Response) -> bool {
    if response.hovered() {
        response.ctx.set_cursor_icon(egui::CursorIcon::Grab);
    }
    response.drag_started_by(PointerButton::Primary)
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

/// A place on a diagram. The lowest string is at the left, or at the right for left-handed players.
fn mirrored(board: Rect, along: f32, left: bool) -> f32 {
    if left {
        board.right() - along
    } else {
        board.left() + along
    }
}

/// A position drawn like a chord diagram, with the roots filled in.
fn position_diagram(
    ui: &mut Ui,
    tuning: &Tuning,
    scale: Scale,
    run: &[Fingering],
    left: bool,
) -> Response {
    let mut order = score::string_order(tuning.open_strings());
    order.reverse();
    let (low, high) = arrangement::span(run);
    let first = if high <= FRETS { 1 } else { low.max(1) };
    let rows = FRETS.max((high + 1).saturating_sub(first));
    let size = vec2(ui.available_width(), 44.0 + FRET * f32::from(rows));
    let (rect, response) = ui.allocate_exact_size(size, Sense::drag());
    response.widget_info(|| {
        let text = format!("{}, frets {low} to {high}", scale.title());
        WidgetInfo::labeled(WidgetType::Image, true, text)
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let p = Palette::of(ui);
    let painter = ui.painter();
    let edge = Stroke::new(1.0_f32, p.border);
    let radius = spacing::CONTROL_RADIUS;
    painter.rect(rect, radius, p.canvas, edge, StrokeKind::Inside);
    let step = (rect.width() - 72.0) / (order.len().max(2) - 1) as f32;
    let width = step.min(34.0) * (order.len().max(2) - 1) as f32;
    let board = Rect::from_center_size(rect.center(), vec2(width, FRET * f32::from(rows)))
        .translate(vec2(4.0, 6.0));
    frets(painter, p, board, first, rows, 16.0);
    for (index, string) in order.iter().enumerate() {
        let x = mirrored(board, index as f32 * step.min(34.0), left);
        painter.vline(x, board.y_range(), Stroke::new(1.0_f32, p.outline));
        for at in run.iter().filter(|at| at.string as usize == *string) {
            let y = match at.fret {
                0 => board.top() - 9.0,
                fret => board.top() + (f32::from(fret - first) + 0.5) * FRET,
            };
            let root = tuning
                .pitch_at(*at)
                .is_ok_and(|pitch| scale.degree(pitch) == Some(0));
            let fill = if root { p.accent } else { p.canvas };
            let size = (step * 0.36).min(if at.fret == 0 { 4.0 } else { 7.0 });
            painter.circle(pos2(x, y), size, fill, Stroke::new(1.6_f32, p.accent));
        }
    }
    response
}

/// Two lines about the selected notes. They keep their place when nothing is selected.
fn picked_notes(ui: &mut Ui, rect: Rect, picked: Option<&(String, String)>) {
    let p = Palette::of(ui);
    ui.painter()
        .hline(rect.x_range(), rect.top(), Stroke::new(1.0_f32, p.divider));
    let mut ui = ui.new_child(UiBuilder::new().id_salt("library_notes").max_rect(rect));
    ui.set_clip_rect(rect.intersect(ui.clip_rect()));
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.add_space(6.0);
    match picked {
        Some((title, notes)) => {
            ui.add(egui::Label::new(Type::Button.text(title)).truncate());
            ui.add(egui::Label::new(Type::Secondary.text(notes)).truncate());
        }
        None => {
            ui.label(Type::Secondary.text("Select notes to name their chord or interval."));
        }
    }
}

/// The frets of a diagram, with the nut, or the number of the first fret at some distance.
fn frets(painter: &egui::Painter, p: Palette, board: Rect, first: u16, rows: u16, margin: f32) {
    let space = board.height() / f32::from(rows);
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
            pos2(board.left() - margin, board.top() + space / 2.0),
            Align2::RIGHT_CENTER,
            first,
            FontId::proportional(11.0),
            p.text,
        );
    }
}

fn diagram(
    ui: &mut Ui,
    order: &[usize],
    shape: &[Fingering],
    (selected, left): (bool, bool),
    width: f32,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, TILE), Sense::click_and_drag());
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
    frets(painter, p, board, first, rows, 9.0);
    let radius = (step * 0.42).min(space * 0.42).min(5.5);
    for (index, string) in order.iter().enumerate() {
        let x = mirrored(board, index as f32 * step, left);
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
    tooltips::show(&response, format!("{name}\n{DRAG}"));
    response
}

impl Composer {
    /// The selected notes that have a pitch, or on the score the notes at the cursor.
    pub(super) fn pitches(&self, project: &Project, view: View) -> Vec<Pitch> {
        let Ok(track) = view.track(project) else {
            return Vec::new();
        };
        let (from, to) = self.range();
        let inside = |event: &&music::Event| {
            let place = edit::Place::new(event.measure, event.offset_ticks);
            self.roll.on || (from..=to).contains(&place)
        };
        let picked = &self.roll.picked;
        let notes: Vec<_> = track
            .events
            .iter()
            .filter(inside)
            .flat_map(super::notes)
            .chain(
                track
                    .spare
                    .iter()
                    .map(|spare| &spare.note)
                    .filter(|_| self.roll.on),
            )
            .filter(|note| !self.roll.on || picked.contains(&note.id))
            .collect();
        // The rest of a tied note is not another note.
        let tied: HashSet<_> = notes.iter().filter_map(|note| note.tie_to).collect();
        let sounds = notes
            .iter()
            .filter(|note| !note.articulations.contains(&Articulation::DeadNote));
        sounds
            .filter(|note| !tied.contains(&note.id))
            .map(|note| note.pitch)
            .collect()
    }

    /// Where the cursor is on the piano roll, and how long a new note is there.
    fn roll_cursor(&self, song: &Song) -> (Tick, u32) {
        let starts = edit::starts(song);
        let start = starts.get(self.place.measure as usize).copied();
        let tick = start.unwrap_or(0) + Tick::from(self.place.offset);
        (tick, self.roll.kept.unwrap_or(self.length.ticks()))
    }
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
        let composer = &self.session.composer;
        let library = &mut self.composer.library;
        library.left = self.preferences.neck.left_handed;
        let song = &document.project.song;
        let measure = song.measures.get(composer.place.measure as usize);
        library.key = measure.map_or(Key::default(), |measure| measure.key);
        // Above an open fretboard the panel is short, so the fretboard says this instead.
        let about = if on_neck { 0.0 } else { PICKED + 8.0 };
        let picked = describe(&composer.pitches(&document.project, view), library.key);
        let inner = rect.shrink(12.0);
        let foot = Rect::from_min_max(
            pos2(inner.left(), inner.bottom() - spacing::CONTROL),
            inner.max,
        );
        let about = Rect::from_min_max(
            pos2(inner.left(), foot.top() - about),
            pos2(inner.right(), foot.top() - 8.0),
        );
        // The scroll bar runs beside the list, in the margin of the panel.
        let list = Rect::from_min_max(inner.min, pos2(rect.right() - 1.0, about.top() - 8.0));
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
        let chords = library.tab == Tab::Chords;
        let ready = if chords {
            !library.shapes(tuning).is_empty()
        } else {
            library.run(tuning).is_some()
        };
        if !on_neck {
            picked_notes(ui, about, picked.as_ref());
        }
        let mut foot = ui.new_child(UiBuilder::new().id_salt("library_foot").max_rect(foot));
        let width = design::share(&foot, 2);
        foot.horizontal(|ui| {
            let hear = ui
                .add_enabled_ui(hears && (ready || !chords), |ui| {
                    design::wide_button(ui, "Hear", width)
                })
                .inner;
            let why = "Stop playback and use the Synth as the sound to hear this.";
            if hear.on_disabled_hover_text(why).clicked() {
                act = Some(Act::Hear);
            }
            let button = ui
                .add_enabled_ui(ready, |ui| {
                    let kind = design::Action::Primary;
                    design::action_sized(ui, "Insert", kind, width)
                })
                .inner;
            let what = if chords {
                "Writes the chord at the cursor, in place of the notes there"
            } else {
                "Writes this position from the cursor on, in place of the notes there"
            };
            tooltips::show(&button, what);
            let button = if chords {
                button
            } else {
                button
                    .on_disabled_hover_text("Turn off Whole neck to insert one position as notes.")
            };
            if button.clicked() {
                act = Some(Act::Insert);
            }
        });
        let ctx = ui.ctx().clone();
        if act.is_some() {
            drop_focus(&ctx);
        }
        match act {
            Some(Act::Close) => self.composer.library.open = false,
            Some(Act::Hear) => self.hear_library(view),
            Some(Act::Insert) => match self.composer.library.tab {
                Tab::Chords => self.insert_chord(&ctx, view),
                Tab::Scales => self.insert_scale(&ctx, view),
            },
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
                let run = match library.run(tuning) {
                    Some(run) => {
                        let run = library.way.along(&run).into_iter();
                        run.filter_map(|at| tuning.pitch_at(at).ok()).collect()
                    }
                    None => scale_run(tuning, library.scale()),
                };
                if self.session.playback.state() != State::Playing && self.composing_with_sound() {
                    let settings = &self.preferences.audio;
                    self.composer.sound.play_run(track, run, settings);
                }
            }
        }
    }

    /// Writes the chosen shape at the cursor, in place of the notes that start there.
    pub(super) fn insert_chord(&mut self, ctx: &egui::Context, view: View) {
        self.put_chord(ctx, view, None);
    }

    /// Like [`Self::insert_chord`]. The piano roll can write at another time than the cursor's.
    fn put_chord(&mut self, ctx: &egui::Context, view: View, at: Option<Tick>) {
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
            let (tick, ticks) = composer.roll_cursor(&project.song);
            let tick = at.unwrap_or(tick);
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

impl FretForge {
    /// Writes what was dragged where it was let go.
    pub(super) fn drop_held(&mut self, ctx: &egui::Context, view: View, at: Option<Tick>) {
        let held = self.composer.library.held.take();
        drop_focus(ctx);
        match held {
            Some(Tab::Chords) => self.put_chord(ctx, view, at),
            Some(Tab::Scales) => self.put_scale(ctx, view, at),
            None => {}
        }
    }

    /// Shows where dragged notes would go on the score, and writes them once they are let go.
    pub(super) fn drop_on_score(&mut self, ui: &Ui, view: View, strings: &[usize]) {
        let Some(document) = &self.session.document else {
            return;
        };
        let project = &document.project;
        let (Ok(tuning), Ok(track)) = (view.tuning(project), view.track(project)) else {
            return;
        };
        let Some((notes, run)) = self.composer.library.held(tuning) else {
            return;
        };
        let composer = &mut self.session.composer;
        let pointer = ui.input(|input| input.pointer.interact_pos());
        let starts = edit::starts(&project.song);
        let Some((measure, tick)) = pointer.and_then(|at| composer.viewport.place_at(at)) else {
            return;
        };
        let Some(offset) = starts
            .get(measure)
            .and_then(|start| tick.checked_sub(*start))
        else {
            return;
        };
        let wanted = edit::Place::new(measure as u32, offset as u32);
        let place = super::closest(project, track, wanted, composer.length.ticks());
        let length = composer.length_at(track, place);
        if !ui.input(|input| input.pointer.primary_down()) {
            self.move_cursor(place, false);
            self.drop_held(ui.ctx(), view, None);
            // The page stays where the notes were let go.
            self.session.composer.reveal = false;
            return;
        }
        let from = starts[place.measure as usize] + Tick::from(place.offset);
        let step = Tick::from(length.ticks());
        let count = if run { notes.len() as Tick } else { 1 };
        let end = *starts.last().unwrap_or(&0);
        let shown: Vec<_> = notes
            .iter()
            .enumerate()
            .filter_map(|(index, at)| {
                let row = strings.iter().position(|s| *s == at.string as usize)?;
                let tick = from + if run { step * index as Tick } else { 0 };
                (tick < end).then_some((tick, row, at.fret))
            })
            .collect();
        let to = from + step * count;
        // A chord that is too long for its measure is refused with a message, like Insert does.
        let fits = !run || to <= end;
        composer
            .viewport
            .paint_drop(ui, (from, to.min(end)), &shown, fits);
    }

    /// The name of what is being dragged, beside the pointer. Ends the drag when it is let go.
    pub(super) fn show_held(&mut self, ctx: &egui::Context) {
        let library = &mut self.composer.library;
        let Some(held) = library.held else {
            return;
        };
        let (down, at, stop) = ctx.input(|input| {
            let pointer = &input.pointer;
            let stop = input.key_pressed(egui::Key::Escape);
            (pointer.primary_down(), pointer.interact_pos(), stop)
        });
        if !down || stop {
            library.held = None;
            return;
        }
        let Some(at) = at else {
            return;
        };
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        let name = match held {
            Tab::Chords => library.chord().symbol_in(library.key),
            Tab::Scales => library.scale().title(),
        };
        let style = ctx.style();
        let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("held notes"));
        let painter = ctx.layer_painter(layer);
        let ink = style.visuals.strong_text_color();
        let galley = painter.layout_no_wrap(name, Type::Button.font(), ink);
        let size = galley.size() + vec2(16.0, 8.0);
        let screen = ctx.content_rect();
        let corner = (at + vec2(14.0, 14.0)).min(screen.max - size);
        painter.rect(
            Rect::from_min_size(corner, size),
            spacing::CONTROL_RADIUS,
            style.visuals.window_fill,
            style.visuals.window_stroke,
            StrokeKind::Inside,
        );
        painter.galley(corner + vec2(8.0, 4.0), galley, ink);
    }

    /// Writes the chosen position as single notes from the cursor on.
    pub(super) fn insert_scale(&mut self, ctx: &egui::Context, view: View) {
        self.put_scale(ctx, view, None);
    }

    fn put_scale(&mut self, ctx: &egui::Context, view: View, at: Option<Tick>) {
        let Some(project) = self.session.document.as_ref().map(|doc| &doc.project) else {
            return;
        };
        let (Ok(tuning), Ok(track)) = (view.tuning(project), view.track(project)) else {
            return;
        };
        let library = &mut self.composer.library;
        let Some(run) = library.run(tuning) else {
            return;
        };
        let run = library.way.along(&run);
        let composer = &self.session.composer;
        let place = composer.place;
        if composer.roll.on {
            let (tick, ticks) = composer.roll_cursor(&project.song);
            let tick = at.unwrap_or(tick);
            let ids = self.edit(ctx, |history, project, view, _| {
                history.stamp_run(project, view, tick, ticks, &run)
            });
            if let Some(ids) = ids {
                self.pick_notes(view, ids);
            }
        } else {
            let length = composer.current_length(track);
            let after = self.edit(ctx, |history, project, view, _| {
                history.write_run(project, view, place, &run, length)
            });
            // Like after pasting, the next notes follow the new ones.
            if let Some(after) = after {
                self.move_cursor(after, false);
            }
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
