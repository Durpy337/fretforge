//! Grace notes. Each one borrows its time from a neighbor, so measures stay full. Taking a
//! grace note away gives the time back.
use uuid::Uuid;

use super::{
    EditError, History, Place, Result, View, event_notes, fail, find_note, note_mut, notes, rhythm,
    rhythm::end,
};
use crate::{
    engraving::grace_link,
    music::{Articulation, Event, EventKind, Fingering, GraceTiming, Note, Song, Track},
    project::Project,
};

/// The usual length: a 32nd note.
const LENGTH: u32 = 60;

/// The timing of an event that holds nothing but grace notes with borrowed time.
fn borrowed(event: &Event) -> Option<GraceTiming> {
    let mut timing = None;
    for note in event_notes(event) {
        let own = grace_link(note)?.1?;
        if own.borrowed_ticks != event.duration_ticks || timing.is_some_and(|t| t != own) {
            return None;
        }
        timing = Some(own);
    }
    timing
}

fn leads_to(event: &Event, principal: &Event) -> bool {
    event_notes(event).iter().any(|note| {
        grace_link(note)
            .is_some_and(|(target, _)| event_notes(principal).iter().any(|n| n.id == target))
    })
}

fn neighbor(track: &Track, event: &Event, after: bool) -> Option<usize> {
    track.events.iter().position(|other| {
        (other.measure, other.voice) == (event.measure, event.voice)
            && if after {
                other.offset_ticks == end(event)
            } else {
                end(other) == event.offset_ticks
            }
    })
}

/// How long an event is written, including the time its grace notes borrow.
pub fn written_ticks(track: &Track, event: &Event) -> u32 {
    let mut total = event.duration_ticks;
    let mut first = event;
    while let Some(index) = neighbor(track, first, false) {
        let grace = &track.events[index];
        let Some(timing) = borrowed(grace).filter(|t| t.on_beat && leads_to(grace, event)) else {
            break;
        };
        total += timing.borrowed_ticks;
        first = grace;
    }
    let mut last = event;
    while let Some(index) = neighbor(track, last, true) {
        let grace = &track.events[index];
        let Some(timing) = borrowed(grace).filter(|timing| !timing.on_beat) else {
            break;
        };
        total += timing.borrowed_ticks;
        last = grace;
    }
    total
}

/// Whether an event is a grace note with borrowed time, and whether it is played on the beat.
pub(super) fn borrows(event: &Event) -> Option<bool> {
    borrowed(event).map(|timing| timing.on_beat)
}

pub(super) fn is_grace(event: &Event) -> bool {
    borrowed(event).is_some()
}

/// The grace note that leads to a note, or the note itself if it is one. Also tells whether it
/// is played on the beat.
pub fn grace(track: &Track, note: Uuid) -> Option<(Uuid, bool)> {
    let on_beat =
        |note: &Note| grace_link(note).map(|(_, timing)| timing.is_some_and(|t| t.on_beat));
    if let Some((_, own)) = find_note(track, note)
        && let Some(on_beat) = on_beat(own)
    {
        return Some((note, on_beat));
    }
    track
        .events
        .iter()
        .flat_map(event_notes)
        .find(|other| grace_link(other).is_some_and(|(target, _)| target == note))
        .and_then(|other| Some((other.id, on_beat(other)?)))
}

/// Takes out grace notes and gives their time back. Returns them in playing order.
pub(super) fn lift(track: &mut Track, chosen: impl Fn(&Event) -> bool) -> Vec<Event> {
    let mut lifted = Vec::new();
    if track.performance.is_some() {
        return lifted;
    }
    for on_beat in [false, true] {
        let mut waiting: Vec<(u32, u32, Uuid)> = track
            .events
            .iter()
            .filter(|event| borrowed(event).is_some_and(|t| t.on_beat == on_beat) && chosen(event))
            .map(|event| (event.measure, event.offset_ticks, event_notes(event)[0].id))
            .collect();
        waiting.sort_unstable();
        // Neighbors must be in place again before the next one gives its time back.
        if on_beat {
            waiting.reverse();
        }
        for (.., id) in waiting {
            let Some(index) = track
                .events
                .iter()
                .position(|event| event_notes(event).iter().any(|note| note.id == id))
            else {
                continue;
            };
            let Some(lender) = neighbor(track, &track.events[index], on_beat) else {
                continue;
            };
            let time = track.events[index].duration_ticks;
            let event = &mut track.events[lender];
            event.duration_ticks += time;
            if on_beat {
                event.offset_ticks -= time;
            }
            lifted.push(track.events.remove(index));
        }
    }
    lifted.sort_by_key(|event| (event.measure, event.offset_ticks));
    lifted
}

/// Puts lifted grace notes back in front of the notes they lead to. Those that lost their note
/// or have no room any more are dropped.
pub(super) fn reseat(song: &mut Song, track: Uuid, lifted: Vec<Event>) -> Result<()> {
    let (on, before): (Vec<_>, Vec<_>) = lifted
        .into_iter()
        .partition(|event| borrowed(event).is_some_and(|timing| timing.on_beat));
    for event in on.into_iter().chain(before.into_iter().rev()) {
        seat(song, track, event)?;
    }
    Ok(())
}

/// The event that ends where another begins, also across a barline.
fn before(song: &Song, track: &Track, place: Place, voice: u16) -> Option<usize> {
    let (measure, at) = if place.offset > 0 {
        (place.measure, place.offset)
    } else {
        let measure = place.measure.checked_sub(1)?;
        (measure, song.measures[measure as usize].duration_ticks()?)
    };
    track
        .events
        .iter()
        .position(|event| (event.measure, event.voice) == (measure, voice) && end(event) == at)
}

fn seat(song: &mut Song, id: Uuid, mut event: Event) -> Result<Option<Place>> {
    let Some(index) = song.tracks.iter().position(|track| track.id == id) else {
        return Ok(None);
    };
    let Some(on_beat) = borrowed(&event).map(|timing| timing.on_beat) else {
        return Ok(None);
    };
    let track = &song.tracks[index];
    if let EventKind::Chord(notes) = &mut event.kind {
        notes.retain(|note| {
            grace_link(note).is_some_and(|(target, _)| find_note(track, target).is_some())
        });
    }
    let Some(principal) =
        event_notes(&event)
            .first()
            .and_then(grace_link)
            .and_then(|(target, _)| {
                track
                    .events
                    .iter()
                    .position(|event| event_notes(event).iter().any(|note| note.id == target))
            })
    else {
        return Ok(None);
    };
    let main = Place::of(&track.events[principal]);
    let voice = track.events[principal].voice;
    let lender = if on_beat {
        principal
    } else {
        // Several grace notes in a row stay in order.
        let mut at = main;
        while let Some(found) = before(song, &song.tracks[index], at, voice) {
            let found = &song.tracks[index].events[found];
            if !leads_to(found, &song.tracks[index].events[principal]) {
                break;
            }
            at = Place::of(found);
        }
        if before(song, &song.tracks[index], at, voice).is_none() {
            // An empty or partly empty stretch gets its rests first.
            let measure = if at.offset > 0 {
                Some(at.measure)
            } else {
                at.measure.checked_sub(1)
            };
            if let Some(measure) = measure {
                rhythm::fill_measure(song, id, measure, voice)?;
            }
        }
        let Some(lender) = before(song, &song.tracks[index], at, voice) else {
            return Ok(None);
        };
        lender
    };
    let lender = &mut song.tracks[index].events[lender];
    let old = lender.duration_ticks;
    let time = if event.duration_ticks < old {
        event.duration_ticks
    } else {
        old / 2
    };
    if time == 0 {
        return Ok(None);
    }
    event.voice = voice;
    event.measure = lender.measure;
    event.offset_ticks = if on_beat {
        lender.offset_ticks
    } else {
        end(lender) - time
    };
    event.duration_ticks = time;
    lender.duration_ticks -= time;
    if on_beat {
        lender.offset_ticks += time;
    }
    rhythm::rescale(lender, old, old - time);
    set_timing(
        &mut event,
        GraceTiming {
            on_beat,
            borrowed_ticks: time,
        },
    );
    let place = Place::of(&event);
    rhythm::insert(&mut song.tracks[index], event);
    Ok(Some(place))
}

fn set_timing(event: &mut Event, new: GraceTiming) {
    if let EventKind::Chord(notes) = &mut event.kind {
        for mark in notes.iter_mut().flat_map(|note| &mut note.articulations) {
            if let Articulation::GraceNote { timing, .. } = mark {
                *timing = Some(new);
            }
        }
    }
}

const NO_ROOM: &str =
    "There is nothing before this note to take the time from. Choose \u{201c}On the beat\u{201d}.";

fn add(project: &mut Project, view: View, id: Uuid, on_beat: bool) -> Result<Place> {
    let track = view.track(project)?;
    let Some((event, note)) = find_note(track, id) else {
        return fail("Select a note first.");
    };
    let Some(position) = view.fingering(project, note) else {
        return fail("Choose a string for this note first.");
    };
    let tuning = view.tuning(project)?;
    let position = Fingering {
        fret: if position.fret >= 2 {
            position.fret - 2
        } else {
            (position.fret + 2).min(tuning.fret_count())
        },
        ..position
    };
    let grace = Note {
        spelling: None,
        id: Uuid::new_v4(),
        pitch: tuning
            .pitch_at(position)
            .map_err(|_| EditError("This note can't have a grace note.".into()))?,
        fingering: None,
        velocity: note.velocity,
        tie_to: None,
        articulations: vec![Articulation::GraceNote {
            target: id,
            timing: Some(GraceTiming {
                on_beat,
                borrowed_ticks: LENGTH,
            }),
        }],
    };
    let new = grace.id;
    // Other notes of this chord may have a grace note already. Then they are played together.
    let shared = neighbor(track, event, false)
        .filter(|index| is_grace(&track.events[*index]) && leads_to(&track.events[*index], event));
    let place = if let Some(index) = shared {
        let event = &mut view.track_mut(project)?.events[index];
        let timing = borrowed(event);
        if let EventKind::Chord(notes) = &mut event.kind {
            notes.push(grace);
        }
        if let Some(timing) = timing {
            set_timing(event, timing);
        }
        Place::of(event)
    } else {
        let event = Event {
            measure: event.measure,
            voice: event.voice,
            offset_ticks: 0,
            duration_ticks: LENGTH,
            kind: EventKind::Chord(vec![grace]),
        };
        match seat(&mut project.song, view.track, event)? {
            Some(place) => place,
            None => return fail(NO_ROOM),
        }
    };
    if view.arrangement.is_some() {
        notes::place_elsewhere(project, view, new)?;
    }
    view.set_fingering(project, new, position)?;
    Ok(place)
}

impl<L> History<L> {
    /// Adds a grace note before a note, moves it on or off the beat, or takes it away. Returns
    /// where the cursor belongs afterwards.
    pub fn grace(
        &mut self,
        project: &mut Project,
        view: View,
        place: Place,
        note: Uuid,
        on_beat: bool,
    ) -> Result<Place> {
        self.run(project, "Grace note", place, |project| {
            let track = view.track(project)?;
            notes::writable(track)?;
            let Some((found, current)) = grace(track, note) else {
                return add(project, view, note, on_beat);
            };
            let target = find_note(track, found)
                .and_then(|(_, note)| grace_link(note))
                .map(|(target, _)| target);
            if current == on_beat {
                notes::remove(view.track_mut(project)?, [found].into());
                let main = target.and_then(|id| find_note(view.track(project).ok()?, id));
                return Ok(main.map_or(place, |(event, _)| Place::of(event)));
            }
            let lifted = lift(view.track_mut(project)?, |event| {
                event_notes(event).iter().any(|note| note.id == found)
            });
            if lifted.is_empty() {
                // Imported without exact timing. Start over with a plain one.
                let Some(target) = target else {
                    return fail("Select a note first.");
                };
                notes::remove(view.track_mut(project)?, [found].into());
                return add(project, view, target, on_beat);
            }
            for mut event in lifted {
                let borrowed_ticks = event.duration_ticks;
                set_timing(
                    &mut event,
                    GraceTiming {
                        on_beat,
                        borrowed_ticks,
                    },
                );
                if seat(&mut project.song, view.track, event)?.is_none() {
                    return fail(NO_ROOM);
                }
            }
            let track = view.track_mut(project)?;
            debug_assert!(note_mut(track, found).is_some());
            Ok(find_note(track, found).map_or(place, |(event, _)| Place::of(event)))
        })
    }
}
