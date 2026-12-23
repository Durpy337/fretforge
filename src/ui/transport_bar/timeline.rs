//! A native slider with a temporary pointer preview. Only a committed edit seeks.
use eframe::egui::{self, Color32, PointerButton, Rect, Slider, Stroke, Ui, pos2};

use crate::ui::design::{Palette, tooltips};

#[derive(Clone, Copy)]
pub(super) struct LoopRange {
    pub a: f64,
    pub b: f64,
    pub enabled: bool,
}

pub(super) fn show(
    ui: &mut Ui,
    width: f32,
    position: f64,
    end: f64,
    requested: Option<f64>,
    enabled: bool,
    bounds: Option<LoopRange>,
) -> Option<f64> {
    let id = ui.make_persistent_id("transport scrub");
    let draft = ui.ctx().data(|data| data.get_temp::<f64>(id));
    let mut value = draft.or(requested).unwrap_or(position).clamp(0.0, end);
    ui.scope(|ui| {
        let p = Palette::of(ui);
        ui.spacing_mut().slider_width = width;
        ui.spacing_mut().slider_rail_height = 4.0;
        ui.spacing_mut().interact_size.y = 28.0;
        let style = ui.visuals_mut();
        for widget in [
            &mut style.widgets.noninteractive,
            &mut style.widgets.inactive,
            &mut style.widgets.hovered,
            &mut style.widgets.active,
        ] {
            widget.bg_fill = Color32::TRANSPARENT;
            widget.fg_stroke = Stroke::NONE;
        }
        let range = if end > 0.0 { end } else { 1.0 };
        let response = ui.add_enabled(
            enabled && end > 0.0,
            Slider::new(&mut value, 0.0..=range)
                .show_value(false)
                .smart_aim(false)
                .handle_shape(egui::style::HandleShape::Circle)
                .trailing_fill(false),
        );
        response.widget_info(|| {
            egui::WidgetInfo::slider(response.enabled(), value, "Playback timeline")
        });

        let rect = response.rect;
        let inset = rect.height() / 2.5;
        let left = rect.left() + inset;
        let right = (rect.right() - inset).max(left + 1.0);
        let x_at =
            |seconds: f64| egui::lerp(left..=right, (seconds / range).clamp(0.0, 1.0) as f32);
        let y = rect.center().y;
        let rail = |to| Rect::from_min_max(pos2(left, y - 2.0), pos2(to, y + 2.0));
        ui.painter().rect_filled(rail(right), 2, p.border);
        if value > 0.0 {
            ui.painter().rect_filled(rail(x_at(value)), 2, p.accent);
        }
        if let Some(bounds) = bounds.filter(|b| b.a < b.b && end > 0.0) {
            let ink = if bounds.enabled {
                p.playback
            } else {
                p.secondary
            };
            let [a, b] = [x_at(bounds.a), x_at(bounds.b)];
            ui.painter().line_segment(
                [pos2(a, y + 7.0), pos2(b, y + 7.0)],
                Stroke::new(2.0_f32, ink),
            );
            for x in [a, b] {
                ui.painter().line_segment(
                    [pos2(x, y + 4.0), pos2(x, y + 10.0)],
                    Stroke::new(1.5_f32, ink),
                );
            }
        }
        if end > 0.0 {
            ui.painter().circle_filled(
                pos2(x_at(value), y),
                if response.hovered() { 6.0 } else { 5.0 },
                if requested.is_some() {
                    p.marker
                } else if enabled {
                    p.accent
                } else {
                    p.tertiary
                },
            );
        }
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect.shrink(1.0),
                6,
                Stroke::new(2.0_f32, p.accent),
                egui::StrokeKind::Inside,
            );
        }
        if requested.is_some() {
            tooltips::show(
                &response,
                "Requested seek. Waiting for the player to confirm.",
            );
        } else if let Some(pointer) = response.hover_pos().filter(|_| enabled) {
            let moment = f64::from(((pointer.x - left) / (right - left)).clamp(0.0, 1.0)) * end;
            tooltips::show(&response, format!("Seek to {}", timestamp(moment, true)));
        } else {
            tooltips::show(
                &response,
                if enabled {
                    "Playback timeline. Use arrow keys to seek."
                } else {
                    "Playback timeline unavailable."
                },
            );
        }
        let pointer = response.is_pointer_button_down_on() || response.dragged();
        let released = draft.is_some()
            && response.drag_stopped_by(PointerButton::Primary)
            && ui.input(|i| i.focused);
        let (next, seek) = seek_gesture(
            response.enabled(),
            pointer,
            released,
            response.changed(),
            value,
        );
        ui.ctx().data_mut(|data| {
            if let Some(value) = next {
                data.insert_temp(id, value);
            } else {
                data.remove::<f64>(id);
            }
        });
        seek
    })
    .inner
}

fn seek_gesture(
    enabled: bool,
    down: bool,
    released: bool,
    changed: bool,
    value: f64,
) -> (Option<f64>, Option<f64>) {
    if !enabled {
        (None, None)
    } else if released {
        (None, Some(value))
    } else if down {
        (Some(value), None)
    } else if changed {
        (None, Some(value))
    } else {
        (None, None)
    }
}

pub(super) fn timestamp(seconds: f64, precise: bool) -> String {
    let ms = (seconds.max(0.0) * 1000.0).floor() as u64;
    let s = ms / 1000;
    let base = if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    };
    if precise {
        format!("{base}.{:03}", ms % 1000)
    } else {
        base
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_previews_then_commits_once_and_keyboard_commits_immediately() {
        assert_eq!(
            seek_gesture(true, true, false, true, 8.1),
            (Some(8.1), None)
        );
        assert_eq!(
            seek_gesture(true, true, false, true, 9.2),
            (Some(9.2), None)
        );
        assert_eq!(
            seek_gesture(true, false, true, false, 9.2),
            (None, Some(9.2))
        );
        assert_eq!(seek_gesture(true, false, false, false, 9.2), (None, None));
        assert_eq!(
            seek_gesture(true, false, false, true, 2.0),
            (None, Some(2.0))
        );
        assert_eq!(seek_gesture(false, false, true, true, 9.2), (None, None));
    }

    #[test]
    fn timestamps_keep_clock_units() {
        assert_eq!(timestamp(0.0, false), "0:00");
        assert_eq!(timestamp(752.0, false), "12:32");
        assert_eq!(timestamp(3872.0, false), "1:04:32");
        assert_eq!(timestamp(1.25, true), "0:01.250");
    }
}
