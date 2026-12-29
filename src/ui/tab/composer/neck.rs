//! The fretboard below the score, and the label on the divider that shows or hides it.
use eframe::egui::{
    self, Align2, Area, Color32, FontId, Id, Mesh, Order, Pos2, Rect, Sense, Shape, Stroke, Ui,
    WidgetInfo, WidgetType, emath::easing, pos2, vec2,
};
use fretforge::{
    edit::{self, View},
    music::Fingering,
};

use super::{FretForge, bar::string_name};
use crate::ui::{
    design::{self, Palette, Type, tooltips},
    tab::fretboard::inlays,
};

const SLIDE: f32 = 0.22;
/// Space above the strings for the notch and the name of the selected note.
const HEAD: f32 = 38.0;
const FOOT: f32 = 26.0;
/// Room for the string names and for clicking open strings.
const NUT: f32 = 46.0;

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
        let time = if ui.style().animation_time > 0.0 {
            SLIDE
        } else {
            0.0
        };
        let share = ui.ctx().animate_bool_with_time_and_easing(
            ui.id().with("composer_fretboard"),
            open,
            time,
            easing::cubic_out,
        );
        // Small windows get a smaller board, so some of the score always stays visible.
        let room = (full.height() * 0.56 - HEAD - FOOT).clamp(60.0, 170.0);
        let gap = (room / strings.len() as f32).clamp(9.0, 27.0);
        let height = HEAD + FOOT + gap * strings.len() as f32;
        let edge = full.bottom() - (height * share).round();
        if share > 0.0 {
            let dock = Rect::from_min_max(pos2(full.left(), edge), full.max);
            ui.painter().rect_filled(dock, 0, Palette::of(ui).panel);
            // The board keeps its size and slides, so nothing is squeezed on the way.
            let board = Rect::from_min_size(dock.min, vec2(full.width(), height));
            let mut child = ui.new_child(egui::UiBuilder::new().id_salt("neck").max_rect(board));
            child.set_clip_rect(dock.intersect(ui.clip_rect()));
            self.neck(&mut child, board, view, strings, gap);
        }
        if label(ui, full, edge, open) {
            self.preferences.composer_fretboard = !open;
            self.session.composer.close_lists();
        }
        edge
    }

    fn neck(&mut self, ui: &mut Ui, dock: Rect, view: View, strings: &[usize], gap: f32) {
        let Some(project) = self.session.document.as_ref().map(|doc| &doc.project) else {
            return;
        };
        let Ok(tuning) = view.tuning(project) else {
            return;
        };
        let scale = self.composer.library.on_neck();
        let composer = &mut self.session.composer;
        let p = Palette::of(ui);
        let selected = composer.selected(project, view);
        let current = selected.and_then(|note| view.fingering(project, note));
        let choices = selected
            .and_then(|note| edit::free_choices(project, view, note.id).ok())
            .unwrap_or_default();
        let board = Rect::from_min_max(
            dock.left_top() + vec2(20.0 + NUT, HEAD),
            pos2(
                dock.right() - 20.0,
                dock.top() + HEAD + gap * strings.len() as f32,
            ),
        );
        let frets = tuning.fret_count();
        let count = ((board.width() / 40.0) as u16)
            .clamp(5, 36)
            .min(frets.max(1));
        // A long neck in a narrow window follows the selected note.
        let start = &mut composer.neck_start;
        if let Some(Fingering { fret, .. }) = current.filter(|position| position.fret > 0) {
            if fret <= *start {
                *start = fret.saturating_sub(3);
            } else if fret > *start + count {
                *start = fret - count + 2;
            }
        }
        *start = (*start).min(frets.saturating_sub(count));
        let start = *start;
        let width = board.width() / f32::from(count);
        let line = |fret: u16| board.left() + f32::from(fret - start) * width;
        let row_y = |row: usize| board.top() + gap * (row as f32 + 0.5);
        let center = |position: Fingering| {
            let row = strings
                .iter()
                .position(|string| *string == position.string as usize)?;
            let x = if position.fret == 0 {
                board.left() - 9.0
            } else if (start + 1..=start + count).contains(&position.fret) {
                line(position.fret) - width / 2.0
            } else {
                return None;
            };
            Some(pos2(x, row_y(row)))
        };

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
        let painter = ui.painter().clone();
        painter.text(
            dock.left_top() + vec2(20.0, 12.0),
            Align2::LEFT_TOP,
            title,
            Type::Body.font(),
            p.secondary,
        );
        let capo = view.capo(project);
        let mut corner: Vec<String> = scale.iter().map(|scale| scale.title()).collect();
        if capo > 0 {
            corner.push(format!("Capo {capo}"));
        }
        if !corner.is_empty() {
            painter.text(
                dock.right_top() + vec2(-20.0, 12.0),
                Align2::RIGHT_TOP,
                corner.join("  \u{b7}  "),
                Type::Body.font(),
                p.secondary,
            );
        }

        painter.rect_filled(board, 4, p.canvas);
        for (fret, double) in inlays(start, start + count, capo) {
            let x = line(fret) - width / 2.0;
            let radius = (gap * 0.16).min(4.0);
            let spread = if double { board.height() * 0.25 } else { 0.0 };
            for y in [board.center().y - spread, board.center().y + spread] {
                painter.circle_filled(pos2(x, y), radius, p.tertiary.gamma_multiply(0.35));
            }
        }
        for fret in start..=start + count {
            let nut = fret == 0;
            painter.vline(
                line(fret),
                board.y_range(),
                Stroke::new(
                    if nut { 3.0_f32 } else { 1.2 },
                    if nut { p.text } else { p.border },
                ),
            );
            if fret > start {
                painter.text(
                    pos2(line(fret) - width / 2.0, board.bottom() + 5.0),
                    Align2::CENTER_TOP,
                    fret,
                    FontId::proportional(11.0),
                    p.tertiary,
                );
            }
        }
        for (row, string) in strings.iter().enumerate() {
            let y = row_y(row);
            let active = *string == composer.string as usize;
            painter.hline(
                board.left() - 16.0..=board.right(),
                y,
                Stroke::new(
                    0.9 + row as f32 * 0.2,
                    if active { p.accent } else { p.secondary },
                ),
            );
            painter.text(
                pos2(board.left() - 24.0, y),
                Align2::RIGHT_CENTER,
                tuning.open_strings()[*string],
                FontId::proportional(11.0),
                if active { p.accent } else { p.secondary },
            );
        }

        let area = Rect::from_min_max(pos2(board.left() - NUT, board.top()), board.max);
        let response = ui.interact(area, ui.id().with("frets"), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, "Fretboard"));
        let position_at = |point: Pos2| {
            let row = (((point.y - board.top()) / gap).max(0.0) as usize).min(strings.len() - 1);
            let fret = if point.x < board.left() {
                0
            } else {
                (start + 1 + ((point.x - board.left()) / width) as u16).min(start + count)
            };
            Fingering {
                string: strings[row] as u32,
                fret,
            }
        };
        let hovered = response.hover_pos().map(position_at);
        let radius = (gap * 0.44).min(11.0);
        let dot = |position: Fingering, fill: Color32, edge: Color32, ink: Color32| {
            if let Some(at) = center(position) {
                painter.circle(at, radius, fill, Stroke::new(2.0_f32, edge));
                painter.text(
                    at,
                    Align2::CENTER_CENTER,
                    position.fret,
                    FontId::new(radius * 1.15, Type::Button.font().family),
                    ink,
                );
            }
        };
        if let Some(scale) = scale {
            for string in strings {
                for fret in std::iter::once(0).chain(start + 1..=start + count) {
                    let position = Fingering {
                        string: *string as u32,
                        fret,
                    };
                    let degree = tuning.pitch_at(position).ok().and_then(|p| scale.degree(p));
                    if let (Some(degree), Some(at)) = (degree, center(position)) {
                        // The root is filled, so patterns can be found at a glance.
                        let fill = if degree == 0 { p.accent } else { p.canvas };
                        let edge = Stroke::new(1.6_f32, p.accent);
                        painter.circle(at, radius * 0.62, fill, edge);
                    }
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
                && let Some(at) = center(position)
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
                if let Some(at) = center(position) {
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
            && let Some(position) = response.interact_pointer_pos().map(position_at)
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

/// The beveled label in its notch. Returns whether it was clicked.
fn label(ui: &Ui, full: Rect, edge: f32, open: bool) -> bool {
    let compact = crate::ui::header::compact(ui.ctx());
    let size = if compact {
        vec2(162.0, 28.0)
    } else {
        vec2(176.0, 34.0)
    };
    let rect = Rect::from_center_size(pos2(full.center().x, edge), size);
    let p = Palette::of(ui);
    // The area is exactly the label, so controls beside and below it stay clickable.
    Area::new(Id::new("composer_fretboard_label"))
        .order(Order::Middle)
        .fixed_pos(rect.min)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            let text = if open {
                "Hide Fretboard"
            } else {
                "Show Fretboard"
            };
            let (_, response) = ui.allocate_exact_size(size, Sense::click());
            response.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, open, text));
            design::flat(response.clone());
            design::consume_keyboard_activation(&response);
            ui.set_clip_rect(full.expand2(vec2(0.0, 60.0)));
            let painter = ui.painter();
            let notch = notch(rect);
            let mut fill = Mesh::default();
            for (index, point) in notch.iter().enumerate() {
                fill.colored_vertex(pos2(point.x, edge - 1.0), p.canvas);
                fill.colored_vertex(*point, p.canvas);
                if index > 0 {
                    let at = index as u32 * 2;
                    fill.add_triangle(at - 2, at - 1, at);
                    fill.add_triangle(at - 1, at + 1, at);
                }
            }
            painter.add(Shape::mesh(fill));
            let mut line = vec![pos2(full.left(), edge)];
            line.extend(&notch);
            line.push(pos2(full.right(), edge));
            painter.add(Shape::line(line, Stroke::new(1.3_f32, p.outline)));

            let hovered = response.hovered() || response.has_focus();
            bevel(ui, rect, response.is_pointer_button_down_on(), hovered);
            let galley = painter.layout_no_wrap(text.into(), Type::Button.font(), p.text);
            let left = rect.center().x - (galley.size().x + 18.0) / 2.0;
            let arrow = pos2(left + galley.size().x + 13.0, rect.center().y);
            painter.galley(
                pos2(left, rect.center().y - galley.size().y / 2.0),
                galley,
                p.text,
            );
            let tip = if open { 2.5 } else { -2.5 };
            painter.add(Shape::line(
                vec![
                    arrow + vec2(-4.5, -tip),
                    arrow + vec2(0.0, tip),
                    arrow + vec2(4.5, -tip),
                ],
                Stroke::new(1.8_f32, p.accent),
            ));
            if response.has_focus() {
                painter.rect_stroke(
                    rect.expand(3.0),
                    size.y / 2.0 + 3.0,
                    Stroke::new(design::spacing::FOCUS, p.accent),
                    egui::StrokeKind::Inside,
                );
            }
            response.clicked()
        })
        .inner
}

/// The divider's curve below the label, from left to right.
fn notch(label: Rect) -> Vec<Pos2> {
    let center = label.center();
    let half = label.width() / 2.0 + 7.0;
    let depth = label.height() / 2.0 + 7.0;
    let curves = [
        [(-half - 16.0, 0.0), (-half - 3.0, 0.0), (-half + 1.0, 8.0)],
        [
            (-half + 1.0, 8.0),
            (-half + 9.0, depth),
            (-half + depth + 2.0, depth),
        ],
        [
            (half - depth - 2.0, depth),
            (half - 9.0, depth),
            (half - 1.0, 8.0),
        ],
        [(half - 1.0, 8.0), (half + 3.0, 0.0), (half + 16.0, 0.0)],
    ];
    let mut points = Vec::new();
    for [from, control, to] in curves {
        for step in 0..=10 {
            let t = step as f32 / 10.0;
            let mix = |a: f32, b: f32, c: f32| {
                a * (1.0 - t) * (1.0 - t) + 2.0 * b * t * (1.0 - t) + c * t * t
            };
            points.push(center + vec2(mix(from.0, control.0, to.0), mix(from.1, control.1, to.1)));
        }
    }
    points
}

/// A raised pill: lighter at the top, darker at the bottom, with a rim that catches the light.
fn bevel(ui: &Ui, rect: Rect, pressed: bool, hovered: bool) {
    let p = Palette::of(ui);
    let painter = ui.painter();
    let radius = rect.height() / 2.0;
    painter.add(
        egui::Shadow {
            offset: [0, 3],
            blur: 8,
            spread: 0,
            color: Color32::from_black_alpha(if pressed { 60 } else { 120 }),
        }
        .as_shape(rect, radius),
    );
    let dark = ui.visuals().dark_mode;
    let light = p
        .raised
        .lerp_to_gamma(Color32::WHITE, if dark { 0.15 } else { 0.7 });
    let deep = p.raised.lerp_to_gamma(Color32::BLACK, 0.12);
    let (top, bottom) = if pressed {
        (deep, p.raised)
    } else {
        (light, deep)
    };
    let half = |y: f32| {
        let from = y - rect.center().y;
        rect.width() / 2.0 - radius + (radius * radius - from * from).max(0.0).sqrt()
    };
    let mut face = Mesh::default();
    let steps = 24_u32;
    for step in 0..=steps {
        let share = step as f32 / steps as f32;
        let y = egui::lerp(rect.y_range(), share);
        let color = top.lerp_to_gamma(bottom, share);
        let reach = half(y);
        face.colored_vertex(pos2(rect.center().x - reach, y), color);
        face.colored_vertex(pos2(rect.center().x + reach, y), color);
        if step > 0 {
            let at = step * 2;
            face.add_triangle(at - 2, at - 1, at);
            face.add_triangle(at - 1, at + 1, at);
        }
    }
    painter.add(Shape::mesh(face));
    let rim = rect.shrink(1.6);
    let turn = |angle: f32| {
        let side = if angle.cos() < 0.0 { -1.0 } else { 1.0 };
        let inner = rim.height() / 2.0;
        rim.center()
            + vec2(
                side * (rim.width() / 2.0 - inner) + inner * angle.cos(),
                inner * angle.sin(),
            )
    };
    let points: Vec<_> = (0..=40)
        .map(|step| turn(std::f32::consts::TAU * step as f32 / 40.0))
        .collect();
    for pair in points.windows(2) {
        let share = ((pair[0].y + pair[1].y) / 2.0 - rim.top()) / rim.height();
        let (color, strength) = if share < 0.5 {
            (Color32::WHITE, (0.5 - share) * 0.7)
        } else {
            (Color32::BLACK, (share - 0.5) * 0.75)
        };
        painter.line_segment(
            [pair[0], pair[1]],
            Stroke::new(1.4_f32, color.gamma_multiply(strength)),
        );
    }
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0_f32, if hovered { p.accent } else { p.outline }),
        egui::StrokeKind::Middle,
    );
}
