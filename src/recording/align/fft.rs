//! A small Fourier transform for the magnitudes of real sound.
use std::f32::consts::TAU;

pub(super) struct Fft {
    window: Vec<f32>,
    turns: Vec<(f32, f32)>,
    order: Vec<u32>,
    buffer: Vec<(f32, f32)>,
}

impl Fft {
    /// `size` is a power of two, at least 2.
    pub fn new(size: usize) -> Self {
        assert!(size.is_power_of_two() && size >= 2);
        let angle = |i: usize| TAU * i as f32 / size as f32;
        let bits = size.trailing_zeros();
        Self {
            // Scaled so a full-scale sine has a magnitude near 1.
            window: (0..size)
                .map(|i| (1.0 - angle(i).cos()) * 2.0 / size as f32)
                .collect(),
            turns: (0..size / 2)
                .map(|i| (angle(i).cos(), -angle(i).sin()))
                .collect(),
            order: (0..size as u32)
                .map(|i| i.reverse_bits() >> (32 - bits))
                .collect(),
            buffer: vec![(0.0, 0.0); size],
        }
    }

    pub fn size(&self) -> usize {
        self.window.len()
    }

    /// Calls `visit` with the magnitude of each bin below half the sample rate.
    pub fn magnitudes(
        &mut self,
        samples: impl Iterator<Item = f32>,
        mut visit: impl FnMut(usize, f32),
    ) {
        for ((sample, window), at) in samples.zip(&self.window).zip(&self.order) {
            self.buffer[*at as usize] = (sample * window, 0.0);
        }
        let size = self.size();
        let mut half = 1;
        while half < size {
            let stride = size / (2 * half);
            for block in self.buffer.chunks_exact_mut(2 * half) {
                let (low, high) = block.split_at_mut(half);
                let turns = self.turns.iter().step_by(stride);
                for ((a, b), (cos, sin)) in low.iter_mut().zip(high).zip(turns) {
                    let turned = (b.0 * cos - b.1 * sin, b.0 * sin + b.1 * cos);
                    *b = (a.0 - turned.0, a.1 - turned.1);
                    *a = (a.0 + turned.0, a.1 + turned.1);
                }
            }
            half *= 2;
        }
        for (bin, (re, im)) in self.buffer[..size / 2].iter().enumerate() {
            visit(bin, re.hypot(*im));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sine_appears_in_its_own_bin() {
        let mut fft = Fft::new(256);
        let wave = (0..256).map(|i| (TAU * 20.0 * i as f32 / 256.0).sin());
        let mut found = vec![0.0; 128];
        fft.magnitudes(wave, |bin, value| found[bin] = value);
        assert!((found[20] - 1.0).abs() < 1e-3, "{}", found[20]);
        assert!(found[..18].iter().chain(&found[23..]).all(|v| *v < 1e-3));
    }
}
