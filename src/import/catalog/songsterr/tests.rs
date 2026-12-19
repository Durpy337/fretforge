use super::*;

const FIXTURE: &[u8] = br#"{
  "records": [
    {"songId":741, "artistId":6, "artist":"The FretForge Ensemble", "title":"Catalog Study",
     "hasChords":true, "hasPlayer":true, "revisionId":37, "defaultTrack":1, "popularTrack":2,
     "totalViews":126, "favoritesCount":12, "futureField":{"sourceUrl":"http://localhost/private"},
     "tracks":[
       {"instrumentId":24, "instrument":"Nylon Guitar", "name":"Standard guitar", "views":21,
        "tuning":[64,59,55,50,45,40], "difficulty":2},
       {"instrumentId":29, "instrument":"Overdriven Guitar", "name":"Low rhythm", "views":30,
        "tuning":[64,59,55,50,45,38], "difficulty":4},
       {"instrumentId":30, "instrument":"Distortion Guitar", "views":36,
        "tuning":[64,59,55,50,45,40,35], "difficulty":6},
       {"instrumentId":27, "instrument":"Electric Guitar", "views":12,
        "tuning":[64,59,55,50,45,40,33], "difficulty":8},
       {"instrumentId":25, "instrument":"Steel Guitar", "views":9,
        "tuning":[64,59,55,50,45,40,35,30]},
       {"instrumentId":34, "instrument":"Pick Bass", "views":10,
        "tuning":[43,38,33,28], "difficulty":4},
       {"instrumentId":33, "instrument":"Finger Bass", "views":8,
        "tuning":[43,38,33,28,23]},
       {"instrumentId":1024, "instrument":"Drums", "views":7, "difficulty":7},
       {"instrumentId":26, "instrument":"Jazz Guitar", "views":4, "tuning":[64,67,40,-2],
        "difficulty":99},
       {"instrumentId":0, "instrument":"Piano", "views":5}
     ]},
    {"songId":742, "artistId":6, "artist":"FretForge Ensemble", "title":"Chords",
     "hasChords":true, "hasPlayer":false, "defaultTrack":-1, "popularTrack":29, "tracks":[]},
    {"songId":743, "artistId":6, "artist":"FretForge Ensemble", "title":"Unindexed",
     "hasChords":false, "hasPlayer":true, "defaultTrack":22, "popularTrack":-1,
     "tracks":[{"instrumentId":2048, "instrument":"Unknown", "tuning":[1,40000]}]}
  ]
}"#;

#[test]
fn query_is_encoded_and_uses_documented_parameters() {
    let query = Query {
        pattern: "  R&B #1 + Björk/?  ".into(),
        instrument: Some(Instrument::Guitar),
        tuning: Some(vec![
            Pitch(38),
            Pitch(45),
            Pitch(50),
            Pitch(55),
            Pitch(59),
            Pitch(64),
        ]),
        difficulty: Some(Difficulty::Intermediate),
        order: Order::LatestRevision,
        page_size: 250,
        ..Query::default()
    };
    let (url, offset, size) = request_url(&query, Some(&Cursor::Offset(9900))).unwrap();
    let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
    assert_eq!((offset, size), (9900, 99));
    assert_eq!(url.path(), "/api/search");
    assert_eq!(params["pattern"], "R&B #1 + Björk/?");
    assert!(url.as_str().contains("R%26B+%231+%2B+Bj%C3%B6rk%2F%3F"));
    assert_eq!(params["inst"], "guitar");
    assert_eq!(params["tuning"], "64,59,55,50,45,38");
    assert_eq!(params["difficulty"], "1");
    assert_eq!(params["latest"], "true");
    assert_eq!(params["stats"], "true");
    assert_eq!(params["from"], "9900");
    assert_eq!(params["size"], "99");
    assert!(request_url(&query, Some(&Cursor::Offset(9999))).is_err());
    assert!(
        request_url(
            &Query {
                pattern: "a".repeat(251),
                ..Query::default()
            },
            None
        )
        .is_err()
    );
    assert!(
        request_url(
            &Query {
                page_size: 251,
                ..Query::default()
            },
            None
        )
        .is_err()
    );
    let url = request_url(&Query::default(), None).unwrap().0;
    assert!(
        !url.query_pairs()
            .any(|(key, _)| key == "pattern" || key == "latest")
    );
}

#[test]
fn normalizes_octaves_physical_order_and_multiple_tunings() {
    let page = parse_page(FIXTURE, &Query::default(), 0, 10).unwrap();
    let song = &page.items[0];
    let tracks = song.tracks.as_ref().unwrap();
    let names: Vec<_> = tracks.iter().map(|track| track.tuning_name).collect();
    assert_eq!(
        names,
        [
            Some("E standard"),
            Some("Drop D"),
            Some("B standard"),
            Some("Drop A"),
            Some("F-sharp standard"),
            Some("E standard"),
            Some("B standard"),
            None,
            None,
            None,
        ]
    );
    assert_eq!(tracks[2].metadata.string_count, Some(7));
    assert_eq!(tracks[4].metadata.string_count, Some(8));
    assert_eq!(
        tracks[4].metadata.tuning.as_ref().unwrap()[0].to_string(),
        "F#1"
    );
    assert_eq!(
        tracks[3].metadata.tuning.as_ref().unwrap()[0].to_string(),
        "A1"
    );
    assert_eq!(
        tracks[5].metadata.tuning.as_ref().unwrap()[0].to_string(),
        "E1"
    );
    assert_eq!(
        tracks[8].metadata.tuning,
        Some(vec![Pitch(-2), Pitch(40), Pitch(67), Pitch(64)])
    );
    assert_eq!(tracks[8].rating, None);
    assert_eq!(tracks[7].instrument, Some(Instrument::Drums));
    assert_eq!(tracks[7].metadata.percussion, Some(true));
    assert_eq!(tracks[7].metadata.midi_program, None);
    assert_eq!(tracks[9].instrument, Some(Instrument::Other));
    assert_eq!(tracks[9].metadata.midi_program, Some(0));
    assert_eq!((song.views, song.favorites), (Some(126), Some(12)));
    assert_eq!(song.arrangement_author, None);
    assert!(song.duration_ms.is_none() && song.recording.is_none() && song.format.is_none());
    assert_eq!(song.import, ImportAvailability::Unavailable);
    assert_eq!(song.supported_retrieval(), None);
}

#[test]
fn links_keep_revision_track_identity_and_ignore_untrusted_fields() {
    let page = parse_page(FIXTURE, &Query::default(), 0, 10).unwrap();
    let song = &page.items[0];
    assert_eq!(
        song.source_url.as_ref().unwrap().as_str(),
        "https://www.songsterr.com/a/wsa/fretforge-ensemble-catalog-study-tab-s741"
    );
    assert_eq!(song.default_track, Some(1));
    assert_eq!(song.popular_track, Some(2));
    let track = &song.tracks.as_ref().unwrap()[1];
    let link =
        crate::import::providers::songsterr_link(track.source_url.as_ref().unwrap().as_str())
            .unwrap();
    assert_eq!(
        (link.song_id, link.track_index, link.revision_id),
        (741, Some(1), Some(37))
    );
    assert_eq!(track.source_index, 1);
    assert_eq!(track.metadata.part_id, None);
    let chords = &page.items[1];
    assert!(
        chords
            .source_url
            .as_ref()
            .unwrap()
            .path()
            .ends_with("-chords-s742")
    );
    assert_eq!(chords.default_track, None);
    assert_eq!(chords.popular_track, None);
    assert!(chords.matching_tracks.is_empty());
    let unknown = &page.items[2];
    assert_eq!(unknown.default_track, None);
    assert_eq!(unknown.revision, None);
    let track = &unknown.tracks.as_ref().unwrap()[0];
    assert!(
        track
            .source_url
            .as_ref()
            .unwrap()
            .path()
            .ends_with("-tab-s743t0")
    );
    assert!(track.metadata.tuning.is_none() && track.instrument.is_none());
}

#[test]
fn filters_combine_on_one_track_and_do_not_change_pagination() {
    let mut query = Query {
        instrument: Some(Instrument::Guitar),
        string_count: Some(7),
        difficulty: Some(Difficulty::Hard),
        page_size: 3,
        ..Query::default()
    };
    let page = parse_page(FIXTURE, &query, 3, 3).unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].tracks.as_ref().unwrap().len(), 10);
    assert_eq!(page.items[0].matching_tracks, [2, 3]);
    assert_eq!(page.items[0].default_track, None);
    assert_eq!(page.next, Some(Cursor::Offset(6)));
    query.difficulty = Some(Difficulty::Intermediate);
    let page = parse_page(FIXTURE, &query, 3, 3).unwrap();
    assert!(page.items.is_empty());
    assert_eq!(page.next, Some(Cursor::Offset(6)));
    let no_results = parse_page(br#"{"records":[]}"#, &query, 3, 3).unwrap();
    assert_eq!(no_results.next, None);
}

#[test]
fn malformed_bodies_duplicates_and_record_limits_are_distinct() {
    let query = Query::default();
    assert!(matches!(
        parse_page(b"<html>", &query, 0, 10),
        Err(Error::InvalidResponse(_))
    ));
    assert!(matches!(
        parse_page(br#"{"notRecords":[]}"#, &query, 0, 10),
        Err(Error::InvalidResponse(_))
    ));
    assert!(matches!(
        parse_page(FIXTURE, &query, 0, 2),
        Err(Error::InvalidResponse(_))
    ));
    assert!(matches!(
        parse_page(&vec![b' '; online::CATALOG_LIMIT + 1], &query, 0, 10),
        Err(Error::Network(online::Error::TooLarge))
    ));
    let mut value: serde_json::Value = serde_json::from_slice(FIXTURE).unwrap();
    let records = value["records"].as_array_mut().unwrap();
    records[1]["songId"] = serde_json::json!(741);
    records[1]["revisionId"] = serde_json::json!(37);
    records[2]["songId"] = serde_json::json!(-1);
    let data = serde_json::to_vec(&value).unwrap();
    let page = parse_page(&data, &query, 0, 3).unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.next, Some(Cursor::Offset(3)));
    assert_eq!(parse_page(&data, &query, 9996, 3).unwrap().next, None);
}

#[test]
fn different_indexed_revisions_keep_independent_links() {
    let mut fixture: serde_json::Value = serde_json::from_slice(FIXTURE).unwrap();
    let records = fixture["records"].as_array_mut().unwrap();
    let mut another = records[0].clone();
    another["revisionId"] = serde_json::json!(38);
    records.push(another);
    let bytes = serde_json::to_vec(&fixture).unwrap();
    let result = parse_page(&bytes, &Query::default(), 0, 10).unwrap();
    let revisions: Vec<_> = result
        .items
        .iter()
        .filter(|item| item.source_id == "741")
        .map(|item| {
            item.tracks.as_ref().unwrap()[0]
                .source_url
                .as_ref()
                .unwrap()
                .path()
        })
        .collect();
    assert_eq!(revisions.len(), 2);
    assert!(revisions[0].ends_with("t0/r37"));
    assert!(revisions[1].ends_with("t0/r38"));
}

#[test]
fn pacing_and_retry_after_apply_without_automatic_requests() {
    let now = Instant::now();
    let mut pacing = Pacing::default();
    assert!(pacing.begin(now).is_ok());
    assert!(matches!(
        pacing.begin(now),
        Err(Error::RateLimited {
            retry_after_seconds: Some(1)
        })
    ));
    pacing.retry = Some((now, Duration::from_secs(15)));
    assert!(matches!(
        pacing.begin(now + Duration::from_secs(3)),
        Err(Error::RateLimited {
            retry_after_seconds: Some(12)
        })
    ));
    assert!(pacing.begin(now + Duration::from_secs(15)).is_ok());
}
