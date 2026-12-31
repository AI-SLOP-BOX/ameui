use super::*;

#[test]
fn local_state_drives_value_slider_and_curve_editor() {
    let source = r#"
app LocalFont {
  window { title: "Local" size: 400, 280 min_size: 260, 200 }
  theme dark
  state font_family: String = "Mono (fallback)"
  action set_font {
    font_family = "Noto Sans CJK JP"
  }
  view {
    VStack(spacing: 8) {
      FontPicker(font_family, action: set_font)
    }
  }
}
"#;
    let mut runtime =
        compile("local_font.ame", source).expect("FontPicker accepts a local action handler");
    runtime.invoke_action("set_font").expect("set_font runs");
    assert_eq!(
        runtime.state("font_family"),
        Some(&Value::String("Noto Sans CJK JP".to_owned())),
    );
}

#[test]
fn aot_static_view_rust_transpiles_wrap_and_aligned_stack() {
    let source = r#"
app AotWrap {
  window { title: "AOT" size: 280, 220 min_size: 200, 120 }
  view {
    VStack(spacing: 8) {
      Wrap(item_spacing: 6, line_spacing: 6) {
        Text("First")
        Text("Second")
      }
      Caption("alignment on a stack")
      VStack(spacing: 4, align_items: start) {
        Text("One")
        Text("Two")
      }
    }
  }
}
"#;
    let runtime = compile("aot_wrap.ame", source).expect("wrap+alignment compile");
    let code = super::emit_static_view_rust(&runtime).expect("emits");
    assert!(code.contains("View::Wrap"), "{code}");
    assert!(code.contains("View::AlignedStack"), "{code}");
    assert!(
        code.contains("ame_ui::view::Caption(\"alignment on a stack\")"),
        "{code}"
    );
    assert!(code.contains("Text(\"First\")"), "{code}");
}

#[test]
fn emit_rust_app_skeleton_produces_compilable_crate_files() {
    let source = r#"
app EmitSmoke {
  window { title: "Emit smoke" size: 280, 200 min_size: 200, 100 }
  view {
    VStack(spacing: 8) {
      Title("Hi")
      Caption("emit smoke")
    }
  }
}
"#;
    let runtime = compile("emit_smoke.ame", source).expect("compiles");
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let out_dir = std::env::temp_dir().join(format!("ame-emit-app-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&out_dir).unwrap();
    crate::lang::emit_rust_app_skeleton(&runtime, &out_dir).expect("skeleton emits");
    let main_rs_path = out_dir.join("src/main.rs");
    let cargo_toml_path = out_dir.join("Cargo.toml");
    assert!(main_rs_path.exists(), "src/main.rs must be written");
    assert!(cargo_toml_path.exists(), "Cargo.toml must be written");
    let main_rs = std::fs::read_to_string(&main_rs_path).unwrap();
    assert!(
        main_rs.contains("pub fn static_view()"),
        "static_view inline: {main_rs}"
    );
    assert!(
        main_rs.contains("pub struct GeneratedApp"),
        "GeneratedApp: {main_rs}"
    );
    assert!(main_rs.contains("fn main()"), "main(): {main_rs}");
    assert!(
        main_rs.contains("ame_ui::app::run_with(create_app)"),
        "run_with call: {main_rs}"
    );
    assert!(
        main_rs.contains("ame_ui::view::Title(\"Hi\")"),
        "specific title: {main_rs}"
    );
    let cargo_toml = std::fs::read_to_string(&cargo_toml_path).unwrap();
    assert!(
        cargo_toml.contains("[package]"),
        "package section: {cargo_toml}"
    );
    assert!(
        cargo_toml.contains("edition = \"2024\""),
        "edition line: {cargo_toml}"
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn constant_if_conditions_fold_away_the_conditional_node() {
    // REQ-204 constant folding: a provably compile-time-constant condition
    // never depends on runtime state, so lowering drops the `If` entirely.
    let source = r#"
app ConstIf {
  window { title: "Const" size: 280, 200 min_size: 200, 160 }
  view {
    VStack(spacing: 8) {
      If(1 + 1 == 2) {
        Title("Always")
      } else {
        Title("Never")
      }
      If(1 + 1 == 3) {
        Text("Nope")
      }
      Text("Done")
    }
  }
}
"#;
    let runtime = compile("const_if.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    fn any_conditional(node: &crate::view::ViewNode) -> bool {
        matches!(node.kind, crate::view::ViewKind::Conditional { .. })
            || node.children.iter().any(any_conditional)
    }
    assert!(
        !any_conditional(&tree.root),
        "constant-if branches must not produce Conditional nodes"
    );
    fn has_text(node: &crate::view::ViewNode, target: &str) -> bool {
        matches!(&node.kind, crate::view::ViewKind::Title(text) | crate::view::ViewKind::Text(text) if text == target)
            || node.children.iter().any(|child| has_text(child, target))
    }
    assert!(has_text(&tree.root, "Always"));
    assert!(!has_text(&tree.root, "Never"));
    assert!(!has_text(&tree.root, "Nope"));
    assert!(has_text(&tree.root, "Done"));
}

#[test]
fn runtime_if_conditions_keep_the_conditional_node() {
    // REQ-204: an If whose condition reads state stays a Conditional; the
    // AOT emitter must still reject it for static output.
    let source = r#"
app RuntimeIf {
  window { title: "Runtime" size: 280, 200 min_size: 200, 160 }
  bind count: Int = 1
  view {
    VStack(spacing: 8) {
      If(count > 0) {
        Title("Yes")
      }
    }
  }
}
"#;
    let runtime = compile("runtime_if.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    fn any_conditional(node: &crate::view::ViewNode) -> bool {
        matches!(node.kind, crate::view::ViewKind::Conditional { .. })
            || node.children.iter().any(any_conditional)
    }
    assert!(
        any_conditional(&tree.root),
        "state-dependent If must keep the Conditional node"
    );
}

#[test]
fn emit_bytecode_amec_round_trips_tree_and_header() {
    let source = r#"
app AmecTest {
  window { title: "Amec" size: 280, 240 min_size: 200, 120 }
  theme dark
  view {
    VStack(spacing: 8) {
      Title("Amec")
      Caption("fast-start")
    }
  }
}
"#;
    let runtime = compile("amec_roundtrip.ame", source).expect("compiles");
    let blob = super::emit_bytecode_amec(&runtime).expect("emits");
    assert_eq!(&blob[..4], super::AMEC_MAGIC);
    let decoded = super::decode_bytecode_amec(&blob).expect("decodes");
    assert_eq!(decoded.header.app, "AmecTest");
    assert_eq!(decoded.header.title, "Amec");
    assert_eq!(decoded.header.width, 280.0);
    assert_eq!(decoded.header.theme, "dark");
    fn any_text(node: &crate::view::ViewNode, target: &str) -> bool {
        matches!(
            &node.kind,
            crate::view::ViewKind::Title(text)
                | crate::view::ViewKind::Caption(text)
                | crate::view::ViewKind::Text(text)
                if text == target
        ) || node.children.iter().any(|child| any_text(child, target))
    }
    assert!(any_text(&decoded.tree.root, "Amec"));
    assert!(any_text(&decoded.tree.root, "fast-start"));
}

#[test]
fn decode_bytecode_amec_rejects_wrong_magic() {
    let error = super::decode_bytecode_amec(b"XXXX\x01\x00\x00\x00\x00\x00\x00\x00")
        .expect_err("wrong magic must be rejected");
    assert!(error.message.contains("AMEC"), "{}", error.message);
}

#[test]
fn decode_bytecode_amec_rejects_wrong_version() {
    let mut blob = Vec::new();
    blob.extend_from_slice(super::AMEC_MAGIC);
    blob.extend_from_slice(&99u32.to_le_bytes());
    blob.extend_from_slice(&0u32.to_le_bytes());
    let error = super::decode_bytecode_amec(&blob).expect_err("wrong version must be rejected");
    assert!(error.message.contains("version"), "{}", error.message);
}

fn amec_blob_with_header(header: &serde_json::Value) -> Vec<u8> {
    let header_json = serde_json::to_vec(header).expect("header JSON");
    let mut blob = Vec::new();
    blob.extend_from_slice(super::AMEC_MAGIC);
    blob.extend_from_slice(&super::AMEC_VERSION.to_le_bytes());
    blob.extend_from_slice(&(header_json.len() as u32).to_le_bytes());
    blob.extend_from_slice(&header_json);
    blob.extend_from_slice(b"{}");
    blob
}

#[test]
fn decode_bytecode_amec_rejects_non_string_header_fields_and_bad_theme() {
    let valid = serde_json::json!({
        "app": "App",
        "title": "Title",
        "width": 320.0,
        "height": 240.0,
        "min_width": 200.0,
        "min_height": 120.0,
        "theme": "light"
    });
    let error = super::decode_bytecode_amec(&amec_blob_with_header(&valid))
        .expect_err("malformed tree payload is still rejected");
    assert!(error.message.contains("payload"), "{}", error.message);

    let mut bad_app = valid.clone();
    bad_app["app"] = serde_json::json!(123);
    let error = super::decode_bytecode_amec(&amec_blob_with_header(&bad_app))
        .expect_err("non-string app must be rejected");
    assert!(error.message.contains("`app` must be a JSON string"), "{}", error.message);

    let mut bad_title = valid.clone();
    bad_title["title"] = serde_json::json!(["x"]);
    let error = super::decode_bytecode_amec(&amec_blob_with_header(&bad_title))
        .expect_err("non-string title must be rejected");
    assert!(error.message.contains("`title` must be a JSON string"), "{}", error.message);

    let mut bad_theme = valid;
    bad_theme["theme"] = serde_json::json!("sepia");
    let error = super::decode_bytecode_amec(&amec_blob_with_header(&bad_theme))
        .expect_err("invalid theme must be rejected");
    assert!(error.message.contains("`theme` must be `light` or `dark`"), "{}", error.message);
}

#[test]
fn local_state_drives_tabs_via_a_declared_local_action() {
    // REQ-181: Tabs accepts a local `state` String and a declared local
    // action as a two-way handler, matching Select/FontPicker/CurveEditor/
    // GradientPicker/DragValue instead of demanding a host action.
    let source = r#"
app LocalTabs {
  window { title: "Local" size: 480, 240 min_size: 360, 180 }
  theme dark
  state page: String = "one"
  action page_change {
    page = "two"
  }
  view {
    Card {
      Tabs(page, action: page_change) {
        Tab("one", "One") { Text("first pane") }
        Tab("two", "Two") { Text("second pane") }
      }
    }
  }
}
"#;
    let mut runtime = compile("local_tabs.ame", source)
        .expect("Tabs accepts a declared local action as a two-way handler");
    runtime
        .invoke_action("page_change")
        .expect("page_change runs");
    assert_eq!(
        runtime.state("page"),
        Some(&Value::String("two".to_owned())),
    );
}

#[test]
fn local_state_drives_checkbox_switch_and_rating_via_local_actions() {
    // REQ-181: Bool and Int two-way controls accept local state + local action.
    let source = r#"
app LocalBoolInt {
  window { title: "Local" size: 400, 280 min_size: 260, 200 }
  theme dark
  state enabled: Bool = false
  state switch_flag: Bool = true
  state stars: Int = 1
  action toggle_enabled {
    enabled = !enabled
  }
  action flip_switch {
    switch_flag = !switch_flag
  }
  action rate_more {
    stars = stars + 1
  }
  view {
    VStack(spacing: 8) {
      Checkbox("Enabled", enabled, action: toggle_enabled)
      Switch("Flag", switch_flag, action: flip_switch)
      Rating(stars, max: 5, action: rate_more)
    }
  }
}
"#;
    let mut runtime = compile("local_bool_int.ame", source)
        .expect("Bool/Int two-way controls accept a local state handler and a local action");
    runtime
        .invoke_action("toggle_enabled")
        .expect("toggle runs");
    assert_eq!(runtime.state("enabled"), Some(&Value::Bool(true)));
    runtime.invoke_action("flip_switch").expect("flip runs");
    assert_eq!(runtime.state("switch_flag"), Some(&Value::Bool(false)));
    runtime.invoke_action("rate_more").expect("rate_more runs");
    assert_eq!(runtime.state("stars"), Some(&Value::Int(2)));
}

#[test]
fn local_state_drives_select_via_a_declared_local_action() {
    // REQ-181: Select accepts a local `state` String and a declared local action
    // as its two-way handler, consistent with the rest of the two-way family.
    let source = r#"
app LocalSelect {
  window { title: "Local" size: 520, 240 min_size: 400, 180 }
  theme dark
  state quality: String = "draft"
  action choose {
    quality = "balanced"
  }
  view {
    VStack(spacing: 12) {
      Select(quality, action: choose) {
        Option("draft", "Draft")
        Option("balanced", "Balanced")
        Option("high", "High")
      }
    }
  }
}
"#;
    let mut runtime = compile("local_select.ame", source)
        .expect("Select compiles with a local action as a two-way handler");
    runtime.invoke_action("choose").expect("choose runs");
    assert_eq!(
        runtime.state("quality"),
        Some(&Value::String("balanced".to_owned())),
    );
}

#[test]
fn local_state_drives_text_field_via_a_local_action_and_keeps_the_binding() {
    // REQ-181: TextField accepts local handler with local state + local action.
    let source = r#"
app LocalText {
  window { title: "Local" size: 400, 280 min_size: 260, 200 }
  theme dark
  state note: String = "start"
  action edit_note {
    note = "edited"
  }
  view {
    VStack(spacing: 8) {
      TextField(note, "placeholder", action: edit_note)
    }
  }
}
"#;
    let mut runtime = compile("local_text.ame", source)
        .expect("TextField accepts local state Float/String and a local action");
    runtime.invoke_action("edit_note").expect("edit_note runs");
    assert_eq!(
        runtime.state("note"),
        Some(&Value::String("edited".to_owned())),
    );
}

#[test]
fn backdrop_blur_modifier_lowers_to_backdrop_blur_view() {
    // REQ-273: `.backdrop_blur(radius: 12)` attaches a frosted panel marker
    // to the wrapped subtree; the renderer uses it to downsample and blur
    // the scene painted behind the subtree before painting the children.
    let source = r#"
app BackdropBlurProbe {
  window { title: "Backdrop probe" size: 320, 240 min_size: 280, 200 }
  theme dark;
  action noop {}
  view {
    VStack(spacing: 8) {
      VStack(spacing: 4) {
        Text("Frosted")
      }
      .padding(12)
      .backdrop_blur(radius: 16)
    }
  }
}
"#;
    let runtime = compile("backdrop_blur.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("tree builds");
    fn find_blur(node: &crate::view::ViewNode) -> Option<crate::view::ViewKind> {
        if matches!(&node.kind, crate::view::ViewKind::BackdropBlur { .. }) {
            return Some(node.kind.clone());
        }
        node.children.iter().find_map(find_blur)
    }
    let kind = find_blur(&tree.root).expect("backdrop blur present");
    let crate::view::ViewKind::BackdropBlur { radius } = kind else {
        unreachable!("pattern checked above");
    };
    assert_eq!(radius, 16);

    // Default radius when the modifier is called with no arguments.
    let source_default = r#"
app BackdropDefaultProbe {
  window { title: "Backdrop default" size: 320, 240 min_size: 280, 200 }
  theme dark;
  action noop {}
  view {
    Text("Frosted").backdrop_blur()
  }
}
"#;
    let runtime_default = compile("backdrop_default.ame", source_default).expect("compiles");
    let tree_default = runtime_default.view_tree().expect("tree builds");
    fn find_default_blur(node: &crate::view::ViewNode) -> Option<u32> {
        if let crate::view::ViewKind::BackdropBlur { radius } = &node.kind {
            return Some(*radius);
        }
        node.children.iter().find_map(find_default_blur)
    }
    assert_eq!(find_default_blur(&tree_default.root), Some(12));

    // Out-of-range radius is rejected at lower time.
    let source_tight = r#"
app BackdropBoundsProbe {
  window { title: "Backdrop bounds" size: 320, 240 min_size: 280, 200 }
  theme dark;
  action noop {}
  view {
    Text("Frosted").backdrop_blur(radius: 200)
  }
}
"#;
    assert!(compile("backdrop_bounds.ame", source_tight).is_err());
}

#[test]
fn decode_packed_amec_rejects_path_traversal_and_forged_count() {
    let mut traversal = Vec::new();
    traversal.extend_from_slice(super::AMEP_MAGIC);
    traversal.extend_from_slice(&super::AMEP_VERSION.to_le_bytes());
    let entry = b"../evil.ame";
    traversal.extend_from_slice(&(entry.len() as u32).to_le_bytes());
    traversal.extend_from_slice(entry);
    traversal.extend_from_slice(&0u32.to_le_bytes());
    let err = super::decode_packed_amec(&traversal).expect_err("traversal must be rejected");
    assert!(err.contains("unsafe AMEP relative path"), "{err}");

    let mut forged = Vec::new();
    forged.extend_from_slice(super::AMEP_MAGIC);
    forged.extend_from_slice(&super::AMEP_VERSION.to_le_bytes());
    let ok_entry = b"main.ame";
    forged.extend_from_slice(&(ok_entry.len() as u32).to_le_bytes());
    forged.extend_from_slice(ok_entry);
    forged.extend_from_slice(&u32::MAX.to_le_bytes());
    let err = super::decode_packed_amec(&forged).expect_err("forged count must not OOM");
    assert!(err.contains("truncated AMEP"), "{err}");
}

#[test]
fn aot_emits_static_binding_slots_and_hybrid_runtime_arena() {
    let source = r#"
app AotBindings {
  window { title: "Bindings" size: 280, 200 min_size: 200, 120 }
  bind count: Int = 7
  bind label: String = "ready"
  view {
    VStack(spacing: 8) {
      Title("Static")
    }
  }
}
"#;
    let runtime = compile("aot_bindings.ame", source).expect("compiles");
    let count_handle = runtime.binding_handle("count").expect("count handle");
    let label_handle = runtime.binding_handle("label").expect("label handle");
    assert!(count_handle.is_static());
    assert!(label_handle.is_static());
    assert_eq!(count_handle.slot, 0);
    assert_eq!(label_handle.slot, 1);
    assert_eq!(
        runtime.get_binding_by_handle(count_handle),
        Some(&Value::Int(7))
    );

    let code = super::emit_static_view_rust(&runtime).expect("emits");
    assert!(code.contains("pub mod bindings"), "{code}");
    assert!(code.contains("pub const STATIC_COUNT: u32 = 2;"), "{code}");
    assert!(
        code.contains("pub const COUNT: ame_ui::retained_tree::BindingHandle = ame_ui::retained_tree::BindingHandle::static_slot(0);"),
        "{code}"
    );
    assert!(
        code.contains("pub const LABEL: ame_ui::retained_tree::BindingHandle = ame_ui::retained_tree::BindingHandle::static_slot(1);"),
        "{code}"
    );
    assert!(code.contains("BindingArena::from_static_values"), "{code}");
}

#[test]
fn sanitize_binding_const_ident_avoids_duplicate_names_across_slots() {
    let mut used = std::collections::HashSet::new();
    let a = super::aot::sanitize_binding_const_ident("foo_2", 0, &mut used);
    let b = super::aot::sanitize_binding_const_ident("foo", 1, &mut used);
    let c = super::aot::sanitize_binding_const_ident("foo!", 2, &mut used);
    assert_eq!(a, "FOO_2");
    assert_eq!(b, "FOO");
    assert_ne!(c, "FOO_2");
    assert_ne!(c, "FOO");
    assert_eq!(used.len(), 3);
}

#[test]
fn surface_supports_backdrop_blur_gradient_and_swipe_dismiss() {
    let source = r#"
app GlassSurface {
  window { title: "Glass" size: 360, 640 min_size: 320, 480 }
  theme dark;
  action close_search;
  view {
    Surface(
      background: "linear_gradient(135deg, #0A84FF, #30D158)",
      backdrop_blur: 20,
      on_swipe_down: close_search
    ) {
      Text("Floating")
    }
  }
}
"#;
    let runtime = compile("glass_surface.ame", source).expect("glass surface compiles");
    let tree = runtime.view_tree().expect("tree builds");

    fn find_node<'a>(
        node: &'a crate::view::ViewNode,
        predicate: &impl Fn(&crate::view::ViewNode) -> bool,
    ) -> Option<&'a crate::view::ViewNode> {
        if predicate(node) {
            return Some(node);
        }
        node.children.iter().find_map(|child| find_node(child, predicate))
    }

    assert!(find_node(&tree.root, &|node| matches!(
        node.kind,
        crate::view::ViewKind::BackdropBlur { radius: 20 }
    ))
    .is_some());
    assert!(find_node(&tree.root, &|node| matches!(
        &node.kind,
        crate::view::ViewKind::CardStyled {
            background_color: Some(color),
            ..
        } if color.starts_with("linear_gradient(")
    ))
    .is_some());
    assert!(find_node(&tree.root, &|node| matches!(
        &node.kind,
        crate::view::ViewKind::BottomSheetPanel {
            dismiss_action_id: Some(action)
        } if action == "close_search"
    ))
    .is_some());

    let radial = crate::view::parse_background_gradient_css(
        "radial_gradient(#112233, #445566)",
    )
    .expect("radial gradient parses");
    assert!(matches!(
        radial,
        crate::view::BackgroundGradient::Radial { stops } if stops.len() == 2
    ));
    assert!(crate::view::parse_background_gradient_css("linear_gradient(#112233)")
        .is_none());
}
