//! Soft keyboard (IME) viewport inset reporting for mobile and embedded hosts (#811).
//!
//! Mirrors [`crate::platform::safe_area_insets`]: Android Kotlin/JNI hosts push
//! `WindowInsets.Type.ime()` heights and iOS hosts push keyboard frame overlap
//! through [`set_soft_keyboard_inset`]. Bottom-anchored sheets, toolbars, and
//! scroll views can read [`soft_keyboard_inset`] or apply
//! [`SoftKeyboardInset::apply_to_viewport_insets`] to stay clear of the
//! on-screen keyboard without double-counting the bottom safe area.

use std::sync::RwLock;

/// Current on-screen soft keyboard occlusion reported by the host platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SoftKeyboardInset {
    /// Height occluded at the bottom edge of the viewport, in logical pixels.
    pub height: u32,
    /// Duration of the OS keyboard show/hide transition in milliseconds.
    pub animation_duration_ms: u32,
    /// Whether the soft keyboard is currently visible (`height > 0`).
    pub visible: bool,
}

impl SoftKeyboardInset {
    /// A hidden keyboard state with zero occlusion.
    pub const fn hidden() -> Self {
        Self {
            height: 0,
            animation_duration_ms: 0,
            visible: false,
        }
    }

    /// Create a keyboard inset from logical pixel height and animation duration.
    pub const fn new(height: u32, animation_duration_ms: u32) -> Self {
        Self {
            height,
            animation_duration_ms,
            visible: height > 0,
        }
    }

    /// Returns `true` when the soft keyboard is visible with non-zero height.
    #[must_use]
    pub const fn is_visible(self) -> bool {
        self.visible && self.height > 0
    }

    /// Signed height change relative to `previous` (positive when growing).
    #[must_use]
    pub const fn height_delta(self, previous: Self) -> i64 {
        self.height as i64 - previous.height as i64
    }

    /// Combined bottom inset that avoids double-counting the OS home indicator
    /// / navigation bar band when the soft keyboard covers it.
    pub fn effective_bottom_inset(&self, safe_area_bottom: u32) -> u32 {
        self.height.max(safe_area_bottom)
    }

    /// Apply this keyboard inset to viewport [`crate::view::EdgeInsets`].
    pub fn apply_to_viewport_insets(
        &self,
        insets: crate::view::EdgeInsets,
    ) -> crate::view::EdgeInsets {
        crate::view::EdgeInsets {
            bottom: self.effective_bottom_inset(insets.bottom),
            ..insets
        }
    }
}

static SOFT_KEYBOARD_INSET: RwLock<SoftKeyboardInset> = RwLock::new(SoftKeyboardInset::hidden());

/// Returns the most recently reported soft keyboard inset, or zero when hidden
/// or unavailable on the current platform.
pub fn soft_keyboard_inset() -> SoftKeyboardInset {
    SOFT_KEYBOARD_INSET
        .read()
        .map(|guard| *guard)
        .unwrap_or_default()
}

/// Updates the host-reported soft keyboard inset (for example from an Android
/// `WindowInsets.Type.ime()` listener or iOS `UIKeyboardWillChangeFrameNotification`).
pub fn set_soft_keyboard_inset(inset: SoftKeyboardInset) {
    if let Ok(mut guard) = SOFT_KEYBOARD_INSET.write() {
        *guard = SoftKeyboardInset::new(inset.height, inset.animation_duration_ms);
    }
}

/// Resets the soft keyboard inset back to hidden (`height = 0`).
pub fn clear_soft_keyboard_inset() {
    if let Ok(mut guard) = SOFT_KEYBOARD_INSET.write() {
        *guard = SoftKeyboardInset::hidden();
    }
}

/// Convert an Android `WindowInsets.Type.ime().bottom` value (in physical
/// pixels) to logical pixels using the display density DPI (defaulting to
/// 160 dpi / 1.0x when unavailable). Negative or invalid inputs clamp to `0`.
pub fn android_ime_inset_from_pixels(ime_bottom_px: i32, density_dpi: Option<i32>) -> u32 {
    if ime_bottom_px <= 0 {
        return 0;
    }
    let scale = density_dpi
        .filter(|dpi| *dpi > 0)
        .map(|dpi| f64::from(dpi) / 160.0)
        .unwrap_or(1.0);
    let logical = (f64::from(ime_bottom_px) / scale).round();
    if logical.is_finite() && logical > 0.0 {
        logical.min(f64::from(u32::MAX)) as u32
    } else {
        0
    }
}

/// Compute the logical-point bottom occlusion of an iOS keyboard frame inside a
/// window of `window_height_pt`. Handles docked, dismissed, and partially
/// off-screen frames; non-finite or non-positive inputs fail closed to `0`.
pub fn ios_keyboard_inset_from_frame(
    window_height_pt: f64,
    keyboard_min_y_pt: f64,
    keyboard_height_pt: f64,
) -> u32 {
    if !window_height_pt.is_finite()
        || !keyboard_min_y_pt.is_finite()
        || !keyboard_height_pt.is_finite()
        || window_height_pt <= 0.0
        || keyboard_height_pt <= 0.0
    {
        return 0;
    }
    let keyboard_max_y_pt = keyboard_min_y_pt + keyboard_height_pt;
    // Floating keyboards detached above the window's bottom edge do not occlude it.
    if keyboard_max_y_pt < window_height_pt {
        return 0;
    }
    let overlap_bottom = keyboard_max_y_pt.min(window_height_pt);
    let overlap_top = keyboard_min_y_pt.max(0.0);
    let overlap = (overlap_bottom - overlap_top).max(0.0);
    let rounded = overlap.round();
    if rounded.is_finite() && rounded > 0.0 {
        rounded.min(f64::from(u32::MAX)) as u32
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn keyboard_inset_state_and_safe_area_combination() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_soft_keyboard_inset();
        assert_eq!(soft_keyboard_inset(), SoftKeyboardInset::hidden());

        set_soft_keyboard_inset(SoftKeyboardInset::new(320, 250));
        let current = soft_keyboard_inset();
        assert!(current.visible);
        assert_eq!(current.height, 320);
        assert_eq!(current.animation_duration_ms, 250);

        let safe = crate::view::EdgeInsets {
            top: 44,
            right: 0,
            bottom: 34,
            left: 0,
        };
        let combined = current.apply_to_viewport_insets(safe);
        assert_eq!(combined.top, 44);
        assert_eq!(combined.bottom, 320);

        // When keyboard is hidden, safe area bottom is preserved.
        clear_soft_keyboard_inset();
        assert_eq!(
            soft_keyboard_inset().apply_to_viewport_insets(safe).bottom,
            34
        );
    }

    #[test]
    fn android_and_ios_keyboard_inset_conversions() {
        // Android xxhdpi (480 dpi = 3.0x): 960px -> 320dp
        assert_eq!(android_ime_inset_from_pixels(960, Some(480)), 320);
        assert_eq!(android_ime_inset_from_pixels(300, None), 300);
        assert_eq!(android_ime_inset_from_pixels(300, Some(0)), 300);
        assert_eq!(android_ime_inset_from_pixels(-50, Some(480)), 0);
        assert_eq!(android_ime_inset_from_pixels(0, Some(480)), 0);

        // iOS docked keyboard: window 844pt, keyboard y=508, h=336 -> 336pt overlap
        assert_eq!(ios_keyboard_inset_from_frame(844.0, 508.0, 336.0), 336);
        // Floating keyboard detached from bottom edge -> 0 bottom occlusion
        assert_eq!(ios_keyboard_inset_from_frame(844.0, 350.0, 260.0), 0);
        // Dismissed keyboard off-screen below window -> 0
        assert_eq!(ios_keyboard_inset_from_frame(844.0, 844.0, 336.0), 0);
        // Partially animating in -> partial overlap
        assert_eq!(ios_keyboard_inset_from_frame(844.0, 700.0, 336.0), 144);
        // Non-finite or degenerate inputs fail closed to 0
        assert_eq!(ios_keyboard_inset_from_frame(f64::NAN, 500.0, 300.0), 0);
        assert_eq!(ios_keyboard_inset_from_frame(844.0, 500.0, 0.0), 0);
        assert_eq!(ios_keyboard_inset_from_frame(0.0, 0.0, 300.0), 0);

        let hidden = SoftKeyboardInset::new(0, 120);
        let shown = SoftKeyboardInset::new(320, 250);
        assert!(!hidden.is_visible());
        assert!(shown.is_visible());
        assert_eq!(shown.height_delta(hidden), 320);
        assert_eq!(hidden.height_delta(shown), -320);
    }
}
