//! Bridge from the live `DockLayout` tree to the pure `workspace` model (REQ-546).
//!
//! `DockWorkspace` stores topology (tab groups and split ratios), not pixels.
//! Hosts still need absolute panel rectangles — for a saved named workspace, a
//! monitor change or a floating-window drop — and that is exactly the slice
//! `crate::workspace` models. This module resolves the tree against a real
//! [`Viewport`], routing every rectangle through [`workspace::clamp_rect`] so a
//! panel can never land off-screen, and publishes an observable
//! [`WorkspaceSnapshot`] backed by the live docking state.

use std::collections::BTreeMap;

use crate::view::StackAxis;
use crate::workspace::{
    self, DockSide, LayoutPolicy, PanelPlacement, PanelRole, Rect, SplitAxis, Viewport, Workspace,
    WorkspaceSnapshot,
};

use super::{DockLayout, DockNode, DockWorkspace, DockWorkspaceGroup, DockWorkspaceWindow};

/// Fallback floating-window size in logical pixels when a panel has no resolved
/// geometry (for example a corrupt layout whose rect is non-finite).
const DEFAULT_FLOATING_WIDTH: f32 = 640.0;
const DEFAULT_FLOATING_HEIGHT: f32 = 480.0;

/// Splits `rect` by `ratio`, then clamps both halves into `viewport`.
///
/// Delegates to the pure `geometry` policy so a headless pin and the live
/// layout can never drift apart: both repair malformed ratios and clamp both
/// children through the same `workspace::clamp_rect` rule.
fn split_rect(rect: Rect, axis: StackAxis, ratio: f32, viewport: Viewport) -> (Rect, Rect) {
    super::geometry::split_rect_in_viewport(rect, axis, ratio, viewport)
}

/// Which edge a panel occupies, derived from its split ancestry. Used by hosts
/// that restore a floating panel by docking it back to a monitor edge.
fn dock_side_for_parent(parent: Option<(StackAxis, DockSide)>) -> DockSide {
    match parent {
        Some((StackAxis::Horizontal, DockSide::Left)) => DockSide::Left,
        Some((StackAxis::Horizontal, _)) => DockSide::Right,
        Some((StackAxis::Vertical, DockSide::Left)) => DockSide::Top,
        Some((StackAxis::Vertical, _)) => DockSide::Bottom,
        None => DockSide::Left,
    }
}

fn visit_rects(node: &DockNode, rect: Rect, viewport: Viewport, out: &mut BTreeMap<String, Rect>) {
    match node {
        DockNode::Tabs { panels, .. } => {
            let rect = workspace::clamp_rect(rect, viewport);
            for panel in panels {
                out.insert(panel.clone(), rect);
            }
        }
        DockNode::Split {
            axis,
            ratio,
            first,
            second,
            ..
        } => {
            let (first_rect, second_rect) = split_rect(rect, *axis, *ratio, viewport);
            visit_rects(first, first_rect, viewport, out);
            visit_rects(second, second_rect, viewport, out);
        }
    }
}

/// Records the placement and role of every panel under `node`, remembering the
/// split that produced its rectangle so the snapshot keeps the live axis/ratio
/// instead of collapsing everything into a generic float.
fn visit_placements(
    node: &DockNode,
    rect: Rect,
    viewport: Viewport,
    parent_split: Option<(StackAxis, f32)>,
    out: &mut BTreeMap<String, (PanelPlacement, PanelRole)>,
) {
    match node {
        DockNode::Tabs { id, panels, active } => {
            let rect = workspace::clamp_rect(rect, viewport);
            for panel in panels {
                let placement = match parent_split {
                    Some((axis, ratio)) => PanelPlacement::Split {
                        axis: match axis {
                            StackAxis::Horizontal => SplitAxis::Horizontal,
                            StackAxis::Vertical => SplitAxis::Vertical,
                        },
                        ratio,
                        rect,
                    },
                    None => PanelPlacement::Tab {
                        group: id.clone(),
                        rect,
                    },
                };
                // The active tab is primary content; background tabs may be
                // tabified on a narrow viewport by `LayoutPolicy`.
                let role = if panel == active {
                    PanelRole::Primary
                } else {
                    PanelRole::Auxiliary
                };
                out.insert(panel.clone(), (placement, role));
            }
        }
        DockNode::Split {
            axis,
            ratio,
            first,
            second,
            ..
        } => {
            let (first_rect, second_rect) = split_rect(rect, *axis, *ratio, viewport);
            visit_placements(first, first_rect, viewport, Some((*axis, *ratio)), out);
            visit_placements(second, second_rect, viewport, Some((*axis, *ratio)), out);
        }
    }
}

impl DockLayout {
    /// Absolute, viewport-clamped rectangle of every panel in this live layout.
    pub fn panel_rects(&self, viewport: Viewport) -> BTreeMap<String, Rect> {
        let mut rects = BTreeMap::new();
        let root_rect = Rect::new(viewport.x, viewport.y, viewport.width, viewport.height);
        visit_rects(&self.root, root_rect, viewport, &mut rects);
        rects
    }

    /// Absolute, viewport-clamped rectangle of one panel, if docked here.
    pub fn panel_rect(&self, panel: &str, viewport: Viewport) -> Option<Rect> {
        self.panel_rects(viewport).remove(panel)
    }

    /// Hit-test the split divider under `(x, y)` in viewport coordinates.
    ///
    /// Returns the split path, axis and the ratio that would move that divider
    /// to the pointer position (clamped to the interactive drag window), using
    /// the pure `pane_ops` divider hit-testing (REQ-466).
    #[allow(dead_code)] // host-facing divider hit-test API
    pub(crate) fn divider_at(
        &self,
        viewport: Viewport,
        x: f32,
        y: f32,
        tolerance: f32,
    ) -> Option<crate::widgets::pane_ops::PaneDividerHit> {
        let root = Rect::new(viewport.x, viewport.y, viewport.width, viewport.height);
        crate::widgets::pane_ops::hit_test_divider(root, &self.pane_tree(), x, y, tolerance)
    }

    /// Resolves this layout into an observable named [`WorkspaceSnapshot`],
    /// applying `policy` after viewport clamping.
    pub fn workspace_snapshot_with_policy(
        &self,
        name: impl Into<String>,
        viewport: Viewport,
        policy: &LayoutPolicy,
    ) -> WorkspaceSnapshot {
        let root_rect = Rect::new(viewport.x, viewport.y, viewport.width, viewport.height);
        let mut placements = BTreeMap::new();
        visit_placements(&self.root, root_rect, viewport, None, &mut placements);

        let mut workspace = Workspace::new(name);
        for (panel, (placement, role)) in placements {
            let _ = workspace.add_panel(panel, placement, role);
        }
        Workspace::restore_with_policy(&workspace.save(), viewport, policy).save()
    }

    /// As [`Self::workspace_snapshot_with_policy`] with the default (topology
    /// preserving) policy.
    pub fn workspace_snapshot(
        &self,
        name: impl Into<String>,
        viewport: Viewport,
    ) -> WorkspaceSnapshot {
        self.workspace_snapshot_with_policy(name, viewport, &LayoutPolicy::default())
    }

    /// Edge of the monitor this panel is docked against (left/right/top/bottom).
    pub fn panel_dock_side(&self, panel: &str) -> Option<DockSide> {
        fn find(
            node: &DockNode,
            panel: &str,
            parent: Option<(StackAxis, DockSide)>,
        ) -> Option<DockSide> {
            match node {
                DockNode::Tabs { panels, .. } => {
                    if panels.iter().any(|id| id == panel) {
                        Some(dock_side_for_parent(parent))
                    } else {
                        None
                    }
                }
                DockNode::Split {
                    axis,
                    first,
                    second,
                    ..
                } => find(first, panel, Some((*axis, DockSide::Left)))
                    .or_else(|| find(second, panel, Some((*axis, DockSide::Right)))),
            }
        }
        find(&self.root, panel, None)
    }
}

impl DockWorkspace {
    /// Resolves this workspace's live layout into absolute rectangles and
    /// returns an observable, named [`WorkspaceSnapshot`]. Every rect is
    /// clamped into `viewport` by `workspace::clamp_rect`; the default policy
    /// keeps the topology unchanged.
    pub fn workspace_snapshot(
        &self,
        name: impl Into<String>,
        viewport: Viewport,
    ) -> WorkspaceSnapshot {
        self.workspace_snapshot_with_policy(name, viewport, &LayoutPolicy::default())
    }

    /// As [`Self::workspace_snapshot`], but lets the host apply a real
    /// [`LayoutPolicy`] decision (e.g. tabify auxiliary panels on a narrow
    /// monitor) to the live layout before the snapshot is produced.
    pub fn workspace_snapshot_with_policy(
        &self,
        name: impl Into<String>,
        viewport: Viewport,
        policy: &LayoutPolicy,
    ) -> WorkspaceSnapshot {
        self.layout
            .with(|layout| layout.workspace_snapshot_with_policy(name, viewport, policy))
    }

    /// Live, clamped rectangle of one docked panel.
    pub fn panel_rect(&self, panel: &str, viewport: Viewport) -> Option<Rect> {
        self.layout
            .with(|layout| layout.panel_rect(panel, viewport))
    }
}

impl DockWorkspaceGroup {
    /// Observable snapshot of a named workspace in this shared, multi-window
    /// docking state, or `None` when the key is not open.
    pub fn workspace_snapshot(
        &self,
        key: &str,
        name: impl Into<String>,
        viewport: Viewport,
    ) -> Option<WorkspaceSnapshot> {
        self.layouts.with(|layouts| {
            layouts
                .get(key)
                .map(|layout| layout.workspace_snapshot(name, viewport))
        })
    }

    /// Live, clamped rectangle of a panel in a named workspace of the group.
    pub fn panel_rect(&self, key: &str, panel: &str, viewport: Viewport) -> Option<Rect> {
        self.layouts.with(|layouts| {
            layouts
                .get(key)
                .and_then(|layout| layout.panel_rect(panel, viewport))
        })
    }
}

impl DockWorkspaceWindow {
    /// Observable snapshot of this window's live docking layout.
    pub fn workspace_snapshot(
        &self,
        name: impl Into<String>,
        viewport: Viewport,
    ) -> Option<WorkspaceSnapshot> {
        self.group.workspace_snapshot(&self.key, name, viewport)
    }

    /// Live, clamped rectangle of a panel in this window.
    pub fn panel_rect(&self, panel: &str, viewport: Viewport) -> Option<Rect> {
        self.group.panel_rect(&self.key, panel, viewport)
    }
}

/// Computes the origin at which a detached panel's floating native window
/// should open, clamped into `viewport` using its real live panel rect as the
/// window size (capped to a conventional floating-window size so an ordinary
/// drop inside the monitor is not shifted). This is the concrete dock decision
/// the pure model drives.
pub fn clamped_floating_origin(
    source: &DockLayout,
    panel: &str,
    desktop_x: i32,
    desktop_y: i32,
    viewport: Viewport,
) -> (i32, i32) {
    let rect = source
        .panel_rect(panel, viewport)
        .unwrap_or_else(|| Rect::new(0.0, 0.0, DEFAULT_FLOATING_WIDTH, DEFAULT_FLOATING_HEIGHT));
    let width = if rect.width.is_finite() && rect.width > 0.0 {
        rect.width.min(DEFAULT_FLOATING_WIDTH)
    } else {
        DEFAULT_FLOATING_WIDTH
    };
    let height = if rect.height.is_finite() && rect.height > 0.0 {
        rect.height.min(DEFAULT_FLOATING_HEIGHT)
    } else {
        DEFAULT_FLOATING_HEIGHT
    };
    let clamped = workspace::clamp_rect(
        Rect::new(desktop_x as f32, desktop_y as f32, width, height),
        viewport,
    );
    (clamped.x.round() as i32, clamped.y.round() as i32)
}

/// Returns the first panel whose resolved rect is not fully inside `viewport`,
/// or `None` when the live layout is entirely on-screen. Hosts can use this as a
/// cheap assertion after a monitor change.
pub fn first_offscreen_panel(layout: &DockLayout, viewport: Viewport) -> Option<String> {
    layout
        .panel_rects(viewport)
        .into_iter()
        .find(|(_, rect)| !rect.is_within(viewport))
        .map(|(panel, _)| panel)
}

#[cfg(test)]
mod geometry_parity_tests {
    use super::*;
    use crate::view::StackAxis as Axis;

    #[test]
    fn live_split_matches_the_pure_geometry_policy() {
        let viewport = Viewport {
            x: 0.0,
            y: 0.0,
            width: 720.0,
            height: 420.0,
        };
        let rect = Rect::new(0.0, 0.0, 720.0, 420.0);
        for axis in [Axis::Horizontal, Axis::Vertical] {
            for ratio in [0.0, 0.25, 0.5, 0.75, 1.0, f32::NAN, -3.0, 12.0] {
                assert_eq!(
                    split_rect(rect, axis, ratio, viewport),
                    super::super::geometry::split_rect_in_viewport(rect, axis, ratio, viewport),
                    "live docking geometry drifted from the pure pin for {axis:?} at {ratio}"
                );
            }
        }
    }

    #[test]
    fn offscreen_rects_are_clamped_into_the_viewport() {
        let viewport = Viewport {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let outside = Rect::new(-50.0, -20.0, 1000.0, 700.0);
        let (first, second) = split_rect(outside, Axis::Horizontal, 0.5, viewport);
        assert!(first.is_within(viewport));
        assert!(second.is_within(viewport));
    }
}
