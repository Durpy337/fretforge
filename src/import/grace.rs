//! Materialize embedded legacy grace notes using the native timed grace link.
use super::{ImportError, Report, WarningKind, technique::opaque_reason};
use crate::music::*;
use guitarpro::{GraceEffectTransition as G, model::legacy::effects::GraceEffect};
use std::collections::HashSet;
use uuid::Uuid;

pub(super) struct Request {
    pub event: usize,
    pub note: usize,
    pub effect: GraceEffect,
    pub tied: bool,
}

pub(super) fn materialize(
    track: &mut Track,
    starts: &[Tick],
    requests: Vec<Request>,
    report: &mut Report,
) -> Result<(), ImportError> {
    if requests.is_empty() {
        return Ok(());
    }
    // A single populated voice allows safe trimming without changing another
    // voice's playback or creating overlapping physical string assignments.
    let monophonic_voice = track
        .events
        .iter()
        .all(|event| event.voice == track.events[0].voice);
    let incoming: HashSet<_> = track
        .events
        .iter()
        .filter_map(|event| match &event.kind {
            EventKind::Chord(notes) => Some(notes),
            EventKind::Rest => None,
        })
        .flatten()
        .filter_map(|note| note.tie_to)
        .collect();
    let mut added = Vec::new();
    for requests in requests.chunk_by(|a, b| a.event == b.event) {
        match plan_chord(track, starts, requests, monophonic_voice, &incoming) {
            Ok((mut grace, trim)) => {
                let EventKind::Chord(notes) = &mut grace.kind else {
                    unreachable!()
                };
                if report.notes + notes.len() > 100_000 {
                    return Err(ImportError::Limit("100,000 notes including grace notes"));
                }
                report.notes += notes.len();
                if notes.iter().any(|note| {
                    note.articulations
                        .iter()
                        .any(|a| matches!(a, Articulation::Imported(_)))
                }) {
                    let event = &track.events[requests[0].event];
                    report.technique_at("Grace transition retained as metadata because it does not match the interval.", || {
                        format!("{} · M{} V{} · beat offset {} ticks", track.name, event.measure + 1, event.voice + 1, event.offset_ticks)
                    });
                }
                added.push(grace);
                if let Some(trim) = trim {
                    let event = &mut track.events[trim.event];
                    if trim.delay {
                        event.offset_ticks += trim.ticks;
                    }
                    event.duration_ticks -= trim.ticks;
                    report.warn(WarningKind::Timing, "Grace timing borrows a short slot from a neighboring event. The source grace duration and frets are retained.");
                }
            }
            Err(reason) => {
                let event = &mut track.events[requests[0].event];
                let EventKind::Chord(notes) = &mut event.kind else {
                    unreachable!()
                };
                for request in requests {
                    let note = &mut notes[request.note];
                    report.technique_at(
                        &format!("Grace note retained as metadata: {reason}"),
                        || {
                            format!(
                                "{} · M{} V{} · beat offset {} ticks · note {}",
                                track.name,
                                event.measure + 1,
                                event.voice + 1,
                                event.offset_ticks,
                                note.id
                            )
                        },
                    );
                    note.articulations
                        .push(opaque_reason("grace note", &request.effect, reason));
                }
            }
        }
    }
    track.events.extend(added);
    track
        .events
        .sort_by_key(|event| (event.measure, event.voice, event.offset_ticks));
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Trim {
    event: usize,
    ticks: u32,
    delay: bool,
}

fn plan_chord(
    track: &Track,
    starts: &[Tick],
    requests: &[Request],
    single_voice: bool,
    incoming: &HashSet<Uuid>,
) -> Result<(Event, Option<Trim>), &'static str> {
    let first = &requests[0];
    let (mut planned, trim) = place(track, starts, first, single_voice, incoming)?;
    for request in &requests[1..] {
        if request.effect.is_on_beat != first.effect.is_on_beat
            || request.effect.duration != first.effect.duration
        {
            return Err(
                "The source grace chord has conflicting written placements or gate lengths.",
            );
        }
        let (member, adjustment) = place(track, starts, request, single_voice, incoming)?;
        if adjustment != trim {
            return Err("The grace chord requires incompatible changes to its principal beat.");
        }
        if let EventKind::Chord(notes) = &mut planned.kind
            && let EventKind::Chord(mut member) = member.kind
        {
            if notes.iter().any(|note| {
                note.fingering.map(|f| f.string) == member[0].fingering.map(|f| f.string)
            }) {
                return Err("More than one simultaneous ornament uses the same guitar string.");
            }
            notes.append(&mut member);
        }
    }
    Ok((planned, trim))
}

fn place(
    track: &Track,
    starts: &[Tick],
    request: &Request,
    single_voice: bool,
    incoming: &HashSet<Uuid>,
) -> Result<(Event, Option<Trim>), &'static str> {
    let effect = &request.effect;
    let event = &track.events[request.event];
    let EventKind::Chord(notes) = &event.kind else {
        unreachable!()
    };
    let target = &notes[request.note];
    if !single_voice || request.tied {
        return Err("Polyphonic or tied grace timing requires additional source context.");
    }
    let mut fingering = target
        .fingering
        .ok_or("The principal note has no resolved string.")?;
    fingering.fret = u16::try_from(effect.fret).map_err(|_| "The grace fret is undefined.")?;
    let pitch = track
        .instrument
        .tuning
        .as_ref()
        .and_then(|tuning| tuning.pitch_at(fingering).ok())
        .ok_or("The grace fret is outside the instrument range.")?;
    // The legacy reader has already converted the encoded byte to a whole-note denominator.
    let length = match effect.duration {
        1 | 2 | 4 | 8 | 16 | 32 | 64 | 128 => TICKS_PER_QUARTER * 4 / u32::from(effect.duration),
        _ => return Err("The grace duration is unsupported."),
    };
    let onset = starts[event.measure as usize] + Tick::from(event.offset_ticks);
    let (position, trim) = if effect.is_on_beat {
        if !can_trim(event, length) || notes.iter().any(|note| incoming.contains(&note.id)) {
            return Err("The principal beat cannot be shortened safely.");
        }
        (onset, Some(request.event))
    } else {
        let start = onset
            .checked_sub(Tick::from(length))
            .ok_or("There is no room before the first beat.")?;
        let mut trim = None;
        if let Some(index) = request.event.checked_sub(1) {
            let previous = &track.events[index];
            let end = starts[previous.measure as usize]
                + Tick::from(previous.offset_ticks + previous.duration_ticks);
            if end > start {
                let overlap = u32::try_from(end - start)
                    .map_err(|_| "The preceding beat overlaps the grace.")?;
                if overlap > length || !can_trim(previous, overlap) {
                    return Err("The preceding beat cannot be shortened safely.");
                }
                trim = Some(index);
            }
        }
        (start, trim)
    };
    let measure = starts.partition_point(|&tick| tick <= position) - 1;
    if position + Tick::from(length) > starts[measure + 1] {
        return Err("The grace note would itself cross a barline.");
    }
    let voice = event.voice;
    let target_id = target.id;
    let interval = i32::from(target.pitch.0) - i32::from(pitch.0);
    let borrowed_ticks = trim.map_or(0, |index| {
        if effect.is_on_beat {
            length
        } else {
            let previous = &track.events[index];
            let end = starts[previous.measure as usize]
                + Tick::from(previous.offset_ticks + previous.duration_ticks);
            (end - position) as u32
        }
    });
    let mut articulations = vec![Articulation::GraceNote {
        target: target_id,
        timing: Some(GraceTiming {
            on_beat: effect.is_on_beat,
            borrowed_ticks,
        }),
    }];
    if effect.is_dead {
        articulations.push(Articulation::DeadNote);
    }
    match effect.transition {
        G::Hammer if interval != 0 => articulations.push(Articulation::Transition {
            technique: if interval > 0 {
                TransitionTechnique::HammerOn
            } else {
                TransitionTechnique::PullOff
            },
            target: target_id,
        }),
        G::Slide if interval != 0 => articulations.push(Articulation::Transition {
            technique: TransitionTechnique::LegatoSlide,
            target: target_id,
        }),
        G::Bend if (1..=24).contains(&interval) => articulations.push(Articulation::StringBend {
            kind: BendKind::Bend,
            curve: PitchCurve(vec![
                PitchPoint {
                    offset_ticks: 0,
                    cents: 0,
                },
                PitchPoint {
                    offset_ticks: Tick::from(length),
                    cents: (interval * 100) as i16,
                },
            ]),
        }),
        G::None => {}
        _ => articulations.push(opaque_reason(
            "grace transition",
            &effect.transition,
            "The source transition does not match the interval.",
        )),
    }
    let trim = trim.map(|event| Trim {
        event,
        ticks: borrowed_ticks,
        delay: effect.is_on_beat,
    });
    Ok((
        Event {
            measure: measure as u32,
            voice,
            offset_ticks: (position - starts[measure]) as u32,
            duration_ticks: length,
            kind: EventKind::Chord(vec![Note {
                spelling: None,
                id: Uuid::new_v4(),
                pitch,
                fingering: Some(fingering),
                velocity: effect.velocity.clamp(1, 127) as u8,
                tie_to: None,
                articulations,
            }]),
        },
        trim,
    ))
}

fn can_trim(event: &Event, ticks: u32) -> bool {
    event.duration_ticks > ticks
        && match &event.kind {
            EventKind::Rest => true,
            EventKind::Chord(notes) => notes.iter().all(|note| {
                note.tie_to.is_none()
                    && !note.articulations.iter().any(|mark| {
                        matches!(
                            mark,
                            Articulation::StringBend { .. }
                                | Articulation::Transition { .. }
                                | Articulation::TremoloBar { .. }
                                | Articulation::Trill { .. }
                                | Articulation::TremoloPicking { .. }
                        )
                    })
            }),
        }
}
