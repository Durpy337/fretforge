//! Practice fretboard driven by stored score fingerings.
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Sense, Shape, Stroke, Ui, vec2};
use fretforge::{
    music::{EventKind, Fingering, Note, Tick, Track},
    transport::{Position, Timeline},
};
use uuid::Uuid;

use crate::ui::design::{Palette, Type};

#[derive(Default)]
pub(super) struct Fretboard {
    key: Option<(u64, Uuid)>,
    measures: Vec<Vec<usize>>,
    left: bool,
    upcoming: bool,
    labels: bool,
    pitches: bool,
    height: Option<f32>,
    position: u16,
}

fn fret_x(fret: u16, start: u16, end: u16, left: bool) -> f32 {
    let x = (fret - start) as f32 / (end - start).max(1) as f32;
    if left { 1.0 - x } else { x }
}

fn string_y(string: usize, count: usize) -> f32 {
    if count == 1 {
        0.5
    } else {
        1.0 - string as f32 / (count - 1) as f32
    }
}

pub(super) fn inlays(start: u16, end: u16, capo: u16) -> impl Iterator<Item = (u16, bool)> {
    (start.saturating_add(1)..=end).filter_map(move |fret| match (capo.saturating_add(fret)) % 12 {
        0 => Some((fret, true)),
        3 | 5 | 7 | 9 => Some((fret, false)),
        _ => None,
    })
}

impl Fretboard {
    pub fn window(&self, ui: &Ui, show_board: bool) -> egui::Window<'static> {
        let caption = ui.fonts_mut(|fonts| fonts.row_height(&Type::Secondary.font()));
        let spacing = ui.spacing();
        let height = if show_board {
            caption + spacing.interact_size.y + 2.0 * spacing.item_spacing.y + self.height()
        } else {
            caption
        };
        // The window's scroll area needs a viewport large enough for the board on its first frame.
        // egui keeps the user-resized dimensions for this window ID after that.
        egui::Window::new(Type::Body.text("Fretboard"))
            .default_size([560.0, height])
            .min_height(0.0)
            .frame(egui::Frame::window(ui.style()).inner_margin(egui::Margin::symmetric(8, 4)))
            .constrain_to(ui.clip_rect().shrink(6.0))
            .vscroll(true)
    }

    fn height(&self) -> f32 {
        self.height.unwrap_or(120.0)
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        generation: u64,
        track: &Track,
        capo: u16,
        timeline: &Timeline,
        (pos, next_measure): (Position, Option<usize>),
    ) {
        let Some(tuning) = &track.instrument.tuning else {
            ui.label("This instrument has no fretted tuning.");
            return;
        };
        if self.key != Some((generation, track.id)) {
            self.key = Some((generation, track.id));
            self.position = 0;
            self.measures = vec![Vec::new(); timeline.starts().len().saturating_sub(1)];
            for (index, event) in track.events.iter().enumerate() {
                self.measures[event.measure as usize].push(index);
            }
        }
        let mut height = self.height();
        let capo_label = if capo == 0 {
            String::new()
        } else {
            format!(" · Capo {capo}")
        };
        ui.label(Type::Secondary.text(format!(
            "{} · {}{capo_label}",
            crate::ui::design::count(tuning.open_strings().len(), "string"),
            crate::ui::design::count(tuning.fret_count(), "playable fret")
        )));
        ui.horizontal_wrapped(|ui| {
            crate::ui::design::checkbox(ui, &mut self.left, "Left-handed");
            crate::ui::design::checkbox(ui, &mut self.upcoming, "Upcoming notes");
            crate::ui::design::checkbox(ui, &mut self.labels, "Fret labels");
            crate::ui::design::checkbox(ui, &mut self.pitches, "Pitch labels");
            ui.add(
                egui::DragValue::new(&mut height)
                    .range(70.0..=240.0)
                    .prefix("Height "),
            );
        });
        self.height = Some(height);
        let Some(events) = self.measures.get(pos.measure) else {
            return;
        };
        let offset = pos.tick - timeline.starts()[pos.measure] as f64;
        let mut next = Tick::MAX;
        let mut active = Vec::<&Note>::new();
        for &index in events {
            let event = &track.events[index];
            if let EventKind::Chord(notes) = &event.kind {
                let start = f64::from(event.offset_ticks);
                if offset >= start && offset < start + f64::from(event.duration_ticks) {
                    active.extend(notes);
                } else if offset < start {
                    next = next.min(Tick::from(event.offset_ticks));
                }
            }
        }
        let next_events = if next == Tick::MAX && self.upcoming {
            next_measure
                .and_then(|measure| self.measures.get(measure))
                .map_or(&[][..], Vec::as_slice)
        } else {
            events
        };
        if next == Tick::MAX {
            next = next_events
                .iter()
                .filter_map(|&i| {
                    let event = &track.events[i];
                    matches!(event.kind, EventKind::Chord(_))
                        .then_some(Tick::from(event.offset_ticks))
                })
                .min()
                .unwrap_or(Tick::MAX);
        }
        let upcoming = next_events
            .iter()
            .filter_map(|&index| {
                let event = &track.events[index];
                if self.upcoming
                    && Tick::from(event.offset_ticks) == next
                    && let EventKind::Chord(notes) = &event.kind
                {
                    Some(notes.as_slice())
                } else {
                    None
                }
            })
            .flatten();
        let marked: Vec<_> = active
            .iter()
            .copied()
            .map(|note| (note, true))
            .chain(upcoming.map(|note| (note, false)))
            .collect();
        let max_fret = tuning.fret_count();
        let (lo, hi) = marked
            .iter()
            .filter_map(|(note, _)| note.fingering.map(|f| f.fret))
            .fold((u16::MAX, 0), |(lo, hi), f| (lo.min(f), hi.max(f)));
        let start = if max_fret > 16 && lo <= hi && (lo < self.position || hi > self.position + 12)
        {
            lo.saturating_sub(2).min(max_fret.saturating_sub(12))
        } else {
            self.position.min(max_fret.saturating_sub(12))
        };
        self.position = start;
        let end = if max_fret <= 16 {
            max_fret
        } else {
            (start + 12).max(hi).min(max_fret)
        };
        let strings = tuning.open_strings();
        let visible_height = height.max(strings.len().saturating_sub(1) as f32 * 14.0 + 34.0);
        egui::ScrollArea::vertical()
            .id_salt("practice_fretboard")
            .auto_shrink([false, true])
            .max_height(height)
            .show(ui, |ui| {
                let (rect, _) = ui.allocate_exact_size(
                    vec2(ui.available_width().max(120.0), visible_height),
                    Sense::hover(),
                );
                let board = Rect::from_min_max(
                    rect.left_top() + vec2(36.0, 14.0),
                    rect.right_bottom() - vec2(36.0, 20.0),
                );
                let x = |fret| egui::lerp(board.x_range(), fret_x(fret, start, end, self.left));
                let fret_center = |fret| (x(fret) + x(fret - 1)) * 0.5;
                let y =
                    |string: usize| egui::lerp(board.y_range(), string_y(string, strings.len()));
                let painter = ui.painter();
                let palette = Palette::of(ui);
                let ink = ui.visuals().text_color();
                let radius = (board.width() / (end - start).max(1) as f32 * 0.16).min(3.0);
                for (fret, double) in inlays(start, end, capo) {
                    let middle = Pos2::new(fret_center(fret), board.center().y);
                    let ink = palette.tertiary.gamma_multiply(0.46);
                    if double {
                        let gap = (board.height() * 0.19).min(12.0);
                        for offset in [-gap, gap] {
                            painter.circle_filled(middle + vec2(0.0, offset), radius, ink);
                        }
                    } else {
                        painter.circle_filled(middle, radius, ink);
                    }
                }
                let step = ((end - start) / 32).max(1) as usize;
                for fret in (start..end).step_by(step).chain(std::iter::once(end)) {
                    if ui.is_rect_visible(Rect::from_min_max(
                        egui::pos2(x(fret) - 1.0, board.top()),
                        egui::pos2(x(fret) + 1.0, board.bottom()),
                    )) {
                        painter.vline(
                            x(fret),
                            board.y_range(),
                            Stroke::new(
                                if fret == 0 { 3.0_f32 } else { 1.0_f32 },
                                ui.visuals().weak_text_color(),
                            ),
                        );
                        if self.labels || fret == start || fret == end {
                            painter.text(
                                egui::pos2(x(fret), board.bottom() + 6.0),
                                Align2::CENTER_TOP,
                                fret.to_string(),
                                FontId::proportional(10.0),
                                ink,
                            );
                        }
                    }
                }
                for (string, pitch) in strings.iter().enumerate() {
                    if y(string) < ui.clip_rect().top() - 12.0
                        || y(string) > ui.clip_rect().bottom() + 12.0
                    {
                        continue;
                    }
                    painter.hline(board.x_range(), y(string), Stroke::new(1.0_f32, ink));
                    let (label_x, align) = if self.left {
                        (board.right() + 10.0, Align2::LEFT_CENTER)
                    } else {
                        (board.left() - 10.0, Align2::RIGHT_CENTER)
                    };
                    painter.text(
                        egui::pos2(label_x, y(string)),
                        align,
                        pitch.to_string(),
                        FontId::proportional(11.0),
                        ink,
                    );
                }
                for &(note, sounding) in marked.iter().rev() {
                    if let Some(Fingering { string, fret }) = note.fingering
                        && (start..=end).contains(&fret)
                        && (string as usize) < strings.len()
                    {
                        let center = Pos2::new(
                            if fret <= start {
                                x(fret)
                            } else {
                                fret_center(fret)
                            },
                            y(string as usize),
                        );
                        let color = if sounding {
                            palette.playback
                        } else {
                            palette.marker
                        };
                        if fret == 0 {
                            painter.add(Shape::convex_polygon(
                                [
                                    vec2(0.0, -6.0),
                                    vec2(6.0, 0.0),
                                    vec2(0.0, 6.0),
                                    vec2(-6.0, 0.0),
                                ]
                                .map(|offset| center + offset)
                                .to_vec(),
                                palette.panel,
                                Stroke::new(1.8_f32, color),
                            ));
                        } else if sounding {
                            painter.circle_filled(center, 6.0, color);
                        } else {
                            painter.circle_stroke(center, 6.0, Stroke::new(2.0_f32, color));
                        }
                        if self.pitches {
                            painter.text(
                                center + vec2(0.0, -7.0),
                                Align2::CENTER_BOTTOM,
                                note.pitch.to_string(),
                                FontId::proportional(10.0),
                                ink,
                            );
                        }
                    }
                }
            });
        let unresolved = marked
            .iter()
            .filter(|(note, _)| note.fingering.is_none())
            .count();
        if unresolved > 0 {
            ui.label(format!(
                "{unresolved} active or upcoming notes have no stored fingering."
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_window_fits_the_fretboard_instead_of_clipping_it_or_reserving_extra_space() {
        use fretforge::project::Project;

        let project = Project::from_bytes(include_bytes!(
            "../../../tests/fixtures/switchyard-study.ffsong"
        ))
        .unwrap();
        let timeline = Timeline::new(&project.song);
        let context = egui::Context::default();
        crate::ui::design::initialize(&context, crate::ui::preferences::Theme::Dark, true);
        let mut fretboard = Fretboard::default();
        for frame in 0..3 {
            let output = context.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960.0, 540.0))),
                    ..egui::RawInput::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let window = fretboard
                            .window(ui, true)
                            .show(ui.ctx(), |ui| {
                                fretboard.show(
                                    ui,
                                    0,
                                    &project.song.tracks[0],
                                    0,
                                    &timeline,
                                    (timeline.position(0.0).unwrap(), None),
                                );
                            })
                            .unwrap();
                        if frame == 2 {
                            assert!((120.0..260.0).contains(&window.response.rect.height()));
                        }
                    });
                },
            );
            if frame == 2 {
                for pitch in ["E4", "B1"] {
                    assert!(output.shapes.iter().any(|shape| {
                        matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == pitch
                            && shape.clip_rect.contains_rect(text.visual_bounding_rect()))
                    }), "The initial window clips string {pitch}");
                }
            }
        }
    }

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
    fn left_hand_mirrors_frets_including_open_strings() {
        for fret in [0, 3, 7, 12] {
            assert!(
                (fret_x(fret, 0, 12, false) + fret_x(fret, 0, 12, true) - 1.0).abs() < f32::EPSILON
            );
        }
        assert_eq!(fret_x(12, 12, 24, false), 0.0);
        assert_eq!(fret_x(24, 12, 24, false), 1.0);
    }

    #[test]
    fn stored_string_order_scales_across_custom_and_standard_tunings()
    -> Result<(), fretforge::music::TuningError> {
        use fretforge::music::{Pitch, Tuning};
        for count in [1, 4, 6, 7, 8, 12] {
            let tuning = Tuning::new(
                (0..count)
                    .map(|i| Pitch(if i % 2 == 0 { 60 } else { 40 } + i))
                    .collect(),
                29,
            )?;
            let strings = tuning.open_strings();
            for (index, pitch) in strings.iter().enumerate() {
                assert_eq!(
                    *pitch,
                    tuning.pitch_at(Fingering {
                        string: index as u32,
                        fret: 0
                    })?
                );
                assert!((0.0..=1.0).contains(&string_y(index, strings.len())));
            }
            assert_eq!(
                string_y(0, strings.len()),
                if count == 1 { 0.5 } else { 1.0 }
            );
        }
        Ok(())
    }
}
