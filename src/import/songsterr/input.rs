//! Bounded reads and validation of local Songsterr JSON data.
use std::{fs::File, io::Read, path::Path};

use super::{
    ImportError, malformed,
    schema::{Bundle, Document, Entry, Meta, TrackMeta},
};

pub const MAX_JSON_BYTES: usize = 8 * 1024 * 1024;
pub(super) const SCORE_LIMIT: &str = "8 MiB Songsterr JSON";

/// Read a local score through the same size limit as the byte API.
pub fn read_input(path: &Path) -> Result<Vec<u8>, ImportError> {
    read(path, MAX_JSON_BYTES, SCORE_LIMIT)
}

pub(super) fn read(path: &Path, max: usize, limit: &'static str) -> Result<Vec<u8>, ImportError> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take((max + 1) as u64).read_to_end(&mut bytes))
        .map_err(ImportError::Io)?;
    if bytes.len() > max {
        return Err(ImportError::Limit(limit));
    }
    Ok(bytes)
}

pub(super) fn bundle(bytes: &[u8]) -> Result<Bundle, ImportError> {
    preflight(bytes, MAX_JSON_BYTES, SCORE_LIMIT, 1_500_000)?;
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let document =
        serde_json::from_slice::<Document>(bytes).map_err(|error| malformed(error.to_string()))?;
    Ok(match document {
        Document::Bundle(bundle) => bundle,
        Document::Revision(revision) => Bundle {
            meta: Meta::default(),
            revisions: vec![Entry {
                track_meta: TrackMeta::default(),
                revision,
            }],
        },
    })
}

/// Bound ignored data as well as recognized data before deserialization.
pub(super) fn preflight(
    bytes: &[u8],
    max: usize,
    limit: &'static str,
    max_entries: usize,
) -> Result<(), ImportError> {
    if bytes.len() > max {
        return Err(ImportError::Limit(limit));
    }
    let mut string = false;
    let mut escape = false;
    let mut string_length = 0;
    let mut depth = 0usize;
    let mut entries = 0;
    for &b in bytes {
        if string {
            string_length += 1;
            if string_length > 8192 {
                return Err(ImportError::Limit("8 KiB Songsterr JSON string"));
            }
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                string = false;
            }
            continue;
        }
        match b {
            b'"' => {
                string = true;
                string_length = 0;
            }
            b'{' | b'[' => {
                depth += 1;
                entries += 1;
                if depth > 48 {
                    return Err(ImportError::Limit("48 levels of Songsterr JSON"));
                }
            }
            b'}' | b']' => depth = depth.saturating_sub(1),
            b',' | b':' => entries += 1,
            _ => {}
        }
        if entries > max_entries {
            return Err(ImportError::Limit("Songsterr JSON structure count"));
        }
    }
    Ok(())
}
