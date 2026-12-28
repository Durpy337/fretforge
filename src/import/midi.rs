//! Standard MIDI File import on the native 480 PPQ grid.
mod convert;
mod names;

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use midly::{Format, Header, MetaMessage, MidiMessage, Timing, TrackEventKind};
use uuid::Uuid;

use crate::{
    music::{ChannelEvent, ChannelMessage, MAX_CHANNEL_EVENTS, Meter, TICKS_PER_QUARTER, Tick},
    project::Project,
};

use super::{ImportError, Report, WarningKind};

pub(super) const MAX_INPUT: usize = 8 * 1024 * 1024;
const MAX_TRACKS: usize = 128;
const MAX_EVENTS: usize = 200_000;
const MAX_NOTES: usize = 40_000;
const MAX_WHOLE_QUARTERS: Tick = 100_000;
const MAX_TEXT: usize = 4096;
const MAX_METADATA: usize = 65_536;
const MAX_SYSEX: usize = 65_536;

#[derive(Debug)]
pub struct Diagnostics {
    pub format: u8,
    pub ppq: u16,
    pub tracks: Vec<SourceTrack>,
    pub channel_count: usize,
    pub duration_ticks: Tick,
    pub duration_seconds: f64,
    pub tempo_changes: usize,
    pub meter_changes: usize,
    pub default_tempo: bool,
    pub default_meter: bool,
    pub rounded_boundaries: usize,
    /// Worst rounding difference as a numerator in units of 1/source PPQ native ticks.
    pub max_error_numerator: u64,
    pub notes: Vec<SourceNote>,
}

#[derive(Debug, Default)]
pub struct SourceTrack {
    pub name: String,
    pub instrument: String,
    pub end: Tick,
}

#[derive(Debug)]
pub struct SourceNote {
    pub physical_track: u16,
    pub channel: u8,
    pub onset: Tick,
    pub gate_end: Tick,
    pub key: u8,
    pub velocity: u8,
    pub release_velocity: u8,
    pub native_track: usize,
    pub native: Uuid,
}

#[derive(Clone, Copy)]
struct Event<'a> {
    tick: Tick,
    track: u16,
    kind: TrackEventKind<'a>,
}

#[derive(Clone, Copy)]
struct Attack {
    track: u16,
    tick: Tick,
    velocity: u8,
    order: usize,
}

struct Gate {
    attack: Attack,
    end: Tick,
    key: u8,
    release_velocity: u8,
}

#[derive(Default)]
struct Channel {
    tracks: BTreeSet<u16>,
    events: Vec<ChannelEvent>,
    gates: Vec<Gate>,
    initial: Initial,
    started: bool,
}

#[derive(Clone, Copy)]
struct Initial {
    bank_msb: u8,
    bank_lsb: u8,
    bank: u16,
    program: u8,
    volume: u8,
    pan: u8,
}

impl Default for Initial {
    fn default() -> Self {
        Self {
            bank_msb: 0,
            bank_lsb: 0,
            bank: 0,
            program: 0,
            volume: 100,
            pan: 64,
        }
    }
}

fn bad(message: impl Into<String>) -> ImportError {
    ImportError::MalformedMidi(message.into())
}

pub(super) fn header(bytes: &[u8]) -> Result<Header, ImportError> {
    if bytes.len() > MAX_INPUT {
        return Err(ImportError::Limit("8 MiB MIDI input"));
    }
    if !bytes.starts_with(b"MThd") {
        return Err(bad("missing MThd header"));
    }
    let (header, tracks) = midly::parse(bytes).map_err(|e| bad(e.to_string()))?;
    let count = bytes
        .get(10..12)
        .map(|b| usize::from(u16::from_be_bytes([b[0], b[1]])))
        .unwrap_or(0);
    if count > MAX_TRACKS {
        return Err(ImportError::Limit("128 physical MIDI tracks"));
    }
    if count == 0 || (header.format == Format::SingleTrack && count != 1) {
        return Err(bad("invalid track count for the SMF type"));
    }
    // Check the actual extent and identity of every chunk before iterating events.
    let header_len = u32::from_be_bytes(bytes[4..8].try_into().unwrap()) as usize;
    if header_len != 6 {
        return Err(bad("the SMF header must contain exactly six bytes"));
    }
    let mut chunks = tracks.unread();
    for _ in 0..count {
        let prefix = chunks
            .get(..8)
            .filter(|b| &b[..4] == b"MTrk")
            .ok_or_else(|| bad("missing MTrk chunk"))?;
        let size = u32::from_be_bytes(prefix[4..8].try_into().unwrap()) as usize;
        chunks = chunks[8..]
            .get(size..)
            .ok_or_else(|| bad("truncated MTrk chunk"))?;
    }
    if !chunks.is_empty() {
        return Err(bad("extra bytes or tracks after the declared MTrk chunks"));
    }
    Ok(header)
}

fn decode<'a>(
    bytes: &'a [u8],
    report: &mut Report,
) -> Result<(Diagnostics, Vec<Event<'a>>), ImportError> {
    let (header, tracks) = midly::parse(bytes).map_err(|e| bad(e.to_string()))?;
    let format = match header.format {
        Format::SingleTrack => 0,
        Format::Parallel => 1,
        Format::Sequential => {
            return Err(ImportError::UnsupportedMidi(
                "SMF type 2 contains independent sequences.",
            ));
        }
    };
    let ppq = match header.timing {
        Timing::Metrical(ppq) if ppq.as_int() != 0 => ppq.as_int(),
        Timing::Metrical(_) => return Err(bad("PPQ division is zero")),
        Timing::Timecode(..) => {
            return Err(ImportError::UnsupportedMidi(
                "SMPTE timecode has no authoritative musical beat grid.",
            ));
        }
    };
    let mut diagnostics = Diagnostics {
        format,
        ppq,
        tracks: Vec::new(),
        channel_count: 0,
        duration_ticks: 0,
        duration_seconds: 0.0,
        tempo_changes: 0,
        meter_changes: 0,
        default_tempo: true,
        default_meter: true,
        rounded_boundaries: 0,
        max_error_numerator: 0,
        notes: Vec::new(),
    };
    let mut events = Vec::new();
    let mut metadata = 0;
    for (track, iter) in tracks.enumerate() {
        let track = track as u16;
        let mut source = SourceTrack::default();
        let mut ended = false;
        for item in iter.map_err(|e| bad(e.to_string()))? {
            let item = item.map_err(|e| bad(format!("track {}: {e}", track + 1)))?;
            if ended {
                return Err(bad(format!(
                    "track {} contains events after End of Track",
                    track + 1
                )));
            }
            source.end = source
                .end
                .checked_add(u64::from(item.delta.as_int()))
                .ok_or(ImportError::Limit("MIDI time accumulation"))?;
            if source.end > MAX_WHOLE_QUARTERS * Tick::from(ppq) {
                return Err(ImportError::Limit("100,000 MIDI quarter notes"));
            }
            let text = match item.kind {
                TrackEventKind::Meta(
                    MetaMessage::TrackName(text)
                    | MetaMessage::InstrumentName(text)
                    | MetaMessage::Text(text)
                    | MetaMessage::Copyright(text)
                    | MetaMessage::Marker(text)
                    | MetaMessage::CuePoint(text)
                    | MetaMessage::Lyric(text)
                    | MetaMessage::ProgramName(text)
                    | MetaMessage::DeviceName(text)
                    | MetaMessage::SequencerSpecific(text)
                    | MetaMessage::Unknown(_, text),
                ) => Some(text),
                TrackEventKind::SysEx(payload) | TrackEventKind::Escape(payload) => {
                    if payload.len() > MAX_SYSEX {
                        return Err(ImportError::Limit("64 KiB per MIDI SysEx or escape event"));
                    }
                    None
                }
                _ => None,
            };
            if let Some(text) = text {
                metadata += text.len();
                if text.len() > MAX_TEXT || metadata > MAX_METADATA {
                    return Err(ImportError::Limit("MIDI text or opaque metadata"));
                }
            }
            match item.kind {
                TrackEventKind::Meta(MetaMessage::EndOfTrack) => ended = true,
                TrackEventKind::Meta(MetaMessage::TrackName(text)) if source.name.is_empty() => {
                    source.name = clean_text(text, report);
                }
                TrackEventKind::Meta(MetaMessage::InstrumentName(text))
                    if source.instrument.is_empty() =>
                {
                    source.instrument = clean_text(text, report);
                }
                TrackEventKind::Meta(MetaMessage::MidiPort(port)) if port.as_int() != 0 => {
                    return Err(ImportError::UnsupportedMidi(
                        "multiple MIDI ports or non-default port routing are not supported.",
                    ));
                }
                _ => {}
            }
            if events.len() == MAX_EVENTS {
                return Err(ImportError::Limit("200,000 MIDI events"));
            }
            events.push(Event {
                tick: source.end,
                track,
                kind: item.kind,
            });
        }
        if !ended {
            return Err(bad(format!("track {} is missing End of Track", track + 1)));
        }
        diagnostics.duration_ticks = diagnostics.duration_ticks.max(source.end);
        diagnostics.tracks.push(source);
    }
    events.sort_by_key(|event| (event.tick, event.track));
    Ok((diagnostics, events))
}

fn clean_text(bytes: &[u8], report: &mut Report) -> String {
    let text = String::from_utf8_lossy(bytes);
    if matches!(text, std::borrow::Cow::Owned(_)) {
        report.warn(
            WarningKind::Metadata,
            "Non-UTF-8 MIDI text was decoded with replacement characters.",
        );
    }
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect::<String>()
        .trim()
        .to_owned()
}

fn native_tick(tick: Tick, ppq: u16) -> Tick {
    let numerator = tick * Tick::from(TICKS_PER_QUARTER);
    (numerator + Tick::from(ppq) / 2) / Tick::from(ppq)
}

struct Pairing {
    pending: BTreeMap<(u8, u8), VecDeque<Attack>>,
    channels: [Channel; 16],
    attacks: usize,
    automation: usize,
}

impl Default for Pairing {
    fn default() -> Self {
        Self {
            pending: BTreeMap::new(),
            channels: std::array::from_fn(|_| Channel::default()),
            attacks: 0,
            automation: 0,
        }
    }
}

impl Pairing {
    fn receive(
        &mut self,
        event: Event<'_>,
        decoder_channel: u8,
        message: MidiMessage,
        ppq: u16,
        report: &mut Report,
    ) -> Result<(), ImportError> {
        let channel = &mut self.channels[usize::from(decoder_channel)];
        channel.tracks.insert(event.track);
        match message {
            MidiMessage::NoteOn { key, vel } if vel.as_int() > 0 => {
                if self.attacks == MAX_NOTES {
                    return Err(ImportError::Limit("40,000 MIDI note attacks"));
                }
                let queue = self
                    .pending
                    .entry((decoder_channel, key.as_int()))
                    .or_default();
                if !queue.is_empty() {
                    report.warn_at(
                        WarningKind::Reference,
                        "Overlapping identical notes use FIFO note-off pairing.",
                        || location(event),
                    );
                }
                if !channel.started {
                    let pending_bank = u16::from(channel.initial.bank_msb) * 128
                        + u16::from(channel.initial.bank_lsb);
                    if pending_bank != channel.initial.bank {
                        self.automation += 2;
                        if self.automation > MAX_CHANNEL_EVENTS {
                            return Err(ImportError::Limit(
                                "60,000 MIDI channel performance events",
                            ));
                        }
                        for (number, value) in [
                            (0, channel.initial.bank_msb),
                            (32, channel.initial.bank_lsb),
                        ] {
                            channel.events.push(ChannelEvent {
                                tick: native_tick(event.tick, ppq),
                                message: ChannelMessage::Control { number, value },
                            });
                        }
                    }
                }
                queue.push_back(Attack {
                    track: event.track,
                    tick: event.tick,
                    velocity: vel.as_int(),
                    order: self.attacks,
                });
                self.attacks += 1;
                channel.started = true;
            }
            MidiMessage::NoteOn { key, vel } | MidiMessage::NoteOff { key, vel } => {
                let queue = self
                    .pending
                    .entry((decoder_channel, key.as_int()))
                    .or_default();
                if let Some(attack) = queue.pop_front() {
                    channel.gates.push(Gate {
                        attack,
                        end: event.tick,
                        key: key.as_int(),
                        release_velocity: vel.as_int(),
                    });
                } else {
                    report.warn_at(
                        WarningKind::Reference,
                        "Unmatched MIDI note-off was ignored.",
                        || location(event),
                    );
                }
            }
            message => {
                if let MidiMessage::Controller { controller, .. } = message
                    && matches!(controller.as_int(), 120 | 123..=127)
                {
                    for ((_, key), queue) in self
                        .pending
                        .range_mut((decoder_channel, 0)..=(decoder_channel, 127))
                    {
                        for attack in queue.drain(..) {
                            channel.gates.push(Gate {
                                attack,
                                end: event.tick,
                                key: *key,
                                release_velocity: 0,
                            });
                        }
                    }
                    report.warn_at(WarningKind::Controller, "Channel mode releases open note gates. All Sound Off is approximated with note releases in synthesis.", || location(event));
                }
                let Some(message) = automation(channel, message, report, event) else {
                    return Ok(());
                };
                self.automation += 1;
                if self.automation > MAX_CHANNEL_EVENTS {
                    return Err(ImportError::Limit("60,000 MIDI channel performance events"));
                }
                channel.events.push(ChannelEvent {
                    tick: native_tick(event.tick, ppq),
                    message,
                });
            }
        }
        Ok(())
    }
}

fn location(event: Event<'_>) -> String {
    format!(
        "physical track {}, source tick {}",
        event.track + 1,
        event.tick
    )
}

fn automation(
    channel: &mut Channel,
    message: MidiMessage,
    report: &mut Report,
    event: Event<'_>,
) -> Option<ChannelMessage> {
    let message = match message {
        MidiMessage::ProgramChange { program } => {
            if !channel.started {
                channel.initial.program = program.as_int();
                channel.initial.bank =
                    u16::from(channel.initial.bank_msb) * 128 + u16::from(channel.initial.bank_lsb);
                return None;
            }
            report.warn_at(WarningKind::Instrument, "Program automation is preserved for MIDI export. Playback uses the initial program.", || location(event));
            ChannelMessage::Program(program.as_int())
        }
        MidiMessage::PitchBend { bend } => ChannelMessage::PitchWheel(bend.0.as_int()),
        MidiMessage::Controller { controller, value } => {
            let number = controller.as_int();
            let value = value.as_int();
            if !channel.started && matches!(number, 0 | 7 | 10 | 32) {
                match number {
                    0 => channel.initial.bank_msb = value,
                    32 => channel.initial.bank_lsb = value,
                    7 => channel.initial.volume = value,
                    10 => channel.initial.pan = value,
                    _ => unreachable!("only initial mixer and bank controls are consumed"),
                }
                return None;
            }
            if !matches!(number, 6 | 11 | 38 | 64 | 100 | 101 | 120 | 121 | 123) {
                report.warn_at(WarningKind::Controller, "Some channel controllers are retained for inspection and MIDI export. Native playback does not apply them.", || format!("CC {number}, {}", location(event)));
            }
            if number == 6 && value >= 48 {
                report.warn_at(WarningKind::Controller, "Pitch-wheel offsets above the synth's 48-semitone range are clipped during native playback. The source controller is retained.", || location(event));
            }
            ChannelMessage::Control { number, value }
        }
        MidiMessage::ChannelAftertouch { vel } => {
            report.warn_at(
                WarningKind::Controller,
                "Channel pressure is preserved for MIDI export only.",
                || location(event),
            );
            ChannelMessage::Pressure(vel.as_int())
        }
        MidiMessage::Aftertouch { key, vel } => {
            report.warn_at(
                WarningKind::Controller,
                "Polyphonic pressure is preserved for MIDI export only.",
                || location(event),
            );
            ChannelMessage::KeyPressure {
                key: key.as_int(),
                value: vel.as_int(),
            }
        }
        _ => return None,
    };
    Some(message)
}

pub(super) fn convert(
    bytes: &[u8],
    filename: Option<&str>,
    report: &mut Report,
) -> Result<Project, ImportError> {
    let (mut diagnostics, events) = decode(bytes, report)?;
    let mut pairing = Pairing::default();
    let mut timing = convert::Score::default();
    let ppq = diagnostics.ppq;
    let mut last = None;
    for event in events {
        if last != Some(event.tick) {
            let scaled = event.tick * Tick::from(TICKS_PER_QUARTER);
            let error = (native_tick(event.tick, ppq) * Tick::from(ppq)).abs_diff(scaled);
            diagnostics.rounded_boundaries += usize::from(error > 0);
            diagnostics.max_error_numerator = diagnostics.max_error_numerator.max(error);
            last = Some(event.tick);
        }
        match event.kind {
            TrackEventKind::Midi { channel, message } => {
                pairing.receive(event, channel.as_int(), message, ppq, report)?
            }
            TrackEventKind::Meta(message) => timing.meta(event, message, ppq, report)?,
            TrackEventKind::SysEx(bytes) | TrackEventKind::Escape(bytes) => {
                report.warn_at(WarningKind::Controller, "SysEx and escaped packets were skipped. Payloads are never executed or exported.", || format!("{} bytes, {}", bytes.len(), location(event)));
            }
        }
    }
    for ((channel, key), queue) in pairing.pending {
        for attack in queue {
            report.warn_at(WarningKind::Reference, "Unterminated notes were omitted because no authored gate end could be established.", || format!("channel {}, key {key}, track {}, tick {}", channel + 1, attack.track + 1, attack.tick));
        }
    }
    if diagnostics.rounded_boundaries != 0 {
        report.warn_at(
            WarningKind::Timing,
            "Absolute MIDI boundaries were rounded to the 480 PPQ grid without quantization.",
            || {
                format!(
                    "{} boundaries rounded, maximum error {:.6} native ticks",
                    diagnostics.rounded_boundaries,
                    diagnostics.max_error_numerator as f64 / f64::from(ppq)
                )
            },
        );
    }
    diagnostics.channel_count = pairing
        .channels
        .iter()
        .filter(|channel| !channel.tracks.is_empty())
        .count();
    let project = timing.build(pairing.channels, &mut diagnostics, filename, report)?;
    if diagnostics.notes.len() > 512
        && let Err(reason) = crate::audio::sequence::Sequence::new(&project.song)
    {
        report.warn_at(
            WarningKind::Timing,
            "The arrangement exceeds the synthesized playback budget.",
            || reason,
        );
    }
    report.version = Some(format!("SMF {} · {} PPQ", diagnostics.format, ppq));
    report.midi = Some(diagnostics);
    Ok(project)
}
