//! Convert explicit recording references to inert native recording metadata.
use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::Value;

use crate::recording::{Marker, Milliseconds, MusicalPosition, Recording, normalize_youtube_id};

use super::{
    ImportError, Project, Report, W,
    handoff::{BrowserMetadata, invalid},
    schema::{Entry, Extra, Meta},
};

const YOUTUBE_FIELDS: [&str; 3] = ["youtubeVideoId", "youtubeId", "youtubeUrl"];
const AMBIGUOUS_FIELDS: [&str; 8] = [
    "recording",
    "recordings",
    "offset",
    "timings",
    "sync",
    "syncPoints",
    "measureTimes",
    "beatTimes",
];

/// Explicit local FretForge contract. The browser bookmarklet does not supply it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct AuthoredRecording {
    version: u16,
    song_id: u64,
    revision_id: u64,
    pub(super) video: String,
    duration_ms: Option<u64>,
    #[serde(default)]
    markers: Vec<AuthoredMarker>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AuthoredMarker {
    measure: u32,
    beat: Option<u8>,
    time_ms: u64,
}

impl AuthoredRecording {
    pub(super) fn check(&mut self, song_id: u64, revision_id: u64) -> Result<(), ImportError> {
        if self.version != 1 || self.song_id != song_id || self.revision_id != revision_id {
            return Err(invalid(
                "Recording metadata needs supported version 1 and the same song and revision.",
            ));
        }
        self.video =
            normalize_youtube_id(&self.video).map_err(|error| invalid(error.to_string()))?;
        if self.duration_ms == Some(0)
            || self.markers.len() > 4096
            || self.markers.windows(2).any(|pair| {
                pair[0].time_ms >= pair[1].time_ms
                    || (pair[0].measure, pair[0].beat.unwrap_or(0))
                        >= (pair[1].measure, pair[1].beat.unwrap_or(0))
            })
            || self.duration_ms.is_some_and(|duration| {
                self.markers
                    .last()
                    .is_some_and(|last| last.time_ms > duration)
            })
        {
            return Err(invalid(
                "Recording markers need increasing score positions and times within the recording duration.",
            ));
        }
        Ok(())
    }
}

pub(super) fn is_recording_field(key: &str) -> bool {
    YOUTUBE_FIELDS.contains(&key) || AMBIGUOUS_FIELDS.contains(&key)
}

pub(super) fn youtube_references(extra: &Extra) -> impl Iterator<Item = &Value> {
    YOUTUBE_FIELDS.iter().filter_map(|key| extra.get(*key))
}

pub(super) fn youtube_reference(value: &Value) -> Option<String> {
    value
        .as_str()
        .and_then(|text| normalize_youtube_id(text).ok())
}

pub(super) fn apply(
    meta: &Meta,
    revisions: &[Entry],
    handoff: Option<&BrowserMetadata>,
    confirmed_score_identity: bool,
    project: &mut Project,
    report: &mut Report,
) {
    let extras = || {
        std::iter::once(&meta.extra)
            .chain(revisions.iter().map(|entry| &entry.revision.extra))
            .chain(handoff.map(BrowserMetadata::recording_fields))
    };
    let authored = handoff.and_then(BrowserMetadata::recording);
    let ids = extras()
        .flat_map(youtube_references)
        .map(youtube_reference)
        .chain(authored.map(|recording| Some(recording.video.clone())))
        .collect::<Option<BTreeSet<_>>>();
    match ids {
        Some(ids) if ids.len() == 1 => {
            let id = ids.first().expect("one recording ID");
            if let Ok(mut recording) = Recording::youtube(project.song.title.clone(), id) {
                // Imported references keep the explicit-marker workflow and stay inert until aligned.
                recording.synchronization = None;
                recording.attribution.source = project.song.attribution.source.clone();
                if let Some(authored) = authored {
                    recording.duration = authored.duration_ms.map(Milliseconds);
                    if confirmed_score_identity {
                        recording.markers = authored
                            .markers
                            .iter()
                            .map(|marker| Marker {
                                position: marker.beat.map_or(
                                    MusicalPosition::Measure {
                                        measure: marker.measure,
                                    },
                                    |beat| MusicalPosition::Beat {
                                        measure: marker.measure,
                                        beat,
                                    },
                                ),
                                timestamp: Milliseconds(marker.time_ms),
                            })
                            .collect();
                    } else if !authored.markers.is_empty() {
                        report.warn(W::Reference, "Recording markers were omitted because the selected score does not supply both matching song and revision IDs.");
                    }
                }
                project.recordings.push(recording);
            }
        }
        Some(ids) if ids.is_empty() => {}
        _ => report.warn(
            W::Metadata,
            "Invalid or conflicting explicit Songsterr YouTube references were omitted.",
        ),
    }
    if extras()
        .flat_map(|extra| extra.keys())
        .any(|key| AMBIGUOUS_FIELDS.contains(&key.as_str()))
    {
        report.warn(W::Metadata, "Songsterr recording or synchronization fields lack verified units and revision semantics. Those fields were ignored.");
    }
}
