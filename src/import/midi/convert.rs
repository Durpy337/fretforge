use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap},
    path::Path,
};

use midly::MetaMessage;
use uuid::Uuid;

use crate::music::{
    ChannelPerformance, Event as NativeEvent, EventKind, Instrument, InstrumentPreset, Key,
    Measure, Mixer, Note, Pitch, Song, Tempo,
};

use super::*;

const MAX_MEASURES: usize = 20_000;
const MAX_SEGMENTS: usize = 55_000;
const DEFAULT_METER: Meter = Meter {
    beats: 4,
    denominator: 4,
};

#[derive(Default)]
pub(super) struct Score {
    tempos: BTreeMap<Tick, u32>,
    meters: BTreeMap<Tick, Meter>,
    keys: BTreeMap<Tick, Key>,
    markers: BTreeMap<Tick, String>,
    description: String,
    copyright: String,
}

fn insert<T: PartialEq>(
    map: &mut BTreeMap<Tick, T>,
    tick: Tick,
    value: T,
    report: &mut Report,
    event: Event<'_>,
) {
    if map.get(&tick).is_some_and(|previous| *previous != value) {
        report.warn_at(
            WarningKind::Timing,
            "Conflicting tempo or meter events at one native boundary use the last source event.",
            || location(event),
        );
    }
    map.insert(tick, value);
}

impl Score {
    pub(super) fn meta(
        &mut self,
        event: Event<'_>,
        message: MetaMessage<'_>,
        ppq: u16,
        report: &mut Report,
    ) -> Result<(), ImportError> {
        let tick = native_tick(event.tick, ppq);
        match message {
            MetaMessage::Tempo(tempo) => {
                let micros = u64::from(tempo.as_int());
                if micros == 0 {
                    return Err(bad("tempo is zero microseconds per quarter"));
                }
                let bpm = (60_000_000_000 + micros / 2) / micros;
                if !(1_000..=1_000_000).contains(&bpm) {
                    return Err(ImportError::UnsupportedMidi(
                        "authored tempo exceeds the native range of 1–1,000 BPM.",
                    ));
                }
                insert(&mut self.tempos, tick, bpm as u32, report, event);
            }
            MetaMessage::TimeSignature(beats, exponent, click_clocks, subdivisions) => {
                let denominator = 1u8
                    .checked_shl(u32::from(exponent))
                    .filter(|_| beats > 0)
                    .ok_or(ImportError::UnsupportedMidi(
                        "time signature exceeds the native meter range.",
                    ))?;
                insert(
                    &mut self.meters,
                    tick,
                    Meter { beats, denominator },
                    report,
                    event,
                );
                if subdivisions != 8 || !matches!(click_clocks, 12 | 24 | 36 | 48 | 96) {
                    report.warn_at(WarningKind::Timing, "MIDI click and notation subdivisions are not imported as custom metronome settings.", || location(event));
                }
            }
            MetaMessage::Marker(text) => {
                let label = clean_text(text, report);
                if !label.is_empty() {
                    self.markers
                        .entry(tick)
                        .and_modify(|existing| {
                            existing.push_str(" / ");
                            existing.push_str(&label);
                        })
                        .or_insert(label);
                }
            }
            MetaMessage::Copyright(text) => {
                let text = clean_text(text, report);
                if !text.is_empty() {
                    if !self.copyright.is_empty() {
                        self.copyright.push('\n');
                    }
                    self.copyright.push_str(&text);
                }
            }
            MetaMessage::Text(text)
            | MetaMessage::CuePoint(text)
            | MetaMessage::Lyric(text)
            | MetaMessage::ProgramName(text)
            | MetaMessage::DeviceName(text) => {
                let label = match message {
                    MetaMessage::CuePoint(_) => "Cue",
                    MetaMessage::Lyric(_) => "Lyric",
                    MetaMessage::ProgramName(_) => "Program",
                    MetaMessage::DeviceName(_) => "Device",
                    _ => "Text",
                };
                let text = clean_text(text, report);
                if !text.is_empty() {
                    self.describe(label, event, &text);
                }
            }
            MetaMessage::KeySignature(sharps, minor)
                if let Some(key) = Key::new(sharps.into(), minor) =>
            {
                // Tracks often repeat the key. The first one counts.
                if *self.keys.entry(tick).or_insert(key) != key {
                    report.warn_at(
                        WarningKind::Metadata,
                        "Tracks disagree about the key signature. The first one was kept.",
                        || location(event),
                    );
                }
            }
            MetaMessage::KeySignature(sharps, minor) => {
                self.describe(
                    "Key signature",
                    event,
                    &format!(
                        "{sharps} sharps (negative means flats), {}",
                        if minor { "minor" } else { "major" }
                    ),
                );
            }
            MetaMessage::Unknown(0x2f | 0x51 | 0x58, _) => {
                return Err(bad(
                    "invalid End of Track, tempo or time signature meta event",
                ));
            }
            MetaMessage::SmpteOffset(_)
            | MetaMessage::Unknown(..)
            | MetaMessage::SequencerSpecific(_) => {
                report.warn_at(
                    WarningKind::Metadata,
                    "Unsupported MIDI meta events were skipped.",
                    || location(event),
                );
            }
            _ => {}
        }
        Ok(())
    }

    fn describe(&mut self, label: &str, event: Event<'_>, text: &str) {
        use std::fmt::Write;
        if self.description.len() < MAX_METADATA {
            let _ = writeln!(self.description, "{label} at {}: {text}", location(event));
        }
    }

    pub(super) fn build(
        mut self,
        channels: [Channel; 16],
        diagnostics: &mut Diagnostics,
        filename: Option<&str>,
        report: &mut Report,
    ) -> Result<Project, ImportError> {
        let ppq = diagnostics.ppq;
        let mut song = Song::blank();
        let source_name = filename
            .and_then(|filename| Path::new(filename).file_name())
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let fallback = Path::new(source_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        song.title = diagnostics
            .tracks
            .first()
            .map(|track| track.name.as_str())
            .filter(|title| !title.is_empty())
            .or_else(|| (!fallback.is_empty()).then_some(fallback))
            .unwrap_or("Imported MIDI")
            .into();
        song.attribution.source = source_name.into();
        song.attribution.copyright = std::mem::take(&mut self.copyright);
        song.description = format!(
            "Standard MIDI File type {}, {ppq} PPQ, {} source ticks.\n{}",
            diagnostics.format, diagnostics.duration_ticks, self.description
        );
        diagnostics.default_tempo = !self.tempos.contains_key(&0);
        diagnostics.default_meter = !self.meters.contains_key(&0);
        diagnostics.tempo_changes = self.tempos.len();
        diagnostics.meter_changes = self.meters.len();
        self.tempos.entry(0).or_insert(120_000);
        self.meters.entry(0).or_insert(DEFAULT_METER);
        let end = native_tick(diagnostics.duration_ticks, ppq)
            .max(self.tempos.last_key_value().unwrap().0 + 1)
            .max(self.meters.last_key_value().unwrap().0 + 1);
        let mut starts = self.make_measures(&mut song, end, report)?;
        song.tempos = self
            .tempos
            .into_iter()
            .map(|(tick, milli_bpm)| Tempo { tick, milli_bpm })
            .collect();
        if diagnostics.duration_ticks == 0 {
            song.measures[0].length_ticks = None;
            starts[1] = Tick::from(song.measures[0].duration_ticks().unwrap());
        }
        diagnostics.duration_seconds =
            crate::transport::Timeline::new(&song).seconds_at(*starts.last().unwrap() as f64);
        if diagnostics.duration_seconds > 86_400.0 {
            return Err(ImportError::Limit("24 hours of MIDI playback"));
        }
        let mut channel_uses = [0; MAX_TRACKS];
        for channel in channels.iter().filter(|channel| !channel.gates.is_empty()) {
            for &track in &channel.tracks {
                channel_uses[usize::from(track)] += 1;
            }
        }
        let mut segments = 0;
        for (number, channel) in channels.into_iter().enumerate() {
            if channel.gates.is_empty() {
                if !channel.events.is_empty() {
                    report.warn(
                        WarningKind::Controller,
                        "Automation on a channel without note gates was omitted.",
                    );
                }
                continue;
            }
            let ambiguous_name = channel
                .tracks
                .iter()
                .any(|&track| channel_uses[usize::from(track)] > 1);
            let mut track = make_track(number as u8, &channel, ambiguous_name, diagnostics, report);
            add_gates(
                &mut track,
                channel.gates,
                &starts,
                diagnostics,
                report,
                &mut segments,
            )?;
            track
                .events
                .sort_by_key(|e| (e.measure, e.offset_ticks, e.voice));
            track.performance.as_mut().unwrap().events = channel.events;
            song.tracks.push(track);
        }
        report.notes = diagnostics.notes.len();
        report.measures = song.measures.len();
        if diagnostics.notes.is_empty() {
            report.warn(
                WarningKind::Reference,
                "The file contains no paired playable MIDI notes.",
            );
        }
        Ok(Project::new(song))
    }

    fn make_measures(
        &mut self,
        song: &mut Song,
        end: Tick,
        report: &mut Report,
    ) -> Result<Vec<Tick>, ImportError> {
        let mut starts = vec![0];
        let mut meters = self.meters.iter().peekable();
        let mut meter = DEFAULT_METER;
        song.measures.clear();
        while *starts.last().unwrap() < end {
            if song.measures.len() == MAX_MEASURES {
                return Err(ImportError::Limit("20,000 MIDI-derived measures"));
            }
            let start = *starts.last().unwrap();
            if meters.peek().is_some_and(|(tick, _)| **tick == start) {
                meter = *meters.next().unwrap().1;
            }
            let nominal = Tick::from(meter.measure_ticks().unwrap());
            let next_meter = meters.peek().map_or(end, |(tick, _)| **tick);
            let next = (start + nominal).min(next_meter).min(end);
            if next < start + nominal && next != end {
                report.warn_at(
                    WarningKind::Timing,
                    "An off-bar meter change starts a new measure without moving any notes.",
                    || format!("native tick {next}"),
                );
            }
            // A key that starts inside a measure is written at the next one.
            let key = self.keys.range(..=start).next_back();
            song.measures.push(Measure {
                meter,
                key: key.map_or_else(Key::default, |(_, key)| *key),
                length_ticks: (next - start < nominal).then_some((next - start) as u32),
                section: self.markers.remove(&start),
                repeat_start: false,
                repeat_end: None,
                ending_passes: Vec::new(),
                navigation: Vec::new(),
                triplet_feel: None,
            });
            starts.push(next);
        }
        for (tick, marker) in &self.markers {
            use std::fmt::Write;
            let _ = writeln!(song.description, "Marker at native tick {tick}: {marker}");
            report.warn_at(
                WarningKind::Metadata,
                "Off-bar or final markers were retained as text with their tick positions.",
                || format!("native tick {tick}"),
            );
        }
        Ok(starts)
    }
}

fn make_track(
    number: u8,
    channel: &Channel,
    ambiguous_name: bool,
    diagnostics: &Diagnostics,
    report: &mut Report,
) -> crate::music::Track {
    let settings = channel.initial;
    let percussion = number == 9;
    let target = if percussion {
        None
    } else {
        match settings.program {
            24..=31 => Some(InstrumentPreset::Guitar6),
            32..=39 => Some(InstrumentPreset::Bass4),
            _ => None,
        }
    };
    let name = channel
        .tracks
        .iter()
        .filter_map(|&n| {
            let track = &diagnostics.tracks[usize::from(n)];
            (!track.name.is_empty()).then_some(track.name.as_str())
        })
        .collect::<Vec<_>>()
        .join(" / ");
    let name = if name.is_empty() {
        format!("MIDI channel {}", number + 1)
    } else if ambiguous_name {
        format!("{name} (Ch {})", number + 1)
    } else {
        name
    };
    let instrument_name = channel
        .tracks
        .iter()
        .find_map(|&n| {
            let track = &diagnostics.tracks[usize::from(n)];
            (!track.instrument.is_empty()).then(|| track.instrument.clone())
        })
        .unwrap_or_else(|| {
            if percussion {
                "GM percussion".into()
            } else {
                super::names::instrument(settings.program).into()
            }
        });
    let bank = if percussion { 128 } else { 0 };
    if settings.bank != 0 {
        report.warn_at(
            WarningKind::Instrument,
            "Original MIDI bank is retained. Native playback uses a compatible GM bank.",
            || format!("channel {}, bank {}", number + 1, settings.bank),
        );
    }
    if channel.tracks.len() > 1 {
        report.warn_at(
            WarningKind::Instrument,
            "Physical tracks sharing a channel use one native instrument and shared channel state.",
            || {
                format!(
                    "channel {}, source tracks {:?}",
                    number + 1,
                    channel.tracks.iter().map(|n| n + 1).collect::<Vec<_>>()
                )
            },
        );
    }
    let tuning = target.map(|value| value.tuning(false));
    if percussion
        && channel.events.iter().any(|event| {
            matches!(
                event.message,
                ChannelMessage::PitchWheel(_)
                    | ChannelMessage::Control {
                        number: 11 | 64,
                        ..
                    }
            )
        })
    {
        report.warn_at(WarningKind::Controller, "Pitch, expression and pedal events on percussion are retained for MIDI export. Native percussion playback ignores them.", || name.clone());
    }
    if target.is_some() {
        report.warn_at(WarningKind::Fingering, "MIDI does not specify tunings or fingerings. Those shown are calculated from the pitches and can be changed.", || name.clone());
    }
    let source_tracks: Vec<_> = channel.tracks.iter().copied().collect();
    report.tracks.push(super::super::TrackSource {
        name: name.clone(),
        strings: Vec::new(),
        frets: 0,
        capo: 0,
        partial_capo: None,
        program: i32::from(settings.program),
        percussion,
        source_id: Some(i32::from(number)),
        staff: None,
        bank: Some(settings.bank),
    });
    crate::music::Track {
        id: Uuid::new_v4(),
        name,
        instrument: Instrument {
            sound: None,
            library: None,
            name: instrument_name,
            preset: Some(format!("gm:{bank}:{}", settings.program)),
            tuning,
        },
        mixer: Mixer {
            volume: (u16::from(settings.volume) * 100 + 63).div_euclid(127) as u8,
            pan: ((f32::from(settings.pan) - 64.0) * 100.0
                / if settings.pan < 64 { 64.0 } else { 63.0 })
            .round() as i8,
            ..Mixer::default()
        },
        events: Vec::new(),
        articulation_spans: Vec::new(),
        spare: Vec::new(),
        tuplets: Vec::new(),
        performance: Some(ChannelPerformance {
            source_channel: number,
            source_tracks,
            source_bank: settings.bank,
            events: Vec::new(),
        }),
    }
}

fn add_gates(
    track: &mut crate::music::Track,
    mut gates: Vec<Gate>,
    starts: &[Tick],
    diagnostics: &mut Diagnostics,
    report: &mut Report,
    segments: &mut usize,
) -> Result<(), ImportError> {
    let ppq = diagnostics.ppq;
    let track_index = report.tracks.len() - 1;
    gates.sort_by_key(|gate| (gate.attack.tick, gate.attack.order));
    let mut chords: BTreeMap<(Tick, Tick), Vec<Note>> = BTreeMap::new();
    for gate in gates {
        if gate.attack.tick == gate.end {
            report.warn_at(
                WarningKind::Timing,
                "A zero-length MIDI gate was omitted.",
                || {
                    format!(
                        "track {}, source tick {}, pitch {}",
                        gate.attack.track + 1,
                        gate.end,
                        gate.key
                    )
                },
            );
            continue;
        }
        let mut on = native_tick(gate.attack.tick, ppq);
        let mut off = native_tick(gate.end, ppq);
        if on == off {
            report.warn_at(
                WarningKind::Timing,
                "A positive gate below the native grid was represented by one tick.",
                || {
                    format!(
                        "track {}, source ticks {}–{}",
                        gate.attack.track + 1,
                        gate.attack.tick,
                        gate.end
                    )
                },
            );
            if off == *starts.last().unwrap() {
                on -= 1;
            } else {
                off += 1;
            }
        }
        let note = Note {
            spelling: None,
            id: Uuid::new_v4(),
            pitch: Pitch(i16::from(gate.key)),
            fingering: None,
            velocity: gate.attack.velocity,
            tie_to: None,
            articulations: Vec::new(),
        };
        diagnostics.notes.push(SourceNote {
            physical_track: gate.attack.track,
            channel: track.performance.as_ref().unwrap().source_channel,
            onset: gate.attack.tick,
            gate_end: gate.end,
            key: gate.key,
            velocity: gate.attack.velocity,
            release_velocity: gate.release_velocity,
            native_track: track_index,
            native: note.id,
        });
        chords.entry((on, off)).or_default().push(note);
    }
    let mut occupied: BinaryHeap<Reverse<(Tick, u16)>> = BinaryHeap::new();
    let mut open: BinaryHeap<Reverse<u16>> = BinaryHeap::new();
    let mut next_voice = 0u16;
    for ((on, off), mut notes) in chords {
        while let Some(&Reverse((end, voice))) = occupied.peek() {
            if end > on {
                break;
            }
            occupied.pop();
            open.push(Reverse(voice));
        }
        let voice = if let Some(Reverse(voice)) = open.pop() {
            voice
        } else {
            let voice = next_voice;
            next_voice = next_voice
                .checked_add(1)
                .ok_or(ImportError::Limit("MIDI voice lanes"))?;
            voice
        };
        occupied.push(Reverse((off, voice)));
        let mut measure = starts.partition_point(|&start| start <= on) - 1;
        let mut position = on;
        while position < off {
            *segments += notes.len();
            if *segments > MAX_SEGMENTS {
                return Err(ImportError::Limit("55,000 native MIDI note segments"));
            }
            let end = off.min(starts[measure + 1]);
            let continuation = (end < off).then(|| {
                notes
                    .iter_mut()
                    .map(|note| {
                        let mut next = note.clone();
                        next.id = Uuid::new_v4();
                        note.tie_to = Some(next.id);
                        next
                    })
                    .collect()
            });
            track.events.push(NativeEvent {
                measure: measure as u32,
                voice,
                offset_ticks: (position - starts[measure]) as u32,
                duration_ticks: (end - position) as u32,
                kind: EventKind::Chord(notes),
            });
            let Some(next) = continuation else { break };
            notes = next;
            position = end;
            measure += 1;
        }
    }
    Ok(())
}
