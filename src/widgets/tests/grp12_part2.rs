use super::*;

#[test]
fn relative_frame_accepts_width_bounds() {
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
fn checkbox_respects_max_width_without_overlap() {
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
fn button_badge_respect_max_width() {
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
fn tabs_labels_do_not_overlap_under_max_width() {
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
fn system_theme_event_switches_default_app_palette() {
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
fn accordion_expanded_body_does_not_overlap_next_card() {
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
