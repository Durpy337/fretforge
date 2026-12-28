//! Offline Songsterr revision interpreter. Source conventions adapted from
//! Ryan Roberts' MIT converter at d74a6d705419391502e4a1ca6c16e38473c77ad0.
//! See UPSTREAM-LICENSE.txt. No retrieval or Guitar Pro intermediate.
mod effects;
mod events;
mod handoff;
mod input;
pub(super) mod link;
mod recordings;
mod schema;
mod score;

use std::collections::BTreeMap;

use crate::{music::*, project::Project};
use uuid::Uuid;

use super::{Format, ImportError, Imported, Report, WarningKind as W, malformed, validated};
use schema::Bundle;

pub use handoff::BrowserMetadata;
pub use input::{MAX_JSON_BYTES, read_input};
const MAX_TRACKS: usize = 32;
const MAX_MEASURES: usize = 4096;
const MAX_VOICES: usize = 16;
const MAX_BEATS: usize = 120_000;
const MAX_NOTES: usize = 100_000;

/// Convert an explicitly supplied local revision or a {meta, revisions} bundle.
/// This entry point is independent of the public URL import path.
pub fn interpret(bytes: &[u8]) -> Result<Imported, ImportError> {
    interpret_with_metadata(bytes, None)
}

/// Interpret an explicitly supplied score with optional validated browser metadata.
pub fn interpret_with_metadata(
    bytes: &[u8],
    handoff: Option<&BrowserMetadata>,
) -> Result<Imported, ImportError> {
    interpret_revision(bytes, handoff).map_err(|error| match error {
        ImportError::Malformed(message) => ImportError::MalformedSongsterr(message),
        other => other,
    })
}

fn interpret_revision(
    bytes: &[u8],
    handoff: Option<&BrowserMetadata>,
) -> Result<Imported, ImportError> {
    let Bundle {
        mut meta,
        mut revisions,
    } = input::bundle(bytes)?;
    let mut report = Report::new(Format::SongsterrJson);
    let confirmed_score_identity = handoff
        .map(|metadata| metadata.attach(&mut meta, &mut revisions, &mut report))
        .transpose()?
        .unwrap_or(false);
    let mut song = Song::blank();
    let score::Sources {
        tracks,
        mut metadata,
    } = score::Sources::new(&meta, &revisions, &mut song, &mut report)?;
    if handoff.is_some() && !confirmed_score_identity {
        song.attribution
            .source
            .push_str(" · locally supplied metadata");
    }
    let lengths = score::measures(&revisions, &mut song, &mut report)?;
    report.measures = lengths.len();
    let mut starts = vec![0];
    for length in &lengths {
        starts.push(starts.last().unwrap() + Tick::from(*length));
    }
    song.tempos = score::tempos(&revisions, &starts, &mut report)?;
    let mut budget = events::Budget::default();
    let mut track_metadata = Vec::with_capacity(revisions.len());
    for (i, (entry, shared)) in revisions.iter().zip(tracks).enumerate() {
        let score::ImportedTrack {
            instrument,
            source,
            carrier,
            mixer,
            metadata,
        } = score::instrument(entry, shared, &mut report)?;
        let mut track = Track {
            id: Uuid::new_v4(),
            name: source.name.clone(),
            instrument,
            mixer,
            events: Vec::new(),
            articulation_spans: Vec::new(),
            spare: Vec::new(),
            tuplets: Vec::new(),
            performance: None,
        };
        let context = events::TrackInput {
            index: i,
            starts: &starts,
            carrier: carrier.as_ref(),
            percussion: source.percussion,
        };
        events::convert(
            &entry.revision,
            &mut track,
            context,
            &mut budget,
            &mut report,
        )?;
        report.tracks.push(source);
        track_metadata.push(metadata);
        song.tracks.push(track);
    }
    let mut project = Project::new(song);
    recordings::apply(
        &meta,
        &revisions,
        handoff,
        confirmed_score_identity,
        &mut project,
        &mut report,
    );
    metadata.tracks = Some(track_metadata);
    metadata.recording_available = project.recordings.first().map(|_| true);
    report.provider = Some(metadata);
    if report.notes == 0 {
        return Err(malformed("Songsterr revisions contain no playable notes"));
    }
    validated(project, report)
}

fn nonempty(text: Option<&String>) -> Option<&str> {
    text.map(|text| text.trim()).filter(|text| !text.is_empty())
}

fn missing_or_same<T: Copy + Eq>(
    values: impl IntoIterator<Item = Option<T>>,
    field: &'static str,
) -> Result<Option<T>, ImportError> {
    let mut result = None;
    for value in values.into_iter().flatten() {
        if result.is_some_and(|previous| previous != value) {
            return Err(malformed(format!("Conflicting Songsterr {field}")));
        }
        result = Some(value);
    }
    Ok(result)
}
