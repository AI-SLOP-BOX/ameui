use super::*;

#[test]
fn localized_settings_example_uses_the_extracted_translation_parser() {
    fn contains_text(node: &crate::view::ViewNode, expected: &str) -> bool {
        let matches = match &node.kind {
            crate::view::ViewKind::Text(text)
            | crate::view::ViewKind::SelectableText(text)
            | crate::view::ViewKind::Title(text)
            | crate::view::ViewKind::Caption(text) => text == expected,
            _ => false,
        };
        matches
            || node
                .children
                .iter()
                .any(|child| contains_text(child, expected))
    }

    let mut runtime = parse(
        "localized_settings.ame".to_owned(),
        include_str!("../../../examples/localized_settings.ame"),
    )
    .expect("localized example parses");
    let english = runtime.view_tree().expect("English tree builds");
    assert!(contains_text(&english.root, "Language settings"));

    runtime
        .set_binding("locale", Value::String("ja".to_owned()))
        .expect("locale binding updates");
    let japanese = runtime.view_tree().expect("Japanese tree builds");
    assert!(contains_text(&japanese.root, "言語設定"));
}

#[test]
fn language_close_handler_can_veto_and_confirm_exit() {
    let src = r#"
app CloseFlow {
  window { title: "Close flow" size: 640, 480 min_size: 320, 240 }
  on_close: request_close;
  state has_unsaved_changes: Bool = true;
  state show_close_dialog: Bool = false;
  action request_close {
    show_close_dialog = has_unsaved_changes;
    exit_requested = !has_unsaved_changes;
  }
  action discard_changes {
    show_close_dialog = false;
    exit_requested = true;
  }
  action cancel_close {
    show_close_dialog = false;
    exit_requested = false;
  }
  view { Text("Close flow") }
}
"#;
    let mut runtime = parse("close_flow.ame".into(), src).expect("close flow parses");

    crate::app::App::on_event(&mut runtime, &crate::event::AmeEvent::CloseRequested);
    assert!(!crate::app::App::on_close_requested(&mut runtime));
    assert!(!crate::app::App::exit_requested(&runtime));
    assert_eq!(runtime.state("show_close_dialog"), Some(&Value::Bool(true)));

    runtime
        .invoke_action("cancel_close")
        .expect("cancel action runs");
    assert!(!crate::app::App::exit_requested(&runtime));

    runtime
        .invoke_action("discard_changes")
        .expect("discard action runs");
    assert!(crate::app::App::exit_requested(&runtime));
}

#[test]
fn language_close_handler_closes_immediately_when_no_changes_need_confirmation() {
    let src = r#"
app CleanClose {
  window { title: "Clean close" size: 640, 480 min_size: 320, 240 }
  on_close: request_close;
  state has_unsaved_changes: Bool = false;
  action request_close { exit_requested = !has_unsaved_changes; }
  view { Text("Clean close") }
}
"#;
    let mut runtime = parse("clean_close.ame".into(), src).expect("close flow parses");
    crate::app::App::on_event(&mut runtime, &crate::event::AmeEvent::CloseRequested);
    assert!(crate::app::App::exit_requested(&runtime));
}

#[test]
fn parse_yureru_style_motion_curves_for_opacity_and_split_panes() {
    let src = r#"
app MotionCurves {
  window { title: "Motion" size: 800, 600 min_size: 400, 300 }
  bind opacity_value: Float = 1.0;
  bind pane_ratio: Float = 0.5;
  bind pane_inset: Int = 220;
  action pane_resized;
  view {
    VStack(spacing: 0) {
      Text("Cubic").opacity(opacity_value).animate(duration_ms: 180, easing: ease_out_cubic)
      SplitPane(Horizontal, pane_ratio, action: pane_resized) {
        Text("Left")
        Text("Right")
      }.animate(duration_ms: 200, easing: ease_out_back)
      Text("Inset")
        .padding_edges(left: pane_inset, top: 0, right: 0, bottom: 0)
        .animate(duration_ms: 240, easing: ease_out_cubic)
      Text("Preset").padding(4).animate(preset: hover)
      Text("Balanced").padding(4).animate(duration_ms: 320, easing: ease_in_out_cubic)
      Text("Panel").padding(4).animate(preset: panel)
      Text("Content").padding(4).animate(preset: content)
      Text("Spring").padding(4).animate(duration_ms: 480, easing: spring(damping: 0.68))
    }
  }
}

"#;
    let runtime = parse("motion_curves.ame".into(), src).expect("motion source parses");
    let tree = runtime.view_tree().expect("motion tree lowers");
    let children = &tree.root.children;
    assert!(matches!(
        children[0].kind,
        ViewKind::Opacity {
            animation: Some(AnimationSpec {
                easing: Easing::EaseOutCubic,
                ..
            }),
            ..
        }
    ));
    assert!(matches!(
        children[1].kind,
        ViewKind::SplitPane {
            animation: Some(AnimationSpec {
                easing: Easing::EaseOutBack,
                ..
            }),
            ..
        }
    ));
    assert!(matches!(
        children[2].kind,
        ViewKind::Padding {
            insets: EdgeInsets {
                left: 220,
                right: 0,
                top: 0,
                bottom: 0
            },
            animation: Some(AnimationSpec {
                easing: Easing::EaseOutCubic,
                ..
            }),
        }
    ));
    assert!(matches!(
        children[3].kind,
        ViewKind::Padding {
            animation: Some(AnimationSpec {
                duration_ms: 180,
                easing: Easing::EaseOutCubic,
            }),
            ..
        }
    ));
    assert!(matches!(
        children[4].kind,
        ViewKind::Padding {
            animation: Some(AnimationSpec {
                duration_ms: 320,
                easing: Easing::EaseInOutCubic,
            }),
            ..
        }
    ));
    assert!(matches!(
        children[5].kind,
        ViewKind::Padding {
            animation: Some(AnimationSpec {
                duration_ms: 240,
                easing: Easing::EaseOutCubic,
            }),
            ..
        }
    ));
    assert!(matches!(
        children[6].kind,
        ViewKind::Padding {
            animation: Some(AnimationSpec {
                duration_ms: 140,
                easing: Easing::EaseOut,
            }),
            ..
        }
    ));
    assert!(matches!(
        children[7].kind,
        ViewKind::Padding {
            animation: Some(AnimationSpec {
                duration_ms: 480,
                easing: Easing::Spring {
                    damping_ratio_milli: 680,
                },
            }),
            ..
        }
    ));
    let invalid_spring = src.replace("spring(damping: 0.68)", "spring(damping: 2.1)");
    assert!(
        parse("invalid_spring.ame".into(), &invalid_spring)
            .unwrap_err()
            .message
            .contains("between 0.1 and 2.0")
    );
}

#[test]
fn sync_scroll_lowers_named_scroll_views_and_rejects_unknown_modes() {
    let src = r#"
app SynchronizedScroll {
  window { title: "Sync" size: 800, 600 min_size: 400, 300 }
  view {
    SyncScroll([header, body], mode: proportional) {
      HStack(spacing: 0) {
        ScrollView(100, id: header) { Text("Header") }
        HorizontalScrollView(200, id: body) { Text("Body") }
      }
    }
  }
}
"#;
    let runtime = parse("sync_scroll.ame".into(), src).expect("sync scroll parses");
    let tree = runtime.view_tree().expect("sync scroll lowers");
    assert!(matches!(
        tree.root.kind,
        ViewKind::SyncScroll {
            proportional: true,
            ..
        }
    ));
    let mut pending = vec![&tree.root];
    let mut found_header = false;
    let mut found_body = false;
    while let Some(node) = pending.pop() {
        found_header |= matches!(
            &node.kind,
            ViewKind::ScrollView { id: Some(id), .. } if id == "header"
        );
        found_body |= matches!(
            &node.kind,
            ViewKind::HorizontalScrollView { id: Some(id), .. } if id == "body"
        );
        pending.extend(&node.children);
    }
    assert!(found_header, "named ScrollView ID must survive lowering");
    assert!(
        found_body,
        "named HorizontalScrollView ID must survive lowering"
    );

    let invalid_mode = src.replace("mode: proportional", "mode: nearest");
    assert!(parse("invalid_sync_scroll.ame".into(), &invalid_mode).is_err());
}

#[test]
fn parse_hover_action_modifier_and_lower_declared_actions() {
    let src = r#"
app HoverActions {
  window { title: "Hover" size: 640, 480 min_size: 320, 240 }
  action reveal;
  action conceal;
  view { Text("Toolbar").on_hover(enter: reveal, exit: conceal, exit_delay_ms: 420) }
}
"#;
    let runtime = parse("hover_actions.ame".into(), src).expect("source parses");
    let tree = runtime.view_tree().expect("hover actions lower");
    assert_eq!(
        tree.root.kind,
        ViewKind::HoverAction {
            enter_action_id: Some("reveal".into()),
            exit_action_id: Some("conceal".into()),
            exit_delay_ms: 420,
            hover_group_id: None,
        }
    );
    assert_eq!(tree.root.children.len(), 1);
}

#[test]
fn parse_focus_action_modifier_and_lower_declared_actions() {
    let src = r#"
app FocusActions {
  window { title: "Focus" size: 640, 480 min_size: 320, 240 }
  action reveal;
  action conceal;
  view { Button("Open", action: reveal).on_focus(enter: reveal, exit: conceal) }
}
"#;
    let runtime = parse("focus_actions.ame".into(), src).expect("source parses");
    let tree = runtime.view_tree().expect("focus actions lower");
    assert_eq!(
        tree.root.kind,
        ViewKind::FocusAction {
            enter_action_id: Some("reveal".into()),
            exit_action_id: Some("conceal".into())
        }
    );
    assert_eq!(tree.root.children.len(), 1);
}

#[test]
fn animated_padding_tracks_binding_changes_in_the_shared_view_tree() {
    let src = r#"
app AnimatedSpacing {
  window { title: "Spacing" size: 800, 600 min_size: 400, 300 }
  bind sidebar_inset: Int = 220;
  view {
    Text("Content")
      .padding_edges(left: sidebar_inset, top: 12, right: 0, bottom: 12)
      .animate(duration_ms: 240, easing: ease_out_cubic)
  }
}
"#;
    let mut runtime = parse("animated_spacing.ame".into(), src).expect("source parses");
    let initial = runtime.view_tree().expect("initial tree lowers");
    assert!(matches!(
        initial.root.kind,
        ViewKind::Padding {
            insets: EdgeInsets {
                left: 220,
                right: 0,
                top: 12,
                bottom: 12
            },
            animation: Some(AnimationSpec {
                easing: Easing::EaseOutCubic,
                ..
            }),
        }
    ));
    runtime
        .set_binding("sidebar_inset", Value::Int(24))
        .expect("binding updates");
    let updated = runtime.view_tree().expect("updated tree lowers");
    assert!(matches!(
        updated.root.kind,
        ViewKind::Padding {
            insets: EdgeInsets {
                left: 24,
                right: 0,
                ..
            },
            animation: Some(_),
        }
    ));
}

#[test]
fn animated_positioned_tracks_signed_binding_offsets() {
    let src = r#"
app AnimatedPanel {
  window { title: "Panel" size: 800, 600 min_size: 400, 300 }
  bind panel_offset: Int = -240;
  bind panel_width: Int = 280;
  bind panel_height: Int = 500;
  view {
    ZStack {
      Text("Base")
      Positioned(left: panel_offset, top: 0, width: panel_width, height: panel_height) {
        Text("Panel")
      }.animate(duration_ms: 240, easing: ease_out_cubic)
    }
  }
}
"#;
    let mut runtime = parse("animated_position.ame".into(), src).expect("source parses");
    let initial = runtime.view_tree().expect("initial tree lowers");
    assert!(matches!(
        initial.root.children[1].kind,
        ViewKind::Positioned {
            left: Some(-240),
            width: Some(280),
            height: Some(500),
            animation: Some(AnimationSpec {
                easing: Easing::EaseOutCubic,
                ..
            }),
            ..
        }
    ));
    runtime
        .set_binding("panel_offset", Value::Int(0))
        .expect("binding updates");
    let updated = runtime.view_tree().expect("updated tree lowers");
    assert!(matches!(
        updated.root.children[1].kind,
        ViewKind::Positioned {
            left: Some(0),
            animation: Some(_),
            ..
        }
    ));
}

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
    assert!(
        runtime.view_tree().is_err(),
        "an applied LiquidShape preset must fail until its renderer exists"
    );
    assert_eq!(runtime.shortcut_conflict().strategy, "last_wins");
    assert!(runtime.shortcut_conflict().log_conflicts);
    assert_eq!(runtime.materials().len(), 2);
    let liquid = runtime.material("LiquidStyle").unwrap();
    assert_eq!(liquid.kind, super::super::MaterialKind::LiquidShape);
    assert_eq!(liquid.elevation, 12.0);

    let border = runtime.material("CyberBorder").unwrap();
    assert_eq!(border.kind, super::super::MaterialKind::GradientBorder);
    assert_eq!(border.border_width, 2.0);
}

#[test]
fn parse_managed_overlay_empty_state_and_window_snap() {
    let src = r##"
app StudioWorkflow {
  window { title: "Studio" size: 800, 600 min_size: 400, 300 }
  theme dark;
  state confirm_dialog: Bool = false;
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
fn parse_declarative_material_system() {
    let src = r#"
app MaterialShowcase {
  window { title: "Liquid Studio" size: 800, 600 min_size: 400, 300 }
  theme dark;
  material GlassCard {
    kind: liquid_glass
    specular_border: 1
    iridescence: 15
  }
  material NeonGlow {
    kind: bloom
    intensity: 100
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

      Button("Neon Action", action: submit)
        .material(NeonGlow)
    }
  }
  action submit;
}
"#;
    let runtime =
        parse("material_test.ame".into(), src).expect("Material declarations should parse");
    assert!(
        runtime.view_tree().is_ok(),
        "supported Bloom can be rendered while unused presets remain inert"
    );
    let glass = runtime
        .material("GlassCard")
        .expect("GlassCard material should exist");
    assert_eq!(glass.kind, super::super::MaterialKind::LiquidGlass);
    assert_eq!(glass.blur, 0.0);
    assert_eq!(glass.refraction, 0.0);
    assert_eq!(glass.specular_border, 1.0);

    let neon = runtime
        .material("NeonGlow")
        .expect("NeonGlow material should exist");
    assert_eq!(neon.kind, super::super::MaterialKind::Bloom);
    assert_eq!(neon.intensity, 1.0);
    assert_eq!(neon.radius, 12.0);

    let soft = runtime
        .material("SoftButton")
        .expect("SoftButton material should exist");
    assert_eq!(soft.kind, super::super::MaterialKind::Neumorphic);
    assert_eq!(soft.elevation, 4.0);
    assert_eq!(soft.light_angle, 135.0);
}

#[test]
fn parser_rejects_material_effects_that_native_rendering_drops() {
    for effect in [
        "blur: 24",
        "refraction: 35",
        "grain_density: 80",
        "kind: grain",
        "kind: unregistered_shader",
    ] {
        let source = format!(
            "app MaterialEffect {{\n  window {{ title: \"Effect\" size: 640, 480 min_size: 320, 240 }}\n  material M {{\n    {effect}\n  }}\n  view {{ Text(\"sample\").material(M) }}\n}}"
        );
        let result = parse("unsupported_material.ame".into(), &source);
        let Err(error) = result else {
            panic!("unsupported rendering properties should fail compilation");
        };
        assert!(
            error.message.contains(effect.split(':').next().unwrap())
                && error.message.contains("native renderer"),
            "unexpected diagnostic for {effect}: {}",
            error.message
        );
        assert_eq!(error.line, 4, "diagnostic should point to {effect}");
        assert_eq!(error.column, 5, "diagnostic should point to {effect}");
    }
}

#[test]
fn unsupported_material_presets_fail_only_when_applied_to_a_view() {
    for (kind, options, supported) in [
        ("mesh_gradient", "", true),
        ("bloom", "", true),
        ("neumorphic", "elevation: 4", true),
        ("neumorphic", "", false),
        ("liquid_shape", "", false),
    ] {
        let source = format!(
            "app MaterialPreset {{\n  window {{ title: \"Effect\" size: 640, 480 min_size: 320, 240 }}\n  material M {{\n    kind: {kind}\n    {options}\n  }}\n  view {{ Text(\"sample\").material(M) }}\n}}"
        );
        let runtime = parse("unsupported_material_preset.ame".into(), &source)
            .expect("a named material definition can be parsed before use");
        let tree = runtime.view_tree();
        if supported {
            tree.expect("implemented material effect should lower to a view tree");
        } else {
            let error = tree.expect_err("unsupported effects must fail before rendering");
            assert!(error.message.contains("material kind or effect"), "{error}");
        }
    }
}

#[test]
fn parse_async_boundary() {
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
      }
    }
  }
}
"#;
    let runtime = parse("async_test.ame".into(), src);
    assert!(
        runtime.is_ok(),
        "AsyncBoundary should compile successfully: {:?}",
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
  bind panel_width: Int = 520;
  theme dark;
  view {
    Responsive(breakpoint: 720, width_binding: panel_width) {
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
fn parse_text_baseline_alignment_in_block_and_modifier_forms() {
    let src = r#"
app BaselineAlignment {
  window { title: "Baseline" size: 640, 360 min_size: 320, 200 }
  view {
    HStack(spacing: 8) {
      Text("Body").align(baseline)
      Align(baseline) { Text("Title").font_size(28) }
    }
  }
}
"#;
    parse("baseline_alignment.ame".into(), src).expect("baseline alignment forms should parse");
}

#[test]
fn parse_ignore_pointer_binding_modifier() {
    let src = r#"
app IgnorePointerTest {
  window { title: "Ignore pointer" size: 640, 360 min_size: 320, 200 }
  bind controls_hidden: Bool = true;
  action controls_clicked;
  view { Button("Fading controls", action: controls_clicked).ignore_pointer(controls_hidden) }
}
"#;
    parse("ignore_pointer.ame".into(), src)
        .expect("IgnorePointer Bool binding modifier should parse");
}

#[test]
fn parse_animated_visibility_modifier() {
    let src = r#"
app AnimatedVisibilityTest {
  window { title: "Visibility" size: 640, 360 min_size: 320, 200 }
  bind controls_visible: Bool = false;
  action controls_clicked;
  view {
    Button("Controls", action: controls_clicked)
      .animated_visibility(visible: controls_visible, duration_ms: 240, easing: ease_out_cubic, slide_y: 12)
  }
}
"#;
    let mut runtime = parse("animated_visibility.ame".into(), src)
        .expect("AnimatedVisibility should parse with a Bool binding and motion curve");
    let hidden = runtime.view_tree().expect("hidden tree lowers");
    assert!(matches!(
        hidden.root.kind,
        ViewKind::IgnorePointer { ignoring: true }
    ));
    assert!(matches!(
        hidden.root.children[0].kind,
        ViewKind::Offset {
            x: 0,
            y: 12,
            animation: Some(AnimationSpec {
                duration_ms: 240,
                ..
            }),
            ..
        }
    ));
    assert!(matches!(
        hidden.root.children[0].children[0].kind,
        ViewKind::Opacity {
            opacity: 0.0,
            animation: Some(AnimationSpec {
                easing: Easing::EaseOutCubic,
                ..
            }),
            ..
        }
    ));

    runtime
        .set_binding("controls_visible", Value::Bool(true))
        .expect("visibility binding updates");
    let visible = runtime.view_tree().expect("visible tree lowers");
    assert!(matches!(
        visible.root.kind,
        ViewKind::IgnorePointer { ignoring: false }
    ));
    assert!(matches!(
        visible.root.children[0].kind,
        ViewKind::Offset {
            x: 0,
            y: 0,
            animation: Some(_),
            ..
        }
    ));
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
  bind name: String = "before";
  action restore_previous_name { name = "before"; }
  action reapply_name { name = "after"; }
  command rename_item {
    label: "名前の変更"
    shortcut: "F2"
    undo: restore_previous_name
    redo: reapply_name
    name = "after";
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

    // A successful state-changing command records its own history entry.
    runtime.invoke_action("rename_item").unwrap();
    assert_eq!(
        runtime.state("name"),
        Some(&super::super::Value::String("after".into()))
    );
    assert!(runtime.can_undo());
    assert!(!runtime.can_redo());

    // Undo and redo return declared actions for the host/runtime to invoke.
    let undo_act = runtime.undo();
    assert_eq!(undo_act.as_deref(), Some("restore_previous_name"));
    runtime.invoke_action(undo_act.as_deref().unwrap()).unwrap();
    assert_eq!(
        runtime.state("name"),
        Some(&super::super::Value::String("before".into()))
    );
    assert!(!runtime.can_undo());
    assert!(runtime.can_redo());

    // Perform redo
    let redo_act = runtime.redo();
    assert_eq!(redo_act.as_deref(), Some("reapply_name"));
    runtime.invoke_action(redo_act.as_deref().unwrap()).unwrap();
    assert_eq!(
        runtime.state("name"),
        Some(&super::super::Value::String("after".into()))
    );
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
      Button("Click Me", action: submit, tone: primary, size: small, disabled: !active, icon: "search")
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
        err.message.contains(
            "button options are `tone`, `size`, `disabled`, `icon`, `icon_placement`, and `loading`"
        ),
        "Expected options diagnostic, got: {}",
        err.message
    );
}

#[test]
fn parse_conditionals_and_nested_views() {
    let src = r#"
app TestApp {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  bind flag: Bool = true;
  action close;
  view {
    If(flag) {
      VStack(spacing: 8) {
        Text("Hello")
        Spacer
      }
    } else {
      Card { Text("World") }
    }
  }
}
"#;
    let parsed = parse("test.ame".into(), src);
    assert!(
        parsed.is_ok(),
        "Failed to parse conditional Ame source: {:?}",
        parsed.err()
    );
}
