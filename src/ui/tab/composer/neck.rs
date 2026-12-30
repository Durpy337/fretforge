//! Editing on the fretboard below the score.
use eframe::egui::{self, Color32, Rect, Sense, Stroke, Ui, WidgetInfo, WidgetType, vec2};
use fretforge::{
    arrangement,
    edit::{self, View},
    music::Fingering,
};

use super::{FretForge, bar::string_name, library::Marked};
use crate::ui::{
    design::{Palette, tooltips},
    tab::neck::{self, Board},
};

impl FretForge {
    /// Draws the dock and returns the height of the divider, where the score ends.
    pub(super) fn composer_dock(
        &mut self,
        ui: &mut Ui,
        full: Rect,
        view: View,
        strings: &[usize],
    ) -> f32 {
        let open = self.preferences.composer_fretboard;
        let dock = neck::dock(
            ui,
            "composer_fretboard",
            full,
            open,
            strings.len(),
            neck::HEIGHT,
        );
        if let Some((mut inside, rect, gap)) = dock.inside {
            self.neck(&mut inside, rect, view, strings, gap);
        }
        if dock.pressed {
            self.preferences.composer_fretboard = !open;
            self.session.composer.close_lists();
        }
        dock.edge
    }

    fn neck(&mut self, ui: &mut Ui, dock: Rect, view: View, strings: &[usize], gap: f32) {
        let Some(project) = self.session.document.as_ref().map(|doc| &doc.project) else {
            return;
        };
        let Ok(tuning) = view.tuning(project) else {
            return;
        };
        let scale = self.composer.library.on_neck(tuning);
        let composer = &mut self.session.composer;
        let p = Palette::of(ui);
        let selected = composer.selected(project, view);
        let current = selected.and_then(|note| view.fingering(project, note));
        let choices = selected
            .and_then(|note| edit::free_choices(project, view, note.id).ok())
            .unwrap_or_default();
        let mut board = Board::new(dock, gap, tuning, strings, self.preferences.neck);
        // A long neck in a narrow window follows the selected note. A scale position comes first,
        // because the arrows of the panel move along the neck.
        let marked = scale.as_ref().and_then(|scale| scale.only.as_deref());
        let note = current.filter(|position| position.fret > 0);
        let (frets, margin) = match marked.map(arrangement::span) {
            Some(span) => (Some(span), 0),
            None => (note.map(|position| (position.fret, position.fret)), 2),
        };
        board.follow(&mut composer.neck_start, frets, margin);

        let title = match (selected, current) {
            (Some(note), Some(position)) if position.fret == 0 => {
                format!(
                    "{}, {}, open",
                    note.pitch,
                    string_name(tuning, position.string)
                )
            }
            (Some(note), Some(position)) => format!(
                "{}, {}, fret {}",
                note.pitch,
                string_name(tuning, position.string),
                position.fret
            ),
            (Some(note), None) => format!("{} has no position yet. Pick one below.", note.pitch),
            (None, _) => "Click a fret to write a note at the cursor.".into(),
        };
        let capo = view.capo(project);
        let mut facts: Vec<String> = scale.iter().map(|on| on.scale.title()).collect();
        let library = &self.composer.library;
        if library.open
            && let Some((name, _)) =
                super::library::describe(&composer.pitches(project, view), library.key)
        {
            facts.push(format!("Selected: {name}"));
        }
        if capo > 0 {
            facts.push(format!("Capo {capo}"));
        }
        let turn = &mut self.preferences.neck;
        neck::header(ui, dock, title, &facts, Some(&mut |ui| turn.controls(ui)));
        let turn = *turn;
        board.paint(ui, capo, Some(composer.string), true);
        let painter = ui.painter().clone();

        let area = board.area();
        let response = ui.interact(area, ui.id().with("frets"), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, "Fretboard"));
        let hovered = response.hover_pos().map(|at| board.position_at(at));
        let radius = board.radius();
        let dot = |position: Fingering, fill: Color32, edge: Color32, ink: Color32| {
            let text = turn.text(tuning.pitch_at(position).ok(), position.fret);
            board.dot(ui, position, text, (fill, edge, ink));
        };
        if let Some(Marked { scale, only }) = scale {
            for position in board.positions() {
                if only.as_ref().is_some_and(|only| !only.contains(&position)) {
                    continue;
                }
                let degree = tuning.pitch_at(position).ok().and_then(|p| scale.degree(p));
                if let (Some(degree), Some(at)) = (degree, board.center(position)) {
                    // The root is filled, so patterns can be found at a glance.
                    let fill = if degree == 0 { p.accent } else { p.canvas };
                    painter.circle(at, radius * 0.62, fill, Stroke::new(1.6_f32, p.accent));
                }
            }
        }
        // The rest of the chord, to see what the hand already holds.
        if let Ok(track) = view.track(project)
            && let Some(event) = edit::event_at(track, composer.place)
        {
            for note in super::notes(event) {
                if selected.is_none_or(|selected| selected.id != note.id)
                    && let Some(position) = view.fingering(project, note)
                {
                    dot(position, p.raised, p.border, p.secondary);
                }
            }
        }
        for choice in &choices {
            if Some(choice.position) == current {
                dot(choice.position, p.primary, p.accent, p.on_primary);
            } else if choice.busy {
                dot(choice.position, p.canvas, p.border, p.tertiary);
            } else {
                dot(choice.position, p.canvas, p.accent, p.text);
            }
        }
        let known = |position: Fingering| choices.iter().find(|choice| choice.position == position);
        if let Some(position) = hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if known(position).is_none()
                && let Some(at) = board.center(position)
            {
                painter.circle_stroke(at, radius, Stroke::new(1.5_f32, p.outline));
            }
            if let Ok(pitch) = tuning.pitch_at(position) {
                let name = string_name(tuning, position.string);
                let what = match known(position) {
                    Some(choice) if Some(choice.position) == current => "The selected note",
                    Some(choice) if choice.busy => "This string is in use",
                    Some(_) => "Move the note here",
                    None => "Write this note",
                };
                let mut at_fret = response.clone();
                if let Some(at) = board.center(position) {
                    at_fret.rect = Rect::from_center_size(at, vec2(2.0, 2.0) * radius);
                    at_fret.interact_rect = at_fret.rect;
                }
                tooltips::show(
                    &at_fret,
                    format!("{pitch}, {name}, fret {}\n{what}", position.fret),
                );
            }
        }
        if response.clicked()
            && let Some(position) = response
                .interact_pointer_pos()
                .map(|at| board.position_at(at))
        {
            let note = selected.map(|note| note.id);
            let choice = known(position).copied();
            let ctx = ui.ctx().clone();
            match (note, choice) {
                (Some(_), Some(choice)) if Some(choice.position) == current => self.hear_selected(),
                (Some(note), Some(_)) => self.refinger(&ctx, note, position),
                _ => {
                    self.session.composer.typed = None;
                    self.write_fret(&ctx, position);
                }
            }
        }
    }
}
