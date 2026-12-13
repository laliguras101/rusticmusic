//! Spectrum analysis for the visualizer.
//!
//! We keep an FFT plan and scratch buffers alive between frames: an FFT of
//! 2048 samples is cheap, but allocating per frame would be wasteful and can
//! make the UI stutter.

use std::sync::Arc;

use rustfft::{Fft, FftPlanner, num_complex::Complex};

pub const FFT_SIZE: usize = 2048;

pub struct Spectrum {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    buffer: Vec<Complex<f32>>,
    magnitudes: Vec<f32>,
    /// Smoothed bar heights in 0.0..=1.0.
    bars: Vec<f32>,
    last_sample_rate: u32,
}

impl Spectrum {
    pub fn new(bar_count: usize) -> Self {
        let mut planner = FftPlanner::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let window = (0..FFT_SIZE)
            .map(|i| {
                let x = std::f32::consts::PI * 2.0 * i as f32 / (FFT_SIZE - 1) as f32;
                0.5 * (1.0 - x.cos())
            })
            .collect();
        Self {
            fft,
            window,
            buffer: vec![Complex::default(); FFT_SIZE],
            magnitudes: vec![0.0; FFT_SIZE / 2],
            bars: vec![0.0; bar_count.max(1)],
            last_sample_rate: 0,
        }
    }

    pub fn bars(&self) -> &[f32] {
        &self.bars
    }

    pub fn bar_count(&self) -> usize {
        self.bars.len()
    }

    /// Folds down to the last FFT_SIZE mono samples and updates the bars.
    ///
    /// `samples` is played-back audio (interleaved), which is why channels are
    /// averaged first.
    pub fn update(&mut self, samples: &[f32], sample_rate: u32, channels: usize) {
        let channels = channels.max(1);
        let frames = samples.len() / channels;

        // Zero-pad at the front when there is not enough audio yet.
        let used = frames.min(FFT_SIZE);
        let offset = FFT_SIZE - used;
        self.buffer.fill(Complex::default());
        for i in 0..used {
            let frame = &samples[i * channels..(i + 1) * channels];
            let mono = frame.iter().sum::<f32>() / channels as f32;
            let w = self.window[offset + i];
            self.buffer[offset + i] = Complex::new(mono * w, 0.0);
        }

        self.fft.process(&mut self.buffer);

        let scale = 2.0 / FFT_SIZE as f32;
        for (i, magnitude) in self.magnitudes.iter_mut().enumerate() {
            let c = self.buffer[i];
            *magnitude = (c.re * c.re + c.im * c.im).sqrt() * scale;
        }

        // Rebuild the frequency bands when the sample rate changes.
        let nyquist = sample_rate as f32 / 2.0;
        let low = 40.0f32.min(nyquist * 0.01);
        let high = 16_000.0f32.min(nyquist * 0.95);
        if sample_rate != self.last_sample_rate {
            self.last_sample_rate = sample_rate;
            self.bars.fill(0.0);
        }

        let bands = self.bars.len();
        let log_low = low.max(1.0).ln();
        let log_high = high.max(low * 1.1).ln();
        let bin_hz = sample_rate as f32 / FFT_SIZE as f32;

        for (band, bar) in self.bars.iter_mut().enumerate() {
            let t0 = band as f32 / bands as f32;
            let t1 = (band + 1) as f32 / bands as f32;
            let f0 = (log_low + (log_high - log_low) * t0).exp();
            let f1 = (log_low + (log_high - log_low) * t1).exp();
            let b0 = ((f0 / bin_hz).floor() as usize).clamp(1, self.magnitudes.len() - 1);
            let b1 = ((f1 / bin_hz).ceil() as usize).clamp(b0 + 1, self.magnitudes.len());

            // Peak inside the band keeps narrow tones visible.
            let peak = self.magnitudes[b0..b1]
                .iter()
                .copied()
                .fold(0.0f32, f32::max);

            let db = 20.0 * (peak.max(1e-9)).log10();
            let target = ((db + 66.0) / 66.0).clamp(0.0, 1.0).powf(1.35);

            // Fast attack, slow release: the classic VU behaviour.
            if target > *bar {
                *bar += (target - *bar) * 0.65;
            } else {
                *bar *= 0.86;
            }
        }
    }

    /// Fades the bars out, used while paused or stopped.
    pub fn decay(&mut self) {
        for bar in &mut self.bars {
            *bar *= 0.85;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;

    fn sine(freq: f32, rate: u32, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|i| (TAU * freq * i as f32 / rate as f32).sin() * 0.8)
            .collect()
    }

    #[test]
    fn silence_decays_to_nothing() {
        let mut spectrum = Spectrum::new(32);
        for _ in 0..60 {
            spectrum.update(&vec![0.0; 4096], 44_100, 2);
        }
        assert!(spectrum.bars().iter().all(|b| *b < 0.001));
    }

    #[test]
    fn a_tone_raises_a_band() {
        let mut spectrum = Spectrum::new(32);
        let samples = sine(1000.0, 44_100, 4096);
        for _ in 0..20 {
            spectrum.update(&samples, 44_100, 1);
        }
        assert!(
            spectrum.bars().iter().any(|b| *b > 0.4),
            "expected a visible bar, got {:?}",
            spectrum.bars()
        );
    }

    #[test]
    fn mono_downmix_works_and_respects_bar_count() {
        let mut spectrum = Spectrum::new(16);
        let stereo: Vec<f32> = sine(440.0, 48_000, 2000)
            .into_iter()
            .flat_map(|s| [s, s])
            .collect();
        spectrum.update(&stereo, 48_000, 2);
        assert_eq!(spectrum.bars().len(), 16);
    }
}
