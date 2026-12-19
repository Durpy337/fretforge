//! Convert rational beat boundaries, then place grace and link sounding events.
use std::collections::HashMap;

use crate::{import::NoteSource, music::*};

use super::{
    ImportError, MAX_BEATS, MAX_NOTES, Report, W, effects, malformed,
    schema::{Beat, NoteData, Revision},
};
use crate::import::rhythm::{Groups, SourceRhythm, Time};

#[derive(Default)]
pub(super) struct Budget {
    beats: usize,
    notes: usize,
}

#[derive(Clone, Copy)]
pub(super) struct TrackInput<'a> {
    pub index: usize,
    pub starts: &'a [Tick],
    pub carrier: Option<&'a Tuning>,
    pub percussion: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Grace {
    Before,
    On,
}

struct Slot<'a> {
    measure: usize,
    beat_index: usize,
    beat: Option<&'a Beat>,
    written_offset: u32,
    written_length: u32,
    rhythm: Option<SourceRhythm>,
    on: Tick,
    length: u32,
    grace: Option<Grace>,
    principal: Option<usize>,
    borrowed: u32,
    skipped: bool,
    unresolved: Option<std::ops::Range<usize>>,
}

impl Slot<'_> {
    fn location(&self, track: &str, voice: usize) -> String {
        format!(
            "{track} · M{} V{} beat {}",
            self.measure + 1,
            voice + 1,
            self.beat_index + 1
        )
    }

    fn end(&self) -> Tick {
        self.on + Tick::from(self.length)
    }
}

pub(super) fn has_notes(beat: &Beat) -> bool {
    !beat.rest && beat.notes.iter().any(|note| !note.rest)
}

fn written(beat: &Beat) -> Result<Option<SourceRhythm>, ImportError> {
    if beat.dots.is_some_and(|dots| dots > 3) || beat.tuplet.is_some_and(|n| n == 0 || n > 64) {
        return Err(malformed("Invalid Songsterr dotted rhythm or tuplet"));
    }
    let Some(base) = beat
        .base
        .filter(|base| base.is_power_of_two() && *base <= 256)
    else {
        return Ok(None);
    };
    let actual = beat.tuplet.unwrap_or(1);
    let power = base.trailing_zeros() as i8;
    let dots = beat.dots.unwrap_or(0);
    let normal = if actual > 1 {
        // The source fraction already includes the tuplet scale.
        let value = WrittenValue { power, dots };
        if let Some([num, den]) = beat.duration {
            let scaled = u64::from(num) * 2048 * u64::from(actual);
            let units = u64::from(den) * u64::from(value.units().unwrap());
            if units == 0 || !scaled.is_multiple_of(units) || !(1..=64).contains(&(scaled / units))
            {
                return Ok(None);
            }
            (scaled / units) as u8
        } else {
            // Use the upstream convention when only the base and count are supplied.
            1 << actual.ilog2()
        }
    } else {
        1
    };
    if actual == normal && actual > 1 {
        return Ok(None);
    }
    SourceRhythm::checked(power, i64::from(dots), i64::from(actual), i64::from(normal)).map(Some)
}

pub(super) fn duration(beat: &Beat) -> Result<Time, ImportError> {
    match beat.duration {
        Some([num, den]) if num > 0 && den > 0 && num <= 65_536 && den <= 65_536 => Ok(Time::new(
            i128::from(num) * i128::from(TICKS_PER_QUARTER * 4),
            i128::from(den),
        )),
        Some(_) => Err(malformed("Invalid Songsterr beat duration fraction")),
        None => written(beat)?
            .map(SourceRhythm::time)
            .ok_or_else(|| malformed("Songsterr beat lacks a usable duration")),
    }
}

pub(super) fn convert(
    revision: &Revision,
    track: &mut Track,
    input: TrackInput<'_>,
    budget: &mut Budget,
    report: &mut Report,
) -> Result<(), ImportError> {
    let voices = revision
        .measures
        .iter()
        .map(|bar| bar.voices.len())
        .max()
        .unwrap_or(0)
        .max(1);
    for voice in 0..voices {
        let mut slots = collect(revision, &track.name, input.starts, voice, budget, report)?;
        place_graces(&mut slots, input.starts, &track.name, voice, report);
        let placed = materialize(track, &slots, voice, input, report);
        tuplets(track, &slots, &placed, report);
        connect(track, &slots, &placed, voice, report);
    }
    resolve_overlaps(track, input.starts, report);
    Ok(())
}

fn collect<'a>(
    revision: &'a Revision,
    track: &str,
    starts: &[Tick],
    voice: usize,
    budget: &mut Budget,
    report: &mut Report,
) -> Result<Vec<Slot<'a>>, ImportError> {
    let mut slots = Vec::new();
    for (measure, bar) in revision.measures.iter().enumerate() {
        let length = (starts[measure + 1] - starts[measure]) as u32;
        let source = bar.voices.get(voice);
        let silent = bar.rest || source.is_some_and(|voice| voice.rest);
        if silent && source.is_some_and(|voice| voice.beats.iter().any(has_notes)) {
            return Err(malformed("Songsterr rest flag contradicts pitched beats"));
        }
        if silent || source.is_none_or(|voice| voice.beats.is_empty()) {
            if (silent && source.is_some()) || (voice == 0 && (bar.rest || bar.voices.is_empty())) {
                budget.beats += 1;
                if budget.beats > MAX_BEATS {
                    return Err(ImportError::Limit("120,000 Songsterr import beats"));
                }
                slots.push(Slot {
                    measure,
                    beat_index: 0,
                    beat: None,
                    written_offset: 0,
                    written_length: length,
                    rhythm: None,
                    on: starts[measure],
                    length,
                    grace: None,
                    principal: None,
                    borrowed: 0,
                    skipped: false,
                    unresolved: None,
                });
            }
            continue;
        }
        let mut cursor = Time::ZERO;
        let mut grace_cursor = Time::ZERO;
        for (beat_index, beat) in source.unwrap().beats.iter().enumerate() {
            budget.beats += 1;
            budget.notes += beat.notes.len();
            if budget.beats > MAX_BEATS || budget.notes > MAX_NOTES || beat.notes.len() > 128 {
                return Err(ImportError::Limit(
                    "120,000 Songsterr beats, 100,000 note records, or 128 chord members",
                ));
            }
            if beat.rest && beat.notes.iter().any(|note| !note.rest) {
                return Err(malformed("Songsterr rest beat contains pitched notes"));
            }
            let time = duration(beat)?;
            let grace_name = beat.grace_note.as_deref();
            let grace = match grace_name {
                Some(name) if name.eq_ignore_ascii_case("beforeBeat") => Some(Grace::Before),
                Some(name) if name.eq_ignore_ascii_case("onBeat") => Some(Grace::On),
                _ => None,
            };
            let written_offset = cursor.ticks();
            let gate = if grace_name.is_some() {
                let next = grace_cursor.add(time)?;
                let gate = next.ticks() - grace_cursor.ticks();
                grace_cursor = next;
                gate
            } else {
                cursor = cursor.add(time)?;
                grace_cursor = Time::ZERO;
                cursor.ticks() - written_offset
            };
            if gate == 0 || (grace_name.is_none() && cursor.ticks() > length) || gate > 32_000 {
                return Err(malformed(format!(
                    "Invalid Songsterr beat timing in {track} · M{} V{}",
                    measure + 1,
                    voice + 1
                )));
            }
            if time.den != 1 {
                report.warn(
                    W::Timing,
                    "Songsterr fractions are rounded at cumulative boundaries on the 480 PPQ grid.",
                );
            }
            let rhythm = written(beat)?.filter(|rhythm| rhythm.time() == time);
            if (beat.tuplet.is_some_and(|n| n > 1) && rhythm.is_none())
                || (beat.base.is_some() && rhythm.is_none() && grace_name.is_none())
            {
                report.warn_at(W::Timing, "Songsterr written rhythm metadata and beat fraction differ. The authored fraction takes precedence.", || format!("{track} · M{} V{} beat {}", measure + 1, voice + 1, beat_index + 1));
            }
            let skipped = grace_name.is_some() && grace.is_none();
            if skipped {
                report.warn_at(
                    W::Technique,
                    "Unknown Songsterr grace placement. The ornament was omitted.",
                    || {
                        format!(
                            "{track} · M{} V{} beat {}",
                            measure + 1,
                            voice + 1,
                            beat_index + 1
                        )
                    },
                );
            }
            slots.push(Slot {
                measure,
                beat_index,
                beat: Some(beat),
                written_offset,
                written_length: if grace_name.is_some() { 0 } else { gate },
                rhythm,
                on: starts[measure] + Tick::from(written_offset),
                length: gate,
                grace,
                principal: None,
                borrowed: 0,
                skipped,
                unresolved: None,
            });
        }
    }
    Ok(slots)
}

fn place_graces(
    slots: &mut [Slot<'_>],
    starts: &[Tick],
    name: &str,
    voice: usize,
    report: &mut Report,
) {
    let mut index = 0;
    while index < slots.len() {
        let Some(grace) = slots[index].grace else {
            index += 1;
            continue;
        };
        let first = index;
        while index < slots.len() && slots[index].grace.is_some() {
            index += 1;
        }
        let range = first..index;
        if !place_group(slots, range.clone(), grace, starts) {
            report.warn_at(W::Technique, "Songsterr grace placement lacks safe space or a matching principal beat. The ornament is retained as metadata when possible.", || slots[first].location(name, voice));
            for slot in &mut slots[range.clone()] {
                slot.skipped = true;
            }
            if let Some(principal) = slots.get_mut(index) {
                principal.unresolved = Some(range);
            }
        } else if grace == Grace::Before && slots[first].on < starts[slots[index].measure] {
            report.warn_at(W::Timing, "Songsterr before-beat grace sounds in the preceding bar. Playback jumps directly to its principal measure omit the lead-in.", || slots[first].location(name, voice));
        }
    }
}

fn place_group(
    slots: &mut [Slot<'_>],
    range: std::ops::Range<usize>,
    grace: Grace,
    starts: &[Tick],
) -> bool {
    let Some(principal) = slots.get(range.end) else {
        return false;
    };
    if principal.skipped
        || principal.on != slots[range.start].on
        || !principal.beat.is_some_and(has_notes)
        || slots[range.clone()]
            .iter()
            .any(|slot| slot.grace != Some(grace) || !slot.beat.is_some_and(has_notes))
        || principal
            .beat
            .is_some_and(|beat| beat.notes.iter().any(|note| note.tie))
    {
        return false;
    }
    let length = slots[range.clone()]
        .iter()
        .map(|slot| slot.length)
        .sum::<u32>();
    let previous_index = range
        .start
        .checked_sub(1)
        .filter(|&index| !slots[index].skipped);
    let principal_on = principal.on;
    let (start, borrow, previous_end) = match grace {
        Grace::On if length < principal.length => (principal_on, length, principal_on),
        Grace::Before => {
            let Some(start) = principal_on.checked_sub(Tick::from(length)) else {
                return false;
            };
            let previous_end = previous_index.map_or(start, |index| slots[index].end());
            let overlap = previous_end.saturating_sub(start);
            if previous_index.is_some_and(|index| {
                overlap >= Tick::from(slots[index].length)
                    || (overlap > 0
                        && slots[index]
                            .beat
                            .is_some_and(|beat| beat.notes.iter().any(|note| note.tie)))
            }) {
                return false;
            }
            (start, overlap as u32, previous_end)
        }
        Grace::On => return false,
    };
    let mut on = start;
    for slot in &slots[range.clone()] {
        let end = on + Tick::from(slot.length);
        let measure = starts.partition_point(|&tick| tick <= on) - 1;
        if end > starts[measure + 1] {
            return false;
        }
        on = end;
    }
    if grace == Grace::On {
        slots[range.end].on += Tick::from(borrow);
        slots[range.end].length -= borrow;
    } else if let Some(previous) = previous_index {
        slots[previous].length -= borrow;
    }
    let mut on = start;
    for slot in &mut slots[range.clone()] {
        slot.on = on;
        slot.principal = Some(range.end);
        slot.borrowed = if grace == Grace::On {
            slot.length
        } else {
            (previous_end.saturating_sub(on) as u32).min(slot.length)
        };
        on += Tick::from(slot.length);
    }
    true
}

struct Placed<'a> {
    event: usize,
    sources: Vec<&'a NoteData>,
}

fn materialize<'a>(
    track: &mut Track,
    slots: &[Slot<'a>],
    voice: usize,
    input: TrackInput<'_>,
    report: &mut Report,
) -> Vec<Option<Placed<'a>>> {
    let mut placed = Vec::with_capacity(slots.len());
    for slot in slots {
        if slot.skipped {
            placed.push(None);
            continue;
        }
        let measure = input.starts.partition_point(|&tick| tick <= slot.on) - 1;
        let mut sources = Vec::new();
        let mut notes = Vec::new();
        let location = slot.location(&track.name, voice);
        if let Some(beat) = slot.beat.filter(|beat| has_notes(beat)) {
            for (note_index, source) in beat.notes.iter().enumerate().filter(|(_, note)| !note.rest)
            {
                let Some((pitch, fingering)) = pitch(
                    source,
                    input,
                    track.instrument.tuning.is_some(),
                    &location,
                    report,
                ) else {
                    continue;
                };
                let mut note = effects::note(
                    source,
                    beat,
                    pitch,
                    fingering,
                    slot.length,
                    &location,
                    report,
                );
                if notes.is_empty()
                    && let Some(group) = &slot.unresolved
                {
                    let ornaments = slots[group.clone()].iter().take(16).filter_map(|slot| slot.beat).map(|beat| {
                        serde_json::json!({"placement": beat.grace_note, "duration": beat.duration,
                            "notes": beat.notes.iter().take(16).map(|note| [note.fret.map(i32::from), note.string.map(i32::from), note.midi_pitch.map(i32::from)]).collect::<Vec<_>>()})
                    }).collect::<Vec<_>>();
                    effects::retain(
                        &mut note,
                        "grace group",
                        serde_json::json!(ornaments),
                        "No safe sounding placement.",
                    );
                }
                report.note_sources.push(NoteSource {
                    track: input.index,
                    measure: slot.measure,
                    voice: voice as u16,
                    beat: slot.beat_index as i32,
                    rhythm: beat.base.map_or(-1, i32::from),
                    note: note_index as i32,
                    native: note.id,
                    written_offset: slot.written_offset,
                    written_duration: slot.written_length,
                    fret: source.fret.map(i32::from),
                    string: source.string.map(i32::from),
                    midi: source.midi_pitch.map(i32::from),
                    velocity: effects::authored_velocity(
                        source.velocity.as_ref().or(beat.velocity.as_ref()),
                    ),
                    slide_flags: None,
                    tie_in: source.tie,
                    tie_out: false,
                    hammer_origin: source.hp,
                });
                notes.push(note);
                sources.push(source);
                report.notes += 1;
            }
        }
        let event = Event {
            measure: measure as u32,
            voice: voice as u16,
            offset_ticks: (slot.on - input.starts[measure]) as u32,
            duration_ticks: slot.length,
            kind: if notes.is_empty() {
                EventKind::Rest
            } else {
                EventKind::Chord(notes)
            },
        };
        placed.push(Some(Placed {
            event: track.events.len(),
            sources,
        }));
        track.events.push(event);
    }
    placed
}

fn pitch(
    source: &NoteData,
    input: TrackInput<'_>,
    fretted: bool,
    location: &str,
    report: &mut Report,
) -> Option<(Pitch, Option<Fingering>)> {
    let carrier = input.carrier;
    let fingering =
        carrier
            .zip(source.string)
            .zip(source.fret)
            .and_then(|((tuning, string), fret)| {
                Some(Fingering {
                    string: tuning
                        .open_strings()
                        .len()
                        .checked_sub(usize::from(string) + 1)? as u32,
                    fret: u16::try_from(fret).ok()?,
                })
            });
    let from_string = carrier
        .zip(fingering)
        .and_then(|(tuning, fingering)| tuning.pitch_at(fingering).ok());
    let authored = source
        .midi_pitch
        .or(if input.percussion { source.fret } else { None });
    let pitch = match authored {
        Some(pitch) if (0..=127).contains(&pitch) => Pitch(pitch),
        None if !input.percussion => match from_string.filter(|pitch| (0..=127).contains(&pitch.0))
        {
            Some(pitch) => pitch,
            None => {
                report.warn_at(W::Fingering, "A Songsterr note has no usable concert pitch or string and fret and was omitted.", || location.into());
                return None;
            }
        },
        _ => {
            report.warn_at(
                W::Fingering,
                "A Songsterr note has an invalid or missing MIDI key and was omitted.",
                || location.into(),
            );
            return None;
        }
    };
    let fingering = if fretted && from_string == Some(pitch) {
        fingering
    } else {
        None
    };
    if fretted && fingering.is_none() || from_string.is_some_and(|physical| physical != pitch) {
        report.warn_at(
            W::Fingering,
            "Songsterr concert pitch is retained without a valid matching fingering.",
            || location.into(),
        );
    }
    Some((pitch, fingering))
}

fn notes(event: &Event) -> &[Note] {
    match &event.kind {
        EventKind::Rest => &[],
        EventKind::Chord(notes) => notes,
    }
}

fn connect(
    track: &mut Track,
    slots: &[Slot<'_>],
    placed: &[Option<Placed<'_>>],
    voice: usize,
    report: &mut Report,
) {
    for (i, current) in placed
        .iter()
        .enumerate()
        .filter_map(|(index, placed)| Some((index, placed.as_ref()?)))
    {
        let slot = &slots[i];
        let location = slot.location(&track.name, voice);
        let previous = i
            .checked_sub(1)
            .filter(|&index| slots[index].end() == slot.on && slots[index].grace.is_none())
            .and_then(|index| placed[index].as_ref());
        let next = placed
            .get(i + 1)
            .and_then(Option::as_ref)
            .filter(|_| slot.end() == slots[i + 1].on);
        let principal = slot.principal.and_then(|index| placed[index].as_ref());
        let (past, rest) = track.events.split_at_mut(current.event);
        let (event, future) = rest.split_first_mut().unwrap();
        let targets = |placed: &Placed<'_>| notes(&future[placed.event - current.event - 1]);
        let EventKind::Chord(notes_here) = &mut event.kind else {
            continue;
        };
        for (note, source) in notes_here.iter_mut().zip(&current.sources) {
            if let Some(principal) = principal {
                let candidates = targets(principal);
                let same = matching(candidates, |target| same_string(note, target));
                if let Some(target) = same.or_else(|| candidates.first()) {
                    note.articulations.push(Articulation::GraceNote {
                        target: target.id,
                        timing: Some(GraceTiming {
                            on_beat: slot.grace == Some(Grace::On),
                            borrowed_ticks: slot.borrowed,
                        }),
                    });
                } else {
                    effects::problem(
                        note,
                        report,
                        &location,
                        "grace",
                        serde_json::Value::Null,
                        "The principal beat has no playable note.",
                    );
                }
            }
            if source.tie && slot.grace.is_none() {
                let candidate = previous.and_then(|previous| {
                    let EventKind::Chord(prior) = &mut past[previous.event].kind else {
                        return None;
                    };
                    let mut matches = prior.iter_mut().filter(|prior| {
                        prior.tie_to.is_none()
                            && prior.pitch == note.pitch
                            && prior.fingering.map(|f| f.string) == note.fingering.map(|f| f.string)
                    });
                    let first = matches.next()?;
                    matches.next().is_none().then_some(first)
                });
                if let Some(candidate) = candidate {
                    candidate.tie_to = Some(note.id);
                } else {
                    effects::problem(
                        note,
                        report,
                        &location,
                        "tie",
                        serde_json::Value::Null,
                        "No unique contiguous equal-pitch source in this voice.",
                    );
                }
            } else if source.tie {
                effects::problem(
                    note,
                    report,
                    &location,
                    "grace tie",
                    serde_json::Value::Null,
                    "A grace is a distinct sounding ornament.",
                );
            }
            effects::link(
                note,
                source,
                next.map(|next| (targets(next), next.sources.as_slice())),
                &location,
                report,
            );
        }
    }
}

pub(super) fn same_string(first: &Note, second: &Note) -> bool {
    first
        .fingering
        .zip(second.fingering)
        .is_some_and(|(a, b)| a.string == b.string)
}

pub(super) fn matching(notes: &[Note], filter: impl Fn(&Note) -> bool) -> Option<&Note> {
    let mut matches = notes.iter().filter(|note| filter(note));
    let target = matches.next()?;
    matches.next().is_none().then_some(target)
}

fn tuplets(
    track: &mut Track,
    slots: &[Slot<'_>],
    placed: &[Option<Placed<'_>>],
    report: &mut Report,
) {
    let mut inferred = Groups::default();
    let mut explicit: Option<Tuplet> = None;
    for (slot, placed) in slots.iter().zip(placed) {
        if slot.grace.is_some() || slot.skipped {
            continue;
        }
        let Some((placed, rhythm)) = placed
            .as_ref()
            .zip(slot.rhythm)
            .filter(|(_, rhythm)| rhythm.ratio.actual != rhythm.ratio.normal)
        else {
            inferred.finish(track, report);
            incomplete(explicit.take(), report);
            continue;
        };
        let event = track.events[placed.event].clone();
        let start = slot.beat.is_some_and(|beat| beat.tuplet_start);
        let stop = slot.beat.is_some_and(|beat| beat.tuplet_stop);
        if start {
            inferred.finish(track, report);
            incomplete(explicit.take(), report);
            explicit = Some(Tuplet {
                measure: event.measure,
                voice: event.voice,
                ratio: rhythm.ratio,
                members: Vec::new(),
            });
        }
        if let Some(group) = &mut explicit {
            if group.measure != event.measure
                || group.ratio != rhythm.ratio
                || group.members.len() >= 64
                || group
                    .bounds()
                    .is_some_and(|(_, end)| end != slot.written_offset)
            {
                incomplete(explicit.take(), report);
                continue;
            }
            group.members.push(TupletMember {
                note: notes(&event).first().map(|note| note.id),
                offset: slot.written_offset,
                duration: slot.written_length,
                value: rhythm.value,
            });
            if stop {
                let group = explicit.take().unwrap();
                if group.members.len() >= 2 {
                    track.tuplets.push(group);
                } else {
                    incomplete(Some(group), report);
                }
            }
        } else if !stop {
            inferred.visit(
                track,
                &event,
                slot.written_offset,
                slot.written_length,
                rhythm,
                report,
            );
        } else {
            inferred.finish(track, report);
            report.warn(
                W::Timing,
                "Unmatched Songsterr tuplet stop. The authored beat timing is retained.",
            );
        }
    }
    incomplete(explicit, report);
    inferred.finish(track, report);
}

fn incomplete(group: Option<Tuplet>, report: &mut Report) {
    if let Some(group) = group {
        report.warn_at(
            W::Timing,
            "Incomplete explicit Songsterr tuplet. The authored beat timing is retained.",
            || format!("M{} V{}", group.measure + 1, group.voice + 1),
        );
    }
}

fn resolve_overlaps(track: &mut Track, starts: &[Tick], report: &mut Report) {
    let mut order: Vec<_> = track
        .events
        .iter()
        .enumerate()
        .map(|(index, event)| {
            (
                starts[event.measure as usize] + Tick::from(event.offset_ticks),
                index,
            )
        })
        .collect();
    order.sort_unstable();
    let mut end_by_string = HashMap::new();
    for (start, index) in order {
        let event = &mut track.events[index];
        let end = start + Tick::from(event.duration_ticks);
        if let EventKind::Chord(notes) = &mut event.kind {
            for note in notes {
                if let Some(fingering) = note.fingering {
                    let until = end_by_string.entry(fingering.string).or_insert(0);
                    if *until > start {
                        effects::retain(
                            note,
                            "overlapping fingering",
                            serde_json::json!(fingering),
                            "Another sounding note occupies this string.",
                        );
                        note.fingering = None;
                        report.warn_at(W::Fingering, "Overlapping Songsterr notes on the same physical string keep their pitches. The conflicting fingering is retained as metadata.", || format!("{} · M{} V{}", track.name, event.measure + 1, event.voice + 1));
                    } else {
                        *until = end;
                    }
                }
            }
        }
    }
}
