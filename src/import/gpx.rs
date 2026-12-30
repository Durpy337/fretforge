//! Bounded GP6 virtual filesystem reader. Only the score is materialized.
use std::collections::HashSet;

use super::{Container, ImportError, malformed};

const SECTOR: usize = 4096;
const FILE_SIZE: usize = 0x8c;
const TABLE: usize = 0x94;
pub(super) const MAX_DISK: usize = 16 * 1024 * 1024;
const MAX_XML: usize = super::modern::MAX_XML as usize;
const MAX_FILES: usize = 64;
const MAX_RATIO: usize = 512;

pub(super) fn read(data: &[u8]) -> Result<(Container, Vec<u8>, usize), ImportError> {
    if data.starts_with(b"BCFS") {
        let (score, skipped) = score(data)?;
        return Ok((Container::Bcfs, score, skipped));
    }
    let size = data
        .get(4..8)
        .ok_or_else(|| malformed("truncated BCFZ header"))?;
    let size = integer(size) as usize;
    if size > MAX_DISK || size > data.len().saturating_mul(MAX_RATIO) {
        return Err(ImportError::Limit(
            "GPX expanded size (16 MiB) or 512:1 ratio",
        ));
    }
    if size < 4 + SECTOR {
        return Err(malformed("invalid BCFZ expanded length"));
    }
    // GP6 readers copy at most one offset per token. The pinned Rust writer
    // also emits overlapping LZ runs. Try those only if the first decode fails.
    let extract = |overlap| score(&decompress(&data[8..], size, overlap)?);
    let (xml, skipped) = match extract(false) {
        Ok(result) => result,
        Err(error @ ImportError::Limit(_)) => return Err(error),
        Err(first) => extract(true).map_err(|second| match second {
            ImportError::Limit(_) => second,
            _ => first,
        })?,
    };
    Ok((Container::Bcfz, xml, skipped))
}

fn integer(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

struct Bits<'a> {
    data: &'a [u8],
    position: usize,
}

impl Bits<'_> {
    fn read(&mut self, width: usize, little: bool) -> Result<usize, ImportError> {
        if self.position + width > self.data.len() * 8 {
            return Err(malformed("truncated BCFZ token"));
        }
        let mut value = 0;
        for i in 0..width {
            let bit = usize::from(self.data[self.position / 8] >> (7 - self.position % 8) & 1);
            value |= bit << if little { i } else { width - 1 - i };
            self.position += 1;
        }
        Ok(value)
    }
}

fn decompress(data: &[u8], size: usize, overlap: bool) -> Result<Vec<u8>, ImportError> {
    let mut bits = Bits { data, position: 0 };
    let mut output = Vec::with_capacity(size);
    while output.len() < size {
        if bits.read(1, false)? == 0 {
            let count = bits.read(2, true)?;
            if count > size - output.len() {
                return Err(malformed("BCFZ literal exceeds declared size"));
            }
            for _ in 0..count {
                output.push(bits.read(8, false)? as u8);
            }
        } else {
            let width = bits.read(4, false)?;
            let offset = bits.read(width, true)?;
            let length = bits.read(width, true)?;
            let count = if overlap { length } else { offset.min(length) };
            if offset == 0 || offset > output.len() || count == 0 || count > size - output.len() {
                return Err(malformed("invalid BCFZ back-reference"));
            }
            for _ in 0..count {
                output.push(output[output.len() - offset]);
            }
        }
    }
    Ok(output)
}

fn score(image: &[u8]) -> Result<(Vec<u8>, usize), ImportError> {
    if image.len() > MAX_DISK {
        return Err(ImportError::Limit("16 MiB BCFS disk"));
    }
    let disk = image
        .strip_prefix(b"BCFS")
        .ok_or_else(|| malformed("missing BCFS header"))?;
    if disk.len() < SECTOR * 2 {
        return Err(malformed("truncated BCFS directory"));
    }
    let mut occupied = vec![false; disk.len().div_ceil(SECTOR)];
    let mut names = HashSet::new();
    let mut xml = None;
    for index in 1..occupied.len() {
        if occupied[index] {
            continue;
        }
        let offset = index * SECTOR;
        let Some(entry_type) = disk.get(offset..offset + 4) else {
            break;
        };
        if integer(entry_type) != 2 {
            continue;
        }
        let entry = disk
            .get(offset..offset + SECTOR)
            .ok_or_else(|| malformed("truncated BCFS entry"))?;
        let field = &entry[4..132];
        let end = field
            .iter()
            .position(|&b| b == 0)
            .ok_or_else(|| malformed("unterminated BCFS filename"))?;
        let name =
            std::str::from_utf8(&field[..end]).map_err(|_| malformed("invalid BCFS filename"))?;
        if name.is_empty()
            || name.contains(['/', '\\', ':'])
            || matches!(name, "." | "..")
            || name.chars().any(char::is_control)
        {
            return Err(malformed("unsafe BCFS filename"));
        }
        let name = name.to_ascii_lowercase();
        if !names.insert(name.clone()) {
            return Err(malformed("duplicate BCFS filename"));
        }
        if names.len() > MAX_FILES {
            return Err(ImportError::Limit("64 BCFS files"));
        }
        let size = integer(&entry[FILE_SIZE..FILE_SIZE + 4]) as usize;
        let count = size.div_ceil(SECTOR);
        if count >= (SECTOR - TABLE) / 4 || size > disk.len() {
            return Err(malformed("invalid BCFS member length"));
        }
        let is_score = name == "score.gpif";
        if is_score && size > MAX_XML {
            return Err(ImportError::Limit("100 MiB GPIF XML"));
        }
        let mut contents = is_score.then(|| Vec::with_capacity(size));
        for (slot, bytes) in entry[TABLE..]
            .as_chunks::<4>()
            .0
            .iter()
            .take(count + 1)
            .enumerate()
        {
            let sector = integer(bytes) as usize;
            if slot == count {
                if sector != 0 {
                    return Err(malformed("unterminated BCFS sector list"));
                }
                break;
            }
            if sector <= index || sector >= occupied.len() || occupied[sector] {
                return Err(malformed("invalid or shared BCFS data sector"));
            }
            let start = sector * SECTOR;
            let size = SECTOR.min(size - slot * SECTOR);
            let data = disk
                .get(start..start + size)
                .ok_or_else(|| malformed("truncated BCFS member"))?;
            occupied[sector] = true;
            if let Some(contents) = &mut contents {
                contents.extend_from_slice(data);
            }
        }
        if is_score {
            xml = contents;
        }
    }
    let xml = xml
        .filter(|data| !data.is_empty())
        .ok_or_else(|| malformed("GPX contains no score.gpif"))?;
    Ok((xml, names.len() - 1))
}
