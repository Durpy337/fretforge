//! Provider identity and normalized metadata, independent of transport and desktop state.
use crate::music::Pitch;

use super::{Format, online, sources::SourceId};

/// Evidence from a validated source. An absent value is unknown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Metadata {
    pub provider: SourceId,
    pub source_id: Option<String>,
    pub revision: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub arrangement_author: Option<String>,
    pub format: Option<Format>,
    pub tracks: Option<Vec<TrackMetadata>>,
    pub recording_available: Option<bool>,
    pub import: ImportAvailability,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackMetadata {
    pub part_id: Option<String>,
    pub name: Option<String>,
    pub instrument: Option<String>,
    pub midi_program: Option<u8>,
    pub percussion: Option<bool>,
    /// Open sounding pitches in native string order. A pitch carrier on an
    /// unfretted part does not count as a playable tuning.
    pub tuning: Option<Vec<Pitch>>,
    pub string_count: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportAvailability {
    Unknown,
    Unavailable,
    LocalFile,
    LiveScore,
}

pub const SONGSTERR_LIVE_STATUS: &str = "FretForge has no verified Songsterr score download method. Choose a local JSON file or import an authorized Guitar Pro or MIDI export.";

pub const RECORDING_WITHOUT_SYNC: &str =
    "YouTube reference preserved. The source supplied no verified synchronization map.";

pub const RECORDING_UNKNOWN: &str = "No verified recording association in this source.";

pub struct SongsterrLink {
    pub song_id: u64,
    /// Index on the specified revision, distinct from a JSON part ID.
    pub track_index: Option<u32>,
    pub revision_id: Option<u64>,
}

/// Recognize a public song page offline. Query parameters and fragments carry
/// no verified revision or part identity and are never retained.
pub fn songsterr_link(input: &str) -> Result<SongsterrLink, &'static str> {
    let input = input.trim();
    let url = online::checked_url(input)
        .map_err(|_| "Enter a public HTTPS Songsterr song link without credentials.")?;
    if !matches!(url.host_str(), Some("www.songsterr.com" | "songsterr.com")) {
        return Err("Use a link from songsterr.com.");
    }
    // Inspect the raw route so dot segments normalized by the URL parser
    // cannot make an unrelated path appear to be a song permalink.
    let path = input
        .split_once("://")
        .map(|(_, rest)| rest.split(['?', '#']).next().unwrap_or_default())
        .and_then(|rest| rest.split_once('/'))
        .map(|(_, path)| path.strip_suffix('/').unwrap_or(path));
    let invalid = "Paste a Songsterr song or track page link.";
    let page = path
        .and_then(|path| path.strip_prefix("a/wsa/"))
        .ok_or(invalid)?;
    let (page, revision_id) = match page.split_once('/') {
        Some((page, revision)) => (
            page,
            Some(
                revision
                    .strip_prefix('r')
                    .and_then(number::<u64>)
                    .filter(|&id| id > 0)
                    .ok_or(invalid)?,
            ),
        ),
        None => (page, None),
    };
    let (_, ids) = page
        .rsplit_once("-tab-s")
        .filter(|(slug, _)| {
            !slug.is_empty()
                && slug
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        })
        .ok_or(invalid)?;
    let (song, track_index) = match ids.split_once('t') {
        Some((song, track)) => (song, Some(number::<u32>(track).ok_or(invalid)?)),
        None if revision_id.is_none() => (ids, None),
        None => return Err(invalid),
    };
    let song_id = number::<u64>(song).filter(|&id| id > 0).ok_or(invalid)?;
    Ok(SongsterrLink {
        song_id,
        track_index,
        revision_id,
    })
}

fn number<T: std::str::FromStr>(value: &str) -> Option<T> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}
