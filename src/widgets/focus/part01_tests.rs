use super::*;

fn path(slots: &[u32]) -> crate::view::NodePath {
    use crate::view::NodePathSegment;
    crate::view::NodePath {
        segments: slots.iter().copied().map(NodePathSegment::Slot).collect(),
    }
}

fn renderer_with_focus_ring() -> WidgetRenderer {
    let mut renderer = WidgetRenderer::new();
    for slots in [&[0][..], &[1, 0][..], &[1, 1][..], &[2][..]] {
        let identity = path(slots);
        renderer.focus_order.push(FocusTarget {
            id: crate::view::ViewId(slots.last().copied().unwrap_or(0) as u64),
            identity,
            is_text_field: false,
            is_slider: false,
            is_timeline: false,
            is_split_pane: false,
            is_drag_source: false,
            is_pagination: false,
        });
    }
    renderer.focused_button = Some(path(&[1, 0]));
    renderer
}

#[test]
fn declared_scope_wraps_tab_inside_its_descendants() {
    let mut renderer = renderer_with_focus_ring();
    let scopes = vec![path(&[1])];
    assert_eq!(
        renderer.focus_scope_for_navigation(&scopes),
        Some(path(&[1]))
    );
    assert!(renderer.move_focus_with_scopes(false, &scopes));
    assert_eq!(renderer.focused_button, Some(path(&[1, 1])));
    assert!(renderer.move_focus_with_scopes(false, &scopes));
    assert_eq!(renderer.focused_button, Some(path(&[1, 0])));
    assert!(renderer.move_focus_with_scopes(true, &scopes));
    assert_eq!(renderer.focused_button, Some(path(&[1, 1])));
}

#[test]
fn no_marker_keeps_the_original_global_ring() {
    let mut renderer = renderer_with_focus_ring();
    assert_eq!(renderer.focus_scope_for_navigation(&[]), None);
    assert!(renderer.move_focus_with_scopes(false, &[]));
    assert_eq!(renderer.focused_button, Some(path(&[1, 1])));
    assert!(renderer.move_focus_with_scopes(false, &[]));
    assert_eq!(renderer.focused_button, Some(path(&[2])));
}

#[test]
fn scope_resolution_prefers_the_innermost_marker() {
    let mut renderer = renderer_with_focus_ring();
    let scopes = vec![path(&[1]), path(&[1, 0])];
    assert_eq!(
        renderer.focus_scope_for_navigation(&scopes),
        Some(path(&[1, 0]))
    );
    renderer.focused_button = Some(path(&[3]));
    assert_eq!(renderer.focus_scope_for_navigation(&scopes), None);
}

#[test]
fn directional_focus_navigation_moves_between_timelines() {
    use crate::view::NodePath;
    let timeline = |identity: NodePath, x: f32| TimelineBounds {
        id: crate::view::ViewId(identity.segments.first().map_or(0, |_| 1)),
        identity,
        playhead: 0.0,
        duration: 10.0,
        zoom: None,
        offset: None,
        header_indent: 0.0,
        axis: crate::view::TimelineTimeAxis::Seconds,
        markers: Vec::new(),
        loop_region: None,
        loop_gesture_band: false,
        selection: None,
        x,
        y: 0.0,
        width: 120.0,
        height: 80.0,
        ruler_height: 20.0,
        disabled: false,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    };
    let left = path(&[0]);
    let right = path(&[1]);
    let mut renderer = WidgetRenderer::new();
    renderer.timeline_bounds = vec![timeline(left.clone(), 0.0), timeline(right.clone(), 200.0)];
    for identity in [left.clone(), right.clone()] {
        renderer.focus_order.push(FocusTarget {
            id: crate::view::ViewId(1),
            identity,
            is_text_field: false,
            is_slider: false,
            is_timeline: true,
            is_split_pane: false,
            is_drag_source: false,
            is_pagination: false,
        });
    }
    renderer.focused_timeline = Some(left);
    assert!(renderer.move_focus_direction_with_scopes(1, 0, &[]));
    assert_eq!(renderer.focused_timeline, Some(right));
}

#[test]
fn move_focus_advances_from_focused_pagination() {
    let mut renderer = WidgetRenderer::new();
    renderer.focus_order = vec![
        FocusTarget {
            id: ViewId(1),
            identity: path(&[0]),
            is_text_field: false,
            is_slider: false,
            is_timeline: false,
            is_split_pane: false,
            is_drag_source: false,
            is_pagination: true,
        },
        FocusTarget {
            id: ViewId(2),
            identity: path(&[1]),
            is_text_field: false,
            is_slider: false,
            is_timeline: false,
            is_split_pane: false,
            is_drag_source: false,
            is_pagination: false,
        },
    ];
    renderer.focused_pagination = Some(path(&[0]));
    assert!(renderer.move_focus_with_scopes(false, &[]));
    assert_eq!(renderer.focused_button, Some(path(&[1])));
    assert_eq!(renderer.focused_pagination, None);
}
