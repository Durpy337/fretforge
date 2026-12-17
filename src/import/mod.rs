//! Bounded, GUI-independent score import entry points.
mod gpif;
mod gpx;
mod legacy;

use std::{collections::HashSet, fmt, fs::File, io::Read, path::Path};

use crate::project::Project;

pub const MAX_INPUT_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_UNCOMPRESSED_GPX_BYTES: usize = gpx::MAX_DISK;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Gp3,
    Gp4,
    Gp5,
    Gpx,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    Bcfs,
    Bcfz,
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
    pub program: i32,
    pub percussion: bool,
    pub source_id: Option<i32>,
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
    pub voices: usize,
    pub rests: usize,
    pub skipped_files: usize,
    pub note_sources: Vec<NoteSource>,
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
            voices: 0,
            rests: 0,
            skipped_files: 0,
            note_sources: Vec::new(),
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
    Limit(&'static str),
    Malformed(String),
    InvalidScore(String),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "Could not read the score: {error}"),
            Self::UnsupportedFormat => {
                f.write_str("Expected a Guitar Pro 3, 4, 5 or 6 (GPX) score.")
            }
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
            _ => None,
        }
    }

    pub fn detect(data: &[u8]) -> Result<Self, ImportError> {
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
    let mut file = File::open(path).map_err(ImportError::Io)?;
    let mut bytes = Vec::new();
    (&mut file)
        .take(4)
        .read_to_end(&mut bytes)
        .map_err(ImportError::Io)?;
    let limit = if bytes == b"BCFS" {
        gpx::MAX_DISK
    } else {
        MAX_INPUT_BYTES
    };
    file.take((limit + 1 - bytes.len()) as u64)
        .read_to_end(&mut bytes)
        .map_err(ImportError::Io)?;
    import(&bytes, path.file_name().and_then(|s| s.to_str()))
}

/// Uses the header to select a parser. The filename is an optional diagnostic hint.
pub fn import(data: &[u8], filename: Option<&str>) -> Result<Imported, ImportError> {
    let uncompressed = data.starts_with(b"BCFS");
    if data.len() > MAX_INPUT_BYTES && !uncompressed {
        return Err(ImportError::Limit("2 MiB input"));
    }
    let format = Format::detect(data)?;
    let mut report = Report::new(format);
    if let Some(extension) = filename
        .and_then(|name| Path::new(name).extension())
        .and_then(|ext| ext.to_str())
        && Format::from_extension(extension) != Some(format)
    {
        report.warn(
            WarningKind::Extension,
            "The extension differs from the Guitar Pro header.",
        );
    }
    let project = if format == Format::Gpx {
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
    } else {
        let source = std::panic::catch_unwind(|| legacy::parse(data, format))
            .map_err(|_| malformed("parser rejected an inconsistent structure"))??;
        legacy::convert(source, &mut report)?
    };
    project
        .validate()
        .map_err(|error| ImportError::InvalidScore(error.to_string()))?;
    for track in &project.song.tracks {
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
