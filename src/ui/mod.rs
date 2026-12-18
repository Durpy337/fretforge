mod audio_ui;
mod audition;
mod new_song;
mod preferences;
mod projects;
mod tab;
mod theme;
mod workspaces;

use eframe::egui::{self, Align, Button, Frame, Layout, RichText, Stroke, Ui, pos2, vec2};
use fretforge::transport::State;
use new_song::NewSong;
use projects::{Action, Document, Transition};
use std::path::PathBuf;

use preferences::{Preferences, Workspace};

const PREFERENCES_KEY: &str = "preferences_v1";

/// Session data belongs to the app so changing workspaces cannot reset the transport.
#[derive(Default)]
struct Session {
    document: Option<Document>,
    playback: audition::Audition,
    generation: u64,
}

#[derive(Default)]
pub struct FretForge {
    import_report: Option<fretforge::import::Report>,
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
    allow_close: bool,
    audio_panel: audio_ui::AudioPanel,
    last_workspace: Option<Workspace>,
}

impl FretForge {
    pub fn new(context: &eframe::CreationContext<'_>) -> Self {
        let mut preferences: Preferences = context
            .storage
            .and_then(|storage| eframe::get_value(storage, PREFERENCES_KEY))
            .unwrap_or_default();
        preferences.audio.normalize();
        theme::apply(&context.egui_ctx, preferences.theme);
        Self {
            preferences,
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
        self.practice.workspace_changed(
            self.last_workspace,
            self.preferences.workspace,
            self.session.playback.state(),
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
        if let Some(report) = &self.import_report {
            let mut open = true;
            egui::Window::new("Import compatibility")
                .open(&mut open)
                .show(context, |ui| {
                    ui.label(format!(
                        "{:?} · {} tracks · {} measures · {} notes",
                        report.format,
                        report.tracks.len(),
                        report.measures,
                        report.notes
                    ));
                    if let Some(midi) = &report.midi {
                        ui.small("To make tablature, select a melodic track in Practice and choose Convert to Guitar Tab.");
                        let seconds = midi.duration_seconds;
                        ui.label(format!("SMF {} · {} PPQ · {} physical tracks · {} MIDI channels", midi.format, midi.ppq, midi.tracks.len(), midi.channel_count));
                        ui.small(format!("{seconds:.2} s · {} tempo and {} meter events", midi.tempo_changes, midi.meter_changes));
                        if midi.default_tempo || midi.default_meter {
                            ui.small(format!("Start defaults: {}{}", if midi.default_tempo { "120 BPM" } else { "" }, if midi.default_meter && midi.default_tempo { " · 4/4" } else if midi.default_meter { "4/4" } else { "" }));
                        }
                    }
                    if let Some(container) = report.container {
                        let format = report.major_version.map_or_else(
                            || "Modern Guitar Pro (unknown version)".to_owned(),
                            |version| format!("Guitar Pro {version}"),
                        );
                        ui.label(format!(
                            "{format} · {container:?} · {} voices · {} rests",
                            report.voices, report.rests
                        ));
                        if let Some(version) = &report.version {
                            ui.small(format!("GPIF version or revision {version}"));
                        }
                        if report.skipped_files != 0 {
                            ui.small(format!("{} embedded files skipped", report.skipped_files));
                        }
                        if !report.sync_points.is_empty() {
                            ui.small(format!(
                                "{} recording sync points retained in the report",
                                report.sync_points.len()
                            ));
                        }
                    }
                    if report.tuplets + report.partial_measures + report.ending_measures != 0 {
                        ui.small(format!(
                            "{} tuplet groups · {} partial measures · {} measures with alternate endings",
                            report.tuplets, report.partial_measures, report.ending_measures
                        ));
                    }
                    egui::ScrollArea::vertical()
                        .max_height(360.0)
                        .show(ui, |ui| {
                            for track in &report.tracks {
                                if report.midi.is_some() {
                                    let kind = if track.percussion { "Percussion".into() } else { format!("GM {}", track.program) };
                                    ui.label(format!("{} · Ch {} · {kind} · bank {}", track.name, track.source_id.unwrap_or(0) + 1, track.bank.unwrap_or(0)));
                                    continue;
                                }
                                ui.label(format!(
                                    "{} · {} source strings · {} frets · capo {} · {}",
                                    track.name,
                                    track.strings.len(),
                                    track.frets,
                                    track.capo,
                                    if track.percussion {
                                        "Percussion".into()
                                    } else {
                                        format!("GM program {}", track.program)
                                    }
                                ));
                            }
                            ui.separator();
                            for asset in &report.assets {
                                ui.small(format!(
                                    "{} · {} bytes · {}",
                                    asset.path,
                                    asset.bytes,
                                    if asset.audio {
                                        "Embedded audio"
                                    } else {
                                        "Skipped asset"
                                    }
                                ));
                            }
                            for warning in &report.warnings {
                                ui.label(format!(
                                    "{:?} · {} ({})",
                                    warning.kind, warning.message, warning.occurrences
                                ));
                                for location in &warning.examples {
                                    ui.small(location);
                                }
                            }
                        });
                });
            if !open {
                self.import_report = None;
            }
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.capture_practice();
        eframe::set_value(storage, PREFERENCES_KEY, &self.preferences);
    }
}
