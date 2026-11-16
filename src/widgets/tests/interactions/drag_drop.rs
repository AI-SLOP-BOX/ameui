use super::super::*;

#[test]
fn external_file_drop_targets_filter_by_payload_category() {
    use crate::view::{DropAccept, DropPreview, NodePath, ViewId};

    let mut renderer = WidgetRenderer::new();
    renderer.drop_target_bounds.push(DropTargetBounds {
        id: ViewId(7),
        identity: NodePath::default(),
        action_id: "import_image".to_owned(),
        accepts: vec![DropAccept::Image],
        preview: DropPreview::Highlight,
        x: 10.0,
        y: 10.0,
        width: 100.0,
        height: 100.0,
        clips: Vec::new(),
        scroll_identity: None,
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });

    assert!(
        renderer
            .external_drop_target_at(20.0, 20.0, "/tmp/cover.PNG")
            .is_some()
    );
    assert!(
        renderer
            .external_drop_target_at(20.0, 20.0, "/tmp/notes.txt")
            .is_none()
    );
    assert!(
        renderer
            .external_drop_target_at(20.0, 20.0, "/tmp/no-extension")
            .is_none()
    );
}

#[test]
fn external_internal_drag_tracks_and_resolves_managed_window_drop_target() {
    use crate::{
        event::DropPosition,
        view::{DropAccept, DropPreview, NodePath, ViewId},
    };

    let mut renderer = WidgetRenderer::new();
    renderer.drop_target_bounds.push(DropTargetBounds {
        id: ViewId(12),
        identity: NodePath::default(),
        action_id: "dock.group.inspector".to_owned(),
        accepts: vec![DropAccept::Internal],
        preview: DropPreview::Dock,
        x: 20.0,
        y: 30.0,
        width: 160.0,
        height: 120.0,
        clips: Vec::new(),
        scroll_identity: None,
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });

    renderer.update_external_internal_drag("scene".to_owned(), 30.0, 80.0);
    assert_eq!(
        renderer.external_internal_drop_target_at(30.0, 80.0),
        Some((
            ViewId(12),
            "dock.group.inspector".to_owned(),
            "scene".to_owned(),
            DropPosition::Left,
        ))
    );
    assert!(renderer.move_external_internal_drag(175.0, 80.0));
    assert_eq!(
        renderer.external_internal_drop_target_at(175.0, 80.0),
        Some((
            ViewId(12),
            "dock.group.inspector".to_owned(),
            "scene".to_owned(),
            DropPosition::Right,
        ))
    );
    assert!(renderer.clear_external_internal_drag());
    assert_eq!(renderer.external_internal_drop_target_at(175.0, 80.0), None);
}

#[test]
fn dock_panel_targets_reject_unrelated_internal_payloads() {
    use crate::{
        event::DropPosition,
        view::{DropAccept, DropPreview, NodePath, ViewId},
    };

    let mut renderer = WidgetRenderer::new();
    renderer.drop_target_bounds.push(DropTargetBounds {
        id: ViewId(42),
        identity: NodePath::default(),
        action_id: "ame.dock.group.main".to_owned(),
        accepts: vec![DropAccept::DockPanel],
        preview: DropPreview::Dock,
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 100.0,
        clips: Vec::new(),
        scroll_identity: None,
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });

    renderer.update_external_internal_drag("scene".to_owned(), 50.0, 50.0);
    assert_eq!(renderer.external_internal_drop_target_at(50.0, 50.0), None);
    renderer.update_external_internal_drag("ame.dock.panel.scene".to_owned(), 50.0, 50.0);
    assert_eq!(
        renderer.external_internal_drop_target_at(50.0, 50.0),
        Some((
            ViewId(42),
            "ame.dock.group.main".to_owned(),
            "ame.dock.panel.scene".to_owned(),
            DropPosition::Inside,
        ))
    );
}

#[test]
fn suspended_pointer_drag_keeps_its_payload_until_source_reentry() {
    use crate::view::{NodePath, ViewId};

    let mut renderer = WidgetRenderer::new();
    renderer.drag_source_bounds.push(DragSourceBounds {
        id: ViewId(13),
        identity: NodePath::default(),
        action_id: "dock.panel".to_owned(),
        payload: "scene".to_owned(),
        x: 10.0,
        y: 10.0,
        width: 80.0,
        height: 32.0,
        clips: Vec::new(),
    });

    assert!(renderer.begin_pointer_drag(20.0, 20.0));
    assert_eq!(renderer.active_pointer_drag_payload(), None);
    assert_eq!(
        renderer.update_pointer_drag(30.0, 20.0),
        Some((ViewId(13), "dock.panel".to_owned(), "scene".to_owned()))
    );
    assert!(renderer.suspend_pointer_drag());
    assert_eq!(
        renderer.active_pointer_drag_payload().as_deref(),
        Some("scene")
    );
    assert!(
        renderer
            .pending_pointer_drag
            .as_ref()
            .is_some_and(|drag| drag.suspended)
    );

    assert_eq!(renderer.update_pointer_drag(35.0, 20.0), None);
    assert!(
        renderer
            .pending_pointer_drag
            .as_ref()
            .is_some_and(|drag| !drag.suspended)
    );
}

#[test]
fn inspecting_local_drop_target_does_not_consume_pointer_drag() {
    use crate::view::{DropAccept, DropPreview, NodePath, ViewId};

    let mut renderer = WidgetRenderer::new();
    renderer.drop_target_bounds.push(DropTargetBounds {
        id: ViewId(14),
        identity: NodePath::default(),
        action_id: "dock.local".to_owned(),
        accepts: vec![DropAccept::Internal],
        preview: DropPreview::Dock,
        x: 20.0,
        y: 30.0,
        width: 160.0,
        height: 120.0,
        clips: Vec::new(),
        scroll_identity: None,
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    renderer.pending_pointer_drag = Some(PendingPointerDrag {
        source_id: ViewId(13),
        action_id: "dock.panel".to_owned(),
        payload: "scene".to_owned(),
        source_width: 80.0,
        source_height: 32.0,
        start_x: 30.0,
        start_y: 40.0,
        current_x: 30.0,
        current_y: 40.0,
        active: true,
        suspended: false,
    });

    let target = renderer
        .active_pointer_drop_target_at(30.0, 80.0)
        .expect("active local target can be inspected");
    assert_eq!(target.0, ViewId(14));
    assert_eq!(target.1, "dock.local");
    assert_eq!(target.2, "scene");
    assert_eq!(
        renderer.active_pointer_drag_payload().as_deref(),
        Some("scene"),
        "inspection must leave the ordinary release path intact"
    );
}

#[test]
fn docking_drop_targets_distinguish_all_four_edges_and_center() {
    use crate::{
        event::DropPosition,
        view::{DropAccept, DropPreview, NodePath, ViewId},
    };

    let target = DropTargetBounds {
        id: ViewId(8),
        identity: NodePath::default(),
        action_id: "dock_group.main".to_owned(),
        accepts: vec![DropAccept::Internal],
        preview: DropPreview::Dock,
        x: 10.0,
        y: 20.0,
        width: 200.0,
        height: 120.0,
        clips: Vec::new(),
        scroll_identity: None,
    };

    for (x, y, expected) in [
        (12.0, 80.0, DropPosition::Left),
        (208.0, 80.0, DropPosition::Right),
        (110.0, 22.0, DropPosition::Top),
        (110.0, 138.0, DropPosition::Bottom),
        (110.0, 80.0, DropPosition::Inside),
    ] {
        assert_eq!(drop_position(&target, x, y), expected);
    }
}

#[test]
fn drop_target_paint_geometry_matches_interaction_geometry() {
    use crate::view::{DropAccept, DropPreview, NodePath, ViewId};

    let clips = vec![ClipBounds {
        x: 20.0,
        y: 30.0,
        width: 180.0,
        height: 100.0,
    }];
    for preview in [
        DropPreview::InsertionMarker,
        DropPreview::Dock,
        DropPreview::Outline,
        DropPreview::Highlight,
        DropPreview::Ghost,
        DropPreview::None,
    ] {
        let target = DropTargetBounds {
            id: ViewId(9),
            identity: NodePath::default(),
            action_id: "drop.geometry".to_owned(),
            accepts: vec![DropAccept::Internal],
            preview,
            x: 10.0,
            y: 20.0,
            width: 200.0,
            height: 120.0,
            clips: clips.clone(),
            scroll_identity: None,
        };

        for (x, y) in [
            (20.0, 30.0),
            (40.0, 75.0),
            (110.0, 80.0),
            (199.0, 129.0),
            (200.0, 130.0),
            (220.0, 130.0),
        ] {
            assert_eq!(
                contains_drop_target(&target, x, y),
                contains_drop_target_region(
                    target.x,
                    target.y,
                    target.width,
                    target.height,
                    &target.clips,
                    x,
                    y,
                ),
            );
            assert_eq!(
                drop_position(&target, x, y),
                drop_position_for_rect(
                    target.preview,
                    [target.x, target.y, target.width, target.height],
                    x,
                    y,
                ),
            );
        }
    }
}
