use super::*;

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
        parent_stack: Vec::new(),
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

#[test]
fn context_menu_submenu_stack_push_pop_and_root_close() {
    let mut renderer = WidgetRenderer::new();
    let mut more = crate::view::ContextMenuItem::new("root.more", "More");
    more.submenu = vec![crate::view::ContextMenuItem::new(
        "sub.action",
        "Sub Action",
    )];
    let root_items = vec![
        crate::view::ContextMenuItem::new("root.first", "First"),
        more,
    ];
    assert!(renderer.open_dynamic_context_menu_at(crate::view::ViewId(1), 20.0, 20.0, root_items,));
    // ArrowRight on a leaf item does nothing.
    assert!(!renderer.enter_context_menu_submenu());
    // Move to the item with a submenu and enter via ArrowRight.
    assert!(renderer.move_context_menu_selection(1));
    assert!(renderer.enter_context_menu_submenu());
    let inside = renderer.open_context_menu.as_ref().expect("submenu open");
    assert_eq!(inside.items.len(), 1);
    assert_eq!(inside.items[0].action_id, "sub.action");
    assert_eq!(inside.parent_stack.len(), 1);

    // Popping returns to parent and restores highlighted index.
    assert!(renderer.close_or_pop_context_menu());
    let restored = renderer.open_context_menu.as_ref().expect("parent open");
    assert_eq!(restored.items.len(), 2);
    assert_eq!(restored.selected, 1);
    assert!(restored.parent_stack.is_empty());

    // At root level, close_or_pop_context_menu closes the menu.
    assert!(renderer.close_or_pop_context_menu());
    assert!(!renderer.context_menu_open());
}

#[test]
fn modal_focus_trap_overrides_background_scope_and_allows_nested_scope() {
    let mut renderer = WidgetRenderer::default();
    let bg_scope = crate::view::NodePath {
        segments: vec![crate::view::NodePathSegment::Slot(1)],
    };
    let bg_button = crate::view::NodePath {
        segments: vec![
            crate::view::NodePathSegment::Slot(1),
            crate::view::NodePathSegment::Slot(0),
        ],
    };
    let modal_scope = crate::view::NodePath {
        segments: vec![crate::view::NodePathSegment::Slot(2)],
    };
    let nested_modal_scope = crate::view::NodePath {
        segments: vec![
            crate::view::NodePathSegment::Slot(2),
            crate::view::NodePathSegment::Slot(1),
        ],
    };
    let nested_modal_button = crate::view::NodePath {
        segments: vec![
            crate::view::NodePathSegment::Slot(2),
            crate::view::NodePathSegment::Slot(1),
            crate::view::NodePathSegment::Slot(0),
        ],
    };

    // Background focus_scope is focused before the modal opens.
    renderer.focused_button = Some(bg_button);
    let scopes = vec![bg_scope.clone(), nested_modal_scope.clone()];
    assert_eq!(
        renderer.focus_scope_for_navigation(&scopes),
        Some(bg_scope.clone())
    );

    // Once a modal is active, the modal trap overrides the background scope.
    renderer.active_palette = Some(modal_scope.clone());
    assert_eq!(
        renderer.focus_scope_for_navigation(&scopes),
        Some(modal_scope)
    );

    // A declared focus_scope nested inside the active modal still applies.
    renderer.focused_button = Some(nested_modal_button);
    assert_eq!(
        renderer.focus_scope_for_navigation(&scopes),
        Some(nested_modal_scope)
    );
}

#[test]
fn transformed_drop_target_position_uses_local_pointer_coordinates() {
    let transform = vello::kurbo::Affine::translate((200.0, 100.0));
    let mut r = WidgetRenderer::new();
    r.drop_target_bounds.push(crate::widgets::DropTargetBounds {
        id: ViewId(801),
        identity: crate::view::NodePath::default(),
        action_id: "drop".to_owned(),
        accepts: Vec::new(),
        preview: crate::view::DropPreview::Highlight,
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
        clips: Vec::new(),
        scroll_identity: None,
        paint_transform: transform,
    });
    // Local y = 10 of 40 (top quarter) -> Before. Reading world y=110
    // directly would clamp past the row and report After.
    let (_, action, position) = r
        .external_drop_target_at(250.0, 110.0, "file.txt")
        .expect("transformed drop target is hit");
    assert_eq!(action, "drop");
    assert_eq!(position, crate::event::DropPosition::Before);

    // The same local mapping applies to an internal pointer-drag release.
    let source_identity =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(802_u64));
    r.drag_source_bounds.push(crate::widgets::DragSourceBounds {
        id: ViewId(802),
        identity: source_identity,
        payload: "payload".to_owned(),
        action_id: String::new(),
        x: 0.0,
        y: 0.0,
        width: 40.0,
        height: 20.0,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    assert!(r.begin_pointer_drag(10.0, 10.0));
    assert!(r.update_pointer_drag(50.0, 50.0).is_some());
    let (was_active, drop_hit, _) = r.end_pointer_drag(250.0, 110.0);
    assert!(was_active);
    let (_, _, _, position) = drop_hit.expect("internal drop target is hit");
    assert_eq!(position, crate::event::DropPosition::Before);
}

#[test]
fn transformed_menubar_button_opens_context_menu() {
    let transform = vello::kurbo::Affine::translate((100.0, 50.0));
    let path = crate::view::NodePath::default().child_key(crate::view::StableKey::from(811_u64));
    let context = StateContext::default();
    let mut renderer = WidgetRenderer::new();
    renderer.button_bounds.push(ButtonBounds {
        id: ViewId(811),
        identity: path.clone(),
        hovered: context.state(false),
        pressed: context.state(false),
        disabled: false,
        tooltip: None,
        selection_group: None,
        selection_key: None,
        action_id: Some(String::new()),
        action_value: None,
        tone: crate::view::ButtonTone::Secondary,
        selected: false,
        x: 0.0,
        y: 0.0,
        width: 80.0,
        height: 30.0,
        clips: Vec::new(),
        paint_transform: transform,
    });
    renderer.context_menu_bounds.push(ContextMenuBounds {
        id: ViewId(811),
        identity: path,
        items: vec![crate::view::ContextMenuItem::new("a", "Alpha")],
        x: 0.0,
        y: 0.0,
        width: 80.0,
        height: 30.0,
        clips: Vec::new(),
        paint_transform: transform,
    });
    // World (110,55) maps to local (10,5), inside the transformed button.
    assert!(renderer.open_menubar_context_menu_at(110.0, 55.0));
}

#[test]
fn timeline_large_wheel_delta_does_not_collapse_zoom() {
    let mut renderer = WidgetRenderer::new();
    let state_context = crate::state::StateContext::default();
    let mut store = state_context.view_state_store();
    let tree = crate::view::View::Timeline(
        crate::view::TimelineView::new(0.0, 10.0, 80).zoom(100.0),
    )
    .build()
    .expect("builds")
    .tree;
    let mut scene = vello::Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 200,
                height: 80,
            },
            &mut store,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("draws");
    let tb = renderer.timeline_bounds.first().expect("timeline bounds").clone();
    let cx = f64::from(tb.x + tb.header_indent + 10.0);
    let cy = f64::from(tb.y + tb.height * 0.5);
    let (changed, info) = renderer.scroll_timeline_at(&mut store, cx, cy, 0.0, 2000.0, true);
    assert!(changed);
    let (_, new_zoom, _) = info.expect("info");
    assert!(
        new_zoom > 0.1,
        "a single large wheel delta must not collapse zoom to the floor, got {new_zoom}"
    );
}

#[test]
fn timeline_scrub_clamps_negative_duration_to_zero() {
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let identity = crate::view::NodePath::default();
    renderer.timeline_bounds.push(TimelineBounds {
        id: crate::view::ViewId(9001),
        identity,
        playhead: 0.0,
        duration: -10.0,
        zoom: None,
        offset: None,
        header_indent: 0.0,
        axis: crate::view::TimelineTimeAxis::Seconds,
        markers: Vec::new(),
        loop_region: None,
        loop_gesture_band: false,
        selection: None,
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 60.0,
        ruler_height: 24.0,
        disabled: false,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    let press = renderer
        .begin_timeline_drag(&mut states, 50.0, 10.0)
        .expect("ruler scrub starts");
    let TimelinePressOutcome::Drag {
        scrub_time: Some(time),
        ..
    } = press
    else {
        panic!("expected scrub outcome, got {press:?}");
    };
    assert_eq!(time, 0.0);
    assert_eq!(renderer.timeline_bounds[0].playhead, 0.0);
}

#[test]
fn notification_read_all_does_not_overlap_clear_all_when_filter_label_widens() {
    let tree = View::Text("hi".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 300,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.show_global_toast(
        "first".to_owned(),
        std::time::Duration::from_secs(10),
        crate::notification::ToastTone::Info,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.notification_center_open = true;
    renderer.notification_tone_filter = 0b0100;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
    let clear = renderer
        .notification_clear_all_bounds
        .expect("clear button painted");
    let ack = renderer
        .notification_ack_all_bounds
        .expect("read-all button painted");
    assert!(
        ack[0] + ack[2] <= clear[0],
        "Read all {ack:?} must end before Clear starts at {} (clear {clear:?})",
        clear[0]
    );
    assert_eq!(renderer.filtered_notification_count(), 0);
}

struct NoopCanvas;

impl crate::app::CanvasSlotDispatch for NoopCanvas {
    fn draw(
        &mut self,
        _canvas_id: &str,
        _scene: &mut vello::Scene,
        _bounds: crate::app::CanvasBounds,
    ) {
    }
}

#[test]
fn paint_error_in_reentry_branch_restores_paint_depth() {
    let viewport = crate::app::Viewport {
        width: 400,
        height: 200,
    };
    let build_tree = |visible: bool| {
        View::If {
            condition: visible,
            then_view: Box::new(View::VStack(vec![View::Text("Ghost".to_owned())])),
            else_view: None,
        }
        .build()
        .expect("if builds")
        .tree
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_presence_enabled(true);
    let base = std::time::Instant::now();
    renderer.set_animation_time_override(Some(base));
    let tree_with = build_tree(true);
    renderer
        .draw(
            &mut Scene::new(),
            &tree_with,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("first frame draws");
    renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(16)));
    let tree_without = build_tree(false);
    renderer
        .draw(
            &mut Scene::new(),
            &tree_without,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("exit frame draws");
    renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(80)));
    renderer
        .draw(
            &mut Scene::new(),
            &tree_with,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("reentry frame draws");
    assert_eq!(renderer.reentry_records.len(), 1);

    let reentry_node = &tree_with.root.children[0];
    let missing_child_id = reentry_node.children[0].id;
    assert!(renderer.layout_nodes.remove(&missing_child_id).is_some());
    let layout_tree = std::mem::take(&mut renderer.layout_tree);
    let assets = crate::asset::AssetStore::default();
    let mut canvas = NoopCanvas;
    let result = renderer.paint_node(
        &mut Scene::new(),
        &layout_tree,
        reentry_node,
        &mut states,
        &Theme::light(),
        &assets,
        &context,
        0.0,
        0.0,
        &mut canvas,
    );
    assert!(result.is_err(), "missing child layout must fail paint");
    assert_eq!(
        renderer.paint_depth, 0,
        "paint_depth must unwind when the reentry paint fails"
    );
}

#[test]
fn paint_error_in_viewport_container_pops_active_clips() {
    let tree = View::SplitPane {
        axis: crate::view::StackAxis::Horizontal,
        ratio: 0.5,
        animation: None,
        action_id: None,
        on_change: None,
        first: Box::new(View::VStack(vec![View::Text("left".to_owned())])),
        second: Box::new(View::Text("right".to_owned())),
    }
    .build()
    .expect("split pane builds")
    .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 200,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("first frame draws");
    let first_pane = &tree.root.children[0];
    let text_node = &first_pane.children[0];
    assert!(renderer.layout_nodes.remove(&text_node.id).is_some());
    let layout_tree = std::mem::take(&mut renderer.layout_tree);
    let assets = crate::asset::AssetStore::default();
    let mut canvas = NoopCanvas;
    let result = renderer.paint_node(
        &mut Scene::new(),
        &layout_tree,
        &tree.root,
        &mut states,
        &Theme::light(),
        &assets,
        &context,
        0.0,
        0.0,
        &mut canvas,
    );
    assert!(result.is_err(), "missing child layout must fail paint");
    assert!(
        renderer.active_clips.is_empty(),
        "clip stack must be unwound on child paint error"
    );
}
