use super::*;

#[test]
fn disabled_timeline_ignores_wheel_and_upsert_preserves_explicit_shrink_zero() {
    let mut renderer = WidgetRenderer::new();
    let row = View::HStack(vec![
        View::Skeleton {
            width: 200,
            height: 200,
            radius: 4,
        },
        View::Skeleton {
            width: 200,
            height: 200,
            radius: 4,
        },
    ])
    .build()
    .unwrap();
    let img_id = row.tree.root.children[0].id;
    let ctx = StateContext::default();
    let mut states = ctx.view_state_store();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &row.tree,
            crate::app::Viewport {
                width: 300,
                height: 300,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .unwrap();
    let img_node = renderer.layout_nodes[&img_id];
    let img_w = renderer.layout_tree.layout(img_node).unwrap().size.width;
    assert!(
        (img_w - 200.0).abs() < 0.5,
        "fixed 200px image in constrained HStack must not shrink, got {img_w}"
    );

    let tl = View::Timeline(crate::view::TimelineView::new(0.0, 10.0, 80).disabled(true))
        .build()
        .unwrap();
    renderer
        .draw(
            &mut scene,
            &tl.tree,
            crate::app::Viewport {
                width: 500,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .unwrap();
    let (consumed, nav) = renderer.scroll_timeline_at(&mut states, 100.0, 60.0, -24.0, -24.0, true);
    assert!(!consumed);
    assert!(nav.is_none());
}

#[test]
fn virtual_grid_resolves_columns_with_spacing() {
    let items: Vec<(crate::view::StableKey, View)> = (0..12)
        .map(|i| {
            (
                crate::view::StableKey::from(i as u64),
                View::Text(format!("Item {i}")),
            )
        })
        .collect();
    let vlist = View::VirtualList {
        height: 300,
        row_height: 40,
        overscan: 2,
        total_count: 100,
        start_index: 0,
        source_id: None,
        grid: Some(crate::view::AdaptiveGridSpec {
            min_item_width: 160,
            max_item_width: None,
            max_columns: 8,
            spacing: 12,
        }),
        variable_height: false,
        scrollbar: crate::view::ScrollbarVisibility::Auto,
        children: items,
    }
    .build()
    .unwrap();
    let item0_id = vlist.tree.root.children[0].id;
    let item1_id = vlist.tree.root.children[1].id;
    let ctx = StateContext::default();
    let mut states = ctx.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &vlist.tree,
            crate::app::Viewport {
                width: 1000,
                height: 400,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .unwrap();
    let x0 = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&item0_id])
        .unwrap()
        .location
        .x;
    let x1 = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&item1_id])
        .unwrap()
        .location
        .x;
    assert!(
        x1 > x0 + 100.0,
        "expected multi-column grid placing item1 beside item0, got x0={x0} x1={x1}"
    );
    let content_node = *renderer
        .virtual_content_nodes
        .get(&vlist.tree.root.identity)
        .expect("virtual content node");
    // 100 items / 5 cols (1000px viewport) = 20 rows -> 20*40 + 19*12 = 1028 with spacing
    let content_h = renderer
        .layout_tree
        .layout(content_node)
        .unwrap()
        .size
        .height;
    assert!(
        (content_h - 1028.0).abs() < 1.0,
        "expected spacing included in grid content height (1028.0), got {content_h}"
    );
}

#[test]
fn virtual_grid_trailing_spacer_reserves_partial_last_row() {
    let items: Vec<(crate::view::StableKey, View)> = (0..21)
        .map(|i| {
            (
                crate::view::StableKey::from(i as u64),
                View::Text(format!("Item {i}")),
            )
        })
        .collect();
    let vlist = View::VirtualList {
        height: 100,
        row_height: 40,
        overscan: 0,
        total_count: 21,
        start_index: 0,
        source_id: None,
        grid: Some(crate::view::AdaptiveGridSpec {
            min_item_width: 180,
            max_item_width: None,
            max_columns: 8,
            spacing: 10,
        }),
        variable_height: false,
        scrollbar: crate::view::ScrollbarVisibility::Auto,
        children: items,
    }
    .build()
    .unwrap();
    let ctx = StateContext::default();
    let mut states = ctx.view_state_store();
    let motion = states
        .state_for(&vlist.tree.root.identity, ScrollMotion::default())
        .unwrap();
    motion.set(ScrollMotion {
        offset: 100.0,
        ..ScrollMotion::default()
    });
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &vlist.tree,
            crate::app::Viewport {
                width: 600,
                height: 500,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .unwrap();
    // 600px viewport minus 48px chrome leaves 552px: (552 + 10) / (180 + 10)
    // resolves 2 columns, so offset 100 (row 2) starts at item 4 and the
    // 100px-tall list covers rows 2..4 (items 4..8).
    assert_eq!(renderer.virtual_ranges[&vlist.tree.root.identity], 4..8);
    let trailing = renderer.virtual_trailing_nodes[&vlist.tree.root.identity];
    let trailing_height = renderer.layout_tree.layout(trailing).unwrap().size.height;
    assert!(
        (trailing_height - 350.0).abs() < 0.5,
        "13 trailing items in 2 columns occupy 7 rows (350px), got {trailing_height}"
    );
}

#[test]
fn text_explicit_line_height_and_font_profile_apply_to_layout_measurement() {
    let mut renderer = WidgetRenderer::new();
    let (_, h_default) = renderer.measure_text_wrapped_weighted_with_line_height(
        "Hello",
        16.0,
        200.0,
        crate::view::TextWeight::Regular,
        None,
    );
    let (_, h_tall) = renderer.measure_text_wrapped_weighted_with_line_height(
        "Hello",
        16.0,
        200.0,
        crate::view::TextWeight::Regular,
        Some(40.0),
    );
    assert!(
        (h_tall - 40.0).abs() < 0.5 && h_tall > h_default,
        "expected explicit line_height 40.0, got h_tall={h_tall} h_default={h_default}"
    );
    let metrics =
        crate::widgets::baseline::text_layout_metrics(&crate::view::ViewKind::TextSized {
            text: "Hello".to_owned(),
            size: 16,
            line_height: Some(40),
            decoration: None,
            text_overflow: None,
            max_lines: None,
            role: crate::view::TextRole::Body,
            color: None,
        })
        .expect("text metrics");
    assert_eq!(metrics, (16.0, 40.0));
}

#[test]
fn a11y_and_focus_cover_stepper_pickers_and_pagination() {
    let tree = View::VStack(vec![
        View::Stepper(crate::view::StepperView::new(2.0, 1.0, 0.0, 10.0)),
        View::GradientPicker(crate::view::GradientPickerView::new([
            crate::view::GradientStop::new(0.0, "#FF0000"),
            crate::view::GradientStop::new(100.0, "#0000FF"),
        ])),
        View::CurveEditor(crate::view::CurveEditorView::new([
            crate::view::CurvePoint::new(0.0, 0.0),
            crate::view::CurvePoint::new(0.2, 0.4),
            crate::view::CurvePoint::new(1.0, 1.0),
        ])),
        View::FontPicker(crate::view::FontPickerView::new("")),
        View::Pagination(crate::view::PaginationView::new(2, 5)),
    ])
    .build()
    .unwrap()
    .tree;
    let stepper_id = tree.root.children[0].id;
    let grad_id = tree.root.children[1].id;
    let curve_id = tree.root.children[2].id;
    let font_id = tree.root.children[3].id;
    let page_id = tree.root.children[4].id;

    let ctx = StateContext::default();
    let mut states = ctx.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 400,
                height: 800,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .unwrap();

    // All 5 controls are in focus_order
    assert!(renderer.focus_order.iter().any(|t| t.id == stepper_id));
    assert!(renderer.focus_order.iter().any(|t| t.id == grad_id));
    assert!(renderer.focus_order.iter().any(|t| t.id == curve_id));
    assert!(renderer.focus_order.iter().any(|t| t.id == font_id));
    assert!(renderer.focus_order.iter().any(|t| t.id == page_id));

    // Focus Pagination -> accessibility_tree_update.focus points to Pagination (not root)
    while renderer.focused_pagination.is_none() {
        assert!(renderer.move_focus(false));
    }
    let update = renderer.accessibility_tree_update(&tree, "App", &HashMap::new());
    assert_ne!(update.focus, accesskit::NodeId(0));
    assert!(update.nodes.iter().any(|(id, _)| *id == update.focus));
    // Tab past Pagination wraps back to Stepper
    assert!(renderer.move_focus(false));
    assert_eq!(
        renderer.focused_button.as_ref(),
        Some(&tree.root.children[0].identity)
    );
    // Keyboard adjustment on Stepper
    let (sid, sval) = renderer.adjust_focused_stepper(1).expect("stepper adjusts");
    assert_eq!(sid, stepper_id);
    assert!((sval - 3.0).abs() < 0.01);

    // Tab to GradientPicker & CurveEditor and verify keyboard adjustment
    assert!(renderer.move_focus(false));
    let (gid, gcss) = renderer
        .adjust_focused_gradient_picker(1, false)
        .expect("gradient adjusts");
    assert_eq!(gid, grad_id);
    assert!(gcss.contains("5%"));

    assert!(renderer.move_focus(false));
    let (cid, cjson) = renderer
        .adjust_focused_curve_editor(1, 0, false)
        .expect("curve adjusts");
    assert_eq!(cid, curve_id);
    assert!(!cjson.contains("0.05"), "start endpoint x must stay pinned");
    assert!(renderer.select_focused_curve_point(1));
    let (cid2, cjson2) = renderer
        .adjust_focused_curve_editor(1, 0, false)
        .expect("interior curve point adjusts");
    assert_eq!(cid2, curve_id);
    assert!(cjson2.contains("0.25"), "expected 0.25 in {cjson2}");
}

#[test]
fn variable_height_virtual_list_paint_uses_measured_row_heights_and_cache_sig_distinguishes_features()
 {
    // #62: markdown_cache_signature separates font_feature & font_scale_per_mille
    let plain = [TextSpan {
        text: "12345".to_owned(),
        style: TextSpanStyle::Plain,
        role: None,
        target: None,
        letter_spacing: None,
        letter_spacing_milli: None,
        font_family: None,
        font_scale_per_mille: None,
        font_feature: None,
        color: None,
    }];
    let mut tnum = plain.clone();
    tnum[0].font_feature = Some("tnum".to_owned());
    let mut scaled = plain.clone();
    scaled[0].font_scale_per_mille = Some(700);
    let sig_plain = crate::widgets::markdown_cache_signature(&plain);
    let sig_tnum = crate::widgets::markdown_cache_signature(&tnum);
    let sig_scaled = crate::widgets::markdown_cache_signature(&scaled);
    assert_ne!(sig_plain, sig_tnum);
    assert_ne!(sig_plain, sig_scaled);
    assert_ne!(sig_tnum, sig_scaled);

    // #60: variable_height VirtualList paint computes max_offset from virtual_row_heights
    let items: Vec<(crate::view::StableKey, View)> = (0..10)
        .map(|i| {
            (
                crate::view::StableKey::from(i as u64),
                View::Text(format!("Row {i}")),
            )
        })
        .collect();
    let vlist = View::VirtualList {
        height: 200,
        row_height: 20,
        overscan: 2,
        total_count: 100,
        start_index: 0,
        source_id: None,
        grid: None,
        variable_height: true,
        scrollbar: crate::view::ScrollbarVisibility::Auto,
        children: items,
    }
    .build()
    .unwrap();
    let mut renderer = WidgetRenderer::new();
    let ctx = StateContext::default();
    let mut states = ctx.view_state_store();
    // Settle the first-frame viewport/theme baseline; later frames keep the
    // measured row heights seeded below instead of dropping them.
    renderer
        .draw(
            &mut Scene::new(),
            &vlist.tree,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .unwrap();
    for idx in 0..100 {
        renderer
            .virtual_row_heights
            .insert((vlist.tree.root.identity.clone(), idx), 40.0);
    }
    renderer
        .draw(
            &mut Scene::new(),
            &vlist.tree,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .unwrap();
    // Every seeded row measures 40px -> 4000 - 200 viewport = 3800.0 (vs 1800.0 if uniform 20px)
    assert!(
        renderer.scroll_bounds[0].max_offset > 3000.0,
        "expected variable_height max_offset > 3000.0, got {}",
        renderer.scroll_bounds[0].max_offset
    );

    // #61: sync_scroll_source records pending sync offsets for unmounted peers
    let mut r2 = WidgetRenderer::new();
    let header_id = crate::view::NodePath {
        segments: vec![crate::view::NodePathSegment::Slot(1)],
    };
    let row200_id = crate::view::NodePath {
        segments: vec![crate::view::NodePathSegment::Slot(200)],
    };
    r2.sync_groups.push(crate::widgets::scroll_sync::SyncGroup {
        members: vec![header_id.clone(), row200_id.clone()],
        proportional: false,
    });
    r2.sync_scroll_source(&header_id, 250.0, 600.0);
    assert_eq!(
        r2.pending_sync_offsets.get(&row200_id),
        Some(&(250.0, 600.0, false))
    );
}

#[test]
fn time_animations_prevent_stale_scene_cache_and_notification_center_replays() {
    let ctx = StateContext::default();
    let mut states = ctx.view_state_store();

    // #68: Skeleton marks active_time_animations -> has_active_animations() is true
    let skel = View::Skeleton {
        width: 120,
        height: 24,
        radius: 4,
    }
    .build()
    .unwrap()
    .tree;
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &skel,
            crate::app::Viewport {
                width: 200,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .unwrap();
    assert!(
        renderer.has_active_animations(),
        "Skeleton shimmer must keep animations active"
    );

    // #68: loading Button marks active_time_animations
    let btn = View::Button(crate::view::ButtonView::new("Load").loading(true))
        .build()
        .unwrap()
        .tree;
    let mut r_btn = WidgetRenderer::new();
    r_btn
        .draw(
            &mut Scene::new(),
            &btn,
            crate::app::Viewport {
                width: 200,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .unwrap();
    assert!(
        r_btn.has_active_animations(),
        "loading button spinner must keep animations active"
    );

    // #66: notification center pill still paints on cached-frame replay
    let plain = View::Text("Hello".to_owned()).build().unwrap().tree;
    let mut r_notif = WidgetRenderer::new();
    r_notif
        .notification_history
        .push_back(crate::widgets::toast_overlay::NotificationInboxEntry {
            id: 1,
            tone: crate::notification::ToastTone::Info,
            message: "Saved".to_owned(),
            priority: crate::notification::ToastPriority::Normal,
            created_at: std::time::Instant::now(),
            acknowledged: false,
            retry_action: None,
            cancel_action: None,
        });
    r_notif
        .draw(
            &mut Scene::new(),
            &plain,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .unwrap();
    let mut replay_scene = Scene::new();
    r_notif
        .draw(
            &mut replay_scene,
            &plain,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .unwrap();
    assert!(
        r_notif.notification_toggle_bounds.is_some(),
        "notification toggle bounds must remain painted on fast path"
    );

    // #67: PaintEffect inside ScrollView records scrolled & clipped bounds
    let scrolled = View::ScrollView {
        height: 120,
        follow_bottom: false,
        scroll_to: None,
        children: vec![
            View::Spacer.frame(Some(100), Some(50)),
            View::PaintEffect {
                spec: crate::view::PaintEffectSpec::LiquidGlass {
                    color: "#FFFFFF".to_owned(),
                    gradient: None,
                    radius: 8.0,
                    blur_radius: 4,
                    swell: 0.0,
                    light_dir: None,
                },
                child: Box::new(View::Text("Card".to_owned())),
            },
        ],
    }
    .build()
    .unwrap()
    .tree;
    let effect_path = scrolled.root.children[1].identity.clone();
    let mut r_eff = WidgetRenderer::new();
    let mut states_eff = ctx.view_state_store();
    r_eff
        .draw(
            &mut Scene::new(),
            &scrolled,
            crate::app::Viewport {
                width: 300,
                height: 200,
            },
            &mut states_eff,
            &Theme::light(),
            1.0,
        )
        .unwrap();
    let recorded = r_eff
        .painted_effect_media_bounds
        .get(&effect_path)
        .expect("painted effect bounds recorded");
    assert!(
        !recorded.1.is_empty(),
        "effect inside ScrollView must record active clip"
    );
}

#[test]
fn pending_sync_offsets_apply_when_virtual_lists_mount() {
    use crate::view::{StableKey, View};

    let rows = (0..100).map(|index| {
        (
            StableKey::from(index as u64),
            View::Text(format!("Row {index}")),
        )
    });
    let columns = (0..100).map(|index| {
        (
            StableKey::from(1000 + index as u64),
            View::Text(format!("Column {index}")),
        )
    });
    let tree = View::VStack(vec![
        View::virtual_list_windowed(200, 40, 0, 100, 0, "rows", rows),
        View::horizontal_virtual_list_windowed(300, 48, 60, 0, 100, 0, "columns", columns),
    ])
    .build()
    .unwrap()
    .tree;
    let rows_identity = tree.root.children[0].identity.clone();
    let columns_identity = tree.root.children[1].identity.clone();

    let ctx = StateContext::default();
    let mut states = ctx.view_state_store();
    states
        .state_for(&rows_identity, ScrollMotion::default())
        .unwrap();
    states
        .state_for(&columns_identity, ScrollMotion::default())
        .unwrap();
    let mut renderer = WidgetRenderer::new();
    renderer
        .pending_sync_offsets
        .insert(rows_identity.clone(), (1200.0, 3800.0, false));
    renderer
        .pending_sync_offsets
        .insert(columns_identity.clone(), (4000.0, 5700.0, false));

    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 400,
                height: 400,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .unwrap();

    assert_eq!(
        states
            .state_for(&rows_identity, ScrollMotion::default())
            .unwrap()
            .get()
            .offset,
        1200.0
    );
    assert_eq!(
        states
            .state_for(&columns_identity, ScrollMotion::default())
            .unwrap()
            .get()
            .offset,
        4000.0
    );
    assert!(renderer.pending_sync_offsets.is_empty());
}
