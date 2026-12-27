//! Device negotiation and the CPAL stream boundary.
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use cpal::{
    BufferSize, FromSample, SampleFormat, SizedSample, StreamConfig, SupportedBufferSize,
    SupportedStreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use rtrb::{Producer, RingBuffer};
use rustysynth::SoundFont;
use serde::{Deserialize, Serialize};

use crate::music::Track;

use super::{
    bank::{BankSet, Library, Preset},
    sequence::Sequence,
    synth::{Command, Renderer, TrackMix},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub device: Option<String>,
    pub rate: Option<u32>,
    pub buffer: Option<u32>,
    pub bank: Option<PathBuf>,
    pub custom_id: Option<uuid::Uuid>,
    pub default_library: Option<Library>,
    pub master: u8,
    pub default_guitar: u8,
    pub visual_offset_ms: i32,
    pub silent: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            device: None,
            rate: None,
            buffer: None,
            bank: None,
            custom_id: None,
            default_library: None,
            master: 65,
            default_guitar: 27,
            visual_offset_ms: 0,
            silent: false,
        }
    }
}

impl Settings {
    pub fn normalize(&mut self) {
        if self.bank.is_some() && self.custom_id.is_none() {
            self.custom_id = Some(uuid::Uuid::new_v4());
        }
        self.master = self.master.min(100);
        self.visual_offset_ms = self.visual_offset_ms.clamp(-500, 500);
        if self
            .rate
            .is_some_and(|rate| !(16000..=192000).contains(&rate))
        {
            self.rate = None;
        }
        if self
            .buffer
            .is_some_and(|frames| !(32..=8192).contains(&frames))
        {
            self.buffer = None;
        }
        if self.default_guitar > 127 {
            self.default_guitar = 27;
        }
    }

    pub fn preferred_library(&self) -> Library {
        self.default_library.unwrap_or(if self.bank.is_some() {
            Library::Custom
        } else {
            Library::Recorded
        })
    }

    /// The sound that plays a track: the user's pick, or the automatic choice.
    pub fn sound(&self, track: &Track) -> Preset {
        let library = self
            .resolve_library(track.instrument.library.as_deref())
            .unwrap_or(self.preferred_library());
        match Preset::picked(track) {
            Some(preset) => preset,
            None if library == Library::Recorded => Preset::automatic(track, self.default_guitar),
            // Other libraries bring their own recordings of the written instrument.
            None => Preset::for_track(track, self.default_guitar),
        }
    }

    pub fn library_key(&self, library: Library) -> Option<String> {
        match library {
            Library::Recorded => Some("fretforge-recorded-gm".into()),
            Library::Compact => Some("fretforge-compact-gm".into()),
            Library::Custom => self.custom_id.map(|id| format!("custom:{id}")),
        }
    }

    pub fn resolve_library(&self, key: Option<&str>) -> Option<Library> {
        let key = key?;
        Library::ALL
            .into_iter()
            .find(|&library| self.library_key(library).as_deref() == Some(key))
    }
}

pub struct DeviceChoice {
    pub id: String,
    pub name: String,
}

pub fn devices() -> Result<Vec<DeviceChoice>, String> {
    let host = cpal::default_host();
    let devices = host
        .output_devices()
        .map_err(|e| format!("Could not enumerate audio outputs: {e}"))?;
    Ok(devices
        .filter_map(|device| {
            Some(DeviceChoice {
                id: device.id().ok()?.to_string(),
                name: device.description().ok()?.name().to_owned(),
            })
        })
        .collect())
}

fn select(host: &cpal::Host, saved: Option<&str>) -> Option<cpal::Device> {
    saved
        .and_then(|id| {
            host.output_devices().ok()?.find(|device| {
                device
                    .id()
                    .is_ok_and(|candidate| candidate.to_string() == id)
            })
        })
        .or_else(|| host.default_output_device())
}

pub fn rates(saved: Option<&str>) -> Vec<u32> {
    let host = cpal::default_host();
    let Some(device) = select(&host, saved) else {
        return Vec::new();
    };
    let Ok(configs) = device.supported_output_configs() else {
        return Vec::new();
    };
    let mut rates = Vec::new();
    for config in configs.filter(|config| is_pcm(config.sample_format())) {
        for rate in [
            16000,
            22050,
            32000,
            44100,
            48000,
            88200,
            96000,
            176400,
            192000,
            config.min_sample_rate(),
            config.max_sample_rate(),
        ] {
            if (16000..=192000).contains(&rate)
                && (config.min_sample_rate()..=config.max_sample_rate()).contains(&rate)
            {
                rates.push(rate);
            }
        }
    }
    rates.sort_unstable();
    rates.dedup();
    rates
}

fn is_pcm(format: SampleFormat) -> bool {
    matches!(
        format,
        SampleFormat::F32
            | SampleFormat::F64
            | SampleFormat::I8
            | SampleFormat::I16
            | SampleFormat::I24
            | SampleFormat::I32
            | SampleFormat::I64
            | SampleFormat::U8
            | SampleFormat::U16
            | SampleFormat::U24
            | SampleFormat::U32
            | SampleFormat::U64
    )
}

pub fn buffer_request(request: Option<u32>, supported: SupportedBufferSize) -> BufferSize {
    match (request, supported) {
        (Some(size), SupportedBufferSize::Range { min, max }) if (min..=max).contains(&size) => {
            BufferSize::Fixed(size)
        }
        _ => BufferSize::Default,
    }
}

fn usable(config: &SupportedStreamConfig) -> bool {
    is_pcm(config.sample_format())
        && (16000..=192000).contains(&config.sample_rate())
        && config.channels() > 0
}

fn choose(
    device: &cpal::Device,
    preferred: Option<u32>,
) -> Result<(SupportedStreamConfig, SupportedStreamConfig), String> {
    let default = device.default_output_config().ok().filter(usable);
    let alternatives = device
        .supported_output_configs()
        .ok()
        .into_iter()
        .flatten()
        .filter(|config| is_pcm(config.sample_format()) && config.channels() > 0)
        .collect::<Vec<_>>();
    let find = |rate| {
        alternatives
            .iter()
            .filter(|range| (range.min_sample_rate()..=range.max_sample_rate()).contains(&rate))
            .min_by_key(|range| {
                (
                    range.channels().abs_diff(2),
                    range.sample_format() != SampleFormat::F32,
                )
            })
            .map(|range| range.with_sample_rate(rate))
    };
    let fallback = default
        .or_else(|| find(48000))
        .or_else(|| find(44100))
        .or_else(|| {
            alternatives.iter().find_map(|range| {
                let rate = range.min_sample_rate().max(16000);
                (rate <= range.max_sample_rate() && rate <= 192000)
                    .then(|| range.with_sample_rate(rate))
            })
        })
        .ok_or("No usable PCM output configuration (16–192 kHz).")?;
    let requested = preferred
        .filter(|r| (16000..=192000).contains(r))
        .and_then(|rate| {
            if rate == fallback.sample_rate() {
                Some(fallback)
            } else {
                find(rate)
            }
        })
        .unwrap_or(fallback);
    Ok((requested, fallback))
}

#[derive(Default)]
struct Clock {
    serial: AtomicU64,
    revision: AtomicU64,
    first: AtomicU64,
    end: AtomicU64,
    floor: AtomicU64,
    stamp: AtomicU64,
    delay: AtomicU64,
    speed: AtomicU64,
    flags: AtomicU32,
    countdown: AtomicU32,
    training: AtomicU64,
    training_total: AtomicU32,
}

#[derive(Default)]
struct Shared {
    clock: Clock,
    peak: AtomicU32,
    frames: AtomicU32,
    voices: AtomicU32,
    steals: AtomicU64,
    limited: AtomicU64,
    failed: AtomicBool,
    errors: AtomicU32,
    xruns: AtomicU32,
    reroutes: AtomicU32,
    latency_ns: AtomicU64,
    heartbeat: AtomicU64,
}

#[derive(Clone, Copy)]
pub struct PlaybackClock {
    pub revision: u64,
    pub seconds: f64,
    pub ended: bool,
    pub speed: f64,
    pub waiting: bool,
    pub countdown: u16,
    /// Stage, completed, remaining and current percent, from low to high bits.
    pub training: [u16; 4],
    pub training_total: u32,
}

pub struct Diagnostics {
    pub frames: u32,
    pub voices: u32,
    pub peak: f32,
    pub steals: u64,
    pub limited: u64,
    pub latency_ms: Option<f64>,
    pub errors: u32,
    pub xruns: u32,
    pub reroutes: u32,
}

pub struct Output {
    _stream: cpal::Stream,
    producer: Producer<Command>,
    shared: Arc<Shared>,
    origin: Instant,
    pub backend: &'static str,
    pub device: String,
    pub device_id: Option<String>,
    pub config: StreamConfig,
    pub format: SampleFormat,
}

impl Output {
    pub fn open(
        sequence: Arc<Sequence>,
        bank: Arc<SoundFont>,
        mixes: &[TrackMix],
        settings: &Settings,
    ) -> Result<Self, String> {
        Self::open_with_banks(sequence, Arc::new(BankSet::single(bank)), mixes, settings)
    }

    pub fn open_with_banks(
        sequence: Arc<Sequence>,
        banks: Arc<BankSet>,
        mixes: &[TrackMix],
        settings: &Settings,
    ) -> Result<Self, String> {
        let host = cpal::default_host();
        let device = select(&host, settings.device.as_deref())
            .ok_or("No audio output device is available.")?;
        let description = device
            .description()
            .map_or_else(|_| "Default output".into(), |d| d.name().into());
        let device_id = device.id().ok().map(|id| id.to_string());
        let (requested, fallback) = choose(&device, settings.rate)?;
        let mut options = vec![(
            requested,
            buffer_request(settings.buffer, *requested.buffer_size()),
        )];
        if options[0].1 != BufferSize::Default {
            options.push((requested, BufferSize::Default));
        }
        if fallback != requested {
            options.push((fallback, BufferSize::Default));
        }
        let mut last = String::new();
        for (supported, buffer_size) in options {
            let mut config = supported.config();
            config.buffer_size = buffer_size;
            let format = supported.sample_format();
            let renderer = Renderer::with_banks(
                sequence.clone(),
                banks.clone(),
                config.sample_rate,
                mixes,
                f32::from(settings.master) / 100.0,
            )?;
            let (producer, consumer) = RingBuffer::new(256);
            let shared = Arc::new(Shared::default());
            let origin = Instant::now();
            let worker = Callback {
                renderer,
                consumer,
                shared: shared.clone(),
                origin,
                channels: usize::from(config.channels),
                floor: 0.0,
            };
            let stream = worker.build(&device, config, format).and_then(|stream| {
                stream.play().map_err(|error| error.to_string())?;
                Ok(stream)
            });
            match stream {
                Ok(stream) => {
                    return Ok(Self {
                        _stream: stream,
                        producer,
                        shared,
                        origin,
                        backend: host.id().name(),
                        device: description,
                        device_id,
                        config,
                        format,
                    });
                }
                Err(error) => last = error,
            }
        }
        Err(format!("Could not start audio output: {last}"))
    }

    pub fn send(&mut self, command: Command) -> bool {
        self.producer.push(command).is_ok()
    }

    pub fn failed(&self, now: Instant) -> bool {
        let heartbeat = self.shared.heartbeat.load(Ordering::Relaxed);
        self.shared.failed.load(Ordering::Relaxed)
            || nanos(now.saturating_duration_since(self.origin)).saturating_sub(heartbeat)
                > 2_000_000_000
    }

    pub fn diagnostics(&self) -> Diagnostics {
        let frames = self.shared.frames.load(Ordering::Relaxed);
        Diagnostics {
            frames,
            voices: self.shared.voices.load(Ordering::Relaxed),
            peak: f32::from_bits(self.shared.peak.load(Ordering::Relaxed)),
            steals: self.shared.steals.load(Ordering::Relaxed),
            limited: self.shared.limited.load(Ordering::Relaxed),
            latency_ms: (frames > 0)
                .then(|| self.shared.latency_ns.load(Ordering::Relaxed) as f64 * 1e-6),
            errors: self.shared.errors.load(Ordering::Relaxed),
            xruns: self.shared.xruns.load(Ordering::Relaxed),
            reroutes: self.shared.reroutes.load(Ordering::Relaxed),
        }
    }

    pub fn clock(&self, now: Instant) -> Option<PlaybackClock> {
        let clock = &self.shared.clock;
        for _ in 0..3 {
            let serial = clock.serial.load(Ordering::SeqCst);
            if serial == 0 || !serial.is_multiple_of(2) {
                continue;
            }
            let revision = clock.revision.load(Ordering::SeqCst);
            let first = f64::from_bits(clock.first.load(Ordering::SeqCst));
            let end = f64::from_bits(clock.end.load(Ordering::SeqCst));
            let floor = f64::from_bits(clock.floor.load(Ordering::SeqCst));
            let speed = f64::from_bits(clock.speed.load(Ordering::SeqCst));
            let flags = clock.flags.load(Ordering::SeqCst);
            let countdown = clock.countdown.load(Ordering::SeqCst) as u16;
            let training = clock.training.load(Ordering::SeqCst);
            let training_total = clock.training_total.load(Ordering::SeqCst);
            let presentation = clock
                .stamp
                .load(Ordering::SeqCst)
                .saturating_add(clock.delay.load(Ordering::SeqCst));
            if serial != clock.serial.load(Ordering::SeqCst) {
                continue;
            }
            let elapsed = now.saturating_duration_since(self.origin).as_secs_f64()
                - presentation as f64 * 1e-9;
            let estimated = first + elapsed * speed;
            let seconds = if flags & 1 == 0 {
                first
            } else {
                estimated.clamp(floor.min(end), end)
            };
            return Some(PlaybackClock {
                revision,
                seconds,
                ended: flags & 2 != 0 && estimated >= end,
                speed,
                waiting: flags & 4 != 0,
                countdown,
                training: std::array::from_fn(|i| (training >> (i * 16)) as u16),
                training_total,
            });
        }
        None
    }
}

struct Callback {
    renderer: Renderer,
    consumer: rtrb::Consumer<Command>,
    shared: Arc<Shared>,
    origin: Instant,
    channels: usize,
    floor: f64,
}

impl Callback {
    fn build(
        self,
        device: &cpal::Device,
        config: StreamConfig,
        format: SampleFormat,
    ) -> Result<cpal::Stream, String> {
        use SampleFormat as F;
        match format {
            F::F32 => self.typed::<f32>(device, config),
            F::F64 => self.typed::<f64>(device, config),
            F::I8 => self.typed::<i8>(device, config),
            F::I16 => self.typed::<i16>(device, config),
            F::I24 => self.typed::<cpal::I24>(device, config),
            F::I32 => self.typed::<i32>(device, config),
            F::I64 => self.typed::<i64>(device, config),
            F::U8 => self.typed::<u8>(device, config),
            F::U16 => self.typed::<u16>(device, config),
            F::U24 => self.typed::<cpal::U24>(device, config),
            F::U32 => self.typed::<u32>(device, config),
            F::U64 => self.typed::<u64>(device, config),
            _ => Err("Unsupported non-PCM audio sample format.".into()),
        }
    }

    fn typed<T: SizedSample + FromSample<f32>>(
        mut self,
        device: &cpal::Device,
        config: StreamConfig,
    ) -> Result<cpal::Stream, String> {
        let errors = self.shared.clone();
        device
            .build_output_stream(
                config,
                move |output: &mut [T], info| {
                    let stamp = nanos(self.origin.elapsed());
                    self.shared.heartbeat.store(stamp, Ordering::Relaxed);
                    let mut clock_changed = false;
                    for _ in 0..256 {
                        let Ok(command) = self.consumer.pop() else {
                            break;
                        };
                        match command {
                            Command::Play { seconds, .. }
                            | Command::Seek { seconds, .. }
                            | Command::SeekWithCountIn { seconds, .. } => {
                                self.floor = seconds;
                                clock_changed = true;
                            }
                            Command::Stop { .. } => {
                                self.floor = 0.0;
                                clock_changed = true;
                            }
                            Command::Pause { .. } => {
                                clock_changed = true;
                            }
                            Command::Train(_) => clock_changed = true,
                            _ => {}
                        }
                        self.renderer.command(command);
                        if clock_changed {
                            self.floor = self.renderer.position();
                        }
                    }
                    let mut first = self.renderer.position();
                    let playing = self.renderer.playing;
                    let epoch = self.renderer.clock_epoch;
                    let waiting_before = self.renderer.waiting().0;
                    let timestamps = info.timestamp();
                    let delay = nanos(timestamps.playback.duration_since(timestamps.callback));
                    let frames = output.len() / self.channels;
                    let mut blocks = output.chunks_exact_mut(self.channels);
                    self.renderer.render(frames, |l, r| {
                        if let Some(frame) = blocks.next() {
                            write_frame(frame, l, r);
                        }
                    });
                    for sample in blocks.into_remainder() {
                        *sample = T::from_sample(0.0);
                    }
                    let shared = &self.shared;
                    if playing || clock_changed {
                        let (waiting, countdown) = self.renderer.waiting();
                        if epoch != self.renderer.clock_epoch || waiting || waiting_before {
                            first = self.renderer.position();
                            self.floor = first;
                        }
                        let clock = &shared.clock;
                        clock.serial.fetch_add(1, Ordering::SeqCst);
                        clock
                            .revision
                            .store(self.renderer.revision, Ordering::SeqCst);
                        clock.first.store(first.to_bits(), Ordering::SeqCst);
                        clock
                            .end
                            .store(self.renderer.position().to_bits(), Ordering::SeqCst);
                        clock.floor.store(self.floor.to_bits(), Ordering::SeqCst);
                        clock.stamp.store(stamp, Ordering::SeqCst);
                        clock.delay.store(delay, Ordering::SeqCst);
                        clock
                            .speed
                            .store(self.renderer.speed().to_bits(), Ordering::SeqCst);
                        clock.flags.store(
                            u32::from(playing)
                                | (u32::from(self.renderer.ended) << 1)
                                | (u32::from(waiting) << 2),
                            Ordering::SeqCst,
                        );
                        let (training, total) = self.renderer.training.map_or((0, 0), |state| {
                            let fields =
                                [state.stage, state.completed, state.remaining, state.percent];
                            let packed =
                                fields.into_iter().enumerate().fold(0, |value, (i, field)| {
                                    value | (u64::from(field) << (i * 16))
                                });
                            (packed, state.total)
                        });
                        clock
                            .countdown
                            .store(u32::from(countdown), Ordering::SeqCst);
                        clock.training.store(training, Ordering::SeqCst);
                        clock.training_total.store(total, Ordering::SeqCst);
                        clock.serial.fetch_add(1, Ordering::SeqCst);
                    }
                    shared.latency_ns.store(delay, Ordering::Relaxed);
                    shared.frames.store(frames as u32, Ordering::Relaxed);
                    shared
                        .voices
                        .store(self.renderer.active() as u32, Ordering::Relaxed);
                    shared
                        .peak
                        .store(self.renderer.peak.to_bits(), Ordering::Relaxed);
                    shared.steals.store(self.renderer.steals, Ordering::Relaxed);
                    shared
                        .limited
                        .store(self.renderer.clipped, Ordering::Relaxed);
                },
                move |error| {
                    use cpal::ErrorKind;
                    match error.kind() {
                        ErrorKind::DeviceChanged => {
                            errors.reroutes.fetch_add(1, Ordering::Relaxed);
                        }
                        ErrorKind::Xrun => {
                            errors.xruns.fetch_add(1, Ordering::Relaxed);
                        }
                        ErrorKind::RealtimeDenied => {
                            errors.errors.fetch_add(1, Ordering::Relaxed);
                        }
                        _ => {
                            errors.errors.fetch_add(1, Ordering::Relaxed);
                            errors.failed.store(true, Ordering::Relaxed);
                        }
                    }
                },
                Some(Duration::from_secs(2)),
            )
            .map_err(|error| error.to_string())
    }
}

pub fn write_frame<T: SizedSample + FromSample<f32>>(frame: &mut [T], left: f32, right: f32) {
    match frame {
        [] => {}
        [mono] => *mono = T::from_sample((left + right) * 0.5),
        [l, r, unused @ ..] => {
            *l = T::from_sample(left);
            *r = T::from_sample(right);
            unused.fill(T::from_sample(0.0));
        }
    }
}

fn nanos(duration: Duration) -> u64 {
    duration.as_nanos().min(u128::from(u64::MAX)) as u64
}
