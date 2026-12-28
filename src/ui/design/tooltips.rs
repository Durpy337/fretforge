//! Keyboard and pointer help for compact controls.

use eframe::egui::{self, Frame, Id, Key, Margin, RectAlign, Response, Tooltip};

use super::{Type, motion, spacing};

fn keyboard_help() -> Id {
    Id::new("fretforge_help_keyboard")
}

/// Tab reveals help on the focused control. Pointer activity gives control back to hover.
pub(crate) fn update_input(ctx: &egui::Context) {
    let mode = ctx.input(|input| {
        input
            .events
            .iter()
            .filter_map(|event| match event {
                egui::Event::Key {
                    key: Key::Tab,
                    pressed: true,
                    ..
                } => Some(true),
                egui::Event::PointerMoved(_) | egui::Event::PointerButton { .. } => Some(false),
                _ => None,
            })
            .next_back()
    });
    if let Some(mode) = mode {
        ctx.data_mut(|data| data.insert_temp(keyboard_help(), mode));
    }
}

/// Show help with native popup positioning and pointer grace. Call on each rendered frame.
pub(crate) fn show(response: &Response, description: impl Into<String>) {
    show_at(response, description, None);
}

/// Like [`show`], but to the right, for controls stacked in a column.
pub(crate) fn show_beside(response: &Response, description: impl Into<String>) {
    show_at(response, description, Some(RectAlign::RIGHT));
}

fn show_at(response: &Response, description: impl Into<String>, side: Option<RectAlign>) {
    let ctx = &response.ctx;
    let keyboard = response.has_focus()
        && ctx.data(|data| data.get_temp::<bool>(keyboard_help()).unwrap_or(false));
    let pointer = if response.enabled() {
        response.hovered()
    } else {
        response.contains_pointer()
    };
    let active = keyboard || (pointer && Tooltip::should_show_tooltip(response, false));
    let id = response.id.with("visual help");
    let reduced = ctx.style().animation_time == 0.0;
    let now = ctx.input(|i| i.time);
    let alpha = ctx.data_mut(|data| {
        let mut phase = data.get_temp::<Fade>(id);
        let alpha = opacity(&mut phase, active, reduced, now);
        if let Some(phase) = phase {
            data.insert_temp(id, phase);
        } else {
            data.remove::<Fade>(id);
        }
        alpha
    });
    let Some(alpha) = alpha else {
        return;
    };
    if !active {
        ctx.request_repaint();
    }

    let mut tip = Tooltip::for_widget(response).gap(spacing::COMPACT);
    if let Some(side) = side {
        tip.popup = tip.popup.align(side);
    }
    tip.popup = tip.popup.frame(
        Frame::popup(&ctx.style())
            .inner_margin(Margin::symmetric(
                spacing::DEFAULT as i8,
                spacing::COMPACT as i8,
            ))
            .multiply_with_opacity(alpha),
    );
    tip.show(|ui| {
        ui.multiply_opacity(alpha);
        // egui remembers the width of the last tip shown by the same control. Text that is
        // already laid out keeps its own width instead of being squeezed into that one.
        let text = ui.painter().layout(
            description.into(),
            Type::Tooltip.font(),
            ui.visuals().text_color(),
            ui.spacing().tooltip_width,
        );
        ui.label(text);
    });
}

#[derive(Clone, Copy)]
enum Fade {
    Visible,
    Leaving(f64),
}

fn opacity(phase: &mut Option<Fade>, active: bool, reduced: bool, now: f64) -> Option<f32> {
    if active {
        *phase = Some(Fade::Visible);
        return Some(1.0);
    }
    if reduced {
        *phase = None;
        return None;
    }
    let start = match (*phase)? {
        Fade::Visible => {
            *phase = Some(Fade::Leaving(now));
            now
        }
        Fade::Leaving(time) => time,
    };
    let age = (now - start) as f32;
    if age >= motion::TOOLTIP_OUT {
        *phase = None;
        None
    } else {
        Some(1.0 - age / motion::TOOLTIP_OUT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_tip_after_a_short_one_keeps_its_own_width() {
        let ctx = egui::Context::default();
        crate::ui::design::initialize(&ctx, crate::ui::preferences::Theme::Dark, true);
        let mut widest = 0.0_f32;
        for frame in 0..60 {
            let text = if frame < 30 {
                "E3"
            } else {
                "D#2 can't be played on this instrument."
            };
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                time: Some(f64::from(frame) * 0.1),
                events: if frame == 0 {
                    vec![egui::Event::PointerMoved(egui::pos2(100.0, 100.0))]
                } else {
                    Vec::new()
                },
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let area =
                        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 300.0));
                    let mut response = ui.interact(area, Id::new("roll"), egui::Sense::click());
                    response.rect = egui::Rect::from_center_size(
                        egui::pos2(100.0, 100.0),
                        egui::vec2(2.0, 17.0),
                    );
                    show(&response, text);
                });
            });
            for shape in output.shapes {
                if let egui::Shape::Text(shape) = shape.shape
                    && shape.galley.text().starts_with("D#2")
                {
                    assert_eq!(shape.galley.rows.len(), 1);
                    widest = widest.max(shape.galley.size().x);
                }
            }
        }
        assert!(widest > 150.0, "{widest}");
    }

    #[test]
    fn tooltip_fade_stops_and_reduced_motion_dismisses_immediately() {
        let mut phase = None;
        assert_eq!(opacity(&mut phase, false, false, 1.0), None);
        assert_eq!(opacity(&mut phase, true, true, 1.0), Some(1.0));
        assert_eq!(opacity(&mut phase, false, true, 2.0), None);
        assert_eq!(opacity(&mut phase, true, false, 3.0), Some(1.0));
        // After a static hover egui may have been idle for several seconds.
        assert_eq!(opacity(&mut phase, false, false, 8.0), Some(1.0));
        assert!((opacity(&mut phase, false, false, 8.0375).unwrap() - 0.5).abs() < 0.001);
        assert_eq!(opacity(&mut phase, false, false, 8.076), None);
        assert!(phase.is_none());
    }
}
