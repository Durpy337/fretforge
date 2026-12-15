use eframe::egui::{self, Color32, Context, FontId, Stroke, TextStyle, Visuals, vec2};

use super::preferences::Theme;

pub fn accent(theme: Theme) -> Color32 {
    match theme {
        Theme::Dark => Color32::from_rgb(117, 227, 168),
        Theme::Light => Color32::from_rgb(19, 101, 63),
    }
}

pub fn apply(context: &Context, theme: Theme) {
    let mut style = (*context.style()).clone();
    let mut visuals = match theme {
        Theme::Dark => Visuals::dark(),
        Theme::Light => Visuals::light(),
    };

    let (canvas, panel, card, hover, border, text, selected) = match theme {
        Theme::Dark => (
            0x16191b, 0x1e2225, 0x252a2e, 0x30383c, 0x3d474b, 0xe8efeb, 0x254335,
        ),
        Theme::Light => (
            0xf5f7f5, 0xe9eeeb, 0xffffff, 0xdce7e0, 0xa3afa8, 0x1e2e26, 0xd1e9dc,
        ),
    };
    let color = |hex: u32| Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    visuals.panel_fill = color(panel);
    visuals.window_fill = color(card);
    visuals.extreme_bg_color = color(canvas);
    visuals.faint_bg_color = color(card);
    visuals.override_text_color = Some(color(text));
    visuals.selection.bg_fill = color(selected);
    visuals.selection.stroke = Stroke::new(1.0_f32, accent(theme));
    visuals.hyperlink_color = accent(theme);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, color(border));
    visuals.widgets.inactive.weak_bg_fill = color(card);
    visuals.widgets.inactive.bg_fill = color(card);
    visuals.widgets.hovered.weak_bg_fill = color(hover);
    visuals.widgets.hovered.bg_fill = color(hover);
    visuals.widgets.active.weak_bg_fill = color(selected);

    style.visuals = visuals;
    style.spacing.item_spacing = vec2(10.0, 10.0);
    style.spacing.button_padding = vec2(12.0, 6.0);
    style.spacing.interact_size.y = 34.0;
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(36.0));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(15.0));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(14.0));
    context.set_theme(match theme {
        Theme::Dark => egui::Theme::Dark,
        Theme::Light => egui::Theme::Light,
    });
    context.set_style(style);
}
