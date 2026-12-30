//! Composer: writes and edits tablature. All editing rules live in `fretforge::edit`.
mod bar;
mod choices;
mod library;
mod marks;
mod neck;
mod roll;
mod sound;
mod staff;
mod techniques;
#[cfg(test)]
mod tests;

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Event, Key, Modifiers, Rect, Ui, UiBuilder, pos2, vec2};
use fretforge::{
    edit::{self, Bend, Clip, EditError, History, Length, NoteClip, Pick, Place, Technique, View},
    music::{
        Event as ScoreEvent, EventKind, Fingering, HarmonicKind, Note, Song, Tempo, Tick, Track,
        VibratoWidth,
    },
    project::Project,
    transport::State,
};
use uuid::Uuid;

use super::{
    FretForge,
    practice_controls::Places,
    score, tuning, viewport,
    viewport::{EditView, ScoreMark, Viewport},
};
use crate::ui::{
    PlaybackSource, Workspace,
    design::{self, Palette, Type},
    video::Placement,
};

/// A second digit typed within this many seconds completes a two-digit fret.
const DIGIT_TIME: f64 = 0.9;
const MESSAGE_TIME: f64 = 5.0;
/// The narrowest toolbar beside a recording. Without this much, it runs above the recording.
const BAR_WIDTH: f32 = 720.0;

/// Tools shared by every open song.
#[derive(Default)]
pub(in crate::ui) struct ComposerTools {
    clip: Option<Clip>,
    /// The same notes for the piano roll, or notes copied there.
    notes: Option<NoteClip>,
    sound: sound::Sound,
    library: library::Library,
}

/// The first digit of a fret that may still get a second one.
struct Typed {
    digit: u16,
    time: f64,
    /// Whether writing it changed the song.
    changed: bool,
}

/// Editing state of one open song. The history belongs to it, so undo never crosses songs.
#[derive(Default)]
pub(in crate::ui) struct Composer {
    history: History<Places>,
    viewport: Viewport,
    place: Place,
    string: u32,
    /// The other end of a selection.
    anchor: Option<Place>,
    /// A selected note that has no string yet.
    unplaced: Option<Uuid>,
    length: Length,
    typed: Option<Typed>,
    reveal: bool,
    /// The list of positions next to a clicked note.
    menu: bool,
    pitch: Option<choices::PitchBox>,
    mark: Option<marks::MarkBox>,
    message: Option<(String, f64)>,
    /// A measure whose sync points need a warning before it is deleted.
    confirm: Option<(u32, usize)>,
    /// The measure that was right-clicked, and where.
    bar_menu: Option<(u32, egui::Pos2)>,
    neck_start: u16,
    /// Size of the score when last drawn.
    size: egui::Vec2,
    /// The edited view of the track, with rests drawn in empty measures.
    shown: Option<(u64, View, Track)>,
    staff: staff::StaffNote,
    roll: roll::Roll,
}

impl Composer {
    pub(in crate::ui) fn park(&mut self) {
        self.viewport.park();
        self.close_lists();
        self.typed = None;
        self.confirm = None;
    }

    fn close_lists(&mut self) {
        self.menu = false;
        self.pitch = None;
        self.mark = None;
        self.bar_menu = None;
    }

    fn open_bar_menu(&mut self, measure: u32, at: egui::Pos2) {
        self.close_lists();
        self.bar_menu = Some((measure, at));
    }

    /// The tempo at the start of the measure with the cursor, in beats per minute.
    fn speed(&self, song: &Song) -> f64 {
        let start = edit::starts(song)
            .get(self.range().0.measure as usize)
            .copied()
            .unwrap_or(0);
        let tempo = song.tempos.iter().rfind(|tempo| tempo.tick <= start);
        tempo.map_or(120.0, |tempo| f64::from(tempo.milli_bpm) / 1000.0)
    }

    /// Replaces the tempo map as one step for undo.
    pub(in crate::ui) fn set_tempos(
        &mut self,
        project: &mut Project,
        tempos: Vec<Tempo>,
    ) -> Result<(), EditError> {
        let old = &project.song.tempos;
        let near = tempos
            .iter()
            .find(|tempo| !old.contains(tempo))
            .or_else(|| old.iter().find(|tempo| !tempos.contains(tempo)))
            .map_or(0, |tempo| tempo.tick);
        self.history.set_tempos(project, tempos, near)
    }

    /// The selected stretch, or just the cursor.
    fn range(&self) -> (Place, Place) {
        match self.anchor {
            Some(anchor) => (anchor.min(self.place), anchor.max(self.place)),
            None => (self.place, self.place),
        }
    }

    fn selected<'a>(&self, project: &'a Project, view: View) -> Option<&'a Note> {
        if self.roll.on {
            return match self.picked_notes(project, view).as_slice() {
                [(note, _)] => Some(note),
                _ => None,
            };
        }
        if let Some(id) = self.unplaced {
            let track = view.track(project).ok()?;
            return track
                .events
                .iter()
                .find_map(|event| notes(event).iter().find(|note| note.id == id));
        }
        edit::note_at(project, view, self.place, self.string)
    }

    /// The first and last tied part of each note selected on the piano roll.
    fn picked_notes<'a>(&self, project: &'a Project, view: View) -> Vec<(&'a Note, &'a Note)> {
        let Ok(track) = view.track(project) else {
            return Vec::new();
        };
        let picked = &self.roll.picked;
        if picked.is_empty() {
            return Vec::new();
        }
        let all = || track.events.iter().flat_map(notes);
        let follow: std::collections::HashMap<Uuid, &Note> = all()
            .filter(|note| note.tie_to.is_some() || picked.contains(&note.id))
            .chain(all().filter(|note| note.tie_to.is_none()))
            .map(|note| (note.id, note))
            .collect();
        picked
            .iter()
            .filter_map(|id| {
                let first = *follow.get(id)?;
                let mut last = first;
                while let Some(next) = last.tie_to.and_then(|id| follow.get(&id)) {
                    last = next;
                }
                Some((first, last))
            })
            .collect()
    }

    /// The length of the note at the cursor, or the one chosen for new notes.
    fn current_length(&self, track: &Track) -> Length {
        if self.roll.on {
            return self.roll_length();
        }
        self.length_at(track, self.place)
    }

    /// The length of the notes at a place of the score, or the one chosen for new notes.
    fn length_at(&self, track: &Track, place: Place) -> Length {
        edit::event_at(track, place)
            .filter(|event| !notes(event).is_empty())
            .and_then(|event| {
                if edit::in_tuplet(track, event) {
                    (0..=Length::SHORTEST)
                        .map(|value| Length {
                            value,
                            dotted: false,
                            triplet: true,
                        })
                        .find(|length| length.ticks() == event.duration_ticks)
                } else {
                    Length::from_ticks(edit::written_ticks(track, event))
                }
            })
            .unwrap_or(self.length)
    }
}

/// Typing continues on the score after a click.
fn drop_focus(ctx: &egui::Context) {
    ctx.memory_mut(|memory| {
        if let Some(id) = memory.focused() {
            memory.surrender_focus(id);
        }
    });
}

fn notes(event: &ScoreEvent) -> &[Note] {
    match &event.kind {
        EventKind::Chord(notes) => notes,
        EventKind::Rest => &[],
    }
}

/// A command from the keyboard, the toolbar or the options menu.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Command {
    Undo,
    Redo,
    Length(Length),
    Dotted,
    Triplet,
    Rest,
    Tie,
    Pitch,
    AddMeasure {
        before: bool,
    },
    DeleteMeasure,
    Delete,
    Cut,
    Copy,
    Paste,
    Technique(Technique),
    /// Adds a full bend, or removes any bend.
    Bend,
    Grace {
        on_beat: bool,
    },
    /// Adds a grace note before the beat, or removes any grace note.
    GraceKey,
    Tempo,
    Meter,
    Key,
    /// Writes the selected notes under their other name, such as D flat for C sharp.
    Respell,
    /// Switches between tablature and piano roll.
    Roll,
    /// Shows or hides the panel with chords and scales.
    Library,
    /// Repeats the notes selected on the piano roll right after themselves.
    Duplicate,
    Glue,
    /// Stretches notes to the next one.
    Connect,
}

impl FretForge {
    /// Practice and Composer lay out the whole page themselves.
    pub(in crate::ui) fn score_page(&self) -> bool {
        match self.preferences.workspace {
            Workspace::Practice => true,
            Workspace::Composer => self
                .session
                .document
                .as_ref()
                .is_some_and(|document| !document.project.song.tracks.is_empty()),
            _ => false,
        }
    }

    /// Whether the piano roll stands in for the tablature.
    pub(super) fn roll_shown(&self) -> bool {
        self.composing() && self.session.composer.roll.on
    }

    /// Whether the part on the page can be written on a staff.
    pub(super) fn tablature_has_staff(&self) -> bool {
        if self.composing() {
            self.session.composer.viewport.score_clef()
        } else {
            self.session.practice.viewport.score_clef()
        }
    }

    fn composing(&self) -> bool {
        self.preferences.workspace == Workspace::Composer && self.score_page()
    }

    /// Prepares sound for edited songs and lets go of the note preview outside Composer.
    pub(in crate::ui) fn update_composer(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let song = self
            .session
            .document
            .as_ref()
            .map(|document| &document.project.song);
        if let Some(wait) = self.session.playback.rebuild_if_due(song, now) {
            ctx.request_repaint_after(wait);
        }
        if !self.composing_with_sound() {
            self.composer.sound.release();
        } else if self.composer.sound.update(now) {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }

    fn composing_with_sound(&self) -> bool {
        self.composing() && self.session.source == PlaybackSource::Synthesized
    }

    fn view(&self) -> Option<View> {
        let project = &self.session.document.as_ref()?.project;
        let track = project.song.tracks.get(self.session.practice.track)?.id;
        Some(View {
            track,
            arrangement: tuning::selected(
                &project.arrangements,
                &self.session.personal.arrangements,
                track,
            )
            .map(|arrangement| arrangement.id),
        })
    }

    pub(in crate::ui) fn composer(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(8.0, 7.0);
        let count = self
            .session
            .document
            .as_ref()
            .map_or(1, |document| document.project.song.tracks.len());
        self.session.practice.track = self.session.practice.track.min(count - 1);
        let scale = if self.session.composer.roll.on {
            let zoom = ui.input(|input| input.zoom_delta());
            (zoom != 1.0).then_some(zoom)
        } else {
            self.session.composer.viewport.wheel_zoom(ui)
        };
        if let Some(scale) = scale {
            let display = &mut self.preferences.tablature;
            display.zoom = super::zoom(display.zoom * scale);
        }
        let workspace = ui.available_rect_before_wrap();
        let recording = self.session.source == PlaybackSource::YouTube
            && self.session.video.wants_video()
            && !self.session.video.is_hidden();
        // Like in Practice, a recording has a column at the right, or the bottom of a narrow window.
        let mut video = recording
            .then(|| self.composer_video(ui, workspace))
            .flatten();
        let beside = video.is_some_and(|video| video.beside(BAR_WIDTH));
        // The video covers every menu that opens over it, so menus stay on the score's side.
        let bounds = video.map_or(workspace, |video| {
            Rect::from_min_max(workspace.min, video.score.max)
        });
        let place = if beside { bounds } else { workspace };
        let place = UiBuilder::new().max_rect(place);
        let command = ui.scope_builder(place, |ui| {
            let folded = !techniques::row_fits(ui);
            let command = self.composer_bar(ui, bounds, folded);
            if folded {
                command
            } else {
                self.technique_row(ui, bounds).or(command)
            }
        });
        if let Some(command) = command.inner {
            self.composer_command(ui.ctx(), command);
        }
        let body = workspace.with_min_y(ui.cursor().top());
        if recording && !beside {
            video = self.composer_video(ui, body);
        }
        let page = video.map_or(body, |video| {
            Rect::from_min_max(body.min, video.score.max.max(body.min))
        });
        let below = if recording {
            let video_panel = &mut self.session.video;
            video_panel.draw_practice_dock(ui, video, &mut self.preferences.video_dock)
        } else {
            None
        };
        // The divider sits on the edge of the player bar, below the page margin.
        let full = self.fretboard_place(ui, workspace, body, page, video.is_some());
        let mut score_ui = ui.new_child(UiBuilder::new().id_salt("composer_page").max_rect(page));
        score_ui.set_clip_rect(
            ui.clip_rect()
                .intersect(Rect::everything_left_of(full.right())),
        );
        self.composer_page(&mut score_ui, page, full, below);
        ui.advance_cursor_after_rect(workspace);
    }

    /// The column of the recording. Its synchronization tools are in Practice.
    fn composer_video(&mut self, ui: &Ui, body: Rect) -> Option<Placement> {
        self.session.video.exit_recording_focus(ui.ctx());
        let preferences = &mut self.preferences.video_dock;
        let video = &mut self.session.video;
        video.practice_placement(ui, body, preferences, false)
    }

    /// Everything below the toolbar. `below` is the free place under a recording.
    fn composer_page(&mut self, ui: &mut Ui, page: Rect, full: Rect, below: Option<Rect>) {
        // Also for a part without strings, which gets them here.
        self.tuning_window(ui, page.min);
        let Some(view) = self.view() else {
            return;
        };
        let strings = self
            .session
            .document
            .as_ref()
            .and_then(|document| view.tuning(&document.project).ok())
            .map(|tuning| score::string_order(tuning.open_strings()));
        let Some(strings) = strings else {
            ui.label("This part has no strings. Choose a guitar, bass or other string part to write tablature.");
            return;
        };
        let composer = &mut self.session.composer;
        if composer.string as usize >= strings.len() {
            composer.string = strings[0] as u32;
        }
        let edge = self.composer_dock(ui, full, view, &strings);
        let mut score = Rect::from_min_max(
            pos2(page.left(), ui.cursor().top()),
            pos2(page.right(), edge),
        );
        let library = self.library_width(page);
        let below = below.filter(|below| below.height() >= library::SHORTEST);
        if let Some(below) = below.filter(|_| library > 0.0) {
            let place = UiBuilder::new().id_salt("library_below").max_rect(below);
            let mut side = ui.new_child(place);
            side.set_clip_rect(below);
            self.library_panel(&mut side, below, view);
        } else if library > 0.0 && score.height() >= library::LOWEST {
            let panel = score.with_min_x(score.right() - library);
            score.max.x = panel.left();
            self.library_panel(ui, panel, view);
        }
        // Keep the cursor in view when the window or the fretboard changes the score's size.
        if std::mem::replace(&mut self.session.composer.size, score.size()) != score.size() {
            self.session.composer.reveal = true;
        }
        if score.height() > 40.0 {
            let mut child =
                ui.new_child(UiBuilder::new().id_salt("composer_score").max_rect(score));
            child.set_clip_rect(score.intersect(ui.clip_rect()));
            if self.session.composer.roll.on {
                self.roll(&mut child, score, view);
            } else {
                self.composer_score(&mut child, view, &strings);
                self.drop_on_score(&child, view, &strings);
            }
            self.composer_lists(ui.ctx(), score, view);
        }
        self.show_held(ui.ctx());
        let mut above = score;
        if self.session.composer.roll.on {
            above.max.y -= roll::lane_height(score);
        }
        self.composer_message(ui, above);
        self.measure_menu(ui);
        self.confirm_measure(ui.ctx());
        self.show_tempo_editor(ui);
    }

    fn composer_score(&mut self, ui: &mut Ui, view: View, strings: &[usize]) {
        let now = Instant::now();
        let generation = self.session.generation;
        let Some(document) = &self.session.document else {
            return;
        };
        let project = &document.project;
        let composer = &mut self.session.composer;
        composer.place = nearest(project, composer.place);
        if composer
            .shown
            .as_ref()
            .is_none_or(|(at, shown, _)| (*at, *shown) != (generation, view))
        {
            composer.shown = shown_track(project, view).map(|track| (generation, view, track));
        }
        let Some((_, _, track)) = &composer.shown else {
            return;
        };
        let playback = &mut self.session.playback;
        let mut display = self.preferences.tablature.clone();
        // Lengths are what is being written, so they are always shown.
        display.rhythm = true;
        let key = generation ^ view.arrangement.map_or(0, |id| id.as_u64_pair().0);
        if !composer.viewport.cache.interpret(
            key,
            &project.song,
            track,
            playback.timeline(),
            display.readable_midi,
        ) {
            return;
        }
        let starts = playback.timeline().starts();
        let tick = |place: Place| {
            starts
                .get(place.measure as usize)
                .map_or(0, |start| start + Tick::from(place.offset))
        };
        let selection = composer.anchor.map(|_| {
            let (from, to) = composer.range();
            let last = edit::event_at(track, to)
                .map_or(composer.length.ticks(), |event| event.duration_ticks);
            (tick(from), tick(to) + Tick::from(last))
        });
        let note = composer.selected(project, view).map(|note| note.id);
        composer.viewport.edit = Some(EditView {
            tick: tick(composer.place),
            note,
            row: strings
                .iter()
                .position(|string| *string == composer.string as usize)
                .unwrap_or(0),
            selection,
            reveal: std::mem::take(&mut composer.reveal),
        });
        let local = self.session.source != PlaybackSource::YouTube;
        let playing = local && playback.state() == State::Playing;
        let position = playing.then(|| playback.position(now)).flatten();
        composer.viewport.foot = super::neck::RISE;
        composer.viewport.waiting = playback.countdown.is_some();
        let action = composer
            .viewport
            .show(ui, &display, position, playing, false);
        if playing {
            ui.ctx().request_repaint();
        }
        if let Some(point) = self.session.composer.viewport.staff {
            self.staff_point(ui, view, strings, point);
        } else {
            self.session.composer.staff.clear();
        }
        match action {
            Some(viewport::Interaction::Edit(point)) => {
                self.composer_click(ui.ctx(), view, strings, point);
            }
            Some(viewport::Interaction::Mark(mark, rect)) => {
                self.session.composer.close_lists();
                self.open_mark(mark, Some(rect));
            }
            Some(viewport::Interaction::Measure(measure, at)) => {
                self.session.composer.open_bar_menu(measure as u32, at);
            }
            _ => {}
        }
    }

    fn composer_click(
        &mut self,
        ctx: &egui::Context,
        view: View,
        strings: &[usize],
        point: viewport::EditPoint,
    ) {
        drop_focus(ctx);
        let Some(document) = &self.session.document else {
            return;
        };
        let project = &document.project;
        let Ok(track) = view.track(project) else {
            return;
        };
        let composer = &mut self.session.composer;
        let start = self.session.playback.timeline().starts()[point.measure];
        let offset = (point.tick - start) as u32;
        let mut string = point.row.map(|row| strings[row] as u32);
        let mut unplaced = None;
        let mut place = closest(
            project,
            track,
            Place::new(point.measure as u32, offset),
            composer.length.ticks(),
        );
        if let Some(id) = point.note
            && let Some((event, note)) = track.events.iter().find_map(|event| {
                let note = notes(event).iter().find(|note| note.id == id)?;
                Some((event, note))
            })
        {
            place = Place::new(event.measure, event.offset_ticks);
            match view.fingering(project, note) {
                Some(position) => string = Some(position.string),
                None => unplaced = Some(id),
            }
        }
        if let Some(string) = string {
            composer.string = string;
        }
        self.move_cursor(place, point.extend);
        let composer = &mut self.session.composer;
        composer.reveal = false;
        if !point.extend {
            composer.unplaced = unplaced;
            composer.menu =
                point.clicked && point.note.is_some() && !self.preferences.composer_fretboard;
        }
        ctx.request_repaint();
    }

    fn move_cursor(&mut self, place: Place, extend: bool) {
        let composer = &mut self.session.composer;
        if !extend {
            composer.anchor = None;
        } else if composer.anchor.is_none() {
            composer.anchor = Some(composer.place);
        }
        composer.place = place;
        composer.reveal = true;
        composer.unplaced = None;
        composer.typed = None;
        composer.roll.picked.clear();
        composer.close_lists();
        // The player follows the cursor, so every Play button starts from here.
        let playback = &mut self.session.playback;
        if self.session.source != PlaybackSource::YouTube && playback.state() != State::Playing {
            seek(playback, place);
        }
    }

    /// Runs one edit and brings playback, the other pages and the unsaved mark up to date.
    fn edit<T>(
        &mut self,
        ctx: &egui::Context,
        action: impl FnOnce(
            &mut History<Places>,
            &mut Project,
            View,
            &mut Places,
        ) -> Result<T, EditError>,
    ) -> Option<T> {
        let view = self.view()?;
        let mut places = Places::read(&self.session);
        let session = &mut self.session;
        let document = session.document.as_mut()?;
        let composer = &mut session.composer;
        let changes = composer.history.changes();
        let plan = |song: &Song| (song.measures.clone(), song.tempos.clone());
        let before = plan(&document.project.song);
        composer.message = None;
        let result = action(
            &mut composer.history,
            &mut document.project,
            view,
            &mut places,
        );
        if composer.history.changes() != changes {
            document.mark_changed();
            places.release_notes(&document.project.song);
            places.store(session);
            session.generation = session.generation.wrapping_add(1);
            session.practice.viewport.selected = None;
            if let Some(document) = &session.document {
                let song = &document.project.song;
                session.playback.retime_later(song, Instant::now());
                if plan(song) != before {
                    // Open drafts name measures and tempos as they were.
                    session.tempo_editor = None;
                    session.video.assisted.cancel();
                    session.video.stop_marker_editing();
                }
            }
            ctx.request_repaint();
        }
        match result {
            Ok(value) => Some(value),
            Err(error) => {
                self.say(ctx, error.0);
                None
            }
        }
    }

    fn say(&mut self, ctx: &egui::Context, text: impl Into<String>) {
        let now = ctx.input(|input| input.time);
        self.session.composer.message = Some((text.into(), now));
        ctx.request_repaint();
    }

    /// Writes a fret at the cursor and plays it.
    fn write_fret(&mut self, ctx: &egui::Context, position: Fingering) -> bool {
        if self.session.composer.roll.on {
            return self.write_roll_fret(ctx, position);
        }
        let composer = &self.session.composer;
        let (place, length) = (composer.place, composer.length);
        let written = self
            .edit(ctx, |history, project, view, _| {
                history.write(project, view, place, position, length)
            })
            .is_some();
        let composer = &mut self.session.composer;
        composer.string = position.string;
        composer.anchor = None;
        composer.unplaced = None;
        composer.close_lists();
        if written {
            self.hear_selected();
        }
        written
    }

    fn hear_selected(&mut self) {
        let pitch = self.view().and_then(|view| {
            let project = &self.session.document.as_ref()?.project;
            let composer = &self.session.composer;
            composer
                .selected(project, view)
                .map(|note| note.pitch)
                .or_else(|| composer.roll.spare().map(|block| block.pitch))
        });
        if let Some(pitch) = pitch {
            self.hear_pitch(pitch);
        }
    }

    fn hear_pitch(&mut self, pitch: fretforge::music::Pitch) {
        self.hear_pitches(&[pitch]);
    }

    fn hear_pitches(&mut self, pitches: &[fretforge::music::Pitch]) {
        let Some(view) = self.view() else {
            return;
        };
        if self.session.playback.state() == State::Playing || !self.composing_with_sound() {
            return;
        }
        let Some(project) = self.session.document.as_ref().map(|d| &d.project) else {
            return;
        };
        if let Ok(track) = view.track(project) {
            self.composer
                .sound
                .play(track, pitches, &self.preferences.audio);
        }
    }

    fn type_digit(&mut self, ctx: &egui::Context, digit: u16) {
        let now = ctx.input(|input| input.time);
        let string = self.session.composer.string;
        let first = self
            .session
            .composer
            .typed
            .take()
            .filter(|typed| (1..=3).contains(&typed.digit) && now - typed.time < DIGIT_TIME);
        if let Some(first) = first {
            let fret = first.digit * 10 + digit;
            let limit = self.view().and_then(|view| {
                let project = &self.session.document.as_ref()?.project;
                Some(view.tuning(project).ok()?.fret_count())
            });
            if limit.is_some_and(|limit| fret > limit) {
                let limit = limit.unwrap_or(0);
                self.say(
                    ctx,
                    format!("Fret {fret} is too high. This instrument has {limit} frets here."),
                );
                return;
            }
            // Both digits are one step for undo.
            if first.changed {
                self.edit(ctx, |history, project, _, places| {
                    history.undo(project, places)
                });
            }
            self.write_fret(ctx, Fingering { string, fret });
            return;
        }
        let changes = self.session.composer.history.changes();
        if self.write_fret(
            ctx,
            Fingering {
                string,
                fret: digit,
            },
        ) {
            let composer = &mut self.session.composer;
            composer.typed = Some(Typed {
                digit,
                time: now,
                changed: composer.history.changes() != changes,
            });
        }
    }

    fn composer_command(&mut self, ctx: &egui::Context, command: Command) {
        let Some(view) = self.view() else {
            return;
        };
        if command == Command::Library {
            let library = &mut self.composer.library;
            library.open = !library.open;
            return;
        }
        let composer = &mut self.session.composer;
        composer.typed = None;
        composer.close_lists();
        if composer.roll.on && self.roll_command(ctx, view, command) {
            return;
        }
        let composer = &self.session.composer;
        let (from, to) = composer.range();
        let (place, string, chosen) = (composer.place, composer.string, composer.length);
        let measure = place.measure;
        match command {
            Command::Undo | Command::Redo => {
                let undo = command == Command::Undo;
                let applied = self
                    .edit(ctx, |history, project, _, places| {
                        if undo {
                            history.undo(project, places)
                        } else {
                            history.redo(project, places)
                        }
                    })
                    .flatten();
                if let Some(applied) = applied {
                    self.move_cursor(applied.place, false);
                }
            }
            Command::Length(length) => self.choose_length(ctx, length),
            Command::Dotted | Command::Triplet => {
                let Some(track) = self
                    .session
                    .document
                    .as_ref()
                    .and_then(|document| view.track(&document.project).ok())
                else {
                    return;
                };
                let mut length = self.session.composer.current_length(track);
                let grouped =
                    edit::event_at(track, place).is_some_and(|event| edit::in_tuplet(track, event));
                if command == Command::Dotted {
                    length.dotted = !length.dotted;
                    length.triplet = false;
                } else {
                    length.triplet = !(length.triplet || grouped);
                    length.dotted = false;
                    if grouped {
                        let plain = self.edit(ctx, |history, project, view, _| {
                            history.plain(project, view, place)
                        });
                        if plain.is_some() {
                            self.session.composer.length = length;
                        }
                        return;
                    }
                }
                self.choose_length(ctx, length);
            }
            Command::Rest => {
                self.edit(ctx, |history, project, view, _| {
                    history.rest(project, view, place, chosen)
                });
            }
            Command::Tie => {
                self.edit(ctx, |history, project, view, _| {
                    history.tie(project, view, place, string, chosen)
                });
            }
            Command::Pitch => self.session.composer.pitch = Some(Default::default()),
            Command::AddMeasure { before } => {
                let at = if before { measure } else { measure + 1 };
                let added = self.edit(ctx, |history, project, _, places| {
                    history.add_measure(project, at, places)
                });
                if added.is_some() {
                    self.move_cursor(Place::new(at, 0), false);
                }
            }
            Command::DeleteMeasure => self.ask_delete_measure(ctx, measure),
            Command::Delete => {
                let selected = self
                    .session
                    .document
                    .as_ref()
                    .and_then(|doc| self.session.composer.selected(&doc.project, view))
                    .map(|note| note.id);
                let all = self.session.composer.anchor.is_some();
                self.edit(ctx, |history, project, view, _| match selected {
                    _ if all => history.delete_range(project, view, from, to),
                    Some(note) => history.delete_note(project, view, place, note),
                    None => Ok(()),
                });
                self.session.composer.anchor = None;
                self.session.composer.unplaced = None;
            }
            Command::Technique(technique) => self.apply_technique(ctx, view, technique),
            Command::Bend => {
                let bent = self.marks(view, |marks| marks.bent()).unwrap_or(false);
                let bend = (!bent).then_some(Bend::FULL);
                self.apply_technique(ctx, view, Technique::Bend(bend));
            }
            Command::Grace { on_beat } => self.apply_grace(ctx, view, on_beat),
            Command::GraceKey => {
                let current = self.marks(view, |marks| marks.grace()).flatten();
                self.apply_grace(ctx, view, current.unwrap_or(false));
            }
            Command::Tempo => {
                self.open_tempo_box(from.measure, to.measure);
                self.session.composer.reveal = true;
            }
            Command::Roll => self.toggle_roll(),
            // Only the piano roll has these.
            Command::Duplicate | Command::Glue | Command::Connect | Command::Library => {}
            Command::Meter => self.open_mark(ScoreMark::Meter(measure as usize), None),
            Command::Key => self.open_mark(ScoreMark::Key(measure as usize), None),
            Command::Respell => self.respell(ctx, view, place),
            Command::Copy | Command::Cut => {
                let cut = command == Command::Cut;
                let clip = self.edit(ctx, |history, project, view, _| {
                    let inside = |note: &edit::Block, starts: &[Tick]| {
                        (from..=to).contains(&edit::place_at(starts, note.start))
                    };
                    let starts = edit::starts(&project.song);
                    let ids: Vec<_> = edit::blocks(project, view)
                        .iter()
                        .filter(|note| inside(note, &starts))
                        .map(edit::Block::id)
                        .collect();
                    let notes = NoteClip::copy(project, view, &ids).ok();
                    let clip = if cut {
                        history.cut(project, view, from, to)
                    } else {
                        Clip::copy(project, view, from, to)
                    };
                    Ok((clip?, notes))
                });
                if let Some((clip, notes)) = clip {
                    self.composer.clip = Some(clip);
                    self.composer.notes = notes;
                    // Windows only reports Ctrl+V when its clipboard holds text.
                    ctx.copy_text("FretForge tablature".into());
                    if cut {
                        self.move_cursor(from, false);
                    }
                }
            }
            Command::Paste => {
                let Some(clip) = self.composer.clip.clone() else {
                    self.paste_notes(ctx, view);
                    return;
                };
                let after = self.edit(ctx, |history, project, view, _| {
                    history.paste(project, view, from, &clip)
                });
                if let Some(after) = after {
                    self.move_cursor(after, false);
                }
            }
        }
    }

    fn respell(&mut self, ctx: &egui::Context, view: View, near: Place) {
        let pick = self.pick(view).unwrap_or(Pick::Notes(&[]));
        self.edit(ctx, |history, project, view, _| {
            history.respell(project, view, near, pick)
        });
    }

    fn marks<T>(&self, view: View, read: impl FnOnce(&techniques::Marks<'_>) -> T) -> Option<T> {
        let project = &self.session.document.as_ref()?.project;
        Some(read(&techniques::Marks::of(
            &self.session.composer,
            project,
            view,
        )))
    }

    /// The selected stretch, or else the note at the cursor.
    fn pick(&self, view: View) -> Option<Pick<'static>> {
        let composer = &self.session.composer;
        if composer.anchor.is_some() {
            let (from, to) = composer.range();
            return Some(Pick::Range(from, to));
        }
        let project = &self.session.document.as_ref()?.project;
        composer
            .selected(project, view)
            .map(|note| Pick::Note(note.id))
    }

    fn apply_technique(&mut self, ctx: &egui::Context, view: View, technique: Technique) {
        if self.session.composer.roll.on {
            let ids: Vec<Uuid> = self
                .session
                .document
                .as_ref()
                .map(|doc| self.session.composer.picked_notes(&doc.project, view))
                .unwrap_or_default()
                .into_iter()
                .map(|(first, last)| {
                    if technique.leaves() {
                        last.id
                    } else {
                        first.id
                    }
                })
                .collect();
            if ids.is_empty() && !self.session.composer.roll.picked.is_empty() {
                self.say(
                    ctx,
                    "This note is past the end of the song. Add measures first.",
                );
                return;
            }
            let place = self.session.composer.place;
            self.edit(ctx, |history, project, view, _| {
                history.technique(project, view, place, Pick::Notes(&ids), technique)
            });
            return;
        }
        let Some(pick) = self.pick(view) else {
            self.say(ctx, "Select a note first.");
            return;
        };
        let place = self.session.composer.range().0;
        self.edit(ctx, |history, project, view, _| {
            history.technique(project, view, place, pick, technique)
        });
    }

    fn apply_grace(&mut self, ctx: &egui::Context, view: View, on_beat: bool) {
        let note = match self.pick(view) {
            Some(Pick::Note(note)) => note,
            Some(Pick::Range(..) | Pick::Notes(_)) => {
                self.say(ctx, "Select a single note to give it a grace note.");
                return;
            }
            None => {
                self.say(ctx, "Select a note first.");
                return;
            }
        };
        let place = self.session.composer.place;
        let moved = self.edit(ctx, |history, project, view, _| {
            history.grace(project, view, place, note, on_beat)
        });
        // The cursor goes to a new grace note, so its fret can be typed right away.
        if let Some(place) = moved {
            let picked = std::mem::take(&mut self.session.composer.roll.picked);
            self.move_cursor(place, false);
            self.session.composer.roll.picked = picked;
        }
    }

    /// Sets the length for new notes, and of the notes at the cursor or in the selection.
    fn choose_length(&mut self, ctx: &egui::Context, length: Length) {
        let (from, to) = self.session.composer.range();
        let fits = self.edit(ctx, |history, project, view, _| {
            let recorded = view.track(project)?.performance.is_some();
            if recorded {
                return Ok(());
            }
            history.set_length(project, view, from, to, length)
        });
        if fits.is_some() {
            self.session.composer.length = length;
            self.session.composer.roll.kept = None;
        }
    }

    /// Deletes a measure, after a question if that also deletes sync points.
    fn ask_delete_measure(&mut self, ctx: &egui::Context, measure: u32) {
        let points = self
            .session
            .document
            .as_ref()
            .map_or(0, |doc| edit::sync_points(&doc.project, measure));
        if points > 0 {
            self.session.composer.confirm = Some((measure, points));
        } else {
            self.delete_measure(ctx, measure);
        }
    }

    /// The menu of a right-clicked measure, in both views.
    fn measure_menu(&mut self, ui: &Ui) {
        let Some((measure, at)) = self.session.composer.bar_menu else {
            return;
        };
        let mut open = true;
        let chosen = egui::Popup::new(
            egui::Id::new("composer_measure_menu"),
            ui.ctx().clone(),
            at,
            ui.layer_id(),
        )
        .kind(egui::PopupKind::Menu)
        .open_bool(&mut open)
        .width(210.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            let mut chosen = None;
            for (label, tempo) in [
                (format!("Tempo at measure {}\u{2026}", measure + 1), true),
                (format!("Delete measure {}", measure + 1), false),
            ] {
                if design::list_row(ui, false, &label, "", &label).clicked() {
                    chosen = Some(tempo);
                }
            }
            chosen
        })
        .and_then(|menu| menu.inner);
        if chosen.is_some() || !open {
            self.session.composer.bar_menu = None;
        }
        match chosen {
            Some(true) => {
                self.move_cursor(Place::new(measure, 0), false);
                self.open_tempo_box(measure, measure);
            }
            Some(false) => self.ask_delete_measure(ui.ctx(), measure),
            None => {}
        }
    }

    fn delete_measure(&mut self, ctx: &egui::Context, measure: u32) {
        let deleted = self.edit(ctx, |history, project, _, places| {
            history.delete_measure(project, measure, places)
        });
        if deleted.is_some() {
            let last = self.session.document.as_ref().map_or(0, |doc| {
                doc.project.song.measures.len().saturating_sub(1) as u32
            });
            self.move_cursor(Place::new(measure.min(last), 0), false);
        }
    }

    fn confirm_measure(&mut self, ctx: &egui::Context) {
        let Some((measure, points)) = self.session.composer.confirm else {
            return;
        };
        let mut answer = None;
        egui::Modal::new(egui::Id::new("delete_synced_measure")).show(ctx, |ui| {
            ui.set_max_width(380.0);
            ui.label(Type::Section.text(format!("Delete measure {}?", measure + 1)));
            ui.label(format!(
                "It has {}. Deleting the measure also deletes {}. Undo brings both back.",
                design::count(points, "sync point"),
                if points == 1 { "it" } else { "them" }
            ));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if design::action(ui, "Delete measure", design::Action::Destructive).clicked() {
                    answer = Some(true);
                }
                if design::action(ui, "Cancel", design::Action::Secondary).clicked() {
                    answer = Some(false);
                }
            });
            if ui.input(|input| input.key_pressed(Key::Escape)) {
                answer = Some(false);
            }
        });
        if let Some(delete) = answer {
            self.session.composer.confirm = None;
            if delete {
                self.delete_measure(ctx, measure);
            }
        }
    }

    /// A short note above the divider, for edits that could not be made.
    fn composer_message(&mut self, ui: &mut Ui, score: Rect) {
        let now = ui.input(|input| input.time);
        let Some((text, since)) = &self.session.composer.message else {
            return;
        };
        let left = MESSAGE_TIME - (now - since);
        if left <= 0.0 {
            self.session.composer.message = None;
            return;
        }
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(left));
        let p = Palette::of(ui);
        let galley = ui.painter().layout(
            text.clone(),
            Type::Body.font(),
            p.text,
            (score.width() * 0.4).clamp(160.0, 460.0),
        );
        let size = galley.size() + vec2(24.0, 14.0);
        let rect = Align2::LEFT_BOTTOM.align_size_within_rect(size, score.shrink2(vec2(2.0, 12.0)));
        ui.painter().rect(
            rect,
            design::spacing::CONTROL_RADIUS,
            p.raised,
            egui::Stroke::new(1.0_f32, p.warning),
            egui::StrokeKind::Inside,
        );
        ui.painter()
            .galley(rect.min + vec2(12.0, 7.0), galley, p.text);
        let response = ui.interact(rect, ui.id().with("composer_message"), egui::Sense::hover());
        let text = text.clone();
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &text));
    }

    /// Keyboard editing. Keys that Composer uses no longer reach the player shortcuts.
    pub(super) fn composer_keys(&mut self, ctx: &egui::Context) {
        if !self.composing() || self.session.composer.confirm.is_some() {
            return;
        }
        let Some(view) = self.view() else {
            return;
        };
        let strings = {
            let Some(document) = &self.session.document else {
                return;
            };
            let Ok(tuning) = view.tuning(&document.project) else {
                return;
            };
            score::string_order(tuning.open_strings())
        };
        // Arrow keys and Space belong to a button reached with Tab.
        let on_button = ctx.memory(|memory| memory.focused().is_some());
        let on_roll = self.session.composer.roll.on;
        let mut keys = Vec::new();
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                let used = match event {
                    Event::Copy => Some(Input::Do(Command::Copy)),
                    Event::Cut => Some(Input::Do(Command::Cut)),
                    Event::Paste(_) => Some(Input::Do(Command::Paste)),
                    Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        repeat,
                        ..
                    } => match roll_input_for(*key, *modifiers, on_button).filter(|_| on_roll) {
                        Some(input) => Some(input),
                        None => input_for(*key, *modifiers, *repeat, on_button),
                    },
                    _ => None,
                };
                keys.extend(used);
                used.is_none()
            });
        });
        for key in keys {
            self.composer_input(ctx, view, &strings, key);
        }
    }

    fn composer_input(&mut self, ctx: &egui::Context, view: View, strings: &[usize], input: Input) {
        if self.session.composer.roll.on && self.roll_input(ctx, view, input) {
            return;
        }
        let composer = &mut self.session.composer;
        let (place, step) = (composer.place, composer.length.ticks());
        let row = strings
            .iter()
            .position(|string| *string == composer.string as usize)
            .unwrap_or(0);
        match input {
            Input::Do(command) => self.composer_command(ctx, command),
            Input::Digit(digit) => self.type_digit(ctx, digit),
            Input::Escape => {
                composer.anchor = None;
                composer.close_lists();
                composer.message = None;
            }
            Input::Row(change) => {
                let row = row.saturating_add_signed(change).min(strings.len() - 1);
                composer.string = strings[row] as u32;
                composer.typed = None;
                composer.unplaced = None;
                composer.anchor = None;
                composer.reveal = true;
                composer.close_lists();
            }
            Input::Beat { forward, extend } => {
                let next = self.session.document.as_ref().and_then(|document| {
                    let song = &document.project.song;
                    let track = view.track(&document.project).ok()?;
                    if forward {
                        edit::next_place(song, track, place, step)
                    } else {
                        edit::previous_place(song, track, place, step)
                    }
                });
                self.move_cursor(next.unwrap_or(place), extend);
            }
            Input::Measure { forward } => {
                let count = self
                    .session
                    .playback
                    .timeline()
                    .starts()
                    .len()
                    .saturating_sub(1) as u32;
                let measure = if forward {
                    (place.measure + 1).min(count.saturating_sub(1))
                } else if place.offset > 0 {
                    place.measure
                } else {
                    place.measure.saturating_sub(1)
                };
                self.move_cursor(Place::new(measure, 0), false);
            }
            Input::Shift { up } => self.move_note(ctx, view, up),
            Input::Longer | Input::Shorter => {
                let Some(track) = self
                    .session
                    .document
                    .as_ref()
                    .and_then(|document| view.track(&document.project).ok())
                else {
                    return;
                };
                let length = self.session.composer.current_length(track);
                let length = if matches!(input, Input::Longer) {
                    length.longer()
                } else {
                    length.shorter()
                };
                self.composer_command(ctx, Command::Length(length));
            }
            Input::Pitch(semitones) => self.shift_pitch(ctx, view, semitones),
            Input::Held | Input::Step { .. } | Input::Write | Input::Tidy => {}
            Input::Play => {
                let now = Instant::now();
                if self.session.source == PlaybackSource::YouTube {
                    #[cfg(all(windows, feature = "webview2"))]
                    self.session.video.toggle_play();
                    return;
                }
                let playback = &mut self.session.playback;
                if playback.state() == State::Playing {
                    playback.pause(now);
                } else {
                    seek(playback, place);
                    playback.play(now);
                }
                ctx.request_repaint();
            }
        }
    }

    /// Plays the selected note on the next string that can reach it.
    fn move_note(&mut self, ctx: &egui::Context, view: View, up: bool) {
        let composer = &self.session.composer;
        let place = composer.place;
        let note = self
            .session
            .document
            .as_ref()
            .and_then(|document| composer.selected(&document.project, view))
            .map(|note| note.id);
        let Some(note) = note else {
            self.say(ctx, "Move to a note first.");
            return;
        };
        let moved = self.edit(ctx, |history, project, view, _| {
            history.move_string(project, view, place, note, up)
        });
        if let Some(position) = moved {
            let composer = &mut self.session.composer;
            composer.string = position.string;
            composer.unplaced = None;
            composer.close_lists();
            self.hear_selected();
        }
    }

    /// Plays the selected note at a chosen position.
    fn refinger(&mut self, ctx: &egui::Context, note: Uuid, position: Fingering) {
        let place = self.session.composer.place;
        let moved = self.edit(ctx, |history, project, view, _| {
            history.refinger(project, view, place, note, position)
        });
        if moved.is_some() {
            let composer = &mut self.session.composer;
            composer.string = position.string;
            composer.unplaced = None;
            composer.close_lists();
            self.hear_selected();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Input {
    Do(Command),
    Digit(u16),
    Row(isize),
    Beat {
        forward: bool,
        extend: bool,
    },
    Measure {
        forward: bool,
    },
    /// Same pitch on another string.
    Shift {
        up: bool,
    },
    Longer,
    Shorter,
    Play,
    Escape,
    /// A held key that acts only once.
    Held,
    /// Moves notes by semitones.
    Pitch(i16),
    /// Moves notes on the piano roll by one grid step.
    Step {
        forward: bool,
    },
    /// Writes a note at the cursor of the piano roll.
    Write,
    /// Moves notes to the grid.
    Tidy,
}

/// Keys that only the piano roll has.
fn roll_input_for(key: Key, modifiers: Modifiers, on_button: bool) -> Option<Input> {
    let plain = modifiers.is_none();
    let ctrl = modifiers.ctrl && !modifiers.alt;
    let alt = modifiers.alt && !modifiers.ctrl && !modifiers.shift;
    Some(match key {
        Key::Q if plain => Input::Tidy,
        Key::B if ctrl && !modifiers.shift => Input::Do(Command::Duplicate),
        Key::Enter if plain && !on_button => Input::Write,
        Key::ArrowLeft | Key::ArrowRight if alt && !on_button => Input::Step {
            forward: key == Key::ArrowRight,
        },
        _ => return None,
    })
}

/// The string whose open pitch is closest below a pitch.
fn closest_row(tuning: &fretforge::music::Tuning, pitch: i16) -> u32 {
    let open = tuning.open_strings();
    (0..open.len())
        .min_by_key(|string| {
            let distance = pitch - open[*string].0;
            (distance < 0, distance.abs())
        })
        .unwrap_or(0) as u32
}

fn input_for(key: Key, modifiers: Modifiers, repeat: bool, on_button: bool) -> Option<Input> {
    let plain = !modifiers.ctrl && !modifiers.alt && !modifiers.command;
    let ctrl = modifiers.ctrl && !modifiers.alt;
    let digits = [
        Key::Num0,
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
        Key::Num9,
    ];
    if plain
        && !modifiers.shift
        && let Some(digit) = digits.iter().position(|item| *item == key)
    {
        return (!repeat).then_some(Input::Digit(digit as u16));
    }
    let arrow = matches!(
        key,
        Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
    );
    if on_button && (arrow || matches!(key, Key::Space | Key::Escape)) {
        return None;
    }
    let forward = key == Key::ArrowRight;
    let up = key == Key::ArrowUp;
    Some(match key {
        Key::ArrowLeft | Key::ArrowRight if plain => Input::Beat {
            forward,
            extend: modifiers.shift,
        },
        Key::ArrowLeft | Key::ArrowRight if ctrl => Input::Measure { forward },
        Key::ArrowUp | Key::ArrowDown if modifiers.alt && !modifiers.ctrl => Input::Shift { up },
        Key::ArrowUp | Key::ArrowDown if ctrl => {
            let step = if modifiers.shift { 12 } else { 1 };
            Input::Pitch(if up { step } else { -step })
        }
        Key::ArrowUp | Key::ArrowDown if plain => Input::Row(if up { -1 } else { 1 }),
        Key::Z if ctrl && modifiers.shift => Input::Do(Command::Redo),
        Key::Z if ctrl => Input::Do(Command::Undo),
        Key::Y if ctrl => Input::Do(Command::Redo),
        Key::Plus | Key::Equals if plain => Input::Shorter,
        Key::Minus if plain => Input::Longer,
        Key::Period if plain => Input::Do(Command::Dotted),
        Key::Slash if plain => Input::Do(Command::Triplet),
        _ if plain && technique_for(key, modifiers.shift).is_some() => {
            match technique_for(key, modifiers.shift) {
                Some(command) if !repeat => Input::Do(command),
                _ => Input::Held,
            }
        }
        _ if !plain || modifiers.shift => return None,
        Key::R => Input::Do(Command::Rest),
        Key::T => Input::Do(Command::Tie),
        Key::N => Input::Do(Command::Pitch),
        Key::J if !repeat => Input::Do(Command::Respell),
        Key::Insert => Input::Do(Command::AddMeasure { before: false }),
        Key::Delete | Key::Backspace => Input::Do(Command::Delete),
        Key::Space => Input::Play,
        Key::Escape => Input::Escape,
        _ => return None,
    })
}

/// Technique keys, close to those of Guitar Pro.
fn technique_for(key: Key, shift: bool) -> Option<Command> {
    let technique = match (key, shift) {
        // Some keyboards need Shift for these two.
        (Key::Semicolon, _) => Technique::Accent,
        (Key::Exclamationmark, _) => Technique::Staccato,
        (Key::S, picked) => Technique::Slide { picked },
        (Key::V, true) => Technique::Vibrato(VibratoWidth::Wide),
        (Key::V, false) => Technique::Vibrato(VibratoWidth::Narrow),
        (_, true) => return None,
        (Key::B, _) => return Some(Command::Bend),
        (Key::G, _) => return Some(Command::GraceKey),
        (Key::H, _) => Technique::Legato,
        (Key::P, _) => Technique::PalmMute,
        (Key::I, _) => Technique::LetRing,
        (Key::X, _) => Technique::Dead,
        (Key::Y, _) => Technique::Harmonic(HarmonicKind::Natural),
        (Key::O, _) => Technique::Ghost,
        _ => return None,
    };
    Some(Command::Technique(technique))
}

fn seek(playback: &mut crate::ui::audition::Audition, place: Place) {
    let tick = playback
        .timeline()
        .starts()
        .get(place.measure as usize)
        .map(|start| start + Tick::from(place.offset));
    if let Some(tick) = tick {
        playback.seek(tick, Instant::now());
    }
}

/// Keeps the cursor inside the song after undo or an edit on another page.
fn nearest(project: &Project, place: Place) -> Place {
    let last = project.song.measures.len().saturating_sub(1) as u32;
    let length = project
        .song
        .measures
        .get(place.measure as usize)
        .and_then(|measure| measure.duration_ticks());
    match length {
        Some(length) if place.offset < length => place,
        Some(_) => Place::new(place.measure, 0),
        None => Place::new(last, 0),
    }
}

/// The place that can be edited closest to a click.
fn closest(project: &Project, track: &Track, target: Place, step: u32) -> Place {
    let mut best = Place::new(target.measure, 0);
    let mut at = best;
    while let Some(next) = edit::next_place(&project.song, track, at, step)
        && next.measure == target.measure
    {
        if next.offset.abs_diff(target.offset) < best.offset.abs_diff(target.offset) {
            best = next;
        }
        at = next;
    }
    best
}

/// The track as it is edited: with the arrangement's positions, and a rest in empty measures.
fn shown_track(project: &Project, view: View) -> Option<Track> {
    let source = view.track(project).ok()?;
    let mut track = view
        .arrangement
        .and_then(|id| project.arrangements.iter().find(|item| item.id == id))
        .map_or_else(|| source.clone(), |item| item.project_track(source));
    if track.performance.is_none() {
        let mut used = vec![false; project.song.measures.len()];
        for event in &track.events {
            if let Some(used) = used.get_mut(event.measure as usize) {
                *used = true;
            }
        }
        for (index, measure) in project.song.measures.iter().enumerate() {
            if !used[index]
                && let Some(duration_ticks) = measure.duration_ticks()
            {
                track.events.push(ScoreEvent {
                    measure: index as u32,
                    voice: 0,
                    offset_ticks: 0,
                    duration_ticks,
                    kind: EventKind::Rest,
                });
            }
        }
    }
    Some(track)
}
