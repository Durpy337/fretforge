//! Note lengths, rests, triplets and cursor movement.
use uuid::Uuid;

use super::{EditError, Place, Result, bar_ticks, event_notes, fail, main_voice};
use crate::{
    engraving::grace_link,
    music::{
        Articulation, Event, EventKind, Song, Track, Tuplet, TupletMember, TupletRatio,
        WrittenValue,
    },
};

/// A written note length, from a whole note (0) to a 32nd note (5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Length {
    pub value: u8,
    pub dotted: bool,
    pub triplet: bool,
}

impl Default for Length {
    fn default() -> Self {
        Self {
            value: 3,
            dotted: false,
            triplet: false,
        }
    }
}

impl Length {
    pub const SHORTEST: u8 = 5;

    /// The length without its dot or triplet.
    pub fn plain(self) -> u32 {
        1920 >> self.value.min(Self::SHORTEST)
    }

    pub fn ticks(self) -> u32 {
        let plain = self.plain();
        if self.triplet {
            plain * 2 / 3
        } else if self.dotted {
            plain * 3 / 2
        } else {
            plain
        }
    }

    pub fn from_ticks(ticks: u32) -> Option<Self> {
        (0..=Self::SHORTEST)
            .flat_map(|value| {
                [(false, false), (true, false), (false, true)].map(|(dotted, triplet)| Self {
                    value,
                    dotted,
                    triplet,
                })
            })
            .find(|length| length.ticks() == ticks)
    }

    pub fn shorter(self) -> Self {
        Self {
            value: (self.value + 1).min(Self::SHORTEST),
            ..self
        }
    }

    pub fn longer(self) -> Self {
        Self {
            value: self.value.saturating_sub(1),
            ..self
        }
    }

    pub fn name(self) -> String {
        let value = ["Whole", "Half", "Quarter", "Eighth", "16th", "32nd"]
            [usize::from(self.value.min(Self::SHORTEST))];
        if self.triplet {
            format!("{value} triplet")
        } else if self.dotted {
            format!("Dotted {}", value.to_lowercase())
        } else {
            value.into()
        }
    }
}

pub(super) fn end(event: &Event) -> u32 {
    event.offset_ticks + event.duration_ticks
}

/// Inserts after the last event of the measure so earlier events keep their places.
pub(super) fn insert(track: &mut Track, event: Event) {
    let at = track
        .events
        .iter()
        .rposition(|other| {
            (other.measure, other.offset_ticks) <= (event.measure, event.offset_ticks)
        })
        .map_or(0, |index| index + 1);
    track.events.insert(at, event);
}

/// Fills a stretch with plain rests that line up with the beat.
pub(super) fn fill(track: &mut Track, measure: u32, voice: u16, mut from: u32, to: u32) {
    while from < to {
        let duration = (0..=6)
            .map(|power| 1920_u32 >> power)
            .find(|value| from.is_multiple_of(*value) && from + value <= to)
            .unwrap_or(to - from);
        insert(
            track,
            Event {
                measure,
                voice,
                offset_ticks: from,
                duration_ticks: duration,
                kind: EventKind::Rest,
            },
        );
        from += duration;
    }
}

/// Adds rests wherever a voice leaves a measure empty.
pub(super) fn fill_measure(song: &mut Song, track: Uuid, measure: u32, voice: u16) -> Result<()> {
    let length = bar_ticks(song, measure)?;
    let Some(track) = song.tracks.iter_mut().find(|item| item.id == track) else {
        return Ok(());
    };
    if track.performance.is_some() {
        return Ok(());
    }
    let mut taken: Vec<_> = track
        .events
        .iter()
        .filter(|event| event.measure == measure && event.voice == voice)
        .map(|event| (event.offset_ticks, end(event)))
        .collect();
    taken.sort_unstable();
    let mut at = 0;
    for (from, to) in taken.into_iter().chain([(length, length)]) {
        fill(track, measure, voice, at, from);
        at = at.max(to);
    }
    Ok(())
}

/// The written slot of a tuplet that starts here.
pub(super) fn slot(track: &Track, place: Place, voice: u16) -> Option<(&Tuplet, &TupletMember)> {
    track
        .tuplets
        .iter()
        .filter(|group| group.measure == place.measure && group.voice == voice)
        .find_map(|group| {
            group
                .members
                .iter()
                .find(|member| {
                    (member.offset..member.offset + member.duration).contains(&place.offset)
                })
                .map(|member| (group, member))
        })
}

/// Whether the event at a place belongs to a tuplet.
pub fn in_tuplet(track: &Track, event: &Event) -> bool {
    slot(track, Place::of(event), event.voice).is_some()
}

/// Empties a stretch of one voice and returns where the emptied space ends. Whole tuplets go
/// together, so the space can end later than asked.
pub(super) fn clear(
    track: &mut Track,
    measure: u32,
    voice: u16,
    from: u32,
    mut to: u32,
) -> Result<u32> {
    let here = |event: &Event| event.measure == measure && event.voice == voice;
    loop {
        let before = to;
        for event in track.events.iter().filter(|event| here(event)) {
            if event.offset_ticks < to && end(event) > from {
                to = to.max(end(event));
            }
        }
        for group in &track.tuplets {
            if let Some((start, stop)) = group.bounds()
                && group.measure == measure
                && group.voice == voice
                && start < to
                && stop > from
            {
                if start < from {
                    return fail("Turn off the triplet before changing its length.");
                }
                to = to.max(stop);
            }
        }
        if to == before {
            break;
        }
    }
    // A rest that started earlier keeps its first part.
    let mut keep = None;
    for event in track.events.iter_mut().filter(|event| here(event)) {
        if event.offset_ticks < from && end(event) > from {
            if event.kind != EventKind::Rest {
                return fail("Another note is still playing here.");
            }
            keep = Some(event.offset_ticks);
        }
    }
    let first = keep.unwrap_or(from);
    track
        .events
        .retain(|event| !(here(event) && (first..to).contains(&event.offset_ticks)));
    track.tuplets.retain(|group| {
        !(group.measure == measure
            && group.voice == voice
            && group
                .bounds()
                .is_some_and(|(start, _)| (from..to).contains(&start)))
    });
    fill(track, measure, voice, first, from);
    Ok(to)
}

/// Makes room for something new and returns its length in ticks. Triplets also create the two
/// slots that follow.
pub(super) fn reserve(
    song: &mut Song,
    track: Uuid,
    place: Place,
    voice: u16,
    length: Length,
) -> Result<u32> {
    let bar = bar_ticks(song, place.measure)?;
    let track = song
        .tracks
        .iter_mut()
        .find(|item| item.id == track)
        .ok_or_else(|| EditError("This part no longer exists.".into()))?;
    if let Some((_, member)) = slot(track, place, voice) {
        if member.offset != place.offset {
            return fail("Move to the start of a note or rest first.");
        }
        let duration = member.duration;
        track.events.retain(|event| {
            !(event.measure == place.measure
                && event.voice == voice
                && (place.offset..place.offset + duration).contains(&event.offset_ticks))
        });
        return Ok(duration);
    }
    let room = if length.triplet {
        length.plain() * 2
    } else {
        length.ticks()
    };
    if place.offset + room > bar {
        return Err(EditError(format!(
            "{} {} doesn't fit in the rest of this measure.",
            if length.value == 3 && (length.triplet || !length.dotted) {
                "An"
            } else {
                "A"
            },
            if length.triplet {
                format!("{} group", length.name().to_lowercase())
            } else {
                format!("{} note", length.name().to_lowercase())
            }
        )));
    }
    let to = clear(
        track,
        place.measure,
        voice,
        place.offset,
        place.offset + room,
    )?;
    fill(track, place.measure, voice, place.offset + room, to);
    if length.triplet {
        let ticks = length.ticks();
        let value = WrittenValue {
            power: length.value as i8,
            dots: 0,
        };
        for index in 1..3 {
            insert(
                track,
                Event {
                    measure: place.measure,
                    voice,
                    offset_ticks: place.offset + index * ticks,
                    duration_ticks: ticks,
                    kind: EventKind::Rest,
                },
            );
        }
        track.tuplets.push(Tuplet {
            measure: place.measure,
            voice,
            ratio: TupletRatio {
                actual: 3,
                normal: 2,
            },
            members: (0..3)
                .map(|index| TupletMember {
                    note: None,
                    offset: place.offset + index * ticks,
                    duration: ticks,
                    value,
                })
                .collect(),
        });
    }
    Ok(length.ticks())
}

/// Changes how long the chord at a place lasts.
pub(super) fn set_length(song: &mut Song, id: Uuid, place: Place, length: Length) -> Result<()> {
    let bar = bar_ticks(song, place.measure)?;
    let track = song
        .tracks
        .iter_mut()
        .find(|item| item.id == id)
        .ok_or_else(|| EditError("This part no longer exists.".into()))?;
    let Some(index) = chord_index(track, place) else {
        return Ok(());
    };
    let (voice, old) = (
        track.events[index].voice,
        track.events[index].duration_ticks,
    );
    if let Some((_, member)) = slot(track, place, voice) {
        let same = length.triplet && member.duration == length.ticks();
        return if same {
            Ok(())
        } else {
            fail("Turn off the triplet before changing its length.")
        };
    }
    if length.triplet {
        let chord = track.events.remove(index);
        fill(
            track,
            place.measure,
            voice,
            place.offset,
            place.offset + old,
        );
        let ticks = reserve(song, id, place, voice, length)?;
        return put(song, id, chord, ticks);
    }
    let new = length.ticks();
    if place.offset + new > bar {
        return fail("That length would cross the end of the measure. Use a tie instead.");
    }
    let mut chord = track.events.remove(index);
    let stop = place.offset + old.max(new);
    let to = clear(track, place.measure, voice, place.offset, stop)?.max(stop);
    fill(track, place.measure, voice, place.offset + new, to);
    rescale(&mut chord, old, new);
    chord.duration_ticks = new;
    insert(track, chord);
    Ok(())
}

fn put(song: &mut Song, id: Uuid, mut chord: Event, ticks: u32) -> Result<()> {
    let old = std::mem::replace(&mut chord.duration_ticks, ticks);
    rescale(&mut chord, old, ticks);
    if let Some(track) = song.tracks.iter_mut().find(|item| item.id == id) {
        insert(track, chord);
    }
    Ok(())
}

pub(super) fn chord_index(track: &Track, place: Place) -> Option<usize> {
    track
        .events
        .iter()
        .position(|event| Place::of(event) == place && matches!(event.kind, EventKind::Chord(_)))
}

/// Bend shapes follow the note, so a shorter note keeps its whole bend.
pub(super) fn rescale(event: &mut Event, old: u32, new: u32) {
    let EventKind::Chord(notes) = &mut event.kind else {
        return;
    };
    for mark in notes.iter_mut().flat_map(|note| &mut note.articulations) {
        if let Articulation::StringBend { curve, .. } | Articulation::TremoloBar { curve, .. } =
            mark
            && new < old
        {
            for point in &mut curve.0 {
                point.offset_ticks = point.offset_ticks * u64::from(new) / u64::from(old.max(1));
            }
        }
        if let Articulation::TremoloPicking { subdivision_ticks } = mark {
            *subdivision_ticks = (*subdivision_ticks).min(new.max(1));
        }
    }
}

/// Turns a triplet back into two plain notes.
pub(super) fn plain(track: &mut Track, place: Place, voice: u16) -> Result<()> {
    let Some((group, _)) = slot(track, place, voice) else {
        return Ok(());
    };
    let (ratio, count, first) = (group.ratio, group.members.len(), group.members[0].clone());
    let even = group
        .members
        .iter()
        .all(|member| member.duration == first.duration);
    if (ratio.actual, ratio.normal, count, even) != (3, 2, 3, true) {
        return fail("Only triplets of three equal notes can be turned off here.");
    }
    let measure = place.measure;
    let slot_ticks = first.duration;
    let third = first.offset + 2 * slot_ticks;
    let here = |event: &Event| {
        event.measure == measure
            && event.voice == voice
            && (first.offset..first.offset + 3 * slot_ticks).contains(&event.offset_ticks)
    };
    if track
        .events
        .iter()
        .any(|event| here(event) && event.offset_ticks >= third && !event_notes(event).is_empty())
    {
        return fail("Delete the third note of the triplet first.");
    }
    track
        .events
        .retain(|event| !(here(event) && event.offset_ticks >= third));
    let value = slot_ticks * 3 / 2;
    for event in track.events.iter_mut().filter(|event| here(event)) {
        event.offset_ticks =
            first.offset + (event.offset_ticks - first.offset) / slot_ticks * value;
        event.duration_ticks = value;
    }
    track.tuplets.retain(|group| {
        !(group.measure == measure
            && group.voice == voice
            && group
                .bounds()
                .is_some_and(|(start, _)| start == first.offset))
    });
    Ok(())
}

/// Tuplets name a note of each slot. Keep those names right after notes change or move away.
pub(super) fn relink_tuplets(song: &mut Song) {
    for track in &mut song.tracks {
        if track.tuplets.is_empty() {
            continue;
        }
        let mut chords = std::collections::HashMap::<_, Vec<(u32, Vec<Uuid>)>>::new();
        for event in &track.events {
            let notes = event_notes(event).iter();
            let ids: Vec<_> = notes
                .filter(|note| grace_link(note).is_none())
                .map(|note| note.id)
                .collect();
            if !ids.is_empty() {
                chords
                    .entry((event.measure, event.voice))
                    .or_default()
                    .push((event.offset_ticks, ids));
            }
        }
        for group in &mut track.tuplets {
            let chords = chords.get(&(group.measure, group.voice));
            for member in &mut group.members {
                let slot = member.offset..member.offset + member.duration;
                let mut here = chords
                    .into_iter()
                    .flatten()
                    .filter(|(offset, _)| slot.contains(offset))
                    .flat_map(|(_, ids)| ids.iter().copied());
                if !member
                    .note
                    .is_some_and(|id| here.clone().any(|at| at == id))
                {
                    member.note = here.next();
                }
            }
        }
    }
}

/// Where notes and rests start in a measure. An empty measure has only its first beat.
fn stops(track: &Track, measure: u32) -> Vec<u32> {
    let voice = main_voice(track, measure);
    let mut stops: Vec<_> = track
        .events
        .iter()
        .filter(|event| {
            event.measure == measure && (event.voice == voice || event.kind != EventKind::Rest)
        })
        .map(|event| event.offset_ticks)
        .chain([0])
        .collect();
    stops.sort_unstable();
    stops.dedup();
    stops
}

/// Whether the cursor can step through this stretch in units of the chosen length.
fn resting(track: &Track, place: Place) -> bool {
    track
        .events
        .iter()
        .filter(|event| event.measure == place.measure)
        .all(|event| {
            event.kind == EventKind::Rest
                || !(event.offset_ticks..end(event)).contains(&place.offset)
        })
        && slot(track, place, main_voice(track, place.measure)).is_none()
}

/// The next place to edit. Long rests are crossed in steps of the chosen length.
pub fn next_place(song: &Song, track: &Track, place: Place, step: u32) -> Option<Place> {
    let bar = bar_ticks(song, place.measure).ok()?;
    let next = stops(track, place.measure)
        .into_iter()
        .find(|offset| *offset > place.offset)
        .unwrap_or(bar);
    let offset = if resting(track, place) {
        next.min(place.offset + step.max(1))
    } else {
        next
    };
    if offset < bar {
        Some(Place::new(place.measure, offset))
    } else {
        ((place.measure as usize) + 1 < song.measures.len())
            .then(|| Place::new(place.measure + 1, 0))
    }
}

pub fn previous_place(song: &Song, track: &Track, place: Place, step: u32) -> Option<Place> {
    let (measure, from) = if place.offset == 0 {
        let measure = place.measure.checked_sub(1)?;
        (measure, bar_ticks(song, measure).ok()?)
    } else {
        (place.measure, place.offset)
    };
    let last = stops(track, measure)
        .into_iter()
        .rfind(|offset| *offset < from)
        .unwrap_or(0);
    let stepped = from.saturating_sub(step.max(1)).max(last);
    let offset = if resting(track, Place::new(measure, last)) {
        stepped
    } else {
        last
    };
    Some(Place::new(measure, offset))
}
