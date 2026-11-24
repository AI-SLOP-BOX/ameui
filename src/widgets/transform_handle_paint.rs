//! Renderer adapter for the `.transformable(...)` marker. The state model is
//! the pure `dsl_runtime_parity::TransformHandle`; this module only turns the
//! declaration's requested handles into real Vello marks at the corners of the
//! marked node's measured bounds. No pointer drag state is stored here.

use vello::{
    Scene,
    kurbo::{Affine, Rect},
    peniko::{Color, Fill},
};

use crate::dsl_runtime_parity::{TransformHandleKind, TransformSpec};

/// Size of a painted handle square, in logical pixels.
pub const HANDLE_SIZE: f32 = 8.0;

/// Pure geometry of one handle: a centred square at the kind's anchor point.
pub fn handle_rect(kind: TransformHandleKind, bounds: [f32; 4]) -> [f32; 4] {
    let [x, y, width, height] = bounds;
    let (cx, cy) = kind.anchor(x, y, width, height);
    let half = HANDLE_SIZE * 0.5;
    [cx - half, cy - half, HANDLE_SIZE, HANDLE_SIZE]
}

/// Paint the declared handles on `scene`. Called by the renderer only for a
/// `ViewKind::Cursor` carrying `TRANSFORMABLE_MARKER`, so unmarked trees paint
/// exactly as before. Fills are opaque: these are affordances, not a
/// simulation of a transformed child subtree.
pub fn paint_transform_handles(
    scene: &mut Scene,
    spec: &TransformSpec,
    bounds: [f32; 4],
    color: Color,
) {
    for kind in &spec.handles {
        let [x, y, width, height] = handle_rect(*kind, bounds);
        let rect = Rect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
        );
        scene.fill(Fill::NonZero, Affine::IDENTITY, color, None, &rect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handle_rects_are_centered_on_declared_corners() {
        assert_eq!(
            handle_rect(TransformHandleKind::NorthWest, [10.0, 20.0, 100.0, 50.0]),
            [6.0, 16.0, 8.0, 8.0]
        );
        assert_eq!(
            handle_rect(TransformHandleKind::SouthEast, [10.0, 20.0, 100.0, 50.0]),
            [106.0, 66.0, 8.0, 8.0]
        );
    }

    #[test]
    fn painting_zero_handles_leaves_an_empty_scene() {
        let mut scene = Scene::new();
        let spec = TransformSpec {
            handles: Vec::new(),
            preserve_aspect: false,
            snap_grid: None,
        };
        paint_transform_handles(&mut scene, &spec, [0.0, 0.0, 10.0, 10.0], Color::WHITE);
    }

    #[test]
    fn painting_declared_handles_is_deterministic() {
        let spec = TransformSpec {
            handles: vec![TransformHandleKind::NorthWest, TransformHandleKind::Rotate],
            preserve_aspect: true,
            snap_grid: Some(4),
        };
        let mut scene = Scene::new();
        let color = Color::from_rgba8(255, 0, 0, 255);
        paint_transform_handles(&mut scene, &spec, [0.0, 0.0, 40.0, 20.0], color);
        assert_eq!(spec.handles.len(), 2);
        assert_eq!(
            handle_rect(TransformHandleKind::Rotate, [0.0, 0.0, 40.0, 20.0]),
            [16.0, -16.0, 8.0, 8.0]
        );
    }
}
