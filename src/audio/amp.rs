//! A small guitar amplifier and speaker for the raw electric guitar recordings.
//!
//! Work happens on the audio callback, so nothing here allocates after [`Amp::new`].
use std::f32::consts::PI;

use super::bank::Preset;

const FRONT: usize = 2;
const BETWEEN: usize = 2;
const REAR: usize = 10;
/// Inputs below this are silence. The amplifier rests after a full reflection buffer of them.
const FLOOR: f32 = 1e-6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Clean,
    Overdrive,
    Distortion,
}

impl Tone {
    /// The General MIDI electric guitars that play through the amplifier.
    pub fn for_preset(preset: Preset) -> Option<Self> {
        match (preset.bank, preset.program) {
            (0, 27 | 28) => Some(Self::Clean),
            (0, 29) => Some(Self::Overdrive),
            (0, 30) => Some(Self::Distortion),
            _ => None,
        }
    }
}

/// A second-order filter. The default passes the signal through unchanged.
#[derive(Clone, Copy)]
struct Filter {
    b: [f32; 3],
    a: [f32; 2],
    state: [f32; 2],
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            b: [1.0, 0.0, 0.0],
            a: [0.0; 2],
            state: [0.0; 2],
        }
    }
}

impl Filter {
    fn new(b: [f32; 3], a: [f32; 3]) -> Self {
        Self {
            b: b.map(|value| value / a[0]),
            a: [a[1] / a[0], a[2] / a[0]],
            state: [0.0; 2],
        }
    }

    fn angle(hertz: f32, q: f32, rate: f32) -> (f32, f32) {
        // Low device rates cannot hold the highest corners.
        let w = 2.0 * PI * hertz.min(rate * 0.45) / rate;
        (w.cos(), w.sin() / (2.0 * q))
    }

    fn low_pass(hertz: f32, q: f32, rate: f32) -> Self {
        let (c, s) = Self::angle(hertz, q, rate);
        let side = (1.0 - c) / 2.0;
        Self::new([side, 1.0 - c, side], [1.0 + s, -2.0 * c, 1.0 - s])
    }

    fn high_pass(hertz: f32, q: f32, rate: f32) -> Self {
        let (c, s) = Self::angle(hertz, q, rate);
        let side = (1.0 + c) / 2.0;
        Self::new([side, -1.0 - c, side], [1.0 + s, -2.0 * c, 1.0 - s])
    }

    fn peak(hertz: f32, q: f32, decibels: f32, rate: f32) -> Self {
        let (c, s) = Self::angle(hertz, q, rate);
        let a = 10_f32.powf(decibels / 40.0);
        Self::new(
            [1.0 + s * a, -2.0 * c, 1.0 - s * a],
            [1.0 + s / a, -2.0 * c, 1.0 - s / a],
        )
    }

    fn shelf(hertz: f32, decibels: f32, high: bool, rate: f32) -> Self {
        let (c, s) = Self::angle(hertz, std::f32::consts::FRAC_1_SQRT_2, rate);
        let a = 10_f32.powf(decibels / 40.0);
        let slope = 2.0 * a.sqrt() * s;
        let side = if high { -1.0 } else { 1.0 };
        let (sum, difference) = (a + 1.0, a - 1.0);
        let tilt = side * difference * c;
        Self::new(
            [
                a * (sum - tilt + slope),
                side * 2.0 * a * (difference - side * sum * c),
                a * (sum - tilt - slope),
            ],
            [
                sum + tilt + slope,
                -side * 2.0 * (difference + side * sum * c),
                sum + tilt - slope,
            ],
        )
    }

    #[inline]
    fn run(&mut self, input: f32) -> f32 {
        let output = self.b[0] * input + self.state[0];
        self.state[0] = self.b[1] * input - self.a[0] * output + self.state[1];
        self.state[1] = self.b[2] * input - self.a[1] * output;
        output
    }
}

fn chain<const N: usize>(filters: &[Filter]) -> [Filter; N] {
    std::array::from_fn(|i| filters.get(i).copied().unwrap_or_default())
}

pub struct Amp {
    rate: f32,
    oversample: usize,
    front: [Filter; FRONT],
    between: [Filter; BETWEEN],
    rise: [Filter; 2],
    fall: [Filter; 2],
    rear: [Filter; REAR],
    drive: [f32; 2],
    bias: f32,
    level: f32,
    room: Box<[f32]>,
    at: usize,
    wet: f32,
    quiet: usize,
}

impl Amp {
    pub fn new(tone: Tone, rate: u32) -> Self {
        // Room for the longest reflection at any supported rate.
        let room = (rate as usize / 10).next_power_of_two();
        let mut amp = Self {
            rate: rate as f32,
            oversample: if rate >= 88_200 { 2 } else { 4 },
            front: [Filter::default(); FRONT],
            between: [Filter::default(); BETWEEN],
            rise: [Filter::default(); 2],
            fall: [Filter::default(); 2],
            rear: [Filter::default(); REAR],
            drive: [1.0; 2],
            bias: 0.0,
            level: 1.0,
            room: vec![0.0; room].into_boxed_slice(),
            at: 0,
            wet: 0.0,
            quiet: room,
        };
        amp.set_tone(tone);
        amp
    }

    /// Voices the amplifier. This only does arithmetic, so the callback may call it.
    pub fn set_tone(&mut self, tone: Tone) {
        let r = self.rate;
        let o = r * self.oversample as f32;
        let (speaker_top, body): (f32, [Filter; 2]);
        match tone {
            Tone::Clean => {
                self.front = chain(&[
                    Filter::high_pass(60.0, 0.7, r),
                    Filter::shelf(1800.0, 4.0, true, r),
                ]);
                self.between = chain(&[]);
                self.drive = [1.3, 0.9];
                self.bias = 0.25;
                body = [
                    Filter::shelf(180.0, 1.0, false, r),
                    Filter::peak(550.0, 0.7, -3.0, r),
                ];
                speaker_top = 6200.0;
                self.wet = 0.16;
                self.level = 1.0;
            }
            Tone::Overdrive => {
                self.front = chain(&[
                    Filter::high_pass(110.0, 0.7, r),
                    Filter::peak(750.0, 0.6, 5.0, r),
                ]);
                self.between = chain(&[
                    Filter::high_pass(90.0, 0.7, o),
                    Filter::low_pass(7000.0, 0.7, o),
                ]);
                self.drive = [11.0, 1.7];
                self.bias = 0.30;
                body = [
                    Filter::shelf(170.0, 5.0, false, r),
                    Filter::peak(500.0, 0.8, -1.5, r),
                ];
                speaker_top = 6200.0;
                self.wet = 0.11;
                self.level = 0.0957;
            }
            Tone::Distortion => {
                self.front = chain(&[
                    Filter::high_pass(150.0, 0.8, r),
                    Filter::peak(900.0, 0.6, 7.0, r),
                ]);
                self.between = chain(&[
                    Filter::high_pass(120.0, 0.7, o),
                    Filter::low_pass(6000.0, 0.7, o),
                ]);
                self.drive = [48.0, 2.6];
                self.bias = 0.22;
                body = [
                    Filter::shelf(170.0, 7.0, false, r),
                    Filter::peak(480.0, 0.8, -3.0, r),
                ];
                speaker_top = 5000.0;
                self.wet = 0.08;
                self.level = 0.0555;
            }
        }
        // A closed-back cabinet: low resonance, less boxiness, presence, then a steep roll-off.
        self.rear = chain(&[
            Filter::high_pass(20.0, 0.7, r),
            body[0],
            body[1],
            Filter::high_pass(75.0, 0.8, r),
            Filter::peak(115.0, 1.2, 3.5, r),
            Filter::peak(420.0, 0.9, -3.5, r),
            Filter::peak(2600.0, 1.3, 4.5, r),
            Filter::peak(3700.0, 2.5, -2.0, r),
            Filter::low_pass(speaker_top, 0.75, r),
            Filter::low_pass(speaker_top * 1.12, 1.1, r),
        ]);
        let guard = [
            Filter::low_pass(19_000.0, 0.541, o),
            Filter::low_pass(19_000.0, 1.307, o),
        ];
        self.rise = guard;
        self.fall = guard;
        self.reset();
    }

    pub fn reset(&mut self) {
        for filter in self
            .front
            .iter_mut()
            .chain(&mut self.between)
            .chain(&mut self.rise)
            .chain(&mut self.fall)
            .chain(&mut self.rear)
        {
            filter.state = [0.0; 2];
        }
        self.room.fill(0.0);
        self.quiet = self.room.len();
    }

    /// True once every reflection has died away. Resting costs nothing and avoids denormal math.
    pub fn resting(&self) -> bool {
        self.quiet >= self.room.len()
    }

    /// Turns the raw signal in `left` and `right` into the amplified stereo signal.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (left, right) in left.iter_mut().zip(right) {
            let input = (*left + *right) * 0.5;
            if input.abs() > FLOOR {
                self.quiet = 0;
            } else if self.resting() {
                (*left, *right) = (0.0, 0.0);
                continue;
            } else {
                self.quiet += 1;
                if self.resting() {
                    self.reset();
                }
            }
            (*left, *right) = self.sample(input);
        }
    }

    #[inline]
    fn sample(&mut self, input: f32) -> (f32, f32) {
        let mut x = input;
        for filter in &mut self.front {
            x = filter.run(x);
        }
        let center = self.bias.tanh();
        let mut y = 0.0;
        // Distortion creates high harmonics. Oversampling keeps them from folding back as noise.
        for i in 0..self.oversample {
            let mut s = if i == 0 {
                x * self.oversample as f32
            } else {
                0.0
            };
            for filter in &mut self.rise {
                s = filter.run(s);
            }
            s = (s * self.drive[0] + self.bias).tanh() - center;
            for filter in &mut self.between {
                s = filter.run(s);
            }
            s *= self.drive[1];
            s /= (1.0 + s.abs().powi(3)).cbrt();
            for filter in &mut self.fall {
                s = filter.run(s);
            }
            y = s;
        }
        for filter in &mut self.rear {
            y = filter.run(y);
        }
        y *= self.level;
        // A few early reflections that differ on each side.
        self.room[self.at] = y;
        let mask = self.room.len() - 1;
        let tap = |ms: f32| {
            self.room[(self.at + self.room.len() - (ms * self.rate / 1000.0) as usize) & mask]
        };
        let l = tap(11.3) * 0.8 - tap(23.9) * 0.6 + tap(41.7) * 0.4 + tap(67.1) * 0.25;
        let r = tap(14.9) * 0.8 + tap(29.3) * 0.6 - tap(47.9) * 0.4 + tap(73.7) * 0.25;
        self.at = (self.at + 1) & mask;
        (y + l * self.wet, y + r * self.wet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(amp: &mut Amp, rate: u32, hertz: f32, level: f32, frames: usize) -> Vec<f32> {
        let mut left: Vec<f32> = (0..frames)
            .map(|i| (2.0 * PI * hertz * i as f32 / rate as f32).sin() * level)
            .collect();
        let mut right = left.clone();
        amp.process(&mut left, &mut right);
        assert!(left.iter().chain(&right).all(|x| x.is_finite()));
        left
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn every_tone_is_stable_and_bounded_at_supported_rates() {
        for tone in [Tone::Clean, Tone::Overdrive, Tone::Distortion] {
            for rate in [8_000, 16_000, 44_100, 48_000, 96_000, 192_000] {
                let mut amp = Amp::new(tone, rate);
                let out = play(&mut amp, rate, 110.0, 1.0, rate as usize / 2);
                assert!(rms(&out) > 0.001, "{tone:?} at {rate}");
                assert!(out.iter().all(|x| x.abs() < 6.0), "{tone:?} at {rate}");
            }
        }
    }

    #[test]
    fn silence_rests_after_the_last_reflection() {
        let mut amp = Amp::new(Tone::Distortion, 48_000);
        assert!(amp.resting());
        play(&mut amp, 48_000, 220.0, 0.3, 4_800);
        assert!(!amp.resting());
        let tail = play(&mut amp, 48_000, 0.0, 0.0, 48_000);
        assert!(amp.resting());
        assert_eq!(tail[47_999], 0.0);
    }

    #[test]
    fn gain_evens_out_loud_and_quiet_playing() {
        let range = |tone| {
            let loud = rms(&play(
                &mut Amp::new(tone, 48_000),
                48_000,
                196.0,
                0.5,
                24_000,
            ));
            let soft = rms(&play(
                &mut Amp::new(tone, 48_000),
                48_000,
                196.0,
                0.05,
                24_000,
            ));
            loud / soft
        };
        assert!(range(Tone::Clean) > range(Tone::Overdrive));
        assert!(range(Tone::Overdrive) > range(Tone::Distortion));
    }
}
