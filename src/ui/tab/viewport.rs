//! Viewport state, geometry cache, follow behavior, and score hit testing.
use std::{cell::RefCell, collections::HashMap};

use eframe::egui::{self, Color32, FontId, Pos2, Rect, ScrollArea, Sense, Ui, Vec2};
use fretforge::{
    music::{Song, Tick, Track},
    transport::{Position, Timeline},
};
use uuid::Uuid;

use super::{
    Display,
    layout::{Hit, Layout, Mode, Options},
    paint::{Overlay, Scene},
    score::TabScore,
};

type ScoreKey = (u64, Uuid, bool);
type Selection = (Tick, Option<Uuid>);

pub(super) enum Interaction {
    Seek(Selection),
    Boundary(Tick),
    Range(Tick, Tick),
}

#[derive(Default)]
pub(super) struct Cache {
    score: Option<(ScoreKey, TabScore)>,
    layout: Option<Layout>,
}

impl Cache {
    pub fn interpret(
        &mut self,
        generation: u64,
        song: &Song,
        track: &Track,
        timeline: &Timeline,
        readable_midi: bool,
    ) -> bool {
        let readable_midi = readable_midi && track.performance.is_some();
        let key = (generation, track.id, readable_midi);
        if self
            .score
            .as_ref()
            .is_some_and(|(cached, _)| *cached == key)
        {
            return true;
        }
        self.score = TabScore::new(song, track, timeline).map(|mut score| {
            if readable_midi {
                score.use_readable_midi();
            }
            (key, score)
        });
        self.layout = None;
        self.score.is_some()
    }

    pub fn score(&self) -> Option<&TabScore> {
        self.score.as_ref().map(|(_, score)| score)
    }

    pub(super) fn layout(
        &mut self,
        options: Options,
        width: impl Fn(&str, f32) -> f32,
    ) -> Option<(&TabScore, &Layout)> {
        let (_, score) = self.score.as_ref()?;
        if self
            .layout
            .as_ref()
            .is_none_or(|layout| layout.options != options)
        {
            self.layout = Some(Layout::new(score, options, width));
        }
        Some((score, self.layout.as_ref()?))
    }
}

#[derive(Default)]
pub(super) struct Viewport {
    pub cache: Cache,
    pub selected: Option<Selection>,
    pub suspended: bool,
    pub reveal: bool,
    pub loop_range: Option<(Tick, Tick)>,
    pub select_loop: bool,
    drag_start: Option<Tick>,
    offset: Vec2,
    rect: Option<Rect>,
    last_tick: Option<f64>,
    scrollbar_drag: bool,
}

impl Viewport {
    pub fn resume_on_navigation(&mut self, enabled: bool, playing: bool) {
        if enabled && playing {
            self.suspended = false;
            self.reveal = true;
        }
    }
    pub fn wheel_zoom(&self, ui: &Ui) -> Option<f32> {
        let rect = self.rect?;
        ui.input(|input| {
            (input.modifiers.ctrl
                && input.pointer.hover_pos().is_some_and(|p| rect.contains(p))
                && input.raw_scroll_delta.y != 0.0)
                .then(|| (input.raw_scroll_delta.y * 0.0025).exp().clamp(0.6, 1.6))
        })
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        display: &Display,
        pos: Option<Position>,
        playing: bool,
        discontinuity: bool,
    ) -> Option<Interaction> {
        if !self.select_loop {
            self.drag_start = None;
        }
        let font_size = egui::TextStyle::Body.resolve(ui.style()).size;
        let font_measurement = ui.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(
                    "0123456789 E4 Palm mute".into(),
                    FontId::proportional(font_size),
                    Color32::WHITE,
                )
                .size()
        });
        let options = Options {
            width: if display.mode == Mode::Wrapped {
                (ui.available_width() - 18.0).floor().max(120.0)
            } else {
                0.0
            },
            zoom: display.zoom,
            mode: display.mode,
            techniques: display.techniques,
            source_effects: display.source_effects,
            rhythm: display.rhythm,
            changes_only: display.changes_only,
            font_size,
            font_measurement,
            pixels_per_point: ui.ctx().pixels_per_point(),
        };
        let previous = self
            .cache
            .layout
            .as_ref()
            .filter(|layout| layout.options != options);
        let anchor = previous.map(|layout| layout.anchor_tick(self.offset));
        let visible_cursor = previous.and_then(|layout| {
            let (_, cursor) = layout.point_at(pos?.tick)?;
            let size = self.rect?.size();
            let relative = cursor.to_vec2() - self.offset;
            (display.auto_follow
                && !self.suspended
                && relative.x >= 0.0
                && relative.x <= size.x
                && relative.y >= -layout.staff_height
                && relative.y <= size.y)
                .then_some(relative.y)
        });
        let metrics = RefCell::new(HashMap::<(String, u32), f32>::new());
        let (score, layout) = self.cache.layout(options, |text, size| {
            let key = (text.to_owned(), size.to_bits());
            *metrics.borrow_mut().entry(key).or_insert_with(|| {
                ui.fonts_mut(|fonts| {
                    fonts
                        .layout_no_wrap(text.to_owned(), FontId::proportional(size), Color32::WHITE)
                        .size()
                        .x
                })
            })
        })?;
        let height = ui.available_height().max(100.0);
        let size = self
            .rect
            .map_or(ui.available_size(), |r| r.size())
            .max(egui::vec2(1.0, 1.0));
        let limit = (layout.size - size).max(Vec2::ZERO);
        let manual = self.rect.is_some_and(|rect| {
            ui.input(|input| {
                if !input.pointer.any_down() {
                    self.scrollbar_drag = false;
                }
                let Some(pointer) = input.pointer.hover_pos() else {
                    return self.scrollbar_drag;
                };
                let wheel = rect.contains(pointer)
                    && !input.modifiers.ctrl
                    && input.raw_scroll_delta != Vec2::ZERO;
                if let Some(origin) = input.pointer.press_origin()
                    && input.pointer.any_down()
                    && rect.expand(18.0).contains(origin)
                    && ((limit.y > 0.0 && origin.x >= rect.right() - 10.0)
                        || (limit.x > 0.0 && origin.y >= rect.bottom() - 10.0))
                {
                    self.scrollbar_drag = true;
                }
                wheel || self.scrollbar_drag
            })
        });
        if manual && display.auto_follow {
            self.suspended = true;
            self.reveal = false;
        }
        let mut desired = anchor.and_then(|tick| {
            let (system, _) = layout.point_at(tick as f64)?;
            Some(if display.mode == Mode::Wrapped {
                egui::vec2(0.0, layout.systems[system].top)
            } else {
                egui::vec2(
                    layout.measures[layout.measure_at(tick as f64)].x - layout.gutter,
                    self.offset.y,
                )
            })
        });
        // egui restores scroll offsets by widget ID. A newly opened score starts at its own beginning.
        if self.rect.is_none() {
            desired = Some(Vec2::ZERO);
        }
        if let (Some(relative_y), Some(pos)) = (visible_cursor, pos)
            && let Some((system, cursor)) = layout.point_at(pos.tick)
        {
            let offset = desired.get_or_insert(self.offset);
            let staff_room = (height - layout.staff_height - 8.0).max(height * 0.25);
            offset.y =
                (cursor.y - relative_y.clamp(0.0, staff_room)).max(layout.systems[system].top);
        }
        if let Some(pos) = pos
            && display.auto_follow
            && !self.suspended
            && self.drag_start.is_none()
            && !manual
            && (playing || self.reveal || discontinuity)
        {
            let start = desired.unwrap_or(self.offset).clamp(Vec2::ZERO, limit);
            let horizontal = display.mode == Mode::Horizontal;
            let region = if horizontal {
                display.horizontal_anchor
            } else {
                display.follow_region
            };
            let mut goal =
                follow_goal(layout, pos.tick, start, size, region).clamp(Vec2::ZERO, limit);
            let jump = self.reveal
                || self.last_tick.is_some_and(|tick| {
                    pos.tick + 0.01 < tick || (goal.x - start.x).abs() > size.x
                });
            if horizontal && (display.smooth_horizontal_follow || jump || discontinuity) {
                goal.x = horizontal_offset(layout, pos.tick, size.x, region);
                desired = Some(goal);
                self.reveal = false;
            } else if discontinuity {
                desired = Some(goal);
                self.reveal = false;
            } else {
                let distance = goal - start;
                if distance.length() > 0.5 {
                    let dt = ui
                        .input(|input| input.stable_dt)
                        .clamp(1.0 / 120.0, 1.0 / 15.0);
                    desired = Some(start + distance * (1.0 - (-13.0 * dt).exp()));
                    ui.ctx().request_repaint();
                } else if self.reveal {
                    desired = Some(goal);
                    self.reveal = false;
                }
            }
        }
        self.last_tick = pos.map(|pos| pos.tick);
        if display.mode == Mode::Horizontal && layout.size.y <= height - 24.0 {
            let hovered = self.rect.is_some_and(|r| ui.rect_contains_pointer(r));
            if hovered {
                ui.input_mut(|input| {
                    if !input.modifiers.ctrl && input.smooth_scroll_delta.x == 0.0 {
                        input.smooth_scroll_delta.x = input.smooth_scroll_delta.y;
                        input.smooth_scroll_delta.y = 0.0;
                    }
                });
            }
        }

        let mut area = ScrollArea::both()
            .id_salt("tablature_viewport")
            .max_height(height)
            .auto_shrink([false, false])
            .scroll_source(egui::scroll_area::ScrollSource {
                drag: false,
                ..Default::default()
            });
        if let Some(offset) = desired {
            area = area.scroll_offset(offset.max(Vec2::ZERO));
        }
        let viewport_left = ui.available_rect_before_wrap().left();
        let output = area.show_viewport(ui, |ui, visible| {
            let sense = if self.select_loop {
                Sense::click_and_drag()
            } else {
                Sense::click()
            };
            let (rect, response) = ui.allocate_exact_size(layout.size, sense);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Other,
                    true,
                    if score.strings.is_empty() {
                        "Pitch and rhythm score"
                    } else {
                        "Tablature score"
                    },
                )
            });
            let mut origin = rect.min;
            if display.mode == Mode::Horizontal {
                // ScrollArea rounds its child widget origin. The score is a
                // canvas, so use the fractional offset for ink and hit tests.
                origin.x = viewport_left - visible.left();
            }
            let scene = Scene {
                score,
                layout,
                origin,
                bounds: visible,
            };
            let to_content = |screen: Pos2| screen - origin.to_vec2();
            let hit_at = |local: Pos2| {
                if display.mode == Mode::Horizontal && local.x < visible.left() + layout.gutter {
                    None
                } else {
                    layout.hit(score, local)
                }
            };
            let pointer = response.hover_pos().map(to_content);
            let hovered = pointer.and_then(hit_at);
            let boundary = |point: Pos2| {
                let local = to_content(point);
                match hit_at(local)? {
                    Hit::Note { tick, .. } => Some(tick),
                    Hit::Mark {
                        measure, column, ..
                    } => Some(layout.measures[measure].columns[column].tick),
                    Hit::Measure(index) => {
                        let spec = &score.measures[index];
                        let geo = &layout.measures[index];
                        let unit = Tick::from(spec.beat_ticks).max(1);
                        let snap = (0..=(spec.end - spec.start) / unit)
                            .map(|beat| spec.start + beat * unit);
                        snap.min_by(|&a, &b| {
                            let x = |t: Tick| {
                                if t == spec.start {
                                    geo.x
                                } else if t == spec.end {
                                    geo.x + geo.width
                                } else {
                                    geo.x_at(t as f64, spec.end, 6.0 * layout.metrics.unit)
                                }
                            };
                            (x(a) - local.x).abs().total_cmp(&(x(b) - local.x).abs())
                        })
                    }
                }
            };
            if self.select_loop && response.drag_started() {
                self.drag_start = ui
                    .input(|input| input.pointer.press_origin())
                    .and_then(boundary);
            }
            let drag_tick = self
                .drag_start
                .zip(response.interact_pointer_pos().and_then(boundary));
            scene.paint(
                ui,
                &Overlay {
                    position: pos,
                    hovered,
                    selected: self.selected,
                    loop_range: drag_tick
                        .map(|(a, b)| (a.min(b), a.max(b)))
                        .or(self.loop_range),
                    cursor: Color32::from_rgb(
                        display.cursor[0],
                        display.cursor[1],
                        display.cursor[2],
                    ),
                    thickness: display.thickness,
                    highlight_measure: display.highlight_measure,
                    high_contrast: display.high_contrast,
                },
            );

            if let Some(local) = pointer {
                let text = (match hovered {
                    Some(Hit::Note {
                        measure,
                        column,
                        glyph,
                        ..
                    }) => {
                        let g = &layout.measures[measure].columns[column].glyphs[glyph];
                        Some(
                            score.measures[measure].columns[column].events[g.event].notes[g.note]
                                .description
                                .clone(),
                        )
                    }
                    Some(Hit::Mark {
                        measure,
                        column,
                        mark,
                    }) => {
                        let g = &layout.measures[measure].columns[column].marks[mark];
                        let note =
                            &score.measures[measure].columns[column].events[g.event].notes[g.note];
                        let mark = &note.marks[g.mark];
                        let mut tooltip = mark.tooltip();
                        if mark.symbol == super::symbols::Symbol::Imported {
                            tooltip.push_str(&format!(
                                "\nMeasure {} · tick {} · fret or pitch {} · note {}",
                                measure + 1,
                                layout.measures[measure].columns[column].tick,
                                note.label,
                                note.id
                            ));
                        }
                        Some(tooltip)
                    }
                    _ => None,
                })
                .or_else(|| scene.link_tooltip(local))
                .or_else(|| match hovered {
                    Some(Hit::Measure(index)) => Some(format!("Seek to measure {}", index + 1)),
                    _ => None,
                });
                if let Some(text) = text {
                    response.clone().on_hover_text(text);
                }
            }
            if self.select_loop && response.drag_stopped() {
                self.drag_start = None;
                return drag_tick
                    .filter(|(a, b)| a != b)
                    .map(|(a, b)| Interaction::Range(a.min(b), a.max(b)));
            }
            if !response.clicked() {
                return None;
            }
            if self.select_loop {
                return boundary(response.interact_pointer_pos()?).map(Interaction::Boundary);
            }
            let local = to_content(response.interact_pointer_pos()?);
            Some(Interaction::Seek(match hit_at(local)? {
                Hit::Note { id, tick, .. } => (tick, Some(id)),
                Hit::Measure(index) => (score.measures[index].start, None),
                Hit::Mark {
                    column, measure, ..
                } => (layout.measures[measure].columns[column].tick, None),
            }))
        });
        self.offset = output.state.offset;
        self.rect = Some(output.inner_rect);
        output.inner
    }
}

pub(super) fn horizontal_offset(layout: &Layout, tick: f64, width: f32, anchor: f32) -> f32 {
    let fixed = layout.gutter.min(width);
    let target = fixed + (width - fixed) * anchor;
    layout.point_at(tick).map_or(0.0, |(_, point)| {
        (point.x - target).clamp(0.0, (layout.size.x - width).max(0.0))
    })
}

pub(super) fn follow_goal(
    layout: &Layout,
    tick: f64,
    offset: Vec2,
    size: Vec2,
    region: f32,
) -> Vec2 {
    let Some((index, point)) = layout.point_at(tick) else {
        return offset;
    };
    let system = &layout.systems[index];
    let mut goal = offset;
    let margin = 18.0;
    let top = point.y - 15.0;
    let bottom = point.y + layout.staff_height + 15.0;
    if layout.options.mode == Mode::Wrapped {
        let (top, bottom) = if system.height + margin <= size.y {
            (system.top, system.top + system.height)
        } else {
            (top, bottom.min(top + size.y - margin))
        };
        if top < offset.y {
            goal.y = (top - margin).max(0.0);
        } else if bottom > offset.y + size.y - margin {
            goal.y = (bottom - size.y + margin).max(0.0);
        }
        if point.x > offset.x + size.x - margin {
            goal.x = point.x - size.x * region;
        } else if point.x < offset.x {
            goal.x = (point.x - layout.gutter).max(0.0);
        }
    } else {
        let left = layout.gutter + (size.x - layout.gutter).max(0.0) * 0.08;
        let target = layout.gutter + (size.x - layout.gutter).max(0.0) * region;
        let right = layout.gutter + (size.x - layout.gutter).max(0.0) * (region + 0.22).min(0.92);
        if point.x < offset.x + left || point.x > offset.x + right {
            goal.x = (point.x - target).max(0.0);
        }
        if top < offset.y {
            goal.y = top.max(0.0);
        }
    }
    goal
}
