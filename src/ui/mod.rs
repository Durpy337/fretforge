mod audio_ui;
mod audition;
mod browser;
mod design;
mod header;
mod import_dialog;
mod navigation;
mod new_song;
mod pace;
mod playback;
mod preferences;
mod project_tabs;
mod projects;
mod reference;
mod search;
mod sessions;
mod songs;
mod splash;
mod tab;
mod tempo;
mod transport_bar;
mod video;
mod window_chrome;
mod workspaces;

use eframe::egui::{self, Frame};
use fretforge::transport::State;
use new_song::NewSong;
use projects::{Action, Transition};
use std::path::PathBuf;

use preferences::{Preferences, Workspace};
use sessions::{ProjectManager, Session, SessionId};

pub(crate) use splash::Splash;
pub(crate) use video::identify_process;

const PREFERENCES_KEY: &str = "preferences_v1";
pub(crate) const APP_ID: &str = "FretForge";

/// The version, followed by the date and commit in a nightly build.
fn version() -> String {
    match option_env!("FRETFORGE_NIGHTLY") {
        Some(build) if !build.is_empty() => {
            concat!(env!("CARGO_PKG_VERSION"), " nightly, ").to_owned() + build
        }
        _ => env!("CARGO_PKG_VERSION").to_owned(),
    }
}

/// The icon in the taskbar. The one on the .exe file comes from `build.rs`.
pub(crate) fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon/fretforge.png"))
        .unwrap_or_default()
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum PlaybackSource {
    #[default]
    Synthesized,
    Silent,
    YouTube,
}

impl PlaybackSource {
    fn score(silent: bool) -> Self {
        if silent {
            Self::Silent
        } else {
            Self::Synthesized
        }
    }
}

#[derive(Default)]
pub struct FretForge {
    import_dialog: import_dialog::Dialog,
    catalog_search: search::Search,
    pending_midi_export: Option<projects::MidiExport>,
    preferences: Preferences,
    session: Session,
    projects: ProjectManager,
    reset_project_input: bool,
    session_audio_pending: bool,
    notice: String,
    new_song: Option<NewSong>,
    pending: Option<Transition>,
    close_prompts: std::collections::VecDeque<SessionId>,
    close_prompt_covers_player: bool,
    project_tabs: project_tabs::Tabs,
    header: header::Header,
    window: window_chrome::Chrome,
    navigation: navigation::Rail,
    command: Option<Action>,
    /// A song of the list to open, and the page to open it on.
    open_recent: Option<(PathBuf, Option<Workspace>)>,
    songs: songs::Songs,
    open_demo: bool,
    reference: reference::Session,
    allow_close: bool,
    audio_panel: audio_ui::AudioPanel,
    composer: tab::ComposerTools,
    pace: pace::Pace,
    splash: Splash,
    #[cfg(debug_assertions)]
    design_showcase: design::showcase::Showcase,
}

impl FretForge {
    pub fn new(context: &eframe::CreationContext<'_>, splash: Splash) -> Self {
        // Reaching this point means the window and its graphics are ready.
        splash.progress(0.7);
        let mut app =
            Self::with_catalog(context, fretforge::import::catalog::Coordinator::default());
        splash.progress(0.85);
        app.splash = splash;
        app
    }

    pub(super) fn with_catalog(
        context: &eframe::CreationContext<'_>,
        coordinator: fretforge::import::catalog::Coordinator,
    ) -> Self {
        let mut preferences: Preferences = context
            .storage
            .and_then(|storage| eframe::get_value(storage, PREFERENCES_KEY))
            .unwrap_or_default();
        preferences.audio.normalize();
        preferences.reference.normalize();
        design::initialize(
            &context.egui_ctx,
            preferences.theme,
            preferences.reduced_motion,
        );
        preferences.apply_look(&context.egui_ctx);
        Self {
            window: window_chrome::Chrome::new(context),
            preferences,
            catalog_search: search::Search::with_coordinator(coordinator),
            ..Self::default()
        }
    }
}

impl eframe::App for FretForge {
    fn update(&mut self, context: &egui::Context, frame: &mut eframe::Frame) {
        self.pace.wait(frame.info().cpu_usage);
        let popup_was_open = egui::Popup::is_any_open(context);
        design::tooltips::update_input(context);
        design::focus::update(context);
        self.prepare_active_audio();
        if std::mem::take(&mut self.reset_project_input) {
            self.header.reset();
            context.stop_dragging();
            context.memory_mut(|memory| {
                if let Some(id) = memory.focused() {
                    memory.surrender_focus(id);
                }
            });
            egui::Popup::close_all(context);
        }
        self.session.video.begin_frame();
        self.session.playback.update(std::time::Instant::now());
        self.window_close(context);
        self.window.clear_regions();
        if !self.session.practice.focus() {
            self.header_panel(context, frame);
        }
        if self.show_transport() {
            self.bottom_transport(context);
        }
        if !self.session.practice.focus() {
            self.navigation_panel(context);
        } else {
            navigation::clear_width_change(context);
        }
        if self.session.source == PlaybackSource::YouTube
            && !self.score_page()
            && self.preferences.workspace != Workspace::Practice
            && self.session.video.wants_video()
            && !self.session.video.is_hidden()
        {
            self.session
                .video
                .dock(context, &mut self.preferences.video_dock);
        }
        self.session.practice.workspace_changed(
            self.session.last_workspace,
            self.preferences.workspace,
            self.session.source == PlaybackSource::YouTube
                || self.session.playback.state() == State::Playing,
            &self.preferences.tablature,
        );
        self.session.last_workspace = Some(self.preferences.workspace);
        self.songs.page_shown(self.preferences.workspace);

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(context.style().visuals.extreme_bg_color)
                    .inner_margin(if self.score_page() { 18 } else { 28 }),
            )
            .show(context, |ui| {
                design::paint_canvas(ui, ui.clip_rect());
                sessions::project_scope(ui, self.session.id, |ui| {
                    if self.preferences.workspace == Workspace::Practice {
                        if !self.show_transport() && !self.notice.is_empty() {
                            ui.label(&self.notice);
                        }
                        self.practice(ui);
                        return;
                    }
                    if self.score_page() {
                        self.composer(ui);
                        return;
                    }
                    if self.preferences.workspace == Workspace::Library {
                        // The list and the details scroll on their own.
                        if !self.show_transport() && !self.notice.is_empty() {
                            ui.label(&self.notice);
                            ui.add_space(8.0);
                        }
                        self.workspace(ui);
                        self.show_tempo_editor(ui);
                        return;
                    }
                    egui::ScrollArea::vertical()
                        .id_salt(self.preferences.workspace.label())
                        .show(ui, |ui| {
                            if !self.show_transport() && !self.notice.is_empty() {
                                ui.label(&self.notice);
                                ui.add_space(8.0);
                            }
                            self.workspace(ui);
                        });
                    self.show_tempo_editor(ui);
                });
            });
        self.update_composer(context);
        if self.session.playback.pending_setup() {
            context.request_repaint_after(std::time::Duration::from_millis(40));
        } else if self.preferences.workspace != Workspace::Practice
            && self.session.playback.state() == State::Playing
        {
            context.request_repaint_after(std::time::Duration::from_millis(250));
        }
        #[cfg(debug_assertions)]
        self.design_showcase.show(
            context,
            &mut self.preferences.theme,
            self.preferences.look,
            self.preferences.reduced_motion,
        );
        self.audio_panel.pick_soundfont(frame);
        if self.session.playback.state() == State::Playing {
            self.audio_panel.stop_preview();
        }
        self.audio_panel.update(context, self.preferences.workspace);
        self.header_menu(context);
        if !self.session.video.focus_recording_drawn() {
            self.session.practice.guide_window(
                context,
                self.session.id,
                self.session.video.practice_overlay(),
            );
        }
        if !popup_was_open {
            self.practice_shortcuts(context);
        }
        self.close_prompt_covers_player = false;
        self.handle_projects(context, frame);
        let minimized = self.window.minimized(context);
        if minimized && self.session.video.wants_video() {
            self.session.video.park();
        }
        let video_visible = self.session.source == PlaybackSource::YouTube
            && !minimized
            && !self.allow_close
            && self.session.document.is_some()
            && !self.import_dialog.is_open()
            && !self.catalog_search.is_open()
            && self.new_song.is_none()
            && self.close_keeps_recording_visible()
            && self.pending_midi_export.is_none()
            && !self.session.show_import_report
            && !context.input(|input| input.viewport().close_requested());
        self.update_reference(context, !video_visible);
        if !self.reference.active() {
            self.session
                .video
                .update_host(context, frame, video_visible);
            #[cfg(all(windows, feature = "webview2"))]
            if video_visible {
                self.update_automatic(context);
                self.update_recording_practice(context);
            }
        }
        if self.session.show_import_report
            && !self.import_dialog.is_open()
            && self.pending.is_none()
            && let Some(report) = &self.session.last_import_report
        {
            egui::Window::new("Import compatibility report")
                .id(egui::Id::new(("import_report", self.session.id)))
                .open(&mut self.session.show_import_report)
                .default_width(500.0)
                .scroll([false, true])
                .show(context, |ui| {
                    if ui.button("Copy compatibility report").clicked() {
                        ui.ctx().copy_text(report.clone());
                    }
                    ui.label(report);
                });
        }
        if let Some(player) = self.session.video.covered_area(context.pixels_per_point()) {
            design::tooltips::keep_clear(context, player);
        }
        design::edge_sweep(context);
        self.splash.finish();
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.reference.cancel();
        self.session.video.close();
        self.audio_panel.release_preview();
        self.session.playback.park(std::time::Instant::now());
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.capture_practice();
        eframe::set_value(storage, PREFERENCES_KEY, &self.preferences);
    }
}
