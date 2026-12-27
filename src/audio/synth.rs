//! Callback-owned RustySynth voices and track mixer.
use std::sync::Arc;

use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};

use super::{
    amp::{Amp, Tone},
    bank::{BankSet, Library, Preset},
    sequence::{ScheduledNote, Sequence},
};
use crate::music::Mixer;

const QUANTUM: usize = 64;
const SYNTH_BLOCK: usize = 8;
const MIDI_CHANNELS: usize = 16;
const DRUM_CHANNEL: usize = 9;
/// The channel volume every voice has unless a palm mute raises it.
const FULL: i32 = 100;

#[derive(Clone, Copy, PartialEq)]
pub struct TrackMix {
    pub mixer: Mix,
    pub preset: Preset,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Mix {
    pub gain: f32,
    pub pan: f32,
    pub mute: bool,
    pub solo: bool,
}

impl From<&Mixer> for Mix {
    fn from(m: &Mixer) -> Self {
        Self {
            gain: f32::from(m.volume.min(100)) / 100.0,
            pan: f32::from(m.pan.clamp(-100, 100)) / 100.0,
            mute: m.muted,
            solo: m.solo,
        }
    }
}

pub fn stereo_gain(mix: Mix, any_solo: bool) -> (f32, f32) {
    let gain = if mix.mute || any_solo && !mix.solo {
        0.0
    } else {
        mix.gain.clamp(0.0, 1.0)
    };
    let pan = mix.pan.clamp(-1.0, 1.0);
    (
        gain * (1.0 - pan.max(0.0)).sqrt(),
        gain * (1.0 + pan.min(0.0)).sqrt(),
    )
}

pub fn protect(value: f32) -> f32 {
    if !value.is_finite() {
        return 0.0;
    }
    let magnitude = value.abs();
    if magnitude <= 0.80 {
        value
    } else {
        let over = magnitude - 0.80;
        value.signum() * (0.80 + 0.20 * (over / (over + 0.20)))
    }
}

#[derive(Clone, Copy)]
pub enum Command {
    Play {
        seconds: f64,
        speed: f64,
        revision: u64,
    },
    Pause {
        revision: u64,
    },
    Stop {
        revision: u64,
    },
    Seek {
        seconds: f64,
        revision: u64,
    },
    SeekWithCountIn {
        seconds: f64,
        revision: u64,
    },
    Speed(f64),
    Mix {
        track: usize,
        mix: TrackMix,
    },
    Route {
        track: usize,
        library: Option<Library>,
    },
    Master(f32),
    Practice(super::practice::Options),
    Loop(Option<super::practice::LoopRange>),
    Train(Option<super::practice::Trainer>),
    CountIn,
}

#[derive(Clone, Copy, Default)]
struct Voice {
    id: Option<usize>,
    key: u8,
    stamp: u64,
    pitch: i32,
    expression: i32,
}

struct Layer {
    synth: Synthesizer,
    voices: [Voice; MIDI_CHANNELS],
    drums: [Option<usize>; 128],
    age: u64,
    preset: Preset,
}

impl Layer {
    fn new(bank: &Arc<SoundFont>, rate: u32) -> Result<Self, String> {
        let mut settings = SynthesizerSettings::new(rate as i32);
        settings.block_size = SYNTH_BLOCK;
        settings.maximum_polyphony = 64;
        settings.enable_reverb_and_chorus = false;
        let synth = Synthesizer::new(bank, &settings)
            .map_err(|e| format!("Could not configure synthesizer: {e}"))?;
        Ok(Self {
            synth,
            voices: [Voice::default(); MIDI_CHANNELS],
            drums: [None; 128],
            age: 0,
            preset: Preset {
                bank: 0,
                program: 0,
            },
        })
    }

    fn reset(&mut self) {
        self.synth.reset();
        self.voices.fill(Voice::default());
        self.drums.fill(None);
    }

    fn control(&mut self, channel: usize, controller: i32, value: i32) {
        self.synth
            .process_midi_message(channel as i32, 0xb0, controller, value);
    }

    fn program(&mut self, channel: usize) {
        // RustySynth adds 128 to the selected bank on MIDI channel 10.
        self.control(channel, 0, i32::from(self.preset.bank % 128));
        self.synth
            .process_midi_message(channel as i32, 0xc0, i32::from(self.preset.program), 0);
    }

    fn attack(&mut self, id: usize, note: &ScheduledNote, tick: f64, seek: bool) -> bool {
        self.strike(id, note, note.velocity, FULL, tick, seek)
    }

    fn strike(
        &mut self,
        id: usize,
        note: &ScheduledNote,
        velocity: u8,
        volume: i32,
        tick: f64,
        seek: bool,
    ) -> bool {
        let key = usize::from(note.key);
        if self.preset.bank == 128 {
            if seek {
                return false;
            }
            self.program(DRUM_CHANNEL);
            if self.drums[key].replace(id).is_some() {
                self.synth.note_off(DRUM_CHANNEL as i32, key as i32);
            }
            self.synth
                .note_on(DRUM_CHANNEL as i32, key as i32, i32::from(velocity));
            return false;
        }

        let indices = || (0..MIDI_CHANNELS).filter(|&c| c != DRUM_CHANNEL);
        let channel = indices()
            .filter(|&c| self.voices[c].id.is_none())
            .min_by_key(|&c| self.voices[c].stamp)
            .or_else(|| indices().min_by_key(|&c| self.voices[c].stamp))
            .unwrap_or(0);
        let stolen = self.voices[channel].id.is_some();
        self.synth.note_off_all_channel(channel as i32, true);
        self.synth.reset_all_controllers_channel(channel as i32);
        self.program(channel);
        self.control(channel, 101, 0); // RPN 0 sets pitch bend range.
        self.control(channel, 100, 0);
        self.control(channel, 6, 48);
        self.control(channel, 38, 0);
        self.control(channel, 7, volume);
        self.age = self.age.wrapping_add(1);
        self.voices[channel] = Voice {
            id: Some(id),
            key: note.key,
            stamp: self.age,
            pitch: -1,
            expression: -1,
        };
        self.modulate(channel, note, tick);
        let velocity = if seek {
            (i32::from(velocity) * 3 / 4).max(1)
        } else {
            i32::from(velocity)
        };
        self.synth.note_on(channel as i32, key as i32, velocity);
        stolen
    }

    fn release(&mut self, id: usize, note: &ScheduledNote, grace_end: Option<f64>) {
        let key = note.key;
        if self.drums[key as usize] == Some(id) {
            self.drums[key as usize] = None;
            self.synth.note_off(DRUM_CHANNEL as i32, i32::from(key));
        }
        if let Some(channel) = self.voices.iter().position(|voice| voice.id == Some(id)) {
            // Leave the release at the written end pitch of a short glide.
            if let Some(tick) = grace_end {
                self.modulate(channel, note, tick);
            }
            let voice = &mut self.voices[channel];
            self.synth.note_off(channel as i32, i32::from(voice.key));
            voice.id = None;
        }
    }

    fn modulate(&mut self, channel: usize, note: &ScheduledNote, tick: f64) {
        let (pitch, gain) = note.modulation_at(tick);
        let bend = (8192.0 + pitch / 4800.0 * 8192.0)
            .round()
            .clamp(0.0, 16383.0) as i32;
        let expression = (gain.clamp(0.0, 1.0) * 127.0).round() as i32;
        if self.voices[channel].pitch != bend {
            self.voices[channel].pitch = bend;
            self.synth
                .process_midi_message(channel as i32, 0xe0, bend & 127, bend >> 7);
        }
        if self.voices[channel].expression != expression {
            self.voices[channel].expression = expression;
            self.control(channel, 11, expression);
        }
    }

    fn active(&self) -> usize {
        self.voices
            .iter()
            .filter(|voice| voice.id.is_some())
            .count()
            + self.drums.iter().flatten().count()
    }
}

/// The raw guitar and the amplifier it plays through.
struct Electric {
    layer: Layer,
    amp: Amp,
    /// What the amplifier is set to now.
    voiced: Tone,
    /// The routed tone. It takes effect on the next attack, so ringing notes do not change.
    tone: Option<Tone>,
    /// Every note is muted, as in the General MIDI muted guitar.
    always_muted: bool,
    extended: bool,
    second_take: [bool; 128],
}

impl Electric {
    fn new(bank: &Arc<SoundFont>, rate: u32, extended: bool) -> Result<Self, String> {
        Ok(Self {
            layer: Layer::new(bank, rate)?,
            amp: Amp::new(Tone::Clean, rate),
            voiced: Tone::Clean,
            tone: None,
            always_muted: false,
            extended,
            second_take: [false; 128],
        })
    }

    fn route(&mut self, tone: Option<Tone>, preset: Preset) {
        self.tone = tone;
        self.always_muted = preset.program == 28;
    }

    fn reset(&mut self) {
        self.layer.reset();
        self.amp.reset();
        self.second_take.fill(false);
    }

    fn attack(&mut self, id: usize, note: &ScheduledNote, tick: f64, seek: bool) -> bool {
        if let Some(tone) = self.tone.filter(|&tone| tone != self.voiced) {
            self.amp.set_tone(tone);
            self.voiced = tone;
        }
        // Presets hold two takes each of open notes, the punchy mute and the looser heavy mute.
        let heavy = self.extended && self.voiced == Tone::Distortion;
        let (style, volume) = match (note.mute.is_some() || self.always_muted, heavy) {
            (false, _) => (0, FULL),
            // Damped strings lose energy, so the pick needs a little more to drive the amplifier.
            (true, false) => (1, 122),
            (true, true) => (2, 112),
        };
        // Alternating takes keeps repeated notes from sounding identical.
        let second = &mut self.second_take[usize::from(note.key)];
        self.layer.preset = Preset {
            bank: 0,
            program: 2 * style + u8::from(*second),
        };
        *second = !*second;
        let velocity = note.mute.map_or(note.velocity, |mute| mute.velocity);
        self.layer.strike(id, note, velocity, volume, tick, seek)
    }

    /// Adds the amplified signal. An idle guitar does no work.
    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.layer.synth.render(left, right);
        self.amp.process(left, right);
    }
}

struct Part {
    layers: [Option<Layer>; 3],
    electric: Option<Electric>,
    mix: TrackMix,
    gain: (f32, f32),
    library: Library,
    preferred: Option<Library>,
}

impl Part {
    fn new(banks: &BankSet, rate: u32, mix: TrackMix, extended: bool) -> Result<Self, String> {
        let mut layers = [None, None, None];
        for library in Library::ALL {
            if let Some(bank) = banks.bank(library) {
                layers[library as usize] = Some(Layer::new(bank, rate)?);
            }
        }
        let mut part = Self {
            layers,
            electric: banks
                .guitar()
                .map(|bank| Electric::new(bank, rate, extended))
                .transpose()?,
            mix,
            gain: (0.0, 0.0),
            library: Library::Recorded,
            preferred: None,
        };
        part.route(banks);
        Ok(part)
    }

    fn route(&mut self, banks: &BankSet) {
        let (library, preset) = banks.resolve(self.preferred, self.mix.preset);
        self.library = library;
        if let Some(electric) = &mut self.electric {
            electric.route(banks.tone(library, preset), preset);
        }
        if let Some(layer) = &mut self.layers[library as usize] {
            layer.preset = preset;
        }
    }

    fn reset(&mut self) {
        self.gain = (0.0, 0.0);
        for layer in self.layers.iter_mut().flatten() {
            layer.reset();
        }
        if let Some(electric) = &mut self.electric {
            electric.reset();
        }
    }

    fn amplified(&mut self) -> Option<&mut Electric> {
        self.electric
            .as_mut()
            .filter(|electric| electric.tone.is_some())
    }

    fn attack(&mut self, id: usize, note: &ScheduledNote, tick: f64, seek: bool) -> bool {
        if let Some(electric) = self.amplified() {
            return electric.attack(id, note, tick, seek);
        }
        self.layers[self.library as usize]
            .as_mut()
            .is_some_and(|layer| layer.attack(id, note, tick, seek))
    }

    /// A palm mute has two releases. The guitar ignores the early one made for other sounds.
    fn release(&mut self, id: usize, note: &ScheduledNote, seconds: f64, grace_end: Option<f64>) {
        for layer in self.layers.iter_mut().flatten() {
            layer.release(id, note, grace_end);
        }
        if let Some(electric) = &mut self.electric
            && seconds >= note.last_off()
        {
            electric.layer.release(id, note, grace_end);
        }
    }

    fn active(&self) -> usize {
        self.layers
            .iter()
            .flatten()
            .chain(self.electric.iter().map(|electric| &electric.layer))
            .map(Layer::active)
            .sum()
    }
}
use super::practice::{LoopRange, Options, Training, count_parameters, pulse_grid};

#[derive(Default)]
struct Waiting {
    elapsed: u64,
    rest: u64,
    period: f64,
    beats: u8,
    pulses: u16,
    next: u16,
    position: f64,
}

impl Waiting {
    fn end(&self) -> u64 {
        self.rest + (self.period * f64::from(self.pulses)).round() as u64
    }
}

pub struct Renderer {
    banks: Arc<BankSet>,
    sequence: Arc<Sequence>,
    parts: Vec<Part>,
    rate: u32,
    speed: f64,
    anchor: f64,
    frames: u64,
    event: usize,
    pub playing: bool,
    pub ended: bool,
    pub revision: u64,
    pub peak: f32,
    pub steals: u64,
    master: f32,
    master_gain: f32,
    tails: usize,
    pub clipped: u64,
    options: Options,
    region: Option<LoopRange>,
    pub training: Option<Training>,
    eligible: bool,
    waiting: Waiting,
    next_click: (f64, bool),
    click_age: u32,
    click_accent: bool,
    pub clock_epoch: u64,
}

impl Renderer {
    pub fn new(
        sequence: Arc<Sequence>,
        bank: Arc<SoundFont>,
        rate: u32,
        mixes: &[TrackMix],
        master: f32,
    ) -> Result<Self, String> {
        Self::with_banks(
            sequence,
            Arc::new(BankSet::single(bank)),
            rate,
            mixes,
            master,
        )
    }

    pub fn with_banks(
        sequence: Arc<Sequence>,
        banks: Arc<BankSet>,
        rate: u32,
        mixes: &[TrackMix],
        master: f32,
    ) -> Result<Self, String> {
        if mixes.len() != sequence.track_count {
            return Err("Track mixer does not match the score.".into());
        }
        let parts = mixes
            .iter()
            .copied()
            .zip(&sequence.extended)
            .map(|(mix, &extended)| Part::new(&banks, rate, mix, extended))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            banks,
            sequence,
            parts,
            rate,
            speed: 1.0,
            anchor: 0.0,
            frames: 0,
            event: 0,
            playing: false,
            ended: false,
            revision: 0,
            peak: 0.0,
            steals: 0,
            master: master.clamp(0.0, 1.0),
            master_gain: 0.0,
            tails: 0,
            clipped: 0,
            options: Options::default(),
            region: None,
            training: None,
            eligible: false,
            waiting: Waiting::default(),
            next_click: (f64::INFINITY, false),
            click_age: rate,
            click_accent: false,
            clock_epoch: 0,
        })
    }

    pub fn position(&self) -> f64 {
        if self.waiting.elapsed < self.waiting.end() {
            return self.waiting.position;
        }
        (self.anchor + self.frames as f64 * self.speed / f64::from(self.rate))
            .min(self.sequence.end_seconds())
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }
    pub fn active(&self) -> usize {
        self.parts.iter().map(Part::active).sum()
    }

    fn reset(&mut self, seconds: f64) {
        self.anchor = seconds.clamp(self.sequence.start_floor(), self.sequence.end_seconds());
        self.frames = 0;
        self.ended = false;
        self.tails = 0;
        self.master_gain = 0.0;
        self.waiting = Waiting::default();
        self.click_age = self.rate;
        self.next_click = self.pulse_at_or_after(self.anchor);
        self.event = self
            .sequence
            .events
            .partition_point(|event| event.seconds < self.anchor);
        for part in &mut self.parts {
            part.reset();
        }
    }

    pub fn waiting(&self) -> (bool, u16) {
        let waiting = self.waiting.elapsed < self.waiting.end();
        (
            waiting,
            if waiting && self.waiting.elapsed >= self.waiting.rest {
                self.waiting
                    .pulses
                    .saturating_sub(self.waiting.next.max(1) - 1)
            } else {
                0
            },
        )
    }

    fn wait(&mut self, rest: f64, measures: u8) {
        let seconds = self.position();
        let written = self
            .sequence
            .order
            .resolve(&self.sequence.timeline, seconds)
            .1;
        if let Some(position) = self.sequence.timeline.position(written) {
            let (period, beats) = count_parameters(position, self.speed);
            self.waiting = Waiting {
                rest: Sequence::sample_at(rest, self.rate),
                position: seconds,
                period: period * f64::from(self.rate),
                beats,
                pulses: u16::from(beats) * u16::from(measures),
                ..Waiting::default()
            };
        }
    }

    fn pulse_at_or_after(&self, seconds: f64) -> (f64, bool) {
        let order = &self.sequence.order;
        let timeline = &self.sequence.timeline;
        let (index, _, _) = order.resolve(timeline, seconds);
        let Some(occ) = order.occurrences().get(index) else {
            return (f64::INFINITY, false);
        };
        let Some(pos) = timeline.position(occ.written_start as f64) else {
            return (f64::INFINITY, false);
        };
        let (stride, _) = pulse_grid(pos.meter, self.options.subdivisions);
        let unit = f64::from(pos.meter.beat_ticks().unwrap_or(1));
        let written = timeline.tick_at(occ.written_seconds + seconds - occ.seconds);
        let step = ((written - occ.written_start as f64) / (unit * stride) - 1e-8)
            .ceil()
            .max(0.0);
        let tick = occ.written_start as f64 + step * unit * stride;
        if tick >= (occ.written_start + occ.length) as f64 {
            return order
                .occurrences()
                .get(index + 1)
                .map_or((f64::INFINITY, false), |next| (next.seconds, true));
        }
        (
            occ.seconds + (timeline.seconds_at(tick) - occ.written_seconds),
            step == 0.0,
        )
    }

    fn trigger_click(&mut self, accent: bool) {
        self.click_accent = accent;
        self.click_age = 0;
    }

    fn click_sample(&mut self) -> f32 {
        let time = f64::from(self.click_age) / f64::from(self.rate);
        if time >= 0.018 {
            return 0.0;
        }
        self.click_age += 1;
        let frequency = if self.click_accent { 1760.0 } else { 1120.0 };
        let envelope = (1.0 - time / 0.018).powi(3);
        let gain = f64::from(self.options.click_volume.min(100)) * 0.004;
        ((time * frequency * std::f64::consts::TAU).sin() * envelope * gain) as f32
    }

    fn wrap(&mut self, region: LoopRange, due: u64) {
        let overshoot = (due as f64 * self.speed / f64::from(self.rate)
            - (region.end - self.anchor))
            / self.speed;
        if self.eligible
            && let Some(training) = &mut self.training
        {
            training.complete();
            self.speed = f64::from(training.percent) / 100.0;
            if training.finished {
                self.reset(region.end);
                self.playing = false;
                self.ended = true;
                return;
            }
        }
        self.reset(region.start);
        self.rebuild();
        self.wait(self.options.rest_seconds, self.options.loop_length());
        // Carry rounding error into the next pass on the same sample clock.
        self.anchor += overshoot * self.speed;
        self.eligible = true;
        self.clock_epoch = self.clock_epoch.wrapping_add(1);
    }

    fn rebuild(&mut self) {
        let position = self.position();
        let tick = self.sequence.expanded_tick_at(position);
        let sequence = &self.sequence;
        let parts = &mut self.parts;
        sequence.active_at(position, |index| {
            let note = &sequence.notes[index];
            // Retain the newest sustained notes when seeking into an overfull track.
            let part = &mut parts[note.track];
            // An imitated palm mute has already ended, although the guitar would still hold it.
            let ended = position >= note.off && part.amplified().is_none();
            if !ended && part.active() < MIDI_CHANNELS - 1 {
                part.attack(index, note, tick, true);
            }
        });
    }

    pub fn command(&mut self, command: Command) {
        match command {
            Command::Play {
                seconds,
                speed,
                revision,
            } => {
                self.revision = revision;
                self.speed = speed.clamp(0.25, 2.0);
                let start = self
                    .region
                    .filter(|range| !range.contains(seconds))
                    .map_or(seconds, |range| range.start);
                self.eligible =
                    self.eligible || self.region.is_some_and(|range| start <= range.start);
                self.reset(start);
                self.playing = self.anchor < self.sequence.end_seconds();
                if self.playing {
                    self.rebuild();
                }
            }
            Command::Pause { revision } => {
                self.revision = revision;
                self.playing = false;
                self.eligible = self.region.is_some_and(|r| self.position() <= r.start);
                self.reset(self.position());
            }
            Command::Stop { revision } => {
                self.eligible = false;
                self.revision = revision;
                self.playing = false;
                self.reset(0.0);
            }
            Command::Seek { seconds, revision }
            | Command::SeekWithCountIn { seconds, revision } => {
                self.eligible = self.region.is_some_and(|range| seconds == range.start);
                self.revision = revision;
                self.reset(seconds);
                if self.playing {
                    self.rebuild();
                    if matches!(command, Command::SeekWithCountIn { .. }) {
                        self.wait(0.0, self.options.count_length());
                    }
                }
            }
            Command::Speed(speed) if speed.is_finite() => {
                self.anchor = self.position();
                self.frames = 0;
                let speed = speed.clamp(0.25, 2.0);
                if self.waiting().0 {
                    let ratio = self.speed / speed;
                    self.waiting.period *= ratio;
                    if self.waiting.elapsed >= self.waiting.rest {
                        let elapsed = self.waiting.elapsed - self.waiting.rest;
                        self.waiting.elapsed =
                            self.waiting.rest + (elapsed as f64 * ratio).round() as u64;
                    }
                }
                self.speed = speed;
            }
            Command::Speed(_) => {}
            Command::Practice(options) => {
                let options = options.normalized();
                let changed = options.metronome != self.options.metronome
                    || options.subdivisions != self.options.subdivisions;
                self.options = options;
                if changed {
                    self.next_click = self.pulse_at_or_after(self.position());
                }
            }
            Command::Loop(region) => {
                self.region = region
                    .and_then(|r| LoopRange::new(r.start, r.end, self.sequence.end_seconds()));
                self.training = None;
                self.eligible = self.region.is_some_and(|r| self.position() <= r.start);
            }
            Command::Train(config) => {
                self.training = self.region.and(config).map(Training::new);
                if let Some((region, training)) = self.region.zip(self.training) {
                    self.speed = f64::from(training.percent) / 100.0;
                    self.reset(region.start);
                    self.eligible = true;
                    self.clock_epoch = self.clock_epoch.wrapping_add(1);
                    if self.playing {
                        self.rebuild();
                    }
                }
            }
            Command::CountIn if self.playing && self.options.count_length() > 0 => {
                self.wait(0.0, self.options.count_length());
            }
            Command::CountIn => {}
            Command::Mix { track, mix } => {
                if let Some(part) = self.parts.get_mut(track) {
                    let changed = part.mix.preset != mix.preset;
                    part.mix = mix;
                    if changed {
                        part.route(&self.banks);
                    }
                }
            }
            Command::Route { track, library } => {
                if let Some(part) = self.parts.get_mut(track) {
                    part.preferred = library;
                    part.route(&self.banks);
                }
            }
            Command::Master(gain) if gain.is_finite() => self.master = gain.clamp(0.0, 1.0),
            Command::Master(_) => {}
        }
    }

    pub fn render(&mut self, frames: usize, mut sink: impl FnMut(f32, f32)) {
        let mut remaining = frames;
        let mut peak = 0.0_f32;
        let smoothing = 1.0 - (-1.0 / (f64::from(self.rate) * 0.006)).exp() as f32;
        let solo = self.parts.iter().any(|part| part.mix.mixer.solo);
        while remaining > 0 {
            if !self.playing && self.tails == 0 {
                for _ in 0..remaining {
                    sink(0.0, 0.0);
                }
                break;
            }
            if self.playing && self.waiting.elapsed < self.waiting.end() {
                let next = self.waiting.rest
                    + (self.waiting.period * f64::from(self.waiting.next)).round() as u64;
                if self.waiting.next < self.waiting.pulses && self.waiting.elapsed >= next {
                    self.trigger_click(
                        self.waiting
                            .next
                            .is_multiple_of(u16::from(self.waiting.beats)),
                    );
                    self.waiting.next += 1;
                }
                let click = protect(self.click_sample() * self.master);
                sink(click, click);
                self.waiting.elapsed += 1;
                remaining -= 1;
                continue;
            }
            let mut len = remaining.min(QUANTUM);
            let mut loop_fade = None;
            let region = self.region.filter(|r| self.anchor < r.end);
            if self.playing
                && let Some(region) = region
            {
                let end = Sequence::sample_at((region.end - self.anchor) / self.speed, self.rate);
                if self.frames >= end {
                    self.wrap(region, end);
                    continue;
                }
                len = len.min((end - self.frames) as usize);
                loop_fade = Some(end - self.frames);
            }
            let tick = self.sequence.expanded_tick_at(self.position());
            if self.playing {
                while let Some(event) = self.sequence.events.get(self.event) {
                    if region.is_some_and(|range| event.seconds >= range.end) {
                        break;
                    }
                    let due =
                        Sequence::sample_at((event.seconds - self.anchor) / self.speed, self.rate);
                    if due > self.frames {
                        len = len.min((due - self.frames) as usize);
                        break;
                    }
                    let note = &self.sequence.notes[event.note];
                    let part = &mut self.parts[note.track];
                    if event.attack {
                        self.steals += u64::from(part.attack(event.note, note, tick, false));
                    } else {
                        let grace_end = note
                            .short_grace_curve
                            .then(|| self.sequence.expanded_tick_at(event.seconds).round());
                        part.release(event.note, note, event.seconds, grace_end);
                    }
                    self.event += 1;
                }
                if self.options.metronome {
                    let (seconds, accent) = self.next_click;
                    if seconds.is_finite() && region.is_none_or(|r| seconds < r.end) {
                        let due =
                            Sequence::sample_at((seconds - self.anchor) / self.speed, self.rate);
                        if due <= self.frames {
                            self.trigger_click(accent);
                            self.next_click = self.pulse_at_or_after(seconds + 1e-7);
                        }
                        let next = self.next_click.0;
                        if next.is_finite() {
                            let due =
                                Sequence::sample_at((next - self.anchor) / self.speed, self.rate);
                            len = len.min(due.saturating_sub(self.frames).max(1) as usize);
                        }
                    }
                }
                let end = Sequence::sample_at(
                    (self.sequence.end_seconds() - self.anchor) / self.speed,
                    self.rate,
                );
                if self.frames >= end {
                    self.playing = false;
                    self.ended = true;
                    if self.sequence.reference_range().is_some() {
                        // The final four milliseconds already faded to the coverage boundary.
                        continue;
                    }
                    self.tails = (f64::from(self.rate) * 0.6) as usize;
                } else {
                    len = len.min((end - self.frames) as usize);
                    if self.sequence.reference_range().is_some() {
                        loop_fade = Some(end - self.frames);
                    }
                }
            }
            if self.sequence.has_short_grace_curves
                && self
                    .parts
                    .iter()
                    .flat_map(|part| {
                        part.layers
                            .iter()
                            .flatten()
                            .chain(part.electric.iter().map(|electric| &electric.layer))
                    })
                    .flat_map(|layer| &layer.voices)
                    .any(|voice| {
                        voice
                            .id
                            .is_some_and(|id| self.sequence.notes[id].short_grace_curve)
                    })
            {
                len = len.min(SYNTH_BLOCK);
            }
            let (mut left, mut right) = ([0.0_f32; QUANTUM], [0.0_f32; QUANTUM]);
            let (mut track_l, mut track_r) = ([0.0_f32; QUANTUM], [0.0_f32; QUANTUM]);
            for part in &mut self.parts {
                let target = stereo_gain(part.mix.mixer, solo);
                let (mut part_l, mut part_r) = ([0.0_f32; QUANTUM], [0.0_f32; QUANTUM]);
                for layer in part.layers.iter_mut().flatten() {
                    for channel in 0..MIDI_CHANNELS {
                        if let Some(index) = layer.voices[channel].id {
                            layer.modulate(channel, &self.sequence.notes[index], tick);
                        }
                    }
                    layer.synth.render(&mut track_l[..len], &mut track_r[..len]);
                    for i in 0..len {
                        part_l[i] += track_l[i];
                        part_r[i] += track_r[i];
                    }
                }
                // Sounds keep ringing after a change of instrument, so render until both are quiet.
                if let Some(electric) = &mut part.electric
                    && (electric.tone.is_some() || !electric.amp.resting())
                {
                    for channel in 0..MIDI_CHANNELS {
                        if let Some(index) = electric.layer.voices[channel].id {
                            let note = &self.sequence.notes[index];
                            electric.layer.modulate(channel, note, tick);
                        }
                    }
                    electric.render(&mut track_l[..len], &mut track_r[..len]);
                    for i in 0..len {
                        part_l[i] += track_l[i];
                        part_r[i] += track_r[i];
                    }
                }
                for i in 0..len {
                    part.gain.0 += (target.0 - part.gain.0) * smoothing;
                    part.gain.1 += (target.1 - part.gain.1) * smoothing;
                    left[i] += part_l[i] * part.gain.0;
                    right[i] += part_r[i] * part.gain.1;
                }
            }
            for i in 0..len {
                self.master_gain += (self.master - self.master_gain) * smoothing;
                let fade = loop_fade.map_or(1.0, |remaining| {
                    ((remaining - i as u64) as f32 / (self.rate as f32 * 0.004)).min(1.0)
                });
                let click = self.click_sample();
                let l = (left[i] + click) * fade * self.master_gain;
                let r = (right[i] + click) * fade * self.master_gain;
                self.clipped += u64::from(l.abs().max(r.abs()) > 0.80);
                let l = protect(l);
                let r = protect(r);
                peak = peak.max(l.abs()).max(r.abs());
                sink(l, r);
            }
            if self.playing {
                self.frames += len as u64;
            } else {
                self.tails = self.tails.saturating_sub(len);
            }
            remaining -= len;
        }
        self.peak = peak;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loop_rebuild_removes_voices_and_restores_controller_phase() -> Result<(), String> {
        let song = crate::audio::tests::two_note_song();
        let seq = Arc::new(Sequence::new(&song)?);
        let mut renderer = Renderer::new(
            seq,
            crate::audio::bank::load(None)?,
            48000,
            &[TrackMix {
                mixer: Mix::from(&Mixer::default()),
                preset: Preset {
                    bank: 0,
                    program: 27,
                },
            }],
            0.65,
        )?;
        let range = LoopRange {
            start: 0.125,
            end: 0.375,
        };
        renderer.command(Command::Loop(Some(range)));
        renderer.command(Command::Play {
            seconds: range.start,
            speed: 1.0,
            revision: 1,
        });
        let initial: Vec<_> = renderer.parts[0].layers[0]
            .as_ref()
            .ok_or("missing layer")?
            .voices
            .iter()
            .filter_map(|voice| voice.id.map(|id| (id, voice.pitch)))
            .collect();
        assert_eq!(initial.len(), 2);
        for _ in 0..4 {
            renderer.render(12_000, |_, _| {});
            // The next output sample belongs to A and resets the old pass.
            renderer.render(1, |_, _| {});
            let voices = &renderer.parts[0].layers[0]
                .as_ref()
                .ok_or("missing layer")?
                .voices;
            let current: Vec<_> = voices
                .iter()
                .filter_map(|voice| voice.id.map(|id| (id, voice.pitch)))
                .collect();
            assert_eq!(initial, current);
        }
        renderer.command(Command::Stop { revision: 2 });
        assert_eq!(renderer.active(), 0);
        Ok(())
    }

    #[test]
    fn bending_one_note_keeps_the_other_channel_centered() -> Result<(), String> {
        let song = crate::audio::tests::two_note_song();
        let mut renderer = Renderer::new(
            Arc::new(Sequence::new(&song)?),
            crate::audio::bank::load(None)?,
            48000,
            &[TrackMix {
                mixer: (&Mixer::default()).into(),
                preset: Preset {
                    bank: 0,
                    program: 27,
                },
            }],
            0.65,
        )?;
        renderer.command(Command::Play {
            seconds: 0.0,
            speed: 1.0,
            revision: 1,
        });
        renderer.render(12_800, |_, _| {});
        let voices = &renderer.parts[0].layers[0]
            .as_ref()
            .ok_or("missing layer")?
            .voices;
        assert_eq!(voices.iter().filter(|voice| voice.id.is_some()).count(), 2);
        let bent = voices
            .iter()
            .find(|voice| voice.key == 40 && voice.id.is_some())
            .ok_or("bent note vanished")?;
        let straight = voices
            .iter()
            .find(|voice| voice.key == 41 && voice.id.is_some())
            .ok_or("other note vanished")?;
        assert!(bent.pitch > 8400);
        assert_eq!(straight.pitch, 8192);
        Ok(())
    }
}
