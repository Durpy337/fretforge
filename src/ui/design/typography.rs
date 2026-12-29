//! App interface fonts. The default proportional family remains the engraving family.

use std::sync::{Arc, LazyLock};

use eframe::egui::{Context, FontData, FontDefinitions, FontFamily, FontId, RichText, TextStyle};

static REGULAR: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("interface".into()));
static MEDIUM: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("interface medium".into()));
static SEMIBOLD: LazyLock<FontFamily> =
    LazyLock::new(|| FontFamily::Name("interface semibold".into()));
static BOLD: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("interface bold".into()));

#[derive(Clone, Copy)]
pub(crate) enum Type {
    Brand,
    Workspace,
    Dialog,
    Section,
    Body,
    Secondary,
    Button,
    Tab,
    Tooltip,
    Numeric,
    Notation,
}

impl Type {
    pub fn font(self) -> FontId {
        use Type::*;
        let (size, family) = match self {
            Brand => (18.0, BOLD.clone()),
            Workspace => (24.0, SEMIBOLD.clone()),
            Dialog => (20.0, SEMIBOLD.clone()),
            Section => (16.0, SEMIBOLD.clone()),
            Body => (13.0, REGULAR.clone()),
            Secondary | Tooltip => (12.0, REGULAR.clone()),
            Button | Tab => (13.0, MEDIUM.clone()),
            Numeric => (13.0, FontFamily::Monospace),
            Notation => (12.0, FontFamily::Proportional),
        };
        FontId::new(size, family)
    }

    pub fn text(self, text: impl Into<String>) -> RichText {
        RichText::new(text).font(self.font())
    }
}

pub(super) fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let proportional = fonts.families[&FontFamily::Proportional].clone();
    let japanese = "Japanese UI fallback";
    let music = "Musical symbols";
    fonts.font_data.insert(
        japanese.into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/ui/NotoSansJP-UI.ttf"
        ))),
    );
    fonts.font_data.insert(
        music.into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/ui/NotoMusic-Regular.ttf"
        ))),
    );
    for (family, name, bytes) in [
        (
            REGULAR.clone(),
            "Inter Regular",
            &include_bytes!("../../../assets/ui/Inter-Regular.ttf")[..],
        ),
        (
            MEDIUM.clone(),
            "Inter Medium",
            &include_bytes!("../../../assets/ui/Inter-Medium.ttf")[..],
        ),
        (
            SEMIBOLD.clone(),
            "Inter SemiBold",
            &include_bytes!("../../../assets/ui/Inter-SemiBold.ttf")[..],
        ),
        (
            BOLD.clone(),
            "Inter Bold",
            &include_bytes!("../../../assets/ui/Inter-Bold.ttf")[..],
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
        // Prefer the monochrome music face before egui's optional emoji faces.
        let stack = [name, japanese, music]
            .into_iter()
            .map(str::to_owned)
            .chain(proportional.iter().cloned())
            .collect();
        fonts.families.insert(family, stack);
    }
    ctx.set_fonts(fonts);
}

pub(super) fn apply(style: &mut eframe::egui::Style) {
    for (style_id, role) in [
        (TextStyle::Small, Type::Secondary),
        (TextStyle::Body, Type::Body),
        (TextStyle::Button, Type::Button),
        (TextStyle::Heading, Type::Workspace),
        (TextStyle::Monospace, Type::Numeric),
    ] {
        style.text_styles.insert(style_id, role.font());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;

    #[test]
    fn bundled_interface_covers_representative_glyphs_and_keeps_notation_family() {
        let ctx = Context::default();
        install(&ctx);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            ctx.fonts_mut(|fonts| {
                for text in [
                    "Étude d’Alba",
                    "Γειά",
                    "Музыка",
                    "日本語の練習",
                    "‘ ’ “ ” ♯ ♭ ¼ ½ ¾",
                    "𝅝 𝅗𝅥 ♩ ♪ 𝄽",
                    "← → ± × ≤ ≥",
                    "0/3 → 100% · F♯ Standard · 8 strings",
                ] {
                    assert!(
                        fonts.has_glyphs(&Type::Body.font(), text),
                        "Missing glyph in {text}"
                    );
                }
                assert_eq!(Type::Notation.font().family, FontFamily::Proportional);
            });
        });
    }
}
