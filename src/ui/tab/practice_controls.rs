//! Shared controls and local practice data for the current song.
use std::time::Instant;

use eframe::egui::{self, Key, Modifiers, Ui};
use fretforge::{
    audio::practice::{Options, Trainer},
    music::{EventKind, Song, Tick},
    transport::{State, Timeline},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Display, Mode};
use crate::ui::{FretForge, audition::Audition};

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(in crate::ui) struct Personal {
    pub track: Option<Uuid>,
    pub arrangements: std::collections::BTreeMap<Uuid, Uuid>,
    tick: Tick,
    pass: Option<usize>,
    speed: Option<f64>,
    bounds: (Option<Tick>, Option<Tick>),
    enabled: bool,
    zoom: Option<f32>,
    layout: Option<Mode>,
    options: Options,
    trainer: Trainer,
    recording_practice: fretforge::recording::practice::Settings,
    bookmarks: Vec<Bookmark>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Bookmark {
    name: String,
    notes: String,
    tick: Tick,
    range: Option<(Tick, Tick)>,
    speed: f64,
    track: Option<Uuid>,
    #[serde(default)]
    note: Option<Uuid>,
}

impl Bookmark {
    fn destination(&self, song: &Song, timeline: &Timeline) -> Option<Tick> {
        if let Some((a, b)) = self.range {
            return (a < b && b <= timeline.end()).then_some(a);
        }
        if let Some(id) = self.note {
            return song
                .tracks
                .iter()
                .flat_map(|track| &track.events)
                .find_map(|event| {
                    if let EventKind::Chord(notes) = &event.kind
                        && notes.iter().any(|note| note.id == id)
                    {
                        Some(
                            timeline.starts()[event.measure as usize]
                                + Tick::from(event.offset_ticks),
                        )
                    } else {
                        None
                    }
                });
        }
        (self.tick < timeline.end()).then_some(self.tick)
    }
}

impl Personal {
    pub fn capture(&mut self, playback: &mut Audition, track: Option<Uuid>, display: &Display) {
        let (pass, tick) = playback.occurrence(Instant::now());
        self.pass = Some(pass);
        self.tick = (tick.floor() as Tick).min(playback.timeline().end().saturating_sub(1));
        self.track = track;
        self.speed = Some(playback.speed());
        self.bounds = playback.bounds;
        self.enabled = playback.enabled;
        self.zoom = Some(display.zoom);
        self.layout = Some(display.mode);
        self.options = playback.options;
        self.trainer = playback.trainer;
    }

    pub fn restore(&self, playback: &mut Audition, display: &mut Display) {
        let now = Instant::now();
        let end = playback.timeline().end();
        if self.tick < end {
            playback.restore_position(self.tick, self.pass, now);
        }
        playback.set_speed(self.speed.unwrap_or(1.0), now);
        playback.options = self.options.normalized();
        playback.trainer = self.trainer.normalized();
        playback.apply_options();
        playback.set_bounds(
            (
                self.bounds.0.filter(|a| *a < end),
                self.bounds.1.filter(|b| *b <= end),
            ),
            self.enabled,
            now,
        );
        if let Some(zoom) = self.zoom {
            display.zoom = zoom;
        }
        if let Some(layout) = self.layout {
            display.mode = layout;
        }
    }
}

pub(in crate::ui) fn controls(
    ui: &mut Ui,
    playback: &mut Audition,
    master: &mut u8,
    now: Instant,
) -> bool {
    playback.update(now);
    let (seconds, end) = playback.progress(now);
    if end <= 0.0 {
        return false;
    }
    let mut reveal = false;
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(if playback.state() == State::Playing {
                "Pause"
            } else {
                "Play"
            })
            .on_hover_text("Play or pause (Space)")
            .clicked()
        {
            play_pause(playback, now);
        }
        if ui.button("Stop").clicked() {
            playback.stop();
            reveal = true;
        }
        for (label, direction) in [("Previous measure", -1), ("Next measure", 1)] {
            if ui.button(label).clicked() {
                playback.measure_step(direction, now);
                reveal = true;
            }
        }
        for (label, delta) in [("−5 s", -5.0), ("+5 s", 5.0)] {
            if ui.button(label).clicked() {
                playback.seek_seconds(seconds + delta * playback.speed(), now);
                reveal = true;
            }
        }
        let mut speed = playback.speed() * 100.0;
        ui.menu_button(format!("{speed:.0}%"), |ui| {
            ui.label("Playback speed");
            for percent in [25, 50, 75, 100, 125, 150, 200] {
                if ui.button(format!("{percent}%")).clicked() {
                    playback.set_speed(f64::from(percent) / 100.0, now);
                    ui.close();
                }
            }
            if ui
                .add(
                    egui::DragValue::new(&mut speed)
                        .range(25.0..=200.0)
                        .suffix("%"),
                )
                .changed()
            {
                playback.set_speed(speed / 100.0, now);
            }
        })
        .response
        .on_hover_text("Playback speed and presets");
        if ui
            .selectable_label(playback.enabled, "Loop")
            .on_hover_text("Toggle A–B loop (L)")
            .clicked()
        {
            playback.toggle_loop(now);
            reveal = true;
        }
        ui.add_enabled_ui(playback.synthesized(), |ui| {
            if ui
                .toggle_value(&mut playback.options.metronome, "Metronome")
                .changed()
            {
                playback.apply_options();
            }
            if ui
                .selectable_label(playback.options.count_length() != 0, "Count-in")
                .clicked()
            {
                toggle_count(playback);
            }
        });
        if ui
            .add(
                egui::DragValue::new(master)
                    .range(0..=100)
                    .prefix("Volume ")
                    .suffix("%"),
            )
            .changed()
        {
            playback.set_master(*master);
        }
        ui.label(if playback.synthesized() {
            "Synthesized"
        } else {
            "Silent preview"
        });
    });
    ui.horizontal_wrapped(|ui| {
        let mut seek = seconds;
        let label = ui.label("Progress");
        // Keep the timeline on the expanded, unscaled musical axis even when training alters speed.
        if ui
            .add(egui::Slider::new(&mut seek, 0.0..=end).show_value(false))
            .labelled_by(label.id)
            .on_hover_text("Seek in expanded playback order, including repeats")
            .changed()
        {
            playback.seek_seconds(seek, now);
            reveal = true;
        }
        let speed = playback.speed();
        let duration_hint = if playback.repeat_error().is_some() || playback.unresolved_navigation() {
            "Duration at the current speed omits unresolved navigation. Loop rests and count-in are excluded."
        } else {
            "Score duration at the current speed. Loop rests and count-in are excluded."
        };
        ui.label(format!(
            "{} / {}",
            time_label(seconds / speed),
            time_label(playback.effective_duration())
        )).on_hover_text(duration_hint);
        if let Some(p) = playback.position(now) {
            ui.menu_button(format!(
                "Measure {} · Beat {} · {:.1} BPM",
                p.measure + 1,
                p.beat + 1,
                f64::from(p.milli_bpm) / 1000.0 * speed
            ), |ui| {
                let mut measure = p.measure + 1;
                let count = playback.timeline().starts().len().saturating_sub(1);
                let label = ui.label("Go to written measure");
                if ui.add(egui::DragValue::new(&mut measure).range(1..=count)).labelled_by(label.id).changed()
                    && let Some(&tick) = playback.timeline().starts().get(measure - 1)
                {
                    playback.seek(tick, now);
                    reveal = true;
                }
            }).response.on_hover_text("Show the current measure, beat, and effective tempo. Open to seek by measure number.");
        }
        if let Some(pulses) = playback.countdown {
            ui.strong(if pulses == 0 {
                "Loop rest".into()
            } else {
                format!("Count-in · {pulses}")
            });
        }
        if playback.training {
            ui.strong(format!(
                "Training · stage {}",
                playback.training_progress[0]
            ));
        }
    });
    reveal
}

fn time_label(seconds: f64) -> String {
    let seconds = seconds.floor() as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn play_pause(playback: &mut Audition, now: Instant) {
    if playback.state() == State::Playing {
        playback.pause(now);
    } else {
        playback.play(now);
    }
}

fn toggle_count(playback: &mut Audition) {
    playback.options.toggle_count();
    playback.apply_options();
}

fn shortcut_allowed(focused: bool, modal: bool) -> bool {
    !focused && !modal
}

#[derive(Clone, Copy)]
enum PracticeAction {
    PlayPause,
    Beat(i32),
    Measure(i32),
    ToggleLoop,
    SetA,
    SetB,
    Metronome,
    CountIn,
}

const PRACTICE_SHORTCUTS: &[(Key, Modifiers, PracticeAction)] = &[
    (Key::Space, Modifiers::NONE, PracticeAction::PlayPause),
    (Key::ArrowLeft, Modifiers::CTRL, PracticeAction::Measure(-1)),
    (Key::ArrowRight, Modifiers::CTRL, PracticeAction::Measure(1)),
    (Key::ArrowLeft, Modifiers::NONE, PracticeAction::Beat(-1)),
    (Key::ArrowRight, Modifiers::NONE, PracticeAction::Beat(1)),
    (Key::L, Modifiers::NONE, PracticeAction::ToggleLoop),
    (Key::A, Modifiers::NONE, PracticeAction::SetA),
    (Key::B, Modifiers::NONE, PracticeAction::SetB),
    (Key::M, Modifiers::NONE, PracticeAction::Metronome),
    (Key::C, Modifiers::NONE, PracticeAction::CountIn),
];

impl FretForge {
    pub(in crate::ui) fn practice_shortcuts(&mut self, ctx: &egui::Context) {
        let modal = self.pending.is_some()
            || self.new_song.is_some()
            || self.pending_midi_export.is_some()
            || self.import_dialog.is_open()
            || self.catalog_search.is_open();
        let editing = ctx
            .memory(|memory| memory.focused())
            .is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some());
        if !shortcut_allowed(editing, modal) {
            return;
        }
        let consume = |key, mods| {
            ctx.input_mut(|input| {
                input
                    .events
                    .iter()
                    .position(|event| {
                        matches!(event,
                            egui::Event::Key { key: pressed, pressed: true, modifiers, .. }
                                if *pressed == key && modifiers.matches_exact(mods)
                        )
                    })
                    .map(|index| input.events.remove(index))
                    .is_some()
            })
        };
        if self.session.practice.guide {
            if consume(Key::Escape, Modifiers::NONE) {
                self.session.practice.guide = false;
            }
            return;
        }
        if self.session.practice.focus && consume(Key::Escape, Modifiers::NONE) {
            self.session.practice.focus = false;
        }
        if !self.show_transport() {
            return;
        }
        if self.session.source == crate::ui::PlaybackSource::YouTube {
            #[cfg(all(windows, feature = "webview2"))]
            if consume(Key::Space, Modifiers::NONE) {
                self.session.video.toggle_play();
            }
            if consume(Key::L, Modifiers::NONE) {
                self.session.video.practice.toggle();
            }
            if consume(Key::C, Modifiers::NONE) {
                let settings = &mut self.session.video.practice.settings;
                settings.count_in = if settings.count_in == 0 { 1 } else { 0 };
            }
            let set_a = consume(Key::A, Modifiers::NONE);
            let set_b = consume(Key::B, Modifiers::NONE);
            if (set_a || set_b) && !self.session.video.assisted.active() {
                let cue = self.recording_projection(Instant::now());
                if let (Some(position), Some(order)) =
                    (cue.position, self.session.playback.sync_order())
                {
                    self.session.video.practice.set_written_boundary(
                        order,
                        self.session.playback.timeline(),
                        position.tick.floor() as Tick,
                        cue.expanded.unwrap_or(0),
                        set_b,
                    );
                }
            }
            return;
        }
        let playback = &mut self.session.playback;
        let now = Instant::now();
        let viewport = &mut self.session.practice.viewport;
        for &(key, modifiers, action) in PRACTICE_SHORTCUTS {
            if !consume(key, modifiers) {
                continue;
            }
            match action {
                PracticeAction::PlayPause => {
                    play_pause(playback, now);
                    viewport.reveal = true;
                }
                PracticeAction::Beat(direction) => {
                    playback.beat_step(direction, now);
                    viewport.resume_on_navigation(self.preferences.tablature.auto_follow, true);
                }
                PracticeAction::Measure(direction) => {
                    playback.measure_step(direction, now);
                    viewport.resume_on_navigation(self.preferences.tablature.auto_follow, true);
                }
                PracticeAction::ToggleLoop => {
                    playback.toggle_loop(now);
                    viewport.suspended = false;
                    viewport.reveal = true;
                }
                PracticeAction::SetA | PracticeAction::SetB => {
                    let tick = Some(playback.occurrence(now).1.round() as Tick);
                    let bounds = if matches!(action, PracticeAction::SetA) {
                        (tick, playback.bounds.1)
                    } else {
                        (playback.bounds.0, tick)
                    };
                    playback.set_bounds(bounds, true, now);
                    viewport.suspended = false;
                    viewport.reveal = true;
                }
                PracticeAction::Metronome if playback.synthesized() => {
                    playback.options.metronome = !playback.options.metronome;
                    playback.apply_options();
                }
                PracticeAction::CountIn if playback.synthesized() => toggle_count(playback),
                PracticeAction::Metronome | PracticeAction::CountIn => {}
            }
        }
    }

    pub(in crate::ui) fn show_transport(&self) -> bool {
        use crate::ui::preferences::Workspace::*;
        self.session.document.is_some()
            && (self.session.source == crate::ui::PlaybackSource::YouTube
                || matches!(
                    self.preferences.workspace,
                    Practice | Arrange | Composer | Mixer | SyncEditor
                ))
    }

    pub(in crate::ui) fn capture_practice(&mut self) {
        if let Some(doc) = &self.session.document {
            let personal = &mut self.session.personal;
            personal.recording_practice = self.session.video.practice.settings;
            personal.capture(
                &mut self.session.playback,
                doc.project
                    .song
                    .tracks
                    .get(self.session.practice.track)
                    .map(|track| track.id),
                &self.preferences.tablature,
            );
            if let Some(path) = &doc.path {
                self.preferences
                    .file_personal
                    .insert(crate::ui::sessions::path_key(path), personal.clone());
            } else if !doc.dirty() {
                self.preferences
                    .personal
                    .insert(doc.project.id, personal.clone());
            }
        }
    }

    pub(in crate::ui) fn restore_practice(&mut self) {
        if let Some(doc) = &self.session.document {
            let personal = &self.session.personal;
            self.session.practice.track = doc
                .project
                .song
                .tracks
                .iter()
                .position(|track| Some(track.id) == personal.track)
                .unwrap_or(0);
            personal.restore(&mut self.session.playback, &mut self.preferences.tablature);
            self.session.video.practice.settings = personal.recording_practice;
            self.session.practice.viewport.reveal = true;
        }
    }
}

pub(super) fn loop_panel(
    ui: &mut Ui,
    playback: &mut Audition,
    song: &Song,
    cursor: Tick,
    selected: Option<Tick>,
    selecting: &mut bool,
    now: Instant,
) {
    ui.collapsing("A–B loop and training", |ui| {
        let end = playback.timeline().end();
        let selected = selected.unwrap_or(cursor);
        let mut bounds = playback.bounds;
        ui.horizontal_wrapped(|ui| {
            ui.toggle_value(selecting, "Select on tab").on_hover_text("Drag across the tab or click A, then B. Notes and beats snap to musical positions.");
            if ui.button("Set A").clicked() { bounds.0 = Some(selected); }
            if ui.button("Set B").clicked() { bounds.1 = Some(selected); }
            if ui.button("Loop measure").clicked()
                && let Some(p) = playback.timeline().position(selected as f64)
            {
                let starts = playback.timeline().starts();
                bounds = (Some(starts[p.measure]), Some(starts[p.measure + 1]));
                playback.set_bounds(bounds, true, now);
            }
            ui.menu_button("Loop section", |ui| {
                let starts = playback.timeline().starts();
                let mut sections = song.measures.iter().enumerate().filter_map(|(i, m)| Some((i, m.section.as_deref()?))).peekable();
                while let Some((i, name)) = sections.next() {
                    if ui.button(format!("{name} · M{}", i + 1)).clicked() {
                        bounds = (Some(starts[i]), Some(sections.peek().map_or(end, |(j, _)| starts[*j])));
                        ui.close();
                        break;
                    }
                }
            });
            if ui.button("Loop song").clicked() { playback.set_bounds((Some(0), Some(end)), true, now); bounds = playback.bounds; }
            if ui.button("Clear").clicked() { playback.set_bounds((None, None), false, now); bounds = playback.bounds; }
        });
        ui.horizontal_wrapped(|ui| {
            let mut a = bounds.0.unwrap_or(0);
            let mut b = bounds.1.unwrap_or(end);
            if ui.add(egui::DragValue::new(&mut a).range(0..=end.saturating_sub(1)).prefix("A tick ")).changed() {
                bounds.0 = Some(a);
            }
            if ui.add(egui::DragValue::new(&mut b).range(1..=end.max(1)).prefix("B tick ")).changed() {
                bounds.1 = Some(b);
            }
        });
        if bounds != playback.bounds { playback.set_bounds(bounds, true, now); }
        let boundary = |tick: Tick| {
            if tick == end { return "Song end".to_owned(); }
            playback.timeline().position(tick as f64).map_or_else(|| "Unavailable".to_owned(), |p| format!("M{} beat {} · tick {tick}", p.measure + 1, p.beat + 1))
        };
        ui.label(format!("A {}   B {} (exclusive)", playback.bounds.0.map_or_else(|| "unset".into(), boundary), playback.bounds.1.map_or_else(|| "unset".into(), boundary)));
        if let Some((a, b)) = playback.bounds.0.zip(playback.bounds.1) && !playback.loop_valid() {
            ui.label(if a >= b { "Set B after A." } else { "Select a loop at least 8 ms long within the score." });
        }
        if ui.add(egui::DragValue::new(&mut playback.options.rest_seconds).range(0.0..=30.0).speed(0.1).prefix("Loop rest ").suffix(" s")).changed() {
            playback.apply_options();
        }
        ui.add_enabled_ui(playback.synthesized(), |ui| {
            let setup = &mut playback.trainer;
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::DragValue::new(&mut setup.start_percent).range(25..=200).prefix("Start ").suffix("%"));
                ui.add(egui::DragValue::new(&mut setup.target_percent).range(setup.start_percent..=200).prefix("Target ").suffix("%"));
                ui.add(egui::DragValue::new(&mut setup.increment).range(1..=175).prefix("Step ").suffix("%"));
                ui.add(egui::DragValue::new(&mut setup.repetitions).range(1..=100).prefix("Reps per stage "));
                ui.checkbox(&mut setup.stop_at_target, "Stop at target");
            });
            if ui.add_enabled(playback.enabled, egui::Button::new(if playback.training { "Restart trainer" } else { "Start trainer" })).clicked() {
                playback.start_training(now);
            }
            if playback.training {
                let [stage, completed, remaining, percent] = playback.training_progress;
                ui.label(format!("Stage {stage} · {percent}% → {}% · {completed} completed, {remaining} left · {} total", playback.training_target, playback.training_total));
                if ui.button("Cancel trainer").clicked() { playback.cancel_training(); }
            }
        });
    });
}

pub(super) fn click_panel(ui: &mut Ui, playback: &mut Audition) {
    ui.collapsing("Metronome and count-in settings", |ui| {
        let previous = playback.options;
        ui.add(egui::Slider::new(&mut playback.options.click_volume, 0..=100).text("Click volume"));
        ui.checkbox(&mut playback.options.subdivisions, "Play subdivisions");
        ui.horizontal_wrapped(|ui| {
            ui.label("Count-in length");
            for (length, label) in [
                (0, "Off"),
                (1, "1 measure"),
                (2, "2 measures"),
                (4, "4 measures"),
            ] {
                if ui
                    .selectable_label(playback.options.count_length() == length, label)
                    .clicked()
                {
                    playback.options.set_count_length(length);
                }
            }
        });
        ui.checkbox(&mut playback.options.count_start, "Before starting");
        ui.checkbox(&mut playback.options.count_resume, "Before resuming");
        ui.checkbox(
            &mut playback.options.count_loop,
            "Before each loop repetition",
        );
        if previous != playback.options {
            playback.apply_options();
        }
        if !playback.synthesized() {
            ui.label("Clicks and count-in require synthesized playback.");
        }
    });
}

pub(super) enum NavigationPosition {
    Score(Option<(Tick, Option<Uuid>)>),
    Recording(Option<fretforge::transport::Position>),
}

pub(super) struct Navigation {
    pub tick: Tick,
    pub track: Option<Uuid>,
}

pub(super) fn navigation(
    ui: &mut Ui,
    personal: &mut Personal,
    song: &Song,
    track: usize,
    position: NavigationPosition,
    playback: &mut Audition,
    now: Instant,
) -> Option<Navigation> {
    let mut navigation = None;
    let recording = matches!(position, NavigationPosition::Recording(_));
    ui.collapsing("Sections and personal bookmarks", |ui| {
        egui::ScrollArea::vertical()
            .id_salt("practice_bookmarks")
            .max_height(195.0)
            .show(ui, |ui| {
                if recording {
                    ui.small("Choose a section or bookmark within the synchronized range to seek the recording. Bookmark speed and loop settings apply to local playback.");
                }
                ui.strong("Song sections");
                for (index, measure) in song.measures.iter().enumerate() {
                    if let Some(name) = &measure.section
                        && ui.button(format!("{name} · M{}", index + 1)).clicked()
                    {
                        let tick = playback.timeline().starts()[index];
                        if !recording {
                            playback.seek(tick, now);
                        }
                        navigation = Some(Navigation { tick, track: None });
                    }
                }
                ui.separator();
                ui.strong("Personal bookmarks");
                if ui.add_enabled(!matches!(position, NavigationPosition::Recording(None)),
                    egui::Button::new("Bookmark current position"))
                    .on_disabled_hover_text("Wait for a position within synchronization coverage.")
                    .clicked()
                {
                    let (_, tick) = playback.occurrence(now);
                    let range = (playback.enabled && !recording)
                        .then(|| playback.bounds.0.zip(playback.bounds.1))
                        .flatten();
                    let (tick, note) = match position {
                        NavigationPosition::Recording(Some(position)) => (position.tick.round() as Tick, None),
                        NavigationPosition::Recording(None) => return,
                        NavigationPosition::Score(selected) if range.is_none() && playback.state() != State::Playing => selected.unwrap_or((tick.round() as Tick, None)),
                        NavigationPosition::Score(_) => (tick.round() as Tick, None),
                    };
                    personal.bookmarks.push(Bookmark {
                        name: format!("Bookmark {}", personal.bookmarks.len() + 1),
                        notes: String::new(),
                        tick: tick.min(playback.timeline().end().saturating_sub(1)),
                        range,
                        speed: playback.speed(),
                        track: song.tracks.get(track).map(|t| t.id),
                        note,
                    });
                }
                let mut remove = None;
                for (index, bookmark) in personal.bookmarks.iter_mut().enumerate() {
                    ui.push_id(index, |ui| {
                        let heading = if bookmark.name.trim().is_empty() {
                            "Untitled bookmark".to_owned()
                        } else {
                            bookmark.name.clone()
                        };
                        ui.collapsing(heading, |ui| {
                            let destination = bookmark.destination(song, playback.timeline());
                            if let Some(tick) = destination
                                && let Some(p) = playback.timeline().position(tick as f64)
                            {
                                ui.label(format!(
                                    "Measure {} · beat {}",
                                    p.measure + 1,
                                    p.beat + 1
                                ));
                            }
                            ui.add(
                                egui::TextEdit::singleline(&mut bookmark.name)
                                    .hint_text("Bookmark name"),
                            );
                            ui.add(
                                egui::TextEdit::multiline(&mut bookmark.notes)
                                    .hint_text("Practice notes"),
                            );
                            ui.horizontal_wrapped(|ui| {
                                egui::ComboBox::from_id_salt("bookmark_track")
                                    .selected_text(
                                        song.tracks
                                            .iter()
                                            .find(|t| Some(t.id) == bookmark.track)
                                            .map_or("Current track", |t| &t.name),
                                    )
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut bookmark.track,
                                            None,
                                            "Current track",
                                        );
                                        for track in &song.tracks {
                                            ui.selectable_value(
                                                &mut bookmark.track,
                                                Some(track.id),
                                                &track.name,
                                            );
                                        }
                                    });
                                let mut speed = bookmark.speed * 100.0;
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut speed)
                                            .range(25.0..=200.0)
                                            .prefix("Speed ")
                                            .suffix("%"),
                                    )
                                    .changed()
                                {
                                    bookmark.speed = speed / 100.0;
                                }
                            });
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .add_enabled(
                                        destination.is_some(),
                                        egui::Button::new("Go to bookmark"),
                                    )
                                    .clicked()
                                    && let Some(tick) = destination
                                {
                                    if !recording {
                                        playback.seek(tick, now);
                                        playback.set_speed(bookmark.speed, now);
                                        playback.set_bounds(
                                            bookmark.range.map_or((None, None), |(a, b)| (Some(a), Some(b))),
                                            bookmark.range.is_some(), now,
                                        );
                                    }
                                    let track = bookmark.track.filter(|id| {
                                        song.tracks.iter().any(|track| track.id == *id)
                                    });
                                    navigation = Some(Navigation { tick, track });
                                }
                                if ui.button("Delete bookmark").clicked() {
                                    remove = Some(index);
                                }
                                if destination.is_none() {
                                    ui.label("The saved position is unavailable in this score.");
                                }
                            });
                        });
                    });
                }
                if let Some(index) = remove {
                    personal.bookmarks.remove(index);
                }
            });
    });
    navigation
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct MemoryStorage(std::collections::HashMap<String, String>);

    impl eframe::Storage for MemoryStorage {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.into(), value);
        }
        fn flush(&mut self) {}
    }

    #[test]
    fn local_preferences_restore_position_layout_speed_and_loop_without_playing()
    -> Result<(), String> {
        let project = fretforge::project::Project::from_bytes(include_bytes!(
            "../../../assets/copper-switchyard.ffsong"
        ))
        .map_err(|e| e.to_string())?;
        let mut app = FretForge::default();
        app.session
            .playback
            .set_song(Some(&project.song), app.preferences.audio.clone());
        let now = Instant::now();
        let playback = &mut app.session.playback;
        playback.seek(480, now);
        playback.set_speed(0.75, now);
        playback.set_bounds((Some(480), Some(960)), true, now);
        playback.options.metronome = true;
        playback.options.count_measures = 4;
        let mut personal = Personal::default();
        let track = Some(project.song.tracks[1].id);
        let display = Display {
            zoom: 1.45,
            mode: Mode::Horizontal,
            ..Display::default()
        };
        personal.capture(playback, track, &display);
        app.preferences.personal.insert(project.id, personal);
        let mut storage = MemoryStorage::default();
        eframe::set_value(&mut storage, "test", &app.preferences);
        let restored: crate::ui::Preferences =
            eframe::get_value(&storage, "test").ok_or("missing preferences")?;
        let restored = restored
            .personal
            .get(&project.id)
            .ok_or("missing practice entry")?;
        playback.stop();
        let mut display = Display::default();
        restored.restore(playback, &mut display);
        assert_eq!(restored.track, track);
        assert_eq!(playback.occurrence(now).1.round() as Tick, 480);
        assert_eq!(playback.speed(), 0.75);
        assert_eq!(playback.bounds, (Some(480), Some(960)));
        assert!(playback.enabled && playback.options.metronome);
        assert_eq!(playback.options.count_length(), 4);
        assert_eq!(display.zoom, 1.45);
        assert!(display.mode == Mode::Horizontal && playback.state() != State::Playing);
        Ok(())
    }

    #[test]
    fn moved_note_bookmark_resolves_and_deleted_or_invalid_destinations_are_disabled()
    -> Result<(), String> {
        let mut project = fretforge::project::Project::from_bytes(include_bytes!(
            "../../../assets/copper-switchyard.ffsong"
        ))
        .map_err(|e| e.to_string())?;
        let track = &mut project.song.tracks[0];
        let event = track
            .events
            .iter_mut()
            .find(|e| matches!(e.kind, EventKind::Chord(_)))
            .ok_or("missing chord")?;
        let EventKind::Chord(notes) = &event.kind else {
            return Err("missing notes".into());
        };
        let mut bookmark = Bookmark {
            name: "Phrase".into(),
            notes: String::new(),
            tick: 0,
            range: None,
            speed: 0.75,
            track: None,
            note: Some(notes[0].id),
        };
        event.offset_ticks = 147;
        let timeline = Timeline::new(&project.song);
        assert_eq!(bookmark.destination(&project.song, &timeline), Some(147));
        project.song.tracks.clear();
        assert_eq!(bookmark.destination(&project.song, &timeline), None);
        bookmark.range = Some((480, timeline.end() + 1));
        assert_eq!(bookmark.destination(&project.song, &timeline), None);
        Ok(())
    }

    #[test]
    fn focused_editors_and_modals_gate_playback_shortcuts() {
        assert!(shortcut_allowed(false, false));
        assert!(!shortcut_allowed(true, false));
        assert!(!shortcut_allowed(false, true));
    }

    #[test]
    fn shortcut_respects_text_focus_and_transport_survives_workspace_changes() {
        use crate::ui::preferences::Workspace;
        let song = Song::blank();
        let mut app = FretForge::default();
        app.session.document = Some(crate::ui::projects::Document {
            project: fretforge::project::Project::new(song.clone()),
            path: None,
            import_source: None,
            changes: Default::default(),
            revision: 0,
        });
        app.session
            .playback
            .set_song(Some(&song), app.preferences.audio.clone());
        app.session.playback.use_silent(true, Instant::now());
        app.preferences.workspace = Workspace::Practice;
        let ctx = egui::Context::default();
        let space = || egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::Space,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..egui::RawInput::default()
        };
        let id = egui::Id::new("bookmark-edit");
        let mut text = String::new();
        let _ = ctx.run(space(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.add(egui::TextEdit::singleline(&mut text).id(id))
                    .request_focus();
            });
            app.practice_shortcuts(ctx);
        });
        assert_ne!(app.session.playback.state(), State::Playing);
        ctx.memory_mut(|memory| memory.surrender_focus(id));
        let _ = ctx.run(space(), |ctx| app.practice_shortcuts(ctx));
        assert_eq!(app.session.playback.state(), State::Playing);
        let mut last = 0.0;
        for (index, workspace) in [
            Workspace::Mixer,
            Workspace::Arrange,
            Workspace::Composer,
            Workspace::Practice,
        ]
        .into_iter()
        .enumerate()
        {
            app.preferences.workspace = workspace;
            assert!(app.show_transport());
            let now = Instant::now() + std::time::Duration::from_millis((index + 1) as u64 * 50);
            let seconds = app.session.playback.progress(now).0;
            assert!(seconds > last);
            last = seconds;
        }
    }
}
