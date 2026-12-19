//! Data-only ingress for explicitly supplied Songsterr browser metadata.
//! Metadata fields reviewed against Ryan Roberts' MIT bookmarklet at
//! d74a6d705419391502e4a1ca6c16e38473c77ad0. See UPSTREAM-LICENSE.txt.
use std::{collections::HashSet, path::Path};

use serde::Deserialize;

use super::{
    ImportError, MAX_TRACKS, Report, W, input,
    link::songsterr_link,
    missing_or_same, nonempty,
    recordings::{AuthoredRecording, is_recording_field, youtube_references},
    schema::{Entry, Extra, Meta, TrackMeta},
    score::source_identity,
};

const MAX_METADATA: usize = 128 * 1024;
const METADATA_LIMIT: &str = "128 KiB Songsterr browser metadata";
const MAX_JS_INTEGER: u64 = (1 << 53) - 1;

/// Validated identity and descriptive metadata. It contains no score bytes or
/// instructions for finding them.
pub struct BrowserMetadata(Payload);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Payload {
    song_id: u64,
    revision_id: u64,
    title: Option<String>,
    artist: Option<String>,
    tracks: Vec<TrackMeta>,
    by_link_url: Option<String>,
    fretforge_recording: Option<AuthoredRecording>,
    #[serde(flatten)]
    extra: Extra,
}

impl BrowserMetadata {
    /// Read only the file the user selected. No paths supplied by it are opened.
    pub fn from_file(path: &Path) -> Result<Self, ImportError> {
        Self::parse(&input::read(path, MAX_METADATA, METADATA_LIMIT)?)
    }

    /// Accept decoded metadata JSON. A page, URL fragment or score body is not metadata.
    pub fn parse(bytes: &[u8]) -> Result<Self, ImportError> {
        input::preflight(bytes, MAX_METADATA, METADATA_LIMIT, 16_384)?;
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let mut payload: Payload = serde_json::from_slice(bytes).map_err(|error| {
            invalid(format!(
                "Expected browser metadata JSON at line {}, column {}.",
                error.line(),
                error.column()
            ))
        })?;
        if !(1..=MAX_JS_INTEGER).contains(&payload.song_id)
            || !(1..=MAX_JS_INTEGER).contains(&payload.revision_id)
        {
            return Err(invalid(
                "Song and revision must be positive, safe integer IDs.",
            ));
        }
        if !(1..=MAX_TRACKS).contains(&payload.tracks.len()) {
            return Err(invalid("Browser metadata requires 1 to 32 tracks."));
        }
        if let Some(url) = payload.by_link_url.take() {
            let link = songsterr_link(&url).map_err(invalid)?;
            if link.song_id != payload.song_id
                || link.revision_id.is_some_and(|id| id != payload.revision_id)
                || link
                    .track_index
                    .is_some_and(|index| index as usize >= payload.tracks.len())
            {
                return Err(invalid(
                    "The Songsterr link conflicts with the metadata identity or track list.",
                ));
            }
        }
        check_text(&mut payload.title)?;
        check_text(&mut payload.artist)?;
        let mut parts = HashSet::new();
        for track in &mut payload.tracks {
            let part = track
                .part_id
                .filter(|id| (0..=1000).contains(id))
                .ok_or_else(|| {
                    invalid("Each browser metadata track needs a part ID from 0 to 1000.")
                })?;
            if !parts.insert(part) {
                return Err(invalid("Duplicate browser metadata part ID."));
            }
            if track.instrument_id.is_some_and(|id| id > 1024)
                || track.tuning.as_ref().is_some_and(|tuning| {
                    tuning.len() > 32 || tuning.iter().any(|pitch| !(0..=127).contains(pitch))
                })
            {
                return Err(invalid(
                    "Browser metadata contains an invalid instrument ID or tuning.",
                ));
            }
            check_text(&mut track.title)?;
            check_text(&mut track.name)?;
        }

        // The sender's hashes, transport hints, URLs, tokens and unrelated data
        // cannot become retrieval parameters or part of saved provenance.
        payload.extra.retain(|key, _| is_recording_field(key));
        let mut ids = youtube_references(&payload.extra)
            .map(super::recordings::youtube_reference)
            .collect::<Option<HashSet<_>>>()
            .ok_or_else(|| invalid("Invalid YouTube reference in browser metadata."))?;
        if let Some(recording) = &mut payload.fretforge_recording {
            recording.check(payload.song_id, payload.revision_id)?;
            ids.insert(recording.video.clone());
        }
        if ids.len() > 1 {
            return Err(invalid(
                "Conflicting YouTube references in browser metadata.",
            ));
        }
        Ok(Self(payload))
    }

    pub fn identity(&self) -> (u64, u64) {
        (self.0.song_id, self.0.revision_id)
    }

    pub fn title(&self) -> Option<&str> {
        self.0.title.as_deref()
    }

    pub fn track_count(&self) -> usize {
        self.0.tracks.len()
    }

    pub(super) fn recording(&self) -> Option<&AuthoredRecording> {
        self.0.fretforge_recording.as_ref()
    }

    pub(super) fn recording_fields(&self) -> &Extra {
        &self.0.extra
    }

    /// Copy descriptive fields only. Instruments, tunings, note data and existing
    /// score labels remain authoritative. Return whether the score supplies both IDs.
    pub(super) fn attach(
        &self,
        meta: &mut Meta,
        entries: &mut [Entry],
        report: &mut Report,
    ) -> Result<bool, ImportError> {
        let (song_id, revision_id) = source_identity(meta, entries)?;
        if song_id.is_some_and(|id| id != self.0.song_id)
            || revision_id.is_some_and(|id| id != self.0.revision_id)
        {
            return Err(invalid(
                "Browser metadata describes a different song or revision than the selected score.",
            ));
        }
        let confirmed = song_id.is_some() && revision_id.is_some();
        if !confirmed {
            report.warn(W::Reference, "The selected score does not confirm both browser metadata IDs. Attribution uses the locally supplied metadata.");
        }
        meta.song_id = Some(self.0.song_id);
        meta.revision_id = Some(self.0.revision_id);
        if nonempty(meta.title.as_ref()).is_none() {
            meta.title.clone_from(&self.0.title);
        }
        if nonempty(meta.artist.as_ref()).is_none() {
            meta.artist.clone_from(&self.0.artist);
        }
        for entry in entries {
            if nonempty(entry.track_meta.title.as_ref()).is_some()
                || nonempty(entry.track_meta.name.as_ref()).is_some()
                || nonempty(entry.revision.name.as_ref()).is_some()
            {
                continue;
            }
            let part = missing_or_same(
                [entry.track_meta.part_id, entry.revision.part_id],
                "part IDs",
            )?;
            let Some(part) = part else { continue };
            let Some(track) = self
                .0
                .tracks
                .iter()
                .find(|track| track.part_id == Some(part))
            else {
                continue;
            };
            if !meta.tracks.iter().any(|existing| {
                existing.part_id == Some(part)
                    && (nonempty(existing.title.as_ref()).is_some()
                        || nonempty(existing.name.as_ref()).is_some())
            }) {
                entry.track_meta.title.clone_from(&track.title);
                entry.track_meta.name.clone_from(&track.name);
            }
        }
        Ok(confirmed)
    }
}

fn check_text(text: &mut Option<String>) -> Result<(), ImportError> {
    if let Some(value) = text {
        if value.chars().count() > 300 || value.chars().any(char::is_control) {
            return Err(invalid(
                "Browser metadata text must be at most 300 characters without control characters.",
            ));
        }
        *text = nonempty(Some(value)).map(str::to_owned);
    }
    Ok(())
}

pub(super) fn invalid(message: impl Into<String>) -> ImportError {
    ImportError::MalformedSongsterr(message.into())
}
