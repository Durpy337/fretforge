//! GPIF input guard and fields absent from the pinned upstream schema.
use std::collections::HashMap;

use guitarpro::io::gpif::Gpif;
use quick_xml::{Reader, XmlVersion, events::Event};
use serde::Deserialize;

use crate::import::{ImportError, malformed};

pub(super) fn parse(bytes: &[u8]) -> Result<(Gpif, Extras), ImportError> {
    let text = std::str::from_utf8(bytes).map_err(|_| malformed("GPIF requires UTF-8"))?;
    if bytes
        .iter()
        .any(|&value| value < 0x20 && !matches!(value, b'\n' | b'\r' | b'\t'))
    {
        return Err(malformed("invalid control character in GPIF XML"));
    }
    let mut reader = Reader::from_str(text);
    let mut depth = 0_usize;
    let mut table = "";
    let mut root = false;
    let mut events = 0;
    loop {
        events += 1;
        if events > 1_000_000 {
            return Err(ImportError::Limit("1,000,000 GPIF XML tokens"));
        }
        let event = reader
            .read_event()
            .map_err(|error| malformed(error.to_string()))?;
        match event {
            Event::Start(ref tag) | Event::Empty(ref tag) => {
                if depth == 48 {
                    return Err(ImportError::Limit("48 GPIF XML levels"));
                }
                let name = tag.name().into_inner();
                if depth == 0 {
                    if root || name != "GPIF" || matches!(event, Event::Empty(_)) {
                        return Err(malformed("expected a single GPIF XML root"));
                    }
                    root = true;
                }
                if depth == 1 {
                    table = match name {
                        "Tracks" => "Track",
                        "Bars" => "Bar",
                        "Voices" => "Voice",
                        "Beats" => "Beat",
                        "Notes" => "Note",
                        "Rhythms" => "Rhythm",
                        _ => "",
                    };
                }
                let required = match depth {
                    2 if name == table => Some("id"),
                    3 if table == "Beat" && name == "Rhythm" => Some("ref"),
                    _ => None,
                };
                let mut found = required.is_none();
                for (i, attr) in tag.attributes().enumerate() {
                    let attr = attr.map_err(|error| malformed(error.to_string()))?;
                    if i >= 32 || attr.value.len() > 4096 {
                        return Err(ImportError::Limit(
                            "32 attributes or 4 KiB per XML attribute",
                        ));
                    }
                    if required == Some(attr.key.as_ref()) {
                        found = true;
                    }
                    attr.normalized_value(XmlVersion::default())
                        .map_err(|error| malformed(error.to_string()))?;
                }
                if !found {
                    return Err(malformed("missing GPIF object ID or rhythm reference"));
                }
                if matches!(event, Event::Start(_)) {
                    depth += 1;
                }
            }
            Event::End(_) => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| malformed("unexpected GPIF XML closing tag"))?;
            }
            Event::DocType(_) | Event::PI(_) => {
                return Err(malformed(
                    "GPIF document types and processing instructions are disabled",
                ));
            }
            Event::GeneralRef(ref entity) => {
                let name: &str = entity.as_ref();
                if entity
                    .resolve_char_ref()
                    .map_err(|error| malformed(error.to_string()))?
                    .is_none()
                    && !matches!(name, "amp" | "lt" | "gt" | "apos" | "quot")
                {
                    return Err(malformed("nonstandard GPIF XML entity"));
                }
            }
            Event::Text(ref text) => {
                if text.len() > 65_536 {
                    return Err(ImportError::Limit("64 KiB GPIF text field"));
                }
                if depth == 0 && !text.as_ref().trim().is_empty() {
                    return Err(malformed("text outside the GPIF root"));
                }
            }
            Event::CData(ref text) if text.len() > 65_536 || depth == 0 => {
                return Err(malformed("invalid GPIF character data"));
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !root || depth != 0 {
        return Err(malformed("missing or unclosed GPIF root"));
    }
    let source =
        quick_xml::de::from_str(text).map_err(|error| malformed(format!("GPIF XML: {error}")))?;
    let extra: ExtraDocument = quick_xml::de::from_str(text)
        .map_err(|error| malformed(format!("GPIF metadata: {error}")))?;
    Ok((
        source,
        Extras {
            anacrusis: extra.master_track.anacrusis.is_some(),
            tracks: extra
                .tracks
                .values
                .into_iter()
                .map(|item| (item.id, item))
                .collect(),
            beats: extra
                .beats
                .values
                .into_iter()
                .map(|item| (item.id, item))
                .collect(),
            notes: extra
                .notes
                .values
                .into_iter()
                .map(|item| (item.id, item))
                .collect(),
        },
    ))
}

pub(super) struct Extras {
    pub anacrusis: bool,
    pub tracks: HashMap<i32, Track>,
    pub beats: HashMap<i32, Beat>,
    pub notes: HashMap<i32, Note>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ExtraDocument {
    master_track: Master,
    tracks: Tracks,
    beats: Beats,
    notes: Notes,
}

#[derive(Deserialize)]
struct Master {
    #[serde(rename = "Anacrusis")]
    anacrusis: Option<String>,
}

#[derive(Deserialize)]
struct Tracks {
    #[serde(rename = "Track", default)]
    values: Vec<Track>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Track {
    #[serde(rename = "@id")]
    pub id: i32,
    pub general_midi: Option<Midi>,
    pub instrument: Option<Instrument>,
    pub fret_count: Option<u16>,
    #[serde(rename = "RSE")]
    pub rse: Option<Rse>,
    pub playback_state: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct Midi {
    #[serde(rename = "@table")]
    pub table: Option<String>,
    #[serde(rename = "Volume")]
    pub volume: Option<u8>,
    #[serde(rename = "Pan")]
    pub pan: Option<u8>,
}

#[derive(Deserialize)]
pub(super) struct Instrument {
    #[serde(rename = "@ref")]
    pub reference: Option<String>,
    #[serde(rename = "Name")]
    pub name: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct Rse {
    #[serde(rename = "ChannelStrip")]
    pub strip: Option<Strip>,
}

#[derive(Deserialize)]
pub(super) struct Strip {
    #[serde(rename = "Parameters")]
    pub parameters: Option<String>,
}

#[derive(Deserialize)]
struct Beats {
    #[serde(rename = "Beat", default)]
    values: Vec<Beat>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Beat {
    #[serde(rename = "@id")]
    pub id: i32,
    pub whammy: Option<Whammy>,
    pub ottavia: Option<String>,
    pub hairpin: Option<String>,
    pub barre: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Whammy {
    #[serde(rename = "@originValue")]
    pub origin: Option<f64>,
    #[serde(rename = "@middleValue")]
    pub middle: Option<f64>,
    #[serde(rename = "@destinationValue")]
    pub destination: Option<f64>,
    #[serde(rename = "@originOffset")]
    pub origin_offset: Option<f64>,
    #[serde(rename = "@middleOffset1")]
    pub middle_offset1: Option<f64>,
    #[serde(rename = "@middleOffset2")]
    pub middle_offset2: Option<f64>,
    #[serde(rename = "@destinationOffset")]
    pub destination_offset: Option<f64>,
}

#[derive(Deserialize)]
struct Notes {
    #[serde(rename = "Note", default)]
    values: Vec<Note>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Note {
    #[serde(rename = "@id")]
    pub id: i32,
    pub velocity: Option<u8>,
    pub duration: Option<f64>,
    pub offset: Option<i32>,
    pub relative_velocity: Option<f64>,
    pub properties: Option<Properties>,
}

#[derive(Deserialize)]
pub(super) struct Properties {
    #[serde(rename = "Property", default)]
    pub values: Vec<Property>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Property {
    #[serde(rename = "@name")]
    pub name: String,
    pub variation: Option<i32>,
    pub element: Option<i32>,
    pub step: Option<i32>,
}
