//! Manual editing of recording anchors. Selection and draft edits stay outside the project.
use std::time::Instant;

use super::Panel;
#[cfg(all(windows, feature = "webview2"))]
use super::{
    bridge::{Command, Status},
    video_id,
};
#[cfg(all(windows, feature = "webview2"))]
use fretforge::recording::clock::PlaybackState;

#[cfg(any(test, all(windows, feature = "webview2")))]
use super::super::tab::ScrubPhase;
use super::super::tab::{PreviewAction, SyncPreview};
use eframe::egui::{self, Button, DragValue, Grid, ScrollArea, TextEdit, Ui};
use fretforge::recording::{
    Milliseconds, MusicalPosition, Recording,
    sync::{ResolvedPosition, SyncMarker, SyncPosition, SyncScore},
};
use fretforge::{music::Tick, transport::Timeline};
use uuid::Uuid;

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
    preview: SyncPreview,
    preview_message: Option<&'static str>,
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
    pub duration: Option<Milliseconds>,
    pub can_seek: bool,
}

#[derive(Default)]
pub(super) struct Action {
    pub changed: bool,
    pub seek_video: Option<Milliseconds>,
    pub jump_score: Option<ResolvedPosition>,
}

impl Panel {
    pub(super) fn edit_markers(
        &mut self,
        ui: &mut Ui,
        score: &SyncScore<'_>,
        timeline: &Timeline,
        recording: &mut Recording,
        now: Instant,
        generation: u64,
    ) -> Action {
        #[cfg(all(windows, feature = "webview2"))]
        let media = self
            .player
            .as_ref()
            .filter(|player| video_id(recording) == Some(player.id.as_str()))
            .map_or_else(Media::default, |player| {
                let view = player.host.view(now);
                let observation = view.observation.filter(|_| {
                    matches!(view.status, Status::Playback(_))
                        && !self.is_hidden()
                        && !self.is_pausing()
                });
                Media {
                    capture: observation.and_then(|sample| sample.capture_time(now, view.pending)),
                    duration: view.duration,
                    can_seek: !view.pending
                        && observation.is_some_and(|sample| {
                            sample.fresh(now) && sample.state != PlaybackState::Buffering
                        }),
                }
            });
        #[cfg(not(all(windows, feature = "webview2")))]
        let media = {
            let _ = now;
            Media::default()
        };
        ui.collapsing("Tablature preview", |ui| {
            let projection = self.project_recording(recording, generation, score, timeline, now);
            projection.show(ui);
            if projection.playing {
                ui.ctx().request_repaint();
            }
            self.editor.preview.recording_playhead(
                projection.position,
                projection.playing,
                projection.jump,
            );
            let selection = self
                .editor
                .selected_position(score)
                .and_then(|position| {
                    score
                        .resolve(position)
                        .ok()
                        .map(|resolved| (position.measure as usize, resolved.written_tick))
                })
                .or_else(|| {
                    let measure = self.editor.measure as usize;
                    timeline
                        .starts()
                        .get(measure)
                        .map(|&start| (measure, start + Tick::from(self.editor.offset)))
                });
            let preview_action = self.editor.preview.show(
                ui,
                score,
                timeline,
                &recording.sync_markers,
                selection,
                generation,
            );
            #[cfg(all(windows, feature = "webview2"))]
            {
                let (position, scroll) = self.editor.preview.traced_cursor();
                self.trace_frame(&projection, position, scroll);
            }
            if let Some(action) = preview_action {
                self.editor.preview_message = None;
                match action {
                    PreviewAction::Select { measure, tick } => self
                        .editor
                        .select_written_tick(score, timeline, measure, tick),
                    action => {
                        if let Err(message) =
                            self.seek_from_preview(action, score, timeline, recording, now)
                        {
                            self.editor.preview_message = Some(message);
                        }
                    }
                }
            }
            if let Some(message) = self.editor.preview_message {
                ui.small(message);
            }
            if let Some(position) = self.editor.selected_position(score)
                && let Some(marker) = recording
                    .sync_markers
                    .iter()
                    .find(|marker| marker.position == position && !score.stale(marker))
                && ui.button("Edit marker at selected position").clicked()
            {
                self.editor.fill(score, marker, Editing::Marker(marker.id));
            }
        });
        let action = self.editor.show(ui, score, recording, media);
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
    pub(super) fn selected_track(&self) -> usize {
        self.preview.selected_track()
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
        if measure != self.measure || self.score_end {
            self.occurrence = (score.occurrences(measure).len() == 1).then_some(0);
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
        ui.separator();
        ui.strong("Synchronization markers");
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
        ui.label(status);
        if count >= 2 && !stale && !outside_duration {
            let first = &recording.sync_markers[0];
            let last = &recording.sync_markers[count - 1];
            let full = score
                .resolve(first.position)
                .is_ok_and(|pos| pos.expanded_tick == 0)
                && score.terminal_position() == Some(last.position);
            let coverage = if full {
                "Full score coverage"
            } else {
                "Partial score coverage"
            };
            ui.small(format!(
                "{coverage} · Video {} to {}",
                time_label(first.timestamp),
                time_label(last.timestamp)
            ));
        }
        if outside_duration {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "A saved marker is past the current video duration.",
            );
        }
        self.position_fields(ui, score);
        self.time_fields(ui, &media, &mut action);
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("Description (optional)");
            ui.add(TextEdit::singleline(&mut self.description).char_limit(512))
                .labelled_by(label.id);
            let label = match self.editing {
                Editing::New => "Add sync marker",
                Editing::Marker(_) => "Save marker changes",
                Editing::Legacy(_) => "Confirm imported marker",
            };
            if ui.button(label).clicked() {
                self.save(score, recording, media.duration, &mut action);
            }
            if !matches!(self.editing, Editing::New) && ui.button("Cancel edit").clicked() {
                self.finish_edit();
            }
        });
        if let Some(message) = &self.message {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        self.marker_table(ui, score, recording, &media, &mut action);
        if self.confirming_clear {
            ui.horizontal_wrapped(|ui| {
                ui.label("Remove all markers for this recording?");
                if ui.button("Clear all markers").clicked() {
                    recording.sync_markers.clear();
                    recording.markers.clear();
                    action.changed = count > 0 || pending > 0;
                    self.confirming_clear = false;
                    self.finish_edit();
                }
                if ui.button("Keep markers").clicked() {
                    self.confirming_clear = false;
                }
            });
        } else if count + pending > 0 && ui.button("Clear markers…").clicked() {
            self.confirming_clear = true;
        }
        action
    }

    fn finish_edit(&mut self) {
        self.editing = Editing::New;
        self.message = None;
        self.description.clear();
    }

    pub(super) fn position_fields(&mut self, ui: &mut Ui, score: &SyncScore<'_>) {
        ui.strong("Select score position");
        if let Some(end) = score.terminal_position() {
            ui.checkbox(&mut self.score_end, "End of expanded score")
                .on_hover_text(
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
        ui.horizontal_wrapped(|ui| {
            let mut number = self.measure + 1;
            let label = ui.label("Measure");
            if ui
                .add(DragValue::new(&mut number).range(1..=score.song.measures.len() as u32))
                .labelled_by(label.id)
                .changed()
            {
                self.measure = number - 1;
                self.offset = 0;
                self.occurrence = None;
            }
            let bar = &score.song.measures[self.measure as usize];
            let beat_ticks = bar.meter.beat_ticks().unwrap_or(1);
            let last_tick = bar.duration_ticks().unwrap_or(1) - 1;
            let mut beat = self.offset / beat_ticks + 1;
            let mut within = self.offset % beat_ticks;
            let label = ui.label("Beat");
            if ui
                .add(DragValue::new(&mut beat).range(1..=last_tick / beat_ticks + 1))
                .labelled_by(label.id)
                .changed()
            {
                within = 0;
            }
            let beat_start = (beat - 1) * beat_ticks;
            let label = ui.label("Ticks into beat");
            ui.add(
                DragValue::new(&mut within)
                    .range(0..=last_tick.saturating_sub(beat_start).min(beat_ticks - 1)),
            )
            .labelled_by(label.id)
            .on_hover_text(
                "Use zero for the start of the beat. There are 480 ticks per quarter note.",
            );
            self.offset = beat_start + within;
            let occurrences = score.occurrences(self.measure).len();
            match occurrences {
                0 => {
                    ui.label("This measure is skipped in playback.");
                }
                1 => {
                    self.occurrence = Some(0);
                }
                _ => {
                    let mut number = self.occurrence.map_or(0, |index| index + 1);
                    let label = ui.label("Repeat occurrence");
                    ui.add(
                        DragValue::new(&mut number)
                            .range(0..=occurrences as u32)
                            .custom_formatter(|number, _| {
                                if number == 0.0 {
                                    "Choose".into()
                                } else {
                                    format!("{number:.0}")
                                }
                            }),
                    )
                    .labelled_by(label.id)
                    .on_hover_text(
                        "Choose which appearance of this measure to mark. Click to type a number.",
                    );
                    ui.label(format!("of {occurrences}"));
                    self.occurrence = number.checked_sub(1);
                }
            }
        });
    }

    fn time_fields(&mut self, ui: &mut Ui, media: &Media, action: &mut Action) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(media.capture.is_some(), Button::new("Capture video time"))
                .on_disabled_hover_text(
                    "Load the selected video and wait for a confirmed player position.",
                )
                .clicked()
                && let Some(time) = media.capture
            {
                self.time = time_label(time);
                self.message = None;
            }
            let label = ui.label("Video time (m:ss.mmm)");
            ui.add(
                TextEdit::singleline(&mut self.time)
                    .desired_width(100.0)
                    .char_limit(24),
            )
            .labelled_by(label.id);
            let entered = parse_time(&self.time);
            for (caption, adjust) in [("−0.100 s", -100), ("+0.100 s", 100)] {
                if ui
                    .add_enabled(entered.is_some(), Button::new(caption))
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
            if ui
                .add_enabled(
                    media.can_seek
                        && entered
                            .is_some_and(|time| media.duration.is_some_and(|end| time <= end)),
                    Button::new("Seek to entered time"),
                )
                .clicked()
            {
                action.seek_video = entered;
            }
        });
    }

    fn save(
        &mut self,
        score: &SyncScore<'_>,
        recording: &mut Recording,
        duration: Option<Milliseconds>,
        action: &mut Action,
    ) {
        let Some(timestamp) = parse_time(&self.time) else {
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

    fn fill(&mut self, score: &SyncScore<'_>, marker: &SyncMarker, mode: Editing) {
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
        let mut remove = None;
        if !recording.sync_markers.is_empty() {
            let row_height = ui.spacing().interact_size.y;
            ScrollArea::both().id_salt("sync_marker_table").max_height(220.0)
                .show_rows(ui, row_height, recording.sync_markers.len() + 1, |ui, rows| {
                    Grid::new("sync_marker_grid").num_columns(7).striped(true).show(ui, |ui| {
                        for row in rows {
                            if row == 0 {
                                for text in ["Measure", "Beat", "Occurrence", "Video time", "Description", "", ""] {
                                    ui.strong(text);
                                }
                                ui.end_row();
                                continue;
                            }
                            let marker = &recording.sync_markers[row - 1];
                            let position = (!score.stale(marker)).then(|| score.resolve(marker.position).ok()).flatten();
                            ui.label(marker.position.measure.saturating_add(1).to_string());
                            let beat = position.map_or_else(|| "Review needed".into(), |pos| {
                                if score.terminal_position() == Some(marker.position) {
                                    return "End of score".into();
                                }
                                let meter = score.song.measures[marker.position.measure as usize].meter;
                                let ticks = marker.position.offset_ticks % meter.beat_ticks().unwrap_or(1);
                                if ticks == 0 { (pos.beat + 1).to_string() } else { format!("{} + {ticks} ticks", pos.beat + 1) }
                            });
                            ui.label(beat);
                            ui.label(occurrence_label(marker.position.occurrence, score.occurrences(marker.position.measure).len()));
                            ui.label(time_label(marker.timestamp));
                            ui.add(egui::Label::new(&marker.description).truncate()).on_hover_text(&marker.description);
                            if ui.add_enabled(position.is_some(), Button::new("Jump to marker").small()).clicked()
                                && let Some(position) = position {
                                self.fill(score, marker, Editing::Marker(marker.id));
                                action.jump_score = Some(position);
                                if media.can_seek && media.duration.is_some_and(|end| marker.timestamp <= end) {
                                    action.seek_video = Some(marker.timestamp);
                                } else {
                                    self.message = Some("Score position selected. Load the recording and wait for a confirmed position to seek the video.".into());
                                }
                            }
                            ui.horizontal(|ui| {
                                if ui.small_button("Edit").clicked() {
                                    self.fill(score, marker, Editing::Marker(marker.id));
                                }
                                if ui.small_button("Remove").clicked() {
                                    remove = Some(marker.id);
                                }
                            });
                            ui.end_row();
                        }
                    });
                });
        }
        if let Some(id) = remove {
            action.changed |= recording.remove_sync_marker(id);
            if matches!(self.editing, Editing::Marker(edit) if edit == id) {
                self.finish_edit();
            }
        }
        let mut remove_legacy = None;
        if !recording.markers.is_empty() {
            ui.collapsing("Imported markers for review", |ui| {
                ui.label("These markers have no confirmed repeat occurrence. Review to use one as an anchor.");
                let row_height = ui.spacing().interact_size.y;
                ScrollArea::vertical().id_salt("legacy_sync_markers").max_height(140.0)
                    .show_rows(ui, row_height, recording.markers.len(), |ui, rows| {
                        for index in rows {
                            let marker = &recording.markers[index];
                            ui.horizontal_wrapped(|ui| {
                                let place = match marker.position {
                                    MusicalPosition::Measure { measure } => format!("Measure {}", measure + 1),
                                    MusicalPosition::Beat { measure, beat } => format!("Measure {}, beat {}", measure + 1, beat + 1),
                                    MusicalPosition::Note { note_id } => format!("Note {note_id}"),
                                };
                                ui.label(format!("{place} · {}", time_label(marker.timestamp)));
                                if ui.small_button("Remove imported marker").clicked() {
                                    remove_legacy = Some(index);
                                }
                                if ui.small_button("Review").clicked() {
                                    match score.review_position(marker) {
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
                                    }
                                }
                            });
                        }
                    });
            });
        }
        if let Some(index) = remove_legacy {
            recording.markers.remove(index);
            action.changed = true;
            if matches!(self.editing, Editing::Legacy(_)) {
                self.finish_edit();
            }
        }
    }
}

fn occurrence_label(index: u32, count: usize) -> String {
    format!("{} of {count}", index + 1)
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
        self.preview.park();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
