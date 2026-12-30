//! Narrow, ordered, session-bound YouTube IPC. Command delivery is distinct from confirmation.
use std::time::{Duration, Instant};

use fretforge::recording::{
    Milliseconds,
    clock::{Clock, Observation, PlaybackState},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{
    capture::{Message, Report as Heard},
    trace::SessionTrace,
};

const MAX_MEDIA_MS: u64 = 7 * 24 * 60 * 60 * 1000;
const MAX_RATES: usize = 24;
const ACK_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub(super) enum Command {
    Play,
    Pause,
    Stop,
    Seek(u64),
    Rate(u16),
    Volume(u8),
    Mute(bool),
}

#[derive(Serialize)]
pub(super) struct Request {
    session: Uuid,
    id: u32,
    command: Command,
    seek_paused: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    session: Uuid,
    sequence: u32,
    event: Event,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Event {
    Sample {
        browser_us: Option<u64>,
        video_id: Option<String>,
        handled: u32,
        state: i8,
        position: u64,
        duration: u64,
        rate: u16,
        rates: Vec<u16>,
        volume: u8,
        muted: bool,
    },
    ClockProbe {
        probe_id: u32,
        browser_received_us: u64,
        browser_sent_us: u64,
    },
    Error {
        code: u16,
    },
    ApiUnavailable,
    Rejected {
        id: u32,
    },
    AutoplayBlocked {
        id: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Status {
    Loading,
    Playback(PlaybackState),
    Error(u16),
    ApiUnavailable,
    HostFailed,
}

impl Status {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Loading => "Connecting to YouTube…",
            Self::Playback(state) => match state {
                PlaybackState::Ready => "Video ready",
                PlaybackState::Playing => "Video playing",
                PlaybackState::Paused => "Video paused",
                PlaybackState::Buffering => "Video buffering",
                PlaybackState::Ended => "Video ended",
            },
            Self::Error(2) => "YouTube rejected the video ID (2).",
            Self::Error(5) => "YouTube could not play this video in HTML5 (5).",
            Self::Error(100) => "This video is unavailable or private (100).",
            Self::Error(101 | 150) => "The owner disabled embedded playback (101/150).",
            Self::Error(153) => {
                "YouTube rejected the embedding identity (153). Open the video on YouTube."
            }
            Self::Error(_) => "YouTube reported a playback error.",
            Self::ApiUnavailable => {
                "The YouTube player did not respond. Check your connection and try again."
            }
            Self::HostFailed => "The WebView2 player stopped unexpectedly. Try loading it again.",
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct View {
    pub status: Status,
    pub observation: Option<Observation>,
    pub duration: Option<Milliseconds>,
    pub rates: Vec<u16>,
    pub volume: u8,
    pub muted: bool,
    pub pending: bool,
    pub seek_target: Option<u64>,
    pub warning: Option<&'static str>,
}

struct Pending {
    id: u32,
    command: Command,
    sent: Instant,
    prior: Observation,
    accuracy: SeekAccuracy,
    landing_since: Option<Instant>,
}

#[derive(Clone, Copy)]
enum SeekAccuracy {
    Normal,
    Preview,
    Practice,
}

pub(super) struct State {
    pub(super) session: Uuid,
    video_id: String,
    sequence: u32,
    handled: u32,
    seek_floor: u32,
    serial: u32,
    pending: Option<Pending>,
    clock: Clock,
    view: View,
    pub(super) trace: Option<SessionTrace>,
    /// Receives every accepted report while automatic synchronization listens.
    pub(super) ear: Option<std::sync::mpsc::Sender<Message>>,
}

impl State {
    pub(super) fn new(session: Uuid, video_id: String) -> Self {
        Self {
            session,
            video_id,
            sequence: 0,
            handled: 0,
            seek_floor: 0,
            serial: 0,
            pending: None,
            clock: Clock::default(),
            trace: None,
            ear: None,
            view: View {
                status: Status::Loading,
                observation: None,
                duration: None,
                rates: Vec::new(),
                volume: 100,
                muted: false,
                pending: false,
                seek_target: None,
                warning: None,
            },
        }
    }

    pub(super) fn view(&mut self, now: Instant) -> View {
        if self
            .pending
            .as_ref()
            .is_some_and(|p| now.saturating_duration_since(p.sent) >= ACK_TIMEOUT)
        {
            self.clear_pending(Some("YouTube did not confirm the last command."));
        }
        let mut view = self.view.clone();
        view.seek_target = self
            .pending
            .as_ref()
            .and_then(|pending| match pending.command {
                Command::Seek(ms) => Some(ms),
                Command::Stop => Some(0),
                _ => None,
            });
        view
    }

    fn clear_pending(&mut self, warning: Option<&'static str>) {
        self.pending = None;
        self.view.pending = false;
        self.view.warning = warning;
    }

    pub(super) fn ready_command(&mut self, command: Command, now: Instant) -> Option<Request> {
        self.ready(command, now, SeekAccuracy::Normal)
    }

    pub(super) fn ready_preview_seek(&mut self, position: u64, now: Instant) -> Option<Request> {
        self.ready(Command::Seek(position), now, SeekAccuracy::Preview)
    }

    pub(super) fn ready_practice_seek(&mut self, position: u64, now: Instant) -> Option<Request> {
        self.ready(Command::Seek(position), now, SeekAccuracy::Practice)
    }

    pub(super) fn interrupt(&mut self, command: Command, now: Instant) -> Option<Request> {
        let prior = self.view.observation?;
        if !matches!(self.view.status, Status::Playback(_))
            || !matches!(command, Command::Pause | Command::Stop)
        {
            return None;
        }
        self.issue(command, prior, now, SeekAccuracy::Normal)
    }

    fn ready(&mut self, command: Command, now: Instant, accuracy: SeekAccuracy) -> Option<Request> {
        let Status::Playback(state) = self.view(now).status else {
            return None;
        };
        let mut prior = self.view.observation?;
        let blocked = self.pending.as_ref().is_some_and(|pending| {
            !matches!(
                (pending.command, command),
                (Command::Seek(_), Command::Seek(_))
            )
        });
        if blocked || (!prior.fresh(now) && !matches!(command, Command::Pause | Command::Stop)) {
            return None;
        }
        if matches!(command, Command::Seek(_)) {
            if let Some(pending) = &self.pending {
                // A second click during the first seek's buffering keeps its play intent.
                prior.state = pending.prior.state;
            } else if state == PlaybackState::Buffering {
                return None;
            }
        }
        let allowed = match command {
            Command::Play => !matches!(state, PlaybackState::Playing | PlaybackState::Buffering),
            Command::Pause => matches!(state, PlaybackState::Playing | PlaybackState::Buffering),
            Command::Stop => {
                state != PlaybackState::Ready
                    || self.view.observation.is_some_and(|s| s.position.0 > 0)
            }
            Command::Seek(position) => self
                .view
                .duration
                .is_some_and(|duration| position <= duration.0),
            Command::Rate(rate) => self.view.rates.contains(&rate),
            Command::Volume(volume) => volume <= 100,
            Command::Mute(_) => true,
        };
        if !allowed {
            return None;
        }
        self.issue(command, prior, now, accuracy)
    }

    pub(super) fn pause_for_hide(&mut self, now: Instant) -> Option<Request> {
        // Supersede a queued Play or Seek with a new Pause on the same ordered lane.
        self.interrupt(Command::Pause, now)
    }

    fn issue(
        &mut self,
        command: Command,
        prior: Observation,
        now: Instant,
        accuracy: SeekAccuracy,
    ) -> Option<Request> {
        let id = self.serial.checked_add(1)?;
        self.serial = id;
        self.pending = Some(Pending {
            id,
            command,
            sent: now,
            prior,
            accuracy,
            landing_since: None,
        });
        self.view.pending = true;
        self.view.warning = None;
        if let (Some(trace), Command::Seek(target)) = (&self.trace, command) {
            trace.write(serde_json::json!({
                "kind": "seek_requested", "command": id, "target_ms": target,
            }));
        }
        Some(Request {
            session: self.session,
            id,
            command,
            seek_paused: matches!(command, Command::Seek(_))
                && prior.state != PlaybackState::Playing,
        })
    }

    pub(super) fn delivered(&mut self, request: &Request) {
        if matches!(
            request.command,
            Command::Seek(_) | Command::Pause | Command::Stop
        ) {
            self.seek_floor = self.seek_floor.max(request.id);
        }
    }

    pub(super) fn delivery_failed(&mut self) {
        self.clear_pending(Some("The player could not receive the command."));
    }

    pub(super) fn host_failed(&mut self) {
        self.view.status = Status::HostFailed;
        self.clear_pending(None);
    }

    pub(super) fn message(
        &mut self,
        expected: &str,
        source: &str,
        json: &str,
        now: Instant,
    ) -> bool {
        if expected != source
            || json.len() > 2048
            || matches!(
                self.view.status,
                Status::HostFailed | Status::ApiUnavailable | Status::Error(_)
            )
        {
            return false;
        }
        let Ok(report) = serde_json::from_str::<Report>(json) else {
            return false;
        };
        if report.session != self.session || report.sequence <= self.sequence {
            return false;
        }
        match report.event {
            Event::Sample {
                browser_us,
                video_id,
                handled,
                state,
                position,
                duration,
                rate,
                mut rates,
                volume,
                muted,
            } => {
                let state = match state {
                    -1 | 5 => PlaybackState::Ready,
                    0 => PlaybackState::Ended,
                    1 => PlaybackState::Playing,
                    2 => PlaybackState::Paused,
                    3 => PlaybackState::Buffering,
                    _ => return false,
                };
                let matches_video = video_id.as_deref() == Some(&self.video_id)
                    || (video_id.is_none() && state == PlaybackState::Ready);
                if !matches_video
                    || handled < self.handled
                    || handled < self.seek_floor
                    || handled > self.serial
                    || self.pending.as_ref().is_some_and(|pending| {
                        matches!(pending.command, Command::Seek(_)) && handled < pending.id
                    })
                    || position > MAX_MEDIA_MS
                    || duration > MAX_MEDIA_MS
                    || !(100..=8000).contains(&rate)
                    || volume > 100
                    || rates.len() > MAX_RATES
                    || rates.iter().any(|rate| !(100..=8000).contains(rate))
                {
                    return false;
                }
                rates.sort_unstable();
                rates.dedup();
                let matched = self
                    .pending
                    .as_ref()
                    .filter(|pending| pending.id == handled)
                    .filter(|pending| match pending.command {
                        Command::Play => state == PlaybackState::Playing,
                        Command::Pause => {
                            matches!(
                                state,
                                PlaybackState::Ready | PlaybackState::Paused | PlaybackState::Ended
                            )
                        }
                        Command::Stop => {
                            matches!(state, PlaybackState::Ready | PlaybackState::Paused)
                                && position <= 250
                        }
                        Command::Seek(target) => {
                            let distance = position.abs_diff(target);
                            let initial_distance = pending.prior.position.0.abs_diff(target);
                            let was_playing = pending.prior.state == PlaybackState::Playing;
                            let matches_play_state = if was_playing {
                                matches!(state, PlaybackState::Playing | PlaybackState::Ended)
                            } else {
                                matches!(
                                    state,
                                    PlaybackState::Ready
                                        | PlaybackState::Paused
                                        | PlaybackState::Ended
                                )
                            };
                            let near = if matches!(pending.accuracy, SeekAccuracy::Normal) {
                                distance <= 1000
                            } else {
                                let playing_lead = if was_playing {
                                    now.saturating_duration_since(pending.sent)
                                        .min(Duration::from_millis(350))
                                        .as_millis() as u64
                                        * u64::from(rate)
                                        / 1000
                                } else {
                                    0
                                };
                                let late = if matches!(pending.accuracy, SeekAccuracy::Practice) {
                                    250
                                } else {
                                    100
                                };
                                (target.saturating_sub(100)..=target + late + playing_lead)
                                    .contains(&position)
                            };
                            matches_play_state
                                && near
                                && (distance + 80 <= initial_distance
                                    || distance <= 120
                                        && (distance < initial_distance || initial_distance == 0))
                        }
                        Command::Rate(expected) => rate == expected,
                        Command::Volume(expected) => volume == expected,
                        Command::Mute(expected) => muted == expected,
                    })
                    .is_some();
                let stable = self.pending.as_mut().is_some_and(|pending| {
                    let stable_cue = matches!(pending.accuracy, SeekAccuracy::Practice)
                        && pending.prior.state != PlaybackState::Playing;
                    if !matched {
                        pending.landing_since = None;
                        return false;
                    }
                    // A cue can report the requested position immediately and then
                    // briefly return to Ready or Buffering while loading that cue.
                    // Wait for a later matching sample before requesting Play.
                    !stable_cue
                        || now.saturating_duration_since(*pending.landing_since.get_or_insert(now))
                            >= Duration::from_millis(150)
                });
                let confirmed = self.pending.as_ref().filter(|_| stable);
                let sought = confirmed.is_some_and(|pending| {
                    matches!(pending.command, Command::Seek(_) | Command::Stop)
                        && self.clock.latest().is_some_and(|observation| {
                            observation.discontinuity == pending.prior.discontinuity
                        })
                });
                if confirmed.is_some() {
                    if let (Some(trace), Some(pending)) = (&self.trace, confirmed)
                        && let Command::Seek(target) = pending.command
                    {
                        trace.write(serde_json::json!({
                            "kind": "seek_confirmed", "command": pending.id, "report": report.sequence,
                            "target_ms": target, "confirmed_ms": position,
                        }));
                    }
                    self.clear_pending(None);
                }
                self.clock
                    .observe(Milliseconds(position), rate, state, now, sought);
                self.handled = handled;
                self.view.status = Status::Playback(state);
                self.view.observation = self.clock.latest();
                if let (Some(trace), Some(observation)) = (&mut self.trace, self.view.observation) {
                    trace.sample(report.sequence, browser_us, observation, duration);
                }
                if duration > 0 {
                    self.view.duration = Some(Milliseconds(duration));
                }
                self.view.rates = rates;
                self.view.volume = volume;
                self.view.muted = muted;
                let report = Heard {
                    received: now,
                    browser_us,
                    position_ms: position,
                    duration_ms: duration,
                    playing: state == PlaybackState::Playing
                        && rate == 1000
                        && !muted
                        && volume > 0,
                };
                self.ear = self
                    .ear
                    .take()
                    .filter(|ear| ear.send(Message::Report(report)).is_ok());
            }
            Event::ClockProbe {
                probe_id,
                browser_received_us,
                browser_sent_us,
            } => {
                if !self.trace.as_mut().is_some_and(|trace| {
                    trace.calibrated(probe_id, browser_received_us, browser_sent_us, now)
                }) {
                    return false;
                }
            }
            Event::Error { code } => {
                self.view.status = Status::Error(code);
                self.clear_pending(None);
            }
            Event::ApiUnavailable => {
                self.view.status = Status::ApiUnavailable;
                self.clear_pending(None);
            }
            Event::Rejected { id } | Event::AutoplayBlocked { id } => {
                if self.pending.as_ref().is_none_or(|pending| pending.id != id) {
                    return false;
                }
                if let Some(trace) = &self.trace {
                    trace.write(serde_json::json!({
                        "kind": "command_rejected", "command": id,
                        "autoplay_blocked": matches!(report.event, Event::AutoplayBlocked { .. }),
                    }));
                }
                self.clear_pending(Some(
                    if matches!(report.event, Event::AutoplayBlocked { .. }) {
                        "The browser blocked playback. Start the video with YouTube's Play control."
                    } else {
                        "YouTube rejected the command."
                    },
                ));
            }
        }
        self.sequence = report.sequence;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn sample(state: i8, position: u64, handled: u32, rate: u16) -> Value {
        json!({"kind":"sample","video_id":"M7lc1UVf-VE","handled":handled,"state":state,"position":position,
            "duration":10000,"rate":rate,"rates":[500,1000,1500],"volume":100,"muted":false})
    }

    fn event(player: &mut State, now: Instant, sequence: u32, event: Value) -> bool {
        player.message(
            "local",
            "local",
            &json!({"session":player.session,"sequence":sequence,"event":event}).to_string(),
            now,
        )
    }

    #[test]
    fn rejects_other_sessions_origins_duplicate_sequences_and_invalid_values() {
        let now = Instant::now();
        let mut state = State::new(Uuid::new_v4(), "M7lc1UVf-VE".into());
        let valid =
            json!({"session":state.session,"sequence":1,"event":sample(5,0,0,1000)}).to_string();
        assert!(!state.message("local", "remote", &valid, now));
        assert!(!state.message(
            "local",
            "local",
            &valid.replace(&state.session.to_string(), &Uuid::new_v4().to_string()),
            now
        ));
        assert!(!state.message("local", "local", &" ".repeat(2049), now));
        assert!(state.message("local", "local", &valid, now));
        assert!(!event(&mut state, now, 1, sample(1, 1000, 0, 1000)));
        assert!(!event(&mut state, now, 2, sample(1, 1000, 99, 1000)));
        assert!(!event(&mut state, now, 2, sample(25, 1000, 0, 1000)));
        let mut other_video = sample(1, 1000, 0, 1000);
        other_video["video_id"] = json!("abcdefghijk");
        assert!(!event(&mut state, now, 2, other_video));
        assert!(!event(
            &mut state,
            now,
            2,
            sample(1, MAX_MEDIA_MS + 1, 0, 1000)
        ));
        assert!(event(&mut state, now, 3, sample(2, 2000, 0, 1000)));
        assert!(!event(&mut state, now, 2, sample(1, 1000, 0, 1000)));
        assert_eq!(
            state.view(now).observation.unwrap().position,
            Milliseconds(2000)
        );
    }

    #[test]
    fn play_pause_seek_and_rate_need_a_matching_observation() {
        let now = Instant::now();
        let mut state = State::new(Uuid::new_v4(), "M7lc1UVf-VE".into());
        assert!(state.ready_command(Command::Play, now).is_none());
        assert!(event(&mut state, now, 1, sample(5, 0, 0, 1000)));
        assert!(state.ready_command(Command::Rate(1250), now).is_none());
        assert!(state.ready_command(Command::Seek(10_001), now).is_none());
        let play = state.ready_command(Command::Play, now).unwrap();
        assert!(event(&mut state, now, 2, sample(1, 100, 0, 1000)));
        assert!(state.view(now).pending);
        assert!(event(&mut state, now, 3, sample(1, 201, play.id, 1000)));
        assert!(!state.view(now).pending);
        let pause = state.ready_command(Command::Pause, now).unwrap();
        assert!(event(&mut state, now, 4, sample(3, 201, pause.id, 1000)));
        assert!(state.view(now).pending);
        assert!(event(&mut state, now, 5, sample(2, 201, pause.id, 1000)));
        let seek = state.ready_command(Command::Seek(4000), now).unwrap();
        assert!(state.ready_command(Command::Play, now).is_none());
        assert!(event(&mut state, now, 6, sample(2, 201, seek.id, 1000)));
        assert!(state.view(now).pending);
        assert!(event(&mut state, now, 7, sample(2, 4030, seek.id, 1000)));
        assert_eq!(
            state.view(now).observation.unwrap().position,
            Milliseconds(4030)
        );
        let rate = state.ready_command(Command::Rate(1500), now).unwrap();
        assert!(event(&mut state, now, 8, sample(2, 4030, rate.id, 1000)));
        assert!(state.view(now).pending);
        assert!(event(&mut state, now, 9, sample(2, 4030, rate.id, 1500)));
        assert_eq!(state.view(now).observation.unwrap().rate_milli, 1500);
        assert!(event(&mut state, now, 10, sample(0, 10000, rate.id, 1500)));
        assert_eq!(
            state.view(now).status,
            Status::Playback(PlaybackState::Ended)
        );
    }

    #[test]
    fn volume_mute_and_stop_confirm_independently_and_do_not_accept_rolled_back_dispatches() {
        let now = Instant::now();
        let mut player = State::new(Uuid::new_v4(), "M7lc1UVf-VE".into());
        assert!(event(&mut player, now, 1, sample(1, 4500, 0, 1000)));
        assert!(player.ready_command(Command::Volume(101), now).is_none());
        let volume = player.ready_command(Command::Volume(35), now).unwrap();
        let mut report = sample(1, 4500, volume.id, 1000);
        report["volume"] = json!(35);
        assert!(event(&mut player, now, 2, report.clone()));
        let mute = player.ready_command(Command::Mute(true), now).unwrap();
        report["handled"] = json!(mute.id);
        report["muted"] = json!(true);
        assert!(event(&mut player, now, 3, report.clone()));
        assert!(!event(
            &mut player,
            now,
            4,
            sample(1, 4800, volume.id, 1000)
        ));
        assert_eq!(player.view(now).volume, 35);
        assert!(player.view(now).muted);
        let stop = player.ready_command(Command::Stop, now).unwrap();
        report["handled"] = json!(stop.id);
        assert!(event(&mut player, now, 5, report.clone()));
        assert!(player.view(now).pending);
        report["state"] = json!(5);
        report["position"] = json!(0);
        assert!(event(&mut player, now, 6, report));
        let view = player.view(now);
        assert!(!view.pending);
        assert_eq!(view.observation.unwrap().position, Milliseconds(0));
        assert_eq!(view.status, Status::Playback(PlaybackState::Ready));
    }

    #[test]
    fn a_short_seek_is_pending_until_the_player_moves() {
        let now = Instant::now();
        let mut state = State::new(Uuid::new_v4(), "M7lc1UVf-VE".into());
        assert!(event(&mut state, now, 1, sample(2, 1000, 0, 1000)));
        let seek = state.ready_command(Command::Seek(1100), now).unwrap();
        assert!(event(&mut state, now, 2, sample(2, 1000, seek.id, 1000)));
        assert!(state.view(now).pending);
        assert!(event(&mut state, now, 3, sample(2, 1100, seek.id, 1000)));
        assert!(!state.view(now).pending);
    }

    #[test]
    fn a_new_seek_supersedes_the_old_one_and_confirms_the_playback_state() {
        let now = Instant::now();
        for state in [1, 2] {
            let mut bridge = State::new(Uuid::new_v4(), "M7lc1UVf-VE".into());
            assert!(event(&mut bridge, now, 1, sample(state, 1000, 0, 1000)));
            let old = bridge.ready_command(Command::Seek(3000), now).unwrap();
            let new = bridge.ready_command(Command::Seek(7000), now).unwrap();
            assert!(!event(
                &mut bridge,
                now,
                2,
                sample(state, 3000, old.id, 1000)
            ));
            assert_eq!(
                bridge.view(now).observation.unwrap().position,
                Milliseconds(1000)
            );
            assert!(event(&mut bridge, now, 3, sample(3, 7000, new.id, 1000)));
            assert!(bridge.view(now).pending);
            assert!(event(
                &mut bridge,
                now,
                4,
                sample(state, 7020, new.id, 1000)
            ));
            let view = bridge.view(now);
            assert!(!view.pending);
            assert_eq!(view.observation.unwrap().position, Milliseconds(7020));
            assert!(!event(
                &mut bridge,
                now,
                5,
                sample(state, 3000, old.id, 1000)
            ));
        }
    }

    #[test]
    fn preview_seek_rejects_the_superseded_landing_and_old_reports_after_timeout() {
        let now = Instant::now();
        for transport in [1, 2] {
            let mut player = State::new(Uuid::new_v4(), "M7lc1UVf-VE".into());
            assert!(event(&mut player, now, 1, sample(transport, 1000, 0, 1000)));
            let early = player.ready_preview_seek(3600, now).unwrap();
            player.delivered(&early);
            let final_seek = player.ready_preview_seek(3900, now).unwrap();
            player.delivered(&final_seek);
            assert_eq!(final_seek.seek_paused, transport == 2);
            assert!(!event(
                &mut player,
                now,
                2,
                sample(transport, 3600, early.id, 1000)
            ));
            assert!(event(
                &mut player,
                now,
                3,
                sample(transport, 3600, final_seek.id, 1000)
            ));
            assert!(player.view(now).pending);
            assert!(event(
                &mut player,
                now,
                4,
                sample(transport, 3900, final_seek.id, 1000)
            ));
            assert!(!player.view(now).pending);
            let later = player.ready_preview_seek(5000, now).unwrap();
            player.delivered(&later);
            let timeout = now + ACK_TIMEOUT;
            assert!(!player.view(timeout).pending);
            assert!(!event(
                &mut player,
                timeout,
                5,
                sample(transport, 3900, final_seek.id, 1000)
            ));
        }
    }

    #[test]
    fn a_delivered_manual_stop_supersedes_the_pending_loop_seek() {
        let now = Instant::now();
        let mut player = State::new(Uuid::new_v4(), "M7lc1UVf-VE".into());
        assert!(event(&mut player, now, 1, sample(1, 4200, 0, 1000)));
        let seek = player.ready_practice_seek(2000, now).unwrap();
        player.delivered(&seek);
        let stop = player.interrupt(Command::Stop, now).unwrap();
        player.delivered(&stop);
        assert!(!event(&mut player, now, 2, sample(1, 2040, seek.id, 1000)));
        assert!(player.view(now).pending);
        assert!(event(&mut player, now, 3, sample(5, 0, stop.id, 1000)));
        assert!(!player.view(now).pending);
        assert_eq!(
            player.view(now).status,
            Status::Playback(PlaybackState::Ready)
        );
    }

    #[test]
    fn a_paused_practice_cue_must_remain_at_the_requested_position() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut player = State::new(Uuid::new_v4(), "M7lc1UVf-VE".into());
        assert!(event(&mut player, start, 1, sample(5, 0, 0, 1000)));
        let cue = player.ready_practice_seek(2000, start).unwrap();
        player.delivered(&cue);
        for (sequence, ms, state, position) in [
            (2, 80, 5, 2000),
            (3, 120, 3, 0),
            (4, 170, 5, 2000),
            (5, 290, 5, 2000),
        ] {
            assert!(event(
                &mut player,
                at(ms),
                sequence,
                sample(state, position, cue.id, 1000)
            ));
            assert!(player.view(at(ms)).pending);
        }
        assert!(event(
            &mut player,
            at(330),
            6,
            sample(5, 2000, cue.id, 1000)
        ));
        assert!(!player.view(at(330)).pending);
        assert!(player.ready_command(Command::Play, at(330)).is_some());
    }

    #[test]
    fn hiding_waits_for_the_pause_that_superseded_play() {
        let now = Instant::now();
        let mut player = State::new(Uuid::new_v4(), "M7lc1UVf-VE".into());
        assert!(event(&mut player, now, 1, sample(2, 1250, 0, 1000)));
        let play = player.ready_command(Command::Play, now).unwrap();
        let pause = player.pause_for_hide(now).unwrap();
        assert!(pause.id > play.id);
        assert!(event(&mut player, now, 2, sample(1, 1360, play.id, 1000)));
        assert!(player.view(now).pending);
        assert!(event(&mut player, now, 3, sample(2, 1580, pause.id, 1000)));
        let view = player.view(now);
        assert!(!view.pending);
        assert_eq!(view.status, Status::Playback(PlaybackState::Paused));
        assert_eq!(view.observation.unwrap().position, Milliseconds(1580));
    }

    #[test]
    fn timeout_block_and_terminal_error_leave_the_observation_unmodified() {
        let now = Instant::now();
        let mut state = State::new(Uuid::new_v4(), "M7lc1UVf-VE".into());
        assert!(event(&mut state, now, 1, sample(2, 800, 0, 1000)));
        let play = state.ready_command(Command::Play, now).unwrap();
        assert!(event(
            &mut state,
            now,
            2,
            json!({"kind":"autoplay_blocked","id":play.id})
        ));
        assert!(state.view(now).warning.unwrap().contains("browser blocked"));
        assert_eq!(
            state.view(now).observation.unwrap().state,
            PlaybackState::Paused
        );
        state.ready_command(Command::Mute(true), now).unwrap();
        assert!(!state.view(now + ACK_TIMEOUT).pending);
        assert!(!state.view(now).muted);
        assert!(event(
            &mut state,
            now,
            3,
            json!({"kind":"error","code":153})
        ));
        assert!(!event(&mut state, now, 4, sample(1, 900, 0, 1000)));
    }
}
