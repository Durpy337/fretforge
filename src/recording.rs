//! Recording references and synchronization data. This module performs no media I/O.
pub mod align;
pub mod assisted;
pub mod clock;
pub mod mapping;
pub mod practice;
pub mod quick;
pub mod reference;
pub mod suggestion;
pub mod sync;

use std::borrow::Cow;

use serde::{Deserialize, Serialize};
use url::Url;
use uuid::Uuid;

use crate::music::{Attribution, ScoreIndex, Song, Tick, ValidationError, require};

/// Elapsed time in the media timeline, independent of score tempo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Milliseconds(pub u64);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordingSource {
    Youtube { video_id: String },
    LocalAudio { reference: LocalAudio },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalAudio {
    /// A filename in the project's asset inventory.
    Embedded(String),
    /// An inert user-provided location. Never opened automatically.
    External(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recording {
    pub id: Uuid,
    pub title: String,
    pub source: RecordingSource,
    #[serde(default)]
    pub duration: Option<Milliseconds>,
    #[serde(default)]
    pub markers: Vec<Marker>,
    /// Repeat-aware anchors confirmed in the editor. Legacy markers stay available for review.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sync_markers: Vec<sync::SyncMarker>,
    /// Absent in older projects. Their original marker workflow remains selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synchronization: Option<quick::SyncSettings>,
    #[serde(default)]
    pub attribution: Attribution,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MusicalPosition {
    Measure { measure: u32 },
    Beat { measure: u32, beat: u8 },
    Note { note_id: Uuid },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marker {
    pub position: MusicalPosition,
    pub timestamp: Milliseconds,
}

fn is_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

/// Accepts a bare ID, watch/share URL, embed, Shorts, or live URL.
pub fn normalize_youtube_id(input: &str) -> Result<String, ValidationError> {
    let input = input.trim();
    if is_video_id(input) {
        return Ok(input.into());
    }
    let invalid =
        || ValidationError("Enter a valid YouTube video link or 11-character video ID.".into());
    let address = if input.contains("://") {
        Cow::Borrowed(input)
    } else {
        Cow::Owned(format!("https://{input}"))
    };
    let url = Url::parse(&address).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return Err(invalid());
    }
    let path = url
        .path()
        .strip_prefix('/')
        .unwrap_or_default()
        .trim_end_matches('/');
    let id = match (url.host_str(), path.split_once('/')) {
        (Some("youtu.be" | "www.youtu.be"), None) => path.to_owned(),
        (Some("youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com"), None)
            if path == "watch" =>
        {
            let mut ids = url.query_pairs().filter(|(name, _)| name == "v");
            let id = ids.next().ok_or_else(invalid)?.1.into_owned();
            if ids.next().is_some() {
                return Err(invalid());
            }
            id
        }
        (
            Some("youtube.com" | "www.youtube.com" | "m.youtube.com"),
            Some(("embed" | "shorts" | "live" | "v", id)),
        )
        | (Some("youtube-nocookie.com" | "www.youtube-nocookie.com"), Some(("embed", id))) => {
            id.to_owned()
        }
        _ => return Err(invalid()),
    };
    if is_video_id(&id) {
        Ok(id)
    } else {
        Err(invalid())
    }
}

impl Recording {
    pub fn youtube(title: String, input: &str) -> Result<Self, ValidationError> {
        Ok(Self {
            id: Uuid::new_v4(),
            title,
            source: RecordingSource::Youtube {
                video_id: normalize_youtube_id(input)?,
            },
            duration: None,
            markers: Vec::new(),
            sync_markers: Vec::new(),
            synchronization: Some(quick::SyncSettings::quick_default()),
            attribution: Attribution::default(),
        })
    }

    pub fn sync_settings(&self) -> quick::SyncSettings {
        self.synchronization.unwrap_or_default()
    }

    pub fn has_sync_work(&self) -> bool {
        !self.markers.is_empty()
            || !self.sync_markers.is_empty()
            || self.sync_settings().quick != quick::QuickSync::default()
    }

    pub(crate) fn validate(
        &self,
        song: &Song,
        index: &ScoreIndex<'_>,
    ) -> Result<(), ValidationError> {
        require(!self.title.trim().is_empty(), || {
            "Recording title is required.".into()
        })?;
        require(self.duration.is_none_or(|duration| duration.0 > 0), || {
            "Recording duration must be positive.".into()
        })?;
        require(
            self.sync_settings().quick.offset_ms.unsigned_abs() <= quick::MAX_OFFSET_MS as u64,
            || "Quick Sync offset exceeds seven days.".into(),
        )?;
        require(
            self.sync_settings().quick.drift.is_none_or(|drift| {
                drift.offset_delta_ms.unsigned_abs() <= 2 * quick::MAX_OFFSET_MS as u64
            }),
            || "The Quick Sync offset difference exceeds the supported media range.".into(),
        )?;
        match &self.source {
            RecordingSource::Youtube { video_id } => require(is_video_id(video_id), || {
                "Invalid stored YouTube video ID.".into()
            })?,
            RecordingSource::LocalAudio {
                reference: LocalAudio::External(reference),
            } => {
                require(
                    !reference.trim().is_empty() && !reference.chars().any(char::is_control),
                    || "Invalid external audio reference.".into(),
                )?;
            }
            RecordingSource::LocalAudio {
                reference: LocalAudio::Embedded(_),
            } => {}
        }
        let mut previous: Option<(Tick, Milliseconds)> = None;
        for marker in &self.markers {
            let tick = match marker.position {
                MusicalPosition::Measure { measure } => measure_tick(song, index, measure, 0)?,
                MusicalPosition::Beat { measure, beat } => {
                    measure_tick(song, index, measure, beat)?
                }
                MusicalPosition::Note { note_id } => {
                    index
                        .notes
                        .get(&note_id)
                        .ok_or_else(|| ValidationError(format!("Unknown marker note {note_id}.")))?
                        .start
                }
            };
            require(
                previous.is_none_or(|(last_tick, last_time)| {
                    tick > last_tick && marker.timestamp > last_time
                }),
                || {
                    "Synchronization markers must strictly increase in musical ticks and recording time.".into()
                },
            )?;
            require(
                self.duration
                    .is_none_or(|duration| marker.timestamp <= duration),
                || "Synchronization marker exceeds the recording duration.".into(),
            )?;
            previous = Some((tick, marker.timestamp));
        }
        Ok(())
    }
}

fn measure_tick(
    song: &Song,
    index: &ScoreIndex<'_>,
    measure: u32,
    beat: u8,
) -> Result<Tick, ValidationError> {
    let measure = measure as usize;
    let meter = song
        .measures
        .get(measure)
        .ok_or_else(|| ValidationError("Marker measure is outside the score.".into()))?
        .meter;
    require(beat < meter.beats, || {
        "Marker beat is outside the measure.".into()
    })?;
    let beat_ticks = meter
        .beat_ticks()
        .ok_or_else(|| ValidationError("Invalid marker meter.".into()))?;
    let tick = index.measure_starts[measure] + Tick::from(beat_ticks) * Tick::from(beat);
    require(tick < index.measure_starts[measure + 1], || {
        "Marker beat is outside the partial measure.".into()
    })?;
    Ok(tick)
}
