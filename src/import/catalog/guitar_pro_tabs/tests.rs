use super::*;
use crate::import::Format;

const FIXTURE: &[u8] = include_bytes!("../../../../tests/fixtures/guitar-pro-tabs-catalog.html");
const COLLECTION: &[u8] =
    include_bytes!("../../../../tests/fixtures/guitar-pro-tabs-collection.html");

#[test]
fn recognition_accepts_only_supported_public_page_shapes() {
    assert!(matches!(
        recognize("https://guitarprotabs.org/songs/cedar-clock/atlas#available-versions"),
        Ok(Link::Song(_))
    ));
    let Link::Arrangement(link) =
        recognize("https://guitarprotabs.org/tabs/cedar-clock/atlas-901#tab-player").unwrap()
    else {
        panic!("wrong link");
    };
    assert_eq!(link.id, 901);
    assert!(link.url.fragment().is_none());
    for url in [
        "http://guitarprotabs.org/tabs/cedar-clock/atlas-901",
        "https://guitarprotabs.org.example/tabs/cedar-clock/atlas-901",
        "https://guitarprotabs.org:444/tabs/cedar-clock/atlas-901",
        "https://a@guitarprotabs.org/tabs/cedar-clock/atlas-901",
        "https://guitarprotabs.org/tabs/cedar-clock/atlas-901?session=secret",
        "https://guitarprotabs.org/tabs/cedar-clock/atlas-901/download",
        "https://guitarprotabs.org/tabs/cedar-clock/atlas",
        "https://guitarprotabs.org/tabs/cedar-clock/atlas-0",
        "https://guitarprotabs.org/tabs/cedar-clock/a%2Fb-901",
    ] {
        assert!(recognize(url).is_err(), "{url}");
    }
}

#[test]
fn search_keeps_arrangements_distinct_with_bounded_valid_pagination() {
    let mut query = Query {
        pattern: "Cedar Clock".into(),
        ..Query::default()
    };
    let (address, collection, index) = search_url(&query, None).unwrap();
    let page = html::search(FIXTURE, &address, &query, collection, index).unwrap();
    let [first, second] = &page.items[..] else {
        panic!("expected two arrangements");
    };
    assert_eq!(
        (first.source_id.as_str(), second.source_id.as_str()),
        ("901", "902")
    );
    assert_eq!(first.title.as_deref(), Some("Atlas & Waltz"));
    assert_eq!(second.title.as_deref(), Some("Atlas & Waltz (2)"));
    assert_eq!(first.instrument_families, ["Guitar", "Bass", "Drums"]);
    assert_eq!(
        (first.format, second.format),
        (Some(Format::Gp5), Some(Format::Gp))
    );
    assert_eq!((first.downloads, second.downloads), (Some(1204), None));
    assert_eq!(first.revision, None);
    assert_eq!(second.tracks, None);
    assert_eq!(first.import, ImportAvailability::CheckDownload);
    assert_eq!(page.next, Some(Cursor::Offset(2)));
    let (address, _, _) = search_url(&query, page.next.as_ref()).unwrap();
    assert_eq!(address.path(), "/search");
    assert_eq!(address.query(), Some("q=Cedar+Clock&tabs_page=2"));
    assert!(search_url(&query, Some(&Cursor::Offset(PAGE_LIMIT + 1))).is_err());
    query.instrument = Some(Instrument::Bass);
    let (address, collection, index) = search_url(&query, None).unwrap();
    assert_eq!(
        html::search(FIXTURE, &address, &query, collection, index)
            .unwrap()
            .items
            .len(),
        1
    );

    let wrong_next = std::str::from_utf8(FIXTURE)
        .unwrap()
        .replace("tabs_page=2", "tabs_page=7");
    assert!(
        html::search(wrong_next.as_bytes(), &address, &query, collection, index)
            .unwrap()
            .next
            .is_none()
    );
    assert!(
        html::search(
            b"<main id=main-content>Access denied</main>",
            &address,
            &query,
            collection,
            index
        )
        .is_err()
    );
}

#[test]
fn exact_collection_filters_keep_matching_tracks_and_open_pitches_together() {
    let mut query = Query {
        instrument: Some(Instrument::Guitar),
        string_count: Some(7),
        tuning: Some([35, 40, 45, 50, 55, 59, 64].map(Pitch).to_vec()),
        ..Query::default()
    };
    let (address, collection, index) = search_url(&query, None).unwrap();
    assert_eq!(address.path(), "/collections/seven-string-b-standard");
    let page = html::search(COLLECTION, &address, &query, collection, index).unwrap();
    assert_eq!(page.next, Some(Cursor::Offset(2)));
    let item = &page.items[0];
    let tracks = item.tracks.as_ref().unwrap();
    assert_eq!(item.matching_tracks, [0, 1]);
    assert_eq!((tracks[0].source_index, tracks[1].source_index), (1, 3));
    assert_eq!(tracks[0].metadata.name.as_deref(), Some("Echo Guitar"));
    assert_eq!(tracks[0].metadata.tuning, query.tuning);
    assert_eq!(tracks[0].capo, Some(0));
    query.instrument = Some(Instrument::Bass);
    assert!(search_url(&query, None).is_err());
    query.instrument = Some(Instrument::Guitar);
    query.string_count = Some(6);
    query.tuning = Some([38, 45, 50, 55, 59, 64].map(Pitch).to_vec());
    assert_eq!(
        search_url(&query, None).unwrap().0.path(),
        "/collections/drop-d"
    );
    query.tuning = Some([33, 40, 45, 50, 55, 59].map(Pitch).to_vec());
    assert!(search_url(&query, None).is_err());
}

#[test]
fn song_versions_require_a_selection_and_download_links_require_page_identity() {
    let Link::Song(song) =
        recognize("https://guitarprotabs.org/songs/cedar-clock/atlas-waltz").unwrap()
    else {
        panic!("not a song");
    };
    let source = std::str::from_utf8(FIXTURE)
        .unwrap()
        .replace("matching-tabs", "available-versions");
    let choices = html::versions(source.as_bytes(), &song).unwrap();
    assert_eq!(choices.len(), 2);
    let tab = &choices[0].arrangement;
    let page = |href: &str, actions| {
        format!(
            r#"<main id="main-content"><div data-testid="{actions}"><a href="{href}">Download .gp5</a></div></main>"#
        )
    };
    let candidate = page("/tabs/cedar-clock/atlas-waltz-901/download", "tab-actions");
    assert_eq!(
        html::download(candidate.as_bytes(), tab)
            .unwrap()
            .unwrap()
            .path(),
        "/tabs/cedar-clock/atlas-waltz-901/download"
    );
    for candidate in [
        page(
            "https://unrelated.example/tabs/cedar-clock/atlas-waltz-901/download",
            "tab-actions",
        ),
        page("/tabs/cedar-clock/atlas-waltz-902/download", "tab-actions"),
        page(
            "/tabs/cedar-clock/atlas-waltz-901/download",
            "other-actions",
        ),
        page("/go/file", "tab-actions"),
    ] {
        assert!(html::download(candidate.as_bytes(), tab).unwrap().is_none());
    }
}

#[test]
fn cancelled_provider_operations_stop_before_request() {
    let cancelled = AtomicBool::new(true);
    let query = Query {
        pattern: "Cedar Clock".into(),
        ..Query::default()
    };
    assert!(matches!(
        GuitarProTabs.search(&query, None, &cancelled),
        Err(Error::Cancelled)
    ));
    let link = recognize("https://guitarprotabs.org/songs/cedar-clock/atlas-waltz").unwrap();
    assert!(matches!(versions(link, &cancelled), Err(Error::Cancelled)));
}
