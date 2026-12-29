//! Resolve written beats before applying the sounding slots of grace groups.
use std::collections::HashMap;

use uuid::Uuid;

use super::{
    Beat, Graph, MAX_NOTES, MAX_VOICES, instrument,
    technique::{self, Links},
    xml,
};
use crate::{
    import::{
        Format, ImportError, NoteSource, Report, WarningKind as W, malformed,
        rhythm::{Groups, SourceRhythm, Time},
    },
    music::{
        Articulation as A, Event, EventKind, GraceTiming, Note, Tick, Track,
        TransitionTechnique as T,
    },
};

const MAX_EVENTS: usize = 200_000;
const MAX_EFFECTS: usize = 240_000;

#[derive(Default)]
pub(super) struct Work {
    events: usize,
    notes: usize,
    effects: usize,
}

pub(super) struct TrackInput<'a> {
    pub route: instrument::Route,
    pub drum_map: &'a [Option<i16>],
    pub index: usize,
    pub bars: &'a [i32],
    pub graph: &'a Graph<'a>,
    pub extras: &'a xml::Extras,
    pub starts: &'a [Tick],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Grace {
    Before,
    On,
    Unknown,
}

struct Slot<'a> {
    beat: &'a Beat<'a>,
    measure: usize,
    offset: u32,
    duration: u32,
    rhythm: SourceRhythm,
    groupable: bool,
    on: Tick,
    length: u32,
    velocity: u8,
    grace: Option<Grace>,
    borrowed: u32,
    principal: Option<usize>,
    unresolved: Vec<i32>,
}

impl Slot<'_> {
    fn context(&self, track: &str, voice: usize) -> String {
        format!(
            "{track} · M{} V{} · GPIF beat {}",
            self.measure + 1,
            voice + 1,
            self.beat.source.id
        )
    }
}

pub(super) fn convert_track(
    track: &mut Track,
    input: TrackInput<'_>,
    work: &mut Work,
    report: &mut Report,
) -> Result<(), ImportError> {
    let TrackInput {
        bars,
        graph,
        starts,
        ..
    } = input;
    let mut lanes: [Vec<Slot<'_>>; MAX_VOICES] = std::array::from_fn(|_| Vec::new());
    let mut velocity = [95; MAX_VOICES];
    for (measure, &bar) in bars.iter().enumerate() {
        let Some(voices) = graph.bars.get(&bar) else {
            continue;
        };
        let bar_ticks = (starts[measure + 1] - starts[measure]) as u32;
        for (voice, &id) in voices.iter().enumerate() {
            let Some(beats) = graph.voices.get(&id) else {
                continue;
            };
            let mut clock = Time::ZERO;
            for &beat_id in beats {
                work.events += 1;
                if work.events > MAX_EVENTS {
                    return Err(ImportError::Limit("200,000 expanded GPIF events"));
                }
                let beat = &graph.beats[&beat_id];
                work.notes += beat.notes.len();
                if work.notes > MAX_NOTES {
                    return Err(ImportError::Limit("100,000 expanded GPIF notes"));
                }
                let grace = beat
                    .source
                    .grace_notes
                    .as_deref()
                    .filter(|s| !matches!(*s, "None" | ""))
                    .map(|s| match s {
                        "OnBeat" => Grace::On,
                        "BeforeBeat" => Grace::Before,
                        _ => Grace::Unknown,
                    });
                let offset = clock.ticks();
                let source_rhythm = SourceRhythm::gpif(beat.rhythm)?;
                let mut rhythm = source_rhythm.time();
                if grace.is_none()
                    && beat.notes.is_empty()
                    && beats.len() == 1
                    && beat.rhythm.note_value == "Whole"
                {
                    rhythm = Time::new(i128::from(bar_ticks), 1);
                }
                let duration = if grace.is_some() {
                    rhythm.ticks()
                } else {
                    clock = clock.add(rhythm)?;
                    if clock.ticks() > bar_ticks || clock.ticks() == offset {
                        return Err(malformed(format!(
                            "GPIF beat {beat_id} is unrepresentable within M{} V{}",
                            measure + 1,
                            voice + 1
                        )));
                    }
                    clock.ticks() - offset
                };
                let location = || {
                    format!(
                        "{} · M{} V{} beat {beat_id}",
                        track.name,
                        measure + 1,
                        voice + 1
                    )
                };
                if rhythm.den != 1 || clock.den != 1 {
                    report.warn_at(
                        W::Timing,
                        "Fractional GPIF beats use rounded cumulative boundaries at 480 PPQ.",
                        location,
                    );
                }
                let nested = input.extras.secondary_tuplets.get(&beat.rhythm.id);
                if let Some(nested) = nested {
                    report.warn_at(W::Timing, "Secondary tuplet is unsupported. Primary rhythm timing is retained without a bracket.", || format!("{} · rhythm {} · secondary {:?}:{:?}", location(), beat.rhythm.id, nested.actual, nested.normal));
                }
                if let Some(dynamic) = &beat.source.dynamic {
                    match dynamic.trim().to_ascii_uppercase().as_str() {
                        "PPP" => velocity[voice] = 15,
                        "PP" => velocity[voice] = 31,
                        "P" => velocity[voice] = 47,
                        "MP" => velocity[voice] = 63,
                        "MF" => velocity[voice] = 79,
                        "F" => velocity[voice] = 95,
                        "FF" => velocity[voice] = 111,
                        "FFF" => velocity[voice] = 127,
                        _ => report.warn_at(
                            W::Metadata,
                            "Unknown GPIF beat dynamic. The previous dynamic is used.",
                            location,
                        ),
                    }
                }
                if beat.source.chord.is_some()
                    || beat.source.lyrics.is_some()
                    || beat.source.free_text.is_some()
                {
                    report.warn_at(W::Metadata, "Beat text, lyrics and chord diagram labels are unavailable in the native score.", location);
                }
                lanes[voice].push(Slot {
                    beat,
                    measure,
                    offset,
                    duration,
                    rhythm: source_rhythm,
                    groupable: nested.is_none(),
                    on: starts[measure] + Tick::from(offset),
                    length: if grace.is_some() { 0 } else { duration },
                    velocity: velocity[voice],
                    grace,
                    borrowed: 0,
                    principal: None,
                    unresolved: Vec::new(),
                });
            }
        }
    }
    for (voice, slots) in lanes.iter_mut().enumerate() {
        place_graces(slots, starts, &track.name, voice, report);
        materialize(track, &input, voice, slots, work, report)?;
    }
    track
        .events
        .sort_by_key(|event| (event.measure, event.offset_ticks, event.voice));
    let mut string_ends = HashMap::new();
    for event in &mut track.events {
        let on = starts[event.measure as usize] + Tick::from(event.offset_ticks);
        if let EventKind::Chord(notes) = &mut event.kind {
            for note in notes {
                if let Some(fingering) = note.fingering {
                    let end = string_ends.entry(fingering.string).or_insert(0);
                    if *end > on {
                        note.fingering = None;
                        report.warn_at(W::Fingering, "Overlapping source fingerings on one physical string. The later pitch is retained without a fingering.",
                            || format!("{} · M{} V{} · note {}", track.name, event.measure + 1, event.voice + 1, note.id));
                    } else {
                        *end = on + Tick::from(event.duration_ticks);
                    }
                }
            }
        }
    }
    Ok(())
}

fn place_graces(
    slots: &mut [Slot<'_>],
    starts: &[Tick],
    name: &str,
    voice: usize,
    report: &mut Report,
) {
    let mut preceding = None;
    let mut begin = None;
    for index in 0..slots.len() {
        if slots[index].grace.is_some() {
            begin.get_or_insert(index);
            continue;
        }
        if let Some(first) = begin.take() {
            let (past, rest) = slots.split_at_mut(first);
            let (graces, rest) = rest.split_at_mut(index - first);
            let principal = &mut rest[0];
            if place_group(
                graces,
                principal,
                preceding.map(|i| &mut past[i]),
                index,
                starts,
            ) {
                report.warn_at(W::Timing, "GPIF ornaments use inferred short gates and preserve their principal's written beat.", || principal.context(name, voice));
            } else {
                principal
                    .unresolved
                    .extend(graces.iter().map(|g| g.beat.source.id));
                report.warn_at(W::Timing, "A grace group has no safe sounding slot. Its source beat references are retained as FX.", || principal.context(name, voice));
            }
        }
        preceding = Some(index);
    }
    if let Some(first) = begin {
        report.warn_at(
            W::Reference,
            "Trailing GPIF grace group has no principal beat in its voice.",
            || slots[first].context(name, voice),
        );
    }
}

fn place_group(
    graces: &mut [Slot<'_>],
    principal: &mut Slot<'_>,
    previous: Option<&mut Slot<'_>>,
    index: usize,
    starts: &[Tick],
) -> bool {
    let kind = graces[0].grace.unwrap();
    if kind == Grace::Unknown
        || graces.len() > 8
        || principal.beat.notes.is_empty()
        || graces
            .iter()
            .any(|g| g.grace != Some(kind) || g.beat.notes.is_empty())
    {
        return false;
    }
    let gates: Vec<u32> = graces
        .iter()
        .map(|g| match g.beat.rhythm.note_value.as_str() {
            "128th" | "32nd" => 15,
            "64th" | "16th" => 30,
            _ if graces.len() == 1 => 60,
            _ if graces.len() == 2 => 30,
            _ => 15,
        })
        .collect();
    let duration: u32 = gates.iter().sum();
    let mut trim = None;
    let (on, borrow) = if kind == Grace::On {
        if principal.length <= duration || protects_onset(principal) {
            return false;
        }
        (principal.on, duration)
    } else {
        let Some(on) = principal.on.checked_sub(Tick::from(duration)) else {
            return false;
        };
        let borrow = if let Some(previous) = previous {
            let end = previous.on + Tick::from(previous.length);
            if end > on {
                // A partial overlap would leave an ambiguous written duration.
                if end != principal.on || previous.on >= on || protects_end(previous) {
                    return false;
                }
                trim = Some(previous);
                duration
            } else {
                0
            }
        } else {
            0
        };
        (on, borrow)
    };
    let mut position = on;
    for &gate in &gates {
        let bar = starts
            .partition_point(|&start| start <= position)
            .saturating_sub(1);
        position += Tick::from(gate);
        if starts.get(bar + 1).is_none_or(|&end| position > end) {
            return false;
        }
    }
    if let Some(previous) = trim {
        previous.length -= duration;
    }
    if kind == Grace::On {
        principal.on += Tick::from(duration);
        principal.length -= duration;
    }
    let mut position = on;
    for (grace, gate) in graces.iter_mut().zip(gates) {
        grace.on = position;
        grace.length = gate;
        grace.borrowed = if borrow == 0 { 0 } else { gate };
        grace.principal = Some(index);
        position += Tick::from(gate);
    }
    true
}

fn protects_onset(slot: &Slot<'_>) -> bool {
    slot.beat.notes.iter().any(|n| {
        n.tie
            .as_ref()
            .is_some_and(|t| matches!(t.destination.as_str(), "true" | "1"))
    })
}

fn protects_end(slot: &Slot<'_>) -> bool {
    slot.beat.notes.iter().any(|n| {
        n.tie
            .as_ref()
            .is_some_and(|t| matches!(t.origin.as_str(), "true" | "1"))
            || n.properties.properties.iter().any(|p| {
                (p.name == "HopoOrigin" && p.enable.is_some())
                    || (p.name == "Slide" && p.flags.is_some_and(|flags| flags & 3 != 0))
            })
    })
}

struct Placed {
    event: usize,
    links: Vec<Links>,
}

fn materialize(
    track: &mut Track,
    input: &TrackInput<'_>,
    voice: usize,
    slots: &[Slot<'_>],
    work: &mut Work,
    report: &mut Report,
) -> Result<(), ImportError> {
    let TrackInput {
        route,
        drum_map,
        index: track_index,
        extras,
        starts,
        ..
    } = *input;
    let mut placed: Vec<Option<Placed>> = Vec::with_capacity(slots.len());
    let mut groups = Groups::default();
    for slot in slots {
        if slot.length == 0 {
            placed.push(None);
            continue;
        }
        let location = slot.context(&track.name, voice);
        let mut notes = Vec::new();
        let mut links = Vec::new();
        let measure = starts.partition_point(|&start| start <= slot.on) - 1;
        for source_note in &slot.beat.notes {
            let extra = &extras.notes[&source_note.id];
            let (pitch, fingering, approximate) = instrument::note(
                source_note,
                extra,
                track.instrument.tuning.as_ref(),
                route,
                drum_map,
                report.format == Format::Gp,
            );
            let Some(pitch) = pitch else {
                report.warn_at(W::Fingering, "A GPIF note has neither a supported sounding pitch nor a mapped percussion key. It was skipped.", || format!("{location} · note {}", source_note.id));
                continue;
            };
            if approximate {
                report.warn_at(
                    W::Instrument,
                    "A GP6 percussion variation uses the closest standard GM hit.",
                    || format!("{location} · note {}", source_note.id),
                );
            }
            if track.instrument.tuning.is_some() && fingering.is_none() {
                report.warn_at(W::Fingering, "The original pitch is retained without an unsupported or contradictory string and fret.", || format!("{location} · note {}", source_note.id));
            }
            let (mut articulations, link) = technique::markings(
                source_note,
                extra,
                slot.beat.source,
                &extras.beats[&slot.beat.source.id],
                slot.length,
                &location,
                report,
            );
            if !slot.unresolved.is_empty() {
                technique::diagnostic(
                    &mut articulations,
                    report,
                    &location,
                    "grace group",
                    &slot.unresolved,
                    "No safe native grace placement.",
                );
            }
            work.effects += articulations.len();
            if work.effects > MAX_EFFECTS {
                return Err(ImportError::Limit("240,000 GPIF articulation instances"));
            }
            let id = Uuid::new_v4();
            let property = |name| {
                source_note
                    .properties
                    .properties
                    .iter()
                    .find(|p| p.name == name)
            };
            report.notes += 1;
            report.note_sources.push(NoteSource {
                track: track_index,
                measure: slot.measure,
                voice: voice as u16,
                beat: slot.beat.source.id,
                rhythm: slot.beat.rhythm.id,
                note: source_note.id,
                native: id,
                written_offset: slot.offset,
                written_duration: slot.duration,
                fret: property("Fret").and_then(|p| p.fret),
                string: property("String").and_then(|p| p.string),
                midi: property("Midi")
                    .or_else(|| property("MidiPitch"))
                    .and_then(|p| p.number),
                velocity: extra.velocity,
                slide_flags: property("Slide").and_then(|p| p.flags),
                tie_in: link.tie_in,
                tie_out: link.tie_out,
                hammer_origin: link.hammer,
            });
            notes.push(Note {
                spelling: None,
                id,
                pitch,
                fingering,
                velocity: extra
                    .velocity
                    .filter(|v| *v > 0 && *v <= 127)
                    .unwrap_or(slot.velocity),
                tie_to: None,
                articulations,
            });
            links.push(link);
        }
        placed.push(Some(Placed {
            event: track.events.len(),
            links,
        }));
        let event = Event {
            measure: measure as u32,
            voice: voice as u16,
            offset_ticks: (slot.on - starts[measure]) as u32,
            duration_ticks: slot.length,
            kind: if notes.is_empty() {
                EventKind::Rest
            } else {
                EventKind::Chord(notes)
            },
        };
        if !slot.groupable {
            groups.finish(track, report);
        } else if slot.grace.is_none() {
            groups.visit(
                track,
                &event,
                slot.offset,
                slot.duration,
                slot.rhythm,
                report,
            );
        }
        track.events.push(event);
    }
    groups.finish(track, report);
    connect(track, slots, &placed, voice, report);
    Ok(())
}

fn notes(event: &Event) -> &[Note] {
    match &event.kind {
        EventKind::Chord(notes) => notes,
        EventKind::Rest => &[],
    }
}

fn connect(
    track: &mut Track,
    slots: &[Slot<'_>],
    placed: &[Option<Placed>],
    voice: usize,
    report: &mut Report,
) {
    let mut last = None;
    for (index, place) in placed.iter().enumerate() {
        let Some(place) = place else { continue };
        let next = placed
            .get(index + 1)
            .and_then(Option::as_ref)
            .filter(|_| slots[index].on + Tick::from(slots[index].length) == slots[index + 1].on);
        let context = slots[index].context(&track.name, voice);
        let (past, current) = track.events.split_at_mut(place.event);
        let (event, future) = current.split_at_mut(1);
        let EventKind::Chord(notes_here) = &mut event[0].kind else {
            last = Some(index);
            continue;
        };
        for (note, source) in notes_here.iter_mut().zip(&place.links) {
            if source.tie_in {
                let mut binding = None;
                if let Some((prior_index, prior)) =
                    last.and_then(|i: usize| Some((i, placed[i].as_ref()?)))
                    && slots[prior_index].on + Tick::from(slots[prior_index].length)
                        == slots[index].on
                    && let EventKind::Chord(prior_notes) = &mut past[prior.event].kind
                {
                    let match_tie = |n: &Note| {
                        n.pitch == note.pitch
                            && n.tie_to.is_none()
                            && n.fingering.map(|f| f.string) == note.fingering.map(|f| f.string)
                    };
                    let mut candidates = prior_notes.iter_mut().filter(|n| match_tie(n));
                    if let Some(first) = candidates.next()
                        && candidates.next().is_none()
                    {
                        binding = Some(first);
                    }
                }
                if let Some(prior) = binding {
                    prior.tie_to = Some(note.id);
                } else {
                    technique::diagnostic(
                        &mut note.articulations,
                        report,
                        &context,
                        "tie destination",
                        note.id,
                        "No unique contiguous matching note in this voice.",
                    );
                }
            }
            if let Some(principal) = slots[index].principal.and_then(|i| placed[i].as_ref()) {
                let targets = notes(&future[principal.event - place.event - 1]);
                let target = targets
                    .iter()
                    .find(|n| {
                        n.fingering
                            .zip(note.fingering)
                            .is_some_and(|(a, b)| a.string == b.string)
                    })
                    .or_else(|| targets.first());
                if let Some(target) = target {
                    note.articulations.push(A::GraceNote {
                        target: target.id,
                        timing: Some(GraceTiming {
                            on_beat: slots[index].grace == Some(Grace::On),
                            borrowed_ticks: slots[index].borrowed,
                        }),
                    });
                }
            }
            if source.hammer || source.slide != 0 {
                let target = next.and_then(|n| {
                    notes(&future[n.event - place.event - 1])
                        .iter()
                        .zip(&n.links)
                        .find_map(|(target, links)| {
                            (note.pitch != target.pitch
                                && !links.tie_in
                                && !target.articulations.contains(&A::DeadNote)
                                && target
                                    .fingering
                                    .zip(note.fingering)
                                    .is_some_and(|(a, b)| a.string == b.string))
                            .then_some(target)
                        })
                });
                let explicit_bend = slots[index].grace.is_some()
                    && note
                        .articulations
                        .iter()
                        .any(|a| matches!(a, A::StringBend { .. }));
                if let Some(target) =
                    target.filter(|_| !explicit_bend && !note.articulations.contains(&A::DeadNote))
                {
                    let technique = match source.slide {
                        s if s & 2 != 0 => T::LegatoSlide,
                        1 => T::ShiftSlide,
                        _ if target.pitch > note.pitch => T::HammerOn,
                        _ => T::PullOff,
                    };
                    note.articulations.push(A::Transition {
                        technique,
                        target: target.id,
                    });
                }
                if target.is_none()
                    || explicit_bend
                    || note.articulations.contains(&A::DeadNote)
                    || source.slide == 3
                    || (source.hammer && source.slide != 0)
                {
                    technique::diagnostic(
                        &mut note.articulations,
                        report,
                        &context,
                        "connected effect",
                        (source.hammer, source.slide),
                        "The outgoing flags have no unique playable interpretation. An explicit grace bend or slide takes precedence.",
                    );
                }
            }
        }
        if let Some(prior_index) = last
            && let Some(prior) = &placed[prior_index]
            && let EventKind::Chord(prior_notes) = &mut past[prior.event].kind
        {
            report_unpaired_ties(
                prior_notes,
                &prior.links,
                &slots[prior_index].context(&track.name, voice),
                report,
            );
        }
        last = Some(index);
    }
    if let Some(index) = last
        && let Some(place) = &placed[index]
        && let EventKind::Chord(notes) = &mut track.events[place.event].kind
    {
        report_unpaired_ties(
            notes,
            &place.links,
            &slots[index].context(&track.name, voice),
            report,
        );
    }
}

fn report_unpaired_ties(notes: &mut [Note], links: &[Links], context: &str, report: &mut Report) {
    for (note, link) in notes.iter_mut().zip(links) {
        if link.tie_out && note.tie_to.is_none() {
            technique::diagnostic(
                &mut note.articulations,
                report,
                context,
                "tie origin",
                note.id,
                "No contiguous compatible tie destination.",
            );
        }
    }
}
