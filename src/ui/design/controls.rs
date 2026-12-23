//! Styled widgets composed from egui controls and accessible pointer responses.

use eframe::egui::{
    Align2, Button, Color32, DragValue, Frame, Rect, Response, Sense, Stroke, StrokeKind, TextEdit,
    Ui, WidgetInfo, WidgetText, WidgetType, vec2,
};

use super::{Icon, Palette, Type, spacing, tooltips};
use crate::ui::preferences::Theme;

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Primary,
    Secondary,
    Ghost,
    Destructive,
}

pub(crate) fn action(ui: &mut Ui, label: impl Into<WidgetText>, kind: Action) -> Response {
    let palette = Palette::of(ui);
    ui.scope(|ui| {
        let enabled = ui.is_enabled();
        let visuals = ui.visuals_mut();
        for state in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
        ] {
            if !enabled {
                state.fg_stroke.color = palette.disabled;
                state.bg_stroke.color = palette.border;
                state.weak_bg_fill = palette.raised;
                continue;
            }
            match kind {
                Action::Primary => {
                    state.weak_bg_fill = palette.primary;
                    state.fg_stroke.color = palette.on_primary;
                    // Focus uses the high-contrast ink against the solid accent fill.
                    if state.bg_stroke.width == spacing::FOCUS {
                        state.bg_stroke.color = palette.on_primary;
                    }
                }
                Action::Secondary => {}
                Action::Ghost => {
                    if state.weak_bg_fill == palette.raised {
                        state.weak_bg_fill = Color32::TRANSPARENT;
                        state.bg_stroke.color = Color32::TRANSPARENT;
                    }
                }
                Action::Destructive => {
                    state.fg_stroke.color = palette.error;
                    if state.bg_stroke.width == spacing::BORDER {
                        state.bg_stroke.color = palette.error;
                    }
                }
            }
        }
        if enabled && matches!(kind, Action::Primary) {
            visuals.widgets.hovered.weak_bg_fill =
                palette.primary.lerp_to_gamma(palette.text, 0.11);
            visuals.widgets.active.weak_bg_fill = palette.primary.lerp_to_gamma(palette.text, 0.17);
        }
        ui.add(Button::new(label).min_size(vec2(0.0, spacing::CONTROL)))
    })
    .inner
}

pub(crate) fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    help: &str,
    width: f32,
    selected: Option<bool>,
) -> Response {
    let button = Button::new("")
        .selected(selected.unwrap_or(false))
        .corner_radius(spacing::NAV_RADIUS);
    let response = ui.add_sized([width, spacing::COMPACT_CONTROL], button);
    response.widget_info(|| match selected {
        Some(selected) => {
            WidgetInfo::selected(WidgetType::Checkbox, response.enabled(), selected, label)
        }
        None => WidgetInfo::labeled(WidgetType::Button, response.enabled(), label),
    });
    if ui.is_rect_visible(response.rect) {
        let p = Palette::of(ui);
        let ink = if !response.enabled() {
            p.disabled
        } else if selected == Some(true) {
            p.accent
        } else {
            p.text
        };
        icon.paint(ui.painter(), response.rect.center(), spacing::ICON, ink);
        if response.has_focus() {
            focus(ui, response.rect.shrink(1.0));
        }
    }
    tooltips::show(&response, help);
    response
}

/// Uses egui's keyboard click handling and exposes the checked state to AccessKit.
pub(crate) fn switch(ui: &mut Ui, checked: &mut bool, label: &str, help: &str) -> Response {
    let palette = Palette::of(ui);
    let text = ui
        .painter()
        .layout_no_wrap(label.into(), Type::Body.font(), palette.text);
    let (rect, mut response) = ui.allocate_exact_size(
        vec2(
            36.0 + spacing::DEFAULT + text.size().x,
            spacing::COMPACT_CONTROL,
        ),
        Sense::click(),
    );
    if response.clicked() {
        *checked = !*checked;
        response.mark_changed();
    }
    response.widget_info(|| {
        WidgetInfo::selected(WidgetType::Checkbox, response.enabled(), *checked, label)
    });
    if ui.is_rect_visible(rect) {
        let center = rect.left_center() + vec2(18.0, 0.0);
        let rail = Rect::from_center_size(center, vec2(36.0, 20.0));
        let bg = if *checked {
            palette.primary
        } else {
            palette.raised
        };
        let fg = if *checked {
            palette.on_primary
        } else {
            palette.secondary
        };
        let outline = if response.hovered() {
            palette.accent
        } else {
            palette.outline
        };
        ui.painter().rect(
            rail,
            10,
            bg,
            Stroke::new(spacing::BORDER, outline),
            StrokeKind::Inside,
        );
        let ease = if ui.style().animation_time == 0.0 {
            0.0
        } else {
            super::motion::SELECTION
        };
        let travel = ui.ctx().animate_bool_with_time_and_easing(
            response.id.with("switch"),
            *checked,
            ease,
            eframe::egui::emath::easing::cubic_out,
        );
        ui.painter()
            .circle_filled(center + vec2(-8.0 + 16.0 * travel, 0.0), 6.0, fg);
        ui.painter().galley(
            rect.left_center() + vec2(36.0 + spacing::DEFAULT, -text.size().y / 2.0),
            text,
            palette.text,
        );
        if response.has_focus() {
            focus(ui, rect);
        }
    }
    tooltips::show(&response, help);
    response
}

fn focus(ui: &Ui, rect: Rect) {
    ui.painter().rect_stroke(
        rect,
        spacing::CONTROL_RADIUS,
        Stroke::new(spacing::FOCUS, Palette::of(ui).accent),
        StrokeKind::Inside,
    );
}

pub(crate) fn segments<T: Copy + PartialEq>(ui: &mut Ui, value: &mut T, choices: &[(T, &str)]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = spacing::XS;
        for &(option, label) in choices {
            ui.selectable_value(value, option, label);
        }
    });
}

pub(crate) fn dark_light(ui: &mut Ui, theme: &mut Theme) {
    segments(ui, theme, &[(Theme::Dark, "Dark"), (Theme::Light, "Light")]);
}

pub(crate) fn text_field(value: &mut String) -> TextEdit<'_> {
    TextEdit::singleline(value)
        .min_size(vec2(0.0, spacing::COMPACT_CONTROL))
        .vertical_align(eframe::egui::Align::Center)
}

pub(crate) fn search<'a>(value: &'a mut String, hint: &'a str) -> TextEdit<'a> {
    text_field(value).hint_text(hint)
}

pub(crate) fn checkbox(ui: &mut Ui, checked: &mut bool, label: &str) -> Response {
    ui.scope(|ui| {
        let states = &mut ui.visuals_mut().widgets;
        for state in [
            &mut states.inactive,
            &mut states.hovered,
            &mut states.active,
        ] {
            state.corner_radius = 3.into();
        }
        ui.checkbox(checked, label)
    })
    .inner
}

pub(crate) fn numeric(value: &mut f64) -> DragValue<'_> {
    DragValue::new(value).min_decimals(1).max_decimals(3)
}

#[derive(Clone, Copy)]
pub(crate) enum Status {
    Success,
    Information,
    Warning,
    Error,
}

pub(crate) fn badge(ui: &mut Ui, status: Status, label: &str) {
    let p = Palette::of(ui);
    let (icon, fg, bg) = match status {
        Status::Success => (Icon::Check, p.success, p.playback_tint),
        Status::Information => (Icon::Info, p.accent, p.selected),
        Status::Warning => (Icon::Warning, p.warning, p.card),
        Status::Error => (Icon::Error, p.error, p.card),
    };
    Frame::new()
        .fill(bg)
        .corner_radius(spacing::SMALL_RADIUS)
        .inner_margin(eframe::egui::Margin::symmetric(
            spacing::COMPACT as i8,
            spacing::XS as i8,
        ))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(
                    vec2(spacing::ICON_SMALL, spacing::ICON_SMALL),
                    Sense::hover(),
                );
                icon.paint(ui.painter(), rect.center(), spacing::ICON_SMALL, fg);
                ui.label(Type::Secondary.text(label).color(fg));
            });
        });
}

pub(crate) fn card(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    let p = Palette::of(ui);
    Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(spacing::BORDER, p.subtle_divider))
        .corner_radius(spacing::CARD_RADIUS)
        .inner_margin(spacing::CARD_PADDING)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            content(ui);
        });
    ui.add_space(spacing::COMPACT);
}

/// Pair with a name or status string that includes "unsaved changes".
pub(crate) fn dirty_dot(ui: &Ui, painter: &eframe::egui::Painter, center: eframe::egui::Pos2) {
    painter.circle_filled(center, 3.2, Palette::of(ui).accent);
}

pub(crate) fn icon_sample(ui: &mut Ui, icon: Icon, label: &str, size: f32) {
    let (rect, response) = ui.allocate_exact_size(
        vec2(spacing::PROMINENT_CONTROL, spacing::PROMINENT_CONTROL),
        Sense::focusable_noninteractive(),
    );
    icon.paint(
        ui.painter(),
        rect.center_top() + vec2(0.0, size * 0.5),
        size,
        Palette::of(ui).secondary,
    );
    ui.painter().text(
        rect.center_bottom(),
        Align2::CENTER_BOTTOM,
        label,
        Type::Secondary.font(),
        Palette::of(ui).text,
    );
    if response.has_focus() {
        focus(ui, rect);
    }
    tooltips::show(&response, label);
}

pub(crate) fn tab_surface(
    paint: &eframe::egui::Painter,
    rect: Rect,
    p: Palette,
    active: bool,
    hovered: bool,
    focused: bool,
) {
    let corners = eframe::egui::CornerRadius {
        nw: spacing::TAB_RADIUS,
        ne: spacing::TAB_RADIUS,
        sw: 0,
        se: 0,
    };
    let bg = if hovered {
        p.raised
    } else if active {
        p.canvas
    } else {
        p.panel
    };
    paint.rect_filled(rect, corners, bg);
    if active {
        paint.line_segment(
            [
                rect.left_top() + vec2(spacing::DEFAULT, 1.0),
                rect.right_top() + vec2(-spacing::DEFAULT, 1.0),
            ],
            Stroke::new(spacing::FOCUS, p.accent),
        );
    } else {
        paint.line_segment(
            [
                rect.right_top() + vec2(-0.5, spacing::DEFAULT),
                rect.right_bottom() - vec2(0.5, spacing::SMALL),
            ],
            Stroke::new(spacing::BORDER, p.divider),
        );
    }
    if focused {
        paint.rect_stroke(
            rect.shrink(2.0),
            corners,
            Stroke::new(spacing::FOCUS, p.accent),
            StrokeKind::Inside,
        );
    }
}

/// A flat shell control with a native focus target and a custom foreground.
pub(crate) fn chrome_button(
    ui: &mut Ui,
    label: &str,
    size: eframe::egui::Vec2,
    selected: Option<bool>,
    paint: impl FnOnce(&Response, Color32),
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| match selected {
        Some(active) => WidgetInfo::selected(
            WidgetType::SelectableLabel,
            response.enabled(),
            active,
            label,
        ),
        None => WidgetInfo::labeled(WidgetType::Button, response.enabled(), label),
    });
    consume_keyboard_activation(&response);
    if ui.is_rect_visible(rect) {
        let p = Palette::of(ui);
        let active = selected == Some(true);
        let fill = if response.is_pointer_button_down_on() || active {
            p.selected
        } else if response.hovered() {
            p.raised
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, spacing::NAV_RADIUS, fill);
        if response.has_focus() {
            focus(ui, rect.shrink(1.0));
        }
        paint(
            &response,
            if active {
                p.accent
            } else if response.hovered() {
                p.text
            } else {
                p.secondary
            },
        );
    }
    response
}

/// egui accepts Space for a focused button without consuming the global key event.
pub(crate) fn consume_keyboard_activation(response: &Response) {
    if response.clicked()
        && response.has_focus()
        && !response.clicked_by(eframe::egui::PointerButton::Primary)
    {
        response.ctx.input_mut(|input| {
            input.consume_key(eframe::egui::Modifiers::NONE, eframe::egui::Key::Space);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{self, Context, Event, Key, Modifiers, RawInput};

    #[test]
    fn keyboard_activation_does_not_also_toggle_playback() {
        let ctx = Context::default();
        let _ = ctx.run(RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                chrome_button(ui, "Toggle sidebar", vec2(32.0, 32.0), None, |_, _| {})
                    .request_focus();
            });
        });
        let _ = ctx.run(
            RawInput {
                events: vec![Event::Key {
                    key: Key::Space,
                    physical_key: Some(Key::Space),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let response =
                        chrome_button(ui, "Toggle sidebar", vec2(32.0, 32.0), None, |_, _| {});
                    assert!(response.clicked());
                    assert!(!ctx.input(|input| input.key_pressed(Key::Space)));
                });
            },
        );
    }
}
