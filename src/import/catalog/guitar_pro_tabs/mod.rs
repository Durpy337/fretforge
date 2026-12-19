//! Catalog browsing and selected public Guitar Pro downloads. No score is fetched by search.
mod html;
mod links;

use std::sync::atomic::{AtomicBool, Ordering};

use url::Url;

use super::{Cursor, Error, Instrument, Page, Provider, Query, ResultItem};
use crate::{
    import::{
        online,
        providers::ImportAvailability,
        sources::{Capability, SourceId},
        workflow::Candidate,
    },
    music::Pitch,
};

pub use links::{Arrangement, Link, recognize};

const NO_DOWNLOAD: &str = "The arrangement page has no supported public download. Open the source page or import a local file.";
const PAGE_LIMIT: u16 = 200;
pub(in crate::import) const SITE_HOST: &str = links::HOST;

pub struct GuitarProTabs;

impl Provider for GuitarProTabs {
    fn id(&self) -> SourceId {
        SourceId::GuitarProTabs
    }

    fn search(
        &self,
        query: &Query,
        cursor: Option<&Cursor>,
        cancelled: &AtomicBool,
    ) -> Result<Page, Error> {
        let (address, collection, page) = search_url(query, cursor)?;
        let bytes = online::guitar_pro_tabs_page(&address, cancelled)?;
        let parsed = html::search(&bytes, &address, query, collection, page)?;
        if cancelled.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        Ok(parsed)
    }

    fn retrieval(&self) -> Option<Capability> {
        Some(Capability::DirectFileRetrieval)
    }

    fn retrieve(
        &self,
        result: &ResultItem,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(online::Progress),
    ) -> Result<Candidate, Error> {
        let Link::Arrangement(arrangement) = recognize(
            result
                .source_url
                .as_ref()
                .ok_or(Error::Unavailable)?
                .as_str(),
        )?
        else {
            return Err(Error::Unavailable);
        };
        if result.provider != self.id()
            || result.import != ImportAvailability::CheckDownload
            || result.source_id != arrangement.id.to_string()
        {
            return Err(Error::Unavailable);
        }
        retrieve(arrangement, cancelled, progress)
    }
}

#[derive(Clone)]
pub struct Choice {
    pub arrangement: Arrangement,
    pub label: String,
}

pub fn versions(link: Link, cancelled: &AtomicBool) -> Result<Vec<Choice>, Error> {
    let Link::Song(url) = link else {
        return Err(Error::Unavailable);
    };
    // This public enum can also be constructed programmatically.
    let Link::Song(url) = recognize(url.as_str())? else {
        return Err(Error::Unavailable);
    };
    let bytes = online::guitar_pro_tabs_page(&url, cancelled)?;
    html::versions(&bytes, &url)
}

pub fn retrieve(
    arrangement: Arrangement,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(online::Progress),
) -> Result<Candidate, Error> {
    progress(online::Progress::Connecting);
    let bytes = online::guitar_pro_tabs_page(&arrangement.url, cancelled)?;
    let download =
        html::download(&bytes, &arrangement)?.ok_or(Error::InvalidResponse(NO_DOWNLOAD))?;
    online::guitar_pro_tabs_score(&download, arrangement.url.to_string(), cancelled, progress)
}

#[derive(Clone, Copy)]
struct Collection {
    slug: &'static str,
    instrument: Instrument,
    pitches: &'static [i16],
}

const COLLECTIONS: &[Collection] = &[
    Collection {
        slug: "standard-tuning",
        instrument: Instrument::Guitar,
        pitches: &[40, 45, 50, 55, 59, 64],
    },
    Collection {
        slug: "drop-d",
        instrument: Instrument::Guitar,
        pitches: &[38, 45, 50, 55, 59, 64],
    },
    Collection {
        slug: "e-flat-standard",
        instrument: Instrument::Guitar,
        pitches: &[39, 44, 49, 54, 58, 63],
    },
    Collection {
        slug: "drop-c",
        instrument: Instrument::Guitar,
        pitches: &[36, 43, 48, 53, 57, 62],
    },
    Collection {
        slug: "d-standard",
        instrument: Instrument::Guitar,
        pitches: &[38, 43, 48, 53, 57, 62],
    },
    Collection {
        slug: "drop-c-sharp",
        instrument: Instrument::Guitar,
        pitches: &[37, 44, 49, 54, 58, 63],
    },
    Collection {
        slug: "drop-b",
        instrument: Instrument::Guitar,
        pitches: &[35, 42, 47, 52, 56, 61],
    },
    Collection {
        slug: "seven-string-b-standard",
        instrument: Instrument::Guitar,
        pitches: &[35, 40, 45, 50, 55, 59, 64],
    },
    Collection {
        slug: "four-string-bass",
        instrument: Instrument::Bass,
        pitches: &[28, 33, 38, 43],
    },
    Collection {
        slug: "five-string-bass",
        instrument: Instrument::Bass,
        pitches: &[23, 28, 33, 38, 43],
    },
];

fn search_url(
    query: &Query,
    cursor: Option<&Cursor>,
) -> Result<(Url, Option<Collection>, u16), Error> {
    query.validate()?;
    let pattern = query.pattern.trim();
    if pattern.chars().count() > 120 {
        return Err(Error::Query(
            "GuitarProTabs.org supports search text up to 120 characters.",
        ));
    }
    if query.difficulty.is_some() {
        return Err(Error::Query(
            "GuitarProTabs.org does not publish difficulty in search results.",
        ));
    }
    let collection = match query.tuning.as_deref() {
        Some(pitches) => Some(COLLECTIONS.iter().find(|collection| {
            pitches.iter().map(|pitch| pitch.0).eq(collection.pitches.iter().copied())
                && query.instrument.is_none_or(|want| want == collection.instrument)
        }).copied().ok_or(Error::Query("GuitarProTabs.org has no public collection for this instrument and exact tuning."))?),
        None if query.string_count.is_some() => return Err(Error::Query("Choose an exact tuning to filter GuitarProTabs.org by string count.")),
        None => None,
    };
    if !pattern.is_empty() && pattern.chars().count() < 2
        || pattern.is_empty() && collection.is_none()
    {
        return Err(Error::Query(
            "Enter at least two search characters or choose a published tuning.",
        ));
    }
    let page = match cursor {
        None => 1,
        Some(Cursor::Offset(page)) if (2..=PAGE_LIMIT).contains(page) => *page,
        _ => return Err(Error::Query("Invalid GuitarProTabs.org page.")),
    };
    let mut address = Url::parse(links::ORIGIN).expect("constant HTTPS origin");
    if let Some(collection) = collection {
        address.set_path(&format!("/collections/{}", collection.slug));
    } else {
        address.set_path("/search");
    }
    if !pattern.is_empty() {
        address.query_pairs_mut().append_pair("q", pattern);
    }
    if page > 1 {
        address
            .query_pairs_mut()
            .append_pair(page_parameter(collection), &page.to_string());
    }
    Ok((address, collection, page))
}

fn page_parameter(collection: Option<Collection>) -> &'static str {
    if collection.is_some() {
        "page"
    } else {
        "tabs_page"
    }
}

fn instrument_label(instrument: Instrument) -> &'static str {
    match instrument {
        Instrument::Guitar => "Guitar",
        Instrument::Bass => "Bass",
        Instrument::Drums => "Drums",
        Instrument::Other => "Other",
    }
}

fn instrument_family(text: &str) -> Option<Instrument> {
    let lower = text.to_ascii_lowercase();
    if lower == "guitar" || lower.ends_with(" guitar track") || lower.ends_with(" guitar tracks") {
        Some(Instrument::Guitar)
    } else if lower == "bass" || lower.ends_with(" bass track") || lower.ends_with(" bass tracks") {
        Some(Instrument::Bass)
    } else if matches!(lower.as_str(), "drums" | "percussion") {
        Some(Instrument::Drums)
    } else if matches!(
        lower.as_str(),
        "piano"
            | "reed"
            | "synth pad"
            | "synth effects"
            | "strings"
            | "organ"
            | "brass"
            | "ensemble"
            | "chromatic percussion"
            | "pipe"
    ) {
        Some(Instrument::Other)
    } else {
        None
    }
}

fn pitch_list(text: &str) -> Option<Vec<Pitch>> {
    let pitches: Vec<_> = text
        .split_whitespace()
        .take(129)
        .map(Pitch::parse)
        .collect::<Option<_>>()?;
    (!pitches.is_empty()
        && pitches.len() <= 128
        && pitches.iter().all(|pitch| (0..=127).contains(&pitch.0)))
    .then_some(pitches)
}

#[cfg(test)]
mod tests;
