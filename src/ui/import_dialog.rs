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
    catalog::{ScoreRequest, guitar_pro_tabs},
    online::{self, DirectUrl, Progress, SourceMatch},
    providers::{SONGSTERR_LIVE_STATUS, songsterr_link},
    songsterr::BrowserMetadata,
    sources::{
        Availability, Input, MUSIC_EXTENSIONS, SONGSTERR_JSON_EXTENSIONS, SOURCES, SourceId,
    },
    workflow::{Candidate, Completed, Selection, Worker},
};
use rfd::FileDialog;
use uuid::Uuid;

use super::design;
use super::{projects::recent_label, tab::tuning::Settings};

#[derive(Default)]
pub(super) struct Dialog {
    open: bool,
    source: SourceId,
    path: Option<PathBuf>,
    metadata_path: Option<PathBuf>,
    metadata: Option<Arc<BrowserMetadata>>,
    url: String,
    arrangements: Vec<guitar_pro_tabs::Choice>,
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
    Metadata(Box<BrowserMetadata>),
    Arrangements(Vec<guitar_pro_tabs::Choice>),
    Prepared(Box<Completed>, bool),
}

#[cfg(test)]
mod retrieval_tests {
    use super::*;
    use fretforge::import::{
        catalog::{self, Coordinator, Cursor, Page, Provider, Query, ResultItem},
        providers::ImportAvailability,
        sources::{Capability, Provenance},
    };
    use std::{
        sync::atomic::{AtomicBool, AtomicUsize, Ordering},
        thread,
        time::Instant,
    };

    struct DownloadableFixture(Arc<AtomicUsize>);

    impl Provider for DownloadableFixture {
        fn id(&self) -> SourceId {
            SourceId::DirectMusicUrl
        }

        fn search(
            &self,
            _: &Query,
            _: Option<&Cursor>,
            _: &AtomicBool,
        ) -> Result<Page, catalog::Error> {
            let mut item = crate::ui::search::tests::item(self.id(), "original-midi-1");
            item.import = ImportAvailability::LiveScore;
            Ok(Page {
                items: vec![item],
                next: None,
            })
        }

        fn retrieval(&self) -> Option<Capability> {
            Some(Capability::DirectFileRetrieval)
        }

        fn retrieve(
            &self,
            entry: &ResultItem,
            cancelled: &AtomicBool,
            progress: &mut dyn FnMut(Progress),
        ) -> Result<Candidate, catalog::Error> {
            assert_eq!(entry.source_id, "original-midi-1");
            assert!(!cancelled.load(Ordering::Relaxed));
            self.0.fetch_add(1, Ordering::Relaxed);
            progress(Progress::Parsing);
            let bytes = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk\0\0\0\x0c\0\x90\x40\x64\x78\x80\x40\0\0\xff\x2f\0";
            Candidate::from_score_bytes(
                bytes,
                Provenance {
                    source: self.id(),
                    filename: Some("original.mid".into()),
                    origin: None,
                },
            )
            .map_err(|error| catalog::Error::Network(online::Error::Score(error)))
        }
    }

    #[test]
    fn completion_from_a_parked_session_is_discarded() {
        use crate::ui::{FretForge, projects::Document};
        use fretforge::{music::Song, project::Project};
        let mut app = FretForge::default();
        let a = app.insert_session(Document::new(Project::new(Song::blank())));
        let b = app.insert_session(Document::new(Project::new(Song::blank())));
        app.activate_session(a);
        app.import_dialog.open(None);
        let (send, release) = std::sync::mpsc::channel();
        app.import_dialog
            .job
            .start(move || {
                release.recv().unwrap();
                Ok(Outcome::Arrangements(Vec::new()))
            })
            .unwrap();
        app.activate_session(b);
        send.send(()).unwrap();
        app.import_dialog.open(None);
        let ctx = Context::default();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            assert!(app.import_dialog.update_job(&ctx).is_none());
            if !app.import_dialog.job.busy() {
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(app.import_dialog.candidate.is_none());
        assert!(app.import_dialog.arrangements.is_empty());
        assert!(app.import_dialog.error.is_empty());
        assert_eq!(app.session.id, Some(b));
    }

    #[test]
    fn selected_downloadable_fixture_opens_shared_preview_before_import()
    -> Result<(), Box<dyn std::error::Error>> {
        let calls = Arc::new(AtomicUsize::new(0));
        let mut catalog =
            Coordinator::with_providers([
                Arc::new(DownloadableFixture(Arc::clone(&calls))) as Arc<dyn Provider>
            ]);
        catalog.start(Query::default(), &[SourceId::DirectMusicUrl])?;
        let deadline = Instant::now() + Duration::from_secs(3);
        let batch = loop {
            if let Some(batch) = catalog.poll() {
                break batch;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        let page = batch.providers.into_iter().next().unwrap().result?;
        let request = catalog
            .score_request(&page.items[0])
            .ok_or("fixture score was unavailable")?;
        let mut dialog = Dialog::default();
        let ctx = Context::default();
        dialog.retrieve_score(request, None);
        while dialog.job.busy() {
            assert!(
                dialog.update_job(&ctx).is_none(),
                "retrieval replaced the preview"
            );
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(1));
        }
        let preview = dialog.candidate.as_ref().ok_or("no preview")?;
        assert_eq!(preview.format_name(), "Standard MIDI");
        assert_eq!(preview.preview.tracks[0].notes, 1);
        assert_eq!(dialog.selected, preview.all_tracks());
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        dialog.prepare();
        while dialog.job.busy() {
            if let Some(Action::Import(imported)) = dialog.update_job(&ctx) {
                assert!(imported.compatibility.contains("Standard MIDI"));
                return Ok(());
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(1));
        }
        Err("preview did not produce a confirmed import".into())
    }
}

pub(super) enum Action {
    Import(Box<Completed>),
    OpenNative,
    FindSongs,
}

#[derive(Clone, Copy, Default)]
enum Command {
    #[default]
    Wait,
    Browse,
    BrowseMetadata,
    RemoveMetadata,
    Inspect,
    Download,
    DownloadArrangement(usize),
    GuitarProTabs,
    Prepare,
    Import,
    Edit,
    Reset,
    Native,
    Local,
    Songsterr,
    CancelDownload,
    Cancel,
    FindSongs,
}

impl Dialog {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self, preferred: Option<&Settings>) {
        self.open_source(SourceId::LocalMusic, preferred);
    }

    pub fn open_source(&mut self, source: SourceId, preferred: Option<&Settings>) {
        self.close();
        self.open = true;
        self.source = source;
        self.tuning = preferred.cloned().unwrap_or_default();
    }

    pub fn retrieve_score(&mut self, request: ScoreRequest, preferred: Option<&Settings>) {
        self.open_source(request.provider(), preferred);
        self.start_download(move |cancelled, progress| {
            request
                .retrieve(cancelled, progress)
                .map_err(|error| error.to_string())
        });
    }

    pub(super) fn close(&mut self) {
        self.job.cancel();
        self.open = false;
        self.path = None;
        self.metadata_path = None;
        self.metadata = None;
        self.url.clear();
        self.arrangements.clear();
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
        if !matches!(self.source, SourceId::LocalMusic | SourceId::Songsterr) || self.job.busy() {
            return;
        }
        match dropped {
            Ok(path) => {
                let json = path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
                if self.source == SourceId::Songsterr && !json {
                    return;
                }
                self.clear_preview();
                if json {
                    self.source = SourceId::Songsterr;
                }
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
                let mut picker = FileDialog::new().set_parent(frame);
                picker = if self.source == SourceId::Songsterr {
                    picker
                        .set_title("Choose Songsterr JSON")
                        .add_filter("Songsterr JSON files", SONGSTERR_JSON_EXTENSIONS)
                } else {
                    picker
                        .set_title("Choose Music File")
                        .add_filter("Supported music files", MUSIC_EXTENSIONS)
                };
                if let Some(directory) = self.path.as_ref().and_then(|path| path.parent()) {
                    picker = picker.set_directory(directory);
                }
                if let Some(path) = picker.pick_file() {
                    self.clear_preview();
                    self.path = Some(path);
                }
            }
            Command::BrowseMetadata => {
                let picker = FileDialog::new()
                    .set_parent(frame)
                    .set_title("Choose Songsterr Browser Metadata")
                    .add_filter("Songsterr metadata JSON", SONGSTERR_JSON_EXTENSIONS);
                if let Some(path) = picker.pick_file() {
                    self.inspect_metadata(path);
                }
            }
            Command::RemoveMetadata => {
                self.metadata_path = None;
                self.metadata = None;
                self.clear_preview();
            }
            Command::Inspect => self.inspect(),
            Command::Download => self.download(),
            Command::DownloadArrangement(index) => {
                if let Some(choice) = self.arrangements.get(index) {
                    self.download_guitar_pro_tabs(choice.arrangement.clone());
                }
            }
            Command::GuitarProTabs => {
                self.source = SourceId::GuitarProTabs;
                self.error.clear();
            }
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
            Command::FindSongs => {
                self.close();
                return Some(Action::FindSongs);
            }
            Command::Local => {
                self.source = SourceId::LocalMusic;
                self.path = None;
                self.metadata_path = None;
                self.metadata = None;
                self.error.clear();
                self.url.clear();
            }
            Command::Songsterr => {
                self.source = SourceId::Songsterr;
                self.path = None;
                self.error.clear();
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
                Ok(Ok(Outcome::Metadata(metadata))) => self.metadata = Some(Arc::from(metadata)),
                Ok(Ok(Outcome::Arrangements(choices))) => self.arrangements = choices,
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
        if self.source == SourceId::GuitarProTabs {
            self.error.clear();
            match guitar_pro_tabs::recognize(&self.url) {
                Ok(guitar_pro_tabs::Link::Arrangement(arrangement)) => {
                    self.download_guitar_pro_tabs(arrangement)
                }
                Ok(link) => {
                    self.arrangements.clear();
                    match self.job.start_cancellable(move |cancelled| {
                        guitar_pro_tabs::versions(link, cancelled)
                            .map(Outcome::Arrangements)
                            .map_err(|error| error.to_string())
                    }) {
                        Ok(()) => self.download = Some(Arc::new(Mutex::new(Progress::Connecting))),
                        Err(error) => self.error = error.to_string(),
                    }
                }
                Err(error) => self.error = error.to_string(),
            }
            return;
        }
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
        self.start_download(move |cancelled, progress| {
            online::retrieve(address, cancelled, progress).map_err(|error| error.to_string())
        });
    }

    fn download_guitar_pro_tabs(&mut self, arrangement: guitar_pro_tabs::Arrangement) {
        self.error.clear();
        self.start_download(move |cancelled, progress| {
            guitar_pro_tabs::retrieve(arrangement, cancelled, progress)
                .map_err(|error| error.to_string())
        });
    }

    fn start_download(
        &mut self,
        retrieve: impl FnOnce(
            &std::sync::atomic::AtomicBool,
            &mut dyn FnMut(Progress),
        ) -> Result<Candidate, String>
        + Send
        + 'static,
    ) {
        let progress = Arc::new(Mutex::new(Progress::Connecting));
        let updates = Arc::clone(&progress);
        match self.job.start_cancellable(move |cancelled| {
            retrieve(cancelled, &mut |update| {
                if let Ok(mut progress) = updates.lock() {
                    *progress = update;
                }
            })
            .map(|candidate| Outcome::Read(Box::new(candidate)))
        }) {
            Ok(()) => self.download = Some(progress),
            Err(error) => self.error = error.to_string(),
        }
    }

    fn inspect_metadata(&mut self, path: PathBuf) {
        self.clear_preview();
        self.metadata = None;
        self.metadata_path = Some(path.clone());
        if let Err(error) = self.job.start(move || {
            BrowserMetadata::from_file(&path)
                .map(|metadata| Outcome::Metadata(Box::new(metadata)))
                .map_err(|error| error.to_string())
        }) {
            self.error = error.to_string();
        }
    }

    fn can_inspect(&self) -> bool {
        self.path.is_some()
            && (self.source != SourceId::Songsterr
                || self.metadata_path.is_none()
                || self.metadata.is_some())
    }

    fn inspect(&mut self) {
        if !self.can_inspect() || !matches!(self.source, SourceId::Songsterr | SourceId::LocalMusic)
        {
            return;
        }
        if let Some(path) = self.path.clone() {
            let source = self.source;
            let metadata = self.metadata.clone();
            self.error.clear();
            if let Err(error) = self.job.start(move || {
                let result = if source == SourceId::Songsterr {
                    Candidate::from_songsterr_file_with_metadata(&path, metadata.as_deref())
                } else {
                    Candidate::from_local(&path)
                };
                result
                    .map(|candidate| Outcome::Read(Box::new(candidate)))
                    .map_err(|error| error.to_string())
            }) {
                self.error = error.to_string();
            }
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
                ui.label(format!("{} ready", design::count(prepared.project.song.tracks.len(), "track")));
                    if let Some((_, report)) = &prepared.guitar {
                        ui.label(format!("{} assigned · {} unresolved", design::count(report.assigned, "note"), report.unresolved));
                        if report.incompatible_passages + report.articulation_conflicts > 0 {
                            ui.label(format!("{} · {} to review", design::count(report.incompatible_passages, "conflicting onset"), design::count(report.articulation_conflicts, "technique link")));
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
                let choose_another = if matches!(
                    self.source.capability().input,
                    Input::File | Input::FileAndUrl
                ) {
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
            } else if ui.button("Find Songs Online").clicked() {
                command = Command::FindSongs;
            } else if matches!(
                self.source.capability().input,
                Input::File | Input::FileAndUrl
            ) && self.source.capability().availability == Availability::Available
                && ui
                    .add_enabled(self.can_inspect(), egui::Button::new("Continue to preview"))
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
                    design::busy(ui);
                    ui.label("Connecting to the score server…");
                }
                Progress::Downloading { received, total } => {
                    let label = format!("Downloaded {:.1} KiB", received as f64 / 1024.0);
                    if let Some(total) = total.filter(|total| *total > 0) {
                        ui.add(egui::ProgressBar::new(received as f32 / total as f32).text(label));
                    } else {
                        design::busy(ui);
                        ui.label(label);
                    }
                }
                Progress::Parsing => {
                    design::busy(ui);
                    ui.label("Validating the downloaded score…");
                }
            }
            return;
        }
        ui.horizontal(|ui| {
            design::busy(ui);
            ui.label(if self.job.draining() {
                "Finishing the cancelled job…"
            } else if self.candidate.is_some() {
                "Validating the selected tracks…"
            } else if self.metadata_path.is_some() && self.metadata.is_none() {
                "Validating browser metadata…"
            } else if self.source == SourceId::Songsterr {
                "Validating Songsterr JSON and converting notation…"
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
                    crate::ui::design::option(ui, &mut self.source, source.id, label);
                }
            });
        if previous != self.source {
            self.error.clear();
            self.path = None;
            self.metadata_path = None;
            self.metadata = None;
            self.url.clear();
            self.arrangements.clear();
        }
        ui.label(self.source.capability().limits);
        match self.source.capability().availability {
            Availability::Available if self.source == SourceId::DirectMusicUrl => {
                self.url_input(ui)
            }
            Availability::Available if self.source == SourceId::GuitarProTabs => {
                self.guitar_pro_tabs_input(ui)
            }
            Availability::Available if self.source == SourceId::Songsterr => {
                self.songsterr_input(ui)
            }
            Availability::Available => self.file_input(
                ui,
                "Browse music files…",
                "Or drop a music file into this window.",
            ),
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

    fn file_input(&self, ui: &mut Ui, button: &str, hint: &str) -> Command {
        ui.horizontal_wrapped(|ui| {
            let clicked = ui.button(button).clicked();
            if let Some(path) = &self.path {
                ui.label(recent_label(path))
                    .on_hover_text(path.display().to_string());
            } else {
                ui.label(hint);
            }
            if clicked {
                Command::Browse
            } else {
                Command::Wait
            }
        })
        .inner
    }

    fn songsterr_input(&mut self, ui: &mut Ui) -> Command {
        let mut command = self.file_input(
            ui,
            "Browse Songsterr JSON…",
            "Or drop a .json file into this window.",
        );
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Browse browser metadata…")
                .on_hover_text(
                    "Choose decoded Songsterr metadata JSON to pair with the selected local score.",
                )
                .clicked()
            {
                command = Command::BrowseMetadata;
            }
            if let Some(path) = &self.metadata_path {
                ui.label(recent_label(path));
                if ui.button("Remove metadata").clicked() {
                    command = Command::RemoveMetadata;
                }
            }
        });
        if let Some(metadata) = &self.metadata {
            let (song, revision) = metadata.identity();
            if let Some(title) = metadata.title() {
                ui.strong(title);
            }
            ui.small(format!(
                "Metadata · song {song} · revision {revision} · {}",
                design::count(metadata.track_count(), "track")
            ));
        }
        ui.separator();
        let label = ui.label("Songsterr song URL");
        ui.add(
            egui::TextEdit::singleline(&mut self.url)
                .desired_width(f32::INFINITY)
                .char_limit(8192)
                .hint_text("https://www.songsterr.com/…"),
        )
        .labelled_by(label.id);
        if !self.url.trim().is_empty() {
            match songsterr_link(&self.url) {
                Ok(link) => {
                    ui.horizontal_wrapped(|ui| {
                        ui.small(format!("Songsterr song {}", link.song_id));
                        if let Some(track) = link.track_index {
                            ui.small(format!("Track {}", u64::from(track) + 1));
                        }
                        if let Some(revision) = link.revision_id {
                            ui.small(format!("Revision {revision}"));
                        }
                    });
                }
                Err(error) => {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
            }
        }
        ui.label(SONGSTERR_LIVE_STATUS);
        if ui.button("Use a local Guitar Pro or MIDI file").clicked() {
            Command::Local
        } else {
            command
        }
    }

    fn guitar_pro_tabs_input(&mut self, ui: &mut Ui) -> Command {
        let label = ui.label("Song or tab page URL");
        if ui
            .add(
                egui::TextEdit::singleline(&mut self.url)
                    .desired_width(f32::INFINITY)
                    .char_limit(2048)
                    .hint_text("https://guitarprotabs.org/"),
            )
            .labelled_by(label.id)
            .changed()
        {
            self.arrangements.clear();
            self.error.clear();
        }
        let recognized = guitar_pro_tabs::recognize(&self.url);
        let label = match recognized {
            Ok(guitar_pro_tabs::Link::Song(_)) => "Find arrangements",
            _ => "Check download and preview",
        };
        if self.arrangements.is_empty() {
            if !self.url.is_empty() && recognized.is_err() {
                ui.small("Paste a public GuitarProTabs.org song or individual tab page.");
            }
            if ui
                .add_enabled(recognized.is_ok(), egui::Button::new(label))
                .on_hover_text("Connect to GuitarProTabs.org only when selected.")
                .clicked()
            {
                return Command::Download;
            }
        } else {
            ui.label("Select an arrangement to check its download");
            for (index, choice) in self.arrangements.iter().enumerate() {
                if ui.button(&choice.label).clicked() {
                    return Command::DownloadArrangement(index);
                }
            }
        }
        if ui.button("Use a local music file").clicked() {
            Command::Local
        } else {
            Command::Wait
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
        if matches!(identified, Ok(SourceMatch::Provider(SourceId::Songsterr))) {
            ui.label(SONGSTERR_LIVE_STATUS);
            return if ui.button("Use Songsterr JSON").clicked() {
                Command::Songsterr
            } else {
                Command::Wait
            };
        }
        if matches!(
            identified,
            Ok(SourceMatch::Provider(SourceId::GuitarProTabs))
        ) && guitar_pro_tabs::recognize(&self.url).is_ok()
        {
            ui.label("Use the GuitarProTabs.org source to inspect this page.");
            return if ui.button("Use GuitarProTabs.org").clicked() {
                Command::GuitarProTabs
            } else {
                Command::Wait
            };
        }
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
        if let Some(provider) = &report.provider {
            if let Some(source_id) = &provider.source_id {
                ui.small(format!(
                    "{} song {source_id}",
                    provider.provider.capability().name
                ));
            }
            if let Some(revision) = &provider.revision {
                ui.small(format!("Revision {revision}"));
            }
            ui.small(candidate.recording_status());
        }
        if let Some(version) = &report.version {
            ui.small(format!("Source version · {version}"));
        }
        let seconds = preview.seconds.max(0.0).round() as u64;
        ui.label(format!(
            "{} · {} · {}:{:02}{}",
            design::count(preview.tracks.len(), "track"),
            design::count(report.measures, "measure"),
            seconds / 60,
            seconds % 60,
            if preview.written_duration {
                " written duration"
            } else {
                " authored duration"
            }
        ));
        if preview.unresolved_navigation {
            ui.small("Duration may differ from the source playback because some navigation is unsupported.");
        }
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
                    "{} of {} selected",
                    self.selected.len(),
                    design::count(preview.tracks.len(), "track")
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
                    if crate::ui::design::flat(ui.checkbox(
                        &mut included,
                        format!("{} · {}", track.name, track.instrument.name),
                    ))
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
                            "{}{}",
                            design::count(info.notes, "note"),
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
                                "{} · {pitches}",
                                design::count(tuning.open_strings().len(), "string")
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
                        if info.can_arrange && info.unresolved > 0 {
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
                    crate::ui::design::option(ui, &mut self.guitar, None, "Keep original view");
                    for (track, info) in song.tracks.iter().zip(&preview.tracks) {
                        if info.can_arrange && self.selected.contains(&info.id) {
                            crate::ui::design::option(
                                ui,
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
    use std::{thread, time::Instant};

    const SONGSTERR_SCORE: &[u8] =
        include_bytes!("../../tests/fixtures/lantern-circuit.songsterr.json");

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

    #[test]
    fn songsterr_drop_previews_on_the_worker_and_imports_selected_tracks() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("local-revision.json");
        std::fs::write(&path, SONGSTERR_SCORE).unwrap();
        let mut dialog = Dialog::default();
        let input = egui::RawInput {
            dropped_files: vec![egui::DroppedFile {
                path: Some(path.clone()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| dialog.accept_drop(ctx, None));
        assert_eq!(dialog.source, SourceId::Songsterr);
        assert_eq!(dialog.path.as_ref(), Some(&path));
        assert!(!dialog.job.busy());
        dialog.inspect();
        assert!(dialog.job.busy());
        assert!(finish_job(&mut dialog, &ctx).is_none());
        let candidate = dialog.candidate.as_ref().unwrap();
        assert_eq!(candidate.project().song.title, "Lantern Circuit");
        assert_eq!(dialog.selected.len(), 6);
        let seven = candidate.preview.tracks[1].id;
        dialog.selected.retain(|id| *id == seven);
        dialog.prepare();
        let Some(Action::Import(completed)) = finish_job(&mut dialog, &ctx) else {
            panic!("expected an import action after explicit confirmation");
        };
        assert_eq!(completed.project.song.tracks.len(), 1);
        assert_eq!(completed.initial_track, seven);
        let instrument = &completed.project.song.tracks[0].instrument;
        assert_eq!(instrument.tuning.as_ref().unwrap().open_strings().len(), 7);
        assert_eq!(completed.project.recordings.len(), 1);
        assert!(completed.project.recordings[0].markers.is_empty());
        assert!(completed.compatibility.contains("Songsterr JSON"));
        assert_eq!(std::fs::read(&path).unwrap(), SONGSTERR_SCORE);
        assert!(!dialog.open);
    }

    #[test]
    fn songsterr_failure_and_cancellation_leave_no_candidate_or_import_action() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("local-revision.json");
        std::fs::write(&path, br#"{"revisions":[]}"#).unwrap();
        let mut dialog = Dialog::default();
        dialog.open(None);
        dialog.source = SourceId::Songsterr;
        dialog.path = Some(path.clone());
        dialog.inspect();
        assert!(finish_job(&mut dialog, &ctx).is_none());
        assert!(dialog.error.starts_with("Invalid Songsterr JSON"));
        assert!(dialog.error.contains("no track revisions"));
        assert!(dialog.candidate.is_none());

        std::fs::write(path, SONGSTERR_SCORE).unwrap();
        dialog.inspect();
        dialog.close();
        assert!(finish_job(&mut dialog, &ctx).is_none());
        assert!(!dialog.open && dialog.candidate.is_none());
    }

    #[test]
    fn songsterr_sidecar_requires_an_explicit_score_and_uses_shared_preview() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let metadata = dir.path().join("browser-metadata.json");
        let score = dir.path().join("local-revision.json");
        std::fs::write(&metadata, "<html>Blocked</html>").unwrap();
        std::fs::write(&score, SONGSTERR_SCORE).unwrap();
        let mut dialog = Dialog::default();
        dialog.open_source(SourceId::Songsterr, None);
        dialog.inspect_metadata(metadata.clone());
        assert!(finish_job(&mut dialog, &ctx).is_none());
        assert!(dialog.error.contains("Expected browser metadata JSON"));
        dialog.path = Some(score.clone());
        dialog.inspect();
        assert!(!dialog.job.busy() && dialog.candidate.is_none());

        std::fs::write(
            &metadata,
            include_bytes!("../../tests/fixtures/lantern-circuit-browser-metadata.json"),
        )
        .unwrap();
        dialog.path = None;
        dialog.inspect_metadata(metadata);
        assert!(finish_job(&mut dialog, &ctx).is_none());
        assert!(!dialog.can_inspect() && dialog.candidate.is_none());
        dialog.path = Some(score);
        dialog.inspect();
        assert!(finish_job(&mut dialog, &ctx).is_none());
        assert_eq!(
            dialog.candidate.as_ref().unwrap().format_name(),
            "Songsterr JSON"
        );
        assert_eq!(dialog.selected.len(), 6);
        dialog.close();
        assert!(dialog.candidate.is_none() && dialog.metadata.is_none());
    }

    fn finish_job(dialog: &mut Dialog, ctx: &Context) -> Option<Action> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while dialog.job.busy() {
            let action = dialog.update_job(ctx);
            if action.is_some() {
                return action;
            }
            assert!(
                Instant::now() < deadline,
                "import worker failed to complete"
            );
            thread::sleep(Duration::from_millis(1));
        }
        None
    }
}
