//! Practice layout and native player bounds share the same workspace rectangle.

use eframe::egui::{
    self, Align, Color32, Context, CursorIcon, Id, Key, Layout, Modifiers, Rect, Sense, Stroke, Ui,
    UiBuilder, WidgetInfo, WidgetType, pos2, vec2,
};

use super::{ASPECT, Bounds, MARGIN, MIN_HEIGHT, Panel, Preferences};
use fretforge::recording::Recording;

use crate::ui::design::{self, Icon, Palette, Type, spacing, tooltips};

pub(super) const DEFAULT_WIDTH: f32 = 400.0;
const MAX_WIDTH: f32 = 960.0;
const DIVIDER: f32 = 9.0;
const HEADER: f32 = 32.0;
const INSET: f32 = MARGIN as f32;
const CHROME: f32 = HEADER + 3.0 * INSET;
const MIN_SCORE_WIDTH: f32 = 460.0;
const MIN_SCORE_HEIGHT: f32 = 100.0;
const MENU_WIDTH: f32 = 190.0;
const CHANGE_WIDTH: f32 = 300.0;
const FOCUS_MENU_SPACE: f32 = 84.0;
const SYNC_HEIGHT: f32 = 152.0;
const STACKED_SYNC_WIDTH: f32 = 235.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Right,
    Stacked,
    Focus,
}

#[derive(Clone, Copy, Debug)]
pub(in crate::ui) struct Placement {
    mode: Mode,
    pub(in crate::ui) score: Rect,
    pub(in crate::ui) sync_controls: Option<Rect>,
    pane: Rect,
    picture: Rect,
    divider: Option<Rect>,
    /// Practice also has the synchronization tools and a view with only the recording.
    tools: bool,
}

impl Placement {
    /// Whether the recording has its own column and leaves `width` for the score.
    pub(in crate::ui) fn beside(&self, width: f32) -> bool {
        self.mode == Mode::Right && self.score.width() >= width
    }

    /// Lets the column of the recording start at `top`, beside the toolbar.
    pub(in crate::ui) fn raise(&mut self, top: f32) {
        let up = vec2(0.0, top - self.pane.top());
        self.pane.min += up;
        self.picture = self.picture.translate(up);
        if let Some(divider) = &mut self.divider {
            divider.min += up;
        }
        if let Some(controls) = &mut self.sync_controls {
            controls.min += up;
        }
    }

    #[cfg(test)]
    fn calculate(body: Rect, prefs: &Preferences, css_scale: f32, focus: bool) -> Option<Self> {
        Self::with_tools(body, prefs, css_scale, focus, true)
    }

    fn with_tools(
        body: Rect,
        prefs: &Preferences,
        css_scale: f32,
        focus: bool,
        tools: bool,
    ) -> Option<Self> {
        let sync_open = tools && prefs.practice_sync_open;
        let min_height = MIN_HEIGHT * css_scale;
        let min_width = ASPECT * min_height;
        let max_width = (body.width() - 2.0 * INSET).min(MAX_WIDTH * css_scale);
        let max_height = body.height() - CHROME;
        if max_width < min_width || max_height < min_height {
            return None;
        }

        let side_max = right_max(body, css_scale, sync_open);
        let beside = body.width() >= min_width + STACKED_SYNC_WIDTH + 3.0 * INSET;
        let (mode, score, pane, width, top, divider) = if focus {
            let header_clearance = (max_height - min_height).clamp(0.0, FOCUS_MENU_SPACE);
            (
                Mode::Focus,
                Rect::NOTHING,
                body,
                max_width.min((max_height - header_clearance) * ASPECT),
                body.top() + INSET + HEADER + INSET + header_clearance,
                None,
            )
        } else if side_max >= min_width {
            let width = (prefs.width() * css_scale).clamp(min_width, side_max);
            let left = body.right() - width - 2.0 * INSET;
            let pane = Rect::from_min_max(pos2(left, body.top()), body.max);
            let divider =
                Rect::from_min_max(pos2(left - DIVIDER, body.top()), pos2(left, body.bottom()));
            (
                Mode::Right,
                Rect::from_min_max(body.min, divider.left_bottom()),
                pane,
                width,
                pane.top() + INSET + HEADER + INSET,
                Some(divider),
            )
        } else {
            let below = if sync_open && !beside {
                (max_height - min_height - MIN_SCORE_HEIGHT).clamp(0.0, SYNC_HEIGHT)
            } else {
                0.0
            };
            let player_space = max_height - below;
            let player_width = if sync_open && beside {
                max_width.min(body.width() - STACKED_SYNC_WIDTH - 3.0 * INSET)
            } else {
                max_width
            };
            let height = (player_space - MIN_SCORE_HEIGHT)
                .clamp(min_height, player_space)
                .min(216.0 * css_scale)
                .min(player_width / ASPECT);
            let top = body.bottom() - height - CHROME - below;
            let pane = Rect::from_min_max(pos2(body.left(), top), body.max);
            (
                Mode::Stacked,
                Rect::from_min_max(body.min, pos2(body.right(), top - INSET)),
                pane,
                height * ASPECT,
                top + INSET + HEADER + INSET,
                None,
            )
        };
        let sync_beside = sync_open && mode == Mode::Stacked && beside;
        let left = if sync_beside {
            pane.left() + INSET
        } else {
            pane.center().x - width / 2.0
        };
        let picture = Rect::from_min_size(pos2(left, top), vec2(width, width / ASPECT));
        let sync_controls = (sync_open && mode != Mode::Focus)
            .then(|| {
                let min = if sync_beside {
                    picture.right_top() + vec2(2.0 * INSET, 0.0)
                } else {
                    pos2(pane.left() + INSET, picture.bottom() + INSET)
                };
                Rect::from_min_max(min, pane.right_bottom() - vec2(INSET, INSET))
            })
            .filter(|rect| rect.height() >= 52.0);
        Some(Self {
            mode,
            score,
            sync_controls,
            pane,
            picture,
            divider,
            tools,
        })
    }
}

impl Preferences {
    fn width(&self) -> f32 {
        if self.width.is_finite() {
            self.width.clamp(ASPECT * MIN_HEIGHT, MAX_WIDTH)
        } else {
            DEFAULT_WIDTH
        }
    }
}

fn right_max(body: Rect, css_scale: f32, show_sync: bool) -> f32 {
    let available = body.height() - CHROME;
    let reserve = if show_sync {
        (available - MIN_HEIGHT * css_scale).clamp(0.0, SYNC_HEIGHT + INSET)
    } else {
        0.0
    };
    (body.width() - MIN_SCORE_WIDTH - DIVIDER - 2.0 * INSET)
        .min((available - reserve) * ASPECT)
        .min(MAX_WIDTH * css_scale)
}

fn resize_id() -> Id {
    Id::new("practice recording dock resizing")
}

pub(in crate::ui) fn width_changing(ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp(resize_id())) == Some(ctx.cumulative_frame_nr())
}

fn css_scale(ctx: &Context) -> f32 {
    let egui = ctx.pixels_per_point();
    ctx.input(|input| input.viewport().native_pixels_per_point)
        .unwrap_or(egui)
        / egui
}

impl Panel {
    pub(in crate::ui) fn toggle_practice_sync(&mut self, prefs: &mut Preferences, ctx: &Context) {
        if self.dock_focus {
            self.dock_focus = false;
            prefs.practice_sync_open = true;
        } else {
            prefs.practice_sync_open = !prefs.practice_sync_open;
        }
        if !prefs.practice_sync_open {
            self.assisted.cancel();
            self.stop_marker_editing();
        }
        ctx.request_repaint();
    }

    pub(in crate::ui) fn recording_focused(&self) -> bool {
        self.dock_focus && self.wants_video() && !self.is_hidden()
    }

    pub(in crate::ui) fn practice_placement(
        &mut self,
        ui: &Ui,
        body: Rect,
        prefs: &mut Preferences,
        tools: bool,
    ) -> Option<Placement> {
        let ctx = ui.ctx();
        let scale = css_scale(ctx);
        let focused = self.recording_focused();
        let placement = Placement::with_tools(body, prefs, scale, focused, tools);
        let Some(divider) = placement.as_ref().and_then(|layout| layout.divider) else {
            self.dock_drag_start = None;
            return placement;
        };
        let id = ui.make_persistent_id("recording_dock_divider");
        let max_width = right_max(body, scale, tools && prefs.practice_sync_open) / scale;
        let Some(response) = ctx.read_response(id) else {
            return placement;
        };
        let key = |key| {
            response.has_focus() && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, key))
        };
        if response.double_clicked() || key(Key::Home) {
            prefs.width = DEFAULT_WIDTH;
        } else if response.dragged() || response.drag_stopped() {
            let (origin, pointer) =
                ctx.input(|i| (i.pointer.press_origin(), i.pointer.latest_pos()));
            if self.dock_drag_start.is_none()
                && let Some(origin) = origin
            {
                self.dock_drag_start =
                    Some((origin.x, body.right() - divider.right() - 2.0 * INSET));
            }
            if let (Some((origin, start)), Some(pointer)) = (self.dock_drag_start, pointer) {
                prefs.width =
                    ((start + origin - pointer.x) / scale).clamp(MIN_HEIGHT * ASPECT, max_width);
            }
        } else {
            let step = if key(Key::ArrowLeft) {
                16.0
            } else if key(Key::ArrowRight) {
                -16.0
            } else {
                0.0
            };
            if step != 0.0 {
                prefs.width =
                    (prefs.width().min(max_width) + step).clamp(MIN_HEIGHT * ASPECT, max_width);
            }
        }
        if !response.dragged() {
            self.dock_drag_start = None;
        }
        if response.dragged() {
            let frame = ctx.cumulative_frame_nr();
            ctx.data_mut(|data| data.insert_temp(resize_id(), frame));
        }
        Placement::with_tools(body, prefs, scale, focused, tools)
    }

    /// Returns the free place below the picture of a column without synchronization tools.
    fn draw_practice_dock(
        &mut self,
        ui: &mut Ui,
        placement: Option<Placement>,
        prefs: &mut Preferences,
        recordings: &mut [Recording],
    ) -> Option<Rect> {
        self.dock_drawn = true;
        let layout = placement?;
        self.practice_overlay = Some(layout.score);
        let palette = Palette::of(ui);
        if let Some(divider) = layout.divider {
            let response = ui
                .interact(
                    divider,
                    ui.make_persistent_id("recording_dock_divider"),
                    Sense::click_and_drag(),
                )
                .on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal);
            response.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Other, true, "Resize recording dock")
            });
            crate::ui::design::focus::keep(&response);
            tooltips::show(
                &response,
                "Resize recording dock. Double-click or press Home to reset. Arrow keys adjust the width.",
            );
            let ink = if response.hovered() || response.dragged() || response.has_focus() {
                palette.accent
            } else {
                palette.divider
            };
            ui.painter()
                .vline(divider.center().x, divider.y_range(), (1.0, ink));
            ui.painter().vline(
                divider.center().x,
                divider.center().y - 16.0..=divider.center().y + 16.0,
                (
                    2.0,
                    if ink == palette.divider {
                        palette.tertiary
                    } else {
                        ink
                    },
                ),
            );
        }
        let mut dock = ui.new_child(
            UiBuilder::new()
                .id_salt("practice_recording_dock")
                .max_rect(layout.pane)
                .layout(Layout::top_down(Align::Min)),
        );
        dock.set_clip_rect(layout.pane.intersect(ui.clip_rect()));
        dock.painter()
            .rect_filled(layout.pane, spacing::CONTROL_RADIUS, palette.panel);
        if layout.mode == Mode::Stacked {
            dock.painter().hline(
                layout.pane.x_range(),
                layout.pane.top(),
                Stroke::new(1.0_f32, palette.divider),
            );
        }
        dock.painter()
            .rect_filled(layout.picture, 0.0, Color32::BLACK);
        self.bounds = Some(Bounds::from_points(
            layout.picture,
            dock.ctx().pixels_per_point(),
        ));

        let header = Rect::from_min_size(
            layout.pane.min + vec2(INSET, INSET),
            vec2(layout.pane.width() - 2.0 * INSET, HEADER),
        );
        let mut header = dock.new_child(
            UiBuilder::new()
                .max_rect(header)
                .layout(Layout::right_to_left(Align::Center)),
        );
        header.spacing_mut().item_spacing.x = spacing::SMALL;
        let hide = header
            .add_enabled_ui(!self.is_pausing(), |ui| {
                design::icon_button(
                    ui,
                    Icon::Collapse,
                    "Hide player",
                    "Hide player and pause at the confirmed position",
                    HEADER,
                    None,
                )
            })
            .inner
            .clicked();
        let (icon, label) = if layout.mode == Mode::Focus {
            (Icon::WindowRestore, "Return to Practice")
        } else {
            (Icon::Focus, "Focus recording")
        };
        if layout.tools
            && design::icon_button(&mut header, icon, label, label, HEADER, None).clicked()
        {
            self.dock_focus = !self.dock_focus;
            self.assisted.cancel();
            self.stop_marker_editing();
            header.ctx().request_repaint();
        }
        let options = design::icon_button(
            &mut header,
            Icon::More,
            "Recording panel options",
            "Recording panel options",
            HEADER,
            None,
        );
        // The view with only the recording has no room for its fields.
        let change = (layout.mode != Mode::Focus).then(|| {
            design::icon_button(
                &mut header,
                Icon::Composer,
                "Change video",
                "Change video",
                HEADER,
                None,
            )
        });
        if layout.tools
            && design::icon_button(
                &mut header,
                Icon::Sync,
                "Dock synchronization controls",
                "Show or hide the sync tools",
                HEADER,
                Some(layout.sync_controls.is_some()),
            )
            .clicked()
        {
            self.toggle_practice_sync(prefs, header.ctx());
        }
        let status = self.dock_status();
        header.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.label(Type::Section.text("Recording"));
            ui.add_space(spacing::SMALL);
            ui.add(egui::Label::new(Type::Secondary.text(status)).truncate());
        });
        if hide {
            self.practice_tools = false;
            self.pause_and_hide(false);
            header.ctx().request_repaint();
        }
        self.dock_menu(&options, layout, prefs);
        if let Some(change) = change {
            if change.clicked() {
                self.link.clear();
                // The field takes the keyboard when nothing else has it.
                ui.memory_mut(|memory| memory.stop_text_input());
            }
            dock_popup(&change, layout, CHANGE_WIDTH)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.label(Type::Section.text("Change video"));
                    if self.change_recording(ui, recordings) {
                        self.changed = true;
                        ui.close();
                    }
                });
        }
        (!layout.tools && layout.mode == Mode::Right)
            .then(|| layout.pane.with_min_y(layout.picture.bottom() + INSET))
    }

    fn dock_menu(&self, options: &egui::Response, layout: Placement, prefs: &mut Preferences) {
        let height = match layout.mode {
            Mode::Right => layout.score.bottom() - options.rect.bottom(),
            Mode::Stacked => layout.score.height(),
            Mode::Focus => layout.picture.top() - options.rect.bottom(),
        };
        dock_popup(options, layout, MENU_WIDTH).show(|ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([true, true])
                .max_height((height - 18.0).max(0.0))
                .show(ui, |ui| {
                    if ui
                        .add_enabled(
                            self.player.is_some(),
                            egui::Button::new("Focus player controls"),
                        )
                        .clicked()
                        && let Some(player) = &self.player
                    {
                        player.host.focus();
                    }
                    if ui.button("Reset dock width").clicked() {
                        prefs.width = DEFAULT_WIDTH;
                    }
                });
        });
    }

    fn dock_status(&self) -> &'static str {
        if self.is_pausing() {
            return "Pausing to hide…";
        }
        #[cfg(all(windows, feature = "webview2"))]
        if let Some(player) = &self.player {
            return player.host.view(std::time::Instant::now()).status.label();
        }
        "Loading…"
    }
}

/// A menu that stays clear of the native player, which covers everything drawn under it.
fn dock_popup(button: &egui::Response, layout: Placement, width: f32) -> egui::Popup<'_> {
    let (anchor, align) = match layout.mode {
        Mode::Right => (
            pos2(layout.score.right() - INSET, button.rect.bottom()),
            egui::RectAlign::BOTTOM_END,
        ),
        Mode::Stacked => (
            pos2(button.rect.right(), layout.pane.top()),
            egui::RectAlign::TOP_END,
        ),
        Mode::Focus => (button.rect.right_bottom(), egui::RectAlign::BOTTOM_END),
    };
    egui::Popup::menu(button)
        .anchor(Rect::from_min_size(anchor, egui::Vec2::ZERO))
        .align(align)
        .align_alternatives(&[])
        .width(width)
}

impl crate::ui::FretForge {
    /// Draws the player beside the score. Returns the free space below it, in Composer.
    pub(in crate::ui) fn video_dock(
        &mut self,
        ui: &mut Ui,
        placement: Option<Placement>,
    ) -> Option<Rect> {
        let mut document = self.session.document.as_mut();
        let recordings = document
            .as_mut()
            .map_or(&mut [][..], |document| &mut document.project.recordings);
        let video = &mut self.session.video;
        let below =
            video.draw_practice_dock(ui, placement, &mut self.preferences.video_dock, recordings);
        if std::mem::take(&mut video.changed) {
            if let Some(document) = document {
                document.mark_changed();
            }
            self.request_selected_video();
        }
        below
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewport(width: f32, height: f32) -> Rect {
        Rect::from_min_size(pos2(60.0, 105.0), vec2(width, height))
    }

    #[test]
    fn right_dock_keeps_room_for_score_and_clears_native_boundaries() {
        let viewport = viewport(940.0, 480.0);
        let preferences = Preferences::default();
        let layout = Placement::calculate(viewport, &preferences, 1.0, false).unwrap();
        assert_eq!(layout.mode, Mode::Right);
        assert_eq!(layout.picture.size(), vec2(400.0, 225.0));
        assert!(layout.score.width() >= MIN_SCORE_WIDTH);
        assert_eq!(layout.score.right(), layout.divider.unwrap().left());
        assert!(layout.picture.left() > layout.divider.unwrap().right());
        assert!(viewport.contains_rect(layout.picture));
        assert!(layout.picture.top() >= viewport.top() + HEADER + INSET);

        for points_per_pixel in [0.8, 1.0, 1.25] {
            let layout =
                Placement::calculate(viewport, &preferences, points_per_pixel, false).unwrap();
            let native = Bounds::from_points(layout.picture, 1.25 / points_per_pixel);
            assert!(native.right - native.left >= 250);
            assert!(native.bottom - native.top >= 250);
        }
    }

    #[test]
    fn narrow_workspace_stacks_and_refuses_an_undersized_player() {
        let prefs = Preferences::default();
        let narrow = viewport(774.0, 405.0);
        let layout = Placement::calculate(narrow, &prefs, 1.0, false).unwrap();
        assert_eq!(layout.mode, Mode::Stacked);
        assert_eq!(layout.score.width(), narrow.width());
        assert!(layout.score.height() >= MIN_SCORE_HEIGHT);
        assert!(layout.picture.top() > layout.score.bottom());
        assert!(narrow.contains_rect(layout.picture));
        assert!(layout.divider.is_none());
        for tiny in [viewport(300.0, 400.0), viewport(900.0, 240.0)] {
            assert!(Placement::calculate(tiny, &prefs, 1.0, false).is_none());
        }
    }

    #[test]
    fn synchronization_controls_stay_clear_of_the_player_at_both_widths() {
        let prefs = Preferences::default();
        for viewport in [viewport(940.0, 400.0), viewport(774.0, 400.0)] {
            let layout = Placement::calculate(viewport, &prefs, 1.0, false).unwrap();
            let controls = layout.sync_controls.unwrap();
            assert!(viewport.contains_rect(controls));
            assert!(!layout.picture.intersects(controls));
            match layout.mode {
                Mode::Right => assert!(controls.top() > layout.picture.bottom()),
                Mode::Stacked => assert!(controls.left() > layout.picture.right()),
                Mode::Focus => unreachable!(),
            }
        }
    }

    #[test]
    fn composer_has_the_recording_without_the_synchronization_tools() {
        let prefs = Preferences::default();
        assert!(prefs.practice_sync_open);
        let wide = viewport(1500.0, 725.0);
        let layout = Placement::with_tools(wide, &prefs, 1.0, false, false).unwrap();
        assert_eq!(layout.mode, Mode::Right);
        assert!(layout.sync_controls.is_none());
        assert!(wide.contains_rect(layout.picture));
        let narrow = viewport(774.0, 405.0);
        let layout = Placement::with_tools(narrow, &prefs, 1.0, false, false).unwrap();
        assert_eq!(layout.mode, Mode::Stacked);
        assert!(layout.sync_controls.is_none());
        assert!(layout.score.height() >= MIN_SCORE_HEIGHT);
    }

    #[test]
    fn local_width_survives_stacking_focusing_and_temporary_clamping() {
        let prefs = Preferences {
            width: 618.0,
            ..Preferences::default()
        };
        let wide = viewport(1500.0, 725.0);
        let narrow = viewport(940.0, 410.0);
        let resting = Placement::calculate(wide, &prefs, 1.0, false).unwrap();
        let clamped = Placement::calculate(narrow, &prefs, 1.0, false).unwrap();
        assert_eq!(resting.picture.width(), 618.0);
        assert!(clamped.picture.width() < resting.picture.width());
        let focus = Placement::calculate(wide, &prefs, 1.0, true).unwrap();
        assert_eq!(focus.mode, Mode::Focus);
        assert!(!focus.score.is_positive());
        assert!(focus.picture.width() > resting.picture.width());
        assert_eq!(focus.picture.center().x, wide.center().x);
        assert!(wide.contains_rect(focus.picture));
        let restored: Preferences =
            serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(restored.width(), 618.0);
        let legacy: Preferences = serde_json::from_str(r#"{"height":350,"compact":true}"#).unwrap();
        assert_eq!(legacy.width(), DEFAULT_WIDTH);
        assert!(legacy.compact);
        assert_eq!(legacy.height, 350.0);
    }

    #[test]
    fn divider_drag_updates_native_bounds_and_commits_the_release_position() {
        let ctx = Context::default();
        design::initialize(&ctx, crate::ui::preferences::Theme::Dark, true);
        let mut video = Panel::default();
        let mut prefs = Preferences::default();
        let body = viewport(1200.0, 560.0);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1300.0, 720.0));
        let initial = Placement::calculate(body, &prefs, 1.0, false).unwrap();
        let start = initial.divider.unwrap().center();
        let motion = |dx| egui::Event::PointerMoved(start + vec2(dx, 0.0));
        let button = |dx, pressed| egui::Event::PointerButton {
            pos: start + vec2(dx, 0.0),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut draw = |events| {
            let mut changing = false;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let placement = video.practice_placement(ui, body, &mut prefs, true);
                        video.draw_practice_dock(ui, placement, &mut prefs, &mut []);
                        changing = width_changing(ctx);
                    });
                },
            );
            let bounds = video.bounds.unwrap();
            (bounds.right - bounds.left, changing)
        };
        draw(vec![]);
        draw(vec![motion(0.0)]);
        draw(vec![button(0.0, true)]);
        assert_eq!(draw(vec![motion(-40.0)]), (440, true));
        assert_eq!(
            draw(vec![motion(-62.0), button(-62.0, false)]),
            (462, false)
        );
        assert_eq!(prefs.width(), 462.0);
    }

    #[test]
    fn hiding_and_closing_clear_recording_focus() {
        let mut video = Panel {
            requested: Some("M7lc1UVf-VE".into()),
            dock_focus: true,
            ..Panel::default()
        };
        assert!(video.recording_focused());
        video.pause_and_hide(false);
        assert!(video.is_hidden());
        assert!(video.wants_video());
        video.show_player();
        assert!(!video.recording_focused());
        video.dock_focus = true;
        video.park();
        assert!(!video.recording_focused());
        assert!(!video.wants_video());
    }
}
