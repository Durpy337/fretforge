//! Plans fingerings for a whole passage.
//!
//! Notes are placed in order, but many alternatives stay open, so a position is only settled once
//! the music after it has been seen. Costs describe the fretting hand: how far it has to move and
//! how much time it has, how far the fingers stretch, and how many fingers the held notes need.
use super::{Fingering, Report, Tick, Unit};

/// Alternatives kept open after each note.
const BEAM: usize = 48;
/// Onsets this close together are one chord or strum.
pub(super) const STRUM_TICKS: Tick = 20;
/// Frets above the index finger that are within reach without moving.
const WINDOW: u16 = 3;
const FINGERS: usize = 4;

/// The neck being arranged for.
pub(super) struct Neck {
    /// Preferred distance between the lowest and highest held fret.
    span: u16,
    /// Position of each string counted from the lowest pitch.
    rank: Vec<usize>,
    /// Distance of each fret from the nut as a share of a guitar's string length.
    frets: Vec<f32>,
}

impl Neck {
    pub(super) fn new(tuning: &super::Tuning, capo: u16, span: u16, units: &[Unit]) -> Self {
        let open = tuning.open_strings();
        let highest = open.iter().map(|pitch| i32::from(pitch.0)).max();
        // The highest string of a bass is far below that of a guitar, and its neck is longer.
        let bass = highest.is_some_and(|pitch| pitch - i32::from(capo) < 52);
        let length = if bass { 1.33 } else { 1.0 };
        let last = units
            .iter()
            .flat_map(|unit| unit.options.iter().map(|option| option.fret))
            .max()
            .unwrap_or(0);
        Self {
            span,
            rank: open
                .iter()
                .map(|pitch| open.iter().filter(|other| *other < pitch).count())
                .collect(),
            frets: (0..=last)
                .map(|fret| length * (1.0 - (-f32::from(fret + capo) / 12.0).exp2()))
                .collect(),
        }
    }

    /// Distance along the neck between two frets.
    fn reach(&self, low: u16, high: u16) -> f32 {
        (self.frets[high as usize] - self.frets[low as usize]).abs()
    }
}

/// Where the index finger can be. Notes narrow the range until the hand has to move.
#[derive(Clone, Copy)]
struct Hand {
    low: u16,
    high: u16,
    /// When the last fretted note began and stopped, in seconds.
    struck: f32,
    released: f32,
}

/// The last note on a string.
#[derive(Clone, Copy, Default)]
struct Sounding {
    start: Tick,
    release: Tick,
    end: Tick,
    fret: u16,
}

/// A note under a finger or on an open string while the current chord sounds.
#[derive(Clone, Copy)]
struct Held {
    string: usize,
    fret: u16,
    /// Struck with the current chord, rather than still sounding from before.
    new: bool,
}

/// Up to six notes of a chord as strings and frets above its lowest one, to notice moved shapes.
type Form = [Option<(u8, u8)>; 6];

#[derive(Clone)]
struct Path {
    strings: Vec<Sounding>,
    hand: Option<Hand>,
    /// The hand before the current chord. The chord is judged as a whole from here.
    before: Option<Hand>,
    form: Form,
    form_before: Form,
    string: Option<u32>,
    /// Placed notes that a later note must share a string with.
    linked: Vec<(usize, u32)>,
    missing: usize,
    settled: f32,
    /// Cost of the current chord's shape and the move to it.
    shape: f32,
    /// Last entry in the shared list of choices.
    last: u32,
}

/// The current chord with one more note.
#[derive(Clone, Copy)]
struct Chord {
    cost: f32,
    hand: Option<Hand>,
    form: Form,
}

/// A possible next note, described without copying its path.
struct Step {
    path: usize,
    option: Option<Fingering>,
    missing: usize,
    settled: f32,
    chord: Chord,
}

/// Counts fingers for the held notes. One finger can cover several strings at a fret when every
/// sounding string between them is held at that fret or above.
fn fingers(held: &[Held]) -> usize {
    let mut count = 0;
    for (index, note) in held.iter().enumerate() {
        let covered = held[..index]
            .iter()
            .rposition(|other| other.fret == note.fret)
            .is_some_and(|start| {
                held[start..index]
                    .iter()
                    .all(|other| other.fret >= note.fret)
            });
        count += usize::from(note.fret > 0 && !covered);
    }
    count
}

fn form(held: &[Held]) -> Form {
    let mut form = Form::default();
    let struck = held.iter().filter(|note| note.new);
    if struck.clone().count() < 2 {
        return form;
    }
    let low = struck.clone().map(|note| note.fret).min().unwrap_or(0);
    for (slot, note) in form.iter_mut().zip(struck) {
        *slot = Some((note.string as u8, (note.fret - low) as u8));
    }
    form
}

impl Path {
    /// Copies another path while keeping this one's allocations.
    fn copy_from(&mut self, other: &Self) {
        let mut strings = std::mem::take(&mut self.strings);
        let mut linked = std::mem::take(&mut self.linked);
        strings.clear();
        strings.extend_from_slice(&other.strings);
        linked.clear();
        linked.extend_from_slice(&other.linked);
        *self = Self {
            strings,
            linked,
            ..*other
        };
    }

    /// Adds a note to the current chord and judges the whole chord from the previous hand.
    fn chord(
        &self,
        unit: &Unit,
        option: Fingering,
        chord_start: Tick,
        slide: bool,
        neck: &Neck,
        held: &mut Vec<Held>,
    ) -> Chord {
        held.clear();
        for (string, last) in self.strings.iter().enumerate() {
            if string == option.string as usize {
                // The picking hand taps, so that fret needs no finger here.
                if !unit.tapped {
                    held.push(Held {
                        string,
                        fret: option.fret,
                        new: true,
                    });
                }
                continue;
            }
            let new = last.end > 0 && last.start >= chord_start;
            // A short overlap between two melody notes does not keep a finger down.
            if new || last.end > unit.start + STRUM_TICKS {
                held.push(Held {
                    string,
                    fret: last.fret,
                    new,
                });
            }
        }
        let mut chord = Chord {
            cost: 0.0,
            hand: self.before,
            form: form(held),
        };
        // Strings that have to be kept quiet inside a chord.
        let mut struck = held.iter().filter(|note| note.new).map(|note| note.string);
        if let Some(first) = struck.next() {
            let (last, count) = struck.fold((first, 1), |(_, count), string| (string, count + 1));
            chord.cost += (last - first + 1 - count) as f32 * 4.0;
        }
        let fretted = held.iter().filter(|note| note.fret > 0);
        let Some(low) = fretted.clone().map(|note| note.fret).min() else {
            return chord;
        };
        let high = fretted.clone().map(|note| note.fret).max().unwrap_or(low);
        if low > 4 && held.iter().any(|note| note.new && note.fret == 0) {
            // Open strings far below the hand interrupt the notes around them.
            chord.cost += (f32::from(low) - 2.0).min(6.0);
        }
        if !fretted.clone().any(|note| note.new) {
            return chord;
        }
        let width = high - low;
        let reach = neck.reach(low, high);
        chord.cost += (reach - 0.15).max(0.0) * 400.0
            + f32::from(width.saturating_sub(neck.span)) * 22.0
            + fingers(held).saturating_sub(FINGERS) as f32 * 60.0;
        if reach > 0.2 {
            chord.cost += 40.0;
        }
        let (from, to) = if width <= WINDOW {
            (high.saturating_sub(WINDOW).max(1), low)
        } else {
            (low, low)
        };
        let mut hand = Hand {
            low: from,
            high: to,
            struck: unit.start_seconds,
            released: unit.end_seconds,
        };
        if let Some(before) = self.before {
            // Rests and open strings give the hand time. Notes can also be let go early.
            let time = (unit.start_seconds - before.released)
                .max((unit.start_seconds - before.struck) * 0.5);
            let hurry = (0.12 / time.max(0.01)).clamp(0.4, 6.0);
            let target = if before.high < from {
                Some((before.high, from))
            } else if before.low > to {
                Some((before.low, to))
            } else {
                None
            };
            if let Some((at, target)) = target {
                let distance = neck.reach(at, target) * 23.0;
                let ease = if slide { 0.2 } else { 1.0 };
                chord.cost += (3.0 + distance * 2.5) * hurry * ease;
            } else {
                hand.low = before.low.max(from);
                hand.high = before.high.min(to);
            }
            // Moving one shape along the neck is easier than setting every finger again.
            if self.form_before[0].is_some() {
                let changed = chord
                    .form
                    .iter()
                    .filter(|note| note.is_some() && !self.form_before.contains(note))
                    .count();
                chord.cost += changed as f32 * 3.0 * hurry;
            }
        }
        chord.hand = Some(hand);
        chord
    }

    /// Costs of the note itself, apart from the shape of the hand.
    fn note(&self, unit: &Unit, option: Fingering, neck: &Neck) -> f32 {
        let mut cost = f32::from(option.fret) * 0.15;
        if let Some(previous) = self.string {
            let distance = previous.abs_diff(option.string) as f32;
            cost += distance * 0.4 + (distance - 1.0).max(0.0) * 0.8;
        }
        let rank = neck.rank[option.string as usize];
        if option.fret == 0 {
            if unit.bent {
                cost += 200.0;
            }
            // Ringing low strings are a normal part of a riff. Higher ones interrupt a melody.
            if let Some(hand) = self.before
                && (rank >= neck.rank.len() / 2 || hand.low > 4)
            {
                cost += (f32::from(hand.low) - 2.0).clamp(1.0, 6.0);
            }
        }
        if unit.palm_muted {
            // The picking hand mutes the lower half of the strings comfortably.
            cost += (rank + 1).saturating_sub(neck.rank.len().div_ceil(2)) as f32 * 6.0;
        }
        cost
    }

    /// Paths that agree on everything a later note can notice are interchangeable.
    fn key(&self, now: Tick) -> u64 {
        let mut key = 0xcbf2_9ce4_8422_2325_u64;
        let mut add = |value: u64| {
            key = (key ^ value).wrapping_mul(0x0100_0000_01b3).rotate_left(23);
        };
        for hand in [self.hand, self.before] {
            let bits = |value: f32| u64::from(value.to_bits());
            add(hand.map_or(0, |h| u64::from(h.low) << 32 | u64::from(h.high)));
            add(hand.map_or(0, |h| bits(h.struck) << 32 | bits(h.released)));
        }
        add(self.string.map_or(0, |string| u64::from(string) + 1));
        for last in &self.strings {
            let sounds = last.end > now;
            add(if sounds { last.end } else { 0 });
            add(if sounds { last.release } else { 0 });
            add(if sounds { u64::from(last.fret) + 1 } else { 0 });
        }
        for note in self.form.iter().chain(&self.form_before) {
            add(note.map_or(0, |(string, fret)| {
                1 << 16 | u64::from(string) << 8 | u64::from(fret)
            }));
        }
        for &(unit, string) in &self.linked {
            add((unit as u64) << 32 | u64::from(string));
        }
        key
    }
}

pub(super) fn assign(units: &[Unit], strings: usize, neck: &Neck) -> Vec<Option<Fingering>> {
    // Every choice remembers the one before it, so paths stay small however long the song is.
    let mut choices: Vec<(u32, Option<Fingering>)> = vec![(0, None)];
    let mut paths = vec![Path {
        strings: vec![Sounding::default(); strings],
        hand: None,
        before: None,
        form: Form::default(),
        form_before: Form::default(),
        string: None,
        linked: Vec::new(),
        missing: 0,
        settled: 0.0,
        shape: 0.0,
        last: 0,
    }];
    let mut chord_start = 0;
    let mut steps: Vec<Step> = Vec::new();
    let mut order: Vec<(usize, f32, usize)> = Vec::new();
    let mut held = Vec::with_capacity(strings);
    let mut seen: Vec<u64> = Vec::with_capacity(BEAM);
    // Paths of the previous note, kept so their memory can be used again.
    let mut spare = Vec::new();
    for (index, unit) in units.iter().enumerate() {
        if index == 0 || unit.start - chord_start > STRUM_TICKS {
            chord_start = unit.start;
            for path in &mut paths {
                path.settled += std::mem::take(&mut path.shape);
                path.before = path.hand;
                if path.form[0].is_some() {
                    path.form_before = std::mem::take(&mut path.form);
                }
            }
        }
        let slide = unit.slides.iter().any(|&other| other < index);
        let later = unit.links.last().is_some_and(|&last| last > index);
        steps.clear();
        for (number, path) in paths.iter().enumerate() {
            for &option in &unit.options {
                let last = path.strings[option.string as usize];
                // A note that only rings on can be picked again at the same fret.
                let again = last.fret == option.fret
                    && last.release <= unit.start
                    && last.start + STRUM_TICKS < unit.start;
                if last.end > unit.start && !again
                    || path.linked.iter().any(|&(other, string)| {
                        string != option.string && unit.links.contains(&other)
                    })
                {
                    continue;
                }
                let mut settled = path.settled + path.note(unit, option, neck);
                // Favor positions that remain possible for the other end of an authored link.
                for &linked in unit.links.iter().filter(|&&other| other > index) {
                    if !units[linked]
                        .options
                        .iter()
                        .any(|other| other.string == option.string)
                    {
                        settled += 160.0;
                    }
                }
                steps.push(Step {
                    path: number,
                    option: Some(option),
                    missing: path.missing,
                    settled,
                    chord: path.chord(unit, option, chord_start, slide, neck, &mut held),
                });
            }
            steps.push(Step {
                path: number,
                option: None,
                missing: path.missing + unit.ids.len(),
                settled: path.settled,
                chord: Chord {
                    cost: path.shape,
                    hand: path.hand,
                    form: path.form,
                },
            });
        }
        order.clear();
        order.extend(
            steps
                .iter()
                .enumerate()
                .map(|(i, step)| (step.missing, step.settled + step.chord.cost, i)),
        );
        order.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
        seen.clear();
        let mut next: Vec<Path> = std::mem::take(&mut spare);
        let mut kept = 0;
        for &(_, _, number) in &order {
            let step = &steps[number];
            if kept == next.len() {
                next.push(paths[step.path].clone());
            } else {
                next[kept].copy_from(&paths[step.path]);
            }
            let path = &mut next[kept];
            path.missing = step.missing;
            path.settled = step.settled;
            path.shape = step.chord.cost;
            path.hand = step.chord.hand;
            path.form = step.chord.form;
            path.linked
                .retain(|&(other, _)| units[other].links.last().is_some_and(|&last| last > index));
            if let Some(option) = step.option {
                let last = &mut path.strings[option.string as usize];
                *last = Sounding {
                    start: unit.start,
                    release: unit.release,
                    end: unit.end.max(last.end),
                    fret: option.fret,
                };
                path.string = Some(option.string);
                if later {
                    path.linked.push((index, option.string));
                }
            }
            let key = path.key(unit.start);
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            choices.push((path.last, step.option));
            path.last = (choices.len() - 1) as u32;
            kept += 1;
            if kept == BEAM {
                break;
            }
        }
        next.truncate(kept);
        spare = std::mem::replace(&mut paths, next);
    }
    let mut chosen = Vec::with_capacity(units.len());
    // Paths stay sorted, so the first one is the best.
    let mut at = paths[0].last;
    while at != 0 {
        let (previous, option) = choices[at as usize];
        chosen.push(option);
        at = previous;
    }
    chosen.reverse();
    chosen
}

/// Plain span and movement totals for the preview report.
struct Shape {
    strings: Vec<(Tick, u16)>,
    hand: Option<u16>,
    max_span: u16,
    large_shifts: usize,
}

impl Shape {
    fn new(strings: usize) -> Self {
        Self {
            strings: vec![(0, 0); strings],
            hand: None,
            max_span: 0,
            large_shifts: 0,
        }
    }

    fn place(&mut self, unit: &Unit, fingering: Fingering) {
        self.strings[fingering.string as usize] = (unit.end, fingering.fret);
        let (low, high) = self
            .strings
            .iter()
            .filter(|&&(end, fret)| end > unit.start && fret > 0)
            .fold((u16::MAX, 0), |(low, high), &(_, fret)| {
                (low.min(fret), high.max(fret))
            });
        if low <= high {
            let width = high - low;
            let hand = low + width / 2;
            self.max_span = self.max_span.max(width);
            if let Some(previous) = self.hand {
                let shift = previous.abs_diff(hand);
                self.large_shifts += usize::from(shift >= 5);
            }
            self.hand = Some(hand);
        }
    }
}

pub(super) fn describe(
    units: &[Unit],
    chosen: &[Option<Fingering>],
    strings: usize,
    span: u16,
    report: &mut Report,
) -> Vec<u32> {
    let mut shape = Shape::new(strings);
    let mut measures = Vec::new();
    for (unit, fingering) in units.iter().zip(chosen) {
        if let Some(fingering) = fingering {
            let shifts = shape.large_shifts;
            let previous_span = shape.max_span;
            shape.place(unit, *fingering);
            if shape.large_shifts > shifts || shape.max_span > previous_span.max(span) {
                measures.push(unit.measure);
            }
        }
    }
    report.max_fret_span = shape.max_span;
    report.large_shifts = shape.large_shifts;
    measures
}
