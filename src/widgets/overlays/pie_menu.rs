//! Radial / pie-menu item geometry (REQ-459).
//!
//! A radial menu lays its items out on a circle around a center point, and a
//! flick gesture selects whichever item the release direction points at. All
//! four operations below are pure numeric transforms: item angles, item
//! positions on the circle, a flick delta -> direction angle, and a direction
//! angle -> nearest item index. Keeping them stateless lets the math stay on
//! the host side without any view-tree or renderer state.
//!
//! The geometry functions below are consumed by the live pencil renderer:
//! `paint_pie_menu` lays out sectors and labels, and the renderer's flick
//! selection maps a pointer release direction to an item index.

use std::f32::consts::{FRAC_PI_2, TAU};

use crate::view::{NodePath, ViewId};

/// Evenly spaced item angles in radians, starting at `-PI/2` (the top of the
/// circle in screen coordinates, where positive Y points down).
///
/// For `count` items the slot width is `TAU / count`, so item `i` sits at
/// `-PI/2 + i * TAU / count`. Semantics:
/// - `count == 0` yields an empty vector (no division by zero).
/// - `count == 1` yields a single item at `-PI/2`.
/// - The result is deterministic and contains only finite values for any
///   finite `count`; no state or rounding is shared between calls.
pub(crate) fn pie_item_angles(count: usize) -> Vec<f32> {
    if count == 0 {
        return Vec::new();
    }
    let step = TAU / count as f32;
    let start = -FRAC_PI_2;
    (0..count).map(|i| start + i as f32 * step).collect()
}

/// Position of an item placed at `angle` on a circle of `radius` around
/// `(cx, cy)`, using screen coordinates (positive Y down).
///
/// This is the exact inverse of the layout used by [`pie_item_angles`]: an
/// item at `-PI/2` lands at `(cx, cy - radius)` (the top), one at `0` lands at
/// `(cx + radius, cy)` (the right), and so on. Semantics:
/// - If the center is non-finite, fails closed to `(0.0, 0.0)`.
/// - If the center is finite but the radius or angle is non-finite, returns
///   the center unchanged (a degenerate, zero-length placement).
/// - Otherwise computes `cx + radius * cos(angle), cy + radius * sin(angle)`.
pub(crate) fn pie_item_position(cx: f32, cy: f32, radius: f32, angle: f32) -> (f32, f32) {
    if !cx.is_finite() || !cy.is_finite() {
        return (0.0, 0.0);
    }
    if !radius.is_finite() || !angle.is_finite() {
        return (cx, cy);
    }
    (cx + radius * angle.cos(), cy + radius * angle.sin())
}

/// Direction angle in radians of a flick delta `(dx, dy)`, in the same
/// screen-space convention as [`pie_item_angles`] / [`pie_item_position`].
///
/// A flick "up" has a negative `dy` and maps to `-PI/2` (the top item), a
/// flick "right" has a positive `dx` and maps to `0`, and so on. This is
/// `atan2(dy, dx)`, so feeding it the delta from a point on the circle back
/// through to its item recovers that item's angle. Semantics:
/// - A zero delta yields `0.0` (the right direction), matching `atan2(0, 0)`.
/// - Non-finite input fails closed to `0.0`, never producing NaN.
pub(crate) fn direction_to_angle(dx: f32, dy: f32) -> f32 {
    if !dx.is_finite() || !dy.is_finite() {
        return 0.0;
    }
    dy.atan2(dx)
}

/// Index of the item whose angle is nearest to `angle`, for `count` evenly
/// spaced items laid out by [`pie_item_angles`].
///
/// The offset from the first item direction is reduced into `[0, TAU)` and
/// rounded to the nearest slot. The final modulo folds a round-up at the far
/// end of the circle back to index `0`, so the seam between the last and
/// first items wraps correctly. Item boundaries are the halfway points
/// between adjacent item angles; a direction exactly on a boundary rounds
/// toward the higher index (`f32::round` is half-away-from-zero). Semantics:
/// - `count == 0` (no items) returns `0`.
/// - A non-finite `angle` fails closed to `0`.
/// - `count == 1` always returns `0`.
pub(crate) fn angle_to_index(angle: f32, count: usize) -> usize {
    if count == 0 || !angle.is_finite() {
        return 0;
    }
    let step = TAU / count as f32;
    let offset = (angle + FRAC_PI_2).rem_euclid(TAU);
    let slot = (offset / step).round() as usize;
    slot % count
}

/// Per-frame painted bounds + configuration of one radial menu.
#[derive(Clone)]
pub(crate) struct PieMenuBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: NodePath,
    pub(crate) items: Vec<String>,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) radius: f32,
    pub(crate) cancel_threshold: f32,
    pub(crate) action_id: Option<String>,
    pub(crate) clips: Vec<super::ClipBounds>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

/// Pointer gesture captured on a pie menu between press and release.
#[derive(Clone)]
pub(crate) struct ActivePieMenu {
    pub(crate) identity: NodePath,
    pub(crate) pointer: (f64, f64),
    pub(crate) active_index: Option<usize>,
}

/// Result of a completed flick gesture.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PieMenuPick {
    pub(crate) id: ViewId,
    pub(crate) identity: NodePath,
    pub(crate) action_id: Option<String>,
    pub(crate) index: usize,
    pub(crate) label: String,
}

impl PieMenuBounds {
    fn center(&self) -> (f64, f64) {
        (
            f64::from(self.x) + f64::from(self.width) * 0.5,
            f64::from(self.y) + f64::from(self.height) * 0.5,
        )
    }

    fn handles(&self, x: f64, y: f64) -> bool {
        let (lx, ly) = super::hit_test::paint_local_point(self.paint_transform, x, y);
        if !lx.is_finite() || !ly.is_finite() {
            return false;
        }
        if lx < f64::from(self.x)
            || ly < f64::from(self.y)
            || lx >= f64::from(self.x + self.width)
            || ly >= f64::from(self.y + self.height)
        {
            return false;
        }
        if !self.clips.iter().all(|clip| super::hit_test::contains_clip(clip, x, y)) {
            return false;
        }
        let (cx, cy) = self.center();
        let dx = lx - cx;
        let dy = ly - cy;
        dx * dx + dy * dy <= f64::from(self.radius.max(1.0)).powi(2)
    }
}

fn pie_pointer_index(bounds: &PieMenuBounds, x: f64, y: f64) -> Option<usize> {
    let (lx, ly) = super::hit_test::paint_local_point(bounds.paint_transform, x, y);
    if !lx.is_finite() || !ly.is_finite() {
        return None;
    }
    let (cx, cy) = bounds.center();
    let dx = (lx - cx) as f32;
    let dy = (ly - cy) as f32;
    let distance = dx.hypot(dy);
    if !distance.is_finite() || distance < bounds.cancel_threshold {
        return None;
    }
    Some(angle_to_index(direction_to_angle(dx, dy), bounds.items.len()))
}

impl crate::widgets::WidgetRenderer {
    pub(crate) fn register_pie_menu_bounds(&mut self, bounds: PieMenuBounds) {
        self.pie_menu_bounds.push(bounds);
    }

    /// Arm a flick gesture when the press lands on a painted pie menu.
    pub(crate) fn begin_pie_menu_drag(&mut self, x: f64, y: f64) -> Option<ViewId> {
        let index = (0..self.pie_menu_bounds.len())
            .rev()
            .find(|&index| self.pie_menu_bounds[index].handles(x, y))?;
        let bounds = self.pie_menu_bounds[index].clone();
        self.active_pie_menu = Some(ActivePieMenu {
            identity: bounds.identity.clone(),
            pointer: (x, y),
            active_index: pie_pointer_index(&bounds, x, y),
        });
        self.invalidate_paint_cache();
        Some(bounds.id)
    }

    /// Update the direction highlight while the pointer is down.
    pub(crate) fn update_pie_menu_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(active) = self.active_pie_menu.as_ref() else {
            return false;
        };
        let identity = active.identity.clone();
        let Some(bounds) = self
            .pie_menu_bounds
            .iter()
            .find(|bounds| bounds.identity == identity)
            .cloned()
        else {
            return false;
        };
        let active_index = pie_pointer_index(&bounds, x, y);
        let Some(active) = self.active_pie_menu.as_mut() else {
            return false;
        };
        let changed = active.active_index != active_index || active.pointer != (x, y);
        active.pointer = (x, y);
        active.active_index = active_index;
        if changed {
            self.invalidate_paint_cache();
        }
        changed
    }

    pub(crate) fn pie_menu_drag_active(&self) -> bool {
        self.active_pie_menu.is_some()
    }

    /// Commit a flick. Returns the selected item, or `None` when the release
    /// is inside the cancel threshold (or the gesture is stale).
    pub(crate) fn end_pie_menu_drag(&mut self, x: f64, y: f64) -> Option<PieMenuPick> {
        if self.active_pie_menu.is_none() {
            return None;
        }
        let _ = self.update_pie_menu_drag(x, y);
        let active = self.active_pie_menu.take()?;
        let bounds = self
            .pie_menu_bounds
            .iter()
            .find(|bounds| bounds.identity == active.identity)?
            .clone();
        let index = pie_pointer_index(&bounds, x, y)?;
        let label = bounds
            .items
            .get(index)
            .filter(|label| !label.trim().is_empty())?
            .clone();
        self.invalidate_paint_cache();
        Some(PieMenuPick {
            id: bounds.id,
            identity: bounds.identity,
            action_id: bounds.action_id,
            index,
            label,
        })
    }

    pub(crate) fn cancel_pie_menu_drag(&mut self) -> bool {
        if self.active_pie_menu.take().is_some() {
            self.invalidate_paint_cache();
            true
        } else {
            false
        }
    }

    /// Index currently highlighted during a press on `identity`, for paint.
    pub(crate) fn pie_menu_active_index(&self, identity: &NodePath) -> Option<usize> {
        self.active_pie_menu
            .as_ref()
            .filter(|active| &active.identity == identity)
            .and_then(|active| active.active_index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    /// PIN (REQ-459): four items sit at the cardinal directions. With positive
    /// Y down, `-PI/2` is top, `0` is right, `PI/2` is bottom, `PI` is left.
    #[test]
    fn four_items_at_cardinal_directions() {
        let angles = pie_item_angles(4);
        assert_eq!(angles.len(), 4);
        assert!(approx(angles[0], -FRAC_PI_2), "top: {}", angles[0]);
        assert!(approx(angles[1], 0.0), "right: {}", angles[1]);
        assert!(approx(angles[2], FRAC_PI_2), "bottom: {}", angles[2]);
        assert!(
            approx(angles[3], std::f32::consts::PI),
            "left: {}",
            angles[3]
        );
    }

    /// PIN (REQ-459): item positions lie exactly on the requested circle at
    /// the cardinal angles, a fixed radius from the center.
    #[test]
    fn item_position_lies_on_circle() {
        let (cx, cy, r) = (100.0_f32, 100.0_f32, 50.0_f32);
        let top = pie_item_position(cx, cy, r, -FRAC_PI_2);
        let right = pie_item_position(cx, cy, r, 0.0);
        let bottom = pie_item_position(cx, cy, r, FRAC_PI_2);
        let left = pie_item_position(cx, cy, r, std::f32::consts::PI);
        assert!(approx(top.0, cx) && approx(top.1, cy - r), "top: {top:?}");
        assert!(
            approx(right.0, cx + r) && approx(right.1, cy),
            "right: {right:?}"
        );
        assert!(
            approx(bottom.0, cx) && approx(bottom.1, cy + r),
            "bottom: {bottom:?}"
        );
        assert!(
            approx(left.0, cx - r) && approx(left.1, cy),
            "left: {left:?}"
        );
    }

    /// PIN (REQ-459): a flick delta maps to the nearest item sector. The four
    /// cardinal flicks pick their matching items, and a right-leaning diagonal
    /// picks the right item (closer to `0` than to `-PI/2`).
    #[test]
    fn direction_maps_to_nearest_sector() {
        assert!(approx(direction_to_angle(0.0, -10.0), -FRAC_PI_2));
        assert_eq!(angle_to_index(direction_to_angle(0.0, -10.0), 4), 0);
        assert_eq!(angle_to_index(direction_to_angle(10.0, 0.0), 4), 1);
        assert_eq!(angle_to_index(direction_to_angle(0.0, 10.0), 4), 2);
        assert_eq!(angle_to_index(direction_to_angle(-10.0, 0.0), 4), 3);
        assert_eq!(angle_to_index(direction_to_angle(12.0, -6.0), 4), 1);
    }

    /// PIN (REQ-459): the seam between the last item (left, `PI`) and the first
    /// item (top, `-PI/2`) wraps around. Just above the seam resolves to index
    /// 0; just below it resolves to index 3 — not a clamped or negative index.
    #[test]
    fn angle_to_index_wraps_at_seam() {
        let seam = -(FRAC_PI_2 + std::f32::consts::FRAC_PI_4); // -3PI/4, between top and left
        assert_eq!(angle_to_index(seam + 0.01, 4), 0);
        assert_eq!(angle_to_index(seam - 0.01, 4), 3);
        // A full turn lands back on the same item as the base direction.
        assert_eq!(
            angle_to_index(-FRAC_PI_2, 4),
            angle_to_index(-FRAC_PI_2 + TAU, 4)
        );
    }

    /// PIN (REQ-459): degenerate counts and non-finite inputs fail closed and
    /// stay deterministic (no NaN, no out-of-range indices).
    #[test]
    fn degenerate_counts_and_non_finite_inputs() {
        assert!(pie_item_angles(0).is_empty());
        assert_eq!(pie_item_angles(1), vec![-FRAC_PI_2]);
        assert_eq!(angle_to_index(0.0, 0), 0);
        assert_eq!(angle_to_index(0.0, 1), 0);
        assert_eq!(angle_to_index(std::f32::consts::PI, 1), 0);

        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(direction_to_angle(bad, 0.0), 0.0);
            assert_eq!(direction_to_angle(0.0, bad), 0.0);
            assert_eq!(angle_to_index(bad, 4), 0);
            assert_eq!(pie_item_position(bad, 1.0, 2.0, 0.0), (0.0, 0.0));
            assert_eq!(pie_item_position(1.0, bad, 2.0, 0.0), (0.0, 0.0));
            assert_eq!(pie_item_position(1.0, 2.0, bad, 0.0), (1.0, 2.0));
            assert_eq!(pie_item_position(1.0, 2.0, 3.0, bad), (1.0, 2.0));
        }
    }

    fn renderer_with_pie_menu() -> (crate::widgets::WidgetRenderer, ViewId, NodePath) {
        let mut renderer = crate::widgets::WidgetRenderer::default();
        let id = ViewId(3);
        let identity = NodePath::default();
        renderer.register_pie_menu_bounds(PieMenuBounds {
            id,
            identity: identity.clone(),
            items: vec![
                "Top".to_owned(),
                "Right".to_owned(),
                "Bottom".to_owned(),
                "Left".to_owned(),
            ],
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
            radius: 90.0,
            cancel_threshold: 10.0,
            action_id: Some("picked".to_owned()),
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
        (renderer, id, identity)
    }

    #[test]
    fn flick_direction_picks_nearest_item_and_release_in_threshold_cancels() {
        let (mut renderer, id, _) = renderer_with_pie_menu();
        assert_eq!(renderer.begin_pie_menu_drag(100.0, 100.0), Some(id));
        assert!(renderer.update_pie_menu_drag(180.0, 100.0));
        let pick = renderer.end_pie_menu_drag(180.0, 100.0).expect("right item");
        assert_eq!(pick.id, id);
        assert_eq!(pick.index, 1);
        assert_eq!(pick.label, "Right");
        assert_eq!(pick.action_id.as_deref(), Some("picked"));

        assert_eq!(renderer.begin_pie_menu_drag(100.0, 100.0), Some(id));
        assert!(renderer.end_pie_menu_drag(104.0, 103.0).is_none());
        assert!(!renderer.pie_menu_drag_active());
    }

    #[test]
    fn pie_menu_dsl_lowers_items_radius_threshold_and_action() {
        let source = r#"
app PieMenuProbe {
  window { title: "Probe" size: 400, 300 min_size: 300, 200 }
  action picked;
  view {
    PieMenu(items: ["Copy", "Paste", "Cut"], action: picked,
             radius: 80, cancel_threshold: 8)
  }
}
"#;
        let runtime = crate::lang::compile("pie_menu_probe.ame", source).expect("compiles");
        let tree = runtime.view_tree().expect("tree");
        fn find(node: &crate::view::ViewNode) -> Option<&crate::view::ViewKind> {
            if matches!(node.kind, crate::view::ViewKind::PieMenu { .. }) {
                return Some(&node.kind);
            }
            node.children.iter().find_map(find)
        }
        let crate::view::ViewKind::PieMenu {
            items,
            radius,
            cancel_threshold,
            action_id,
        } = find(&tree.root).expect("PieMenu node") else {
            unreachable!()
        };
        assert_eq!(items, &vec!["Copy".to_owned(), "Paste".to_owned(), "Cut".to_owned()]);
        assert_eq!((*radius, *cancel_threshold), (80.0, 8.0));
        assert_eq!(action_id.as_deref(), Some("picked"));
    }

    #[test]
    fn pie_menu_paint_registers_bounds_and_tolerates_non_finite_pointer() {
        let tree = crate::view::View::PieMenu(
            crate::view::PieMenuView::new(["A", "B", "C"])
                .action_id("picked"),
        )
        .build()
        .expect("tree")
        .tree;
        let mut renderer = crate::widgets::WidgetRenderer::default();
        let mut scene = vello::Scene::new();
        let bounds = crate::layout::LayoutBox {
            location: taffy::geometry::Point { x: 0.0, y: 0.0 },
            size: taffy::geometry::Size {
                width: 200.0,
                height: 200.0,
            },
        };
        renderer
            .paint_pie_menu(&mut scene, &tree.root, &bounds, 0.0, 0.0, &crate::theme::Theme::dark())
            .expect("paint finite");
        assert_eq!(renderer.pie_menu_bounds.len(), 1);
        assert!(renderer.begin_pie_menu_drag(100.0, 100.0).is_some());
        let _ = renderer.update_pie_menu_drag(f64::NAN, 20.0);
        assert!(renderer.end_pie_menu_drag(f64::INFINITY, 20.0).is_none());
    }
}
