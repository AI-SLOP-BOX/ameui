//! Enter/exit transition state machine and curves for overlays (#722).
//!
//! Provides interruptible, `reduced_motion`-aware transition progress and
//! visual transforms for Modal, Drawer, Toast, and CommandPalette surfaces.
//! Pure and deterministic so headless tests and live renderers share the exact
//! same motion contract.

#![cfg_attr(target_arch = "wasm32", allow(dead_code))]
/// Overlay surface family with canonical enter/exit motion parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum OverlayTransitionKind {
    /// Subtle opacity fade + slight scale (`0.96 -> 1.0`).
    Modal,
    /// Slide + fade from the left edge.
    DrawerLeft,
    /// Slide + fade from the right edge.
    DrawerRight,
    /// Slide + fade from the top edge.
    DrawerTop,
    /// Slide + fade from the bottom edge.
    DrawerBottom,
    /// Slide + fade anchored to the bottom edge.
    ToastBottom,
    /// Slide + fade anchored to the top edge.
    ToastTop,
    /// Fast opacity fade + subtle `-6px -> 0` vertical nudge.
    CommandPalette,
}

/// Timing and initial transform offset for an overlay transition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct OverlayTransitionSpec {
    pub(crate) duration_ms: u64,
    pub(crate) start_scale: f32,
    pub(crate) offset_x: f32,
    pub(crate) offset_y: f32,
}

impl OverlayTransitionKind {
    /// Canonical spec matching the overlay transition design tokens.
    pub(crate) const fn spec(self) -> OverlayTransitionSpec {
        match self {
            Self::Modal => OverlayTransitionSpec {
                duration_ms: 180,
                start_scale: 0.96,
                offset_x: 0.0,
                offset_y: 0.0,
            },
            Self::DrawerLeft => OverlayTransitionSpec {
                duration_ms: 220,
                start_scale: 1.0,
                offset_x: -32.0,
                offset_y: 0.0,
            },
            Self::DrawerRight => OverlayTransitionSpec {
                duration_ms: 220,
                start_scale: 1.0,
                offset_x: 32.0,
                offset_y: 0.0,
            },
            Self::DrawerTop => OverlayTransitionSpec {
                duration_ms: 220,
                start_scale: 1.0,
                offset_x: 0.0,
                offset_y: -32.0,
            },
            Self::DrawerBottom => OverlayTransitionSpec {
                duration_ms: 220,
                start_scale: 1.0,
                offset_x: 0.0,
                offset_y: 32.0,
            },
            Self::ToastBottom => OverlayTransitionSpec {
                duration_ms: 240,
                start_scale: 1.0,
                offset_x: 0.0,
                offset_y: 16.0,
            },
            Self::ToastTop => OverlayTransitionSpec {
                duration_ms: 240,
                start_scale: 1.0,
                offset_x: 0.0,
                offset_y: -16.0,
            },
            Self::CommandPalette => OverlayTransitionSpec {
                duration_ms: 140,
                start_scale: 0.98,
                offset_x: 0.0,
                offset_y: -6.0,
            },
        }
    }

    /// Returns `true` for any anchored Drawer variant.
    pub(crate) const fn is_drawer(self) -> bool {
        matches!(
            self,
            Self::DrawerLeft | Self::DrawerRight | Self::DrawerTop | Self::DrawerBottom
        )
    }

    /// Returns `true` for any Toast variant.
    pub(crate) const fn is_toast(self) -> bool {
        matches!(self, Self::ToastBottom | Self::ToastTop)
    }
}

/// Sampled visual transform and readiness flags for a single frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct OverlayTransitionSample {
    pub(crate) opacity: f32,
    pub(crate) scale: f32,
    pub(crate) translate_x: f32,
    pub(crate) translate_y: f32,
    pub(crate) settled: bool,
    /// Becomes `true` before the final entry frames finish so keyboard/focus
    /// input is not blocked while settling.
    pub(crate) input_ready: bool,
}

/// Interruptible enter/exit transition progress for a single overlay instance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct OverlayTransitionState {
    pub(crate) kind: OverlayTransitionKind,
    pub(crate) open: bool,
    /// Normalized linear progress in `[0.0, 1.0]` (`0.0` = hidden, `1.0` = open).
    pub(crate) progress: f32,
}

/// Threshold at which an entering overlay starts accepting keyboard/focus input.
pub(crate) const OVERLAY_INPUT_READY_PROGRESS: f32 = 0.75;

#[allow(dead_code)]
impl OverlayTransitionState {
    /// Creates a new overlay state starting fully hidden.
    pub(crate) const fn closed(kind: OverlayTransitionKind) -> Self {
        Self {
            kind,
            open: false,
            progress: 0.0,
        }
    }

    /// Creates a new overlay state starting fully visible.
    pub(crate) const fn opened(kind: OverlayTransitionKind) -> Self {
        Self {
            kind,
            open: true,
            progress: 1.0,
        }
    }

    /// Interruptibly updates the target open/closed state. When
    /// `reduced_motion` is enabled, snaps immediately with no intermediate frames.
    pub(crate) fn set_open(&mut self, open: bool, reduced_motion: bool) {
        let was_open = self.open;
        self.open = open;
        if reduced_motion {
            self.progress = if open { 1.0 } else { 0.0 };
            return;
        }
        if was_open != open && self.progress.is_finite() {
            let raw = self.progress.clamp(0.0, 1.0);
            let eased = if was_open {
                let inv = 1.0 - raw;
                1.0 - inv * inv * inv
            } else {
                raw * raw * raw
            };
            // Remap linear progress so the opposite curve yields the exact same
            // eased opacity, scale, and translation at the reversal instant.
            self.progress = if open {
                1.0 - (1.0 - eased).cbrt()
            } else {
                eased.cbrt()
            }
            .clamp(0.0, 1.0);
        }
    }

    /// Immediately snaps the overlay to `open` or closed with no animation frames.
    pub(crate) fn reset(&mut self, open: bool) {
        self.open = open;
        self.progress = if open { 1.0 } else { 0.0 };
    }

    /// Returns `true` when the transition has reached its target progress.
    pub(crate) fn is_settled(&self) -> bool {
        let target = if self.open { 1.0 } else { 0.0 };
        self.progress.is_finite() && (self.progress - target).abs() <= f32::EPSILON
    }

    /// Returns `true` when the overlay should still be painted (either open or
    /// playing an exit transition).
    pub(crate) fn should_render(&self) -> bool {
        self.open || self.progress > 0.0
    }

    /// Advances the transition by `elapsed_ms`. Returns `true` if another frame
    /// is still needed to finish settling.
    pub(crate) fn advance(&mut self, elapsed_ms: u64, reduced_motion: bool) -> bool {
        let target = if self.open { 1.0 } else { 0.0 };
        let duration_ms = self.kind.spec().duration_ms;
        if reduced_motion || duration_ms == 0 {
            self.progress = target;
            return false;
        }
        let step = (elapsed_ms as f64 / duration_ms as f64) as f32;
        if !step.is_finite() || step <= 0.0 {
            return (self.progress - target).abs() > 0.0;
        }
        if self.open {
            self.progress = (self.progress + step).min(1.0);
        } else {
            self.progress = (self.progress - step).max(0.0);
        }
        (self.progress - target).abs() > 0.0
    }

    /// Samples the eased transform for the current frame.
    pub(crate) fn sample(&self, reduced_motion: bool) -> OverlayTransitionSample {
        let spec = self.kind.spec();
        let target = if self.open { 1.0 } else { 0.0 };
        let raw = if reduced_motion {
            target
        } else if self.progress.is_finite() {
            self.progress.clamp(0.0, 1.0)
        } else {
            target
        };
        // Ease-out cubic while entering, ease-in cubic while exiting.
        let eased = if self.open {
            let inv = 1.0 - raw;
            1.0 - inv * inv * inv
        } else {
            raw * raw * raw
        };
        let remaining = 1.0 - eased;
        let settled = (raw - target).abs() <= f32::EPSILON;
        OverlayTransitionSample {
            opacity: eased,
            scale: spec.start_scale + (1.0 - spec.start_scale) * eased,
            translate_x: spec.offset_x * remaining,
            translate_y: spec.offset_y * remaining,
            settled,
            input_ready: self.open && (reduced_motion || raw >= OVERLAY_INPUT_READY_PROGRESS),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modal_and_command_palette_match_canonical_enter_exit_curves() {
        let mut modal = OverlayTransitionState::closed(OverlayTransitionKind::Modal);
        assert!(!modal.should_render());
        let hidden = modal.sample(false);
        assert_eq!(hidden.opacity, 0.0);
        assert!((hidden.scale - 0.96).abs() < 1e-6);

        modal.set_open(true, false);
        assert!(modal.advance(90, false));
        let mid = modal.sample(false);
        assert!(mid.opacity > 0.5 && mid.opacity < 1.0);
        assert!(mid.scale > 0.96 && mid.scale < 1.0);
        assert!(!mid.input_ready);

        // Input unlocks before final frame finishes.
        assert!(modal.advance(60, false));
        assert!(modal.sample(false).input_ready);

        assert!(!modal.advance(60, false));
        let open = modal.sample(false);
        assert_eq!(open.opacity, 1.0);
        assert_eq!(open.scale, 1.0);
        assert!(open.settled);

        let palette_hidden =
            OverlayTransitionState::closed(OverlayTransitionKind::CommandPalette).sample(false);
        assert_eq!(palette_hidden.translate_y, -6.0);
        assert!((palette_hidden.scale - 0.98).abs() < 1e-6);
    }

    #[test]
    fn interruptible_close_reopen_and_reduced_motion_behave_cleanly() {
        let mut drawer = OverlayTransitionState::closed(OverlayTransitionKind::DrawerRight);
        drawer.set_open(true, false);
        assert!(drawer.advance(110, false));
        let p_before = drawer.progress;
        assert!(p_before > 0.0 && p_before < 1.0);

        // Closing mid-entry reverses smoothly without snapping visual transforms.
        let before_rev = drawer.sample(false);
        drawer.set_open(false, false);
        let after_rev = drawer.sample(false);
        assert!((before_rev.opacity - after_rev.opacity).abs() < 1e-5);
        assert!((before_rev.translate_x - after_rev.translate_x).abs() < 1e-4);
        assert!(drawer.advance(55, false));
        let after_step = drawer.sample(false);
        assert!(after_step.opacity < after_rev.opacity && after_step.opacity > 0.0);
        assert!(drawer.should_render());

        // Reduced motion jumps straight to target and marks settled.
        drawer.set_open(true, true);
        let instant = drawer.sample(true);
        assert_eq!(instant.opacity, 1.0);
        assert_eq!(instant.translate_x, 0.0);
        assert!(instant.settled);
        assert!(instant.input_ready);
        assert!(!drawer.advance(16, true));
        assert!(drawer.is_settled());
        assert!(drawer.kind.is_drawer());
        assert!(!drawer.kind.is_toast());
        assert!(OverlayTransitionKind::ToastBottom.is_toast());
        drawer.reset(false);
        assert!(drawer.is_settled());
        assert!(!drawer.should_render());
    }

    #[test]
    fn reversing_mid_transition_preserves_sampled_transforms() {
        for elapsed in [40u64, 110, 180] {
            let mut drawer = OverlayTransitionState::closed(OverlayTransitionKind::DrawerRight);
            drawer.set_open(true, false);
            drawer.advance(elapsed, false);
            let before = drawer.sample(false);
            drawer.set_open(false, false);
            let after = drawer.sample(false);
            assert!((before.opacity - after.opacity).abs() < 1e-5);
            assert!((before.scale - after.scale).abs() < 1e-5);
            assert!((before.translate_x - after.translate_x).abs() < 1e-4);
            assert!((before.translate_y - after.translate_y).abs() < 1e-4);
            drawer.set_open(true, false);
            let back = drawer.sample(false);
            assert!((after.opacity - back.opacity).abs() < 1e-5);
            assert!((after.translate_x - back.translate_x).abs() < 1e-4);
        }
    }
}
