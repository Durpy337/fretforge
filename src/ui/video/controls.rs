//! Shared controls are driven by confirmed browser observations.
use std::time::{Duration, Instant};

use super::{
    Panel,
    bridge::{Command, Status},
    sync::hold,
};
use fretforge::{
    recording::{clock::PlaybackState, practice::SeekCountIn},
    transport::Position,
};

impl Panel {
    pub(in crate::ui) fn toggle_play(&mut self) {
        if self.is_hidden() || self.is_pausing() {
            return;
        }
        let now = Instant::now();
        if let Some(player) = &self.player
            && let Status::Playback(state) = player.host.view(now).status
        {
            self.manual_command(self.practice_toggle(state), now);
        }
    }

    fn practice_toggle(&self, state: PlaybackState) -> Command {
        if self.practice.seek_count.is_some()
            || self.practice.run.as_ref().is_some_and(|run| run.busy())
        {
            Command::Pause
        } else {
            play_pause(state)
        }
    }

    fn manual_command(&mut self, command: Command, now: Instant) {
        let Some(player) = &self.player else {
            return;
        };
        if matches!(
            command,
            Command::Pause | Command::Stop | Command::Rate(_) | Command::Seek(_)
        ) {
            self.practice.seek_warning = None;
            if self.practice.seek_count.take().is_some()
                && matches!(command, Command::Pause | Command::Stop)
            {
                player.host.interrupt(command, now);
                return;
            }
        }
        let fits = self.practice.loop_fits();
        if let Some(run) = &mut self.practice.run {
            match command {
                Command::Play if run.paused() && fits => {
                    run.start(Duration::ZERO);
                    return;
                }
                Command::Play => {}
                Command::Pause => {
                    run.pause();
                    player.host.interrupt(command, now);
                    return;
                }
                Command::Stop => {
                    run.cancel_training();
                    player.host.interrupt(command, now);
                    return;
                }
                Command::Seek(_) | Command::Rate(_) => run.manual_seek(),
                Command::Volume(_) | Command::Mute(_) => {}
            }
        }
        player.host.send(command, now);
    }

    pub(super) fn practice_seek(
        &mut self,
        target: u64,
        position: Option<Position>,
        now: Instant,
    ) -> bool {
        if self.is_hidden() || self.is_pausing() {
            return false;
        }
        let Some(player) = &self.player else {
            return false;
        };
        let view = player.host.view(now);
        let replacing = self.practice.seek_count.take().is_some();
        let measures = self.practice.settings.count_in;
        let count = self.practice.settings.count_seek
            && matches!(measures, 1 | 2 | 4)
            && (replacing
                || !view.pending
                    && matches!(view.status, Status::Playback(PlaybackState::Playing)));
        self.practice.seek_warning = None;
        self.practice.seek_count = if let Some(position) = position.filter(|_| count) {
            Some(SeekCountIn::new(target, position, measures, now))
        } else if player.host.try_send(Command::Seek(target), now) {
            None
        } else {
            if replacing && view.pending {
                player.host.interrupt(Command::Pause, now);
            }
            return false;
        };
        if let Some(run) = &mut self.practice.run {
            run.manual_seek();
        }
        true
    }

    pub(in crate::ui) fn transport_view(
        &self,
        now: Instant,
    ) -> Option<crate::ui::transport_bar::RecordingView> {
        use crate::ui::transport_bar::RecordingView;
        let view = self.player.as_ref()?.host.view(now);
        let observation = view.observation;
        let active = !self.is_hidden() && !self.is_pausing();
        let ready = matches!(view.status, Status::Playback(_));
        let available =
            active && ready && !view.pending && observation.is_some_and(|obs| obs.fresh(now));
        let count = self.practice.seek_count.as_ref();
        let can_interrupt = active && (self.practice.active() || count.is_some());
        let playing = match view.status {
            Status::Playback(state) => self.practice_toggle(state) == Command::Pause,
            _ => false,
        };
        Some(RecordingView {
            position: observation.map_or(0.0, |obs| {
                let time = obs.display_time(now, view.duration, view.pending).0;
                hold(time as f64, self.practice.hold_at(obs.state)) / 1000.0
            }),
            duration: view
                .duration
                .map_or(0.0, |duration| duration.0 as f64 / 1000.0),
            requested: view.seek_target.map(|ms| ms as f64 / 1000.0),
            rate: observation.map(|obs| f64::from(obs.rate_milli) / 1000.0),
            rates: view.rates,
            volume: view.volume,
            muted: view.muted,
            playing,
            play_ready: available || can_interrupt && playing,
            stop_ready: available || can_interrupt,
            available,
            seek_ready: available || active && ready && count.is_some(),
            countdown: count
                .and_then(|count| count.remaining(now))
                .or_else(|| self.practice.count_pulses(now)),
            indicator: match view.status {
                Status::Loading => Some("Loading…"),
                _ if view.seek_target.is_some() => Some("Seeking…"),
                _ if count.is_some_and(|count| count.remaining(now).is_none()) => {
                    Some("Preparing count-in…")
                }
                Status::Playback(PlaybackState::Buffering) => Some("Buffering…"),
                _ if view.pending => Some("Waiting…"),
                Status::Playback(PlaybackState::Ended) => Some("Ended"),
                Status::Playback(_) if !available && active => Some("Time unavailable"),
                Status::Playback(_) => None,
                _ => Some("Player error"),
            },
            status: if view.pending {
                "Waiting for YouTube"
            } else if ready && !available && active {
                "Recording timing unavailable"
            } else {
                view.status.label()
            },
            warning: self
                .practice
                .seek_warning
                .or(self.practice.failure())
                .or(view.warning),
        })
    }

    pub(in crate::ui) fn transport_command(
        &mut self,
        action: crate::ui::transport_bar::RecordingAction,
        now: Instant,
    ) {
        use crate::ui::transport_bar::RecordingAction;
        self.manual_command(
            match action {
                RecordingAction::Seek(seconds) => Command::Seek((seconds * 1000.0).round() as u64),
                RecordingAction::Rate(rate) => Command::Rate(rate),
                RecordingAction::Volume(volume) => Command::Volume(volume),
                RecordingAction::Mute(muted) => Command::Mute(muted),
                RecordingAction::Stop => Command::Stop,
            },
            now,
        );
    }
}

fn play_pause(state: PlaybackState) -> Command {
    if matches!(state, PlaybackState::Playing | PlaybackState::Buffering) {
        Command::Pause
    } else {
        Command::Play
    }
}
