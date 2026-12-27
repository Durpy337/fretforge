//! Compiles the written score to bounded, paired note events on the expanded time axis.
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use uuid::Uuid;

use super::{
    articulation::{Attributes, Effect, Modulation},
    performance::Lane,
    repeats::PlaybackMap,
};
use crate::{
    music::{Articulation, EventKind, Note, Song, TICKS_PER_QUARTER, Tick, TransitionTechnique},
    recording::{Milliseconds, Recording, reference::ReferenceMap, sync::SyncScore},
    transport::Timeline,
};

pub const MAX_TRACKS: usize = 32;
const MAX_NOTES: usize = 300_000;
/// Sounds without a muted recording imitate a palm mute with a shorter and softer note.
const MUTE_LENGTH: f64 = 0.50;
const MUTE_VELOCITY: f32 = 0.73;
const MAX_MODULATION_POINTS: usize = 1_000_000;

/// A palm mute at its written length and strength, for sounds that damp the string themselves.
#[derive(Clone, Copy, Debug)]
pub struct PalmMute {
    pub velocity: u8,
    pub off: f64,
}

pub struct ScheduledNote {
    /// Written note that starts this attack. A tie chain uses the first note's ID.
    pub source_note: Uuid,
    pub track: usize,
    pub key: u8,
    pub velocity: u8,
    pub on: f64,
    pub off: f64,
    pub on_tick: Tick,
    /// Gate before the channel sustain pedal extends the sounding note.
    pub gate_tick: Tick,
    pub sounding_end_tick: Tick,
    /// Set for a palm-muted note. `velocity` and `off` then hold the imitation.
    pub mute: Option<PalmMute>,
    pub(super) short_grace_curve: bool,
    pub(super) modulation: Vec<Modulation>,
    performance: Option<Arc<Lane>>,
}

impl ScheduledNote {
    /// Pitch offset in cents and gain at a fractional tick in expanded playback order.
    pub fn modulation_at(&self, tick: f64) -> (f32, f32) {
        let initial = self
            .performance
            .as_ref()
            .map_or((0.0, 1.0), |lane| lane.modulation_at(tick));
        self.modulation
            .iter()
            .map(|effect| effect.value(tick))
            .fold(initial, |(pitch, gain), (offset, scale)| {
                (pitch + offset, gain * scale)
            })
    }

    /// The last moment any sound may hold this note.
    pub(super) fn last_off(&self) -> f64 {
        self.mute.map_or(self.off, |mute| mute.off.max(self.off))
    }

    pub fn has_note_modulation(&self) -> bool {
        !self.modulation.is_empty()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub seconds: f64,
    pub note: usize,
    pub attack: bool,
}

pub struct Sequence {
    pub timeline: Timeline,
    pub order: PlaybackMap,
    pub notes: Vec<ScheduledNote>,
    pub events: Vec<Event>,
    seek_tree: Vec<f64>,
    reference: Option<ReferenceMap>,
    pub skipped_pitches: usize,
    pub track_count: usize,
    /// Tracks written for seven or more strings.
    pub(super) extended: Vec<bool>,
    pub(super) has_short_grace_curves: bool,
}

struct Raw<'a> {
    track: usize,
    written: Tick,
    on: Tick,
    off: Tick,
    note: &'a Note,
}

struct Draft {
    source_note: Uuid,
    track: usize,
    string: Option<u32>,
    key: u8,
    velocity: u8,
    full_velocity: u8,
    on: Tick,
    off: Tick,
    attributes: Attributes,
    short_grace_curve: bool,
    tied: bool,
}

impl Sequence {
    pub fn new(song: &Song) -> Result<Self, String> {
        if song.tracks.len() > MAX_TRACKS {
            return Err(format!(
                "Synthesized playback supports up to {MAX_TRACKS} tracks."
            ));
        }
        song.validate().map_err(|e| e.to_string())?;
        let timeline = Timeline::new(song);
        let order = PlaybackMap::expanded(song, &timeline)?;
        let mut plans = Vec::new();
        let mut skipped_pitches = 0;
        let mut effect_weight = 0;
        for (track_index, track) in song.tracks.iter().enumerate() {
            let performance = track
                .performance
                .as_ref()
                .filter(|_| super::bank::Preset::for_track(track, 27).bank != 128)
                .map(|data| Lane::compile(&data.events, &order).map(Arc::new))
                .transpose()?;
            let mut written = vec![Vec::new(); song.measures.len()];
            let mut pitches = HashMap::new();
            let mut soft_targets = HashSet::new();
            for event in &track.events {
                if let EventKind::Chord(notes) = &event.kind {
                    for note in notes {
                        written[event.measure as usize].push((
                            event.offset_ticks,
                            event.duration_ticks,
                            note,
                        ));
                        pitches.insert(note.id, note.pitch);
                        for articulation in &note.articulations {
                            if let Articulation::Transition { technique, target } = articulation
                                && *technique != TransitionTechnique::ShiftSlide
                            {
                                soft_targets.insert(*target);
                            }
                        }
                    }
                }
            }
            for measure in &mut written {
                measure.sort_unstable_by_key(|(offset, _, note)| (*offset, note.id));
            }
            let mut spans: Vec<_> = track.articulation_spans.iter().collect();
            spans.sort_unstable_by_key(|span| span.start_tick);
            let mut max = 0;
            let span_end: Vec<_> = spans
                .iter()
                .map(|span| {
                    max = max.max(span.end_tick);
                    max
                })
                .collect();
            let mut raw = Vec::new();
            for occurrence in order.occurrences() {
                for &(offset, duration, note) in &written[occurrence.measure] {
                    let on = occurrence.expanded_start + Tick::from(offset);
                    if raw.len() >= MAX_NOTES {
                        return Err("Expanded note count exceeds the playback limit.".into());
                    }
                    raw.push(Raw {
                        track: track_index,
                        written: occurrence.written_start + Tick::from(offset),
                        on,
                        off: on + Tick::from(duration),
                        note,
                    });
                }
            }
            let mut drafts: Vec<Draft> = Vec::new();
            let mut incoming: HashMap<(Uuid, Tick), usize> = HashMap::new();
            let mut span_visits = 0;
            for n in raw {
                let Ok(key) = u8::try_from(n.note.pitch.0) else {
                    skipped_pitches += 1;
                    continue;
                };
                if key > 127 {
                    skipped_pitches += 1;
                    continue;
                }
                let mut attributes = Attributes::new();
                let duration = n.off - n.on;
                for a in &n.note.articulations {
                    attributes.note(a, n.on, n.off);
                    if let Articulation::Transition {
                        technique:
                            TransitionTechnique::LegatoSlide | TransitionTechnique::ShiftSlide,
                        target,
                    } = a
                        && let Some(pitch) = pitches.get(target)
                    {
                        let glide = duration.div_ceil(3);
                        let cents =
                            ((i32::from(pitch.0) - i32::from(key)) * 100).clamp(-2400, 2400) as i16;
                        attributes.notes.push(Modulation {
                            start: (n.off - glide) as f64,
                            end: n.off as f64,
                            effect: Effect::Ramp {
                                from: 0,
                                to: cents,
                                duration: glide,
                            },
                        });
                    }
                }
                let first = span_end.partition_point(|&end| end <= n.written);
                let last = spans.partition_point(|span| span.start_tick < n.written + duration);
                for span in &spans[first..last] {
                    span_visits += 1;
                    if span_visits > 2_000_000 {
                        return Err("Too many overlapping articulation spans for playback.".into());
                    }
                    if span.end_tick <= n.written {
                        continue;
                    }
                    let shift = n.on as f64 - n.written as f64;
                    attributes.span(
                        &span.technique,
                        span.start_tick as f64 + shift,
                        span.end_tick as f64 + shift,
                        n.on as f64,
                    );
                }
                effect_weight += attributes
                    .notes
                    .iter()
                    .map(Modulation::weight)
                    .sum::<usize>();
                if effect_weight > MAX_MODULATION_POINTS || attributes.notes.len() > 32 {
                    return Err("Articulation complexity exceeds the playback limit.".into());
                }
                let existing = incoming.remove(&(n.note.id, n.on));
                let index = if let Some(index) = existing {
                    let prior = &mut drafts[index];
                    prior.off = n.off;
                    prior.tied = true;
                    prior.attributes.notes.extend(attributes.notes);
                    if prior.attributes.notes.len() > 32 {
                        return Err(
                            "Tied note has too many simultaneous controller segments.".into()
                        );
                    }
                    index
                } else {
                    let strike = f32::from(n.note.velocity)
                        * attributes.velocity_gain
                        * if soft_targets.contains(&n.note.id) {
                            0.62
                        } else {
                            1.0
                        };
                    let level = |value: f32| value.round().clamp(1.0, 127.0) as u8;
                    let full_velocity = level(strike);
                    let velocity = if attributes.muted {
                        level(strike * MUTE_VELOCITY)
                    } else {
                        full_velocity
                    };
                    let key = if attributes.harmonic && key <= 115 {
                        key + 12
                    } else {
                        key
                    };
                    let index = drafts.len();
                    // Refresh pitch at each synth block for ornament curves up to a 64th note.
                    let short_grace_curve = duration <= Tick::from(TICKS_PER_QUARTER / 16)
                        && n.note
                            .articulations
                            .iter()
                            .any(|a| matches!(a, Articulation::GraceNote { .. }))
                        && attributes
                            .notes
                            .iter()
                            .any(|m| matches!(m.effect, Effect::Curve(_) | Effect::Ramp { .. }));
                    drafts.push(Draft {
                        source_note: n.note.id,
                        track: n.track,
                        string: n.note.fingering.map(|f| f.string),
                        key,
                        velocity,
                        full_velocity,
                        on: n.on,
                        off: n.off,
                        attributes,
                        short_grace_curve,
                        tied: false,
                    });
                    index
                };
                if let Some(target) = n.note.tie_to {
                    incoming.insert((target, n.off), index);
                }
            }

            let mut next_string = HashMap::new();
            let end_tick = order
                .occurrences()
                .last()
                .map_or(0, |o| o.expanded_start + o.length);
            for draft in drafts.into_iter().rev() {
                let duration = draft.off - draft.on;
                let string = draft
                    .string
                    .map_or(u64::from(draft.key) + (1 << 32), u64::from);
                let next = next_string.insert(string, draft.on).unwrap_or(end_tick);
                let off = if draft.tied {
                    draft.off
                } else if draft.attributes.shorten < 1.0 {
                    draft.on
                        + (duration as f64 * draft.attributes.shorten)
                            .round()
                            .max(1.0) as Tick
                } else if draft.attributes.let_ring && !draft.attributes.muted {
                    draft.off.max(next.min(draft.off + 960))
                } else {
                    draft.off
                };
                let step = draft
                    .attributes
                    .subdivision
                    .map_or(off - draft.on, Tick::from)
                    .max(1);
                let mut on = draft.on;
                while on < off {
                    if plans.len() >= MAX_NOTES {
                        return Err("Scheduled attacks exceed the playback limit.".into());
                    }
                    let end = if draft.attributes.subdivision.is_some() {
                        (on + (step * 9 / 10).max(1)).min(off)
                    } else {
                        off
                    };
                    let held = |end| {
                        performance
                            .as_ref()
                            .map_or(end, |lane| lane.sounding_end(end))
                    };
                    let mute = draft.attributes.muted.then(|| PalmMute {
                        velocity: draft.full_velocity,
                        off: order.seconds_at_expanded(&timeline, held(end)),
                    });
                    let end = if mute.is_some() && !draft.tied {
                        let length = (duration.min(step) as f64 * MUTE_LENGTH).round().max(1.0);
                        end.min(on + length as Tick)
                    } else {
                        end
                    };
                    let sounding_end = held(end);
                    plans.push(ScheduledNote {
                        source_note: draft.source_note,
                        track: draft.track,
                        key: draft.key,
                        velocity: draft.velocity,
                        on: order.seconds_at_expanded(&timeline, on),
                        off: order.seconds_at_expanded(&timeline, sounding_end),
                        on_tick: on,
                        gate_tick: end,
                        sounding_end_tick: sounding_end,
                        mute,
                        short_grace_curve: draft.short_grace_curve,
                        modulation: draft.attributes.notes.clone(),
                        performance: performance.clone(),
                    });
                    if on != draft.on {
                        effect_weight += draft
                            .attributes
                            .notes
                            .iter()
                            .map(Modulation::weight)
                            .sum::<usize>();
                        if effect_weight > MAX_MODULATION_POINTS {
                            return Err("Repeated articulation exceeds the playback limit.".into());
                        }
                    }
                    on += step;
                }
            }
        }
        let mut sequence = Self {
            timeline,
            order,
            notes: plans,
            events: Vec::new(),
            seek_tree: Vec::new(),
            reference: None,
            skipped_pitches,
            track_count: song.tracks.len(),
            extended: song
                .tracks
                .iter()
                .map(|track| {
                    track
                        .instrument
                        .tuning
                        .as_ref()
                        .is_some_and(|tuning| tuning.open_strings().len() >= 7)
                })
                .collect(),
            has_short_grace_curves: false,
        };
        sequence.index_events()?;
        Ok(sequence)
    }

    /// Retimes paired events, while articulation curves retain their expanded score ticks.
    pub fn reference(
        song: &Song,
        recording: &Recording,
        duration: Option<Milliseconds>,
    ) -> Result<Self, String> {
        let mut sequence = Self::new(song)?;
        let score = SyncScore::new(song, &sequence.order);
        let map = ReferenceMap::new(&score, &sequence.timeline, recording, duration)?;
        let range = map.authored_range();
        sequence.notes.retain_mut(|note| {
            let (Some(on), Some(off)) = (
                map.recording_at(note.on.max(*range.start())),
                map.recording_at(note.off.min(*range.end())),
            ) else {
                return false;
            };
            if let Some(mute) = &mut note.mute {
                mute.off = map.recording_at(mute.off.min(*range.end())).unwrap_or(off);
            }
            note.on = on;
            note.off = off;
            on < off
        });
        sequence.reference = Some(map);
        sequence.index_events()?;
        Ok(sequence)
    }

    pub fn reference_range(&self) -> Option<&std::ops::RangeInclusive<f64>> {
        self.reference.as_ref().map(ReferenceMap::recording_range)
    }

    pub fn end_seconds(&self) -> f64 {
        self.reference_range()
            .map_or_else(|| self.order.end(), |range| *range.end())
    }

    pub(super) fn start_floor(&self) -> f64 {
        if self.reference.is_some() { -1.0 } else { 0.0 }
    }

    pub fn expanded_tick_at(&self, seconds: f64) -> f64 {
        let authored = self
            .reference
            .as_ref()
            .map_or(seconds, |map| map.authored_clamped(seconds));
        self.order.resolve(&self.timeline, authored).2
    }

    fn index_events(&mut self) -> Result<(), String> {
        let plans = &mut self.notes;
        plans.sort_unstable_by(|a, b| {
            a.on.total_cmp(&b.on)
                .then(a.track.cmp(&b.track))
                .then(a.key.cmp(&b.key))
        });
        let mut events = Vec::with_capacity(plans.len() * 2);
        for (index, note) in plans.iter().enumerate() {
            events.push(Event {
                seconds: note.on,
                note: index,
                attack: true,
            });
            events.push(Event {
                seconds: note.off,
                note: index,
                attack: false,
            });
            if note.last_off() > note.off {
                events.push(Event {
                    seconds: note.last_off(),
                    note: index,
                    attack: false,
                });
            }
        }
        events.sort_unstable_by(|a, b| {
            a.seconds
                .total_cmp(&b.seconds)
                .then(a.attack.cmp(&b.attack))
                .then(a.note.cmp(&b.note))
        });
        if events
            .windows(1025)
            .any(|batch| batch[1024].seconds - batch[0].seconds < 1.0 / 8000.0)
        {
            return Err("Score exceeds the real-time event density limit.".into());
        }
        let base = plans.len().next_power_of_two();
        let mut seek_tree = vec![0.0_f64; 2 * base];
        for (i, note) in plans.iter().enumerate() {
            seek_tree[base + i] = note.last_off();
        }
        for index in (1..base).rev() {
            seek_tree[index] = seek_tree[2 * index].max(seek_tree[2 * index + 1]);
        }
        self.has_short_grace_curves = plans.iter().any(|note| note.short_grace_curve);
        self.events = events;
        self.seek_tree = seek_tree;
        Ok(())
    }

    pub fn sample_at(seconds: f64, sample_rate: u32) -> u64 {
        (seconds * f64::from(sample_rate)).round().max(0.0) as u64
    }

    pub(super) fn active_at(&self, seconds: f64, mut visit: impl FnMut(usize)) {
        let before = self.notes.partition_point(|note| note.on < seconds);
        let mut budget = MAX_TRACKS * 128;
        self.visit(
            1,
            0,
            self.seek_tree.len() / 2,
            before,
            seconds,
            &mut budget,
            &mut visit,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn visit(
        &self,
        node: usize,
        first: usize,
        last: usize,
        before: usize,
        seconds: f64,
        budget: &mut usize,
        visit: &mut impl FnMut(usize),
    ) {
        if first >= before || self.seek_tree[node] <= seconds || *budget == 0 {
            return;
        }
        if last - first == 1 {
            visit(first);
            *budget -= 1;
            return;
        }
        let mid = (first + last) / 2;
        self.visit(node * 2 + 1, mid, last, before, seconds, budget, visit);
        self.visit(node * 2, first, mid, before, seconds, budget, visit);
    }
}
