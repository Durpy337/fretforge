//! The piano roll page: mouse, keys and what it shares with the tablature.
use fretforge::{edit::blocks, music::ChannelPerformance};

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
