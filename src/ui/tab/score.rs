//! Interprets score data for tablature without assigning screen coordinates or fingerings.
use std::collections::{BTreeMap, HashMap};

use fretforge::{
    music::{Articulation, EventKind, Note, Song, Tick, Track},
    transport::Timeline,
};
use uuid::Uuid;

use super::{
    layout::Rhythm,
    symbols::{Mark, Symbol, note_mark, span_mark},
};

pub(super) struct TabScore {
    pub strings: Vec<String>,
    pub measures: Vec<MeasureData>,
    pub links: Vec<Link>,
    pub note_count: usize,
    pub unresolved: usize,
}

pub(super) struct MeasureData {
    pub start: Tick,
    pub end: Tick,
    pub beat_ticks: u32,
    pub heading: String,
    pub repeat_start: bool,
    pub repeat_end: Option<u8>,
    pub columns: Vec<ColumnData>,
    pub voices: Vec<u16>,
}

#[derive(Default)]
pub(super) struct ColumnData {
    pub offset: u32,
    pub tempo: Option<u32>,
    pub events: Vec<EventData>,
}

pub(super) struct EventData {
    pub voice: u16,
    pub duration: u32,
    pub notes: Vec<NoteData>,
}

impl EventData {
    pub fn grace_only(&self) -> bool {
        !self.notes.is_empty() && self.notes.iter().all(|note| note.grace)
    }
}

pub(super) struct NoteData {
    pub id: Uuid,
    pub label: String,
    pub row: Option<usize>,
    pub normal_fret: Option<String>,
    pub description: String,
    pub marks: Vec<Mark>,
    pub harmonic: bool,
    pub grace: bool,
}

pub(super) struct Link {
    pub start: Tick,
    pub end: Tick,
    pub mark: Mark,
    pub span: bool,
    pub endpoints: Option<(Uuid, Uuid)>,
    /// Slides descend when the destination is lower. Both endpoints remain on the score clock.
    pub descending: bool,
}

impl TabScore {
    pub fn new(song: &Song, track: &Track, timeline: &Timeline) -> Option<Self> {
        let tuning = track.instrument.tuning.as_ref()?;
        let mut indices: Vec<_> = (0..tuning.open_strings().len()).collect();
        indices.sort_unstable_by_key(|&index| {
            std::cmp::Reverse((tuning.open_strings()[index], index))
        });
        let mut rows = vec![0; indices.len()];
        for (row, index) in indices.iter().copied().enumerate() {
            rows[index] = row;
        }
        let strings = indices
            .into_iter()
            .map(|index| tuning.open_strings()[index].to_string())
            .collect();

        let mut events = vec![Vec::new(); song.measures.len()];
        for event in &track.events {
            if let Some(measure) = events.get_mut(event.measure as usize) {
                measure.push(event);
            }
        }
        let mut ticks = HashMap::new();
        let mut pending = Vec::new();
        let mut note_count = 0;
        let mut unresolved = 0;
        let mut tempos = song.tempos.iter().peekable();
        let mut measures = Vec::with_capacity(song.measures.len());
        for (index, (measure, starts)) in song
            .measures
            .iter()
            .zip(timeline.starts().windows(2))
            .enumerate()
        {
            let [start, end] = [starts[0], starts[1]];
            let mut columns = BTreeMap::<u32, ColumnData>::new();
            columns.entry(0).or_default();
            while tempos.peek().is_some_and(|tempo| tempo.tick < end) {
                if let Some(tempo) = tempos.next() {
                    columns
                        .entry(tempo.tick.saturating_sub(start) as u32)
                        .or_default()
                        .tempo = Some(tempo.milli_bpm);
                }
            }
            let mut voices = Vec::new();
            for event in &events[index] {
                let tick = start + Tick::from(event.offset_ticks);
                voices.push(event.voice);
                let mut data = EventData {
                    voice: event.voice,
                    duration: event.duration_ticks,
                    notes: Vec::new(),
                };
                if let EventKind::Chord(notes) = &event.kind {
                    for note in notes {
                        note_count += 1;
                        let valid = note
                            .fingering
                            .filter(|f| tuning.pitch_at(*f).ok() == Some(note.pitch));
                        let row = valid.and_then(|f| rows.get(f.string as usize).copied());
                        unresolved += usize::from(row.is_none());
                        let normal_fret = valid.map(|f| f.fret.to_string());
                        let mut label = normal_fret
                            .clone()
                            .unwrap_or_else(|| format!("? {}", note.pitch));
                        let mut harmonic = false;
                        let grace = note
                            .articulations
                            .iter()
                            .any(|mark| matches!(mark, Articulation::GraceNote { .. }));
                        let ghost = note.articulations.contains(&Articulation::GhostNote);
                        let mut marks = Vec::new();
                        for articulation in &note.articulations {
                            let mark = note_mark(articulation);
                            match articulation {
                                Articulation::GraceNote { target } if note.articulations.iter().any(|other|
                                    matches!(other, Articulation::Transition { target: end, .. } if target == end)) => {}
                                Articulation::Transition { target, .. } | Articulation::GraceNote { target } => {
                                    pending.push((tick, note.pitch, note.id, *target, mark));
                                }
                                _ => marks.push(mark),
                            }
                            if row.is_some() {
                                match articulation {
                                    Articulation::DeadNote => label = "x".into(),
                                    Articulation::Harmonic { .. }
                                    | Articulation::HarmonicTechnique { .. } => harmonic = true,
                                    _ => {}
                                }
                            }
                        }
                        if ghost && row.is_some() {
                            label = format!("({label})");
                        }
                        if let Some(target) = note.tie_to {
                            pending.push((
                                tick,
                                note.pitch,
                                note.id,
                                target,
                                Mark::new(Symbol::Tie),
                            ));
                        }
                        ticks.insert(note.id, (tick, note.pitch));
                        data.notes.push(NoteData {
                            id: note.id,
                            label,
                            row,
                            normal_fret,
                            harmonic,
                            grace,
                            description: describe(note, valid, event.duration_ticks, event.voice),
                            marks,
                        });
                    }
                }
                columns
                    .entry(event.offset_ticks)
                    .or_default()
                    .events
                    .push(data);
            }
            voices.sort_unstable();
            voices.dedup();
            let heading = format!(
                "{}   {}/{}{}{}",
                index + 1,
                measure.meter.beats,
                measure.meter.denominator,
                measure
                    .section
                    .as_ref()
                    .map_or_else(String::new, |s| format!("   {s}")),
                measure
                    .repeat_end
                    .filter(|&count| count > 2)
                    .map_or_else(String::new, |count| format!("   x{count}"))
            );
            measures.push(MeasureData {
                start,
                end,
                beat_ticks: measure.meter.beat_ticks().unwrap_or(480),
                heading,
                repeat_start: measure.repeat_start,
                repeat_end: measure.repeat_end,
                columns: columns
                    .into_iter()
                    .map(|(offset, mut column)| {
                        column.offset = offset;
                        column.events.sort_by_key(|event| event.voice);
                        column
                    })
                    .collect(),
                voices,
            });
        }

        let mut links: Vec<_> = pending
            .into_iter()
            .filter_map(|(start, pitch, source, id, mark)| {
                let (end, next_pitch) = ticks.get(&id).copied()?;
                (start < end).then_some(Link {
                    start,
                    end,
                    mark,
                    span: false,
                    endpoints: Some((source, id)),
                    descending: next_pitch < pitch,
                })
            })
            .collect();
        links.extend(track.articulation_spans.iter().map(|span| Link {
            start: span.start_tick,
            end: span.end_tick,
            mark: span_mark(&span.technique),
            span: true,
            endpoints: None,
            descending: false,
        }));
        links.sort_by_key(|link| (link.start, link.end));
        for measure in &mut measures {
            recover_grace_rhythm(&mut measure.columns);
        }
        Some(Self {
            strings,
            measures,
            links,
            note_count,
            unresolved,
        })
    }
}

/// A timed grace can borrow part of a written beat. When joining its slot
/// to the preceding event recovers a conventional rhythm, engrave that
/// rhythm while retaining the actual playback timing in note tooltips.
fn recover_grace_rhythm(columns: &mut [ColumnData]) {
    let mut previous = HashMap::<u16, (usize, usize)>::new();
    for index in 0..columns.len() {
        let (before, current) = columns.split_at_mut(index);
        let column = &current[0];
        for (event_index, event) in column.events.iter().enumerate() {
            if let Some((prior_column, prior_event)) =
                previous.insert(event.voice, (index, event_index))
                && event.grace_only()
                && prior_column < index
            {
                let prior = &mut before[prior_column];
                let beat = &mut prior.events[prior_event];
                let combined = beat.duration + event.duration;
                if !beat.grace_only()
                    && prior.offset + beat.duration == column.offset
                    && !Rhythm::from_ticks(beat.duration).exact
                    && Rhythm::from_ticks(combined).exact
                {
                    beat.duration = combined;
                }
            }
        }
    }
}

fn describe(
    note: &Note,
    fingering: Option<fretforge::music::Fingering>,
    duration: u32,
    voice: u16,
) -> String {
    let location = fingering.map_or_else(
        || "Unresolved fingering".into(),
        |f| format!("String {} · fret {}", f.string + 1, f.fret),
    );
    let mut text = format!(
        "{} · {location}\n{duration} ticks · voice {} · velocity {}",
        note.pitch,
        u32::from(voice) + 1,
        note.velocity
    );
    for articulation in &note.articulations {
        text.push('\n');
        let mark = note_mark(articulation);
        text.push_str(mark.symbol.info().1);
        text.push_str(&mark.detail);
    }
    if note.tie_to.is_some() {
        text.push_str("\nTie to next linked note");
    }
    text
}
