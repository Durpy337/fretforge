//! Styled widgets composed from egui controls and accessible pointer responses.

use eframe::egui::{
    Align2, Button, Color32, ComboBox, DragValue, Frame, Rect, Response, Sense, Stroke, StrokeKind,
    TextEdit, Ui, WidgetInfo, WidgetText, WidgetType, vec2,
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
    action_sized(ui, label, kind, 0.0)
}

/// An action button that is at least `width` wide.
pub(crate) fn action_sized(
    ui: &mut Ui,
    label: impl Into<WidgetText>,
    kind: Action,
    width: f32,
) -> Response {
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
        let button = Button::new(label).min_size(vec2(0.0, spacing::CONTROL));
        if width > 0.0 {
            ui.add_sized([width, spacing::CONTROL], button)
        } else {
            ui.add(button)
        }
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

/// A full-width setting with its label on the left and the switch on the right.
pub(crate) fn switch_row(ui: &mut Ui, checked: &mut bool, label: &str, help: &str) -> Response {
    let p = Palette::of(ui);
    let (rect, mut response) = ui.allocate_exact_size(
        vec2(ui.available_width(), spacing::COMPACT_CONTROL),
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
        let ink = if response.enabled() {
            p.text
        } else {
            p.disabled
        };
        row_text(ui, rect, label, ink, rect.width() - 44.0);
        paint_switch(
            ui,
            rect.right_center() - vec2(18.0, 0.0),
            *checked,
            response.enabled(),
            response.hovered(),
        );
        if response.has_focus() {
            focus(ui, rect);
        }
    }
    tooltips::show(&response, help);
    response
}

fn paint_switch(ui: &Ui, center: eframe::egui::Pos2, checked: bool, enabled: bool, hovered: bool) {
    let p = Palette::of(ui);
    let rail = Rect::from_center_size(center, vec2(36.0, 20.0));
    let (bg, fg) = match (checked, enabled) {
        (true, true) => (p.primary, p.on_primary),
        (true, false) => (p.border, p.secondary),
        (false, true) => (p.raised, p.secondary),
        (false, false) => (p.raised, p.disabled),
    };
    let outline = if hovered { p.accent } else { p.outline };
    ui.painter().rect(
        rail,
        10,
        bg,
        Stroke::new(spacing::BORDER, outline),
        StrokeKind::Inside,
    );
    let x = if checked {
        rail.right() - 10.0
    } else {
        rail.left() + 10.0
    };
    ui.painter()
        .circle_filled(eframe::egui::pos2(x, center.y), 6.0, fg);
}

/// Left-aligned, vertically centered text that is shortened instead of overflowing.
fn row_text(ui: &Ui, rect: Rect, text: &str, ink: Color32, width: f32) {
    let galley = WidgetText::from(Type::Body.text(text).color(ink)).into_galley(
        ui,
        Some(eframe::egui::TextWrapMode::Truncate),
        width.max(0.0),
        Type::Body.font(),
    );
    let top = rect.left_center() - vec2(0.0, galley.size().y / 2.0);
    ui.painter().galley(top, galley, ink);
}

/// A label on the left with its control on the right.
pub(crate) fn field_row(
    ui: &mut Ui,
    label: &str,
    add: impl FnOnce(&mut Ui) -> Response,
) -> Response {
    let height = ui.spacing().interact_size.y;
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), height),
        eframe::egui::Layout::left_to_right(eframe::egui::Align::Center),
        |ui| {
            ui.set_min_height(height);
            let label = ui.label(Type::Body.text(label));
            ui.with_layout(
                eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                add,
            )
            .inner
            .labelled_by(label.id)
        },
    )
    .inner
}

/// A labeled drop-down list with its label on the left.
pub(crate) fn combo(
    ui: &mut Ui,
    label: &str,
    selected: impl Into<WidgetText>,
    options: impl FnOnce(&mut Ui),
) -> Response {
    field_row(ui, label, |ui| {
        let width = ui.available_width().min(240.0);
        ComboBox::from_id_salt(label)
            .selected_text(selected)
            .width(width)
            .truncate()
            .show_ui(ui, options)
            .response
    })
}

/// A compact on or off choice. `name` is its accessible name.
pub(crate) fn tile(
    ui: &mut Ui,
    selected: bool,
    text: &str,
    name: &str,
    size: eframe::egui::Vec2,
) -> Response {
    let p = Palette::of(ui);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(WidgetType::Button, response.enabled(), selected, name)
    });
    if ui.is_rect_visible(rect) {
        let (fill, ink) = match (selected, response.enabled()) {
            (true, true) => (p.primary, p.on_primary),
            (true, false) => (p.border, p.secondary),
            (false, true) => (p.raised, p.text),
            (false, false) => (p.raised, p.disabled),
        };
        let edge = if response.hovered() {
            p.accent
        } else {
            p.border
        };
        ui.painter().rect(
            rect,
            spacing::CONTROL_RADIUS,
            fill,
            Stroke::new(spacing::BORDER, edge),
            StrokeKind::Inside,
        );
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            Type::Button.font(),
            ink,
        );
        if response.has_focus() {
            focus(ui, rect);
        }
    }
    response
}

/// Keeps settings pages narrow enough to read a label and its control together.
pub(crate) fn page(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    // The page's scroll area keeps the full width, so its bar stays at the window edge.
    ui.set_min_width(ui.available_width());
    ui.vertical(|ui| {
        ui.set_max_width(ui.available_width().min(720.0));
        content(ui);
    });
}

/// Width of each of `count` controls that share a row.
pub(crate) fn share(ui: &Ui, count: usize) -> f32 {
    let gaps = ui.spacing().item_spacing.x * count.saturating_sub(1) as f32;
    ((ui.available_width() - gaps) / count.max(1) as f32).floor()
}

/// Popover styling is flat, which hides where buttons and fields are. This outlines them again.
pub(crate) fn outlined(ui: &mut Ui) {
    let p = Palette::of(ui);
    ui.spacing_mut().button_padding = vec2(spacing::DEFAULT, spacing::SMALL);
    let widgets = &mut ui.visuals_mut().widgets;
    for (state, ink) in [
        (&mut widgets.inactive, p.border),
        (&mut widgets.hovered, p.accent),
        (&mut widgets.active, p.accent),
    ] {
        state.bg_stroke = Stroke::new(spacing::BORDER, ink);
    }
    widgets.inactive.weak_bg_fill = p.raised;
    widgets.hovered.weak_bg_fill = p.raised;
}

/// A titled group inside a popover.
pub(crate) fn group<R>(ui: &mut Ui, title: &str, content: impl FnOnce(&mut Ui) -> R) -> R {
    let p = Palette::of(ui);
    let inner = Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(spacing::BORDER, p.subtle_divider))
        .corner_radius(spacing::CONTROL_RADIUS)
        .inner_margin(spacing::MEDIUM)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if !title.is_empty() {
                super::slider::heading(ui, title);
            }
            outlined(ui);
            content(ui)
        })
        .inner;
    ui.add_space(spacing::XS);
    inner
}

/// Exclusive choices that share the full width equally.
pub(crate) fn choices<T: Copy + PartialEq>(
    ui: &mut Ui,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    let p = Palette::of(ui);
    let mut changed = false;
    let width = ui.available_width();
    let (rect, area) = ui.allocate_exact_size(vec2(width, spacing::CONTROL), Sense::hover());
    ui.painter()
        .rect_filled(rect, spacing::CONTROL_RADIUS, p.canvas);
    let cell = width / options.len().max(1) as f32;
    for (index, &(option, label)) in options.iter().enumerate() {
        let slot = Rect::from_min_size(
            rect.left_top() + vec2(cell * index as f32, 0.0),
            vec2(cell, rect.height()),
        )
        .shrink(spacing::XS);
        let selected = *value == option;
        let response = ui.interact(slot, area.id.with(index), Sense::click());
        response.widget_info(|| {
            WidgetInfo::selected(WidgetType::RadioButton, response.enabled(), selected, label)
        });
        let (fill, ink) = match (selected, response.enabled()) {
            (true, true) => (p.primary, p.on_primary),
            (true, false) => (p.border, p.secondary),
            (false, false) => (Color32::TRANSPARENT, p.disabled),
            _ if response.hovered() => (p.raised, p.text),
            _ => (Color32::TRANSPARENT, p.text),
        };
        ui.painter().rect_filled(slot, spacing::SMALL_RADIUS, fill);
        ui.painter().text(
            slot.center(),
            Align2::CENTER_CENTER,
            label,
            Type::Button.font(),
            ink,
        );
        if response.has_focus() {
            focus(ui, slot);
        }
        if response.clicked() && !selected {
            *value = option;
            changed = true;
        }
    }
    changed
}

/// A full-width list entry with a quiet detail on the right. `label` is its accessible name.
pub(crate) fn list_row(
    ui: &mut Ui,
    selected: bool,
    title: &str,
    detail: &str,
    label: &str,
) -> Response {
    let p = Palette::of(ui);
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), spacing::CONTROL), Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(WidgetType::Button, response.enabled(), selected, label)
    });
    if ui.is_rect_visible(rect) {
        let fill = if selected {
            p.selected
        } else if response.hovered() {
            p.raised
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, spacing::SMALL_RADIUS, fill);
        if selected {
            let bar =
                Rect::from_min_size(rect.min + vec2(0.0, 6.0), vec2(3.0, rect.height() - 12.0));
            ui.painter().rect_filled(bar, 1, p.accent);
        }
        let (ink, quiet) = if response.enabled() {
            (p.text, p.secondary)
        } else {
            (p.disabled, p.disabled)
        };
        let detail = ui
            .painter()
            .layout_no_wrap(detail.into(), Type::Secondary.font(), quiet);
        let inner = rect.shrink2(vec2(spacing::DEFAULT + 2.0, 0.0));
        let left = inner.right() - detail.size().x;
        row_text(
            ui,
            inner,
            title,
            ink,
            left - inner.left() - spacing::DEFAULT,
        );
        let top = eframe::egui::pos2(left, rect.center().y - detail.size().y / 2.0);
        ui.painter().galley(top, detail, quiet);
        if response.has_focus() {
            focus(ui, rect);
        }
    }
    response
}

/// A small button that takes the width it is given.
pub(crate) fn wide_button(ui: &mut Ui, label: &str, width: f32) -> Response {
    ui.add_sized(
        [width, ui.spacing().interact_size.y],
        Button::new(Type::Button.text(label)),
    )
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
