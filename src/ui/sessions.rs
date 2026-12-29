//! Runtime ownership of open documents. Only the active slot participates in a UI frame.
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Instant,
};

use super::{
    FretForge, PlaybackSource,
    audition::Audition,
    preferences::Workspace,
    projects::Document,
    tab::{Display, Practice, practice_controls::Personal},
    tempo, video,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct SessionId {
    instance: uuid::Uuid,
    opening: u64,
}

#[derive(Default)]
pub(super) struct Session {
    pub id: Option<SessionId>,
    pub document: Option<Document>,
    pub playback: Audition,
    pub source: PlaybackSource,
    pub local_source: PlaybackSource,
    /// Revision of the expanded timing used by the active transport and sync tools.
    pub generation: u64,
    pub personal: Personal,
    pub practice: Practice,
    pub composer: super::tab::Composer,
    pub video: video::Panel,
    pub tempo_editor: Option<tempo::Editor>,
    pub last_import_report: Option<String>,
    pub show_import_report: bool,
    pub last_workspace: Option<Workspace>,
    view: Option<(Workspace, Display)>,
}

/// The active session lives in a separate slot so the renderer can borrow its
/// document and controls independently. Inactive slots own paused state only.
pub(super) struct ProjectManager {
    instance: uuid::Uuid,
    next: u64,
    inactive: BTreeMap<SessionId, Session>,
    order: Vec<SessionId>,
}

impl Default for ProjectManager {
    fn default() -> Self {
        Self {
            instance: uuid::Uuid::new_v4(),
            next: 0,
            inactive: BTreeMap::new(),
            order: Vec::new(),
        }
    }
}

impl FretForge {
    pub(super) fn session(&self, id: SessionId) -> Option<&Session> {
        if self.session.id == Some(id) {
            Some(&self.session)
        } else {
            self.projects.inactive.get(&id)
        }
    }

    pub(super) fn session_mut(&mut self, id: SessionId) -> Option<&mut Session> {
        if self.session.id == Some(id) {
            Some(&mut self.session)
        } else {
            self.projects.inactive.get_mut(&id)
        }
    }

    pub(super) fn open_sessions(&self) -> impl Iterator<Item = (SessionId, &Document)> {
        self.projects
            .order
            .iter()
            .filter_map(|&id| Some((id, self.session(id)?.document.as_ref()?)))
    }

    pub(super) fn tab_order(&self) -> &[SessionId] {
        &self.projects.order
    }

    pub(super) fn reorder_tab(&mut self, id: SessionId, boundary: usize) {
        let order = &mut self.projects.order;
        if let Some(from) = order.iter().position(|&candidate| candidate == id) {
            let boundary = boundary.min(order.len());
            let to = boundary - usize::from(from < boundary);
            if from != to {
                order.remove(from);
                order.insert(to, id);
            }
        }
    }

    pub(super) fn dirty_sessions(&self) -> impl Iterator<Item = SessionId> + '_ {
        self.open_sessions()
            .filter_map(|(id, doc)| doc.dirty().then_some(id))
    }

    pub(super) fn session_at_path(&self, path: &Path) -> Option<SessionId> {
        let target = path_key(path);
        self.open_sessions().find_map(|(id, document)| {
            document
                .path
                .as_deref()
                .filter(|path| path_key(path) == target)
                .map(|_| id)
        })
    }

    pub(super) fn insert_session(&mut self, document: Document) -> SessionId {
        if let Some(existing) = document
            .path
            .as_deref()
            .and_then(|path| self.session_at_path(path))
        {
            return existing;
        }
        self.projects.next = self
            .projects
            .next
            .checked_add(1)
            .expect("project session IDs exhausted");
        let id = SessionId {
            instance: self.projects.instance,
            opening: self.projects.next,
        };
        let personal = document
            .path
            .as_deref()
            .and_then(|path| self.preferences.file_personal.get(&path_key(path)))
            .or_else(|| {
                (document.path.is_some() || !document.dirty())
                    .then(|| self.preferences.personal.get(&document.project.id))
                    .flatten()
            })
            .cloned()
            .unwrap_or_default();
        self.projects.order.push(id);
        self.projects.inactive.insert(
            id,
            Session {
                id: Some(id),
                document: Some(document),
                personal,
                source: PlaybackSource::score(self.preferences.audio.silent),
                local_source: PlaybackSource::score(self.preferences.audio.silent),
                ..Session::default()
            },
        );
        id
    }

    pub(super) fn activate_session(&mut self, id: SessionId) -> bool {
        if self.session.id == Some(id) {
            return true;
        }
        let Some(next) = self.projects.inactive.remove(&id) else {
            return false;
        };
        self.swap_session(next);
        true
    }

    /// Apply a close decision after every selected document has passed the guard.
    pub(super) fn remove_sessions(&mut self, targets: &[SessionId]) {
        let closing: std::collections::BTreeSet<_> = targets.iter().copied().collect();
        if let Some(active) = self.session.id.filter(|id| closing.contains(id)) {
            let order = &self.projects.order;
            let index = order
                .iter()
                .position(|&id| id == active)
                .expect("active tab has a position");
            let next = order[index + 1..]
                .iter()
                .chain(order[..index].iter().rev())
                .find(|id| !closing.contains(id))
                .copied();
            if let Some(next) = next {
                self.activate_session(next);
            } else {
                self.swap_session(Session::default());
                self.preferences.workspace = Workspace::Home;
            }
        }
        self.projects.order.retain(|id| !closing.contains(id));
        for id in targets {
            self.projects.inactive.remove(id);
        }
    }

    fn swap_session(&mut self, mut next: Session) {
        let now = Instant::now();
        self.session.playback.park(now);
        self.capture_practice();
        self.reference.reset_project();
        self.audio_panel.release_preview();
        self.session.video.park();
        next.video.transfer_runtime(&mut self.session.video);
        self.session.practice.park();
        self.session.composer.park();

        // The dialog owns its worker. Cancel before handing the active target to
        // another document. A canceled job remains bounded until it exits.
        self.import_dialog.close();
        self.pending_midi_export = None;
        self.pending = None;
        self.close_prompts.clear();
        self.new_song = None;
        self.command = None;
        self.open_recent = None;
        self.open_demo = false;
        self.project_tabs.cancel_drag();
        self.reset_project_input = true;
        self.notice.clear();

        let incoming_view = next.view.take();
        let first_activation = incoming_view.is_none();
        let (workspace, display) = incoming_view.unwrap_or_else(|| {
            (
                self.preferences.workspace,
                self.preferences.tablature.clone(),
            )
        });
        let previous_workspace = std::mem::replace(&mut self.preferences.workspace, workspace);
        let previous_display = std::mem::replace(&mut self.preferences.tablature, display);
        let mut previous = std::mem::replace(&mut self.session, next);
        previous.view = Some((previous_workspace, previous_display));
        if let Some(id) = previous.id {
            self.projects.inactive.insert(id, previous);
        }
        let song = self.session.document.as_ref().map(|doc| &doc.project.song);
        let has_song = song.is_some();
        if first_activation {
            self.session.playback.load_song(song);
            self.restore_practice();
        }
        self.session_audio_pending = has_song && self.session.source != PlaybackSource::YouTube;
    }

    pub(super) fn prepare_active_audio(&mut self) {
        if std::mem::take(&mut self.session_audio_pending) {
            let mut settings = self.preferences.audio.clone();
            settings.silent = self.session.source == PlaybackSource::Silent;
            self.session.playback.resume_local(
                self.session.document.as_ref().map(|doc| &doc.project.song),
                settings,
            );
        }
    }
}

pub(super) fn project_scope(
    ui: &mut eframe::egui::Ui,
    id: Option<SessionId>,
    body: impl FnOnce(&mut eframe::egui::Ui),
) {
    ui.push_id(id, body);
}

/// Canonicalization resolves existing symlinks, directory aliases and Windows
/// path spellings. Resolve the parent when the proposed save name is new.
pub(in crate::ui) fn path_key(path: &Path) -> PathBuf {
    if let Ok(existing) = path.canonicalize() {
        return existing;
    }
    if let Some((parent, name)) = path.parent().zip(path.file_name())
        && let Ok(parent) = parent.canonicalize()
    {
        return parent.join(name);
    }
    path.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{self, Context};
    use fretforge::{music::Song, project::Project, transport::State};

    #[test]
    fn measure_paused_session_activation_with_demo_rosters() {
        let demo = Project::from_bytes(include_bytes!(
            "../../tests/fixtures/switchyard-study.ffsong"
        ))
        .unwrap();
        for count in [1, 5, 10] {
            let mut app = FretForge::default();
            let ids = (0..count)
                .map(|_| app.insert_session(Document::new(demo.clone())))
                .collect::<Vec<_>>();
            for id in &ids {
                assert!(app.activate_session(*id));
            }
            let mut samples = Vec::new();
            for i in 0..200 {
                let start = Instant::now();
                assert!(app.activate_session(ids[i % count]));
                samples.push(start.elapsed());
            }
            samples.sort_unstable();
            assert_eq!(app.open_sessions().count(), count);
            println!(
                "{count} open demo sessions, {} samples: median {:?}, p95 {:?}",
                samples.len(),
                samples[100],
                samples[189]
            );
        }
    }

    #[test]
    fn session_activation_parks_playing_transport_and_clears_pending_ui_work() {
        let mut app = FretForge::default();
        let a = app.insert_session(Document::new(Project::new(Song::blank())));
        let b = app.insert_session(Document::new(Project::new(Song::blank())));
        app.activate_session(a);
        let now = Instant::now();
        // Use the real transport with no CPAL device.
        app.session
            .playback
            .resume_local(None, app.preferences.audio.clone());
        app.session.playback.seek(480, now);
        app.session.playback.play(now);
        assert_eq!(app.session.playback.state(), State::Playing);
        app.import_dialog.open(None);
        app.session.video.request("M7lc1UVf-VE".to_owned());
        app.session.source = PlaybackSource::YouTube;
        assert!(app.activate_session(b));
        let first = app.session(a).unwrap();
        assert_eq!(first.playback.state(), State::Paused);
        assert!(!first.playback.training);
        assert!(first.playback.output().is_none() && !first.playback.pending_setup());
        assert!(!first.video.wants_video());
        assert!(!app.import_dialog.is_open());
        assert!(app.reset_project_input && app.session_audio_pending);
        app.activate_session(a);
        assert!(app.session.source == PlaybackSource::YouTube);
        assert!(!app.session_audio_pending);
        assert!(!app.session.video.wants_video());
        assert_eq!(app.session.playback.state(), State::Paused);
        assert!(app.session.playback.occurrence(Instant::now()).1 >= 480.0);
    }

    #[test]
    fn egui_editor_state_is_scoped_to_the_runtime_session() {
        let mut app = FretForge::default();
        let project = Project::new(Song::blank());
        let a = app.insert_session(Document::new(project.clone()));
        let b = app.insert_session(Document::new(project));
        let ctx = Context::default();
        let mut original = None;
        for (session, text) in [(a, "first"), (b, "second"), (a, "first")] {
            app.activate_session(session);
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    project_scope(ui, app.session.id, |ui| {
                        let field = ui.make_persistent_id("tempo_draft");
                        if session == b {
                            assert_ne!(original, Some(field));
                            assert!(ui.data(|data| data.get_temp::<String>(field)).is_none());
                        } else if let Some(original) = original {
                            assert_eq!(original, field);
                            assert_eq!(
                                ui.data(|data| data.get_temp::<String>(field)).as_deref(),
                                Some("first")
                            );
                        } else {
                            original = Some(field);
                        }
                        ui.data_mut(|data| data.insert_temp(field, text.to_owned()));
                    });
                });
            });
        }
    }
}
