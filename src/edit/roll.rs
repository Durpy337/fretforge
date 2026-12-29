//! Piano roll editing: notes with a free start, length and pitch. Tied notes count as one.
//!
//! Notes are lifted out of the score and set down again. Nothing else is replaced: a note that
//! sounds together with others of a different length goes to another voice.
//!
//! A note counts only if all of it fits in the song. Others are kept beside the score, silent,
//! until measures are added for them.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use uuid::Uuid;

use super::{
    BUSY, EditError, History, Place, Result, View, event_notes, fail, find_note, grace, note_mut,
    notes, notes::Choice, rhythm, starts, technique,
};
use crate::{
    arrangement,
    engraving::grace_link,
    music::{
        Articulation, Event, EventKind, Fingering, Note, Pitch, Song, SpareNote, Tick, Track,
        Tuplet, TupletMember, TupletRatio, WrittenValue,
    },
    project::Project,
};

/// Lengths that can be written without a tie, from the longest.
const WRITABLE: [u32; 13] = [
    2880, 1920, 1440, 960, 720, 480, 360, 240, 180, 120, 90, 60, 30,
];
/// The finest plain position.
const FINEST: u32 = 30;
/// Slots of eighth, 16th and 32nd triplets.
const TRIPLETS: [(u32, i8); 3] = [(160, 3), (80, 4), (40, 5)];
const VOICES: u16 = 4;

/// A note as it sounds, with everything tied to it.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub ids: Vec<Uuid>,
    pub start: Tick,
    pub end: Tick,
    /// Start and end without the time lent to grace notes.
    pub written: (Tick, Tick),
    pub pitch: Pitch,
    pub velocity: u8,
    pub position: Option<Fingering>,
    pub grace: bool,
    /// Kept past the end of the song, where it does not count.
    pub spare: bool,
}

impl Block {
    /// The note that stands for the block in every edit.
    pub fn id(&self) -> Uuid {
        self.ids[0]
    }
}

/// Every note of a part in playing order.
pub fn blocks(project: &Project, view: View) -> Vec<Block> {
    let Ok(track) = view.track(project) else {
        return Vec::new();
    };
    let starts = starts(&project.song);
    // Time that grace notes borrow, by where it was taken.
    let mut before = HashMap::new();
    let mut after = HashMap::new();
    for event in &track.events {
        let Some(on_beat) = grace::borrows(event) else {
            continue;
        };
        if on_beat {
            after.insert(
                (event.measure, event.voice, rhythm::end(event)),
                event.duration_ticks,
            );
        } else {
            before.insert(
                (event.measure, event.voice, event.offset_ticks),
                event.duration_ticks,
            );
        }
    }
    let mut parts: HashMap<Uuid, (&Event, &Note)> = HashMap::new();
    let mut tied = HashSet::new();
    for event in &track.events {
        for note in event_notes(event) {
            parts.insert(note.id, (event, note));
            tied.extend(note.tie_to);
        }
    }
    let mut blocks = Vec::new();
    for event in &track.events {
        for note in event_notes(event).iter().filter(|n| !tied.contains(&n.id)) {
            let mut ids = vec![note.id];
            let (mut last, mut next) = (event, note.tie_to);
            while let Some((event, note)) = next.and_then(|id| parts.get(&id)) {
                ids.push(note.id);
                (last, next) = (event, note.tie_to);
            }
            let start = starts[event.measure as usize] + Tick::from(event.offset_ticks);
            let end = starts[last.measure as usize] + Tick::from(rhythm::end(last));
            let mut written = (start, end);
            let mut at = event.offset_ticks;
            while let Some(ticks) = after.get(&(event.measure, event.voice, at)) {
                at -= ticks;
                written.0 -= Tick::from(*ticks);
            }
            let mut at = rhythm::end(last);
            while let Some(ticks) = before.get(&(last.measure, last.voice, at)) {
                at += ticks;
                written.1 += Tick::from(*ticks);
            }
            blocks.push(Block {
                ids,
                start,
                end,
                written,
                pitch: note.pitch,
                velocity: note.velocity,
                position: view.fingering(project, note),
                grace: grace_link(note).is_some(),
                spare: false,
            });
        }
    }
    let end = starts.last().copied().unwrap_or(0);
    for spare in &track.spare {
        let start = end.saturating_add_signed(spare.start.into());
        let span = (start, start + Tick::from(spare.ticks));
        let guess = || super::fallback(view.tuning(project).ok()?, spare.note.pitch, &[]);
        blocks.push(Block {
            ids: vec![spare.note.id],
            start: span.0,
            end: span.1,
            written: span,
            pitch: spare.note.pitch,
            velocity: spare.note.velocity,
            position: stored(project, view, &spare.note).or_else(guess),
            grace: false,
            spare: true,
        });
    }
    blocks.sort_by_key(|block| (block.start, block.pitch));
    blocks
}

/// The position a note past the end was written or moved with.
fn stored(project: &Project, view: View, note: &Note) -> Option<Fingering> {
    let position = note.fingering.filter(|_| view.arrangement.is_none())?;
    (view.tuning(project).ok()?.pitch_at(position) == Ok(note.pitch)).then_some(position)
}

/// Copied notes. Times count from the first one.
#[derive(Clone)]
pub struct NoteClip {
    notes: Vec<(Tick, Tick, Note, Option<Fingering>)>,
    /// Where the copied notes started.
    pub start: Tick,
    pub length: Tick,
}

impl NoteClip {
    pub fn copy(project: &Project, view: View, ids: &[Uuid]) -> Result<Self> {
        let track = view.track(project)?;
        let chosen: Vec<_> = blocks(project, view)
            .into_iter()
            .filter(|block| !block.grace && block.ids.iter().any(|id| ids.contains(id)))
            .collect();
        let Some(base) = chosen.iter().map(|block| block.written.0).min() else {
            return fail("Select some notes to copy first.");
        };
        let names: HashMap<Uuid, Uuid> = chosen
            .iter()
            .flat_map(|block| block.ids.iter().map(|id| (*id, block.id())))
            .collect();
        let mut copied = Vec::new();
        for block in &chosen {
            let Some(mut note) = whole(track, block) else {
                continue;
            };
            note.articulations.retain_mut(|mark| match mark {
                Articulation::Transition { target, .. } => {
                    names.get(target).map(|id| *target = *id).is_some()
                }
                _ => true,
            });
            copied.push((
                block.written.0 - base,
                block.written.1 - base,
                note,
                block.position.filter(|_| !block.spare),
            ));
        }
        Ok(Self {
            start: base,
            length: copied.iter().map(|(_, end, ..)| *end).max().unwrap_or(0),
            notes: copied,
        })
    }
}

/// A block as a single note, with everything its parts carry.
pub(super) fn whole(track: &Track, block: &Block) -> Option<Note> {
    if block.spare {
        let spare = track.spare.iter().find(|item| item.note.id == block.id());
        return spare.map(|item| item.note.clone());
    }
    let mut note = find_note(track, block.id())?.1.clone();
    // What leads out of a tied note stands on its last part.
    if block.ids.len() > 1
        && let Some((_, last)) = block.ids.last().and_then(|id| find_note(track, *id))
    {
        note.articulations
            .extend(last.articulations.iter().filter(|m| leaves(m)).cloned());
    }
    Some(note)
}

/// Marks that lead away from the end of a note.
pub(super) fn leaves(mark: &Articulation) -> bool {
    matches!(
        mark,
        Articulation::Transition { .. } | Articulation::SlideOut { .. }
    )
}

/// The measure and offset of a tick.
pub fn place_at(starts: &[Tick], tick: Tick) -> Place {
    let measure = (starts.partition_point(|start| *start <= tick) - 1).min(starts.len() - 2);
    Place::new(measure as u32, (tick - starts[measure]) as u32)
}

/// Where each measure starts, going on past the end of the song with measures like the last one.
pub fn grown(song: &Song, until: Tick) -> Vec<Tick> {
    let mut starts = starts(song);
    let length = song
        .measures
        .last()
        .and_then(|measure| measure.meter.measure_ticks())
        .map_or(1920, Tick::from)
        .max(1);
    let mut end = starts.last().copied().unwrap_or(0);
    while end < until {
        end += length;
        starts.push(end);
    }
    starts
}

/// The parts of a stretch of time in each measure.
fn bars(starts: &[Tick], (from, to): (Tick, Tick)) -> Vec<(u32, u32, u32)> {
    let first = place_at(starts, from).measure as usize;
    (first..starts.len() - 1)
        .take_while(|measure| starts[*measure] < to)
        .map(|measure| {
            let (start, end) = (starts[measure], starts[measure + 1]);
            (
                measure as u32,
                (from.max(start) - start) as u32,
                (to.min(end) - start) as u32,
            )
        })
        .collect()
}

pub(super) const MISFIT: &str = "A note doesn't line up with the measure there. Choose another \
     grid, or move the notes to the grid first.";

/// A note outside the score, on its way to a new place.
struct Loose {
    parts: Vec<Note>,
    /// Length of the first part, which bends are drawn over.
    first: u32,
    span: (Tick, Tick),
}

/// A part of a measure for one chord.
struct Piece {
    offset: u32,
    ticks: u32,
    /// The triplet to create for it: start, slot length and note value.
    group: Option<(u32, u32, i8)>,
}

/// The pieces in each measure.
type Plan = Vec<(u32, Vec<Piece>)>;

fn overlapping(track: &Track, measure: u32, voice: u16, from: u32, to: u32) -> Vec<&Event> {
    track
        .events
        .iter()
        .filter(|event| {
            (event.measure, event.voice) == (measure, voice)
                && event.offset_ticks < to
                && rhythm::end(event) > from
        })
        .collect()
}

/// Whether a stretch is silent, or holds a chord of exactly this length to join.
fn fits(track: &Track, measure: u32, voice: u16, from: u32, to: u32) -> bool {
    let found = overlapping(track, measure, voice, from, to);
    found.iter().all(|event| event.kind == EventKind::Rest)
        || matches!(found.as_slice(), [event]
            if (event.offset_ticks, rhythm::end(event)) == (from, to) && !grace::is_grace(event))
}

fn groups(track: &Track, measure: u32, voice: u16) -> impl Iterator<Item = (u32, u32)> {
    track
        .tuplets
        .iter()
        .filter(move |group| (group.measure, group.voice) == (measure, voice))
        .filter_map(Tuplet::bounds)
}

/// Splits a stretch into lengths that can be written, if this voice has room for it.
fn pieces(
    track: &Track,
    bar: u32,
    voice: u16,
    (measure, from, to): (u32, u32, u32),
) -> Option<Vec<Piece>> {
    if track.performance.is_some() {
        return fits(track, measure, voice, from, to).then(|| {
            vec![Piece {
                offset: from,
                ticks: to - from,
                group: None,
            }]
        });
    }
    let mut pieces = Vec::new();
    let mut at = from;
    let mut add = |offset, ticks, group| {
        pieces.push(Piece {
            offset,
            ticks,
            group,
        });
    };
    while at < to {
        if let Some((_, member)) = rhythm::slot(track, Place::new(measure, at), voice) {
            let end = at + member.duration;
            if member.offset != at || end > to || !fits(track, measure, voice, at, end) {
                return None;
            }
            add(at, member.duration, None);
            at = end;
            continue;
        }
        let stop = groups(track, measure, voice)
            .map(|(start, _)| start)
            .filter(|start| *start > at)
            .fold(to, u32::min);
        let on = |unit: u32| at.is_multiple_of(unit) && stop.is_multiple_of(unit);
        let mut until = stop;
        if !on(FINEST) {
            let (unit, power) = TRIPLETS.into_iter().find(|(unit, _)| on(*unit))?;
            let cell = unit * 3;
            let start = at / cell * cell;
            if at > start || start + cell > stop {
                if start + cell > bar
                    || groups(track, measure, voice).any(|(a, b)| a < start + cell && b > start)
                    || overlapping(track, measure, voice, start, start + cell)
                        .iter()
                        .any(|event| event.kind != EventKind::Rest)
                {
                    return None;
                }
                let end = stop.min(start + cell);
                while at < end {
                    add(at, unit, Some((start, unit, power)));
                    at += unit;
                }
                continue;
            }
            until = at + (stop - at) / cell * cell;
        }
        while at < until {
            let ticks = WRITABLE.into_iter().find(|ticks| at + ticks <= until)?;
            if !fits(track, measure, voice, at, at + ticks) {
                return None;
            }
            add(at, ticks, None);
            at += ticks;
        }
    }
    Some(pieces)
}

fn track_mut(song: &mut Song, id: Uuid) -> Result<&mut Track> {
    song.tracks
        .iter_mut()
        .find(|track| track.id == id)
        .ok_or_else(|| EditError("This part no longer exists.".into()))
}

/// Merges rests and drops voices and triplets that hold nothing else.
fn tidy(song: &mut Song, id: Uuid, measure: u32) -> Result<()> {
    let track = track_mut(song, id)?;
    if track.performance.is_some() {
        return Ok(());
    }
    let mut voices = BTreeMap::new();
    for event in track.events.iter().filter(|e| e.measure == measure) {
        *voices.entry(event.voice).or_insert(false) |= event.kind != EventKind::Rest;
    }
    let Some((&first, _)) = voices.iter().next() else {
        return Ok(());
    };
    let sounding = voices.values().any(|sounds| *sounds);
    let keep = |voice: u16| voices[&voice] || (!sounding && voice == first);
    let busy: Vec<_> = track
        .events
        .iter()
        .filter(|event| event.measure == measure && event.kind != EventKind::Rest)
        .map(|event| (event.voice, event.offset_ticks))
        .collect();
    track.tuplets.retain(|group| {
        group.measure != measure
            || group.bounds().is_some_and(|(from, to)| {
                busy.iter()
                    .any(|(voice, at)| *voice == group.voice && (from..to).contains(at))
            })
    });
    let slots: Vec<_> = track
        .tuplets
        .iter()
        .filter(|group| group.measure == measure)
        .filter_map(|group| Some((group.voice, group.bounds()?)))
        .collect();
    track.events.retain(|event| {
        event.measure != measure
            || event.kind != EventKind::Rest
            || slots.iter().any(|(voice, (from, to))| {
                *voice == event.voice && (*from..*to).contains(&event.offset_ticks)
            })
    });
    let voices: Vec<_> = voices
        .keys()
        .copied()
        .filter(|voice| keep(*voice))
        .collect();
    for voice in voices {
        rhythm::fill_measure(song, id, measure, voice)?;
    }
    Ok(())
}

/// Puts a note into the score and returns the notes it became, tied together.
fn set_down(song: &mut Song, id: Uuid, starts: &[Tick], loose: Loose) -> Result<Vec<Uuid>> {
    let bars = bars(starts, loose.span);
    let track = track_mut(song, id)?;
    let recorded = track.performance.is_some();
    let highest = track.events.iter().map(|event| event.voice).max();
    let limit = highest
        .map_or(0, |voice| voice.saturating_add(1))
        .max(VOICES);
    let mut best: Option<(u32, u16, Plan)> = None;
    for voice in 0..=limit {
        let mut plan = Vec::new();
        let mut opened = 0;
        for &(measure, from, to) in &bars {
            let bar = (starts[measure as usize + 1] - starts[measure as usize]) as u32;
            let Some(pieces) = pieces(track, bar, voice, (measure, from, to)) else {
                break;
            };
            let mut here = track.events.iter().filter(|event| event.measure == measure);
            // A second voice in a measure is only for notes that need it.
            if !recorded && here.clone().next().is_some() && !here.any(|e| e.voice == voice) {
                opened += 1;
            }
            plan.push((measure, pieces));
        }
        if plan.len() == bars.len() && best.as_ref().is_none_or(|(least, ..)| opened < *least) {
            best = Some((opened, voice, plan));
        }
        if matches!(best, Some((0, ..))) {
            break;
        }
    }
    let Some((_, voice, plan)) = best else {
        return fail(MISFIT);
    };
    let mut parts = loose.parts;
    let mut leaving: Vec<Articulation> = Vec::new();
    if let Some(last) = parts.last_mut() {
        leaving.extend(last.articulations.iter().filter(|m| leaves(m)).cloned());
        last.articulations.retain(|mark| !leaves(mark));
    }
    let count = plan.iter().map(|(_, pieces)| pieces.len()).sum();
    parts.truncate(count);
    while parts.len() < count {
        parts.push(Note {
            id: Uuid::new_v4(),
            articulations: Vec::new(),
            ..parts[0].clone()
        });
    }
    for index in 0..count {
        parts[index].tie_to = parts.get(index + 1).map(|next| next.id);
    }
    parts[count - 1].articulations.extend(leaving);
    let ids: Vec<_> = parts.iter().map(|note| note.id).collect();
    let mut parts = parts.into_iter();
    for (measure, pieces) in plan {
        rhythm::fill_measure(song, id, measure, voice)?;
        let track = track_mut(song, id)?;
        for piece in pieces {
            let place = Place::new(measure, piece.offset);
            if let Some((start, unit, power)) = piece.group
                && rhythm::slot(track, place, voice).is_none()
            {
                open_triplet(track, (measure, voice), start, unit, power)?;
            }
            let Some(note) = parts.next() else {
                break;
            };
            let first = note.id == ids[0];
            let mut event = Event {
                measure,
                voice,
                offset_ticks: piece.offset,
                duration_ticks: piece.ticks,
                kind: EventKind::Chord(vec![note]),
            };
            if first {
                rhythm::rescale(&mut event, loose.first, piece.ticks);
            }
            let end = piece.offset + piece.ticks;
            let chord = track.events.iter_mut().find(|other| {
                (Place::of(other), other.voice) == (place, voice) && other.kind != EventKind::Rest
            });
            if let Some(chord) = chord {
                if let (EventKind::Chord(all), EventKind::Chord(new)) =
                    (&mut chord.kind, event.kind)
                {
                    all.extend(new);
                }
                continue;
            }
            if rhythm::slot(track, place, voice).is_some() {
                track.events.retain(|other| {
                    (other.measure, other.voice) != (measure, voice)
                        || !(piece.offset..end).contains(&other.offset_ticks)
                });
            } else if !recorded {
                let to = rhythm::clear(track, measure, voice, piece.offset, end)?;
                rhythm::fill(track, measure, voice, end, to);
            }
            rhythm::insert(track, event);
        }
    }
    Ok(ids)
}

fn open_triplet(
    track: &mut Track,
    (measure, voice): (u32, u16),
    start: u32,
    unit: u32,
    power: i8,
) -> Result<()> {
    let end = start + unit * 3;
    let to = rhythm::clear(track, measure, voice, start, end)?;
    rhythm::fill(track, measure, voice, end, to);
    let slots = [start, start + unit, start + unit * 2];
    for offset_ticks in slots {
        rhythm::insert(
            track,
            Event {
                measure,
                voice,
                offset_ticks,
                duration_ticks: unit,
                kind: EventKind::Rest,
            },
        );
    }
    track.tuplets.push(Tuplet {
        measure,
        voice,
        ratio: TupletRatio {
            actual: 3,
            normal: 2,
        },
        members: slots
            .map(|offset| TupletMember {
                note: None,
                offset,
                duration: unit,
                value: WrittenValue { power, dots: 0 },
            })
            .to_vec(),
    });
    Ok(())
}

/// What a note becomes. Notes that would not change are left alone.
pub(super) struct Move {
    pub block: Block,
    pub span: (Tick, Tick),
    pub pitch: Pitch,
}

/// A note's position in the view being edited, and in the part itself.
type Positions = (Option<Fingering>, Option<Fingering>);

/// Applies moves. `strict` refuses notes that would lose their string.
pub(super) fn replace_at(
    project: &mut Project,
    view: View,
    moves: Vec<Move>,
    strict: bool,
) -> Result<()> {
    let moves: Vec<_> = moves
        .into_iter()
        .filter(|item| item.span != item.block.written || item.pitch != item.block.pitch)
        .collect();
    if moves.is_empty() {
        return Ok(());
    }
    let starts = starts(&project.song);
    let end = *starts.last().unwrap_or(&0);
    for item in &moves {
        if !(0..=127).contains(&item.pitch.0) {
            return fail("That note is outside the playable range.");
        }
    }
    let (moves, crossing): (Vec<_>, Vec<_>) = moves
        .into_iter()
        .partition(|item| !item.block.spare && item.span.1 <= end);
    let returning = step_out(project, view, crossing, end)?;
    replace_inside(project, view, moves, strict)?;
    if !returning.is_empty() {
        add(project, view, returning, strict)?;
    }
    Ok(())
}

/// Keeps a note past the end of the song.
fn set_aside(
    project: &mut Project,
    view: View,
    end: Tick,
    (from, to): (Tick, Tick),
    mut note: Note,
) -> Result<()> {
    if arrangement::positions(view.tuning(project)?, note.pitch)
        .next()
        .is_none()
    {
        return Err(EditError(format!(
            "{} can't be played on this instrument.",
            note.pitch
        )));
    }
    let limit = Tick::from(SpareNote::LIMIT);
    if to - from > limit || from > end + limit {
        return fail("That is too far past the end of the song.");
    }
    note.tie_to = None;
    // Slides and hammer-ons need a neighbor in the score.
    note.articulations.retain(|mark| {
        !matches!(
            mark,
            Articulation::Transition { .. } | Articulation::GraceNote { .. }
        )
    });
    view.track_mut(project)?.spare.push(SpareNote {
        start: (from as i64 - end as i64) as i32,
        ticks: (to - from) as u32,
        note,
    });
    Ok(())
}

/// A new note: when it sounds, and the position it should keep if that is free.
pub(super) type Fresh = ((Tick, Tick), Note, Option<Fingering>);

/// Moves notes across the end of the song, or past it. Returns the ones that come into the score.
fn step_out(project: &mut Project, view: View, moves: Vec<Move>, end: Tick) -> Result<Vec<Fresh>> {
    if moves.is_empty() {
        return Ok(Vec::new());
    }
    let original = View {
        arrangement: None,
        ..view
    };
    let mut taken = Vec::new();
    for item in &moves {
        let track = view.track(project)?;
        let Some(mut note) = whole(track, &item.block) else {
            return fail("That note no longer exists.");
        };
        // Bends are drawn over the first part of a tied note.
        let first = find_note(track, item.block.id()).map_or(
            (item.block.written.1 - item.block.written.0) as u32,
            |(event, _)| event.duration_ticks,
        );
        let ticks = (item.span.1 - item.span.0) as u32;
        let mut event = Event {
            measure: 0,
            voice: 0,
            offset_ticks: 0,
            duration_ticks: ticks,
            kind: EventKind::Chord(vec![note]),
        };
        rhythm::rescale(&mut event, first, ticks);
        let EventKind::Chord(mut notes) = event.kind else {
            continue;
        };
        note = notes.remove(0);
        // The string stays the same if it can.
        let shift = item.pitch.0 - item.block.pitch.0;
        note.pitch = item.pitch;
        note.fingering = note.fingering.and_then(|old| {
            let fret = u16::try_from(old.fret as i16 + shift).ok()?;
            let position = Fingering { fret, ..old };
            let tuning = original.tuning(project).ok()?;
            (tuning.pitch_at(position) == Ok(item.pitch)).then_some(position)
        });
        taken.push((item.span, note));
    }
    erase(
        project,
        view,
        moves.into_iter().map(|item| item.block).collect(),
    )?;
    let mut inside = Vec::new();
    for (span, mut note) in taken {
        if span.1 <= end {
            let position = stored(project, view, &note);
            note.fingering = None;
            inside.push((span, note, position));
        } else {
            set_aside(project, view, end, span, note)?;
        }
    }
    Ok(inside)
}

/// Takes notes away, wherever they are.
pub(super) fn erase(project: &mut Project, view: View, blocks: Vec<Block>) -> Result<()> {
    let starts = starts(&project.song);
    let (spare, blocks): (Vec<_>, Vec<_>) = blocks.into_iter().partition(|block| block.spare);
    let track = view.track_mut(project)?;
    let gone: HashSet<Uuid> = spare.iter().map(Block::id).collect();
    track.spare.retain(|item| !gone.contains(&item.note.id));
    if blocks.is_empty() {
        return Ok(());
    }
    let touched: BTreeSet<u32> = blocks
        .iter()
        .flat_map(|block| bars(&starts, block.written))
        .map(|(measure, ..)| measure)
        .collect();
    notes::remove(
        track,
        blocks.into_iter().flat_map(|block| block.ids).collect(),
    );
    let lifted = grace::lift(track, |event| touched.contains(&event.measure));
    for measure in touched {
        tidy(&mut project.song, view.track, measure)?;
    }
    grace::reseat(&mut project.song, view.track, lifted)
}

/// Writes notes past the end that fit now that the song has a new last measure. Notes that
/// can't be written there stay beside the score.
pub(super) fn absorb(project: &mut Project, added: usize) -> Result<()> {
    let starts = starts(&project.song);
    let end = *starts.last().unwrap_or(&0);
    let length = (end - starts[added]) as i32;
    let tracks: Vec<Uuid> = project.song.tracks.iter().map(|track| track.id).collect();
    for track in tracks {
        let view = View {
            track,
            arrangement: None,
        };
        let mut fresh: Vec<Fresh> = Vec::new();
        for spare in &mut view.track_mut(project)?.spare {
            spare.start = (spare.start - length).max(-(SpareNote::LIMIT as i32));
        }
        for spare in &view.track(project)?.spare {
            let from = end.saturating_add_signed(spare.start.into());
            let span = (from, from + Tick::from(spare.ticks));
            if span.1 <= end {
                let position = stored(project, view, &spare.note);
                let mut note = spare.note.clone();
                note.fingering = None;
                fresh.push((span, note, position));
            }
        }
        if fresh.is_empty() {
            continue;
        }
        let ids: HashSet<Uuid> = fresh.iter().map(|(_, note, _)| note.id).collect();
        let mut enter = |notes: Vec<Fresh>| {
            let ids: HashSet<Uuid> = notes.iter().map(|(_, note, _)| note.id).collect();
            let before = project.song.clone();
            view.track_mut(project)?
                .spare
                .retain(|item| !ids.contains(&item.note.id));
            let added = add(project, view, notes, false);
            if added.is_err() {
                project.song = before;
            }
            added.map(|_| ())
        };
        if enter(fresh.clone()).is_err() {
            for item in fresh {
                let _ = enter(vec![item]);
            }
        }
        // Saved arrangements need positions for them too.
        let new: Vec<_> = blocks(project, view)
            .into_iter()
            .filter(|block| !block.spare && ids.contains(&block.id()))
            .collect();
        let views: Vec<_> = project
            .arrangements
            .iter()
            .filter(|item| item.track_id == track)
            .map(|item| View {
                track,
                arrangement: Some(item.id),
            })
            .collect();
        for view in views {
            let holds: Vec<_> = new
                .iter()
                .map(|block| Hold {
                    ids: block.ids.clone(),
                    old: None,
                    shift: 0,
                    needed: false,
                })
                .collect();
            settle(project, view, &holds, false)?;
        }
    }
    Ok(())
}

fn replace_inside(project: &mut Project, view: View, moves: Vec<Move>, strict: bool) -> Result<()> {
    if moves.is_empty() {
        return Ok(());
    }
    let starts = starts(&project.song);
    let original = View {
        arrangement: None,
        ..view
    };
    let old: Vec<_> = moves
        .iter()
        .map(|item| {
            let note = find_note(view.track(project)?, item.block.id()).map(|(_, note)| note);
            Ok((
                item.block.position,
                note.and_then(|note| original.fingering(project, note)),
            ))
        })
        .collect::<Result<_>>()?;
    let (timed, tuned): (Vec<_>, Vec<_>) = moves
        .iter()
        .enumerate()
        .partition(|(_, item)| item.span != item.block.written);
    let mut chains: Vec<Vec<Uuid>> = moves.iter().map(|item| item.block.ids.clone()).collect();
    for (_, item) in &tuned {
        let track = view.track_mut(project)?;
        for id in &item.block.ids {
            if let Some(note) = note_mut(track, *id) {
                note.pitch = item.pitch;
            }
        }
    }
    if !timed.is_empty() {
        let ids: HashSet<Uuid> = timed
            .iter()
            .flat_map(|(_, item)| item.block.ids.iter().copied())
            .collect();
        let touched: BTreeSet<u32> = timed
            .iter()
            .flat_map(|(_, item)| [item.block.written, item.span])
            .flat_map(|span| bars(&starts, span))
            .map(|(measure, ..)| measure)
            .collect();
        // Grace notes step aside and come back in front of the notes they lead to.
        let lifted = grace::lift(view.track_mut(project)?, |event| {
            touched.contains(&event.measure)
                || event_notes(event)
                    .iter()
                    .any(|note| grace_link(note).is_some_and(|(target, _)| ids.contains(&target)))
        });
        let track = view.track_mut(project)?;
        let recorded = track.performance.is_some();
        let mut taken: HashMap<Uuid, (u32, Note)> = HashMap::new();
        track.events.retain_mut(|event| {
            let ticks = event.duration_ticks;
            let EventKind::Chord(notes) = &mut event.kind else {
                return true;
            };
            notes.retain(|note| {
                let stay = !ids.contains(&note.id);
                if !stay {
                    taken.insert(note.id, (ticks, note.clone()));
                }
                stay
            });
            if notes.is_empty() {
                event.kind = EventKind::Rest;
                return !recorded;
            }
            true
        });
        for measure in &touched {
            tidy(&mut project.song, view.track, *measure)?;
        }
        let mut order: Vec<_> = timed.iter().collect();
        order.sort_by_key(|(_, item)| (item.span, item.pitch));
        for (index, item) in order {
            let mut parts = Vec::new();
            let mut first = 0;
            for id in &item.block.ids {
                if let Some((ticks, mut note)) = taken.remove(id) {
                    if parts.is_empty() {
                        first = ticks;
                    }
                    note.pitch = item.pitch;
                    note.fingering = None;
                    parts.push(note);
                }
            }
            if parts.is_empty() {
                return fail("That note no longer exists.");
            }
            chains[*index] = set_down(
                &mut project.song,
                view.track,
                &starts,
                Loose {
                    parts,
                    first,
                    span: item.span,
                },
            )?;
        }
        grace::reseat(&mut project.song, view.track, lifted)?;
    }
    let changed: Vec<Uuid> = chains.iter().flatten().copied().collect();
    drop_distant_links(view.track_mut(project)?, &starts, &changed);
    technique::relink(view.track_mut(project)?, &changed);
    let shift: Vec<i16> = moves
        .iter()
        .map(|item| item.pitch.0 - item.block.pitch.0)
        .collect();
    let strings = |pick: fn(&Positions) -> Option<Fingering>| {
        chains
            .iter()
            .zip(&old)
            .zip(&shift)
            .map(|((ids, old), shift)| Hold {
                ids: ids.clone(),
                old: pick(old),
                shift: *shift,
                needed: pick(old).is_some() || *shift != 0,
            })
            .collect::<Vec<_>>()
    };
    settle(project, view, &strings(|old| old.0), strict)?;
    settle_elsewhere(project, view, &strings(|old| old.1))
}

/// A hammer-on or slide leads to the note right after it. Moving either ends it.
fn drop_distant_links(track: &mut Track, starts: &[Tick], changed: &[Uuid]) {
    let changed: HashSet<_> = changed.iter().copied().collect();
    let spans: HashMap<Uuid, (u16, Tick)> = track
        .events
        .iter()
        .flat_map(|event| {
            let start = starts[event.measure as usize] + Tick::from(event.offset_ticks);
            event_notes(event)
                .iter()
                .map(move |note| (note.id, (event.voice, start)))
        })
        .collect();
    for event in &mut track.events {
        let end = starts[event.measure as usize] + Tick::from(rhythm::end(event));
        let voice = event.voice;
        let EventKind::Chord(notes) = &mut event.kind else {
            continue;
        };
        for note in notes {
            let own = changed.contains(&note.id);
            note.articulations.retain(|mark| match mark {
                Articulation::Transition { target, .. } if own || changed.contains(target) => {
                    spans.get(target) == Some(&(voice, end))
                }
                _ => true,
            });
        }
    }
}

/// A changed note that needs a string.
struct Hold {
    ids: Vec<Uuid>,
    old: Option<Fingering>,
    /// Semitones since it had the old position.
    shift: i16,
    needed: bool,
}

/// Gives changed notes a string: the one they had, or else the best free one.
fn settle(project: &mut Project, view: View, holds: &[Hold], strict: bool) -> Result<()> {
    let starts = starts(&project.song);
    for id in holds.iter().flat_map(|hold| &hold.ids) {
        view.clear_fingering(project, *id)?;
    }
    let mut waiting = Vec::new();
    for hold in holds {
        let track = view.track(project)?;
        let Some((event, note)) = find_note(track, hold.ids[0]) else {
            continue;
        };
        let Some((last, _)) = hold.ids.last().and_then(|id| find_note(track, *id)) else {
            continue;
        };
        let place = Place::of(event);
        let from = starts[event.measure as usize] + Tick::from(event.offset_ticks);
        let to = starts[last.measure as usize] + Tick::from(rhythm::end(last));
        let pitch = note.pitch;
        let kept = hold.old.and_then(|old| {
            let fret = u16::try_from(old.fret as i16 + hold.shift).ok()?;
            let position = Fingering { fret, ..old };
            (view.tuning(project).ok()?.pitch_at(position) == Ok(pitch)).then_some(position)
        });
        let used = notes::used_strings(project, view, track, &starts, (from, to), &hold.ids);
        match kept.filter(|position| !used.contains(&position.string)) {
            Some(position) => {
                for id in &hold.ids {
                    view.set_fingering(project, *id, position)?;
                }
            }
            None => waiting.push((hold, place, (from, to), pitch)),
        }
    }
    for (hold, place, (from, to), pitch) in waiting {
        if view
            .track(project)
            .ok()
            .and_then(|track| find_note(track, hold.ids[0]))
            .is_some_and(|(_, note)| view.fingering(project, note).is_some())
        {
            // It got a string while making room for another one.
            continue;
        }
        let tuning = view.tuning(project)?;
        let used = notes::used_strings(
            project,
            view,
            view.track(project)?,
            &starts,
            (from, to),
            &hold.ids,
        );
        let choices: Vec<_> = arrangement::positions(tuning, pitch)
            .map(|position| Choice {
                position,
                busy: used.contains(&position.string),
            })
            .collect();
        let best = notes::suggest(
            project,
            view,
            place,
            (to - from) as u32,
            &choices,
            &hold.ids,
        );
        match best {
            Some(position) => {
                for id in &hold.ids {
                    view.set_fingering(project, *id, position)?;
                }
            }
            None if !hold.needed || !strict => {}
            None if choices.is_empty() => {
                return Err(EditError(format!(
                    "{pitch} can't be played on this instrument."
                )));
            }
            None if trade(project, view, &starts, holds, hold)? => {}
            None => {
                return Err(EditError(format!(
                    "No string is free for {pitch} there. Another note is still playing."
                )));
            }
        }
    }
    Ok(())
}

/// Lets changed notes that sound together share out their strings anew, so that one of them finds
/// a place. Other notes keep theirs.
fn trade(
    project: &mut Project,
    view: View,
    starts: &[Tick],
    holds: &[Hold],
    stuck: &Hold,
) -> Result<bool> {
    /// More notes than this are never rearranged at once.
    const MOST: usize = 24;
    let track = view.track(project)?;
    let span = |hold: &Hold| {
        let (first, _) = find_note(track, hold.ids[0])?;
        let (last, _) = find_note(track, *hold.ids.last()?)?;
        let at = |event: &Event| starts[event.measure as usize] + Tick::from(event.offset_ticks);
        Some((at(first), at(last) + Tick::from(last.duration_ticks)))
    };
    let mut around: Vec<_> = holds.iter().filter_map(|h| Some((h, span(h)?))).collect();
    let Some(index) = around.iter().position(|(hold, _)| hold.ids == stuck.ids) else {
        return Ok(false);
    };
    let mut group = vec![around.swap_remove(index)];
    let mut next = 0;
    while let Some(&(_, (from, to))) = group.get(next) {
        let (near, rest) = around
            .into_iter()
            .partition(|(_, span)| span.0 < to && span.1 > from);
        around = rest;
        group.extend::<Vec<_>>(near);
        next += 1;
    }
    if group.len() > MOST {
        return Ok(false);
    }
    let ids: Vec<Uuid> = group.iter().flat_map(|(h, _)| h.ids.clone()).collect();
    let tuning = view.tuning(project)?;
    let mut seats = Vec::new();
    for (hold, span) in &group {
        let Some((_, note)) = find_note(track, hold.ids[0]) else {
            continue;
        };
        let used = notes::used_strings(project, view, track, starts, *span, &ids);
        let mut choices: Vec<_> = arrangement::positions(tuning, note.pitch)
            .filter(|position| !used.contains(&position.string))
            .collect();
        let near = hold.old.map_or(0, |old| old.fret);
        choices.sort_by_key(|position| position.fret.abs_diff(near));
        seats.push((hold.ids.clone(), *span, choices));
    }
    // The notes with the fewest places choose first.
    seats.sort_by_key(|(_, span, choices)| (choices.len(), span.0));
    let mut taken = Vec::new();
    let mut tries = 20_000;
    if !seat(&seats, &mut taken, &mut tries) {
        return Ok(false);
    }
    for ((ids, ..), position) in seats.iter().zip(taken) {
        for id in ids {
            view.clear_fingering(project, *id)?;
            view.set_fingering(project, *id, position)?;
        }
    }
    Ok(true)
}

/// A note with its time and the places it could take.
type Seat = (Vec<Uuid>, (Tick, Tick), Vec<Fingering>);

/// Finds a place for each note so that no two share a string at the same time.
fn seat(seats: &[Seat], taken: &mut Vec<Fingering>, tries: &mut u32) -> bool {
    let Some((_, span, choices)) = seats.get(taken.len()) else {
        return true;
    };
    for choice in choices {
        if *tries == 0 {
            return false;
        }
        *tries -= 1;
        let clash = seats.iter().zip(taken.iter()).any(|((_, other, _), at)| {
            at.string == choice.string && other.0 < span.1 && other.1 > span.0
        });
        if !clash {
            taken.push(*choice);
            if seat(seats, taken, tries) {
                return true;
            }
            taken.pop();
        }
    }
    false
}

/// Keeps the other views of a part usable after an edit in one of them.
fn settle_elsewhere(project: &mut Project, view: View, holds: &[Hold]) -> Result<()> {
    // New tied parts sit where their first part does.
    for item in project
        .arrangements
        .iter_mut()
        .filter(|item| item.track_id == view.track && Some(item.id) != view.arrangement)
    {
        for hold in holds {
            if let Some(position) = item.fingerings.get(&hold.ids[0]).copied() {
                for id in &hold.ids[1..] {
                    item.fingerings.insert(*id, position);
                }
            }
        }
    }
    let original = View {
        arrangement: None,
        ..view
    };
    if view.arrangement.is_none() || original.tuning(project).is_err() {
        return Ok(());
    }
    settle(project, original, holds, false)
}

/// The nearest grid line, counted from the start of the measure.
pub fn snap(starts: &[Tick], tick: Tick, grid: u32) -> Tick {
    let place = place_at(starts, tick);
    let start = starts[place.measure as usize];
    let end = starts[place.measure as usize + 1];
    let grid = Tick::from(grid.max(1));
    let offset = Tick::from(place.offset);
    (start + (offset + grid / 2) / grid * grid).min(end)
}

pub(super) fn chosen(project: &Project, view: View, ids: &[Uuid]) -> Result<Vec<Block>> {
    let ids: HashSet<_> = ids.iter().collect();
    let found: Vec<_> = blocks(project, view)
        .into_iter()
        .filter(|block| block.ids.iter().any(|id| ids.contains(id)))
        .collect();
    if found.is_empty() {
        return fail("Select a note first.");
    }
    Ok(found)
}

/// Grace notes have no time of their own.
pub(super) fn timed(blocks: Vec<Block>) -> Result<Vec<Block>> {
    let timed: Vec<_> = blocks.into_iter().filter(|block| !block.grace).collect();
    if timed.is_empty() {
        return fail("A grace note follows its main note. Move or change that note instead.");
    }
    Ok(timed)
}

pub(super) fn near(project: &Project, blocks: &[Block]) -> Place {
    let first = blocks.iter().map(|block| block.start).min().unwrap_or(0);
    spot(&starts(&project.song), first)
}

/// The place of a tick, or the last measure if the song ends before it.
pub(super) fn spot(starts: &[Tick], tick: Tick) -> Place {
    let end = starts.last().copied().unwrap_or(0);
    if tick < end {
        place_at(starts, tick)
    } else {
        Place::new((starts.len() - 2) as u32, 0)
    }
}

impl<L> History<L> {
    /// Writes a note anywhere, at a chosen position or the best free one. Returns its first part.
    pub fn draw(
        &mut self,
        project: &mut Project,
        view: View,
        at: Tick,
        ticks: u32,
        pitch: Pitch,
        position: Option<Fingering>,
    ) -> Result<Uuid> {
        let starts = starts(&project.song);
        let place = spot(&starts, at);
        self.run(project, "Write note", place, |project| {
            view.tuning(project)?;
            let end = *starts.last().unwrap_or(&0);
            let span = span(at, ticks, end);
            let note = plain_note(view.track(project)?, &starts, at, pitch);
            if at < end
                && let Some(position) = position
            {
                let track = view.track(project)?;
                let used = notes::used_strings(project, view, track, &starts, span, &[]);
                if used.contains(&position.string) {
                    return fail(BUSY);
                }
            }
            Ok(put(project, view, vec![(span, note, position)])?[0])
        })
    }

    /// Moves notes in time and pitch together.
    pub fn shift_notes(
        &mut self,
        project: &mut Project,
        view: View,
        ids: &[Uuid],
        ticks: i64,
        semitones: i16,
    ) -> Result<()> {
        let blocks = chosen(project, view, ids)?;
        if ticks != 0 {
            timed(blocks.clone())?;
        }
        self.run(project, "Move notes", near(project, &blocks), |project| {
            let moves = blocks
                .into_iter()
                .map(|block| {
                    let ticks = if block.grace { 0 } else { ticks };
                    let at = |tick: Tick| {
                        tick.checked_add_signed(ticks)
                            .ok_or_else(|| EditError("The song starts here.".into()))
                    };
                    Ok(Move {
                        span: (at(block.written.0)?, at(block.written.1)?),
                        pitch: Pitch(block.pitch.0.saturating_add(semitones)),
                        block,
                    })
                })
                .collect::<Result<_>>()?;
            replace_at(project, view, moves, true)
        })
    }

    /// Moves the end of notes. None gets shorter than `least`.
    pub fn stretch_notes(
        &mut self,
        project: &mut Project,
        view: View,
        ids: &[Uuid],
        ticks: i64,
        least: u32,
    ) -> Result<()> {
        self.respan(project, view, ids, |(start, end)| {
            let least = Tick::from(least.max(1)).min(end - start);
            let end = end.saturating_add_signed(ticks);
            (start, end.max(start + least))
        })
    }

    /// Gives notes one length.
    pub fn size_notes(
        &mut self,
        project: &mut Project,
        view: View,
        ids: &[Uuid],
        ticks: u32,
    ) -> Result<()> {
        self.respan(project, view, ids, |(start, _)| {
            (start, start + Tick::from(ticks))
        })
    }

    fn respan(
        &mut self,
        project: &mut Project,
        view: View,
        ids: &[Uuid],
        change: impl Fn((Tick, Tick)) -> (Tick, Tick),
    ) -> Result<()> {
        let blocks = timed(chosen(project, view, ids)?)?;
        self.run(
            project,
            "Change length",
            near(project, &blocks),
            |project| {
                let end = *starts(&project.song).last().unwrap_or(&0);
                // A note that starts in the song ends with it.
                let change = |span| {
                    let (from, to) = change(span);
                    (from, if from < end { to.min(end) } else { to })
                };
                let moves = blocks
                    .into_iter()
                    .map(|block| Move {
                        span: change(block.written),
                        pitch: block.pitch,
                        block,
                    })
                    .collect();
                replace_at(project, view, moves, true)
            },
        )
    }

    /// Moves starts and lengths to the grid.
    pub fn tidy_notes(
        &mut self,
        project: &mut Project,
        view: View,
        ids: &[Uuid],
        grid: u32,
    ) -> Result<()> {
        let blocks = timed(chosen(project, view, ids)?)?;
        self.run(project, "Move to grid", near(project, &blocks), |project| {
            let starts = starts(&project.song);
            let last = *starts.last().unwrap_or(&0);
            let step = Tick::from(grid.max(1));
            let mut moves: Vec<_> = blocks
                .into_iter()
                .map(|block| {
                    let (from, to) = block.written;
                    if block.spare {
                        let start = snap(&grown(&project.song, to + 1), from, grid);
                        let length = ((to - from + step / 2) / step * step).max(step);
                        return Move {
                            span: (start, start + length),
                            pitch: block.pitch,
                            block,
                        };
                    }
                    let mut start = snap(&starts, from, grid);
                    if start >= last {
                        start = snap(&starts, from.saturating_sub(step / 2 + 1), grid);
                    }
                    let length = ((to - from + step / 2) / step * step).max(step);
                    Move {
                        span: (start, (start + length).min(last)),
                        pitch: block.pitch,
                        block,
                    }
                })
                .collect();
            // Played notes often overlap a little. The next note on a string ends the last one.
            let ours: HashSet<Uuid> = moves.iter().map(|item| item.block.id()).collect();
            let mut onsets: Vec<(u32, Tick)> = moves
                .iter()
                .filter(|item| !item.block.spare)
                .filter_map(|item| Some((item.block.position?.string, item.span.0)))
                .collect();
            onsets.extend(
                self::blocks(project, view)
                    .iter()
                    .filter(|block| !block.spare && !ours.contains(&block.id()))
                    .filter_map(|block| Some((block.position?.string, block.start))),
            );
            onsets.sort_unstable();
            for item in moves.iter_mut().filter(|item| !item.block.spare) {
                if let Some(position) = item.block.position {
                    let next =
                        onsets.partition_point(|onset| *onset <= (position.string, item.span.0));
                    if let Some((_, start)) = onsets
                        .get(next)
                        .filter(|(string, _)| *string == position.string)
                    {
                        item.span.1 = item.span.1.min(*start);
                    }
                }
            }
            let recorded = view.track(project)?.performance.is_some();
            replace_at(project, view, moves, !recorded)
        })
    }

    /// Sets how hard notes are played, from 1 to 127.
    pub fn loudness(
        &mut self,
        project: &mut Project,
        view: View,
        levels: &[(Uuid, u8)],
    ) -> Result<()> {
        let ids: Vec<_> = levels.iter().map(|(id, _)| *id).collect();
        let blocks = chosen(project, view, &ids)?;
        self.run(
            project,
            "Change loudness",
            near(project, &blocks),
            |project| {
                let track = view.track_mut(project)?;
                for block in &blocks {
                    let level = levels.iter().find(|(id, _)| block.ids.contains(id));
                    for id in &block.ids {
                        if let (Some((_, level)), Some(note)) = (level, note_mut(track, *id)) {
                            note.velocity = (*level).clamp(1, 127);
                        }
                    }
                }
                for spare in &mut track.spare {
                    if let Some((_, level)) = levels.iter().find(|(id, _)| *id == spare.note.id) {
                        spare.note.velocity = (*level).clamp(1, 127);
                    }
                }
                Ok(())
            },
        )
    }

    pub fn delete_notes(&mut self, project: &mut Project, view: View, ids: &[Uuid]) -> Result<()> {
        let blocks = chosen(project, view, ids)?;
        self.run(project, "Delete notes", near(project, &blocks), |project| {
            erase(project, view, blocks)
        })
    }

    /// Adds copied notes from a place on, next to what is there. Returns the new notes.
    pub fn paste_notes(
        &mut self,
        project: &mut Project,
        view: View,
        at: Tick,
        clip: &NoteClip,
    ) -> Result<Vec<Uuid>> {
        self.copy_to(project, view, "Paste", at, clip)
    }

    /// Like pasting, for a copy that never was on the clipboard.
    pub fn duplicate(
        &mut self,
        project: &mut Project,
        view: View,
        at: Tick,
        clip: &NoteClip,
    ) -> Result<Vec<Uuid>> {
        self.copy_to(project, view, "Duplicate", at, clip)
    }

    fn copy_to(
        &mut self,
        project: &mut Project,
        view: View,
        label: &'static str,
        at: Tick,
        clip: &NoteClip,
    ) -> Result<Vec<Uuid>> {
        let starts = starts(&project.song);
        self.run(project, label, spot(&starts, at), |project| {
            let ids: HashMap<Uuid, Uuid> = clip
                .notes
                .iter()
                .map(|(_, _, note, _)| (note.id, Uuid::new_v4()))
                .collect();
            let new = clip
                .notes
                .iter()
                .map(|(from, to, note, position)| {
                    let mut note = note.clone();
                    note.id = ids[&note.id];
                    note.tie_to = None;
                    note.fingering = None;
                    for mark in &mut note.articulations {
                        if let Articulation::Transition { target, .. } = mark
                            && let Some(id) = ids.get(target)
                        {
                            *target = *id;
                        }
                    }
                    ((at + from, at + to), note, *position)
                })
                .collect();
            put(project, view, new)
        })
    }
}

/// The stretch of a new note. One that starts in the song ends with it.
pub(super) fn span(at: Tick, ticks: u32, end: Tick) -> (Tick, Tick) {
    let to = at + Tick::from(ticks);
    (at, if at < end { to.min(end) } else { to })
}

/// A new note as loud as the one before it.
pub(super) fn plain_note(track: &Track, starts: &[Tick], at: Tick, pitch: Pitch) -> Note {
    let outside = starts.last().is_none_or(|end| at >= *end);
    let place = spot(starts, at);
    let velocity = track
        .events
        .iter()
        .rfind(|event| (outside || Place::of(event) <= place) && !event_notes(event).is_empty())
        .map_or(notes::VELOCITY, |event| event_notes(event)[0].velocity);
    Note {
        spelling: None,
        id: Uuid::new_v4(),
        pitch,
        fingering: None,
        velocity,
        tie_to: None,
        articulations: Vec::new(),
    }
}

/// Adds new notes to the score, or beside it if they don't fit in the song. Returns their first
/// parts in the same order.
pub(super) fn put(project: &mut Project, view: View, new: Vec<Fresh>) -> Result<Vec<Uuid>> {
    let end = *starts(&project.song).last().unwrap_or(&0);
    let ids = new.iter().map(|(_, note, _)| note.id).collect();
    let (inside, outside): (Vec<Fresh>, Vec<Fresh>) =
        new.into_iter().partition(|((_, to), ..)| *to <= end);
    for (span, note, position) in outside {
        let fingering = position.filter(|_| view.arrangement.is_none());
        set_aside(project, view, end, span, Note { fingering, ..note })?;
    }
    if !inside.is_empty() {
        add(project, view, inside, true)?;
    }
    Ok(ids)
}

/// Adds new notes and returns their first parts.
fn add(project: &mut Project, view: View, new: Vec<Fresh>, strict: bool) -> Result<Vec<Uuid>> {
    let starts = starts(&project.song);
    let touched: BTreeSet<u32> = new
        .iter()
        .flat_map(|(span, ..)| bars(&starts, *span))
        .map(|(measure, ..)| measure)
        .collect();
    let lifted = grace::lift(view.track_mut(project)?, |event| {
        touched.contains(&event.measure)
    });
    for measure in touched {
        tidy(&mut project.song, view.track, measure)?;
    }
    let mut holds = Vec::new();
    for (span, note, old) in new {
        let first = bars(&starts, span).first().map_or(0, |(_, a, b)| b - a);
        let ids = set_down(
            &mut project.song,
            view.track,
            &starts,
            Loose {
                parts: vec![note],
                first,
                span,
            },
        )?;
        holds.push(Hold {
            ids,
            old,
            shift: 0,
            needed: true,
        });
    }
    grace::reseat(&mut project.song, view.track, lifted)?;
    let changed: Vec<_> = holds.iter().flat_map(|hold| hold.ids.clone()).collect();
    drop_distant_links(view.track_mut(project)?, &starts, &changed);
    settle(project, view, &holds, strict)?;
    settle_elsewhere(project, view, &holds)?;
    Ok(holds.into_iter().map(|hold| hold.ids[0]).collect())
}
