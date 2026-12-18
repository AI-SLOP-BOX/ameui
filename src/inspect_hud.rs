//! REQ-448: pure metadata builder for the `--inspect` spacing/frame-budget HUD.
//!
//! This module deliberately does no painting and does not touch the GPU. It
//! turns already-painted node rectangles into element-to-parent and
//! element-to-neighbour pixel distances, and combines them with frame timing
//! that the runtime already measures. Hosts can serialize the result into an
//! inspector tree/overlay metadata payload; `None` is returned when inspect
//! mode is disabled so the metadata is genuinely absent rather than zeroed.
//!
//! `amec measure --inspect` embeds the same metadata in its JSON output, and
//! `WidgetRenderer::inspect_hud_metadata` exposes it for a live preview.

use std::collections::HashMap;

use serde::Serialize;

/// Provenance stamped on metadata produced by this module.
pub const INSPECT_HUD_SOURCE: &str = "painted_bounds_and_frame_timing";

/// Honest label for GPU time that is really CPU wall time for submission.
pub const GPU_TIMING_CPU_SUBMIT: &str = "cpu_wall_gpu_submit_not_gpu_execution";

/// Honest label for headless reports with no GPU timestamp query: the displayed
/// GPU frame time is a CPU wall-time render/present proxy.
pub const GPU_TIMING_HEADLESS_PROXY: &str = "headless_cpu_wall_render_present_proxy";

/// Honest label when no frame was measured at all and only a display-refresh
/// budget is available.
pub const GPU_TIMING_NOT_MEASURED: &str = "not_measured";

/// Axis-aligned *painted* rectangle in logical pixels (`x`, `y`, `w`, `h`).
/// Presentation transforms (scale/offset) must be applied before this is
/// built; layout-only boxes are not valid input for spacing measurement.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct PaintedBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl PaintedBounds {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn from_array(bounds: [f32; 4]) -> Self {
        Self::new(bounds[0], bounds[1], bounds[2], bounds[3])
    }

    pub const fn as_array(self) -> [f32; 4] {
        [self.x, self.y, self.width, self.height]
    }

    const fn right(self) -> f32 {
        self.x + self.width
    }

    const fn bottom(self) -> f32 {
        self.y + self.height
    }

    fn is_finite(self) -> bool {
        [self.x, self.y, self.width, self.height]
            .iter()
            .all(|value| value.is_finite())
    }
}

/// One painted node in the inspector tree.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HudNode {
    pub id: String,
    pub label: String,
    pub bounds: PaintedBounds,
    /// Identifier of the containing node, used for parent-inset distances and
    /// to restrict neighbour search to siblings. `None` for the root.
    pub parent_id: Option<String>,
}

/// Frame data required by the HUD. All fields are plain numbers so callers can
/// feed either a live `FrameMetrics` or headless measurement data.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct FrameTiming {
    pub fps: f64,
    pub frame_interval_ms: f64,
    pub cpu_frame_ms: f64,
    /// GPU frame time. When timestamp queries are unavailable this carries the
    /// CPU wall time for GPU submission; see `gpu_timing_source`.
    pub gpu_frame_time_ms: f64,
    pub budget_ms: Option<f64>,
    pub timing_source: &'static str,
    pub gpu_timing_source: &'static str,
    /// `false` when no frame was actually measured (the numbers are then a
    /// nominal display-refresh budget, not observations).
    pub measured: bool,
}

impl FrameTiming {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        fps: f64,
        frame_interval_ms: f64,
        cpu_frame_ms: f64,
        gpu_frame_time_ms: f64,
        budget_ms: Option<f64>,
        timing_source: &'static str,
        gpu_timing_source: &'static str,
    ) -> Self {
        let positive = |value: f64| value.is_finite() && value > 0.0;
        let (fps, frame_interval_ms) = match (positive(fps), positive(frame_interval_ms)) {
            (true, _) => (fps, frame_interval_ms),
            (false, true) => (1000.0 / frame_interval_ms, frame_interval_ms),
            (false, false) => (0.0, 0.0),
        };
        let clean = |value: f64| {
            if value.is_finite() && value >= 0.0 {
                value
            } else {
                0.0
            }
        };
        Self {
            fps,
            frame_interval_ms,
            cpu_frame_ms: clean(cpu_frame_ms),
            gpu_frame_time_ms: clean(gpu_frame_time_ms),
            budget_ms: budget_ms.filter(|value| value.is_finite() && *value >= 0.0),
            timing_source,
            gpu_timing_source,
            measured: true,
        }
    }

    /// Nominal 60 FPS display-refresh budget for headless runs where no frame
    /// was measured. Real timing fields stay zero and `measured` is `false`,
    /// so consumers cannot mistake the budget for an observation.
    pub fn unmeasured_budget(budget_ms: Option<f64>) -> Self {
        Self {
            fps: 60.0,
            frame_interval_ms: 1000.0 / 60.0,
            cpu_frame_ms: 0.0,
            gpu_frame_time_ms: 0.0,
            budget_ms: budget_ms.filter(|value| value.is_finite() && *value >= 0.0),
            timing_source: "display_refresh_budget_no_frame_measurement",
            gpu_timing_source: GPU_TIMING_NOT_MEASURED,
            measured: false,
        }
    }

    /// Build frame timing from the runtime's existing per-frame measurement.
    /// `gpu_submit_ms` is CPU submission wall time, not GPU execution time, and
    /// the source label says so explicitly.
    pub fn from_frame_metrics(metrics: &crate::app::FrameMetrics, budget_ms: Option<f64>) -> Self {
        let work_ms = metrics.tree_build_ms
            + metrics.ui_record_ms
            + metrics.canvas_record_ms
            + metrics.gpu_submit_ms;
        let mut timing = Self::new(
            metrics.frames_per_second,
            metrics.frame_interval_ms,
            metrics.frame_interval_ms.max(work_ms),
            metrics.gpu_submit_ms,
            budget_ms,
            "frame_metrics",
            GPU_TIMING_CPU_SUBMIT,
        );
        timing.measured = metrics.frame_index > 0;
        timing
    }
}

/// Insets from a node's painted bounds to its parent's painted bounds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct InsetsPx {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// Edge-to-edge distance to the nearest sibling on each side. `None` means
/// there is no sibling fully separated on that side (or bounds are invalid).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct NeighborGapsPx {
    pub left: Option<f64>,
    pub right: Option<f64>,
    pub top: Option<f64>,
    pub bottom: Option<f64>,
}

/// Spacing metadata for one painted node.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NodeDistance {
    pub id: String,
    pub label: String,
    pub bounds: [f32; 4],
    pub parent_id: Option<String>,
    pub parent_insets_px: Option<InsetsPx>,
    pub nearest_neighbor_gaps_px: NeighborGapsPx,
}

/// Complete inspect-mode HUD metadata. Serialize this into the output tree or
/// overlay metadata payload of a development preview.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InspectHudMetadata {
    pub enabled: bool,
    pub source: &'static str,
    pub overlay: &'static str,
    /// Report/metadata only: no new GPU painting is performed by the builder.
    pub painted: bool,
    pub node_count: usize,
    pub hovered_id: Option<String>,
    pub distances: Vec<NodeDistance>,
    pub frame_timing: FrameTiming,
}

impl InspectHudMetadata {
    /// Build metadata, or return `None` when inspect mode is disabled.
    pub fn build(
        nodes: &[HudNode],
        timing: FrameTiming,
        hovered_id: Option<&str>,
        enabled: bool,
    ) -> Option<Self> {
        if !enabled {
            return None;
        }
        let painted_by_id: HashMap<&str, PaintedBounds> = nodes
            .iter()
            .map(|node| (node.id.as_str(), node.bounds))
            .collect();
        let distances = nodes
            .iter()
            .map(|node| {
                let parent_insets_px = node
                    .parent_id
                    .as_deref()
                    .and_then(|parent_id| painted_by_id.get(parent_id).copied())
                    .filter(|parent| parent.is_finite() && node.bounds.is_finite())
                    .map(|parent| InsetsPx {
                        left: px(node.bounds.x - parent.x),
                        top: px(node.bounds.y - parent.y),
                        right: px(parent.right() - node.bounds.right()),
                        bottom: px(parent.bottom() - node.bounds.bottom()),
                    });
                let nearest_neighbor_gaps_px = nearest_neighbor_gaps(nodes, node);
                NodeDistance {
                    id: node.id.clone(),
                    label: node.label.clone(),
                    bounds: node.bounds.as_array(),
                    parent_id: node.parent_id.clone(),
                    parent_insets_px,
                    nearest_neighbor_gaps_px,
                }
            })
            .collect();
        Some(Self {
            enabled: true,
            source: INSPECT_HUD_SOURCE,
            overlay: "measurement_metadata",
            painted: false,
            node_count: nodes.len(),
            hovered_id: hovered_id.map(str::to_owned),
            distances,
            frame_timing: timing,
        })
    }

    /// JSON payload, or `null` when inspect mode is disabled.
    pub fn json_or_null(
        nodes: &[HudNode],
        timing: FrameTiming,
        hovered_id: Option<&str>,
        enabled: bool,
    ) -> serde_json::Value {
        Self::build(nodes, timing, hovered_id, enabled)
            .and_then(|metadata| serde_json::to_value(metadata).ok())
            .unwrap_or(serde_json::Value::Null)
    }
}

/// Millimetre-free, deterministic pixel value: rounds away float noise without
/// inventing precision that the source geometry does not have.
fn px(value: f32) -> f64 {
    if value.is_finite() {
        f64::from((value * 1000.0).round() / 1000.0)
    } else {
        0.0
    }
}

/// Find the closest fully-separated painted neighbour on each of the four
/// sides (siblings and other branches alike). Overlapping or non-finite
/// rectangles produce no gap on that side.
fn nearest_neighbor_gaps(nodes: &[HudNode], node: &HudNode) -> NeighborGapsPx {
    const EPSILON: f32 = 0.01;
    let mut gaps = NeighborGapsPx {
        left: None,
        right: None,
        top: None,
        bottom: None,
    };
    if !node.bounds.is_finite() {
        return gaps;
    }
    for sibling in nodes.iter().filter(|other| {
        other.id != node.id && other.parent_id == node.parent_id && other.bounds.is_finite()
    }) {
        let bounds = sibling.bounds;
        if bounds.right() <= node.bounds.x + EPSILON {
            let gap = px((node.bounds.x - bounds.right()).max(0.0));
            gaps.left = Some(gaps.left.map_or(gap, |current| current.min(gap)));
        }
        if bounds.x >= node.bounds.right() - EPSILON {
            let gap = px((bounds.x - node.bounds.right()).max(0.0));
            gaps.right = Some(gaps.right.map_or(gap, |current| current.min(gap)));
        }
        if bounds.bottom() <= node.bounds.y + EPSILON {
            let gap = px((node.bounds.y - bounds.bottom()).max(0.0));
            gaps.top = Some(gaps.top.map_or(gap, |current| current.min(gap)));
        }
        if bounds.y >= node.bounds.bottom() - EPSILON {
            let gap = px((bounds.y - node.bounds.bottom()).max(0.0));
            gaps.bottom = Some(gaps.bottom.map_or(gap, |current| current.min(gap)));
        }
    }
    gaps
}

#[cfg(test)]
mod req448_tests {
    use super::*;

    fn node(id: &str, bounds: [f32; 4], parent: Option<&str>) -> HudNode {
        HudNode {
            id: id.to_owned(),
            label: format!("label-{id}"),
            bounds: PaintedBounds::from_array(bounds),
            parent_id: parent.map(str::to_owned),
        }
    }

    fn timing() -> FrameTiming {
        FrameTiming::new(120.0, 8.333, 3.0, 2.5, Some(16.6), "test", "test")
    }

    #[test]
    fn req448_parent_insets_are_derived_from_painted_bounds() {
        // Painted child is offset and smaller than its painted parent; the
        // four insets must be the actual gaps, not layout padding guesses.
        let nodes = vec![
            node("root", [0.0, 0.0, 400.0, 300.0], None),
            node("card", [100.0, 80.0, 200.0, 120.0], Some("root")),
        ];
        let metadata = InspectHudMetadata::build(&nodes, timing(), None, true).unwrap();
        let card = metadata
            .distances
            .iter()
            .find(|distance| distance.id == "card")
            .unwrap();
        let insets = card.parent_insets_px.unwrap();
        assert_eq!(
            (insets.left, insets.top, insets.right, insets.bottom),
            (100.0, 80.0, 100.0, 100.0),
            "insets must be measured from painted parent/child bounds: {insets:?}"
        );
        assert!(
            metadata
                .distances
                .iter()
                .find(|distance| distance.id == "root")
                .unwrap()
                .parent_insets_px
                .is_none()
        );
    }

    #[test]
    fn req448_neighbor_gaps_are_edge_to_edge_and_pick_the_nearest_neighbor() {
        let nodes = vec![
            node("root", [0.0, 0.0, 400.0, 300.0], None),
            node("a", [10.0, 20.0, 30.0, 40.0], Some("root")),
            node("b", [80.0, 20.0, 30.0, 40.0], Some("root")),
            node("c", [130.0, 20.0, 30.0, 40.0], Some("root")),
        ];
        let metadata = InspectHudMetadata::build(&nodes, timing(), None, true).unwrap();
        let a = metadata
            .distances
            .iter()
            .find(|distance| distance.id == "a")
            .unwrap();
        assert_eq!(a.nearest_neighbor_gaps_px.right, Some(40.0));
        assert_eq!(a.nearest_neighbor_gaps_px.left, None);
        let b = metadata
            .distances
            .iter()
            .find(|distance| distance.id == "b")
            .unwrap();
        assert_eq!(b.nearest_neighbor_gaps_px.left, Some(40.0));
        assert_eq!(
            b.nearest_neighbor_gaps_px.right,
            Some(20.0),
            "must choose the closest node on the right, not the first one"
        );
        let c = metadata
            .distances
            .iter()
            .find(|distance| distance.id == "c")
            .unwrap();
        assert_eq!(c.nearest_neighbor_gaps_px.left, Some(20.0));
    }

    #[test]
    fn req448_frame_timing_tracks_fps_and_gpu_frame_time_inputs() {
        let metadata = InspectHudMetadata::build(&[], timing(), Some("card"), true).unwrap();
        assert_eq!(metadata.frame_timing.fps, 120.0);
        assert_eq!(metadata.frame_timing.gpu_frame_time_ms, 2.5);
        assert_eq!(metadata.frame_timing.budget_ms, Some(16.6));
        assert!(metadata.frame_timing.measured);
        assert_eq!(metadata.hovered_id.as_deref(), Some("card"));

        // When FPS is not reported it is derived from the frame interval.
        let derived = FrameTiming::new(0.0, 20.0, 5.0, 1.0, None, "test", "test");
        assert_eq!(derived.fps, 50.0);
        assert_eq!(derived.frame_interval_ms, 20.0);

        let budget = FrameTiming::unmeasured_budget(None);
        assert_eq!(budget.fps, 60.0);
        assert!(!budget.measured);
        assert_eq!(budget.gpu_timing_source, GPU_TIMING_NOT_MEASURED);
    }

    #[test]
    fn req448_live_frame_metrics_map_to_hud_frame_timing() {
        let metrics = crate::app::FrameMetrics {
            frames_per_second: 60.0,
            frame_interval_ms: 16.666,
            tree_build_ms: 1.0,
            ui_record_ms: 2.0,
            canvas_record_ms: 3.0,
            gpu_submit_ms: 4.5,
            ..Default::default()
        };
        let timing = FrameTiming::from_frame_metrics(&metrics, None);
        assert_eq!(timing.fps, 60.0);
        assert_eq!(timing.gpu_frame_time_ms, 4.5);
        assert_eq!(timing.gpu_timing_source, GPU_TIMING_CPU_SUBMIT);
    }

    #[test]
    fn req448_metadata_is_absent_when_inspect_is_disabled() {
        let nodes = vec![node("a", [0.0, 0.0, 10.0, 10.0], None)];
        assert!(InspectHudMetadata::build(&nodes, timing(), None, false).is_none());
        assert_eq!(
            InspectHudMetadata::json_or_null(&nodes, timing(), None, false),
            serde_json::Value::Null
        );
    }

    #[test]
    fn req448_non_finite_bounds_do_not_leak_nan_into_pixels() {
        let nodes = vec![
            node("root", [0.0, 0.0, f32::NAN, 10.0], None),
            node("child", [5.0, 5.0, 10.0, 10.0], Some("root")),
        ];
        let metadata = InspectHudMetadata::build(&nodes, timing(), None, true).unwrap();
        assert!(metadata.distances.iter().all(|distance| {
            distance.parent_insets_px.is_none_or(|insets| {
                [insets.left, insets.top, insets.right, insets.bottom]
                    .iter()
                    .all(|value| value.is_finite())
            })
        }));
    }
}
