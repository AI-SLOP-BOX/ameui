//! Host audio callback pipeline feeding live `.ame` level meters (REQ-467, #3178).
//!
//! Hosts that own an audio callback (CoreAudio / ALSA / WASAPI) push
//! interleaved sample blocks into [`AudioMeterPipeline`]. Each channel runs
//! through a [`DspMeterChannel`] (biquad filter, soft clip, equal-power pan,
//! peak-hold), the same pipeline keeps the last block for waveform bars and
//! spectrum bands ([`AudioVizMeter`]) and accepts MIDI bytes for beat tracking
//! ([`MidiBeatMeter`]).
//!
//! [`AudioMeterPipeline::publish`] copies the latest normalized levels into a
//! process-wide snapshot; the renderer's `LevelMeter(source: live)` paint arm
//! reads that snapshot in `widgets/render/media_dispatch.rs`, so a host that
//! drives its audio callback through [`AudioMeterPipeline::push_interleaved`]
//! makes the declarative meter move without touching any view state.
//!
//! All maths is finite-safe: non-finite samples are treated as silence and a
//! non-positive channel count clamps to one channel.

use crate::audio::audio_viz::WaveformBar;
use crate::midi_clock::MidiMessage;
use crate::widgets::audio_meter::{AudioVizMeter, DspMeterChannel, MidiBeatMeter};
use std::sync::{Mutex, OnceLock};

/// Most recent block retained for waveform/spectrum analysis.
const MAX_RETAINED_SAMPLES: usize = 16_384;

/// Process-wide snapshot the renderer reads for `LevelMeter(source: live)`.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveAudioSnapshot {
    /// Normalized `0.0..=1.0` metered level per channel.
    pub levels: Vec<f32>,
    /// Monotonic clock supplied with the last published block (milliseconds).
    pub now_ms: u64,
    /// Tracked musical beats from the MIDI beat clock.
    pub beats: f64,
    /// Last MIDI note frequency in Hz, if any note was seen.
    pub last_note_hz: Option<f32>,
    /// Monotonic publish counter so hosts/tests can observe new blocks.
    pub sequence: u64,
}

impl Default for LiveAudioSnapshot {
    fn default() -> Self {
        Self {
            levels: Vec::new(),
            now_ms: 0,
            beats: 0.0,
            last_note_hz: None,
            sequence: 0,
        }
    }
}

static LIVE_AUDIO_METER: OnceLock<Mutex<LiveAudioSnapshot>> = OnceLock::new();

fn live_slot() -> &'static Mutex<LiveAudioSnapshot> {
    LIVE_AUDIO_METER.get_or_init(|| Mutex::new(LiveAudioSnapshot::default()))
}

/// Read the latest published live audio snapshot for `LevelMeter(source: live)`.
pub fn live_audio_snapshot() -> Option<LiveAudioSnapshot> {
    let snapshot = live_slot().lock().ok()?.clone();
    (snapshot.sequence > 0).then_some(snapshot)
}

/// Clear the published snapshot (useful for headless resets and tests).
pub fn clear_live_audio_snapshot() {
    if let Ok(mut slot) = live_slot().lock() {
        *slot = LiveAudioSnapshot::default();
    }
}

/// Host-facing audio callback pipeline: channel strips, waveform/spectrum and MIDI beat tracking.
pub struct AudioMeterPipeline {
    channels: Vec<DspMeterChannel>,
    viz: AudioVizMeter,
    midi: MidiBeatMeter,
    sample_rate_hz: f32,
    scratch: Vec<f32>,
    samples: Vec<f32>,
    hold_ms: u64,
    decay_ms: u64,
    levels: Vec<f32>,
}

impl AudioMeterPipeline {
    /// Create a pipeline with `channel_count` interleaved channels.
    ///
    /// `sample_rate_hz` and `num_bands` configure the channel filters and the
    /// spectrum analyzer; non-positive values fall back to 48 kHz / 16 bands.
    pub fn new(channel_count: usize, sample_rate_hz: f32, num_bands: usize) -> Self {
        let channels = channel_count.max(1);
        let sample_rate_hz = if sample_rate_hz.is_finite() && sample_rate_hz > 0.0 {
            sample_rate_hz
        } else {
            48_000.0
        };
        let cutoff_hz = (sample_rate_hz * 0.45).min(20_000.0);
        let channels = (0..channels)
            .map(|_| {
                DspMeterChannel::new(
                    crate::audio::audio_dsp::BiquadMode::LowPass,
                    sample_rate_hz,
                    cutoff_hz,
                    0.707,
                )
            })
            .collect();
        Self {
            channels,
            viz: AudioVizMeter::from_samples(&[], num_bands.max(1)),
            midi: MidiBeatMeter::new(120.0),
            sample_rate_hz,
            scratch: Vec::new(),
            samples: Vec::new(),
            hold_ms: 250,
            decay_ms: 500,
            levels: Vec::new(),
        }
    }

    /// Number of interleaved channels this pipeline meters.
    pub fn channel_count(&self) -> usize {
        self.channels.len()
    }

    /// Peak-hold window in milliseconds (default 250 ms).
    pub fn with_hold_ms(mut self, hold_ms: u64) -> Self {
        self.hold_ms = hold_ms;
        self
    }

    /// Peak-hold decay window in milliseconds (default 500 ms).
    pub fn with_decay_ms(mut self, decay_ms: u64) -> Self {
        self.decay_ms = decay_ms;
        self
    }

    /// Push one interleaved block of samples from the host audio callback.
    ///
    /// The block is de-interleaved per channel, run through each channel strip
    /// and the last [`MAX_RETAINED_SAMPLES`] mono samples are retained for the
    /// waveform/spectrum helpers. Returns the normalized `0.0..=1.0` metered
    /// levels (one per channel) for hosts that want to display them directly.
    pub fn push_interleaved(&mut self, samples: &[f32], now_ms: u64) -> &[f32] {
        let channel_count = self.channels.len();
        self.levels.clear();
        let mut levels = Vec::with_capacity(channel_count);
        self.scratch.clear();
        for frame in samples.chunks_exact(channel_count) {
            for (channel, strip) in self.channels.iter_mut().enumerate() {
                let sample = frame[channel];
                let (stereo, held) =
                    strip.process_sample_stereo(sample, now_ms, self.hold_ms, self.decay_ms);
                if let Some(slot) = levels.get_mut(channel) {
                    *slot = held;
                } else {
                    levels.push(held);
                }
                self.scratch.push((stereo[0] + stereo[1]) * 0.5);
            }
        }
        // An empty level list for zero channels keeps the last published shape.
        if levels.is_empty() {
            levels = vec![0.0; channel_count];
        }
        let skip = self.scratch.len().saturating_sub(MAX_RETAINED_SAMPLES);
        self.samples.clear();
        self.samples.extend_from_slice(&self.scratch[skip..]);
        self.levels = levels;
        &self.levels
    }

    /// Latest normalized levels from the most recent block.
    pub fn levels(&self) -> &[f32] {
        &self.levels
    }

    /// Retained mono samples from the most recent blocks.
    pub fn retained_samples(&self) -> &[f32] {
        &self.samples
    }

    /// Waveform bars over the retained samples (REQ-467 `WaveformPeakMipmap`).
    pub fn waveform_bars(
        &mut self,
        start_sample: usize,
        end_sample: usize,
        pixel_width: usize,
        height: f32,
    ) -> Vec<WaveformBar> {
        let end_sample = end_sample.min(self.samples.len());
        let start_sample = start_sample.min(end_sample);
        self.viz.mipmap =
            crate::audio::audio_viz::WaveformPeakMipmap::from_mono_samples(&self.samples);
        self.viz
            .waveform_bars(start_sample, end_sample, pixel_width, height)
    }

    /// Log-band spectrum of the retained samples (REQ-467 `SpectrumAnalyzer`).
    pub fn analyze_spectrum(&mut self) -> &[f32] {
        let samples = self.samples.clone();
        self.viz.analyze_window(&samples, self.sample_rate_hz)
    }

    /// Feed one MIDI message byte sequence to the beat-clock tracker.
    pub fn push_midi(&mut self, bytes: &[u8]) -> Option<MidiMessage> {
        self.midi.feed_midi(bytes)
    }

    /// Musical beats tracked from MIDI clock ticks.
    pub fn beats(&self) -> f64 {
        self.midi.beats()
    }

    /// Seconds derived from the tracked beat clock.
    pub fn seconds(&self) -> f64 {
        self.midi.seconds()
    }

    /// Frequency in Hz of the last MIDI note seen, if any.
    pub fn last_note_hz(&self) -> Option<f32> {
        self.midi.last_note_hz
    }

    /// Publish the latest levels into the process-wide snapshot the renderer reads.
    pub fn publish(&self, now_ms: u64) {
        if let Ok(mut slot) = live_slot().lock() {
            slot.levels = self.levels.clone();
            slot.now_ms = now_ms;
            slot.beats = self.midi.beats();
            slot.last_note_hz = self.midi.last_note_hz;
            slot.sequence = slot.sequence.wrapping_add(1);
        }
    }
}

/// One-shot helper: meter `samples` through a fresh channel strip and publish
/// them for `LevelMeter(source: live)`. Hosts with a persistent callback keep
/// an [`AudioMeterPipeline`] instead so the peak-hold state carries over.
pub fn publish_audio_block(samples: &[f32], channels: usize, sample_rate_hz: f32, now_ms: u64) {
    let mut pipeline = AudioMeterPipeline::new(channels, sample_rate_hz, 16);
    pipeline.push_interleaved(samples, now_ms);
    pipeline.publish(now_ms);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, sample_rate: f32, frames: usize, amplitude: f32) -> Vec<f32> {
        (0..frames)
            .map(|i| (std::f32::consts::TAU * freq * i as f32 / sample_rate).sin() * amplitude)
            .collect()
    }

    #[test]
    fn interleaved_block_meters_each_channel_and_publishes() {
        clear_live_audio_snapshot();
        assert!(live_audio_snapshot().is_none());
        let mut pipeline = AudioMeterPipeline::new(2, 48_000.0, 12);
        assert_eq!(pipeline.channel_count(), 2);
        let quiet = sine(440.0, 48_000.0, 512, 0.1);
        // Channel 0 is loud, channel 1 is silent.
        let mut interleaved = vec![0.0_f32; 1024];
        for (frame, sample) in quiet.iter().enumerate() {
            interleaved[frame * 2] = *sample;
        }
        let levels = pipeline.push_interleaved(&interleaved, 120).to_vec();
        assert_eq!(levels.len(), 2);
        assert!(levels[0] > 0.05, "loud channel metered: {levels:?}");
        assert!(levels[1] < 0.01, "silent channel stays down: {levels:?}");
        assert!(levels.iter().all(|level| level.is_finite()));
        pipeline.publish(120);
        let snapshot = live_audio_snapshot().expect("published snapshot");
        assert_eq!(snapshot.now_ms, 120);
        assert_eq!(snapshot.levels.len(), 2);
        assert_eq!(snapshot.sequence, 1);
        clear_live_audio_snapshot();
        assert!(live_audio_snapshot().is_none());
    }

    #[test]
    fn pipeline_retains_samples_for_waveform_and_spectrum_and_tracks_midi() {
        let mut pipeline = AudioMeterPipeline::new(1, 48_000.0, 8);
        let block = sine(440.0, 48_000.0, 1024, 0.8);
        pipeline.push_interleaved(&block, 0);
        assert_eq!(pipeline.retained_samples().len(), 1024);
        let bars = pipeline.waveform_bars(0, 1024, 32, 64.0);
        assert_eq!(bars.len(), 32);
        let bands = pipeline.analyze_spectrum();
        assert_eq!(bands.len(), 8);
        assert!(
            pipeline.push_midi(&[0x90, 69, 100]).is_some(),
            "note-on recognized"
        );
        assert!((pipeline.last_note_hz().unwrap_or(0.0) - 440.0).abs() < 0.05);
        for _ in 0..24 {
            pipeline.push_midi(&[0xF8]);
        }
        assert!((pipeline.beats() - 1.0).abs() < 1e-9);
        assert!((pipeline.seconds() - 0.5).abs() < 1e-9);
    }

    #[test]
    fn non_finite_samples_and_degenerate_inputs_stay_finite() {
        let mut pipeline = AudioMeterPipeline::new(0, f32::NAN, 0);
        assert_eq!(pipeline.channel_count(), 1);
        let levels = pipeline.push_interleaved(&[f32::NAN, f32::INFINITY, 1.0], 5);
        assert!(levels.iter().all(|level| level.is_finite()));
        assert_eq!(pipeline.retained_samples().len(), 3);
        assert_eq!(pipeline.waveform_bars(0, 3, 4, 10.0).len(), 4);
        assert!(pipeline.waveform_bars(0, 0, 4, 10.0).is_empty());
        // Empty blocks publish zeros without panicking.
        let empty = pipeline.push_interleaved(&[], 6);
        assert_eq!(empty.len(), 1);
        assert!(!pipeline.analyze_spectrum().is_empty());
        // Non-finite / out-of-range bar ranges clamp instead of panicking.
        let _ = pipeline.waveform_bars(usize::MAX, usize::MAX, 2, 10.0);
    }

    #[test]
    fn publish_audio_block_round_trips_through_the_live_snapshot() {
        clear_live_audio_snapshot();
        let block = sine(220.0, 48_000.0, 256, 0.5);
        publish_audio_block(&block, 2, 48_000.0, 42);
        let snapshot = live_audio_snapshot().expect("snapshot after publish");
        assert_eq!(snapshot.now_ms, 42);
        assert_eq!(snapshot.levels.len(), 2);
        assert!(snapshot.levels.iter().all(|level| level.is_finite()));
        clear_live_audio_snapshot();
    }
}
