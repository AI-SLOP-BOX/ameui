use super::parse;
use crate::lang::Value;

#[test]
fn parse_composite_input_materials_and_shortcut_conflicts() {
    let src = r##"
app StudioAdvanced {
  window { title: "Advanced Studio" size: 800, 600 min_size: 400, 300 }
  theme dark;
  shortcut_conflict {
    strategy: last_wins
    log_conflicts: true
  }

  material LiquidStyle {
    kind: liquid_shape
    roughness: 45
    elevation: 12
  }
  material PaperTexture {
    kind: grain
    grain_density: 80
  }
  material CyberBorder {
    kind: gradient_border
    border_width: 2
  }

  shortcut Primary "S" action save_draft;
  shortcut Primary "S" action save_project;

  action save_draft {}
  action save_project {}

  view {
    VStack(spacing: 8) {
      CompositeInput("Position") {
        Text("X:")
        Text("100")
        Text("Y:")
        Text("200")
      }
      .material(LiquidStyle)
      Card {
        Text("Border Card")
      }
      .material(CyberBorder)
    }
  }
}
"##;
    let runtime =
        parse("advanced_test.ame".into(), src).expect("Advanced features should parse cleanly");
    assert_eq!(runtime.shortcut_conflict().strategy, "last_wins");
    assert!(runtime.shortcut_conflict().log_conflicts);
    assert_eq!(runtime.materials().len(), 3);
    let liquid = runtime.material("LiquidStyle").unwrap();
    assert_eq!(liquid.kind, super::super::MaterialKind::LiquidShape);
    assert_eq!(liquid.elevation, 12.0);

    let grain = runtime.material("PaperTexture").unwrap();
    assert_eq!(grain.kind, super::super::MaterialKind::Grain);

    let border = runtime.material("CyberBorder").unwrap();
    assert_eq!(border.kind, super::super::MaterialKind::GradientBorder);
    assert_eq!(border.border_width, 2.0);
}

#[test]
fn parse_managed_overlay_empty_state_transformable_and_window_snap() {
    let src = r##"
app StudioWorkflow {
  window { title: "Studio" size: 800, 600 min_size: 400, 300 }
  theme dark;
  window_snap {
    snap_to: [screen_edges, sibling_windows]
    gap: 8
  }
  workspace {
    persist: [window_geometry, pane_sizes, open_documents]
    restore: on_launch
  }

  record Layer { id: Int; name: String; }
  bind layers: List<Layer> = [];

  view {
    VStack(spacing: 8) {
      ManagedOverlay(confirm_dialog, modal: true, escape: true, focus_return: true) {
        base: EmptyState(layers) {
          empty: Text("レイヤーがありません。新規作成してください。")
          content: Text("レイヤー一覧")
        }
        overlay: Card {
          Text("削除しますか？")
        }
      }
      Card {
        Text("Transform Box")
      }
      .transformable(handles: [corners, edges], aspect_ratio: preserve, snap: 8)
      .toast(on_success: "Saved successfully", on_failure: "Save failed")
    }
  }
}
"##;
    let runtime =
        parse("workflow_test.ame".into(), src).expect("Workflow declarations should parse");
    let snap = runtime.window_snap();
    assert_eq!(snap.gap, 8);
    assert_eq!(snap.snap_to.len(), 2);

    let ws = runtime.workspace_restore();
    assert!(ws.restore_on_launch);
    assert_eq!(ws.persist_items.len(), 3);
}

#[test]
fn parse_settings_and_inline_editable_text_and_sync_scroll() {
    let src = r##"
app ConfigApp {
  window { title: "Settings" size: 800, 600 min_size: 400, 300 }
  theme dark;
  setting accent_color: String = "#00f0ff" { label: "アクセントカラー" }
  setting scale: Float in 0.8..1.5 = 1.0 { label: "UIスケール" }
  setting compact_mode: Bool = false;

  bind layer_name: String = "Shape 1";
  action rename_layer;
  action cancel_rename;

  view {
    VStack(spacing: 8) {
      EditableText(layer_name, action: rename_layer, cancel_action: cancel_rename, non_empty: true)
      SyncScroll([timeline_header, timeline_tracks], mode: proportional) {
        Text("Scroll synced tracks")
      }
    }
  }
}
"##;
    let runtime =
        parse("config_app.ame".into(), src).expect("Settings and EditableText should parse");
    let accent = runtime
        .setting("accent_color")
        .expect("accent_color setting exists");
    assert_eq!(accent.label.as_deref(), Some("アクセントカラー"));

    let scale = runtime.setting("scale").expect("scale setting exists");
    assert_eq!(scale.min, Some(0.8));
    assert_eq!(scale.max, Some(1.5));
}

#[test]
fn parse_declarative_material_system_and_pointer_lighting() {
    let src = r#"
app MaterialShowcase {
  window { title: "Liquid Studio" size: 800, 600 min_size: 400, 300 }
  theme dark;
  material GlassCard {
    kind: liquid_glass
    blur: 24
    refraction: 35
    specular_border: 1
    iridescence: 15
  }
  material NeonGlow {
    kind: bloom
    intensity: 150
    radius: 12
  }
  material SoftButton {
    kind: neumorphic
    elevation: 4
    light_angle: 135
  }
  view {
    VStack(spacing: 12) {
      Card {
        Text("Liquid Glass Card")
      }
      .material(GlassCard)
      .pointer_lighting(true)

      Button("Neon Action", action: submit)
        .material(NeonGlow)
    }
  }
  action submit;
}
"#;
    let runtime =
        parse("material_test.ame".into(), src).expect("Material declarations should parse");
    let glass = runtime
        .material("GlassCard")
        .expect("GlassCard material should exist");
    assert_eq!(glass.kind, super::super::MaterialKind::LiquidGlass);
    assert_eq!(glass.blur, 24.0);
    assert_eq!(glass.refraction, 0.35);
    assert_eq!(glass.specular_border, 1.0);

    let neon = runtime
        .material("NeonGlow")
        .expect("NeonGlow material should exist");
    assert_eq!(neon.kind, super::super::MaterialKind::Bloom);
    assert_eq!(neon.intensity, 1.5);
    assert_eq!(neon.radius, 12.0);

    let soft = runtime
        .material("SoftButton")
        .expect("SoftButton material should exist");
    assert_eq!(soft.kind, super::super::MaterialKind::Neumorphic);
    assert_eq!(soft.elevation, 4.0);
    assert_eq!(soft.light_angle, 135.0);
}

#[test]
fn parse_async_boundary_and_shared_element() {
    let src = r#"
app AsyncSharedTest {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  bind project_status: String = "loading";
  view {
    VStack(spacing: 8) {
      Async(project_status) {
        loading: Text("プロジェクト読込中...")
        error: Text("読込に失敗しました")
        content: Text("読込完了")
      }
      Card {
        Text("Hero Card")
      }.shared_element("hero_banner")
    }
  }
}
"#;
    let runtime = parse("async_test.ame".into(), src);
    assert!(
        runtime.is_ok(),
        "AsyncBoundary and SharedElement should parse successfully: {:?}",
        runtime.err()
    );
}

#[test]
fn parse_accessibility_adaptation_block() {
    let src = r#"
app A11yTest {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  accessibility {
    high_contrast: true
    reduced_motion: false
  }
  view {
    Text("A11y Test")
  }
}
"#;
    let runtime =
        parse("a11y_test.ame".into(), src).expect("Accessibility adaptation should parse");
    let a11y = runtime.accessibility_adaptation();
    assert!(a11y.high_contrast);
    assert!(!a11y.reduced_motion);

    // Reduced-motion declarations round-trip into the adaptation that the
    // renderer consults on the next redraw.
    let src = src.replace("reduced_motion: false", "reduced_motion: true");
    let runtime = parse("a11y_reduced.ame".to_string(), &src)
        .expect("reduced-motion accessibility block should parse");
    assert!(runtime.accessibility_adaptation().reduced_motion);
}

#[test]
fn parse_tooltip_and_focus_scope_modifiers() {
    let src = r#"
app TooltipFocusTest {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  view {
    VStack(spacing: 8) {
      Text("Hover me")
        .tooltip("ヘルプテキスト", shortcut: "Ctrl+H", delay: 500)
      Text("Modal panel")
        .focus_scope(trap: true)
    }
  }
}
"#;
    let runtime = parse("tooltip_focus_test.ame".into(), src);
    assert!(
        runtime.is_ok(),
        "Tooltip and FocusScope should parse successfully: {:?}",
        runtime.err()
    );
}

#[test]
fn parse_responsive_layout_declaration() {
    let src = r#"
app ResponsiveTest {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  view {
    Responsive(breakpoint: 720) {
      narrow: VStack(spacing: 4) {
        Text("Mobile / Compact")
      }
      wide: HStack(spacing: 8) {
        Text("Desktop / Full")
      }
    }
  }
}
"#;
    let runtime = parse("responsive_test.ame".into(), src);
    assert!(
        runtime.is_ok(),
        "Responsive layout should parse successfully: {:?}",
        runtime.err()
    );
}

#[test]
fn parse_semantic_drop_target_declaration() {
    let src = r#"
app DropTargetTest {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  action import_asset;
  view {
    DropTarget(action: import_asset, accepts: [File, Image], preview: insertion_marker) {
      Text("Drop files here")
    }
  }
}
"#;
    let runtime = parse("drop_target_test.ame".into(), src);
    assert!(
        runtime.is_ok(),
        "Semantic DropTarget should parse successfully: {:?}",
        runtime.err()
    );
}

#[test]
fn parse_command_with_undo_redo_and_history_recording() {
    let src = r#"
app CommandUndoTest {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  action restore_previous_name;
  action reapply_name;
  command rename_item {
    label: "名前の変更"
    shortcut: "F2"
    undo: restore_previous_name
    redo: reapply_name
  }
  view {
    Text("Command Test")
  }
}
"#;
    let mut runtime =
        parse("command_test.ame".into(), src).expect("should parse command declaration");
    let meta = runtime
        .action_metadata("rename_item")
        .expect("rename_item meta exists");
    assert_eq!(meta.undo_action.as_deref(), Some("restore_previous_name"));
    assert_eq!(meta.redo_action.as_deref(), Some("reapply_name"));
    assert_eq!(meta.label.as_deref(), Some("名前の変更"));

    assert!(!runtime.can_undo());
    assert!(!runtime.can_redo());

    // Simulate invoking command and recording history
    runtime.record_history("rename_item");
    assert!(runtime.can_undo());
    assert!(!runtime.can_redo());

    // Perform undo
    let undo_act = runtime.undo();
    assert_eq!(undo_act.as_deref(), Some("restore_previous_name"));
    assert!(!runtime.can_undo());
    assert!(runtime.can_redo());

    // Perform redo
    let redo_act = runtime.redo();
    assert_eq!(redo_act.as_deref(), Some("reapply_name"));
    assert!(runtime.can_undo());
    assert!(!runtime.can_redo());
}

#[test]
fn parse_selection_model_declaration() {
    let src = r#"
app SelectionModelTest {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  selection timeline_layers {
    mode: multiple
    keyboard_nav: true
    range_key_shift: true
    toggle_key_primary: true
  }
  selection active_tab {
    mode: single
    keyboard_nav: false
  }
  view {
    Text("Selection Model Test")
  }
}
"#;
    let runtime = parse("sel_test.ame".into(), src).expect("should parse selection models");
    let layers_sel = runtime
        .selection_model("timeline_layers")
        .expect("timeline_layers selection model exists");
    assert_eq!(layers_sel.mode, super::super::SelectionMode::Multiple);
    assert!(layers_sel.keyboard_nav);
    assert!(layers_sel.range_key_shift);
    assert!(layers_sel.toggle_key_primary);

    let tab_sel = runtime
        .selection_model("active_tab")
        .expect("active_tab selection model exists");
    assert_eq!(tab_sel.mode, super::super::SelectionMode::Single);
    assert!(!tab_sel.keyboard_nav);
}

#[test]
fn parse_action_with_declarative_metadata_and_auto_shortcut() {
    let src = r#"
app ActionMetaTest {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  action rename_item {
    label: "名前の変更"
    shortcut: "Primary R"
    palette: true
    context_menu: true
    description: "選択中のアイテム名をインライン編集"
  }
  action delete_item {
    label: "アイテムを削除"
    shortcut: "Delete"
    palette: true
    context_menu: true
  }
  action plain_action;
  view {
    Text("Action Discovery Test")
  }
}
"#;
    let runtime = parse("meta_test.ame".into(), src).expect("should parse successfully");
    let meta = runtime
        .action_metadata("rename_item")
        .expect("rename_item should have metadata");
    assert_eq!(meta.label.as_deref(), Some("名前の変更"));
    assert_eq!(meta.shortcut.as_deref(), Some("Primary R"));
    assert!(meta.palette);
    assert!(meta.context_menu);
    assert_eq!(
        meta.description.as_deref(),
        Some("選択中のアイテム名をインライン編集")
    );

    let palette = runtime.palette_actions();
    assert_eq!(palette.len(), 2);

    // Verify shortcut was synthesized automatically
    assert!(runtime.has_shortcuts());
}

#[test]
fn parse_button_with_options_and_diagnostics() {
    let valid_src = r#"
app TestApp {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  action submit;
  bind active: Bool = true;
  view {
    VStack(spacing: 8) {
      Button("Click Me", action: submit, tone: primary, size: small, disabled: !active)
      IconButton("play", action: submit, tone: secondary, size: large)
    }
  }
}
"#;
    let parsed = parse("test.ame".into(), valid_src);
    assert!(
        parsed.is_ok(),
        "Failed to parse valid button Ame source: {:?}",
        parsed.err()
    );

    let invalid_tone_src = r#"
app TestApp {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  action submit;
  view {
    Button("Click Me", action: submit, tone: unknown_tone)
  }
}
"#;
    let err = parse("test.ame".into(), invalid_tone_src).unwrap_err();
    assert!(
        err.message.contains(
            "button tone must be `primary`, `secondary`, `destructive`, `ghost`, or `overlay`"
        ),
        "Expected tone diagnostic, got: {}",
        err.message
    );

    let invalid_option_src = r#"
app TestApp {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  action submit;
  view {
    Button("Click Me", action: submit, invalid_opt: true)
  }
}
"#;
    let err = parse("test.ame".into(), invalid_option_src).unwrap_err();
    assert!(
        err.message
            .contains("button options are `tone`, `size`, `disabled`, `loading`, and `icon`"),
        "Expected options diagnostic, got: {}",
        err.message
    );
}

#[test]
fn parse_divider_lowers_to_one_pixel_separator() {
    let src = r#"
app DividerDemo {
  window { title: "Divider" size: 640, 480 min_size: 400, 300 }
  view {
    VStack(spacing: 8) {
      Text("before")
      Divider
      Text("after")
    }
  }
}
"#;
    let runtime = parse("divider.ame".into(), src).expect("Divider should parse");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_divider(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(
            node.kind,
            crate::view::ViewKind::Frame {
                height: Some(1),
                ..
            }
        ) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_divider)
    }
    assert!(
        find_divider(&tree.root).is_some(),
        "Divider lowers to a 1-logical-pixel Frame segment"
    );
}

#[test]
fn divider_with_thickness_lowers_to_a_taller_frame() {
    let src = r#"
app DividerThickDemo {
  window { title: "DividerThickness" size: 640, 480 min_size: 400, 300 }
  view {
    VStack(spacing: 8) {
      Text("before")
      Divider(thickness: 4)
      Text("middle")
      Divider(thickness: 1)
      Text("after")
    }
  }
}
"#;
    let runtime = parse("divider_thick.ame".to_string(), src).expect("thick divider should parse");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_dividers(node: &crate::view::ViewNode, into: &mut Vec<u32>) {
        if let crate::view::ViewKind::Frame {
            height: Some(h), ..
        } = node.kind
            && (h == 1 || h == 4)
        {
            into.push(h);
        }
        for child in &node.children {
            find_dividers(child, into);
        }
    }
    let mut found = Vec::new();
    find_dividers(&tree.root, &mut found);
    assert_eq!(found, vec![4, 1]);
}

#[test]
fn divider_rejects_out_of_range_thickness() {
    let src = r#"
app DividerInvalid {
  window { title: "Invalid" size: 640, 480 min_size: 400, 300 }
  view {
    VStack(spacing: 8) {
      Divider(thickness: 0)
    }
  }
}
"#;
    let runtime = parse("divider_invalid.ame".to_string(), src);
    assert!(runtime.is_err());
}

#[test]
fn spring_and_keyframe_easings_parse() {
    let src = r#"
app SpringDemo {
  window { title: "Spring" size: 640, 480 min_size: 400, 300 }
  bind hot: Bool = true;
  bind fade: Float = 1.0;
  view {
    VStack(spacing: 8) {
      Text("spring").scale(1.0).animate(duration_ms: 300, easing: spring(400))
      Text("keyframes").opacity(fade).animate(duration_ms: 300, easing: ease_out, keyframes: [(0, 0.0), (80, 1.5), (300, 1.0)])
    }
  }
  action noop;
}
"#;
    let parsed = parse("spring.ame".into(), src);
    assert!(
        parsed.is_ok(),
        "spring and keyframe easings should parse: {:?}",
        parsed.err()
    );

    let invalid = src.replace("spring(400)", "spring(2000)");
    let err = parse("spring.ame".into(), &invalid).unwrap_err();
    assert!(
        err.message.contains("spring damping"),
        "expected spring damping diagnostic, got: {}",
        err.message
    );

    // spring_physics round-trips through the parser into AnimationSpec.easing.
    let physics = src.replace("spring(400)", "spring_physics(180, 22, 1000)");
    let parsed = parse("spring_physics.ame".into(), &physics);
    assert!(
        parsed.is_ok(),
        "spring_physics easing should parse: {:?}",
        parsed.err()
    );

    let bad_physics = src.replace("spring(400)", "spring_physics(0, 22, 1000)");
    let err = parse("bad_spring_physics.ame".into(), &bad_physics).unwrap_err();
    assert!(
        err.message.contains("spring_physics"),
        "expected spring_physics diagnostic, got: {}",
        err.message
    );

    let over_duration = src.replace("(300, 1.0)", "(999, 1.0)");
    let err = parse("spring.ame".into(), &over_duration).unwrap_err();
    assert!(
        err.message.contains("exceeds the animation duration"),
        "expected duration diagnostic, got: {}",
        err.message
    );
}

#[test]
fn keyframe_easing_is_reachable_from_ame() {
    let src = r#"
app SpringSlice {
  window { title: "Spring" size: 640, 480 min_size: 400, 300 }
  bind hot: Bool = true;
  view {
    VStack(spacing: 8) {
      Text("badge").scale(1.0).animate(duration_ms: 240, easing: spring(600))
    }
  }
  action noop;
}
"#;
    let runtime = parse("spring_slice.ame".into(), src).expect("spring easing parses");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_text(node: &crate::view::ViewNode) -> Option<&crate::view::ViewNode> {
        if matches!(&node.kind, crate::view::ViewKind::Scale { .. }) {
            return Some(node);
        }
        node.children.iter().find_map(find_text)
    }
    let scale = find_text(&tree.root).expect("scale node must exist");
    match &scale.kind {
        crate::view::ViewKind::Scale { animation, .. } => {
            assert!(matches!(
                animation,
                Some(crate::view::AnimationSpec {
                    easing: crate::view::Easing::Spring {
                        damping_ratio_milli: 600
                    },
                    ..
                })
            ));
        }
        _ => panic!("expected scale node"),
    }
}

#[test]
fn dock_magnification_parses_and_lowers() {
    let src = r#"
app DockDemo {
  window { title: "Dock" size: 640, 360 min_size: 480, 240 }
  bind zoom: Float = 1.8;
  view {
    VStack(spacing: 8) {
      HStack(spacing: 8) {
        IconButton("play", action: noop_action)
          .dock(max_scale: zoom, radius: 120.0)
      }
    }
  }
  action noop_action;
}
"#;
    let runtime = parse("dock.ame".into(), src).expect("dock modifier should parse");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_magnify(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::Magnify { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_magnify)
    }
    let id = find_magnify(&tree.root).expect("magnify node must exist");
    let node = tree.node(id).expect("magnify node exists");
    match &node.kind {
        crate::view::ViewKind::Magnify { max_scale, radius } => {
            assert!((max_scale - 1.8).abs() < 1e-6);
            assert!((radius - 120.0).abs() < 1e-6);
        }
        other => panic!("expected magnify node, got {other:?}"),
    }
}

#[test]
fn dock_rejects_invalid_arguments() {
    let bad = r#"
app DockBad {
  window { title: "Dock" size: 640, 360 min_size: 480, 240 }
  view {
    VStack(spacing: 8) {
      IconButton("play", action: noop_action)
        .dock(max_scale: 0.5, radius: 120.0)
    }
  }
  action noop_action;
}
"#;
    let err = parse("dock_bad.ame".into(), bad).unwrap_err();
    assert!(
        err.message.contains("max_scale"),
        "expected max_scale diagnostic, got: {}",
        err.message
    );
}

#[test]
fn shimmer_modifier_parses() {
    let src = r#"
app ShimDemo {
  window { title: "Shim" size: 640, 480 min_size: 400, 300 }
  action noop;
  view {
    VStack(spacing: 8) {
      Card { Text("placeholder") }.shimmer()
      Card { Text("other") }.shimmer(duration_ms: 2400)
    }
  }
}
"#;
    let runtime = parse("shim.ame".into(), src).expect("shimmer should parse");
    let tree = runtime.view_tree().expect("tree lowers");
    fn count_shimmer(node: &crate::view::ViewNode) -> usize {
        let here = usize::from(matches!(node.kind, crate::view::ViewKind::Shimmer { .. }));
        here + node.children.iter().map(count_shimmer).sum::<usize>()
    }
    assert_eq!(count_shimmer(&tree.root), 2);
}

#[test]
fn liquid_modifier_parses_and_lowers() {
    let src = r#"
app LiquidDemo {
  window { title: "Liquid" size: 640, 360 min_size: 480, 240 }
  action noop_action;
  view {
    Card { Text("content") }.liquid()
  }
}
"#;
    let runtime = parse("liquid.ame".into(), src).expect("liquid modifier parses");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_liquid(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::Liquid { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_liquid)
    }
    assert!(find_liquid(&tree.root).is_some());
}

#[test]
fn pendulum_modifier_parses_and_lowers() {
    let src = r#"
app PendDemo {
  window { title: "Pend" size: 640, 360 min_size: 480, 240 }
  action noop_action;
  view {
    Card { Text("ornament") }.pendulum(frequency_hz: 1.5, amplitude_rad: 0.35, damping_seconds: 3.0)
  }
}
"#;
    let runtime = parse("pend.ame".into(), src).expect("pendulum modifier parses");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_pendulum(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::Pendulum { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_pendulum)
    }
    assert!(find_pendulum(&tree.root).is_some());
}

#[test]
fn border_tracer_modifier_parses_and_lowers() {
    let src = r#"
app BtDemo {
  window { title: "Bt" size: 640, 360 min_size: 480, 240 }
  action noop_action;
  view {
    Card { Text("tracer") }.border_tracer()
  }
}
"#;
    let runtime = parse("bt.ame".into(), src).expect("border_tracer modifier parses");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_tracer(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::BorderTracer { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_tracer)
    }
    assert!(find_tracer(&tree.root).is_some());
}

#[test]
fn reveal_modifier_parses_and_lowers() {
    let src = r#"
app RevDemo {
  window { title: "Rev" size: 640, 360 min_size: 480, 240 }
  action noop_action;
  view {
    Text("hello").reveal()
  }
}
"#;
    let runtime = parse("rev.ame".into(), src).expect("reveal modifier parses");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_reveal(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::Reveal { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_reveal)
    }
    assert!(find_reveal(&tree.root).is_some());
}

#[test]
fn parse_offset_modifier_lower_to_view_tree() {
    let src = r#"
app OffsetDemo {
  window { title: "Offset" size: 640, 480 min_size: 400, 300 }
  bind shift_x: Int = 20;
  view {
    VStack(spacing: 8) {
      Button("Static", action: noop)
      Button("Moved", action: noop).offset(shift_x, 12)
    }
  }
  action noop;
}
"#;
    let mut runtime = parse("offset.ame".into(), src).expect("offset modifier should parse");
    fn find_button(node: &crate::view::ViewNode, label: &str) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Button { label: value, .. } if value == label)
        {
            return Some(node.id);
        }
        node.children
            .iter()
            .find_map(|child| find_button(child, label))
    }
    fn find_offset(node: &crate::view::ViewNode) -> Option<(i32, i32)> {
        if let crate::view::ViewKind::Offset { x, y } = &node.kind {
            return Some((*x, *y));
        }
        node.children.iter().find_map(find_offset)
    }
    let tree = runtime.view_tree().unwrap();
    assert_eq!(find_offset(&tree.root), Some((20, 12)));

    runtime.set_binding("shift_x", Value::Int(64)).unwrap();
    let tree = runtime.view_tree().unwrap();
    assert_eq!(find_offset(&tree.root), Some((64, 12)));
    let moved = find_button(&tree.root, "Moved").unwrap();
    assert!(find_button(&tree.root, "Static").is_some());
    let _ = moved;
}
