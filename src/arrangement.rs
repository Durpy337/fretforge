//! Physical fingering and derived-score operations, independent of the UI.
mod scales;
mod search;
mod shapes;

pub use scales::{scale_positions, span};
pub use shapes::{holds, neck, shape, shapes};

use std::collections::{BTreeMap, HashMap, HashSet};

use uuid::Uuid;

use crate::{
    audio::{bank::Preset, sequence::Sequence},
    music::{
        Articulation, EventKind, Fingering, InstrumentPreset, Pitch, Song, SpanTechnique, Tick,
        Track, TransitionTechnique, Tuning, ValidationError, string_free,
    },
    project::{Arrangement, Project},
    transport::Timeline,
};

pub const MAX_STRINGS: usize = 128;
const PREFERRED_SPAN: u16 = 4;
/// Frets of a guitar made for high notes.
const LONG_NECK: u16 = 24;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    PreservePitch,
    PreserveFrets,
    Transpose(i16),
}

pub struct TuningPreset {
    pub name: &'static str,
    down: i16,
    drop: bool,
}

impl TuningPreset {
    const fn new(name: &'static str, down: i16, drop: bool) -> Self {
        Self { name, down, drop }
    }

    pub fn tuning(&self, profile: InstrumentPreset) -> Tuning {
        let base = profile.tuning(self.drop);
        Tuning::new(
            base.open_strings()
                .iter()
                .map(|pitch| Pitch(pitch.0 - self.down))
                .collect(),
            base.fret_count(),
        )
        .expect("built-in tunings have valid pitch ranges")
    }
}

pub fn presets(profile: InstrumentPreset) -> &'static [TuningPreset] {
    use InstrumentPreset::*;
    use TuningPreset as P;
    match profile {
        Guitar6 => {
            const {
                &[
                    P::new("E standard", 0, false),
                    P::new("E-flat standard", 1, false),
                    P::new("D standard", 2, false),
                    P::new("Drop D", 0, true),
                    P::new("Drop C", 2, true),
                    P::new("Drop B", 3, true),
                ]
            }
        }
        Guitar7 => {
            const {
                &[
                    P::new("B standard", 0, false),
                    P::new("B-flat standard", 1, false),
                    P::new("A standard", 2, false),
                    P::new("Drop A", 0, true),
                    P::new("Drop G", 2, true),
                    P::new("Drop F-sharp", 3, true),
                ]
            }
        }
        Guitar8 => {
            const {
                &[
                    P::new("F-sharp standard", 0, false),
                    P::new("F standard", 1, false),
                    P::new("E standard", 2, false),
                    P::new("Drop E", 0, true),
                ]
            }
        }
        Bass4 => {
            const {
                &[
                    P::new("E standard", 0, false),
                    P::new("E-flat standard", 1, false),
                    P::new("D standard", 2, false),
                    P::new("Drop D", 0, true),
                ]
            }
        }
        Bass5 => {
            const {
                &[
                    P::new("B standard", 0, false),
                    P::new("B-flat standard", 1, false),
                    P::new("Drop A", 0, true),
                ]
            }
        }
        Custom => &[],
    }
}

/// Convert nut pitches and the highest physical fret to the existing effective tuning model.
pub fn with_capo(nut: &[Pitch], frets: u16, capo: u16) -> Result<Tuning, ValidationError> {
    if nut.len() > MAX_STRINGS || capo > frets {
        return Err(ValidationError(
            "Use at most 128 strings and a capo within the fret count.".into(),
        ));
    }
    let open = nut
        .iter()
        .map(|pitch| {
            i16::try_from(i32::from(pitch.0) + i32::from(capo))
                .map(Pitch)
                .map_err(|_| ValidationError("An open pitch exceeds the supported range.".into()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Tuning::new(open, frets - capo).map_err(|error| ValidationError(error.to_string()))
}

pub fn positions(tuning: &Tuning, pitch: Pitch) -> impl Iterator<Item = Fingering> + '_ {
    tuning
        .open_strings()
        .iter()
        .enumerate()
        .filter_map(move |(string, open)| {
            let fret = i32::from(pitch.0) - i32::from(open.0);
            (0..=i32::from(tuning.fret_count()))
                .contains(&fret)
                .then_some(Fingering {
                    string: string as u32,
                    fret: fret as u16,
                })
        })
}

#[derive(Default)]
pub struct Report {
    pub assigned: usize,
    pub unresolved: usize,
    pub out_of_range: usize,
    pub incompatible_passages: usize,
    pub max_fret_span: u16,
    pub large_shifts: usize,
    pub articulation_conflicts: usize,
    pub problem_measures: Vec<u32>,
    pub pitch_changes: usize,
    pub examples: Vec<PitchChange>,
}

pub struct PitchChange {
    pub measure: u32,
    pub before: Pitch,
    pub after: Pitch,
}

pub struct Conversion {
    pub arrangement: Arrangement,
    pub report: Report,
    pitches: BTreeMap<Uuid, Pitch>,
    mode: Mode,
}

impl Conversion {
    pub fn is_pitch_preserving(&self) -> bool {
        self.mode == Mode::PreservePitch
    }

    pub fn preview_track(&self, source: &Track) -> Track {
        let mut track = self.arrangement.project_track(source);
        for note in notes_mut(&mut track) {
            if let Some(pitch) = self.pitches.get(&note.id) {
                note.pitch = *pitch;
            }
        }
        track
    }

    /// Pitch-changing results are separate unsaved projects. Unaffected tracks retain their IDs.
    pub fn derive(&self, source: &Project) -> Result<Project, ValidationError> {
        if self.is_pitch_preserving() {
            return Err(ValidationError(
                "Save pitch-preserving conversions as arrangements.".into(),
            ));
        }
        let mut project = source.clone();
        project.id = Uuid::new_v4();
        let track = project
            .song
            .tracks
            .iter_mut()
            .find(|track| track.id == self.arrangement.track_id)
            .ok_or_else(|| ValidationError("The source track is missing.".into()))?;
        *track = self.preview_track(track);
        project
            .arrangements
            .retain(|item| item.track_id != track.id);
        project.validate()?;
        Ok(project)
    }
}

fn notes_mut(track: &mut Track) -> impl Iterator<Item = &mut crate::music::Note> {
    track
        .events
        .iter_mut()
        .filter_map(|event| match &mut event.kind {
            EventKind::Chord(notes) => Some(notes.iter_mut()),
            EventKind::Rest => None,
        })
        .flatten()
}

struct Unit {
    ids: Vec<Uuid>,
    measure: u32,
    start: Tick,
    /// When the written note stops. It can ring on until `end`.
    release: Tick,
    end: Tick,
    start_seconds: f32,
    end_seconds: f32,
    options: Vec<Fingering>,
    /// Notes joined to this one by a technique, which must share its string.
    links: Vec<usize>,
    /// The linked notes that are reached by sliding.
    slides: Vec<usize>,
    /// Bends and vibrato need a fretted string.
    bent: bool,
    palm_muted: bool,
    /// Played by the picking hand, so the fretting hand stays where it is.
    tapped: bool,
}

/// A note around the place where a new one is being written.
pub(crate) struct Neighbor {
    pub start: Tick,
    pub end: Tick,
    pub seconds: (f64, f64),
    /// One position for notes that stay where they are, several for the note being placed.
    pub options: Vec<Fingering>,
}

/// Picks the most comfortable position for the one note that has a choice.
pub(crate) fn suggest(tuning: &Tuning, capo: u16, notes: Vec<Neighbor>) -> Option<Fingering> {
    let mut units: Vec<_> = notes
        .into_iter()
        .map(|note| Unit {
            ids: vec![Uuid::nil()],
            measure: 0,
            start: note.start,
            release: note.end,
            end: note.end,
            start_seconds: note.seconds.0 as f32,
            end_seconds: note.seconds.1 as f32,
            options: note.options,
            links: Vec::new(),
            slides: Vec::new(),
            bent: false,
            palm_muted: false,
            tapped: false,
        })
        .collect();
    units.sort_by_key(|unit| unit.start);
    let open = units.iter().position(|unit| unit.options.len() > 1)?;
    let neck = search::Neck::new(tuning, capo, PREFERRED_SPAN, &units);
    search::assign(&units, tuning.open_strings().len(), &neck)
        .get(open)
        .copied()
        .flatten()
}

/// Gives every melodic part without frets a tuning and positions, whatever instrument it was
/// recorded for. Pitches, timing and sound stay as they are, and notes that cannot be played stay
/// without a position.
pub(crate) fn place_on_strings(song: &mut Song) {
    for index in 0..song.tracks.len() {
        let track = &song.tracks[index];
        let notes = || {
            track.events.iter().flat_map(|event| match &event.kind {
                EventKind::Chord(notes) => notes.as_slice(),
                EventKind::Rest => &[],
            })
        };
        if Preset::for_track(track, 27).bank == 128
            || notes().next().is_none()
            || notes().any(|note| note.fingering.is_some())
        {
            continue;
        }
        let pitches: Vec<_> = notes().map(|note| note.pitch).collect();
        let bass = match &track.instrument.tuning {
            Some(tuning) => tuning.open_strings().len() == 4,
            // Below the low E of a guitar.
            None => pitches.iter().filter(|pitch| pitch.0 < 40).count() * 2 > pitches.len(),
        };
        // Of the tunings that reach the most notes, the first that also leaves the chords playable.
        let mut best: Option<(usize, Conversion)> = None;
        for (profile, tuning) in fitting_tunings(bass, &pitches) {
            let target = Target {
                title: profile.label().into(),
                tuning,
                capo: 0,
                profile,
                preferred_span: PREFERRED_SPAN,
            };
            let Ok(result) = convert(song, track.id, None, target, Mode::PreservePitch) else {
                continue;
            };
            // A rare awkward note is no reason for a less common tuning.
            let open = result.report.unresolved * 100 / pitches.len();
            if best.as_ref().is_none_or(|(least, _)| open < *least) {
                best = Some((open, result));
            }
            if open == 0 {
                break;
            }
        }
        let Some((_, result)) = best else {
            continue;
        };
        let placed = result.preview_track(track);
        let before = std::mem::replace(&mut song.tracks[index], placed);
        if song.validate().is_err() {
            song.tracks[index] = before;
        }
    }
}

/// The tunings that reach the most notes: standard first, then lower ones, then instruments with
/// more strings.
fn fitting_tunings(bass: bool, pitches: &[Pitch]) -> Vec<(InstrumentPreset, Tuning)> {
    use InstrumentPreset::{Bass4, Bass5, Guitar6, Guitar7, Guitar8};
    let profiles: &[_] = if bass {
        &[Bass4, Bass5]
    } else {
        &[Guitar6, Guitar7, Guitar8]
    };
    let mut choices = Vec::new();
    for &profile in profiles {
        let mut tunings: Vec<_> = presets(profile).iter().map(|p| p.tuning(profile)).collect();
        // Of two tunings that go equally low, a drop tuning leaves the other strings alone.
        tunings.sort_by_key(|tuning| {
            let open = tuning.open_strings();
            let sum: i32 = open.iter().map(|pitch| i32::from(pitch.0)).sum();
            std::cmp::Reverse((open.iter().min().copied(), sum))
        });
        choices.extend(tunings.into_iter().map(|tuning| (profile, tuning)));
    }
    // Only low notes need another tuning. High ones need a longer neck.
    let missed: Vec<_> = choices
        .iter()
        .map(|(_, tuning)| {
            let lowest = tuning.open_strings().iter().min().copied();
            pitches
                .iter()
                .filter(|pitch| Some(**pitch) < lowest)
                .count()
        })
        .collect();
    let least = missed.iter().min().copied();
    let fits = choices.into_iter().zip(missed);
    let mut fits: Vec<_> = fits
        .filter(|(_, missed)| Some(*missed) == least)
        .map(|(choice, _)| choice)
        .collect();
    // Awkward chords never call for an instrument with more strings.
    let profile = fits[0].0;
    fits.retain(|(other, _)| *other == profile);
    let highest = pitches.iter().max().copied();
    for (_, tuning) in &mut fits {
        let top = tuning.open_strings().iter().max().map(|open| open.0);
        let reach = top.map(|open| Pitch(open + tuning.fret_count() as i16));
        if highest > reach
            && let Ok(longer) = Tuning::new(tuning.open_strings().to_vec(), LONG_NECK)
        {
            *tuning = longer;
        }
    }
    fits
}

pub struct Target {
    pub title: String,
    pub tuning: Tuning,
    pub capo: u16,
    pub profile: InstrumentPreset,
    pub preferred_span: u16,
}

pub fn convert(
    song: &Song,
    track_id: Uuid,
    original: Option<&Arrangement>,
    target: Target,
    mode: Mode,
) -> Result<Conversion, ValidationError> {
    target
        .tuning
        .validate()
        .map_err(|e| ValidationError(e.to_string()))?;
    if target.tuning.open_strings().len() > MAX_STRINGS || target.title.trim().is_empty() {
        return Err(ValidationError(
            "Give the arrangement a name and use at most 128 strings.".into(),
        ));
    }
    let index = song.index()?;
    let track = song
        .tracks
        .iter()
        .find(|track| track.id == track_id)
        .ok_or_else(|| ValidationError("Select an existing track.".into()))?;
    if Preset::for_track(track, 27).bank == 128 {
        return Err(ValidationError(
            "Select a melodic track for guitar or bass conversion.".into(),
        ));
    }
    let original = original.filter(|a| a.track_id == track_id);
    let mut report = Report::default();
    let mut pitches = BTreeMap::new();
    let mut source_notes = Vec::new();
    for event in &track.events {
        if let EventKind::Chord(notes) = &event.kind {
            for (order, note) in notes.iter().enumerate() {
                source_notes.push((
                    index.notes[&note.id].start,
                    event.voice,
                    order,
                    event.measure,
                    note,
                ));
            }
        }
    }
    source_notes.sort_by_key(|&(tick, voice, order, ..)| (tick, voice, order));
    let incoming: HashSet<_> = source_notes
        .iter()
        .filter_map(|item| item.4.tie_to)
        .collect();
    let mut units = Vec::<Unit>::new();
    let mut owner = HashMap::new();
    let mut fret_positions = HashMap::new();
    for &(start, _, _, measure, note) in &source_notes {
        let old_fret = original.map_or(note.fingering, |a| a.fingerings.get(&note.id).copied());
        let pitch = match mode {
            Mode::PreservePitch => note.pitch,
            Mode::PreserveFrets => {
                let fingering = old_fret.ok_or_else(|| {
                    ValidationError(format!(
                        "Measure {} has a note without a source fingering.",
                        measure + 1
                    ))
                })?;
                let pitch = target
                    .tuning
                    .pitch_at(fingering)
                    .map_err(|e| ValidationError(format!("Measure {}: {e}", measure + 1)))?;
                fret_positions.insert(note.id, fingering);
                pitch
            }
            Mode::Transpose(semitones) => {
                Pitch(note.pitch.0.checked_add(semitones).ok_or_else(|| {
                    ValidationError(format!("Pitch overflow in measure {}.", measure + 1))
                })?)
            }
        };
        if pitch != note.pitch {
            if !(0..=127).contains(&pitch.0) {
                return Err(ValidationError(format!(
                    "Measure {} would contain a pitch outside the MIDI playback range.",
                    measure + 1
                )));
            }
            report.pitch_changes += 1;
            if report.examples.len() < 8 {
                report.examples.push(PitchChange {
                    measure,
                    before: note.pitch,
                    after: pitch,
                });
            }
            pitches.insert(note.id, pitch);
        }
        if incoming.contains(&note.id) {
            continue;
        }
        let mut ids = vec![note.id];
        let mut tail = note;
        while let Some(next) = tail.tie_to {
            ids.push(next);
            tail = index.notes[&next].note;
        }
        let unit = units.len();
        for &id in &ids {
            owner.insert(id, unit);
        }
        units.push(Unit {
            ids,
            measure,
            start,
            release: index.notes[&tail.id].end,
            end: index.notes[&tail.id].end,
            options: positions(&target.tuning, pitch).collect(),
            start_seconds: 0.0,
            end_seconds: 0.0,
            links: Vec::new(),
            slides: Vec::new(),
            bent: false,
            palm_muted: false,
            tapped: false,
        });
    }

    for &(.., note) in &source_notes {
        let from = owner[&note.id];
        for mark in &note.articulations {
            let unit = &mut units[from];
            match mark {
                Articulation::Bend { .. }
                | Articulation::StringBend { .. }
                | Articulation::Vibrato
                | Articulation::MeasuredVibrato(_) => unit.bent = true,
                Articulation::PalmMute => unit.palm_muted = true,
                Articulation::Tapping => unit.tapped = true,
                _ => {}
            }
            if let Articulation::Transition { target, .. } | Articulation::GraceNote { target, .. } =
                mark
                && let Some(&to) = owner.get(target)
                && from != to
            {
                units[from].links.push(to);
                units[to].links.push(from);
                if matches!(
                    mark,
                    Articulation::Transition {
                        technique: TransitionTechnique::LegatoSlide
                            | TransitionTechnique::ShiftSlide,
                        ..
                    }
                ) {
                    units[to].slides.push(from);
                }
            }
        }
    }
    for unit in &mut units {
        unit.links.sort_unstable();
        unit.links.dedup();
    }

    let sequence = if units.is_empty() {
        None
    } else {
        let sequence = sounding_plan(song, track)?;
        extend_sounding_ends(&sequence, &mut units, &owner);
        Some(sequence)
    };
    let recorded = track.performance.is_some();
    if recorded {
        for unit in &mut units {
            unit.release = string_free(unit.start, unit.release);
            unit.end = string_free(unit.start, unit.end);
        }
    }
    let timeline = Timeline::new(song);
    for unit in &mut units {
        unit.start_seconds = timeline.seconds_at(unit.start as f64) as f32;
        unit.end_seconds = timeline.seconds_at(unit.end as f64) as f32;
        unit.palm_muted |= track.articulation_spans.iter().any(|span| {
            span.technique == SpanTechnique::PalmMute
                && (span.start_tick..span.end_tick).contains(&unit.start)
        });
    }

    let string_count = target.tuning.open_strings().len();
    let mut chosen = if mode == Mode::PreserveFrets {
        let source_tuning = original
            .map(|a| &a.tuning)
            .or(track.instrument.tuning.as_ref());
        if source_tuning
            .is_none_or(|t| t.open_strings().len() != target.tuning.open_strings().len())
        {
            return Err(ValidationError(
                "Keeping frets requires the same number and order of source strings.".into(),
            ));
        }
        let mut occupied = vec![0; string_count];
        let mut chosen = Vec::with_capacity(units.len());
        for unit in &units {
            let fingering = fret_positions[&unit.ids[0]];
            if unit.ids.iter().any(|id| fret_positions[id] != fingering)
                || occupied[fingering.string as usize] > unit.start
            {
                return Err(ValidationError(format!(
                    "The existing fret positions conflict with a tie or sounding note in measure {}.",
                    unit.measure + 1
                )));
            }
            occupied[fingering.string as usize] = unit.end;
            chosen.push(Some(fingering));
        }
        chosen
    } else {
        search::assign(
            &units,
            string_count,
            &search::Neck::new(&target.tuning, target.capo, target.preferred_span, &units),
        )
    };

    if let Some(sequence) = sequence {
        // A release can cross a repeat jump. Check the expanded timeline as well
        // as the written reservations, even when two units never meet in print.
        let mut occupied = vec![(0, 0, 0); string_count];
        for note in sequence.notes {
            let index = owner[&note.source_note];
            let Some(fingering) = chosen[index] else {
                continue;
            };
            let (start, end, fret) = &mut occupied[fingering.string as usize];
            // A ringing note can be picked again at the same fret.
            let again = mode != Mode::PreserveFrets
                && *fret == fingering.fret
                && *start + search::STRUM_TICKS < note.on_tick;
            if *end > note.on_tick && !again {
                if mode == Mode::PreserveFrets {
                    return Err(ValidationError(format!(
                        "The source fret positions overlap in expanded playback near measure {}.",
                        units[index].measure + 1
                    )));
                }
                chosen[index] = None;
            } else {
                *start = note.on_tick;
                let free = if recorded {
                    string_free(note.on_tick, note.sounding_end_tick)
                } else {
                    note.sounding_end_tick
                };
                *end = free.max(*end);
                *fret = fingering.fret;
            }
        }
    }

    let mut fingerings = BTreeMap::new();
    let mut measures = search::describe(
        &units,
        &chosen,
        string_count,
        target.preferred_span,
        &mut report,
    );
    let mut conflicts = Vec::new();
    for (i, unit) in units.iter().enumerate() {
        if let Some(fingering) = chosen[i] {
            report.assigned += unit.ids.len();
            fingerings.extend(unit.ids.iter().map(|&id| (id, fingering)));
        } else {
            report.unresolved += unit.ids.len();
            measures.push(unit.measure);
            if unit.options.is_empty() {
                report.out_of_range += unit.ids.len();
            } else {
                conflicts.push(unit.start);
            }
        }
        for &other in &unit.links {
            if other > i
                && match (chosen[i], chosen[other]) {
                    (Some(a), Some(b)) => a.string != b.string,
                    _ => true,
                }
            {
                measures.push(unit.measure);
                measures.push(units[other].measure);
                report.articulation_conflicts += 1;
            }
        }
    }
    conflicts.dedup();
    measures.sort_unstable();
    measures.dedup();
    report.incompatible_passages = conflicts.len();
    report.problem_measures = measures;
    let arrangement = Arrangement {
        id: Uuid::new_v4(),
        title: target.title,
        track_id,
        tuning: target.tuning,
        capo: target.capo,
        profile: Some(target.profile),
        fingerings,
    };
    let result = Conversion {
        arrangement,
        report,
        pitches,
        mode,
    };
    if mode != Mode::PreservePitch {
        let mut changed = song.clone();
        *changed
            .tracks
            .iter_mut()
            .find(|t| t.id == track_id)
            .expect("track is known") = result.preview_track(track);
        changed.validate()?;
    }
    Ok(result)
}

fn sounding_plan(song: &Song, track: &Track) -> Result<Sequence, ValidationError> {
    // Only this track is needed to determine its controller and articulation releases.
    let mut one = song.clone();
    one.tracks.clear();
    one.tracks.push(track.clone());
    Sequence::new(&one).map_err(ValidationError)
}

fn extend_sounding_ends(sequence: &Sequence, units: &mut [Unit], owner: &HashMap<Uuid, usize>) {
    let order = sequence.order.occurrences();
    for note in &sequence.notes {
        let occurrence = &order[order.partition_point(|o| o.expanded_start <= note.on_tick) - 1];
        let on = occurrence.written_start + note.on_tick - occurrence.expanded_start;
        let unit = &mut units[owner[&note.source_note]];
        let end = on + note.sounding_end_tick - note.on_tick;
        unit.end = unit.end.max(end);
    }
}
