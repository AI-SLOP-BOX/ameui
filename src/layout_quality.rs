//! REQ-561 — visual-balance diagnostics for headless measurement reports.
//!
//! Overflow and clip checks catch content that escapes its box, but they miss
//! the three defects that make a otherwise-valid layout look wrong: text
//! hugging a panel edge, a fixed-height card whose content sits in the top
//! third, and controls that are not centred in their container. This pure
//! slice turns already-measured node boxes into warning lists; `amec measure`
//! serializes the result as `layout_quality`.

use crate::testing::HeadlessNodeMeasurement;

const EDGE_HUG_PX: f32 = 3.0;
const EMPTY_SPACE_RATIO: f32 = 0.35;
const OFF_CENTER_RATIO: f32 = 0.15;

/// Warning lists produced from one measured frame.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LayoutQualityReport {
    /// Visual leaves whose ink box touches a parent edge within 3 logical px.
    pub edge_hugging_nodes: Vec<String>,
    /// Fixed-size containers whose single child leaves >35% empty space on
    /// the bottom or right side.
    pub unbalanced_empty_space: Vec<String>,
    /// Sliders / lone child groups whose centre is off by >15% of the parent
    /// extent on either axis.
    pub off_center_controls: Vec<String>,
    /// Horizontal stack rows whose implicit ~10px child gaps pack children up
    /// against or past the container's right edge (REQ-663).
    pub default_gap_overconstrained: Vec<String>,
}

fn is_visual_leaf(kind: &str) -> bool {
    let k = kind.to_ascii_lowercase();
    k.contains("text")
        || k.contains("caption")
        || k.contains("title")
        || k.contains("svg")
        || k.contains("icon")
}

fn is_container(kind: &str) -> bool {
    let k = kind.to_ascii_lowercase();
    k.contains("card") || k.contains("surface") || k.contains("panel") || k.contains("stack")
}

fn is_control(kind: &str) -> bool {
    let k = kind.to_ascii_lowercase();
    k.contains("slider") || k.contains("stepper") || k.contains("knob")
}

fn label(node: &HeadlessNodeMeasurement) -> String {
    node.label
        .clone()
        .or_else(|| node.kind.clone().into())
        .unwrap_or_else(|| format!("node:{}", node.id.0))
}

fn direct_child(child: &HeadlessNodeMeasurement, parent: &HeadlessNodeMeasurement) -> bool {
    child.identity.segments.len() == parent.identity.segments.len() + 1
        && child
            .identity
            .segments
            .starts_with(&parent.identity.segments)
}

/// Analyse one measured frame. All inputs are already sanitized by the
/// measurement pass; non-finite boxes are simply skipped so a bad node can
/// never produce a bogus warning.
pub fn analyze(nodes: &[HeadlessNodeMeasurement]) -> LayoutQualityReport {
    let mut report = LayoutQualityReport::default();
    for node in nodes {
        let Some(geometry) = &node.geometry else {
            continue;
        };
        let Some(parent) = geometry.parent_bounds else {
            continue;
        };
        let bounds = geometry.bounds;
        if !bounds
            .iter()
            .chain(parent.iter())
            .all(|value| value.is_finite())
        {
            continue;
        }
        if is_visual_leaf(&node.kind) {
            let gaps = [
                bounds[0] - parent[0],
                bounds[1] - parent[1],
                parent[0] + parent[2] - bounds[0] - bounds[2],
                parent[1] + parent[3] - bounds[1] - bounds[3],
            ];
            if gaps.iter().any(|gap| *gap >= 0.0 && *gap < EDGE_HUG_PX) {
                report.edge_hugging_nodes.push(label(node));
            }
        }
        if (is_control(&node.kind) || (!is_container(&node.kind) && is_single_child(nodes, node)))
            && let Some([dx, dy]) = geometry.parent_center_delta
        {
            let off_x = dx.abs() > parent[2] * OFF_CENTER_RATIO;
            let off_y = dy.abs() > parent[3] * OFF_CENTER_RATIO;
            // Paint-centred table labels have a top-aligned layout box by
            // design; their visible ink is centred, so do not warn.
            if (off_x || off_y) && !node.paint_centered {
                report.off_center_controls.push(label(node));
            }
        }
    }
    for parent in nodes {
        let Some(parent_geometry) = &parent.geometry else {
            continue;
        };
        let is_stack = parent.kind.contains("stack") || parent.kind.contains("Stack");
        if !is_container(&parent.kind) && !is_stack {
            continue;
        }
        let parent_bounds = parent_geometry.bounds;
        let children: Vec<_> = nodes
            .iter()
            .filter(|child| direct_child(child, parent))
            .filter_map(|child| child.geometry.as_ref())
            .collect();
        if children.len() >= 2 && is_stack {
            let mut row_boxes: Vec<[f32; 4]> = children.iter().map(|c| c.bounds).collect();
            row_boxes.sort_by(|a, b| a[0].total_cmp(&b[0]));
            let horizontal_with_default_gap = row_boxes.windows(2).all(|pair| {
                let gap = pair[1][0] - (pair[0][0] + pair[0][2]);
                (9.0..=11.0).contains(&gap)
            });
            if horizontal_with_default_gap {
                let last = row_boxes[row_boxes.len() - 1];
                let parent_right = parent_bounds[0] + parent_bounds[2];
                if last[0] + last[2] >= parent_right - 1.0 {
                    report.default_gap_overconstrained.push(label(parent));
                }
            }
        }
        if !is_container(&parent.kind)
            || parent_geometry.parent_bounds.is_none()
            || children.len() != 1
        {
            continue;
        }
        let child = children[0].bounds;
        let empty_bottom = parent_bounds[1] + parent_bounds[3] - child[1] - child[3];
        let empty_right = parent_bounds[0] + parent_bounds[2] - child[0] - child[2];
        let top_gap = child[1] - parent_bounds[1];
        let left_gap = child[0] - parent_bounds[0];
        let bottom_biased =
            empty_bottom > parent_bounds[3] * EMPTY_SPACE_RATIO && top_gap < EDGE_HUG_PX;
        let right_biased =
            empty_right > parent_bounds[2] * EMPTY_SPACE_RATIO && left_gap < EDGE_HUG_PX;
        if bottom_biased || right_biased {
            report.unbalanced_empty_space.push(label(parent));
        }
    }
    report
}

fn is_single_child(nodes: &[HeadlessNodeMeasurement], node: &HeadlessNodeMeasurement) -> bool {
    let Some(geometry) = &node.geometry else {
        return false;
    };
    let Some(parent) = geometry.parent_bounds else {
        return false;
    };
    let _ = parent;
    let len = node.identity.segments.len();
    let parent_len = len.saturating_sub(1);
    let parent_prefix = &node.identity.segments[..parent_len];
    nodes
        .iter()
        .filter(|candidate| {
            candidate.identity.segments.len() == len
                && &candidate.identity.segments[..parent_len] == parent_prefix
        })
        .take(2)
        .count()
        == 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{HeadlessNodeMeasurement, LayoutMetrics};
    use crate::view::{NodePath, ViewId};

    fn node(
        id: u64,
        path: &[u32],
        kind: &str,
        bounds: [f32; 4],
        parent_bounds: Option<[f32; 4]>,
        center_delta: Option<[f32; 2]>,
    ) -> HeadlessNodeMeasurement {
        HeadlessNodeMeasurement {
            id: ViewId(id),
            identity: NodePath {
                segments: path
                    .iter()
                    .map(|slot| crate::view::NodePathSegment::Slot(*slot))
                    .collect(),
            },
            kind: kind.to_owned(),
            label: Some(format!("n{id}")),
            accessibility_name: None,
            geometry: Some(LayoutMetrics {
                bounds,
                center: [bounds[0] + bounds[2] * 0.5, bounds[1] + bounds[3] * 0.5],
                parent_bounds,
                parent_center_delta: center_delta,
                alignment_reference_bounds: None,
                alignment_center_delta: None,
            }),
            visual_bounds: None,
            animation: None,
            animation_progress: None,
            adaptive_grid: None,
            text_baseline: None,
            paint_centered: false,
            input_text: None,
        }
    }

    #[test]
    fn paint_centered_table_text_is_not_a_visual_defect() {
        let parent = [0.0, 0.0, 200.0, 34.0];
        let mut node = node(
            1,
            &[0, 0, 1],
            "Slider",
            [4.0, 1.0, 20.0, 21.0],
            Some(parent),
            Some([-80.0, -6.5]),
        );
        let flagged = analyze(std::slice::from_ref(&node));
        assert_eq!(flagged.off_center_controls, vec!["n1"]);
        node.paint_centered = true;
        assert!(
            analyze(std::slice::from_ref(&node))
                .off_center_controls
                .is_empty()
        );
    }

    #[test]
    fn detects_edge_hugging_and_off_center_controls() {
        let parent = [0.0, 0.0, 200.0, 100.0];
        let nodes = vec![
            node(1, &[0], "Card", parent, None, None),
            node(
                2,
                &[0, 0],
                "Text",
                [1.0, 10.0, 40.0, 20.0],
                Some(parent),
                None,
            ),
            node(
                3,
                &[0, 1],
                "Slider",
                [20.0, 10.0, 40.0, 20.0],
                Some(parent),
                Some([-60.0, 0.0]),
            ),
        ];
        let report = analyze(&nodes);
        assert_eq!(report.edge_hugging_nodes, vec!["n2"]);
        assert_eq!(report.off_center_controls, vec!["n3"]);
        assert!(report.unbalanced_empty_space.is_empty());
    }

    #[test]
    fn detects_unbalanced_empty_space_but_not_balanced_cards() {
        let parent = [0.0, 0.0, 200.0, 100.0];
        let top_child = node(
            1,
            &[0],
            "Card",
            parent,
            Some([0.0, 0.0, 300.0, 200.0]),
            None,
        );
        let child = node(
            2,
            &[0, 0],
            "Text",
            [10.0, 1.0, 40.0, 20.0],
            Some(parent),
            None,
        );
        let report = analyze(&[top_child, child]);
        assert_eq!(report.unbalanced_empty_space, vec!["n1"]);

        let balanced_child = node(
            2,
            &[0, 0],
            "Text",
            [10.0, 40.0, 40.0, 20.0],
            Some(parent),
            None,
        );
        let report = analyze(&[
            node(
                1,
                &[0],
                "Card",
                parent,
                Some([0.0, 0.0, 300.0, 200.0]),
                None,
            ),
            balanced_child,
        ]);
        assert!(report.unbalanced_empty_space.is_empty());
    }

    #[test]
    fn detects_default_gap_overconstrained_hstack() {
        let parent = [0.0, 0.0, 220.0, 40.0];
        let nodes = vec![
            node(
                1,
                &[0],
                "stack",
                parent,
                Some([0.0, 0.0, 400.0, 200.0]),
                None,
            ),
            node(
                2,
                &[0, 0],
                "button",
                [0.0, 4.0, 66.0, 32.0],
                Some(parent),
                None,
            ),
            node(
                3,
                &[0, 1],
                "button",
                [76.0, 4.0, 66.0, 32.0],
                Some(parent),
                None,
            ),
            node(
                4,
                &[0, 2],
                "button",
                [152.0, 4.0, 68.0, 32.0],
                Some(parent),
                None,
            ),
        ];
        let report = analyze(&nodes);
        assert_eq!(report.default_gap_overconstrained, vec!["n1"]);
    }
}
