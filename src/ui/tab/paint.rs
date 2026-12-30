//! Native vector painting. Only geometry intersecting the viewport is drawn.
use std::collections::HashMap;

use eframe::egui::{
    Align2, Color32, FontId, Painter, Pos2, Rect, Shadow, Shape, Stroke, StrokeKind, Ui, vec2,
};
use fretforge::{music::Tick, notation::Clef, transport::Position};
use uuid::Uuid;

use crate::ui::design::Type;

use super::{
    layout::{AMOUNT_SCALE, GRACE_SCALE, Hit, Layout, Shows, System, Techniques},
    loop_view::{Appearance, LoopView, edge_x},
    score::TabScore,
    staff,
    symbols::{Line, Mark, Symbol, paint_mark},
};

pub(super) struct Overlay<'a> {
    pub position: Option<Position>,
    pub hovered: Option<Hit>,
    pub selected: Option<(Tick, Option<Uuid>)>,
    /// The note under the Composer's cursor, which has a box of its own.
    pub edited: Option<Uuid>,
    pub sync_selection: Option<(Tick, Color32)>,
    pub recording_position: Option<f64>,
    pub anchors: &'a [(usize, Tick)],
    /// Measures with a wash that asks for a check.
    pub unsure: &'a [usize],
    /// Strength of each sounding or fading note, from 0 to 1.
    pub glow: &'a HashMap<Uuid, f32>,
    pub loop_view: Option<LoopView>,
    pub cursor: Color32,
    pub thickness: f32,
    pub highlight_measure: bool,
    pub high_contrast: bool,
}

pub(super) struct Scene<'a> {
    pub score: &'a TabScore,
    pub layout: &'a Layout,
    pub origin: Pos2,
    pub bounds: Rect,
}

/// Reach of a sounding note's glow in logical pixels.
const HALO: f32 = 10.0;

pub(super) struct Palette {
    pub(super) background: Color32,
    pub(super) staff: Color32,
    pub(super) ink: Color32,
    pub(super) secondary: Color32,
    pub(super) accent: Color32,
    pub(super) warning: Color32,
    pub(super) measure: Color32,
    pub(super) beat: Color32,
    pub(super) playback: Color32,
    pub(super) graphite: Color32,
    pub(super) graphite_edge: Color32,
}

fn chip_radius(rect: Rect) -> f32 {
    rect.height() * 0.4
}

impl Palette {
    fn new(ui: &Ui, overlay: &Overlay) -> Self {
        let p = crate::ui::design::Palette::of(ui);
        Self {
            background: p.canvas,
            staff: if overlay.high_contrast {
                p.text
            } else {
                p.staff
            },
            ink: p.text,
            secondary: if overlay.high_contrast {
                p.text
            } else {
                p.secondary
            },
            accent: p.accent,
            warning: p.warning,
            measure: p.measure,
            beat: p.playback_tint,
            playback: p.playback,
            graphite: if ui.visuals().dark_mode {
                Color32::from_rgb(0x2F, 0x31, 0x38)
            } else {
                Color32::from_rgb(0xEC, 0xED, 0xF0)
            },
            graphite_edge: if ui.visuals().dark_mode {
                Color32::from_rgb(0x6B, 0x6E, 0x79)
            } else {
                Color32::from_rgb(0x8E, 0x92, 0x9E)
            },
        }
    }

    /// The capsule behind a fret number. It stays neutral in every color theme.
    fn capsule(&self, painter: &Painter, rect: Rect, glow: f32) {
        painter.rect(
            rect,
            chip_radius(rect),
            self.graphite.lerp_to_gamma(self.beat, glow),
            Stroke::new(1.0_f32, self.graphite_edge),
            StrokeKind::Inside,
        );
    }
}

/// Centers the digits themselves, not the line of text that holds them.
fn centered_fret(painter: &Painter, rect: Rect, label: &str, size: f32, color: Color32) {
    let font = FontId::new(size, Type::Section.font().family);
    let galley = painter.layout_no_wrap(label.to_owned(), font, color);
    let corner = rect.center() - galley.mesh_bounds.center().to_vec2();
    painter.galley(corner, galley, color);
}

impl Scene<'_> {
    /// Paints the selection and the column being edited below the notes. Returns the box around
    /// the active string.
    pub(super) fn paint_edit(&self, ui: &Ui, edit: &super::viewport::EditView) -> Option<Rect> {
        let layout = self.layout;
        let m = layout.metrics;
        let accent = crate::ui::design::Palette::of(ui).accent;
        if let Some((from, to)) = edit.selection {
            for system in &layout.systems[layout.visible_systems(self.bounds)] {
                let top = system.top + system.notes - 11.0 * m.unit;
                let bottom = layout.bottom(system) + 11.0 * m.unit;
                for index in layout.visible_measures(system, self.bounds) {
                    let spec = &self.score.measures[index];
                    let (start, end) = (from.max(spec.start), to.min(spec.end));
                    if start >= end {
                        continue;
                    }
                    let geom = &layout.measures[index];
                    let x = |tick: Tick| {
                        geom.x_at(tick as f64, spec.start, spec.end, 6.0 * m.unit) - 12.0 * m.unit
                    };
                    let left = if start == from { x(start) } else { geom.x };
                    let right = if end == spec.end {
                        geom.x + geom.width
                    } else {
                        x(end)
                    };
                    ui.painter().rect_filled(
                        Rect::from_min_max(self.at(left, top), self.at(right, bottom)),
                        4,
                        accent.gamma_multiply(0.20),
                    );
                }
            }
        }
        let index = layout.measure_at(edit.tick as f64);
        let shown = edit.note.map(|id| self.score.shown(id));
        // Grace notes are drawn beside the note they lead to, even across a barline.
        // Notes of a recording can also be written a little away from where they sound.
        let moved = shown.and_then(|id| {
            (index..layout.measures.len().min(index + 2)).find_map(|index| {
                let geom = &layout.measures[index];
                geom.columns.iter().enumerate().find_map(|(at, column)| {
                    let source = &self.score.measures[index].columns[at];
                    column
                        .glyphs
                        .iter()
                        .find(|g| {
                            let note = &source.events[g.event].notes[g.note];
                            note.source == id && (g.grace || self.score.is_rounded())
                        })
                        .map(|g| (index, geom.x + column.x + g.rect.center().x, g.grace))
                })
            })
        });
        let index = moved.map_or(index, |(index, ..)| index);
        let geom = layout.measures.get(index)?;
        let spec = &self.score.measures[index];
        let system = &layout.systems[geom.system];
        let x = moved.map_or_else(
            || geom.x_at(edit.tick as f64, spec.start, spec.end, 6.0 * m.unit),
            |(_, x, _)| x,
        );
        let staff = system.top + system.staff;
        let half = if moved.is_some_and(|(.., grace)| grace) {
            10.0
        } else {
            14.0
        } * m.unit;
        ui.painter().rect_filled(
            Rect::from_min_max(
                self.at(x - half, system.top + system.notes - 11.0 * m.unit),
                self.at(x + half, layout.bottom(system) + 11.0 * m.unit),
            ),
            5,
            accent.gamma_multiply(0.09),
        );
        if layout.options.shows == Shows::Notation {
            // The box is around the selected note, or on the middle line.
            let head = geom
                .notation
                .iter()
                .flat_map(|staff| &staff.heads)
                .find(|head| {
                    let glyph = &geom.columns[head.column].glyphs[head.glyph];
                    let note = &spec.columns[head.column].events[glyph.event].notes[glyph.note];
                    Some(note.source) == shown
                });
            let origin = self.at(geom.x, staff);
            return Some(head.map_or_else(
                || {
                    let size = vec2(2.3, 1.9) * m.staff_gap;
                    Rect::from_center_size(self.at(x, staff + 2.0 * m.staff_gap), size)
                },
                |head| staff::Staff::ring(head, origin, m.staff_gap),
            ));
        }
        let center = self.at(x, staff + edit.row as f32 * m.gap);
        Some(Rect::from_center_size(
            center,
            vec2(2.0 * half, 21.0 * m.unit),
        ))
    }

    pub(super) fn recording_line(&self, tick: f64) -> Option<[Pos2; 2]> {
        let (system, p) = self.layout.point_at(tick)?;
        let system = &self.layout.systems[system];
        let (top, bottom) = (system.top + system.notes, self.layout.bottom(system));
        let left = self.bounds.left()
            + if self.layout.options.mode == super::layout::Mode::Horizontal {
                self.layout.gutter
            } else {
                0.0
            };
        let margin = self.layout.metrics.unit * 6.0;
        (p.x >= left
            && p.x <= self.bounds.right()
            && bottom + margin >= self.bounds.top()
            && top - margin <= self.bounds.bottom())
        .then(|| [self.at(p.x, top - margin), self.at(p.x, bottom + margin)])
    }

    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y)
    }

    pub fn paint(&self, ui: &Ui, overlay: &Overlay) -> Option<Pos2> {
        let painter = ui.painter();
        let palette = Palette::new(ui, overlay);
        let layout = self.layout;
        let m = layout.metrics;
        let font = FontId::proportional(m.text_font);
        let active = overlay.position.map(|pos| layout.measure_at(pos.tick));
        let cursor = overlay.position.and_then(|pos| layout.point_at(pos.tick));
        let recording = overlay
            .recording_position
            .and_then(|tick| layout.point_at(tick));
        let mut painted_cursor = None;
        for system_index in layout.visible_systems(self.bounds) {
            let system = &layout.systems[system_index];
            let staff_top = system.top + system.staff;
            let staff_bottom = layout.bottom(system);
            let all_top = system.top + system.notes;
            let visible = layout.visible_measures(system, self.bounds);
            let mut beat_range = None;
            if let (Some(active), Some(pos)) = (active, overlay.position)
                && visible.contains(&active)
            {
                let geom = &layout.measures[active];
                let spec = &self.score.measures[active];
                let left_tick = spec.start + Tick::from(spec.beat_ticks) * Tick::from(pos.beat);
                let right_tick = (left_tick + Tick::from(spec.beat_ticks)).min(spec.end);
                let left = if left_tick == spec.start {
                    geom.x
                } else {
                    geom.x_at(left_tick as f64, spec.start, spec.end, 6.0 * m.unit)
                };
                let right = if right_tick == spec.end {
                    geom.x + geom.width
                } else {
                    geom.x_at(right_tick as f64, spec.start, spec.end, 6.0 * m.unit)
                };
                beat_range = Some(left..right);
                if overlay.highlight_measure {
                    painter.rect_filled(
                        Rect::from_min_size(
                            self.at(geom.x, system.top),
                            vec2(geom.width, system.height),
                        ),
                        4,
                        palette.measure,
                    );
                }
                painter.rect_filled(
                    Rect::from_min_max(
                        self.at(left, all_top - 8.0 * m.unit),
                        self.at(right, staff_bottom + 8.0 * m.unit),
                    ),
                    3,
                    palette.beat,
                );
            }

            let first = overlay
                .unsure
                .partition_point(|index| *index < visible.start);
            for &index in overlay.unsure[first..]
                .iter()
                .take_while(|index| visible.contains(index))
            {
                let geom = &layout.measures[index];
                let left = geom.x.max(self.bounds.left() + layout.gutter);
                let right = (geom.x + geom.width).min(self.bounds.right());
                if left < right {
                    let amber = palette.warning;
                    painter.rect_filled(
                        Rect::from_min_max(
                            self.at(left, all_top - 8.0 * m.unit),
                            self.at(right, staff_bottom + 8.0 * m.unit),
                        ),
                        1,
                        amber.gamma_multiply(0.14),
                    );
                    painter.hline(
                        self.at(left, 0.0).x..=self.at(right, 0.0).x,
                        self.at(0.0, staff_bottom + 8.0 * m.unit).y,
                        Stroke::new(1.5_f32, amber),
                    );
                }
            }

            if let Some(view) = overlay.loop_view
                && let Some((a, b)) = view.range
            {
                let theme = crate::ui::design::Palette::of(ui);
                let left_clip = self.bounds.left()
                    + if layout.options.mode == super::layout::Mode::Horizontal {
                        layout.gutter
                    } else {
                        0.0
                    };
                for index in visible.clone() {
                    let spec = &self.score.measures[index];
                    let (start, end) = (a.max(spec.start), b.min(spec.end));
                    if start >= end {
                        continue;
                    }
                    let left = edge_x(layout, index, start).max(left_clip);
                    let right = edge_x(layout, index, end).min(self.bounds.right());
                    if left < right {
                        painter.rect_filled(
                            Rect::from_min_max(
                                self.at(left, all_top - 8.0 * m.unit),
                                self.at(right, staff_bottom + 8.0 * m.unit),
                            ),
                            1,
                            view.appearance.shade(theme),
                        );
                        painter.hline(
                            self.at(left, 0.0).x..=self.at(right, 0.0).x,
                            self.at(0.0, system.top + system.height - 8.0).y,
                            Stroke::new(1.5_f32, view.appearance.line_color(theme)),
                        );
                    }
                }
            }
            let line = Stroke::new(
                if overlay.high_contrast { 1.4 } else { 1.0_f32 },
                palette.staff,
            );
            let pinned = if layout.options.mode == super::layout::Mode::Horizontal {
                self.bounds.left().max(0.0)
            } else {
                0.0
            };
            let left = layout
                .gutter
                .max(self.bounds.left())
                .max(pinned + layout.gutter);
            let right = system.width.min(self.bounds.right());
            if layout.options.shows != Shows::Tablature && left < right {
                for row in 0..5 {
                    let y = self.at(0.0, all_top + row as f32 * m.staff_gap).y;
                    painter.hline(self.at(left, 0.0).x..=self.at(right, 0.0).x, y, line);
                }
            }
            for (row, label) in self.shown_strings() {
                let y = staff_top + row as f32 * m.gap;
                if y < self.bounds.top() - m.gap || y > self.bounds.bottom() + m.gap {
                    continue;
                }
                if left < right {
                    painter.hline(
                        self.at(left, 0.0).x..=self.at(right, 0.0).x,
                        self.at(0.0, y).y,
                        line,
                    );
                }
                if pinned <= 1.0 {
                    painter.text(
                        self.at(layout.gutter - 9.0 * m.unit, y),
                        Align2::RIGHT_CENTER,
                        label,
                        font.clone(),
                        palette.secondary,
                    );
                }
            }

            if let Some((index, p)) = cursor
                && index == system_index
                && p.x >= left
                && p.x <= right
            {
                let head = self.at(p.x, all_top - 10.0 * m.unit);
                let bottom = self.at(p.x, staff_bottom + 10.0 * m.unit);
                painter.line_segment(
                    [head, bottom],
                    Stroke::new(overlay.thickness + 2.0, palette.background),
                );
                painter.line_segment(
                    [head, bottom],
                    Stroke::new(overlay.thickness, overlay.cursor),
                );
                painter.add(Shape::convex_polygon(
                    vec![
                        head,
                        head + vec2(-5.0, -7.0) * m.unit,
                        head + vec2(5.0, -7.0) * m.unit,
                    ],
                    overlay.cursor,
                    Stroke::NONE,
                ));
                painted_cursor = Some(head);
            }
            if let Some((index, _)) = recording
                && index == system_index
                && let Some(line) = overlay
                    .recording_position
                    .and_then(|tick| self.recording_line(tick))
            {
                painter.line_segment(line, Stroke::new(3.0_f32, palette.background));
                painter.line_segment(
                    line,
                    Stroke::new(1.2_f32, crate::ui::design::Palette::of(ui).recording),
                );
            }

            if !visible.is_empty() {
                for segment in self.segments(system, visible.clone()) {
                    self.paint_segment(painter, &palette, segment);
                }
                self.paint_ties(painter, &palette, system, visible.clone());
            }
            if !overlay.glow.is_empty() {
                for index in visible.clone() {
                    self.paint_halos(painter, &palette, overlay, system, index);
                }
            }
            for index in visible {
                self.paint_measure(
                    painter,
                    &palette,
                    overlay,
                    system,
                    index,
                    beat_range.as_ref().filter(|_| active == Some(index)),
                );
                let start = layout.starts[index];
                let end = layout.starts[index + 1];
                let anchors = &overlay.anchors[overlay
                    .anchors
                    .partition_point(|&(measure, _)| measure < index)..];
                for &(_, tick) in anchors.iter().take_while(|&&(measure, _)| measure == index) {
                    let geom = &layout.measures[index];
                    let x = geom.x_at(tick as f64, start, end, 6.0 * m.unit);
                    if x >= left && x <= right {
                        let p = self.at(x, staff_top - 3.0 * m.unit);
                        let amber = crate::ui::design::Palette::of(ui).marker;
                        painter.add(Shape::convex_polygon(
                            vec![
                                p,
                                p + vec2(-4.0, -7.0) * m.unit,
                                p + vec2(4.0, -7.0) * m.unit,
                            ],
                            amber,
                            Stroke::NONE,
                        ));
                    }
                }
            }

            if pinned > 1.0 {
                painter.rect_filled(
                    Rect::from_min_max(
                        self.at(pinned, staff_top - m.gap * 0.5),
                        self.at(pinned + layout.gutter, staff_bottom + m.gap * 0.5),
                    ),
                    3,
                    palette.background,
                );
                for (row, label) in self.shown_strings() {
                    let y = staff_top + row as f32 * m.gap;
                    if y + m.gap >= self.bounds.top() && y - m.gap <= self.bounds.bottom() {
                        painter.text(
                            self.at(pinned + layout.gutter - 9.0 * m.unit, y),
                            Align2::RIGHT_CENTER,
                            label,
                            font.clone(),
                            palette.secondary,
                        );
                    }
                }
            }
        }
        if let Some(view) = overlay.loop_view {
            let theme = crate::ui::design::Palette::of(ui);
            for handle in view.handles(layout, self.bounds) {
                let anchor = self.at(handle.anchor.x, handle.anchor.y);
                let center = self.at(handle.center.x, handle.center.y);
                let color = theme.accent;
                painter.line_segment(
                    [anchor - vec2(0.0, 7.0), anchor + vec2(0.0, 7.0)],
                    Stroke::new(1.7_f32, color),
                );
                painter.line_segment([anchor, center], Stroke::new(1.4_f32, color));
                let rect = Rect::from_center_size(center, vec2(21.0, 17.0));
                let fill = if view.appearance == Appearance::Enabled {
                    theme.selected
                } else {
                    palette.background
                };
                painter.rect_filled(rect, 4, fill);
                painter.rect_stroke(rect, 4, Stroke::new(1.2_f32, color), StrokeKind::Inside);
                painter.text(
                    center,
                    Align2::CENTER_CENTER,
                    handle.edge.label(),
                    FontId::proportional(12.0),
                    color,
                );
            }
        }
        if let Some((p, selection)) = overlay.sync_selection.and_then(|(tick, color)| {
            layout
                .point_at(tick as f64)
                .map(|(_, point)| (point, color))
        }) {
            let left = self.bounds.left()
                + if layout.options.mode == super::layout::Mode::Horizontal {
                    layout.gutter
                } else {
                    0.0
                };
            if p.x >= left && p.x <= self.bounds.right() {
                let head = self.at(p.x, p.y - 23.0 * m.unit);
                painter.add(Shape::convex_polygon(
                    [
                        vec2(0.0, -5.0),
                        vec2(5.0, 0.0),
                        vec2(0.0, 5.0),
                        vec2(-5.0, 0.0),
                    ]
                    .into_iter()
                    .map(|delta| head + delta * m.unit)
                    .collect(),
                    selection,
                    Stroke::NONE,
                ));
            }
        }
        painted_cursor
    }

    /// Halos go below every fret number in the measure so they never cover a neighbor.
    fn paint_halos(
        &self,
        painter: &Painter,
        palette: &Palette,
        overlay: &Overlay,
        system: &System,
        index: usize,
    ) {
        let measure = &self.layout.measures[index];
        let data = &self.score.measures[index];
        let staff = system.top + system.staff;
        for (col, source) in measure.columns.iter().zip(&data.columns) {
            for g in &col.glyphs {
                let note = &source.events[g.event].notes[g.note];
                if note.continued && !g.on_staff {
                    continue;
                }
                let Some(&level) = overlay.glow.get(&note.id) else {
                    continue;
                };
                let rect = g
                    .rect
                    .translate(self.at(measure.x + col.x, staff).to_vec2());
                if rect.expand(HALO).intersects(painter.clip_rect()) {
                    painter.add(
                        Shadow {
                            offset: [0, 0],
                            blur: HALO as u8,
                            spread: 2,
                            color: palette.playback.gamma_multiply(0.6 * level),
                        }
                        .as_shape(rect, 4),
                    );
                }
            }
        }
    }

    fn paint_measure(
        &self,
        painter: &Painter,
        palette: &Palette,
        overlay: &Overlay,
        system: &System,
        index: usize,
        beat: Option<&std::ops::Range<f32>>,
    ) {
        let m = self.layout.metrics;
        let measure = &self.layout.measures[index];
        let data = &self.score.measures[index];
        let staff = system.top + system.staff;
        let font = FontId::proportional(m.text_font);
        let left = measure.x;
        let right = left + measure.width;
        let bar_extension = if self.layout.staff_height == 0.0 {
            5.0 * m.unit
        } else {
            0.0
        };
        let top = system.top + system.notes - bar_extension;
        let bottom = staff + self.layout.staff_height + bar_extension;
        let staff_line = Stroke::new(1.0_f32, palette.secondary);
        painter.vline(
            left + self.origin.x,
            self.at(0.0, top).y..=self.at(0.0, bottom).y,
            staff_line,
        );
        if index + 1 == system.range.end {
            painter.vline(
                right + self.origin.x,
                self.at(0.0, top).y..=self.at(0.0, bottom).y,
                staff_line,
            );
        }
        let system_start = index == system.range.start;
        let mut staves = vec![(staff - bar_extension, bottom)];
        if system.notes < system.staff {
            staves.push((top, top + 4.0 * m.staff_gap));
        }
        for (top, bottom) in staves {
            if data.repeat_start {
                let x = left + measure.lead + 4.0 * m.unit;
                self.repeat(painter, palette, x, top, bottom, 1.0);
            }
            if data.repeat_end.is_some() {
                self.repeat(painter, palette, right - 4.0 * m.unit, top, bottom, -1.0);
            }
        }
        if let (Some(clef), Some(notation)) = (self.score.clef, &measure.notation) {
            let gap = m.staff_gap;
            let corner = self.at(left, top);
            if system_start {
                staff::paint_clef(painter, corner, clef, gap, palette.ink);
            }
            let (x, signs) = self.key_signs(clef, index, system_start);
            staff::paint_key(painter, self.at(x, top), &signs, gap, palette.ink);
            if data.meter_changed {
                let meter = (&*data.meter.0, &*data.meter.1);
                let at = self.at(self.meter_x(index, system_start), top);
                staff::paint_meter(painter, at, meter, gap, palette.ink);
            }
            notation.paint(painter, corner, gap, palette.ink);
            for head in &notation.heads {
                let glyph = &measure.columns[head.column].glyphs[head.glyph];
                let note = &data.columns[head.column].events[glyph.event].notes[glyph.note];
                let glow = overlay.glow.get(&note.id).copied().unwrap_or(0.0);
                let color = palette.ink.lerp_to_gamma(palette.playback, glow);
                let colors = (color, palette.secondary, palette.background);
                notation.paint_head(head, painter, corner, gap, colors);
                let hovered = matches!(overlay.hovered, Some(Hit::Note { measure, column, glyph, .. })
                    if (measure, column, glyph) == (index, head.column, head.glyph));
                let selected = overlay
                    .selected
                    .is_some_and(|(_, id)| id == Some(note.source));
                if selected || hovered {
                    let ring = staff::Staff::ring(head, corner, gap);
                    let width = if selected { 2.0 } else { 1.0_f32 };
                    let line = Stroke::new(width, palette.accent);
                    painter.rect_stroke(ring, 5, line, StrokeKind::Inside);
                }
            }
        }
        if let Some(gap) = measure.tab_meter {
            let meter = (&*data.meter.0, &*data.meter.1);
            staff::paint_meter(
                painter,
                self.tab_meter_at(system, index, gap),
                meter,
                gap,
                palette.ink,
            );
        }
        if !data.ending_passes.is_empty() {
            let y = system.top + 5.0 * m.unit;
            let a = self.at(left, y);
            let b = self.at(right, y);
            painter.line_segment([a, b], staff_line);
            for (edge, closed) in [(a, data.ending_left), (b, data.ending_right)] {
                if closed {
                    painter.line_segment([edge, edge + vec2(0.0, 9.0 * m.unit)], staff_line);
                }
            }
            if data.ending_left || system_start {
                let label = data
                    .ending_passes
                    .iter()
                    .map(u8::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                painter.text(
                    a + vec2(6.0, 1.0) * m.unit,
                    Align2::LEFT_TOP,
                    format!("{label}."),
                    font.clone(),
                    palette.ink,
                );
            }
        }
        let heading_top = system.top + system.ending_space;
        let heading = if self.meter_shown(index, system_start) {
            &data.heading
        } else {
            &data.heading_short
        };
        let heading_at = self.at(left + 8.0 * m.unit, heading_top + 12.0 * m.unit);
        let mut badged = false;
        if let Some(section) = data.section.as_deref().filter(|s| !s.trim().is_empty())
            && let Some((prefix, suffix)) = heading.split_once(&format!("   {section}"))
        {
            let lead = painter.layout_no_wrap(prefix.into(), font.clone(), palette.ink);
            let name = painter.layout_no_wrap(section.into(), font.clone(), palette.accent);
            let tail = painter.layout_no_wrap(suffix.into(), font.clone(), palette.ink);
            let width = lead.size().x + name.size().x + tail.size().x + 15.0 * m.unit;
            if heading_at.x + width <= self.at(right - 6.0 * m.unit, 0.0).x {
                let banner = Rect::from_min_size(
                    heading_at + vec2(lead.size().x + 4.0 * m.unit, -name.size().y / 2.0 - 1.0),
                    vec2(name.size().x + 8.0 * m.unit, name.size().y + 2.0),
                );
                painter.galley(
                    heading_at - vec2(0.0, lead.size().y / 2.0),
                    lead,
                    palette.ink,
                );
                painter.rect_filled(banner, 4, palette.accent.gamma_multiply(0.16));
                painter.galley(banner.min + vec2(4.0 * m.unit, 1.0), name, palette.accent);
                painter.galley(
                    eframe::egui::pos2(banner.right(), heading_at.y - tail.size().y / 2.0),
                    tail,
                    palette.ink,
                );
                badged = true;
            }
        }
        if !badged {
            painter.text(
                heading_at,
                Align2::LEFT_CENTER,
                heading,
                font.clone(),
                palette.ink,
            );
        }

        let is_active = beat.is_some();
        if overlay.hovered == Some(Hit::Measure(index)) {
            let rect = Rect::from_min_max(
                self.at(left + 2.0, system.top + 2.0),
                self.at(right - 2.0, system.top + system.height - 2.0),
            );
            painter.rect_stroke(
                rect,
                4,
                Stroke::new(1.0_f32, palette.staff),
                StrokeKind::Inside,
            );
        }
        if overlay.selected == Some((data.start, None)) {
            painter.hline(
                self.at(left + 7.0 * m.unit, 0.0).x..=self.at(right - 7.0 * m.unit, 0.0).x,
                self.at(0.0, heading_top + 21.0 * m.unit).y,
                Stroke::new(2.0_f32, palette.accent),
            );
        }
        let start = measure
            .columns
            .partition_point(|c| left + c.x < self.bounds.left())
            .saturating_sub(1);
        let end = (measure
            .columns
            .partition_point(|c| left + c.x <= self.bounds.right())
            + 1)
        .min(measure.columns.len());
        let mut rhythm_args = RhythmPaint {
            painter,
            palette,
            unit: m.unit,
            font: &font,
        };
        for col_idx in start..end {
            let col = &measure.columns[col_idx];
            let source = &data.columns[col_idx];
            let x = left + col.x;
            let tempo = self.tempo_shown(index, col_idx, system_start);
            if let Some(tempo) = tempo {
                self.paint_tempo(
                    painter,
                    x,
                    heading_top + 30.0 * m.unit,
                    tempo,
                    &font,
                    palette.accent,
                );
            }
            let frets = col.glyphs.iter().enumerate();
            for (glyph_index, g) in frets.filter(|(_, g)| !g.on_staff) {
                let note = &source.events[g.event].notes[g.note];
                let rect = g.rect.translate(self.at(x, staff).to_vec2());
                if !rect.intersects(painter.clip_rect()) {
                    continue;
                }
                let full = self.layout.options.techniques == Techniques::Full;
                let label = if full {
                    &note.label
                } else {
                    note.normal_fret.as_ref().unwrap_or(&note.label)
                };
                let hovered = matches!(overlay.hovered, Some(Hit::Note { measure, column, glyph, .. })
                    if measure == index && column == col_idx && glyph == glyph_index);
                let selected = overlay
                    .selected
                    .is_some_and(|(_, id)| id == Some(note.source));
                if note.continued {
                    // The tie says it all. Pointing at the note or selecting it shows its fret.
                    let edited = overlay.edited == Some(note.source);
                    if selected || hovered || edited {
                        palette.capsule(painter, rect, 0.0);
                        let size = m.fret_font * 0.83;
                        centered_fret(painter, rect, &note.label, size, palette.secondary);
                        let width = if selected { 2.1 } else { 1.0_f32 };
                        if !edited {
                            painter.rect_stroke(
                                rect.expand(1.0),
                                chip_radius(rect) + 1.0,
                                Stroke::new(width, palette.accent),
                                StrokeKind::Outside,
                            );
                        }
                    }
                    continue;
                }
                let bg = if beat.is_some_and(|range| range.contains(&x)) && note.row.is_some() {
                    palette.beat
                } else if is_active && overlay.highlight_measure {
                    palette.measure
                } else {
                    palette.background
                };
                let glow = overlay.glow.get(&note.id).copied().unwrap_or(0.0);
                if full && note.harmonic {
                    painter.rect_filled(rect, 3, bg.lerp_to_gamma(palette.beat, glow));
                } else {
                    palette.capsule(painter, rect, glow);
                }
                if glow > 0.0 {
                    painter.rect_stroke(
                        rect,
                        chip_radius(rect),
                        Stroke::new(1.5_f32, palette.playback.gamma_multiply(glow)),
                        StrokeKind::Outside,
                    );
                }
                if full && note.harmonic {
                    let c = rect.center();
                    painter.add(Shape::closed_line(
                        vec![
                            rect.center_top(),
                            rect.right_center(),
                            rect.center_bottom(),
                            rect.left_center(),
                        ],
                        Stroke::new(1.0_f32, palette.accent),
                    ));
                    painter.text(
                        c,
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(m.fret_font * 0.83),
                        palette.ink,
                    );
                } else {
                    centered_fret(
                        painter,
                        rect,
                        label,
                        if g.grace {
                            m.fret_font * GRACE_SCALE
                        } else {
                            m.fret_font
                        },
                        if note.row.is_some() {
                            palette.ink
                        } else {
                            palette.warning
                        },
                    );
                }
                if selected || hovered {
                    painter.rect_stroke(
                        rect.expand(1.0),
                        chip_radius(rect) + 1.0,
                        Stroke::new(if selected { 2.1 } else { 1.0_f32 }, palette.accent),
                        StrokeKind::Outside,
                    );
                }
            }
            for mark in &col.marks {
                let spec = &source.events[mark.event].notes[mark.note].marks[mark.mark];
                let y = staff + self.layout.stem_shift(system, mark);
                let rect = mark.rect.translate(self.at(x, y).to_vec2());
                if mark.anchored {
                    let arrow = mark.arrow;
                    paint_anchored_mark(painter, spec, rect, arrow, &font, palette.accent);
                } else {
                    self.draw_mark(painter, spec, rect, &font, palette.accent);
                }
            }
            if measure.notation.is_some() {
                continue;
            }
            for rhythm in &col.rhythm {
                let event = &source.events[rhythm.event];
                let y = system.top + system.rhythm + rhythm.lane as f32 * m.rhythm_step;
                if !event.notes.is_empty() {
                    rhythm_args.event(self.at(x, y), rhythm);
                    continue;
                }
                let whole = u64::from(event.duration) == data.end - data.start;
                let mut rest = staff::Rest {
                    center: self.at(x, y + 4.0 * m.unit),
                    ticks: if whole { 1920 } else { rhythm.displayed_ticks },
                    flags: if whole { 0 } else { rhythm.notation.flags },
                };
                let mut gap = 5.0 * m.unit;
                if self.layout.staff_height > 0.0 && col.glyphs.is_empty() {
                    // Silence stands on the strings. Beside another voice it stays below them.
                    gap = m.staff_gap;
                    let strings = self.score.strings.len();
                    let middle = if rest.ticks >= 1920 {
                        // A whole rest hangs from a string.
                        ((strings - 1) / 2) as f32 * m.gap + gap
                    } else if rest.ticks >= 960 {
                        ((strings - 1) / 2) as f32 * m.gap
                    } else {
                        self.layout.staff_height / 2.0
                    };
                    rest.center = self.at(x, staff + middle);
                }
                staff::paint_rest(painter, rest.center, &rest, gap, palette.ink);
                for dot in 0..if whole { 0 } else { rhythm.notation.dots } {
                    let offset = vec2(1.1 + f32::from(dot) * 0.55, -0.5) * gap;
                    painter.circle_filled(rest.center + offset, 1.4 * m.unit, palette.ink);
                }
            }
        }
        if measure.notation.is_some() {
            return;
        }
        for beam in &measure.beams {
            if left + beam.right < self.bounds.left() || left + beam.left > self.bounds.right() {
                continue;
            }
            let y = system.top
                + system.rhythm
                + beam.lane as f32 * m.rhythm_step
                + (12.0 - f32::from(beam.level) * 3.0) * m.unit;
            painter.line_segment(
                [self.at(left + beam.left, y), self.at(left + beam.right, y)],
                Stroke::new(2.4 * m.unit, palette.secondary),
            );
        }
        for tuplet in &measure.tuplets {
            let y = system.top + system.rhythm + tuplet.lane as f32 * m.rhythm_step + 20.0 * m.unit;
            let a = self.at(left + tuplet.left, y);
            let b = self.at(left + tuplet.right, y);
            let center = a.lerp(b, 0.5);
            let label = tuplet.ratio.actual.to_string();
            let gap = (label.len() as f32 * 3.5 + 2.0) * m.unit;
            let stroke = Stroke::new(m.unit, palette.secondary);
            if center.x - gap > a.x {
                painter.line_segment([a, center - vec2(gap, 0.0)], stroke);
                painter.line_segment([center + vec2(gap, 0.0), b], stroke);
                for edge in [a, b] {
                    painter.line_segment([edge, edge - vec2(0.0, 3.0 * m.unit)], stroke);
                }
            }
            painter.text(
                center,
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(m.text_font),
                palette.secondary,
            );
        }
    }

    /// Ties between the notes above the tablature. Without tablature the links do this.
    fn paint_ties(
        &self,
        painter: &Painter,
        palette: &Palette,
        system: &System,
        visible: std::ops::Range<usize>,
    ) {
        let layout = self.layout;
        let u = layout.metrics.unit;
        let (from, to) = (layout.starts[visible.start], layout.starts[visible.end]);
        let (start, end) = (
            layout.starts[system.range.start],
            layout.starts[system.range.end],
        );
        for geom in &layout.links[layout.overlapping_links(self.score, from, to)] {
            let link = &self.score.links[geom.index];
            let Some((a, b)) = geom.heads else {
                continue;
            };
            if link.start >= end || link.end < start {
                continue;
            }
            let x = |tick: Tick| layout.measures[layout.measure_at(tick as f64)].x;
            let left = if link.start < start {
                layout.gutter + layout.measures[system.range.start].lead
            } else {
                x(link.start) + a.right()
            };
            let right = if link.end >= end {
                system.width - 5.0 * u
            } else {
                x(link.end) + b.left()
            };
            if left < right {
                let y = system.top + system.notes + a.center().y;
                let points = NoteLink::new(
                    eframe::egui::pos2(left, y),
                    eframe::egui::pos2(right, y),
                    Symbol::Tie,
                    false,
                    (true, false),
                    u,
                );
                self.arc(painter, points, palette.ink);
            }
        }
    }

    /// The rows of the tablature, if it is shown.
    fn shown_strings(&self) -> impl Iterator<Item = (usize, &String)> {
        let shown = self.layout.options.shows != Shows::Notation;
        let strings = self.score.strings.iter().enumerate();
        strings.filter(move |_| shown)
    }

    fn meter_x(&self, measure: usize, system_start: bool) -> f32 {
        let signs = self.score.clef.map_or(0, |clef| {
            self.key_signs(clef, measure, system_start).1.len()
        });
        self.key_x(measure, system_start) + staff::key_room(signs) * self.layout.metrics.staff_gap
    }

    fn key_x(&self, measure: usize, system_start: bool) -> f32 {
        let clef = if system_start { staff::CLEF_ROOM } else { 0.0 };
        self.layout.measures[measure].x + clef * self.layout.metrics.staff_gap
    }

    /// Where the key signature of a measure starts, and its signs. Most measures have none.
    fn key_signs(&self, clef: Clef, measure: usize, system_start: bool) -> (f32, Vec<(i32, i8)>) {
        let data = &self.score.measures[measure];
        let signs = if system_start || data.old_key.is_some() {
            staff::key_signs(clef, data.key, data.old_key)
        } else {
            Vec::new()
        };
        (self.key_x(measure, system_start), signs)
    }

    /// The key signature together with the clef in front of it, so C major can be clicked too.
    fn key_rect(&self, clef: Clef, measure: usize, system_start: bool, top: f32) -> Option<Rect> {
        let (x, signs) = self.key_signs(clef, measure, system_start);
        if signs.is_empty() && !system_start {
            return None;
        }
        let gap = self.layout.metrics.staff_gap;
        let left = self.layout.measures[measure].x + 0.2 * gap;
        let right = x + staff::key_room(signs.len()) * gap;
        Some(Rect::from_min_max(
            self.at(left, top - gap),
            self.at(right, top + 5.0 * gap),
        ))
    }

    /// Where a time signature on the tablature starts. It is centered on the strings.
    fn tab_meter_at(&self, system: &System, measure: usize, gap: f32) -> Pos2 {
        let middle = system.top + system.staff + self.layout.staff_height / 2.0;
        self.at(self.layout.measures[measure].x, middle - 2.0 * gap)
    }

    /// Whether the heading names the time signature. A staff has its own, and so do the strings
    /// where it changes.
    fn meter_shown(&self, measure: usize, system_start: bool) -> bool {
        let geometry = &self.layout.measures[measure];
        geometry.notation.is_none()
            && geometry.tab_meter.is_none()
            && (!self.layout.options.changes_only
                || system_start
                || self.score.measures[measure].meter_changed)
    }

    fn tempo_shown(&self, measure: usize, column: usize, system_start: bool) -> Option<u32> {
        let data = &self.score.measures[measure];
        let source = &data.columns[column];
        if self.layout.options.changes_only {
            source
                .tempo
                .filter(|_| source.tempo_changed)
                .or_else(|| (system_start && column == 0).then_some(data.initial_tempo))
        } else {
            source.tempo
        }
    }

    /// The key, time signature or tempo mark under a point on the screen.
    pub(super) fn score_mark(
        &self,
        ui: &Ui,
        at: Pos2,
    ) -> Option<(super::viewport::ScoreMark, Rect)> {
        use super::viewport::ScoreMark;
        let layout = self.layout;
        let m = layout.metrics;
        let font = FontId::proportional(m.text_font);
        let size = |text: String| {
            ui.painter()
                .layout_no_wrap(text, font.clone(), Color32::WHITE)
                .size()
        };
        for system in &layout.systems[layout.visible_systems(self.bounds)] {
            for index in layout.visible_measures(system, self.bounds) {
                let geometry = &layout.measures[index];
                if geometry.notation.is_some()
                    && let Some(clef) = self.score.clef
                    && let start = index == system.range.start
                    && let Some(rect) = self.key_rect(clef, index, start, system.top + system.notes)
                    && rect.contains(at)
                {
                    return Some((ScoreMark::Key(index), rect));
                }
                if let Some(gap) = geometry.tab_meter {
                    let corner = self.tab_meter_at(system, index, gap);
                    let rect = staff::meter_rect(corner, gap).expand(3.0);
                    if rect.contains(at) {
                        return Some((ScoreMark::Meter(index), rect));
                    }
                }
                if geometry.notation.is_some() && self.score.measures[index].meter_changed {
                    let x = self.meter_x(index, index == system.range.start);
                    let corner = self.at(x, system.top + system.notes);
                    let rect = staff::meter_rect(corner, m.staff_gap).expand(3.0);
                    if rect.contains(at) {
                        return Some((ScoreMark::Meter(index), rect));
                    }
                }
            }
            let heading_top = system.top + system.ending_space;
            let row = self.at(0.0, heading_top).y..=self.at(0.0, heading_top + 40.0 * m.unit).y;
            if !row.contains(&at.y) {
                continue;
            }
            for index in layout.visible_measures(system, self.bounds) {
                let start = index == system.range.start;
                let left = layout.measures[index].x;
                let data = &self.score.measures[index];
                if self.meter_shown(index, start)
                    && let Some(meter) = data.heading.split("   ").nth(1)
                {
                    let lead = size(format!("{}   ", index + 1)).x;
                    let text = size(meter.into());
                    let middle = self.at(left + 8.0 * m.unit, heading_top + 12.0 * m.unit);
                    let rect = Rect::from_min_size(middle + vec2(lead, -text.y / 2.0), text)
                        .expand2(vec2(5.0, 3.0));
                    if rect.contains(at) {
                        return Some((ScoreMark::Meter(index), rect));
                    }
                }
                for (column, geometry) in layout.measures[index].columns.iter().enumerate() {
                    let Some(tempo) = self.tempo_shown(index, column, start) else {
                        continue;
                    };
                    let text = size(format!("= {}", f64::from(tempo) / 1000.0));
                    let width = text.x + 9.0 * m.unit;
                    let middle = self.at(left + geometry.x, heading_top + 30.0 * m.unit);
                    let rect =
                        Rect::from_center_size(middle, vec2(width, text.y)).expand2(vec2(5.0, 2.0));
                    if rect.contains(at) {
                        return Some((ScoreMark::Tempo(geometry.tick), rect));
                    }
                }
            }
        }
        None
    }

    fn paint_tempo(
        &self,
        painter: &Painter,
        x: f32,
        y: f32,
        tempo: u32,
        font: &FontId,
        color: Color32,
    ) {
        let unit = self.layout.metrics.unit;
        let text = format!("= {}", f64::from(tempo) / 1000.0);
        let galley = painter.layout_no_wrap(text, font.clone(), color);
        let p = self.at(x - (galley.size().x + 9.0 * unit) * 0.5, y);
        painter.circle_filled(p + vec2(2.5, 2.5) * unit, 2.5 * unit, color);
        painter.line_segment(
            [p + vec2(4.5, 2.0) * unit, p + vec2(4.5, -6.0) * unit],
            Stroke::new(unit, color),
        );
        painter.galley(p + vec2(9.0 * unit, -galley.size().y * 0.5), galley, color);
    }

    fn draw_mark(&self, painter: &Painter, mark: &Mark, rect: Rect, font: &FontId, color: Color32) {
        if self.layout.options.techniques == Techniques::Simplified && mark.symbol != Symbol::Tie {
            painter.circle_stroke(
                rect.center(),
                4.0 * self.layout.metrics.unit,
                Stroke::new(1.3_f32, color),
            );
        } else {
            paint_mark(painter, mark, rect, font, color);
        }
    }

    fn repeat(
        &self,
        painter: &Painter,
        palette: &Palette,
        x: f32,
        top: f32,
        bottom: f32,
        direction: f32,
    ) {
        let unit = self.layout.metrics.unit;
        painter.vline(
            self.at(x, 0.0).x,
            self.at(0.0, top).y..=self.at(0.0, bottom).y,
            Stroke::new(2.3 * unit, palette.ink),
        );
        let center = (top + bottom) * 0.5;
        for y in [center - 4.0 * unit, center + 4.0 * unit] {
            painter.circle_filled(
                self.at(x + direction * 5.5 * unit, y),
                1.7 * unit,
                palette.ink,
            );
        }
    }

    fn paint_segment(&self, painter: &Painter, palette: &Palette, segment: Segment<'_>) {
        if let Some(path) = segment.path {
            self.paint_note_link(painter, palette, &segment, path);
            return;
        }
        let Segment {
            mark,
            span,
            descending,
            x0,
            x1,
            y,
            from_previous,
            to_next,
            label_width,
            path: _,
            named: _,
            ticks: _,
        } = segment;
        if span {
            let line = mark.symbol.line();
            if line.is_none()
                || line == Some(Line::Dashes)
                || self.layout.options.techniques == Techniques::Simplified
            {
                self.paint_dashes(painter, palette, &segment);
            } else {
                self.paint_line(painter, palette, &segment);
            }
            return;
        }
        let unit = self.layout.metrics.unit;
        let stroke = Stroke::new(1.3 * unit, palette.accent);
        let center = (x0 + x1) * 0.5;
        let label_y = y - 4.5 * unit;
        let line_y = y + 3.5 * unit;
        let font = FontId::proportional(self.layout.metrics.text_font);
        if matches!(mark.symbol, Symbol::LegatoSlide | Symbol::ShiftSlide) {
            let rise = if descending { -1.0 } else { 1.0 } * 3.0 * unit;
            painter.line_segment(
                [self.at(x0, line_y + rise), self.at(x1, line_y - rise)],
                stroke,
            );
        } else {
            painter.add(
                eframe::egui::epaint::QuadraticBezierShape::from_points_stroke(
                    [
                        self.at(x0, line_y + 3.0 * unit),
                        self.at(center, line_y - 4.0 * unit),
                        self.at(x1, line_y + 3.0 * unit),
                    ],
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ),
            );
        }
        if mark.symbol != Symbol::Tie && x1 - x0 > label_width {
            let rect =
                Rect::from_center_size(self.at(center, label_y), vec2(label_width, 10.0 * unit));
            self.draw_mark(painter, mark, rect, &font, palette.accent);
        }
        if from_previous {
            self.continuation(painter, x0, line_y, -1.0, stroke);
        }
        if to_next {
            self.continuation(painter, x1, line_y, 1.0, stroke);
        }
    }

    /// A label, dashes and a closing bar. The next line of music repeats the label.
    fn paint_dashes(&self, painter: &Painter, palette: &Palette, segment: &Segment<'_>) {
        let unit = self.layout.metrics.unit;
        let color = palette.accent;
        let y = self.at(0.0, segment.y).y;
        let left = self.at(segment.x0, 0.0).x;
        let right = self.at(segment.x1, 0.0).x;
        let label = if self.layout.options.techniques == Techniques::Simplified {
            let center = eframe::egui::pos2(left + 5.0 * unit, y);
            painter.circle_stroke(center, 4.0 * unit, Stroke::new(1.3_f32, color));
            9.0 * unit
        } else {
            let font = FontId::proportional(self.layout.metrics.text_font);
            let at = eframe::egui::pos2(left, y);
            let text = segment.mark.text();
            painter
                .text(at, Align2::LEFT_CENTER, text, font, color)
                .width()
        };
        let start = left + label + 5.0 * unit;
        if right - start < 6.0 * unit {
            return;
        }
        let stroke = Stroke::new(unit, color);
        // Dashes keep their places while a long line scrolls by.
        let step = 7.0 * unit;
        let hidden = ((painter.clip_rect().left() - start) / step)
            .floor()
            .max(0.0);
        let from = eframe::egui::pos2(start + hidden * step, y);
        let to = eframe::egui::pos2(right.min(painter.clip_rect().right() + step), y);
        if from.x < to.x {
            painter.extend(Shape::dashed_line(
                &[from, to],
                stroke,
                4.0 * unit,
                3.0 * unit,
            ));
        }
        if !segment.to_next {
            painter.vline(right, y - 4.0 * unit..=y + 4.0 * unit, stroke);
        }
    }

    /// The wave of a vibrato or trill, or the path of the whammy bar.
    fn paint_line(&self, painter: &Painter, palette: &Palette, segment: &Segment<'_>) {
        let unit = self.layout.metrics.unit;
        let color = palette.accent;
        let mark = segment.mark;
        let y = self.at(0.0, segment.y).y;
        let mut left = self.at(segment.x0, 0.0).x;
        let right = self.at(segment.x1, 0.0).x;
        let font = FontId::proportional(self.layout.metrics.text_font);
        if mark.symbol.line() == Some(Line::Curve) {
            // A small movement stays shallow, and a dive uses the whole height.
            let (peak, end) = mark.peak_and_end();
            let length = segment.ticks.max(1) as f32;
            let depth = (4.0 + f32::from(peak.unsigned_abs()) / 100.0).min(8.0) * unit;
            let largest = f32::from(peak.unsigned_abs().max(1));
            let top = y - 1.0 * unit;
            let point = |tick: u64, cents: i16| {
                let x = left + (right - left) * (tick as f32 / length).min(1.0);
                eframe::egui::pos2(x, top - f32::from(cents) / largest * depth)
            };
            let base = if peak > 0 { depth } else { 0.0 };
            let mut points: Vec<_> = mark
                .curve
                .iter()
                .map(|&(tick, cents)| point(tick, cents) + vec2(0.0, base))
                .collect();
            points.push(point(segment.ticks, end) + vec2(0.0, base));
            painter.add(Shape::line(points, Stroke::new(1.3 * unit, color)));
            let deepest = mark.curve.iter().filter(|&&(_, cents)| cents == peak);
            let middle = deepest.clone().map(|&(tick, _)| point(tick, 0).x);
            let count = deepest.count().max(1) as f32;
            let x = if mark.symbol == Symbol::Dive || end == peak {
                (left + right) * 0.5
            } else {
                middle.sum::<f32>() / count
            };
            painter.text(
                eframe::egui::pos2(x, y - 5.0 * unit),
                Align2::CENTER_CENTER,
                &mark.suffix,
                FontId::proportional(font.size * AMOUNT_SCALE),
                color,
            );
            return;
        }
        if mark.symbol == Symbol::Trill {
            let at = eframe::egui::pos2(left, y);
            let text = mark.symbol.info().0;
            let label = painter.text(at, Align2::LEFT_CENTER, text, font, color);
            left = label.right() + 2.0 * unit;
        }
        let (height, step, width) = if mark.symbol == Symbol::WideVibrato {
            (3.4, 3.2, 1.6)
        } else {
            (1.7, 2.3, 1.5)
        };
        let step = step * unit;
        let clip = painter.clip_rect();
        let first = ((clip.left() - left) / step).floor().max(0.0) as usize;
        let last = ((right.min(clip.right()) - left) / step).ceil().max(0.0) as usize;
        if first >= last {
            return;
        }
        let points = (first..=last)
            .map(|index| {
                let side = if index % 2 == 0 { height } else { -height };
                eframe::egui::pos2(left + index as f32 * step, y + side * unit)
            })
            .collect();
        painter.add(Shape::line(points, Stroke::new(width * unit, color)));
    }

    fn paint_note_link(
        &self,
        painter: &Painter,
        palette: &Palette,
        segment: &Segment<'_>,
        path: NoteLink,
    ) {
        let unit = self.layout.metrics.unit;
        let grace = segment.mark.symbol == Symbol::Grace;
        let color = if grace { palette.accent } else { palette.ink };
        let stroke = Stroke::new(1.3 * unit, color);
        let screen = |p: Pos2| p + self.origin.to_vec2();
        if path.slide {
            painter.line_segment([screen(path.from), screen(path.to)], stroke);
        }
        self.arc(painter, path, color);
        if segment.named
            && matches!(segment.mark.symbol, Symbol::Hammer | Symbol::Pull)
            && path.to.x - path.from.x >= 7.0 * unit
        {
            let (offset, align) = if path.below {
                (0.5, Align2::CENTER_TOP)
            } else {
                (-0.5, Align2::CENTER_BOTTOM)
            };
            painter.text(
                screen(path.middle() + vec2(0.0, offset * unit)),
                align,
                segment.mark.symbol.info().0,
                FontId::proportional(9.0 * unit),
                color,
            );
        }
        if !path.slide && !grace {
            // An open arc at the edge of a line already says that it goes on.
            return;
        }
        if segment.from_previous {
            self.continuation(painter, path.from.x, path.from.y, -1.0, stroke);
        }
        if segment.to_next {
            self.continuation(painter, path.to.x, path.to.y, 1.0, stroke);
        }
    }

    /// An arc as printed music has it: thin at its ends and thicker in the middle.
    fn arc(&self, painter: &Painter, path: NoteLink, color: Color32) {
        let unit = self.layout.metrics.unit;
        let Some(control) = path.control else { return };
        let screen = |p: Pos2| p + self.origin.to_vec2();
        let swell = if control.y > path.from.y { 2.0 } else { -2.0 } * unit;
        for depth in [0.0, swell] {
            let points = [path.from, control + vec2(0.0, depth), path.to].map(screen);
            painter.add(
                eframe::egui::epaint::QuadraticBezierShape::from_points_stroke(
                    points,
                    false,
                    Color32::TRANSPARENT,
                    Stroke::new(unit, color),
                ),
            );
        }
    }

    fn continuation(&self, painter: &Painter, x: f32, y: f32, direction: f32, stroke: Stroke) {
        let u = self.layout.metrics.unit;
        painter.add(Shape::line(
            vec![
                self.at(x - direction * 5.0 * u, y - 3.0 * u),
                self.at(x, y),
                self.at(x - direction * 5.0 * u, y + 3.0 * u),
            ],
            stroke,
        ));
    }

    pub fn link_tooltip(&self, point: Pos2) -> Option<String> {
        let system = &self.layout.systems[self
            .layout
            .visible_systems(Rect::from_min_max(point, point))
            .next()?];
        let visible = self
            .layout
            .visible_measures(system, Rect::from_min_max(point, point));
        let m = self.layout.metrics;
        for index in visible.clone() {
            let measure = &self.layout.measures[index];
            let passes = &self.score.measures[index].ending_passes;
            if !passes.is_empty()
                && (system.top..system.top + system.ending_space).contains(&point.y)
                && (measure.x..measure.x + measure.width).contains(&point.x)
            {
                return Some(format!(
                    "Alternate ending · passes {}",
                    passes
                        .iter()
                        .map(u8::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            for group in &measure.tuplets {
                let y =
                    system.top + system.rhythm + group.lane as f32 * m.rhythm_step + 20.0 * m.unit;
                if (point.y - y).abs() <= 5.0 * m.unit
                    && (measure.x + group.left..=measure.x + group.right).contains(&point.x)
                {
                    return Some(format!(
                        "Tuplet · {} in the time of {}",
                        group.ratio.actual, group.ratio.normal
                    ));
                }
            }
        }
        self.segments(system, visible)
            .find(|segment| {
                if let Some(path) = segment.path {
                    return path.hit(point, self.layout.metrics.unit);
                }
                point.x >= segment.x0
                    && point.x <= segment.x1
                    && (point.y - segment.y).abs() <= self.layout.metrics.mark_step * 0.5
            })
            .map(|segment| segment.mark.tooltip())
    }

    pub fn segments(
        &self,
        system: &System,
        visible: std::ops::Range<usize>,
    ) -> impl Iterator<Item = Segment<'_>> {
        let starts = &self.layout.starts;
        let start = starts[system.range.start];
        let end = starts[system.range.end];
        let visible_start = starts[visible.start];
        let visible_end = starts[visible.end];
        let range = self
            .layout
            .overlapping_links(self.score, visible_start, visible_end);
        let u = self.layout.metrics.unit;
        self.layout.links[range].iter().filter_map(move |geom| {
            let link = &self.score.links[geom.index];
            if link.start >= end
                || link.end < start
                || (link.span && link.end == start)
                || link.start > visible_end
                || link.end < visible_start
            {
                return None;
            }
            let from_previous = link.start < start;
            let to_next = link.end >= end
                && system.range.end < self.layout.measures.len()
                && (!link.span || link.end > end);
            if let Some((a, b)) = geom.endpoints {
                let staff = system.top + system.staff;
                let x0 = if from_previous {
                    // After the clef or time signature of the line.
                    let lead = self.layout.measures[system.range.start].lead;
                    self.layout.gutter + lead + 4.0 * u
                } else {
                    self.layout.measures[self.layout.measure_at(link.start as f64)].x
                        + if geom.clear {
                            a.center().x + 2.0 * u
                        } else {
                            a.right() + u
                        }
                };
                let x1 = if to_next {
                    system.width - 5.0 * u
                } else {
                    self.layout.measures[self.layout.measure_at(link.end as f64)].x
                        + if geom.clear {
                            b.center().x - 2.0 * u
                        } else {
                            b.left() - u
                        }
                };
                let edge = |rect: Rect| match (geom.clear, geom.below) {
                    (false, _) => rect.center().y,
                    (true, false) => rect.top(),
                    (true, true) => rect.bottom(),
                };
                let a_y = edge(if from_previous { b } else { a });
                let b_y = edge(if to_next { a } else { b });
                let path = NoteLink::new(
                    eframe::egui::pos2(x0, staff + a_y),
                    eframe::egui::pos2(x1, staff + b_y),
                    link.mark.symbol,
                    link.descending,
                    (geom.below, geom.clear),
                    u,
                );
                return (x1 > x0).then_some(Segment {
                    mark: &link.mark,
                    span: false,
                    descending: link.descending,
                    x0,
                    x1,
                    y: staff + a_y,
                    from_previous,
                    to_next,
                    label_width: geom.label_width,
                    path: Some(path),
                    named: geom.named,
                    ticks: 0,
                });
            }
            let labeled = link.span && link.mark.symbol.line() != Some(Line::Curve);
            let x0 = if from_previous {
                let lead = self.layout.measures[system.range.start].lead;
                self.layout.gutter + lead + 4.0 * u
            } else {
                let x = self.layout.point_at(link.start as f64)?.1.x;
                if labeled { x - 7.0 * u } else { x }
            };
            let x1 = if link.end >= end {
                system.width - 5.0 * u
            } else {
                let next = self.layout.point_at(link.end as f64)?.1.x;
                let bar = self.layout.measures[self.layout.measure_at(link.end as f64)].x;
                let last = next
                    - match (link.span, labeled) {
                        (true, true) => 11.0 * u,
                        (true, false) => 9.0 * u,
                        _ => 0.0,
                    };
                // What lasts to the end of a measure stops at its bar line.
                if link.span && starts.binary_search(&link.end).is_ok() {
                    bar - 5.0 * u
                } else {
                    last
                }
            }
            .max(if link.span { x0 + 14.0 * u } else { x0 });
            (x1 > x0).then_some(Segment {
                mark: &link.mark,
                span: link.span,
                descending: link.descending,
                x0,
                x1,
                y: system.top + system.link_y - geom.lane as f32 * self.layout.metrics.mark_step,
                from_previous,
                to_next,
                label_width: geom.label_width,
                path: None,
                named: true,
                ticks: link.end - link.start,
            })
        })
    }
}

pub(super) struct Segment<'a> {
    pub mark: &'a Mark,
    pub span: bool,
    pub descending: bool,
    pub x0: f32,
    pub x1: f32,
    pub y: f32,
    pub from_previous: bool,
    pub to_next: bool,
    pub label_width: f32,
    pub path: Option<NoteLink>,
    pub named: bool,
    /// Length of a line above the music.
    pub ticks: Tick,
}

fn paint_anchored_mark(
    painter: &Painter,
    mark: &Mark,
    rect: Rect,
    arrow: Option<(f32, bool)>,
    font: &FontId,
    color: Color32,
) {
    let unit = font.size / 11.0;
    let small = FontId::proportional(font.size * AMOUNT_SCALE);
    if let Some((stand, named)) = arrow {
        paint_bend(painter, mark, rect, (stand, named), small, color);
        return;
    }
    let y = rect.top() + 10.0 * unit;
    let x = rect.left();
    let p = |dx: f32, dy: f32| eframe::egui::pos2(x + dx * unit, y + dy * unit);
    let stroke = Stroke::new(1.3 * unit, color);
    match mark.symbol {
        Symbol::SlideInUp => {
            painter.line_segment([p(3.0, 5.0), p(17.0, -1.0)], stroke);
        }
        Symbol::SlideInDown => {
            painter.line_segment([p(3.0, -5.0), p(17.0, 1.0)], stroke);
        }
        Symbol::SlideOutUp => {
            painter.line_segment([p(0.0, 1.0), p(14.0, -5.0)], stroke);
        }
        Symbol::SlideOutDown => {
            painter.line_segment([p(0.0, -1.0), p(14.0, 5.0)], stroke);
        }
        Symbol::Trill => {
            painter.text(p(1.0, 0.0), Align2::LEFT_CENTER, &mark.suffix, small, color);
        }
        _ => {
            let fall = if mark.symbol == Symbol::ScrapeUp {
                -0.35
            } else {
                0.35
            };
            let points = (0..11).map(|i| {
                let side = if i % 2 == 0 { 1.3 } else { -1.3 };
                let across = i as f32 * 2.0;
                p(across, (across - 10.0) * fall + side)
            });
            painter.add(Shape::line(points.collect(), stroke));
        }
    }
}

/// An arrow from the fret to above the strings, as far as the bend goes and back.
fn paint_bend(
    painter: &Painter,
    mark: &Mark,
    rect: Rect,
    (stand, named): (f32, bool),
    font: FontId,
    color: Color32,
) {
    let unit = font.size / (11.0 * AMOUNT_SCALE);
    let stroke = Stroke::new(1.3 * unit, color);
    let at = eframe::egui::pos2;
    let (fret, top) = (rect.bottom() - 4.0 * unit, rect.top() + 13.0 * unit);
    let x = rect.left() + stand;
    let head = |tip: Pos2, down: f32| {
        let side = |dx: f32| tip + vec2(dx, -4.5 * down) * unit;
        painter.add(Shape::convex_polygon(
            vec![tip, side(-2.4), side(2.4)],
            color,
            Stroke::NONE,
        ));
    };
    let curve = |from: Pos2, corner: Pos2, to: Pos2| {
        painter.add(
            eframe::egui::epaint::QuadraticBezierShape::from_points_stroke(
                [from, corner, to],
                false,
                Color32::TRANSPARENT,
                stroke,
            ),
        );
    };
    let (peak, end) = mark.peak_and_end();
    if mark.symbol == Symbol::Release {
        let from = at(rect.left(), top);
        let share = f32::from(end.unsigned_abs()) / f32::from(peak.unsigned_abs().max(1));
        let tip = at(x, fret + (top - fret) * share.min(0.8));
        curve(from, at(x, top), tip - vec2(0.0, 3.0 * unit));
        head(tip, 1.0);
    } else {
        let tip = at(x, top);
        if mark.symbol == Symbol::PreBend {
            painter.line_segment([at(x, fret), tip + vec2(0.0, 3.0 * unit)], stroke);
        } else {
            curve(
                at(rect.left(), fret),
                at(x, fret),
                tip + vec2(0.0, 3.0 * unit),
            );
        }
        head(tip, -1.0);
        if end.unsigned_abs() < peak.unsigned_abs() {
            let share = f32::from(end.unsigned_abs()) / f32::from(peak.unsigned_abs());
            let back = at(x + 13.0 * unit, fret + (top - fret) * share.min(0.8));
            curve(tip, at(back.x, top), back - vec2(0.0, 3.0 * unit));
            head(back, 1.0);
            if end != 0 {
                painter.text(
                    back + vec2(4.0, -3.0) * unit,
                    Align2::LEFT_CENTER,
                    super::symbols::amount(end),
                    font.clone(),
                    color,
                );
            }
        }
    }
    if named {
        painter.text(
            at(x, rect.top() + 6.5 * unit),
            Align2::CENTER_CENTER,
            &mark.suffix,
            font,
            color,
        );
    }
}

#[derive(Clone, Copy)]
pub(super) struct NoteLink {
    pub from: Pos2,
    pub to: Pos2,
    pub control: Option<Pos2>,
    pub slide: bool,
    pub below: bool,
}

impl NoteLink {
    fn new(
        mut from: Pos2,
        mut to: Pos2,
        symbol: Symbol,
        descending: bool,
        (below, clear): (bool, bool),
        unit: f32,
    ) -> Self {
        let slide = matches!(symbol, Symbol::LegatoSlide | Symbol::ShiftSlide);
        let arch = match symbol {
            Symbol::ShiftSlide => 0.0,
            Symbol::LegatoSlide => -7.0,
            // Longer arcs are deeper, up to what fits between two strings.
            Symbol::Tie => {
                let depth = ((to.x - from.x) / unit * 0.3).clamp(7.0, 12.0);
                if below { depth } else { -depth }
            }
            _ if clear => {
                let depth = ((to.x - from.x) / unit * 0.3).clamp(8.0, 13.0);
                if below { depth } else { -depth }
            }
            _ if below => 6.0,
            _ => -8.0,
        };
        if slide {
            let rise = if descending { -3.0 } else { 3.0 } * unit;
            from.y += rise;
            to.y -= rise;
        } else {
            let inset = if clear {
                0.0
            } else if below {
                3.0
            } else {
                -3.0
            } * unit;
            from.y += inset;
            to.y += inset;
        }
        let control = (arch != 0.0).then(|| from.lerp(to, 0.5) + vec2(0.0, arch * unit));
        Self {
            from,
            to,
            control,
            slide,
            below,
        }
    }

    fn middle(self) -> Pos2 {
        self.at(0.5)
    }

    fn at(self, t: f32) -> Pos2 {
        let control = self.control.unwrap_or_else(|| self.from.lerp(self.to, 0.5));
        self.from.lerp(control, t).lerp(control.lerp(self.to, t), t)
    }

    fn hit(self, point: Pos2, unit: f32) -> bool {
        if !(self.from.x..=self.to.x).contains(&point.x) {
            return false;
        }
        let t = (point.x - self.from.x) / (self.to.x - self.from.x);
        (self.at(t).y - point.y).abs() < 5.0 * unit
            || (self.slide && (self.from.lerp(self.to, t).y - point.y).abs() < 4.0 * unit)
    }
}

struct RhythmPaint<'a> {
    painter: &'a Painter,
    palette: &'a Palette,
    unit: f32,
    font: &'a FontId,
}

impl RhythmPaint<'_> {
    fn event(&mut self, p: Pos2, glyph: &super::layout::RhythmGeometry) {
        let duration = glyph.displayed_ticks;
        let u = self.unit;
        let color = self.palette.secondary;
        let stroke = Stroke::new(1.2 * u, color);
        let n = glyph.notation;
        if glyph.midi_estimate && !n.exact {
            self.painter
                .text(p, Align2::CENTER_CENTER, "≈", self.font.clone(), color);
            return;
        }
        if n.stem {
            // A half note has a short stem and a whole note has none.
            let top = if duration >= 960 && n.exact { 5.0 } else { 0.0 };
            self.painter
                .line_segment([p + vec2(0.0, top) * u, p + vec2(0.0, 12.0) * u], stroke);
            for flag in glyph.beam_flags..n.flags {
                let y = 12.0 - f32::from(flag) * 3.0;
                let tip = if glyph.beam_flags > 0 {
                    p + vec2(glyph.hook, y * u)
                } else {
                    p + vec2(5.5, y) * u
                };
                let bar = Stroke::new(2.0 * u, color);
                self.painter.line_segment([p + vec2(0.0, y) * u, tip], bar);
            }
        }
        let (dot_x, dot_y) = match (glyph.beam_flags, n.flags) {
            (0, 0) => (4.0, 10.5),
            (0, _) => (9.0, 10.5),
            _ => (4.5, 3.5),
        };
        for dot in 0..n.dots {
            self.painter.circle_filled(
                p + vec2(dot_x + f32::from(dot) * 4.0, dot_y) * u,
                1.3 * u,
                color,
            );
        }
        if glyph.midi_estimate {
            self.painter.text(
                p + vec2(6.0 + f32::from(n.dots) * 4.0, 0.0) * u,
                Align2::LEFT_CENTER,
                "≈",
                self.font.clone(),
                color,
            );
        } else if !n.exact {
            self.painter.text(
                p + vec2(5.0, 0.0) * u,
                Align2::LEFT_CENTER,
                format!("{duration}t"),
                self.font.clone(),
                color,
            );
        }
    }
}
