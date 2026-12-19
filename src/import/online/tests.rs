use serde_json::Value;
use std::{
    collections::HashMap,
    io::{Cursor, Write},
    net::TcpListener,
};
use ureq::http::Response;
use uuid::Uuid;

use super::*;
use crate::import::sources::Provenance;

#[allow(dead_code)]
#[path = "../../../tests/fixtures/gpx.rs"]
mod gpx;
#[allow(dead_code)]
#[path = "../../../tests/fixtures/midi_study.rs"]
mod midi;
#[allow(dead_code)]
#[path = "../../../tests/fixtures/timing.rs"]
mod timing;

const GP7: &[u8] = include_bytes!("../../../tests/fixtures/harbor-gp7.gp");
const ADDRESS: &str = "https://scores.example.org/download";

#[test]
fn guitar_pro_tabs_download_validates_bytes_and_saves_offline() {
    use crate::import::workflow::Selection;
    use crate::project::Project;
    let origin = "https://guitarprotabs.org/tabs/cedar-clock/harbor-study-901";
    let address = Url::parse(&format!("{origin}/download")).unwrap();
    let cancel = AtomicBool::new(false);
    let mut last_progress = Progress::Connecting;
    let candidate = guitar_pro_tabs_score_with(
        &address,
        origin.into(),
        &cancel,
        &mut |progress| last_progress = progress,
        |_, _| {
            Ok(Response::builder()
                .status(200)
                .header("content-disposition", "attachment; filename=misleading.mid")
                .body(Cursor::new(GP7))
                .unwrap())
        },
    )
    .unwrap();
    assert_eq!(last_progress, Progress::Parsing);
    assert_eq!(candidate.report().format, super::super::Format::Gp);
    assert_eq!(candidate.provenance.source, SourceId::GuitarProTabs);
    assert_eq!(candidate.provenance.origin.as_deref(), Some(origin));
    assert!(
        candidate
            .preview
            .tracks
            .iter()
            .any(|track| track.notes > 0 && track.can_arrange)
    );
    let local = Candidate::from_score_bytes(
        GP7,
        Provenance {
            source: SourceId::LocalMusic,
            filename: None,
            origin: Some(origin.into()),
        },
    )
    .unwrap();
    assert_eq!(normalized(&candidate), normalized(&local));
    let all_tracks = candidate.all_tracks();
    let selected = Selection {
        tracks: all_tracks.into_iter().take(1).collect(),
        guitar: None,
    };
    let prepared = candidate.finish(selected).unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let path = temporary.path().join("provider.ffsong");
    prepared.project.save_new(&path).unwrap();
    let reopened = Project::load(&path).unwrap();
    assert_eq!(reopened.song.title, prepared.project.song.title);
    assert!(reopened.song.attribution.source.contains(origin));
    assert_eq!(reopened.song.tracks.len(), 1);
}

#[test]
fn guitar_pro_tabs_download_reports_failures_without_following_redirects() {
    let origin = "https://guitarprotabs.org/tabs/cedar-clock/harbor-study-901";
    let address = Url::parse(&format!("{origin}/download")).unwrap();
    let cancel = AtomicBool::new(false);
    let response = |status, data| {
        guitar_pro_tabs_score_with(&address, origin.into(), &cancel, &mut |_| {}, |_, _| {
            Ok(Response::builder()
                .status(status)
                .header("location", "https://unrelated.example/music.gp")
                .header("retry-after", "11")
                .body(Cursor::new(data))
                .unwrap())
        })
    };
    assert!(matches!(
        response(200, &b"<html>blocked</html>"[..]),
        Err(catalog::Error::Network(Error::Webpage))
    ));
    assert!(matches!(
        response(200, &b"not a Guitar Pro file"[..]),
        Err(catalog::Error::Network(Error::Score(_)))
    ));
    let midi = midi::quarter_deck();
    assert!(matches!(
        response(200, midi.as_slice()),
        Err(catalog::Error::Network(Error::Score(_)))
    ));
    assert!(matches!(
        response(404, &[][..]),
        Err(catalog::Error::Network(Error::Status(404)))
    ));
    assert!(matches!(
        response(302, &[][..]),
        Err(catalog::Error::Network(Error::Status(302)))
    ));
    assert!(matches!(
        response(429, &[][..]),
        Err(catalog::Error::RateLimited {
            retry_after_seconds: Some(11)
        })
    ));
    cancel.store(true, Ordering::Relaxed);
    assert!(matches!(
        guitar_pro_tabs_score_with(
            &address,
            origin.into(),
            &cancel,
            &mut |_| {},
            |_, _| -> Result<Response<std::io::Empty>, Error> {
                panic!("cancelled request attempted network access")
            }
        ),
        Err(catalog::Error::Cancelled)
    ));
}

fn address() -> DirectUrl {
    DirectUrl::parse(ADDRESS).unwrap()
}

fn normalized(candidate: &Candidate) -> Value {
    fn replace(value: &mut Value, ids: &mut HashMap<Uuid, usize>) {
        match value {
            Value::String(text) => {
                if let Ok(uuid) = Uuid::parse_str(text) {
                    let next = ids.len();
                    *text = ids.entry(uuid).or_insert(next).to_string();
                }
            }
            Value::Object(fields) => {
                for value in fields.values_mut() {
                    replace(value, ids);
                }
            }
            Value::Array(values) => {
                for value in values {
                    replace(value, ids);
                }
            }
            _ => {}
        }
    }
    let mut song = candidate.project().song.clone();
    song.attribution.source.clear();
    let mut data = serde_json::to_value(song).unwrap();
    replace(&mut data, &mut HashMap::new());
    data
}

#[test]
fn local_and_remote_scores_preserve_the_complete_musical_graph() {
    let midi = midi::quarter_deck();
    let pickup = gpx::bcfs(
        &timing::STUDY.replace("<GPVersion>7.5.0</GPVersion>", "<GPVersion>6</GPVersion>"),
    );
    let compressed = gpx::bcfz_literals(&pickup);
    for (data, expected) in [
        (GP7, Format::Gp),
        (&midi[..], Format::Midi),
        (&pickup[..], Format::Gpx),
        (&compressed[..], Format::Gpx),
    ] {
        let address = DirectUrl::parse(
            "https://scores.example.org/secret-path/download?access=private#fragment",
        )
        .unwrap();
        let mut updates = Vec::new();
        let remote = retrieve_with(
            address,
            &AtomicBool::new(false),
            |stage| updates.push(stage),
            |url, _| {
                assert_eq!(url.0.query(), Some("access=private"));
                assert!(url.0.fragment().is_none());
                Ok(Response::builder()
                    .header("Content-Type", "text/html")
                    .header("Content-Length", data.len())
                    .body(Cursor::new(data))
                    .unwrap())
            },
        )
        .unwrap();
        let local = Candidate::from_score_bytes(
            data,
            Provenance {
                source: SourceId::LocalMusic,
                filename: None,
                origin: None,
            },
        )
        .unwrap();
        assert_eq!(remote.report().format, expected);
        assert_eq!(remote.report().version, local.report().version);
        assert_eq!(
            remote.report().warnings.len(),
            local.report().warnings.len()
        );
        assert_eq!(normalized(&remote), normalized(&local));
        assert_eq!(updates.first(), Some(&Progress::Connecting));
        assert_eq!(updates.last(), Some(&Progress::Parsing));
        assert!(updates.contains(&Progress::Downloading {
            received: data.len(),
            total: Some(data.len())
        }));
        assert!(remote.provenance.filename.is_none());
        assert_eq!(
            remote.provenance.origin.as_deref(),
            Some("https://scores.example.org")
        );
        assert!(remote.retrieved_at.is_some());
        let report = remote.compatibility_text();
        let attribution = &remote.project().song.attribution.source;
        for hidden in ["secret-path", "access=", "private", "fragment"] {
            assert!(!report.contains(hidden) && !attribution.contains(hidden));
        }
        assert!(attribution.contains("https://scores.example.org"));
    }
}

#[test]
fn source_identification_is_offline_and_provider_links_are_unavailable() {
    assert_eq!(
        identify("https://scores.example.org/music.GP5").unwrap(),
        SourceMatch::MusicFile
    );
    assert_eq!(identify(ADDRESS).unwrap(), SourceMatch::Unknown);
    for (domain, expected) in [
        ("www.songsterr.com", SourceId::Songsterr),
        ("tabs.ultimate-guitar.com", SourceId::UltimateGuitar),
        ("gtptabs.com", SourceId::Gtptabs),
        ("www.guitarprotabs.org", SourceId::GuitarProTabs),
    ] {
        let url = format!("https://{domain}/score.mid");
        assert!(matches!(identify(&url), Ok(SourceMatch::Provider(id)) if id == expected));
        assert!(matches!(DirectUrl::parse(&url), Err(Error::Provider(id)) if id == expected));
    }
    assert!(matches!(
        identify("https://songsterr.com.example.org/file.mid"),
        Ok(SourceMatch::MusicFile)
    ));
    assert!(matches!(
        identify("https://not-songsterr.com/file.mid"),
        Ok(SourceMatch::MusicFile)
    ));
}

#[test]
fn direct_download_errors_do_not_fall_back_to_songsterr_retrieval() {
    let mut calls = 0;
    let result = retrieve_with(
        address(),
        &AtomicBool::new(false),
        |_| {},
        |_, _| -> Result<ureq::http::Response<io::Empty>, Error> {
            calls += 1;
            Err(Error::Connection)
        },
    );
    assert!(matches!(result, Err(Error::Connection)));
    assert_eq!(calls, 1);

    calls = 0;
    let result = retrieve_with(
        address(),
        &AtomicBool::new(false),
        |_| {},
        |_, _| {
            calls += 1;
            Ok(Response::builder()
                .status(302)
                .header(
                    "Location",
                    "https://www.songsterr.com/a/wsa/lantern-tab-s901t0/r17",
                )
                .body(io::empty())
                .unwrap())
        },
    );
    assert!(matches!(result, Err(Error::Provider(SourceId::Songsterr))));
    assert_eq!(calls, 1);
}

#[test]
fn url_and_resolved_socket_addresses_are_validated() {
    for url in [
        "http://scores.example.org/file",
        "file:///score",
        "https://user:secret@scores.example.org",
        "https://@scores.example.org",
        "https://scores.example.org:444/file",
        "https://localhost",
        "https://foo.local",
        "https://private.home.arpa",
        "https://example.org.",
        "https://127.0.0.1",
        "https://0x7f000001",
        "https://2130706433",
        "https://100.64.0.1",
        "https://10.0.0.1",
        "https://169.254.169.254",
        "https://192.0.2.1",
        "https://224.0.0.1",
        "https://[::1]",
        "https://[::ffff:8.8.8.8]",
        "https://[64:ff9b::a00:1]",
        "https://[fc00::1]",
        "https://[fe80::1]",
        "https://[2002:a00:1::1]",
        "https://[3fff::1]",
        "https://scores.example.org\\hidden",
        "https:///example.org",
        "https://example.org/a\nb",
    ] {
        assert!(DirectUrl::parse(url).is_err(), "accepted {url}");
    }
    let resolver = PublicResolver;
    let public: SocketAddr = "8.8.8.8:443".parse().unwrap();
    let ipv6: SocketAddr = "[2606:4700::1111]:443".parse().unwrap();
    let private: SocketAddr = "172.20.0.2:443".parse().unwrap();
    assert_eq!(
        &*validated_addresses(&resolver, [ipv6, public, public]).unwrap(),
        &[ipv6, public]
    );
    assert!(
        matches!(validated_addresses(&resolver, [public, private]), Err(ureq::Error::Io(e)) if e.kind() == io::ErrorKind::PermissionDenied)
    );
    assert!(validated_addresses(&resolver, []).is_err());
    assert!(validated_addresses(&resolver, ["8.8.8.8:80".parse().unwrap()]).is_err());
    assert!(validated_addresses(&resolver, [public; 65]).is_err());
}

#[test]
fn production_connector_rejects_loopback_at_the_resolver_boundary() {
    // Bypass the first check inside this test only. The production connection
    // still has to reject this address before opening a socket.
    let address = DirectUrl(Url::parse("https://127.0.0.1/fixture").unwrap());
    assert!(matches!(
        request(&address, Duration::from_secs(1)),
        Err(Error::Destination)
    ));
    let error = request_error(ureq::Error::Io(io::Error::new(
        io::ErrorKind::InvalidData,
        "certificate detail with sensitive request information",
    )));
    assert!(matches!(error, Error::Tls));
    assert!(!error.to_string().contains("sensitive"));
}

#[test]
fn catalog_transport_only_fetches_the_documented_https_route() {
    let cancelled = AtomicBool::new(false);
    for address in [
        "https://songsterr.com/api/search",
        "https://www.songsterr.com.example.com/api/search",
        "https://www.songsterr.com/api/song",
        "https://www.songsterr.com/api/search#anchor",
        "http://www.songsterr.com/api/search",
        "https://user@www.songsterr.com/api/search",
    ] {
        let url = Url::parse(address).unwrap();
        assert!(
            retrieve_catalog::<io::Empty>(&url, &cancelled, |_, _| {
                panic!("invalid catalog destination reached the connector")
            })
            .is_err()
        );
    }
    assert!(matches!(
        DirectUrl::parse(SONGSTERR_SEARCH),
        Err(Error::Provider(SourceId::Songsterr))
    ));
    let url = Url::parse(SONGSTERR_SEARCH).unwrap();
    let response = ureq::http::Response::builder()
        .status(302)
        .header(header::LOCATION, "https://www.songsterr.com/private")
        .body(io::empty())
        .unwrap();
    assert!(matches!(
        retrieve_catalog(&url, &cancelled, |_, _| Ok(response)),
        Err(catalog::Error::Network(Error::Status(302)))
    ));
}

#[test]
fn catalog_transport_handles_no_matches_rate_limits_and_network_errors() {
    let url = Url::parse(SONGSTERR_SEARCH).unwrap();
    let cancelled = AtomicBool::new(false);
    let response = ureq::http::Response::builder()
        .status(404)
        .body(&b"{\"records\":[]}"[..])
        .unwrap();
    assert_eq!(
        retrieve_catalog(&url, &cancelled, |_, _| Ok(response)).unwrap(),
        b"{\"records\":[]}"
    );
    let response = ureq::http::Response::builder()
        .status(429)
        .header(header::RETRY_AFTER, "12")
        .body(io::empty())
        .unwrap();
    assert!(matches!(
        retrieve_catalog(&url, &cancelled, |_, _| Ok(response)),
        Err(catalog::Error::RateLimited {
            retry_after_seconds: Some(12)
        })
    ));
    assert!(matches!(
        retrieve_catalog::<io::Empty>(&url, &cancelled, |_, _| Err(Error::Timeout)),
        Err(catalog::Error::Network(Error::Timeout))
    ));
    cancelled.store(true, Ordering::Relaxed);
    assert!(matches!(
        retrieve_catalog::<io::Empty>(&url, &cancelled, |_, _| panic!("cancelled")),
        Err(catalog::Error::Cancelled)
    ));
}

#[test]
fn catalog_transport_bounds_streaming_bodies_and_rejects_compression() {
    let url = Url::parse(SONGSTERR_SEARCH).unwrap();
    let cancelled = AtomicBool::new(false);
    let response = ureq::http::Response::new(io::repeat(b' ').take(CATALOG_LIMIT as u64 + 1));
    assert!(matches!(
        retrieve_catalog(&url, &cancelled, |_, _| Ok(response)),
        Err(catalog::Error::Network(Error::TooLarge))
    ));
    let response = ureq::http::Response::builder()
        .header(header::CONTENT_ENCODING, "gzip")
        .body(io::empty())
        .unwrap();
    assert!(matches!(
        retrieve_catalog(&url, &cancelled, |_, _| Ok(response)),
        Err(catalog::Error::Network(Error::Encoding))
    ));
    let response = ureq::http::Response::builder()
        .header(header::CONTENT_LENGTH, "10")
        .body(&b"{}"[..])
        .unwrap();
    assert!(matches!(
        retrieve_catalog(&url, &cancelled, |_, _| Ok(response)),
        Err(catalog::Error::Network(Error::Interrupted))
    ));
}

#[test]
fn follows_bounded_same_origin_redirects_and_checks_each_destination() {
    let mut requests = 0;
    let midi = midi::quarter_deck();
    let candidate = retrieve_with(
        address(),
        &AtomicBool::new(false),
        |_| {},
        |url, _| {
            requests += 1;
            let response = match requests {
                1 => Response::builder()
                    .status(302)
                    .header("Location", "/scores/step?secret=transient")
                    .body(Cursor::new(&[][..])),
                2 => {
                    assert_eq!(url.0.path(), "/scores/step");
                    Response::builder()
                        .status(307)
                        .header("Location", "final")
                        .body(Cursor::new(&[][..]))
                }
                _ => {
                    assert_eq!(url.0.path(), "/scores/final");
                    assert!(url.0.query().is_none());
                    Response::builder()
                        .header(
                            "Content-Disposition",
                            "attachment; filename=\"Quarter Deck.mid\"",
                        )
                        .body(Cursor::new(&midi[..]))
                }
            };
            Ok(response.unwrap())
        },
    )
    .unwrap();
    assert_eq!(requests, 3);
    assert_eq!(
        candidate.provenance.filename.as_deref(),
        Some("Quarter Deck.mid")
    );
    assert!(
        !candidate
            .project()
            .song
            .attribution
            .source
            .contains("Quarter Deck.mid")
    );

    for location in [
        "https://127.0.0.1",
        "http://scores.example.org/file",
        "//other.example.org/file",
        "https://@scores.example.org/a",
        "https://songsterr.com/file",
        "",
    ] {
        let mut hops = 0;
        let result = retrieve_with(
            address(),
            &AtomicBool::new(false),
            |_| {},
            |_, _| {
                hops += 1;
                Ok(Response::builder()
                    .status(308)
                    .header("Location", location)
                    .body(io::empty())
                    .unwrap())
            },
        );
        assert!(result.is_err(), "accepted {location}");
        assert_eq!(hops, 1);
    }
    let mut hops = 0;
    assert!(matches!(
        retrieve_with(
            address(),
            &AtomicBool::new(false),
            |_| {},
            |_, _| {
                hops += 1;
                Ok(Response::builder()
                    .status(307)
                    .header("Location", "/again")
                    .body(io::empty())
                    .unwrap())
            }
        ),
        Err(Error::RedirectLimit)
    ));
    assert_eq!(hops, MAX_REDIRECTS + 1);
}

#[test]
fn rejects_html_status_compression_truncation_and_response_limits() {
    for (status, body, expected) in [
        (401, b"Login required".as_slice(), "status"),
        (429, b"Try later".as_slice(), "status"),
        (206, b"MThd".as_slice(), "status"),
        (200, b"\xef\xbb\xbf \r\n<!DOCTYPE html>".as_slice(), "web"),
        (200, b"MThd".as_slice(), "score"),
    ] {
        let result = retrieve_with(
            address(),
            &AtomicBool::new(false),
            |_| {},
            |_, _| {
                Ok(Response::builder()
                    .status(status)
                    .body(Cursor::new(body))
                    .unwrap())
            },
        );
        assert!(matches!(
            (result, expected),
            (Err(Error::Status(_)), "status")
                | (Err(Error::Webpage), "web")
                | (Err(Error::Score(_)), "score")
        ));
    }
    let result = |builder: ureq::http::response::Builder, body| {
        retrieve_with(address(), &AtomicBool::new(false), |_| {}, {
            let mut response = Some(builder.body(body).unwrap());
            move |_, _| Ok(response.take().unwrap())
        })
    };
    assert!(matches!(
        result(
            Response::builder().header("Content-Encoding", "gzip"),
            io::empty()
        ),
        Err(Error::Encoding)
    ));
    assert!(matches!(
        result(
            Response::builder().header("Content-Length", super::super::modern::MAX_INPUT + 1),
            io::empty()
        ),
        Err(Error::TooLarge)
    ));
    assert!(matches!(
        result(Response::builder().header("Content-Length", 1), io::empty()),
        Err(Error::Interrupted)
    ));
    assert!(matches!(
        result(
            Response::builder()
                .header("Content-Length", 0)
                .header("Content-Length", 1),
            io::empty()
        ),
        Err(Error::Response)
    ));

    // An unknown-length response cannot pass the legacy cap, even if the server omits Content-Length.
    assert!(matches!(
        retrieve_with(
            address(),
            &AtomicBool::new(false),
            |_| {},
            |_, _| {
                Ok(Response::new(
                    io::repeat(0).take((super::super::MAX_INPUT_BYTES + 1) as u64),
                ))
            }
        ),
        Err(Error::TooLarge)
    ));
    assert!(disposition_filename("attachment; filename=\"../../private.mid\"").is_none());
}

#[test]
fn cancellation_skips_parsing_and_worker_discards_obsolete_result() {
    let cancelled = AtomicBool::new(false);
    let result = retrieve_with(
        address(),
        &cancelled,
        |progress| {
            assert_ne!(progress, Progress::Parsing);
            if let Progress::Downloading { received: 1.., .. } = progress {
                cancelled.store(true, Ordering::Relaxed);
            }
        },
        |_, _| Ok(Response::new(Cursor::new(GP7))),
    );
    assert!(matches!(result, Err(Error::Cancelled)));
    assert!(matches!(
        retrieve_with(
            address(),
            &cancelled,
            |_| {},
            |_, _| -> Result<Response<io::Empty>, _> { panic!("cancelled request connected") }
        ),
        Err(Error::Cancelled)
    ));

    let (started, ready) = mpsc::sync_channel(0);
    let (release, wait) = mpsc::sync_channel(0);
    let mut worker = super::super::workflow::Worker::default();
    worker
        .start_cancellable(move |token| {
            started.send(()).unwrap();
            wait.recv().unwrap();
            assert!(token.load(Ordering::Relaxed));
            1
        })
        .unwrap();
    ready.recv().unwrap();
    worker.cancel();
    assert!(worker.draining() && worker.start(|| 2).is_err());
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while worker.busy() {
        assert!(worker.poll().is_none());
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    worker.start(|| 3).unwrap();
    loop {
        if let Some(value) = worker.poll() {
            assert_eq!(value.unwrap(), 3);
            break;
        }
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
}

/// Exercise actual HTTP body framing. This loopback client exists only in this test;
/// production URL validation, resolver and TLS policy cannot be configured to use it.
#[test]
fn isolated_loopback_checks_framing_and_inactivity() {
    for stalled in [false, true] {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let local = listener.local_addr().unwrap();
        let (close, closed) = mpsc::channel();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") && request.len() < 4096 {
                let mut byte = [0];
                socket.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 40\r\n\r\nMThd")
                .unwrap();
            if stalled {
                let _ = closed.recv_timeout(Duration::from_secs(2));
            }
        });
        let agent: ureq::Agent = Config::builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(2)))
            .timeout_per_read(Some(Duration::from_millis(250)))
            .build()
            .into();
        let result = retrieve_with(
            address(),
            &AtomicBool::new(false),
            |_| {},
            |_, _| {
                agent
                    .get(format!("http://{local}/fixture"))
                    .call()
                    .map(|response| response.map(ureq::Body::into_reader))
                    .map_err(request_error)
            },
        );
        let _ = close.send(());
        server.join().unwrap();
        if stalled {
            assert!(matches!(result, Err(Error::Timeout)));
        } else {
            assert!(matches!(result, Err(Error::Interrupted)));
        }
    }
}
