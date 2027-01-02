//! Persistent state and scene transform for `.transformable(...)` markers.
//!
//! A lowered marker is a `Cursor` node carrying a `TransformSpec` in its
//! accessibility name. The paint pass seeds one `TransformMarkerState` per
//! marker identity here; pointer drags update that state through the pure
//! `TransformHandle` helpers, and the next paint wraps only the marker's child
//! subtree in the resulting Vello affine. With no drag the affine is identity
//! and the frame is byte-for-byte the old one.

use super::*;
use crate::{
    dsl_runtime_parity::{
        TransformHandle, TransformHandleKind, TransformSpec, finite_or, normalize_angle,
    },
    view::{NodePath, ViewId, ViewNode},
};

/// Persistent, per-marker state. Origin is the position the marker had when it
/// was first painted: `TransformHandle.x/y` store absolute (grid-snapped)
/// coordinates, so the scene delta is `handle - origin`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TransformMarkerState {
    pub(crate) id: ViewId,
    pub(crate) spec: TransformSpec,
    pub(crate) handle: TransformHandle,
    pub(crate) origin_x: f32,
    pub(crate) origin_y: f32,
    pub(crate) bounds: [f32; 4],
}

impl TransformMarkerState {
    pub(crate) fn new(
        id: ViewId,
        spec: TransformSpec,
        handle: TransformHandle,
        bounds: [f32; 4],
    ) -> Self {
        Self {
            id,
            spec,
            handle,
            origin_x: handle.x,
            origin_y: handle.y,
            bounds,
        }
    }

    /// True while no drag has changed this marker; its scene affine is identity.
    pub(crate) fn is_default(&self) -> bool {
        self.handle.x == self.origin_x
            && self.handle.y == self.origin_y
            && self.handle.scale == 1.0
            && self.handle.rotation_deg == 0.0
    }

    /// Translate + rotate + scale around the node centre.
    pub(crate) fn affine(&self) -> Affine {
        transform_affine(self.handle, (self.origin_x, self.origin_y), self.bounds)
    }
}

/// Build the scene affine for one stored handle. Translation is relative to
/// the marker's original position; scale and rotation pivot on its centre.
pub(crate) fn transform_affine(
    handle: TransformHandle,
    origin: (f32, f32),
    bounds: [f32; 4],
) -> Affine {
    let [x, y, width, height] = bounds;
    let cx = f64::from(finite_or(x + width * 0.5, 0.0));
    let cy = f64::from(finite_or(y + height * 0.5, 0.0));
    let dx = f64::from(handle.x - origin.0);
    let dy = f64::from(handle.y - origin.1);
    Affine::translate((cx + dx, cy + dy))
        * Affine::rotate(f64::from(handle.rotation_deg).to_radians())
        * Affine::scale(f64::from(handle.scale))
        * Affine::translate((-cx, -cy))
}

/// Pure radial position of a pointer sample relative to a centre, in degrees.
fn pointer_angle(x: f64, y: f64, center: (f64, f64)) -> f64 {
    (y - center.1).atan2(x - center.0).to_degrees()
}

/// Scale factor for a corner drag. A square node uses the radial distance
/// ratio; `preserve_aspect` also forces the uniform radial mapping, while a
/// non-square node without it averages independent axis ratios (the stored
/// handle still has one uniform scale field).
fn drag_scale_factor(
    start_axis: (f64, f64),
    center: (f64, f64),
    x: f64,
    y: f64,
    preserve_aspect: bool,
) -> f32 {
    let dx = x - center.0;
    let dy = y - center.1;
    let start_len = start_axis.0.hypot(start_axis.1).max(1.0);
    let radial = dx.hypot(dy) / start_len;
    let factor = if !preserve_aspect && start_axis.0.abs() >= 1.0 && start_axis.1.abs() >= 1.0 {
        ((dx / start_axis.0).abs() + (dy / start_axis.1).abs()) * 0.5
    } else {
        radial
    };
    let factor = if factor.is_finite() { factor } else { 1.0 };
    let factor = factor as f32;
    if factor > 0.0 {
        factor.clamp(0.01, 100.0)
    } else {
        1.0
    }
}

/// Captured pointer gesture. Every move maps from the press sample against
/// this immutable snapshot, so samples never accumulate rounding drift.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TransformDragState {
    pub(crate) identity: NodePath,
    pub(crate) id: ViewId,
    pub(crate) kind: TransformHandleKind,
    pub(crate) start: TransformHandle,
    pub(crate) pointer: (f64, f64),
    pub(crate) center: (f64, f64),
    pub(crate) start_axis: (f64, f64),
    pub(crate) start_angle: f64,
}

impl TransformDragState {
    pub(crate) fn capture(
        marker: &TransformMarkerState,
        identity: &NodePath,
        kind: TransformHandleKind,
        x: f64,
        y: f64,
    ) -> Self {
        let [bx, by, width, height] = marker.bounds;
        let center = (f64::from(bx + width * 0.5), f64::from(by + height * 0.5));
        Self {
            identity: identity.clone(),
            id: marker.id,
            kind,
            start: marker.handle,
            pointer: (x, y),
            center,
            start_axis: (x - center.0, y - center.1),
            start_angle: pointer_angle(x, y, center),
        }
    }

    /// Map a pointer sample to a fresh clamped handle state.
    pub(crate) fn handle_at(&self, x: f64, y: f64, spec: &TransformSpec) -> TransformHandle {
        if self.kind == TransformHandleKind::Rotate {
            let angle = pointer_angle(x, y, self.center) - self.start_angle;
            return self.start.rotated(normalize_angle(angle as f32));
        }
        let dx = if (x - self.pointer.0).is_finite() {
            x - self.pointer.0
        } else {
            0.0
        };
        let dy = if (y - self.pointer.1).is_finite() {
            y - self.pointer.1
        } else {
            0.0
        };
        let translated = self.start.translated(dx as f32, dy as f32, spec);
        let factor = drag_scale_factor(self.start_axis, self.center, x, y, spec.preserve_aspect);
        translated.scaled(factor)
    }
}

pub(crate) struct TransformableChildrenArgs<'a> {
    pub(crate) scene: &'a mut Scene,
    pub(crate) transform: Option<Affine>,
    pub(crate) layout: &'a LayoutTree,
    pub(crate) node: &'a ViewNode,
    pub(crate) states: &'a mut ViewStateStore,
    pub(crate) theme: &'a Theme,
    pub(crate) assets: &'a AssetStore,
    pub(crate) state_context: &'a StateContext,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) canvas: &'a mut dyn crate::app::CanvasSlotDispatch,
}

impl WidgetRenderer {
    /// Publish/repair a marker's metadata at paint time without discarding a
    /// handle persisted from an earlier drag. An untouched marker follows new
    /// layout bounds so its first drag starts from the live geometry.
    pub(crate) fn sync_transform_marker(
        &mut self,
        id: ViewId,
        identity: &NodePath,
        spec: TransformSpec,
        seed: TransformHandle,
        bounds: [f32; 4],
    ) -> TransformMarkerState {
        let entry = self
            .transform_markers
            .entry(identity.clone())
            .or_insert_with(|| TransformMarkerState::new(id, spec.clone(), seed, bounds));
        entry.id = id;
        entry.spec = spec;
        entry.bounds = bounds;
        if entry.is_default() {
            entry.origin_x = seed.x;
            entry.origin_y = seed.y;
            entry.handle = seed;
        }
        entry.clone()
    }

    /// Paint only the wrapped child subtree, optionally under a scene affine.
    /// The marker's own handle squares stay outside this call so they remain
    /// fixed affordances while the content moves beneath them.
    pub(crate) fn paint_transformable_children(
        &mut self,
        args: TransformableChildrenArgs<'_>,
    ) -> Result<(), String> {
        let TransformableChildrenArgs {
            scene,
            transform,
            layout,
            node,
            states,
            theme,
            assets,
            state_context,
            x,
            y,
            canvas,
        } = args;
        let Some(transform) = transform.filter(|t| *t != Affine::IDENTITY) else {
            for child in &node.children {
                self.paint_node(
                    scene,
                    layout,
                    child,
                    states,
                    theme,
                    assets,
                    state_context,
                    x,
                    y,
                    canvas,
                )?;
            }
            return Ok(());
        };
        let mut child_scene = Scene::new();
        let previous = self.paint_transform;
        self.paint_transform = previous * transform;
        let result = (|| -> Result<(), String> {
            for child in &node.children {
                self.paint_node(
                    &mut child_scene,
                    layout,
                    child,
                    states,
                    theme,
                    assets,
                    state_context,
                    x,
                    y,
                    canvas,
                )?;
            }
            Ok(())
        })();
        self.paint_transform = previous;
        result?;
        scene.append(&child_scene, Some(transform));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsl_runtime_parity::{MAX_TRANSFORM_SCALE, MIN_TRANSFORM_SCALE};

    fn spec(grid: Option<u32>) -> TransformSpec {
        TransformSpec {
            handles: vec![TransformHandleKind::SouthEast],
            preserve_aspect: true,
            snap_grid: grid,
        }
    }

    #[test]
    fn affine_is_identity_for_an_undragged_marker() {
        let state = TransformMarkerState::new(
            ViewId(1),
            spec(None),
            TransformHandle::new(10.0, 20.0, 1.0, 0.0),
            [10.0, 20.0, 100.0, 40.0],
        );
        assert!(state.is_default());
        assert_eq!(state.affine(), Affine::IDENTITY);
    }

    #[test]
    fn affine_translates_scales_and_rotates_about_the_center() {
        let state = TransformMarkerState::new(
            ViewId(1),
            spec(None),
            TransformHandle::new(10.0, 20.0, 1.0, 0.0),
            [10.0, 20.0, 100.0, 40.0],
        );
        let moved = TransformHandle::new(26.0, 20.0, 2.0, 90.0);
        let affine = transform_affine(moved, (10.0, 20.0), state.bounds);
        // The centre is fixed under scale+rotate; only the +16px translation moves it.
        let center = affine * vello::kurbo::Point::new(60.0, 40.0);
        assert!((center.x - 76.0).abs() < 1e-6, "{center:?}");
        assert!((center.y - 40.0).abs() < 1e-6, "{center:?}");
        let corner = affine * vello::kurbo::Point::new(10.0, 20.0);
        // The top-left corner swings to the lower-right of the pivot after a
        // clockwise 90° turn in Vello's Y-down space (vectors: (-50,-20) -> (40,-100)).
        assert!(corner.x > 76.0 && corner.y < 40.0, "{corner:?}");
    }

    #[test]
    fn corner_drag_updates_handle_with_snap_and_scale() {
        let marker = TransformMarkerState::new(
            ViewId(1),
            spec(Some(8)),
            TransformHandle::new(10.0, 20.0, 1.0, 0.0),
            [10.0, 20.0, 100.0, 40.0],
        );
        // Press on the south-east corner, then travel outward by (11, 5).
        let drag = TransformDragState::capture(
            &marker,
            &NodePath::default(),
            TransformHandleKind::SouthEast,
            110.0,
            60.0,
        );
        let next = drag.handle_at(121.0, 65.0, &marker.spec);
        assert_eq!(next.x, 24.0, "absolute x snaps to the 8px grid");
        assert_eq!(next.y, 24.0, "absolute y snaps to the 8px grid");
        assert!(next.scale > 1.0 && next.scale <= MAX_TRANSFORM_SCALE);
        assert_eq!(next.rotation_deg, 0.0);
        // Stray total travel that collapses the node stays inside the clamp.
        let collapsed = drag.handle_at(60.0, 40.0, &marker.spec);
        assert!(collapsed.scale >= MIN_TRANSFORM_SCALE);
    }

    #[test]
    fn preserve_aspect_selects_radial_over_averaged_axis_scaling() {
        let marker = TransformMarkerState::new(
            ViewId(2),
            spec(None),
            TransformHandle::new(10.0, 20.0, 1.0, 0.0),
            [10.0, 20.0, 100.0, 40.0],
        );
        let drag = TransformDragState::capture(
            &marker,
            &NodePath::default(),
            TransformHandleKind::SouthEast,
            110.0,
            60.0,
        );
        let mut uniform = marker.spec.clone();
        uniform.preserve_aspect = true;
        let mut averaged = uniform.clone();
        averaged.preserve_aspect = false;
        let radial = drag.handle_at(110.0, 80.0, &uniform).scale;
        let axes = drag.handle_at(110.0, 80.0, &averaged).scale;
        assert!(axes > radial, "radial {radial}, axis average {axes}");
    }

    #[test]
    fn rotate_drag_wraps_through_the_pure_helper() {
        let marker = TransformMarkerState::new(
            ViewId(1),
            spec(None),
            TransformHandle::new(10.0, 20.0, 1.0, 0.0),
            [10.0, 20.0, 100.0, 40.0],
        );
        let drag = TransformDragState::capture(
            &marker,
            &NodePath::default(),
            TransformHandleKind::Rotate,
            60.0,
            8.0,
        );
        let next = drag.handle_at(102.0, 40.0, &marker.spec);
        assert!((next.rotation_deg - 90.0).abs() < 1e-3, "{next:?}");
        assert_eq!((next.x, next.y), (10.0, 20.0));
    }
}
