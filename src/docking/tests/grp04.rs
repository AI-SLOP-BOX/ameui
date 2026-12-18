//! Pins proving the live docking tree drives the pure `workspace` model.

use crate::workspace::{LayoutPolicy, PanelPlacement, Rect, Viewport, Workspace, clamp_rect};

use super::*;

#[test]
fn live_dock_panel_rects_come_from_split_ratios_and_are_clamped() {
    let live = layout();
    let viewport = Viewport::new(-100.0, 50.0, 400.0, 300.0);
    let rects = live.panel_rects(viewport);

    // Real split math: 0.4 horizontal split of a 400px-wide monitor.
    let left = clamp_rect(Rect::new(-100.0, 50.0, 160.0, 300.0), viewport);
    let right = clamp_rect(Rect::new(60.0, 50.0, 240.0, 300.0), viewport);
    assert_eq!(rects.get("scene"), Some(&left));
    assert_eq!(rects.get("assets"), Some(&left));
    assert_eq!(rects.get("inspector"), Some(&right));
    for rect in rects.values() {
        assert!(rect.is_within(viewport), "dock rect off-screen: {rect:?}");
    }

    // A non-zero-origin monitor keeps every rect in that monitor's coordinates.
    let monitor = Viewport::new(-1920.0, 0.0, 1920.0, 1080.0);
    assert!(
        live.panel_rect("scene", monitor)
            .unwrap()
            .is_within(monitor)
    );
    assert_eq!(
        live.panel_dock_side("scene"),
        Some(crate::workspace::DockSide::Left)
    );
    assert_eq!(
        live.panel_dock_side("inspector"),
        Some(crate::workspace::DockSide::Right)
    );
}

#[test]
fn floating_drop_origin_is_clamped_by_the_pure_workspace_model() {
    let live = layout();
    let viewport = Viewport::size(1000.0, 600.0);

    // The source panel's real dock rect supplies the floating window size:
    // "inspector" is the right 60% => 600x480 (height capped to the default
    // floating size) in a 1000x600 monitor, so the clamped origin is (400, 120).
    let (x, y) = clamped_floating_origin(&live, "inspector", 100_000, 100_000, viewport);
    assert_eq!((x, y), (400, 120));

    // A second monitor at a negative origin clamps to its own edges.
    let second = Viewport::new(-1920.0, 0.0, 1920.0, 1080.0);
    let (x, y) = clamped_floating_origin(&live, "scene", -5_000, -500, second);
    assert_eq!((x, y), (-1920, 0));

    // Inside the monitor the drop point is unaffected (default compatible).
    let (x, y) = clamped_floating_origin(&live, "scene", 120, 90, viewport);
    assert_eq!((x, y), (120, 90));
    assert_eq!(
        first_offscreen_panel(&live, viewport),
        None,
        "clamped live rects are always on-screen"
    );
}

#[test]
fn workspace_snapshot_is_observable_from_live_docking_state() {
    let context = StateContext::default();
    let workspace = DockWorkspace::new(&context, layout());
    let viewport = Viewport::size(800.0, 600.0);
    let snapshot = workspace.workspace_snapshot("editor", viewport);

    assert_eq!(snapshot.name, "editor");
    assert_eq!(snapshot.panels.len(), 3);
    for panel in snapshot.panels.values() {
        assert!(panel.placement.rect().is_within(viewport));
    }
    assert!(matches!(
        snapshot.panels.get("inspector").unwrap().placement,
        PanelPlacement::Split { ratio, .. } if (ratio - 0.4).abs() < f64::EPSILON as f32
    ));

    // The snapshot is detached: a later live topology change is not reflected
    // until the host takes a new one.
    workspace.layout_state().update(|layout| {
        let _ = layout.apply_action(DockAction::ClosePanel {
            panel: "assets".to_owned(),
        });
    });
    assert_eq!(snapshot.panels.len(), 3);
    let updated = workspace.workspace_snapshot("editor", viewport);
    assert_eq!(updated.panels.len(), 2);
    assert!(!updated.panels.contains_key("assets"));
    assert_eq!(
        workspace.panel_rect("inspector", viewport),
        updated.panels.get("inspector").map(|p| p.placement.rect())
    );

    // The shared, multi-window view exposes the same live snapshot.
    let group = DockWorkspaceGroup::new(&context, [("main", layout())]).unwrap();
    let from_group = group
        .workspace_snapshot("main", "editor", viewport)
        .expect("main workspace is open");
    assert_eq!(from_group.panels.len(), 3);
    let window = group.workspace("main").unwrap();
    assert_eq!(
        window.workspace_snapshot("editor", viewport).unwrap(),
        from_group
    );
}

#[test]
fn layout_policy_tabifies_auxiliary_panels_in_a_live_dock_snapshot() {
    let context = StateContext::default();
    let workspace = DockWorkspace::new(&context, layout());
    let policy = LayoutPolicy {
        tabify_below_width: 1000.0,
        ..LayoutPolicy::default()
    };

    let narrow =
        workspace.workspace_snapshot_with_policy("editor", Viewport::size(800.0, 600.0), &policy);
    assert!(matches!(
        narrow.panels.get("assets").unwrap().placement,
        PanelPlacement::Tab { ref group, .. } if group == "auxiliary"
    ));
    // The only/active tabs stay primary content with their split geometry.
    assert!(matches!(
        narrow.panels.get("scene").unwrap().placement,
        PanelPlacement::Split { .. }
    ));
    assert!(matches!(
        narrow.panels.get("inspector").unwrap().placement,
        PanelPlacement::Split { .. }
    ));

    let wide =
        workspace.workspace_snapshot_with_policy("editor", Viewport::size(1920.0, 1080.0), &policy);
    assert!(matches!(
        wide.panels.get("assets").unwrap().placement,
        PanelPlacement::Split { .. }
    ));

    // The policy output is a normal workspace snapshot: it can be restored
    // against a new monitor with all panels still inside the viewport.
    let restored = Workspace::restore(&narrow, Viewport::size(640.0, 480.0));
    assert_eq!(restored.panel_names().count(), 3);
    for name in restored.panel_names() {
        assert!(
            restored
                .panel(name)
                .unwrap()
                .placement
                .rect()
                .is_within(Viewport::size(640.0, 480.0))
        );
    }
}

#[test]
fn panel_ids_returns_all_panels_in_tree_order() {
    let layout = DockLayout::split(
        "root_split",
        StackAxis::Horizontal,
        0.5,
        DockLayout::tabs("g1", ["left", "center"], None).unwrap(),
        DockLayout::tabs("g2", ["right"], None).unwrap(),
    )
    .unwrap();
    assert_eq!(layout.panel_ids(), vec!["left", "center", "right"]);
}

#[test]
fn apply_host_action_open_rejects_only_synthetic_sentinels() {
    let mut live = DockLayout::tabs("tabs", ["one"], Some("one".into())).unwrap();

    let action_id = "__ame_dock__dock|on_change|open|tabs";
    assert_eq!(
        apply_host_action(
            &mut live,
            action_id,
            Some(&ActionValue::Text("__ame_open_panel__".to_owned()))
        ),
        None
    );
    assert_eq!(
        apply_host_action(
            &mut live,
            action_id,
            Some(&ActionValue::Text("__ame_open_panel___".to_owned()))
        ),
        None
    );
    let opened = apply_host_action(
        &mut live,
        action_id,
        Some(&ActionValue::Text("__ame_open_panel__custom".to_owned())),
    );
    assert_eq!(
        opened,
        Some(DockAction::OpenPanel {
            tab_group: "tabs".to_owned(),
            panel: "__ame_open_panel__custom".to_owned(),
        })
    );
}
