//! Multi-resolution audio waveform mipmap & log-band spectrum analyzer (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

use std::f32::consts::TAU;

/// Single downsampled peak bucket storing min, max, and RMS amplitude.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PeakSample {
    pub min: f32,
    pub max: f32,
    pub rms: f32,
}

/// Geometry bar for rendering a waveform column.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaveformBar {
    pub x: f32,
    pub top_y: f32,
    pub bottom_y: f32,
    pub rms: f32,
}

/// Multi-resolution peak pyramid (`block_size` = 64, 256, 1024, 4096 samples) for O(1) zoom rendering.
#[derive(Debug, Clone)]
pub struct WaveformPeakMipmap {
    pub sample_count: usize,
    raw_samples: Vec<f32>,
    levels: Vec<(usize, Vec<PeakSample>)>,
}

impl WaveformPeakMipmap {
    pub fn from_mono_samples(samples: &[f32]) -> Self {
        let mut levels = Vec::new();
        for block in [64_usize, 256, 1024, 4096] {
            if samples.len() < block && !levels.is_empty() {
                break;
            }
            let mut peaks = Vec::with_capacity(samples.len().div_ceil(block));
            for chunk in samples.chunks(block) {
                let mut min = f32::INFINITY;
                let mut max = f32::NEG_INFINITY;
                let mut sum_sq = 0.0_f32;
                for &s in chunk {
                    let v = if s.is_finite() { s } else { 0.0 };
                    min = min.min(v);
                    max = max.max(v);
                    sum_sq += v * v;
                }
                let rms = (sum_sq / (chunk.len().max(1) as f32)).sqrt();
                peaks.push(PeakSample { min, max, rms });
            }
            levels.push((block, peaks));
        }
        let raw_samples = samples
            .iter()
            .map(|&s| if s.is_finite() { s } else { 0.0 })
            .collect();
        Self {
            sample_count: samples.len(),
            raw_samples,
            levels,
        }
    }

    /// Returns `true` when no samples are indexed.
    pub fn is_empty(&self) -> bool {
        self.sample_count == 0
    }

    /// Number of mipmap resolution levels stored.
    pub fn level_count(&self) -> usize {
        self.levels.len()
    }

    /// Generates `pixel_width` waveform bars for `[start_sample..end_sample]` inside `[0..height]`.
    pub fn build_bars(
        &self,
        start_sample: usize,
        end_sample: usize,
        pixel_width: usize,
        height: f32,
    ) -> Vec<WaveformBar> {
        if pixel_width == 0
            || !height.is_finite()
            || height <= 0.0
            || self.sample_count == 0
            || start_sample >= end_sample
        {
            return Vec::new();
        }
        let end = end_sample.min(self.sample_count);
        let span = end.saturating_sub(start_sample);
        if span == 0 {
            return Vec::new();
        }
        let samples_per_px = (span as f32) / (pixel_width as f32);

        // Pick finest mip level whose block size <= samples_per_px (or finest available).
        let (block_size, peaks) = self
            .levels
            .iter()
            .rev()
            .find(|(b, _)| (*b as f32) <= samples_per_px)
            .or_else(|| self.levels.first())
            .map(|(b, p)| (*b, p.as_slice()))
            .unwrap_or((1, &[]));
        if peaks.is_empty() {
            return Vec::new();
        }

        let mid_y = height * 0.5;
        let mut bars = Vec::with_capacity(pixel_width);
        for px in 0..pixel_width {
            let s0 = start_sample.saturating_add(((px as f32) * samples_per_px) as usize);
            let s1 = start_sample
                .saturating_add((((px + 1) as f32) * samples_per_px).ceil() as usize)
                .max(s0.saturating_add(1));
            let mut min = 1.0_f32;
            let mut max = -1.0_f32;
            let mut rms_max = 0.0_f32;
            if samples_per_px < (block_size as f32) {
                let r0 = s0.min(self.raw_samples.len());
                let r1 = s1.min(self.raw_samples.len()).max(r0);
                if r0 < r1 {
                    min = f32::INFINITY;
                    max = f32::NEG_INFINITY;
                    let mut sum_sq = 0.0_f32;
                    for &v in &self.raw_samples[r0..r1] {
                        min = min.min(v);
                        max = max.max(v);
                        sum_sq += v * v;
                    }
                    rms_max = (sum_sq / ((r1 - r0) as f32)).sqrt();
                } else {
                    min = 0.0;
                    max = 0.0;
                }
            } else {
                let b0 = (s0 / block_size).min(peaks.len() - 1);
                let b1 = (s1.div_ceil(block_size)).clamp(b0 + 1, peaks.len());
                for p in &peaks[b0..b1] {
                    min = min.min(p.min);
                    max = max.max(p.max);
                    rms_max = rms_max.max(p.rms);
                }
            }
            let top_y = (mid_y - max.clamp(-1.0, 1.0) * mid_y).clamp(0.0, height);
            let bottom_y = (mid_y - min.clamp(-1.0, 1.0) * mid_y).clamp(0.0, height);
            bars.push(WaveformBar {
                x: px as f32,
                top_y: top_y.min(bottom_y),
                bottom_y: bottom_y.max(top_y),
                rms: rms_max.clamp(0.0, 1.0),
            });
        }
        bars
    }
}

/// Log-frequency spectrum analyzer with Hann windowing and temporal smoothing.
#[derive(Debug, Clone)]
pub struct SpectrumAnalyzer {
    pub num_bands: usize,
    pub db_floor: f32,
    pub db_ceil: f32,
    pub attack: f32,
    pub release: f32,
    bands: Vec<f32>,
}

impl SpectrumAnalyzer {
    pub fn new(num_bands: usize) -> Self {
        let n = num_bands.max(4);
        Self {
            num_bands: n,
            db_floor: -72.0,
            db_ceil: 0.0,
            attack: 0.65,
            release: 0.2,
            bands: vec![0.0; n],
        }
    }

    pub fn bands(&self) -> &[f32] {
        &self.bands
    }

    /// Clears all smoothed spectrum band levels to zero (e.g. on pause/seek).
    pub fn reset(&mut self) {
        self.bands.fill(0.0);
    }

    /// Returns `(band_index, level)` for the loudest current band, if any.
    pub fn peak_band(&self) -> Option<(usize, f32)> {
        self.bands
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, v)| v.is_finite())
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Analyzes a short PCM window (e.g. 256..1024 samples) and updates smoothed band levels `[0.0, 1.0]`.
    pub fn process_frame(&mut self, samples: &[f32], sample_rate_hz: f32) -> &[f32] {
        let target_bands = self.num_bands.max(1);
        if self.bands.len() != target_bands {
            self.bands.resize(target_bands, 0.0);
        }
        let db_span = self.db_ceil - self.db_floor;
        if samples.len() < 8
            || !sample_rate_hz.is_finite()
            || sample_rate_hz <= 0.0
            || !self.db_floor.is_finite()
            || !db_span.is_finite()
            || db_span <= 0.0
        {
            return &self.bands;
        }
        let n = samples.len();
        let min_freq = 40.0_f32;
        let max_freq = (sample_rate_hz * 0.45).max(min_freq * 2.0);
        let log_min = min_freq.ln();
        let log_max = max_freq.ln();

        for band in 0..self.num_bands {
            let t = (band as f32 + 0.5) / (self.num_bands as f32);
            let freq = (log_min + t * (log_max - log_min)).exp();
            let omega = TAU * freq / sample_rate_hz;

            let mut re = 0.0_f32;
            let mut im = 0.0_f32;
            for (i, &s) in samples.iter().enumerate() {
                let v = if s.is_finite() { s } else { 0.0 };
                let hann = 0.5 * (1.0 - (TAU * (i as f32) / ((n - 1) as f32)).cos());
                let w = v * hann;
                let phase = omega * (i as f32);
                re += w * phase.cos();
                im -= w * phase.sin();
            }
            let mag = (re * re + im * im).sqrt() / (n as f32 * 0.25);
            let db = 20.0 * mag.max(1e-7).log10();
            let norm = ((db - self.db_floor) / db_span).clamp(0.0, 1.0);

            let prev = if self.bands[band].is_finite() {
                self.bands[band]
            } else {
                0.0
            };
            let raw_coeff = if norm > prev {
                self.attack
            } else {
                self.release
            };
            let coeff = if raw_coeff.is_finite() {
                raw_coeff.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let next = prev + (norm - prev) * coeff;
            self.bands[band] = if next.is_finite() {
                next.clamp(0.0, 1.0)
            } else {
                0.0
            };
        }
        &self.bands
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waveform_mipmap_and_spectrum_detect_signal() {
        let mut samples = vec![0.0_f32; 4096];
        for (i, s) in samples.iter_mut().enumerate() {
            *s = (TAU * 440.0 * (i as f32) / 48_000.0).sin() * 0.8;
        }
        let mip = WaveformPeakMipmap::from_mono_samples(&samples);
        let bars = mip.build_bars(0, 4096, 64, 100.0);
        assert_eq!(bars.len(), 64);
        assert!(bars[0].bottom_y - bars[0].top_y > 50.0);

        let mut spec = SpectrumAnalyzer::new(16);
        let bands = spec.process_frame(&samples[..512], 48_000.0);
        assert_eq!(bands.len(), 16);
        assert!(bands.iter().copied().fold(0.0_f32, f32::max) > 0.3);
    }

    #[test]
    fn non_finite_inputs_do_not_poison_waveform_or_spectrum() {
        let samples = vec![0.5_f32; 128];
        let mip = WaveformPeakMipmap::from_mono_samples(&samples);
        assert!(mip.build_bars(0, 128, 16, f32::NAN).is_empty());
        assert!(mip.build_bars(0, 128, 16, f32::INFINITY).is_empty());

        let mut spec = SpectrumAnalyzer::new(8);
        spec.attack = f32::NAN;
        assert!(
            spec.process_frame(&samples, f32::NAN)
                .iter()
                .all(|v| v.is_finite())
        );
        assert!(
            spec.process_frame(&samples, f32::INFINITY)
                .iter()
                .all(|v| v.is_finite())
        );
        spec.db_ceil = spec.db_floor;
        assert!(
            spec.process_frame(&samples, 48_000.0)
                .iter()
                .all(|v| v.is_finite())
        );
        spec.db_ceil = 0.0;
        assert!(
            spec.process_frame(&samples, 48_000.0)
                .iter()
                .all(|v| v.is_finite())
        );
    }

    #[test]
    fn reset_and_peak_band_reflect_smoothed_energy() {
        let mut spec = SpectrumAnalyzer::new(8);
        let samples: Vec<f32> = (0..256)
            .map(|i| (TAU * 1_000.0 * (i as f32) / 48_000.0).sin() * 0.8)
            .collect();
        spec.process_frame(&samples, 48_000.0);
        let (_, peak) = spec.peak_band().unwrap();
        assert!(peak > 0.0);
        spec.reset();
        assert_eq!(spec.peak_band().map(|(_, v)| v), Some(0.0));
        assert!(WaveformPeakMipmap::from_mono_samples(&[]).is_empty());
    }
}

#[cfg(test)]
mod num_bands_resize_tests {
    use super::*;

    #[test]
    fn resizing_public_num_bands_keeps_buffer_consistent() {
        let mut a = SpectrumAnalyzer::new(4);
        a.num_bands = 8;
        assert_eq!(a.process_frame(&[0.0; 8], 48_000.0).len(), 8);
        a.num_bands = 4;
        assert_eq!(a.process_frame(&[0.0; 8], 48_000.0).len(), 4);
    }
}

/// Bounded ring-buffer telemetry queue for pushing audio peak/spectrum snapshots
/// from an audio producer to a UI consumer with overrun/underrun counters.
#[derive(Debug, Clone)]
pub struct TelemetryRingBuffer<T: Copy> {
    buf: Vec<Option<T>>,
    read_idx: usize,
    write_idx: usize,
    len: usize,
    overruns: u64,
    underruns: u64,
}

impl<T: Copy> TelemetryRingBuffer<T> {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buf: vec![None; capacity.max(1)],
            read_idx: 0,
            write_idx: 0,
            len: 0,
            overruns: 0,
            underruns: 0,
        }
    }

    pub fn push(&mut self, item: T) -> bool {
        let cap = self.buf.len();
        if self.len == cap {
            self.overruns = self.overruns.saturating_add(1);
            return false;
        }
        self.buf[self.write_idx] = Some(item);
        self.write_idx = (self.write_idx + 1) % cap;
        self.len += 1;
        true
    }

    pub fn pop(&mut self) -> Option<T> {
        let cap = self.buf.len();
        if self.len == 0 {
            self.underruns = self.underruns.saturating_add(1);
            return None;
        }
        let item = self.buf[self.read_idx].take();
        self.read_idx = (self.read_idx + 1) % cap;
        self.len -= 1;
        item
    }

    pub fn overruns(&self) -> u64 {
        self.overruns
    }

    pub fn underruns(&self) -> u64 {
        self.underruns
    }
}

#[cfg(test)]
mod telemetry_ring_tests {
    use super::*;

    #[test]
    fn tracks_fifo_overruns_and_underruns() {
        let mut ring = TelemetryRingBuffer::with_capacity(2);
        assert_eq!(ring.pop(), None);
        assert_eq!(ring.underruns(), 1);
        assert!(ring.push(1.0_f32));
        assert!(ring.push(2.0_f32));
        assert!(!ring.push(3.0_f32));
        assert_eq!(ring.overruns(), 1);
        assert_eq!(ring.pop(), Some(1.0_f32));
        assert_eq!(ring.pop(), Some(2.0_f32));
        assert_eq!(ring.pop(), None);
        assert_eq!(ring.underruns(), 2);
    }
}
