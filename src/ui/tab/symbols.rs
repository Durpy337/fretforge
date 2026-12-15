//! A shared symbol vocabulary for engraving, tooltips, and the offline guide.
use std::borrow::Cow;

use eframe::egui::{Align2, Color32, FontId, Painter, Rect, Shape, Stroke, pos2};
use fretforge::music::{
    Articulation, BarKind, BendKind, Direction, HarmonicKind, PitchCurve, SpanTechnique,
    TransitionTechnique, VibratoWidth,
};

macro_rules! techniques {
    ($($id:ident => ($glyph:literal, $name:literal, $help:literal)),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(super) enum Symbol { $($id),+ }

        impl Symbol {
            pub const ALL: &[Self] = &[$(Self::$id),+];
            pub fn info(self) -> (&'static str, &'static str, &'static str) {
                match self { $(Self::$id => ($glyph, $name, $help)),+ }
            }
        }
    };
}

techniques! {
    Hammer => ("H", "Hammer-on", "Sound the higher note by pressing the string sharply with a fretting finger."),
    Pull => ("P", "Pull-off", "Sound the lower note by pulling a fretting finger away from the string."),
    LegatoSlide => ("/", "Legato slide", "Slide to the next fret without picking again."),
    ShiftSlide => ("/", "Shift slide", "Slide to the next fret and pick the destination note."),
    SlideInUp => ("/", "Slide in from below", "Approach the marked fret from a lower pitch."),
    SlideInDown => ("\\", "Slide in from above", "Approach the marked fret from a higher pitch."),
    SlideOutUp => ("/", "Slide out upward", "Leave the marked fret by sliding up in pitch."),
    SlideOutDown => ("\\", "Slide out downward", "Leave the marked fret by sliding down in pitch."),
    Bend => ("B", "Bend", "Push or pull the string sideways to raise its pitch."),
    PreBend => ("PB", "Pre-bend", "Bend the string before sounding the note."),
    Release => ("R", "Bend release", "Relax a bent string to lower its pitch."),
    Vibrato => ("~", "Narrow vibrato", "Use small, repeated pitch changes on a held note."),
    WideVibrato => ("~~", "Wide vibrato", "Use wider repeated pitch changes on a held note."),
    TremoloPick => ("///", "Tremolo picking", "Pick the note repeatedly at the indicated tick subdivision."),
    Whammy => ("Bar", "Whammy bar", "Move the bridge bar to change string pitch."),
    Dive => ("Dive", "Dive bomb", "Push the bridge bar to drop the pitch sharply."),
    Amplitude => ("Amp.", "Amplitude tremolo", "Vary loudness periodically while the note sounds."),
    PalmMute => ("P.M.", "Palm mute", "Rest the edge of your picking hand near the bridge to damp the string."),
    Natural => ("N.H.", "Natural harmonic", "Lightly touch an open string at a harmonic node."),
    Artificial => ("A.H.", "Artificial harmonic", "Fret a note and touch a node farther up the string."),
    Pinch => ("P.H.", "Pinch harmonic", "Brush the string with the thumb immediately after picking."),
    Tapped => ("T.H.", "Tapped harmonic", "Tap a harmonic node above a fretted note."),
    Tap => ("T", "Tapping", "Use a finger of the picking hand to sound a fretted note."),
    Trill => ("tr", "Trill", "Alternate rapidly between the written pitch and a neighboring pitch."),
    Dead => ("x", "Dead note", "Play the damped string for a percussive sound."),
    Ghost => ("( )", "Ghost note", "Play the note lightly so it sits behind the main rhythm."),
    LetRing => ("let ring", "Let ring", "Leave the string sounding beyond the attack."),
    Staccato => ("•", "Staccato", "Play the note short and detached."),
    Accent => (">", "Accent", "Give the note a stronger attack."),
    Grace => ("gr.", "Grace note", "Use the small note to lead into the principal note."),
    Upstroke => ("V", "Upstroke", "Pick toward the lower-pitched strings."),
    Downstroke => ("Π", "Downstroke", "Pick toward the higher-pitched strings."),
    SweepUp => ("SW↑", "Sweep up", "Use one continuous upstroke across successive strings."),
    SweepDown => ("SW↓", "Sweep down", "Use one continuous downstroke across successive strings."),
    ScrapeUp => ("PS↑", "Pick scrape up", "Scrape the pick along a wound string toward the bridge for a rising effect."),
    ScrapeDown => ("PS↓", "Pick scrape down", "Scrape the pick along a wound string for a falling effect."),
    Rasgueado => ("rasg.", "Rasgueado", "Fan the fingers outward in a flamenco-style strum."),
    Slap => ("S", "Bass slap", "Strike the bass string with the thumb."),
    Pop => ("P", "Bass pop", "Pull and release the bass string so it snaps back."),
    Imported => ("FX", "Unmapped source effect", "The source effect is preserved for inspection."),
    Tie => ("tie", "Tie", "Let the first note continue into the second without another attack."),
}

impl Symbol {
    pub fn is_bend(self) -> bool {
        matches!(self, Self::Bend | Self::PreBend | Self::Release)
    }

    pub fn anchored(self) -> bool {
        self.is_bend()
            || matches!(
                self,
                Self::SlideInUp
                    | Self::SlideInDown
                    | Self::SlideOutUp
                    | Self::SlideOutDown
                    | Self::Vibrato
                    | Self::WideVibrato
            )
    }
}

#[derive(Clone, Debug)]
pub(super) struct Mark {
    pub symbol: Symbol,
    pub suffix: String,
    pub detail: String,
}

impl Mark {
    pub fn new(symbol: Symbol) -> Self {
        Self {
            symbol,
            suffix: String::new(),
            detail: String::new(),
        }
    }
    pub fn text(&self) -> Cow<'_, str> {
        let glyph = self.symbol.info().0;
        if self.suffix.is_empty() {
            Cow::Borrowed(glyph)
        } else {
            Cow::Owned(format!("{glyph} {}", self.suffix))
        }
    }
    pub fn tooltip(&self) -> String {
        let (_, name, help) = self.symbol.info();
        format!("{name}\n{help}{}", self.detail)
    }
}

fn direction(direction: Direction, up: Symbol, down: Symbol) -> Symbol {
    match direction {
        Direction::Up => up,
        Direction::Down => down,
    }
}

pub(super) fn amount(cents: i16) -> String {
    let sign = if cents < 0 { "−" } else { "" };
    let magnitude = cents.unsigned_abs();
    let whole = magnitude / 200;
    let fraction = match magnitude % 200 {
        0 => "",
        50 => "¼",
        100 => "½",
        150 => "¾",
        _ => {
            let decimal = format!("{:.3}", f64::from(magnitude) / 200.0);
            return format!("{sign}{}", decimal.trim_end_matches('0'));
        }
    };
    if magnitude == 200 {
        return format!("{sign}Full");
    }
    if whole == 0 && !fraction.is_empty() {
        format!("{sign}{fraction}")
    } else {
        format!("{sign}{whole}{fraction}")
    }
}

fn curve_mark(symbol: Symbol, curve: &PitchCurve) -> Mark {
    let cents = curve
        .0
        .iter()
        .map(|p| p.cents)
        .max_by_key(|c| c.unsigned_abs())
        .unwrap_or_default();
    let first = curve.0.first().map_or(0, |point| point.cents);
    let last = curve.0.last().map_or(0, |point| point.cents);
    Mark {
        symbol,
        suffix: amount(cents),
        detail: format!(
            "\n{} pitch control points · start {first:+}, end {last:+}, peak {cents:+} cents",
            curve.0.len()
        ),
    }
}

use Symbol as S;

pub(super) fn note_mark(technique: &Articulation) -> Mark {
    use Articulation as A;
    let symbol = match technique {
        A::Transition { technique, .. } => match technique {
            TransitionTechnique::HammerOn => S::Hammer,
            TransitionTechnique::PullOff => S::Pull,
            TransitionTechnique::LegatoSlide => S::LegatoSlide,
            TransitionTechnique::ShiftSlide => S::ShiftSlide,
        },
        A::HammerOn => S::Hammer,
        A::PullOff => S::Pull,
        A::Slide => S::ShiftSlide,
        A::SlideIn { direction: d } => direction(*d, S::SlideInUp, S::SlideInDown),
        A::SlideOut { direction: d } => direction(*d, S::SlideOutUp, S::SlideOutDown),
        A::Bend { cents } => {
            return Mark {
                symbol: S::Bend,
                suffix: amount(*cents),
                detail: format!("\n{cents:+} cents"),
            };
        }
        A::StringBend { kind, curve } => {
            return curve_mark(
                match kind {
                    BendKind::Bend => S::Bend,
                    BendKind::PreBend => S::PreBend,
                    BendKind::Release => S::Release,
                },
                curve,
            );
        }
        A::Vibrato => S::Vibrato,
        A::MeasuredVibrato(spec) => {
            return Mark {
                symbol: if spec.width == VibratoWidth::Wide {
                    S::WideVibrato
                } else {
                    S::Vibrato
                },
                suffix: String::new(),
                detail: format!(
                    "\n{} cents, period {} ticks",
                    spec.depth_cents, spec.period_ticks
                ),
            };
        }
        A::TremoloPicking { subdivision_ticks } => {
            return Mark {
                symbol: S::TremoloPick,
                suffix: subdivision_ticks.to_string(),
                detail: format!("\nAttack every {subdivision_ticks} ticks"),
            };
        }
        A::TremoloBar { kind, curve } => {
            return curve_mark(
                if *kind == BarKind::DiveBomb {
                    S::Dive
                } else {
                    S::Whammy
                },
                curve,
            );
        }
        A::AmplitudeTremolo {
            period_ticks,
            depth_percent,
        } => {
            return Mark {
                symbol: S::Amplitude,
                suffix: String::new(),
                detail: format!("\n{depth_percent}% depth, period {period_ticks} ticks"),
            };
        }
        A::PalmMute => S::PalmMute,
        A::Harmonic { artificial } => {
            if *artificial {
                S::Artificial
            } else {
                S::Natural
            }
        }
        A::HarmonicTechnique { kind, touch_fret } => {
            return Mark {
                symbol: match kind {
                    HarmonicKind::Natural => S::Natural,
                    HarmonicKind::Artificial => S::Artificial,
                    HarmonicKind::Pinch => S::Pinch,
                    HarmonicKind::Tapped => S::Tapped,
                },
                suffix: touch_fret.map_or_else(String::new, |fret| fret.to_string()),
                detail: String::new(),
            };
        }
        A::Tapping => S::Tap,
        A::Trill {
            interval_semitones,
            subdivision_ticks,
        } => {
            return Mark {
                symbol: S::Trill,
                suffix: String::new(),
                detail: format!(
                    "\n{interval_semitones:+} semitones, every {subdivision_ticks} ticks"
                ),
            };
        }
        A::DeadNote => S::Dead,
        A::GhostNote => S::Ghost,
        A::LetRing => S::LetRing,
        A::Staccato => S::Staccato,
        A::Accent => S::Accent,
        A::GraceNote { .. } => S::Grace,
        A::PickStroke { direction: d } => direction(*d, S::Upstroke, S::Downstroke),
        A::SweepPicking { direction: d } => direction(*d, S::SweepUp, S::SweepDown),
        A::PickScrape { direction: d } => direction(*d, S::ScrapeUp, S::ScrapeDown),
        A::Rasgueado => S::Rasgueado,
        A::BassSlap => S::Slap,
        A::BassPop => S::Pop,
        A::Imported(data) => return imported_mark(data),
    };
    Mark::new(symbol)
}

pub(super) fn span_mark(technique: &SpanTechnique) -> Mark {
    use Articulation as A;
    use SpanTechnique as T;
    match technique {
        T::LetRing => Mark::new(S::LetRing),
        T::PalmMute => Mark::new(S::PalmMute),
        T::MeasuredVibrato(spec) => note_mark(&A::MeasuredVibrato(*spec)),
        T::TremoloPicking { subdivision_ticks } => note_mark(&A::TremoloPicking {
            subdivision_ticks: *subdivision_ticks,
        }),
        T::TremoloBar { kind, curve } => curve_mark(
            if *kind == BarKind::DiveBomb {
                S::Dive
            } else {
                S::Whammy
            },
            curve,
        ),
        T::AmplitudeTremolo {
            period_ticks,
            depth_percent,
        } => note_mark(&A::AmplitudeTremolo {
            period_ticks: *period_ticks,
            depth_percent: *depth_percent,
        }),
        T::SweepPicking { direction: d } => Mark::new(direction(*d, S::SweepUp, S::SweepDown)),
        T::PickScrape { direction: d } => Mark::new(direction(*d, S::ScrapeUp, S::ScrapeDown)),
        T::Rasgueado => Mark::new(S::Rasgueado),
        T::Imported(data) => imported_mark(data),
    }
}

fn imported_mark(data: &fretforge::music::ImportedArticulation) -> Mark {
    let reason = data
        .payload
        .get("reason")
        .and_then(|v| v.as_str())
        .unwrap_or("No complete native mapping was recorded.");
    let original = data.payload.get("effect").unwrap_or(&data.payload);
    let source = original
        .as_str()
        .map_or_else(|| original.to_string(), str::to_owned);
    Mark {
        symbol: S::Imported,
        suffix: String::new(),
        detail: format!(
            "\n{} · {}\n{}\nOriginal: {}",
            data.source,
            data.code,
            reason,
            source.chars().take(420).collect::<String>()
        ),
    }
}

pub(super) fn paint_mark(
    painter: &Painter,
    mark: &Mark,
    rect: Rect,
    font: &FontId,
    color: Color32,
) {
    let center = rect.center();
    let unit = font.size / 12.0;
    let stroke = Stroke::new(unit.max(1.0), color);
    match mark.symbol {
        S::Bend | S::PreBend | S::Release => {
            let start = pos2(rect.left() + 3.0 * unit, center.y + 3.0 * unit);
            let bend = pos2(start.x + 8.0 * unit, center.y);
            let direction = if mark.symbol == S::Release { 1.0 } else { -1.0 };
            let tip = pos2(bend.x, center.y + direction * 5.0 * unit);
            let low = pos2(start.x, center.y - direction * 4.0 * unit);
            let arrow_start = if mark.symbol == S::Release {
                low
            } else {
                start
            };
            painter.add(
                eframe::egui::epaint::QuadraticBezierShape::from_points_stroke(
                    [arrow_start, bend, tip],
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ),
            );
            painter.add(Shape::line(
                vec![
                    pos2(tip.x - 2.0 * unit, tip.y - direction * 2.8 * unit),
                    tip,
                    pos2(tip.x + 2.0 * unit, tip.y - direction * 2.8 * unit),
                ],
                stroke,
            ));
            let label = match mark.symbol {
                S::PreBend if !mark.suffix.is_empty() => format!("PB {}", mark.suffix),
                _ if mark.suffix.is_empty() => mark.symbol.info().0.into(),
                _ => mark.suffix.clone(),
            };
            painter.text(
                pos2(tip.x + 4.0 * unit, center.y),
                Align2::LEFT_CENTER,
                label,
                font.clone(),
                color,
            );
        }
        S::Vibrato | S::WideVibrato => {
            let height = if mark.symbol == S::WideVibrato {
                3.0
            } else {
                1.8
            } * unit;
            let points = (0..9)
                .map(|i| {
                    pos2(
                        center.x + (i as f32 - 4.0) * 2.4 * unit,
                        center.y + (i as f32 * std::f32::consts::FRAC_PI_2).sin() * height,
                    )
                })
                .collect();
            painter.add(Shape::line(points, stroke));
        }
        S::Downstroke => {
            let points = [(-4.0, 4.0), (-4.0, -4.0), (4.0, -4.0), (4.0, 4.0)]
                .into_iter()
                .map(|(x, y)| pos2(center.x + x * unit, center.y + y * unit))
                .collect();
            painter.add(Shape::line(points, stroke));
        }
        _ => {
            painter.text(
                center,
                Align2::CENTER_CENTER,
                mark.text(),
                font.clone(),
                color,
            );
        }
    }
}
