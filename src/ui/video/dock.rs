//! App-local player sizing and the bottom player outside Practice and Composer.
mod practice;

use eframe::egui::{
    self, Context, CursorIcon, Frame, Id, Margin, Rect, Sense, TopBottomPanel, Vec2, WidgetInfo,
    WidgetType,
};
pub(in crate::ui) use practice::{Placement, width_changing};
use serde::{Deserialize, Serialize};

use super::{Bounds, Panel};

const ASPECT: f32 = 16.0 / 9.0;
const DEFAULT_HEIGHT: f32 = 270.0;
const COMPACT_HEIGHT: f32 = 216.0;
// Leave room for physical-pixel rounding above YouTube's 200 CSS pixel minimum.
const MIN_HEIGHT: f32 = 202.0;
const MAX_HEIGHT: f32 = 600.0;
const DIVIDER_HEIGHT: f32 = 10.0;
const PREFERRED_WORKSPACE_HEIGHT: f32 = 160.0;
const MARGIN: i8 = 6;

#[derive(Deserialize, Serialize)]
#[serde(default)]
pub(in crate::ui) struct Preferences {
    height: f32,
    compact: bool,
    width: f32,
    practice_sync_open: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            height: DEFAULT_HEIGHT,
            compact: false,
            width: practice::DEFAULT_WIDTH,
            practice_sync_open: true,
        }
    }
}

impl Preferences {
    pub(in crate::ui) fn open_practice_tools(&mut self) {
        self.practice_sync_open = true;
    }

    fn preferred(&self) -> f32 {
        if self.compact {
            COMPACT_HEIGHT
        } else if self.height.is_finite() {
            self.height.clamp(MIN_HEIGHT, MAX_HEIGHT)
        } else {
            DEFAULT_HEIGHT
        }
    }

    fn drag(&mut self, effective: f32, delta: f32, maximum: f32) {
        self.height = (effective - delta).clamp(MIN_HEIGHT, maximum);
        self.compact = false;
    }
}

fn maximum_height(available: Vec2, chrome: f32, css_scale: f32) -> f32 {
    let picture_space = available.y - chrome;
    // Prefer leaving a usable notation region, but keep the minimum player
    // viewport if the shorter window still has room for it.
    let height = (picture_space - PREFERRED_WORKSPACE_HEIGHT)
        .max(MIN_HEIGHT * css_scale)
        .min(picture_space);
    (height / css_scale)
        .min((available.x - 2.0 * f32::from(MARGIN)) / (ASPECT * css_scale))
        .min(MAX_HEIGHT)
}

impl Panel {
    pub(in crate::ui) fn dock(&mut self, ctx: &Context, preferences: &mut Preferences) {
        self.dock_focus = false;
        self.dock_drawn = true;
        let viewport = ctx.available_rect();
        let pixel_scale = ctx.pixels_per_point();
        let css_scale = ctx
            .input(|input| input.viewport().native_pixels_per_point)
            .unwrap_or(pixel_scale)
            / pixel_scale;
        let spacing = &ctx.style().spacing;
        let chrome = 2.0 * f32::from(MARGIN)
            + DIVIDER_HEIGHT
            + spacing.interact_size.y
            + 2.0 * spacing.item_spacing.y;
        let maximum = maximum_height(viewport.size(), chrome, css_scale);
        if maximum < MIN_HEIGHT {
            return;
        }

        let divider_id = Id::new("youtube_player_divider");
        // Read the registered divider before laying out the panel so both its
        // WebView bounds and the remaining CentralPanel follow the same frame.
        if let Some(response) = ctx.read_response(divider_id) {
            if response.double_clicked() {
                preferences.height = DEFAULT_HEIGHT;
                preferences.compact = false;
            } else if response.dragged() && response.drag_delta().y != 0.0 {
                preferences.drag(
                    preferences.preferred().min(maximum),
                    response.drag_delta().y / css_scale,
                    maximum,
                );
            }
        }
        let height = preferences.preferred().min(maximum) * css_scale;
        TopBottomPanel::bottom("recording_player")
            .frame(
                Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(Margin::same(MARGIN)),
            )
            .exact_height(height + chrome)
            .show(ctx, |ui| {
                let (divider, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), DIVIDER_HEIGHT),
                    Sense::hover(),
                );
                let response = ui
                    .interact(divider, divider_id, Sense::click_and_drag())
                    .on_hover_and_drag_cursor(CursorIcon::ResizeVertical)
                    .on_hover_text("Drag to resize the player. Double-click to restore 480 × 270.");
                response.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Other, true, "Resize YouTube player")
                });
                crate::ui::design::focus::keep(&response);
                let ink = if response.has_focus() {
                    ui.visuals().selection.stroke
                } else if response.hovered() || response.dragged() {
                    ui.visuals().widgets.hovered.fg_stroke
                } else {
                    ui.visuals().widgets.noninteractive.bg_stroke
                };
                ui.painter()
                    .hline(divider.x_range(), divider.center().y, ink);
                ui.painter().hline(
                    divider.center().x - 16.0..=divider.center().x + 16.0,
                    divider.center().y,
                    (2.0, ui.visuals().weak_text_color()),
                );
                ui.horizontal(|ui| {
                    if let Some(player) = &self.player
                        && ui.button("Focus player").clicked()
                    {
                        player.host.focus();
                    }
                    if ui
                        .button(if preferences.compact {
                            "Restore size"
                        } else {
                            "Compact player"
                        })
                        .on_hover_text(
                            "Switch between the compact 384 × 216 player and your preferred size.",
                        )
                        .clicked()
                    {
                        preferences.compact = !preferences.compact;
                        ctx.request_repaint();
                    }
                    if self.is_pausing() {
                        ui.small("Pausing to hide…");
                    } else if ui.button("Hide player").clicked() {
                        self.pause_and_hide(false);
                        ctx.request_repaint();
                    }
                });
                let (_, picture) = ui.allocate_space(egui::vec2(ui.available_width(), height));
                let rect =
                    Rect::from_center_size(picture.center(), egui::vec2(ASPECT * height, height));
                ui.painter().rect_filled(rect, 0.0, egui::Color32::BLACK);
                self.bounds = Some(Bounds::from_points(rect, pixel_scale));
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_and_compact_keep_the_same_aspect_at_native_scale() {
        let mut prefs = Preferences::default();
        let viewport = egui::vec2(1100.0, 700.0);
        for scale in [1.0, 1.25, 1.5] {
            let maximum = maximum_height(viewport, 48.0, scale);
            assert!(maximum >= prefs.preferred());
            let height = prefs.preferred() * scale;
            assert_eq!(height * ASPECT, 480.0 * scale);
        }
        prefs.compact = true;
        assert_eq!(prefs.preferred() * ASPECT, 384.0);
        assert!(prefs.preferred() >= MIN_HEIGHT);
    }

    #[test]
    fn drag_clamps_and_does_not_save_a_temporary_window_constraint() {
        let mut prefs = Preferences {
            height: 400.0,
            compact: false,
            ..Preferences::default()
        };
        let maximum = maximum_height(egui::vec2(760.0, 430.0), 48.0, 1.0);
        assert!(maximum > MIN_HEIGHT && maximum < prefs.preferred());
        assert_eq!(prefs.height, 400.0);
        prefs.drag(maximum, -500.0, maximum);
        assert_eq!(prefs.preferred(), maximum);
        prefs.drag(maximum, 500.0, maximum);
        assert_eq!(prefs.preferred(), MIN_HEIGHT);
        assert!(maximum_height(egui::vec2(410.0, 220.0), 48.0, 1.0) < MIN_HEIGHT);
        let serialized = serde_json::to_string(&prefs).unwrap();
        let restored: Preferences = serde_json::from_str(&serialized).unwrap();
        assert_eq!(restored.preferred(), MIN_HEIGHT);
        let old_preferences: Preferences = serde_json::from_str("{}").unwrap();
        assert_eq!(old_preferences.preferred(), DEFAULT_HEIGHT);
    }
}
