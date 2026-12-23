//! Practice workspace and the native tablature viewer.
mod fretboard;
mod layout;
mod paint;
pub(super) mod practice_controls;
mod score;
mod symbols;
mod sync_preview;
pub(super) mod tuning;
mod viewport;

#[cfg(test)]
#[path = "../../../tests/fixtures/midi_study.rs"]
mod midi_study;

use std::time::Instant;

use eframe::egui::{self, Color32, FontId, Rect, Sense, Ui, vec2};
use fretforge::transport::State;
use serde::{Deserialize, Serialize};

use self::{
    layout::{Mode, Techniques, zoom},
    symbols::{Mark, Symbol, paint_mark},
    viewport::Viewport,
};
use super::{FretForge, audio_ui::mix_buttons, preferences::Workspace, projects::Transition};
pub(super) use sync_preview::{PreviewAction, SyncPreview};
#[cfg(any(test, all(windows, feature = "webview2")))]
pub(super) use viewport::ScrubPhase;

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Display {
    mode: Mode,
    zoom: f32,
    techniques: Techniques,
    source_effects: bool,
    rhythm: bool,
    readable_midi: bool,
    changes_only: bool,
    cursor: [u8; 3],
    thickness: f32,
    highlight_measure: bool,
    auto_follow: bool,
    follow_region: f32,
    smooth_horizontal_follow: bool,
    horizontal_anchor: f32,
    high_contrast: bool,
}

impl Display {
    const THEME_CURSOR: [u8; 3] = [56, 184, 113];
    const SYNC_CURSOR: [u8; 3] = [75, 141, 209];

    fn cursor_color(&self, ui: &Ui) -> Color32 {
        let palette = super::design::Palette::of(ui);
        match self.cursor {
            Self::THEME_CURSOR => palette.playback,
            [r, g, b] => Color32::from_rgb(r, g, b),
        }
    }
}

impl Default for Display {
    fn default() -> Self {
        Self {
            mode: Mode::Wrapped,
            zoom: 1.0,
            techniques: Techniques::Full,
            source_effects: true,
            rhythm: true,
            readable_midi: true,
            changes_only: false,
            cursor: Self::THEME_CURSOR,
            thickness: 2.4,
            highlight_measure: true,
            auto_follow: true,
            follow_region: 0.42,
            smooth_horizontal_follow: true,
            horizontal_anchor: 0.25,
            high_contrast: false,
        }
    }
}

#[derive(Default)]
pub(super) struct Practice {
    track: usize,
    viewport: Viewport,
    guide: bool,
    query: String,
    focus: bool,
    selecting_loop: bool,
    fretboard: fretboard::Fretboard,
    tuning: tuning::Panel,
}

impl FretForge {
    pub(super) fn practice(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(8.0, 7.0);
        ui.spacing_mut().slider_width = 70.0;
        let now = Instant::now();
        if !self.session.practice.focus && self.session.document.is_some() {
            self.tempo_editor(ui);
            self.reference_controls(ui);
        }
        let recording_active = self.session.source == super::PlaybackSource::YouTube;
        if recording_active && !self.session.practice.focus() {
            if !self.session.video.assisted.active() {
                self.quick_practice_controls(ui, now);
            }
            self.assisted_practice_controls(ui, now);
        }
        let recording = recording_active.then(|| self.recording_projection(now));
        let Some(document) = &mut self.session.document else {
            ui.heading("Practice");
            ui.label("Open a song to view its tablature and try silent playback.");
            if ui.button("Open Original Demo").clicked() {
                self.open_demo = true;
            }
            return;
        };
        let song = &mut document.project.song;
        let playback = &mut self.session.playback;
        let viewer = &mut self.session.practice;
        let display = &mut self.preferences.tablature;
        let personal = &mut self.session.personal;
        let old_revision = viewer.tuning.revision;
        let mut derived = None;
        if let Some(scale) = viewer.viewport.wheel_zoom(ui) {
            display.zoom = zoom(display.zoom * scale);
        }
        display.zoom = zoom(display.zoom);
        display.thickness = finite_range(display.thickness, 2.4, 1.0, 6.0);
        display.follow_region = finite_range(display.follow_region, 0.42, 0.25, 0.65);
        display.horizontal_anchor = finite_range(display.horizontal_anchor, 0.25, 0.10, 0.50);

        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(&song.title).size(26.0).strong());
            if !song.artist.is_empty() {
                ui.label(&song.artist);
            }
            if ui
                .button(if viewer.focus {
                    "Exit focus view"
                } else {
                    "Focus view"
                })
                .on_hover_text("Hide or restore navigation and practice panels (Escape)")
                .clicked()
            {
                viewer.focus = !viewer.focus;
                viewer.selecting_loop = false;
            }
        });
        if !viewer.focus {
            let old_track = viewer.track;
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_label("Track")
                    .selected_text(
                        song.tracks
                            .get(viewer.track)
                            .map_or("No tracks", |track| &track.name),
                    )
                    .show_ui(ui, |ui| {
                        for (index, track) in song.tracks.iter().enumerate() {
                            if ui
                                .selectable_value(&mut viewer.track, index, &track.name)
                                .clicked()
                            {
                                ui.close();
                            }
                        }
                    })
                    .response
                    .on_hover_text("Select the track shown in tablature.");
                if let Some(track) = song.tracks.get(viewer.track) {
                    viewer.tuning.toolbar(
                        ui,
                        track,
                        &document.project.arrangements,
                        &mut personal.arrangements,
                        self.preferences.practice_instrument.as_ref(),
                    );
                }
                if let Some(track) = song.tracks.get_mut(viewer.track) {
                    let before = super::projects::TrackSettings::read(track);
                    mix_buttons(ui, track);
                    if document
                        .changes
                        .record_track(&mut document.revision, track, before)
                    {
                        playback.mix_track(viewer.track, track);
                    }
                }
                display_menu(
                    ui,
                    display,
                    &mut viewer.viewport,
                    song.tracks
                        .get(viewer.track)
                        .is_some_and(|track| track.performance.is_some()),
                );
            });
            if old_track != viewer.track {
                viewer.viewport.selected = viewer.viewport.selected.map(|(tick, _)| (tick, None));
                viewer
                    .viewport
                    .resume_on_navigation(display.auto_follow, true);
            }
            if let Some(track) = song.tracks.get(viewer.track) {
                let active = tuning::selected(
                    &document.project.arrangements,
                    &personal.arrangements,
                    track.id,
                );
                if let Some(action) = viewer.tuning.show(ui, song, track, active) {
                    let track_id = track.id;
                    self.preferences.practice_instrument = Some(action.settings);
                    if action.result.is_pitch_preserving() {
                        let id = action.result.arrangement.id;
                        document
                            .project
                            .arrangements
                            .push(action.result.arrangement);
                        personal.arrangements.insert(track_id, id);
                        super::projects::Document::record_edit(
                            &mut document.changes,
                            &mut document.revision,
                        );
                        if action.clean_guitar_sound {
                            let track = &mut song.tracks[viewer.track];
                            track.instrument.preset = Some("gm:0:27".into());
                            playback.mix_track(viewer.track, track);
                        }
                        self.notice = "Arrangement applied.".into();
                    } else {
                        derived = Some((action.result, track_id, action.clean_guitar_sound));
                    }
                }
            }
        }
        ui.separator();

        if let Some(recording) = &recording {
            recording.show(ui);
        }
        if playback.pending_setup() {
            ui.label("Preparing synthesized playback…");
        }
        if !playback.status().is_empty() {
            ui.label(playback.status());
        }
        if let Some(error) = playback.repeat_error() {
            ui.label(error);
        }
        let pos = (!recording_active)
            .then(|| playback.position(now))
            .flatten();
        if !viewer.focus {
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_label("Layout")
                    .selected_text(if display.mode == Mode::Wrapped {
                        "Multiline"
                    } else {
                        "Horizontal"
                    })
                    .show_ui(ui, |ui| {
                        for (mode, label) in [
                            (Mode::Wrapped, "Multiline"),
                            (Mode::Horizontal, "Horizontal"),
                        ] {
                            if ui
                                .selectable_value(&mut display.mode, mode, label)
                                .clicked()
                            {
                                ui.close();
                            }
                        }
                    })
                    .response
                    .on_hover_text("Wrap measures to fit or show them in a single scrolling row.");
                ui.add(
                    egui::Slider::new(&mut display.zoom, 0.60..=2.0)
                        .text("Zoom")
                        .custom_formatter(|value, _| format!("{:.0}%", value * 100.0)),
                )
                .on_hover_text("Change notation size. Ctrl+wheel also zooms over the score.");
                if ui.button("Reset Zoom").clicked() {
                    display.zoom = 1.0;
                }
                if ui.button("Notation Guide").clicked() {
                    viewer.guide = true;
                }
                if display.auto_follow
                    && viewer.viewport.suspended
                    && ui.button("Resume Following").clicked()
                {
                    viewer.viewport.suspended = false;
                    viewer.viewport.reveal = true;
                }
            });
        }
        let mut recording_seek = None;
        if !viewer.focus {
            let controls_height = (ui.available_height() * 0.48).clamp(85.0, 300.0);
            egui::ScrollArea::vertical()
                .id_salt("practice_settings")
                .max_height(controls_height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if recording_active {
                        if let Some(order) = playback.sync_order() {
                            let selecting = &mut viewer.selecting_loop;
                            ui.add_enabled_ui(!self.session.video.assisted.active(), |ui| {
                                self.session.video.practice.show(
                                    ui,
                                    &fretforge::recording::sync::SyncScore::new(song, order),
                                    playback.timeline(),
                                    recording.as_ref().and_then(|cue| cue.expanded),
                                    viewer.viewport.selected.map(|(tick, _)| tick),
                                    selecting,
                                );
                            });
                        }
                        ui.collapsing("Metronome and count-in settings", |ui| {
                            ui.label("Audible clicks are available in Synthesized playback.");
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Visual count-in before Play from A or Start trainer");
                                let count = &mut self.session.video.practice.settings.count_in;
                                for (value, label) in [
                                    (0, "Off"),
                                    (1, "1 measure"),
                                    (2, "2 measures"),
                                    (4, "4 measures"),
                                ] {
                                    ui.selectable_value(count, value, label);
                                }
                            });
                        });
                    } else {
                        let (_, tick) = playback.occurrence(now);
                        let previous_loop = (playback.bounds, playback.enabled);
                        practice_controls::loop_panel(
                            ui,
                            playback,
                            song,
                            tick.round() as _,
                            viewer.viewport.selected.map(|s| s.0),
                            &mut viewer.selecting_loop,
                            now,
                        );
                        if previous_loop != (playback.bounds, playback.enabled) {
                            viewer.viewport.suspended = false;
                            viewer.viewport.reveal = true;
                        }
                        practice_controls::click_panel(ui, playback);
                    }
                    let position = recording.as_ref().map_or(
                        practice_controls::NavigationPosition::Score(viewer.viewport.selected),
                        |video| practice_controls::NavigationPosition::Recording(video.position),
                    );
                    if let Some(navigation) = practice_controls::navigation(
                        ui,
                        personal,
                        song,
                        viewer.track,
                        position,
                        playback,
                        now,
                    ) {
                        let target_track = song
                            .tracks
                            .iter()
                            .position(|candidate| Some(candidate.id) == navigation.track);
                        if recording_active {
                            recording_seek = Some((navigation.tick, target_track, true));
                        } else {
                            if let Some(index) = target_track {
                                viewer.track = index;
                            }
                            viewer.viewport.suspended = false;
                            viewer.viewport.reveal = true;
                            viewer.viewport.selected = None;
                        }
                    }
                    if let (Some(track), Some(pos)) = (song.tracks.get(viewer.track), pos) {
                        let active = tuning::selected(
                            &document.project.arrangements,
                            &personal.arrangements,
                            track.id,
                        );
                        let (track, revision) = viewer.tuning.displayed(track, active);
                        viewer.fretboard.show(
                            ui,
                            self.session.generation.wrapping_add(revision),
                            track,
                            playback.timeline(),
                            pos,
                            playback.next_written_measure(now),
                        );
                    }
                });
        }

        let (cursor, playing, discontinuity) = recording.as_ref().map_or_else(
            || {
                (
                    playback.position(now),
                    playback.state() == State::Playing,
                    false,
                )
            },
            |video| (video.position, video.playing, video.jump),
        );
        #[cfg(all(windows, feature = "webview2"))]
        let mut render_trace = None;
        if let Some(track) = song.tracks.get(viewer.track) {
            let active = tuning::selected(
                &document.project.arrangements,
                &personal.arrangements,
                track.id,
            );
            let (track, revision) = viewer.tuning.displayed(track, active);
            if revision != old_revision && display.auto_follow {
                viewer.viewport.reveal = true;
            }
            if viewer.viewport.cache.interpret(
                self.session.generation.wrapping_add(revision),
                song,
                track,
                playback.timeline(),
                display.readable_midi,
            ) {
                if let Some(score) = viewer.viewport.cache.score() {
                    if score.note_count == 0 {
                        ui.label(
                            "This track has no notes. Its measure grid is available for practice.",
                        );
                    }
                    if score.unresolved > 0 {
                        ui.label(format!("{} notes have unresolved fingerings. Look for pitch labels below the strings.", score.unresolved));
                    } else if score.strings.is_empty() {
                        ui.label("Pitch and rhythm");
                    }
                }
                let range = (playback.enabled && !recording_active)
                    .then(|| playback.bounds.0.zip(playback.bounds.1))
                    .flatten();
                viewer.viewport.select_sync =
                    recording_active && self.session.video.assisted.active();
                viewer.viewport.loop_range = if recording_active {
                    playback.sync_order().and_then(|order| {
                        self.session
                            .video
                            .practice
                            .painted_range(order, recording.as_ref().and_then(|cue| cue.expanded))
                    })
                } else {
                    range
                };
                viewer.viewport.select_loop = viewer.selecting_loop && !viewer.viewport.select_sync;
                viewer.viewport.sync_selection = viewer
                    .viewport
                    .select_sync
                    .then(|| self.session.video.assisted.selection())
                    .flatten();
                if let Some(action) =
                    viewer
                        .viewport
                        .show(ui, display, cursor, playing, discontinuity)
                {
                    match action {
                        viewport::Interaction::SelectSync(tick) => {
                            self.session.video.assisted.pick(tick)
                        }
                        viewport::Interaction::Seek { sounding, .. } => {
                            viewer.viewport.selected = Some(sounding);
                            if recording_active {
                                recording_seek = Some((sounding.0, None, false));
                            } else if playback.sync_order().is_some_and(|order| {
                                playback
                                    .timeline()
                                    .position(sounding.0 as f64)
                                    .is_some_and(|pos| {
                                        order.occurrences_for_measure(pos.measure).is_empty()
                                    })
                            }) {
                                self.notice =
                                    "This measure is skipped in the expanded playback order."
                                        .into();
                            } else {
                                playback.seek(sounding.0, now);
                                viewer
                                    .viewport
                                    .resume_on_navigation(display.auto_follow, true);
                            }
                        }
                        viewport::Interaction::Boundary(tick) => {
                            if recording_active {
                                if let Some(order) = playback.sync_order() {
                                    let near = recording
                                        .as_ref()
                                        .and_then(|cue| cue.expanded)
                                        .unwrap_or(0);
                                    let practice = &mut self.session.video.practice;
                                    let (a, b) = practice.checked_bounds(order);
                                    let is_b = a.is_some() && b.is_none();
                                    if !is_b {
                                        practice.set_bounds(order, (None, None));
                                    }
                                    practice.set_written_boundary(
                                        order,
                                        playback.timeline(),
                                        tick,
                                        near,
                                        is_b,
                                    );
                                    viewer.selecting_loop =
                                        practice.checked_bounds(order).1.is_none();
                                }
                            } else {
                                let bounds = match playback.bounds {
                                    (Some(a), None) if a != tick => {
                                        (Some(a.min(tick)), Some(a.max(tick)))
                                    }
                                    _ => (Some(tick), None),
                                };
                                playback.set_bounds(bounds, true, now);
                                if bounds.1.is_some() {
                                    viewer.selecting_loop = false;
                                }
                                viewer.viewport.suspended = false;
                            }
                        }
                        viewport::Interaction::Range(a, b) => {
                            if recording_active {
                                if let Some(order) = playback.sync_order() {
                                    let near = recording
                                        .as_ref()
                                        .and_then(|cue| cue.expanded)
                                        .unwrap_or(0);
                                    self.session.video.practice.pick_range(
                                        order,
                                        playback.timeline(),
                                        a,
                                        b,
                                        near,
                                    );
                                }
                            } else {
                                playback.set_bounds((Some(a), Some(b)), true, now);
                                viewer.viewport.suspended = false;
                            }
                            viewer.selecting_loop = false;
                        }
                        viewport::Interaction::Anchor { .. }
                        | viewport::Interaction::PreviewSeek { .. }
                        | viewport::Interaction::PreviewScrub { .. } => {}
                    }
                    ui.ctx().request_repaint();
                }
                #[cfg(all(windows, feature = "webview2"))]
                {
                    render_trace = Some(viewer.viewport.traced_cursor());
                }
            } else {
                ui.label("This instrument has no fretted tuning. Select a fretted track to view tablature.");
            }
        } else {
            ui.label("This project has no instrument tracks.");
        }
        #[cfg(all(windows, feature = "webview2"))]
        if let Some(projection) = &recording {
            let (rendered, scroll) = render_trace.unwrap_or_default();
            self.session.video.trace_frame(projection, rendered, scroll);
        }
        if playing {
            ui.ctx().request_repaint();
        }
        if let Some((conversion, track_id, guitar_sound)) = derived {
            match conversion.derive(&document.project) {
                Ok(mut project) => {
                    if guitar_sound
                        && let Some(track) = project
                            .song
                            .tracks
                            .iter_mut()
                            .find(|track| track.id == track_id)
                    {
                        track.instrument.preset = Some("gm:0:27".into());
                    }
                    self.request_transition(
                        Transition::Derived(Box::new(project), Some(track_id)),
                        ui.ctx(),
                    );
                }
                Err(error) => self.notice = error.to_string(),
            }
        }
        if let Some((tick, track, from_navigation)) = recording_seek
            && self.seek_recording_from_score(tick, now)
        {
            if let Some(track) = track {
                self.session.practice.track = track;
            }
            if from_navigation {
                self.session.practice.viewport.selected = None;
            }
            if self.preferences.tablature.auto_follow {
                self.session.practice.viewport.suspended = false;
            }
        }
    }
}

fn display_menu(ui: &mut Ui, display: &mut Display, viewport: &mut Viewport, midi: bool) {
    ui.menu_button("Display", |ui| {
        ui.label("Technique markings");
        ui.selectable_value(&mut display.techniques, Techniques::Full, "Full");
        ui.selectable_value(
            &mut display.techniques,
            Techniques::Simplified,
            "Simplified",
        );
        ui.selectable_value(&mut display.techniques, Techniques::Hidden, "Hidden");
        ui.separator();
        ui.checkbox(&mut display.rhythm, "Rhythm notation");
        if midi {
            ui.checkbox(&mut display.readable_midi, "Readable MIDI rhythm")
                .on_hover_text("Group close MIDI attacks visually and mark estimated durations with ≈. Turn off for exact tick labels. Playback timing stays unchanged.");
        }
        ui.checkbox(&mut display.changes_only, "Tempo and meter at changes")
            .on_hover_text("Hide repeated tempo and meter labels. Wrapped systems retain their starting context.");
        ui.checkbox(&mut display.source_effects, "Unmapped source effects")
            .on_hover_text("Show FX indicators for source effects retained in the score.");
        ui.checkbox(&mut display.high_contrast, "High-contrast notation");
        ui.checkbox(&mut display.highlight_measure, "Highlight current measure");
        if ui
            .checkbox(&mut display.auto_follow, "Automatic scrolling")
            .changed()
        {
            viewport.suspended = false;
            viewport.reveal = display.auto_follow;
        }
        ui.checkbox(
            &mut display.smooth_horizontal_follow,
            "Continuous horizontal follow",
        )
        .on_hover_text(
            "Keep the playhead at its anchor. Turn off to scroll after it leaves a visible region.",
        );
        ui.add(
            egui::Slider::new(&mut display.horizontal_anchor, 0.10..=0.50)
                .text("Horizontal playhead anchor")
                .custom_formatter(|value, _| format!("{:.0}%", value * 100.0)),
        )
        .on_hover_text(
            "Position measured across the score area, starting after the fixed string labels.",
        );
        if ui.button("Reset horizontal following").clicked() {
            display.smooth_horizontal_follow = true;
            display.horizontal_anchor = 0.25;
        }
        ui.horizontal(|ui| {
            ui.label("Cursor color");
            let color = display.cursor_color(ui);
            let mut rgb = [color.r(), color.g(), color.b()];
            if ui.color_edit_button_srgb(&mut rgb).changed() {
                display.cursor = rgb;
            }
            if ui.button("Use theme color").clicked() {
                display.cursor = Display::THEME_CURSOR;
            }
        });
        ui.add(egui::Slider::new(&mut display.thickness, 1.0..=6.0).text("Cursor thickness"));
    });
}

fn finite_range(value: f32, fallback: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

impl FretForge {
    pub(super) fn reveal_transport_seek(&mut self) {
        self.session
            .practice
            .viewport
            .resume_on_navigation(self.preferences.tablature.auto_follow, true);
        self.session.practice.viewport.selected = None;
    }
}

impl Practice {
    pub(super) fn selected_track(&self) -> usize {
        self.track
    }

    pub(super) fn focus(&self) -> bool {
        self.focus
    }
    pub(super) fn workspace_changed(
        &mut self,
        previous: Option<Workspace>,
        current: Workspace,
        following: bool,
        display: &Display,
    ) {
        if current == Workspace::Practice
            && previous.is_some_and(|from| from != Workspace::Practice)
        {
            self.viewport
                .resume_on_navigation(display.auto_follow, following);
        }
    }
    pub(super) fn open_guide(&mut self) {
        self.guide = true;
    }
    pub(super) fn guide_window(&mut self, ctx: &egui::Context, session: Option<super::SessionId>) {
        if !self.guide {
            return;
        }
        let mut open = true;
        egui::Window::new("Tablature Notation Guide").id(egui::Id::new(("notation_guide", session))).open(&mut open)
            .default_width(500.0).default_height(460.0).show(ctx, |ui| {
                let label = ui.label("Find a technique");
                ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("e.g. bend or palm mute")).labelled_by(label.id);
                ui.label("Numbers show frets. 0 is an open string. A ? with a pitch means no usable fingering. Arrows at a system edge continue a marking.");
                let query = self.query.trim().to_lowercase();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let mut found = false;
                    for &symbol in Symbol::ALL {
                        let (glyph, name, help) = symbol.info();
                        if !name.to_lowercase().contains(&query) && !help.to_lowercase().contains(&query)
                            && !glyph.to_lowercase().contains(&query) { continue; }
                        found = true;
                        ui.separator();
                        ui.horizontal_top(|ui| {
                            let (rect, response) = ui.allocate_exact_size(vec2(58.0, 26.0), Sense::hover());
                            let mark = Mark::new(symbol);
                            let ink: Color32 = ui.visuals().text_color();
                            paint_mark(ui.painter(), &mark, Rect::from_center_size(rect.center(), rect.size()),
                                &FontId::proportional(14.0), ink);
                            response.on_hover_text(mark.tooltip());
                            ui.vertical(|ui| { ui.strong(name); ui.label(help); });
                        });
                    }
                    if !found { ui.label("No techniques match the search."); }
                });
            });
        self.guide = open;
    }
}

#[cfg(test)]
mod session_tests {
    use super::*;
    use crate::ui::{PlaybackSource, projects::Document};
    use fretforge::{project::Project, recording::Recording};

    #[test]
    fn alternating_sessions_retain_independent_score_and_view_state() {
        let demo = Project::from_bytes(include_bytes!("../../../assets/copper-switchyard.ffsong"))
            .unwrap();
        let mut app = FretForge::default();
        let a = app.insert_session(Document::new(demo.clone()));
        let b = app.insert_session(Document::new(demo));
        assert_ne!(a, b);
        assert!(app.project().is_none());

        app.activate_session(a);
        app.preferences.workspace = Workspace::Practice;
        app.session.practice.track = 0;
        app.session.practice.viewport.suspended = true;
        app.session.practice.focus = true;
        app.preferences.tablature.mode = Mode::Horizontal;
        app.preferences.tablature.zoom = 1.25;
        let now = Instant::now();
        app.session.playback.seek(1920, now);
        app.session
            .playback
            .set_bounds((Some(960), Some(2880)), true, now);
        app.session.playback.set_speed(0.75, now);
        app.session.playback.options.count_measures = 4;
        let ga = app.session.document.as_mut().unwrap();
        ga.project.song.tracks[0].mixer.volume = 40;
        let mut recording = Recording::youtube("Reference A".into(), "M7lc1UVf-VE").unwrap();
        let mut sync = recording.sync_settings();
        sync.quick.offset_ms = -500;
        recording.synchronization = Some(sync);
        ga.project.recordings.push(recording);
        ga.revision = 3;
        app.session.last_import_report = Some("Report A".into());

        app.activate_session(b);
        app.preferences.workspace = Workspace::Mixer;
        app.session.practice.track = 1;
        app.preferences.tablature.mode = Mode::Wrapped;
        app.preferences.tablature.zoom = 0.9;
        app.session.source = PlaybackSource::Silent;
        app.session.playback.seek(480, now);
        let gb = app.session.document.as_mut().unwrap();
        gb.changes = Default::default();
        gb.project.song.tracks[0].mixer.volume = 90;
        let tracks = &gb.project.song.tracks;
        assert_ne!(tracks[0].instrument.tuning, tracks[1].instrument.tuning);

        let started = Instant::now();
        for step in 0..200 {
            let (target, tick, track, level, scale, layout, workspace) = if step % 2 == 0 {
                (
                    a,
                    1920.0,
                    0,
                    40,
                    1.25,
                    Mode::Horizontal,
                    Workspace::Practice,
                )
            } else {
                (b, 480.0, 1, 90, 0.9, Mode::Wrapped, Workspace::Mixer)
            };
            assert!(app.activate_session(target));
            assert_eq!(app.session.playback.state(), State::Paused);
            assert!((app.session.playback.occurrence(Instant::now()).1 - tick).abs() < 1e-6);
            assert_eq!(app.session.practice.track, track);
            assert_eq!(app.preferences.tablature.zoom, scale);
            assert!(app.preferences.tablature.mode == layout);
            assert!(app.preferences.workspace == workspace);
            assert_eq!(app.session.practice.viewport.suspended, target == a);
            assert_eq!(app.session.practice.focus, target == a);
            assert_eq!(
                app.session.playback.options.count_measures == 4,
                target == a
            );
            assert_eq!(
                app.session.playback.bounds,
                if target == a {
                    (Some(960), Some(2880))
                } else {
                    (None, None)
                }
            );
            assert_eq!(
                app.session.playback.speed(),
                if target == a { 0.75 } else { 1.0 }
            );
            assert_eq!(app.project().unwrap().song.tracks[0].mixer.volume, level);
            assert_eq!(
                app.project().unwrap().recordings.len(),
                usize::from(target == a)
            );
            if target == a {
                assert_eq!(
                    app.project().unwrap().recordings[0]
                        .sync_settings()
                        .quick
                        .offset_ms,
                    -500
                );
            }
            assert_eq!(
                app.session.last_import_report.as_deref(),
                (target == a).then_some("Report A")
            );
            assert_eq!(
                app.session.document.as_ref().unwrap().revision,
                if target == a { 3 } else { 0 }
            );
            assert_eq!(app.dirty_sessions().collect::<Vec<_>>(), [a]);
        }
        println!("200 paused session activations in {:?}", started.elapsed());
    }
}

#[cfg(test)]
mod tests;

impl Practice {
    pub(super) fn park(&mut self) {
        self.selecting_loop = false;
        self.viewport.park();
    }
}
