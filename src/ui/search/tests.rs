use super::*;
use fretforge::import::{
    catalog::{Page, ResultItem, Track},
    providers::{ImportAvailability, TrackMetadata},
};

pub(in crate::ui) fn item(provider: SourceId, source_id: &str) -> ResultItem {
    ResultItem {
        provider,
        source_id: source_id.into(),
        revision: None,
        title: Some("Catalog Study".into()),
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
    }
}

pub(super) fn track(source_index: usize, strings: usize) -> Track {
    Track {
        metadata: TrackMetadata {
            part_id: None,
            name: Some(format!("Track {source_index}")),
            instrument: Some("Guitar".into()),
            midi_program: Some(24),
            percussion: Some(false),
            tuning: None,
            string_count: Some(strings),
        },
        instrument: Some(Instrument::Guitar),
        source_index,
        tuning_name: None,
        difficulty: None,
        rating: None,
        capo: None,
        views: None,
        source_url: None,
    }
}

#[test]
fn presets_and_custom_tunings_preserve_native_string_order() {
    for (profile, strings, lower, upper) in [
        (InstrumentPreset::Guitar6, 6, 40, 64),
        (InstrumentPreset::Guitar7, 7, 35, 64),
        (InstrumentPreset::Guitar8, 8, 30, 64),
    ] {
        let prefs = Preferences {
            instrument: Some(Instrument::Guitar),
            tuning: TuningFilter::Preset(profile, 0),
            ..Preferences::default()
        };
        let query = prefs.query("  Catalog Study  ").unwrap();
        assert_eq!(query.pattern, "Catalog Study");
        assert_eq!(query.instrument, Some(Instrument::Guitar));
        let pitches = query.tuning.unwrap();
        assert_eq!(pitches.len(), strings);
        assert_eq!(
            (pitches[0], pitches[strings - 1]),
            (Pitch(lower), Pitch(upper))
        );
    }
    let mut prefs = Preferences {
        tuning: TuningFilter::Custom,
        custom_tuning: "E2, 45 G4 E4".into(),
        ..Preferences::default()
    };
    assert_eq!(
        prefs.query("").unwrap().tuning,
        Some(vec![Pitch(40), Pitch(45), Pitch(67), Pitch(64)])
    );
    prefs.custom_tuning = "invalid".into();
    assert!(prefs.query("").is_err());
}

#[test]
fn provider_filter_and_preferences_are_local() {
    let coordinator = Coordinator::default();
    let mut prefs = Preferences {
        provider: Some("guitar-pro-tabs".into()),
        instrument: Some(Instrument::Guitar),
        tuning: TuningFilter::Preset(InstrumentPreset::Guitar7, 3),
        ..Preferences::default()
    };
    let encoded = serde_json::to_string(&prefs).unwrap();
    let decoded: Preferences = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded.sources(&coordinator), [SourceId::GuitarProTabs]);
    // A website that is no longer offered falls back to every website.
    prefs.provider = Some("songsterr".into());
    assert_eq!(prefs.sources(&coordinator), [SourceId::GuitarProTabs]);
    assert_eq!(decoded.query("").unwrap().tuning.unwrap()[0], Pitch(33));
    // Settings saved by earlier versions still load, without the filters that are gone.
    let old = r#"{"instrument":"Guitar","strings":7,"difficulty":"Hard","order":"LatestRevision",
        "table":{"visible":[true],"widths":[60.0],"sort":"Difficulty","descending":true}}"#;
    let old: Preferences = serde_json::from_str(old).unwrap();
    let query = old.query("").unwrap();
    assert_eq!(query.instrument, Some(Instrument::Guitar));
    assert!(query.string_count.is_none() && query.difficulty.is_none());
    prefs.clear_filters();
    assert_eq!(prefs.query("").unwrap().instrument, None);
    assert!(!prefs.filtered());
}

#[test]
fn stale_provider_events_do_not_replace_active_rows() {
    let mut search = Search::default();
    let mut prefs = Preferences::default();
    search.submit(&prefs);
    let old = search.generation.unwrap();
    search.pattern = "Current query".into();
    search.submit(&prefs);
    let new = search.generation.unwrap();
    assert_ne!(old, new);
    let outcome = |generation, id| {
        Event::Completed(
            generation,
            catalog::ProviderResult {
                provider: SourceId::GuitarProTabs,
                result: Ok(Page {
                    items: vec![item(SourceId::GuitarProTabs, id)],
                    next: None,
                }),
            },
        )
    };
    search.accept_event(outcome(old, "old"));
    assert!(search.rows.is_empty());
    search.accept_event(outcome(new, "current"));
    assert_eq!(search.rows.len(), 1);
    search.cancel();
    search.accept_event(outcome(new, "late"));
    assert_eq!(search.rows.len(), 1);
    assert!(search.cancelled);
    // Merely opening the window or editing its preferences does not schedule a request.
    search.open();
    prefs.instrument = Some(Instrument::Guitar);
    assert!(!search.coordinator.busy());
}

#[test]
fn results_have_safe_links_and_no_unverified_retrieval_action() {
    let mut item = item(SourceId::GuitarProTabs, "42");
    let safe = url::Url::parse("https://guitarprotabs.org/tabs/cedar-clock/study-42").unwrap();
    item.source_url = Some(safe.clone());
    assert_eq!(item.external_url(item.source_url.as_ref()), Some(&safe));
    for address in [
        "https://localhost/song",
        "http://guitarprotabs.org/tabs/cedar-clock/study-42",
        "https://guitarprotabs.org.example.org/tabs/cedar-clock/study-42",
    ] {
        let url = url::Url::parse(address).unwrap();
        assert!(item.external_url(Some(&url)).is_none());
    }
    // A website that is only planned has no adapter, whatever its result claims.
    item.provider = SourceId::UltimateGuitar;
    item.import = ImportAvailability::LiveScore;
    assert!(!Coordinator::default().can_retrieve(&item));
}

#[test]
fn search_open_and_close_leave_project_and_transport_intact() {
    use crate::ui::{FretForge, projects::Transition};
    use fretforge::{music::Song, project::Project};

    let mut app = FretForge::default();
    let ctx = Context::default();
    super::super::design::initialize(&ctx, crate::ui::preferences::Theme::Dark, true);
    let project = Project::new(Song::blank());
    let project_id = project.id;
    app.request_transition(Transition::Derived(Box::new(project), None), &ctx);
    let now = std::time::Instant::now();
    app.session.playback.seek(480, now);
    app.session
        .playback
        .set_bounds((Some(480), Some(960)), true, now);
    let position = app.session.playback.position(now).unwrap().tick;
    app.catalog_search.open();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        assert!(
            app.catalog_search
                .show(ctx, &mut app.preferences.search)
                .is_none()
        );
    });
    app.catalog_search.close();
    assert_eq!(app.project().map(|project| project.id), Some(project_id));
    assert!(app.dirty());
    assert_eq!(app.session.playback.position(now).unwrap().tick, position);
    assert_eq!(app.session.playback.bounds, (Some(480), Some(960)));
}

#[test]
fn enter_keeps_catalog_query_focused_for_the_next_typing_pass() {
    let ctx = Context::default();
    super::super::design::initialize(&ctx, crate::ui::preferences::Theme::Dark, true);
    let mut search = Search::with_coordinator(Coordinator::with_providers([]));
    let mut prefs = Preferences::default();
    search.open();
    let mut draw = |events| {
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                search.show(ctx, &mut prefs);
            },
        );
    };
    draw(vec![]);
    draw(vec![egui::Event::Text("clean".into())]);
    let focus = ctx.memory(|memory| memory.focused());
    assert!(focus.is_some());
    draw(vec![egui::Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    assert_eq!(ctx.memory(|memory| memory.focused()), focus);
    draw(vec![egui::Event::Text(" tone".into())]);
    assert_eq!(search.pattern, "clean tone");
}

#[test]
fn escape_closes_an_open_list_first_and_then_the_window() {
    let ctx = Context::default();
    super::super::design::initialize(&ctx, super::super::preferences::Theme::Dark, true);
    let mut search = Search::default();
    let mut prefs = Preferences::default();
    let list = egui::Id::new("test list");
    let mut frame = |search: &mut Search, open_list: bool, escape: bool| {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };
        if escape {
            input.events.push(egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
        }
        let _ = ctx.run(input, |ctx| {
            super::super::design::focus::update(ctx);
            if open_list {
                egui::Popup::open_id(ctx, list);
            }
            // The list closes on Escape before the window is shown.
            egui::Popup::new(
                list,
                ctx.clone(),
                egui::Pos2::new(40.0, 40.0),
                egui::LayerId::background(),
            )
            .open_memory(None)
            .show(|ui| ui.label("List"));
            search.show(ctx, &mut prefs);
        });
    };
    search.open();
    frame(&mut search, false, false);
    frame(&mut search, true, false);
    frame(&mut search, false, false);
    frame(&mut search, false, true);
    assert!(search.is_open());
    frame(&mut search, false, false);
    frame(&mut search, false, true);
    assert!(!search.is_open());
}
