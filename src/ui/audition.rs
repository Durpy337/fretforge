//! Session controller for the shared transport and selectable audio output.
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::Instant,
};

use fretforge::{
    audio::{
        bank::{BankSet, Library, Preset},
        device::{Output, Settings},
        practice::{LoopRange, Options, Trainer},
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
    job: Option<Receiver<Result<Prepared, String>>>,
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
    played: bool,
    parked: bool,
}

pub(super) struct Prepared {
    pub(super) output: Output,
    pub(super) warning: String,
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
                .map(|track| track_mix(track, self.settings.default_guitar))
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
        self.status.clear();
        if self.parked {
            return;
        }
        let Some(song) = song else {
            return;
        };
        let song = song.clone();
        let settings = self.settings.clone();
        let (sender, receiver) = mpsc::sync_channel(1);
        match std::thread::Builder::new()
            .name("fretforge-audio-setup".into())
            .spawn(move || {
                let result = prepare(&song, &settings);
                let _ = sender.send(result);
            }) {
            Ok(_) => self.job = Some(receiver),
            Err(error) => self.status = format!("Audio setup could not start: {error}"),
        }
    }

    pub fn set_song(&mut self, song: Option<&Song>, settings: Settings) {
        self.parked = false;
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
        self.played = false;
        self.reconfigure(settings, song);
    }

    pub(super) fn retime(&mut self, song: &Song, now: Instant) {
        self.update(now);
        let (_, _, expanded_tick) = self.transport.expanded_position(now);
        let was_stopped = self.state() == State::Stopped;
        let speed = self.speed();
        self.output = None;
        self.job = None;
        self.pending.clear();
        self.countdown = None;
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
        self.reconfigure(self.settings.clone(), Some(song));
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
            match job.try_recv() {
                Ok(Ok(prepared)) => {
                    self.job = None;
                    self.output = Some(prepared.output);
                    self.status = prepared.warning;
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
                self.transport
                    .wrap_preview(region, self.options.rest_seconds, now);
            }
            self.countdown = self.transport.preview_waiting(now).then_some(0);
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
        self.pause(now);
        self.cancel_training();
        self.transport.set_external(false, now);
        self.parked = true;
        self.output = None;
        self.job = None;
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
        if self.synthesized() {
            let revision = self.next_revision();
            self.send(Command::Pause { revision });
        }
    }

    pub fn stop(&mut self) {
        self.transport.stop();
        self.played = false;
        self.countdown = None;
        if self.synthesized() {
            let revision = self.next_revision();
            self.send(Command::Stop { revision });
        }
    }

    pub fn seek(&mut self, tick: Tick, now: Instant) {
        self.update(now);
        self.transport.seek(tick, now);
        self.send_seek(now);
    }

    pub fn seek_seconds(&mut self, seconds: f64, now: Instant) {
        self.transport.seek_seconds(seconds, now);
        self.send_seek(now);
    }

    fn send_seek(&mut self, now: Instant) {
        self.countdown = None;
        if self.synthesized() {
            let seconds = self.transport.playback_seconds(now);
            let revision = self.next_revision();
            self.send(Command::Seek { seconds, revision });
        }
    }

    pub fn set_speed(&mut self, speed: f64, now: Instant) {
        self.update(now);
        self.cancel_training();
        self.transport.set_speed(speed, now);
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
                    .practice_range(self.timeline(), a, b, self.progress(now).0)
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
        let mix = track_mix(track, self.settings.default_guitar);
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

fn prepare(song: &Song, settings: &Settings) -> Result<Prepared, String> {
    prepare_sequence(song, settings, Sequence::new(song)?, None)
}

pub(super) fn prepare_sequence(
    song: &Song,
    settings: &Settings,
    sequence: Sequence,
    cancel: Option<&AtomicBool>,
) -> Result<Prepared, String> {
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
        .map(|track| track_mix(track, settings.default_guitar))
        .collect::<Vec<_>>();
    if cancel.is_some_and(|cancel| cancel.load(Ordering::Acquire)) {
        return Err("Audio setup was canceled.".into());
    }
    let output = Output::open_with_banks(sequence, Arc::new(banks), &mixes, settings)?;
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
    Ok(Prepared { output, warning })
}

pub(super) fn track_mix(track: &Track, default_guitar: u8) -> TrackMix {
    TrackMix {
        mixer: (&track.mixer).into(),
        preset: Preset::for_track(track, default_guitar),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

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
        audition.job = Some(receiver);
        let now = Instant::now();
        audition.play(now);
        assert!(!audition.synthesized());
        assert!(audition.status().contains("No audio output"));
        assert!(audition.update(now + Duration::from_millis(200)) > 0.0);
    }
}
