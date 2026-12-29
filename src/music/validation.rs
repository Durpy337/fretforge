use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
};

use uuid::Uuid;

use super::{EventKind, Note, Song, Tick};

#[derive(Debug, PartialEq, Eq)]
pub struct ValidationError(pub String);

impl fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}
impl Error for ValidationError {}

pub(crate) fn require(
    condition: bool,
    message: impl FnOnce() -> String,
) -> Result<(), ValidationError> {
    if condition {
        Ok(())
    } else {
        Err(ValidationError(message()))
    }
}

pub(crate) struct IndexedNote<'a> {
    pub note: &'a Note,
    pub track: Uuid,
    pub voice: u16,
    pub start: Tick,
    pub end: Tick,
}

pub(crate) struct ScoreIndex<'a> {
    pub measure_starts: Vec<Tick>,
    pub notes: HashMap<Uuid, IndexedNote<'a>>,
    pub ids: HashSet<Uuid>,
}

impl Song {
    pub(crate) fn index(&self) -> Result<ScoreIndex<'_>, ValidationError> {
        let index = self.unlinked_index()?;
        let mut targets = HashSet::new();
        for source in index.notes.values() {
            for articulation in &source.note.articulations {
                articulation.validate(source, &index)?;
            }
            if let Some(target) = source.note.tie_to {
                index.check_tie(source, target)?;
                require(targets.insert(target), || {
                    format!("Invalid tie to note {target}.")
                })?;
            }
        }
        Ok(index)
    }

    /// Removes ties and techniques that no longer fit after an edit, such as a slide to a
    /// deleted note. Everything else in the song must already be valid.
    pub(crate) fn drop_broken_links(&mut self) -> Result<(), ValidationError> {
        let end = self
            .measures
            .iter()
            .filter_map(super::Measure::duration_ticks)
            .map(Tick::from)
            .sum();
        for track in &mut self.tracks {
            track
                .articulation_spans
                .retain(|span| span.validate("", end).is_ok());
        }
        let index = self.unlinked_index()?;
        let mut targets = HashSet::new();
        let mut broken = HashMap::new();
        for source in index.notes.values() {
            let marks: Vec<bool> = source
                .note
                .articulations
                .iter()
                .map(|mark| mark.validate(source, &index).is_ok())
                .collect();
            let tie = source.note.tie_to.is_none_or(|target| {
                index.check_tie(source, target).is_ok() && targets.insert(target)
            });
            if !tie || marks.contains(&false) {
                broken.insert(source.note.id, (tie, marks));
            }
        }
        if broken.is_empty() {
            return Ok(());
        }
        for event in self.tracks.iter_mut().flat_map(|track| &mut track.events) {
            let EventKind::Chord(notes) = &mut event.kind else {
                continue;
            };
            for note in notes {
                if let Some((tie, marks)) = broken.get(&note.id) {
                    if !tie {
                        note.tie_to = None;
                    }
                    let mut keep = marks.iter();
                    note.articulations.retain(|_| *keep.next().unwrap_or(&true));
                }
            }
        }
        Ok(())
    }

    /// Checks everything except ties and techniques.
    fn unlinked_index(&self) -> Result<ScoreIndex<'_>, ValidationError> {
        require(!self.title.trim().is_empty(), || {
            "Song title is required.".into()
        })?;
        require(!self.measures.is_empty(), || {
            "A song needs at least one measure.".into()
        })?;
        for contributor in &self.contributors {
            require(
                !contributor.name.trim().is_empty() && !contributor.role.trim().is_empty(),
                || "Each contributor needs a name and role.".into(),
            )?;
        }
        require(self.scale.is_none_or(|scale| scale.root < 12), || {
            "Invalid key.".into()
        })?;
        let mut measure_starts = vec![0];
        let mut end = 0;
        for (index, measure) in self.measures.iter().enumerate() {
            let length = measure.duration_ticks().ok_or_else(|| {
                ValidationError(format!(
                    "Invalid meter or partial length in measure {}.",
                    index + 1
                ))
            })?;
            require(measure.key.is_valid(), || {
                format!("Invalid key signature in measure {}.", index + 1)
            })?;
            require(measure.repeat_end.is_none_or(|passes| passes >= 2), || {
                format!("Invalid repeat count in measure {}.", index + 1)
            })?;
            require(
                measure.ending_passes.first().is_none_or(|&pass| pass > 0)
                    && measure
                        .ending_passes
                        .windows(2)
                        .all(|pair| pair[0] < pair[1])
                    && measure
                        .triplet_feel
                        .as_ref()
                        .is_none_or(|name| !name.trim().is_empty() && name.len() <= 256)
                    && measure.navigation.len() <= 64
                    && measure
                        .navigation
                        .iter()
                        .all(|sign| !sign.trim().is_empty() && sign.len() <= 1024),
                || {
                    format!(
                        "Invalid ending passes or navigation in measure {}.",
                        index + 1
                    )
                },
            )?;
            end += Tick::from(length);
            measure_starts.push(end);
        }
        require(
            self.tempos.first().is_some_and(|tempo| tempo.tick == 0),
            || "The tempo map must start at tick zero.".into(),
        )?;
        require(
            self.tempos
                .windows(2)
                .all(|pair| pair[0].tick < pair[1].tick),
            || "Tempo ticks must strictly increase.".into(),
        )?;
        for tempo in &self.tempos {
            require(
                tempo.tick < end && (1_000..=1_000_000).contains(&tempo.milli_bpm),
                || format!("Invalid tempo at tick {}.", tempo.tick),
            )?;
        }

        let mut index = ScoreIndex {
            measure_starts,
            notes: HashMap::new(),
            ids: HashSet::new(),
        };
        index.add_id(self.id)?;
        for track in &self.tracks {
            index.add_id(track.id)?;
            if let Some(performance) = &track.performance {
                performance.validate(end)?;
            }
            for span in &track.articulation_spans {
                span.validate(&track.name, end)?;
            }
            require(
                !track.name.trim().is_empty() && !track.instrument.name.trim().is_empty(),
                || "Tracks and instruments need names.".into(),
            )?;
            require(
                track.mixer.volume <= 100 && (-100..=100).contains(&track.mixer.pan),
                || format!("Invalid mixer settings for {}.", track.name),
            )?;
            let tuning = track.instrument.tuning.as_ref();
            if let Some(tuning) = tuning {
                tuning
                    .validate()
                    .map_err(|error| ValidationError(format!("{}: {error}", track.name)))?;
            }
            let mut voices = Vec::with_capacity(track.events.len());
            let mut strings = Vec::new();
            for event in &track.events {
                let measure = event.measure as usize;
                let span = index
                    .measure_starts
                    .get(measure..measure.saturating_add(2))
                    .ok_or_else(|| {
                        ValidationError(format!("Event outside the score on {}.", track.name))
                    })?;
                let start = span[0] + Tick::from(event.offset_ticks);
                let end = start + Tick::from(event.duration_ticks);
                require(start < end && end <= span[1], || {
                    format!("Invalid event timing on {}.", track.name)
                })?;
                voices.push((u32::from(event.voice), start, end));
                let EventKind::Chord(notes) = &event.kind else {
                    continue;
                };
                require(!notes.is_empty(), || {
                    "Chords must contain at least one note.".into()
                })?;
                for note in notes {
                    require(
                        note.spelling.is_none_or(|alter| (-2..=2).contains(&alter)),
                        || "Invalid note spelling.".into(),
                    )?;
                    index.add_id(note.id)?;
                    require((1..=127).contains(&note.velocity), || {
                        format!("Invalid velocity for note {}.", note.id)
                    })?;
                    if let Some(fingering) = note.fingering {
                        let physical_pitch = tuning
                            .ok_or_else(|| {
                                ValidationError(format!(
                                    "Fingering on unfretted track {}.",
                                    track.name
                                ))
                            })?
                            .pitch_at(fingering)
                            .map_err(|error| {
                                ValidationError(format!("Note {}: {error}", note.id))
                            })?;
                        require(physical_pitch == note.pitch, || {
                            format!("Fingering does not match pitch for note {}.", note.id)
                        })?;
                        strings.push((fingering.string, start, end));
                    }
                    index.notes.insert(
                        note.id,
                        IndexedNote {
                            note,
                            track: track.id,
                            voice: event.voice,
                            start,
                            end,
                        },
                    );
                }
            }
            for spare in &track.spare {
                index.add_id(spare.note.id)?;
                let limit = super::SpareNote::LIMIT;
                require(
                    (1..=limit).contains(&spare.ticks)
                        && spare.start.unsigned_abs() <= limit
                        && Tick::from(spare.start.min(0).unsigned_abs()) <= end,
                    || "A note is too far from the end of the song.".into(),
                )?;
                require(
                    (0..=127).contains(&spare.note.pitch.0)
                        && (1..=127).contains(&spare.note.velocity)
                        && spare.note.tie_to.is_none(),
                    || format!("Invalid note {} past the end of the song.", spare.note.id),
                )?;
            }
            validate_lanes(&mut voices, "voice")?;
            if track.performance.is_some() {
                strings = index.recorded_strings(strings_of(track));
            }
            validate_lanes(&mut strings, "string")?;
            if !track.tuplets.is_empty() {
                super::rhythm::validate(track, &index)?;
            }
        }

        Ok(index)
    }
}

fn strings_of(track: &super::Track) -> impl Iterator<Item = (Uuid, u32)> + '_ {
    let chords = track.events.iter().filter_map(|event| match &event.kind {
        EventKind::Chord(notes) => Some(notes),
        EventKind::Rest => None,
    });
    let notes = chords.flatten();
    notes.filter_map(|note| Some((note.id, note.fingering?.string)))
}

/// When a recorded note frees its string. Notes from keyboards and sequencers often run a little
/// into the next one, which a string player would simply cut off.
pub(crate) fn string_free(start: Tick, end: Tick) -> Tick {
    let length = end.saturating_sub(start);
    end - (length / 2).min(length.saturating_sub(20)).min(60)
}

impl ScoreIndex<'_> {
    /// How long recorded notes hold their strings, with tied notes taken as one.
    pub(crate) fn recorded_strings(
        &self,
        held: impl Iterator<Item = (Uuid, u32)>,
    ) -> Vec<(u32, Tick, Tick)> {
        let held: HashMap<_, _> = held.collect();
        let next = |id: &Uuid| {
            let target = self.notes.get(id)?.note.tie_to?;
            (held.get(&target) == held.get(id)).then_some(target)
        };
        let tied: HashSet<_> = held.keys().filter_map(next).collect();
        held.iter()
            .filter(|(id, _)| !tied.contains(id))
            .filter_map(|(id, &string)| {
                let first = self.notes.get(id)?;
                let (mut id, mut end) = (*id, first.end);
                while let Some(target) = next(&id) {
                    let note = self.notes.get(&target)?;
                    if note.start != end {
                        break;
                    }
                    (id, end) = (target, note.end);
                }
                Some((string, first.start, string_free(first.start, end)))
            })
            .collect()
    }

    fn check_tie(&self, source: &IndexedNote<'_>, id: Uuid) -> Result<(), ValidationError> {
        let target = self
            .notes
            .get(&id)
            .ok_or_else(|| ValidationError(format!("Missing tie target {id}.")))?;
        require(
            source.track == target.track
                && source.voice == target.voice
                && source.note.pitch == target.note.pitch
                && source.end == target.start,
            || format!("Invalid tie to note {id}."),
        )
    }

    pub fn add_id(&mut self, id: Uuid) -> Result<(), ValidationError> {
        require(!id.is_nil() && self.ids.insert(id), || {
            format!("Missing or duplicate identifier {id}.")
        })
    }
}

pub(crate) fn validate_lanes(
    lanes: &mut [(u32, Tick, Tick)],
    kind: &str,
) -> Result<(), ValidationError> {
    lanes.sort_unstable();
    require(
        lanes
            .windows(2)
            .all(|pair| pair[0].0 != pair[1].0 || pair[0].2 <= pair[1].1),
        || format!("Overlapping events in the same {kind}."),
    )
}
