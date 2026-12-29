//! Reusable design foundation for the existing native egui layout.

// The release build exposes only the controls adopted by the current workspace layouts.
#[cfg_attr(not(debug_assertions), allow(dead_code))]
mod controls;
pub(crate) mod focus;
#[cfg_attr(not(debug_assertions), allow(dead_code))]
mod icons;
mod look;
#[cfg_attr(not(debug_assertions), allow(dead_code))]
pub(crate) mod motion;
mod palette;
mod rows;
pub(crate) mod slider;
#[cfg_attr(not(debug_assertions), allow(dead_code))]
pub(crate) mod spacing;
mod surface;
pub(crate) mod tooltips;
#[cfg_attr(not(debug_assertions), allow(dead_code))]
mod typography;

#[cfg(debug_assertions)]
pub(super) mod showcase;

use eframe::egui::{self, Context, Margin, Stroke, Visuals, vec2};

use super::preferences::Theme;
pub(crate) use controls::{
    Action, Chrome, Mark, action, action_sized, button_row, card, checkbox, chip, choices, chrome,
    chrome_button, color_button, combo, consume_keyboard_activation, dirty_dot, fact, field_row,
    group, icon_button, list_row, option, outlined, page, search, section, share, swatch,
    switch_row, tab_surface, text_field, text_in, tile, wide_button,
};
#[cfg(debug_assertions)]
pub(crate) use controls::{Status, badge, dark_light, numeric, segments, switch};
pub(crate) use icons::{BRAND, Icon, brand};
pub(crate) use look::{Gradients, Look, Preset};
pub(crate) use palette::Palette;
pub(crate) use rows::{ROW_HEIGHT, rich_row, rows, two_lines};
pub(crate) use slider::{Unit, named_slider, slider};
pub(crate) use surface::{
    edge_sweep, flat, gradient, no_sweep, paint_canvas, paint_dock, paint_header, sweep_inset,
    sweep_radius,
};
pub(crate) use typography::Type;

/// Writes a count with its noun, such as "1 track" or "3 tracks".
pub(crate) fn count(number: impl std::fmt::Display, noun: &str) -> String {
    let number = number.to_string();
    let plural = if number == "1" { "" } else { "s" };
    format!("{number} {noun}{plural}")
}

/// Lets scroll bars in this area float over content that must keep its full width.
pub(crate) fn overlay_scroll(ui: &mut egui::Ui) {
    ui.spacing_mut().scroll.floating_allocated_width = 0.0;
}

/// Shows that work is under way. The text beside it says so when motion is reduced.
pub(crate) fn busy(ui: &mut egui::Ui) {
    if ui.style().animation_time > 0.0 {
        ui.spinner();
    }
}

pub(super) fn initialize(ctx: &Context, theme: Theme, reduced_motion: bool) {
    typography::install(ctx);
    apply(ctx, theme, Look::default(), reduced_motion);
}

pub(super) fn apply(ctx: &Context, theme: Theme, look: Look, reduced_motion: bool) {
    ctx.set_theme(match theme {
        Theme::Dark => egui::Theme::Dark,
        Theme::Light => egui::Theme::Light,
    });

    let palette = look.palette(theme);
    palette.store(ctx);
    let mut style = (*ctx.style()).clone();
    let mut visuals = match theme {
        Theme::Dark => Visuals::dark(),
        Theme::Light => Visuals::light(),
    };
    visuals.panel_fill = palette.panel;
    visuals.window_fill = palette.panel;
    visuals.extreme_bg_color = palette.canvas;
    visuals.faint_bg_color = palette.card;
    visuals.text_edit_bg_color = Some(palette.canvas);
    visuals.code_bg_color = palette.card;
    visuals.weak_text_color = Some(palette.secondary);
    visuals.selection.bg_fill = palette.selected;
    visuals.selection.stroke = Stroke::new(spacing::FOCUS, palette.accent);
    visuals.hyperlink_color = palette.accent;
    visuals.warn_fg_color = palette.warning;
    visuals.error_fg_color = palette.error;
    visuals.window_corner_radius = spacing::CARD_RADIUS.into();
    visuals.menu_corner_radius = spacing::CONTROL_RADIUS.into();
    visuals.window_stroke = Stroke::new(spacing::BORDER, palette.border);
    visuals.text_cursor.stroke = Stroke::new(1.5_f32, palette.accent);
    visuals.slider_trailing_fill = true;
    visuals.disabled_alpha = 0.78;
    visuals.widgets.noninteractive.bg_fill = palette.card;
    visuals.widgets.noninteractive.weak_bg_fill = palette.card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(spacing::BORDER, palette.divider);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette.text);
    for (widget, fill, outline, width) in [
        (
            &mut visuals.widgets.inactive,
            palette.raised,
            palette.outline,
            spacing::BORDER,
        ),
        (
            &mut visuals.widgets.hovered,
            palette.card,
            palette.accent,
            spacing::BORDER,
        ),
        (
            &mut visuals.widgets.active,
            palette.selected,
            palette.accent,
            spacing::FOCUS,
        ),
        (
            &mut visuals.widgets.open,
            palette.selected,
            palette.accent,
            spacing::BORDER,
        ),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(width, outline);
        widget.fg_stroke = Stroke::new(1.5_f32, palette.text);
        widget.corner_radius = spacing::CONTROL_RADIUS.into();
        widget.expansion = 0.0;
    }

    style.visuals = visuals;
    style.spacing.item_spacing = vec2(spacing::DEFAULT, spacing::COMPACT);
    style.spacing.button_padding = vec2(spacing::DEFAULT, spacing::SMALL);
    style.spacing.interact_size.y = spacing::CONTROL;
    style.spacing.window_margin = Margin::same(spacing::MEDIUM as i8);
    style.spacing.menu_margin = Margin::same(spacing::COMPACT as i8);
    style.spacing.scroll.bar_width = spacing::DEFAULT;
    style.spacing.scroll.floating_width = spacing::SMALL;
    // Content that scrolls stops short of its bar, even when the bar widens under the pointer.
    style.spacing.scroll.floating_allocated_width = spacing::DEFAULT + spacing::SMALL;
    style.spacing.scroll.foreground_color = true;
    style.spacing.scroll.dormant_handle_opacity = 0.45;
    style.spacing.tooltip_width = 280.0;
    style.interaction.tooltip_delay = motion::TOOLTIP_DELAY;
    style.interaction.tooltip_grace_time = motion::TOOLTIP_GRACE;
    style.interaction.show_tooltips_only_when_still = false;
    style.animation_time = if reduced_motion { 0.0 } else { motion::POPUP };
    // Scrolling to a control and the text caret are movement too.
    style.scroll_animation = if reduced_motion {
        egui::style::ScrollAnimation::none()
    } else {
        Default::default()
    };
    style.visuals.text_cursor.blink = !reduced_motion;
    typography::apply(&mut style);
    ctx.set_style(style);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::preferences::Preferences;

    #[test]
    fn counted_words_match_their_number() {
        assert_eq!(count(0, "track"), "0 tracks");
        assert_eq!(count(1, "track"), "1 track");
        assert_eq!(count(12, "track"), "12 tracks");
    }

    #[test]
    fn theme_can_change_in_place_and_reduced_motion_keeps_help() {
        let ctx = Context::default();
        initialize(&ctx, Theme::Dark, false);
        assert!(ctx.style().visuals.dark_mode);
        let body = egui::TextStyle::Body.resolve(&ctx.style());

        apply(&ctx, Theme::Light, Look::default(), true);
        let light = ctx.style();
        assert!(!light.visuals.dark_mode);
        assert_eq!(
            light.visuals.panel_fill,
            Palette::for_theme(Theme::Light).panel
        );
        assert_eq!(egui::TextStyle::Body.resolve(&light), body);
        assert_eq!(light.animation_time, 0.0);
        assert_eq!(light.interaction.tooltip_delay, motion::TOOLTIP_DELAY);
        assert_eq!(light.scroll_animation, egui::style::ScrollAnimation::none());
        assert!(!light.visuals.text_cursor.blink);

        let previous: Preferences = serde_json::from_str(r#"{"theme":"Light"}"#).unwrap();
        assert!(!previous.reduced_motion);
        let prefs = Preferences {
            reduced_motion: true,
            ..previous
        };
        let round_trip: Preferences =
            serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert!(round_trip.theme == Theme::Light && round_trip.reduced_motion);
    }
}
