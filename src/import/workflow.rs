//! Validated import candidates, track selection and bounded background jobs.
use std::{
    borrow::Cow,
    collections::{BTreeSet, HashSet},
    fmt::Write,
    io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
};

use uuid::Uuid;

use crate::{
    arrangement::{self, Mode, Target},
    audio::repeats::PlaybackMap,
    music::{EventKind, Meter},
    project::Project,
    recording::MusicalPosition,
    transport::Timeline,
};

use super::{
    Format, ImportError, Imported, Report,
    providers::{RECORDING_UNKNOWN, RECORDING_WITHOUT_SYNC},
    songsterr::{self, BrowserMetadata},
    sources::{Provenance, SourceId},
};

pub struct Candidate {
    imported: Imported,
    pub provenance: Provenance,
    pub preview: Preview,
    pub retrieved_at: Option<u64>,
}

pub struct Preview {
    pub seconds: f64,
    pub written_duration: bool,
    pub unresolved_navigation: bool,
    pub initial_tempo: u32,
    pub initial_meter: Meter,
    pub tracks: Vec<TrackPreview>,
}

pub struct TrackPreview {
    pub id: Uuid,
    pub notes: usize,
    pub unresolved: usize,
    pub percussion: bool,
    pub can_arrange: bool,
}

pub struct Selection {
    pub tracks: BTreeSet<Uuid>,
    pub guitar: Option<(Uuid, Target)>,
}

pub struct Completed {
    pub source_name: &'static str,
    pub project: Project,
    pub initial_track: Uuid,
    pub guitar: Option<(Uuid, arrangement::Report)>,
    pub warning_count: usize,
    pub compatibility: String,
}

impl Candidate {
    pub fn from_local(path: &Path) -> Result<Self, ImportError> {
        let filename = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        let bytes = super::read_input(path)?;
        Self::from_score_bytes(
            &bytes,
            Provenance {
                source: SourceId::LocalMusic,
                filename,
                origin: None,
            },
        )
    }

    /// Entry point for local bytes or an authorized retriever. No network I/O.
    pub fn from_score_bytes(data: &[u8], mut provenance: Provenance) -> Result<Self, ImportError> {
        provenance.filename = provenance.filename.and_then(|filename| {
            Path::new(&filename)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
        });
        let mut imported = super::import(data, provenance.filename.as_deref())?;
        if let Some(origin) = provenance.origin.as_ref() {
            imported.project.song.attribution.source = origin.clone();
        } else if let Some(filename) = provenance.filename.as_ref() {
            imported.project.song.attribution.source = filename.clone();
        }
        Ok(Self::from_imported(imported, provenance))
    }

    /// Inspect a user-supplied Songsterr JSON document without a network request.
    pub fn from_songsterr_json(data: &[u8]) -> Result<Self, ImportError> {
        Self::from_songsterr_json_with_metadata(data, None)
    }

    pub fn from_songsterr_json_with_metadata(
        data: &[u8],
        metadata: Option<&BrowserMetadata>,
    ) -> Result<Self, ImportError> {
        Ok(Self::from_imported(
            songsterr::interpret_with_metadata(data, metadata)?,
            Provenance {
                source: SourceId::Songsterr,
                filename: None,
                origin: None,
            },
        ))
    }

    pub fn from_songsterr_file(path: &Path) -> Result<Self, ImportError> {
        Self::from_songsterr_file_with_metadata(path, None)
    }

    pub fn from_songsterr_file_with_metadata(
        path: &Path,
        metadata: Option<&BrowserMetadata>,
    ) -> Result<Self, ImportError> {
        let mut candidate =
            Self::from_songsterr_json_with_metadata(&songsterr::read_input(path)?, metadata)?;
        candidate.provenance.filename = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        Ok(candidate)
    }

    fn from_imported(mut imported: Imported, provenance: Provenance) -> Self {
        if imported.report.format == Format::Midi {
            arrangement::place_on_strings(&mut imported.project.song);
        }
        let song = &imported.project.song;
        let timeline = Timeline::new(song);
        let expanded = PlaybackMap::expanded(song, &timeline);
        let preview = Preview {
            written_duration: expanded.is_err(),
            unresolved_navigation: imported
                .report
                .warnings
                .iter()
                .any(|warning| warning.kind == super::WarningKind::Navigation)
                || expanded
                    .as_ref()
                    .is_ok_and(PlaybackMap::unresolved_navigation),
            seconds: expanded.map_or_else(
                |_| PlaybackMap::written(song, &timeline).end(),
                |map| map.end(),
            ),
            initial_tempo: song.tempos[0].milli_bpm,
            initial_meter: song.measures[0].meter,
            tracks: song
                .tracks
                .iter()
                .enumerate()
                .map(|(i, track)| {
                    let percussion = imported
                        .report
                        .tracks
                        .get(i)
                        .is_some_and(|source| source.percussion);
                    let (mut notes, mut unresolved) = (0, 0);
                    for event in &track.events {
                        if let EventKind::Chord(chord) = &event.kind {
                            notes += chord.len();
                            unresolved +=
                                chord.iter().filter(|note| note.fingering.is_none()).count();
                        }
                    }
                    TrackPreview {
                        id: track.id,
                        notes,
                        unresolved,
                        percussion,
                        can_arrange: !percussion
                            && (imported.report.format == Format::Midi
                                || provenance.source == SourceId::GuitarProTabs)
                            && notes > 0,
                    }
                })
                .collect(),
        };
        Self {
            imported,
            provenance,
            preview,
            retrieved_at: None,
        }
    }

    pub(super) fn from_download(
        data: &[u8],
        source: SourceId,
        filename: Option<String>,
        origin: String,
        retrieved_at: Option<u64>,
    ) -> Result<Self, ImportError> {
        let mut candidate = Self::from_score_bytes(
            data,
            Provenance {
                source,
                filename,
                origin: Some(origin.clone()),
            },
        )?;
        candidate.retrieved_at = retrieved_at;
        let mut attribution = format!(
            "{} · {} · {origin}",
            candidate.provenance.source.capability().name,
            candidate.format_name()
        );
        if let Some(timestamp) = retrieved_at {
            let _ = write!(attribution, " · retrieved {timestamp} Unix seconds");
        }
        candidate.imported.project.song.attribution.source = attribution;
        Ok(candidate)
    }

    pub fn project(&self) -> &Project {
        &self.imported.project
    }
    pub fn report(&self) -> &Report {
        &self.imported.report
    }

    pub fn all_tracks(&self) -> BTreeSet<Uuid> {
        self.preview.tracks.iter().map(|track| track.id).collect()
    }

    /// Copies the validated candidate for finalization so a rejected selection can
    /// be corrected without decoding the source again.
    pub fn finish(&self, selection: Selection) -> Result<Completed, ImportError> {
        let invalid = |message: &str| ImportError::InvalidScore(message.into());
        let tracks = selection.tracks;
        if tracks.is_empty() {
            return Err(invalid("Select at least one instrument track."));
        }
        if !tracks.is_subset(&self.all_tracks()) {
            return Err(invalid(
                "A selected track is no longer part of the candidate.",
            ));
        }
        let mut project = self.imported.project.clone();
        if tracks.len() != project.song.tracks.len() {
            project
                .song
                .tracks
                .retain(|track| tracks.contains(&track.id));
            project
                .arrangements
                .retain(|arrangement| tracks.contains(&arrangement.track_id));
            if !project.recordings.is_empty() {
                let notes: HashSet<_> = project
                    .song
                    .tracks
                    .iter()
                    .flat_map(|track| &track.events)
                    .flat_map(|event| match &event.kind {
                        EventKind::Chord(notes) => notes.as_slice(),
                        EventKind::Rest => &[],
                    })
                    .map(|note| note.id)
                    .collect();
                for recording in &mut project.recordings {
                    recording.markers.retain(|marker| match marker.position {
                        MusicalPosition::Note { note_id } => notes.contains(&note_id),
                        _ => true,
                    });
                }
            }
        }
        let mut initial = self
            .preview
            .tracks
            .iter()
            .find(|track| tracks.contains(&track.id) && !track.percussion && track.notes > 0)
            .map(|track| track.id)
            .unwrap_or(project.song.tracks[0].id);
        let guitar = if let Some((track, target)) = selection.guitar {
            if !tracks.contains(&track)
                || !self
                    .preview
                    .tracks
                    .iter()
                    .any(|preview| preview.id == track && preview.can_arrange)
            {
                return Err(invalid("Choose an included melodic track to arrange."));
            }
            let result =
                arrangement::convert(&project.song, track, None, target, Mode::PreservePitch)
                    .map_err(|error| ImportError::InvalidScore(error.to_string()))?;
            let id = result.arrangement.id;
            project.arrangements.push(result.arrangement);
            initial = track;
            Some((id, result.report))
        } else {
            None
        };
        project
            .validate()
            .map_err(|error| ImportError::InvalidScore(error.to_string()))?;
        Ok(Completed {
            source_name: self.provenance.source.capability().name,
            project,
            initial_track: initial,
            guitar,
            warning_count: self.report().warnings.len(),
            compatibility: self.compatibility_text(),
        })
    }

    pub fn format_name(&self) -> &'static str {
        match self.report().format {
            Format::Gp3 => "Guitar Pro 3",
            Format::Gp4 => "Guitar Pro 4",
            Format::Gp5 => "Guitar Pro 5",
            Format::Gpx => "Guitar Pro 6",
            Format::Gp => match self.report().major_version {
                Some(7) => "Guitar Pro 7",
                Some(8) => "Guitar Pro 8",
                _ => "Modern Guitar Pro",
            },
            Format::Midi => "Standard MIDI",
            Format::SongsterrJson => "Songsterr JSON",
        }
    }

    pub fn recording_status(&self) -> Cow<'static, str> {
        let recordings = &self.project().recordings;
        let markers: usize = recordings
            .iter()
            .map(|recording| recording.markers.len())
            .sum();
        if markers > 0 {
            let label = if markers == 1 { "marker" } else { "markers" };
            format!("YouTube reference preserved with {markers} synchronization {label}.").into()
        } else if recordings.is_empty() {
            RECORDING_UNKNOWN.into()
        } else {
            RECORDING_WITHOUT_SYNC.into()
        }
    }

    /// Original-source diagnostics remain useful even after deselecting tracks.
    pub fn compatibility_text(&self) -> String {
        let report = self.report();
        let mut text = format!("{} · {}\n", self.project().song.title, self.format_name());
        if let Some(name) = &self.provenance.filename {
            let _ = writeln!(text, "File: {name}");
        }
        if self.retrieved_at.is_some() || report.provider.is_some() {
            let _ = writeln!(text, "{}", self.project().song.attribution.source);
        }
        if report.provider.is_some() {
            let _ = writeln!(text, "{}", self.recording_status());
        }
        if let Some(version) = &report.version {
            let _ = writeln!(text, "Version: {version}");
        }
        if let Some(container) = report.container {
            let _ = writeln!(text, "Container: {container:?}");
        }
        let _ = writeln!(
            text,
            "{} source tracks · {} measures · {} notes",
            report.tracks.len(),
            report.measures,
            report.notes
        );
        if let Some(midi) = &report.midi {
            let _ = writeln!(
                text,
                "SMF {} · {} PPQ · {} physical tracks · {} MIDI channels · {} rounded boundaries",
                midi.format,
                midi.ppq,
                midi.tracks.len(),
                midi.channel_count,
                midi.rounded_boundaries
            );
            if midi.default_tempo || midi.default_meter {
                let _ = writeln!(
                    text,
                    "Defaults used — tempo: {}, meter: {}.",
                    midi.default_tempo, midi.default_meter
                );
            }
        }
        if report.tuplets + report.partial_measures + report.ending_measures > 0 {
            let _ = writeln!(
                text,
                "{} tuplets · {} partial measures · {} alternate endings",
                report.tuplets, report.partial_measures, report.ending_measures
            );
        }
        for track in &report.tracks {
            let _ = writeln!(
                text,
                "{} · source {:?} · staff {:?} · program {} · bank {:?} · capo {}",
                track.name, track.source_id, track.staff, track.program, track.bank, track.capo
            );
        }
        for asset in &report.assets {
            let _ = writeln!(
                text,
                "Skipped asset: {} ({} bytes)",
                asset.path, asset.bytes
            );
        }
        if !report.sync_points.is_empty() {
            let _ = writeln!(
                text,
                "{} recording sync points in the source report",
                report.sync_points.len()
            );
        }
        for warning in &report.warnings {
            let _ = writeln!(
                text,
                "{:?}: {} ({})",
                warning.kind, warning.message, warning.occurrences
            );
            for location in &warning.examples {
                let _ = writeln!(text, "  {location}");
            }
        }
        text
    }
}

/// At most one task can exist per importer, even while a cancelled task drains.
/// Discarding a job never gives its result back to the caller.
pub struct Worker<T> {
    current: Option<(Receiver<T>, Arc<AtomicBool>)>,
}

impl<T> Default for Worker<T> {
    fn default() -> Self {
        Self { current: None }
    }
}

impl<T: Send + 'static> Worker<T> {
    pub fn busy(&self) -> bool {
        self.current.is_some()
    }

    pub fn draining(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|(_, cancelled)| cancelled.load(Ordering::Relaxed))
    }

    pub fn start(&mut self, task: impl FnOnce() -> T + Send + 'static) -> io::Result<()> {
        self.start_cancellable(move |_| task())
    }

    pub fn start_cancellable(
        &mut self,
        task: impl FnOnce(&AtomicBool) -> T + Send + 'static,
    ) -> io::Result<()> {
        if self.busy() {
            return Err(io::Error::other(
                "Wait for the previous import job to finish.",
            ));
        }
        let (send, receive) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let token = cancelled.clone();
        thread::Builder::new()
            .name("fretforge-import".into())
            .spawn(move || {
                let _ = send.send(task(&token));
            })?;
        self.current = Some((receive, cancelled));
        Ok(())
    }

    pub fn cancel(&mut self) {
        if let Some((_, cancelled)) = &self.current {
            cancelled.store(true, Ordering::Relaxed);
        }
    }

    pub fn poll(&mut self) -> Option<io::Result<T>> {
        let (receive, cancelled) = self.current.as_ref()?;
        let result = match receive.try_recv() {
            Ok(result) => Ok(result),
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(io::Error::other(
                "The import worker stopped before returning a result.",
            )),
        };
        let accepted = !cancelled.load(Ordering::Relaxed);
        self.current = None;
        accepted.then_some(result)
    }
}

impl<T> Drop for Worker<T> {
    fn drop(&mut self) {
        if let Some((_, cancelled)) = &self.current {
            cancelled.store(true, Ordering::Relaxed);
        }
    }
}
