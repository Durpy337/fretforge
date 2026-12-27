//! SoundFont selection and loading. Work in this module stays off the output callback.
use std::{
    fs::File,
    io::{Cursor, Read},
    path::Path,
    sync::{Arc, OnceLock},
};

use rustysynth::SoundFont;

use super::amp::Tone;
use crate::music::Track;

const MAX_BYTES: u64 = 448 * 1024 * 1024;
pub const BUILTIN_NAME: &str = "FretForge Compact GM";
pub const RECORDED_NAME: &str = "FretForge Recorded GM";
const BUILTIN: &[u8] = include_bytes!("../../assets/fretforge-compact-gm.sf2");
pub const RECORDED: &[u8] = include_bytes!("../../assets/libraries/fretforge-recorded-gm.sf2");
pub const RAW_GUITAR: &[u8] = include_bytes!("../../assets/libraries/fretforge-raw-guitar.sf2");
pub const COMPACT_BYTES: usize = BUILTIN.len();
// Immutable embedded banks are shared across project and reference output owners.
static RECORDED_CACHE: OnceLock<Result<Arc<SoundFont>, String>> = OnceLock::new();
static GUITAR_CACHE: OnceLock<Result<Arc<SoundFont>, String>> = OnceLock::new();
static COMPACT_CACHE: OnceLock<Result<Arc<SoundFont>, String>> = OnceLock::new();

fn recorded() -> Result<Arc<SoundFont>, String> {
    RECORDED_CACHE.get_or_init(|| parse(RECORDED)).clone()
}

fn raw_guitar() -> Result<Arc<SoundFont>, String> {
    GUITAR_CACHE.get_or_init(|| parse(RAW_GUITAR)).clone()
}

pub struct LibraryInfo {
    pub name: String,
    pub presets: Vec<String>,
    pub bytes: u64,
}

pub fn inspect(path: &Path) -> Result<LibraryInfo, String> {
    let bank = load(Some(path))?;
    let bytes = std::fs::metadata(path)
        .map_err(|error| error.to_string())?
        .len();
    Ok(LibraryInfo {
        name: bank.get_info().get_bank_name().into(),
        bytes,
        presets: bank
            .get_presets()
            .iter()
            .map(|p| {
                format!(
                    "{}:{}  {}",
                    p.get_bank_number(),
                    p.get_patch_number(),
                    p.get_name()
                )
            })
            .collect(),
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Library {
    #[default]
    Recorded,
    Compact,
    Custom,
}

impl Library {
    pub const ALL: [Self; 3] = [Self::Recorded, Self::Compact, Self::Custom];
    pub fn label(self) -> &'static str {
        match self {
            Self::Recorded => RECORDED_NAME,
            Self::Compact => BUILTIN_NAME,
            Self::Custom => "Custom SoundFont",
        }
    }
}

pub struct BankSet {
    banks: [Option<Arc<SoundFont>>; 3],
    /// Unamplified electric guitar. It belongs to the recorded library.
    guitar: Option<Arc<SoundFont>>,
    default: Library,
}

impl BankSet {
    pub fn single(bank: Arc<SoundFont>) -> Self {
        Self {
            banks: [Some(bank), None, None],
            guitar: None,
            default: Library::Recorded,
        }
    }

    pub fn load(path: Option<&Path>, default: Library) -> Result<(Self, String), String> {
        let compact = load(None)?;
        let mut warning = String::new();
        let recorded = recorded()
            .map_err(|error| {
                warning.push_str(&format!("Recorded GM is unavailable: {error} "));
            })
            .ok();
        let guitar = raw_guitar()
            .map_err(|error| {
                warning.push_str(&format!(
                    "Recorded electric guitar is unavailable: {error} "
                ));
            })
            .ok();
        let custom = path.and_then(|path| {
            load(Some(path))
                .map_err(|error| {
                    warning.push_str(&format!("Custom SoundFont is unavailable: {error} "));
                })
                .ok()
        });
        Ok((
            Self {
                banks: [recorded, Some(compact), custom],
                guitar,
                default,
            },
            warning,
        ))
    }

    pub fn bank(&self, library: Library) -> Option<&Arc<SoundFont>> {
        self.banks[library as usize].as_ref()
    }

    pub(super) fn guitar(&self) -> Option<&Arc<SoundFont>> {
        self.guitar.as_ref()
    }

    /// The amplifier for a sound that the recorded library plays with the raw guitar.
    pub(super) fn tone(&self, library: Library, preset: Preset) -> Option<Tone> {
        (library == Library::Recorded && self.guitar.is_some())
            .then(|| Tone::for_preset(preset))
            .flatten()
    }

    /// Resolve exact patches before applying the configured fallback order.
    pub fn resolve(&self, preferred: Option<Library>, preset: Preset) -> (Library, Preset) {
        for library in [
            preferred.unwrap_or(self.default),
            self.default,
            Library::Recorded,
            Library::Compact,
        ] {
            if self.tone(library, preset).is_some() {
                return (library, preset);
            }
            if let Some(bank) = self.bank(library) {
                if bank.get_presets().iter().any(|p| {
                    p.get_bank_number() == i32::from(preset.bank)
                        && p.get_patch_number() == i32::from(preset.program)
                }) {
                    return (library, preset);
                }
                // An explicitly routed single-instrument pack can be auditioned under any melodic GM choice.
                if preferred == Some(Library::Custom)
                    && library == Library::Custom
                    && preset.bank < 128
                    && bank.get_presets().len() == 1
                {
                    let only = &bank.get_presets()[0];
                    if only.get_bank_number() < 128 {
                        return (
                            library,
                            Preset {
                                bank: only.get_bank_number() as u8,
                                program: only.get_patch_number() as u8,
                            },
                        );
                    }
                }
            }
        }
        // Single-bank callers retain RustySynth's previous native fallback.
        (
            Library::ALL
                .into_iter()
                .find(|&library| self.bank(library).is_some())
                .unwrap_or(self.default),
            preset,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preset {
    pub bank: u8,
    pub program: u8,
}

pub const GUITARS: &[(&str, u8)] = &[
    ("Clean electric", 27),
    ("Overdriven electric", 29),
    ("Distorted electric", 30),
    ("Muted electric", 28),
    ("Steel-string acoustic", 25),
    ("Nylon-string acoustic", 24),
];

/// The short list offered for every track. The full General MIDI set stays under Advanced.
pub const SOUNDS: &[(&str, u8)] = &[
    ("Clean", 27),
    ("Overdrive", 29),
    ("Distortion", 30),
    ("Nylon acoustic", 24),
    ("Bass", 33),
];

impl Preset {
    fn from_key(key: &str) -> Option<Self> {
        let (bank, program) = key.strip_prefix("gm:")?.split_once(':')?;
        let preset = Self {
            bank: bank.parse().ok()?,
            program: program.parse().ok()?,
        };
        (preset.bank <= 128 && preset.program <= 127).then_some(preset)
    }

    /// The sound the user picked for this track, if any.
    pub fn picked(track: &Track) -> Option<Self> {
        track.instrument.sound.as_deref().and_then(Self::from_key)
    }

    /// The best bundled sound for a track that is set to Automatic.
    ///
    /// The recorded nylon guitar is far more convincing than the steel one, and the amplified
    /// clean guitar covers jazz guitars.
    pub fn automatic(track: &Track, default_guitar: u8) -> Self {
        let written = Self::written(track, default_guitar);
        match (written.bank, written.program) {
            (0, 25) if default_guitar != 25 => Self {
                program: 24,
                ..written
            },
            (0, 26) => Self {
                program: 27,
                ..written
            },
            _ => written,
        }
    }

    pub fn for_track(track: &Track, default_guitar: u8) -> Self {
        Self::picked(track).unwrap_or_else(|| Self::written(track, default_guitar))
    }

    /// What the song itself says about the instrument.
    fn written(track: &Track, default_guitar: u8) -> Self {
        if let Some(preset) = track.instrument.preset.as_deref().and_then(Self::from_key) {
            return preset;
        }
        let label = format!(
            "{} {} {}",
            track.name,
            track.instrument.name,
            track.instrument.preset.as_deref().unwrap_or_default()
        )
        .to_lowercase();
        let program = if label.contains("bass") {
            if label.contains("pick") { 34 } else { 33 }
        } else if label.contains("nylon") {
            24
        } else if label.contains("acoustic") || label.contains("steel") {
            25
        } else if label.contains("distort") {
            30
        } else if label.contains("overdrive") {
            29
        } else if label.contains("muted") {
            28
        } else if track.instrument.tuning.is_some() || label.contains("guitar") {
            default_guitar.min(127)
        } else {
            0
        };
        Self {
            bank: if label.contains("drum") || label.contains("percussion") {
                128
            } else {
                0
            },
            program,
        }
    }

    pub fn project_key(self) -> String {
        format!("gm:{}:{}", self.bank, self.program)
    }
}

pub fn load(path: Option<&Path>) -> Result<Arc<SoundFont>, String> {
    if let Some(path) = path {
        if !std::fs::metadata(path)
            .map_err(|e| format!("Cannot inspect SoundFont: {e}"))?
            .is_file()
        {
            return Err("The SoundFont must be a regular file.".into());
        }
        let file = File::open(path).map_err(|e| format!("Cannot open SoundFont: {e}"))?;
        if file
            .metadata()
            .map_err(|e| format!("Cannot inspect SoundFont: {e}"))?
            .len()
            > MAX_BYTES
        {
            return Err("SoundFont exceeds the 448 MiB limit.".into());
        }
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("Cannot read SoundFont: {e}"))?;
        parse(&bytes)
    } else {
        COMPACT_CACHE.get_or_init(|| parse(BUILTIN)).clone()
    }
}

pub fn parse(bytes: &[u8]) -> Result<Arc<SoundFont>, String> {
    preflight(bytes)?;
    let bank = std::panic::catch_unwind(|| -> Result<SoundFont, String> {
        let bank = SoundFont::new(&mut Cursor::new(bytes))
            .map_err(|e| format!("Unsupported or corrupt SF2: {e}"))?;
        let count = bank.get_wave_data().len() as i32;
        let instruments = bank.get_instruments();
        if bank.get_presets().is_empty()
            || instruments.is_empty()
            || bank
                .get_sample_headers()
                .iter()
                .any(|sample| !(400..=384_000).contains(&sample.get_sample_rate()))
            || bank.get_presets().iter().any(|preset| {
                preset
                    .get_regions()
                    .iter()
                    .map(|region| {
                        instruments
                            .get(region.get_instrument_id())
                            .map_or(4097, |instrument| instrument.get_regions().len())
                    })
                    .sum::<usize>()
                    > 4096
            })
            || instruments
                .iter()
                .flat_map(|instrument| instrument.get_regions())
                .any(|zone| {
                    let start = zone.get_sample_start();
                    let end = zone.get_sample_end();
                    let ls = zone.get_sample_start_loop();
                    let le = zone.get_sample_end_loop();
                    start < 0
                        || end <= start
                        || end >= count
                        || (zone.get_sample_modes() != rustysynth::LoopMode::NoLoop
                            && (ls < start || le > end || ls >= le))
                })
        {
            return Err("SoundFont contains invalid or missing sample regions.".into());
        }
        Ok(bank)
    })
    .map_err(|_| "SoundFont contains inconsistent preset or sample data.".to_owned())??;
    Ok(Arc::new(bank))
}

fn preflight(bytes: &[u8]) -> Result<(), String> {
    let bad = || "Unsupported or corrupt SF2 container.".to_owned();
    if bytes.len() as u64 > MAX_BYTES
        || bytes.get(..4) != Some(b"RIFF")
        || bytes.get(8..12) != Some(b"sfbk")
    {
        return Err(bad());
    }
    let size = le_size(bytes.get(4..8).ok_or_else(bad)?).ok_or_else(bad)?;
    if size != bytes.len().saturating_sub(8) {
        return Err(bad());
    }
    let mut remaining = &bytes[12..];
    for tag in [b"INFO", b"sdta", b"pdta"] {
        let (kind, list, tail) = next_chunk(remaining).ok_or_else(bad)?;
        if kind != b"LIST" || list.get(..4) != Some(tag) {
            return Err(bad());
        }
        let mut payload = &list[4..];
        while !payload.is_empty() {
            let (name, data, rest) = next_chunk(payload).ok_or_else(bad)?;
            if tag == b"pdta" {
                let stride = match name {
                    b"phdr" => 38,
                    b"inst" => 22,
                    b"shdr" => 46,
                    b"pmod" | b"imod" => 10,
                    b"pbag" | b"pgen" | b"ibag" | b"igen" => 4,
                    _ => return Err(bad()),
                };
                if data.len() < stride
                    || !data.len().is_multiple_of(stride)
                    || data.len() / stride > 65_536
                {
                    return Err(bad());
                }
            }
            payload = rest;
        }
        remaining = tail;
    }
    if !remaining.is_empty() {
        return Err(bad());
    }
    Ok(())
}

fn le_size(bytes: &[u8]) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.try_into().ok()?) as usize)
}

fn next_chunk(bytes: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    let name = bytes.get(..4)?;
    let len = le_size(bytes.get(4..8)?)?;
    let end = 8usize.checked_add(len)?;
    Some((
        name,
        bytes.get(8..end)?,
        bytes.get(end.checked_add(len % 2)?..)?,
    ))
}
