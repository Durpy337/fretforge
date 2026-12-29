//! The fretboard of Practice. It shows the notes that sound, with their stored fingerings.
use std::{
    collections::{HashMap, HashSet},
    time::Instant,
};

use eframe::egui::{Rect, Ui};
use fretforge::{
    music::{EventKind, Note, Tick, Track},
    transport::{Position, State, Timeline},
};
use uuid::Uuid;

use super::{
    FretForge,
    glow::{Frame, Glow, Spans},
    neck::{self, Board},
    score, tuning,
};
use crate::ui::design::{self, Palette};

/// What the user chose for the fretboard of Practice.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(in crate::ui) struct Options {
    pub open: bool,
    /// Also shows the notes that come next.
    pub upcoming: bool,
    /// Numbers every fret.
    pub labels: bool,
    /// Names the notes instead of their frets.
    pub pitches: bool,
    pub height: f32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            open: false,
            upcoming: false,
            labels: true,
            pitches: false,
            height: neck::HEIGHT,
        }
    }
}

/// Below this height a neck would cover the tablature.
const ROOM: f32 = 184.0;
const HEIGHTS: std::ops::RangeInclusive<f32> = 70.0..=240.0;

/// How long the ring of a new note takes to close, in seconds.
const ATTACK: f64 = 0.16;

/// Where a recording is in the score.
pub(super) struct Cue {
    pub position: Option<Position>,
    pub expanded: Option<Tick>,
    pub playing: bool,
    pub jump: bool,
}

/// What is remembered of the shown part.
#[derive(Default)]
pub(super) struct Fretboard {
    key: Option<(u64, Uuid)>,
    measures: Vec<Vec<usize>>,
    /// The same timing as the lit numbers of the tablature.
    spans: Spans,
    glow: Glow,
    /// Event, note and onset. Notes that continue a tie have no onset of their own.
    notes: HashMap<Uuid, (usize, usize, Option<Tick>)>,
    start: u16,
}

/// A note that sounds or fades out.
struct Lit<'a> {
    note: &'a Note,
    /// 1 while it sounds.
    level: f32,
    /// 1 when it is picked, then quickly down to 0.
    attack: f32,
}

fn chord(track: &Track, event: usize) -> &[Note] {
    match &track.events[event].kind {
        EventKind::Chord(notes) => notes,
        EventKind::Rest => &[],
    }
}

impl Fretboard {
    fn prepare(&mut self, generation: u64, track: &Track, timeline: &Timeline) {
        if self.key == Some((generation, track.id)) {
            return;
        }
        *self = Self {
            key: Some((generation, track.id)),
            measures: vec![Vec::new(); timeline.starts().len().saturating_sub(1)],
            ..Self::default()
        };
        let all = || (0..track.events.len()).flat_map(|event| chord(track, event));
        let tied: HashSet<_> = all().filter_map(|note| note.tie_to).collect();
        let mut spans = Vec::new();
        for (index, event) in track.events.iter().enumerate() {
            self.measures[event.measure as usize].push(index);
            let start = timeline.starts()[event.measure as usize] + Tick::from(event.offset_ticks);
            for (place, note) in chord(track, index).iter().enumerate() {
                spans.push((start, start + Tick::from(event.duration_ticks), note.id));
                let onset = (!tied.contains(&note.id)).then_some(start);
                self.notes.insert(note.id, (index, place, onset));
            }
        }
        self.spans = Spans::new(spans);
    }

    /// The notes that sound or fade out. A string shows only its latest note.
    fn lit<'a>(&mut self, track: &'a Track, frame: Frame) -> Vec<Lit<'a>> {
        let Some(tick) = frame.tick else {
            self.glow.clear();
            return Vec::new();
        };
        let second = f64::from(frame.milli_bpm) / 60_000.0 * 480.0;
        let levels = self.glow.advance(&self.spans, frame);
        let mut lit: Vec<_> = levels
            .into_iter()
            .filter_map(|(id, level)| {
                let (event, place, onset) = *self.notes.get(&id)?;
                let since = onset.map_or(f64::MAX, |onset| (tick - onset as f64) / second);
                let attack = if frame.fade && level == 1.0 {
                    (1.0 - since / ATTACK).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };
                let note = &chord(track, event)[place];
                Some((
                    event,
                    Lit {
                        note,
                        level,
                        attack,
                    },
                ))
            })
            .collect();
        lit.sort_by(|(a, x), (b, y)| y.level.total_cmp(&x.level).then(b.cmp(a)));
        let mut strings = HashSet::new();
        lit.into_iter()
            .map(|(_, lit)| lit)
            .filter(|lit| {
                let string = lit.note.fingering.map(|at| at.string);
                string.is_none_or(|string| strings.insert(string))
            })
            .collect()
    }

    /// The notes that come next, also from the next measure.
    fn upcoming<'a>(
        &self,
        track: &'a Track,
        timeline: &Timeline,
        pos: Position,
        next_measure: Option<usize>,
    ) -> Vec<&'a Note> {
        let offset = pos.tick - timeline.starts()[pos.measure] as f64;
        let first = |measure: usize, after: f64| {
            let events = self.measures.get(measure)?.iter().copied().filter(|event| {
                f64::from(track.events[*event].offset_ticks) > after
                    && !chord(track, *event).is_empty()
            });
            let next = events
                .clone()
                .map(|event| track.events[event].offset_ticks)
                .min()?;
            let notes = events.filter(|event| track.events[*event].offset_ticks == next);
            Some(notes.flat_map(|event| chord(track, event)).collect())
        };
        first(pos.measure, offset)
            .or_else(|| first(next_measure?, -1.0))
            .unwrap_or_default()
    }
}

impl FretForge {
    /// Draws the fretboard below the page and returns where the page ends. It follows `recording`,
    /// or else Synth and Silent.
    pub(super) fn practice_fretboard(
        &mut self,
        ui: &mut Ui,
        full: Rect,
        recording: Option<Cue>,
        now: Instant,
    ) -> f32 {
        let Some(document) = &self.session.document else {
            return full.bottom();
        };
        let viewer = &mut self.session.practice;
        let Some(track) = document.project.song.tracks.get(viewer.track) else {
            return full.bottom();
        };
        let active = tuning::selected(
            &document.project.arrangements,
            &self.session.personal.arrangements,
            track.id,
        );
        let capo = viewer.tuning.visual(track, active).map_or(0, |a| a.capo);
        let (track, revision) = viewer.tuning.displayed(track, active);
        let playback = &mut self.session.playback;
        let (position, next, playing, jump) = match recording {
            Some(cue) => {
                let practice = &self.session.video.practice;
                let order = playback.sync_order().zip(cue.expanded);
                let next = order.and_then(|(order, tick)| practice.next_measure(order, tick));
                (cue.position, next, cue.playing, cue.jump)
            }
            None => (
                playback.position(now),
                playback.next_written_measure(now),
                playback.state() == State::Playing,
                false,
            ),
        };
        let options = &mut self.preferences.practice_fretboard;
        options.height = if options.height.is_finite() {
            options.height.clamp(*HEIGHTS.start(), *HEIGHTS.end())
        } else {
            neck::HEIGHT
        };
        let tuning = track.instrument.tuning.as_ref();
        let strings = tuning
            .filter(|_| full.height() >= ROOM)
            .map(|tuning| score::string_order(tuning.open_strings()))
            .unwrap_or_default();
        let dock = neck::dock(
            ui,
            "practice_fretboard",
            full,
            options.open,
            strings.len(),
            options.height,
        );
        if dock.pressed {
            options.open = !options.open;
        }
        let Some((mut inside, rect, gap)) = dock.inside else {
            return dock.edge;
        };
        let ui = &mut inside;
        let upcoming = options.upcoming;
        let turn = &mut self.preferences.neck;
        let mut controls = |ui: &mut Ui| {
            turn.controls(ui);
            ui.separator();
            design::checkbox(ui, &mut options.upcoming, "Upcoming notes");
            design::checkbox(ui, &mut options.labels, "Fret labels");
            design::checkbox(ui, &mut options.pitches, "Pitch labels");
            ui.add(
                eframe::egui::DragValue::new(&mut options.height)
                    .range(HEIGHTS)
                    .max_decimals(0)
                    .prefix("Height "),
            );
        };
        let Some(tuning) = tuning.filter(|_| !strings.is_empty()) else {
            let why = if tuning.is_none() {
                "No fretted tuning"
            } else {
                "Needs a larger window"
            };
            neck::header(ui, rect, why.into(), &[], None);
            return dock.edge;
        };
        // The empty neck stays, so nothing jumps when a video leaves its synced part.
        let timeline = playback.timeline();
        let key = self.session.generation.wrapping_add(revision);
        let fretboard = &mut viewer.fretboard;
        fretboard.prepare(key, track, timeline);
        let lit = fretboard.lit(
            track,
            Frame {
                tick: position.map(|position| position.tick),
                milli_bpm: position.map_or(120_000, |position| position.milli_bpm),
                jump,
                now: ui.input(|input| input.time),
                fade: playing && ui.style().animation_time > 0.0,
            },
        );
        let upcoming = position
            .filter(|_| upcoming)
            .map(|position| fretboard.upcoming(track, timeline, position, next))
            .unwrap_or_default();
        let held = || {
            let lit = lit.iter().filter(|lit| lit.level == 1.0);
            lit.map(|lit| lit.note).chain(upcoming.iter().copied())
        };
        let unresolved = held().filter(|note| note.fingering.is_none()).count();
        let (title, mut facts) = if unresolved > 0 {
            let notes = design::count(unresolved, "note");
            let have = if unresolved == 1 { "has" } else { "have" };
            (format!("{notes} {have} no stored fingering."), Vec::new())
        } else if position.is_none() {
            ("Video not synced here".into(), Vec::new())
        } else {
            let strings = design::count(strings.len(), "string");
            let frets = design::count(tuning.fret_count(), "playable fret");
            (format!("{strings} \u{b7} {frets}"), Vec::new())
        };
        if capo > 0 {
            facts.push(format!("Capo {capo}"));
        }
        neck::header(ui, rect, title, &facts, Some(&mut controls));
        let turn = self.preferences.neck;
        let options = self.preferences.practice_fretboard;
        let mut board = Board::new(rect, gap, tuning, &strings, turn);
        let frets = || {
            let frets = held().filter_map(|note| note.fingering);
            frets.map(|at| at.fret).filter(|fret| *fret > 0)
        };
        let span = frets().min().zip(frets().max());
        board.follow(&mut viewer.fretboard.start, span, 2);
        board.paint(ui, capo, None, options.labels);
        let p = Palette::of(ui);
        let text = |note: &Note, fret: u16| {
            if options.pitches {
                note.pitch.to_string()
            } else {
                fret.to_string()
            }
        };
        // Sounding notes cover the ones that come next.
        for note in &upcoming {
            if let Some(at) = note.fingering {
                board.dot(ui, at, text(note, at.fret), (p.canvas, p.marker, p.text));
            }
        }
        for lit in lit.iter().rev() {
            let Some(at) = lit.note.fingering else {
                continue;
            };
            // A note that comes next is clearer than the rest of an old one.
            if lit.level < 1.0 && upcoming.iter().any(|note| note.fingering == Some(at)) {
                continue;
            }
            if let Some(center) = board.center(at).filter(|_| lit.attack > 0.0) {
                let reach = 2.0 + 6.0 * lit.attack;
                let ink = p.playback.gamma_multiply(0.55 * lit.attack);
                ui.painter()
                    .circle_filled(center, board.radius() + reach, ink);
            }
            let fade = |color: eframe::egui::Color32| color.gamma_multiply(lit.level);
            let colors = (fade(p.playback), fade(p.playback), fade(p.canvas));
            board.dot(ui, at, text(lit.note, at.fret), colors);
        }
        dock.edge
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{CentralPanel, Context, Pos2, RawInput, Shape, vec2};
    use fretforge::project::Project;

    use crate::ui::{PlaybackSource, projects::Document};

    /// The texts of the Practice page, with the height of their centers.
    fn page(app: &mut FretForge, ctx: &Context) -> Vec<(String, f32)> {
        let mut texts = Vec::new();
        // The fretboard slides in, so only the last frame counts.
        for frame in 0..8 {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960.0, 540.0))),
                time: Some(f64::from(frame) * 0.1),
                ..RawInput::default()
            };
            let output = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| app.practice(ui));
            });
            let shown = output.shapes.iter().filter_map(|shape| match &shape.shape {
                Shape::Text(text) => {
                    let rect = text.visual_bounding_rect();
                    let inside = shape.clip_rect.contains_rect(rect);
                    inside.then(|| (text.galley.text().to_owned(), rect.center().y))
                }
                _ => None,
            });
            texts = shown.collect();
        }
        texts
    }

    #[test]
    fn the_fretboard_is_docked_below_the_score_and_shows_every_string() {
        let bytes = include_bytes!("../../../tests/fixtures/switchyard-study.ffsong");
        let project = Project::from_bytes(bytes).unwrap();
        let mut app = FretForge::default();
        let song = &project.song;
        let playback = &mut app.session.playback;
        playback.set_song(Some(song), app.preferences.audio.clone());
        playback.use_silent(true, Instant::now());
        app.session.source = PlaybackSource::Silent;
        app.session.document = Some(Document {
            project,
            path: None,
            import_source: None,
            changes: Default::default(),
            revision: 0,
        });
        let ctx = Context::default();
        design::initialize(&ctx, crate::ui::preferences::Theme::Dark, true);
        let has = |texts: &[(String, f32)], name: &str| texts.iter().any(|(text, _)| text == name);

        let closed = page(&mut app, &ctx);
        assert!(has(&closed, "Show Fretboard"));
        assert!(!has(&closed, "Options"));

        app.preferences.practice_fretboard.open = true;
        let open = page(&mut app, &ctx);
        let options = open.iter().find(|(text, _)| text == "Options").unwrap().1;
        for name in ["E4", "B1"] {
            let below = |(text, y): &(String, f32)| text == name && *y > options;
            assert!(open.iter().any(below), "string {name} is clipped");
        }

        // Without a synced position the neck stays, but it is empty.
        app.session.source = PlaybackSource::YouTube;
        let recording = page(&mut app, &ctx);
        assert!(has(&recording, "Hide Fretboard"));
        assert!(has(&recording, "Options"));
        assert!(has(&recording, "Video not synced here"));

        // A synced one marks its own notes, wherever Synth is.
        let playback = &app.session.playback;
        let song = &app.session.document.as_ref().unwrap().project.song;
        let event = song.tracks[0]
            .events
            .iter()
            .find_map(|event| match &event.kind {
                EventKind::Chord(notes) if event.measure > 1 => Some((event, notes)),
                _ => None,
            });
        let (event, notes) = event.unwrap();
        let start = playback.timeline().starts()[event.measure as usize];
        let tick = start + Tick::from(event.offset_ticks);
        let position = playback.timeline().position(tick as f64);
        let fret = notes[0].fingering.unwrap().fret.to_string();
        app.preferences.practice_fretboard.labels = false;
        let mut texts = |cue, height| {
            let mut texts = Vec::new();
            for frame in 0..8 {
                let input = RawInput {
                    time: Some(10.0 + f64::from(frame) * 0.1),
                    ..RawInput::default()
                };
                let output = ctx.run(input, |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let full = Rect::from_min_size(Pos2::ZERO, vec2(700.0, height));
                        let (position, expanded) = cue;
                        let cue = Cue {
                            position,
                            expanded,
                            playing: false,
                            jump: false,
                        };
                        app.practice_fretboard(ui, full, Some(cue), Instant::now());
                    });
                });
                let shapes = output.shapes.iter();
                texts = shapes
                    .filter_map(|shape| match &shape.shape {
                        Shape::Text(text) => Some(text.galley.text().to_owned()),
                        _ => None,
                    })
                    .collect();
            }
            texts
        };
        let synced = texts((position, Some(tick)), 500.0);
        let empty = texts((None, None), 500.0);
        let count = |texts: &[String]| texts.iter().filter(|text| **text == fret).count();
        assert!(count(&synced) > count(&empty));
        let tight = texts((position, Some(tick)), 150.0);
        assert!(tight.iter().any(|text| text == "Needs a larger window"));
        app.preferences.practice_fretboard.labels = true;

        // The sync tools keep their own column, and the label is in the middle of the score.
        app.session.source = PlaybackSource::Silent;
        let page_rect = Rect::from_min_max(Pos2::ZERO, eframe::egui::pos2(960.0, 540.0));
        let beside = Rect::from_min_max(page_rect.min, eframe::egui::pos2(600.0, 540.0));
        let below = Rect::from_min_max(page_rect.min, eframe::egui::pos2(960.0, 260.0));
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ui.set_clip_rect(page_rect);
                let place = |score| app.fretboard_place(ui, page_rect, page_rect, score, true);
                assert_eq!(place(page_rect), page_rect);
                assert_eq!(place(beside).right(), 604.0);
                assert_eq!(place(beside).bottom(), 540.0);
                assert_eq!(place(below).bottom(), 260.0 - neck::NOTCH);
                assert_eq!(place(below).right(), 960.0);
            });
        });

        app.session.practice.focus = true;
        assert!(!has(&page(&mut app, &ctx), "Hide Fretboard"));
    }

    #[test]
    fn notes_light_with_the_tablature_and_every_pick_shows() {
        use super::super::score::TabScore;
        let bytes = include_bytes!("../../../tests/fixtures/switchyard-study.ffsong");
        let project = Project::from_bytes(bytes).unwrap();
        let (song, track) = (&project.song, &project.song.tracks[0]);
        let timeline = Timeline::new(song);
        let score = TabScore::new(song, track, &timeline).unwrap();
        let (mut board, mut glow) = (Fretboard::default(), Glow::default());
        board.prepare(1, track, &timeline);
        let mut picks = HashSet::new();
        let mut tick = 0.0;
        while tick < timeline.end() as f64 {
            let frame = Frame {
                tick: Some(tick),
                milli_bpm: 120_000,
                jump: false,
                now: tick / 960.0,
                fade: true,
            };
            let numbers = glow.advance(&score.spans, frame);
            let numbers: HashSet<_> = numbers
                .into_iter()
                .filter_map(|(note, level)| (level == 1.0).then_some(note))
                .collect();
            let lit = board.lit(track, frame);
            let held = lit.iter().filter(|lit| lit.level == 1.0);
            let held: HashSet<_> = held.map(|lit| lit.note.id).collect();
            assert!(held.is_subset(&numbers));
            // The tablature also lights the first number of a tie, and older notes on a string.
            let string = |id: &Uuid| {
                let (event, place, _) = board.notes[id];
                chord(track, event)[place].fingering.map(|at| at.string)
            };
            for id in numbers.difference(&held) {
                assert!(held.iter().any(|other| string(other) == string(id)));
            }
            picks.extend(
                lit.iter()
                    .filter(|lit| lit.attack > 0.5)
                    .map(|lit| lit.note.id),
            );
            tick += 16.0;
        }
        let struck = board.notes.values().filter(|(.., onset)| onset.is_some());
        assert_eq!(picks.len(), struck.count());
    }
}
