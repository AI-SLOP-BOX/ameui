use super::*;

#[test]
fn shift_slider_scrub_uses_tenth_of_coarse_travel() {
    let tree = View::Slider(crate::view::SliderView::new(0.0, 0.0, 100.0))
        .frame(Some(200), Some(24))
        .build()
        .expect("slider builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = Viewport {
        width: 300,
        height: 120,
    };
    let theme = Theme::light();
    renderer
        .draw(&mut Scene::new(), &tree, viewport, &mut states, &theme, 1.0)
        .expect("slider draws");
    let bounds = renderer
        .slider_bounds
        .first()
        .cloned()
        .expect("slider bounds");
    let start_x = f64::from(bounds.x + bounds.width * 0.5);
    let end_x = f64::from(bounds.x + bounds.width - 8.0);
    let center_y = f64::from(bounds.y + bounds.height * 0.5);

    // Coarse drag to the far end.
    let (_, coarse_start) = renderer
        .begin_slider_drag(start_x, center_y)
        .expect("coarse drag begins");
    let coarse = renderer
        .update_slider_drag(end_x, center_y)
        .map(|(_, value)| value)
        .expect("coarse value");
    renderer.end_slider_drag();

    // Reset bounds from a fresh draw, then fine (Shift) drag to the same end.
    let mut states = context.view_state_store();
    renderer
        .draw(&mut Scene::new(), &tree, viewport, &mut states, &theme, 1.0)
        .expect("redraw resets slider bounds");
    let (_, fine_start) = renderer
        .begin_slider_drag(start_x, center_y)
        .expect("fine drag begins");
    renderer.set_slider_fine_scrub(true);
    let fine = renderer
        .update_slider_drag(end_x, center_y)
        .map(|(_, value)| value)
        .expect("fine value");
    renderer.end_slider_drag();
    renderer.set_slider_fine_scrub(false);

    assert!(coarse > 50.0, "coarse reaches far end: {coarse}");
    let expected = fine_start + (coarse - fine_start) * 0.1;
    assert!(
        (fine - expected).abs() < 1.0,
        "fine scrub is 0.1x travel: {fine} vs expected {expected} (coarse {coarse}, start {coarse_start})"
    );
    let _ = coarse_start;
}

#[test]
fn double_click_drag_value_slider_focuses_numeric_input() {
    let tree = View::HStack(vec![
        View::TextField(TextFieldView::new("12.5", "")).frame(Some(96), None),
        View::Slider(crate::view::SliderView::new(12.5, 0.0, 100.0)).frame(Some(144), None),
    ])
    .build()
    .expect("composite builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 400,
                height: 160,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("composite draws");
    let slider = renderer
        .slider_bounds
        .first()
        .cloned()
        .expect("slider bounds");
    let x = f64::from(slider.x + slider.width / 2.0);
    let y = f64::from(slider.y + slider.height / 2.0);

    assert!(
        renderer.focus_drag_value_input(x, y),
        "double click focuses the numeric field"
    );
    assert!(
        renderer.focused_text_field_id().is_some(),
        "numeric field owns focus"
    );
    assert_eq!(
        renderer.focused_selection_range(),
        Some((0, 4)),
        "whole value is selected for direct overwrite"
    );
}

#[test]
fn renderer_ime_timeline_syncs_composition_machine() {
    let tree = View::TextField(TextFieldView::new("", ""))
        .build()
        .expect("field builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 300,
                height: 120,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("field draws");
    let id = renderer.text_field_bounds[0].id;
    let bounds = renderer.text_field_bounds[0].clone();
    renderer.set_focus_at(
        f64::from(bounds.x + bounds.width / 2.0),
        f64::from(bounds.y + bounds.height / 2.0),
    );
    assert_eq!(renderer.focused_text_field_id(), Some(id));

    assert!(renderer.update_preedit("予定".to_owned(), Some((0, 2))));
    assert_eq!(renderer.machines.ime.preedit_text(), Some("予定"));
    assert!(renderer.update_preedit("予定の確認".to_owned(), Some((0, 5))));
    assert_eq!(renderer.machines.ime.preedit_text(), Some("予定の確認"));

    // A committed insertion finalizes the machine timeline.
    assert!(renderer.insert_text("予定の確認").is_some());
    assert!(!renderer.machines.ime.is_composing());

    // A fresh preedit followed by cancel returns the machine to Idle.
    assert!(renderer.update_preedit("途中".to_owned(), Some((0, 2))));
    assert!(renderer.machines.ime.is_composing());
    assert!(renderer.cancel_preedit());
    assert!(!renderer.machines.ime.is_composing());
}

#[test]
fn oversized_ime_preedit_is_clamped_to_req500_caps() {
    let context = StateContext::default();
    let tree = View::TextField(crate::view::TextFieldView::new("", "Input"))
        .build()
        .expect("field builds")
        .tree;
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 300,
                height: 120,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("field draws");
    let bounds = renderer.text_field_bounds[0].clone();
    renderer.set_focus_at(
        f64::from(bounds.x + bounds.width / 2.0),
        f64::from(bounds.y + bounds.height / 2.0),
    );

    // 80,000 CJK chars = 240,000 UTF-8 bytes (exceeds both MAX_PASTE_BYTES and MAX_PASTE_CHARS).
    let huge = "あ".repeat(80_000);
    assert!(renderer.update_preedit(huge.clone(), Some((0, huge.len()))));
    let kept = renderer.machines.ime.preedit_text().expect("preedit set");
    let kept_len = kept.len();
    assert!(kept_len <= crate::cap_policy::MAX_PASTE_BYTES);
    assert!(kept.chars().count() <= crate::cap_policy::MAX_PASTE_CHARS);
    assert_eq!(kept_len % 3, 0, "must remain on UTF-8 char boundary");
    let editor = renderer.focused_field().expect("focused").editor.get();
    assert_eq!(editor.preedit.len(), kept_len);
    assert_eq!(editor.preedit_cursor, Some((0, kept_len)));

    // Ascii string exceeding MAX_PASTE_CHARS is clipped at character cap.
    let huge_ascii = "x".repeat(crate::cap_policy::MAX_PASTE_CHARS + 500);
    assert!(renderer.update_preedit(huge_ascii, Some((10, 999_999))));
    let kept_ascii = renderer.machines.ime.preedit_text().expect("preedit set");
    assert_eq!(kept_ascii.chars().count(), crate::cap_policy::MAX_PASTE_CHARS);
    let editor = renderer.focused_field().expect("focused").editor.get();
    assert_eq!(editor.preedit_cursor, Some((10, crate::cap_policy::MAX_PASTE_CHARS)));
}

#[test]
fn renderer_dispatch_event_routes_through_unified_step() {
    let tree = View::Button(crate::view::ButtonView::new("Dispatch"))
        .build()
        .expect("button builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 300,
                height: 120,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("button draws");
    let id = renderer.button_bounds[0].id;
    let identity = renderer.button_bounds[0].identity.clone();
    let effects = renderer.dispatch_event(crate::interaction_fsm::InteractionEvent::PointerDown(
        identity.clone(),
    ));
    assert!(effects.redraw);
    assert!(renderer.machines.press.pointer_target() == Some(&identity));
    let effects = renderer.dispatch_event(crate::interaction_fsm::InteractionEvent::PointerUp(
        Some(identity),
    ));
    assert!(effects.redraw);
    assert_eq!(
        renderer.machines.press,
        crate::press_machine::PressState::Idle
    );
    let _ = id;
}

#[test]
fn hit_area_route_shares_unified_press_machine() {
    let tree = View::accessible_hit_area(
        View::Text("Save".to_owned()).frame(Some(160), Some(48)),
        crate::view::AccessibilityRole::Button,
        "Save",
        "activate",
    )
    .build()
    .expect("hit area builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 300,
                height: 120,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("hit area draws");
    let bounds = renderer
        .button_bounds
        .first()
        .cloned()
        .expect("hit area registers pressable bounds");
    let identity = bounds.identity.clone();

    // The same identity flows through the unified dispatcher.
    let effects = renderer.dispatch_event(crate::interaction_fsm::InteractionEvent::PointerDown(
        identity.clone(),
    ));
    assert!(effects.redraw);
    assert!(renderer.machines.press.pointer_target() == Some(&identity));
    let effects = renderer.dispatch_event(crate::interaction_fsm::InteractionEvent::PointerUp(
        Some(identity.clone()),
    ));
    assert!(effects.redraw);
    assert_eq!(
        renderer.machines.press,
        crate::press_machine::PressState::Idle
    );
}

#[test]
fn split_pane_layout_clamps_to_parent_size() {
    let tree = crate::view::SplitPane(
        crate::view::StackAxis::Vertical,
        0.5,
        View::Text("first".to_owned()),
        View::Text("second".to_owned()),
    )
    .build()
    .expect("split pane builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 300,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("split pane draws");
    let split_identity = tree.root.identity.clone();
    let node_id = renderer
        .retained_layout_nodes
        .get(&split_identity)
        .map(|(id, _)| *id)
        .expect("split node registered");
    let style = renderer
        .layout_tree
        .style_of(node_id)
        .expect("style readable");
    assert_eq!(
        style.max_size.height,
        taffy::style::LengthPercentageAuto::percent(1.0),
        "SplitPane height must clamp to parent (REQ-405)"
    );
}

#[test]
fn req407_zstack_conditional_modal_layouts_and_draws() {
    let source = r##"
app Req407 {
  window { title: "Req407" size: 800, 600 min_size: 400, 300 }
  bind open: Bool = true;
  view {
ZStack {
  Text("Background")
  If(open) {
    ZStack {
      Surface(background: "#06090f") { Spacer }
      Center { Card { Text("Modal") } }
    }
  }
}
  }
}
"##;
    let runtime = crate::lang::compile("req407.ame", source).expect("compiles");
    let harness = crate::testing::UiTestHarness::new(
        runtime,
        Viewport {
            width: 800,
            height: 600,
        },
    )
    .expect("harness builds");
    fn find_text(node: &crate::view::ViewNode, text: &str) -> Option<crate::view::ViewId> {
        if let crate::view::ViewKind::Text(value) = &node.kind
            && value == text
        {
            return Some(node.id);
        }
        node.children.iter().find_map(|c| find_text(c, text))
    }
    fn find_scrim(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if let crate::view::ViewKind::CardStyled {
            background_color: Some(color),
            ..
        } = &node.kind
            && color == "#06090f"
        {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scrim)
    }
    let scrim = find_scrim(&harness.tree().root).expect("scrim node exists");
    let modal = find_text(&harness.tree().root, "Modal").expect("modal node exists");
    for (name, id) in [("scrim", scrim), ("modal", modal)] {
        let [x, y, w, h] = harness.layout_bounds(id).unwrap_or_default();
        assert!(
            w > 0.0 && h > 0.0,
            "{name} must have non-zero layout bounds: {x},{y},{w},{h} (REQ-407)"
        );
    }
    // The modal text must actually be painted (not merely laid out).
    let mut harness = harness;
    let image = harness.capture_snapshot().expect("snapshot captures");
    let painted = image.pixels().filter(|p| p.0[3] > 0).count();
    assert!(
        painted > 1000,
        "modal+scrim must paint pixels, got {painted} (REQ-407)"
    );
}

#[test]
fn req406_card_expands_to_max_width_and_centers() {
    let source = r#"
app Req406 {
  window { title: "Req406" size: 800, 600 min_size: 400, 300 }
  view {
ZStack {
  Center {
    MaxWidth(700) {
      Card {
        HStack(spacing: 0) {
          Surface { Text("Nav") }.frame(width: 200)
          Grow(1) { Text("Main Content") }
        }
      }
    }
  }
}
  }
}
"#;
    let runtime = crate::lang::compile("req406.ame", source).expect("compiles");
    let harness = crate::testing::UiTestHarness::new(
        runtime,
        Viewport {
            width: 800,
            height: 600,
        },
    )
    .expect("harness builds");
    fn find(
        node: &crate::view::ViewNode,
        pred: impl Fn(&crate::view::ViewKind) -> bool + Copy,
    ) -> Option<crate::view::ViewId> {
        if pred(&node.kind) {
            return Some(node.id);
        }
        node.children.iter().find_map(|c| find(c, pred))
    }
    fn find_text_in(node: &crate::view::ViewNode, text: &str) -> Option<crate::view::ViewId> {
        if let crate::view::ViewKind::Text(v) = &node.kind
            && v == text
        {
            return Some(node.id);
        }
        node.children.iter().find_map(|c| find_text_in(c, text))
    }
    let card = find(&harness.tree().root, |k| {
        matches!(k, crate::view::ViewKind::Card)
    })
    .expect("Card node exists");
    let max_width = find(&harness.tree().root, |k| {
        matches!(k, crate::view::ViewKind::MaxWidth { .. })
    })
    .expect("MaxWidth node exists");
    let grow = find(&harness.tree().root, |k| {
        matches!(k, crate::view::ViewKind::Grow { .. })
    })
    .expect("Grow node exists");
    let main = find_text_in(&harness.tree().root, "Main Content").expect("Main text exists");

    let [mx, _, _, _] = harness.layout_bounds(max_width).expect("MaxWidth bounds");
    let [_, _, cw, _] = harness.layout_bounds(card).expect("Card bounds");
    let [_, _, gw, _] = harness.layout_bounds(grow).expect("Grow bounds");
    let [_, _, mw, _] = harness.layout_bounds(main).expect("Main bounds");
    assert!(
        (cw - 700.0).abs() < 1.0,
        "Card must expand to MaxWidth 700, got {cw} (REQ-406)"
    );
    assert!(
        mx > 0.0 && (mx - 26.0).abs() < 40.0,
        "Card must be horizontally centered, MaxWidth x={mx} (REQ-406)"
    );
    assert!(
        gw > 100.0,
        "Grow(1) must keep a non-zero width, got {gw} (REQ-406)"
    );
    assert!(mw > 0.0, "Main Content must paint with non-zero width");
    assert!(
        harness.layout_overflows().is_empty(),
        "no layout overflows: {:?}",
        harness.layout_overflows()
    );
}

#[test]
fn req408_relative_frame_accepts_width_bounds() {
    let source = r#"
app Req408 {
  window { title: "Req408" size: 800, 600 min_size: 400, 300 }
  view {
Card { Text("Sized") }
.relative_frame(width: 0.78, height: 0.82, min_width: 320, max_width: 960, min_height: 240, max_height: 700)
  }
}
"#;
    // `amec check` equivalent: compile + validate the source.
    let runtime =
        crate::lang::compile("req408.ame", source).expect("relative_frame width compiles");
    fn find(
        node: &crate::view::ViewNode,
        pred: impl Fn(&crate::view::ViewKind) -> bool + Copy,
    ) -> Option<crate::view::ViewId> {
        if pred(&node.kind) {
            return Some(node.id);
        }
        node.children.iter().find_map(|c| find(c, pred))
    }
    let tree = runtime.view_tree().expect("tree builds");
    let rw = find(&tree.root, |k| {
        matches!(k, crate::view::ViewKind::RelativeWidth { .. })
    })
    .expect("width dimension lowered to RelativeWidth");
    let rf = find(&tree.root, |k| {
        matches!(k, crate::view::ViewKind::RelativeFrame { .. })
    })
    .expect("height dimension lowered to RelativeFrame");
    let _ = (rw, rf);

    // `amec measure` equivalent: render and verify the clamped fractions.
    let harness = crate::testing::UiTestHarness::new(
        runtime,
        Viewport {
            width: 800,
            height: 600,
        },
    )
    .expect("harness builds");
    let [_, _, w, _] = harness.layout_bounds(rw).expect("RelativeWidth bounds");
    let [_, _, _, h] = harness.layout_bounds(rf).expect("RelativeFrame bounds");
    assert!(
        (w - 586.0).abs() < 12.0,
        "width must be 0.78*752 clamped to [320,960], got {w} (REQ-408)"
    );
    assert!(
        (h - 469.0).abs() < 12.0,
        "height must be 0.82*572 clamped to [240,700], got {h} (REQ-408)"
    );
}

#[test]
fn req415_checkbox_respects_max_width_without_overlap() {
    let source = r#"
app ChkWrap {
  window { title: "ChkWrap" size: 600, 200 min_size: 320, 160 }
  bind chk: Bool = true; bind sld: Float = 0.5;
  action a1; action a2;
  view {
    Padding(20) { HStack(spacing: 16) {
      MaxWidth(220) { Checkbox("長い日本語のチェックボックスラベルが折り返された時に右隣のウィジェットへ突き抜けないか確認", chk, action: a1) }
      MaxWidth(180) { Slider(sld, min: 0.0, max: 1.0, action: a2) }
    } }
  }
}
"#;
    let runtime = crate::lang::compile("chkwrap.ame", source).expect("compiles");
    let harness = crate::testing::UiTestHarness::new(
        runtime,
        Viewport {
            width: 600,
            height: 200,
        },
    )
    .expect("harness builds");
    fn find(
        node: &crate::view::ViewNode,
        pred: impl Fn(&crate::view::ViewKind) -> bool + Copy,
    ) -> Option<crate::view::ViewId> {
        if pred(&node.kind) {
            return Some(node.id);
        }
        node.children.iter().find_map(|c| find(c, pred))
    }
    let checkbox = find(&harness.tree().root, |k| {
        matches!(k, crate::view::ViewKind::Checkbox { .. })
    })
    .expect("checkbox exists");
    let [_, _, w, _] = harness.layout_bounds(checkbox).expect("checkbox bounds");
    assert!(
        w <= 220.0,
        "Checkbox must respect MaxWidth(220), got {w} (REQ-415)"
    );
    assert!(
        harness.layout_overflows().is_empty(),
        "no overlap with adjacent nodes: {:?}",
        harness.layout_overflows()
    );
}

#[test]
fn req419_button_badge_respect_max_width() {
    let source = r#"
app BtnBadgeClip {
  window { title: "BtnBadgeClip" size: 600, 200 min_size: 320, 160 }
  bind txt: String = "abc"; action act;
  view {
    Padding(20) { HStack(spacing: 12) {
      MaxWidth(130) { Button("とても長い日本語ボタンがはみ出るかテスト", action: act, tone: primary) }
      MaxWidth(110) { Badge("長すぎる日本語バッジテスト") }
      MaxWidth(160) { TextField(txt, "Input", action: act) }
    } }
  }
}
"#;
    let runtime = crate::lang::compile("btnbadge.ame", source).expect("compiles");
    let harness = crate::testing::UiTestHarness::new(
        runtime,
        Viewport {
            width: 600,
            height: 200,
        },
    )
    .expect("harness builds");
    fn find(
        node: &crate::view::ViewNode,
        pred: impl Fn(&crate::view::ViewKind) -> bool + Copy,
    ) -> Option<crate::view::ViewId> {
        if pred(&node.kind) {
            return Some(node.id);
        }
        node.children.iter().find_map(|c| find(c, pred))
    }
    let button = find(&harness.tree().root, |k| {
        matches!(k, crate::view::ViewKind::Button { .. })
    })
    .expect("button exists");
    let badge = find(&harness.tree().root, |k| {
        matches!(k, crate::view::ViewKind::Badge { .. })
    })
    .expect("badge exists");
    let [_, _, bw, _] = harness.layout_bounds(button).expect("button bounds");
    let [_, _, dw, _] = harness.layout_bounds(badge).expect("badge bounds");
    assert!(
        bw <= 130.0,
        "Button must respect MaxWidth(130), got {bw} (REQ-419)"
    );
    assert!(
        dw <= 110.0,
        "Badge must respect MaxWidth(110), got {dw} (REQ-419)"
    );
    assert!(
        harness.layout_overflows().is_empty(),
        "no overlap: {:?}",
        harness.layout_overflows()
    );
}

#[test]
fn req420_tabs_labels_do_not_overlap_under_max_width() {
    let source = r#"
app TabsOverlap {
  window { title: "TabsOverlap" size: 480, 240 min_size: 320, 160 }
  bind tab_key: String = "t1"; action on_tab;
  view {
    Padding(20) { MaxWidth(260) { Tabs(tab_key, action: on_tab) {
      Tab("t1", "一般設定 (General)") { Text("1") }
      Tab("t2", "カラーグレーディング (Color)") { Text("2") }
      Tab("t3", "タイムラインとエフェクト") { Text("3") }
    } } }
  }
}
"#;
    let runtime = crate::lang::compile("tabsoverlap.ame", source).expect("compiles");
    let harness = crate::testing::UiTestHarness::new(
        runtime,
        Viewport {
            width: 480,
            height: 240,
        },
    )
    .expect("harness builds");
    fn buttons(node: &crate::view::ViewNode, out: &mut Vec<crate::view::ViewId>) {
        if matches!(node.kind, crate::view::ViewKind::Button { .. }) {
            out.push(node.id);
        }
        for c in &node.children {
            buttons(c, out);
        }
    }
    let mut ids = Vec::new();
    buttons(&harness.tree().root, &mut ids);
    assert_eq!(ids.len(), 3, "three tab buttons");
    let mut rects: Vec<[f32; 4]> = ids
        .iter()
        .map(|id| harness.layout_bounds(*id).expect("button bounds"))
        .collect();
    rects.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap());
    for pair in rects.windows(2) {
        let right_a = pair[0][0] + pair[0][2];
        assert!(
            right_a <= pair[1][0] + 0.5,
            "tab buttons must not overlap: {:?} vs {:?} (REQ-420)",
            pair[0],
            pair[1]
        );
    }
    assert!(harness.layout_overflows().is_empty());
    // Long labels must be ellipsized to their button widths, otherwise their
    // glyphs visually overlap the neighboring tab (REQ-420).
    for (needle, id) in [("カラーグレ", ids[1]), ("タイムラ", ids[2])] {
        let [_, _, bw, _] = harness.layout_bounds(id).expect("button bounds");
        let raster = harness
            .renderer()
            .text_raster_width_containing(needle)
            .expect("label raster cached");
        assert!(
            raster as f32 <= bw + 4.0,
            "tab label `{needle}` raster {raster} exceeds button width {bw} (REQ-420)"
        );
    }
}

#[test]
fn req421_system_theme_event_switches_default_app_palette() {
    let source = r#"
app ThemeFollow {
  window { title: "ThemeFollow" size: 400, 200 min_size: 240, 160 }
  view { Padding(20) { Card { Padding(12) { Text("System Theme Test") } } } }
}
"#;
    let runtime = crate::lang::compile("themefollow.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        Viewport {
            width: 400,
            height: 200,
        },
    )
    .expect("harness builds");
    let light_bg = harness.visible_theme().background.to_rgba8();

    crate::app::App::on_event(
        harness.app_mut(),
        &crate::event::AmeEvent::SystemThemeChanged { dark: true },
    );
    harness.refresh().expect("rebuild after theme change");
    let dark_bg = harness.visible_theme().background.to_rgba8();
    assert_ne!(
        light_bg, dark_bg,
        "--system-theme dark must change the background (REQ-421)"
    );

    crate::app::App::on_event(
        harness.app_mut(),
        &crate::event::AmeEvent::SystemThemeChanged { dark: false },
    );
    harness.refresh().expect("rebuild after theme change");
    let back_to_light = harness.visible_theme().background.to_rgba8();
    assert_eq!(
        back_to_light, light_bg,
        "--system-theme light restores the light palette"
    );
}

#[test]
fn req418_accordion_expanded_body_does_not_overlap_next_card() {
    let source = r#"
app AccOverlap {
  window { title: "AccOverlap" size: 640, 480 min_size: 320, 240 }
  bind open: Bool = true; action act;
  view {
    Padding(20) { VStack(spacing: 12) {
      Accordion("開いた Accordion", expanded: open) { VStack(spacing: 6) { Text("中身のテキスト") Button("中身のボタン", action: act) } }
      Card { Padding(10) { Text("後続カード") } }
    } }
  }
}
"#;
    let runtime = crate::lang::compile("accoverlap.ame", source).expect("compiles");
    let harness = crate::testing::UiTestHarness::new(
        runtime,
        Viewport {
            width: 640,
            height: 480,
        },
    )
    .expect("harness builds");
    fn find(
        node: &crate::view::ViewNode,
        pred: impl Fn(&crate::view::ViewKind) -> bool + Copy,
    ) -> Option<crate::view::ViewId> {
        if pred(&node.kind) {
            return Some(node.id);
        }
        node.children.iter().find_map(|c| find(c, pred))
    }
    let accordion = find(&harness.tree().root, |k| {
        matches!(k, crate::view::ViewKind::Accordion { .. })
    })
    .expect("accordion exists");
    let button = find(&harness.tree().root, |k| {
        matches!(k, crate::view::ViewKind::Button { .. })
    })
    .expect("body button exists");
    let card = find(&harness.tree().root, |k| {
        matches!(k, crate::view::ViewKind::Card)
    })
    .expect("card exists");
    let [ax, ay, aw, ah] = harness.layout_bounds(accordion).expect("accordion bounds");
    let [bx, by, bw, bh] = harness.layout_bounds(button).expect("button bounds");
    let [cx, cy, cw, ch] = harness.layout_bounds(card).expect("card bounds");
    let _ = (ax, aw, bx, bw, cx, cw, ch);
    assert!(
        by >= ay && by + bh <= ay + ah,
        "body button must be inside accordion bounds"
    );
    assert!(
        cy >= ay + ah,
        "following Card must start below Accordion's full expanded height (REQ-418)"
    );
    assert!(harness.layout_overflows().is_empty());

    // A collapsed accordion must be shorter: the expanded body contributes to
    // the layout height (REQ-418).
    let collapsed_source = source.replace("expanded: open", "expanded: false");
    let collapsed_rt =
        crate::lang::compile("accollapsed.ame", &collapsed_source).expect("compiles");
    let collapsed = crate::testing::UiTestHarness::new(
        collapsed_rt,
        Viewport {
            width: 640,
            height: 480,
        },
    )
    .expect("harness builds");
    let collapsed_h = collapsed
        .layout_bounds(accordion)
        .expect("collapsed bounds")[3];
    assert!(
        ah > collapsed_h + 20.0,
        "expanded accordion height {ah} must include body (collapsed {collapsed_h}) (REQ-418)"
    );
}
