//! Map GPIF note and beat effects without converting through legacy GP5 fields.
use guitarpro::io::gpif as gp;

use super::xml;
use crate::{
    import::{Report, WarningKind as W},
    music::{
        Articulation as A, BarKind, BendKind, Direction, HarmonicKind, ImportedArticulation,
        PitchCurve, PitchPoint, Tick, VibratoSpec, VibratoWidth,
    },
};

#[derive(Clone, Copy, Default)]
pub(super) struct Links {
    pub tie_in: bool,
    pub tie_out: bool,
    pub hammer: bool,
    pub slide: i32,
}

pub(super) fn diagnostic(
    marks: &mut Vec<A>,
    report: &mut Report,
    location: &str,
    code: &str,
    value: impl std::fmt::Debug,
    reason: &'static str,
) {
    report.warn_at(W::Technique, &format!("{code}: {reason}"), || {
        location.into()
    });
    let mut text = format!("{value:?}");
    text.truncate(text.floor_char_boundary(512));
    marks.push(A::Imported(ImportedArticulation {
        source: "guitar-pro-gpif".into(),
        code: code.into(),
        payload: serde_json::json!({"effect": text, "reason": reason}),
    }));
}

fn enabled(note: &gp::Note, key: &str) -> bool {
    note.properties
        .properties
        .iter()
        .any(|p| p.name == key && p.enable.is_some())
}

fn yes(value: &str) -> bool {
    value.eq_ignore_ascii_case("true") || value == "1"
}

pub(super) fn markings(
    note: &gp::Note,
    extra: &xml::Note,
    beat: &gp::Beat,
    beat_extra: &xml::Beat,
    duration: u32,
    location: &str,
    report: &mut Report,
) -> (Vec<A>, Links) {
    let property = |name| note.properties.properties.iter().find(|p| p.name == name);
    let mut marks = Vec::new();
    let flags = note.accent.unwrap_or(0);
    for (present, mark) in [
        (enabled(note, "PalmMuted"), A::PalmMute),
        (enabled(note, "Muted") || enabled(note, "Dead"), A::DeadNote),
        (note.let_ring.is_some(), A::LetRing),
        (
            note.anti_accent
                .as_deref()
                .is_some_and(|v| v.eq_ignore_ascii_case("normal")),
            A::GhostNote,
        ),
        (flags & 3 != 0, A::Staccato),
        (flags & 12 != 0, A::Accent),
        (
            enabled(note, "Tapped") || enabled(note, "LeftHandTapped"),
            A::Tapping,
        ),
    ] {
        if present {
            marks.push(mark);
        }
    }
    if flags & !13 != 0 {
        diagnostic(
            &mut marks,
            report,
            location,
            "accent flags",
            flags,
            "Staccatissimo, tenuto or unknown accents have reduced native detail.",
        );
    }
    if let Some(vibrato) = note
        .vibrato
        .as_deref()
        .filter(|v| !matches!(*v, "None" | ""))
    {
        if matches!(vibrato, "Slight" | "Wide") {
            let wide = vibrato == "Wide";
            marks.push(A::MeasuredVibrato(VibratoSpec {
                width: if wide {
                    VibratoWidth::Wide
                } else {
                    VibratoWidth::Narrow
                },
                depth_cents: if wide { 50 } else { 25 },
                period_ticks: 100,
            }));
        } else {
            diagnostic(
                &mut marks,
                report,
                location,
                "vibrato",
                vibrato,
                "Unknown vibrato type.",
            );
        }
    }
    if let Some(harmonic) = property("HarmonicType").and_then(|p| p.htype.as_deref()) {
        let kind = match harmonic.to_ascii_lowercase().as_str() {
            "natural" => Some(HarmonicKind::Natural),
            "artificial" => Some(HarmonicKind::Artificial),
            "pinch" => Some(HarmonicKind::Pinch),
            "tap" | "tapped" => Some(HarmonicKind::Tapped),
            _ => None,
        };
        let raw = property("HarmonicFret").and_then(|p| p.hfret);
        if let Some(kind) = kind {
            let touch_fret = raw
                .filter(|v| (1.0..=96.0).contains(v) && v.fract() == 0.0)
                .map(|v| v as u16);
            marks.push(A::HarmonicTechnique { kind, touch_fret });
            if raw.is_some() && touch_fret.is_none() {
                diagnostic(
                    &mut marks,
                    report,
                    location,
                    "harmonic position",
                    raw,
                    "Fractional or unusual harmonic touch position is retained as source data.",
                );
            }
        } else if !harmonic.eq_ignore_ascii_case("NoHarmonic") {
            diagnostic(
                &mut marks,
                report,
                location,
                "harmonic type",
                harmonic,
                "Unknown harmonic type.",
            );
        }
    }
    let slide = property("Slide").and_then(|p| p.flags).unwrap_or(0);
    for (flag, mark) in [
        (
            4,
            A::SlideOut {
                direction: Direction::Down,
            },
        ),
        (
            8,
            A::SlideOut {
                direction: Direction::Up,
            },
        ),
        (
            16,
            A::SlideIn {
                direction: Direction::Up,
            },
        ),
        (
            32,
            A::SlideIn {
                direction: Direction::Down,
            },
        ),
        (
            64,
            A::PickScrape {
                direction: Direction::Down,
            },
        ),
        (
            128,
            A::PickScrape {
                direction: Direction::Up,
            },
        ),
    ] {
        if slide & flag != 0 {
            marks.push(mark);
        }
    }
    if slide & !255 != 0 {
        diagnostic(
            &mut marks,
            report,
            location,
            "slide flags",
            slide,
            "Unknown slide bits.",
        );
    }
    let float = |key| property(key).and_then(|p| p.float);
    let bend = Shape {
        from: float("BendOriginValue"),
        middle: float("BendMiddleValue"),
        to: float("BendDestinationValue"),
        start: float("BendOriginOffset"),
        mid1: float("BendMiddleOffset1"),
        mid2: float("BendMiddleOffset2"),
        end: float("BendDestinationOffset"),
    };
    if bend.from.is_some() || bend.middle.is_some() || bend.to.is_some() || enabled(note, "Bended")
    {
        if let Some(curve) = bend.curve(duration, 0..=2400)
            && curve.0.iter().any(|p| p.cents > 0)
        {
            let first = curve.0[0].cents;
            let kind = if first == 0 {
                BendKind::Bend
            } else if curve.0.last().is_some_and(|p| p.cents < first) {
                BendKind::Release
            } else {
                BendKind::PreBend
            };
            marks.push(A::StringBend { kind, curve });
        } else {
            diagnostic(
                &mut marks,
                report,
                location,
                "string bend",
                bend,
                "The pitch curve is flat, invalid or outside the native range.",
            );
        }
    }
    if let Some(whammy) = &beat_extra.whammy {
        let shape = Shape {
            from: whammy.origin,
            middle: whammy.middle,
            to: whammy.destination,
            start: whammy.origin_offset,
            mid1: whammy.middle_offset1,
            mid2: whammy.middle_offset2,
            end: whammy.destination_offset,
        };
        if let Some(curve) = shape.curve(duration, -4800..=4800)
            && curve.0.iter().any(|p| p.cents != curve.0[0].cents)
        {
            marks.push(A::TremoloBar {
                kind: BarKind::Whammy,
                curve,
            });
        } else {
            diagnostic(
                &mut marks,
                report,
                location,
                "whammy",
                shape,
                "The bar curve is flat, invalid or outside the native range.",
            );
        }
    }
    if let Some(tremolo) = beat.tremolo.as_deref() {
        let ticks = match tremolo {
            "1/2" => 120,
            "1/4" => 60,
            "1/8" => 30,
            _ => 0,
        };
        if ticks > 0 && ticks <= duration {
            marks.push(A::TremoloPicking {
                subdivision_ticks: ticks,
            });
        } else {
            diagnostic(
                &mut marks,
                report,
                location,
                "tremolo picking",
                tremolo,
                "The source subdivision does not fit the native gate.",
            );
        }
    }
    for (code, value) in [
        ("ornament", note.ornament.as_deref()),
        ("wah", beat.wah.as_deref()),
        ("fade", beat.fadding.as_deref()),
        ("ottavia", beat_extra.ottavia.as_deref()),
        ("hairpin", beat_extra.hairpin.as_deref()),
        ("barre", beat_extra.barre.as_deref()),
    ] {
        if let Some(value) = value.filter(|s| !matches!(*s, "" | "None")) {
            diagnostic(
                &mut marks,
                report,
                location,
                code,
                value,
                "The source effect has no reliable native performance mapping.",
            );
        }
    }
    if note.trill.is_some()
        || extra.offset.is_some_and(|o| o != 0)
        || extra.duration.is_some_and(|d| d != 1.0)
        || extra.relative_velocity.is_some_and(|v| v != 0.0)
    {
        diagnostic(
            &mut marks,
            report,
            location,
            "note performance settings",
            (
                note.trill,
                extra.offset,
                extra.duration,
                extra.relative_velocity,
            ),
            "Trill, individual gate, relative dynamics or offset is retained as source metadata.",
        );
    }
    if let Some(properties) = &beat.properties {
        for p in &properties.properties {
            match (p.name.as_str(), p.direction.as_deref()) {
                ("PickStroke", Some("Up")) => marks.push(A::PickStroke {
                    direction: Direction::Up,
                }),
                ("PickStroke", Some("Down")) => marks.push(A::PickStroke {
                    direction: Direction::Down,
                }),
                ("Rasgueado", _) => marks.push(A::Rasgueado),
                ("Slapped", _) if p.enable.is_some() => marks.push(A::BassSlap),
                ("Popped", _) if p.enable.is_some() => marks.push(A::BassPop),
                _ if p.enable.is_some()
                    || p.direction.is_some()
                    || p.flags.is_some()
                    || p.float.is_some() =>
                {
                    diagnostic(
                        &mut marks,
                        report,
                        location,
                        "beat technique",
                        &p.name,
                        "The source beat technique has no reliable native mapping.",
                    )
                }
                _ => (),
            }
        }
    }
    (
        marks,
        Links {
            slide: slide & 3,
            hammer: enabled(note, "HopoOrigin"),
            tie_in: note.tie.as_ref().is_some_and(|t| yes(&t.destination)),
            tie_out: note.tie.as_ref().is_some_and(|t| yes(&t.origin)),
        },
    )
}

#[derive(Debug)]
struct Shape {
    from: Option<f64>,
    middle: Option<f64>,
    to: Option<f64>,
    start: Option<f64>,
    mid1: Option<f64>,
    mid2: Option<f64>,
    end: Option<f64>,
}

impl Shape {
    fn curve(&self, duration: u32, range: std::ops::RangeInclusive<i16>) -> Option<PitchCurve> {
        let from = self.from.unwrap_or(0.0);
        let to = self.to.or(self.middle).unwrap_or(from);
        let mut source = vec![(0.0, from), (self.start.unwrap_or(0.0), from)];
        if let Some(value) = self.middle {
            if let Some(offset) = self.mid1.or(self.mid2) {
                source.push((offset, value));
            } else {
                source.push((50.0, value));
            }
            if let Some(offset) = self.mid2.filter(|_| self.mid1.is_some()) {
                source.push((offset, value));
            }
        }
        source.push((self.end.unwrap_or(100.0), to));
        let mut points: Vec<PitchPoint> = Vec::new();
        let mut previous = 0.0;
        for (offset, value) in source {
            // GPIF uses percent progress and 25 units per quarter-tone.
            let cents = (value * 2.0).round();
            if !(previous..=100.0).contains(&offset)
                || !(f64::from(*range.start())..=f64::from(*range.end())).contains(&cents)
            {
                return None;
            }
            previous = offset;
            let offset_ticks = (f64::from(duration) * offset / 100.0).round() as Tick;
            let point = PitchPoint {
                offset_ticks,
                cents: cents as i16,
            };
            match points.last_mut() {
                Some(last) if last.offset_ticks > offset_ticks => return None,
                Some(last) if last.offset_ticks == offset_ticks => *last = point,
                _ => points.push(point),
            }
        }
        Some(PitchCurve(points))
    }
}
