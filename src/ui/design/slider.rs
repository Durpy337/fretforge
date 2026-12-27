//! One slider look for the whole app, matching the playback timeline: a thin rounded rail, an
//! accent fill and a small round knob. egui still handles the pointer, keyboard and accessibility.
use std::ops::RangeInclusive;

use eframe::egui::{
    self, Color32, DragValue, Rect, Response, Stroke, Ui, WidgetInfo, emath::Numeric, pos2,
    style::HandleShape, vec2,
};

use super::{Palette, Type, spacing};

const RAIL: f32 = 4.0;
const WIDEST: f32 = 700.0;

/// How a value is written beside its label.
#[derive(Clone, Copy)]
pub(crate) enum Unit {
    None,
    Percent,
    /// Stored as a fraction, shown and typed as a percentage.
    Fraction,
    Milliseconds,
    Seconds,
}

/// Horizontal limits that keep the knob inside the widget at both ends.
pub(crate) fn track(rect: Rect) -> (f32, f32) {
    let inset = rect.height() / 2.5;
    let left = rect.left() + inset;
    (left, (rect.right() - inset).max(left + 1.0))
}

/// Draws the rail and its fill between two points.
pub(crate) fn paint_rail(ui: &Ui, rect: Rect, fill: (f32, f32), ink: Color32) {
    let (left, right) = track(rect);
    let y = rect.center().y;
    let rail = |from: f32, to: f32| {
        Rect::from_min_max(pos2(from, y - RAIL / 2.0), pos2(to, y + RAIL / 2.0))
    };
    let paint = ui.painter();
    paint.rect_filled(rail(left, right), 2, Palette::of(ui).border);
    if fill.1 > fill.0 {
        paint.rect_filled(rail(fill.0, fill.1), 2, ink);
    }
}

pub(crate) fn paint_knob(ui: &Ui, rect: Rect, x: f32, hovered: bool, ink: Color32) {
    let radius = if hovered { 6.0 } else { 5.0 };
    ui.painter()
        .circle_filled(pos2(x, rect.center().y), radius, ink);
}

/// Hides egui's own rail and handle so the shared look can be painted over the same response.
pub(crate) fn quiet(ui: &mut Ui, width: f32) {
    ui.spacing_mut().slider_width = width;
    ui.spacing_mut().slider_rail_height = RAIL;
    ui.spacing_mut().interact_size.y = spacing::COMPACT_CONTROL;
    let widgets = &mut ui.visuals_mut().widgets;
    for state in [
        &mut widgets.noninteractive,
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
    ] {
        state.bg_fill = Color32::TRANSPARENT;
        state.fg_stroke = Stroke::NONE;
    }
}

/// The rail alone, for places that already show the value.
pub(crate) fn rail<N: Numeric>(
    ui: &mut Ui,
    value: &mut N,
    range: RangeInclusive<N>,
    width: f32,
    label: &str,
) -> Response {
    let (low, high) = (range.start().to_f64(), range.end().to_f64());
    ui.scope(|ui| {
        quiet(ui, width);
        let response = ui.add(
            egui::Slider::new(value, range)
                .show_value(false)
                .handle_shape(HandleShape::Circle)
                .trailing_fill(false),
        );
        response.widget_info(|| WidgetInfo::slider(response.enabled(), value.to_f64(), label));
        let rect = response.rect;
        let p = Palette::of(ui);
        let ink = if response.enabled() {
            p.accent
        } else {
            p.tertiary
        };
        let (left, right) = track(rect);
        let x_at = |value: f64| {
            let share = ((value - low) / (high - low).max(f64::EPSILON)).clamp(0.0, 1.0);
            egui::lerp(left..=right, share as f32)
        };
        // Offsets and pan grow from their zero point. Everything else fills from the left.
        let origin = x_at(if low < 0.0 && high > 0.0 { 0.0 } else { low });
        let x = x_at(value.to_f64());
        paint_rail(ui, rect, (origin.min(x), origin.max(x)), ink);
        paint_knob(ui, rect, x, response.hovered() || response.dragged(), ink);
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect.shrink(1.0),
                spacing::SMALL_RADIUS,
                Stroke::new(spacing::FOCUS, p.accent),
                egui::StrokeKind::Inside,
            );
        }
        response
    })
    .inner
}

/// The value as an editable number.
fn entry<N: Numeric>(
    ui: &mut Ui,
    value: &mut N,
    range: &RangeInclusive<N>,
    unit: Unit,
) -> Response {
    let entry = DragValue::new(value).range(range.clone());
    ui.add(match unit {
        Unit::None => entry,
        Unit::Percent => entry.suffix("%"),
        Unit::Milliseconds => entry.suffix(" ms"),
        Unit::Seconds => entry.suffix(" s").speed(0.1).max_decimals(1),
        Unit::Fraction => entry
            .speed(0.01)
            .custom_formatter(|value, _| format!("{:.0}%", value * 100.0))
            .custom_parser(|text| {
                let text = text.trim().trim_end_matches('%').trim();
                text.parse::<f64>().ok().map(|percent| percent / 100.0)
            }),
    })
}

/// A slider whose label is a name from the song. Long names are cut short to keep the value in
/// view, and `spoken` tells screen readers what the slider changes.
pub(crate) fn named_slider<N: Numeric>(
    ui: &mut Ui,
    label: &str,
    spoken: &str,
    value: &mut N,
    range: RangeInclusive<N>,
    unit: Unit,
) -> Response {
    let width = ui.available_width().min(WIDEST);
    let across = egui::Layout::right_to_left(egui::Align::Center);
    let size = vec2(width, ui.spacing().interact_size.y);
    let entry = ui
        .allocate_ui_with_layout(size, across, |ui| {
            let entry = entry(ui, value, &range, unit);
            let name = egui::Layout::left_to_right(egui::Align::Center);
            ui.with_layout(name, |ui| {
                ui.add(egui::Label::new(Type::Body.text(label)).truncate());
            });
            entry
        })
        .inner;
    ui.ctx()
        .accesskit_node_builder(entry.id, |node| node.set_label(spoken));
    rail(ui, value, range, width, spoken).union(entry)
}

/// A label with an editable value above a full-width rail.
pub(crate) fn slider<N: Numeric>(
    ui: &mut Ui,
    label: &str,
    value: &mut N,
    range: RangeInclusive<N>,
    unit: Unit,
) -> Response {
    let width = ui.available_width().min(WIDEST);
    ui.allocate_ui_with_layout(
        vec2(width, 0.0),
        egui::Layout::top_down(egui::Align::LEFT),
        |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            let entry = super::controls::field_row(ui, label, |ui| entry(ui, value, &range, unit));
            rail(ui, value, range, width, label).union(entry)
        },
    )
    .inner
}

/// The heading above a group of settings.
pub(crate) fn heading(ui: &mut Ui, text: &str) {
    ui.label(Type::Button.text(text).color(Palette::of(ui).secondary));
}
