//! Foldable device posture and hinge/occlusion rect contract (`FoldingFeature`) (#878).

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
