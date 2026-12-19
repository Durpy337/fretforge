//! Only the public GuitarProTabs.org catalog, song, arrangement and download routes.
use url::Url;

use crate::import::online;

pub(super) const HOST: &str = "guitarprotabs.org";
pub(super) const ORIGIN: &str = "https://guitarprotabs.org";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrangement {
    pub(super) url: Url,
    pub(super) id: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Song(Url),
    Arrangement(Arrangement),
}

fn slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 180
        && value
            .bytes()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == b'-')
}

pub fn recognize(input: &str) -> Result<Link, online::Error> {
    let mut url = online::checked_url(input)?;
    if url.host_str() != Some(HOST) || url.query().is_some() {
        return Err(online::Error::Destination);
    }
    url.set_fragment(None);
    let Some(parts) = url.path_segments() else {
        return Err(online::Error::Url);
    };
    let parts: Vec<_> = parts.collect();
    match parts.as_slice() {
        ["songs", artist, song] if slug(artist) && slug(song) => Ok(Link::Song(url)),
        ["tabs", artist, file] if slug(artist) && slug(file) => {
            let id = file
                .rsplit_once('-')
                .filter(|(name, _)| slug(name))
                .and_then(|(_, id)| id.parse().ok())
                .filter(|id| *id > 0)
                .ok_or(online::Error::Url)?;
            Ok(Link::Arrangement(Arrangement { url, id }))
        }
        _ => Err(online::Error::Url),
    }
}

pub(super) fn arrangement(base: &Url, href: &str) -> Option<Arrangement> {
    match recognize(base.join(href).ok()?.as_str()).ok()? {
        Link::Arrangement(link) => Some(link),
        Link::Song(_) => None,
    }
}

pub(super) fn download(arrangement: &Arrangement, href: &str) -> Option<Url> {
    let url = arrangement.url.join(href).ok()?;
    let expected = format!("{}/download", arrangement.url.path());
    (url.path() == expected
        && url.query().is_none()
        && url.fragment().is_none()
        && url.origin() == arrangement.url.origin()
        && online::checked_url(url.as_str()).is_ok())
    .then_some(url)
}
