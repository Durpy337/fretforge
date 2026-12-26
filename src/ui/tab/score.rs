//! Interprets score data for tablature without assigning screen coordinates or fingerings.
use std::collections::{BTreeMap, HashMap};

use fretforge::{
    engraving::{Notation, grace_link},
    music::{Articulation, EventKind, Note, Song, Tick, Track, Tuplet, WrittenValue},
    transport::Timeline,
};
use uuid::Uuid;

use super::symbols::{Mark, Symbol, note_mark, span_mark};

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
    pub beam_ticks: u32,
    pub meter_changed: bool,
    pub initial_tempo: u32,
    pub heading: String,
    pub heading_short: String,
    pub section: Option<String>,
    pub repeat_start: bool,
    pub repeat_end: Option<u8>,
    pub ending_passes: Vec<u8>,
    pub ending_left: bool,
    pub ending_right: bool,
    pub columns: Vec<ColumnData>,
    pub readable_midi: bool,
    pub voices: Vec<u16>,
    pub tuplets: Vec<Tuplet>,
}

#[derive(Default)]
pub(super) struct ColumnData {
    pub offset: u32,
    pub tempo: Option<u32>,
    pub tempo_changed: bool,
    pub events: Vec<EventData>,
}

pub(super) struct EventData {
    pub voice: u16,
    pub duration: u32,
    pub tuplet: Option<(u32, WrittenValue)>,
    pub notes: Vec<NoteData>,
}

/// Close durations can use a tentative conventional glyph. The score keeps the MIDI gate.
pub(super) fn nearby_midi_value(ticks: u32) -> Option<u32> {
    [1920, 960, 480, 240, 120, 60, 30, 15]
        .into_iter()
        .flat_map(|base| [base, base * 3 / 2, base * 7 / 4])
        .filter(|&candidate| fretforge::engraving::Rhythm::from_ticks(candidate).exact)
        .min_by_key(|&candidate| candidate.abs_diff(ticks))
        .filter(|&candidate| candidate.abs_diff(ticks) <= (candidate / 10).clamp(3, 60))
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
    pub onset: Tick,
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
        let tuning = track.instrument.tuning.as_ref();
        if tuning.is_none() && track.performance.is_none() {
            return None;
        }
        let open_strings = tuning.map_or(&[][..], |tuning| tuning.open_strings());
        let percussion = track.performance.is_some()
            && fretforge::audio::bank::Preset::for_track(track, 27).bank == 128;
        let midi_score = song.tracks.iter().any(|track| track.performance.is_some());
        let mut indices: Vec<_> = (0..open_strings.len()).collect();
        indices.sort_unstable_by_key(|&index| std::cmp::Reverse((open_strings[index], index)));
        let mut rows = vec![0; indices.len()];
        for (row, index) in indices.iter().copied().enumerate() {
            rows[index] = row;
        }
        let strings = indices
            .into_iter()
            .map(|index| open_strings[index].to_string())
            .collect();

        let notation = Notation::new(track, timeline);
        let mut attachments: Vec<BTreeMap<u32, Vec<EventData>>> =
            (0..song.measures.len()).map(|_| BTreeMap::new()).collect();
        let mut events = vec![Vec::new(); song.measures.len()];
        for (index, event) in track.events.iter().enumerate() {
            if let Some(measure) = events.get_mut(event.measure as usize) {
                measure.push((index, event));
            }
        }
        let incoming: HashMap<_, _> = track
            .events
            .iter()
            .filter_map(|event| match &event.kind {
                EventKind::Chord(notes) => Some((event.measure as usize, notes)),
                EventKind::Rest => None,
            })
            .flat_map(|(measure, notes)| {
                notes
                    .iter()
                    .filter_map(move |note| Some((note.tie_to?, measure)))
            })
            .collect();
        let mut ticks = HashMap::new();
        let mut pending = Vec::new();
        let mut note_count = 0;
        let mut unresolved = 0;
        let mut tempos = song.tempos.iter().peekable();
        let mut last_tempo = 120_000;
        let mut measures = Vec::with_capacity(song.measures.len());
        let mut groups = vec![Vec::new(); song.measures.len()];
        for group in &track.tuplets {
            if let Some(measure) = groups.get_mut(group.measure as usize) {
                measure.push(group.clone());
            }
        }
        for (index, (measure, starts)) in song
            .measures
            .iter()
            .zip(timeline.starts().windows(2))
            .enumerate()
        {
            let [start, end] = [starts[0], starts[1]];
            let mut columns = BTreeMap::<u32, ColumnData>::new();
            columns.entry(0).or_default();
            let initial_tempo = tempos
                .peek()
                .filter(|tempo| tempo.tick == start)
                .map_or(last_tempo, |tempo| tempo.milli_bpm);
            while tempos.peek().is_some_and(|tempo| tempo.tick < end) {
                if let Some(tempo) = tempos.next() {
                    let column = columns
                        .entry(tempo.tick.saturating_sub(start) as u32)
                        .or_default();
                    column.tempo = Some(tempo.milli_bpm);
                    column.tempo_changed = tempo.tick == 0 || tempo.milli_bpm != last_tempo;
                    last_tempo = tempo.milli_bpm;
                }
            }
            let mut voices = Vec::new();
            let tuplets = std::mem::take(&mut groups[index]);
            let mut membership = HashMap::new();
            for group in &tuplets {
                if let Some((start, _)) = group.bounds() {
                    for member in &group.members {
                        membership.insert((group.voice, member.offset), (start, member.value));
                    }
                }
            }
            for &(event_index, event) in &events[index] {
                let written = notation.events[event_index];
                let onset = start + Tick::from(event.offset_ticks);
                voices.push(event.voice);
                let mut data = EventData {
                    voice: event.voice,
                    duration: written.duration,
                    tuplet: membership.get(&(event.voice, written.offset)).copied(),
                    notes: Vec::new(),
                };
                if let EventKind::Chord(notes) = &event.kind {
                    for note in notes {
                        note_count += 1;
                        let valid = note.fingering.filter(|f| {
                            tuning.and_then(|t| t.pitch_at(*f).ok()) == Some(note.pitch)
                        });
                        let row = valid.and_then(|f| rows.get(f.string as usize).copied());
                        unresolved += usize::from(tuning.is_some() && row.is_none());
                        let normal_fret = valid.map(|f| f.fret.to_string());
                        let mut label = normal_fret.clone().unwrap_or_else(|| {
                            if percussion {
                                format!("MIDI {}", note.pitch.0)
                            } else if tuning.is_none() {
                                note.pitch.to_string()
                            } else {
                                format!("? {}", note.pitch)
                            }
                        });
                        let mut harmonic = false;
                        let grace = grace_link(note);
                        let owner = notation
                            .owner(note.id)
                            .map_or(written, |i| notation.events[i]);
                        let tick = timeline.starts()[owner.measure] + Tick::from(owner.offset);
                        let tied = incoming
                            .get(&note.id)
                            .is_some_and(|&measure| measure != index);
                        let ghost = note.articulations.contains(&Articulation::GhostNote);
                        let mut marks = Vec::new();
                        for articulation in &note.articulations {
                            let mark = note_mark(articulation);
                            match articulation {
                                Articulation::GraceNote { target, .. }
                                    if note.articulations.iter().any(|other| match other {
                                        Articulation::Transition { target: end, .. } => {
                                            target == end
                                        }
                                        Articulation::StringBend { .. }
                                        | Articulation::Bend { .. } => true,
                                        _ => false,
                                    }) => {}
                                Articulation::Transition { target, .. }
                                | Articulation::GraceNote { target, .. } => {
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
                        if (ghost || tied) && row.is_some() {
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
                        let mut description = describe(
                            note,
                            valid,
                            event.duration_ticks,
                            event.voice,
                            tuning.is_some(),
                        );
                        if track.performance.is_some() {
                            description.push_str(&format!("\nMIDI onset: tick {onset}"));
                        }
                        if incoming.contains_key(&note.id) {
                            description.push_str("\nTied continuation · no new attack");
                        }
                        if let Some((target, _)) = grace
                            && let Some((_, principal)) = notation.note(target)
                        {
                            let fret = principal.fingering.map_or_else(
                                || principal.pitch.to_string(),
                                |f| format!("fret {}", f.fret),
                            );
                            description.push_str(&format!(
                                "\nGrace to {fret} · written measure {}\nPlayback onset: measure {} · tick {onset}",
                                owner.measure + 1,
                                index + 1
                            ));
                        }
                        let glyph = NoteData {
                            id: note.id,
                            label,
                            row,
                            normal_fret,
                            harmonic,
                            grace: grace.is_some(),
                            marks,
                            description,
                            onset,
                        };
                        if grace.is_some() {
                            attachments[owner.measure]
                                .entry(owner.offset)
                                .or_default()
                                .push(EventData {
                                    voice: event.voice,
                                    duration: event.duration_ticks,
                                    tuplet: None,
                                    notes: vec![glyph],
                                });
                        } else {
                            data.notes.push(glyph);
                        }
                    }
                }
                if !data.notes.is_empty() || matches!(event.kind, EventKind::Rest) {
                    columns.entry(written.offset).or_default().events.push(data);
                }
            }
            voices.sort_unstable();
            voices.dedup();
            let details = format!(
                "{}{}{}",
                measure
                    .section
                    .as_ref()
                    .map_or_else(String::new, |s| format!("   {s}")),
                measure
                    .repeat_end
                    .filter(|&count| count > 2)
                    .map_or_else(String::new, |count| format!("   x{count}")),
                if measure.length_ticks.is_some() {
                    if index == 0 && !midi_score {
                        "   Pickup"
                    } else {
                        "   Partial"
                    }
                } else {
                    ""
                }
            );
            let heading_short = format!("{}{details}", index + 1);
            let heading = format!(
                "{}   {}/{}{details}",
                index + 1,
                measure.meter.beats,
                measure.meter.denominator
            );
            measures.push(MeasureData {
                start,
                end,
                beat_ticks: measure.meter.beat_ticks().unwrap_or(480),
                heading,
                heading_short,
                section: measure.section.clone(),
                meter_changed: index == 0 || song.measures[index - 1].meter != measure.meter,
                beam_ticks: measure.meter.beat_ticks().unwrap_or(480)
                    * if measure.meter.denominator >= 8
                        && measure.meter.beats >= 6
                        && measure.meter.beats.is_multiple_of(3)
                    {
                        3
                    } else {
                        1
                    },
                initial_tempo,
                repeat_start: measure.repeat_start,
                repeat_end: measure.repeat_end,
                ending_passes: measure.ending_passes.clone(),
                ending_left: index == 0
                    || measure.repeat_start
                    || song.measures[index - 1].repeat_end.is_some()
                    || song.measures[index - 1].ending_passes != measure.ending_passes,
                ending_right: measure.repeat_end.is_some()
                    || song.measures.get(index + 1).is_none_or(|next| {
                        next.repeat_start || next.ending_passes != measure.ending_passes
                    }),
                columns: columns
                    .into_iter()
                    .map(|(offset, mut column)| {
                        column.offset = offset;
                        column.events.sort_by_key(|event| event.voice);
                        column
                    })
                    .collect(),
                readable_midi: false,
                voices,
                tuplets,
            });
        }

        for (measure, attached) in measures.iter_mut().zip(attachments) {
            let mut columns: BTreeMap<_, _> = std::mem::take(&mut measure.columns)
                .into_iter()
                .map(|column| (column.offset, column))
                .collect();
            for (offset, mut ornaments) in attached {
                let column = columns.entry(offset).or_insert_with(|| ColumnData {
                    offset,
                    ..Default::default()
                });
                ornaments.sort_by_key(|event| event.notes[0].onset);
                column.events.extend(ornaments);
            }
            measure.columns = columns.into_values().collect();
        }

        let mut links: Vec<_> = pending
            .into_iter()
            .filter_map(|(start, pitch, source, id, mark)| {
                let (end, next_pitch) = ticks.get(&id).copied()?;
                (start <= end).then_some(Link {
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
        Some(Self {
            strings,
            measures,
            links,
            note_count,
            unresolved,
        })
    }

    pub fn use_readable_midi(&mut self) {
        for measure in &mut self.measures {
            measure.readable_midi = true;
            let mut grouped: Vec<ColumnData> = Vec::with_capacity(measure.columns.len());
            for mut column in std::mem::take(&mut measure.columns) {
                if let Some(previous) = grouped.last_mut()
                    && can_group(previous, &column, measure.beat_ticks)
                {
                    previous.events.append(&mut column.events);
                } else {
                    grouped.push(column);
                }
            }
            measure.columns = grouped;
        }
    }
}

fn can_group(a: &ColumnData, b: &ColumnData, beat: u32) -> bool {
    let delay = b.offset - a.offset;
    if delay > 20
        || a.offset / beat != b.offset / beat
        || b.tempo.is_some()
        || a.events.is_empty()
        || b.events.is_empty()
        || a.events.iter().any(|e| e.duration <= delay)
        || a.events
            .iter()
            .chain(&b.events)
            .any(|e| e.notes.is_empty() || e.tuplet.is_some() || e.grace_only())
    {
        return false;
    }
    let left = a.events.iter().flat_map(|e| &e.notes);
    let right = b.events.iter().flat_map(|e| &e.notes);
    if left.clone().take(17).count() + right.clone().take(17).count() > 16 {
        return false;
    }
    left.clone().all(|old| {
        right.clone().all(|new| match (old.row, new.row) {
            (Some(a), Some(b)) => a != b,
            _ => old.label != new.label,
        })
    })
}

fn describe(
    note: &Note,
    fingering: Option<fretforge::music::Fingering>,
    duration: u32,
    voice: u16,
    fretted: bool,
) -> String {
    let location = fingering.map_or_else(
        || {
            if fretted {
                "Unresolved fingering".into()
            } else {
                format!("MIDI key {}", note.pitch.0)
            }
        },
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
