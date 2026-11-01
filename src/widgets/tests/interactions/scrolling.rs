use super::super::*;

#[test]
fn scroll_range_includes_deep_descendant_overflow() {
    let tree = View::ScrollView {
        height: 100,
        follow_bottom: false,
        scroll_to: None,
        id: None,
        children: vec![View::Frame {
            width: None,
            height: Some(420),
            child: Box::new(View::Text("deep content".to_owned())),
        }],
    }
    .build()
    .expect("tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let mut layout = std::mem::take(&mut renderer.layout_tree);
    let root = renderer
        .create_layout_node(&mut layout, &tree.root)
        .expect("layout tree builds");
    layout.compute(root, 500.0, 500.0).expect("layout computes");
    let content_end = renderer
        .content_bottom(&layout, &tree.root.children[0], 0.0)
        .expect("descendant bounds are available");
    assert!(content_end >= 420.0, "content ended at {content_end}");
    assert!(content_end > 100.0, "scroll content must exceed viewport");
}

#[test]
fn scroll_wheel_moves_content_and_hit_testing_tracks_the_new_position() {
    let tree = View::ScrollView {
        height: 100,
        follow_bottom: false,
        scroll_to: None,
        id: None,
        children: vec![
            View::Frame {
                width: None,
                height: Some(300),
                child: Box::new(View::Spacer),
            },
            View::Button(crate::view::ButtonView::new("Bottom")),
        ],
    };
    let tree = tree.build().expect("tree builds").tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 420,
                height: 360,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial frame draws");
    let button = renderer.button_bounds[0].clone();
    let scroll = renderer.scroll_bounds[0].clone();
    let original_y = button.y;
    let center_x = button.x + button.width / 2.0;
    let original_center_y = button.y + button.height / 2.0;
    assert!(scroll.max_offset > 100.0);
    assert!(renderer.scroll_at(f64::from(center_x), f64::from(scroll.y + 20.0), -220.0));
    renderer.invalidate_paint_cache();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 420,
                height: 360,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("scrolled frame draws");
    let moved = &renderer.button_bounds[0];
    assert!(moved.y < original_y - 100.0);
    let moved_center_y = f64::from(moved.y + moved.height / 2.0);
    assert_eq!(
        renderer.button_at(f64::from(center_x), moved_center_y),
        Some(moved.id)
    );
    assert_eq!(
        renderer.button_at(f64::from(center_x), f64::from(original_center_y)),
        None
    );
}

#[test]
fn hover_target_is_rechecked_when_scrolling_moves_content_under_stationary_pointer() {
    let tree = View::ScrollView {
        height: 110,
        follow_bottom: false,
        scroll_to: None,
        id: None,
        children: vec![
            View::Button(crate::view::ButtonView::new("Top"))
                .on_hover(Some("top-enter".to_owned()), Some("top-exit".to_owned())),
            View::Frame {
                width: None,
                height: Some(90),
                child: Box::new(View::Spacer),
            },
            View::Button(crate::view::ButtonView::new("Next"))
                .on_hover(Some("next-enter".to_owned()), Some("next-exit".to_owned())),
            View::Frame {
                width: None,
                height: Some(220),
                child: Box::new(View::Spacer),
            },
        ],
    }
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    let viewport = crate::app::Viewport {
        width: 280,
        height: 110,
    };
    renderer
        .draw(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial frame draws");
    let top = renderer.button_bounds[0].clone();
    assert_eq!(renderer.hover_action_bounds.len(), 2);
    let pointer_x = f64::from(top.x + top.width / 2.0);
    let pointer_y = f64::from(top.y + top.height - 5.0);
    assert!(renderer.update_hover(pointer_x, pointer_y));
    assert_eq!(renderer.active_hover_actions.len(), 1);
    assert_eq!(
        renderer
            .take_hover_actions()
            .last()
            .map(|(_, action)| action.as_str()),
        Some("top-enter")
    );

    let scroll = renderer.scroll_bounds[0].clone();
    assert!(renderer.scroll_at(pointer_x, f64::from(scroll.y + 20.0), -130.0));
    renderer.invalidate_paint_cache();
    renderer
        .draw(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("scrolled frame draws");
    let next = &renderer.button_bounds[1];
    assert!(
        pointer_y >= f64::from(next.y) && pointer_y < f64::from(next.y + next.height),
        "next=({}, {}), pointer_y={pointer_y}",
        next.y,
        next.height
    );
    assert!(renderer.update_hover(pointer_x, pointer_y));
    assert_eq!(
        renderer
            .take_hover_actions()
            .last()
            .map(|(_, action)| action.as_str()),
        Some("next-enter")
    );
}

#[test]
fn scroll_glide_stops_at_120_and_144_hz_without_velocity_jitter() {
    fn settle_at(refresh_hz: u64) -> (f32, std::time::Duration) {
        let tree = View::ScrollView {
            height: 100,
            follow_bottom: false,
            scroll_to: None,
            id: None,
            children: vec![View::Frame {
                width: None,
                height: Some(1200),
                child: Box::new(View::Spacer),
            }],
        }
        .build()
        .expect("scroll test tree builds")
        .tree;
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut renderer = WidgetRenderer::new();
        renderer
            .draw(
                &mut Scene::new(),
                &tree,
                crate::app::Viewport {
                    width: 240,
                    height: 180,
                },
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("scroll test tree draws");

        let start = Instant::now();
        renderer.last_animation_tick = Some(start);
        renderer.scroll_bounds[0].motion.set(ScrollMotion {
            offset: 0.0,
            velocity: 600.0,
            ..ScrollMotion::default()
        });
        for frame in 1..=(refresh_hz * 3) {
            let elapsed = std::time::Duration::from_secs_f64(frame as f64 / refresh_hz as f64);
            renderer.advance_scroll_animations(start + elapsed);
            if !renderer.has_active_scroll_animation() {
                return (renderer.scroll_bounds[0].motion.get().offset, elapsed);
            }
        }
        panic!("scroll glide did not settle within three seconds at {refresh_hz} Hz");
    }

    let (offset_120, elapsed_120) = settle_at(120);
    let (offset_144, elapsed_144) = settle_at(144);
    assert!((offset_120 - offset_144).abs() < 3.0);
    assert!((elapsed_120.as_secs_f32() - elapsed_144.as_secs_f32()).abs() < 0.02);
}

#[test]
fn sync_scroll_propagates_proportional_offsets_between_named_views() {
    let tree = View::SyncScroll {
        views: vec!["header".to_owned(), "tracks".to_owned()],
        proportional: true,
        child: Box::new(View::VStack(vec![
            View::ScrollView {
                height: 100,
                follow_bottom: false,
                scroll_to: None,
                id: Some("header".to_owned()),
                children: vec![View::Frame {
                    width: None,
                    height: Some(300),
                    child: Box::new(View::Spacer),
                }],
            },
            View::ScrollView {
                height: 100,
                follow_bottom: false,
                scroll_to: None,
                id: Some("tracks".to_owned()),
                children: vec![View::Frame {
                    width: None,
                    height: Some(600),
                    child: Box::new(View::Spacer),
                }],
            },
        ])),
    }
    .build()
    .expect("sync scroll tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    let viewport = crate::app::Viewport {
        width: 640,
        height: 360,
    };
    renderer
        .draw(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial sync frame draws");
    assert_eq!(renderer.scroll_bounds.len(), 2);
    let header = renderer.scroll_bounds[0].clone();
    let tracks = renderer.scroll_bounds[1].clone();
    assert!(header.max_offset > 0.0 && tracks.max_offset > header.max_offset);
    assert!(renderer.scroll_at(
        f64::from(header.x + 20.0),
        f64::from(header.y + 20.0),
        -100.0,
    ));
    let header_offset = header.motion.get().offset;
    let tracks_offset = tracks.motion.get().offset;
    let header_progress = header_offset / header.max_offset;
    let tracks_progress = tracks_offset / tracks.max_offset;
    assert!((header_progress - tracks_progress).abs() < 0.001);
    assert!(header_offset > 0.0 && tracks_offset > header_offset);
}

#[test]
fn sync_scroll_links_horizontal_views_by_id() {
    let tree = View::SyncScroll {
        views: vec!["header".into(), "body".into()],
        proportional: true,
        child: Box::new(View::VStack(vec![
            crate::view::horizontal_scroll_view(
                180,
                Some("header".into()),
                [View::Frame {
                    width: Some(540),
                    height: Some(40),
                    child: Box::new(View::Spacer),
                }],
            ),
            crate::view::horizontal_scroll_view(
                180,
                Some("body".into()),
                [View::Frame {
                    width: Some(900),
                    height: Some(40),
                    child: Box::new(View::Spacer),
                }],
            ),
        ])),
    }
    .build()
    .expect("horizontal sync tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 640,
                height: 360,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("horizontal sync frame draws");
    let linked = renderer
        .scroll_bounds
        .iter()
        .filter(|bounds| bounds.sync_group.is_some() && bounds.horizontal)
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(linked.len(), 2);
    let header = linked[0].clone();
    let body = linked[1].clone();
    assert!(header.max_offset > 0.0 && body.max_offset > header.max_offset);
    assert!(renderer.scroll_at_with_axes(
        f64::from(header.x + 12.0),
        f64::from(header.y + 12.0),
        -90.0,
        0.0,
        false
    ));
    assert!(
        (header.motion.get().offset / header.max_offset
            - body.motion.get().offset / body.max_offset)
            .abs()
            < 0.001
    );
}

#[test]
fn scrollable_table_keeps_header_and_rows_on_the_same_horizontal_offset() {
    let tree = View::table_with_horizontal_scroll(
        "wide-table",
        180,
        220,
        36,
        vec![
            crate::view::TableColumn::new("Name").width(260),
            crate::view::TableColumn::new("Description").width(300),
        ],
        [(
            crate::view::StableKey::from("row"),
            vec![View::Text("Item".into()), View::Text("Details".into())],
        )],
    )
    .expect("all columns have fixed widths")
    .build()
    .expect("table builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 640,
                height: 360,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("table draws");

    let linked = renderer
        .scroll_bounds
        .iter()
        .filter(|bounds| bounds.sync_group.is_some() && bounds.horizontal)
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(linked.len(), 2);
    let header = linked[0].clone();
    let body = linked[1].clone();
    assert!(
        header.max_offset > 0.0 && body.max_offset > 0.0,
        "linked table scroll ranges: {:?}",
        linked
            .iter()
            .map(|bounds| (
                bounds.max_offset,
                bounds.width,
                bounds.height,
                bounds.horizontal
            ))
            .collect::<Vec<_>>()
    );
    assert!(renderer.scroll_at_with_axes(
        f64::from(header.x + 12.0),
        f64::from(header.y + 12.0),
        -80.0,
        0.0,
        false,
    ));
    assert!((header.motion.get().offset - body.motion.get().offset).abs() < 0.001);
}

#[test]
fn sync_scroll_links_virtual_list_source_id_to_scroll_view() {
    let mut virtual_list = View::virtual_list_windowed(
        100,
        32,
        2,
        100,
        0,
        "virtual-body",
        (0..8).map(|index| {
            (
                crate::view::StableKey::Integer(index),
                View::Text(format!("Row {index}")),
            )
        }),
    );
    if let View::VirtualList { source_id, .. } = &mut virtual_list {
        *source_id = Some("virtual-body".into());
    }
    let tree = View::SyncScroll {
        views: vec!["header".into(), "virtual-body".into()],
        proportional: true,
        child: Box::new(View::VStack(vec![
            View::ScrollView {
                height: 100,
                follow_bottom: false,
                scroll_to: None,
                id: Some("header".into()),
                children: vec![View::Frame {
                    width: None,
                    height: Some(700),
                    child: Box::new(View::Spacer),
                }],
            },
            virtual_list,
        ])),
    }
    .build()
    .expect("virtual sync tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 640,
                height: 360,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("virtual sync frame draws");
    assert_eq!(renderer.scroll_bounds.len(), 2);
    assert!(
        renderer
            .scroll_bounds
            .iter()
            .all(|bounds| bounds.sync_group.is_some())
    );
    let header = renderer.scroll_bounds[0].clone();
    let virtual_body = renderer.scroll_bounds[1].clone();
    assert!(renderer.scroll_at(
        f64::from(header.x + 12.0),
        f64::from(header.y + 12.0),
        -80.0
    ));
    assert!(
        (header.motion.get().offset / header.max_offset
            - virtual_body.motion.get().offset / virtual_body.max_offset)
            .abs()
            < 0.001
    );
}

#[test]
fn proportional_sync_scroll_tracks_a_dragged_scrollbar_thumb() {
    let tree = View::SyncScroll {
        views: vec!["header".to_owned(), "tracks".to_owned()],
        proportional: true,
        child: Box::new(View::VStack(vec![
            View::ScrollView {
                height: 100,
                follow_bottom: false,
                scroll_to: None,
                id: Some("header".to_owned()),
                children: vec![View::Frame {
                    width: None,
                    height: Some(300),
                    child: Box::new(View::Spacer),
                }],
            },
            View::ScrollView {
                height: 100,
                follow_bottom: false,
                scroll_to: None,
                id: Some("tracks".to_owned()),
                children: vec![View::Frame {
                    width: None,
                    height: Some(600),
                    child: Box::new(View::Spacer),
                }],
            },
        ])),
    }
    .build()
    .expect("sync scroll tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 640,
                height: 240,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial sync frame draws");

    assert_eq!(renderer.scroll_bounds.len(), 2);
    let header = renderer.scroll_bounds[0].clone();
    let tracks = renderer.scroll_bounds[1].clone();
    assert!(tracks.max_offset > header.max_offset);
    let thumb = scroll_thumb_geometry(&header).expect("header has a draggable thumb");
    let x = f64::from(header.x + header.width - 5.0);
    let y = f64::from(thumb.thumb_start + thumb.thumb_extent / 2.0);
    assert!(renderer.begin_scroll_thumb_drag(x, y));

    let midpoint = thumb.track_start
        + (thumb.track_extent - thumb.thumb_extent) / 2.0
        + thumb.thumb_extent / 2.0;
    assert!(renderer.update_scroll_thumb_drag(x, f64::from(midpoint)));
    let header_progress = header.motion.get().offset / header.max_offset;
    let tracks_progress = tracks.motion.get().offset / tracks.max_offset;
    assert!((header_progress - 0.5).abs() < 0.01);
    assert!((header_progress - tracks_progress).abs() < 0.001);
    assert!(renderer.end_scroll_thumb_drag());
}

#[test]
fn synchronized_scroll_keeps_a_tall_canvas_painted_and_clipped_in_a_row() {
    let tree = View::SyncScroll {
        views: vec!["track-labels".to_owned(), "timeline-canvas".to_owned()],
        proportional: false,
        child: Box::new(View::HStack(vec![
            View::ScrollView {
                height: 160,
                follow_bottom: false,
                scroll_to: None,
                id: Some("track-labels".to_owned()),
                children: vec![View::Text("Track 1".to_owned()).frame(None, Some(400))],
            }
            .frame(Some(180), Some(160)),
            View::ScrollView {
                height: 160,
                follow_bottom: false,
                scroll_to: None,
                id: Some("timeline-canvas".to_owned()),
                // Kagari's timeline paints one tall canvas beside independently
                // laid-out labels; clipping must restrict its paint, not remove it.
                children: vec![View::Canvas("timeline".to_owned()).frame(Some(640), Some(400))],
            }
            .grow(1),
        ])),
    }
    .build()
    .expect("synchronized timeline tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 800,
        height: 300,
    };
    let mut painted = Vec::new();
    renderer
        .draw_with_canvas(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
            |id, _scene, bounds| painted.push((id.to_owned(), bounds)),
        )
        .expect("initial timeline frame draws");
    assert_eq!(
        painted.len(),
        1,
        "visible canvas must reach the host painter"
    );
    let first_bounds = painted[0].1;
    assert_eq!(painted[0].0, "timeline");
    assert_eq!(first_bounds.height, 400.0);
    assert_eq!(first_bounds.clip_height, 160.0);
    assert!(first_bounds.clip_width > 0.0);

    let label_scroll = renderer
        .scroll_bounds
        .iter()
        .find(|scroll| scroll.sync_group.is_some() && scroll.height == 160.0)
        .expect("track label scroll view is registered")
        .clone();
    assert!(renderer.scroll_at(
        f64::from(label_scroll.x + 20.0),
        f64::from(label_scroll.y + 20.0),
        -80.0,
    ));
    assert!(label_scroll.motion.get().offset > 0.0);

    painted.clear();
    renderer
        .draw_with_canvas(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
            |id, _scene, bounds| painted.push((id.to_owned(), bounds)),
        )
        .expect("scrolled timeline frame draws");
    assert_eq!(painted.len(), 1, "scrolled canvas must remain visible");
    let (_, scrolled_bounds) = &painted[0];
    assert!(scrolled_bounds.y < first_bounds.y);
    assert_eq!(scrolled_bounds.height, 400.0);
    assert_eq!(scrolled_bounds.clip_height, 160.0);
    assert!(scrolled_bounds.clip_width > 0.0);

    let canvas_scroll = renderer
        .scroll_bounds
        .iter()
        .find(|scroll| scroll.sync_group.is_some() && scroll.x > label_scroll.x)
        .expect("timeline scroll view is registered");
    assert!((label_scroll.motion.get().offset - canvas_scroll.motion.get().offset).abs() < 0.1);
}

#[test]
fn vertical_scroll_keeps_tall_canvas_visible_beside_a_grow_column() {
    let tree = View::ScrollView {
        height: 160,
        follow_bottom: false,
        scroll_to: None,
        id: Some("timeline".to_owned()),
        children: vec![View::HStack(vec![
            // This mirrors Kagari's fixed-size timeline canvas. The ScrollView
            // clips its paint but must still invoke the host painter for it.
            View::Canvas("timeline".to_owned()).frame(Some(640), Some(400)),
            View::VStack(vec![View::Text("Track labels".to_owned())]).grow(1),
        ])],
    }
    .build()
    .expect("scrollable canvas row builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 800,
        height: 300,
    };
    let mut painted = Vec::new();
    renderer
        .draw_with_canvas(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
            |id, _scene, bounds| painted.push((id.to_owned(), bounds)),
        )
        .expect("initial scrollable canvas row draws");
    assert_eq!(painted.len(), 1);
    assert_eq!(painted[0].0, "timeline");
    assert_eq!(painted[0].1.height, 400.0);
    assert_eq!(painted[0].1.clip_height, 160.0);

    let first_bounds = painted[0].1;
    assert!(renderer.scroll_at(40.0, 40.0, -80.0));
    painted.clear();
    renderer
        .draw_with_canvas(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
            |id, _scene, bounds| painted.push((id.to_owned(), bounds)),
        )
        .expect("scrolled canvas row draws");
    assert_eq!(
        painted.len(),
        1,
        "canvas must not disappear after scrolling"
    );
    assert!(painted[0].1.y < first_bounds.y);
    assert_eq!(painted[0].1.height, 400.0);
    assert_eq!(painted[0].1.clip_height, 160.0);
}

#[test]
fn custom_canvas_painter_panic_is_isolated_from_following_controls() {
    let tree = View::VStack(vec![
        View::Canvas("custom".to_owned()).frame(Some(160), Some(80)),
        View::Button(crate::view::ButtonView::new("Still rendered")),
    ])
    .build()
    .expect("canvas failure regression tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let result = renderer.draw_with_canvas(
        &mut Scene::new(),
        &tree,
        crate::app::Viewport {
            width: 240,
            height: 180,
        },
        &mut states,
        &Theme::light(),
        1.0,
        |_, _, _| panic!("intentional host canvas failure"),
    );

    assert!(result.is_ok(), "one failed canvas must not abort the frame");
    assert_eq!(renderer.button_bounds.len(), 1);
}

#[test]
fn vertical_scroll_bubbles_through_nested_horizontal_scroll_region() {
    let tree = View::ScrollView {
        height: 160,
        follow_bottom: false,
        scroll_to: None,
        id: None,
        children: vec![View::Frame {
            width: None,
            height: Some(520),
            child: Box::new(View::HorizontalScrollView {
                width: 240,
                id: None,
                children: vec![View::Frame {
                    width: Some(900),
                    height: Some(56),
                    child: Box::new(View::Spacer),
                }],
            }),
        }],
    }
    .build()
    .expect("nested scroll tree builds")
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
        .expect("nested scroll tree draws");

    assert_eq!(renderer.scroll_bounds.len(), 2);
    let vertical = renderer
        .scroll_bounds
        .iter()
        .find(|bounds| !bounds.horizontal)
        .unwrap()
        .clone();
    let horizontal = renderer
        .scroll_bounds
        .iter()
        .find(|bounds| bounds.horizontal)
        .unwrap()
        .clone();
    let pointer_x = f64::from(horizontal.x + 24.0);
    let pointer_y = f64::from(horizontal.y + 24.0);

    // A vertical-only wheel event should pass through the horizontal child to
    // the parent. A diagonal gesture is axis-locked before nested dispatch, so
    // testing both offsets with one mixed delta would test the lock, not bubbling.
    assert!(renderer.scroll_at_with_axes(pointer_x, pointer_y, 0.0, -36.0, false));
    assert!(
        vertical.motion.get().offset > 0.0,
        "parent vertical scroll did not consume the y delta"
    );
    assert_eq!(horizontal.motion.get().offset, 0.0);
    assert!(vertical.motion.get().offset <= vertical.max_offset);
}
