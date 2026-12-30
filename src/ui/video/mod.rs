//! Practice recording association controls and one explicitly requested embedded player.
mod assisted;
#[cfg(all(windows, feature = "webview2"))]
mod automatic;
#[cfg(all(windows, feature = "webview2"))]
mod bridge;
#[cfg(all(windows, feature = "webview2"))]
mod capture;
#[cfg(all(windows, feature = "webview2"))]
mod controls;
mod dock;
mod editor;
mod practice;
mod practice_sync;
mod quick;
pub(super) mod sync;
#[cfg(all(windows, feature = "webview2"))]
mod trace;
#[cfg(all(windows, feature = "webview2"))]
mod windows;

pub(super) use dock::Placement;
pub(super) use dock::Preferences as DockPreferences;
pub(super) use dock::width_changing as dock_width_changing;
pub(super) use editor::PreviewAction;

use std::collections::HashMap;
#[cfg(all(windows, feature = "webview2"))]
use std::time::Instant;

use eframe::egui::{self, Context, Rect, Ui};
use fretforge::recording::{Recording, RecordingSource, normalize_youtube_id};
use uuid::Uuid;

use super::FretForge;
#[cfg(all(windows, feature = "webview2"))]
use bridge::Status;
#[cfg(all(windows, feature = "webview2"))]
use fretforge::recording::clock::PlaybackState;

#[cfg(all(windows, feature = "webview2"))]
const START_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
#[cfg(all(windows, feature = "webview2"))]
const HIDE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const RUNTIME_HELP: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";

#[cfg(all(windows, feature = "webview2"))]
pub(crate) use windows::identify_process;
#[cfg(not(all(windows, feature = "webview2")))]
pub(crate) fn identify_process() {}

#[cfg(all(windows, feature = "webview2"))]
use windows::{Host, Runtime};

#[cfg(not(all(windows, feature = "webview2")))]
mod offline {
    use super::*;

    #[derive(Default)]
    pub(super) struct Runtime;

    pub(super) enum Host {}

    impl Runtime {
        pub(super) fn open(
            &mut self,
            _: &eframe::Frame,
            _: &Context,
            _: Bounds,
            _: &str,
            _: u64,
        ) -> Result<Host, StartError> {
            Err(StartError::Disabled)
        }
    }

    impl Host {
        pub(super) fn release_focus(&self) {
            match *self {}
        }

        pub(super) fn focus(&self) {
            match *self {}
        }
        pub(super) fn set_visible(&self, _: bool) {
            match *self {}
        }
        pub(super) fn set_bounds(&self, _: Bounds) {
            match *self {}
        }
    }
}
#[cfg(not(all(windows, feature = "webview2")))]
use offline::{Host, Runtime};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bounds {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Bounds {
    fn from_points(rect: Rect, pixels_per_point: f32) -> Self {
        Self {
            left: (rect.left() * pixels_per_point).ceil() as i32,
            top: (rect.top() * pixels_per_point).ceil() as i32,
            right: (rect.right() * pixels_per_point).floor() as i32,
            bottom: (rect.bottom() * pixels_per_point).floor() as i32,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StartError {
    #[cfg(not(all(windows, feature = "webview2")))]
    Disabled,
    #[cfg(any(all(windows, feature = "webview2"), test))]
    RuntimeMissing,
    #[cfg(all(windows, feature = "webview2"))]
    Busy,
    #[cfg(all(windows, feature = "webview2"))]
    Identity,
    #[cfg(all(windows, feature = "webview2"))]
    Host,
}

impl StartError {
    fn message(self) -> &'static str {
        match self {
            #[cfg(not(all(windows, feature = "webview2")))]
            Self::Disabled => {
                "Embedded YouTube playback is unavailable in this build. You can open the video in your browser."
            }
            #[cfg(any(all(windows, feature = "webview2"), test))]
            Self::RuntimeMissing => {
                "Install the Microsoft Edge WebView2 Evergreen Runtime to play videos inside FretForge."
            }
            #[cfg(all(windows, feature = "webview2"))]
            Self::Busy => "The previous WebView2 request is still finishing. Try again shortly.",
            #[cfg(all(windows, feature = "webview2"))]
            Self::Identity => "Could not register the FretForge embedding identity.",
            #[cfg(all(windows, feature = "webview2"))]
            Self::Host => "Could not start WebView2. Check the runtime and try again.",
        }
    }
}

struct Player {
    host: Host,
    #[cfg(all(windows, feature = "webview2"))]
    id: String,
    #[cfg(all(windows, feature = "webview2"))]
    opened: Instant,
}

#[derive(Default)]
enum Presentation {
    #[default]
    Visible,
    #[cfg(all(windows, feature = "webview2"))]
    Pausing {
        since: Instant,
        forced: bool,
    },
    Hidden,
}

#[derive(Default)]
pub(super) struct Panel {
    presentation: Presentation,
    player: Option<Player>,
    runtime: Runtime,
    selected: Option<Uuid>,
    editor: editor::Editor,
    pub(super) assisted: assisted::Panel,
    #[cfg(all(windows, feature = "webview2"))]
    automatic: automatic::Panel,
    /// Where a preview starts once the player accepts it, and when it was asked for.
    #[cfg(all(windows, feature = "webview2"))]
    play_from: Option<(u64, Instant)>,
    pub(in crate::ui) practice: practice::Panel,
    synchronization: sync::DisplayMap,
    input: String,
    /// The link typed to change the video.
    link: String,
    /// The video was changed in the dock, and the project does not know yet.
    changed: bool,
    pending_replacement: Option<(Uuid, String)>,
    requested: Option<String>,
    #[cfg(all(windows, feature = "webview2"))]
    restore_position: Option<(u64, u16)>,
    #[cfg(all(windows, feature = "webview2"))]
    restore_rate: Option<u16>,
    #[cfg(all(windows, feature = "webview2"))]
    restore_levels: Option<(Option<u8>, bool)>,
    #[cfg(all(windows, feature = "webview2"))]
    restart_wait: Option<Instant>,
    bounds: Option<Bounds>,
    previous_bounds: Option<Bounds>,
    dock_drawn: bool,
    dock_focus: bool,
    dock_drag_start: Option<(f32, f32)>,
    practice_sync_tab: Option<practice_sync::Tab>,
    practice_tools: bool,
    marker_editing: bool,
    practice_overlay: Option<Rect>,
    positions: HashMap<String, (u64, u16)>,
    parked_recording: Option<Uuid>,
    #[cfg(all(windows, feature = "webview2"))]
    levels: HashMap<String, (u8, bool)>,
    pub(super) volume_edit: Option<u8>,
    error: Option<&'static str>,
    missing_runtime: bool,
}

impl Panel {
    #[cfg(all(windows, feature = "webview2"))]
    pub(super) fn diagnostic_settings(&mut self, ui: &mut Ui) {
        let mut enabled = self.runtime.trace_path().is_some();
        if crate::ui::design::switch_row(
            ui,
            &mut enabled,
            "Record local sync trace",
            "Save player timing to a file on this computer.",
        )
        .changed()
        {
            self.runtime
                .toggle_trace(enabled, self.player.as_ref().map(|player| &player.host));
        }
        ui.small("In Practice Sync, open Recording and diagnostics, then Trace a matched beat. Tracing ends when FretForge closes.");
        if let Some(path) = self.runtime.trace_path() {
            let path = path.display().to_string();
            let width = ui.available_width();
            if crate::ui::design::wide_button(ui, "Copy trace file path", width).clicked() {
                ui.ctx().copy_text(path.clone());
            }
            ui.small(path);
        }
        if let Some(error) = &self.runtime.trace_error {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Could not start trace. {error}"),
            );
        }
    }

    pub(super) fn transfer_runtime(&mut self, previous: &mut Self) {
        self.runtime = std::mem::take(&mut previous.runtime);
    }

    pub(super) fn park(&mut self) {
        let mut assisted = std::mem::take(&mut self.assisted);
        #[cfg(all(windows, feature = "webview2"))]
        let parked = self.player.as_ref().and_then(|player| {
            player
                .host
                .view(Instant::now())
                .observation
                .and(self.selected)
        });
        self.close();
        #[cfg(all(windows, feature = "webview2"))]
        if parked.is_some() {
            self.parked_recording = parked;
        }
        assisted.park();
        self.assisted = assisted;
        self.editor.park();
        self.bounds = None;
        self.dock_drawn = false;
    }

    /// The recording with automatic sync points that are only being previewed.
    fn trial(&self) -> Option<std::sync::Arc<Recording>> {
        #[cfg(all(windows, feature = "webview2"))]
        {
            self.automatic.trial()
        }
        #[cfg(not(all(windows, feature = "webview2")))]
        {
            None
        }
    }

    /// Written measures whose automatic sync points need checking.
    pub(super) fn unsure_measures(&self) -> &[usize] {
        #[cfg(all(windows, feature = "webview2"))]
        {
            self.automatic.unsure()
        }
        #[cfg(not(all(windows, feature = "webview2")))]
        {
            &[]
        }
    }

    pub(super) fn leave_automatic(&mut self) {
        #[cfg(all(windows, feature = "webview2"))]
        self.hide_automatic();
    }

    pub(super) fn has_parked_recording(&self) -> bool {
        self.parked_recording.is_some() && self.parked_recording == self.selected
    }

    pub(super) fn unload(&mut self) {
        self.close();
        self.parked_recording = None;
    }

    pub(super) fn close(&mut self) {
        self.practice.interrupt();
        self.assisted.cancel();
        #[cfg(all(windows, feature = "webview2"))]
        self.automatic.interrupt();
        self.synchronization.clear_cursor();
        self.presentation = Presentation::Visible;
        self.dock_focus = false;
        self.dock_drag_start = None;
        // Idle frames in Synth and Silent still run WebView cleanup.
        // Their offline marker editor keeps its confirmation until the user decides.
        if self.wants_video() {
            self.editor.park();
        }
        #[cfg(all(windows, feature = "webview2"))]
        if let Some(player) = &self.player {
            let view = player.host.view(Instant::now());
            if let Some(observation) = view.observation {
                self.positions.insert(
                    player.id.clone(),
                    (observation.position.0, observation.rate_milli),
                );
                self.levels
                    .insert(player.id.clone(), (view.volume, view.muted));
            }
        }
        self.player = None;
        self.requested = None;
        #[cfg(all(windows, feature = "webview2"))]
        {
            self.volume_edit = None;
            self.restart_wait = None;
            self.restore_position = None;
            self.restore_rate = None;
            self.restore_levels = None;
        }
    }

    pub(super) fn is_hidden(&self) -> bool {
        matches!(self.presentation, Presentation::Hidden)
    }

    fn is_pausing(&self) -> bool {
        #[cfg(all(windows, feature = "webview2"))]
        {
            matches!(self.presentation, Presentation::Pausing { .. })
        }
        #[cfg(not(all(windows, feature = "webview2")))]
        {
            false
        }
    }

    pub(super) fn show_player(&mut self) {
        self.presentation = Presentation::Visible;
        self.error = None;
    }

    fn pause_and_hide(&mut self, forced: bool) {
        self.practice.interrupt();
        self.dock_focus = false;
        if forced {
            self.error = Some("Enlarge the window before showing the YouTube player.");
        }
        #[cfg(all(windows, feature = "webview2"))]
        {
            if let Presentation::Pausing { forced: hidden, .. } = &mut self.presentation {
                *hidden |= forced;
                return;
            }
            if let Some(player) = &self.player {
                let now = Instant::now();
                let view = player.host.view(now);
                if view.pending || is_playing(view.status) {
                    player.host.pause_for_hide(now);
                    self.presentation = Presentation::Pausing { since: now, forced };
                    return;
                }
            }
        }
        self.presentation = Presentation::Hidden;
    }

    pub(super) fn begin_frame(&mut self) {
        self.previous_bounds = self.bounds.take();
        self.dock_drawn = false;
        self.practice_overlay = None;
        #[cfg(all(windows, feature = "webview2"))]
        if let Some(player) = &self.player {
            let now = Instant::now();
            let view = player.host.view(now);
            let status = view.status;
            if status == Status::HostFailed
                || (status == Status::Loading && player.opened.elapsed() >= START_TIMEOUT)
            {
                self.error = Some(
                    if status == Status::Loading {
                        Status::ApiUnavailable
                    } else {
                        status
                    }
                    .label(),
                );
                self.close();
            } else if let Presentation::Pausing { since, forced } = self.presentation {
                if !view.pending
                    && !is_playing(status)
                    && view
                        .observation
                        .is_some_and(|observation| observation.observed_at >= since)
                {
                    self.presentation = Presentation::Hidden;
                } else if now.saturating_duration_since(since) >= HIDE_TIMEOUT {
                    if forced {
                        self.close();
                    } else {
                        self.presentation = Presentation::Visible;
                        self.error =
                            Some("YouTube did not pause. Pause the video before hiding it.");
                    }
                }
            } else if status == Status::Playback(PlaybackState::Playing) {
                // Native user playback takes precedence over queued restoration.
                self.restore_position = None;
                self.restore_rate = None;
                self.restore_levels = None;
                self.parked_recording = None;
            } else if let Some((position, rate)) = self.restore_position
                && !view.pending
                && let Some(duration) = view.duration
                && view.observation.is_some_and(|time| {
                    matches!(time.state, PlaybackState::Ready | PlaybackState::Paused)
                        && time.fresh(now)
                })
            {
                if player.host.seek_preview(position.min(duration.0), now) {
                    self.restore_position = None;
                    self.restore_rate = Some(rate);
                }
            } else if let Some(rate) = self.restore_rate
                && !view.pending
                && let Some(time) = view.observation.filter(|time| time.fresh(now))
                && matches!(time.state, PlaybackState::Ready | PlaybackState::Paused)
            {
                self.restore_rate = None;
                if rate != time.rate_milli && view.rates.contains(&rate) {
                    player.host.try_send(bridge::Command::Rate(rate), now);
                }
            } else if !view.pending
                && view.observation.is_some_and(|time| {
                    matches!(time.state, PlaybackState::Ready | PlaybackState::Paused)
                        && time.fresh(now)
                })
            {
                if let Some((volume, muted)) = self.restore_levels.take() {
                    if let Some(volume) = volume.filter(|volume| *volume != view.volume) {
                        if player.host.try_send(bridge::Command::Volume(volume), now) {
                            // After volume is acknowledged, restore mute on a separate frame.
                            self.restore_levels = Some((None, muted));
                        }
                    } else if view.muted != muted {
                        player.host.try_send(bridge::Command::Mute(muted), now);
                    }
                } else {
                    self.parked_recording = None;
                }
            }
        }
    }

    /// What the native player covers in this frame. Nothing can be drawn over it.
    pub(super) fn covered_area(&self, pixels_per_point: f32) -> Option<Rect> {
        let bounds = self
            .bounds
            .filter(|_| self.player.is_some() && !self.is_hidden())?;
        let point = |x: i32, y: i32| egui::pos2(x as f32, y as f32) / pixels_per_point;
        Some(Rect::from_min_max(
            point(bounds.left, bounds.top),
            point(bounds.right, bounds.bottom),
        ))
    }

    pub(super) fn overlaps(&self, rect: Rect, pixels_per_point: f32) -> bool {
        let candidate = Bounds::from_points(rect, pixels_per_point);
        self.bounds.is_some_and(|video| {
            candidate.left < video.right
                && candidate.right > video.left
                && candidate.top < video.bottom
                && candidate.bottom > video.top
        })
    }

    pub(super) fn wants_video(&self) -> bool {
        self.player.is_some() || self.requested.is_some()
    }

    pub(super) fn practice_overlay(&self) -> Option<Rect> {
        self.practice_overlay.filter(Rect::is_positive)
    }

    pub(super) fn focus_recording_drawn(&self) -> bool {
        self.practice_overlay
            .is_some_and(|rect| !rect.is_positive())
    }

    pub(super) fn exit_recording_focus(&mut self, ctx: &Context) {
        if std::mem::take(&mut self.dock_focus) {
            ctx.request_repaint();
        }
    }

    /// Move full-height menus out of a side dock's column where possible.
    pub(super) fn clear_menu_column(&self, ctx: &Context, rect: Rect, screen: Rect) -> Rect {
        if self.overlapping_dock_top(ctx, rect).is_none() {
            return rect;
        }
        let Some(bounds) = self.bounds.or(self.previous_bounds) else {
            return rect;
        };
        let scale = ctx.pixels_per_point();
        let left = bounds.left as f32 / scale - 5.0 - rect.width();
        let right = bounds.right as f32 / scale + 5.0;
        [left, right]
            .into_iter()
            .filter(|x| *x >= screen.left() + 4.0 && *x + rect.width() <= screen.right() - 4.0)
            .min_by(|a, b| {
                (rect.left() - *a)
                    .abs()
                    .total_cmp(&(rect.left() - *b).abs())
            })
            .map_or(rect, |x| rect.translate(egui::vec2(x - rect.left(), 0.0)))
    }

    pub(super) fn overlapping_dock_top(&self, ctx: &Context, rect: Rect) -> Option<f32> {
        let scale = ctx.pixels_per_point();
        let candidate = Bounds::from_points(rect, scale);
        if self.is_hidden() || !self.wants_video() {
            return None;
        }
        self.bounds
            .or(self.previous_bounds)
            .filter(|video| {
                candidate.left < video.right
                    && candidate.right > video.left
                    && candidate.top < video.bottom
                    && candidate.bottom > video.top
            })
            .map(|bounds| bounds.top as f32 / scale)
    }

    pub(super) fn update_host(&mut self, ctx: &Context, frame: &eframe::Frame, allowed: bool) {
        if !allowed {
            self.close();
            return;
        }
        // Presses on the video never arrive here. A press anywhere else takes the keyboard back,
        // which Windows does not do on its own.
        if ctx.input(|input| input.pointer.any_pressed())
            && let Some(player) = &self.player
        {
            player.host.release_focus();
        }
        if self.is_hidden() {
            if let Some(player) = &self.player {
                player.host.set_visible(false);
            }
            return;
        }
        if !self.dock_drawn && self.wants_video() {
            ctx.request_repaint();
            return;
        }
        let Some(bounds) = self.bounds else {
            if self.wants_video() {
                self.pause_and_hide(true);
                if let Some(player) = &self.player {
                    player.host.set_visible(false);
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
            return;
        };
        if let Some(id) = self.requested.take() {
            self.player = None;
            self.error = None;
            self.missing_runtime = false;
            let start = self.positions.get(&id).map_or(0, |cue| cue.0);
            match self.runtime.open(frame, ctx, bounds, &id, start) {
                Ok(host) => {
                    #[cfg(all(windows, feature = "webview2"))]
                    {
                        self.restart_wait = None;
                    }
                    self.player = Some(Player {
                        host,
                        #[cfg(all(windows, feature = "webview2"))]
                        id,
                        #[cfg(all(windows, feature = "webview2"))]
                        opened: Instant::now(),
                    })
                }
                #[cfg(all(windows, feature = "webview2"))]
                Err(StartError::Busy)
                    if self.restart_wait.get_or_insert_with(Instant::now).elapsed()
                        < START_TIMEOUT =>
                {
                    self.requested = Some(id);
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    return;
                }
                Err(error) => self.start_failed(error),
            }
            ctx.request_repaint();
        }
        if let Some(player) = &self.player {
            player.host.set_bounds(bounds);
            #[cfg(all(windows, feature = "webview2"))]
            player.host.set_visible(!matches!(
                self.presentation,
                Presentation::Pausing { forced: true, .. }
            ));
            #[cfg(all(windows, feature = "webview2"))]
            if self.is_pausing() {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
            #[cfg(all(windows, feature = "webview2"))]
            if player.host.view(Instant::now()).status == Status::Loading {
                ctx.request_repaint_after(START_TIMEOUT.saturating_sub(player.opened.elapsed()));
            }
        }
    }

    fn start_failed(&mut self, error: StartError) {
        self.close();
        self.error = Some(error.message());
        #[cfg(any(all(windows, feature = "webview2"), test))]
        {
            self.missing_runtime = error == StartError::RuntimeMissing;
        }
    }

    fn select(&mut self, recordings: &[Recording], selection: Option<Uuid>) {
        if self.selected != selection {
            self.unload();
            self.error = None;
            self.selected = selection;
            self.pending_replacement = None;
            self.editor = editor::Editor::default();
            self.assisted = assisted::Panel::default();
            #[cfg(all(windows, feature = "webview2"))]
            {
                self.automatic = automatic::Panel::default();
            }
            self.link.clear();
            self.practice_sync_tab = None;
            self.marker_editing = false;
            self.synchronization = sync::DisplayMap::default();
            self.input = selection
                .and_then(|id| recordings.iter().find(|recording| recording.id == id))
                .and_then(video_id)
                .map(watch_url)
                .unwrap_or_default();
        }
    }

    fn replace_association(
        &mut self,
        recordings: &mut [Recording],
        index: usize,
        new_recording: Recording,
    ) {
        self.close();
        if let Some(old_id) = video_id(&recordings[index]) {
            self.positions.remove(old_id);
            #[cfg(all(windows, feature = "webview2"))]
            self.levels.remove(old_id);
        }
        let id = new_recording.id;
        let video = video_id(&new_recording).map(str::to_owned);
        if let Some(video) = &video {
            self.positions.remove(video);
            #[cfg(all(windows, feature = "webview2"))]
            self.levels.remove(video);
        }
        recordings[index] = new_recording;
        self.select(recordings, Some(id));
        if let Some(video) = video {
            self.request(video);
        }
    }

    fn show(&mut self, ui: &mut Ui, recordings: &mut Vec<Recording>) -> bool {
        if self.selected.is_none_or(|id| {
            !recordings
                .iter()
                .any(|r| r.id == id && video_id(r).is_some())
        }) {
            self.select(
                recordings,
                recordings
                    .iter()
                    .find(|r| video_id(r).is_some())
                    .map(|r| r.id),
            );
        }
        let selected = self
            .selected
            .and_then(|id| recordings.iter().find(|r| r.id == id));
        let current = selected.and_then(video_id).map(str::to_owned);
        let markers = selected.map_or(0, |r| r.markers.len() + r.sync_markers.len());
        let mut selection = self.selected;
        ui.horizontal_wrapped(|ui| {
            ui.collapsing(
                selected.map_or("Associated video · None".into(), |r| r.title.clone()),
                |ui| {
                    for (rec, id) in recordings.iter().filter_map(|r| Some((r, video_id(r)?))) {
                        crate::ui::design::option(
                            ui,
                            &mut selection,
                            Some(rec.id),
                            format!("{} · {id}", rec.title),
                        );
                    }
                },
            );
            if let Some(id) = &current {
                super::browser::open_link_button(
                    ui,
                    url::Url::parse(&watch_url(id)).ok().as_ref(),
                    "Open on YouTube",
                    "Open this video in your default browser.",
                );
            }
        });
        let mut changed = false;
        if selection != self.selected {
            // The first video is the one that opens with the song.
            if let Some(index) = recordings.iter().position(|r| selection == Some(r.id)) {
                recordings[..=index].rotate_right(1);
                changed = true;
            }
            self.select(recordings, selection);
        }
        egui::CollapsingHeader::new("Manage video association")
            .default_open(current.is_none())
            .show(ui, |ui| {
        ui.horizontal(|ui| {
            let label = ui.label("YouTube URL or video ID");
            ui.add(
                egui::TextEdit::singleline(&mut self.input)
                    .desired_width(ui.available_width())
                    .char_limit(2048)
                    .hint_text("https://www.youtube.com/watch?v=…"),
            )
            .labelled_by(label.id);
        });
        let valid = normalize_youtube_id(&self.input).ok();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    valid.is_some() && valid != current,
                    egui::Button::new("Add association"),
                )
                .clicked()
                && let Ok(recording) = Recording::youtube("YouTube recording".into(), &self.input)
            {
                let id = recording.id;
                recordings.insert(0, recording);
                self.select(recordings, Some(id));
                changed = true;
            }
            let replaces = selection.is_some() && valid.is_some() && valid != current && self.pending_replacement.is_none();
            if ui
                .add_enabled(replaces, egui::Button::new("Replace association"))
                .on_hover_text("Replace this video and clear the old video's timing data.")
                .clicked()
                && let (Some(owner), Some(target)) = (selection, valid.as_deref())
                && let Some(index) = recordings.iter().position(|r| r.id == owner)
            {
                if recordings[index].has_sync_work() {
                    self.pending_replacement = Some((owner, target.into()));
                } else if let Ok(recording) = Recording::youtube("YouTube recording".into(), target) {
                    self.replace_association(recordings, index, recording);
                    changed = true;
                }
            }
            if ui
                .add_enabled(selection.is_some(), egui::Button::new("Remove association"))
                .on_hover_text(
                    "Remove the selected video and its recording markers from this project.",
                )
                .clicked()
                && let Some(id) = selection
            {
                self.select(recordings, None);
                if let Some(old) = recordings.iter().find(|r| r.id == id).and_then(video_id) {
                    self.positions.remove(old);
                    #[cfg(all(windows, feature = "webview2"))]
                    self.levels.remove(old);
                }
                recordings.retain(|r| r.id != id);
                changed = true;
            }
        });
        if let Some((owner, target)) = self.pending_replacement.clone() {
            if valid.as_deref() != Some(target.as_str()) || Some(owner) != self.selected {
                self.pending_replacement = None;
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Replacing this video clears its offset and synchronization markers.");
                    if ui.button("Replace and load video").clicked()
                        && let Some(index) = recordings.iter().position(|recording| recording.id == owner)
                        && let Ok(recording) = Recording::youtube("YouTube recording".into(), &target)
                    {
                        self.replace_association(recordings, index, recording);
                        changed = true;
                    }
                    if ui.button("Keep current video").clicked() {
                        self.pending_replacement = None;
                    }
                });
            }
        }
        if !self.input.trim().is_empty() && valid.is_none() {
            ui.small("Enter a valid YouTube video URL or 11-character video ID.");
        }
        if markers > 0 {
            ui.small(format!("{markers} existing synchronization markers. Replacing or removing this video clears them."));
        }
            });

        changed
    }

    /// The fields for a song without a video. Returns whether one was added to `recordings`.
    pub(super) fn add_recording(&mut self, ui: &mut Ui, recordings: &mut Vec<Recording>) -> bool {
        let (valid, entered) = link_field(ui, &mut self.input);
        let width = ui.available_width();
        let clicked = ui
            .add_enabled_ui(valid.is_some(), |ui| {
                crate::ui::design::wide_button(ui, "Add recording", width).clicked()
            })
            .inner;
        if (clicked || entered)
            && let Some(id) = valid
            && let Ok(recording) = Recording::youtube("YouTube recording".into(), &id)
        {
            let id = recording.id;
            recordings.push(recording);
            self.select(recordings, Some(id));
            return true;
        }
        false
    }

    /// The fields that put another video in place of the selected one. Returns whether it changed.
    pub(super) fn change_recording(&mut self, ui: &mut Ui, recordings: &mut [Recording]) -> bool {
        let Some(current) = self.select_available(recordings) else {
            return false;
        };
        let (valid, entered) = link_field(ui, &mut self.link);
        let same = valid.as_ref() == Some(&current);
        let index = recordings.iter().position(|r| self.selected == Some(r.id));
        if same {
            ui.small("This video is already in use.");
        } else if index.is_some_and(|index| recordings[index].has_sync_work()) {
            ui.small("The new video starts without sync. The current sync is removed.");
        }
        let width = ui.available_width();
        let clicked = ui
            .add_enabled_ui(valid.is_some() && !same, |ui| {
                crate::ui::design::wide_button(ui, "Use this video", width).clicked()
            })
            .inner;
        if (clicked || entered && !same)
            && let (Some(index), Some(id)) = (index, valid)
            && let Ok(recording) = Recording::youtube("YouTube recording".into(), &id)
        {
            self.link.clear();
            self.replace_association(recordings, index, recording);
            return true;
        }
        false
    }

    pub(super) fn select_available(&mut self, recordings: &[Recording]) -> Option<String> {
        let selected = self
            .selected
            .and_then(|id| {
                recordings
                    .iter()
                    .find(|r| r.id == id && video_id(r).is_some())
            })
            .or_else(|| recordings.iter().find(|r| video_id(r).is_some()))?;
        self.select(recordings, Some(selected.id));
        video_id(selected).map(str::to_owned)
    }

    pub(super) fn request(&mut self, id: String) {
        self.close();
        self.error = None;
        self.missing_runtime = false;
        #[cfg(all(windows, feature = "webview2"))]
        {
            self.restore_position = self.positions.get(&id).copied();
            self.restore_levels = self
                .levels
                .get(&id)
                .map(|&(volume, mute)| (Some(volume), mute));
        }
        self.requested = Some(id);
    }

    pub(super) fn selected_recording<'a>(
        &self,
        recordings: &'a [Recording],
    ) -> Option<&'a Recording> {
        recordings
            .iter()
            .find(|r| self.selected == Some(r.id) && video_id(r).is_some())
    }

    pub(super) fn request_at(&mut self, id: String, position: u64, rate: u16) {
        self.request(id.clone());
        self.positions.insert(id, (position, rate));
        #[cfg(all(windows, feature = "webview2"))]
        {
            self.restore_position = Some((position, rate));
        }
        #[cfg(not(all(windows, feature = "webview2")))]
        let _ = rate;
    }

    pub(super) fn status_ui(&self, ui: &mut Ui) {
        if let Some(error) = self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        if self.missing_runtime {
            crate::ui::design::flat(ui.hyperlink_to("Get the WebView2 Runtime", RUNTIME_HELP));
        }
    }

    pub(super) fn transport_error(&self) -> Option<&'static str> {
        self.error
    }
}

#[cfg(all(windows, feature = "webview2"))]
fn is_playing(status: Status) -> bool {
    matches!(
        status,
        Status::Playback(PlaybackState::Playing | PlaybackState::Buffering)
    )
}

pub(super) fn watch_url(id: &str) -> String {
    format!("https://www.youtube.com/watch?v={id}")
}

pub(super) fn video_id(recording: &Recording) -> Option<&str> {
    match &recording.source {
        RecordingSource::Youtube { video_id } => Some(video_id),
        RecordingSource::LocalAudio { .. } => None,
    }
}

/// A field for a link. Returns the video it names, and whether Enter confirmed it.
fn link_field(ui: &mut Ui, text: &mut String) -> (Option<String>, bool) {
    let edit = ui.add(
        crate::ui::design::search(text, "YouTube URL or video ID")
            .margin(egui::Margin::symmetric(10, 4))
            .desired_width(ui.available_width() - 22.0)
            .char_limit(2048),
    );
    edit.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "YouTube URL or video ID")
    });
    let valid = normalize_youtube_id(text).ok();
    if !text.trim().is_empty() && valid.is_none() {
        ui.small("Enter a valid YouTube video URL or 11-character video ID.");
    }
    let entered = valid.is_some()
        && edit.lost_focus()
        && ui.input(|input| input.key_pressed(egui::Key::Enter));
    if !entered && ui.memory(|memory| memory.focused().is_none()) {
        edit.request_focus();
    }
    (valid, entered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading_a_native_association_keeps_it_inert_until_requested()
    -> Result<(), Box<dyn std::error::Error>> {
        use fretforge::{music::Song, project::Project};

        let mut project = Project::new(Song::blank());
        let video =
            Recording::youtube("Practice video".into(), "https://youtu.be/M7lc1UVf-VE?t=15")?;
        let selection = video.id;
        project.recordings.push(video);
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("reference.ffsong");
        project.save_new(&path)?;
        let reopened = Project::load(&path)?;
        let mut panel = Panel::default();
        panel.select(&reopened.recordings, Some(selection));
        assert_eq!(reopened.recordings, project.recordings);
        assert!(reopened.recordings[0].markers.is_empty());
        assert_eq!(panel.input, watch_url("M7lc1UVf-VE"));
        assert!(!panel.wants_video());
        Ok(())
    }

    #[test]
    fn replacing_the_video_discards_its_timing_and_uses_a_new_identity() {
        use fretforge::recording::{
            Milliseconds,
            sync::{SyncMarker, SyncPosition},
        };

        let original = Recording::youtube("First".into(), "M7lc1UVf-VE").unwrap();
        let old_id = original.id;
        let mut recordings = [original];
        recordings[0].sync_markers.push(SyncMarker {
            id: Uuid::new_v4(),
            position: SyncPosition::default(),
            timestamp: Milliseconds(500),
            score_structure: None,
            description: String::new(),
        });
        let mut panel = Panel::default();
        panel.select(&recordings, Some(old_id));
        panel.positions.insert("M7lc1UVf-VE".into(), (500, 1000));
        panel.request("M7lc1UVf-VE".into());
        let new = Recording::youtube("Second".into(), "abcdefghijk").unwrap();
        panel.replace_association(&mut recordings, 0, new);
        assert_ne!(recordings[0].id, old_id);
        assert_eq!(panel.selected, Some(recordings[0].id));
        assert!(recordings[0].sync_markers.is_empty());
        assert_eq!(
            recordings[0].sync_settings(),
            fretforge::recording::quick::SyncSettings::quick_default()
        );
        assert_eq!(panel.requested.as_deref(), Some("abcdefghijk"));
        assert!(panel.player.is_none());
        assert!(panel.positions.is_empty());
    }

    #[test]
    fn missing_runtime_keeps_the_saved_reference_and_clears_pending_playback() {
        let recording = Recording::youtube("Reference".into(), "M7lc1UVf-VE").unwrap();
        let mut panel = Panel::default();
        panel.select(std::slice::from_ref(&recording), Some(recording.id));
        panel.requested = Some("M7lc1UVf-VE".into());
        panel.start_failed(StartError::RuntimeMissing);
        assert!(panel.missing_runtime);
        assert!(!panel.wants_video());
        assert_eq!(panel.selected, Some(recording.id));
        assert_eq!(panel.input, watch_url("M7lc1UVf-VE"));
        assert!(panel.error.unwrap().contains("Evergreen Runtime"));
    }

    #[test]
    fn parking_keeps_a_cue_but_revokes_loading_and_seeks() {
        let recording = Recording::youtube("Reference".into(), "M7lc1UVf-VE").unwrap();
        let mut panel = Panel::default();
        panel.select(std::slice::from_ref(&recording), Some(recording.id));
        panel.request_at("M7lc1UVf-VE".into(), 3210, 750);
        panel.park();
        assert_eq!(panel.positions.get("M7lc1UVf-VE"), Some(&(3210, 750)));
        assert_eq!(panel.selected, Some(recording.id));
        assert!(!panel.wants_video());
        #[cfg(all(windows, feature = "webview2"))]
        assert!(panel.restore_position.is_none());
        panel.request("M7lc1UVf-VE".into());
        #[cfg(all(windows, feature = "webview2"))]
        assert_eq!(panel.restore_position, Some((3210, 750)));
    }

    #[test]
    fn parked_association_survives_inactive_frames_until_explicit_load_or_unload() {
        let recording = Recording::youtube("Reference".into(), "M7lc1UVf-VE").unwrap();
        let mut panel = Panel::default();
        panel.select(std::slice::from_ref(&recording), Some(recording.id));
        panel.parked_recording = Some(recording.id);
        panel.positions.insert("M7lc1UVf-VE".into(), (2450, 1250));
        #[cfg(all(windows, feature = "webview2"))]
        panel.levels.insert("M7lc1UVf-VE".into(), (32, true));

        panel.park();
        panel.begin_frame();
        assert!(panel.has_parked_recording());
        assert!(!panel.wants_video() && !panel.practice.active());
        panel.request("M7lc1UVf-VE".into());
        #[cfg(all(windows, feature = "webview2"))]
        {
            assert_eq!(panel.restore_position, Some((2450, 1250)));
            assert_eq!(panel.restore_levels, Some((Some(32), true)));
        }
        panel.unload();
        assert!(!panel.has_parked_recording() && !panel.wants_video());
        assert_eq!(panel.selected, Some(recording.id));
    }

    #[test]
    fn changing_the_video_replaces_it_and_its_sync() {
        let mut first = Recording::youtube("First".into(), "M7lc1UVf-VE").unwrap();
        let mut sync = first.sync_settings();
        sync.quick.offset_ms = 250;
        first.synchronization = Some(sync);
        let mut recordings = vec![first];
        let mut panel = Panel::default();
        let ctx = egui::Context::default();
        crate::ui::design::initialize(&ctx, crate::ui::preferences::Theme::Dark, true);
        let mut frame = |panel: &mut Panel, events| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut changed = false;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    changed |= panel.change_recording(ui, &mut recordings);
                });
            });
            (changed, video_id(&recordings[0]).unwrap().to_owned())
        };
        let enter = || {
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]
        };
        frame(&mut panel, Vec::new());
        // The video in use is no change.
        for letter in "M7lc1UVf-VE".chars() {
            frame(&mut panel, vec![egui::Event::Text(letter.into())]);
        }
        assert_eq!(panel.link, "M7lc1UVf-VE");
        assert!(!frame(&mut panel, enter()).0);
        panel.link = "https://www.youtube.com/watch?v=abcdefghijk".into();
        frame(&mut panel, Vec::new());
        assert_eq!(frame(&mut panel, enter()), (true, "abcdefghijk".into()));
        assert_eq!(panel.requested.as_deref(), Some("abcdefghijk"));
        assert!(panel.link.is_empty());
        assert_eq!(recordings.len(), 1);
        assert!(!recordings[0].has_sync_work());
        // Opening the song again finds the new video.
        let again = Panel::default().select_available(&recordings);
        assert_eq!(again.as_deref(), Some("abcdefghijk"));
    }

    #[test]
    fn the_source_menu_adds_only_a_valid_video() {
        let mut panel = Panel::default();
        let mut recordings = Vec::new();
        let ctx = egui::Context::default();
        crate::ui::design::initialize(&ctx, crate::ui::preferences::Theme::Dark, true);
        let mut frame = |panel: &mut Panel, events| {
            let mut added = false;
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    added |= panel.add_recording(ui, &mut recordings);
                });
            });
            added
        };
        let enter = || {
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]
        };
        // The field takes the keyboard by itself.
        frame(&mut panel, Vec::new());
        frame(
            &mut panel,
            vec![egui::Event::Text("https://youtu.be/".into())],
        );
        assert!(!frame(&mut panel, enter()));
        frame(&mut panel, Vec::new());
        frame(&mut panel, vec![egui::Event::Text("M7lc1UVf-VE".into())]);
        assert!(frame(&mut panel, enter()));
        assert_eq!(recordings.len(), 1);
        assert_eq!(video_id(&recordings[0]), Some("M7lc1UVf-VE"));
        assert_eq!(panel.selected, Some(recordings[0].id));
    }
}
