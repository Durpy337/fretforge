use eframe::egui::{Pos2, Rect, Vec2, pos2, vec2};
use fretforge::{
    engraving::Rhythm,
    music::{
        Articulation, Event, EventKind, Fingering, InstrumentPreset, Note, Pitch, Song, Track,
        Tuning,
    },
    project::Project,
    transport::Timeline,
};
use uuid::Uuid;

use super::{
    layout::{Hit, Layout, Mode, Options, Shows, Techniques, zoom},
    paint::Scene,
    score::TabScore,
    viewport::{Cache, follow_goal},
};

#[test]
fn the_staff_shares_columns_with_the_tablature() -> TestResult {
    let project = demo()?;
    let song = &project.song;
    let mut keyed = song.clone();
    for (index, measure) in keyed.measures.iter_mut().enumerate() {
        measure.key.sharps = [-7, -7, 0, 5][index % 4];
    }
    for track in &song.tracks {
        staff_shares_columns(song, track)?;
        staff_shares_columns(&keyed, track)?;
    }
    Ok(())
}

fn staff_shares_columns(song: &Song, track: &Track) -> TestResult {
    let score = TabScore::new(song, track, &Timeline::new(song)).ok_or("score")?;
    let make = |shows, mode| {
        let options = Options {
            shows,
            ..options(1200.0, mode)
        };
        Layout::new(&score, options, measure_text)
    };
    for mode in [Mode::Wrapped, Mode::Horizontal] {
        let tab = make(Shows::Tablature, mode);
        assert!(
            tab.measures
                .iter()
                .all(|measure| measure.notation.is_none())
        );
        assert!(
            tab.systems
                .iter()
                .all(|system| system.notes == system.staff)
        );
        for shows in [Shows::Both, Shows::Notation] {
            let layout = make(shows, mode);
            for (measure, data) in layout.measures.iter().zip(&score.measures) {
                let system = &layout.systems[measure.system];
                let staff = measure.notation.as_ref().ok_or("staff")?;
                let glyphs: usize = measure.columns.iter().map(|c| c.glyphs.len()).sum();
                assert_eq!(staff.heads.len(), glyphs);
                // Nothing leaves the measure or runs into the tablature below.
                assert!(system.top + system.notes - staff.above >= system.top);
                if shows == Shows::Both {
                    let bottom = system.notes + 4.0 * layout.metrics.staff_gap + staff.below;
                    assert!(bottom < system.staff);
                }
                for head in &staff.heads {
                    assert!(head.center.x > measure.lead && head.center.x < measure.width);
                    let at = pos2(
                        measure.x + head.center.x,
                        system.top + system.notes + head.center.y,
                    );
                    let column = &measure.columns[head.column];
                    let glyph = &column.glyphs[head.glyph];
                    let id = data.columns[head.column].events[glyph.event].notes[glyph.note].id;
                    assert!(
                        matches!(layout.hit(&score, at), Some(Hit::Note { id: hit, .. }) if hit == id)
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn keys_decide_signs_names_and_room() -> TestResult {
    let mut song = demo()?.song;
    let track = song.tracks[0].clone();
    let build = |song: &Song| TabScore::new(song, &track, &Timeline::new(song)).ok_or("score");
    let lead = |score: &TabScore, measure: usize| {
        let options = Options {
            shows: Shows::Both,
            ..options(1200.0, Mode::Horizontal)
        };
        Layout::new(score, options, measure_text).measures[measure].lead
    };
    let plain = build(&song)?;
    song.measures[1].key.sharps = -4;
    let keyed = build(&song)?;
    assert!(lead(&keyed, 1) > lead(&plain, 1));
    assert_eq!(keyed.measures[1].old_key, Some(Default::default()));
    assert_eq!(keyed.measures[2].old_key.map(|key| key.sharps), Some(-4));
    // Every sharp or flat of A flat major is in its signature.
    for note in keyed.measures[1]
        .columns
        .iter()
        .flat_map(|column| &column.events)
        .flat_map(|event| &event.notes)
    {
        let name = note.description.split(' ').next().unwrap_or_default();
        assert!(!name.contains('#') || note.sign.is_some(), "{name}");
    }
    let signs = |sharps, old: Option<i8>| {
        let key = |sharps| fretforge::notation::Key {
            sharps,
            minor: false,
        };
        let clef = fretforge::notation::Clef::GuitarTreble;
        super::staff::key_signs(clef, key(sharps), old.map(key))
    };
    assert_eq!(signs(2, Some(-3)), [(8, 1), (5, 1)]);
    assert_eq!(
        signs(0, Some(-2)),
        [(4, 0), (7, 0)],
        "naturals take it back"
    );
    assert!(signs(0, None).is_empty());
    Ok(())
}

#[test]
fn accidentals_are_written_once_in_a_measure() -> TestResult {
    let project = demo()?;
    let song = &project.song;
    let score = TabScore::new(song, &song.tracks[0], &Timeline::new(song)).ok_or("score")?;
    for measure in &score.measures {
        let mut altered = std::collections::HashMap::new();
        for note in measure
            .columns
            .iter()
            .flat_map(|column| &column.events)
            .flat_map(|event| &event.notes)
        {
            let step = note.step.ok_or("step")?;
            if note.tied {
                assert_eq!(note.sign, None);
            } else if let Some(sign) = note.sign {
                assert_ne!(altered.insert(step, sign), Some(sign));
            }
        }
    }
    Ok(())
}

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn demo() -> Result<Project, fretforge::project::ProjectError> {
    Project::from_bytes(include_bytes!(
        "../../../tests/fixtures/switchyard-study.ffsong"
    ))
}

fn options(width: f32, mode: Mode) -> Options {
    Options {
        width,
        zoom: 1.0,
        mode,
        shows: Shows::Tablature,
        writing: false,
        techniques: Techniques::Full,
        source_effects: true,
        rhythm: true,
        changes_only: false,
        font_size: 15.0,
        font_measurement: vec2(142.0, 16.0),
        pixels_per_point: 1.0,
    }
}
fn measure_text(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * size * 0.54
}

fn fixture(tuning: Tuning) -> Result<(Song, Track), Box<dyn std::error::Error>> {
    let mut track = demo()?.song.tracks.remove(0);
    let bottom = Fingering { string: 0, fret: 0 };
    let top = Fingering {
        string: (tuning.open_strings().len() - 1) as u32,
        fret: 12,
    };
    track.events.clear();
    track.articulation_spans.clear();
    track.events.push(Event {
        measure: 0,
        voice: 0,
        offset_ticks: 0,
        duration_ticks: 240,
        kind: EventKind::Chord(
            [bottom, top]
                .into_iter()
                .map(|fingering| {
                    Ok(Note {
                        spelling: None,
                        id: Uuid::new_v4(),
                        pitch: tuning.pitch_at(fingering)?,
                        fingering: Some(fingering),
                        velocity: 90,
                        tie_to: None,
                        articulations: Vec::new(),
                    })
                })
                .collect::<Result<Vec<_>, fretforge::music::TuningError>>()?,
        ),
    });
    track.instrument.tuning = Some(tuning);
    Ok((Song::blank(), track))
}

#[test]
fn orientation_open_and_multidigit_chords_for_guitar_bass_and_custom() -> TestResult {
    for (tuning, count) in [
        (InstrumentPreset::Guitar6.tuning(false), 6),
        (InstrumentPreset::Guitar7.tuning(false), 7),
        (InstrumentPreset::Guitar8.tuning(false), 8),
        (InstrumentPreset::Bass4.tuning(false), 4),
        (InstrumentPreset::Bass5.tuning(false), 5),
        (Tuning::new(vec![Pitch(35), Pitch(43), Pitch(48)], 24)?, 3),
    ] {
        let (song, track) = fixture(tuning)?;
        let score =
            TabScore::new(&song, &track, &Timeline::new(&song)).ok_or("expected tuned score")?;
        let layout = Layout::new(&score, options(550.0, Mode::Wrapped), measure_text);
        assert_eq!(score.strings.len(), count);
        let glyphs = &layout.measures[0].columns[0].glyphs;
        assert_eq!(glyphs[1].rect.center().y, 0.0);
        assert_eq!(
            glyphs[0].rect.center().y,
            (count - 1) as f32 * layout.metrics.gap
        );
        // One and two digits share a size.
        assert!((glyphs[1].rect.size() - glyphs[0].rect.size()).length() < 0.01);
        assert_eq!(glyphs[0].rect.center().x, glyphs[1].rect.center().x);
        assert_eq!(score.measures[0].columns[0].events[0].notes[0].label, "0");
    }
    let (song, track) = fixture(Tuning::new(vec![Pitch(63), Pitch(40), Pitch(45)], 24)?)?;
    let score =
        TabScore::new(&song, &track, &Timeline::new(&song)).ok_or("expected custom score")?;
    assert_eq!(score.strings, ["D#4", "A2", "E2"]);
    assert_eq!(score.measures[0].columns[0].events[0].notes[0].row, Some(0));
    Ok(())
}

#[test]
fn measured_wrapping_zoom_horizontal_and_rhythmic_spacing() -> TestResult {
    let project = demo()?;
    let song = &project.song;
    let score =
        TabScore::new(song, &song.tracks[0], &Timeline::new(song)).ok_or("expected demo score")?;
    let narrow = Layout::new(&score, options(400.0, Mode::Wrapped), measure_text);
    let wide = Layout::new(&score, options(1300.0, Mode::Wrapped), measure_text);
    let across = Layout::new(&score, options(400.0, Mode::Horizontal), measure_text);
    assert!(narrow.systems.len() > wide.systems.len());
    assert_eq!(across.systems.len(), 1);
    assert!(across.size.x > 400.0);
    assert!(
        wide.systems
            .iter()
            .all(|system| system.width <= 1300.0 || system.range.len() == 1)
    );
    assert_eq!(
        across.anchor_tick(vec2(across.measures[6].x - across.gutter + 1.0, 0.0)),
        score.measures[6].start
    );
    let larger = Layout::new(
        &score,
        Options {
            zoom: 1.65,
            ..options(1300.0, Mode::Wrapped)
        },
        measure_text,
    );
    assert!(larger.measures[0].width > wide.measures[0].width);
    assert!(larger.systems.len() > wide.systems.len());
    assert_eq!(zoom(0.2), 0.60);
    assert_eq!(zoom(3.0), 2.0);
    assert_eq!(zoom(f32::NAN), 1.0);

    let (mut song, mut track) = fixture(InstrumentPreset::Guitar6.tuning(false))?;
    song.measures[0].section = Some("A longer measured section label that must fit".into());
    let template = track.events[0].clone();
    for (offset_ticks, duration_ticks) in [(60, 60), (960, 240)] {
        track.events.push(Event {
            offset_ticks,
            duration_ticks,
            ..template.clone()
        });
    }
    track.events[0].duration_ticks = 60;
    let score = TabScore::new(&song, &track, &Timeline::new(&song)).ok_or("expected score")?;
    let layout = Layout::new(&score, options(800.0, Mode::Wrapped), measure_text);
    let measure = &layout.measures[0];
    assert!(measure.width >= measure_text(&score.measures[0].heading, layout.metrics.text_font));
    assert!(
        measure.columns[2].x - measure.columns[1].x > measure.columns[1].x - measure.columns[0].x
    );
    assert!(!measure.beams.is_empty());
    assert_eq!(Rhythm::from_ticks(360).dots, 1);
    assert_eq!(Rhythm::from_ticks(420).dots, 2);
    assert!(!Rhythm::from_ticks(69).exact);
    Ok(())
}

#[test]
fn cursor_is_continuous_across_adjacent_bars_on_the_same_staff() -> TestResult {
    let project = demo()?;
    let timeline = Timeline::new(&project.song);
    let score =
        TabScore::new(&project.song, &project.song.tracks[0], &timeline).ok_or("expected score")?;
    for mode in [Mode::Wrapped, Mode::Horizontal] {
        let layout = Layout::new(&score, options(1150.0, mode), measure_text);
        let (mut same_staff, mut next_staff) = (0, 0);
        for &start in &timeline.starts()[1..score.measures.len()] {
            let tick = start as f64;
            let (left_system, left) = layout.point_at(tick.next_down()).ok_or("before bar")?;
            let (right_system, right) = layout.point_at(tick).ok_or("at bar")?;
            if left_system == right_system {
                same_staff += 1;
                assert!((left.x - right.x).abs() < 0.01, "{mode:?} at tick {tick}");
                assert_eq!(left.y, right.y);
            } else {
                next_staff += 1;
                assert!(right.y > left.y && right.x < left.x);
            }
        }
        assert!(same_staff > 0);
        assert_eq!(next_staff > 0, mode == Mode::Wrapped);
    }
    Ok(())
}

#[test]
fn hit_testing_articulation_lanes_and_seek_interpolation() -> TestResult {
    let mut project = demo()?;
    let track = &mut project.song.tracks[0];
    if let EventKind::Chord(notes) = &mut track.events[0].kind {
        notes[0]
            .articulations
            .extend([Articulation::Accent, Articulation::Staccato]);
    }
    let score = TabScore::new(
        &project.song,
        &project.song.tracks[0],
        &Timeline::new(&project.song),
    )
    .ok_or("expected score")?;
    let layout = Layout::new(&score, options(600.0, Mode::Wrapped), measure_text);
    let measure = &layout.measures[0];
    let system = &layout.systems[0];
    let col = &measure.columns[0];
    let local = vec2(measure.x + col.x, system.top + system.staff);
    assert!(matches!(
        layout.hit(&score, col.glyphs[0].rect.center() + local),
        Some(Hit::Note { tick: 0, .. })
    ));
    assert_eq!(
        layout.hit(&score, pos2(measure.x + 2.0, system.top + 4.0)),
        Some(Hit::Measure(0))
    );
    assert_eq!(
        layout.hit(&score, col.marks[0].rect.center() + local),
        Some(Hit::Mark {
            measure: 0,
            column: 0,
            mark: 0
        })
    );
    assert!(!col.marks[0].rect.intersects(col.marks[1].rect.shrink(0.5)));
    assert!(!col.marks[0].rect.intersects(col.glyphs[0].rect));
    let (_, a) = layout.point_at(0.0).ok_or("expected cursor start")?;
    let (_, b) = layout
        .point_at(120.0)
        .ok_or("expected cursor interpolant")?;
    let (_, c) = layout.point_at(240.0).ok_or("expected cursor end")?;
    assert!((b.x - (a.x + c.x) / 2.0).abs() < 0.01);
    assert!(
        layout.measures[3]
            .columns
            .iter()
            .any(|column| column.rhythm.len() >= 2)
    );
    Ok(())
}

#[test]
fn score_clicks_resolve_rests_and_empty_space_in_both_layouts() -> TestResult {
    let (mut song, mut track) = fixture(InstrumentPreset::Guitar6.tuning(false))?;
    song.measures.push(song.measures[0].clone());
    track.events.push(Event {
        measure: 0,
        voice: 0,
        offset_ticks: 480,
        duration_ticks: 240,
        kind: EventKind::Rest,
    });
    let later = Event {
        offset_ticks: 960,
        ..track.events[0].clone()
    };
    track.events.push(later);
    let timeline = Timeline::new(&song);
    let score = TabScore::new(&song, &track, &timeline).ok_or("expected tuned score")?;
    for mode in [Mode::Wrapped, Mode::Horizontal] {
        for zoom in [0.8, 1.5] {
            let layout = Layout::new(
                &score,
                Options {
                    zoom,
                    ..options(180.0, mode)
                },
                measure_text,
            );
            let pad = 6.0 * layout.metrics.unit;
            for (index, tick) in [(0, 480), (0, 720), (1, 2400)] {
                let bounds = &score.measures[index];
                let geom = &layout.measures[index];
                let system = &layout.systems[geom.system];
                let x = geom.x_at(tick as f64, bounds.start, bounds.end, pad);
                assert_eq!(
                    layout.hit(
                        &score,
                        pos2(x, system.top + system.staff + layout.staff_height + 5.0)
                    ),
                    Some(Hit::Measure(index))
                );
                assert_eq!(layout.seek_tick(index, x), tick);
                let y = system.top + system.staff - 6.5 * layout.metrics.unit;
                assert_eq!(
                    layout.anchor_hit(index, pos2(x, y), &[(index, tick)]),
                    Some(tick)
                );
            }
        }
    }
    Ok(())
}

#[test]
fn wraps_cross_measure_links_with_both_continuation_ends() -> TestResult {
    let project = demo()?;
    let song = &project.song;
    let score =
        TabScore::new(song, &song.tracks[0], &Timeline::new(song)).ok_or("expected score")?;
    let layout = Layout::new(&score, options(210.0, Mode::Wrapped), measure_text);
    let first = &layout.systems[0];
    let next = &layout.systems[1];
    assert_eq!(first.range, 0..1);
    let scene = Scene {
        score: &score,
        layout: &layout,
        origin: Pos2::ZERO,
        bounds: Rect::from_min_size(Pos2::ZERO, layout.size),
    };
    assert!(
        scene
            .segments(first, first.range.clone())
            .any(|segment| segment.to_next && segment.path.is_some())
    );
    assert!(
        scene
            .segments(next, next.range.clone())
            .any(|segment| segment.from_previous && segment.path.is_some())
    );
    assert!(
        scene
            .segments(next, next.range.clone())
            .any(|segment| segment.span && segment.from_previous)
    );
    Ok(())
}

#[test]
fn empty_nonfretted_unresolved_and_large_dense_tracks() -> TestResult {
    let (mut song, mut track) = fixture(InstrumentPreset::Guitar8.tuning(false))?;
    if let EventKind::Chord(notes) = &mut track.events[0].kind {
        notes[0].fingering = None;
        notes[1].fingering = Some(Fingering {
            string: 100,
            fret: 12,
        });
    }
    let tempo = Timeline::new(&song);
    let score = TabScore::new(&song, &track, &tempo).ok_or("expected score")?;
    assert_eq!(score.unresolved, 2);
    assert!(
        score.measures[0].columns[0].events[0]
            .notes
            .iter()
            .all(|note| note.label.starts_with("? "))
    );
    let tuning = track.instrument.tuning.take();
    assert!(TabScore::new(&song, &track, &tempo).is_none());
    track.instrument.tuning = tuning;
    track.events.clear();
    assert_eq!(
        TabScore::new(&song, &track, &tempo).map(|score| score.note_count),
        Some(0)
    );

    song.measures = vec![song.measures[0].clone(); 1500];
    for measure in 0..1500 {
        for slot in 0..36 {
            track.events.push(Event {
                measure,
                voice: 0,
                offset_ticks: slot * 15,
                duration_ticks: 15,
                kind: EventKind::Chord(vec![Note {
                    spelling: None,
                    id: Uuid::from_u128(u128::from(measure) * 36 + u128::from(slot) + 1),
                    pitch: Pitch(30),
                    fingering: Some(Fingering { string: 0, fret: 0 }),
                    velocity: 90,
                    tie_to: None,
                    articulations: Vec::new(),
                }]),
            });
        }
    }
    let score =
        TabScore::new(&song, &track, &Timeline::new(&song)).ok_or("expected dense score")?;
    assert_eq!(score.note_count, 54_000);
    let layout = Layout::new(&score, options(650.0, Mode::Horizontal), measure_text);
    let scene = Rect::from_min_size(pos2(layout.size.x * 0.65, 0.0), vec2(650.0, 400.0));
    assert!(layout.visible_measures(&layout.systems[0], scene).len() <= 3);
    assert!(layout.measures[0].columns.windows(2).all(|cols| {
        let left = cols[0].glyphs[0].rect.translate(vec2(cols[0].x, 0.0));
        let right = cols[1].glyphs[0].rect.translate(vec2(cols[1].x, 0.0));
        left.right() < right.left()
    }));
    assert_eq!(
        layout.visible_systems(Rect::from_min_size(Pos2::ZERO, Vec2::splat(100.0))),
        0..1
    );
    Ok(())
}

#[test]
fn geometry_cache_reuses_layout_until_metrics_or_score_change() -> TestResult {
    let mut p = demo()?;
    let mut cache = Cache::default();
    let timeline = Timeline::new(&p.song);
    let options = options(600.0, Mode::Wrapped);
    assert!(cache.interpret(1, &p.song, &p.song.tracks[0], &timeline, false));
    cache
        .layout(options, measure_text)
        .ok_or("initial layout")?;
    assert!(cache.interpret(1, &p.song, &p.song.tracks[0], &timeline, false));
    cache
        .layout(options, |_, _| panic!("geometry rebuilt without changes"))
        .ok_or("cached layout")?;
    let measured = std::cell::Cell::new(0);
    cache
        .layout(
            Options {
                pixels_per_point: 1.25,
                ..options
            },
            |text, size| {
                measured.set(measured.get() + 1);
                measure_text(text, size)
            },
        )
        .ok_or("scaled layout")?;
    assert!(measured.get() > 0);
    p.song.tracks[0].events.clear();
    assert!(cache.interpret(2, &p.song, &p.song.tracks[0], &timeline, false));
    assert_eq!(cache.score().map(|score| score.note_count), Some(0));
    Ok(())
}

#[test]
fn follow_targets_keep_a_visible_system_still_and_leave_room_to_read_ahead() -> TestResult {
    let p = demo()?;
    let song = &p.song;
    let score = TabScore::new(song, &song.tracks[0], &Timeline::new(song)).ok_or("tab score")?;
    let size = vec2(560.0, 450.0);
    let wrapped = Layout::new(&score, options(size.x, Mode::Wrapped), measure_text);
    assert_eq!(
        follow_goal(&wrapped, 0.0, Vec2::ZERO, size, 0.42),
        Vec2::ZERO
    );
    let tick = score.measures[10].start as f64;
    let next = follow_goal(&wrapped, tick, Vec2::ZERO, size, 0.42);
    assert!(next.y > size.y);
    let horizontal = Layout::new(&score, options(size.x, Mode::Horizontal), measure_text);
    let (_, cursor) = horizontal.point_at(tick).ok_or("cursor")?;
    let next = follow_goal(&horizontal, tick, Vec2::ZERO, size, 0.42);
    assert!(next.x > 0.0 && cursor.x - next.x < size.x * 0.65);
    assert_ne!(
        next.x,
        follow_goal(&horizontal, tick, Vec2::ZERO, size, 0.60).x
    );
    Ok(())
}

#[test]
fn entering_practice_resumes_follow_only_during_enabled_playback() {
    use crate::ui::preferences::Workspace;
    let mut practice = super::Practice::default();
    let mut display = super::Display::default();
    practice.viewport.suspended = true;
    practice.workspace_changed(Some(Workspace::Mixer), Workspace::Practice, false, &display);
    assert!(practice.viewport.suspended);
    display.auto_follow = false;
    practice.workspace_changed(Some(Workspace::Mixer), Workspace::Practice, true, &display);
    assert!(practice.viewport.suspended && !practice.viewport.reveal);
    display.auto_follow = true;
    practice.workspace_changed(Some(Workspace::Mixer), Workspace::Practice, true, &display);
    assert!(!practice.viewport.suspended && practice.viewport.reveal);
    practice.viewport.suspended = true;
    practice.viewport.reveal = false;
    practice.workspace_changed(
        Some(Workspace::Practice),
        Workspace::Practice,
        true,
        &display,
    );
    assert!(practice.viewport.suspended && !practice.viewport.reveal);
}

#[path = "../../../tests/fixtures/engraving.rs"]
mod engraving;

#[test]
fn imported_chord_links_anchor_to_frets_and_keep_distinct_shapes() -> TestResult {
    use super::symbols::Symbol;
    let project = fretforge::import::import(&engraving::engraving_study(5), None)?.project;
    let song = &project.song;
    for track in &song.tracks {
        let score = TabScore::new(song, track, &Timeline::new(song)).ok_or("tab score")?;
        for zoom in [0.6, 1.0, 2.0] {
            let layout = Layout::new(
                &score,
                Options {
                    zoom,
                    ..options(900.0, Mode::Horizontal)
                },
                measure_text,
            );
            let system = &layout.systems[0];
            let staff = system.top + system.staff;
            let scene = Scene {
                score: &score,
                layout: &layout,
                origin: Pos2::ZERO,
                bounds: Rect::from_min_size(Pos2::ZERO, layout.size),
            };
            let segments: Vec<_> = scene.segments(system, 0..1).collect();
            let inspect = |symbol| {
                segments
                    .iter()
                    .find(|seg| seg.mark.symbol == symbol)
                    .and_then(|seg| seg.path)
                    .ok_or("missing note path")
            };
            let rise = inspect(Symbol::LegatoSlide)?;
            let fall = inspect(Symbol::ShiftSlide)?;
            let tie = inspect(Symbol::Tie)?;
            let hammer = inspect(Symbol::Hammer)?;
            let pull = inspect(Symbol::Pull)?;
            assert!(rise.slide && rise.control.is_some() && rise.from.y > rise.to.y);
            assert!(fall.slide && fall.control.is_none() && fall.from.y < fall.to.y);
            let u = layout.metrics.unit;
            assert!((rise.from.y - staff - 3.0 * u).abs() < 0.01);
            assert!((fall.from.y - (staff + layout.metrics.gap - 3.0 * u)).abs() < 0.01);
            assert!(tie.control.unwrap().y < tie.from.y);
            assert!(
                hammer.control.unwrap().y < hammer.from.y && pull.control.unwrap().y < pull.from.y
            );
            let measure = &layout.measures[0];
            let a = &measure.columns[0];
            let b = &measure.columns[1];
            let top = |column: &super::layout::Column| {
                column
                    .glyphs
                    .iter()
                    .find(|glyph| glyph.rect.center().y == 0.0)
                    .unwrap()
                    .rect
            };
            assert!(rise.from.x > measure.x + a.x + top(a).right());
            assert!(rise.to.x < measure.x + b.x + top(b).left());
            let c = &measure.columns[2];
            let bend = c
                .marks
                .iter()
                .find(|mark| {
                    c.glyphs
                        .iter()
                        .any(|glyph| glyph.note == mark.note && glyph.rect.center().y == 0.0)
                })
                .ok_or("missing bend")?;
            assert!(bend.anchored && bend.rect.left() > top(c).right());
        }
    }
    Ok(())
}

#[test]
fn bend_labels_keep_whole_tone_fractions_and_exact_tooltips() {
    use super::symbols::{amount, note_mark};
    for (cents, label) in [
        (50, "¼"),
        (100, "½"),
        (200, "Full"),
        (300, "1½"),
        (400, "2"),
        (125, "0.625"),
        (-25, "−0.125"),
        (1, "0.005"),
    ] {
        assert_eq!(amount(cents), label);
        assert!(
            note_mark(&Articulation::Bend { cents })
                .tooltip()
                .contains(&format!("{cents:+} cents"))
        );
    }
}

#[test]
fn horizontal_follow_tracks_fractional_audio_geometry_and_clamps() -> TestResult {
    use super::viewport::horizontal_offset;
    use fretforge::transport::Transport;
    use std::time::{Duration, Instant};
    let mut project = fretforge::import::import(&engraving::engraving_study(5), None)?.project;
    project.song.measures[7].meter.beats = 5;
    let song = &project.song;
    let mut transport = Transport::new(song);
    let score = TabScore::new(song, &song.tracks[0], transport.timeline()).ok_or("tab score")?;
    let width = 600.0;
    let layout = Layout::new(&score, options(width, Mode::Horizontal), measure_text);
    let anchor = layout.gutter + 0.25 * (width - layout.gutter);
    assert_eq!(horizontal_offset(&layout, 0.0, width, 0.25), 0.0);
    assert_eq!(
        horizontal_offset(&layout, transport.timeline().end() as f64, width, 0.25),
        layout.size.x - width
    );
    for index in [4, 7] {
        let boundary = score.measures[index].start as f64;
        assert!(
            (horizontal_offset(&layout, boundary - 0.001, width, 0.25)
                - horizontal_offset(&layout, boundary + 0.001, width, 0.25))
            .abs()
                < 0.01
        );
    }
    let now = Instant::now();
    transport.seek(score.measures[4].start + 950, now);
    transport.play(now);
    let mut previous = 0.0;
    for speed in [0.25, 1.0, 2.0] {
        let start = now + Duration::from_millis((speed * 100.0) as u64);
        transport.set_speed(speed, start);
        for i in 1..20 {
            let tick = transport.update(start + Duration::from_millis(i));
            let x = horizontal_offset(&layout, tick, width, 0.25);
            let cursor = layout.point_at(tick).ok_or("cursor")?.1.x;
            assert!(x > previous);
            assert!((cursor - x - anchor).abs() < 0.001);
            previous = x;
        }
    }
    // A backward transport relocation maps directly to the new viewport.
    transport.seek(score.measures[2].start, now + Duration::from_secs(1));
    let relocated = transport.update(now + Duration::from_secs(1));
    assert!(horizontal_offset(&layout, relocated, width, 0.25) < previous - 50.0);

    let repeat = transport
        .order()
        .occurrences()
        .windows(2)
        .find(|pair| pair[1].measure < pair[0].measure)
        .ok_or("repeat")?[1]
        .seconds;
    let loop_range = transport
        .order()
        .practice_range(
            transport.timeline(),
            score.measures[8].start,
            score.measures[9].start,
            repeat,
        )
        .ok_or("loop range")?;
    transport.set_external(true, now);
    for (before, after) in [
        (repeat - 0.001, repeat),
        (loop_range.end - 0.001, loop_range.start),
    ] {
        transport.sync_audio(before, false);
        let from = transport.update(now);
        transport.sync_audio(after, false);
        let destination = transport.update(now);
        let goal = horizontal_offset(&layout, destination, width, 0.25);
        assert!(goal < horizontal_offset(&layout, from, width, 0.25) - 50.0);
        let cursor = layout.point_at(destination).ok_or("destination")?.1.x;
        assert!((cursor - goal - anchor).abs() < 0.001);
    }
    Ok(())
}

#[test]
#[ignore = "optional CPU-only viewport measurement"]
fn measure_horizontal_tab_updates() -> TestResult {
    use std::time::Instant;
    let project = fretforge::import::import(&engraving::engraving_study(5), None)?.project;
    let song = &project.song;
    let timeline = Timeline::new(song);
    let ctx = eframe::egui::Context::default();
    let mut viewport = super::viewport::Viewport::default();
    assert!(
        viewport
            .cache
            .interpret(1, song, &song.tracks[0], &timeline, false)
    );
    let display = super::Display {
        mode: Mode::Horizontal,
        ..Default::default()
    };
    let mut samples = Vec::new();
    for i in 0..360 {
        let pos = timeline
            .position(2000.0 + f64::from(i) * 16.0)
            .ok_or("position")?;
        let input = eframe::egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1050.0, 550.0))),
            ..Default::default()
        };
        let start = Instant::now();
        let _ = ctx.run(input, |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                viewport.show(ui, &display, Some(pos), true, false);
            });
        });
        if i >= 60 {
            samples.push(start.elapsed().as_secs_f64() * 1000.0);
        }
    }
    samples.sort_unstable_by(f64::total_cmp);
    println!(
        "{} viewport updates · {:.3} ms median · {:.3} ms p95",
        samples.len(),
        samples[150],
        samples[284]
    );
    Ok(())
}

#[path = "../../../tests/fixtures/import_repair.rs"]
mod import_repair;

#[path = "../../../tests/fixtures/gpx.rs"]
mod gpx_study;

#[path = "../../../tests/fixtures/timing.rs"]
mod timing_study;

#[test]
fn pickup_heading_and_ending_brackets_follow_written_systems() -> TestResult {
    let xml =
        timing_study::STUDY.replace("<GPVersion>7.5.0</GPVersion>", "<GPVersion>6</GPVersion>");
    let imported = fretforge::import::import(&gpx_study::bcfs(&xml), None)?;
    let song = &imported.project.song;
    let timeline = Timeline::new(song);
    let score = TabScore::new(song, &song.tracks[0], &timeline).ok_or("tab score")?;
    assert!(score.measures[0].heading.starts_with("1   4/4"));
    assert!(score.measures[0].heading.contains("Pickup"));
    assert!(score.measures[2].ending_left && !score.measures[2].ending_right);
    assert!(!score.measures[3].ending_left && score.measures[3].ending_right);
    for mode in [Mode::Wrapped, Mode::Horizontal] {
        let layout = Layout::new(&score, options(130.0, mode), measure_text);
        let system = &layout.systems[layout.measures[3].system];
        let measure = &layout.measures[3];
        let scene = Scene {
            score: &score,
            layout: &layout,
            origin: Pos2::ZERO,
            bounds: Rect::from_min_size(Pos2::ZERO, vec2(10_000.0, 10_000.0)),
        };
        assert!(system.ending_space > 0.0);
        assert_eq!(
            scene
                .link_tooltip(pos2(measure.x + 10.0, system.top + 6.0))
                .as_deref(),
            Some("Alternate ending · passes 1, 2")
        );
        if mode == Mode::Wrapped {
            assert_ne!(layout.measures[2].system, measure.system);
        }
    }
    Ok(())
}

#[test]
fn gpx_grace_chords_and_tie_use_native_tablature_geometry() -> TestResult {
    use super::symbols::Symbol;
    let bytes = gpx_study::bcfz_literals(&gpx_study::bcfs(&gpx_study::study()));
    let imported = fretforge::import::import(&bytes, Some("harbor.gpx"))?;
    let song = &imported.project.song;
    let score = TabScore::new(song, &song.tracks[0], &Timeline::new(song)).ok_or("tab score")?;
    for mode in [Mode::Horizontal, Mode::Wrapped] {
        let layout = Layout::new(&score, options(390.0, mode), measure_text);
        let measure = &layout.measures[0];
        let col = measure
            .columns
            .iter()
            .find(|column| column.tick == 480)
            .ok_or("written principal")?;
        let grace = col
            .glyphs
            .iter()
            .find(|g| g.grace)
            .ok_or("grace geometry")?;
        let principal = col
            .glyphs
            .iter()
            .find(|g| !g.grace)
            .ok_or("principal geometry")?;
        assert!(
            grace.rect.right() < principal.rect.left()
                && grace.rect.height() < principal.rect.height()
        );
        assert!((grace.rect.center().y - principal.rect.center().y).abs() < f32::EPSILON);
        assert!(
            layout
                .links
                .iter()
                .any(|g| score.links[g.index].mark.symbol == Symbol::Tie && g.endpoints.is_some())
        );
        let brackets = &layout.measures[1].tuplets;
        assert_eq!(brackets.len(), 2);
        assert!(brackets.iter().all(|group| group.left < group.right));
        assert_eq!((brackets[0].ratio.actual, brackets[1].ratio.actual), (3, 7));
        assert_ne!(brackets[0].lane, brackets[1].lane);
    }
    assert!(TabScore::new(song, &song.tracks[4], &Timeline::new(song)).is_none());
    assert!(TabScore::new(song, &song.tracks[5], &Timeline::new(song)).is_none());
    Ok(())
}

#[test]
fn encoded_graces_keep_written_columns_and_explicit_marks_in_both_layouts() -> TestResult {
    use super::symbols::Symbol;
    let project = fretforge::import::import(&import_repair::grace_study()?, None)?.project;
    let song = &project.song;
    let score = TabScore::new(song, &song.tracks[0], &Timeline::new(song)).ok_or("tab score")?;
    assert_eq!(
        score.measures[0].columns.last().unwrap().events[0].duration,
        240
    );
    for mode in [Mode::Wrapped, Mode::Horizontal] {
        let config = Options {
            changes_only: true,
            ..options(240.0, mode)
        };
        let layout = Layout::new(&score, config, measure_text);
        let m = &layout.measures[1];
        if mode == Mode::Wrapped {
            assert_ne!(m.system, layout.measures[0].system);
        }
        for (offset, audio_offset, expected_mark) in [
            (0, 1905, Symbol::Bend),
            (480, 2400, Symbol::LegatoSlide),
            (1200, 3120, Symbol::Pull),
        ] {
            let index = score.measures[1]
                .columns
                .iter()
                .position(|c| c.offset == offset)
                .unwrap();
            let col = &m.columns[index];
            assert_eq!(col.tick, 1920 + u64::from(offset));
            let grace = col.glyphs.iter().find(|g| g.grace).unwrap();
            let principal = col.glyphs.iter().find(|g| !g.grace).unwrap();
            assert_eq!(col.rhythm.len(), 1);
            let written = &score.measures[1].columns[index].events[principal.event];
            assert_eq!(written.duration, 240);
            assert_eq!(principal.rect.center().y, grace.rect.center().y);
            assert!(col.x + grace.rect.left() > 0.0);
            assert!(grace.rect.right() < principal.rect.left());
            assert!(grace.rect.height() < principal.rect.height());
            let system = &layout.systems[m.system];
            let point = pos2(
                m.x + col.x + grace.rect.center().x,
                system.top + system.staff + grace.rect.center().y,
            );
            assert!(
                matches!(layout.hit(&score, point), Some(Hit::Note { tick, measure: 1, .. }) if tick == audio_offset)
            );
            let data = &score.measures[1].columns[index].events[grace.event].notes[grace.note];
            let links: Vec<_> = score
                .links
                .iter()
                .filter(|l| l.endpoints.is_some_and(|(source, _)| source == data.id))
                .collect();
            if expected_mark == Symbol::Bend {
                assert!(links.is_empty());
                assert_eq!(data.marks[0].symbol, Symbol::Bend);
                assert!(data.description.contains("written measure 2"));
                assert!(data.description.contains("Playback onset: measure 1"));
                assert!(col.marks[0].rect.right() < principal.rect.left());
            } else {
                assert_eq!(links.len(), 1);
                assert_eq!(links[0].mark.symbol, expected_mark);
            }
        }
        let tied = &score.measures[2].columns[0].events[0].notes[0];
        assert_eq!(tied.label, "(9)");
        assert!(tied.description.contains("no new attack"));
    }
    Ok(())
}

#[test]
fn native_grace_chains_and_chords_share_one_written_column() -> TestResult {
    use fretforge::music::{BendKind, PitchCurve, PitchPoint, TransitionTechnique};
    let tuning = InstrumentPreset::Guitar7.tuning(false);
    let (mut song, mut track) = fixture(tuning.clone())?;
    song.measures.push(song.measures[0].clone());
    let note = |string, fret| -> Result<Note, fretforge::music::TuningError> {
        let fingering = Fingering { string, fret };
        Ok(Note {
            spelling: None,
            id: Uuid::new_v4(),
            pitch: tuning.pitch_at(fingering)?,
            fingering: Some(fingering),
            velocity: 90,
            tie_to: None,
            articulations: Vec::new(),
        })
    };
    let main = note(3, 14)?;
    let chord = note(4, 14)?;
    let other_voice = note(2, 9)?;
    let mut late = note(3, 12)?;
    let mut other = note(4, 12)?;
    let mut early = note(3, 10)?;
    early.articulations.push(Articulation::GraceNote {
        target: late.id,
        timing: None,
    });
    early.articulations.push(Articulation::Transition {
        technique: TransitionTechnique::HammerOn,
        target: late.id,
    });
    early.articulations.push(Articulation::StringBend {
        kind: BendKind::Bend,
        curve: PitchCurve(vec![
            PitchPoint {
                offset_ticks: 0,
                cents: 0,
            },
            PitchPoint {
                offset_ticks: 15,
                cents: 100,
            },
        ]),
    });
    for (grace, principal) in [(&mut late, &main), (&mut other, &chord)] {
        grace.articulations.push(Articulation::GraceNote {
            target: principal.id,
            timing: None,
        });
    }
    let early_id = early.id;
    track.events = vec![
        Event {
            measure: 0,
            voice: 0,
            offset_ticks: 1890,
            duration_ticks: 15,
            kind: EventKind::Chord(vec![early]),
        },
        Event {
            measure: 0,
            voice: 0,
            offset_ticks: 1905,
            duration_ticks: 15,
            kind: EventKind::Chord(vec![late, other]),
        },
        Event {
            measure: 1,
            voice: 0,
            offset_ticks: 0,
            duration_ticks: 240,
            kind: EventKind::Chord(vec![main, chord]),
        },
        Event {
            measure: 1,
            voice: 1,
            offset_ticks: 0,
            duration_ticks: 240,
            kind: EventKind::Chord(vec![other_voice]),
        },
    ];
    song.tracks.push(track);
    song.validate()?;
    let score = TabScore::new(&song, &song.tracks[0], &Timeline::new(&song)).ok_or("tab score")?;
    let layout = Layout::new(&score, options(250.0, Mode::Wrapped), measure_text);
    let col = &layout.measures[1].columns[0];
    let mut graces: Vec<_> = col.glyphs.iter().filter(|g| g.grace).collect();
    graces.sort_by(|a, b| a.rect.center().x.total_cmp(&b.rect.center().x));
    let main: Vec<_> = col.glyphs.iter().filter(|g| !g.grace).collect();
    assert_eq!(graces.len(), 3);
    assert_eq!(main.len(), 3);
    assert!(graces[0].rect.right() < graces[1].rect.left());
    assert_eq!(graces[1].rect.center().x, graces[2].rect.center().x);
    assert_ne!(graces[1].rect.center().y, graces[2].rect.center().y);
    assert_eq!(main[0].rect.center().x, main[1].rect.center().x);
    assert_eq!(main[1].rect.center().x, main[2].rect.center().x);
    assert_eq!(
        col.rhythm.iter().map(|r| r.lane).collect::<Vec<_>>(),
        [0, 1]
    );
    let bend_arc = layout
        .links
        .iter()
        .find(|g| {
            score.links[g.index]
                .endpoints
                .is_some_and(|(source, _)| source == early_id)
        })
        .unwrap();
    assert!(bend_arc.below && bend_arc.endpoints.is_some());
    Ok(())
}

#[test]
fn compound_beams_keep_voices_and_pulse_boundaries_separate() -> TestResult {
    use fretforge::music::Meter;
    let (mut song, mut track) = fixture(InstrumentPreset::Guitar6.tuning(false))?;
    song.measures[0].meter = Meter {
        beats: 6,
        denominator: 8,
    };
    let template = track.events.pop().unwrap();
    track.events = [
        (0, 240),
        (240, 240),
        (480, 240),
        (720, 240),
        (960, 120),
        (1080, 120),
    ]
    .into_iter()
    .map(|(offset_ticks, duration_ticks)| Event {
        offset_ticks,
        duration_ticks,
        ..template.clone()
    })
    .collect();
    let score = TabScore::new(&song, &track, &Timeline::new(&song)).ok_or("tab score")?;
    let layout = Layout::new(&score, options(850.0, Mode::Wrapped), measure_text);
    let m = &layout.measures[0];
    assert_eq!(
        m.beams
            .iter()
            .map(|b| (b.left, b.right, b.level))
            .collect::<Vec<_>>(),
        [(0, 1, 0), (1, 2, 0), (3, 4, 0), (4, 5, 0), (4, 5, 1)].map(|(a, b, level)| (
            m.columns[a].x,
            m.columns[b].x,
            level
        ))
    );
    for (duration, flags) in [
        (1920, 0),
        (960, 0),
        (480, 0),
        (240, 1),
        (120, 2),
        (60, 3),
        (30, 4),
        (15, 5),
    ] {
        let rhythm = Rhythm::from_ticks(duration);
        assert_eq!(rhythm.flags, flags);
        assert_eq!(rhythm.stem, duration != 1920);
        assert!(rhythm.exact);
    }
    Ok(())
}

#[test]
fn repaired_import_draws_one_grace_connection_and_can_hide_only_fx() -> TestResult {
    use super::symbols::Symbol;
    let project = fretforge::import::import(&import_repair::repair_study(5), None)?.project;
    let song = &project.song;
    let score = TabScore::new(song, &song.tracks[0], &Timeline::new(song)).ok_or("tab score")?;
    for mode in [Mode::Wrapped, Mode::Horizontal] {
        let config = options(750.0, mode);
        let layout = Layout::new(&score, config, measure_text);
        let quiet = Layout::new(
            &score,
            Options {
                source_effects: false,
                ..config
            },
            measure_text,
        );
        let data = &score.measures[0];
        let ghost_column = data
            .columns
            .iter()
            .position(|column| column.offset == 1200)
            .ok_or("ghost column")?;
        assert_eq!(data.columns[ghost_column].events[0].notes[0].label, "(15)");
        assert_eq!(layout.measures[0].columns[ghost_column].marks.len(), 2);
        assert_eq!(quiet.measures[0].columns[ghost_column].marks.len(), 1);
        let effect = &data.columns[ghost_column].events[0].notes[0].marks;
        let tooltip = effect
            .iter()
            .find(|mark| mark.symbol == Symbol::Imported)
            .ok_or("FX mark")?
            .tooltip();
        assert!(
            tooltip.contains("outgoing slide")
                && tooltip.contains("next contiguous same-voice beat")
                && tooltip.contains("shift slide=true")
        );
        let g = layout.measures[1]
            .columns
            .iter()
            .find(|column| column.tick == score.measures[1].start + 480)
            .ok_or("grace geometry")?;
        let grace = g
            .glyphs
            .iter()
            .find(|glyph| glyph.grace)
            .ok_or("grace glyph")?;
        let principal = g
            .glyphs
            .iter()
            .find(|glyph| !glyph.grace)
            .ok_or("principal glyph")?;
        assert!(grace.rect.right() < principal.rect.left());
        let grace_links: Vec<_> = score
            .links
            .iter()
            .filter(|link| link.start == g.tick)
            .collect();
        assert_eq!(grace_links.len(), 1);
        assert_eq!(grace_links[0].mark.symbol, Symbol::Hammer);
        let grace_column = score.measures[1]
            .columns
            .iter()
            .position(|col| col.offset == 480)
            .unwrap();
        assert_eq!(layout.measures[1].columns[grace_column].rhythm.len(), 1);
        let preceding = &score.measures[1].columns[grace_column - 1].events[0];
        assert_eq!(preceding.duration, 240);
        assert!(
            layout
                .links
                .iter()
                .any(|geom| score.links[geom.index].start == g.tick && geom.endpoints.is_some())
        );
        assert_eq!(layout.links.len(), quiet.links.len());
    }
    Ok(())
}

#[test]
fn imported_midi_uses_pitch_lanes_and_keeps_unresolved_guitar_geometry() -> TestResult {
    let imported = fretforge::import::import(&midi_study::quarter_deck(), None)?;
    let song = &imported.project.song;
    let timeline = Timeline::new(song);
    let guitar = TabScore::new(song, &song.tracks[0], &timeline).ok_or("missing fretted view")?;
    let percussion = TabScore::new(song, &song.tracks[2], &timeline).ok_or("missing pitch view")?;
    let labels = |score: &TabScore| {
        score
            .measures
            .iter()
            .flat_map(|measure| measure.columns.iter())
            .flat_map(|column| column.events.iter())
            .flat_map(|event| event.notes.iter().map(|note| note.label.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(guitar.strings.len(), 6);
    assert!(labels(&guitar).contains(&"? F#1".to_owned()));
    assert!(percussion.strings.is_empty());
    assert_eq!(percussion.unresolved, 0);
    assert!(labels(&percussion).contains(&"MIDI 36".to_owned()));
    Ok(())
}

/// Notes as start, end, pitch and string in ticks of a recorded 4/4 song.
fn recorded(notes: &[(u32, u32, i16, u32)]) -> TestResult<(Song, Track)> {
    use fretforge::music::{ChannelPerformance, Measure, Meter};
    let mut song = demo()?.song;
    let mut track = song.tracks[0].clone();
    song.measures.truncate(1);
    song.measures[0] = Measure {
        key: Default::default(),
        meter: Meter {
            beats: 4,
            denominator: 4,
        },
        length_ticks: None,
        section: None,
        repeat_start: false,
        repeat_end: None,
        ending_passes: Vec::new(),
        navigation: Vec::new(),
        triplet_feel: None,
    };
    song.measures.push(song.measures[0].clone());
    song.tempos.truncate(1);
    track.articulation_spans.clear();
    track.tuplets.clear();
    track.performance = Some(ChannelPerformance {
        source_channel: 0,
        source_tracks: vec![0],
        source_bank: 0,
        events: Vec::new(),
    });
    track.events.clear();
    for (index, &(start, end, pitch, string)) in notes.iter().enumerate() {
        let open = track
            .instrument
            .tuning
            .as_ref()
            .map(|t| t.open_strings()[string as usize].0);
        let mut tie = None;
        // The importer splits notes at barlines, so later pieces come first here.
        for (measure, from, to) in [(1, 1920, 3840), (0, 0, 1920)] {
            let (from, to) = (start.max(from), end.min(to));
            if from >= to {
                continue;
            }
            let id = Uuid::new_v4();
            track.events.push(Event {
                measure,
                voice: index as u16,
                offset_ticks: from % 1920,
                duration_ticks: to - from,
                kind: EventKind::Chord(vec![Note {
                    spelling: None,
                    id,
                    pitch: Pitch(pitch),
                    fingering: open.map(|open| Fingering {
                        string,
                        fret: (pitch - open) as u16,
                    }),
                    velocity: 90,
                    tie_to: tie,
                    articulations: Vec::new(),
                }]),
            });
            tie = Some(id);
        }
    }
    song.tracks = vec![track.clone()];
    Ok((song, track))
}

/// Every written place as measure, offset, length and labels.
fn written(score: &TabScore) -> Vec<(usize, u32, u32, Vec<&str>)> {
    let mut result = Vec::new();
    for (index, measure) in score.measures.iter().enumerate() {
        for column in &measure.columns {
            for event in &column.events {
                let labels = event.notes.iter().map(|n| n.label.as_str()).collect();
                result.push((index, column.offset, event.duration, labels));
            }
        }
    }
    result
}

#[test]
fn recorded_notes_are_written_in_ordinary_lengths() -> TestResult {
    let (song, track) = recorded(&[
        // A loose chord, two eighths played unevenly, and a note just before the barline.
        (12, 470, 45, 1),
        (25, 455, 52, 2),
        (489, 700, 57, 3),
        (731, 930, 59, 3),
        (1903, 2390, 45, 1),
    ])?;
    let before = track.clone();
    let timeline = Timeline::new(&song);
    let score = TabScore::rounded(&song, &track, &timeline).ok_or("missing view")?;
    assert_eq!(track, before);
    assert_eq!(
        written(&score),
        [
            (0, 0, 480, vec!["5", "7"]),
            (0, 480, 240, vec!["7"]),
            (0, 720, 240, vec!["9"]),
            (0, 960, 960, vec![]),
            (1, 0, 480, vec!["5"]),
            (1, 480, 480, vec![]),
            (1, 960, 960, vec![]),
        ]
    );
    assert_eq!(score.note_count, 5);
    // The late note keeps its own sound and is found by either recorded piece.
    let late = &score.measures[1].columns[0].events[0].notes[0];
    assert_eq!(late.onset, 1903);
    assert!(late.description.contains("tick 1903 · 487 ticks"));
    for event in &track.events[track.events.len() - 2..] {
        let fretforge::music::EventKind::Chord(notes) = &event.kind else {
            return Err("missing note".into());
        };
        assert_eq!(score.shown(notes[0].id), late.source);
    }
    // The exact view is one switch away.
    let exact = TabScore::new(&song, &track, &timeline).ok_or("missing view")?;
    assert!(written(&exact).iter().any(|item| item.1 == 1903));
    Ok(())
}

#[test]
fn recorded_triplets_syncopation_and_quick_notes_stay_readable() -> TestResult {
    let (song, track) = recorded(&[
        (4, 150, 57, 3),
        (165, 300, 59, 3),
        (316, 470, 60, 3),
        (715, 1190, 57, 3),
        // A quick note on the same string just before the next beat.
        (1424, 1438, 57, 3),
        (1440, 1900, 59, 3),
    ])?;
    let score = TabScore::rounded(&song, &track, &Timeline::new(&song)).ok_or("missing view")?;
    assert_eq!(score.measures[0].tuplets.len(), 1);
    let first: Vec<_> = written(&score).into_iter().take(5).collect();
    assert_eq!(
        first,
        [
            (0, 0, 160, vec!["7"]),
            (0, 160, 160, vec!["9"]),
            (0, 320, 160, vec!["10"]),
            (0, 480, 240, vec![]),
            // Tied where the second half of the measure starts.
            (0, 720, 240, vec!["7"]),
        ]
    );
    for column in score.measures.iter().flat_map(|measure| &measure.columns) {
        let mut rows: Vec<_> = column
            .events
            .iter()
            .flat_map(|e| &e.notes)
            .map(|n| n.row)
            .collect();
        let all = rows.len();
        rows.sort_unstable();
        rows.dedup();
        assert_eq!(
            rows.len(),
            all,
            "two notes on one string at {}",
            column.offset
        );
    }
    Ok(())
}

#[test]
fn midi_values_close_to_a_length_are_named() {
    assert_eq!(super::score::nearby_midi_value(470), Some(480));
    assert_eq!(super::score::nearby_midi_value(1870), Some(1920));
    assert_eq!(super::score::nearby_midi_value(295), None);
    assert_eq!(super::score::nearby_midi_value(5), None);
}
use super::midi_study;

/// Chords as (string, fret) with the technique that leads to the next chord on those strings.
#[derive(Clone, Copy, PartialEq)]
enum Next {
    Attack,
    Tie,
    Slur,
}

fn marks_study() -> Result<Project, Box<dyn std::error::Error>> {
    use Next::*;
    use fretforge::music::TransitionTechnique as Technique;
    type Beat = (&'static [(u32, u16)], Next);
    let low: Beat = (&[(1, 7), (2, 9), (3, 9)], Tie);
    let measures: [&[Beat]; 5] = [
        &[
            low,
            low,
            low,
            (low.0, Attack),
            (&[(1, 3), (2, 5), (3, 5)], Tie),
            (&[(1, 3), (2, 5), (3, 5)], Attack),
            (&[(1, 5), (2, 7), (3, 7)], Tie),
            (&[(1, 5), (2, 7), (3, 7)], Attack),
        ],
        &[
            (&[(1, 12)], Slur),
            (&[(1, 14)], Attack),
            (&[(2, 12)], Slur),
            (&[(2, 14)], Slur),
            (&[(2, 12)], Attack),
            (&[(2, 5)], Attack),
            (&[(0, 5), (1, 5)], Slur),
            (&[(0, 7), (1, 7)], Attack),
        ],
        &[
            (&[(1, 5), (2, 5), (3, 5)], Slur),
            (&[(1, 7), (2, 7), (3, 7)], Attack),
            (&[(5, 12)], Slur),
            (&[(5, 15)], Slur),
            (&[(5, 12)], Attack),
            (&[(4, 15)], Tie),
            (&[(4, 15)], Tie),
            (&[(4, 15)], Tie),
        ],
        &[
            (&[(4, 15)], Tie),
            (&[(4, 15)], Slur),
            (&[(4, 12)], Attack),
            (&[(3, 14)], Attack),
            (&[(3, 12)], Attack),
            (&[(2, 14)], Attack),
        ],
        &[
            (&[(1, 7)], Attack),
            (&[(1, 5)], Attack),
            (&[(0, 8)], Attack),
            (&[(0, 7)], Attack),
            (&[(0, 5)], Attack),
            (&[(0, 3)], Attack),
        ],
    ];
    let tuning = fretforge::music::InstrumentPreset::Guitar6.tuning(false);
    let (mut song, mut track) = fixture(tuning.clone())?;
    track.events.clear();
    song.title = "Tie study".into();
    let blank = song.measures[0].clone();
    song.measures = vec![blank; measures.len()];
    for measure in &mut song.measures[3..] {
        measure.meter.beats = 3;
    }
    for (measure, beats) in measures.iter().enumerate() {
        for (index, (chord, _)) in beats.iter().enumerate() {
            let notes = chord.iter().map(|&(string, fret)| {
                let fingering = Fingering { string, fret };
                Ok(Note {
                    spelling: None,
                    id: Uuid::new_v4(),
                    pitch: tuning.pitch_at(fingering)?,
                    fingering: Some(fingering),
                    velocity: 90,
                    tie_to: None,
                    articulations: Vec::new(),
                })
            });
            track.events.push(Event {
                measure: measure as u32,
                voice: 0,
                offset_ticks: index as u32 * 240,
                duration_ticks: 240,
                kind: EventKind::Chord(
                    notes.collect::<Result<_, fretforge::music::TuningError>>()?,
                ),
            });
        }
    }
    let kinds = measures.iter().flat_map(|beats| beats.iter());
    for (index, (_, next)) in kinds.enumerate() {
        let Some([event, after]) = track.events.get_mut(index..index + 2) else {
            break;
        };
        let (EventKind::Chord(notes), EventKind::Chord(targets)) = (&mut event.kind, &after.kind)
        else {
            unreachable!()
        };
        for note in notes {
            let string = |note: &Note| note.fingering.map(|f| f.string);
            let target = targets.iter().find(|other| string(other) == string(note));
            match (next, target) {
                (Tie, Some(target)) => note.tie_to = Some(target.id),
                (Slur, Some(target)) => note.articulations.push(Articulation::Transition {
                    technique: if target.pitch > note.pitch {
                        Technique::HammerOn
                    } else {
                        Technique::PullOff
                    },
                    target: target.id,
                }),
                _ => {}
            }
        }
    }
    song.tracks = vec![track];
    let project = Project::new(song);
    project.song.validate()?;
    Ok(project)
}

#[test]
fn ties_and_slurs_are_drawn_like_printed_tablature() -> TestResult {
    use super::symbols::Symbol;
    let project = marks_study()?;
    let song = &project.song;
    let timeline = Timeline::new(song);
    let score = TabScore::new(song, &song.tracks[0], &timeline).ok_or("score")?;
    let layout = Layout::new(&score, options(2000.0, Mode::Horizontal), measure_text);
    let note = |measure: usize, column: usize| &score.measures[measure].columns[column].events[0];
    // Only the first chord of a tie has numbers. A new measure repeats them in brackets.
    let first = &note(0, 0).notes[0];
    assert!(!first.continued);
    assert!((1..4).all(|column| note(0, column).notes.iter().all(|note| note.continued)));
    assert!(!note(0, 4).notes[0].continued);
    assert_eq!(note(3, 0).notes[0].label, "(15)");
    assert!(!note(3, 0).notes[0].continued && note(3, 1).notes[0].continued);

    // A tied note without a number can still be pointed at and selected.
    let geometry = &layout.measures[0].columns[2];
    let glyph = &geometry.glyphs[0];
    let system = &layout.systems[0];
    let at = pos2(
        layout.measures[0].x + geometry.x + glyph.rect.center().x,
        system.top + system.staff + glyph.rect.center().y,
    );
    let wanted = note(0, 2).notes[glyph.note].source;
    assert!(matches!(layout.hit(&score, at), Some(Hit::Note { id, .. }) if id == wanted));

    // The number stays lit until the last tied note ends.
    let mut glow = super::glow::Glow::default();
    let frame = super::glow::Frame {
        tick: Some(900.0),
        milli_bpm: 120_000,
        jump: false,
        now: 0.0,
        fade: true,
    };
    assert!(glow.advance(&score.spans, frame).contains_key(&first.id));

    let slur = |measure: usize, column: usize, index: usize| {
        let id = note(measure, column).notes[index].id;
        let geometry = layout.links.iter().find(|geometry| {
            let ends = score.links[geometry.index].endpoints;
            ends.is_some_and(|(from, _)| from == id)
        });
        geometry.map(|geometry| (geometry.clear, geometry.below))
    };
    let row = |measure: usize, column: usize, index: usize| {
        note(measure, column).notes[index].row.unwrap_or_default()
    };
    // One string arches over. Of two, the lower one hangs under. A middle one stays between.
    assert_eq!(slur(1, 0, 0), Some((true, false)));
    for index in 0..2 {
        let lower = row(1, 6, index) == 5;
        assert_eq!(slur(1, 6, index), Some((true, lower)));
    }
    for index in 0..3 {
        let expected = match row(2, 0, index) {
            2 => (true, false),
            3 => (false, false),
            _ => (true, true),
        };
        assert_eq!(slur(2, 0, index), Some(expected));
    }
    // A chord names its hammer-on once: two chords, two single arcs, a pull-off after each pair.
    let named = |symbol| {
        let of = |geometry: &&super::layout::LinkGeometry| {
            geometry.named && score.links[geometry.index].mark.symbol == symbol
        };
        layout.links.iter().filter(of).count()
    };
    assert_eq!((named(Symbol::Hammer), named(Symbol::Pull)), (5, 3));

    // The arcs of a tied chord open away from each other, by the half of the strings.
    for (geometry, link) in layout.links.iter().map(|g| (g, &score.links[g.index])) {
        if link.mark.symbol != Symbol::Tie {
            continue;
        }
        let from = link.endpoints.map(|(from, _)| from);
        let notes = score.measures.iter().flat_map(|measure| &measure.columns);
        let row = notes
            .flat_map(|column| &column.events)
            .flat_map(|event| &event.notes)
            .find(|note| Some(note.id) == from)
            .and_then(|note| note.row)
            .ok_or("row")?;
        assert_eq!(geometry.below, row >= 3);
    }

    // The time signature stands on the strings at the start and where it changes.
    let shown: Vec<_> = layout
        .measures
        .iter()
        .map(|m| m.tab_meter.is_some())
        .collect();
    assert_eq!(shown, [true, false, false, true, false]);
    for measure in &layout.measures {
        let room = measure.tab_meter.map_or(0.0, |gap| 2.1 * gap);
        assert!(
            measure.columns[0]
                .glyphs
                .iter()
                .all(|glyph| { measure.columns[0].x + glyph.rect.left() >= room })
        );
    }
    Ok(())
}

/// Chords and notes with every mark that lasts, bends or repeats.
fn techniques_study() -> Result<Project, Box<dyn std::error::Error>> {
    use fretforge::music::{
        BarKind, BendKind, Direction, HarmonicKind, PitchCurve, PitchPoint, VibratoSpec,
        VibratoWidth,
    };
    let curve = |points: &[(u64, i16)]| {
        let point = |&(offset_ticks, cents)| PitchPoint {
            offset_ticks,
            cents,
        };
        PitchCurve(points.iter().map(point).collect())
    };
    let bar = |kind, points: &[(u64, i16)]| Articulation::TremoloBar {
        kind,
        curve: curve(points),
    };
    let bend = |kind, points: &[(u64, i16)]| Articulation::StringBend {
        kind,
        curve: curve(points),
    };
    let wave = |width| {
        Articulation::MeasuredVibrato(VibratoSpec {
            width,
            depth_cents: 30,
            period_ticks: 60,
        })
    };
    let harmonic = |kind| Articulation::HarmonicTechnique {
        kind,
        touch_fret: Some(12),
    };
    let chord: &[(u32, u16)] = &[(1, 3), (2, 5), (3, 5), (4, 5), (5, 3)];
    let low: &[(u32, u16)] = &[(0, 5), (1, 7)];
    type Beat<'a> = (u32, &'a [(u32, u16)], Vec<Articulation>, bool);
    let up = Direction::Up;
    let down = Direction::Down;
    let measures: Vec<Vec<Beat>> = vec![
        vec![
            (480, chord, vec![], false),
            (480, chord, vec![], false),
            (
                480,
                chord,
                vec![bar(BarKind::Whammy, &[(0, 0), (240, -100), (480, 0)])],
                true,
            ),
            (480, chord, vec![wave(VibratoWidth::Narrow)], false),
        ],
        vec![
            (240, low, vec![Articulation::PalmMute], false),
            (240, low, vec![Articulation::PalmMute], false),
            (240, low, vec![Articulation::PalmMute], false),
            (
                240,
                low,
                vec![Articulation::PalmMute, Articulation::Accent],
                false,
            ),
            (480, low, vec![Articulation::PalmMute], false),
            (480, &[], vec![], false),
        ],
        vec![
            (
                480,
                &[(3, 14)],
                vec![bend(BendKind::Bend, &[(0, 0), (240, 100)])],
                false,
            ),
            (
                480,
                &[(3, 14)],
                vec![bend(BendKind::Bend, &[(0, 0), (120, 200), (360, 0)])],
                false,
            ),
            (
                480,
                &[(4, 15)],
                vec![bend(BendKind::PreBend, &[(0, 200)])],
                false,
            ),
            (
                480,
                &[(4, 15)],
                vec![bend(BendKind::Release, &[(0, 200), (240, 0)])],
                false,
            ),
        ],
        vec![
            (
                480,
                &[(2, 7)],
                vec![Articulation::TremoloPicking {
                    subdivision_ticks: 60,
                }],
                false,
            ),
            (
                240,
                &[(2, 7)],
                vec![Articulation::TremoloPicking {
                    subdivision_ticks: 120,
                }],
                false,
            ),
            (240, &[(2, 5)], vec![], false),
            (
                480,
                &[(3, 7)],
                vec![Articulation::Trill {
                    interval_semitones: 2,
                    subdivision_ticks: 60,
                }],
                false,
            ),
            (480, &[(4, 8)], vec![wave(VibratoWidth::Wide)], false),
        ],
        vec![
            (
                480,
                &[(5, 12)],
                vec![harmonic(HarmonicKind::Natural)],
                false,
            ),
            (
                480,
                &[(4, 12)],
                vec![harmonic(HarmonicKind::Natural)],
                false,
            ),
            (480, &[(3, 5)], vec![harmonic(HarmonicKind::Pinch)], false),
            (
                480,
                &[(0, 5)],
                vec![Articulation::PickScrape { direction: down }],
                false,
            ),
        ],
        vec![
            (240, &[(1, 3)], vec![Articulation::LetRing], false),
            (240, &[(3, 0)], vec![Articulation::LetRing], false),
            (480, &[(4, 1)], vec![Articulation::LetRing], false),
            (
                240,
                &[(3, 9)],
                vec![Articulation::SlideIn { direction: up }],
                false,
            ),
            (
                240,
                &[(3, 9)],
                vec![Articulation::SlideOut { direction: down }],
                false,
            ),
            (240, &[(5, 12)], vec![Articulation::Tapping], false),
            (240, &[(0, 0)], vec![Articulation::DeadNote], false),
        ],
        vec![(1920, &[], vec![], false)],
        vec![
            (
                960,
                chord,
                vec![bar(BarKind::DiveBomb, &[(0, 0), (960, -1200)])],
                false,
            ),
            (960, &[], vec![], false),
        ],
        vec![
            (720, &[(1, 5), (2, 7)], vec![Articulation::Staccato], false),
            (240, &[], vec![], false),
            (
                120,
                &[(3, 5)],
                vec![Articulation::PickStroke { direction: down }],
                false,
            ),
            (
                120,
                &[(3, 7)],
                vec![Articulation::PickStroke { direction: up }],
                false,
            ),
            (240, &[(4, 5)], vec![Articulation::GhostNote], false),
            (480, &[], vec![], false),
        ],
    ];
    let tuning = fretforge::music::InstrumentPreset::Guitar6.tuning(false);
    let (mut song, mut track) = fixture(tuning.clone())?;
    track.events.clear();
    song.title = "Technique study".into();
    song.measures = vec![song.measures[0].clone(); measures.len()];
    for (measure, beats) in measures.into_iter().enumerate() {
        let mut offset_ticks = 0;
        let mut tied = false;
        for (duration_ticks, frets, articulations, ties) in beats {
            let mut notes = Vec::new();
            for &(string, fret) in frets {
                let fingering = Fingering { string, fret };
                notes.push(Note {
                    spelling: None,
                    id: Uuid::new_v4(),
                    pitch: tuning.pitch_at(fingering)?,
                    fingering: Some(fingering),
                    velocity: 90,
                    tie_to: None,
                    articulations: articulations.clone(),
                });
            }
            if tied
                && let Some(Event {
                    kind: EventKind::Chord(before),
                    ..
                }) = track.events.last_mut()
            {
                for (before, note) in before.iter_mut().zip(&notes) {
                    before.tie_to = Some(note.id);
                }
            }
            tied = ties;
            track.events.push(Event {
                measure: measure as u32,
                voice: 0,
                offset_ticks,
                duration_ticks,
                kind: if notes.is_empty() {
                    EventKind::Rest
                } else {
                    EventKind::Chord(notes)
                },
            });
            offset_ticks += duration_ticks;
        }
    }
    song.tracks = vec![track];
    let project = Project::new(song);
    project.song.validate()?;
    if let Some(path) = std::env::var_os("FF_STUDY") {
        project.save_new(std::path::Path::new(&path))?;
    }
    Ok(project)
}

#[test]
fn marks_that_last_are_drawn_once_above_the_music() -> TestResult {
    use super::symbols::Symbol;
    let project = techniques_study()?;
    let song = &project.song;
    let score = TabScore::new(song, &song.tracks[0], &Timeline::new(song)).ok_or("score")?;
    let of = |symbol| -> Vec<_> {
        score
            .links
            .iter()
            .filter(|link| link.mark.symbol == symbol)
            .map(|link| (link.start, link.end))
            .collect()
    };
    // Five strings share one movement of the bar and one wave.
    assert_eq!(of(Symbol::Whammy), [(960, 1440)]);
    assert_eq!(of(Symbol::Vibrato), [(1440, 1920)]);
    // Neighbors share one palm mute, up to the rest.
    assert_eq!(of(Symbol::PalmMute), [(1920, 3360)]);
    assert_eq!(of(Symbol::LetRing), [(9600, 10560)]);
    assert_eq!(of(Symbol::Natural), [(7680, 8640)]);
    for shows in [Shows::Tablature, Shows::Both, Shows::Notation] {
        for mode in [Mode::Wrapped, Mode::Horizontal] {
            let config = Options {
                shows,
                ..options(700.0, mode)
            };
            let layout = Layout::new(&score, config, measure_text);
            let scene = Scene {
                score: &score,
                layout: &layout,
                origin: Pos2::ZERO,
                bounds: Rect::from_min_size(Pos2::ZERO, layout.size),
            };
            for system in &layout.systems {
                for line in scene
                    .segments(system, system.range.clone())
                    .filter(|s| s.span)
                {
                    // Above the strings, and never over the staff of the notation.
                    let limit = system.top
                        + if shows == Shows::Notation {
                            system.notes
                        } else {
                            system.staff
                        };
                    assert!(line.y < limit && line.x0 < line.x1);
                    assert!(shows != Shows::Both || line.y > system.top + system.notes);
                }
            }
            // The accent stands once above its chord, and a bend reaches over the top string.
            let marks =
                |measure: usize, column: usize| &layout.measures[measure].columns[column].marks;
            assert_eq!(marks(1, 3).len(), 1);
            assert_eq!(marks(1, 3)[0].notes, 2);
            let arrow = &marks(2, 0)[0];
            assert!(arrow.arrow.is_some() && arrow.rect.top() < 0.0);
            // Tremolo picking crosses the stem below the tablature.
            assert_eq!(marks(3, 0)[0].stem.is_some(), shows == Shows::Tablature);
            let system = &layout.systems[layout.measures[3].system];
            let measure = &layout.measures[3];
            let at = marks(3, 0)[0].rect.center()
                + vec2(
                    measure.x + measure.columns[0].x,
                    system.top + system.staff + layout.stem_shift(system, &marks(3, 0)[0]),
                );
            let hit = layout.hit(&score, at);
            assert!(matches!(
                hit,
                Some(Hit::Mark {
                    measure: 3,
                    column: 0,
                    mark: 0
                })
            ));
        }
    }
    Ok(())
}
