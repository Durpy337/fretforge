mod audio_ui;
mod audition;
mod browser;
mod import_dialog;
mod new_song;
mod playback;
mod preferences;
mod projects;
mod reference;
mod search;
mod tab;
mod tempo;
mod theme;
mod video;
mod workspaces;

use eframe::egui::{self, Align, Button, Frame, Layout, RichText, Stroke, Ui, pos2, vec2};
use fretforge::transport::State;
use new_song::NewSong;
use projects::{Action, Document, Transition};
use std::path::PathBuf;

use preferences::{Preferences, Workspace};

pub(crate) use video::identify_process;

const PREFERENCES_KEY: &str = "preferences_v1";

/// Session data belongs to the app so changing workspaces cannot reset the transport.
#[derive(Default)]
struct Session {
    document: Option<Document>,
    playback: audition::Audition,
    source: PlaybackSource,
    generation: u64,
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

    fn label(self) -> &'static str {
        match self {
            Self::Synthesized => "Synthesized playback",
            Self::Silent => "Silent practice",
            Self::YouTube => "YouTube recording",
        }
    }
}

#[derive(Default)]
pub struct FretForge {
    import_dialog: import_dialog::Dialog,
    catalog_search: search::Search,
    last_import_report: Option<String>,
    show_import_report: bool,
    pending_midi_export: Option<fretforge::midi_export::Exported>,
    preferences: Preferences,
    session: Session,
    notice: String,
    new_song: Option<NewSong>,
    pending: Option<Transition>,
    command: Option<Action>,
    open_recent: Option<PathBuf>,
    open_demo: bool,
    practice: tab::Practice,
    tempo_editor: Option<tempo::Editor>,
    video: video::Panel,
    reference: reference::Session,
    allow_close: bool,
    audio_panel: audio_ui::AudioPanel,
    last_workspace: Option<Workspace>,
}

impl FretForge {
    pub fn new(context: &eframe::CreationContext<'_>) -> Self {
        Self::with_catalog(context, fretforge::import::catalog::Coordinator::default())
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
        theme::apply(&context.egui_ctx, preferences.theme);
        Self {
            preferences,
            catalog_search: search::Search::with_coordinator(coordinator),
            ..Self::default()
        }
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let collapsed = self.preferences.sidebar_collapsed;
        let width = ui.available_width();
        let toggle = if collapsed { ">>" } else { "<<  Collapse" };
        if ui
            .add_sized([width, 34.0], Button::new(toggle))
            .on_hover_text(if collapsed {
                "Expand sidebar"
            } else {
                "Collapse sidebar"
            })
            .clicked()
        {
            self.preferences.sidebar_collapsed = !collapsed;
        }
        ui.add_space(8.0);
        for workspace in Workspace::ALL {
            let selected = workspace == self.preferences.workspace;

            let button = Button::new("").selected(selected);
            let response = ui.add_sized([width, 36.0], button);
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::SelectableLabel,
                    true,
                    selected,
                    workspace.label(),
                )
            });
            let origin = if collapsed {
                response.rect.center() - vec2(8.0, 8.0)
            } else {
                response.rect.left_center() + vec2(10.0, -8.0)
            };
            let ink = if selected {
                theme::accent(self.preferences.theme)
            } else {
                ui.visuals().text_color()
            };
            for segment in workspace.icon() {
                let points = segment
                    .iter()
                    .map(|&(x, y)| pos2(origin.x + x, origin.y + y))
                    .collect();
                ui.painter()
                    .add(egui::Shape::line(points, Stroke::new(1.5_f32, ink)));
            }
            if !collapsed {
                ui.painter().text(
                    response.rect.left_center() + vec2(38.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    workspace.label(),
                    egui::TextStyle::Button.resolve(ui.style()),
                    ink,
                );
            }
            if response.on_hover_text(workspace.label()).clicked() {
                self.preferences.workspace = workspace;
                self.notice.clear();
            }
        }
    }
}

impl eframe::App for FretForge {
    fn update(&mut self, context: &egui::Context, frame: &mut eframe::Frame) {
        self.video.begin_frame();
        self.session.playback.update(std::time::Instant::now());
        self.window_close(context);
        if !self.practice.focus() {
            egui::TopBottomPanel::top("toolbar").show(context, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("FretForge")
                            .strong()
                            .size(21.0)
                            .color(theme::accent(self.preferences.theme)),
                    );
                    ui.separator();
                    for action in Action::TOOLBAR {
                        if ui
                            .button(action.label())
                            .on_hover_text(action.tooltip())
                            .clicked()
                        {
                            self.command = Some(action);
                        }
                    }
                });
            });

            egui::TopBottomPanel::bottom("status").show(context, |ui| {
                ui.horizontal(|ui| {
                    let title = self
                        .project()
                        .map_or("No song open", |project| project.song.title.as_str());
                    ui.scope(|ui| {
                        ui.set_max_width(ui.available_width() * 0.65);
                        ui.add(
                            egui::Label::new(RichText::new(title).strong())
                                .truncate()
                                .selectable(false),
                        )
                        .on_hover_text(title);
                    });
                    if let Some(document) = &self.session.document {
                        let label = if document.dirty {
                            "Unsaved changes"
                        } else if document.path.is_none() {
                            "Built-in demo"
                        } else {
                            "Saved"
                        };
                        ui.separator();
                        ui.label(RichText::new(label).color(theme::accent(self.preferences.theme)))
                            .on_hover_text(document.path.as_ref().map_or_else(
                                || "Project has no save location.".into(),
                                |path| path.display().to_string(),
                            ));
                    }
                    if self.last_import_report.is_some() && ui.button("Import report").clicked() {
                        self.show_import_report = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(concat!("v", env!("CARGO_PKG_VERSION"))).weak());
                    });
                });
            });

            let sidebar_width = if self.preferences.sidebar_collapsed {
                56.0
            } else {
                176.0
            };
            egui::SidePanel::left("workspaces")
                .exact_width(sidebar_width)
                .resizable(false)
                .show(context, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| self.sidebar(ui));
                });
        }
        if self.show_transport() {
            egui::TopBottomPanel::top("playback").show(context, |ui| {
                self.shared_controls(ui);
            });
        }
        if self.session.source == PlaybackSource::YouTube
            && self.video.wants_video()
            && !self.video.is_hidden()
        {
            self.video.dock(context, &mut self.preferences.video_dock);
        }
        self.practice.workspace_changed(
            self.last_workspace,
            self.preferences.workspace,
            self.session.source == PlaybackSource::YouTube
                || self.session.playback.state() == State::Playing,
            &self.preferences.tablature,
        );
        self.last_workspace = Some(self.preferences.workspace);

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(context.style().visuals.extreme_bg_color)
                    .inner_margin(if self.preferences.workspace == Workspace::Practice {
                        18
                    } else {
                        28
                    }),
            )
            .show(context, |ui| {
                if self.preferences.workspace == Workspace::Practice {
                    if !self.notice.is_empty() {
                        ui.label(&self.notice);
                    }
                    self.practice(ui);
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt(self.preferences.workspace.label())
                    .show(ui, |ui| {
                        if !self.notice.is_empty() {
                            ui.label(&self.notice);
                            ui.add_space(8.0);
                        }
                        self.workspace(ui);
                    });
            });
        if self.session.playback.pending_setup() {
            context.request_repaint_after(std::time::Duration::from_millis(40));
        } else if self.preferences.workspace != Workspace::Practice
            && self.session.playback.state() == State::Playing
        {
            context.request_repaint_after(std::time::Duration::from_millis(250));
        }
        self.audio_panel.pick_soundfont(frame);
        self.audio_panel.update(context, self.preferences.workspace);
        self.practice_shortcuts(context);
        self.handle_projects(context, frame);
        let video_visible = self.session.source == PlaybackSource::YouTube
            && !self.allow_close
            && self.session.document.is_some()
            && !self.import_dialog.is_open()
            && !self.catalog_search.is_open()
            && self.new_song.is_none()
            && self.pending.is_none()
            && self.pending_midi_export.is_none()
            && !self.show_import_report
            && !context.input(|input| {
                input.viewport().minimized.unwrap_or(false) || input.viewport().close_requested()
            });
        self.update_reference(context, !video_visible);
        if !self.reference.active() {
            self.video.update_host(context, frame, video_visible);
            #[cfg(all(windows, feature = "webview2"))]
            if video_visible {
                self.update_recording_practice(context);
            }
        }
        if self.show_import_report
            && !self.import_dialog.is_open()
            && self.pending.is_none()
            && let Some(report) = &self.last_import_report
        {
            egui::Window::new("Import compatibility report")
                .open(&mut self.show_import_report)
                .default_width(500.0)
                .scroll([false, true])
                .show(context, |ui| {
                    if ui.button("Copy compatibility report").clicked() {
                        ui.ctx().copy_text(report.clone());
                    }
                    ui.label(report);
                });
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.reference.cancel();
        self.video.close();
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.capture_practice();
        eframe::set_value(storage, PREFERENCES_KEY, &self.preferences);
    }
}
