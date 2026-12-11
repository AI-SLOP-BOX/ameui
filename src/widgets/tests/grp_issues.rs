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
    assert_eq!(update.focus, accesskit::NodeId(page_id.0 + 1));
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
    assert!(cjson.contains("0.05"));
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
    for idx in 0..100 {
        renderer
            .virtual_row_heights
            .insert((vlist.tree.root.identity.clone(), idx), 40.0);
    }
    let ctx = StateContext::default();
    let mut states = ctx.view_state_store();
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
    // First 10 rows get measured at ~26px during draw, remaining 90 use 40.0 -> ~3660.0 (vs 1800.0 if uniform 20px)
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
fn drop_target_falls_through_rejecting_top_and_canvas_ids_do_not_collide() {
    // #80: canvas item AccessKit IDs do not collide beyond 256 items across sibling canvases
    let id_a_256 = crate::widgets::accessibility::canvas_item_accesskit_id(ViewId(10), 256);
    let id_b_0 = crate::widgets::accessibility::canvas_item_accesskit_id(ViewId(11), 0);
    assert_ne!(id_a_256, id_b_0);

    // #69: rejecting top DropTarget falls through to accepting target beneath
    let mut r = WidgetRenderer::new();
    let src = crate::view::NodePath {
        segments: vec![crate::view::NodePathSegment::Slot(1)],
    };
    let bot = crate::view::NodePath {
        segments: vec![crate::view::NodePathSegment::Slot(2)],
    };
    let top = crate::view::NodePath {
        segments: vec![crate::view::NodePathSegment::Slot(3)],
    };
    r.drag_source_bounds.push(crate::widgets::DragSourceBounds {
        id: ViewId(1),
        identity: src,
        payload: "hi".to_owned(),
        action_id: String::new(),
        x: 0.0,
        y: 0.0,
        width: 40.0,
        height: 20.0,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    r.drop_target_bounds.push(crate::widgets::DropTargetBounds {
        id: ViewId(2),
        identity: bot,
        accepts: vec![crate::view::DropAccept::Internal],
        action_id: "drop_bottom".to_owned(),
        scroll_identity: None,
        preview: crate::view::DropPreview::Highlight,
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 200.0,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    r.drop_target_bounds.push(crate::widgets::DropTargetBounds {
        id: ViewId(3),
        identity: top,
        accepts: vec![crate::view::DropAccept::File],
        action_id: "drop_top".to_owned(),
        scroll_identity: None,
        preview: crate::view::DropPreview::Highlight,
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 200.0,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    assert!(r.begin_pointer_drag(10.0, 10.0));
    assert!(r.update_pointer_drag(50.0, 50.0).is_some());
    let (was_active, drop_hit, _) = r.end_pointer_drag(50.0, 50.0);
    assert!(was_active);
    assert_eq!(drop_hit.map(|(id, _, _, _)| id), Some(ViewId(2)));

    // #79: rotated camera visible_scene_items does not cull off-centerline visible items
    let cam = crate::canvas::Camera2D::default()
        .with_rotation(std::f64::consts::FRAC_PI_4)
        .transform(800.0, 400.0);
    let mapping = crate::canvas::SceneMapping::from_camera(cam);
    let item = crate::canvas_basis::CanvasItem::new(1_u64, 300.0, 420.0, ());
    let items = [item];
    assert_eq!(cam.visible_scene_items(&items).len(), 1);
    let _ = mapping;
}

#[test]
fn theming_runtime_and_menu_fixes_batch_g() {
    // #73: adapt_light_to_dark preserves custom accent, focus_ring, density, and font sizes
    let custom = Theme::light()
        .with_density(crate::theme::UiDensity::Compact)
        .with_accent(vello::peniko::Color::from_rgb8(0xE9, 0x82, 0x45));
    let mut custom = custom;
    custom.body_font_size = 20.0;
    custom.focus_ring = vello::peniko::Color::from_rgb8(0xFF, 0x00, 0x00);
    let adapted = custom.adapt_light_to_dark();
    assert_eq!(adapted.background, Theme::dark().background);
    assert_eq!(
        adapted.accent,
        vello::peniko::Color::from_rgb8(0xE9, 0x82, 0x45)
    );
    assert_eq!(
        adapted.focus_ring,
        vello::peniko::Color::from_rgb8(0xFF, 0x00, 0x00)
    );
    assert_eq!(adapted.body_font_size, 20.0);
    assert_eq!(adapted.density, crate::theme::UiDensity::Compact);

    // #74: Theme JSON round-trip used by .amec header preserves all custom tokens
    let json = custom.to_json();
    assert_eq!(Theme::from_json(&json), Some(custom));

    // #75: Knob action resolves via slider_action_id
    let knob_tree = View::Knob(crate::view::KnobView {
        value: 25.0,
        min: 0.0,
        max: 100.0,
        step: 1.0,
        default: 25.0,
        name: "Gain".to_owned(),
        disabled: false,
        action_id: Some("changed".to_owned()),
    })
    .build()
    .unwrap()
    .tree;
    assert_eq!(
        knob_tree.slider_action_id(knob_tree.root.id),
        Some("changed")
    );

    // #76: Accordion(expanded:) prop change updates state even after initial frame
    let ctx = StateContext::default();
    let mut states = ctx.view_state_store();
    let mut r_acc = WidgetRenderer::new();
    let acc_closed = View::Accordion(crate::view::AccordionView {
        header: "Details".to_owned(),
        body: Box::new(View::Text("secret".to_owned())),
        expanded: false,
    })
    .build()
    .unwrap()
    .tree;
    r_acc.prepare_accordions(&acc_closed.root, &mut states);
    assert_eq!(
        r_acc.accordion_expanded.get(&acc_closed.root.identity),
        Some(&false)
    );
    let acc_open = View::Accordion(crate::view::AccordionView {
        header: "Details".to_owned(),
        body: Box::new(View::Text("secret".to_owned())),
        expanded: true,
    })
    .build()
    .unwrap()
    .tree;
    r_acc.prepare_accordions(&acc_open.root, &mut states);
    assert_eq!(
        r_acc.accordion_expanded.get(&acc_open.root.identity),
        Some(&true)
    );

    // #81: Select dropdown clamps menu_x to viewport width & honors paint_transform
    let mut r_menu = WidgetRenderer::new();
    let sel_id = crate::view::NodePath {
        segments: vec![crate::view::NodePathSegment::Slot(1)],
    };
    r_menu.select_bounds.push(crate::widgets::SelectBounds {
        id: ViewId(10),
        identity: sel_id.clone(),
        selected: "jp".to_owned(),
        options: vec![
            crate::view::SelectOption::new("jp", "JP"),
            crate::view::SelectOption::new("us", "US"),
            crate::view::SelectOption::new("uk", "UK"),
        ],
        disabled: false,
        searchable: false,
        x: 680.0,
        y: 20.0,
        width: 144.0,
        height: 32.0,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
        menu_x: 680.0,
        menu_y: 56.0,
        menu_width: 144.0,
        menu_scale: 1.0,
        menu_start: 0,
        visible_count: 3,
        menu_filtered: vec![0, 1, 2],
        search_ime_cursor_rect: None,
    });
    r_menu.focused_button = Some(sel_id.clone());
    assert!(r_menu.toggle_focused_select());
    assert_eq!(r_menu.select_menu_cursor, 0);
    r_menu.draw_open_select_menu(&mut Scene::new(), &Theme::light(), 800.0, 600.0);
    assert!(
        r_menu.select_bounds[0].menu_x + r_menu.select_bounds[0].menu_width <= 800.0 - 8.0 + 0.01
    );

    // #83: focus_trap_scope prioritizes open_context_menu over open_select & active_palette
    let ctx_id = crate::view::NodePath {
        segments: vec![crate::view::NodePathSegment::Slot(9)],
    };
    r_menu.open_context_menu = Some(crate::widgets::OpenContextMenu {
        identity: ctx_id.clone(),
        target_id: crate::view::ViewId(0),
        items: Vec::new(),
        anchor_x: 10.0,
        anchor_y: 10.0,
        x: 10.0,
        y: 10.0,
        width: 180.0,
        height: 100.0,
        selected: 0,
        start_index: 0,
    });
    assert_eq!(r_menu.focus_trap_scope(), Some(ctx_id));
}

#[test]
fn e2e_amec_custom_theme_tree_expansion_and_select_keyboard_commit() {
    // #74: compile -> emit_bytecode_amec -> decode_bytecode_amec preserves custom theme tokens
    let amec_src = r##"
app CustomThemeAmec {
  theme { mode: light; accent: "#E98245"; panel_radius: 4; caption_font_size: 11; }
  window { title: "ThemeTest" size: 320, 200 min_size: 200, 120 }
  view { Text("Hello") }
}
"##;
    let rt = crate::lang::compile("custom_theme.ame", amec_src).expect("compiles");
    let blob = crate::lang::emit_bytecode_amec(&rt).expect("emits .amec");
    let doc = crate::lang::decode_bytecode_amec(&blob).expect("decodes .amec");
    let decoded_theme = doc.header.theme_tokens.expect("theme_tokens present");
    assert_eq!(
        decoded_theme.accent,
        vello::peniko::Color::from_rgb8(0xE9, 0x82, 0x45)
    );
    assert_eq!(decoded_theme.panel_radius, 4.0);
    assert_eq!(decoded_theme.caption_font_size, 11.0);

    // #77: set_expansion bumps binding generation so Tree visible rows update immediately
    let tree_src = r#"
app TreeExpandProbe {
  window { title: "T" size: 400, 300 min_size: 200, 120 }
  record TreeRow { id: Int; label: String; depth: Int; has_children: Bool; expanded: Bool; selected: Bool; }
  bind rows: List<TreeRow> = [
    { id: 1, label: "Parent", depth: 0, has_children: true, expanded: false, selected: false },
    { id: 2, label: "Child", depth: 1, has_children: false, expanded: false, selected: false }
  ];
  action sel_act;
  action tog_act;
  view {
    Tree(
      rows,
      height: 200, row_height: 28, overscan: 2,
      key: id, depth: depth, label: label,
      has_children: has_children, expanded: expanded, selected: selected,
      select_action: sel_act, toggle_action: tog_act
    )
  }
}
"#;
    let mut tree_rt = crate::lang::compile("tree_expand.ame", tree_src).expect("compiles");
    let before = tree_rt.view_tree().expect("initial tree");
    let count_texts = |n: &crate::view::ViewNode| -> usize {
        fn walk(node: &crate::view::ViewNode) -> usize {
            let here = usize::from(matches!(node.kind, crate::view::ViewKind::Text { .. }));
            here + node.children.iter().map(walk).sum::<usize>()
        }
        walk(n)
    };
    let before_count = count_texts(&before.root);
    let updated = tree_rt.set_expansion("rows", true).expect("set_expansion");
    assert_eq!(updated, 2);
    let after = tree_rt.view_tree().expect("rebuilt tree");
    assert!(
        count_texts(&after.root) > before_count,
        "expanded child row must become visible"
    );

    // #82: keyboard-opened Select initializes cursor to selected option and commits on Enter
    let mut r = WidgetRenderer::new();
    let sel_id = crate::view::NodePath {
        segments: vec![crate::view::NodePathSegment::Slot(5)],
    };
    r.select_bounds.push(crate::widgets::SelectBounds {
        id: ViewId(50),
        identity: sel_id.clone(),
        selected: "us".to_owned(),
        options: vec![
            crate::view::SelectOption::new("jp", "JP"),
            crate::view::SelectOption::new("us", "US"),
            crate::view::SelectOption::new("uk", "UK"),
        ],
        disabled: false,
        searchable: false,
        x: 10.0,
        y: 10.0,
        width: 144.0,
        height: 32.0,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
        menu_x: 10.0,
        menu_y: 46.0,
        menu_width: 144.0,
        menu_scale: 1.0,
        menu_start: 0,
        visible_count: 3,
        menu_filtered: vec![0, 1, 2],
        search_ime_cursor_rect: None,
    });
    r.focused_button = Some(sel_id);
    assert!(r.toggle_focused_select());
    assert!(r.focused_select_menu_open());
    assert_eq!(r.select_menu_cursor, 1);
    assert_eq!(r.move_focused_select(1), None);
    assert_eq!(r.select_menu_cursor, 2);
    assert_eq!(r.commit_open_select(), Some((ViewId(50), "uk".to_owned())));
    assert!(!r.focused_select_menu_open());
}

#[test]
fn panic_guards_for_zero_child_accordion_and_filtered_lazy_horizontal_list() {
    // #94: 0-child Accordion is rejected by ViewTree::validate and decode_bytecode_amec
    let mut invalid_acc = View::Accordion(crate::view::AccordionView::new("x", View::Spacer))
        .build()
        .unwrap()
        .tree;
    invalid_acc.root.children.clear();
    assert!(invalid_acc.validate().is_err());

    // #96: lazy HorizontalVirtualList with where: filter shorter than pushed window does not panic
    let src = r#"
app LazyHListFilterProbe {
  window { title: "H" size: 480, 120 min_size: 200, 80 }
  record Row { id: Int; active: Bool; }
  bind items: List<Row> = [];
  view {
    HorizontalVirtualList(items, item, key: id, width: 480, height: 24, item_width: 96, overscan: 4, lazy: true, where: item.active) {
      Text("{item.id}")
    }
  }
}
"#;
    let mut rt = crate::lang::compile("lazy_hlist.ame", src).expect("compiles");
    let rows: Vec<crate::lang::Value> = (0..9)
        .map(|i| {
            let mut m = std::collections::BTreeMap::new();
            m.insert("id".to_owned(), crate::lang::Value::Int(i));
            m.insert("active".to_owned(), crate::lang::Value::Bool(i == 0));
            crate::lang::Value::Record(m)
        })
        .collect();
    rt.set_virtual_list_window("items", 0, 9, rows)
        .expect("set_virtual_list_window");
    let _tree = rt
        .view_tree()
        .expect("lowering filtered lazy horizontal list must not panic");
}

#[test]
fn decode_amec_rejects_zero_child_accordion_and_oversized_text_raster_does_not_panic() {
    // #94: decode_bytecode_amec rejects mutated .amec payload with 0-child Accordion
    let valid_rt = crate::lang::compile(
        "acc_ok.ame",
        "app AccOk { window { title: \"A\" size: 200, 120 min_size: 100, 80 } view { Text(\"hi\") } }",
    )
    .expect("compiles");
    let valid_blob = crate::lang::emit_bytecode_amec(&valid_rt).expect("emits");
    let header_len = u32::from_le_bytes(valid_blob[8..12].try_into().unwrap()) as usize;
    let body_start = 12 + header_len;
    let mut bad_tree = View::Accordion(crate::view::AccordionView::new("x", View::Spacer))
        .build()
        .unwrap()
        .tree;
    bad_tree.root.children.clear();
    let mut bad_blob = valid_blob[..body_start].to_vec();
    bad_blob.extend_from_slice(&serde_json::to_vec(&bad_tree).unwrap());
    let err = crate::lang::decode_bytecode_amec(&bad_blob).unwrap_err();
    assert!(err.message.contains("invalid .amec view tree"));

    // #95: 16384x16384 Text at scale_factor 2.0 (Retina) does not overflow or panic
    let big_text = View::Text("Hello".to_owned())
        .frame(Some(16384), Some(16384))
        .build()
        .unwrap()
        .tree;
    let ctx = StateContext::default();
    let mut states = ctx.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &big_text,
            crate::app::Viewport {
                width: 16384,
                height: 16384,
            },
            &mut states,
            &Theme::light(),
            2.0,
        )
        .expect("oversized text raster at Retina must not panic");
}
