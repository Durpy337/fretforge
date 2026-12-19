//! The revision converter's local input shape and optional explicit metadata.
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

pub(super) type Extra = BTreeMap<String, Value>;

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Document {
    Bundle(Bundle),
    Revision(Revision),
}

#[derive(Deserialize)]
pub(super) struct Bundle {
    #[serde(default)]
    pub meta: Meta,
    pub revisions: Vec<Entry>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Meta {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub arrangement_author: Option<String>,
    pub song_id: Option<u64>,
    pub revision_id: Option<u64>,
    pub tracks: Vec<TrackMeta>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Entry {
    #[serde(default)]
    pub track_meta: TrackMeta,
    pub revision: Revision,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct TrackMeta {
    pub part_id: Option<i32>,
    pub title: Option<String>,
    pub name: Option<String>,
    pub instrument_id: Option<u16>,
    pub is_drums: Option<bool>,
    pub tuning: Option<Vec<i16>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Revision {
    pub measures: Vec<Bar>,
    #[serde(default)]
    pub automations: Automation,
    pub song_id: Option<u64>,
    pub revision_id: Option<u64>,
    pub version: Option<u16>,
    pub part_id: Option<i32>,
    pub name: Option<String>,
    pub instrument: Option<String>,
    pub instrument_id: Option<u16>,
    pub strings: Option<usize>,
    pub frets: Option<u16>,
    pub capo: Option<u16>,
    pub tuning: Option<Vec<i16>>,
    pub volume: Option<f64>,
    pub balance: Option<f64>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Default, Deserialize)]
pub(super) struct Automation {
    #[serde(default)]
    pub tempo: Vec<TempoPoint>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Deserialize)]
pub(super) struct TempoPoint {
    pub measure: usize,
    pub position: f64,
    pub bpm: f64,
    #[serde(rename = "type")]
    pub division: u16,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Text {
    Plain(String),
    Boxed { text: String },
}

impl Text {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Plain(text) | Self::Boxed { text } => text,
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Endings {
    Passes(Vec<u8>),
    Mask(u8),
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Bar {
    pub voices: Vec<Voice>,
    pub signature: Option<[u8; 2]>,
    pub marker: Option<Text>,
    pub repeat_start: bool,
    pub repeat: Option<u8>,
    pub repeat_count: Option<u8>,
    pub alternate_ending: Option<Endings>,
    pub double_barline: bool,
    pub rest: bool,
    #[serde(alias = "anacrusis")]
    pub pickup: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Voice {
    pub beats: Vec<Beat>,
    pub rest: bool,
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
pub(super) enum Dynamics {
    Key(u8),
    Name(String),
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Beat {
    pub notes: Vec<NoteData>,
    pub duration: Option<[u32; 2]>,
    #[serde(rename = "type")]
    pub base: Option<u16>,
    pub dots: Option<u8>,
    pub tuplet: Option<u8>,
    pub tuplet_start: bool,
    pub tuplet_stop: bool,
    pub rest: bool,
    pub grace_note: Option<String>,
    pub velocity: Option<Dynamics>,
    pub palm_mute: bool,
    pub let_ring: bool,
    pub vibrato: bool,
    pub wide_vibrato: bool,
    pub pick_stroke: Option<String>,
    pub tremolo: Option<[u32; 2]>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct NoteData {
    pub fret: Option<i16>,
    pub string: Option<u16>,
    #[serde(alias = "midi", alias = "pitch")]
    pub midi_pitch: Option<i16>,
    pub velocity: Option<Dynamics>,
    pub rest: bool,
    pub tie: bool,
    pub hp: bool,
    pub slide: Option<String>,
    pub dead: bool,
    pub ghost: bool,
    pub staccato: bool,
    pub accentuated: bool,
    pub vibrato: bool,
    pub wide_vibrato: bool,
    pub harmonic: Option<String>,
    pub harmonic_fret: Option<f64>,
    pub bend: Option<Bend>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Deserialize)]
pub(super) struct Bend {
    pub tone: Option<f64>,
    pub points: Vec<BendPoint>,
}

#[derive(Deserialize)]
pub(super) struct BendPoint {
    pub position: f64,
    pub tone: f64,
}
