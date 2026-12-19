//! Offline Songsterr revision interpreter. Source conventions adapted from
//! Ryan Roberts' MIT converter at d74a6d705419391502e4a1ca6c16e38473c77ad0.
//! See UPSTREAM-LICENSE.txt. No retrieval or Guitar Pro intermediate.
mod effects;
mod events;
mod schema;
mod score;

use std::{collections::BTreeMap, fs::File, io::Read, path::Path};

use crate::{music::*, project::Project};
use uuid::Uuid;

use super::{Format, ImportError, Imported, Report, WarningKind as W, malformed, validated};
use schema::{Bundle, Document, Entry, Meta, TrackMeta};

pub const MAX_JSON_BYTES: usize = 8 * 1024 * 1024;
const MAX_TRACKS: usize = 32;
const MAX_MEASURES: usize = 4096;
const MAX_VOICES: usize = 16;
const MAX_BEATS: usize = 120_000;
const MAX_NOTES: usize = 100_000;

/// Read a local Songsterr JSON file through the same limit as the byte API.
pub fn read_input(path: &Path) -> Result<Vec<u8>, ImportError> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| {
            file.take((MAX_JSON_BYTES + 1) as u64)
                .read_to_end(&mut bytes)
        })
        .map_err(ImportError::Io)?;
    if bytes.len() > MAX_JSON_BYTES {
        return Err(ImportError::Limit("8 MiB Songsterr JSON"));
    }
    Ok(bytes)
}

/// Convert an explicitly supplied local revision or a {meta, revisions} bundle.
/// This entry point is independent of the public URL import path.
pub fn interpret(bytes: &[u8]) -> Result<Imported, ImportError> {
    preflight(bytes)?;
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let Bundle { meta, revisions } = match serde_json::from_slice::<Document>(bytes)
        .map_err(|error| malformed(format!("Songsterr JSON: {error}")))?
    {
        Document::Bundle(bundle) => bundle,
        Document::Revision(revision) => Bundle {
            meta: Meta::default(),
            revisions: vec![Entry {
                track_meta: TrackMeta::default(),
                revision,
            }],
        },
    };
    let mut report = Report::new(Format::SongsterrJson);
    let mut song = Song::blank();
    let sources = score::Sources::new(&meta, &revisions, &mut song, &mut report)?;
    let lengths = score::measures(&revisions, &mut song, &mut report)?;
    report.measures = lengths.len();
    let mut starts = vec![0];
    for length in &lengths {
        starts.push(starts.last().unwrap() + Tick::from(*length));
    }
    song.tempos = score::tempos(&revisions, &starts, &mut report)?;
    let mut budget = events::Budget::default();
    for (i, (entry, metadata)) in revisions.iter().zip(sources.tracks).enumerate() {
        let (instrument, track_source, carrier, mixer) =
            score::instrument(entry, metadata, &mut report)?;
        let mut track = Track {
            id: Uuid::new_v4(),
            name: track_source.name.clone(),
            instrument,
            mixer,
            events: Vec::new(),
            articulation_spans: Vec::new(),
            tuplets: Vec::new(),
            performance: None,
        };
        let context = events::TrackInput {
            index: i,
            starts: &starts,
            carrier: carrier.as_ref(),
            percussion: track_source.percussion,
        };
        events::convert(
            &entry.revision,
            &mut track,
            context,
            &mut budget,
            &mut report,
        )?;
        report.tracks.push(track_source);
        song.tracks.push(track);
    }
    let mut project = Project::new(song);
    score::recordings(&meta, &revisions, &mut project, &mut report);
    if report.notes == 0 {
        return Err(malformed("Songsterr revisions contain no playable notes"));
    }
    validated(project, report)
}

/// Bound ignored data as well as recognized data before deserialization.
fn preflight(bytes: &[u8]) -> Result<(), ImportError> {
    if bytes.len() > MAX_JSON_BYTES {
        return Err(ImportError::Limit("8 MiB Songsterr JSON"));
    }
    let mut string = false;
    let mut escape = false;
    let mut string_length = 0;
    let mut depth = 0usize;
    let mut entries = 0;
    for &b in bytes {
        if string {
            string_length += 1;
            if string_length > 8192 {
                return Err(ImportError::Limit("8 KiB Songsterr JSON string"));
            }
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                string = false;
            }
            continue;
        }
        match b {
            b'"' => {
                string = true;
                string_length = 0;
            }
            b'{' | b'[' => {
                depth += 1;
                entries += 1;
                if depth > 48 {
                    return Err(ImportError::Limit("48 levels of Songsterr JSON"));
                }
            }
            b'}' | b']' => depth = depth.saturating_sub(1),
            b',' | b':' => entries += 1,
            _ => {}
        }
        if entries > 1_500_000 {
            return Err(ImportError::Limit("Songsterr JSON structure count"));
        }
    }
    Ok(())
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
