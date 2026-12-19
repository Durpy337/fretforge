//! Source selection, preview and confirmation for the bounded import workflow.
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use eframe::egui::{self, ComboBox, Context, Id, ScrollArea, Ui};
use fretforge::import::{
    WarningKind,
    online::{self, DirectUrl, Progress, SourceMatch},
    sources::{Availability, Input, MUSIC_EXTENSIONS, SOURCES, SourceId},
    workflow::{Candidate, Completed, Selection, Worker},
};
use rfd::FileDialog;
use uuid::Uuid;

use super::{projects::recent_label, tab::tuning::Settings};

#[derive(Default)]
pub(super) struct Dialog {
    open: bool,
    source: SourceId,
    path: Option<PathBuf>,
    url: String,
    download: Option<Arc<Mutex<Progress>>>,
    candidate: Option<Arc<Candidate>>,
    selected: BTreeSet<Uuid>,
    guitar: Option<Uuid>,
    tuning: Settings,
    error: String,
    prepared: Option<Completed>,
    job: Worker<Result<Outcome, String>>,
}

enum Outcome {
    Read(Box<Candidate>),
    Prepared(Box<Completed>, bool),
}

pub(super) enum Action {
    Import(Box<Completed>),
    OpenNative,
}

#[derive(Clone, Copy, Default)]
enum Command {
    #[default]
    Wait,
    Browse,
    Inspect,
    Download,
    Prepare,
    Import,
    Edit,
    Reset,
    Native,
    Local,
    CancelDownload,
    Cancel,
}

impl Dialog {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self, preferred: Option<&Settings>) {
        self.close();
        self.open = true;
        self.source = SourceId::LocalMusic;
        self.tuning = preferred.cloned().unwrap_or_default();
    }

    fn close(&mut self) {
        self.job.cancel();
        self.open = false;
        self.path = None;
        self.url.clear();
        self.download = None;
        self.clear_preview();
    }

    fn clear_preview(&mut self) {
        self.candidate = None;
        self.selected.clear();
        self.guitar = None;
        self.prepared = None;
        self.error.clear();
    }

    pub fn accept_drop(&mut self, context: &Context, preferred: Option<&Settings>) {
        // Native eframe supplies a disk path. In-memory browser drops are not supported.
        let dropped = context.input(|input| {
            (!input.raw.dropped_files.is_empty()).then(|| {
                if input.raw.dropped_files.len() == 1 {
                    input.raw.dropped_files[0]
                        .path
                        .clone()
                        .ok_or("Drop a local file from the file manager.")
                } else {
                    Err("Choose one music file at a time.")
                }
            })
        });
        let Some(dropped) = dropped else { return };
        if !self.open {
            self.open(preferred);
        }
        if self.source != SourceId::LocalMusic || self.job.busy() {
            return;
        }
        match dropped {
            Ok(path) => {
                self.clear_preview();
                self.path = Some(path);
            }
            Err(error) => self.error = error.into(),
        }
    }

    pub fn show(&mut self, context: &Context, frame: &eframe::Frame) -> Option<Action> {
        if !self.open {
            let _ = self.job.poll();
            return None;
        }
        if self.job.busy() {
            context.request_repaint_after(Duration::from_millis(40));
        }
        let response =
            egui::Modal::new(Id::new("unified_score_import")).show(context, |ui| self.content(ui));
        if response.should_close() {
            self.close();
            return None;
        }
        match response.inner {
            Command::Browse => {
                let mut picker = FileDialog::new()
                    .set_parent(frame)
                    .set_title("Choose Music File")
                    .add_filter("Supported music files", MUSIC_EXTENSIONS);
                if let Some(directory) = self.path.as_ref().and_then(|path| path.parent()) {
                    picker = picker.set_directory(directory);
                }
                if let Some(path) = picker.pick_file() {
                    self.clear_preview();
                    self.path = Some(path);
                }
            }
            Command::Inspect => {
                if let Some(path) = self.path.clone() {
                    self.error.clear();
                    if let Err(error) = self.job.start(move || {
                        Candidate::from_local(&path)
                            .map(|candidate| Outcome::Read(Box::new(candidate)))
                            .map_err(|error| error.to_string())
                    }) {
                        self.error = error.to_string();
                    }
                }
            }
            Command::Download => self.download(),
            Command::Prepare => self.prepare(),
            Command::Import => {
                let project = self.prepared.take().map(Box::new)?;
                self.close();
                return Some(Action::Import(project));
            }
            Command::Edit => {
                self.prepared = None;
                self.error.clear();
            }
            Command::Reset => self.clear_preview(),
            Command::Native => {
                self.close();
                return Some(Action::OpenNative);
            }
            Command::Local => {
                self.source = SourceId::LocalMusic;
                self.error.clear();
                self.url.clear();
            }
            Command::CancelDownload => self.job.cancel(),
            Command::Cancel => self.close(),
            Command::Wait => {}
        }
        if matches!(response.inner, Command::Cancel) {
            return None;
        }
        if let Some(action) = self.update_job(context) {
            return Some(action);
        }
        // A job can be started after painting, when the current frame requested no poll.
        if self.job.busy() {
            context.request_repaint_after(Duration::from_millis(40));
        }
        None
    }

    fn update_job(&mut self, context: &Context) -> Option<Action> {
        let result = self.job.poll();
        if !self.job.busy() && self.download.take().is_some() {
            context.request_repaint();
        }
        if let Some(result) = result {
            context.request_repaint();
            match result {
                Ok(Ok(Outcome::Read(candidate))) => {
                    self.selected = candidate.all_tracks();
                    self.candidate = Some(Arc::from(candidate));
                }
                Ok(Ok(Outcome::Prepared(project, true))) => self.prepared = Some(*project),
                Ok(Ok(Outcome::Prepared(project, false))) => {
                    self.close();
                    return Some(Action::Import(project));
                }
                Ok(Err(error)) => {
                    let native = self.source == SourceId::LocalMusic
                        && self.candidate.is_none()
                        && self
                            .path
                            .as_ref()
                            .and_then(|p| p.extension())
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("ffsong"));
                    self.error = if native {
                        format!("{error} Use Open Project for native FretForge songs.")
                    } else {
                        error
                    };
                }
                Err(error) => self.error = error.to_string(),
            }
        }
        None
    }

    fn download(&mut self) {
        if self.source != SourceId::DirectMusicUrl {
            return;
        }
        self.error.clear();
        let address = match DirectUrl::parse(&self.url) {
            Ok(address) => address,
            Err(error) => {
                self.error = error.to_string();
                return;
            }
        };
        let progress = Arc::new(Mutex::new(Progress::Connecting));
        let updates = Arc::clone(&progress);
        match self.job.start_cancellable(move |cancelled| {
            online::retrieve(address, cancelled, |update| {
                if let Ok(mut progress) = updates.lock() {
                    *progress = update;
                }
            })
            .map(|candidate| Outcome::Read(Box::new(candidate)))
            .map_err(|error| error.to_string())
        }) {
            Ok(()) => self.download = Some(progress),
            Err(error) => self.error = error.to_string(),
        }
    }

    fn prepare(&mut self) {
        let Some(candidate) = self.candidate.clone() else {
            return;
        };
        self.error.clear();
        let guitar = if let Some(track) = self.guitar {
            match self.tuning.target(self.tuning.suggested_title()) {
                Ok(target) => Some((track, target)),
                Err(error) => {
                    self.error = error.to_string();
                    return;
                }
            }
        } else {
            None
        };
        let review = guitar.is_some();
        let selection = Selection {
            tracks: self.selected.clone(),
            guitar,
        };
        if let Err(error) = self.job.start(move || {
            candidate
                .finish(selection)
                .map(|project| Outcome::Prepared(Box::new(project), review))
                .map_err(|error| error.to_string())
        }) {
            self.error = error.to_string();
        }
    }

    fn content(&mut self, ui: &mut Ui) -> Command {
        let region = ui.ctx().content_rect();
        ui.set_width((region.width() - 60.0).clamp(260.0, 620.0));
        ui.heading("Import Song");
        let mut command = Command::Wait;
        ScrollArea::vertical().max_height((region.height() - 145.0).max(145.0))
            .auto_shrink([false, true]).show(ui, |ui| {
                if self.job.busy() {
                    self.show_progress(ui);
                } else if let Some(prepared) = &self.prepared {
                    ui.label(egui::RichText::new(&prepared.project.song.title).strong());
                let count = prepared.project.song.tracks.len();
                ui.label(format!("{count} {} ready", if count == 1 { "track" } else { "tracks" }));
                    if let Some((_, report)) = &prepared.guitar {
                        ui.label(format!("{} notes assigned · {} unresolved", report.assigned, report.unresolved));
                        if report.incompatible_passages + report.articulation_conflicts > 0 {
                            ui.label(format!("{} conflicting onsets · {} technique links to review", report.incompatible_passages, report.articulation_conflicts));
                        }
                        if !report.problem_measures.is_empty() {
                            let measures = report.problem_measures.iter().take(16).map(|i| (i + 1).to_string()).collect::<Vec<_>>().join(", ");
                            ui.small(format!("Review measures {measures}{}", if report.problem_measures.len() > 16 { ", …" } else { "" }));
                        }
                        ui.small("Unresolved pitches remain audible. The original instrument and timing are preserved.");
                    }
                } else if let Some(candidate) = self.candidate.clone() {
                    self.preview(ui, &candidate);
                } else {
                    command = self.select_source(ui);
                }
                if !self.error.is_empty() {
                    ui.colored_label(ui.visuals().error_fg_color, &self.error);
                }
            });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button("Cancel import").clicked() {
                command = Command::Cancel;
            }
            if self.job.busy() {
                if self.download.is_some()
                    && !self.job.draining()
                    && ui.button("Cancel download").clicked()
                {
                    command = Command::CancelDownload;
                }
                return;
            }
            if self.prepared.is_some() {
                if ui.button("Edit selection").clicked() {
                    command = Command::Edit;
                }
                if ui.button("Import selected tracks").clicked() {
                    command = Command::Import;
                }
            } else if self.candidate.is_some() {
                let choose_another = if self.source == SourceId::LocalMusic {
                    "Choose another file"
                } else {
                    "Choose another source"
                };
                if ui.button(choose_another).clicked() {
                    command = Command::Reset;
                }
                let label = if self.guitar.is_some() {
                    "Preview guitar conversion"
                } else {
                    "Import selected tracks"
                };
                if ui
                    .add_enabled(!self.selected.is_empty(), egui::Button::new(label))
                    .clicked()
                {
                    command = Command::Prepare;
                }
            } else if self.source == SourceId::LocalMusic
                && ui
                    .add_enabled(
                        self.path.is_some(),
                        egui::Button::new("Continue to preview"),
                    )
                    .clicked()
            {
                command = Command::Inspect;
            }
        });
        command
    }

    fn show_progress(&self, ui: &mut Ui) {
        if !self.job.draining()
            && let Some(progress) = &self.download
            && let Ok(progress) = progress.try_lock().map(|value| *value)
        {
            match progress {
                Progress::Connecting => {
                    ui.spinner();
                    ui.label("Connecting to the score server…");
                }
                Progress::Downloading { received, total } => {
                    let label = format!("Downloaded {:.1} KiB", received as f64 / 1024.0);
                    if let Some(total) = total.filter(|total| *total > 0) {
                        ui.add(egui::ProgressBar::new(received as f32 / total as f32).text(label));
                    } else {
                        ui.spinner();
                        ui.label(label);
                    }
                }
                Progress::Parsing => {
                    ui.spinner();
                    ui.label("Validating the downloaded score…");
                }
            }
            return;
        }
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(if self.job.draining() {
                "Finishing the cancelled job…"
            } else if self.candidate.is_some() {
                "Validating the selected tracks…"
            } else {
                "Reading and validating the score…"
            });
        });
    }

    fn select_source(&mut self, ui: &mut Ui) -> Command {
        let previous = self.source;
        ComboBox::from_label("Import source")
            .selected_text(previous.capability().name)
            .show_ui(ui, |ui| {
                for source in SOURCES {
                    let label = match source.availability {
                        Availability::Available => source.name.to_owned(),
                        Availability::OpenProject => format!("{} (Open Project)", source.name),
                        Availability::Planned => format!("{} (planned)", source.name),
                    };
                    ui.selectable_value(&mut self.source, source.id, label);
                }
            });
        if previous != self.source {
            self.error.clear();
            self.url.clear();
        }
        ui.label(self.source.capability().limits);
        match self.source.capability().availability {
            Availability::Available if self.source == SourceId::DirectMusicUrl => {
                self.url_input(ui)
            }
            Availability::Available => {
                ui.horizontal_wrapped(|ui| {
                    let clicked = ui.button("Browse music files…").clicked();
                    if let Some(path) = &self.path {
                        ui.label(recent_label(path))
                            .on_hover_text(path.display().to_string());
                    } else {
                        ui.label("Or drop a music file into this window.");
                    }
                    if clicked {
                        Command::Browse
                    } else {
                        Command::Wait
                    }
                })
                .inner
            }
            Availability::OpenProject => {
                if ui.button("Choose native project…").clicked() {
                    Command::Native
                } else {
                    Command::Wait
                }
            }
            Availability::Planned => {
                let label = ui.label(if self.source.capability().input == Input::Repository {
                    "Repository URL (unavailable)"
                } else {
                    "Source URL (unavailable)"
                });
                ui.add_enabled(false, egui::TextEdit::singleline(&mut String::new()))
                    .labelled_by(label.id);
                if ui.button("Use a local music file").clicked() {
                    Command::Local
                } else {
                    Command::Wait
                }
            }
        }
    }

    fn url_input(&mut self, ui: &mut Ui) -> Command {
        let label = ui.label("Music file URL");
        if ui
            .add(
                egui::TextEdit::singleline(&mut self.url)
                    .desired_width(f32::INFINITY)
                    .char_limit(8192)
                    .hint_text("https://"),
            )
            .labelled_by(label.id)
            .changed()
        {
            self.error.clear();
        }
        let identified = online::identify(&self.url);
        if let Ok(SourceMatch::Provider(source)) = identified {
            ui.label(online::Error::Provider(source).to_string());
            return if ui.button("Use a local music file").clicked() {
                Command::Local
            } else {
                Command::Wait
            };
        }
        if matches!(identified, Ok(SourceMatch::Unknown)) {
            ui.small("Use this link only if it returns a music file.");
        }
        if ui
            .add_enabled(
                !self.url.trim().is_empty(),
                egui::Button::new("Download to preview"),
            )
            .on_hover_text("Connect to the server and check the score before importing it.")
            .clicked()
        {
            Command::Download
        } else {
            Command::Wait
        }
    }

    fn preview(&mut self, ui: &mut Ui, candidate: &Candidate) {
        let song = &candidate.project().song;
        let preview = &candidate.preview;
        let report = candidate.report();
        ui.heading(&song.title);
        if !song.artist.is_empty() {
            ui.label(&song.artist);
        }
        if let Some(name) = &candidate.provenance.filename {
            ui.small(name);
        }
        if let Some(origin) = &candidate.provenance.origin {
            ui.small(format!(
                "{} · {origin}",
                candidate.provenance.source.capability().name
            ));
        }
        ui.label(candidate.format_name());
        if let Some(version) = &report.version {
            ui.small(format!("Source version · {version}"));
        }
        let seconds = preview.seconds.max(0.0).round() as u64;
        ui.label(format!(
            "{} tracks · {} measures · {}:{:02}{}",
            preview.tracks.len(),
            report.measures,
            seconds / 60,
            seconds % 60,
            if preview.written_duration {
                " written duration"
            } else {
                " estimated"
            }
        ));
        ui.small(format!(
            "{:.1} BPM · {}/{} initial meter",
            f64::from(preview.initial_tempo) / 1000.0,
            preview.initial_meter.beats,
            preview.initial_meter.denominator
        ));
        if let Some(midi) = &report.midi {
            ui.small(format!(
                "{} PPQ · {} MIDI channels",
                midi.ppq, midi.channel_count
            ));
            if midi.default_tempo || midi.default_meter {
                ui.small(match (midi.default_tempo, midi.default_meter) {
                    (true, true) => "Default tempo and meter used",
                    (true, false) => "Default tempo used",
                    _ => "Default meter used",
                });
            }
        }
        if !song.contributors.is_empty() {
            ui.collapsing("Contributors", |ui| {
                for contributor in &song.contributors {
                    ui.label(format!("{} · {}", contributor.name, contributor.role));
                }
            });
        }
        ui.separator();
        if preview.tracks.is_empty() {
            ui.label("This file contains no instrument tracks.");
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!(
                    "{} of {} tracks selected",
                    self.selected.len(),
                    preview.tracks.len()
                ));
                if ui.button("Select all tracks").clicked() {
                    self.selected = candidate.all_tracks();
                }
                if ui.button("Deselect all tracks").clicked() {
                    self.selected.clear();
                }
            });
            for (i, (track, info)) in song.tracks.iter().zip(&preview.tracks).enumerate() {
                ui.push_id(track.id, |ui| {
                    let mut included = self.selected.contains(&track.id);
                    if ui
                        .checkbox(
                            &mut included,
                            format!("{} · {}", track.name, track.instrument.name),
                        )
                        .changed()
                    {
                        if included {
                            self.selected.insert(track.id);
                        } else {
                            self.selected.remove(&track.id);
                        }
                    }
                    ui.collapsing("Track details", |ui| {
                        ui.small(format!(
                            "{} notes{}",
                            info.notes,
                            if info.percussion {
                                " · percussion"
                            } else {
                                ""
                            }
                        ));
                        if let Some(tuning) = &track.instrument.tuning {
                            let pitches = tuning
                                .open_strings()
                                .iter()
                                .map(ToString::to_string)
                                .collect::<Vec<_>>()
                                .join(" ");
                            ui.small(format!(
                                "{} strings · {pitches}",
                                tuning.open_strings().len()
                            ));
                        }
                        if let Some(source) = report.tracks.get(i) {
                            ui.small(format!("MIDI program {}", source.program));
                            if report.midi.is_some()
                                && let Some(channel) = source.source_id
                            {
                                ui.small(format!("MIDI channel {}", channel + 1));
                            }
                            if let Some(staff) = source.staff {
                                ui.small(format!("Source staff {}", staff + 1));
                            }
                            if source.capo != 0 {
                                ui.small(format!("Capo {}", source.capo));
                            }
                        }
                        if info.can_arrange {
                            ui.small(format!(
                                "{} pitches without guitar fingerings",
                                info.unresolved
                            ));
                        }
                    });
                });
            }
        }
        if self.guitar.is_some_and(|id| !self.selected.contains(&id)) {
            self.guitar = None;
        }
        if preview
            .tracks
            .iter()
            .any(|track| track.can_arrange && self.selected.contains(&track.id))
        {
            let label = self
                .guitar
                .and_then(|id| song.tracks.iter().find(|track| track.id == id))
                .map_or("Keep original view", |track| track.name.as_str());
            ComboBox::from_label("Guitar arrangement")
                .selected_text(label)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.guitar, None, "Keep original view");
                    for (track, info) in song.tracks.iter().zip(&preview.tracks) {
                        if info.can_arrange && self.selected.contains(&info.id) {
                            ui.selectable_value(
                                &mut self.guitar,
                                Some(info.id),
                                format!("Arrange {}", track.name),
                            );
                        }
                    }
                });
            if self.guitar.is_some() {
                self.tuning.show(ui);
                ui.small("Creates a pitch-preserving alternate. You can also arrange the track later in Practice.");
            }
        }
        ui.separator();
        if report.warnings.is_empty() {
            ui.label("No compatibility warnings.");
        } else {
            ui.label(format!(
                "{} compatibility warnings in the source",
                report.warnings.len()
            ));
            if let Some(warning) = report.warnings.first() {
                ui.small(&warning.message);
            }
        }
        ui.collapsing("Compatibility details", |ui| {
            if ui.button("Copy compatibility report").clicked() {
                ui.ctx().copy_text(candidate.compatibility_text());
            }
            if let Some(container) = report.container {
                ui.small(format!("Container · {container:?}"));
            }
            if report.skipped_files > 0 {
                ui.small(format!("{} embedded files skipped", report.skipped_files));
            }
            for warning in &report.warnings {
                ui.small(format!(
                    "{} · {} ({})",
                    warning_name(warning.kind),
                    warning.message,
                    warning.occurrences
                ));
                for location in &warning.examples {
                    ui.small(location);
                }
            }
        });
    }
}

fn warning_name(kind: WarningKind) -> &'static str {
    match kind {
        WarningKind::Extension => "Filename",
        WarningKind::Technique => "Unsupported technique",
        WarningKind::Timing => "Timing",
        WarningKind::Navigation => "Score navigation",
        WarningKind::Instrument => "Instrument",
        WarningKind::Fingering => "Unresolved fingering",
        WarningKind::Metadata => "Metadata",
        WarningKind::Reference => "Source reference",
        WarningKind::Assets => "Embedded files",
        WarningKind::Controller => "MIDI controller",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_routes_only_to_local_input_and_requires_confirmation() {
        let ctx = Context::default();
        let mut dialog = Dialog::default();
        let source = PathBuf::from("encoded-fixture.mid");
        let input = || egui::RawInput {
            dropped_files: vec![egui::DroppedFile {
                path: Some(source.clone()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let _ = ctx.run(input(), |ctx| dialog.accept_drop(ctx, None));
        assert!(dialog.open && dialog.source == SourceId::LocalMusic);
        assert_eq!(dialog.path.as_ref(), Some(&source));
        assert!(dialog.candidate.is_none() && !dialog.job.busy());
        dialog.open(None);
        dialog.source = SourceId::Songsterr;
        let _ = ctx.run(input(), |ctx| dialog.accept_drop(ctx, None));
        assert!(dialog.path.is_none() && !dialog.job.busy());
    }

    #[test]
    fn direct_url_input_is_inert_until_confirmation_and_blocks_unsafe_links() {
        let ctx = Context::default();
        let mut dialog = Dialog::default();
        dialog.open(None);
        dialog.source = SourceId::DirectMusicUrl;
        dialog.url = "https://scores.example.org/api/download?signature=secret".into();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(matches!(dialog.content(ui), Command::Wait));
            });
        });
        assert!(!dialog.job.busy());
        for url in [
            "https://www.songsterr.com/a/tab/some-score",
            "https://127.0.0.1/private?signature=secret",
        ] {
            dialog.url = url.into();
            dialog.download();
            assert!(!dialog.job.busy() && dialog.candidate.is_none());
            assert!(!dialog.error.is_empty() && !dialog.error.contains("secret"));
        }
        dialog.source = SourceId::Songsterr;
        dialog.url = "https://scores.example.org/file.mid".into();
        dialog.download();
        assert!(!dialog.job.busy());
        dialog.close();
        assert!(dialog.url.is_empty());
    }
}
