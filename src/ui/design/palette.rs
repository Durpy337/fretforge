//! Shared semantic colors for the desktop shell and notation painting.

use eframe::egui::{Color32, Context, Id, Ui};

use crate::ui::preferences::Theme;

#[derive(Clone, Copy)]
pub(crate) struct Palette {
    pub canvas: Color32,
    pub panel: Color32,
    pub card: Color32,
    pub raised: Color32,
    pub divider: Color32,
    pub subtle_divider: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub tertiary: Color32,
    pub accent: Color32,
    pub primary: Color32,
    pub on_primary: Color32,
    pub selected: Color32,
    pub playback: Color32,
    pub playback_tint: Color32,
    pub measure: Color32,
    pub sync: Color32,
    pub marker: Color32,
    pub recording: Color32,
    pub staff: Color32,
    pub border: Color32,
    pub outline: Color32,
    pub error: Color32,
    pub warning: Color32,
    pub success: Color32,
    pub disabled: Color32,
    /// Far end of the gradient on primary fills.
    pub primary_end: Color32,
    /// Strongest tints of the header, transport, page corners and cards.
    pub bar_glow: Color32,
    pub dock_glow: Color32,
    pub canvas_glow: Color32,
    pub canvas_low: Color32,
    pub card_glow: Color32,
    /// The two colors of the look, for light on dark or bright surfaces and never for text.
    pub hues: [Color32; 2],
}

const fn rgb(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

impl Palette {
    /// The original Violet shades. Other looks start from these neutral surfaces.
    pub const fn for_theme(theme: Theme) -> Self {
        match theme {
            Theme::Dark => Self {
                canvas: rgb(0x151821),
                panel: rgb(0x1D212D),
                card: rgb(0x202533),
                raised: rgb(0x252A38),
                divider: rgb(0x353B4A),
                subtle_divider: rgb(0x2B3040),
                text: rgb(0xF0F1F7),
                secondary: rgb(0xACB5C9),
                tertiary: rgb(0x929BB1),
                accent: rgb(0xC2AAFF),
                primary: rgb(0xAF8AFF),
                on_primary: rgb(0x19182B),
                selected: rgb(0x393354),
                playback: rgb(0x65EAB1),
                playback_tint: rgb(0x183E37),
                measure: rgb(0x1C322F),
                sync: rgb(0x70B9FF),
                marker: rgb(0xFFBF70),
                recording: Color32::WHITE,
                staff: rgb(0x616B82),
                border: rgb(0x50586A),
                outline: rgb(0x7C879C),
                error: rgb(0xFA9DA9),
                warning: rgb(0xFFBF70),
                success: rgb(0x65EAB1),
                disabled: rgb(0x929BB1),
                primary_end: rgb(0xAF8AFF),
                bar_glow: rgb(0x1D212D),
                dock_glow: rgb(0x1D212D),
                canvas_glow: rgb(0x151821),
                canvas_low: rgb(0x151821),
                card_glow: rgb(0x202533),
                hues: [
                    Color32::from_rgb(0xAF, 0x8A, 0xFF),
                    Color32::from_rgb(0x6F, 0x7D, 0xFF),
                ],
            },
            Theme::Light => Self {
                canvas: rgb(0xFAFBFE),
                panel: rgb(0xFFFFFF),
                card: rgb(0xF2F3F8),
                raised: rgb(0xE9EDF4),
                divider: rgb(0xD5D9E4),
                subtle_divider: rgb(0xD4DAE5),
                text: rgb(0x242639),
                secondary: rgb(0x535D74),
                tertiary: rgb(0x5E6781),
                accent: rgb(0x7044C8),
                primary: rgb(0x8252DA),
                on_primary: Color32::WHITE,
                selected: rgb(0xEAE2FF),
                playback: rgb(0x04764F),
                playback_tint: rgb(0xD3F7E5),
                measure: rgb(0xE1F5ED),
                sync: rgb(0x0E6AC3),
                marker: rgb(0xA76308),
                recording: rgb(0x19182B),
                staff: rgb(0x939DB2),
                border: rgb(0xC4CCDE),
                outline: rgb(0x768199),
                error: rgb(0xB22D42),
                warning: rgb(0x8E5304),
                success: rgb(0x04764F),
                disabled: rgb(0x5E6781),
                primary_end: rgb(0x8252DA),
                bar_glow: rgb(0xFFFFFF),
                dock_glow: rgb(0xFFFFFF),
                canvas_glow: rgb(0xFAFBFE),
                canvas_low: rgb(0xFAFBFE),
                card_glow: rgb(0xF2F3F8),
                hues: [
                    Color32::from_rgb(0xAF, 0x8A, 0xFF),
                    Color32::from_rgb(0x6F, 0x7D, 0xFF),
                ],
            },
        }
    }

    /// The palette of the current look, computed once when the look changes.
    pub fn of(ui: &Ui) -> Self {
        ui.ctx()
            .data(|data| data.get_temp(Id::new("palette")))
            .unwrap_or(Self::for_theme(if ui.visuals().dark_mode {
                Theme::Dark
            } else {
                Theme::Light
            }))
    }

    pub(super) fn store(self, ctx: &Context) {
        ctx.data_mut(|data| data.insert_temp(Id::new("palette"), self));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color32, b: Color32) -> f64 {
        let luminance = |color: Color32| {
            let linear = |channel: u8| {
                let s = f64::from(channel) / 255.0;
                if s <= 0.04045 {
                    s / 12.92
                } else {
                    ((s + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_and_meaningful_boundaries_meet_contrast_targets() {
        for theme in [Theme::Dark, Theme::Light] {
            let p = Palette::for_theme(theme);
            for (fg, bg) in [
                (p.text, p.canvas),
                (p.text, p.panel),
                (p.text, p.selected),
                (p.secondary, p.card),
                (p.tertiary, p.raised),
                (p.accent, p.selected),
                (p.on_primary, p.primary),
                (p.error, p.raised),
                (p.warning, p.card),
                (p.success, p.card),
                (p.disabled, p.raised),
            ] {
                assert!(
                    contrast(fg, bg) >= 4.5,
                    "{fg:?} on {bg:?}: {}",
                    contrast(fg, bg)
                );
            }
            for (fg, bg) in [
                (p.outline, p.raised),
                (p.outline, p.panel),
                (p.accent, p.raised),
                (p.playback, p.measure),
                (p.sync, p.canvas),
                (p.marker, p.canvas),
                (p.recording, p.canvas),
            ] {
                assert!(
                    contrast(fg, bg) >= 3.0,
                    "{fg:?} on {bg:?}: {}",
                    contrast(fg, bg)
                );
            }
        }
    }
}
