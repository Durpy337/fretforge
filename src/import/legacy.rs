//! Conversion of the parser's legacy score into the native project model.
use super::rhythm::{Groups, SourceRhythm, Time};
use std::collections::{BTreeMap, HashMap};

use guitarpro as gp;
use uuid::Uuid;

use super::{Format, ImportError, Report, TrackSource, WarningKind as W};
use crate::{music::*, project::Project};

pub(super) fn parse(data: &[u8], format: Format) -> Result<gp::Song, ImportError> {
    check_prefix(data, format)?;
    let mut song = gp::Song::default();
    match format {
        Format::Gp3 => song.read_gp3(data),
        Format::Gp4 => song.read_gp4(data),
        Format::Gp5 => song.read_gp5(data),
        Format::Gpx | Format::Gp | Format::Midi | Format::SongsterrJson => {
            return Err(ImportError::UnsupportedFormat);
        }
    }
    .map_err(|error| ImportError::Malformed(error.to_string()))?;
    Ok(song)
}

/// Read only the prefix lengths and dimensions before the upstream parser
/// allocates score objects. These offsets follow the pinned legacy readers.
fn check_prefix(data: &[u8], format: Format) -> Result<(), ImportError> {
    let later_gp5 = format == Format::Gp5 && data[1..=usize::from(data[0])].ends_with(b"5.10");
    let mut bytes = &data[31..];
    fn skip(bytes: &mut &[u8], count: usize) -> Result<(), ImportError> {
        *bytes = bytes
            .get(count..)
            .ok_or_else(|| ImportError::Malformed("truncated score prefix".into()))?;
        Ok(())
    }
    fn integer(bytes: &mut &[u8]) -> Result<usize, ImportError> {
        let array = bytes
            .first_chunk::<4>()
            .copied()
            .ok_or_else(|| ImportError::Malformed("truncated score prefix".into()))?;
        skip(bytes, 4)?;
        usize::try_from(i32::from_le_bytes(array))
            .map_err(|_| ImportError::Malformed("negative prefix length or count".into()))
    }
    fn string(bytes: &mut &[u8]) -> Result<(), ImportError> {
        let length = integer(bytes)?;
        if length > 64 * 1024 {
            return Err(ImportError::Limit("64 KiB source text field"));
        }
        skip(bytes, length)
    }
    for _ in 0..if format == Format::Gp5 { 9 } else { 8 } {
        string(&mut bytes)?;
    }
    let notices = integer(&mut bytes)?;
    if notices > 1024 {
        return Err(ImportError::Limit("1,024 source notices"));
    }
    for _ in 0..notices {
        string(&mut bytes)?;
    }
    if format != Format::Gp5 {
        skip(&mut bytes, 1)?;
    }
    if format != Format::Gp3 {
        skip(&mut bytes, 4)?;
        for _ in 0..5 {
            skip(&mut bytes, 4)?;
            string(&mut bytes)?;
        }
    }
    if format == Format::Gp5 {
        if later_gp5 {
            skip(&mut bytes, 19)?;
        }
        skip(&mut bytes, 30)?;
        for _ in 0..11 {
            string(&mut bytes)?;
        }
    }
    skip(
        &mut bytes,
        64 * 12
            + match format {
                Format::Gp3 => 8,
                Format::Gp4 => 9,
                Format::Gp5 => 51 + usize::from(later_gp5),
                Format::Gpx | Format::Gp | Format::Midi | Format::SongsterrJson => {
                    return Err(ImportError::UnsupportedFormat);
                }
            },
    )?;
    let measures = integer(&mut bytes)?;
    let tracks = integer(&mut bytes)?;
    if !(1..=4096).contains(&measures) || !(1..=32).contains(&tracks) {
        return Err(ImportError::Limit("1–32 tracks and 1–4,096 measures"));
    }
    Ok(())
}

pub(super) fn convert(source: gp::Song, report: &mut Report) -> Result<Project, ImportError> {
    if source.tracks.len() > 32 || source.measure_headers.len() > 4096 {
        return Err(ImportError::Limit("32 tracks or 4096 measures"));
    }
    if source.tracks.is_empty() || source.measure_headers.is_empty() {
        return Err(ImportError::Malformed("missing tracks or measures".into()));
    }
    let mut song = Song::blank();
    song.title = name(&source.name, "Imported Guitar Pro score");
    song.artist = source.artist;
    song.album = source.album;
    song.description = [
        source.subtitle,
        source.date,
        source.instructions,
        source.comments,
        source.notice.join("\n"),
    ]
    .into_iter()
    .filter(|s| !s.trim().is_empty())
    .collect::<Vec<_>>()
    .join("\n");
    song.attribution.copyright = source.copyright;
    song.attribution.source = format!("Guitar Pro {:?}", report.format);
    for (name, role) in [
        (source.words, "Lyrics"),
        (source.author, "Music"),
        (source.writer, "Writer"),
        (source.transcriber, "Transcription"),
    ] {
        if !name.trim().is_empty() {
            song.contributors.push(Contributor {
                name,
                role: role.into(),
            });
        }
    }
    if [
        song.title.len(),
        song.artist.len(),
        song.album.len(),
        song.description.len(),
        song.attribution.copyright.len(),
    ]
    .into_iter()
    .any(|n| n > 64 * 1024)
        || song.contributors.iter().any(|c| c.name.len() > 64 * 1024)
    {
        return Err(ImportError::Limit("64 KiB per metadata field"));
    }
    report.warn(W::Metadata, "Page layout, lyrics, chord diagrams and engraving annotations are outside native format 2 import.");
    song.measures.clear();
    let mut starts = vec![0];
    // Older files name the first key once for the song. It lasts until a measure has its own.
    let mut song_key = Key::new(source.key.key.into(), source.key.is_minor).unwrap_or_default();
    for h in &source.measure_headers {
        let written = &h.key_signature;
        let key = match Key::new(written.key.into(), written.is_minor) {
            Some(key) if key != Key::default() => {
                song_key = Key::default();
                key
            }
            _ => song_key,
        };
        let meter = Meter {
            beats: u8::try_from(h.time_signature.numerator).unwrap_or(0),
            denominator: u8::try_from(h.time_signature.denominator.value).unwrap_or(0),
        };
        let length = meter
            .measure_ticks()
            .filter(|_| meter.denominator <= 128)
            .ok_or_else(|| ImportError::InvalidScore("invalid meter".into()))?;
        let section = h
            .marker
            .as_ref()
            .map(|m| m.title.trim().to_owned())
            .filter(|s| !s.is_empty());
        if section.as_ref().is_some_and(|s| s.len() > 4096) {
            return Err(ImportError::Limit("4 KiB marker"));
        }
        let navigation: Vec<_> = h
            .directions
            .iter()
            .map(|direction| format!("{direction:?}"))
            .collect();
        if !navigation.is_empty() {
            report.warn_at(
                W::Navigation,
                "Legacy navigation kept as inert source instructions.",
                || format!("M{} · {}", song.measures.len() + 1, navigation.join(", ")),
            );
        }
        let ending_passes = (1..=8)
            .filter(|pass| h.repeat_alternative & (1 << (pass - 1)) != 0)
            .collect();
        let feel = if h.triplet_feel != gp::TripletFeel::None {
            &h.triplet_feel
        } else {
            &source.triplet_feel
        };
        let triplet_feel = (*feel != gp::TripletFeel::None).then(|| format!("{feel:?}"));
        if let Some(name) = &triplet_feel {
            report.warn_at(
                W::Timing,
                "Legacy triplet feel is preserved as written metadata.",
                || format!("M{} · {name}", song.measures.len() + 1),
            );
        }
        song.measures.push(Measure {
            meter,
            key,
            section,
            length_ticks: None,
            navigation,
            triplet_feel,
            ending_passes,
            repeat_start: h.repeat_open,
            repeat_end: u8::try_from(i16::from(h.repeat_close) + 1)
                .ok()
                .filter(|&n| n >= 2),
        });
        starts.push(starts.last().copied().unwrap_or(0) + Tick::from(length));
    }
    let mut tempos = BTreeMap::from([(0, i32::from(source.tempo))]);
    for track in source.tracks {
        let channel = source
            .channels
            .get(track.channel_index)
            .ok_or_else(|| ImportError::Malformed("invalid MIDI channel reference".into()))?;
        song.tracks.push(convert_track(
            track,
            channel.instrument,
            &starts,
            &mut tempos,
            report,
        )?);
    }
    song.tempos = tempos
        .into_iter()
        .map(|(tick, bpm)| {
            if !(1..=1000).contains(&bpm) {
                return Err(ImportError::InvalidScore(format!("invalid tempo {bpm}")));
            }
            Ok(Tempo {
                tick,
                milli_bpm: bpm as u32 * 1000,
            })
        })
        .collect::<Result<_, _>>()?;
    report.measures = song.measures.len();
    Ok(Project::new(song))
}

fn name(value: &str, fallback: &str) -> String {
    if value.trim().is_empty() {
        fallback.into()
    } else {
        value.trim().into()
    }
}

#[derive(Clone, Copy)]
struct Previous {
    event: usize,
    note: usize,
    end: Tick,
    fret: i16,
}

/// Destination-bearing flags apply only to the next contiguous beat in this
/// voice. Keeping this separate from tie history prevents searching through
/// rests, other-string attacks, and empty measure tails.
struct Outgoing {
    event: usize,
    note: usize,
    string: i8,
    fret: i16,
    end: Tick,
    hammer: bool,
    legato: bool,
    shift: bool,
    dead: bool,
}

impl Outgoing {
    fn resolve(self, track: &mut Track, target: Option<(Uuid, i16)>, report: &mut Report) {
        let event = &mut track.events[self.event];
        let EventKind::Chord(notes) = &mut event.kind else {
            unreachable!()
        };
        let note = &mut notes[self.note];
        let mut problem = None;
        match target.filter(|&(_, fret)| fret != self.fret) {
            Some((target, fret)) => {
                let technique = if self.legato {
                    TransitionTechnique::LegatoSlide
                } else if self.shift {
                    TransitionTechnique::ShiftSlide
                } else if fret < self.fret {
                    TransitionTechnique::PullOff
                } else {
                    TransitionTechnique::HammerOn
                };
                note.articulations
                    .push(Articulation::Transition { technique, target });
                if (self.shift && self.legato) || (self.hammer && (self.shift || self.legato)) {
                    problem = Some(
                        "Multiple connected effects specify one destination; the explicit slide is used for playback.",
                    );
                }
            }
            None if target.is_some() => {
                problem =
                    Some("The next fret is unchanged; no pitch-changing transition was inferred.")
            }
            None => {
                problem = Some(
                    "No different fretted destination on the next contiguous same-voice beat; no connection was inferred.",
                )
            }
        }
        if let Some(reason) = problem {
            let code = if self.shift || self.legato {
                "outgoing slide"
            } else {
                "outgoing hammer/pull"
            };
            let flags = format!(
                "hammer/pull={}, legato slide={}, shift slide={}",
                self.hammer, self.legato, self.shift
            );
            note.articulations
                .push(super::technique::opaque_reason(code, &flags, reason));
            report.technique_at(&format!("{code}: {reason}"), || {
                format!(
                    "{} · M{} V{} · beat offset {} ticks · string {}",
                    track.name,
                    event.measure + 1,
                    event.voice + 1,
                    event.offset_ticks,
                    self.string,
                )
            });
        }
    }
}

fn convert_track(
    source: gp::Track,
    program: i32,
    starts: &[Tick],
    tempos: &mut BTreeMap<Tick, i32>,
    report: &mut Report,
) -> Result<Track, ImportError> {
    let name = name(&source.name, "Imported track");
    if source.strings.len() > 8 || name.len() > 4096 {
        return Err(ImportError::Limit("8 strings or 4 KiB track name"));
    }
    let percussion = source.percussion_track;
    let fretted = !percussion
        && ((24..=39).contains(&program)
            || source.banjo_track
            || source.twelve_stringed_guitar_track
            || program == 107);
    let capo = i16::try_from(source.offset)
        .ok()
        .filter(|n| (0..=36).contains(n))
        .ok_or_else(|| ImportError::Malformed("invalid capo".into()))?;
    let tuning = if fretted && !source.strings.is_empty() {
        Some(
            Tuning::new(
                source
                    .strings
                    .iter()
                    .map(|&(_, p)| Pitch(i16::from(p) + capo))
                    .collect(),
                u16::from(source.fret_count),
            )
            .map_err(|e| ImportError::InvalidScore(e.to_string()))?,
        )
    } else {
        None
    };
    if capo != 0 && fretted {
        report.warn(
            W::Instrument,
            "Capo is represented in the effective open pitches; frets remain capo-relative.",
        );
    }
    if source.use_rse || (!percussion && !(0..=127).contains(&program)) {
        report.warn(W::Instrument, "Source tone uses the available General MIDI patch in place of proprietary or invalid instrument settings.");
    }
    report.tracks.push(TrackSource {
        staff: None,
        bank: None,
        partial_capo: None,
        source_id: None,
        name: name.clone(),
        strings: source.strings.clone(),
        frets: source.fret_count,
        capo: source.offset,
        program,
        percussion,
    });
    let preset = if percussion {
        "gm:128:0".into()
    } else {
        format!("gm:0:{}", program.clamp(0, 127))
    };
    let mut track = Track {
        id: Uuid::new_v4(),
        name: name.clone(),
        instrument: Instrument {
            sound: None,
            name,
            preset: Some(preset),
            library: None,
            tuning,
        },
        mixer: Mixer {
            muted: source.mute,
            solo: source.solo,
            ..Mixer::default()
        },
        events: Vec::new(),
        articulation_spans: Vec::new(),
        spare: Vec::new(),
        tuplets: Vec::new(),
        performance: None,
    };
    let mut previous = HashMap::<(u16, i8), Previous>::new();
    let mut outgoing = BTreeMap::<u16, Vec<Outgoing>>::new();
    let mut graces = Vec::new();
    for (measure, bar) in source.measures.iter().enumerate() {
        let start = starts[measure];
        let length = (starts[measure + 1] - start) as u32;
        for (voice, part) in bar.voices.iter().enumerate() {
            let voice = voice as u16;
            let mut clock = Time::ZERO;
            let mut groups = Groups::default();
            let whole_bar_rest = part
                .beats
                .iter()
                .filter(|b| b.status != gp::BeatStatus::Empty)
                .count()
                == 1;
            for beat in &part.beats {
                if beat.status == gp::BeatStatus::Empty {
                    continue;
                }
                let rhythm = SourceRhythm::legacy(&beat.duration)?;
                let exact = if whole_bar_rest
                    && beat.status == gp::BeatStatus::Rest
                    && beat.duration.value == 1
                {
                    Time::new(i128::from(length), 1)
                } else {
                    rhythm.time()
                };
                let offset = clock.ticks();
                clock = clock.add(exact)?;
                let end = clock.ticks();
                if exact.den != 1 || clock.den != 1 {
                    report.warn(
                        W::Timing,
                        "Fractional ticks rounded at cumulative beat boundaries.",
                    );
                }
                if end > length || end <= offset {
                    return Err(ImportError::InvalidScore(format!(
                        "beat does not fit measure {}",
                        measure + 1
                    )));
                }
                if let Some(mix) = &beat.effect.mix_table_change {
                    if let Some(tempo) = &mix.tempo {
                        let bpm = i32::from(tempo.value);
                        if tempos
                            .insert(start + Tick::from(offset), bpm)
                            .is_some_and(|old| old != bpm)
                            && start + Tick::from(offset) != 0
                        {
                            report.warn(
                                W::Timing,
                                "Conflicting tempo changes use the last track's value.",
                            );
                        }
                        if tempo.duration != 0 {
                            report.warn(
                                W::Timing,
                                "Tempo ramps are represented as immediate tempo changes.",
                            );
                        }
                    }
                    if mix.instrument.is_some()
                        || mix.volume.is_some()
                        || mix.balance.is_some()
                        || mix.use_rse
                        || mix.wah.is_some()
                        || mix.chorus.is_some()
                        || mix.reverb.is_some()
                        || mix.phaser.is_some()
                        || mix.tremolo.is_some()
                    {
                        report.warn(
                            W::Instrument,
                            "Mid-song mixer, tone and instrument changes are unavailable.",
                        );
                    }
                }
                let mut notes = Vec::new();
                let mut next_outgoing = Vec::new();
                for n in &beat.notes {
                    if n.kind == gp::NoteType::Rest {
                        continue;
                    }
                    if report.notes >= 100_000 {
                        return Err(ImportError::Limit("100,000 notes"));
                    }
                    let string = source
                        .strings
                        .iter()
                        .position(|&(index, _)| index == n.string);
                    let key = (voice, n.string);
                    let onset = start + Tick::from(offset);
                    let prior = previous
                        .get(&key)
                        .copied()
                        .filter(|prior| prior.event < track.events.len());
                    let tied = (n.kind == gp::NoteType::Tie)
                        .then(|| prior.filter(|p| p.end == onset))
                        .flatten();
                    // A contiguous same-voice source is authoritative for a tie.
                    let value = tied.map_or(n.value, |p| p.fret);
                    let fret = u16::try_from(value)
                        .map_err(|_| ImportError::Malformed("negative fret".into()))?;
                    let pitch = if percussion {
                        value
                    } else {
                        let index = string.ok_or_else(|| {
                            ImportError::Malformed("invalid note string reference".into())
                        })?;
                        i16::from(source.strings[index].1) + value + if fretted { capo } else { 0 }
                    };
                    if !(0..=127).contains(&pitch) {
                        report.warn(W::Instrument, "A pitch outside MIDI range is retained in the score but cannot sound through General MIDI.");
                    }
                    let fingering = string
                        .filter(|_| {
                            track.instrument.tuning.is_some()
                                && fret <= u16::from(source.fret_count)
                        })
                        .map(|index| Fingering {
                            string: index as u32,
                            fret,
                        });
                    if fretted && fingering.is_none() {
                        report.warn(W::Fingering, "A fret exceeds the declared instrument range; sounding pitch was retained.");
                    }
                    let id = Uuid::new_v4();
                    let mut articulations =
                        super::technique::map(n, &beat.effect, end - offset, report);
                    if let Some(prior) = tied {
                        let EventKind::Chord(old_notes) = &mut track.events[prior.event].kind
                        else {
                            unreachable!()
                        };
                        old_notes[prior.note].tie_to = Some(id);
                    } else if n.kind == gp::NoteType::Tie {
                        articulations.push(super::technique::opaque_reason(
                            "unresolved tie", &n.kind, "No contiguous same-voice note on this string; retained as a separate attack.",
                        ));
                    }
                    let legato = n.effect.slides.contains(&gp::SlideType::LegatoSlideTo);
                    let shift = n.effect.slides.contains(&gp::SlideType::ShiftSlideTo);
                    if n.effect.hammer || legato || shift {
                        next_outgoing.push(Outgoing {
                            event: track.events.len(),
                            note: notes.len(),
                            string: n.string,
                            fret: value,
                            end: start + Tick::from(end),
                            hammer: n.effect.hammer,
                            legato,
                            shift,
                            dead: n.kind == gp::NoteType::Dead || percussion,
                        });
                    }
                    previous.insert(
                        key,
                        Previous {
                            event: track.events.len(),
                            note: notes.len(),
                            end: start + Tick::from(end),
                            fret: value,
                        },
                    );
                    if let Some(grace) = &n.effect.grace {
                        graces.push(super::grace::Request {
                            event: track.events.len(),
                            note: notes.len(),
                            effect: grace.clone(),
                            tied: n.kind == gp::NoteType::Tie,
                        });
                    }
                    for mark in &articulations {
                        if let Articulation::Imported(data) = mark {
                            let reason = data.payload["reason"]
                                .as_str()
                                .unwrap_or("Incomplete mapping.");
                            report.technique_at(&format!("{}: {reason}", data.code), || {
                                let effect: String = data.payload["effect"]
                                    .as_str()
                                    .unwrap_or("")
                                    .chars()
                                    .take(160)
                                    .collect();
                                format!(
                                    "{} · M{} V{} · tick {onset} · string {} · {effect}",
                                    track.name,
                                    measure + 1,
                                    voice + 1,
                                    n.string
                                )
                            });
                        }
                    }
                    notes.push(Note {
                        spelling: None,
                        id,
                        pitch: Pitch(pitch),
                        velocity: n.velocity.clamp(1, 127) as u8,
                        fingering,
                        tie_to: None,
                        articulations,
                    });
                    report.notes += 1;
                }
                if let Some(pending) = outgoing.insert(voice, next_outgoing) {
                    for link in pending {
                        let target = beat
                            .notes
                            .iter()
                            .filter(|n| n.kind != gp::NoteType::Rest)
                            .zip(&notes)
                            .find(|(n, _)| n.string == link.string);
                        let destination = target.and_then(|(n, native)| {
                            (link.end == start + Tick::from(offset)
                                && !link.dead
                                && n.kind == gp::NoteType::Normal)
                                .then_some((native.id, n.value))
                        });
                        link.resolve(&mut track, destination, report);
                    }
                }
                let event = Event {
                    measure: measure as u32,
                    voice,
                    offset_ticks: offset,
                    duration_ticks: end - offset,
                    kind: if notes.is_empty() {
                        EventKind::Rest
                    } else {
                        EventKind::Chord(notes)
                    },
                };
                groups.visit(&mut track, &event, offset, end - offset, rhythm, report);
                track.events.push(event);
            }
            groups.finish(&track, report);
        }
    }
    for pending in outgoing.into_values() {
        for link in pending {
            link.resolve(&mut track, None, report);
        }
    }
    super::grace::materialize(&mut track, starts, graces, report)?;
    Ok(track)
}

pub(super) fn duration(d: &gp::model::legacy::key_signature::Duration) -> Result<f64, ImportError> {
    if d.value == 0 || d.tuplet_enters == 0 || d.tuplet_times == 0 {
        return Err(ImportError::Malformed("invalid rhythmic duration".into()));
    }
    let dots = if d.double_dotted {
        1.75
    } else if d.dotted {
        1.5
    } else {
        1.0
    };
    Ok(1920.0 * dots * f64::from(d.tuplet_times)
        / (f64::from(d.value) * f64::from(d.tuplet_enters)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{
        bank,
        sequence::Sequence,
        synth::{Command, Mix, Renderer, TrackMix},
    };

    #[test]
    fn decoded_arrangement_preserves_repeat_timing_voices_ties_and_instrument_roles() {
        let note = |string, value, kind| gp::Note {
            string,
            value,
            kind,
            ..Default::default()
        };
        let beat = |notes| gp::Beat {
            notes,
            status: gp::BeatStatus::Normal,
            ..Default::default()
        };
        let mut triplet = beat(vec![note(8, 4, gp::NoteType::Normal)]);
        triplet.duration.tuplet_enters = 7;
        triplet.duration.tuplet_times = 4;
        triplet.effect.mix_table_change = Some(gp::model::legacy::mix_table::MixTableChange {
            tempo: Some(gp::model::legacy::mix_table::MixTableItem {
                value: 140,
                ..Default::default()
            }),
            ..Default::default()
        });
        let first = beat(vec![note(1, 1, gp::NoteType::Normal)]);
        let tie = beat(vec![note(1, 1, gp::NoteType::Tie)]);
        let headers = vec![
            gp::MeasureHeader {
                repeat_open: true,
                time_signature: gp::TimeSignature {
                    numerator: 2,
                    ..Default::default()
                },
                ..Default::default()
            },
            gp::MeasureHeader {
                repeat_close: 1,
                repeat_alternative: 1,
                time_signature: gp::TimeSignature {
                    numerator: 3,
                    ..Default::default()
                },
                ..Default::default()
            },
        ];
        let voice = |beats| gp::Voice {
            beats,
            ..Default::default()
        };
        let bar = |voices| gp::Measure {
            voices,
            ..Default::default()
        };
        let guitar = gp::Track {
            name: "Eight-string study".into(),
            fret_count: 24,
            strings: vec![
                (1, 64),
                (2, 59),
                (3, 55),
                (4, 50),
                (5, 45),
                (6, 40),
                (7, 35),
                (8, 30),
            ],
            measures: vec![
                bar(vec![
                    voice(vec![first.clone(), first]),
                    voice(vec![triplet]),
                ]),
                bar(vec![voice(vec![tie])]),
            ],
            ..Default::default()
        };
        let bass = gp::Track {
            channel_index: 1,
            name: "Bass".into(),
            fret_count: 20,
            strings: vec![(1, 55), (2, 50), (3, 45), (4, 40)],
            measures: vec![
                bar(vec![voice(vec![beat(vec![note(
                    4,
                    0,
                    gp::NoteType::Normal,
                )])])]),
                bar(vec![]),
            ],
            ..Default::default()
        };
        let drums = gp::Track {
            channel_index: 2,
            percussion_track: true,
            name: "Drums".into(),
            measures: vec![
                bar(vec![voice(vec![beat(vec![note(
                    1,
                    36,
                    gp::NoteType::Normal,
                )])])]),
                bar(vec![]),
            ],
            ..Default::default()
        };
        let source = gp::Song {
            name: "Original subdivision study".into(),
            tempo: 100,
            measure_headers: headers,
            channels: [27, 33, 0]
                .into_iter()
                .map(|instrument| gp::audio::midi::MidiChannel {
                    instrument,
                    ..Default::default()
                })
                .collect(),
            tracks: vec![guitar, bass, drums],
            ..Default::default()
        };
        let mut report = Report::new(Format::Gp5);
        let project = convert(source, &mut report).unwrap();
        project.validate().unwrap();
        let song = &project.song;
        assert_eq!(song.measures[1].repeat_end, Some(2));
        assert_eq!(song.measures[1].meter.beats, 3);
        assert_eq!(song.tempos[0].milli_bpm, 140_000);
        let track = &song.tracks[0];
        assert_eq!(
            track
                .instrument
                .tuning
                .as_ref()
                .unwrap()
                .open_strings()
                .len(),
            8
        );
        let EventKind::Chord(a) = &track.events[1].kind else {
            panic!("tie source")
        };
        let EventKind::Chord(b) = &track.events[3].kind else {
            panic!("tie target")
        };
        assert_eq!(a[0].tie_to, Some(b[0].id));
        assert_eq!(track.events[2].duration_ticks, 274);
        assert_eq!(track.events[2].voice, 1);
        assert_eq!(
            song.tracks[1]
                .instrument
                .tuning
                .as_ref()
                .unwrap()
                .open_strings()
                .len(),
            4
        );
        assert_eq!(
            song.tracks[2].instrument.preset.as_deref(),
            Some("gm:128:0")
        );
        assert!(song.tracks[2].instrument.tuning.is_none());
        assert_eq!(song.measures[1].ending_passes, [1]);
        assert!(report.warnings.iter().any(|w| w.kind == W::Timing));
        let sequence = std::sync::Arc::new(Sequence::new(song).unwrap());
        assert_eq!(sequence.order.occurrences().len(), 3);
        let mixes = song
            .tracks
            .iter()
            .map(|track| TrackMix {
                mixer: Mix::from(&track.mixer),
                preset: bank::Preset::for_track(track, 27),
            })
            .collect::<Vec<_>>();
        let mut renderer =
            Renderer::new(sequence, bank::load(None).unwrap(), 48_000, &mixes, 0.65).unwrap();
        renderer.command(Command::Play {
            seconds: 0.0,
            speed: 1.0,
            revision: 1,
        });
        renderer.render(4800, |_, _| {});
        assert!(renderer.peak > 0.001);
    }
}
