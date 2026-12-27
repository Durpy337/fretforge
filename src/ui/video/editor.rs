//! Manual editing of recording anchors. Selection and draft edits stay outside the project.
use std::time::Instant;

use super::Panel;
#[cfg(all(windows, feature = "webview2"))]
use super::{
    bridge::{Command, Status},
    video_id,
};
use crate::ui::design::{self, Mark};

#[cfg(any(test, all(windows, feature = "webview2")))]
use super::super::tab::ScrubPhase;
use eframe::egui::{self, DragValue, ScrollArea, Ui};
use fretforge::recording::{
    Milliseconds, MusicalPosition, Recording,
    sync::{SyncMarker, SyncPosition, SyncScore},
};
use fretforge::{music::Tick, transport::Timeline};
use uuid::Uuid;

pub(in crate::ui) enum PreviewAction {
    Select {
        measure: usize,
        tick: Tick,
    },
    Seek {
        measure: usize,
        tick: Tick,
    },
    Scrub {
        tick: Tick,
        phase: super::super::tab::ScrubPhase,
    },
}

#[derive(Clone, Copy, Default)]
enum Editing {
    #[default]
    New,
    Marker(Uuid),
    Legacy(usize),
}

#[derive(Default)]
pub(super) struct Editor {
    editing: Editing,
    measure: u32,
    offset: u32,
    occurrence: Option<u32>,
    score_end: bool,
    time: String,
    description: String,
    confirming_clear: bool,
    message: Option<String>,
    pub(super) first_alignment: Option<(SyncPosition, Milliseconds)>,
    pub(super) alignment_error: Option<&'static str>,
    selected_marker: Option<Uuid>,
    confirming_remove: Option<Uuid>,
    reveal: bool,
    open_precise: bool,
    pub(super) preview_message: Option<&'static str>,
    #[cfg(all(windows, feature = "webview2"))]
    preview_scrub: Option<(Milliseconds, ScrubRequests)>,
}

#[cfg(any(test, all(windows, feature = "webview2")))]
#[derive(Default)]
struct ScrubRequests(Option<(Instant, Milliseconds)>);

#[cfg(any(test, all(windows, feature = "webview2")))]
impl ScrubRequests {
    fn allows(&self, now: Instant, target: Milliseconds, phase: ScrubPhase) -> bool {
        phase == ScrubPhase::Release
            || self.0.is_none_or(|(last, previous)| {
                previous != target
                    && now.saturating_duration_since(last) >= std::time::Duration::from_millis(200)
            })
    }

    fn sent(&mut self, now: Instant, target: Milliseconds) {
        self.0 = Some((now, target));
    }
}

#[cfg(test)]
#[test]
fn preview_scrub_limits_intermediate_requests_and_always_allows_release() {
    use std::time::Duration;
    let now = Instant::now();
    let mut requests = ScrubRequests::default();
    assert!(requests.allows(now, Milliseconds(1000), ScrubPhase::Start));
    requests.sent(now, Milliseconds(1000));
    assert!(!requests.allows(
        now + Duration::from_millis(199),
        Milliseconds(1200),
        ScrubPhase::Drag
    ));
    assert!(requests.allows(
        now + Duration::from_millis(200),
        Milliseconds(1200),
        ScrubPhase::Drag
    ));
    assert!(!requests.allows(
        now + Duration::from_secs(1),
        Milliseconds(1000),
        ScrubPhase::Drag
    ));
    assert!(requests.allows(now, Milliseconds(1000), ScrubPhase::Release));
}

#[derive(Default)]
pub(super) struct Media {
    pub capture: Option<Milliseconds>,
    pub parked_cue: Option<Milliseconds>,
    pub duration: Option<Milliseconds>,
    pub can_seek: bool,
    pub status: &'static str,
}

#[derive(Default)]
pub(super) struct Action {
    pub changed: bool,
    pub seek_video: Option<Milliseconds>,
    pub focus_score: bool,
}

impl Panel {
    pub(super) fn edit_markers(
        &mut self,
        ui: &mut Ui,
        score: &SyncScore<'_>,
        recording: &mut Recording,
        now: Instant,
    ) -> Action {
        let media = self.marker_media(recording, now);
        let action = self.editor.show(ui, score, recording, media);
        self.marker_editing |= action.focus_score;
        #[cfg(all(windows, feature = "webview2"))]
        if let Some(player) = self
            .player
            .as_ref()
            .filter(|player| video_id(recording) == Some(player.id.as_str()))
            && let Some(time) = action.seek_video
            && player.host.try_send(Command::Seek(time.0), now)
            && let Some(run) = &mut self.practice.run
        {
            run.manual_seek();
        }
        action
    }

    fn marker_media(&self, recording: &Recording, now: Instant) -> Media {
        #[cfg(all(windows, feature = "webview2"))]
        if let Some(player) = self
            .player
            .as_ref()
            .filter(|player| video_id(recording) == Some(player.id.as_str()))
        {
            let view = player.host.view(now);
            if self.is_hidden() {
                return Media {
                    parked_cue: view
                        .observation
                        .filter(|_| !view.pending)
                        .map(|sample| sample.position),
                    duration: view.duration,
                    status: "Video parked",
                    ..Default::default()
                };
            }
            let capture = self.confirmed_time(recording, now);
            return Media {
                capture,
                duration: view.duration,
                can_seek: capture.is_some(),
                parked_cue: None,
                status: if view.seek_target.is_some() {
                    "Seeking video…"
                } else if view.pending {
                    "Waiting for YouTube…"
                } else if capture.is_none() && matches!(view.status, Status::Playback(_)) {
                    "Waiting for a confirmed video cue"
                } else {
                    view.status.label()
                },
            };
        }
        let _ = (recording, now);
        Media {
            status: if self.wants_video() && !self.is_hidden() {
                "Loading video…"
            } else {
                "Video unavailable for capture"
            },
            ..Default::default()
        }
    }

    pub(super) fn preview_action(
        &mut self,
        action: PreviewAction,
        score: &SyncScore<'_>,
        timeline: &Timeline,
        recording: &Recording,
        now: Instant,
    ) {
        self.editor.preview_message = match action {
            PreviewAction::Select { measure, tick } => {
                self.editor.selected_marker = None;
                self.editor
                    .select_written_tick(score, timeline, measure, tick);
                None
            }
            _ if recording.sync_settings().mode
                != fretforge::recording::quick::SyncMode::Advanced =>
            {
                Some("Use Advanced Sync to seek with the saved markers.")
            }
            action => self
                .seek_from_preview(action, score, timeline, recording, now)
                .err(),
        };
    }

    #[cfg(all(windows, feature = "webview2"))]
    fn seek_from_preview(
        &mut self,
        action: PreviewAction,
        score: &SyncScore<'_>,
        timeline: &Timeline,
        recording: &Recording,
        now: Instant,
    ) -> Result<(), &'static str> {
        use super::sync::preview_seek_target;
        let (written, phase, explicit) = match action {
            PreviewAction::Seek { measure, tick } => {
                self.editor.preview_scrub = None;
                self.editor
                    .select_written_tick(score, timeline, measure, tick);
                (tick, None, self.editor.selected_position(score))
            }
            PreviewAction::Scrub { tick, phase } => (tick, Some(phase), None),
            PreviewAction::Select { .. } => return Ok(()),
        };
        let released = if phase == Some(ScrubPhase::Release) {
            self.editor.preview_scrub.take()
        } else {
            None
        };
        let player = self
            .player
            .as_ref()
            .filter(|player| {
                !self.is_hidden()
                    && !self.is_pausing()
                    && video_id(recording) == Some(player.id.as_str())
            })
            .ok_or("Show the YouTube player to seek from the preview.")?;
        let view = player.host.view(now);
        let current = view
            .observation
            .filter(|obs| obs.fresh(now))
            .ok_or("Wait for a confirmed recording time.")?
            .position;
        let end = view
            .duration
            .ok_or("Wait for YouTube to report the recording duration.")?;
        if phase == Some(ScrubPhase::Start) {
            self.editor.preview_scrub = Some((current, ScrubRequests::default()));
        }
        let origin = released
            .as_ref()
            .or(self.editor.preview_scrub.as_ref())
            .map_or(current, |(origin, _)| *origin);
        let map = self
            .synchronization
            .advanced(score, timeline, recording)
            .map_err(|_| "Review the saved synchronization markers before seeking.")?;
        if map
            .recording_range()
            .is_some_and(|media| *media.end() > end.0 as f64)
        {
            return Err("A synchronization marker is past the recording duration.");
        }
        let Some((expanded, target)) = preview_seek_target(
            score,
            timeline,
            map,
            written,
            explicit,
            origin,
            phase.is_some(),
        ) else {
            return Err("This score position is outside synchronization coverage.");
        };
        if let Some(run) = &mut self.practice.run {
            run.manual_seek();
        }
        if phase == Some(ScrubPhase::Release) {
            if released.is_some() && !player.host.seek_preview(target.0, now) {
                return Err("YouTube is unable to finish the scrub. Try seeking again.");
            }
        } else if let Some(phase) = phase {
            if let Some((_, requests)) = &mut self.editor.preview_scrub
                && requests.allows(now, target, phase)
                && player.host.seek_preview(target.0, now)
            {
                requests.sent(now, target);
            }
        } else if player.host.seek_preview(target.0, now) {
            let appearances = score.occurrences(self.editor.measure);
            let index = score
                .order()
                .occurrences()
                .partition_point(|occ| occ.expanded_start <= expanded)
                .saturating_sub(1);
            self.editor.occurrence = appearances
                .iter()
                .position(|&occ| occ == index)
                .map(|pass| pass as u32);
        } else {
            return Err("YouTube is unable to seek now.");
        }
        Ok(())
    }

    #[cfg(not(all(windows, feature = "webview2")))]
    fn seek_from_preview(
        &mut self,
        action: PreviewAction,
        score: &SyncScore<'_>,
        timeline: &Timeline,
        _recording: &Recording,
        _now: Instant,
    ) -> Result<(), &'static str> {
        match action {
            PreviewAction::Seek { measure, tick } => self
                .editor
                .select_written_tick(score, timeline, measure, tick),
            PreviewAction::Scrub { tick, phase } => {
                let _ = (tick, phase);
            }
            _ => {}
        }
        Err("Embedded video is unavailable in this build.")
    }
}

impl Editor {
    pub(super) fn viewport_selection(
        &mut self,
        score: &SyncScore<'_>,
        timeline: &Timeline,
    ) -> (Option<Tick>, bool) {
        let written = if self.score_end {
            score
                .terminal_position()
                .and_then(|pos| score.resolve(pos).ok())
                .map(|pos| pos.written_tick)
        } else {
            timeline
                .starts()
                .get(self.measure as usize)
                .map(|start| start + Tick::from(self.offset))
        };
        (written, std::mem::take(&mut self.reveal))
    }

    fn select_written_tick(
        &mut self,
        score: &SyncScore<'_>,
        timeline: &Timeline,
        measure: usize,
        tick: Tick,
    ) {
        let offset = (tick - timeline.starts()[measure]) as u32;
        let measure = measure as u32;
        if let Some(end) = score.terminal_position()
            && end.measure == measure
            && end.offset_ticks == offset
        {
            self.score_end = true;
            return;
        }
        if score.occurrences(measure).len() == 1 {
            self.occurrence = Some(0);
        } else if measure != self.measure || self.score_end {
            self.occurrence = None;
        }
        self.measure = measure;
        self.offset = offset;
        self.score_end = false;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        score: &SyncScore<'_>,
        recording: &mut Recording,
        media: Media,
    ) -> Action {
        let mut action = Action::default();
        let count = recording.sync_markers.len();
        let pending = recording.markers.len();
        let outside_duration = media.duration.is_some_and(|end| {
            recording
                .sync_markers
                .last()
                .is_some_and(|marker| marker.timestamp > end)
        });
        let stale = recording
            .sync_markers
            .iter()
            .any(|marker| score.stale(marker));
        let status = match (count, pending) {
            _ if stale => {
                "Invalid synchronization. Review the markers after the score structure changed."
            }
            (0, 0) => "No sync markers.",
            (0, _) => "Incomplete. Review the imported markers.",
            (1, 0) => "Incomplete. Add another marker at a different score position.",
            (_, 0) if outside_duration => {
                "Incomplete. Adjust the marker beyond the current video duration."
            }
            (_, 0) => "Valid marker configuration.",
            (_, _) => "Review pending for imported markers.",
        };
        self.draft(ui, score, recording, &media, &mut action);
        let coverage = (count >= 2 && !stale && !outside_duration).then(|| {
            let first = &recording.sync_markers[0];
            let last = &recording.sync_markers[count - 1];
            let full = score
                .resolve(first.position)
                .is_ok_and(|pos| pos.expanded_tick == 0)
                && score.terminal_position() == Some(last.position);
            (
                if full {
                    "Full score coverage"
                } else {
                    "Partial score coverage"
                },
                format!(
                    "Video {} to {}",
                    time_label(first.timestamp),
                    time_label(last.timestamp)
                ),
            )
        });
        let title = format!("Saved markers · {count}");
        let badge = coverage.as_ref().map_or("", |(badge, _)| badge);
        design::section(ui, Mark::None, &title, badge, |ui| {
            self.marker_table(ui, score, recording, &media, &mut action);
            ui.small(status);
            if let Some((_, span)) = &coverage {
                ui.small(span);
            }
            self.clear_markers(ui, recording, &mut action);
        });
        self.imported_markers(ui, score, recording, &mut action);
        action
    }

    /// The marker being added, edited or confirmed.
    fn draft(
        &mut self,
        ui: &mut Ui,
        score: &SyncScore<'_>,
        recording: &mut Recording,
        media: &Media,
        action: &mut Action,
    ) {
        let place = if self.score_end {
            "End of expanded score".to_owned()
        } else {
            score.song.measures.get(self.measure as usize).map_or_else(
                || "Select a score position".to_owned(),
                |bar| {
                    format!(
                        "Measure {} · Beat {}",
                        self.measure + 1,
                        self.offset / bar.meter.beat_ticks().unwrap_or(1) + 1
                    )
                },
            )
        };
        let (title, label) = match self.editing {
            Editing::New => ("New marker", "Add marker"),
            Editing::Marker(_) => ("Edit marker", "Save marker changes"),
            Editing::Legacy(_) => ("Imported marker", "Confirm imported marker"),
        };
        design::section(ui, Mark::None, title, "", |ui| {
            design::fact(ui, "Score position", &place);
            self.occurrence_field(ui, score);
            let time = match (media.capture, media.parked_cue) {
                (Some(time), _) => time_label(time),
                (_, Some(time)) => format!("Parked at {}", time_label(time)),
                _ => media.status.to_owned(),
            };
            if self.time.is_empty() {
                design::fact(ui, "Video time", &time);
            } else {
                design::fact(ui, "Entered video time", &self.time);
            }
            let ready = self.selected_position(score).is_some()
                && (!self.time.is_empty() || media.capture.is_some());
            let drafting = !matches!(self.editing, Editing::New) || !self.time.is_empty();
            let width = design::share(ui, if drafting { 2 } else { 1 });
            ui.horizontal(|ui| {
                if drafting && design::wide_button(ui, "Cancel edit", width).clicked() {
                    self.finish_edit();
                }
                if ui.add_enabled_ui(ready, |ui| {
                    design::action_sized(ui, label, design::Action::Primary, width)
                }).inner.on_disabled_hover_text(
                    "Select a score position and wait for a confirmed video cue, or enter a precise time.",
                ).clicked() {
                    let timestamp = self.draft_timestamp(media);
                    self.save(score, recording, media.duration, timestamp, action);
                }
            });
            egui::CollapsingHeader::new("Precise marker details")
                .open(std::mem::take(&mut self.open_precise).then_some(true))
                .show(ui, |ui| {
                    self.position_entry(ui, score);
                    self.time_fields(ui, media, action);
                    let label = ui.label("Description (optional)");
                    ui.add(
                        design::text_field(&mut self.description)
                            .char_limit(512)
                            .desired_width(f32::INFINITY),
                    )
                    .labelled_by(label.id);
                });
            if let Some(message) = &self.message {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
        });
    }

    fn clear_markers(&mut self, ui: &mut Ui, recording: &mut Recording, action: &mut Action) {
        let any = !recording.sync_markers.is_empty() || !recording.markers.is_empty();
        if self.confirming_clear {
            ui.label("Remove all markers for this recording?");
            match design::button_row(ui, &["Keep markers", "Clear all markers"]) {
                Some(1) => {
                    recording.sync_markers.clear();
                    recording.markers.clear();
                    action.changed = any;
                    self.confirming_clear = false;
                    self.finish_edit();
                }
                Some(_) => self.confirming_clear = false,
                None => {}
            }
        } else if any && design::button_row(ui, &["Clear markers…"]).is_some() {
            self.confirming_clear = true;
        }
    }

    fn finish_edit(&mut self) {
        self.editing = Editing::New;
        self.message = None;
        self.description.clear();
        self.time.clear();
    }

    fn draft_timestamp(&self, media: &Media) -> Option<Milliseconds> {
        if self.time.is_empty() {
            media.capture
        } else {
            parse_time(&self.time)
        }
    }

    pub(super) fn position_fields(&mut self, ui: &mut Ui, score: &SyncScore<'_>) {
        self.position_entry(ui, score);
        self.occurrence_field(ui, score);
    }

    fn position_entry(&mut self, ui: &mut Ui, score: &SyncScore<'_>) {
        if let Some(end) = score.terminal_position() {
            design::switch_row(
                ui,
                &mut self.score_end,
                "End of expanded score",
                "Place the anchor at the final playback barline, including repeats.",
            );
            if self.score_end {
                return;
            }
            self.measure = self.measure.min(score.song.measures.len() as u32 - 1);
            if self.measure == end.measure && self.offset == end.offset_ticks {
                self.offset -= 1;
            }
        }
        let width = design::share(ui, 3);
        let field = |ui: &mut Ui, name: &str, value: &mut u32, range| {
            ui.allocate_ui_with_layout(
                egui::vec2(width, 0.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    let label = ui.small(name);
                    ui.add_sized(
                        [width, design::spacing::CONTROL],
                        DragValue::new(value).range(range),
                    )
                    .labelled_by(label.id)
                },
            )
            .inner
        };
        ui.horizontal_top(|ui| {
            let mut number = self.measure + 1;
            let last = score.song.measures.len() as u32;
            if field(ui, "Measure", &mut number, 1..=last).changed() {
                self.measure = number - 1;
                self.offset = 0;
                self.occurrence = None;
            }
            let bar = &score.song.measures[self.measure as usize];
            let beat_ticks = bar.meter.beat_ticks().unwrap_or(1);
            let last_tick = bar.duration_ticks().unwrap_or(1) - 1;
            let mut beat = self.offset / beat_ticks + 1;
            let mut within = self.offset % beat_ticks;
            if field(ui, "Beat", &mut beat, 1..=last_tick / beat_ticks + 1).changed() {
                within = 0;
            }
            let beat_start = (beat - 1) * beat_ticks;
            let ticks = last_tick.saturating_sub(beat_start).min(beat_ticks - 1);
            field(ui, "Ticks into beat", &mut within, 0..=ticks).on_hover_text(
                "Use zero for the start of the beat. There are 480 ticks per quarter note.",
            );
            self.offset = beat_start + within;
        });
    }

    fn occurrence_field(&mut self, ui: &mut Ui, score: &SyncScore<'_>) {
        if self.score_end {
            return;
        }
        let occurrences = score.occurrences(self.measure).len();
        match occurrences {
            0 => {
                ui.small("This measure is skipped in playback.");
            }
            1 => {
                self.occurrence = Some(0);
            }
            _ => {
                let mut number = self.occurrence.map_or(0, |index| index + 1);
                occurrence_entry(ui, "Repeat occurrence", &mut number, occurrences);
                self.occurrence = number.checked_sub(1);
            }
        }
    }

    fn time_fields(&mut self, ui: &mut Ui, media: &Media, action: &mut Action) {
        design::field_row(ui, "Video time (m:ss.mmm)", |ui| {
            ui.add(
                design::text_field(&mut self.time)
                    .desired_width(110.0)
                    .char_limit(24),
            )
        });
        let entered = parse_time(&self.time);
        let half = design::share(ui, 2);
        let button = |ui: &mut Ui, enabled: bool, label: &str| {
            ui.add_enabled_ui(enabled, |ui| design::wide_button(ui, label, half))
                .inner
        };
        ui.horizontal(|ui| {
            for (caption, adjust) in [("−0.100 s", -100), ("+0.100 s", 100)] {
                if button(ui, entered.is_some(), caption)
                    .on_hover_text("Adjust the entered time by 100 milliseconds.")
                    .clicked()
                    && let Some(time) = entered
                {
                    let target = time.0.saturating_add_signed(adjust);
                    self.time = time_label(Milliseconds(
                        media.duration.map_or(target, |end| target.min(end.0)),
                    ));
                }
            }
        });
        ui.horizontal(|ui| {
            if button(ui, media.capture.is_some(), "Capture video time")
                .on_disabled_hover_text(
                    "Load the selected video and wait for a confirmed player position.",
                )
                .clicked()
                && let Some(time) = media.capture
            {
                self.time = time_label(time);
                self.message = None;
            }
            let reachable = media.can_seek
                && entered.is_some_and(|time| media.duration.is_some_and(|end| time <= end));
            if button(ui, reachable, "Seek to entered time").clicked() {
                action.seek_video = entered;
            }
        });
    }

    fn save(
        &mut self,
        score: &SyncScore<'_>,
        recording: &mut Recording,
        duration: Option<Milliseconds>,
        timestamp: Option<Milliseconds>,
        action: &mut Action,
    ) {
        let Some(timestamp) = timestamp else {
            self.message = Some("Enter a nonnegative video time such as 1:05.250.".into());
            return;
        };
        let Some(position) = self.selected_position(score) else {
            self.message = Some("Choose a playback occurrence for this measure.".into());
            return;
        };
        let id = match self.editing {
            Editing::Marker(id) => id,
            _ => Uuid::new_v4(),
        };
        let marker = SyncMarker {
            id,
            position,
            timestamp,
            score_structure: None,
            description: self.description.trim().into(),
        };
        match recording.set_sync_marker(score, marker, duration) {
            Ok(()) => {
                if let Editing::Legacy(index) = self.editing {
                    recording.markers.remove(index);
                }
                self.finish_edit();
                self.selected_marker = Some(id);
                action.changed = true;
            }
            Err(error) => self.message = Some(error.to_string()),
        }
    }

    pub(super) fn selected_position(&self, score: &SyncScore<'_>) -> Option<SyncPosition> {
        if self.score_end {
            score.terminal_position()
        } else {
            self.occurrence.map(|occurrence| SyncPosition {
                measure: self.measure,
                offset_ticks: self.offset,
                occurrence,
            })
        }
    }

    fn select_marker(&mut self, score: &SyncScore<'_>, marker: &SyncMarker) {
        self.fill(score, marker, Editing::New);
        self.finish_edit();
        self.reveal = !score.stale(marker);
        self.confirming_remove = None;
    }

    fn remove_marker(&mut self, recording: &mut Recording, id: Uuid) -> bool {
        self.confirming_remove = None;
        if self.selected_marker == Some(id) {
            self.selected_marker = None;
        }
        if matches!(self.editing, Editing::Marker(edit) if edit == id) {
            self.finish_edit();
        }
        recording.remove_sync_marker(id)
    }

    fn fill(&mut self, score: &SyncScore<'_>, marker: &SyncMarker, mode: Editing) {
        self.selected_marker = Some(marker.id);
        self.editing = mode;
        self.measure = marker.position.measure;
        self.offset = marker.position.offset_ticks;
        self.score_end = score.terminal_position() == Some(marker.position) && !score.stale(marker);
        self.occurrence = (!score.stale(marker)).then_some(marker.position.occurrence);
        self.time = time_label(marker.timestamp);
        self.description.clone_from(&marker.description);
        self.message = None;
    }

    fn marker_table(
        &mut self,
        ui: &mut Ui,
        score: &SyncScore<'_>,
        recording: &mut Recording,
        media: &Media,
        action: &mut Action,
    ) {
        if !recording.sync_markers.is_empty() {
            let row_height = design::spacing::CONTROL;
            ScrollArea::vertical()
                .id_salt("sync_marker_table")
                .max_height(175.0)
                .auto_shrink([false, true])
                .show_rows(ui, row_height, recording.sync_markers.len(), |ui, rows| {
                    for index in rows {
                        let marker = &recording.sync_markers[index];
                        let position = (!score.stale(marker))
                            .then(|| score.resolve(marker.position).ok())
                            .flatten();
                        let place = position.map_or_else(
                            || format!("M{} · Review needed", marker.position.measure + 1),
                            |pos| {
                                if score.terminal_position() == Some(marker.position) {
                                    "End of score".into()
                                } else {
                                    let pass =
                                        if score.occurrences(marker.position.measure).len() > 1 {
                                            format!(" · Pass {}", marker.position.occurrence + 1)
                                        } else {
                                            String::new()
                                        };
                                    format!(
                                        "M{} beat {}{pass}",
                                        marker.position.measure + 1,
                                        pos.beat + 1
                                    )
                                }
                            },
                        );
                        let time = time_label(marker.timestamp);
                        let title = if marker.description.is_empty() {
                            place
                        } else {
                            format!("{place} · {}", marker.description)
                        };
                        let name = format!("{title} · {time}");
                        if design::list_row(
                            ui,
                            self.selected_marker == Some(marker.id),
                            &title,
                            &time,
                            &name,
                        )
                        .on_hover_text(&name)
                        .clicked()
                        {
                            self.select_marker(score, marker);
                            action.focus_score = true;
                        }
                    }
                });
        }
        if let Some(marker) = self
            .selected_marker
            .and_then(|id| recording.sync_markers.iter().find(|m| m.id == id))
        {
            let id = marker.id;
            let valid = !score.stale(marker) && score.resolve(marker.position).is_ok();
            let width = design::share(ui, 3);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled_ui(valid, |ui| design::wide_button(ui, "Jump to", width))
                    .inner
                    .on_hover_text("Jump to this marker")
                    .clicked()
                {
                    self.select_marker(score, marker);
                    action.focus_score = true;
                    if media.can_seek && media.duration.is_some_and(|end| marker.timestamp <= end) {
                        action.seek_video = Some(marker.timestamp);
                    }
                }
                if design::wide_button(ui, "Edit", width)
                    .on_hover_text("Edit this marker")
                    .clicked()
                {
                    self.fill(score, marker, Editing::Marker(id));
                    self.reveal = !score.stale(marker);
                    self.open_precise = true;
                    action.focus_score = true;
                    ui.ctx().request_repaint();
                }
                if design::wide_button(ui, "Remove", width)
                    .on_hover_text("Remove this marker")
                    .clicked()
                {
                    self.confirming_remove = Some(id);
                }
            });
        }
        if let Some(id) = self.confirming_remove {
            ui.label("Remove this marker?");
            match design::button_row(ui, &["Keep marker", "Confirm removal"]) {
                Some(1) => action.changed |= self.remove_marker(recording, id),
                Some(_) => self.confirming_remove = None,
                None => {}
            }
        }
    }

    fn imported_markers(
        &mut self,
        ui: &mut Ui,
        score: &SyncScore<'_>,
        recording: &mut Recording,
        action: &mut Action,
    ) {
        if recording.markers.is_empty() {
            return;
        }
        let mut remove = None;
        let title = format!("Imported markers for review · {}", recording.markers.len());
        design::group(ui, "", |ui| {
            egui::CollapsingHeader::new(title)
                .id_salt("imported_markers")
                .show(ui, |ui| {
                    ui.small("These markers have no confirmed repeat occurrence. Review to use one as an anchor.");
                    ScrollArea::vertical()
                        .id_salt("legacy_sync_markers")
                        .max_height(180.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (index, marker) in recording.markers.iter().enumerate() {
                                let place = match marker.position {
                                    MusicalPosition::Measure { measure } => {
                                        format!("Measure {}", measure + 1)
                                    }
                                    MusicalPosition::Beat { measure, beat } => {
                                        format!("Measure {}, beat {}", measure + 1, beat + 1)
                                    }
                                    MusicalPosition::Note { note_id } => format!("Note {note_id}"),
                                };
                                design::fact(ui, &place, &time_label(marker.timestamp));
                                let choice = ui
                                    .push_id(index, |ui| {
                                        design::button_row(ui, &["Remove imported marker", "Review"])
                                    })
                                    .inner;
                                match choice {
                                    Some(0) => remove = Some(index),
                                    Some(_) => match score.review_position(marker) {
                                        Ok((measure, offset, occurrence)) => {
                                            self.editing = Editing::Legacy(index);
                                            self.measure = measure;
                                            self.offset = offset;
                                            self.score_end = false;
                                            self.occurrence = occurrence;
                                            self.time = time_label(marker.timestamp);
                                            self.description.clear();
                                            self.message = None;
                                        }
                                        Err(error) => self.message = Some(error.to_string()),
                                    },
                                    None => {}
                                }
                            }
                        });
                });
        });
        if let Some(index) = remove {
            recording.markers.remove(index);
            action.changed = true;
            if matches!(self.editing, Editing::Legacy(_)) {
                self.finish_edit();
            }
        }
    }
}

/// A repeat pass counted from one, where zero means it has not been chosen yet.
pub(super) fn occurrence_entry(ui: &mut Ui, label: &str, number: &mut u32, count: usize) {
    design::field_row(ui, label, |ui| {
        ui.label(format!("of {count}"));
        ui.add(
            DragValue::new(number)
                .range(0..=count as u32)
                .custom_formatter(|value, _| {
                    if value == 0.0 {
                        "Choose".into()
                    } else {
                        format!("{value:.0}")
                    }
                }),
        )
        .on_hover_text("Choose which appearance of this measure to mark. Click to type a number.")
    });
}

pub(super) fn time_label(time: Milliseconds) -> String {
    let seconds = time.0 / 1000;
    format!("{}:{:02}.{:03}", seconds / 60, seconds % 60, time.0 % 1000)
}

fn parse_time(value: &str) -> Option<Milliseconds> {
    let value = value.trim();
    let (minutes, body) = value.split_once(':').unwrap_or(("0", value));
    let (seconds, fraction) = body.split_once('.').unwrap_or((body, "0"));
    let parse = |digits: &str| {
        (!digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| digits.parse::<u64>().ok())
            .flatten()
    };
    let minutes = parse(minutes)?;
    let seconds = parse(seconds)?;
    if fraction.len() > 3 || value.contains(':') && seconds >= 60 {
        return None;
    }
    let fraction_ms = parse(fraction)? * 10_u64.pow(3 - fraction.len() as u32);
    let whole_ms = minutes
        .checked_mul(60)?
        .checked_add(seconds)?
        .checked_mul(1000)?;
    whole_ms.checked_add(fraction_ms).map(Milliseconds)
}

impl Editor {
    pub(super) fn park(&mut self) {
        self.reveal = false;
        self.preview_message = None;
        self.confirming_remove = None;
        self.confirming_clear = false;
        #[cfg(all(windows, feature = "webview2"))]
        {
            self.preview_scrub = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fretforge::{
        audio::repeats::PlaybackMap,
        music::Song,
        project::Project,
        recording::clock::{Clock, PlaybackState},
    };

    #[test]
    fn pending_cue_is_unavailable_to_marker_capture_but_exact_entry_still_works() {
        let now = Instant::now();
        let mut clock = Clock::default();
        clock.observe(Milliseconds(2_000), 1000, PlaybackState::Paused, now, false);
        let held = Media {
            capture: clock.latest().unwrap().capture_time(now, true),
            ..Default::default()
        };
        let mut editor = Editor::default();
        assert_eq!(editor.draft_timestamp(&held), None);
        editor.time = "0:08.123".into();
        assert_eq!(editor.draft_timestamp(&held), Some(Milliseconds(8123)));
        editor.time.clear();
        clock.observe(Milliseconds(8_000), 1000, PlaybackState::Paused, now, true);
        let settled = Media {
            capture: clock.latest().unwrap().capture_time(now, false),
            ..Default::default()
        };
        assert_eq!(editor.draft_timestamp(&settled), Some(Milliseconds(8000)));
    }

    #[test]
    fn offline_marker_edits_keep_repeat_order_and_id_across_reopen() {
        let mut song = Song::blank();
        song.measures = vec![song.measures[0].clone(); 3];
        song.measures[0].repeat_start = true;
        song.measures[1].repeat_end = Some(2);
        let timeline = Timeline::new(&song);
        let order = PlaybackMap::expanded(&song, &timeline).unwrap();
        let score = SyncScore::new(&song, &order);
        let mut recording = Recording::youtube("Test".into(), "M7lc1UVf-VE").unwrap();
        let mut editor = Editor {
            occurrence: Some(1),
            time: "0:06.000".into(),
            ..Default::default()
        };
        let mut action = Action::default();
        let timestamp = editor.draft_timestamp(&Media::default());
        editor.save(&score, &mut recording, None, timestamp, &mut action);
        assert!(action.changed);
        let second = recording.sync_markers[0].clone();

        editor.occurrence = Some(0);
        editor.save(
            &score,
            &mut recording,
            None,
            Some(Milliseconds(1000)),
            &mut action,
        );
        assert_eq!(recording.sync_markers[0].position.occurrence, 0);
        assert_eq!(recording.sync_markers[1], second);
        editor.select_marker(&score, &second);
        assert!(matches!(editor.editing, Editing::New));
        assert_eq!(editor.selected_marker, Some(second.id));
        action.changed = false;
        editor.save(
            &score,
            &mut recording,
            None,
            Some(Milliseconds(6010)),
            &mut action,
        );
        assert!(!action.changed);
        assert_eq!(recording.sync_markers[1], second);

        editor.fill(&score, &second, Editing::Marker(second.id));
        editor.save(
            &score,
            &mut recording,
            None,
            Some(Milliseconds(500)),
            &mut action,
        );
        assert!(!action.changed);
        editor.save(
            &score,
            &mut recording,
            None,
            Some(Milliseconds(6250)),
            &mut action,
        );
        assert!(action.changed);
        assert_eq!(recording.sync_markers[1].id, second.id);
        assert_eq!(recording.sync_markers[1].timestamp, Milliseconds(6250));
        assert_eq!(
            recording.sync_settings().mode,
            fretforge::recording::quick::SyncMode::Quick
        );
        let mut project = Project::new(song);
        project.recordings.push(recording.clone());
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("markers.ffsong");
        project.save_new(&path).unwrap();
        assert_eq!(
            Project::load(&path).unwrap().recordings,
            [recording.clone()]
        );
        assert!(editor.remove_marker(&mut recording, second.id));
        assert_eq!(recording.sync_markers.len(), 1);
    }

    #[test]
    fn timestamps_keep_millisecond_precision_and_reject_invalid_text() {
        for (text, milliseconds) in [("0", 0), ("12.1", 12100), ("01:05.023", 65023)] {
            assert_eq!(parse_time(text), Some(Milliseconds(milliseconds)));
            assert_eq!(
                parse_time(&time_label(Milliseconds(milliseconds))),
                Some(Milliseconds(milliseconds))
            );
        }
        for text in [
            "",
            "-0.1",
            "0:60",
            "0.0001",
            "1:",
            "1.",
            "1:00.1.1",
            "18446744073709551615",
        ] {
            assert!(parse_time(text).is_none(), "{text}");
        }
    }
}
#[test]
fn idle_player_cleanup_keeps_offline_marker_confirmations() {
    let mut panel = Panel::default();
    let selected = Uuid::new_v4();
    panel.editor.confirming_remove = Some(selected);
    panel.editor.confirming_clear = true;
    panel.close();
    assert_eq!(panel.editor.confirming_remove, Some(selected));
    assert!(panel.editor.confirming_clear);

    panel.requested = Some("M7lc1UVf-VE".into());
    panel.close();
    assert!(panel.editor.confirming_remove.is_none());
    assert!(!panel.editor.confirming_clear);
}
