//! Plays the video once, listens to it and suggests sync points for the whole score.
use std::{
    sync::{
        Arc,
        mpsc::{Receiver, TryRecvError, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

use eframe::egui::{self, Context, Ui};
use fretforge::{
    audio::repeats::PlaybackMap,
    music::Song,
    recording::{
        Milliseconds, Recording,
        align::align,
        clock::PlaybackState,
        suggestion::{Suggestion, Undo},
        sync::SyncScore,
    },
    transport::Timeline,
};

use super::{
    FretForge,
    bridge::{Command, Status, View},
    capture::Capture,
    sync::DisplayMap,
    video_id,
};
use crate::ui::design::{self, Action, Palette, Type};

/// The player has this long to rewind and start, or to pause at the end.
const PATIENCE: Duration = Duration::from_secs(20);
/// The video may end this much before its reported length.
const TAIL: f64 = 3.0;
/// YouTube revises the length by up to a second. A sync point past the end would be invalid.
const REVISED: f64 = 1.0;
/// Silence worth a warning.
const QUIET: f64 = 12.0;

type Match = Result<Suggestion, String>;

struct Listening {
    capture: Capture,
    recording: uuid::Uuid,
    duration: f64,
    /// Speed to return to afterwards.
    rate: u16,
    since: Instant,
    /// The video was rewound and started.
    started: bool,
}

struct Found {
    suggestion: Suggestion,
    trial: Option<Arc<Recording>>,
}

#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    Listening(Box<Listening>),
    Matching(Receiver<Match>),
    Review(Box<Found>),
}

#[derive(Default)]
pub(in crate::ui) struct Panel {
    stage: Stage,
    undo: Option<Undo>,
    applied: usize,
    message: Option<String>,
    /// The tab is on screen in this frame.
    shown: bool,
}

enum Click {
    Listen,
    Cancel,
    Preview(Option<Milliseconds>),
    StopPreview,
    Apply,
    Discard,
    Undo,
}

impl Panel {
    pub(super) fn listening(&self) -> bool {
        matches!(self.stage, Stage::Listening(_))
    }

    /// The recording with the suggested points while they are tried out.
    pub(super) fn trial(&self) -> Option<Arc<Recording>> {
        match &self.stage {
            Stage::Review(found) => found.trial.clone(),
            _ => None,
        }
    }

    /// Written measures to mark on the tablature.
    pub(in crate::ui) fn unsure(&self) -> &[usize] {
        match &self.stage {
            Stage::Review(found) if self.shown => &found.suggestion.unsure,
            _ => &[],
        }
    }

    /// Ends listening when the player closes. A finished result stays.
    pub(super) fn interrupt(&mut self) {
        if self.listening() {
            self.stage = Stage::Idle;
            self.message = Some("Listening stopped because the video was closed.".into());
        }
    }

    fn fail(&mut self, message: impl Into<String>) {
        self.stage = Stage::Idle;
        self.message = Some(message.into());
    }

    fn match_score(
        &mut self,
        listening: &Listening,
        take: fretforge::recording::align::Take,
        song: Song,
        context: Context,
    ) {
        let (send, receive) = sync_channel(1);
        let heard = listening.capture.progress().reached;
        let end = listening.duration.min(heard) - REVISED;
        let duration = Milliseconds((end.max(0.0) * 1000.0) as u64);
        let worker = thread::Builder::new()
            .name("match recording".into())
            .spawn(move || {
                let outcome = (|| {
                    let found = align(&song, &take.heard).map_err(|error| error.to_string())?;
                    let order = PlaybackMap::expanded(&song, &Timeline::new(&song))
                        .map_err(|error| error.to_string())?;
                    let time = |heard: f64| take.video_seconds(heard) * 1000.0;
                    Suggestion::new(&SyncScore::new(&song, &order), &found, time, Some(duration))
                        .map_err(|error| error.to_string())
                })();
                let _ = send.send(outcome);
                context.request_repaint();
            });
        match worker {
            Ok(_) => self.stage = Stage::Matching(receive),
            Err(_) => self.fail("Could not start matching. Try again."),
        }
    }

    fn show(&mut self, ui: &mut Ui, recording: &Recording, view: Option<&View>) -> Option<Click> {
        let mut click = None;
        match &self.stage {
            Stage::Idle => {
                let length = view.and_then(|view| view.duration).filter(|end| end.0 > 0);
                design::section(ui, design::Mark::None, "Sync by listening", "", |ui| {
                    ui.small(length.map_or_else(
                        || "Plays the video once and matches it to the tab. No sound is saved.".into(),
                        |end| {
                            format!(
                                "Plays the video once, {}, and matches it to the tab. No sound is saved.",
                                minutes(end.0 as f64 / 1000.0)
                            )
                        },
                    ));
                    let blocked = blocked(view);
                    let width = ui.available_width();
                    if ui
                        .add_enabled_ui(blocked.is_none(), |ui| {
                            design::action_sized(ui, "Listen and sync", Action::Primary, width)
                        })
                        .inner
                        .clicked()
                    {
                        click = Some(Click::Listen);
                    }
                    if let Some(reason) = blocked {
                        ui.small(reason);
                    }
                });
                if self.undo.as_ref().is_some_and(|undo| undo.ready(recording)) {
                    design::group(ui, "", |ui| {
                        ui.label(format!(
                            "{} are in use.",
                            design::count(self.applied, "sync point")
                        ));
                        let width = ui.available_width();
                        if design::wide_button(ui, "Undo automatic sync", width).clicked() {
                            click = Some(Click::Undo);
                        }
                    });
                } else {
                    ui.small("Your current sync stays until you apply a new one.");
                }
            }
            Stage::Listening(listening) => {
                let progress = listening.capture.progress();
                let time = format!(
                    "{} of {}",
                    minutes(progress.reached),
                    minutes(listening.duration)
                );
                design::section(ui, design::Mark::None, "Listening", &time, |ui| {
                    bar(ui, (progress.reached / listening.duration) as f32);
                    let (warn, text) = hint(listening, view);
                    if warn {
                        ui.colored_label(Palette::of(ui).warning, text);
                    } else {
                        ui.small(text);
                    }
                    let width = ui.available_width();
                    if design::wide_button(ui, "Cancel", width).clicked() {
                        click = Some(Click::Cancel);
                    }
                });
            }
            Stage::Matching(_) => {
                design::section(ui, design::Mark::None, "Matching the tab", "", |ui| {
                    design::busy(ui);
                    let width = ui.available_width();
                    if design::wide_button(ui, "Cancel", width).clicked() {
                        click = Some(Click::Cancel);
                    }
                });
            }
            Stage::Review(found) => click = review(ui, found, view.is_some()),
        }
        if let Some(message) = &self.message {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        click
    }
}

/// Why listening cannot start.
fn blocked(view: Option<&View>) -> Option<&'static str> {
    let Some(view) = view else {
        return Some("Load the video first.");
    };
    if !matches!(view.status, Status::Playback(_)) || view.observation.is_none() {
        Some("Wait for the video to load.")
    } else if view.muted || view.volume == 0 {
        Some("Turn the video's sound on first.")
    } else if view.duration.is_none_or(|end| end.0 < 5000) {
        Some("This video has no fixed length to listen to.")
    } else {
        None
    }
}

/// What the listener needs next, and whether it waits for the person.
fn hint(listening: &Listening, view: Option<&View>) -> (bool, String) {
    let progress = listening.capture.progress();
    let Some(view) = view else {
        return (false, "Waiting for the video.".into());
    };
    let playing = matches!(view.status, Status::Playback(PlaybackState::Playing));
    let text = if !listening.started {
        return (false, "Starting the video from the beginning.".into());
    } else if view.muted || view.volume == 0 {
        "Paused. Turn the sound on, then press Play.".into()
    } else if view.observation.is_some_and(|time| time.rate_milli != 1000) {
        "Set the speed back to 100% to continue.".into()
    } else if progress.ahead {
        format!(
            "The video skipped ahead. Go back to {} to continue.",
            minutes(progress.reached)
        )
    } else if playing && progress.quiet > QUIET {
        "No sound is reaching FretForge. Check that the video can be heard.".into()
    } else if matches!(view.status, Status::Playback(PlaybackState::Paused)) {
        "Paused. Press Play to continue.".into()
    } else {
        return (false, "Keep the video's sound on.".into());
    };
    (true, text)
}

fn review(ui: &mut Ui, found: &Found, player: bool) -> Option<Click> {
    let mut click = None;
    let suggestion = &found.suggestion;
    design::section(ui, design::Mark::None, "Check the result", "", |ui| {
        design::fact(ui, "Sync points", &suggestion.points().to_string());
        if let Some(pitch) = pitch(suggestion.transposition) {
            design::fact(ui, "Recording", &pitch);
        }
        let previewing = found.trial.is_some();
        ui.small(if previewing {
            "You are previewing the new sync. Nothing is saved yet."
        } else {
            "Preview plays the video with the new sync."
        });
        let half = design::share(ui, 2);
        ui.horizontal(|ui| {
            let label = if previewing {
                "Stop preview"
            } else {
                "Preview"
            };
            if ui
                .add_enabled_ui(player, |ui| design::wide_button(ui, label, half))
                .inner
                .on_disabled_hover_text("Load the video first.")
                .clicked()
            {
                click = Some(if previewing {
                    Click::StopPreview
                } else {
                    Click::Preview(None)
                });
            }
            if design::action_sized(ui, "Apply", Action::Primary, half).clicked() {
                click = Some(Click::Apply);
            }
        });
        if !suggestion.checks.is_empty() {
            ui.add_space(4.0);
            ui.label(
                Type::Button
                    .text("Worth checking")
                    .color(Palette::of(ui).warning),
            );
            for check in &suggestion.checks {
                let (first, last) = (check.first + 1, check.last + 1);
                let name = format!("M{first} to M{last}");
                let time = minutes(check.at.0 as f64 / 1000.0);
                let label = format!("Play measures {first} to {last} at {time}");
                if design::list_row(ui, false, &name, &time, &label).clicked() && player {
                    // A moment earlier, so the change can be heard.
                    let at =
                        Milliseconds(check.at.0.saturating_sub(2000).max(suggestion.start().0));
                    click = Some(Click::Preview(Some(at)));
                }
            }
        }
        let width = ui.available_width();
        if design::wide_button(ui, "Discard", width).clicked() {
            click = Some(Click::Discard);
        }
    });
    click
}

fn pitch(semitones: f32) -> Option<String> {
    let steps = semitones.round() as i32;
    (steps != 0).then(|| {
        format!(
            "{} {}",
            design::count(steps.abs(), "semitone"),
            if steps < 0 { "lower" } else { "higher" }
        )
    })
}

fn minutes(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn bar(ui: &mut Ui, part: f32) {
    let p = Palette::of(ui);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), egui::Sense::hover());
    let part = part.clamp(0.0, 1.0);
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(
            egui::WidgetType::ProgressIndicator,
            true,
            "Part of the video heard",
        );
        info.value = Some(f64::from(part));
        info
    });
    ui.painter().rect_filled(rect, 3, p.canvas);
    let filled = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width() * part, 6.0));
    ui.painter().rect_filled(filled, 3, p.primary);
}

impl super::Panel {
    fn automatic_view(&self, recording: &Recording, now: Instant) -> Option<View> {
        self.player
            .as_ref()
            .filter(|player| video_id(recording) == Some(player.id.as_str()) && !self.is_hidden())
            .map(|player| player.host.view(now))
    }

    fn start_listening(&mut self, recording: &Recording, context: &Context, now: Instant) {
        self.automatic.message = None;
        let started = self.player.as_ref().and_then(|player| {
            let view = player.host.view(now);
            let duration = view.duration?.0;
            let process = player.host.process()?;
            let capture = Capture::start(process, duration, context.clone()).ok()?;
            player.host.listen(Some(capture.sender()));
            Some(Listening {
                capture,
                recording: recording.id,
                duration: duration as f64 / 1000.0,
                rate: view.observation?.rate_milli,
                since: now,
                started: false,
            })
        });
        match started {
            Some(listening) => {
                self.practice.interrupt();
                self.assisted.cancel();
                self.automatic.stage = Stage::Listening(Box::new(listening));
            }
            None => self
                .automatic
                .fail("Could not listen to the video. Load it again and retry."),
        }
        context.request_repaint();
    }

    fn stop_listening(&mut self, now: Instant) {
        let rate = match &self.automatic.stage {
            Stage::Listening(listening) => Some(listening.rate),
            _ => None,
        };
        if let Some(player) = &self.player {
            player.host.listen(None);
            if rate.is_some() {
                player.host.interrupt(Command::Pause, now);
            }
        }
        self.restore_rate = rate.filter(|rate| *rate != 1000);
    }

    /// Shows the score with the suggested points, or with the saved ones again.
    pub(super) fn set_trial(&mut self, trial: Option<Arc<Recording>>) {
        if let Stage::Review(found) = &mut self.automatic.stage
            && (found.trial.is_some() || trial.is_some())
        {
            found.trial = trial;
            self.synchronization = DisplayMap::default();
        }
    }

    /// The tab is not on screen, so nothing may keep showing its unsaved result.
    pub(super) fn hide_automatic(&mut self) {
        self.automatic.shown = false;
        self.set_trial(None);
    }
}

impl FretForge {
    pub(super) fn automatic_controls(&mut self, ui: &mut Ui, now: Instant) {
        let Some(document) = &mut self.session.document else {
            return;
        };
        let video = &mut self.session.video;
        let Some(recording) = document
            .project
            .recordings
            .iter_mut()
            .find(|recording| Some(recording.id) == video.selected)
        else {
            return;
        };
        video.automatic.shown = true;
        if self.session.playback.sync_order().is_none() {
            ui.small("Resolve the score's repeat structure before synchronizing.");
            return;
        }
        let view = video.automatic_view(recording, now);
        let Some(click) = video.automatic.show(ui, recording, view.as_ref()) else {
            return;
        };
        let context = ui.ctx().clone();
        context.request_repaint();
        match click {
            Click::Listen => video.start_listening(recording, &context, now),
            Click::Cancel => {
                video.stop_listening(now);
                video.automatic.stage = Stage::Idle;
            }
            Click::Discard => {
                video.set_trial(None);
                video.automatic.stage = Stage::Idle;
            }
            Click::StopPreview => {
                video.set_trial(None);
                if let Some(player) = &video.player {
                    player.host.interrupt(Command::Pause, now);
                }
            }
            Click::Preview(at) => {
                let Stage::Review(found) = &video.automatic.stage else {
                    return;
                };
                let at = at.unwrap_or_else(|| found.suggestion.start()).0;
                let trial = Arc::new(found.suggestion.applied(recording));
                video.set_trial(Some(trial));
                video.play_from = Some((at, now));
            }
            Click::Apply => {
                let Stage::Review(found) = std::mem::take(&mut video.automatic.stage) else {
                    return;
                };
                video.automatic.applied = found.suggestion.points();
                video.automatic.undo = Some(Undo::apply(&found.suggestion, recording));
                video.synchronization = DisplayMap::default();
                document.mark_changed();
            }
            Click::Undo => {
                if let Some(undo) = video.automatic.undo.take()
                    && undo.undo(recording)
                {
                    video.synchronization = DisplayMap::default();
                    document.mark_changed();
                }
            }
        }
    }

    /// Moves listening, matching and previewing along. Runs in every frame with a visible player.
    pub(in crate::ui) fn update_automatic(&mut self, context: &Context) {
        let now = Instant::now();
        let session = &mut self.session;
        let Some(document) = &session.document else {
            return;
        };
        let video = &mut session.video;
        video.start_preview(now);
        match std::mem::take(&mut video.automatic.stage) {
            Stage::Idle => {}
            Stage::Listening(mut listening) => {
                if video.selected != Some(listening.recording) || video.player.is_none() {
                    video.automatic.interrupt();
                    return;
                }
                match listening.capture.result() {
                    Some(Ok(take)) => {
                        let rate = listening.rate;
                        video.automatic.match_score(
                            &listening,
                            take,
                            document.project.song.clone(),
                            context.clone(),
                        );
                        if let Some(player) = &video.player {
                            player.host.listen(None);
                        }
                        video.restore_rate = Some(rate).filter(|rate| *rate != 1000);
                    }
                    Some(Err(reason)) => {
                        video.automatic.stage = Stage::Listening(listening);
                        video.stop_listening(now);
                        video.automatic.fail(format!(
                            "Windows did not share the video's sound. {reason} Quick, Assisted and Advanced Sync still work."
                        ));
                    }
                    None => {
                        let failed = video.drive(&mut listening, now);
                        video.automatic.stage = Stage::Listening(listening);
                        if failed {
                            video.stop_listening(now);
                            video.automatic.fail(
                                "The video did not start. Play it once yourself, then try again.",
                            );
                        }
                        context.request_repaint_after(Duration::from_millis(100));
                    }
                }
            }
            Stage::Matching(receive) => match receive.try_recv() {
                Ok(Ok(suggestion)) => {
                    video.automatic.stage = Stage::Review(Box::new(Found {
                        suggestion,
                        trial: None,
                    }));
                }
                Ok(Err(message)) => video.automatic.fail(message),
                Err(TryRecvError::Empty) => video.automatic.stage = Stage::Matching(receive),
                Err(TryRecvError::Disconnected) => {
                    video
                        .automatic
                        .fail("Matching ended unexpectedly. Try again.");
                }
            },
            Stage::Review(found) => {
                let fits = session.playback.sync_order().is_some_and(|order| {
                    found
                        .suggestion
                        .fits(&SyncScore::new(&document.project.song, order))
                });
                let trial = found.trial.is_some();
                if fits {
                    video.automatic.stage = Stage::Review(found);
                } else {
                    video
                        .automatic
                        .fail("The song's measures changed. Listen again.");
                    if trial {
                        video.synchronization = DisplayMap::default();
                    }
                }
            }
        }
    }
}

impl super::Panel {
    /// Rewinds and starts the video, then watches it to the end. Returns whether it gave up.
    fn drive(&self, listening: &mut Listening, now: Instant) -> bool {
        let Some(player) = &self.player else {
            return true;
        };
        let view = player.host.view(now);
        let Status::Playback(state) = view.status else {
            return true;
        };
        let Some(time) = view.observation else {
            return false;
        };
        if let Some(end) = view.duration.filter(|end| end.0 > 0) {
            let end = end.0 as f64 / 1000.0;
            // An advertisement has another length.
            if (listening.duration - end).abs() < TAIL {
                listening.duration = listening.duration.min(end);
            }
        }
        let progress = listening.capture.progress();
        if !listening.started {
            if now.saturating_duration_since(listening.since) > PATIENCE {
                return true;
            }
            if view.pending || !progress.open {
                return false;
            }
            if time.rate_milli != 1000 {
                player.host.try_send(Command::Rate(1000), now);
            } else if time.position.0 > 300 || state == PlaybackState::Ended {
                if matches!(state, PlaybackState::Playing | PlaybackState::Buffering) {
                    player.host.try_send(Command::Pause, now);
                } else {
                    player.host.seek_practice(0, now);
                }
            } else if player.host.try_send(Command::Play, now) {
                listening.started = true;
            }
            return false;
        }
        if state == PlaybackState::Playing && (view.muted || view.volume == 0) {
            // Otherwise the video would run on unheard.
            player.host.try_send(Command::Pause, now);
        }
        if state == PlaybackState::Ended
            && !progress.ahead
            && progress.reached + TAIL >= listening.duration
        {
            listening.capture.finish();
        }
        false
    }

    /// Seeks and plays once the player accepts it.
    fn start_preview(&mut self, now: Instant) {
        let Some((at, since)) = self.play_from else {
            return;
        };
        let Some(player) = &self.player else {
            self.play_from = None;
            return;
        };
        let view = player.host.view(now);
        if now.saturating_duration_since(since) > PATIENCE {
            self.play_from = None;
        } else if !view.pending
            && let Some(time) = view.observation
        {
            if time.position.0.abs_diff(at) > 1500 {
                player.host.try_send(Command::Seek(at), now);
            } else {
                self.play_from = None;
                if time.state != PlaybackState::Playing {
                    player.host.try_send(Command::Play, now);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{preferences::Theme, projects::Document};
    use eframe::egui::{Event, Modifiers, PointerButton, Pos2, Rect, epaint::Shape, vec2};
    use fretforge::{
        project::Project,
        recording::align::{Alignment, Bar},
    };

    /// Ten measures of two seconds with an unsure stretch in the middle.
    fn result(song: &Song) -> Suggestion {
        let order = PlaybackMap::expanded(song, &Timeline::new(song)).unwrap();
        let bars = (0..=10).map(|occurrence| Bar {
            occurrence,
            seconds: occurrence as f64 * 2.0,
            confidence: if (3..7).contains(&occurrence) {
                0.0
            } else {
                1.0
            },
        });
        let found = Alignment {
            bars: bars.collect(),
            transposition: -3.0,
        };
        Suggestion::new(&SyncScore::new(song, &order), &found, |s| s * 1000.0, None).unwrap()
    }

    #[test]
    fn a_result_changes_the_project_only_when_applied_and_can_be_undone() {
        let mut song = Song::blank();
        song.measures = vec![song.measures[0].clone(); 10];
        let found = result(&song);
        let mut project = Project::new(song);
        let recording = Recording::youtube("Study".into(), "M7lc1UVf-VE").unwrap();
        project.recordings.push(recording.clone());
        let mut app = FretForge::default();
        let mut document = Document::new(project);
        document.changes = Default::default();
        let id = app.insert_session(document);
        app.activate_session(id);
        app.session.video.selected = Some(recording.id);
        app.session.video.automatic.stage = Stage::Review(Box::new(Found {
            suggestion: found.clone(),
            trial: None,
        }));
        let ctx = Context::default();
        design::initialize(&ctx, Theme::Dark, true);
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(470.0, 620.0));
        let frame = |app: &mut FretForge, events| {
            let input = egui::RawInput {
                screen_rect: Some(rect),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.automatic_controls(ui, Instant::now());
                });
            })
        };
        let place = |app: &mut FretForge, name: &str| {
            let output = frame(app, vec![]);
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    Shape::Text(text) if text.galley.text() == name => {
                        Some(text.pos + text.galley.size() / 2.0)
                    }
                    _ => None,
                })
        };
        let click = |app: &mut FretForge, name: &str| {
            let pos = place(app, name).unwrap_or_else(|| panic!("Missing {name}"));
            frame(app, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                let button = Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                frame(app, vec![button]);
            }
        };

        assert!(place(&mut app, "M4 to M7").is_some());
        assert!(place(&mut app, "3 semitones lower").is_some());
        assert_eq!(app.session.video.unsure_measures(), [3, 4, 5, 6]);

        // Trying it out changes only what the score follows.
        let trial = Arc::new(found.applied(&recording));
        app.session.video.set_trial(Some(trial));
        assert_eq!(app.session.video.trial().unwrap().sync_markers.len(), 7);
        assert!(!app.dirty());
        app.session.video.leave_automatic();
        assert!(app.session.video.trial().is_none());
        assert!(app.session.video.unsure_measures().is_empty());

        click(&mut app, "Apply");
        assert!(app.dirty());
        assert_eq!(app.project().unwrap().recordings[0].sync_markers.len(), 7);
        assert!(app.session.video.unsure_measures().is_empty());
        click(&mut app, "Undo automatic sync");
        assert_eq!(app.project().unwrap().recordings[0], recording);
        assert!(place(&mut app, "Undo automatic sync").is_none());
    }

    #[test]
    fn the_pitch_of_the_recording_reads_plainly() {
        assert_eq!(pitch(-3.0).unwrap(), "3 semitones lower");
        assert_eq!(pitch(1.0).unwrap(), "1 semitone higher");
        assert!(pitch(0.33).is_none());
        assert_eq!(minutes(371.9), "6:11");
    }
}
