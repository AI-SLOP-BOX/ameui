use super::*;

#[test]
fn scroll_controller_ensure_visible_reveals_a_mounted_descendant() {
    let tree = View::ScrollView {
        height: 100,
        follow_bottom: false,
        scroll_to: None,
        id: Some("main".to_owned()),
        children: (0..6)
            .map(|index| View::Frame {
                width: None,
                height: Some(48),
                child: Box::new(View::Text(if index == 5 {
                    "Target row".to_owned()
                } else {
                    format!("Row {index}")
                })),
            })
            .collect(),
    }
    .frame(None, Some(100))
    .build()
    .expect("scroll tree builds")
    .tree;
    fn find_target(node: &ViewNode) -> Option<ViewId> {
        if matches!(&node.kind, ViewKind::Text(text) if text == "Target row") {
            return Some(node.id);
        }
        node.children.iter().find_map(find_target)
    }
    let target = find_target(&tree.root).expect("target row is mounted");
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 120,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("scroll view draws");

    assert!(renderer.request_ensure_visible("main", target, 0));
    let motion = renderer
        .scroll_bounds
        .iter()
        .find(|bounds| bounds.id.as_deref() == Some("main"))
        .expect("scroll bounds are recorded")
        .motion
        .clone();
    let revealed_offset = motion.get().offset;
    assert!(
        revealed_offset > 0.0,
        "target below the viewport must scroll"
    );
    assert!(renderer.request_ensure_visible("main", target, 0));
    assert_eq!(motion.get().offset, revealed_offset);
}

#[test]
fn tabs_view_restores_page_scroll_position_after_switching_away_and_back() {
    fn tab_tree(selected: &str) -> ViewTree {
        let scroll_page = |name: &str| View::ScrollView {
            height: 180,
            follow_bottom: false,
            scroll_to: None,
            id: None,
            children: vec![View::Frame {
                width: None,
                height: Some(900),
                child: Box::new(View::Text(name.to_owned())),
            }],
        };
        crate::view::TabsView::new(selected, "tabs.changed")
            .page(crate::view::TabPage::new(
                "general",
                "General",
                scroll_page("General page"),
            ))
            .page(crate::view::TabPage::new(
                "advanced",
                "Advanced",
                scroll_page("Advanced page"),
            ))
            .into_view()
            .expect("tabs build")
            .frame(None, Some(320))
            .build()
            .expect("tab tree builds")
            .tree
    }

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    let viewport = crate::app::Viewport {
        width: 480,
        height: 360,
    };

    renderer
        .draw(
            &mut scene,
            &tab_tree("general"),
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("general tab draws");
    let general_scroll = renderer
        .scroll_bounds
        .iter()
        .find(|bounds| bounds.max_offset > 0.0)
        .expect("general page has a scroll view")
        .clone();
    let pointer_x = f64::from(general_scroll.x + general_scroll.width / 2.0);
    let pointer_y = f64::from(general_scroll.y + general_scroll.height / 2.0);
    assert!(renderer.scroll_at(pointer_x, pointer_y, -120.0));
    let saved_offset = general_scroll.motion.get().offset;
    assert!(saved_offset > 0.0);

    for selected in ["advanced", "general"] {
        renderer.invalidate_paint_cache();
        renderer
            .draw(
                &mut scene,
                &tab_tree(selected),
                viewport,
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("tab switch draws");
    }

    let restored = renderer
        .scroll_bounds
        .iter()
        .find(|bounds| bounds.identity == general_scroll.identity)
        .expect("general page scroll state remains mounted");
    assert_eq!(restored.motion.get().offset, saved_offset);
}

#[test]
fn root_scroll_view_uses_compact_window_height_for_its_scroll_range() {
    let tree = View::ScrollView {
        height: 720,
        follow_bottom: false,
        scroll_to: None,
        id: None,
        children: vec![View::Frame {
            width: None,
            height: Some(1000),
            child: Box::new(View::Spacer),
        }],
    }
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 560,
                height: 420,
            },
            &mut states,
            &Theme::light(),
            2.0,
        )
        .expect("compact frame draws");
    let scroll = &renderer.scroll_bounds[0];
    assert_eq!(scroll.height, 392.0);
    assert!(
        scroll.max_offset >= 608.0,
        "scroll range: {}",
        scroll.max_offset
    );
}

#[test]
fn vertical_scroll_thumb_drag_tracks_pointer_and_clamps_to_scroll_range() {
    let tree = View::ScrollView {
        height: 200,
        follow_bottom: false,
        scroll_to: None,
        id: None,
        children: vec![View::Frame {
            width: None,
            height: Some(1000),
            child: Box::new(View::Spacer),
        }],
    }
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 240,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("scroll view draws");

    let bounds = renderer.scroll_bounds[0].clone();
    assert!(bounds.max_offset > 0.0);
    let thumb = scroll_thumb_geometry(&bounds).expect("overflow shows a scrollbar thumb");
    let y = f64::from(thumb.thumb_start + thumb.thumb_extent / 2.0);
    let x = f64::from(bounds.x + bounds.width - 5.0);
    assert!(x < f64::from(bounds.x + bounds.width));
    assert!(
        !scroll_thumb_contains(&bounds, f64::from(bounds.x + bounds.width + 1.0), y),
        "the outside edge must not be part of the clipped scrollbar hit target"
    );
    assert!(renderer.begin_scroll_thumb_drag(x, y));

    let midpoint = f64::from(thumb.track_start + (thumb.track_extent - thumb.thumb_extent) / 2.0)
        + f64::from(thumb.thumb_extent / 2.0);
    assert!(renderer.update_scroll_thumb_drag(x, midpoint));
    assert!(bounds.motion.get().offset > 0.0);
    assert!(renderer.update_scroll_thumb_drag(x, -10_000.0));
    assert_eq!(bounds.motion.get().offset, 0.0);
    assert!(renderer.update_scroll_thumb_drag(x, 10_000.0));
    assert_eq!(bounds.motion.get().offset, bounds.max_offset);
    assert!(renderer.end_scroll_thumb_drag());
    assert!(!renderer.end_scroll_thumb_drag());
}

#[test]
fn vertical_scrollbar_track_click_pages_and_is_captured_until_release() {
    let tree = View::ScrollView {
        height: 200,
        follow_bottom: false,
        scroll_to: None,
        id: None,
        children: vec![View::Frame {
            width: None,
            height: Some(1000),
            child: Box::new(View::Spacer),
        }],
    }
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 240,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("scroll view draws");

    let bounds = renderer.scroll_bounds[0].clone();
    let initial_thumb = scroll_thumb_geometry(&bounds).expect("overflow shows a thumb");
    let x = f64::from(bounds.x + bounds.width - 5.0);
    let page_down_y = f64::from(initial_thumb.thumb_start + initial_thumb.thumb_extent + 8.0);
    assert!(renderer.begin_scrollbar_pointer(x, page_down_y));
    assert!(bounds.motion.get().offset > 0.0);
    assert!(!renderer.is_scroll_thumb_drag_active());
    assert!(!renderer.update_scroll_thumb_drag(x, page_down_y + 40.0));
    assert!(renderer.end_scroll_thumb_drag());

    let after_page_down = bounds.motion.get().offset;
    let moved_thumb = scroll_thumb_geometry(&bounds).expect("thumb remains visible");
    let page_up_y = f64::from(moved_thumb.track_start + 1.0);
    assert!(renderer.begin_scrollbar_pointer(x, page_up_y));
    assert!(bounds.motion.get().offset < after_page_down);
    assert!(renderer.end_scroll_thumb_drag());
    assert!(!renderer.end_scroll_thumb_drag());
}

#[test]
fn page_navigation_bubbles_from_inner_scroll_at_edge_to_parent() {
    let tree = View::ScrollView {
        height: 120,
        follow_bottom: false,
        scroll_to: None,
        id: None,
        children: vec![
            View::ScrollView {
                height: 80,
                follow_bottom: false,
                scroll_to: None,
                id: None,
                children: vec![View::Frame {
                    width: None,
                    height: Some(600),
                    child: Box::new(View::Spacer),
                }],
            },
            View::Frame {
                width: None,
                height: Some(500),
                child: Box::new(View::Spacer),
            },
        ],
    }
    .build()
    .expect("nested scroll views build")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 360,
                height: 240,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("nested scroll views draw");
    assert_eq!(renderer.scroll_bounds.len(), 2);

    let inner = renderer.scroll_bounds[1].clone();
    let outer = renderer.scroll_bounds[0].clone();
    assert!(inner.max_offset > 0.0);
    assert!(outer.max_offset > 0.0);
    inner
        .motion
        .update(|motion| motion.offset = inner.max_offset);
    let pointer_x = f64::from(inner.x + inner.width / 2.0);
    let pointer_y = f64::from(inner.y + inner.height / 2.0);
    assert!(
        renderer.page_scroll_at(pointer_x, pointer_y, 1),
        "inner={:?}, outer={:?}",
        (
            inner.x,
            inner.y,
            inner.width,
            inner.height,
            inner.max_offset
        ),
        (
            outer.x,
            outer.y,
            outer.width,
            outer.height,
            outer.max_offset
        )
    );
    assert_eq!(inner.motion.get().offset, inner.max_offset);
    assert!(outer.motion.get().offset > 0.0);
}

#[test]
fn page_navigation_prefers_the_focused_scroll_region_over_the_pointer() {
    let tree = View::ScrollView {
        height: 120,
        follow_bottom: false,
        scroll_to: None,
        id: None,
        children: vec![
            View::ScrollView {
                height: 80,
                follow_bottom: false,
                scroll_to: None,
                id: None,
                children: vec![
                    View::Button(crate::view::ButtonView::new("Focused item")),
                    View::Frame {
                        width: None,
                        height: Some(600),
                        child: Box::new(View::Spacer),
                    },
                ],
            },
            View::Frame {
                width: None,
                height: Some(500),
                child: Box::new(View::Spacer),
            },
        ],
    }
    .build()
    .expect("nested scroll views build")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 360,
                height: 240,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("nested scroll views draw");

    let inner = renderer.scroll_bounds[1].clone();
    let outer = renderer.scroll_bounds[0].clone();
    let focused_button = renderer
        .focus_order
        .first()
        .expect("button participates in keyboard focus");
    renderer.focused_button = Some(focused_button.identity.clone());

    // The pointer is over the outer view's second child, outside the inner
    // viewport. Keyboard paging should still follow the focused inner item.
    let pointer_x = f64::from(outer.x + outer.width / 2.0);
    let pointer_y = f64::from(inner.y + inner.height + 10.0);
    assert!(renderer.page_scroll_at(pointer_x, pointer_y, 1));
    assert!(inner.motion.get().offset > 0.0);
    assert_eq!(outer.motion.get().offset, 0.0);
}

#[test]
fn horizontal_scroll_thumb_drag_tracks_pointer_and_clamps_to_scroll_range() {
    let tree = View::HorizontalScrollView {
        width: 200,
        id: None,
        children: vec![View::Frame {
            width: Some(1000),
            height: Some(48),
            child: Box::new(View::Spacer),
        }],
    }
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 240,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("horizontal scroll view draws");

    let bounds = renderer.scroll_bounds[0].clone();
    assert!(bounds.horizontal);
    assert!(bounds.max_offset > 0.0);
    let thumb = scroll_thumb_geometry(&bounds).expect("overflow shows a horizontal thumb");
    let x = f64::from(thumb.thumb_start + thumb.thumb_extent / 2.0);
    let y = f64::from(bounds.y + bounds.height - 5.0);
    assert!(renderer.begin_scroll_thumb_drag(x, y));

    let midpoint = f64::from(thumb.track_start + (thumb.track_extent - thumb.thumb_extent) / 2.0)
        + f64::from(thumb.thumb_extent / 2.0);
    assert!(renderer.update_scroll_thumb_drag(midpoint, y));
    assert!(bounds.motion.get().offset > 0.0);
    assert!(renderer.update_scroll_thumb_drag(-10_000.0, y));
    assert_eq!(bounds.motion.get().offset, 0.0);
    assert!(renderer.update_scroll_thumb_drag(10_000.0, y));
    assert_eq!(bounds.motion.get().offset, bounds.max_offset);
    assert!(renderer.end_scroll_thumb_drag());

    let end_thumb = scroll_thumb_geometry(&bounds).expect("thumb remains visible");
    let page_up_x = f64::from(end_thumb.track_start + 1.0);
    assert!(renderer.begin_scrollbar_pointer(page_up_x, y));
    assert!(bounds.motion.get().offset < bounds.max_offset);
    assert!(renderer.end_scroll_thumb_drag());
}
