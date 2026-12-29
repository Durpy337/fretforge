//! The panel with chords and scales.
use fretforge::music::{Chord, ChordKind, ScaleKind};

use super::{super::library::Tab, *};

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
        (library.tab, library.root, library.on_neck())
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
