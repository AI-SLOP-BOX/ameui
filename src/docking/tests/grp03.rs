use super::*;
use crate::widgets::pane_ops::{collect_leaves, merge_pane, split_leaf};

/// PIN (REQ-466): a real headless drag-drop on a dock tab splits one pane into
/// two (N -> N+1 tab groups), and a second drag-drop onto the sibling pane's
/// center rejoins them (N+1 -> N). The pure `pane_ops` rewrites are the oracle
/// for the resulting tree shape, so the gesture and the helper model cannot
/// drift apart. The pane count is the number of leaves in the projected
/// [`crate::widgets::pane_ops::PaneTree`] (one leaf per tab group).
#[test]
fn drag_drop_splits_and_rejoins_pane_tree() {
    use crate::{
        app::{App, Viewport},
        event::AmeEvent,
        testing::UiTestHarness,
        view::{View, ViewKind, ViewNode},
    };

    // `DockPanel` is intentionally not `Clone`, so rebuild the panel map from
    // plain data on every `view()` call (the harness rebuilds after each drag).
    // A native host routes decoded drop events into the group; the harness
    // delivers them as `ActionInvoked`, so mirror that dispatch here.
    struct Workspace {
        group: DockWorkspaceGroup,
        window: DockWorkspaceWindow,
        panels: Vec<(String, String, String)>,
    }
    impl App for Workspace {
        fn view(&mut self) -> View {
            let panels = self
                .panels
                .iter()
                .map(|(id, title, text)| {
                    (
                        id.clone(),
                        DockPanel::new(title.clone(), View::Text(text.clone())),
                    )
                })
                .collect();
            self.window.to_view(panels).unwrap()
        }

        fn on_event(&mut self, event: &AmeEvent) {
            if let AmeEvent::ActionInvoked {
                action_id,
                value: Some(value),
                ..
            } = event
                && let Some(action) = DockAction::from_drop_event(action_id, value)
            {
                self.group.apply_action("main", action).unwrap();
            }
        }
    }

    fn find_drag(node: &ViewNode, payload: &str) -> Option<crate::view::ViewId> {
        matches!(&node.kind, ViewKind::DragSource { payload: p, .. } if p == payload)
            .then_some(node.id)
            .or_else(|| {
                node.children
                    .iter()
                    .find_map(|child| find_drag(child, payload))
            })
    }

    fn find_drop(node: &ViewNode, action_id: &str) -> Option<crate::view::ViewId> {
        matches!(&node.kind, ViewKind::DropTarget { action_id: id, .. } if id == action_id)
            .then_some(node.id)
            .or_else(|| {
                node.children
                    .iter()
                    .find_map(|child| find_drop(child, action_id))
            })
    }

    let context = StateContext::default();
    let group = DockWorkspaceGroup::new(
        &context,
        [(
            "main",
            DockLayout::tabs("main_tabs", ["scene", "inspector"], Some("scene".into())).unwrap(),
        )],
    )
    .unwrap();

    // N panes before the gesture: one tab group holding two tabs.
    let before = group.pane_tree("main").expect("workspace exists");
    assert_eq!(collect_leaves(&before), ["main_tabs"]);
    let n = collect_leaves(&before).len();

    let panels = vec![
        ("scene".into(), "Scene".into(), "Scene content".into()),
        (
            "inspector".into(),
            "Inspector".into(),
            "Inspector content".into(),
        ),
    ];
    let mut harness = UiTestHarness::new(
        Workspace {
            window: group.workspace("main").unwrap(),
            group: group.clone(),
            panels,
        },
        Viewport {
            width: 720,
            height: 480,
        },
    )
    .unwrap();

    // Drag the `scene` tab onto the bottom edge of its own tab group. The
    // dock drop preview turns the edge zone into a vertical split, so the
    // dragged tab lands in a freshly generated sibling tab group.
    let source = find_drag(&harness.tree().root, "ame.dock.panel.scene").unwrap();
    let target = find_drop(&harness.tree().root, "ame.dock.group.main_tabs").unwrap();
    let bounds = harness.layout_metrics(target).unwrap().bounds;
    let x = f64::from(bounds[0] + bounds[2] * 0.5);
    let y = f64::from(bounds[1] + bounds[3] * 0.9);
    assert!(harness.drag_and_drop(source, x, y).unwrap());

    let split = group.pane_tree("main").expect("workspace still exists");
    let split_leaves = collect_leaves(&split);
    assert_eq!(
        split_leaves.len(),
        n + 1,
        "drag-drop split must add exactly one pane: {split_leaves:?}"
    );
    assert_eq!(
        split_leaves,
        collect_leaves(
            &split_leaf(&before, "main_tabs", "dock_tabs_1", 'y', 0.5).expect("valid split")
        ),
        "split tree must match the pane_ops rewrite"
    );
    group.layout_state().get()["main"].validate().unwrap();

    // Drag that tab back onto the sibling pane's center. The dock drop
    // preview resolves to `Inside`, so the tab rejoins its neighbour and the
    // now-empty split branch collapses away.
    let source = find_drag(&harness.tree().root, "ame.dock.panel.scene").unwrap();
    let target = find_drop(&harness.tree().root, "ame.dock.group.main_tabs").unwrap();
    let bounds = harness.layout_metrics(target).unwrap().bounds;
    let x = f64::from(bounds[0] + bounds[2] * 0.5);
    let y = f64::from(bounds[1] + bounds[3] * 0.5);
    assert!(harness.drag_and_drop(source, x, y).unwrap());

    let merged = group.pane_tree("main").expect("workspace still exists");
    assert_eq!(
        collect_leaves(&merged).len(),
        n,
        "drag-drop merge must remove the split pane: {:?}",
        collect_leaves(&merged)
    );
    assert_eq!(
        merged,
        merge_pane(&split, "dock_tabs_1").expect("new pane is a direct child"),
        "merged tree must match the pane_ops rewrite"
    );
    let layouts = group.layout_state().get();
    assert!(
        matches!(layouts["main"].root(), DockNode::Tabs { panels, .. }
            if panels == &["inspector", "scene"])
    );
    layouts["main"].validate().unwrap();
}
