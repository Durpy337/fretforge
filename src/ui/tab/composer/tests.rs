use eframe::egui::{
    Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2,
};
use fretforge::{
    edit::{Length, Place, Technique, bend, grace, has, note_at},
    music::{HarmonicKind, Instrument, Note, Pitch, Song, Track, Tuning, VibratoWidth},
    project::Project,
    transport::State,
};
use uuid::Uuid;

use super::{FretForge, ScoreMark, Workspace};
use crate::ui::projects::Document;

mod library;
mod roll;

struct Page {
    app: FretForge,
    ctx: Context,
    time: f64,
}

impl Page {
    fn new() -> Self {
        let mut song = Song::blank();
        song.measures = vec![song.measures[0].clone(); 4];
        song.tracks.push(guitar());
        let mut app = FretForge::default();
        app.session
            .playback
            .set_song(Some(&song), app.preferences.audio.clone());
        app.session
            .playback
            .use_silent(true, std::time::Instant::now());
        app.session.source = crate::ui::PlaybackSource::Silent;
        app.session.document = Some(Document {
            project: Project::new(song),
            path: None,
            import_source: None,
            changes: Default::default(),
            revision: 0,
        });
        app.preferences.workspace = Workspace::Composer;
        let ctx = Context::default();
        crate::ui::design::initialize(&ctx, crate::ui::preferences::Theme::Dark, true);
        let mut page = Self {
            app,
            ctx,
            time: 0.0,
        };
        page.frame(vec![]);
        page.frame(vec![]);
        page
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.1;
        let modifiers = events
            .iter()
            .find_map(|event| match event {
                Event::Key { modifiers, .. } | Event::MouseWheel { modifiers, .. } => {
                    Some(*modifiers)
                }
                _ => None,
            })
            .unwrap_or_default();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 700.0))),
            time: Some(self.time),
            modifiers,
            events,
            ..RawInput::default()
        };
        let app = &mut self.app;
        let _ = self.ctx.clone().run(input, |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| app.composer(ui));
            app.practice_shortcuts(ctx);
        });
    }

    fn press(&mut self, key: Key, modifiers: Modifiers) {
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        self.frame(vec![event(true), event(false)]);
    }

    fn key(&mut self, key: Key) {
        self.press(key, Modifiers::NONE);
    }

    fn click(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
    }

    fn fret(&self, measure: u32, offset: u32, string: u32) -> Option<u16> {
        let view = self.app.view().unwrap();
        let project = &self.app.session.document.as_ref().unwrap().project;
        note_at(project, view, Place::new(measure, offset), string)
            .map(|note| view.fingering(project, note).unwrap().fret)
    }
}

fn guitar() -> Track {
    let open = [40, 45, 50, 55, 59, 64].map(Pitch).to_vec();
    Track {
        id: Uuid::new_v4(),
        name: "Guitar".into(),
        instrument: Instrument {
            name: "Guitar".into(),
            tuning: Some(Tuning::new(open, 24).unwrap()),
            preset: None,
            library: None,
            sound: None,
        },
        mixer: Default::default(),
        events: Vec::new(),
        articulation_spans: Vec::new(),
        spare: Vec::new(),
        tuplets: Vec::new(),
        performance: None,
    }
}

fn quarter() -> Length {
    Length {
        value: 2,
        ..Length::default()
    }
}

#[test]
fn keys_write_move_and_undo_notes() {
    let mut page = Page::new();
    page.app.session.composer.length = quarter();
    page.app.session.composer.string = 5;
    page.key(Key::Num1);
    page.key(Key::Num2);
    assert_eq!(
        page.fret(0, 0, 5),
        Some(12),
        "two quick digits make one fret"
    );
    page.press(Key::Z, Modifiers::CTRL);
    assert_eq!(page.fret(0, 0, 5), None, "and one step for undo");
    page.press(Key::Y, Modifiers::CTRL);
    assert_eq!(page.fret(0, 0, 5), Some(12));

    page.key(Key::ArrowRight);
    page.key(Key::ArrowDown);
    page.key(Key::Num5);
    assert_eq!(page.fret(0, 480, 4), Some(5));
    page.press(Key::ArrowDown, Modifiers::ALT);
    assert_eq!(page.fret(0, 480, 4), None);
    assert_eq!(
        page.fret(0, 480, 3),
        Some(9),
        "same pitch, next string down"
    );

    // Two digits that are too high leave the first one alone.
    page.key(Key::ArrowRight);
    page.key(Key::Num3);
    page.key(Key::Num9);
    assert!(page.app.session.composer.message.is_some());
    assert_eq!(page.fret(0, 960, 3), Some(3));
    page.key(Key::Delete);
    assert_eq!(page.fret(0, 960, 3), None);
}

#[test]
fn a_typed_pitch_uses_the_suggested_position() {
    let mut page = Page::new();
    page.key(Key::N);
    page.frame(vec![]);
    page.frame(vec![Event::Text("E".into())]);
    // Keys that are also commands belong to the text while it is being typed.
    page.frame(vec![
        Event::Key {
            key: Key::Num3,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        },
        Event::Text("3".into()),
    ]);
    assert!(page.app.session.composer.pitch.is_some());
    page.key(Key::Enter);
    assert!(page.app.session.composer.pitch.is_none());
    assert_eq!((0..6).filter_map(|s| page.fret(0, 0, s)).count(), 1);
    assert!(page.app.session.composer.history.undo_label().is_some());
}

#[test]
fn the_note_box_takes_frets_too() {
    let mut page = Page::new();
    let mut write = |text: &str| {
        page.key(Key::N);
        page.frame(vec![]);
        page.frame(vec![Event::Text(text.into())]);
        page.key(Key::Enter);
        page.frame(vec![]);
    };
    write("4 a");
    write("12E2");
    // Without a string, the one of the cursor is used. A note there is replaced.
    write("3");
    assert_eq!(page.fret(0, 0, 1), Some(4));
    assert_eq!(page.fret(0, 0, 0), Some(3));
    let written = page.app.session.document.as_ref().unwrap().project.clone();
    page.key(Key::N);
    page.frame(vec![]);
    page.frame(vec![Event::Text("40".into())]);
    page.key(Key::Enter);
    page.key(Key::Escape);
    let now = &page.app.session.document.as_ref().unwrap().project;
    assert_eq!(now, &written, "no such fret");
}

#[test]
fn selections_copy_and_paste_between_measures() {
    let mut page = Page::new();
    page.app.session.composer.length = quarter();
    page.app.session.composer.string = 0;
    page.key(Key::Num3);
    page.key(Key::ArrowRight);
    page.key(Key::Num5);
    page.press(Key::ArrowLeft, Modifiers::SHIFT);
    assert!(page.app.session.composer.anchor.is_some());
    page.frame(vec![Event::Copy]);
    page.press(Key::ArrowRight, Modifiers::CTRL);
    assert_eq!(page.app.session.composer.place, Place::new(1, 0));
    page.frame(vec![Event::Paste("anything".into())]);
    assert_eq!(page.fret(1, 0, 0), Some(3));
    assert_eq!(page.fret(1, 480, 0), Some(5));
    page.press(Key::Z, Modifiers::CTRL);
    assert_eq!(page.fret(1, 0, 0), None);
}

#[test]
fn clicks_choose_a_beat_and_the_fretboard_writes_there() {
    let mut page = Page::new();
    page.app.preferences.composer_fretboard = true;
    for _ in 0..8 {
        page.frame(vec![]);
    }
    page.app.session.composer.string = 5;
    page.key(Key::Num0);
    let cursor = page.app.session.composer.viewport.edit_rect.unwrap();
    page.key(Key::ArrowRight);
    page.click(cursor.center());
    assert_eq!(page.app.session.composer.place, Place::new(0, 0));
    assert_eq!(page.app.session.composer.string, 5);
    // The board starts 66 points from the left. Its strings share 170 points above the foot.
    let bottom = page.ctx.content_rect().bottom() - 8.0 - 26.0;
    let gap = 27.0;
    let width = (1200.0 - 16.0 - 86.0) / 24.0;
    let left = 8.0 + 66.0;
    page.click(pos2(left + 4.5 * width, bottom - 4.5 * gap));
    assert_eq!(page.fret(0, 0, 5), None, "the open E moved");
    assert_eq!(page.fret(0, 0, 4), Some(5));
    // A fret with another pitch joins the chord.
    page.click(pos2(left + 1.5 * width, bottom - 0.5 * gap));
    assert_eq!(page.fret(0, 0, 0), Some(2));
}

#[test]
fn the_fretboard_is_mirrored_for_left_handed_players() {
    let mut page = Page::new();
    page.app.preferences.composer_fretboard = true;
    page.app.preferences.neck.left_handed = true;
    for _ in 0..8 {
        page.frame(vec![]);
    }
    let bottom = page.ctx.content_rect().bottom() - 8.0 - 26.0;
    let width = (1200.0 - 16.0 - 86.0) / 24.0;
    let nut = 1200.0 - 8.0 - 66.0;
    page.click(pos2(nut - 4.5 * width, bottom - 4.5 * 27.0));
    assert_eq!(page.fret(0, 0, 4), Some(5));
    // Open strings are at the right of the nut now.
    page.click(pos2(nut + 9.0, bottom - 0.5 * 27.0));
    assert_eq!(page.fret(0, 0, 0), Some(0));
    // Flipped, the lowest string is at the top.
    page.app.preferences.neck.flipped = true;
    page.frame(vec![]);
    page.click(pos2(nut - 0.5 * width, bottom - 4.5 * 27.0));
    assert_eq!(page.fret(0, 0, 1), Some(1));
}

#[test]
fn space_plays_from_the_cursor_and_measures_can_be_added() {
    let mut page = Page::new();
    page.press(Key::ArrowRight, Modifiers::CTRL);
    page.key(Key::Insert);
    let count = |page: &Page| {
        page.app
            .session
            .document
            .as_ref()
            .unwrap()
            .project
            .song
            .measures
            .len()
    };
    assert_eq!(count(&page), 5);
    assert_eq!(page.app.session.composer.place, Place::new(2, 0));
    page.key(Key::Space);
    let playback = &mut page.app.session.playback;
    assert_eq!(playback.state(), State::Playing);
    assert!(playback.progress(std::time::Instant::now()).0 >= 4.0);
    page.key(Key::Space);
    page.press(Key::Z, Modifiers::CTRL);
    assert_eq!(count(&page), 4);
}

#[test]
fn practice_never_edits() {
    let mut page = Page::new();
    page.app.preferences.workspace = Workspace::Practice;
    let ctx = page.ctx.clone();
    let _ = ctx.run(
        RawInput {
            events: vec![Event::Key {
                key: Key::Num5,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..RawInput::default()
        },
        |ctx| page.app.practice_shortcuts(ctx),
    );
    assert!(page.app.session.composer.history.undo_label().is_none());
}

#[test]
fn parts_without_strings_cannot_be_edited() {
    let mut page = Page::new();
    let document = page.app.session.document.as_mut().unwrap();
    document.project.song.tracks[0].instrument.tuning = None;
    page.app.session.generation += 1;
    for key in [Key::Num5, Key::R, Key::Insert, Key::Delete] {
        page.key(key);
    }
    assert!(page.app.session.composer.history.undo_label().is_none());
}

impl Page {
    fn note(&self, measure: u32, offset: u32, string: u32) -> &Note {
        let view = self.app.view().unwrap();
        let project = &self.app.session.document.as_ref().unwrap().project;
        note_at(project, view, Place::new(measure, offset), string).unwrap()
    }

    fn song(&self) -> &Song {
        &self.app.session.document.as_ref().unwrap().project.song
    }

    /// The middle of a mark on the score, found the way the pointer finds it.
    fn mark(&mut self, wanted: ScoreMark) -> Pos2 {
        for y in 0..60 {
            for x in 0..120 {
                let at = pos2(x as f32 * 10.0, 90.0 + y as f32 * 5.0);
                self.frame(vec![Event::PointerMoved(at)]);
                if self.app.session.composer.viewport.hovered_mark == Some(wanted) {
                    return at;
                }
            }
        }
        panic!("no {wanted:?} on the score");
    }
}

#[test]
fn technique_keys_mark_the_selected_note() {
    let mut page = Page::new();
    page.app.session.composer.string = 3;
    page.key(Key::H);
    assert!(page.app.session.composer.message.is_some(), "no note yet");
    page.key(Key::Num5);
    page.key(Key::ArrowRight);
    page.key(Key::Num7);
    page.key(Key::ArrowLeft);
    let bounds = page.app.session.playback.bounds;
    for (key, technique) in [
        (Key::H, Technique::Legato),
        (Key::S, Technique::Slide { picked: false }),
        (Key::V, Technique::Vibrato(VibratoWidth::Narrow)),
        (Key::P, Technique::PalmMute),
        (Key::I, Technique::LetRing),
        (Key::X, Technique::Dead),
        (Key::Y, Technique::Harmonic(HarmonicKind::Natural)),
        (Key::O, Technique::Ghost),
        (Key::Semicolon, Technique::Accent),
        (Key::Exclamationmark, Technique::Staccato),
        (Key::B, Technique::Bend(None)),
    ] {
        page.key(key);
        assert!(has(page.note(0, 0, 3), technique), "{key:?}");
        page.key(key);
        assert!(!has(page.note(0, 0, 3), technique), "{key:?}");
    }
    page.press(Key::S, Modifiers::SHIFT);
    assert!(has(page.note(0, 0, 3), Technique::Slide { picked: true }));
    page.press(Key::V, Modifiers::SHIFT);
    assert!(has(
        page.note(0, 0, 3),
        Technique::Vibrato(VibratoWidth::Wide)
    ));
    assert_eq!(page.app.session.playback.bounds, bounds, "B sets no loop");
    page.key(Key::B);
    assert_eq!(bend(page.note(0, 0, 3)).unwrap().cents, 200);
    page.press(Key::Z, Modifiers::CTRL);
    assert!(bend(page.note(0, 0, 3)).is_none());
}

#[test]
fn a_new_grace_note_can_be_given_its_fret_at_once() {
    let mut page = Page::new();
    page.app.session.composer.length = quarter();
    page.app.session.composer.string = 3;
    page.key(Key::ArrowRight);
    page.key(Key::Num7);
    let main = page.app.session.composer.viewport.edit_rect.unwrap();
    page.key(Key::G);
    assert_eq!(page.app.session.composer.place, Place::new(0, 420));
    page.frame(vec![]);
    let small = page.app.session.composer.viewport.edit_rect.unwrap();
    assert!(
        small.width() < main.width(),
        "the cursor is on the small note"
    );
    assert_eq!(page.fret(0, 420, 3), Some(5));
    page.key(Key::Num4);
    assert_eq!(page.fret(0, 420, 3), Some(4));
    let main = page.note(0, 480, 3).id;
    let track = &page.song().tracks[0];
    assert!(grace(track, main).is_some());
    page.key(Key::G);
    assert_eq!(page.app.session.composer.place, Place::new(0, 480));
    assert_eq!(page.fret(0, 420, 3), None);
}

#[test]
fn clicking_the_marks_changes_tempo_and_time_signature() {
    let mut page = Page::new();
    let at = page.mark(ScoreMark::Tempo(0));
    page.click(at);
    assert!(page.app.composer_box_open());
    page.frame(vec![]);
    // The old number is selected, so typing replaces it. No digit reaches the score.
    page.frame(vec![
        Event::Key {
            key: Key::Num9,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        },
        Event::Text("95".into()),
    ]);
    page.key(Key::Enter);
    assert!(!page.app.composer_box_open());
    assert_eq!(page.song().tempos[0].milli_bpm, 95_000);
    assert!(page.song().tracks[0].events.is_empty());

    let at = page.mark(ScoreMark::Meter(0));
    page.click(at);
    assert!(page.app.composer_box_open());
    page.key(Key::B);
    page.key(Key::Num5);
    assert!(
        page.song().tracks[0].events.is_empty(),
        "the box has the keys"
    );
    page.key(Key::Escape);
    assert!(!page.app.composer_box_open());
    page.press(Key::Z, Modifiers::CTRL);
    assert_eq!(page.song().tempos, Song::blank().tempos);
}

#[test]
fn tempo_editor_changes_can_be_undone_here() {
    let mut page = Page::new();
    let before = page.song().tempos.clone();
    let mut after = before.clone();
    after[0].milli_bpm = 90_000;
    page.app
        .apply_tempo_map(after.clone(), std::time::Instant::now())
        .unwrap();
    assert_eq!(page.song().tempos, after);
    page.press(Key::Z, Modifiers::CTRL);
    assert_eq!(page.song().tempos, before);
    page.press(Key::Y, Modifiers::CTRL);
    assert_eq!(page.song().tempos, after);
}

#[test]
fn the_key_is_changed_from_the_staff_and_notes_switch_their_name() {
    let mut page = Page::new();
    page.app.preferences.tablature.shows = crate::ui::tab::layout::Shows::Both;
    page.frame(vec![]);
    let at = page.mark(ScoreMark::Key(0));
    page.click(at);
    assert!(page.app.composer_box_open(), "C major can be clicked too");
    page.key(Key::Escape);
    assert!(!page.app.composer_box_open());

    page.app.session.composer.string = 1;
    page.key(Key::J);
    assert!(page.app.session.composer.message.is_some(), "no note yet");
    page.key(Key::Num4);
    let spelling = |page: &Page| page.note(0, 0, 1).spelling;
    page.key(Key::J);
    assert_eq!(spelling(&page), Some(-1), "D flat");
    page.key(Key::J);
    assert_eq!(spelling(&page), None);
    page.press(Key::Z, Modifiers::CTRL);
    assert_eq!(spelling(&page), Some(-1));
}

/// Where a line or space of the staff is at a beat of the first measure.
fn staff_spot(page: &mut Page, tick: u64, step: i32) -> Pos2 {
    for x in 0..240 {
        for y in 0..140 {
            let at = pos2(x as f32 * 5.0, 90.0 + y as f32 * 3.0);
            page.frame(vec![Event::PointerMoved(at)]);
            let staff = page.app.session.composer.viewport.staff;
            if staff.is_some_and(|p| p.measure == 0 && p.step == step && p.tick.abs_diff(tick) < 30)
            {
                return at;
            }
        }
    }
    panic!("nothing on the staff at {tick}");
}

#[test]
fn clicking_the_staff_writes_and_dragging_changes_the_pitch() {
    use crate::ui::tab::layout::Shows;
    for shows in [Shows::Both, Shows::Notation] {
        let mut page = Page::new();
        page.app.preferences.tablature.shows = shows;
        page.app.session.composer.length = quarter();
        page.frame(vec![]);
        // The second line from the top is D, written an octave above its sound.
        let at = staff_spot(&mut page, 0, 6);
        assert!(page.song().tracks[0].events.is_empty(), "only a preview");
        page.click(at);
        let written = |page: &Page| -> Vec<Pitch> {
            page.song().tracks[0]
                .events
                .iter()
                .flat_map(super::notes)
                .map(|note| note.pitch)
                .collect()
        };
        assert_eq!(written(&page), [Pitch(62)]);
        assert_eq!(page.app.session.composer.place, Place::new(0, 0));
        let string = page.app.session.composer.string;
        assert!(page.fret(0, 0, string).is_some(), "the cursor is on it");

        // The lowest string is in reach too, although nothing is written there yet.
        staff_spot(&mut page, 480, -7);

        let drag = |page: &mut Page, by: f32, sideways: f32| {
            page.frame(vec![]);
            let (head, gap) = page.app.session.composer.viewport.first_head().unwrap();
            let by = by * gap;
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            page.frame(vec![Event::PointerMoved(head)]);
            page.frame(vec![button(head, true)]);
            for part in 1..=4 {
                let part = part as f32 / 4.0;
                let to = head + vec2(sideways * part, by * part);
                page.frame(vec![Event::PointerMoved(to)]);
            }
            page.frame(vec![button(head + vec2(sideways, by), false)]);
        };
        let changes = page.app.session.composer.history.changes();
        // Two spaces up, from D to A.
        drag(&mut page, -2.0, 0.0);
        assert_eq!(written(&page), [Pitch(69)]);
        assert_eq!(page.app.session.composer.history.changes(), changes + 1);
        page.press(Key::Z, Modifiers::CTRL);
        assert_eq!(written(&page), [Pitch(62)]);
        drag(&mut page, 0.0, 200.0);
        assert_eq!(written(&page), [Pitch(62)], "sideways only selects");
        assert!(page.app.session.composer.anchor.is_some());

        page.key(Key::Escape);
        page.press(Key::ArrowLeft, Modifiers::CTRL);
        page.press(Key::ArrowLeft, Modifiers::CTRL);
        page.press(Key::ArrowUp, Modifiers::CTRL);
        assert_eq!(written(&page), [Pitch(63)]);
        page.press(Key::ArrowDown, Modifiers::CTRL | Modifiers::SHIFT);
        assert_eq!(written(&page), [Pitch(51)]);
    }
}

#[test]
fn a_tempo_can_be_given_to_only_some_measures() {
    let mut page = Page::new();
    let before = page.song().tempos.clone();
    let ticks = |page: &Page| -> Vec<_> {
        let tempos = page.song().tempos.iter();
        tempos.map(|tempo| (tempo.tick, tempo.milli_bpm)).collect()
    };
    let speed = before[0].milli_bpm;
    page.press(Key::ArrowRight, Modifiers::CTRL);
    let ctx = page.ctx.clone();
    page.app.composer_command(&ctx, super::Command::Tempo);
    page.frame(vec![]);
    page.frame(vec![Event::Text("204".into())]);
    page.key(Key::Enter);
    assert_eq!(ticks(&page), [(0, speed), (1920, 204_000)], "until next");
    page.press(Key::Z, Modifiers::CTRL);
    assert_eq!(page.song().tempos, before);

    // Two chosen measures change on their own.
    page.app.open_tempo_box(1, 2);
    page.frame(vec![]);
    for (key, digit) in [(Key::Num2, "2"), (Key::Num0, "0"), (Key::Num4, "4")] {
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        page.frame(vec![event(true), Event::Text(digit.into())]);
        page.frame(vec![event(false)]);
        page.frame(vec![]);
    }
    page.key(Key::Enter);
    let both = [(0, speed), (1920, 204_000), (5760, speed)];
    assert_eq!(ticks(&page), both);
}

#[test]
fn a_sideways_score_ends_above_the_fretboard_label() {
    use crate::ui::tab::{layout::Mode, neck::RISE};
    let mut page = Page::new();
    let bottom = |page: &mut Page| {
        for _ in 0..4 {
            page.frame(vec![]);
        }
        page.app.session.composer.viewport.area().unwrap().bottom()
    };
    let wrapped = bottom(&mut page);
    page.app.preferences.tablature.mode = Mode::Horizontal;
    assert_eq!(bottom(&mut page), wrapped, "everything fits");
    for _ in 0..16 {
        page.key(Key::Insert);
    }
    assert_eq!(bottom(&mut page), wrapped - RISE);
}
