//! Translate legacy markings and preserve unsupported source parameters.
use super::{Format, Report, WarningKind};
use crate::music::*;
use guitarpro as gp;

pub(super) fn opaque(code: &str, source: &impl std::fmt::Debug) -> Articulation {
    let reason = match code {
        "grace note" => "The embedded onset cannot be represented without changing written timing.",
        "note gate or fade" => {
            "Individual note duration, gate or fade differs from the written beat."
        }
        "trill" => "The source trill fingering is retained without a native performance mapping.",
        "unsupported pitch curve" => "The source curve is outside the supported range or shape.",
        "pitch curve vibrato" => "Native curves do not encode vibrato per point.",
        "harmonic details" => "The special source harmonic voicing is only partially mapped.",
        _ => "This source effect has no reliable native interpretation.",
    };
    opaque_reason(code, source, reason)
}

pub(super) fn opaque_reason(
    code: &str,
    source: &impl std::fmt::Debug,
    reason: &str,
) -> Articulation {
    Articulation::Imported(ImportedArticulation {
        source: "guitar-pro-legacy".into(),
        code: code.into(),
        payload: serde_json::json!({ "effect": format!("{source:?}"), "reason": reason }),
    })
}

pub(super) fn map(
    n: &gp::Note,
    beat: &gp::model::legacy::beat::BeatEffects,
    ticks: u32,
    report: &mut Report,
) -> Vec<Articulation> {
    let e = &n.effect;
    let mut markings = Vec::new();
    for (enabled, mark) in [
        (e.palm_mute, Articulation::PalmMute),
        (e.let_ring, Articulation::LetRing),
        (e.ghost_note, Articulation::GhostNote),
        (e.staccato, Articulation::Staccato),
        (
            e.accentuated_note || e.heavy_accentuated_note,
            Articulation::Accent,
        ),
        (n.kind == gp::NoteType::Dead, Articulation::DeadNote),
        (e.vibrato || beat.vibrato, Articulation::Vibrato),
        (beat.has_rasgueado, Articulation::Rasgueado),
        (
            beat.slap_effect == gp::SlapEffect::Tapping,
            Articulation::Tapping,
        ),
        (
            beat.slap_effect == gp::SlapEffect::Slapping,
            Articulation::BassSlap,
        ),
        (
            beat.slap_effect == gp::SlapEffect::Popping,
            Articulation::BassPop,
        ),
    ] {
        if enabled {
            markings.push(mark);
        }
    }
    for slide in &e.slides {
        let mark = match slide {
            gp::SlideType::IntoFromAbove => Articulation::SlideIn {
                direction: Direction::Down,
            },
            gp::SlideType::IntoFromBelow => Articulation::SlideIn {
                direction: Direction::Up,
            },
            gp::SlideType::OutDownwards => Articulation::SlideOut {
                direction: Direction::Down,
            },
            gp::SlideType::OutUpWards => Articulation::SlideOut {
                direction: Direction::Up,
            },
            _ => continue,
        };
        markings.push(mark);
    }
    if let Some(h) = &e.harmonic {
        let kind = match h.kind {
            gp::HarmonicType::Natural => HarmonicKind::Natural,
            gp::HarmonicType::Artificial | gp::HarmonicType::Semi => HarmonicKind::Artificial,
            gp::HarmonicType::Tapped => HarmonicKind::Tapped,
            gp::HarmonicType::Pinch => HarmonicKind::Pinch,
        };
        markings.push(Articulation::HarmonicTechnique {
            kind,
            touch_fret: h
                .fret
                .and_then(|f| u16::try_from(f).ok())
                .filter(|&f| f > 0),
        });
        if h.pitch.is_some() || h.octave.is_some() || h.kind == gp::HarmonicType::Semi {
            markings.push(opaque("harmonic details", h));
            report.warn(
                WarningKind::Technique,
                "Special harmonic voicing details are retained as source metadata.",
            );
        }
    }
    if let Some(tremolo) = &e.tremolo_picking
        && let Ok(interval) = super::legacy::duration(&tremolo.duration)
    {
        markings.push(Articulation::TremoloPicking {
            subdivision_ticks: (interval.round() as u32).clamp(1, ticks),
        });
    }
    for (curve, bar) in [(e.bend.as_ref(), false), (beat.tremolo_bar.as_ref(), true)] {
        if let Some(bend) = curve {
            let mut points = std::collections::BTreeMap::new();
            let gp3_dip = bar && report.format == Format::Gp3;
            if gp3_dip {
                let raw =
                    (-i32::from(bend.value) * 2).clamp(i32::from(i16::MIN), i32::from(i16::MAX));
                points.extend([
                    (0, 0),
                    (Tick::from(ticks.div_ceil(2)), raw as i16),
                    (Tick::from(ticks), 0),
                ]);
            } else {
                report.warn(
                    WarningKind::Technique,
                    "The legacy decoder rounds bend points to quarter tones and twelfths of the gate.",
                );
                let divisor = Tick::from(bend.max_position.max(1));
                for p in &bend.points {
                    let time = (Tick::from(p.position) * Tick::from(ticks) + divisor / 2) / divisor;
                    let cents = i16::from(p.value) * 50 / i16::from(bend.semitone_length.max(1));
                    points.insert(time.min(Tick::from(ticks)), cents);
                }
            }
            if let Some((_, &first)) = points.first_key_value() {
                points.entry(0).or_insert(first);
                let curve = PitchCurve(
                    points
                        .into_iter()
                        .map(|(offset_ticks, cents)| PitchPoint {
                            offset_ticks,
                            cents,
                        })
                        .collect(),
                );
                let valid_range = if bar { -4800..=4800 } else { 0..=2400 };
                if curve.0.iter().all(|p| valid_range.contains(&p.cents))
                    && curve.0.iter().any(|p| p.cents != first)
                {
                    if bar {
                        markings.push(Articulation::TremoloBar {
                            kind: BarKind::Whammy,
                            curve,
                        });
                    } else {
                        let last = curve.0.last().map_or(first, |p| p.cents);
                        let kind = if first == 0 {
                            BendKind::Bend
                        } else if last < first {
                            BendKind::Release
                        } else {
                            BendKind::PreBend
                        };
                        markings.push(Articulation::StringBend { kind, curve });
                    }
                } else if !bar
                    && first > 0
                    && first <= 2400
                    && curve.0.iter().all(|p| p.cents == first)
                {
                    markings.push(Articulation::StringBend {
                        kind: BendKind::PreBend,
                        curve,
                    });
                } else {
                    markings.push(opaque("unsupported pitch curve", bend));
                    report.warn(WarningKind::Technique, "A pitch curve outside the native range or shape was retained as source metadata.");
                }
            }
            if bend.points.iter().any(|p| p.vibrato) {
                markings.push(opaque("pitch curve vibrato", bend));
                report.warn(
                    WarningKind::Technique,
                    "Vibrato attached to pitch-curve points is retained as source metadata.",
                );
            }
        }
    }
    if let Some(trill) = &e.trill {
        markings.push(opaque("trill", trill));
        report.warn(
            WarningKind::Technique,
            "Trill fingering is retained as source metadata.",
        );
    }
    if beat.fade_in
        || n.duration.is_some()
        || n.tuplet.is_some()
        || (n.duration_percent - 1.0).abs() > 0.001
    {
        markings.push(opaque(
            "note gate or fade",
            &(n.duration, n.tuplet, n.duration_percent, beat.fade_in),
        ));
        report.warn(
            WarningKind::Technique,
            "Individual note gate or fade is retained as source metadata.",
        );
    }
    markings
}
