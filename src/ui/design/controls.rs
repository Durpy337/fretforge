//! Styled widgets composed from egui controls and accessible pointer responses.

use eframe::egui::{
    Align2, Button, Color32, ComboBox, DragValue, Frame, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, TextEdit, Ui, WidgetInfo, WidgetText, WidgetType, vec2,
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
        let mut button = Button::new(label).min_size(vec2(0.0, spacing::CONTROL));
        // The gradient takes the place of the fill, below the label egui draws.
        let gradient = enabled && matches!(kind, Action::Primary);
        let below = ui.painter().add(Shape::Noop);
        if gradient {
            button = button.fill(Color32::TRANSPARENT);
        }
        let response = if width > 0.0 {
            ui.add_sized([width, spacing::CONTROL], button)
        } else {
            ui.add(button)
        };
        if gradient {
            let lift = if response.is_pointer_button_down_on() {
                0.17
            } else if response.hovered() {
                0.11
            } else {
                0.0
            };
            let shade = |color: Color32| color.lerp_to_gamma(palette.text, lift);
            let fill = super::gradient(
                response.rect.shrink(0.5),
                f32::from(spacing::CONTROL_RADIUS),
                shade(palette.primary),
                shade(palette.primary_end),
            );
            ui.painter().set(below, fill);
        }
        if matches!(kind, Action::Ghost) {
            super::no_sweep(&response);
        }
        response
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
    super::no_sweep(&response);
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
    super::no_sweep(&response);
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
    let rect = Rect::from_min_size(rect.min, vec2(width, rect.height()));
    text_in(ui, rect, Type::Body, text, ink);
}

/// Text that fills `rect` from the left on one line and is shortened instead of overflowing.
pub(crate) fn text_in(ui: &Ui, rect: Rect, kind: Type, text: &str, ink: Color32) {
    let galley = WidgetText::from(kind.text(text).color(ink)).into_galley(
        ui,
        Some(eframe::egui::TextWrapMode::Truncate),
        rect.width().max(0.0),
        kind.font(),
    );
    let top = rect.left_center() - vec2(0.0, galley.size().y / 2.0);
    ui.painter().galley(top, galley, ink);
}

/// A short fact in a quiet rounded label. It is not a control. In a wrapped row it moves to the
/// next line whole.
pub(crate) fn chip(ui: &mut Ui, text: impl Into<String>) -> Response {
    let p = Palette::of(ui);
    let text = text.into();
    let galley = ui
        .painter()
        .layout_no_wrap(text.clone(), Type::Secondary.font(), p.text);
    let size = vec2(galley.size().x + spacing::DEFAULT * 2.0, 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &text));
    if ui.is_rect_visible(rect) {
        ui.painter()
            .rect_filled(rect, spacing::SMALL_RADIUS, p.raised);
        ui.painter()
            .galley(rect.center() - galley.size() / 2.0, galley, p.text);
    }
    response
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

/// A color theme, shown as its gradient with its name below.
pub(crate) fn swatch(
    ui: &mut Ui,
    selected: bool,
    name: &str,
    colors: [Color32; 2],
    width: f32,
) -> Response {
    let p = Palette::of(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 60.0), Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(WidgetType::RadioButton, response.enabled(), selected, name)
    });
    if ui.is_rect_visible(rect) {
        let edge = if selected {
            Stroke::new(spacing::FOCUS, p.accent)
        } else {
            Stroke::new(spacing::BORDER, p.border)
        };
        let paint = ui.painter();
        paint.rect(
            rect,
            spacing::CONTROL_RADIUS,
            p.raised,
            edge,
            StrokeKind::Inside,
        );
        let mut sample = rect.shrink(5.0);
        sample.set_height(30.0);
        paint.add(super::gradient(sample, 4.0, colors[0], colors[1]));
        paint.text(
            rect.center_bottom() - vec2(0.0, 12.0),
            Align2::CENTER_CENTER,
            name,
            Type::Secondary.font(),
            p.text,
        );
        if response.has_focus() {
            focus(ui, rect);
        }
    }
    response
}

/// Shows a color and opens a picker. Returns the new color while it changes.
pub(crate) fn color_button(
    ui: &mut Ui,
    label: &str,
    mut color: Color32,
) -> (Response, Option<Color32>) {
    let response = ui.add_sized([64.0, spacing::CONTROL], Button::new("").fill(color));
    response.widget_info(|| WidgetInfo::labeled(WidgetType::ColorButton, ui.is_enabled(), label));
    let picked = eframe::egui::Popup::menu(&response)
        .close_behavior(eframe::egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.spacing_mut().slider_width = 200.0;
            eframe::egui::color_picker::color_picker_color32(
                ui,
                &mut color,
                eframe::egui::color_picker::Alpha::Opaque,
            )
        })
        .is_some_and(|popup| popup.inner);
    (response, picked.then_some(color))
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
    let below = ui.painter().add(Shape::Noop);
    let framed = Frame::new()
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
        });
    let rect = framed.response.rect.shrink(0.5);
    let radius = f32::from(spacing::CONTROL_RADIUS);
    ui.painter()
        .set(below, super::gradient(rect, radius, p.card_glow, p.card));
    ui.add_space(spacing::XS);
    framed.inner
}

/// How a group introduces itself.
#[derive(Clone, Copy)]
pub(crate) enum Mark {
    None,
    Step(u8),
    Done,
}

/// A group whose header shows an optional step marker on the left and a status on the right.
pub(crate) fn section<R>(
    ui: &mut Ui,
    mark: Mark,
    title: &str,
    detail: &str,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    group(ui, "", |ui| {
        let p = Palette::of(ui);
        let size = vec2(ui.available_width(), spacing::COMPACT_CONTROL);
        ui.allocate_ui_with_layout(
            size,
            eframe::egui::Layout::left_to_right(eframe::egui::Align::Center),
            |ui| {
                ui.set_min_height(size.y);
                if !matches!(mark, Mark::None) {
                    let (rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                    let paint = ui.painter();
                    if let Mark::Step(number) = mark {
                        paint.circle_filled(rect.center(), 11.0, p.selected);
                        paint.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            number,
                            Type::Secondary.font(),
                            p.text,
                        );
                    } else {
                        paint.circle_filled(rect.center(), 11.0, p.playback_tint);
                        Icon::Check.paint(paint, rect.center(), spacing::ICON_SMALL, p.success);
                    }
                }
                let ink = if matches!(mark, Mark::None) {
                    p.secondary
                } else {
                    p.text
                };
                ui.label(Type::Button.text(title).color(ink));
                ui.with_layout(
                    eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                    |ui| {
                        ui.add(
                            eframe::egui::Label::new(
                                Type::Secondary.text(detail).color(p.secondary),
                            )
                            .truncate(),
                        )
                    },
                );
            },
        );
        content(ui)
    })
}

/// A quiet label with its value on the right.
pub(crate) fn fact(ui: &mut Ui, label: &str, value: &str) {
    let p = Palette::of(ui);
    ui.horizontal_wrapped(|ui| {
        ui.label(Type::Body.text(label).color(p.secondary));
        ui.with_layout(
            eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
            |ui| ui.label(Type::Button.text(value)),
        );
    });
}

/// Buttons that share one row equally. Returns the index of the clicked one.
pub(crate) fn button_row(ui: &mut Ui, labels: &[&str]) -> Option<usize> {
    let width = share(ui, labels.len());
    ui.horizontal(|ui| {
        let mut clicked = None;
        for (index, label) in labels.iter().enumerate() {
            if wide_button(ui, label, width).clicked() {
                clicked = Some(index);
            }
        }
        clicked
    })
    .inner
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
        if selected {
            super::sweep_radius(&response, f32::from(spacing::SMALL_RADIUS));
        } else {
            super::no_sweep(&response);
        }
        if selected && response.enabled() {
            let radius = f32::from(spacing::SMALL_RADIUS);
            ui.painter()
                .add(super::gradient(slot, radius, p.primary, p.primary_end));
        } else {
            ui.painter().rect_filled(slot, spacing::SMALL_RADIUS, fill);
        }
        if selected && response.enabled() {
            button_edge(ui, slot, spacing::SMALL_RADIUS, response.hovered());
        }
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
    super::no_sweep(&response);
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

pub(super) fn focus(ui: &Ui, rect: Rect) {
    ui.painter().rect_stroke(
        rect,
        spacing::CONTROL_RADIUS,
        Stroke::new(spacing::FOCUS, Palette::of(ui).accent),
        StrokeKind::Inside,
    );
}

/// One text choice in a list. It has no background until it is chosen, so it has no glint.
pub(crate) fn option<T: PartialEq>(
    ui: &mut Ui,
    value: &mut T,
    choice: T,
    label: impl Into<WidgetText>,
) -> Response {
    super::flat(ui.selectable_value(value, choice, label.into()))
}

pub(crate) fn segments<T: Copy + PartialEq>(ui: &mut Ui, value: &mut T, choices: &[(T, &str)]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = spacing::XS;
        for &(option, label) in choices {
            self::option(ui, value, option, label);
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
        super::flat(ui.checkbox(checked, label))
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

/// How a shell control looks at rest, which decides its outline and whether it gets the glint.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Chrome {
    /// An icon, with a background only while selected or under the pointer.
    Icon,
    /// A background that is always there, drawn a little inside the clickable area.
    Filled,
    /// An icon row in a menu. Never outlined.
    Row,
    /// Text or a logo without a background, or a window control. No outline and no glint.
    Text,
    /// The logo. It lights up in the colors of the look, like a button of the Windows 7 taskbar.
    Glow,
}

/// The outline of a button with a background: neutral at rest and accented under the pointer.
fn button_edge(ui: &Ui, rect: Rect, radius: u8, hovered: bool) {
    let p = Palette::of(ui);
    let color = if hovered { p.accent } else { p.outline };
    ui.painter().rect_stroke(
        rect,
        radius,
        Stroke::new(spacing::BORDER, color),
        StrokeKind::Inside,
    );
}

/// A flat shell control with a native focus target and a custom foreground.
pub(crate) fn chrome_button(
    ui: &mut Ui,
    label: &str,
    size: eframe::egui::Vec2,
    selected: Option<bool>,
    paint: impl FnOnce(&Response, Color32),
) -> Response {
    chrome(ui, label, size, selected, Chrome::Icon, paint)
}

pub(crate) fn chrome(
    ui: &mut Ui,
    label: &str,
    size: eframe::egui::Vec2,
    selected: Option<bool>,
    kind: Chrome,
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
    let (radius, inset) = if kind == Chrome::Filled {
        (spacing::CONTROL_RADIUS, 2.0)
    } else {
        (spacing::NAV_RADIUS, 0.0)
    };
    if matches!(kind, Chrome::Text | Chrome::Glow) {
        super::no_sweep(&response);
    } else {
        super::sweep_inset(&response, f32::from(radius), inset);
    }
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
        if kind == Chrome::Glow {
            super::surface::paint_glow(ui, &response, f32::from(radius));
        } else {
            ui.painter().rect_filled(rect.shrink(inset), radius, fill);
        }
        // The foreground may paint its own background, so the outline goes over it afterwards.
        let hovered = response.hovered() || response.is_pointer_button_down_on();
        let outlined = match kind {
            Chrome::Icon => active || hovered,
            Chrome::Filled => true,
            Chrome::Row | Chrome::Text | Chrome::Glow => false,
        };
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
        if outlined {
            button_edge(ui, rect.shrink(inset), radius, hovered);
        }
        if response.has_focus() {
            focus(ui, rect.shrink(1.0));
        }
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

#[cfg(test)]
mod picker_tests {
    use super::*;
    use eframe::egui::{self, Event, PointerButton, pos2};

    #[test]
    fn the_color_button_opens_its_picker() {
        let ctx = egui::Context::default();
        super::super::initialize(&ctx, crate::ui::preferences::Theme::Dark, false);
        let mut center = pos2(0.0, 0.0);
        let mut frame = |events: Vec<Event>, time: f64| {
            let input = egui::RawInput {
                time: Some(time),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let (response, _) = color_button(ui, "Primary color", Color32::RED);
                    center = response.rect.center();
                });
            });
            (center, egui::Popup::is_any_open(&ctx))
        };
        let (pos, open) = frame(vec![], 0.0);
        assert!(!open);
        let click = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(vec![Event::PointerMoved(pos)], 0.1);
        frame(vec![click(true)], 0.2);
        frame(vec![click(false)], 0.3);
        assert!(frame(vec![], 0.4).1);
    }
}
