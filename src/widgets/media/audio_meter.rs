//! Audio level meter primitives: pure math only (REQ-467).
//!
//! Converts linear amplitude to decibels, maps decibels onto a normalized
//! `0.0..=1.0` meter range, and tracks a peak that holds for a configurable
//! window before decaying linearly back to silence.
//!
//! Wired: [`linear_to_db`] and [`db_to_normalized`] map raw amplitudes for the
//! `.ame` `LevelMeter(scale: db, min_db: ..., max_db: ...)` paint path
//! (`widgets/render/media_dispatch.rs`). The DSP channel, waveform/spectrum
//! meter and MIDI beat meter are driven by the host audio callback pipeline in
//! `audio::meter_pipeline::AudioMeterPipeline`, whose published snapshot the
//! `LevelMeter(source: live)` paint arm reads (REQ-467, #3178).

/// Decibel floor. Zero, negative, and non-finite amplitudes collapse here, as
/// do computed values quieter than -120 dB.
pub(crate) const DB_FLOOR: f32 = -120.0;

/// Converts a linear amplitude to decibels using `20 * log10(amplitude)`.
///
/// Zero, negative, and non-finite amplitudes return [`DB_FLOOR`], and results
/// quieter than the floor are clamped to it. Amplitudes above 1.0 are allowed
/// and produce positive dB (e.g. a clipped amplitude of 2.0 is about +6 dB).
pub(crate) fn linear_to_db(amplitude: f32) -> f32 {
    if !amplitude.is_finite() || amplitude <= 0.0 {
        return DB_FLOOR;
    }
    (20.0 * amplitude.log10()).max(DB_FLOOR)
}

/// Maps `db` from the `[min_db, max_db]` window onto `0.0..=1.0`.
///
/// Values below `min_db` clamp to 0.0 and values above `max_db` clamp to 1.0.
/// Non-finite inputs or a degenerate (non-positive) range return 0.0.
pub(crate) fn db_to_normalized(db: f32, min_db: f32, max_db: f32) -> f32 {
    if !db.is_finite() || !min_db.is_finite() || !max_db.is_finite() || max_db <= min_db {
        return 0.0;
    }
    ((db - min_db) / (max_db - min_db)).clamp(0.0, 1.0)
}

/// A single-channel peak-hold envelope.
///
/// The envelope follows the largest recent level, holds that value for
/// `hold_ms`, then falls linearly to zero across `decay_ms`. Passing a new
/// level at or above the current envelope re-arms the peak and restarts the
/// hold window, so a sustained tone stays pinned until it actually drops.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PeakHold {
    peak: f32,
    peak_at_ms: u64,
}

impl PeakHold {
    pub(crate) fn new() -> Self {
        Self {
            peak: 0.0,
            peak_at_ms: 0,
        }
    }

    /// Feeds one level sample and returns the peak-hold envelope value.
    ///
    /// A non-finite level is treated as silence so a stray NaN cannot poison
    /// the held peak. A clock that moves backwards is clamped to the peak's
    /// timestamp rather than extending the hold indefinitely.
    pub(crate) fn update(&mut self, level: f32, now_ms: u64, hold_ms: u64, decay_ms: u64) -> f32 {
        let level = if level.is_finite() {
            level.max(0.0)
        } else {
            0.0
        };

        if now_ms < self.peak_at_ms {
            self.peak_at_ms = now_ms;
        }
        let elapsed = now_ms - self.peak_at_ms;

        let envelope = if elapsed <= hold_ms {
            self.peak
        } else {
            let decay_elapsed = elapsed - hold_ms;
            let progress = if decay_ms == 0 {
                1.0
            } else {
                (decay_elapsed as f32 / decay_ms as f32).clamp(0.0, 1.0)
            };
            self.peak * (1.0 - progress)
        };

        if level >= envelope {
            // New (or re-armed) peak: restart the hold window from now.
            self.peak = level;
            self.peak_at_ms = now_ms;
            level
        } else {
            envelope
        }
    }
}

impl Default for PeakHold {
    fn default() -> Self {
        Self::new()
    }
}

/// DSP-conditioned channel strip combining biquad filtering, soft clipping,
/// equal-power stereo panning, and peak-hold metering.
#[derive(Debug, Clone)]
pub(crate) struct DspMeterChannel {
    pub filter: crate::audio_dsp::BiquadFilter,
    pub pan: f32,
    pub drive: f32,
    pub ceiling: f32,
    pub min_db: f32,
    pub max_db: f32,
    pub peak: PeakHold,
}

impl DspMeterChannel {
    pub(crate) fn new(
        mode: crate::audio_dsp::BiquadMode,
        sample_rate_hz: f32,
        cutoff_hz: f32,
        q: f32,
    ) -> Self {
        Self {
            filter: crate::audio_dsp::BiquadFilter::design(mode, sample_rate_hz, cutoff_hz, q),
            pan: 0.0,
            drive: 1.0,
            ceiling: 1.0,
            min_db: -60.0,
            max_db: 0.0,
            peak: PeakHold::new(),
        }
    }

    /// Processes one mono sample into `[left, right]` and returns the normalized peak-hold meter value.
    pub(crate) fn process_sample_stereo(
        &mut self,
        sample: f32,
        now_ms: u64,
        hold_ms: u64,
        decay_ms: u64,
    ) -> ([f32; 2], f32) {
        let filtered = self.filter.process_sample(sample);
        let clipped = crate::audio_dsp::soft_clip(filtered, self.drive, self.ceiling);
        let stereo = crate::audio_dsp::equal_power_pan(clipped, self.pan);
        let amp = stereo[0].abs().max(stereo[1].abs());
        let db = linear_to_db(amp);
        let norm = db_to_normalized(db, self.min_db, self.max_db);
        let held = self.peak.update(norm, now_ms, hold_ms, decay_ms);
        (stereo, held)
    }
}

/// Combined waveform mipmap and log-band spectrum analyzer for audio meter widgets.
#[derive(Debug, Clone)]
pub(crate) struct AudioVizMeter {
    pub mipmap: crate::audio_viz::WaveformPeakMipmap,
    pub spectrum: crate::audio_viz::SpectrumAnalyzer,
}

impl AudioVizMeter {
    pub(crate) fn from_samples(samples: &[f32], num_bands: usize) -> Self {
        Self {
            mipmap: crate::audio_viz::WaveformPeakMipmap::from_mono_samples(samples),
            spectrum: crate::audio_viz::SpectrumAnalyzer::new(num_bands),
        }
    }

    pub(crate) fn waveform_bars(
        &self,
        start_sample: usize,
        end_sample: usize,
        pixel_width: usize,
        height: f32,
    ) -> Vec<crate::audio_viz::WaveformBar> {
        self.mipmap
            .build_bars(start_sample, end_sample, pixel_width, height)
    }

    pub(crate) fn analyze_window(&mut self, samples: &[f32], sample_rate_hz: f32) -> &[f32] {
        self.spectrum.process_frame(samples, sample_rate_hz)
    }
}

/// MIDI beat-clock and note-frequency tracker for beat-synced audio meters.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MidiBeatMeter {
    pub clock: crate::midi_clock::BeatClock,
    pub last_note_hz: Option<f32>,
}

impl MidiBeatMeter {
    pub(crate) fn new(bpm: f64) -> Self {
        Self {
            clock: crate::midi_clock::BeatClock::new(bpm),
            last_note_hz: None,
        }
    }

    pub(crate) fn feed_midi(&mut self, bytes: &[u8]) -> Option<crate::midi_clock::MidiMessage> {
        let msg = crate::midi_clock::parse_midi_bytes(bytes)?;
        match msg {
            crate::midi_clock::MidiMessage::ClockTick => self.clock.advance_tick(),
            crate::midi_clock::MidiMessage::Start => self.clock.ticks = 0,
            crate::midi_clock::MidiMessage::NoteOn { note, .. } => {
                self.last_note_hz = Some(crate::midi_clock::midi_note_to_hz(note));
            }
            _ => {}
        }
        Some(msg)
    }

    pub(crate) fn beats(&self) -> f64 {
        self.clock.beats()
    }

    pub(crate) fn seconds(&self) -> f64 {
        self.clock.seconds()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(actual: f32, expected: f32) -> bool {
        (actual - expected).abs() < 1e-4
    }

    /// PIN (REQ-467): the dB scale's reference points, floor, and the
    /// non-finite / silent inputs that must collapse to the floor.
    #[test]
    fn linear_to_db_known_values() {
        assert_eq!(linear_to_db(1.0), 0.0, "unity amplitude is 0 dB");
        assert!(
            close(linear_to_db(0.1), -20.0),
            "a tenth of the amplitude is -20 dB, got {}",
            linear_to_db(0.1)
        );
        assert!(close(linear_to_db(2.0), 20.0 * 2.0f32.log10()));
        assert_eq!(linear_to_db(0.0), DB_FLOOR);
        assert_eq!(linear_to_db(-1.0), DB_FLOOR);
        assert_eq!(linear_to_db(f32::NAN), DB_FLOOR);
        assert_eq!(linear_to_db(f32::INFINITY), DB_FLOOR);
        assert_eq!(linear_to_db(f32::NEG_INFINITY), DB_FLOOR);
        // Far below the floor: clamped, never -inf.
        assert_eq!(linear_to_db(1e-30), DB_FLOOR);
    }

    /// PIN (REQ-467): normalization maps the window endpoints, its midpoint,
    /// clamps out-of-range values, and rejects degenerate / non-finite input.
    #[test]
    fn db_to_normalized_clamps() {
        assert_eq!(db_to_normalized(-60.0, -60.0, 0.0), 0.0);
        assert_eq!(db_to_normalized(0.0, -60.0, 0.0), 1.0);
        assert!(close(db_to_normalized(-30.0, -60.0, 0.0), 0.5));
        assert_eq!(db_to_normalized(-90.0, -60.0, 0.0), 0.0, "below min");
        assert_eq!(db_to_normalized(6.0, -60.0, 0.0), 1.0, "above max");
        assert_eq!(db_to_normalized(f32::NAN, -60.0, 0.0), 0.0);
        assert_eq!(db_to_normalized(-30.0, f32::NAN, 0.0), 0.0);
        assert_eq!(db_to_normalized(-30.0, -60.0, f32::INFINITY), 0.0);
        assert_eq!(db_to_normalized(-30.0, 0.0, 0.0), 0.0, "degenerate range");
        assert_eq!(db_to_normalized(-30.0, 0.0, -60.0), 0.0, "reversed range");
    }

    /// PIN (REQ-467): a peak is held across the hold window, then decays
    /// linearly over the decay window, reaching zero at its end.
    #[test]
    fn peak_holds_then_decays_linearly() {
        let mut hold = PeakHold::new();
        let (hold_ms, decay_ms) = (100, 200);

        assert!(close(hold.update(0.8, 0, hold_ms, decay_ms), 0.8));
        assert!(
            close(hold.update(0.2, 50, hold_ms, decay_ms), 0.8),
            "holding"
        );
        assert!(
            close(hold.update(0.2, 100, hold_ms, decay_ms), 0.8),
            "hold boundary is inclusive"
        );
        assert!(
            close(hold.update(0.2, 200, hold_ms, decay_ms), 0.4),
            "halfway through decay the peak is halved"
        );
        assert!(
            close(hold.update(0.0, 300, hold_ms, decay_ms), 0.0),
            "fully decayed at hold + decay"
        );
    }

    /// PIN (REQ-467): a fresh loud sample re-arms the hold, non-finite levels
    /// are ignored, zero decay drops immediately, and a backwards clock does
    /// not resurrect an old peak.
    #[test]
    fn peak_rearms_and_is_finite_safe() {
        let mut hold = PeakHold::new();

        assert!(close(hold.update(0.6, 0, 50, 100), 0.6));
        assert!(close(hold.update(0.0, 200, 50, 100), 0.0), "decayed out");
        assert!(
            close(hold.update(0.9, 210, 50, 100), 0.9),
            "new peak re-arms the envelope"
        );
        assert!(close(hold.update(0.0, 240, 50, 100), 0.9), "held again");
        assert!(
            close(hold.update(f32::NAN, 250, 50, 100), 0.9),
            "NaN must not poison the peak"
        );
        assert!(
            close(hold.update(f32::INFINITY, 255, 50, 100), 0.9),
            "infinite level treated as silence"
        );

        // Zero decay: the peak survives the hold window, then drops at once.
        let mut instant = PeakHold::new();
        assert!(close(instant.update(0.5, 0, 10, 0), 0.5));
        assert!(close(instant.update(0.0, 10, 10, 0), 0.5));
        assert!(close(instant.update(0.0, 11, 10, 0), 0.0));

        // A clock that moves backwards keeps the peak but cannot extend it.
        let mut backwards = PeakHold::new();
        assert!(close(backwards.update(0.7, 100, 10, 10), 0.7));
        assert!(close(backwards.update(0.0, 50, 10, 10), 0.7));
        assert!(close(backwards.update(0.0, 60, 10, 10), 0.7));
    }

    #[test]
    fn dsp_viz_and_midi_meter_integrations_produce_expected_levels() {
        let mut ch = DspMeterChannel::new(
            crate::audio_dsp::BiquadMode::LowPass,
            48_000.0,
            1_000.0,
            0.707,
        );
        let mut peak = 0.0_f32;
        for i in 0..64 {
            let s = (std::f32::consts::TAU * 220.0 * (i as f32) / 48_000.0).sin() * 0.5;
            let (_stereo, held) = ch.process_sample_stereo(s, i as u64, 50, 100);
            peak = peak.max(held);
        }
        assert!(peak > 0.1);

        let samples: Vec<f32> = (0..1024)
            .map(|i| (std::f32::consts::TAU * 440.0 * (i as f32) / 48_000.0).sin() * 0.8)
            .collect();
        let mut viz = AudioVizMeter::from_samples(&samples, 12);
        let bars = viz.waveform_bars(0, 1024, 32, 64.0);
        assert_eq!(bars.len(), 32);
        let bands = viz.analyze_window(&samples[..512], 48_000.0);
        assert_eq!(bands.len(), 12);

        let mut midi = MidiBeatMeter::new(120.0);
        assert!(midi.feed_midi(&[0x90, 69, 100]).is_some());
        assert!((midi.last_note_hz.unwrap() - 440.0).abs() < 1e-2);
        for _ in 0..24 {
            midi.feed_midi(&[0xF8]);
        }
        assert!((midi.beats() - 1.0).abs() < 1e-9);
        assert!((midi.seconds() - 0.5).abs() < 1e-9);
    }
}
