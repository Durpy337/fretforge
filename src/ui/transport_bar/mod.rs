//! One bottom command surface for the active project's playback owner.
mod menus;
mod timeline;

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Frame, Margin, Rect, Response, Ui, Vec2, pos2, vec2};
use fretforge::{
    music::Tick,
    transport::{Position, State},
};

use super::{
    FretForge, PlaybackSource,
    design::{self, Icon, Palette, Type, spacing, tooltips},
    tab::practice_controls::play_pause,
};
use timeline::{LoopRange, timestamp};

#[cfg(all(windows, feature = "webview2"))]
pub(in crate::ui) enum RecordingAction {
    Seek(f64),
    Rate(u16),
    Volume(u8),
    Mute(bool),
    Stop,
}

pub(in crate::ui) struct RecordingView {
    pub position: f64,
    pub duration: f64,
    pub requested: Option<f64>,
    pub rate: Option<f64>,
    pub rates: Vec<u16>,
    pub volume: u8,
    pub muted: bool,
    pub playing: bool,
    pub play_ready: bool,
    pub stop_ready: bool,
    pub available: bool,
    pub seek_ready: bool,
    pub countdown: Option<u16>,
    pub indicator: Option<&'static str>,
    pub status: &'static str,
    pub warning: Option<&'static str>,
}

#[derive(Clone, Copy)]
enum PlayerAction {
    Load,
    Restore,
    Show,
    Return,
}

impl PlayerAction {
    fn label(self) -> &'static str {
        match self {
            Self::Load => "Load player",
            Self::Restore => "Restore player",
            Self::Show => "Show player",
            Self::Return => "Return to recording",
        }
    }
}

const SMALL: f32 = 32.0;
const SOURCE: f32 = 106.0;
const RATE: f32 = 69.0;
const GAP: f32 = 5.0;

impl FretForge {
    pub(super) fn bottom_transport(&mut self, ctx: &egui::Context) {
        let compact = super::header::compact(ctx);
        let height = if compact { 59.0 } else { 75.0 };
        egui::TopBottomPanel::bottom("bottom_transport")
            .exact_height(height)
            .frame(
                Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(Margin::symmetric(if compact { 8 } else { 14 }, 0)),
            )
            .show_separator_line(true)
            .show(ctx, |ui| {
                design::paint_dock(ui, ui.clip_rect());
                super::sessions::project_scope(ui, self.session.id, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        self.transport_row(ui, compact, Instant::now());
                    });
                })
            });
    }

    fn transport_row(&mut self, ui: &mut Ui, compact: bool, now: Instant) {
        let reference = self.reference.active();
        let local = self.session.source != PlaybackSource::YouTube;
        #[cfg(all(windows, feature = "webview2"))]
        let video = self.session.video.transport_view(now);
        #[cfg(not(all(windows, feature = "webview2")))]
        let video: Option<RecordingView> = None;
        let video = video.as_ref();
        let projection = if !local && !reference {
            Some(self.recording_projection(now))
        } else {
            None
        };
        let (elapsed, duration) = if reference {
            self.reference.transport_progress(now).unwrap_or_default()
        } else if local {
            self.session.playback.progress(now)
        } else {
            video.map_or((0.0, 0.0), |v| (v.position, v.duration))
        };
        let position = if local {
            self.session.playback.position(now)
        } else {
            projection.as_ref().and_then(|p| p.position)
        };
        let speed = if local {
            Some(self.session.playback.speed())
        } else if reference {
            self.reference.transport_rate()
        } else {
            video.and_then(|v| v.rate)
        };
        let seek_ready =
            duration > 0.0 && (local || !reference && video.is_some_and(|v| v.seek_ready));
        let player_action = self.transport_player_action();
        let diameter = if compact { 38.0 } else { 44.0 };

        let expanded = projection.as_ref().and_then(|p| p.expanded);
        self.step_button(ui, -1, seek_ready && position.is_some(), expanded, now);
        let playing = if local {
            self.session.playback.state() == State::Playing
        } else if reference {
            self.reference.transport_playing(now)
        } else {
            video.is_some_and(|v| v.playing)
        };
        let play_ready =
            local && duration > 0.0 || video.is_some_and(|v| v.play_ready) && !reference;
        let play = ui
            .add_enabled_ui(play_ready || player_action.is_some(), |ui| {
                play_button(
                    ui,
                    diameter,
                    playing,
                    player_action.map(PlayerAction::label),
                )
            })
            .inner;
        let play_help = player_action
            .map(PlayerAction::label)
            .unwrap_or(if !play_ready {
                "Wait for the playback source to become ready."
            } else if playing {
                "Pause (Space)"
            } else {
                "Play (Space)"
            });
        tooltips::show(&play, play_help);
        if play.clicked() {
            if let Some(action) = player_action {
                self.player_action(action);
            } else if local {
                play_pause(&mut self.session.playback, now);
            } else {
                #[cfg(all(windows, feature = "webview2"))]
                self.session.video.toggle_play();
            }
        }
        let stop_ready =
            local && duration > 0.0 || video.is_some_and(|v| v.stop_ready) && !reference;
        if ui
            .add_enabled_ui(stop_ready, |ui| {
                icon_button(ui, Icon::Stop, "Stop", "Stop and return to the beginning")
            })
            .inner
            .clicked()
        {
            if local {
                self.session.playback.stop();
                self.reveal_transport_seek();
            } else {
                #[cfg(all(windows, feature = "webview2"))]
                self.session
                    .video
                    .transport_command(RecordingAction::Stop, now);
            }
        }
        self.step_button(ui, 1, seek_ready && position.is_some(), expanded, now);
        self.transport_source(ui, reference, player_action);

        let elapsed_label = timestamp(elapsed, false);
        let end_label = if duration > 0.0 {
            timestamp(duration, false)
        } else {
            "—".into()
        };
        let field = time_width(ui, &end_label);
        let wide = !compact;
        let volume_inline =
            wide && (reference || self.session.source == PlaybackSource::Synthesized);
        let position_width = if wide { 176.0 } else { 108.0 };
        let tail =
            position_width + RATE + 2.0 * SMALL + if volume_inline { 76.0 + GAP } else { 0.0 };
        let timeline_width = (ui.available_width() - tail - 2.0 * field - 6.0 * GAP).max(32.0);
        let axis = if reference {
            "Reference recording time"
        } else if local {
            "Authored expanded score time"
        } else {
            "Recording time"
        };
        time_field(
            ui,
            field,
            &elapsed_label,
            format!("{axis} {}", timestamp(elapsed, true)),
            true,
        );
        let bounds = self.transport_loop(local, reference);
        if let Some(target) = timeline::show(
            ui,
            timeline_width,
            elapsed,
            duration,
            video.and_then(|v| v.requested),
            seek_ready,
            bounds,
        ) {
            self.transport_seek(target, now);
        }
        let mut total = format!("{axis} duration {}", timestamp(duration, true));
        if local {
            total.push('.');
            if speed != Some(1.0) && duration > 0.0 {
                total.push_str(&format!(
                    " At this speed {}. Excludes count-in and rests.",
                    timestamp(self.session.playback.effective_duration(), true)
                ));
            }
            if self.session.playback.unresolved_navigation()
                || self.session.playback.repeat_error().is_some()
            {
                total.push_str(" Excludes unresolved navigation.");
            }
        }
        time_field(ui, field, &end_label, total, false);
        self.transport_position(
            ui,
            position,
            position_width,
            wide,
            speed,
            player_action,
            video,
            now,
        );
        self.transport_rate(ui, reference, speed, video, now);
        self.transport_more(ui, player_action, video, seek_ready.then_some(elapsed), now);
        self.transport_volume(ui, reference, video, volume_inline, now);
        if playing || video.is_some_and(|v| v.requested.is_some()) {
            ui.ctx()
                .request_repaint_after(Duration::from_millis(if local { 50 } else { 100 }));
        }
    }

    fn step_button(
        &mut self,
        ui: &mut Ui,
        step: i32,
        ready: bool,
        expanded: Option<Tick>,
        now: Instant,
    ) {
        let local = self.session.source != PlaybackSource::YouTube;
        let (icon, label, shortcut) = if step < 0 {
            (
                Icon::Previous,
                "Previous measure",
                "Previous measure (Ctrl+Left)",
            )
        } else {
            (Icon::Next, "Next measure", "Next measure (Ctrl+Right)")
        };
        let help = if !ready && !local {
            "Measure navigation needs a ready player and a mapped score position."
        } else if local {
            shortcut
        } else {
            label
        };
        if ui
            .add_enabled_ui(ready, |ui| icon_button(ui, icon, label, help))
            .inner
            .clicked()
        {
            if local {
                self.session.playback.measure_step(step, now);
                self.reveal_transport_seek();
            } else {
                #[cfg(all(windows, feature = "webview2"))]
                if let Some(target) =
                    expanded.and_then(|at| self.recording_measure_target(at, step, now))
                {
                    self.session
                        .video
                        .transport_command(RecordingAction::Seek(target), now);
                } else {
                    self.notice = "The adjacent measure is outside synchronized coverage.".into();
                }
            }
        }
        #[cfg(not(all(windows, feature = "webview2")))]
        let _ = expanded;
    }

    fn transport_loop(&self, local: bool, reference: bool) -> Option<LoopRange> {
        use crate::ui::tab::loop_view::Appearance;
        if local {
            let playback = &self.session.playback;
            playback.loop_region().map(|range| LoopRange {
                a: range.start,
                b: range.end,
                appearance: if playback.enabled && playback.countdown == Some(0) {
                    Appearance::Suspended
                } else if playback.enabled {
                    Appearance::Enabled
                } else {
                    Appearance::Selected
                },
            })
        } else if reference {
            None
        } else {
            self.session
                .video
                .practice
                .transport_range()
                .map(|(a, b, appearance)| LoopRange {
                    a: a as f64 / 1000.0,
                    b: b as f64 / 1000.0,
                    appearance,
                })
        }
    }

    fn transport_seek(&mut self, seconds: f64, now: Instant) {
        if self.session.source != PlaybackSource::YouTube {
            self.session.playback.practice_seek_seconds(seconds, now);
            self.reveal_transport_seek();
        } else {
            #[cfg(all(windows, feature = "webview2"))]
            self.seek_recording_timeline(seconds, now);
        }
    }

    fn transport_player_action(&self) -> Option<PlayerAction> {
        if self.session.source != PlaybackSource::YouTube {
            None
        } else if self.reference.active() {
            Some(PlayerAction::Return)
        } else if self.session.video.is_hidden() {
            Some(PlayerAction::Show)
        } else if !self.session.video.wants_video() {
            Some(if self.session.video.has_parked_recording() {
                PlayerAction::Restore
            } else {
                PlayerAction::Load
            })
        } else {
            None
        }
    }

    fn player_action(&mut self, action: PlayerAction) {
        match action {
            PlayerAction::Load | PlayerAction::Restore => self.request_selected_video(),
            PlayerAction::Show => self.session.video.show_player(),
            PlayerAction::Return => self.return_from_reference(),
        }
    }
}

fn icon_button(ui: &mut Ui, icon: Icon, label: &str, help: &str) -> Response {
    let paint = ui.painter().clone();
    let response = design::chrome_button(ui, label, vec2(SMALL, SMALL), None, |r, color| {
        icon.paint(&paint, r.rect.center(), spacing::ICON, color);
    });
    tooltips::show(&response, help);
    response
}

fn chip(ui: &mut Ui, label: &str, caption: &str, icon: Option<Icon>, width: f32) -> Response {
    let paint = ui.painter().clone();
    let p = Palette::of(ui);
    let chevron = label == "Playback source" || label == "Playback speed";
    let left = if icon.is_some() { 25.0 } else { 8.0 };
    let right = if chevron { 18.0 } else { 5.0 };
    let galley = egui::WidgetText::from(Type::Body.text(caption)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        width - left - right - 4.0,
        egui::TextStyle::Body,
    );
    design::chrome(
        ui,
        label,
        vec2(width, SMALL),
        None,
        design::Chrome::Filled,
        |r, _| {
            let inner = r.rect.shrink(2.0);
            paint.rect_filled(
                inner,
                spacing::CONTROL_RADIUS,
                if r.hovered() { p.selected } else { p.raised },
            );
            if let Some(icon) = icon {
                icon.paint(
                    &paint,
                    inner.left_center() + vec2(13.0, 0.0),
                    spacing::ICON_SMALL,
                    p.secondary,
                );
            }
            if chevron {
                Icon::Expand.paint(
                    &paint,
                    inner.right_center() - vec2(9.0, 0.0),
                    13.0,
                    p.secondary,
                );
            }
            paint.galley(
                inner.left_center() + vec2(left, -galley.size().y / 2.0),
                galley,
                p.text,
            );
        },
    )
}

fn play_button(ui: &mut Ui, diameter: f32, playing: bool, action: Option<&str>) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(diameter, diameter), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            response.enabled(),
            action.unwrap_or(if playing { "Pause" } else { "Play" }),
        )
    });
    design::consume_keyboard_activation(&response);
    let p = Palette::of(ui);
    let bright = response.hovered() || response.is_pointer_button_down_on();
    let lift = |color: egui::Color32| color.lerp_to_gamma(p.text, if bright { 0.12 } else { 0.0 });
    let center = rect.center();
    let radius = diameter / 2.0;
    ui.painter().add(design::gradient(
        rect,
        radius,
        lift(p.primary),
        lift(p.primary_end),
    ));
    ui.painter()
        .circle_stroke(center, radius - 0.5, (1.0_f32, lift(p.primary)));
    design::sweep_radius(&response, radius);
    if response.has_focus() {
        ui.painter()
            .circle_stroke(center, radius - 3.0, (2.0_f32, p.on_primary));
    }
    let painter = ui.painter();
    if action.is_some() {
        Icon::Restore.paint(painter, center, spacing::ICON_NAV, p.on_primary);
    } else if playing {
        for x in [-3.5, 3.5] {
            painter.rect_filled(
                Rect::from_center_size(center + vec2(x, 0.0), vec2(4.0, 15.0)),
                2,
                p.on_primary,
            );
        }
    } else {
        painter.add(egui::Shape::convex_polygon(
            vec![
                center + vec2(-4.0, -8.0),
                center + vec2(8.0, 0.0),
                center + vec2(-4.0, 8.0),
            ],
            p.on_primary,
            egui::Stroke::NONE,
        ));
    }
    response
}

fn time_width(ui: &Ui, duration: &str) -> f32 {
    let longest = duration.chars().count().max(5);
    ui.painter()
        .layout_no_wrap(
            "0".repeat(longest),
            Type::Numeric.font(),
            Palette::of(ui).text,
        )
        .size()
        .x
        + 4.0
}

fn time_field(ui: &mut Ui, width: f32, value: &str, help: String, right: bool) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, SMALL), egui::Sense::hover());
    let (at, align) = if right {
        (rect.right_center(), Align2::RIGHT_CENTER)
    } else {
        (rect.left_center(), Align2::LEFT_CENTER)
    };
    ui.painter().text(
        at,
        align,
        value,
        Type::Numeric.font(),
        Palette::of(ui).secondary,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &help));
    tooltips::show(&response, help);
}
