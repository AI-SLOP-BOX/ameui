//! Renderer state for declarative feel modifiers (#3172, #3179, #3180,
//! #3177, #3184, #3182).

use crate::feel_modifiers::SnapAlignment;

/// Active per-character stagger context while painting a `.text_stagger`
/// wrapper (REQ-438).
#[derive(Clone, Copy, Debug)]
pub(crate) struct TextStaggerRun {
    pub(crate) elapsed_ms: u64,
    pub(crate) interval_ms: u64,
    pub(crate) duration_ms: u64,
    pub(crate) slide_px: f32,
    pub(crate) reduced_motion: bool,
}

/// Resolved per-scroll-view fling tuning from `.scroll_fling(...)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScrollFlingSpec {
    pub(crate) decay_seconds: f32,
    pub(crate) max_velocity: f32,
}

/// Resolved scroll-snap target set for one painted scroll view.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScrollSnapSpec {
    pub(crate) threshold: f32,
    pub(crate) points: Vec<f32>,
    pub(crate) horizontal: bool,
}

impl ScrollSnapSpec {
    /// Nearest snap point for `offset` within this spec's threshold.
    pub(crate) fn nearest(&self, offset: f32) -> Option<f32> {
        super::overscroll::nearest_snap_point(offset, &self.points, self.threshold)
    }
}

/// Derive vertical snap offsets from child bounds within scroll content.
///
/// For each child rectangle `[y, height]`, the alignment picks the coordinate
/// where that child edge/centre lines up with the viewport start. Only finite,
/// non-negative offsets are returned.
pub(crate) fn child_snap_points(children: &[(f32, f32)], alignment: SnapAlignment) -> Vec<f32> {
    let fraction = alignment.anchor_fraction();
    let mut points: Vec<f32> = children
        .iter()
        .filter_map(|&(start, extent)| {
            if !start.is_finite() || !extent.is_finite() {
                return None;
            }
            let point = start + extent * fraction;
            (point.is_finite() && point >= 0.0).then_some(point)
        })
        .collect();
    points.sort_by(|a, b| a.total_cmp(b));
    points.dedup_by(|a, b| (*a - *b).abs() < 0.001);
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_points_follow_alignment_and_are_sorted() {
        let children = [(0.0, 100.0), (120.0, 80.0), (240.0, 60.0)];
        assert_eq!(
            child_snap_points(&children, SnapAlignment::Start),
            vec![0.0, 120.0, 240.0]
        );
        assert_eq!(
            child_snap_points(&children, SnapAlignment::Center),
            vec![50.0, 160.0, 270.0]
        );
        assert_eq!(
            child_snap_points(&children, SnapAlignment::End),
            vec![100.0, 200.0, 300.0]
        );
    }

    #[test]
    fn invalid_child_bounds_are_skipped() {
        let children = [(f32::NAN, 10.0), (-40.0, 10.0), (20.0, 30.0)];
        assert_eq!(
            child_snap_points(&children, SnapAlignment::Start),
            vec![20.0]
        );
    }
}

use super::*;

impl WidgetRenderer {
    /// Return the magnetic snap threshold declared by `.snap_to_others` in the
    /// last painted tree, if any (#3179).
    pub fn magnetic_snap_threshold(&self) -> Option<f32> {
        self.magnetic_snap_threshold
    }

    /// Apply magnetic snapping to a dragged point, honouring an Alt/Option
    /// bypass (`bypass == true` skips snapping and clears guides). The guides
    /// painted on the next frame are recorded on the renderer (#3179).
    pub fn apply_magnetic_snap(
        &mut self,
        x: f32,
        y: f32,
        bypass: bool,
    ) -> (f32, f32, Vec<(f32, f32, f32, f32)>) {
        if bypass {
            self.active_snap_guides.clear();
            return (x, y, Vec::new());
        }
        let threshold = self
            .magnetic_snap_threshold
            .unwrap_or(crate::feel_modifiers::FeelModifier::DEFAULT_MAGNETIC_THRESHOLD);
        let (snapped_x, snapped_y, guides) = self.snap_drag_point(x, y, threshold);
        self.active_snap_guides = guides.clone();
        (snapped_x, snapped_y, guides)
    }

    /// Eased per-child progress recorded by the last `.stagger` paint
    /// (REQ-429). Empty when no staggered wrapper was painted.
    pub fn last_stagger_progress(&self) -> &[f32] {
        &self.last_stagger_progress
    }

    /// Characters revealed by the most recent `.text_stagger` text paint
    /// (REQ-438).
    pub fn last_text_stagger_revealed(&self) -> usize {
        self.last_text_stagger_revealed
    }

    /// Fixed-width text painted by the last `.rolling_number` frame (REQ-438).
    pub fn last_rolling_number_text(&self) -> Option<&str> {
        self.last_rolling_number_text.as_deref()
    }

    /// Guides recorded by the last [`Self::apply_magnetic_snap`] call.
    pub fn active_snap_guides(&self) -> &[(f32, f32, f32, f32)] {
        &self.active_snap_guides
    }

    /// Set the alignment guides to paint on the next frame.
    pub fn set_active_snap_guides(&mut self, guides: Vec<(f32, f32, f32, f32)>) {
        self.active_snap_guides = guides;
        self.invalidate_paint_cache();
    }

    /// Whether the painted tree contains a `.marquee` surface (#3180).
    pub fn marquee_surface_enabled(&self) -> bool {
        self.marquee_enabled
    }

    /// Start a rubber-band drag if a `.marquee` surface is active.
    pub fn begin_marquee_drag(&mut self, x: f64, y: f64) -> bool {
        if !self.marquee_enabled || !x.is_finite() || !y.is_finite() {
            return false;
        }
        self.marquee_drag = Some(((x, y), (x, y)));
        self.invalidate_paint_cache();
        true
    }

    /// Update the active rubber-band drag to `(x, y)`.
    pub fn update_marquee_drag(&mut self, x: f64, y: f64) -> bool {
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        let Some((origin, _)) = self.marquee_drag else {
            return false;
        };
        if self.marquee_drag == Some((origin, (x, y))) {
            return false;
        }
        self.marquee_drag = Some((origin, (x, y)));
        self.invalidate_paint_cache();
        true
    }

    /// Current rubber-band rectangle `[x, y, width, height]` if a drag is active.
    pub fn marquee_drag_rect(&self) -> Option<[f32; 4]> {
        let ((ax, ay), (bx, by)) = self.marquee_drag?;
        Some(crate::widgets::marquee::normalize_rect(
            ax as f32, ay as f32, bx as f32, by as f32,
        ))
    }

    /// Cancel the active rubber-band drag without emitting selections.
    pub fn cancel_marquee_drag(&mut self) -> bool {
        let had = self.marquee_drag.take().is_some();
        if had {
            self.invalidate_paint_cache();
        }
        had
    }

    /// Finish the active rubber-band drag and resolve it into selection intents
    /// via the existing REQ-464 marquee path.
    pub fn finish_marquee_drag(
        &mut self,
        x: f64,
        y: f64,
    ) -> Vec<(ViewId, crate::event::ActionValue)> {
        let Some(((ax, ay), _)) = self.marquee_drag.take() else {
            return Vec::new();
        };
        self.invalidate_paint_cache();
        self.marquee_selection_actions(ax, ay, x, y)
    }

    /// Last evaluated `.scroll_driven` property value for a wrapper identity (#3184).
    pub fn driven_scroll_value(&self, identity: &crate::view::NodePath) -> Option<f32> {
        self.driven_scroll_values.get(identity).copied()
    }

    /// Any last evaluated `.scroll_driven` value (first painted wrapper).
    pub fn last_driven_scroll_value(&self) -> Option<f32> {
        self.driven_scroll_values.values().next().copied()
    }

    /// Next caret glide duration declared by `.caret_motion_duration` (#3182).
    pub fn active_caret_motion_duration_ms(&self) -> Option<u64> {
        self.caret_motion_duration_stack.last().copied()
    }

    /// Find the nudge declaration wrapping the currently focused selection
    /// item and resolve it into an [`crate::event::ActionValue::Nudge`] request
    /// for an arrow key (#3177).
    pub fn nudge_focused_item(
        &self,
        key: &str,
        shift: bool,
        fine: bool,
    ) -> Option<(ViewId, String, crate::event::ActionValue)> {
        let direction = match key {
            "Named(ArrowLeft)" => crate::nudge::NudgeDirection::Left,
            "Named(ArrowRight)" => crate::nudge::NudgeDirection::Right,
            "Named(ArrowUp)" => crate::nudge::NudgeDirection::Up,
            "Named(ArrowDown)" => crate::nudge::NudgeDirection::Down,
            _ => return None,
        };
        let target = self.focused_button.as_ref()?;
        let tree = self.last_painted_tree.as_ref()?;
        let spec = find_nudge_spec(&tree.root, target, None)?;
        let action_id = find_action_id(&tree.root, target)?;
        let delta = crate::nudge::apply_nudge(0.0, direction, shift, fine, &spec);
        let (dx, dy) = if direction.is_horizontal() {
            (delta, 0.0)
        } else {
            (0.0, delta)
        };
        let id = find_node_id(&tree.root, target)?;
        Some((id, action_id, crate::event::ActionValue::Nudge { dx, dy }))
    }
}

fn find_nudge_spec(
    node: &crate::view::ViewNode,
    target: &crate::view::NodePath,
    inherited: Option<crate::nudge::NudgeSpec>,
) -> Option<crate::nudge::NudgeSpec> {
    let spec = match &node.kind {
        crate::view::ViewKind::Feel {
            spec:
                crate::feel_modifiers::FeelModifier::Nudge {
                    step,
                    fine_step,
                    shift_multiplier,
                },
        } => Some(crate::nudge::NudgeSpec::new(
            *step,
            *fine_step,
            *shift_multiplier,
        )),
        _ => inherited,
    };
    if &node.identity == target {
        return spec;
    }
    node.children
        .iter()
        .find_map(|child| find_nudge_spec(child, target, spec))
}

fn find_action_id(node: &crate::view::ViewNode, target: &crate::view::NodePath) -> Option<String> {
    if &node.identity != target {
        return node
            .children
            .iter()
            .find_map(|child| find_action_id(child, target));
    }
    match &node.kind {
        crate::view::ViewKind::Button {
            action_id: Some(id),
            ..
        } => Some(id.clone()),
        crate::view::ViewKind::SelectionItem { action_id, .. } => Some(action_id.clone()),
        _ => None,
    }
}

fn find_node_id(node: &crate::view::ViewNode, target: &crate::view::NodePath) -> Option<ViewId> {
    if &node.identity == target {
        return Some(node.id);
    }
    node.children
        .iter()
        .find_map(|child| find_node_id(child, target))
}
