//! Lists with two lines of text per row, shared by songs and search results.

use eframe::egui::{
    Color32, Key, Modifiers, Rect, Response, ScrollArea, Sense, Ui, WidgetInfo, WidgetType, pos2,
    vec2,
};

use super::{Palette, Type, controls, spacing, text_in};

pub(crate) const ROW_HEIGHT: f32 = 46.0;

/// A row that can be pressed. `name` is its accessible name and `paint` draws its content.
pub(crate) fn rich_row(
    ui: &mut Ui,
    selected: bool,
    name: &str,
    paint: impl FnOnce(&Ui, Rect),
) -> Response {
    let size = vec2(ui.available_width(), ROW_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(WidgetType::Button, response.enabled(), selected, name)
    });
    super::no_sweep(&response);
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let p = Palette::of(ui);
    let fill = if selected {
        p.selected
    } else if response.hovered() {
        p.raised
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, spacing::SMALL_RADIUS, fill);
    if selected {
        let bar = Rect::from_min_size(rect.min + vec2(0.0, 7.0), vec2(3.0, ROW_HEIGHT - 14.0));
        ui.painter().rect_filled(bar, 1, p.accent);
    }
    paint(ui, rect);
    if response.has_focus() {
        controls::focus(ui, rect);
    }
    response
}

/// A title with a quieter line below it.
pub(crate) fn two_lines(ui: &Ui, rect: Rect, title: &str, detail: &str) {
    let p = Palette::of(ui);
    let (top, bottom) = rect
        .shrink2(vec2(0.0, 5.0))
        .split_top_bottom_at_fraction(0.5);
    text_in(ui, top, Type::Button, title, p.text);
    text_in(ui, bottom, Type::Secondary, detail, p.secondary);
}

/// A scrolling list of [`rich_row`]s. Returns the row that was pressed or reached with the arrow
/// keys. `focus` is the row that should take the keyboard focus next.
pub(crate) fn rows(
    ui: &mut Ui,
    id: &str,
    height: f32,
    count: usize,
    focus: &mut Option<usize>,
    reset_scroll: bool,
    mut row: impl FnMut(&mut Ui, usize) -> Response,
) -> Option<usize> {
    let mut picked = None;
    let mut list = ScrollArea::vertical()
        .id_salt(id)
        .max_height(height)
        .auto_shrink([false, false]);
    if reset_scroll {
        list = list.vertical_scroll_offset(0.0);
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = spacing::XS;
        super::overlay_scroll(ui);
        list.show_rows(ui, ROW_HEIGHT, count, |ui, visible| {
            let stride = ROW_HEIGHT + ui.spacing().item_spacing.y;
            let first = ui.cursor().min.y - visible.start as f32 * stride;
            for index in visible {
                let response = row(ui, index);
                if response.clicked() {
                    picked = Some(index);
                }
                if *focus == Some(index) {
                    response.request_focus();
                    *focus = None;
                } else if response.has_focus() {
                    let next = ui.input_mut(|input| {
                        if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                            index.checked_sub(1)
                        } else if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                            Some(index + 1)
                        } else {
                            None
                        }
                    });
                    if let Some(next) = next.filter(|&next| next < count) {
                        *focus = Some(next);
                        picked = Some(next);
                        ui.ctx().request_repaint();
                    }
                }
            }
            if let Some(index) = *focus {
                let top = pos2(ui.min_rect().left(), first + index as f32 * stride);
                ui.scroll_to_rect(Rect::from_min_size(top, vec2(1.0, ROW_HEIGHT)), None);
            }
        });
    });
    picked
}
