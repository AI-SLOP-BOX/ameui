//! Verification tests for issues #104 through #117 (part 2).

use super::*;
use crate::app::App;
use crate::event::AmeEvent;
use crate::view::{ContextMenuItem, ScrollbarVisibility, View};
use vello::Scene;

#[test]
fn timeline_on_marker_range_change_dispatches_action_event() {
    let src = r#"
app TimelineRangeEvt {
  window { title: "TL" size: 480, 240 min_size: 320, 180 }
  bind playhead: Float = 0.0;
  action on_range;
  view {
    TimelineView(
      playhead,
      duration: 10.0,
      on_marker_range_change: on_range
    )
  }
}
"#;
    let runtime = crate::lang::compile("tl_range.ame", src).expect("compile");
    let tree = runtime.view_tree().expect("view tree");
    let timeline_id = tree
        .root
        .children
        .iter()
        .find(|n| matches!(n.kind, crate::view::ViewKind::Timeline { .. }))
        .map(|n| n.id)
        .unwrap_or(tree.root.id);
    let event = crate::event::timeline_action_invoked(
        &tree,
        timeline_id,
        crate::event::TimelineInput::MarkerRangeChange {
            index: 1,
            start: 2.0,
            end: 5.5,
        },
    )
    .expect("marker range action event");
    match event {
        crate::event::AmeEvent::ActionInvoked {
            action_id,
            value: Some(crate::event::ActionValue::Text(json)),
            ..
        } => {
            assert_eq!(action_id, "on_range");
            assert!(json.contains("\"index\":1"));
            assert!(json.contains("\"start\":2.0"));
            assert!(json.contains("\"end\":5.5"));
        }
        other => panic!("unexpected event: {other:?}"),
    }
}

#[test]
fn aot_emits_command_entry_modifiers_and_scrollview_scrollbar() {
    let src = r#"
app AotParity {
  window { title: "AotParity" size: 400, 300 min_size: 320, 240 }
  action run_cmd;
  view {
    VStack(spacing: 8) {
      CommandPalette(action: run_cmd) {
        Command("cmd.a", "Run", hint: "Cmd+R", disabled: true, category: "File")
      }
      ScrollView(120, scrollbar: never) {
        Text("Item")
      }
    }
  }
}
"#;
    let runtime = crate::lang::compile("aot_parity.ame", src).expect("compile");
    let emitted = crate::lang::emit_static_view_rust(&runtime).expect("emit aot");
    assert!(emitted.contains(".with_hint(\"Cmd+R\")"));
    assert!(emitted.contains(".with_disabled(true)"));
    assert!(emitted.contains(".with_category(\"File\")"));
    assert!(emitted.contains("ScrollbarVisibility::Never"));
}

#[test]
fn dynamic_context_menu_prefix_jump_works_without_bounds() {
    let mut renderer = WidgetRenderer::new();
    assert!(renderer.open_dynamic_context_menu_at(
        crate::view::ViewId(99),
        10.0,
        10.0,
        vec![
            ContextMenuItem::new("a", "Alpha"),
            ContextMenuItem::separator(),
            ContextMenuItem::new("f", "Freeze"),
        ],
    ));
    assert!(renderer.jump_context_menu_by_prefix("f"));
    assert_eq!(
        renderer.activate_context_menu_selection(),
        Some((crate::view::ViewId(99), "f".to_owned()))
    );
}

#[test]
fn context_menu_submenu_updates_menu_height_immediately() {
    let mut renderer = WidgetRenderer::new();
    assert!(renderer.open_dynamic_context_menu_at(
        crate::view::ViewId(7),
        20.0,
        20.0,
        vec![ContextMenuItem::submenu(
            "More",
            vec![
                ContextMenuItem::new("s1", "Sub 1"),
                ContextMenuItem::new("s2", "Sub 2"),
                ContextMenuItem::new("s3", "Sub 3"),
                ContextMenuItem::new("s4", "Sub 4"),
            ],
        ),],
    ));
    let (consumed, act) = renderer.activate_context_menu_at(40.0, 32.0);
    assert!(consumed && act.is_none());
    let (consumed2, act2) = renderer.activate_context_menu_at(40.0, 26.0 + 3.0 * 32.0 + 8.0);
    assert!(consumed2);
    assert_eq!(act2, Some((crate::view::ViewId(7), "s4".to_owned())));
}

#[test]
fn full_bleed_harness_recomputes_layout_and_scrollview_button_bounds() {
    use crate::app::Viewport;
    use crate::testing::UiTestHarness;
    use crate::view::ButtonView;

    #[derive(Default)]
    struct ToggleScrollApp {
        collapsed: bool,
        clicks: usize,
    }

    impl App for ToggleScrollApp {
        fn full_bleed_layout(&self) -> bool {
            true
        }

        fn view(&mut self) -> View {
            let body = if self.collapsed {
                View::Card(vec![View::Text("Header".to_owned())])
            } else {
                View::Card(vec![
                    View::Text("Header".to_owned()),
                    View::Text("Line 1".to_owned()),
                    View::Text("Line 2".to_owned()),
                    View::Text("Line 3".to_owned()),
                ])
            };
            View::ScrollView {
                height: 300,
                follow_bottom: false,
                scroll_to: None,
                children: vec![
                    body,
                    View::Button(ButtonView::new("Freeze").action_id("freeze_btn")),
                ],
            }
        }

        fn on_event(&mut self, event: &AmeEvent) {
            if matches!(event, AmeEvent::ActionInvoked { .. }) {
                self.clicks += 1;
                self.collapsed = !self.collapsed;
            }
        }
    }

    let mut harness = UiTestHarness::new(
        ToggleScrollApp::default(),
        Viewport {
            width: 400,
            height: 320,
        },
    )
    .unwrap();
    let btn_id = harness.find_button("Freeze").expect("Freeze button id");
    let initial_btn = harness
        .layout_bounds(btn_id)
        .expect("initial button bounds");
    assert!(
        initial_btn[1] > 40.0,
        "button should lay out below card, got {initial_btn:?}"
    );

    assert!(harness.click_button(btn_id).unwrap());
    assert_eq!(harness.app().clicks, 1);

    let btn_id_after = harness
        .find_button("Freeze")
        .expect("Freeze button id after");
    let collapsed_btn = harness
        .layout_bounds(btn_id_after)
        .expect("collapsed button bounds");
    assert!(
        collapsed_btn[1] < initial_btn[1] - 20.0,
        "collapsing card in full-bleed harness must shrink layout and move button up: before={initial_btn:?} after={collapsed_btn:?}"
    );

    assert!(harness.click_button(btn_id_after).unwrap());
    assert_eq!(harness.app().clicks, 2);
}

#[test]
fn draw_with_layout_reuse_true_replans_when_tree_changes() {
    use crate::app::Viewport;
    use crate::view::ButtonView;

    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let theme = Theme::dark();
    let viewport = Viewport {
        width: 360,
        height: 240,
    };

    let built_a = View::VStack(vec![View::Text("One".to_owned())])
        .build()
        .unwrap();
    let mut scene = Scene::new();
    renderer
        .draw_with_layout_reuse(
            &mut scene,
            &built_a.tree,
            viewport,
            &mut states,
            &theme,
            1.0,
            true,
        )
        .unwrap();

    // Introducing a brand-new node identity under reuse=true must replan instead of erroring.
    let built_b = View::VStack(vec![
        View::Text("One".to_owned()),
        View::Button(ButtonView::new("Added").action_id("added")),
    ])
    .build()
    .unwrap();
    let mut scene2 = Scene::new();
    renderer
        .draw_with_layout_reuse(
            &mut scene2,
            &built_b.tree,
            viewport,
            &mut states,
            &theme,
            1.0,
            true,
        )
        .unwrap();
    assert!(!scene2.encoding().is_empty());
}

#[test]
fn virtual_list_scrollbar_visibility_always_and_never() {
    use crate::app::Viewport;

    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let theme = Theme::dark();
    let viewport = Viewport {
        width: 320,
        height: 200,
    };

    let rows_always: Vec<(crate::view::StableKey, View)> = (0..12)
        .map(|i| {
            (
                crate::view::StableKey::from(i as u64),
                View::Text(format!("Row {i}")),
            )
        })
        .collect();
    let built_always = View::virtual_list(120, 24, 2, rows_always)
        .scrollbar(ScrollbarVisibility::Always)
        .build()
        .unwrap();
    let mut scene = Scene::new();
    renderer
        .draw_with_assets_and_canvas(
            &mut scene,
            &built_always.tree,
            viewport,
            &mut states,
            &theme,
            1.0,
            false,
            &AssetStore::default(),
            &context,
            &mut NoCanvasDispatch,
        )
        .unwrap();
    assert_eq!(
        renderer.scroll_bounds[0].scrollbar,
        ScrollbarVisibility::Always
    );
    assert!(!scene.encoding().is_empty());

    let rows_never: Vec<(crate::view::StableKey, View)> = (0..12)
        .map(|i| {
            (
                crate::view::StableKey::from(i as u64),
                View::Text(format!("Row {i}")),
            )
        })
        .collect();
    let built_never = View::virtual_list(120, 24, 2, rows_never)
        .scrollbar(ScrollbarVisibility::Never)
        .build()
        .unwrap();
    let mut scene2 = Scene::new();
    renderer
        .draw_with_assets_and_canvas(
            &mut scene2,
            &built_never.tree,
            viewport,
            &mut states,
            &theme,
            1.0,
            false,
            &AssetStore::default(),
            &context,
            &mut NoCanvasDispatch,
        )
        .unwrap();
    assert_eq!(
        renderer.scroll_bounds[0].scrollbar,
        ScrollbarVisibility::Never
    );
}

#[test]
fn horizontal_scroll_view_scroll_to_x_and_dsl_binding_parity() {
    use crate::app::Viewport;

    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let theme = Theme::dark();
    let viewport = Viewport {
        width: 320,
        height: 160,
    };

    let wide_row = View::HStack(
        (0..10)
            .map(|i| View::Text(format!("Strip {i:02} Channel")))
            .collect(),
    );
    let built = crate::view::controlled_horizontal_scroll_view(200, Some(90), vec![wide_row])
        .build()
        .unwrap();
    let mut scene = Scene::new();
    renderer
        .draw_with_assets_and_canvas(
            &mut scene,
            &built.tree,
            viewport,
            &mut states,
            &theme,
            1.0,
            false,
            &AssetStore::default(),
            &context,
            &mut NoCanvasDispatch,
        )
        .unwrap();
    let offsets = renderer.horizontal_scroll_offsets();
    assert_eq!(offsets.len(), 1);
    assert!(
        (offsets[0].1 - 90.0).abs() < 0.5,
        "expected offset 90, got {:?}",
        offsets
    );
    assert!(offsets[0].2 > 90.0);

    // `-1` scrolls to the right edge (`max_offset`) and clamps cleanly.
    let wide_row2 = View::HStack(
        (0..10)
            .map(|i| View::Text(format!("Strip {i:02} Channel")))
            .collect(),
    );
    let built_end = crate::view::HorizontalScrollView(200, vec![wide_row2])
        .scroll_to_x(-1)
        .build()
        .unwrap();
    let mut scene2 = Scene::new();
    renderer
        .draw_with_assets_and_canvas(
            &mut scene2,
            &built_end.tree,
            viewport,
            &mut states,
            &theme,
            1.0,
            false,
            &AssetStore::default(),
            &context,
            &mut NoCanvasDispatch,
        )
        .unwrap();
    let offsets_end = renderer.horizontal_scroll_offsets();
    assert!((offsets_end[0].1 - offsets_end[0].2).abs() < 0.5);

    // `.ame` DSL `HorizontalScrollView(200, scroll_to: x_cmd)` parses, lowers, and applies.
    let src = r#"
app HScrollCmd {
  window { title: "HScrollCmd" size: 400, 200 min_size: 320, 160 }
  state x_cmd: Int = 45;
  view {
    HorizontalScrollView(200, scroll_to: x_cmd) {
      HStack(spacing: 12) {
        Text("Channel 1")
        Text("Channel 2")
        Text("Channel 3")
        Text("Channel 4")
        Text("Channel 5")
        Text("Channel 6")
      }
    }
  }
}
"#;
    let runtime = crate::lang::compile("hscroll_cmd.ame", src).unwrap();
    let dsl_tree = runtime.view_tree().unwrap();
    let mut dsl_states = context.view_state_store();
    let mut dsl_renderer = WidgetRenderer::new();
    let mut dsl_scene = Scene::new();
    dsl_renderer
        .draw_with_assets_and_canvas(
            &mut dsl_scene,
            &dsl_tree,
            viewport,
            &mut dsl_states,
            &theme,
            1.0,
            false,
            &AssetStore::default(),
            &context,
            &mut NoCanvasDispatch,
        )
        .unwrap();
    let dsl_offsets = dsl_renderer.horizontal_scroll_offsets();
    assert_eq!(dsl_offsets.len(), 1);
    assert!((dsl_offsets[0].1 - 45.0).abs() < 0.5);
}

#[test]
fn dock_space_positional_syntax_and_split_merge_roundtrip() {
    let initial_layout = r#"{"root":{"type":"split","id":"root","axis":"horizontal","ratio":0.5,"first":{"type":"tabs","id":"left","panels":["a"],"active":"a"},"second":{"type":"tabs","id":"right","panels":["b","c"],"active":"b"}}}"#;
    let src = format!(
        r#"
app DockPositional {{
  window {{ title: "DockPositional" size: 900, 600 min_size: 480, 320 }}
  bind layout_state: String = {:?};
  action dock_changed;
  view {{
    DockSpace(layout_state, action: dock_changed) {{
      DockPanel(a, "Panel A") {{ Text("A") }}
      DockPanel(b, "Panel B") {{ Text("B") }}
      DockPanel(c, "Panel C") {{ Text("C") }}
    }}
  }}
}}
"#,
        initial_layout
    );
    let mut runtime = crate::lang::compile("dock_positional.ame", &src).unwrap();
    let tree = runtime.view_tree().unwrap();
    let json = serde_json::to_string(&tree).unwrap();
    assert!(json.contains("Panel A") && json.contains("Panel B"));

    // Verify DockLayout split + tab merge round-trip through the String binding.
    let mut layout: crate::docking::DockLayout = serde_json::from_str(initial_layout).unwrap();
    layout
        .apply_action(crate::docking::DockAction::DropPanel {
            tab_group: "left".to_owned(),
            panel: "c".to_owned(),
            position: crate::event::DropPosition::Bottom,
        })
        .unwrap();
    let updated_json = serde_json::to_string(&layout).unwrap();
    runtime
        .set_binding(
            "layout_state",
            crate::lang::Value::String(updated_json.clone()),
        )
        .unwrap();
    let tree2 = runtime.view_tree().unwrap();
    assert!(!serde_json::to_string(&tree2).unwrap().is_empty());
}

#[test]
fn color_picker_hue_bar_hit_index_survives_128px_cell_boundary() {
    let mut renderer = WidgetRenderer::new();
    renderer.color_picker_bounds.push(ColorPickerBounds {
        id: crate::view::ViewId(501),
        identity: crate::view::NodePath::default().child_key(crate::view::StableKey::from(501_u64)),
        color: "#ff0000".to_owned(),
        area_x: 0.0,
        area_y: 0.0,
        area_width: 180.0,
        area_height: 110.0,
        hue_x: 0.0,
        hue_y: 120.0,
        hue_width: 180.0,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    // y = 132.0 is inside the hue bar (120..140) and in grid cell y=1 (> 128),
    // whereas the SV square ends at y = 110.0 (cell y=0).
    let outcome = renderer.begin_color_picker_drag(90.0, 132.0);
    assert!(
        outcome.is_some(),
        "hue bar click across 128px cell boundary must hit"
    );
}

#[test]
fn transformed_scroll_view_and_pagination_hit_test_use_paint_transform() {
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let motion = context.state(ScrollMotion {
        offset: 10.0,
        velocity: 120.0,
        ..ScrollMotion::default()
    });
    let pager_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(503_u64));
    let transform = vello::kurbo::Affine::translate((260.0, 180.0));
    renderer.scroll_bounds.push(ScrollBounds {
        identity: crate::view::NodePath::default().child_key(crate::view::StableKey::from(502_u64)),
        motion: motion.clone(),
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 80.0,
        max_offset: 200.0,
        horizontal: false,
        scrollbar: ScrollbarVisibility::Auto,
        clips: Vec::new(),
        paint_transform: transform,
    });

    assert!(!renderer.touch_scrollable_at(30.0, 30.0));
    assert!(renderer.touch_scrollable_at(290.0, 210.0));
    assert!(!renderer.stop_scroll_animation_at(30.0, 30.0));
    assert!(renderer.stop_scroll_animation_at(290.0, 210.0));
    assert_eq!(motion.get().velocity, 0.0);

    renderer.pagination_bounds.push(PaginationBounds {
        id: crate::view::ViewId(502),
        identity: pager_path.clone(),
        page: 1,
        total_pages: 5,
        x: 0.0,
        y: 0.0,
        width: 120.0,
        height: 32.0,
        clips: Vec::new(),
        paint_transform: transform,
    });
    assert!(!renderer.set_focus_at(40.0, 16.0));
    assert!(renderer.set_focus_at(300.0, 196.0));
    assert_eq!(renderer.focused_identity_path(), Some(&pager_path));
}

#[test]
fn transformed_text_field_cursor_and_password_reveal_use_paint_transform() {
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let editor = context.state(TextEditorState::default());
    let path = crate::view::NodePath::default().child_key(crate::view::StableKey::from(601_u64));
    let transform = vello::kurbo::Affine::translate((240.0, 120.0));
    renderer.text_field_bounds.push(TextFieldBounds {
        id: crate::view::ViewId(601),
        identity: path.clone(),
        value: "abcdefghij".to_owned(),
        multiline: false,
        editable: true,
        autofocus: false,
        password: true,
        allow_reveal: true,
        font_size: 14.0,
        editor: editor.clone(),
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 32.0,
        clips: Vec::new(),
        paint_transform: transform,
    });

    // Clicking near the left padding (local x = 24.0 -> world x = 264.0) must
    // place the cursor near the beginning, not at the end ("abcdefghij".len()).
    assert!(renderer.set_focus_at(264.0, 136.0));
    let cursor = editor.get().cursor;
    assert!(
        cursor > 0 && cursor < 6,
        "cursor should land in the first half of text, got {cursor}"
    );

    assert!(!renderer.toggle_password_reveal_at(190.0, 16.0));
    assert!(renderer.toggle_password_reveal_at(240.0 + 185.0, 136.0));
    assert!(editor.get().password_revealed);
}

#[test]
fn transformed_drag_value_double_click_focuses_text_field() {
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let editor = context.state(TextEditorState::default());
    let field_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(602_u64));
    let slider_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(603_u64));
    let transform = vello::kurbo::Affine::translate((300.0, 160.0));

    renderer.text_field_bounds.push(TextFieldBounds {
        id: crate::view::ViewId(602),
        identity: field_path.clone(),
        value: "42.5".to_owned(),
        multiline: false,
        editable: true,
        autofocus: false,
        password: false,
        allow_reveal: false,
        font_size: 14.0,
        editor: editor.clone(),
        x: 0.0,
        y: 0.0,
        width: 60.0,
        height: 28.0,
        clips: Vec::new(),
        paint_transform: transform,
    });
    renderer.slider_bounds.push(SliderBounds {
        id: crate::view::ViewId(603),
        identity: slider_path,
        value: 42.5,
        min: 0.0,
        max: 100.0,
        disabled: false,
        scrub: None,
        x: 68.0,
        y: 0.0,
        width: 120.0,
        height: 28.0,
        clips: Vec::new(),
        paint_transform: transform,
    });

    assert!(renderer.focus_drag_value_input(300.0 + 90.0, 160.0 + 14.0));
    assert_eq!(renderer.focused_text_field_identity(), Some(&field_path));
    assert_eq!(editor.get().anchor, 0);
    assert_eq!(editor.get().cursor, 4);
}

#[test]
fn transformed_timeline_scrub_pan_and_zoom_use_paint_transform() {
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let path = crate::view::NodePath::default();
    let transform = vello::kurbo::Affine::translate((220.0, 140.0));
    renderer.timeline_bounds.push(TimelineBounds {
        id: crate::view::ViewId(701),
        identity: path.clone(),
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
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 60.0,
        ruler_height: 24.0,
        disabled: false,
        clips: Vec::new(),
        paint_transform: transform,
    });

    // Click in ruler at local (100, 10) -> world (320, 150)
    let press = renderer
        .begin_timeline_drag(&mut states, 320.0, 150.0)
        .expect("ruler scrub starts on translated timeline");
    let TimelinePressOutcome::Drag {
        scrub_time: Some(t0),
        ..
    } = press
    else {
        panic!("expected scrub outcome, got {press:?}");
    };
    assert!(
        (t0 - (100.0 / 60.0)).abs() < 1e-6,
        "unexpected initial scrub time {t0}"
    );

    // Drag to local (150, 10) -> world (370, 150)
    let update = renderer
        .update_timeline_drag(&mut states, 370.0, 150.0)
        .expect("scrub update");
    assert!((update.scrub_time.unwrap() - 2.5).abs() < 1e-6);
    renderer.end_timeline_drag(&mut states);

    // Zoom with modifier at local (100, 30) -> world (320, 170)
    let (consumed, nav) = renderer.scroll_timeline_at(&mut states, 320.0, 170.0, 0.0, -200.0, true);
    assert!(consumed);
    assert!(nav.is_some());
}

#[test]
fn transformed_selection_item_hit_test_and_center_use_paint_transform() {
    let mut renderer = WidgetRenderer::new();
    let id = crate::view::ViewId(702);
    let path = crate::view::NodePath::default();
    let transform = vello::kurbo::Affine::translate((300.0, 180.0));
    renderer.selection_bounds.push(SelectionBounds {
        id,
        identity: path,
        group: "items".to_string(),
        key: "alpha".to_string(),
        x: 0.0,
        y: 0.0,
        width: 120.0,
        height: 32.0,
        clips: Vec::new(),
        paint_transform: transform,
    });

    // Un-transformed local coordinate must miss
    assert!(
        renderer
            .selection_action_at(
                60.0,
                16.0,
                KeyModifiers::default(),
                crate::platform::DesktopPlatform::Linux,
            )
            .is_none()
    );

    // Transformed world coordinate must hit
    let hit = renderer.selection_action_at(
        360.0,
        196.0,
        KeyModifiers::default(),
        crate::platform::DesktopPlatform::Linux,
    );
    assert!(hit.is_some(), "expected transformed selection item to hit");
    assert_eq!(renderer.interactive_center(id), Some((360.0, 196.0)));
}

#[test]
fn transformed_card_hover_action_context_menu_and_cursor_use_paint_transform() {
    let mut renderer = WidgetRenderer::new();
    let transform = vello::kurbo::Affine::translate((280.0, 190.0));
    let card_id = crate::view::ViewId(801);
    let hover_id = crate::view::ViewId(802);
    let menu_id = crate::view::ViewId(803);
    let path = crate::view::NodePath::default();

    renderer.card_bounds.push(CardBounds {
        id: card_id,
        identity: path.clone(),
        radius: 8.0,
        hover_duration_ms: 140,
        hover_easing: crate::view::Easing::EaseOut,
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
        clips: Vec::new(),
        paint_transform: transform,
    });
    renderer.hover_action_bounds.push(HoverActionBounds {
        id: hover_id,
        identity: path.clone(),
        enter_action_id: Some("enter".to_owned()),
        exit_action_id: Some("exit".to_owned()),
        exit_delay_ms: 0,
        hover_group_id: None,
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
        clips: Vec::new(),
        paint_transform: transform,
    });
    renderer.context_menu_bounds.push(ContextMenuBounds {
        id: menu_id,
        identity: path.clone(),
        items: vec![ContextMenuItem::new("a", "Alpha")],
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
        clips: Vec::new(),
        paint_transform: transform,
    });
    renderer.cursor_bounds.push(CursorBounds {
        name: crate::app::CANVAS_POINTER_LOCK_MARKER.to_owned(),
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
        tooltip: None,
        paint_transform: transform,
    });

    // Local coordinate must miss
    assert!(!renderer.pointer_lock_marker_at(20.0, 20.0));
    assert!(!renderer.open_context_menu_at(20.0, 20.0));
    renderer.update_hover(20.0, 20.0);
    assert!(renderer.hovered_card.is_none());
    assert!(renderer.active_hover_actions.is_empty());

    // World coordinate must hit
    assert!(renderer.pointer_lock_marker_at(300.0, 210.0));
    assert!(renderer.open_context_menu_at(300.0, 210.0));
    renderer.close_context_menu();
    renderer.update_hover(300.0, 210.0);
    assert_eq!(renderer.hovered_card, Some(path.clone()));
    assert!(renderer.active_hover_actions.contains_key(&path));
}

#[test]
fn transformed_scroll_offset_button_center_and_overlay_hover_action_guard() {
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let transform = vello::kurbo::Affine::translate((240.0, 150.0));

    // scroll_offset_at must inverse-map paint_transform.
    let motion = context.state(ScrollMotion {
        offset: 42.0,
        ..ScrollMotion::default()
    });
    renderer.scroll_bounds.push(ScrollBounds {
        identity: crate::view::NodePath::default().child_key(crate::view::StableKey::from(901_u64)),
        motion,
        x: 0.0,
        y: 0.0,
        width: 120.0,
        height: 80.0,
        max_offset: 200.0,
        horizontal: false,
        scrollbar: ScrollbarVisibility::Auto,
        clips: Vec::new(),
        paint_transform: transform,
    });
    assert_eq!(renderer.scroll_offset_at(40.0, 40.0), None);
    assert_eq!(renderer.scroll_offset_at(280.0, 190.0), Some((42.0, 200.0)));

    // interactive_center must apply paint_transform for buttons.
    let btn_id = crate::view::ViewId(902);
    renderer.button_bounds.push(ButtonBounds {
        id: btn_id,
        identity: crate::view::NodePath::default().child_key(crate::view::StableKey::from(902_u64)),
        hovered: context.state(false),
        pressed: context.state(false),
        disabled: false,
        tooltip: None,
        selection_group: None,
        selection_key: None,
        action_id: Some("act".to_owned()),
        action_value: None,
        tone: ButtonTone::Secondary,
        selected: false,
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
        clips: Vec::new(),
        paint_transform: transform,
    });
    assert_eq!(renderer.interactive_center(btn_id), Some((290.0, 170.0)));

    // dynamic_canvas_tooltip hover check must respect canvas_paint_transforms.
    renderer.canvas_by_id.insert("c903".to_owned(), 0);
    renderer.canvas_bounds.push((
        "c903".to_owned(),
        crate::app::CanvasBounds {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 60.0,
            clip_x: 0.0,
            clip_y: 0.0,
            clip_width: 100.0,
            clip_height: 60.0,
            scale_factor: 1.0,
        },
    ));
    renderer.canvas_paint_transforms.push(transform);
    renderer.set_dynamic_canvas_tooltip("c903", Some("Node Tip".to_owned()), 290.0, 180.0);
    renderer.update_hover(290.0, 180.0);
    assert!(
        renderer.machines.hover.tooltip_deadline().is_some(),
        "transformed canvas dynamic tooltip should schedule hover deadline"
    );

    // HoverAction blocked by a modal overlay must not fire enter_action_id.
    let overlay_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(904_u64));
    let hover_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(905_u64));
    renderer.overlay_dismiss_bounds.push(OverlayDismissBounds {
        id: crate::view::ViewId(904),
        identity: overlay_path,
        x: 0.0,
        y: 0.0,
        width: 400.0,
        height: 300.0,
        content_x: 100.0,
        content_y: 100.0,
        content_width: 200.0,
        content_height: 100.0,
    });
    renderer.hover_action_bounds.push(HoverActionBounds {
        id: crate::view::ViewId(905),
        identity: hover_path.clone(),
        enter_action_id: Some("should_not_fire".to_owned()),
        exit_action_id: None,
        exit_delay_ms: 0,
        hover_group_id: None,
        x: 0.0,
        y: 0.0,
        width: 80.0,
        height: 40.0,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    renderer.update_hover(20.0, 20.0);
    assert!(!renderer.active_hover_actions.contains_key(&hover_path));
    assert!(renderer.pending_hover_actions.is_empty());
}

#[test]
fn transformed_command_palette_and_card_overlay_guard() {
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let transform = vello::kurbo::Affine::translate((240.0, 140.0));
    let palette_id = crate::view::ViewId(910);
    let palette_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(910_u64));

    renderer.palette_bounds.push(CommandPaletteBounds {
        id: palette_id,
        identity: palette_path,
        commands: vec![crate::view::CommandEntry::new("cmd.run", "Run")],
        autofocus: false,
        x: 0.0,
        y: 0.0,
        width: 240.0,
        height: 160.0,
        clips: Vec::new(),
        ime_cursor_rect: None,
        paint_transform: transform,
    });

    // Un-transformed local coordinate must miss.
    assert!(matches!(
        renderer.palette_pointer_down(&mut states, 40.0, 56.0),
        PalettePointerOutcome::None
    ));
    // World coordinate on first command row (query row height + padding) must activate.
    assert_eq!(
        renderer.palette_pointer_down(&mut states, 280.0, 140.0 + 56.0),
        PalettePointerOutcome::Activated(palette_id, "cmd.run".to_owned())
    );

    // Card behind a modal overlay must not become hovered_card.
    let overlay_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(911_u64));
    let card_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(912_u64));
    renderer.overlay_dismiss_bounds.push(OverlayDismissBounds {
        id: crate::view::ViewId(911),
        identity: overlay_path,
        x: 0.0,
        y: 0.0,
        width: 400.0,
        height: 300.0,
        content_x: 100.0,
        content_y: 100.0,
        content_width: 200.0,
        content_height: 100.0,
    });
    renderer.card_bounds.push(CardBounds {
        id: crate::view::ViewId(912),
        identity: card_path,
        radius: 8.0,
        hover_duration_ms: 140,
        hover_easing: crate::view::Easing::EaseOut,
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 60.0,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    renderer.update_hover(20.0, 20.0);
    assert!(renderer.hovered_card.is_none());
}

#[test]
fn transformed_palette_geometry_and_overlay_tooltip_pointer_lock_guards() {
    let mut renderer = WidgetRenderer::new();
    let transform = vello::kurbo::Affine::translate((180.0, 110.0));
    let palette_id = crate::view::ViewId(920);
    let palette_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(920_u64));

    renderer.palette_bounds.push(CommandPaletteBounds {
        id: palette_id,
        identity: palette_path.clone(),
        commands: vec![crate::view::CommandEntry::new("cmd.open", "Open")],
        autofocus: false,
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 120.0,
        clips: Vec::new(),
        ime_cursor_rect: Some((20.0, 8.0, 1.0, 16.0)),
        paint_transform: transform,
    });
    renderer.active_palette = Some(palette_path);

    // palette_query_center must apply paint_transform.
    assert_eq!(
        renderer.palette_query_center(palette_id),
        Some((
            180.0 + 100.0,
            110.0 + f64::from(PALETTE_QUERY_ROW_HEIGHT * 0.5)
        ))
    );
    // palette_ime_cursor_geometry must apply paint_transform.
    assert_eq!(
        renderer.palette_ime_cursor_geometry(),
        Some((200.0, 118.0, 1.0, 16.0))
    );

    // Modal overlay must block both cursor tooltip hover and pointer_lock_marker_at.
    let overlay_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(921_u64));
    let tip_path =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(922_u64));
    renderer.overlay_dismiss_bounds.push(OverlayDismissBounds {
        id: crate::view::ViewId(921),
        identity: overlay_path,
        x: 0.0,
        y: 0.0,
        width: 400.0,
        height: 300.0,
        content_x: 100.0,
        content_y: 100.0,
        content_width: 200.0,
        content_height: 100.0,
    });
    renderer.cursor_bounds.push(CursorBounds {
        name: crate::app::CANVAS_POINTER_LOCK_MARKER.to_owned(),
        x: 0.0,
        y: 0.0,
        width: 80.0,
        height: 40.0,
        tooltip: Some(TooltipMarker {
            id: crate::view::ViewId(922),
            identity: tip_path,
            delay_ms: Some(0),
        }),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    assert!(!renderer.pointer_lock_marker_at(20.0, 20.0));
    renderer.update_hover(20.0, 20.0);
    assert!(renderer.machines.hover.tooltip_deadline().is_none());
}
