//! The panel with chords and scales.
use fretforge::music::{Chord, ChordKind, Fingering, Key as Signature, ScaleKind};

use super::{
    super::library::{Tab, Way},
    *,
};

impl Page {
    fn library() -> Self {
        let mut page = Self::new();
        page.app.session.composer.length = quarter();
        let ctx = page.ctx.clone();
        page.app
            .composer_command(&ctx, super::super::Command::Library);
        page.frame(vec![]);
        page.frame(vec![]);
        page
    }

    fn search(&mut self, text: &str) -> bool {
        self.app.composer.library.search = text.into();
        let found = self.app.composer.library.find();
        self.frame(vec![]);
        found
    }

    fn insert(&mut self) {
        let (ctx, view) = (self.ctx.clone(), self.app.view().unwrap());
        self.app.insert_chord(&ctx, view);
        self.frame(vec![]);
    }

    fn insert_scale(&mut self) {
        let (ctx, view) = (self.ctx.clone(), self.app.view().unwrap());
        self.app.insert_scale(&ctx, view);
        self.frame(vec![]);
    }

    fn held(&self, measure: u32, offset: u32) -> [Option<u16>; 6] {
        std::array::from_fn(|string| self.fret(measure, offset, string as u32))
    }
}

#[test]
fn a_found_chord_replaces_the_notes_at_the_cursor_in_one_step() {
    let mut page = Page::library();
    assert!(page.search("Am"));
    page.insert();
    let minor = [None, Some(0), Some(2), Some(2), Some(1), Some(0)];
    assert_eq!(page.held(0, 0), minor);
    // Another chord takes its place, with no string left over.
    assert!(page.search("D"));
    page.insert();
    let major = [None, None, Some(0), Some(2), Some(3), Some(2)];
    assert_eq!(page.held(0, 0), major);
    page.press(Key::Z, Modifiers::CTRL);
    assert_eq!(page.held(0, 0), minor);
    page.press(Key::Z, Modifiers::CTRL);
    assert_eq!(page.held(0, 0), [None; 6]);
}

#[test]
fn the_piano_roll_gets_the_same_shape() {
    let mut page = Page::library();
    page.app.toggle_roll();
    page.frame(vec![]);
    for (name, frets) in [
        ("Am", [None, Some(0), Some(2), Some(2), Some(1), Some(0)]),
        ("E", [Some(0), Some(2), Some(2), Some(1), Some(0), Some(0)]),
    ] {
        assert!(page.search(name));
        page.insert();
        assert_eq!(page.held(0, 0), frets, "{name}");
        let picked = page.app.session.composer.roll.picked.len();
        assert_eq!(picked, frets.iter().flatten().count());
    }
    page.press(Key::Z, Modifiers::CTRL);
    assert_eq!(page.held(0, 0)[0], None);
}

#[test]
fn searching_opens_the_right_page_and_scales_mark_the_fretboard() {
    let mut page = Page::library();
    page.app.preferences.composer_fretboard = true;
    let library = |page: &Page| {
        let library = &page.app.composer.library;
        let marked = library.open && library.tab == Tab::Scales;
        (library.tab, library.root, marked.then(|| library.scale()))
    };
    assert!(page.search("F#m7b5"));
    assert_eq!(library(&page), (Tab::Chords, 6, None));
    assert_eq!(
        page.app.composer.library.chord(),
        Chord {
            root: 6,
            kind: ChordKind::HalfDiminished
        }
    );
    assert!(page.search("A minor pentatonic"));
    let (tab, root, marked) = library(&page);
    assert_eq!((tab, root), (Tab::Scales, 9));
    assert_eq!(marked.unwrap().kind, ScaleKind::MinorPentatonic);
    // A name that is a scale and a chord stays on this page, and only a chord changes it.
    assert!(page.search("E minor"));
    assert_eq!(library(&page).0, Tab::Scales);
    assert!(page.search("E7"));
    assert_eq!(library(&page), (Tab::Chords, 4, None));
    assert!(!page.search("nothing"));
    assert_eq!(library(&page).1, 4);
}

#[test]
fn letters_typed_into_the_search_do_not_edit_the_song() {
    let mut page = Page::library();
    let before = page.app.session.document.as_ref().unwrap().project.clone();
    // The field is below the title and the two tabs of the panel at the right.
    let library = page
        .app
        .library_width(Rect::from_min_size(Pos2::ZERO, vec2(1184.0, 600.0)));
    let field = (0..60)
        .map(|step| pos2(1192.0 - library / 2.0, 90.0 + 4.0 * step as f32))
        .find(|at| {
            page.click(*at);
            let focused = page.ctx.memory(|memory| memory.focused());
            focused.is_some_and(|id| eframe::egui::TextEdit::load_state(&page.ctx, id).is_some())
        });
    assert!(field.is_some());
    page.frame(vec![
        Event::Text("G7".into()),
        Event::Key {
            key: Key::Num7,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        },
    ]);
    let library = &page.app.composer.library;
    assert_eq!(library.search, "G7");
    assert_eq!((library.root, library.chord), (7, ChordKind::Seventh));
    assert_eq!(page.app.session.document.as_ref().unwrap().project, before);
}

/// The frets of a scale position from the lowest string up, and the notes the song has now.
fn chosen(page: &mut Page) -> Vec<Fingering> {
    let view = page.app.view().unwrap();
    let project = &page.app.session.document.as_ref().unwrap().project;
    let tuning = view.tuning(project).unwrap();
    page.app.composer.library.run(tuning).unwrap()
}

fn played(page: &Page) -> Vec<Fingering> {
    let view = page.app.view().unwrap();
    let project = &page.app.session.document.as_ref().unwrap().project;
    let blocks = fretforge::edit::blocks(project, view);
    blocks.iter().filter_map(|block| block.position).collect()
}

#[test]
fn a_scale_position_is_written_in_the_chosen_direction() {
    let mut page = Page::library();
    page.app.session.composer.length.value = 3;
    assert!(page.search("A minor pentatonic"));
    // The pattern that starts on the root comes first.
    let up = chosen(&mut page);
    assert_eq!((up[0].fret, up[1].fret), (5, 8));
    let mut back = up.clone();
    back.reverse();
    let both: Vec<_> = up.iter().chain(&back[1..]).copied().collect();
    for (way, expected) in [(Way::Up, &up), (Way::Down, &back), (Way::Both, &both)] {
        page.app.composer.library.way = way;
        page.insert_scale();
        assert_eq!(&played(&page), expected, "{way:?}");
        let ticks = expected.len() as u32 * 240;
        let after = Place::new(ticks / 1920, ticks % 1920);
        assert_eq!(page.app.session.composer.place, after);
        page.press(Key::Z, Modifiers::CTRL);
        assert_eq!(played(&page), []);
        page.app.move_cursor(Place::new(0, 0), false);
    }
}

#[test]
fn the_piano_roll_gets_the_same_position_and_selects_it() {
    let mut page = Page::library();
    page.app.toggle_roll();
    page.frame(vec![]);
    page.app.session.composer.length.value = 4;
    assert!(page.search("C major"));
    page.app.composer.library.tab = Tab::Scales;
    page.app.composer.library.scale = Some(ScaleKind::Major);
    page.frame(vec![]);
    let run = chosen(&mut page);
    page.insert_scale();
    assert_eq!(played(&page), run);
    assert_eq!(page.app.session.composer.roll.picked.len(), run.len());
}

#[test]
fn the_fretboard_marks_one_position_or_the_whole_neck() {
    let mut page = Page::library();
    page.app.preferences.composer_fretboard = true;
    assert!(page.search("A minor pentatonic"));
    let marked = |page: &mut Page| {
        let view = page.app.view().unwrap();
        let project = &page.app.session.document.as_ref().unwrap().project;
        let tuning = view.tuning(project).unwrap();
        page.app.composer.library.on_neck(tuning).unwrap().only
    };
    let first = marked(&mut page).unwrap();
    page.app.composer.library.position = Some(3);
    page.frame(vec![]);
    let second = marked(&mut page).unwrap();
    assert_eq!(second[0].fret, 8);
    assert_ne!(first, second);
    // A position far up the neck is brought into view.
    page.app.composer.library.position = Some(99);
    page.frame(vec![]);
    let last = marked(&mut page).unwrap();
    assert!(last.iter().all(|at| at.fret <= 24));
    // Another scale starts on its own root again.
    assert!(page.search("G minor pentatonic"));
    assert_eq!(marked(&mut page).unwrap()[0].fret, 3);
    page.app.composer.library.whole = true;
    page.frame(vec![]);
    assert_eq!(marked(&mut page), None);
    page.insert_scale();
    assert_eq!(played(&page), []);
}

/// What the panel says about the selected notes.
fn named(page: &Page) -> Option<(String, String)> {
    let view = page.app.view().unwrap();
    let project = &page.app.session.document.as_ref().unwrap().project;
    let composer = &page.app.session.composer;
    let key = page.app.composer.library.key;
    super::super::library::describe(&composer.pitches(project, view), key)
}

#[test]
fn the_panel_follows_the_key_at_the_cursor() {
    let mut page = Page::library();
    let first = |page: &Page| page.app.composer.library.key.chords()[0].chord;
    assert_eq!(first(&page).symbol(), "C");
    let ctx = page.ctx.clone();
    let key = Signature::new(1, true).unwrap();
    let range = fretforge::edit::KeyRange::NextChange;
    page.app.edit(&ctx, |history, project, _, _| {
        history.set_key(project, 1, key, range)
    });
    page.frame(vec![]);
    assert_eq!(first(&page).symbol(), "C");
    page.app.move_cursor(Place::new(1, 0), false);
    page.frame(vec![]);
    assert_eq!(first(&page).symbol(), "Em");
}

#[test]
fn chords_and_intervals_are_named_on_the_score_and_the_piano_roll() {
    let mut page = Page::library();
    assert_eq!(named(&page), None);
    assert!(page.search("Am"));
    page.insert();
    let minor = Some(("Am".to_owned(), "A  E  C".to_owned()));
    assert_eq!(named(&page), minor);
    // The selection goes along to the piano roll, and nothing selected has no name.
    page.app.move_cursor(Place::new(0, 0), true);
    page.app.toggle_roll();
    page.frame(vec![]);
    assert_eq!(named(&page), minor);
    let picked = page.app.session.composer.roll.picked.clone();
    page.app.session.composer.roll.picked.clear();
    assert_eq!(named(&page), None);
    // Two of its notes make an interval.
    let view = page.app.view().unwrap();
    let project = &page.app.session.document.as_ref().unwrap().project;
    let mut blocks = fretforge::edit::blocks(project, view);
    blocks.retain(|block| picked.contains(&block.id()));
    blocks.sort_by_key(|block| block.pitch);
    let pick = |page: &mut Page, notes: &[usize]| {
        let ids = notes.iter().map(|note| blocks[*note].id());
        page.app.session.composer.roll.picked = ids.collect();
        named(page).map(|(title, _)| title)
    };
    assert_eq!(pick(&mut page, &[0, 2]).as_deref(), Some("Octave"));
    assert_eq!(
        pick(&mut page, &[0, 1]).as_deref(),
        Some("Perfect fifth · A5")
    );
    assert_eq!(pick(&mut page, &[0]), None);
}

/// Presses at one point and moves to another, without letting go.
fn drag(page: &mut Page, from: Pos2, to: Pos2) {
    page.frame(vec![Event::PointerMoved(from)]);
    page.frame(vec![button(from, true)]);
    for step in 1..=4 {
        let at = from + (to - from) * (step as f32 / 4.0);
        page.frame(vec![Event::PointerMoved(at)]);
    }
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// A point of the panel where a drag begins.
fn handle(page: &mut Page, tab: Tab) -> Pos2 {
    let nowhere = pos2(600.0, 20.0);
    let found = (0..80)
        .map(|step| pos2(1020.0, 100.0 + 5.0 * step as f32))
        .find(|at| {
            drag(page, *at, nowhere);
            let held = page.app.composer.library.held;
            page.frame(vec![button(nowhere, false)]);
            held == Some(tab)
        });
    page.frame(vec![]);
    found.unwrap()
}

/// A point of the score at the start of a measure.
fn spot(page: &Page, measure: usize) -> Pos2 {
    let viewport = &page.app.session.composer.viewport;
    (0..240)
        .flat_map(|x| (0..60).map(move |y| pos2(20.0 + 4.0 * x as f32, 80.0 + 8.0 * y as f32)))
        .find(|at| {
            let start = measure as u64 * 1920;
            viewport.place_at(*at) == Some((measure, start))
        })
        .unwrap()
}

#[test]
fn a_chord_is_dropped_on_the_score_in_one_step() {
    let mut page = Page::library();
    assert!(page.search("Am"));
    let minor = [None, Some(0), Some(2), Some(2), Some(1), Some(0)];
    let from = handle(&mut page, Tab::Chords);
    assert!(page.search("Am"));
    page.app.composer.library.shape = 0;
    let from_key = page.app.composer.library.chord();
    let before = page.app.session.document.as_ref().unwrap().project.clone();
    let to = spot(&page, 2);
    drag(&mut page, from, to);
    assert!(page.app.composer.library.held.is_some());
    // Nothing is written on the way, and letting go outside the score or Esc writes nothing.
    page.press(Key::Escape, Modifiers::NONE);
    page.frame(vec![button(to, false)]);
    drag(&mut page, from, pos2(600.0, 5.0));
    page.frame(vec![button(pos2(600.0, 5.0), false)]);
    assert_eq!(page.app.session.document.as_ref().unwrap().project, before);
    drag(&mut page, from, to);
    let library = &mut page.app.composer.library;
    (library.root, library.chord) = (from_key.root, from_key.kind);
    library.shape = 0;
    page.frame(vec![button(to, false)]);
    page.frame(vec![]);
    assert_eq!(page.held(2, 0), minor);
    assert_eq!(page.app.session.composer.place, Place::new(2, 0));
    assert_eq!(page.app.composer.library.held, None);
    page.press(Key::Z, Modifiers::CTRL);
    assert_eq!(page.app.session.document.as_ref().unwrap().project, before);
}

#[test]
fn a_scale_position_is_dropped_on_the_score_and_the_piano_roll() {
    let mut page = Page::library();
    page.app.session.composer.length.value = 3;
    assert!(page.search("A minor pentatonic"));
    let run = chosen(&mut page);
    let from = handle(&mut page, Tab::Scales);
    let to = spot(&page, 1);
    drag(&mut page, from, to);
    page.frame(vec![button(to, false)]);
    page.frame(vec![]);
    assert_eq!(played(&page), run);
    assert_eq!(page.fret(1, 0, run[0].string), Some(run[0].fret));
    // Too late in the song, nothing is written.
    let end = spot(&page, 3);
    drag(&mut page, from, end);
    page.frame(vec![button(end, false)]);
    assert_eq!(played(&page), run);
    page.press(Key::Z, Modifiers::CTRL);
    assert_eq!(played(&page), []);

    page.app.toggle_roll();
    page.frame(vec![]);
    page.frame(vec![]);
    let (scale, _) = page.app.session.composer.roll.drawn.unwrap();
    // A little after the beat, which the grid takes back to it.
    let at = pos2(scale.x(2880.0) + 3.0, 300.0);
    drag(&mut page, from, at);
    page.frame(vec![button(at, false)]);
    page.frame(vec![]);
    assert_eq!(played(&page), run);
    assert_eq!(page.fret(1, 960, run[0].string), Some(run[0].fret));
    assert_eq!(page.app.session.composer.roll.picked.len(), run.len());
}
