//! Headless geometry measurement: layout metrics, overflow, and clip
//! diagnostics that turn visual QA into repeatable assertions.

use ame_ui::{
    app::{App, Viewport},
    testing::UiTestHarness,
    view::{Button, View, ViewKind},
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

struct OffsetApp(std::rc::Rc<std::cell::Cell<bool>>, i32, i32);

impl App for OffsetApp {
    fn view(&mut self) -> View {
        let clicked = std::rc::Rc::clone(&self.0);
        View::Stack {
            axis: ame_ui::view::StackAxis::Vertical,
            spacing: 8,
            children: vec![
                View::Button(Button("Before".to_owned())).frame(Some(60), Some(28)),
                View::Button(Button("Moved".to_owned()).on_press(move |_| clicked.set(true)))
                    .frame(Some(60), Some(28))
                    .offset(self.1, self.2),
                View::Button(Button("After".to_owned())).frame(Some(60), Some(28)),
            ],
        }
        .frame(Some(240), Some(140))
    }
}

#[test]
fn offset_moves_paint_and_hit_bounds_without_reflowing_following_siblings() {
    let clicked = std::rc::Rc::new(std::cell::Cell::new(false));
    let baseline = UiTestHarness::new(
        OffsetApp(std::rc::Rc::clone(&clicked), 0, 0),
        Viewport {
            width: 280,
            height: 180,
        },
    )
    .unwrap();
    let mut harness = UiTestHarness::new(
        OffsetApp(std::rc::Rc::clone(&clicked), 20, 12),
        Viewport {
            width: 280,
            height: 180,
        },
    )
    .unwrap();
    let moved = harness.find_button("Moved").unwrap();
    let after = harness.find_button("After").unwrap();
    let moved_bounds = harness.button_bounds(moved).unwrap();
    let after_bounds = harness.button_bounds(after).unwrap();
    let baseline_moved = baseline
        .button_bounds(baseline.find_button("Moved").unwrap())
        .unwrap();
    let baseline_after = baseline
        .button_bounds(baseline.find_button("After").unwrap())
        .unwrap();
    assert!(
        (moved_bounds[0] - baseline_moved[0] - 20.0).abs() < 0.1,
        "{baseline_moved:?} -> {moved_bounds:?}"
    );
    assert!(
        (moved_bounds[1] - baseline_moved[1] - 12.0).abs() < 0.1,
        "{baseline_moved:?} -> {moved_bounds:?}"
    );
    assert!(
        (after_bounds[1] - baseline_after[1]).abs() < 0.1,
        "{baseline_after:?} -> {after_bounds:?}"
    );
    assert!(harness.click_button(moved).unwrap());
    assert!(clicked.get());
}
