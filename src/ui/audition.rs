//! Session controller for the shared transport and selectable audio output.
use std::{
    collections::VecDeque,
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};

use fretforge::{
    audio::{
        bank::{BankSet, Library},
        device::{Output, Settings},
        practice::{LoopRange, Options, Trainer, count_parameters},
        sequence::Sequence,
        synth::{Command, TrackMix},
    },
    music::{Song, Tick, Track},
    transport::{Position, State, Timeline, Transport},
};

#[derive(Default)]
pub(super) struct Audition {
    transport: Transport,
    settings: Settings,
    output: Option<Output>,
    job: Option<Setup>,
    preview: bool,
    pending: VecDeque<Command>,
    mixes: Vec<TrackMix>,
    routes: Vec<Option<Library>>,
    revision: u64,
    status: String,
    pub options: Options,
    pub bounds: (Option<Tick>, Option<Tick>),
    pub enabled: bool,
    region: Option<LoopRange>,
    pub trainer: Trainer,
    pub training: bool,
    pub training_progress: [u16; 4],
    pub training_total: u32,
    pub training_target: u16,
    pub countdown: Option<u16>,
    preview_seek_count: Option<(f64, u16)>,
    played: bool,
    parked: bool,
    /// When sound for an edited song should be prepared.
    rebuild: Option<Instant>,
}

/// Typing pauses this long before sound is prepared again.
const REBUILD_DELAY: Duration = Duration::from_millis(450);

/// CPU-side setup. A stale worker can drop this result without opening a device.
pub(super) struct Prepared {
    sequence: Arc<Sequence>,
    banks: Arc<BankSet>,
    mixes: Vec<TrackMix>,
    settings: Settings,
    warning: String,
}

impl Prepared {
    pub(super) fn open(self) -> Result<(Output, String), String> {
        let settings = self.settings;
        let output = Output::open_with_banks(self.sequence, self.banks, &self.mixes, &settings)?;
        let mut warning = self.warning;
        if settings
            .device
            .as_ref()
            .is_some_and(|requested| Some(requested) != output.device_id.as_ref())
        {
            warning.push_str(" The selected device is unavailable. Using the system default.");
        }
        if settings
            .rate
            .is_some_and(|rate| rate != output.config.sample_rate)
            || settings
                .buffer
                .is_some_and(|frames| output.config.buffer_size != cpal::BufferSize::Fixed(frames))
        {
            warning.push_str(" The device is using a supported fallback configuration.");
        }
        Ok((output, warning))
    }
}

impl Audition {
    pub fn reconfigure(&mut self, mut settings: Settings, song: Option<&Song>) {
        let now = Instant::now();
        self.update(now);
        self.cancel_training();
        settings.normalize();
        self.settings = settings;
        self.mixes = song.map_or_else(Vec::new, |song| {
            song.tracks
                .iter()
                .map(|track| track_mix(track, &self.settings))
                .collect()
        });
        self.routes = song.map_or_else(Vec::new, |song| {
            song.tracks
                .iter()
                .map(|track| {
                    self.settings
                        .resolve_library(track.instrument.library.as_deref())
                })
                .collect()
        });
        self.transport.set_external(false, now);
        self.output = None;
        self.pending.clear();
        self.job = None;
        self.rebuild = None;
        self.status.clear();
        if self.parked {
            return;
        }
        let Some(song) = song else {
            return;
        };
        let song = song.clone();
        let settings = self.settings.clone();
        match Setup::submit(song, settings, self.preview) {
            Ok(job) => self.job = Some(job),
            Err(error) => self.status = format!("Audio setup could not start: {error}"),
        }
    }

    pub(super) fn set_preview_song(&mut self, song: &Song, settings: Settings) {
        self.preview = true;
        self.set_song(Some(song), settings);
    }

    pub fn set_song(&mut self, song: Option<&Song>, settings: Settings) {
        self.load_song(song);
        self.resume_local(song, settings);
    }

    pub(super) fn load_song(&mut self, song: Option<&Song>) {
        self.parked = true;
        self.output = None;
        self.job = None;
        self.pending.clear();
        self.transport = song.map_or_else(Transport::default, Transport::new);
        self.options = Options::default();
        self.bounds = (None, None);
        self.region = None;
        self.enabled = false;
        self.trainer = Trainer::default();
        self.training = false;
        self.training_progress = [0; 4];
        self.training_total = 0;
        self.countdown = None;
        self.preview_seek_count = None;
        self.played = false;
    }

    pub(super) fn retime(&mut self, song: &Song, now: Instant) {
        self.follow_song(song, now);
        self.reconfigure(self.settings.clone(), Some(song));
    }

    /// Follows an edit at once, but prepares its sound only after editing pauses.
    pub(super) fn retime_later(&mut self, song: &Song, now: Instant) {
        self.follow_song(song, now);
        self.rebuild = Some(now + REBUILD_DELAY);
    }

    /// Prepares sound for an edited song. Returns how long that still has to wait.
    pub(super) fn rebuild_if_due(&mut self, song: Option<&Song>, now: Instant) -> Option<Duration> {
        let due = self.rebuild?;
        if self.parked || song.is_none() {
            self.rebuild = None;
        } else if now >= due || self.state() == State::Playing {
            self.reconfigure(self.settings.clone(), song);
        } else {
            return Some(due - now);
        }
        None
    }

    fn follow_song(&mut self, song: &Song, now: Instant) {
        self.update(now);
        let (_, _, expanded_tick) = self.transport.expanded_position(now);
        let was_stopped = self.state() == State::Stopped;
        let speed = self.speed();
        self.output = None;
        self.job = None;
        self.pending.clear();
        self.countdown = None;
        self.preview_seek_count = None;
        self.transport = Transport::new(song);
        self.transport.set_speed(speed, now);
        if !was_stopped {
            let seconds = self
                .transport
                .order()
                .seconds_at_fractional_tick(self.timeline(), expanded_tick);
            self.transport.seek_seconds(seconds, now);
        }
        self.set_bounds(self.bounds, self.enabled, now);
    }

    pub fn output(&self) -> Option<&Output> {
        self.output.as_ref()
    }
    pub fn pending_setup(&self) -> bool {
        self.job.is_some()
    }
    pub fn synthesized(&self) -> bool {
        !self.settings.silent && self.output.is_some()
    }
    pub fn state(&self) -> State {
        self.transport.state()
    }
    pub fn speed(&self) -> f64 {
        self.transport.speed()
    }
    pub fn timeline(&self) -> &Timeline {
        self.transport.timeline()
    }
    pub fn status(&self) -> &str {
        &self.status
    }
    pub fn repeat_error(&self) -> Option<&'static str> {
        self.transport.repeat_error()
    }

    pub fn use_silent(&mut self, silent: bool, now: Instant) {
        if silent == self.settings.silent {
            return;
        }
        self.update(now);
        self.settings.silent = silent;
        if silent {
            if self.countdown.take().is_some() {
                self.transport.pause(now);
                self.preview_seek_count = None;
            }
            self.cancel_training();
            let revision = self.next_revision();
            self.send(Command::Pause { revision });
            self.transport.set_external(false, now);
        } else if self.output.is_some() {
            self.enable_synth(now);
        }
    }

    fn enable_synth(&mut self, now: Instant) {
        self.send(Command::Practice(self.options));
        self.send(Command::Loop(self.region.filter(|_| self.enabled)));
        if self.preview_seek_count.take().is_some() {
            self.transport.pause(now);
            self.countdown = None;
        }
        self.transport.set_external(true, now);
        if self.transport.state() == State::Playing {
            let seconds = self.transport.playback_seconds(now);
            let speed = self.speed();
            let revision = self.next_revision();
            self.send(Command::Play {
                seconds,
                speed,
                revision,
            });
        }
    }

    pub fn update(&mut self, now: Instant) -> f64 {
        if let Some(job) = &self.job {
            match job
                .receiver
                .try_recv()
                .map(|result| result.and_then(Prepared::open))
            {
                Ok(Ok((output, warning))) => {
                    self.job = None;
                    self.output = Some(output);
                    self.status = warning;
                    for index in 0..self.mixes.len() {
                        self.send(Command::Mix {
                            track: index,
                            mix: self.mixes[index],
                        });
                        self.send(Command::Route {
                            track: index,
                            library: self.routes[index],
                        });
                    }
                    self.set_master(self.settings.master);
                    if !self.settings.silent {
                        self.enable_synth(now);
                    }
                }
                Ok(Err(error)) => {
                    self.status = error;
                    self.job = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.status = "Audio setup ended unexpectedly.".into();
                    self.job = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if self
            .output
            .as_ref()
            .is_some_and(|output| output.failed(now))
        {
            self.status = "Audio output stopped or disconnected. Silent preview is available. Apply Audio Settings to reconnect.".into();
            self.output = None;
            self.cancel_training();
            self.pending.clear();
            self.transport.set_external(false, now);
        }
        self.flush();
        if self.synthesized()
            && let Some(clock) = self.output.as_ref().and_then(|output| output.clock(now))
            && clock.revision == self.revision
        {
            self.transport.sync_audio(clock.seconds, clock.ended);
            if self.training && clock.training[0] > 0 {
                self.transport.set_speed(clock.speed, now);
                self.training_progress = clock.training;
                self.training_total = clock.training_total;
            }
            self.countdown = clock.waiting.then_some(clock.countdown);
        } else if !self.synthesized() {
            if self.enabled
                && let Some(region) = self.region
            {
                let (_, written, _) = self
                    .transport
                    .order()
                    .resolve(self.timeline(), region.start);
                let options = self.options.normalized();
                let count = self
                    .timeline()
                    .position(written)
                    .filter(|_| options.loop_length() > 0)
                    .map(|position| {
                        let (period, beats) = count_parameters(position, 1.0);
                        (period, u16::from(beats) * u16::from(options.loop_length()))
                    });
                let counting = count.map_or(0.0, |(period, pulses)| {
                    period * f64::from(pulses) / self.speed()
                });
                if self
                    .transport
                    .wrap_preview(region, options.rest_seconds + counting, now)
                {
                    self.preview_seek_count = count;
                }
            }
            self.countdown = if self.transport.preview_waiting(now) {
                // Zero marks the rest that can precede the count between loop passes.
                Some(self.preview_seek_count.map_or(0, |(period, pulses)| {
                    let left =
                        self.transport.preview_delay(now).as_secs_f64() * self.speed() / period;
                    if left > f64::from(pulses) + 0.01 {
                        0
                    } else {
                        (left.ceil() as u16).min(pulses)
                    }
                }))
            } else {
                self.preview_seek_count = None;
                None
            };
        }
        self.transport.update(now)
    }

    pub fn position(&mut self, now: Instant) -> Option<Position> {
        let tick = self.update(now);
        let offset =
            if self.synthesized() && self.state() == State::Playing && self.countdown.is_none() {
                f64::from(self.settings.visual_offset_ms) / 1000.0 * self.speed()
            } else {
                0.0
            };
        // The visual offset must not draw the playhead outside the loop being repeated.
        let seconds = self.transport.playback_seconds(now);
        let offset = self
            .region
            .filter(|range| self.enabled && range.contains(seconds))
            .map_or(offset, |range| {
                offset.clamp(
                    range.start - seconds,
                    (range.end - seconds - 1e-6).max(range.start - seconds),
                )
            });
        self.transport.timeline().position(if offset == 0.0 {
            tick
        } else {
            self.transport.written_at_offset(now, offset)
        })
    }

    pub(super) fn sync_order(&self) -> Option<&fretforge::audio::repeats::PlaybackMap> {
        self.transport
            .repeat_error()
            .is_none()
            .then(|| self.transport.order())
    }

    pub fn occurrence(&self, now: Instant) -> (usize, f64) {
        let (pass, _, tick) = self.transport.expanded_position(now);
        (pass, tick)
    }

    pub fn restore_position(&mut self, tick: Tick, pass: Option<usize>, now: Instant) {
        let order = self.transport.order();
        if let Some(index) = pass
            && let Some(occ) = order.occurrences().get(index)
            && (occ.written_start..occ.written_start + occ.length).contains(&tick)
        {
            self.seek_seconds(order.at_written_tick(self.timeline(), index, tick), now);
        } else {
            self.seek(tick, now);
        }
    }

    pub fn next_written_measure(&self, now: Instant) -> Option<usize> {
        let (index, _, _) = self.transport.expanded_position(now);
        let order = self.transport.order();
        let next = order.occurrences().get(index + 1)?;
        if let Some(region) = self.region.filter(|_| self.enabled)
            && next.seconds >= region.end
            && self.progress(now).0 < region.end
        {
            return self
                .timeline()
                .position(order.resolve(self.timeline(), region.start).1)
                .map(|p| p.measure);
        }
        Some(next.measure)
    }

    pub fn play(&mut self, now: Instant) {
        if self.parked {
            return;
        }
        self.update(now);
        if self.state() == State::Playing {
            return;
        }
        if self.training && self.training_progress[2] == 0 {
            self.cancel_training();
        }
        if self.enabled
            && let Some(region) = self.region
            && !region.contains(self.transport.playback_seconds(now))
        {
            self.seek_seconds(region.start, now);
        }
        self.transport.play(now);
        if self.synthesized() {
            let seconds = self.transport.playback_seconds(now);
            let speed = self.speed();
            let revision = self.next_revision();
            self.send(Command::Play {
                seconds,
                speed,
                revision,
            });
            if (!self.played && self.options.count_start)
                || (self.played && self.options.count_resume)
            {
                self.send(Command::CountIn);
            }
        }
        self.played = true;
    }

    pub(super) fn park(&mut self, now: Instant) {
        // A ready setup can otherwise attach hardware from pause's update.
        self.job = None;
        self.pause(now);
        self.cancel_training();
        self.transport.set_external(false, now);
        self.parked = true;
        self.output = None;
        self.pending.clear();
    }

    pub(super) fn resume_local(&mut self, song: Option<&Song>, settings: Settings) {
        self.parked = false;
        self.reconfigure(settings, song);
    }

    pub fn pause(&mut self, now: Instant) {
        self.update(now);
        self.transport.pause(now);
        self.countdown = None;
        self.preview_seek_count = None;
        if self.synthesized() {
            let revision = self.next_revision();
            self.send(Command::Pause { revision });
        }
    }

    pub fn stop(&mut self) {
        self.transport.stop();
        self.played = false;
        self.countdown = None;
        self.preview_seek_count = None;
        if self.synthesized() {
            let revision = self.next_revision();
            self.send(Command::Stop { revision });
        }
    }

    pub fn seek(&mut self, tick: Tick, now: Instant) {
        self.update(now);
        self.transport.seek(tick, now);
        self.send_seek(false, now);
    }

    pub fn seek_seconds(&mut self, seconds: f64, now: Instant) {
        self.transport.seek_seconds(seconds, now);
        self.send_seek(false, now);
    }

    pub fn practice_seek(&mut self, tick: Tick, now: Instant) {
        self.update(now);
        self.transport.seek(tick, now);
        self.send_seek(true, now);
    }

    pub fn practice_seek_seconds(&mut self, seconds: f64, now: Instant) {
        self.update(now);
        self.transport.seek_seconds(seconds, now);
        self.send_seek(true, now);
    }

    fn send_seek(&mut self, manual: bool, now: Instant) {
        self.countdown = None;
        self.preview_seek_count = None;
        let seconds = self.transport.playback_seconds(now);
        let wait = if manual
            && self.options.count_seek
            && self.options.count_length() > 0
            && self.state() == State::Playing
            && seconds < self.transport.end_seconds()
        {
            let (_, written, _) = self.transport.expanded_position(now);
            self.timeline().position(written).map(|position| {
                let (period, beats) = count_parameters(position, 1.0);
                (
                    period,
                    u16::from(beats) * u16::from(self.options.count_length()),
                )
            })
        } else {
            None
        };
        self.countdown = wait.map(|(_, pulses)| pulses);
        if self.synthesized() {
            let revision = self.next_revision();
            self.send(if wait.is_some() {
                Command::SeekWithCountIn { seconds, revision }
            } else {
                Command::Seek { seconds, revision }
            });
        } else if let Some((period, pulses)) = wait {
            self.preview_seek_count = Some((period, pulses));
            self.transport.hold_preview(
                now,
                Duration::from_secs_f64(period * f64::from(pulses) / self.speed()),
            );
        }
    }

    pub fn set_speed(&mut self, speed: f64, now: Instant) {
        self.update(now);
        self.cancel_training();
        let remaining = self
            .preview_seek_count
            .map(|_| self.transport.preview_delay(now).as_secs_f64() * self.speed());
        self.transport.set_speed(speed, now);
        if let Some(remaining) = remaining {
            self.transport
                .hold_preview(now, Duration::from_secs_f64(remaining / self.speed()));
        }
        if self.synthesized() {
            self.send(Command::Speed(self.speed()));
        }
    }

    pub fn progress(&self, now: Instant) -> (f64, f64) {
        (
            self.transport.playback_seconds(now),
            self.transport.end_seconds(),
        )
    }

    pub fn effective_duration(&self) -> f64 {
        self.transport.order().duration_at_speed(self.speed())
    }

    pub fn unresolved_navigation(&self) -> bool {
        self.transport.order().unresolved_navigation()
    }

    pub fn measure_step(&mut self, direction: i32, now: Instant) {
        let (index, _, _) = self.transport.expanded_position(now);
        let order = self.transport.order().occurrences();
        let target = index
            .saturating_add_signed(direction as isize)
            .min(order.len().saturating_sub(1));
        if let Some(occ) = order.get(target) {
            self.seek_seconds(occ.seconds, now);
        }
    }

    pub fn beat_step(&mut self, direction: i32, now: Instant) {
        let (index, written, _) = self.transport.expanded_position(now);
        let Some(pos) = self.timeline().position(written) else {
            return;
        };
        let beat = i64::from(pos.beat) + i64::from(direction);
        let order = self.transport.order();
        let timeline = self.timeline();
        let Some(current) = order.occurrences().get(index) else {
            return;
        };
        let unit = Tick::from(pos.meter.beat_ticks().unwrap_or(1));
        let target = if beat < 0 {
            let previous = index.saturating_sub(1);
            let occ = &order.occurrences()[previous];
            let unit = timeline
                .position(occ.written_start as f64)
                .and_then(|p| p.meter.beat_ticks())
                .unwrap_or(1);
            order.at_written_tick(
                timeline,
                previous,
                if previous == index {
                    0
                } else {
                    occ.written_start
                        + (occ.length.saturating_sub(1) / Tick::from(unit)) * Tick::from(unit)
                },
            )
        } else if beat as Tick * unit >= current.length {
            order
                .occurrences()
                .get(index + 1)
                .map_or(order.end(), |occ| occ.seconds)
        } else {
            let tick = current.written_start + beat as Tick * unit;
            order.at_written_tick(timeline, index, tick)
        };
        self.seek_seconds(target, now);
    }

    pub fn apply_options(&mut self) {
        self.send(Command::Practice(self.options));
    }

    pub fn set_bounds(
        &mut self,
        bounds: (Option<Tick>, Option<Tick>),
        enabled: bool,
        now: Instant,
    ) {
        self.set_bounds_near(bounds, enabled, self.progress(now).0, now);
    }

    pub fn move_loop_boundary(&mut self, bounds: (Option<Tick>, Option<Tick>), now: Instant) {
        let near = self
            .region
            .map_or_else(|| self.progress(now).0, |range| range.start);
        self.set_bounds_near(bounds, self.enabled, near, now);
    }

    fn set_bounds_near(
        &mut self,
        bounds: (Option<Tick>, Option<Tick>),
        enabled: bool,
        near: f64,
        now: Instant,
    ) {
        self.bounds = bounds;
        self.region = bounds.0.zip(bounds.1).and_then(|(a, b)| {
            if a == 0 && b == self.timeline().end() {
                LoopRange::new(
                    0.0,
                    self.transport.end_seconds(),
                    self.transport.end_seconds(),
                )
            } else {
                self.transport
                    .order()
                    .practice_range(self.timeline(), a, b, near)
            }
        });
        self.enabled = enabled && self.region.is_some();
        self.cancel_training();
        self.apply_loop(now);
    }

    pub fn toggle_loop(&mut self, now: Instant) {
        if self.enabled {
            self.enabled = false;
        } else if self.region.is_some() {
            self.enabled = true;
        } else if self.bounds == (None, None) {
            self.set_bounds((Some(0), Some(self.timeline().end())), true, now);
            return;
        } else {
            return;
        }
        self.cancel_training();
        self.apply_loop(now);
    }

    pub fn loop_region(&self) -> Option<LoopRange> {
        self.region
    }

    pub fn loop_valid(&self) -> bool {
        self.region.is_some()
    }

    fn apply_loop(&mut self, now: Instant) {
        let region = self.region.filter(|_| self.enabled);
        self.send(Command::Loop(region));
        if let Some(range) = region
            && self.state() == State::Playing
            && !range.contains(self.progress(now).0)
        {
            self.seek_seconds(range.start, now);
        }
    }

    pub fn start_training(&mut self, now: Instant) {
        if self.synthesized()
            && self.enabled
            && let Some(region) = self.region
        {
            let progress = fretforge::audio::practice::Training::new(self.trainer);
            self.set_speed(f64::from(progress.percent) / 100.0, now);
            self.seek_seconds(region.start, now);
            self.send(Command::Train(Some(self.trainer)));
            self.training = true;
            self.training_progress = [progress.stage, 0, progress.remaining, progress.percent];
            self.training_total = 0;
            self.training_target = progress.target;
            if self.state() != State::Playing {
                self.play(now);
            }
        }
    }

    pub fn cancel_training(&mut self) {
        if self.training {
            self.training = false;
            self.send(Command::Train(None));
        }
    }

    pub fn mix_track(&mut self, index: usize, track: &Track) {
        let mix = track_mix(track, &self.settings);
        let route = self
            .settings
            .resolve_library(track.instrument.library.as_deref());
        if let Some(state) = self.routes.get_mut(index)
            && *state != route
        {
            *state = route;
            self.send(Command::Route {
                track: index,
                library: route,
            });
        }
        if let Some(state) = self.mixes.get_mut(index) {
            *state = mix;
        }
        self.send(Command::Mix { track: index, mix });
    }

    #[cfg(test)]
    pub fn gain(&self, index: usize) -> f32 {
        self.mixes[index].mixer.gain
    }

    pub fn set_master(&mut self, value: u8) {
        self.settings.master = value.min(100);
        self.send(Command::Master(f32::from(self.settings.master) / 100.0));
    }

    fn next_revision(&mut self) -> u64 {
        self.revision = self.revision.wrapping_add(1);
        self.revision
    }

    fn send(&mut self, command: Command) {
        if self.output.is_none() {
            return;
        }
        self.pending.push_back(command);
        self.flush();
        if self.pending.len() > 512 {
            self.status =
                "The audio command queue stalled. Audio fell back to silent preview.".into();
            self.output = None;
            self.pending.clear();
            self.transport.set_external(false, Instant::now());
        }
    }

    fn flush(&mut self) {
        if let Some(output) = &mut self.output {
            while let Some(&command) = self.pending.front() {
                if !output.send(command) {
                    break;
                }
                self.pending.pop_front();
            }
        }
    }
}

/// One worker serves the score output and Settings preview. Each has at most
/// one queued request. Replacing the active project drops its ticket, and
/// replacing a request on a lane evicts pending work before it starts.
struct Setup {
    receiver: Receiver<Result<Prepared, String>>,
    canceled: Arc<AtomicBool>,
}

impl Drop for Setup {
    fn drop(&mut self) {
        self.canceled.store(true, Ordering::Release);
    }
}

type SetupTask = Box<dyn FnOnce() + Send>;

static SETUP_WORKER: OnceLock<Result<(), String>> = OnceLock::new();
static SETUP_PENDING: Mutex<[Option<SetupTask>; 2]> = Mutex::new([None, None]);
static SETUP_READY: Condvar = Condvar::new();

impl Setup {
    fn submit(song: Song, settings: Settings, preview: bool) -> Result<Self, String> {
        SETUP_WORKER
            .get_or_init(|| {
                std::thread::Builder::new()
                    .name("fretforge-audio-setup".into())
                    .spawn(|| {
                        loop {
                            let task = {
                                let Ok(pending) = SETUP_PENDING.lock() else {
                                    return;
                                };
                                let Ok(mut pending) = SETUP_READY
                                    .wait_while(pending, |queue| queue.iter().all(Option::is_none))
                                else {
                                    return;
                                };
                                pending.iter_mut().rev().find_map(Option::take)
                            };
                            if let Some(task) = task {
                                task();
                            }
                        }
                    })
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            })
            .clone()?;
        let (sender, receiver) = mpsc::sync_channel(1);
        let canceled = Arc::new(AtomicBool::new(false));
        let worker_cancel = canceled.clone();
        let task = Box::new(move || {
            if !worker_cancel.load(Ordering::Acquire) {
                let result = Sequence::new(&song).and_then(|sequence| {
                    prepare_sequence(&song, &settings, sequence, Some(&worker_cancel))
                });
                let _ = sender.send(result);
            }
        });
        SETUP_PENDING
            .lock()
            .map_err(|_| "Audio setup queue is unavailable.")?[usize::from(preview)] = Some(task);
        SETUP_READY.notify_one();
        Ok(Self { receiver, canceled })
    }
}

pub(super) fn prepare_sequence(
    song: &Song,
    settings: &Settings,
    sequence: Sequence,
    cancel: Option<&AtomicBool>,
) -> Result<Prepared, String> {
    if cancel.is_some_and(|cancel| cancel.load(Ordering::Acquire)) {
        return Err("Audio setup was canceled.".into());
    }
    let sequence = Arc::new(sequence);
    let (banks, mut warning) =
        BankSet::load(settings.bank.as_deref(), settings.preferred_library())?;
    for track in &song.tracks {
        if let Some(key) = track.instrument.library.as_deref()
            && settings
                .resolve_library(Some(key))
                .and_then(|library| banks.bank(library))
                .is_none()
        {
            warning.push_str(&format!(
                "{} uses an unavailable library; using fallback. ",
                track.name
            ));
        }
    }
    if sequence.skipped_pitches > 0 {
        warning.push_str(&format!(
            " {} written note occurrences are outside the MIDI pitch range.",
            sequence.skipped_pitches
        ));
    }
    let mixes = song
        .tracks
        .iter()
        .map(|track| track_mix(track, settings))
        .collect::<Vec<_>>();
    if cancel.is_some_and(|cancel| cancel.load(Ordering::Acquire)) {
        return Err("Audio setup was canceled.".into());
    }
    Ok(Prepared {
        sequence,
        banks: Arc::new(banks),
        mixes,
        settings: settings.clone(),
        warning,
    })
}

pub(super) fn track_mix(track: &Track, settings: &Settings) -> TrackMix {
    TrackMix {
        mixer: (&track.mixer).into(),
        preset: settings.sound(track),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn repeat_audition() -> Audition {
        let project = fretforge::project::Project::from_bytes(include_bytes!(
            "../../tests/fixtures/switchyard-study.ffsong"
        ))
        .unwrap();
        Audition {
            transport: Transport::new(&project.song),
            options: Options {
                count_measures: 1,
                ..Default::default()
            },
            ..Audition::default()
        }
    }

    #[test]
    fn visual_seek_count_in_holds_the_second_occurrence_at_the_effective_speed() {
        let mut player = repeat_audition();
        let now = Instant::now();
        let order = player.transport.order();
        let measure = order
            .occurrences()
            .iter()
            .find(|entry| order.occurrences_for_measure(entry.measure).len() > 1)
            .unwrap()
            .measure;
        let passes = order.occurrences_for_measure(measure);
        let pass = *passes.get(1).expect("repeated first measure");
        let second = order.occurrences()[pass];
        let target = second.written_start + 120;
        let position = player.timeline().position(target as f64).unwrap();
        let (period, beats) = count_parameters(position, 2.0);
        player.seek_seconds(second.seconds, now);
        player.set_speed(2.0, now);
        player.play(now);
        player.practice_seek(target, now);
        let cue = player.progress(now).0;
        let wait = Duration::from_secs_f64(f64::from(beats) * period);
        assert_eq!(player.occurrence(now).0, pass);
        assert_eq!(player.countdown, Some(u16::from(beats)));
        player.update(now + wait - Duration::from_millis(20));
        assert_eq!(
            player.progress(now + wait - Duration::from_millis(20)).0,
            cue
        );
        player.update(now + wait + Duration::from_millis(20));
        assert!(player.progress(now + wait + Duration::from_millis(20)).0 > cue);
        assert_eq!(player.countdown, None);
    }

    #[test]
    fn a_new_seek_replaces_the_count_and_pause_and_stop_cancel_continuation() {
        let mut player = repeat_audition();
        let start = Instant::now();
        player.play(start);
        player.practice_seek_seconds(1.0, start);
        let next = start + Duration::from_millis(900);
        player.practice_seek_seconds(3.0, next);
        assert_eq!(player.countdown, Some(4));
        let almost = next + Duration::from_secs(2);
        player.update(almost);
        assert_eq!(player.progress(almost).0, 3.0);
        player.pause(almost);
        let later = almost + Duration::from_secs(10);
        player.update(later);
        assert_eq!(player.state(), State::Paused);
        assert_eq!(player.countdown, None);
        assert_eq!(player.progress(later).0, 3.0);
        player.play(later);
        player.practice_seek_seconds(5.0, later);
        assert!(player.countdown.is_some());
        player.stop();
        player.update(later + Duration::from_secs(12));
        assert_eq!(player.state(), State::Stopped);
        assert_eq!(player.countdown, None);
    }

    #[test]
    fn a_silent_loop_rests_then_counts_at_a_and_never_shows_a_position_past_b() {
        let mut player = Audition {
            transport: Transport::new(&Song::blank()),
            ..Audition::default()
        };
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        player.options.rest_seconds = 0.5;
        player.set_bounds((Some(480), Some(960)), true, start);
        player.seek(480, start);
        player.play(start);
        for ms in (0..500).step_by(7) {
            let tick = player.position(at(ms)).unwrap().tick;
            assert!((480.0..960.0).contains(&tick), "{ms} ms: {tick}");
        }
        // 0.5 s at 120 BPM reaches B. The rest comes first, then four counted beats.
        for (ms, countdown) in [(510, 0), (990, 0), (1010, 4), (1600, 3), (2990, 1)] {
            assert_eq!(player.position(at(ms)).unwrap().tick, 480.0);
            assert_eq!(player.countdown, Some(countdown), "{ms} ms");
        }
        assert!(player.position(at(3100)).unwrap().tick > 480.0);
        assert_eq!(player.countdown, None);
    }

    #[test]
    fn paused_and_disabled_seeks_do_not_begin_a_count_in() {
        let mut player = repeat_audition();
        let now = Instant::now();
        player.pause(now);
        player.practice_seek(480, now);
        assert_eq!(player.state(), State::Paused);
        assert_eq!(player.countdown, None);
        player.play(now);
        player.options.count_seek = false;
        player.practice_seek_seconds(3.0, now);
        assert_eq!(player.countdown, None);
        assert!(player.progress(now + Duration::from_millis(100)).0 > 3.0);
    }

    #[test]
    fn failed_setup_leaves_silent_transport_running() {
        let mut audition = Audition {
            transport: Transport::new(&Song::blank()),
            ..Audition::default()
        };
        let (sender, receiver) = mpsc::sync_channel(1);
        assert!(
            sender
                .send(Err("No audio output device is available.".into()))
                .is_ok()
        );
        audition.job = Some(Setup {
            receiver,
            canceled: Arc::new(AtomicBool::new(false)),
        });
        let now = Instant::now();
        audition.play(now);
        assert!(!audition.synthesized());
        assert!(audition.status().contains("No audio output"));
        assert!(audition.update(now + Duration::from_millis(200)) > 0.0);
    }
}
