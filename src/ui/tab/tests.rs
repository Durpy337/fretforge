use eframe::egui::{Pos2, Rect, Vec2, pos2, vec2};
use fretforge::{
    music::{
        Articulation, Event, EventKind, Fingering, InstrumentPreset, Note, Pitch, Song, Track,
        Tuning,
    },
    project::Project,
    transport::Timeline,
};
use uuid::Uuid;

use super::{
    layout::{Hit, Layout, Mode, Options, Rhythm, Techniques, zoom},
    paint::Scene,
    score::TabScore,
    viewport::{Cache, follow_goal},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn demo() -> Result<Project, fretforge::project::ProjectError> {
    Project::from_bytes(include_bytes!("../../../assets/copper-switchyard.ffsong"))
}

fn options(width: f32, mode: Mode) -> Options {
    Options {
        width,
        zoom: 1.0,
        mode,
        techniques: Techniques::Full,
        source_effects: true,
        rhythm: true,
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
        assert!(glyphs[1].rect.width() > glyphs[0].rect.width());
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
fn hit_testing_articulation_lanes_and_seek_interpolation() -> TestResult {
    let mut project = demo()?;
    let track = &mut project.song.tracks[0];
    if let EventKind::Chord(notes) = &mut track.events[0].kind {
        notes[0]
            .articulations
            .extend([Articulation::Accent, Articulation::PalmMute]);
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
    assert!(cache.interpret(1, &p.song, &p.song.tracks[0], &timeline));
    cache
        .layout(options, measure_text)
        .ok_or("initial layout")?;
    assert!(cache.interpret(1, &p.song, &p.song.tracks[0], &timeline));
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
    assert!(cache.interpret(2, &p.song, &p.song.tracks[0], &timeline));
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
    use fretforge::transport::State;
    let mut practice = super::Practice::default();
    let mut display = super::Display::default();
    practice.viewport.suspended = true;
    practice.workspace_changed(
        Some(Workspace::Mixer),
        Workspace::Practice,
        State::Paused,
        &display,
    );
    assert!(practice.viewport.suspended);
    display.auto_follow = false;
    practice.workspace_changed(
        Some(Workspace::Mixer),
        Workspace::Practice,
        State::Playing,
        &display,
    );
    assert!(practice.viewport.suspended && !practice.viewport.reveal);
    display.auto_follow = true;
    practice.workspace_changed(
        Some(Workspace::Mixer),
        Workspace::Practice,
        State::Playing,
        &display,
    );
    assert!(!practice.viewport.suspended && practice.viewport.reveal);
    practice.viewport.suspended = true;
    practice.viewport.reveal = false;
    practice.workspace_changed(
        Some(Workspace::Practice),
        Workspace::Practice,
        State::Playing,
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
            assert!(tie.control.unwrap().y > tie.from.y);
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
            .interpret(1, song, &song.tracks[0], &timeline)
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
                viewport.show(ui, &display, pos, true);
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
            .find(|column| column.tick == score.measures[1].start + 465)
            .ok_or("grace geometry")?;
        assert!(g.glyphs[0].grace);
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
            .position(|col| col.offset == 465)
            .unwrap();
        assert!(layout.measures[1].columns[grace_column].rhythm.is_empty());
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
