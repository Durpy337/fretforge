//! Songsterr's public /api/search contract. No score endpoints are used here.
use std::{
    collections::HashSet,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use serde::Deserialize;
use url::Url;

use super::*;
use crate::import::providers::TrackMetadata;

const OFFSET_END: u16 = 9999;
const MAX_TRACKS_PER_SONG: usize = 256;
const MAX_TRACKS_PER_PAGE: usize = 1024;

#[derive(Default)]
struct Pacing {
    last: Option<Instant>,
    retry: Option<(Instant, Duration)>,
}

static PACING: Mutex<Pacing> = Mutex::new(Pacing {
    last: None,
    retry: None,
});

pub(super) struct Songsterr;

impl Provider for Songsterr {
    fn id(&self) -> SourceId {
        SourceId::Songsterr
    }

    fn search(
        &self,
        query: &Query,
        cursor: Option<&Cursor>,
        cancelled: &AtomicBool,
    ) -> Result<Page, Error> {
        let (url, offset, size) = request_url(query, cursor)?;
        if cancelled.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        PACING
            .lock()
            .map_err(|_| Error::Worker)?
            .begin(Instant::now())?;
        let response = online::songsterr_catalog(&url, cancelled);
        if let Err(Error::RateLimited {
            retry_after_seconds,
        }) = &response
        {
            let wait = Duration::from_secs(retry_after_seconds.unwrap_or(10).max(1));
            PACING.lock().map_err(|_| Error::Worker)?.retry = Some((Instant::now(), wait));
        }
        parse_page(&response?, query, offset, size)
    }
}

impl Pacing {
    fn begin(&mut self, now: Instant) -> Result<(), Error> {
        let retry = self
            .retry
            .and_then(|(start, wait)| wait.checked_sub(now.duration_since(start)));
        let pacing = self
            .last
            .and_then(|start| Duration::from_secs(1).checked_sub(now.duration_since(start)));
        let wait = retry.max(pacing).unwrap_or_default();
        if !wait.is_zero() {
            let seconds = wait
                .as_secs()
                .saturating_add(u64::from(wait.subsec_nanos() != 0));
            return Err(Error::RateLimited {
                retry_after_seconds: Some(seconds),
            });
        }
        self.last = Some(now);
        self.retry = None;
        Ok(())
    }
}

fn request_url(query: &Query, cursor: Option<&Cursor>) -> Result<(Url, u16, u16), Error> {
    query.validate()?;
    let offset = match cursor {
        None => 0,
        Some(Cursor::Offset(offset)) if *offset < OFFSET_END => *offset,
        _ => return Err(Error::Query("Songsterr pagination ends at position 9999.")),
    };
    let size = query.page_size.min(OFFSET_END - offset);
    let mut url = Url::parse(online::SONGSTERR_SEARCH).expect("fixed search URL");
    {
        let mut params = url.query_pairs_mut();
        params
            .append_pair("size", &size.to_string())
            .append_pair("from", &offset.to_string())
            .append_pair("stats", "true");
        let pattern = query.pattern.trim();
        if !pattern.is_empty() {
            params.append_pair("pattern", pattern);
        }
        match query.instrument {
            Some(Instrument::Guitar) => {
                params.append_pair("inst", "guitar");
            }
            Some(Instrument::Bass) => {
                params.append_pair("inst", "bass");
            }
            Some(Instrument::Drums) => {
                params.append_pair("inst", "drums");
            }
            // The public API has no generic filter for all other instruments.
            Some(Instrument::Other) | None => {}
        }
        if let Some(tuning) = &query.tuning
            && query.instrument.is_none_or(|instrument| {
                matches!(instrument, Instrument::Guitar | Instrument::Bass)
            })
        {
            let encoded = tuning
                .iter()
                .rev()
                .map(|pitch| pitch.0.to_string())
                .collect::<Vec<_>>()
                .join(",");
            params.append_pair("tuning", &encoded);
        }
        if let Some(difficulty) = query.difficulty {
            params.append_pair(
                "difficulty",
                match difficulty {
                    Difficulty::Easy => "0",
                    Difficulty::Intermediate => "1",
                    Difficulty::Hard => "2",
                },
            );
        }
        if query.order == Order::LatestRevision {
            params.append_pair("latest", "true");
        }
    }
    Ok((url, offset, size))
}

#[derive(Deserialize)]
struct Response {
    records: Vec<SourceSong>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourceSong {
    song_id: i64,
    artist: String,
    title: String,
    has_chords: bool,
    has_player: bool,
    tracks: Vec<SourceTrack>,
    revision_id: Option<i64>,
    default_track: Option<i64>,
    popular_track: Option<i64>,
    total_views: Option<u64>,
    favorites_count: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourceTrack {
    instrument_id: i64,
    instrument: String,
    name: Option<String>,
    tuning: Option<Vec<i64>>,
    difficulty: Option<i64>,
    views: Option<u64>,
}

fn parse_page(bytes: &[u8], query: &Query, offset: u16, size: u16) -> Result<Page, Error> {
    if bytes.len() > online::CATALOG_LIMIT {
        return Err(online::Error::TooLarge.into());
    }
    let response: Response = serde_json::from_slice(bytes)
        .map_err(|_| Error::InvalidResponse("Songsterr returned invalid catalog JSON."))?;
    let raw_count = response.records.len();
    if raw_count > usize::from(size)
        || response
            .records
            .iter()
            .any(|record| record.tracks.len() > MAX_TRACKS_PER_SONG)
        || response
            .records
            .iter()
            .map(|record| record.tracks.len())
            .sum::<usize>()
            > MAX_TRACKS_PER_PAGE
    {
        return Err(Error::InvalidResponse(
            "Songsterr exceeded the catalog record or track limit.",
        ));
    }

    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for song in response.records {
        let revision = song.revision_id.filter(|&id| id > 0);
        if song.song_id <= 0 || seen.contains(&(song.song_id, revision)) {
            continue;
        }
        let path = format!(
            "https://www.songsterr.com/a/wsa/{}",
            slug(&song.artist, &song.title)
        );
        let tab_url = format!("{path}-tab-s{}", song.song_id);
        let source_url = if song.has_player {
            Url::parse(&tab_url).ok()
        } else if song.has_chords {
            Url::parse(&format!("{path}-chords-s{}", song.song_id)).ok()
        } else {
            None
        };
        let tracks = song
            .tracks
            .into_iter()
            .enumerate()
            .map(|(index, track)| {
                let source_url = song
                    .has_player
                    .then(|| format!("{tab_url}t{index}"))
                    .and_then(|mut link| {
                        if let Some(revision) = revision {
                            link.push_str(&format!("/r{revision}"));
                        }
                        Url::parse(&link).ok()
                    });
                track.normalize(index, source_url)
            })
            .collect::<Vec<_>>();
        let matching_tracks = if song.has_player {
            tracks
                .iter()
                .enumerate()
                .filter(|(_, track)| {
                    // The tuning-only request uses the provider's guitar and bass scope.
                    let tuning_scope = query.tuning.is_none()
                        || query.instrument.is_some()
                        || matches!(
                            track.instrument,
                            Some(Instrument::Guitar | Instrument::Bass)
                        );
                    tuning_scope && query.matches_track(track)
                })
                .map(|(index, _)| index)
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        if query.filters_tracks() && matching_tracks.is_empty() {
            continue;
        }
        let valid_index = |index: Option<i64>| {
            index
                .and_then(|index| usize::try_from(index).ok())
                .filter(|&index| song.has_player && index < tracks.len())
        };
        let popular_track = valid_index(song.popular_track);
        let default_track =
            valid_index(song.default_track).filter(|index| matching_tracks.contains(index));
        seen.insert((song.song_id, revision));
        items.push(ResultItem {
            provider: SourceId::Songsterr,
            source_id: song.song_id.to_string(),
            revision: revision.map(|id| id.to_string()),
            title: safe_label(song.title),
            artist: safe_label(song.artist),
            arrangement_author: None,
            tracks: Some(tracks),
            instrument_families: Vec::new(),
            matching_tracks,
            default_track,
            popular_track,
            views: song.total_views,
            favorites: song.favorites_count,
            downloads: None,
            duration_ms: None,
            recording: None,
            source_url,
            format: None,
            import: ImportAvailability::Unavailable,
        });
    }

    // Locally filtered or duplicate records still consumed source positions.
    let next = offset + size;
    let next =
        (raw_count == usize::from(size) && next < OFFSET_END).then_some(Cursor::Offset(next));
    Ok(Page { items, next })
}

impl SourceTrack {
    fn normalize(self, source_index: usize, source_url: Option<Url>) -> Track {
        let instrument = match self.instrument_id {
            24..=31 => Some(Instrument::Guitar),
            32..=39 => Some(Instrument::Bass),
            1024 => Some(Instrument::Drums),
            0..=127 => Some(Instrument::Other),
            _ => None,
        };
        let tuning = self
            .tuning
            .filter(|tuning| (1..=MAX_STRINGS).contains(&tuning.len()))
            .and_then(|tuning| {
                tuning
                    .into_iter()
                    .rev()
                    .map(|pitch| i16::try_from(pitch).ok().map(Pitch))
                    .collect::<Option<Vec<_>>>()
            });
        let tuning_name = tuning
            .as_ref()
            .and_then(|tuning| familiar_tuning(instrument, tuning));
        let rating = self
            .difficulty
            .and_then(|rating| u8::try_from(rating).ok())
            .filter(|rating| (1..=8).contains(rating));
        let difficulty = rating.map(|rating| match rating {
            1..=2 => Difficulty::Easy,
            3..=5 => Difficulty::Intermediate,
            _ => Difficulty::Hard,
        });
        Track {
            metadata: TrackMetadata {
                part_id: None,
                name: self.name.and_then(safe_label),
                instrument: safe_label(self.instrument),
                midi_program: u8::try_from(self.instrument_id)
                    .ok()
                    .filter(|&program| program < 128),
                percussion: instrument.map(|instrument| instrument == Instrument::Drums),
                string_count: tuning.as_ref().map(Vec::len),
                tuning,
            },
            instrument,
            source_index,
            tuning_name,
            difficulty,
            rating,
            capo: None,
            views: self.views,
            source_url,
        }
    }
}

fn safe_label(text: String) -> Option<String> {
    let bounded = text
        .chars()
        .filter(|&ch| !ch.is_control())
        .take(256)
        .collect::<String>();
    let bounded = bounded.trim();
    (!bounded.is_empty()).then(|| bounded.to_owned())
}

/// The numeric ID is authoritative. The site canonicalizes a mismatching slug.
fn slug(artist: &str, title: &str) -> String {
    let mut slug = String::new();
    let mut separator = false;
    for character in artist.chars().chain(['-']).chain(title.chars()) {
        if character.is_whitespace() || matches!(character, '-' | '/') {
            separator = !slug.is_empty();
        } else if character.is_ascii_alphanumeric() || character == '_' {
            if separator {
                slug.push('-');
                separator = false;
            }
            slug.push(character.to_ascii_lowercase());
            if slug.len() >= 96 {
                break;
            }
        }
    }
    let slug = slug.strip_prefix("the-").unwrap_or(&slug);
    if slug.is_empty() {
        "song".into()
    } else {
        slug.to_owned()
    }
}

#[cfg(test)]
mod tests;
