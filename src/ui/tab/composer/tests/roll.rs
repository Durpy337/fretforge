//! The piano roll page: mouse, keys and what it shares with the tablature.
use fretforge::{
    edit::{self, Block, blocks},
    music::ChannelPerformance,
};

use super::*;

impl Page {
    fn roll() -> Self {
        let mut page = Self::new();
        page.app.session.composer.length = Length {
            value: 2,
            ..Length::default()
        };
        page.app.toggle_roll();
        page.frame(vec![]);
        page.frame(vec![]);
        page
    }

    fn project(&self) -> &Project {
        &self.app.session.document.as_ref().unwrap().project
    }

    /// Start, end, pitch and loudness of every note.
    fn sounds(&self) -> Vec<(u64, u64, i16, u8)> {
        blocks(self.project(), self.app.view().unwrap())
            .iter()
            .map(|note| (note.start, note.end, note.pitch.0, note.velocity))
            .collect()
    }

    /// The middle of a pitch, a little after a tick.
    fn at(&self, tick: u64, pitch: i16) -> Pos2 {
        let (scale, _) = self.app.session.composer.roll.drawn.unwrap();
        pos2(scale.x(tick as f64) + 4.0, scale.y(pitch) + scale.row / 2.0)
    }

    fn button(&mut self, at: Pos2, pressed: bool, modifiers: Modifiers) {
        self.frame(vec![Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        }]);
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.frame(vec![Event::PointerMoved(from)]);
        self.button(from, true, Modifiers::NONE);
        self.frame(vec![Event::PointerMoved(from + (to - from) / 2.0)]);
        self.frame(vec![Event::PointerMoved(to)]);
        self.button(to, false, Modifiers::NONE);
        self.frame(vec![]);
    }

    fn picked(&self) -> usize {
        self.app.session.composer.roll.picked.len()
    }
}

const CTRL: Modifiers = Modifiers::CTRL;

#[test]
fn clicking_writes_and_dragging_moves_resizes_and_selects() {
    let mut page = Page::roll();
    page.click(page.at(480, 52));
    assert_eq!(page.sounds(), [(480, 960, 52, 95)]);
    assert_eq!(page.picked(), 1);
    // Clicking the note again selects it instead of writing another.
    page.click(page.at(600, 52));
    assert_eq!(page.sounds().len(), 1);
    page.drag(page.at(600, 52), page.at(840, 55));
    assert_eq!(page.sounds(), [(720, 1200, 55, 95)]);
    let edge = page.at(1200, 55) - vec2(7.0, 0.0);
    page.drag(edge, edge + (page.at(1440, 55) - page.at(1200, 55)));
    assert_eq!(page.sounds(), [(720, 1440, 55, 95)]);
    page.click(page.at(1440, 60));
    page.drag(page.at(480, 63), page.at(1560, 50));
    assert_eq!(page.picked(), 2);
    page.key(Key::Delete);
    assert!(page.sounds().is_empty());
    page.press(Key::Z, CTRL);
    assert_eq!(page.sounds().len(), 2);
    assert_eq!(page.picked(), 0);
}

#[test]
fn a_canceled_drag_changes_nothing() {
    let mut page = Page::roll();
    page.click(page.at(0, 52));
    let before = page.project().clone();
    let from = page.at(120, 52);
    page.button(from, true, Modifiers::NONE);
    page.frame(vec![Event::PointerMoved(page.at(960, 60))]);
    page.key(Key::Escape);
    page.button(page.at(960, 60), false, Modifiers::NONE);
    page.frame(vec![]);
    assert_eq!(page.project(), &before);
}

#[test]
fn unplayable_pitches_are_refused_with_a_message() {
    let mut page = Page::roll();
    let (scale, _) = page.app.session.composer.roll.drawn.unwrap();
    let write = |page: &mut Page, pitch| {
        let ctx = page.ctx.clone();
        let view = page.app.view().unwrap();
        page.app.write_pitch(&ctx, view, 0, pitch, None)
    };
    assert!(!write(&mut page, scale.high));
    assert!(page.sounds().is_empty());
    let (text, _) = page.app.session.composer.message.as_ref().unwrap();
    assert!(text.contains("can't be played"), "{text}");
}

#[test]
fn keys_write_move_and_tidy_notes() {
    let mut page = Page::roll();
    page.click(page.at(0, 52));
    page.press(Key::ArrowUp, CTRL);
    page.press(Key::ArrowUp, Modifiers::CTRL | Modifiers::SHIFT);
    page.press(Key::ArrowDown, CTRL);
    assert_eq!(page.sounds(), [(0, 480, 64, 95)]);
    page.press(Key::ArrowRight, Modifiers::ALT);
    assert_eq!(page.sounds(), [(120, 600, 64, 95)]);
    page.press(Key::ArrowLeft, Modifiers::ALT);
    page.app.session.composer.roll.grid = 480;
    page.key(Key::ArrowRight);
    assert_eq!(page.picked(), 0, "the cursor left the note");
    page.key(Key::ArrowDown);
    page.key(Key::Enter);
    assert_eq!(page.sounds()[1], (480, 960, 63, 95));
    page.key(Key::Enter);
    assert_eq!(page.sounds().len(), 2, "one note per place and pitch");
    // Digits belong to the tablature.
    page.key(Key::Num5);
    assert_eq!(page.sounds().len(), 2);
    page.press(Key::ArrowLeft, Modifiers::SHIFT);
    assert_eq!(page.picked(), 2);
    page.press(Key::ArrowDown, CTRL);
    assert_eq!(page.sounds()[0].2, 63);
    assert_eq!(page.sounds()[1].2, 62);
}

#[test]
fn both_views_share_the_selection_techniques_and_clipboard() {
    let mut page = Page::new();
    for (offset, fret) in [(0, Key::Num5), (480, Key::Num7)] {
        page.app.session.composer.place = Place::new(0, offset);
        page.key(fret);
    }
    page.app.toggle_roll();
    page.frame(vec![]);
    assert_eq!(page.picked(), 1);
    page.key(Key::P);
    page.app.toggle_roll();
    page.frame(vec![]);
    assert!(has(page.note(0, 480, 0), Technique::PalmMute));
    // A stretch chosen in one view is chosen in the other.
    page.press(Key::ArrowLeft, Modifiers::SHIFT);
    page.press(Key::ArrowLeft, Modifiers::SHIFT);
    page.app.toggle_roll();
    page.frame(vec![]);
    assert_eq!(page.picked(), 2);
    page.frame(vec![Event::Copy]);
    page.app.toggle_roll();
    page.frame(vec![]);
    assert!(page.app.session.composer.anchor.is_some());
    page.app.move_cursor(Place::new(1, 0), false);
    page.frame(vec![Event::Paste("FretForge notes".into())]);
    assert_eq!(page.sounds().len(), 4);
    assert_eq!(page.sounds()[2].0, 1920);
    page.press(Key::Z, CTRL);
    assert_eq!(page.sounds().len(), 2);
}

#[test]
fn a_selection_with_gaps_does_not_grow_in_the_tablature() {
    let mut page = Page::roll();
    page.app.session.composer.length = Length::default();
    for pitch in [45, 52, 60] {
        page.click(page.at(0, pitch));
    }
    page.click(page.at(480, 52));
    let ids: Vec<_> = blocks(page.project(), page.app.view().unwrap())
        .iter()
        .filter(|note| note.pitch.0 == 52)
        .map(|note| note.id())
        .collect();
    page.app.session.composer.roll.picked = ids;
    page.app.toggle_roll();
    assert!(page.app.session.composer.anchor.is_none());
    page.key(Key::Delete);
    assert_eq!(page.sounds().len(), 3);
}

#[test]
fn loudness_bars_change_the_selected_notes() {
    let mut page = Page::roll();
    page.click(page.at(0, 52));
    page.click(page.at(960, 55));
    let (_, lane) = page.app.session.composer.roll.drawn.unwrap();
    let x = page.at(0, 52).x;
    let from = pos2(x, lane.center().y);
    page.drag(from, pos2(x, lane.bottom() - 4.0));
    let sounds = page.sounds();
    assert!(sounds[0].3 < 10, "{sounds:?}");
    assert_eq!(sounds[1].3, 95);
}

#[test]
fn recorded_parts_can_be_edited_and_moved_off_the_grid() {
    let mut page = Page::roll();
    page.app
        .session
        .document
        .as_mut()
        .unwrap()
        .project
        .song
        .tracks[0]
        .performance = Some(ChannelPerformance {
        source_channel: 0,
        source_tracks: vec![0],
        source_bank: 0,
        events: Vec::new(),
    });
    page.app.session.generation += 1;
    page.app.session.composer.roll.grid = 0;
    page.frame(vec![]);
    page.click(page.at(500, 52));
    let start = page.sounds()[0].0;
    assert!(!start.is_multiple_of(60), "{start}");
    page.app.session.composer.roll.grid = 240;
    page.key(Key::Q);
    assert_eq!(page.sounds()[0].0, 480);
}

#[test]
fn the_fretboard_writes_on_the_chosen_string() {
    let mut page = Page::roll();
    let ctx = page.ctx.clone();
    let at = |string, fret| fretforge::music::Fingering { string, fret };
    assert!(page.app.write_fret(&ctx, at(1, 7)));
    assert_eq!(page.fret(0, 0, 1), Some(7));
    // Another fret on that string changes the selected note.
    assert!(page.app.write_fret(&ctx, at(1, 9)));
    assert_eq!(page.fret(0, 0, 1), Some(9));
    assert_eq!(page.sounds().len(), 1);
}

#[test]
fn dragged_notes_are_heard_at_each_new_pitch() {
    let mut page = Page::roll();
    page.click(page.at(0, 52));
    let from = page.at(120, 52);
    let heard = |page: &Page| page.app.session.composer.roll.heard;
    page.frame(vec![Event::PointerMoved(from)]);
    page.button(from, true, Modifiers::NONE);
    for pitch in [55, 57, 52] {
        page.frame(vec![Event::PointerMoved(page.at(120, pitch))]);
        assert_eq!(heard(&page), Some(pitch));
    }
    page.button(page.at(120, 52), false, Modifiers::NONE);
    page.frame(vec![]);
    assert_eq!(heard(&page), None);
}

#[test]
fn the_middle_button_pans_without_touching_notes() {
    let mut page = Page::roll();
    page.click(page.at(0, 52));
    let before = page.project().clone();
    let press = |page: &mut Page, at, pressed| {
        page.frame(vec![Event::PointerButton {
            pos: at,
            button: PointerButton::Middle,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    };
    let offset = |page: &Page| page.app.session.composer.roll.offset;
    let start = offset(&page);
    let from = page.at(960, 52);
    let to = from - vec2(200.0, -60.0);
    page.frame(vec![Event::PointerMoved(from)]);
    press(&mut page, from, true);
    page.frame(vec![Event::PointerMoved(from - vec2(100.0, -30.0))]);
    page.frame(vec![Event::PointerMoved(to)]);
    press(&mut page, to, false);
    page.frame(vec![]);
    let moved = offset(&page) - start;
    assert!((moved - vec2(200.0, -60.0)).length() < 1.0, "{moved:?}");
    assert_eq!(page.project(), &before);
    assert_eq!(page.picked(), 1);
    // During playback the page stays where it was put.
    page.app.session.playback.play(std::time::Instant::now());
    for _ in 0..3 {
        page.frame(vec![]);
    }
    assert_eq!(page.app.session.playback.state(), State::Playing);
    let from = page.at(960, 52);
    page.frame(vec![Event::PointerMoved(from)]);
    press(&mut page, from, true);
    page.frame(vec![Event::PointerMoved(from - vec2(250.0, 0.0))]);
    press(&mut page, from - vec2(250.0, 0.0), false);
    for _ in 0..3 {
        page.frame(vec![]);
    }
    assert!(offset(&page).x > 200.0, "{:?}", offset(&page));
    page.app.session.playback.pause(std::time::Instant::now());
    // The page stops at its edges.
    let from = page.at(1920, 52);
    page.frame(vec![Event::PointerMoved(from)]);
    press(&mut page, from, true);
    page.frame(vec![Event::PointerMoved(from + vec2(700.0, 0.0))]);
    press(&mut page, from, false);
    page.frame(vec![]);
    assert_eq!(offset(&page).x, 0.0);
}

#[test]
fn a_right_clicked_measure_can_be_deleted_and_brought_back() {
    for on_roll in [true, false] {
        let mut page = Page::roll();
        page.click(page.at(480, 52));
        page.click(page.at(1920, 55));
        let (scale, _) = page.app.session.composer.roll.drawn.unwrap();
        let ruler = pos2(scale.x(2400.0), 0.0);
        let before = page.project().clone();
        if !on_roll {
            page.app.toggle_roll();
        }
        for _ in 0..3 {
            page.frame(vec![]);
        }
        let ruler_y = page.app.session.composer.roll.ruler_y;
        let at = if on_roll {
            pos2(ruler.x, ruler_y)
        } else {
            let note = page.app.session.composer.viewport.edit_rect.unwrap();
            note.center()
        };
        page.frame(vec![Event::PointerMoved(at)]);
        // Quick clicks arrive within one frame.
        page.frame(
            [true, false]
                .map(|pressed| Event::PointerButton {
                    pos: at,
                    button: PointerButton::Secondary,
                    pressed,
                    modifiers: Modifiers::NONE,
                })
                .to_vec(),
        );
        page.frame(vec![Event::PointerGone]);
        let (measure, _) = page.app.session.composer.bar_menu.unwrap();
        assert_eq!(measure, 1, "roll: {on_roll}");
        assert_eq!(page.project(), &before, "nothing goes before it is chosen");
        page.frame(vec![]);
        // Below the row for the tempo.
        page.click(at + vec2(30.0, 62.0));
        assert_eq!(page.project().song.measures.len(), 3, "roll: {on_roll}");
        assert_eq!(page.sounds().len(), 1);
        assert!(page.app.session.composer.bar_menu.is_none());
        page.press(Key::Z, CTRL);
        assert_eq!(page.project(), &before);
        page.press(Key::Y, CTRL);
        assert_eq!(page.project().song.measures.len(), 3);
    }
}

#[test]
fn right_clicking_a_note_deletes_only_that_note() {
    let mut page = Page::roll();
    page.click(page.at(0, 52));
    page.click(page.at(960, 55));
    let before = page.project().clone();
    let click = |page: &mut Page, tick: u64, pitch: i16| {
        let at = page.at(tick, pitch);
        page.frame(vec![Event::PointerMoved(at)]);
        for pressed in [true, false] {
            page.frame(vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        page.frame(vec![]);
    };
    click(&mut page, 1500, 52);
    assert_eq!(page.project(), &before, "an empty spot");
    click(&mut page, 120, 52);
    assert_eq!(page.sounds(), [(960, 1440, 55, 95)]);
    assert_eq!(page.picked(), 1, "the other note stays selected");
    page.press(Key::Z, CTRL);
    assert_eq!(page.project(), &before);
    // A quick click can end, with the pointer gone, in the frame it started.
    let at = page.at(120, 52);
    let mut events = vec![Event::PointerMoved(at)];
    events.extend([true, false].map(|pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    }));
    events.push(Event::PointerGone);
    page.frame(events);
    assert_eq!(page.sounds(), [(960, 1440, 55, 95)]);
}

#[test]
fn new_notes_get_the_length_of_the_last_resized_note() {
    let mut page = Page::roll();
    page.click(page.at(0, 52));
    let resize = |page: &mut Page, end: u64, to: u64| {
        let edge = page.at(end, 52) - vec2(7.0, 0.0);
        page.drag(edge, edge + (page.at(to, 52) - page.at(end, 52)));
    };
    // Five sixteenths have no single note value.
    resize(&mut page, 480, 600);
    page.click(page.at(960, 55));
    assert_eq!(page.sounds()[1], (960, 1560, 55, 95));
    // Choosing a length in the toolbar goes first again.
    let ctx = page.ctx.clone();
    page.app.session.composer.roll.picked.clear();
    let eighth = Length {
        value: 3,
        ..Length::default()
    };
    page.app
        .composer_command(&ctx, super::super::Command::Length(eighth));
    page.click(page.at(1920, 55));
    assert_eq!(page.sounds()[2], (1920, 2160, 55, 95));
    // The option turns it off.
    page.app.preferences.tablature.keep_length = false;
    resize(&mut page, 600, 720);
    page.click(page.at(2880, 55));
    assert_eq!(page.sounds()[3], (2880, 3120, 55, 95));
}

#[test]
fn notes_can_be_kept_past_the_end_of_the_song() {
    let mut page = Page::roll();
    let ctx = page.ctx.clone();
    while page.project().song.measures.len() > 1 {
        let last = page.project().song.measures.len() as u32 - 1;
        page.app.delete_measure(&ctx, last);
    }
    page.frame(vec![]);
    page.click(page.at(0, 52));
    let score = page.project().song.tracks[0].events.clone();
    page.click(page.at(2400, 55));
    assert_eq!(page.sounds()[1], (2400, 2880, 55, 95));
    assert_eq!(page.picked(), 1);
    assert_eq!(page.app.session.composer.place.measure, 0);
    assert_eq!(page.project().song.tracks[0].events, score);
    // It moves like any other note, also into the song and back out.
    page.drag(page.at(2520, 55), page.at(1080, 57));
    assert_eq!(page.sounds()[1], (960, 1440, 57, 95));
    assert!(page.project().song.tracks[0].spare.is_empty());
    page.drag(page.at(1080, 57), page.at(2520, 55));
    assert_eq!(page.project().song.tracks[0].events, score);
    // The tab leaves it out, and nothing breaks there.
    page.app.toggle_roll();
    page.frame(vec![]);
    page.app.toggle_roll();
    for _ in 0..3 {
        page.frame(vec![]);
    }
    // A new measure takes it in.
    page.key(Key::Insert);
    assert_eq!(page.project().song.measures.len(), 2);
    assert!(page.project().song.tracks[0].spare.is_empty());
    assert_eq!(page.sounds()[1], (2400, 2880, 55, 95));
    page.press(Key::Z, CTRL);
    assert_eq!(page.project().song.tracks[0].spare.len(), 1);
}

use super::super::roll::Tool;

#[test]
fn painting_writes_a_row_and_leaves_notes_alone() {
    let mut page = Page::roll();
    page.click(page.at(960, 52));
    page.app.session.composer.roll.tool = Tool::Paint;
    let before = page.project().clone();
    page.drag(page.at(0, 52), page.at(1500, 57));
    let starts: Vec<_> = page.sounds().iter().map(|note| (note.0, note.2)).collect();
    assert_eq!(starts, [(0, 52), (480, 52), (960, 52), (1440, 52)]);
    assert_eq!(page.picked(), 3, "the new ones");
    page.press(Key::Z, CTRL);
    assert_eq!(page.project(), &before, "one step");
    // Notes still move, and a click writes one note.
    page.drag(page.at(1080, 52), page.at(1080, 55));
    page.click(page.at(0, 60));
    assert_eq!(page.sounds(), [(0, 480, 60, 95), (960, 1440, 55, 95)]);
}

#[test]
fn slicing_cuts_at_the_pointer_and_never_writes() {
    let mut page = Page::roll();
    page.click(page.at(480, 52));
    page.app.session.composer.roll.tool = Tool::Slice;
    page.click(page.at(720, 52));
    assert_eq!(page.sounds(), [(480, 720, 52, 95), (720, 960, 52, 95)]);
    assert_eq!(page.picked(), 2);
    let before = page.project().clone();
    page.click(page.at(1440, 52));
    page.drag(page.at(600, 52), page.at(1200, 55));
    // A drag cuts where it was pressed and moves nothing.
    assert_eq!(page.sounds().len(), 3);
    page.press(Key::Z, CTRL);
    assert_eq!(page.project(), &before);
    let ctx = page.ctx.clone();
    page.app.session.composer.roll.picked = blocks(page.project(), page.app.view().unwrap())
        .iter()
        .map(|note| note.id())
        .collect();
    page.app.composer_command(&ctx, super::super::Command::Glue);
    assert_eq!(page.sounds(), [(480, 960, 52, 95)]);
}

#[test]
fn a_held_right_button_erases_what_it_passes_as_one_step() {
    let mut page = Page::roll();
    for (tick, pitch) in [(0, 52), (480, 52), (960, 52), (960, 60)] {
        page.click(page.at(tick, pitch));
    }
    let before = page.project().clone();
    let sweep = |page: &mut Page, cancel: bool| {
        let (from, to) = (page.at(120, 52), page.at(1200, 52));
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        page.frame(vec![Event::PointerMoved(from)]);
        page.frame(vec![press(from, true)]);
        // One fast movement passes over everything in between.
        page.frame(vec![Event::PointerMoved(to)]);
        if cancel {
            page.key(Key::Escape);
        }
        page.frame(vec![press(to, false)]);
        page.frame(vec![]);
    };
    sweep(&mut page, true);
    assert_eq!(page.project(), &before);
    sweep(&mut page, false);
    assert_eq!(page.sounds(), [(960, 1440, 60, 95)]);
    page.press(Key::Z, CTRL);
    assert_eq!(page.project(), &before);
}

#[test]
fn duplicating_repeats_the_selection_right_after_itself() {
    let mut page = Page::roll();
    page.click(page.at(0, 52));
    page.click(page.at(480, 55));
    page.drag(page.at(1100, 58), page.at(60, 50));
    assert_eq!(page.picked(), 2);
    page.press(Key::B, CTRL);
    page.press(Key::B, CTRL);
    let starts: Vec<_> = page.sounds().iter().map(|note| (note.0, note.2)).collect();
    assert_eq!(
        starts,
        [
            (0, 52),
            (480, 55),
            (960, 52),
            (1440, 55),
            (1920, 52),
            (2400, 55)
        ]
    );
    assert_eq!(page.picked(), 2);
}

#[test]
fn notes_of_other_parts_are_shown_but_never_touched() {
    let mut page = Page::roll();
    let mut bass = guitar();
    bass.name = "Bass".into();
    let mut drums = guitar();
    drums.instrument.preset = Some("gm:128:0".into());
    let chord = |pitch| fretforge::music::Event {
        measure: 0,
        voice: 0,
        offset_ticks: 480,
        duration_ticks: 480,
        kind: fretforge::music::EventKind::Chord(vec![fretforge::music::Note {
            spelling: None,
            id: uuid::Uuid::new_v4(),
            pitch: Pitch(pitch),
            fingering: None,
            velocity: 90,
            tie_to: None,
            articulations: Vec::new(),
        }]),
    };
    bass.events.push(chord(28));
    if let fretforge::music::EventKind::Chord(notes) = &mut bass.events[0].kind
        && let fretforge::music::EventKind::Chord(more) = chord(52).kind
    {
        notes.extend(more);
    }
    drums.events.push(chord(36));
    let (bass_id, project) = (bass.id, page.app.session.document.as_mut().unwrap());
    project.project.song.tracks.extend([bass, drums]);
    page.app.session.generation += 1;
    page.frame(vec![]);
    let seen = |page: &Page| {
        let roll = &page.app.session.composer.roll;
        roll.ghosts.as_ref().map(|ghosts| ghosts.notes.clone())
    };
    assert_eq!(seen(&page), None, "off at first");
    let before = page.at(480, 52);
    page.app.preferences.tablature.ghosts = true;
    page.frame(vec![]);
    page.frame(vec![]);
    assert_eq!(
        seen(&page).unwrap(),
        [(480, 960, 28, bass_id), (480, 960, 52, bass_id)]
    );
    assert_eq!(page.at(480, 52), before, "the page stays where it is");
    // A right-click finds nothing to delete, and a drag moves nothing.
    let song = page.project().song.clone();
    let at = page.at(600, 52);
    page.frame(vec![Event::PointerMoved(at)]);
    for pressed in [true, false] {
        page.frame(vec![Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }
    assert!(
        page.app.session.composer.roll.drawn.unwrap().1.top() > at.y,
        "in view"
    );
    page.drag(page.at(600, 52), page.at(1200, 57));
    assert_eq!(page.project().song, song);
    page.click(page.at(480, 52));
    assert_eq!(page.sounds(), [(480, 960, 52, 95)], "on the open part");
    page.app.session.composer.roll.unseen.insert(bass_id);
    page.frame(vec![]);
    page.frame(vec![]);
    assert_eq!(page.at(480, 52), before);
}

#[test]
fn the_chord_tool_writes_a_whole_chord_from_its_root() {
    use fretforge::music::ChordKind;
    let mut page = Page::roll();
    page.app.session.composer.roll.tool = Tool::Chord;
    page.app.session.composer.roll.chord = ChordKind::Minor;
    let before = page.project().clone();
    let pitches = |page: &Page| page.sounds().iter().map(|n| n.2).collect::<Vec<_>>();
    page.click(page.at(480, 45));
    assert_eq!(pitches(&page), [45, 52, 57, 60, 64]);
    assert!(
        page.sounds()
            .iter()
            .all(|note| (note.0, note.1) == (480, 960))
    );
    assert_eq!(page.picked(), 5, "the chord is selected");
    // A click on one of its notes selects that note and writes nothing.
    let written = page.project().clone();
    page.click(page.at(480, 52));
    assert_eq!(page.picked(), 1);
    assert_eq!(page.project(), &written);
    page.press(Key::Z, CTRL);
    assert_eq!(page.project(), &before, "one step");
    // Pointing alone changes nothing, and neither does a root without a shape.
    page.frame(vec![Event::PointerMoved(page.at(960, 45))]);
    page.frame(vec![]);
    assert_eq!(page.project(), &before);
    let shown = |page: &Page| {
        let (_, shape) = page.app.session.composer.roll.preview.clone().unwrap();
        shape.map(|shape| shape.iter().map(|at| at.fret).collect::<Vec<_>>())
    };
    assert_eq!(shown(&page).unwrap(), [0, 2, 2, 1, 0]);
    page.app.session.composer.roll.chord = ChordKind::Power;
    page.frame(vec![Event::PointerMoved(page.at(960, 45))]);
    assert_eq!(shown(&page).unwrap(), [0, 2, 2], "follows the chosen type");
    page.click(page.at(960, 40));
    assert_eq!(pitches(&page), [40, 47, 52]);
    // Enter writes at the cursor with the same tool.
    page.press(Key::Z, CTRL);
    page.press(Key::Enter, Modifiers::NONE);
    assert_eq!(page.sounds().len(), 3);
}

#[test]
fn alt_and_the_wheel_switch_where_notes_are_played() {
    use fretforge::music::ChordKind;
    const ALT: Modifiers = Modifiers::ALT;
    let mut page = Page::roll();
    page.app.session.composer.roll.tool = Tool::Chord;
    page.app.session.composer.roll.chord = ChordKind::Power;
    // Smooth scrolling spreads one notch over some frames, with the key still held.
    let wheel = |page: &mut Page, y: f32| {
        for y in [y, 0.0, 0.0, 0.0, 0.0, 0.0] {
            page.frame(vec![Event::MouseWheel {
                unit: eframe::egui::MouseWheelUnit::Line,
                delta: vec2(0.0, y),
                modifiers: ALT,
            }]);
        }
    };
    let held = |page: &Page| -> Vec<_> {
        let blocks = edit::blocks(page.project(), page.app.view().unwrap());
        let at = blocks.iter().map(|block| block.position.unwrap());
        at.map(|at| (at.string, at.fret)).collect()
    };
    // Before writing: the root goes from the open A string to fret 5 of the low E string.
    page.frame(vec![Event::PointerMoved(page.at(490, 45))]);
    page.frame(vec![]);
    let offset = page.app.session.composer.roll.offset;
    wheel(&mut page, -1.0);
    assert!(page.sounds().is_empty(), "nothing is written yet");
    assert_eq!(
        page.app.session.composer.roll.offset, offset,
        "no scrolling"
    );
    page.click(page.at(490, 45));
    let mut low = held(&page);
    low.sort_unstable();
    assert_eq!(low, [(0, 5), (1, 7), (2, 7)]);
    // The next chord starts on the same string.
    page.click(page.at(1000, 47));
    assert!(held(&page).contains(&(0, 7)));
    page.press(Key::Z, CTRL);
    // Afterwards: the written chord moves as a whole, as one step.
    page.click(page.at(490, 45));
    page.app.session.composer.roll.picked = edit::blocks(page.project(), page.app.view().unwrap())
        .iter()
        .map(Block::id)
        .collect();
    let written = page.project().clone();
    page.press(Key::ArrowUp, ALT);
    let mut open = held(&page);
    open.sort_unstable();
    assert_eq!(open, [(1, 0), (2, 2), (3, 2)]);
    page.press(Key::Z, CTRL);
    assert_eq!(page.project(), &written);
    // A single note under the pointer works too, also with the other tools.
    page.app.session.composer.roll.tool = Tool::Draw;
    page.app.session.composer.roll.picked.clear();
    page.frame(vec![Event::PointerMoved(page.at(490, 57))]);
    wheel(&mut page, 1.0);
    assert!(held(&page).contains(&(3, 2)));
}
