//! Headless geometry measurement: layout metrics, overflow, and clip
//! diagnostics that turn visual QA into repeatable assertions.

use ame_ui::{
    app::{App, Viewport},
    testing::UiTestHarness,
    view::{View, ViewKind},
};

struct AlignmentApp;

impl App for AlignmentApp {
    fn view(&mut self) -> View {
        View::VStack(vec![View::Text("child".into()).frame(Some(40), Some(20))])
            .frame(Some(200), Some(100))
    }
}

fn find_kind(
    node: &ame_ui::view::ViewNode,
    kind: fn(&ViewKind) -> bool,
) -> Option<ame_ui::view::ViewId> {
    if kind(&node.kind) {
        return Some(node.id);
    }
    node.children
        .iter()
        .find_map(|child| find_kind(child, kind))
}

#[test]
fn layout_metrics_report_absolute_center_offset_from_direct_parent() {
    let harness = UiTestHarness::new(
        AlignmentApp,
        Viewport {
            width: 240,
            height: 140,
        },
    )
    .unwrap();
    let id = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Text(_))
    })
    .unwrap();
    let metrics = harness.layout_metrics(id).unwrap();
    let parent = metrics.parent_bounds.unwrap();

    assert_eq!(
        metrics.center,
        [
            metrics.bounds[0] + metrics.bounds[2] * 0.5,
            metrics.bounds[1] + metrics.bounds[3] * 0.5
        ]
    );
    assert_eq!(
        metrics.parent_center_delta,
        Some([
            metrics.center[0] - (parent[0] + parent[2] * 0.5),
            metrics.center[1] - (parent[1] + parent[3] * 0.5),
        ])
    );
    assert_eq!(
        metrics.is_centered(0.0),
        metrics.parent_center_delta == Some([0.0, 0.0])
    );
    assert!(
        harness
            .layout_metrics(harness.tree().root.id)
            .unwrap()
            .parent_bounds
            .is_none()
    );
}

struct FluidApp;

impl App for FluidApp {
    fn view(&mut self) -> View {
        View::VStack(vec![View::Text("fluid".into())])
    }
}

#[test]
fn resize_relayouts_and_the_report_tracks_the_new_geometry() {
    let mut harness = UiTestHarness::new(
        FluidApp,
        Viewport {
            width: 240,
            height: 140,
        },
    )
    .unwrap();
    let id = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Text(_))
    })
    .unwrap();
    let before = harness.layout_metrics(id).unwrap();
    assert_eq!(before.parent_bounds.unwrap()[2], 192.0);

    // The shell fills the viewport, so the text's parent grows with the
    // resize while the intrinsic text keeps its own width.
    harness
        .resize(Viewport {
            width: 480,
            height: 280,
        })
        .unwrap();
    let id = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Text(_))
    })
    .unwrap();
    let after = harness.layout_metrics(id).unwrap();
    assert_eq!(after.parent_bounds.unwrap()[2], 432.0, "{after:?}");
    assert_eq!(after.bounds[2], before.bounds[2]);
}

struct OverflowApp;

impl App for OverflowApp {
    fn view(&mut self) -> View {
        View::VStack(vec![View::Frame {
            width: Some(240),
            height: Some(20),
            child: Box::new(View::Spacer),
        }])
        .frame(Some(100), Some(100))
    }
}

#[test]
fn layout_overflows_report_children_that_escape_their_parent() {
    let harness = UiTestHarness::new(
        OverflowApp,
        Viewport {
            width: 320,
            height: 200,
        },
    )
    .unwrap();
    let overflows = harness.layout_overflows();
    assert_eq!(overflows.len(), 1, "{overflows:?}");
    let overflow = &overflows[0];
    assert!(overflow.horizontal);
    assert!(!overflow.vertical);
    assert!(
        overflow.overflow_x > 100.0,
        "a 240px child inside a 100px stack overflows by at least 140px"
    );
}

struct ClippedApp;

impl App for ClippedApp {
    fn view(&mut self) -> View {
        View::ScrollView {
            height: 60,
            follow_bottom: false,
            scroll_to: None,
            children: vec![View::VStack(
                (0..6)
                    .map(|index| View::Text(format!("row {index}")))
                    .collect(),
            )],
        }
    }
}

#[test]
fn paint_clips_report_nodes_hidden_behind_a_scroll_viewport() {
    let mut harness = UiTestHarness::new(
        ClippedApp,
        Viewport {
            width: 240,
            height: 200,
        },
    )
    .unwrap();
    let clips = harness.paint_clips().unwrap();
    assert!(
        clips
            .iter()
            .any(|clip| clip.visible_bounds[2] < clip.bounds[2]
                || clip.visible_bounds[3] < clip.bounds[3]),
        "rows beyond the 60px scroll viewport must be clipped: {clips:?}"
    );
}
