use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use fretforge::import::{
    catalog::{Batch, Coordinator, Cursor, Error, Event, Page, Provider, Query, ResultItem},
    online,
    providers::ImportAvailability,
    sources::{Capability, SourceId},
};

struct TestProvider<F>(SourceId, F);

impl<F> Provider for TestProvider<F>
where
    F: Fn(&Query, Option<&Cursor>, &AtomicBool) -> Result<Page, Error> + Send + Sync,
{
    fn id(&self) -> SourceId {
        self.0
    }

    fn search(
        &self,
        query: &Query,
        cursor: Option<&Cursor>,
        cancel: &AtomicBool,
    ) -> Result<Page, Error> {
        (self.1)(query, cursor, cancel)
    }
}

fn provider(
    id: SourceId,
    f: impl Fn(&Query, Option<&Cursor>, &AtomicBool) -> Result<Page, Error> + Send + Sync + 'static,
) -> Arc<dyn Provider> {
    Arc::new(TestProvider(id, f))
}

fn page(provider: SourceId, ids: &[&str], next: Option<Cursor>) -> Page {
    Page {
        next,
        items: ids
            .iter()
            .map(|&id| ResultItem {
                provider,
                source_id: id.into(),
                revision: None,
                title: None,
                artist: None,
                arrangement_author: None,
                tracks: None,
                instrument_families: Vec::new(),
                matching_tracks: Vec::new(),
                default_track: None,
                popular_track: None,
                views: None,
                favorites: None,
                downloads: None,
                duration_ms: None,
                recording: None,
                source_url: None,
                format: None,
                import: ImportAvailability::Unavailable,
            })
            .collect(),
    }
}

fn await_batch(search: &mut Coordinator) -> Batch {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Some(batch) = search.poll() {
            return batch;
        }
        thread::sleep(Duration::from_millis(1));
    }
    panic!("catalog worker did not deliver a batch in time");
}

#[test]
fn registry_enables_metadata_search_independently_of_score_retrieval() {
    let coordinator = Coordinator::default();
    assert_eq!(
        coordinator.available().collect::<Vec<_>>(),
        [SourceId::Songsterr, SourceId::GuitarProTabs]
    );
    for capability in [
        Capability::CatalogSearch,
        Capability::ResultMetadata,
        Capability::ExternalNavigation,
    ] {
        assert!(SourceId::Songsterr.supports(capability));
    }
    for capability in [
        Capability::StructuredScoreRetrieval,
        Capability::DirectFileRetrieval,
        Capability::RecordingMetadata,
    ] {
        assert!(!SourceId::Songsterr.supports(capability));
    }
    assert!(!SourceId::UltimateGuitar.supports(Capability::CatalogSearch));
    assert!(SourceId::DirectMusicUrl.supports(Capability::DirectFileRetrieval));
}

#[test]
fn blocked_or_changed_songsterr_catalog_leaves_other_provider_and_local_handoff_usable() {
    use fretforge::import::{songsterr::BrowserMetadata, workflow::Candidate};

    let songsterr = SourceId::Songsterr;
    let other = SourceId::UltimateGuitar;
    for blocked in [true, false] {
        let mut search = Coordinator::with_providers([
            provider(songsterr, move |_, _, _| {
                Err(if blocked {
                    Error::Network(online::Error::Status(403))
                } else {
                    Error::InvalidResponse("Songsterr catalog response structure changed.")
                })
            }),
            provider(other, move |_, _, _| {
                Ok(page(other, &["original fixture"], None))
            }),
        ]);
        search.start(Query::default(), &[songsterr, other]).unwrap();
        let batch = await_batch(&mut search);
        let songsterr_error = batch.providers[0].result.as_ref().unwrap_err();
        if blocked {
            assert!(matches!(
                songsterr_error,
                Error::Network(online::Error::Status(403))
            ));
        } else {
            assert!(matches!(songsterr_error, Error::InvalidResponse(_)));
        }
        assert_eq!(
            batch.providers[1].result.as_ref().unwrap().items[0].provider,
            other
        );
        let metadata = BrowserMetadata::parse(include_bytes!(
            "fixtures/lantern-circuit-browser-metadata.json"
        ))
        .unwrap();
        let candidate = Candidate::from_songsterr_json_with_metadata(
            include_bytes!("fixtures/lantern-circuit.songsterr.json"),
            Some(&metadata),
        )
        .unwrap();
        assert_eq!(candidate.project().song.title, "Lantern Circuit");
    }
}

#[test]
fn partial_errors_keep_other_providers_and_retry_only_failed_pages() {
    let a = SourceId::Songsterr;
    let b = SourceId::UltimateGuitar;
    let calls = Arc::new(AtomicUsize::new(0));
    let attempts = Arc::clone(&calls);
    let mut search = Coordinator::with_providers([
        provider(a, move |_, _, _| {
            if attempts.fetch_add(1, Ordering::Relaxed) == 0 {
                Err(Error::Network(online::Error::Connection))
            } else {
                Ok(page(a, &["same-id"], None))
            }
        }),
        provider(b, move |_, _, _| Ok(page(b, &["same-id"], None))),
    ]);
    let generation = search
        .start(Query::default(), &[a, b, b, SourceId::Gtptabs])
        .unwrap();
    let response = await_batch(&mut search);
    assert_eq!(response.generation, generation);
    assert_eq!(response.providers.len(), 3);
    assert!(matches!(
        response.providers[0].result,
        Err(Error::Network(online::Error::Connection))
    ));
    assert_eq!(
        response.providers[1].result.as_ref().unwrap().items.len(),
        1
    );
    assert!(matches!(
        response.providers[2].result,
        Err(Error::Unavailable)
    ));
    assert!(search.retry_failed(generation));
    let response = await_batch(&mut search);
    assert_eq!(response.providers.len(), 1);
    assert_eq!(
        response.providers[0].result.as_ref().unwrap().items[0].provider,
        a
    );
    assert_eq!(calls.load(Ordering::Relaxed), 2);
}

#[test]
fn pagination_resolves_each_provider_cursor_and_deduplicates_across_pages() {
    let a = SourceId::Songsterr;
    let b = SourceId::UltimateGuitar;
    let mut search = Coordinator::with_providers([
        provider(a, move |_, cursor, _| {
            Ok(match cursor {
                None => page(a, &["shared", "shared"], Some(Cursor::Offset(2))),
                Some(Cursor::Offset(2)) => page(a, &["shared", "new"], Some(Cursor::Offset(2))),
                _ => panic!("wrong cursor for A"),
            })
        }),
        provider(b, move |_, cursor, _| {
            Ok(match cursor {
                None => page(b, &["shared"], Some(Cursor::Token("next".into()))),
                Some(Cursor::Token(token)) if token == "next" => page(b, &["next"], None),
                _ => panic!("wrong cursor for B"),
            })
        }),
    ]);
    let generation = search.start(Query::default(), &[a, b]).unwrap();
    let first = await_batch(&mut search);
    assert_eq!(first.providers[0].result.as_ref().unwrap().items.len(), 1);
    assert_eq!(first.providers[1].result.as_ref().unwrap().items.len(), 1);
    assert!(search.next_page(generation));
    let second = await_batch(&mut search);
    assert_eq!(
        second.providers[0].result.as_ref().unwrap().items[0].source_id,
        "new"
    );
    assert_eq!(
        second.providers[1].result.as_ref().unwrap().items[0].source_id,
        "next"
    );
    assert!(!search.next_page(generation));
}

#[test]
fn newer_generation_and_cancel_discard_obsolete_results() {
    let source = SourceId::Songsterr;
    let (entered, seen) = mpsc::channel();
    let (resume, blocked) = mpsc::channel();
    let blocked = std::sync::Mutex::new(blocked);
    let mut search = Coordinator::with_providers([provider(source, move |query, _, cancel| {
        if query.pattern == "obsolete" || query.pattern == "cancel me" {
            entered.send(()).unwrap();
            blocked
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(3))
                .unwrap();
            assert!(cancel.load(Ordering::Relaxed));
        }
        Ok(page(source, &[&query.pattern], None))
    })]);
    let query = |pattern: &str| Query {
        pattern: pattern.into(),
        ..Query::default()
    };
    let old = search.start(query("obsolete"), &[source]).unwrap();
    assert!(search.poll().is_none());
    seen.recv_timeout(Duration::from_secs(3)).unwrap();
    let new = search.start(query("current"), &[source]).unwrap();
    assert_ne!(old, new);
    assert!(search.poll().is_none());
    resume.send(()).unwrap();
    let batch = await_batch(&mut search);
    assert_eq!(batch.generation, new);
    assert_eq!(
        batch.providers[0].result.as_ref().unwrap().items[0].source_id,
        "current"
    );
    assert!(!search.next_page(old));

    let cancelled = search.start(query("cancel me"), &[source]).unwrap();
    assert!(search.poll().is_none());
    seen.recv_timeout(Duration::from_secs(3)).unwrap();
    search.cancel();
    assert!(search.busy());
    resume.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while search.busy() && Instant::now() < deadline {
        assert!(search.poll().is_none());
        thread::sleep(Duration::from_millis(1));
    }
    assert!(!search.busy() && !search.next_page(cancelled));
}

#[test]
fn cache_is_bounded_and_only_successful_pages_are_reused() {
    let source = SourceId::Songsterr;
    let calls = Arc::new(AtomicUsize::new(0));
    let counts = Arc::clone(&calls);
    let mut search = Coordinator::with_providers([provider(source, move |query, _, _| {
        counts.fetch_add(1, Ordering::Relaxed);
        Ok(page(source, &[&query.pattern], None))
    })]);
    let mut run = |pattern: String| {
        search
            .start(
                Query {
                    pattern,
                    ..Query::default()
                },
                &[source],
            )
            .unwrap();
        assert_eq!(
            await_batch(&mut search).providers[0]
                .result
                .as_ref()
                .unwrap()
                .items
                .len(),
            1
        );
    };
    for key in 0..9 {
        run(key.to_string());
    }
    run("8".into());
    assert_eq!(calls.load(Ordering::Relaxed), 9);
    run("0".into());
    assert_eq!(calls.load(Ordering::Relaxed), 10);
}

#[test]
fn first_provider_is_published_before_the_next_finishes() {
    let a = SourceId::Songsterr;
    let b = SourceId::UltimateGuitar;
    let (resume, blocked) = mpsc::channel();
    let blocked = std::sync::Mutex::new(blocked);
    let mut search = Coordinator::with_providers([
        provider(a, move |_, cursor, _| {
            Ok(page(
                a,
                &["a"],
                cursor.is_none().then_some(Cursor::Offset(1)),
            ))
        }),
        provider(b, move |_, _, _| {
            blocked
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(3))
                .unwrap();
            Err(Error::Network(online::Error::Connection))
        }),
    ]);
    let generation = search.start(Query::default(), &[a, b]).unwrap();
    assert!(
        matches!(search.poll_event(), Some(Event::Searching(g, source)) if g == generation && source == a)
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    let first = loop {
        assert!(Instant::now() < deadline);
        if let Some(event) = search.poll_event() {
            break event;
        }
        thread::sleep(Duration::from_millis(1));
    };
    assert!(
        matches!(first, Event::Completed(g, outcome) if g == generation && outcome.provider == a && outcome.result.is_ok())
    );
    assert!(
        matches!(search.poll_event(), Some(Event::Searching(g, source)) if g == generation && source == b)
    );
    assert!(search.poll_event().is_none());
    resume.send(()).unwrap();
    let remainder = await_batch(&mut search);
    assert_eq!(remainder.providers.len(), 1);
    assert!(remainder.providers[0].result.is_err());
    assert!(search.next_for(generation, a));
    assert_eq!(await_batch(&mut search).providers[0].provider, a);
}

#[test]
fn deduplication_preserves_distinct_revisions_of_one_song() {
    let source = SourceId::Songsterr;
    let mut search = Coordinator::with_providers([provider(source, move |_, cursor, _| {
        let mut page = if cursor.is_none() {
            page(source, &["same", "same", "same"], Some(Cursor::Offset(3)))
        } else {
            page(source, &["same", "same"], None)
        };
        let revisions = if cursor.is_none() {
            &["17", "17", "18"][..]
        } else {
            &["18", "19"][..]
        };
        for (item, revision) in page.items.iter_mut().zip(revisions) {
            item.revision = Some((*revision).into());
        }
        Ok(page)
    })]);
    let generation = search.start(Query::default(), &[source]).unwrap();
    let first = await_batch(&mut search);
    assert_eq!(first.providers[0].result.as_ref().unwrap().items.len(), 2);
    assert!(search.next_for(generation, source));
    let next = await_batch(&mut search);
    let items = &next.providers[0].result.as_ref().unwrap().items;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].revision.as_deref(), Some("19"));
}

#[test]
fn a_pending_catalog_request_preserves_project_and_sample_clock()
-> Result<(), Box<dyn std::error::Error>> {
    use fretforge::{
        audio::{
            bank::{self, Preset},
            sequence::Sequence,
            synth::{Command, Renderer, TrackMix},
        },
        project::Project,
    };

    let project = Project::from_bytes(include_bytes!("../assets/copper-switchyard.ffsong"))?;
    let original = serde_json::to_value(&project.song)?;
    let mix: Vec<_> = project
        .song
        .tracks
        .iter()
        .map(|track| TrackMix {
            mixer: (&track.mixer).into(),
            preset: Preset::for_track(track, 27),
        })
        .collect();
    let sequence = Arc::new(Sequence::new(&project.song)?);
    let bank = bank::load(None)?;
    let renderer = || Renderer::new(Arc::clone(&sequence), bank.clone(), 48_000, &mix, 0.65);
    let mut during_search = renderer()?;
    let mut control = renderer()?;
    for renderer in [&mut during_search, &mut control] {
        renderer.command(Command::Play {
            seconds: 0.0,
            speed: 1.0,
            revision: 1,
        });
    }

    let source = SourceId::Songsterr;
    let (entered, seen) = mpsc::channel();
    let (resume, blocked) = mpsc::channel();
    let blocked = std::sync::Mutex::new(blocked);
    let mut search = Coordinator::with_providers([provider(source, move |_, _, _| {
        entered.send(()).unwrap();
        blocked
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        Ok(page(source, &["metadata"], None))
    })]);
    search.start(Query::default(), &[source])?;
    assert!(search.poll().is_none());
    seen.recv_timeout(Duration::from_secs(3))?;

    let collect = |renderer: &mut Renderer| {
        let mut frames = Vec::new();
        renderer.render(12_000, |left, right| frames.push((left, right)));
        frames
    };
    let actual = collect(&mut during_search);
    assert_eq!(actual, collect(&mut control));
    assert!(
        actual
            .iter()
            .any(|&(left, right)| left.abs() > 0.01 || right.abs() > 0.01)
    );
    assert!((during_search.position() - 0.25).abs() < 1e-9);
    assert_eq!(during_search.active(), control.active());
    assert_eq!(serde_json::to_value(&project.song)?, original);
    assert!(search.poll().is_none());
    resume.send(())?;
    assert_eq!(
        await_batch(&mut search).providers[0]
            .result
            .as_ref()
            .unwrap()
            .items
            .len(),
        1
    );
    Ok(())
}
