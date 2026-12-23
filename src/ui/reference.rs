//! Exclusive comparison between an official recording and a mapped local synth audition.
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};

use eframe::egui::{self, Ui};
use fretforge::{
    audio::{
        bank::Library,
        device::Output,
        sequence::Sequence,
        synth::{Command, TrackMix},
    },
    recording::{
        Milliseconds, Recording, quick::SyncMode, reference::ReferenceMap, sync::SyncScore,
    },
};
use serde::{Deserialize, Serialize};

use super::{FretForge, PlaybackSource, Workspace, audition, video::video_id};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub(super) volume: u8,
    pub(super) muted: bool,
    selected_only: bool,
    compensation_ms: i16,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            volume: 30,
            muted: false,
            selected_only: true,
            compensation_ms: 0,
        }
    }
}

impl Preferences {
    pub(super) fn normalize(&mut self) {
        self.volume = self.volume.min(100);
        self.compensation_ms = self.compensation_ms.clamp(-500, 500);
    }

    fn gain(self) -> f32 {
        if self.muted {
            0.0
        } else {
            f32::from(self.volume.min(100)) / 100.0
        }
    }

    fn start(self, position: Milliseconds, rate: f64) -> f64 {
        position.0 as f64 / 1000.0
            - f64::from(self.compensation_ms.clamp(-500, 500)) * rate / 1000.0
    }
}

struct Capture {
    owner: Option<super::SessionId>,
    generation: u64,
    recording: Recording,
    position: Milliseconds,
    rate: f64,
    start: f64,
    duration: f64,
}

impl Capture {
    fn matches(
        &self,
        owner: Option<super::SessionId>,
        generation: u64,
        recording: Option<&Recording>,
    ) -> bool {
        self.owner == owner && self.generation == generation && recording == Some(&self.recording)
    }
}

#[derive(Default)]
pub(super) struct Session {
    enabled: bool,
    capture: Option<Capture>,
    // Retain a canceled receiver until its single worker exits. It can never start playback.
    worker: Option<Receiver<Result<audition::Prepared, String>>>,
    worker_cancel: Option<Arc<AtomicBool>>,
    output: Option<Output>,
    command: Option<Command>,
    mix: Vec<Option<TrackMix>>,
    route: Vec<Option<Option<Library>>>,
    gain: Option<f32>,
    returning: Option<Instant>,
    ended_at: Option<f64>,
    started: bool,
    track: usize,
    status: String,
}

impl Session {
    pub(super) fn active(&self) -> bool {
        self.capture.is_some()
    }

    pub(super) fn transport_playing(&self, now: Instant) -> bool {
        self.output
            .as_ref()
            .and_then(|out| out.clock(now))
            .is_some_and(|clock| clock.revision == 1 && !clock.ended)
    }

    pub(super) fn transport_rate(&self) -> Option<f64> {
        self.capture.as_ref().map(|capture| capture.rate)
    }

    pub(super) fn transport_progress(&self, now: Instant) -> Option<(f64, f64)> {
        let capture = self.capture.as_ref()?;
        let seconds = self
            .output
            .as_ref()
            .and_then(|out| out.clock(now))
            .filter(|clock| clock.revision == 1)
            .map(|clock| clock.seconds)
            .or(self.ended_at)
            .unwrap_or(capture.position.0 as f64 / 1000.0);
        Some((seconds, capture.duration))
    }

    pub(super) fn status_label(&self, now: Instant) -> &'static str {
        if self.transport_playing(now) {
            "Reference synth playing · YouTube paused"
        } else {
            "Local reference audition · YouTube paused"
        }
    }

    pub(super) fn cancel(&mut self) {
        if let Some(cancel) = self.worker_cancel.take() {
            cancel.store(true, Ordering::Release);
        }
        self.capture = None;
        self.output = None;
        self.command = None;
        self.mix.clear();
        self.route.clear();
        self.gain = None;
        self.returning = None;
        self.ended_at = None;
        self.started = false;
        self.status.clear();
    }

    pub(super) fn reset_project(&mut self) {
        self.cancel();
        self.enabled = false;
    }
}

impl FretForge {
    pub(super) fn reference_controls(&mut self, ui: &mut Ui) {
        if self
            .project()
            .and_then(|p| self.session.video.selected_recording(&p.recordings))
            .is_none()
        {
            return;
        }
        ui.collapsing("Reference Synth", |ui| {
            if ui.checkbox(&mut self.reference.enabled, "Enable reference synth")
                .on_hover_text("Enable comparison with the local score at a confirmed video position.")
                .changed() && !self.reference.enabled
            {
                self.reference.cancel();
            }
            ui.add_enabled_ui(self.reference.enabled, |ui| {
                let prefs = &mut self.preferences.reference;
                let mut reset = false;
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::Slider::new(&mut prefs.volume, 0..=100).suffix("%").text("Reference volume"))
                        .on_hover_text("Independent volume for this local audition.");
                    ui.checkbox(&mut prefs.muted, "Reference mute")
                        .on_hover_text("Mute the local reference while keeping its position.");
                    ui.radio_value(&mut prefs.selected_only, true, "Selected track only")
                        .on_hover_text("Follow the track shown in Practice or the Advanced Sync preview. Its Mixer volume, pan and mute still apply.");
                    ui.radio_value(&mut prefs.selected_only, false, "Full arrangement")
                        .on_hover_text("Use track volume, pan, mute, solo and instrument settings from Mixer.");
                });
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::Slider::new(&mut prefs.compensation_ms, -500..=500)
                        .suffix(" ms").text("Timing compensation").trailing_fill(true))
                        .on_hover_text("Click the value to type it. Positive delays the next local audition, negative advances it. Video position and sync markers stay unchanged.");
                    for step in [-10, 10] {
                        if ui.small_button(format!("{step:+} ms")).clicked() {
                            prefs.compensation_ms = (prefs.compensation_ms + step).clamp(-500, 500);
                        }
                    }
                    if ui.small_button("Zero").clicked() {
                        prefs.compensation_ms = 0;
                    }
                    reset = ui.button("Reset monitoring settings").clicked();
                });
                if reset {
                    *prefs = Preferences::default();
                    self.reference.enabled = false;
                    self.reference.cancel();
                }
            });
            if self.reference.enabled {
                if self.reference.active() {
                    if ui.add_enabled(self.reference.returning.is_none(), egui::Button::new("Return to recording")).clicked() {
                        self.return_from_reference();
                    }
                } else {
                    ui.small("Pause and seek in the player, then audition the score from that position. Returning opens the recording at the same point.");
                    if ui.add_enabled(
                        self.session.source == PlaybackSource::YouTube && self.reference.worker.is_none(),
                        egui::Button::new("Audition at video position"),
                    ).clicked() && let Err(message) = self.start_reference() {
                        self.reference.status = message;
                    }
                }
                if !self.reference.status.is_empty() {
                    ui.small(&self.reference.status);
                }
            }
        });
    }

    fn start_reference(&mut self) -> Result<(), String> {
        let project = self.project().ok_or("Open a project first.")?;
        let recording = self
            .session
            .video
            .selected_recording(&project.recordings)
            .ok_or("Select the associated recording first.")?;
        let (position, rate, duration) = self
            .session
            .video
            .reference_capture(recording, Instant::now())
            .ok_or("Show and pause the player, then wait for it to confirm the position.")?;
        let rate = f64::from(rate) / 1000.0;
        if !(0.25..=2.0).contains(&rate) {
            return Err("Choose a video rate between 0.25× and 2× for reference audition.".into());
        }
        let timeline = self.session.playback.timeline();
        let order = self
            .session
            .playback
            .sync_order()
            .ok_or("Resolve the score's repeats first.")?;
        let map = ReferenceMap::new(
            &SyncScore::new(&project.song, order),
            timeline,
            recording,
            duration,
        )?;
        let seconds = position.0 as f64 / 1000.0;
        if map.authored_at(seconds).is_none() || seconds >= *map.recording_range().end() {
            return Err(
                "Choose a video position inside synchronization coverage with music remaining."
                    .into(),
            );
        }
        let start = self.preferences.reference.start(position, rate);
        if start >= *map.recording_range().end() {
            return Err("The timing compensation moves the audition past coverage. Choose an earlier position or adjust compensation.".into());
        }
        let capture = Capture {
            owner: self.session.id,
            generation: self.session.generation,
            recording: recording.clone(),
            position,
            rate,
            start,
            duration: duration.map_or(*map.recording_range().end(), |value| {
                value.0 as f64 / 1000.0
            }),
        };
        let for_worker = capture.recording.clone();
        let song = project.song.clone();
        self.reference.track = self.reference_track(Some(recording)).unwrap_or(0);
        let mut settings = self.preferences.audio.clone();
        settings.master = 0;
        settings.normalize();
        self.audio_panel.release_preview();
        // Only a confirmed paused player can reach this point. Dispose of it before
        // opening the CPAL stream. The browser is never hidden behind an audition.
        self.session.video.close();
        let (send, receive) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let thread = std::thread::Builder::new()
            .name("fretforge-reference-setup".into())
            .spawn(move || {
                let result =
                    Sequence::reference(&song, &for_worker, duration).and_then(|sequence| {
                        if worker_cancel.load(Ordering::Acquire) {
                            return Err("Reference setup was canceled.".into());
                        }
                        audition::prepare_sequence(&song, &settings, sequence, Some(&worker_cancel))
                    });
                if !worker_cancel.load(Ordering::Acquire) {
                    let _ = send.send(result);
                }
            });
        self.reference.capture = Some(capture);
        match thread {
            Ok(_) => {
                self.reference.worker = Some(receive);
                self.reference.worker_cancel = Some(cancel);
                self.reference.status = "Preparing reference synth…".into();
            }
            Err(error) => {
                self.reference.status = format!("Reference setup could not start. {error}")
            }
        }
        Ok(())
    }

    pub(super) fn return_from_reference(&mut self) {
        if self.reference.returning.is_some() {
            return;
        }
        if let Some(output) = self.reference.output.as_mut()
            && output.send(Command::Master(0.0))
        {
            self.reference.returning = Some(Instant::now() + Duration::from_millis(45));
        } else {
            self.restore_reference_recording();
        }
    }

    fn restore_reference_recording(&mut self) {
        let capture = self.reference.capture.take();
        self.reference.cancel();
        if let Some(capture) = capture
            && let Some(id) = video_id(&capture.recording)
        {
            self.session.video.request_at(
                id.to_owned(),
                capture.position.0,
                (capture.rate * 1000.0).round() as u16,
            );
        }
    }

    pub(super) fn update_reference(&mut self, context: &egui::Context, interrupted: bool) {
        let project = self.session.document.as_ref().map(|doc| &doc.project);
        let recording =
            project.and_then(|project| self.session.video.selected_recording(&project.recordings));
        if self.reference.capture.as_ref().is_some_and(|capture| {
            interrupted
                || self.session.video.wants_video()
                || self.session.source != PlaybackSource::YouTube
                || !capture.matches(self.session.id, self.session.generation, recording)
        }) {
            self.reference.cancel();
        }
        if let Some(track) = self.reference_track(recording) {
            self.reference.track = track;
        }
        let now = Instant::now();
        if let Some(deadline) = self.reference.returning {
            if now >= deadline {
                self.restore_reference_recording();
            } else {
                context.request_repaint_after(deadline - now);
            }
            return;
        }
        if let Some(worker) = &self.reference.worker {
            match worker.try_recv() {
                Err(TryRecvError::Empty) => {
                    context.request_repaint_after(Duration::from_millis(35))
                }
                result => {
                    self.reference.worker = None;
                    self.reference.worker_cancel = None;
                    if let Some(capture) = &self.reference.capture {
                        match result.map(|result| result.and_then(audition::Prepared::open)) {
                            Ok(Ok((output, warning))) => {
                                self.reference.output = Some(output);
                                self.reference.command = Some(Command::Play {
                                    seconds: capture.start,
                                    speed: capture.rate,
                                    revision: 1,
                                });
                                self.reference.status = warning;
                            }
                            Ok(Err(message)) => self.reference.status = message,
                            Err(_) => {
                                self.reference.status =
                                    "Reference audio setup was interrupted.".into()
                            }
                        }
                    }
                }
            }
        }
        let (Some(output), Some(project)) = (&mut self.reference.output, project) else {
            return;
        };
        if output.failed(now) {
            self.reference.output = None;
            self.reference.status =
                "The reference audio device stopped. Return to the recording to try again.".into();
            return;
        }
        let prefs = self.preferences.reference;
        let settings = &self.preferences.audio;
        let selected = self.reference.track;
        let count = project.song.tracks.len();
        self.reference.mix.resize(count, None);
        self.reference.route.resize(count, None);
        for (index, track) in project.song.tracks.iter().enumerate() {
            let mix = scoped_mix(
                audition::track_mix(track, settings.default_guitar),
                prefs.selected_only,
                index == selected,
            );
            let route = settings.resolve_library(track.instrument.library.as_deref());
            if self.reference.route[index] != Some(route)
                && output.send(Command::Route {
                    track: index,
                    library: route,
                })
            {
                self.reference.route[index] = Some(route);
            }
            if self.reference.mix[index] != Some(mix)
                && output.send(Command::Mix { track: index, mix })
            {
                self.reference.mix[index] = Some(mix);
            }
        }
        let gain = prefs.gain();
        if self.reference.gain != Some(gain) && output.send(Command::Master(gain)) {
            self.reference.gain = Some(gain);
        }
        if let Some(command) = self.reference.command
            && self.reference.gain == Some(gain)
            && self.reference.mix.iter().all(Option::is_some)
            && self.reference.route.iter().all(Option::is_some)
            && output.send(command)
        {
            self.reference.command = None;
            self.reference.started = true;
            context.request_repaint();
        }
        if self.reference.command.is_some() || self.reference.started {
            if let Some(clock) = output
                .clock(now)
                .filter(|clock| clock.revision == 1 && clock.ended)
            {
                self.reference.ended_at = Some(clock.seconds);
                self.reference.output = None;
                self.reference.status =
                    "Reference audition reached the end of synchronization coverage.".into();
            } else {
                context.request_repaint_after(Duration::from_millis(50));
            }
        }
    }

    fn reference_track(&self, recording: Option<&Recording>) -> Option<usize> {
        match self.preferences.workspace {
            Workspace::Practice => Some(self.session.practice.selected_track()),
            Workspace::SyncEditor
                if recording.is_some_and(|r| r.sync_settings().mode == SyncMode::Advanced) =>
            {
                Some(self.session.video.preview_track())
            }
            Workspace::SyncEditor => Some(self.session.practice.selected_track()),
            _ => None,
        }
    }
}

fn scoped_mix(mut mix: TrackMix, selected_only: bool, selected: bool) -> TrackMix {
    if selected_only {
        mix.mixer.mute |= !selected;
        mix.mixer.solo = false;
    }
    mix
}

#[cfg(test)]
mod tests {
    use super::*;
    use fretforge::audio::{bank::Preset, synth::Mix};

    #[test]
    fn monitoring_preferences_are_independent_and_compensation_is_applied_once() {
        let mut prefs = Preferences::default();
        let capture = Milliseconds(2000);
        assert_eq!(prefs.gain(), 0.3);
        assert!(prefs.selected_only);
        for (offset, expected) in [(0, 2.0), (100, 1.85), (-100, 2.15)] {
            prefs.compensation_ms = offset;
            assert_eq!(prefs.start(capture, 1.5), expected);
        }
        prefs.muted = true;
        assert_eq!(prefs.gain(), 0.0);
        assert!(!Session::default().enabled);
    }

    #[test]
    fn audition_track_filter_keeps_mixer_and_preset_intact() {
        let original = TrackMix {
            mixer: Mix {
                gain: 0.4,
                pan: -0.2,
                solo: true,
                mute: false,
            },
            preset: Preset {
                bank: 0,
                program: 29,
            },
        };
        assert!(scoped_mix(original, false, false).mixer == original.mixer);
        let selected = scoped_mix(original, true, true);
        let other = scoped_mix(original, true, false);
        assert_eq!(
            (selected.mixer.gain, selected.mixer.pan, selected.preset),
            (0.4, -0.2, original.preset)
        );
        assert!(!selected.mixer.solo && !selected.mixer.mute);
        assert!(other.mixer.mute && !other.mixer.solo);
        assert!(original.mixer.solo && !original.mixer.mute);
    }

    #[test]
    fn late_setup_is_discarded_after_mapping_change_replacement_or_interruption() {
        let context = egui::Context::default();
        let mut app = FretForge::default();
        let recording = Recording::youtube("Fixture".into(), "M7lc1UVf-VE").unwrap();
        let capture = Capture {
            owner: None,
            generation: 7,
            recording: recording.clone(),
            position: Milliseconds(10),
            rate: 1.0,
            start: 0.01,
            duration: 3.0,
        };
        assert!(capture.matches(None, 7, Some(&recording)));
        assert!(!capture.matches(None, 8, Some(&recording)));
        let mut edited = recording.clone();
        edited.synchronization.as_mut().unwrap().quick.offset_ms = 1;
        assert!(!capture.matches(None, 7, Some(&edited)));
        assert!(!capture.matches(None, 7, None));
        let (sender, receiver) = mpsc::sync_channel(1);
        app.reference.capture = Some(capture);
        app.reference.worker = Some(receiver);
        app.update_reference(&context, true);
        assert!(!app.reference.active());
        assert!(app.reference.worker.is_some());
        sender.send(Err("Late result".into())).ok().unwrap();
        app.update_reference(&context, false);
        assert!(app.reference.status.is_empty());
        assert!(app.reference.output.is_none() && app.reference.worker.is_none());
    }
}
