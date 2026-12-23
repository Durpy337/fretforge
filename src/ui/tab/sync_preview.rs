//! Score-position selection for the marker editor using the Practice viewport.
use eframe::egui::{self, Ui};
use fretforge::{
    music::Tick,
    recording::sync::{SyncMarker, SyncScore},
    transport::Timeline,
};

use super::{
    Display, Mode, Viewport,
    viewport::{Interaction, PreviewPlayback, ScrubPhase},
};

pub(in crate::ui) enum PreviewAction {
    Select { measure: usize, tick: Tick },
    Seek { measure: usize, tick: Tick },
    Scrub { tick: Tick, phase: ScrubPhase },
}

pub(in crate::ui) struct SyncPreview {
    track: usize,
    display: Display,
    viewport: Viewport,
    selected: Option<(usize, Tick)>,
}

impl Default for SyncPreview {
    fn default() -> Self {
        Self {
            track: 0,
            display: Display {
                zoom: 0.8,
                cursor: Display::SYNC_CURSOR,
                ..Display::default()
            },
            viewport: Viewport::default(),
            selected: None,
        }
    }
}

impl SyncPreview {
    pub(in crate::ui) fn park(&mut self) {
        self.viewport.park();
    }

    pub(in crate::ui) fn selected_track(&self) -> usize {
        self.track
    }

    #[cfg(all(windows, feature = "webview2"))]
    pub fn traced_cursor(&self) -> (Option<(f64, egui::Pos2)>, egui::Vec2) {
        self.viewport.traced_cursor()
    }

    pub fn recording_playhead(
        &mut self,
        position: Option<fretforge::transport::Position>,
        playing: bool,
        jump: bool,
    ) {
        self.viewport.preview_playback = Some(PreviewPlayback {
            position,
            playing,
            jump,
        });
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        score: &SyncScore<'_>,
        timeline: &Timeline,
        markers: &[SyncMarker],
        selected: Option<(usize, Tick)>,
        generation: u64,
    ) -> Option<PreviewAction> {
        ui.small("Click to select · Alt + click to seek · Drag the recording playhead to scrub. Amber flags show saved markers.");
        let blue = crate::ui::design::Palette::of(ui).sync;
        self.display.cursor = [blue.r(), blue.g(), blue.b()];
        self.track = self.track.min(score.song.tracks.len().saturating_sub(1));
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_label("Preview track")
                .selected_text(
                    score
                        .song
                        .tracks
                        .get(self.track)
                        .map_or("None", |track| &track.name),
                )
                .show_ui(ui, |ui| {
                    for (index, track) in score.song.tracks.iter().enumerate() {
                        ui.selectable_value(&mut self.track, index, &track.name);
                    }
                });
            ui.selectable_value(&mut self.display.mode, Mode::Wrapped, "Wrapped");
            ui.selectable_value(&mut self.display.mode, Mode::Horizontal, "Horizontal");
        });
        let track = score.song.tracks.get(self.track)?;
        if !self
            .viewport
            .cache
            .interpret(generation, score.song, track, timeline, false)
        {
            ui.small("The selected track has no supported notation preview.");
            return None;
        }
        self.viewport.anchors.clear();
        self.viewport
            .anchors
            .extend(markers.iter().filter_map(|marker| {
                if score.stale(marker) {
                    return None;
                }
                score
                    .resolve(marker.position)
                    .ok()
                    .map(|pos| (marker.position.measure as usize, pos.written_tick))
            }));
        self.viewport.anchors.sort_unstable();
        self.viewport.anchors.dedup();
        if self.selected != selected {
            self.viewport.resume_on_navigation(true, selected.is_some());
            self.selected = selected;
        }
        let position = selected.and_then(|(measure, tick)| {
            let limit = timeline.starts().get(measure + 1)?;
            timeline.position((tick as f64).min((*limit as f64).next_down()))
        });
        let height = ui.available_height().clamp(150.0, 260.0);
        ui.allocate_ui(egui::vec2(ui.available_width(), height), |ui| {
            ui.set_max_height(height);
            match self
                .viewport
                .show(ui, &self.display, position, false, false)
            {
                Some(Interaction::Seek { written, .. }) => {
                    timeline
                        .position(written as f64)
                        .map(|pos| PreviewAction::Select {
                            measure: pos.measure,
                            tick: written,
                        })
                }
                Some(Interaction::Anchor { measure, tick }) => {
                    Some(PreviewAction::Select { measure, tick })
                }
                Some(Interaction::PreviewSeek { measure, tick }) => {
                    Some(PreviewAction::Seek { measure, tick })
                }
                Some(Interaction::PreviewScrub { tick, phase }) => {
                    Some(PreviewAction::Scrub { tick, phase })
                }
                _ => None,
            }
        })
        .inner
    }
}
