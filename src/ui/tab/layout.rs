//! Measured score geometry and tick-to-screen interpolation. This module does no painting.
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap, HashMap, HashSet},
    ops::Range,
};

use eframe::egui::{Pos2, Rect, Vec2, pos2, vec2};
use fretforge::{engraving::Rhythm, music::Tick};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{
    score::{MeasureData, TabScore},
    staff::{self, Staff},
    symbols::{Mark, Symbol},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub(in crate::ui) enum Mode {
    #[default]
    Wrapped,
    Horizontal,
}

/// What the score consists of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub(in crate::ui) enum Shows {
    #[default]
    Tablature,
    Both,
    Notation,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub(in crate::ui) enum Techniques {
    #[default]
    Full,
    Simplified,
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Options {
    pub width: f32,
    pub zoom: f32,
    pub mode: Mode,
    pub shows: Shows,
    /// Keeps room above and below the staff for new notes.
    pub writing: bool,
    pub techniques: Techniques,
    pub source_effects: bool,
    pub changes_only: bool,
    pub rhythm: bool,
    pub font_size: f32,
    pub font_measurement: Vec2,
    pub pixels_per_point: f32,
}

pub(super) fn zoom(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.60, 2.0)
    } else {
        1.0
    }
}

#[derive(Clone, Copy)]
pub(super) struct Metrics {
    pub unit: f32,
    pub fret_font: f32,
    pub text_font: f32,
    pub gap: f32,
    pub mark_step: f32,
    pub rhythm_step: f32,
    /// Distance between the lines of the notation staff.
    pub staff_gap: f32,
}

impl Metrics {
    fn new(options: Options) -> Self {
        let unit = zoom(options.zoom) * (options.font_size / 15.0).clamp(0.75, 1.7);
        Self {
            unit,
            fret_font: 15.0 * unit,
            text_font: 11.0 * unit,
            gap: 18.0 * unit,
            mark_step: 17.0 * unit,
            rhythm_step: 27.0 * unit,
            staff_gap: 8.5 * unit,
        }
    }
}

pub(super) struct Glyph {
    pub rect: Rect,
    pub event: usize,
    pub note: usize,
    pub grace: bool,
    /// The rectangle belongs to a note head instead of a fret number.
    pub on_staff: bool,
}

pub(super) const GRACE_SCALE: f32 = 0.65;
/// Size of the amount of a bend next to other marks.
pub(super) const AMOUNT_SCALE: f32 = 0.92;

pub(super) struct MarkGeometry {
    pub rect: Rect,
    pub event: usize,
    pub note: usize,
    pub mark: usize,
    pub anchored: bool,
    /// The voice whose stem carries the mark. Its rectangle is then relative to that stem.
    pub stem: Option<usize>,
    /// How many notes of the chord share the mark.
    pub notes: usize,
    /// The arrow of a bend: how far it stands from the fret, and whether it names its amount.
    pub arrow: Option<(f32, bool)>,
}

impl MarkGeometry {
    /// A bend rises over other strings, so only its two ends are the mark.
    fn contains(&self, p: Pos2, unit: f32) -> bool {
        self.rect.contains(p)
            && (self.arrow.is_none()
                || p.y < self.rect.top() + 16.0 * unit
                || p.y > self.rect.bottom() - 14.0 * unit)
    }
}

pub(super) struct RhythmGeometry {
    pub lane: usize,
    pub event: usize,
    pub notation: Rhythm,
    pub displayed_ticks: u32,
    pub midi_estimate: bool,
    pub beam_flags: u8,
    pub hook: f32,
}

pub(super) struct Column {
    pub x: f32,
    pub tick: Tick,
    pub glyphs: Vec<Glyph>,
    pub marks: Vec<MarkGeometry>,
    pub rhythm: Vec<RhythmGeometry>,
}

pub(super) struct Beam {
    pub left: f32,
    pub right: f32,
    pub lane: usize,
    pub level: u8,
}

pub(super) struct TupletGeometry {
    pub left: f32,
    pub right: f32,
    pub lane: usize,
    pub ratio: fretforge::music::TupletRatio,
}

pub(super) struct Measure {
    pub x: f32,
    pub width: f32,
    pub system: usize,
    pub columns: Vec<Column>,
    pub beams: Vec<Beam>,
    pub tuplets: Vec<TupletGeometry>,
    pub notation: Option<Staff>,
    /// Room before the first beat for a clef and a time signature.
    pub lead: f32,
    /// Line distance of a time signature on the tablature, where there is one.
    pub tab_meter: Option<f32>,
    marks: usize,
    unresolved: usize,
    voices: usize,
}

impl Measure {
    /// Moves the content to make room at the start.
    fn make_room(&mut self, dx: f32) {
        self.lead += dx;
        self.width += dx;
        for column in &mut self.columns {
            column.x += dx;
        }
        for beam in &mut self.beams {
            beam.left += dx;
            beam.right += dx;
        }
        for tuplet in &mut self.tuplets {
            tuplet.left += dx;
            tuplet.right += dx;
        }
        if let Some(staff) = &mut self.notation {
            staff.shift(dx);
        }
    }

    pub fn x_at(&self, tick: f64, start: Tick, end: Tick, pad: f32) -> f32 {
        let upper = self
            .columns
            .partition_point(|column| column.tick as f64 <= tick);
        if upper == 0 {
            let (next, x) = self
                .columns
                .first()
                .map_or((end, self.width - pad), |col| (col.tick, col.x));
            let fraction = (tick - start as f64) / next.saturating_sub(start).max(1) as f64;
            return self.x + x * fraction.clamp(0.0, 1.0) as f32;
        }
        let previous = &self.columns[upper - 1];
        let (next_tick, next_x) = self
            .columns
            .get(upper)
            .map_or((end, self.width - pad), |next| (next.tick, next.x));
        let span = next_tick.saturating_sub(previous.tick);
        let fraction = if span == 0 {
            0.0
        } else {
            ((tick - previous.tick as f64) / span as f64).clamp(0.0, 1.0)
        };
        self.x + previous.x + (next_x - previous.x) * fraction as f32
    }

    fn tick_at(&self, x: f32, start: Tick, end: Tick, pad: f32) -> Tick {
        let x = x - self.x;
        let upper = self.columns.partition_point(|column| column.x <= x);
        let left = upper.checked_sub(1).map(|index| &self.columns[index]);
        let (first, left_x) = left.map_or((start, 0.0), |col| (col.tick, col.x));
        let (last, right_x) = self
            .columns
            .get(upper)
            .map_or((end, self.width - pad), |col| (col.tick, col.x));
        let fraction = ((x - left_x) / (right_x - left_x).max(1.0)).clamp(0.0, 1.0);
        (first + ((last - first) as f64 * f64::from(fraction)).round() as Tick)
            .min(end.saturating_sub(1))
    }
}

pub(super) struct System {
    pub range: Range<usize>,
    pub top: f32,
    pub height: f32,
    pub width: f32,
    /// Top line of the tablature, or of the notation if that is all there is.
    pub staff: f32,
    /// Top line of the notation above the tablature. The same as `staff` without one.
    pub notes: f32,
    /// Where notes can be written on the staff, from top to bottom.
    pub reach: (f32, f32),
    pub rhythm: f32,
    pub link_y: f32,
    pub ending_space: f32,
}

pub(super) struct LinkGeometry {
    pub index: usize,
    pub lane: usize,
    pub label_width: f32,
    pub prefix_end: Tick,
    /// Glyph bounds in score coordinates, relative vertically to each staff.
    pub endpoints: Option<(Rect, Rect)>,
    /// Note heads of a tie, relative to the notation above the tablature.
    pub heads: Option<(Rect, Rect)>,
    /// The arc of a hammer-on or pull-off hangs under the numbers instead of standing over them.
    pub below: bool,
    /// The arc spans from number to number. Without room above or below, it stays between them.
    pub clear: bool,
    /// Whether the arc carries its letter. A chord has it once, on its top string.
    pub named: bool,
}

pub(super) struct Layout {
    pub options: Options,
    pub metrics: Metrics,
    pub measures: Vec<Measure>,
    pub systems: Vec<System>,
    pub links: Vec<LinkGeometry>,
    pub starts: Vec<Tick>,
    pub size: Vec2,
    pub gutter: f32,
    pub staff_height: f32,
}

impl Layout {
    pub fn new(score: &TabScore, options: Options, width: impl Fn(&str, f32) -> f32) -> Self {
        let metrics = Metrics::new(options);
        let options = Options {
            // Drums and keyboards have no staff here.
            shows: if score.clef.is_some() {
                options.shows
            } else {
                Shows::Tablature
            },
            ..options
        };
        let written = options.shows != Shows::Tablature;
        let only = options.shows == Shows::Notation;
        let staff_height = if only {
            4.0 * metrics.staff_gap
        } else {
            score.strings.len().saturating_sub(1) as f32 * metrics.gap
        };
        let gutter = score
            .strings
            .iter()
            .filter(|_| !only)
            .map(|label| width(label, metrics.text_font))
            .fold(0.0, f32::max)
            + if only { 10.0 } else { 22.0 } * metrics.unit;
        let linked: HashSet<_> = score
            .links
            .iter()
            .filter_map(|link| link.endpoints.map(|(source, _)| source))
            .collect();
        let mut measures: Vec<_> = score
            .measures
            .iter()
            .map(|measure| engrave(measure, staff_height, options, metrics, &width, &linked))
            .collect();
        let mut ranges = Vec::new();
        let mut start = 0;
        while start < measures.len() {
            let mut right = gutter;
            let mut end = start;
            if written {
                // A change of key has its room already.
                let data = &score.measures[start];
                let signs = match data.old_key {
                    None => usize::from(data.key.sharps.unsigned_abs()),
                    Some(_) => 0,
                };
                let room = staff::CLEF_ROOM + staff::key_room(signs);
                measures[start].make_room(room * metrics.staff_gap);
            }
            while let Some(measure) = measures.get_mut(end) {
                if options.mode == Mode::Wrapped
                    && end > start
                    && right + measure.width > options.width
                {
                    break;
                }
                measure.x = right;
                measure.system = ranges.len();
                right += measure.width;
                end += 1;
            }
            ranges.push((start..end, right));
            start = end;
        }
        let links = link_lanes(score, &measures, options, metrics, &width);
        let mut systems = Vec::new();
        let mut top = 0.0;
        let mut widest = options.width;
        for (range, right) in ranges {
            let (start, end) = (range.start, range.end);
            let (mut marks, mut unresolved, mut voices) = (0, 0, 0);
            let (mut above, mut below) = (1.5 * metrics.staff_gap, 2.6 * metrics.staff_gap);
            if options.writing {
                let (low, high) = score.reach;
                above = above.max(((high - 8) as f32 * 0.5 + 0.7) * metrics.staff_gap);
                below = below.max((-low as f32 * 0.5 + 0.7) * metrics.staff_gap);
            }
            for measure in &measures[range] {
                marks = marks.max(measure.marks);
                unresolved = unresolved.max(measure.unresolved);
                voices = voices.max(measure.voices);
                if let Some(staff) = &measure.notation {
                    let marks = if only { measure.marks } else { 0 };
                    above = above.max(staff.above + marks as f32 * metrics.mark_step);
                    below = below.max(staff.below);
                }
            }
            let system_start = score.measures[start].start;
            let system_end = score.measures[end - 1].end;
            let first_link = links.partition_point(|link| link.prefix_end < system_start);
            let lane_count = links[first_link..]
                .iter()
                .take_while(|link| score.links[link.index].start < system_end)
                .filter(|link| {
                    link.endpoints.is_none() && score.links[link.index].end >= system_start
                })
                .map(|link| link.lane + 1)
                .max()
                .unwrap_or(0);
            let ending_space = if score.measures[start..end]
                .iter()
                .any(|measure| !measure.ending_passes.is_empty())
            {
                20.0 * metrics.unit
            } else {
                0.0
            };
            let heading_end = 44.0 * metrics.unit + ending_space;
            let lanes = lane_count as f32 * metrics.mark_step;
            let marks = marks as f32 * metrics.mark_step;
            let (notes, staff, link_y) = match options.shows {
                Shows::Tablature => {
                    let staff = heading_end + lanes + marks + 10.0 * metrics.unit;
                    (staff, staff, heading_end)
                }
                Shows::Both => {
                    // Marks for the hands stand with the tablature.
                    let notes = heading_end + above + 2.0 * metrics.unit;
                    let bottom = notes + 4.0 * metrics.staff_gap + below;
                    let staff = bottom + lanes + marks + 13.0 * metrics.unit;
                    (notes, staff, bottom + 7.0 * metrics.unit)
                }
                Shows::Notation => {
                    let staff = heading_end + lanes + above + 2.0 * metrics.unit;
                    (staff, staff, heading_end)
                }
            };
            let under = if only {
                below
            } else {
                unresolved as f32 * metrics.gap
            };
            let rhythm = staff + staff_height + under + 18.0 * metrics.unit;
            let height = rhythm + voices as f32 * metrics.rhythm_step + 9.0 * metrics.unit;
            widest = widest.max(right);
            // The first row is the one closest to the strings.
            let link_y = link_y + lane_count.saturating_sub(1) as f32 * metrics.mark_step;
            systems.push(System {
                range: start..end,
                top,
                height,
                width: right,
                staff,
                notes,
                reach: (notes - above, notes + 4.0 * metrics.staff_gap + below),
                rhythm,
                link_y,
                ending_space,
            });
            top += height + 15.0 * metrics.unit;
        }
        let starts = score
            .measures
            .iter()
            .map(|measure| measure.start)
            .chain(score.measures.last().map(|measure| measure.end))
            .collect();
        Self {
            options,
            metrics,
            measures,
            systems,
            links,
            starts,
            size: vec2(widest, top),
            gutter,
            staff_height,
        }
    }

    /// Bottom of the lowest line, or of the lowest note where notes stand below the staff.
    pub fn bottom(&self, system: &System) -> f32 {
        if self.options.shows == Shows::Notation {
            system.top + system.rhythm - 26.0 * self.metrics.unit
        } else {
            system.top + system.staff + self.staff_height
        }
    }

    pub fn measure_at(&self, tick: f64) -> usize {
        self.starts
            .partition_point(|start| *start as f64 <= tick)
            .saturating_sub(1)
            .min(self.measures.len().saturating_sub(1))
    }

    pub fn point_at(&self, tick: f64) -> Option<(usize, Pos2)> {
        let index = self.measure_at(tick);
        let measure = self.measures.get(index)?;
        let system = &self.systems[measure.system];
        Some((
            measure.system,
            pos2(self.playhead_x(index, tick), system.top + system.staff),
        ))
    }

    fn playhead_x(&self, index: usize, tick: f64) -> f32 {
        self.measures[index].x_at(
            tick,
            self.starts[index],
            self.starts[index + 1],
            self.playhead_pad(index),
        )
    }

    fn playhead_pad(&self, index: usize) -> f32 {
        let measure = &self.measures[index];
        let pad = 6.0 * self.metrics.unit;
        // End at the next bar's actual start point while both bars share a staff.
        // A new wrapped system has a different staff and retains its right margin.
        self.measures
            .get(index + 1)
            .filter(|next| next.system == measure.system)
            .map_or(pad, |next| {
                let next_start = self.starts[index + 1];
                measure.x + measure.width
                    - next.x_at(next_start as f64, next_start, self.starts[index + 2], pad)
            })
    }

    pub fn scrub_tick(&self, mut index: usize, x: f32) -> Tick {
        if index > 0
            && self.measures[index - 1].system == self.measures[index].system
            && x < self.playhead_x(index, self.starts[index] as f64)
        {
            index -= 1;
        }
        self.measures[index].tick_at(
            x,
            self.starts[index],
            self.starts[index + 1],
            self.playhead_pad(index),
        )
    }

    pub fn seek_tick(&self, index: usize, x: f32) -> Tick {
        self.measures[index].tick_at(
            x,
            self.starts[index],
            self.starts[index + 1],
            6.0 * self.metrics.unit,
        )
    }

    pub fn anchor_hit(&self, index: usize, p: Pos2, anchors: &[(usize, Tick)]) -> Option<Tick> {
        let geom = &self.measures[index];
        let system = &self.systems[geom.system];
        let unit = self.metrics.unit;
        let y = system.top + system.staff - 6.5 * unit;
        if (p.y - y).abs() > 5.0 * unit {
            return None;
        }
        let first = anchors.partition_point(|&(measure, _)| measure < index);
        anchors[first..]
            .iter()
            .take_while(|&&(measure, _)| measure == index)
            .map(|&(_, tick)| {
                let x = geom.x_at(
                    tick as f64,
                    self.starts[index],
                    self.starts[index + 1],
                    6.0 * unit,
                );
                ((x - p.x).abs(), tick)
            })
            .filter(|&(distance, _)| distance <= 6.0 * unit)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, tick)| tick)
    }

    pub fn visible_systems(&self, bounds: Rect) -> Range<usize> {
        self.systems
            .partition_point(|s| s.top + s.height < bounds.top())
            ..self.systems.partition_point(|s| s.top <= bounds.bottom())
    }

    pub fn visible_measures(&self, system: &System, bounds: Rect) -> Range<usize> {
        let measures = &self.measures[system.range.clone()];
        system.range.start
            + measures.partition_point(|measure| measure.x + measure.width < bounds.left())
            ..system.range.start + measures.partition_point(|measure| measure.x <= bounds.right())
    }

    pub fn overlapping_links(&self, score: &TabScore, start: Tick, end: Tick) -> Range<usize> {
        self.links.partition_point(|link| link.prefix_end < start)
            ..self
                .links
                .partition_point(|link| score.links[link.index].start <= end)
    }

    pub fn anchor_tick(&self, offset: Vec2) -> Tick {
        let index = self
            .systems
            .partition_point(|system| system.top <= offset.y + 1.0)
            .saturating_sub(1);
        let Some(system) = self.systems.get(index) else {
            return 0;
        };
        let remaining = &self.measures[system.range.clone()];
        let measure = remaining
            .partition_point(|m| m.x <= offset.x + self.gutter)
            .saturating_sub(1);
        self.starts[system.range.start + measure]
    }
}

fn engrave(
    measure: &MeasureData,
    staff_height: f32,
    options: Options,
    m: Metrics,
    width: &impl Fn(&str, f32) -> f32,
    linked: &HashSet<Uuid>,
) -> Measure {
    let written = options.shows != Shows::Tablature;
    let only = options.shows == Shows::Notation;
    let mut columns = Vec::with_capacity(measure.columns.len());
    let mut previous_x = 0.0;
    let mut previous_end = 14.0 * m.unit;
    let mut previous_offset = 0;
    let mut max_marks = 0;
    let mut max_unresolved = 0;
    for column in &measure.columns {
        let (mut glyphs, mut marks, mut rhythm) = (Vec::new(), Vec::new(), Vec::new());
        let mut glyph_marks = Vec::new();
        let mut half = 9.0 * m.unit;
        // An arrow over the strings needs the first row for its amount.
        let bends = options.techniques == Techniques::Full
            && column
                .events
                .iter()
                .flat_map(|event| &event.notes)
                .any(|note| note.marks.iter().any(|mark| mark.symbol.is_bend()));
        let mut mark_row = usize::from(bends);
        let mut amounts: Vec<(String, f32)> = Vec::new();
        let mut unresolved = 0;
        let mut has_link = false;
        for (event_index, event) in column.events.iter().enumerate() {
            let mut notation = event.tuplet.map_or_else(
                || Rhythm::from_ticks(event.duration),
                |(_, value)| Rhythm::from_value(value),
            );
            let midi_estimate = measure.readable_midi && !notation.exact;
            let mut displayed_ticks = event.tuplet.map_or(event.duration, |(_, value)| {
                value.units().unwrap_or(0) * 1920 / 2048
            });
            if midi_estimate && let Some(nearby) = super::score::nearby_midi_value(event.duration) {
                displayed_ticks = nearby;
                notation = Rhythm::from_ticks(nearby);
            }
            if written && !notation.exact {
                // The staff has no sign for other lengths, so it shows the nearest one.
                displayed_ticks = super::score::closest_value(event.duration);
                notation = Rhythm::from_ticks(displayed_ticks);
            }
            if (options.rhythm || written || event.notes.is_empty()) && !event.grace_only() {
                let lane = measure
                    .voices
                    .binary_search(&event.voice)
                    .unwrap_or_default();
                rhythm.push(RhythmGeometry {
                    lane,
                    event: event_index,
                    notation,
                    displayed_ticks,
                    midi_estimate,
                    beam_flags: 0,
                    hook: 0.0,
                });
                let label_width = if midi_estimate {
                    width("≈", m.text_font) + f32::from(notation.dots) * 4.0 * m.unit
                } else if notation.exact {
                    notation.dots as f32 * 4.0 * m.unit
                } else {
                    width(&format!("{}t", event.duration), m.text_font)
                };
                half = half.max(label_width + 9.0 * m.unit);
            }
            for (note_index, note) in event.notes.iter().enumerate() {
                has_link |= !note.grace && linked.contains(&note.id);
                let stylized = options.techniques == Techniques::Full;
                let text = if stylized {
                    &note.label
                } else {
                    note.normal_fret.as_ref().unwrap_or(&note.label)
                };
                let grace = note.grace;
                let font = if grace {
                    m.fret_font * GRACE_SCALE
                } else {
                    m.fret_font
                };
                let w = if note.continued {
                    width("00", font) + 7.0 * m.unit
                } else if stylized && note.harmonic {
                    width(text, font) + 13.0 * m.unit
                } else {
                    // One and two digits share a width, so every fret number looks the same.
                    width(text, font).max(width("00", font)) + 7.0 * m.unit
                };
                let y = note.row.map_or_else(
                    || {
                        unresolved += usize::from(!only);
                        staff_height + unresolved as f32 * m.gap
                    },
                    |row| row as f32 * m.gap,
                );
                let on_staff = only && note.step.is_some();
                let rect = if let Some(step) = note.step.filter(|_| only) {
                    let scale = if grace { GRACE_SCALE } else { 1.0 };
                    Rect::from_center_size(
                        pos2(0.0, staff::step_y(step, m.staff_gap)),
                        vec2(1.5, 1.0) * m.staff_gap * scale,
                    )
                } else {
                    Rect::from_center_size(
                        pos2(0.0, y),
                        vec2(w, m.gap * if grace { 0.65 } else { 0.9 }),
                    )
                };
                if !grace {
                    half = half.max(rect.width() * 0.5);
                }
                glyphs.push(Glyph {
                    rect,
                    event: event_index,
                    note: note_index,
                    grace,
                    on_staff,
                });
                let marks_start = marks.len();
                if options.techniques != Techniques::Hidden {
                    let mut left = rect.left() - 2.0 * m.unit;
                    let mut right = rect.right() + 2.0 * m.unit;
                    let marks_in_order = note.marks.iter().enumerate();
                    // Keep the bend arrow next to its fret when the same note
                    // also carries vibrato or an outgoing slide.
                    for (mark_index, mark) in marks_in_order
                        .clone()
                        .filter(|(_, mark)| mark.symbol.is_bend())
                        .chain(marks_in_order.filter(|(_, mark)| !mark.symbol.is_bend()))
                    {
                        if (!options.source_effects && mark.symbol == Symbol::Imported)
                            || (stylized
                                && note.row.is_some()
                                && matches!(mark.symbol, Symbol::Ghost | Symbol::Dead))
                            || (!stylized && mark.symbol == Symbol::Trill)
                        {
                            continue;
                        }
                        let anchored = stylized && mark.symbol.anchored();
                        // A chord shows once what all its notes share.
                        let shared = marks.iter_mut().find(|other: &&mut MarkGeometry| {
                            let source = &column.events[other.event].notes[other.note];
                            let first = &source.marks[other.mark];
                            !anchored
                                && !other.anchored
                                && (!grace || other.event == event_index)
                                && source.grace == grace
                                && first.symbol == mark.symbol
                                && first.suffix == mark.suffix
                                && first.detail == mark.detail
                        });
                        if let Some(shared) = shared {
                            shared.notes += 1;
                            continue;
                        }
                        let on_stem = stylized
                            && mark.symbol == Symbol::TremoloPick
                            && options.rhythm
                            && !written
                            && !grace
                            && rhythm.last().is_some_and(|r: &RhythmGeometry| {
                                r.event == event_index && r.notation.stem
                            });
                        let mut arrow = None;
                        let mark_rect = if anchored {
                            let text = width(&mark.suffix, m.text_font * AMOUNT_SCALE);
                            let w = if mark.symbol.is_bend() {
                                let mut stand = match mark.symbol {
                                    Symbol::PreBend => 4.0,
                                    _ => 15.0,
                                } * m.unit;
                                let named = !amounts.iter().any(|(other, _)| *other == mark.suffix);
                                if named {
                                    // Different amounts stand beside each other.
                                    for (_, end) in &amounts {
                                        stand = stand.max(end - right + text * 0.5 + 2.0 * m.unit);
                                    }
                                    amounts.push((mark.suffix.clone(), right + stand + text * 0.5));
                                }
                                arrow = Some((stand, named));
                                let (peak, end) = mark.peak_and_end();
                                let back = match mark.symbol {
                                    Symbol::Release => 0.0,
                                    _ if end.unsigned_abs() >= peak.unsigned_abs() => 0.0,
                                    _ if end == 0 => 16.0 * m.unit,
                                    _ => 32.0 * m.unit,
                                };
                                stand + (text * 0.5).max(back) + 2.0 * m.unit
                            } else if mark.symbol == Symbol::Trill {
                                text + 3.0 * m.unit
                            } else {
                                18.0 * m.unit
                            };
                            let x =
                                if matches!(mark.symbol, Symbol::SlideInUp | Symbol::SlideInDown) {
                                    left -= w;
                                    left
                                } else {
                                    let x = right;
                                    right += w;
                                    x
                                };
                            let center = rect.center().y;
                            let (top, bottom) = if arrow.is_none() {
                                (center - 10.0 * m.unit, center + 8.0 * m.unit)
                            } else if on_staff || note.row.is_none() {
                                (center - 28.0 * m.unit, center + 4.0 * m.unit)
                            } else {
                                (-23.0 * m.unit, center + 4.0 * m.unit)
                            };
                            Rect::from_min_max(pos2(x, top), pos2(x + w, bottom))
                        } else if on_stem {
                            Rect::from_center_size(
                                pos2(0.0, 5.0 * m.unit),
                                vec2(14.0, 14.0) * m.unit,
                            )
                        } else {
                            let w = mark_width(mark, options, m, width);
                            let y = -(mark_row as f32 + 1.0) * m.mark_step;
                            mark_row += 1;
                            Rect::from_center_size(pos2(0.0, y), vec2(w, m.mark_step))
                        };
                        if !grace {
                            half = half
                                .max(mark_rect.left().abs())
                                .max(mark_rect.right().abs());
                        }
                        marks.push(MarkGeometry {
                            rect: mark_rect,
                            event: event_index,
                            note: note_index,
                            mark: mark_index,
                            anchored,
                            stem: on_stem
                                .then(|| rhythm.last().map_or(0, |r: &RhythmGeometry| r.lane)),
                            notes: 1,
                            arrow,
                        });
                        if stylized && mark.symbol.is_scrape() && !on_staff {
                            // The path of the pick along the string.
                            let w = 22.0 * m.unit;
                            let path = Rect::from_min_size(
                                pos2(right, rect.center().y - 10.0 * m.unit),
                                vec2(w, 18.0 * m.unit),
                            );
                            right += w;
                            if !grace {
                                half = half.max(right);
                            }
                            marks.push(MarkGeometry {
                                rect: path,
                                event: event_index,
                                note: note_index,
                                mark: mark_index,
                                anchored: true,
                                stem: None,
                                notes: 1,
                                arrow: None,
                            });
                        }
                    }
                }
                glyph_marks.push(marks_start..marks.len());
            }
        }
        let mut left_half = half;
        let mut signs = 0.0;
        if written {
            let (left, right) = staff::room(column, m.staff_gap);
            left_half = left_half.max(left);
            half = half.max(right);
            signs = left;
        }
        let mut slots = BTreeMap::<Tick, Vec<usize>>::new();
        for (index, glyph) in glyphs.iter().enumerate().filter(|(_, glyph)| glyph.grace) {
            let note = &column.events[glyph.event].notes[glyph.note];
            slots.entry(note.onset).or_default().push(index);
        }
        if !slots.is_empty() {
            let mut right = glyphs
                .iter()
                .filter(|g| !g.grace)
                .map(|g| g.rect.left())
                .fold((-4.0 * m.unit).min(-signs), f32::min);
            for mark in &marks {
                if !column.events[mark.event].notes[mark.note].grace && mark.anchored {
                    right = right.min(mark.rect.left());
                }
            }
            for indices in slots.values().rev() {
                let mut left_extent = 0.0_f32;
                let mut right_extent = 0.0_f32;
                let mut gap = 3.0_f32;
                for &i in indices {
                    let glyph = &glyphs[i];
                    left_extent = left_extent.max(-glyph.rect.left());
                    right_extent = right_extent.max(glyph.rect.right());
                    let note = &column.events[glyph.event].notes[glyph.note];
                    if written && note.sign.is_some() {
                        left_extent = left_extent.max(2.0 * GRACE_SCALE * m.staff_gap);
                    }
                    if linked.contains(&note.id) && options.techniques != Techniques::Hidden {
                        gap = 9.0;
                    }
                    for mark in &marks[glyph_marks[i].clone()] {
                        left_extent = left_extent.max(-mark.rect.left());
                        right_extent = right_extent.max(mark.rect.right());
                    }
                }
                let dx = right - right_extent - gap * m.unit;
                for &i in indices {
                    let glyph = &mut glyphs[i];
                    glyph.rect = glyph.rect.translate(vec2(dx, 0.0));
                    for mark in &mut marks[glyph_marks[i].clone()] {
                        mark.rect = mark.rect.translate(vec2(dx, 0.0));
                    }
                }
                right = dx - left_extent;
            }
            left_half = left_half.max(-right);
        }
        if let Some(tempo) = column
            .tempo
            .filter(|_| !options.changes_only || column.tempo_changed)
        {
            half = half.max(width(&tempo_text(tempo), m.text_font) * 0.5 + 3.0 * m.unit);
        }
        let rhythmic = ((column.offset - previous_offset) as f32 / 480.0).sqrt() * 34.0 * m.unit;
        let x = (previous_end + left_half.max(half) + 5.0 * m.unit).max(previous_x + rhythmic);
        previous_end = x + half + if has_link { 8.0 * m.unit } else { 0.0 };
        previous_x = x;
        previous_offset = column.offset;
        max_marks = max_marks.max(mark_row);
        max_unresolved = max_unresolved.max(unresolved);
        columns.push(Column {
            x,
            tick: measure.start + Tick::from(column.offset),
            glyphs,
            marks,
            rhythm,
        });
    }
    let last_gap = (measure
        .end
        .saturating_sub(measure.start + Tick::from(previous_offset)) as f32
        / 480.0)
        .sqrt()
        * 34.0
        * m.unit;
    let measure_width = (previous_end + 13.0 * m.unit)
        .max(previous_x + last_gap + 6.0 * m.unit)
        .max(width(&measure.heading, m.text_font) + 20.0 * m.unit)
        .max(90.0 * m.unit);
    let beams = if options.rhythm || written {
        beams(measure, &mut columns, m.unit)
    } else {
        Vec::new()
    };
    let tuplets = if options.rhythm || written {
        let column_x = |offset| {
            columns
                .binary_search_by_key(&(measure.start + Tick::from(offset)), |column| column.tick)
                .ok()
                .map(|index| columns[index].x)
        };
        measure
            .tuplets
            .iter()
            .filter_map(|group| {
                Some(TupletGeometry {
                    left: column_x(group.members.first()?.offset)? - 3.0 * m.unit,
                    right: column_x(group.members.last()?.offset)? + 3.0 * m.unit,
                    lane: measure.voices.binary_search(&group.voice).ok()?,
                    ratio: group.ratio,
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let notation =
        written.then(|| Staff::new(measure, &mut columns, &beams, &tuplets, m.staff_gap));
    if let Some(staff) = notation.as_ref().filter(|_| only) {
        // Marks stand above the highest note instead of the top string.
        for mark in columns.iter_mut().flat_map(|column| &mut column.marks) {
            if !mark.anchored {
                mark.rect = mark.rect.translate(vec2(0.0, -staff.above));
            }
        }
    }
    let mut result = Measure {
        x: 0.0,
        width: measure_width,
        system: 0,
        columns,
        beams,
        tuplets,
        notation,
        lead: 0.0,
        tab_meter: None,
        marks: max_marks,
        unresolved: max_unresolved,
        voices: if written {
            0
        } else if options.rhythm
            || measure
                .columns
                .iter()
                .flat_map(|c| &c.events)
                .any(|e| e.notes.is_empty())
        {
            measure.voices.len()
        } else {
            0
        },
    };
    if written && let Some(old) = measure.old_key {
        // One sign for each sharp or flat, or for each one that is taken back.
        let signs = match measure.key.sharps {
            0 => old.sharps,
            sharps => sharps,
        };
        let room = staff::key_room(usize::from(signs.unsigned_abs()));
        result.make_room(room * m.staff_gap);
    }
    if written && measure.meter_changed {
        result.make_room(staff::METER_ROOM * m.staff_gap);
    } else if measure.meter_changed && staff_height >= 2.0 * m.gap {
        // With fewer than three strings it stays in the heading.
        let gap = (staff_height / 4.0).min(0.8 * m.gap);
        result.make_room(staff::METER_ROOM * gap);
        result.tab_meter = Some(gap);
    }
    result
}

fn beams(data: &MeasureData, columns: &mut [Column], unit: f32) -> Vec<Beam> {
    let mut result = Vec::new();
    let mut previous = HashMap::new();
    for index in 0..columns.len() {
        let (before, current) = columns.split_at_mut(index);
        let col = &mut current[0];
        for (rhythm_index, rhythm) in col.rhythm.iter_mut().enumerate() {
            let event = &data.columns[index].events[rhythm.event];
            let entry = previous.insert(rhythm.lane, (index, rhythm_index));
            if event.notes.is_empty() || rhythm.notation.flags == 0 {
                continue;
            }
            let Some((prior_index, prior_rhythm)) = entry else {
                continue;
            };
            let prior: &mut Column = &mut before[prior_index];
            let prior_geom = &mut prior.rhythm[prior_rhythm];
            let prior_event = &data.columns[prior_index].events[prior_geom.event];
            let beat = Tick::from(data.beam_ticks);
            if !prior_event.notes.is_empty()
                && prior.tick + Tick::from(prior_event.duration) == col.tick
                && match (prior_event.tuplet, event.tuplet) {
                    (Some((a, _)), Some((b, _))) => a == b,
                    (None, None) => {
                        (prior.tick - data.start) / beat == (col.tick - data.start) / beat
                    }
                    _ => false,
                }
            {
                let flags = rhythm.notation.flags.min(prior_geom.notation.flags);
                for level in 0..flags {
                    result.push(Beam {
                        left: prior.x,
                        right: col.x,
                        lane: rhythm.lane,
                        level,
                    });
                }
                prior_geom.beam_flags = prior_geom.beam_flags.max(flags);
                rhythm.beam_flags = rhythm.beam_flags.max(flags);
                let hook = ((col.x - prior.x) * 0.38).min(7.0 * unit);
                if prior_geom.hook == 0.0 {
                    prior_geom.hook = hook;
                }
                rhythm.hook = -hook;
            }
        }
    }
    result
}

pub(super) fn tempo_text(milli_bpm: u32) -> String {
    format!("q = {}", f64::from(milli_bpm) / 1000.0)
}

pub(super) fn mark_width(
    mark: &Mark,
    options: Options,
    m: Metrics,
    width: &impl Fn(&str, f32) -> f32,
) -> f32 {
    if options.techniques == Techniques::Simplified {
        return 18.0 * m.unit;
    }
    (width(&mark.text(), m.text_font) + 8.0 * m.unit).max(26.0 * m.unit)
}

fn link_lanes(
    score: &TabScore,
    measures: &[Measure],
    options: Options,
    m: Metrics,
    width: &impl Fn(&str, f32) -> f32,
) -> Vec<LinkGeometry> {
    let mut positions = HashMap::new();
    let mut heads = HashMap::new();
    // Strings with a fret number, for each beat.
    let mut numbers = HashSet::new();
    for (index, (measure, source)) in measures.iter().zip(&score.measures).enumerate() {
        for head in measure
            .notation
            .iter()
            .filter(|_| options.shows == Shows::Both)
            .flat_map(|staff| &staff.heads)
        {
            let glyph = &measure.columns[head.column].glyphs[head.glyph];
            let note = &source.columns[head.column].events[glyph.event].notes[glyph.note];
            let size = vec2(1.3, 1.0) * m.staff_gap * head.scale;
            heads.insert(note.id, Rect::from_center_size(head.center, size));
        }
        for (beat, (column, data)) in measure.columns.iter().zip(&source.columns).enumerate() {
            for glyph in &column.glyphs {
                let note = &data.events[glyph.event].notes[glyph.note];
                let mut rect = glyph.rect.translate(vec2(column.x, 0.0));
                if note.continued && !glyph.on_staff {
                    // Without a number to avoid, arcs meet at the beat.
                    rect = Rect::from_center_size(rect.center(), vec2(0.0, rect.height()));
                } else if let Some(row) = note.row {
                    numbers.insert((index, beat, row));
                }
                positions.insert(
                    note.id,
                    (
                        (rect, (index, beat, note.row)),
                        note.marks.iter().any(|mark| mark.symbol.is_bend()),
                    ),
                );
            }
        }
    }
    // Where a beat stands, if it exists.
    let beat_x = |tick: Tick| {
        let index = score.measures.partition_point(|m| m.start <= tick);
        let measure = &measures[index.checked_sub(1)?];
        let column = measure.columns.iter().find(|column| column.tick == tick)?;
        Some((measure.system, measure.x + column.x))
    };
    let mut active = BinaryHeap::new();
    let mut available = BinaryHeap::new();
    let mut lanes = 0;
    let mut prefix_end: Tick = 0;
    let mut links = Vec::new();
    for (index, link) in score.links.iter().enumerate() {
        if !options.source_effects && link.mark.symbol == Symbol::Imported {
            continue;
        }
        if options.techniques == Techniques::Hidden && link.mark.symbol != Symbol::Tie {
            continue;
        }
        let position_pair = link
            .endpoints
            .and_then(|(a, b)| Some((*positions.get(&a)?, *positions.get(&b)?)));
        let endpoints = position_pair.map(|(((a, _), _), ((b, _), _))| (a, b));
        let legato = matches!(link.mark.symbol, Symbol::Hammer | Symbol::Pull);
        let (mut below, mut clear) = (false, false);
        if link.mark.symbol == Symbol::Tie {
            // The arcs of a chord open like a pair of brackets: over its upper strings and
            // under its lower ones.
            let row = position_pair.and_then(|(((_, (_, _, row)), _), _)| row);
            below = options.shows == Shows::Notation
                || row.is_none_or(|row| 2 * row >= score.strings.len());
        }
        if let Some((((_, from), bend), ((_, to), _))) = position_pair.filter(|_| legato) {
            let taken = |(measure, beat, row): (usize, usize, Option<usize>), above: bool| {
                row.is_none_or(|row| {
                    let next = if above {
                        row.checked_sub(1)
                    } else {
                        Some(row + 1)
                    };
                    next.is_some_and(|row| numbers.contains(&(measure, beat, row)))
                })
            };
            let over = !bend && !taken(from, true) && !taken(to, true);
            let under = !taken(from, false) && !taken(to, false);
            clear = options.shows != Shows::Notation && (over || under);
            below = bend || (clear && !over);
        }
        while let Some(&Reverse((end, lane))) = active.peek() {
            if end >= link.start {
                break;
            }
            active.pop();
            available.push(Reverse(lane));
        }
        let lane = if endpoints.is_some() {
            0
        } else {
            available.pop().map_or_else(
                || {
                    lanes += 1;
                    lanes - 1
                },
                |Reverse(lane)| lane,
            )
        };
        if endpoints.is_none() {
            // What follows directly can stand in the same row, unless a label needs more room.
            let label = match link.mark.symbol {
                Symbol::Whammy | Symbol::Dive | Symbol::Vibrato | Symbol::WideVibrato => 0.0,
                _ => mark_width(&link.mark, options, m, width),
            };
            let fits = link.span
                && match (beat_x(link.start), beat_x(link.end)) {
                    (Some((a, from)), Some((b, to))) => a != b || to - from >= label,
                    _ => true,
                };
            active.push(Reverse((link.end - Tick::from(fits), lane)));
        }
        prefix_end = prefix_end.max(link.end);
        links.push(LinkGeometry {
            index,
            lane,
            prefix_end,
            label_width: mark_width(&link.mark, options, m, width),
            endpoints,
            heads: link
                .endpoints
                .filter(|_| link.mark.symbol == Symbol::Tie)
                .and_then(|(a, b)| Some((*heads.get(&a)?, *heads.get(&b)?))),
            below,
            clear,
            named: true,
        });
    }
    let source = |link: &LinkGeometry| &score.links[link.index];
    for chord in links.chunk_by_mut(|a, b| source(a).start == source(b).start) {
        for symbol in [Symbol::Hammer, Symbol::Pull] {
            let mut arcs: Vec<_> = chord
                .iter_mut()
                .filter(|link| source(link).mark.symbol == symbol && link.endpoints.is_some())
                .collect();
            let height = |link: &LinkGeometry| link.endpoints.map_or(0.0, |(from, _)| from.top());
            arcs.sort_by(|a, b| height(a).total_cmp(&height(b)));
            for link in arcs.into_iter().skip(1) {
                link.named = false;
            }
        }
    }
    links
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hit {
    Note {
        id: Uuid,
        tick: Tick,
        measure: usize,
        column: usize,
        glyph: usize,
    },
    Mark {
        measure: usize,
        column: usize,
        mark: usize,
    },
    Measure(usize),
}

impl Layout {
    /// How far below the top string the stem of a mark starts.
    pub fn stem_shift(&self, system: &System, mark: &MarkGeometry) -> f32 {
        mark.stem.map_or(0.0, |lane| {
            system.rhythm - system.staff + lane as f32 * self.metrics.rhythm_step
        })
    }

    pub fn hit(&self, score: &TabScore, p: Pos2) -> Option<Hit> {
        let system = self.systems.get(
            self.systems
                .partition_point(|s| s.top <= p.y)
                .checked_sub(1)?,
        )?;
        if p.y > system.top + system.height || p.x < self.gutter || p.x > system.width {
            return None;
        }
        let measures = &self.measures[system.range.clone()];
        let index = system.range.start + measures.partition_point(|m| m.x <= p.x).checked_sub(1)?;
        let measure = &self.measures[index];
        let x = p.x - measure.x;
        let after = measure.columns.partition_point(|column| column.x <= x);
        for column in after.saturating_sub(1)..(after + 1).min(measure.columns.len()) {
            let col = &measure.columns[column];
            let local = pos2(x - col.x, p.y - system.top - system.staff);
            if let Some((glyph, g)) = col
                .glyphs
                .iter()
                .enumerate()
                .find(|(_, g)| g.rect.contains(local))
            {
                let data = &score.measures[index].columns[column].events[g.event].notes[g.note];
                return Some(Hit::Note {
                    id: data.source,
                    tick: data.onset,
                    measure: index,
                    column,
                    glyph,
                });
            }
            let on_staff = pos2(x, p.y - system.top - system.notes);
            let gap = self.metrics.staff_gap;
            if let Some(head) = measure.notation.iter().flat_map(|s| &s.heads).find(|head| {
                let size = vec2(1.5, 1.1) * gap * head.scale;
                head.column == column
                    && Rect::from_center_size(head.center, size).contains(on_staff)
            }) {
                let g = &col.glyphs[head.glyph];
                let data = &score.measures[index].columns[column].events[g.event].notes[g.note];
                return Some(Hit::Note {
                    id: data.source,
                    tick: data.onset,
                    measure: index,
                    column,
                    glyph: head.glyph,
                });
            }
            if let Some(mark) = col.marks.iter().position(|g| {
                let shift = vec2(0.0, self.stem_shift(system, g));
                g.contains(local - shift, self.metrics.unit)
            }) {
                return Some(Hit::Mark {
                    measure: index,
                    column,
                    mark,
                });
            }
        }
        Some(Hit::Measure(index))
    }
}
