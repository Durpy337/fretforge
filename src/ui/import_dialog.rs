//! Source selection, preview and confirmation for the bounded import workflow.
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use eframe::egui::{self, Align, Context, Frame, Id, Layout, ScrollArea, Stroke, Ui, vec2};
use fretforge::import::{
    Report, WarningKind,
    catalog::{ScoreRequest, guitar_pro_tabs},
    online::{self, DirectUrl, Progress, SourceMatch},
    sources::{Availability, Input, MUSIC_EXTENSIONS, SOURCES, SourceId},
    workflow::{Candidate, Completed, Selection, TrackPreview, Worker},
};
use fretforge::{
    arrangement,
    music::{InstrumentPreset, Tuning},
};
use rfd::FileDialog;
use uuid::Uuid;

use super::design::{self, Action as Kind, Icon, Mark, Palette, Type, spacing};
use super::{projects::recent_label, tab::tuning::Settings};

#[derive(Default)]
pub(super) struct Dialog {
    open: bool,
    source: SourceId,
    path: Option<PathBuf>,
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
        let response = egui::Modal::new(Id::new("unified_score_import"))
            .frame(Frame::popup(&context.style()).inner_margin(spacing::LARGE))
            .show(context, |ui| self.content(ui));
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

    fn can_inspect(&self) -> bool {
        self.path.is_some()
    }

    fn inspect(&mut self) {
        if !self.can_inspect() || self.source != SourceId::LocalMusic {
            return;
        }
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
        let mut command = Command::Wait;
        ui.horizontal(|ui| {
            ui.label(Type::Dialog.text("Import Song"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let close = design::icon_button(
                    ui,
                    Icon::Close,
                    "Close import",
                    "Close without importing",
                    spacing::CONTROL,
                    None,
                );
                if close.clicked() {
                    command = Command::Cancel;
                }
            });
        });
        ui.separator();
        ScrollArea::vertical()
            .max_height((region.height() - 200.0).max(130.0))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let inner = if self.job.busy() {
                    self.show_progress(ui);
                    Command::Wait
                } else if let Some(prepared) = &self.prepared {
                    conversion(ui, prepared);
                    Command::Wait
                } else if let Some(candidate) = self.candidate.clone() {
                    self.preview(ui, &candidate);
                    Command::Wait
                } else {
                    self.select_source(ui)
                };
                if !matches!(inner, Command::Wait) {
                    command = inner;
                }
            });
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
        ui.separator();
        let chosen = self.footer(ui);
        if matches!(chosen, Command::Wait) {
            command
        } else {
            chosen
        }
    }

    /// Going back is on the left. Leaving and going on are on the right.
    fn footer(&self, ui: &mut Ui) -> Command {
        let mut back = None;
        let mut next = None;
        if self.job.busy() {
            if self.download.is_some() && !self.job.draining() {
                back = Some(("Cancel download", Command::CancelDownload));
            }
        } else if let Some(prepared) = &self.prepared {
            back = Some(("Edit selection", Command::Edit));
            let tracks = design::count(prepared.project.song.tracks.len(), "track");
            next = Some((format!("Import {tracks}"), Command::Import, true));
        } else if self.candidate.is_some() {
            let label = if matches!(self.source.capability().input, Input::File) {
                "Choose another file"
            } else {
                "Choose another source"
            };
            back = Some((label, Command::Reset));
            let label = if self.guitar.is_some() {
                "Preview guitar conversion".into()
            } else if self.selected.is_empty() {
                "Import tracks".into()
            } else {
                format!("Import {}", design::count(self.selected.len(), "track"))
            };
            next = Some((label, Command::Prepare, !self.selected.is_empty()));
        } else {
            back = Some(("Find Songs Online", Command::FindSongs));
            if self.source == SourceId::LocalMusic {
                next = Some((
                    "Continue to preview".into(),
                    Command::Inspect,
                    self.can_inspect(),
                ));
            }
        }
        let gap = ui.spacing().item_spacing.x;
        let roomy = ui.available_width() >= 480.0;
        let mut command = Command::Wait;
        ui.horizontal_wrapped(|ui| {
            let (back_width, cancel_width, next_width) = if roomy {
                (160.0, 96.0, 190.0)
            } else {
                let width = ui.available_width();
                (width, width, width)
            };
            let start = ui.cursor().left();
            let total = ui.available_width();
            if let Some((label, action)) = back
                && design::action_sized(ui, label, Kind::Secondary, back_width).clicked()
            {
                command = action;
            }
            if roomy {
                let used = ui.cursor().left() - start;
                let right = cancel_width + next.as_ref().map_or(0.0, |_| next_width + gap);
                ui.add_space((total - used - right).max(0.0));
            }
            if design::action_sized(ui, "Cancel", Kind::Secondary, cancel_width).clicked() {
                command = Command::Cancel;
            }
            if let Some((label, action, enabled)) = next {
                ui.add_enabled_ui(enabled, |ui| {
                    if design::action_sized(ui, label, Kind::Primary, next_width).clicked() {
                        command = action;
                    }
                });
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
            } else {
                "Reading and validating the score…"
            });
        });
    }

    fn select_source(&mut self, ui: &mut Ui) -> Command {
        let previous = self.source;
        design::section(ui, Mark::None, "Import from", "", |ui| {
            ui.spacing_mut().item_spacing.y = spacing::XS;
            // Websites that are only planned are not offered.
            for source in SOURCES {
                let detail = match source.id {
                    SourceId::LocalMusic => "Guitar Pro or MIDI",
                    SourceId::NativeProject => ".ffsong",
                    SourceId::DirectMusicUrl => "Web address of a file",
                    SourceId::GuitarProTabs => "Web address of a tab",
                    _ => continue,
                };
                let chosen = self.source == source.id;
                if design::list_row(ui, chosen, source.name, detail, source.name).clicked() {
                    self.source = source.id;
                }
            }
        });
        if previous != self.source {
            self.error.clear();
            self.path = None;
            self.url.clear();
            self.arrangements.clear();
        }
        let source = self.source.capability();
        design::section(ui, Mark::None, source.name, "", |ui| {
            ui.label(
                Type::Secondary
                    .text(source.limits)
                    .color(Palette::of(ui).secondary),
            );
            match source.availability {
                Availability::Available if self.source == SourceId::DirectMusicUrl => {
                    self.url_input(ui)
                }
                Availability::Available if self.source == SourceId::GuitarProTabs => {
                    self.guitar_pro_tabs_input(ui)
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
                Availability::Planned => Command::Wait,
            }
        })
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

    fn guitar_pro_tabs_input(&mut self, ui: &mut Ui) -> Command {
        let label = ui.label("Song or tab page URL");
        if ui
            .add(
                design::text_field(&mut self.url)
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
            let action = |ui: &mut Ui| design::action(ui, label, Kind::Primary);
            if ui
                .add_enabled_ui(recognized.is_ok(), action)
                .inner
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
                design::text_field(&mut self.url)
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
        let action = |ui: &mut Ui| design::action(ui, "Download to preview", Kind::Primary);
        if ui
            .add_enabled_ui(!self.url.trim().is_empty(), action)
            .inner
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
        let quiet = Palette::of(ui).secondary;
        ui.label(Type::Dialog.text(&song.title));
        if !song.artist.is_empty() {
            ui.label(Type::Body.text(&song.artist).color(quiet));
        }
        ui.add_space(spacing::SMALL);
        let seconds = preview.seconds.max(0.0).round() as u64;
        ui.horizontal_wrapped(|ui| {
            design::chip(ui, design::count(preview.tracks.len(), "track"));
            design::chip(ui, design::count(report.measures, "measure"));
            design::chip(ui, format!("{}:{:02}", seconds / 60, seconds % 60)).on_hover_text(
                if preview.written_duration {
                    "Length as written"
                } else {
                    "Length given by the file"
                },
            );
            design::chip(ui, tempo(preview.initial_tempo)).on_hover_text("Starting tempo");
            let meter = &preview.initial_meter;
            design::chip(ui, format!("{}/{}", meter.beats, meter.denominator))
                .on_hover_text("Starting time signature");
            design::chip(ui, candidate.format_name());
        });
        if preview.unresolved_navigation {
            ui.label(
                Type::Secondary
                    .text("The length may differ, because some repeats or jumps are not supported.")
                    .color(quiet),
            );
        }
        ui.add_space(spacing::DEFAULT);
        if preview.tracks.is_empty() {
            ui.label("This file contains no instrument tracks.");
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.label(Type::Section.text("Tracks to import"));
                ui.label(
                    Type::Body
                        .text(format!(
                            "{} of {}",
                            self.selected.len(),
                            preview.tracks.len()
                        ))
                        .color(quiet),
                );
                if design::action(ui, "Select all", Kind::Ghost).clicked() {
                    self.selected = candidate.all_tracks();
                }
                if design::action(ui, "Select none", Kind::Ghost).clicked() {
                    self.selected.clear();
                }
            });
            for (i, (track, info)) in song.tracks.iter().zip(&preview.tracks).enumerate() {
                ui.push_id(track.id, |ui| self.track_card(ui, report, i, track, info));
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
            ui.add_space(spacing::SMALL);
            design::section(ui, Mark::None, "Guitar arrangement", "", |ui| {
                let label = self
                    .guitar
                    .and_then(|id| song.tracks.iter().find(|track| track.id == id))
                    .map_or("Keep original view", |track| track.name.as_str());
                design::combo(ui, "Arrange for guitar", label, |ui| {
                    design::option(ui, &mut self.guitar, None, "Keep original view");
                    for (track, info) in song.tracks.iter().zip(&preview.tracks) {
                        if info.can_arrange && self.selected.contains(&info.id) {
                            design::option(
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
                    ui.label(
                        Type::Secondary
                            .text(
                                "Adds a guitar version with the same pitches. You can also \
                                 arrange the track later in Practice.",
                            )
                            .color(quiet),
                    );
                }
            });
        }
        ui.add_space(spacing::SMALL);
        file_details(ui, candidate);
        warnings(ui, report);
    }

    fn track_card(
        &mut self,
        ui: &mut Ui,
        report: &Report,
        index: usize,
        track: &fretforge::music::Track,
        info: &TrackPreview,
    ) {
        let p = Palette::of(ui);
        let mut included = self.selected.contains(&track.id);
        let id = ui.make_persistent_id("track details");
        let mut details =
            egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
        let edge = if included {
            p.outline
        } else {
            p.subtle_divider
        };
        Frame::new()
            .fill(p.card)
            .stroke(Stroke::new(spacing::BORDER, edge))
            .corner_radius(spacing::CONTROL_RADIUS)
            .inner_margin(egui::Margin::symmetric(
                spacing::MEDIUM as i8,
                spacing::COMPACT as i8,
            ))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    // The button on the right keeps its room however long the name is.
                    let room = ui.available_width() - spacing::CONTROL - spacing::DEFAULT;
                    ui.allocate_ui_with_layout(
                        vec2(room, spacing::CONTROL),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(room);
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.spacing_mut().interact_size.y = 20.0;
                            if design::checkbox(ui, &mut included, &track.name).changed() {
                                if included {
                                    self.selected.insert(track.id);
                                } else {
                                    self.selected.remove(&track.id);
                                }
                            }
                            ui.horizontal(|ui| {
                                let mark = ui.spacing().icon_width + ui.spacing().icon_spacing;
                                ui.add_space(mark - ui.spacing().item_spacing.x);
                                let text = Type::Secondary
                                    .text(track_summary(track, info))
                                    .color(p.secondary);
                                ui.add(egui::Label::new(text).truncate().selectable(false));
                            });
                        },
                    );
                    let open = details.is_open();
                    let icon = if open { Icon::Collapse } else { Icon::Expand };
                    let name = format!("Details of {}", track.name);
                    let width = spacing::CONTROL;
                    if design::icon_button(ui, icon, &name, "Track details", width, Some(open))
                        .clicked()
                    {
                        details.toggle(ui);
                    }
                });
                details.show_body_unindented(ui, |ui| {
                    ui.add_space(spacing::SMALL);
                    track_facts(ui, report, index, track, info);
                });
            });
        details.store(ui.ctx());
    }
}

/// The result of a guitar conversion, shown before it is imported.
fn conversion(ui: &mut Ui, prepared: &Completed) {
    let quiet = Palette::of(ui).secondary;
    ui.label(Type::Dialog.text(&prepared.project.song.title));
    ui.add_space(spacing::SMALL);
    ui.horizontal_wrapped(|ui| {
        let tracks = design::count(prepared.project.song.tracks.len(), "track");
        design::chip(ui, format!("{tracks} ready"));
        if let Some((_, report)) = &prepared.guitar {
            let notes = design::count(report.assigned, "note");
            design::chip(ui, format!("{notes} assigned"));
            design::chip(ui, format!("{} unresolved", report.unresolved));
        }
    });
    let Some((_, report)) = &prepared.guitar else {
        return;
    };
    ui.add_space(spacing::SMALL);
    if report.incompatible_passages + report.articulation_conflicts > 0 {
        ui.label(format!(
            "{} · {} to review",
            design::count(report.incompatible_passages, "conflicting onset"),
            design::count(report.articulation_conflicts, "technique link")
        ));
    }
    if !report.problem_measures.is_empty() {
        let measures = report
            .problem_measures
            .iter()
            .take(16)
            .map(|i| (i + 1).to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let more = if report.problem_measures.len() > 16 {
            ", …"
        } else {
            ""
        };
        ui.label(format!("Review measures {measures}{more}"));
    }
    ui.label(
        Type::Secondary
            .text(
                "Unresolved pitches remain audible. The original instrument and timing are \
                 preserved.",
            )
            .color(quiet),
    );
}

/// Writes a tempo without needless decimals, such as 120 BPM or 92.5 BPM.
pub(super) fn tempo(milli_bpm: u32) -> String {
    let tenths = (milli_bpm + 50) / 100;
    if tenths.is_multiple_of(10) {
        format!("{} BPM", tenths / 10)
    } else {
        format!("{}.{} BPM", tenths / 10, tenths % 10)
    }
}

/// The name of a common tuning, or its pitches from the lowest string.
pub(super) fn tuning_name(tuning: &Tuning) -> String {
    let open = tuning.open_strings();
    InstrumentPreset::ALL
        .into_iter()
        .flat_map(|profile| {
            arrangement::presets(profile)
                .iter()
                .map(move |preset| (profile, preset))
        })
        .find(|(profile, preset)| preset.tuning(*profile).open_strings() == open)
        .map_or_else(|| pitches(tuning), |(_, preset)| preset.name.into())
}

fn pitches(tuning: &Tuning) -> String {
    tuning
        .open_strings()
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}

fn track_summary(track: &fretforge::music::Track, info: &TrackPreview) -> String {
    let instrument = &track.instrument;
    let mut parts = Vec::new();
    if instrument.name != track.name {
        parts.push(instrument.name.clone());
    }
    if info.percussion {
        parts.push("Percussion".into());
    } else if let Some(tuning) = &instrument.tuning {
        parts.push(design::count(tuning.open_strings().len(), "string"));
        parts.push(tuning_name(tuning));
    }
    if parts.is_empty() {
        parts.push(design::count(info.notes, "note"));
    }
    parts.join(" · ")
}

fn track_facts(
    ui: &mut Ui,
    report: &Report,
    index: usize,
    track: &fretforge::music::Track,
    info: &TrackPreview,
) {
    design::fact(ui, "Notes", &info.notes.to_string());
    if let Some(tuning) = &track.instrument.tuning {
        design::fact(ui, "Open strings", &pitches(tuning));
    }
    if let Some(source) = report.tracks.get(index) {
        if source.capo != 0 {
            design::fact(ui, "Capo", &source.capo.to_string());
        }
        design::fact(ui, "MIDI program", &source.program.to_string());
        if report.midi.is_some()
            && let Some(channel) = source.source_id
        {
            design::fact(ui, "MIDI channel", &(channel + 1).to_string());
        }
        if let Some(staff) = source.staff {
            design::fact(ui, "Source staff", &(staff + 1).to_string());
        }
    }
    if info.can_arrange && info.unresolved > 0 {
        design::fact(
            ui,
            "Pitches without guitar fingerings",
            &info.unresolved.to_string(),
        );
    }
}

/// Where the file came from and who made it.
fn file_details(ui: &mut Ui, candidate: &Candidate) {
    let song = &candidate.project().song;
    let report = candidate.report();
    let title = if song.contributors.is_empty() {
        "File details"
    } else {
        "File details and contributors"
    };
    egui::CollapsingHeader::new(Type::Body.text(title))
        .id_salt("file details")
        .show(ui, |ui| {
            if let Some(name) = &candidate.provenance.filename {
                design::fact(ui, "File", name);
            }
            if let Some(origin) = &candidate.provenance.origin {
                design::fact(ui, "Source", candidate.provenance.source.capability().name);
                ui.label(
                    Type::Secondary
                        .text(origin)
                        .color(Palette::of(ui).secondary),
                );
            }
            if let Some(version) = &report.version {
                design::fact(ui, "Source version", version);
            }
            if let Some(container) = report.container {
                design::fact(ui, "Container", &format!("{container:?}"));
            }
            if let Some(midi) = &report.midi {
                design::fact(ui, "MIDI resolution", &format!("{} PPQ", midi.ppq));
                design::fact(ui, "MIDI channels", &midi.channel_count.to_string());
                let missing = match (midi.default_tempo, midi.default_meter) {
                    (true, true) => Some("tempo and time signature"),
                    (true, false) => Some("tempo"),
                    (false, true) => Some("time signature"),
                    _ => None,
                };
                if let Some(missing) = missing {
                    ui.label(format!(
                        "The file gives no {missing}, so the default is used."
                    ));
                }
            }
            if report.skipped_files > 0 {
                design::fact(
                    ui,
                    "Embedded files skipped",
                    &report.skipped_files.to_string(),
                );
            }
            for contributor in &song.contributors {
                design::fact(ui, &contributor.role, &contributor.name);
            }
            if ui.button("Copy compatibility report").clicked() {
                ui.ctx().copy_text(candidate.compatibility_text());
            }
        });
}

/// What the file contains that FretForge cannot show exactly.
fn warnings(ui: &mut Ui, report: &Report) {
    let p = Palette::of(ui);
    if report.warnings.is_empty() {
        ui.label(
            Type::Body
                .text("No compatibility warnings.")
                .color(p.secondary),
        );
        return;
    }
    let things = design::count(report.warnings.len(), "thing");
    let title = format!("{things} may differ from the original");
    egui::CollapsingHeader::new(Type::Body.text(title).color(p.warning))
        .id_salt("compatibility warnings")
        .show(ui, |ui| {
            for warning in &report.warnings {
                ui.label(Type::Button.text(match warning.occurrences {
                    1 => warning_name(warning.kind).to_owned(),
                    times => format!("{} ({times} times)", warning_name(warning.kind)),
                }));
                ui.label(Type::Body.text(&warning.message));
                for location in &warning.examples {
                    ui.label(Type::Secondary.text(location).color(p.secondary));
                }
                ui.add_space(spacing::SMALL);
            }
        });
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

    const SCORE: &[u8] = include_bytes!("../../tests/fixtures/harbor-gp7.gp");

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
        dialog.source = SourceId::GuitarProTabs;
        let _ = ctx.run(input(), |ctx| dialog.accept_drop(ctx, None));
        assert!(dialog.path.is_none() && !dialog.job.busy());
    }

    #[test]
    fn direct_url_input_is_inert_until_confirmation_and_blocks_unsafe_links() {
        let ctx = Context::default();
        design::initialize(&ctx, crate::ui::preferences::Theme::Dark, true);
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
            "https://www.ultimate-guitar.com/tab/some-score",
            "https://127.0.0.1/private?signature=secret",
        ] {
            dialog.url = url.into();
            dialog.download();
            assert!(!dialog.job.busy() && dialog.candidate.is_none());
            assert!(!dialog.error.is_empty() && !dialog.error.contains("secret"));
        }
        dialog.source = SourceId::UltimateGuitar;
        dialog.url = "https://scores.example.org/file.mid".into();
        dialog.download();
        assert!(!dialog.job.busy());
        dialog.close();
        assert!(dialog.url.is_empty());
    }

    #[test]
    fn every_step_names_its_actions_and_planned_websites_are_not_offered() {
        let ctx = Context::default();
        design::initialize(&ctx, crate::ui::preferences::Theme::Dark, true);
        ctx.enable_accesskit();
        let names = |dialog: &mut Dialog| {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    dialog.content(ui);
                });
            });
            let update = output.platform_output.accesskit_update.unwrap();
            update
                .nodes
                .iter()
                .filter_map(|(_, node)| node.label().map(str::to_owned))
                .collect::<Vec<_>>()
        };
        let mut dialog = Dialog::default();
        dialog.open(None);
        let first = names(&mut dialog);
        for name in [
            "Local music file",
            "GuitarProTabs.org",
            "Continue to preview",
        ] {
            assert!(first.iter().any(|label| label == name), "{name}");
        }
        for source in SOURCES {
            if source.availability == Availability::Planned {
                assert!(!first.iter().any(|label| label.contains(source.name)));
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("harbor.gp");
        std::fs::write(&path, SCORE).unwrap();
        dialog.path = Some(path);
        dialog.inspect();
        assert!(finish_job(&mut dialog, &ctx).is_none());
        let count = design::count(dialog.selected.len(), "track");
        assert!(names(&mut dialog).contains(&format!("Import {count}")));
        dialog.selected.clear();
        assert!(names(&mut dialog).contains(&"Import tracks".to_owned()));
    }

    #[test]
    fn facts_are_written_plainly() {
        assert_eq!(tempo(120_000), "120 BPM");
        assert_eq!(tempo(92_500), "92.5 BPM");
        assert_eq!(tempo(99_990), "100 BPM");
        let guitar = InstrumentPreset::Guitar6.tuning(false);
        let standard = arrangement::presets(InstrumentPreset::Guitar6)[0].name;
        assert_eq!(tuning_name(&guitar), standard);
        let open = Tuning::new(vec![fretforge::music::Pitch(41)], 24).unwrap();
        assert_eq!(tuning_name(&open), "F2");
    }

    #[test]
    fn a_dropped_score_previews_on_the_worker_and_imports_selected_tracks() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("harbor.gp");
        std::fs::write(&path, SCORE).unwrap();
        let mut dialog = Dialog::default();
        let input = egui::RawInput {
            dropped_files: vec![egui::DroppedFile {
                path: Some(path.clone()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| dialog.accept_drop(ctx, None));
        assert_eq!(dialog.path.as_ref(), Some(&path));
        assert!(!dialog.job.busy());
        dialog.inspect();
        assert!(dialog.job.busy());
        assert!(finish_job(&mut dialog, &ctx).is_none());
        let candidate = dialog.candidate.as_ref().unwrap();
        assert_eq!(dialog.selected.len(), candidate.preview.tracks.len());
        assert!(candidate.preview.tracks.len() > 1);
        let kept = candidate.preview.tracks[1].id;
        dialog.selected.retain(|id| *id == kept);
        dialog.prepare();
        let Some(Action::Import(completed)) = finish_job(&mut dialog, &ctx) else {
            panic!("expected an import action after explicit confirmation");
        };
        assert_eq!(completed.project.song.tracks.len(), 1);
        assert_eq!(completed.initial_track, kept);
        assert!(completed.compatibility.contains("Guitar Pro 7"));
        assert_eq!(std::fs::read(&path).unwrap(), SCORE);
        assert!(!dialog.open);
    }

    #[test]
    fn import_failure_and_cancellation_leave_no_candidate_or_import_action() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("harbor.gp");
        std::fs::write(&path, b"not a score").unwrap();
        let mut dialog = Dialog::default();
        dialog.open(None);
        dialog.path = Some(path.clone());
        dialog.inspect();
        assert!(finish_job(&mut dialog, &ctx).is_none());
        assert!(!dialog.error.is_empty());
        assert!(dialog.candidate.is_none());

        std::fs::write(path, SCORE).unwrap();
        dialog.inspect();
        dialog.close();
        assert!(finish_job(&mut dialog, &ctx).is_none());
        assert!(!dialog.open && dialog.candidate.is_none());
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
