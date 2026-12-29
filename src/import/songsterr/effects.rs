//! Source effect values and conservative adjacent-beat articulation links.
use crate::{import::rhythm::Time, music::*};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    Report, W, events,
    schema::{Beat, Bend, Dynamics, NoteData},
};

pub(super) fn authored_velocity(source: Option<&Dynamics>) -> Option<u8> {
    match source? {
        Dynamics::Key(key @ 1..=127) => Some(*key),
        Dynamics::Key(_) => None,
        Dynamics::Name(name) => ["ppp", "pp", "p", "mp", "mf", "f", "ff", "fff"]
            .iter()
            .position(|key| name.eq_ignore_ascii_case(key))
            .map(|i| (15 + i * 16) as u8),
    }
}

pub(super) fn note(
    source: &NoteData,
    beat: &Beat,
    pitch: Pitch,
    fingering: Option<Fingering>,
    gate: u32,
    location: &str,
    report: &mut Report,
) -> Note {
    let dynamics = source.velocity.as_ref().or(beat.velocity.as_ref());
    let velocity = authored_velocity(dynamics).unwrap_or_else(|| {
        if dynamics.is_some() {
            report.warn_at(
                W::Metadata,
                "Unknown Songsterr dynamic. Playback uses the default note velocity.",
                || location.into(),
            );
        }
        80
    });
    let mut note = Note {
        spelling: None,
        id: Uuid::new_v4(),
        pitch,
        fingering,
        velocity,
        tie_to: None,
        articulations: Vec::new(),
    };
    for (enabled, mark) in [
        (beat.palm_mute, Articulation::PalmMute),
        (beat.let_ring, Articulation::LetRing),
        (source.dead, Articulation::DeadNote),
        (source.ghost, Articulation::GhostNote),
        (source.staccato, Articulation::Staccato),
        (source.accentuated, Articulation::Accent),
    ] {
        if enabled {
            note.articulations.push(mark);
        }
    }
    if source.wide_vibrato || (!source.vibrato && beat.wide_vibrato) {
        note.articulations
            .push(Articulation::MeasuredVibrato(VibratoSpec {
                width: VibratoWidth::Wide,
                depth_cents: 50,
                period_ticks: 100,
            }));
    } else if source.vibrato || beat.vibrato {
        note.articulations.push(Articulation::Vibrato);
    }
    if let Some(direction) = beat.pick_stroke.as_deref() {
        match direction.to_ascii_lowercase().as_str() {
            "up" => note.articulations.push(Articulation::PickStroke {
                direction: Direction::Up,
            }),
            "down" => note.articulations.push(Articulation::PickStroke {
                direction: Direction::Down,
            }),
            _ => problem(
                &mut note,
                report,
                location,
                "pick stroke",
                short_text(direction),
                "Unknown pick direction.",
            ),
        }
    }
    if let Some([num, den]) = beat.tremolo {
        let ticks = if num == 0 || den == 0 {
            0
        } else {
            Time::new(
                i128::from(num) * i128::from(TICKS_PER_QUARTER * 4),
                i128::from(den),
            )
            .ticks()
        };
        if (1..=gate).contains(&ticks) {
            note.articulations.push(Articulation::TremoloPicking {
                subdivision_ticks: ticks,
            });
        } else {
            problem(
                &mut note,
                report,
                location,
                "tremolo picking",
                json!([num, den]),
                "Subdivision does not fit the sounding note.",
            );
        }
    }
    match source
        .slide
        .as_ref()
        .map(|name| name.to_ascii_lowercase())
        .as_deref()
    {
        Some("into_from_below" | "below") => note.articulations.push(Articulation::SlideIn {
            direction: Direction::Up,
        }),
        Some("into_from_above") => note.articulations.push(Articulation::SlideIn {
            direction: Direction::Down,
        }),
        Some("out_up") => note.articulations.push(Articulation::SlideOut {
            direction: Direction::Up,
        }),
        Some("out_down" | "downwards") => note.articulations.push(Articulation::SlideOut {
            direction: Direction::Down,
        }),
        Some("shift" | "legato") | None => {}
        Some(name) => problem(
            &mut note,
            report,
            location,
            "slide",
            short_text(name),
            "Unknown Songsterr slide type.",
        ),
    }
    harmonic(&mut note, source, location, report);
    if let Some(bend) = &source.bend {
        if let Some(articulation) = bend_mark(bend, gate, location, report) {
            note.articulations.push(articulation);
        } else {
            problem(
                &mut note,
                report,
                location,
                "bend",
                json!({"tone": bend.tone, "points": bend.points.iter().take(64).map(|p| [p.position,p.tone]).collect::<Vec<_>>()}),
                "The curve lacks supported ordered pitch points.",
            );
        }
    }
    let extras = source
        .extra
        .keys()
        .chain(
            beat.extra
                .keys()
                .filter(|key| !["beamStart", "beamStop"].contains(&key.as_str())),
        )
        .take(8)
        .map(|key| key.chars().take(72).collect::<String>())
        .collect::<Vec<_>>();
    if !extras.is_empty() {
        problem(
            &mut note,
            report,
            location,
            "source field",
            json!(extras),
            "An unimplemented field is present on this beat or note.",
        );
    }
    note
}

fn harmonic(note: &mut Note, source: &NoteData, location: &str, report: &mut Report) {
    let Some(kind) = source.harmonic.as_deref() else {
        return;
    };
    let harmonic = match kind.to_ascii_lowercase().as_str() {
        "natural" => HarmonicKind::Natural,
        "artificial" => HarmonicKind::Artificial,
        "pinch" => HarmonicKind::Pinch,
        "tap" | "tapped" => HarmonicKind::Tapped,
        _ => {
            problem(
                note,
                report,
                location,
                "harmonic",
                json!({"type": short_text(kind), "fret": source.harmonic_fret}),
                "Unknown harmonic voicing.",
            );
            return;
        }
    };
    let touch_fret = source
        .harmonic_fret
        .filter(|value| value.fract() == 0.0 && (1.0..=128.0).contains(value))
        .map(|value| value as u16);
    note.articulations.push(Articulation::HarmonicTechnique {
        kind: harmonic,
        touch_fret,
    });
    if source.harmonic_fret.is_some() && touch_fret.is_none() {
        problem(
            note,
            report,
            location,
            "harmonic touch",
            json!(source.harmonic_fret),
            "Fractional or unsupported harmonic touch fret.",
        );
    }
}

fn bend_mark(bend: &Bend, gate: u32, location: &str, report: &mut Report) -> Option<Articulation> {
    if !(1..=64).contains(&bend.points.len())
        || bend.points.first()?.position != 0.0
        || bend
            .points
            .windows(2)
            .any(|pair| pair[0].position >= pair[1].position)
    {
        return None;
    }
    let mut curve: Vec<PitchPoint> = Vec::with_capacity(bend.points.len());
    for point in &bend.points {
        if !(0.0..=60.0).contains(&point.position) || !(0.0..=1200.0).contains(&point.tone) {
            return None;
        }
        // The upstream converter maps 100 tone units to one whole tone.
        let cents = (point.tone * 2.0).round() as i16;
        let tick = (point.position * f64::from(gate) / 60.0).round() as Tick;
        if let Some(previous) = curve.last_mut()
            && previous.offset_ticks == tick
        {
            if previous.cents != cents {
                report.warn_at(
                    W::Timing,
                    "Songsterr bend points share a tick after rounding.",
                    || location.into(),
                );
            }
            if tick != 0 {
                previous.cents = cents;
            }
            continue;
        }
        curve.push(PitchPoint {
            offset_ticks: tick,
            cents,
        });
    }
    let first = curve.first()?.cents;
    let kind = if first == 0 {
        if !curve.iter().any(|point| point.cents > 0) {
            return None;
        }
        BendKind::Bend
    } else if curve.last()?.cents < first {
        BendKind::Release
    } else {
        BendKind::PreBend
    };
    Some(Articulation::StringBend {
        kind,
        curve: PitchCurve(curve),
    })
}

pub(super) fn link(
    note: &mut Note,
    source: &NoteData,
    next: Option<(&[Note], &[&NoteData])>,
    location: &str,
    report: &mut Report,
) {
    let slide = source
        .slide
        .as_ref()
        .map(|slide| slide.to_ascii_lowercase());
    let connected = match slide.as_deref() {
        Some("shift") => Some(TransitionTechnique::ShiftSlide),
        Some("legato") => Some(TransitionTechnique::LegatoSlide),
        _ => None,
    };
    if connected.is_none() && !source.hp {
        return;
    }
    let targets = next.and_then(|(notes, source_notes)| {
        let mut candidates = notes.iter().zip(source_notes).filter(|(target, source)| {
            events::same_string(note, target)
                && note.pitch != target.pitch
                && !target.articulations.contains(&Articulation::DeadNote)
                && !source.tie
        });
        let (target, _) = candidates.next()?;
        candidates.next().is_none().then_some(target)
    });
    let bent_grace = source.bend.is_some()
        && note
            .articulations
            .iter()
            .any(|mark| matches!(mark, Articulation::GraceNote { .. }));
    if !bent_grace
        && !source.dead
        && let Some(target) = targets
    {
        let technique = connected.unwrap_or(if target.pitch > note.pitch {
            TransitionTechnique::HammerOn
        } else {
            TransitionTechnique::PullOff
        });
        note.articulations.push(Articulation::Transition {
            technique,
            target: target.id,
        });
        if connected.is_some() && source.hp {
            problem(
                note,
                report,
                location,
                "hammer/pull with slide",
                json!({"slide": slide, "hp": true}),
                "The explicit connected slide takes precedence.",
            );
        }
    } else {
        problem(
            note,
            report,
            location,
            "connected technique",
            json!({"slide": slide, "hp": source.hp}),
            if bent_grace {
                "The authored grace bend supplies the transition."
            } else {
                "No unique contiguous same-string destination in this voice."
            },
        );
    }
}

fn short_text(value: &str) -> Value {
    Value::String(value.chars().take(80).collect())
}

pub(super) fn retain(note: &mut Note, effect: &str, original: Value, reason: &str) {
    note.articulations
        .push(Articulation::Imported(ImportedArticulation {
            source: "songsterr-json".into(),
            code: effect.into(),
            payload: json!({"effect": original, "reason": reason}),
        }));
}

pub(super) fn problem(
    note: &mut Note,
    report: &mut Report,
    location: &str,
    effect: &str,
    source: Value,
    reason: &str,
) {
    report.warn_at(
        W::Technique,
        &format!("Songsterr {effect}: {reason}"),
        || location.into(),
    );
    retain(note, effect, source, reason);
}
