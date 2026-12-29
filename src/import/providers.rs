//! Provider identity and normalized metadata, independent of transport and desktop state.
use crate::music::Pitch;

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
