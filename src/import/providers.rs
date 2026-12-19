//! Provider identity and normalized metadata, independent of transport and desktop state.
use crate::music::Pitch;

use super::{Format, sources::SourceId};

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
    /// The selected source page must advertise a supported file before retrieving it.
    CheckDownload,
}

pub const SONGSTERR_LIVE_STATUS: &str = "FretForge has no verified Songsterr score download method. Choose a local JSON file or import an authorized Guitar Pro or MIDI export.";

pub const RECORDING_WITHOUT_SYNC: &str =
    "YouTube reference preserved. The source supplied no verified synchronization map.";

pub const RECORDING_UNKNOWN: &str = "No verified recording association in this source.";

pub use super::songsterr::link::{SongsterrLink, songsterr_link};
