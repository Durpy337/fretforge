//! Shared measure, metadata and instrument conversion.
use std::collections::{BTreeSet, HashSet};

use crate::recording::Recording;

use super::{
    BTreeMap, ImportError, MAX_MEASURES, MAX_TRACKS, MAX_VOICES, Project, Report, W, events,
    malformed, missing_or_same, nonempty,
    schema::{Bar, Endings, Entry, Meta, TrackMeta},
};
use crate::{
    import::{
        Format, TrackSource,
        providers::{ImportAvailability, Metadata, TrackMetadata},
        sources::SourceId,
    },
    music::*,
};

pub(super) struct Sources<'a> {
    pub tracks: Vec<Option<&'a TrackMeta>>,
    pub metadata: Metadata,
}

impl<'a> Sources<'a> {
    pub fn new(
        meta: &'a Meta,
        entries: &[Entry],
        song: &mut Song,
        report: &mut Report,
    ) -> Result<Self, ImportError> {
        if entries.is_empty() {
            return Err(malformed("Songsterr input has no track revisions"));
        }
        if entries.len() > MAX_TRACKS || meta.tracks.len() > MAX_TRACKS {
            return Err(ImportError::Limit("32 Songsterr tracks"));
        }
        let song_id = missing_or_same(
            entries
                .iter()
                .map(|entry| entry.revision.song_id)
                .chain([meta.song_id]),
            "song IDs",
        )?;
        let revision_id = missing_or_same(
            entries
                .iter()
                .map(|entry| entry.revision.revision_id)
                .chain([meta.revision_id]),
            "revision IDs",
        )?;
        let mut versions = BTreeSet::new();
        versions.extend(entries.iter().filter_map(|entry| entry.revision.version));
        if !versions.is_empty() {
            report.version = Some(
                versions
                    .iter()
                    .map(u16::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
        if versions.iter().any(|&version| version != 8) {
            report.warn(
                W::Metadata,
                "Songsterr JSON version other than 8 has not been verified.",
            );
        }
        song.title = nonempty(meta.title.as_ref())
            .unwrap_or("Untitled Songsterr score")
            .into();
        song.artist = nonempty(meta.artist.as_ref()).unwrap_or_default().into();
        if let Some(author) = nonempty(meta.arrangement_author.as_ref()) {
            song.contributors.push(Contributor {
                name: author.into(),
                role: "Arrangement".into(),
            });
        }
        let mut attribution = vec!["Songsterr JSON".to_owned()];
        if let Some(id) = song_id {
            attribution.push(format!("song {id}"));
        }
        if let Some(id) = revision_id {
            attribution.push(format!("revision {id}"));
        }
        song.attribution.source = attribution.join(" · ");

        let mut metadata = BTreeMap::new();
        for track in &meta.tracks {
            if let Some(id) = track.part_id
                && metadata.insert(id, track).is_some()
            {
                return Err(malformed("Duplicate Songsterr metadata part ID"));
            }
        }
        let mut seen = HashSet::new();
        let mut tracks = Vec::new();
        for entry in entries {
            let part = missing_or_same(
                [entry.track_meta.part_id, entry.revision.part_id],
                "part IDs",
            )?;
            if let Some(part) = part
                && (part < 0 || !seen.insert(part))
            {
                return Err(malformed("Invalid or duplicate Songsterr part ID"));
            }
            tracks.push(part.and_then(|id| metadata.get(&id).copied()));
        }
        if meta.tracks.len() > metadata.len() {
            report.warn(
                W::Reference,
                "Songsterr track metadata without part IDs was not matched by position.",
            );
        }
        if metadata.keys().any(|id| !seen.contains(id)) {
            report.warn(
                W::Reference,
                "The Songsterr bundle omits revisions listed in track metadata.",
            );
        }
        let metadata = Metadata {
            provider: SourceId::Songsterr,
            source_id: song_id.map(|id| id.to_string()),
            revision: revision_id.map(|id| id.to_string()),
            title: nonempty(meta.title.as_ref()).map(str::to_owned),
            artist: nonempty(meta.artist.as_ref()).map(str::to_owned),
            arrangement_author: nonempty(meta.arrangement_author.as_ref()).map(str::to_owned),
            format: Some(Format::SongsterrJson),
            tracks: None,
            recording_available: None,
            import: ImportAvailability::LocalFile,
        };
        Ok(Self { tracks, metadata })
    }
}

pub(super) fn measures(
    entries: &[Entry],
    song: &mut Song,
    report: &mut Report,
) -> Result<Vec<u32>, ImportError> {
    let count = entries
        .iter()
        .map(|entry| entry.revision.measures.len())
        .max()
        .unwrap_or(0);
    if count == 0
        || entries
            .iter()
            .any(|entry| entry.revision.measures.is_empty())
    {
        return Err(malformed("Missing Songsterr measures"));
    }
    if count > MAX_MEASURES {
        return Err(ImportError::Limit("4,096 Songsterr measures"));
    }
    if entries
        .iter()
        .any(|entry| entry.revision.measures.len() != count)
    {
        report.warn(
            W::Reference,
            "Songsterr tracks end at different measures. Missing trailing bars remain silent.",
        );
    }
    let mut meter = Meter {
        beats: 4,
        denominator: 4,
    };
    song.measures.clear();
    let mut lengths = Vec::with_capacity(count);
    for index in 0..count {
        let bars = || {
            entries
                .iter()
                .filter_map(|entry| entry.revision.measures.get(index))
        };
        if let Some([beats, denominator]) =
            missing_or_same(bars().map(|bar| bar.signature), "time signatures")?
        {
            meter = Meter { beats, denominator };
        } else if index == 0 {
            report.warn(
                W::Timing,
                "Songsterr JSON omits the initial meter. Playback uses 4/4.",
            );
        }
        let nominal = meter
            .measure_ticks()
            .filter(|ticks| *ticks > 0)
            .ok_or_else(|| malformed("Invalid Songsterr meter"))?;
        let mut pass_numbers = None;
        for bar in bars() {
            if bar.voices.len() > MAX_VOICES {
                return Err(ImportError::Limit("16 Songsterr voices in a measure"));
            }
            if bar.double_barline
                || bar
                    .extra
                    .keys()
                    .any(|key| !["time", "duration"].contains(&key.as_str()))
            {
                report.warn_at(W::Metadata, "Songsterr bar formatting or an unrecognized measure field could not be mapped.", || format!("measure {}", index + 1));
            }
            if let Some(ending) = &bar.alternate_ending {
                let passes = ending_passes(ending)?;
                if pass_numbers.as_ref().is_some_and(|prior| *prior != passes) {
                    return Err(malformed("Conflicting Songsterr alternate endings"));
                }
                pass_numbers = Some(passes);
            }
        }
        let section = bars().find_map(|bar| {
            bar.marker
                .as_ref()
                .map(|mark| mark.as_str().trim())
                .filter(|text| !text.is_empty())
        });
        if bars()
            .filter_map(|bar| bar.marker.as_ref())
            .any(|mark| !mark.as_str().trim().is_empty() && section != Some(mark.as_str().trim()))
        {
            report.warn_at(
                W::Metadata,
                "Multiple Songsterr section labels share a measure. The first label was kept.",
                || format!("measure {}", index + 1),
            );
        }
        let repeat_end = missing_or_same(
            bars().flat_map(|bar| [bar.repeat, bar.repeat_count]),
            "repeat counts",
        )?
        .filter(|&count| count > 0);
        if repeat_end == Some(1) {
            return Err(malformed(
                "Songsterr repeat count must include at least two passes",
            ));
        }
        let length_ticks = if bars().any(|bar| bar.pickup) {
            Some(pickup(bars(), nominal)?)
        } else {
            None
        };
        song.measures.push(Measure {
            meter,
            length_ticks,
            section: section.map(str::to_owned),
            repeat_start: bars().any(|bar| bar.repeat_start),
            repeat_end,
            ending_passes: pass_numbers.unwrap_or_default(),
            navigation: Vec::new(),
            triplet_feel: None,
        });
        lengths.push(length_ticks.unwrap_or(nominal));
    }
    Ok(lengths)
}

fn ending_passes(ending: &Endings) -> Result<Vec<u8>, ImportError> {
    match ending {
        Endings::Passes(passes)
            if passes.len() <= 8 && passes.iter().all(|n| (1..=8).contains(n)) =>
        {
            let mut result = passes.clone();
            result.sort_unstable();
            result.dedup();
            Ok(result)
        }
        Endings::Mask(mask) => Ok((0..8)
            .filter(|i| mask & (1 << i) != 0)
            .map(|i| i + 1)
            .collect()),
        Endings::Passes(_) => Err(malformed("Invalid Songsterr alternate ending passes")),
    }
}

fn pickup<'a>(bars: impl Iterator<Item = &'a Bar>, nominal: u32) -> Result<u32, ImportError> {
    let mut length = 0;
    for bar in bars.filter(|bar| !bar.rest) {
        for voice in bar.voices.iter().filter(|voice| !voice.rest) {
            if !voice.beats.iter().any(events::has_notes) {
                continue;
            }
            let mut end = super::super::rhythm::Time::ZERO;
            for beat in voice.beats.iter().filter(|beat| beat.grace_note.is_none()) {
                end = end.add(events::duration(beat)?)?;
            }
            length = length.max(end.ticks());
        }
    }
    if !(1..nominal).contains(&length) {
        return Err(malformed(
            "Explicit Songsterr pickup has no usable partial duration",
        ));
    }
    Ok(length)
}

pub(super) fn tempos(
    entries: &[Entry],
    starts: &[Tick],
    report: &mut Report,
) -> Result<Vec<Tempo>, ImportError> {
    let mut points = BTreeMap::new();
    let mut count = 0;
    for entry in entries {
        if !entry.revision.automations.extra.is_empty() {
            report.warn(
                W::Controller,
                "Songsterr automation other than tempo was not mapped.",
            );
        }
        for point in &entry.revision.automations.tempo {
            count += 1;
            if count > 32_768 {
                return Err(ImportError::Limit("32,768 Songsterr tempo entries"));
            }
            let Some([start, end]) = starts
                .get(point.measure..)
                .and_then(|tail| tail.first_chunk())
            else {
                return Err(malformed("Songsterr tempo references a missing measure"));
            };
            if point.division == 0
                || !(0.0..=f64::from(point.division)).contains(&point.position)
                || !(1.0..=1000.0).contains(&point.bpm)
            {
                return Err(malformed("Invalid Songsterr tempo automation"));
            }
            let offset = ((*end - *start) as f64 * point.position / f64::from(point.division))
                .round() as u64;
            let tick = start + offset;
            let bpm = (point.bpm * 1000.0).round() as u32;
            if tick >= *starts.last().unwrap() {
                report.warn(
                    W::Timing,
                    "A Songsterr tempo at the score end has no following music.",
                );
            } else if points
                .insert(tick, bpm)
                .is_some_and(|previous| previous != bpm)
            {
                return Err(malformed("Conflicting Songsterr tempo automation"));
            }
        }
    }
    if let std::collections::btree_map::Entry::Vacant(entry) = points.entry(0) {
        entry.insert(120_000);
        report.warn(
            W::Timing,
            "Songsterr JSON omits an opening tempo. Playback begins at 120 BPM.",
        );
    }
    Ok(points
        .into_iter()
        .map(|(tick, milli_bpm)| Tempo { tick, milli_bpm })
        .collect())
}

pub(super) struct ImportedTrack {
    pub instrument: Instrument,
    pub source: TrackSource,
    pub carrier: Option<Tuning>,
    pub mixer: Mixer,
    pub metadata: TrackMetadata,
}

pub(super) fn instrument(
    entry: &Entry,
    shared: Option<&TrackMeta>,
    report: &mut Report,
) -> Result<ImportedTrack, ImportError> {
    let revision = &entry.revision;
    let meta = &entry.track_meta;
    let source_name = nonempty(meta.title.as_ref())
        .or_else(|| nonempty(meta.name.as_ref()))
        .or_else(|| {
            shared.and_then(|meta| {
                nonempty(meta.title.as_ref()).or_else(|| nonempty(meta.name.as_ref()))
            })
        })
        .or_else(|| nonempty(revision.name.as_ref()));
    let name = source_name.unwrap_or("Songsterr track");
    let program = missing_or_same(
        [
            revision.instrument_id,
            meta.instrument_id,
            shared.and_then(|meta| meta.instrument_id),
        ],
        "instrument IDs",
    )?;
    let percussion_declared = meta
        .is_drums
        .or_else(|| shared.and_then(|meta| meta.is_drums));
    let drums = program == Some(1024)
        || meta.is_drums == Some(true)
        || shared.is_some_and(|meta| meta.is_drums == Some(true));
    let authored_program = program.filter(|program| *program <= 127);
    let program = match program {
        _ if drums => Some(0),
        Some(program @ 0..=127) => Some(program),
        _ => {
            report.warn_at(
                W::Instrument,
                "Unknown Songsterr instrument. The playback instrument remains unspecified.",
                || name.into(),
            );
            None
        }
    };
    let raw_tuning = revision
        .tuning
        .as_ref()
        .or(meta.tuning.as_ref())
        .or(shared.and_then(|meta| meta.tuning.as_ref()))
        .filter(|pitches| !pitches.is_empty());
    let inferred_frets = revision
        .measures
        .iter()
        .flat_map(|bar| &bar.voices)
        .flat_map(|voice| &voice.beats)
        .flat_map(|beat| &beat.notes)
        .filter_map(|note| note.fret.and_then(|fret| u16::try_from(fret).ok()))
        .max()
        .unwrap_or(0);
    let capo = revision.capo.unwrap_or(0);
    let frets = revision
        .frets
        .unwrap_or(inferred_frets.saturating_add(capo));
    let carrier = if let Some(pitches) = raw_tuning.filter(|_| !drums) {
        if pitches.len() > 32
            || frets > 128
            || capo > frets
            || revision.strings.is_some_and(|count| count != pitches.len())
            || pitches.iter().any(|pitch| {
                !(0..=127).contains(pitch) || i32::from(*pitch) + i32::from(capo) > 127
            })
        {
            return Err(malformed(
                "Invalid Songsterr tuning, string count, fret limit or capo",
            ));
        }
        if [
            meta.tuning.as_ref(),
            shared.and_then(|meta| meta.tuning.as_ref()),
        ]
        .into_iter()
        .flatten()
        .any(|other| !other.is_empty() && other != pitches)
        {
            report.warn_at(W::Instrument, "Songsterr track listing tuning differs from the revision. The revision tuning takes precedence.", || name.into());
        }
        if revision.frets.is_none() {
            report.warn_at(W::Instrument, "Songsterr omits the fret limit. Only the range evidenced by the score is retained.", || name.into());
        }
        Some(
            Tuning::new(
                pitches
                    .iter()
                    .rev()
                    .map(|pitch| Pitch(*pitch + capo as i16))
                    .collect(),
                frets - capo,
            )
            .map_err(|error| malformed(error.to_string()))?,
        )
    } else {
        if capo > 0 && !drums {
            report.warn_at(
                W::Instrument,
                "Songsterr capo is present without a tuning and could not be placed.",
                || name.into(),
            );
        }
        None
    };
    let fretted = !drums && program.is_none_or(|program| (24..=39).contains(&program));
    let tuning = carrier.clone().filter(|_| fretted);
    let part_id = revision.part_id.or(meta.part_id);
    let metadata = TrackMetadata {
        part_id: part_id.map(|id| id.to_string()),
        name: source_name.map(str::to_owned),
        instrument: nonempty(revision.instrument.as_ref()).map(str::to_owned),
        midi_program: authored_program
            .filter(|_| !drums)
            .map(|program| program as u8),
        percussion: if drums {
            Some(true)
        } else {
            percussion_declared.or(authored_program.map(|_| false))
        },
        tuning: tuning.as_ref().map(|tuning| tuning.open_strings().to_vec()),
        string_count: if fretted {
            tuning
                .as_ref()
                .map(|tuning| tuning.open_strings().len())
                .or(revision.strings.filter(|count| (1..=32).contains(count)))
        } else {
            None
        },
    };
    if carrier.is_some() && !fretted {
        report.warn_at(W::Fingering, "Songsterr pitch-carrier tuning on an unfretted instrument is used to recover pitch; guitar fingerings are omitted.", || name.into());
    }
    if revision.extra.keys().any(|key| {
        ![
            "newLyrics",
            "withLyrics",
            "tuningFlat",
            "youtubeVideoId",
            "youtubeId",
            "youtubeUrl",
            "recording",
            "recordings",
            "offset",
            "timings",
            "sync",
            "syncPoints",
            "measureTimes",
            "beatTimes",
        ]
        .contains(&key.as_str())
    }) {
        report.warn_at(
            W::Metadata,
            "Unrecognized Songsterr revision metadata was omitted.",
            || name.into(),
        );
    }
    if revision
        .extra
        .get("withLyrics")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
    {
        report.warn_at(
            W::Metadata,
            "Songsterr lyrics have no native timed-lyrics mapping.",
            || name.into(),
        );
    }
    let mixer = Mixer {
        volume: scale_mix(revision.volume, 0.0, 1.0, 100.0, "volume", name, report) as u8,
        pan: scale_mix(revision.balance, -1.0, 1.0, 0.0, "balance", name, report) as i8,
        ..Mixer::default()
    };
    let bank = if drums { 128 } else { 0 };
    let preset = program.map(|program| format!("gm:{bank}:{program}"));
    let instrument = Instrument {
        library: None,
        name: nonempty(revision.instrument.as_ref())
            .unwrap_or(name)
            .into(),
        preset,
        tuning,
    };
    let strings = raw_tuning
        .filter(|_| !drums)
        .into_iter()
        .flatten()
        .rev()
        .map(|pitch| ((pitch % 12) as i8, (pitch / 12 - 1) as i8))
        .collect();
    Ok(ImportedTrack {
        instrument,
        source: TrackSource {
            name: name.into(),
            strings,
            frets: if drums { 0 } else { frets.min(128) as u8 },
            capo: if drums { 0 } else { i32::from(capo) },
            partial_capo: None,
            program: program.map_or(-1, i32::from),
            percussion: drums,
            source_id: part_id,
            staff: None,
            bank: program.map(|_| bank),
        },
        carrier,
        mixer,
        metadata,
    })
}

fn scale_mix(
    input: Option<f64>,
    lo: f64,
    hi: f64,
    fallback: f64,
    field: &str,
    name: &str,
    report: &mut Report,
) -> f64 {
    match input {
        Some(value) if (lo..=hi).contains(&value) => (value * 100.0).round(),
        Some(_) => {
            report.warn_at(
                W::Instrument,
                "Songsterr mixer value is outside the supported normalized range.",
                || format!("{name} · {field}"),
            );
            fallback
        }
        None => fallback,
    }
}

pub(super) fn recordings(
    meta: &Meta,
    revisions: &[Entry],
    project: &mut Project,
    report: &mut Report,
) {
    // The upstream revision types have no recording schema. Accept a direct
    // reference only when explicitly identified in locally supplied metadata.
    let extras =
        || std::iter::once(&meta.extra).chain(revisions.iter().map(|entry| &entry.revision.extra));
    let reference = extras()
        .flat_map(|extra| {
            ["youtubeVideoId", "youtubeId", "youtubeUrl"]
                .iter()
                .filter_map(|key| extra.get(*key))
        })
        .collect::<Vec<_>>();
    let ids = reference
        .iter()
        .map(|value| {
            value
                .as_str()
                .and_then(|text| crate::recording::normalize_youtube_id(text).ok())
        })
        .collect::<Option<BTreeSet<_>>>();
    if let Some(id) = ids
        .as_ref()
        .filter(|ids| ids.len() == 1)
        .and_then(|ids| ids.first())
    {
        if let Ok(mut recording) = Recording::youtube(project.song.title.clone(), id) {
            recording.attribution.source = project.song.attribution.source.clone();
            project.recordings.push(recording);
        }
    } else if !reference.is_empty() {
        report.warn(
            W::Metadata,
            "Invalid or conflicting explicit Songsterr YouTube references were omitted.",
        );
    }
    if extras().flat_map(|extra| extra.keys()).any(|key| {
        [
            "recording",
            "recordings",
            "offset",
            "timings",
            "sync",
            "syncPoints",
            "measureTimes",
            "beatTimes",
        ]
        .contains(&key.as_str())
    }) {
        report.warn(W::Metadata, "Songsterr recording or synchronization fields lack verified units and revision semantics. No alignment was imported.");
    }
}
