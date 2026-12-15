//! Practice fretboard driven by stored score fingerings.
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, vec2};
use fretforge::{
    music::{EventKind, Fingering, Note, Tick, Track},
    transport::{Position, Timeline},
};
use uuid::Uuid;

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

impl Fretboard {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        generation: u64,
        track: &Track,
        timeline: &Timeline,
        pos: Position,
        next_measure: Option<usize>,
    ) {
        ui.collapsing("Fretboard", |ui| {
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
            let mut height = self.height.unwrap_or(120.0);
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.left, "Left-handed");
                ui.checkbox(&mut self.upcoming, "Upcoming notes");
                ui.checkbox(&mut self.labels, "Fret labels");
                ui.checkbox(&mut self.pitches, "Pitch labels");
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
            let start =
                if max_fret > 16 && lo <= hi && (lo < self.position || hi > self.position + 12) {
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
            let visible_height = height.max(strings.len() as f32 * 14.0 + 24.0);
            egui::ScrollArea::vertical()
                .id_salt("practice_fretboard")
                .max_height(height)
                .show(ui, |ui| {
                    let (rect, _) = ui.allocate_exact_size(
                        vec2(ui.available_width().max(120.0), visible_height),
                        Sense::hover(),
                    );
                    let board = Rect::from_min_max(
                        rect.left_top() + vec2(36.0, 14.0),
                        rect.right_bottom() - vec2(36.0, 15.0),
                    );
                    let x = |fret| egui::lerp(board.x_range(), fret_x(fret, start, end, self.left));
                    let y = |string: usize| {
                        egui::lerp(board.y_range(), string_y(string, strings.len()))
                    };
                    let painter = ui.painter();
                    let ink = ui.visuals().text_color();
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
                                    (x(fret) + x(fret - 1)) * 0.5
                                },
                                y(string as usize),
                            );
                            if sounding {
                                painter.circle_filled(center, 6.0, Color32::from_rgb(43, 174, 106));
                            } else {
                                painter.circle_stroke(
                                    center,
                                    6.0,
                                    Stroke::new(2.0_f32, Color32::from_rgb(200, 136, 37)),
                                );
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
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
