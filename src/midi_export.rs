//! Format 1 export from the native performance timeline.
use std::{collections::HashMap, fmt, path::Path};

use midly::{
    Format, Header, MetaMessage, MidiMessage, PitchBend, Smf, Timing, TrackEvent, TrackEventKind,
};

use crate::{
    audio::{
        bank::Preset,
        sequence::{ScheduledNote, Sequence},
    },
    music::{ChannelMessage, Key, Meter, Song, TICKS_PER_QUARTER, Tick, Track},
};

const DRUMS: u8 = 9;
const MAX_EVENTS: usize = 1_000_000;
const MAX_DELTA: Tick = (1 << 28) - 1;
const BEND_STEP: Tick = 4;

#[derive(Debug)]
pub struct ExportError(String);

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for ExportError {}

impl From<std::io::Error> for ExportError {
    fn from(error: std::io::Error) -> Self {
        Self(error.to_string())
    }
}

#[derive(Debug)]
pub struct Report {
    pub tracks: usize,
    pub attacks: usize,
    pub ppq: u16,
    pub expanded_measures: usize,
    pub warnings: Vec<&'static str>,
}

pub struct Exported {
    pub bytes: Vec<u8>,
    pub report: Report,
}

impl Exported {
    /// Writes a new file atomically, including when the selected target is a symlink.
    pub fn save_new(&self, path: &Path) -> std::io::Result<()> {
        use std::io::Write;
        let directory = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
        temporary.write_all(&self.bytes)?;
        temporary.as_file().sync_all()?;
        temporary
            .persist_noclobber(path)
            .map_err(|error| error.error)?;
        Ok(())
    }
}

pub fn export(song: &Song) -> Result<Exported, ExportError> {
    let performance = Sequence::new(song).map_err(ExportError)?;
    let occurrences = performance.order.occurrences();
    let end = occurrences
        .last()
        .map_or(0, |o| o.expanded_start + o.length);
    let mut report = Report {
        tracks: song.tracks.len(),
        attacks: performance.notes.len(),
        ppq: TICKS_PER_QUARTER as u16,
        expanded_measures: occurrences.len(),
        warnings: Vec::new(),
    };
    report.warnings.push("MIDI preserves a performance. Guitar fingerings, written notation, SoundFont choices and practice settings are not encoded.");
    if song.tracks.iter().any(|track| track.performance.is_some()) {
        report.warnings.push("MIDI export uses native gates. Original release velocities and inert source text are not encoded.");
    }
    if song
        .measures
        .iter()
        .any(|measure| !measure.navigation.is_empty() || measure.triplet_feel.is_some())
    {
        report
            .warnings
            .push("Advanced navigation and source swing annotations remain unperformed.");
    }
    if performance.skipped_pitches != 0 {
        return Err(ExportError(
            "The project contains pitches outside MIDI's 0–127 key range.".into(),
        ));
    }
    if song
        .tracks
        .iter()
        .any(|track| track.mixer.muted || track.mixer.solo)
    {
        report.warnings.push(
            "All tracks are exported, including tracks muted or excluded by the project mixer.",
        );
    }
    let repeated = occurrences
        .windows(2)
        .any(|pair| pair[0].written_start + pair[0].length != pair[1].written_start);
    let mut used = [false; 16];
    used[usize::from(DRUMS)] = true;
    let mut tracks = Vec::with_capacity(song.tracks.len());
    let mut have_drums = false;
    for track in &song.tracks {
        let preset = Preset::for_track(track, 27);
        let channel = if preset.bank == 128 {
            if have_drums {
                return Err(ExportError(
                    "Multiple independent percussion tracks require multiple MIDI ports.".into(),
                ));
            }
            have_drums = true;
            DRUMS
        } else {
            let Some(index) = used.iter().position(|&assigned| !assigned) else {
                return Err(ExportError("Format 1 export supports up to 15 independent melodic channels and one percussion channel.".into()));
            };
            used[index] = true;
            index as u8
        };
        let mut output = OutputTrack::new(track, preset, channel);
        output.automation(track, repeated, &mut report)?;
        tracks.push(output);
    }
    let mut pool = Auxiliaries {
        free_at: std::array::from_fn(|i| if used[i] { Tick::MAX } else { 0 }),
        owner: [None; 16],
    };
    let mut keys = HashMap::new();
    let mut notes: Vec<_> = performance.notes.iter().collect();
    notes.sort_by_key(|note| (note.on_tick, note.track, note.key, note.gate_tick));
    let mut event_budget = 0;
    let mut have_note_modulation = false;
    for note in notes {
        let track = &mut tracks[note.track];
        let channel = if note.has_note_modulation() {
            if track.channel == DRUMS
                || song.tracks[note.track]
                    .performance
                    .as_ref()
                    .is_some_and(|p| !p.events.is_empty())
            {
                return Err(ExportError("Independent note modulation cannot be combined with percussion or imported channel automation on the same track.".into()));
            }
            have_note_modulation = true;
            let channel = pool.assign(note)?;
            track.modulate(channel, note, &mut event_budget)?;
            channel
        } else {
            track.channel
        };
        let key = (channel, note.key);
        if keys.get(&key).is_some_and(|&off| off > note.gate_tick) {
            return Err(ExportError(format!(
                "Overlapping key {} gates on channel {} close out of FIFO order.",
                note.key,
                channel + 1
            )));
        }
        keys.insert(key, note.gate_tick);
        track.midi(
            note.on_tick,
            5,
            channel,
            MidiMessage::NoteOn {
                key: note.key.into(),
                vel: note.velocity.into(),
            },
        );
        track.midi(
            note.gate_tick,
            2,
            channel,
            MidiMessage::NoteOff {
                key: note.key.into(),
                vel: 0.into(),
            },
        );
        event_budget += 2;
        if event_budget > MAX_EVENTS {
            return Err(ExportError("MIDI export exceeds the event limit.".into()));
        }
    }
    if have_note_modulation {
        report.warnings.push("Continuous pitch and expression curves are sampled every four native ticks on isolated melodic channels.");
    }
    let mut smf = Smf::new(Header::new(
        Format::Parallel,
        Timing::Metrical(report.ppq.into()),
    ));
    smf.tracks
        .push(finish(conductor(song, &performance)?, end)?);
    for output in tracks {
        smf.tracks.push(finish(output.events, end)?);
    }
    let mut bytes = Vec::new();
    smf.write_std(&mut bytes)?;
    Ok(Exported { bytes, report })
}

type Timed<'a> = (Tick, u8, TrackEventKind<'a>);

fn finish(mut events: Vec<Timed<'_>>, end: Tick) -> Result<Vec<TrackEvent<'_>>, ExportError> {
    events.push((end, u8::MAX, TrackEventKind::Meta(MetaMessage::EndOfTrack)));
    events.sort_by_key(|(tick, priority, _)| (*tick, *priority));
    let mut previous = 0;
    events
        .into_iter()
        .map(|(tick, _, kind)| {
            let delta = tick - previous;
            previous = tick;
            if delta > MAX_DELTA {
                return Err(ExportError(
                    "An event gap exceeds the Standard MIDI File delta limit.".into(),
                ));
            }
            Ok(TrackEvent {
                delta: (delta as u32).into(),
                kind,
            })
        })
        .collect()
}

fn conductor<'a>(song: &'a Song, sequence: &Sequence) -> Result<Vec<Timed<'a>>, ExportError> {
    let mut events = vec![(
        0,
        0,
        TrackEventKind::Meta(MetaMessage::TrackName(song.title.as_bytes())),
    )];
    if !song.attribution.copyright.is_empty() {
        events.push((
            0,
            0,
            TrackEventKind::Meta(MetaMessage::Copyright(
                song.attribution.copyright.as_bytes(),
            )),
        ));
    }
    let mut prev_meter = None;
    let mut previous_key = Key::default();
    let mut last_partial = false;
    let mut previous_tempo = 0;
    for o in sequence.order.occurrences() {
        let measure = &song.measures[o.measure];
        let meter = measure.meter;
        if prev_meter != Some(meter) || last_partial {
            events.push((
                o.expanded_start,
                0,
                TrackEventKind::Meta(time_signature(meter)),
            ));
        }
        prev_meter = Some(meter);
        if measure.key != previous_key {
            events.push((
                o.expanded_start,
                0,
                TrackEventKind::Meta(MetaMessage::KeySignature(
                    measure.key.sharps,
                    measure.key.minor,
                )),
            ));
            previous_key = measure.key;
        }
        last_partial = measure.length_ticks.is_some();
        if let Some(section) = &measure.section {
            events.push((
                o.expanded_start,
                0,
                TrackEventKind::Meta(MetaMessage::Marker(section.as_bytes())),
            ));
        }
        let first = song
            .tempos
            .partition_point(|tempo| tempo.tick <= o.written_start);
        let active = song.tempos[first - 1].milli_bpm;
        if active != previous_tempo {
            events.push((o.expanded_start, 0, TrackEventKind::Meta(tempo(active)?)));
            previous_tempo = active;
        }
        let last = song
            .tempos
            .partition_point(|change| change.tick < o.written_start + o.length);
        for change in &song.tempos[first..last] {
            if previous_tempo != change.milli_bpm {
                let at = o.expanded_start + change.tick - o.written_start;
                events.push((at, 0, TrackEventKind::Meta(tempo(change.milli_bpm)?)));
                previous_tempo = change.milli_bpm;
            }
        }
        if events.len() > MAX_EVENTS {
            return Err(ExportError(
                "The expanded MIDI conductor track exceeds the event limit.".into(),
            ));
        }
    }
    Ok(events)
}

fn time_signature(meter: Meter) -> MetaMessage<'static> {
    let clocks = if meter.denominator >= 8 && meter.beats >= 6 && meter.beats.is_multiple_of(3) {
        (288 / u16::from(meter.denominator)) as u8
    } else {
        (96 / u16::from(meter.denominator)).max(1) as u8
    };
    MetaMessage::TimeSignature(
        meter.beats,
        meter.denominator.trailing_zeros() as u8,
        clocks,
        8,
    )
}

fn tempo(milli_bpm: u32) -> Result<MetaMessage<'static>, ExportError> {
    let bpm = u64::from(milli_bpm);
    let micros = (60_000_000_000 + bpm / 2) / bpm;
    if micros > 0xff_ffff {
        return Err(ExportError(
            "An authored tempo is too slow for Standard MIDI File tempo events.".into(),
        ));
    }
    Ok(MetaMessage::Tempo((micros as u32).into()))
}

struct Auxiliaries {
    free_at: [Tick; 16],
    owner: [Option<usize>; 16],
}

impl Auxiliaries {
    fn assign(&mut self, note: &ScheduledNote) -> Result<u8, ExportError> {
        let channel = self.free_at.iter().zip(self.owner)
            .position(|(&free, owner)| free <= note.on_tick && owner.is_none_or(|track| track == note.track))
            .ok_or_else(|| ExportError("Independent pitch or expression curves exceed the available melodic MIDI channels.".into()))?;
        self.free_at[channel] = note.sounding_end_tick;
        self.owner[channel] = Some(note.track);
        Ok(channel as u8)
    }
}

struct OutputTrack<'a> {
    events: Vec<Timed<'a>>,
    channel: u8,
    preset: Preset,
    bank: u16,
    volume: u8,
    pan: u8,
}

impl<'a> OutputTrack<'a> {
    fn new(track: &'a Track, preset: Preset, channel: u8) -> Self {
        let bank = if preset.bank != 0 && preset.bank != 128 {
            u16::from(preset.bank) * 128
        } else {
            track
                .performance
                .as_ref()
                .map_or(0, |data| data.source_bank)
        };
        let volume = (u16::from(track.mixer.volume) * 127 + 50).div_euclid(100) as u8;
        let pan = (64.0
            + f32::from(track.mixer.pan) * if track.mixer.pan < 0 { 0.64 } else { 0.63 })
        .round() as u8;
        let mut output = Self {
            events: vec![(
                0,
                0,
                TrackEventKind::Meta(MetaMessage::TrackName(track.name.as_bytes())),
            )],
            channel,
            preset,
            bank,
            volume,
            pan,
        };
        output.events.push((
            0,
            0,
            TrackEventKind::Meta(MetaMessage::InstrumentName(
                track.instrument.name.as_bytes(),
            )),
        ));
        output.setup(0, 0, channel);
        output
    }

    fn midi(&mut self, tick: Tick, priority: u8, channel: u8, message: MidiMessage) {
        self.events.push((
            tick,
            priority,
            TrackEventKind::Midi {
                channel: channel.into(),
                message,
            },
        ));
    }

    fn cc(&mut self, tick: Tick, priority: u8, channel: u8, number: u8, value: u8) {
        self.midi(
            tick,
            priority,
            channel,
            MidiMessage::Controller {
                controller: number.into(),
                value: value.into(),
            },
        );
    }

    fn setup(&mut self, at: Tick, priority: u8, channel: u8) {
        self.cc(at, priority, channel, 0, (self.bank >> 7) as u8);
        self.cc(at, priority, channel, 32, (self.bank & 127) as u8);
        self.midi(
            at,
            priority,
            channel,
            MidiMessage::ProgramChange {
                program: self.preset.program.into(),
            },
        );
        self.cc(at, priority, channel, 7, self.volume);
        self.cc(at, priority, channel, 10, self.pan);
    }

    fn automation(
        &mut self,
        track: &Track,
        repeated: bool,
        report: &mut Report,
    ) -> Result<(), ExportError> {
        let Some(data) = &track.performance else {
            return Ok(());
        };
        if repeated && !data.events.is_empty() {
            return Err(ExportError(
                "Repeat expansion with imported MIDI channel automation is unsupported.".into(),
            ));
        }
        let mut skipped_mode = false;
        for event in &data.events {
            let message = match event.message {
                ChannelMessage::Control {
                    number: 120 | 122..=127,
                    ..
                } => {
                    skipped_mode = true;
                    continue;
                }
                ChannelMessage::Control { number, value } => MidiMessage::Controller {
                    controller: number.into(),
                    value: value.into(),
                },
                ChannelMessage::Program(program) => MidiMessage::ProgramChange {
                    program: program.into(),
                },
                ChannelMessage::PitchWheel(wheel) => MidiMessage::PitchBend {
                    bend: PitchBend(wheel.into()),
                },
                ChannelMessage::Pressure(vel) => MidiMessage::ChannelAftertouch { vel: vel.into() },
                ChannelMessage::KeyPressure { key, value } => MidiMessage::Aftertouch {
                    key: key.into(),
                    vel: value.into(),
                },
            };
            self.midi(event.tick, 1, self.channel, message);
        }
        if skipped_mode && !report.warnings.contains(&CHANNEL_MODE_WARNING) {
            report.warnings.push(CHANNEL_MODE_WARNING);
        }
        Ok(())
    }

    fn modulate(
        &mut self,
        channel: u8,
        note: &ScheduledNote,
        budget: &mut usize,
    ) -> Result<(), ExportError> {
        let on = note.on_tick;
        self.setup(on, 3, channel);
        for (number, value) in [(101, 0), (100, 0), (6, 48), (38, 0), (101, 127), (100, 127)] {
            self.cc(on, 3, channel, number, value);
        }
        *budget += 11;
        let mut tick = on;
        let mut previous = None;
        loop {
            let (cents, gain) = note.modulation_at(tick as f64);
            let wheel = (8192.0 + cents * (8192.0 / 4800.0))
                .round()
                .clamp(0.0, 16383.0) as u16;
            let expression = (gain.clamp(0.0, 1.0) * 127.0).round() as u8;
            if previous.is_none_or(|(last_wheel, _)| last_wheel != wheel) {
                self.midi(
                    tick,
                    4,
                    channel,
                    MidiMessage::PitchBend {
                        bend: PitchBend(wheel.into()),
                    },
                );
            }
            if previous.is_none_or(|(_, last_gain)| last_gain != expression) {
                self.cc(tick, 4, channel, 11, expression);
            }
            // Count evaluations even when the generated values have not changed.
            *budget += 2;
            if *budget > MAX_EVENTS {
                return Err(ExportError(
                    "MIDI export exceeds the note modulation limit.".into(),
                ));
            }
            previous = Some((wheel, expression));
            if tick == note.gate_tick - 1 {
                break;
            }
            tick = (tick + BEND_STEP).min(note.gate_tick - 1);
        }
        Ok(())
    }
}

const CHANNEL_MODE_WARNING: &str =
    "Channel-wide mode messages are represented by explicit note releases where possible.";
