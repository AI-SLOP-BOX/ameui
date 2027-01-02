//! Foldable device posture and hinge/occlusion rect contract (`FoldingFeature`) (#878).
//!
//! Android Jetpack WindowManager `FoldingFeature` updates are forwarded to
//! [`set_foldable_state`] by `kotlin/android/AmeFoldable.kt`. iOS and desktop
//! hosts keep [`DevicePosture::Unknown`] with no occlusion rects.

use std::sync::RwLock;

/// Posture reported by foldable devices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DevicePosture {
    #[default]
    Unknown,
    Flat,
    HalfOpened,
}

/// Display-level foldable hinge and occlusion state beyond flat `EdgeInsets`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FoldableState {
    pub posture: DevicePosture,
    /// Occluded hinge rects `[x, y, width, height]` in logical pixels.
    pub occlusion_rects: Vec<[f32; 4]>,
}

static FOLDABLE_STATE: RwLock<FoldableState> = RwLock::new(FoldableState {
    posture: DevicePosture::Unknown,
    occlusion_rects: Vec::new(),
});

/// Returns a snapshot of the current foldable posture and occlusion rects.
#[must_use]
pub fn foldable_state() -> FoldableState {
    FOLDABLE_STATE
        .read()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

/// Updates the process-wide foldable state.
///
/// Returns `true` when the state changed and triggers viewport/layout
/// invalidation so split-pane layouts can reflow around the hinge.
pub fn set_foldable_state(state: FoldableState) -> bool {
    let changed = if let Ok(mut guard) = FOLDABLE_STATE.write() {
        let changed = *guard != state;
        if changed {
            *guard = state;
        }
        changed
    } else {
        false
    };
    if changed {
        super::safe_area_events::notify_viewport_insets_changed();
    }
    changed
}

/// Converts Android physical-pixel bounds into logical-pixel
/// `[x, y, width, height]` rects for the given display density.
#[must_use]
pub fn android_bounds_to_logical(bounds: [f32; 4], density: f32) -> [f32; 4] {
    let density = if density.is_finite() && density > 0.0 {
        density
    } else {
        1.0
    };
    let mut out = [0.0; 4];
    for (index, value) in bounds.iter().enumerate() {
        let scaled = if value.is_finite() {
            *value / density
        } else {
            0.0
        };
        out[index] = scaled;
    }
    out
}

/// Maps Android `FoldingFeature.State` (`HALF_OPENED` / `FLAT`) to posture.
#[must_use]
pub const fn posture_from_android_state(half_opened: bool, flat: bool) -> DevicePosture {
    if half_opened {
        DevicePosture::HalfOpened
    } else if flat {
        DevicePosture::Flat
    } else {
        DevicePosture::Unknown
    }
}

/// C-ABI bridge used by the Android `FoldingFeature` observer: reports posture
/// (0 = unknown, 1 = flat, 2 = half-opened) and one logical-pixel hinge rect.
#[unsafe(no_mangle)]
pub extern "C" fn ame_foldable_report(posture: i32, x: f32, y: f32, width: f32, height: f32) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let posture = match posture {
            1 => DevicePosture::Flat,
            2 => DevicePosture::HalfOpened,
            _ => DevicePosture::Unknown,
        };
        let occlusion_rects =
            if width > 0.0 && height > 0.0 && [x, y, width, height].iter().all(|v| v.is_finite()) {
                vec![[x, y, width, height]]
            } else {
                Vec::new()
            };
        let _ = set_foldable_state(FoldableState {
            posture,
            occlusion_rects,
        });
    }));
}

/// Returns `true` when two `[x, y, width, height]` rectangles are finite,
/// have positive size, and overlap with positive area.
pub fn rects_intersect(a: [f32; 4], b: [f32; 4]) -> bool {
    if !a.iter().all(|v| v.is_finite()) || !b.iter().all(|v| v.is_finite()) {
        return false;
    }
    if a[2] <= 0.0 || a[3] <= 0.0 || b[2] <= 0.0 || b[3] <= 0.0 {
        return false;
    }
    let a_right = a[0] + a[2];
    let a_bottom = a[1] + a[3];
    let b_right = b[0] + b[2];
    let b_bottom = b[1] + b[3];
    a[0] < b_right && a_right > b[0] && a[1] < b_bottom && a_bottom > b[1]
}

impl FoldableState {
    /// Returns `true` when the device posture is half-opened (tabletop / book mode).
    #[must_use]
    pub const fn is_half_opened(&self) -> bool {
        matches!(self.posture, DevicePosture::HalfOpened)
    }

    /// Returns `true` when any hinge/occlusion region is reported.
    #[must_use]
    pub fn has_occlusion(&self) -> bool {
        !self.occlusion_rects.is_empty()
    }

    /// Returns the first hinge/occlusion rect intersecting `rect`, if any.
    pub fn first_blocking_hinge(&self, rect: [f32; 4]) -> Option<[f32; 4]> {
        self.occlusion_rects
            .iter()
            .copied()
            .find(|hinge| rects_intersect(*hinge, rect))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_hinge_overlap() {
        let state = FoldableState {
            posture: DevicePosture::HalfOpened,
            occlusion_rects: vec![[390.0, 0.0, 20.0, 800.0]],
        };
        assert!(state.is_half_opened());
        assert!(state.has_occlusion());
        assert_eq!(
            state.first_blocking_hinge([100.0, 100.0, 200.0, 200.0]),
            None
        );
        assert_eq!(
            state.first_blocking_hinge([350.0, 100.0, 100.0, 100.0]),
            Some([390.0, 0.0, 20.0, 800.0])
        );
        // Non-positive or non-finite rects must not report overlap.
        assert!(!rects_intersect(
            [390.0, 0.0, 20.0, 800.0],
            [395.0, 10.0, 0.0, 10.0]
        ));
        assert!(!rects_intersect(
            [390.0, 0.0, 20.0, 800.0],
            [f32::NAN, 0.0, 10.0, 10.0]
        ));
    }
}

#[cfg(test)]
mod global_state_tests {
    use super::*;

    #[test]
    fn global_foldable_state_updates_and_invalidates() {
        let _ = set_foldable_state(FoldableState::default());
        let half_open = FoldableState {
            posture: DevicePosture::HalfOpened,
            occlusion_rects: vec![[390.0, 0.0, 20.0, 800.0]],
        };
        assert!(set_foldable_state(half_open.clone()));
        assert!(!set_foldable_state(half_open.clone()));
        assert_eq!(foldable_state(), half_open);
        assert!(set_foldable_state(FoldableState::default()));
        assert_eq!(foldable_state().posture, DevicePosture::Unknown);

        ame_foldable_report(2, 0.0, 0.0, f32::INFINITY, 100.0);
        let reported = foldable_state();
        assert_eq!(reported.posture, DevicePosture::HalfOpened);
        assert!(reported.occlusion_rects.is_empty());
        ame_foldable_report(2, 0.0, 0.0, 10.0, f32::NAN);
        assert!(foldable_state().occlusion_rects.is_empty());
        ame_foldable_report(1, 1.0, 2.0, 20.0, 800.0);
        assert_eq!(
            foldable_state(),
            FoldableState {
                posture: DevicePosture::Flat,
                occlusion_rects: vec![[1.0, 2.0, 20.0, 800.0]],
            }
        );
        let _ = set_foldable_state(FoldableState::default());
    }

    #[test]
    fn android_bounds_are_scaled_and_posture_mapped() {
        assert_eq!(
            android_bounds_to_logical([100.0, 0.0, 40.0, 800.0], 2.0),
            [50.0, 0.0, 20.0, 400.0]
        );
        assert_eq!(
            android_bounds_to_logical([10.0, 20.0, 30.0, 40.0], 0.0),
            [10.0, 20.0, 30.0, 40.0]
        );
        assert_eq!(
            posture_from_android_state(true, false),
            DevicePosture::HalfOpened
        );
        assert_eq!(posture_from_android_state(false, true), DevicePosture::Flat);
        assert_eq!(
            posture_from_android_state(false, false),
            DevicePosture::Unknown
        );
    }
}
