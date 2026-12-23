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
    Seek { sounding: Selection, written: Tick },
    SelectSync(Tick),
    Anchor { measure: usize, tick: Tick },
    Boundary(Tick),
    Range(Tick, Tick),
    PreviewSeek { measure: usize, tick: Tick },
    PreviewScrub { tick: Tick, phase: ScrubPhase },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum ScrubPhase {
    Start,
    Drag,
    Release,
}

#[derive(Clone, Copy)]
pub(super) struct PreviewPlayback {
    pub position: Option<Position>,
    pub playing: bool,
    pub jump: bool,
}

struct PreviewDrag {
    tick: Tick,
    started: bool,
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
    pub anchors: Vec<(usize, Tick)>,
    pub suspended: bool,
    pub reveal: bool,
    pub loop_range: Option<(Tick, Tick)>,
    pub select_loop: bool,
    pub select_sync: bool,
    pub sync_selection: Option<Tick>,
    pub preview_playback: Option<PreviewPlayback>,
    preview_drag: Option<PreviewDrag>,
    drag_start: Option<Tick>,
    offset: Vec2,
    rect: Option<Rect>,
    last_tick: Option<f64>,
    scrollbar_drag: bool,
    #[cfg(all(windows, feature = "webview2"))]
    drawn_cursor: Option<(f64, Pos2)>,
}

impl Viewport {
    pub(super) fn park(&mut self) {
        self.drag_start = None;
        self.preview_drag = None;
        self.preview_playback = None;
        self.scrollbar_drag = false;
        self.rect = None;
    }

    #[cfg(all(windows, feature = "webview2"))]
    pub(super) fn traced_cursor(&self) -> (Option<(f64, Pos2)>, Vec2) {
        (self.drawn_cursor, self.offset)
    }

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
        #[cfg(all(windows, feature = "webview2"))]
        {
            self.drawn_cursor = None;
        }
        if !self.select_loop {
            self.drag_start = None;
        }
        if self.preview_playback.is_none() {
            self.preview_drag = None;
        }
        let recording_position = self.preview_playback.and_then(|playback| playback.position);
        let (follow_pos, playing, discontinuity) = match self.preview_playback {
            Some(playback) if recording_position.is_some() && !self.reveal => {
                (recording_position, playback.playing, playback.jump)
            }
            _ => (pos, playing, discontinuity),
        };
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
        let mut options = Options {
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
        // Keep the current wrap while the rail slides. The viewport still clips and hit
        // tests the painted score. The settled width rebuilds the wrap once.
        if display.mode == Mode::Wrapped
            && crate::ui::navigation::width_changing(ui.ctx())
            && let Some(layout) = &self.cache.layout
        {
            let cached = Options {
                width: layout.options.width,
                ..options
            };
            if cached == layout.options {
                options = cached;
            }
        }
        let previous = self
            .cache
            .layout
            .as_ref()
            .filter(|layout| layout.options != options);
        let anchor = previous.map(|layout| layout.anchor_tick(self.offset));
        let visible_cursor = previous.and_then(|layout| {
            let (_, cursor) = layout.point_at(follow_pos?.tick)?;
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
        if let (Some(relative_y), Some(pos)) = (visible_cursor, follow_pos)
            && let Some((system, cursor)) = layout.point_at(pos.tick)
        {
            let offset = desired.get_or_insert(self.offset);
            let staff_room = (height - layout.staff_height - 8.0).max(height * 0.25);
            offset.y =
                (cursor.y - relative_y.clamp(0.0, staff_room)).max(layout.systems[system].top);
        }
        if let Some(pos) = follow_pos
            && display.auto_follow
            && !self.suspended
            && self.drag_start.is_none()
            && self.preview_drag.is_none()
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
        self.last_tick = follow_pos.map(|pos| pos.tick);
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
            let sense = if self.select_loop || self.preview_playback.is_some() {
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
                                    geo.x_at(
                                        t as f64,
                                        spec.start,
                                        spec.end,
                                        6.0 * layout.metrics.unit,
                                    )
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
            let _painted = scene.paint(
                ui,
                &Overlay {
                    position: pos,
                    hovered,
                    selected: self.selected,
                    sync_selection: self.sync_selection,
                    anchors: &self.anchors,
                    loop_range: drag_tick
                        .map(|(a, b)| (a.min(b), a.max(b)))
                        .or(self.loop_range),
                    cursor: display.cursor_color(ui),
                    thickness: display.thickness,
                    highlight_measure: display.highlight_measure,
                    high_contrast: display.high_contrast,
                },
            );
            let recording_line = recording_position.and_then(|pos| {
                let [mut top, mut bottom] = scene.recording_line(pos.tick)?;
                let clip = ui.clip_rect();
                top.y = top.y.max(clip.top());
                bottom.y = bottom.y.min(clip.bottom());
                (top.y < bottom.y && clip.x_range().contains(top.x)).then_some([top, bottom])
            });
            if let Some(line) = recording_line {
                let palette = crate::ui::design::Palette::of(ui);
                ui.painter()
                    .line_segment(line, egui::Stroke::new(3.0_f32, palette.canvas));
                ui.painter()
                    .line_segment(line, egui::Stroke::new(1.2_f32, palette.recording));
            }
            #[cfg(all(windows, feature = "webview2"))]
            {
                self.drawn_cursor = if self.preview_playback.is_some() {
                    recording_position
                        .zip(recording_line)
                        .map(|(position, [top, bottom])| (position.tick, top.lerp(bottom, 0.5)))
                } else {
                    pos.zip(_painted)
                        .map(|(position, pixel)| (position.tick, pixel))
                };
            }
            if self.preview_playback.is_some() {
                let on_playhead = recording_line.is_some_and(|line| {
                    let handle = Rect::from_two_pos(line[0], line[1]).expand(9.0);
                    response
                        .hover_pos()
                        .is_some_and(|point| handle.contains(point))
                });
                let (pressed, down) = ui.input(|input| {
                    (
                        input.pointer.primary_pressed(),
                        input.pointer.primary_down(),
                    )
                });
                if pressed && on_playhead && response.is_pointer_button_down_on() {
                    self.preview_drag = recording_position.map(|position| PreviewDrag {
                        tick: position.tick.round() as Tick,
                        started: false,
                    });
                }
                if on_playhead || self.preview_drag.as_ref().is_some_and(|drag| drag.started) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                }
                let released = response.drag_stopped_by(egui::PointerButton::Primary);
                if let Some(drag) = &mut self.preview_drag {
                    if (released || response.dragged_by(egui::PointerButton::Primary))
                        && let Some(local) = response.interact_pointer_pos().map(to_content)
                        && let Some(hit) = hit_at(local)
                    {
                        let measure = match hit {
                            Hit::Measure(measure)
                            | Hit::Note { measure, .. }
                            | Hit::Mark { measure, .. } => measure,
                        };
                        drag.tick = layout.scrub_tick(measure, local.x);
                    }
                    if released && drag.started {
                        let tick = drag.tick;
                        self.preview_drag = None;
                        return Some(Interaction::PreviewScrub {
                            tick,
                            phase: ScrubPhase::Release,
                        });
                    }
                    if response.dragged_by(egui::PointerButton::Primary) {
                        let phase = if drag.started {
                            ScrubPhase::Drag
                        } else {
                            ScrubPhase::Start
                        };
                        drag.started = true;
                        return Some(Interaction::PreviewScrub {
                            tick: drag.tick,
                            phase,
                        });
                    }
                }
                if !down {
                    self.preview_drag = None;
                }
            }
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
                    Some(Hit::Measure(index)) => {
                        let spec = &score.measures[index];
                        let beat = (layout.seek_tick(index, local.x) - spec.start)
                            / Tick::from(spec.beat_ticks).max(1);
                        Some(format!("Measure {} · Beat {}", index + 1, beat + 1))
                    }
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
            let hit = hit_at(local)?;
            let alt_seek = self.preview_playback.is_some() && ui.input(|input| input.modifiers.alt);
            let (sounding, written) = match hit {
                Hit::Note {
                    id,
                    tick,
                    measure,
                    column,
                    ..
                } => (
                    (tick, Some(id)),
                    layout.measures[measure].columns[column].tick,
                ),
                Hit::Measure(index) => {
                    if let Some(tick) = layout.anchor_hit(index, local, &self.anchors) {
                        return Some(if alt_seek {
                            Interaction::PreviewSeek {
                                measure: index,
                                tick,
                            }
                        } else {
                            Interaction::Anchor {
                                measure: index,
                                tick,
                            }
                        });
                    }
                    let mut tick = layout.seek_tick(index, local.x);
                    if self.select_sync {
                        let measure = &score.measures[index];
                        let unit = Tick::from(measure.beat_ticks).max(1);
                        let last = (measure.end - measure.start - 1) / unit;
                        tick = measure.start
                            + ((tick - measure.start + unit / 2) / unit).min(last) * unit;
                    }
                    ((tick, None), tick)
                }
                Hit::Mark {
                    column, measure, ..
                } => {
                    let tick = layout.measures[measure].columns[column].tick;
                    ((tick, None), tick)
                }
            };
            Some(if alt_seek {
                let measure = match hit {
                    Hit::Measure(measure)
                    | Hit::Note { measure, .. }
                    | Hit::Mark { measure, .. } => measure,
                };
                Interaction::PreviewSeek {
                    measure,
                    tick: written,
                }
            } else if self.select_sync {
                Interaction::SelectSync(written)
            } else {
                Interaction::Seek { sounding, written }
            })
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

#[cfg(test)]
mod interaction_tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, PointerButton, pos2, vec2};

    #[test]
    fn preview_distinguishes_selection_alt_seek_and_playhead_drag_in_both_layouts() {
        let project = fretforge::project::Project::from_bytes(include_bytes!(
            "../../../assets/copper-switchyard.ffsong"
        ))
        .unwrap();
        let timeline = Timeline::new(&project.song);
        for mode in [Mode::Wrapped, Mode::Horizontal] {
            let mut viewport = Viewport {
                preview_playback: Some(PreviewPlayback {
                    position: timeline.position(480.0),
                    playing: false,
                    jump: false,
                }),
                ..Viewport::default()
            };
            assert!(viewport.cache.interpret(
                0,
                &project.song,
                &project.song.tracks[0],
                &timeline,
                false
            ));
            let context = egui::Context::default();
            let display = Display {
                mode,
                ..Display::default()
            };
            let frame = |viewport: &mut Viewport, modifiers, events| {
                let mut result = None;
                let _ = context.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(950.0, 600.0))),
                        modifiers,
                        events,
                        ..egui::RawInput::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            result = viewport.show(ui, &display, None, false, false);
                        });
                    },
                );
                result
            };
            frame(&mut viewport, Modifiers::NONE, vec![]);
            let layout = viewport.cache.layout.as_ref().unwrap();
            let point = |tick| {
                viewport.rect.unwrap().min
                    + layout.point_at(tick).unwrap().1.to_vec2()
                    + vec2(0.0, 5.0)
            };
            let (white, click, end) = (point(480.0), point(960.0), point(1440.0));
            let button = |pos, pressed, modifiers| Event::PointerButton {
                pos,
                pressed,
                modifiers,
                button: PointerButton::Primary,
            };
            for modifiers in [Modifiers::NONE, Modifiers::ALT] {
                frame(
                    &mut viewport,
                    modifiers,
                    vec![Event::PointerMoved(click), button(click, true, modifiers)],
                );
                let released = frame(
                    &mut viewport,
                    modifiers,
                    vec![button(click, false, modifiers)],
                );
                if modifiers.alt {
                    assert!(matches!(
                        released,
                        Some(Interaction::PreviewSeek {
                            measure: 0,
                            tick: 960
                        })
                    ));
                } else {
                    assert!(matches!(
                        released,
                        Some(Interaction::Seek { written: 960, .. })
                    ));
                }
            }
            frame(
                &mut viewport,
                Modifiers::NONE,
                vec![
                    Event::PointerMoved(white),
                    button(white, true, Modifiers::NONE),
                ],
            );
            assert!(matches!(
                frame(
                    &mut viewport,
                    Modifiers::NONE,
                    vec![Event::PointerMoved(click)]
                ),
                Some(Interaction::PreviewScrub {
                    tick: 960,
                    phase: ScrubPhase::Start
                })
            ));
            assert!(matches!(
                frame(
                    &mut viewport,
                    Modifiers::NONE,
                    vec![
                        Event::PointerMoved(end),
                        button(end, false, Modifiers::NONE)
                    ]
                ),
                Some(Interaction::PreviewScrub {
                    tick: 1440,
                    phase: ScrubPhase::Release
                })
            ));
            assert!(viewport.preview_drag.is_none());
        }
    }

    #[test]
    fn follow_uses_the_current_cursor_on_barline_crossings_and_repeat_jumps() {
        let project = fretforge::project::Project::from_bytes(include_bytes!(
            "../../../assets/copper-switchyard.ffsong"
        ))
        .unwrap();
        let song = &project.song;
        let timeline = Timeline::new(song);
        for mode in [Mode::Horizontal, Mode::Wrapped] {
            let mut viewport = Viewport::default();
            assert!(
                viewport
                    .cache
                    .interpret(0, song, &song.tracks[0], &timeline, false)
            );
            let context = egui::Context::default();
            let display = Display {
                mode,
                ..Display::default()
            };
            let frame = |viewport: &mut Viewport, tick, jump| {
                let position = timeline.position(tick);
                let _ = context.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(780.0, 520.0))),
                        ..egui::RawInput::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            viewport.show(ui, &display, position, true, jump);
                        });
                    },
                );
            };
            frame(&mut viewport, 0.0, false);
            let barline = timeline.starts()[11] as f64;
            for (tick, jump) in [
                (barline - 0.25, true),
                (barline + 0.25, false),
                (960.0, true),
            ] {
                let old_offset = viewport.offset;
                let size = viewport.rect.unwrap().size();
                frame(&mut viewport, tick, jump);
                let layout = viewport.cache.layout.as_ref().unwrap();
                assert_eq!(viewport.last_tick, Some(tick));
                if mode == Mode::Horizontal {
                    let expected =
                        horizontal_offset(layout, tick, size.x, display.horizontal_anchor);
                    assert!((viewport.offset.x - expected).abs() < 1.0);
                } else if jump {
                    let expected =
                        follow_goal(layout, tick, old_offset, size, display.follow_region)
                            .clamp(Vec2::ZERO, (layout.size - size).max(Vec2::ZERO));
                    assert!((viewport.offset - expected).length() < 1.0);
                }
            }
        }
    }

    #[test]
    fn loop_drag_yields_a_range_and_never_a_seek() {
        for mode in [Mode::Wrapped, Mode::Horizontal] {
            assert_selection_gestures(mode);
        }
    }

    fn assert_selection_gestures(mode: Mode) {
        let project = fretforge::project::Project::from_bytes(include_bytes!(
            "../../../assets/copper-switchyard.ffsong"
        ))
        .unwrap();
        let song = &project.song;
        let timeline = Timeline::new(song);
        let mut viewport = Viewport::default();
        assert!(
            viewport
                .cache
                .interpret(0, song, &song.tracks[0], &timeline, false)
        );
        viewport.select_loop = true;
        let context = egui::Context::default();
        let display = Display {
            mode,
            ..Display::default()
        };
        let frame = |viewport: &mut Viewport, events| {
            let mut action = None;
            let _ = context.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
                    events,
                    ..egui::RawInput::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        action = viewport.show(ui, &display, None, false, false);
                    });
                },
            );
            action
        };
        frame(&mut viewport, vec![]);
        let origin = viewport.rect.unwrap().min;
        let layout = viewport.cache.layout.as_ref().unwrap();
        let measure = &layout.measures[0];
        let starts = &layout.starts;
        let point = |tick| {
            origin
                + pos2(
                    measure.x_at(tick, starts[0], starts[1], 6.0 * layout.metrics.unit),
                    layout.systems[0].top + 12.0,
                )
                .to_vec2()
        };
        let (start, end) = (point(480.0), point(1440.0));
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        frame(&mut viewport, vec![Event::PointerMoved(start)]);
        assert!(frame(&mut viewport, vec![button(start, true)]).is_none());
        assert!(frame(&mut viewport, vec![Event::PointerMoved(end)]).is_none());
        assert!(matches!(
            frame(&mut viewport, vec![button(end, false)]),
            Some(Interaction::Range(480, 1440))
        ));
        viewport.select_loop = false;
        viewport.select_sync = true;
        assert!(frame(&mut viewport, vec![button(end, true)]).is_none());
        assert!(matches!(
            frame(&mut viewport, vec![button(end, false)]),
            Some(Interaction::SelectSync(1440))
        ));
        viewport.select_sync = false;
        assert!(frame(&mut viewport, vec![button(end, true)]).is_none());
        assert!(matches!(
            frame(&mut viewport, vec![button(end, false)]),
            Some(Interaction::Seek {
                sounding: (1440, None),
                written: 1440
            })
        ));
    }
}
