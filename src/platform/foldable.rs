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

/// Returns `true` when two `[x, y, width, height]` rectangles overlap with positive area.
pub fn rects_intersect(a: [f32; 4], b: [f32; 4]) -> bool {
    let a_right = a[0] + a[2];
    let a_bottom = a[1] + a[3];
    let b_right = b[0] + b[2];
    let b_bottom = b[1] + b[3];
    a[0] < b_right && a_right > b[0] && a[1] < b_bottom && a_bottom > b[1]
}

impl FoldableState {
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
        assert_eq!(
            state.first_blocking_hinge([100.0, 100.0, 200.0, 200.0]),
            None
        );
        assert_eq!(
            state.first_blocking_hinge([350.0, 100.0, 100.0, 100.0]),
            Some([390.0, 0.0, 20.0, 800.0])
        );
    }
}
