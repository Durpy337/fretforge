//! Explicit HTTPS score retrieval. Musical parsing stays in the shared importer.
use std::{
    fmt,
    io::{self, Read},
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use ureq::{
    config::Config,
    http::{HeaderMap, Uri, header},
    tls::{RootCerts, TlsConfig, TlsProvider},
    unversioned::{
        resolver::{ResolvedSocketAddrs, Resolver},
        transport::{DefaultConnector, NextTimeout},
    },
};
use url::{Host, Url};

use super::{Format, ImportError, catalog, input_limit, sources::SourceId, workflow::Candidate};

const MAX_URL: usize = 8192;
const MAX_REDIRECTS: usize = 4;
const TOTAL_TIMEOUT: Duration = Duration::from_secs(30);
const DNS_TIMEOUT: Duration = Duration::from_secs(4);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const USER_AGENT: &str = concat!("FretForge/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceMatch {
    MusicFile,
    Provider(SourceId),
    Unknown,
}

/// A parsed, policy-checked address. Its full value is deliberately neither Debug nor Display.
pub struct DirectUrl(Url);

impl DirectUrl {
    pub fn parse(input: &str) -> Result<Self, Error> {
        let mut url = checked_url(input.trim())?;
        url.set_fragment(None);
        let address = Self(url);
        address.check_source()?;
        Ok(address)
    }

    pub fn source_match(&self) -> SourceMatch {
        classify(&self.0)
    }

    pub fn origin(&self) -> String {
        self.0.origin().ascii_serialization()
    }

    fn check_source(&self) -> Result<(), Error> {
        if let SourceMatch::Provider(source) = self.source_match() {
            return Err(Error::Provider(source));
        }
        Ok(())
    }

    fn redirect(&self, target: &str) -> Result<Self, Error> {
        if !clean_url_text(target) || target.is_empty() {
            return Err(Error::Redirect);
        }
        // Check raw absolute and network-path references before URL normalization
        // can erase empty credentials or reinterpret a backslash.
        let next = if let Some(authority) = target.strip_prefix("//") {
            Self::parse(&format!("https://{authority}"))?
        } else if Url::parse(target).is_ok() {
            Self::parse(target)?
        } else {
            let mut joined = self.0.join(target).map_err(|_| Error::Redirect)?;
            joined.set_fragment(None);
            let next = Self(checked_url(joined.as_str())?);
            next.check_source()?;
            next
        };
        if self.0.origin() != next.0.origin() {
            return Err(Error::CrossOrigin);
        }
        Ok(next)
    }
}

/// Identify a URL without making requests. Identification alone never enables a provider.
pub fn identify(input: &str) -> Result<SourceMatch, Error> {
    checked_url(input.trim()).map(|url| classify(&url))
}

fn classify(url: &Url) -> SourceMatch {
    if let Some(Host::Domain(domain)) = url.host() {
        for (name, source) in [
            ("songsterr.com", SourceId::Songsterr),
            ("ultimate-guitar.com", SourceId::UltimateGuitar),
            ("gtptabs.com", SourceId::Gtptabs),
            ("gtp-tabs.ru", SourceId::Gtptabs),
            ("guitarprotabs.org", SourceId::GuitarProTabs),
            ("guitarprotabs.com", SourceId::GuitarProTabs),
        ] {
            if domain == name
                || domain
                    .strip_suffix(name)
                    .is_some_and(|prefix| prefix.ends_with('.'))
            {
                return SourceMatch::Provider(source);
            }
        }
    }
    if url
        .path()
        .rsplit_once('.')
        .and_then(|(_, extension)| Format::from_extension(extension))
        .is_some()
    {
        SourceMatch::MusicFile
    } else {
        SourceMatch::Unknown
    }
}

fn clean_url_text(text: &str) -> bool {
    text.len() <= MAX_URL
        && !text
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
}

pub(super) fn checked_url(text: &str) -> Result<Url, Error> {
    if !clean_url_text(text) {
        return Err(Error::Url);
    }
    let (scheme, rest) = text.split_once("://").ok_or(Error::Url)?;
    if !scheme.eq_ignore_ascii_case("https") {
        return Err(Error::HttpsOnly);
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() {
        return Err(Error::Url);
    }
    if authority.contains('@') {
        return Err(Error::Credentials);
    }
    let url = Url::parse(text).map_err(|_| Error::Url)?;
    if url.port_or_known_default() != Some(443) {
        return Err(Error::Port);
    }
    let allowed = match url.host() {
        Some(Host::Domain(host)) => public_domain(host),
        Some(Host::Ipv4(ip)) => public_ip(ip.into()),
        Some(Host::Ipv6(ip)) => public_ip(ip.into()),
        None => false,
    };
    if !allowed {
        return Err(Error::Destination);
    }
    Ok(url)
}

fn public_domain(host: &str) -> bool {
    host.contains('.')
        && host.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
        && ![
            "localhost",
            "local",
            "internal",
            "home",
            "lan",
            "onion",
            "invalid",
            "test",
        ]
        .iter()
        .any(|suffix| host.rsplit('.').next() == Some(suffix))
        && host != "home.arpa"
        && !host.ends_with(".home.arpa")
}

fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => !matches!(
            ip.octets(),
            [0 | 10 | 127 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 0, 0 | 2, _]
                | [192, 88, 99, _]
                | [192, 168, ..]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
        ),
        IpAddr::V6(ip) => {
            matches!(ip.segments()[0], 0x2000..=0x3fff)
                && !matches!(
                    ip.segments(),
                    [0x2001, 0..=0x1ff | 0xdb8, ..] | [0x2002 | 0x3fff, ..]
                )
        }
    }
}

/// Only the addresses returned here are passed to ureq's TCP connector.
/// A timed-out OS DNS lookup may continue. The gate stays held until it exits.
#[derive(Debug)]
struct PublicResolver;

static DNS_ACTIVE: AtomicBool = AtomicBool::new(false);

impl Resolver for PublicResolver {
    fn resolve(
        &self,
        uri: &Uri,
        _: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let host = uri.host().ok_or(ureq::Error::HostNotFound)?;
        if let Ok(ip) = host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<IpAddr>()
        {
            return validated_addresses(self, [SocketAddr::new(ip, 443)]);
        }
        if !public_domain(host) {
            return Err(blocked_destination());
        }
        if DNS_ACTIVE.swap(true, Ordering::AcqRel) {
            return Err(ureq::Error::Io(io::Error::new(
                io::ErrorKind::WouldBlock,
                "DNS still in progress",
            )));
        }

        let absolute = format!("{host}.");
        let (send, receive) = mpsc::sync_channel(1);
        if let Err(error) = thread::Builder::new()
            .name("fretforge-dns".into())
            .spawn(move || {
                let result = (absolute.as_str(), 443).to_socket_addrs();
                DNS_ACTIVE.store(false, Ordering::Release);
                let _ = send.send(result);
            })
        {
            DNS_ACTIVE.store(false, Ordering::Release);
            return Err(ureq::Error::Io(error));
        }
        match receive.recv_timeout((*timeout.after).min(DNS_TIMEOUT)) {
            Ok(Ok(addresses)) => validated_addresses(self, addresses),
            Ok(Err(_)) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(ureq::Error::HostNotFound)
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Err(ureq::Error::Timeout(timeout.reason)),
        }
    }
}

fn blocked_destination() -> ureq::Error {
    ureq::Error::Io(io::Error::new(
        io::ErrorKind::PermissionDenied,
        "Non-public destination",
    ))
}

fn validated_addresses(
    resolver: &PublicResolver,
    addresses: impl IntoIterator<Item = SocketAddr>,
) -> Result<ResolvedSocketAddrs, ureq::Error> {
    let mut validated = resolver.empty();
    for (i, address) in addresses.into_iter().enumerate() {
        if i >= 64 || address.port() != 443 || !public_ip(address.ip()) {
            return Err(blocked_destination());
        }
        if validated.len() < 16 && !validated.contains(&address) {
            validated.push(address);
        }
    }
    if validated.is_empty() {
        return Err(ureq::Error::HostNotFound);
    }
    Ok(validated)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Connecting,
    Downloading {
        received: usize,
        total: Option<usize>,
    },
    Parsing,
}

#[derive(Debug)]
pub enum Error {
    Url,
    HttpsOnly,
    Credentials,
    Port,
    Destination,
    DnsBusy,
    Provider(SourceId),
    Timeout,
    Connection,
    Tls,
    Dns,
    Status(u16),
    Redirect,
    CrossOrigin,
    RedirectLimit,
    Response,
    Encoding,
    TooLarge,
    Interrupted,
    Webpage,
    Cancelled,
    Score(ImportError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Provider(SourceId::GuitarProTabs) => f.write_str("Choose the GuitarProTabs.org source to import a public song or tab page."),
            Self::Provider(source) => write!(f, "{} links are unavailable. Download an authorized score and import it as a local music file.", source.capability().name),
            Self::Status(status) => write!(f, "The server returned HTTP {status}. Check the link and retry manually."),
            Self::Score(error) => write!(f, "The download could not be imported as a score. {error}"),
            error => f.write_str(match error {
                Self::Url => "Enter a valid HTTPS URL.",
                Self::HttpsOnly => "Only HTTPS links are supported.",
                Self::Credentials => "Remove embedded credentials from the link.",
                Self::Port => "HTTPS links must use port 443.",
                Self::Destination => "Downloads require a public internet address.",
                Self::DnsBusy => "The previous DNS lookup is still finishing. Retry after it clears.",
                Self::Timeout => "The download timed out. Check your connection and retry.",
                Self::Connection => "Could not establish a connection to the score server.",
                Self::Tls => "Could not establish a trusted TLS connection to the score server.",
                Self::Dns => "Could not resolve the score server.",
                Self::Redirect => "The server supplied an invalid redirect.",
                Self::CrossOrigin => "The server redirected to another host. Verify the final file URL and enter it directly.",
                Self::RedirectLimit => "The server exceeded the download redirect limit.",
                Self::Response => "The server returned a malformed or incomplete HTTP response.",
                Self::Encoding => "The server applied unsupported HTTP compression. Use an uncompressed file response or import locally.",
                Self::TooLarge => "The download exceeds the input size limit for this score format.",
                Self::Interrupted => "The download was interrupted before the response was complete.",
                Self::Webpage => "The link returned a webpage. Use a direct music file URL or import a downloaded score locally.",
                Self::Cancelled => "Download cancelled.",
                Self::Provider(_) | Self::Status(_) | Self::Score(_) => unreachable!(),
            }),
        }
    }
}

impl std::error::Error for Error {}

fn request_error(error: ureq::Error) -> Error {
    // Client errors can include server or URL details. Return only a safe category.
    match error {
        ureq::Error::Timeout(_) => Error::Timeout,
        ureq::Error::HostNotFound => Error::Dns,
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => Error::Tls,
        ureq::Error::Protocol(_) | ureq::Error::LargeResponseHeader(..) => Error::Response,
        ureq::Error::Io(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            Error::Destination
        }
        ureq::Error::Io(error) if error.kind() == io::ErrorKind::WouldBlock => Error::DnsBusy,
        ureq::Error::Io(error) if error.kind() == io::ErrorKind::TimedOut => Error::Timeout,
        // Rustls can surface handshake verification failures through std::io.
        ureq::Error::Io(error) if error.kind() == io::ErrorKind::InvalidData => Error::Tls,
        _ => Error::Connection,
    }
}

/// Call on the import worker after explicit confirmation. Cancellation is cooperative.
pub fn retrieve(
    address: DirectUrl,
    cancelled: &AtomicBool,
    progress: impl FnMut(Progress),
) -> Result<Candidate, Error> {
    // The transport checks every resolved socket address independently of URL parsing.
    retrieve_with(address, cancelled, progress, request)
}

fn request(
    address: &DirectUrl,
    remaining: Duration,
) -> Result<ureq::http::Response<ureq::BodyReader<'static>>, Error> {
    request_http(&address.0, remaining)
}

fn request_http(
    address: &Url,
    remaining: Duration,
) -> Result<ureq::http::Response<ureq::BodyReader<'static>>, Error> {
    let config = Config::builder()
        .https_only(true)
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .max_response_header_size(16 * 1024)
        .timeout_global(Some(remaining))
        .timeout_resolve(Some(DNS_TIMEOUT))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_per_read(Some(IO_TIMEOUT))
        .timeout_per_write(Some(IO_TIMEOUT))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::Rustls)
                .root_certs(RootCerts::WebPki)
                .build(),
        )
        .build();
    let agent = ureq::Agent::with_parts(config, DefaultConnector::default(), PublicResolver);
    let response = agent
        .get(address.as_str())
        .header(header::USER_AGENT, USER_AGENT)
        .header(header::ACCEPT_ENCODING, "identity")
        .call()
        .map_err(request_error)?;
    Ok(response.map(ureq::Body::into_reader))
}

pub(super) const SONGSTERR_SEARCH: &str = "https://www.songsterr.com/api/search";
pub(super) const CATALOG_LIMIT: usize = 1024 * 1024;

pub(super) fn songsterr_catalog(
    address: &Url,
    cancelled: &AtomicBool,
) -> Result<Vec<u8>, catalog::Error> {
    retrieve_catalog(address, cancelled, request_http)
}

fn retrieve_catalog<R: Read>(
    address: &Url,
    cancelled: &AtomicBool,
    request: impl FnOnce(&Url, Duration) -> Result<ureq::http::Response<R>, Error>,
) -> Result<Vec<u8>, catalog::Error> {
    let mut endpoint = checked_url(address.as_str())?;
    endpoint.set_query(None);
    if endpoint.as_str() != SONGSTERR_SEARCH {
        return Err(Error::Destination.into());
    }
    read_catalog_page(address, cancelled, true, request)
}

pub(super) fn guitar_pro_tabs_page(
    address: &Url,
    cancelled: &AtomicBool,
) -> Result<Vec<u8>, catalog::Error> {
    check_guitar_pro_tabs_host(address)?;
    read_catalog_page(address, cancelled, false, request_http)
}

fn check_guitar_pro_tabs_host(address: &Url) -> Result<(), Error> {
    if checked_url(address.as_str())?.host_str() != Some(catalog::guitar_pro_tabs::SITE_HOST) {
        return Err(Error::Destination);
    }
    Ok(())
}

fn read_catalog_page<R: Read>(
    address: &Url,
    cancelled: &AtomicBool,
    allow_not_found: bool,
    request: impl FnOnce(&Url, Duration) -> Result<ureq::http::Response<R>, Error>,
) -> Result<Vec<u8>, catalog::Error> {
    let deadline = Instant::now() + TOTAL_TIMEOUT;
    let check = || remaining(cancelled, deadline);
    let response = request(address, check()?)?;
    check()?;
    let (parts, mut body) = response.into_parts();
    match parts.status.as_u16() {
        200 => {}
        404 if allow_not_found => {}
        429 => return Err(rate_limited(&parts.headers)),
        status => return Err(Error::Status(status).into()),
    }
    let total = response_length(&parts.headers, CATALOG_LIMIT)?;
    read_bounded(
        &mut body,
        total,
        CATALOG_LIMIT,
        check,
        |_| {},
        |_| CATALOG_LIMIT,
    )
    .map_err(Into::into)
}

fn remaining(cancelled: &AtomicBool, deadline: Instant) -> Result<Duration, Error> {
    if cancelled.load(Ordering::Relaxed) {
        Err(Error::Cancelled)
    } else {
        deadline
            .checked_duration_since(Instant::now())
            .ok_or(Error::Timeout)
    }
}

fn retrieve_with<R: Read>(
    mut address: DirectUrl,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(Progress),
    mut request: impl FnMut(&DirectUrl, Duration) -> Result<ureq::http::Response<R>, Error>,
) -> Result<Candidate, Error> {
    let deadline = Instant::now() + TOTAL_TIMEOUT;
    let check = || remaining(cancelled, deadline);
    for redirects in 0..=MAX_REDIRECTS {
        check()?;
        progress(Progress::Connecting);
        let response = request(&address, check()?)?;
        check()?;
        let (parts, mut body) = response.into_parts();
        let status = parts.status.as_u16();
        let headers = &parts.headers;
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if redirects == MAX_REDIRECTS {
                return Err(Error::RedirectLimit);
            }
            let location = header_value(headers, header::LOCATION)?.ok_or(Error::Redirect)?;
            address = address.redirect(location)?;
            continue;
        }
        if status != 200 {
            return Err(Error::Status(status));
        }
        return read_score(
            headers,
            &mut body,
            SourceId::DirectMusicUrl,
            address.origin(),
            check,
            &mut progress,
        );
    }
    Err(Error::RedirectLimit)
}

pub(super) fn guitar_pro_tabs_score(
    address: &Url,
    origin: String,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Candidate, catalog::Error> {
    check_guitar_pro_tabs_host(address)?;
    guitar_pro_tabs_score_with(address, origin, cancelled, progress, request_http)
}

fn guitar_pro_tabs_score_with<R: Read>(
    address: &Url,
    origin: String,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
    request: impl FnOnce(&Url, Duration) -> Result<ureq::http::Response<R>, Error>,
) -> Result<Candidate, catalog::Error> {
    let deadline = Instant::now() + TOTAL_TIMEOUT;
    let check = || remaining(cancelled, deadline);
    let (parts, mut body) = request(address, check()?)?.into_parts();
    check()?;
    match parts.status.as_u16() {
        200 => Ok(read_score(
            &parts.headers,
            &mut body,
            SourceId::GuitarProTabs,
            origin,
            check,
            progress,
        )?),
        429 => Err(rate_limited(&parts.headers)),
        status => Err(Error::Status(status).into()),
    }
}

fn rate_limited(headers: &HeaderMap) -> catalog::Error {
    catalog::Error::RateLimited {
        retry_after_seconds: header_value(headers, header::RETRY_AFTER)
            .ok()
            .flatten()
            .and_then(|value| value.parse().ok()),
    }
}

fn read_score(
    headers: &HeaderMap,
    body: &mut impl Read,
    source: SourceId,
    origin: String,
    check: impl Fn() -> Result<Duration, Error>,
    progress: &mut dyn FnMut(Progress),
) -> Result<Candidate, Error> {
    let max = super::modern::MAX_INPUT;
    let total = response_length(headers, max)?;
    let bytes = read_bounded(
        body,
        total,
        max,
        &check,
        |received| progress(Progress::Downloading { received, total }),
        input_limit,
    )?;
    let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    if text.iter().find(|byte| !byte.is_ascii_whitespace()) == Some(&b'<') {
        return Err(Error::Webpage);
    }
    let filename = header_value(headers, header::CONTENT_DISPOSITION)
        .ok()
        .flatten()
        .and_then(disposition_filename);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|time| time.as_secs());
    progress(Progress::Parsing);
    check()?;
    let format = super::Format::detect(&bytes).map_err(Error::Score)?;
    if !source.capability().formats.contains(&format) {
        return Err(Error::Score(ImportError::UnsupportedFormat));
    }
    let candidate =
        Candidate::from_download(&bytes, source, filename, origin, timestamp).map_err(Error::Score);
    // Parsing can finish after explicit cancellation. The worker discards obsolete results.
    check()?;
    candidate
}

fn response_length(headers: &HeaderMap, max: usize) -> Result<Option<usize>, Error> {
    if header_value(headers, header::CONTENT_ENCODING)?
        .is_some_and(|value| !value.eq_ignore_ascii_case("identity"))
    {
        return Err(Error::Encoding);
    }
    let Some(length) = header_value(headers, header::CONTENT_LENGTH)? else {
        return Ok(None);
    };
    let length = length.parse::<u64>().map_err(|_| Error::Response)?;
    if length > max as u64 {
        return Err(Error::TooLarge);
    }
    Ok(Some(length as usize))
}

fn read_bounded(
    body: &mut impl Read,
    total: Option<usize>,
    mut limit: usize,
    check: impl Fn() -> Result<Duration, Error>,
    mut progress: impl FnMut(usize),
    limit_for_prefix: impl Fn(&[u8]) -> usize,
) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    let mut buffer = [0; 16 * 1024];
    progress(0);
    loop {
        check()?;
        let count = body.read(&mut buffer).map_err(|error| {
            if matches!(
                error.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
            ) || matches!(
                error
                    .get_ref()
                    .and_then(|cause| cause.downcast_ref::<ureq::Error>()),
                Some(ureq::Error::Timeout(_))
            ) {
                Error::Timeout
            } else {
                Error::Interrupted
            }
        })?;
        check()?;
        if count == 0 {
            break;
        }
        let size = bytes.len() + count;
        if bytes.len() < 4 && size >= 4 {
            let mut prefix = [0; 4];
            prefix[..bytes.len()].copy_from_slice(&bytes);
            prefix[bytes.len()..].copy_from_slice(&buffer[..4 - bytes.len()]);
            limit = limit.min(limit_for_prefix(&prefix));
        }
        if size > limit || total.is_some_and(|total| total > limit) {
            return Err(Error::TooLarge);
        }
        if size > bytes.capacity() {
            let capacity = size.max(bytes.capacity() * 2).min(limit);
            bytes
                .try_reserve_exact(capacity - bytes.len())
                .map_err(|_| Error::TooLarge)?;
        }
        bytes.extend_from_slice(&buffer[..count]);
        progress(bytes.len());
    }
    if total.is_some_and(|total| total != bytes.len()) {
        return Err(Error::Interrupted);
    }
    Ok(bytes)
}

fn header_value(headers: &HeaderMap, name: header::HeaderName) -> Result<Option<&str>, Error> {
    let values = headers.get_all(name);
    let mut values = values.iter();
    let value = values
        .next()
        .map(|value| value.to_str().map_err(|_| Error::Response))
        .transpose()?;
    if values.next().is_some() {
        return Err(Error::Response);
    }
    Ok(value)
}

fn disposition_filename(value: &str) -> Option<String> {
    let name = value
        .split(';')
        .skip(1)
        .filter_map(|parameter| parameter.trim().split_once('='))
        .find(|(key, _)| key.eq_ignore_ascii_case("filename"))?
        .1
        .trim();
    let name = name
        .strip_prefix('"')
        .and_then(|name| name.strip_suffix('"'))
        .unwrap_or(name);
    if name.len() > 120
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b" .-_".contains(&byte))
    {
        return None;
    }
    Format::from_extension(name.rsplit_once('.')?.1)?;
    Some(name.to_owned())
}

#[cfg(test)]
mod tests;
