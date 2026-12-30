//! The fretboard at the bottom of Practice and Composer, and the label that shows or hides it.
use eframe::egui::{
    self, Align2, Area, Color32, FontId, Id, Mesh, Order, Pos2, Rect, Sense, Shape, Stroke, Ui,
    UiBuilder, WidgetInfo, WidgetType, emath::easing, pos2, text::LayoutJob, vec2,
};
use fretforge::music::{Fingering, Pitch, Tuning};

use super::toolbar;
use crate::ui::design::{self, Palette, Type, tooltips};

const SLIDE: f32 = 0.22;
/// Space above the strings for the notch and a line of text.
const HEAD: f32 = 38.0;
const FOOT: f32 = 26.0;
/// Room for the string names and for clicking open strings.
const NUT: f32 = 46.0;
const EDGE: f32 = 20.0;
/// Height of the strings unless it is changed.
pub(super) const HEIGHT: f32 = 170.0;
/// How far the curve around the label reaches below the divider.
pub(super) const NOTCH: f32 = 24.0;
/// How far the label reaches above the divider, with a little space. Scroll bars stay out of it.
pub(super) const RISE: f32 = 20.0;

/// How a fretboard is turned and labelled. Shared by Practice and Composer.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(in crate::ui) struct Turn {
    /// The nut is at the right. Diagrams follow this too.
    pub left_handed: bool,
    /// The lowest string is at the top.
    pub flipped: bool,
    /// Notes show their name, such as B3, instead of their fret.
    pub names: bool,
}

impl Turn {
    /// What stands on a note.
    pub fn text(self, pitch: Option<Pitch>, fret: u16) -> String {
        match pitch.filter(|_| self.names) {
            Some(pitch) => pitch.to_string(),
            None => fret.to_string(),
        }
    }

    /// The options that every fretboard has.
    pub fn controls(&mut self, ui: &mut Ui) {
        let labels = [(false, "Fret numbers"), (true, "Note names")];
        design::choices(ui, &mut self.names, &labels);
        ui.add_space(2.0);
        design::checkbox(ui, &mut self.left_handed, "Left-handed");
        let flip = design::checkbox(ui, &mut self.flipped, "Flip strings");
        tooltips::show(
            &flip,
            "Puts the lowest string at the top, as you see it on your own guitar",
        );
    }
}

/// The area at the bottom of a page.
pub(super) struct Dock {
    /// Where the page above it ends.
    pub edge: f32,
    /// Whether the label was pressed.
    pub pressed: bool,
    /// The place to draw in and the distance of the strings, while anything is visible.
    pub inside: Option<(Ui, Rect, f32)>,
}

/// Draws the divider with its label, and the empty area below it. Without strings it only has
/// room for a line of text.
pub(super) fn dock(
    ui: &mut Ui,
    name: &str,
    full: Rect,
    open: bool,
    strings: usize,
    tallest: f32,
) -> Dock {
    let id = ui.id().with(name);
    let time = if ui.style().animation_time > 0.0 {
        SLIDE
    } else {
        0.0
    };
    let share = ui
        .ctx()
        .animate_bool_with_time_and_easing(id, open, time, easing::cubic_out);
    // Small windows get a smaller board, so some of the score always stays visible.
    let room = (full.height() * 0.56 - HEAD - FOOT).clamp(60.0, tallest.max(60.0));
    let gap = (room / strings.max(1) as f32).clamp(9.0, (tallest / 6.0).max(27.0));
    let height = match strings {
        0 => HEAD,
        count => HEAD + FOOT + gap * count as f32,
    };
    let edge = full.bottom() - (height * share).round();
    let inside = (share > 0.0).then(|| {
        let area = Rect::from_min_max(pos2(full.left(), edge), full.max);
        ui.painter().rect_filled(area, 0, Palette::of(ui).panel);
        // The board keeps its size and slides, so nothing is squeezed on the way.
        let board = Rect::from_min_size(area.min, vec2(full.width(), height));
        let mut child = ui.new_child(UiBuilder::new().id_salt((name, "neck")).max_rect(board));
        child.set_clip_rect(area.intersect(ui.clip_rect()));
        (child, board, gap)
    });
    Dock {
        edge,
        pressed: label(ui, id, full, edge, open),
        inside,
    }
}

/// The line above the strings: a text, more facts, and the options at the right.
pub(super) fn header(
    ui: &mut Ui,
    dock: Rect,
    title: String,
    facts: &[String],
    options: Option<&mut dyn FnMut(&mut Ui)>,
) {
    const WIDTH: f32 = 88.0;
    let right = dock.right_top() + vec2(-EDGE, 3.0);
    let place = Rect::from_min_max(right - vec2(WIDTH, 0.0), right + vec2(0.0, toolbar::HIT));
    if let Some(options) = options {
        let mut child = ui.new_child(UiBuilder::new().id_salt("options").max_rect(place));
        let (label, caption) = ("Fretboard options", "Options");
        let button = toolbar::toolbar_button(&mut child, label, caption, None, WIDTH, true, None);
        // It opens over the score, so the effect on the fretboard can be seen.
        egui::Popup::menu(&button)
            .align(egui::RectAlign::TOP_END)
            .align_alternatives(&[])
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(230.0);
                // Only the space above is free. A video below would cover the menu.
                let room = place.top() - ui.ctx().content_rect().top() - 32.0;
                egui::ScrollArea::vertical()
                    .max_height(room.max(60.0))
                    .show(ui, options);
            });
    }
    let p = Palette::of(ui);
    // The label on the divider stays free.
    let half = dock.width() / 2.0 - 104.0;
    let write = |text: String, room: f32| {
        let mut job = LayoutJob::simple_singleline(text, Type::Body.font(), p.secondary);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
        ui.painter().layout_job(job)
    };
    let galley = write(title, half - EDGE);
    let y = place.center().y - galley.size().y / 2.0;
    ui.painter()
        .galley(pos2(dock.left() + EDGE, y), galley, p.secondary);
    let end = place.left() - 12.0;
    let room = end - dock.right() + half;
    if !facts.is_empty() && room > 48.0 {
        let galley = write(facts.join("  \u{b7}  "), room);
        let at = pos2(end - galley.size().x, y);
        ui.painter().galley(at, galley, p.secondary);
    }
}

/// Measures of a fretboard. Everything is worked out for right-handed players and mirrored when
/// it is drawn.
pub(super) struct Board<'a> {
    tuning: &'a Tuning,
    /// From the top row to the bottom one.
    pub strings: Vec<usize>,
    dock: Rect,
    rect: Rect,
    gap: f32,
    turn: Turn,
    pub start: u16,
    pub count: u16,
    width: f32,
}

impl<'a> Board<'a> {
    /// `strings` go from the highest to the lowest.
    pub fn new(dock: Rect, gap: f32, tuning: &'a Tuning, strings: &[usize], turn: Turn) -> Self {
        let mut strings = strings.to_vec();
        if turn.flipped {
            strings.reverse();
        }
        let rect = Rect::from_min_max(
            dock.left_top() + vec2(EDGE + NUT, HEAD),
            pos2(
                dock.right() - EDGE,
                dock.top() + HEAD + gap * strings.len() as f32,
            ),
        );
        let count = ((rect.width() / 40.0) as u16)
            .clamp(5, 36)
            .min(tuning.fret_count().max(1));
        Self {
            tuning,
            strings,
            dock,
            rect,
            gap,
            turn,
            start: 0,
            count,
            width: rect.width() / f32::from(count),
        }
    }

    /// Goes to the remembered place on a long neck, and on to frets that are out of view.
    pub fn follow(&mut self, start: &mut u16, frets: Option<(u16, u16)>, margin: u16) {
        if let Some((low, high)) = frets {
            if high > *start + self.count {
                *start = (high + margin).saturating_sub(self.count);
            }
            if low <= *start {
                *start = low.saturating_sub(1 + margin);
            }
        }
        let last = self.tuning.fret_count().saturating_sub(self.count);
        *start = (*start).min(last);
        self.start = *start;
    }

    fn turned(&self, x: f32) -> f32 {
        if self.turn.left_handed {
            self.dock.left() + self.dock.right() - x
        } else {
            x
        }
    }

    fn turned_rect(&self, rect: Rect) -> Rect {
        let sides = [self.turned(rect.left()), self.turned(rect.right())];
        Rect::from_x_y_ranges(
            sides[0].min(sides[1])..=sides[0].max(sides[1]),
            rect.y_range(),
        )
    }

    fn line(&self, fret: u16) -> f32 {
        self.rect.left() + f32::from(fret - self.start) * self.width
    }

    fn row(&self, row: usize) -> f32 {
        self.rect.top() + self.gap * (row as f32 + 0.5)
    }

    fn frets(&self) -> std::ops::RangeInclusive<u16> {
        self.start + 1..=self.start + self.count
    }

    /// Every position in view, with open strings.
    pub fn positions(&self) -> impl Iterator<Item = Fingering> {
        self.strings.iter().flat_map(|string| {
            std::iter::once(0)
                .chain(self.frets())
                .map(|fret| Fingering {
                    string: *string as u32,
                    fret,
                })
        })
    }

    pub fn center(&self, at: Fingering) -> Option<Pos2> {
        let mut strings = self.strings.iter();
        let row = strings.position(|string| *string == at.string as usize)?;
        let x = if at.fret == 0 {
            self.rect.left() - 9.0
        } else if self.frets().contains(&at.fret) {
            self.line(at.fret) - self.width / 2.0
        } else {
            return None;
        };
        Some(pos2(self.turned(x), self.row(row)))
    }

    /// The area that belongs to frets and open strings.
    pub fn area(&self) -> Rect {
        self.turned_rect(self.rect.with_min_x(self.rect.left() - NUT))
    }

    pub fn position_at(&self, point: Pos2) -> Fingering {
        let row = ((point.y - self.rect.top()) / self.gap).max(0.0) as usize;
        let x = self.turned(point.x) - self.rect.left();
        let fret = if x < 0.0 {
            0
        } else {
            (self.start + 1 + (x / self.width) as u16).min(self.start + self.count)
        };
        Fingering {
            string: self.strings[row.min(self.strings.len() - 1)] as u32,
            fret,
        }
    }

    pub fn radius(&self) -> f32 {
        (self.gap * 0.44).min(11.0)
    }

    /// A note with a short text.
    pub fn dot(
        &self,
        ui: &Ui,
        at: Fingering,
        text: String,
        (fill, edge, ink): (Color32, Color32, Color32),
    ) {
        let Some(center) = self.center(at) else {
            return;
        };
        let radius = self.radius();
        let size = if text.len() > 2 { 0.95 } else { 1.15 };
        let font = FontId::new(radius * size, Type::Button.font().family);
        let painter = ui.painter();
        painter.circle(center, radius, fill, Stroke::new(2.0_f32, edge));
        painter.text(center, Align2::CENTER_CENTER, text, font, ink);
    }

    /// The empty neck. `active` is the string with the cursor. Without `numbers` only the first
    /// and the last fret have one.
    pub fn paint(&self, ui: &Ui, capo: u16, active: Option<u32>, numbers: bool) {
        let p = Palette::of(ui);
        let painter = ui.painter();
        let (rect, end) = (self.rect, self.start + self.count);
        painter.rect_filled(self.turned_rect(rect), 4, p.canvas);
        for (fret, double) in inlays(self.start, end, capo) {
            let x = self.turned(self.line(fret) - self.width / 2.0);
            let radius = (self.gap * 0.16).min(4.0);
            let spread = if double { rect.height() * 0.25 } else { 0.0 };
            for y in [rect.center().y - spread, rect.center().y + spread] {
                painter.circle_filled(pos2(x, y), radius, p.tertiary.gamma_multiply(0.35));
            }
        }
        for fret in self.start..=end {
            let nut = fret == 0;
            painter.vline(
                self.turned(self.line(fret)),
                rect.y_range(),
                Stroke::new(
                    if nut { 3.0_f32 } else { 1.2 },
                    if nut { p.text } else { p.border },
                ),
            );
            if fret > self.start && (numbers || fret == self.start + 1 || fret == end) {
                let x = self.turned(self.line(fret) - self.width / 2.0);
                painter.text(
                    pos2(x, rect.bottom() + 5.0),
                    Align2::CENTER_TOP,
                    fret,
                    FontId::proportional(11.0),
                    p.tertiary,
                );
            }
        }
        let align = if self.turn.left_handed {
            Align2::LEFT_CENTER
        } else {
            Align2::RIGHT_CENTER
        };
        for (row, string) in self.strings.iter().enumerate() {
            let y = self.row(row);
            let active = active == Some(*string as u32);
            // Lower strings are thicker.
            let depth = if self.turn.flipped {
                self.strings.len() - 1 - row
            } else {
                row
            };
            let ink = if active { p.accent } else { p.secondary };
            painter.hline(
                self.turned_rect(rect.with_min_x(rect.left() - 16.0))
                    .x_range(),
                y,
                Stroke::new(0.9 + depth as f32 * 0.2, ink),
            );
            painter.text(
                pos2(self.turned(rect.left() - 27.0), y),
                align,
                self.tuning.open_strings()[*string],
                FontId::proportional(11.0),
                ink,
            );
        }
    }
}

fn inlays(start: u16, end: u16, capo: u16) -> impl Iterator<Item = (u16, bool)> {
    (start.saturating_add(1)..=end).filter_map(move |fret| match (capo.saturating_add(fret)) % 12 {
        0 => Some((fret, true)),
        3 | 5 | 7 | 9 => Some((fret, false)),
        _ => None,
    })
}

/// The beveled label in its notch. Returns whether it was clicked.
fn label(ui: &Ui, id: Id, full: Rect, edge: f32, open: bool) -> bool {
    let compact = crate::ui::header::compact(ui.ctx());
    let size = if compact {
        vec2(162.0, 28.0)
    } else {
        vec2(176.0, 34.0)
    };
    let rect = Rect::from_center_size(pos2(full.center().x, edge), size);
    let p = Palette::of(ui);
    // The area is exactly the label, so controls beside and below it stay clickable.
    Area::new(id.with("label"))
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

#[cfg(test)]
mod tests {
    use super::*;
    use fretforge::music::Pitch;

    #[test]
    fn fretboard_inlays_repeat_by_octave_and_stay_at_physical_frets_with_a_capo() {
        assert_eq!(
            inlays(0, 27, 0).collect::<Vec<_>>(),
            [
                (3, false),
                (5, false),
                (7, false),
                (9, false),
                (12, true),
                (15, false),
                (17, false),
                (19, false),
                (21, false),
                (24, true),
                (27, false)
            ]
        );
        assert_eq!(
            inlays(9, 23, 2).collect::<Vec<_>>(),
            [
                (10, true),
                (13, false),
                (15, false),
                (17, false),
                (19, false),
                (22, true)
            ]
        );
        assert_eq!(inlays(0, 0, 12).count(), 0);
    }

    #[test]
    fn every_turn_of_the_neck_finds_the_frets_that_are_drawn() {
        let open = [40, 45, 50, 55, 59, 64].map(Pitch).to_vec();
        let tuning = Tuning::new(open, 24).unwrap();
        let dock = Rect::from_min_size(pos2(50.0, 300.0), vec2(700.0, 220.0));
        let strings = [5, 4, 3, 2, 1, 0];
        for left_handed in [false, true] {
            for flipped in [false, true] {
                let turn = Turn {
                    left_handed,
                    flipped,
                    ..Turn::default()
                };
                let mut board = Board::new(dock, 25.0, &tuning, &strings, turn);
                for frets in [None, Some((20, 24)), Some((1, 3))] {
                    let mut start = 0;
                    board.follow(&mut start, frets, 2);
                    if let Some((low, high)) = frets {
                        assert!(board.frets().contains(&low) && board.frets().contains(&high));
                    }
                    for at in board.positions() {
                        let center = board.center(at).unwrap();
                        assert!(board.area().contains(center));
                        assert_eq!(board.position_at(center), at, "{turn:?}");
                    }
                }
                let at = |string, fret| board.center(Fingering { string, fret }).unwrap();
                assert_eq!(at(0, 0).x > at(0, 3).x, left_handed);
                assert_eq!(at(0, 0).y < at(5, 0).y, flipped);
            }
        }
    }

    #[test]
    fn notes_show_their_fret_or_their_name() {
        let open = [40, 45, 50, 55, 59, 64].map(Pitch).to_vec();
        let tuning = Tuning::new(open, 24).unwrap();
        let on_a = Fingering {
            string: 1,
            fret: 14,
        };
        let pitch = tuning.pitch_at(on_a).ok();
        let mut turn = Turn::default();
        assert_eq!(turn.text(pitch, on_a.fret), "14");
        turn.names = true;
        assert_eq!(turn.text(pitch, on_a.fret), "B3");
        assert_eq!(turn.text(None, on_a.fret), "14");
    }
}
