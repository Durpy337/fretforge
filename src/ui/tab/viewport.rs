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
    follow::Follow,
    glow::{Frame, Glow},
    layout::{Hit, Layout, Mode, Options, Shows},
    loop_view::{Boundary, LoopView},
    paint::{Overlay, Scene},
    score::TabScore,
};

type ScoreKey = (u64, Uuid, bool);
type Selection = (Tick, Option<Uuid>);

/// What Composer shows on the score.
#[derive(Clone, Copy)]
pub(super) struct EditView {
    pub tick: Tick,
    pub row: usize,
    /// The note at the cursor.
    pub note: Option<Uuid>,
    pub selection: Option<(Tick, Tick)>,
    /// Scroll just enough to show the cursor.
    pub reveal: bool,
}

/// A press or drag on the score while editing.
#[derive(Clone, Copy)]
pub(super) struct EditPoint {
    pub measure: usize,
    pub tick: Tick,
    pub row: Option<usize>,
    pub note: Option<Uuid>,
    /// Extends the selection instead of moving the cursor.
    pub extend: bool,
    /// A finished click, rather than the start of a drag.
    pub clicked: bool,
}

/// The pointer on the notation staff while editing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct StaffPoint {
    pub measure: usize,
    pub tick: Tick,
    /// Lines and spaces above the bottom line.
    pub step: i32,
    pub act: StaffAct,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum StaffAct {
    /// Over an empty spot.
    Hover,
    /// A click on an empty spot.
    Write,
    /// A note on its way to another line or space, and whether it was let go there.
    Move { note: Uuid, done: bool },
}

/// A note head that is being dragged up or down.
#[derive(Clone, Copy)]
struct HeadDrag {
    note: Uuid,
    measure: usize,
    tick: Tick,
    step: i32,
    from: f32,
}

/// A mark above the staff that can be changed in Composer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ScoreMark {
    Key(usize),
    Meter(usize),
    Tempo(Tick),
}

pub(super) enum Interaction {
    Edit(EditPoint),
    Mark(ScoreMark, Rect),
    /// A right-click on a measure in Composer.
    Measure(usize, Pos2),
    Seek {
        sounding: Selection,
    },
    SelectSync(Tick),
    Anchor {
        measure: usize,
        tick: Tick,
    },
    Boundary(Tick),
    Range(Tick, Tick),
    MoveBoundary(Boundary, Tick),
    PreviewSeek {
        measure: usize,
        tick: Tick,
    },
    PreviewScrub {
        tick: Tick,
        phase: ScrubPhase,
    },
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
        let read = if readable_midi {
            TabScore::rounded
        } else {
            TabScore::new
        };
        self.score = read(song, track, timeline).map(|score| (key, score));
        self.layout = None;
        self.score.is_some()
    }

    pub fn score(&self) -> Option<&TabScore> {
        self.score.as_ref().map(|(_, score)| score)
    }

    pub fn unresolved_for(&self, track: Uuid, generation: u64) -> Option<usize> {
        self.score.as_ref().and_then(|((version, id, _), score)| {
            (*version == generation && *id == track).then_some(score.unresolved)
        })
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
    /// Measures to check after automatic synchronization, in order.
    pub unsure: Vec<usize>,
    pub suspended: bool,
    pub reveal: bool,
    pub loop_view: Option<LoopView>,
    /// A count-in or loop rest holds the music while the transport is playing.
    pub waiting: bool,
    pub select_loop: bool,
    pub select_sync: bool,
    pub sync_selection: Option<Tick>,
    pub preview_playback: Option<PreviewPlayback>,
    pub edit: Option<EditView>,
    /// Room for the fretboard label under a score that scrolls sideways.
    pub foot: f32,
    /// Where the editing cursor was drawn.
    pub edit_rect: Option<Rect>,
    /// What the pointer does on the staff, for Composer.
    pub staff: Option<StaffPoint>,
    head_drag: Option<HeadDrag>,
    /// Origin and visible part of the score when last drawn.
    drawn: Option<(Pos2, Rect)>,
    /// The mark under the pointer.
    #[cfg(test)]
    pub hovered_mark: Option<ScoreMark>,
    preview_drag: Option<PreviewDrag>,
    drag_start: Option<Tick>,
    boundary_drag: Option<super::loop_view::Boundary>,
    offset: Vec2,
    rect: Option<Rect>,
    follow: Follow,
    glow: Glow,
    glow_score: Option<ScoreKey>,
    scrollbar_drag: bool,
    #[cfg(all(windows, feature = "webview2"))]
    drawn_cursor: Option<(f64, Pos2)>,
}

impl Viewport {
    /// The visible part of the score when last drawn.
    #[cfg(test)]
    pub(super) fn area(&self) -> Option<Rect> {
        self.rect
    }

    pub(super) fn park(&mut self) {
        self.drag_start = None;
        self.boundary_drag = None;
        self.preview_drag = None;
        self.preview_playback = None;
        self.scrollbar_drag = false;
        self.staff = None;
        self.head_drag = None;
        self.follow = Follow::default();
        self.glow.clear();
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
    pub fn follow_view_change(&mut self, enabled: bool) {
        if enabled {
            self.suspended = false;
            self.reveal |= self.follow.was_playing;
        }
        self.follow.reset_motion();
    }

    /// Whether the part can be written on a staff.
    pub fn score_clef(&self) -> bool {
        self.cache.score().is_some_and(|score| score.clef.is_some())
    }

    /// Shows a note that would be written or moved, and the fret it gets. Without a fret it can't
    /// be played there.
    pub fn paint_staff_note(
        &self,
        ui: &Ui,
        point: StaffPoint,
        tick: Tick,
        found: Option<(usize, u16)>,
        text: &str,
    ) {
        let Some(((origin, clip), layout)) = self.drawn.zip(self.cache.layout.as_ref()) else {
            return;
        };
        let (Some(measure), Some(&start), Some(&end)) = (
            layout.measures.get(point.measure),
            layout.starts.get(point.measure),
            layout.starts.get(point.measure + 1),
        ) else {
            return;
        };
        let palette = crate::ui::design::Palette::of(ui);
        let color = if found.is_some() {
            palette.accent
        } else {
            palette.warning
        };
        let painter = ui.painter().with_clip_rect(clip);
        let m = layout.metrics;
        let system = &layout.systems[measure.system];
        let x = measure.x_at(tick as f64, start, end, 6.0 * m.unit);
        let y = system.top + system.notes + super::staff::step_y(point.step, m.staff_gap);
        let center = origin + egui::vec2(x, y);
        super::staff::paint_ghost(
            &painter,
            center,
            point.step,
            m.staff_gap,
            color.gamma_multiply(0.75),
        );
        if let Some((row, fret)) = found.filter(|_| layout.options.shows == Shows::Both) {
            let y = system.top + system.staff + row as f32 * m.gap;
            let rect =
                Rect::from_center_size(origin + egui::vec2(x, y), egui::vec2(22.0, 18.0) * m.unit);
            painter.rect(
                rect,
                rect.height() / 2.0,
                palette.panel,
                egui::Stroke::new(1.0_f32, color),
                egui::StrokeKind::Inside,
            );
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                fret,
                FontId::proportional(13.0 * m.unit),
                color,
            );
        }
        // The text stands beside the note, on the side with more room.
        let galley = painter.layout_no_wrap(
            text.to_owned(),
            crate::ui::design::Type::Secondary.font(),
            palette.text,
        );
        let size = galley.size() + egui::vec2(12.0, 6.0);
        let gap = 1.6 * m.staff_gap;
        let left = if center.x + gap + size.x <= clip.right() {
            center.x + gap
        } else {
            center.x - gap - size.x
        };
        let rect = Rect::from_min_size(egui::pos2(left, center.y - size.y / 2.0), size);
        painter.rect(
            rect,
            5,
            palette.raised,
            egui::Stroke::new(1.0_f32, color),
            egui::StrokeKind::Inside,
        );
        painter.galley(rect.min + egui::vec2(6.0, 3.0), galley, palette.text);
    }

    /// The measure and time under a point of the score as it was last drawn.
    pub fn place_at(&self, at: Pos2) -> Option<(usize, Tick)> {
        let (origin, _) = self.drawn.filter(|(_, clip)| clip.contains(at))?;
        let layout = self.cache.layout.as_ref()?;
        let local = at - origin.to_vec2();
        let (Hit::Measure(measure) | Hit::Note { measure, .. } | Hit::Mark { measure, .. }) =
            layout.hit(self.cache.score()?, local)?;
        Some((measure, layout.seek_tick(measure, local.x)))
    }

    /// Shows the stretch that dragged notes would fill, with their frets by time and row.
    pub fn paint_drop(
        &self,
        ui: &Ui,
        (from, to): (Tick, Tick),
        notes: &[(Tick, usize, u16)],
        fits: bool,
    ) {
        let Some(((origin, clip), layout)) = self.drawn.zip(self.cache.layout.as_ref()) else {
            return;
        };
        let p = crate::ui::design::Palette::of(ui);
        let color = if fits { p.accent } else { p.warning };
        let painter = ui.painter().with_clip_rect(clip);
        let m = layout.metrics;
        let tab = layout.options.shows != Shows::Notation;
        let rows = self.cache.score().map_or(6, |score| score.strings.len());
        let x_at = |measure: usize, tick: Tick| {
            let (start, end) = (layout.starts[measure], layout.starts[measure + 1]);
            layout.measures[measure].x_at(tick as f64, start, end, 6.0 * m.unit)
        };
        let mut last = None;
        for index in 0..layout.measures.len() {
            let (start, end) = (layout.starts[index], layout.starts[index + 1]);
            if end <= from || start >= to {
                continue;
            }
            let system = &layout.systems[layout.measures[index].system];
            let (top, height) = if tab {
                (system.staff, (rows.max(1) - 1) as f32 * m.gap)
            } else {
                (system.notes, 4.0 * m.staff_gap)
            };
            let top = system.top + top;
            let left = x_at(index, from.max(start)) - 11.0 * m.unit;
            let right = x_at(index, to.min(end)).max(left + 22.0 * m.unit);
            let band = Rect::from_min_max(
                origin + egui::vec2(left, top - 10.0 * m.unit),
                origin + egui::vec2(right, top + height + 10.0 * m.unit),
            );
            let edge = egui::Stroke::new(1.0_f32, color);
            let fill = color.gamma_multiply(0.14);
            painter.rect(band, 4, fill, edge, egui::StrokeKind::Inside);
            let inside = |note: &&(Tick, usize, u16)| (start..end).contains(&note.0);
            for (tick, row, fret) in notes.iter().filter(inside).filter(|_| tab) {
                let center = origin + egui::vec2(x_at(index, *tick), top + *row as f32 * m.gap);
                // Quick notes may need more room than there is now. The first ones are shown.
                if last.is_some_and(|(at, x): (Tick, f32)| {
                    at != *tick && (center.x - x).abs() < 22.0 * m.unit
                }) {
                    continue;
                }
                last = Some((*tick, center.x));
                let pill = Rect::from_center_size(center, egui::vec2(20.0, 16.0) * m.unit);
                let round = pill.height() / 2.0;
                painter.rect(pill, round, p.panel, edge, egui::StrokeKind::Inside);
                painter.text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    fret,
                    FontId::proportional(12.0 * m.unit),
                    color,
                );
            }
        }
    }

    /// The first note head on the staff, and the distance between its lines.
    #[cfg(test)]
    pub fn first_head(&self) -> Option<(Pos2, f32)> {
        let (origin, _) = self.drawn?;
        let layout = self.cache.layout.as_ref()?;
        layout.measures.iter().find_map(|measure| {
            let head = measure.notation.as_ref()?.heads.first()?;
            let system = &layout.systems[measure.system];
            let top = system.top + system.notes;
            let at = origin + egui::vec2(measure.x, top) + head.center.to_vec2();
            Some((at, layout.metrics.staff_gap))
        })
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
        let reveal_marker = self.preview_playback.is_some() && self.reveal && pos.is_some();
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
            shows: if self.score_clef() {
                display.shows
            } else {
                Shows::Tablature
            },
            writing: self.edit.is_some(),
            techniques: display.techniques,
            source_effects: display.source_effects,
            rhythm: display.rhythm,
            changes_only: display.changes_only,
            font_size,
            font_measurement,
            pixels_per_point: ui.ctx().pixels_per_point(),
        };
        // Keep the current wrap while the rail or dock moves. The viewport still clips and hit
        // tests the painted score. The settled width rebuilds the wrap once.
        if display.mode == Mode::Wrapped
            && (crate::ui::navigation::width_changing(ui.ctx())
                || crate::ui::video::dock_width_changing(ui.ctx()))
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
        let glow_score = self.cache.score.as_ref().map(|(key, _)| *key);
        if self.glow_score != glow_score {
            self.glow_score = glow_score;
            self.glow.clear();
        }
        let previous = self
            .cache
            .layout
            .as_ref()
            .filter(|layout| layout.options != options);
        let previous_layout = previous.is_some();
        let anchor = previous.map(|layout| layout.anchor_tick(self.offset));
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
        let sideways = layout.size.x > ui.available_width() + 1.0;
        let foot = if sideways { self.foot } else { 0.0 };
        let height =
            (ui.available_height() - foot).max(if self.edit.is_some() { 40.0 } else { 100.0 });
        let size = Vec2::new(
            self.rect
                .map_or_else(|| ui.available_width(), |r| r.width()),
            height,
        )
        .max(egui::vec2(1.0, 1.0));
        let top_row = display.mode == Mode::Wrapped && display.auto_follow && display.wrapped_top;
        let mut canvas = layout.size;
        if top_row && let Some(last) = layout.systems.last() {
            canvas.y = canvas.y.max(last.top + height - 4.0);
        }
        let limit = (canvas - size).max(Vec2::ZERO);
        let (now, manual, interacting) = ui.input(|input| {
            let down = input.pointer.any_down();
            if !down {
                self.scrollbar_drag = false;
            }
            let mut wheel = false;
            let mut interacting = false;
            if let Some(rect) = self.rect {
                let hovered = input.pointer.hover_pos().is_some_and(|p| rect.contains(p));
                wheel = hovered && !input.modifiers.ctrl && input.raw_scroll_delta != Vec2::ZERO;
                if let Some(origin) = input.pointer.press_origin()
                    && down
                    && rect.expand(18.0).contains(origin)
                {
                    interacting = true;
                    self.scrollbar_drag |= (limit.y > 0.0 && origin.x >= rect.right() - 10.0)
                        || (limit.x > 0.0 && origin.y >= rect.bottom() - 10.0);
                }
                interacting |= hovered && input.pointer.delta() != Vec2::ZERO;
            }
            (input.time, wheel || self.scrollbar_drag, interacting)
        });
        let glow = self.glow.advance(
            &score.spans,
            Frame {
                tick: follow_pos
                    .filter(|_| playing && !self.waiting)
                    .map(|pos| pos.tick),
                milli_bpm: follow_pos.map_or(120_000, |pos| pos.milli_bpm),
                jump: discontinuity,
                now,
                fade: ui.style().animation_time > 0.0,
            },
        );
        let resumed = playing && !self.follow.was_playing;
        self.follow.was_playing = playing;
        let jump = follow_pos.is_some_and(|pos| {
            self.follow
                .last_tick
                .is_some_and(|last| pos.tick + 0.01 < last)
                || self
                    .follow
                    .last_measure
                    .is_some_and(|last| pos.measure > last + 1)
        });
        self.follow.last_tick = follow_pos.map(|pos| pos.tick);
        self.follow.last_measure = follow_pos.map(|pos| pos.measure);
        let gesture = self.drag_start.is_some()
            || self.preview_drag.is_some()
            || self.select_loop
            || self.boundary_drag.is_some();
        if !display.auto_follow {
            self.suspended = false;
            self.follow.reset_motion();
        } else if manual {
            self.suspended = true;
            self.reveal = false;
        } else if playing && (resumed || jump || discontinuity) && !gesture && !interacting {
            self.suspended = false;
            self.reveal = true;
        }
        if self.suspended {
            self.follow.reset_motion();
            if manual || interacting || gesture || !playing {
                self.follow.touch(now);
            } else if display.auto_resume
                && self
                    .follow
                    .idle_elapsed(now, f64::from(display.resume_delay.clamp(0.5, 15.0)))
            {
                self.suspended = false;
                self.reveal = true;
            }
        }
        let mut desired = anchor.map(|tick| match display.mode {
            Mode::Wrapped => super::follow::wrapped_target(layout, tick as f64),
            Mode::Horizontal => egui::vec2(
                layout.measures[layout.measure_at(tick as f64)].x - layout.gutter,
                self.offset.y,
            ),
        });
        if self.rect.is_none() {
            desired = Some(self.offset);
        }
        if let Some(pos) = follow_pos
            && (display.auto_follow || reveal_marker)
            && !self.suspended
            && !manual
            && !gesture
            && (playing || self.reveal || discontinuity)
        {
            let start = desired.unwrap_or(self.offset).clamp(Vec2::ZERO, limit);
            let horizontal = display.mode == Mode::Horizontal;
            let region = if horizontal {
                display.horizontal_anchor
            } else {
                display.follow_region
            };
            let snap = self.reveal
                || jump
                || discontinuity
                || previous_layout
                || self
                    .rect
                    .is_none_or(|rect| (rect.height() - height).abs() > 2.0);
            let mut goal = if top_row {
                super::follow::wrapped_target(layout, pos.tick)
            } else {
                follow_goal(layout, pos.tick, start, size, region)
            }
            .clamp(Vec2::ZERO, limit);
            if horizontal && (display.smooth_horizontal_follow || snap) {
                goal.x = horizontal_offset(layout, pos.tick, size.x, region);
            }
            if horizontal {
                self.follow.reset_motion();
            } else {
                let animate =
                    playing && !snap && display.smooth_scroll && ui.style().animation_time > 0.0;
                let (y, pending) = self.follow.wrapped(self.offset.y, goal.y, now, animate);
                goal.y = y;
                if pending {
                    ui.ctx().request_repaint();
                }
            }
            desired = Some(goal);
            self.reveal = false;
        } else if !playing || manual || gesture {
            self.follow.reset_motion();
        }
        if let Some(edit) = self.edit.filter(|edit| edit.reveal)
            && let Some((system, point)) = layout.point_at(edit.tick as f64)
        {
            let system = &layout.systems[system];
            let mut goal = desired.unwrap_or(self.offset);
            goal.y = goal
                .y
                .max(system.top + system.height + 20.0 - size.y)
                .min(system.top);
            // When the system is taller than the view, the active string matters most.
            let row = system.top + system.staff + edit.row as f32 * layout.metrics.gap;
            goal.y = goal.y.max(row + 34.0 * layout.metrics.unit - size.y);
            let margin = 60.0 * layout.metrics.unit;
            goal.x = goal
                .x
                .max(point.x + margin - size.x)
                .min((point.x - layout.gutter - margin).max(0.0));
            desired = Some(goal.clamp(Vec2::ZERO, limit));
        }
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

        crate::ui::design::overlay_scroll(ui);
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
            let sense = if self.select_loop
                || self.preview_playback.is_some()
                || self.loop_view.is_some()
                || self.edit.is_some()
            {
                Sense::click_and_drag()
            } else {
                Sense::click()
            };
            let (rect, response) = ui.allocate_exact_size(canvas, sense);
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
            self.drawn = Some((origin, ui.clip_rect()));
            self.staff = None;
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
            let loop_view = self.loop_view;
            let on_handle = |screen: Pos2| {
                if self.select_sync || !ui.clip_rect().contains(screen) {
                    return None;
                }
                let local = to_content(screen);
                loop_view?
                    .handles(layout, visible)
                    .find_map(|handle| handle.hit_rect().contains(local).then_some(handle.edge))
            };
            let pressed_handle = ui
                .input(|input| input.pointer.press_origin())
                .and_then(on_handle);
            if response.drag_started_by(egui::PointerButton::Primary) {
                self.boundary_drag = pressed_handle;
                if self.select_loop && pressed_handle.is_none() {
                    self.drag_start = ui
                        .input(|input| input.pointer.press_origin())
                        .and_then(boundary);
                }
            }
            let hovered_handle = response.hover_pos().and_then(on_handle);
            if hovered_handle.is_some() || self.boundary_drag.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if let Some(edge) = hovered_handle {
                crate::ui::design::tooltips::show(
                    &response,
                    if edge == Boundary::A {
                        "Drag loop start A"
                    } else {
                        "Drag exclusive loop end B"
                    },
                );
            }
            let end = *layout.starts.last().unwrap_or(&0);
            let moved = self
                .boundary_drag
                .zip(response.interact_pointer_pos().and_then(boundary));
            let drag_tick = self
                .drag_start
                .zip(response.interact_pointer_pos().and_then(boundary));
            let visual = if let Some((edge, tick)) = moved {
                loop_view
                    .and_then(|view| view.adjusted(edge, tick, end))
                    .or(loop_view)
            } else if let Some((a, b)) = drag_tick.filter(|(a, b)| a != b) {
                Some(LoopView::written(
                    (Some(a.min(b)), Some(a.max(b))),
                    super::loop_view::Appearance::Selected,
                ))
            } else {
                loop_view
            };
            if let Some(edit) = self.edit {
                self.edit_rect = scene.paint_edit(ui, &edit);
            }
            let _painted = scene.paint(
                ui,
                &Overlay {
                    position: pos.filter(|_| self.preview_playback.is_none()),
                    hovered,
                    selected: self.selected,
                    edited: self
                        .edit
                        .and_then(|edit| edit.note)
                        .map(|id| score.shown(id)),
                    sync_selection: self.sync_selection.map(|tick| {
                        let palette = crate::ui::design::Palette::of(ui);
                        (
                            tick,
                            if self.preview_playback.is_some() {
                                palette.sync
                            } else {
                                palette.marker
                            },
                        )
                    }),
                    recording_position: recording_position.map(|pos| pos.tick),
                    anchors: &self.anchors,
                    unsure: &self.unsure,
                    glow: &glow,
                    loop_view: visual,
                    cursor: display.cursor_color(ui),
                    thickness: display.thickness,
                    highlight_measure: display.highlight_measure,
                    high_contrast: display.high_contrast,
                },
            );
            if self.edit.is_some() {
                if let Some(rect) = self.edit_rect {
                    let accent = crate::ui::design::Palette::of(ui).accent;
                    ui.painter().rect_stroke(
                        rect,
                        6,
                        egui::Stroke::new(2.0_f32, accent),
                        egui::StrokeKind::Middle,
                    );
                }
                if response.secondary_clicked()
                    && let Some(at) = response.interact_pointer_pos()
                {
                    return match hit_at(to_content(at))? {
                        Hit::Note { measure, .. }
                        | Hit::Measure(measure)
                        | Hit::Mark { measure, .. } => Some(Interaction::Measure(measure, at)),
                    };
                }
                let mark = response
                    .hover_pos()
                    .or(response.interact_pointer_pos())
                    .and_then(|at| scene.score_mark(ui, at));
                #[cfg(test)]
                {
                    self.hovered_mark = mark.map(|(mark, _)| mark);
                }
                if let Some((mark, rect)) = mark {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    let accent = crate::ui::design::Palette::of(ui).accent;
                    ui.painter().rect_stroke(
                        rect,
                        4,
                        egui::Stroke::new(1.0_f32, accent),
                        egui::StrokeKind::Inside,
                    );
                    crate::ui::design::tooltips::show(
                        &response,
                        match mark {
                            ScoreMark::Key(_) => "Change the key signature",
                            ScoreMark::Meter(_) => "Change the time signature",
                            ScoreMark::Tempo(_) => "Change the tempo",
                        },
                    );
                    return response.clicked().then_some(Interaction::Mark(mark, rect));
                }
                let started = response.drag_started_by(egui::PointerButton::Primary);
                let dragged = response.dragged_by(egui::PointerButton::Primary);
                let clicked = response.clicked();
                // The line or space at a point of the staff, if the staff is there.
                let staff_step = |local: Pos2| {
                    if options.shows == Shows::Tablature {
                        return None;
                    }
                    let Some(Hit::Measure(measure) | Hit::Note { measure, .. }) = hit_at(local)
                    else {
                        return None;
                    };
                    let geometry = &layout.measures[measure];
                    let system = &layout.systems[geometry.system];
                    let y = local.y - system.top;
                    let inside = (system.reach.0..=system.reach.1).contains(&y)
                        && local.x >= geometry.x + geometry.lead;
                    let step = super::staff::step_at(y - system.notes, layout.metrics.staff_gap);
                    inside.then_some((measure, step))
                };
                if started {
                    self.head_drag = None;
                    let (press, now) = (
                        ui.input(|input| input.pointer.press_origin()),
                        response.interact_pointer_pos(),
                    );
                    if let Some((press, now)) = press.zip(now)
                        // A sideways drag selects a stretch, as it does on the tablature.
                        && (now.y - press.y).abs() >= (now.x - press.x).abs()
                        && !ui.input(|input| input.modifiers.shift)
                        && staff_step(to_content(press)).is_some()
                        && let Some(Hit::Note { measure, column, glyph, id, tick }) =
                            hit_at(to_content(press))
                        && let Some(head) = layout.measures[measure]
                            .notation
                            .iter()
                            .flat_map(|staff| &staff.heads)
                            .find(|head| (head.column, head.glyph) == (column, glyph))
                    {
                        self.head_drag = Some(HeadDrag {
                            note: id,
                            measure,
                            tick,
                            step: head.step,
                            from: press.y,
                        });
                    }
                }
                if let Some(drag) = self.head_drag {
                    let done = response.drag_stopped_by(egui::PointerButton::Primary);
                    if let Some(at) = response.interact_pointer_pos().filter(|_| dragged || done) {
                        let half = layout.metrics.staff_gap / 2.0;
                        self.staff = Some(StaffPoint {
                            measure: drag.measure,
                            tick: drag.tick,
                            step: drag.step - ((at.y - drag.from) / half).round() as i32,
                            act: StaffAct::Move {
                                note: drag.note,
                                done,
                            },
                        });
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                    }
                    if done || !dragged {
                        self.head_drag = None;
                    }
                    return None;
                }
                let empty = |local: Pos2| {
                    let (measure, step) = staff_step(local)?;
                    matches!(hit_at(local), Some(Hit::Measure(_))).then_some(StaffPoint {
                        measure,
                        tick: layout.seek_tick(measure, local.x),
                        step,
                        act: if clicked {
                            StaffAct::Write
                        } else {
                            StaffAct::Hover
                        },
                    })
                };
                if !(started || dragged || ui.input(|input| input.modifiers.shift)) {
                    let at = if clicked {
                        response.interact_pointer_pos()
                    } else {
                        response.hover_pos()
                    };
                    self.staff = at.map(to_content).and_then(empty);
                    if self.staff.is_some() && clicked {
                        return None;
                    }
                }
                if !(started || dragged || clicked) {
                    return None;
                }
                let screen = if started {
                    ui.input(|input| input.pointer.press_origin())
                } else {
                    response.interact_pointer_pos()
                };
                let local = to_content(screen?);
                let hit = hit_at(local)?;
                let (measure, note) = match hit {
                    Hit::Note { measure, id, .. } => (measure, Some(id)),
                    Hit::Measure(measure) | Hit::Mark { measure, .. } => (measure, None),
                };
                let system = &layout.systems[layout.measures[measure].system];
                let row = ((local.y - system.top - system.staff) / layout.metrics.gap).round();
                return Some(Interaction::Edit(EditPoint {
                    measure,
                    tick: layout.seek_tick(measure, local.x),
                    row: (options.shows != Shows::Notation
                        && row >= 0.0
                        && (row as usize) < score.strings.len())
                    .then_some(row as usize),
                    note,
                    extend: dragged && !started || ui.input(|input| input.modifiers.shift),
                    clicked,
                }));
            }
            let recording_line = recording_position.and_then(|pos| {
                let [mut top, mut bottom] = scene.recording_line(pos.tick)?;
                let clip = ui.clip_rect();
                top.y = top.y.max(clip.top());
                bottom.y = bottom.y.min(clip.bottom());
                (top.y < bottom.y && clip.x_range().contains(top.x)).then_some([top, bottom])
            });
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
            if let Some(local) = pointer.filter(|_| hovered_handle.is_none()) {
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
                        if g.notes > 1 {
                            tooltip.push_str(&format!("\n{} notes of the chord", g.notes));
                        }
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
                    response.clone().on_hover_text_at_pointer(text);
                }
            }
            if self.boundary_drag.is_some() {
                if response.drag_stopped_by(egui::PointerButton::Primary) {
                    self.boundary_drag = None;
                    return moved
                        .filter(|&(edge, tick)| {
                            loop_view
                                .and_then(|view| view.adjusted(edge, tick, end))
                                .is_some()
                        })
                        .map(|(edge, tick)| Interaction::MoveBoundary(edge, tick));
                }
                if !ui.input(|input| input.pointer.primary_down()) {
                    self.boundary_drag = None;
                }
                return None;
            }
            if response.clicked() && pressed_handle.is_some() {
                return None;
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
                    if score.is_rounded() {
                        tick
                    } else {
                        layout.measures[measure].columns[column].tick
                    },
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
                Interaction::Seek { sounding }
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
    let top = system.top + system.notes - 15.0;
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
    fn fret_background_and_text_are_painted_above_the_playback_line() {
        let project = fretforge::project::Project::from_bytes(include_bytes!(
            "../../../tests/fixtures/switchyard-study.ffsong"
        ))
        .unwrap();
        let song = &project.song;
        let timeline = Timeline::new(song);
        for mode in [Mode::Wrapped, Mode::Horizontal] {
            let mut viewport = Viewport::default();
            assert!(
                viewport
                    .cache
                    .interpret(0, song, &song.tracks[0], &timeline, false)
            );
            let display = Display {
                mode,
                cursor: [79, 177, 93],
                ..Display::default()
            };
            let context = egui::Context::default();
            crate::ui::design::initialize(&context, crate::ui::preferences::Theme::Dark, false);
            let output = context.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(780.0, 520.0))),
                    ..egui::RawInput::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        viewport.show(ui, &display, timeline.position(0.0), false, false);
                    });
                },
            );
            let ink = Color32::from_rgb(79, 177, 93);
            let (line, points) = output
                .shapes
                .iter()
                .enumerate()
                .find_map(|(index, shape)| match &shape.shape {
                    egui::Shape::LineSegment { points, stroke } if stroke.color == ink => {
                        Some((index, points))
                    }
                    _ => None,
                })
                .expect("opening playback line");
            let (note, center) = output
                .shapes
                .iter()
                .enumerate()
                .find_map(|(index, shape)| {
                    let egui::Shape::Text(text) = &shape.shape else {
                        return None;
                    };
                    let bounds = text.visual_bounding_rect();
                    (text.galley.text() == "0"
                        && bounds.x_range().contains(points[0].x)
                        && (points[0].y..=points[1].y).contains(&bounds.center().y))
                    .then_some((index, bounds.center()))
                })
                .expect("open fret overlapping the playback line");
            assert!(line < note);
            assert!(output.shapes[line + 1..note].iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Rect(rect) if rect.rect.width() < 28.0
                    && rect.rect.contains(pos2(points[0].x, center.y)))
            }));
        }
    }

    #[test]
    fn only_sounding_notes_glow_and_only_the_active_measure_is_tinted() {
        let project = fretforge::project::Project::from_bytes(include_bytes!(
            "../../../tests/fixtures/switchyard-study.ffsong"
        ))
        .unwrap();
        let timeline = Timeline::new(&project.song);
        for (mode, theme) in [
            (Mode::Wrapped, crate::ui::preferences::Theme::Dark),
            (Mode::Horizontal, crate::ui::preferences::Theme::Light),
        ] {
            let mut viewport = Viewport::default();
            assert!(viewport.cache.interpret(
                0,
                &project.song,
                &project.song.tracks[0],
                &timeline,
                false
            ));
            let context = egui::Context::default();
            crate::ui::design::initialize(&context, theme, false);
            let palette = crate::ui::design::Palette::for_theme(theme);
            let display = Display {
                mode,
                ..Display::default()
            };
            // Returns glowing glyph boxes, and glyph boxes filled with the measure color.
            let draw = |viewport: &mut Viewport, tick: f64, playing: bool, time: f64| {
                let output = context.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
                        time: Some(time),
                        ..egui::RawInput::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            viewport.show(ui, &display, timeline.position(tick), playing, false);
                        });
                    },
                );
                let rects: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Rect(rect) => Some(rect.clone()),
                        _ => None,
                    })
                    .collect();
                let rings = rects
                    .iter()
                    .filter(|rect| rect.stroke.width == 1.5)
                    .map(|rect| rect.stroke.color)
                    .collect::<Vec<_>>();
                let tinted = rects
                    .iter()
                    .filter(|rect| rect.fill == palette.measure && rect.rect.height() < 40.0)
                    .map(|rect| rect.rect)
                    .collect::<Vec<_>>();
                let active = rects
                    .iter()
                    .filter(|rect| rect.fill == palette.measure && rect.rect.height() >= 40.0)
                    .map(|rect| rect.rect)
                    .collect::<Vec<_>>();
                (rings, tinted, active)
            };
            let track = &project.song.tracks[0];
            let (tick, end, chord) = track
                .events
                .iter()
                .find_map(|event| match &event.kind {
                    fretforge::music::EventKind::Chord(notes) => {
                        let start = timeline.starts()[event.measure as usize]
                            + Tick::from(event.offset_ticks);
                        Some((start, start + Tick::from(event.duration_ticks), notes.len()))
                    }
                    _ => None,
                })
                .unwrap();
            assert!(draw(&mut viewport, tick as f64, false, 1.0).0.is_empty());
            let (rings, tinted, active) = draw(&mut viewport, tick as f64, true, 1.01);
            assert!(rings.len() >= chord);
            assert!(rings.iter().all(|&color| color == palette.playback));
            assert_eq!(active.len(), 1);
            // Capsules stay neutral. Only the measure behind them is tinted.
            assert!(tinted.iter().all(|rect| active[0].contains(rect.center())));
            // A count-in holds the position without sounding it.
            viewport.waiting = true;
            assert!(draw(&mut viewport, tick as f64, true, 1.02).0.is_empty());
            viewport.waiting = false;
            draw(&mut viewport, end as f64 - 1.0, true, 1.03);
            let (rings, _, _) = draw(&mut viewport, end as f64, true, 1.04);
            assert!(rings.len() >= chord);
            let (rings, _, _) = draw(&mut viewport, end as f64 + 1.0, true, 1.09);
            assert!(rings.iter().any(|&color| color != palette.playback));
            // Stopping and parking the project leave nothing lit.
            assert!(
                draw(&mut viewport, end as f64 + 1.0, false, 1.10)
                    .0
                    .is_empty()
            );
        }
    }

    #[test]
    fn note_details_open_beside_the_pointer() {
        let project = fretforge::project::Project::from_bytes(include_bytes!(
            "../../../tests/fixtures/switchyard-study.ffsong"
        ))
        .unwrap();
        let timeline = Timeline::new(&project.song);
        let mut viewport = Viewport::default();
        assert!(viewport.cache.interpret(
            0,
            &project.song,
            &project.song.tracks[0],
            &timeline,
            false
        ));
        let context = egui::Context::default();
        crate::ui::design::initialize(&context, crate::ui::preferences::Theme::Dark, true);
        let display = Display::default();
        let mut texts = |time: f64, events| {
            let output = context.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0))),
                    time: Some(time),
                    events,
                    ..egui::RawInput::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        viewport.show(ui, &display, timeline.position(0.0), false, false);
                    });
                },
            );
            output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) => {
                        Some((text.galley.text().to_owned(), text.visual_bounding_rect()))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let note = texts(1.0, vec![])
            .into_iter()
            .find(|(text, _)| text == "12")
            .unwrap()
            .1
            .center();
        texts(1.1, vec![egui::Event::PointerMoved(note)]);
        let mut shown = Vec::new();
        for frame in 0..8 {
            shown = texts(2.0 + f64::from(frame) * 0.1, vec![]);
        }
        let (_, details) = shown
            .iter()
            .find(|(text, _)| text.contains("fret 12\nMeasure 1 · Beat 3\nEighth note"))
            .expect("note details");
        assert!(details.distance_to_pos(note) < 40.0, "{details:?} {note:?}");
    }

    #[test]
    fn preview_distinguishes_selection_alt_seek_and_playhead_drag_in_both_layouts() {
        let project = fretforge::project::Project::from_bytes(include_bytes!(
            "../../../tests/fixtures/switchyard-study.ffsong"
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
            crate::ui::design::initialize(&context, crate::ui::preferences::Theme::Dark, false);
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
                        Some(Interaction::Seek { sounding: (960, _) })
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
            viewport.preview_playback = None;
            viewport.select_sync = false;
            frame(
                &mut viewport,
                Modifiers::NONE,
                vec![
                    Event::PointerMoved(click),
                    button(click, true, Modifiers::NONE),
                ],
            );
            assert!(matches!(
                frame(
                    &mut viewport,
                    Modifiers::NONE,
                    vec![button(click, false, Modifiers::NONE)]
                ),
                Some(Interaction::Seek { sounding: (960, _) })
            ));
        }
    }

    #[test]
    fn follow_uses_the_current_cursor_on_barline_crossings_and_repeat_jumps() {
        let project = fretforge::project::Project::from_bytes(include_bytes!(
            "../../../tests/fixtures/switchyard-study.ffsong"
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
            crate::ui::design::initialize(&context, crate::ui::preferences::Theme::Dark, false);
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
                let size = viewport.rect.unwrap().size();
                frame(&mut viewport, tick, jump);
                let layout = viewport.cache.layout.as_ref().unwrap();
                assert_eq!(viewport.follow.last_tick, Some(tick));
                if mode == Mode::Horizontal {
                    let expected =
                        horizontal_offset(layout, tick, size.x, display.horizontal_anchor);
                    assert!((viewport.offset.x - expected).abs() < 1.0);
                } else if jump {
                    let expected = super::super::follow::wrapped_target(layout, tick);
                    assert!((viewport.offset - expected).length() < 1.0);
                }
            }
        }
    }

    #[test]
    fn wrapped_top_follows_ten_systems_and_aligns_the_last_system() {
        let project = fretforge::project::Project::from_bytes(include_bytes!(
            "../../../tests/fixtures/switchyard-study.ffsong"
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
        let context = egui::Context::default();
        crate::ui::design::initialize(&context, crate::ui::preferences::Theme::Dark, false);
        let display = Display {
            zoom: 2.0,
            smooth_scroll: false,
            ..Display::default()
        };
        let frame = |viewport: &mut Viewport, tick| {
            let _ = context.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360.0, 520.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        viewport.show(ui, &display, timeline.position(tick), true, false);
                    });
                },
            );
        };
        frame(&mut viewport, 0.0);
        let targets: Vec<_> = viewport
            .cache
            .layout
            .as_ref()
            .unwrap()
            .systems
            .iter()
            .map(|system| {
                (
                    timeline.starts()[system.range.start] as f64,
                    (system.top - 4.0).max(0.0),
                )
            })
            .collect();
        assert!(targets.len() > 10);
        for (tick, top) in targets {
            frame(&mut viewport, tick);
            assert!(
                (viewport.offset.y - top).abs() < 1.0,
                "{tick}: {} != {top}",
                viewport.offset.y
            );
            assert_eq!(viewport.follow.last_tick, Some(tick));
        }
    }

    #[test]
    fn manual_follow_suspension_respects_pause_preferences_and_idle_time() {
        use egui::{Event, Modifiers, MouseWheelUnit};
        let project = fretforge::project::Project::from_bytes(include_bytes!(
            "../../../tests/fixtures/switchyard-study.ffsong"
        ))
        .unwrap();
        let song = &project.song;
        let timeline = Timeline::new(song);
        let mut viewport = Viewport::default();
        viewport
            .cache
            .interpret(0, song, &song.tracks[0], &timeline, false);
        let context = egui::Context::default();
        crate::ui::design::initialize(&context, crate::ui::preferences::Theme::Dark, false);
        let mut display = Display {
            smooth_scroll: false,
            ..Display::default()
        };
        let frame = |viewport: &mut Viewport, display: &Display, age, playing, scroll| {
            let events = if scroll {
                vec![
                    Event::PointerMoved(Pos2::new(220.0, 240.0)),
                    Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta: vec2(0.0, -110.0),
                        modifiers: Modifiers::NONE,
                    },
                ]
            } else {
                vec![]
            };
            let _ = context.run(
                egui::RawInput {
                    time: Some(age),
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500.0, 360.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        viewport.show(ui, display, timeline.position(0.0), playing, false);
                    });
                },
            );
        };
        frame(&mut viewport, &display, 0.0, true, false);
        frame(&mut viewport, &display, 1.0, true, true);
        assert!(viewport.suspended);
        frame(&mut viewport, &display, 3.0, true, true);
        frame(&mut viewport, &display, 5.0, true, false);
        assert!(viewport.suspended);
        frame(&mut viewport, &display, 6.1, true, false);
        assert!(!viewport.suspended);
        display.auto_resume = false;
        frame(&mut viewport, &display, 7.0, true, true);
        frame(&mut viewport, &display, 11.0, true, false);
        assert!(viewport.suspended);
        frame(&mut viewport, &display, 12.0, false, false);
        frame(&mut viewport, &display, 20.0, false, false);
        assert!(viewport.suspended);
        frame(&mut viewport, &display, 21.0, true, false);
        assert!(!viewport.suspended);
        display.auto_follow = false;
        frame(&mut viewport, &display, 22.0, true, true);
        assert!(!viewport.suspended);
    }

    #[test]
    fn loop_handle_drag_is_captured_without_seeking() {
        let button = |pos, pressed, modifiers| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        for mode in [Mode::Wrapped, Mode::Horizontal] {
            let project = fretforge::project::Project::from_bytes(include_bytes!(
                "../../../tests/fixtures/switchyard-study.ffsong"
            ))
            .unwrap();
            let song = &project.song;
            let timeline = Timeline::new(song);
            let mut viewport = Viewport::default();
            viewport
                .cache
                .interpret(0, song, &song.tracks[0], &timeline, false);
            viewport.loop_view = Some(LoopView::written(
                (Some(0), Some(1440)),
                super::super::loop_view::Appearance::Enabled,
            ));
            let context = egui::Context::default();
            crate::ui::design::initialize(&context, crate::ui::preferences::Theme::Dark, false);
            let display = Display {
                mode,
                ..Display::default()
            };
            let frame = |v: &mut Viewport, events| {
                let mut result = None;
                let _ = context.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1020.0, 650.0))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            result = v.show(ui, &display, timeline.position(0.0), false, false);
                        });
                    },
                );
                result
            };
            frame(&mut viewport, vec![]);
            let rect = viewport.rect.unwrap();
            let scene_bounds = Rect::from_min_size(viewport.offset.to_pos2(), rect.size());
            let layout = viewport.cache.layout.as_ref().unwrap();
            let handle = viewport
                .loop_view
                .unwrap()
                .handles(layout, scene_bounds)
                .find(|handle| handle.edge == Boundary::B)
                .unwrap();
            let origin = rect.min - viewport.offset;
            let start = origin + handle.center.to_vec2();
            let end =
                origin + eframe::egui::vec2(layout.point_at(480.0).unwrap().1.x, handle.anchor.y);
            assert!(
                frame(
                    &mut viewport,
                    vec![
                        egui::Event::PointerMoved(start),
                        button(start, true, egui::Modifiers::NONE),
                    ]
                )
                .is_none()
            );
            frame(&mut viewport, vec![egui::Event::PointerMoved(end)]);
            assert_eq!(viewport.boundary_drag, Some(Boundary::B));
            assert!(
                matches!(frame(&mut viewport, vec![button(end, false, egui::Modifiers::NONE)]),
                Some(Interaction::MoveBoundary(Boundary::B, tick)) if tick > 0 && tick < 1440)
            );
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
            "../../../tests/fixtures/switchyard-study.ffsong"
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
        crate::ui::design::initialize(&context, crate::ui::preferences::Theme::Dark, false);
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
            })
        ));
    }
}
