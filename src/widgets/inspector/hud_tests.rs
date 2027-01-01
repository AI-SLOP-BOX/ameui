//! Live pins for the REQ-448 `WidgetRenderer` inspector metadata API.
//! Registered from `inspector_overlay.rs`.

use super::*;
use crate::view::{NodePath, NodePathSegment, ViewId};

fn metrics() -> crate::app::FrameMetrics {
    crate::app::FrameMetrics {
        frame_index: 3,
        frames_per_second: 60.0,
        frame_interval_ms: 16.666,
        gpu_submit_ms: 4.5,
        node_count: 3,
        ..Default::default()
    }
}

fn node(id: u64, path: NodePath, paint: [f32; 4], layout: [f32; 4]) -> InspectorNodeBounds {
    let depth = path.segments.len().saturating_sub(1);
    InspectorNodeBounds {
        id: ViewId(id),
        identity: path,
        kind: "Padding",
        label: format!("node-{id}"),
        layout: None,
        accessibility: None,
        depth,
        x: layout[0],
        y: layout[1],
        width: layout[2],
        height: layout[3],
        paint_x: paint[0],
        paint_y: paint[1],
        paint_width: paint[2],
        paint_height: paint[3],
        clip_x: 0.0,
        clip_y: 0.0,
        clip_width: 0.0,
        clip_height: 0.0,
        is_clipped: false,
        clips: Vec::new(),
    }
}

#[test]
fn inspector_api_is_absent_when_inspect_is_disabled() {
    let renderer = WidgetRenderer::new();
    assert!(renderer.inspect_hud_metadata(metrics()).is_none());
    assert_eq!(
        renderer.inspect_hud_json(metrics()),
        serde_json::Value::Null
    );
}

#[test]
fn inspector_api_measures_painted_bounds_and_live_frame_timing() {
    let mut renderer = WidgetRenderer::new();
    renderer.set_layout_inspector_enabled(true);
    // Painted bounds differ from layout bounds on purpose: a builder that uses
    // `x/y/width/height` instead of `paint_*` cannot pass these assertions.
    renderer.inspector_nodes.push(node(
        1,
        NodePath::default(),
        [0.0, 0.0, 400.0, 300.0],
        [0.0, 0.0, 400.0, 300.0],
    ));
    renderer.inspector_nodes.push(node(
        2,
        NodePath {
            segments: vec![NodePathSegment::Slot(0)],
        },
        [20.0, 30.0, 100.0, 50.0],
        [0.0, 0.0, 100.0, 50.0],
    ));
    renderer.inspector_nodes.push(node(
        3,
        NodePath {
            segments: vec![NodePathSegment::Slot(1)],
        },
        [180.0, 30.0, 100.0, 50.0],
        [0.0, 0.0, 100.0, 50.0],
    ));
    renderer.inspector_hovered = Some(NodePath {
        segments: vec![NodePathSegment::Slot(0)],
    });

    let hud = renderer
        .inspect_hud_metadata(metrics())
        .expect("inspect mode exposes HUD metadata");
    let child = hud
        .distances
        .iter()
        .find(|distance| distance.id == "2")
        .expect("child distance record");
    let insets = child.parent_insets_px.expect("parent insets");
    assert_eq!((insets.left, insets.top), (20.0, 30.0));
    assert_eq!((insets.right, insets.bottom), (280.0, 220.0));
    assert_eq!(
        child.nearest_neighbor_gaps_px.right,
        Some(60.0),
        "edge-to-edge painted neighbour gap: {:?}",
        child.nearest_neighbor_gaps_px
    );
    assert_eq!(hud.hovered_id.as_deref(), Some("2"));
    assert_eq!(hud.frame_timing.fps, 60.0);
    assert_eq!(hud.frame_timing.gpu_frame_time_ms, 4.5);

    let json = renderer.inspect_hud_json(metrics());
    assert_eq!(json["distances"].as_array().map(Vec::len), Some(3));
    assert_eq!(json["frame_timing"]["fps"], 60.0);
}

#[test]
fn inspector_depth_counts_each_nesting_level() {
    use crate::app::Viewport;
    use crate::state::StateContext;
    use crate::view::View;

    let tree = View::VStack(vec![View::VStack(vec![View::Text("child".to_owned())])])
        .build()
        .expect("builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_layout_inspector_enabled(true);
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 320,
                height: 200,
            },
            &mut states,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("draws");
    let root_depth = renderer.inspector_nodes[0].depth;
    let text = renderer
        .inspector_nodes
        .iter()
        .find(|node| node.kind == "Text")
        .expect("text node recorded");
    assert_eq!(
        text.depth,
        root_depth + 2,
        "a grandchild must be two levels deeper than the root"
    );
}
