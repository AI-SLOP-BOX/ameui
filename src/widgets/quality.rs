//! Frame-time budget guard / adaptive quality tier (REQ-460, policy slice).
//!
//! `AdaptiveQuality` turns a stream of per-frame timing samples into at most
//! one tier transition per sample. Three consecutive over-budget frames step
//! the tier down (`High -> Medium -> Low`); twelve comfortably-under-budget
//! frames step it back up. The asymmetric thresholds, the "comfortably under"
//! guard band, and clearing both streaks on every transition are the
//! hysteresis that keeps a lone spike from flapping the tier back and forth.
//!
//! This is the pure policy slice only: nothing here is wired into the frame
//! loop yet, so no renderer actually lowers backdrop-blur resolution or
//! shader sample counts from these values today. Only the unit tests below
//! consume the API until that wiring lands.

/// Rendering quality tier, ordered from most to least expensive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum QualityTier {
    High,
    Medium,
    Low,
}

impl QualityTier {
    pub(crate) fn blur_radius_scale(self) -> f32 {
        match self {
            Self::High => 1.0,
            Self::Medium => 0.5,
            Self::Low => 0.25,
        }
    }

    pub(crate) fn allows_specular(self) -> bool {
        !matches!(self, Self::Low)
    }

    /// One step toward `Low`; `None` at the floor.
    fn degrade(self) -> Option<Self> {
        match self {
            Self::High => Some(Self::Medium),
            Self::Medium => Some(Self::Low),
            Self::Low => None,
        }
    }

    /// One step toward `High`; `None` at the ceiling.
    fn upgrade(self) -> Option<Self> {
        match self {
            Self::Low => Some(Self::Medium),
            Self::Medium => Some(Self::High),
            Self::High => None,
        }
    }
}

/// Consecutive over-budget frames required to degrade one tier.
const DEGRADE_CONSECUTIVE: u32 = 3;
/// Consecutive comfortably-under-budget frames required to upgrade. Kept
/// deliberately larger than `DEGRADE_CONSECUTIVE` for hysteresis: recovery is
/// slower than degradation.
const UPGRADE_CONSECUTIVE: u32 = 12;
/// A frame must finish within this fraction of the budget to earn upgrade
/// credit. The band above it (still under budget) is neutral: it neither
/// degrades nor repairs.
const GOOD_FRAME_RATIO: f32 = 0.9;

/// Bounded, hysteresis-aware frame-time budget guard.
///
/// Streaks are capped at their thresholds and cleared on each transition, so
/// neither a long stall nor a long recovery can bank "credit" that fires
/// twice later. Non-finite samples and non-positive budgets are ignored
/// entirely rather than being allowed to poison the streaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AdaptiveQuality {
    tier: QualityTier,
    overrun_streak: u32,
    good_streak: u32,
}

impl AdaptiveQuality {
    pub(crate) fn new(tier: QualityTier) -> Self {
        Self {
            tier,
            overrun_streak: 0,
            good_streak: 0,
        }
    }

    pub(crate) fn tier(&self) -> QualityTier {
        self.tier
    }

    /// Feed one frame's measured time and the budget it must stay under.
    ///
    /// Returns `Some(new_tier)` on the exact sample that crosses a streak
    /// threshold, and `None` on every other sample (including invalid input).
    pub(crate) fn sample(&mut self, frame_ms: f32, budget_ms: f32) -> Option<QualityTier> {
        if !frame_ms.is_finite() || !budget_ms.is_finite() || budget_ms <= 0.0 {
            return None;
        }

        if frame_ms > budget_ms {
            self.good_streak = 0;
            self.overrun_streak = self
                .overrun_streak
                .saturating_add(1)
                .min(DEGRADE_CONSECUTIVE);
            if self.overrun_streak >= DEGRADE_CONSECUTIVE {
                if let Some(next) = self.tier.degrade() {
                    self.tier = next;
                    self.overrun_streak = 0;
                    self.good_streak = 0;
                    return Some(next);
                }
            }
        } else if frame_ms <= budget_ms * GOOD_FRAME_RATIO {
            self.overrun_streak = 0;
            self.good_streak = self.good_streak.saturating_add(1).min(UPGRADE_CONSECUTIVE);
            if self.good_streak >= UPGRADE_CONSECUTIVE {
                if let Some(next) = self.tier.upgrade() {
                    self.tier = next;
                    self.overrun_streak = 0;
                    self.good_streak = 0;
                    return Some(next);
                }
            }
        } else {
            // Within budget but not comfortably so: neutral. Break both
            // streaks instead of letting a near-miss count as recovery.
            self.overrun_streak = 0;
            self.good_streak = 0;
        }
        None
    }
}

impl Default for AdaptiveQuality {
    fn default() -> Self {
        Self::new(QualityTier::High)
    }
}

impl super::WidgetRenderer {
    /// Feeds one live frame's total CPU+GPU submission duration into [`AdaptiveQuality`]
    /// and invalidates the scene cache when the tier transitions.
    pub(crate) fn record_frame_time_ms(&mut self, frame_ms: f32) -> Option<QualityTier> {
        let transition = self.adaptive_quality.sample(frame_ms, 16.67);
        if transition.is_some() {
            self.invalidate_paint_cache();
        }
        transition
    }

    pub(crate) fn quality_tier(&self) -> QualityTier {
        self.adaptive_quality.tier()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(quality: &mut AdaptiveQuality, frame_ms: f32, budget_ms: f32, frames: u32) {
        for _ in 0..frames {
            assert_eq!(quality.sample(frame_ms, budget_ms), None);
        }
    }

    /// PIN (REQ-460): three consecutive over-budget frames degrade exactly one
    /// tier, and further overruns walk down to the floor and stop there.
    #[test]
    fn three_consecutive_overruns_degrade_one_step() {
        let mut quality = AdaptiveQuality::default();
        let budget = 16.6;
        let over = 22.0;

        assert_eq!(quality.tier(), QualityTier::High);
        assert_eq!(quality.sample(over, budget), None);
        assert_eq!(quality.sample(over, budget), None);
        assert_eq!(
            quality.sample(over, budget),
            Some(QualityTier::Medium),
            "the third consecutive overrun must trigger one degradation step"
        );
        assert_eq!(quality.tier(), QualityTier::Medium);
        assert_eq!(quality.overrun_streak, 0, "transition clears the streak");
        assert_eq!(quality.good_streak, 0);

        feed(&mut quality, over, budget, DEGRADE_CONSECUTIVE - 1);
        assert_eq!(quality.sample(over, budget), Some(QualityTier::Low));
        assert_eq!(quality.tier(), QualityTier::Low);

        // Bounded at the floor: no further transitions, counters do not grow.
        feed(&mut quality, over, budget, DEGRADE_CONSECUTIVE * 4);
        assert_eq!(quality.tier(), QualityTier::Low);
        assert!(quality.overrun_streak <= DEGRADE_CONSECUTIVE);
        assert!(quality.good_streak <= UPGRADE_CONSECUTIVE);
    }

    /// PIN (REQ-460): after the required consecutive good frames the tier
    /// climbs one step, eventually reaching the ceiling and stopping there.
    #[test]
    fn recovery_after_good_frames_upgrades_one_step() {
        let mut quality = AdaptiveQuality::new(QualityTier::Low);
        let budget = 16.6;
        let good = 8.0; // comfortably below the 0.9 guard band

        feed(&mut quality, good, budget, UPGRADE_CONSECUTIVE - 1);
        assert_eq!(quality.tier(), QualityTier::Low);
        assert_eq!(
            quality.sample(good, budget),
            Some(QualityTier::Medium),
            "the final good frame in the recovery streak upgrades one step"
        );
        assert_eq!(quality.tier(), QualityTier::Medium);
        assert_eq!(quality.good_streak, 0, "transition clears the streak");

        feed(&mut quality, good, budget, UPGRADE_CONSECUTIVE - 1);
        assert_eq!(quality.sample(good, budget), Some(QualityTier::High));
        assert_eq!(quality.tier(), QualityTier::High);

        // Bounded at the ceiling.
        feed(&mut quality, good, budget, UPGRADE_CONSECUTIVE * 4);
        assert_eq!(quality.tier(), QualityTier::High);
    }

    /// PIN (REQ-460 ledger): an over-budget signal drops the tier, and a long
    /// enough recovery returns it to the original tier.
    #[test]
    fn degrade_then_recover_returns_to_original_tier() {
        let mut quality = AdaptiveQuality::default();
        let budget = 16.6;

        feed(&mut quality, 24.0, budget, DEGRADE_CONSECUTIVE - 1);
        assert_eq!(quality.sample(24.0, budget), Some(QualityTier::Medium));
        assert_eq!(quality.tier(), QualityTier::Medium);

        feed(&mut quality, 8.0, budget, UPGRADE_CONSECUTIVE - 1);
        assert_eq!(quality.sample(8.0, budget), Some(QualityTier::High));
        assert_eq!(quality.tier(), QualityTier::High);
    }

    /// PIN (REQ-460): a single spike must not flap the tier, either from High
    /// (spike followed by recovery frames) or from a degraded tier (one good
    /// frame must not instantly undo the degradation).
    #[test]
    fn single_spike_does_not_flap_tier() {
        let mut quality = AdaptiveQuality::default();
        let budget = 16.6;

        assert_eq!(quality.sample(24.0, budget), None);
        feed(&mut quality, 8.0, budget, UPGRADE_CONSECUTIVE * 2);
        assert_eq!(quality.tier(), QualityTier::High);
        assert_eq!(quality.overrun_streak, 0);

        // Intermittent spikes never accumulate to the degrade threshold.
        for _ in 0..DEGRADE_CONSECUTIVE * 3 {
            assert_eq!(quality.sample(24.0, budget), None);
            feed(&mut quality, 8.0, budget, 2);
        }
        assert_eq!(quality.tier(), QualityTier::High);

        // One good frame after a real degradation does not bounce back up.
        feed(&mut quality, 24.0, budget, DEGRADE_CONSECUTIVE - 1);
        assert_eq!(quality.sample(24.0, budget), Some(QualityTier::Medium));
        assert_eq!(quality.tier(), QualityTier::Medium);
        feed(&mut quality, 8.0, budget, UPGRADE_CONSECUTIVE - 1);
        assert_eq!(quality.tier(), QualityTier::Medium);
    }

    /// Non-finite samples/budgets are no-ops, and in-budget-but-not-comfortable
    /// frames break both streaks without moving the tier.
    #[test]
    fn invalid_and_neutral_samples_do_not_move_tier() {
        let mut quality = AdaptiveQuality::default();
        let budget = 16.6;

        feed(&mut quality, 24.0, budget, DEGRADE_CONSECUTIVE - 1);
        let before = quality;

        assert_eq!(quality.sample(f32::NAN, budget), None);
        assert_eq!(quality.sample(f32::INFINITY, budget), None);
        assert_eq!(quality.sample(8.0, f32::NAN), None);
        assert_eq!(quality.sample(8.0, 0.0), None);
        assert_eq!(quality.sample(8.0, -1.0), None);
        assert_eq!(quality, before, "invalid samples must not perturb state");

        // 16.0ms is under 16.6ms but above the 0.9 guard band: neutral.
        assert_eq!(quality.sample(16.0, budget), None);
        assert_eq!(quality.overrun_streak, 0);
        assert_eq!(quality.good_streak, 0);
        assert_eq!(quality.tier(), QualityTier::High);

        // A neutral frame also interrupts an upgrade streak.
        let mut recovering = AdaptiveQuality::new(QualityTier::Low);
        feed(&mut recovering, 8.0, budget, UPGRADE_CONSECUTIVE - 1);
        assert_eq!(recovering.sample(16.0, budget), None);
        assert_eq!(recovering.good_streak, 0);
        feed(&mut recovering, 8.0, budget, UPGRADE_CONSECUTIVE - 1);
        assert_eq!(recovering.tier(), QualityTier::Low);
        assert_eq!(recovering.sample(8.0, budget), Some(QualityTier::Medium));
    }
}
