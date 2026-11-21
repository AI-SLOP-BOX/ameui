//! Audio level meter primitives: pure math only (REQ-467).
//!
//! Converts linear amplitude to decibels, maps decibels onto a normalized
//! `0.0..=1.0` meter range, and tracks a peak that holds for a configurable
//! window before decaying linearly back to silence.
//!
//! This is the math slice only: nothing here is wired into a view, the paint
//! pass, or a 60 fps tick loop yet, so no widget actually renders a meter from
//! these values today. Only the unit tests below consume the API until that
//! wiring lands.
#![allow(dead_code)] // paint + 60 fps wiring pending; only tests consume these today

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
}
