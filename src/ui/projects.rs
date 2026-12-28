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
    sessions::SessionId,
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
    CloseOthers,
    CloseAll,
    Exit,
}

impl Action {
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
            Self::CloseOthers => "Close Other Projects",
            Self::CloseAll => "Close All Projects",
            Self::Exit => "Exit FretForge",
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
            Self::CloseOthers => "Close all other projects after checking unsaved changes.",
            Self::CloseAll => "Close all projects after checking unsaved changes.",
            Self::Exit => "Exit after checking unsaved changes.",
        }
    }

    pub(super) fn shortcut(self) -> Option<KeyboardShortcut> {
        let key = match self {
            Self::New => Key::N,
            Self::Open => Key::O,
            Self::Save | Self::SaveAs => Key::S,
            Self::Close => Key::W,
            Self::Import
            | Self::FindSongs
            | Self::ExportMidi
            | Self::CloseOthers
            | Self::CloseAll
            | Self::Exit => return None,
        };
        let modifiers = if matches!(self, Self::SaveAs) {
            Modifiers::CTRL | Modifiers::SHIFT
        } else {
            Modifiers::CTRL
        };
        Some(KeyboardShortcut::new(modifiers, key))
    }
}

/// Save-point tracking. Small reversible track settings store their original
/// value on the first edit. Other edits advance the revision and require a save.
#[derive(Default)]
pub(super) struct Changes {
    other: bool,
    tracks: std::collections::BTreeMap<uuid::Uuid, TrackSettings>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct TrackSettings {
    mixer: fretforge::music::Mixer,
    preset: Option<String>,
    sound: Option<String>,
    library: Option<String>,
}

impl TrackSettings {
    pub(super) fn read(track: &fretforge::music::Track) -> Self {
        Self {
            mixer: track.mixer.clone(),
            preset: track.instrument.preset.clone(),
            sound: track.instrument.sound.clone(),
            library: track.instrument.library.clone(),
        }
    }

    fn matches(&self, track: &fretforge::music::Track) -> bool {
        self.mixer == track.mixer
            && self.preset == track.instrument.preset
            && self.sound == track.instrument.sound
            && self.library == track.instrument.library
    }
}

impl Changes {
    pub(super) fn record_track(
        &mut self,
        revision: &mut u64,
        track: &fretforge::music::Track,
        before: TrackSettings,
    ) -> bool {
        if before.matches(track) {
            return false;
        }
        let original = self.tracks.entry(track.id).or_insert(before);
        if original.matches(track) {
            self.tracks.remove(&track.id);
        }
        *revision = revision.wrapping_add(1);
        true
    }
}

pub(super) struct Document {
    pub project: Project,
    pub path: Option<PathBuf>,
    pub import_source: Option<&'static str>,
    pub changes: Changes,
    pub revision: u64,
}

impl Document {
    /// Shows controls for every track, then records and plays whatever they changed.
    /// The Mixer and the Practice quick mixer both edit tracks through here.
    pub(super) fn mix_tracks(
        &mut self,
        playback: &mut super::audition::Audition,
        mut edit: impl FnMut(&mut fretforge::music::Track),
    ) {
        for (index, track) in self.project.song.tracks.iter_mut().enumerate() {
            let before = TrackSettings::read(track);
            edit(track);
            if self.changes.record_track(&mut self.revision, track, before) {
                playback.mix_track(index, track);
            }
        }
    }

    pub(in crate::ui) fn new(project: Project) -> Self {
        Self {
            project,
            path: None,
            import_source: None,
            changes: Changes {
                other: true,
                ..Changes::default()
            },
            revision: 0,
        }
    }

    pub(super) fn dirty(&self) -> bool {
        self.changes.other || !self.changes.tracks.is_empty()
    }

    pub(super) fn mark_changed(&mut self) {
        Self::record_edit(&mut self.changes, &mut self.revision);
    }

    pub(super) fn record_edit(changes: &mut Changes, revision: &mut u64) {
        changes.other = true;
        *revision = revision.wrapping_add(1);
    }

    fn open(path: PathBuf) -> Result<Self, ProjectError> {
        let project = Project::load(&path)?;
        Ok(Self {
            project,
            path: Some(path),
            import_source: None,
            changes: Default::default(),
            revision: 0,
        })
    }

    fn save(&mut self, path: PathBuf, replace: bool) -> Result<(), ProjectError> {
        if replace {
            self.project.save(&path)?;
        } else {
            self.project.save_new(&path)?;
        }
        self.path = Some(path);
        self.changes = Changes::default();
        Ok(())
    }
}

pub(super) struct MidiExport {
    owner: SessionId,
    title: String,
    export: fretforge::midi_export::Exported,
}

pub(super) enum Transition {
    Demo,
    Import(Box<fretforge::import::workflow::Completed>),
    Create(Box<Project>, InstrumentConfiguration),
    Derived(Box<Project>, Option<uuid::Uuid>),
    Open(PathBuf),
    CloseTabs(Vec<SessionId>),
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

    #[cfg(test)]
    pub(super) fn dirty(&self) -> bool {
        self.session
            .document
            .as_ref()
            .is_some_and(|document| document.dirty())
    }

    pub(super) fn window_close(&mut self, context: &Context) {
        if context.input(|input| input.viewport().close_requested())
            && !self.allow_close
            && self.dirty_sessions().next().is_some()
        {
            context.send_viewport_cmd(ViewportCommand::CancelClose);
            if self.pending.is_none() {
                self.request_transition(Transition::CloseWindow, context);
            }
        }
    }

    pub(super) fn project_commands_available(&self) -> bool {
        self.pending.is_none()
            && self.new_song.is_none()
            && self.pending_midi_export.is_none()
            && !self.import_dialog.is_open()
            && !self.catalog_search.is_open()
    }

    fn project_shortcut(&mut self, context: &Context) -> Option<Action> {
        let editing = context
            .memory(|memory| memory.focused())
            .is_some_and(|id| egui::TextEdit::load_state(context, id).is_some());
        if editing
            || self.header.owns_keys()
            || !self.project_commands_available()
            || !context.input(|input| input.focused)
        {
            return None;
        }
        let target = context.input_mut(|input| {
            let index = input.events.iter().position(|event| match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    if modifiers.matches_exact(Modifiers::CTRL) {
                        matches!(
                            key,
                            Key::Tab
                                | Key::T
                                | Key::Num1
                                | Key::Num2
                                | Key::Num3
                                | Key::Num4
                                | Key::Num5
                                | Key::Num6
                                | Key::Num7
                                | Key::Num8
                                | Key::Num9
                        )
                    } else {
                        *key == Key::Tab
                            && modifiers.matches_exact(Modifiers::CTRL | Modifiers::SHIFT)
                    }
                }
                _ => false,
            })?;
            match input.events.remove(index) {
                egui::Event::Key { key, modifiers, .. } => Some((key, modifiers.shift)),
                _ => None,
            }
        });
        if let Some((key, previous)) = target {
            if key == Key::T {
                return Some(Action::New);
            }
            if let Some(id) = tab_shortcut(self.tab_order(), self.session.id, key, previous) {
                self.activate_session(id);
                context.request_repaint();
            }
            return None;
        }
        context.input_mut(|input| {
            Action::SHORTCUTS.into_iter().find(|action| {
                action
                    .shortcut()
                    .is_some_and(|shortcut| input.consume_shortcut(&shortcut))
            })
        })
    }

    pub(super) fn handle_projects(&mut self, context: &Context, frame: &eframe::Frame) {
        if self.project_commands_available() {
            self.import_dialog
                .accept_drop(context, self.preferences.practice_instrument.as_ref());
        }
        if self.project_commands_available() {
            if let Some(action) = self
                .command
                .take()
                .or_else(|| self.project_shortcut(context))
            {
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
                self.save_project(self.session.id, false, frame);
            }
            Action::SaveAs => {
                self.save_project(self.session.id, true, frame);
            }
            Action::ExportMidi => {
                let Some((owner, project)) = self.session.id.zip(self.project()) else {
                    self.notice = "Open or create a project before exporting MIDI.".into();
                    return;
                };
                match fretforge::midi_export::export(&project.song) {
                    Ok(export) => {
                        self.pending_midi_export = Some(MidiExport {
                            owner,
                            title: project.song.title.clone(),
                            export,
                        })
                    }
                    Err(error) => self.notice = format!("Could not export MIDI: {error}"),
                }
            }
            Action::Close => {
                if let Some(id) = self.session.id {
                    self.request_close_session(id, context);
                }
            }
            Action::CloseOthers => {
                if let Some(id) = self.session.id {
                    self.request_close_others(id, context);
                }
            }
            Action::CloseAll => self.request_close_tabs(self.tab_order().to_vec(), context),
            Action::Exit => self.request_transition(Transition::CloseWindow, context),
            Action::Import => {
                self.catalog_search.close();
                self.import_dialog
                    .open(self.preferences.practice_instrument.as_ref());
            }
            Action::FindSongs => self.catalog_search.open(),
        }
    }

    fn confirm_midi_export(&mut self, context: &Context, frame: &eframe::Frame) {
        let Some(request) = self.pending_midi_export.as_ref() else {
            return;
        };
        if self.session.id != Some(request.owner) {
            self.pending_midi_export = None;
            return;
        }
        let export = &request.export;
        let response =
            egui::Modal::new(Id::new(("midi_export", request.owner))).show(context, |ui| {
                ui.set_width(410.0);
                ui.heading("Export MIDI");
                ui.label(&request.title);
                let report = &export.report;
                ui.label(format!(
                    "Type 1 · {} PPQ · {} · {}",
                    report.ppq,
                    super::design::count(report.tracks, "track"),
                    super::design::count(report.attacks, "attack")
                ));
                ui.label(format!(
                    "{} in playback order at the score tempo",
                    super::design::count(report.expanded_measures, "measure")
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
        if let Transition::Open(path) = &transition
            && let Some(id) = self.session_at_path(path)
        {
            self.activate_session(id);
            self.notice = "Project already open.".into();
            context.request_repaint();
            return;
        }
        self.close_prompts = match &transition {
            Transition::CloseWindow => self.dirty_sessions().collect(),
            Transition::CloseTabs(targets) => targets
                .iter()
                .copied()
                .filter(|&id| {
                    self.session(id)
                        .and_then(|session| session.document.as_ref())
                        .is_some_and(|doc| doc.dirty())
                })
                .collect(),
            _ => Default::default(),
        };
        if self.close_prompts.is_empty() {
            self.apply_transition(transition, context);
        } else {
            self.notice.clear();
            self.pending = Some(transition);
            context.request_repaint();
        }
    }

    pub(super) fn request_close_session(&mut self, id: SessionId, context: &Context) {
        self.request_close_tabs(vec![id], context);
    }

    pub(super) fn request_close_others(&mut self, id: SessionId, context: &Context) {
        let ids = self
            .tab_order()
            .iter()
            .copied()
            .filter(|&other| other != id)
            .collect();
        self.request_close_tabs(ids, context);
    }

    pub(super) fn request_close_tabs(&mut self, ids: Vec<SessionId>, context: &Context) {
        if self.pending.is_none() && !ids.is_empty() {
            self.request_transition(Transition::CloseTabs(ids), context);
        }
    }

    fn apply_transition(&mut self, transition: Transition, context: &Context) {
        context.request_repaint();
        self.notice.clear();
        match transition {
            Transition::Import(imported) => {
                let fretforge::import::workflow::Completed {
                    source_name,
                    project,
                    initial_track,
                    guitar,
                    warning_count,
                    compatibility,
                } = *imported;
                let mut document = Document::new(project);
                document.import_source = Some(source_name);
                self.open_document(document);
                let personal = &mut self.session.personal;
                personal.track = Some(initial_track);
                if let Some((arrangement, _)) = guitar {
                    personal.arrangements.insert(initial_track, arrangement);
                }
                self.restore_practice();
                self.session.last_import_report = Some(compatibility);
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
                        self.open_document(Document {
                            project,
                            path: None,
                            import_source: None,
                            changes: Default::default(),
                            revision: 0,
                        });
                        self.preferences.workspace = Workspace::Practice;
                    }
                    Err(error) => {
                        self.notice = format!("Could not open the built-in demonstration: {error}")
                    }
                }
            }
            Transition::Create(project, configuration) => {
                self.preferences.instrument = configuration;
                self.open_document(Document::new(*project));
                self.preferences.workspace = Workspace::Composer;
                self.notice = "New project created.".into();
            }
            Transition::Derived(project, active_track) => {
                self.capture_practice();
                let mut personal = self.session.personal.clone();
                personal
                    .arrangements
                    .retain(|_, id| project.arrangements.iter().any(|a| a.id == *id));
                personal.track = active_track;
                self.open_document(Document::new(*project));
                self.session.personal = personal;
                self.restore_practice();
                self.preferences.workspace = Workspace::Practice;
                self.notice = "Derived score opened. Save it as a new project.".into();
            }
            Transition::Open(path) => match Document::open(path.clone()) {
                Ok(document) => {
                    self.open_document(document);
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
            Transition::CloseTabs(ids) => {
                self.remove_sessions(&ids);
                self.notice = if ids.len() == 1 {
                    "Project closed."
                } else {
                    "Projects closed."
                }
                .into();
            }
            Transition::CloseWindow => {
                self.allow_close = true;
                context.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn open_document(&mut self, document: Document) {
        let id = self.insert_session(document);
        self.activate_session(id);
    }

    pub(super) fn save_project(
        &mut self,
        id: Option<SessionId>,
        save_as: bool,
        frame: &eframe::Frame,
    ) -> bool {
        let Some(document) = id
            .and_then(|id| self.session(id))
            .and_then(|session| session.document.as_ref())
        else {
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
        id.zip(target)
            .is_some_and(|(id, (path, replace))| self.save_session_to(id, path, replace))
    }

    #[cfg(test)]
    fn save_to(&mut self, path: PathBuf, replace: bool) -> bool {
        self.session
            .id
            .is_some_and(|id| self.save_session_to(id, path, replace))
    }

    pub(super) fn save_session_to(&mut self, id: SessionId, path: PathBuf, replace: bool) -> bool {
        if self.session_at_path(&path).is_some_and(|owner| owner != id) {
            self.notice = "That path belongs to another open project.".into();
            return false;
        }
        let Some(session) = self.session_mut(id) else {
            return false;
        };
        let Some(document) = session.document.as_mut() else {
            return false;
        };
        match document.save(path.clone(), replace) {
            Ok(()) => {
                let personal = session.personal.clone();
                if self.session.id == Some(id) {
                    self.capture_practice();
                } else {
                    self.preferences
                        .file_personal
                        .insert(super::sessions::path_key(&path), personal);
                }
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

    fn closing_only_inactive_tabs(&self) -> bool {
        matches!(&self.pending, Some(Transition::CloseTabs(ids))
            if self.session.id.is_some_and(|id| !ids.contains(&id)))
    }

    pub(super) fn close_keeps_recording_visible(&self) -> bool {
        self.pending.is_none()
            || (self.closing_only_inactive_tabs() && !self.close_prompt_covers_player)
    }

    fn confirm_transition(&mut self, context: &Context, frame: &eframe::Frame) {
        let id = self.close_prompts.front().copied();
        let modal_id = Id::new(("unsaved_project", id));
        let mut modal = egui::Modal::new(modal_id);
        if self.closing_only_inactive_tabs() && self.session.video.wants_video() {
            modal = modal.area(
                egui::Modal::default_area(modal_id)
                    .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 58.0)),
            );
        }
        let response = modal.show(context, |ui| {
            ui.set_width(355.0);
            ui.label(super::design::Type::Dialog.text("Unsaved changes"));
            ui.label("Save changes before closing this project?");
            if let Some(name) = id.and_then(|id| self.tab_display_name(id)) {
                ui.add(egui::Label::new(egui::RichText::new(&name).strong()).truncate())
                    .on_hover_text(name);
            }
            if let Some(path) = id
                .and_then(|id| self.session(id))
                .and_then(|session| session.document.as_ref())
                .and_then(|doc| doc.path.as_ref())
            {
                ui.add(egui::Label::new(recent_label(path)).truncate())
                    .on_hover_text(path.display().to_string());
            }
            if self.close_prompts.len() > 1 {
                ui.small(format!(
                    "{} modified projects still need a decision.",
                    self.close_prompts.len()
                ));
            }
            if !self.notice.is_empty() {
                ui.label(&self.notice);
            }
            ui.horizontal(|ui| {
                use super::design::{Action, action};
                if action(ui, "Save", Action::Primary).clicked() {
                    Decision::Save
                } else if action(ui, "Discard changes", Action::Destructive).clicked() {
                    Decision::Discard
                } else if ui.button("Cancel").clicked() {
                    Decision::Cancel
                } else {
                    Decision::Wait
                }
            })
            .inner
        });
        self.close_prompt_covers_player = self
            .session
            .video
            .overlaps(response.response.rect, context.pixels_per_point());
        let decision = match response.inner {
            Decision::Wait
                if context.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) =>
            {
                Decision::Cancel
            }
            decision => decision,
        };
        self.resolve_transition(decision, context, |app| app.save_project(id, false, frame));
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
            Decision::Cancel => {
                self.pending = None;
                self.close_prompts.clear();
            }
            _ => {}
        }
        if !matches!(decision, Decision::Wait) {
            context.request_repaint();
        }
    }

    fn finish_transition(&mut self, context: &Context) {
        self.close_prompts.pop_front();
        if !self.close_prompts.is_empty() {
            return;
        }
        if let Some(transition) = self.pending.take() {
            self.apply_transition(transition, context);
        }
    }
}

fn tab_shortcut(
    order: &[SessionId],
    active: Option<SessionId>,
    key: Key,
    previous: bool,
) -> Option<SessionId> {
    let index = match key {
        Key::Num1 => 0,
        Key::Num2 => 1,
        Key::Num3 => 2,
        Key::Num4 => 3,
        Key::Num5 => 4,
        Key::Num6 => 5,
        Key::Num7 => 6,
        Key::Num8 => 7,
        Key::Num9 => return order.last().copied(),
        Key::Tab => {
            let current = order.iter().position(|&id| Some(id) == active)?;
            if previous {
                current.checked_sub(1).unwrap_or(order.len() - 1)
            } else {
                (current + 1) % order.len()
            }
        }
        _ => return None,
    };
    order.get(index).copied()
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
    fn local_practice_edits_are_clean_and_track_settings_follow_the_save_point()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let original = folder.path().join("source.ffsong");
        let saved = folder.path().join("saved.ffsong");
        let demo = Project::from_bytes(include_bytes!("../../assets/copper-switchyard.ffsong"))?;
        demo.save(&original)?;
        let mut app = FretForge::default();
        app.request_transition(Transition::Open(original), &Context::default());
        let first = app.session.id.unwrap();
        let now = std::time::Instant::now();
        app.session.playback.set_speed(0.75, now);
        app.session
            .playback
            .set_bounds((Some(240), Some(960)), true, now);
        app.session.playback.options.metronome = true;
        app.session.playback.options.count_measures = 4;
        app.capture_practice();
        assert!(!app.dirty());
        assert_eq!(app.project(), Some(&demo));

        let second = app.insert_session(Document::new(demo.clone()));
        let doc = app.session.document.as_mut().unwrap();
        let track = &mut doc.project.song.tracks[0];
        let before = TrackSettings::read(track);
        assert!(!doc.changes.record_track(&mut doc.revision, track, before));
        let before = TrackSettings::read(track);
        track.mixer.volume = 45;
        track.mixer.pan = -30;
        track.mixer.muted = true;
        track.mixer.solo = true;
        track.instrument.preset = Some("gm:0:33".into());
        track.instrument.library = Some("builtin:compact-gm".into());
        assert!(doc.changes.record_track(&mut doc.revision, track, before));
        assert!(doc.dirty());
        assert_eq!(doc.revision, 1);

        assert!(app.activate_session(second));
        assert!(app.activate_session(first));
        assert!(app.dirty());
        assert!(!app.save_session_to(
            first,
            folder.path().join("missing").join("bad.ffsong"),
            false
        ));
        assert!(app.dirty());
        assert!(app.save_session_to(first, saved.clone(), false));
        assert!(!app.dirty());
        assert_eq!(app.dirty_sessions().collect::<Vec<_>>(), [second]);
        let reopened = Document::open(saved)?;
        assert!(!reopened.dirty());
        assert_eq!(reopened.project, *app.project().unwrap());

        let doc = app.session.document.as_mut().unwrap();
        let track = &mut doc.project.song.tracks[0];
        let before = TrackSettings::read(track);
        track.mixer.muted = false;
        assert!(doc.changes.record_track(&mut doc.revision, track, before));
        assert!(doc.dirty());
        let track = &mut doc.project.song.tracks[0];
        let before = TrackSettings::read(track);
        track.mixer.muted = true;
        assert!(doc.changes.record_track(&mut doc.revision, track, before));
        assert!(!doc.dirty());
        doc.mark_changed();
        assert!(doc.dirty());
        Ok(())
    }

    #[test]
    fn bulk_close_defers_removal_and_uses_visible_neighbors() {
        let context = Context::default();
        let mut app = FretForge::default();
        let ids: Vec<_> = (0..4)
            .map(|_| app.insert_session(Document::new(Project::new(Song::blank()))))
            .collect();
        let [a, b, c, d] = ids.try_into().unwrap();
        app.activate_session(b);
        app.reorder_tab(d, 2);
        assert_eq!(app.tab_order(), [a, b, d, c]);
        assert_eq!(app.session.id, Some(b));

        app.request_close_tabs(vec![b, c], &context);
        app.resolve_transition(Decision::Discard, &context, |_| false);
        assert_eq!(app.tab_order(), [a, b, d, c]);
        assert_eq!(app.close_prompts.front(), Some(&c));
        app.resolve_transition(Decision::Save, &context, |_| false);
        assert_eq!(app.close_prompts.front(), Some(&c));
        app.resolve_transition(Decision::Cancel, &context, |_| false);
        assert_eq!(app.dirty_sessions().collect::<Vec<_>>(), [a, b, d, c]);

        app.request_close_tabs(vec![b, c], &context);
        app.resolve_transition(Decision::Discard, &context, |_| false);
        app.resolve_transition(Decision::Discard, &context, |_| false);
        assert_eq!(app.tab_order(), [a, d]);
        assert_eq!(app.session.id, Some(d));
        app.request_close_session(d, &context);
        app.resolve_transition(Decision::Discard, &context, |_| false);
        assert_eq!(app.session.id, Some(a));
        app.request_close_session(a, &context);
        app.resolve_transition(Decision::Discard, &context, |_| false);
        assert!(app.tab_order().is_empty() && app.project().is_none());
        assert!(app.preferences.workspace == Workspace::Home);
    }

    #[test]
    fn keyboard_navigation_wraps_in_visible_order_and_respects_dialogs() {
        let mut app = FretForge::default();
        let ids: Vec<_> = (0..10)
            .map(|_| app.insert_session(Document::new(Project::new(Song::blank()))))
            .collect();
        app.reorder_tab(ids[9], 0);
        let ctx = Context::default();
        let event = |key, modifiers| egui::RawInput {
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
            modifiers,
            ..Default::default()
        };
        app.activate_session(ids[8]);
        let _ = ctx.run(event(Key::Tab, Modifiers::CTRL), |ctx| {
            assert!(app.project_shortcut(ctx).is_none());
        });
        assert_eq!(app.session.id, Some(ids[9]));
        let _ = ctx.run(event(Key::Tab, Modifiers::CTRL | Modifiers::SHIFT), |ctx| {
            app.project_shortcut(ctx);
        });
        assert_eq!(app.session.id, Some(ids[8]));
        let _ = ctx.run(event(Key::Num2, Modifiers::CTRL), |ctx| {
            app.project_shortcut(ctx);
        });
        assert_eq!(app.session.id, Some(ids[0]));
        let _ = ctx.run(event(Key::Num9, Modifiers::CTRL), |ctx| {
            app.project_shortcut(ctx);
        });
        assert_eq!(app.session.id, Some(ids[8]));
        let _ = ctx.run(event(Key::T, Modifiers::CTRL), |ctx| {
            assert!(matches!(app.project_shortcut(ctx), Some(Action::New)));
        });
        app.import_dialog.open(None);
        let _ = ctx.run(event(Key::Num1, Modifiers::CTRL), |ctx| {
            assert!(app.project_shortcut(ctx).is_none());
        });
        assert_eq!(app.session.id, Some(ids[8]));
        app.import_dialog.close();
        assert_eq!(app.tab_order().len(), 10);
    }

    #[test]
    fn separate_files_with_the_same_uuid_and_title_keep_independent_save_guards()
    -> Result<(), Box<dyn std::error::Error>> {
        let context = Context::default();
        let dir = tempfile::tempdir()?;
        let first = dir.path().join("first.ffsong");
        let second = dir.path().join("second.ffsong");
        let project = Project::new(Song::blank());
        project.save(&first)?;
        project.save(&second)?;
        let mut app = FretForge::default();
        let a = app.insert_session(Document::open(first.clone())?);
        let b = app.insert_session(Document::open(second.clone())?);
        assert_ne!(a, b);
        assert!(app.activate_session(a));
        app.session.document.as_mut().unwrap().mark_changed();
        app.session_mut(b)
            .unwrap()
            .document
            .as_mut()
            .unwrap()
            .mark_changed();
        assert_eq!(app.dirty_sessions().collect::<Vec<_>>(), [a, b]);
        assert!(!app.save_session_to(a, second.clone(), true));
        assert!(!app.save_session_to(a, dir.path().join("missing").join("score.ffsong"), true));
        assert_eq!(
            app.session.document.as_ref().unwrap().path.as_ref(),
            Some(&first)
        );
        assert!(app.dirty());

        app.request_transition(
            Transition::Open(dir.path().join(".").join("second.ffsong")),
            &context,
        );
        assert_eq!(app.session.id, Some(b));
        assert!(app.pending.is_none());
        #[cfg(windows)]
        assert_eq!(
            app.session_at_path(&dir.path().join("SECOND.FFSONG")),
            Some(b)
        );
        assert_eq!(app.open_sessions().count(), 2);

        app.request_close_session(a, &context);
        app.resolve_transition(Decision::Cancel, &context, |_| false);
        assert_eq!(app.dirty_sessions().collect::<Vec<_>>(), [a, b]);
        app.request_close_session(a, &context);
        app.resolve_transition(Decision::Save, &context, |app| {
            app.save_session_to(a, first.clone(), true)
        });
        assert!(app.session(a).is_none());
        assert_eq!(app.session.id, Some(b));
        assert!(app.dirty());

        let c = app.insert_session(Document::new(project));
        app.request_close_session(b, &context);
        app.resolve_transition(Decision::Discard, &context, |_| false);
        assert_eq!(app.session.id, Some(c));
        app.request_close_session(c, &context);
        app.resolve_transition(Decision::Discard, &context, |_| false);
        assert!(app.session.id.is_none());
        assert!(app.project().is_none());
        assert_eq!(app.open_sessions().count(), 0);
        assert!(app.insert_session(Document::open(second)?) > c);
        Ok(())
    }

    #[test]
    fn shutdown_discard_is_deferred_and_cancellation_preserves_other_documents() {
        let ctx = Context::default();
        let mut app = FretForge::default();
        let a = app.insert_session(Document::new(Project::new(Song::blank())));
        let b = app.insert_session(Document::new(Project::new(Song::blank())));
        app.activate_session(a);
        app.request_transition(Transition::CloseWindow, &ctx);
        app.resolve_transition(Decision::Discard, &ctx, |_| false);
        assert!(app.pending.is_some());
        assert!(!app.allow_close);
        app.resolve_transition(Decision::Cancel, &ctx, |_| false);
        assert_eq!(app.dirty_sessions().collect::<Vec<_>>(), [a, b]);
        assert!(app.pending.is_none() && app.close_prompts.is_empty());
        assert!(!app.allow_close);
    }

    #[test]
    fn confirmed_import_keeps_the_original_dirty_tab_and_opens_a_new_project()
    -> Result<(), Box<dyn std::error::Error>> {
        use fretforge::import::{
            sources::{Provenance, SourceId},
            workflow::{Candidate, Selection},
        };
        let context = Context::default();
        let mut app = FretForge::default();
        let project = Project::new(Song::blank());
        app.open_document(Document::new(project));
        let original = app.session.id.unwrap();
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
        assert_eq!(app.open_sessions().count(), 2);
        assert!(
            app.session(original)
                .unwrap()
                .document
                .as_ref()
                .unwrap()
                .dirty()
        );
        assert!(app.pending.is_none());
        assert_eq!(app.project().unwrap().id, candidate.project().id);
        assert!(app.dirty() && app.session.document.as_ref().unwrap().path.is_none());
        assert!(app.preferences.workspace == Workspace::Practice);
        assert_ne!(
            app.session.playback.state(),
            fretforge::transport::State::Playing
        );
        assert!(
            app.session
                .last_import_report
                .as_ref()
                .unwrap()
                .contains("Standard MIDI")
        );
        Ok(())
    }

    #[test]
    fn derived_project_keeps_its_source_tab_and_carries_practice_state() {
        let context = Context::default();
        let mut app = FretForge::default();
        let origin = Project::new(Song::blank());
        let origin_id = origin.id;
        let mut derived = origin.clone();
        derived.id = uuid::Uuid::new_v4();
        let derived_id = derived.id;
        app.open_document(Document::new(origin));
        let now = std::time::Instant::now();
        app.session.playback.seek(480, now);
        app.session
            .playback
            .set_bounds((Some(240), Some(960)), true, now);
        let original = app.session.id.unwrap();
        app.request_transition(Transition::Derived(Box::new(derived), None), &context);
        let source = app.session(original).unwrap().document.as_ref().unwrap();
        assert_eq!(source.project.id, origin_id);
        assert!(source.dirty() && app.pending.is_none());
        assert_eq!(app.project().map(|p| p.id), Some(derived_id));
        assert!(app.dirty());
        assert_eq!(app.session.playback.bounds, (Some(240), Some(960)));
        assert!((app.session.playback.position(now).unwrap().tick - 480.0).abs() < 0.01);
        assert!(app.session.document.as_ref().unwrap().path.is_none());
    }

    #[test]
    fn demo_open_preserves_an_unsaved_project() -> Result<(), Box<dyn std::error::Error>> {
        let context = Context::default();
        let mut app = FretForge::default();
        let project = Project::new(Song::blank());
        app.open_document(Document::new(project));
        let original = app.session.id.unwrap();
        app.request_transition(Transition::Demo, &context);
        assert!(app.pending.is_none());
        assert!(
            app.session(original)
                .unwrap()
                .document
                .as_ref()
                .unwrap()
                .dirty()
        );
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
        assert!(app.preferences.workspace == Workspace::Composer);
        assert!(app.dirty());

        app.request_close_session(app.session.id.unwrap(), &context);
        assert!(app.pending.is_some());
        app.resolve_transition(Decision::Save, &context, |_| false);
        assert!(app.pending.is_some());
        assert!(app.dirty());
        app.resolve_transition(Decision::Cancel, &context, |_| false);
        assert!(app.pending.is_none());
        assert!(app.project().is_some());

        app.request_close_session(app.session.id.unwrap(), &context);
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
        let unsaved = app.session.id.unwrap();
        app.request_transition(Transition::Open(copy), &context);
        assert!(app.pending.is_none());
        assert!(
            app.session(unsaved)
                .unwrap()
                .document
                .as_ref()
                .unwrap()
                .dirty()
        );
        assert_eq!(app.open_sessions().count(), 2);
        assert_eq!(app.project().map(|project| project.id), Some(id));
        assert!(!app.dirty());
        Ok(())
    }

    #[test]
    fn dirty_native_close_is_cancelled_until_confirmed() {
        let context = Context::default();
        let mut app = FretForge::default();
        app.open_document(Document::new(Project::new(Song::blank())));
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
