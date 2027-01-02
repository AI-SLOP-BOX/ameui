//! Accessibility "Reduce Transparency" preference reporting (#959).
//!
//! Mirrors [`crate::platform::soft_keyboard_inset`]: macOS hosts forward
//! `NSWorkspace.accessibilityDisplayShouldReduceTransparency`, iOS hosts
//! forward `UIAccessibility.isReduceTransparencyEnabled`, and Windows hosts
//! forward the system transparency-effects toggle via
//! [`set_prefers_reduced_transparency`]. Surfaces using translucent blur or
//! acrylic fills can query [`prefers_reduced_transparency`] or subscribe to
//! [`ReducedTransparencyState`] changes to fall back to opaque backgrounds.

use std::sync::RwLock;

/// Snapshot of the host OS "Reduce Transparency" accessibility setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReducedTransparencyState {
    /// Whether the user requested reduced transparency / solid surfaces.
    pub enabled: bool,
    /// Monotonically increasing revision bumped whenever `enabled` changes.
    pub revision: u64,
}

impl ReducedTransparencyState {
    /// Default state with reduced transparency disabled.
    pub const fn disabled() -> Self {
        Self {
            enabled: false,
            revision: 0,
        }
    }

    /// Returns `true` when reduced transparency is active.
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Returns `true` if this snapshot is newer than `seen_revision`.
    pub const fn has_changed_since(&self, seen_revision: u64) -> bool {
        self.revision > seen_revision
    }

    /// Returns the effective surface alpha, forcing `1.0` when reduced
    /// transparency is enabled or `translucent_alpha` is non-finite, and
    /// clamping finite values otherwise to `[0.0, 1.0]`.
    pub fn effective_surface_alpha(&self, translucent_alpha: f32) -> f32 {
        if self.enabled || !translucent_alpha.is_finite() {
            1.0
        } else {
            translucent_alpha.clamp(0.0, 1.0)
        }
    }
}

static REDUCED_TRANSPARENCY_STATE: RwLock<ReducedTransparencyState> =
    RwLock::new(ReducedTransparencyState::disabled());

/// Returns the current reduced-transparency state snapshot.
pub fn reduced_transparency_state() -> ReducedTransparencyState {
    REDUCED_TRANSPARENCY_STATE
        .read()
        .map(|guard| *guard)
        .unwrap_or_default()
}

/// Returns `true` when the host OS requests reduced transparency.
pub fn prefers_reduced_transparency() -> bool {
    reduced_transparency_state().enabled
}

/// Updates the host-reported reduced-transparency preference.
///
/// Returns `Some(new_state)` if the boolean value changed (so callers can emit
/// a live change event / request redraw), or `None` if it was unchanged.
pub fn set_prefers_reduced_transparency(enabled: bool) -> Option<ReducedTransparencyState> {
    let mut guard = REDUCED_TRANSPARENCY_STATE.write().ok()?;
    if guard.enabled == enabled {
        return None;
    }
    guard.enabled = enabled;
    guard.revision = guard.revision.saturating_add(1);
    Some(*guard)
}

/// Resets the reduced-transparency preference back to disabled (`revision = 0`).
pub fn clear_prefers_reduced_transparency() {
    if let Ok(mut guard) = REDUCED_TRANSPARENCY_STATE.write() {
        *guard = ReducedTransparencyState::disabled();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn reduced_transparency_state_transitions_and_alpha_fallback() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_prefers_reduced_transparency();
        assert!(!prefers_reduced_transparency());
        assert_eq!(reduced_transparency_state().revision, 0);
        assert!(!reduced_transparency_state().is_enabled());
        assert!(!reduced_transparency_state().has_changed_since(0));
        assert_eq!(
            reduced_transparency_state().effective_surface_alpha(0.65),
            0.65
        );

        // No-op when unchanged.
        assert!(set_prefers_reduced_transparency(false).is_none());

        // Enabling bumps revision and forces opaque fallback.
        let updated = set_prefers_reduced_transparency(true).expect("state should change");
        assert!(updated.enabled);
        assert!(updated.is_enabled());
        assert_eq!(updated.revision, 1);
        assert!(updated.has_changed_since(0));
        assert!(!updated.has_changed_since(1));
        assert!(prefers_reduced_transparency());
        assert_eq!(updated.effective_surface_alpha(0.65), 1.0);

        // Repeated true is a no-op.
        assert!(set_prefers_reduced_transparency(true).is_none());
        assert_eq!(reduced_transparency_state().revision, 1);

        // Disabling bumps revision again.
        let reverted = set_prefers_reduced_transparency(false).expect("state should revert");
        assert!(!reverted.enabled);
        assert_eq!(reverted.revision, 2);
        assert_eq!(reverted.effective_surface_alpha(1.4), 1.0);
        assert_eq!(reverted.effective_surface_alpha(-0.2), 0.0);

        // Non-finite alphas safely fall back to opaque 1.0.
        assert_eq!(reverted.effective_surface_alpha(f32::NAN), 1.0);
        assert_eq!(reverted.effective_surface_alpha(f32::INFINITY), 1.0);
        assert_eq!(reverted.effective_surface_alpha(f32::NEG_INFINITY), 1.0);

        clear_prefers_reduced_transparency();
    }
}
