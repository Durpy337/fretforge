//! Standard notation: where heads, stems, beams and signs go in a measure, and their painting.
use std::collections::{BTreeMap, HashMap};

use eframe::egui::{
    Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2,
    epaint::CubicBezierShape, pos2, vec2,
};
use fretforge::notation::{Clef, Key};

use super::{
    layout::{Beam, Column, GRACE_SCALE, TupletGeometry},
    score::{ColumnData, HeadShape, MeasureData, NoteData},
};
use crate::ui::design::Type;

/// Half the width of a note head, in staff spaces.
const HEAD: f32 = 0.64;
const STEM: f32 = 3.4;
/// Room between two columns of accidentals.
const SIGN: f32 = 1.05;
/// Distance between beams.
const BEAM: f32 = 0.75;
/// Room for the clef, and for a time signature.
pub(super) const CLEF_ROOM: f32 = 3.5;
pub(super) const METER_ROOM: f32 = 2.4;
/// Distance between the signs of a key signature.
const KEY_SIGN: f32 = 0.95;

/// The signs that open a system or mark a change: each line or space with its accidental.
/// Naturals only appear where C major or A minor takes over from another key.
pub(super) fn key_signs(clef: Clef, key: Key, old: Option<Key>) -> Vec<(i32, i8)> {
    match old {
        Some(old) if key.sharps == 0 => clef.signature(old).map(|(step, _)| (step, 0)).collect(),
        _ => clef.signature(key).collect(),
    }
}

/// Room for a key signature, in staff spaces.
pub(super) fn key_room(signs: usize) -> f32 {
    if signs == 0 {
        0.0
    } else {
        signs as f32 * KEY_SIGN + 0.8
    }
}

pub(super) fn paint_key(
    painter: &Painter,
    at: Pos2,
    signs: &[(i32, i8)],
    gap: f32,
    color: Color32,
) {
    for (index, (step, sign)) in signs.iter().enumerate() {
        let x = (0.75 + index as f32 * KEY_SIGN) * gap;
        paint_sign(painter, at + vec2(x, step_y(*step, gap)), *sign, gap, color);
    }
}

pub(super) struct Head {
    pub column: usize,
    pub glyph: usize,
    pub center: Pos2,
    pub scale: f32,
    pub step: i32,
    hollow: bool,
    shape: HeadShape,
    ghost: bool,
    /// An accidental and its middle.
    sign: Option<(i8, f32)>,
}

struct Stem {
    x: f32,
    from: f32,
    to: f32,
    /// Flags of a note without a beam.
    flags: u8,
    up: bool,
    scale: f32,
}

pub(super) struct Rest {
    pub center: Pos2,
    pub ticks: u32,
    pub flags: u8,
}

struct Bracket {
    left: f32,
    right: f32,
    y: f32,
    up: bool,
    label: String,
}

/// One measure on the staff. Points are relative to the measure and the top line.
#[derive(Default)]
pub(super) struct Staff {
    pub heads: Vec<Head>,
    stems: Vec<Stem>,
    beams: Vec<[Pos2; 2]>,
    rests: Vec<Rest>,
    dots: Vec<Pos2>,
    brackets: Vec<Bracket>,
    /// Space that is needed above the top line and below the bottom one.
    pub above: f32,
    pub below: f32,
}

/// Height of a step below the top line.
pub(super) fn step_y(step: i32, gap: f32) -> f32 {
    (4.0 - step as f32 * 0.5) * gap
}

/// The line or space closest to a height below the top line.
pub(super) fn step_at(y: f32, gap: f32) -> i32 {
    ((4.0 - y / gap) * 2.0).round() as i32
}

/// A note that is about to be written, with the extra lines it needs.
pub(super) fn paint_ghost(painter: &Painter, center: Pos2, step: i32, gap: f32, color: Color32) {
    let half = (HEAD + 0.35) * gap;
    let top = center.y - step_y(step, gap);
    for step in (step..=-2).chain(10..=step).filter(|step| step % 2 == 0) {
        let y = top + step_y(step, gap);
        painter.hline(
            center.x - half..=center.x + half,
            y,
            Stroke::new(1.0_f32, color),
        );
    }
    let oval = oval(center, vec2(0.66, 0.46) * gap);
    painter.add(Shape::convex_polygon(oval, color, Stroke::NONE));
}

/// The outline of a slanted note head.
fn oval(center: Pos2, size: Vec2) -> Vec<Pos2> {
    let (sin, cos) = (-0.35_f32).sin_cos();
    (0..20)
        .map(|index| {
            let (b, a) = (index as f32 / 20.0 * std::f32::consts::TAU).sin_cos();
            let (a, b) = (a * size.x, b * size.y);
            center + vec2(a * cos - b * sin, a * sin + b * cos)
        })
        .collect()
}

fn main_notes(column: &ColumnData) -> impl Iterator<Item = &NoteData> {
    column
        .events
        .iter()
        .flat_map(|event| &event.notes)
        .filter(|note| !note.grace)
}

/// Places accidentals from the top so that none touch. Returns the place left of the heads.
fn sign_places(column: &ColumnData) -> BTreeMap<i32, usize> {
    let mut steps: Vec<_> = main_notes(column)
        .filter(|note| note.sign.is_some())
        .filter_map(|note| note.step)
        .collect();
    steps.sort_unstable_by_key(|step| std::cmp::Reverse(*step));
    steps.dedup();
    let mut last: Vec<i32> = Vec::new();
    steps
        .into_iter()
        .map(|step| {
            let place = last
                .iter()
                .position(|above| above - step >= 6)
                .unwrap_or(last.len());
            if place == last.len() {
                last.push(step);
            } else {
                last[place] = step;
            }
            (step, place)
        })
        .collect()
}

fn has_seconds(column: &ColumnData) -> bool {
    let mut steps: Vec<_> = main_notes(column).filter_map(|note| note.step).collect();
    steps.sort_unstable();
    steps.windows(2).any(|pair| pair[1] - pair[0] <= 1)
}

/// Room a column needs left and right of its middle.
pub(super) fn room(column: &ColumnData, gap: f32) -> (f32, f32) {
    let seconds = if has_seconds(column) { 2.0 * HEAD } else { 0.0 };
    let signs = sign_places(column)
        .values()
        .max()
        .map_or(0, |last| last + 1);
    let signs = if signs > 0 {
        0.25 + signs as f32 * SIGN
    } else {
        0.0
    };
    ((HEAD + seconds + signs) * gap, (HEAD + seconds + 1.0) * gap)
}

struct Chord {
    column: usize,
    lane: usize,
    x: f32,
    low: i32,
    high: i32,
    ticks: u32,
    flags: u8,
    dots: u8,
    heads: Vec<usize>,
    up: bool,
    grouped: bool,
}

impl Staff {
    pub fn new(
        data: &MeasureData,
        columns: &mut [Column],
        beams: &[Beam],
        tuplets: &[TupletGeometry],
        gap: f32,
    ) -> Self {
        let mut staff = Self::default();
        let mut chords: Vec<Chord> = Vec::new();
        let mut noted: Vec<usize> = Vec::new();
        for (index, (column, source)) in columns.iter().zip(&data.columns).enumerate() {
            for (at, glyph) in column.glyphs.iter().enumerate() {
                let event = &source.events[glyph.event];
                let note = &event.notes[glyph.note];
                let Some(step) = note.step else {
                    continue;
                };
                let offset = if note.grace {
                    glyph.rect.center().x
                } else {
                    0.0
                };
                let scale = if note.grace { GRACE_SCALE } else { 1.0 };
                let center = pos2(column.x + offset, step_y(step, gap));
                staff.heads.push(Head {
                    column: index,
                    glyph: at,
                    center,
                    scale,
                    step,
                    hollow: false,
                    shape: note.shape,
                    ghost: note.ghost,
                    sign: note
                        .sign
                        .map(|sign| (sign, center.x - (HEAD + 0.75) * gap * scale)),
                });
                let head = staff.heads.len() - 1;
                if note.grace {
                    staff.stems.push(Stem {
                        x: center.x + (HEAD - 0.06) * gap * scale,
                        from: center.y,
                        to: center.y - 2.3 * gap,
                        flags: 1,
                        up: true,
                        scale,
                    });
                    continue;
                }
                let lane = data.voices.binary_search(&event.voice).unwrap_or_default();
                if !noted.contains(&lane) {
                    noted.push(lane);
                }
                let rhythm = column.rhythm.iter().find(|r| r.event == glyph.event);
                let (ticks, flags, dots) = rhythm.map_or((480, 0, 0), |rhythm| {
                    let n = rhythm.notation;
                    (rhythm.displayed_ticks, n.flags, n.dots)
                });
                match chords
                    .iter_mut()
                    .rev()
                    .take_while(|chord| chord.column == index)
                    .find(|chord| chord.lane == lane)
                {
                    Some(chord) => {
                        chord.low = chord.low.min(step);
                        chord.high = chord.high.max(step);
                        // Recorded notes of one chord can differ in length. The shortest counts.
                        if ticks < chord.ticks {
                            (chord.ticks, chord.flags, chord.dots) = (ticks, flags, dots);
                        }
                        chord.heads.push(head);
                    }
                    None => chords.push(Chord {
                        column: index,
                        lane,
                        x: column.x,
                        low: step,
                        high: step,
                        ticks,
                        flags,
                        dots,
                        heads: vec![head],
                        up: false,
                        grouped: false,
                    }),
                }
            }
            for rhythm in &column.rhythm {
                if source.events[rhythm.event].notes.is_empty() {
                    // A rest of a second voice stays clear of the notes it sounds with.
                    let steps = main_notes(source).filter_map(|note| note.step);
                    let y = if data.voices.len() < 2 {
                        2.0
                    } else if rhythm.lane == 0 {
                        let high = steps.max().map_or(0.0, |step| step_y(step, 1.0) - 2.2);
                        high.floor().min(0.0)
                    } else {
                        let low = steps.min().map_or(4.0, |step| step_y(step, 1.0) + 2.2);
                        low.ceil().max(4.0)
                    };
                    let whole =
                        u64::from(source.events[rhythm.event].duration) == data.end - data.start;
                    let center = pos2(column.x, y * gap);
                    staff.rests.push(Rest {
                        center,
                        // One sign stands for a silent measure of any length.
                        ticks: if whole { 1920 } else { rhythm.displayed_ticks },
                        flags: if whole { 0 } else { rhythm.notation.flags },
                    });
                    for dot in 0..if whole { 0 } else { rhythm.notation.dots } {
                        let x = 1.0 + f32::from(dot) * 0.55;
                        staff.dots.push(center + vec2(x, -0.5) * gap);
                    }
                }
            }
        }
        noted.sort_unstable();
        for chord in &mut chords {
            chord.up = if noted.len() > 1 {
                chord.lane == noted[0]
            } else {
                chord.low + chord.high < 8
            };
        }
        staff.beam(&mut chords, beams, gap);
        for index in 0..chords.len() {
            // Two voices that meet stand side by side.
            let chord = &chords[index];
            let meets = chords[..index].iter().any(|other| {
                other.column == chord.column
                    && other.low <= chord.high + 1
                    && chord.low <= other.high + 1
                    && (other.low, other.high) != (chord.low, chord.high)
            });
            staff.finish(chord, meets, gap);
        }
        staff.signs(data, gap);
        for tuplet in tuplets {
            staff.bracket(&chords, tuplet, gap);
        }
        staff.measure(gap);
        for head in &staff.heads {
            // Without tablature the heads are what one points at.
            let column = &mut columns[head.column];
            let glyph = &mut column.glyphs[head.glyph];
            if glyph.on_staff {
                glyph.rect = Rect::from_center_size(
                    pos2(head.center.x - column.x, head.center.y),
                    vec2(2.0 * HEAD + 0.2, 1.0) * gap * head.scale,
                );
            }
        }
        staff
    }

    /// Joins the stems of notes that share beams, with one direction for each group.
    fn beam(&mut self, chords: &mut [Chord], beams: &[Beam], gap: f32) {
        let at: HashMap<(usize, u32), usize> = chords
            .iter()
            .enumerate()
            .map(|(index, chord)| ((chord.lane, chord.x.to_bits()), index))
            .collect();
        let find = |lane: usize, x: f32| at.get(&(lane, x.to_bits())).copied();
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for beam in beams.iter().filter(|beam| beam.level == 0) {
            let (Some(a), Some(b)) = (find(beam.lane, beam.left), find(beam.lane, beam.right))
            else {
                continue;
            };
            match groups.iter_mut().find(|group| group.last() == Some(&a)) {
                Some(group) => group.push(b),
                None => groups.push(vec![a, b]),
            }
        }
        let voices = chords.iter().any(|chord| chord.lane != chords[0].lane);
        for group in groups {
            let low = group.iter().map(|i| chords[*i].low).min().unwrap_or(0);
            let high = group.iter().map(|i| chords[*i].high).max().unwrap_or(0);
            let up = if voices {
                chords[group[0]].up
            } else {
                low + high < 8
            };
            let side = if up { 1.0 } else { -1.0 };
            let x = |chord: &Chord| chord.x + side * (HEAD - 0.06) * gap;
            let near = |chord: &Chord| step_y(if up { chord.high } else { chord.low }, gap);
            let (first, last) = (&chords[group[0]], &chords[group[group.len() - 1]]);
            let (x0, x1) = (x(first), x(last));
            let slope = (near(last) - near(first)).clamp(-gap, gap) / (x1 - x0).max(1.0);
            let levels = group.iter().map(|i| chords[*i].flags).max().unwrap_or(1);
            let length = (STEM - 0.4 + f32::from(levels.saturating_sub(2)) * BEAM) * gap;
            // The beam keeps its distance from every note of the group.
            let ends = group.iter().map(|index| {
                let chord = &chords[*index];
                near(chord) - side * length - slope * (x(chord) - x0)
            });
            let start = if up {
                ends.fold(f32::INFINITY, f32::min)
            } else {
                ends.fold(f32::NEG_INFINITY, f32::max)
            };
            // Stems of notes far from the staff reach its middle line.
            let rise = slope * (x1 - x0);
            let start = if up {
                start.min(2.0 * gap - rise.max(0.0))
            } else {
                start.max(2.0 * gap - rise.min(0.0))
            };
            let line = |x: f32, level: u8| {
                let inner = side * f32::from(level) * BEAM * gap;
                pos2(x, start + slope * (x - x0) + inner)
            };
            for (place, index) in group.iter().enumerate() {
                let chord = &chords[*index];
                let shared = |left: bool| {
                    beams
                        .iter()
                        .filter(|beam| {
                            let x = if left { beam.right } else { beam.left };
                            beam.lane == chord.lane && x.to_bits() == chord.x.to_bits()
                        })
                        .map(|beam| beam.level + 1)
                        .max()
                        .unwrap_or(0)
                };
                let (before, after) = (shared(true), shared(false));
                if let Some(next) = group.get(place + 1) {
                    for level in 0..after {
                        self.beams
                            .push([line(x(chord), level), line(x(&chords[*next]), level)]);
                    }
                }
                for level in before.max(after)..chord.flags {
                    let toward = if place == 0 { 1.0 } else { -1.0 };
                    let from = x(chord);
                    self.beams
                        .push([line(from, level), line(from + toward * gap, level)]);
                }
                let far = step_y(if up { chord.low } else { chord.high }, gap);
                self.stems.push(Stem {
                    x: x(chord),
                    from: far,
                    to: line(x(chord), 0).y,
                    flags: 0,
                    up,
                    scale: 1.0,
                });
            }
            for index in group {
                (chords[index].up, chords[index].grouped) = (up, true);
            }
        }
    }

    /// Stem, dots and head positions of one chord.
    fn finish(&mut self, chord: &Chord, meets: bool, gap: f32) {
        let side = if chord.up { 1.0 } else { -1.0 };
        let aside = if meets { 2.1 * HEAD * gap } else { 0.0 };
        let mut heads = chord.heads.clone();
        heads.sort_by_key(|index| {
            let step = self.heads[*index].step;
            if chord.up { step } else { -step }
        });
        let mut previous: Option<(i32, bool)> = None;
        let mut widest = 0.0_f32;
        for index in heads {
            let head = &mut self.heads[index];
            head.hollow = chord.ticks >= 960;
            // Neighbors a step apart stand on both sides of the stem.
            let crossed =
                previous.is_some_and(|(step, crossed)| !crossed && (head.step - step).abs() <= 1);
            previous = Some((head.step, crossed));
            let shift = aside
                + if crossed {
                    side * (2.0 * HEAD - 0.1) * gap
                } else {
                    0.0
                };
            head.center.x += shift;
            widest = widest.max(shift);
        }
        for index in &chord.heads {
            let head = &self.heads[*index];
            let y = head.center.y - if head.step % 2 == 0 { 0.5 * gap } else { 0.0 };
            for dot in 0..chord.dots {
                let x = HEAD + 0.5 + f32::from(dot) * 0.55;
                self.dots.push(pos2(chord.x + widest + x * gap, y));
            }
        }
        if chord.grouped || chord.ticks >= 1920 {
            return;
        }
        let (near, far) = if chord.up {
            (step_y(chord.high, gap), step_y(chord.low, gap))
        } else {
            (step_y(chord.low, gap), step_y(chord.high, gap))
        };
        let length = (STEM + f32::from(chord.flags.saturating_sub(2)) * BEAM) * gap;
        // Stems of notes far from the staff reach its middle line.
        let tip = near - side * length;
        let to = if chord.up {
            tip.min(2.0 * gap)
        } else {
            tip.max(2.0 * gap)
        };
        self.stems.push(Stem {
            x: chord.x + aside + side * (HEAD - 0.06) * gap,
            from: far,
            to,
            flags: chord.flags,
            up: chord.up,
            scale: 1.0,
        });
    }

    /// Moves accidentals clear of every head of their column.
    fn signs(&mut self, data: &MeasureData, gap: f32) {
        let mut left = HashMap::<usize, f32>::new();
        for head in self.heads.iter().filter(|head| head.scale == 1.0) {
            let edge = left.entry(head.column).or_insert(f32::INFINITY);
            *edge = edge.min(head.center.x);
        }
        let mut places = HashMap::new();
        for head in &mut self.heads {
            if head.scale != 1.0 {
                continue;
            }
            let places = places
                .entry(head.column)
                .or_insert_with(|| sign_places(&data.columns[head.column]));
            if let (Some((_, x)), Some(place)) = (&mut head.sign, places.get(&head.step)) {
                *x = left[&head.column] - (HEAD + 0.75 + *place as f32 * SIGN) * gap;
            }
        }
    }

    fn bracket(&mut self, chords: &[Chord], tuplet: &TupletGeometry, gap: f32) {
        let inside = |x: f32| (tuplet.left..=tuplet.right).contains(&x);
        let inside: Vec<_> = chords
            .iter()
            .filter(|chord| chord.lane == tuplet.lane && inside(chord.x))
            .collect();
        let up = inside.iter().filter(|chord| chord.up).count() * 2 >= inside.len();
        let reach = |y: f32| {
            let x = tuplet.left - gap..=tuplet.right + gap;
            let stems = self.stems.iter().filter(|stem| x.contains(&stem.x));
            let ends = stems.flat_map(|stem| [stem.from, stem.to]).chain([y]);
            if up {
                ends.fold(f32::INFINITY, f32::min) - 0.9 * gap
            } else {
                ends.fold(f32::NEG_INFINITY, f32::max) + 0.9 * gap
            }
        };
        let y = reach(if up { 0.0 } else { 4.0 * gap });
        self.brackets.push(Bracket {
            left: tuplet.left,
            right: tuplet.right,
            y,
            up,
            label: tuplet.ratio.actual.to_string(),
        });
    }

    fn measure(&mut self, gap: f32) {
        let mut top = 0.0_f32;
        let mut bottom = 4.0 * gap;
        let mut reach = |y: f32, by: f32| {
            top = top.min(y - by * gap);
            bottom = bottom.max(y + by * gap);
        };
        for head in &self.heads {
            reach(head.center.y, if head.sign.is_some() { 1.5 } else { 0.7 });
        }
        for stem in &self.stems {
            reach(stem.to, 0.2);
        }
        for rest in &self.rests {
            reach(rest.center.y, 1.6);
        }
        for bracket in &self.brackets {
            reach(bracket.y, 0.8);
        }
        self.above = -top;
        self.below = bottom - 4.0 * gap;
    }

    /// Makes room at the start of the measure.
    pub fn shift(&mut self, dx: f32) {
        let by = vec2(dx, 0.0);
        for head in &mut self.heads {
            head.center += by;
            if let Some((_, x)) = &mut head.sign {
                *x += dx;
            }
        }
        for stem in &mut self.stems {
            stem.x += dx;
        }
        for beam in &mut self.beams {
            *beam = beam.map(|point| point + by);
        }
        for rest in &mut self.rests {
            rest.center += by;
        }
        for dot in &mut self.dots {
            *dot += by;
        }
        for bracket in &mut self.brackets {
            bracket.left += dx;
            bracket.right += dx;
        }
    }

    /// Paints everything but the heads, which can be selected and glow.
    pub fn paint(&self, painter: &Painter, origin: Pos2, gap: f32, color: Color32) {
        let at = |point: Pos2| origin + point.to_vec2();
        let line = Stroke::new((0.13 * gap).max(1.0), color);
        for stem in &self.stems {
            painter.line_segment(
                [at(pos2(stem.x, stem.from)), at(pos2(stem.x, stem.to))],
                line,
            );
            let down = if stem.up { 1.0 } else { -1.0 };
            for flag in 0..stem.flags {
                let top = pos2(stem.x, stem.to + down * f32::from(flag) * BEAM * gap);
                let to = |x: f32, y: f32| at(top + vec2(x, y * down) * gap * stem.scale);
                painter.add(CubicBezierShape::from_points_stroke(
                    [to(0.0, 0.1), to(0.1, 0.9), to(1.25, 1.1), to(0.75, 2.3)],
                    false,
                    Color32::TRANSPARENT,
                    Stroke::new(0.24 * gap * stem.scale, color),
                ));
            }
        }
        for [a, b] in &self.beams {
            let (a, b) = (at(*a), at(*b));
            let half = vec2(0.0, 0.25 * gap);
            painter.add(Shape::convex_polygon(
                vec![a - half, b - half, b + half, a + half],
                color,
                Stroke::NONE,
            ));
        }
        for dot in &self.dots {
            painter.circle_filled(at(*dot), 0.2 * gap, color);
        }
        for rest in &self.rests {
            paint_rest(painter, at(rest.center), rest, gap, color);
        }
        for bracket in &self.brackets {
            let y = at(pos2(0.0, bracket.y)).y;
            let (left, right) = (origin.x + bracket.left, origin.x + bracket.right);
            let center = pos2((left + right) / 2.0, y);
            let half = (bracket.label.len() as f32 * 0.35 + 0.3) * gap;
            let hook = vec2(0.0, if bracket.up { 0.5 } else { -0.5 } * gap);
            let thin = Stroke::new(1.0_f32, color);
            if center.x - half > left {
                for (from, to) in [(left, center.x - half), (right, center.x + half)] {
                    painter.line_segment([pos2(from, y), pos2(to, y)], thin);
                    painter.line_segment([pos2(from, y), pos2(from, y) + hook], thin);
                }
            }
            let font = FontId::new(1.35 * gap, Type::Section.font().family);
            glyph(painter, center, &bracket.label, font, color);
        }
    }

    pub fn paint_head(
        &self,
        head: &Head,
        painter: &Painter,
        origin: Pos2,
        gap: f32,
        (color, line, background): (Color32, Color32, Color32),
    ) {
        let center = origin + head.center.to_vec2();
        let size = gap * head.scale;
        // Extra lines for notes above and below the staff.
        let lines = Stroke::new(1.0_f32, line);
        let half = (HEAD + 0.35) * size;
        for step in (head.step..=-2)
            .chain(10..=head.step)
            .filter(|step| step % 2 == 0)
        {
            let y = origin.y + step_y(step, gap);
            painter.hline(center.x - half..=center.x + half, y, lines);
        }
        let ink = Stroke::new((0.17 * size).max(1.0), color);
        match head.shape {
            HeadShape::Dead => {
                let arm = 0.45 * size;
                for x in [arm, -arm] {
                    painter.line_segment([center + vec2(x, arm), center - vec2(x, arm)], ink);
                }
            }
            HeadShape::Harmonic => {
                let points = [(-0.62, 0.0), (0.0, -0.55), (0.62, 0.0), (0.0, 0.55)];
                let points = points.map(|(x, y)| center + vec2(x, y) * size).to_vec();
                painter.add(Shape::convex_polygon(points, background, ink));
            }
            HeadShape::Plain => {
                let fill = if head.hollow { background } else { color };
                let (points, edge) = if head.hollow {
                    (oval(center, vec2(0.56, 0.38) * size), ink)
                } else {
                    (oval(center, vec2(0.66, 0.46) * size), Stroke::NONE)
                };
                painter.add(Shape::convex_polygon(points, fill, edge));
            }
        }
        if head.ghost {
            let font = FontId::proportional(1.9 * size);
            for (x, text) in [(-1.05, "("), (1.05, ")")] {
                glyph(
                    painter,
                    center + vec2(x * size, 0.0),
                    text,
                    font.clone(),
                    color,
                );
            }
        }
        if let Some((sign, x)) = head.sign {
            paint_sign(painter, pos2(origin.x + x, center.y), sign, size, color);
        }
    }

    pub fn ring(head: &Head, origin: Pos2, gap: f32) -> Rect {
        Rect::from_center_size(
            origin + head.center.to_vec2(),
            Vec2::new(2.3, 1.9) * gap * head.scale,
        )
    }
}

/// Paints text around its visible middle.
fn glyph(painter: &Painter, center: Pos2, text: &str, font: FontId, color: Color32) {
    let galley = painter.layout_no_wrap(text.to_owned(), font, color);
    painter.galley(
        center - galley.mesh_bounds.center().to_vec2(),
        galley,
        color,
    );
}

/// Paints a symbol of the music font with a given height and visible top.
fn symbol(painter: &Painter, x: f32, top: f32, height: f32, text: &str, color: Color32) {
    let measure =
        |size: f32| painter.layout_no_wrap(text.to_owned(), FontId::proportional(size), color);
    let trial = measure(height).mesh_bounds.height();
    if trial <= 0.0 {
        return;
    }
    let galley = measure(height * height / trial);
    let bounds = galley.mesh_bounds;
    let corner = pos2(x - bounds.center().x, top - bounds.top());
    painter.galley(corner, galley, color);
}

/// Draws an accidental around the line or space of its note.
fn paint_sign(painter: &Painter, at: Pos2, sign: i8, gap: f32, color: Color32) {
    let point = |x: f32, y: f32| at + vec2(x, y) * gap;
    let thin = Stroke::new((0.12 * gap).max(1.0), color);
    let upright = |x: f32, top: f32, bottom: f32| {
        painter.line_segment([point(x, top), point(x, bottom)], thin);
    };
    // The slanted strokes are thick, like beams.
    let bar = |y: f32, half: f32| {
        let (rise, thick) = (0.13, 0.15);
        painter.add(Shape::convex_polygon(
            vec![
                point(-half, y + rise - thick),
                point(half, y - rise - thick),
                point(half, y - rise + thick),
                point(-half, y + rise + thick),
            ],
            color,
            Stroke::NONE,
        ));
    };
    let flat = |x: f32| {
        upright(x - 0.32, -1.75, 0.65);
        let bowl = |a: (f32, f32), b: (f32, f32), c: (f32, f32), d: (f32, f32)| {
            let points = [a, b, c, d].map(|(dx, dy)| point(x + dx, dy));
            painter.add(CubicBezierShape::from_points_stroke(
                points,
                false,
                Color32::TRANSPARENT,
                Stroke::new((0.2 * gap).max(1.0), color),
            ));
        };
        bowl((-0.32, -0.25), (0.1, -0.75), (0.65, -0.35), (-0.32, 0.62));
    };
    match sign {
        2 => {
            for y in [0.4, -0.4] {
                let line = Stroke::new((0.22 * gap).max(1.2), color);
                painter.line_segment([point(-0.4, -y), point(0.4, y)], line);
            }
        }
        1 => {
            upright(-0.2, -1.25, 1.35);
            upright(0.2, -1.35, 1.25);
            bar(-0.45, 0.48);
            bar(0.45, 0.48);
        }
        0 => {
            upright(-0.28, -1.35, 0.6);
            upright(0.28, -0.6, 1.35);
            bar(-0.45, 0.28);
            bar(0.45, 0.28);
        }
        -1 => flat(0.0),
        _ => {
            flat(-0.35);
            flat(0.35);
        }
    }
}

pub(super) fn paint_rest(painter: &Painter, center: Pos2, rest: &Rest, gap: f32, color: Color32) {
    if rest.ticks >= 960 {
        // A whole rest hangs from its line, and a half rest lies on it.
        let y = if rest.ticks >= 1920 { -0.75 } else { -0.25 };
        let rect = Rect::from_center_size(center + vec2(0.0, y * gap), vec2(1.3, 0.5) * gap);
        painter.rect(rect, 0, color, Stroke::NONE, StrokeKind::Inside);
        return;
    }
    let point = |x: f32, y: f32| center + vec2(x, y) * gap;
    let curve = |points: [(f32, f32); 4], width: f32| {
        painter.add(CubicBezierShape::from_points_stroke(
            points.map(|(x, y)| point(x, y)),
            false,
            Color32::TRANSPARENT,
            Stroke::new((width * gap).max(1.0), color),
        ));
    };
    if rest.flags == 0 {
        // A quarter rest: two slants and a hook.
        curve(
            [(-0.3, -1.45), (0.0, -1.0), (0.1, -0.95), (0.35, -0.6)],
            0.16,
        );
        curve(
            [(0.35, -0.6), (-0.15, -0.1), (-0.1, 0.0), (0.4, 0.65)],
            0.42,
        );
        curve([(0.4, 0.65), (-0.5, 0.35), (-0.6, 0.85), (0.05, 1.4)], 0.2);
        return;
    }
    // A hook for each flag along one slanted stem.
    let last = f32::from(rest.flags - 1);
    let first = -0.5 - (last / 2.0).floor();
    let x = |y: f32| 0.5 - (y - first) * 0.3;
    let stem = Stroke::new((0.14 * gap).max(1.0), color);
    let end = first + last + 1.5;
    painter.line_segment(
        [point(x(first - 0.2), first - 0.2), point(x(end), end)],
        stem,
    );
    for flag in 0..rest.flags {
        let y = first + f32::from(flag);
        painter.circle_filled(point(x(y) - 0.8, y - 0.05), 0.24 * gap, color);
        let hook = [
            (x(y) - 0.8, y + 0.1),
            (x(y) - 0.5, y + 0.35),
            (x(y) - 0.2, y + 0.2),
            (x(y), y - 0.1),
        ];
        curve(hook, 0.14);
    }
}

/// The clef with its left edge at a point on the top line.
pub(super) fn paint_clef(painter: &Painter, at: Pos2, clef: Clef, gap: f32, color: Color32) {
    let x = at.x + 1.75 * gap;
    let bottom = if clef == Clef::LowBass {
        paint_bass_clef(painter, pos2(x, at.y), gap, color);
        3.5
    } else {
        symbol(painter, x, at.y - 1.35 * gap, 7.0 * gap, "\u{1D11E}", color);
        5.75
    };
    if clef.octave_lower() {
        let font = FontId::new(1.3 * gap, Type::Section.font().family);
        glyph(
            painter,
            pos2(x, at.y + (bottom + 0.6) * gap),
            "8",
            font,
            color,
        );
    }
}

/// The bundled fonts have no bass clef. It curls around the second line from the top.
fn paint_bass_clef(painter: &Painter, top: Pos2, gap: f32, color: Color32) {
    let point = |x: f32, y: f32| top + vec2(x, y) * gap;
    painter.circle_filled(point(-0.75, 1.1), 0.36 * gap, color);
    let curve = |points: [(f32, f32); 4], width: f32| {
        painter.add(CubicBezierShape::from_points_stroke(
            points.map(|(x, y)| point(x, y)),
            false,
            Color32::TRANSPARENT,
            Stroke::new(width * gap, color),
        ));
    };
    curve(
        [(-1.02, 0.95), (-0.95, -0.1), (0.6, -0.25), (0.62, 1.05)],
        0.18,
    );
    curve([(0.62, 1.0), (0.65, 2.0), (-0.1, 2.75), (-1.1, 3.2)], 0.2);
    // The back of the curl is thicker.
    curve([(0.2, 0.18), (0.75, 0.5), (0.7, 1.5), (0.35, 2.0)], 0.3);
    for y in [0.5, 1.5] {
        painter.circle_filled(point(1.15, y), 0.2 * gap, color);
    }
}

/// Where a time signature is drawn, for painting and for clicks.
pub(super) fn meter_rect(at: Pos2, gap: f32) -> Rect {
    Rect::from_min_size(at + vec2(0.3 * gap, 0.0), vec2(1.8, 4.0) * gap)
}

pub(super) fn paint_meter(
    painter: &Painter,
    at: Pos2,
    (beats, unit): (&str, &str),
    gap: f32,
    color: Color32,
) {
    let rect = meter_rect(at, gap);
    for (text, y) in [(beats, 1.0), (unit, 3.0)] {
        // Wide numbers such as 12 are made to fit.
        let size = if text.len() > 1 { 1.9 } else { 2.5 };
        let font = FontId::new(size * gap, Type::Section.font().family);
        glyph(
            painter,
            pos2(rect.center().x, at.y + y * gap),
            text,
            font,
            color,
        );
    }
}
