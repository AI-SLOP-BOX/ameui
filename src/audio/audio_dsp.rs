//! Real-time-safe audio DSP primitives: Biquad EQ, soft-clip limiter & equal-power panner (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

use std::f32::consts::{FRAC_PI_2, TAU};

fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiquadMode {
    LowPass,
    HighPass,
    Peaking { gain_db_milli: i16 },
}

/// Direct Form I biquad filter with RBJ audio EQ cookbook coefficients.
#[derive(Debug, Clone, Copy)]
pub struct BiquadFilter {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl BiquadFilter {
    pub fn design(mode: BiquadMode, sample_rate_hz: f32, cutoff_hz: f32, q: f32) -> Self {
        let sr = finite_or(sample_rate_hz, 48_000.0).max(8_000.0);
        let freq = finite_or(cutoff_hz, 1_000.0).clamp(20.0, sr * 0.45);
        let q = finite_or(q, 0.707).clamp(0.1, 20.0);
        let omega = TAU * freq / sr;
        let sin_w = omega.sin();
        let cos_w = omega.cos();
        let alpha = sin_w / (2.0 * q);

        let (b0, b1, b2, a0, a1, a2) = match mode {
            BiquadMode::LowPass => {
                let b1 = 1.0 - cos_w;
                let b0 = b1 * 0.5;
                (b0, b1, b0, 1.0 + alpha, -2.0 * cos_w, 1.0 - alpha)
            }
            BiquadMode::HighPass => {
                let b1 = -(1.0 + cos_w);
                let b0 = (1.0 + cos_w) * 0.5;
                (b0, b1, b0, 1.0 + alpha, -2.0 * cos_w, 1.0 - alpha)
            }
            BiquadMode::Peaking { gain_db_milli } => {
                let db = f32::from(gain_db_milli) / 1000.0;
                let a = 10.0_f32.powf(db / 40.0);
                (
                    1.0 + alpha * a,
                    -2.0 * cos_w,
                    1.0 - alpha * a,
                    1.0 + alpha / a,
                    -2.0 * cos_w,
                    1.0 - alpha / a,
                )
            }
        };

        let inv_a0 = if a0.is_finite() && a0.abs() > 1e-6 {
            1.0 / a0
        } else {
            1.0
        };
        Self {
            b0: b0 * inv_a0,
            b1: b1 * inv_a0,
            b2: b2 * inv_a0,
            a1: a1 * inv_a0,
            a2: a2 * inv_a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    pub fn process_sample(&mut self, input: f32) -> f32 {
        let x = finite_or(input, 0.0);
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = finite_or(y, 0.0);
        self.y1
    }

    /// Clears internal delay state (call on seek or audio-focus interruption).
    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.x2 = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
    }

    /// Filters a contiguous slice of samples in place.
    pub fn process_buffer(&mut self, samples: &mut [f32]) {
        for sample in samples {
            *sample = self.process_sample(*sample);
        }
    }
}

/// Equal-power stereo panner (`pan` in `[-1.0, 1.0]`).
pub fn equal_power_pan(mono: f32, pan: f32) -> [f32; 2] {
    let mono = finite_or(mono, 0.0);
    let p = (finite_or(pan, 0.0).clamp(-1.0, 1.0) + 1.0) * 0.5;
    let angle = p * FRAC_PI_2;
    [mono * angle.cos(), mono * angle.sin()]
}

/// Smooth tanh-based soft clipper keeping peaks within `[-ceiling, ceiling]`.
pub fn soft_clip(sample: f32, drive: f32, ceiling: f32) -> f32 {
    if !sample.is_finite() {
        return 0.0;
    }
    let ceil = finite_or(ceiling, 1.0).max(1e-4);
    let d = finite_or(drive, 1.0).max(0.01);
    ((sample * d) / ceil).tanh() * ceil
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_pass_attenuates_high_frequency_and_pan_preserves_power() {
        let mut lpf = BiquadFilter::design(BiquadMode::LowPass, 48_000.0, 400.0, 0.707);
        let mut high_energy = 0.0_f32;
        for i in 0..512 {
            let s = (TAU * 12_000.0 * (i as f32) / 48_000.0).sin();
            let out = lpf.process_sample(s);
            if i > 128 {
                high_energy += out * out;
            }
        }
        assert!(high_energy < 1.0);

        let [l, r] = equal_power_pan(1.0, 0.0);
        assert!((l * l + r * r - 1.0).abs() < 1e-4);
        assert!(soft_clip(10.0, 2.0, 0.95).abs() <= 0.95);
    }

    #[test]
    fn non_finite_dsp_parameters_stay_finite() {
        let mut f =
            BiquadFilter::design(BiquadMode::LowPass, f32::INFINITY, f32::NAN, f32::INFINITY);
        let y = f.process_sample(0.5);
        assert!(y.is_finite());

        let [l, r] = equal_power_pan(f32::NAN, f32::NAN);
        assert_eq!([l, r], [0.0, 0.0]);
        let [cl, cr] = equal_power_pan(1.0, f32::NAN);
        assert!((cl * cl + cr * cr - 1.0).abs() < 1e-4);

        assert!(soft_clip(0.5, f32::NAN, f32::INFINITY).is_finite());
        assert_eq!(soft_clip(f32::INFINITY, 2.0, 1.0), 0.0);
    }

    #[test]
    fn reset_clears_delay_line_and_process_buffer_runs_in_place() {
        let mut f = BiquadFilter::design(BiquadMode::LowPass, 48_000.0, 1_000.0, 0.707);
        let mut buf = [1.0, 0.5, -0.5, -1.0];
        f.process_buffer(&mut buf);
        assert!(buf.iter().all(|s| s.is_finite()));
        f.reset();
        assert_eq!(f.process_sample(0.0), 0.0);
    }
}
