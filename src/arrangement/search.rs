//! Local beam search with sounding string reservations between passages.
use super::{Fingering, Report, Tick, Unit};

const BEAM: usize = 16;
const BATCH: usize = 12;
const STRUM_TICKS: Tick = 20;

#[derive(Clone)]
struct Shape {
    strings: Vec<(Tick, u16)>,
    hand: Option<u16>,
    string: Option<u32>,
    max_span: u16,
    large_shifts: usize,
}

impl Shape {
    fn new(strings: usize) -> Self {
        Self {
            strings: vec![(0, 0); strings],
            hand: None,
            string: None,
            max_span: 0,
            large_shifts: 0,
        }
    }

    fn place(&mut self, unit: &Unit, fingering: Fingering, span: u16) -> i64 {
        let mut cost = 0;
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
            cost += i64::from(width) * 4 + i64::from(width.saturating_sub(span)) * 22;
            if let Some(previous) = self.hand {
                let shift = previous.abs_diff(hand);
                self.large_shifts += usize::from(shift >= 5);
                cost += i64::from(shift) * 5;
            }
            self.hand = Some(hand);
        }
        if let Some(previous) = self.string {
            cost += i64::from(previous.abs_diff(fingering.string)) * 2;
        }
        self.string = Some(fingering.string);
        cost + i64::from(fingering.fret) / 2
    }
}

#[derive(Clone)]
struct Path {
    shape: Shape,
    notes: Vec<Option<Fingering>>,
    missing: usize,
    cost: i64,
}

fn conflicts(
    unit: &Unit,
    string: u32,
    global: &[Option<Fingering>],
    local: &[Option<Fingering>],
    first: usize,
) -> bool {
    unit.links.iter().any(|&linked| {
        let f = if linked < first {
            global[linked]
        } else {
            local.get(linked - first).copied().flatten()
        };
        f.is_some_and(|f| f.string != string)
    })
}

pub(super) fn assign(units: &[Unit], strings: usize, span: u16) -> Vec<Option<Fingering>> {
    let mut shape = Shape::new(strings);
    let mut chosen = Vec::with_capacity(units.len());
    while chosen.len() < units.len() {
        let first = chosen.len();
        let start = units[first].start;
        let available = &units[first..units.len().min(first + BATCH)];
        let count = available.partition_point(|unit| unit.start - start <= STRUM_TICKS);
        let mut paths = vec![Path {
            shape,
            notes: Vec::with_capacity(count),
            missing: 0,
            cost: 0,
        }];
        for (step, unit) in available[..count].iter().enumerate() {
            let mut branches = Vec::new();
            for path in paths {
                for &fingering in &unit.options {
                    if path.shape.strings[fingering.string as usize].0 > unit.start
                        || conflicts(unit, fingering.string, &chosen, &path.notes, first)
                    {
                        continue;
                    }
                    let mut next = path.clone();
                    next.cost += next.shape.place(unit, fingering, span);
                    // Favor positions that remain possible for the other end of an authored link.
                    for &linked in unit.links.iter().filter(|&&i| i > first + step) {
                        if !units[linked]
                            .options
                            .iter()
                            .any(|f| f.string == fingering.string)
                        {
                            next.cost += 160;
                        }
                    }
                    next.notes.push(Some(fingering));
                    branches.push(next);
                }
                let mut skipped = path;
                skipped.missing += unit.ids.len();
                skipped.notes.push(None);
                branches.push(skipped);
            }
            branches.sort_by_key(|p| (p.missing, p.cost));
            branches.truncate(BEAM);
            paths = branches;
        }
        let best = paths
            .into_iter()
            .next()
            .expect("each note can be left unresolved");
        shape = best.shape;
        chosen.extend(best.notes);
    }
    chosen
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
            shape.place(unit, *fingering, span);
            if shape.large_shifts > shifts || shape.max_span > previous_span.max(span) {
                measures.push(unit.measure);
            }
        }
    }
    report.max_fret_span = shape.max_span;
    report.large_shifts = shape.large_shifts;
    measures
}
