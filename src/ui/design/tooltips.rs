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
        ui.label(Type::Tooltip.text(description));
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
