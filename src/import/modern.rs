//! Bounded Guitar Pro ZIP reader. Embedded assets are inventoried without decoding.
use std::{
    collections::HashSet,
    io::{Cursor, Read},
};

use zip::{CompressionMethod, ZipArchive};

use super::{Asset, ImportError, malformed};

pub(super) const MAX_INPUT: usize = 64 * 1024 * 1024;
const MAX_EXPANDED: u64 = 256 * 1024 * 1024;
const MAX_ENTRY: u64 = 128 * 1024 * 1024;
/// The score text of a long song with many tracks passes 4 MiB.
pub(super) const MAX_XML: u64 = 100 * 1024 * 1024;
const MAX_ENTRIES: usize = 256;
const MAX_DIRECTORY: usize = 2 * 1024 * 1024;
const SCORE: &str = "Content/score.gpif";

pub(super) struct Score {
    pub xml: Vec<u8>,
    pub assets: Vec<Asset>,
}

pub(super) fn is_zip(data: &[u8]) -> bool {
    data.starts_with(b"PK\x03\x04") || data.starts_with(b"PK\x05\x06")
}

pub(super) fn read(data: &[u8]) -> Result<Score, ImportError> {
    if data.len() > MAX_INPUT {
        return Err(ImportError::Limit("64 MiB Guitar Pro ZIP"));
    }
    let (count, directory) = directory_bounds(data)?;
    let zip_error = |error: zip::result::ZipError| malformed(format!("Guitar Pro ZIP: {error}"));
    let mut archive = ZipArchive::new(Cursor::new(data)).map_err(zip_error)?;
    if archive.len() > MAX_ENTRIES {
        return Err(ImportError::Limit("256 Guitar Pro ZIP entries"));
    }
    if archive.has_duplicate_names() {
        return Err(malformed("duplicate Guitar Pro ZIP names"));
    }
    if archive.len() != count
        || archive.central_directory_start() != directory as u64
        || archive.offset() != 0
    {
        return Err(malformed(
            "Guitar Pro ZIP directory does not match end record",
        ));
    }
    archive.validate_header_consistency().map_err(zip_error)?;
    if archive.has_overlapping_entries().map_err(zip_error)? {
        return Err(malformed("overlapping Guitar Pro ZIP entries"));
    }
    let mut names = HashSet::new();
    let mut available = false;
    let mut total = 0;
    let mut assets = Vec::new();
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index).map_err(zip_error)?;
        let name = entry.name().map_err(zip_error)?;
        let directory = entry.is_dir();
        let path = name.strip_suffix('/').unwrap_or(&name);
        if name.as_bytes() != entry.name_raw()
            || path.len() > 1024
            || path.contains(['\\', ':'])
            || path.chars().any(char::is_control)
            || path.split('/').any(|part| {
                part.is_empty() || matches!(part, "." | "..") || part.ends_with(['.', ' '])
            })
            || !names.insert(path.to_lowercase())
            || entry.encrypted()
            || entry.unix_mode().is_some_and(|mode| {
                let kind = mode & 0o170000;
                kind != 0 && kind != if directory { 0o040000 } else { 0o100000 }
            })
            || !matches!(
                entry.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
            || (directory && entry.size() != 0)
        {
            return Err(malformed(
                "unsafe, duplicate or unsupported Guitar Pro ZIP entry",
            ));
        }
        let size = entry.size();
        total += size.min(MAX_EXPANDED + 1);
        if size > entry.compressed_size().saturating_mul(512) {
            return Err(ImportError::Limit("512:1 Guitar Pro ZIP ratio"));
        }
        if path == SCORE && size > MAX_XML {
            return Err(ImportError::Limit("100 MiB Guitar Pro score"));
        }
        if total > MAX_EXPANDED || size > MAX_ENTRY {
            return Err(ImportError::Limit("Guitar Pro ZIP expanded size"));
        }
        if directory {
            continue;
        }
        if path == SCORE {
            available = true;
        } else if !matches!(path, "VERSION" | "Content/VERSION") {
            let audio = matches!(
                path.rsplit_once('.')
                    .map(|(_, ext)| ext.to_ascii_lowercase())
                    .as_deref(),
                Some("wav" | "mp3" | "ogg" | "opus" | "flac" | "m4a" | "aac" | "aif" | "aiff")
            );
            assets.push(Asset {
                path: path.into(),
                bytes: size,
                audio,
            });
        }
    }
    if !available {
        return Err(ImportError::UnsupportedFormat);
    }
    let entry = archive.by_name(SCORE).map_err(zip_error)?;
    let size = entry.size();
    let mut xml = Vec::new();
    entry
        .take(size + 1)
        .read_to_end(&mut xml)
        .map_err(|error| malformed(format!("Guitar Pro score entry: {error}")))?;
    if xml.len() as u64 != size {
        return Err(malformed("Guitar Pro score entry size mismatch"));
    }
    Ok(Score { xml, assets })
}

/// Check the directory before the ZIP library allocates and indexes its entries.
/// Guitar Pro uses a single disk and the standard 32-bit directory record.
fn directory_bounds(data: &[u8]) -> Result<(usize, usize), ImportError> {
    let invalid = || malformed("invalid, truncated or unsupported Guitar Pro ZIP directory");
    let u16_at = |field: &[u8]| u16::from_le_bytes(field.try_into().unwrap()) as usize;
    let u32_at = |field: &[u8]| u32::from_le_bytes(field.try_into().unwrap()) as usize;
    let tail_start = data.len().saturating_sub(22 + u16::MAX as usize);
    let end = data[tail_start..]
        .windows(22)
        .enumerate()
        .rev()
        .find(|(position, record)| {
            record.starts_with(b"PK\x05\x06")
                && tail_start + position + 22 + u16_at(&record[20..22]) == data.len()
        })
        .map(|(position, _)| position + tail_start)
        .ok_or_else(invalid)?;
    let record = &data[end..end + 22];
    if record[4..8] != [0; 4] || record[8..10] != record[10..12] {
        return Err(invalid());
    }
    let count = u16_at(&record[10..12]);
    let length = u32_at(&record[12..16]);
    let start = u32_at(&record[16..20]);
    if count > MAX_ENTRIES || length > MAX_DIRECTORY {
        return Err(ImportError::Limit(
            "256 Guitar Pro ZIP entries or 2 MiB directory",
        ));
    }
    if start.checked_add(length) != Some(end) {
        return Err(invalid());
    }
    let mut entries = &data[start..end];
    for _ in 0..count {
        let header = entries
            .get(..46)
            .filter(|header| header.starts_with(b"PK\x01\x02"))
            .ok_or_else(invalid)?;
        let length =
            46 + u16_at(&header[28..30]) + u16_at(&header[30..32]) + u16_at(&header[32..34]);
        entries = entries.get(length..).ok_or_else(invalid)?;
    }
    if !entries.is_empty() {
        return Err(invalid());
    }
    Ok((count, start))
}
