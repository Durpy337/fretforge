use std::{
    collections::{BTreeMap, HashSet},
    error::Error,
    fmt,
    fs::{self, File},
    io::{self, BufReader, Cursor, Read, Seek, Write},
    path::Path,
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tempfile::NamedTempFile;
use uuid::Uuid;
use zip::{CompressionMethod, ZipArchive, ZipWriter, result::ZipError, write::SimpleFileOptions};

use crate::{
    music::{Attribution, ValidationError},
    project::{Asset, Project, safe_asset_name},
};

pub const FORMAT_VERSION: u32 = 2;
const FORMAT_NAME: &str = "fretforge.song";
const MANIFEST: &str = "manifest.json";
const SONG: &str = "song.json";
const ARRANGEMENTS: &str = "arrangements.json";
const RECORDINGS: &str = "recordings.json";
const MAX_ENTRIES: usize = 128;
const MIB: u64 = 1024 * 1024;
const MAX_ARCHIVE: u64 = 64 * MIB;
const MAX_EXPANDED: u64 = 128 * MIB;
const MAX_MANIFEST: u64 = MIB;
const MAX_JSON: u64 = 16 * MIB;
const MAX_ASSET: u64 = 32 * MIB;

#[derive(Debug)]
pub enum ProjectError {
    Io(io::Error),
    Zip(ZipError),
    Json {
        entry: &'static str,
        error: serde_json::Error,
    },
    Missing(&'static str),
    InvalidArchive(String),
    UnsupportedVersion(u32),
    InvalidModel(ValidationError),
}

impl fmt::Display for ProjectError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Zip(error) => write!(formatter, "Invalid ZIP archive: {error}"),
            Self::Json { entry, error } => write!(formatter, "Invalid JSON in {entry}: {error}"),
            Self::Missing(entry) => write!(formatter, "Missing project entry {entry}."),
            Self::InvalidArchive(message) => formatter.write_str(message),
            Self::UnsupportedVersion(version) => write!(
                formatter,
                "Project format version {version} is unsupported (supported versions: 1 through {FORMAT_VERSION})."
            ),
            Self::InvalidModel(error) => write!(formatter, "Invalid project data: {error}"),
        }
    }
}

impl Error for ProjectError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Zip(error) => Some(error),
            Self::Json { error, .. } => Some(error),
            Self::InvalidModel(error) => Some(error),
            _ => None,
        }
    }
}
impl From<io::Error> for ProjectError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}
impl From<ZipError> for ProjectError {
    fn from(error: ZipError) -> Self {
        Self::Zip(error)
    }
}
impl From<ValidationError> for ProjectError {
    fn from(error: ValidationError) -> Self {
        Self::InvalidModel(error)
    }
}

#[derive(Deserialize)]
struct FormatHeader {
    format: String,
    format_version: u32,
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    format: String,
    format_version: u32,
    project_id: Uuid,
    application_version: String,
    #[serde(default)]
    assets: Vec<AssetRecord>,
}

#[derive(Serialize, Deserialize)]
struct AssetRecord {
    name: String,
    attribution: Attribution,
}

impl Project {
    pub fn load(path: &Path) -> Result<Self, ProjectError> {
        if !fs::metadata(path)?.is_file() {
            return Err(invalid("The project path must point to a regular file."));
        }
        Self::read_archive(BufReader::new(File::open(path)?))
    }

    /// Opens a bundled or otherwise in-memory project using the same archive validation.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProjectError> {
        Self::read_archive(Cursor::new(bytes))
    }

    fn read_archive(mut file: impl Read + Seek) -> Result<Self, ProjectError> {
        if file.seek(io::SeekFrom::End(0))? > MAX_ARCHIVE {
            return Err(invalid("Project archive exceeds 64 MiB."));
        }
        file.rewind()?;
        let mut archive = ZipArchive::new(file)?;
        validate_structure(&mut archive)?;

        let manifest_bytes = read_entry(&mut archive, MANIFEST)?;
        let header: FormatHeader = decode(MANIFEST, &manifest_bytes)?;
        if header.format != FORMAT_NAME {
            return Err(invalid("The archive is not a FretForge song project."));
        }
        if !(1..=FORMAT_VERSION).contains(&header.format_version) {
            return Err(ProjectError::UnsupportedVersion(header.format_version));
        }
        let names = validate_entries(&mut archive)?;
        let manifest: Manifest = decode(MANIFEST, &manifest_bytes)?;
        if manifest.application_version.trim().is_empty() {
            return Err(invalid("The manifest is missing an application version."));
        }
        let song = decode(SONG, &read_entry(&mut archive, SONG)?)?;
        let arrangements = read_optional(&mut archive, &names, ARRANGEMENTS)?;
        let recordings = read_optional(&mut archive, &names, RECORDINGS)?;
        let mut assets = BTreeMap::new();
        for record in manifest.assets {
            if !safe_asset_name(&record.name) || assets.contains_key(&record.name) {
                return Err(invalid("Invalid or duplicate manifest asset name."));
            }
            let bytes = read_entry(&mut archive, &format!("assets/{}", record.name))?;
            assets.insert(
                record.name,
                Asset {
                    attribution: record.attribution,
                    bytes,
                },
            );
        }
        if names
            .iter()
            .filter(|name| name.starts_with("assets/"))
            .count()
            != assets.len()
        {
            return Err(invalid("The archive contains unlisted assets."));
        }
        let project = Self {
            id: manifest.project_id,
            song,
            arrangements,
            recordings,
            assets,
        };
        project.validate()?;
        Ok(project)
    }

    /// Writes a same-directory temporary ZIP and syncs its contents before publication.
    pub fn save(&self, path: &Path) -> Result<(), ProjectError> {
        self.save_to(path, true)
    }

    /// Publishes a project only if the destination does not already exist.
    pub fn save_new(&self, path: &Path) -> Result<(), ProjectError> {
        self.save_to(path, false)
    }

    fn save_to(&self, path: &Path, replace: bool) -> Result<(), ProjectError> {
        self.validate()?;
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut temporary = NamedTempFile::new_in(parent)?;
        self.write_archive(temporary.as_file_mut())?;
        if temporary.as_file().metadata()?.len() > MAX_ARCHIVE {
            return Err(invalid("Project archive exceeds 64 MiB."));
        }
        temporary.as_file().sync_all()?;
        if replace {
            temporary.persist(path)
        } else {
            temporary.persist_noclobber(path)
        }
        .map_err(|error| error.error)?;
        Ok(())
    }

    fn write_archive(&self, file: &mut File) -> Result<(), ProjectError> {
        let manifest = Manifest {
            format: FORMAT_NAME.into(),
            format_version: FORMAT_VERSION,
            project_id: self.id,
            application_version: env!("CARGO_PKG_VERSION").into(),
            assets: self
                .assets
                .iter()
                .map(|(name, asset)| AssetRecord {
                    name: name.clone(),
                    attribution: asset.attribution.clone(),
                })
                .collect(),
        };
        let mut entries = vec![
            (MANIFEST, encode(MANIFEST, &manifest)?),
            (SONG, encode(SONG, &self.song)?),
        ];
        if !self.arrangements.is_empty() {
            entries.push((ARRANGEMENTS, encode(ARRANGEMENTS, &self.arrangements)?));
        }
        if !self.recordings.is_empty() {
            entries.push((RECORDINGS, encode(RECORDINGS, &self.recordings)?));
        }
        let mut budget = ArchiveBudget::default();
        let mut archive = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, bytes) in entries {
            budget.add(name, bytes.len() as u64)?;
            archive.start_file(name, options)?;
            archive.write_all(&bytes)?;
        }
        for (name, asset) in &self.assets {
            let name = format!("assets/{name}");
            budget.add(&name, asset.bytes.len() as u64)?;
            archive.start_file(name, options)?;
            archive.write_all(&asset.bytes)?;
        }
        archive.finish()?;
        Ok(())
    }
}

#[derive(Default)]
struct ArchiveBudget {
    count: usize,
    expanded: u64,
}

impl ArchiveBudget {
    fn add(&mut self, name: &str, size: u64) -> Result<(), ProjectError> {
        if size > limit(name)? {
            return Err(invalid(format!(
                "Project entry {name} exceeds its decompressed size limit."
            )));
        }
        self.count += 1;
        self.expanded += size;
        if self.count > MAX_ENTRIES || self.expanded > MAX_EXPANDED {
            return Err(invalid(
                "Project exceeds the archive entry count or total decompressed size limit.",
            ));
        }
        Ok(())
    }
}

fn limit(name: &str) -> Result<u64, ProjectError> {
    match name {
        MANIFEST => Ok(MAX_MANIFEST),
        SONG | ARRANGEMENTS | RECORDINGS => Ok(MAX_JSON),
        _ if name.strip_prefix("assets/").is_some_and(safe_asset_name) => Ok(MAX_ASSET),
        _ => Err(invalid("Unexpected or unsafe project entry path.")),
    }
}

fn validate_structure(archive: &mut ZipArchive<impl Read + Seek>) -> Result<(), ProjectError> {
    if archive.len() > MAX_ENTRIES || archive.has_duplicate_names() {
        return Err(invalid(
            "Project has too many entries or duplicate ZIP names.",
        ));
    }
    archive.validate_header_consistency()?;
    if archive.has_overlapping_entries()? {
        return Err(invalid("Project contains overlapping ZIP entries."));
    }
    Ok(())
}

fn validate_entries(
    archive: &mut ZipArchive<impl Read + Seek>,
) -> Result<HashSet<String>, ProjectError> {
    let mut names = HashSet::new();
    let mut folded = HashSet::new();
    let mut budget = ArchiveBudget::default();
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index)?;
        let name = entry.name()?;
        if name.as_bytes() != entry.name_raw()
            || !entry.is_file()
            || entry.encrypted()
            || entry
                .unix_mode()
                .is_some_and(|mode| !matches!(mode & 0o170000, 0 | 0o100000))
            || !matches!(
                entry.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
            || !folded.insert(name.to_ascii_lowercase())
        {
            return Err(invalid(
                "Project contains an unsafe, duplicate or unsupported ZIP entry.",
            ));
        }
        budget.add(&name, entry.size())?;
        names.insert(name.into_owned());
    }
    Ok(names)
}

fn read_entry(
    archive: &mut ZipArchive<impl Read + Seek>,
    name: &str,
) -> Result<Vec<u8>, ProjectError> {
    let entry = match archive.by_name(name) {
        Ok(entry) => entry,
        Err(ZipError::FileNotFound) => {
            return Err(match name {
                MANIFEST => ProjectError::Missing(MANIFEST),
                SONG => ProjectError::Missing(SONG),
                _ => invalid(format!("Missing project entry {name}.")),
            });
        }
        Err(error) => return Err(error.into()),
    };
    let size = entry.size();
    if size > limit(name)? {
        return Err(invalid(format!(
            "Project entry {name} exceeds its decompressed size limit."
        )));
    }
    let mut bytes = Vec::new();
    entry.take(size + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size {
        return Err(invalid(format!(
            "Project entry {name} does not match its declared decompressed size."
        )));
    }
    Ok(bytes)
}

fn read_optional<T: Default + DeserializeOwned>(
    archive: &mut ZipArchive<impl Read + Seek>,
    names: &HashSet<String>,
    name: &'static str,
) -> Result<T, ProjectError> {
    if names.contains(name) {
        decode(name, &read_entry(archive, name)?)
    } else {
        Ok(T::default())
    }
}

fn decode<T: DeserializeOwned>(entry: &'static str, bytes: &[u8]) -> Result<T, ProjectError> {
    serde_json::from_slice(bytes).map_err(|error| ProjectError::Json { entry, error })
}

fn encode(entry: &'static str, value: &impl Serialize) -> Result<Vec<u8>, ProjectError> {
    serde_json::to_vec(value).map_err(|error| ProjectError::Json { entry, error })
}

fn invalid(message: impl Into<String>) -> ProjectError {
    ProjectError::InvalidArchive(message.into())
}
