//! Practice workspace and the native tablature viewer.
mod composer;
mod follow;
mod fretboard;
mod glow;
mod layout;
pub(super) mod loop_view;
mod neck;
mod paint;
pub(super) mod practice_controls;
pub(super) mod practice_ui;
mod score;
mod staff;
mod symbols;
mod toolbar;
pub(super) mod tuning;
mod viewport;

#[cfg(test)]
#[path = "../../../tests/fixtures/midi_study.rs"]
mod midi_study;

use std::time::Instant;

use eframe::egui::{self, Color32, FontId, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use fretforge::transport::State;
use serde::{Deserialize, Serialize};

use self::{
    layout::{Mode, Shows, Techniques, zoom},
    symbols::{Mark, Symbol, paint_mark},
    viewport::Viewport,
};
use super::{
    FretForge,
    preferences::Workspace,
    projects::Transition,
    video::{PreviewAction, sync::Projection},
};
pub(super) use composer::{Composer, ComposerTools};
pub(super) use viewport::ScrubPhase;

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Display {
    mode: Mode,
    shows: Shows,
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
    auto_resume: bool,
    resume_delay: f32,
    wrapped_top: bool,
    smooth_scroll: bool,
    follow_region: f32,
    smooth_horizontal_follow: bool,
    horizontal_anchor: f32,
    high_contrast: bool,
    /// New notes on the piano roll are as long as the last one that was resized.
    keep_length: bool,
    /// The piano roll shows the notes of other parts behind its own.
    ghosts: bool,
}

impl Display {
    const THEME_CURSOR: [u8; 3] = [56, 184, 113];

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
            shows: Shows::default(),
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
            auto_resume: true,
            resume_delay: 3.0,
            wrapped_top: true,
            smooth_scroll: true,
            follow_region: 0.42,
            smooth_horizontal_follow: true,
            horizontal_anchor: 0.25,
            high_contrast: false,
            keep_length: true,
            ghosts: false,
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

pub(super) use fretboard::Options as FretboardOptions;
pub(super) use neck::Turn;

impl FretForge {
    pub(super) fn practice(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(8.0, 7.0);
        ui.spacing_mut().slider_width = 70.0;
        let now = Instant::now();
        let recording_active = self.session.source == super::PlaybackSource::YouTube;
        let recording = recording_active.then(|| self.recording_projection(now));
        if self.session.document.is_none() {
            ui.heading("Practice");
            ui.label("Open a song to view its tablature and try silent playback.");
            if ui.button("Open Original Demo").clicked() {
                self.open_demo = true;
            }
            return;
        }
        if let Some(scale) = self.session.practice.viewport.wheel_zoom(ui) {
            let display = &mut self.preferences.tablature;
            display.zoom = zoom(display.zoom * scale);
        }
        let show_dock =
            recording_active && self.session.video.wants_video() && !self.session.video.is_hidden();
        let show_toolbar =
            !show_dock || !self.session.video.recording_focused() || self.session.practice.focus;
        let workspace = ui.available_rect_before_wrap();
        let mut body = workspace;
        if show_toolbar {
            body.min.y += toolbar::height(ui.ctx()) + ui.spacing().item_spacing.y;
        }
        let mut dock = show_dock
            .then(|| {
                self.session.video.practice_placement(
                    ui,
                    body,
                    &mut self.preferences.video_dock,
                    true,
                )
            })
            .flatten();
        let tools = (dock.is_none() && self.session.video.practice_tools_visible()).then(|| {
            let width = (body.width() * 0.38).clamp(250.0, 420.0);
            if body.width() >= width + 400.0 {
                Rect::from_min_max(pos2(body.right() - width, body.top()), body.max)
            } else {
                Rect::from_min_max(pos2(body.left(), body.center().y), body.max)
            }
        });
        let tools_score = tools.map(|tools| {
            if tools.top() == body.top() {
                Rect::from_min_max(body.min, tools.left_bottom() - vec2(8.0, 0.0))
            } else {
                Rect::from_min_max(body.min, tools.right_top() - vec2(0.0, 8.0))
            }
        });
        let bounds = dock
            .filter(|dock| dock.score.is_positive())
            .map(|dock| dock.score)
            .map_or(workspace, |score| {
                Rect::from_min_max(pos2(score.left(), workspace.top()), score.max)
            });
        let wide = show_toolbar && !self.session.practice.focus;
        let raised = dock.is_some_and(|dock| dock.beside(toolbar::FULL)) && wide;
        if raised && let Some(dock) = &mut dock {
            dock.raise(workspace.top());
        }
        let navigation = show_toolbar
            .then(|| {
                // The video covers every menu that opens over it, so the toolbar ends beside it.
                let mut place = workspace.with_max_y(body.top());
                if raised {
                    place.max.x = bounds.right();
                }
                let place = UiBuilder::new().max_rect(place);
                ui.scope_builder(place, |ui| {
                    self.practice_toolbar(ui, recording.as_ref(), now, bounds, dock.is_some())
                })
                .inner
            })
            .flatten();
        if show_dock {
            self.video_dock(ui, dock);
        }
        if let Some(controls) = dock.and_then(|dock| dock.sync_controls).or(tools) {
            self.practice_dock_sync(ui, controls, now, recording.as_ref());
        } else {
            self.session.video.assisted.cancel();
            self.session.video.leave_automatic();
            self.session.video.stop_marker_editing();
        }
        let mut score_rect = dock
            .map(|dock| dock.score)
            .or(tools_score)
            .unwrap_or_else(|| ui.available_rect_before_wrap());
        if score_rect.is_positive() && !self.session.practice.focus {
            let cue = recording.as_ref().map(|cue| fretboard::Cue {
                position: cue.position,
                expanded: cue.expanded,
                playing: cue.playing,
                jump: cue.jump,
            });
            let full = self.fretboard_place(ui, workspace, body, score_rect, dock.is_some());
            score_rect.max.y = self.practice_fretboard(ui, full, cue, now);
        }
        if score_rect.is_positive() {
            let mut score = ui.new_child(
                UiBuilder::new()
                    .id_salt("practice_score")
                    .max_rect(score_rect),
            );
            score.set_clip_rect(score_rect.intersect(ui.clip_rect()));
            let practice = &mut self.session.practice;
            practice.viewport.foot = if practice.focus { 0.0 } else { neck::RISE };
            self.practice_score(&mut score, recording, navigation, now);
            if !self.session.practice.focus {
                self.tuning_window(&score, score_rect.min);
            }
            self.show_tempo_editor(&score);
        }
        ui.advance_cursor_after_rect(workspace);
    }

    /// The part of the page that the fretboard may use. It belongs to the tablature, so a recording
    /// or the sync tools keep their own area beside or below it.
    fn fretboard_place(
        &self,
        ui: &Ui,
        workspace: Rect,
        body: Rect,
        score: Rect,
        video: bool,
    ) -> Rect {
        // The divider sits on the edge of the player bar, below the page margin.
        let page = ui.clip_rect();
        let mut full = Rect::from_x_y_ranges(page.x_range(), workspace.top()..=page.bottom());
        if score.bottom() < body.bottom() - 1.0 {
            full.min.y = score.top();
            full.max.y = score.bottom() - neck::NOTCH;
        } else if score.right() < body.right() - 1.0 {
            full.max.x = score.right() + 4.0;
            // The recording draws the upper part itself, because it can be resized there.
            let top = if video { body.bottom() } else { body.top() };
            let ink = super::design::Palette::of(ui).divider;
            ui.painter()
                .vline(full.right(), top..=page.bottom(), (1.0, ink));
        }
        full
    }

    /// The window for the instrument and tuning of the shown track, in Practice and Composer.
    fn tuning_window(&mut self, ui: &Ui, corner: egui::Pos2) {
        let Some(document) = &mut self.session.document else {
            return;
        };
        let viewer = &mut self.session.practice;
        let personal = &mut self.session.personal;
        let song = &mut document.project.song;
        let Some(track) = song.tracks.get(viewer.track) else {
            return;
        };
        let track_id = track.id;
        let arrangements = &mut document.project.arrangements;
        let active = tuning::selected(arrangements, &personal.arrangements, track_id);
        let change = viewer.tuning.show(
            ui,
            corner,
            (song, arrangements, document.revision),
            track,
            active,
            self.preferences.practice_instrument.as_ref(),
        );
        let action = match change {
            None => return,
            Some(tuning::Change::Select(Some(id))) => {
                personal.arrangements.insert(track_id, id);
                return;
            }
            Some(tuning::Change::Select(None)) => {
                personal.arrangements.remove(&track_id);
                return;
            }
            Some(tuning::Change::Apply(action)) => action,
        };
        ui.ctx().request_repaint();
        self.preferences.practice_instrument = Some(action.settings);
        if action.result.is_pitch_preserving() {
            personal
                .arrangements
                .insert(track_id, action.result.arrangement.id);
            arrangements.push(action.result.arrangement);
            super::projects::Document::record_edit(&mut document.changes, &mut document.revision);
            if action.clean_guitar_sound {
                let track = &mut song.tracks[viewer.track];
                track.instrument.preset = Some("gm:0:27".into());
                self.session.playback.mix_track(viewer.track, track);
            }
            self.notice = "Arrangement applied.".into();
            return;
        }
        match action.result.derive(&document.project) {
            Ok(mut project) => {
                if action.clean_guitar_sound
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

    fn practice_score(
        &mut self,
        ui: &mut Ui,
        recording: Option<Projection>,
        navigation: Option<practice_controls::Navigation>,
        now: Instant,
    ) {
        let recording_active = recording.is_some();
        let Some(document) = &mut self.session.document else {
            return;
        };
        let song = &mut document.project.song;
        let playback = &mut self.session.playback;
        let viewer = &mut self.session.practice;
        let display = &mut self.preferences.tablature;
        let personal = &mut self.session.personal;
        let old_revision = viewer.tuning.revision;
        display.zoom = zoom(display.zoom);
        display.thickness = finite_range(display.thickness, 2.4, 1.0, 6.0);
        display.follow_region = finite_range(display.follow_region, 0.42, 0.25, 0.65);
        display.horizontal_anchor = finite_range(display.horizontal_anchor, 0.25, 0.10, 0.50);

        let mut recording_seek = None;
        let mut advanced_action = None;
        if let Some(navigation) = navigation {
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
                        ui.label(format!(
                            "{} {} unresolved fingerings.{}",
                            crate::ui::design::count(score.unresolved, "note"),
                            if score.unresolved == 1 { "has" } else { "have" },
                            if display.shows == Shows::Notation && score.clef.is_some() {
                                ""
                            } else {
                                " Look for pitch labels below the strings."
                            }
                        ));
                    } else if score.strings.is_empty() {
                        ui.label("Pitch and rhythm");
                    }
                }
                let advanced = playback.sync_order().and_then(|order| {
                    self.session.video.score_markers(
                        &document.project.recordings,
                        &fretforge::recording::sync::SyncScore::new(song, order),
                        playback.timeline(),
                        &mut viewer.viewport.anchors,
                    )
                });
                if advanced.is_none() {
                    viewer.viewport.anchors.clear();
                }
                viewer.viewport.unsure.clear();
                viewer
                    .viewport
                    .unsure
                    .extend_from_slice(self.session.video.unsure_measures());
                viewer.viewport.select_sync =
                    advanced.is_some() || recording_active && self.session.video.assisted.active();
                viewer.viewport.preview_playback =
                    advanced.map(|(_, _, map_active)| viewport::PreviewPlayback {
                        position: map_active
                            .then(|| recording.as_ref().and_then(|cue| cue.position))
                            .flatten(),
                        playing,
                        jump: discontinuity,
                    });
                viewer.viewport.loop_view = if recording_active {
                    playback.sync_order().and_then(|order| {
                        self.session
                            .video
                            .practice
                            .loop_view(order, recording.as_ref().and_then(|cue| cue.expanded))
                    })
                } else if playback.bounds != (None, None) {
                    let appearance = if playback.enabled && playback.countdown == Some(0) {
                        loop_view::Appearance::Suspended
                    } else if playback.enabled {
                        loop_view::Appearance::Enabled
                    } else {
                        loop_view::Appearance::Selected
                    };
                    Some(loop_view::LoopView::written(playback.bounds, appearance))
                } else {
                    None
                };
                viewer.viewport.waiting = !recording_active && playback.countdown.is_some();
                viewer.viewport.select_loop = viewer.selecting_loop && !viewer.viewport.select_sync;
                viewer.viewport.sync_selection = if let Some((tick, _, _)) = advanced {
                    tick
                } else if viewer.viewport.select_sync {
                    self.session.video.assisted.selection()
                } else {
                    None
                };
                let cursor = if let Some((tick, reveal, _)) = advanced {
                    if reveal {
                        viewer.viewport.resume_on_navigation(true, true);
                        tick.and_then(|tick| {
                            playback.timeline().position(
                                (tick as f64).min((playback.timeline().end() as f64).next_down()),
                            )
                        })
                    } else {
                        None
                    }
                } else {
                    cursor
                };
                if let Some(action) =
                    viewer
                        .viewport
                        .show(ui, display, cursor, playing, discontinuity)
                {
                    match action {
                        viewport::Interaction::SelectSync(tick) => {
                            if advanced.is_some() {
                                if let Some(pos) = playback.timeline().position(tick as f64) {
                                    advanced_action = Some(PreviewAction::Select {
                                        measure: pos.measure,
                                        tick,
                                    });
                                }
                            } else {
                                self.session.video.assisted.pick(tick);
                            }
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
                                playback.practice_seek(sounding.0, now);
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
                        viewport::Interaction::MoveBoundary(edge, tick) => {
                            if recording_active {
                                if let Some(order) = playback.sync_order() {
                                    self.session.video.practice.move_boundary(
                                        order,
                                        playback.timeline(),
                                        edge,
                                        tick,
                                    );
                                }
                            } else if let Some(bounds) = loop_view::move_boundary(
                                playback.bounds,
                                edge,
                                tick,
                                playback.timeline().end(),
                            ) && bounds != playback.bounds
                            {
                                playback.move_loop_boundary(bounds, now);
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
                        // Only Composer turns editing on.
                        viewport::Interaction::Edit(_)
                        | viewport::Interaction::Mark(..)
                        | viewport::Interaction::Measure(..) => {}
                        viewport::Interaction::Anchor { measure, tick } => {
                            advanced_action = Some(PreviewAction::Select { measure, tick });
                        }
                        viewport::Interaction::PreviewSeek { measure, tick } => {
                            advanced_action = Some(PreviewAction::Seek { measure, tick });
                        }
                        viewport::Interaction::PreviewScrub { tick, phase } => {
                            advanced_action = Some(PreviewAction::Scrub { tick, phase });
                        }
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
        if let Some((tick, track, from_navigation)) = recording_seek
            && self.seek_recording_from_score(tick, !from_navigation, now)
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
        if let Some(action) = advanced_action {
            self.handle_advanced_score(action, now);
        }
    }
}

/// One page of Practice display settings.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum DisplayTab {
    #[default]
    Notation,
    Following,
    Cursor,
}

impl DisplayTab {
    const ALL: [(Self, &'static str); 3] = [
        (Self::Notation, "Notation"),
        (Self::Following, "Following"),
        (Self::Cursor, "Cursor"),
    ];
}

fn display_settings(
    ui: &mut Ui,
    tab: DisplayTab,
    display: &mut Display,
    viewport: &mut Viewport,
    midi: bool,
) {
    match tab {
        DisplayTab::Notation => notation_settings(ui, display, midi),
        DisplayTab::Following => following_settings(ui, display, viewport),
        DisplayTab::Cursor => cursor_settings(ui, display),
    }
}

fn notation_settings(ui: &mut Ui, display: &mut Display, midi: bool) {
    use crate::ui::design::{choices, switch_row};
    ui.label("Technique markings");
    choices(
        ui,
        &mut display.techniques,
        &[
            (Techniques::Full, "Full"),
            (Techniques::Simplified, "Simplified"),
            (Techniques::Hidden, "Hidden"),
        ],
    );
    switch_row(
        ui,
        &mut display.rhythm,
        "Rhythm notation",
        "Show stems, beams and rests below the tablature.",
    );
    if midi {
        switch_row(
            ui,
            &mut display.readable_midi,
            "Readable MIDI rhythm",
            "Write recorded MIDI in ordinary note lengths. Turn off to see the exact timing. Playback stays as recorded either way.",
        );
    }
    switch_row(
        ui,
        &mut display.changes_only,
        "Tempo and meter at changes",
        "Hide repeated tempo and meter labels. Wrapped systems retain their starting context.",
    );
    switch_row(
        ui,
        &mut display.source_effects,
        "Unmapped source effects",
        "Show FX indicators for source effects retained in the score.",
    );
    switch_row(
        ui,
        &mut display.high_contrast,
        "High-contrast notation",
        "Draw the score with stronger contrast.",
    );
    switch_row(
        ui,
        &mut display.highlight_measure,
        "Highlight current measure",
        "Tint the measure at the playhead.",
    );
}

fn following_settings(ui: &mut Ui, display: &mut Display, viewport: &mut Viewport) {
    use crate::ui::design::{Unit, choices, slider, switch_row, wide_button};
    if switch_row(
        ui,
        &mut display.auto_follow,
        "Automatically follow playhead",
        "Scroll the score with playback.",
    )
    .changed()
    {
        viewport.suspended = false;
        viewport.reveal = display.auto_follow;
    }
    ui.add_enabled_ui(display.auto_follow, |ui| {
        switch_row(
            ui,
            &mut display.auto_resume,
            "Resume after manual scrolling",
            "Return to the playhead once you stop scrolling.",
        );
        ui.add_enabled_ui(display.auto_resume, |ui| {
            slider(
                ui,
                "Resume delay",
                &mut display.resume_delay,
                0.5..=15.0,
                Unit::Seconds,
            );
        });
        ui.label("Wrapped follow position");
        choices(
            ui,
            &mut display.wrapped_top,
            &[(true, "Top row"), (false, "Keep in view")],
        );
        switch_row(
            ui,
            &mut display.smooth_scroll,
            "Smooth scrolling",
            "Move between rows smoothly.",
        );
    });
    switch_row(
        ui,
        &mut display.smooth_horizontal_follow,
        "Continuous horizontal follow",
        "Keep the playhead at its anchor. Turn off to scroll after it leaves a visible region.",
    );
    slider(
        ui,
        "Horizontal playhead anchor",
        &mut display.horizontal_anchor,
        0.10..=0.50,
        Unit::Fraction,
    )
    .on_hover_text(
        "Position measured across the score area, starting after the fixed string labels.",
    );
    let width = ui.available_width();
    if wide_button(ui, "Reset horizontal following", width).clicked() {
        display.smooth_horizontal_follow = true;
        display.horizontal_anchor = 0.25;
    }
}

fn cursor_settings(ui: &mut Ui, display: &mut Display) {
    use crate::ui::design::{Unit, field_row, slider, wide_button};
    let color = display.cursor_color(ui);
    let mut rgb = [color.r(), color.g(), color.b()];
    let mut changed = false;
    field_row(ui, "Color", |ui| {
        for (component, (prefix, name)) in rgb
            .iter_mut()
            .zip([("R ", "Red"), ("G ", "Green"), ("B ", "Blue")])
            .rev()
        {
            changed |= ui
                .add(
                    egui::DragValue::new(component)
                        .range(0..=255)
                        .prefix(prefix),
                )
                .on_hover_text(name)
                .changed();
        }
        let (sample, response) = ui.allocate_exact_size(vec2(24.0, 16.0), Sense::hover());
        ui.painter().rect_filled(sample, 4, color);
        response
    });
    if changed {
        display.cursor = rgb;
    }
    let width = ui.available_width();
    if wide_button(ui, "Use theme color", width).clicked() {
        display.cursor = Display::THEME_CURSOR;
    }
    slider(
        ui,
        "Cursor thickness",
        &mut display.thickness,
        1.0..=6.0,
        Unit::None,
    );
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
    pub(super) fn guide_window(
        &mut self,
        ctx: &egui::Context,
        session: Option<super::SessionId>,
        overlay: Option<Rect>,
    ) {
        if !self.guide {
            return;
        }
        let mut open = true;
        egui::Window::new("Tablature Notation Guide").id(egui::Id::new(("notation_guide", session))).open(&mut open)
            .default_width(500.0).default_height(460.0)
            .constrain_to(overlay.unwrap_or_else(|| ctx.content_rect()))
            .show(ctx, |ui| {
                let label = ui.label("Find a technique");
                ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("e.g. bend or palm mute")).labelled_by(label.id);
                ui.label("Numbers show frets. 0 is an open string. A ? with a pitch means no usable fingering. A marking goes on in the next line when its dashes have no closing bar or end in an arrow.");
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

    /// Draws one mixer and returns every track volume slider it shows, in order.
    fn volumes(
        app: &mut FretForge,
        ctx: &egui::Context,
        quick: bool,
        events: Vec<egui::Event>,
    ) -> Vec<(egui::accesskit::NodeId, f64)> {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900.0, 1600.0),
            )),
            events,
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                if quick {
                    app.quick_mixer(ui);
                } else {
                    app.mix_workspace(ui);
                }
            });
        });
        let mut nodes = output.platform_output.accesskit_update.unwrap().nodes;
        nodes.retain(|(_, node)| {
            node.role() == egui::accesskit::Role::Slider
                && node
                    .label()
                    .is_some_and(|label| label.starts_with("Volume"))
        });
        let top = |node: &egui::accesskit::Node| node.bounds().map_or(0.0, |rect| rect.y0);
        nodes.sort_by(|(_, a), (_, b)| top(a).total_cmp(&top(b)));
        nodes
            .iter()
            .map(|(id, node)| (*id, node.numeric_value().unwrap()))
            .collect()
    }

    #[test]
    fn both_mixers_always_show_and_play_the_same_volume() {
        use egui::accesskit::{Action, ActionData, ActionRequest};
        let demo = Project::from_bytes(include_bytes!(
            "../../../tests/fixtures/switchyard-study.ffsong"
        ))
        .unwrap();
        let mut app = FretForge::default();
        let song = app.insert_session(Document::new(demo));
        assert!(app.activate_session(song));
        app.prepare_active_audio();
        app.session.document.as_mut().unwrap().changes = Default::default();
        let ctx = egui::Context::default();
        crate::ui::design::initialize(&ctx, crate::ui::preferences::Theme::Dark, true);
        ctx.enable_accesskit();
        let original = app.project().unwrap().song.tracks[1].mixer.volume;

        for (quick, volume) in [(true, 30), (false, 71), (true, 0), (false, 88)] {
            let sliders = volumes(&mut app, &ctx, quick, vec![]);
            assert_eq!(sliders.len(), app.project().unwrap().song.tracks.len());
            let others = [sliders[0].1, sliders[2].1];
            let change = egui::Event::AccessKitActionRequest(ActionRequest {
                action: Action::SetValue,
                target: sliders[1].0,
                data: Some(ActionData::NumericValue(f64::from(volume))),
            });
            volumes(&mut app, &ctx, quick, vec![change]);
            for view in [quick, !quick] {
                let shown = volumes(&mut app, &ctx, view, vec![]);
                assert_eq!(shown[1].1, f64::from(volume));
                assert_eq!([shown[0].1, shown[2].1], others);
            }
            let track = &app.project().unwrap().song.tracks[1];
            assert_eq!(track.mixer.volume, volume);
            let mix = crate::ui::audition::track_mix(track, &app.preferences.audio);
            assert_eq!(app.session.playback.gain(1), mix.mixer.gain);
            assert!(app.session.document.as_ref().unwrap().dirty());
        }

        // Returning to the saved level leaves nothing to save, whichever mixer did it.
        let target = volumes(&mut app, &ctx, true, vec![])[1].0;
        let restore = egui::Event::AccessKitActionRequest(ActionRequest {
            action: Action::SetValue,
            target,
            data: Some(ActionData::NumericValue(f64::from(original))),
        });
        volumes(&mut app, &ctx, true, vec![restore]);
        assert!(!app.session.document.as_ref().unwrap().dirty());
    }

    #[test]
    fn alternating_sessions_retain_independent_score_and_view_state() {
        let demo = Project::from_bytes(include_bytes!(
            "../../../tests/fixtures/switchyard-study.ffsong"
        ))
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
        app.session.playback.options.count_seek = false;
        app.session.video.practice.settings.count_seek = false;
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
            assert_eq!(app.session.playback.options.count_seek, target == b);
            assert_eq!(app.session.video.practice.settings.count_seek, target == b);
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
