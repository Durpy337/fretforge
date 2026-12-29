//! Color themes. A look supplies two hues, and every shade is derived from them so text and
//! control edges stay readable whatever the user picks.
use eframe::egui::Color32;
use serde::{Deserialize, Serialize};

use super::palette::Palette;
use crate::ui::preferences::Theme;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Preset {
    #[default]
    Violet,
    Ocean,
    Emerald,
    Sunset,
    Rose,
}

impl Preset {
    pub const ALL: [Self; 5] = [
        Self::Violet,
        Self::Ocean,
        Self::Emerald,
        Self::Sunset,
        Self::Rose,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Violet => "Violet",
            Self::Ocean => "Ocean",
            Self::Emerald => "Emerald",
            Self::Sunset => "Sunset",
            Self::Rose => "Rose",
        }
    }

    /// The main color and the one its gradients lean toward.
    pub fn colors(self) -> [Color32; 2] {
        let pair = match self {
            Self::Violet => [[0xAF, 0x8A, 0xFF], [0x6F, 0x7D, 0xFF]],
            Self::Ocean => [[0x4D, 0xA3, 0xFF], [0x22, 0xC7, 0xE0]],
            Self::Emerald => [[0x2F, 0xCF, 0x9A], [0x8F, 0xD1, 0x4F]],
            Self::Sunset => [[0xFF, 0x94, 0x54], [0xFF, 0x5C, 0x8A]],
            Self::Rose => [[0xFF, 0x6F, 0x9C], [0xB0, 0x6C, 0xFF]],
        };
        pair.map(|[r, g, b]| Color32::from_rgb(r, g, b))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Gradients {
    Off,
    #[default]
    Soft,
    Bold,
}

impl Gradients {
    fn strength(self) -> f32 {
        match self {
            Self::Off => 0.0,
            Self::Soft => 1.0,
            Self::Bold => 2.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Look {
    pub preset: Preset,
    /// Replaces the preset's main color when set.
    pub custom: Option<[u8; 3]>,
    pub gradients: Gradients,
}

impl Look {
    pub fn colors(self) -> [Color32; 2] {
        match self.custom {
            Some([r, g, b]) => {
                let main = Color32::from_rgb(r, g, b);
                [main, neighbor(main)]
            }
            None => self.preset.colors(),
        }
    }

    pub fn palette(self, theme: Theme) -> Palette {
        let mut p = Palette::for_theme(theme);
        let dark = theme == Theme::Dark;
        let [main, second] = self.colors();
        // The original Violet shades were tuned by hand, so they are kept exactly.
        if self.custom.is_some() || self.preset != Preset::Violet {
            let away = if dark { Color32::WHITE } else { Color32::BLACK };
            let mut primary = main;
            while contrast(primary, p.raised) < 3.0 && primary != away {
                primary = step(primary, away);
            }
            p.on_primary = [Color32::from_rgb(0x19, 0x18, 0x2B), Color32::WHITE]
                .into_iter()
                .max_by(|a, b| contrast(*a, primary).total_cmp(&contrast(*b, primary)))
                .unwrap_or(Color32::WHITE);
            p.primary = readable(primary, p.on_primary);
            p.selected = blend(p.raised, main, if dark { 0.2 } else { 0.14 });
            while contrast(p.text, p.selected) < 7.0 {
                p.selected = blend(p.selected, p.raised, 0.2);
            }
            let mut accent = main;
            while accent != away
                && (contrast(accent, p.selected) < 4.6 || contrast(accent, p.raised) < 4.6)
            {
                accent = step(accent, away);
            }
            p.accent = accent;
        }
        let strength = self.gradients.strength();
        p.primary_end = readable(blend(p.primary, second, 0.3 * strength), p.on_primary);
        let tint = |base: Color32, hue: Color32, share: f32| {
            let mut share = share * strength;
            // Quiet and status text sit on these surfaces, so back off until they stay readable.
            let hard_to_read = |ground: Color32| {
                contrast(p.secondary, ground) < 4.6
                    || [p.warning, p.error, p.success]
                        .iter()
                        .any(|ink| contrast(*ink, ground) < 4.5)
            };
            while share > 0.01 && hard_to_read(blend(base, hue, share)) {
                share *= 0.85;
            }
            blend(base, hue, share)
        };
        p.hues = [main, if strength > 0.0 { second } else { main }];
        p.bar_glow = tint(p.panel, main, 0.17);
        p.dock_glow = tint(p.panel, second, 0.15);
        p.canvas_glow = tint(p.canvas, main, 0.11);
        p.canvas_low = tint(p.canvas, second, 0.08);
        p.card_glow = tint(p.card, main, 0.09);
        p
    }
}

pub(super) fn contrast(a: Color32, b: Color32) -> f32 {
    let luminance = |color: Color32| {
        let linear = |channel: u8| {
            let s = f32::from(channel) / 255.0;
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

fn blend(from: Color32, to: Color32, share: f32) -> Color32 {
    let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * share).round() as u8;
    Color32::from_rgb(
        mix(from.r(), to.r()),
        mix(from.g(), to.g()),
        mix(from.b(), to.b()),
    )
}

/// Moves a color a little toward black or white, always making progress.
fn step(color: Color32, toward: Color32) -> Color32 {
    let next = blend(color, toward, 0.08);
    if next == color { toward } else { next }
}

/// Adjusts a fill until its label is comfortable to read.
fn readable(mut fill: Color32, ink: Color32) -> Color32 {
    let away = if ink == Color32::WHITE {
        Color32::BLACK
    } else {
        Color32::WHITE
    };
    while contrast(fill, ink) < 4.6 && fill != away {
        fill = step(fill, away);
    }
    fill
}

/// A nearby hue for the far end of a custom gradient.
fn neighbor(color: Color32) -> Color32 {
    let mut hsva = eframe::egui::ecolor::Hsva::from(color);
    hsva.h = (hsva.h - 30.0 / 360.0).rem_euclid(1.0);
    hsva.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_keeps_text_and_edges_readable() {
        let extremes = [
            [0, 0, 0],
            [255, 255, 255],
            [16, 16, 128],
            [255, 255, 0],
            [128, 128, 128],
            [255, 0, 0],
            [0, 255, 0],
        ];
        let customs = extremes.map(|rgb| (Preset::Violet, Some(rgb)));
        let presets = Preset::ALL.map(|preset| (preset, None));
        for (preset, custom) in presets.into_iter().chain(customs) {
            for gradients in [Gradients::Off, Gradients::Soft, Gradients::Bold] {
                for theme in [Theme::Dark, Theme::Light] {
                    let look = Look {
                        preset,
                        custom,
                        gradients,
                    };
                    let p = look.palette(theme);
                    for (name, fg, bg, target) in [
                        ("label", p.on_primary, p.primary, 4.5),
                        ("label end", p.on_primary, p.primary_end, 4.5),
                        ("selected text", p.text, p.selected, 4.5),
                        ("accent", p.accent, p.selected, 4.5),
                        ("accent edge", p.accent, p.raised, 3.0),
                        ("bar", p.secondary, p.bar_glow, 4.5),
                        ("dock", p.secondary, p.dock_glow, 4.5),
                        ("canvas", p.secondary, p.canvas_glow, 4.5),
                        ("canvas low", p.secondary, p.canvas_low, 4.5),
                        ("card", p.secondary, p.card_glow, 4.5),
                    ] {
                        let got = contrast(fg, bg);
                        assert!(got >= target, "{look:?} {name}: {got}");
                    }
                    for (name, ink) in [
                        ("text", p.text),
                        ("secondary", p.secondary),
                        ("warning", p.warning),
                        ("error", p.error),
                        ("success", p.success),
                    ] {
                        for (place, ground) in [
                            ("canvas", p.canvas),
                            ("panel", p.panel),
                            ("card", p.card),
                            ("card glow", p.card_glow),
                            ("raised", p.raised),
                        ] {
                            let got = contrast(ink, ground);
                            assert!(got >= 4.5, "{look:?} {name} on {place}: {got}");
                        }
                    }
                    // Only disabled rails and marks use this shade, never words.
                    assert!(contrast(p.tertiary, p.card_glow) >= 3.0);
                }
            }
        }
    }

    #[test]
    fn violet_keeps_the_original_shades_and_meanings_never_change() {
        for theme in [Theme::Dark, Theme::Light] {
            let base = Palette::for_theme(theme);
            let violet = Look::default().palette(theme);
            assert_eq!(violet.primary, base.primary);
            assert_eq!(violet.accent, base.accent);
            for preset in Preset::ALL {
                let p = Look {
                    preset,
                    ..Look::default()
                }
                .palette(theme);
                assert_eq!(p.playback, base.playback);
                assert_eq!(p.recording, base.recording);
                assert_eq!(p.error, base.error);
                assert_eq!(p.warning, base.warning);
            }
        }
    }

    #[test]
    fn older_preferences_open_with_the_default_look() {
        let look: Look = serde_json::from_str("{}").unwrap();
        assert_eq!(look, Look::default());
    }
}
