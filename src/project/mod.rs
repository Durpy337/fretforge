//! Portable song project and bounded .ffsong archive I/O.
mod archive;

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    audio::repeats::PlaybackMap,
    music::{
        Attribution, EventKind, Fingering, InstrumentPreset, Song, Track, Tuning, ValidationError,
        require, validate_lanes,
    },
    recording::{LocalAudio, Recording, RecordingSource, sync::SyncScore},
    transport::Timeline,
};

pub use archive::{FORMAT_VERSION, ProjectError};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arrangement {
    pub id: Uuid,
    pub title: String,
    pub track_id: Uuid,
    pub tuning: Tuning,
    /// Fret numbering and open pitches are relative to this full capo.
    #[serde(default)]
    pub capo: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<InstrumentPreset>,
    /// Alternate fingerings keyed by original note ID. Unmapped notes remain in the score.
    pub fingerings: BTreeMap<Uuid, Fingering>,
}

impl Arrangement {
    /// A visual projection. The source track remains authoritative for playback.
    pub fn project_track(&self, source: &Track) -> Track {
        let mut track = source.clone();
        track.instrument.tuning = Some(self.tuning.clone());
        for event in &mut track.events {
            if let EventKind::Chord(notes) = &mut event.kind {
                for note in notes {
                    note.fingering = self.fingerings.get(&note.id).copied();
                }
            }
        }
        track
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub attribution: Attribution,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub id: Uuid,
    pub song: Song,
    pub arrangements: Vec<Arrangement>,
    pub recordings: Vec<Recording>,
    pub assets: BTreeMap<String, Asset>,
}

impl Project {
    pub fn new(song: Song) -> Self {
        Self {
            id: Uuid::new_v4(),
            song,
            arrangements: Vec::new(),
            recordings: Vec::new(),
            assets: BTreeMap::new(),
        }
    }

    pub fn validate(&self) -> Result<(), ValidationError> {
        let mut index = self.song.index()?;
        index.add_id(self.id)?;
        let tracks: HashMap<_, _> = self
            .song
            .tracks
            .iter()
            .map(|track| (track.id, track))
            .collect();
        for arrangement in &self.arrangements {
            index.add_id(arrangement.id)?;
            require(!arrangement.title.trim().is_empty(), || {
                "Arrangement title is required.".into()
            })?;
            require(tracks.contains_key(&arrangement.track_id), || {
                "Arrangement references a missing track.".into()
            })?;
            arrangement
                .tuning
                .validate()
                .map_err(|error| ValidationError(format!("Arrangement tuning: {error}")))?;
            require(
                arrangement
                    .tuning
                    .fret_count()
                    .checked_add(arrangement.capo)
                    .is_some()
                    && arrangement.tuning.open_strings().iter().all(|pitch| {
                        i32::from(pitch.0) - i32::from(arrangement.capo) >= i32::from(i16::MIN)
                    }),
                || "Invalid arrangement capo.".into(),
            )?;
            let mut strings = Vec::with_capacity(arrangement.fingerings.len());
            for (id, fingering) in &arrangement.fingerings {
                let source = index.notes.get(id).ok_or_else(|| {
                    ValidationError(format!("Arrangement references unknown note {id}."))
                })?;
                let pitch = arrangement
                    .tuning
                    .pitch_at(*fingering)
                    .map_err(|error| ValidationError(format!("Arrangement note {id}: {error}")))?;
                require(
                    source.track == arrangement.track_id && source.note.pitch == pitch,
                    || {
                        format!(
                            "Arrangement fingering must belong to its source track and preserve pitch for note {id}."
                        )
                    },
                )?;
                strings.push((fingering.string, source.start, source.end));
            }
            if tracks[&arrangement.track_id].performance.is_some() {
                let held = arrangement.fingerings.iter();
                strings = index.recorded_strings(held.map(|(id, at)| (*id, at.string)));
            }
            validate_lanes(&mut strings, "arrangement string")?;
        }

        let playback = self
            .recordings
            .iter()
            .any(|recording| {
                !recording.sync_markers.is_empty()
                    || recording.sync_settings().quick.drift.is_some()
            })
            .then(|| {
                let timeline = Timeline::new(&self.song);
                let order = PlaybackMap::expanded(&self.song, &timeline)?;
                Ok((timeline, order))
            })
            .transpose()
            .map_err(|error: &str| {
                ValidationError(format!("Cannot resolve recording sync markers: {error}"))
            })?;
        for recording in &self.recordings {
            index.add_id(recording.id)?;
            recording.validate(&self.song, &index)?;
            if let Some((timeline, order)) = &playback {
                let score = SyncScore::new(&self.song, order);
                score.validate_markers(&recording.sync_markers, recording.duration)?;
                let quick = recording.sync_settings().quick;
                if quick
                    .drift
                    .is_some_and(|drift| drift.score_timing == order.timing())
                    && quick.transform(&score, timeline).is_none()
                {
                    return Err(ValidationError(
                        "Quick Sync requires two distinct, chronological alignment points.".into(),
                    ));
                }
                for marker in &recording.sync_markers {
                    index.add_id(marker.id)?;
                }
            }
            if let RecordingSource::LocalAudio {
                reference: LocalAudio::Embedded(name),
            } = &recording.source
            {
                require(self.assets.contains_key(name), || {
                    format!("Missing embedded recording asset {name}.")
                })?;
            }
        }

        let mut names = HashSet::new();
        for (name, asset) in &self.assets {
            require(
                safe_asset_name(name) && names.insert(name.to_ascii_lowercase()),
                || format!("Invalid or duplicate asset name {name}."),
            )?;
            require(
                !asset.bytes.is_empty() && !asset.attribution.license.trim().is_empty(),
                || format!("Asset {name} needs content and licensing information."),
            )?;
        }
        Ok(())
    }
}

fn safe_asset_name(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 128
        || name.starts_with('.')
        || name.ends_with('.')
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM0"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT0"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}
