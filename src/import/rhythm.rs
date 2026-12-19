//! Exact measure-local conversion and conservative source tuplet grouping.
use guitarpro::io::gpif as gp;
use guitarpro::model::legacy::key_signature::Duration;

use super::{ImportError, Report, WarningKind, malformed};
use crate::music::{
    Event, EventKind, TICKS_PER_QUARTER, Track, Tuplet, TupletMember, TupletRatio, WrittenValue,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Time {
    num: i128,
    pub(super) den: i128,
}

impl Time {
    pub(super) const ZERO: Self = Self { num: 0, den: 1 };

    pub(super) fn new(num: i128, den: i128) -> Self {
        let mut a = num;
        let mut b = den;
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Self {
            num: num / a,
            den: den / a,
        }
    }

    pub(super) fn add(self, other: Self) -> Result<Self, ImportError> {
        let invalid = || malformed("Rhythm arithmetic overflow");
        let gcd = self.den / Self::new(self.den, other.den).num;
        let scale = other.den / gcd;
        let den = self.den.checked_mul(scale).ok_or_else(invalid)?;
        let num = self
            .num
            .checked_mul(scale)
            .and_then(|a| {
                other
                    .num
                    .checked_mul(self.den / gcd)
                    .and_then(|b| a.checked_add(b))
            })
            .ok_or_else(invalid)?;
        Ok(Self::new(num, den))
    }

    pub(super) fn ticks(self) -> u32 {
        let round = self.num % self.den >= self.den / 2 + self.den % 2;
        (self.num / self.den + i128::from(round))
            .try_into()
            .unwrap_or(u32::MAX)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct SourceRhythm {
    pub value: WrittenValue,
    pub ratio: TupletRatio,
}

impl SourceRhythm {
    pub(super) fn gpif(source: &gp::Rhythm) -> Result<Self, ImportError> {
        let power = match source.note_value.as_str() {
            "Long" => -2,
            "DoubleWhole" | "Breve" => -1,
            "Whole" => 0,
            "Half" => 1,
            "Quarter" => 2,
            "Eighth" => 3,
            "16th" => 4,
            "32nd" => 5,
            "64th" => 6,
            "128th" => 7,
            "256th" => 8,
            _ => {
                return Err(malformed(format!(
                    "unknown GPIF note value {}",
                    source.note_value
                )));
            }
        };
        let dots = source
            .augmentation_dot
            .as_ref()
            .map_or(0, |dots| dots.count);
        let (actual, normal) = source
            .primary_tuplet
            .as_ref()
            .map_or((1, 1), |t| (t.num, t.den));
        Self::checked(power, i64::from(dots), i64::from(actual), i64::from(normal))
    }

    pub(super) fn legacy(source: &Duration) -> Result<Self, ImportError> {
        if !source.value.is_power_of_two() {
            return Err(malformed("invalid legacy rhythmic duration"));
        }
        Self::checked(
            source.value.trailing_zeros() as i8,
            if source.double_dotted {
                2
            } else {
                i64::from(source.dotted)
            },
            i64::from(source.tuplet_enters),
            i64::from(source.tuplet_times),
        )
    }

    pub(super) fn checked(
        power: i8,
        dots: i64,
        actual: i64,
        normal: i64,
    ) -> Result<Self, ImportError> {
        if !(-2..=8).contains(&power)
            || !(0..=3).contains(&dots)
            || !(1..=64).contains(&actual)
            || !(1..=64).contains(&normal)
        {
            return Err(malformed(
                "invalid rhythmic value, augmentation or tuplet ratio",
            ));
        }
        Ok(Self {
            value: WrittenValue {
                power,
                dots: dots as u8,
            },
            ratio: TupletRatio {
                actual: actual as u8,
                normal: normal as u8,
            },
        })
    }

    pub(super) fn time(self) -> Time {
        Time::new(
            i128::from(self.value.units().unwrap())
                * i128::from(self.ratio.normal)
                * i128::from(TICKS_PER_QUARTER * 4),
            2048 * i128::from(self.ratio.actual),
        )
    }
}

#[derive(Default)]
pub(super) struct Groups {
    pending: Option<Tuplet>,
    units: u32,
    min_base: u32,
    uniform: bool,
}

impl Groups {
    pub(super) fn visit(
        &mut self,
        track: &mut Track,
        event: &Event,
        written_offset: u32,
        written_duration: u32,
        rhythm: SourceRhythm,
        report: &mut Report,
    ) {
        let ratio = rhythm.ratio;
        let contiguous = self.pending.as_ref().is_some_and(|group| {
            group.measure == event.measure
                && group.voice == event.voice
                && group.ratio == ratio
                && group.bounds().is_some_and(|(_, end)| end == written_offset)
        });
        if !contiguous {
            self.finish(track, report);
        }
        if ratio.actual == ratio.normal {
            return;
        }
        let group = self.pending.get_or_insert_with(|| {
            self.units = 0;
            self.min_base = u32::MAX;
            self.uniform = true;
            Tuplet {
                measure: event.measure,
                voice: event.voice,
                ratio,
                members: Vec::new(),
            }
        });
        self.units += rhythm.value.units().unwrap();
        self.min_base = self.min_base.min(1 << (11 - rhythm.value.power));
        self.uniform &= group
            .members
            .first()
            .is_none_or(|first| first.value == rhythm.value);
        group.members.push(TupletMember {
            note: match &event.kind {
                EventKind::Rest => None,
                EventKind::Chord(notes) => notes.first().map(|note| note.id),
            },
            offset: written_offset,
            duration: written_duration,
            value: rhythm.value,
        });
        let count = group.members.len();
        if count >= 2
            && ((self.uniform && count == usize::from(ratio.actual))
                || (!self.uniform && self.units == self.min_base * u32::from(ratio.actual)))
        {
            track.tuplets.push(self.pending.take().unwrap());
        } else if count >= 64 {
            self.finish(track, report);
        }
    }

    pub(super) fn finish(&mut self, track: &Track, report: &mut Report) {
        if let Some(group) = self.pending.take() {
            report.warn_at(WarningKind::Timing, "Incomplete or ambiguous tuplet grouping. Rounded timing is retained without a bracket.", || {
                format!("{} · M{} V{} · {}:{}", track.name, group.measure + 1, group.voice + 1, group.ratio.actual, group.ratio.normal)
            });
        }
    }
}
