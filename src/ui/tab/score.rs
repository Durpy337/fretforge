//! Interprets score data for tablature without assigning screen coordinates or fingerings.
use std::collections::{BTreeMap, HashMap};

use fretforge::{
    engraving::{
        Notation, Rhythm, grace_link,
        rounded::{self, Played},
    },
    music::{
        Articulation, EventKind, Note, Pitch, Song, Tick, Track, Tuplet, TupletRatio, WrittenValue,
    },
    notation::{Accidentals, Clef, Key},
    transport::Timeline,
};
use uuid::Uuid;

use super::{
    glow::Spans,
    symbols::{Line, Mark, Symbol, note_mark, span_mark},
};

pub(super) struct TabScore {
    pub strings: Vec<String>,
    /// Only fretted instruments are written on a staff.
    pub clef: Option<Clef>,
    /// Lowest and highest line or space to keep in reach while writing on the staff.
    pub reach: (i32, i32),
    pub measures: Vec<MeasureData>,
    pub links: Vec<Link>,
    pub spans: Spans,
    pub note_count: usize,
    pub unresolved: usize,
    /// In a rounded score, the note that stands for each recorded one.
    first: HashMap<Uuid, Uuid>,
}

/// Strings from the top row of the tablature to the bottom one.
pub(super) fn string_order(open: &[fretforge::music::Pitch]) -> Vec<usize> {
    let mut indices: Vec<_> = (0..open.len()).collect();
    indices.sort_unstable_by_key(|&index| std::cmp::Reverse((open[index], index)));
    indices
}

pub(super) struct MeasureData {
    pub start: Tick,
    pub end: Tick,
    pub beat_ticks: u32,
    pub beam_ticks: u32,
    pub meter_changed: bool,
    pub key: Key,
    /// The previous key, if it was another one.
    pub old_key: Option<Key>,
    pub initial_tempo: u32,
    /// Beats and note value of the time signature.
    pub meter: (String, String),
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

/// The written length closest to any other one.
pub(super) fn closest_value(ticks: u32) -> u32 {
    [1920, 960, 480, 240, 120, 60, 30]
        .into_iter()
        .flat_map(|base| [base, base * 3 / 2])
        .filter(|ticks| Rhythm::from_ticks(*ticks).exact)
        .min_by_key(|candidate| candidate.abs_diff(ticks))
        .unwrap_or(480)
}

impl EventData {
    pub fn grace_only(&self) -> bool {
        !self.notes.is_empty() && self.notes.iter().all(|note| note.grace)
    }
}

/// How a note looks on the staff.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum HeadShape {
    #[default]
    Plain,
    Dead,
    Harmonic,
}

pub(super) struct NoteData {
    pub id: Uuid,
    /// The note of the song that this one shows.
    pub source: Uuid,
    pub pitch: Pitch,
    pub spelling: Option<i8>,
    /// Whether a tie leads to this note.
    pub tied: bool,
    /// A tied note inside its measure. The tablature shows the tie without repeating the fret.
    pub continued: bool,
    /// Lines and spaces above the bottom line of the staff.
    pub step: Option<i32>,
    /// The accidental that is written before the note.
    pub sign: Option<i8>,
    pub shape: HeadShape,
    pub ghost: bool,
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
        Self::build(song, track, timeline, &HashMap::new())
    }

    /// Shows a recorded part in ordinary note lengths. Glow, clicks and details stay exact.
    pub fn rounded(song: &Song, track: &Track, timeline: &Timeline) -> Option<Self> {
        let rounded = rounded::round(song, track, timeline);
        let mut score = Self::build(song, &rounded.track, timeline, &rounded.notes)?;
        score.first = rounded.first;
        for measure in &mut score.measures {
            measure.readable_midi = true;
        }
        Some(score)
    }

    pub fn is_rounded(&self) -> bool {
        !self.first.is_empty()
    }

    /// The written note that stands for a note of the song.
    pub fn shown(&self, id: Uuid) -> Uuid {
        self.first.get(&id).copied().unwrap_or(id)
    }

    fn build(
        song: &Song,
        track: &Track,
        timeline: &Timeline,
        played: &HashMap<Uuid, Played>,
    ) -> Option<Self> {
        let tuning = track.instrument.tuning.as_ref();
        if tuning.is_none() && track.performance.is_none() {
            return None;
        }
        let open_strings = tuning.map_or(&[][..], |tuning| tuning.open_strings());
        let percussion = track.performance.is_some()
            && fretforge::audio::bank::Preset::for_track(track, 27).bank == 128;
        let midi_score = song.tracks.iter().any(|track| track.performance.is_some());
        let indices = string_order(open_strings);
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
        let mut lines = Vec::new();
        let mut spans = Vec::new();
        // The note whose fret stays lit while a tied note without a number sounds.
        let mut shown = HashMap::new();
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
                let beat_ticks = measure.meter.beat_ticks().unwrap_or(480);
                let estimate = track.performance.is_some();
                if let EventKind::Chord(notes) = &event.kind {
                    for note in notes {
                        let sound = played.get(&note.id).copied().unwrap_or(Played {
                            source: note.id,
                            start: onset,
                            end: onset + Tick::from(event.duration_ticks),
                        });
                        let attack = sound.source == note.id;
                        note_count += usize::from(attack);
                        spans.push((sound.start, sound.end, note.id));
                        let valid = note.fingering.filter(|f| {
                            tuning.and_then(|t| t.pitch_at(*f).ok()) == Some(note.pitch)
                        });
                        let row = valid.and_then(|f| rows.get(f.string as usize).copied());
                        unresolved += usize::from(attack && tuning.is_some() && row.is_none());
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
                        let mut shape = HeadShape::Plain;
                        let grace = grace_link(note);
                        let owner = notation
                            .owner(note.id)
                            .map_or(written, |i| notation.events[i]);
                        let tick = timeline.starts()[owner.measure] + Tick::from(owner.offset);
                        let tied = incoming
                            .get(&note.id)
                            .is_some_and(|&measure| measure != index);
                        let continued = row.is_some()
                            && incoming
                                .get(&note.id)
                                .is_some_and(|&measure| measure == index);
                        let mut fret = note.id;
                        if continued && let Some(&first) = shown.get(&note.id) {
                            fret = first;
                            spans.push((sound.start, sound.end, first));
                        }
                        if let Some(target) = note.tie_to {
                            shown.insert(target, fret);
                        }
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
                                _ if mark.symbol.line().is_some() => {
                                    if let Articulation::Trill {
                                        interval_semitones, ..
                                    } = articulation
                                        && let Some(fingering) = valid
                                    {
                                        let other = i32::from(fingering.fret)
                                            + i32::from(*interval_semitones);
                                        marks.push(Mark {
                                            suffix: format!("({other})"),
                                            ..mark.clone()
                                        });
                                    }
                                    let length = if grace.is_some() {
                                        1
                                    } else {
                                        written.duration.max(1)
                                    };
                                    lines.push(Link {
                                        start: tick,
                                        end: tick + Tick::from(length),
                                        mark,
                                        span: true,
                                        endpoints: None,
                                        descending: false,
                                    });
                                }
                                _ => marks.push(mark),
                            }
                            match articulation {
                                Articulation::DeadNote => shape = HeadShape::Dead,
                                Articulation::Harmonic { .. }
                                | Articulation::HarmonicTechnique { .. } => {
                                    shape = HeadShape::Harmonic;
                                }
                                _ => {}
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
                        if (ghost || tied || continued) && row.is_some() {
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
                        // A principal keeps its written beat when a grace note delays its attack.
                        let position = if grace.is_some() {
                            position_name(index, event.offset_ticks, beat_ticks)
                        } else {
                            position_name(index, written.offset, beat_ticks)
                        };
                        let mut description = describe(
                            note,
                            valid,
                            &position,
                            &if grace.is_some() {
                                duration_name(event.duration_ticks, None, estimate)
                            } else {
                                let member = tuplets
                                    .iter()
                                    .filter(|group| group.voice == event.voice)
                                    .find_map(|group| {
                                        group
                                            .members
                                            .iter()
                                            .find(|member| member.offset == written.offset)
                                            .map(|member| (member.value, group.ratio))
                                    });
                                duration_name(written.duration, member, estimate)
                            },
                            event.voice,
                            tuning.map(|tuning| tuning.open_strings().len()),
                        );
                        if track.performance.is_some() {
                            description.push_str(&format!("\nMIDI onset: tick {}", sound.start));
                            if !played.is_empty() {
                                let held = sound.end - sound.start;
                                description.push_str(&format!(" · {held} ticks"));
                            }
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
                            spelling: note.spelling,
                            id: note.id,
                            source: sound.source,
                            pitch: note.pitch,
                            tied: incoming.contains_key(&note.id),
                            continued,
                            step: None,
                            sign: None,
                            shape,
                            ghost,
                            label,
                            row,
                            normal_fret,
                            harmonic,
                            grace: grace.is_some(),
                            marks,
                            description,
                            onset: sound.start,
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
                meter: (
                    measure.meter.beats.to_string(),
                    measure.meter.denominator.to_string(),
                ),
                section: measure.section.clone(),
                key: measure.key,
                old_key: match index.checked_sub(1) {
                    Some(before) => Some(song.measures[before].key),
                    None => Some(Key::default()),
                }
                .filter(|old| old.sharps != measure.key.sharps),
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

        let clef = tuning.filter(|_| !percussion).map(Clef::for_tuning);
        if let Some(clef) = clef {
            for measure in &mut measures {
                write_staff(measure, clef);
            }
        }
        let reach = tuning.zip(clef).map_or((0, 8), |(tuning, clef)| {
            let open = || tuning.open_strings().iter().map(|pitch| pitch.0);
            let step = |pitch| clef.step(Key::default().name(Pitch(pitch)));
            // From the lowest open string to the twelfth fret of the highest one.
            let low = open().min().map_or(0, step);
            let high = open().max().map_or(8, |pitch| step(pitch + 12));
            (low.clamp(-14, 0), high.clamp(8, 16))
        });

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
        lines.extend(track.articulation_spans.iter().map(|span| Link {
            start: span.start_tick,
            end: span.end_tick,
            mark: span_mark(&span.technique),
            span: true,
            endpoints: None,
            descending: false,
        }));
        links.extend(join_lines(lines));
        links.sort_by_key(|link| (link.start, link.end));
        Some(Self {
            strings,
            clef,
            reach,
            measures,
            links,
            spans: Spans::new(spans),
            note_count,
            unresolved,
            first: HashMap::new(),
        })
    }
}

/// Notes of a chord share one line above the music, and so do notes that follow each other.
fn join_lines(mut lines: Vec<Link>) -> Vec<Link> {
    lines.sort_by_key(|link| (link.mark.symbol as u8, link.start, link.end));
    let mut joined: Vec<Link> = Vec::with_capacity(lines.len());
    for link in lines {
        let kind = link.mark.symbol.line();
        let same = joined.iter_mut().rev().take(6).find(|last| {
            last.mark.symbol == link.mark.symbol
                && match kind {
                    // Each movement of the bar has its own shape.
                    Some(Line::Curve) => {
                        (last.start, last.end) == (link.start, link.end)
                            && last.mark.curve == link.mark.curve
                    }
                    Some(_) => link.start <= last.end,
                    None => false,
                }
        });
        let Some(last) = same else {
            joined.push(link);
            continue;
        };
        last.end = last.end.max(link.end);
        if !last.mark.detail.contains(&link.mark.detail) && last.mark.detail.lines().count() < 4 {
            last.mark.detail.push_str(&link.mark.detail);
        }
    }
    joined
}

/// Names the notes of a measure in playing order, so that accidentals are written once.
fn write_staff(measure: &mut MeasureData, clef: Clef) {
    let key = measure.key;
    let mut signs = Accidentals::new(key);
    for column in &mut measure.columns {
        let mut notes: Vec<_> = column
            .events
            .iter_mut()
            .flat_map(|e| &mut e.notes)
            .collect();
        notes.sort_by_key(|note| (!note.grace, note.onset, note.pitch));
        // Two voices on one pitch need only one sign.
        for note in notes {
            let name = key.spell(note.pitch, note.spelling);
            // Details call the note what the staff calls it.
            if let Some(rest) = note.description.strip_prefix(&note.pitch.to_string()) {
                note.description = format!("{name}{rest}");
            }
            note.step = Some(clef.step(name));
            note.sign = signs.sign(name, note.tied);
        }
    }
}

/// Beats count from 1. Offbeats use at most two decimals, such as beat 2.5.
fn position_name(measure: usize, offset: u32, beat_ticks: u32) -> String {
    let beat = 1.0 + f64::from(offset) / f64::from(beat_ticks.max(1));
    let beat = format!("{beat:.2}");
    let beat = beat.trim_end_matches('0').trim_end_matches('.');
    format!("Measure {} · Beat {beat}", measure + 1)
}

/// Names a note value. Lengths without an exact value keep their ticks.
fn duration_name(
    ticks: u32,
    tuplet: Option<(WrittenValue, TupletRatio)>,
    estimate: bool,
) -> String {
    if let Some((value, ratio)) = tuplet {
        let group = if (ratio.actual, ratio.normal) == (3, 2) {
            "triplet".into()
        } else {
            format!("{}:{} tuplet", ratio.actual, ratio.normal)
        };
        return format!("{}, {group}", value_name(value));
    }
    if let Some(value) = written_value(ticks) {
        return value_name(value);
    }
    match nearby_midi_value(ticks)
        .filter(|_| estimate)
        .and_then(written_value)
    {
        Some(value) => format!("≈ {} ({ticks} ticks)", value_name(value)),
        None => format!("{ticks} ticks"),
    }
}

/// The exact value at 480 PPQ, matching the values the engraver recognizes.
fn written_value(ticks: u32) -> Option<WrittenValue> {
    if !Rhythm::from_ticks(ticks).exact {
        return None;
    }
    (0..=7_i8).find_map(|power| {
        let base = 1920 >> power;
        [base, base * 3 / 2, base * 7 / 4]
            .iter()
            .position(|&length| length == ticks)
            .map(|dots| WrittenValue {
                power,
                dots: dots as u8,
            })
    })
}

fn value_name(value: WrittenValue) -> String {
    let base = match value.power {
        -2 => "quadruple whole".into(),
        -1 => "double whole".into(),
        0 => "whole".into(),
        1 => "half".into(),
        2 => "quarter".into(),
        3 => "eighth".into(),
        // 32nd is the only supported value that does not end in "th".
        5 => "32nd".into(),
        power => format!("{}th", 1_u32 << power.clamp(0, 8)),
    };
    let dots = match value.dots {
        0 => "",
        1 => "dotted ",
        2 => "double-dotted ",
        _ => "triple-dotted ",
    };
    let name = format!("{dots}{base} note");
    name[..1].to_uppercase() + &name[1..]
}

fn describe(
    note: &Note,
    fingering: Option<fretforge::music::Fingering>,
    position: &str,
    duration: &str,
    voice: u16,
    strings: Option<usize>,
) -> String {
    let location = fingering.map_or_else(
        || {
            if strings.is_some() {
                "Unresolved fingering".into()
            } else {
                format!("MIDI key {}", note.pitch.0)
            }
        },
        |f| {
            let string = super::practice_ui::string_number(strings.unwrap_or(0), f.string as usize);
            format!("String {string} · fret {}", f.fret)
        },
    );
    let mut text = format!(
        "{} · {location}\n{position}\n{duration} · voice {} · velocity {}",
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

#[cfg(test)]
mod detail_tests {
    use super::*;

    #[test]
    fn note_details_name_beats_and_note_values() {
        assert_eq!(position_name(2, 0, 480), "Measure 3 · Beat 1");
        assert_eq!(position_name(0, 720, 480), "Measure 1 · Beat 2.5");
        assert_eq!(position_name(0, 640, 480), "Measure 1 · Beat 2.33");
        assert_eq!(position_name(0, 4320, 480), "Measure 1 · Beat 10");
        for (ticks, name) in [
            (1920, "Whole note"),
            (720, "Dotted quarter note"),
            (840, "Double-dotted quarter note"),
            (240, "Eighth note"),
            (120, "16th note"),
            (60, "32nd note"),
            (30, "64th note"),
            (470, "470 ticks"),
        ] {
            assert_eq!(duration_name(ticks, None, false), name);
        }
        assert_eq!(duration_name(470, None, true), "≈ Quarter note (470 ticks)");
        let eighth = WrittenValue { power: 3, dots: 0 };
        let ratio = |actual, normal| TupletRatio { actual, normal };
        assert_eq!(
            duration_name(160, Some((eighth, ratio(3, 2))), false),
            "Eighth note, triplet"
        );
        assert_eq!(
            duration_name(192, Some((eighth, ratio(5, 4))), false),
            "Eighth note, 5:4 tuplet"
        );
    }
}
