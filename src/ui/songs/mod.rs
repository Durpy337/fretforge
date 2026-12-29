//! The user's own songs: what the Home and Library pages know about each saved file.

mod home;
mod library;

use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, TryRecvError, channel},
    time::{SystemTime, UNIX_EPOCH},
};

use eframe::egui::{Context, Event};
use fretforge::project::{Project, ProjectError};
use serde::{Deserialize, Serialize};

use super::{
    FretForge, design,
    import_dialog::{tempo, tuning_name},
    preferences::{Preferences, Workspace},
    projects::recent_label,
};

/// How many songs the Library remembers.
const LIMIT: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub(super) enum Order {
    #[default]
    LastOpened,
    Title,
    Artist,
}

impl Order {
    const ALL: [Self; 3] = [Self::LastOpened, Self::Title, Self::Artist];

    fn label(self) -> &'static str {
        match self {
            Self::LastOpened => "Last opened",
            Self::Title => "Title",
            Self::Artist => "Artist",
        }
    }
}

struct Part {
    name: String,
    tuning: Option<String>,
}

/// What the pages show about a song. The song itself is not kept.
pub(super) struct Facts {
    title: String,
    artist: String,
    album: String,
    description: String,
    contributors: Vec<(String, String)>,
    parts: Vec<Part>,
    measures: usize,
    tempo: Option<String>,
    meter: Option<String>,
    recordings: usize,
    /// Everything the search field looks through, in lower case.
    words: String,
}

impl Facts {
    fn of(project: &Project) -> Self {
        let song = &project.song;
        let parts: Vec<_> = song
            .tracks
            .iter()
            .map(|track| Part {
                name: track.name.clone(),
                tuning: track.instrument.tuning.as_ref().map(tuning_name),
            })
            .collect();
        let mut words = vec![song.title.as_str(), &song.artist, &song.album];
        for part in &parts {
            words.push(&part.name);
            words.extend(part.tuning.as_deref());
        }
        let words = words.join("\n").to_lowercase();
        Self {
            title: song.title.trim().to_owned(),
            artist: song.artist.trim().to_owned(),
            album: song.album.trim().to_owned(),
            description: song.description.trim().to_owned(),
            contributors: song
                .contributors
                .iter()
                .map(|person| (person.role.clone(), person.name.clone()))
                .collect(),
            parts,
            measures: song.measures.len(),
            tempo: song.tempos.first().map(|first| tempo(first.milli_bpm)),
            meter: song
                .measures
                .first()
                .map(|first| format!("{}/{}", first.meter.beats, first.meter.denominator)),
            recordings: project.recordings.len(),
            words,
        }
    }

    /// Artist, number of tracks and first tuning, as far as the song has them.
    fn detail(&self) -> String {
        let tuning = self.parts.iter().find_map(|part| part.tuning.clone());
        [
            Some(self.artist.clone()).filter(|artist| !artist.is_empty()),
            Some(design::count(self.parts.len(), "track")),
            tuning,
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
    }

    /// Length, starting tempo and time signature.
    fn chips(&self) -> Vec<String> {
        let mut chips = vec![design::count(self.measures, "measure")];
        chips.extend(self.tempo.clone());
        chips.extend(self.meter.clone());
        chips
    }
}

enum State {
    Ready(Box<Facts>),
    Missing,
    Unreadable(String),
}

/// Changes whenever a file is written again.
type Stamp = (SystemTime, u64);

struct Entry {
    stamp: Option<Stamp>,
    state: State,
}

impl Entry {
    fn read(path: &Path, stamp: io::Result<Stamp>) -> Self {
        let missing = |error: &io::Error| error.kind() == io::ErrorKind::NotFound;
        let state = match &stamp {
            Err(error) if missing(error) => State::Missing,
            Err(error) => State::Unreadable(error.to_string()),
            Ok(_) => match Project::load(path) {
                Ok(project) => State::Ready(Box::new(Facts::of(&project))),
                Err(ProjectError::Io(error)) if missing(&error) => State::Missing,
                Err(error) => State::Unreadable(error.to_string()),
            },
        };
        Self {
            stamp: stamp.ok(),
            state,
        }
    }
}

fn stamp(path: &Path) -> io::Result<Stamp> {
    let data = path.metadata()?;
    Ok((data.modified()?, data.len()))
}

/// Reads the songs of the list in the background, and again only when a file has changed.
#[derive(Default)]
pub(super) struct Songs {
    entries: HashMap<PathBuf, Entry>,
    results: Option<Receiver<(PathBuf, Entry)>>,
    /// The page and the list of the last reading.
    read: Option<(Workspace, Vec<PathBuf>, HashMap<PathBuf, u64>)>,
    query: String,
    selected: Option<PathBuf>,
    focus_row: Option<usize>,
    reset_scroll: bool,
}

impl Songs {
    fn facts(&self, path: &Path) -> Option<&Facts> {
        match &self.entries.get(path)?.state {
            State::Ready(facts) => Some(facts),
            _ => None,
        }
    }

    /// The song's title, or the name of its file.
    fn title(&self, path: &Path) -> String {
        self.facts(path)
            .map(|facts| facts.title.clone())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| recent_label(path))
    }

    fn missing(&self, path: &Path) -> bool {
        let entry = self.entries.get(path);
        entry.is_some_and(|entry| matches!(entry.state, State::Missing))
    }

    fn broken(&self, path: &Path) -> bool {
        let entry = self.entries.get(path);
        entry.is_some_and(|entry| !matches!(entry.state, State::Ready(_)))
    }

    fn detail(&self, path: &Path) -> String {
        match self.entries.get(path).map(|entry| &entry.state) {
            Some(State::Ready(facts)) => facts.detail(),
            Some(State::Missing) => "File not found".into(),
            Some(State::Unreadable(_)) => "This file cannot be read".into(),
            None if self.results.is_some() => "Reading…".into(),
            None => String::new(),
        }
    }

    /// Starts over when another page is shown, so that coming back checks the files again.
    pub(super) fn page_shown(&mut self, page: Workspace) {
        if !matches!(page, Workspace::Home | Workspace::Library) {
            self.read = None;
        }
    }

    fn update(&mut self, ctx: &Context, page: Workspace, prefs: &Preferences) {
        let returned = ctx.input(|input| input.events.contains(&Event::WindowFocused(true)));
        let current = self.read.as_ref().is_some_and(|(shown, paths, opened)| {
            (*shown, paths, opened) == (page, &prefs.recent_projects, &prefs.last_opened)
        });
        if returned || !current {
            let list = prefs.recent_projects.clone();
            self.read = Some((page, list.clone(), prefs.last_opened.clone()));
            self.entries.retain(|path, _| list.contains(path));
            self.start(ctx.clone(), list);
        }
        let Some(results) = &self.results else {
            return;
        };
        loop {
            match results.try_recv() {
                Ok((path, entry)) => {
                    self.entries.insert(path, entry);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.results = None;
                    break;
                }
            }
        }
    }

    fn start(&mut self, ctx: Context, paths: Vec<PathBuf>) {
        let known: Vec<_> = paths
            .into_iter()
            .map(|path| {
                let stamp = self.entries.get(&path).and_then(|entry| entry.stamp);
                (path, stamp)
            })
            .collect();
        // An earlier reading stops when its receiver is gone.
        let (sender, results) = channel();
        let work = move || {
            for (path, known) in known {
                let stamp = stamp(&path);
                if known.is_some() && stamp.as_ref().ok() == known.as_ref() {
                    continue;
                }
                let entry = Entry::read(&path, stamp);
                if sender.send((path, entry)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            drop(sender);
            ctx.request_repaint();
        };
        let worker = std::thread::Builder::new().name("song list".into());
        self.results = worker.spawn(work).is_ok().then_some(results);
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

/// How long ago something was, such as "2 days ago".
fn ago(then: u64, now: u64) -> String {
    const HOUR: u64 = 3_600;
    const DAY: u64 = 24 * HOUR;
    let seconds = now.saturating_sub(then);
    let (number, noun) = match seconds {
        0..60 => return "Just now".into(),
        60..HOUR => (seconds / 60, "minute"),
        HOUR..DAY => (seconds / HOUR, "hour"),
        _ => match seconds / DAY {
            days @ 0..14 => (days, "day"),
            days @ 14..61 => (days / 7, "week"),
            days @ 61..730 => (days * 12 / 365, "month"),
            days => (days / 365, "year"),
        },
    };
    format!("{} ago", design::count(number, noun))
}

impl Preferences {
    /// Puts a song that was opened or saved at the top of the list.
    pub(super) fn remember(&mut self, path: PathBuf) {
        self.recent_projects.retain(|recent| *recent != path);
        self.last_opened.insert(path.clone(), now());
        self.recent_projects.insert(0, path);
        for forgotten in self
            .recent_projects
            .drain(LIMIT.min(self.recent_projects.len())..)
        {
            self.last_opened.remove(&forgotten);
        }
    }

    /// Takes a song off the list. Its file and its practice settings stay.
    fn forget(&mut self, path: &Path) {
        self.recent_projects.retain(|recent| recent != path);
        self.last_opened.remove(path);
    }

    fn opened(&self, path: &Path) -> String {
        self.last_opened
            .get(path)
            .map_or_else(String::new, |&then| ago(then, now()))
    }
}

impl FretForge {
    /// Opens a song of the list on `page`, or in Practice when Home or Library is shown.
    pub(super) fn open_song(&mut self, path: PathBuf, page: Option<Workspace>, ctx: &Context) {
        self.request_transition(super::Transition::Open(path.clone()), ctx);
        if self.session_at_path(&path) != self.session.id || self.session.id.is_none() {
            return;
        }
        let list = matches!(
            self.preferences.workspace,
            Workspace::Home | Workspace::Library
        );
        if let Some(page) = page.or(list.then_some(Workspace::Practice)) {
            self.preferences.workspace = page;
        }
    }
}

#[cfg(test)]
mod tests;
