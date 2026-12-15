//! Translates performance marks into scheduling and synth controller effects.
use std::f64::consts::TAU;

use crate::music::{Articulation, PitchCurve, SpanTechnique, Tick, VibratoSpec};

#[derive(Clone)]
pub(super) enum Effect {
    Curve(PitchCurve),
    Vibrato(VibratoSpec),
    Amplitude { period: u32, depth: u8 },
    Ramp { from: i16, to: i16, duration: Tick },
}

#[derive(Clone)]
pub(super) struct Modulation {
    pub start: f64,
    pub end: f64,
    pub effect: Effect,
}

impl Modulation {
    pub fn value(&self, tick: f64) -> (f32, f32) {
        if tick < self.start || tick > self.end {
            return (0.0, 1.0);
        }
        let local = tick - self.start;
        match &self.effect {
            Effect::Curve(curve) => {
                let after = curve.0.partition_point(|p| p.offset_ticks as f64 <= local);
                let first = curve.0.get(after.saturating_sub(1));
                let value = first.map_or(0.0, |a| {
                    curve.0.get(after).map_or(f32::from(a.cents), |b| {
                        let ratio = (local - a.offset_ticks as f64)
                            / (b.offset_ticks - a.offset_ticks) as f64;
                        (f64::from(a.cents) + ratio * (f64::from(b.cents) - f64::from(a.cents)))
                            as f32
                    })
                });
                (value, 1.0)
            }
            Effect::Vibrato(spec) => (
                (TAU * local / f64::from(spec.period_ticks.max(1))).sin() as f32
                    * f32::from(spec.depth_cents),
                1.0,
            ),
            Effect::Amplitude { period, depth } => (
                0.0,
                1.0 - f32::from(*depth) / 100.0
                    * ((1.0 - (TAU * local / f64::from((*period).max(1))).cos()) * 0.5) as f32,
            ),
            Effect::Ramp { from, to, duration } => {
                let fraction = (local / (*duration).max(1) as f64).clamp(0.0, 1.0) as f32;
                (
                    f32::from(*from) + fraction * (f32::from(*to) - f32::from(*from)),
                    1.0,
                )
            }
        }
    }

    pub fn weight(&self) -> usize {
        match &self.effect {
            Effect::Curve(curve) => curve.0.len().max(1),
            _ => 1,
        }
    }
}

#[derive(Default)]
pub(super) struct Attributes {
    pub notes: Vec<Modulation>,
    pub velocity_gain: f32,
    pub shorten: f64,
    pub subdivision: Option<u32>,
    pub let_ring: bool,
    pub harmonic: bool,
}

impl Attributes {
    pub fn new() -> Self {
        Self {
            velocity_gain: 1.0,
            shorten: 1.0,
            ..Self::default()
        }
    }
    fn effect(&mut self, start: f64, end: f64, effect: Effect) {
        self.notes.push(Modulation { start, end, effect });
    }

    pub fn note(&mut self, a: &Articulation, start: Tick, end: Tick) {
        use Articulation as A;
        let s = start as f64;
        let e = end as f64;
        match a {
            A::StringBend { curve, .. } | A::TremoloBar { curve, .. } => {
                self.effect(s, e, Effect::Curve(curve.clone()))
            }
            A::Bend { cents } => self.effect(
                s,
                e,
                Effect::Ramp {
                    from: 0,
                    to: *cents,
                    duration: (end - start).div_ceil(2),
                },
            ),
            A::MeasuredVibrato(spec) => self.effect(s, e, Effect::Vibrato(*spec)),
            A::Vibrato => self.effect(
                s,
                e,
                Effect::Vibrato(VibratoSpec {
                    width: crate::music::VibratoWidth::Narrow,
                    depth_cents: 25,
                    period_ticks: 100,
                }),
            ),
            A::AmplitudeTremolo {
                period_ticks,
                depth_percent,
            } => self.effect(
                s,
                e,
                Effect::Amplitude {
                    period: *period_ticks,
                    depth: *depth_percent,
                },
            ),
            A::TremoloPicking { subdivision_ticks } => self.subdivision = Some(*subdivision_ticks),
            A::PalmMute => {
                self.shorten = self.shorten.min(0.50);
                self.velocity_gain *= 0.73;
            }
            A::DeadNote => {
                self.shorten = self.shorten.min(0.12);
                self.velocity_gain *= 0.44;
            }
            A::GhostNote => self.velocity_gain *= 0.57,
            A::Staccato => self.shorten = self.shorten.min(0.50),
            A::Accent => self.velocity_gain *= 1.28,
            A::GraceNote { .. } => self.velocity_gain *= 0.76,
            A::LetRing => self.let_ring = true,
            A::Harmonic { .. } | A::HarmonicTechnique { .. } => {
                self.harmonic = true;
                self.velocity_gain *= 0.70;
            }
            A::SlideIn { direction } => self.effect(
                s,
                e,
                Effect::Ramp {
                    from: if *direction == crate::music::Direction::Up {
                        -200
                    } else {
                        200
                    },
                    to: 0,
                    duration: (end - start).div_ceil(3),
                },
            ),
            A::SlideOut { direction } => {
                let span = (end - start).div_ceil(3);
                self.effect(
                    (end - span) as f64,
                    e,
                    Effect::Ramp {
                        from: 0,
                        to: if *direction == crate::music::Direction::Up {
                            200
                        } else {
                            -200
                        },
                        duration: span,
                    },
                );
            }
            _ => {}
        }
    }

    pub fn span(&mut self, a: &SpanTechnique, start: f64, end: f64, onset: f64) {
        use SpanTechnique as S;
        match a {
            S::TremoloBar { curve, .. } => self.effect(start, end, Effect::Curve(curve.clone())),
            S::MeasuredVibrato(spec) => self.effect(start, end, Effect::Vibrato(*spec)),
            S::AmplitudeTremolo {
                period_ticks,
                depth_percent,
            } => self.effect(
                start,
                end,
                Effect::Amplitude {
                    period: *period_ticks,
                    depth: *depth_percent,
                },
            ),
            S::PalmMute if start <= onset => {
                self.shorten = self.shorten.min(0.50);
                self.velocity_gain *= 0.73;
            }
            S::TremoloPicking { subdivision_ticks } if start <= onset => {
                self.subdivision.get_or_insert(*subdivision_ticks);
            }
            S::LetRing if start <= onset => self.let_ring = true,
            _ => {}
        }
    }
}
