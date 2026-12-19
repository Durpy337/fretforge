//! Read-only catalog search. Results are metadata and never become score candidates.
mod coordinator;
pub mod guitar_pro_tabs;
mod songsterr;

pub use coordinator::{Batch, Coordinator, Event, Generation, ProviderResult, ScoreRequest};

use std::{fmt, sync::atomic::AtomicBool};

use serde::{Deserialize, Serialize};
use url::Url;

use crate::{
    arrangement,
    music::{InstrumentPreset, Pitch},
};

use super::{
    Format, online,
    providers::{ImportAvailability, TrackMetadata},
    sources::{Capability, SourceId},
    workflow::Candidate,
};

const MAX_PAGE_SIZE: u16 = 250;
const MAX_STRINGS: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum Instrument {
    Guitar,
    Bass,
    Drums,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum Difficulty {
    Easy,
    Intermediate,
    Hard,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Order {
    #[default]
    Popularity,
    LatestRevision,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    pub pattern: String,
    pub instrument: Option<Instrument>,
    /// Native physical order, low string first, including reentrant tunings.
    pub tuning: Option<Vec<Pitch>>,
    pub string_count: Option<usize>,
    pub difficulty: Option<Difficulty>,
    pub order: Order,
    pub page_size: u16,
}

impl Default for Query {
    fn default() -> Self {
        Self {
            pattern: String::new(),
            instrument: None,
            tuning: None,
            string_count: None,
            difficulty: None,
            order: Order::Popularity,
            page_size: 10,
        }
    }
}

impl Query {
    pub fn validate(&self) -> Result<(), Error> {
        if self.pattern.chars().count() > 250 || self.pattern.chars().any(char::is_control) {
            return Err(Error::Query(
                "Use at most 250 characters without control characters.",
            ));
        }
        if !(1..=MAX_PAGE_SIZE).contains(&self.page_size) {
            return Err(Error::Query("Choose a page size from 1 to 250."));
        }
        if self
            .string_count
            .is_some_and(|count| !(1..=MAX_STRINGS).contains(&count))
            || self.tuning.as_ref().is_some_and(|tuning| {
                !(1..=MAX_STRINGS).contains(&tuning.len())
                    || self.string_count.is_some_and(|count| count != tuning.len())
            })
        {
            return Err(Error::Query(
                "The tuning and string count must agree and have 1 to 128 strings.",
            ));
        }
        Ok(())
    }

    fn filters_tracks(&self) -> bool {
        self.instrument.is_some()
            || self.tuning.is_some()
            || self.string_count.is_some()
            || self.difficulty.is_some()
    }

    fn matches_track(&self, track: &Track) -> bool {
        self.instrument
            .is_none_or(|want| Some(want) == track.instrument)
            && self
                .tuning
                .as_ref()
                .is_none_or(|want| Some(want) == track.metadata.tuning.as_ref())
            && self
                .string_count
                .is_none_or(|want| Some(want) == track.metadata.string_count)
            && self
                .difficulty
                .is_none_or(|want| Some(want) == track.difficulty)
    }
}

/// Provider metadata for one arrangement. Source identity is scoped to the provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultItem {
    pub provider: SourceId,
    pub source_id: String,
    pub revision: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub arrangement_author: Option<String>,
    pub tracks: Option<Vec<Track>>,
    /// Arrangement-level labels, without a claim about individual tracks.
    pub instrument_families: Vec<String>,
    /// Indices within tracks that satisfy the request together.
    pub matching_tracks: Vec<usize>,
    pub default_track: Option<usize>,
    pub popular_track: Option<usize>,
    pub views: Option<u64>,
    pub favorites: Option<u64>,
    pub downloads: Option<u64>,
    pub duration_ms: Option<u64>,
    pub recording: Option<Recording>,
    pub source_url: Option<Url>,
    pub format: Option<Format>,
    pub import: ImportAvailability,
}

impl ResultItem {
    pub fn provider_name(&self) -> &'static str {
        self.provider.capability().name
    }

    pub fn supported_retrieval(&self) -> Option<Capability> {
        match self.import {
            ImportAvailability::CheckDownload
                if self.provider.supports(Capability::DirectFileRetrieval) =>
            {
                Some(Capability::DirectFileRetrieval)
            }
            ImportAvailability::LiveScore => [
                Capability::StructuredScoreRetrieval,
                Capability::DirectFileRetrieval,
            ]
            .into_iter()
            .find(|&capability| self.provider.supports(capability)),
            _ => None,
        }
    }

    /// Only validated public HTTPS links can be offered for explicit navigation.
    pub fn external_url<'a>(&self, link: Option<&'a Url>) -> Option<&'a Url> {
        let link = link?;
        (self.provider.supports(Capability::ExternalNavigation)
            && online::checked_url(link.as_str()).is_ok()
            && match self.provider {
                SourceId::Songsterr => link.host_str() == Some("www.songsterr.com"),
                SourceId::GuitarProTabs => matches!(
                    guitar_pro_tabs::recognize(link.as_str()),
                    Ok(guitar_pro_tabs::Link::Arrangement(_))
                ),
                _ => true,
            })
        .then_some(link)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recording {
    pub available: bool,
    pub source_url: Option<Url>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub metadata: TrackMetadata,
    pub instrument: Option<Instrument>,
    /// Position within the provider revision, distinct from any authored part ID.
    pub source_index: usize,
    pub tuning_name: Option<&'static str>,
    pub difficulty: Option<Difficulty>,
    /// Provider-specific rating. Songsterr uses 1 to 8.
    pub rating: Option<u8>,
    pub capo: Option<u16>,
    pub views: Option<u64>,
    pub source_url: Option<Url>,
}

/// Adapters can use offset or token based pagination. The coordinator treats each as opaque.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cursor {
    Offset(u16),
    Token(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub items: Vec<ResultItem>,
    pub next: Option<Cursor>,
}

#[derive(Debug)]
pub enum Error {
    Query(&'static str),
    Unavailable,
    Cancelled,
    RateLimited { retry_after_seconds: Option<u64> },
    Network(online::Error),
    InvalidResponse(&'static str),
    Worker,
}

impl From<online::Error> for Error {
    fn from(error: online::Error) -> Self {
        match error {
            online::Error::Cancelled => Self::Cancelled,
            error => Self::Network(error),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Query(message) | Self::InvalidResponse(message) => f.write_str(message),
            Self::Unavailable => f.write_str("This provider does not support catalog search."),
            Self::Cancelled => f.write_str("Catalog search cancelled."),
            Self::RateLimited {
                retry_after_seconds: Some(seconds),
            } => {
                write!(
                    f,
                    "The catalog is rate limited. Retry manually after {seconds} seconds."
                )
            }
            Self::RateLimited {
                retry_after_seconds: None,
            } => f.write_str("The catalog is rate limited. Wait before retrying manually."),
            Self::Network(error) => write!(f, "Catalog request failed. {error}"),
            Self::Worker => f.write_str("The catalog background worker was unavailable."),
        }
    }
}

impl std::error::Error for Error {}

/// Adapters normalize one page. Requests must be bounded and check cancellation.
pub trait Provider: Send + Sync {
    fn id(&self) -> SourceId;

    fn search(
        &self,
        query: &Query,
        cursor: Option<&Cursor>,
        cancelled: &AtomicBool,
    ) -> Result<Page, Error>;

    /// Search adapters expose score retrieval only when they implement an authorized route.
    fn retrieval(&self) -> Option<Capability> {
        None
    }

    fn retrieve(
        &self,
        _result: &ResultItem,
        _cancelled: &AtomicBool,
        _progress: &mut dyn FnMut(online::Progress),
    ) -> Result<Candidate, Error> {
        Err(Error::Unavailable)
    }
}

fn familiar_tuning(instrument: Option<Instrument>, tuning: &[Pitch]) -> Option<&'static str> {
    let profile = match (instrument?, tuning.len()) {
        (Instrument::Guitar, 6) => InstrumentPreset::Guitar6,
        (Instrument::Guitar, 7) => InstrumentPreset::Guitar7,
        (Instrument::Guitar, 8) => InstrumentPreset::Guitar8,
        (Instrument::Bass, 4) => InstrumentPreset::Bass4,
        (Instrument::Bass, 5) => InstrumentPreset::Bass5,
        _ => return None,
    };
    arrangement::presets(profile)
        .iter()
        .find(|preset| preset.tuning(profile).open_strings() == tuning)
        .map(|preset| preset.name)
}
