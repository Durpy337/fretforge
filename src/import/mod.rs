//! Bounded, GUI-independent score import entry points.
pub mod catalog;
mod gpif;
mod gpx;
mod legacy;
mod midi;
mod modern;
mod rhythm;
pub mod songsterr;
pub mod sources;
pub mod workflow;

use std::{collections::HashSet, fmt, fs::File, io::Read, path::Path};

use crate::project::Project;
pub use midi::{
    Diagnostics as MidiDiagnostics, SourceNote as MidiSourceNote, SourceTrack as MidiSourceTrack,
};

pub mod online;
pub mod providers;

pub const MAX_INPUT_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_UNCOMPRESSED_GPX_BYTES: usize = gpx::MAX_DISK;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Gp3,
    Gp4,
    Gp5,
    Gpx,
    Gp,
    Midi,
    SongsterrJson,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    Bcfs,
    Bcfz,
    Zip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarningKind {
    Extension,
    Technique,
    Timing,
    Navigation,
    Instrument,
    Fingering,
    Metadata,
    Reference,
    Assets,
    Controller,
}

#[derive(Debug)]
pub struct Warning {
    pub kind: WarningKind,
    pub message: String,
    pub occurrences: usize,
    pub examples: Vec<String>,
}

#[derive(Debug)]
pub struct TrackSource {
    pub name: String,
    pub strings: Vec<(i8, i8)>,
    pub frets: u8,
    pub capo: i32,
    pub partial_capo: Option<i32>,
    pub program: i32,
    pub percussion: bool,
    pub source_id: Option<i32>,
    pub staff: Option<usize>,
    pub bank: Option<u16>,
}

#[derive(Debug)]
pub struct Asset {
    pub path: String,
    pub bytes: u64,
    pub audio: bool,
}

#[derive(Debug)]
pub struct RecordingSource {
    pub source: Option<String>,
    pub asset_id: Option<String>,
    pub frame_padding: Option<i64>,
}

/// Source recording alignment. It does not affect score playback.
#[derive(Debug)]
pub struct SyncPoint {
    pub measure: usize,
    pub position: f32,
    pub occurrence: u32,
    pub frame: i64,
    pub original_tempo: Option<f64>,
    pub modified_tempo: Option<f64>,
}

#[derive(Debug)]
pub struct NoteSource {
    pub track: usize,
    pub measure: usize,
    pub voice: u16,
    pub beat: i32,
    pub rhythm: i32,
    pub note: i32,
    pub native: uuid::Uuid,
    pub written_offset: u32,
    pub written_duration: u32,
    pub fret: Option<i32>,
    pub string: Option<i32>,
    pub midi: Option<i32>,
    pub velocity: Option<u8>,
    pub slide_flags: Option<i32>,
    pub tie_in: bool,
    pub tie_out: bool,
    pub hammer_origin: bool,
}

#[derive(Debug)]
pub struct Report {
    pub format: Format,
    pub measures: usize,
    pub notes: usize,
    pub tracks: Vec<TrackSource>,
    pub warnings: Vec<Warning>,
    pub container: Option<Container>,
    pub version: Option<String>,
    pub major_version: Option<u8>,
    pub voices: usize,
    pub rests: usize,
    pub tuplets: usize,
    pub partial_measures: usize,
    pub ending_measures: usize,
    pub skipped_files: usize,
    pub assets: Vec<Asset>,
    pub sync_points: Vec<SyncPoint>,
    pub recordings: Vec<RecordingSource>,
    pub note_sources: Vec<NoteSource>,
    pub midi: Option<MidiDiagnostics>,
    pub provider: Option<providers::Metadata>,
}

impl Report {
    fn new(format: Format) -> Self {
        Self {
            format,
            measures: 0,
            notes: 0,
            tracks: Vec::new(),
            warnings: Vec::new(),
            container: None,
            version: None,
            major_version: None,
            voices: 0,
            rests: 0,
            tuplets: 0,
            partial_measures: 0,
            ending_measures: 0,
            skipped_files: 0,
            assets: Vec::new(),
            sync_points: Vec::new(),
            recordings: Vec::new(),
            note_sources: Vec::new(),
            midi: None,
            provider: None,
        }
    }

    fn warn(&mut self, kind: WarningKind, message: &str) {
        self.warning(kind, message).occurrences += 1;
    }

    fn warning(&mut self, kind: WarningKind, message: &str) -> &mut Warning {
        let index = if let Some(index) = self
            .warnings
            .iter()
            .position(|w| w.kind == kind && w.message == message)
        {
            index
        } else {
            self.warnings.push(Warning {
                kind,
                message: message.into(),
                occurrences: 0,
                examples: Vec::new(),
            });
            self.warnings.len() - 1
        };
        &mut self.warnings[index]
    }

    fn technique_at(&mut self, message: &str, location: impl FnOnce() -> String) {
        self.warn_at(WarningKind::Technique, message, location);
    }

    fn warn_at(&mut self, kind: WarningKind, message: &str, location: impl FnOnce() -> String) {
        let warning = self.warning(kind, message);
        warning.occurrences += 1;
        if warning.examples.len() < 3 {
            warning.examples.push(location());
        }
    }
}

pub struct Imported {
    pub project: Project,
    pub report: Report,
}

#[derive(Debug)]
pub enum ImportError {
    Io(std::io::Error),
    UnsupportedFormat,
    UnsupportedMidi(&'static str),
    MalformedMidi(String),
    MalformedSongsterr(String),
    Limit(&'static str),
    Malformed(String),
    InvalidScore(String),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "Could not read the score: {error}"),
            Self::UnsupportedFormat => {
                f.write_str("Expected a Guitar Pro 3–8 score or Standard MIDI File.")
            }
            Self::UnsupportedMidi(message) => write!(f, "Unsupported MIDI file: {message}"),
            Self::MalformedMidi(message) => write!(f, "Malformed MIDI file: {message}"),
            Self::MalformedSongsterr(message) => write!(f, "Invalid Songsterr JSON: {message}"),
            Self::Limit(resource) => write!(f, "Import limit exceeded: {resource}."),
            Self::Malformed(message) => write!(f, "Malformed Guitar Pro score: {message}"),
            Self::InvalidScore(message) => {
                write!(f, "Score cannot be represented in FretForge: {message}")
            }
        }
    }
}

impl std::error::Error for ImportError {}

impl Format {
    pub fn from_extension(extension: &str) -> Option<Self> {
        match extension.to_ascii_lowercase().as_str() {
            "gp3" => Some(Self::Gp3),
            "gp4" => Some(Self::Gp4),
            "gp5" => Some(Self::Gp5),
            "gpx" => Some(Self::Gpx),
            "gp" => Some(Self::Gp),
            "mid" | "midi" => Some(Self::Midi),
            _ => None,
        }
    }

    pub fn detect(data: &[u8]) -> Result<Self, ImportError> {
        if data.starts_with(b"MThd") {
            midi::header(data)?;
            return Ok(Self::Midi);
        }
        if modern::is_zip(data) {
            let score = modern::read(data)?;
            gpif::probe(&score.xml)?;
            return Ok(Self::Gp);
        }
        if data.starts_with(b"BCFS") || data.starts_with(b"BCFZ") {
            return Ok(Self::Gpx);
        }
        let header = data
            .get(..31)
            .ok_or_else(|| ImportError::Malformed("truncated header".into()))?;
        let name = header
            .get(1..=usize::from(header[0]))
            .ok_or(ImportError::UnsupportedFormat)?;
        match name {
            b"FICHIER GUITAR PRO v3.00" => Ok(Self::Gp3),
            b"FICHIER GUITAR PRO v4.00" | b"FICHIER GUITAR PRO v4.06" => Ok(Self::Gp4),
            b"FICHIER GUITAR PRO v5.00" | b"FICHIER GUITAR PRO v5.10" => Ok(Self::Gp5),
            _ => Err(ImportError::UnsupportedFormat),
        }
    }
}

pub fn load(path: &Path) -> Result<Imported, ImportError> {
    let bytes = read_input(path)?;
    import(&bytes, path.file_name().and_then(|s| s.to_str()))
}

/// Read a local input through the same signature-specific cap as the importer.
pub fn read_input(path: &Path) -> Result<Vec<u8>, ImportError> {
    let mut file = File::open(path).map_err(ImportError::Io)?;
    let mut bytes = Vec::new();
    (&mut file)
        .take(4)
        .read_to_end(&mut bytes)
        .map_err(ImportError::Io)?;
    let limit = input_limit(&bytes);
    file.take((limit + 1 - bytes.len()) as u64)
        .read_to_end(&mut bytes)
        .map_err(ImportError::Io)?;
    Ok(bytes)
}

fn input_limit(prefix: &[u8]) -> usize {
    if modern::is_zip(prefix) {
        modern::MAX_INPUT
    } else if prefix.starts_with(b"MThd") {
        midi::MAX_INPUT
    } else if prefix.starts_with(b"BCFS") {
        gpx::MAX_DISK
    } else {
        MAX_INPUT_BYTES
    }
}

/// Uses the header to select a parser. The filename is an optional diagnostic hint.
pub fn import(data: &[u8], filename: Option<&str>) -> Result<Imported, ImportError> {
    let zip = modern::is_zip(data);
    if data.len() > MAX_INPUT_BYTES
        && !zip
        && !data.starts_with(b"BCFS")
        && !data.starts_with(b"MThd")
    {
        return Err(ImportError::Limit("2 MiB input"));
    }
    let format = if zip {
        Format::Gp
    } else {
        Format::detect(data)?
    };
    let mut report = Report::new(format);
    if matches!(format, Format::Gp3 | Format::Gp4 | Format::Gp5) {
        // The legacy detector has already checked the length and header text.
        report.version = std::str::from_utf8(&data[1..=usize::from(data[0])])
            .ok()
            .and_then(|header| header.strip_prefix("FICHIER GUITAR PRO v"))
            .map(str::to_owned);
    }
    if let Some(extension) = filename
        .and_then(|name| Path::new(name).extension())
        .and_then(|ext| ext.to_str())
        && Format::from_extension(extension) != Some(format)
    {
        report.warn(
            WarningKind::Extension,
            "The extension differs from the detected score format.",
        );
    }
    let project = if zip {
        let score = modern::read(data)?;
        report.container = Some(Container::Zip);
        report.assets = score.assets;
        report.skipped_files = report.assets.len();
        if report.skipped_files != 0 {
            report.warn(
                WarningKind::Assets,
                "Non-score ZIP entries were inventoried without decoding or activation.",
            );
        }
        gpif::convert(&score.xml, &mut report)?
    } else if format == Format::Gpx {
        let (container, xml, skipped) = gpx::read(data)?;
        report.container = Some(container);
        report.skipped_files = skipped;
        if skipped != 0 {
            report.warn(
                WarningKind::Assets,
                "Embedded GPX files other than score.gpif were ignored.",
            );
        }
        gpif::convert(&xml, &mut report)?
    } else if format == Format::Midi {
        midi::convert(data, filename, &mut report)?
    } else {
        let source = std::panic::catch_unwind(|| legacy::parse(data, format))
            .map_err(|_| malformed("parser rejected an inconsistent structure"))??;
        legacy::convert(source, &mut report)?
    };
    validated(project, report)
}

fn validated(project: Project, mut report: Report) -> Result<Imported, ImportError> {
    project
        .validate()
        .map_err(|error| ImportError::InvalidScore(error.to_string()))?;
    if project
        .song
        .measures
        .iter()
        .any(|measure| !measure.ending_passes.is_empty())
        && let Err(reason) = crate::audio::repeats::PlaybackMap::expanded(
            &project.song,
            &crate::transport::Timeline::new(&project.song),
        )
    {
        report.warn_at(
            WarningKind::Navigation,
            "Alternate ending playback is unavailable for this repeat structure.",
            || reason.into(),
        );
    }
    for measure in &project.song.measures {
        report.partial_measures += usize::from(measure.length_ticks.is_some());
        report.ending_measures += usize::from(!measure.ending_passes.is_empty());
    }
    for track in &project.song.tracks {
        report.tuplets += track.tuplets.len();
        report.voices += track
            .events
            .iter()
            .map(|event| event.voice)
            .collect::<HashSet<_>>()
            .len();
        report.rests += track
            .events
            .iter()
            .filter(|event| matches!(event.kind, crate::music::EventKind::Rest))
            .count();
    }
    Ok(Imported { project, report })
}

fn malformed(message: impl Into<String>) -> ImportError {
    ImportError::Malformed(message.into())
}
mod grace;
mod technique;
