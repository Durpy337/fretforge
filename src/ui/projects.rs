use std::{
    io,
    path::{Path, PathBuf},
};

use eframe::egui::{self, Context, Id, Key, KeyboardShortcut, Modifiers, ViewportCommand};
use fretforge::project::{Project, ProjectError};
use rfd::FileDialog;

use super::{
    FretForge,
    new_song::{FormResult, InstrumentConfiguration, NewSong},
    preferences::Workspace,
};

#[derive(Clone, Copy)]
pub(super) enum Action {
    New,
    Import,
    FindSongs,
    Open,
    Save,
    SaveAs,
    ExportMidi,
    Close,
}

impl Action {
    pub const TOOLBAR: [Self; 6] = [
        Self::New,
        Self::Import,
        Self::Open,
        Self::Save,
        Self::SaveAs,
        Self::ExportMidi,
    ];
    const SHORTCUTS: [Self; 5] = [Self::SaveAs, Self::Save, Self::New, Self::Open, Self::Close];

    pub fn label(self) -> &'static str {
        match self {
            Self::New => "New Song",
            Self::Import => "Import Song",
            Self::FindSongs => "Find Songs Online",
            Self::Open => "Open Project",
            Self::Save => "Save Project",
            Self::SaveAs => "Save As",
            Self::ExportMidi => "Export MIDI",
            Self::Close => "Close Project",
        }
    }

    pub fn tooltip(self) -> &'static str {
        match self {
            Self::New => "Create a new FretForge project (Ctrl+N).",
            Self::Import => "Import a score from a file, a direct link, or catalog search.",
            Self::FindSongs => "Search song catalogs and inspect compatible tracks.",
            Self::Open => "Open a native .ffsong project (Ctrl+O).",
            Self::Save => "Save changes to the current project (Ctrl+S).",
            Self::SaveAs => "Save a copy and switch to its location (Ctrl+Shift+S).",
            Self::ExportMidi => "Export the score's performance to a new .mid file.",
            Self::Close => "Close the current project (Ctrl+W).",
        }
    }

    fn shortcut(self) -> Option<KeyboardShortcut> {
        let key = match self {
            Self::New => Key::N,
            Self::Open => Key::O,
            Self::Save | Self::SaveAs => Key::S,
            Self::Close => Key::W,
            Self::Import | Self::FindSongs | Self::ExportMidi => return None,
        };
        let modifiers = if matches!(self, Self::SaveAs) {
            Modifiers::CTRL | Modifiers::SHIFT
        } else {
            Modifiers::CTRL
        };
        Some(KeyboardShortcut::new(modifiers, key))
    }
}

pub(super) struct Document {
    pub project: Project,
    pub path: Option<PathBuf>,
    pub dirty: bool,
}

impl Document {
    fn new(project: Project) -> Self {
        Self {
            project,
            path: None,
            dirty: true,
        }
    }

    fn open(path: PathBuf) -> Result<Self, ProjectError> {
        let project = Project::load(&path)?;
        Ok(Self {
            project,
            path: Some(path),
            dirty: false,
        })
    }

    fn save(&mut self, path: PathBuf, replace: bool) -> Result<(), ProjectError> {
        if replace {
            self.project.save(&path)?;
        } else {
            self.project.save_new(&path)?;
        }
        self.path = Some(path);
        self.dirty = false;
        Ok(())
    }
}

pub(super) enum Transition {
    Demo,
    Import(Box<fretforge::import::workflow::Completed>),
    Create(Box<Project>, InstrumentConfiguration),
    Derived(Box<Project>, Option<uuid::Uuid>),
    Open(PathBuf),
    CloseProject,
    CloseWindow,
}

#[derive(Clone, Copy)]
enum Decision {
    Save,
    Discard,
    Cancel,
    Wait,
}

impl FretForge {
    pub(super) fn project(&self) -> Option<&Project> {
        self.session
            .document
            .as_ref()
            .map(|document| &document.project)
    }

    pub(super) fn dirty(&self) -> bool {
        self.session
            .document
            .as_ref()
            .is_some_and(|document| document.dirty)
    }

    pub(super) fn window_close(&mut self, context: &Context) {
        if context.input(|input| input.viewport().close_requested())
            && !self.allow_close
            && self.dirty()
        {
            context.send_viewport_cmd(ViewportCommand::CancelClose);
            self.request_transition(Transition::CloseWindow, context);
        }
    }

    pub(super) fn handle_projects(&mut self, context: &Context, frame: &eframe::Frame) {
        let available =
            self.pending.is_none() && self.new_song.is_none() && self.pending_midi_export.is_none();
        if available && !self.catalog_search.is_open() {
            self.import_dialog
                .accept_drop(context, self.preferences.practice_instrument.as_ref());
        }
        if available && !self.import_dialog.is_open() {
            let shortcut = (!self.catalog_search.is_open())
                .then(|| {
                    context.input_mut(|input| {
                        Action::SHORTCUTS.into_iter().find(|action| {
                            action
                                .shortcut()
                                .is_some_and(|shortcut| input.consume_shortcut(&shortcut))
                        })
                    })
                })
                .flatten();
            if let Some(action) = self.command.take().or(shortcut) {
                self.run_action(action, context, frame);
                context.request_repaint();
            }
            if let Some(path) = self.open_recent.take() {
                self.request_transition(Transition::Open(path), context);
            }
            if std::mem::take(&mut self.open_demo) {
                self.request_transition(Transition::Demo, context);
            }
        } else {
            self.command = None;
            self.open_recent = None;
            self.open_demo = false;
        }

        if self.pending.is_some() {
            self.confirm_transition(context, frame);
        } else if self.pending_midi_export.is_some() {
            self.confirm_midi_export(context, frame);
        } else if let Some(form) = &mut self.new_song {
            match form.show(context) {
                FormResult::Created(project) => {
                    let configuration = form.instrument.clone();
                    self.new_song = None;
                    self.request_transition(Transition::Create(project, configuration), context);
                }
                FormResult::Cancel => self.new_song = None,
                FormResult::Pending => {}
            }
        } else if let Some(action) = self.import_dialog.show(context, frame) {
            match action {
                super::import_dialog::Action::Import(project) => {
                    self.request_transition(Transition::Import(project), context)
                }
                super::import_dialog::Action::OpenNative => {
                    self.run_action(Action::Open, context, frame)
                }
                super::import_dialog::Action::FindSongs => self.catalog_search.open(),
            }
        }
        if self.pending.is_none()
            && self.new_song.is_none()
            && self.pending_midi_export.is_none()
            && !self.import_dialog.is_open()
            && let Some(action) = self
                .catalog_search
                .show(context, &mut self.preferences.search)
        {
            let preferred = self.preferences.practice_instrument.as_ref();
            match action {
                super::search::Action::Local(source) => {
                    self.import_dialog.open_source(source, preferred)
                }
                super::search::Action::Retrieve(request) => {
                    self.import_dialog.retrieve_score(*request, preferred)
                }
            }
            context.request_repaint();
        }
    }

    fn run_action(&mut self, action: Action, context: &Context, frame: &eframe::Frame) {
        match action {
            Action::New => self.new_song = Some(NewSong::new(self.preferences.instrument.clone())),
            Action::Open => {
                if let Some(path) = file_dialog(frame)
                    .set_title("Open FretForge Project")
                    .pick_file()
                {
                    self.request_transition(Transition::Open(path), context);
                }
            }
            Action::Save => {
                self.save_project(false, frame);
            }
            Action::SaveAs => {
                self.save_project(true, frame);
            }
            Action::ExportMidi => {
                let Some(project) = self.project() else {
                    self.notice = "Open or create a project before exporting MIDI.".into();
                    return;
                };
                match fretforge::midi_export::export(&project.song) {
                    Ok(export) => self.pending_midi_export = Some(export),
                    Err(error) => self.notice = format!("Could not export MIDI: {error}"),
                }
            }
            Action::Close => self.request_transition(Transition::CloseProject, context),
            Action::Import => {
                self.catalog_search.close();
                self.import_dialog
                    .open(self.preferences.practice_instrument.as_ref());
            }
            Action::FindSongs => self.catalog_search.open(),
        }
    }

    fn confirm_midi_export(&mut self, context: &Context, frame: &eframe::Frame) {
        let Some(export) = self.pending_midi_export.as_ref() else {
            return;
        };
        let response = egui::Modal::new(Id::new("midi_export")).show(context, |ui| {
            ui.set_width(410.0);
            ui.heading("Export MIDI");
            let report = &export.report;
            ui.label(format!(
                "Type 1 · {} PPQ · {} tracks · {} attacks",
                report.ppq, report.tracks, report.attacks
            ));
            ui.label(format!(
                "{} measures in playback order at the score tempo",
                report.expanded_measures
            ));
            for warning in &report.warnings {
                ui.small(*warning);
            }
            ui.horizontal(|ui| {
                if ui.button("Choose MIDI file…").clicked() {
                    Decision::Save
                } else if ui.button("Cancel").clicked() {
                    Decision::Cancel
                } else {
                    Decision::Wait
                }
            })
            .inner
        });
        match response.inner {
            Decision::Save => {
                let Some(path) = FileDialog::new()
                    .set_parent(frame)
                    .set_title("Export Standard MIDI File")
                    .add_filter("Standard MIDI File", &["mid", "midi"])
                    .set_file_name("FretForge Performance.mid")
                    .save_file()
                else {
                    return;
                };
                let path = match path.extension() {
                    None => path.with_extension("mid"),
                    Some(ext)
                        if ext.to_str().is_some_and(|ext| {
                            ext.eq_ignore_ascii_case("mid") || ext.eq_ignore_ascii_case("midi")
                        }) =>
                    {
                        path
                    }
                    _ => {
                        self.notice = "Choose a new filename ending in .mid or .midi.".into();
                        self.pending_midi_export = None;
                        return;
                    }
                };
                self.notice = match export.save_new(&path) {
                    Ok(()) => format!("Exported MIDI to {}.", path.display()),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                        "That file already exists. Choose a new filename for MIDI export.".into()
                    }
                    Err(error) => format!("Could not export MIDI to {}: {error}", path.display()),
                };
                self.pending_midi_export = None;
            }
            Decision::Cancel => self.pending_midi_export = None,
            Decision::Wait if response.should_close() => self.pending_midi_export = None,
            _ => {}
        }
    }

    pub(super) fn request_transition(&mut self, transition: Transition, context: &Context) {
        if self.dirty() {
            self.pending = Some(transition);
            context.request_repaint();
        } else {
            self.apply_transition(transition, context);
        }
    }

    fn apply_transition(&mut self, transition: Transition, context: &Context) {
        context.request_repaint();
        self.notice.clear();
        match transition {
            Transition::Import(imported) => {
                let fretforge::import::workflow::Completed {
                    project,
                    initial_track,
                    guitar,
                    warning_count,
                    compatibility,
                } = *imported;
                let personal = self.preferences.personal.entry(project.id).or_default();
                personal.track = Some(initial_track);
                if let Some((arrangement, _)) = guitar {
                    personal.arrangements.insert(initial_track, arrangement);
                }
                self.set_document(Some(Document::new(project)));
                self.last_import_report = Some(compatibility);
                self.preferences.workspace = Workspace::Practice;
                self.notice = if warning_count == 0 {
                    "Song imported.".into()
                } else {
                    format!(
                        "Song imported. {warning_count} source compatibility warnings were reported."
                    )
                };
            }
            Transition::Demo => {
                match Project::from_bytes(include_bytes!("../../assets/copper-switchyard.ffsong")) {
                    Ok(project) => {
                        self.set_document(Some(Document {
                            project,
                            path: None,
                            dirty: false,
                        }));
                        self.preferences.workspace = Workspace::Practice;
                    }
                    Err(error) => {
                        self.notice = format!("Could not open the built-in demonstration: {error}")
                    }
                }
            }
            Transition::Create(project, configuration) => {
                self.preferences.instrument = configuration;
                self.preferences.workspace = Workspace::Home;
                self.set_document(Some(Document::new(*project)));
                self.notice = "New project created.".into();
            }
            Transition::Derived(project, active_track) => {
                self.capture_practice();
                if let Some(source) = self
                    .project()
                    .and_then(|p| self.preferences.personal.get(&p.id))
                {
                    let mut settings = source.clone();
                    settings
                        .arrangements
                        .retain(|_, id| project.arrangements.iter().any(|a| a.id == *id));
                    settings.track = active_track;
                    self.preferences.personal.insert(project.id, settings);
                }
                self.set_document(Some(Document::new(*project)));
                self.preferences.workspace = Workspace::Practice;
                self.notice = "Derived score opened. Save it as a new project.".into();
            }
            Transition::Open(path) => match Document::open(path.clone()) {
                Ok(document) => {
                    self.set_document(Some(document));
                    self.preferences.remember(path);
                    self.notice = "Project opened.".into();
                }
                Err(ProjectError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                    self.preferences
                        .recent_projects
                        .retain(|recent| *recent != path);
                    self.notice = format!("Project file could not be found: {}", path.display());
                }
                Err(error) => self.notice = format!("Could not open {}: {error}", path.display()),
            },
            Transition::CloseProject => {
                self.set_document(None);
                self.notice = "Project closed.".into();
            }
            Transition::CloseWindow => {
                self.allow_close = true;
                context.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn set_document(&mut self, document: Option<Document>) {
        self.tempo_editor = None;
        self.reference.reset_project();
        self.capture_practice();
        self.video.reset();
        self.session.source = super::PlaybackSource::score(self.preferences.audio.silent);
        self.last_import_report = None;
        self.show_import_report = false;
        self.session.playback.set_song(
            document.as_ref().map(|document| &document.project.song),
            self.preferences.audio.clone(),
        );
        self.session.document = document;
        self.session.generation = self.session.generation.wrapping_add(1);
        self.practice = Default::default();
        self.restore_practice();
    }

    fn save_project(&mut self, save_as: bool, frame: &eframe::Frame) -> bool {
        let Some(document) = self.session.document.as_ref() else {
            self.notice = "Create or open a project before saving.".into();
            return false;
        };
        let mut target = document
            .path
            .clone()
            .filter(|_| !save_as)
            .map(|path| (path, true));
        if target.is_none() {
            let mut picker = file_dialog(frame).set_title("Save FretForge Project");
            if let Some(path) = &document.path {
                if let Some(directory) = path.parent() {
                    picker = picker.set_directory(directory);
                }
                if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
                    picker = picker.set_file_name(name);
                }
            } else {
                picker = picker.set_file_name("FretForge Song.ffsong");
            }
            let Some(path) = picker.save_file() else {
                return false;
            };
            target = match path.extension().and_then(|extension| extension.to_str()) {
                Some(extension) if extension.eq_ignore_ascii_case("ffsong") => Some((path, true)),
                None if path.extension().is_none() => Some((path.with_extension("ffsong"), false)),
                _ => {
                    self.notice = "Choose a filename ending in .ffsong.".into();
                    return false;
                }
            };
        }
        target.is_some_and(|(path, replace)| self.save_to(path, replace))
    }

    fn save_to(&mut self, path: PathBuf, replace: bool) -> bool {
        let Some(document) = self.session.document.as_mut() else {
            return false;
        };
        match document.save(path.clone(), replace) {
            Ok(()) => {
                self.preferences.remember(path);
                self.notice = "Project saved.".into();
                true
            }
            Err(error) => {
                self.notice = format!("Could not save {}: {error}", path.display());
                false
            }
        }
    }

    fn confirm_transition(&mut self, context: &Context, frame: &eframe::Frame) {
        let response = egui::Modal::new(Id::new("unsaved_project")).show(context, |ui| {
            ui.set_width(355.0);
            ui.heading("Unsaved changes");
            let title = self
                .project()
                .map_or("the current project", |project| project.song.title.as_str());
            ui.label(format!("Save changes to {title} before continuing?"));
            if !self.notice.is_empty() {
                ui.label(&self.notice);
            }
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    Decision::Save
                } else if ui.button("Discard changes").clicked() {
                    Decision::Discard
                } else if ui.button("Cancel").clicked() {
                    Decision::Cancel
                } else {
                    Decision::Wait
                }
            })
            .inner
        });
        let decision = match response.inner {
            Decision::Wait
                if context.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) =>
            {
                Decision::Cancel
            }
            decision => decision,
        };
        self.resolve_transition(decision, context, |app| app.save_project(false, frame));
    }

    fn resolve_transition(
        &mut self,
        decision: Decision,
        context: &Context,
        save: impl FnOnce(&mut Self) -> bool,
    ) {
        match decision {
            Decision::Save if save(self) => self.finish_transition(context),
            Decision::Discard => self.finish_transition(context),
            Decision::Cancel => self.pending = None,
            _ => {}
        }
        if !matches!(decision, Decision::Wait) {
            context.request_repaint();
        }
    }

    fn finish_transition(&mut self, context: &Context) {
        if let Some(transition) = self.pending.take() {
            self.apply_transition(transition, context);
        }
    }
}

fn file_dialog(frame: &eframe::Frame) -> FileDialog {
    FileDialog::new()
        .set_parent(frame)
        .add_filter("FretForge Song", &["ffsong"])
}

impl super::Preferences {
    pub(super) fn remember(&mut self, path: PathBuf) {
        self.recent_projects.retain(|recent| *recent != path);
        self.recent_projects.insert(0, path);
        self.recent_projects.truncate(12);
    }
}

pub(super) fn recent_label(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fretforge::music::Song;

    #[test]
    fn confirmed_import_reuses_dirty_guard_and_leaves_a_new_unsaved_project()
    -> Result<(), Box<dyn std::error::Error>> {
        use fretforge::import::{
            sources::{Provenance, SourceId},
            workflow::{Candidate, Selection},
        };
        let context = Context::default();
        let mut app = FretForge::default();
        let project = Project::new(Song::blank());
        let id = project.id;
        app.set_document(Some(Document::new(project)));
        let bytes = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk\0\0\0\x0c\0\x90\x40\x64\x78\x80\x40\0\0\xff\x2f\0";
        let candidate = Candidate::from_score_bytes(
            bytes,
            Provenance {
                source: SourceId::LocalMusic,
                filename: Some("test.mid".into()),
                origin: None,
            },
        )?;
        let selected = || {
            candidate.finish(Selection {
                tracks: candidate.all_tracks(),
                guitar: None,
            })
        };
        app.request_transition(Transition::Import(Box::new(selected()?)), &context);
        assert_eq!(app.project().unwrap().id, id);
        app.resolve_transition(Decision::Cancel, &context, |_| panic!("unexpected save"));
        assert_eq!(app.project().unwrap().id, id);
        app.request_transition(Transition::Import(Box::new(selected()?)), &context);
        app.resolve_transition(Decision::Discard, &context, |_| panic!("unexpected save"));
        assert_eq!(app.project().unwrap().id, candidate.project().id);
        assert!(app.dirty() && app.session.document.as_ref().unwrap().path.is_none());
        assert!(app.preferences.workspace == Workspace::Practice);
        assert_ne!(
            app.session.playback.state(),
            fretforge::transport::State::Playing
        );
        assert!(
            app.last_import_report
                .as_ref()
                .unwrap()
                .contains("Standard MIDI")
        );
        Ok(())
    }

    #[test]
    fn derived_project_uses_unsaved_guard_and_carries_practice_state() {
        let context = Context::default();
        let mut app = FretForge::default();
        let origin = Project::new(Song::blank());
        let origin_id = origin.id;
        let mut derived = origin.clone();
        derived.id = uuid::Uuid::new_v4();
        let derived_id = derived.id;
        app.set_document(Some(Document::new(origin)));
        let now = std::time::Instant::now();
        app.session.playback.seek(480, now);
        app.session
            .playback
            .set_bounds((Some(240), Some(960)), true, now);
        app.request_transition(
            Transition::Derived(Box::new(derived.clone()), None),
            &context,
        );
        app.resolve_transition(Decision::Cancel, &context, |_| false);
        assert_eq!(app.project().map(|p| p.id), Some(origin_id));
        assert!(app.dirty());
        app.request_transition(Transition::Derived(Box::new(derived), None), &context);
        app.resolve_transition(Decision::Discard, &context, |_| false);
        assert_eq!(app.project().map(|p| p.id), Some(derived_id));
        assert!(app.dirty());
        assert_eq!(app.session.playback.bounds, (Some(240), Some(960)));
        assert!((app.session.playback.position(now).unwrap().tick - 480.0).abs() < 0.01);
        assert!(app.session.document.as_ref().unwrap().path.is_none());
    }

    #[test]
    fn demo_open_respects_unsaved_project_guard() -> Result<(), Box<dyn std::error::Error>> {
        let context = Context::default();
        let mut app = FretForge::default();
        let project = Project::new(Song::blank());
        let id = project.id;
        app.set_document(Some(Document::new(project)));
        app.request_transition(Transition::Demo, &context);
        assert!(matches!(app.pending, Some(Transition::Demo)));
        app.resolve_transition(Decision::Cancel, &context, |_| false);
        assert_eq!(app.project().map(|project| project.id), Some(id));
        app.request_transition(Transition::Demo, &context);
        app.resolve_transition(Decision::Discard, &context, |_| false);
        let example = app.project().ok_or("demo did not open")?;
        assert_eq!(example.song.title, "Copper Switchyard");
        assert_eq!(example.song.tracks.len(), 3);
        assert!(app.preferences.workspace == Workspace::Practice);
        assert!(!app.dirty());
        Ok(())
    }

    #[test]
    fn project_workflow_smoke() -> Result<(), Box<dyn std::error::Error>> {
        let context = Context::default();
        let directory = tempfile::tempdir()?;
        let original = directory.path().join("original.ffsong");
        let copy = directory.path().join("copy.ffsong");
        let missing = directory.path().join("missing.ffsong");
        let mut app = FretForge::default();
        let project = Project::new(Song::blank());
        let id = project.id;
        app.request_transition(
            Transition::Create(Box::new(project), InstrumentConfiguration::default()),
            &context,
        );
        assert!(app.dirty());

        app.request_transition(Transition::CloseProject, &context);
        assert!(app.pending.is_some());
        app.resolve_transition(Decision::Save, &context, |_| false);
        assert!(app.pending.is_some());
        assert!(app.dirty());
        app.resolve_transition(Decision::Cancel, &context, |_| false);
        assert!(app.pending.is_none());
        assert!(app.project().is_some());

        app.request_transition(Transition::CloseProject, &context);
        app.resolve_transition(Decision::Save, &context, |app| {
            app.save_to(original.clone(), true)
        });
        assert!(app.project().is_none());

        app.request_transition(Transition::Open(original.clone()), &context);
        assert_eq!(app.project().map(|project| project.id), Some(id));
        assert!(!app.dirty());
        assert!(app.save_to(copy.clone(), true));
        assert_eq!(
            app.session
                .document
                .as_ref()
                .and_then(|document| document.path.as_ref()),
            Some(&copy)
        );
        assert_eq!(Project::load(&original)?, Project::load(&copy)?);
        assert_eq!(app.preferences.recent_projects, [copy.clone(), original]);

        app.preferences.remember(missing.clone());
        app.request_transition(Transition::Open(missing), &context);
        assert!(app.notice.contains("could not be found"));
        assert_eq!(app.project().map(|project| project.id), Some(id));
        assert_eq!(app.preferences.recent_projects.first(), Some(&copy));

        app.request_transition(
            Transition::Create(
                Box::new(Project::new(Song::blank())),
                InstrumentConfiguration::default(),
            ),
            &context,
        );
        let unsaved = app.project().map(|project| project.id);
        app.request_transition(Transition::Open(copy), &context);
        assert_eq!(app.project().map(|project| project.id), unsaved);
        app.resolve_transition(Decision::Discard, &context, |_| false);
        assert_eq!(app.project().map(|project| project.id), Some(id));
        assert!(!app.dirty());
        Ok(())
    }

    #[test]
    fn dirty_native_close_is_cancelled_until_confirmed() {
        let context = Context::default();
        let mut app = FretForge::default();
        app.set_document(Some(Document::new(Project::new(Song::blank()))));
        let mut input = egui::RawInput::default();
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .events
            .push(egui::ViewportEvent::Close);
        let output = context.run(input, |context| app.window_close(context));
        assert!(matches!(app.pending, Some(Transition::CloseWindow)));
        assert!(
            output.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::CancelClose)
        );

        let output = context.run(egui::RawInput::default(), |context| {
            app.resolve_transition(Decision::Discard, context, |_| false);
        });
        assert!(app.allow_close);
        assert!(
            output.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::Close)
        );
    }
}
