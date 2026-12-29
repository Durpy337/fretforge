//! The shared header paints the caption controls. Windows owns the window frame behavior.

#[cfg(windows)]
mod windows;

use eframe::egui::{self, Color32, Context, Rect, Ui, ViewportCommand, vec2};

use super::design::{self, Icon, Palette};

const BUTTON_WIDTH: f32 = 46.0;
pub(super) const DRAG_RESERVE: f32 = 52.0;

#[derive(Default)]
pub(super) struct Chrome {
    #[cfg(windows)]
    native: Option<windows::Chrome>,
}

impl Chrome {
    pub fn new(_context: &eframe::CreationContext<'_>) -> Self {
        Self {
            #[cfg(windows)]
            native: windows::Chrome::attach(_context),
        }
    }

    pub fn width(&self) -> f32 {
        if self.active() {
            3.0 * BUTTON_WIDTH
        } else {
            0.0
        }
    }

    /// Whether the header draws the window buttons, which reach into the corner.
    pub fn active(&self) -> bool {
        #[cfg(windows)]
        return self.native.is_some();
        #[cfg(not(windows))]
        false
    }

    pub fn clear_regions(&self) {
        #[cfg(windows)]
        if let Some(native) = &self.native {
            native.regions(None, None, 1.0);
        }
    }

    pub fn minimized(&self, ctx: &Context) -> bool {
        #[cfg(windows)]
        if let Some(native) = &self.native {
            return native.minimized();
        }
        ctx.input(|input| input.viewport().minimized.unwrap_or(false))
    }

    pub fn show(&self, ui: &mut Ui, height: f32, drag_space: Rect, enabled: bool) -> bool {
        if !self.active() {
            return false;
        }
        let ctx = ui.ctx().clone();
        let (maximized, hover) = self.maximize_state(&ctx);
        let (label, icon) = if maximized {
            ("Restore window", Icon::WindowRestore)
        } else {
            ("Maximize window", Icon::WindowMaximize)
        };
        let palette = Palette::of(ui);
        ui.spacing_mut().item_spacing.x = 0.0;
        let minimize = caption_button(
            ui,
            "Minimize window",
            Icon::WindowMinimize,
            height,
            false,
            palette,
        );
        if minimize.clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
        let maximize = caption_button(ui, label, icon, height, hover && enabled, palette);
        if maximize.clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        }
        let close_button =
            caption_button(ui, "Close FretForge", Icon::Close, height, false, palette);
        let clear = !enabled
            || !ui.is_enabled()
            || ctx.memory(|memory| memory.top_modal_layer().is_some())
            || egui::Popup::is_any_open(&ctx)
            || ctx.dragged_id().is_some();
        if !clear {
            self.publish(&ctx, drag_space, maximize.rect);
        }
        close_button.clicked()
    }

    fn maximize_state(&self, ctx: &Context) -> (bool, bool) {
        #[cfg(windows)]
        if let Some(native) = &self.native {
            return (native.maximized(), native.maximize_hovered());
        }
        (
            ctx.input(|input| input.viewport().maximized.unwrap_or(false)),
            false,
        )
    }

    fn publish(&self, _ctx: &Context, _drag: Rect, _maximize: Rect) {
        #[cfg(windows)]
        if let Some(native) = &self.native {
            native.regions(Some(_drag), Some(_maximize), _ctx.pixels_per_point());
        }
    }
}

/// A window button as tall as the header, so the edges of the screen belong to it.
pub(super) fn caption_button(
    ui: &mut Ui,
    label: &str,
    icon: Icon,
    height: f32,
    native_hover: bool,
    palette: Palette,
) -> egui::Response {
    let painter = ui.painter().clone();
    let response = design::chrome(
        ui,
        label,
        vec2(BUTTON_WIDTH, height),
        None,
        design::Chrome::Text,
        |response, color| {
            let rect = response.rect;
            let hovered = response.hovered() && response.enabled();
            let ink = if matches!(icon, Icon::Close) && hovered {
                painter.rect_filled(rect, 0, Color32::from_rgb(191, 41, 54));
                Color32::WHITE
            } else if native_hover || hovered {
                let pressed = response.is_pointer_button_down_on();
                let fill = if pressed {
                    palette.selected
                } else {
                    palette.raised
                };
                painter.rect_filled(rect, 0, fill);
                palette.text
            } else {
                color
            };
            icon.paint(&painter, rect.center(), 16.0, ink);
        },
    );
    design::tooltips::show(&response, label);
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, RawInput, pos2};

    #[test]
    fn a_window_button_reaches_the_edges_of_the_header() {
        let ctx = Context::default();
        design::initialize(&ctx, crate::ui::preferences::Theme::Dark, true);
        let mut corner = false;
        for _ in 0..3 {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 200.0))),
                events: vec![Event::PointerMoved(pos2(299.0, 0.0))],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::TopBottomPanel::top("bar")
                    .exact_height(50.0)
                    .frame(egui::Frame::new())
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.set_height(50.0);
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.add_space(300.0 - BUTTON_WIDTH);
                            let palette = Palette::of(ui);
                            let close =
                                caption_button(ui, "Close", Icon::Close, 50.0, false, palette);
                            corner = close.hovered();
                        });
                    });
            });
        }
        assert!(corner);
    }
}
