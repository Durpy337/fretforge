use uuid::Uuid;

use super::{
    Articulation, ArticulationSpan, BarKind, BendKind, ImportedArticulation, PitchCurve,
    SpanTechnique, Tick, ValidationError, VibratoSpec, require,
    validation::{IndexedNote, ScoreIndex},
};

impl Articulation {
    pub(super) fn validate(
        &self,
        source: &IndexedNote<'_>,
        index: &ScoreIndex<'_>,
    ) -> Result<(), ValidationError> {
        let duration = source.end - source.start;
        let parameters = match self {
            Self::GraceNote {
                timing: Some(timing),
                ..
            } if Tick::from(timing.borrowed_ticks) > duration => {
                Err("A grace note cannot borrow more than its duration.")
            }
            Self::Transition { target, .. } | Self::GraceNote { target, .. } => {
                return validate_target(source, *target, index);
            }
            Self::Bend { cents } if !(1..=2400).contains(cents) => {
                Err("Legacy bend must be between 1 and 2400 cents.")
            }
            Self::StringBend { kind, curve } => validate_bend(*kind, curve, duration),
            Self::MeasuredVibrato(spec) => validate_vibrato(*spec),
            Self::TremoloPicking { subdivision_ticks } => {
                validate_subdivision(*subdivision_ticks, duration)
            }
            Self::TremoloBar { kind, curve } => validate_bar(*kind, curve, duration),
            Self::AmplitudeTremolo {
                period_ticks,
                depth_percent,
            } => validate_amplitude(*period_ticks, *depth_percent),
            Self::HarmonicTechnique {
                touch_fret: Some(0),
                ..
            } => Err("Harmonic touch fret must be positive."),
            Self::Trill {
                interval_semitones,
                subdivision_ticks,
            } => {
                if *interval_semitones == 0
                    || source
                        .note
                        .pitch
                        .0
                        .checked_add(i16::from(*interval_semitones))
                        .is_none()
                {
                    Err("Trill interval must be nonzero and keep the second pitch in range.")
                } else {
                    validate_subdivision(*subdivision_ticks, duration)
                }
            }
            Self::Imported(imported) => validate_imported(imported),
            _ => Ok(()),
        };
        parameters.map_err(|error| {
            ValidationError(format!("Note {} articulation: {error}", source.note.id))
        })
    }
}

impl ArticulationSpan {
    pub(super) fn validate(&self, track: &str, score_end: Tick) -> Result<(), ValidationError> {
        if self.start_tick >= self.end_tick || self.end_tick > score_end {
            return Err(ValidationError(format!(
                "Articulation span on {track} must have a positive duration within the score."
            )));
        }
        let duration = self.end_tick - self.start_tick;
        let result = match &self.technique {
            SpanTechnique::MeasuredVibrato(spec) => validate_vibrato(*spec),
            SpanTechnique::TremoloPicking { subdivision_ticks } => {
                validate_subdivision(*subdivision_ticks, duration)
            }
            SpanTechnique::TremoloBar { kind, curve } => validate_bar(*kind, curve, duration),
            SpanTechnique::AmplitudeTremolo {
                period_ticks,
                depth_percent,
            } => validate_amplitude(*period_ticks, *depth_percent),
            SpanTechnique::Imported(imported) => validate_imported(imported),
            _ => Ok(()),
        };
        result.map_err(|error| {
            ValidationError(format!(
                "Articulation span on {track} at tick {}: {error}",
                self.start_tick
            ))
        })
    }
}

fn validate_target(
    source: &IndexedNote<'_>,
    target_id: Uuid,
    index: &ScoreIndex<'_>,
) -> Result<(), ValidationError> {
    let target = index.notes.get(&target_id).ok_or_else(|| {
        ValidationError(format!(
            "Note {} articulation references missing note {target_id}.",
            source.note.id
        ))
    })?;
    require(
        source.track == target.track && source.voice == target.voice && source.end <= target.start,
        || {
            format!(
                "Note {} articulation target {target_id} must be a later note in the same track and voice.",
                source.note.id
            )
        },
    )
}

type ParameterResult = Result<(), &'static str>;

fn validate_curve(
    curve: &PitchCurve,
    duration: Tick,
    limits: std::ops::RangeInclusive<i16>,
) -> ParameterResult {
    let points = &curve.0;
    if points.first().is_none_or(|point| point.offset_ticks != 0) {
        return Err("Pitch curve must have an initial point at tick zero.");
    }
    if points
        .windows(2)
        .any(|pair| pair[0].offset_ticks >= pair[1].offset_ticks)
        || points.iter().any(|point| point.offset_ticks > duration)
    {
        return Err("Pitch curve offsets must strictly increase within the note or span.");
    }
    if points.iter().any(|point| !limits.contains(&point.cents)) {
        return Err("Pitch curve point exceeds the supported pitch offset.");
    }
    Ok(())
}

fn validate_bend(kind: BendKind, curve: &PitchCurve, duration: Tick) -> ParameterResult {
    validate_curve(curve, duration, 0..=2400)?;
    let first = curve.0[0].cents;
    let valid = match kind {
        BendKind::Bend => first == 0 && curve.0.iter().any(|point| point.cents > 0),
        BendKind::PreBend => first > 0,
        BendKind::Release => first > 0 && curve.0.last().is_some_and(|point| point.cents < first),
    };
    if valid {
        Ok(())
    } else {
        Err("Pitch curve does not match the bend, pre-bend, or release kind.")
    }
}

fn validate_bar(kind: BarKind, curve: &PitchCurve, duration: Tick) -> ParameterResult {
    validate_curve(curve, duration, -4800..=4800)?;
    let first = curve.0[0].cents;
    let valid = match kind {
        BarKind::Whammy => curve.0.iter().any(|point| point.cents != first),
        BarKind::DiveBomb => curve.0.iter().any(|point| point.cents < first.min(0)),
    };
    if valid {
        Ok(())
    } else {
        Err("Tremolo bar curve must modulate pitch; a dive bomb must dip below nominal pitch.")
    }
}

fn validate_subdivision(ticks: u32, duration: Tick) -> ParameterResult {
    if ticks > 0 && Tick::from(ticks) <= duration {
        Ok(())
    } else {
        Err("Rhythmic subdivision must be positive and fit within the note or span.")
    }
}

fn validate_vibrato(spec: VibratoSpec) -> ParameterResult {
    if spec.period_ticks > 0 && (1..=2400).contains(&spec.depth_cents) {
        Ok(())
    } else {
        Err("Vibrato needs a positive period and a depth of 1 to 2400 cents.")
    }
}

fn validate_amplitude(period: u32, depth: u8) -> ParameterResult {
    if period > 0 && (1..=100).contains(&depth) {
        Ok(())
    } else {
        Err("Amplitude tremolo needs a positive period and a depth of 1 to 100 percent.")
    }
}

fn validate_imported(imported: &ImportedArticulation) -> ParameterResult {
    if imported.source.trim().is_empty() || imported.code.trim().is_empty() {
        Err("Imported articulation must identify its source and code.")
    } else {
        Ok(())
    }
}
