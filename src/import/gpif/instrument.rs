//! GPIF instrument, mixer and sounding pitch conventions.
use guitarpro::io::gpif as gp;
use uuid::Uuid;

use super::{Lane, fallback, xml};
use crate::{
    import::{Format, ImportError, Report, TrackSource, WarningKind as W, malformed},
    music::{Fingering, Instrument, Mixer, Pitch, Track, Tuning},
};

#[derive(Clone, Copy)]
pub(super) struct Route {
    percussion: bool,
    partial_capo: bool,
}

pub(super) fn track(
    source: &gp::Track,
    extra: &xml::Track,
    lane: Lane,
    report: &mut Report,
) -> Result<(Track, Route), ImportError> {
    let modern = report.format == Format::Gp;
    let mut name = fallback(&source.name, "Imported Guitar Pro track");
    if lane.staff_count > 1 {
        name.push_str(&format!(" (staff {})", lane.staff + 1));
    }
    if name.len() > 4096 {
        return Err(ImportError::Limit("4 KiB GPIF track names"));
    }
    if source.sounds.as_ref().is_some_and(|s| s.sounds.len() > 128)
        || source
            .automations
            .as_ref()
            .is_some_and(|a| a.automations.len() > 4096)
    {
        return Err(ImportError::Limit(
            "128 GPIF sounds or 4,096 track automations",
        ));
    }
    let midi = source
        .general_midi
        .as_ref()
        .or(source.midi_connection.as_ref());
    let midi_settings = extra
        .general_midi
        .as_ref()
        .or(extra.midi_connection.as_ref());
    let table = midi_settings.and_then(|m| m.table.as_deref());
    let instrument_type = source
        .instrument_set
        .as_ref()
        .and_then(|set| set.kind.as_deref());
    let percussion = table.is_some_and(|table| table.eq_ignore_ascii_case("Percussion"))
        || instrument_type == Some("drumKit")
        || (table.is_none()
            && (!modern || instrument_type.is_none())
            && midi.and_then(|m| m.primary_channel) == Some(9));
    let sound_index = if modern {
        initial_sound(source, extra, &name, report)
    } else {
        0
    };
    let sound = source
        .sounds
        .as_ref()
        .and_then(|s| s.sounds.get(sound_index));
    let sound_program = sound.and_then(|s| s.midi.as_ref()?.program);
    let route_program = midi.and_then(|m| m.program);
    let program = if modern {
        sound_program.or(route_program)
    } else {
        route_program.or(sound_program)
    };
    let bank = extra
        .sounds
        .as_ref()
        .and_then(|sounds| sounds.values.get(sound_index))
        .and_then(|sound| sound.midi.as_ref())
        .and_then(|midi| {
            if midi.msb.is_none() && midi.lsb.is_none() {
                return None;
            }
            let (msb, lsb) = (midi.msb.unwrap_or_default(), midi.lsb.unwrap_or_default());
            if msb > 127 || lsb > 127 {
                report.warn_at(W::Instrument, "Invalid GPIF MIDI bank is ignored.", || {
                    name.clone()
                });
                return None;
            }
            Some(u16::from(msb) * 128 + u16::from(lsb))
        });
    if let Some(bank) = bank.filter(|&bank| bank != 0 && (bank != 128 || !percussion)) {
        report.warn_at(W::Instrument, "Source MIDI bank has no guaranteed bundled equivalent. The equivalent GM program or standard drum kit is used.", || format!("{name}: bank {bank}"));
    }
    if extra.rse.is_some()
        || sound.is_some()
        || (!modern
            && source
                .automations
                .as_ref()
                .is_some_and(|a| !a.automations.is_empty()))
        || (percussion && program.is_some_and(|program| program != 0))
    {
        report.warn_at(W::Instrument, "Proprietary tones, alternate drum kits or track automation are replaced by a stationary General MIDI route.", || name.clone());
    }
    let native_program = if percussion {
        0
    } else {
        program
            .and_then(|p| u8::try_from(p).ok().filter(|&p| p < 128))
            .unwrap_or_else(|| {
                report.warn_at(
                    W::Instrument,
                    "Missing or invalid MIDI program. General MIDI piano is used.",
                    || name.clone(),
                );
                0
            })
    };
    let staff_props = source
        .staves
        .as_ref()
        .and_then(|s| s.staves.get(lane.staff)?.properties.as_ref());
    let property = |key: &str| {
        staff_props
            .and_then(|props| props.properties.iter().find(|p| p.name == key))
            .or_else(|| {
                if lane.staff_count > 1 {
                    return None;
                }
                source
                    .properties
                    .as_ref()?
                    .properties
                    .iter()
                    .find(|p| p.name == key)
            })
    };
    let keyboard = modern
        && instrument_type.is_some_and(|kind| {
            let kind = kind.to_ascii_lowercase();
            [
                "piano",
                "keyboard",
                "organ",
                "harpsichord",
                "clavinet",
                "synth",
            ]
            .iter()
            .any(|instrument| kind.contains(instrument))
        });
    let capo = property("CapoFret").and_then(|p| p.fret).unwrap_or(0);
    if !(0..=36).contains(&capo) {
        return Err(malformed("GPIF capo is outside 0–36"));
    }
    let partial_capo = property("PartialCapoFret")
        .and_then(|p| p.fret)
        .filter(|&fret| modern && fret > 0);
    if partial_capo.is_some() {
        report.warn_at(W::Instrument, "Partial capo has no native mapping. Explicit sounding pitches are kept and contradictory fingerings are omitted.", || name.clone());
    }
    if modern
        && source.transpose.as_ref().is_some_and(|t| {
            t.chromatic.unwrap_or_default() != 0 || t.octave.unwrap_or_default() != 0
        })
    {
        report.warn_at(
            W::Instrument,
            "Display transposition is omitted. Concert playback pitches are preserved.",
            || name.clone(),
        );
    }
    let mut open = Vec::new();
    let source_tuning = property("Tuning").and_then(|p| p.pitches.as_deref());
    if keyboard && source_tuning.is_some_and(|pitches| !pitches.trim().is_empty()) {
        report.warn_at(W::Instrument, "Keyboard track contains guitar display fingering. Its sounding pitches use a non-fretted instrument.", || name.clone());
    }
    if !percussion
        && !keyboard
        && let Some(pitches) = source_tuning
    {
        for pitch in pitches.split_whitespace() {
            if open.len() == 12 {
                return Err(ImportError::Limit("12 GPIF strings"));
            }
            let pitch = pitch
                .parse::<i8>()
                .ok()
                .filter(|p| (0..=127).contains(p))
                .ok_or_else(|| malformed("invalid GPIF tuning pitch"))?;
            open.push(pitch);
        }
    }
    let frets = if open.is_empty() {
        0
    } else {
        extra
            .fret_count
            .or_else(|| {
                property("FretCount")
                    .and_then(|p| p.number.or(p.fret))
                    .and_then(|f| u16::try_from(f).ok())
            })
            .unwrap_or_else(|| {
                report.warn_at(
                    W::Instrument,
                    "The fretted instrument has no fret count. The display allows up to 36 frets.",
                    || name.clone(),
                );
                36
            })
    };
    if frets > 96 {
        return Err(ImportError::Limit("96 frets per GPIF instrument"));
    }
    let tuning = (!open.is_empty())
        .then(|| {
            Tuning::new(
                open.iter()
                    .map(|&p| Pitch(i16::from(p) + capo as i16))
                    .collect(),
                frets,
            )
        })
        .transpose()
        .map_err(|e| malformed(e.to_string()))?;
    if capo != 0 && tuning.is_some() {
        report.warn_at(
            W::Instrument,
            "Capo is encoded in the effective open pitches with the original capo-relative frets.",
            || name.clone(),
        );
    }
    let mut mixer = Mixer {
        volume: midi_settings
            .and_then(|m| m.volume)
            .filter(|&v| v <= 127)
            .map_or(100, |v| (u16::from(v) * 100 / 127) as u8),
        pan: midi_settings
            .and_then(|m| m.pan)
            .filter(|&p| p <= 127)
            .map_or(0, |p| {
                ((i16::from(p) - 64) as f32 / if p >= 64 { 63.0 } else { 64.0 } * 100.0).round()
                    as i8
            }),
        muted: extra.playback_state.as_deref() == Some("Mute"),
        solo: extra.playback_state.as_deref() == Some("Solo"),
    };
    if let Some(parameters) = extra
        .rse
        .as_ref()
        .and_then(|r| r.strip.as_ref()?.parameters.as_deref())
    {
        let param = |index| {
            parameters
                .split_whitespace()
                .nth(index)
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|x| (0.0..=1.0).contains(x))
        };
        if let Some(pan) = param(11) {
            mixer.pan = (pan * 200.0 - 100.0).round() as i8;
        }
        if let Some(volume) = param(12) {
            mixer.volume = (volume * 100.0).round() as u8;
        }
    }
    report.tracks.push(TrackSource {
        source_id: Some(source.id),
        staff: modern.then_some(lane.staff),
        bank,
        name: name.clone(),
        strings: open
            .iter()
            .enumerate()
            .map(|(i, &pitch)| (i as i8, pitch))
            .collect(),
        frets: frets as u8,
        capo,
        program: program.unwrap_or(-1),
        percussion,
        partial_capo,
    });
    let instrument_name = extra
        .instrument
        .as_ref()
        .and_then(|i| i.name.as_ref().or(i.reference.as_ref()))
        .or_else(|| sound.and_then(|s| s.name.as_ref()))
        .or_else(|| extra.instrument_set.as_ref()?.name.as_ref())
        .filter(|s| !s.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| name.clone());
    Ok((
        Track {
            id: Uuid::new_v4(),
            name,
            instrument: Instrument {
                sound: None,
                name: instrument_name,
                library: None,
                tuning,
                preset: Some(format!(
                    "gm:{}:{native_program}",
                    if percussion { 128 } else { 0 }
                )),
            },
            mixer,
            events: Vec::new(),
            articulation_spans: Vec::new(),
            spare: Vec::new(),
            tuplets: Vec::new(),
            performance: None,
        },
        Route {
            percussion,
            partial_capo: partial_capo.is_some(),
        },
    ))
}

fn initial_sound(source: &gp::Track, extra: &xml::Track, name: &str, report: &mut Report) -> usize {
    let mut initial = 0;
    for automation in source.automations.iter().flat_map(|a| &a.automations) {
        let kind = automation.automation_type.as_str();
        if kind == "Sound" && automation.bar == 0 && automation.position == 0.0 {
            let index = automation
                .value
                .as_ref()
                .and_then(|value| value.items.first())
                .and_then(|key| {
                    let mut parts = key.trim().splitn(3, ';');
                    let (path, name, role) = (parts.next()?, parts.next()?, parts.next()?);
                    source
                        .sounds
                        .as_ref()?
                        .sounds
                        .iter()
                        .enumerate()
                        .position(|(i, sound)| {
                            sound.path.as_deref().unwrap_or("") == path
                                && sound.name.as_deref().unwrap_or("") == name
                                && extra
                                    .sounds
                                    .as_ref()
                                    .and_then(|sounds| sounds.values.get(i))
                                    .and_then(|sound| sound.role.as_deref())
                                    .unwrap_or("")
                                    == role
                        })
                });
            if let Some(index) = index {
                initial = index;
            } else {
                report.warn_at(
                    W::Reference,
                    "Initial sound automation does not reference a declared GPIF sound.",
                    || name.into(),
                );
            }
        } else {
            report.warn_at(W::Instrument, "Track automation is reported without changing the native mixer or instrument route.", || {
                format!("{name} · M{} at {} · {kind}", i64::from(automation.bar) + 1, automation.position)
            });
        }
    }
    initial
}

pub(super) fn drum_map(extra: &xml::Track) -> Result<Vec<Option<i16>>, ImportError> {
    let values = extra
        .instrument_set
        .iter()
        .flat_map(|set| &set.elements)
        .flat_map(|elements| &elements.values)
        .flat_map(|element| &element.articulations)
        .flat_map(|articulations| &articulations.values);
    let mut map = Vec::new();
    for articulation in values {
        if map.len() == 1024 {
            return Err(ImportError::Limit(
                "1,024 GPIF percussion articulations per track",
            ));
        }
        map.push(articulation.key.filter(|key| (0..=127).contains(key)));
    }
    Ok(map)
}

pub(super) fn note(
    source: &gp::Note,
    extra: &xml::Note,
    tuning: Option<&Tuning>,
    route: Route,
    drum_map: &[Option<i16>],
    modern: bool,
) -> (Option<Pitch>, Option<Fingering>, bool) {
    let property = |name| source.properties.properties.iter().find(|p| p.name == name);
    let supplement = |name| {
        extra
            .properties
            .as_ref()?
            .values
            .iter()
            .find(|p| p.name == name)
    };
    let midi = property("Midi")
        .or_else(|| property("MidiPitch"))
        .and_then(|p| p.number)
        .filter(|p| (0..=127).contains(p))
        .map(|p| Pitch(p as i16));
    if route.percussion {
        let pair = supplement("Element")
            .and_then(|p| p.element)
            .zip(supplement("Variation").and_then(|p| p.variation));
        let mapped = pair.and_then(|(element, variation)| drum(element, variation));
        let mapped_key = extra
            .instrument_articulation
            .and_then(|id| usize::try_from(id).ok())
            .and_then(|index| drum_map.get(index).copied().flatten())
            .map(Pitch);
        return (
            midi.or(mapped_key).or(mapped.map(|(key, _)| Pitch(key))),
            None,
            midi.is_none()
                && mapped_key.is_none()
                && mapped.is_some_and(|(_, approximate)| approximate),
        );
    }
    let string = property("String")
        .and_then(|p| p.string)
        .and_then(|s| u32::try_from(s).ok());
    let fret = property("Fret")
        .and_then(|p| p.fret)
        .and_then(|f| u16::try_from(f).ok());
    let fingering = string
        .zip(fret)
        .map(|(string, fret)| Fingering { string, fret });
    let fretted = fingering
        .zip(tuning)
        .and_then(|(f, tuning)| tuning.pitch_at(f).ok());
    let concert = property("ConcertPitch")
        .and_then(|p| p.pitch.as_ref())
        .and_then(|pitch| concert_pitch(pitch, modern));
    let octave = property("Octave").and_then(|p| p.number);
    let tone = supplement("Tone")
        .and_then(|p| p.step)
        .or_else(|| property("Tone").and_then(|p| p.number));
    let octave_tone = octave
        .zip(tone)
        .and_then(|(octave, tone)| octave.checked_mul(12)?.checked_add(tone))
        .filter(|p| (0..=127).contains(p))
        .map(|p| Pitch(p as i16));
    let pitch = if modern {
        midi.or(octave_tone)
            .or(concert)
            .or(fretted.filter(|_| !route.partial_capo))
    } else {
        midi.or(concert).or(fretted).or(octave_tone)
    };
    (
        pitch,
        fingering.filter(|_| fretted.is_some() && pitch == fretted),
        false,
    )
}

fn concert_pitch(pitch: &gp::Pitch, modern: bool) -> Option<Pitch> {
    let step = match pitch.step.as_str() {
        "C" => 0,
        "D" => 2,
        "E" => 4,
        "F" => 5,
        "G" => 7,
        "A" => 9,
        "B" => 11,
        _ => return None,
    };
    let accidental = match pitch.accidental.as_deref().unwrap_or("") {
        "" | "Natural" | "natural" => 0,
        "#" | "Sharp" | "sharp" => 1,
        "b" | "Flat" | "flat" => -1,
        "##" | "x" => 2,
        "bb" => -2,
        _ => return None,
    };
    let value = pitch
        .octave
        .checked_add(i32::from(!modern))?
        .checked_mul(12)?
        .checked_add(step + accidental)?;
    (0..=127).contains(&value).then_some(Pitch(value as i16))
}

fn drum(element: i32, variation: i32) -> Option<(i16, bool)> {
    if !(0..=2).contains(&variation) {
        return None;
    }
    // GP6 element meanings cross-checked against alphaTab. Articulations
    // without a standard GM equivalent use the same instrument's closest hit.
    let (key, approximate) = match (element, variation) {
        (0, _) => (35, false),
        (1, 0) => (38, false),
        (1, 2) => (37, false),
        (1, _) => (38, true),
        (2..=4, _) => (56, element != 3 || variation != 0),
        (5, _) => (43, false),
        (6, _) => (45, false),
        (7, _) => (47, false),
        (8, _) => (48, false),
        (9, _) => (50, false),
        (10, 2) => (46, false),
        (10, _) => (42, variation != 0),
        (11, _) => (44, false),
        (12, _) => (57, variation != 0),
        (13, _) => (49, variation != 0),
        (14, _) => (55, variation != 0),
        (15, 2) => (53, false),
        (15, _) => (51, variation != 0),
        (16, _) => (52, variation != 0),
        _ => return None,
    };
    Some((key, approximate))
}
