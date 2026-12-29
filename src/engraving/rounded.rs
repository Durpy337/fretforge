//! A readable copy of a recorded part. People play a little before or after the beat, and writing
//! that down exactly gives a page nobody can read. The copy moves notes to the nearest sensible
//! place and gives them ordinary lengths. It is only for display: the recording keeps its timing.
use std::collections::{BTreeMap, HashMap, HashSet};

use uuid::Uuid;

use crate::{
    music::{
        Articulation, Event, EventKind, Note, Song, Tick, Track, Tuplet, TupletMember, TupletRatio,
        WrittenValue,
    },
    transport::Timeline,
};

const QUARTER: u32 = 480;
/// Notes this close together were meant as one chord.
const TOGETHER: Tick = 40;
/// Steps a beat can be divided into, and how many ticks of error a finer step has to save.
const GRIDS: [(u32, f64); 6] = [
    (240, 0.0),
    (120, 6.0),
    (160, 12.0),
    (60, 30.0),
    (80, 36.0),
    (30, 60.0),
];

/// The recorded note behind a written one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Played {
    /// The first note of the recording that this one stands for.
    pub source: Uuid,
    /// When this part of the note sounds.
    pub start: Tick,
    pub end: Tick,
}

pub struct Rounded {
    pub track: Track,
    pub notes: HashMap<Uuid, Played>,
    /// The first note of every tied chain in the recording.
    pub first: HashMap<Uuid, Uuid>,
}

struct Sound<'a> {
    note: &'a Note,
    /// The last tied piece. Slides leave from here.
    tail: &'a Note,
    start: Tick,
    end: Tick,
}

impl Sound<'_> {
    /// Two notes that cannot be struck together.
    fn clashes(&self, other: &Self) -> bool {
        self.note.pitch == other.note.pitch
            || matches!((self.note.fingering, other.note.fingering),
                (Some(a), Some(b)) if a.string == b.string)
    }
}

/// Notes that are struck together.
struct Strike<'a> {
    at: Tick,
    sounds: Vec<Sound<'a>>,
}

/// One beat, or what is left of it at the end of a measure.
struct Beat {
    start: Tick,
    length: u32,
    grid: u32,
}

impl Beat {
    fn nearest(&self, tick: Tick, grid: u32) -> Tick {
        let offset = tick.saturating_sub(self.start).min(self.length.into()) as u32;
        let below = offset / grid * grid;
        let above = (below + grid).min(self.length);
        self.start
            + Tick::from(if offset - below <= above - offset {
                below
            } else {
                above
            })
    }

    fn triplet(&self) -> bool {
        matches!(self.grid, 160 | 80)
    }

    /// Picks the division that explains the notes best. Simple ones are preferred.
    fn choose(&mut self, strikes: &[Strike<'_>], triplets: bool) {
        let cost = |grid: u32| {
            let mut sum = 0.0;
            for strike in strikes {
                let error = strike.at.abs_diff(self.nearest(strike.at, grid)) as f64;
                sum += error * error;
            }
            let lost = strikes.windows(2).filter(|pair| {
                self.nearest(pair[0].at, grid) == self.nearest(pair[1].at, grid)
                    && merged_badly(&pair[0], &pair[1])
            });
            (sum / strikes.len() as f64).sqrt() + 200.0 * lost.count() as f64
        };
        self.grid = GRIDS
            .into_iter()
            .filter(|(grid, _)| match grid {
                160 | 80 => triplets && self.length == QUARTER,
                _ => true,
            })
            .map(|(grid, penalty)| (grid, cost(grid) + penalty))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(240, |(grid, _)| grid);
    }
}

fn merged_badly(a: &Strike<'_>, b: &Strike<'_>) -> bool {
    b.at - a.at > 60 || clash(a, b)
}

fn clash(a: &Strike<'_>, b: &Strike<'_>) -> bool {
    a.sounds
        .iter()
        .any(|one| b.sounds.iter().any(|other| one.clashes(other)))
}

/// Tied notes of the recording are one sound.
fn sounds<'a>(
    track: &'a Track,
    starts: &[Tick],
    first: &mut HashMap<Uuid, Uuid>,
) -> Vec<Sound<'a>> {
    let mut notes = HashMap::new();
    let mut tied = HashSet::new();
    let mut order = Vec::new();
    for event in &track.events {
        let (EventKind::Chord(chord), Some(bar)) =
            (&event.kind, starts.get(event.measure as usize))
        else {
            continue;
        };
        let start = bar + Tick::from(event.offset_ticks);
        for note in chord {
            notes.insert(note.id, (note, start + Tick::from(event.duration_ticks)));
            tied.extend(note.tie_to);
            order.push((note, start));
        }
    }
    let mut sounds: Vec<_> = order
        .into_iter()
        .filter(|(note, _)| !tied.contains(&note.id))
        .map(|(note, start)| {
            let (mut tail, mut end) = notes[&note.id];
            while let Some(&(next, later)) = tail.tie_to.and_then(|id| notes.get(&id))
                && later > end
            {
                (tail, end) = (next, later);
                first.insert(next.id, note.id);
            }
            first.insert(note.id, note.id);
            Sound {
                note,
                tail,
                start,
                end,
            }
        })
        .collect();
    sounds.sort_by_key(|sound| (sound.start, sound.note.pitch));
    sounds
}

fn strikes(sounds: Vec<Sound<'_>>) -> Vec<Strike<'_>> {
    let mut strikes: Vec<Strike<'_>> = Vec::new();
    for sound in sounds {
        match strikes.last_mut() {
            Some(last)
                if sound.start - last.at <= TOGETHER
                    && !last.sounds.iter().any(|other| other.clashes(&sound)) =>
            {
                last.sounds.push(sound);
            }
            _ => strikes.push(Strike {
                at: sound.start,
                sounds: vec![sound],
            }),
        }
    }
    for strike in &mut strikes {
        // The middle of a strum is closest to the beat it was meant for.
        let last = strike.sounds.last().map_or(strike.at, |sound| sound.start);
        strike.at = (strike.at + last) / 2;
    }
    strikes
}

/// Splits a stretch inside one measure into lengths that have a sign and show where the beats are.
fn values(mut from: u32, to: u32, group: u32, rest: bool) -> Vec<(u32, u32)> {
    let mut result = Vec::new();
    while from < to {
        let inside = from % group;
        let length = [1920, 1440, 960, 720, 480, 360, 240, 120, 60, 30]
            .into_iter()
            .find(|&length| {
                if from + length > to {
                    return false;
                }
                if rest && group == QUARTER {
                    // Rests are easiest to count without dots and in step with the beat.
                    return ![1440, 720, 360].contains(&length) && from.is_multiple_of(length);
                }
                if inside == 0 && length % group == 0 {
                    // Whole beats. Half notes start on odd beats or fill the rest of the measure.
                    return true;
                }
                let syncopated =
                    group == QUARTER && length == QUARTER && from % (2 * QUARTER) == QUARTER / 2;
                let dotted = group == QUARTER && length == 720 && inside == 0;
                let step = if length == 360 {
                    120
                } else {
                    (length / 2).min(240)
                };
                syncopated
                    || dotted
                    || inside + length <= group && from.is_multiple_of(step.max(30))
            })
            .unwrap_or(to - from);
        result.push((from, length));
        from += length;
    }
    result
}

/// Techniques that lead from the end of a note to the next one.
fn leaves(mark: &Articulation) -> bool {
    matches!(mark, Articulation::Transition { .. })
}

struct Writer<'a> {
    starts: &'a [Tick],
    beats: &'a [Beat],
    groups: Vec<u32>,
    events: Vec<Event>,
    tuplets: BTreeMap<Tick, Tuplet>,
    notes: HashMap<Uuid, Played>,
}

impl Writer<'_> {
    /// Pieces of a stretch as measure, offset and length, with the triplet each one is part of.
    fn pieces(&self, from: Tick, to: Tick, rest: bool) -> Vec<(usize, u32, u32, Option<Tick>)> {
        let mut result = Vec::new();
        let mut at = from;
        while at < to {
            let measure = self.starts.partition_point(|start| *start <= at) - 1;
            let bar = self.starts[measure];
            let mut stop = to.min(self.starts[measure + 1]);
            let index = self.beats.partition_point(|beat| beat.start <= at) - 1;
            let beat = &self.beats[index];
            let beat_end = beat.start + Tick::from(beat.length);
            let whole = at == beat.start && stop >= beat_end;
            if beat.triplet() && !whole {
                stop = stop.min(beat_end);
                let mut offset = (at - bar) as u32;
                let end = (stop - bar) as u32;
                while offset < end {
                    let length = [320, 240, 160, 80]
                        .into_iter()
                        .find(|length| offset + length <= end)
                        .unwrap_or(end - offset);
                    result.push((measure, offset, length, Some(beat.start)));
                    offset += length;
                }
            } else {
                // Ordinary lengths stop where the next triplet begins.
                let next = self.beats[index + 1..]
                    .iter()
                    .take_while(|beat| beat.start < stop)
                    .find(|beat| beat.triplet() && beat.start + Tick::from(beat.length) > stop);
                stop = next.map_or(stop, |beat| beat.start);
                let (offset, end) = ((at - bar) as u32, (stop - bar) as u32);
                result.extend(
                    values(offset, end, self.groups[measure], rest)
                        .into_iter()
                        .map(|(offset, length)| (measure, offset, length, None)),
                );
            }
            at = stop;
        }
        result
    }

    fn write(&mut self, from: Tick, to: Tick, sounds: &[Sound<'_>]) {
        let pieces = self.pieces(from, to, sounds.is_empty());
        let last = pieces.len().saturating_sub(1);
        let mut ids: Vec<Uuid> = sounds.iter().map(|sound| sound.note.id).collect();
        for (index, (measure, offset, length, triplet)) in pieces.into_iter().enumerate() {
            let start = self.starts[measure] + Tick::from(offset);
            let end = start + Tick::from(length);
            let mut chord = Vec::with_capacity(sounds.len());
            for (sound, id) in sounds.iter().zip(&mut ids) {
                let mut note = sound.note.clone();
                note.id = *id;
                note.tie_to = (index < last).then(Uuid::new_v4);
                if index > 0 {
                    note.articulations.clear();
                } else {
                    note.articulations.retain(|mark| !leaves(mark));
                }
                if index == last {
                    let marks = sound.tail.articulations.iter();
                    note.articulations
                        .extend(marks.filter(|mark| leaves(mark)).cloned());
                }
                let begins = if index == 0 {
                    sound.start
                } else {
                    start.max(sound.start)
                };
                let ends = if index == last {
                    sound.end
                } else {
                    end.min(sound.end)
                };
                self.notes.insert(
                    *id,
                    Played {
                        source: sound.note.id,
                        start: begins,
                        end: ends.max(begins),
                    },
                );
                *id = note.tie_to.unwrap_or(*id);
                chord.push(note);
            }
            if let Some(beat) = triplet {
                let base = [(320, 2, 0), (240, 3, 1), (160, 3, 0), (80, 4, 0)]
                    .into_iter()
                    .find(|(ticks, ..)| *ticks == length)
                    .map_or((4, 0), |(_, power, dots)| (power, dots));
                let group = self.tuplets.entry(beat).or_insert_with(|| Tuplet {
                    measure: measure as u32,
                    voice: 0,
                    ratio: TupletRatio {
                        actual: 3,
                        normal: 2,
                    },
                    members: Vec::new(),
                });
                group.members.push(TupletMember {
                    note: chord.first().map(|note| note.id),
                    offset,
                    duration: length,
                    value: WrittenValue {
                        power: base.0,
                        dots: base.1,
                    },
                });
            }
            self.events.push(Event {
                measure: measure as u32,
                voice: 0,
                offset_ticks: offset,
                duration_ticks: length,
                kind: if chord.is_empty() {
                    EventKind::Rest
                } else {
                    EventKind::Chord(chord)
                },
            });
        }
    }
}

/// Writes a recorded part in ordinary lengths.
pub fn round(song: &Song, track: &Track, timeline: &Timeline) -> Rounded {
    let starts = timeline.starts();
    let mut first = HashMap::new();
    let mut strikes = strikes(sounds(track, starts, &mut first));
    let mut beats = Vec::new();
    let mut groups = Vec::new();
    let mut from = 0;
    for (measure, bar) in song.measures.iter().zip(starts.windows(2)) {
        let compound = measure.meter.denominator >= 8 && measure.meter.beats.is_multiple_of(3);
        groups.push(if compound { 720 } else { QUARTER });
        let mut start = bar[0];
        while start < bar[1] {
            let mut beat = Beat {
                start,
                length: (bar[1] - start).min(QUARTER.into()) as u32,
                grid: 240,
            };
            start += Tick::from(beat.length);
            let to = from + strikes[from..].partition_point(|strike| strike.at < start);
            if from < to {
                beat.choose(&strikes[from..to], measure.meter.denominator <= 4);
            }
            for strike in &mut strikes[from..to] {
                strike.at = beat.nearest(strike.at, beat.grid);
            }
            from = to;
            beats.push(beat);
        }
    }
    let end = starts.last().copied().unwrap_or(0);
    let mut writer = Writer {
        starts,
        beats: &beats,
        groups,
        events: Vec::new(),
        tuplets: BTreeMap::new(),
        notes: HashMap::new(),
    };
    // Notes that end up in one place become one chord.
    let mut written: Vec<Strike<'_>> = Vec::with_capacity(strikes.len());
    for mut strike in strikes {
        if strike.at >= end {
            // Nothing can move past the end of the song.
            let Some(beat) = beats.last() else { continue };
            let last = beat.length.saturating_sub(1) / beat.grid * beat.grid;
            strike.at = beat.start + Tick::from(last);
        }
        let before = written.len().checked_sub(2).map(|index| written[index].at);
        match written.last_mut() {
            Some(last) if last.at >= strike.at => {
                if clash(last, &strike) {
                    // One string cannot play both, so they stay a small step apart.
                    let at = beats.partition_point(|beat| beat.start < last.at);
                    let own = at.checked_sub(1).map(|index| &beats[index]);
                    let step = if own.is_some_and(Beat::triplet) {
                        80
                    } else {
                        30
                    };
                    if last.at >= step && before.is_none_or(|before| before + step < last.at) {
                        last.at -= step;
                        written.push(strike);
                        continue;
                    }
                    if last.at + 30 < end {
                        strike.at = last.at + 30;
                        written.push(strike);
                        continue;
                    }
                }
                last.sounds.append(&mut strike.sounds);
            }
            _ => written.push(strike),
        }
    }
    let mut at = 0;
    for index in 0..written.len() {
        let strike = &written[index];
        let next = written.get(index + 1).map_or(end, |next| next.at);
        writer.rest(at, strike.at);
        let gap = next - strike.at;
        let held = strike
            .sounds
            .iter()
            .map(|sound| sound.end - sound.start)
            .max()
            .unwrap_or(0);
        // A short gap before the next note is a way of playing, not a rest.
        at = if gap <= 240 || held * 2 >= gap && gap <= 960 || held + 180 >= gap {
            next
        } else {
            let index = beats.partition_point(|beat| beat.start <= strike.at + held) - 1;
            let beat = &beats[index];
            let step = if beat.triplet() { 160 } else { 240 };
            let released = beat.nearest(strike.at + held, step);
            let own = &beats[beats.partition_point(|beat| beat.start <= strike.at) - 1];
            let least = own.nearest(own.start + Tick::from(own.length), own.grid);
            if released > strike.at {
                released
            } else {
                least
            }
            .min(next)
        };
        writer.write(strike.at, at, &strike.sounds);
    }
    writer.rest(at, end);
    let mut track = track.clone();
    track.events = writer.events;
    track.tuplets = writer.tuplets.into_values().collect();
    Rounded {
        track,
        notes: writer.notes,
        first,
    }
}

impl Writer<'_> {
    /// Silence, with one rest for each empty measure.
    fn rest(&mut self, from: Tick, to: Tick) {
        let mut at = from;
        while at < to {
            let measure = self.starts.partition_point(|start| *start <= at) - 1;
            let (bar, next) = (self.starts[measure], self.starts[measure + 1]);
            if at == bar && to >= next {
                self.events.push(Event {
                    measure: measure as u32,
                    voice: 0,
                    offset_ticks: 0,
                    duration_ticks: (next - bar) as u32,
                    kind: EventKind::Rest,
                });
            } else {
                self.write(at, to.min(next), &[]);
            }
            at = next.min(to);
        }
    }
}
