//! Read only public HTML cards, matching parts, navigation and the Download action.
use std::collections::HashSet;

use scraper::{ElementRef, Html, Selector};
use url::Url;

use super::{
    Choice, Collection, PAGE_LIMIT, instrument_family, instrument_label, links, page_parameter,
    pitch_list,
};
use crate::import::{
    Format,
    catalog::{Cursor, Error, Page, Query, ResultItem, Track, familiar_tuning},
    providers::{ImportAvailability, TrackMetadata},
    sources::SourceId,
};

const UNEXPECTED_PAGE: Error = Error::InvalidResponse(
    "GuitarProTabs.org did not return the expected public page. Open the source page or try again later.",
);
const CARD_LIMIT: usize = 96;

fn selector(value: &str) -> Selector {
    Selector::parse(value).expect("static HTML selector")
}

fn parse(bytes: &[u8]) -> Result<Html, Error> {
    let html = std::str::from_utf8(bytes).map_err(|_| UNEXPECTED_PAGE)?;
    Ok(Html::parse_document(html))
}

fn main(document: &Html) -> Result<ElementRef<'_>, Error> {
    document
        .select(&selector("#main-content"))
        .next()
        .ok_or(UNEXPECTED_PAGE)
}

pub(super) fn search(
    bytes: &[u8],
    address: &Url,
    query: &Query,
    collection: Option<Collection>,
    page: u16,
) -> Result<Page, Error> {
    let document = parse(bytes)?;
    let main = main(&document)?;
    let scope = if collection.is_some() {
        main.select(&selector("form#tuning-search-form"))
            .next()
            .ok_or(UNEXPECTED_PAGE)?;
        main
    } else {
        main.select(&selector("section[aria-labelledby=matching-tabs]"))
            .next()
            .ok_or(UNEXPECTED_PAGE)?
    };
    let mut items = read_cards(scope, address, collection);
    items.retain_mut(|item| {
        if let Some(tracks) = &item.tracks {
            item.matching_tracks = tracks
                .iter()
                .enumerate()
                .filter_map(|(index, track)| query.matches_track(track).then_some(index))
                .collect();
            if !item.matching_tracks.is_empty() {
                return true;
            }
        }
        if !query.filters_tracks() {
            return true;
        }
        // Instrument families on normal search cards are arrangement-wide evidence.
        collection.is_none()
            && query.instrument.is_some_and(|instrument| {
                item.instrument_families
                    .iter()
                    .any(|label| instrument_family(label) == Some(instrument))
            })
    });
    let next = (page < PAGE_LIMIT
        && scope
            .select(&selector("a[rel=next][href]"))
            .any(|a| next_page(address, a, collection, page)))
    .then_some(Cursor::Offset(page + 1));
    Ok(Page { items, next })
}

fn next_page(
    address: &Url,
    anchor: ElementRef<'_>,
    collection: Option<Collection>,
    page: u16,
) -> bool {
    let Some(next) = anchor
        .value()
        .attr("href")
        .and_then(|href| address.join(href).ok())
    else {
        return false;
    };
    let expected = |key| {
        address
            .query_pairs()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.into_owned())
    };
    let page_key = page_parameter(collection);
    let pairs: Vec<_> = next.query_pairs().collect();
    let pattern = expected("q");
    next.origin() == address.origin()
        && next.path() == address.path()
        && pairs.len() == 1 + usize::from(pattern.is_some())
        && pairs
            .iter()
            .any(|(key, value)| key == page_key && value.parse::<u16>().ok() == page.checked_add(1))
        && pattern.is_none_or(|pattern| {
            pairs
                .iter()
                .any(|(key, value)| key == "q" && value == &pattern)
        })
}

pub(super) fn versions(bytes: &[u8], address: &Url) -> Result<Vec<Choice>, Error> {
    let document = parse(bytes)?;
    let heading = main(&document)?
        .select(&selector("#available-versions"))
        .next()
        .ok_or(UNEXPECTED_PAGE)?;
    let choices = heading
        .ancestors()
        .filter_map(ElementRef::wrap)
        .take(5)
        .map(|scope| read_cards(scope, address, None))
        .find(|choices| !choices.is_empty())
        .ok_or(Error::InvalidResponse(
            "No supported public arrangements appear on this song page.",
        ))?;
    Ok(choices
        .into_iter()
        .filter_map(|item| {
            let arrangement = links::arrangement(address, item.source_url?.as_str())?;
            let mut label = item
                .title
                .unwrap_or_else(|| format!("Arrangement {}", arrangement.id));
            if let Some(format) = item.format {
                label.push_str(" · ");
                label.push_str(match format {
                    Format::Gp3 => "GP3",
                    Format::Gp4 => "GP4",
                    Format::Gp5 => "GP5",
                    Format::Gpx => "GPX",
                    Format::Gp => "GP",
                    _ => "",
                });
            }
            label.push_str(&format!(" · File {}", arrangement.id));
            Some(Choice { arrangement, label })
        })
        .collect())
}

pub(super) fn download(
    bytes: &[u8],
    arrangement: &links::Arrangement,
) -> Result<Option<Url>, Error> {
    let document = parse(bytes)?;
    let main = main(&document)?;
    Ok(main
        .select(&selector("[data-testid=tab-actions] a[href]"))
        .filter(|link| label(*link).is_some_and(|text| text.starts_with("Download")))
        .find_map(|link| links::download(arrangement, link.value().attr("href")?)))
}

fn read_cards(
    scope: ElementRef<'_>,
    address: &Url,
    collection: Option<Collection>,
) -> Vec<ResultItem> {
    let mut ids = HashSet::new();
    scope
        .select(&selector("ul > li > a[href]"))
        .filter_map(|anchor| {
            let arrangement = links::arrangement(address, anchor.value().attr("href")?)?;
            let mut spans = direct_spans(anchor);
            spans.next()?; // icon
            let details = spans.next()?;
            let file = spans.next()?;
            let mut fields = direct_spans(details);
            let title = label(fields.next()?);
            let artist = fields.next().and_then(label);
            let remaining: Vec<_> = fields.filter_map(label).take(258).collect();
            let instrument_families = remaining
                .first()
                .filter(|text| !text.starts_with("Matching part:") && !text.contains('·'))
                .map(|text| {
                    text.split(',')
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .take(32)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let tracks =
                collection.map(|collection| tracks(&remaining, collection, &arrangement.url));
            let format = file
                .select(&selector("[data-flux-badge]"))
                .filter_map(label)
                .find_map(|badge| {
                    Some(match badge.as_str() {
                        ".gp3" => Format::Gp3,
                        ".gp4" => Format::Gp4,
                        ".gp5" => Format::Gp5,
                        ".gpx" => Format::Gpx,
                        ".gp" => Format::Gp,
                        _ => return None,
                    })
                });
            let downloads = direct_spans(file)
                .find_map(label)
                .and_then(|value| value.replace(',', "").parse::<u64>().ok());
            if !ids.insert(arrangement.id) {
                return None;
            }
            Some(ResultItem {
                provider: SourceId::GuitarProTabs,
                source_id: arrangement.id.to_string(),
                // The displayed v3/v4/etc. badge identifies the file format, not a revision.
                revision: None,
                title,
                artist,
                arrangement_author: None,
                tracks: tracks.filter(|tracks| !tracks.is_empty()),
                instrument_families,
                matching_tracks: Vec::new(),
                default_track: None,
                popular_track: None,
                views: None,
                favorites: None,
                downloads,
                duration_ms: None,
                recording: None,
                source_url: Some(arrangement.url),
                format,
                import: ImportAvailability::CheckDownload,
            })
        })
        .take(CARD_LIMIT)
        .collect()
}

fn tracks(fields: &[String], collection: Collection, url: &Url) -> Vec<Track> {
    let mut seen = HashSet::new();
    fields
        .windows(2)
        .filter_map(|pair| {
            let part = pair[0].strip_prefix("Matching part: ")?;
            let (index, name) = part.split_once(", ").unwrap_or((part, ""));
            let source_index = index
                .strip_prefix("track ")?
                .parse::<usize>()
                .ok()?
                .checked_sub(1)?;
            if source_index >= 256 {
                return None;
            }
            let (pitch_text, capo_text) = pair[1]
                .split_once(" · ")
                .map_or((pair[1].as_str(), None), |(pitch, capo)| {
                    (pitch, Some(capo))
                });
            let tuning = pitch_list(pitch_text)?;
            if !tuning
                .iter()
                .map(|pitch| pitch.0)
                .eq(collection.pitches.iter().copied())
                || !seen.insert(source_index)
            {
                return None;
            }
            let capo = match capo_text {
                Some("no capo") => Some(0),
                Some(text) => text
                    .strip_prefix("capo ")
                    .and_then(|value| value.parse::<u16>().ok())
                    .filter(|value| *value <= 36),
                None => None,
            };
            let instrument = Some(collection.instrument);
            Some(Track {
                metadata: TrackMetadata {
                    part_id: None,
                    name: (!name.is_empty()).then(|| name.to_owned()),
                    instrument: Some(instrument_label(collection.instrument).into()),
                    midi_program: None,
                    percussion: Some(false),
                    string_count: Some(tuning.len()),
                    tuning: Some(tuning.clone()),
                },
                instrument,
                source_index,
                tuning_name: familiar_tuning(instrument, &tuning),
                difficulty: None,
                rating: None,
                views: None,
                capo,
                source_url: Some(url.clone()),
            })
        })
        .collect()
}

fn direct_spans(element: ElementRef<'_>) -> impl Iterator<Item = ElementRef<'_>> {
    element
        .children()
        .filter_map(ElementRef::wrap)
        .filter(|child| child.value().name() == "span")
}

fn label(element: ElementRef<'_>) -> Option<String> {
    let mut text = String::new();
    for word in element.text().flat_map(str::split_whitespace) {
        if text.len() + word.len() > 384 || word.chars().any(char::is_control) {
            return None;
        }
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(word);
    }
    (!text.is_empty()).then_some(text)
}
