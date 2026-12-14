//! Live pointer dispatch for `.transformable(...)` handles.
//!
//! The paint pass persists one `TransformMarkerState` per marker identity.
//! This module mirrors the knob dispatch: the shared slider entry points hand
//! a press to `begin_transform_drag` first, so a captured handle owns the
//! gesture until release. Move samples update the stored handle through the
//! pure helpers in `transform_drag`; no slider-change event is emitted for a
//! transform gesture.

use super::*;
use crate::{
    dsl_runtime_parity::TransformHandleKind,
    widgets::{
        inspector_helpers::transform_handle_paint::hit_transform_handle_with_transform,
        transform_drag::TransformDragState,
    },
};

impl WidgetRenderer {
    /// Capture a press that lands on any painted transform handle. The
    /// innermost declared marker wins when markers overlap.
    pub(crate) fn begin_transform_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        // A stale gesture must never be silently overwritten by a new press.
        self.active_transform_drag = None;
        let mut found: Option<(crate::view::NodePath, TransformHandleKind)> = None;
        for (identity, state) in &self.transform_markers {
            let Some(kind) = hit_transform_handle_with_transform(
                &state.spec,
                state.bounds,
                x as f32,
                y as f32,
                Some(state.affine()),
            ) else {
                continue;
            };
            let innermost = found
                .as_ref()
                .is_none_or(|(best, _)| identity.segments.len() >= best.segments.len());
            if innermost {
                found = Some((identity.clone(), kind));
            }
        }
        let (identity, kind) = found?;
        let marker = self.transform_markers.get(&identity)?.clone();
        let drag = TransformDragState::capture(&marker, &identity, kind, x, y);
        self.active_transform_drag = Some(drag);
        // Return a target so the host suppresses unrelated drags; the value is
        // deliberately inert (no app-facing slider notification is wanted).
        Some((marker.id, 0.0))
    }

    /// Continue a captured handle gesture, writing the clamped result back to
    /// the persistent per-node state. Returns the new handle's x for callers
    /// that inspect it directly; the shared pointer path ignores it.
    pub(crate) fn update_transform_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        let drag = self.active_transform_drag.take()?;
        let updated = {
            let state = self.transform_markers.get_mut(&drag.identity)?;
            let next = drag.handle_at(x, y, &state.spec);
            let changed = next != state.handle;
            if changed {
                state.handle = next;
            }
            (next, changed, state.id)
        };
        self.active_transform_drag = Some(drag);
        let (next, changed, id) = updated;
        changed.then_some((id, next.x))
    }

    /// Commit a gesture. The state is already persisted on every move, so the
    /// release only needs to drop the capture.
    pub(crate) fn end_transform_drag(&mut self) -> Option<(ViewId, f32)> {
        let drag = self.active_transform_drag.take()?;
        let handle = self.transform_markers.get(&drag.identity)?.handle;
        Some((drag.id, handle.x))
    }

    /// Abort a gesture and restore the press-time handle without an undo.
    pub(crate) fn cancel_transform_drag(&mut self) -> Option<(ViewId, f32)> {
        let drag = self.active_transform_drag.take()?;
        if let Some(state) = self.transform_markers.get_mut(&drag.identity) {
            state.handle = drag.start;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::Viewport,
        dsl_runtime_parity::{TRANSFORMABLE_MARKER, TransformHandle, TransformSpec},
        view::{AccessibilityRole, NodePath, View, ViewTree},
        widgets::{
            inspector_helpers::transform_handle_paint::{HANDLE_SIZE, handle_rect},
            transform_drag::{TransformMarkerState, transform_affine},
        },
    };
    use vello::Scene;

    fn marker_tree() -> ViewTree {
        View::accessible(
            View::Text("transform me".to_owned()).cursor(TRANSFORMABLE_MARKER),
            AccessibilityRole::Group,
            "transformable handles=se,rotate preserve_aspect=true snap_grid=8",
        )
        .build()
        .unwrap()
        .tree
    }

    fn press_point(state: &TransformMarkerState, kind: TransformHandleKind) -> (f64, f64) {
        let [x, y, width, height] = handle_rect(kind, state.bounds);
        (f64::from(x + width * 0.5), f64::from(y + height * 0.5))
    }

    #[test]
    fn drag_persists_in_renderer_state_with_snap() {
        let tree = marker_tree();
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut renderer = WidgetRenderer::default();
        renderer
            .draw(
                &mut Scene::new(),
                &tree,
                Viewport {
                    width: 400,
                    height: 300,
                },
                &mut states,
                &Theme::light(),
                1.0,
            )
            .unwrap();
        assert_eq!(renderer.transform_markers.len(), 1);
        let (identity, start) = renderer.transform_markers.iter().next().unwrap();
        let (identity, initial, bounds) = (identity.clone(), start.clone(), start.bounds);
        assert_eq!(start.spec.snap_grid, Some(8));
        assert!(start.is_default());

        let (px, py) = press_point(start, TransformHandleKind::SouthEast);
        assert!(renderer.begin_slider_drag(px, py).is_some());
        assert!(renderer.active_transform_drag.is_some());
        // A 12px travel snaps the absolute corner position to the 8px grid.
        renderer.update_slider_drag(px + 12.0, py + 4.0);
        renderer.end_slider_drag();
        assert!(renderer.active_transform_drag.is_none());
        let after = renderer
            .transform_markers
            .get(&identity)
            .expect("persisted");
        assert!(
            after.handle != initial.handle,
            "drag must persist: {after:?}"
        );
        assert_eq!(after.handle.x % 8.0, 0.0);
        assert_eq!(after.handle.y % 8.0, 0.0);
        assert!(after.handle.scale > 1.0);
        assert_eq!((bounds[2], bounds[3]), (after.bounds[2], after.bounds[3]));
    }

    fn same_affine(a: vello::kurbo::Affine, b: vello::kurbo::Affine) -> bool {
        a.as_coeffs()
            .iter()
            .zip(b.as_coeffs())
            .all(|(left, right)| (left - right).abs() < 0.02)
    }

    #[test]
    fn dragged_marker_paints_child_subtree_under_the_transform() {
        let tree = marker_tree();
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut renderer = WidgetRenderer::default();
        let viewport = Viewport {
            width: 400,
            height: 300,
        };
        let mut baseline = Scene::new();
        renderer
            .draw(
                &mut baseline,
                &tree,
                viewport,
                &mut states,
                &Theme::light(),
                1.0,
            )
            .unwrap();
        let (identity, start) = renderer.transform_markers.iter().next().unwrap();
        let (identity, start) = (identity.clone(), start.clone());
        let (px, py) = press_point(&start, TransformHandleKind::SouthEast);
        renderer.begin_slider_drag(px, py).expect("handle press");
        renderer.update_slider_drag(px + 80.0, py + 24.0);
        renderer.end_slider_drag();
        let stored = renderer
            .transform_markers
            .get(&identity)
            .expect("state")
            .clone();

        assert!(stored.handle.scale > 1.2, "test needs a visible scale");
        // Vello composes the appended affine into every child transform, so
        // compare against the baseline transforms pre-multiplied by our affine.
        let expected: Vec<_> = baseline
            .encoding()
            .transforms
            .iter()
            .map(|transform| stored.affine() * transform.to_kurbo())
            .collect();
        renderer.invalidate_paint_cache();
        let mut scene = Scene::new();
        renderer
            .draw(
                &mut scene,
                &tree,
                viewport,
                &mut states,
                &Theme::light(),
                1.0,
            )
            .unwrap();
        let match_found = scene.encoding().transforms.iter().any(|actual| {
            expected
                .iter()
                .any(|want| same_affine(actual.to_kurbo(), *want))
        });
        assert!(
            match_found,
            "child scene must carry the stored affine {:?}",
            stored.affine().as_coeffs()
        );
    }

    #[test]
    fn rotate_handle_uses_the_pure_rotation_helper() {
        let marker = TransformMarkerState::new(
            ViewId(3),
            TransformSpec {
                handles: vec![TransformHandleKind::Rotate],
                preserve_aspect: false,
                snap_grid: None,
            },
            TransformHandle::new(10.0, 20.0, 1.0, 0.0),
            [10.0, 20.0, 100.0, 40.0],
        );
        let mut renderer = WidgetRenderer::default();
        let identity = NodePath::default();
        renderer.transform_markers.insert(identity.clone(), marker);
        let (px, py) = press_point(
            renderer.transform_markers.get(&identity).unwrap(),
            TransformHandleKind::Rotate,
        );
        renderer.begin_slider_drag(px, py).expect("rotate press");
        renderer.update_slider_drag(102.0, 40.0);
        renderer.end_slider_drag();
        let angle = renderer.transform_markers[&identity].handle.rotation_deg;
        assert!((angle - 90.0).abs() < 1.0, "rotate produced {angle}");
    }

    #[test]
    fn default_marker_has_no_scene_affine() {
        let spec = TransformSpec {
            handles: vec![TransformHandleKind::SouthEast],
            preserve_aspect: false,
            snap_grid: None,
        };
        let state = TransformMarkerState::new(
            ViewId(4),
            spec,
            TransformHandle::new(0.0, 0.0, 1.0, 0.0),
            [10.0, 20.0, 100.0, 40.0],
        );
        assert!(state.is_default());
        assert_eq!(
            transform_affine(state.handle, (state.origin_x, state.origin_y), state.bounds),
            vello::kurbo::Affine::IDENTITY
        );
        // The handle square itself is 8px regardless of the dragged scale.
        assert_eq!(HANDLE_SIZE, 8.0);
    }

    #[test]
    fn modifier_bag_transformable_persists_drag_and_affine() {
        let tree = View::Card(vec![View::Text("transform me".to_owned())])
            .with_modifiers(crate::view::ModifierBag {
                transformable: Some(crate::widget_markers::TransformableMarker {
                    handles: vec!["se".to_owned(), "rotate".to_owned()],
                    preserve_aspect: true,
                    snap_grid: Some(8),
                }),
                ..Default::default()
            })
            .build()
            .unwrap()
            .tree;
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut renderer = WidgetRenderer::default();
        renderer
            .draw(
                &mut Scene::new(),
                &tree,
                Viewport {
                    width: 400,
                    height: 300,
                },
                &mut states,
                &Theme::light(),
                1.0,
            )
            .unwrap();
        assert_eq!(renderer.transform_markers.len(), 1);
        let (identity, start) = renderer.transform_markers.iter().next().unwrap();
        let (identity, initial) = (identity.clone(), start.clone());
        let (px, py) = press_point(start, TransformHandleKind::SouthEast);
        assert!(renderer.begin_slider_drag(px, py).is_some());
        renderer.update_slider_drag(px + 16.0, py + 8.0);
        renderer.end_slider_drag();
        let after = renderer
            .transform_markers
            .get(&identity)
            .expect("persisted");
        assert_ne!(after.handle, initial.handle);
        assert!(!after.is_default());
    }
}
