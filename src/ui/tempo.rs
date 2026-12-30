//! Edit authored tempo events on the written score axis.
use std::time::Instant;

use eframe::egui::{self, DragValue, Ui};
use fretforge::{
    music::{Song, Tempo, Tick, ValidationError},
    transport::Timeline,
};

use super::{
    FretForge,
    design::{self, Type},
};

pub(super) struct Editor {
    tempos: Vec<Tempo>,
    selected: Option<Tick>,
    event: Tempo,
    error: Option<String>,
}

impl Editor {
    fn new(song: &Song) -> Option<Self> {
        Some(Self {
            tempos: song.tempos.clone(),
            selected: Some(0),
            event: *song.tempos.first()?,
            error: None,
        })
    }

    fn select(&mut self, event: Tempo) {
        self.selected = Some(event.tick);
        self.event = event;
        self.error = None;
    }

    fn store(&mut self) -> Result<(), &'static str> {
        let index = |tick| self.tempos.binary_search_by_key(&tick, |tempo| tempo.tick);
        let old = self.selected.and_then(|tick| index(tick).ok());
        if self.selected == Some(0) && self.event.tick != 0 {
            return Err("The initial tempo must stay at the start of the score.");
        }
        if index(self.event.tick).is_ok_and(|found| Some(found) != old) {
            return Err(
                "A tempo event already exists at that position. Select it to edit its BPM.",
            );
        }
        if let Some(old) = old {
            self.tempos.remove(old);
        }
        let at = self
            .tempos
            .partition_point(|tempo| tempo.tick < self.event.tick);
        self.tempos.insert(at, self.event);
        self.select(self.event);
        Ok(())
    }

    fn remove_selected(&mut self) {
        if let Some(tick) = self.selected {
            self.remove(tick);
        }
    }

    /// Takes out one change. The initial tempo stays, and so does work on another change.
    fn remove(&mut self, tick: Tick) {
        if tick == 0 {
            return;
        }
        self.tempos.retain(|tempo| tempo.tick != tick);
        if self.selected == Some(tick) {
            self.select(self.tempos[0]);
        }
    }

    fn show(&mut self, ui: &mut Ui, song: &Song, timeline: &Timeline) -> Option<bool> {
        ui.label("Tempo applies to the written score, including each repeat occurrence.");
        design::group(ui, "Tempo changes", |ui| self.changes(ui, timeline));
        let title = if self.selected.is_some() {
            "Selected change"
        } else {
            "New change"
        };
        let unstaged = design::group(ui, title, |ui| self.details(ui, song, timeline));
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        ui.small("Applying pauses local playback. Recording anchors stay in place. A saved Quick Sync drift correction needs review after retiming.");
        let mut action = None;
        ui.horizontal(|ui| {
            let width = design::share(ui, 2);
            if design::action_sized(ui, "Cancel", design::Action::Secondary, width).clicked() {
                action = Some(false);
            }
            if ui
                .add_enabled_ui(self.tempos != song.tempos || unstaged, |ui| {
                    design::action_sized(ui, "Apply tempo map", design::Action::Primary, width)
                })
                .inner
                .clicked()
            {
                if unstaged && let Err(message) = self.store() {
                    self.error = Some(message.into());
                } else {
                    action = Some(true);
                }
            }
        });
        action
    }

    fn changes(&mut self, ui: &mut Ui, timeline: &Timeline) {
        let (mut selected, mut removed) = (None, None);
        egui::ScrollArea::vertical().max_height(190.0).show_rows(
            ui,
            design::spacing::CONTROL,
            self.tempos.len(),
            |ui, rows| {
                for &event in &self.tempos[rows] {
                    let Some(pos) = timeline.position(event.tick as f64) else {
                        continue;
                    };
                    let beat_ticks = Tick::from(pos.meter.beat_ticks().unwrap_or(1));
                    let into = (event.tick - timeline.starts()[pos.measure]) % beat_ticks;
                    let location = if event.tick == 0 {
                        "Initial tempo".into()
                    } else {
                        let place = format!("Measure {} · Beat {}", pos.measure + 1, pos.beat + 1);
                        if into == 0 {
                            place
                        } else {
                            format!("{place} + {into} ticks")
                        }
                    };
                    let bpm = f64::from(event.milli_bpm) / 1000.0;
                    let detail = format!("{bpm} BPM");
                    let label = format!("{location} · {detail}");
                    let current = self.selected == Some(event.tick);
                    ui.horizontal(|ui| {
                        // The first row keeps the space, so all tempos line up.
                        let size = design::spacing::COMPACT_CONTROL;
                        let gap = ui.spacing().item_spacing.x;
                        let row = egui::vec2(
                            (ui.available_width() - size - gap).max(0.0),
                            design::spacing::CONTROL,
                        );
                        let layout = egui::Layout::left_to_right(egui::Align::Center);
                        let clicked = ui
                            .allocate_ui_with_layout(row, layout, |ui| {
                                design::list_row(ui, current, &location, &detail, &label).clicked()
                            })
                            .inner;
                        if clicked {
                            selected = Some(event);
                        }
                        if event.tick != 0 {
                            let label = format!("Remove {label}");
                            let icon = design::Icon::Close;
                            if design::icon_button(ui, icon, &label, "Remove", size, None).clicked()
                            {
                                removed = Some(event.tick);
                            }
                        }
                    });
                }
            },
        );
        if let Some(event) = selected {
            self.select(event);
        }
        if let Some(tick) = removed {
            self.remove(tick);
        }
        let width = ui.available_width();
        if design::wide_button(ui, "New tempo change", width).clicked() {
            self.selected = None;
            self.error = None;
        }
    }

    /// Edits the selected change. Returns whether the fields differ from the listed change.
    fn details(&mut self, ui: &mut Ui, song: &Song, timeline: &Timeline) -> bool {
        if self.selected != Some(0) {
            self.event.tick = position_fields(ui, song, timeline, self.event.tick);
        }
        let label = if self.selected == Some(0) {
            "Initial BPM"
        } else {
            "BPM"
        };
        let mut bpm = f64::from(self.event.milli_bpm) / 1000.0;
        if design::field_row(ui, label, |ui| {
            ui.add(
                DragValue::new(&mut bpm)
                    .range(1.0..=1000.0)
                    .speed(0.1)
                    .fixed_decimals(3),
            )
        })
        .changed()
        {
            self.event.milli_bpm = (bpm * 1000.0).round() as u32;
        }
        let unstaged = !self
            .tempos
            .iter()
            .any(|tempo| Some(tempo.tick) == self.selected && *tempo == self.event);
        let removable = self.selected.is_some_and(|tick| tick != 0);
        ui.horizontal(|ui| {
            let width = design::share(ui, if removable { 2 } else { 1 });
            let label = if self.selected.is_some() {
                "Update event"
            } else {
                "Add tempo change"
            };
            if ui
                .add_enabled_ui(unstaged, |ui| design::wide_button(ui, label, width))
                .inner
                .clicked()
            {
                self.error = self.store().err().map(str::to_owned);
            }
            if removable && design::wide_button(ui, "Remove selected event", width).clicked() {
                self.remove_selected();
            }
        });
        unstaged
    }
}

fn position_fields(ui: &mut Ui, song: &Song, timeline: &Timeline, tick: Tick) -> Tick {
    let Some(pos) = timeline.position(tick as f64) else {
        return tick;
    };
    ui.horizontal_wrapped(|ui| {
        let mut measure = pos.measure + 1;
        let label = ui.label("Measure");
        let changed = ui
            .add(DragValue::new(&mut measure).range(1..=song.measures.len()))
            .labelled_by(label.id)
            .changed();
        let start = timeline.starts()[measure - 1];
        let last = timeline.starts()[measure] - start - 1;
        let beat_ticks = Tick::from(song.measures[measure - 1].meter.beat_ticks().unwrap_or(1));
        let offset = if changed { 0 } else { tick - start };
        let mut beat = offset / beat_ticks + 1;
        let label = ui.label("Beat");
        let changed = ui
            .add(DragValue::new(&mut beat).range(1..=last / beat_ticks + 1))
            .labelled_by(label.id)
            .changed();
        let beat_start = (beat - 1) * beat_ticks;
        let mut into = if changed { 0 } else { offset % beat_ticks };
        let label = ui.label("Ticks into beat");
        ui.add(DragValue::new(&mut into).range(0..=(last - beat_start).min(beat_ticks - 1)))
            .labelled_by(label.id);
        start + beat_start + into
    })
    .inner
}

impl FretForge {
    pub(super) fn tempo_editor(&mut self, ui: &mut Ui) {
        if ui.button("Tempo editor…").clicked() {
            self.open_tempo_editor();
        }
    }

    pub(super) fn open_tempo_editor(&mut self) {
        if self.session.tempo_editor.is_none()
            && let Some(document) = &self.session.document
        {
            self.session.tempo_editor = Editor::new(&document.project.song);
        }
    }

    pub(super) fn show_tempo_editor(&mut self, ui: &Ui) {
        let Some(document) = &self.session.document else {
            return;
        };
        let song = &document.project.song;
        let Some(editor) = &mut self.session.tempo_editor else {
            return;
        };
        let mut open = true;
        let apply = egui::Window::new(Type::Section.text("Tempo editor"))
            .id(ui.make_persistent_id("tempo_window"))
            .open(&mut open)
            .default_size([390.0, 600.0])
            .max_height((ui.clip_rect().height() - 110.0).max(160.0))
            .constrain_to(ui.clip_rect())
            .vscroll(true)
            .show(ui.ctx(), |ui| {
                // Cards round their size up to whole pixels. Without this space for it, the
                // window would grow a little in every frame.
                ui.set_max_width(ui.available_width() - 2.0);
                editor.show(ui, song, self.session.playback.timeline())
            })
            .and_then(|response| response.inner.flatten());
        if apply == Some(true) {
            let tempos = editor.tempos.clone();
            match self.apply_tempo_map(tempos, Instant::now()) {
                Ok(()) => self.session.tempo_editor = None,
                Err(error) => {
                    if let Some(editor) = &mut self.session.tempo_editor {
                        editor.error = Some(error.to_string());
                    }
                }
            }
        } else if !open || apply == Some(false) {
            self.session.tempo_editor = None;
        }
    }

    pub(super) fn apply_tempo_map(
        &mut self,
        tempos: Vec<Tempo>,
        now: Instant,
    ) -> Result<(), ValidationError> {
        let Some(document) = &mut self.session.document else {
            return Ok(());
        };
        if document.project.song.tempos == tempos {
            return Ok(());
        }
        // Shared with Composer, so undo there covers this too.
        self.session
            .composer
            .set_tempos(&mut document.project, tempos)
            .map_err(|error| ValidationError(error.0))?;
        self.session.playback.retime(&document.project.song, now);
        self.session.generation = self.session.generation.wrapping_add(1);
        document.mark_changed();
        let duration = self.session.playback.progress(now).1;
        self.notice = format!("Tempo map updated · Authored duration {duration:.3} s");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{PlaybackSource, projects::Document};
    use fretforge::{
        audio::{repeats::PlaybackMap, sequence::Sequence},
        project::Project,
        recording::{
            Milliseconds, Recording,
            mapping::TimingMap,
            quick::{DriftCorrection, OffsetMap, SyncSettings},
            sync::{SyncMarker, SyncPosition, SyncScore},
        },
        transport::State,
    };

    #[test]
    fn the_window_keeps_its_size_while_the_pointer_moves() {
        let mut song = Song::blank();
        song.measures = vec![song.measures[0].clone(); 60];
        song.tempos.extend((1..60).map(|measure| Tempo {
            tick: measure * 1920,
            milli_bpm: 78_000,
        }));
        let mut app = FretForge::default();
        app.session
            .playback
            .set_song(Some(&song), app.preferences.audio.clone());
        app.session.document = Some(Document {
            project: Project::new(song),
            path: None,
            import_source: None,
            changes: Default::default(),
            revision: 0,
        });
        app.open_tempo_editor();
        for scale in [1.0, 1.25, 1.5] {
            let ctx = egui::Context::default();
            design::initialize(&ctx, crate::ui::preferences::Theme::Dark, true);
            ctx.set_pixels_per_point(scale);
            let mut sizes = Vec::new();
            for step in 0..60u16 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1600.0, 900.0),
                    )),
                    time: Some(f64::from(step) * 0.05),
                    events: vec![egui::Event::PointerMoved(egui::pos2(
                        100.0 + 4.0 * f32::from(step),
                        300.0 + 3.0 * f32::from(step),
                    ))],
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        app.show_tempo_editor(ui);
                        let id = ui.make_persistent_id("tempo_window");
                        sizes.extend(ctx.memory(|memory| memory.area_rect(id)).map(|r| r.size()));
                    });
                });
            }
            assert!(app.session.tempo_editor.is_some());
            assert_eq!(sizes[10], *sizes.last().unwrap(), "at {scale}");
        }
    }

    #[test]
    fn draft_move_and_insert_preserve_other_events_and_reject_collision() {
        let mut song = Song::blank();
        let additional = Tempo {
            tick: 480,
            milli_bpm: 89_123,
        };
        song.tempos.push(additional);
        let mut editor = Editor::new(&song).unwrap();
        editor.event.milli_bpm = 142_000;
        editor.store().unwrap();
        editor.selected = None;
        editor.event.tick = 960;
        editor.store().unwrap();
        editor.event.tick = 480;
        assert!(editor.store().is_err());
        assert_eq!(editor.tempos[1], additional);
        editor.event.tick = 240;
        editor.store().unwrap();
        assert_eq!(
            editor
                .tempos
                .iter()
                .map(|tempo| tempo.tick)
                .collect::<Vec<_>>(),
            [0, 240, 480]
        );
        assert_eq!(editor.tempos[2], additional);
        assert_ne!(song.tempos, editor.tempos);
        editor.remove_selected();
        assert_eq!(
            editor.tempos,
            [
                Tempo {
                    tick: 0,
                    milli_bpm: 142_000
                },
                additional
            ]
        );
        editor.remove_selected();
        assert_eq!(editor.tempos.len(), 2);
        // The button of a row leaves the selected change alone.
        editor.event.milli_bpm = 150_000;
        editor.remove(additional.tick);
        assert_eq!((editor.tempos.len(), editor.selected), (1, Some(0)));
        assert_eq!(editor.event.milli_bpm, 150_000);
        editor.remove(0);
        assert_eq!(editor.tempos.len(), 1);
    }

    #[test]
    fn apply_retimes_the_current_occurrence_and_preserves_recording_data() {
        let mut song = Song::blank();
        song.measures = vec![song.measures[0].clone(); 3];
        song.measures[0].repeat_start = true;
        song.measures[0].repeat_end = Some(2);
        let later = Tempo {
            tick: 2400,
            milli_bpm: 90_000,
        };
        song.tempos.push(later);
        let timeline = Timeline::new(&song);
        let order = PlaybackMap::expanded(&song, &timeline).unwrap();
        let score = SyncScore::new(&song, &order);
        let first = SyncPosition::default();
        let last = score.terminal_position().unwrap();
        let mut recording =
            Recording::youtube("Original tempo study".into(), "M7lc1UVf-VE").unwrap();
        for (position, seconds) in [(first, 300), (last, 12_000)] {
            recording
                .set_sync_marker(
                    &score,
                    SyncMarker {
                        id: uuid::Uuid::new_v4(),
                        position,
                        timestamp: Milliseconds(seconds),
                        description: String::new(),
                        score_structure: None,
                    },
                    None,
                )
                .unwrap();
        }
        let mut sync = SyncSettings::quick_default();
        sync.quick.offset_ms = 300;
        sync.quick.drift = Some(DriftCorrection {
            first,
            second: last,
            offset_delta_ms: 100,
            score_timing: order.timing(),
        });
        recording.synchronization = Some(sync);
        let markers = recording.sync_markers.clone();
        let old_advanced = TimingMap::new(&score, &timeline, &recording)
            .unwrap()
            .recording_at(&timeline, &order, 2400.0);
        let mut project = Project::new(song);
        project.recordings.push(recording);
        let mut app = FretForge::default();
        app.session.source = PlaybackSource::YouTube;
        let now = Instant::now();
        app.session.playback.park(now);
        app.session.playback.retime(&project.song, now);
        app.session.playback.restore_position(480, Some(1), now);
        app.session.playback.set_speed(0.75, now);
        app.session
            .playback
            .set_bounds((Some(480), Some(960)), true, now);
        app.session.document = Some(Document {
            project,
            path: None,
            import_source: None,
            changes: Default::default(),
            revision: 0,
        });

        assert!(app.apply_tempo_map(vec![later], now).is_err());
        assert!(!app.dirty());
        assert_eq!(app.session.generation, 0);
        let updated = vec![
            Tempo {
                tick: 0,
                milli_bpm: 142_000,
            },
            later,
        ];
        app.apply_tempo_map(updated.clone(), now).unwrap();
        assert!(app.dirty());
        assert_eq!(app.session.generation, 1);
        assert!(app.session.source == PlaybackSource::YouTube);
        let (pass, expanded) = app.session.playback.occurrence(now);
        assert_eq!(pass, 1);
        assert!((expanded - 2400.0).abs() < 1e-8);
        assert_eq!(app.session.playback.state(), State::Paused);
        assert_eq!(app.session.playback.speed(), 0.75);
        assert!(app.session.playback.enabled);
        assert_eq!(app.session.playback.bounds, (Some(480), Some(960)));

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("tempo.ffsong");
        app.project().unwrap().save_new(&path).unwrap();
        let project = Project::load(&path).unwrap();
        assert_eq!(project.song.tempos, updated);
        assert_eq!(project.recordings[0].sync_markers, markers);
        assert_eq!(project.recordings[0].sync_settings(), sync);
        let sequence = Sequence::new(&project.song).unwrap();
        let score = SyncScore::new(&project.song, &sequence.order);
        assert_eq!(app.session.playback.progress(now).1, sequence.order.end());
        assert!(OffsetMap::new(&score, &sequence.timeline, sync.quick, None).is_none());
        let quick = OffsetMap::new(
            &score,
            &sequence.timeline,
            fretforge::recording::quick::QuickSync {
                drift: None,
                ..sync.quick
            },
            None,
        )
        .unwrap();
        let time = quick
            .recording_at(&sequence.timeline, &sequence.order, expanded)
            .unwrap();
        assert!((time - (300.0 + 5.0 * 60_000.0 / 142.0)).abs() < 1e-8);
        let advanced = TimingMap::new(&score, &sequence.timeline, &project.recordings[0]).unwrap();
        assert_ne!(
            advanced.recording_at(&sequence.timeline, &sequence.order, 2400.0),
            old_advanced
        );
        assert_eq!(advanced.recording_range(), Some(300.0..=12_000.0));
    }
}
